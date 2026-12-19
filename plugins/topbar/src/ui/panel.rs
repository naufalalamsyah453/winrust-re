//! The frame every popup panel of the Obsidian bar stands on.
//!
//! A panel is a [`Content`]: it says how big it is, how it looks ([`Look`]), how it comes and goes ([`Entry`], [`Exit`]),
//! draws itself in its own DIP coordinates and answers hit tests and clicks. Everything else is done here:
//!
//! * the window: one DirectComposition window for the panel (cut to its box once it stands still, so a click beside it reaches
//!   what is under it; a layered window with per-pixel alpha where DirectComposition is not available) and, under it, a
//!   click-through window that holds the shadow, and one for the scrim;
//! * the glass: the screen under the panel is grabbed before the window is shown, blurred and saturated on the GPU and
//!   painted under the tint; it stays where it was grabbed while the panel moves or scales;
//! * the motion: the open and close animations of the mockup (`qsIn`'s translate/scale/opacity, the `clip-path` reveal from the
//!   bar button of `stIn`/`bsIn`/`jlIn`), and per-item helpers ([`Frame::rise`], [`Frame::hover`]) for the staggered items;
//! * the input: hover, clicks (left, right, middle), arrows/Enter/Esc, closing on lost focus, and the guard against a panel
//!   that was just closed by the focus loss being opened again by the click on its own bar button.
//!
//! [`Popup`] is the windowless core (state, geometry, painting into its surfaces); the functions at the bottom ([`init`],
//! [`open`], [`toggle`], [`close`]) bind it to real windows. `topbar --render-panel` drives [`Popup`] directly.
//!
//! A new panel: implement [`Content`], build it where its button is clicked, and call
//! `panel::toggle(Id::X, || Some((Box::new(MyPanel::new()), anchor)))`.

use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};

use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmFlush;
use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetCapture, GetKeyState, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_CONTROL, VK_LBUTTON, VK_SHIFT,
};
use windows_sys::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW, GetForegroundWindow, HWND_TOPMOST, KillTimer, MSGFLT_ALLOW,
    PostMessageW, SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetTimer, SetWindowPos,
    ShowWindow, WM_ACTIVATE, WM_CHAR, WM_DROPFILES, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_RBUTTONDOWN, WM_TIMER, WM_USER, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    WS_POPUP,
};
use winrust_common::style::{self, Side};

use super::anim::{self, EASE};
use super::gfx::{self, Canvas, Gfx, Picture, Rect, Rgba, Rgn, Surface, Xf};
use super::live::Thumbs;
use super::{PANEL_LAYOUTS, tip};
pub use winrust_ui::frame::{Inset, Origin, Pose, Entry, Exit, Rise, Cx, Mods, Frame, Motion, wm_char, register_class};

mod host;
pub use host::*;

const WM_MOUSELEAVE: u32 = 0x02A3; // not exported under the enabled features
const WM_MOUSEACTIVATE: u32 = 0x0021;
const WM_SYSKEYDOWN: u32 = 0x0104;
const VK_ESCAPE: u32 = 0x1B;
const VK_RETURN: u32 = 0x0D;
const VK_SPACE: u32 = 0x20;
const VK_END: u32 = 0x23;
const VK_HOME: u32 = 0x24;
const VK_LEFT: u32 = 0x25;
const VK_UP: u32 = 0x26;
const VK_RIGHT: u32 = 0x27;
const VK_DOWN: u32 = 0x28;
const VK_TAB: u32 = 0x09;

// ---------------------------------------------------------------------------------------------------------------------
// vocabulary

/// Which panel a window belongs to: the bar lights the button of the open one, and a click on that button closes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Id {
    Tray,
    Lang,
    Start,
    Search,
    Qs,
    Cal,
    Bar,
    Jump,
    Preview,
    Power,
    /// The confirmation of removing an app (the Start launcher's menu).
    Remove,
    /// Task view: the whole screen under a scrim, the desktops and the windows.
    Task,
    /// The Alt+Tab switcher.
    Switch,
    /// A plain menu of the bar (right click on it, the clock, Win+X).
    Menu,
    /// Alarms, timers and the stopwatch.
    Alarms,
    /// The card of an alarm or a timer that rings.
    Ring,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
    First,
    Last,
}

/// Where a panel opens: the bar, the button it belongs to and the screen, all in device pixels.
#[derive(Clone, Copy, Debug)]
pub struct Anchor {
    pub side: Side,
    /// Left, top, right, bottom of the bar button.
    pub button: (i32, i32, i32, i32),
    /// The bar where it rests (not slid away).
    pub bar: (i32, i32, i32, i32),
    /// The size of the monitor the bar is on.
    pub screen: (i32, i32),
    /// Its top left corner on the virtual screen: `button` and `bar` are in virtual screen coordinates, the panel is placed
    /// within the monitor and moved by this. `(0, 0)` on the primary monitor.
    pub origin: (i32, i32),
}

/// How the panel's box lines up with its button along the bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Along {
    Center,
    /// Left (or top) edges together.
    Start,
    /// Right (or bottom) edges together, the box's this many DIPs past the button's (the load card beside a side bar).
    End(f32),
    /// Against the far edge of the screen, `gap` from it (the mockup's `right: 12px` of quick settings and the calendar).
    ScreenEnd,
    /// Centred on the screen, this many DIPs from its top edge whatever the bar does: the search box.
    Top(f32),
    /// The far corner of the screen: `gap` in from the left of a bottom bar, `gap` above the bottom of the screen beside a side
    /// bar (the bar settings panel, which keeps to the corner whichever page it shows).
    Corner,
    /// The box's top left corner at these device pixels (a full-screen panel, a centred switcher).
    Abs(i32, i32),
    /// The box is the whole screen (the mockup's `position: absolute; inset: 0` of the power dialog); the content learns the
    /// screen's size from [`Content::fit`] and answers it in `size`.
    Fill,
}

#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub along: Along,
    /// Gap between the bar and the panel in DIPs: the mockup's 12.
    pub gap: f32,
}

impl Default for Place {
    fn default() -> Self {
        Self { along: Along::Center, gap: 12.0 }
    }
}

/// A CSS box shadow `0 <dy>px <blur>px <color>`.
#[derive(Clone, Copy, Debug)]
pub struct Shadow {
    pub dy: f32,
    pub blur: f32,
    pub color: Rgba,
}

/// Paint of a panel: the two glass tokens of the mockup.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub radius: f32,
    /// Colour over the blurred screen.
    pub tint: Rgba,
    /// `backdrop-filter: blur(<blur>px) saturate(<saturate>)`.
    pub blur: f32,
    pub saturate: f32,
    /// `0 0 0 1px` outside the box.
    pub ring_out: Rgba,
    /// `inset 0 0 0 1px` inside it.
    pub ring_in: Rgba,
    /// `inset 0 1px 0 <c>`: the lit top edge (Start).
    pub top_light: Rgba,
    pub shadow: Shadow,
    /// A dimmed screen under the panel (the search box).
    pub scrim: Option<Scrim>,
}

