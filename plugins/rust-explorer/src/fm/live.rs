//! The live window's side of the machine: [`run`] does what the window asks of Windows (the shell's file operations, the bar's menu,
//! a drag, the clipboard, the copier), the places of the sidebar, the picture worker, and the little that the window host cannot do for
//! an app: messages that are not the host's (the bar's answers to the menu, the menu's timer) and the work that must run once the
//! host has finished with the window's own call.
//!
//! Anything that may run a modal loop is queued ([`defer`]) and runs after the host's handling of the current message, with nothing
//! of the window borrowed: the host's event path then works as usual while the shell's progress dialog or a drag is up.
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    ffi::c_void,
    path::PathBuf,
    sync::{OnceLock, mpsc::Sender},
};

use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    Graphics::Gdi::{BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, ClientToScreen, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC},
    UI::{
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{ChangeWindowMessageFilterEx, IsIconic, IsWindow, KillTimer, MSGFLT_ALLOW, PostMessageW, SW_RESTORE, SendMessageW, SetForegroundWindow, SetTimer, ShowWindow, WM_APP, WM_APPCOMMAND, WM_COPYDATA, WM_DEVICECHANGE, WM_LBUTTONUP, WM_NCDESTROY, WM_TIMER},
    },
};
use winrust_common::{deskmenu, filemenu, t, tf};

use super::{
    backend::{BinOp, DriveInfo, Do, Place, Places},
    look::{DriveKind, IconKind, Special},
};

pub const MSG_THUMB: u32 = WM_APP + 2;
pub const MSG_TICK: u32 = WM_APP + 9;
pub const MSG_RELOAD: u32 = WM_APP + 10;
pub const MSG_DONE: u32 = WM_APP + 11;
pub const MSG_PLACES: u32 = WM_APP + 12;
pub const MSG_MENU_OWN: u32 = WM_APP + 13;
pub const MSG_DRAG_DONE: u32 = WM_APP + 14;
pub const MSG_RENAME: u32 = WM_APP + 16;
pub const MSG_OPEN: u32 = WM_APP + 17;
pub const MSG_NEWTAB: u32 = WM_APP + 18;
pub const MSG_REGISTER: u32 = WM_APP + 15;
pub const MSG_BACK: u32 = WM_APP + 19;
/// The watcher: `wp` 0 something in the folder changed, 1 the folder is gone.
pub const MSG_WATCH: u32 = WM_APP + 21;
pub const MSG_FORWARD: u32 = WM_APP + 20;
/// The Recycle Bin's worker is done: `wp` is a `Box<BinDone>`.
pub const MSG_BIN_DONE: u32 = WM_APP + 22;
/// The shell's call that starts a file returned: `wp` is a `Box<(PathBuf, isize)>`, the file and the shell's answer (33 and up: started).
pub const MSG_OPENED: u32 = WM_APP + 23;
/// The login for a share (`Do::NetConnect`) is over: `wp` is a `Box<(PathBuf, bool)>`, the path and whether it is a folder now.
pub const MSG_NET: u32 = WM_APP + 24;
/// Files dragged over a tab long enough: `wp` is the tab to show.
pub const MSG_TAB_HOP: u32 = WM_APP + 25;
/// Something to say in a toast: `wp` is a `Box<String>` (`post_boxed`).
pub const MSG_SAY: u32 = WM_APP + 26;
pub const MSG_CLIP_CHANGED: u32 = WM_APP + 27;
/// Posted to wake the subclass so that it runs what was queued.
const MSG_WAKE: u32 = WM_APP + 60;
/// The timer that waits for a plugged-in drive to settle: a drive's arrival is several messages, and the first of them comes before
/// the volume can be asked how full it is.
const DRIVES_TIMER: usize = 0x4452;

