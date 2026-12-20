use super::*;

fn view(apps: usize) -> View {
    View {
        style: Style::Classic,
        side: Side::Bottom,
        size: 1,
        align_left: false,
        start_left: false,
        buttons: [true; 6],
        icon: 0,
        screen: (1440.0, 900.0),
        full: true,
        op: 0.85,
        apps: (0..apps).map(|_| AppView { icon: HICON(std::ptr::null_mut()), wins: 1, active: false, flash: false, color: Rgba::hex(0x62a0ea) }).collect(),
        tray: vec![],
        battery: None,
        effects: true,
        vol: (50, false),
        net: Net::Wifi(80),
        lang: "RUS".into(),
        time: "03:57".into(),
        date: "11/26/2026".into(),
        unread: 0,
        dnd: false,
        rec: None,
        alarm: None,
        desk_on: false,
        mon: Vec::new(),
        mon_graph: false,
        tray2: false,
        blink: Vec::new(),
    }
}

#[test]
fn classic_bar_matches_the_mockup_numbers() {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    // SAFETY: COM for WIC on the test thread.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok() };
    let mut g = Gfx::new(1.0).expect("direct2d");
    let v = view(8);
    let sh = shape(v.style, v.side, v.size);
    let lay = layout(&mut g, &v, &sh, sh.thick, Some(1440.0), 0.0);
    let cx = |k: i32| lay.rect_of(k).map(|r| r.cx()).unwrap();
    assert!((cx(0) - 573.5).abs() < 0.6, "start {}", cx(0));
    for (i, want) in [636.5, 682.5, 728.5, 774.5, 820.5, 866.5, 912.5, 958.5].into_iter().enumerate() {
        assert!((cx(i as i32 + 1) - want).abs() < 0.6, "app {i}: {} vs {want}", cx(i as i32 + 1));
    }
    assert_eq!(lay.rect_of(GEAR).map(|r| (r.x, r.w, r.h)), Some((10.0, 40.0, 40.0)));
    assert_eq!(lay.hit(cx(3), 27.0), 3);
    assert_eq!(lay.hit(cx(3) + 23.0, 27.0), NONE); // the 4 px gap between two buttons
    let clock = lay.rect_of(CLOCK).unwrap();
    assert!((clock.x + clock.w - 1416.0).abs() < 0.5, "the clock ends 14 px earlier than it did: the show-desktop button's room");
}

#[test]
fn the_clock_makes_room_for_its_badge_and_the_rest_of_the_bar_gives_way() {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    // SAFETY: COM for WIC on the test thread.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok() };
    let mut g = Gfx::new(1.0).expect("direct2d");
    let v = view(8);
    let sh = shape(v.style, v.side, v.size);
    let plain = layout(&mut g, &v, &sh, sh.thick, Some(1440.0), 0.0);
    let wide = layout(&mut g, &v, &sh, sh.thick, Some(1440.0), BADGE_ROOM);
    let (a, b) = (plain.rect_of(CLOCK).unwrap(), wide.rect_of(CLOCK).unwrap());
    assert!((b.w - a.w - 24.0).abs() < 1e-3, "padding 10 -> 34 on the right");
    assert!((a.x + a.w - (b.x + b.w)).abs() < 1e-3, "the clock stays at the bar's end");
    let (qs_a, qs_b) = (plain.rect_of(SYS_GRP).unwrap(), wide.rect_of(SYS_GRP).unwrap());
    assert!((qs_a.x - qs_b.x - 24.0).abs() < 1e-3, "the group before it moves left by the same");
}

fn live(now: u64) -> Live {
    Live { now, hot: NONE, press: NONE, ..Default::default() }
}

fn bar() -> Bar {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    // SAFETY: COM for WIC on the test thread.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok() };
    Bar::new(1.0).expect("direct2d")
}

#[test]
fn windows_sit_where_the_mockup_puts_the_bar() {
    let mut b = bar();
    let mut v = view(8);
    b.frame(&v, &live(0));
    let p = b.frame(&v, &live(10_000));
    // classic: the whole width, 54 high at the bottom, the 14 px strip for jumping icons above it; no shadow
    assert_eq!((p.bar, p.win, p.alpha, p.shadow), ((0, 846, 1440, 54), (0, 832, 1440, 68), 255, None));
    v.style = Style::Floating;
    b.frame(&v, &live(10_000));
    let p = b.frame(&v, &live(20_000));
    assert_eq!((p.bar, p.rest), ((8, 838, 1424, 54), (8, 838, 1424, 54)));
    assert_eq!(p.shadow, Some((8 - 75, 838 - 75, 1424 + 150, 54 + 150 + 20)));
    v.style = Style::Dock;
    b.frame(&v, &live(20_000));
    let p = b.frame(&v, &live(30_000));
    let (x, y, w, h) = p.bar;
    assert_eq!((y, h), (900 - 10 - 64, 64));
    assert!((x * 2 + w - 1440).abs() <= 1, "centred");
    assert!(p.shadow.is_some());
    v.side = Side::Left;
    v.style = Style::Classic;
    b.frame(&v, &live(30_000));
    let p = b.frame(&v, &live(40_000));
    assert_eq!(p.bar, (0, 0, 54, 900));
}

#[test]
fn hiding_slides_the_bar_out_and_back() {
    let mut b = bar();
    let v = view(3);
    b.frame(&v, &live(0));
    let shown = b.frame(&v, &live(10_000));
    let hide = Live { hidden: true, ..live(10_000) };
    let first = b.frame(&v, &hide);
    assert_eq!(first.bar, shown.bar, "starts from where it stands");
    let mid = b.frame(&v, &Live { hidden: true, ..live(10_150) });
    assert!(mid.bar.1 > shown.bar.1 && !mid.gone && mid.busy);
    let end = b.frame(&v, &Live { hidden: true, ..live(10_400) });
    assert!(end.gone && end.bar.1 >= 900 - 54 + 54 + 14 - 1, "{end:?}");
    assert_eq!(end.rest, shown.rest);
    b.frame(&v, &live(11_000));
    let back = b.frame(&v, &live(11_400));
    assert_eq!(back.bar, shown.bar);
}

