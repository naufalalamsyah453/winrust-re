//! Pages, timers and the rest; then through the host's core, drawn for real.

use super::*;

#[test]
fn the_sidebar_pages_history_and_back() {
    let (mut s, _d) = win("display");
    click(&mut s, ID_NAV + 3);
    click(&mut s, ID_NAV + 5);
    assert_eq!(s.page, 5);
    click(&mut s, app::ID_BACK);
    assert_eq!(s.page, 3);
    click(&mut s, app::ID_BACK);
    assert_eq!(s.page, 0);
    click(&mut s, app::ID_BACK);
    assert_eq!(s.page, 0, "nothing to go back to");
    // Ctrl+Down walks the pages, the profile opens About
    assert!(s.key(0x28, Mods { ctrl: true, shift: false }, &mut Cx::default()));
    assert_eq!(s.page, 1);
    click(&mut s, app::ID_PROFILE);
    assert_eq!(s.page, ABOUT_PAGE);
}

#[test]
fn the_pages_that_change_by_themselves_are_read_again_and_only_a_change_asks_for_a_frame() {
    let (mut s, _d) = win("sound");
    let t0 = anim::now_ms();
    let mut cx = Cx::default();
    s.tick(t0 + 10_000, &mut cx);
    assert!(!invalidated(&cx), "nothing changed: no frame");
    // the volume moved by itself (another program): the next reading shows it
    os().audio_set_volume(audio::Src::Out, 0.10);
    let mut cx = Cx::default();
    s.tick(t0 + 20_000, &mut cx);
    assert!(invalidated(&cx), "something changed: one frame");
    // and a reading is not made while a list is open or something is held
    os().audio_set_volume(audio::Src::Out, 0.90);
    s.pick = Some(Op::Res);
    let mut cx = Cx::default();
    s.tick(t0 + 30_000, &mut cx);
    assert!(!invalidated(&cx));
}

#[test]
fn the_page_signature_notices_a_change() {
    let (s, _d) = win("display");
    let a = app::page_sig(&s.pg);
    assert_eq!(a, app::page_sig(&page(0)));
    os().display_select(1);
    assert_ne!(a, app::page_sig(&page(0)), "another display: other values");
}

