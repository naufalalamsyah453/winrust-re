//! The host of an application window: an ordinary top-level window whose caption, frame, corners and shadow are drawn by us.
//!
//! * The window is `WS_OVERLAPPEDWINDOW` with `WS_EX_NOREDIRECTIONBITMAP`: Windows still treats it as a window with a caption
//!   (minimize, maximize and close animations, Alt+Space, Aero Snap, the Snap Layouts flyout over a maximize button), while a
//!   DirectComposition surface is all there is to see. `WM_NCCALCSIZE` gives the whole top to the client and keeps the
//!   system's invisible resize borders on the other three sides, as Windows Terminal does, so a snapped window has no gaps.
//! * The corners are 16 DIPs, which Windows does not offer (it rounds by 8): the content is drawn square, its corners are made
//!   transparent ([`Canvas::round_corners`]), and the window's own rounding is switched off.
//! * The shadow is a second window under the first, click-through, that follows it ([`paint_shadow`]); the system's is not
//!   asked for (no frame is extended into the client area).
//! * Without DirectComposition (`WINRUST_ULW=1`, a machine that cannot) the window is an ordinary redirected one: the frame is
//!   painted into a DIB and copied at once, the corners are a window region, there is no shadow window.
//!
//! The app is a [`App`]; this module is only Win32: messages in, [`Core`] calls out.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{GlobalFree, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWA_CLOAK, DWMWA_TRANSITIONS_FORCEDISABLED, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{BeginPaint, ClientToScreen, EndPaint, GetDC, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, MonitorFromRect, MonitorFromWindow, PAINTSTRUCT, ReleaseDC, ScreenToClient};
use windows_sys::Win32::System::DataExchange::{COPYDATASTRUCT, CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::Ime::{CANDIDATEFORM, CFS_CANDIDATEPOS, CFS_POINT, COMPOSITIONFORM, GCS_RESULTREADSTR, GCS_RESULTSTR, ImmGetCompositionStringW, ImmGetContext, ImmReleaseContext, ImmSetCandidateWindow, ImmSetCompositionWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, GetCapture, GetDoubleClickTime, GetKeyState, ReleaseCapture, SetCapture, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent, VK_CONTROL, VK_ESCAPE, VK_MENU, VK_SHIFT};
use windows_sys::Win32::UI::Shell::{DragFinish, DragQueryFileW, HDROP};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::anim;
use crate::core::{Act, App, COPYDATA_MAX, Core, HostReq, Nc, RADIUS};
use crate::frame::{Button, Cursor, Mods, Stand, WIN_MAX, wm_char};
use crate::gfx::{self, Canvas, Gfx, Rect, Rgba, Rgn, Surface};
use crate::pacing;
use winrust_common::style;

/// How an app's window is made.
pub struct Options {
    /// The window class (one per app).
    pub class: &'static str,
    /// The client area's size, DIPs.
    pub size: (f32, f32),
    /// The icon's resource number in the exe (0: none).
    pub icon: u16,
    /// Where the window remembers its place between runs.
    pub place_file: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Self { class: "winrust_app", size: (1160.0, 740.0), icon: 0, place_file: None }
    }
}

/// How far the shadow reaches round the window (the mockup's `0 40px 100px`: three standard deviations of the blur), DIPs, and how
/// far it is moved down.
pub const SHADOW_PAD: f32 = 150.0;
pub const SHADOW_DY: f32 = 40.0;

/// What the shadow window shows for a window of `w` × `h` DIPs, which stands at `(SHADOW_PAD, SHADOW_PAD)`: the soft shadow and
/// the 1-px ring just outside the window (the mockup's `0 0 0 1px rgba(0,0,0,.6)`).
pub fn paint_shadow(c: &mut Canvas<'_>, w: f32, h: f32) {
    let r = Rect::new(SHADOW_PAD, SHADOW_PAD, w, h);
    c.shadow(r, RADIUS, SHADOW_DY, 100.0, Rgba::css(0, 0, 0, 0.55));
    // A CSS outer shadow must not cover the application's interior even if the
    // main composition visual is temporarily missing during a restore.
    c.erase_rounded(r, RADIUS);
    c.ring(r.inset(-1.0), RADIUS + 1.0, 1.0, Rgba::css(0, 0, 0, 0.6));
}

/// The size of the shadow window's picture for a window of `w` × `h` DIPs.
#[must_use]
pub fn shadow_extent(w: f32, h: f32) -> (f32, f32) {
    (w + 2.0 * SHADOW_PAD, h + 2.0 * SHADOW_PAD + SHADOW_DY)
}

// ---------------------------------------------------------------------------------------------------------------------
// the host

const T_WAKE: usize = 1;
const T_DUE: usize = 2;
// A deferred compositor refresh after the window manager finishes showing or activating us.
const T_RESHOW: usize = 3;
const T_POPUP: usize = 4;
/// Posted by the WinRust taskbar after a foreground/restore transition.
pub const WM_PRESENT_REFRESH: u32 = WM_APP + 121;
/// Versioned taskbar-to-host protocol; the owner thread does the restore and
/// acknowledges only after submitting and synchronizing its new frame.
pub const WM_TASKBAR_RESTORE: u32 = WM_APP + 122;
pub const WM_TASKBAR_RESTORED: u32 = WM_APP + 123;
// Only the owner thread may reveal a retained popup. Epoch-tag outside
// dismissals so a click on its opener cannot close the just-revealed popup.
const WM_POPUP_REVEAL: u32 = WM_APP + 124;
const WM_POPUP_DISMISS: u32 = WM_APP + 125;
const RESTORE_CAP: &str = "WinRust.RestoreProtocol.1";
const RESTORE_TOKEN: &str = "WinRust.RestoreToken";
const RESTORE_TARGET: &str = "WinRust.RestoreTarget";
const RESTORE_FROM: &str = "WinRust.RestoreFrom";

pub unsafe fn supports_taskbar_restore(hwnd: HWND) -> bool {
    unsafe { !GetPropW(hwnd, wide(RESTORE_CAP).as_ptr()).is_null() }
}

/// These properties live on the requesting taskbar, not on the app. A newer
/// click clears them, so a delayed message cannot restore an obsolete window.
pub unsafe fn clear_taskbar_restore(bar: HWND) {
    unsafe {
        RemovePropW(bar, wide(RESTORE_TOKEN).as_ptr());
        RemovePropW(bar, wide(RESTORE_TARGET).as_ptr());
        RemovePropW(bar, wide(RESTORE_FROM).as_ptr());
    }
}

pub unsafe fn publish_taskbar_restore(bar: HWND, hwnd: HWND, from: HWND, token: usize) -> bool {
    unsafe {
        clear_taskbar_restore(bar);
        let ok = token != 0
            && SetPropW(bar, wide(RESTORE_TARGET).as_ptr(), hwnd) != 0
            && (from.is_null() || SetPropW(bar, wide(RESTORE_FROM).as_ptr(), from) != 0)
            && SetPropW(bar, wide(RESTORE_TOKEN).as_ptr(), token as _) != 0;
        if !ok { clear_taskbar_restore(bar); }
        ok
    }
}

unsafe fn current_taskbar_restore(bar: HWND, hwnd: HWND, token: usize) -> bool {
    unsafe {
        token != 0 && IsWindow(bar) != 0
            && GetPropW(bar, wide(RESTORE_TOKEN).as_ptr()) as usize == token
            && GetPropW(bar, wide(RESTORE_TARGET).as_ptr()) == hwnd
    }
}

unsafe fn restore_foreground_allowed(bar: HWND, hwnd: HWND) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        fg.is_null() || fg == hwnd || fg == bar || fg == GetPropW(bar, wide(RESTORE_FROM).as_ptr())
    }
}

unsafe fn restore_from_taskbar(hwnd: HWND, bar: HWND, token: usize) -> bool {
    unsafe {
        if !current_taskbar_restore(bar, hwnd, token) || !restore_foreground_allowed(bar, hwnd) { return false; }
        // Do not hold a Host borrow over ShowWindow/SetForegroundWindow: Win32
        // synchronously calls our own window procedure during the transition.
        let Some(composed)=with(hwnd, |h| {
            h.restore_in_progress = true;
            h.restore_rebuild = h.composed;
            if h.shadow_shown { ShowWindow(h.shadow, SW_HIDE); h.shadow_shown = false; }
            h.composed
        }) else { return false; };
        // DWM can show the native frame while a DirectComposition target is
        // being replaced. Cloak only our own app until the new frame is ready.
        let gate=composed.then(|| PresentationGate::new(hwnd,false));
        if IsIconic(hwnd) != 0 {
            let mut p: WINDOWPLACEMENT = std::mem::zeroed();
            p.length = std::mem::size_of::<WINDOWPLACEMENT>() as u32;
            let maxed = GetWindowPlacement(hwnd, &mut p) != 0 && p.flags & WPF_RESTORETOMAXIMIZED != 0;
            ShowWindow(hwnd, if maxed { SW_SHOWMAXIMIZED } else { SW_RESTORE });
        } else if IsWindowVisible(hwnd) == 0 {
            ShowWindow(hwnd, SW_SHOW);
        }
        KillTimer(hwnd, T_RESHOW);
        // The main visual is rebuilt once, after all synchronous window messages
        // have returned. In particular no shadow or stale frame is submitted in
        // WM_SIZE during this operation.
        event(hwnd, |h| {
            h.restore_in_progress = false;
            h.reshow();
            None
        });
        let ready = with(hwnd, |h| h.wait_presented()).unwrap_or(false)
            && IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0;
        // Release the cloak and reveal the shadow only after committing the
        // app's real frame. The taskbar keeps its snapshot until our ACK.
        drop(gate);
        if !ready || !current_taskbar_restore(bar, hwnd, token) { return false; }
        if restore_foreground_allowed(bar, hwnd) && GetForegroundWindow() != hwnd {
            SetForegroundWindow(hwnd);
        }
        let _ = windows_sys::Win32::Graphics::Dwm::DwmFlush();
        PostMessageW(bar, WM_TASKBAR_RESTORED, token, hwnd as isize);
        true
    }
}
const WM_MOUSELEAVE: u32 = 0x02A3;
const HT_CLIENT: LRESULT = 1;

pub(crate) struct Host {
    pub(crate) hwnd: HWND,
    shadow: HWND,
    pub(crate) core: Core,
    gfx: Gfx,
    surf: Surface,
    shadow_surf: Surface,
    composed: bool,
    dpi: u32,
    /// What the shadow was last painted for: its picture's size (device pixels), the window's, and the scale.
    shadow_key: (i32, i32, i32, i32, u32),
    shadow_shown: bool,
    // Freeze tile decoration only during a native edge resize; settle once on release.
    resize_tiled: Option<bool>,
    // Our vertical drag on a side tile starts before Win32 can unsnap it.
    vertical_resize: Option<VerticalResize>,
    /// While an initial show or a taskbar restore is awaiting its first
    /// committed frame, the separate shadow must remain hidden too.
    presentation_blocked: bool,
    popup_buttons: u8,
    popup_epoch: usize,
    // A minimized DComp host may retain a stale compositor target. Rebuild once
    // after the next restore, not on every focus change or repaint.
    restore_rebuild: bool,
    restore_in_progress: bool,
    pub(crate) restore_rebuilds: u32,
    pacing_on: bool,
    due: Option<u64>,
    tracking: (bool, bool),
    place: Option<PathBuf>,
    /// Frames drawn (the benchmark's and the self-test's counter).
    pub(crate) frames: u32,
    /// Where each frame's time went (the benchmark reads and clears it).
    pub(crate) spent: Vec<(f64, f64, f64)>,
    pub(crate) timing: bool,
    dark: Option<bool>,
    lost: bool,
    /// How the window stands now (`Cx::stand`), and, while it is not `Normal`, where the normal window was: that place is what
    /// the next run opens at, and what `Stand::Normal` goes back to.
    stand: Stand,
    normal: Option<WINDOWPLACEMENT>,
    /// The window was above the others (the app's own always-on-top) before it left `Normal`; it is again after it.
    topmost_before: bool,
    /// The monitor's size while the window is `Full`: Windows would clamp a window to the primary monitor's.
    full_size: (i32, i32),
    /// The cursor was taken away (`Cursor::Hidden`) and not given back yet.
    cursor_hidden: bool,
}

