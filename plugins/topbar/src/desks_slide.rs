//! topbar: the push between the bar's own desktops. Going to a higher-numbered desktop pushes the screen to the left and the new
//! one comes in from the right; a lower one the other way.
//!
//! On every monitor the bar takes the screen's picture (Desktop Duplication; the bar's own windows are left out of it), lays it
//! in a click-through window just under the bar, switches the windows underneath, waits for the new desktop to be drawn and
//! takes its picture too (the cover is left out of that one). Only then does the slide start, so no capture work falls into it:
//! the two pictures sit side by side in one DirectComposition visual tree, and DWM itself moves them with an ease-out curve at the
//! monitor's refresh rate (165 frames a second on a 165 Hz screen), presented with the rest of the screen, so there is no tearing
//! and no gap between them. The bar stays where it is: it is the same on every desktop. A new switch during a slide ends it at
//! once. No slide (the switch is as before) with a fullscreen game on either desktop, when Windows' animations are off (reduced
//! motion, Battery Saver), or when a picture cannot be taken.
use super::*;
use std::time::Instant;
use windows_sys::Win32::Graphics::Dwm::DwmFlush;
use windows_sys::Win32::System::Threading::Sleep;
use windows::Win32::Graphics::Direct3D11::{D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D};
use windows::Win32::Graphics::DirectComposition::{DCompositionCreateDevice, IDCompositionDevice, IDCompositionSurface, IDCompositionTarget, IDCompositionVisual};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT_B8G8R8A8_UNORM};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_OUTDUPL_FRAME_INFO, IDXGIAdapter1, IDXGIDevice, IDXGIFactory1, IDXGIOutput1, IDXGIOutputDuplication, IDXGIResource};
use windows::core::Interface;

/// How long the push takes, ms.
pub(crate) const MS: u32 = 240;
/// Timer on the bar: the slide is over.
pub(crate) const SLIDE_TIMER: usize = 23;

/// The ease-out of the push at `u` (0..1 of its time): fast at first, settling softly (what [`cubic`] gives DWM).
#[cfg(test)]
pub(crate) fn ease(u: f32) -> f32 {
    let v = 1.0 - u.clamp(0.0, 1.0);
    1.0 - v * v * v
}

/// The polynomial DirectComposition animates an offset with, for a move of `delta` pixels from `from` over `ms` milliseconds
/// following [`ease`]: value(t) = c0 + c1·t + c2·t² + c3·t³, t in seconds.
pub(crate) fn cubic(from: f32, delta: f32, ms: u32) -> (f32, f32, f32, f32) {
    let t = ms as f32 / 1000.0;
    // 1 - (1 - t/T)³ = 3t/T - 3t²/T² + t³/T³
    (from, delta * 3.0 / t, -delta * 3.0 / (t * t), delta / (t * t * t))
}

/// Where the two pictures stand at `u` (0..1) of the push of a monitor `w` wide, going `dir` (+1: to a higher desktop, the screen
/// moves left): the old one, and the new one beside it with no gap (the two visuals get the same curve, the new one `w` further).
#[cfg(test)]
pub(crate) fn offsets(dir: i32, w: f32, u: f32) -> (f32, f32) {
    let old = -(dir as f32) * w * ease(u);
    (old, old + dir as f32 * w)
}

/// The way of a switch from desktop `from` to `to`: +1 to a higher-numbered one (the screen is pushed to the left), -1 back.
pub(crate) fn direction(from: usize, to: usize) -> i32 {
    if to > from { 1 } else { -1 }
}

/// The switch is instant: a fullscreen game on either desktop (a cover over it would knock it out of fullscreen), Windows'
/// animations off (reduced motion; Battery Saver turns them off too), or Battery Saver on.
pub(crate) fn instant(game: bool, animations_on: bool, battery_saver: bool) -> bool {
    game || !animations_on || battery_saver
}

/// Windows' animations are on (Settings > Accessibility > Visual effects) and Battery Saver is off.
pub(crate) unsafe fn may_animate() -> bool {
    let mut on = 1i32;
    SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0);
    let mut p: SYSTEM_POWER_STATUS = zeroed();
    let saver = GetSystemPowerStatus(&mut p) != 0 && p.SystemStatusFlag & 1 != 0;
    !instant(false, on != 0, saver)
}

/// One monitor's part of a push: its cover window and the two pictures.
struct Cover {
    hwnd: HWND,
    width: i32,
    dup: IDXGIOutputDuplication,
    _target: IDCompositionTarget,
    old: IDCompositionVisual,
    new: IDCompositionVisual,
    _old_pic: IDCompositionSurface,
    new_pic: IDCompositionSurface,
}

