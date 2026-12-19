//! The windows of the panels: the panel's own, its shadow's and the scrim's, the one panel open at a time with its opening,
//! closing and timers, and the window procedure that hands the pointer and the keys to the [`Popup`].
use super::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{CallNextHookEx, HHOOK, MSLLHOOKSTRUCT, SetWindowsHookExW, UnhookWindowsHookEx, WH_MOUSE_LL, WM_XBUTTONDOWN};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWA_CLOAK};

const OUTSIDE_CLICK: u32 = 0x8000 + 91;

// The hook only runs while an interactive popup is open. It never consumes input or performs rendering.
unsafe extern "system" fn outside_mouse(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 && matches!(wp as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN) {
        let pt = unsafe { (*(lp as *const MSLLHOOKSTRUCT)).pt };
        let target = with(|h| {
            h.popup.as_ref().filter(|p| p.activates() && !p.is_modal() && !p.is_closing() && !p.contains_screen_point(pt) && h.under == 0)
                .map(|_| (h.panel, h.generation))
        }).flatten();
        if let Some((window, generation)) = target {
            unsafe { PostMessageW(window, OUTSIDE_CLICK, generation, 0) };
        }
    }
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wp, lp) }
}

struct Host {
    gfx: Gfx,
    popup: Option<Popup>,
    outside_hook: HHOOK,
    generation: usize,
    grab: Surface,
    panel: HWND,
    shadow: HWND,
    scrim: HWND,
    bar: HWND,
    notify: fn(),
    scale: f32,
    /// A panel closed by losing the focus, and when: its own button must not open it again at once.
    deact: Option<(Id, u64)>,
    timer: bool,
    /// The period of the live-value timer (the content's `pulse`), 0 = none.
    pulsing: u32,
    shown: (i32, i32, i32, i32, u8, u32),
    scrim_shown: u8,
    /// The window under the panel that shows the live thumbnails of its holes.
    thumbs: Thumbs,
    /// The process a click of the panel was handed to (a tray icon's program) and when: see [`lend`].
    lent: Option<(u32, u64)>,
    /// The program's window the lent panel was last put behind.
    under: isize,
}

const WM_IME_STARTCOMPOSITION: u32 = 0x010D; // not exported under the enabled features
const WM_IME_COMPOSITION: u32 = 0x010F;

/// How long after a click was handed to a program its taking the focus still counts as the answer to that click, ms.
const LEND_MS: u64 = 3000;

/// What becomes of a panel that is lent to a program, by what has the foreground now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lent {
    /// The program has the focus for a menu, or for nothing that shows: the panel waits.
    Stay,
    /// The panel has the focus again: it is its own once more.
    Back,
    Close,
}

/// `fg`: the process of the foreground window (`None` between two windows), `mine`: that window is the panel, `owner`: the
/// program the panel is lent to, `app_window`: the foreground window is one that gets a button on the bar (the program opened
/// or raised a real window, not a menu), `esc`: Esc is or was down.
///
/// The panel closes when the user is done with it: Esc, a window of some other program in front (a click elsewhere), or a real
/// window of the program itself (the panel would hang over it with no focus to lose). It stays while the program shows a menu
/// or a flyout, or nothing at all, so that the next icon is one click away.
fn lent_verdict(fg: Option<u32>, mine: bool, owner: u32, app_window: bool, esc: bool) -> Lent {
    match fg {
        _ if mine => Lent::Back,
        _ if esc => Lent::Close,
        None => Lent::Stay,
        Some(pid) if pid != owner || app_window => Lent::Close,
        Some(_) => Lent::Stay,
    }
}

/// A click of the open panel is on its way to a window of process `pid` (a tray icon's program), which will take the focus to
/// show its menu or its window: the panel stays open over that instead of closing as the focus leaves it (upstream PR #396),
/// and a timer looks at the foreground until the panel has the focus again or [`lent_verdict`] closes it.
pub fn lend(pid: u32) {
    with(|h| {
        if h.popup.as_ref().is_some_and(|p| !p.is_closing()) {
            h.lent = Some((pid, now()));
        }
    });
    super::tip::hide(); // the icon's hint would stand over the program's menu
}

