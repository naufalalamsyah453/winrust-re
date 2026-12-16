use super::*;

const M: IRect = IRect::new(0, 0, 2560, 1440);
const M2: IRect = IRect::new(2560, 0, 4480, 1080);

#[test]
fn a_new_selection_is_kept_to_the_monitor_whichever_way_it_is_dragged() {
    assert_eq!(drag_new((100, 200), (50, 30), M), IRect::new(50, 30, 100, 200));
    assert_eq!(drag_new((100, 200), (-40, 5000), M), IRect::new(0, 200, 100, 1440));
    // dragging onto the next monitor stops at the edge of the first
    assert_eq!(drag_new((2500, 100), (3000, 300), M), IRect::new(2500, 100, 2560, 300));
    assert_eq!(drag_new((3000, 100), (2000, 300), M2), IRect::new(2560, 100, 3000, 300));
}

#[test]
fn handles_resize_and_flip_and_the_body_moves_within_the_monitor() {
    let s = IRect::new(100, 100, 300, 200);
    assert_eq!(drag_grip(s, Grip::E, (50, 999), M), IRect::new(100, 100, 350, 200));
    assert_eq!(drag_grip(s, Grip::Nw, (-30, -20), M), IRect::new(70, 80, 300, 200));
    // dragging the right edge past the left one flips the rectangle
    assert_eq!(drag_grip(s, Grip::E, (-250, 0), M), IRect::new(50, 100, 100, 200));
    // the bottom edge stops at the monitor
    assert_eq!(drag_grip(s, Grip::S, (0, 5000), M), IRect::new(100, 100, 300, 1440));
    assert_eq!(drag_grip(s, Grip::Move, (-500, 3000), M), IRect::new(0, 1340, 200, 1440));
    // a selection bigger than the monitor stays pinned to its corner
    assert_eq!(IRect::new(-10, -10, 3000, 1500).moved_into(M), IRect::new(0, 0, 3010, 1510));
}

#[test]
fn a_recording_area_has_even_sides() {
    assert_eq!(IRect::new(10, 20, 651, 381).even(), IRect::new(10, 20, 650, 380));
    assert_eq!(IRect::new(0, 0, 640, 360).even(), IRect::new(0, 0, 640, 360));
}

#[test]
fn the_monitor_of_a_point_and_the_window_under_it() {
    let mons = [Mon { rect: M, scale: 1.0 }, Mon { rect: M2, scale: 1.0 }];
    assert_eq!(mon_at(&mons, (10, 10)), 0);
    assert_eq!(mon_at(&mons, (3000, 500)), 1);
    assert_eq!(mon_at(&mons, (3000, 1300)), 1, "below the shorter monitor: the nearest one");
    let wins = [Win { rect: IRect::new(100, 100, 500, 400), title: "front".into(), hwnd: 0 }, Win { rect: IRect::new(0, 0, 2560, 1440), title: "back".into(), hwnd: 0 }];
    assert_eq!(window_at(&wins, (200, 200)), Some(0));
    assert_eq!(window_at(&wins, (600, 600)), Some(1));
    assert_eq!(window_at(&wins, (3000, 600)), None);
}

#[test]
fn the_choices_survive_a_round_trip_and_bad_lines_keep_the_defaults() {
    let o = Opts { kind: Kind::Rec, mode: Mode::Window, clip: false, save: true, notify: false, rec_notify: true, delay: 5, mic: false, countdown: 0, internal: true, resolution: 1080, bitrate: 8, copy_key: 1 };
    assert_eq!(Opts::parse(&o.to_text()), o);
    let odd = Opts::parse("kind=rec\ndelay=7\nclip=maybe\nnonsense\nmode=full\ncountdown=5");
    assert_eq!((odd.kind, odd.mode, odd.delay, odd.clip, odd.countdown), (Kind::Rec, Mode::Full, 0, true, 5));
    assert_eq!(Opts::parse(""), Opts::default());
}