struct Push {
    _dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    dc: IDCompositionDevice,
    covers: Vec<Cover>,
    dir: i32,
    /// What the user waited before the slide began (the pictures and the switch), ms, for the log.
    began: Instant,
    capture_ms: f32,
    /// The frame times DWM showed during the slide, measured on a thread.
    frames: Option<std::thread::JoinHandle<(Vec<f32>, f32)>>,
    /// Shown once the slide is over (the desktop's name).
    after: Option<Box<dyn FnOnce()>>,
}

thread_local! {
    static PUSH: RefCell<Option<Push>> = const { RefCell::new(None) };
    /// The Direct3D and DirectComposition devices of the pushes, made once (making them takes most of 200 ms, which no switch may
    /// wait for): on the adapter of the primary monitor.
    static DEVICES: RefCell<Option<Devices>> = const { RefCell::new(None) };
}

#[derive(Clone)]
struct Devices {
    adapter: IDXGIAdapter1,
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    dc: IDCompositionDevice,
}

unsafe fn make_devices() -> Option<Devices> {
    let f: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
    let adapter: IDXGIAdapter1 = f.EnumAdapters1(0).ok()?;
    let (mut dev, mut ctx) = (None, None);
    D3D11CreateDevice(&adapter, windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN, windows::Win32::Foundation::HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx)).ok()?;
    let (dev, ctx): (ID3D11Device, ID3D11DeviceContext) = (dev?, ctx?);
    let dc: IDCompositionDevice = DCompositionCreateDevice(&dev.cast::<IDXGIDevice>().ok()?).ok()?;
    Some(Devices { adapter, dev, ctx, dc })
}

/// The devices, made the first time (a device that was lost, by a driver update or a GPU reset, is made again).
unsafe fn devices() -> Option<Devices> {
    let have = DEVICES.with_borrow(|d| d.clone()).filter(|d| unsafe { d.dev.GetDeviceRemovedReason().is_ok() });
    if have.is_some() {
        return have;
    }
    let made = make_devices();
    DEVICES.set(made.clone());
    made
}

/// Window motion uses the same warmed GPU device as desktop transitions.
/// It does not change the live bar's ULW/DComp selection.
pub(crate) unsafe fn motion_device() -> Option<(IDCompositionDevice, ID3D11DeviceContext, ID3D11Device, IDXGIAdapter1)> {
    let d = devices()?;
    Some((d.dc,d.ctx,d.dev,d.adapter))
}

/// Makes the devices ahead of the first switch (the bar's start, with its own desktops in use).
pub(crate) unsafe fn warm() {
    let _ = devices();
}

unsafe extern "system" fn cover_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    DefWindowProcW(h, m, w, l)
}

/// A click-through window over monitor `r` that never takes the focus and is left out of screen pictures (so the picture of the
/// new desktop is taken through it).
unsafe fn cover_window(r: RECT) -> HWND {
    let class = wide("topbar_desk_push");
    let wc = WNDCLASSW { lpfnWndProc: Some(cover_proc), hInstance: GetModuleHandleW(null()), lpszClassName: class.as_ptr(), ..zeroed() };
    RegisterClassW(&wc);
    let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED;
    let h = CreateWindowExW(ex, class.as_ptr(), null(), WS_POPUP, r.left, r.top, r.right - r.left, r.bottom - r.top, null_mut(), null_mut(), GetModuleHandleW(null()), null());
    if !h.is_null() {
        SetLayeredWindowAttributes(h, 0, 255, LWA_ALPHA); // composed and layered at full opacity: shown, and the mouse goes through
        SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE);
    }
    h
}

/// The bar's windows (bars and their shadows) left out of screen pictures, or back in them: the bar is not part of the slide.
unsafe fn bars_out_of_pictures(out: bool) {
    for b in bars::all() {
        for h in [b.hwnd, b.shadow] {
            if !h.is_null() {
                SetWindowDisplayAffinity(h, if out { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE });
            }
        }
    }
}