/// The sheet behind a panel that dims the screen, in its own window below the panel: its colour and how fast it comes and goes.
#[derive(Clone, Copy, Debug)]
pub struct Scrim {
    pub color: Rgba,
    pub fade_in: u32,
    pub fade_out: u32,
}

impl Look {
    /// The glass panel: `rgba(16,17,24,alpha)`, blur 40, saturate 1.6 (Start, bar settings, search, jump list, previews).
    #[must_use]
    pub const fn glass(radius: f32, alpha: f32, shadow: Shadow) -> Self {
        Self {
            radius,
            tint: Rgba::css(16, 17, 24, alpha),
            blur: 40.0,
            saturate: 1.6,
            ring_out: Rgba::css(0, 0, 0, 0.5),
            ring_in: Rgba::white(0.1),
            top_light: Rgba::TRANSPARENT,
            shadow,
            scrim: None,
        }
    }

    #[must_use]
    pub const fn dimming(self, scrim: Scrim) -> Self {
        Self { scrim: Some(scrim), ..self }
    }

    /// The dense panel: `rgba(27,28,34,.94)`, blur 30 (quick settings, calendar, tray, keyboard layout).
    #[must_use]
    pub const fn dense(radius: f32, shadow: Shadow) -> Self {
        Self {
            radius,
            tint: Rgba::css(27, 28, 34, 0.94),
            blur: 30.0,
            saturate: 1.0,
            ring_out: Rgba::css(0, 0, 0, 0.55),
            ring_in: Rgba::white(0.09),
            top_light: Rgba::TRANSPARENT,
            shadow,
            scrim: None,
        }
    }
}

/// A panel. Coordinates in every method are DIPs from the top left corner of the panel's box.
pub trait Content {
    fn id(&self) -> Id;
    fn look(&self) -> Look;
    fn entry(&self) -> Entry {
        Entry::pop()
    }
    fn exit(&self) -> Exit {
        Exit::none()
    }
    fn place(&self) -> Place {
        Place::default()
    }
    /// Where the bar button is, in the box's own DIPs, once the box has been placed (before `entry` and `exit` are asked:
    /// the reveal grows from the button, wherever the button is).
    fn placed(&mut self, _button: Rect, _side: Side) {}
    /// The box's height now, when it is less than what `size` said (a list that grows and shrinks): the window keeps the
    /// largest size, the glass and the rings follow this.
    fn extent(&self) -> Option<f32> {
        None
    }
    /// The panel has a text field: Space is a letter, not a click, and characters go to `text`.
    fn typing(&self) -> bool {
        false
    }
    /// A typed character; backspace is `\u{8}`, Ctrl+Backspace `\u{7f}`, Ctrl+A `\u{1}`.
    fn text(&mut self, _ch: char, _cx: &mut Cx) {}
    /// Esc: true if the content used it (cleared its field), false to close the panel.
    fn escape(&mut self) -> bool {
        false
    }
    /// Enter on the hovered item (`None` when nothing is under the pointer or the keys).
    fn enter(&mut self, hover: Option<i32>, _mods: Mods, cx: &mut Cx) {
        if let Some(id) = hover {
            self.click(id, Button::Left, cx);
        }
    }
    /// The wheel turned over the panel at a point of the box (`up`: away from the user).
    fn wheel(&mut self, _x: f32, _y: f32, _up: bool) {}
    /// Files dropped on the panel.
    fn files(&mut self, _paths: Vec<String>, _cx: &mut Cx) {}
    /// The panel stays open when a file drag that began in another window takes the focus.
    fn keeps_open_on_drag(&self) -> bool {
        false
    }
    /// The box in DIPs; asked once, before the panel is shown.
    fn size(&mut self, g: &mut Gfx) -> (f32, f32);
    /// The largest box the panel will ever take (a panel with pages): the screen under all of it is grabbed for the glass.
    fn max_size(&mut self, _g: &mut Gfx) -> Option<(f32, f32)> {
        None
    }
    /// Asked before every frame (`now` is the time of that frame): the new box when the content has changed size (the panel
    /// keeps to its button's side).
    fn resized(&mut self, _g: &mut Gfx, _now: u64) -> Option<(f32, f32)> {
        None
    }
    /// The screen's size in DIPs, told before `size` to a content placed with [`Along::Fill`].
    fn fit(&mut self, _screen: (f32, f32)) {}
    /// A dialog: the bar stays under it instead of being raised over it, and losing the focus does not close it.
    fn modal(&self) -> bool {
        false
    }
    /// The host's timer ticked; `age` is the time since the panel opened in ms. A content that acts by itself (a countdown
    /// that runs out) does it here.
    fn tick(&mut self, _age: u64, _cx: &mut Cx) {}
    /// Draws the inside of the box (the glass, the tint and the rings are already there).
    fn draw(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>);
    /// The item under a point; its number is whatever the content chooses.
    fn hit(&self, x: f32, y: f32) -> Option<i32>;
    /// Some menus reserve transparent room for submenus; only the cards should count as inside.
    fn contains_pointer(&self, _x: f32, _y: f32) -> bool {
        true
    }
    fn click(&mut self, _id: i32, _b: Button, _cx: &mut Cx) {}
    /// The left button went down on item `id` at `(x, y)`: true = the item can be dragged elsewhere, so it is not clicked
    /// now; it gets `drag` while the button is held and decides in `released` whether the press was a click after all.
    fn grab(&mut self, _id: i32, _x: f32, _y: f32) -> bool {
        false
    }
    /// The pointer moved to `(x, y)` with the button still down on item `id` (a slider's knob): the pointer is captured, so
    /// the point can be outside the box.
    fn drag(&mut self, _id: i32, _x: f32, _y: f32) {}
    /// The button that went down on item `id` came up.
    fn release(&mut self, _id: i32) {}
    /// The same, for an item that acts when the button comes up and not when it goes down (a tile that can also be dragged
    /// is not clicked until the press has proved not to be a drag): it may close the panel, as a click may.
    fn released(&mut self, id: i32, _cx: &mut Cx) {
        self.release(id);
    }
    /// An arrow key with Alt held (the keyboard's way to move an item that the pointer drags), on the hovered item: true =
    /// taken.
    fn alt_arrow(&mut self, _hover: Option<i32>, _dir: Dir, _cx: &mut Cx) -> bool {
        false
    }
    /// A key before the frame handles it (Esc closes, arrows move the hover, Enter and Space click): true = taken. A panel
    /// with a text field takes its editing keys here.
    fn key(&mut self, _vk: u32, _cx: &mut Cx) -> bool {
        false
    }
    /// The item an arrow key moves the hover to.
    fn nav(&self, _from: Option<i32>, _dir: Dir) -> Option<i32> {
        None
    }
    /// A tooltip for the hovered item and the rectangle it belongs to.
    fn tip(&self, _id: i32) -> Option<(String, Rect)> {
        None
    }
    /// The tooltip of `id` stands over the item itself, not over the panel (an item low in a tall panel).
    fn tip_at_item(&self, _id: i32) -> bool {
        false
    }
    /// How long after opening the content still moves by itself (its staggered items), in ms.
    fn settle(&self) -> u32 {
        0
    }
    /// The content wants more frames (a spinner, a live value).
    fn animating(&self, _now: u64) -> bool {
        false
    }
    /// A content that shows live values (a clock, the volume) asks for a frame this often, in ms, while it is open (0 = never).
    fn pulse(&self) -> u32 {
        0
    }
    /// The panel takes the keyboard focus when it opens (and closes when it loses it). A panel that only shows something
    /// under the pointer (the previews over an app button, the Alt+Tab switcher) must not.
    fn activates(&self) -> bool {
        true
    }
    /// The holes this content cut in the glass in its last `draw`: live window thumbnails are shown through them.
    fn holes(&self) -> Vec<Hole> {
        Vec::new()
    }
    /// How far past the box (DIPs, on every side) the content draws in [`Content::overlay`]: the room the window keeps for it.
    fn reach(&self) -> f32 {
        0.0
    }
    /// The box is several cards one above another (the notification centre over the calendar), in the box's own DIPs: each has
    /// its own glass, rings and shadow and the gaps between them let the screen through. Empty: the box is one card.
    fn cards(&self) -> Vec<Rect> {
        Vec::new()
    }
    /// Drawn after the box, outside its glass and its clip, still under the panel's own pose and fade: a submenu that stands
    /// beside the menu on a glass of its own. What it draws answers `hit` like the rest (a point beyond the box is negative or
    /// past the width).
    fn overlay(&mut self, _c: &mut Canvas<'_>, _f: &mut Frame<'_>) {}
}

