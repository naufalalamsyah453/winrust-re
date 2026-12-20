//! The core driven without a window: a caption, two buttons and a menu opener, drawn for real and clicked by hand.

use super::*;
use crate::frame::{WIN_CLOSE, WIN_MAX, WIN_MIN};
use crate::gfx::{Align, Font, Gfx, Surface};
use crate::widgets::button::{self, Kind};
use crate::widgets::caption::{Caption, caption};
use crate::widgets::overlay::{MenuItem, menu_row_id};
use std::cell::RefCell;
use std::rc::Rc;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

#[derive(Default)]
struct Log {
    clicks: Vec<(Id, Button)>,
    drags: Vec<Id>,
    commands: Vec<(u32, usize)>,
    doubles: u32,
    /// The keys the app was given and whether each was an auto-repeat.
    keys: Vec<(u32, bool)>,
    /// The `WM_COPYDATA` payloads the app was given.
    copied: Vec<(usize, Vec<u8>)>,
    /// Where the pointer was said to be, `None` for gone.
    pointer: Vec<Option<(f32, f32)>>,
}

struct Fake(Rc<RefCell<Log>>);

impl App for Fake {
    fn title(&self) -> String {
        "fake".into()
    }
    fn draw(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
        c.fill(Rect::new(0.0, 0.0, f.size.0, f.size.1), 0.0, Rgba::hex(0x16171b));
        button::button(c, f, 10, Rect::new(20.0, 80.0, 80.0, 34.0), "Save", Kind::Accent);
        button::button(c, f, 11, Rect::new(110.0, 80.0, 80.0, 34.0), "Open", Kind::Quiet);
        c.text("under", Rect::new(20.0, 200.0, 100.0, 20.0), Font::new(13.0, 400), Rgba::pure_white(1.0), Align::Start);
        f.item(12, Rect::new(250.0, 130.0, 100.0, 40.0));
        f.cursor(Cursor::Hidden);
        let cap = Caption { bg: Rgba::hex(0x1c1d22), title: "fake", sub: "", glyph: "M6 12h12", tile: [Rgba::hex(0xffb46b); 3], max: f.maximized(), tools_w: 0.0 };
        caption(c, f, Rect::new(0.0, 0.0, f.size.0, 48.0), &cap);
    }
    fn click(&mut self, id: Id, b: Button, x: f32, y: f32, cx: &mut Cx) {
        self.0.borrow_mut().clicks.push((id, b));
        if id == 11 {
            cx.menu(7, vec![MenuItem::new("one"), MenuItem::new("two")], Rect::new(x, y, 0.0, 0.0));
        }
    }
    fn double(&mut self, _id: Id, _cx: &mut Cx) {
        self.0.borrow_mut().doubles += 1;
    }
    fn drag(&mut self, id: Id, _x: f32, _y: f32, _cx: &mut Cx) {
        self.0.borrow_mut().drags.push(id);
    }
    fn key(&mut self, vk: u32, _mods: Mods, cx: &mut Cx) -> bool {
        self.0.borrow_mut().keys.push((vk, cx.repeat));
        false
    }
    fn command(&mut self, tag: u32, choice: usize, _cx: &mut Cx) {
        self.0.borrow_mut().commands.push((tag, choice));
    }
    fn pointer(&mut self, at: Option<(f32, f32)>, cx: &mut Cx) {
        self.0.borrow_mut().pointer.push(at);
        cx.invalidate();
    }
    fn copy_data(&mut self, tag: usize, data: &[u8], cx: &mut Cx) -> bool {
        self.0.borrow_mut().copied.push((tag, data.to_vec()));
        cx.invalidate();
        tag == 7
    }
}

struct Rig {
    core: Core,
    gfx: Gfx,
    surf: Surface,
    log: Rc<RefCell<Log>>,
    t: u64,
}

