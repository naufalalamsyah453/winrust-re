//! What the Registry Editor asks of Windows itself: a start with administrator rights, the dialogs for a .reg file, and Windows' own
//! regedit when ours cannot make a window.
//!
//! Rights: ours runs as the user who started it (no manifest asks for more, unlike regedit's `highestAvailable`), so a click on regedit
//! no longer brings up the UAC prompt by itself. Without rights only HKEY_CURRENT_USER is writable, which the window shows before anything
//! is tried; "Run as administrator" starts this program again through Windows' UAC prompt and closes this window once that one runs.
use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, GetSaveFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW};
use windows_sys::Win32::UI::Shell::{SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use winrust_common::{from_wide, wide, wide_os};

use crate::texts;

/// The process has administrator rights.
pub fn elevated() -> bool {
    winrust_common::proc::elevated()
}

/// Starts this program again through Windows' actual elevation request.
pub fn restart_elevated(owner: isize) -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    let (verb, file) = (wide("runas"), wide_os(&exe));
    // SAFETY: the strings live through the call; the structure is plain data.
    unsafe {
        let mut i: SHELLEXECUTEINFOW = std::mem::zeroed();
        i.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        i.fMask = SEE_MASK_NOASYNC;
        i.hwnd = owner as HWND;
        i.lpVerb = verb.as_ptr();
        i.lpFile = file.as_ptr();
        i.nShow = SW_SHOWNORMAL;
        if ShellExecuteExW(&mut i) != 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
    }
}

fn filter() -> Vec<u16> {
    format!("{} (*.reg)\0*.reg\0{} (*.*)\0*.*\0\0", texts::reg_files(), texts::all_files()).encode_utf16().collect()
}

fn dialog(owner: isize, name: &str, save: bool) -> Option<PathBuf> {
    let filter = filter();
    let mut file = wide(name);
    file.resize(1 << 15, 0);
    let ext = wide("reg");
    // SAFETY: the structure and its buffers live for the call; the dialog is modal over our window.
    let ok = unsafe {
        let mut o: OPENFILENAMEW = std::mem::zeroed();
        o.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        o.hwndOwner = owner as HWND;
        o.lpstrFilter = filter.as_ptr();
        o.nFilterIndex = 1;
        o.lpstrFile = file.as_mut_ptr();
        o.nMaxFile = file.len() as u32;
        o.lpstrDefExt = ext.as_ptr();
        if save {
            o.Flags = OFN_EXPLORER | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY;
            GetSaveFileNameW(&mut o) != 0
        } else {
            o.Flags = OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY;
            GetOpenFileNameW(&mut o) != 0
        }
    };
    ok.then(|| PathBuf::from(from_wide(&file)))
}

/// "Import .reg…": the file to read.
pub fn open_reg(owner: isize) -> Option<PathBuf> {
    dialog(owner, "", false)
}

/// "Export key…": where to write, named after the key at first.
pub fn save_reg(owner: isize, leaf: &str) -> Option<PathBuf> {
    // The caller shows a single overwrite question bound to a captured file identity.
    dialog(owner, &export_name(leaf), true)
}

pub fn export_name(leaf: &str) -> String {
    let name: String = leaf.chars().map(|c| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { '_' } else { c }).take(100).collect();
    format!("{name}.reg")
}

/// Windows' regedit with the arguments it was given, started past the redirect that led here (Image File Execution Options). It asks
/// for the rights of an administrator in its manifest: from a process without them Windows refuses to start it that way (we cannot
/// go through the UAC prompt without the redirect bringing us back), so this works for a start that already has the rights, and for
/// a user who is not an administrator. True when it runs.
pub fn windows_regedit(tail: &[String]) -> bool {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let exe = format!(r"{root}\regedit.exe");
    let line = std::iter::once(exe.as_str()).chain(tail.iter().map(String::as_str)).map(|a| if a.is_empty() || a.contains([' ', '\t']) { format!("\"{a}\"") } else { a.to_string() }).collect::<Vec<_>>().join(" ");
    match winrust_common::ifeo::spawn_past(&exe, &line) {
        Ok(h) => {
            // SAFETY: the handle is ours, closed once.
            unsafe { windows_sys::Win32::Foundation::CloseHandle(h) };
            true
        }
        Err(_) => false,
    }
}

/// The name of a file for a toast.
pub fn file_name(p: &Path) -> String {
    p.file_name().map_or_else(|| p.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned())
}