/// A place where a live thumbnail of a window shows through the panel (DWM draws it in a window under the panel's own).
#[derive(Clone, Copy, Debug)]
pub struct Hole {
    /// The window whose thumbnail it is.
    pub win: isize,
    /// In DIPs from the box's top left corner, with the item's own motion in it (the panel's pose is added by the frame).
    pub rect: Rect,
    pub opacity: f32,
}

/// A [`Hole`] on the screen, device pixels (left, top, right, bottom).
#[derive(Clone, Copy, Debug)]
pub struct ScreenHole {
    pub win: isize,
    pub rect: (i32, i32, i32, i32),
    pub opacity: u8,
}

// ---------------------------------------------------------------------------------------------------------------------
// the windowless popup

/// Where the last frame went, in device pixels, for the caller to present.
#[derive(Clone, Copy, Debug, Default)]
pub struct Shown {
    pub win: (i32, i32, i32, i32),
    pub alpha: u8,
    pub shadow: (i32, i32, i32, i32),
    pub shadow_alpha: u8,
    /// How many times the shadow was painted anew (its window must be presented again).
    pub shadow_gen: u32,
    /// All required backing surfaces were painted successfully for this frame.
    pub(crate) ready: bool,
    /// The scrim's rectangle (the screen) and opacity.
    pub scrim: Option<((i32, i32, i32, i32), u8)>,
    /// What of the panel window catches the mouse once it stands still: its box, rounded (a composed window has no per-pixel
    /// hit test, so what is outside the box is cut away); `None` while it moves, or when the content draws beyond its box.
    pub shape: Option<Rgn>,
    /// Another frame is needed.
    pub busy: bool,
    /// The exit has finished: the windows can go.
    pub done: bool,
    /// The content's own refresh period in ms (0 = none).
    pub pulse: u32,
}

/// Pixels of a screen rectangle (left, top, width, height).
type Capture = (Vec<u32>, (i32, i32, i32, i32));

pub struct Popup {
    content: Box<dyn Content>,
    id: Id,
    look: Look,
    entry: Entry,
    exit: Exit,
    scale: f32,
    /// The box in DIPs (whole device pixels).
    size: (f32, f32),
    /// The box's top left corner on the screen, device pixels.
    at: (i32, i32),
    /// Room around the box inside the panel window, DIPs.
    m: f32,
    win: (i32, i32, i32, i32),
    sh: (i32, i32, i32, i32),
    button: (i32, i32, i32, i32),
    side: Side,
    anchor: Anchor,
    place: Place,
    /// The last pointer position (client device pixels), to find what is under it again when the content changes.
    ptr: Option<(i32, i32)>,
    modal: bool,
    t0: u64,
    /// When it started closing and how far in it was.
    closing: Option<(u64, f32)>,
    hover: Option<i32>,
    press: Option<i32>,
    mo: Motion,
    /// What was on the screen under the window, until the first frame bakes it: pixels and their screen rectangle.
    cap: Option<Capture>,
    /// The same pixels after the bake, kept for as long as the panel is open: a lost device takes the baked glass with it, and
    /// it is baked again from these.
    cap_kept: Option<Capture>,
    glass: Option<(Picture, i32, i32)>,
    surf: Surface,
    shade: Surface,
    shade_geometry: Option<ShadowGeometry>,
    shade_gen: u32,
    scrim: Surface,
    scrim_done: bool,
    screen: (i32, i32),
    origin: (i32, i32),
    last: Shown,
    /// The pose of the last frame and the point it scales around, for the holes.
    posed: Option<(Pose, (f32, f32))>,
    act: bool,
    fade_cached: bool,
}

/// The pixels of a screen rectangle that may reach beyond the screen: the part on the screen comes from `grab`, the rest
/// repeats the nearest edge pixel (so the blur does not fade out at the screen's edge).
fn backdrop(r: (i32, i32, i32, i32), screen: (i32, i32), grab: &mut dyn FnMut(i32, i32, i32, i32) -> Option<Vec<u32>>) -> Option<Vec<u32>> {
    let (x, y, w, h) = r;
    let (x0, y0, x1, y1) = (x.max(0), y.max(0), (x + w).min(screen.0), (y + h).min(screen.1));
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let inner = grab(x0, y0, x1 - x0, y1 - y0)?;
    if (x0, y0, x1, y1) == (x, y, x + w, y + h) {
        return Some(inner);
    }
    let iw = (x1 - x0) as usize;
    let mut out = Vec::with_capacity((w * h) as usize);
    for row in 0..h {
        let sy = ((y + row).clamp(y0, y1 - 1) - y0) as usize;
        out.extend((0..w).map(|col| inner[sy * iw + ((x + col).clamp(x0, x1 - 1) - x0) as usize]));
    }
    Some(out)
}

/// The bounds of a box under `pose` (scaled around `origin`, then moved).
fn pose_bounds(p: &Pose, (w, h): (f32, f32), (ox, oy): (f32, f32)) -> Rect {
    let (x0, y0) = (ox + (0.0 - ox) * p.k + p.dx, oy + (0.0 - oy) * p.k + p.dy);
    Rect::new(x0, y0, w * p.k, h * p.k)
}