impl Rig {
    fn new() -> Self {
        // SAFETY: COM for WIC on the test thread.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok() };
        let log = Rc::new(RefCell::new(Log::default()));
        let mut r = Self { core: Core::new(Box::new(Fake(log.clone())), (400.0, 300.0), 1.0, 0), gfx: Gfx::new(1.0).expect("direct2d"), surf: Surface::new(), log, t: 1000 };
        r.frame();
        r
    }
    fn frame(&mut self) {
        self.t += 50;
        let (core, t) = (&mut self.core, self.t);
        self.gfx.paint(&mut self.surf, 400, 300, |c| core.draw(c, t)).expect("a frame");
    }
    fn centre(&self, id: Id) -> (f32, f32) {
        let r = self.core.hits().get(id).expect("the item was named").r;
        (r.cx(), r.cy())
    }
    fn click(&mut self, id: Id) -> Option<Act> {
        let (x, y) = self.centre(id);
        self.core.pointer_move(x, y, self.t);
        self.core.down(Button::Left, x, y, self.t);
        let act = self.core.up(Button::Left, x, y, self.t);
        self.frame();
        act
    }
}

#[test]
fn windows_questions_about_a_point_are_answered_from_the_frame_just_drawn() {
    let mut r = Rig::new();
    let (mx, my) = r.centre(WIN_MAX);
    let (cx, cy) = r.centre(WIN_CLOSE);
    assert_eq!(r.core.nc_test(mx, my, false), Nc::MaxButton, "Snap Layouts hangs from this");
    assert_eq!(r.core.nc_test(cx, cy, false), Nc::Client, "close is clicked with ordinary messages");
    assert_eq!(r.core.nc_test(200.0, 24.0, false), Nc::Caption, "nothing named there: it drags the window");
    assert_eq!(r.core.nc_test(200.0, 2.0, false), Nc::Top);
    assert_eq!(r.core.nc_test(2.0, 2.0, false), Nc::TopLeft);
    assert_eq!(r.core.nc_test(398.0, 2.0, false), Nc::TopRight);
    assert_eq!(r.core.nc_test(200.0, 250.0, false), Nc::Client);
    // without the system's invisible borders (the fallback) the strips are ours on all four sides
    assert_eq!(r.core.nc_test(2.0, 150.0, true), Nc::Left);
    assert_eq!(r.core.nc_test(200.0, 298.0, true), Nc::Bottom);
    assert_eq!(r.core.nc_test(398.0, 298.0, true), Nc::BottomRight);
    assert_eq!(r.core.nc_test(2.0, 150.0, false), Nc::Client, "with them it is the system's to answer");
    // maximized: no resize strip, the caption starts at the edge
    r.core.maximized = true;
    r.frame();
    assert_eq!(r.core.nc_test(200.0, 2.0, true), Nc::Caption);
    // a menu's scrim covers the caption: nothing there is Windows' any more
    r.core.maximized = false;
    r.click(11);
    assert!(r.core.ov.modal());
    assert_eq!(r.core.nc_test(mx, my, false), Nc::Client);
    assert_eq!(r.core.nc_test(200.0, 24.0, false), Nc::Client);
}

#[test]
fn a_click_needs_the_button_to_go_down_and_up_on_the_same_item() {
    let mut r = Rig::new();
    assert_eq!(r.click(10), None);
    assert_eq!(r.log.borrow().clicks, vec![(10, Button::Left)]);
    // down on one, up on another: no click, but the first hears the drag
    let (x1, y1) = r.centre(10);
    let (x2, y2) = r.centre(11);
    r.core.pointer_move(x1, y1, r.t);
    r.core.down(Button::Left, x1, y1, r.t);
    r.core.pointer_move(x2, y2, r.t + 1);
    assert_eq!(r.core.up(Button::Left, x2, y2, r.t + 1), None);
    assert_eq!(r.log.borrow().clicks.len(), 1);
    assert_eq!(r.log.borrow().drags, vec![10]);
}

#[test]
fn the_window_buttons_ask_for_their_actions() {
    let mut r = Rig::new();
    assert_eq!(r.click(WIN_CLOSE), Some(Act::Close));
    assert_eq!(r.click(WIN_MAX), Some(Act::ToggleMaximize));
    assert_eq!(r.click(WIN_MIN), Some(Act::Minimize));
    assert!(r.log.borrow().clicks.is_empty(), "the app is not told of the window's own buttons");
}

