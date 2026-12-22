//! An application window without the window: what the app draws, what the pointer is over, which item is pressed or focused, the
//! overlays in front, and what a click or a key does. [`crate::window`] feeds it Win32 messages; `--render` and the tests feed it
//! the same calls by hand, which is why an [`App`] never sees an `HWND`.

use std::path::PathBuf;

use crate::dblclick::{Click, DoubleClick, is_double};
use crate::frame::{Button, Cursor, Cx, Frame, Hits, Id, Mods, Motion, Req, Stand, WIN_CLOSE, WIN_MAX, WIN_MIN};
use crate::gfx::{Canvas, Rect, Rgba};
use crate::widgets::overlay::{OvKey, Overlays};
use winrust_common::style;

/// The corner radius of an application window (the mockups' `border-radius: 16px`); a maximized window has none.
pub const RADIUS: f32 = 16.0;
/// The strip along the edge of the window where the pointer resizes it, DIPs.
pub const EDGE: f32 = 6.0;

/// Ids of an app's own items are 0 and up; the window's buttons and the overlays use the negative ones.
/// An application: it draws itself and answers what happens to it. It is told nothing of windows, so it can be driven by tests.
pub trait App {
    fn title(&self) -> String;
    /// A transient, non-taskbar window. Outside mouse presses dismiss it.
    fn popup(&self) -> bool { false }
    /// Where a popup wants its top left corner on the screen (a text caret, say); `None` centres it on the monitor.
    /// A popup that stays above every other window, even the always-on-top ones.
    fn popup_topmost(&self) -> bool { false }
    /// A point of a popup (client DIPs) that drags the whole popup by its press.
    fn popup_grip(&self, _x: f32, _y: f32) -> bool { false }
    fn popup_anchor(&self) -> Option<(i32, i32)> { None }
    /// A job-owned popup may hide on Close and be revealed with the same HWND
    /// while its independent operation runs. It owns its own singleton guard;
    /// ordinary transient dialogs still close and use the session-wide guard.
    fn keep_popup_on_close(&self) -> bool { false }
    fn min_size(&self) -> (f32, f32) {
        (560.0, 380.0)
    }
    /// The only size of the window (the client area, DIPs), for an app whose window cannot be resized: no edge takes hold, there is no
    /// maximizing, and when the answer changes the window follows it, its top left corner staying where it is.
    fn fixed_size(&self) -> Option<(f32, f32)> {
        None
    }
    /// The height of the caption strip (the mockups' 48): what the empty part of it, without an item, does is drag the window.
    fn caption_height(&self) -> f32 {
        48.0
    }
    /// Draws the window's content into `c` (DIPs, `f.size` big) and names every item it has with `f.item`.
    fn draw(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>);
    /// A click: the button went down and up on item `id`; `(x, y)` is where it went up.
    fn click(&mut self, _id: Id, _b: Button, _x: f32, _y: f32, _cx: &mut Cx) {}
    /// The button went down on `id` (a slider takes hold, a field puts its caret).
    fn down(&mut self, _id: Id, _b: Button, _x: f32, _y: f32, _cx: &mut Cx) {}
    fn double(&mut self, _id: Id, _cx: &mut Cx) {}
    /// The pointer moved with the button held that went down on `id`.
    fn drag(&mut self, _id: Id, _x: f32, _y: f32, _cx: &mut Cx) {}
    fn release(&mut self, _id: Id, _cx: &mut Cx) {}
    /// The wheel, in notches (a notch is 1.0; a touchpad gives fractions); `id` is the item under the pointer.
    fn wheel(&mut self, _id: Option<Id>, _dx: f32, _dy: f32, _mods: Mods, _cx: &mut Cx) {}
    /// A key went down; true when the app used it (Tab, Enter and Space on a focused item are done by the window otherwise).
    fn key(&mut self, _vk: u32, _mods: Mods, _cx: &mut Cx) -> bool {
        false
    }
    /// Typed text: `WM_CHAR` (a surrogate pair joined) or what an IME composed.
    fn text(&mut self, _s: &str, _cx: &mut Cx) {}
    /// A menu row, a dialog button or Undo was chosen: `tag` is what the app named it with in `Cx::menu`/`dialog`.
    fn command(&mut self, _tag: u32, _choice: usize, _cx: &mut Cx) {}
    /// A message a worker thread posted with [`crate::window::post`] (`WM_APP + 1 ..= WM_APP + 99`).
    fn message(&mut self, _msg: u32, _wp: usize, _lp: isize, _cx: &mut Cx) {}
    /// Another process sent the window bytes with `WM_COPYDATA` (a second launch handing over its file): `tag` is the sender's
    /// `dwData`, `data` is its payload, valid for this call only. True when the app took it (the sender is told). Not asked
    /// of an empty or oversized (over [`COPYDATA_MAX`]) payload.
    fn copy_data(&mut self, _tag: usize, _data: &[u8], _cx: &mut Cx) -> bool {
        false
    }
    /// The timer of `Cx::wake_in` fired.
    fn wake(&mut self, _cx: &mut Cx) {}
    /// The pointer moved over the window, `(x, y)` in DIPs of the client area (also over the caption strip, which Windows counts as
    /// non-client), or left it (`None`): what an app needs to hide its controls while the pointer rests. A press that brings the pointer
    /// to a new place is told as a move first; the items under the pointer are for `click` and `drag`.
    fn pointer(&mut self, _at: Option<(f32, f32)>, _cx: &mut Cx) {}
    fn drag_over(&mut self, _paths: &[String], _x: f32, _y: f32) -> bool {
        false
    }
    /// Files were dropped on the window.
    fn drop(&mut self, _paths: Vec<String>, _x: f32, _y: f32, _cx: &mut Cx) {}
    /// The window is about to close; false refuses (unsaved work, a copy in progress).
    fn close(&mut self, _cx: &mut Cx) -> bool {
        true
    }
    /// The window got the keyboard focus (`on`) or lost it: what an app needs to look at its file again when it comes to the front.
    fn activate(&mut self, _on: bool, _cx: &mut Cx) {}
    /// The user signs out or the machine shuts down, and the process is ended right after: the app puts away what must not be lost.
    /// False asks Windows not to go on.
    fn end_session(&mut self, _cx: &mut Cx) -> bool {
        true
    }
    /// The window exists (its first frame is not drawn yet): `hwnd` is what a worker thread posts to ([`crate::window::post`]).
    fn start(&mut self, _hwnd: isize) {}
    /// The window is made and its first frame drawn, but not shown (a program that starts in the tray): the app shows it later.
    fn start_hidden(&self) -> bool {
        false
    }
    /// The wheel with the pointer's place in the window (DIPs): zooming about the pointer needs it. By default it is `wheel`.
    #[allow(clippy::too_many_arguments)]
    fn wheel_at(&mut self, id: Option<Id>, _x: f32, _y: f32, dx: f32, dy: f32, mods: Mods, cx: &mut Cx) {
        self.wheel(id, dx, dy, mods, cx);
    }
    /// What is dragged over the window left it without dropping.
    fn drag_leave(&mut self, _cx: &mut Cx) {}
    /// What a drop of `paths` would do, for the cursor ("Copy to ..", "Move to .."): `ctrl` is held. Copy unless the app says Move.
    fn drag_effect(&self, _paths: &[String], _ctrl: bool) -> DropFx {
        DropFx::Copy
    }
    /// What the drop itself answers the drag source (the cursor over the window is [`App::drag_effect`]). The same by default; an app
    /// that does the work later or itself answers [`DropFx::Handled`], so that the source is told nothing was moved.
    fn drop_effect(&self, paths: &[String], ctrl: bool) -> DropFx {
        self.drag_effect(paths, ctrl)
    }
    /// `--render`: the items the renderer clicks, one after the other, before it takes the picture (what a state of the design needs
    /// open: a menu, a toast).
    fn demo_clicks(&self) -> Vec<Id> {
        Vec::new()
    }
}