thread_local! {
    static HOSTS: RefCell<HashMap<isize, Host>> = RefCell::new(HashMap::new());
    /// The mode of the window being made, for the messages it gets before its host is registered.
    static MAKING: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

pub(crate) fn with<R>(hwnd: HWND, f: impl FnOnce(&mut Host) -> R) -> Option<R> {
    HOSTS.with(|m| {
        let mut m = m.try_borrow_mut().ok()?;
        m.get_mut(&(hwnd as isize)).map(f)
    })
}

use winrust_common::wide;

fn whwnd(h: HWND) -> windows::Win32::Foundation::HWND {
    windows::Win32::Foundation::HWND(h.cast())
}

/// The invisible resize border Windows keeps on three sides at this DPI, in pixels.
fn frame_px(dpi: u32) -> i32 {
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: a plain computation on a local rectangle.
    unsafe { AdjustWindowRectExForDpi(&mut r, WS_OVERLAPPEDWINDOW, 0, 0, dpi) };
    -r.left
}

/// Track only mouse buttons, never keyboard input. Ignore the initiating click
/// until it is released; a new outside press also works on nonactivating bars.
fn popup_mouse() -> u8 {
    [1i32, 2, 4, 5, 6].iter().enumerate().fold(0, |bits,(i,&vk)| {
        if unsafe { GetAsyncKeyState(vk) } < 0 { bits | (1 << i) } else { bits }
    })
}
fn popup_outside(hwnd: HWND) -> bool {
    unsafe {
        let mut p: POINT = std::mem::zeroed();
        let mut r: RECT = std::mem::zeroed();
        if GetCursorPos(&mut p)==0 || GetWindowRect(hwnd,&mut r)==0 { return false; }
        p.x < r.left || p.x >= r.right || p.y < r.top || p.y >= r.bottom
    }
}
fn dismiss_popup(hwnd: HWND) {
    if let Some(epoch) = with(hwnd, |h| h.popup_epoch) {
        unsafe { PostMessageW(hwnd, WM_POPUP_DISMISS, epoch, 0); }
    }
}
/// A popup that opens at `anchor`, kept wholly inside the work area.
fn anchored_rect(work: RECT, size: (i32,i32), anchor: (i32,i32)) -> (i32,i32,i32,i32) {
    let (_,_,w,h)=popup_rect(work,size);
    let x=anchor.0.min(work.right-w).max(work.left);
    let y=anchor.1.min(work.bottom-h).max(work.top);
    (x,y,w,h)
}
fn popup_rect(work: RECT, size: (i32,i32)) -> (i32,i32,i32,i32) {
    let aw=(work.right-work.left).max(1);
    let ah=(work.bottom-work.top).max(1);
    let w=size.0.max(1).min((aw-24).max(1));
    let h=size.1.max(1).min((ah-24).max(1));
    (work.left+(aw-w)/2,work.top+(ah-h)/2,w,h)
}

fn client_px(hwnd: HWND) -> (i32, i32) {
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: a query on our own window into a local.
    unsafe { GetClientRect(hwnd, &mut r) };
    (r.right - r.left, r.bottom - r.top)
}

/// Where the client area's top left corner is on the screen.
pub(crate) fn client_origin(hwnd: HWND) -> (i32, i32) {
    let mut p = POINT { x: 0, y: 0 };
    // SAFETY: a query on our own window into a local.
    unsafe { ClientToScreen(hwnd, &mut p) };
    (p.x, p.y)
}

/// A side tile may have a resized divider, not just an exact 50/50 split.
/// Use visible client pixels, not the invisible resize frame.
fn half_tile(client: RECT, work: RECT) -> bool {
    let near = |a: i32, b: i32| (a - b).abs() <= 1;
    let left = near(client.left, work.left);
    let right = near(client.right, work.right);
    near(client.top, work.top) && near(client.bottom, work.bottom)
        && ((left && !right && client.right > work.left && client.right < work.right)
            || (right && !left && client.left > work.left && client.left < work.right))
}

/// Single-axis resize from the actual outer rectangle, in physical screen
/// pixels. The visible opposite edge is preserved by keeping its outer edge
/// fixed; the normal custom non-client insets stay unchanged.
#[derive(Clone, Copy)]
struct VerticalResize {
    start: RECT,
    cursor_y: i32,
    top: bool,
    min_height: i32,
    limit: i32,
}

impl VerticalResize {
    fn rect(self, y: i32) -> RECT {
        let mut r = self.start;
        let dy = y.saturating_sub(self.cursor_y);
        if self.top {
            r.top = r.top.saturating_add(dy)
                .max(self.limit).min(r.bottom - self.min_height);
        } else {
            r.bottom = r.bottom.saturating_add(dy)
                .min(self.limit).max(r.top + self.min_height);
        }
        r
    }
}

/// Do not take over normal floating windows or the horizontal snap divider.
/// Also handle the next drag of a vertically shortened side tile, where only
/// the opposite vertical edge is still flush with the work area.
fn side_anchored_vertical(client: RECT, work: RECT, top: bool) -> bool {
    let near = |a: i32, b: i32| (a - b).abs() <= 1;
    let left = near(client.left, work.left) && client.right > work.left && client.right < work.right;
    let right = near(client.right, work.right) && client.left > work.left && client.left < work.right;
    (left || right) && if top {
        near(client.bottom, work.bottom) && client.top >= work.top - 1
    } else {
        near(client.top, work.top) && client.bottom <= work.bottom + 1
    }
}

fn monitor_work(hwnd: HWND) -> Option<RECT> {
    let mut mi: MONITORINFO = unsafe { std::mem::zeroed() };
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    (unsafe { GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi) } != 0).then_some(mi.rcWork)
}

fn tiled(hwnd: HWND) -> bool {
    let Some(work) = monitor_work(hwnd) else { return false };
    let (x, y) = client_origin(hwnd);
    let (w, h) = client_px(hwnd);
    half_tile(RECT { left: x, top: y, right: x + w, bottom: y + h }, work)
}

/// Build the drag before invoking DefWindowProc's snap/restore sizing loop.
/// The work-area limit uses the measured client-to-outer inset, rather than a
/// hard-coded frame size, including the invisible bottom resize border.
pub(crate) fn start_vertical_resize(hwnd: HWND, top: bool, cursor_y: i32) -> bool {
    let Some(work) = monitor_work(hwnd) else { return false };
    let (x, y) = client_origin(hwnd);
    let (w, height) = client_px(hwnd);
    let client = RECT { left: x, top: y, right: x + w, bottom: y + height };
    if !side_anchored_vertical(client, work, top) { return false; }
    let mut outer: RECT = unsafe { std::mem::zeroed() };
    if unsafe { GetWindowRect(hwnd, &mut outer) } == 0 { return false; }
    let started = with(hwnd, |h| {
        if h.stand != Stand::Normal || h.core.app.fixed_size().is_some()
            || h.core.app.popup() || h.vertical_resize.is_some() || is_zoomed(hwnd)
            || unsafe { IsIconic(hwnd) != 0 } || w <= 0 || height <= 0 {
            return false;
        }
        let (_, min_client) = responsive_min_px(h.core.app.min_size(), h.dpi.max(1) as f32 / 96.0, Some(work));
        let outer_height = outer.bottom - outer.top;
        let inset = (outer_height - height).max(0);
        // Never jump to a larger minimum than the already visible tile.
        let min_height = (min_client + inset).min(outer_height).max(1);
        let limit = if top {
            (work.top + outer.top - client.top).min(outer.top)
        } else {
            (work.bottom + outer.bottom - client.bottom).max(outer.bottom)
        };
        h.resize_tiled = None;
        h.vertical_resize = Some(VerticalResize { start: outer, cursor_y, top, min_height, limit });
        true
    }) == Some(true);
    if started { unsafe { KillTimer(hwnd, T_RESHOW); } }
    started
}

fn position_vertical_resize(hwnd: HWND, r: RECT) -> bool {
    let mut current: RECT = unsafe { std::mem::zeroed() };
    if unsafe { GetWindowRect(hwnd, &mut current) } == 0 { return false; }
    if (r.left, r.top, r.right, r.bottom) == (current.left, current.top, current.right, current.bottom) {
        return true;
    }
    // No Host borrow across SetWindowPos; WM_SIZE paints the new viewport.
    unsafe { SetWindowPos(hwnd, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top,
        SWP_NOZORDER | SWP_NOACTIVATE) != 0 }
}

pub(crate) fn move_vertical_resize(hwnd: HWND, y: i32) -> bool {
    let Some(drag) = with(hwnd, |h| h.vertical_resize).flatten() else { return false };
    position_vertical_resize(hwnd, drag.rect(y))
}

pub(crate) fn finish_vertical_resize(hwnd: HWND, cancel: bool) -> bool {
    let Some(drag) = with(hwnd, |h| h.vertical_resize.take()).flatten() else { return false };
    if cancel { let _ = position_vertical_resize(hwnd, drag.start); }
    // Clear first; ReleaseCapture synchronously sends WM_CAPTURECHANGED.
    unsafe { if GetCapture() == hwnd { ReleaseCapture(); } }
    true
}

/// Minimum physical client size must never forbid the smaller of a monitor's two half-screen tiles.
/// Fixed-size tools keep their declared size; only resizable app windows use this limit.
fn responsive_min_px(min: (f32, f32), dpi_scale: f32, work: Option<RECT>) -> (i32, i32) {
    let mut w = (min.0 * dpi_scale).round().max(1.0) as i32;
    let mut h = (min.1 * dpi_scale).round().max(1.0) as i32;
    if let Some(r) = work {
        w = w.min(((r.right - r.left) / 2).max(1));
        h = h.min((r.bottom - r.top).max(1));
    }
    (w, h)
}

/// Keep the user's DPI whenever the responsive layout fits. For unusually small tiles,
/// fit the app's minimum logical viewport as a fallback rather than clipping controls.
/// Discrete steps avoid recreating Direct2D caches for every pixel while resizing.
fn responsive_scale(dpi_scale: f32, client: (i32, i32), min: (f32, f32)) -> f32 {
    let fit = dpi_scale.min(client.0 as f32 / min.0.max(1.0)).min(client.1 as f32 / min.1.max(1.0));
    if fit >= dpi_scale { return dpi_scale; }
    let step = (fit * 16.0).floor() / 16.0;
    if step > 0.0 { step } else { fit.max(f32::MIN_POSITIVE) }
}

fn try_set_dwm(hwnd: HWND, attr: i32, v: u32) -> bool {
    // SAFETY: a 4-byte attribute value on our own window.
    unsafe { DwmSetWindowAttribute(hwnd, attr as u32, (&raw const v).cast(), 4) >= 0 }
}
fn set_dwm(hwnd: HWND, attr: i32, v: u32) {
    let _=try_set_dwm(hwnd,attr,v);
}

/// Own-process only. Cloaking keeps DWM composition running, while neither
/// the native frame nor a half-rendered client is visible to the user.
/// Always uncloak, including an unsuccessful frame or interrupted restore.
struct PresentationGate { hwnd:HWND,cloaked:bool,suppressed:bool }
impl PresentationGate {
    fn new(hwnd:HWND,startup:bool)->Self{
        with(hwnd,|h|{
            h.presentation_blocked=true;
            if h.shadow_shown{
                unsafe{ShowWindow(h.shadow,SW_HIDE);}
                h.shadow_shown=false;
            }
        });
        // Suppress Windows' native opening fade only for the first show.
        // Restore's native policy belongs to the taskbar motion guard.
        let suppressed=startup&&try_set_dwm(hwnd,DWMWA_TRANSITIONS_FORCEDISABLED,1);
        let cloaked=try_set_dwm(hwnd,DWMWA_CLOAK,1);
        Self{hwnd,cloaked,suppressed}
    }
}
impl Drop for PresentationGate {
    fn drop(&mut self){
        if self.cloaked{set_dwm(self.hwnd,DWMWA_CLOAK,0);}
        with(self.hwnd,|h|{
            h.presentation_blocked=false;
            h.sync_shadow();
            gfx::commit();
        });
        unsafe{let _=windows_sys::Win32::Graphics::Dwm::DwmFlush();}
        if self.suppressed{set_dwm(self.hwnd,DWMWA_TRANSITIONS_FORCEDISABLED,0);}
    }
}

/// First show is a real compositor transaction, not an asynchronous fade
/// over an uninitialized no-redirection window.
pub(crate) unsafe fn show_initial(hwnd:HWND,cmd:i32)->bool{
    if !with(hwnd,|h|h.composed).unwrap_or(false){
        unsafe{ShowWindow(hwnd,cmd);}
        return true
    }
    let previous=unsafe{GetForegroundWindow()};
    let gate=PresentationGate::new(hwnd,true);
    unsafe{ShowWindow(hwnd,cmd);}
    let ready=with(hwnd,|h|{
        // WM_SIZE may have changed the client (e.g. start maximized).
        h.frame();
        h.wait_presented()
    }).unwrap_or(false);
    drop(gate);
    if cmd==SW_SHOW||cmd==SW_SHOWMAXIMIZED{
        let fg=unsafe{GetForegroundWindow()};
        if fg.is_null()||fg==previous||fg==hwnd{
            unsafe{SetForegroundWindow(hwnd);}
        }
    }
    ready
}

fn is_zoomed(hwnd: HWND) -> bool {
    // SAFETY: a plain query.
    unsafe { IsZoomed(hwnd) != 0 }
}

impl Host {
    fn tile_decoration(&self) -> bool {
        !is_zoomed(self.hwnd) && self.stand == Stand::Normal
            && self.resize_tiled.unwrap_or_else(|| tiled(self.hwnd))
    }