/// How many pictures the worker has brought to a window (what the self-test looks at).
static PICTURES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[must_use]
pub fn pictures() -> usize {
    PICTURES.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn count_picture() {
    PICTURES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// A picture a worker made.
pub struct ThumbMsg {
    pub era: u32,
    /// The picture is the file's icon (a program's own), not a thumbnail of what is in it.
    pub icon: bool,
    pub path: PathBuf,
    pub w: i32,
    pub h: i32,
    pub px: Vec<u32>,
}

fn hw(owner: isize) -> HWND {
    owner as HWND
}

// ---------------------------------------------------------------------------------------------------------------------
// the window's subclass and the queue

type Job = Box<dyn FnOnce()>;

thread_local! {
    static QUEUE: RefCell<VecDeque<Job>> = const { RefCell::new(VecDeque::new()) };
    static OWNER: Cell<isize> = const { Cell::new(0) };
    static DRAINING: Cell<bool> = const { Cell::new(false) };
    /// The folder the window shows, watched.
    static WATCH: RefCell<Option<(PathBuf, isize, crate::watch::Watch)>> = const { RefCell::new(None) };
}

/// Queues `f` to run on the window's thread once the host has handled the message it is in.
pub fn defer(f: impl FnOnce() + 'static) {
    QUEUE.with_borrow_mut(|q| q.push_back(Box::new(f)));
    let h = OWNER.get();
    if h != 0 {
        // SAFETY: a message to our own window wakes the subclass, which runs the queue.
        unsafe { PostMessageW(hw(h), MSG_WAKE, 0, 0) };
    }
}

fn drain() {
    if DRAINING.replace(true) {
        return;
    }
    while let Some(j) = QUEUE.with_borrow_mut(VecDeque::pop_front) {
        j();
    }
    DRAINING.set(false);
}

/// What the file manager's window does for the rows of the bar's menu that act on the window: it is told with messages.
struct WinHost;

fn boxed(p: PathBuf) -> isize {
    Box::into_raw(Box::new(p)) as isize
}

impl crate::shellmenu::Win for WinHost {
    fn reload(&self, h: *mut c_void) {
        // SAFETY: a message to the window.
        unsafe { PostMessageW(h, MSG_RELOAD, 0, 0) };
    }

    fn rename(&self, h: *mut c_void) {
        // SAFETY: a message to the window.
        unsafe { PostMessageW(h, MSG_RENAME, 0, 0) };
    }

    fn open(&self, h: *mut c_void, p: PathBuf) {
        // SAFETY: the box is taken back by `App::message` for this message.
        unsafe { PostMessageW(h, MSG_OPEN, 0, boxed(p)) };
    }

    fn new_tab(&self, h: *mut c_void, p: PathBuf) {
        // SAFETY: the box is taken back by `App::message` for this message.
        unsafe { PostMessageW(h, MSG_NEWTAB, 0, boxed(p)) };
    }

    fn toggle_pin(&self, h: *mut c_void, p: PathBuf) {
        toggle_pin(h as isize, &p);
    }

    fn paste_into(&self, h: *mut c_void, p: PathBuf) {
        run(h as isize, Do::Paste(p));
    }
}

unsafe extern "system" fn subclass(h: HWND, m: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    // the desktop's stand-in for this folder hands over the file "Show in folder" asked for (shellwin::hand_to_open_window)
    if m == WM_COPYDATA {
        // SAFETY: WM_COPYDATA's lp is a COPYDATASTRUCT that lives for the call.
        let cds = unsafe { &*(lp as *const windows::Win32::System::DataExchange::COPYDATASTRUCT) };
        if cds.dwData == crate::shellwin::COPY_SELECT && !cds.lpData.is_null() {
            // SAFETY: cbData bytes of UTF-16 at lpData, as the stand-in sent them.
            let w = unsafe { std::slice::from_raw_parts(cds.lpData as *const u16, cds.cbData as usize / 2) };
            let path = PathBuf::from(<std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(w));
            // SAFETY: a message to our own window; WM_SHELL_SELECT takes the box back.
            unsafe { PostMessageW(h, crate::shellwin::WM_SHELL_SELECT, 0, Box::into_raw(Box::new(path)) as LPARAM) };
            return 1;
        }
    }
    // WM_CLIPBOARDUPDATE: invalidate every Explorer window on a new cut,
    // copy, paste or an external clipboard change, without polling/redrawing.
    if m == 0x031D {
        unsafe { PostMessageW(h, MSG_CLIP_CHANGED, 0, 0) };
        return 0;
    }
    // what the bar's menu answered: the host knows no registered message
    if m == filemenu::act_msg() {
        crate::shellmenu::act_with(&WinHost, h, wp, lp);
        drain();
        return 0;
    }
    // a window of ours (this one, another file manager, the desktop) pinned or unpinned a folder of Quick access
    if m == crate::pins::changed_msg() {
        // SAFETY: a message to our own window.
        unsafe { PostMessageW(h, MSG_PLACES, 0, 0) };
        return 0;
    }
    // the timer that drains what the shell's menu worker says (`shellmenu::offer` set it on this window)
    if m == WM_TIMER && wp == crate::shellmenu::TIMER {
        crate::shellmenu::tick(h);
        return 0;
    }
    // the mouse's back and forward buttons (and the keyboard's browser keys) arrive as APPCOMMAND_BROWSER_BACKWARD / _FORWARD
    if m == WM_APPCOMMAND {
        match (lp >> 16) & 0x0FFF {
            1 => {
                // SAFETY: a message to our own window.
                unsafe { PostMessageW(h, MSG_BACK, 0, 0) };
                return 1;
            }
            2 => {
                // SAFETY: a message to our own window.
                unsafe { PostMessageW(h, MSG_FORWARD, 0, 0) };
                return 1;
            }
            _ => {}
        }
    }
    // a drive came or went (the device tree changed, a volume arrived or was removed): the sidebar lists the drives again (#186)
    if m == WM_DEVICECHANGE && matches!(wp, 0x0007 | 0x8000 | 0x8004) {
        // SAFETY: a timer on our own window, one for the whole burst.
        unsafe { SetTimer(h, DRIVES_TIMER, 500, None) };
    }
    if m == WM_TIMER && wp == DRIVES_TIMER {
        // SAFETY: our own timer and window.
        unsafe {
            KillTimer(h, DRIVES_TIMER);
            crate::jobs::clear_seek_cache(); // a letter may be another disk now; the drives are asked again with the places
            PostMessageW(h, MSG_PLACES, 0, 0);
        }
        return 0;
    }
    if m == WM_NCDESTROY {
        // SAFETY: removes the subclass this function was installed as.
        unsafe {
            let _ = windows::Win32::System::DataExchange::RemoveClipboardFormatListener(windows::Win32::Foundation::HWND(h));
            RemoveWindowSubclass(h, Some(subclass), 1)
        };
    }
    // SAFETY: the next procedure of the chain: the host's.
    let r = unsafe { DefSubclassProc(h, m, wp, lp) };
    drain();
    r
}

/// Pins or unpins a folder of Quick access. The sidebar is listed again (every open window is told the list changed, this one too);
/// a list that could not be saved is said in a toast.
fn toggle_pin(owner: isize, p: &std::path::Path) {
    match crate::pins::toggle_pin(p) {
        Ok(()) => post(owner, MSG_PLACES),
        Err(e) => _ = post_boxed(owner, MSG_SAY, e),
    }
}

/// Called once the window exists: the subclass, and the permission for the bar (which may run elevated) to answer the menu.
pub fn attach(hwnd: isize) {
    OWNER.set(hwnd);
    // SAFETY: our own window; the subclass lives as long as it.
    unsafe {
        SetWindowSubclass(hw(hwnd), Some(subclass), 1, 0);
        let _ = windows::Win32::System::DataExchange::AddClipboardFormatListener(windows::Win32::Foundation::HWND(hw(hwnd)));
        ChangeWindowMessageFilterEx(hw(hwnd), filemenu::act_msg(), MSGFLT_ALLOW, std::ptr::null_mut());
        ChangeWindowMessageFilterEx(hw(hwnd), crate::pins::changed_msg(), MSGFLT_ALLOW, std::ptr::null_mut()); // from a window that is not elevated when this one is
    }
}

/// Brings the window forward ("Show in folder" from another app).
pub fn raise(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    // SAFETY: plain calls on our own window.
    unsafe {
        if IsIconic(hw(hwnd)) != 0 {
            ShowWindow(hw(hwnd), SW_RESTORE);
        }
        SetForegroundWindow(hw(hwnd));
    }
}

/// Whether the bar is there to draw the menu of the shell's items.
pub fn bar() -> bool {
    !deskmenu::bar().is_null()
}

// ---------------------------------------------------------------------------------------------------------------------
// doing what was asked

/// Screen pixels of a point of the window's client area in DIPs.
fn screen_of(owner: isize, (x, y): (f32, f32)) -> (i32, i32) {
    // SAFETY: plain queries of our own window.
    unsafe {
        let s = windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hw(owner)) as f32 / 96.0;
        let mut p = POINT { x: (x * s).round() as i32, y: (y * s).round() as i32 };
        ClientToScreen(hw(owner), &mut p);
        (p.x, p.y)
    }
}

fn post(owner: isize, msg: u32) {
    winrust_ui::window::post(owner, msg, 0, 0);
}

/// The portable-device browser in a window of its own, inside the device `open` names when there is one.
fn open_portable(owner: isize, near: PathBuf, open: Option<String>) {
    if std::thread::Builder::new().name("portable-devices-window".into()).spawn(move || crate::portable_devices::show(owner, near, open)).is_err() {
        post_boxed(owner, MSG_SAY, "Could not open the portable device browser.".to_owned());
    }
}

pub fn run(owner: isize, d: Do) {
    let h = hw(owner);
    match d {
        Do::Open(p) => crate::open_file(h, p, MSG_OPENED),
        Do::RunAs(p) => crate::run_as(h, &p),
        Do::TabHop(i) => winrust_ui::window::post(owner, MSG_TAB_HOP, i, 0),
        Do::NetConnect(p) => {
            std::thread::spawn(move || {
                let ok = crate::files::net_connect(hw(owner), &p);
                post_boxed(owner, MSG_NET, (p, ok));
            });
        }
        Do::DisconnectDrive(root) => {
            std::thread::spawn(move || crate::network_map::show_disconnect(owner,root));
        }
        Do::PortableDevices(near) => open_portable(owner, near, None),
        Do::PortableDevice(near, name) => open_portable(owner, near, Some(name)),
        Do::MapDrive => {
            std::thread::spawn(move || crate::network_map::show(owner));
        }
        Do::Clip { paths, cut } => defer(move || {
            match crate::sh::clip_set(hw(owner), &paths, cut) {
                Ok(()) => post(owner, MSG_CLIP_CHANGED),
                Err(e) => { post_boxed(owner, MSG_SAY, format!("Could not {} files: {e}", if cut { "cut" } else { "copy" })); }
            }
        }),
        Do::ChooseApp(p) => crate::choose_app(&p),
        Do::Paste(dir) => defer(move || {
            crate::paste(hw(owner), &dir);
            post(owner, MSG_RELOAD);
        }),
        Do::Delete { paths, .. } => crate::transfer_popup::ask_delete(owner, paths, false),
        Do::Purge { paths, .. } => { if !crate::jobs::delete(owner, paths, true) { crate::transfer_popup::job_error("Another file operation is running. Try again.".into()); } },
        Do::Props(p) => crate::properties(&p),
        Do::ItemMenu { dir, paths, at } => defer(move || {
            let at = at.map(|p| screen_of(owner, p));
            if !crate::shellmenu::offer(hw(owner), &dir, &paths, at) {
                // no bar, or it does not answer: the window shows its own menu
                post(owner, MSG_MENU_OWN);
            }
        }),
        Do::Drag(paths) => defer(move || {
            let mut dropped = false;
            match crate::real_paths(&paths) {
                Ok(real) if !real.is_empty() => {
                    dropped = crate::sh::drag(hw(owner), &real).unwrap_or(false);
                }
                Ok(_) => {}
                Err(e) => crate::warn(hw(owner), &e),
            }
            // the drag took the mouse button's release: the window is told, away from anything it has
            // SAFETY: a message to our own window, sent with no borrow of the host held.
            unsafe { SendMessageW(hw(owner), WM_LBUTTONUP, 0, -1 as LPARAM) };
            post(owner, MSG_DRAG_DONE);
            post(owner, MSG_RELOAD);
            if dropped {
                bin_left(owner, paths);
            }
        }),
        Do::DropOn { paths, to, copy } => defer(move || {
            if !crate::jobs::transfer(owner, paths, to, !copy, None) {
                crate::transfer_popup::job_error("Another file operation is running. Only eligible local file copies can wait; the queue may be full.".into());
            }
        }),
        Do::Zip { dir, paths } => {
            let base = if paths.len() == 1 { paths[0].file_stem().unwrap_or_default().to_string_lossy().into_owned() } else { dir.file_name().map_or("Archive".into(), |n| n.to_string_lossy().into_owned()) };
            let dest = crate::jobs::free_name(&dir, &format!("{base}.zip"), false);
            crate::jobs::zip(owner, paths, dest);
        }
        Do::Extract { dir, paths } => {
            if crate::zipx::split_zip(&dir).is_some() {
                // out of an archive being looked into: next to the archive, in a new folder named after it
                if let Some((arc, names)) = crate::zip_names(&paths)
                    && let (Some(parent), Some(stem)) = (arc.parent(), arc.file_stem())
                {
                    let out = parent.join(stem);
                    let _ = crate::jobs::extract_selected(owner, arc, names, out);
                }
            } else {
                let _ = crate::jobs::extract(owner, paths, dir);
            }
        }
        Do::CopyPaths(paths) => crate::shellmenu::copy_paths_text(h, &paths),
        Do::Pin(p) => toggle_pin(owner, &p),
        Do::Terminal(dir) => crate::shellmenu::terminal(&dir),
        Do::DiskUsage(dir) => {
            // WinRust Disk takes the drive letter and asks for admin rights itself
            let drive: String = dir.to_string_lossy().chars().take(2).collect();
            if let Some(exe) = crate::tool("winrust-disk") {
                let _ = std::process::Command::new(exe).arg(drive).spawn();
            }
        }
        Do::Sizes { dir, names } => crate::folder_sizes(h, dir, names),
        Do::Thumb { path, icon, size } => {
            let _ = thumbs_tx(owner).send(ThumbReq { era: crate::GEN.load(std::sync::atomic::Ordering::Relaxed), path, icon, size });
        }
        Do::Eject(root,reviewed) => {
            if let Some(slot)=crate::jobs::ExclusiveSlot::acquire(){
                let worker=std::thread::Builder::new().name("safe-removal".into()).spawn(move||{
                    let result=crate::eject::safely_remove(&root,&reviewed,&slot);
                    match result{
                        Ok(true)=>{
                            crate::jobs::clear_seek_cache();
                            post(owner,MSG_PLACES);
                            post_boxed(owner,MSG_SAY,format!("The device containing {} is ready for safe removal.",root.display()));
                        }
                        Ok(false)=>{post_boxed(owner,MSG_SAY,"Safe removal canceled. Nothing was removed.".to_owned());}
                        Err(err)=>{post_boxed(owner,MSG_SAY,err);}
                    }
                    // The slot is released on all exits, including a failed spawn.
                });
                if worker.is_err(){post_boxed(owner,MSG_SAY,"Could not start safe removal.".to_owned());}
            }else{
                post_boxed(owner,MSG_SAY,"A file operation or safe-removal request is active. Try again when it completes.".to_owned());
            }
        }
        Do::JobCancel => crate::jobs::cancel(),
        Do::JobShow => crate::jobs::show_progress(),
        Do::RecoveryManager(dir) => crate::jobs::recovery::show(owner,dir),
        Do::Navigated(dir) => {
            crate::shellwin::navigated(&dir);
            // the same folder listed again is watched already
            if WATCH.with_borrow(|w| w.as_ref().is_some_and(|(d, o, _)| *d == dir && *o == owner)) {
                return;
            }
            let w = crate::watch::Watch::start(&dir, move |e| winrust_ui::window::post(owner, MSG_WATCH, usize::from(e == crate::watch::Event::Gone), 0));
            WATCH.set(w.map(|w| (dir, owner, w)));
        }
        Do::Unwatch => WATCH.set(None),
        Do::Start => {
            attach(owner);
            post(owner, MSG_REGISTER);
        }
        Do::Register => crate::shellwin::register(owner),
        Do::BinRestore(ids) => bin_work(owner, BinOp::Restore, ids),
        Do::BinPurge(ids) => bin_work(owner, BinOp::Purge, ids),
        Do::BinEmpty(ids) => bin_work(owner, BinOp::Empty, ids),
        Do::BinTake { ids, to } => {
            std::thread::spawn(move || {
                let done = crate::recycle::run_into(&ids, &to);
                post_boxed(owner, MSG_BIN_DONE, done);
            });
        }
    }
}

/// What is still to be seen gone for a window that had items of the bin dropped on a window of ours: (window, their `$R` files, until when).
static LEFT: std::sync::Mutex<Vec<(isize, Vec<PathBuf>, std::time::Instant)>> = std::sync::Mutex::new(Vec::new());

/// Items of the bin were dropped on a window of ours, which may be another process's (the desktop): that one puts them back on a worker
/// of its own. The window they came from lists the bin again as their `$R` files go. One watcher per window, for 30 seconds at most:
/// another drop in the meantime adds its files and the time to it, and a window that is gone ends it.
fn bin_left(owner: isize, data: Vec<PathBuf>) {
    use std::time::{Duration, Instant};
    let until = Instant::now() + Duration::from_secs(30);
    {
        let mut w = LEFT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(e) = w.iter_mut().find(|e| e.0 == owner) {
            e.1.extend(data);
            e.2 = until;
            return;
        }
        w.push((owner, data, until));
    }
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_millis(250));
            let mut w = LEFT.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let Some(i) = w.iter().position(|e| e.0 == owner) else { return };
            // SAFETY: a plain question about a window handle.
            if unsafe { IsWindow(hw(owner)) } == 0 || Instant::now() > w[i].2 {
                w.remove(i);
                return;
            }
            let before = w[i].1.len();
            w[i].1.retain(|p| std::fs::symlink_metadata(p).is_ok());
            let (changed, done) = (w[i].1.len() != before, w[i].1.is_empty());
            if done {
                w.remove(i);
            }
            drop(w);
            if changed {
                post(owner, MSG_RELOAD);
            }
            if done {
                return;
            }
        }
    });
}