#[test]
fn a_menu_opened_by_a_click_is_chosen_with_the_keys_or_the_pointer_and_comes_back_as_a_command() {
    let mut r = Rig::new();
    r.click(11);
    assert!(r.core.ov.modal());
    let none = Mods::default();
    assert!(r.core.key(0x28, none, false, r.t), "down");
    assert!(r.core.key(0x28, none, false, r.t), "down");
    assert!(r.core.key(0x0D, none, false, r.t), "enter");
    assert_eq!(r.log.borrow().commands, vec![(7, 1)], "the second row's value");
    assert!(!r.core.ov.modal());
    r.frame();
    r.click(11);
    r.frame();
    r.click(menu_row_id(0, 0));
    assert_eq!(r.log.borrow().commands.last(), Some(&(7, 0)));
}

#[test]
fn the_app_is_told_when_a_key_is_an_auto_repeat_and_only_for_that_key() {
    let mut r = Rig::new();
    let ctrl = Mods { ctrl: true, shift: false };
    r.core.key(0x57, ctrl, false, r.t);
    r.core.repeating = true; // what the window sets for a key-down with bit 30 of lParam
    r.core.key(0x57, ctrl, false, r.t);
    r.core.repeating = false;
    r.core.key(0x57, ctrl, false, r.t);
    assert_eq!(r.log.borrow().keys, vec![(0x57, false), (0x57, true), (0x57, false)]);
}

#[test]
fn tab_walks_the_focusable_items_and_enter_presses_the_one_with_the_ring() {
    let mut r = Rig::new();
    let none = Mods::default();
    assert!(r.core.key(0x09, none, false, r.t));
    r.frame();
    assert_eq!((r.core.hits().focus, r.core.hits().focus_visible), (Some(10), true));
    assert!(r.core.key(0x09, none, false, r.t));
    assert_eq!(r.core.hits().focus, Some(11));
    assert!(r.core.key(0x09, Mods { shift: true, ..none }, false, r.t));
    assert_eq!(r.core.hits().focus, Some(10), "Shift+Tab goes back");
    assert!(r.core.key(0x0D, none, false, r.t));
    assert_eq!(r.log.borrow().clicks, vec![(10, Button::Left)]);
    r.click(11);
    r.core.up(Button::Left, 0.0, 0.0, r.t);
    assert!(!r.core.hits().focus_visible, "a click with the mouse hides the ring again");
}

#[test]
fn a_second_click_in_the_same_place_is_a_double_click() {
    let mut r = Rig::new();
    r.click(10);
    r.t += 100;
    r.click(10);
    assert_eq!(r.log.borrow().doubles, 1);
}

impl Rig {
    /// A click whose messages were posted at `posted` (on the clock of `t`) and handled now, as the window hands them over.
    fn click_posted(&mut self, id: Id, b: Button, posted: u64, dbl: crate::dblclick::DoubleClick) {
        let (x, y) = self.centre(id);
        self.core.pointer_move(x, y, self.t);
        self.core.set_input(posted, dbl);
        self.core.down(b, x, y, self.t);
        self.core.set_input(posted + 60, dbl);
        self.core.up(b, x, y, self.t);
        self.frame();
    }

    /// The same, handled as soon as it was posted.
    fn click_live(&mut self, id: Id, b: Button, posted: u64, dbl: crate::dblclick::DoubleClick) {
        self.t = posted + 10;
        self.click_posted(id, b, posted, dbl);
    }
}

#[test]
fn a_double_click_is_judged_by_when_the_buttons_went_down_not_when_the_window_got_to_them() {
    use crate::dblclick::DoubleClick;
    let mut r = Rig::new();
    // the window was busy: both clicks are handled seconds after they were made, 300 ms apart, and a second apart when handled
    r.t += 5000;
    r.click_posted(10, Button::Left, 1000, DoubleClick::DEFAULT);
    r.t += 1000;
    r.click_posted(10, Button::Left, 1300, DoubleClick::DEFAULT);
    assert_eq!(r.log.borrow().doubles, 1);
    // the same handling times without the stamps: the clicks look a second apart and none is a double click
    r.t += 5000;
    r.click(10);
    r.t += 1000;
    r.click(10);
    assert_eq!(r.log.borrow().doubles, 1);
}