    /// What a frame draws: the window's content, then (composed) the shadow window if its look changed.
    pub(crate) fn frame(&mut self) {
        if self.restore_in_progress { return; }
        // SAFETY: plain queries on our own window.
        if unsafe { IsIconic(self.hwnd) } != 0 {
            // minimized: no frames, whatever is still moving; restoring draws one
            if self.pacing_on {
                self.pacing_on = false;
                pacing::set(self.hwnd as isize, false);
            }
            return;
        }
        let (w, h) = client_px(self.hwnd);
        if w <= 0 || h <= 0 {
            return;
        }
        // Rebuild before the first restored frame, including non-taskbar
        // restores (Alt+Tab, the system menu, and older taskbar binaries).
        if self.composed && self.restore_rebuild && unsafe { IsWindowVisible(self.hwnd) != 0 } {
            self.restore_rebuild = false;
            self.restore_rebuilds += 1;
            unsafe { if !self.shadow.is_null() { ShowWindow(self.shadow, SW_HIDE); } }
            self.shadow_shown = false;
            self.surf = Surface::composed();
            gfx::forget_window(whwnd(self.hwnd));
            // Do not commit an empty visual tree. The first commit below
            // contains the newly painted surface in the same transaction.
            self.lost = false;
        }
        let native_scale = self.dpi.max(1) as f32 / 96.0;
        let s = if self.core.app.fixed_size().is_some() {
            native_scale
        } else {
            responsive_scale(native_scale, (w, h), self.core.app.min_size())
        };
        self.core.mo.caption_scale = native_scale / s;
        if self.core.scale != s {
            let ratio = self.core.scale / s;
            self.core.pointer = self.core.pointer.map(|(x, y)| (x * ratio, y * ratio));
            self.core.scale = s;
            self.gfx.set_scale(s);
            self.shadow_key = (0, 0, 0, 0, 0);
        }
        self.core.size = (w as f32 / s, h as f32 / s);
        // full screen is drawn as a maximized window is: square, no ring, no shadow
        self.core.maximized = is_zoomed(self.hwnd) || self.stand == Stand::Full;
        self.core.tiled = self.tile_decoration();
        let now = anim::now_ms();
        let t0 = std::time::Instant::now();
        gfx::bench_start();
        let core = &mut self.core;
        let r = self.gfx.paint_window(&mut self.surf, w, h, |c| core.draw(c, now));
        let end = gfx::bench_end();
        let drawn = t0.elapsed();
        self.frames += 1;
        if r.is_err() {
            self.lost = true;
        }
        let t1 = std::time::Instant::now();
        if self.composed {
            // Never bind an unpainted replacement surface after a GPU error.
            if r.is_ok() && !self.surf.show(whwnd(self.hwnd)) {
                self.lost = true;
            }
            if !self.surf.is_current() {
                self.lost = true;
            }
            // Main content and shadow are submitted in ONE compositor transaction.
            // In particular do not expose a new size with the previous shadow ring.
            self.sync_shadow();
            gfx::commit();
        } else {
            let round = !self.core.maximized && !self.core.tiled;
            let rgn = Rgn { x: 0, y: 0, w, h, r: (RADIUS * s).round() as i32 };
            gfx::shape(whwnd(self.hwnd), round.then_some(std::slice::from_ref(&rgn)));
            // SAFETY: the window's own device context, released at once; the DIB holds the frame just painted.
            unsafe {
                let dc = GetDC(self.hwnd);
                self.surf.blit(windows::Win32::Graphics::Gdi::HDC(dc.cast()), 0, 0);
                ReleaseDC(self.hwnd, dc);
            }
        }
        if self.timing {
            self.spent.push((drawn.saturating_sub(end).as_secs_f64() * 1000.0, end.as_secs_f64() * 1000.0, t1.elapsed().as_secs_f64() * 1000.0));
        }
        self.apply_theme();
        self.arm();
    }

    /// Redraw after the window manager has finished restoring or showing the window.
    fn reshow(&mut self) {
        if unsafe { IsIconic(self.hwnd) != 0 || IsWindowVisible(self.hwnd) == 0 } { return; }
        if self.restore_in_progress { return; }
        self.frame();
        if self.composed {
            if !self.surf.rebind(whwnd(self.hwnd)) {
                self.lost = true;
                self.core.ask_redraw();
            }
            gfx::commit();
            // Flush the application's own commit, not just the taskbar's device.
            unsafe { windows_sys::Win32::Graphics::Dwm::DwmFlush(); }
        }
    }

    /// The backing store matches the current client and its device is alive.
    /// This does not by itself prove that the desktop compositor displayed the pixels.
    pub(crate) fn presentation_ready(&self) -> bool {
        !self.lost && self.surf.is_current() && self.surf.size() == client_px(self.hwnd)
    }

    /// Confirm a frame, retry once after an ordinary device/commit error.
    /// No busy wait for the window to become visible.
    fn wait_presented(&mut self)->bool{
        if self.presentation_ready()&&(!self.composed||gfx::commit_and_wait()){return true}
        self.lost=false;
        self.frame();
        self.presentation_ready()&&(!self.composed||gfx::commit_and_wait())
    }

    /// The shadow window follows the visible window: its place, its z-order right under it, and its picture when the size changed.
    fn sync_shadow(&mut self) {
        if !self.composed || self.shadow.is_null() {
            return;
        }
        // SAFETY: plain queries on our own windows.
        let show = !self.presentation_blocked && !self.restore_in_progress && !self.restore_rebuild && self.presentation_ready()
            && unsafe { IsWindowVisible(self.hwnd) != 0 && IsIconic(self.hwnd) == 0 && IsZoomed(self.hwnd) == 0 }
            && self.stand != Stand::Full && !self.tile_decoration();
        if !show {
            if self.shadow_shown {
                // SAFETY: hiding our own window.
                unsafe { ShowWindow(self.shadow, SW_HIDE) };
                self.shadow_shown = false;
            }
            if (self.core.maximized || self.stand == Stand::Full) && self.shadow_key.0 != 0 {
                // a maximized window has no shadow: its picture (a few MB of video memory) is not kept
                self.shadow_surf = Surface::composed();
                self.shadow_key = (0, 0, 0, 0, 0);
            }
            return;
        }
        let s = self.core.scale;
        let (w, h) = client_px(self.hwnd);
        let (x, y) = client_origin(self.hwnd);
        let pad = (SHADOW_PAD * s).round() as i32;
        let (nw, nh) = (w + 2 * pad, h + 2 * pad + (SHADOW_DY * s).ceil() as i32);
        // the picture is a little larger than needed, so a window being resized does not make a new surface at every step
        let up = |v: i32| (v + 127) / 128 * 128;
        let key = (up(nw), up(nh), w, h, s.to_bits());
        if key != self.shadow_key || !self.shadow_surf.is_current() {
            let (dw, dh) = (w as f32 / s, h as f32 / s);
            if self.gfx.paint(&mut self.shadow_surf, key.0, key.1, |c| paint_shadow(c, dw, dh)).is_err() {
                unsafe { ShowWindow(self.shadow, SW_HIDE); }
                self.shadow_shown = false;
                return;
            }
            self.shadow_key = key;
        }
        if !self.shadow_surf.present(whwnd(self.shadow), x - pad, y - pad, 255) {
            unsafe { ShowWindow(self.shadow, SW_HIDE); }
            self.shadow_shown = false;
            return;
        }
        // Avoid a redundant z-order mutation on every redraw; position it only
        // if it is not already immediately below the main window.
        unsafe {
            if IsWindowVisible(self.shadow) == 0 || GetWindow(self.hwnd, GW_HWNDNEXT) != self.shadow {
                let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW;
                if SetWindowPos(self.shadow, self.hwnd, 0, 0, 0, 0, flags) == 0 {
                    ShowWindow(self.shadow, SW_HIDE);
                    self.shadow_shown = false;
                    return;
                }
            }
            self.shadow_shown = IsWindowVisible(self.shadow) != 0;
        }
    }

    /// Windows' dark mode for what it draws (the system menu); follows the mode of the app.
    fn apply_theme(&mut self) {
        let dark = !style::light();
        if self.dark != Some(dark) {
            self.dark = Some(dark);
            set_dwm(self.hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(dark));
        }
    }

    /// Frames while something moves, a timer for what is due while nothing does.
    fn arm(&mut self) {
        let now = anim::now_ms();
        let on = self.core.wants_frames(now);
        if on != self.pacing_on {
            self.pacing_on = on;
            pacing::set(self.hwnd as isize, on);
        }
        let due = self.core.deadline(now);
        if due != self.due {
            self.due = due;
            // SAFETY: a timer of our own window.
            unsafe {
                match due {
                    Some(t) => SetTimer(self.hwnd, T_DUE, (t - now).max(1) as u32, None),
                    None => KillTimer(self.hwnd, T_DUE).try_into().unwrap_or_default(),
                };
            }
        }
    }

    /// What the app asked of the window during a call, then the frame it needs.
    pub(crate) fn settle(&mut self) -> Vec<Deferred> {
        let mut later = Vec::new();
        for r in self.core.take_host() {
            match r {
                HostReq::Title(t) => {
                    // SAFETY: our own window; WM_SETTEXT is answered by DefWindowProc, which needs no host.
                    unsafe { SetWindowTextW(self.hwnd, wide(&t).as_ptr()) };
                }
                HostReq::Clipboard(t) => set_clipboard_text(self.hwnd as isize, &t),
                HostReq::Wake(ms) => {
                    // SAFETY: a timer of our own window.
                    unsafe { SetTimer(self.hwnd, T_WAKE, ms.max(1), None) };
                }
                HostReq::Close => later.push(Deferred::Close),
                HostReq::Stand(s) => later.push(Deferred::Stand(s)),
            }
        }
        if let Some((w, h)) = self.fixed_px()
            && client_px(self.hwnd) != (w, h)
        {
            later.push(Deferred::Size(w, h));
        }
        if self.core.take_redraw() || self.lost || self.core.wants_frames(anim::now_ms()) {
            self.lost = false;
            self.frame();
        } else {
            self.arm();
        }
        self.show_working_cursor();
        later
    }

    /// Windows asks for the cursor only when the mouse moves; the little wheel that says "starting" must come, and go, at once.
    /// The same for the cursor that is taken away (`Cursor::Hidden`): it goes when the app asks without the pointer moving.
    fn show_working_cursor(&mut self) {
        if self.core.pointer.is_none() {
            return;
        }
        // SAFETY: stock cursors and the current one, on the window's own thread.
        unsafe {
            let wheel = LoadCursorW(null_mut(), IDC_APPSTARTING);
            let want = self.core.cursor();
            let hide = want == Cursor::Hidden;
            if (want == Cursor::Working) != (GetCursor() == wheel) || hide != self.cursor_hidden {
                self.cursor_hidden = hide;
                SetCursor(cursor_handle(want));
            }
        }
    }

    /// The client area of a window that has one size only (`App::fixed_size`), device pixels; None while it is minimized.
    fn fixed_px(&self) -> Option<(i32, i32)> {
        let (w, h) = self.core.app.fixed_size()?;
        let s = self.core.scale;
        // SAFETY: a plain query on our own window.
        (unsafe { IsIconic(self.hwnd) } == 0).then(|| ((w * s).round() as i32, (h * s).round() as i32))
    }

    fn set_dpi(&mut self, dpi: u32) {
        self.dpi = dpi;
        let s = dpi as f32 / 96.0;
        self.gfx.set_scale(s);
        self.core.scale = s;
        self.shadow_key = (0, 0, 0, 0, 0);
    }

    fn save_place(&self) {
        let Some(p) = self.place.as_ref() else { return };
        // while the window is full screen or floating, the place worth keeping is the normal window's
        let wp = placement_to_save(self.normal, current_placement(self.hwnd));
        // `rcNormalPosition` is in workspace coordinates (the screen less the taskbar and the bars), and the file is read back as
        // screen coordinates for CreateWindowExW: with a bar at the left or top the window would move by its width at every start
        // (the offset is that of the primary monitor, whose work area they are counted from)
        // SAFETY: a query on the primary monitor into a local.
        let (dx, dy) = unsafe {
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY), &mut mi) != 0 { (mi.rcWork.left - mi.rcMonitor.left, mi.rcWork.top - mi.rcMonitor.top) } else { (0, 0) }
        };
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(p, place_line(&wp, dx, dy));
    }

    /// What `Cx::stand(want)` does to the window, worked out with the host borrowed and done once it is not (the system sends the
    /// window messages for every move): None when the window already stands so.
    fn plan_stand(&mut self, want: Stand) -> Option<StandMove> {
        if want == self.stand {
            return None;
        }
        if want == Stand::Normal {
            let wp = self.normal.take()?;
            self.stand = Stand::Normal;
            return Some(StandMove::Back { wp, topmost: self.topmost_before });
        }
        // SAFETY: queries on our own window and the monitor it is on, into locals.
        let (monitor, work) = unsafe {
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST), &mut mi) == 0 {
                return None;
            }
            ((mi.rcMonitor.left, mi.rcMonitor.top, mi.rcMonitor.right, mi.rcMonitor.bottom), (mi.rcWork.left, mi.rcWork.top, mi.rcWork.right, mi.rcWork.bottom))
        };
        let fr = if self.composed { frame_px(self.dpi) } else { 0 };
        let rect = stand_rect(want, monitor, work, self.dpi as f32 / 96.0, fr)?;
        if self.stand == Stand::Normal {
            let mut wp = current_placement(self.hwnd);
            // what a restore must do: a window that was maximized comes back maximized, one that was minimized comes back shown
            wp.showCmd = if wp.showCmd == SW_SHOWMAXIMIZED as u32 || wp.flags & WPF_RESTORETOMAXIMIZED != 0 { SW_SHOWMAXIMIZED as u32 } else { SW_SHOWNORMAL as u32 };
            wp.flags = 0;
            self.normal = Some(wp);
            // SAFETY: a query on our own window.
            self.topmost_before = unsafe { GetWindowLongW(self.hwnd, GWL_EXSTYLE) } as u32 & WS_EX_TOPMOST != 0;
        }
        self.stand = want;
        self.full_size = (monitor.2 - monitor.0, monitor.3 - monitor.1);
        Some(StandMove::To { rect, topmost: self.topmost_before || matches!(want, Stand::Float { .. }) })
    }
}

