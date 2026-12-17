//! topbar: the real taskbar hidden and given back, the strip the bar reserves on its monitor (the work area), and the
//! maximized windows that follow it (split out of main.rs; shares its items through `super::*`).
use super::*;

unsafe fn set_state(hwnd: HWND, state: usize) {
    let mut ab: APPBARDATA = zeroed();
    ab.cbSize = size_of::<APPBARDATA>() as u32;
    ab.hWnd = hwnd;
    ab.lParam = state as isize;
    SHAppBarMessage(ABM_SETSTATE, &mut ab);
}

/// Hides the real taskbars (every monitor's) and sets them to auto-hide so Windows gives their work-area strips back. Only a
/// taskbar that is shown is hidden, and the mode is set only when it is not auto-hide already: doing both on every pass made
/// Explorer lay its taskbars out and show them again, and the pass came again for the show (see `win_event`).
pub(crate) unsafe fn hide_taskbar() {
    let first = tray()[0];
    if !first.is_null() {
        let mut ab: APPBARDATA = zeroed();
        ab.cbSize = size_of::<APPBARDATA>() as u32;
        ab.hWnd = first;
        if autohide_needed(SHAppBarMessage(ABM_GETSTATE, &mut ab)) {
            set_state(first, ABS_AUTOHIDE as usize);
        }
    }
    for t in taskbar_windows().into_iter().filter(|&t| IsWindowVisible(t) != 0) {
        ShowWindow(t, SW_HIDE);
    }
}

fn taskbar_state_file() -> PathBuf {
    appdata_file("topbar-taskbar-state.txt")
}

/// The taskbar mode (always on top / auto-hide bits) the user had before the bar hid it. It lives in a file so that
/// `--restore` (reshell's watchdog after a crash) puts back the user's own mode, not the Windows default.
pub(crate) fn saved_taskbar_state() -> Option<usize> {
    std::fs::read_to_string(taskbar_state_file()).ok()?.trim().parse().ok()
}

pub(crate) fn forget_taskbar_state() {
    let _ = std::fs::remove_file(taskbar_state_file());
}

/// At start: the mode to give back later. A file left by a crashed run wins (explorer's current mode is then our own
/// auto-hide); otherwise the current mode is the user's and is written down. Without explorer's taskbar: the default.
pub(crate) unsafe fn remember_taskbar_state() -> usize {
    if let Some(s) = saved_taskbar_state() {
        return s;
    }
    let tb = tray()[0];
    if tb.is_null() {
        return ABS_ALWAYSONTOP as usize;
    }
    let mut ab: APPBARDATA = zeroed();
    ab.cbSize = size_of::<APPBARDATA>() as u32;
    ab.hWnd = tb;
    let s = SHAppBarMessage(ABM_GETSTATE, &mut ab);
    let _ = std::fs::write(taskbar_state_file(), s.to_string());
    s
}

pub(crate) unsafe fn show_taskbar(state: usize) {
    set_state(tray()[0], state);
    for t in taskbar_windows() {
        ShowWindow(t, SW_SHOWNA);
    }
}

// The "taskman" window is what Explorer's taskbar is to Windows. Without Explorer nobody holds it, Windows treats minimized windows
// as loose icons and leaves them as caption stubs on the desktop; holding it (`bar`) makes them hide properly and gets us
// HSHELL_GETMINRECT. Explorer must have it whenever it runs as the shell: one lent for a Windows Settings page
// (common::settings) that could not take it started without its shell services, and the Settings window stayed cloaked by the
// shell (DWM_CLOAKED_SHELL), never on screen. So the bar holds it only while there is no Explorer taskbar and nothing is lent,
// lets go as soon as either appears, and takes it back once Explorer is gone (its window, and with it the role, goes away).
thread_local! {
    static TASKMAN_HOLD: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}

fn taskman_blocked(now: std::time::Instant, deadline: Option<std::time::Instant>, explorer: bool) -> bool {
    explorer || deadline.is_some_and(|d| now < d)
}

#[derive(Debug, PartialEq)]
enum TaskmanAction { Release, Take, None }

fn taskman_action(blocked: bool, owned: bool, vacant: bool, bar_exists: bool) -> TaskmanAction {
    if blocked && owned { TaskmanAction::Release }
    else if !blocked && vacant && bar_exists { TaskmanAction::Take }
    else { TaskmanAction::None }
}