/// What dropping files on the window does (the drag's cursor says it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropFx {
    Copy,
    Move,
    /// Only as the answer of a drop: the app takes it from here, the source is told "nothing" and must take nothing away.
    Handled,
}

/// What Windows is told about a point of the window (`WM_NCHITTEST`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nc {
    Client,
    /// The empty part of the caption: it drags the window, a double click maximizes it.
    Caption,
    /// Over the maximize button: Windows 11 shows its Snap Layouts for it.
    MaxButton,
    Top,
    TopLeft,
    TopRight,
    Left,
    Right,
    Bottom,
    BottomLeft,
    BottomRight,
}

/// What the host must do that the core cannot.
pub enum HostReq {
    Title(String),
    Clipboard(String),
    Close,
    Wake(u32),
    Stand(Stand),
}

/// The most a `WM_COPYDATA` payload may be for the window to look at it (a list of paths is far smaller).
pub const COPYDATA_MAX: usize = 4 << 20;

/// What a click on a window button asks of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Minimize,
    ToggleMaximize,
    Close,
}

pub struct Core {
    pub app: Box<dyn App>,
    pub mo: Motion,
    pub ov: Overlays,
    /// The client area, DIPs, and its scale.
    pub size: (f32, f32),
    pub scale: f32,
    pub maximized: bool,
    /// A precisely aligned half-screen tile: square content without pretending to be maximized.
    pub tiled: bool,
    pub active: bool,
    pub hover: Option<Id>,
    press: Option<(Id, Button)>,
    pub pointer: Option<(f32, f32)>,
    last_click: Option<Click>,
    /// When and where the button that is down went down (the clock of the message, see `set_input`).
    pressed_at: (u64, u64, f32, f32),
    /// The time the next press or release was posted at, and the system's limits for a double click (the host says; see `set_input`).
    input_at: Option<u64>,
    dbl: DoubleClick,
    /// Until when (the clock of `draw`) the item under a pointer that stands still is looked up again after every frame: a wheel
    /// notch moves the content under it and Windows sends no mouse message for that.
    rehover_until: u64,
    cursor: Option<Cursor>,
    pub hwnd: isize,
    /// Shift and Ctrl at the last click or key: what the host tells it (`Cx::mods`).
    pub held: Mods,
    /// The key-down being handled is an auto-repeat of a key held down: what the host tells it, for the one call of `key` (`Cx::repeat`).
    pub repeating: bool,
    born: u64,
    redraw: bool,
    host: Vec<HostReq>,
}