impl Popup {
    /// Lays the panel out next to its button and grabs the screen under it. `grab` copies a rectangle of the screen
    /// (entirely on it) as opaque BGRA; it is called now, before the first frame, so the panel's own window is not in it.
    pub fn new(
        g: &mut Gfx,
        mut content: Box<dyn Content>,
        anchor: Anchor,
        now: u64,
        grab: &mut dyn FnMut(i32, i32, i32, i32) -> Option<Vec<u32>>,
    ) -> Self {
        let s = g.scale();
        let (look, place) = (content.look(), content.place());
        let act = content.activates();
        if place.along == Along::Fill || content.id() == Id::Start {
            content.fit((anchor.screen.0 as f32 / s, anchor.screen.1 as f32 / s));
        } else if content.id() == Id::Bar {
            let h = if anchor.side == Side::Bottom { (anchor.bar.1 - anchor.origin.1).max(1) } else { anchor.screen.1 };
            content.fit((anchor.screen.0 as f32 / s, h as f32 / s));
        }
        let modal = content.modal();
        let (w, h) = content.size(g);
        let place = content.place(); // asked again: a content that finds its place from its size (the switcher) knows it now
        let (bw, bh) = ((w * s).round() as i32, (h * s).round() as i32);
        let size = (bw as f32 / s, bh as f32 / s);
        let at = place_box(&anchor, (bw, bh), place, s);
        let b = anchor.button;
        content.placed(Rect::new((b.0 - at.0) as f32 / s, (b.1 - at.1) as f32 / s, (b.2 - b.0) as f32 / s, (b.3 - b.1) as f32 / s), anchor.side);
        let (entry, exit) = (content.entry(), content.exit());
        // the room the motion needs around the box
        let origin = |o: Origin| match o {
            Origin::Frac(fx, fy) => (fx * size.0, fy * size.1),
            Origin::Px(x, y) => (x, y),
            Origin::Button => button_origin(&anchor, at, size, s),
        };
        let (b0, b1) = (pose_bounds(&entry.from, size, origin(entry.origin)), pose_bounds(&exit.to, size, origin(exit.origin)));
        let reach = |r: Rect| (-r.x).max(-r.y).max(r.x + r.w - size.0).max(r.y + r.h - size.1).max(0.0);
        let m_px = ((reach(b0).max(reach(b1)).max(content.reach()) + 2.0) * s).ceil() as i32;
        let m = m_px as f32 / s;
        // A panel whose size moves (pages, a list that opens) gets its window for the largest box at once: while the size moves
        // only the box moves inside the window, so no frame reallocates the surfaces or moves the windows (which made those
        // animations uneven: a window moves at once, its new picture a frame later).
        let room = content.max_size(g).map_or((at.0, at.1, bw, bh), |(mw, mh)| {
            let big = place_box(&anchor, (((mw * s).round() as i32).max(bw), ((mh * s).round() as i32).max(bh)), place, s);
            let (x0, y0) = (big.0.min(at.0), big.1.min(at.1));
            let (x1, y1) = ((big.0 + ((mw * s).round() as i32).max(bw)).max(at.0 + bw), (big.1 + ((mh * s).round() as i32).max(bh)).max(at.1 + bh));
            (x0, y0, x1 - x0, y1 - y0)
        });
        let win = (room.0 - m_px, room.1 - m_px, room.2 + 2 * m_px, room.3 + 2 * m_px);
        let sh = shadow_room(&look, win, s);
        // what the glass blurs: the panel window and the blur's reach beyond it
        let reach_px = (look.blur * 3.0 * s).ceil() as i32;
        let cr = (win.0 - reach_px, win.1 - reach_px, win.2 + 2 * reach_px, win.3 + 2 * reach_px);
        let (ox, oy) = anchor.origin;
        let mut cap = backdrop((cr.0 - ox, cr.1 - oy, cr.2, cr.3), anchor.screen, &mut |x, y, w, h| grab(x + ox, y + oy, w, h)).map(|px| (px, cr));
        // the scrim lies over the screen under the box: what the glass blurs is the dimmed screen, as in a browser
        if let (Some(sc), Some((px, _))) = (look.scrim, cap.as_mut()) {
            let ch = |p: u32, shift: u32, c: f32| (((p >> shift) & 255) as f32 * (1.0 - sc.color.a) + c * 255.0 * sc.color.a).round() as u32;
            px.iter_mut().for_each(|p| *p = 0xff00_0000 | ch(*p, 16, sc.color.r) << 16 | ch(*p, 8, sc.color.g) << 8 | ch(*p, 0, sc.color.b));
        }
        g.forget_icons();
        Self {
            id: content.id(),
            content,
            look,
            entry,
            exit,
            scale: s,
            size,
            at,
            m,
            win,
            sh,
            button: anchor.button,
            side: anchor.side,
            anchor,
            place,
            ptr: None,
            modal,
            t0: now,
            closing: None,
            hover: None,
            press: None,
            mo: Motion::default(),
            cap,
            cap_kept: None,
            glass: None,
            surf: Surface::composed(),
            shade: Surface::composed(),
            shade_geometry: None,
            shade_gen: 0,
            scrim: Surface::composed(),
            scrim_done: false,
            screen: anchor.screen,
            origin: anchor.origin,
            last: Shown::default(),
            posed: None,
            fade_cached: false,
            act,
        }
    }

    /// The monitor the panel is on (left, top, width, height), device pixels.
    #[must_use]
    pub const fn monitor(&self) -> (i32, i32, i32, i32) {
        (self.origin.0, self.origin.1, self.screen.0, self.screen.1)
    }

    #[must_use]
    pub const fn id(&self) -> Id {
        self.id
    }

    #[must_use]
    pub const fn is_closing(&self) -> bool {
        self.closing.is_some()
    }

    /// The panel takes the focus.
    #[must_use]
    pub const fn activates(&self) -> bool {
        self.act
    }

    /// Where the content's holes are on the screen now (after the panel's own motion).
    #[must_use]
    pub fn holes(&self) -> Vec<ScreenHole> {
        let Some((p, (ox, oy))) = self.posed else { return Vec::new() };
        let s = self.scale;
        let map = |x: f32, y: f32| (self.at.0 as f32 + (ox + (x - ox) * p.k + p.dx) * s, self.at.1 as f32 + (oy + (y - oy) * p.k + p.dy) * s);
        self.content
            .holes()
            .into_iter()
            .map(|h| {
                let (x0, y0) = map(h.rect.x, h.rect.y);
                let (x1, y1) = map(h.rect.x + h.rect.w, h.rect.y + h.rect.h);
                ScreenHole {
                    win: h.win,
                    rect: (x0.round() as i32, y0.round() as i32, x1.round() as i32, y1.round() as i32),
                    opacity: (h.opacity.clamp(0.0, 1.0) * 255.0).round() as u8,
                }
            })
            .collect()
    }

    #[must_use]
    pub const fn is_modal(&self) -> bool {
        self.modal
    }

    /// The host's timer ticked.
    pub fn tick(&mut self, now: u64) -> Cx {
        let mut cx = Cx::default();
        if self.closing.is_none() {
            self.content.tick(now.saturating_sub(self.t0), &mut cx);
        }
        cx
    }