#[test]
fn the_popover_works_on_the_switches_and_the_wait_of_the_current_kind() {
    let mut o = Opts::default();
    assert_eq!(o.switches().len(), 3);
    o.toggle(1);
    o.set_wait(5);
    assert!(!o.save && o.delay == 5 && o.wait() == 5);
    o.kind = Kind::Rec;
    assert_eq!(o.switches().len(), 3);
    o.toggle(0);
    o.set_wait(0);
    assert!(!o.mic && o.countdown == 0 && o.delay == 5, "the other kind's choices stay");
}

fn picker(mode: Mode) -> Snip {
    let mons = vec![Mon { rect: M, scale: 1.0 }, Mon { rect: M2, scale: 1.25 }];
    let wins = vec![Win { rect: IRect::new(100, 100, 700, 500), title: "A".into(), hwnd: 0 }, Win { rect: IRect::new(2800, 100, 3400, 600), title: "B".into(), hwnd: 0 }];
    Snip::new(mons, wins, Opts { mode, ..Opts::default() }, 0, 0)
}

fn text_w(s: &str, f: Font) -> f32 {
    s.chars().count() as f32 * f.size * 0.55
}

#[test]
fn dragging_a_region_selects_it_then_the_handles_and_the_body_edit_it() {
    let mut s = picker(Mode::Region);
    assert_eq!(s.press((100, 100), Hit::Canvas, 0), Act::None);
    s.move_to((400, 300), 1);
    assert_eq!(s.target(), Some(IRect::new(100, 100, 400, 300)));
    assert!(!s.ready(), "still dragging: no action bar");
    s.release(2);
    assert!(s.ready());
    // the east handle
    assert_eq!(s.grip_at((400, 200)), Some(Grip::E));
    s.press((400, 200), Hit::Canvas, 3);
    s.move_to((500, 260), 4);
    s.release(5);
    assert_eq!(s.target(), Some(IRect::new(100, 100, 500, 300)));
    // inside it moves
    assert_eq!(s.grip_at((300, 200)), Some(Grip::Move));
    s.press((300, 200), Hit::Canvas, 6);
    s.move_to((310, 210), 7);
    s.release(8);
    assert_eq!(s.target(), Some(IRect::new(110, 110, 510, 310)));
    // a click outside starts afresh; one that drags nothing selects nothing
    s.press((900, 900), Hit::Canvas, 9);
    s.release(10);
    assert_eq!(s.target(), None);
}

#[test]
fn a_selection_starts_on_the_monitor_where_it_was_pressed_and_the_toolbar_follows() {
    let mut s = picker(Mode::Region);
    s.press((3000, 200), Hit::Canvas, 0);
    s.move_to((200, 900), 1);
    s.release(2);
    assert_eq!(s.active, 1);
    assert_eq!(s.target(), Some(IRect::new(2560, 200, 3000, 900)));
}

#[test]
fn window_mode_takes_the_window_under_the_pointer_and_full_screen_the_monitor() {
    let mut s = picker(Mode::Window);
    s.move_to((200, 200), 0);
    assert_eq!(s.showing(0), Some(IRect::new(100, 100, 700, 500)));
    assert_eq!(s.label_text(), "A · 600 × 400");
    s.move_to((1500, 900), 1);
    assert_eq!(s.showing(1), None);
    s.move_to((3000, 300), 2);
    assert_eq!(s.press((3000, 300), Hit::Canvas, 3), Act::Capture { copy_only: false });
    assert_eq!(s.target(), Some(IRect::new(2800, 100, 3400, 600)));
    let mut f = picker(Mode::Full);
    f.move_to((3000, 300), 0);
    assert_eq!(f.press((3000, 300), Hit::Canvas, 1), Act::Capture { copy_only: false });
    assert_eq!(f.target(), Some(M2));
}

