//! The devices of the thread (D3D11, D2D, DirectComposition), the move to the hardware adapter once it is ready,
//! composed windows, their targets and click regions.

use super::*;

// ---------------------------------------------------------------------------------------------------------------------
// the devices of the thread

/// What survives a lost device: factories, and what hangs on them.
pub(super) struct Shared {
    pub(super) factory: ID2D1Factory1,
    pub(super) dwrite: IDWriteFactory,
    pub(super) wic: IWICImagingFactory,
    pub(super) round: ID2D1StrokeStyle1,
    /// The built-in Inter, when the system can use it.
    pub(super) inter: Option<(IDWriteFactory6, IDWriteFontCollection2)>,
    /// The built-in Noto Color Emoji (Android's emoji), for text set in [`EMOJI_FAMILY`].
    pub(super) emoji: Option<IDWriteFontCollection2>,
    pub(super) face: &'static str,
}

/// The D3D11, D2D and DirectComposition devices; replaced as a whole when the GPU is lost.
pub(super) struct Dev {
    pub(super) epoch: u32,
    pub(super) d3d: ID3D11Device,
    pub(super) d2d: ID2D1Device,
    pub(super) dcomp: Option<IDCompositionDesktopDevice>,
    pub(super) targets: RefCell<HashMap<isize, Tgt>>,
}

/// What a window of ours shows through DirectComposition, and what was last told to it (calls with nothing new are skipped).
pub(super) struct Tgt {
    _target: IDCompositionTarget,
    pub(super) visual: IDCompositionVisual3,
    pub(super) content: usize,
    pub(super) opacity: u8,
    pub(super) rect: (i32, i32, i32, i32),
}

thread_local! {
    static SHARED: RefCell<Option<Rc<Shared>>> = const { RefCell::new(None) };
    pub(super) static DEV: RefCell<Option<Rc<Dev>>> = const { RefCell::new(None) };
    static GEN: Cell<u32> = const { Cell::new(1) };
    static COMPOSE: Cell<bool> = const { Cell::new(false) };
    static SHAPES: RefCell<HashMap<isize, Option<Vec<Rgn>>>> = RefCell::new(HashMap::new());
}

pub(super) fn shared() -> Result<Rc<Shared>> {
    if let Some(s) = SHARED.with_borrow(Clone::clone) {
        return Ok(s);
    }
    // SAFETY: factory creation has no preconditions beyond COM for WIC.
    let s = unsafe {
        let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let round = factory.CreateStrokeStyle(
            &D2D1_STROKE_STYLE_PROPERTIES1 {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 10.0,
                dashStyle: D2D1_DASH_STYLE_SOLID,
                dashOffset: 0.0,
                transformType: D2D1_STROKE_TRANSFORM_TYPE_NORMAL, // strokes scale with the icon, like SVG
            },
            None,
        )?;
        let (inter, face) = (inter(&dwrite), pick_face(&dwrite));
        let emoji = emoji(&dwrite);
        Rc::new(Shared { factory, dwrite, wic, round, inter, emoji, face })
    };
    SHARED.set(Some(s.clone()));
    Ok(s)
}

pub(super) fn current_dev() -> Option<Rc<Dev>> {
    DEV.with_borrow(Clone::clone)
}

/// The device of this thread, made on first use.
pub(super) fn dev() -> Result<Rc<Dev>> {
    if let Some(d) = current_dev() {
        return Ok(d);
    }
    let sh = shared()?;
    let d = Rc::new(create_dev(&sh.factory, composing())?);
    DEV.set(Some(d.clone()));
    Ok(d)
}

/// The LUID of the adapter this thread draws on, as `(high << 32) | low`, so that another program part (the video player's decoder) can put its
/// own device on the same adapter: a shared texture (`Canvas::shared_picture`) does not cross adapters. `None` when the thread is on a software
/// renderer (WARP, or the hardware device is still on its way: see `hardware_pending`); frames are then copied through the CPU.
pub fn adapter_luid() -> Option<i64> {
    use windows::Win32::Graphics::Dxgi::{DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIAdapter1};
    let d = dev().ok()?;
    // SAFETY: plain queries on the device's adapter; every object is local.
    unsafe {
        let a: IDXGIAdapter1 = d.d3d.cast::<IDXGIDevice>().ok()?.GetAdapter().ok()?.cast().ok()?;
        let desc = a.GetDesc1().ok()?;
        // WARP says it is software through the flag, and by its vendor (Microsoft) on builds that leave the flag out
        if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 || desc.VendorId == 0x1414 {
            return None;
        }
        Some((i64::from(desc.AdapterLuid.HighPart) << 32) | i64::from(desc.AdapterLuid.LowPart))
    }
}