/// The newest picture the duplication has (waiting up to `wait` ms for the first, then taking whatever came after it), copied
/// into `pic`. False when there is none.
unsafe fn take(ctx: &ID3D11DeviceContext, dup: &IDXGIOutputDuplication, pic: &IDCompositionSurface, wait: u32) -> bool {
    let mut got = false;
    let mut timeout = wait;
    loop {
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut res: Option<IDXGIResource> = None;
        if dup.AcquireNextFrame(timeout, &mut info, &mut res).is_err() {
            break;
        }
        // a frame that only moved the pointer has no new picture
        if (info.LastPresentTime != 0 || !got)
            && let Some(tex) = res.and_then(|r| r.cast::<ID3D11Texture2D>().ok())
        {
            let mut at = windows::Win32::Foundation::POINT::default();
            if let Ok(dst) = pic.BeginDraw::<ID3D11Texture2D>(None, &mut at) {
                ctx.CopySubresourceRegion(&dst, 0, at.x as u32, at.y as u32, 0, &tex, 0, None);
                let _ = pic.EndDraw();
                got = true;
            }
        }
        let _ = dup.ReleaseFrame();
        timeout = 0; // and the rest of what is queued, so the picture is the newest
    }
    got
}

/// Ends a push still on the screen at once (a new switch, the bar going), showing what waited for it.
pub(crate) unsafe fn finish_now() {
    let Some(p) = PUSH.take() else { return };
    KillTimer(BAR.load(Relaxed) as HWND, SLIDE_TIMER);
    for c in &p.covers {
        DestroyWindow(c.hwnd);
    }
    bars_out_of_pictures(false);
    if let Some(f) = p.after {
        f();
    }
}

/// Starts a push from desktop `from` to `to`: the screen's picture lies over every monitor the bar can take a picture of, so the
/// windows can be switched underneath. False when there is no push (the rules of [`instant`], or no picture): switch as before.
pub(crate) unsafe fn begin(from: usize, to: usize, game: bool) -> bool {
    finish_now();
    if game || !may_animate() {
        return false;
    }
    let t0 = Instant::now();
    match build(direction(from, to)) {
        Some(mut p) => {
            p.capture_ms = t0.elapsed().as_secs_f32() * 1000.0;
            p.began = t0;
            PUSH.set(Some(p));
            true
        }
        None => {
            bars_out_of_pictures(false);
            false
        }
    }
}