/// One look at a lent panel: what has the foreground, and whether Esc was pressed (the panel has no focus to get the key with).
/// While it stays, the panel stands behind the program's window in front, so a menu that is not topmost shows over it.
unsafe fn lent_now(panel: HWND) -> Lent {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongW, GetWindowThreadProcessId, IsWindowVisible};
    let Some(owner) = with(|h| h.popup.as_ref().filter(|p| !p.is_closing()).and(h.lent).map(|l| l.0)).flatten() else { return Lent::Back };
    // SAFETY (the whole body): plain queries of windows that may be gone (they then answer 0), and the z-order of our own.
    unsafe {
        let fg = GetForegroundWindow();
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, &mut pid);
        let ex = GetWindowLongW(fg, GWL_EXSTYLE) as u32;
        let visible = !fg.is_null() && IsWindowVisible(fg) != 0;
        let app_window = visible && GetWindow(fg, GW_OWNER).is_null() && ex & WS_EX_TOPMOST == 0 && crate::refresh::app_style(ex);
        let esc = GetAsyncKeyState(VK_ESCAPE as i32) as u16 & 0x8001 != 0;
        let v = lent_verdict((!fg.is_null()).then_some(pid), fg == panel, owner, app_window, esc);
        // (once for each window: the host is let go before the z-order changes, which sends our windows messages)
        if v == Lent::Stay && visible && let Some(shadow) = with(|h| (std::mem::replace(&mut h.under, fg as isize) != fg as isize).then_some(h.shadow)).flatten() {
            let f = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
            SetWindowPos(panel, fg, 0, 0, 0, 0, f);
            SetWindowPos(shadow, panel, 0, 0, 0, 0, f);
        }
        v
    }
}

/// The self-test opens real panels on a stage and must not take the user's focus.
pub(crate) static NO_FOCUS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The panel window, for the threads that ask for a repaint (a search that finished, an icon that arrived).
static PANEL: AtomicIsize = AtomicIsize::new(0);

/// The open panel's window, null when there is none (a menu that must belong to it).
#[must_use]
pub fn hwnd() -> HWND {
    PANEL.load(Relaxed) as HWND
}

/// Asks for a frame of the open panel; may be called from any thread.
pub fn refresh() {
    let h = hwnd();
    if !h.is_null() {
        // SAFETY: posting to a window of ours; a window that is gone just drops the message.
        unsafe { PostMessageW(h, WM_USER, 0, 0) };
    }
}

