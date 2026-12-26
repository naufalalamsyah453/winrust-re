use super::*;
use winrust_common::deskmenu::{self, Cmd, IconSize, Request, Sort};

const CLR_NONE: isize = 0xFFFF_FFFF; // list background / text background: let the parent's wallpaper show through
thread_local! {
    static WALL: std::cell::Cell<(isize, i32, i32)> = const { std::cell::Cell::new((0, 0, 0)) }; // (HBITMAP, w, h)
    /// The pictures laid out for the monitors lately (the file, its time and size, the layout; the bitmap), the newest last: going
    /// back to a desktop of the bar's own draws its picture at once.
    static WALLS: std::cell::RefCell<Vec<(String, isize)>> = const { std::cell::RefCell::new(Vec::new()) };
    /// The video wallpaper, while one plays.
    static VIDEO: std::cell::RefCell<Option<video::Player>> = const { std::cell::RefCell::new(None) };
    /// The bitmap the video's pictures are drawn into (HBITMAP, w, h); the desktop paints it like any wallpaper.
    static VIDEO_BMP: std::cell::Cell<(isize, i32, i32)> = const { std::cell::Cell::new((0, 0, 0)) };
}
/// The decoder thread has a picture for the desktop.
pub(crate) const WM_VIDEO_FRAME: u32 = WM_APP + 40;
/// The timer that asks, once a second, whether the video is worth playing.
pub(crate) const TIMER_VIDEO: usize = 8;
/// How many laid-out pictures are kept (each is the size of every monitor together).
const WALLS_KEPT: usize = 3;
/// The virtual screen (every monitor): x, y, width, height. The desktop window covers it so each monitor gets its wallpaper.
pub(crate) fn virt() -> (i32, i32, i32, i32) {
    unsafe { (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN)) }
}
/// The desktop's icon list covers the whole desktop window, every monitor, so marquee selection, drops and icon drags work
/// wherever the pointer is (and over the gaps between monitors of different sizes, where no icon can stand). Where icons may
/// stand is `desk::Grid`: a work area per monitor.
pub(crate) fn place_desk_list(list: HWND) {
    let (_, _, vw, vh) = virt();
    unsafe { MoveWindow(list, 0, 0, vw, vh, 1) };
}
/// Renders the wallpaper for the current monitor layout (at start, when monitors change, when the main background changes and when
/// the bar goes to one of its own desktops): that desktop's picture if the bar named one (`winrust_common::deskwall`), else the main
/// background. A picture laid out lately is taken from `WALLS`; the oldest one beyond `WALLS_KEPT` is freed.
pub(crate) fn reload_wall() {
    if VIDEO.with_borrow(Option::is_some) { return; } // the video draws the wallpaper: its next picture is laid out for the monitors as they are
    let (vx, vy, cw, ch) = virt();
    let Some(path) = winrust_common::deskwall::read().or_else(wall::main_bmp) else {
        WALL.set((0, cw, ch));
        return;
    };
    let key = wall::key(&path, (vx, vy, cw, ch));
    let bmp = WALLS.with_borrow_mut(|kept| {
        if let Some(i) = kept.iter().position(|k| k.0 == key) {
            let k = kept.remove(i);
            kept.push(k);
        } else {
            let b = wall::load(&path, vx, vy, cw, ch);
            if b == 0 {
                return 0;
            }
            kept.push((key, b));
            while kept.len() > WALLS_KEPT {
                let (_, old) = kept.remove(0);
                unsafe { windows_sys::Win32::Graphics::Gdi::DeleteObject(old as _) };
            }
        }
        kept.last().map_or(0, |k| k.1)
    });
    WALL.set((bmp, cw, ch));
}
/// Settings changed the video wallpaper (or the desktop just started): the player is stopped and, when it is on and its file is
/// there, started again. A desktop without a video goes back to its picture.
pub(crate) fn video_reload(h: HWND) {
    use windows_sys::Win32::Graphics::Gdi::{DeleteObject, RDW_ALLCHILDREN, RDW_ERASE, RDW_INVALIDATE, RedrawWindow};
    let setting = winrust_common::videowall::read();
    // stopping joins the thread: nothing of the old video is posted after this line
    VIDEO.with_borrow_mut(|v| *v = None);
    unsafe { KillTimer(h, TIMER_VIDEO) };
    let Some(path) = setting.video() else {
        let (bmp, ..) = VIDEO_BMP.replace((0, 0, 0));
        if bmp != 0 {
            reload_wall();
            unsafe {
                RedrawWindow(h, ptr::null(), ptr::null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
                DeleteObject(bmp as _);
            }
        }
        return;
    };
    let player = video::Player::start(path, setting.fps.value(), h, WM_VIDEO_FRAME, setting.start_ms, setting.end_ms);
    VIDEO.with_borrow_mut(|v| *v = Some(player));
    unsafe { SetTimer(h, TIMER_VIDEO, 1000, None) };
    video_tick(h);
}

/// Every second: play only while somebody can see the desktop (`winrust_common::videowall::should_play`).
pub(crate) fn video_tick(h: HWND) {
    let env = video::env(h, desk::live());
    let play = winrust_common::videowall::should_play(&env);
    VIDEO.with_borrow(|v| if let Some(p) = v { p.set_paused(!play) });
}

/// A picture of the video is ready: it is laid out on the monitors and the desktop repaints.
pub(crate) fn video_frame(h: HWND) {
    use windows_sys::Win32::Graphics::Gdi::{CreateCompatibleBitmap, DeleteObject, GetDC, RDW_ALLCHILDREN, RDW_ERASE, RDW_INVALIDATE, ReleaseDC, RedrawWindow};
    let Some(frame) = VIDEO.with_borrow(|v| v.as_ref().and_then(video::Player::take)) else { return };
    let (vx, vy, cw, ch) = virt();
    let (mut bmp, bw, bh) = VIDEO_BMP.get();
    unsafe {
        if bmp == 0 || (bw, bh) != (cw, ch) {
            if bmp != 0 { DeleteObject(bmp as _); }
            let screen = GetDC(ptr::null_mut());
            bmp = CreateCompatibleBitmap(screen, cw, ch) as isize;
            ReleaseDC(ptr::null_mut(), screen);
        }
        if bmp == 0 { return; }
        VIDEO_BMP.set((bmp, cw, ch));
        wall::draw_frame(bmp, &frame, vx, vy, cw, ch);
        WALL.set((bmp, cw, ch));
        RedrawWindow(h, ptr::null(), ptr::null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
    }
}
/// The wallpaper changed (Settings, the Photo viewer): rs-shell, which owns the conversion, makes the new BMP off the UI
/// thread (a second or two), then the window paints it (WM_WALL). Without rs-shell next to us nothing changes, as before.
pub(crate) fn wallpaper_changed(h: HWND) {
    let h = h as isize;
    std::thread::spawn(move || {
        use std::os::windows::process::CommandExt;
        let Some(exe) = env::current_exe().ok().map(|e| e.with_file_name("rs-shell.exe")).filter(|e| e.exists()) else { return };
        let made = std::process::Command::new(exe).arg("--wallpaper").creation_flags(0x0800_0000).status().is_ok_and(|s| s.success()); // CREATE_NO_WINDOW
        if made { unsafe { PostMessageW(h as HWND, WM_WALL, 0, 0) }; }
    });
}
/// Where icons may stand on one monitor (screen pixels): the monitor's rectangle and its icon area, the work area the bar left
/// less a small margin. A bar that reserves a strip gets a gap past it; the dock style reserves nothing but floats over the
/// bottom edge, so it gets a fixed gap while topbar runs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Area {
    /// Which monitor it is, by its device name (`\\.\DISPLAY2`), so that one that was away and is back is known again even at
    /// another place or size. 0: not known.
    pub id: u64,
    pub rect: (i32, i32, i32, i32),
    pub work: (i32, i32, i32, i32),
}

/// The icon area of a monitor from its rectangle and its work area (`rcWork`, which the bar sets per monitor).
pub(crate) fn area_of(rect: (i32, i32, i32, i32), work: (i32, i32, i32, i32), dock_floats: bool) -> Area {
    let reserved = rect.3 - work.3;
    let bottom = if reserved > 0 { reserved + gdi::sc(4) } else if dock_floats { gdi::sc(52) } else { gdi::sc(8) };
    Area { id: 0, rect, work: (work.0, work.1 + gdi::sc(8), work.2, rect.3 - bottom) }
}

/// Every monitor's icon area, the primary first (it is where icons start, and where "arrange automatically" fills), the others
/// left to right.
pub(crate) fn areas() -> Vec<Area> {
    use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW};
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, lp: isize) -> i32 {
        let mut mi: MONITORINFOEXW = unsafe { std::mem::zeroed() };
        mi.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(m, &mut mi as *mut MONITORINFOEXW as *mut _) } != 0 {
            let (r, k) = (mi.monitorInfo.rcMonitor, mi.monitorInfo.rcWork);
            // the device name's FNV-1a hash (never 0: that is "not known")
            let id = mi.szDevice.iter().take_while(|&&c| c != 0).fold(0xcbf2_9ce4_8422_2325u64, |h, &c| (h ^ u64::from(c)).wrapping_mul(0x0100_0000_01b3)) | 1;
            unsafe { (*(lp as *mut Vec<(bool, Area)>)).push((mi.monitorInfo.dwFlags & 1 != 0 /* MONITORINFOF_PRIMARY */, Area { id, rect: (r.left, r.top, r.right, r.bottom), work: (k.left, k.top, k.right, k.bottom) })) };
        }
        1
    }
    let mut v: Vec<(bool, Area)> = Vec::new();
    unsafe { EnumDisplayMonitors(ptr::null_mut(), ptr::null(), Some(each), &mut v as *mut _ as isize) };
    let dock = unsafe { !FindWindowW(w("topbar").as_ptr(), ptr::null()).is_null() } && winrust_common::style::style() == winrust_common::style::Style::Dock;
    v.sort_by_key(|&(primary, a)| (!primary, a.rect.0, a.rect.1));
    let mut out: Vec<Area> = v.into_iter().map(|(_, a)| Area { id: a.id, ..area_of(a.rect, a.work, dock) }).collect();
    if out.is_empty() { // no answer: the primary screen alone
        let (sw, sh) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
        out.push(area_of((0, 0, sw, sh), (0, 0, sw, sh), dock));
    }
    out
}
/// "Hide desktop icons" is a marker file, so it survives restarts.
pub(crate) fn icons_marker() -> PathBuf { PathBuf::from(env::var_os("APPDATA").unwrap_or_default()).join(r"WinRust\desktop-icons-hidden.txt") }
/// The old "small icons" marker: still read while there is no view file.
pub(crate) fn small_marker() -> PathBuf { icons_marker().with_file_name("small-icons") }
fn view_file() -> PathBuf { icons_marker().with_file_name("desktop-view.txt") }

