//! The bar of the Obsidian mockup: one layout table per frame (what is where), the motion state of every element, and the
//! painter. Drawing, hit-testing and the positions of tooltips and popups all read the same `Layout`, and none of it touches
//! the program's globals: `frame.rs` hands in a `View` (what the bar shows) and a `Live` (pointer and open panels).
//!
//! Everything is in DIPs, the mockup's CSS pixels; `Bar::frame` turns the result into device pixels for the two windows
//! (the bar, and under it the shadow of the floating styles).

use std::collections::HashMap;

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::HICON;
use winrust_common::style::{self, Side, Style};

use super::anim::{self, CubicBezier, EASE, SNAP, SPRING, Transition};
use super::gfx::{self, Align, Canvas, Font, Gfx, Rect, Rgba, Rgn, Surface};
use super::icons;

mod painter;
use painter::*;

/// Hit-test results and motion keys. App buttons are `>= 1` (their index in the button list, Start is 0); the tray's chevron
/// and its icons are `TAPP + slot`.
pub mod keys {
    pub const NONE: i32 = -1;
    pub const SEARCH: i32 = -10;
    pub const TASKVIEW: i32 = -14;
    pub const CLOCK: i32 = -4;
    pub const LANG: i32 = -6;
    pub const WIFI_I: i32 = -7;
    pub const VOL_I: i32 = -8;
    pub const BAT_I: i32 = -9;
    pub const TAPP: i32 = -1000;
    pub const SHOWDESK: i32 = -13;
    pub const GEAR: i32 = -12;
    pub const POW_R: i32 = -15;
    pub const POW_S: i32 = -16;
    /// The red button of a recording in progress, before the clock.
    pub const REC_I: i32 = -17;
    /// The alarms pill, before the clock (and the recording button).
    pub const ALARM_I: i32 = -18;
    /// The one quick-settings button around Wi-Fi, volume and battery.
    pub const SYS_GRP: i32 = -11;
    /// The two segments of the load capsule: the processor's and the memory's.
    pub const MON_CPU: i32 = -20;
    pub const MON_RAM: i32 = -21;
    /// A lighter bar's own arrow and the tray icons chosen for it: `TAPP2 + slot`, like `TAPP`.
    pub const TAPP2: i32 = -2000;
}
use keys::*;

const BAR_KEY: i32 = -5000;
/// Room above a bottom bar for the icons that jump out of it on hover.
const HEAD: f32 = 14.0;

// ---------------------------------------------------------------------------------------------------------------------
// shape of the bar for a style, size and side

/// The numbers a theme and a size decide (spec section 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub thick: f32,
    pub inset: f32,
    pub radius: f32,
    pub dock: bool,
    pub vert: bool,
    pub left: bool,
}

#[must_use]
pub fn shape(style: Style, side: Side, size: u8) -> Shape {
    let s = usize::from(size).min(2);
    let (thick, inset, radius) = match style {
        Style::Classic => ([46.0, 54.0, 62.0][s], 0.0, 0.0),
        Style::Floating => ([46.0, 54.0, 62.0][s], 8.0, 16.0),
        Style::Dock => ([56.0, 64.0, 72.0][s], 10.0, 22.0),
    };
    Shape { thick, inset, radius, dock: style == Style::Dock, vert: side != Side::Bottom, left: side == Side::Left }
}

impl Shape {
    /// Thickness plus the gap to the screen edge: the mockup's `barOuter`, popups stand 12 px beyond it.
    #[must_use]
    pub fn outer(&self) -> f32 {
        self.thick + self.inset
    }

    /// What the bar reserves from the work area: the bar and its gap to the screen edge, so maximized windows end above it
    /// (the dock too, like macOS's: windows must not slide under it). Auto-hide reserves nothing (see `place`).
    #[must_use]
    pub fn reserve(&self) -> f32 {
        self.outer()
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// input: what is shown and what the pointer does

/// What the network button draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Net {
    Wifi(i32),
    NoInternet(i32),
    Cable,
    Offline,
}

/// One app button (Start excluded).
#[derive(Clone, Debug)]
pub struct AppView {
    pub icon: HICON,
    pub wins: usize,
    pub active: bool,
    pub flash: bool,
    /// Colour of the window indicators.
    pub color: Rgba,
}

/// One segment of the load capsule (`.mon`): the processor's or the memory's.
#[derive(Clone, Debug, PartialEq)]
pub struct MonSeg {
    /// `MON_CPU` or `MON_RAM`.
    pub key: i32,
    /// The load now, 0..100.
    pub pct: i32,
    /// The last minute as twelve bars, oldest first, each 0..1 of the graph's height.
    pub bars: [f32; 12],
}

/// The sizes of the load capsule for a bar size (the mockup's `.monwrap`, `.mz0`, `.mz2`): the capsule's height, the ring, the
/// graph, the fixed text column, the number's and the label's type, and the gap between the parts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MonDim {
    pub h: f32,
    pub ring: f32,
    pub graph: (f32, f32),
    pub text: f32,
    pub num: f32,
    pub label: f32,
    pub gap: f32,
}

#[must_use]
pub const fn mon_dim(size: u8) -> MonDim {
    match size {
        0 => MonDim { h: 32.0, ring: 18.0, graph: (32.0, 17.0), text: 28.0, num: 11.5, label: 9.0, gap: 7.0 },
        1 => MonDim { h: 36.0, ring: 22.0, graph: (38.0, 20.0), text: 31.0, num: 12.5, label: 9.5, gap: 8.0 },
        _ => MonDim { h: 42.0, ring: 26.0, graph: (46.0, 24.0), text: 36.0, num: 14.5, label: 10.5, gap: 10.0 },
    }
}

impl MonDim {
    /// The two lines of the text column (`line-height: 1.1`, 1 px apart).
    #[must_use]
    pub fn text_h(&self) -> f32 {
        (self.num + self.label) * 1.1 + 1.0
    }

    /// A segment along a horizontal bar: `padding: 0 (gap + 2) 0 (gap - 1)`, the ring or the graph, the gap, the text column.
    #[must_use]
    pub fn seg_w(&self, graph: bool) -> f32 {
        3.0 * self.gap + 1.0 + if graph { self.graph.0 } else { self.ring } + self.text
    }

    /// A segment along a vertical bar: `padding: 7px 0 6px`, the ring, 3 px, the text column.
    #[must_use]
    pub fn seg_h(&self) -> f32 {
        7.0 + self.ring + 3.0 + self.text_h() + 6.0
    }
}

/// From 85 % a segment is under high load: it turns amber.
pub const MON_HOT: i32 = 85;

/// How far from the bar the load card stands: 14 px from its segment (`.mtip`), and the segment lies inside the bar.
#[must_use]
pub fn mon_tip_gap(sh: &Shape, size: u8) -> f32 {
    let inside = if sh.vert { 6.0 } else { (sh.thick - (mon_dim(size).h - 4.0)) / 2.0 };
    (14.0 - inside).max(3.0)
}