thread_local! {
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut Host) -> R) -> Option<R> {
    HOST.with(|h| h.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

fn now() -> u64 {
    anim::now_ms()
}

pub(crate) fn whwnd(h: HWND) -> windows::Win32::Foundation::HWND {
    windows::Win32::Foundation::HWND(h.cast())
}

// Only the shell's own popup HWNDs are decorated by this renderer. DWM's
// independent show/hide animation and native outer border would otherwise
// animate a bare window as well as our already animated transparent surface.
fn popup_dwm(window: HWND, attribute: i32, value: u32) -> bool {
    !window.is_null() && unsafe { DwmSetWindowAttribute(window, attribute as u32, (&raw const value).cast(), 4) >= 0 }
}
fn custom_popup_frame(window: HWND) {
    let _ = popup_dwm(window, DWMWA_TRANSITIONS_FORCEDISABLED, 1);
    let _ = popup_dwm(window, DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE);
    let _ = popup_dwm(window, DWMWA_WINDOW_CORNER_PREFERENCE, 1); // DWMWCP_DONOTROUND: renderer supplies corners
}

/// Creates the two windows. `bar` is the bar's window (kept above the panels); `notify` is called when a panel opens or
/// closes, so the bar redraws its lit button.
pub fn init(hi: HINSTANCE, scale: f32, bar: HWND, notify: fn()) -> bool {
    let Ok(mut gfx) = Gfx::new(scale) else { return false };
    gfx.set_layout_budget(super::PANEL_LAYOUTS);
    let name: Vec<u16> = "topbar_panel\0".encode_utf16().collect();
    let shade: Vec<u16> = "topbar_panel_shadow\0".encode_utf16().collect();
    let sheet: Vec<u16> = "topbar_panel_scrim\0".encode_utf16().collect();
    let thumbs: Vec<u16> = "topbar_panel_thumbs\0".encode_utf16().collect();
    // SAFETY: class and window creation with live, NUL-terminated names.
    let (panel, shadow, scrim, live) = unsafe {
        register_class(hi, &name, Some(proc), true);
        register_class(hi, &shade, Some(DefWindowProcW), false);
        register_class(hi, &sheet, Some(DefWindowProcW), false);
        let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | gfx::window_ex();
        let through = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | gfx::window_ex_through();
        register_class(hi, &thumbs, Some(DefWindowProcW), false);
        let panel = CreateWindowExW(ex, name.as_ptr(), std::ptr::null(), WS_POPUP, 0, 0, 1, 1, std::ptr::null_mut(), std::ptr::null_mut(), hi, std::ptr::null());
        let live = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            thumbs.as_ptr(),
            std::ptr::null(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hi,
            std::ptr::null(),
        );
        let shadow = CreateWindowExW(
            through,
            shade.as_ptr(),
            std::ptr::null(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hi,
            std::ptr::null(),
        );
        let scrim = CreateWindowExW(
            through,
            sheet.as_ptr(),
            std::ptr::null(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hi,
            std::ptr::null(),
        );
        for window in [panel, shadow, scrim, live] { custom_popup_frame(window); }
        gfx::through(whwnd(shadow));
        gfx::through(whwnd(scrim));
        // files dragged from a normal-rights window onto an elevated panel (the Start menu pins what is dropped on it)
        DragAcceptFiles(panel, 1);
        for m in [WM_DROPFILES, 0x49 /* WM_COPYGLOBALDATA */, 0x4A /* WM_COPYDATA */] {
            ChangeWindowMessageFilterEx(panel, m, MSGFLT_ALLOW, std::ptr::null_mut());
        }
        (panel, shadow, scrim, live)
    };
    if panel.is_null() || shadow.is_null() || scrim.is_null() || live.is_null() {
        return false;
    }
    PANEL.store(panel as isize, Relaxed);
    HOST.set(Some(Host {
        gfx,
        popup: None,
        outside_hook: std::ptr::null_mut(),
        generation: 0,
        grab: Surface::new(),
        panel,
        shadow,
        scrim,
        bar,
        notify,
        scale,
        deact: None,
        timer: false,
        pulsing: 0,
        shown: (0, 0, 0, 0, 0, 0),
        scrim_shown: 0,
        thumbs: Thumbs::new(live),
        lent: None,
        under: 0,
    }));
    true
}

/// Opens `content` next to its button, replacing a panel that is open.
pub fn open(content: Box<dyn Content>, anchor: Anchor) {
    let replaced = with(|h| h.popup.is_some()).unwrap_or(false);
    if replaced {
        close_now();
        // SAFETY: waits for the compositor to take the old panel off the screen, so the grab below does not see it.
        unsafe { DwmFlush() };
    }
    with(|h| {
        let t = now();
        let Host { gfx, grab, .. } = h;
        let mut grabber = |x, y, w, ht| if grab.grab(x, y, w, ht) { Some(grab.pixels().to_vec()) } else { None };
        let p = Popup::new(gfx, content, anchor, t, &mut grabber);
        grab.free(); // the pixels went to the popup; a Task view's screen is 14 MB that nothing needs until the next opening
        let dims = p.has_scrim();
        let act = p.activates();
        h.generation = h.generation.wrapping_add(1);
        h.popup = Some(p);
        h.shown = (0, 0, 0, 0, 0, 0);
        h.scrim_shown = 0;
        // Hidden windows must already own valid, committed surfaces before
        // any is revealed. Never show a shadow when the body failed to paint.
        if !h.frame_with(t, false) { return; }
        let shadowed = h.popup.as_ref().is_some_and(|p| p.last().shadow.2 > 0);
        let cloaked = gfx::composing() && popup_dwm(h.panel, DWMWA_CLOAK, 1);
        let visible = unsafe {
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
            SetWindowPos(h.panel, HWND_TOPMOST, 0, 0, 0, 0, flags) != 0
        };
        // If DWM supports cloaking, let it see the shown HWND before the
        // body is released. The earlier checked commit also covers fallback.
        let released = if cloaked {
            unsafe { let _ = DwmFlush(); }
            popup_dwm(h.panel, DWMWA_CLOAK, 0)
        } else { true };
        if !visible || !released {
            h.hide();
            if cloaked && !released { let _ = popup_dwm(h.panel, DWMWA_CLOAK, 0); }
            return;
        }
        // Reveal the body first. Auxiliary windows are already painted
        // and cannot lead it; the custom animation is driven by the timer.
        if gfx::composing() { unsafe { let _ = DwmFlush(); } }
        let auxiliary = unsafe {
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
            let scrim_ok = !dims || SetWindowPos(h.scrim, h.panel, 0, 0, 0, 0, flags) != 0;
            let shadow_ok = if shadowed {
                SetWindowPos(h.shadow, h.panel, 0, 0, 0, 0, flags) != 0
            } else {
                ShowWindow(h.shadow, SW_HIDE);
                true
            };
            scrim_ok && shadow_ok
        };
        if !auxiliary { h.hide(); return; }
        // The sync on first reveal is not part of the entry animation.
        if let Some(p) = h.popup.as_mut() { p.t0 = now(); }
        h.stack();
        if act && !NO_FOCUS.load(Relaxed) {
            winrust_common::fg::force(h.panel); // WM_ACTIVATE still handles keyboard and ordinary focus changes
            if h.popup.as_ref().is_some_and(|p| !p.is_modal()) {
                // A click on a no-activate window may not produce WM_ACTIVATE. Observe it without swallowing the click.
                h.outside_hook = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(outside_mouse), GetModuleHandleW(std::ptr::null()), 0) };
            }
        }
        h.live();
        (h.notify)();
    });
}

/// A click on the panel's own bar button: closes the panel if it is open, opens it otherwise. `build` makes the content
/// and says where it goes (`None` = cannot open now).
pub fn toggle(id: Id, build: impl FnOnce() -> Option<(Box<dyn Content>, Anchor)>) {
    let state = with(|h| {
        let guard = h.deact.take().is_some_and(|(d, t)| d == id && now().saturating_sub(t) < 400);
        (h.popup.as_ref().is_some_and(|p| p.id() == id && !p.is_closing()), guard)
    });
    match state {
        Some((true, _)) => close(),
        // the click that closed it by taking the focus is the same click: it must not open it again (#140)
        Some((false, true)) => {}
        _ => {
            if let Some((c, a)) = build() {
                open(c, a);
            }
        }
    }
}

/// Forgets that a panel was just closed by losing the focus (a key, not a click on the button, asks to open it).
pub fn forget_deact() {
    with(|h| h.deact = None);
}

/// Closes the open panel with its exit animation.
pub fn close() {
    with(|h| {
        let t = now();
        if h.popup.as_mut().is_some_and(|p| p.close(t)) {
            h.frame(t);
            (h.notify)();
        }
    });
}

/// Closes the open panel without any animation (another panel replaces it, a full-screen app needs the screen).
pub fn close_now() {
    with(Host::hide);
}

/// The bar moved: the open panel of `id` follows it.
pub fn reanchor(id: Id, a: Anchor) {
    with(|h| {
        if let Some(p) = h.popup.as_mut().filter(|p| p.id() == id) {
            p.set_anchor(a);
            h.frame(now());
        }
    });
}

/// The panel is open (and not on its way out).
#[must_use]
pub fn is_open(id: Id) -> bool {
    with(|h| h.popup.as_ref().is_some_and(|p| p.id() == id && !p.is_closing())).unwrap_or(false)
}

#[must_use]
pub fn any_open() -> bool {
    with(|h| h.popup.as_ref().is_some_and(|p| !p.is_closing())).unwrap_or(false)
}

/// The box of the open panel `id` on the screen (left, top, width, height), device pixels.
#[must_use]
pub fn rect_of(id: Id) -> Option<(i32, i32, i32, i32)> {
    with(|h| h.popup.as_ref().filter(|p| p.id() == id && !p.is_closing()).map(Popup::rect)).flatten()
}

/// Closes the panel `id` if it is the one that is open.
pub fn close_id(id: Id, animated: bool) {
    if is_open(id) {
        if animated { close() } else { close_now() }
    }
}

impl Host {
    /// Paints a frame and puts it on screen.
    fn frame(&mut self, t: u64) {
        self.frame_with(t, true);
    }

    /// The z-order of our windows, top to bottom: the panel, the thumbnails' window, the shadow, then the bar. A panel that dims
    /// the screen puts the scrim over the bar (the bar is dimmed with the rest), under its own shadow.
    fn stack(&self) {
        let f = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        let live = self.thumbs.visible().then_some(self.thumbs.host());
        let dims = self.popup.as_ref().is_some_and(Popup::has_scrim);
        // a dialog keeps the bar under it, a dimming panel under its scrim
        let bar_low = dims || self.popup.as_ref().is_some_and(Popup::is_modal);
        // SAFETY: z-order of our own windows.
        unsafe {
            if bar_low {
                SetWindowPos(self.bar, HWND_TOPMOST, 0, 0, 0, 0, f);
            }
            if dims {
                SetWindowPos(self.scrim, HWND_TOPMOST, 0, 0, 0, 0, f);
            }
            SetWindowPos(self.shadow, HWND_TOPMOST, 0, 0, 0, 0, f);
            if let Some(l) = live {
                SetWindowPos(l, HWND_TOPMOST, 0, 0, 0, 0, f);
            }
            SetWindowPos(self.panel, HWND_TOPMOST, 0, 0, 0, 0, f);
            if let Some(l) = live {
                SetWindowPos(l, self.panel, 0, 0, 0, 0, f);
            }
            SetWindowPos(self.shadow, live.unwrap_or(self.panel), 0, 0, 0, 0, f);
            if !bar_low {
                SetWindowPos(self.bar, HWND_TOPMOST, 0, 0, 0, 0, f);
            }
        }
    }

    /// Moves the live thumbnails to where the content's holes are now.
    fn live(&mut self) {
        let Some(p) = self.popup.as_ref() else { return };
        if self.thumbs.update(&p.holes()) {
            self.stack();
        }
    }

    fn frame_with(&mut self, t: u64, live: bool) -> bool {
        let Some(p) = self.popup.as_mut() else { return false };
        let shown = p.frame(&mut self.gfx, t);
        // An instant exit must not submit another opaque frame before hide.
        if shown.done || !shown.ready {
            self.hide();
            return false;
        }
        let (win, sh) = (shown.win, shown.shadow);
        // Present the main body first, then its matching auxiliaries. In
        // composition all of these go into one commit. For a layered window
        // this order also avoids putting an empty outline on screen first.
        gfx::shape(whwnd(self.panel), shown.shape.as_ref().map(std::slice::from_ref));
        let mut ok = p.surfaces().0.present(whwnd(self.panel), win.0, win.1, shown.alpha);
        let key = (sh.0, sh.1, sh.2, sh.3, shown.shadow_alpha, shown.shadow_gen);
        if ok && (!live || key != self.shown || gfx::composing()) && sh.2 > 0 {
            ok = p.surfaces().1.present(whwnd(self.shadow), sh.0, sh.1, shown.shadow_alpha);
            if ok { self.shown = key; }
        }
        if ok && let Some((r, a)) = shown.scrim
            && (!live || a != self.scrim_shown || gfx::composing())
        {
            ok = p.scrim_surface().present(whwnd(self.scrim), r.0, r.1, a);
            if ok { self.scrim_shown = a; }
        }
        if ok {
            if !live && gfx::composing() {
                ok = gfx::commit_and_wait();
            } else {
                ok = gfx::commit_checked();
            }
        }
        if !ok {
            // Fail closed on a paint/present/device error; the next user
            // open retries. Don't leave a visible detached shadow or scrim.
            self.hide();
            return false;
        }
        if live { self.live(); }
        self.timer(shown.busy);
        self.pulse(shown.pulse);
        true
    }

    fn pulse(&mut self, ms: u32) {
        if ms != self.pulsing {
            self.pulsing = ms;
            // SAFETY: a timer on our own window.
            unsafe {
                if ms > 0 {
                    SetTimer(self.panel, 2, ms, None);
                } else {
                    KillTimer(self.panel, 2);
                }
            }
        }
    }

    fn timer(&mut self, on: bool) {
        self.timer = on;
        crate::pacing::set(self.panel as isize, on);
    }

    fn hide(&mut self) {
        let tipped = self.popup.as_ref().is_some_and(|p| p.hovered().is_some()); // its tooltip must not outlive it (Esc while one shows)
        if !self.outside_hook.is_null() {
            unsafe { UnhookWindowsHookEx(self.outside_hook) };
            self.outside_hook = std::ptr::null_mut();
        }
        let had = self.popup.is_some();
        (self.lent, self.under) = (None, 0);
        if tipped {
            super::tip::hide();
        }
        self.timer(false);
        self.pulse(0);
        self.thumbs.clear();
        // SAFETY: hiding our own windows.
        unsafe {
            ShowWindow(self.shadow, SW_HIDE);
            ShowWindow(self.scrim, SW_HIDE);
            ShowWindow(self.panel, SW_HIDE);
            if had && gfx::composing() { let _ = DwmFlush(); }
        }
        // Detach the visuals only after the HWNDs are hidden.
        self.popup = None;
        if had {
            gfx::commit();
            gfx::trim(); // a closed panel gives its GPU memory back
            self.gfx.shed_layouts(); // and the text it showed before its last frames
        }
        if had {
            (self.notify)();
        }
    }
}

/// The focus went elsewhere: the panel closes, and its own button's click must not open it again.
fn lost_focus() {
    with(|h| {
        if let Some(id) = h.popup.as_ref().filter(|p| !p.is_closing()).map(Popup::id) {
            h.deact = Some((id, now()));
        }
    });
    close();
}

fn kill_timer(hwnd: HWND, id: usize) {
    // SAFETY: a timer of our own window.
    unsafe { KillTimer(hwnd, id) };
}

fn apply(cx: Cx) {
    if cx.close {
        close();
    }
    if let Some(f) = cx.then {
        f();
    }
}

/// Mouse position of a message, client device pixels.
fn xy(lp: LPARAM) -> (i32, i32) {
    ((lp & 0xffff) as i16 as i32, ((lp >> 16) & 0xffff) as i16 as i32)
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        OUTSIDE_CLICK => {
            // An earlier click must never close a replacement popup opened by that same click.
            let current = with(|h| h.generation == wp && h.popup.as_ref().is_some_and(|p| !p.is_closing() && !p.is_modal())).unwrap_or(false);
            if current { lost_focus(); }
        }
        WM_ERASEBKGND => return 1,
        // a panel that only shows something (previews, the switcher) must not take the focus from the app under it
        WM_MOUSEACTIVATE if with(|h| h.popup.as_ref().is_some_and(|p| !p.activates())).unwrap_or(false) => return 3, // MA_NOACTIVATE
        WM_MOUSEMOVE => {
            let (x, y) = xy(lp);
            // SAFETY: asks for WM_MOUSELEAVE.
            unsafe {
                let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                TrackMouseEvent(&mut tme);
            }
            hovered(|p| p.pointer(x, y));
        }
        // SAFETY: a plain query.
        WM_MOUSELEAVE => hovered(|p| p.leave(unsafe { GetCapture() } == hwnd)),
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            let (x, y) = xy(lp);
            let b = match msg {
                WM_LBUTTONDOWN => Button::Left,
                WM_RBUTTONDOWN => Button::Right,
                _ => Button::Middle,
            };
            let cx = with(|h| h.popup.as_mut().map(|p| p.button(x, y, b))).flatten();
            if let Some(cx) = cx {
                with(|h| h.frame(now()));
                // a held item (a slider) follows the pointer beyond the window
                if with(|h| h.popup.as_ref().is_some_and(Popup::pressed)).unwrap_or(false) {
                    // SAFETY: capturing the mouse for our own window.
                    unsafe { SetCapture(hwnd) };
                }
                apply(cx);
            }
        }
        0x0202 | 0x0205 | 0x0208 => {
            // WM_xBUTTONUP
            // SAFETY: releases the capture taken above (a no-op without one).
            unsafe { ReleaseCapture() };
            let cx = with(|h| {
                let cx = h.popup.as_mut().map(Popup::release);
                h.frame(now());
                cx
            })
            .flatten();
            // an item that acts on the way up (a quick settings tile) may ask what a click asks
            if let Some(cx) = cx {
                apply(cx);
            }
        }
        // Alt makes an arrow a system key: Alt and an arrow move the focused item (a quick settings tile). Every other system
        // key (Alt+F4, Alt+Space) stays Windows' own.
        WM_SYSKEYDOWN if matches!(wp as u32, VK_LEFT | VK_UP | VK_RIGHT | VK_DOWN) => {
            let cx = with(|h| h.popup.as_mut().map(|p| p.alt_arrow(wp as u32))).flatten();
            if let Some(cx) = cx {
                with(|h| h.frame(now()));
                apply(cx);
            }
        }
        WM_KEYDOWN => {
            // SAFETY: reading the keyboard state.
            let mods = unsafe { Mods { ctrl: GetKeyState(VK_CONTROL as i32) < 0, shift: GetKeyState(VK_SHIFT as i32) < 0 } };
            let cx = with(|h| h.popup.as_mut().map(|p| p.key(wp as u32, mods))).flatten();
            if let Some(cx) = cx {
                with(|h| {
                    h.sync_tip();
                    h.frame(now());
                });
                apply(cx);
            }
        }
        WM_CHAR => {
            let cx = wm_char(wp).and_then(|ch| with(|h| h.popup.as_mut().map(|p| p.text(ch))).flatten());
            if let Some(cx) = cx {
                with(|h| h.frame(now()));
                apply(cx);
            }
        }
        // the IME writes and lists its candidates at the field's caret; the text it makes comes as WM_CHAR
        WM_IME_STARTCOMPOSITION | WM_IME_COMPOSITION => {
            if let Some((r, s)) = with(|h| h.popup.as_ref().and_then(Popup::ime_caret)).flatten() {
                winrust_ui::window::place_ime_at(hwnd as _, r, s);
            }
            // SAFETY: the default procedure of our own window.
            return unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
        }
        WM_MOUSEWHEEL => {
            let mut pt = POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
            // SAFETY: the point is a local; the window is ours.
            unsafe { ScreenToClient(hwnd, &mut pt) };
            let up = (wp >> 16) as i16 > 0;
            with(|h| {
                if let Some(p) = h.popup.as_mut() {
                    p.wheel(pt.x, pt.y, up);
                }
                h.frame(now());
            });
        }
        WM_DROPFILES => {
            let hd = wp as HDROP;
            // SAFETY: `hd` is the drop handle this message carries; it is released once.
            let paths: Vec<String> = unsafe {
                let n = DragQueryFileW(hd, u32::MAX, std::ptr::null_mut(), 0);
                let list = (0..n)
                    .map(|i| {
                        let len = DragQueryFileW(hd, i, std::ptr::null_mut(), 0) as usize;
                        let mut b = vec![0u16; len + 1];
                        DragQueryFileW(hd, i, b.as_mut_ptr(), b.len() as u32);
                        String::from_utf16_lossy(&b[..len])
                    })
                    .collect();
                DragFinish(hd);
                list
            };
            kill_timer(hwnd, 6);
            let cx = with(|h| h.popup.as_mut().map(|p| p.files(paths))).flatten();
            if let Some(cx) = cx {
                with(|h| h.frame(now()));
                apply(cx);
            }
            winrust_common::fg::force(hwnd); // active again, so a later click elsewhere closes it as usual
        }
        // the focus went elsewhere: the panel goes (a click on its own button then must not bring it back). A file drag that
        // began in another window deactivates the panel with the button still down: the Start menu waits for the drop.
        WM_ACTIVATE if wp & 0xffff == 0 => {
            let wait = with(|h| h.popup.as_ref().is_some_and(|p| !p.is_closing() && p.keeps_open_on_drag())).unwrap_or(false);
            // a dialog stays: its countdown goes on and Esc works as soon as it is clicked again
            if with(|h| h.popup.as_ref().is_some_and(Popup::is_modal)).unwrap_or(false) {
                return 0;
            }
            // a click was just handed to a tray icon's program, and this is its menu or window taking the focus: the panel is lent
            let lent = with(|h| h.popup.as_ref().is_some_and(|p| !p.is_closing()) && h.lent.is_some_and(|(_, t)| now().saturating_sub(t) < LEND_MS)).unwrap_or(false);
            // SAFETY: reading the button and key state; a timer on our own window.
            if lent {
                unsafe {
                    GetAsyncKeyState(VK_ESCAPE as i32); // an Esc pressed before now is not for the lent panel
                    SetTimer(hwnd, 7, 50, None);
                }
            } else if wait && unsafe { GetAsyncKeyState(VK_LBUTTON as i32) } < 0 {
                unsafe { SetTimer(hwnd, 6, 150, None) };
            } else {
                lost_focus();
            }
        }
        // the panel has the focus again (a click on it): it is no longer lent, and stands over everything as before
        WM_ACTIVATE => {
            kill_timer(hwnd, 7);
            with(|h| {
                if std::mem::take(&mut h.under) != 0 {
                    h.stack();
                }
            });
            // SAFETY: the default procedure of our own window (it gives the window the keyboard).
            return unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
        }
        WM_TIMER if wp == 7 => {
            // SAFETY: on the panel's own thread, for its own window.
            match unsafe { lent_now(hwnd) } {
                Lent::Stay => {}
                Lent::Back => kill_timer(hwnd, 7),
                Lent::Close => {
                    kill_timer(hwnd, 7);
                    lost_focus();
                }
            }
        }
        WM_TIMER if wp == 6 => {
            // SAFETY: reading the button state and the foreground window.
            if unsafe { GetAsyncKeyState(VK_LBUTTON as i32) } >= 0 {
                kill_timer(hwnd, 6);
                if unsafe { GetForegroundWindow() } != hwnd {
                    lost_focus();
                }
            }
        }
        crate::pacing::FRAME => {
            if crate::pacing::received(hwnd as isize) {
                with(|h| h.frame(now()));
                if let Some(cx) = with(|h| h.popup.as_mut().map(|p| p.tick(now()))).flatten() { apply(cx); }
            }
        }
        WM_USER => _ = with(|h| h.frame(now())),
        WM_TIMER => {
            with(|h| h.frame(now()));
            if let Some(cx) = with(|h| h.popup.as_mut().map(|p| p.tick(now()))).flatten() {
                apply(cx);
            }
        }
        _ => {
            // SAFETY: the default procedure of our own window.
            return unsafe { DefWindowProcW(hwnd, msg, wp, lp) };
        }
    }
    0
}