/// How the desktop's icons are ordered and sized (what the bar's desktop menu changes), kept in `desktop-view.txt`
/// (`sort=name|date|size`, `size=small|medium|large`, `auto=0|1`). Without the file the old marker decides the size (small,
/// else the old default 32 px = medium), the order is by name and nothing arranges itself.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) struct View { pub sort: Sort, pub size: IconSize, pub auto: bool }

impl View {
    pub fn parse(text: &str, small_marker: bool) -> View {
        let mut v = View { size: if small_marker { IconSize::Small } else { IconSize::Medium }, ..View::default() };
        for (k, val) in text.lines().filter_map(|l| l.split_once('=')) {
            match k.trim() {
                "sort" => if let Some(s) = Sort::parse(val) { v.sort = s },
                "size" => if let Some(s) = IconSize::parse(val) { v.size = s },
                "auto" => v.auto = val.trim() == "1",
                _ => {}
            }
        }
        v
    }
    pub fn to_text(self) -> String { format!("sort={}\nsize={}\nauto={}\n", self.sort.name(), self.size.name(), u8::from(self.auto)) }
    /// The old menu's "Small icons / Large icons" item: small, and back to the old default.
    pub fn toggled_small(self) -> View { View { size: if self.size == IconSize::Small { IconSize::Medium } else { IconSize::Small }, ..self } }
}