#[test]
fn a_frame_reaches_a_layered_window() {
    use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_POPUP};
    use windows::core::w;
    let mut b = bar();
    b.frame(&view(3), &live(0));
    // SAFETY: a popup that is never shown, destroyed again below.
    unsafe {
        let hw = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW, w!("STATIC"), None, WS_POPUP, 0, 0, 1, 1, None, None, None, None).expect("window");
        assert!(b.surfaces().0.present(hw, 0, 0, 255));
        let _ = DestroyWindow(hw);
    }
}

#[test]
fn a_frame_reaches_a_composed_window() {
    use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_POPUP};
    use windows::core::w;
    // SAFETY: COM for WIC on the test thread.
    unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED).ok().ok() };
    if !gfx::compose_windows() {
        return; // no DirectComposition on this machine: the layered path above is the one that runs
    }
    let mut b = bar();
    b.frame(&view(3), &live(0));
    let p = b.frame(&view(3), &live(10_000));
    // SAFETY: a popup that is never shown, destroyed again below.
    unsafe {
        let hw = CreateWindowExW(WINDOW_EX_STYLE(gfx::window_ex()), w!("STATIC"), None, WS_POPUP, 0, 0, 1, 1, None, None, None, None).expect("window");
        assert!(b.surfaces().0.present(hw, 0, 0, 255), "the frame did not reach the window's visual");
        gfx::shape(hw, b.shape());
        gfx::commit();
        assert_eq!(b.surfaces().0.size(), (p.win.2, p.win.3));
        assert!(b.surfaces().0.pixels().is_empty(), "a composed frame lives on the GPU, not in a DIB");
        // the GPU goes away: the next frame makes a device, surfaces and the window's visual anew, and the frame is shown again
        gfx::lose_device();
        assert!(!b.surfaces().0.is_current(), "the lost device took the pixels");
        b.frame(&view(3), &live(10_016));
        assert!(b.surfaces().0.is_current() && b.surfaces().0.present(hw, 0, 0, 255), "the frame after the loss did not reach the window");
        gfx::commit();
        let _ = DestroyWindow(hw);
    }
    gfx::compose_off();
}

#[test]
fn the_region_is_the_bar_and_a_column_over_each_lifted_icon() {
    // a bottom bar: the 14 px strip above it gets a column per lifted icon, nothing else
    let r = bar_region((0, 14, 1440, 54), 16, 14, &[(100, 160), (-5, 30), (1400, 1500)]);
    assert_eq!(r[0], Rgn { x: 0, y: 14, w: 1440, h: 54, r: 16 });
    assert_eq!(&r[1..], &[Rgn { x: 100, y: 0, w: 60, h: 14, r: 0 }, Rgn { x: 0, y: 0, w: 30, h: 14, r: 0 }, Rgn { x: 1400, y: 0, w: 40, h: 14, r: 0 }]);
    // a side bar's window is the bar: no strip
    assert_eq!(bar_region((0, 0, 54, 900), 16, 0, &[(0, 40)]), vec![Rgn { x: 0, y: 0, w: 54, h: 900, r: 16 }]);
}

#[test]
fn hovering_an_app_lifts_it_out_of_the_region_and_leaving_takes_it_back() {
    let mut b = bar();
    let v = view(8);
    b.frame(&v, &live(0));
    b.frame(&v, &live(10_000));
    let at_rest = b.shape().map(<[Rgn]>::to_vec).expect("a shape at rest");
    assert_eq!(at_rest, vec![Rgn { x: 0, y: 14, w: 1440, h: 54, r: 0 }], "a flat bar at rest: its rectangle, the strip above it clicks through");
    // the pointer on app 3: its icon jumps up, and the column over it (the button and 10 px each side) is part of the region
    let hot = Live { hot: 3, ..live(10_000) };
    b.frame(&v, &hot);
    b.frame(&v, &Live { now: 10_450, ..hot });
    let r = b.layout().rect_of(3).expect("app 3");
    let lifted = b.shape().map(<[Rgn]>::to_vec).expect("a shape");
    assert_eq!(lifted.len(), 2, "the bar and one column over app 3 and its neighbours (they zoom a little too, the columns touch): {lifted:?}");
    assert!(lifted.iter().any(|g| g.y == 0 && (g.x as f32) <= r.x - 10.0 && ((g.x + g.w) as f32) >= r.x + r.w + 10.0), "{lifted:?}");
    // away again: the columns are gone once the icons are home
    b.frame(&v, &Live { now: 10_450, ..live(10_450) });
    b.frame(&v, &live(11_800));
    assert_eq!(b.shape().map(<[Rgn]>::to_vec), Some(at_rest));
    // the dock's and the floating bar's corners are round
    let mut f = view(8);
    f.style = Style::Floating;
    b.frame(&f, &live(12_000));
    assert_eq!(b.shape(), None, "the theme is changing: the whole window until it has settled");
    b.frame(&f, &live(13_000));
    assert_eq!(b.shape().map(|s| s[0].r), Some(16));
}

#[test]
fn app_hover_uses_one_backing_without_relighting_the_active_window() {
    // Drive actual motion in every style/side. The accent indicator, icon
    // lift/zoom and jump-list backing are independent of hover opacity.
    for style in [Style::Classic, Style::Floating, Style::Dock] {
        for side in [Side::Bottom, Side::Left, Side::Right] {
            let mut b = bar();
            let mut v = view(3);
            v.style = style;
            v.side = side;
            v.apps[1].active = true;
            b.frame(&v, &live(0));
            b.frame(&v, &live(10_000));
            let alpha = |b: &Bar, key, now| b.motion.val(key, BG, now);
            let eq = |a: f32, x: f32| assert!((a - x).abs() < 1e-3, "{a} != {x}");
            eq(alpha(&b, 2, 10_000), 0.11);
            eq(alpha(&b, 1, 10_000), 0.0);
            let hot = Live { hot: 2, ..live(10_000) };
            b.frame(&v, &hot);
            for t in [10_050, 10_150, 10_450] {
                b.frame(&v, &Live { now: t, ..hot });
                eq(alpha(&b, 2, t), 0.11);
            }
            assert!(b.motion.val(2, ZOOM, 10_450) > 1.0, "active icon keeps its hover zoom");
            let press = Live { hot: 2, press: 2, ..live(10_450) };
            b.frame(&v, &press);
            b.frame(&v, &Live { now: 10_750, ..press });
            eq(alpha(&b, 2, 10_750), 0.11);
            let other = Live { hot: 1, ..live(10_750) };
            b.frame(&v, &other);
            b.frame(&v, &Live { now: 11_200, ..other });
            eq(alpha(&b, 2, 11_200), 0.11);
            eq(alpha(&b, 1, 11_200), 0.10);
            let jump = Live { hot: 1, jump: Some(1), ..live(11_200) };
            b.frame(&v, &jump);
            b.frame(&v, &Live { now: 11_650, ..jump });
            eq(alpha(&b, 1, 11_650), 0.11);
            let open = Live { jump: Some(1), ..live(11_650) };
            b.frame(&v, &open);
            b.frame(&v, &Live { now: 12_100, ..open });
            eq(alpha(&b, 1, 12_100), 0.11);
            b.frame(&v, &live(12_100));
            b.frame(&v, &live(12_550));
            eq(alpha(&b, 1, 12_550), 0.0);
            eq(alpha(&b, 2, 12_550), 0.11);
        }
    }
}