    /// The box on the screen (left, top, width, height), device pixels.
    #[must_use]
    pub fn rect(&self) -> (i32, i32, i32, i32) {
        (self.at.0, self.at.1, (self.size.0 * self.scale).round() as i32, (self.size.1 * self.scale).round() as i32)
    }

    fn contains_screen_point(&self, pt: POINT) -> bool {
        let (x, y, w, h) = self.rect();
        pt.x >= x && pt.y >= y && pt.x < x + w && pt.y < y + h
            && self.content.contains_pointer((pt.x - x) as f32 / self.scale, (pt.y - y) as f32 / self.scale)
    }

    #[must_use]
    pub const fn surfaces(&self) -> (&Surface, &Surface) {
        (&self.surf, &self.shade)
    }

    #[must_use]
    pub const fn last(&self) -> &Shown {
        &self.last
    }

    #[must_use]
    pub const fn scrim_surface(&self) -> &Surface {
        &self.scrim
    }

    #[must_use]
    pub const fn has_scrim(&self) -> bool {
        self.look.scrim.is_some()
    }

    #[must_use]
    pub fn keeps_open_on_drag(&self) -> bool {
        self.content.keeps_open_on_drag()
    }

    fn local(&self, x: i32, y: i32) -> (f32, f32) {
        let (ix, iy) = self.inset();
        (x as f32 / self.scale - ix, y as f32 / self.scale - iy)
    }

    /// Where the box's top left corner is in the window, DIPs: the margin the motion needs, plus how far the box stands from the
    /// window's room when its size has moved.
    fn inset(&self) -> (f32, f32) {
        ((self.at.0 - self.win.0) as f32 / self.scale, (self.at.1 - self.win.1) as f32 / self.scale)
    }

    /// The pointer moved to a client point of the panel window; true if the hovered item changed.
    pub fn pointer(&mut self, x: i32, y: i32) -> bool {
        if self.closing.is_some() {
            return false;
        }
        self.ptr = Some((x, y));
        let (lx, ly) = self.local(x, y);
        if let Some(id) = self.press {
            self.content.drag(id, lx, ly); // the button is still down: the item owns the pointer
            return true;
        }
        let h = self.content.hit(lx, ly);
        std::mem::replace(&mut self.hover, h) != h
    }

    /// The pointer left the window; with the pointer captured (a slider held and dragged out) the button is still down and
    /// the item keeps it, until the button goes up.
    pub fn leave(&mut self, captured: bool) -> bool {
        if !captured {
            self.press = None;
        }
        self.ptr = None;
        self.hover.take().is_some()
    }

    #[must_use]
    pub const fn hovered(&self) -> Option<i32> {
        self.hover
    }

    /// A left click on item `id` as if the pointer were over it (the renderer plays a click with it).
    pub fn click_id(&mut self, id: i32) -> Cx {
        let mut cx = Cx { at: self.at, scale: self.scale, ..Cx::default() };
        self.hover = Some(id);
        self.content.click(id, Button::Left, &mut cx);
        cx
    }

    /// Puts the hover on an item (the keyboard does it; so does the renderer of previews).
    pub fn set_hover(&mut self, id: Option<i32>) {
        self.hover = id;
    }

    /// A mouse button went down at a client point.
    pub fn button(&mut self, x: i32, y: i32, b: Button) -> Cx {
        let mut cx = Cx { at: self.at, scale: self.scale, ..Cx::default() };
        if self.closing.is_some() {
            return cx;
        }
        self.ptr = Some((x, y));
        let (lx, ly) = self.local(x, y);
        cx.pointer = Some((lx, ly)); // a content that opens a menu of its own at the pointer needs the point, not only the item
        self.hover = self.content.hit(lx, ly);
        if let Some(id) = self.hover {
            self.press = Some(id);
            // an item that can be picked up waits for the button to come up before it counts the press as a click
            if b == Button::Left && self.content.grab(id, lx, ly) {
                return cx;
            }
            self.content.click(id, b, &mut cx);
            if b == Button::Left {
                self.content.drag(id, lx, ly); // a slider takes the value under the pointer at once
            }
        }
        cx
    }

    /// The button went up.
    pub fn release(&mut self) -> Cx {
        let mut cx = Cx { at: self.at, scale: self.scale, ..Cx::default() };
        if let Some(id) = self.press.take() {
            self.content.released(id, &mut cx);
            // what was dropped may have changed what lies under the pointer
            if let Some((x, y)) = self.ptr {
                let (lx, ly) = self.local(x, y);
                self.hover = self.content.hit(lx, ly);
            }
        }
        cx
    }

    /// An arrow key went down with Alt held: the content may move the hovered item with it; the hover stays on the item.
    pub fn alt_arrow(&mut self, vk: u32) -> Cx {
        let mut cx = Cx { at: self.at, scale: self.scale, alt: true, ..Cx::default() };
        let dir = match vk {
            VK_UP => Dir::Up,
            VK_DOWN => Dir::Down,
            VK_LEFT => Dir::Left,
            VK_RIGHT => Dir::Right,
            _ => return cx,
        };
        if self.closing.is_none() {
            self.content.alt_arrow(self.hover, dir, &mut cx);
        }
        cx
    }

    /// A button is held on an item (the host keeps the pointer captured).
    #[must_use]
    pub const fn pressed(&self) -> bool {
        self.press.is_some()
    }

    /// A key went down; Esc closes, arrows move the hover, Enter and Space click it.
    pub fn key(&mut self, vk: u32, mods: Mods) -> Cx {
        let mut cx = Cx { at: self.at, scale: self.scale, mods, ..Cx::default() };
        if self.closing.is_some() || self.content.key(vk, &mut cx) {
            return cx;
        }
        let dir = match vk {
            VK_UP => Some(Dir::Up),
            VK_DOWN | VK_TAB => Some(Dir::Down),
            VK_LEFT => Some(Dir::Left),
            VK_RIGHT => Some(Dir::Right),
            VK_HOME => Some(Dir::First),
            VK_END => Some(Dir::Last),
            _ => None,
        };
        match (vk, dir) {
            (VK_ESCAPE, _) => {
                if !self.content.escape() {
                    cx.close();
                }
            }
            (VK_RETURN, _) => self.content.enter(self.hover, mods, &mut cx),
            (VK_SPACE, _) if self.content.typing() => {}
            (VK_SPACE, _) => {
                if let Some(id) = self.hover {
                    self.content.click(id, Button::Left, &mut cx);
                }
            }
            (_, Some(d)) => {
                if let Some(id) = self.content.nav(self.hover, d) {
                    self.hover = Some(id);
                }
            }
            _ => {}
        }
        cx
    }

    /// A typed character.
    pub fn text(&mut self, ch: char) -> Cx {
        let mut cx = Cx::default();
        if self.closing.is_none() && (ch >= ' ' || matches!(ch, '\u{1}' | '\u{8}')) {
            self.content.text(ch, &mut cx);
        }
        cx
    }

    /// The wheel turned with the pointer at a client point.
    pub fn wheel(&mut self, x: i32, y: i32, up: bool) {
        if self.closing.is_none() {
            let (lx, ly) = self.local(x, y);
            self.content.wheel(lx, ly, up);
        }
    }