thread_local! { static VIEW: std::cell::Cell<Option<View>> = const { std::cell::Cell::new(None) }; }
/// The current view: read once, then kept (the desktop window's thread is the only one that changes it).
pub(crate) fn view() -> View {
    VIEW.with(|c| c.get().unwrap_or_else(|| {
        let v = View::parse(&fs::read_to_string(view_file()).unwrap_or_default(), small_marker().exists());
        c.set(Some(v));
        v
    }))
}
pub(crate) fn set_view(v: View) {
    VIEW.with(|c| c.set(Some(v)));
    let f = view_file();
    if let Some(d) = f.parent() { let _ = fs::create_dir_all(d); }
    let _ = fs::write(f, v.to_text());
    let _ = fs::remove_file(small_marker()); // the file says it now
}
/// The column `sort_rows` orders by: 0 name, 1 modified, 3 size.
pub(crate) const fn sort_col(s: Sort) -> usize { [0, 1, 3][s as usize] }
/// The icon grid of a size: cell width and height before scaling.
pub(crate) const fn spacing(s: IconSize) -> (i32, i32) { [(76, 64), (88, 96), (104, 112)][s as usize] }

/// The system's 48 px image list (`SHIL_EXTRALARGE`); its handle is the interface pointer, and the list lives as long as the process.
#[allow(unsafe_op_in_unsafe_fn)]
unsafe fn extra_large_icons() -> Option<usize> {
    use windows_sys::{core::GUID, Win32::UI::Shell::SHGetImageList};
    let iid = GUID::from_u128(0x46EB5926_582E_4017_9FDF_E8998DAA0950); // IID_IImageList
    let mut p: *mut std::ffi::c_void = ptr::null_mut();
    (SHGetImageList(2, &iid, &mut p) >= 0 && !p.is_null()).then_some(p as usize)
}