/// A rectangle of the screen in device pixels: left, top, right, bottom.
type Px = (i32, i32, i32, i32);

/// How far the floating window stands from the corner of the work area, DIPs (the mini player's 24).
pub const FLOAT_MARGIN: f32 = 24.0;

/// Where the window goes for a stand other than `Normal`, as the window's own rectangle (with the system's invisible borders: `fr`
/// pixels on three sides, 0 without them): `Full` is the whole of `monitor`, no frame; `Float` has its client area `FLOAT_MARGIN` from
/// the bottom right corner of `work`, and stays on the screen if the work area is smaller than it.
#[must_use]
pub fn stand_rect(stand: Stand, monitor: Px, work: Px, scale: f32, fr: i32) -> Option<Px> {
    match stand {
        Stand::Normal => None,
        Stand::Full => Some(monitor),
        Stand::Float { w, h } => {
            let (cw, ch) = ((w * scale).round() as i32, (h * scale).round() as i32);
            let m = (FLOAT_MARGIN * scale).round() as i32;
            let (ww, wh) = (cw + 2 * fr, ch + fr);
            let (right, bottom) = (work.2 - m + fr, work.3 - m + fr);
            let (left, top) = ((right - ww).max(work.0), (bottom - wh).max(work.1));
            Some((left, top, left + ww, top + wh))
        }
    }
}

/// What the host does to the window for a new stand.
enum StandMove {
    To { rect: Px, topmost: bool },
    Back { wp: WINDOWPLACEMENT, topmost: bool },
}

fn current_placement(hwnd: HWND) -> WINDOWPLACEMENT {
    // SAFETY: a query on our own window into a local.
    unsafe {
        let mut wp: WINDOWPLACEMENT = std::mem::zeroed();
        wp.length = size_of::<WINDOWPLACEMENT>() as u32;
        GetWindowPlacement(hwnd, &mut wp);
        wp
    }
}

/// The placement the place file keeps: the remembered normal one while another stand is on, the window's own otherwise.
fn placement_to_save(normal: Option<WINDOWPLACEMENT>, now: WINDOWPLACEMENT) -> WINDOWPLACEMENT {
    normal.unwrap_or(now)
}

/// The place file's text, `left top right bottom maximized`. `rcNormalPosition` is counted from the work area: `(dx, dy)` is where the
/// work area starts on the screen.
fn place_line(wp: &WINDOWPLACEMENT, dx: i32, dy: i32) -> String {
    let r = wp.rcNormalPosition;
    let max = i32::from(wp.showCmd == SW_SHOWMAXIMIZED as u32);
    format!("{} {} {} {} {max}", r.left + dx, r.top + dy, r.right + dx, r.bottom + dy)
}

/// Carries out a `Stand` the host has planned, with no borrow of the host held.
fn apply_stand(hwnd: HWND, want: Stand) {
    let Some(mv) = with(hwnd, |h| h.plan_stand(want)).flatten() else { return };
    let above = |top: bool| if top { HWND_TOPMOST } else { HWND_NOTOPMOST };
    // SAFETY: calls on our own window, made with no borrow of the host held (they send it WM_NCCALCSIZE, WM_SIZE and the like).
    unsafe {
        match mv {
            StandMove::To { rect, topmost } => {
                if IsZoomed(hwnd) != 0 {
                    ShowWindow(hwnd, SW_RESTORE);
                }
                SetWindowPos(hwnd, above(topmost), rect.0, rect.1, rect.2 - rect.0, rect.3 - rect.1, SWP_FRAMECHANGED | SWP_NOACTIVATE);
            }
            StandMove::Back { wp, topmost } => {
                // the frame first (full screen has none), then the place: a window that was maximized is maximized again
                SetWindowPos(hwnd, above(topmost), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED);
                SetWindowPlacement(hwnd, &wp);
            }
        }
    }
}

/// What a `WM_COPYDATA` message carries: the sender's tag and its bytes; None for no bytes, or more than [`COPYDATA_MAX`].
///
/// # Safety
/// `cds` is null or points to a `COPYDATASTRUCT` whose `lpData` is readable for `cbData` bytes for as long as the result is used.
unsafe fn copydata_payload<'a>(cds: *const COPYDATASTRUCT) -> Option<(usize, &'a [u8])> {
    // SAFETY: as the caller promises.
    let c = unsafe { cds.as_ref() }?;
    let n = c.cbData as usize;
    if c.lpData.is_null() || n == 0 || n > COPYDATA_MAX {
        return None;
    }
    // SAFETY: as the caller promises.
    Some((c.dwData, unsafe { std::slice::from_raw_parts(c.lpData.cast::<u8>(), n) }))
}

/// What must be done once the host is not borrowed: calls that send messages to the window itself.
pub(crate) enum Deferred {
    Close,
    Act(Act),
    Stand(Stand),
    /// The client area of a window of one size only, device pixels.
    Size(i32, i32),
}