impl Core {
    #[must_use]
    pub fn new(app: Box<dyn App>, size: (f32, f32), scale: f32, now: u64) -> Self {
        Self {
            app,
            mo: Motion::default(),
            ov: Overlays::default(),
            size,
            scale,
            maximized: false,
            tiled: false,
            active: true,
            hover: None,
            press: None,
            pointer: None,
            last_click: None,
            pressed_at: (0, 0, 0.0, 0.0),
            input_at: None,
            dbl: DoubleClick::DEFAULT,
            rehover_until: 0,
            cursor: None,
            hwnd: 0,
            held: Mods::default(),
            repeating: false,
            born: now,
            redraw: false,
            host: Vec::new(),
        }
    }

    fn cx(&self) -> Cx {
        Cx { scale: self.scale, hwnd: self.hwnd, focus: self.mo.hits.focus, mods: self.held, pointer: self.pointer, ..Cx::default() }
    }

    pub fn hits(&self) -> &Hits {
        &self.mo.hits
    }

    /// Draws one frame: the app, the overlays, then the window's own shape (round corners, the hairline ring).
    pub fn draw(&mut self, c: &mut Canvas<'_>, now: u64) {
        self.mo.mode = Some(style::anim());
        self.mo.hits.clear();
        self.mo.due = None;
        self.mo.maximized = self.maximized;
        self.mo.active = self.active;
        self.mo.menu_open = self.ov.menu_open();
        let (w, h) = self.size;
        let mut f = Frame { now, age: now.saturating_sub(self.born), leaving: 0, hover: self.hover, press: self.press.map(|p| p.0), size: self.size, opacity: 1.0, mo: &mut self.mo };
        self.app.draw(c, &mut f);
        self.ov.draw(c, &mut f, Rect::new(0.0, 0.0, w, h), now);
        let win = Rect::new(0.0, 0.0, w, h);
        if !self.maximized && !self.tiled {
            c.round_corners(win, RADIUS);
            c.ring(win, RADIUS, 1.0, Rgba::white(0.08));
        }
        self.mo.sweep(now);
        self.redraw = false;
        // The content glides under a pointer that has not moved: what is under it now is what it hovers and what a click would hit.
        if now < self.rehover_until
            && self.press.is_none()
            && let Some((x, y)) = self.pointer
        {
            let over = self.mo.hits.at(x, y).map(|h| h.id);
            if over != self.hover {
                self.hover = over;
                self.sync_tip(now);
                self.redraw = true;
            }
        }
    }