/// Desktop icon size: 16, 32 or 48 px icons at the window's scale, with a grid to match. The rows keep the shell's icon numbers; the list
/// gets its own image list of that size (see `icons`), and falls back to the system's lists when it cannot be made.
#[allow(unsafe_op_in_unsafe_fn)]
pub(crate) unsafe fn apply_icon_size(list: HWND) {
    let size = view().size;
    let px = gdi::sc([16, 32, 48][size as usize]).max(1);
    let own = ImageList_Create(px, px, ILC_COLOR32 | ILC_MASK, 64, 64) as isize;
    let il = if own != 0 { own } else {
        let mut fi: SHFILEINFOW = std::mem::zeroed();
        let mut sys = |flag| SHGetFileInfoW(w("C:\\").as_ptr(), 0, &mut fi, size_of::<SHFILEINFOW>() as u32, SHGFI_SYSICONINDEX | flag);
        (match size {
            IconSize::Small => sys(SHGFI_SMALLICON),
            IconSize::Medium => sys(SHGFI_LARGEICON),
            IconSize::Large => extra_large_icons().unwrap_or_else(|| sys(SHGFI_LARGEICON)),
        }) as isize
    };
    put(list, LVM_SETIMAGELIST, LVSIL_NORMAL as usize, il);
    icons::adopt(own, px); // after the list view has the new one: the old own list goes
    let (cx, cy) = spacing(size);
    put(list, LVM_SETICONSPACING, 0, ((gdi::sc(cy) as isize) << 16) | gdi::sc(cx) as isize);
}
pub(crate) fn icons_hidden() -> bool { icons_marker().exists() }
pub(crate) fn set_icons_hidden(hide: bool) {
    let m = icons_marker();
    if hide { if let Some(d) = m.parent() { let _ = fs::create_dir_all(d); } let _ = fs::write(&m, "1"); } else { let _ = fs::remove_file(&m); }
    let list = ST.with_borrow(|st| st.list);
    unsafe { ShowWindow(list, if hide { SW_HIDE } else { SW_SHOW }) };
}

/// The drive letter of a path that starts with one (`C:\...`): the drive WinRust Disk is asked to scan.
pub(crate) fn drive_of(p: &Path) -> Option<char> {
    let s = p.to_string_lossy();
    let mut c = s.chars();
    match (c.next(), c.next()) { (Some(d), Some(':')) if d.is_ascii_alphabetic() => Some(d.to_ascii_uppercase()), _ => None }
}

/// Right click on the desktop: asks the bar to draw the design's menu at the pointer, with the state it has to show.
/// `false` (no bar, or one that cannot) = the caller shows its own GDI menu.
pub(crate) fn ask_bar() -> bool {
    let mut pt = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut pt) }; // screen pixels: the bar opens the menu on the monitor this point is on
    desk::clicked((pt.x, pt.y));
    let v = view();
    let drive = tool("winrust-disk").and_then(|_| drive_of(&cur_dir()));
    deskmenu::ask(&Request { at: (pt.x, pt.y), sort: v.sort, size: v.size, auto: v.auto, shown: !icons_hidden(), drive })
}