/// The adapter the primary monitor (where the bar lives) is plugged into: frames for it need no copy between adapters.
fn primary_adapter() -> Option<IDXGIAdapter> {
    // SAFETY: plain DXGI enumeration; every object is local.
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let mut i = 0;
        while let Ok(adapter) = factory.EnumAdapters1(i) {
            let mut o = 0;
            while let Ok(out) = adapter.EnumOutputs(o) {
                if out.GetDesc().is_ok_and(|d| d.Monitor == monitor) {
                    return adapter.cast().ok();
                }
                o += 1;
            }
            i += 1;
        }
        None
    }
}

/// A hardware Direct3D device: the primary monitor's adapter, else the default one. `None` when the machine has none.
fn hardware_d3d() -> Option<ID3D11Device> {
    let mut d3d = None;
    let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
    // SAFETY: device creation with out-params that are locals.
    unsafe {
        if let Some(a) = primary_adapter() {
            let _ = D3D11CreateDevice(&a, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut d3d), None, None);
        }
        if d3d.is_none() {
            let _ = D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut d3d), None, None);
        }
    }
    d3d
}

fn create_dev(factory: &ID2D1Factory1, compose: bool) -> Result<Dev> {
    let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
    // SAFETY: device creation with out-params that are locals; the first adapter that works wins, WARP is the last resort.
    unsafe {
        let mut d3d = if FAST.get() {
            // fast start: the hardware device the background thread made if it is there; else WARP for now (it takes ~13 ms where
            // a hardware device takes ~170) and the hardware device replaces it when it is ready (`use_hardware`)
            let hw = HARDWARE.lock().ok().and_then(|mut h| h.dev.take());
            ON_WARP.set(hw.is_none());
            hw
        } else {
            hardware_d3d()
        };
        if d3d.is_none() {
            let mut w = None;
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_WARP, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut w), None, None)?;
            d3d = w;
        }
        let d3d = d3d.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        let d2d = factory.CreateDevice(&d3d.cast::<IDXGIDevice>()?)?;
        let dcomp = if compose { Some(DCompositionCreateDevice2::<_, IDCompositionDesktopDevice>(&d2d)?) } else { None };
        let epoch = GEN.get();
        Ok(Dev { epoch, d3d, d2d, dcomp, targets: RefCell::new(HashMap::new()) })
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// fast start: the first frame on WARP while the hardware device is made on another thread

/// The message the host window is sent when the hardware device is ready (`WM_APP + 120`; apps' own are `WM_APP + 1 ..= + 99`).
pub const WM_HARDWARE: u32 = 0x8000 + 120;

#[derive(Default)]
struct Hardware {
    started: bool,
    done: bool,
    dev: Option<ID3D11Device>,
    /// The window told when it is done.
    notify: isize,
}

static HARDWARE: std::sync::Mutex<Hardware> = std::sync::Mutex::new(Hardware { started: false, done: false, dev: None, notify: 0 });

thread_local! {
    static FAST: Cell<bool> = const { Cell::new(false) };
    /// The device in use is WARP only because the hardware one was not ready yet.
    static ON_WARP: Cell<bool> = const { Cell::new(false) };
}

fn post_hardware(to: isize) {
    // SAFETY: posting to a window; one that is gone just drops the message.
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(Some(HWND(to as *mut _)), WM_HARDWARE, windows::Win32::Foundation::WPARAM(0), windows::Win32::Foundation::LPARAM(0));
    }
}

/// The first frame of an app's window comes from a WARP device (13 ms) while a thread makes the hardware one (~170 ms, nearly all of
/// it the GPU driver loading); [`use_hardware`] swaps it in. Call it once, first thing in `main`, before any frame of this thread;
/// the thread's own device is made by `compose_windows` as always. Without it nothing changes (the bar does not use it).
pub fn fast_start() {
    FAST.set(true);
    let Ok(mut h) = HARDWARE.lock() else { return };
    if h.started {
        return;
    }
    h.started = true;
    drop(h);
    let _ = std::thread::Builder::new().name("d3d-start".into()).spawn(|| {
        let d3d = hardware_d3d();
        let Ok(mut h) = HARDWARE.lock() else { return };
        h.dev = d3d;
        h.done = true;
        let (to, any) = (h.notify, h.dev.is_some());
        drop(h);
        if to != 0 && any {
            post_hardware(to);
        }
    });
}