/// Gives the window the client area `w` x `h`: the top left corner stays, unless the window would reach past the right or the lower edge of
/// the work area.
fn apply_size(hwnd: HWND, w: i32, h: i32) {
    let Some(fr) = with(hwnd, |x| if x.composed { frame_px(x.dpi) } else { 0 }) else { return };
    // SAFETY: calls on our own window and the monitor it is on, made with no borrow of the host held (the last one sends WM_SIZE).
    unsafe {
        let (mut r, mut mi): (RECT, MONITORINFO) = std::mem::zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        GetWindowRect(hwnd, &mut r);
        let grows = w + 2 * fr > r.right - r.left || h + fr > r.bottom - r.top;
        if grows && GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi) != 0 {
            let inside = |at: i32, end: i32, low: i32, high: i32| if end > high { (at + high - end).max(low.min(at)) } else { at };
            r.left = inside(r.left, r.left + w + fr, mi.rcWork.left - fr, mi.rcWork.right);
            r.top = inside(r.top, r.top + h, mi.rcWork.top, mi.rcWork.bottom);
        }
        SetWindowPos(hwnd, null_mut(), r.left, r.top, w + 2 * fr, h + fr, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

fn run_deferred(hwnd: HWND, later: Vec<Deferred>) {
    for d in later {
        // SAFETY: calls on our own window, made with no borrow of the host held (they send it messages).
        unsafe {
            match d {
                Deferred::Stand(s) => apply_stand(hwnd, s),
                Deferred::Size(w, h) => apply_size(hwnd, w, h),
                Deferred::Close | Deferred::Act(Act::Close) => {
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                }
                Deferred::Act(Act::Minimize) => {
                    ShowWindow(hwnd, SW_MINIMIZE);
                }
                Deferred::Act(Act::ToggleMaximize) => {
                    ShowWindow(hwnd, if IsZoomed(hwnd) != 0 { SW_RESTORE } else { SW_MAXIMIZE });
                }
            }
        }
    }
}

/// Runs `f` on the host of `hwnd` and does what it asked of the window; `f` says if the frame must be drawn anyway.
pub(crate) fn event(hwnd: HWND, f: impl FnOnce(&mut Host) -> Option<Act>) {
    let later = with(hwnd, |h| {
        let act = f(h);
        let mut later = h.settle();
        later.extend(act.map(Deferred::Act));
        later
    });
    if let Some(later) = later {
        run_deferred(hwnd, later);
    }
}

/// When the message being handled was posted, on `now`'s clock: the window may handle it late (a folder being read, a frame being
/// made), and a double click is judged by when the buttons went down, not by when the window got to them.
fn posted_at(now: u64) -> u64 {
    // SAFETY: plain queries of the message being handled and the tick count (both in milliseconds since the system started, wrapping).
    let age = unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount().wrapping_sub(GetMessageTime() as u32) };
    // a stamp from the far past (a clock that jumped) is no stamp
    now.saturating_sub(u64::from(if age > 60_000 { 0 } else { age }))
}

/// The system's time and rectangle for a double click: what the user set in Mouse settings.
fn double_click_limits(dpi: u32) -> crate::dblclick::DoubleClick {
    // SAFETY: plain queries.
    let (ms, w, h) = unsafe { (GetDoubleClickTime(), GetSystemMetricsForDpi(SM_CXDOUBLECLK, dpi), GetSystemMetricsForDpi(SM_CYDOUBLECLK, dpi)) };
    let s = dpi as f32 / 96.0;
    // the rectangle is centred on the first press: half of it either way; never smaller than the default, which the old window used
    crate::dblclick::DoubleClick { ms: u64::from(ms), dx: (w as f32 / 2.0 / s).max(4.0), dy: (h as f32 / 2.0 / s).max(4.0) }
}

fn xy(lp: LPARAM) -> (i32, i32) {
    ((lp & 0xffff) as i16 as i32, ((lp >> 16) & 0xffff) as i16 as i32)
}

fn mods() -> (Mods, bool) {
    // SAFETY: plain queries of the keyboard state.
    unsafe { (Mods { ctrl: GetKeyState(i32::from(VK_CONTROL)) < 0, shift: GetKeyState(i32::from(VK_SHIFT)) < 0 }, GetKeyState(i32::from(VK_MENU)) < 0) }
}

/// The stock cursor for `c`; null for `Hidden`, which is no cursor.
fn cursor_id(c: Cursor) -> *const u16 {
    match c {
        Cursor::Hidden => null(),
        Cursor::Arrow => IDC_ARROW,
        Cursor::Hand => IDC_HAND,
        Cursor::IBeam => IDC_IBEAM,
        Cursor::SizeWE => IDC_SIZEWE,
        Cursor::SizeNS => IDC_SIZENS,
        Cursor::Move => IDC_SIZEALL,
        Cursor::Working => IDC_APPSTARTING,
    }
}

/// What `SetCursor` is given for `c`: null takes the cursor away while the pointer is over the window.
fn cursor_handle(c: Cursor) -> HCURSOR {
    // SAFETY: a stock cursor.
    if c == Cursor::Hidden { null_mut() } else { unsafe { LoadCursorW(null_mut(), cursor_id(c)) } }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let now = anim::now_ms();
    if msg == style::msg() {
        style::reload();
        event(hwnd, |h| {
            h.core.ask_redraw();
            None
        });
        return 0;
    }
    if msg == WM_TASKBAR_RESTORE {
        return isize::from(unsafe { restore_from_taskbar(hwnd, lp as HWND, wp) });
    }
    if msg == WM_POPUP_REVEAL {
        let allowed = with(hwnd, |h| {
            if !h.core.app.popup() || !h.core.app.keep_popup_on_close() { return false; }
            h.popup_epoch = h.popup_epoch.wrapping_add(1);
            h.popup_buttons = popup_mouse();
            true
        }) == Some(true);
        if allowed {
            unsafe {
                if IsWindowVisible(hwnd) == 0 { let _ = show_initial(hwnd, SW_SHOW); }
                SetForegroundWindow(hwnd);
                SetTimer(hwnd, T_POPUP, 30, None);
            }
        }
        return 0;
    }
    if msg == WM_POPUP_DISMISS {
        if with(hwnd, |h| h.core.app.popup() && h.popup_epoch == wp) == Some(true)
            && unsafe { IsWindowVisible(hwnd) != 0 } {
            unsafe { SendMessageW(hwnd, WM_CLOSE, 0, 0); }
        }
        return 0;
    }
    if msg == WM_PRESENT_REFRESH {
        // This message never activates, shows or moves a window.
        if unsafe { GetForegroundWindow() == hwnd } {
            event(hwnd, |h| {
                if h.resize_tiled.is_none() && h.vertical_resize.is_none() { h.reshow(); }
                None
            });
        }
        return 0;
    }
    if msg == gfx::WM_HARDWARE {
        // the hardware device is ready: the first frames were WARP's; the window is drawn anew on the real GPU
        if gfx::use_hardware() {
            event(hwnd, |h| {
                h.lost = true;
                h.core.ask_redraw();
                None
            });
            // WARP's pages (its code and shader cache, ~25 MB) will not be touched again: the working set lets go of them
            gfx::trim();
            // SAFETY: trims our own process; what is used again is paged back in at once.
            unsafe { windows_sys::Win32::System::ProcessStatus::K32EmptyWorkingSet(windows_sys::Win32::System::Threading::GetCurrentProcess()) };
        }
        return 0;
    }
    match msg {
        WM_NCCALCSIZE => {
            // A transient WS_POPUP has no system caption or resize frame.
            if unsafe { GetWindowLongW(hwnd,GWL_STYLE) } as u32 & WS_POPUP != 0 { return 0; }
            // wParam TRUE: lParam points to the NCCALCSIZE_PARAMS of this call, whose first rectangle is the window going in and
            // the client coming out; FALSE: lParam is that one rectangle
            // SAFETY: as the message says.
            unsafe {
                let rect = if wp != 0 { &raw mut (*(lp as *mut NCCALCSIZE_PARAMS)).rgrc[0] } else { lp as *mut RECT };
                let before = *rect;
                let r = DefWindowProcW(hwnd, msg, wp, lp);
                if r != 0 {
                    return r;
                }
                let dpi = GetDpiForWindow(hwnd);
                let composed = with(hwnd, |h| h.composed).unwrap_or_else(|| MAKING.get());
                let rect = &mut *rect;
                rect.top = before.top;
                if with(hwnd, |h| h.stand == Stand::Full) == Some(true) {
                    *rect = before; // full screen: no frame at all, the client is the window
                } else if IsZoomed(hwnd) != 0 {
                    // the window overhangs the monitor by its frame: the client starts at the monitor's edge
                    rect.top += GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                } else if !composed {
                    *rect = before; // without the invisible borders the whole window is the client; we draw the resize strips
                }
                return 0;
            }
        }
        WM_NCHITTEST => {
            if with(hwnd,|h|h.core.app.popup())==Some(true) {
                // SAFETY: plain queries of our own window.
                let (mut p,k)=unsafe{(POINT{x:(lp&0xffff) as i16 as i32,y:((lp>>16)&0xffff) as i16 as i32},GetDpiForWindow(hwnd) as f32/96.0)};
                unsafe{ScreenToClient(hwnd,&mut p)};
                let grip=with(hwnd,|h|h.core.app.popup_grip(p.x as f32/k,p.y as f32/k))==Some(true);
                return (if grip{HTCAPTION}else{HTCLIENT}) as LRESULT;
            }
            // SAFETY: the system's own answer for the frame's invisible borders first.
            let def = unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
            if def != HT_CLIENT {
                // the borders of a window of one size take hold of nothing
                let fixed = (HTLEFT..=HTBOTTOMRIGHT).contains(&(def as u32)) && with(hwnd, |h| h.core.app.fixed_size().is_some()) == Some(true);
                return if fixed { HTBORDER as LRESULT } else { def };
            }
            let (sx, sy) = xy(lp);
            let mut p = POINT { x: sx, y: sy };
            // SAFETY: a conversion of a local point for our own window.
            unsafe { ScreenToClient(hwnd, &mut p) };
            let nc = with(hwnd, |h| {
                let s = h.core.scale;
                h.core.nc_test(p.x as f32 / s, p.y as f32 / s, !h.composed)
            });
            return match nc {
                Some(n) => ht_of(n),
                None => def,
            };
        }
        // the frame is drawn by us: nothing of the system's, and no repaint when the activation changes
        WM_NCACTIVATE => return unsafe { DefWindowProcW(hwnd, msg, wp, -1) },
        WM_ACTIVATE if (wp & 0xffff) as u32 != WA_INACTIVE => {
            // Do not rely on keyboard focus changing: an already focused child can keep it.
            unsafe { SetTimer(hwnd, T_RESHOW, 40, None) };
        }
        WM_ACTIVATE => {
            // For ordinary activating clicks, catch even presses shorter than
            // the popup timer. Do not dismiss on keyboard focus or UAC alone.
            if with(hwnd,|h|h.core.app.popup())==Some(true) && unsafe { IsWindowVisible(hwnd) != 0 }
                && popup_mouse()!=0 && popup_outside(hwnd) {
                dismiss_popup(hwnd);
            }
        }
        WM_NCPAINT | WM_ERASEBKGND => return 1,
        WM_PAINT => {
            // SAFETY: validates our own window's update region and, without DirectComposition, blits the last frame.
            unsafe {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let dc = BeginPaint(hwnd, &mut ps);
                with(hwnd, |h| {
                    if !h.composed {
                        h.surf.blit(windows::Win32::Graphics::Gdi::HDC(dc.cast()), 0, 0);
                    }
                });
                EndPaint(hwnd, &ps);
            }
            return 0;
        }
        WM_GETMINMAXINFO => {
            if let Some((mw, mh, fr, composed, full, fixed)) = with(hwnd, |h| {
                let fixed = h.core.app.fixed_size();
                let dpi_scale = h.dpi.max(1) as f32 / 96.0;
                let (mw, mh) = if let Some((w, h)) = fixed {
                    ((w * dpi_scale).round() as i32, (h * dpi_scale).round() as i32)
                } else {
                    responsive_min_px(h.core.app.min_size(), dpi_scale, monitor_work(hwnd))
                };
                (mw, mh, frame_px(h.dpi), h.composed, (h.stand == Stand::Full).then_some(h.full_size), fixed.is_some())
            }) {
                // SAFETY: lParam points to this message's MINMAXINFO.
                unsafe {
                    let mm = lp as *mut MINMAXINFO;
                    let side = if composed { 2 * fr } else { 0 };
                    (*mm).ptMinTrackSize = POINT { x: mw + side, y: mh + if composed { fr } else { 0 } };
                    if let Some((w, h)) = full {
                        // Windows would not let the window be larger than the primary monitor
                        (*mm).ptMaxTrackSize = POINT { x: w, y: h };
                    } else if fixed {
                        (*mm).ptMaxTrackSize = (*mm).ptMinTrackSize;
                    }
                }
                return 0;
            }
        }
        WM_ENTERSIZEMOVE => {
            // No activation refresh/rebind in the middle of native live resize.
            unsafe { KillTimer(hwnd, T_RESHOW); }
        }
        WM_SIZING => {
            with(hwnd, |h| {
                if h.resize_tiled.is_none() {
                    h.resize_tiled = Some(h.core.tiled);
                }
            });
        }
        WM_EXITSIZEMOVE => {
            event(hwnd, |h| {
                if h.resize_tiled.take().is_some()
                    && (h.core.tiled != h.tile_decoration() || !h.presentation_ready()) {
                    h.frame();
                }
                None
            });
        }
        WM_SIZE => {
            let minimized = wp as u32 == SIZE_MINIMIZED;
            if minimized { finish_vertical_resize(hwnd, false); }
            event(hwnd, |h| {
                if minimized {
                    h.restore_rebuild = h.composed;
                    h.resize_tiled = None;
                    unsafe { KillTimer(hwnd, T_RESHOW) };
                    if h.shadow_shown {
                        // SAFETY: hiding our own window.
                        unsafe { ShowWindow(h.shadow, SW_HIDE) };
                        h.shadow_shown = false;
                    }
                } else {
                    let restoring = h.restore_rebuild && !h.restore_in_progress;
                    h.frame();
                    // A resize is already painted. Only a real restore needs
                    // the extra delayed rebind (which otherwise fights the drag).
                    if restoring { unsafe { SetTimer(hwnd, T_RESHOW, 40, None); } }
                }
                None
            });
            return 0;
        }
        WM_WINDOWPOSCHANGED => {
            // DefWindowProc synchronously sends WM_SIZE/WM_MOVE. Let WM_SIZE
            // paint the new client first; querying presentation_ready before
            // this point would hide the shadow on every pixel of a live resize.
            let before = with(hwnd, |h| h.frames);
            let result = unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
            with(hwnd, |h| {
                if h.restore_in_progress || unsafe { IsIconic(hwnd) != 0 } { return; }
                if Some(h.frames) != before { return; } // WM_SIZE already presented
                if !h.presentation_ready() || h.core.tiled != h.tile_decoration() {
                    h.frame();
                } else {
                    // Pure move/z-order: follow the client with no repaint.
                    h.sync_shadow();
                    gfx::commit();
                }
            });
            return result;
        }
        WM_SHOWWINDOW => {
            if wp == 0 { finish_vertical_resize(hwnd, false); }
            if wp != 0 {
                unsafe { SetTimer(hwnd, T_RESHOW, 40, None) };
            } else {
                unsafe { KillTimer(hwnd, T_RESHOW) };
                with(hwnd, |h| {
                    h.restore_rebuild = h.composed;
                    if h.shadow_shown {
                        // SAFETY: hiding our own window.
                        unsafe { ShowWindow(h.shadow, SW_HIDE) };
                        h.shadow_shown = false;
                    }
                });
            }
        }
        WM_DPICHANGED => {
            finish_vertical_resize(hwnd, false);
            // SAFETY: lParam points to the rectangle Windows suggests for the new DPI.
            let r = unsafe { *(lp as *const RECT) };
            let dpi = (wp & 0xffff) as u32;
            with(hwnd, |h| h.set_dpi(dpi));
            // SAFETY: our own window, made with no borrow of the host held (it sends WM_SIZE, which draws the frame).
            unsafe { SetWindowPos(hwnd, null_mut(), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE) };
            return 0;
        }
        WM_MOUSEMOVE if with(hwnd, |h| h.vertical_resize.is_some()) == Some(true) => {
            // Physical screen coordinates are independent of the moving client
            // origin. Coalesced mouse messages use the latest cursor position.
            let mut p: POINT = unsafe { std::mem::zeroed() };
            unsafe {
                if GetCursorPos(&mut p) != 0 { move_vertical_resize(hwnd, p.y); }
                SetCursor(cursor_handle(Cursor::SizeNS));
            }
            return 0;
        }
        WM_LBUTTONUP if with(hwnd, |h| h.vertical_resize.is_some()) == Some(true) => {
            let mut p: POINT = unsafe { std::mem::zeroed() };
            if unsafe { GetCursorPos(&mut p) } != 0 { move_vertical_resize(hwnd, p.y); }
            finish_vertical_resize(hwnd, false);
            return 0;
        }
        WM_RBUTTONDOWN if with(hwnd, |h| h.vertical_resize.is_some()) == Some(true) => {
            finish_vertical_resize(hwnd, true);
            return 0;
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            finish_vertical_resize(hwnd, false);
        }
        WM_KEYDOWN if wp as u32 == u32::from(VK_ESCAPE)
            && with(hwnd, |h| h.vertical_resize.is_some()) == Some(true) => {
            finish_vertical_resize(hwnd, true);
            return 0;
        }
        WM_MOUSEMOVE => {
            let (x, y) = xy(lp);
            let track = with(hwnd, |h| std::mem::replace(&mut h.tracking.0, true)) == Some(false);
            if track {
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                // SAFETY: asks for WM_MOUSELEAVE for our own window.
                unsafe { TrackMouseEvent(&mut t) };
            }
            event(hwnd, |h| {
                let s = h.core.scale;
                if h.core.pointer_move(x as f32 / s, y as f32 / s, now) {
                    h.core.ask_redraw();
                }
                None
            });
            return 0;
        }
        WM_MOUSELEAVE => {
            event(hwnd, |h| {
                h.tracking.0 = false;
                // the maximize button is the system's: the pointer is still "in" it when the client says it left
                let over_max = h.core.hits().get(WIN_MAX).zip(h.core.pointer).is_some_and(|(b, (x, y))| b.r.contains(x, y));
                if !over_max && h.core.pointer_leave(now) {
                    h.core.ask_redraw();
                }
                None
            });
            return 0;
        }
        WM_NCMOUSEMOVE => {
            let on_max = wp as u32 == HTMAXBUTTON;
            // the leave is asked for over any non-client part now: the app is told the pointer is gone when it leaves the window by the caption
            let track = with(hwnd, |h| std::mem::replace(&mut h.tracking.1, true)) == Some(false);
            if track {
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE | TME_NONCLIENT, hwndTrack: hwnd, dwHoverTime: 0 };
                // SAFETY: asks for WM_NCMOUSELEAVE for our own window.
                unsafe { TrackMouseEvent(&mut t) };
            }
            // lParam is a point of the screen here
            let (sx, sy) = xy(lp);
            let mut p = POINT { x: sx, y: sy };
            // SAFETY: a conversion of a local point for our own window.
            unsafe { ScreenToClient(hwnd, &mut p) };
            event(hwnd, |h| {
                let s = h.core.scale;
                h.core.pointer_in_caption(p.x as f32 / s, p.y as f32 / s, now);
                if h.core.set_hover(on_max.then_some(WIN_MAX), now) {
                    h.core.ask_redraw();
                }
                None
            });
        }
        WM_NCMOUSELEAVE => {
            event(hwnd, |h| {
                h.tracking.1 = false;
                h.core.set_press(None);
                h.core.pointer_gone(now);
                if h.core.set_hover(None, now) {
                    h.core.ask_redraw();
                }
                None
            });
            return 0;
        }
        // the maximize button belongs to Windows' hit test, so its press and release arrive as non-client messages; the system's
        // own handling would draw its old button and run a modal loop, so both are ours
        WM_NCLBUTTONDOWN if wp as u32 == HTTOP || wp as u32 == HTBOTTOM => {
            let (_, y) = xy(lp);
            if start_vertical_resize(hwnd, wp as u32 == HTTOP, y) {
                unsafe { SetCapture(hwnd); }
                if unsafe { GetCapture() } == hwnd {
                    unsafe { SetCursor(cursor_handle(Cursor::SizeNS)); }
                    return 0;
                }
                finish_vertical_resize(hwnd, false);
            }
            // Floating windows, corners and the horizontal divider remain
            // under the ordinary Win32 sizing and snap machinery.
        }
        WM_NCLBUTTONDOWN if wp as u32 == HTMAXBUTTON => {
            event(hwnd, |h| {
                h.core.set_press(Some(WIN_MAX));
                h.core.ask_redraw();
                None
            });
            return 0;
        }
        WM_NCLBUTTONUP if wp as u32 == HTMAXBUTTON => {
            let was = with(hwnd, |h| h.core.pressed() == Some(WIN_MAX)).unwrap_or(false);
            event(hwnd, |h| {
                h.core.set_press(None);
                h.core.ask_redraw();
                None
            });
            if was {
                run_deferred(hwnd, vec![Deferred::Act(Act::ToggleMaximize)]);
            }
            return 0;
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            let (x, y) = xy(lp);
            let b = match msg {
                WM_LBUTTONDOWN => Button::Left,
                WM_RBUTTONDOWN => Button::Right,
                _ => Button::Middle,
            };
            // SAFETY: capturing the mouse for our own window: a held item follows the pointer beyond it.
            unsafe { SetCapture(hwnd) };
            let (m, _) = mods();
            let posted = posted_at(now);
            event(hwnd, |h| {
                h.core.held = m;
                let s = h.core.scale;
                h.core.set_input(posted, double_click_limits(h.dpi));
                h.core.down(b, x as f32 / s, y as f32 / s, now);
                h.core.ask_redraw();
                None
            });
            return 0;
        }
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
            let (x, y) = xy(lp);
            let b = match msg {
                WM_LBUTTONUP => Button::Left,
                WM_RBUTTONUP => Button::Right,
                _ => Button::Middle,
            };
            // SAFETY: releases the capture taken above (a no-op without one).
            unsafe { ReleaseCapture() };
            let (m, _) = mods();
            let posted = posted_at(now);
            event(hwnd, |h| {
                h.core.held = m;
                let s = h.core.scale;
                h.core.set_input(posted, double_click_limits(h.dpi));
                let act = h.core.up(b, x as f32 / s, y as f32 / s, now);
                h.core.ask_redraw();
                act
            });
            return 0;
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            let delta = f32::from((wp >> 16) as i16) / 120.0;
            let (m, _) = mods();
            event(hwnd, |h| {
                if msg == WM_MOUSEWHEEL {
                    h.core.wheel(0.0, delta, m, now);
                } else {
                    h.core.wheel(delta, 0.0, m, now);
                }
                None
            });
            return 0;
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let (m, alt) = mods();
            // bit 30 of lParam: the key was already down (auto-repeat)
            let repeat = lp & (1 << 30) != 0;
            let used = with(hwnd, |h| {
                h.core.repeating = repeat;
                let used = h.core.key(wp as u32, m, alt, now);
                h.core.repeating = false;
                used
            })
            .unwrap_or(false);
            if used {
                event(hwnd, |_| None);
                return 0;
            }
        }
        WM_CHAR => {
            if let Some(ch) = wm_char(wp).filter(|c| !c.is_control()) {
                event(hwnd, |h| {
                    h.core.text(ch.encode_utf8(&mut [0; 4]), now);
                    None
                });
            }
            return 0;
        }
        // the IME composes in its own windows, at the focused text field's caret; what it composed arrives here as one string (the
        // default would send it as WM_CHARs a unit at a time, and a character beyond the BMP as two)
        WM_IME_STARTCOMPOSITION => place_ime(hwnd),
        WM_IME_COMPOSITION => {
            place_ime(hwnd);
            if lp as u32 & GCS_RESULTSTR != 0 {
                if let Some(s) = ime_result(hwnd) {
                    event(hwnd, |h| {
                        h.core.text(&s, now);
                        None
                    });
                }
                // SAFETY: the default procedure of our own window; it draws the composition that is left, and the result is not sent twice.
                return unsafe { DefWindowProcW(hwnd, msg, wp, lp & !((GCS_RESULTSTR | GCS_RESULTREADSTR) as LPARAM)) };
            }
        }
        // Alt and a letter would look for a menu bar's mnemonic and beep: there is none (Alt+Space, the system menu, passes)
        WM_SYSCOMMAND if (wp & 0xfff0) as u32 == SC_KEYMENU && lp != i32::from(b' ') as LPARAM => return 0,
        WM_SETFOCUS | WM_KILLFOCUS => {
            event(hwnd, |h| {
                h.core.activate(msg == WM_SETFOCUS, now);
                h.core.ask_redraw();
                None
            });
        }
        WM_SETCURSOR if with(hwnd, |h| h.vertical_resize.is_some()) == Some(true) => {
            unsafe { SetCursor(cursor_handle(Cursor::SizeNS)); }
            return 1;
        }
        WM_SETCURSOR if (lp & 0xffff) as u32 == HTCLIENT => {
            if let Some(c) = with(hwnd, |h| {
                let c = h.core.cursor();
                h.cursor_hidden = c == Cursor::Hidden;
                c
            }) {
                // SAFETY: a stock cursor, or none.
                unsafe { SetCursor(cursor_handle(c)) };
                return 1;
            }
        }
        WM_SETTINGCHANGE => {
            // SAFETY: lParam is the message's own: null, or a NUL-terminated string.
            if unsafe { style::is_color_change(lp) } {
                // follow_system applies the look itself and answers whether it changed; that answer passed on to set_light
                // turned every window light when Windows went dark (and dark when nothing changed)
                style::follow_system();
                event(hwnd, |h| {
                    h.core.ask_redraw();
                    None
                });
            }
        }
        WM_TIMER => {
            let id = wp;
            // SAFETY: these timers are one-shot.
            if id == T_RESHOW {
                unsafe { KillTimer(hwnd, T_RESHOW) };
                event(hwnd, |h| { if h.resize_tiled.is_none() && h.vertical_resize.is_none() { h.reshow(); } None });
            } else if id == T_POPUP {
                let buttons=popup_mouse();
                let outside=popup_outside(hwnd);
                let dismiss=with(hwnd,|h|{
                    let previous=std::mem::replace(&mut h.popup_buttons,buttons);
                    h.core.app.popup() && outside && (buttons & !previous)!=0
                })==Some(true);
                if dismiss && unsafe { IsWindowVisible(hwnd) != 0 } { dismiss_popup(hwnd); }
                // another always-on-top window came above: take the top of that band back
                else if with(hwnd,|h|h.core.app.popup_topmost())==Some(true) && unsafe { !GetWindow(hwnd,GW_HWNDPREV).is_null() && IsWindowVisible(hwnd)!=0 } {
                    unsafe { SetWindowPos(hwnd,HWND_TOPMOST,0,0,0,0,SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE) };
                }
            } else if id == T_WAKE {
                unsafe { KillTimer(hwnd, T_WAKE) };
                event(hwnd, |h| {
                    h.core.wake(now);
                    None
                });
            } else if id == T_DUE {
                unsafe { KillTimer(hwnd, T_DUE) };
                event(hwnd, |h| {
                    h.due = None;
                    h.core.ask_redraw();
                    None
                });
            }
            return 0;
        }
        WM_DROPFILES => {
            let hd = wp as HDROP;
            // SAFETY: `hd` is the drop handle this message carries; it is released once.
            let (paths, p) = unsafe {
                let n = DragQueryFileW(hd, u32::MAX, null_mut(), 0);
                let list: Vec<String> = (0..n)
                    .map(|i| {
                        let len = DragQueryFileW(hd, i, null_mut(), 0) as usize;
                        let mut b = vec![0u16; len + 1];
                        DragQueryFileW(hd, i, b.as_mut_ptr(), b.len() as u32);
                        String::from_utf16_lossy(&b[..len])
                    })
                    .collect();
                let mut pt = POINT { x: 0, y: 0 };
                windows_sys::Win32::UI::Shell::DragQueryPoint(hd, &mut pt);
                DragFinish(hd);
                (list, pt)
            };
            event(hwnd, |h| {
                let s = h.core.scale;
                h.core.files(paths, p.x as f32 / s, p.y as f32 / s, now);
                None
            });
            return 0;
        }
        WM_COPYDATA => {
            // SAFETY: lParam is the sender's COPYDATASTRUCT, and what it points to stays valid until this message has been answered
            // (the send is synchronous); the bytes are used only inside the call below.
            let taken = unsafe { copydata_payload(lp as *const COPYDATASTRUCT) }.and_then(|(tag, data)| with(hwnd, |h| h.core.copy_data(tag, data, now))).unwrap_or(false);
            event(hwnd, |_| None);
            return LRESULT::from(taken);
        }
        pacing::FRAME => {
            if pacing::received(hwnd as isize) {
                event(hwnd, |h| {
                    h.core.ask_redraw();
                    None
                });
            }
            return 0;
        }
        WM_APP..=0x8063 => {
            event(hwnd, |h| {
                h.core.message(msg, wp, lp, now);
                None
            });
            return 0;
        }
        WM_CLOSE => {
            let ok = with(hwnd, |h| {
                h.save_place();
                h.core.may_close(now)
            });
            let later = with(hwnd, Host::settle).unwrap_or_default();
            run_deferred(hwnd, later);
            if ok != Some(false) {
                if with(hwnd, |h| h.core.app.popup() && h.core.app.keep_popup_on_close()) == Some(true) {
                    // A running job keeps its window, controls and graph state.
                    // Hide outside a host borrow; the worker continues unchanged.
                    unsafe {
                        KillTimer(hwnd, T_POPUP);
                        ShowWindow(hwnd, SW_HIDE);
                    }
                } else {
                    // SAFETY: our own window.
                    unsafe { DestroyWindow(hwnd) };
                }
            }
            return 0;
        }
        WM_QUERYENDSESSION => {
            let ok = with(hwnd, |h| h.core.end_session(now)).unwrap_or(true);
            event(hwnd, |_| None);
            return LRESULT::from(ok);
        }
        WM_DESTROY => {
            finish_vertical_resize(hwnd, false);
            // SAFETY: the marker belongs to this window.
            unsafe {
                RemovePropW(hwnd, wide("WinRust.ClientFrame").as_ptr());
                RemovePropW(hwnd, wide(RESTORE_CAP).as_ptr());
            }
            crate::dnd::refuse(hwnd as isize);
            pacing::set(hwnd as isize, false);
            let host = HOSTS.with_borrow_mut(|m| m.remove(&(hwnd as isize)));
            if let Some(h) = host {
                // SAFETY: the shadow window is ours; the host's surfaces go off their visuals with it.
                unsafe { DestroyWindow(h.shadow) };
                let shadow = h.shadow;
                drop(h);
                // their DirectComposition targets go too (a handle value is handed out again)
                gfx::forget_window(whwnd(shadow));
            }
            gfx::forget_window(whwnd(hwnd));
            if HOSTS.with_borrow(HashMap::is_empty) {
                // SAFETY: ends the message loop of this thread.
                unsafe { PostQuitMessage(0) };
            }
            return 0;
        }
        _ => {}
    }
    // SAFETY: the default procedure of our own window.
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