/// The Recycle Bin's work (restoring, deleting for good) on a worker: a bin of thousands of files takes seconds, and the window keeps
/// drawing. The window is told how it went.
fn bin_work(owner: isize, op: BinOp, ids: Vec<PathBuf>) {
    std::thread::spawn(move || {
        let done = crate::recycle::run(op, &ids);
        post_boxed(owner, MSG_BIN_DONE, done);
    });
}

/// Posts `v`, boxed, as the `wp` of `msg` to the window `owner` (the window takes it back with `Box::from_raw`). When the post fails
/// (the window is gone) the box is taken back here: `true` when it was posted.
pub(crate) fn post_boxed<T>(owner: isize, msg: u32, v: T) -> bool {
    let p = Box::into_raw(Box::new(v));
    // SAFETY: a post to a window; the box is the receiver's once it is posted, ours again when it was not.
    if unsafe { PostMessageW(hw(owner), msg, p as usize, 0) } == 0 {
        drop(unsafe { Box::from_raw(p) });
        return false;
    }
    true
}

// ---------------------------------------------------------------------------------------------------------------------
// the places of the sidebar

/// Home, the user's known folders, the folders pinned to Quick access, and the drives with how full they are.
pub fn places() -> Places {
    let mut quick = Vec::new();
    let home = PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default());
    if home.is_dir() {
        quick.push(Place { title: t!("Главная", "Home", ja: "ホーム", pt: "Início", zh: "主页").into(), path: home, icon: IconKind::Home, pinned: false });
    }
    // the standard folders, in the order of `pins::known_dirs`: pins like the others (they can be unpinned), with their own names and icons
    let known = [
        (t!("Рабочий стол", "Desktop", ja: "デスクトップ", pt: "Área de Trabalho", zh: "桌面"), Special::Desktop),
        (t!("Загрузки", "Downloads", ja: "ダウンロード", pt: "Downloads", zh: "下载"), Special::Downloads),
        (t!("Документы", "Documents", ja: "ドキュメント", pt: "Documentos", zh: "文档"), Special::Documents),
        (t!("Изображения", "Pictures", ja: "ピクチャ", pt: "Imagens", zh: "图片"), Special::Pictures),
        (t!("Музыка", "Music", ja: "ミュージック", pt: "Música", zh: "音乐"), Special::Music),
        (t!("Видео", "Videos", ja: "ビデオ", pt: "Vídeos", zh: "视频"), Special::Videos),
    ];
    let dirs = crate::pins::known_dirs();
    for p in crate::pins::pins() {
        if p.is_dir() {
            let (title, icon) = match dirs.iter().position(|d| d.as_ref() == Some(&p)) {
                Some(i) => (known[i].0.to_string(), IconKind::Folder(Some(known[i].1))),
                None => (p.file_name().map_or_else(|| p.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned()), IconKind::Folder(None)),
            };
            quick.push(Place { title, path: p, icon, pinned: true });
        }
    }
    // the rows of Quick access have ids 210 and up, and 300 is This PC: the 91st pin would open This PC and the next ones the drives
    quick.truncate(super::model::MAX_PLACES);
    Places { quick, drives: drives(), devices: crate::portable_devices::names() }
}