#[test]
fn the_keys_and_the_controls_do_what_the_mockup_does() {
    let mut s = picker(Mode::Region);
    assert_eq!(s.key(Key::Char('v'), 0), Act::None);
    assert_eq!(s.opts.kind, Kind::Rec);
    s.key(Key::Char('F'), 1);
    assert_eq!((s.opts.mode, s.target()), (Mode::Full, Some(M)));
    s.key(Key::Char('w'), 2);
    assert_eq!(s.target(), None);
    s.press((0, 0), Hit::Ctl(Ctl::Gear), 3);
    assert!(s.opts_open);
    assert_eq!(s.key(Key::Esc, 4), Act::None, "Esc closes the popover first");
    assert!(!s.opts_open);
    assert_eq!(s.key(Key::Esc, 5), Act::Cancel);
    assert_eq!(s.press((0, 0), Hit::Ctl(Ctl::Close), 6), Act::Cancel);
    s.key(Key::Char('f'), 7);
    assert_eq!(s.key(Key::Enter, 8), Act::Capture { copy_only: false });
    assert_eq!(s.press((0, 0), Hit::Ctl(Ctl::Copy), 9), Act::Capture { copy_only: true });
}

#[test]
fn the_chrome_stands_where_the_mockup_puts_it() {
    let mut s = picker(Mode::Region);
    let lay = s.layout(0, &mut |t, f| text_w(t, f));
    // the toolbar: 550 x 48, 16 down, in the middle of a 2560 wide monitor
    assert_eq!(lay.tool, Some(Rect::new(1005.0, 16.0, 550.0, 48.0)));
    assert_eq!(lay.rect_of(Ctl::Kind(Kind::Shot)), Some(Rect::new(1014.0, 23.0, 40.0, 34.0)));
    assert_eq!(lay.rect_of(Ctl::Mode(Mode::Window)), Some(Rect::new(1005.0 + 109.0 + 3.0 + 112.0, 23.0, 112.0, 34.0)));
    assert_eq!(lay.rect_of(Ctl::Gear), Some(Rect::new(1005.0 + 468.0, 22.0, 36.0, 36.0)));
    assert_eq!(lay.hit(1070.0, 30.0), Hit::Ctl(Ctl::Kind(Kind::Rec)));
    assert_eq!(lay.hit(10.0, 500.0), Hit::Canvas);
    assert_eq!(s.layout(1, &mut |t, f| text_w(t, f)).tool, None, "the other monitor has no toolbar");
    // a selection: the action bar below it, the size label under that
    s.press((100, 100), Hit::Canvas, 0);
    s.move_to((400, 300), 1);
    s.release(2);
    let lay = s.layout(0, &mut |t, f| text_w(t, f));
    let bar = lay.bar.expect("the action bar");
    assert_eq!((bar.y, bar.h), (312.0, 40.0));
    assert_eq!(lay.label.map(|l| l.y), Some(360.0));
    assert!(lay.rect_of(Ctl::Copy).is_some() && lay.rect_of(Ctl::Go).is_some() && lay.rect_of(Ctl::Cancel).is_some());
    // a selection at the bottom puts the bar above it
    s.press((100, 1300), Hit::Canvas, 3);
    s.move_to((400, 1400), 4);
    s.release(5);
    let lay = s.layout(0, &mut |t, f| text_w(t, f));
    assert_eq!(lay.bar.map(|b| b.y), Some(1248.0));
    // the popover opens under the toolbar, right-aligned to it, 251 high with three switches
    s.opts_open = true;
    let lay = s.layout(0, &mut |t, f| text_w(t, f));
    let pop = lay.pop.expect("the popover");
    assert_eq!((pop.x + pop.w, pop.y, pop.h), (1555.0, 72.0, 251.0));
}

