//! topbar: a picture for each of the bar's own desktops (the model keeps the file in `topbar-desktops.txt`; an empty one is the
//! main background, the user's own wallpaper, which the bar never changes).
//!
//! Decoding a large JPEG takes up to a second, so every desktop's picture is converted ahead of time, on a thread, into a BMP of
//! its own in `%LOCALAPPDATA%\WinRust\desk-walls` (no larger than the largest monitor needs, as rs-shell converts the main
//! background) and a small one for the tiles of Task view and Start. Going to a desktop then only names its BMP to rust-explorer's
//! desktop window (`winrust_common::deskwall`), which lays it out for the monitors and keeps the last few: the picture is there
//! with the windows. While Explorer runs, or once the bar has ended for good, the desktop window shows the main background as before.
use super::*;
use std::path::Path;
use winrust_common::deskwall;

/// Posted by the converter: pictures are ready (the current desktop's may be among them).
pub(crate) const WALL_READY: u32 = WM_APP + 25;
/// Posted by the file dialog: `wp` the desktop's id, `lp` a `Box<PathBuf>` of the picture chosen.
pub(crate) const WALL_PICKED: u32 = WM_APP + 26;
/// The tiles' pictures: twice a Task view tile (192 × 108), sharp at a scale of 2.
const THUMB: (i32, i32) = (384, 216);

fn cache_dir() -> PathBuf {
    winrust_common::local_file("desk-walls")
}

/// What a picture is called in the cache: from its path, when it was written and its size, so a picture replaced under the same
/// name is converted again (FNV-1a, 64 bits, in hex).
pub(crate) fn cache_key(path: &str, mtime: u64, len: u64) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in path.to_lowercase().bytes().chain(mtime.to_le_bytes()).chain(len.to_le_bytes()) {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

fn key_of(src: &Path) -> Option<String> {
    let m = std::fs::metadata(src).ok().filter(std::fs::Metadata::is_file)?;
    let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    Some(cache_key(&src.to_string_lossy(), t, m.len()))
}

/// The converted picture of `src` and its tile picture, where they are (or will be).
fn cached(src: &Path) -> Option<(PathBuf, PathBuf)> {
    let k = key_of(src)?;
    let d = cache_dir();
    Some((d.join(format!("{k}.bmp")), d.join(format!("{k}-t.bmp"))))
}

/// The size a picture is kept at: as it is when it is no larger than what covers `need` (the largest monitor; it is drawn with
/// "fill"), else shrunk, keeping its shape, until it just covers it.
pub(crate) fn kept_size(iw: i32, ih: i32, need: (i32, i32)) -> (i32, i32) {
    if iw <= 0 || ih <= 0 {
        return (iw.max(1), ih.max(1));
    }
    let k = (need.0 as f64 / iw as f64).max(need.1 as f64 / ih as f64);
    if k >= 1.0 { (iw, ih) } else { ((iw as f64 * k).ceil() as i32, (ih as f64 * k).ceil() as i32) }
}

/// The largest monitor, device pixels.
unsafe fn largest_monitor() -> (i32, i32) {
    bars::monitors().iter().map(|m| (m.w(), m.h())).max_by_key(|&(w, h)| i64::from(w) * i64::from(h)).unwrap_or((GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)))
}

/// GDI+ draws `img` (iw × ih) into a new bitmap of `w` × `h`, the part `src` of the picture filling it, and saves it as a BMP.
unsafe fn save_scaled(img: *mut windows_sys::Win32::Graphics::GdiPlus::GpImage, src: (i32, i32, i32, i32), (w, h): (i32, i32), to: &Path) -> bool {
    use windows_sys::Win32::Graphics::GdiPlus::*;
    const BMP: windows_sys::core::GUID = windows_sys::core::GUID { data1: 0x557C_F400, data2: 0x1A04, data3: 0x11D3, data4: [0x9A, 0x73, 0x00, 0x00, 0xF8, 0x1E, 0xF3, 0x2E] };
    let mut bmp: *mut GpBitmap = null_mut();
    const RGB24: i32 = 0x0002_1808; // PixelFormat24bppRGB (a macro in the C header, not in windows-sys)
    if GdipCreateBitmapFromScan0(w, h, 0, RGB24, null_mut(), &mut bmp) != 0 {
        return false;
    }
    let mut g: *mut GpGraphics = null_mut();
    GdipGetImageGraphicsContext(bmp as *mut GpImage, &mut g);
    GdipSetInterpolationMode(g, InterpolationModeHighQualityBicubic);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
    GdipDrawImageRectRectI(g, img, 0, 0, w, h, src.0, src.1, src.2, src.3, UnitPixel, null_mut(), 0, null_mut());
    GdipDeleteGraphics(g);
    let tmp = to.with_extension("tmp");
    let ok = GdipSaveImageToFile(bmp as *mut GpImage, wide(&tmp.to_string_lossy()).as_ptr(), &BMP, null()) == 0;
    GdipDisposeImage(bmp as *mut GpImage);
    ok && std::fs::rename(&tmp, to).is_ok()
}

