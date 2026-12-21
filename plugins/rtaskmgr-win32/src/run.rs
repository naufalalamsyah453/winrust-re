//! "Run new task": what a typed line means, what it will open, and how it is started. Nothing here knows the window: the dialog is
//! `app/rundlg.rs`, and the tests read only the parsing.
//!
//! The Task Manager usually runs as administrator, and what is started from it must not. So an elevated Task Manager starts its own exe
//! once more with the session's normal token (`launch::session_process`: sihost's, as the bar's programs get it), `--open <window>
//! <line>`, and that copy asks the shell; its exit code is the shell's error. A program that wants rights of its own (regedit) asks for
//! them there, as from the desktop. When there is no such token nothing is started, rather than something elevated.
use std::path::{Path, PathBuf};

use winrust_common::{launch, reg, settings, wide};

/// What a line opens, as far as it can be told before it is opened (the icon of the field and the line under it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Look {
    /// A program, with its name ("" when there is none to show).
    App(String),
    Dir,
    /// An address, with the name of the browser.
    Web(String),
    Doc,
}

/// How a start ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// `admin`: it was started with administrator rights (a folder or an address never is, whatever was asked).
    Started { admin: bool },
    /// The user said no to the administrator prompt.
    Declined,
    Failed,
}

/// What the worker threads of the dialog have to tell it (`Machine::run_events`).
#[derive(Clone, Debug)]
pub enum RunEv {
    Look(String, Option<Look>),
    /// The start number `serial` of this line ended.
    Done(u32, String, Outcome),
    /// The file picked with "Browse", None when the dialog was closed.
    Browsed(Option<String>),
}

/// The first argument of the copy that opens a line for an elevated one.
pub const OPEN: &str = "--open";

const CANCELLED: u32 = 1223;
const NOT_FOUND: u32 = 2;

