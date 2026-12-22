//! topbar: the host of the screenshot picker (Win+Shift+S) and the screen recording (Win+Shift+R), split out of main.rs.
//!
//! What it shows is `ui::snip` (the model and the painting). Here are the windows and the input, on a thread of its own with its own
//! message loop (so a busy bar cannot stall it, like the old clipper): one overlay window per monitor with the frozen picture of
//! it, the countdown disc, and for a recording the frame round the area and the floating control. All of them are DirectComposition
//! windows (layered ones with `WINRUST_ULW=1`) and all of them are kept out of what is captured (`WDA_EXCLUDEFROMCAPTURE`), so a
//! recording never contains the picker, the frame or the control.
//!
//! The thread lives while something is on screen (a picker, a countdown, a recording) and ends after it. The bar and the keyboard hook
//! talk to it through [`open`], [`toggle_rec`], [`stop_rec`] and [`cancel`]; what it finished comes back as [`Outcome`]s for the bar's
//! thread, which owns the notifications.
use super::*;
use crate::ui::{
    self,
    gfx::{self, Gfx, Picture, Surface},
    snip::{self as model, Act, Ctl, Hit, IRect, Key, Kind, Mode, Mon, Opts, PickWin, RawWin, RecView, Snip, Where, Win},
};
use std::{
    collections::VecDeque,
    sync::atomic::{AtomicBool, AtomicU64},
    time::Duration,
};
use windows_sys::Win32::{
    Graphics::Dwm::{DwmFlush, DwmGetWindowAttribute},
    UI::{
        HiDpi::{GetDpiForMonitor, SetThreadDpiAwarenessContext},
        Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent},
        WindowsAndMessaging::{
            GetCursorPos, GetWindowTextW, IDC_CROSS, IDC_HAND, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE, SetCursor,
            SetWindowDisplayAffinity,
        },
    },
};

mod demo;
mod host;
mod screen;
pub(crate) use demo::*;
use screen::*;

const WM_CMD: u32 = WM_APP + 1;
const WDA_EXCLUDEFROMCAPTURE: u32 = 0x11;
const T_COUNT: usize = 1;
const T_REC: usize = 2;
const T_FLASH: usize = 3;
const T_END: usize = 4;
const T_RECEND: usize = 5;
/// A window picked from the strip has been brought up: it can be taken now.
const T_RAISED: usize = 6;
/// A capture is taken and the picker must be gone by now, whatever else went wrong: it covers the screen and takes the clicks.
const T_SAFE: usize = 7;
/// Room around the control's box for its shadow, DIPs.
const PAD: f32 = 70.0;

// ---------------------------------------------------------------------------------------------------------------------
// talking to the thread

enum Cmd {
    /// Runs a closure on the thread (the live smoke test drives the host with it).
    Run(Box<dyn FnOnce(&mut Host) + Send>),
    Open(Kind),
    ToggleRec,
    StopRec,
    Cancel,
}

struct Link {
    hwnd: isize,
    starting: bool,
    queue: VecDeque<Cmd>,
}

static LINK: Mutex<Link> = Mutex::new(Link { hwnd: 0, starting: false, queue: VecDeque::new() });
/// A countdown is running: Esc cancels it (its disc takes no keys; the keyboard hook asks for the cancel).
pub static COUNTING: AtomicBool = AtomicBool::new(false);
/// `GetTickCount64` at the start of the recording in progress, 0 when none.
static REC_SINCE: AtomicU64 = AtomicU64::new(0);
static OUTCOMES: Mutex<Vec<Outcome>> = Mutex::new(Vec::new());

/// A fake desktop for the live smoke test (`--render-panel shot-live`): the next picker opens on it instead of on the real screen.
struct Stage {
    mons: Vec<Mon>,
    wins: Vec<Win>,
    frozen: Vec<Vec<u32>>,
}

static STAGE: Mutex<Option<Stage>> = Mutex::new(None);
/// The smoke test is running: its windows stay out of the focus and are not hidden from capture (the test reads them back).
static STAGED: AtomicBool = AtomicBool::new(false);