#[test]
fn active_app_backing_pixels_are_unchanged_during_hover_animation() {
    // Read an actual DIB frame at the lower corners of the active button,
    // away from the moving icon and the centred running-window indicator.
    // The old inset hover plate overpainted these pixels.
    gfx::compose_off();
    let mut b = bar();
    let mut v = view(3);
    b.frame(&v, &live(0));
    b.frame(&v, &live(10_000));
    let sample = |b: &Bar| {
        let r = b.layout().rect_of(2).expect("app 2");
        let (w, h) = b.surfaces().0.size();
        let pixels = b.surfaces().0.pixels();
        assert_eq!(pixels.len(), (w * h) as usize, "DIB frame");
        let y = (r.y + r.h - 9.0).round() as usize;
        [(r.x + 8.0).round() as usize, (r.x + r.w - 8.0).round() as usize]
            .map(|x| pixels[y * w as usize + x])
    };
    let bare = sample(&b);
    v.apps[1].active = true;
    b.frame(&v, &live(10_000));
    b.frame(&v, &live(10_500));
    let active = sample(&b);
    assert_ne!(bare, active, "sample the actual active backing");
    let hover = Live { hot: 2, ..live(10_500) };
    b.frame(&v, &hover);
    for now in [10_550, 10_650, 10_950] {
        b.frame(&v, &Live { now, ..hover });
        assert_eq!(sample(&b), active, "no second backing at {now}");
    }
    b.frame(&v, &live(10_950));
    b.frame(&v, &live(11_400));
    assert_eq!(sample(&b), active, "the active backing remains after hover");
}

#[test]
fn a_dragged_app_button_follows_the_pointer_and_the_rest_of_the_bar_steps_back() {
    let mut b = bar();
    let v = view(8);
    b.frame(&v, &live(0));
    b.frame(&v, &live(10_000));
    let mid = |b: &Bar, key: i32| b.layout().rect_of(key).expect("an app button").cx();
    let (m2, m3, m8) = (mid(&b, 2), mid(&b, 3), mid(&b, 8));
    let shift = |b: &Bar, l: &Live, key: i32| app_shift(&b.lay, &b.motion, l, b.lay.items.iter().find(|it| it.key == key).unwrap(), false);
    let near = |a: f32, to: f32| (a - to).abs() < 1e-3;
    assert!(near(b.motion.val(BAR_KEY, DIM, 10_000), 0.0) && near(shift(&b, &live(10_000), 2), 0.0), "at rest nothing is dimmed or moved");

    // app 2 is picked up and carried 10 to the right, with the pointer still over it
    let d = Live { hot: 2, drag: Some((2, m2 + 10.0)), ..live(10_000) };
    b.frame(&v, &d);
    b.frame(&v, &Live { now: 10_500, ..d });
    assert!(near(b.motion.val(BAR_KEY, DIM, 10_500), 1.0), "the rest of the bar has stepped back");
    assert!(near(b.motion.val(2, CARRY, 10_500), 1.0) && near(b.motion.val(2, MARK, 10_500), 1.0), "the button is lifted and its slot marked");
    assert!(near(b.motion.val(3, CARRY, 10_500), 0.0) && near(b.motion.val(3, MARK, 10_500), 0.0));
    assert!(near(b.motion.val(2, LIFT, 10_500), 0.0) && near(b.motion.val(2, BG, 10_500), 0.0), "nothing lights up under the pointer while it carries");
    assert!(near(shift(&b, &Live { now: 10_500, ..d }, 2), 10.0), "it is where the pointer has it");

    // it passes app 3: the list is reordered, so slot 3 is its own now and slot 2 shows the app that stood in 3, which
    // starts from where it stood and glides over
    let d = Live { drag: Some((3, m3 - 5.0)), ..live(10_500) };
    b.frame(&v, &d);
    assert!(near(b.motion.val(2, SLIDE, 10_500), m3 - m2), "{}", b.motion.val(2, SLIDE, 10_500));
    assert!(near(b.motion.val(3, CARRY, 10_500), 1.0) && near(b.motion.val(2, CARRY, 10_500), 0.0), "the lift went with the button");
    assert!(near(b.motion.val(3, MARK, 10_500), 1.0) && near(b.motion.val(2, MARK, 10_500), 0.0), "and so did the mark");
    let d = Live { now: 11_500, ..d };
    b.frame(&v, &d);
    assert!(near(b.motion.val(2, SLIDE, 11_500), 0.0), "the neighbour has arrived");
    assert!(near(shift(&b, &d, 3), -5.0));
    // the rest of the bar is no place for an app button: it stops at the last one
    assert!(near(shift(&b, &Live { drag: Some((3, 5000.0)), ..d }, 3), m8 - m3));
    assert!(near(shift(&b, &Live { drag: Some((3, -5000.0)), ..d }, 3), mid(&b, 1) - m3));

    // let go: it glides into its slot from where the pointer left it, and the bar comes back
    b.frame(&v, &live(11_500));
    assert!(near(b.motion.val(3, SLIDE, 11_500), -5.0));
    b.frame(&v, &live(13_000));
    assert!(near(b.motion.val(3, SLIDE, 13_000), 0.0) && near(b.motion.val(3, CARRY, 13_000), 0.0) && near(b.motion.val(3, MARK, 13_000), 0.0));
    assert!(near(b.motion.val(BAR_KEY, DIM, 13_000), 0.0));
    assert!(!b.frame(&v, &live(13_000)).busy, "nothing moves any more");
}

