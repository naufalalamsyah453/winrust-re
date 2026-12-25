// rust-explorer [path]  — file manager window (Explorer replacement), in the Obsidian design on winrust-ui (src/fm/: its host window,
// Direct2D, tabs in the caption, toolbar with breadcrumbs / search / view switch, sidebar with Quick access and drives, the table or the
// tiles, preview pane). The shell does what it did: IFileOperation (recycle bin / undo / elevation prompts), the bar's menu for files
// and folders (the shell's own items, drawn by the bar), OLE drag and drop, copy / pack / unpack jobs with progress, archives as folders.
// Keys: Enter open, Backspace up, F2 rename, Del recycle, Shift+Del delete for good (asks first), Ctrl+C/X/V copy/cut/paste, Ctrl+Shift+N new folder,
// Ctrl+N or Ctrl+T new tab, Ctrl+W/Tab tabs (Ctrl+W on the last tab closes the window), Ctrl+M thumbnails, Ctrl+L/F4 address bar, Ctrl+F or "? terms" in the bar = instant search through the rs service, right click / Menu key = shell context menu.
// Clipboard is the system one (Ctrl+C/X/V interoperate with Explorer). Also: Alt+Left/Right back/forward, Alt+Up up,
// Alt+Enter properties, F5 refresh, Ctrl+H hidden files, click a column header to sort, right click on empty space = folder menu,
// middle click on a folder = open it in a new tab, Space = a quick look at a file (the preview pane when there is none).
// shortcuts: folders are listed with FindFirstFileExW (listing.rs), the Size of a folder is filled in by a worker (read_dir, no cache),
// icons are drawn from the design's set (the shell's own only for exe/lnk/ico/url/scr), thumbnails: one background thread, no disk cache,
// search blocks the UI while it waits for the service (no async), the service pipe is admin-only so run as admin,
// tabs remember only the folder (no selection/scroll); safe eject is limited to uniquely identified removable-media disks.
// upgrade: each of those one at a time; then register as the folder-open handler.
// rust-explorer --render <png> state=<name> | --render-all <dir> | --bench | --selftest: the window on a made-up machine (no real folder,
//   never the desktop), see src/fm/demo.rs and src/fm/check.rs.
// rust-explorer --bin  (or the bin's own address: shell:RecycleBinFolder, ::{645FF040-5081-101B-9F08-00AA002F954E})  - the file manager on
//   the Recycle Bin: a place of its own like This PC (src/fm/bin.rs, src/recycle.rs); the desktop's bin icon opens it.
// rust-explorer --desktop  - the desktop for rs-shell: borderless bottom-most color-keyed window with the Desktop folders
//   (user + public) as big icons over the wallpaper it paints itself (without explorer nothing else does): reads the BMP
//   that rs-shell converts into %LOCALAPPDATA%\rs-shell\wallpaper.bmp, "fill" style (src/desktop.rs, src/desktop/).
//   shortcuts: icon labels are always white, items from the public desktop can't be renamed.
#![windows_subsystem = "windows"]
use std::{cell::RefCell, env, fs, os::windows::fs::MetadataExt, path::{Path, PathBuf}, ptr, sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed}};
use winrust_common::{t, tf};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::{GetStockObject, InvalidateRect}, System::LibraryLoader::GetModuleHandleW, UI::{Controls::*, Input::KeyboardAndMouse::{GetKeyState, SetFocus, VK_CONTROL, VK_SHIFT}, Shell::*, WindowsAndMessaging::*}};

mod desktop; // the desktop (`--desktop`): wallpaper, icon list, its menu and drops
use desktop::*;

mod natural; // names in natural order (file2 before file10)
mod listing; // a folder listed in one pass with FindFirstFileExW (large fetch)
mod longpath; // the \\?\ form of a path past MAX_PATH, for the Win32 calls that take a plain path
mod zipx; // our own ZIP engine (deflate, inflate, container)
mod transfer_popup;
mod eject;
mod network_map;
mod portable_devices; // Read-only WPD device and storage browser
mod jobs; // our own copier, ZIP packer, ZIP/7z unpacker (background, progress in the status line)
mod shellwin; // registers the window as a shell window: "Show in folder" from other apps selects the file
mod shellmenu; // the bar's menu for files and folders: the shell's items offered to it, what it chooses run here
mod power; // the desktop's Alt+F4: shut down, restart, sleep, sign out
mod watch; // a folder watcher: the window and the desktop list the folder again when something in it changed
mod fm; // the file manager window (winrust-ui): tabs, toolbar, sidebar, table, preview
mod rows; // a folder's rows: listing, order, date groups, the texts of the columns
mod files; // open, run as administrator, properties, new, paste; files out of a .zip
mod videotrim; // the video wallpaper's trimmer and preview (--wallpaper-video)
mod filedialogs; // WinRust-owned Properties and Open with windows
mod properties; // detailed filesystem property pages
mod gate; // one start at a time for a file, and whether it is still starting
mod search; // the rust-search services, or a walk of the folder
mod sh; // the shell through COM: file operations, the clipboard, drag and drop
mod pins; // the folders pinned to Quick access
mod recycle; // the Recycle Bin: what is in it, restoring, deleting for good (the file manager's place and the desktop's icon)
use rows::*;
use files::*;
use search::*;

