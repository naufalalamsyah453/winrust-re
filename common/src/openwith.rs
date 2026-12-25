//! "Always open with": the program the user chose for a kind of file in WinRust's own "Open with" window.
//!
//! This is WinRust's own list (`%LOCALAPPDATA%\WinRust\open-with.txt`, one `extension=full path` line each) and it is only used when a
//! file is opened from WinRust (the file manager, the desktop). It never touches Windows' file associations: those are guarded by
//! Windows (the `UserChoice` hash) and changing them is not something a shell program should do behind the user's back.
use std::path::{Path, PathBuf};

/// `%LOCALAPPDATA%\WinRust\open-with.txt`.
#[must_use]
pub fn file() -> PathBuf {
    crate::local_file("open-with.txt")
}

/// `.TXT` and `txt` are the same key: lower case, no dot. Empty for a name that has none.
#[must_use]
pub fn key(ext: &str) -> String {
    ext.trim().trim_start_matches('.').to_ascii_lowercase()
}

/// The program `ext` is set to in `text`, whether or not it is still there.
#[must_use]
pub fn lookup(text: &str, ext: &str) -> Option<PathBuf> {
    let want = key(ext);
    if want.is_empty() {
        return None;
    }
    text.lines().filter_map(|l| l.split_once('=')).find(|(k, _)| key(k) == want).map(|(_, v)| PathBuf::from(v.trim())).filter(|p| !p.as_os_str().is_empty())
}

/// `text` with `ext` set to `exe`, or without `ext` for `None`; other lines stay as they are.
#[must_use]
pub fn with(text: &str, ext: &str, exe: Option<&Path>) -> String {
    let want = key(ext);
    let mut out: Vec<String> = text.lines().filter(|l| l.split_once('=').is_some_and(|(k, _)| key(k) != want && !key(k).is_empty())).map(str::to_string).collect();
    if let Some(exe) = exe.filter(|_| !want.is_empty()) {
        out.push(format!("{want}={}", exe.display()));
    }
    out.iter().map(|l| format!("{l}\r\n")).collect()
}

fn usable(p: &Path) -> bool {
    p.is_absolute() && !p.to_string_lossy().starts_with(r"\\") && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) && p.is_file()
}

/// The program chosen for `ext`, if there is one and it is still there.
#[must_use]
pub fn get(ext: &str) -> Option<PathBuf> {
    lookup(&std::fs::read_to_string(file()).ok()?, ext).filter(|p| usable(p))
}

/// Chooses `exe` for `ext` (or, with `None`, goes back to Windows' own choice).
pub fn set(ext: &str, exe: Option<&Path>) -> bool {
    let p = file();
    let old = std::fs::read_to_string(&p).unwrap_or_default();
    let new = with(&old, ext, exe);
    if new == old {
        return true;
    }
    let _ = std::fs::create_dir_all(p.parent().unwrap_or(&p));
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, new).is_ok() && std::fs::rename(&tmp, &p).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_is_set_found_replaced_and_removed() {
        let a = Path::new(r"C:\Apps\a.exe");
        let b = Path::new(r"C:\Apps\b.exe");
        let t = with("", ".TXT", Some(a));
        assert_eq!(t, "txt=C:\\Apps\\a.exe\r\n");
        assert_eq!(lookup(&t, "txt"), Some(a.to_path_buf()));
        assert_eq!(lookup(&t, ".Txt"), Some(a.to_path_buf()), "case and the dot do not matter");
        let t = with(&with(&t, "md", Some(b)), "txt", Some(b));
        assert_eq!(lookup(&t, "txt"), Some(b.to_path_buf()));
        assert_eq!(lookup(&t, "md"), Some(b.to_path_buf()));
        let t = with(&t, "txt", None);
        assert_eq!(lookup(&t, "txt"), None);
        assert_eq!(lookup(&t, "md"), Some(b.to_path_buf()), "the others stay");
    }

    #[test]
    fn nothing_is_found_for_a_file_without_an_extension_or_bad_lines() {
        assert_eq!(lookup("txt=C:\\a.exe", ""), None);
        assert_eq!(lookup("garbage\r\n=C:\\a.exe\r\ntxt=", "txt"), None);
        assert_eq!(with("garbage\r\ntxt=C:\\a.exe", "md", None), "txt=C:\\a.exe\r\n");
        assert_eq!(with("", "", Some(Path::new(r"C:\a.exe"))), "");
    }

    #[test]
    fn only_a_local_existing_exe_is_used() {
        assert!(!usable(Path::new(r"\\server\share\a.exe")));
        assert!(!usable(Path::new("a.exe")));
        assert!(!usable(Path::new(r"C:\definitely\not\here.exe")));
    }
}