#[test]
fn the_system_double_click_time_decides_and_a_right_click_before_a_left_one_is_no_first_click() {
    use crate::dblclick::DoubleClick;
    let mut r = Rig::new();
    let slow = DoubleClick { ms: 900, ..DoubleClick::DEFAULT };
    r.click_live(10, Button::Left, 1000, slow);
    r.click_live(10, Button::Left, 1800, slow);
    assert_eq!(r.log.borrow().doubles, 1, "a user who set 900 ms");
    let fast = DoubleClick { ms: 200, ..DoubleClick::DEFAULT };
    r.click_live(10, Button::Left, 5000, fast);
    r.click_live(10, Button::Left, 5300, fast);
    assert_eq!(r.log.borrow().doubles, 1, "a user who set 200 ms");
    r.click_live(10, Button::Right, 9000, DoubleClick::DEFAULT);
    r.click_live(10, Button::Left, 9100, DoubleClick::DEFAULT);
    assert_eq!(r.log.borrow().doubles, 1, "the right click is no first click");
    r.click_live(10, Button::Left, 9200, DoubleClick::DEFAULT);
    assert_eq!(r.log.borrow().doubles, 2, "a third click in a row after a first is a second click");
}

#[test]
fn frames_are_wanted_only_while_something_moves() {
    let mut r = Rig::new();
    r.frame();
    assert!(!r.core.wants_frames(r.t + 5000), "nothing moves, no frames: the window is quiet at rest");
    let (x, y) = r.centre(10);
    r.core.pointer_move(x, y, r.t);
    r.frame();
    assert!(r.core.wants_frames(r.t + 10), "a hover is easing in");
    assert!(!r.core.wants_frames(r.t + 5000), "and has arrived");
}

#[test]
fn a_toast_with_its_own_action_label_draws_that_label_and_answers_with_its_tag() {
    use crate::widgets::overlay::TOAST_UNDO;
    let mut r = Rig::new();
    let mut cx = r.core.cx();
    cx.toast("Frame saved", Some(4));
    r.core.finish(cx, r.t);
    assert_eq!(r.core.ov.toast_label(), Some("Undo"), "the old call is unchanged");
    r.t += 1000;
    r.frame();
    let undo_w = r.core.hits().get(TOAST_UNDO).expect("the toast's button was named").r.w;
    let mut cx = r.core.cx();
    cx.toast_action("Frame saved", "Show in folder", 9, 18.0);
    r.core.finish(cx, r.t);
    assert_eq!(r.core.ov.toast_label(), Some("Show in folder"));
    r.t += 1000;
    r.frame();
    assert!(r.core.hits().get(TOAST_UNDO).expect("the toast's button was named").r.w > undo_w, "the button is as wide as its own label");
    r.click(TOAST_UNDO);
    assert_eq!(r.log.borrow().commands, vec![(9, 0)]);
}

#[test]
fn a_hidden_cursor_is_what_an_item_or_the_app_asks_for_and_goes_when_the_pointer_leaves_it() {
    let mut r = Rig::new();
    let (x, y) = r.centre(12);
    r.core.pointer_move(x, y, r.t);
    assert_eq!(r.core.cursor(), Cursor::Hidden, "over the item that asked for it");
    r.core.pointer_move(30.0, 250.0, r.t);
    assert_eq!(r.core.cursor(), Cursor::Arrow, "elsewhere nothing changed");
    let mut cx = r.core.cx();
    cx.cursor(Cursor::Hidden);
    r.core.finish(cx, r.t);
    assert_eq!(r.core.cursor(), Cursor::Hidden, "the app asked for it by itself, until the pointer moves");
}