static DESKTOP: AtomicBool = AtomicBool::new(false);
fn desk() -> bool { DESKTOP.load(Relaxed) }

/// Command line -> (folder to open, file to select there). Understands `/select,"C:\a\b.txt"` (what browsers and other
/// apps pass for "show in folder"), a plain folder, or a plain file path (its folder, file selected).
fn start_target() -> (PathBuf, Option<String>) { launch_target(env::args().skip(1).collect()) }

/// `start_target` of the given arguments: the addresses of This PC open its page, the rest is a folder or a file.
fn launch_target(args: Vec<String>) -> (PathBuf, Option<String>) {
    if namespace_of(args.iter().cloned()).is_some_and(|t| fm::model::is_pc_address(&t)) { return (fm::model::pc_dir(), None); }
    parse_start_target(args.into_iter())
}

/// What `start_target` makes of the arguments, in every form Explorer takes: `/n,` `/e,` `/separate,` `/reuse,` (ignored), `/root,path`,
/// `/select,path`, `/select path`, `--select,path`, `--select=path`; a path with spaces that was not quoted arrives split over several
/// arguments and is put together again; `D:` is `D:\`. A selected path opens its folder with the item picked, also when it is a folder.
fn parse_start_target(args: impl Iterator<Item = String>) -> (PathBuf, Option<String>) {
    let (mut select, mut parts) = (false, Vec::<String>::new());
    for raw in args {
        let mut s = raw.trim();
        // the switches only stand before the path: what follows its first word is the rest of it
        if parts.is_empty() { let (sel, rest) = explorer_switches(s); select |= sel; s = rest; }
        let s = s.trim_matches('"');
        if !s.is_empty() { parts.push(s.to_string()); }
    }
    let p = launch_path(&parts.join(" "));
    if p.as_os_str().is_empty() { return (PathBuf::from("C:\\"), None); }
    match (p.is_file() || select, p.parent(), p.file_name()) {
        (true, Some(d), Some(n)) => (d.to_path_buf(), Some(n.to_string_lossy().into_owned())),
        _ => (p, None),
    }
}

/// One argument without the switches of Explorer in front of its path: (whether it was a `select`, what is left).
fn explorer_switches(mut s: &str) -> (bool, &str) {
    let mut select = false;
    loop {
        let low = s.to_ascii_lowercase(); // the same byte offsets as `s`
        if let Some(sw) = ["/n,", "/e,", "/separate,", "/reuse,"].iter().find(|sw| low.starts_with(**sw)) {
            s = s[sw.len()..].trim_start();
        } else if ["/n", "/e", "/separate", "/reuse"].contains(&low.as_str()) {
            return (select, "");
        } else if ["/select", "--select"].contains(&low.as_str()) {
            return (true, ""); // the path is the next argument
        } else if let Some(sw) = ["/select,", "--select,", "--select="].iter().find(|sw| low.starts_with(**sw)) {
            select = true;
            return (select, s[sw.len()..].trim_start());
        } else if low.starts_with("/root,") {
            return (select, s[6..].trim_start());
        } else {
            return (select, s);
        }
    }
}

/// The path of a command line: no quotes, no closing slash, and a bare drive (`D:`) is the drive's root.
fn launch_path(raw: &str) -> PathBuf {
    let s = raw.trim().trim_matches('"');
    let bare = s.trim_end_matches(['\\', '/']);
    match bare.as_bytes() {
        [_, b':'] => PathBuf::from(format!("{bare}\\")),
        [] => PathBuf::from(s),
        _ => PathBuf::from(bare),
    }
}
use winrust_common::wide as w;

fn put(h: HWND, msg: u32, wp: usize, lp: isize) -> isize { unsafe { SendMessageW(h, msg, wp, lp) } }

fn wstr(p: *const u16) -> String {
    let mut n = 0;
    while unsafe { *p.add(n) } != 0 { n += 1; }
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, n) })
}