#[test]
fn shapes() {
    let s = shape(Style::Dock, Side::Bottom, 2);
    assert_eq!((s.thick, s.inset, s.radius, s.outer(), s.reserve()), (72.0, 10.0, 22.0, 82.0, 82.0));
    let s = shape(Style::Floating, Side::Left, 0);
    assert_eq!((s.thick, s.outer(), s.reserve(), s.vert, s.left), (46.0, 54.0, 54.0, true, true));
}

#[test]
fn start_can_stand_at_the_far_end_before_the_gear_while_the_apps_stay_centred() {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    // SAFETY: COM for WIC on the test thread.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok() };
    let mut g = Gfx::new(1.0).expect("the renderer");
    let sh = shape(Style::Classic, Side::Bottom, 1);
    let mut v = view(8);
    let among = layout(&mut g, &v, &sh, 54.0, Some(1920.0), 0.0);
    let (start, gear) = (among.rect_of(0).expect("start"), among.rect_of(GEAR).expect("gear"));
    assert!(start.x > gear.x + 100.0, "Start is among the buttons: {start:?}");
    v.start_left = true;
    let left = layout(&mut g, &v, &sh, 54.0, Some(1920.0), 0.0);
    let (start, gear) = (left.rect_of(0).expect("start"), left.rect_of(GEAR).expect("gear"));
    assert!(start.x < 20.0 && gear.x > start.x + start.w - 1.0, "Start at the corner, the gear after it: {start:?} {gear:?}");
    let (first, last) = (left.rect_of(SEARCH).expect("search"), left.rect_of(8).expect("app 8"));
    assert!(((first.x + last.x + last.w) / 2.0 - 960.0).abs() < 1.0, "the rest stays centred: {first:?} {last:?}");
    assert_eq!(left.hit(start.cx(), start.cy()), 0, "a press on the corner button is Start");
    let dock = shape(Style::Dock, Side::Bottom, 1);
    let d = layout(&mut g, &v, &dock, 64.0, None, 0.0);
    assert!(d.rect_of(0).expect("start").x > d.rect_of(SEARCH).expect("search").x, "a dock keeps Start among its buttons");
}

#[test]
fn a_bar_on_another_monitor_holds_start_search_task_view_apps_and_the_clock_only() {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    // SAFETY: COM for WIC on the test thread.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok() };
    let mut g = Gfx::new(1.0).expect("the renderer");
    let sh = shape(Style::Classic, Side::Bottom, 1);
    let mut v = view(8);
    v.battery = Some((80, false));
    v.rec = Some("0:24".into());
    v.tray = vec![HICON(std::ptr::null_mut()); 2];
    let full = layout(&mut g, &v, &sh, 54.0, Some(1920.0), 0.0);
    v.full = false;
    let light = layout(&mut g, &v, &sh, 54.0, Some(1920.0), 0.0);
    let kinds = |l: &Layout| l.items.iter().map(|i| i.kind).collect::<Vec<_>>();
    for gone in [Kind::Gear, Kind::Chevron, Kind::Tray, Kind::Lang, Kind::Qs, Kind::Restart, Kind::Power, Kind::Rec] {
        assert!(kinds(&full).contains(&gone), "the whole bar has {gone:?}");
        assert!(!kinds(&light).contains(&gone), "the lighter bar has no {gone:?}");
    }
    let want = [Kind::Search, Kind::TaskView, Kind::Start, Kind::Clock, Kind::ShowDesk];
    assert!(want.iter().all(|k| kinds(&light).contains(k)));
    assert_eq!(kinds(&light).iter().filter(|k| **k == Kind::App).count(), 8);
    // the clock is at the end of the bar like the whole bar's; the apps stay in the middle of the 1920
    let clock = light.rect_of(CLOCK).expect("the clock");
    // ...less the show-desktop button's 12 px of room, and the 2 px gap before it
    assert!((clock.x + clock.w - 1896.0).abs() < 0.5, "{clock:?}");
    let sliver = light.rect_of(SHOWDESK).expect("the show-desktop button");
    assert_eq!((sliver.x, sliver.y, sliver.w, sliver.h), (1900.0, 0.0, 20.0, 54.0), "20 wide and the bar's height, to the bar's end");
    assert_eq!(light.hit(sliver.cx(), sliver.cy()), SHOWDESK);
    assert_eq!(light.hit(clock.x + clock.w + 1.0, clock.cy()), NONE, "the margin and the gap between the clock and the button");
    let (first, last) = (light.rect_of(SEARCH).expect("search"), light.rect_of(8).expect("app 8"));
    assert!(((first.x + last.x + last.w) / 2.0 - 960.0).abs() < 1.0, "the group is centred: {first:?} {last:?}");
    assert_eq!(light.hit(clock.cx(), clock.cy()), CLOCK);
    assert_eq!(light.hit(10.0, 27.0), NONE, "where the gear was there is nothing");
    // left-aligned like Windows 10: Start comes after a plain margin, there is no gear to make room for
    v.align_left = true;
    let left = layout(&mut g, &v, &sh, 54.0, Some(1920.0), 0.0);
    assert!(left.rect_of(SEARCH).expect("search").x < 30.0, "{:?}", left.rect_of(SEARCH));
    // the dock of a lighter bar is just as short as its content
    let dock = shape(Style::Dock, Side::Bottom, 1);
    v.align_left = false;
    let d = layout(&mut g, &v, &dock, 64.0, None, 0.0);
    v.full = true;
    let d_full = layout(&mut g, &v, &dock, 64.0, None, 0.0);
    assert!(d.bar.w < d_full.bar.w - 200.0, "{} vs {}", d.bar.w, d_full.bar.w);
}

