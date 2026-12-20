//! The player's window: an [`App`] of `winrust-ui`. It owns the model (`Player`) and the engine, works out where every part of the
//! window is (`layout`), and hands the drawing and the pointer to the part's own file. It never sees a window itself, so `--render`,
//! `--bench` and the tests run it with none. Step 3.1 makes it run the model's `Fx` against the engine (PLAN 3.2).
//!
//! What each part file has, and all that the later steps fill. Nobody needs to edit this file for a part:
//!
//! ```text
//! stage.rs  controls.rs  top.rs  popovers.rs  side.rs  mini.rs  each have
//!     pub fn draw(c: &mut Canvas<'_>, f: &mut Frame<'_>, lay: &Layout, p: &Player, art: &Art)
//!     pub fn hit(id: Id, ev: Ev, lay: &Layout, p: &Player) -> Option<Cmd>
//! and two parts have a second layer, drawn later:
//!     stage::draw_over(..same as draw..)     the drop overlay and the toast, over the controls and the popovers
//!     top::draw_buttons(..same as draw..)    the window buttons, over the side panel
//! ```
//!
//! * `draw` paints the part inside its rectangle of `lay` (`look` has every number) and names what the pointer can take with
//!   `f.item(id, rect)`. A part's ids are `ids::<PART> + n`, a thousand to each part: the id alone says whose `hit` is asked.
//! * `hit` is told what happened to one of the part's own items and answers with the command for the model, or `None`. It changes
//!   nothing itself; what must be remembered between events (a drag) is in the model (`Player::dragging`).
//! * The window buttons are the host's: `top::draw_buttons` names them `WIN_MIN`, `WIN_MAX`, `WIN_CLOSE` and the host acts on them.
//! * The order of a frame, bottom to top: `stage::draw`, `top::draw`, `controls::draw`, `popovers::draw`, `mini::draw`,
//!   `stage::draw_over`, `side::draw`, `top::draw_buttons`.
use std::collections::HashMap;
use std::path::PathBuf;

use winrust_ui::{
    anim,
    core::App,
    frame::{Button, Cx, Frame, Id, Mods},
    gfx::{Align, Canvas, Picture, Rect},
    widgets::{caption, look as ui_look, picker::Choice},
};

use crate::look;
use crate::model::Player;
use crate::types::{Cmd, Fx, Ms, Pixels, Pop, Settings, Stand};

pub mod controls;
pub mod demo;
mod intake;
mod live;
pub mod mini;
pub mod popovers;
pub mod selftest;
pub mod side;
pub mod stage;
pub mod top;

pub use live::Paths;

/// The first id of each part; a part names its items `BASE + n` with `n` under a thousand.
pub mod ids {
    use winrust_ui::frame::Id;
    pub const STAGE: Id = 1000;
    pub const TOP: Id = 2000;
    pub const CONTROLS: Id = 3000;
    pub const POPOVERS: Id = 4000;
    pub const SIDE: Id = 5000;
    pub const MINI: Id = 6000;
}

/// What happened to an item, as its part's `hit` is told. Positions are DIPs of the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ev {
    /// The left button went down and up on it.
    Click { x: f32, y: f32 },
    /// The left button went down on it.
    Down { x: f32, y: f32 },
    /// The pointer moved with the button held since `Down`.
    Drag { x: f32, y: f32 },
    /// The button of a `Down` went up.
    Up,
    Double,
    /// The wheel turned over it: positive is away from the user.
    Wheel { dy: f32 },
    /// The pointer moved over it with no button held: `App::pointer` asks the part where the pointer is (`controls::hover_at`).
    Hover { x: f32, y: f32 },
}

/// The pictures the parts draw, on the GPU. The view keeps them; a part only reads.
#[derive(Default)]
pub struct Art {
    /// The video's present frame (a demo's still).
    pub frame: Option<Picture>,
    /// A small blurred copy of it, for the ambient glow.
    pub glow: Option<Picture>,
    /// The frame of the seek bar's preview.
    pub preview: Option<Picture>,
    /// A small picture of a file of the queue, by its path.
    pub thumbs: HashMap<PathBuf, Picture>,
}