/// Puts the IME's composition and candidate windows at the caret of the focused text field.
fn place_ime(hwnd: HWND) {
    let Some((Some(r), s)) = with(hwnd, |h| (h.core.ime_caret(), h.core.scale)) else { return };
    place_ime_at(hwnd as isize, r, s);
}

/// The same for a window that keeps its caret itself (the bar's panels): `r` is the caret in the window's DIPs, `s` its scale.
pub fn place_ime_at(hwnd: isize, r: Rect, s: f32) {
    let hwnd = hwnd as HWND;
    let (x, y, below) = ((r.x * s).round() as i32, (r.y * s).round() as i32, ((r.y + r.h) * s).round() as i32 + 2);
    // SAFETY: the window's own input context, released at once; the forms are locals.
    unsafe {
        let himc = ImmGetContext(hwnd);
        if himc.is_null() {
            return;
        }
        let zero = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        let comp = COMPOSITIONFORM { dwStyle: CFS_POINT, ptCurrentPos: POINT { x, y }, rcArea: zero };
        ImmSetCompositionWindow(himc, &comp);
        let cand = CANDIDATEFORM { dwIndex: 0, dwStyle: CFS_CANDIDATEPOS, ptCurrentPos: POINT { x, y: below }, rcArea: zero };
        ImmSetCandidateWindow(himc, &cand);
        ImmReleaseContext(hwnd, himc);
    }
}