/// `hwnd` is told with [`WM_HARDWARE`] once the hardware device is ready (at once if it is).
pub fn notify_hardware(hwnd: isize) {
    let Ok(mut h) = HARDWARE.lock() else { return };
    h.notify = hwnd;
    let ready = h.done && h.dev.is_some();
    drop(h);
    if ready && ON_WARP.get() {
        post_hardware(hwnd);
    }
}

/// The thread draws on WARP for now and the hardware device is on its way (or ready, not swapped in yet): what is put on the GPU
/// now would be lost at the swap, so an app that holds big pictures waits.
pub fn hardware_pending() -> bool {
    ON_WARP.get() && HARDWARE.lock().is_ok_and(|h| !h.done || h.dev.is_some())
}

/// The hardware device is ready and the thread runs on WARP: the next frame is made anew on the hardware device (every picture of
/// the thread is stale, as after a lost device). True when it was swapped.
pub fn use_hardware() -> bool {
    if !ON_WARP.get() || !HARDWARE.lock().is_ok_and(|h| h.dev.is_some()) {
        return false;
    }
    lose_device();
    true
}

/// The GPU went away (or a test says so): every device-bound thing is rebuilt on its next frame.
pub fn lose_device() {
    GEN.set(GEN.get() + 1);
    DEV.set(None);
}

/// A failure that means the device is gone and must be made anew.
pub(super) fn device_gone(e: &windows::core::Error) -> bool {
    // DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, D2DERR_RECREATE_TARGET
    matches!(e.code().0 as u32, 0x887A_0005 | 0x887A_0007 | 0x8899_000C)
}

/// Whether the frames of the bar and its panels go through DirectComposition.
#[must_use]
pub fn composing() -> bool {
    COMPOSE.get()
}

/// The same for the thread that paces the frames: a layered window costs a readback and a copy per frame, so frames for it come
/// at 60 Hz, not on every tick of the screen.
static COMPOSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[must_use]
pub fn composed_anywhere() -> bool {
    COMPOSED.load(std::sync::atomic::Ordering::Relaxed)
}

/// Switches the windows to DirectComposition if this machine can (call it before any of them is made, on the UI thread).
/// `WINRUST_ULW=1` keeps the layered-window path; so does a machine where a DirectComposition target cannot be made.
pub fn compose_windows() -> bool {
    if std::env::var_os("WINRUST_ULW").is_some_and(|v| v != "0") {
        return false;
    }
    COMPOSE.set(true);
    if current_dev().is_some_and(|d| d.dcomp.is_none()) {
        lose_device(); // made before composition was asked for: made again with the composition device
    }
    let ok = dev().is_ok_and(|d| probe_target(&d));
    if !ok {
        COMPOSE.set(false);
        DEV.set(None);
    }
    COMPOSED.store(ok, std::sync::atomic::Ordering::Relaxed);
    ok
}

/// Surfaces made from now on are DIBs again (the self-test draws its reference with them).
pub fn compose_off() {
    COMPOSE.set(false);
}

/// Can a window of the kind we make take a DirectComposition target? Tried on a hidden 1x1 window.
fn probe_target(d: &Dev) -> bool {
    let Some(dc) = d.dcomp.as_ref() else { return false };
    // SAFETY: a window of the system's STATIC class, made and destroyed here.
    unsafe {
        let Ok(w) = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW, w!("STATIC"), None, WS_POPUP, 0, 0, 1, 1, None, None, None, None) else { return false };
        let ok = dc.CreateTargetForHwnd(w, true).and_then(|t| dc.CreateVisual().and_then(|v| t.SetRoot(&v))).is_ok();
        let _ = DestroyWindow(w);
        ok
    }
}

/// The extended style a window of ours is made with: no redirection bitmap when composed (DirectComposition draws it), a
/// layered window otherwise.
#[must_use]
pub fn window_ex() -> u32 {
    (if composing() { WS_EX_NOREDIRECTIONBITMAP } else { WS_EX_LAYERED }).0
}