#[test]
fn the_control_makes_room_for_the_hours() {
    let w = |t: &str| pill_width(&mut |s, f| text_w(s, f), true, t);
    assert_eq!((w("0:07"), w("9:59")), (w("0:00"), w("0:00")));
    assert_eq!(w("12:34"), w("0:00"), "the box has a minimum that holds minutes");
    assert!(w("1:02:03") > w("0:00"), "hours do not fit it");
    assert_eq!(w("1:02:03"), w("9:59:59"));
}

#[test]
fn the_toolbar_on_a_narrow_monitor_keeps_its_close_button_on_screen() {
    let mons = vec![Mon { rect: IRect::new(0, 0, 1000, 800), scale: 2.0 }]; // 500 DIPs wide: narrower than the 550 toolbar
    let s = Snip::new(mons, vec![], Opts::default(), 0, 0);
    let lay = s.layout(0, &mut |t, f| text_w(t, f));
    let close = lay.rect_of(Ctl::Close).expect("close");
    assert!(close.x >= 0.0 && close.x + close.w <= 500.0, "{close:?}");
}

#[test]
fn the_countdown_shows_each_second_and_fires_when_the_last_one_is_gone() {
    let mut c = Countdown::new(3);
    assert_eq!(c.shown(), 3);
    assert!(!c.tick());
    assert_eq!(c.shown(), 2);
    assert!(!c.tick());
    assert!(c.tick(), "the third second ends it");
    assert!(Countdown::new(0).tick(), "no wait fires at the first tick");
    // the choices of the popover are what start it: 0, 3 or 5 seconds, each kind with its own
    let mut o = Opts::default();
    o.set_wait(5);
    assert_eq!(Countdown::new(o.wait()).shown(), 5);
    o.kind = Kind::Rec;
    assert_eq!(Countdown::new(o.wait()).shown(), 3, "a recording counts down 3 s by default");
}

#[test]
fn the_clock_text_is_short_and_the_meter_follows_the_level() {
    assert_eq!(clock_text(24), "0:24");
    assert_eq!(clock_text(75), "1:15");
    assert_eq!(clock_text(3723), "1:02:03");
    let silent = meter_bars(0.0, 1.0);
    assert!(silent.iter().all(|&b| b == 0.0));
    assert!(meter_bars(1.0, 0.3).iter().all(|&b| (0.0..=1.0).contains(&b) && b > 0.4));
}

#[test]
fn the_recording_control_goes_under_the_area_only_when_the_area_touches_the_top() {
    assert_eq!(pill_top(Rect::new(300.0, 120.0, 840.0, 560.0), 900.0, false), 16.0);
    assert_eq!(pill_top(Rect::new(300.0, 0.0, 840.0, 400.0), 900.0, false), 414.0);
    assert_eq!(pill_top(Rect::new(0.0, 0.0, 1440.0, 900.0), 900.0, true), 16.0);
}

// ---- the strip of windows

fn raw(hwnd: isize, title: &str, r: (i32, i32, i32, i32), minimized: bool) -> RawWin {
    RawWin { hwnd, title: title.into(), rect: IRect::new(r.0, r.1, r.2, r.3), minimized }
}

/// Two monitors (2560 x 1440 and 1920 x 1080) and these windows, topmost first.
fn desktop() -> Vec<RawWin> {
    vec![
        raw(1, "P", (0, 600, 100, 1000), false),       // a small window in front of G: 10 % of it
        raw(2, "A", (100, 100, 700, 500), false),      // in sight
        raw(3, "B", (200, 150, 600, 450), false),      // behind A, wholly
        raw(4, "C", (300, 300, 900, 700), true),       // minimized
        raw(5, "D", (2800, 100, 3400, 600), false),    // on the other monitor
        raw(6, "E", (1000, 100, 1800, 800), false),    // in sight
        raw(7, "F", (1400, 100, 2200, 800), false),    // half of it behind E
        raw(8, "G", (0, 600, 1000, 1000), false),      // 90 % in sight
    ]
}