/// What came of a capture, for the bar's thread to tell the user.
pub enum Outcome {
    Shot { name: Option<String>, copied: bool, size: (u32, u32), preview: Option<String>, notify: bool },
    ShotFailed,
    Rec { path: String, secs: u64, bytes: u64, thumb: Option<String>, notify: bool },
    RecFailed(String),
}

fn send(c: Cmd) {
    let mut l = LINK.lock().unwrap_or_else(|e| e.into_inner());
    l.queue.push_back(c);
    if l.hwnd != 0 {
        // SAFETY: a message to the thread's control window; it is cleared (under this lock) before the window goes.
        unsafe { PostMessageW(l.hwnd as HWND, WM_CMD, 0, 0) };
    } else if !l.starting {
        l.starting = true;
        drop(l);
        if thread::Builder::new().name("snip".into()).spawn(thread_main).is_err() {
            LINK.lock().unwrap_or_else(|e| e.into_inner()).starting = false;
        }
    }
}

/// Opens one picker only. A running recording may coexist with a screenshot picker.
pub fn open(kind: Kind) {
    send(Cmd::Open(kind));
}

/// Win+Shift+R and the menu: stops the recording, or opens the picker for one.
pub fn toggle_rec() {
    send(Cmd::ToggleRec);
}

pub fn stop_rec() {
    send(Cmd::StopRec);
}

/// Closes the picker or the countdown.
pub fn cancel() {
    send(Cmd::Cancel);
}

/// Milliseconds the recording in progress has run, `None` when nothing is being recorded.
#[must_use]
pub fn rec_ms() -> Option<u64> {
    let at = REC_SINCE.load(Relaxed);
    // SAFETY: a plain clock read.
    (at != 0).then(|| unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() }.saturating_sub(at))
}

/// The recording's time as the bar and the control write it.
#[must_use]
pub fn rec_time() -> Option<String> {
    rec_ms().map(|ms| model::clock_text(ms / 1000))
}

pub fn recording() -> bool {
    REC_SINCE.load(Relaxed) != 0
}

/// Takes what the thread finished (the bar's thread tells the user).
pub fn outcomes() -> Vec<Outcome> {
    std::mem::take(&mut *OUTCOMES.lock().unwrap_or_else(|e| e.into_inner()))
}

fn outcome(o: Outcome) {
    OUTCOMES.lock().unwrap_or_else(|e| e.into_inner()).push(o);
    // SAFETY: a message to the bar's window.
    unsafe { PostMessageW(BAR.load(Relaxed) as HWND, SNIP, 2, 0) };
}

fn opts_file() -> PathBuf {
    appdata_file("topbar-snip.txt")
}

pub(crate) fn load_opts() -> Opts {
    std::fs::read_to_string(opts_file()).map(|t| Opts::parse(&t)).unwrap_or_default()
}

pub(crate) fn save_opts(o: &Opts) {
    if STAGED.load(Relaxed) {
        return; // the smoke test leaves the user's choices alone
    }
    let _ = std::fs::write(opts_file(), o.to_text());
}

// ---------------------------------------------------------------------------------------------------------------------
// windows

struct View {
    hwnd: HWND,
    mon: usize,
    gfx: Gfx,
    surf: Surface,
    pic: Option<Picture>,
    shown: bool,
}

/// An overlay window of one monitor, made but not shown.
unsafe fn make_window(class: &str, ex: u32, r: IRect, interactive: bool) -> Option<HWND> {
    let name = wide(class);
    let hi = GetModuleHandleW(null());
    ui::panel::register_class(hi, &name, Some(pick_proc), false);
    let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | ex | if interactive { gfx::window_ex() } else { gfx::window_ex_through() }, name.as_ptr(), null(), WS_POPUP, r.l, r.t, r.w(), r.h(), null_mut(), null_mut(), hi, null());
    if h.is_null() {
        return None;
    }
    if !STAGED.load(Relaxed) {
        SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE);
    }
    if !interactive {
        gfx::through(ui::panel::whwnd(h));
    }
    Some(h)
}

unsafe fn show(h: HWND, activate: bool) {
    SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW | if activate { 0 } else { SWP_NOACTIVATE });
}