unsafe fn build(dir: i32) -> Option<Push> {
    // one Direct3D device on the adapter of the primary monitor: the monitors it drives get the push (another adapter's switch
    // instantly)
    let Devices { adapter, dev, ctx, dc } = devices()?;
    bars_out_of_pictures(true);
    let mut covers = Vec::new();
    let mut i = 0;
    while let Ok(o) = adapter.EnumOutputs(i) {
        i += 1;
        let r = o.GetDesc().ok()?.DesktopCoordinates;
        let o: IDXGIOutput1 = o.cast().ok()?;
        // a monitor whose picture cannot be taken (a secure desktop, another process's exclusive fullscreen): no push at all
        let dup = o.DuplicateOutput(&dev).ok()?;
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let old_pic = dc.CreateSurface(w as u32, h as u32, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_IGNORE).ok()?;
        let new_pic = dc.CreateSurface(w as u32, h as u32, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_IGNORE).ok()?;
        // the first frame is the screen as it is; the next ones come once the bar has left the pictures (two refreshes at most)
        if !take(&ctx, &dup, &old_pic, 100) {
            return None;
        }
        DwmFlush();
        take(&ctx, &dup, &old_pic, 20);
        let hwnd = cover_window(RECT { left: r.left, top: r.top, right: r.right, bottom: r.bottom });
        if hwnd.is_null() {
            return None;
        }
        let target = dc.CreateTargetForHwnd(whwnd(hwnd), true).ok()?;
        let root = dc.CreateVisual().ok()?;
        let (old, new) = (dc.CreateVisual().ok()?, dc.CreateVisual().ok()?);
        old.SetContent(&old_pic).ok()?;
        new.SetContent(&new_pic).ok()?;
        let _ = new.SetOffsetX2(dir as f32 * w as f32); // beside the old one, off the monitor until the push
        root.AddVisual(&old, false, None::<&IDCompositionVisual>).ok()?;
        root.AddVisual(&new, true, &old).ok()?;
        target.SetRoot(&root).ok()?;
        covers.push(Cover { hwnd, width: w, dup, _target: target, old, new, _old_pic: old_pic, new_pic });
    }
    if covers.is_empty() {
        return None;
    }
    dc.Commit().ok()?;
    // the covers just under the bar (the bar stays over the push), shown without taking the focus; on the screen before anything moves
    for c in &covers {
        // under the bar of its own monitor (the main bar, or the one a monitor of its own has)
        let mut r: RECT = zeroed();
        GetWindowRect(c.hwnd, &mut r);
        let bar = bars::all().iter().find(|b| b.mon.get().rect == (r.left, r.top, r.right, r.bottom)).map_or(BAR.load(Relaxed) as HWND, |b| b.hwnd);
        SetWindowPos(c.hwnd, if bar.is_null() { HWND_TOPMOST } else { bar }, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
    DwmFlush();
    Some(Push { _dev: dev, ctx, dc, covers, dir, began: Instant::now(), capture_ms: 0.0, frames: None, after: None })
}

/// The windows have been switched under the covers (`shown`: the windows that came back): once they are drawn, the new desktop's
/// picture is taken and the push runs; `after` (the desktop's name) is shown when it is over.
pub(crate) unsafe fn run(shown: &[HWND], after: Box<dyn FnOnce()>) {
    let Some(mut p) = PUSH.take() else {
        after();
        return;
    };
    // drawn: every window that came back is on the screen (the show is asynchronous), and DWM has composed a frame since
    let t = Instant::now();
    while t.elapsed().as_millis() < 120 && shown.iter().any(|&h| IsWindowVisible(h) == 0 && IsWindow(h) != 0) {
        Sleep(2);
    }
    DwmFlush();
    DwmFlush();
    let mut all = true;
    for c in &p.covers {
        all &= take(&p.ctx, &c.dup, &c.new_pic, 50);
    }
    if !all {
        // no picture of the new desktop: it is there under the covers already; they go
        PUSH.set(Some(Push { after: Some(after), ..p }));
        finish_now();
        return;
    }
    for c in &p.covers {
        let w = c.width as f32;
        let ease_to = |visual: &IDCompositionVisual, from: f32| {
            let Ok(a) = p.dc.CreateAnimation() else { return };
            let (c0, c1, c2, c3) = cubic(from, -(p.dir as f32) * w, MS);
            let _ = a.AddCubic(0.0, c0, c1, c2, c3);
            let _ = a.End(f64::from(MS) / 1000.0, from - p.dir as f32 * w);
            let _ = visual.SetOffsetX(&a);
        };
        ease_to(&c.old, 0.0);
        ease_to(&c.new, p.dir as f32 * w);
    }
    let waited = p.began.elapsed().as_secs_f32() * 1000.0;
    let _ = p.dc.Commit();
    // the frames DWM shows during the slide, timed on a thread of their own (the bar's thread is free meanwhile)
    p.frames = Some(std::thread::spawn(|| frame_times(MS + 40)));
    p.after = Some(after);
    let capture = p.capture_ms;
    PUSH.set(Some(p));
    LAST.set((capture, waited));
    SetTimer(BAR.load(Relaxed) as HWND, SLIDE_TIMER, MS + 30, None);
}

thread_local! {
    /// The last push's picture time and the time until its slide began, ms (for the log).
    static LAST: Cell<(f32, f32)> = const { Cell::new((0.0, 0.0)) };
}

/// The time between the frames DWM composes for `ms` milliseconds, and its refresh period, both ms.
fn frame_times(ms: u32) -> (Vec<f32>, f32) {
    let mut out = Vec::new();
    // SAFETY: plain DWM queries.
    let period = unsafe {
        let mut ti: windows_sys::Win32::Graphics::Dwm::DWM_TIMING_INFO = zeroed();
        ti.cbSize = size_of::<windows_sys::Win32::Graphics::Dwm::DWM_TIMING_INFO>() as u32;
        let mut f = 0i64;
        let _ = windows::Win32::System::Performance::QueryPerformanceFrequency(&mut f);
        if windows_sys::Win32::Graphics::Dwm::DwmGetCompositionTimingInfo(null_mut(), &mut ti) == 0 && f > 0 { ti.qpcRefreshPeriod as f32 * 1000.0 / f as f32 } else { 0.0 }
    };
    let start = Instant::now();
    let mut last = Instant::now();
    while start.elapsed().as_millis() < u128::from(ms) {
        // SAFETY: waits for DWM's next composition.
        unsafe { DwmFlush() };
        out.push(last.elapsed().as_secs_f32() * 1000.0);
        last = Instant::now();
    }
    (out, period)
}

/// `SLIDE_TIMER`: the push is over: the covers go, the bar is in screen pictures again, the desktop's name shows, and what the
/// push took is written to `%LOCALAPPDATA%\WinRust\desk-push.txt`.
pub(crate) unsafe fn done(bar: HWND) {
    KillTimer(bar, SLIDE_TIMER);
    let frames = PUSH.with_borrow_mut(|p| p.as_mut().and_then(|p| p.frames.take()));
    finish_now();
    if let Some((times, period)) = frames.and_then(|f| f.join().ok()) {
        let worst = times.iter().skip(1).copied().fold(0.0f32, f32::max);
        let (capture, waited) = LAST.get();
        let line = format!(
            "last push: first picture and cover {capture:.1} ms, until the slide began {waited:.1} ms; slide {MS} ms: {} frames, worst frame {worst:.2} ms (refresh {period:.2} ms)\r\n",
            times.len()
        );
        let path = desks_safe::path().with_file_name("desk-push.txt");
        let _ = std::fs::write(path, line);
    }
}

/// For the probe on its own desktop: a cover over the primary monitor with two pictures (blank, as no screen is read there) and the
/// push's animation committed, without Desktop Duplication. The time it took, ms, and whether everything was made.
#[cfg(test)]
pub(crate) unsafe fn cover_alone(r: RECT) -> (f32, f32, bool) {
    let t = Instant::now();
    let warm = devices().is_some();
    let devices_ms = t.elapsed().as_secs_f32() * 1000.0;
    let t = Instant::now();
    let made = warm && (|| -> Option<()> {
        let Devices { dc, .. } = devices()?;
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let hwnd = cover_window(r);
        let target = dc.CreateTargetForHwnd(whwnd(hwnd), true).ok()?;
        let root = dc.CreateVisual().ok()?;
        for k in 0..2 {
            let pic = dc.CreateSurface(w as u32, h as u32, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_IGNORE).ok()?;
            let mut at = windows::Win32::Foundation::POINT::default();
            let _ = pic.BeginDraw::<ID3D11Texture2D>(None, &mut at).ok()?;
            pic.EndDraw().ok()?;
            let v = dc.CreateVisual().ok()?;
            v.SetContent(&pic).ok()?;
            let a = dc.CreateAnimation().ok()?;
            let (c0, c1, c2, c3) = cubic(k as f32 * w as f32, -(w as f32), MS);
            a.AddCubic(0.0, c0, c1, c2, c3).ok()?;
            a.End(f64::from(MS) / 1000.0, c0 - w as f32).ok()?;
            v.SetOffsetX(&a).ok()?;
            root.AddVisual(&v, true, None::<&IDCompositionVisual>).ok()?;
        }
        target.SetRoot(&root).ok()?;
        dc.Commit().ok()?;
        SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        DestroyWindow(hwnd);
        Some(())
    })()
    .is_some();
    (devices_ms, t.elapsed().as_secs_f32() * 1000.0, made)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_push_eases_out_and_ends_where_it_should() {
        assert_eq!((ease(0.0), ease(1.0)), (0.0, 1.0));
        assert!(ease(0.5) > 0.8, "most of the way in the first half: an ease-out");
        let mut last = 0.0;
        for i in 1..=100 {
            let e = ease(i as f32 / 100.0);
            assert!(e >= last, "never back");
            last = e;
        }
        assert_eq!(ease(2.0), 1.0, "past its time it stays at the end");
    }

    #[test]
    fn the_two_pictures_move_together_with_no_gap() {
        for dir in [1, -1] {
            for i in 0..=20 {
                let (old, new) = offsets(dir, 2560.0, i as f32 / 20.0);
                assert_eq!(new - old, dir as f32 * 2560.0);
            }
            let (old, new) = offsets(dir, 2560.0, 1.0);
            assert_eq!((old, new), (-(dir as f32) * 2560.0, 0.0), "the new desktop ends exactly in place");
        }
        // to a higher desktop the screen goes left and the new one comes in from the right
        assert!(offsets(1, 100.0, 0.5).0 < 0.0 && offsets(1, 100.0, 0.5).1 > 0.0);
        assert_eq!((direction(0, 3), direction(3, 1)), (1, -1));
    }

    #[test]
    fn dwms_curve_is_the_same_ease() {
        let (c0, c1, c2, c3) = cubic(0.0, -2560.0, MS);
        for i in 0..=24 {
            let t = i as f32 * MS as f32 / 1000.0 / 24.0;
            let v = c0 + c1 * t + c2 * t * t + c3 * t * t * t;
            let want = -2560.0 * ease(t / (MS as f32 / 1000.0));
            assert!((v - want).abs() < 0.5, "{v} vs {want}");
        }
    }

    #[test]
    fn a_game_or_animations_off_or_battery_saver_switch_at_once() {
        assert!(!instant(false, true, false));
        assert!(instant(true, true, false), "a fullscreen game on either desktop");
        assert!(instant(false, false, false), "reduced motion");
        assert!(instant(false, true, true), "Battery Saver");
    }
}