/// Where the parts of the window are, in DIPs. `None`: the part is not in this window at all (the mini player has no top overlay);
/// whether a part that is there shows now is `ui` and the model's own questions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub window: Rect,
    pub stand: Stand,
    /// Where the picture and everything over it live: the window, less the side panel.
    pub stage: Rect,
    /// The picture where it comes to rest in the stage: inside it when fitted, larger than it when it fills (the stage clips).
    /// Empty when no video shows.
    pub picture: Rect,
    /// The top overlay: `look::top::H` of the stage's top.
    pub top: Option<Rect>,
    /// The row of round window buttons, at the window's top right (so over the side panel when that is open): three in a normal
    /// window, the one that leaves full screen there, none in the mini player. `win_button` gives each.
    pub buttons: Rect,
    /// The bottom overlay: `look::controls::H` of the stage's bottom, when a video shows.
    pub controls: Option<Rect>,
    pub side: Option<Rect>,
    /// The bottom right corner of the open popover; it grows up and to the left from there by what it holds.
    pub pop: Option<(f32, f32)>,
    /// The mini player's own chrome: the whole window.
    pub mini: Option<Rect>,
    /// Whether the overlays show now (`Player::controls_visible`).
    pub ui: bool,
}

impl Layout {
    /// How many window buttons the row has.
    pub fn win_buttons(&self) -> usize {
        match self.stand {
            Stand::Normal => 3,
            Stand::Full => 1,
            Stand::Mini => 0,
        }
    }

    /// Button `i` of the row, from the left.
    pub fn win_button(&self, i: usize) -> Rect {
        use look::top::{WB, WB_GAP};
        Rect::new(self.buttons.x + i as f32 * (WB + WB_GAP), self.buttons.y, WB, WB)
    }
}

/// The layout of a window of `size` for the player as it is at `now`.
pub fn layout(size: (f32, f32), p: &Player, now: Ms) -> Layout {
    use look::top::{WB, WB_GAP, WB_INSET};
    let window = Rect::new(0.0, 0.0, size.0, size.1);
    let mini = p.stand == Stand::Mini;
    let stage = Rect::new(0.0, 0.0, p.stage_width(size.0).max(0.0), size.1);
    let side = (stage.w < size.0).then(|| Rect::new(stage.w, 0.0, size.0 - stage.w, size.1));
    let (pw, ph) = if p.has_video() { p.picture_size((stage.w, stage.h)) } else { (0.0, 0.0) };
    let controls = (p.has_video() && !mini).then(|| Rect::new(stage.x, stage.h - look::controls::H, stage.w, look::controls::H));
    let n = match p.stand {
        Stand::Normal => 3.0,
        Stand::Full => 1.0,
        Stand::Mini => 0.0,
    };
    let row = (n * (WB + WB_GAP) - WB_GAP).max(0.0);
    let right = |pop| match pop {
        Pop::Speed => look::pop::SPEED_RIGHT,
        Pop::Subs => look::pop::subs_right(stage.w),
        Pop::More => look::pop::MORE_RIGHT,
    };
    Layout {
        window,
        stand: p.stand,
        stage,
        picture: Rect::new(stage.x + (stage.w - pw) / 2.0, stage.y + (stage.h - ph) / 2.0, pw, ph),
        top: (!mini).then(|| Rect::new(stage.x, 0.0, stage.w, look::top::H)),
        buttons: Rect::new(size.0 - WB_INSET - row, WB_INSET, row, WB),
        controls,
        side,
        pop: p.pop.filter(|_| controls.is_some()).map(|pop| (stage.x + stage.w - right(pop), stage.h - look::pop::BOTTOM)),
        mini: mini.then_some(window),
        ui: p.controls_visible(now),
    }
}

const PICKER_CAPTION: f32 = 36.0;

/// The player and what it shows.
pub struct View {
    pub player: Player,
    art: Art,
    /// A demo's pictures, waiting for a canvas to be put on the GPU with.
    stills: Option<demo::Stills>,
    /// The window as the last frame drew it: the pointer's events are read against it.
    size: (f32, f32),
    /// The engine, the threads and the files; nothing in it runs without a window (`live.rs`).
    live: live::Live,
    picker: Option<intake::BrowsePicker>,
}