impl View {
    fn new(m: Mon, mon: usize, class: &str, ex: u32, interactive: bool) -> Option<Self> {
        let gfx = Gfx::new(m.scale).ok()?; // before the window: a failure here must not leave a topmost window behind
        // SAFETY: window creation on this thread.
        let hwnd = unsafe { make_window(class, ex, m.rect, interactive)? };
        Some(Self { hwnd, mon, gfx, surf: Surface::composed(), pic: None, shown: false })
    }
}

impl Drop for View {
    fn drop(&mut self) {
        // SAFETY: our own window; the composition surface goes with `surf`.
        unsafe { DestroyWindow(self.hwnd) };
    }
}

struct Pick {
    snip: Snip,
    views: Vec<View>,
    frozen: Vec<Vec<u32>>,
    last_click: (u64, (i32, i32)),
    /// A capture was made: the flash plays and the picker closes by itself; input is ignored.
    busy: bool,
    hidden: bool,
    /// A window picked from the strip is being brought up (the card, and whether it was minimized): `T_RAISED` takes it.
    raising: Option<PickWin>,
}

impl Drop for Pick {
    fn drop(&mut self) {
        // SAFETY: the strip's icons are copies the picker owns; their cached bitmaps go first.
        unsafe { self.snip.strip.iter().filter(|w| w.icon != 0).for_each(|w| destroy_icon(w.icon as HICON)) };
    }
}

impl Pick {
    /// Takes no input but Esc: a capture is under way, or a countdown runs over it.
    fn locked(&self) -> bool {
        self.busy || self.snip.counting
    }
}

struct Count {
    left: model::Countdown,
    since: u64,
    then: Then,
    view: View,
}

#[derive(Clone, Copy)]
enum Then {
    Shot(IRect, bool),
    Rec(IRect),
    /// A window of the strip that is taken as itself (not cut from the screen): its frame and handle.
    Win(IRect, isize),
}

struct Rec {
    recorder: Option<rec::Recorder>,
    area: IRect,
    mon: Mon,
    last: String,
    frame: View,
    pill: View,
    mic: bool,
    thumb: Option<String>,
    notify: bool,
    since: u64,
    leaving: Option<u64>,
    level: [f32; 4],
    hot: bool,
    down: bool,
    ticks: u32,
}

struct Host {
    ctl: HWND,
    pick: Option<Pick>,
    count: Option<Count>,
    rec: Option<Rec>,
    /// A recording is being started on a thread of its own (the microphone and the first picture can take a while): the flag is
    /// set when Esc cancels it. The overlay thread stays alive meanwhile.
    starting: Option<std::sync::Arc<AtomicBool>>,
}

thread_local! {
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
    static CURSOR: Cell<usize> = const { Cell::new(0) };
}