/// What the alarms pill says (the design's `alpill`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PillState {
    /// No alarm is on: a dim bell.
    Off,
    /// An alarm is on, but not within a day: the bell alone.
    Idle,
    /// The next alarm within a day: its time.
    Next,
    /// A timer runs: its countdown on an accent wash.
    Run,
    /// Something rings: the pill pulses.
    Ring,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlarmPill {
    pub state: PillState,
    /// A timer's (the stopwatch glyph) rather than an alarm's (the alarm clock).
    pub timer: bool,
    pub text: String,
}

/// Everything the bar shows.
#[derive(Clone, Debug)]
pub struct View {
    pub style: Style,
    pub side: Side,
    pub size: u8,
    pub align_left: bool,
    /// Start stands at the far end of the bar, before the gear, instead of among the app buttons (#181).
    pub start_left: bool,
    /// Visibility of gear, search, Task view, input language, restart and shutdown.
    pub buttons: [bool; 6],
    /// The size of the app icons, in dips (the "App icons" row); 0: the design's own, 30 and the dock's 40.
    pub icon: u8,
    /// The monitor the bar stands on, in DIPs.
    pub screen: (f32, f32),
    /// The whole bar (the main one, or an other bar set to be "the same"): with the settings gear, the tray, the language, quick
    /// settings, the power buttons and the recording button. Without it the bar holds Start, search, Task view, the app buttons and
    /// the clock, like Windows 11's bars on the other monitors.
    pub full: bool,
    /// Bar opacity, 0..1.
    pub op: f32,
    pub apps: Vec<AppView>,
    /// Tray icons kept on the bar.
    pub tray: Vec<HICON>,
    /// Battery percent and whether it is charging.
    pub battery: Option<(i32, bool)>,
    /// Windows' animation effects are on: what moves by itself for hours (the bars of a charging battery) may.
    pub effects: bool,
    /// Volume percent and muted.
    pub vol: (i32, bool),
    pub net: Net,
    pub lang: String,
    pub time: String,
    pub date: String,
    /// Unread notifications to count on the clock (0: no badge: none, or Do not disturb, or the centre is open).
    pub unread: usize,
    /// Do not disturb is on: the clock wears a little moon.
    pub dnd: bool,
    /// The time of the recording in progress (`0:24`): a red button with it stands before the clock.
    pub rec: Option<String>,
    /// The alarms pill before the clock (the whole bar only; `None`: the settings hide it).
    pub alarm: Option<AlarmPill>,
    /// The windows are away because of the show-desktop button: it is lit, and the next press brings them back.
    pub desk_on: bool,
    /// The load capsule before the tray's arrow: the processor's segment, the memory's, both or none (the main bar only).
    pub mon: Vec<MonSeg>,
    /// The segments draw the last minute as bars instead of the ring (a vertical bar always draws the ring).
    pub mon_graph: bool,
    /// A lighter bar shows the tray icons chosen for the other monitors (`tray`) and an arrow before its clock.
    pub tray2: bool,
    /// Which of `tray` are blinking (a lighter bar's: the icon flickers on a glow); shorter than `tray` = the rest are not.
    pub blink: Vec<bool>,
}

/// The pointer and the panels that are open.
#[derive(Clone, Copy, Debug, Default)]
pub struct Live {
    pub now: u64,
    pub hot: i32,
    pub press: i32,
    pub gear: bool,
    pub start: bool,
    pub search: bool,
    pub qs: bool,
    pub cal: bool,
    /// The alarms panel is open (the pill is lit).
    pub alarm: bool,
    pub lang: bool,
    pub tray: bool,
    /// Task view is open.
    pub task: bool,
    /// The app button whose jump list is open (`.app.ctxa`).
    pub jump: Option<i32>,
    /// The bar is slid away (auto-hide, a fullscreen window).
    pub hidden: bool,
    /// A pinned app button is being dragged to another place: the key of the slot it holds now (the list is reordered as it
    /// goes) and where its middle is along the bar, in window-local DIPs. It is drawn there, lifted, the slot is marked
    /// and the rest of the bar steps back.
    pub drag: Option<(i32, f32)>,
}

// ---------------------------------------------------------------------------------------------------------------------
// layout

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Gear,
    Search,
    TaskView,
    Start,
    App,
    Chevron,
    Tray,
    /// A segment of the load capsule.
    Mon,
    Lang,
    Qs,
    Restart,
    Power,
    /// The recording button (`recbar`): a pulsing dot and the time; it stops the recording.
    Rec,
    /// The alarms pill (`alpill`).
    Alarm,
    Clock,
    /// The sliver at the far end (show the desktop): a glow from the edge and a pill; hovering it peeks at the desktop.
    ShowDesk,
}

/// One clickable element, in window-local DIPs.
#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub key: i32,
    pub kind: Kind,
    pub rect: Rect,
    pub idx: usize,
}

/// A separator: a 1 px line, solid or fading out at its ends (`edge` is the fade length, 0 = solid).
#[derive(Clone, Copy, Debug)]
pub struct Line {
    pub rect: Rect,
    pub vertical: bool,
    pub alpha: f32,
    pub edge: f32,
}

/// The table of one frame.
#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub items: Vec<Item>,
    pub lines: Vec<Line>,
    /// Window-local rectangle of the bar itself.
    pub bar: Rect,
    /// Centres of the three icons inside the quick settings button (Wi-Fi, volume, battery), with their keys.
    pub qs: Vec<(i32, f32, f32)>,
}

const FONT_LANG: Font = Font::new(12.0, 600).tracking(0.03);
// the clock is `font-variant-numeric: tabular-nums` in the mockup
const FONT_TIME: Font = Font::new(13.0, 600).tabular();
const FONT_TIME_DOCK: Font = Font::new(14.0, 600).tabular();
const FONT_DATE: Font = Font::new(12.0, 400).tabular();
const FONT_REC: Font = Font::new(12.0, 600).tabular();
const FONT_PILL: Font = Font::new(12.5, 600).tabular();
const FONT_LANG_V: Font = Font::new(11.0, 600).tracking(0.03);
const FONT_STACK: Font = Font::new(15.0, 600).tracking(0.01).tabular();

/// A box of a flex row (or column): its length along the bar, across it, and the margins before and after.
struct Cell {
    kind: Option<Kind>,
    key: i32,
    idx: usize,
    main: f32,
    cross: f32,
    mb: f32,
    ma: f32,
    /// A separator: (alpha, fade edge).
    line: Option<(f32, f32)>,
}

impl Cell {
    fn btn(kind: Kind, key: i32, idx: usize, main: f32, cross: f32) -> Self {
        Self { kind: Some(kind), key, idx, main, cross, mb: 0.0, ma: 0.0, line: None }
    }

    fn sep(cross: f32, mb: f32, ma: f32, alpha: f32, edge: f32) -> Self {
        Self { kind: None, key: NONE, idx: 0, main: 1.0, cross, mb, ma, line: Some((alpha, edge)) }
    }

    fn len(&self) -> f32 {
        self.mb + self.main + self.ma
    }
}

fn group_len(g: &[Cell], gap: f32) -> f32 {
    g.iter().map(Cell::len).sum::<f32>() + gap * g.len().saturating_sub(1) as f32
}

/// Start stands before the gear, not among the app buttons (a dock keeps everything together in its pill).
fn start_left(v: &View, dock: bool) -> bool {
    v.start_left && !dock
}