impl View {
    /// A window with nothing open, that touches nothing outside itself: no settings are read or written.
    pub fn new() -> Self {
        Self::with(Player::new(Settings::default(), Vec::new()), None)
    }

    /// A view of a player that already is somewhere, with stills in place of video (the demos).
    pub fn with(player: Player, stills: Option<demo::Stills>) -> Self {
        Self { player, art: Art::default(), stills, size: look::window::SIZE, live: live::Live::new(), picker: None }
    }

    /// The window's title and its Alt+Tab card: "<file> — Video player", or just the program's name with nothing open.
    pub fn title_text(&self, file: Option<&str>) -> String {
        let app = t!("Видеоплеер", "Video player", ja: "ビデオプレーヤー", pt: "Reprodutor de vídeo", zh: "视频播放器");
        match file {
            Some(name) => format!("{name} — {app}"),
            None => app.to_string(),
        }
    }

    /// Puts a demo's stills on the GPU: at the first frame, and again after the device was lost.
    fn upload(&mut self, c: &mut Canvas<'_>) {
        let Some(st) = &self.stills else { return };
        if self.art.frame.as_ref().is_some_and(|p| !c.picture_stale(p)) {
            return;
        }
        let mut put = |px: &Option<Pixels>| px.as_ref().and_then(|px| c.pixels(&px.bgra, px.w as i32, px.h as i32));
        self.art.frame = put(&st.frame);
        self.art.preview = put(&st.preview);
        self.art.glow = st.glow.as_ref().and_then(|px| stage::glow(c, px));
        self.art.thumbs = st.thumbs.iter().filter_map(|(path, px)| Some((path.clone(), c.pixels(&px.bgra, px.w as i32, px.h as i32)?))).collect();
    }

    /// Asks the part that named `id` what the event means, and gives the model the answer.
    fn send(&mut self, id: Id, ev: Ev, cx: &mut Cx) {
        let hit = match id / 1000 {
            1 => stage::hit,
            2 => top::hit,
            3 => controls::hit,
            4 => popovers::hit,
            5 => side::hit,
            6 => mini::hit,
            _ => return,
        };
        let lay = layout(self.size, &self.player, anim::now_ms());
        if let Some(cmd) = hit(id, ev, &lay, &self.player) {
            self.apply(cmd, cx);
        }
    }

    fn apply(&mut self, cmd: Cmd, cx: &mut Cx) {
        let fx = self.player.apply(cmd, anim::now_ms());
        self.run(fx, cx);
    }

    /// Runs what the command asked for (`live.rs`), and draws the window again: a command changed something.
    fn run(&mut self, fx: Vec<Fx>, cx: &mut Cx) {
        self.exec(fx, cx);
        cx.invalidate();
    }
}

impl App for View {
    fn title(&self) -> String {
        self.title_text(self.player.queue.current().map(|e| e.name.as_str()))
    }

    fn min_size(&self) -> (f32, f32) {
        if self.picker.is_none() && self.player.stand == Stand::Mini { look::window::MINI_MIN } else { look::window::MIN }
    }

    /// The window is dragged by the top overlay (PLAN 1.6); the mini player by all of it that is not a button; full screen by nothing.
    fn caption_height(&self) -> f32 {
        if self.picker.is_some() { return PICKER_CAPTION; }
        match self.player.stand {
            Stand::Normal => look::top::H,
            Stand::Full => 0.0,
            Stand::Mini => f32::MAX,
        }
    }