pub(crate) unsafe fn taskman_explorer_starting(bar: HWND) {
    TASKMAN_HOLD.set(Some(std::time::Instant::now() + std::time::Duration::from_secs(30)));
    taskman_sync(bar);
}

#[cfg(test)]
mod taskman_tests {
    use super::*;
    #[test]
    fn starting_explorer_blocks_taskman_until_deadline() {
        let now = std::time::Instant::now();
        let deadline = Some(now + std::time::Duration::from_secs(30));
        assert_eq!(taskman_action(taskman_blocked(now, deadline, false), true, false, true), TaskmanAction::Release);
        assert_eq!(taskman_action(taskman_blocked(now, deadline, false), false, true, true), TaskmanAction::None);
        assert!(taskman_blocked(now + std::time::Duration::from_secs(29), deadline, false));
        assert_eq!(taskman_action(taskman_blocked(now + std::time::Duration::from_secs(30), deadline, false), false, true, true), TaskmanAction::Take);
        assert!(taskman_blocked(now + std::time::Duration::from_secs(30), deadline, true));
    }
}

pub(crate) unsafe fn taskman_sync(bar: HWND) {
    let u = GetModuleHandleW(wide("user32.dll").as_ptr());
    let (Some(get), Some(set)) = (GetProcAddress(u, c"GetTaskmanWindow".as_ptr().cast()), GetProcAddress(u, c"SetTaskmanWindow".as_ptr().cast())) else { return };
    let get = std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn() -> HWND>(get);
    let set = std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn(HWND) -> i32>(set);
    let explorer = taskman_blocked(std::time::Instant::now(), TASKMAN_HOLD.get(), winrust_common::settings::explorer_lent() || !find_other("Shell_TrayWnd").is_null());
    let cur = get();
    match taskman_action(explorer, !bar.is_null() && cur == bar, cur.is_null(), !bar.is_null()) {
        TaskmanAction::Release => { set(null_mut()); }
        TaskmanAction::Take => { set(bar); }
        TaskmanAction::None => {}
    }
}

// explorer re-shows its taskbar on hover / restart; hide it again
pub(crate) unsafe fn hide_taskbar_if_shown() {
    if taskbar_windows().into_iter().any(|t| IsWindowVisible(t) != 0) {
        hide_taskbar();
    }
}

/// Reserves the strip the bar takes on its monitor (maximized windows stay clear of it) and draws it in its place.
pub(crate) unsafe fn place(hwnd: HWND) {
    let Some(bar) = bars::of(hwnd) else { return };
    let mon = bar.mon.get();
    let side = i18n::style::side();
    let (mut ab, r) = query_strip(&bar);
    SHAppBarMessage(ABM_SETPOS, &mut ab);
    bar.strip.set(r);
    // No explorer (rs-shell / rust-explorer): nobody handles appbars, so set the work area ourselves. Without it maximized
    // windows slide under the bar and, covering the whole monitor, count as "fullscreen" and hide the bar.
    // Also with Explorer: it does not always honour the appbar when its own taskbar is hidden (#89).
    let w = bars::work_rect(mon.rect, side, r);
    set_work_area(RECT { left: w.0, top: w.1, right: w.2, bottom: w.3 }, mon.id);
    // the window in front may have lost its maximized state while the strip was free (the bar restarting): it would run under it
    remaximize_lost(GetForegroundWindow());
    // No raise here: the bar is topmost from its creation on. Raising it again (this runs on every display change, which a game
    // switching into fullscreen causes) put it over the game and knocked that out of fullscreen, in a loop (#197).
    redraw(hwnd);
}