#[test]
fn the_source_files_of_the_window_never_call_the_system_but_through_os() {
    // the window's own files may name the types of the logic modules and use their pure helpers; every other call goes through `os()`
    // (night_helper and night_cli are the entries of the processes `--nightlight` and `--nightset` start, not the window's; the same goes for
    // apply_file_picker_override, the entry of the elevated child `--file-picker-install`/`--file-picker-uninstall` that shows no window)
    const PURE: [&str; 12] = ["display::resolutions", "display::with_res", "display::rates_at", "display::snap", "wifi::reason_text", "ext::valid_proxy", "ext::valid_pac", "ext::night_helper", "ext::night_cli", "power::size", "net::speed_text", "sysx::apply_file_picker_override"];
    let modules = ["audio", "bt", "display", "ext", "menu", "net", "power", "sys", "sysx", "wifi", "wu"];
    for (file, text) in [("main.rs", include_str!("../main.rs")), ("page_rows.rs", include_str!("../page_rows.rs")), ("app.rs", include_str!("../app.rs")), ("app/fields.rs", include_str!("../app/fields.rs")), ("app/host.rs", include_str!("../app/host.rs")), ("app/pairing.rs", include_str!("../app/pairing.rs")), ("app/states.rs", include_str!("../app/states.rs")), ("draw.rs", include_str!("../draw.rs")), ("draw/parts.rs", include_str!("../draw/parts.rs")), ("draw/wu.rs", include_str!("../draw/wu.rs")), ("draw/pairing.rs", include_str!("../draw/pairing.rs")), ("search.rs", include_str!("../search.rs")), ("more.rs", include_str!("../more.rs")), ("menupage.rs", include_str!("../menupage.rs")), ("draw/menu.rs", include_str!("../draw/menu.rs"))] {
        for m in modules {
            let pat = format!("{m}::");
            let mut rest = text;
            while let Some(i) = rest.find(&pat) {
                let before = rest[..i].chars().next_back();
                let tail = &rest[i + pat.len()..];
                let name: String = tail.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                let after = tail[name.len()..].chars().next();
                let part_of_a_word = before.is_some_and(|c| c.is_alphanumeric() || c == '_');
                let call = after == Some('(') && name.chars().next().is_some_and(char::is_lowercase);
                let full = format!("{m}::{name}");
                assert!(part_of_a_word || !call || PURE.contains(&full.as_str()), "{file} calls {full}() itself: it must go through os()");
                rest = &rest[i + pat.len()..];
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// through the host's core, drawn for real

pub(super) struct Rig {
    core: Core,
    gfx: Gfx,
    surf: Surface,
    demo: Rc<Demo>,
    t: u64,
    size: (i32, i32),
}

impl Rig {
    pub(super) fn new(state: &str) -> Self {
        Self::new_at(state, (1000, 720))
    }

    fn new_at(state: &str, size: (i32, i32)) -> Self {
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
        // SAFETY: COM for WIC on the test thread.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok() };
        let (s, demo) = demo::settings(state);
        let mut r = Self { core: Core::new(Box::new(s), (size.0 as f32, size.1 as f32), 1.0, 0), gfx: Gfx::new(1.0).expect("direct2d"), surf: Surface::new(), demo, t: 1_000_000, size };
        r.frame();
        r
    }

    pub(super) fn frame(&mut self) {
        self.t += 400;
        let (core, t) = (&mut self.core, self.t);
        self.gfx.paint(&mut self.surf, self.size.0, self.size.1, |c| core.draw(c, t)).expect("a frame");
    }

    fn centre(&self, id: Id) -> (f32, f32) {
        let r = self.core.hits().get(id).unwrap_or_else(|| panic!("item {id} was named")).r;
        (r.cx(), r.cy())
    }

    fn click(&mut self, id: Id) {
        let (x, y) = self.centre(id);
        self.core.pointer_move(x, y, self.t);
        self.core.down(Button::Left, x, y, self.t);
        self.core.up(Button::Left, x, y, self.t);
        self.core.take_host();
        self.frame();
        self.frame();
    }
}

#[test]
fn drawn_for_real_the_window_names_its_items_and_a_click_on_a_list_reaches_choose() {
    use winrust_ui::frame::{WIN_CLOSE, WIN_MAX, WIN_MIN};
    let mut r = Rig::new("display");
    for id in [WIN_MIN, WIN_MAX, WIN_CLOSE, app::ID_BACK, app::ID_SEARCH, app::ID_PROFILE, ID_NAV, ID_NAV + 8, ID_IDENTIFY, ID_ARR, ID_ARR + 1] {
        r.centre(id);
    }
    // over the maximize button Windows shows its Snap Layouts; the empty header drags
    let (mx, my) = r.centre(WIN_MAX);
    assert_eq!(r.core.nc_test(mx, my, true), winrust_ui::core::Nc::MaxButton);
    assert_eq!(r.core.nc_test(600.0, 30.0, true), winrust_ui::core::Nc::Caption);
    // the first drop-down (the one the host's tests click) opens a menu; a row of it is chosen
    r.click(app::ID_FIRST_SELECT);
    assert!(r.core.ov.modal(), "the drop-down is open");
    r.click(winrust_ui::widgets::overlay::menu_row_id(0, 3));
    assert!(!r.core.ov.modal());
    assert_eq!(r.demo.log(), via_choose("display", Op::Res, 3), "the same calls as choose(Res, 3)");
    r.frame();
    r.centre(ID_DLG_KEEP);
    r.centre(ID_DLG_REVERT);
    r.click(ID_DLG_KEEP);
    assert!(r.core.hits().get(ID_DLG_KEEP).is_none(), "the dialog is gone");
}

#[test]
fn wallpaper_picker_is_reachable_in_compact_window_and_returns_on_escape() {
    for size in [(640, 460), (1000, 720)] {
        let mut r = Rig::new_at("personal", size);
        let choose = ID_WALL + 5;
        let (x, y) = r.centre(choose);
        assert!(x >= 0.0 && x < size.0 as f32 && y >= 0.0 && y < size.1 as f32);
        assert!(r.core.hits().tab_order().any(|id| id == choose));
        if size.0 == 640 { assert!(y > r.centre(ID_WALL).1); }
        r.click(choose);
        assert!(r.core.hits().get(ID_NAV).is_none(), "picker owns the rendered content");
        assert!(r.demo.log().is_empty());
        assert!(r.core.key(0x1B, Mods::default(), false, r.t));
        r.core.take_host();
        r.frame();
        r.frame();
        assert!(r.core.hits().get(choose).is_some());
        assert!(r.demo.log().is_empty(), "Escape never applies wallpaper");
        assert_eq!(r.core.hits().focus, Some(choose), "focus returns to Choose");
        // The restored focus is actionable, not merely part of the tab order.
        assert!(r.core.key(0x0D, Mods::default(), false, r.t));
        r.core.take_host();
        r.frame();
        r.frame();
        assert!(r.core.hits().get(ID_NAV).is_none(), "Enter opens the picker");
        assert!(r.core.key(0x1B, Mods::default(), false, r.t));
        r.core.take_host();
        r.frame();
        assert!(r.core.hits().get(choose).is_some());
        assert!(r.demo.log().is_empty());
    }
}

#[test]
fn the_wheel_scrolls_the_page_and_only_the_lines_in_view_are_named() {
    let mut r = Rig::new("apps-many");
    let rows = |r: &Rig| r.core.hits().all().iter().filter(|h| h.id >= app::ID_ROW && h.id < ID_HIT).map(|h| h.id).collect::<Vec<_>>();
    let before = rows(&r);
    assert!(!before.is_empty() && r.core.hits().all().len() < 60, "400 programs, only the ones in view are named ({} items)", r.core.hits().all().len());
    r.t = anim::now_ms(); // the window reads the wheel's time from the real clock, so the frames after it must be on that clock
    r.core.pointer_move(600.0, 400.0, r.t);
    r.core.wheel(0.0, -6.0, Mods::default(), r.t);
    for _ in 0..4 {
        r.frame();
    }
    let after = rows(&r);
    assert!(!after.is_empty() && after.iter().min() > before.iter().min(), "scrolled down: later lines are in view ({before:?} -> {after:?})");
    assert!(r.core.hits().all().len() < 60);
}

#[test]
fn esc_folds_an_open_line_first_and_then_closes_the_window() {
    let (mut s, _d) = win("network");
    press(&mut s, |l| matches!(&l.row, Row::Wifi(n, _) if n.ssid == "Home-2.4G"), P_BODY_FOR_TEST);
    assert!(s.open.is_some());
    assert!(s.key(0x1B, Mods::default(), &mut Cx::default()));
    assert!(s.open.is_none());
    let mut cx = Cx::default();
    assert!(s.key(0x1B, Mods::default(), &mut cx));
    assert!(cx.reqs.iter().any(|r| matches!(r, Req::Close)), "Esc with nothing open closes the window");
}

#[test]
fn the_page_the_window_opens_on_starts_what_it_needs() {
    for (state, call) in [("network", "wifi_scan"), ("power", "")] {
        let (mut s, d) = win(state);
        s.start(0);
        if !call.is_empty() {
            assert_eq!(d.log(), vec![call], "{state}");
        }
    }
}

#[test]
fn at_rest_nothing_asks_for_a_frame_and_a_search_or_a_spinner_is_what_does() {
    for st in ["display", "bt-paired", "network", "wu-up-to-date", "dialog-none"] {
        let r = Rig::new(st);
        assert!(!r.core.wants_frames(r.t + 5000) && r.core.deadline(r.t + 5000).is_none(), "{st}: at rest no frames and no timer of the frame loop");
    }
    let r = Rig::new("display");
    assert!(!r.core.wants_frames(r.t + 5000), "a page at rest: no frames");
    assert_eq!(r.core.deadline(r.t + 5000), None, "and no timer of the frame loop");
    // the Bluetooth radar and the update spinner move: frames are due while they do
    let r = Rig::new("bt-searching");
    assert!(r.core.deadline(r.t).is_some() || r.core.wants_frames(r.t), "the radar draws while a search runs");
    let r = Rig::new("update-checking");
    assert!(r.core.deadline(r.t).is_some() || r.core.wants_frames(r.t), "the spinner draws while something runs");
}

#[test]
fn light_and_dark_draw_every_state_of_the_design() {
    for light in [false, true] {
        winrust_common::style::set_light(light);
        for &st in demo::STATES {
            let mut r = Rig::new(st);
            r.frame();
        }
    }
    winrust_common::style::set_light(false);
}