/// A folder on disk a console can start in.
fn console_dir(dir: &Path) -> bool { dir.is_absolute() && dir.is_dir() }

/// cmd's arguments to start in `dir`. Inside quotes only `%` still means something to cmd (file names cannot hold `"`): each
/// one goes outside the quotes as `^%`, so a folder named `%x%` is not expanded; /V:OFF keeps `!` plain.
fn cmd_args(dir: &str) -> String { format!("/V:OFF /k pushd \"{}\"", dir.replace('%', "\"^%\"")) }

/// PowerShell's command to go to `dir`: a single-quoted literal path, PowerShell's four single-quote characters doubled.
fn ps_cd(dir: &str) -> String {
    let q: String = dir.chars().flat_map(|c| if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') { vec![c, c] } else { vec![c] }).collect();
    format!("Set-Location -LiteralPath '{q}'")
}

/// cmd or Windows PowerShell as administrator in `dir` (Windows asks: UAC), by full path from System32. An elevated System32
/// program starts in System32 whatever folder is asked for, so the folder goes in its arguments.
fn open_admin(h: HWND, dir: &Path, ps: bool) {
    if !console_dir(dir) { return; }
    let mut sys = [0u16; 260];
    let n = unsafe { windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(sys.as_mut_ptr(), 260) } as usize;
    if n == 0 || n >= sys.len() { return; }
    let sys = PathBuf::from(String::from_utf16_lossy(&sys[..n]));
    let d = dir.to_string_lossy();
    let (exe, args) = if ps { (sys.join(r"WindowsPowerShell\v1.0\powershell.exe"), format!("-NoExit -Command \"{}\"", ps_cd(&d))) } else { (sys.join("cmd.exe"), cmd_args(&d)) };
    let (f, a, v, cwd) = (w(&exe.to_string_lossy()), w(&args), w("runas"), w(&d));
    let mut sei: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    sei.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    sei.hwnd = h;
    sei.lpVerb = v.as_ptr(); sei.lpFile = f.as_ptr(); sei.lpParameters = a.as_ptr(); sei.lpDirectory = cwd.as_ptr(); sei.nShow = SW_SHOWNORMAL;
    unsafe { ShellExecuteExW(&mut sei) }; // "No" in the prompt: nothing opens, nothing to report
}

/// What the bar's menu chose. The segments and the toggles carry the value they set.
pub(crate) fn command(h: HWND, cmd: Cmd) {
    let (list, dir, mut v) = (ST.with_borrow(|st| st.list), cur_dir(), view());
    let drop_cells = || { let _ = fs::remove_file(desk::pos_file()); }; // the next load lays every icon out again
    match cmd {
        // the new icons appear where the menu was opened, on whichever monitor that was
        Cmd::NewFolder => { desk::want_near_click(); new_entry(&dir, t!("Новая папка", "New folder", ja: "新しいフォルダー", pt: "Nova pasta", zh: "新建文件夹"), true) }
        Cmd::NewText => { desk::want_near_click(); new_entry(&dir, t!("Новый текстовый документ.txt", "New text document.txt", ja: "新しいテキスト ドキュメント.txt", pt: "Novo documento de texto.txt", zh: "新建文本文档.txt"), false) }
        Cmd::Paste => { desk::want_near_click(); paste(h, &dir) }
        Cmd::Sort(s) => { v.sort = s; set_view(v); SORT_COL.store(sort_col(s), Relaxed); SORT_ASC.store(true, Relaxed); drop_cells(); }
        Cmd::Size(s) => { v.size = s; set_view(v); unsafe { apply_icon_size(list) }; drop_cells(); } // the grid changes with the size
        Cmd::Auto(on) => {
            v.auto = on;
            set_view(v);
            if !on { desk::save(list); } // switched off: the icons stay where they are
        }
        Cmd::Show(on) => return set_icons_hidden(!on),
        Cmd::Refresh => {}
        Cmd::Disk => { // WinRust Disk takes the drive letter and asks for admin rights itself
            if let (Some(exe), Some(d)) = (tool("winrust-disk"), drive_of(&dir)) { let _ = std::process::Command::new(exe).arg(format!("{d}:")).spawn(); }
            return;
        }
        Cmd::Properties => return properties(&dir),
        Cmd::AdminConsole => return open_admin(h, &dir, false),
        Cmd::AdminPowerShell => return open_admin(h, &dir, true),
        // WinRust Settings' own page when it is installed, else Windows' (`settings::open`)
        Cmd::Display => return winrust_common::settings::open("ms-settings:display"),
        Cmd::Personalize => return winrust_common::settings::open("ms-settings:personalization"),
    }
    reload(h);
}

#[cfg(test)]
mod view_tests {
    use super::*;

    /// A folder name full of what cmd and PowerShell treat as code: both consoles must land in it and run nothing else. (Not
    /// elevated here: the same arguments, given to the same programs.)
    #[test]
    fn admin_consoles_take_any_folder_name_literally() {
        use std::os::windows::process::CommandExt;
        assert_eq!(ps_cd("a’b'c"), "Set-Location -LiteralPath 'a’’b''c'"); // the console output below is ASCII only
        let d = env::temp_dir().join(format!("rx {} a&b'c;d%PATH%e (f)^g!h$i`j", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        // the consoles print the long name: a temp dir given in 8.3 form (RUNNER~1 on CI) is spelled out first
        let d = PathBuf::from(fs::canonicalize(&d).unwrap().to_string_lossy().trim_start_matches(r"\\?\"));
        let sys = PathBuf::from(env::var_os("SystemRoot").unwrap()).join("System32");
        let ds = d.to_string_lossy().into_owned();
        let out = std::process::Command::new(sys.join("cmd.exe")).raw_arg(format!("{} && cd", cmd_args(&ds))).stdin(std::process::Stdio::null()).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).lines().find(|l| !l.trim().is_empty()).map(str::trim), Some(ds.as_str()));
        let out = std::process::Command::new(sys.join(r"WindowsPowerShell\v1.0\powershell.exe"))
            .raw_arg(format!("-NoProfile -Command \"{}; (Get-Location).Path\"", ps_cd(&ds)))
            .stdin(std::process::Stdio::null()).output().unwrap();
        assert!(console_dir(&d));
        let _ = fs::remove_dir(&d);
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), ds);
        assert!(!console_dir(Path::new(r"Portable devices\Phone")) && !console_dir(&d));
    }

    #[test]
    fn without_a_view_file_the_old_marker_decides_the_size() {
        assert_eq!(View::parse("", false), View { sort: Sort::Name, size: IconSize::Medium, auto: false }); // the old default: 32 px
        assert_eq!(View::parse("", true).size, IconSize::Small); // the old small-icons marker
        assert_eq!(View::parse("garbage\n=\nsort\n", false), View::default());
    }

    #[test]
    fn the_view_file_wins_and_round_trips() {
        let v = View { sort: Sort::Size, size: IconSize::Large, auto: true };
        assert_eq!(View::parse(&v.to_text(), true), v); // even over the marker
        assert_eq!(View::parse("size=small\nauto=1\nsort=date", false), View { sort: Sort::Date, size: IconSize::Small, auto: true });
        assert_eq!(View::parse("size=huge\nsort=type\nauto=yes", true), View { size: IconSize::Small, ..View::default() }); // unknown values are left alone
    }

    #[test]
    fn the_old_menus_size_item_goes_between_small_and_the_default() {
        let v = View::default();
        assert_eq!(v.toggled_small().size, IconSize::Small);
        assert_eq!(v.toggled_small().toggled_small().size, IconSize::Medium);
        assert_eq!(View { size: IconSize::Large, ..v }.toggled_small().size, IconSize::Small);
    }

    #[test]
    fn disk_usage_scans_the_drive_the_desktop_folder_is_on() {
        assert_eq!(drive_of(Path::new(r"C:\Users\a\Desktop")), Some('C'));
        assert_eq!(drive_of(Path::new(r"d:\x")), Some('D'));
        assert_eq!(drive_of(Path::new(r"\\server\share\Desktop")), None);
        assert_eq!(drive_of(Path::new("")), None);
    }
}

/// Wallpaper for the desktop window.
pub(crate) mod wall;

/// The video wallpaper: a decoder thread and the checks of when it is worth playing.
pub(crate) mod video;

/// The desktop's own logic: icons stay where the user puts them (positions saved per name), dropping one onto a folder
/// icon moves it into the folder, and a host window for Wallpaper Engine (it draws behind the icons).
pub(crate) mod desk;

pub(crate) mod gdi; // the old GDI look: the system scale, rounded fills and text for the menu below, dark system menus
mod menu; // the desktop's own menu (when the bar does not draw it), painted in our colours
mod droptarget; // files dropped onto the desktop or one of its folder icons
mod icons; // the icons at the size the screen needs, sharp, and the picture of an icon drag
mod window; // the window itself: the icon list, keys, menus, renames, drags
pub(crate) use window::*;

use windows::Win32::{System::Com::CoTaskMemFree, UI::Shell::{FOLDERID_Desktop, FOLDERID_PublicDesktop, SHGetKnownFolderPath, KF_FLAG_DEFAULT}};
use std::ffi::c_void;

/// [user Desktop, public Desktop] (the user one may be redirected, e.g. to OneDrive).
pub(crate) fn desktop_dirs() -> Vec<PathBuf> {
        // a seam for the hidden-desktop probe (tests/desktop_probe.rs): a made-up folder is the whole desktop, so the probe can
        // add, rename and delete files without touching the user's own
        if let Some(d) = env::var_os("RX_DESKTOP_DIR").filter(|d| !d.is_empty()) { return vec![PathBuf::from(d)]; }
        [&FOLDERID_Desktop, &FOLDERID_PublicDesktop].iter().filter_map(|id| unsafe {
            let p = SHGetKnownFolderPath(*id, KF_FLAG_DEFAULT, None).ok()?;
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as *const c_void));
            s.map(PathBuf::from)
        }).collect()
    }