/// ABN_POSCHANGED: another appbar moved. A bar is put again only if its strip would now be elsewhere or Explorer touched the
/// work area of its monitor (see `bars::place_needed`): every `ABM_SETPOS` tells the other appbars, and the main bar used to place
/// itself on every notice, so that Explorer's taskbar showing and hiding on the same monitor (it does for some seconds at
/// sign-in) made each bar set the work area, repaint and tell Explorer again, over and over. What is still due after a burst of
/// `bars::PLACE_BURST` placings in a second, or `bars::DRIFT_MAX` in a minute, waits for timer 13. Monitor changes place the bars
/// through `bars::sync`, outside these limits.
pub(crate) unsafe fn place_if_moved(hwnd: HWND) {
    let Some(bar) = bars::of(hwnd) else { return };
    let mon = bar.mon.get();
    let held = bar.strip.get();
    let want = bars::work_rect(mon.rect, i18n::style::side(), held);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    let now = if GetMonitorInfoW(mon.id as HMONITOR, &mut mi) != 0 { (mi.rcWork.left, mi.rcWork.top, mi.rcWork.right, mi.rcWork.bottom) } else { want };
    if !bars::place_needed(query_strip(&bar).1, held, now, want) {
        // nothing moved: only the bar's place in front of Explorer's taskbar may need asking again
        SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        return;
    }
    let t = now_ms();
    let (span, ok) = bars::place_budget(bar.placed.get(), t);
    if !ok {
        SetTimer(hwnd, 13, bars::PLACE_SPAN_MS as u32, None);
        return;
    }
    // and three corrections a minute: Explorer insisting on its own work area answered each one with another change, and
    // maximized windows resized without end (#312); its answer stays until the minute is over, then timer 13 looks again
    let (gate, ok) = bars::drift_gate(bar.drift.get(), t);
    bar.drift.set(gate);
    if !ok {
        SetTimer(hwnd, 13, bars::drift_wait(gate, t) as u32, None);
        return;
    }
    bar.placed.set(span);
    place(hwnd);
}

/// What `ABM_QUERYPOS` leaves of the strip the bar asks for on its monitor: the request, ready for `ABM_SETPOS`, and the strip.
unsafe fn query_strip(bar: &bars::BarCx) -> (APPBARDATA, bars::R4) {
    let mon = bar.mon.get();
    let side = i18n::style::side();
    let hwnd = bar.hwnd;
    let mut ab: APPBARDATA = zeroed();
    ab.cbSize = size_of::<APPBARDATA>() as u32;
    ab.hWnd = hwnd;
    // the bar and its gap to the screen edge (classic: no gap): maximized windows end above it, the dock included;
    // auto-hide reserves nothing (the bar slides in over the windows)
    let strip = if i18n::style::autohide() { 0 } else { bar.dp(shape().reserve()) };
    ab.uEdge = match side {
        Side::Left => ABE_LEFT,
        Side::Right => ABE_RIGHT,
        Side::Bottom => ABE_BOTTOM,
    };
    let r = bars::strip_rect(mon.rect, side, strip);
    ab.rc = RECT { left: r.0, top: r.1, right: r.2, bottom: r.3 };
    SHAppBarMessage(ABM_QUERYPOS, &mut ab);
    let r = bars::settle_strip(mon.rect, side, (ab.rc.left, ab.rc.top, ab.rc.right, ab.rc.bottom), strip);
    ab.rc = RECT { left: r.0, top: r.1, right: r.2, bottom: r.3 };
    (ab, r)
}

/// Sets the work area of the monitor `mon` (a handle); `want` is inside it, which is how `SPI_SETWORKAREA` knows which one.
pub(crate) unsafe fn set_work_area(mut want: RECT, mon: isize) {
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(mon as HMONITOR, &mut mi) == 0 {
        return;
    }
    let cur = mi.rcWork;
    if (cur.left, cur.top, cur.right, cur.bottom) != (want.left, want.top, want.right, want.bottom) {
        // SPIF_SENDCHANGE waits for every top-level window (took ~3 s, #94): set quietly and post the notice instead.
        // uiParam TRUE is what Explorer's taskbar passes: Windows then fits the monitor's maximized windows to the new area itself,
        // the way apps know from the taskbar, posted to each window's own thread (the call returned in about a millisecond, a
        // maximized Chrome was refitted 20 ms later and stayed maximized). The bar's own pass below stays for any window Windows
        // leaves; both arrive at the same rectangle, so a window is not moved twice to different places.
        SystemParametersInfoW(SPI_SETWORKAREA, 1, &mut want as *mut _ as *mut _, 0);
        PostMessageW(HWND_BROADCAST, WM_SETTINGCHANGE, SPI_SETWORKAREA as usize, 0);
        EnumWindows(Some(fit_maximized), &(want, cur, mon) as *const (RECT, RECT, isize) as isize);
    }
}