    /// Files were dropped on the window.
    pub fn files(&mut self, paths: Vec<String>) -> Cx {
        let mut cx = Cx::default();
        if self.closing.is_none() {
            self.content.files(paths, &mut cx);
        }
        cx
    }

    /// Starts the exit (or ends it at once when the mockup has none). Returns false if it was already closing.
    pub fn close(&mut self, now: u64) -> bool {
        if self.closing.is_some() {
            return false;
        }
        let p = self.entry_progress(now);
        self.exit = self.content.exit(); // a panel with pages leaves from the size it has now
        self.closing = Some((now, p));
        self.hover = None;
        self.press = None;
        true
    }

    /// The tooltip of the hovered item and the place it wants: above the box (device pixels along the bar).
    #[must_use]
    pub fn tip(&self) -> Option<(String, i32, i32)> {
        let id = self.hover?;
        let (text, r) = self.content.tip(id)?;
        let s = self.scale;
        let top = if self.content.tip_at_item(id) { (r.y * s).round() as i32 } else { 0 };
        Some((text, self.at.0 + ((r.cx()) * s).round() as i32, self.at.1 + top))
    }

    /// The caret of the content's text field (a [`winrust_ui::widgets::field`]) in the window's DIPs, for the IME, and the scale.
    #[must_use]
    pub fn ime_caret(&self) -> Option<(Rect, f32)> {
        let (ix, iy) = self.inset();
        self.mo.hits.caret.map(|r| (r.shift(ix, iy), self.scale))
    }

    fn entry_progress(&self, now: u64) -> f32 {
        let (dur, delay) = anim::timing(style::anim(), self.entry.dur, 0);
        if dur == 0 {
            return 1.0;
        }
        let t = now.saturating_sub(self.t0 + u64::from(delay)) as f32 / dur as f32;
        self.entry.ease.ease(t.clamp(0.0, 1.0))
    }

    /// Whether anything is still moving.
    #[must_use]
    pub fn busy(&self, now: u64) -> bool {
        let age = now.saturating_sub(self.t0);
        let (edur, _) = anim::timing(style::anim(), self.entry.dur.max(self.content.settle()), 0);
        self.closing.is_some() || age < u64::from(edur) || self.mo.running(now) || self.content.animating(now) || self.cap.is_some()
    }

    fn origin(&self, o: Origin) -> (f32, f32) {
        match o {
            Origin::Frac(fx, fy) => (fx * self.size.0, fy * self.size.1),
            Origin::Px(x, y) => (x, y),
            Origin::Button => button_origin_of(self.side, self.button, self.at, self.size, self.scale),
        }
    }

    /// The pose now, and how open it is (1 at rest, 0 gone).
    fn pose(&self, now: u64) -> (Pose, f32) {
        let r = self.look.radius;
        let from_entry = |p: f32| Pose::lerp(self.entry.from, Pose::REST, p, r);
        match self.closing {
            None => {
                let p = self.entry_progress(now);
                (from_entry(p), p)
            }
            Some((tc, p0)) => {
                let (dur, delay) = anim::timing(style::anim(), self.exit.dur, 0);
                let t = if dur == 0 { 1.0 } else { (now.saturating_sub(tc + u64::from(delay)) as f32 / dur as f32).clamp(0.0, 1.0) };
                let e = self.exit.ease.ease(t);
                (Pose::lerp(from_entry(p0), self.exit.to, e, r), p0 * (1.0 - e))
            }
        }
    }

    /// The content took another box: the panel keeps to its side of the bar, the window and its shadow follow.
    fn resize(&mut self, (w, h): (f32, f32)) {
        let s = self.scale;
        let (bw, bh) = ((w * s).round() as i32, (h * s).round() as i32);
        let size = (bw as f32 / s, bh as f32 / s);
        if size == self.size {
            return;
        }
        self.size = size;
        self.reposition(bw, bh);
    }

    /// Places a box of `bw`x`bh` device pixels against the bar again (the size or the bar changed). The windows stay as they are
    /// while the box fits in them; a box that outgrows them (or a bar that moved) gets windows of its own size.
    fn reposition(&mut self, bw: i32, bh: i32) {
        let s = self.scale;
        self.at = place_box(&self.anchor, (bw, bh), self.place, s);
        let m_px = (self.m * s).round() as i32;
        let room = (self.win.0 + m_px, self.win.1 + m_px, self.win.2 - 2 * m_px, self.win.3 - 2 * m_px);
        let fits = self.at.0 >= room.0 && self.at.1 >= room.1 && self.at.0 + bw <= room.0 + room.2 && self.at.1 + bh <= room.1 + room.3;
        if !fits {
            self.win = (self.at.0 - m_px, self.at.1 - m_px, bw + 2 * m_px, bh + 2 * m_px);
            self.sh = shadow_room(&self.look, self.win, s);
        }
        self.shade_geometry = None; // the shadow is painted anew on the next frame
        if let Some((x, y)) = self.ptr {
            let (lx, ly) = self.local(x, y);
            self.hover = self.content.hit(lx, ly);
        }
    }

    /// The bar moved (the user changed its side or size): the panel follows it.
    pub fn set_anchor(&mut self, a: Anchor) {
        self.anchor = a;
        self.button = a.button;
        self.side = a.side;
        let (bw, bh) = ((self.size.0 * self.scale).round() as i32, (self.size.1 * self.scale).round() as i32);
        self.reposition(bw, bh);
    }

    fn finished(&self, now: u64) -> bool {
        let Some((tc, _)) = self.closing else { return false };
        let (dur, delay) = anim::timing(style::anim(), self.exit.dur, 0);
        now >= tc + u64::from(dur) + u64::from(delay)
    }