/// Converts `src` into its cached BMP (`need`: the largest monitor) and its tile picture. False when GDI+ cannot read it.
unsafe fn convert(src: &Path, need: (i32, i32)) -> bool {
    use windows_sys::Win32::Graphics::GdiPlus::*;
    let Some((full, thumb)) = cached(src) else { return false };
    let _ = std::fs::create_dir_all(cache_dir());
    let mut img: *mut GpImage = null_mut();
    if GdipLoadImageFromFile(wide(&src.to_string_lossy()).as_ptr(), &mut img) != 0 || img.is_null() {
        return false;
    }
    let (mut iw, mut ih) = (0u32, 0u32);
    GdipGetImageWidth(img, &mut iw);
    GdipGetImageHeight(img, &mut ih);
    let (iw, ih) = (iw as i32, ih as i32);
    let ok = (full.is_file() || save_scaled(img, (0, 0, iw, ih), kept_size(iw, ih, need), &full))
        && (thumb.is_file() || save_scaled(img, deskwall::fill_src(iw, ih, THUMB.0, THUMB.1), THUMB, &thumb));
    GdipDisposeImage(img);
    ok
}

/// One conversion run at a time: a second one waits, then finds the pictures made.
static CONVERTING: Mutex<()> = Mutex::new(());

/// Converts, on a thread, the pictures of `srcs` that are not in the cache yet, then tells the bar.
fn prepare(srcs: Vec<PathBuf>) {
    // SAFETY: the monitors are a plain query on the bar's thread.
    let need = unsafe { largest_monitor() };
    let todo: Vec<PathBuf> = srcs.into_iter().filter(|s| cached(s).is_some_and(|(f, t)| !f.is_file() || !t.is_file())).collect();
    if todo.is_empty() {
        return;
    }
    thread::spawn(move || {
        let _one = CONVERTING.lock().unwrap_or_else(|e| e.into_inner());
        for s in &todo {
            // SAFETY: GDI+ was started by the bar for the whole process; each call works on objects of its own.
            unsafe { convert(s, need) };
        }
        // SAFETY: a posted message without pointers.
        unsafe { PostMessageW(BAR.load(Relaxed) as HWND, WALL_READY, 0, 0) };
    });
}

/// Every picture the desktops use (theirs and the main background, for the tiles) is converted, and the cache keeps only those.
pub(crate) unsafe fn prepare_all() {
    let mut srcs: Vec<PathBuf> = desks_win::with(|m| m.desks.iter().filter(|d| !d.wallpaper.is_empty()).map(|d| PathBuf::from(&d.wallpaper)).collect());
    let main = vdesk::system_wallpaper();
    if !main.is_empty() {
        srcs.push(PathBuf::from(main));
    }
    let keep: Vec<String> = srcs.iter().filter_map(|s| key_of(s)).collect();
    // pictures no desktop uses any more go (a file is named by its key, the tile's with "-t")
    for e in std::fs::read_dir(cache_dir()).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !keep.iter().any(|k| name.starts_with(k.as_str())) {
            let _ = std::fs::remove_file(e.path());
        }
    }
    prepare(srcs);
}

/// The picture a tile shows for the picture `src`: its small copy once it is made, the picture itself until then.
pub(crate) fn tile_picture(src: &str) -> String {
    cached(Path::new(src)).map(|(_, t)| t).filter(|t| t.is_file()).map_or_else(|| src.to_string(), |t| t.to_string_lossy().into_owned())
}

/// The desktop window draws the current desktop's picture: its BMP once it is converted (the main background until then, and
/// for a desktop without a picture of its own).
pub(crate) unsafe fn apply() {
    if !vdesk::own() {
        return;
    }
    let src = desks_win::with(|m| m.desks[m.cur].wallpaper.clone());
    let bmp = (!src.is_empty()).then(|| cached(Path::new(&src)).map(|(f, _)| f)).flatten().filter(|f| f.is_file());
    if deskwall::read() != bmp {
        deskwall::write(bmp.as_deref());
        deskwall::notify();
    }
}

/// The bar's desktops are not in use any more (Explorer runs, or the bar has ended for good): the main background.
pub(crate) fn release() {
    if deskwall::read().is_some() {
        deskwall::write(None);
        deskwall::notify();
    }
}

/// `WALL_READY`: pictures were converted.
pub(crate) unsafe fn ready() {
    apply();
}

/// Gives desktop `id` the picture `src` (None: the main background).
pub(crate) unsafe fn set(id: u32, src: Option<&Path>) -> bool {
    let path = src.map_or_else(String::new, |p| p.to_string_lossy().into_owned());
    if !desks_win::set_wallpaper(id, &path) {
        return false;
    }
    if let Some(p) = src {
        prepare(vec![p.to_path_buf()]);
    }
    apply();
    true
}