#[test]
fn the_app_is_told_where_the_pointer_is_in_the_client_and_in_the_caption_strip_and_when_it_is_gone() {
    let mut r = Rig::new();
    r.core.pointer_move(120.0, 200.0, r.t);
    r.core.pointer_move(121.0, 201.0, r.t);
    assert_eq!(r.log.borrow().pointer, vec![Some((120.0, 200.0)), Some((121.0, 201.0))], "every move of the client area");
    assert!(r.core.take_redraw(), "what the app asked for while it was told is done");
    // the caption strip is non-client for Windows: its moves come by another call and touch neither the hover nor the pointer
    r.core.pointer_leave(r.t);
    r.core.pointer_in_caption(200.0, 24.0, r.t);
    assert_eq!(r.log.borrow().pointer[2..], [None, Some((200.0, 24.0))]);
    assert_eq!(r.core.pointer, None);
    // out of the window by the caption: told; into the client from it: the client's own move has told, nothing more
    r.core.pointer_gone(r.t);
    assert_eq!(r.log.borrow().pointer.last(), Some(&None));
    let n = r.log.borrow().pointer.len();
    r.core.pointer_move(50.0, 250.0, r.t);
    r.core.pointer_gone(r.t);
    assert_eq!(r.log.borrow().pointer.len(), n + 1, "the leave of the strip after a move into the client says nothing");
    // an app that does not care is not asked for anything
    struct Quiet;
    impl App for Quiet {
        fn title(&self) -> String {
            String::new()
        }
        fn draw(&mut self, _c: &mut Canvas<'_>, _f: &mut Frame<'_>) {}
    }
    let mut core = Core::new(Box::new(Quiet), (400.0, 300.0), 1.0, 0);
    core.pointer_move(10.0, 10.0, 0);
    core.pointer_leave(0);
    assert!(!core.take_redraw());
}

#[test]
fn a_stand_request_reaches_the_host_in_order_and_a_copydata_payload_reaches_the_app() {
    use crate::frame::Stand;
    let mut r = Rig::new();
    let mut cx = r.core.cx();
    cx.stand(Stand::Float { w: 400.0, h: 225.0 });
    cx.set_title("mini");
    cx.stand(Stand::Normal);
    r.core.finish(cx, r.t);
    let reqs = r.core.take_host();
    assert!(matches!(reqs.as_slice(), [HostReq::Stand(Stand::Float { .. }), HostReq::Title(_), HostReq::Stand(Stand::Normal)]));
    assert_eq!(Stand::default(), Stand::Normal);

    assert!(r.core.copy_data(7, b"a\0b", r.t), "taken: the sender is told so");
    assert!(!r.core.copy_data(8, b"x", r.t), "the app said no");
    assert!(!r.core.copy_data(7, b"", r.t), "nothing to take");
    assert!(!r.core.copy_data(7, &vec![1; COPYDATA_MAX + 1], r.t), "too big to look at");
    assert_eq!(r.log.borrow().copied, vec![(7, b"a\0b".to_vec()), (8, b"x".to_vec())], "only what could be looked at was handed over");
    assert!(r.core.take_redraw(), "what the app asked for while it took it is done");
}

#[test]
fn nonprimary_mouse_buttons_cannot_confirm_a_review_dialog() {
    use crate::widgets::overlay::Dialog;
    let mut r=Rig::new();
    let mut dialog=Dialog::new("Review", "Confirm?", &["Cancel", "Apply"]);
    dialog.danger=true;
    r.core.ov.open_dialog(91,dialog,r.t);
    r.t+=500;
    r.frame();
    let id=r.core.hits().all().iter().filter(|h| Overlays::owns(h.id)&&h.r.w<400.0)
        .max_by(|a,b|a.r.x.total_cmp(&b.r.x)).expect("primary dialog button").id;
    let (x,y)=r.centre(id);
    r.core.pointer_move(x,y,r.t);
    r.core.down(Button::Right,x,y,r.t);
    r.core.up(Button::Right,x,y,r.t);
    assert!(r.core.ov.modal()&&r.log.borrow().commands.is_empty());
    r.frame();
    r.core.down(Button::Left,x,y,r.t);
    r.core.up(Button::Right,x,y,r.t);
    assert!(r.core.ov.modal()&&r.log.borrow().commands.is_empty());
    r.frame();
    r.click(id);
    assert_eq!(r.log.borrow().commands,vec![(91,1)]);
    assert!(!r.core.ov.modal());
}