#[allow(unsafe_op_in_unsafe_fn)]
pub(crate) unsafe fn setup_list(h: HWND, list: HWND, inst: HINSTANCE, fi: &mut SHFILEINFOW) {
                    SORT_COL.store(sort_col(view().sort), Relaxed); // the order the bar's menu chose last time
                    // system large icons; indexes are shared with the small list, so icon_of() works unchanged
                    let big = SHGetFileInfoW(w("C:\\").as_ptr(), 0, fi, size_of::<SHFILEINFOW>() as u32, SHGFI_SYSICONINDEX | SHGFI_LARGEICON);
                    put(list, LVM_SETIMAGELIST, LVSIL_NORMAL as usize, big as isize);
                    apply_icon_size(list);
                    // transparent background (the desktop paints it) and shadowed labels, readable on light wallpapers too
                    let ex = LVS_EX_TRANSPARENTBKGND | 0x0080_0000; // LVS_EX_TRANSPARENTSHADOWTEXT
                    put(list, LVM_SETEXTENDEDLISTVIEWSTYLE, ex as usize, ex as isize);
                    for msg in [LVM_SETBKCOLOR, LVM_SETTEXTBKCOLOR] { put(list, msg, 0, CLR_NONE); }
                    put(list, LVM_SETTEXTCOLOR, 0, 0x00FF_FFFF);
                    reload_wall();
                    // grey (not ClearType) smoothing: on a live wallpaper the labels sit on a colour key, where ClearType leaves coloured fringes
                    set_label_font(list);
                    // like explorer's desktop: wallpaper apps look for a SHELLDLL_DefView under Progman
                    CreateWindowExW(0, w("SHELLDLL_DefView").as_ptr(), ptr::null(), WS_CHILD, 0, 0, 0, 0, h, 0 as _, inst, ptr::null());
                    SetTimer(h, 7, 2000, None); // live wallpaper on / off (desk::check_live)
                    video_reload(h); // the built-in video wallpaper, if the user chose one
}