fn drives() -> Vec<DriveInfo> {
    use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
    let mut out = Vec::new();
    // SAFETY: plain queries with NUL-terminated names and buffers of the sizes given.
    unsafe {
        let mask = GetLogicalDrives();
        for i in 0..26u32 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let letter = (b'A' + i as u8) as char;
            let root = format!("{letter}:\\");
            let rootw = crate::w(&root);
            let ty = GetDriveTypeW(rootw.as_ptr());
            if ty == 4 {
                // a mapped network drive: listed without label and size, they would stall the window while a share is down
                out.push(DriveInfo {
                    root: PathBuf::from(root),
                    label: tf!("Сетевой диск ({}:)", "Network Drive ({}:)", ja: "ネットワーク ドライブ ({}:)", pt: "Unidade de rede ({}:)", zh: "网络驱动器（{}:）", letter),
                    kind: DriveKind::Net,
                    fs: String::new(),
                    total: 0,
                    free: 0,
                    removable: false,
                    removal: None,
                });
                continue;
            }
            if !matches!(ty, 2 | 3) {
                continue;
            }
            let (mut label, mut fs) = ([0u16; 64], [0u16; 32]);
            let ok = GetVolumeInformationW(rootw.as_ptr(), label.as_mut_ptr(), 64, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), fs.as_mut_ptr(), 32);
            let (name, fs) = if ok != 0 { (crate::wstr(label.as_ptr()), crate::wstr(fs.as_ptr())) } else { (String::new(), String::new()) };
            let (mut free, mut total) = (0u64, 0u64);
            let cap = GetDiskFreeSpaceExW(rootw.as_ptr(), &mut free, &mut total, std::ptr::null_mut()) != 0 && total > 0;
            let removal=crate::eject::capture(std::path::Path::new(&root));
            let removable = ty == 2 || removal.is_some();
            // a fixed disk is a hard disk when its volume says seeking costs time (the copier asks the same), else a flash disk
            let kind = if removable { DriveKind::Usb } else if crate::jobs::seek_penalty(std::path::Path::new(&root)) { DriveKind::Hdd } else { DriveKind::Ssd };
            let base =if !name.is_empty() {
                name
            } else if removable {
                t!("USB-накопитель", "USB Drive", ja: "USB ドライブ", pt: "Unidade USB", zh: "USB 驱动器").into()
            } else {
                t!("Локальный диск", "Local Disk", ja: "ローカル ディスク", pt: "Disco local", zh: "本地磁盘").into()
            };
            out.push(DriveInfo {
                root: PathBuf::from(root),
                label: format!("{base} ({letter}:)"),
                kind,
                fs,
                total: if cap { total } else { 0 },
                free: if cap { free } else { 0 },
                removable,
                removal,
            });
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------------
// the picture worker

struct ThumbReq {
    era: u32,
    path: PathBuf,
    icon: bool,
    size: i32,
}

fn thumbs_tx(owner: isize) -> &'static Sender<ThumbReq> {
    static TX: OnceLock<Sender<ThumbReq>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<ThumbReq>();
        std::thread::spawn(move || {
            use std::os::windows::ffi::OsStrExt;
            use windows::{
                Win32::{
                    Foundation::SIZE,
                    System::Com::{COINIT_MULTITHREADED, CoInitializeEx},
                    UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY, SIIGBF_THUMBNAILONLY},
                },
                core::PCWSTR,
            };
            // SAFETY: COM for this worker thread; the shell's image factory is asked about one path at a time.
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                // what was asked while a picture was being made is a new burst, and the newest burst goes first: after a fast scroll
                // the rows in view now are done before the ones that were in view a moment ago (see thumbcache::Pending)
                let mut pending = super::thumbcache::Pending::default();
                loop {
                    if pending.is_empty() {
                        let Ok(first) = rx.recv() else { break };
                        pending.push_burst(std::iter::once(first).chain(rx.try_iter()));
                    } else {
                        pending.push_burst(rx.try_iter());
                    }
                    let Some(r) = pending.pop() else { continue };
                    if r.era != crate::GEN.load(std::sync::atomic::Ordering::Relaxed) {
                        continue;
                    }
                    let wide: Vec<u16> = r.path.as_os_str().encode_wide().chain([0]).collect();
                    let Ok(f) = SHCreateItemFromParsingName::<_, _, IShellItemImageFactory>(PCWSTR(wide.as_ptr()), None) else { continue };
                    let flags = SIIGBF_BIGGERSIZEOK | if r.icon { SIIGBF_ICONONLY } else { SIIGBF_THUMBNAILONLY };
                    let Ok(bmp) = f.GetImage(SIZE { cx: r.size, cy: r.size }, flags) else { continue };
                    let got = pixels_of(bmp.0);
                    DeleteObject(bmp.0);
                    let Some((w, h, px)) = got else { continue };
                    post_boxed(owner, MSG_THUMB, ThumbMsg { era: r.era, icon: r.icon, path: r.path, w, h, px });
                }
            }
        });
        tx
    })
}