    /// Moves everything to `now` and paints both surfaces.
    pub fn frame(&mut self, g: &mut Gfx, now: u64) -> Shown {
        self.mo.mode = Some(style::anim());
        if let Some(sz) = self.content.resized(g, now) {
            self.resize(sz);
        }
        let (pose, _open) = self.pose(now);
        let (w, full_h) = self.size;
        let h = self.content.extent().map_or(full_h, |e| e.min(full_h));
        let (mx, my) = self.inset();
        let s = self.scale;
        let (o_in, o_out) = (self.origin(self.entry.origin), self.origin(self.exit.origin));
        let (ox, oy) = if self.closing.is_some() { o_out } else { o_in };
        let look = self.look;
        let age = now.saturating_sub(self.t0);
        let leaving = self.closing.map_or(0, |(tc, _)| now.saturating_sub(tc).max(1));
        let (win, hover, press) = (self.win, self.hover, self.press);

        // Match the visible body, not its eventual resting rectangle. Reuse
        // the corner/edge shadow bitmaps under the same transform as content.
        // At rest (or on an opacity-only transition) this still paints once.
        let cards = self.content.cards();
        let mut shadow_ready = true;
        if self.sh.2 > 0 {
            let (px, py) = ((self.at.0 - self.sh.0) as f32 / s, (self.at.1 - self.sh.1) as f32 / s);
            let geometry = shadow_geometry(&cards, (w, h), look.radius, &pose, (px, py), (ox, oy));
            if self.shade_geometry.as_ref() != Some(&geometry) || !self.shade.is_current() {
                let (sw, sh) = (self.sh.2, self.sh.3);
                shadow_ready = g.paint(&mut self.shade, sw, sh, |c| {
                    c.transformed(geometry.origin.0, geometry.origin.1, geometry.k, geometry.dx, geometry.dy, |c| {
                        for (r, radius) in &geometry.parts {
                            c.shadow(*r, *radius, look.shadow.dy, look.shadow.blur, look.shadow.color);
                            c.ring(r.inset(-1.0), *radius + 1.0, 1.0, look.ring_out);
                        }
                        for (r, radius) in &geometry.parts {
                            c.erase(*r, *radius);
                        }
                    });
                }).is_ok() && self.shade.is_current() && self.shade.size() == (sw, sh);
                if shadow_ready {
                    self.shade_geometry = Some(geometry);
                    self.shade_gen = self.shade_gen.wrapping_add(1);
                } else {
                    self.shade_geometry = None;
                }
            }
        }

        // the sheet that dims the screen: painted once, its opacity comes and goes with the panel
        let scrim = self.look.scrim.map(|sc| {
            if !self.scrim_done || !self.scrim.is_current() {
                let (sw, sh) = (self.screen.0, self.screen.1);
                self.scrim_done = g.paint(&mut self.scrim, sw, sh, |c| c.fill(Rect::new(0.0, 0.0, sw as f32 / s, sh as f32 / s), 0.0, sc.color)).is_ok()
                    && self.scrim.is_current() && self.scrim.size() == (sw, sh);
            }
            let fade = |ms: u32, t: u64| {
                let (dur, _) = anim::timing(style::anim(), ms, 0);
                if dur == 0 { 1.0 } else { EASE.ease((t as f32 / dur as f32).clamp(0.0, 1.0)) }
            };
            let k = match self.closing {
                None => fade(sc.fade_in, age),
                Some((tc, _)) => fade(sc.fade_in, tc.saturating_sub(self.t0)) * (1.0 - fade(sc.fade_out, now.saturating_sub(tc))),
            };
            ((self.origin.0, self.origin.1, self.screen.0, self.screen.1), (255.0 * k).round() as u8)
        });

        // Search's exit changes only whole-window opacity once its entry has settled.
        // Freeze its last exit frame; input is already disabled while closing.
        let fade_only = self.id == Id::Search && self.closing.is_some_and(|(tc, _)|
            tc.saturating_sub(self.t0) >= u64::from(self.entry.dur.max(self.content.settle())));
        let paint = !fade_only || !self.fade_cached || !self.surf.is_current();
        let Self { content, mo, cap, cap_kept, glass, surf, .. } = self;
        let painted = if paint { g.paint(surf, win.2, win.3, |c| {
            if let Some((px, (cx, cy, cw, ch))) = cap.take() {
                *glass = c.glass(&px, cw, ch, look.blur, look.saturate).map(|p| (p, cx, cy));
                // kept to bake the glass again after a lost device, but not a full-screen grab (15 MB held for a rare event):
                // such a panel falls back to its opaque tint
                if i64::from(cw) * i64::from(ch) <= 2_000_000 {
                    *cap_kept = Some((px, (cx, cy, cw, ch)));
                }
            } else if glass.as_ref().is_some_and(|(p, ..)| c.picture_stale(p)) {
                *glass = cap_kept.as_ref().and_then(|(px, (cx, cy, cw, ch))| c.glass(px, *cw, *ch, look.blur, look.saturate).map(|p| (p, *cx, *cy)));
            }
            let mut f = Frame { now, age, leaving, hover, press, size: (w, h), opacity: pose.opacity, mo };
            let clip = pose.clip.map_or(Rect::new(mx, my, w, h), |i| Rect::new(mx + i.left, my + i.top, w - i.left - i.right, h - i.top - i.bottom));
            let radius = pose.clip.map_or(look.radius, |i| i.radius);
            let xf = Xf { cx: mx + ox, cy: my + oy, k: pose.k, dx: pose.dx, dy: pose.dy };
            c.faded(1.0, |c| {
                if cards.is_empty() {
                c.masked(clip, radius, xf, |c| {
                    if let Some((p, gx, gy)) = glass.as_ref() {
                        c.picture(p, (*gx - win.0) as f32 / s, (*gy - win.1) as f32 / s);
                    }
                    c.transformed(0.0, 0.0, 1.0, mx, my, |c| {
                        c.transformed(ox, oy, pose.k, pose.dx, pose.dy, |c| {
                            let tint = if glass.is_some() { look.tint } else { look.tint.alpha(look.tint.a.max(0.97)) };
                            c.fill(Rect::new(0.0, 0.0, w, h), look.radius, tint);
                            c.ring(Rect::new(0.0, 0.0, w, h), look.radius, 1.0, look.ring_in);
                            c.inset_edge(Rect::new(0.0, 0.0, w, h), look.radius, 1.0, look.top_light);
                            content.draw(c, &mut f);
                        });
                    });
                });
                } else {
                    // several cards: each is glass of its own, the content draws inside them
                    for k in &cards {
                        c.masked(Rect::new(mx + k.x, my + k.y, k.w, k.h), look.radius, xf, |c| {
                            if let Some((p, gx, gy)) = glass.as_ref() {
                                c.picture(p, (*gx - win.0) as f32 / s, (*gy - win.1) as f32 / s);
                            }
                            c.transformed(0.0, 0.0, 1.0, mx, my, |c| {
                                c.transformed(ox, oy, pose.k, pose.dx, pose.dy, |c| {
                                    let tint = if glass.is_some() { look.tint } else { look.tint.alpha(look.tint.a.max(0.97)) };
                                    c.fill(*k, look.radius, tint);
                                    c.ring(*k, look.radius, 1.0, look.ring_in);
                                });
                            });
                        });
                    }
                    c.transformed(0.0, 0.0, 1.0, mx, my, |c| c.transformed(ox, oy, pose.k, pose.dx, pose.dy, |c| content.draw(c, &mut f)));
                }
                c.transformed(0.0, 0.0, 1.0, mx, my, |c| c.transformed(ox, oy, pose.k, pose.dx, pose.dy, |c| content.overlay(c, &mut f)));
            });
        }).is_ok() } else { true };
        let surface_ready = painted && surf.is_current() && surf.size() == (win.2, win.3);
        self.fade_cached = fade_only && surface_ready;
        self.posed = Some((pose, (ox, oy)));
        let alpha = (255.0 * pose.opacity.clamp(0.0, 1.0)).round() as u8;
        // Opacity of the shadow and the actual panel must agree in every frame.
        // standing still: the box (rounded), not the room around it that the motion needed; the window has no per-pixel hit test
        // (not while the content changes its size: a region set now would cut the frame that is still on its way to the screen)
        let shape = (self.closing.is_none() && at_rest(&pose) && self.content.reach() <= 0.0 && !self.content.animating(now)).then(|| {
            let px = |d: f32| (d * s).round() as i32;
            Rgn { x: px(mx), y: px(my), w: px(w), h: px(h), r: px(look.radius) }
        });
        let shown = Shown {
            win: self.win,
            alpha,
            shadow: self.sh,
            shadow_alpha: if self.sh.2 > 0 { alpha } else { 0 },
            shadow_gen: self.shade_gen,
            ready: surface_ready && shadow_ready && (scrim.is_none() || self.scrim_done),
            scrim,
            shape,
            busy: self.busy(now),
            done: self.finished(now),
            pulse: if self.closing.is_some() { 0 } else { self.content.pulse() },
        };
        self.last = shown;
        shown
    }
}