/// The cells of the centre group that come before the app buttons: search, Task view, Start (unless it stands at the end) and
/// the separator.
fn mid_head(v: &View, dock: bool) -> usize {
    usize::from(v.buttons[1]) + usize::from(v.buttons[2]) + if start_left(v, dock) { 1 } else { 2 }
}

/// The three groups of the bar (settings, centre, right), as flex boxes along its length.
fn groups(g: &mut Gfx, v: &View, sh: &Shape, app_main: Option<f32>, clock_extra: f32) -> [Vec<Cell>; 3] {
    let (vert, dock) = (sh.vert, sh.dock);
    let bw = sh.thick - 8.0; // a vertical bar's buttons are the bar less 4 px each side
    let app_w = if dock { 52.0 } else { 42.0 };
    // (main, cross) of a button in a horizontal bar; vertical bars swap to (cross, main) below
    let b = |kind, key, idx, w: f32, h: f32, vh: f32| {
        if vert { Cell::btn(kind, key, idx, vh, bw) } else { Cell::btn(kind, key, idx, w, h) }
    };
    let mut left = Vec::new();
    if start_left(v, dock) {
        left.push(b(Kind::Start, 0, 0, 42.0, 42.0, 36.0));
    }
    if v.full && v.buttons[0] {
        left.push(b(Kind::Gear, GEAR, 0, 40.0, 40.0, 36.0));
        if dock {
            left.push(Cell::sep(28.0, 8.0, 6.0, 0.22, 0.3));
        }
    }

    let mut mid = Vec::new();
    if v.buttons[1] { mid.push(b(Kind::Search, SEARCH, 0, 42.0, 42.0, 36.0)); }
    if v.buttons[2] { mid.push(b(Kind::TaskView, TASKVIEW, 0, 42.0, 42.0, 36.0)); }
    if !start_left(v, dock) {
        mid.push(b(Kind::Start, 0, 0, 42.0, 42.0, 36.0));
    }
    mid.push(if vert { Cell::sep(24.0, 4.0, 4.0, 0.22, 0.25) } else { Cell::sep(22.0, 6.0, 6.0, 0.12, 0.0) });
    for i in 0..v.apps.len() {
        let key = i as i32 + 1;
        mid.push(if vert {
            Cell::btn(Kind::App, key, i, app_main.unwrap_or(if dock { 44.0 } else { 38.0 }), if dock { app_w } else { bw })
        } else {
            Cell::btn(Kind::App, key, i, app_main.unwrap_or(app_w), if dock { 56.0 } else { 42.0 })
        });
    }

    let lang_w = g.measure(&v.lang, if vert { FONT_LANG_V } else { FONT_LANG });
    let n_qs = 2 + usize::from(v.battery.is_some());
    let rsep = || {
        if vert {
            Cell::sep(24.0, 4.0, 4.0, 0.22, 0.25)
        } else if dock {
            Cell::sep(20.0, 3.0, 3.0, 0.24, 0.3)
        } else {
            Cell::sep(24.0, 6.0, 6.0, 0.24, 0.3)
        }
    };
    let mut right = Vec::new();
    if !v.mon.is_empty() {
        // `.monwrap`: 2 px of padding around the segments, 5 px between them (the group's own gap is part of both)
        let (d, gap) = (mon_dim(v.size), if dock { 0.0 } else { 2.0 });
        for (i, seg) in v.mon.iter().enumerate() {
            let mut cell = if vert { Cell::btn(Kind::Mon, seg.key, i, d.seg_h(), bw - 4.0) } else { Cell::btn(Kind::Mon, seg.key, i, d.seg_w(v.mon_graph), d.h - 4.0) };
            cell.mb = if i == 0 { 2.0 } else { 5.0 - gap };
            cell.ma = if i + 1 == v.mon.len() { 2.0 } else { 0.0 };
            right.push(cell);
        }
        right.push(rsep());
    }
    if !v.full && v.tray2 {
        // a lighter bar with the other monitors' tray: the chosen icons (`.ti`, 34 wide), the arrow, a rule, then the clock
        for i in 0..v.tray.len() {
            right.push(b(Kind::Tray, TAPP2 + i as i32 + 1, i, 34.0, 40.0, 36.0));
        }
        right.push(b(Kind::Chevron, TAPP2, 0, 32.0, 40.0, 36.0));
        right.push(rsep());
    }
    if v.full {
        right.push(b(Kind::Chevron, TAPP, 0, 32.0, 40.0, 36.0));
        for i in 0..v.tray.len() {
            right.push(b(Kind::Tray, TAPP + i as i32 + 1, i, 32.0, 40.0, 36.0));
        }
        if v.buttons[3] { right.push(b(Kind::Lang, LANG, 0, (lang_w + 20.0).max(46.0), 40.0, 36.0)); }
        right.push(rsep());
        let qs_len = 24.0 + 18.0 * n_qs as f32 + 12.0 * (n_qs - 1) as f32;
        right.push(b(Kind::Qs, SYS_GRP, 0, qs_len, 40.0, 16.0 + 18.0 * n_qs as f32 + 8.0 * (n_qs - 1) as f32));
        if v.buttons[4] || v.buttons[5] { right.push(rsep()); }
        if v.buttons[4] { right.push(b(Kind::Restart, POW_R, 0, 38.0, 40.0, 36.0)); }
        if v.buttons[5] { right.push(b(Kind::Power, POW_S, 0, 38.0, 40.0, 36.0)); }
        right.push(rsep());
    }
    if let Some(a) = v.alarm.as_ref().filter(|_| v.full) {
        // `alpill`: 32 high, `padding: 0 11px 0 9px` around a 15 px glyph, 6 px and the text; 8 px each side without text (and
        // always beside a side bar, which shows no text); 6 px before what follows
        let w = if a.text.is_empty() { 32.0 } else { 9.0 + 18.0 + 6.0 + g.measure(&a.text, FONT_PILL) + 11.0 };
        let mut cell = if vert { Cell::btn(Kind::Alarm, ALARM_I, 0, 32.0, bw) } else { Cell::btn(Kind::Alarm, ALARM_I, 0, w, 32.0) };
        cell.ma = 6.0;
        right.push(cell);
    }
    if let Some(t) = v.rec.as_ref().filter(|_| v.full) {
        // `recbar`: 30 high, `padding: 0 10px 0 9px`, an 8 px dot, 7 px gap, 6 px before the clock
        let w = 9.0 + 8.0 + 7.0 + g.measure(t, FONT_REC) + 10.0;
        let mut cell = if vert { Cell::btn(Kind::Rec, REC_I, 0, 30.0, bw) } else { Cell::btn(Kind::Rec, REC_I, 0, w, 30.0) };
        cell.ma = 6.0;
        right.push(cell);
    }
    let (clock_w, clock_h) = if dock {
        (g.measure(&v.time, FONT_TIME_DOCK) + 20.0 + clock_extra, 44.0)
    } else {
        (g.measure(&v.time, FONT_TIME).max(g.measure(&v.date, FONT_DATE)) + 20.0 + clock_extra, 44.0)
    };
    right.push(b(Kind::Clock, CLOCK, 0, clock_w, clock_h, 16.0 + 2.0 * 16.0));
    // the show-desktop button (`.shd`): the bar's whole height and 20 wide, `margin: 0 -10px 0 2px` so that it reaches into the
    // bar's end padding; a vertical bar's is the bar's whole width and 18 high at the bottom, `margin: 4px 0 -2px`
    let mut shd = if vert { Cell::btn(Kind::ShowDesk, SHOWDESK, 0, 18.0, sh.thick) } else { Cell::btn(Kind::ShowDesk, SHOWDESK, 0, 20.0, sh.thick) };
    (shd.mb, shd.ma) = if vert { (4.0, -2.0) } else { (2.0, -10.0) };
    right.push(shd);
    [left, mid, right]
}