/// The extended style of a window that must not catch the mouse at all (a shadow, a scrim, the tip, the toast). A composed
/// window that is merely `WS_EX_TRANSPARENT` still takes the pointer from other processes' windows; layered too, and given a
/// full opacity with [`through`], it does not (the same as the layered window it replaces).
#[must_use]
pub fn window_ex_through() -> u32 {
    window_ex() | WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0
}

/// Makes a window made with [`window_ex_through`] live: once it is composed, a layered window shows nothing until it has its
/// attributes (and a layered window painted by `UpdateLayeredWindow` must not have them set, so the fallback is left alone).
pub fn through(hwnd: HWND) {
    if composing() {
        // SAFETY: a window of ours.
        unsafe {
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
        }
    }
}

/// A window of ours is being destroyed: its DirectComposition target (with its visual) and its click region are let go. The
/// cache is keyed by the handle value, which the system hands out again, so an entry left behind would be found by the next
/// window with that value, which would then show another window's visual. Call it from `WM_DESTROY` (or after `DestroyWindow`).
pub fn forget_window(hwnd: HWND) {
    let key = hwnd.0 as isize;
    if let Some(d) = current_dev()
        && let Ok(mut targets) = d.targets.try_borrow_mut()
    {
        targets.remove(&key);
    }
    let _ = SHAPES.try_with(|m| m.try_borrow_mut().map(|mut m| m.remove(&key)));
}

/// Drops the targets of windows that are gone without having said so (a safety net for a destroy path that does not call
/// [`forget_window`]); done when a new target is made, which is rare.
pub(super) fn prune_targets(targets: &mut HashMap<isize, Tgt>) {
    // SAFETY: IsWindow only asks whether a handle value is a window.
    targets.retain(|&k, _| unsafe { IsWindow(Some(HWND(k as *mut _))).as_bool() });
}

pub(super) fn make_target(dev: &Dev, hwnd: HWND) -> Result<Tgt> {
    let dc = dev.dcomp.as_ref().ok_or_else(|| windows::core::Error::from(E_FAIL))?;
    // SAFETY: a target on our own window and a visual that is its root.
    unsafe {
        let target = dc.CreateTargetForHwnd(hwnd, true)?;
        let visual = dc.CreateVisual()?;
        target.SetRoot(&visual)?;
        Ok(Tgt { _target: target, visual: visual.cast()?, content: 0, opacity: 255, rect: (i32::MIN, 0, 0, 0) })
    }
}

/// How much video memory this process uses on the device's adapter, MB: (local, non-local). For the benchmark and self-test.
pub fn gpu_memory() -> Option<(f64, f64)> {
    use windows::Win32::Graphics::Dxgi::{DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL, IDXGIAdapter3};
    let d = current_dev()?;
    // SAFETY: plain queries on the device's adapter.
    unsafe {
        let a: IDXGIAdapter3 = d.d3d.cast::<IDXGIDevice>().ok()?.GetAdapter().ok()?.cast().ok()?;
        let use_of = |g| {
            let mut i = windows::Win32::Graphics::Dxgi::DXGI_QUERY_VIDEO_MEMORY_INFO::default();
            a.QueryVideoMemoryInfo(0, g, &mut i).map(|()| i.CurrentUsage as f64 / 1_048_576.0)
        };
        Some((use_of(DXGI_MEMORY_SEGMENT_GROUP_LOCAL).ok()?, use_of(DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL).ok()?))
    }
}

/// Waits until the GPU has finished everything queued so far and says how long that took (the benchmark's measure of what a
/// frame still costs the GPU after the CPU is done with it). Never used by the bar itself.
pub fn gpu_wait() -> std::time::Duration {
    use windows::Win32::Graphics::Direct3D11::{D3D11_QUERY_DESC, D3D11_QUERY_EVENT, ID3D11Query};
    let Some(d) = current_dev() else { return std::time::Duration::ZERO };
    // SAFETY: an event query on the thread's device, polled with the raw vtable because `GetData` answers S_FALSE while the
    // work is still running and the bindings fold that into success.
    unsafe {
        let Ok(ctx) = d.d3d.GetImmediateContext() else { return std::time::Duration::ZERO };
        let mut q: Option<ID3D11Query> = None;
        if d.d3d.CreateQuery(&D3D11_QUERY_DESC { Query: D3D11_QUERY_EVENT, MiscFlags: 0 }, Some(&mut q)).is_err() {
            return std::time::Duration::ZERO;
        }
        let Some(q) = q else { return std::time::Duration::ZERO };
        ctx.End(&q);
        ctx.Flush();
        let started = std::time::Instant::now();
        while (Interface::vtable(&ctx).GetData)(Interface::as_raw(&ctx), Interface::as_raw(&q), std::ptr::null_mut(), 0, 0).0 != 0 {
            std::hint::spin_loop();
        }
        started.elapsed()
    }
}