/// Control Panel and the like arrive as shell addresses (`::{GUID}`, `shell:...`), not folders: not ours to show (#85, #80, #70).
/// This PC and the Recycle Bin are the exceptions, they are places of our window.
fn namespace_of(mut args: impl Iterator<Item = String>) -> Option<String> {
    args.find_map(|a| {
        let t = a.trim_matches('"').rsplit(',').next().unwrap_or("").to_string(); // `/e,::{...}`
        let l = t.to_lowercase();
        (l.starts_with("::{") || l.starts_with("shell:")).then_some(t)
    })
}

/// The shell address among the arguments that is not ours to show (the bin is told apart by the caller).
fn foreign_namespace(args: &[String]) -> Option<String> { namespace_of(args.iter().cloned()).filter(|t| !fm::model::is_pc_address(t)) }

/// The Recycle Bin on the command line: `--bin`, or its own address (`::{645FF040-...}`, `shell:RecycleBinFolder`, `/e,::{...}`) from
/// Start, a shortcut or another program.
fn bin_wanted() -> bool {
    env::args().skip(1).any(|a| a == "--bin" || recycle::is_address(a.trim_matches('"').rsplit(',').next().unwrap_or("")))
}

/// `lang=ru` (or en, ja, pt, zh) among the arguments of a render: its language, for this process only (the renders are English otherwise,
/// whatever the machine says: the design is).
fn render_language(args: &[String]) {
    if !args.iter().any(|a| matches!(a.as_str(), "--render" | "--render-all" | "--bench" | "--selftest")) { return; }
    let lang = args.iter().find_map(|a| a.strip_prefix("lang=")).map_or(winrust_common::Lang::En, winrust_common::Lang::parse);
    winrust_common::use_lang(lang);
}