thread_local! {
    /// The font of the icon labels (ours: it is made again when the scale changes).
    static LABEL_FONT: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
}

/// The icon labels' font at the current scale; the one made before is deleted once the list has the new one.
#[allow(unsafe_op_in_unsafe_fn)]
pub(crate) unsafe fn set_label_font(list: HWND) {
    use windows_sys::Win32::Graphics::Gdi::{CreateFontW, DeleteObject};
    let f = CreateFontW(-gdi::sc(13), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 4, 0, w(gdi::ui_face()).as_ptr()) as isize;
    put(list, WM_SETFONT, f as usize, 1);
    let old = LABEL_FONT.replace(f);
    if old != 0 { DeleteObject(old as _); }
}

fn register_resident() {
    // the standard folders whether they are pinned or not, then the other pins
    let mut dirs: Vec<PathBuf> = pins::known_dirs().into_iter().flatten().collect();
    for p in pins::pins() {
        if !dirs.contains(&p) { dirs.push(p); }
    }
    shellwin::register_resident(&dirs);
}

thread_local! {
    /// The thread that holds the shell-window stand-ins (`start_resident`), joined on the way out.
    static RESIDENT: std::cell::RefCell<Option<(u32, std::thread::JoinHandle<()>)>> = const { std::cell::RefCell::new(None) };
}

