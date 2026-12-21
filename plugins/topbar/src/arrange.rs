//! Per-monitor tiling and a non-destructive second-window chooser after a side snap.
use super::*;
use std::sync::atomic::AtomicU32;
use winrust_common::reg;

const KEY: &str = r"HKCU\Software\WinRust\Topbar";
const NAME: &str = "ArrangementV1";
const DEFAULT: u32 = b'W' as u32;
static CONFIG: AtomicU32 = AtomicU32::new(DEFAULT);
pub const ASSIST: u32 = 1 << 8;
pub const NO_EDGES: u32 = 1 << 9;
const LAYOUT: u32 = 3 << 10;

fn valid_key(key: u32) -> bool {
    (65..=90).contains(&key) && key != b'T' as u32
}

fn checked(raw: u32) -> u32 {
    let key = raw & 255;
    if raw & !(255 | ASSIST | NO_EDGES | LAYOUT) != 0 || (key != 0 && !valid_key(key)) {
        DEFAULT
    } else { raw }
}

pub fn init() {
    CONFIG.store(checked(reg::get_dword(&reg::user_path(KEY), NAME).unwrap_or(DEFAULT)), Relaxed);
}

pub fn shortcut() -> u32 { CONFIG.load(Relaxed) & 255 }
pub fn layout() -> usize { ((CONFIG.load(Relaxed) & LAYOUT) >> 10) as usize }
pub fn enabled(flag: u32) -> bool { CONFIG.load(Relaxed) & flag != 0 }
pub fn label() -> String {
    match shortcut() { 0 => "Off".into(), k => format!("Ctrl+Alt+{}",k as u8 as char) }
}

fn store(value: u32) -> bool {
    if checked(value) != value || !reg::set_dword(&reg::user_path(KEY), NAME, value) { return false; }
    CONFIG.store(value,Relaxed);
    true
}
pub fn toggle(flag: u32) -> bool { store(CONFIG.load(Relaxed) ^ flag) }
pub fn set_layout(index: u32) -> bool { index < 4 && store((CONFIG.load(Relaxed) & !LAYOUT) | (index << 10)) }
pub fn set_key(vk: u32) -> bool {
    (vk == 0 || valid_key(vk)) && store((CONFIG.load(Relaxed) & !255) | vk)
}
pub fn reset() -> bool { store(DEFAULT) }

// A partial last row spans the whole width. Adjacent cells share one integer
// boundary even when work areas have odd dimensions or negative origins.
fn cell(area: RECT, n: usize, i: usize, mode: usize) -> RECT {
    let columns = match mode {
        1 => n,
        2 => 1,
        _ => n.isqrt() + usize::from(n.isqrt().pow(2) < n),
    };
    let rows = n.div_ceil(columns);
    let row = i / columns;
    let col = i % columns;
    let width = columns.min(n - row * columns);
    let edge = |a: i32,b: i32,k: usize,count: usize| {
        (a as i64 + (b as i64 - a as i64) * k as i64 / count as i64) as i32
    };
    RECT {
        left: edge(area.left,area.right,col,width), right: edge(area.left,area.right,col+1,width),
        top: edge(area.top,area.bottom,row,rows), bottom: edge(area.top,area.bottom,row+1,rows),
    }
}

#[derive(Clone,Copy)]
struct Window { hwnd: HWND, pid: u32, tid: u32, monitor: HMONITOR }