/// Lays the bar out for `thick` (the animated thickness) on a screen of `v.screen` DIPs; `bar_len` is the length of the bar
/// along its edge (`None`: as long as its content, the dock).
#[must_use]
pub fn layout(g: &mut Gfx, v: &View, sh: &Shape, thick: f32, bar_len: Option<f32>, clock_extra: f32) -> Layout {
    let sh = Shape { thick, ..*sh };
    let (vert, dock) = (sh.vert, sh.dock);
    let (gap_mid, gap_right) = (if vert { 2.0 } else { 4.0 }, if dock { 0.0 } else { 2.0 });
    let gap_left = if vert { 2.0 } else { 0.0 };
    let mut gs = groups(g, v, &sh, None, clock_extra);
    let (mut l1, mut l2, mut l3) = (group_len(&gs[0], gap_left), group_len(&gs[1], gap_mid), group_len(&gs[2], gap_right));
    // too long for the bar: the app buttons give way, first by shrinking, then (nothing to scroll to yet: ponytail, an overflow
    // menu would be the way) the last ones are left off, so that nothing overlaps the right group or leaves the screen. The dock
    // is as long as its content, so its limit is the screen.
    let pad = if dock { 8.0 } else { 10.0 };
    let n = v.apps.len();
    let room = match bar_len {
        Some(len) => len - 2.0 * pad - l1 - l3 - if !vert && v.align_left && l1 > 0.0 { 12.0 } else { 0.0 },
        None if (if vert { v.screen.1 } else { v.screen.0 }) > 0.0 => (if vert { v.screen.1 } else { v.screen.0 }) - 2.0 * pad - l1 - l3 - 40.0, // 40: the dock's own spacers, and some air
        None => f32::INFINITY,
    };
    if n > 0 && l2 > room {
        let head = mid_head(v, dock);
        let cur = gs[1][head].main;
        let shrink = ((l2 - room) / n as f32).ceil();
        gs = groups(g, v, &sh, Some((cur - shrink).max(20.0)), clock_extra);
        (l1, l2, l3) = (group_len(&gs[0], gap_left), group_len(&gs[1], gap_mid), group_len(&gs[2], gap_right));
        while l2 > room && gs[1].len() > head {
            gs[1].pop();
            l2 = group_len(&gs[1], gap_mid);
        }
    }

    // starts of the three groups along the bar, and the length of the bar
    let (p1, p2, p3, len) = if dock {
        if vert {
            let (p1, p2) = (pad, pad + l1);
            let p3 = p2 + l2 + 6.0 + 8.0;
            (p1, p2, p3, p3 + l3 + pad)
        } else {
            let p2 = pad + if l1 > 0.0 { l1 + 2.0 } else { 0.0 };
            let p3 = p2 + l2 + 2.0 + 6.0 + 8.0;
            (pad, p2, p3, p3 + l3 + pad)
        }
    } else {
        let total = bar_len.unwrap_or(1000.0);
        if vert {
            let free = (total - 2.0 * pad - l1 - l2 - l3).max(0.0);
            (pad, pad + l1 + free / 2.0, total - pad - l3, total)
        } else {
            let inner = total - 2.0 * pad;
            let c1 = if v.align_left {
                if l1 > 0.0 { l1 + 12.0 } else { 0.0 }
            } else {
                ((inner - l2) / 2.0).min(inner - l2 - l3).max(l1)
            };
            (pad, pad + c1, total - pad - l3, total)
        }
    };

    let mut lay = Layout::default();
    let place = |lay: &mut Layout, cells: &[Cell], start: f32, gap: f32| {
        let mut pos = start;
        for c in cells {
            pos += c.mb;
            let off = (thick - c.cross) / 2.0;
            let r = if vert { Rect::new(off, pos, c.cross, c.main) } else { Rect::new(pos, off, c.main, c.cross) };
            if let Some((alpha, edge)) = c.line {
                lay.lines.push(Line { rect: r, vertical: !vert, alpha, edge });
            } else if let Some(kind) = c.kind {
                lay.items.push(Item { key: c.key, kind, rect: r, idx: c.idx });
            }
            pos += c.main + c.ma + gap;
        }
    };
    place(&mut lay, &gs[0], p1, gap_left);
    place(&mut lay, &gs[1], p2, gap_mid);
    place(&mut lay, &gs[2], p3, gap_right);

    // the QS icons: centres along the button
    if let Some(q) = lay.items.iter().find(|i| i.kind == Kind::Qs).copied() {
        let n = 2 + usize::from(v.battery.is_some());
        for (k, key) in [WIFI_I, VOL_I, BAT_I].into_iter().take(n).enumerate() {
            let step = 18.0 + if vert { 8.0 } else { 12.0 };
            let (cx, cy) = if vert {
                (q.rect.cx(), q.rect.y + 8.0 + 9.0 + step * k as f32)
            } else {
                (q.rect.x + 12.0 + 9.0 + step * k as f32, q.rect.cy())
            };
            lay.qs.push((key, cx, cy));
        }
    }
    // dock: the right group has a line on its near side
    if dock {
        if vert {
            lay.lines.push(Line { rect: Rect::new(4.0, p3 - 8.0, thick - 8.0, 1.0), vertical: false, alpha: 0.12, edge: 0.0 });
        } else {
            lay.lines.push(Line { rect: Rect::new(p3 - 8.0, (thick - 44.0) / 2.0, 1.0, 44.0), vertical: true, alpha: 0.12, edge: 0.0 });
        }
    }
    lay.bar = if vert { Rect::new(0.0, 0.0, thick, len) } else { Rect::new(0.0, 0.0, len, thick) };
    lay
}

impl Layout {
    /// The element under a window-local point; the quick settings button answers with the icon under the point.
    #[must_use]
    pub fn hit(&self, x: f32, y: f32) -> i32 {
        for it in &self.items {
            if !it.rect.contains(x, y) {
                continue;
            }
            if it.kind == Kind::Qs {
                let vert = it.rect.h > it.rect.w;
                let d = |c: &(i32, f32, f32)| if vert { (c.2 - y).abs() } else { (c.1 - x).abs() };
                return self.qs.iter().min_by(|a, b| d(a).total_cmp(&d(b))).map_or(SYS_GRP, |c| c.0);
            }
            return it.key;
        }
        NONE
    }