/// The stand-ins for "Show in folder" (`shellwin::register_resident`) go into the shell's window list from a thread of their own,
/// started once the desktop window is shown. Reaching that list is a call into Explorer (or a wait for it to start, during an
/// install or while it restarts), which can take a long time; on the window's thread it once kept the desktop from ever being
/// shown. The thread is a COM apartment with its own message loop, so the shell's calls into the stand-ins are answered there.
pub(crate) fn start_resident() {
    use windows::Win32::System::{Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize}, Threading::GetCurrentThreadId};
    let (tx, rx) = std::sync::mpsc::channel();
    let Ok(t) = std::thread::Builder::new().name("shell-windows".into()).spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let mut msg = std::mem::zeroed();
        PeekMessageW(&mut msg, 0 as _, 0, 0, PM_NOREMOVE); // the queue exists before anyone may post WM_QUIT to it
        let _ = tx.send(GetCurrentThreadId());
        register_resident();
        while GetMessageW(&mut msg, 0 as _, 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        shellwin::revoke();
        CoUninitialize();
    }) else { return };
    if let Ok(tid) = rx.recv() { RESIDENT.set(Some((tid, t))); }
}

/// The desktop is closing: the stand-ins leave the shell's list (waiting at most two seconds for a shell that does not answer).
pub(crate) fn stop_resident() {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{Foundation::HANDLE, System::Threading::WaitForSingleObject};
    let Some((tid, t)) = RESIDENT.take() else { return };
    unsafe {
        PostThreadMessageW(tid, WM_QUIT, 0, 0);
        WaitForSingleObject(HANDLE(t.as_raw_handle()), 2000);
    }
}

#[allow(unsafe_op_in_unsafe_fn)]
pub(crate) unsafe fn create_window(inst: HINSTANCE, bg: windows_sys::Win32::Graphics::Gdi::HBRUSH) {
            // the whole screen: it paints the wallpaper too; the icon list sits above the bar (desk_top / desk_bottom)
            // class "Progman" like explorer's desktop, so Wallpaper Engine & co. find it; title "rs-desktop" tells it apart
            // from explorer's ("Program Manager") for rs-shell
            let pm = w("Progman");
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: inst, lpszClassName: pm.as_ptr(), hCursor: LoadCursorW(0 as _, IDC_ARROW), hIcon: LoadIconW(inst, 1 as _), hbrBackground: bg, ..std::mem::zeroed() });
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(desk::workerw_proc), hInstance: inst, lpszClassName: w("WorkerW").as_ptr(), ..std::mem::zeroed() });
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(DefWindowProcW), hInstance: inst, lpszClassName: w("SHELLDLL_DefView").as_ptr(), ..std::mem::zeroed() });
            let (vx, vy, vw, vh) = virt(); // every monitor: the wallpaper reaches the secondary ones too (#67)
            let d = CreateWindowExW(WS_EX_TOOLWINDOW, pm.as_ptr(), w("rs-desktop").as_ptr(), WS_POPUP, vx, vy, vw, vh, 0 as _, 0 as _, inst, ptr::null());
            ChangeWindowMessageFilterEx(d, deskmenu::cmd_msg(), MSGFLT_ALLOW, ptr::null_mut()); // the bar may run elevated, we do not: UIPI would drop its choice
            SetWindowPos(d, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            start_resident(); // only now, with the window up: nothing the shell does can keep the desktop from being shown
}
