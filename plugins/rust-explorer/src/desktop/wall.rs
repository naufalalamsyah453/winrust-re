use windows_sys::Win32::{Foundation::RECT, Graphics::Gdi::*, UI::WindowsAndMessaging::{IMAGE_BITMAP, LR_LOADFROMFILE, LoadImageW}};

pub use winrust_common::deskwall::fill_src;

/// The main background as rs-shell converts it: `%LOCALAPPDATA%\rs-shell\wallpaper.bmp`, if there is one.
pub fn main_bmp() -> Option<std::path::PathBuf> {
    let p = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"rs-shell\wallpaper.bmp");
    p.is_file().then_some(p)
}

/// What tells one laid-out picture from another: the file, when it was written and how big it is (rs-shell writes the main
/// background's BMP over the old one), and the monitors' layout it was laid out for.
pub fn key(path: &std::path::Path, layout: (i32, i32, i32, i32)) -> String {
    let m = std::fs::metadata(path).ok();
    let t = m.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
    format!("{}|{t}|{}|{layout:?}", path.display(), m.map_or(0, |m| m.len()))
}

/// Every monitor's rectangle, relative to the virtual screen's top-left (vx, vy).
pub(crate) fn monitors(vx: i32, vy: i32) -> Vec<RECT> {
    unsafe extern "system" fn each(_: HMONITOR, _: HDC, r: *mut RECT, lp: isize) -> i32 {
        unsafe { (*(lp as *mut Vec<RECT>)).push(*r) };
        1
    }
    let mut v: Vec<RECT> = Vec::new();
    unsafe { EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(each), &mut v as *mut _ as isize) };
    v.iter().map(|r| RECT { left: r.left - vx, top: r.top - vy, right: r.right - vx, bottom: r.bottom - vy }).collect()
}

/// The BMP `file` for the whole virtual screen (vx, vy, cw x ch): scaled with "fill" onto each monitor on its own, so a
/// second monitor of another size or aspect gets a whole picture too. 0 = no such file.
pub fn load(file: &std::path::Path, vx: i32, vy: i32, cw: i32, ch: i32) -> isize {
    let path: Vec<u16> = file.to_string_lossy().encode_utf16().chain([0]).collect();
    unsafe {
        let src = LoadImageW(std::ptr::null_mut(), path.as_ptr(), IMAGE_BITMAP, 0, 0, LR_LOADFROMFILE);
        if src.is_null() { return 0; }
        let mut bm: BITMAP = std::mem::zeroed();
        GetObjectW(src, size_of::<BITMAP>() as i32, &mut bm as *mut _ as _);
        let screen = GetDC(std::ptr::null_mut());
        let dst = CreateCompatibleBitmap(screen, cw, ch);
        let (sdc, ddc) = (CreateCompatibleDC(screen), CreateCompatibleDC(screen));
        let (o1, o2) = (SelectObject(sdc, src), SelectObject(ddc, dst));
        PatBlt(ddc, 0, 0, cw, ch, BLACKNESS); // the gaps between monitors of different heights
        SetStretchBltMode(ddc, HALFTONE);
        let mut mons = monitors(vx, vy);
        if mons.is_empty() { mons.push(RECT { left: 0, top: 0, right: cw, bottom: ch }); }
        for m in mons {
            let (mw, mh) = (m.right - m.left, m.bottom - m.top);
            let (sx, sy, sw, sh) = fill_src(bm.bmWidth, bm.bmHeight, mw, mh);
            StretchBlt(ddc, m.left, m.top, mw, mh, sdc, sx, sy, sw, sh, SRCCOPY);
        }
        SelectObject(sdc, o1); SelectObject(ddc, o2);
        DeleteDC(sdc); DeleteDC(ddc); ReleaseDC(std::ptr::null_mut(), screen); DeleteObject(src);
        dst as isize
    }
}

pub fn paint(dc: HDC, bmp: isize, cw: i32, ch: i32) {
    unsafe {
        let m = CreateCompatibleDC(dc);
        let old = SelectObject(m, bmp as _);
        BitBlt(dc, 0, 0, cw, ch, m, 0, 0, SRCCOPY);
        SelectObject(m, old);
        DeleteDC(m);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_picture_laid_out_for_other_monitors_or_rewritten_is_another_picture() {
        let p = std::env::temp_dir().join("rx-wall-key-test.bmp");
        let _ = std::fs::write(&p, [1u8; 10]);
        let a = super::key(&p, (0, 0, 2560, 1440));
        assert_eq!(a, super::key(&p, (0, 0, 2560, 1440)));
        assert_ne!(a, super::key(&p, (-1920, 0, 4480, 1440)), "the monitors changed");
        let _ = std::fs::write(&p, [1u8; 20]);
        assert_ne!(a, super::key(&p, (0, 0, 2560, 1440)), "the file was written again");
        let _ = std::fs::remove_file(&p);
    }
}