/// The pixels of a 32-bit bitmap as premultiplied BGRA (a thumbnail with no alpha at all is opaque).
unsafe fn pixels_of(bmp: *mut c_void) -> Option<(i32, i32, Vec<u32>)> {
    // SAFETY: the bitmap is read through GetDIBits into a buffer of exactly width * height pixels.
    unsafe {
        let mut bm: BITMAP = std::mem::zeroed();
        if GetObjectW(bmp, size_of::<BITMAP>() as i32, (&raw mut bm).cast()) == 0 || bm.bmWidth <= 0 || bm.bmHeight == 0 {
            return None;
        }
        let (w, h) = (bm.bmWidth, bm.bmHeight.abs());
        let mut bi: BITMAPINFO = std::mem::zeroed();
        bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, ..std::mem::zeroed() };
        let mut px = vec![0u32; (w * h) as usize];
        let dc = GetDC(std::ptr::null_mut());
        let n = GetDIBits(dc, bmp, 0, h as u32, px.as_mut_ptr().cast(), &mut bi, DIB_RGB_COLORS);
        ReleaseDC(std::ptr::null_mut(), dc);
        if n == 0 {
            return None;
        }
        if px.iter().all(|p| p >> 24 == 0) {
            px.iter_mut().for_each(|p| *p |= 0xff00_0000);
        } else if px.iter().any(|p| {
            let a = p >> 24;
            (p >> 16 & 255) > a || (p >> 8 & 255) > a || (p & 255) > a
        }) {
            // straight alpha: premultiplied for Direct2D
            for p in &mut px {
                let a = *p >> 24;
                let m = |s: u32| ((*p >> s & 255) * a + 127) / 255;
                *p = a << 24 | m(16) << 16 | m(8) << 8 | m(0);
            }
        }
        Some((w, h, px))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    use super::*;

    static DROPPED: AtomicUsize = AtomicUsize::new(0);

    struct Counted;

    impl Drop for Counted {
        fn drop(&mut self) {
            DROPPED.fetch_add(1, Relaxed);
        }
    }

    #[test]
    fn a_boxed_message_that_could_not_be_posted_is_taken_back_and_freed() {
        // 1 is no window: the post fails, and the box is not left behind
        assert!(!post_boxed(1, MSG_BIN_DONE, Counted));
        assert_eq!(DROPPED.load(Relaxed), 1);
    }
}