/// Runs a pointer change on the open panel and, if it changed what is hovered, repaints and moves the tooltip.
fn hovered(f: impl FnOnce(&mut Popup) -> bool) {
    with(|h| {
        if h.popup.as_mut().is_some_and(f) {
            h.sync_tip();
            h.frame(now());
        }
    });
}

impl Host {
    /// The tooltip of the hovered item (a panel can have one per item), shown above the panel after the usual delay.
    fn sync_tip(&mut self) {
        let Some(p) = self.popup.as_ref() else { return };
        let Some((text, along, top)) = p.tip() else { return super::tip::hide() };
        let place = super::tip::Place { side: Side::Bottom, along, edge: top - (8.0 * self.scale).round() as i32, mon: (0, 0, 0, 0) }.on(p.monitor());
        super::tip::show(&text, place, 500, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lent_panel_waits_for_the_programs_menu_and_closes_for_esc_another_program_or_a_real_window() {
        let owner = 40;
        // the program's hidden window has the focus while its menu is open, or a flyout of its own stands in front
        assert_eq!(lent_verdict(Some(owner), false, owner, false, false), Lent::Stay);
        assert_eq!(lent_verdict(None, false, owner, false, false), Lent::Stay, "between two windows: the next look decides");
        // a click on the panel gives it the focus back
        assert_eq!(lent_verdict(Some(7), true, owner, false, false), Lent::Back);
        assert_eq!(lent_verdict(Some(7), true, owner, false, true), Lent::Back, "its own Esc comes as a key");
        // the user is done: a click elsewhere, the program's own window in front, Esc
        assert_eq!(lent_verdict(Some(41), false, owner, false, false), Lent::Close);
        assert_eq!(lent_verdict(Some(41), false, owner, true, false), Lent::Close);
        assert_eq!(lent_verdict(Some(owner), false, owner, true, false), Lent::Close, "the panel would hang over the window");
        assert_eq!(lent_verdict(Some(owner), false, owner, false, true), Lent::Close);
        assert_eq!(lent_verdict(None, false, owner, false, true), Lent::Close);
    }
}