fn with<R>(f: impl FnOnce(&mut Host) -> R) -> Option<R> {
    HOST.with(|h| h.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

fn now() -> u64 {
    ui::anim::now_ms()
}

fn thread_main() {
    // SAFETY: this thread is the overlay's: it makes its windows, runs their messages and ends when none is left.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        SetThreadDpiAwarenessContext(-4isize as _); // real pixels on every monitor, whatever its scale (#77)
        gfx::compose_windows();
        let hi = GetModuleHandleW(null());
        let name = wide("topbar_snip_ctl");
        ui::panel::register_class(hi, &name, Some(ctl_proc), false);
        let ctl = CreateWindowExW(0, name.as_ptr(), null(), 0, 0, 0, 0, 0, HWND_MESSAGE, null_mut(), hi, null());
        if ctl.is_null() {
            let mut l = LINK.lock().unwrap_or_else(|e| e.into_inner());
            l.starting = false;
            l.queue.clear();
            return;
        }
        HOST.set(Some(Host { ctl, pick: None, count: None, rec: None, starting: None }));
        {
            let mut l = LINK.lock().unwrap_or_else(|e| e.into_inner());
            l.hwnd = ctl as isize;
            l.starting = false;
        }
        drain();
        let mut m: MSG = zeroed();
        loop {
            // nothing left on screen: leave, unless a command slipped in (checked under the lock the senders take)
            if with(|h| h.idle()).unwrap_or(true) {
                let mut l = LINK.lock().unwrap_or_else(|e| e.into_inner());
                if l.queue.is_empty() {
                    l.hwnd = 0;
                    break;
                }
            }
            if GetMessageW(&mut m, null_mut(), 0, 0) <= 0 {
                break;
            }
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        HOST.set(None); // the windows go before the thread's devices do
        DestroyWindow(ctl);
    }
}

/// Runs what was asked of the thread.
fn drain() {
    loop {
        let c = LINK.lock().unwrap_or_else(|e| e.into_inner()).queue.pop_front();
        let Some(c) = c else { return };
        with(|h| unsafe { h.command(c) });
    }
}

unsafe extern "system" fn ctl_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_CMD => {
            drain();
            0
        }
        m if m == crate::pacing::FRAME => {
            if crate::pacing::received(hwnd as isize) {
                with(|h| h.frame());
            }
            0
        }
        WM_TIMER => {
            let id = wp;
            with(|h| h.timer(id));
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn cursor_pos() -> (i32, i32) {
    let mut p = POINT { x: 0, y: 0 };
    // SAFETY: a plain query into a local.
    unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

/// Clear the picker's cursor without waiting for a physical mouse move (keyboard copy never moves it).
unsafe fn reset_pick_cursor() {
    CURSOR.set(IDC_ARROW as usize);
    SetCursor(LoadCursorW(null_mut(), IDC_ARROW));
}

fn cursor_for(s: &Snip, pt: (i32, i32), hit: Hit) -> usize {
    use model::Grip;
    let c = match hit {
        Hit::Canvas => match s.opts.mode {
            Mode::Region => match s.grip_at(pt).filter(|_| s.editable()) {
                Some(Grip::Move) => IDC_SIZEALL,
                Some(Grip::N | Grip::S) => IDC_SIZENS,
                Some(Grip::E | Grip::W) => IDC_SIZEWE,
                Some(Grip::Nw | Grip::Se) => IDC_SIZENWSE,
                Some(Grip::Ne | Grip::Sw) => IDC_SIZENESW,
                None => IDC_CROSS,
            },
            Mode::Window => IDC_HAND,
            Mode::Full => IDC_ARROW,
        },
        _ => IDC_ARROW,
    };
    c as usize
}

/// The picker's overlay windows, the countdown's disc, the frame and the control share one procedure.
unsafe extern "system" fn pick_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let client = || ((lp & 0xffff) as i16 as i32, ((lp >> 16) & 0xffff) as i16 as i32);
    match msg {
        WM_ERASEBKGND => 1,
        WM_SETCURSOR => {
            let c = CURSOR.get();
            let mine = with(|h| h.pick.as_ref().is_some_and(|p| !p.locked() && !p.hidden && p.views.iter().any(|v| v.hwnd == hwnd))).unwrap_or(false);
            if mine && c != 0 {
                SetCursor(LoadCursorW(null_mut(), c as *const u16));
            } else {
                SetCursor(LoadCursorW(null_mut(), IDC_ARROW));
            }
            1
        }
        WM_MOUSEACTIVATE => {
            let pill = with(|h| h.rec.as_ref().is_some_and(|r| r.pill.hwnd == hwnd)).unwrap_or(false);
            if pill { 3 } else { 1 } // MA_NOACTIVATE for the control, MA_ACTIVATE for the picker
        }
        WM_MOUSEMOVE => {
            let is_pill = with(|h| h.rec.as_ref().is_some_and(|r| r.pill.hwnd == hwnd)).unwrap_or(false);
            if is_pill {
                let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                TrackMouseEvent(&mut tme);
                let (x, y) = client();
                with(|h| h.pill_pointer(x, y, None));
            } else {
                let p = cursor_pos();
                with(|h| h.on_move(p));
            }
            0
        }
        0x02A3 => {
            // WM_MOUSELEAVE
            with(|h| h.pill_pointer(-10_000, -10_000, None));
            0
        }
        WM_LBUTTONDOWN => {
            let is_pill = with(|h| h.rec.as_ref().is_some_and(|r| r.pill.hwnd == hwnd)).unwrap_or(false);
            if is_pill {
                SetCapture(hwnd);
                let (x, y) = client();
                with(|h| h.pill_pointer(x, y, Some(true)));
            } else {
                SetCapture(hwnd);
                let p = cursor_pos();
                with(|h| h.on_press(p));
            }
            0
        }
        WM_LBUTTONUP => {
            ReleaseCapture();
            let is_pill = with(|h| h.rec.as_ref().is_some_and(|r| r.pill.hwnd == hwnd)).unwrap_or(false);
            if is_pill {
                let (x, y) = client();
                if with(|h| h.pill_pointer(x, y, Some(false))).unwrap_or(false) {
                    stop_rec();
                }
            } else {
                with(|h| h.on_release());
            }
            0
        }
        0x020A => {
            // WM_MOUSEWHEEL
            with(|h| h.on_wheel((wp >> 16) as i16));
            0
        }
        WM_RBUTTONDOWN => {
            let mine = with(|h| h.pick.as_ref().is_some_and(|p| p.views.iter().any(|v| v.hwnd == hwnd))).unwrap_or(false);
            if mine {
                cancel();
            }
            0
        }
        WM_KEYDOWN | WM_SYSKEYDOWN if msg == WM_KEYDOWN || wp == 0x43 => {
            with(|h| h.on_key(wp as u32));
            0
        }
        WM_ACTIVATE if wp & 0xffff == 0 => {
            // another program took the focus: a picker that cannot hear Esc any more goes away
            let other = lp as HWND;
            let lost = with(|h| h.pick.as_ref().is_some_and(|p| !p.hidden && !p.busy && p.views.iter().any(|v| v.hwnd == hwnd) && p.views.iter().all(|v| v.hwnd != other))).unwrap_or(false);
            if lost {
                cancel();
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// the notifications of the outcomes (the bar's thread)

/// The bar's thread: tells the user what the capture thread finished.
pub(crate) fn tell() {
    for o in outcomes() {
        match o {
            Outcome::Shot { name, copied, size, preview, notify } => {
                if notify {
                    notify::screenshot_done(name.as_deref(), Some(size), copied, preview);
                }
            }
            Outcome::ShotFailed => notify::screenshot_failed(),
            Outcome::Rec { path, secs, bytes, thumb, notify } => {
                if notify {
                    notify::recording_saved(&path, secs, bytes, thumb);
                }
            }
            Outcome::RecFailed(e) => notify::recording_failed(&e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crop_takes_the_rows_and_columns_asked_for() {
        let px: Vec<u32> = (0..8 * 6).collect();
        let (c, w, h) = crop(&px, IRect::new(0, 0, 8, 6), IRect::new(2, 1, 5, 4));
        assert_eq!((w, h, c.len()), (3, 3, 9));
        assert_eq!((c[0], c[2], c[8]), (8 + 2, 8 + 4, 3 * 8 + 4));
        // a monitor that is not at the origin: the crop is in desktop coordinates
        let (c, _, _) = crop(&px, IRect::new(-8, 0, 0, 6), IRect::new(-6, 2, -4, 3));
        assert_eq!(c, vec![2 * 8 + 2, 2 * 8 + 3]);
    }

    /// Two windows stacked far off the screen (nobody sees them): the one underneath makes its own picture, not the one on top of it.
    #[test]
    fn a_covered_window_makes_its_own_picture() {
        // SAFETY: two windows of the test's thread, made and destroyed here.
        unsafe {
            let make = |style: u32| CreateWindowExW(WS_EX_TOOLWINDOW, wide("STATIC").as_ptr(), wide("cover-test").as_ptr(), WS_POPUP | WS_VISIBLE | style, -20000, -20000, 120, 80, null_mut(), null_mut(), GetModuleHandleW(null()), null());
            let (under, over) = (make(0x6), make(0x4)); // SS_WHITERECT (the window colour), SS_BLACKRECT: the second is on top
            assert!(!under.is_null() && !over.is_null());
            let a = print_window(under as isize);
            DestroyWindow(over);
            DestroyWindow(under);
            let (a, aw, ah) = a.expect("the covered window draws itself");
            assert_eq!((aw, ah), (120, 80));
            assert_eq!(a[(ah / 2 * aw + aw / 2) as usize], 0xffff_ffff, "the window underneath is white, whatever is on top of it");
            // a window that is gone, or minimized, has no picture to make
            assert!(print_window(under as isize).is_none());
        }
    }
}
