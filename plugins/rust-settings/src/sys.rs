//! Registry reads/writes through documented Win32 calls only (no reg.exe, no shell, no strings run as commands).
use std::ptr::null_mut;
use windows_sys::Win32::{Foundation::*, System::Registry::*, UI::WindowsAndMessaging::*};

pub use winrust_common::wide;

pub fn dword(root: HKEY, key: &str, name: &str) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    let rc = unsafe { RegGetValueW(root, wide(key).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_DWORD, null_mut(), &mut v as *mut u32 as _, &mut n) };
    (rc == ERROR_SUCCESS).then_some(v)
}

pub fn string(root: HKEY, key: &str, name: &str) -> Option<String> {
    let mut buf = [0u16; 256];
    let mut n = size_of_val(&buf) as u32;
    let rc = unsafe { RegGetValueW(root, wide(key).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, null_mut(), buf.as_mut_ptr() as _, &mut n) };
    // n counts bytes including the closing NUL
    (rc == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buf[..(n as usize / 2).saturating_sub(1)]))
}

/// Whether `root\key` has a value `name`, of any type.
pub fn has_value(root: HKEY, key: &str, name: &str) -> bool {
    unsafe { RegGetValueW(root, wide(key).as_ptr(), wide(name).as_ptr(), RRF_RT_ANY, null_mut(), null_mut(), null_mut()) == ERROR_SUCCESS }
}

/// Writes a REG_DWORD under HKCU (the key is created when missing).
pub fn set_hkcu_dword(key: &str, name: &str, v: u32) -> bool {
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr(), REG_DWORD, &v as *const u32 as _, 4) == ERROR_SUCCESS }
}

/// Tells running programs the theme changed. In a thread: a hung window can hold the broadcast for seconds.
pub fn announce_theme() {
    std::thread::spawn(|| {
        let what = wide("ImmersiveColorSet");
        unsafe { SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, 0, what.as_ptr() as isize, SMTO_ABORTIFHUNG, 2000, null_mut()) };
    });
}

/// A REG_SZ of any length (the 256-character `string` is too short for uninstall commands).
pub fn string_long(root: HKEY, key: &str, name: &str) -> Option<String> {
    let mut n = 0u32;
    let (k, v) = (wide(key), wide(name));
    if unsafe { RegGetValueW(root, k.as_ptr(), v.as_ptr(), RRF_RT_REG_SZ, null_mut(), null_mut(), &mut n) } != ERROR_SUCCESS || n < 2 {
        return None;
    }
    let mut buf = vec![0u16; n as usize / 2 + 1];
    let mut n2 = (buf.len() * 2) as u32;
    let rc = unsafe { RegGetValueW(root, k.as_ptr(), v.as_ptr(), RRF_RT_REG_SZ, null_mut(), buf.as_mut_ptr() as _, &mut n2) };
    (rc == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buf[..(n2 as usize / 2).saturating_sub(1)]))
}

/// Writes a REG_SZ under HKCU (the key is created when missing); an empty text deletes the value.
pub fn set_hkcu_string(key: &str, name: &str, v: &str) -> bool {
    unsafe {
        if v.is_empty() {
            let rc = RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr());
            return rc == ERROR_SUCCESS || rc == ERROR_FILE_NOT_FOUND;
        }
        let w = wide(v);
        RegSetKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr(), REG_SZ, w.as_ptr() as _, (w.len() * 2) as u32) == ERROR_SUCCESS
    }
}

/// The names of the subkeys of `root\key`.
pub fn subkeys(root: HKEY, key: &str) -> Vec<String> {
    let mut out = vec![];
    unsafe {
        let mut h: HKEY = null_mut();
        if RegOpenKeyExW(root, wide(key).as_ptr(), 0, KEY_READ, &mut h) != ERROR_SUCCESS {
            return out;
        }
        for i in 0.. {
            let mut buf = [0u16; 256];
            let mut n = buf.len() as u32;
            if RegEnumKeyExW(h, i, buf.as_mut_ptr(), &mut n, null_mut(), null_mut(), null_mut(), null_mut()) != ERROR_SUCCESS {
                break;
            }
            out.push(String::from_utf16_lossy(&buf[..n as usize]));
        }
        RegCloseKey(h);
    }
    out
}