#[test]
fn a_bar_stands_where_its_monitor_is_on_the_virtual_screen() {
    let mut b = bar();
    let v = view(3);
    b.frame(&v, &live(0));
    let at_origin = b.frame(&v, &live(10_000));
    // the monitor to the left of the primary one: its corner is at negative x; windows are placed there, the picture is the same
    b.set_origin((-1440, 0));
    let moved = b.frame(&v, &live(10_000));
    assert_eq!(moved.bar, (-1440 + at_origin.bar.0, at_origin.bar.1, at_origin.bar.2, at_origin.bar.3));
    assert_eq!(moved.win, (-1440, at_origin.win.1, at_origin.win.2, at_origin.win.3));
    assert_eq!(moved.rest.0, -1440 + at_origin.rest.0);
    let r = b.screen_rect(0).expect("start");
    let r0 = (r.0 + 1440, r.1, r.2 + 1440, r.3);
    b.set_origin((0, 0));
    b.frame(&v, &live(10_000));
    assert_eq!(b.screen_rect(0), Some(r0), "buttons are found where the windows are");
    // a monitor below the primary one
    b.set_origin((100, 900));
    let below = b.frame(&v, &live(10_000));
    assert_eq!((below.bar.0, below.bar.1), (100 + at_origin.bar.0, 900 + at_origin.bar.1));
}

#[test]
fn a_vertical_bars_show_desktop_button_is_its_width_and_18_high_at_the_bottom() {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    // SAFETY: COM for WIC on the test thread.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok() };
    let mut g = Gfx::new(1.0).expect("the renderer");
    let sh = shape(Style::Classic, Side::Left, 1);
    let lay = layout(&mut g, &view(3), &sh, 54.0, Some(900.0), 0.0);
    let s = lay.rect_of(SHOWDESK).expect("the button");
    // the column's end is 900 - 10 of padding; `margin: 4px 0 -2px` lets the button reach 2 px past it
    assert_eq!((s.x, s.w, s.h, s.y + s.h), (0.0, 54.0, 18.0, 892.0), "{s:?}");
    let clock = lay.rect_of(CLOCK).expect("the clock");
    assert!(clock.y + clock.h <= s.y - 4.0, "4 px of margin and the column's gap above it: {clock:?} {s:?}");
}

#[test]
fn the_show_desktop_button_lights_on_hover_and_on_and_the_pill_grows() {
    let mut b = bar();
    let v = view(3);
    b.frame(&v, &live(0));
    let at = |b: &Bar| b.layout().rect_of(SHOWDESK).expect("the button");
    let m = &b.motion;
    let rest = (m.val(SHOWDESK, BG, 0), m.val(SHOWDESK, SHD_PILL, 0));
    assert_eq!(rest, (0.0, 16.0));
    let r = at(&b);
    assert!((r.w - 20.0).abs() < 0.1, "{r:?}");
    b.frame(&v, &Live { hot: SHOWDESK, ..live(1_000) });
    b.frame(&v, &Live { hot: SHOWDESK, ..live(2_000) });
    let m = &b.motion;
    assert_eq!((m.val(SHOWDESK, BG, 2_000), m.val(SHOWDESK, SHD_PILL, 2_000)), (1.0, 26.0), "hover");
    b.frame(&v, &Live { hot: SHOWDESK, press: SHOWDESK, ..live(3_000) });
    b.frame(&v, &Live { hot: SHOWDESK, press: SHOWDESK, ..live(4_000) });
    assert_eq!(b.motion.val(SHOWDESK, SHD_PILL, 4_000), 20.0, "pressed");
    let on = View { desk_on: true, ..v };
    b.frame(&on, &live(5_000));
    b.frame(&on, &live(6_000));
    let m = &b.motion;
    assert_eq!((m.val(SHOWDESK, BG, 6_000), m.val(SHOWDESK, SHD_ON, 6_000), m.val(SHOWDESK, SHD_PILL, 6_000)), (1.0, 1.0, 26.0), "on, pointer away");
    b.frame(&on, &Live { hot: SHOWDESK, press: SHOWDESK, ..live(7_000) });
    b.frame(&on, &Live { hot: SHOWDESK, press: SHOWDESK, ..live(8_000) });
    assert_eq!(b.motion.val(SHOWDESK, SHD_PILL, 8_000), 26.0, "no pressed look while on");
}

#[test]
fn the_recording_button_stands_before_the_clock_and_takes_room_only_while_recording() {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    // SAFETY: COM for WIC on the test thread.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok() };
    let mut g = Gfx::new(1.0).expect("the renderer");
    let sh = shape(Style::Classic, Side::Bottom, 1);
    let mut v = view(3);
    let plain = layout(&mut g, &v, &sh, 54.0, Some(1440.0), 0.0);
    assert!(plain.rect_of(REC_I).is_none());
    v.rec = Some("0:24".into());
    let on = layout(&mut g, &v, &sh, 54.0, Some(1440.0), 0.0);
    let (rec, clock) = (on.rect_of(REC_I).expect("the button"), on.rect_of(CLOCK).expect("the clock"));
    assert_eq!(rec.h, 30.0, "`recbar` is 30 high");
    assert!((clock.x - (rec.x + rec.w) - 8.0).abs() < 0.01, "6 px of margin and the row's 2 px gap before the clock: {rec:?} {clock:?}");
    assert!(rec.w > 55.0 && rec.w < 70.0, "dot, time and padding: {}", rec.w);
    assert_eq!(on.hit(rec.cx(), rec.cy()), REC_I);
}

fn segs(cpu: i32, ram: i32) -> Vec<MonSeg> {
    vec![MonSeg { key: MON_CPU, pct: cpu, bars: [0.5; 12] }, MonSeg { key: MON_RAM, pct: ram, bars: [0.5; 12] }]
}