fn titles(strip: &[PickWin]) -> Vec<&str> {
    strip.iter().map(|w| w.title.as_str()).collect()
}

#[test]
fn the_strip_lists_what_is_in_sight_then_covered_then_minimized_then_other_monitors() {
    let mons = [Mon { rect: M, scale: 1.0 }, Mon { rect: M2, scale: 1.0 }];
    let strip = strip_of(&desktop(), &mons, 0);
    assert_eq!(titles(&strip), ["P", "A", "E", "G", "B", "F", "C", "D"], "z-order inside each group");
    let at: Vec<Where> = strip.iter().map(|w| w.at).collect();
    assert_eq!(at[..4], [Where::Visible; 4]);
    assert_eq!(at[4..], [Where::Covered, Where::Covered, Where::Minimized, Where::Monitor(1)]);
    assert_eq!(Where::Visible.tag(), None);
    assert!(Where::Monitor(1).tag().is_some_and(|t| t.ends_with('2')), "the tag counts monitors from 1");
    // seen from the other monitor: its own window is in sight, the rest is "Monitor 1" (a minimized one stays minimized)
    let from_2 = strip_of(&desktop(), &mons, 1);
    assert_eq!(titles(&from_2), ["D", "C", "P", "A", "B", "E", "F", "G"]);
    assert_eq!((from_2[0].at, from_2[1].at, from_2[2].at), (Where::Visible, Where::Minimized, Where::Monitor(0)));
}

#[test]
fn a_window_mostly_off_the_monitor_counts_by_what_is_on_it_and_one_wholly_off_is_covered() {
    let mons = [Mon { rect: M, scale: 1.0 }];
    let wins = [raw(1, "half", (2300, 100, 2820, 500), false), raw(2, "gone", (-900, 100, -300, 500), false)];
    let at: Vec<Where> = strip_of(&wins, &mons, 0).iter().map(|w| w.at).collect();
    assert_eq!(at, [Where::Visible, Where::Covered]);
}

#[test]
fn a_picture_is_cut_for_the_card_from_its_top_left_and_averaged() {
    // a wide window: scaled to the card's height, its right part is cut off (the card shows its first 280 columns)
    let (w, h) = (560, 168);
    let px: Vec<u32> = (0..w * h).map(|i| if (i % w) < 140 { 0xff00_00ff } else { 0xffff_0000 }).collect();
    let t = thumb_of(&px, w, h, 1.0).expect("a thumb");
    assert_eq!((t.w, t.h, t.px.len()), (140, 84, 140 * 84));
    assert_eq!(t.px[0], 0xff00_00ff, "the top left corner of the window is the card's");
    // two window columns to a card column: the colour changes at the card's column 70
    assert_eq!((t.px[69], t.px[70]), (0xff00_00ff, 0xffff_0000));
    // averaged: stripes of black and white are grey, not one of them
    let stripes: Vec<u32> = (0..280 * 168).map(|i| if (i % 280) % 2 == 0 { 0xff00_0000 } else { 0xffff_ffff }).collect();
    let g = thumb_of(&stripes, 280, 168, 1.0).expect("a thumb");
    let c = g.px[10] & 255;
    assert!((120..=135).contains(&c), "{c}");
    // a small window is blown up to cover the card, and a scale of 1.5 makes a picture of 210 x 126 pixels
    let tiny = thumb_of(&[0xff12_3456; 4], 2, 2, 1.5).expect("a thumb");
    assert_eq!((tiny.w, tiny.h, tiny.px[0]), (210, 126, 0xff12_3456));
    assert!(thumb_of(&[], 0, 0, 1.0).is_none() && thumb_of(&[0; 3], 2, 2, 1.0).is_none());
}