/// Shared image filter for the in-window and explicit system pickers.
pub const WALLPAPER_EXTS: [&str; 8] = ["jpg", "jpeg", "png", "bmp", "gif", "tif", "tiff", "webp"];

pub fn wallpaper_extension(path: &std::path::Path) -> bool {
    path.extension().is_some_and(|ext| WALLPAPER_EXTS.iter().any(|n| ext.eq_ignore_ascii_case(*n)))
}

/// The previous picture dialog's apply behavior, shared by both frontends.
/// Recheck file existence and type; retain the user's current fill/tile style.
pub fn apply_wallpaper(path: &std::path::Path) -> Result<(), ()> {
    if !path.is_file() || !wallpaper_extension(path) { return Err(()); }
    let text = path.to_str().filter(|s| !s.contains('\0')).ok_or(())?;
    let mut file = wide(text);
    // SAFETY: existing path, terminated UTF-16, same documented wallpaper API
    // used before the native picker. Windows owns format acceptance.
    if unsafe { SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, file.as_mut_ptr() as _, SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) } == 0 {
        return Err(());
    }
    crate::wall::remember(text);
    winrust_common::deskwall::main_to_bar();
    Ok(())
}

/// Explicit system fallback for shell/virtual locations. Distinguish
/// cancellation from failure, and apply through the shared path.
pub fn pick_wallpaper(owner: HWND) -> Result<bool, ()> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::UI::Controls::Dialogs::{CommDlgExtendedError, GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW};
    let mut file = [0u16; 1024];
    let patterns = WALLPAPER_EXTS.iter().map(|n| format!("*.{n}")).collect::<Vec<_>>().join(";");
    let filter: Vec<u16> = format!("Images\0{patterns}\0\0").encode_utf16().collect();
    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = file.as_mut_ptr();
    ofn.nMaxFile = file.len() as u32;
    ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
    if unsafe { GetOpenFileNameW(&mut ofn) } == 0 {
        return if unsafe { CommDlgExtendedError() } == 0 { Ok(false) } else { Err(()) };
    }
    let n = file.iter().position(|&c| c == 0).ok_or(())?;
    let path = std::path::PathBuf::from(std::ffi::OsString::from_wide(&file[..n]));
    apply_wallpaper(&path).map(|_| true)
}

/// Asks for a video file with the system's dialog and makes it the video wallpaper, on. False: cancelled or nothing usable.
pub fn pick_video(owner: HWND) -> bool {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW};
    let mut file = [0u16; 1024];
    let filter: Vec<u16> = "Video\0*.mp4;*.m4v;*.mov;*.wmv;*.avi;*.mkv;*.webm\0\0".encode_utf16().collect();
    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = file.as_mut_ptr();
    ofn.nMaxFile = file.len() as u32;
    ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
    if unsafe { GetOpenFileNameW(&mut ofn) } == 0 {
        return false;
    }
    let Some(n) = file.iter().position(|&c| c == 0) else { return false };
    let path = std::path::PathBuf::from(std::ffi::OsString::from_wide(&file[..n]));
    if !path.is_file() {
        return false;
    }
    let mut s = winrust_common::videowall::read();
    s.path = Some(path);
    s.on = true;
    winrust_common::videowall::write(&s)
}

#[cfg(test)]
mod wallpaper_tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn wallpaper_filter_and_missing_file_fail_before_any_setting_change() {
        assert!(wallpaper_extension(Path::new("IMAGE.JPEG")));
        assert!(wallpaper_extension(Path::new("picture.webp")));
        assert!(!wallpaper_extension(Path::new("notes.txt")));
        assert!(!wallpaper_extension(Path::new("folder")));
        let missing = std::env::temp_dir().join(format!("winrust-wallpaper-missing-{}-no-file.png",std::process::id()));
        assert!(!missing.exists(), "unexpected scratch file");
        assert_eq!(apply_wallpaper(&missing), Err(()));
    }
}