/// Expands %VARIABLES% (unknown ones stay as typed).
fn expand(s: &str) -> String {
    let (mut out, mut rest) = (String::new(), s);
    while let Some(a) = rest.find('%') {
        out.push_str(&rest[..a]);
        let after = &rest[a + 1..];
        match after.find('%').filter(|&b| b > 0).and_then(|b| std::env::var(&after[..b]).ok().map(|v| (b, v))) {
            Some((b, v)) => {
                out.push_str(&v);
                rest = &after[b + 1..];
            }
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out + rest
}

/// The scheme of an address (`https`, `shell`, `ms-settings`), lower case; a drive letter is none.
fn scheme(s: &str) -> Option<String> {
    let (k, _) = s.split_once(':')?;
    (k.len() > 1 && k.chars().all(|c| c.is_ascii_alphanumeric() || "-+.".contains(c))).then(|| k.to_ascii_lowercase())
}

fn is_www(s: &str) -> bool {
    s.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("www."))
}

/// A line as (what to open, its arguments). A quoted first part is the file; an address is taken whole; so is an unquoted path with
/// spaces that is there (`C:\Program Files\App\app.exe /x`: the longest beginning that is a file, the rest is its arguments); otherwise
/// the first word is the program. `probe` says what is at a path: a folder (`Some(true)`), a file, or nothing.
fn split(line: &str, probe: impl Fn(&str) -> Option<bool>) -> (String, String) {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix('"') {
        let (file, args) = rest.split_once('"').unwrap_or((rest, ""));
        return (file.trim().to_string(), args.trim().to_string());
    }
    let whole = || (line.to_string(), String::new());
    let Some((first, args)) = line.split_once(char::is_whitespace) else { return whole() };
    if scheme(line).is_some() || is_www(line) || probe(line).is_some() {
        return whole();
    }
    if first.contains(['\\', '/']) {
        for (i, _) in line.char_indices().rev().filter(|(_, c)| c.is_whitespace()) {
            let file = line[..i].trim_end();
            if probe(file) == Some(false) || probe(&format!("{file}.exe")) == Some(false) {
                return (file.to_string(), line[i..].trim().to_string());
            }
        }
    }
    if probe(first) == Some(true) {
        return whole(); // `C:\My thing.txt` that is not there is no wish to open the folder `C:\My`
    }
    (first.to_string(), args.trim().to_string())
}

/// The folder a started program works in, and the one a relative path is of: the user's own, not the Task Manager's.
fn home() -> PathBuf {
    std::env::var_os("USERPROFILE").map_or_else(std::env::temp_dir, PathBuf::from)
}

/// A path of another computer: asking about it can take half a minute when that one is off.
fn remote(p: &str) -> bool {
    if p.starts_with(r"\\") || p.starts_with("//") {
        return true;
    }
    const DRIVE_REMOTE: u32 = 4;
    let Some(drive) = p.get(..2).filter(|d| d.ends_with(':')) else { return false };
    // SAFETY: a plain query of a drive's kind; the text outlives it.
    unsafe { winapi::um::fileapi::GetDriveTypeW(wide(&format!("{drive}\\")).as_ptr()) == DRIVE_REMOTE }
}

/// What is at `p`: a folder, a file or nothing. The link itself counts as the file: the app aliases of `WindowsApps` (`wt.exe`) lead
/// nowhere a file could be read.
fn probe(p: &str) -> Option<bool> {
    let p = home().join(p);
    if p.is_dir() { Some(true) } else { p.symlink_metadata().is_ok().then_some(false) }
}

fn is_program(p: &str) -> bool {
    launch::is_program(p) || Path::new(p).extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
}

/// The program that is started by a bare name: in Windows' own folders, on PATH, or registered under App Paths (`winword`).
fn find(name: &str) -> Option<PathBuf> {
    if name.is_empty() || name.contains(['\\', '/', ':']) {
        return None;
    }
    let names: Vec<String> = if Path::new(name).extension().is_some() && launch::is_program(name) { vec![name.to_string()] } else { ["exe", "com", "bat", "cmd"].iter().map(|e| format!("{name}.{e}")).collect() };
    let win = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()));
    let path = std::env::var_os("PATH").unwrap_or_default();
    let dirs = [win.join("System32"), win].into_iter().chain(std::env::split_paths(&path).filter(|d| d.is_absolute()));
    if let Some(p) = dirs.flat_map(|d| names.iter().map(move |n| d.join(n)).collect::<Vec<_>>()).find(|p| p.symlink_metadata().is_ok_and(|m| !m.is_dir())) {
        return Some(p);
    }
    ["HKCU", "HKLM"].iter().find_map(|root| reg::get_text(&format!(r"{root}\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\{}", names[0]), "")).map(|p| PathBuf::from(expand(p.trim().trim_matches('"')))).filter(|p| p.is_file())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    App,
    Dir,
    Web,
    Doc,
}