/// A picker on a 1440 x 900 monitor with `n` windows in sight in its strip (more than 7 do not fit).
fn strip_picker(n: usize, kind: Kind) -> Snip {
    let mons = vec![Mon { rect: IRect::new(0, 0, 1440, 900), scale: 1.0 }];
    let raws: Vec<RawWin> = (0..n).map(|i| raw(i as isize + 1, &format!("w{i}"), (10 + i as i32 * 60, 100, 50 + i as i32 * 60, 140), false)).collect();
    let wins: Vec<Win> = raws.iter().map(|r| Win { rect: r.rect, title: r.title.clone(), hwnd: r.hwnd }).collect();
    let mut s = Snip::new(mons.clone(), wins, Opts { mode: Mode::Window, kind, ..Opts::default() }, 0, 0);
    s.set_strip(strip_of(&raws, &mons, 0), 0);
    s
}

#[test]
fn the_strip_stands_where_the_mockup_puts_it() {
    let lay = strip_picker(7, Kind::Shot).layout(0, &mut |t, f| text_w(t, f));
    // seven cards: 24 + 7 * 150 + 6 * 8 wide, a 32 high head, 117 high cards, 20 above the bottom edge
    assert_eq!(lay.strip, Some(Rect::new(159.0, 709.0, 1122.0, 171.0)));
    assert_eq!(lay.cards[0], (0, Rect::new(171.0, 751.0, 150.0, 117.0)));
    assert_eq!(lay.cards[1].1.x, 171.0 + 158.0);
    assert_eq!(lay.scroll_max, 0.0);
    assert_eq!(lay.hit(200.0, 800.0), Hit::Ctl(Ctl::Pick(0)));
    assert_eq!(lay.hit(163.0, 800.0), Hit::Ctl(Ctl::Strip), "the strip's padding takes the press and does nothing");
    assert_eq!(lay.hit(700.0, 300.0), Hit::Canvas);
    // eleven do not fit: the strip stops at 1160, grows a scrollbar, and the wheel moves the cards
    let mut s = strip_picker(11, Kind::Shot);
    let lay = s.layout(0, &mut |t, f| text_w(t, f));
    assert_eq!(lay.strip, Some(Rect::new(140.0, 699.0, 1160.0, 181.0)));
    assert_eq!(lay.scroll_max, 11.0 * 150.0 + 10.0 * 8.0 - 1136.0);
    s.scroll_by(100.0);
    assert_eq!(s.layout(0, &mut |t, f| text_w(t, f)).cards[0].1.x, 152.0 - 100.0);
    s.scroll_by(10_000.0);
    let lay = s.layout(0, &mut |t, f| text_w(t, f));
    assert_eq!(lay.cards[10].1.x + 150.0, 152.0 + 1136.0, "the last card ends at the end of the view");
    s.scroll_by(-10_000.0);
    assert_eq!(s.layout(0, &mut |t, f| text_w(t, f)).cards[0].1.x, 152.0);
}

#[test]
fn a_card_under_the_pointer_outlines_its_window_and_lights_up_and_a_click_picks_it() {
    let mut s = strip_picker(5, Kind::Shot);
    assert!(s.strip_on());
    s.move_to((700, 400), 1); // the screen under the strip: nothing there
    s.point_at(Some(Ctl::Pick(2)), 2);
    assert!(s.over_strip());
    assert_eq!(s.showing(2), Some(IRect::new(130, 100, 170, 140)), "w2's frame");
    assert_eq!(s.label_text(), "w2 · 40 × 40");
    assert!((s.val(Ani::Lit(2), 1000) - 1.0).abs() < 1e-3 && s.val(Ani::Lit(1), 1000) < 1e-3);
    // the screen under the strip is not pointed at while the pointer is on it
    s.move_to((70, 120), 3);
    assert_eq!(s.hover, None);
    assert_eq!(s.press((200, 800), Hit::Ctl(Ctl::Pick(3)), 4), Act::Window(3));
    s.release(5);
    // pointing at a window on the screen lights its card; the card is the one of that window (the strip is in z-order here)
    s.point_at(None, 6);
    s.move_to((190, 120), 7);
    assert_eq!(s.hover, Some(3));
    assert!((s.val(Ani::Lit(3), 1000) - 1.0).abs() < 1e-3 && s.val(Ani::Lit(2), 1000) < 1e-3);
    // a card chosen is the selection and the strip goes away with it
    s.choose(IRect::new(130, 100, 170, 140), 8);
    assert!(!s.strip_on() && s.ready());
    assert_eq!(s.target(), Some(IRect::new(130, 100, 170, 140)));
}