/// A window that was already maximized keeps its old size when the work area changes: trim it where the area shrank, and
/// stretch the edges that sat on the old area's edge where it grew (size only, no restore).
unsafe extern "system" fn fit_maximized(h: HWND, lp: isize) -> i32 {
    let (want, old, mon) = *(lp as *const (RECT, RECT, isize));
    // the work area is that of one monitor: a window maximized on another one is not touched
    if IsWindowVisible(h) == 0 || IsZoomed(h) == 0 || MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) as isize != mon {
        return 1;
    }
    let mut r: RECT = zeroed();
    GetWindowRect(h, &mut r);
    let f = GetSystemMetrics(SM_CXFRAME) + GetSystemMetrics(SM_CXPADDEDBORDER); // a maximized window overhangs by its border
    let n = fit_edges(r, old, want, f);
    if (n.left, n.top, n.right, n.bottom) != (r.left, r.top, r.right, r.bottom) && n.right > n.left && n.bottom > n.top {
        // async: a maximized app that is busy (or hung) must not hold the bar up while it takes its strip, at start too
        SetWindowPos(h, null_mut(), n.left, n.top, n.right - n.left, n.bottom - n.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
    }
    1
}

/// A maximized window's rectangle `r` (it overhangs the work area by `f`) once the work area went from `old` to `want`: an
/// edge on the old area's edge follows the new one, an edge past the new area comes in.
fn fit_edges(r: RECT, old: RECT, want: RECT, f: i32) -> RECT {
    let lo = |r: i32, old: i32, want: i32| if r == old - f || r < want - f { want - f } else { r };
    let hi = |r: i32, old: i32, want: i32| if r == old + f || r > want + f { want + f } else { r };
    RECT { left: lo(r.left, old.left, want.left), top: lo(r.top, old.top, want.top), right: hi(r.right, old.right, want.right), bottom: hi(r.bottom, old.bottom, want.bottom) }
}

/// Puts back a window that lost its maximized state while it had a maximized window's size on the whole monitor: it then runs
/// under the bar, and the fits above pass it by because it is not maximized (Brave was seen at -8,-8,2568,1448, not maximized, on a
/// 2560x1440 monitor whose bar keeps 62 px; a maximized Chrome stays maximized through the bar's release and take of the strip, so
/// the state is lost some other way, and is repaired here rather than prevented). Only the window in front is put right, so
/// nothing the user did not pick is activated or raised: it is called with the foreground window when that changes and when the
/// bar takes its strip. It first gets a restore size inside the work area, or "Restore down" would bring back the size that runs
/// under the bar, and is then maximized again. Both steps are posted to the window's own thread: a hung window must not hold up
/// the bar.
pub(crate) unsafe fn remaximize_lost(h: HWND) {
    if h.is_null() || restore_pending(h) || IsIconic(h) != 0 || bars::of(h).is_some() {
        return;
    }
    let mon = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    let mut r: RECT = zeroed();
    if GetMonitorInfoW(mon, &mut mi) == 0 || GetWindowRect(h, &mut r) == 0 {
        return;
    }
    // the overhang at the monitor's scale: a window that is not aware of scaling is stretched to it by the system
    let (mut dx, mut dy) = (96u32, 96u32);
    windows_sys::Win32::UI::HiDpi::GetDpiForMonitor(mon, 0, &mut dx, &mut dy);
    let f = windows_sys::Win32::UI::HiDpi::GetSystemMetricsForDpi(SM_CXFRAME, dx) + windows_sys::Win32::UI::HiDpi::GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dx);
    if !lost_maximize(r, mi.rcMonitor, mi.rcWork, f, GetWindowLongW(h, GWL_STYLE) as u32, IsZoomed(h) != 0) {
        return;
    }
    let n = restore_rect(mi.rcWork);
    SetWindowPos(h, null_mut(), n.left, n.top, n.right - n.left, n.bottom - n.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
    ShowWindowAsync(h, SW_MAXIMIZE);
}

/// True for a window with a maximized window's size on the whole monitor `m` that is not maximized: it overhangs every edge by
/// its resize border `f`, while something keeps a strip of that monitor (`work` is smaller), which the window then covers. Only
/// framed windows that can be maximized count: F11 and video fullscreen drop the frame, a borderless game sized to the monitor has
/// none and does not overhang, and an exact match on all four edges is no size a window is dragged to.
fn lost_maximize(r: RECT, m: RECT, work: RECT, f: i32, style: u32, zoomed: bool) -> bool {
    let framed = style & WS_CAPTION == WS_CAPTION && style & (WS_THICKFRAME | WS_MAXIMIZEBOX) == (WS_THICKFRAME | WS_MAXIMIZEBOX);
    let strip = (work.left, work.top, work.right, work.bottom) != (m.left, m.top, m.right, m.bottom);
    let whole = (r.left, r.top, r.right, r.bottom) == (m.left - f, m.top - f, m.right + f, m.bottom + f);
    !zoomed && style & (WS_MINIMIZE | WS_CHILD) == 0 && framed && strip && whole && f > 0
}