fn main() {
    winrust_common::crash::install("rust-explorer"); // a panic leaves its message in %LOCALAPPDATA%\WinRust\crash.log before the abort
    // The renders, the benchmark and the self-tests come first of all: they run on a made-up machine (no folder of this one is read,
    // nothing is changed), and the window they make is never the desktop.
    let args: Vec<String> = env::args().skip(1).collect();
    if let [mode, path] = args.as_slice() {
        if matches!(mode.as_str(), "--file-properties" | "--choose-app") {
            filedialogs::run(mode == "--choose-app", PathBuf::from(path));
            return;
        }
    }
    if args.first().map(String::as_str) == Some("--wallpaper-video") {
        videotrim::run();
        return;
    }
    if args.first().map(String::as_str) == Some("--settings") {
        // the desktop's helper for a Windows Settings page: it must not be the desktop process, which the lend ends
        return winrust_common::settings::open_and_wait(args.get(1).map_or("", String::as_str));
    }
    render_language(&args);
    if let Some(code) = fm::check::cli(&args).or_else(|| winrust_ui::render::cli(&args, fm::demo::demo, &fm::demo::STATES)) {
        winrust_ui::window::quit(code as u32);
    }
    let bin = bin_wanted();
    if let Some(t) = foreign_namespace(&args).filter(|_| !bin) {
        // control.exe opens its own window; explorer.exe given a namespace address opens it directly (no folder verb involved)
        // Only the "open" verb of folders is ours: control.exe and explorer.exe <address> both come back here through it
        // (an endless control.exe <-> rust-explorer loop, flickering cursor). The "explore" verb still has Explorer's own
        // handler, so it shows the panel / Recycle Bin in a real Explorer window. The hop mark stops any loop that remains.
        if env::var_os("RX_NS_HOP").is_none() {
            let addr = if t.starts_with("::") { format!("shell:{t}") } else { t };
            unsafe { env::set_var("RX_NS_HOP", "1") }; // inherited by whatever the shell starts from here
            let (f, v) = (w(&addr), w("explore"));
            let mut sei: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
            sei.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
            sei.fMask = 0x0000_0100 | 0x0000_0400; // SEE_MASK_NOASYNC (we exit right after) | SEE_MASK_FLAG_NO_UI
            sei.lpVerb = v.as_ptr();
            sei.lpFile = f.as_ptr();
            sei.nShow = SW_SHOWNORMAL;
            unsafe { ShellExecuteExW(&mut sei) };
        }
        return;
    }
    sh::init();
    // the file manager window: winrust-ui (its own host, device and message loop); only the desktop below is this file's own window
    if args.first().map(String::as_str) != Some("--desktop") {
        let (dir, pick) = if bin { (fm::model::bin_dir(), None) } else { start_target() };
        let code = fm::open(dir, pick);
        winrust_ui::window::quit(code as u32);
    }
    // a Progman window of ours up before Explorer's kept a sign-in Explorer from becoming the shell (no Settings, no Win+I)
    winrust_common::settings::wait_for_explorer(std::time::Duration::from_secs(45));
    unsafe {
        SetProcessDPIAware(); // sharp text at any scaling; every size below goes through gdi::sc
        gdi::init_scale();
        gdi::gdiplus_start(); // the menus' rounded fills
        gdi::dark_mode();
        InitCommonControlsEx(&INITCOMMONCONTROLSEX { dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32, dwICC: ICC_LISTVIEW_CLASSES });
        let inst = GetModuleHandleW(ptr::null());
        // desktop without a wallpaper file shows black, not window white
        // desktop: COLOR_BACKGROUND, the user's solid colour when there is no picture, never black (#108, #111)
        let bg = windows_sys::Win32::Graphics::Gdi::GetSysColorBrush(1) as _;
        DESKTOP.store(true, Relaxed);
        desktop::create_window(inst, bg);
        let mut msg = std::mem::zeroed();
        while GetMessageW(&mut msg, 0 as _, 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> { a.iter().map(ToString::to_string).collect() }

    #[test]
    fn show_in_folder_selects_the_item_in_every_form_explorer_takes() {
        let parse = |a: &[&str]| parse_start_target(a.iter().map(ToString::to_string));
        let sel = |d: &str, n: &str| (PathBuf::from(d), Some(n.to_string()));
        assert_eq!(parse(&[r"/select,C:\Users\Alice\file.txt"]), sel(r"C:\Users\Alice", "file.txt"));
        assert_eq!(parse(&["/select", r"C:\Users\Alice\My Folder"]), sel(r"C:\Users\Alice", "My Folder"));
        assert_eq!(parse(&["/n", r#"/select,"D:\Media\clip.mp4""#]), sel(r"D:\Media", "clip.mp4"));
        assert_eq!(parse(&["/n,", "/e,", r"/SELECT,D:\Media\clip.mp4"]), sel(r"D:\Media", "clip.mp4"));
        assert_eq!(parse(&[r"/e,/select,D:\Projects\WinRust\"]), sel(r"D:\Projects", "WinRust"));
        assert_eq!(parse(&["--select,C:\\x\\a.txt"]), sel(r"C:\x", "a.txt"));
        assert_eq!(parse(&["--select", r"C:\x\a.txt"]), sel(r"C:\x", "a.txt"));
        assert_eq!(parse(&[r"--select=C:\Program", r"Files\App\app.exe"]), sel(r"C:\Program Files\App", "app.exe"));
        assert_eq!(parse(&["/separate,/select,", r"C:\x\a.txt"]), sel(r"C:\x", "a.txt"));
        // the switches that only open a folder, and the shapes of the folder itself
        assert_eq!(parse(&[r"/root,C:\Windows"]), (PathBuf::from(r"C:\Windows"), None));
        assert_eq!(parse(&["/e,", r"D:\Folder\"]), (PathBuf::from(r"D:\Folder"), None));
        assert_eq!(parse(&["/reuse,D:"]), (PathBuf::from(r"D:\"), None));
        assert_eq!(parse(&[r"C:\"]), (PathBuf::from(r"C:\"), None));
        assert_eq!(parse(&[r"\\server\share\"]), (PathBuf::from(r"\\server\share"), None));
        assert_eq!(parse(&[]), (PathBuf::from(r"C:\"), None));
        assert_eq!(parse(&["/n"]), (PathBuf::from(r"C:\"), None));
    }

    #[test]
    fn the_addresses_of_this_pc_open_our_page_and_every_other_shell_address_still_goes_to_explorer() {
        for a in [&["shell:MyComputerFolder"][..], &["SHELL:mycomputerfolder"], &["/e,::{20d04fe0-3aea-1069-a2d8-08002b30309d}"], &["\"shell:::{20D04FE0-3AEA-1069-A2D8-08002B30309D}\""], &["/n,", "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"]] {
            assert_eq!(launch_target(args(a)), (fm::model::pc_dir(), None), "{a:?}");
            assert_eq!(foreign_namespace(&args(a)), None, "{a:?}: not handed on, or Explorer would open it");
        }
        // the loop guard and control.exe's protection work on what is left
        for a in ["shell:ControlPanelFolder", "::{26EE0668-A00A-44D7-9371-BEB064C98683}", "shell:MyComputerFolder\\", "shell:::{20D04FE0-3AEA-1069-A2D8-08002B30309D}x"] {
            assert_eq!(foreign_namespace(&args(&[a])).as_deref(), Some(a), "{a}");
        }
        assert_eq!(foreign_namespace(&args(&[r"C:\Users"])), None);
    }
}