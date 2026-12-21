//! topbar: a window dropped on a screen edge snaps to that half or is maximized, and one dropped near an edge sticks to it
//! (the window magnet) (split out of main.rs; shares its items through `super::*`).
use super::*;

/// A window dropped with the pointer on the screen edge snaps (Windows 11 style): left / right edge = that half of the monitor's
/// work area, top edge = maximized. Only resizable windows; without Explorer nothing else does this.
pub(crate) unsafe extern "system" fn snap_proc(_: windows_sys::Win32::UI::Accessibility::HWINEVENTHOOK, ev: u32, w: HWND, id: i32, _: i32, _: u32, _: u32) {
    if id != 0 || w.is_null() {
        return;
    }
    if ev == 0x000A {
        // the drag starts: its size, so that the end can tell a move (magnet) from a resize (left alone)
        cancel_pending_snap();
        let r = frame(w);
        let mut pt: POINT = zeroed();
        GetCursorPos(&mut pt);
        let lp = ((pt.x as u16 as u32) | ((pt.y as u16 as u32) << 16)) as LPARAM;
        let mut hit = 0usize;
        let ok = SendMessageTimeoutW(w, WM_NCHITTEST, 0, lp, SMTO_ABORTIFHUNG, 40, &mut hit) != 0;
        let resize = ok && (HTLEFT..=HTBOTTOMRIGHT).contains(&(hit as u32));
        let caption = ok && hit as u32 == HTCAPTION;
        DRAG.set(Some(Drag { window: w, size: (r.right - r.left, r.bottom - r.top), resize, moving: caption || IsZoomed(w) != 0 }));
        return;
    }
    // a window dropped on the other monitor takes its button to that monitor's bar (with "only that monitor's windows")
    if i18n::style::apps_on() == i18n::style::AppsOn::Here && !WIN_DIRTY.replace(true) {
        SetTimer(BAR.load(Relaxed) as HWND, 8, 30, None);
    }
    if IsWindowVisible(w) == 0 || IsZoomed(w) != 0 {
        return;
    }
    // Native Aero Snap can change the size before MOVESIZEEND. A caption drag is still a move, not a resize.
    let r = frame(w);
    let Some(drag) = DRAG.take().filter(|d| d.window == w) else { return };
    let same_size = drag.size == (r.right - r.left, r.bottom - r.top);
    if drag.resize || (!drag.moving && !same_size) {
        return;
    }
    if arrange::enabled(arrange::NO_EDGES) {
        if stick() && same_size { magnet_window(w,r); }
        return;
    }
    if stick() && !edge_snap(w) {
        if same_size {
            magnet_window(w, r);
        }
        return;
    }
    if GetWindowLongW(w, GWL_STYLE) as u32 & (WS_THICKFRAME | WS_MAXIMIZEBOX) != (WS_THICKFRAME | WS_MAXIMIZEBOX) {
        return;
    }
    let mut pt: POINT = zeroed();
    GetCursorPos(&mut pt);
    let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(mon, &mut mi) == 0 {
        return;
    }
    let (m, a) = (mi.rcMonitor, mi.rcWork);
    if pt.y <= m.top + 1 {
        ShowWindow(w, SW_MAXIMIZE);
    } else if pt.x <= m.left + 1 || pt.x >= m.right - 2 {
        let right = pt.x >= m.right - 2;
        position_snap(w, a, right);
        // A native snap or DPI change may settle after MOVESIZEEND. Re-measure once, not in a polling loop.
        cancel_pending_snap();
        let timer = SetTimer(null_mut(), 0, 120, Some(reconcile_snap));
        if timer != 0 {
            PENDING_SNAP.set(Some((timer, w, a, right)));
        }
    }
}

/// Convert a visible half of the work area to the outer rectangle SetWindowPos expects.
fn snap_outer(work: RECT, outer: RECT, visible: RECT, right: bool) -> RECT {
    let mid = work.left + (work.right - work.left) / 2;
    let (left, end) = if right { (mid, work.right) } else { (work.left, mid) };
    RECT {
        left: left + outer.left - visible.left,
        top: work.top + outer.top - visible.top,
        right: end + outer.right - visible.right,
        bottom: work.bottom + outer.bottom - visible.bottom,
    }
}