impl Window {
    unsafe fn capture(hwnd: HWND) -> Option<Self> {
        let mut pid = 0;
        let tid = GetWindowThreadProcessId(hwnd,&mut pid);
        if tid == 0 || pid == std::process::id() || IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0
            || GetWindowLongW(hwnd,GWL_STYLE) as u32 & WS_THICKFRAME == 0
            || GetWindowLongW(hwnd,GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0
            || IsHungAppWindow(hwnd) != 0 { return None; }
        let mut cloaked = 0u32;
        if DwmGetWindowAttribute(hwnd,14,(&mut cloaked as *mut u32).cast(),4) == 0 && cloaked != 0 { return None; }
        let monitor = MonitorFromWindow(hwnd,MONITOR_DEFAULTTONULL);
        (!monitor.is_null()).then_some(Self { hwnd,pid,tid,monitor })
    }

    unsafe fn current(self) -> bool {
        Self::capture(self.hwnd).is_some_and(|w| (w.pid,w.tid,w.monitor) == (self.pid,self.tid,self.monitor))
    }

    unsafe fn place(self, area: RECT) -> bool {
        if !self.current() || area.right <= area.left || area.bottom <= area.top { return false; }
        let w = self.hwnd;
        if IsZoomed(w) != 0 { ShowWindow(w,SW_RESTORE); }
        if !self.current() || IsZoomed(w) != 0 { return false; }
        let mut outer: RECT = zeroed();
        if GetWindowRect(w,&mut outer) == 0 { return false; }
        let visible = snap::frame(w);
        let x = area.left + outer.left - visible.left;
        let y = area.top + outer.top - visible.top;
        SetWindowPos(w,null_mut(),x,y,area.right + outer.right - visible.right - x,
            area.bottom + outer.bottom - visible.bottom - y,SWP_NOZORDER | SWP_NOACTIVATE) != 0
    }
}

unsafe fn windows() -> Vec<Window> {
    let handles: Vec<_> = BTNS.with_borrow(|buttons| buttons.iter().flat_map(|b| b.wins.iter().copied()).collect());
    let mut seen = std::collections::HashSet::new();
    handles.into_iter().filter(|w| seen.insert(*w)).filter_map(|w| Window::capture(w)).collect()
}

unsafe fn work(mon: HMONITOR) -> Option<RECT> {
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    (GetMonitorInfoW(mon,&mut mi) != 0).then_some(mi.rcWork)
}

pub unsafe fn tile() {
    let mut groups: HashMap<HMONITOR,Vec<Window>> = HashMap::new();
    for w in windows() { groups.entry(w.monitor).or_default().push(w); }
    if groups.is_empty() { say("No resizable windows to arrange."); return; }
    window_motion::stop();
    let mode = layout();
    let mut failed = false;
    for (mon,list) in groups {
        let Some(area) = work(mon) else { failed = true; continue };
        if mode == 0 {
            for w in &list {
                if w.current() && IsZoomed(w.hwnd) != 0 { ShowWindow(w.hwnd,SW_RESTORE); }
            }
            let handles: Vec<_> = list.iter().filter(|w| w.current()).map(|w| w.hwnd).collect();
            if !handles.is_empty() {
                failed |= TileWindows(null_mut(),MDITILE_VERTICAL,&area,handles.len() as u32,handles.as_ptr()) == 0;
            }
        } else {
            for (i,w) in list.iter().enumerate() { failed |= !w.place(cell(area,list.len(),i,mode)); }
        }
    }
    if failed { say("Some windows could not be arranged."); }
}

fn matches_area(a: RECT, b: RECT) -> bool {
    a.left.abs_diff(b.left) <= 3 && a.right.abs_diff(b.right) <= 3
        && a.top.abs_diff(b.top) <= 3 && a.bottom.abs_diff(b.bottom) <= 3
}

pub unsafe fn assist(hwnd: HWND, area: RECT, right: bool) {
    if !enabled(ASSIST) || enabled(NO_EDGES) || ui::panel::any_open() || GetForegroundWindow() != hwnd { return; }
    let Some(first) = Window::capture(hwnd) else { return };
    let occupied = cell(area,2,usize::from(right),1);
    let target = cell(area,2,usize::from(!right),1);
    if !matches_area(snap::frame(hwnd),occupied) { return; }
    let mut candidates = Vec::new();
    let mut items = Vec::new();
    for w in windows().into_iter().filter(|w| w.monitor == first.monitor && w.hwnd != hwnd) {
        let title = window_title(w.hwnd);
        if title.trim().is_empty() { continue; }
        candidates.push(w);
        items.push(ui::menu::Item::new("M3 4h18v16H3zM3 9h18",title));
    }
    if items.is_empty() { return; }
    let x = target.left + (target.right-target.left)/2;
    let y = target.top + (target.bottom-target.top)*3/4;
    let anchor = ui::panel::Anchor {
        side: Side::Bottom, button:(x,y,x+1,y+1), bar:(target.left,y,target.right,y+1),
        screen:(area.right-area.left,area.bottom-area.top),origin:(area.left,area.top),
    };
    let scale = SCALE.get().max(0.5);
    let width = ((target.right-target.left) as f32/scale-24.0).min(360.0);
    let height = (y-target.top) as f32/scale-24.0;
    if width < 170.0 || height < 96.0 { return; }
    let title = if right { "Snap a window to the left" } else { "Snap a window to the right" };
    let panel = ui::menu::MenuPanel::titled(Some(title.into()),items,width,height,Side::Bottom,move |i| unsafe {
        let Some(w) = candidates.get(i) else { return };
        if !enabled(ASSIST) || enabled(NO_EDGES) || !first.current() || !w.current()
            || !matches_area(snap::frame(hwnd),occupied)
            || !work(first.monitor).is_some_and(|a| matches_area(a,area)) { return; }
        if w.place(target) { bring(w.hwnd); }
    });
    ui::panel::open(Box::new(panel),anchor);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_layouts_cover_odd_secondary_monitor_without_overlap() {
        let a = RECT { left:-1921,top:-221,right:0,bottom:840 };
        for mode in 1..=3 {
            for n in 1..=24 {
                let mut size = 0;
                for i in 0..n {
                    let r = cell(a,n,i,mode);
                    assert!(r.left >= a.left && r.top >= a.top && r.right <= a.right && r.bottom <= a.bottom);
                    assert!(r.left < r.right && r.top < r.bottom);
                    size += (r.right-r.left)*(r.bottom-r.top);
                    for j in 0..i {
                        let b = cell(a,n,j,mode);
                        assert!(b.right<=r.left || b.left>=r.right || b.bottom<=r.top || b.top>=r.bottom);
                    }
                }
                assert_eq!(size,1921*1061);
            }
        }
    }
    #[test]
    fn corrupt_settings_and_reserved_terminal_key_fall_back() {
        assert_eq!(checked(0),0);
        assert_eq!(checked(ASSIST|65),ASSIST|65);
        assert_eq!(checked(84),DEFAULT);
        assert_eq!(checked(0xffff),DEFAULT);
        assert_eq!(checked(256|0x1b),DEFAULT);
    }
}
