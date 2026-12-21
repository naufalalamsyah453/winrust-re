//! The folders of Quick access (the file manager's sidebar, the menus' Pin / Unpin): the six standard folders to begin with, and what
//! the user pinned. A standard folder is a pin like any other: it can be unpinned and pinned again (after upstream #397).
//!
//! %APPDATA%\WinRust\rust-explorer-pins.txt, upstream's format: the line `# WinRust Quick access v1`, then the whole list in the
//! sidebar's order, one path per line. A file without that line is the old one (only what the user pinned): it means the six standard
//! folders and then its lines, and becomes a v1 file the first time it is written. A newer version is left alone: the standard
//! folders are shown and nothing is written over it.

use std::{env, fs, io, path::{Path, PathBuf}};

const HEADER: &str = "# WinRust Quick access v1";
/// What the first line of any version starts with.
const HEADER_ANY: &str = "# WinRust Quick access v";

fn pins_file() -> Option<PathBuf> { env::var_os("APPDATA").map(|a| PathBuf::from(a).join("WinRust").join("rust-explorer-pins.txt")) }

fn same(a: &Path, b: &Path) -> bool { a.as_os_str().eq_ignore_ascii_case(b.as_os_str()) }

/// The list a pins file means (`defaults`: the standard folders, for the old format); None for a version this build does not know.
fn decode(text: &str, defaults: &[PathBuf]) -> Option<Vec<PathBuf>> {
    let mut lines = text.trim_start_matches('\u{feff}').lines().map(str::trim).filter(|l| !l.is_empty()).peekable();
    let first = lines.peek().copied();
    let mut v = if first == Some(HEADER) {
        Vec::new()
    } else if first.is_some_and(|l| l.starts_with(HEADER_ANY)) {
        return None;
    } else {
        defaults.to_vec()
    };
    for p in lines.filter(|l| !l.starts_with('#')).map(PathBuf::from) {
        if !v.iter().any(|x| same(x, &p)) { v.push(p); }
    }
    Some(v)
}

fn encode(list: &[PathBuf]) -> String {
    let mut s = format!("{HEADER}\n");
    for p in list { s.push_str(&p.to_string_lossy()); s.push('\n'); }
    s
}

/// Pins `p` in `file` (or unpins it when it is pinned). The new list goes into a file beside it that then takes its name, so a reader
/// sees the whole old list or the whole new one. A file that cannot be read, or is of a newer version, is not written over.
fn toggle_in(file: &Path, defaults: &[PathBuf], p: &Path) -> io::Result<()> {
    let text = match fs::read_to_string(file) {
        Ok(s) => s,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let mut v = decode(&text, defaults).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "a newer Quick access file"))?;
    if let Some(i) = v.iter().position(|x| same(x, p)) { v.remove(i); } else { v.push(p.to_path_buf()); }
    if let Some(d) = file.parent() { fs::create_dir_all(d)?; }
    let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&tmp, encode(&v)).and_then(|()| fs::rename(&tmp, file)).inspect_err(|_| { let _ = fs::remove_file(&tmp); })
}

/// The standard folders where Windows says they are, in the sidebar's order: Desktop, Downloads, Documents, Pictures, Music, Videos.
pub fn known_dirs() -> Vec<Option<PathBuf>> {
    use windows::Win32::UI::Shell::{FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Videos};
    [&FOLDERID_Desktop, &FOLDERID_Downloads, &FOLDERID_Documents, &FOLDERID_Pictures, &FOLDERID_Music, &FOLDERID_Videos].iter().map(|id| {
        use windows::Win32::{System::Com::CoTaskMemFree, UI::Shell::{SHGetKnownFolderPath,KF_FLAG_DEFAULT}};
        // The shell allocates one string per successful call.
        unsafe {
            let p = SHGetKnownFolderPath(*id, KF_FLAG_DEFAULT, None).ok()?;
            let value = p.to_string().ok();
            CoTaskMemFree(Some(p.0.cast()));
            value.map(PathBuf::from)
        }
    }).collect()
}

/// The folders of Quick access, in order.
pub fn pins() -> Vec<PathBuf> {
    let defaults: Vec<PathBuf> = known_dirs().into_iter().flatten().collect();
    pins_file().and_then(|f| fs::read_to_string(f).ok()).and_then(|s| decode(&s, &defaults)).unwrap_or(defaults)
}

/// The message every window gets when the list was changed: a file manager window lists its sidebar again.
pub fn changed_msg() -> u32 {
    static MSG: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    // SAFETY: a NUL-terminated name.
    *MSG.get_or_init(|| unsafe { windows_sys::Win32::UI::WindowsAndMessaging::RegisterWindowMessageW(winrust_common::wide("WinRustQuickAccessChanged").as_ptr()) })
}