#[test]
fn the_load_capsule_stands_before_the_trays_arrow_in_the_sizes_of_the_design() {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    // SAFETY: COM for WIC on the test thread.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok() };
    let mut g = Gfx::new(1.0).expect("the renderer");
    // (bar size, the capsule's height, a ring segment's width, a graph segment's width)
    for (size, h, ring, graph) in [(0u8, 32.0, 68.0, 82.0), (1, 36.0, 78.0, 94.0), (2, 42.0, 93.0, 113.0)] {
        let sh = shape(Style::Classic, Side::Bottom, size);
        let mut v = View { size, mon: segs(23, 48), ..view(3) };
        let lay = layout(&mut g, &v, &sh, sh.thick, Some(1440.0), 0.0);
        let (cpu, ram, arrow) = (lay.rect_of(MON_CPU).expect("cpu"), lay.rect_of(MON_RAM).expect("ram"), lay.rect_of(TAPP).expect("the arrow"));
        assert_eq!((cpu.w, cpu.h, ram.w), (ring, h - 4.0, ring), "size {size}: the segments are the capsule less its 2 px of padding");
        assert!((ram.x - (cpu.x + cpu.w) - 5.0).abs() < 0.01, "5 px between the segments");
        assert!((cpu.cy() - sh.thick / 2.0).abs() < 0.01, "in the middle of the bar");
        // after the capsule: its 2 px of padding, the group's gap, the rule with its 6 px margins, the gap again
        assert!((arrow.x - (ram.x + ram.w) - (2.0 + 2.0 + 6.0 + 1.0 + 6.0 + 2.0)).abs() < 0.01, "{ram:?} {arrow:?}");
        assert_eq!((lay.hit(cpu.cx(), cpu.cy()), lay.hit(ram.cx(), ram.cy()), lay.hit(cpu.x + cpu.w + 2.5, cpu.cy())), (MON_CPU, MON_RAM, NONE));
        v.mon_graph = true;
        let wide = layout(&mut g, &v, &sh, sh.thick, Some(1440.0), 0.0);
        assert_eq!(wide.rect_of(MON_CPU).unwrap().w, graph, "size {size}: the graph is wider than the ring");
        // the number's column is fixed: 9 %, 10 % and 100 % take the same room
        let widths: Vec<f32> = [9, 10, 100].into_iter().map(|p| layout(&mut g, &View { mon: segs(p, p), ..v.clone() }, &sh, sh.thick, Some(1440.0), 0.0).rect_of(MON_RAM).unwrap().w).collect();
        assert!(widths.iter().all(|w| *w == graph), "{widths:?}");
        let d = mon_dim(size);
        assert_eq!((d.h, d.ring, d.graph, d.text, d.num, d.label), [(32.0, 18.0, (32.0, 17.0), 28.0, 11.5, 9.0), (36.0, 22.0, (38.0, 20.0), 31.0, 12.5, 9.5), (42.0, 26.0, (46.0, 24.0), 36.0, 14.5, 10.5)][usize::from(size)]);
    }
    // one widget on: one segment; none: no capsule and no rule of its own
    let sh = shape(Style::Classic, Side::Bottom, 1);
    let one = layout(&mut g, &View { mon: segs(23, 48)[..1].to_vec(), ..view(3) }, &sh, sh.thick, Some(1440.0), 0.0);
    assert!(one.rect_of(MON_CPU).is_some() && one.rect_of(MON_RAM).is_none());
    let (none, with) = (layout(&mut g, &view(3), &sh, sh.thick, Some(1440.0), 0.0), layout(&mut g, &View { mon: segs(1, 1), ..view(3) }, &sh, sh.thick, Some(1440.0), 0.0));
    assert!(none.items.iter().all(|i| i.kind != Kind::Mon));
    assert_eq!(with.lines.len(), none.lines.len() + 1);
    assert_eq!(none.rect_of(TAPP).map(|r| r.x), with.rect_of(TAPP).map(|r| r.x), "the rest of the right group stays where it was");
}

#[test]
fn a_vertical_bar_stacks_the_segments_and_never_draws_the_graph() {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    // SAFETY: COM for WIC on the test thread.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok() };
    let mut g = Gfx::new(1.0).expect("the renderer");
    let sh = shape(Style::Classic, Side::Left, 1);
    let ring = layout(&mut g, &View { side: Side::Left, mon: segs(23, 48), ..view(3) }, &sh, sh.thick, Some(900.0), 0.0);
    let graph = layout(&mut g, &View { side: Side::Left, mon: segs(23, 48), mon_graph: true, ..view(3) }, &sh, sh.thick, Some(900.0), 0.0);
    let (cpu, ram) = (ring.rect_of(MON_CPU).unwrap(), ring.rect_of(MON_RAM).unwrap());
    assert_eq!(graph.rect_of(MON_CPU), Some(cpu), "the graph switch changes nothing on a vertical bar");
    // the capsule is the bar less 4 px each side, the segments 2 px inside it: the ring (22), 3 px, the number and the label
    assert_eq!((cpu.x, cpu.w), (6.0, sh.thick - 12.0));
    assert!((cpu.h - (7.0 + 22.0 + 3.0 + (12.5 + 9.5) * 1.1 + 1.0 + 6.0)).abs() < 0.01, "{cpu:?}");
    assert!((ram.y - (cpu.y + cpu.h) - 5.0).abs() < 0.01 && ram.x == cpu.x, "one under the other, 5 px apart");
    assert!(ram.y + ram.h < ring.rect_of(TAPP).unwrap().y, "above the tray's arrow");
}

#[test]
fn the_arc_glides_to_a_new_reading_and_only_a_segment_under_high_load_keeps_asking_for_frames() {
    if style::anim() != style::Anim::Full {
        return; // the timings below are the full motion's (the machine's own choice is read, like every frame does)
    }
    let mut b = bar();
    let calm = View { mon: segs(20, 48), ..view(3) };
    let p = b.frame(&calm, &live(0));
    assert!(!p.pulse);
    assert_eq!(b.motion.val(MON_CPU, ARC, 0), 20.0, "the first sight is where it is");
    b.frame(&View { mon: segs(60, 48), ..view(3) }, &live(10_000));
    let (mid, p) = (b.motion.val(MON_CPU, ARC, 10_350), b.frame(&View { mon: segs(60, 48), ..view(3) }, &live(10_350)));
    assert!(mid > 20.0 && mid < 60.0 && p.busy, "half way after .35 s: {mid}");
    let p = b.frame(&View { mon: segs(60, 48), ..view(3) }, &live(10_701));
    assert_eq!((b.motion.val(MON_CPU, ARC, 10_701), p.busy, p.pulse), (60.0, false, false), "there after .7 s, and the bar is at rest");
    // the bars take .5 s
    let mut tall = segs(60, 48);
    tall[0].bars = [1.0; 12];
    b.frame(&View { mon: tall.clone(), ..view(3) }, &live(20_000));
    assert!(b.motion.val(MON_CPU, BAR0 + 11, 20_250) < 1.0);
    assert_eq!(b.motion.val(MON_CPU, BAR0 + 11, 20_500), 1.0);
    // 85 % is high load: the segment breathes, so the bar wants its slow pulse (and nothing else)
    let hot = View { mon: segs(85, 48), ..view(3) };
    b.frame(&hot, &live(30_000));
    let p = b.frame(&hot, &live(40_000));
    assert!(p.pulse && !p.busy, "a pulse ten times a second, not a frame at every refresh");
    assert!(!b.frame(&View { mon: segs(84, 84), ..view(3) }, &live(50_000)).pulse);
    assert!(!b.frame(&view(3), &live(60_000)).pulse, "no widget: nothing pulses");
}