    fn draw(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
        self.size = f.size;
        self.upload(c);
        self.live.show(c, &mut self.art);
        if let Some(picker) = &mut self.picker {
            let (w, h) = f.size;
            let title = Rect::new(0.0, 0.0, w, PICKER_CAPTION);
            c.fill(title, 0.0, ui_look::MENU_SOLID);
            let right = caption::window_buttons(c, f, title);
            c.text_fit("VideoView", Rect::new(14.0, 0.0, (right - 28.0).max(1.0), PICKER_CAPTION), ui_look::BODY, ui_look::T1, Align::Start);
            if w >= 350.0 && h >= 275.0 {
                picker.ui.draw(c, f, Rect::new(0.0, PICKER_CAPTION, w, h - PICKER_CAPTION));
            } else {
                let area = Rect::new(0.0, PICKER_CAPTION, w, (h - PICKER_CAPTION).max(0.0));
                c.fill(area, 0.0, ui_look::MENU_SOLID);
                c.text_fit("Resize the window or press Esc.", area, ui_look::BODY, ui_look::T1, Align::Center);
            }
            return;
        }
        let lay = layout(f.size, &self.player, f.now);
        let (p, art) = (&self.player, &self.art);
        c.fill(lay.window, 0.0, look::WIN);
        stage::draw(c, f, &lay, p, art);
        top::draw(c, f, &lay, p, art);
        controls::draw(c, f, &lay, p, art);
        popovers::draw(c, f, &lay, p, art);
        mini::draw(c, f, &lay, p, art);
        stage::draw_over(c, f, &lay, p, art);
        side::draw(c, f, &lay, p, art);
        top::draw_buttons(c, f, &lay, p, art);
    }

    fn click(&mut self, id: Id, b: Button, x: f32, y: f32, cx: &mut Cx) {
        if let Some(picker) = &mut self.picker {
            let choice = picker.ui.click(id, b, cx);
            if let Some(choice) = choice { self.finish_picker(choice, cx); }
            return;
        }
        if b == Button::Left {
            self.send(id, Ev::Click { x, y }, cx);
        }
    }

    fn down(&mut self, id: Id, b: Button, x: f32, y: f32, cx: &mut Cx) {
        if let Some(picker) = &mut self.picker {
            if b == Button::Left { picker.ui.down(id, x, cx); }
            return;
        }
        if b == Button::Left {
            self.send(id, Ev::Down { x, y }, cx);
        }
    }

    fn drag(&mut self, id: Id, x: f32, y: f32, cx: &mut Cx) {
        if let Some(picker) = &mut self.picker { picker.ui.drag(id, x, cx); return; }
        self.send(id, Ev::Drag { x, y }, cx);
    }

    fn release(&mut self, id: Id, cx: &mut Cx) {
        if let Some(picker) = &mut self.picker { picker.ui.release(id); return; }
        self.send(id, Ev::Up, cx);
    }

    fn double(&mut self, id: Id, cx: &mut Cx) {
        if self.picker.is_some() { return; }
        self.send(id, Ev::Double, cx);
    }

    fn wheel_at(&mut self, id: Option<Id>, _x: f32, _y: f32, _dx: f32, dy: f32, _mods: Mods, cx: &mut Cx) {
        if let Some(picker) = &mut self.picker { picker.ui.wheel(dy, cx); return; }
        if let Some(id) = id {
            self.send(id, Ev::Wheel { dy }, cx);
        }
    }

    fn key(&mut self, vk: u32, mods: Mods, cx: &mut Cx) -> bool {
        if let Some(picker) = &mut self.picker {
            let (used, choice) = picker.ui.key(vk, mods, cx);
            if let Some(choice) = choice { self.finish_picker(choice, cx); }
            return used;
        }
        if !cx.alt && mods.ctrl && vk == u32::from('O') {
            if mods.shift { self.browse_folder(cx); } else { self.browse(cx); }
            return true;
        }
        let Some(cmd) = crate::keys::command(vk, mods, cx.alt) else { return false };
        self.apply(cmd, cx);
        true
    }

    fn text(&mut self, value: &str, cx: &mut Cx) {
        if let Some(picker) = &mut self.picker { picker.ui.text(value, cx); }
    }

    fn wake(&mut self, cx: &mut Cx) {
        self.on_wake(cx);
        if let Some(picker) = &mut self.picker {
            picker.ui.poll(cx);
            if picker.ui.loading() { cx.wake_in(50); }
        }
    }

    fn pointer(&mut self, at: Option<(f32, f32)>, cx: &mut Cx) {
        if self.picker.is_none() { self.on_pointer(at, cx); }
    }

    fn message(&mut self, msg: u32, _wp: usize, _lp: isize, cx: &mut Cx) {
        self.on_message(msg, cx);
    }