/// What `file` is, and the program's path when it is one. A path on the network is told by its name alone.
fn kind(file: &str) -> Option<(Kind, PathBuf)> {
    if file.is_empty() {
        return None;
    }
    let none = PathBuf::new();
    if is_www(file) {
        return Some((Kind::Web, none));
    }
    if file.starts_with("::") {
        return Some((Kind::Dir, none));
    }
    if let Some(s) = scheme(file) {
        return Some(match s.as_str() {
            "http" | "https" => (Kind::Web, none),
            "ms-settings" => (Kind::App, none),
            "shell" if file.to_ascii_lowercase().starts_with(r"shell:appsfolder\") => (Kind::App, none),
            "shell" => (Kind::Dir, none),
            _ => (Kind::Doc, none),
        });
    }
    if remote(file) {
        let k = if is_program(file) { Kind::App } else if Path::new(file).extension().is_some() { Kind::Doc } else { Kind::Dir };
        return Some((k, none));
    }
    if let Some(p) = find(file) {
        return Some((Kind::App, p));
    }
    Some(match probe(file)? {
        true => (Kind::Dir, none),
        false if is_program(file) => (Kind::App, home().join(file)),
        false => (Kind::Doc, none),
    })
}

/// The default browser's name, as Windows' Settings show it.
fn browser() -> String {
    use windows_sys::Win32::UI::Shell::AssocQueryStringW;
    const NOTRUNCATE: u32 = 0x20;
    const IS_PROTOCOL: u32 = 0x1000;
    const FRIENDLY_APP_NAME: i32 = 4;
    let mut buf = [0u16; 260];
    let mut n = buf.len() as u32;
    // SAFETY: the text goes into a local buffer of the size given.
    let rc = unsafe { AssocQueryStringW(NOTRUNCATE | IS_PROTOCOL, FRIENDLY_APP_NAME, wide("https").as_ptr(), std::ptr::null(), buf.as_mut_ptr(), &mut n) };
    if rc == 0 { winrust_common::from_wide(&buf) } else { String::new() }
}

/// What `line` opens; None when nothing of that name is known. Reads the disk and the registry: not for the window's thread.
pub fn look(line: &str) -> Option<Look> {
    let (file, _) = split(&expand(line), |p| if remote(p) { None } else { probe(p) });
    Some(match kind(&file)? {
        (Kind::Dir, _) => Look::Dir,
        (Kind::Doc, _) => Look::Doc,
        (Kind::Web, _) => Look::Web(browser()),
        (Kind::App, p) if p.as_os_str().is_empty() => {
            let settings = scheme(&file).is_some_and(|s| s == "ms-settings");
            let name = Path::new(&file).file_name().filter(|_| scheme(&file).is_none()).map(|n| n.to_string_lossy().into_owned());
            Look::App(if settings { t!("Параметры Windows", "Windows Settings", ja: "Windows の設定", pt: "Configurações do Windows", zh: "Windows 设置").to_string() } else { name.unwrap_or_default() })
        }
        (Kind::App, p) => {
            let name = crate::res::description(&p.to_string_lossy());
            Look::App(if name.is_empty() { p.file_name().unwrap_or_default().to_string_lossy().into_owned() } else { name })
        }
    })
}

/// Asks the shell to open `line` with the rights of this process, or with `admin` ones (its prompt belongs to `hwnd`): 0, or the error.
fn shell_open(line: &str, hwnd: isize, admin: bool) -> u32 {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx};
    use windows_sys::Win32::{
        Foundation::GetLastError,
        UI::{
            Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW},
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    };
    let (mut file, mut args) = split(&expand(line), probe);
    if let Some((exe, opts)) = launch::settings_tool_command(&file, &args) {
        file = exe.to_string_lossy().into_owned();
        args = opts.join(" ");
    }
    if file.is_empty() {
        return NOT_FOUND;
    }
    if is_www(&file) {
        file.insert_str(0, "http://");
    }
    // rust-explorer while it replaces Explorer: a folder opens in it, as from the bar
    if !admin && args.is_empty() && scheme(&file).is_none() && matches!(kind(&file), Some((Kind::Dir, _)))
        && let Some(exe) = winrust_common::replacement_file_manager()
        && winrust_common::files::Target::directory(&home().join(&file).to_string_lossy()).is_some_and(|t| t.launch(&exe))
    {
        return 0;
    }
    if admin && let Some(p) = find(&file) {
        // with rights, the very program the dialog named: not one of the same name that lies in the user's folder
        file = p.to_string_lossy().into_owned();
    }
    let (verb, file, args, dir) = (wide("runas"), wide(&file), wide(&args), winrust_common::wide_os(home()));
    // SAFETY: COM for the shell on this thread; the structure and its texts outlive the call, which is done when it returns (NOASYNC).
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let mut ei: SHELLEXECUTEINFOW = std::mem::zeroed();
        ei.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        ei.fMask = SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI;
        ei.hwnd = hwnd as _;
        ei.lpVerb = if admin { verb.as_ptr() } else { std::ptr::null() };
        ei.lpFile = file.as_ptr();
        ei.lpParameters = args.as_ptr();
        ei.lpDirectory = dir.as_ptr();
        ei.nShow = SW_SHOWNORMAL;
        if ShellExecuteExW(&mut ei) != 0 { 0 } else { GetLastError().max(1) }
    }
}

/// What follows `--open` on a command line: the window and the line, just as it was typed.
fn opened(cmdline: &str) -> Option<(isize, &str)> {
    let (_, rest) = cmdline.split_once(&format!(" {OPEN} "))?;
    let (hwnd, line) = rest.split_once(' ')?;
    Some((hwnd.parse().ok()?, line))
}