    /// Frames must go on: something moves.
    #[must_use]
    pub fn wants_frames(&self, now: u64) -> bool {
        self.redraw || self.mo.running(now) || self.ov.animating(now, self.mo.mode.unwrap_or(style::Anim::Full))
    }

    /// The time a frame is due though nothing moves (a hint's delay, a toast's end).
    #[must_use]
    pub fn deadline(&self, now: u64) -> Option<u64> {
        match (self.ov.deadline(now), self.mo.due.filter(|&d| d > now)) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// Where the focused text field's caret is, in DIPs of the client (the IME puts its windows there).
    #[must_use]
    pub fn ime_caret(&self) -> Option<Rect> {
        self.mo.hits.caret
    }

    /// An `invalidate` has not been answered with a frame yet.
    pub fn take_redraw(&mut self) -> bool {
        std::mem::take(&mut self.redraw)
    }

    pub fn take_host(&mut self) -> Vec<HostReq> {
        std::mem::take(&mut self.host)
    }

    pub fn ask_redraw(&mut self) {
        self.redraw = true;
    }

    // -----------------------------------------------------------------------------------------------------------------
    // the pointer

    fn sync_tip(&mut self, now: u64) {
        let tip = self.hover.and_then(|id| self.mo.hits.get(id)).and_then(|h| h.tip.clone().map(|t| (h.id, t, h.r)));
        self.ov.set_tip(tip, now);
    }

    /// The pointer is at `(x, y)` DIPs of the client; true when something changed that needs a frame.
    pub fn pointer_move(&mut self, x: f32, y: f32, now: u64) -> bool {
        self.pointer = Some((x, y));
        self.cursor = None;
        let over = self.mo.hits.at(x, y).map(|h| h.id);
        let mut changed = over != self.hover;
        if changed {
            self.hover = over;
            self.ov.hover(over, now);
            self.sync_tip(now);
        }
        self.tell_pointer(Some((x, y)), now);
        if let Some((id, _)) = self.press.filter(|p| p.0 >= 0) {
            let mut cx = self.cx();
            self.app.drag(id, x, y, &mut cx);
            self.finish(cx, now);
            changed = true;
        }
        changed
    }

    /// The app is told where the pointer is, or that it is gone.
    fn tell_pointer(&mut self, at: Option<(f32, f32)>, now: u64) {
        let mut cx = self.cx();
        self.app.pointer(at, &mut cx);
        self.finish(cx, now);
    }

    /// The pointer moved over the caption strip, which Windows counts as non-client: the app is told, the hover is not touched (nothing
    /// there is an item, and the system's messages for it are not the client's).
    pub fn pointer_in_caption(&mut self, x: f32, y: f32, now: u64) {
        self.tell_pointer(Some((x, y)), now);
    }

    /// The pointer left the non-client part it was in. If it went into the client area, the client's own move has told the app already
    /// (and `pointer` says so); otherwise it is out of the window and the app is told so. `pointer_leave` is the client area's own leave,
    /// which is also what crossing into the caption strip looks like (the strip's move follows it).
    pub fn pointer_gone(&mut self, now: u64) {
        if self.pointer.is_none() {
            self.tell_pointer(None, now);
        }
    }

    /// The pointer left the window.
    pub fn pointer_leave(&mut self, now: u64) -> bool {
        self.pointer = None;
        let changed = self.hover.take().is_some();
        if changed {
            self.ov.hover(None, now);
            self.sync_tip(now);
        }
        self.tell_pointer(None, now);
        changed
    }

    /// The pointer is over a window button that Windows owns (the non-client maximize button): the same hover, from another message.
    pub fn set_hover(&mut self, id: Option<Id>, now: u64) -> bool {
        if self.hover == id {
            return false;
        }
        self.hover = id;
        self.sync_tip(now);
        true
    }

    pub fn set_press(&mut self, id: Option<Id>) {
        self.press = id.map(|i| (i, Button::Left));
    }

    #[must_use]
    pub fn pressed(&self) -> Option<Id> {
        self.press.map(|p| p.0)
    }

    /// What the host knows of the press or release it is about to hand over: when the message was posted (on `now`'s clock; a busy
    /// window handles it later) and the system's double-click limits. Without it the click is taken to be at `now`, as before.
    pub fn set_input(&mut self, posted: u64, dbl: DoubleClick) {
        self.input_at = Some(posted);
        self.dbl = dbl;
    }

    pub fn down(&mut self, b: Button, x: f32, y: f32, now: u64) {
        self.pressed_at = (self.input_at.take().unwrap_or(now), now, x, y);
        self.pointer_move(x, y, now);
        let id = self.hover;
        self.press = id.map(|i| (i, b));
        self.mo.hits.focus_visible = false;
        if b == Button::Left {
            self.mo.hits.focus = id.filter(|&i| self.mo.hits.get(i).is_some_and(|h| h.focusable));
        }
        if let Some(id) = id.filter(|&i| i >= 0) {
            let mut cx = self.cx();
            self.app.down(id, b, x, y, &mut cx);
            self.finish(cx, now);
        }
        self.ov.set_tip(None, now);
    }

    /// The button went up; the window action a click on one of the window's own buttons asks for.
    pub fn up(&mut self, b: Button, x: f32, y: f32, now: u64) -> Option<Act> {
        self.input_at = None;
        let (pid, pb) = self.press.take()?;
        let over = self.mo.hits.at(x, y).map(|h| h.id);
        if pid >= 0 {
            let mut cx = self.cx();
            self.app.release(pid, &mut cx);
            self.finish(cx, now);
        }
        if over != Some(pid) {
            return None;
        }
        match pid {
            WIN_MIN => return Some(Act::Minimize),
            WIN_MAX => return Some(Act::ToggleMaximize),
            WIN_CLOSE => return Some(Act::Close),
            _ => {}
        }
        if Overlays::owns(pid) {
            // Review dialogs require an intentional primary-button click.
            // Keep right-click menu/toast behavior unchanged.
            if self.ov.modal() && !self.ov.menu_open() && (pb != Button::Left || b != Button::Left) {
                self.redraw = true;
                return None;
            }
            if let Some((tag, choice)) = self.ov.click(pid, now) {
                self.command(tag, choice, now);
            }
            self.redraw = true;
            return None;
        }
        let mut cx = self.cx();
        self.app.click(pid, pb, x, y, &mut cx);
        let click = Click { id: pid, b: pb, at: self.pressed_at.0, seen: self.pressed_at.1, x: self.pressed_at.2, y: self.pressed_at.3 };
        if pb == Button::Left && is_double(self.last_click, click, self.dbl) {
            self.app.double(pid, &mut cx);
            self.last_click = None;
        } else {
            self.last_click = Some(click);
        }
        self.finish(cx, now);
        self.redraw = true;
        None
    }

    /// Wheel notches over the window (positive `dy` scrolls up, as the wheel reports it).
    pub fn wheel(&mut self, dx: f32, dy: f32, mods: Mods, now: u64) {
        self.held = mods;
        if self.ov.modal() {
            return;
        }
        let id = self.hover.filter(|&i| !Overlays::owns(i));
        let (x, y) = self.pointer.unwrap_or_default();
        let mut cx = self.cx();
        self.app.wheel_at(id, x, y, dx, dy, mods, &mut cx);
        self.finish(cx, now);
        self.rehover_until = now + 400;
        self.redraw = true;
    }

    // -----------------------------------------------------------------------------------------------------------------
    // the keyboard

    fn command(&mut self, tag: u32, choice: usize, now: u64) {
        let mut cx = self.cx();
        self.app.command(tag, choice, &mut cx);
        self.finish(cx, now);
    }

    /// A key went down; true when it was used.
    pub fn key(&mut self, vk: u32, mods: Mods, alt: bool, now: u64) -> bool {
        self.held = mods;
        const TAB: u32 = 0x09;
        const ENTER: u32 = 0x0D;
        const ESC: u32 = 0x1B;
        const SPACE: u32 = 0x20;
        match self.ov.key(vk, now) {
            OvKey::Command(tag, choice) => {
                self.command(tag, choice, now);
                self.redraw = true;
                return true;
            }
            OvKey::Taken => {
                self.redraw = true;
                return true;
            }
            OvKey::Pass => {}
        }
        let mut cx = self.cx();
        cx.alt = alt;
        cx.repeat = self.repeating;
        let used = self.app.key(vk, mods, &mut cx);
        self.finish(cx, now);
        if used {
            self.redraw = true;
            return true;
        }
        let order: Vec<Id> = self.mo.hits.tab_order().collect();
        match vk {
            TAB if !order.is_empty() => {
                let at = self.mo.hits.focus.and_then(|f| order.iter().position(|&i| i == f));
                let n = order.len();
                let to = match (at, mods.shift) {
                    (None, false) => 0,
                    (None, true) => n - 1,
                    (Some(i), false) => (i + 1) % n,
                    (Some(i), true) => (i + n - 1) % n,
                };
                self.mo.hits.focus = Some(order[to]);
                self.mo.hits.focus_visible = true;
            }
            ENTER | SPACE if self.mo.hits.focus.is_some() => {
                let id = self.mo.hits.focus.unwrap_or_default();
                self.mo.hits.focus_visible = true;
                if let Some(r) = self.mo.hits.get(id).map(|h| h.r) {
                    let mut cx = self.cx();
                    self.app.click(id, Button::Left, r.cx(), r.cy(), &mut cx);
                    self.finish(cx, now);
                }
            }
            ESC if self.mo.hits.focus.is_some() => self.mo.hits.focus = None,
            _ => return false,
        }
        self.redraw = true;
        true
    }

    pub fn text(&mut self, s: &str, now: u64) {
        if self.ov.modal() {
            return;
        }
        let mut cx = self.cx();
        self.app.text(s, &mut cx);
        self.finish(cx, now);
        self.redraw = true;
    }

    pub fn message(&mut self, msg: u32, wp: usize, lp: isize, now: u64) {
        let mut cx = self.cx();
        self.app.message(msg, wp, lp, &mut cx);
        self.finish(cx, now);
    }

    /// A `WM_COPYDATA` payload from another process: whether the app took it (an empty or oversized one is refused unseen).
    pub fn copy_data(&mut self, tag: usize, data: &[u8], now: u64) -> bool {
        if data.is_empty() || data.len() > COPYDATA_MAX {
            return false;
        }
        let mut cx = self.cx();
        let taken = self.app.copy_data(tag, data, &mut cx);
        self.finish(cx, now);
        taken
    }

    pub fn wake(&mut self, now: u64) {
        let mut cx = self.cx();
        self.app.wake(&mut cx);
        self.finish(cx, now);
    }

    pub fn files(&mut self, paths: Vec<String>, x: f32, y: f32, now: u64) {
        let mut cx = self.cx();
        App::drop(self.app.as_mut(), paths, x, y, &mut cx);
        self.finish(cx, now);
        self.redraw = true;
    }

    /// Files are dragged over the window at `(x, y)` DIPs (the first time or again): whether the app takes them.
    pub fn drag_over(&mut self, paths: &[String], x: f32, y: f32) -> bool {
        let ok = self.app.drag_over(paths, x, y);
        self.redraw = true;
        ok
    }

    /// What was dragged over the window left it.
    pub fn drag_leave(&mut self, now: u64) {
        let mut cx = self.cx();
        self.app.drag_leave(&mut cx);
        self.finish(cx, now);
        self.redraw = true;
    }

    /// The window was asked to close: whether the app agrees.
    pub fn may_close(&mut self, now: u64) -> bool {
        let mut cx = self.cx();
        let ok = self.app.close(&mut cx);
        self.finish(cx, now);
        ok
    }

    /// The window got or lost the keyboard focus.
    pub fn activate(&mut self, on: bool, now: u64) {
        self.active = on;
        let mut cx = self.cx();
        self.app.activate(on, &mut cx);
        self.finish(cx, now);
    }

    /// The session ends: whether the app lets it.
    pub fn end_session(&mut self, now: u64) -> bool {
        let mut cx = self.cx();
        let ok = self.app.end_session(&mut cx);
        self.finish(cx, now);
        ok
    }

    /// Does what the app asked for in `cx`.
    pub fn finish(&mut self, cx: Cx, now: u64) {
        for r in cx.reqs {
            match r {
                Req::Invalidate => self.redraw = true,
                Req::Menu { tag, items, at } => {
                    self.ov.open_menu(tag, items, at, now);
                    self.redraw = true;
                }
                Req::Toast { text, undo, label, bottom } => {
                    self.ov.show_toast_labelled(text, undo, label, bottom, now);
                    self.redraw = true;
                }
                Req::Dialog { tag, dialog } => {
                    self.ov.open_dialog(tag, dialog, now);
                    self.redraw = true;
                }
                Req::Focus(id) => {
                    self.mo.hits.focus = Some(id);
                    self.mo.hits.focus_visible = true;
                    self.redraw = true;
                }
                Req::Cursor(c) => self.cursor = Some(c),
                Req::Title(t) => self.host.push(HostReq::Title(t)),
                Req::Clipboard(t) => self.host.push(HostReq::Clipboard(t)),
                Req::Wake(ms) => self.host.push(HostReq::Wake(ms)),
                Req::Stand(s) => self.host.push(HostReq::Stand(s)),
                Req::Close => self.host.push(HostReq::Close),
            }
        }
        if cx.close {
            self.host.push(HostReq::Close);
        }
        if let Some(f) = cx.then {
            f();
        }
    }

    /// The cursor over the pointer now.
    #[must_use]
    pub fn cursor(&self) -> Cursor {
        self.cursor.or_else(|| self.pointer.and_then(|(x, y)| self.mo.hits.at(x, y)).map(|h| h.cursor)).unwrap_or_default()
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Windows' questions

    /// What `WM_NCHITTEST` answers for a point of the client area (DIPs). `edges` makes the resize strip run along all four
    /// sides; the window keeps Windows' own invisible borders on three of them, so only the top needs one of ours.
    #[must_use]
    pub fn nc_test(&self, x: f32, y: f32, edges: bool) -> Nc {
        let (w, h) = self.size;
        if !self.maximized && self.app.fixed_size().is_none() {
            let (l, r, t, b) = (x < EDGE && edges, x >= w - EDGE && edges, y < EDGE, y >= h - EDGE && edges);
            match (l, r, t, b) {
                (true, _, true, _) => return Nc::TopLeft,
                (_, true, true, _) => return Nc::TopRight,
                (true, _, _, true) => return Nc::BottomLeft,
                (_, true, _, true) => return Nc::BottomRight,
                (true, ..) => return Nc::Left,
                (_, true, ..) => return Nc::Right,
                (_, _, true, _) => {
                    return if x < EDGE {
                        Nc::TopLeft
                    } else if x >= w - EDGE {
                        Nc::TopRight
                    } else {
                        Nc::Top
                    };
                }
                (.., true) => return Nc::Bottom,
                _ => {}
            }
        }
        match self.mo.hits.at(x, y) {
            Some(h) if h.id == WIN_MAX => Nc::MaxButton,
            Some(_) => Nc::Client,
            None if y < self.app.caption_height() => Nc::Caption,
            None => Nc::Client,
        }
    }
}

/// Where a window of this app remembers its place: `%LOCALAPPDATA%\WinRust\<name>.place` (the app picks the name).
#[must_use]
pub fn place_path(name: &str) -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("WinRust").join(format!("{name}.place")))
}

#[cfg(test)]
#[path = "core_tests.rs"]
mod tests;