    /// The rectangle of an element (the quick settings icons answer with their button).
    #[must_use]
    pub fn rect_of(&self, key: i32) -> Option<Rect> {
        let key = if matches!(key, WIFI_I | VOL_I | BAT_I) { SYS_GRP } else { key };
        self.items.iter().find(|i| i.key == key).map(|i| i.rect)
    }

    /// The centre of an element along the bar, for its tooltip and menus; quick settings icons have their own.
    #[must_use]
    pub fn center_of(&self, key: i32) -> Option<(f32, f32)> {
        if let Some(c) = self.qs.iter().find(|c| c.0 == key) {
            return Some((c.1, c.2));
        }
        self.rect_of(key).map(|r| (r.cx(), r.cy()))
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// motion

const BG: u8 = 0;
const LIFT: u8 = 3;
const ZOOM: u8 = 4;
const DROP: u8 = 5;
const TURN: u8 = 6;
const SQ: u8 = 7;
const LANG_IN: u8 = 8;
/// The room the clock makes for its badge (`padding .25s`), and how far the badge's `badgeIn` has run.
const EXTRA: u8 = 9;
const BADGE: u8 = 10;
/// The show-desktop button: how lit its pill is (hover), whether it is on, and the pill's length (BG is its glow).
const SHD_HOV: u8 = 11;
const SHD_ON: u8 = 12;
const SHD_PILL: u8 = 13;
/// A dragged app button: how far (DIPs along the bar) a button is drawn from its slot, how far it is lifted as the carried
/// one, and how marked its slot is as the place the carried one will land in.
const SLIDE: u8 = 14;
const CARRY: u8 = 15;
const MARK: u8 = 16;
/// A segment of the load capsule: where its arc has got to (percent; `.7s`), and the first of its twelve bars (`.5s` each).
const ARC: u8 = 17;
const BAR0: u8 = 20;
/// What the badge takes: 18 wide and 6 of air (the padding goes from 10 to 34).
const BADGE_ROOM: f32 = 24.0;
// bar-level properties
const APPEAR: u8 = 0;
const HIDE: u8 = 1;
const THICK: u8 = 2;
const INSET: u8 = 3;
const RADIUS: u8 = 4;
const OP: u8 = 5;
const EDGE: u8 = 6;
const RING: u8 = 7;
const SHADOW: u8 = 8;
/// How far the bar has stepped back behind a dragged app button (0 at rest, 1 dimmed).
const DIM: u8 = 9;
/// What is left of the brightness of everything but the dragged button.
const DIMMED: f32 = 0.5;

/// The transitions of every element, by (key, property).
#[derive(Default)]
struct Motion {
    t: HashMap<(i32, u8), Transition>,
    mode: Option<style::Anim>,
}

impl Motion {
    /// Retargets a property like a CSS transition (a first sight settles at once). `dur` is in milliseconds.
    fn go(&mut self, key: i32, prop: u8, to: f32, now: u64, dur: u32, ease: CubicBezier) {
        let (dur, delay) = anim::timing(self.mode.unwrap_or(style::Anim::Full), dur, 0);
        self.t.entry((key, prop)).or_insert_with(|| Transition::new(to)).set(to, now, dur, delay, ease);
    }

    fn val(&self, key: i32, prop: u8, now: u64) -> f32 {
        self.t.get(&(key, prop)).map_or(0.0, |t| t.value(now))
    }

    fn snap(&mut self, key: i32, prop: u8, to: f32) {
        self.t.entry((key, prop)).or_insert_with(|| Transition::new(to)).snap(to);
    }

    fn running(&self, now: u64) -> bool {
        self.t.values().any(|t| t.running(now))
    }

    /// The theme is changing the bar's own shape (thickness, gap, corner, edge, ring): its click region would lag behind it.
    fn morphing(&self, now: u64) -> bool {
        [THICK, INSET, RADIUS, EDGE, RING].into_iter().any(|p| self.t.get(&(BAR_KEY, p)).is_some_and(|t| t.running(now)))
    }
}

/// The middle of a rectangle along the bar.
fn along(r: Rect, vert: bool) -> f32 {
    if vert { r.cy() } else { r.cx() }
}

/// How far from its slot an app button is drawn, along the bar: the carried one is where the pointer has it (never beyond
/// the first and the last app button: the rest of the bar is no place for it), the others where their glide has got to.
fn app_shift(lay: &Layout, m: &Motion, live: &Live, it: &Item, vert: bool) -> f32 {
    match live.drag {
        Some((key, pos)) if key == it.key => {
            let mids = lay.items.iter().filter(|i| i.kind == Kind::App).map(|i| along(i.rect, vert));
            let (lo, hi) = mids.fold((f32::MAX, f32::MIN), |(lo, hi), c| (lo.min(c), hi.max(c)));
            pos.clamp(lo, hi.max(lo)) - along(it.rect, vert)
        }
        _ => m.val(it.key, SLIDE, live.now),
    }
}

/// The x ranges (window-local DIPs) above the app buttons whose icon is out of its rest place (lifted, zoomed, or casting its
/// shadow): they jump up into the strip above a bottom bar, and that strip catches the mouse only over them. A column is the
/// button and 10 DIPs each side (the zoomed icon and its shadow reach that far); touching columns are one.
fn lifted_columns(lay: &Layout, m: &Motion, now: u64) -> Vec<(f32, f32)> {
    let mut cols: Vec<(f32, f32)> = lay
        .items
        .iter()
        .filter(|it| it.kind == Kind::App)
        .filter(|it| {
            let zoom = m.val(it.key, ZOOM, now);
            m.val(it.key, LIFT, now).abs() > 0.01 || (zoom != 0.0 && (zoom - 1.0).abs() > 0.001) || m.val(it.key, DROP, now) > 0.001
        })
        .map(|it| (it.rect.x - 10.0, it.rect.x + it.rect.w + 10.0))
        .collect();
    cols.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged: Vec<(f32, f32)> = Vec::new();
    for c in cols {
        match merged.last_mut() {
            Some(last) if c.0 <= last.1 => last.1 = last.1.max(c.1),
            _ => merged.push(c),
        }
    }
    merged
}

/// The click region of the bar window, device pixels in window coordinates: the bar (`(left, top, width, height)`, corners of
/// `radius`) and, above it, a column of the strip's height (`head`) for each x range in `lifted`.
fn bar_region(bar: (i32, i32, i32, i32), radius: i32, head: i32, lifted: &[(i32, i32)]) -> Vec<Rgn> {
    let mut parts = vec![Rgn { x: bar.0, y: bar.1, w: bar.2, h: bar.3, r: radius }];
    if head > 0 {
        parts.extend(lifted.iter().filter_map(|&(x0, x1)| {
            let (x0, x1) = (x0.max(bar.0), x1.min(bar.0 + bar.2));
            (x1 > x0).then_some(Rgn { x: x0, y: 0, w: x1 - x0, h: head, r: 0 })
        }));
    }
    parts
}

// ---------------------------------------------------------------------------------------------------------------------
// the bar

/// Where the frame went, in device pixels, for the caller to present.
#[derive(Clone, Copy, Debug, Default)]
pub struct Placement {
    /// The bar window (it includes the strip above a bottom bar).
    pub win: (i32, i32, i32, i32),
    /// The bar itself (left, top, width, height), in screen px.
    pub bar: (i32, i32, i32, i32),
    /// The same where it rests, without the entry and hide slides.
    pub rest: (i32, i32, i32, i32),
    pub alpha: u8,
    pub shadow: Option<(i32, i32, i32, i32)>,
    pub shadow_alpha: u8,
    /// Fully slid away: the windows can be hidden.
    pub gone: bool,
    /// Another frame is needed (something is moving).
    pub busy: bool,
    /// Something on the bar pulses by itself (a segment under high load, a blinking tray icon): a frame is wanted every 100 ms.
    pub pulse: bool,
    /// The battery charges and its bars are shown: a frame is wanted at each step of theirs (`CHARGE_STEP_MS`), and no other.
    pub steps: bool,
}

/// A charging battery fills bar by bar: one more every step, from none to all four, then over again (after upstream #421).
pub const CHARGE_STEP_MS: u64 = 400;
const CHARGE_BARS: u64 = 4;

/// How many bars the battery shows at `now` while it charges. `None`: it shows its level and stands still (no battery, not on
/// the charger, full, or `moving` is false: Windows' animation effects or the bar's own animations are off).
fn charge_bars(battery: Option<(i32, bool)>, moving: bool, now: u64) -> Option<u64> {
    let (pct, ac) = battery?;
    (ac && pct < 100 && moving).then_some(now / CHARGE_STEP_MS % (CHARGE_BARS + 1))
}

/// `charge_bars` of what `v` shows.
fn charge_of(v: &View, now: u64) -> Option<u64> {
    charge_bars(v.battery, v.effects && style::anim() == style::Anim::Full, now)
}

/// The renderer and the state of the bar.
pub struct Bar {
    gfx: Gfx,
    surf: Surface,
    shade: Surface,
    /// What the shadow was painted for (width, height, corner radius): it is painted again only when that changes, its
    /// opacity and place follow the bar without a repaint.
    shade_key: Option<(i32, i32, u32)>,
    /// The parts of the bar window that catch the mouse (a composed window has no per-pixel hit test); `None` = all of it.
    shape: Option<Vec<Rgn>>,
    motion: Motion,
    lay: Layout,
    place: Placement,
    scale: f32,
    /// The top left corner of the monitor the bar stands on (device pixels): the placement is in virtual screen coordinates.
    origin: (i32, i32),
    seen: Option<bool>,
    lang_seen: Option<String>,
    /// The slot the dragged app button held at the last frame, and how far from it the button was drawn.
    carry: Option<(i32, f32)>,
}

impl Bar {
    pub fn new(scale: f32) -> windows::core::Result<Self> {
        Ok(Self {
            gfx: {
                let mut g = Gfx::new(scale)?;
                g.set_layout_budget(super::PANEL_LAYOUTS / 2);
                g
            },
            surf: Surface::composed(),
            shade: Surface::composed(),
            shade_key: None,
            shape: None,
            motion: Motion::default(),
            lay: Layout::default(),
            place: Placement::default(),
            scale,
            origin: (0, 0),
            seen: None,
            lang_seen: None,
            carry: None,
        })
    }

    /// Moves the bar to another monitor (its top left corner, device pixels); the next frame is placed there.
    pub fn set_origin(&mut self, origin: (i32, i32)) {
        self.origin = origin;
    }

    #[must_use]
    pub const fn layout(&self) -> &Layout {
        &self.lay
    }

    #[must_use]
    pub const fn placement(&self) -> &Placement {
        &self.place
    }

    /// The element under a client point of the bar window, in device pixels.
    #[must_use]
    pub fn hit(&self, x: i32, y: i32) -> i32 {
        self.lay.hit(x as f32 / self.scale, y as f32 / self.scale)
    }

    /// Screen position in device pixels of the middle of an element.
    #[must_use]
    pub fn screen_center(&self, key: i32) -> Option<(i32, i32)> {
        let (cx, cy) = self.lay.center_of(key)?;
        Some((self.place.win.0 + (cx * self.scale).round() as i32, self.place.win.1 + (cy * self.scale).round() as i32))
    }

    /// Screen rectangle (left, top, right, bottom) in device pixels of an element.
    #[must_use]
    pub fn screen_rect(&self, key: i32) -> Option<(i32, i32, i32, i32)> {
        let r = self.lay.rect_of(key)?;
        let (x, y) = (self.place.win.0, self.place.win.1);
        let s = self.scale;
        Some((x + (r.x * s).round() as i32, y + (r.y * s).round() as i32, x + ((r.x + r.w) * s).round() as i32, y + ((r.y + r.h) * s).round() as i32))
    }

    /// Lays the bar out, moves everything toward the state in `live` and paints both windows.
    pub fn frame(&mut self, v: &View, live: &Live) -> Placement {
        let now = live.now;
        let s = self.scale;
        self.motion.mode = Some(style::anim());
        let sh = shape(v.style, v.side, v.size);

        // the bar itself: thickness, gap, corner and edge follow the theme; a new look of the dock starts the entry again
        let first = self.seen.is_none();
        let m = &mut self.motion;
        let (edge, ring, shadow) = match v.style {
            Style::Classic => (1.0, 0.0, 0.0),
            _ => (0.0, 1.0, 1.0),
        };
        if first {
            m.t.clear();
            for (p, to) in [(THICK, sh.thick), (INSET, sh.inset), (RADIUS, sh.radius), (OP, v.op), (EDGE, edge), (RING, ring), (SHADOW, shadow), (HIDE, 0.0)] {
                m.snap(BAR_KEY, p, to);
            }
            m.snap(BAR_KEY, APPEAR, 0.0);
        }
        let entry_ms = if sh.dock { 450 } else { 400 };
        if self.seen.is_some_and(|dock| dock != sh.dock) {
            m.snap(BAR_KEY, APPEAR, 0.0); // dock <-> the others starts the entry again
        }
        m.go(BAR_KEY, APPEAR, 1.0, now, entry_ms, SNAP);
        m.go(BAR_KEY, HIDE, f32::from(live.hidden), now, 350, SNAP);
        m.go(BAR_KEY, THICK, sh.thick, now, 400, SNAP);
        m.go(BAR_KEY, INSET, sh.inset, now, 400, SNAP);
        m.go(BAR_KEY, RADIUS, sh.radius, now, 400, EASE);
        m.go(BAR_KEY, OP, v.op, now, 300, EASE);
        m.go(BAR_KEY, EDGE, edge, now, 300, EASE);
        m.go(BAR_KEY, RING, ring, now, 300, EASE);
        m.go(BAR_KEY, SHADOW, shadow, now, 300, EASE);
        // the clock widens for its badge (a vertical bar has no room to widen: its badge sits in the corner)
        let badge = v.unread > 0 && !v.dnd;
        m.go(CLOCK, EXTRA, if (badge || v.dnd) && !sh.vert { BADGE_ROOM } else { 0.0 }, now, 250, SPRING);
        if badge { m.go(CLOCK, BADGE, 1.0, now, 400, anim::LINEAR) } else { m.snap(CLOCK, BADGE, 0.0) }
        let clock_extra = m.val(CLOCK, EXTRA, now);
        let appear = if sh.dock && sh.vert { 1.0 } else { m.val(BAR_KEY, APPEAR, now) }; // a vertical dock has no entry
        let hide = m.val(BAR_KEY, HIDE, now);
        let (thick, inset, radius) = (m.val(BAR_KEY, THICK, now), m.val(BAR_KEY, INSET, now), m.val(BAR_KEY, RADIUS, now));
        let (op, edge, ring, shadow_k) = (m.val(BAR_KEY, OP, now), m.val(BAR_KEY, EDGE, now), m.val(BAR_KEY, RING, now), m.val(BAR_KEY, SHADOW, now));
        self.seen = Some(sh.dock);

        // geometry in device pixels: lengths come from the settled style (left, right and width jump), thickness and gap glide
        let (sw, shh) = ((v.screen.0 * s).round() as i32, (v.screen.1 * s).round() as i32);
        let px = |d: f32| (d * s).round() as i32;
        let thick_px = px(thick);
        let inset_px = px(inset);
        let inset_t = px(sh.inset);
        let along = if sh.vert { shh } else { sw };
        let bar_len = (!sh.dock).then(|| (along - 2 * inset_t) as f32 / s);
        let thick_dip = thick_px as f32 / s;
        let mut lay = layout(&mut self.gfx, v, &sh, thick_dip, bar_len, clock_extra);
        let len_px = px(if sh.dock { lay.bar.w.max(lay.bar.h) } else { (along - 2 * inset_t) as f32 / s });
        // slide: the entry (14 px up from below), the hide (its own length and 14 px more)
        let rise = px((1.0 - appear) * 14.0);
        let slide = (hide * (thick + sh.inset + 14.0) * s).round() as i32;
        let head = if sh.vert { 0 } else { px(HEAD) };
        let (bx, by, bw, bh) = if sh.vert {
            let y = if sh.dock { (shh - len_px) / 2 } else { inset_t };
            let h = if sh.dock { len_px } else { shh - 2 * inset_t };
            let x = if sh.left { inset_px } else { sw - inset_px - thick_px };
            (x, y, thick_px, h)
        } else {
            let x = if sh.dock { (sw - len_px) / 2 } else { inset_t };
            let w = if sh.dock { len_px } else { sw - 2 * inset_t };
            (x, shh - inset_px - thick_px, w, thick_px)
        };
        let (dx, dy) = if sh.vert { (if sh.left { -slide } else { slide }, rise) } else { (0, slide + rise) };
        let (bx, by) = (bx + dx, by + dy);
        // the layout is in bar-local DIPs: move it into the window (the strip above a bottom bar)
        let (ox, oy) = (0.0, head as f32 / s);
        let (bw_d, bh_d) = (bw as f32 / s, bh as f32 / s);
        for it in &mut lay.items {
            it.rect = it.rect.shift(ox, oy);
        }
        for l in &mut lay.lines {
            l.rect = l.rect.shift(ox, oy);
        }
        for q in &mut lay.qs {
            q.1 += ox;
            q.2 += oy;
        }
        lay.bar = Rect::new(ox, oy, bw_d, bh_d);
        let (win_w, win_h) = (bw, bh + head);

        self.carry(live, &lay, sh.vert);
        self.drive(v, live, &lay);
        let motion = &self.motion;
        let colors = Palette::now();
        let look = Look { bg: colors.bg.alpha(op), radius: radius.min(bw_d.min(bh_d) / 2.0), edge, ring };
        let (dock, vert) = (sh.dock, sh.vert);
        let lay_ref = &lay;
        let _ = self.gfx.paint(&mut self.surf, win_w, win_h, |c| {
            paint(c, lay_ref, v, live, motion, &look, &colors, dock, vert);
        });
        // what catches the mouse: the bar, and the columns over the icons that jump out of it (a morph of the theme: all)
        self.shape = if self.motion.morphing(now) {
            None
        } else {
            let mut lifted: Vec<(i32, i32)> = if vert { Vec::new() } else { lifted_columns(&lay, &self.motion, now).into_iter().map(|(x0, x1)| (px(x0), px(x1))).collect() };
            if !vert {
                // a carried button is bigger than its slot and casts a shadow: the strip shows it wherever it is
                let carried = lay.items.iter().filter(|it| it.kind == Kind::App && self.motion.val(it.key, CARRY, now) > 0.01);
                lifted.extend(carried.map(|it| {
                    let dx = app_shift(&lay, &self.motion, live, it, false);
                    (px(it.rect.x + dx - 14.0), px(it.rect.x + it.rect.w + dx + 14.0))
                }));
            }
            Some(bar_region((0, head, bw, bh), px(look.radius), head, &lifted))
        };
        self.lay = lay;

        // the shadow of the floating styles lives in its own window right under the bar
        let (pad, sdy) = (px(75.0), px(20.0));
        let shadow_alpha = (255.0 * shadow_k * (1.0 - hide) * appear).round() as u8;
        let mut shadow_rect = None;
        if shadow_alpha > 0 {
            let (w, h) = (bw + 2 * pad, bh + 2 * pad + sdy);
            let r = Rect::new(pad as f32 / s, pad as f32 / s, bw_d, bh_d);
            let rad = look.radius;
            let key = (w, h, rad.to_bits());
            if self.shade_key != Some(key) || !self.shade.is_current() {
                let _ = self.gfx.paint(&mut self.shade, w, h, |c| {
                    c.shadow(r, rad, 20.0, 50.0, Rgba::new(0.0, 0.0, 0.0, 0.45));
                    c.erase(r, rad);
                });
                self.shade_key = Some(key);
            }
            shadow_rect = Some((bx - pad, by - pad, w, h));
        }
        let (mx, my) = self.origin;
        let place = Placement {
            win: (mx + bx, my + by - head, win_w, win_h),
            bar: (mx + bx, my + by, bw, bh),
            rest: (mx + bx - dx, my + by - dy, bw, bh),
            alpha: (255.0 * appear).round() as u8,
            shadow: shadow_rect.map(|(x, y, w, h)| (mx + x, my + y, w, h)),
            shadow_alpha,
            gone: hide >= 0.999 && live.hidden,
            busy: self.motion.running(now),
            pulse: style::anim() == style::Anim::Full && (v.mon.iter().any(|s| s.pct >= MON_HOT) || (v.tray2 && v.blink.contains(&true)) || v.alarm.as_ref().is_some_and(|a| a.state == PillState::Ring)),
            // only where the battery is drawn: a bar without it has nothing to step
            steps: charge_of(v, now).is_some() && self.lay.qs.iter().any(|q| q.0 == BAT_I),
        };
        self.place = place;
        place
    }

    /// Presents the last frame: the bar window and, under it, the shadow window. A composed bar is cut to what catches the
    /// mouse first (the cut grows before what it shows does) and reaches the screen with one commit.
    pub fn present(&self, bar: HWND, shadow: HWND) {
        let p = &self.place;
        gfx::shape(bar, self.shape.as_deref());
        let _ = self.surf.present(bar, p.win.0, p.win.1, p.alpha);
        if let Some((x, y, _, _)) = p.shadow {
            let _ = self.shade.present(shadow, x, y, p.shadow_alpha);
        }
        gfx::commit();
    }

    /// Which parts of the bar window catch the mouse (`None` = all of it); what a composed window is cut to.
    #[must_use]
    pub fn shape(&self) -> Option<&[Rgn]> {
        self.shape.as_deref()
    }

    /// The frame's pixels, premultiplied BGRA: (bar window, shadow window).
    #[must_use]
    pub fn surfaces(&self) -> (&Surface, &Surface) {
        (&self.surf, &self.shade)
    }

    #[must_use]
    pub fn gfx(&self) -> &Gfx {
        &self.gfx
    }

    /// Follows a dragged app button from frame to frame. The list is reordered under it as it goes, so a slot shows another
    /// app from one frame to the next: each app that changed its slot starts from where it stood and glides into the new
    /// one, and the button that was let go glides into its slot from where the pointer left it.
    fn carry(&mut self, live: &Live, lay: &Layout, vert: bool) {
        let m = &mut self.motion;
        let mid = |key: i32| lay.rect_of(key).map(|r| along(r, vert));
        match (self.carry, live.drag) {
            (Some((a, _)), Some((b, _))) if a != b => {
                // the slots from the one it left towards the one it took: each shows what its neighbour showed
                let step = if b > a { 1 } else { -1 };
                let moved: Vec<(i32, f32)> = (0..(b - a).abs())
                    .map(|n| a + n * step)
                    .filter_map(|k| Some((k, mid(k + step)? + m.val(k + step, SLIDE, live.now) - mid(k)?)))
                    .collect();
                for (k, from) in moved {
                    m.snap(k, SLIDE, from);
                }
                // the lift and the mark go with the button, they do not start again in every slot
                let (lift, mark) = (m.val(a, CARRY, live.now), m.val(a, MARK, live.now));
                m.snap(b, CARRY, lift);
                m.snap(a, CARRY, 0.0);
                m.snap(b, MARK, mark);
                m.snap(a, MARK, 0.0);
            }
            (Some((key, off)), None) => m.snap(key, SLIDE, off),
            _ => {}
        }
        self.carry = live.drag.map(|(key, _)| (key, lay.items.iter().find(|it| it.key == key).map_or(0.0, |it| app_shift(lay, m, live, it, vert))));
    }

    /// Moves every element toward the state `live` asks for.
    fn drive(&mut self, v: &View, live: &Live, lay: &Layout) {
        let (now, m) = (live.now, &mut self.motion);
        let hot_qs = matches!(live.hot, WIFI_I | VOL_I | BAT_I);
        let vert = lay.bar.h > lay.bar.w;
        let carried = live.drag.map(|d| d.0);
        // while a button is carried the bar steps back behind it, and nothing lights up under the pointer
        m.go(BAR_KEY, DIM, f32::from(carried.is_some()), now, 120, EASE);
        for it in &lay.items {
            let key = it.key;
            let hover = carried.is_none() && if it.kind == Kind::Qs { hot_qs } else { live.hot == key };
            let (open, open_a) = match it.kind {
                Kind::Gear => (live.gear, 0.11),
                Kind::Start => (live.start, 0.11),
                Kind::Search => (live.search, 0.11),
                Kind::Chevron => (live.tray, 0.13),
                Kind::Lang => (live.lang, 0.13),
                Kind::Qs => (live.qs, 0.13),
                Kind::Clock => (live.cal, 0.13),
                Kind::TaskView => (live.task, 0.11),
                _ => (false, 0.0),
            };
            match it.kind {
                Kind::ShowDesk => {
                    // `.shd`: the glow fades in .25 s, the pill grows 16 -> 26 on hover or "on" (20 while pressed, a horizontal bar only)
                    let on = v.desk_on;
                    let pressed = hover && live.press == key && !on && !vert;
                    m.go(key, BG, f32::from(hover || on), now, 250, EASE);
                    m.go(key, SHD_HOV, f32::from(hover), now, 200, EASE);
                    m.go(key, SHD_ON, f32::from(on), now, 300, EASE);
                    let len = if pressed { 20.0 } else if hover || on { 26.0 } else { 16.0 };
                    m.go(key, SHD_PILL, len, now, 300, SPRING);
                }
                Kind::App => {
                    let a = &v.apps[it.idx];
                    // Active and jump-list states already have a backing.
                    // Hover on those states must not add another rounded
                    // shape; inactive hover uses the very same backing and
                    // changes only its opacity. Icon motion stays independent.
                    let backing = if a.active || live.jump == Some(key) { 0.11 } else if hover { 0.10 } else { 0.0 };
                    m.go(key, BG, backing, now, 250, EASE);
                    let pressed = hover && live.press == key;
                    let near = live.hot >= 1 && (live.hot - key).abs() == 1;
                    let (ty, zoom) = match (hover, pressed, near, vert) {
                        (true, true, _, _) => (-2.0, 1.1),
                        (true, _, _, false) => (-6.0, 1.24),
                        (true, _, _, true) => (0.0, 1.12),
                        (_, _, true, false) => (-2.0, 1.09),
                        (_, _, true, true) => (0.0, 1.03),
                        _ => (0.0, 1.0),
                    };
                    let dur = if pressed { 120 } else { 450 };
                    m.go(key, LIFT, ty, now, dur, SPRING);
                    m.go(key, ZOOM, zoom, now, dur, SPRING);
                    m.go(key, DROP, f32::from(hover && !vert), now, 450, EASE);
                    m.go(key, SLIDE, 0.0, now, 280, SPRING);
                    m.go(key, CARRY, f32::from(carried == Some(key)), now, 200, SPRING);
                    m.go(key, MARK, f32::from(carried == Some(key)), now, 120, EASE);
                }
                _ => {
                    let a = if hover { if it.kind == Kind::Power { 0.16 } else { 0.1 } } else if open { open_a } else { 0.0 };
                    m.go(key, BG, a, now, 250, EASE);
                    if let Some(seg) = v.mon.get(it.idx).filter(|_| it.kind == Kind::Mon) {
                        m.go(key, ARC, seg.pct as f32, now, 700, SPRING);
                        for (i, h) in seg.bars.iter().enumerate() {
                            m.go(key, BAR0 + i as u8, *h, now, 500, SPRING);
                        }
                    }
                    match it.kind {
                        Kind::Gear => m.go(key, TURN, if live.gear { 60.0 } else { 0.0 }, now, 500, SNAP),
                        Kind::Chevron => m.go(key, TURN, if live.tray { 180.0 } else { 0.0 }, now, 350, SPRING),
                        Kind::Start => m.go(key, SQ, if live.start { 0.86 } else { 1.0 }, now, 200, SNAP),
                        _ => {}
                    }
                }
            }
        }
        // the language label slides in from below when it changes (the first sight does not animate)
        if self.lang_seen.as_deref() != Some(v.lang.as_str()) {
            let first = self.lang_seen.is_none();
            self.lang_seen = Some(v.lang.clone());
            m.snap(LANG, LANG_IN, if first { 1.0 } else { 0.0 });
        }
        m.go(LANG, LANG_IN, 1.0, now, 450, SPRING);
    }
}

#[cfg(test)]
mod tests;