/// What the IME has just composed (`GCS_RESULTSTR`).
fn ime_result(hwnd: HWND) -> Option<String> {
    // SAFETY: the window's own input context, released at once; the buffer is `len` bytes as the call asked.
    unsafe {
        let himc = ImmGetContext(hwnd);
        if himc.is_null() {
            return None;
        }
        let len = ImmGetCompositionStringW(himc, GCS_RESULTSTR, null_mut(), 0);
        let s = (len > 0).then(|| {
            let mut buf = vec![0u16; len as usize / 2];
            ImmGetCompositionStringW(himc, GCS_RESULTSTR, buf.as_mut_ptr().cast(), len as u32);
            String::from_utf16_lossy(&buf)
        });
        ImmReleaseContext(hwnd, himc);
        s
    }
}

fn ht_of(n: Nc) -> LRESULT {
    (match n {
        Nc::Client => HTCLIENT,
        Nc::Caption => HTCAPTION,
        Nc::MaxButton => HTMAXBUTTON,
        Nc::Top => HTTOP,
        Nc::TopLeft => HTTOPLEFT,
        Nc::TopRight => HTTOPRIGHT,
        Nc::Left => HTLEFT,
        Nc::Right => HTRIGHT,
        Nc::Bottom => HTBOTTOM,
        Nc::BottomLeft => HTBOTTOMLEFT,
        Nc::BottomRight => HTBOTTOMRIGHT,
    }) as LRESULT
}

// ---------------------------------------------------------------------------------------------------------------------
// making the window

fn read_place(p: &PathBuf) -> Option<(RECT, bool)> {
    let s = std::fs::read_to_string(p).ok()?;
    let v: Vec<i32> = s.split_whitespace().filter_map(|n| n.parse().ok()).collect();
    let [l, t, r, b, m] = v[..] else { return None };
    let rect = RECT { left: l, top: t, right: r, bottom: b };
    // a monitor that is gone leaves the window nowhere: then the system places it
    // SAFETY: a query with a local rectangle.
    (r - l > 100 && b - t > 100 && unsafe { !MonitorFromRect(&rect, MONITOR_DEFAULTTONULL).is_null() }).then_some((rect, m == 1))
}

/// Makes the window of an app (hidden until its first frame is drawn, so there is no white or black flash). `composed` picks
/// DirectComposition (`gfx::compose_windows()` says whether the machine can); `at` puts it somewhere (the benchmark and the
/// self-tests keep it off the screen).
pub(crate) fn create(app: Box<dyn App>, o: &Options, composed: bool, at: Option<(i32, i32)>) -> Option<HWND> {
    // SAFETY: class and window creation with live, NUL-terminated names; every handle is ours.
    unsafe {
        let hi: HINSTANCE = GetModuleHandleW(null());
        let class = wide(o.class);
        crate::frame::register_class(hi, &class, Some(proc), true);
        let dpi = GetDpiForSystem();
        let scale = dpi as f32 / 96.0;
        let popup = app.popup();
        let anchor = app.popup_anchor();
        let ex = (if composed { WS_EX_NOREDIRECTIONBITMAP } else { 0 }) | if popup { WS_EX_TOOLWINDOW | if app.popup_topmost() { WS_EX_TOPMOST } else { 0 } } else { 0 };
        let fr = if composed && !popup { frame_px(dpi) } else { 0 };
        let (cw, ch) = ((o.size.0 * scale).round() as i32, (o.size.1 * scale).round() as i32);
        let (mut x, mut y, mut w, mut h) = (CW_USEDEFAULT, CW_USEDEFAULT, cw + 2 * fr, ch + fr);
        let mut maxed = false;
        if let Some((r, m)) = o.place_file.as_ref().and_then(read_place) {
            (x, y, w, h, maxed) = (r.left, r.top, r.right - r.left, r.bottom - r.top, m);
            if app.fixed_size().is_some() {
                (w, h, maxed) = (cw + 2 * fr, ch + fr, false);
            }
        }
        // a window of one size has no maximizing: no double click on its caption, no Win+Up, no snapping
        let style = if popup { WS_POPUP } else if app.fixed_size().is_some() { WS_OVERLAPPEDWINDOW & !WS_MAXIMIZEBOX } else { WS_OVERLAPPEDWINDOW };
        if popup {
            let mut point:POINT=std::mem::zeroed();
            GetCursorPos(&mut point);
            if let Some((ax,ay))=anchor { point=POINT{x:ax,y:ay}; }
            let mut mi:MONITORINFO=std::mem::zeroed();
            mi.cbSize=size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(MonitorFromPoint(point,MONITOR_DEFAULTTONEAREST),&mut mi)!=0 {
                (x,y,w,h)=match anchor { Some(a)=>anchored_rect(mi.rcWork,(cw,ch),a), None=>popup_rect(mi.rcWork,(cw,ch)) };
            }
        }
        if let Some((ax, ay)) = at {
            (x, y) = (ax, ay);
        }
        let title = app.title();
        MAKING.set(composed);
        let hwnd = CreateWindowExW(ex, class.as_ptr(), wide(&title).as_ptr(), style, x, y, w, h, null_mut(), null_mut(), hi, null());
        if hwnd.is_null() {
            return None;
        }
        // The topbar snap engine can distinguish our custom client-drawn frame from third-party DWM frames.
        if !popup {
            SetPropW(hwnd, wide("WinRust.ClientFrame").as_ptr(), 1usize as _);
            SetPropW(hwnd, wide(RESTORE_CAP).as_ptr(), 1usize as _);
        }
        let shadow = if composed {
            let name = wide(&format!("{}_shadow", o.class));
            crate::frame::register_class(hi, &name, Some(DefWindowProcW), false);
            let s = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | gfx::window_ex_through(), name.as_ptr(), null(), WS_POPUP, 0, 0, 1, 1, null_mut(), null_mut(), hi, null());
            if !s.is_null() {
                gfx::through(whwnd(s));
            }
            s
        } else {
            null_mut()
        };
        if o.icon != 0 {
            let ic = LoadImageW(hi, o.icon as usize as *const u16, IMAGE_ICON, 0, 0, LR_DEFAULTSIZE);
            SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, ic as isize);
            let small = LoadImageW(hi, o.icon as usize as *const u16, IMAGE_ICON, GetSystemMetricsForDpi(SM_CXSMICON, dpi), GetSystemMetricsForDpi(SM_CYSMICON, dpi), 0);
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, small as isize);
        }
        // Windows rounds its own windows by 8: ours are rounded by 16, drawn; and a border of its own would show on the edge
        set_dwm(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, 1); // DWMWCP_DONOTROUND
        set_dwm(hwnd, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE);
        if !composed {
            let m = MARGINS { cxLeftWidth: 0, cxRightWidth: 0, cyTopHeight: 1, cyBottomHeight: 0 };
            DwmExtendFrameIntoClientArea(hwnd, &m); // the system's shadow, the only one this path has
        }
        crate::dnd::accept(hwnd as isize);
        let real = GetDpiForWindow(hwnd);
        let Ok(gfx) = Gfx::new(real as f32 / 96.0) else {
            DestroyWindow(hwnd);
            return None;
        };
        let mut core = Core::new(app, o.size, real as f32 / 96.0, anim::now_ms());
        core.hwnd = hwnd as isize;
        let host = Host {
            hwnd,
            shadow,
            core,
            gfx,
            surf: if composed { Surface::composed() } else { Surface::new() },
            shadow_surf: Surface::composed(),
            composed,
            dpi: real,
            shadow_key: (0, 0, 0, 0, 0),
            shadow_shown: false,
            resize_tiled: None,
            vertical_resize: None,
            presentation_blocked: false,
            popup_buttons: popup_mouse(),
            popup_epoch: 0,
            restore_rebuild: false,
            restore_in_progress: false,
            restore_rebuilds: 0,
            pacing_on: false,
            due: None,
            tracking: (false, false),
            place: o.place_file.clone(),
            frames: 0,
            spent: Vec::new(),
            timing: false,
            dark: None,
            lost: false,
            stand: Stand::Normal,
            normal: None,
            topmost_before: false,
            full_size: (0, 0),
            cursor_hidden: false,
        };
        HOSTS.with_borrow_mut(|m| m.insert(hwnd as isize, host));
        with(hwnd, |h| h.core.app.start(hwnd as isize));
        gfx::notify_hardware(hwnd as isize);
        if popup {
            if at.is_none() {
                if let Some(work)=monitor_work(hwnd) {
                    let k=real.max(1) as f32/96.0;
                    let sz=((o.size.0*k).round() as i32,(o.size.1*k).round() as i32);
                    let (x,y,w,h)=match anchor { Some(a)=>anchored_rect(work,sz,a), None=>popup_rect(work,sz) };
                    SetWindowPos(hwnd,null_mut(),x,y,w,h,SWP_NOZORDER|SWP_NOACTIVATE);
                }
            }
        } else if real != dpi {
            // made on a screen of another DPI than the system's: the size was worked out for the wrong one
            let f2 = if composed { frame_px(real) } else { 0 };
            let k = real as f32 / 96.0;
            SetWindowPos(hwnd, null_mut(), 0, 0, (o.size.0 * k).round() as i32 + 2 * f2, (o.size.1 * k).round() as i32 + f2, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        with(hwnd, |h| {
            h.frame();
            gfx::commit();
        });
        if maxed && !with(hwnd,|h|h.core.app.start_hidden()).unwrap_or(false) {
            let _=show_initial(hwnd, SW_SHOWMAXIMIZED);
        }
        Some(hwnd)
    }
}

/// Native redirection remains an opt-in compatibility mode for the app host only.
fn app_uses_dcomp(value: Option<&str>) -> bool {
    !value.is_some_and(|v| v.eq_ignore_ascii_case("native"))
}

/// Opens the window, runs the message loop until it closes, and returns the exit code. COM and the DPI awareness are set up
/// here; call [`quit`] with the code to leave without the loader's teardown.
pub fn run(app: Box<dyn App>, o: Options) -> i32 {
    // SAFETY: process-wide setup before any window exists; failures (a manifest already said it) are harmless.
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    // One popup per kind (and elevation level, to allow explicit UAC handoff).
    // A session-local named mutex covers simultaneous launches, including the
    // short interval before FindWindow can see the first popup.
    struct PopupLock(windows_sys::Win32::Foundation::HANDLE);
    impl Drop for PopupLock {
        fn drop(&mut self) { unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0); } }
    }
    let popup=app.popup();
    let _lock=if popup && !app.keep_popup_on_close() {
        use windows_sys::Win32::{Foundation::{GetLastError,ERROR_ALREADY_EXISTS},System::Threading::CreateMutexW};
        let name=wide(&format!(r"Local\WinRust.Popup.{}.{}",o.class,winrust_common::proc::elevated()));
        let h=unsafe { CreateMutexW(null(),0,name.as_ptr()) };
        if h.is_null() { return 1; }
        let exists=unsafe { GetLastError() }==ERROR_ALREADY_EXISTS;
        let lock=PopupLock(h);
        if exists {
            unsafe {
                let old=FindWindowW(wide(o.class).as_ptr(),null());
                if !old.is_null() { SetForegroundWindow(old); }
            }
            return 0;
        }
        Some(lock)
    } else { None };
    style::follow_system();
    // Prefer one hardware device before first show. Starting on WARP then
    // switching a visible window to hardware discarded its first target,
    // exposing a transparent outline. Hardware failure still falls back to WARP.
    // Keep the accelerated DirectComposition renderer by default. The native
    // redirection fallback is still available for A/B diagnosis (WINRUST_APP_RENDERER=native).
    // WINRUST_ULW remains a force-fallback override.
    let choice = std::env::var("WINRUST_APP_RENDERER").ok();
    let composed = app_uses_dcomp(choice.as_deref()) && gfx::compose_windows();
    if !composed { gfx::compose_off(); }
    let Some(hwnd) = create(app, &o, composed, None) else { return 1 };
    // SAFETY: the loop of our own thread; show_initial fences the first frame.
    unsafe {
        let hidden = with(hwnd, |h| h.core.app.start_hidden()).unwrap_or(false);
        if IsZoomed(hwnd) == 0 && !hidden {
            let _=show_initial(hwnd, SW_SHOW);
            if popup {
                // Poll only while this short-lived popup is open. No global hook
                // and no input capture: the clicked underlying app receives it.
                SetTimer(hwnd,T_POPUP,30,None);
                SetForegroundWindow(hwnd);
                if with(hwnd,|h|h.core.app.popup_topmost())==Some(true) { SetWindowPos(hwnd,HWND_TOPMOST,0,0,0,0,SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE); }
            }
        }
        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        m.wParam as i32
    }
}

/// Ends the process without the loader's teardown: the Direct3D / Direct2D objects the main thread's thread-locals hold are
/// released in `DLL_PROCESS_DETACH`, after DXGI has been torn down, and that raised an exception (the bar's 0x87A).
pub fn quit(code: u32) -> ! {
    let _ = std::io::Write::flush(&mut std::io::stdout());
    // SAFETY: ends this process.
    unsafe { windows_sys::Win32::System::Threading::TerminateProcess(windows_sys::Win32::System::Threading::GetCurrentProcess(), code) };
    std::process::exit(code as i32)
}