/// The file dialog for a desktop's picture, on a thread of its own (it is modal); what is chosen comes back as `WALL_PICKED`.
pub(crate) fn choose(id: u32) {
    thread::spawn(move || {
        use winrust_ui::widgets::{browse, picker::Choice};
        match browse::open("Desktop background", "Pictures", &["jpg","jpeg","jfif","png","bmp","gif","tif","tiff"]) {
            Choice::Open(mut paths) => {
                if let Some(path) = paths.pop() { post_picture(id, path); }
                return;
            }
            Choice::System => {}
            _ => return,
        }
        use windows_sys::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW};
        let filter: Vec<u16> = "Pictures\0*.jpg;*.jpeg;*.jfif;*.png;*.bmp;*.gif;*.tif;*.tiff\0All files\0*.*\0\0".encode_utf16().collect();
        let title = wide(t!("Фон рабочего стола", "Desktop background", ja: "デスクトップの背景", pt: "Plano de fundo da área de trabalho", zh: "桌面背景"));
        let mut file = vec![0u16; 4096];
        // SAFETY: the structure and its buffers live for the modal call.
        unsafe {
            let mut o: OPENFILENAMEW = zeroed();
            o.lStructSize = size_of::<OPENFILENAMEW>() as u32;
            o.lpstrFilter = filter.as_ptr();
            o.lpstrFile = file.as_mut_ptr();
            o.nMaxFile = file.len() as u32;
            o.lpstrTitle = title.as_ptr();
            o.Flags = OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
            if GetOpenFileNameW(&mut o) == 0 {
                return;
            }
            let n = file.iter().position(|&c| c == 0).unwrap_or(file.len());
            post_picture(id, PathBuf::from(String::from_utf16_lossy(&file[..n])));
        }
    });
}

fn post_picture(id: u32, path: PathBuf) {
    let ptr = Box::into_raw(Box::new(path));
    // The receiving window takes ownership only when posting succeeds.
    unsafe {
        let bar = BAR.load(Relaxed) as HWND;
        if bar.is_null() || PostMessageW(bar, WALL_PICKED, id as WPARAM, ptr as LPARAM) == 0 {
            drop(Box::from_raw(ptr));
        }
    }
}

/// `WALL_PICKED`: the file dialog's choice.
pub(crate) unsafe fn picked(wp: WPARAM, lp: LPARAM) {
    if lp == 0 {
        return;
    }
    let p = Box::from_raw(lp as *mut PathBuf);
    set(wp as u32, Some(&p));
}

/// The photo viewer's "Set as desktop background" (`winrust_common::deskwall::offer_to_bar`): the current desktop's picture while
/// the bar's own desktops are in use and there is more than one; otherwise it is the user's wallpaper, which the viewer sets.
pub(crate) unsafe fn offered(path: &Path) -> bool {
    if !vdesk::own() || desks_win::with(|m| m.desks.len()) < 2 || !path.is_file() {
        return false;
    }
    let id = desks_win::with(|m| m.cur_id());
    set(id, Some(path))
}

/// WinRust Settings set the main background (`winrust_common::deskwall::main_to_bar`): the current desktop drops a picture of its own,
/// so the change is seen where the user is.
pub(crate) unsafe fn to_main() -> bool {
    if !vdesk::own() {
        return false;
    }
    let (id, own) = desks_win::with(|m| (m.cur_id(), !m.desks[m.cur].wallpaper.is_empty()));
    !own || set(id, None)
}

/// The bar starts with its own desktops in use: the current desktop's picture, and the conversions still to do.
pub(crate) unsafe fn start() {
    if vdesk::own() {
        prepare_all();
        apply();
        desks_slide::warm(); // the push's devices, so no switch waits for them
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_replaced_under_the_same_name_is_another_picture() {
        let a = cache_key(r"C:\Pics\Sea.jpg", 100, 5000);
        assert_eq!(a, cache_key(r"c:\pics\sea.JPG", 100, 5000), "Windows' paths do not care for case");
        assert_ne!(a, cache_key(r"C:\Pics\Sea.jpg", 101, 5000));
        assert_ne!(a, cache_key(r"C:\Pics\Sea.jpg", 100, 5001));
        assert_eq!(a.len(), 16);
    }

    #[test]
    fn a_picture_is_kept_no_larger_than_the_largest_monitor_needs() {
        assert_eq!(kept_size(1920, 1080, (2560, 1440)), (1920, 1080), "a smaller one is kept as it is");
        assert_eq!(kept_size(7680, 4320, (2560, 1440)), (2560, 1440));
        assert_eq!(kept_size(6000, 2000, (2560, 1440)), (4320, 1440), "a wide one keeps its shape and still covers the height");
        assert_eq!(kept_size(0, 0, (2560, 1440)), (1, 1));
    }
}