/// Shadow source geometry in its own padded window. Each rectangle uses
/// the same origin, scale, translation and clip as the body's visible card.
#[derive(Clone, Debug, PartialEq)]
struct ShadowGeometry {
    parts: Vec<(Rect, f32)>,
    origin: (f32, f32),
    k: f32,
    dx: f32,
    dy: f32,
}
fn shadow_geometry(cards: &[Rect], (w, h): (f32, f32), radius: f32, pose: &Pose, (px, py): (f32, f32), (ox, oy): (f32, f32)) -> ShadowGeometry {
    let mut parts = Vec::new();
    let mut push = |r: Rect, radius: f32| {
        if r.w > 0.0 && r.h > 0.0 {
            parts.push((r.shift(px, py), radius.max(0.0).min(r.w.min(r.h) / 2.0)));
        }
    };
    if cards.is_empty() {
        if let Some(clip) = pose.clip {
            let x = clip.left.clamp(0.0, w);
            let y = clip.top.clamp(0.0, h);
            let right = (w - clip.right).clamp(0.0, w);
            let bottom = (h - clip.bottom).clamp(0.0, h);
            push(Rect::new(x, y, right - x, bottom - y), clip.radius);
        } else {
            push(Rect::new(0.0, 0.0, w, h), radius);
        }
    } else {
        // The multi-card renderer masks individually, not by the panel clip.
        for card in cards { push(*card, radius); }
    }
    ShadowGeometry { parts, origin: (px + ox, py + oy), k: pose.k, dx: pose.dx, dy: pose.dy }
}

/// The pose has settled (the box is where it rests, fully opaque, nothing of it clipped).
fn at_rest(p: &Pose) -> bool {
    let clip = p.clip.is_none_or(|c| c.top.abs() + c.right.abs() + c.bottom.abs() + c.left.abs() < 0.01);
    (p.opacity - 1.0).abs() < 1e-3 && p.dx.abs() < 0.01 && p.dy.abs() < 0.01 && (p.k - 1.0).abs() < 1e-3 && clip
}

/// The shadow window for a box (or the room a box moves in), device pixels: as far as the shadow reaches; none for a look
/// without a shadow (a full-screen dialog draws its own card's).
fn shadow_room(look: &Look, (x, y, w, h): (i32, i32, i32, i32), s: f32) -> (i32, i32, i32, i32) {
    if look.shadow.color.a <= 0.0 {
        return (0, 0, 0, 0);
    }
    let pad = ((look.shadow.blur / 2.0 * 3.0 + look.shadow.dy.abs() + 2.0) * s).ceil() as i32;
    (x - pad, y - pad, w + 2 * pad, h + 2 * pad)
}

/// The corner of the box nearest to its button, in the box's own coordinates (what `transform-origin: 100% 100%` means for a
/// panel that grows out of the button below it).
fn button_origin_of(side: Side, button: (i32, i32, i32, i32), at: (i32, i32), size: (f32, f32), s: f32) -> (f32, f32) {
    let (bx, by) = (((button.0 + button.2) as f32 / 2.0 - at.0 as f32) / s, ((button.1 + button.3) as f32 / 2.0 - at.1 as f32) / s);
    match side {
        Side::Bottom => (bx.clamp(0.0, size.0), size.1),
        Side::Left => (0.0, by.clamp(0.0, size.1)),
        Side::Right => (size.0, by.clamp(0.0, size.1)),
    }
}

fn button_origin(a: &Anchor, at: (i32, i32), size: (f32, f32), s: f32) -> (f32, f32) {
    button_origin_of(a.side, a.button, at, size, s)
}

/// The top left corner of a `size` px box next to its button.
fn place_box(a: &Anchor, size: (i32, i32), p: Place, s: f32) -> (i32, i32) {
    if let Along::Abs(x, y) = p.along {
        return (x, y);
    }
    // within the monitor, as if it stood at (0, 0); then moved to where it is
    let (ox, oy) = a.origin;
    let local = Anchor { button: (a.button.0 - ox, a.button.1 - oy, a.button.2 - ox, a.button.3 - oy), bar: (a.bar.0 - ox, a.bar.1 - oy, a.bar.2 - ox, a.bar.3 - oy), origin: (0, 0), ..*a };
    let (x, y) = place_in_monitor(&local, size, p, s);
    (x + ox, y + oy)
}

/// [`place_box`] on a monitor at the origin.
fn place_in_monitor(a: &Anchor, (w, h): (i32, i32), p: Place, s: f32) -> (i32, i32) {
    if p.along == Along::Fill {
        return (0, 0);
    }
    let gap = (p.gap * s).round() as i32;
    let (l, t, r, b) = a.button;
    let edge = (8.0 * s).round() as i32;
    let along = |lo: i32, hi: i32, len: i32, screen: i32| match p.along {
        Along::Center | Along::Top(_) => (lo + hi) / 2 - len / 2,
        Along::Start => lo,
        Along::End(past) => hi + (past * s).round() as i32 - len,
        Along::ScreenEnd => screen - gap - len,
        Along::Corner => lo,
        Along::Abs(..) => lo,
        Along::Fill => 0,
    };
    let middle = (a.screen.0 - w) / 2;
    // the screen's own place: the search box's top
    if let Along::Top(top) = p.along {
        return (middle.max(edge), (top * s).round() as i32);
    }
    let corner = p.along == Along::Corner;
    match a.side {
        Side::Bottom if corner => (gap.max(edge), a.bar.1 - gap - h),
        Side::Bottom => ((along(l, r, w, a.screen.0)).clamp(edge, (a.screen.0 - edge - w).max(edge)), a.bar.1 - gap - h),
        Side::Left if corner => (a.bar.2 + gap, (a.screen.1 - gap - h).max(edge)),
        Side::Right if corner => (a.bar.0 - gap - w, (a.screen.1 - gap - h).max(edge)),
        Side::Left => (a.bar.2 + gap, along(t, b, h, a.screen.1).clamp(edge, (a.screen.1 - edge - h).max(edge))),
        Side::Right => (a.bar.0 - gap - w, along(t, b, h, a.screen.1).clamp(edge, (a.screen.1 - edge - h).max(edge))),
    }
}

#[cfg(test)]
mod tests;