/// Reveal a job-owned transient window without creating another window or
/// entering its window procedure from the caller's thread.
pub fn reveal_popup(hwnd: isize) {
    unsafe { PostMessageW(hwnd as HWND, WM_POPUP_REVEAL, 0, 0); }
}

/// Posts a message to a window from a worker thread (`WM_APP + 1 ..= WM_APP + 99`); `App::message` gets it.
pub fn post(hwnd: isize, msg: u32, wp: usize, lp: isize) {
    // SAFETY: posting to a window; one that is gone just drops the message.
    unsafe { PostMessageW(hwnd as HWND, msg, wp, lp) };
}

// ---------------------------------------------------------------------------------------------------------------------
// the clipboard

/// The clipboard's text, if it holds any.
#[must_use]
pub fn clipboard_text(hwnd: isize) -> Option<String> {
    // SAFETY: the clipboard is opened for the time of the copy; the global memory is read while locked.
    unsafe {
        if OpenClipboard(hwnd as HWND) == 0 {
            return None;
        }
        let h = GetClipboardData(13); // CF_UNICODETEXT
        let text = if h.is_null() {
            None
        } else {
            let p = GlobalLock(h).cast::<u16>();
            let s = (!p.is_null()).then(|| {
                // not past the block: another program may put text on the clipboard without its final NUL
                let max = GlobalSize(h) / 2;
                let len = (0..max).take_while(|&i| *p.add(i) != 0).count();
                String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
            });
            GlobalUnlock(h);
            s
        };
        CloseClipboard();
        text
    }
}

pub fn set_clipboard_text(hwnd: isize, text: &str) {
    let w = wide(text);
    // SAFETY: the clipboard is opened for the time of the call; the memory is given to it when it takes it, freed otherwise.
    unsafe {
        if OpenClipboard(hwnd as HWND) == 0 {
            return;
        }
        EmptyClipboard();
        let mem = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2);
        if !mem.is_null() {
            let p = GlobalLock(mem).cast::<u16>();
            if p.is_null() {
                GlobalFree(mem);
            } else {
                std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                GlobalUnlock(mem);
                if SetClipboardData(13, mem).is_null() {
                    GlobalFree(mem);
                }
            }
        }
        CloseClipboard();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_renderer_defaults_to_dcomp_with_native_opt_out() {
        assert!(app_uses_dcomp(None));
        assert!(!app_uses_dcomp(Some("native")));
        assert!(!app_uses_dcomp(Some("NATIVE")));
        assert!(app_uses_dcomp(Some("unknown")));
        assert!(app_uses_dcomp(Some("dcomp")));
        assert!(app_uses_dcomp(Some("DCOMP")));
    }

    const MONITOR: Px = (0, 0, 1920, 1080);
    const WORK: Px = (0, 0, 1920, 1040);

    fn placement(r: (i32, i32, i32, i32), show: i32) -> WINDOWPLACEMENT {
        // SAFETY: a plain C struct of integers.
        let mut wp: WINDOWPLACEMENT = unsafe { std::mem::zeroed() };
        wp.rcNormalPosition = RECT { left: r.0, top: r.1, right: r.2, bottom: r.3 };
        wp.showCmd = show as u32;
        wp
    }

    #[test]
    fn full_screen_is_the_whole_monitor_and_normal_is_no_place_at_all() {
        assert_eq!(stand_rect(Stand::Full, MONITOR, WORK, 1.0, 8), Some(MONITOR), "no frame: the invisible borders are not added");
        let second = (-2560, 0, 0, 1440);
        assert_eq!(stand_rect(Stand::Full, second, (-2560, 0, 0, 1400), 1.5, 12), Some(second), "a monitor left of the primary one");
        assert_eq!(stand_rect(Stand::Normal, MONITOR, WORK, 1.0, 8), None, "the remembered place is what Normal goes back to");
    }

    #[test]
    fn the_mini_window_stands_24_dips_from_the_work_areas_bottom_right_corner() {
        let mini = Stand::Float { w: 400.0, h: 225.0 };
        // the window is the client area and the system's invisible borders (8 px on the sides and the bottom)
        let r = stand_rect(mini, MONITOR, WORK, 1.0, 8).unwrap();
        assert_eq!(r, (1488, 791, 1904, 1024));
        assert_eq!((WORK.2 - (r.2 - 8), WORK.3 - (r.3 - 8)), (24, 24), "what shows is 24 from the corner, above the taskbar");
        assert_eq!((r.2 - r.0 - 16, r.3 - r.1 - 8), (400, 225), "and its client area is the size asked for");
        // 150 %, on a monitor whose coordinates are negative
        assert_eq!(stand_rect(mini, (-2560, 0, 0, 1440), (-2560, 0, 0, 1400), 1.5, 12), Some((-648, 1026, -24, 1376)));
        // without the invisible borders (the fallback path)
        assert_eq!(stand_rect(mini, MONITOR, WORK, 1.0, 0), Some((1496, 791, 1896, 1016)));
        // a work area smaller than the window keeps it on the screen
        assert_eq!(stand_rect(mini, (0, 0, 300, 200), (0, 0, 300, 200), 1.0, 0), Some((0, 0, 400, 225)));
    }

    #[test]
    fn the_place_to_save_is_the_normal_windows_while_another_stand_is_on() {
        let normal = placement((100, 50, 1160, 790), SW_SHOWNORMAL);
        let mini = placement((1488, 791, 1904, 1024), SW_SHOWNORMAL);
        assert_eq!(placement_to_save(Some(normal), mini).rcNormalPosition.left, 100, "closed in the mini player: the normal place comes back");
        assert_eq!(placement_to_save(None, mini).rcNormalPosition.left, 1488, "in the normal stand it is the window's own, as before");
        assert_eq!(place_line(&normal, 0, 40), "100 90 1160 830 0", "the work area's offset is added, as before");
        assert_eq!(place_line(&placement((0, 0, 1000, 700), SW_SHOWMAXIMIZED), 0, 0), "0 0 1000 700 1");
    }

    #[test]
    fn a_copydata_payload_is_its_tag_and_bytes_and_nothing_for_nothing_or_too_much() {
        let bytes = b"a.mp4\0b.mp4\0".to_vec();
        let mut cds = COPYDATASTRUCT { dwData: 7, cbData: bytes.len() as u32, lpData: bytes.as_ptr() as *mut _ };
        // SAFETY: the structure points into `bytes`, which outlives each call.
        unsafe {
            assert_eq!(copydata_payload(&cds), Some((7, &bytes[..])));
            assert_eq!(copydata_payload(std::ptr::null()), None, "no structure");
            cds.cbData = 0;
            assert_eq!(copydata_payload(&cds), None, "no bytes");
            cds.cbData = COPYDATA_MAX as u32 + 1;
            assert_eq!(copydata_payload(&cds), None, "more than the window will look at (and nothing of it is read)");
            cds.cbData = bytes.len() as u32;
            cds.lpData = null_mut();
            assert_eq!(copydata_payload(&cds), None, "a size with no data");
        }
    }

    #[test]
    fn the_hidden_cursor_is_no_cursor_and_every_other_one_is_a_stock_cursor() {
        assert!(cursor_id(Cursor::Hidden).is_null());
        assert!(cursor_handle(Cursor::Hidden).is_null(), "SetCursor(null) takes it away");
        for c in [Cursor::Arrow, Cursor::Hand, Cursor::IBeam, Cursor::SizeWE, Cursor::SizeNS, Cursor::Move, Cursor::Working] {
            assert!(!cursor_id(c).is_null(), "{c:?}");
        }
    }
}

#[cfg(test)]
mod half_tile_tests {
    use super::{RECT, half_tile};
    #[test]
    fn exact_halves_are_square_at_odd_width_and_negative_origins() {
        let work = RECT { left: -1921, top: 40, right: 0, bottom: 1040 };
        assert!(half_tile(RECT { left: -1921, top: 40, right: -961, bottom: 1040 }, work));
        assert!(half_tile(RECT { left: -961, top: 40, right: 0, bottom: 1040 }, work));
        assert!(!half_tile(RECT { left: -1913, top: 40, right: -900, bottom: 1032 }, work));
        assert!(!half_tile(RECT { left: -1921, top: 60, right: -961, bottom: 1040 }, work));
        assert!(half_tile(RECT { left: -1921, top: 40, right: -700, bottom: 1040 }, work));
        assert!(half_tile(RECT { left: -700, top: 40, right: 0, bottom: 1040 }, work));
        assert!(!half_tile(work, work));
    }
}

#[cfg(test)]
mod responsive_tile_tests {
    use super::*;

    #[test]
    fn half_screen_is_available_at_each_dpi() {
        for (width, height) in [(1366, 720), (1920, 1032), (2560, 1392), (3840, 2112)] {
            let work = RECT { left: -width, top: 0, right: 0, bottom: height };
            for dpi in [1.0_f32, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0] {
                for min in [(720.0, 460.0), (800.0, 560.0), (560.0, 380.0), (380.0, 300.0)] {
                    let (mw, mh) = responsive_min_px(min, dpi, Some(work));
                    assert!(mw <= width / 2 && mh <= height);
                    let s = responsive_scale(dpi, (width / 2, height), min);
                    assert!(s > 0.0 && s <= dpi);
                    assert!(width as f32 / 2.0 / s + 0.01 >= min.0);
                    assert!(height as f32 / s + 0.01 >= min.1);
                }
            }
        }
    }

    #[test]
    fn an_ample_window_retains_the_requested_dpi() {
        assert_eq!(responsive_scale(1.5, (1200, 1000), (720.0, 460.0)), 1.5);
        assert_eq!(responsive_min_px((380.0, 300.0), 1.5, None), (570, 450));
        assert_eq!(responsive_scale(2.0, (1920, 1080), (720.0, 460.0)), 2.0);
    }
}

#[cfg(test)]
mod popup_tests {
    use super::*;
    #[test] fn centered_popup_stays_in_work_area() {
        let r=RECT{left:-1920,top:0,right:0,bottom:1100};
        assert_eq!(popup_rect(r,(1000,800)),(-1460,150,1000,800));
        assert_eq!(popup_rect(r,(4000,3000)),(-1908,12,1896,1076));
    }
    #[test] fn anchored_popup_opens_at_the_caret_and_is_pushed_back_inside() {
        let r=RECT{left:-1920,top:0,right:0,bottom:1100};
        assert_eq!(anchored_rect(r,(360,330),(-1500,200)),(-1500,200,360,330));
        assert_eq!(anchored_rect(r,(360,330),(-100,1000)),(-360,770,360,330));
        assert_eq!(anchored_rect(r,(360,330),(-5000,-40)),(-1920,0,360,330));
    }
}

#[cfg(test)]
mod vertical_resize_tests {
    use super::*;

    fn tuple(r: RECT) -> (i32, i32, i32, i32) { (r.left, r.top, r.right, r.bottom) }

    #[test]
    fn top_and_bottom_keep_the_other_three_outer_edges() {
        // Negative monitor origin, taskbar at top, 12 px invisible bottom inset.
        let start = RECT { left: -1933, top: 40, right: -948, bottom: 1052 };
        let top = VerticalResize { start, cursor_y: 43, top: true, min_height: 480, limit: 40 };
        for dy in [1, 38, 100, 40, 0] {
            assert_eq!(tuple(top.rect(43 + dy)), (-1933, 40 + dy, -948, 1052));
        }
        assert_eq!(tuple(top.rect(-500)), tuple(start));
        assert_eq!(tuple(top.rect(5000)), (-1933, 572, -948, 1052));
        let bottom = VerticalResize { start, cursor_y: 1039, top: false, min_height: 480, limit: 1052 };
        for dy in [-1, -38, -100, -40, 0] {
            assert_eq!(tuple(bottom.rect(1039 + dy)), (-1933, 40, -948, 1052 + dy));
        }
        assert_eq!(tuple(bottom.rect(3000)), tuple(start));
        assert_eq!(tuple(bottom.rect(-5000)), (-1933, 40, -948, 520));
    }

    #[test]
    fn only_side_tiles_and_their_shortened_anchored_descendants_use_the_path() {
        let work = RECT { left: -1921, top: 40, right: 0, bottom: 1040 };
        let left = RECT { left: -1921, top: 40, right: -700, bottom: 1040 };
        let right = RECT { left: -700, top: 40, right: 0, bottom: 1040 };
        for tile in [left, right] {
            assert!(side_anchored_vertical(tile, work, true));
            assert!(side_anchored_vertical(tile, work, false));
            let shortened_top = RECT { top: 140, ..tile };
            assert!(side_anchored_vertical(shortened_top, work, true));
            assert!(!side_anchored_vertical(shortened_top, work, false));
            let shortened_bottom = RECT { bottom: 940, ..tile };
            assert!(side_anchored_vertical(shortened_bottom, work, false));
            assert!(!side_anchored_vertical(shortened_bottom, work, true));
        }
        assert!(!side_anchored_vertical(work, work, true));
        assert!(!side_anchored_vertical(RECT { left: -1900, ..left }, work, true));
        assert!(!side_anchored_vertical(RECT { top: 60, bottom: 900, ..left }, work, true));
    }
}