#[test]
fn a_lighter_bar_shows_the_chosen_tray_icons_and_an_arrow_before_its_clock_when_asked() {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    // SAFETY: COM for WIC on the test thread.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok() };
    let mut g = Gfx::new(1.0).expect("the renderer");
    let sh = shape(Style::Classic, Side::Bottom, 1);
    let icons = |n: usize| vec![HICON(std::ptr::null_mut()); n];
    let lighter = |tray2: bool, n: usize| View { full: false, tray2, tray: icons(n), screen: (1920.0, 1080.0), ..view(3) };
    let lay = layout(&mut g, &lighter(true, 3), &sh, sh.thick, Some(1920.0), 0.0);
    let x = |k: i32| lay.rect_of(k).unwrap_or_else(|| panic!("{k}")).x;
    let (a, arrow, clock) = (lay.rect_of(TAPP2 + 1).unwrap(), lay.rect_of(TAPP2).unwrap(), lay.rect_of(CLOCK).unwrap());
    assert_eq!((a.w, a.h, arrow.w, arrow.h), (34.0, 40.0, 32.0, 40.0), "`.ti` and the arrow");
    assert!(x(TAPP2 + 1) < x(TAPP2 + 2) && x(TAPP2 + 2) < x(TAPP2 + 3) && x(TAPP2 + 3) < arrow.x && arrow.x < clock.x, "icons, arrow, clock");
    assert!((x(TAPP2 + 2) - x(TAPP2 + 1) - 36.0).abs() < 0.01, "2 px apart");
    assert!((clock.x - (arrow.x + arrow.w) - (2.0 + 6.0 + 1.0 + 6.0 + 2.0)).abs() < 0.01, "a rule between the arrow and the clock");
    assert_eq!((lay.hit(a.cx(), a.cy()), lay.hit(arrow.cx(), arrow.cy())), (TAPP2 + 1, TAPP2));
    assert!(lay.rect_of(TAPP).is_none() && lay.rect_of(LANG).is_none(), "still the lighter bar: no main tray, no language");
    // nothing chosen: only the arrow
    let none = layout(&mut g, &lighter(true, 0), &sh, sh.thick, Some(1920.0), 0.0);
    assert!(none.rect_of(TAPP2).is_some() && none.rect_of(TAPP2 + 1).is_none());
    assert_eq!(none.rect_of(TAPP2).map(|r| r.x), Some(arrow.x), "the arrow keeps its place, the icons grow to its left");
    // the switch off: neither the icons nor the arrow, and the clock where it always was
    let off = layout(&mut g, &lighter(false, 3), &sh, sh.thick, Some(1920.0), 0.0);
    assert!(off.items.iter().all(|i| !matches!(i.kind, Kind::Tray | Kind::Chevron)));
    assert_eq!(off.rect_of(CLOCK).map(|r| r.x), Some(clock.x));
    // the whole bar is not touched by the switch: its own tray, under its own keys
    let full = layout(&mut g, &View { tray2: true, tray: icons(2), ..view(3) }, &sh, sh.thick, Some(1440.0), 0.0);
    assert!(full.rect_of(TAPP2).is_none() && full.rect_of(TAPP + 2).is_some());
    // a vertical lighter bar: the same, one under the other
    let vsh = shape(Style::Classic, Side::Left, 1);
    let v = layout(&mut g, &View { side: Side::Left, ..lighter(true, 2) }, &vsh, vsh.thick, Some(1080.0), 0.0);
    let (i1, i2, ar, cl) = (v.rect_of(TAPP2 + 1).unwrap(), v.rect_of(TAPP2 + 2).unwrap(), v.rect_of(TAPP2).unwrap(), v.rect_of(CLOCK).unwrap());
    assert!(i1.y < i2.y && i2.y < ar.y && ar.y < cl.y);
}

#[test]
fn a_blinking_icon_of_a_lighter_bar_asks_for_the_slow_pulse() {
    if style::anim() != style::Anim::Full {
        return; // nothing flickers under reduced motion
    }
    let mut b = bar();
    let v = View { full: false, tray2: true, tray: vec![HICON(std::ptr::null_mut()); 2], blink: vec![false, true], ..view(3) };
    b.frame(&v, &live(0));
    assert!(b.frame(&v, &live(10_000)).pulse);
    assert!(!b.frame(&View { blink: vec![false, false], ..v.clone() }, &live(20_000)).pulse, "it stopped blinking");
    assert!(!b.frame(&View { tray2: false, ..v }, &live(30_000)).pulse, "the switch is off: the icon is not shown");
}

#[test]
fn optional_buttons_follow_visibility_and_keep_overflow_safe() {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok() };
    let mut g = Gfx::new(1.0).expect("direct2d");
    for style in style::ALL {
        for side in [Side::Bottom, Side::Left, Side::Right] {
            for mask in 0u32..64 {
                let v = View { style, side, buttons: std::array::from_fn(|i| mask & (1 << i) != 0), ..view(3) };
                let sh = shape(v.style, v.side, v.size);
                let lay = layout(&mut g, &v, &sh, sh.thick, Some(1440.0), 0.0);
                for (i, key) in [GEAR, SEARCH, TASKVIEW, LANG, POW_R, POW_S].into_iter().enumerate() {
                    assert_eq!(lay.rect_of(key).is_some(), v.buttons[i]);
                }
                assert!(lay.rect_of(0).is_some());
                let crowded = View { start_left: true, ..View { apps: view(80).apps, ..v } };
                let _ = layout(&mut g, &crowded, &sh, sh.thick, Some(800.0), 0.0);
            }
        }
    }
}