/// The restore size `remaximize_lost` gives: three quarters of the work area `w` each way, in its middle (the window's own
/// restore size is lost with its maximized state).
fn restore_rect(w: RECT) -> RECT {
    let (cw, ch) = ((w.right - w.left) * 3 / 4, (w.bottom - w.top) * 3 / 4);
    let (l, t) = (w.left + (w.right - w.left - cw) / 2, w.top + (w.bottom - w.top - ch) / 2);
    RECT { left: l, top: t, right: l + cw, bottom: t + ch }
}

/// The restore rectangle (`rcNormalPosition`, in workspace coordinates: the screen's shifted by `off`, see `placement_offset`) of a
/// maximized window that is the stale maximized frame, brought to the work area: None for anything else. The signature is the one
/// of the bug (after upstream #268/#293): Chrome and Discord, maximized while the work area was the whole monitor, keep the
/// maximized frame as their restore rectangle (1936x1096 on a 1920x1080 monitor), so "Restore down" would put them past the edge
/// and under the bar. That rectangle COVERS the work area and overhangs the monitor by no more than a window frame (`f`: the
/// resize border and its padding; twice that and a few pixels is allowed on each side). A size the user chose, bigger than the
/// monitor, spread over two monitors, or any smaller one that hangs under the bar, is not touched.
fn fit_restore_rect(n: RECT, work: RECT, monitor: RECT, off: (i32, i32), f: i32) -> Option<RECT> {
    let shift = |r: RECT| RECT { left: r.left - off.0, top: r.top - off.1, right: r.right - off.0, bottom: r.bottom - off.1 };
    let (work, monitor) = (shift(work), shift(monitor));
    let tol = 2 * f + 4;
    let covers = n.left <= work.left && n.top <= work.top && n.right >= work.right && n.bottom >= work.bottom;
    let near = n.left >= monitor.left - tol && n.top >= monitor.top - tol && n.right <= monitor.right + tol && n.bottom <= monitor.bottom + tol;
    let same = (n.left, n.top, n.right, n.bottom) == (work.left, work.top, work.right, work.bottom);
    (work.right > work.left && work.bottom > work.top && covers && near && !same).then_some(work)
}

thread_local! {
    // (work area, primary monitor's work area) -> the offset measured there
    static OFFSETS: RefCell<HashMap<[i32; 8], (i32, i32)>> = RefCell::new(HashMap::new());
}

/// How far `rcNormalPosition` is from the screen where the window is: screen minus placement, per axis. Windows documents it as
/// the taskbar's top and left strip of the primary monitor, but it is MEASURED rather than assumed: a window of our own that is
/// never shown is put inside `work` and its placement read back (the same call the bar makes on the real window, so the answer
/// is the system's own, whatever it takes into account). Once per layout of work areas. If no window can be made, the primary
/// monitor's strip (`prim`) is taken. On the owner's machine (both bars at the bottom) it measured (0, 0) on both monitors;
/// `workspace_probe` prints it for every monitor.
pub(crate) unsafe fn placement_offset(work: RECT, prim: &MONITORINFO) -> (i32, i32) {
    let key = [work.left, work.top, work.right, work.bottom, prim.rcWork.left, prim.rcWork.top, prim.rcWork.right, prim.rcWork.bottom];
    if let Some(o) = OFFSETS.with_borrow(|c| c.get(&key).copied()) {
        return o;
    }
    let mut off = (prim.rcWork.left - prim.rcMonitor.left, prim.rcWork.top - prim.rcMonitor.top);
    let probe = CreateWindowExW(0, wide("STATIC").as_ptr(), wide("").as_ptr(), WS_OVERLAPPEDWINDOW, 0, 0, 200, 150, null_mut(), null_mut(), null_mut(), null());
    if !probe.is_null() {
        // no WS_VISIBLE and no ShowWindow: it is never on screen
        SetWindowPos(probe, null_mut(), work.left + 20, work.top + 20, 200, 150, SWP_NOZORDER | SWP_NOACTIVATE);
        let mut r: RECT = zeroed();
        let mut wp: WINDOWPLACEMENT = zeroed();
        wp.length = size_of::<WINDOWPLACEMENT>() as u32;
        if GetWindowRect(probe, &mut r) != 0 && GetWindowPlacement(probe, &mut wp) != 0 {
            off = (r.left - wp.rcNormalPosition.left, r.top - wp.rcNormalPosition.top);
        }
        DestroyWindow(probe);
    }
    OFFSETS.with_borrow_mut(|c| c.insert(key, off));
    off
}