/// Pins `p` (or unpins it when already pinned) and tells the open windows. The error is what to tell the user when it was not saved.
pub fn toggle_pin(p: &Path) -> Result<(), String> {
    let defaults: Vec<PathBuf> = known_dirs().into_iter().flatten().collect();
    let saved = pins_file().ok_or_else(|| io::Error::from(io::ErrorKind::NotFound)).and_then(|f| toggle_in(&f, &defaults, p));
    if saved.is_err() {
        return Err(winrust_common::t!("Не удалось сохранить быстрый доступ", "Couldn\u{2019}t save Quick access", ja: "クイック アクセスを保存できませんでした", pt: "Não foi possível salvar o Acesso rápido", zh: "无法保存快速访问").to_string());
    }
    // SAFETY: a post to every top-level window; only ours know the message.
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(windows_sys::Win32::UI::WindowsAndMessaging::HWND_BROADCAST, changed_msg(), 0, 0) };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> PathBuf { PathBuf::from(s) }

    #[test]
    fn the_old_file_keeps_the_standard_folders_a_v1_file_is_the_whole_list_and_a_newer_one_is_left_alone() {
        let defaults = [p(r"C:\Users\A\Desktop"), p(r"C:\Users\A\Documents")];
        // the old format: the standard folders, then its lines (one that repeats a standard folder is not there twice)
        assert_eq!(decode("D:\\Work\r\nc:\\users\\a\\documents\r\n\r\nE:\\Музыка\r\n", &defaults).unwrap(), [p(r"C:\Users\A\Desktop"), p(r"C:\Users\A\Documents"), p(r"D:\Work"), p(r"E:\Музыка")]);
        assert_eq!(decode("", &defaults).unwrap(), defaults, "no file yet, or an empty one");
        // v1: the list as it stands, in its order, and it may hold no standard folder at all
        assert_eq!(decode(&format!("\u{feff}{HEADER}\r\nD:\\Work\r\nC:\\Users\\A\\Desktop\r\n"), &defaults).unwrap(), [p(r"D:\Work"), p(r"C:\Users\A\Desktop")]);
        assert!(decode(&format!("{HEADER}\n"), &defaults).unwrap().is_empty());
        assert_eq!(decode(&encode(&[p(r"D:\Work"), p(r"\\nas\share\Фото")]), &defaults).unwrap(), [p(r"D:\Work"), p(r"\\nas\share\Фото")]);
        // a version this build does not know
        assert!(decode("# WinRust Quick access v2\nD:\\Work\n", &defaults).is_none());

        // on disk, in a folder of the test's own
        let d = std::env::temp_dir().join(format!("rx-pins-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let f = d.join("sub").join("pins.txt");
        let list = |f: &Path| decode(&fs::read_to_string(f).unwrap(), &defaults).unwrap();
        // the first write turns an old file into v1 and loses nothing: unpinning a standard folder keeps the user's pin and the other one
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(&f, "D:\\Work\n").unwrap();
        toggle_in(&f, &defaults, &p(r"C:\Users\A\Documents")).unwrap();
        assert!(fs::read_to_string(&f).unwrap().starts_with(HEADER));
        assert_eq!(list(&f), [p(r"C:\Users\A\Desktop"), p(r"D:\Work")], "it stays gone: the file says so");
        // pinned again, it is back (at the end, as any new pin)
        toggle_in(&f, &defaults, &p(r"C:\Users\A\Documents")).unwrap();
        assert_eq!(list(&f), [p(r"C:\Users\A\Desktop"), p(r"D:\Work"), p(r"C:\Users\A\Documents")]);
        assert_eq!(fs::read_dir(f.parent().unwrap()).unwrap().count(), 1, "the file it was written through is gone");
        // no file and no folder yet: both are made
        let g = d.join("new").join("pins.txt");
        toggle_in(&g, &defaults, &p(r"C:\Users\A\Desktop")).unwrap();
        assert_eq!(list(&g), [p(r"C:\Users\A\Documents")]);
        // a newer file is not written over
        fs::write(&g, "# WinRust Quick access v2\nD:\\Work\n").unwrap();
        assert!(toggle_in(&g, &defaults, &p(r"D:\Other")).is_err());
        assert_eq!(fs::read_to_string(&g).unwrap(), "# WinRust Quick access v2\nD:\\Work\n");
        let _ = fs::remove_dir_all(&d);
    }
}