    fn start(&mut self, hwnd: isize) {
        self.start_live(hwnd);
    }

    fn command(&mut self, tag: u32, _choice: usize, cx: &mut Cx) {
        if self.picker.is_none() { self.on_command(tag, cx); }
    }

    fn close(&mut self, cx: &mut Cx) -> bool {
        if self.picker.is_some() { self.finish_picker(Choice::Cancel, cx); return false; }
        self.on_close(cx);
        true
    }

    fn drag_over(&mut self, paths: &[String], _x: f32, _y: f32) -> bool {
        self.picker.is_none() && self.on_drag_over(paths)
    }

    fn drag_leave(&mut self, cx: &mut Cx) {
        if self.picker.is_none() { self.apply(Cmd::DropOver(false), cx); }
    }

    fn drop(&mut self, paths: Vec<String>, _x: f32, _y: f32, cx: &mut Cx) {
        if self.picker.is_none() { self.on_drop(paths, cx); }
    }

    fn copy_data(&mut self, tag: usize, data: &[u8], cx: &mut Cx) -> bool {
        self.on_copy_data(tag, data, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOLO: (f32, f32) = look::window::SOLO;
    const NOW: Ms = 1_000_000;

    fn at(state: &str, size: (f32, f32)) -> Layout {
        layout(size, &demo::player(state), NOW)
    }

    #[test]
    fn the_title_names_the_file_before_the_program() {
        // under `cargo test` the texts are Russian
        let v = View::new();
        assert_eq!(v.title(), "Видеоплеер");
        assert_eq!(v.title_text(Some("a.mp4")), "a.mp4 — Видеоплеер");
        assert_eq!(View::with(demo::player("paused"), None).title(), "Iceland — aurora night.mp4 — Видеоплеер");
    }

    #[test]
    fn a_normal_window_is_all_stage_with_an_overlay_at_each_end() {
        let l = at("paused", SOLO);
        assert_eq!((l.stand, l.stage, l.window), (Stand::Normal, Rect::new(0.0, 0.0, 1160.0, 652.0), l.stage));
        assert_eq!(l.top, Some(Rect::new(0.0, 0.0, 1160.0, 96.0)));
        assert_eq!(l.controls, Some(Rect::new(0.0, 520.0, 1160.0, 132.0)));
        assert_eq!((l.side, l.pop, l.mini, l.ui), (None, None, None, true));
        // minimize, maximize, close: 28 each, 8 apart, 12 from the corner
        assert_eq!((l.buttons, l.win_buttons()), (Rect::new(1048.0, 12.0, 100.0, 28.0), 3));
        assert_eq!((l.win_button(0).x, l.win_button(2)), (1048.0, Rect::new(1120.0, 12.0, 28.0, 28.0)));
        // a 16:9 file in a window that is a hair wider than 16:9: all of its height
        assert_eq!(l.picture, Rect::new(0.5, 0.0, 1159.0, 652.0));
        // the controls go while it plays; their place stays
        let h = at("hidden", SOLO);
        assert_eq!((h.ui, h.controls, h.top), (false, l.controls, l.top));
    }

    #[test]
    fn the_side_panel_takes_320_of_the_window_and_the_buttons_stay_at_its_corner() {
        for state in ["queue", "details"] {
            let l = at(state, SOLO);
            assert_eq!((l.stage, l.side), (Rect::new(0.0, 0.0, 840.0, 652.0), Some(Rect::new(840.0, 0.0, 320.0, 652.0))), "{state}");
            assert_eq!((l.top, l.controls), (Some(Rect::new(0.0, 0.0, 840.0, 96.0)), Some(Rect::new(0.0, 520.0, 840.0, 132.0))), "{state}");
            assert_eq!(l.buttons.x + l.buttons.w, 1148.0, "{state}");
            // the picture is fitted into what is left
            assert_eq!(l.picture, Rect::new(0.0, 89.5, 840.0, 473.0), "{state}");
        }
    }

    #[test]
    fn a_popover_hangs_from_its_corner_over_the_buttons() {
        assert_eq!(at("speed", SOLO).pop, Some((1010.0, 566.0)));
        assert_eq!(at("subs-audio", SOLO).pop, Some((1100.0, 566.0)));
        assert_eq!(at("more", SOLO).pop, Some((1140.0, 566.0)));
        // in a narrow stage the wide one moves towards the edge
        assert_eq!(at("subs-audio", (470.0, 400.0)).pop, Some((440.0, 314.0)));
    }

    #[test]
    fn full_screen_has_one_window_button_and_the_mini_player_only_its_own_chrome() {
        let full = at("fullscreen", (1920.0, 1080.0));
        assert_eq!((full.stand, full.stage, full.picture), (Stand::Full, full.window, full.window));
        assert_eq!((full.win_buttons(), full.win_button(0)), (1, Rect::new(1880.0, 12.0, 28.0, 28.0)));
        assert_eq!(full.controls, Some(Rect::new(0.0, 948.0, 1920.0, 132.0)));

        for state in ["mini", "mini-playing"] {
            let m = at(state, look::window::MINI);
            assert_eq!((m.stand, m.stage, m.mini), (Stand::Mini, m.window, Some(m.window)), "{state}");
            assert_eq!((m.top, m.controls, m.side, m.pop, m.win_buttons()), (None, None, None, None, 0), "{state}");
            assert_eq!(m.picture, m.window, "{state}");
        }
        // the mini player's picture always fills: a taller window cuts its sides
        let tall = at("mini", (300.0, 300.0));
        assert_eq!(tall.picture, Rect::new(-116.5, 0.0, 533.0, 300.0));
    }

    #[test]
    fn the_picture_is_fitted_or_fills_and_a_window_with_no_video_has_no_controls() {
        // a 9:16 file stands in the middle with a bar at each side
        assert_eq!(at("vertical", SOLO).picture, Rect::new(396.5, 0.0, 367.0, 652.0));
        // fitted into a squarer window: bars above and under; filling it: the sides are cut
        let square = (800.0, 800.0);
        assert_eq!((at("fit-bars", square).picture, at("fit-ambient", square).picture), (Rect::new(0.0, 175.0, 800.0, 450.0), Rect::new(0.0, 175.0, 800.0, 450.0)));
        assert_eq!(at("fill", square).picture, Rect::new(-311.0, 0.0, 1422.0, 800.0));
        for state in ["nothing-open", "unsupported"] {
            let l = at(state, SOLO);
            assert_eq!((l.controls, l.pop, l.picture.w, l.ui), (None, None, 0.0, true), "{state}");
            assert_eq!((l.top, l.win_buttons()), (Some(Rect::new(0.0, 0.0, 1160.0, 96.0)), 3), "{state}");
        }
    }

    #[test]
    fn the_window_is_dragged_by_the_top_overlay_and_an_id_says_whose_item_it_is() {
        let caption = |state| View::with(demo::player(state), None).caption_height();
        assert_eq!((caption("paused"), caption("fullscreen")), (96.0, 0.0));
        assert!(caption("mini") > 10_000.0);
        assert_eq!((View::new().min_size(), View::with(demo::player("mini"), None).min_size()), (look::window::MIN, look::window::MINI_MIN));
        assert_eq!([ids::STAGE, ids::TOP, ids::CONTROLS, ids::POPOVERS, ids::SIDE, ids::MINI].map(|i| (i + 999) / 1000), [1, 2, 3, 4, 5, 6]);
        // the picture's own item: a click plays or pauses, or only closes an open menu
        let (p, l) = (demo::player("paused"), at("paused", SOLO));
        assert_eq!(stage::hit(ids::STAGE, Ev::Click { x: 500.0, y: 300.0 }, &l, &p), Some(Cmd::PlayPause));
        assert_eq!(stage::hit(ids::STAGE, Ev::Double, &l, &p), Some(Cmd::ToggleFull));
        assert_eq!(stage::hit(ids::STAGE, Ev::Wheel { dy: -1.0 }, &l, &p), Some(Cmd::VolumeStep(-5)));
        assert_eq!(stage::hit(ids::STAGE, Ev::Click { x: 500.0, y: 300.0 }, &at("more", SOLO), &demo::player("more")), Some(Cmd::ClosePop));
    }
}