/// window -> (the restore rectangle it had when the bar fitted it, how many times): an app that puts its own rectangle back is not
/// fought, and one that keeps changing it is left after three tries
type Fitted = HashMap<isize, ((i32, i32, i32, i32), u8)>;

thread_local! {
    static FITTED: RefCell<Fitted> = RefCell::new(HashMap::new());
}

/// Whether `fit_normal` may fit `w` whose restore rectangle is `n` (only counts the try when it says yes).
fn fit_allowed(seen: &mut Fitted, w: isize, n: RECT) -> bool {
    let key = (n.left, n.top, n.right, n.bottom);
    match seen.get(&w) {
        Some(&(was, _)) if was == key => false,
        Some(&(_, tries)) if tries >= 3 => false,
        prev => {
            let tries = prev.map_or(0, |p| p.1) + 1;
            seen.insert(w, (key, tries));
            true
        }
    }
}

/// A maximized top-level window whose restore rectangle is the stale maximized frame (see `fit_restore_rect`) gets the work area's, so
/// "Restore down" does not land off screen or under the bar. The window stays maximized and is not activated: SW_SHOWNA keeps its state, and
/// WPF_ASYNCWINDOWPLACEMENT posts the request to the window's own thread, so a hung window cannot hold the bar thread. Once per
/// rectangle: see `FITTED`. Called for every window button on each refresh, so the cheap tests come first.
pub(crate) unsafe fn fit_normal(w: HWND) {
    if restore_pending(w) || IsZoomed(w) == 0 || IsIconic(w) != 0 || IsWindowVisible(w) == 0 || bars::of(w).is_some() || IsHungAppWindow(w) != 0 {
        return;
    }
    let mut wp: WINDOWPLACEMENT = zeroed();
    wp.length = size_of::<WINDOWPLACEMENT>() as u32;
    if GetWindowPlacement(w, &mut wp) == 0 {
        return;
    }
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    let mut prim: MONITORINFO = zeroed();
    prim.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &mut mi) == 0 || GetMonitorInfoW(MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY), &mut prim) == 0 {
        return;
    }
    // the window frame at this monitor's scale (a window that is not aware of scaling is stretched to it by the system)
    let (mut dx, mut dy) = (96u32, 96u32);
    windows_sys::Win32::UI::HiDpi::GetDpiForMonitor(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), 0, &mut dx, &mut dy);
    let f = windows_sys::Win32::UI::HiDpi::GetSystemMetricsForDpi(SM_CXFRAME, dx) + windows_sys::Win32::UI::HiDpi::GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dx);
    // a tool window's placement is in screen coordinates, any other's in workspace coordinates
    let off = if GetWindowLongW(w, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0 { (0, 0) } else { placement_offset(mi.rcWork, &prim) };
    let Some(n) = fit_restore_rect(wp.rcNormalPosition, mi.rcWork, mi.rcMonitor, off, f) else { return };
    if !FITTED.with_borrow_mut(|s| {
        if s.len() > 256 {
            s.retain(|&k, _| IsWindow(k as HWND) != 0);
        }
        fit_allowed(s, w as isize, wp.rcNormalPosition)
    }) {
        return;
    }
    wp.rcNormalPosition = n;
    wp.showCmd = SW_SHOWNA as u32; // not SW_SHOWMAXIMIZED: that would activate the window
    wp.flags |= WPF_ASYNCWINDOWPLACEMENT;
    SetWindowPlacement(w, &wp);
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_the_stale_maximized_frame_is_fitted_into_the_work_area() {
        let rc = |l, t, r, b| super::RECT { left: l, top: t, right: r, bottom: b };
        let t = |r: Option<super::RECT>| r.map(|r| (r.left, r.top, r.right, r.bottom));
        let m = rc(0, 0, 1920, 1080);
        let f = 8; // frame + padding at 100 %: the overhang of Chrome's 1936x1096 is one of these on each side
        // Chrome / Discord, bottom bar of 40: the stale frame becomes the work area
        let bottom = rc(0, 0, 1920, 1040);
        assert_eq!(t(super::fit_restore_rect(rc(-8, -8, 1928, 1088), bottom, m, (0, 0), f)), Some((0, 0, 1920, 1040)));
        // top bar of 40: workspace coordinates start at the work area (off = 40); the stale rectangle as the window reports it
        let top = rc(0, 40, 1920, 1080);
        assert_eq!(t(super::fit_restore_rect(rc(-8, -48, 1928, 1048), top, m, (0, 40), f)), Some((0, 0, 1920, 1040)));
        // left bar of 62
        assert_eq!(t(super::fit_restore_rect(rc(-70, -8, 1866, 1088), rc(62, 0, 1920, 1080), m, (62, 0), f)), Some((0, 0, 1858, 1080)));
        // exactly the monitor (a window maximized without a frame overhang) also covers the work area
        assert_eq!(t(super::fit_restore_rect(m, bottom, m, (0, 0), f)), Some((0, 0, 1920, 1040)));
        // the second monitor, to the left of the primary one, bottom bar, frame at 150 % (f = 12)
        let (m2, w2) = (rc(-1920, -204, 0, 876), rc(-1920, -204, 0, 814));
        assert_eq!(t(super::fit_restore_rect(rc(-1932, -216, 12, 888), w2, m2, (0, 0), 12)), Some((-1920, -204, 0, 814)));

        // what the user chose is left alone
        assert_eq!(t(super::fit_restore_rect(rc(100, 100, 900, 700), bottom, m, (0, 0), f)), None, "an ordinary window");
        assert_eq!(t(super::fit_restore_rect(rc(0, 0, 1920, 1040), bottom, m, (0, 0), f)), None, "exactly the work area: nothing to do");
        assert_eq!(t(super::fit_restore_rect(rc(300, 700, 1300, 1200), bottom, m, (0, 0), f)), None, "hangs under the bar, but is its own size");
        assert_eq!(t(super::fit_restore_rect(rc(-300, -200, 2300, 1300), bottom, m, (0, 0), f)), None, "bigger than the monitor by far");
        assert_eq!(t(super::fit_restore_rect(rc(0, 0, 3840, 1080), bottom, m, (0, 0), f)), None, "spread over two monitors");
        assert_eq!(t(super::fit_restore_rect(rc(-1800, 0, 4200, 900), bottom, m, (0, 0), f)), None, "spread, not covering the height");
        assert_eq!(t(super::fit_restore_rect(rc(-30, -30, 1950, 1110), bottom, m, (0, 0), f)), None, "more than a frame past each edge (24 is the most)");
        assert_eq!(t(super::fit_restore_rect(rc(-20, -20, 1940, 1100), bottom, m, (0, 0), f)), Some((0, 0, 1920, 1040)), "20 = 2 frames + 4: still the signature");
        assert_eq!(t(super::fit_restore_rect(rc(5, 5, 5, 5), bottom, m, (0, 0), f)), None, "empty");
        assert_eq!(t(super::fit_restore_rect(rc(-8, -8, 1928, 1088), rc(0, 0, 0, 0), m, (0, 0), f)), None, "no work area");
    }

    #[test]
    fn the_bar_fits_a_window_once_per_rectangle_and_does_not_fight_the_app() {
        let rc = |l, t, r, b| super::RECT { left: l, top: t, right: r, bottom: b };
        let mut seen = std::collections::HashMap::new();
        let a = rc(-8, -8, 1928, 1088);
        assert!(super::fit_allowed(&mut seen, 7, a));
        assert!(!super::fit_allowed(&mut seen, 7, a), "the app put the same rectangle back: left alone");
        assert!(super::fit_allowed(&mut seen, 8, a), "another window");
        assert!(super::fit_allowed(&mut seen, 7, rc(-9, -9, 1929, 1089)), "a new rectangle: one more try");
        assert!(super::fit_allowed(&mut seen, 7, a));
        assert!(!super::fit_allowed(&mut seen, 7, rc(-10, -10, 1930, 1090)), "three tries, then it is left");
    }

    #[test]
    fn maximized_windows_follow_the_work_area_both_ways() {
        let rc = |l, t, r, b| super::RECT { left: l, top: t, right: r, bottom: b };
        let t = |r: super::RECT| (r.left, r.top, r.right, r.bottom);
        // the bar (48 high) went away: a window that filled the old area grows, f = 8 overhang
        assert_eq!(t(super::fit_edges(rc(-8, -8, 1928, 1032), rc(0, 0, 1920, 1032 - 8 - 8 + 8), rc(0, 0, 1920, 1080), 8)), (-8, -8, 1928, 1088));
        // the bar came back: it shrinks
        assert_eq!(t(super::fit_edges(rc(-8, -8, 1928, 1088), rc(0, 0, 1920, 1080), rc(0, 0, 1920, 1032), 8)), (-8, -8, 1928, 1040));
        // a window that was not filling the old area is left alone
        assert_eq!(t(super::fit_edges(rc(-8, -8, 1928, 900), rc(0, 0, 1920, 1080), rc(0, 0, 1920, 1080), 8)), (-8, -8, 1928, 900));
    }

    #[test]
    fn a_window_that_lost_its_maximized_state_under_the_strip_is_found() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{WS_CAPTION, WS_CHILD, WS_MAXIMIZEBOX, WS_MINIMIZE, WS_THICKFRAME};
        let rc = |l, t, r, b| super::RECT { left: l, top: t, right: r, bottom: b };
        let lost = super::lost_maximize;
        let (m, work) = (rc(0, 0, 2560, 1440), rc(0, 0, 2560, 1378));
        let brave = 0x16CF_0000; // as seen live: visible, caption, thick frame, minimize and maximize boxes, not maximized
        assert!(lost(rc(-8, -8, 2568, 1448), m, work, 8, brave, false), "Brave as seen live: under the bar's strip");
        assert!(!lost(rc(-8, -8, 2568, 1448), m, work, 8, brave, true), "maximized: the fits handle it");
        assert!(!lost(rc(-8, -8, 2568, 1448), m, m, 8, brave, false), "no strip kept on that monitor: it covers nothing");
        assert!(!lost(rc(-8, -8, 2568, 1386), m, work, 8, brave, false), "the size of the work area: not under the strip");
        assert!(!lost(rc(-8, -8, 2568, 1440), m, work, 8, brave, false), "one edge off: a size the user gave it");
        assert!(!lost(m, m, work, 8, brave & !WS_CAPTION, false), "F11 / video fullscreen: no frame, left alone");
        assert!(!lost(rc(-8, -8, 2568, 1448), m, work, 8, brave & !WS_CAPTION & !WS_THICKFRAME, false), "a borderless window drawn past the edges");
        assert!(!lost(rc(-8, -8, 2568, 1448), m, work, 8, brave & !WS_MAXIMIZEBOX, false), "cannot be maximized");
        assert!(!lost(rc(-8, -8, 2568, 1448), m, work, 8, brave | WS_MINIMIZE, false));
        assert!(!lost(rc(-8, -8, 2568, 1448), m, work, 8, brave | WS_CHILD, false));
        // a second monitor left of the primary one, at 150 %: the overhang is the border at that scale
        let (m2, w2) = (rc(-1920, -204, 0, 876), rc(-1920, -204, 0, 814));
        assert!(lost(rc(-1932, -216, 12, 888), m2, w2, 12, WS_CAPTION | WS_THICKFRAME | WS_MAXIMIZEBOX, false));
        assert!(!lost(rc(-1928, -212, 8, 884), m2, w2, 12, WS_CAPTION | WS_THICKFRAME | WS_MAXIMIZEBOX, false));
    }

    #[test]
    fn a_put_right_window_restores_to_the_middle_of_the_work_area() {
        let t = |r: super::RECT| (r.left, r.top, r.right, r.bottom);
        assert_eq!(t(super::restore_rect(super::RECT { left: 0, top: 0, right: 2560, bottom: 1378 })), (320, 172, 2240, 1205));
        // a bar on the left: the work area does not start at the monitor's edge
        assert_eq!(t(super::restore_rect(super::RECT { left: 62, top: 0, right: 1920, bottom: 1080 })), (294, 135, 1687, 945));
    }
}