/// Gives back what the devices cache (the memory of panels that are closed): once a panel is gone.
pub fn trim() {
    let Some(d) = current_dev() else { return };
    // SAFETY: plain calls on the devices.
    unsafe {
        d.d2d.ClearResources(0);
        if let Ok(dxgi) = d.d3d.cast::<IDXGIDevice3>() {
            dxgi.Trim();
        }
    }
}

/// Everything that was painted and presented since the last call reaches the screen together. Once per frame of an owner.
pub fn commit() {
    let _ = commit_checked();
}

/// Submit without waiting; a popup host can close instead of leaving a
/// detached visual on screen when the compositor rejects this frame.
pub fn commit_checked() -> bool {
    let Some(d) = current_dev() else { return !composing() };
    let Some(dc) = d.dcomp.as_ref() else { return !composing() };
    // SAFETY: plain calls on the devices.
    let result = unsafe { dc.Commit() };
    let lost = result.as_ref().is_err_and(device_gone) || unsafe { d.d3d.GetDeviceRemovedReason().is_err() };
    if lost { lose_device(); }
    result.is_ok() && !lost
}

/// Use only on the owning UI thread at a reveal/activation boundary, not
/// on each animation frame. Reports commit errors and waits for processing.
pub fn commit_and_wait() -> bool {
    let Some(d) = current_dev() else { return false };
    let Some(dc) = d.dcomp.as_ref() else { return false };
    let result = unsafe { dc.Commit().and_then(|()| dc.WaitForCommitCompletion()) };
    if result.as_ref().is_err_and(|e| device_gone(e)) {
        lose_device();
    }
    result.is_ok()
}

/// A rectangle of a window's click region, device pixels in window coordinates; `r` rounds its corners.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgn {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub r: i32,
}

/// Cuts a composed window to the union of `parts` (what is outside neither shows nor catches the mouse) or, with `None`, gives
/// it back whole. A rounded part is one pixel wider on every side, so the smooth edge of what is drawn is not clipped. Only when
/// the shape changed. Layered windows (`WINRUST_ULW=1`) are cut too: their faint shadow pixels are not transparent enough to
/// click through, so a control with a wide shadow margin would swallow the clicks round it.
pub fn shape(hwnd: HWND, parts: Option<&[Rgn]>) {
    let (key, parts) = (hwnd.0 as isize, parts.filter(|p| !p.is_empty()).map(<[Rgn]>::to_vec));
    if SHAPES.with_borrow(|m| m.get(&key) == Some(&parts)) {
        return;
    }
    // SAFETY: regions are made here and handed to the window, which owns them from then on (freed again if it refuses).
    let set = unsafe {
        let rgn = parts.as_deref().map(|p| {
            let mut acc = HRGN::default();
            for r in p {
                let part = if r.r > 0 { CreateRoundRectRgn(r.x - 1, r.y - 1, r.x + r.w + 2, r.y + r.h + 2, 2 * r.r + 2, 2 * r.r + 2) } else { CreateRectRgn(r.x, r.y, r.x + r.w, r.y + r.h) };
                if acc.is_invalid() {
                    acc = part;
                } else {
                    CombineRgn(Some(acc), Some(acc), Some(part), RGN_OR);
                    let _ = DeleteObject(part.into());
                }
            }
            acc
        });
        let set = SetWindowRgn(hwnd, rgn, false) != 0;
        if !set && let Some(r) = rgn {
            let _ = DeleteObject(r.into());
        }
        set
    };
    // Remembered only when the window took it (a refused shape is tried again at the next frame), and a window that is gone is
    // forgotten: its handle value may come back for a new window, which must not be believed to be cut already.
    SHAPES.with_borrow_mut(|m| {
        m.retain(|&k, _| unsafe { IsWindow(Some(HWND(k as *mut _))).as_bool() });
        if set {
            m.insert(key, parts);
        }
    });
}