/// "Never combine": the bar's buttons are the windows'. Each is an app button like any other, so several windows of two apps
/// stand side by side in place, and more windows than the bar has room for shrink and then leave off the last, as too many apps do:
/// on every side, in every style, on the whole bar and on another monitor's lighter one.
#[test]
fn a_button_for_every_window_is_laid_out_like_any_app_button_and_too_many_give_way() {
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    // SAFETY: COM for WIC on the test thread.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok() };
    let mut g = Gfx::new(1.0).expect("direct2d");
    // Start, a pin with three windows, a pin that is not running, a pin with two windows, then `more` apps of four windows each
    let buttons = |more: usize, split: bool| -> Vec<AppView> {
        let b = |pin, n: usize, at: usize| crate::Btn { pin, wins: (0..n).map(|k| (at + k + 1) as _).collect(), icon: std::ptr::null_mut(), app: 0 };
        let mut apps = vec![b(None, 0, 0), b(Some(0), 3, 0), b(Some(1), 0, 0), b(Some(2), 2, 10)];
        apps.extend((0..more).map(|i| b(Some(3 + i), 4, 100 + 10 * i)));
        let btns = crate::btns_of(apps, split, &mut Vec::new(), |_| std::ptr::null_mut());
        btns.iter().skip(1).map(|b| AppView { wins: b.wins.len(), ..view(1).apps.remove(0) }).collect()
    };
    assert_eq!(buttons(0, false).iter().map(|a| a.wins).collect::<Vec<_>>(), [3, 0, 2]);
    assert_eq!(buttons(0, true).iter().map(|a| a.wins).collect::<Vec<_>>(), [1, 1, 1, 0, 1, 1], "one window a button; the idle pin stays");
    for style in style::ALL {
        for side in [Side::Bottom, Side::Left, Side::Right] {
            for full in [true, false] {
                let sh = shape(style, side, 1);
                let along = if sh.vert { 900.0 } else { 1440.0 };
                let lay_of = |g: &mut Gfx, apps: Vec<AppView>| layout(g, &View { style, side, full, apps, ..view(0) }, &sh, sh.thick, (!sh.dock).then_some(along), 0.0);
                // (start, length) of the app buttons along the bar, in order
                let spans = |l: &Layout| l.items.iter().filter(|i| i.kind == Kind::App).map(|i| if sh.vert { (i.rect.y, i.rect.h) } else { (i.rect.x, i.rect.w) }).collect::<Vec<_>>();
                let at = format!("{style:?} {side:?} full: {full}");
                let few = lay_of(&mut g, buttons(0, true));
                let s = spans(&few);
                assert_eq!(s.len(), 6, "{at}");
                assert!(s.iter().all(|x| x.1 == s[0].1) && s[0].1 >= 38.0, "all of one full size: {at} {s:?}");
                assert_eq!((1..=6).map(|k| few.hit(few.rect_of(k).unwrap().cx(), few.rect_of(k).unwrap().cy())).collect::<Vec<_>>(), [1, 2, 3, 4, 5, 6], "{at}");
                // 5 + 4 * 30 windows: no bar has room for them
                let many = lay_of(&mut g, buttons(30, true));
                let s = spans(&many);
                assert!(!s.is_empty() && s.len() < 126, "the last are left off: {at} {}", s.len());
                assert!(s.iter().all(|x| x.1 >= 20.0), "none thinner than a button can be: {at} {s:?}");
                assert!(s.windows(2).all(|w| w[1].0 >= w[0].0 + w[0].1), "none over another: {at} {s:?}");
                let clock = many.rect_of(CLOCK).map(|r| if sh.vert { r.y } else { r.x }).expect("the clock");
                let end = s.last().map_or(0.0, |x| x.0 + x.1);
                assert!(end <= clock, "clear of the right group: {at} {end} {clock}");
                assert!(if sh.vert { many.bar.h } else { many.bar.w } <= along, "the bar stays on its screen: {at} {:?}", many.bar);
            }
        }
    }
}
#[test]
fn a_charging_battery_fills_bar_by_bar_and_wants_a_frame_only_at_its_steps() {
    let charging = Some((40, true));
    // none to four, one more every 400 ms, then over again
    assert_eq!((0..6).map(|i| charge_bars(charging, true, i * CHARGE_STEP_MS)).collect::<Vec<_>>(), [Some(0), Some(1), Some(2), Some(3), Some(4), Some(0)]);
    assert_eq!(charge_bars(charging, true, CHARGE_STEP_MS - 1), Some(0));
    // it stands still: full on the charger, on its own power, no battery, the motion switched off
    assert_eq!(charge_bars(Some((100, true)), true, 800), None);
    assert_eq!(charge_bars(Some((40, false)), true, 800), None);
    assert_eq!(charge_bars(None, true, 800), None);
    assert_eq!(charge_bars(charging, false, 800), None);
    // the bar asks for its slow steps while the bars show, never for a frame at every refresh, and for nothing without them
    let mut b = bar();
    let v = View { battery: charging, ..view(3) };
    b.frame(&v, &live(10_000));
    let p = b.frame(&v, &live(20_000));
    assert_eq!(p.steps, style::anim() == style::Anim::Full, "the bar's own animations decide (the machine's choice is read)");
    assert!(!p.busy && !p.pulse);
    assert!(!b.frame(&View { effects: false, ..v.clone() }, &live(30_000)).steps, "Windows' animation effects are off");
    assert!(!b.frame(&View { battery: Some((100, true)), ..v.clone() }, &live(40_000)).steps, "full: a steady state");
    assert!(!b.frame(&view(3), &live(50_000)).steps, "no battery is shown: nothing to step");
}

#[test]
fn a_chosen_app_icon_size_is_drawn_and_loaded_at_that_size() {
    // Auto is the design's own: 30 dip (the dock's 40), from a 64 px picture
    assert_eq!([painter::icon_size(0, false), painter::icon_size(0, true)], [30.0, 40.0]);
    assert_eq!([crate::icon_load_px(0, 1.0), crate::icon_load_px(0, 1.5)], [64, 96]);
    // a size of the row is that size in every style, and its picture is the shell's own for it on this screen: none is stretched
    for px in winrust_common::style::APP_ICON_SIZES.into_iter().skip(1) {
        assert_eq!([painter::icon_size(px, false), painter::icon_size(px, true)], [f32::from(px); 2], "{px}");
    }
    assert_eq!([crate::icon_load_px(16, 1.0), crate::icon_load_px(20, 1.25), crate::icon_load_px(32, 1.5)], [16, 25, 48]);
}