#[derive(Clone, Copy)]
struct Drag {
    window: HWND,
    size: (i32, i32),
    resize: bool,
    moving: bool,
}

unsafe fn position_snap(w: HWND, work: RECT, right: bool) {
    let mut outer: RECT = zeroed();
    if GetWindowRect(w, &mut outer) == 0 {
        return;
    }
    let target = snap_outer(work, outer, frame(w), right);
    if (target.left, target.top, target.right, target.bottom) != (outer.left, outer.top, outer.right, outer.bottom) {
        SetWindowPos(w, null_mut(), target.left, target.top, target.right - target.left, target.bottom - target.top, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

unsafe fn cancel_pending_snap() {
    if let Some((timer, _, _, _)) = PENDING_SNAP.take() {
        KillTimer(null_mut(), timer);
    }
}

unsafe extern "system" fn reconcile_snap(_: HWND, _: u32, timer: usize, _: u32) {
    KillTimer(null_mut(), timer);
    // A queued callback from an older timer must not consume a newer snap request.
    if PENDING_SNAP.get().is_none_or(|p| p.0 != timer) {
        return;
    }
    if let Some((_, w, work, right)) = PENDING_SNAP.take() {
        if IsWindow(w) != 0 && IsWindowVisible(w) != 0 && IsIconic(w) == 0 && IsZoomed(w) == 0 && GetAsyncKeyState(VK_LBUTTON as i32) >= 0 {
            if arrange::enabled(arrange::NO_EDGES) { return; }
            position_snap(w, work, right);
            arrange::assist(w,work,right);
        }
    }
}

// ---------- window magnet (#133): a dragged window that ends near a screen edge or another window's edge sticks to it ----------

thread_local! {
    static DRAG: Cell<Option<Drag>> = const { Cell::new(None) };
    static PENDING_SNAP: Cell<Option<(usize, HWND, RECT, bool)>> = const { Cell::new(None) };
}
static STICK: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0xFF); // 0 off, 1 on, 0xFF not read yet

fn stick_file() -> PathBuf {
    appdata_file("topbar-stick.txt")
}

pub(crate) fn stick() -> bool {
    if STICK.load(Relaxed) == 0xFF {
        STICK.store(std::fs::read_to_string(stick_file()).is_ok_and(|s| s.trim() == "1") as u8, Relaxed);
    }
    STICK.load(Relaxed) == 1
}

pub(crate) fn set_stick(on: bool) {
    STICK.store(on as u8, Relaxed);
    let _ = std::fs::write(stick_file(), if on { "1" } else { "0" });
}

/// Would the edge snap above take this drop (the pointer on a screen edge)?
unsafe fn edge_snap(w: HWND) -> bool {
    let mut pt: POINT = zeroed();
    GetCursorPos(&mut pt);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut mi) != 0
        && GetWindowLongW(w, GWL_STYLE) as u32 & (WS_THICKFRAME | WS_MAXIMIZEBOX) == (WS_THICKFRAME | WS_MAXIMIZEBOX)
        && (pt.y <= mi.rcMonitor.top + 1 || pt.x <= mi.rcMonitor.left + 1 || pt.x >= mi.rcMonitor.right - 2)
}

/// WinRust paints its client area itself. DWM's extended frame is not necessarily the pixels it draws.
/// Other applications use the standard DWM visible bounds instead.
pub(crate) unsafe fn frame(w: HWND) -> RECT {
    if !GetPropW(w, wide("WinRust.ClientFrame").as_ptr()).is_null() {
        let mut client: RECT = zeroed();
        let mut origin: POINT = zeroed();
        if GetClientRect(w, &mut client) != 0 && ClientToScreen(w, &mut origin) != 0 {
            return RECT { left: origin.x, top: origin.y, right: origin.x + client.right, bottom: origin.y + client.bottom };
        }
    }
    let mut r: RECT = zeroed();
    if DwmGetWindowAttribute(w, 9, &mut r as *mut _ as *mut _, size_of::<RECT>() as u32) != 0 {
        GetWindowRect(w, &mut r); // DWMWA_EXTENDED_FRAME_BOUNDS failed
    }
    r
}

/// How far to move `r` so that its nearest edge within `d` px lands on one of the edges (0 when none is that close).
/// `xs`/`ys`: the vertical / horizontal lines it may stick to.
fn magnet(r: RECT, xs: &[i32], ys: &[i32], d: i32) -> (i32, i32) {
    let best = |a: i32, b: i32, es: &[i32]| es.iter().flat_map(|&e| [e - a, e - b]).filter(|v| v.abs() <= d).min_by_key(|v| v.abs()).unwrap_or(0);
    (best(r.left, r.right, xs), best(r.top, r.bottom, ys))
}

unsafe fn magnet_window(w: HWND, r: RECT) {
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &mut mi) == 0 {
        return;
    }
    let a = mi.rcWork;
    let (mut xs, mut ys) = (vec![a.left, a.right], vec![a.top, a.bottom]);
    // the other windows' edges: only those beside this one (overlapping along the other axis), so a far window does not pull
    let mut v: Vec<HWND> = Vec::new();
    EnumWindows(Some(collect), &mut v as *mut _ as LPARAM);
    for o in v.into_iter().filter(|&o| o != w && IsIconic(o) == 0 && IsZoomed(o) == 0) {
        let f = frame(o);
        if f.top < r.bottom && f.bottom > r.top {
            xs.extend([f.left, f.right]);
        }
        if f.left < r.right && f.right > r.left {
            ys.extend([f.top, f.bottom]);
        }
    }
    let (dx, dy) = magnet(r, &xs, &ys, sc(14));
    if (dx, dy) != (0, 0) {
        let mut wr: RECT = zeroed();
        GetWindowRect(w, &mut wr);
        SetWindowPos(w, null_mut(), wr.left + dx, wr.top + dy, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn snap_visible_halves_cover_an_odd_width_negative_origin_work_area() {
        use windows_sys::Win32::Foundation::RECT;
        let work = RECT { left: -1921, top: 40, right: 0, bottom: 1040 };
        let outer = RECT { left: 92, top: 100, right: 808, bottom: 608 };
        let visible = RECT { left: 100, top: 100, right: 800, bottom: 600 };
        let l = super::snap_outer(work, outer, visible, false);
        let r = super::snap_outer(work, outer, visible, true);
        assert_eq!((l.left + 8, l.top, l.right - 8, l.bottom - 8), (-1921, 40, -961, 1040));
        assert_eq!((r.left + 8, r.top, r.right - 8, r.bottom - 8), (-961, 40, 0, 1040));
    }

    #[test]
    fn snap_uses_physical_work_area_with_dpi_dependent_insets() {
        use windows_sys::Win32::Foundation::RECT;
        let work = RECT { left: 0, top: 0, right: 1920, bottom: 1116 };
        // Actual client insets can differ between apps and scales: never assume an 8px border.
        for (dpi, inset) in [(96, 8), (120, 10), (144, 12), (168, 14), (192, 16), (240, 20)] {
            let outer = RECT { left: 100, top: 20, right: 1000, bottom: 700 };
            let client = RECT { left: outer.left + inset, top: outer.top, right: outer.right - inset, bottom: outer.bottom - inset };
            for right in [false, true] {
                let target = super::snap_outer(work, outer, client, right);
                let (left, end) = if right { (960, 1920) } else { (0, 960) };
                assert_eq!((target.left + inset, target.top, target.right - inset, target.bottom - inset), (left, 0, end, 1116), "{dpi} DPI");
            }
        }
    }

    #[test]
    fn magnet_picks_the_nearest_edge_within_reach() {
        let r = windows_sys::Win32::Foundation::RECT { left: 105, top: 50, right: 505, bottom: 350 };
        assert_eq!(super::magnet(r, &[100, 900], &[0, 1000], 14), (-5, 0)); // left edge to 100
        assert_eq!(super::magnet(r, &[512, 100], &[], 14), (-5, 0)); // 105->100 (5) beats 505->512 (7)
        assert_eq!(super::magnet(r, &[515], &[340], 14), (10, -10)); // right edge to 515, bottom to 340
        assert_eq!(super::magnet(r, &[130, 0], &[80], 14), (0, 0)); // nothing close enough
    }
}