/// The copy started with [`OPEN`]: opens the line of its command line; the exit code is the shell's error.
pub fn open_main() -> u32 {
    // SAFETY: the process's own command line, NUL-terminated and there for as long as it runs.
    let cmdline = unsafe {
        let p = windows_sys::Win32::System::Environment::GetCommandLineW();
        let n = (0..).take_while(|&i| *p.add(i) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
    };
    let Some((hwnd, line)) = opened(&cmdline) else { return NOT_FOUND };
    if let Some(uri) = settings_uri(line) {
        // Windows' Settings need Explorer as the shell: this copy lends it for as long as they are open
        if !settings::open_own(&uri) {
            settings::open_and_wait(&uri);
        }
        return 0;
    }
    shell_open(line, hwnd, false)
}

fn settings_uri(line: &str) -> Option<String> {
    let (file, _) = split(&expand(line), |_| None);
    scheme(&file).is_some_and(|s| s == "ms-settings").then_some(file)
}

/// Starts `line`: with administrator rights when `admin` and it is something that can have them, else with the user's normal ones
/// whatever this process has. Waits for the shell (and for the prompt): not for the window's thread.
pub fn start(line: &str, hwnd: isize, admin: bool) -> Outcome {
    use std::os::windows::process::CommandExt;
    // the program that is started (or the copy that starts it) may come to the front: the window that has it is ours
    // SAFETY: no arguments but the constant ASFW_ANY.
    unsafe { winapi::um::winuser::AllowSetForegroundWindow(u32::MAX) };
    let admin = admin && !matches!(kind(&split(&expand(line), probe).0), Some((Kind::Dir | Kind::Web | Kind::Doc, _))) && settings_uri(line).is_none();
    let settings = settings_uri(line).is_some();
    let elevated = crate::sys::is_admin();
    let err = if admin || !(elevated || settings) {
        shell_open(line, hwnd, admin)
    } else {
        let Ok(me) = std::env::current_exe() else { return Outcome::Failed };
        let args = format!("{OPEN} {hwnd} {line}");
        if elevated {
            // ponytail: CreateProcessWithTokenW takes 1024 characters, a longer line fails; pass it in a file if anyone types one
            match launch::session_process(&format!("\"{}\" {args}", me.display())) {
                Some(_) if settings => 0, // it lives for as long as Settings are open
                Some(p) => {
                    p.wait();
                    p.exit_code()
                }
                None => return Outcome::Failed,
            }
        } else {
            u32::from(std::process::Command::new(me).raw_arg(args).spawn().is_err())
        }
    };
    match err {
        0 => Outcome::Started { admin },
        CANCELLED => Outcome::Declined,
        _ => Outcome::Failed,
    }
}

/// The file dialog of "Browse", modal over `hwnd`.
pub fn browse(hwnd: isize) -> Option<String> {
    use winrust_ui::widgets::{browse, picker::Choice};
    match browse::open("Run new task", "Programs", &["exe","com","bat","cmd","msc","cpl"]) {
        Choice::Open(paths) => return paths.first()?.to_str().map(str::to_owned),
        Choice::System => {}
        _ => return None,
    }
    use windows_sys::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW};
    let (programs, all) = (t!("Программы", "Programs", ja: "プログラム", pt: "Programas", zh: "程序"), t!("Все файлы", "All files", ja: "すべてのファイル", pt: "Todos os arquivos", zh: "所有文件"));
    let filter = wide(&format!("{programs}\0*.exe;*.com;*.bat;*.cmd;*.msc;*.cpl\0{all}\0*.*\0"));
    let mut file = vec![0u16; 4096];
    // SAFETY: the structure and its buffers live for the call; the dialog is modal over our window.
    let ok = unsafe {
        let mut o: OPENFILENAMEW = std::mem::zeroed();
        o.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        o.hwndOwner = hwnd as _;
        o.lpstrFilter = filter.as_ptr();
        o.lpstrFile = file.as_mut_ptr();
        o.nMaxFile = file.len() as u32;
        o.Flags = OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY;
        GetOpenFileNameW(&mut o) != 0
    };
    ok.then(|| winrust_common::from_wide(&file))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(line: &str) -> (String, String) {
        split(line, |p| match p {
            r"C:\Program Files" | r"C:\Users\me\My" => Some(true),
            r"C:\Program Files\App\app.exe" | r"C:\Program Files\App\read me.txt" => Some(false),
            _ => None,
        })
    }

    #[test]
    fn a_line_is_a_file_and_its_arguments() {
        let is = |line: &str, file: &str, args: &str| assert_eq!(cut(line), (file.to_string(), args.to_string()), "{line}");
        is("  notepad.exe  ", "notepad.exe", "");
        is(r"notepad C:\a b.txt", "notepad", r"C:\a b.txt");
        is(r#""C:\Program Files\App\app.exe" /x "a b""#, r"C:\Program Files\App\app.exe", r#"/x "a b""#);
        is(r#""C:\no end quote"#, r"C:\no end quote", "");
        // an unquoted path with spaces that is there
        is(r"C:\Program Files", r"C:\Program Files", "");
        is(r"C:\Program Files\App\read me.txt", r"C:\Program Files\App\read me.txt", "");
        is(r"C:\Program Files\App\app.exe /x y", r"C:\Program Files\App\app.exe", "/x y");
        is(r"C:\Program Files\App\app /x y", r"C:\Program Files\App\app", "/x y");
        // a folder that only begins like it is not what was typed
        is(r"C:\Users\me\My thing.txt", r"C:\Users\me\My thing.txt", "");
        // addresses are taken whole
        is("https://example.com/a b", "https://example.com/a b", "");
        is("www.example.com/a b", "www.example.com/a b", "");
        is(r"shell:AppsFolder\A b!App", r"shell:AppsFolder\A b!App", "");
        is("ms-settings:display", "ms-settings:display", "");
        is("cmd /c echo a:b", "cmd", "/c echo a:b");
        is("", "", "");
    }

    #[test]
    fn variables_are_expanded_and_unknown_ones_stay() {
        let temp = std::env::var("TEMP").expect("TEMP");
        assert_eq!(expand(r"%TEMP%\x"), format!(r"{temp}\x"));
        assert_eq!(expand("100% %no_such_variable% a"), "100% %no_such_variable% a");
        assert_eq!(expand("%%TEMP%"), format!("%{temp}"));
    }

    #[test]
    fn the_kind_of_a_line_is_told_without_opening_it() {
        let k = |f: &str| kind(f).map(|k| k.0);
        for (f, want) in [("https://a.b", Kind::Web), ("WWW.a.b", Kind::Web), ("shell:startup", Kind::Dir), ("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}", Kind::Dir), (r"shell:AppsFolder\x!App", Kind::App), ("ms-settings:display", Kind::App), ("mailto:a@b.c", Kind::Doc)] {
            assert_eq!(k(f), Some(want), "{f}");
        }
        // a path of another computer is told by its name: nobody is asked
        assert_eq!((k(r"\\no-such-host\share"), k(r"\\no-such-host\share\a.txt"), k(r"\\no-such-host\share\a.exe")), (Some(Kind::Dir), Some(Kind::Doc), Some(Kind::App)));
        // this computer's own: a folder, a program by its bare name and by its path, a file
        let win = std::env::var("SystemRoot").expect("SystemRoot");
        assert_eq!((k(&win), k("cmd"), k("CMD.EXE"), k("devmgmt.msc")), (Some(Kind::Dir), Some(Kind::App), Some(Kind::App), Some(Kind::App)));
        assert_eq!((k(&format!(r"{win}\System32\cmd.exe")), k(&format!(r"{win}\win.ini"))), (Some(Kind::App), Some(Kind::Doc)));
        assert_eq!((k("notepd.exe"), k("no such thing"), k(r"C:\no\such\file.txt"), k("")), (None, None, None, None));
        assert!(matches!(look("cmd /c exit"), Some(Look::App(n)) if !n.is_empty()));
    }

    #[test]
    fn the_copy_that_opens_gets_the_line_as_it_was_typed() {
        let line = r#""C:\a b\x.exe" --open "1 2"  %TEMP%"#;
        let cmd = format!(r#""C:\Program Files\WinRust\rtaskmgr-win32.exe" {OPEN} 1234 {line}"#);
        assert_eq!(opened(&cmd), Some((1234, line)));
        assert_eq!(opened("rtaskmgr-win32.exe --open"), None);
        assert_eq!(settings_uri("  MS-Settings:display "), Some("MS-Settings:display".into()));
        assert_eq!(settings_uri("cmd ms-settings:"), None);
    }
}