#[test]
fn the_strip_comes_up_in_window_mode_only_and_goes_with_the_popover_and_the_countdown() {
    let mut s = strip_picker(3, Kind::Shot);
    assert!(s.strip_on());
    s.set_mode(Mode::Region, 1);
    assert!(!s.strip_on());
    s.set_mode(Mode::Window, 2);
    assert!(s.strip_on() && s.busy(100), "it slides in over .28 s");
    assert!(!s.busy(10_000));
    s.press((0, 0), Hit::Ctl(Ctl::Gear), 3);
    assert!(!s.strip_on());
    assert_eq!(s.key(Key::Esc, 4), Act::None);
    assert!(s.strip_on());
    s.counting = true;
    assert!(!s.strip_on());
    s.counting = false;
    // no windows: nothing to pick for a screenshot
    let mut none = strip_picker(0, Kind::Shot);
    assert!(!none.strip_on());
    assert_eq!(none.layout(0, &mut |t, f| text_w(t, f)).strip, None);
    // a recording offers the whole screen instead
    none.set_kind(Kind::Rec, 5);
    assert!(none.strip_on());
    let lay = none.layout(0, &mut |t, f| text_w(t, f));
    let to_full = lay.rect_of(Ctl::ToFull).expect("the button");
    assert_eq!((lay.strip.map(|r| r.h), to_full.h), (Some(56.0), 30.0));
    assert_eq!(none.press((0, 0), Hit::Ctl(Ctl::ToFull), 6), Act::None);
    assert_eq!((none.opts.mode, none.target()), (Mode::Full, Some(IRect::new(0, 0, 1440, 900))));
}

#[test]
fn a_recording_takes_what_is_on_this_screen_only() {
    let mons = vec![Mon { rect: M, scale: 1.0 }, Mon { rect: M2, scale: 1.0 }];
    let strip = strip_of(&desktop(), &mons, 0);
    let mut s = Snip::new(mons, Vec::new(), Opts { mode: Mode::Window, ..Opts::default() }, 0, 0);
    s.set_strip(strip, 0);
    let n = |s: &Snip| s.layout(0, &mut |t, f| text_w(t, f)).cards.len();
    assert_eq!(n(&s), 8);
    s.set_kind(Kind::Rec, 1);
    assert_eq!(n(&s), 7, "the window of the other monitor is not offered");
    s.set_kind(Kind::Shot, 2);
    assert_eq!(n(&s), 8);
}

#[test]
fn a_screenshot_during_recording_cannot_switch_to_recording() {
    let mut s = picker(Mode::Region);
    s.rec_blocked = true;
    s.set_kind(Kind::Rec, 100);
    assert_eq!(s.opts.kind, Kind::Shot);
}

#[test]
fn capture_notification_preferences_are_independent_and_persistent() {
    let mut o = Opts::default();
    o.toggle(2);
    assert!(!o.notify && o.rec_notify);
    o.kind = Kind::Rec;
    o.toggle(2);
    assert!(!o.notify && !o.rec_notify);
    o.kind = Kind::Shot;
    o.toggle(2);
    assert!(o.notify && !o.rec_notify);
    assert_eq!(Opts::parse(&o.to_text()), o);
    assert!(!Opts::parse("notify=0").rec_notify);
    assert!(Opts::parse("rec_notify=1\nnotify=0").rec_notify);
}
