use super::*;

#[test]
fn wm_char_joins_surrogate_pairs() {
    assert_eq!(wm_char(0x41), Some('A'));
    assert_eq!(wm_char(0xD83D), None); // the high half of U+1F600 waits for the low one
    assert_eq!(wm_char(0xDE00), Some('\u{1F600}'));
    assert_eq!(wm_char(0xDE00), None); // a stray low half is dropped
    assert_eq!(wm_char(0xD83D), None);
    assert_eq!(wm_char(0x42), Some('B')); // a high half the low one never followed is dropped
}
use crate::ui::tray_popup::{Cell, TrayPanel};
use windows::Win32::UI::WindowsAndMessaging::HICON;

fn cells() -> Vec<Cell> {
    (0..6).map(|i| Cell { icon: HICON(std::ptr::null_mut()), tip: format!("icon {i}"), token: i }).collect()
}

#[test]
fn a_popup_stands_above_its_button_and_answers_clicks() {
    // SAFETY: COM for WIC on this test thread.
    unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED).ok().ok() };
    let mut g = Gfx::new(1.0).unwrap();
    let anchor = Anchor { side: Side::Bottom, button: (1000, 846, 1032, 886), bar: (0, 846, 1440, 900), screen: (1440, 900), origin: (0, 0) };
    let mut grab = |_x, _y, w: i32, h: i32| Some(vec![0xff10_1010u32; (w * h) as usize]);
    let mut p = Popup::new(&mut g, Box::new(TrayPanel::new(cells, |_, _, _| {})), anchor, 0, &mut grab);
    let (x, y, w, h) = p.rect();
    assert_eq!((w, h), (188, 100)); // 4 columns of 40, two rows, padding 8, gap 4
    assert_eq!(y + h, 846 - 12); // 12 above the bar
    assert_eq!(x + w / 2, 1016); // centred on the button
    let shown = p.frame(&mut g, 0);
    assert!(shown.busy && !shown.done);
    assert!(p.pointer(8 + 20 + 4 + 40 + 4 + 10, 8 + 20 + 7 /* in the window: room m around the box */ + 2));
    p.close(500);
    assert!(p.is_closing());
    assert!(p.frame(&mut g, 600).done, "the tray has no exit animation");
}

#[test]
fn panel_shape_is_the_box_once_the_panel_stands_still() {
    // SAFETY: COM for WIC on this test thread.
    unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED).ok().ok() };
    let mut g = Gfx::new(1.0).unwrap();
    let anchor = Anchor { side: Side::Bottom, button: (1000, 846, 1032, 886), bar: (0, 846, 1440, 900), screen: (1440, 900), origin: (0, 0) };
    let mut grab = |_x, _y, w: i32, h: i32| Some(vec![0xff10_1010u32; (w * h) as usize]);
    let mut p = Popup::new(&mut g, Box::new(TrayPanel::new(cells, |_, _, _| {})), anchor, 0, &mut grab);
    let (_, _, w, h) = p.rect();
    // coming in (the tray scales and fades): the whole window, the motion needs the room around the box
    assert_eq!(p.frame(&mut g, 20).shape, None);
    // standing: the box inside its room, with the panel's corner radius
    let shown = p.frame(&mut g, 5000);
    let m = (shown.win.2 - w) / 2;
    assert!(m > 0 && shown.win.3 == h + 2 * m);
    let r = shown.shape.expect("the tray stands still");
    assert_eq!((r.x, r.y, r.w, r.h), (m, m, w, h));
    assert!(r.r > 0);
    // going out: the whole window again
    p.close(5000);
    assert_eq!(p.frame(&mut g, 5001).shape, None);
}

#[test]
fn panel_shape_of_a_dialog_is_the_whole_screen() {
    // SAFETY: COM for WIC on this test thread.
    unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED).ok().ok() };
    let mut g = Gfx::new(1.0).unwrap();
    let anchor = Anchor { side: Side::Bottom, button: (552, 852, 594, 894), bar: (0, 846, 1440, 900), screen: (1440, 900), origin: (0, 0) };
    let mut grab = |_x, _y, w: i32, h: i32| Some(vec![0xff10_1010u32; (w * h) as usize]);
    let mut p = Popup::new(&mut g, Box::new(crate::ui::power_popup::PowerPanel::new(crate::ui::power_popup::Kind::Restart, |_| {})), anchor, 0, &mut grab);
    let shown = p.frame(&mut g, 5000);
    let r = shown.shape.expect("a dialog stands still after its entry");
    assert_eq!((r.w, r.h), (1440, 900), "the dialog's box is the screen");
}

#[test]
fn a_panel_of_a_bar_on_the_monitor_to_the_left_stands_on_that_monitor_and_grabs_its_pixels() {
    use crate::ui::{search_panel::SearchPanel, start_panel::StartPanel};
    // SAFETY: COM for WIC on this test thread.
    unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED).ok().ok() };
    let mut g = Gfx::new(1.0).unwrap();
    // the user's second monitor: 1920x1080 at negative x, its bar 54 high at its foot
    let (ox, oy) = (-1920, 0);
    let anchor = Anchor { side: Side::Bottom, button: (ox + 552, 1032, ox + 594, 1074), bar: (ox, 1026, ox + 1920, 1080), screen: (1920, 1080), origin: (ox, oy) };
    let grabbed = std::cell::RefCell::new(Vec::new());
    let mut grab = |x, y, w: i32, h: i32| {
        grabbed.borrow_mut().push((x, y, w, h));
        Some(vec![0xff10_1010u32; (w * h) as usize])
    };
    let start = Popup::new(&mut g, Box::new(StartPanel::with_data(crate::start_demo::data("default", 1), Side::Bottom, 54.0)), anchor, 0, &mut grab);
    // the launcher covers that monitor, whatever the button's place
    assert_eq!(start.rect(), (ox, oy, 1920, 1080));
    assert_eq!(start.monitor(), (ox, oy, 1920, 1080));
    assert!(grabbed.borrow().iter().all(|&(x, y, w, h)| x >= ox && y >= oy && x + w <= ox + 1920 && y + h <= oy + 1080), "what the glass blurs is on that monitor: {:?}", grabbed.borrow());
    assert!(!grabbed.borrow().is_empty());

    let mut search = Popup::new(&mut g, Box::new(SearchPanel::with_query(900.0, "", Vec::new(), Vec::new())), anchor, 0, &mut grab);
    let (x, y, w, _) = search.rect();
    assert_eq!((x, y, w), (ox + (1920 - 640) / 2, 150, 640), "centred on the monitor, 150 from its top");
    let shown = search.frame(&mut g, 5000);
    assert_eq!(shown.scrim.map(|s| (s.0, s.1)), Some(((ox, oy, 1920, 1080), 255)), "the scrim dims that monitor, not the primary one");
    // a side bar on the left of that monitor, the quick settings' corner and a button: all within the monitor
    let side = Anchor { side: Side::Left, button: (ox, 400, ox + 54, 440), bar: (ox, 0, ox + 54, 1080), screen: (1920, 1080), origin: (ox, oy) };
    let (x, y) = place_box(&side, (400, 300), Place { along: Along::Center, gap: 12.0 }, 1.0);
    assert_eq!((x, y), (ox + 54 + 12, 400 + 20 - 150), "beside the bar, centred on its button");
    let (x, _) = place_box(&anchor, (400, 300), Place { along: Along::ScreenEnd, gap: 12.0 }, 1.0);
    assert_eq!(x, ox + 1920 - 12 - 400, "the far end of the monitor");
    let (x, y) = place_box(&anchor, (1920, 1080), Place { along: Along::Fill, gap: 0.0 }, 1.0);
    assert_eq!((x, y), (ox, oy), "a full-screen dialog covers the monitor");
}

#[test]
fn start_stands_in_the_middle_of_the_screen_and_search_hangs_from_its_top_over_a_scrim() {
    use crate::ui::{search_panel::SearchPanel, start_panel::StartPanel};
    // SAFETY: COM for WIC on this test thread.
    unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED).ok().ok() };
    let mut g = Gfx::new(1.0).unwrap();
    let anchor = Anchor { side: Side::Bottom, button: (552, 852, 594, 894), bar: (0, 846, 1440, 900), screen: (1440, 900), origin: (0, 0) };
    let mut grab = |_x, _y, w: i32, h: i32| Some(vec![0xff10_1010u32; (w * h) as usize]);

    let mut start = Popup::new(&mut g, Box::new(StartPanel::with_data(crate::start_demo::data("default", 1), Side::Bottom, 54.0)), anchor, 0, &mut grab);
    assert_eq!(start.rect(), (0, 0, 1440, 900)); // the whole screen, whatever the button's place
    let shown = start.frame(&mut g, 5000);
    assert!(shown.scrim.is_none() && !shown.busy, "Start dims nothing and has settled");

    let mut search = Popup::new(&mut g, Box::new(SearchPanel::with_query(900.0, "", Vec::new(), Vec::new())), anchor, 0, &mut grab);
    let (x, y, w, _) = search.rect();
    assert_eq!((x, y, w), (400, 150, 640));
    let shown = search.frame(&mut g, 5000);
    assert_eq!(shown.scrim.map(|s| (s.0, s.1)), Some(((0, 0, 1440, 900), 255)), "the whole screen is dimmed once it has come in");
    search.close(5000);
    let mid = search.frame(&mut g, 5090);
    assert!(mid.scrim.is_some_and(|s| s.1 > 0 && s.1 < 255) && !mid.done, "the scrim fades with the box");
    let pixels = search.surfaces().0.pixels().to_vec();
    let later = search.frame(&mut g, 5130);
    assert!(later.alpha < mid.alpha, "the exit fades the window as a whole");
    assert_eq!(pixels, search.surfaces().0.pixels(), "an opacity-only exit reuses its pixels");
    assert!(search.frame(&mut g, 5200).done);
}

#[test]
fn shadow_geometry_uses_visible_body_pose_instead_of_resting_box() {
    let pose = Pose { opacity: 0.4, dx: 5.0, dy: 18.0, k: 0.96, clip: None };
    let shade = shadow_geometry(&[], (400.0, 300.0), 22.0, &pose, (120.0, 135.0), (400.0, 300.0));
    assert_eq!(shade.parts, vec![(Rect::new(120.0, 135.0, 400.0, 300.0), 22.0)]);
    assert_eq!(shade.origin, (520.0, 435.0));
    assert_eq!((shade.k, shade.dx, shade.dy), (pose.k, pose.dx, pose.dy));
    // A clip reveal's outline belongs to the revealed portion, not the
    // full-sized box which will exist at the end of the transition.
    let clipped = Pose { clip: Some(Inset::new(200.0, 100.0, 0.0, 100.0, 18.0)), ..pose };
    let partial = shadow_geometry(&[], (400.0, 300.0), 22.0, &clipped, (120.0, 135.0), (400.0, 300.0));
    assert_eq!(partial.parts, vec![(Rect::new(220.0, 335.0, 200.0, 100.0), 18.0)]);
    let empty = Pose { clip: Some(Inset::new(300.0, 0.0, 0.0, 0.0, 22.0)), ..pose };
    assert!(shadow_geometry(&[], (400.0, 300.0), 22.0, &empty, (120.0, 135.0), (0.0, 0.0)).parts.is_empty());
    // Calendar/notification cards retain the gap, and each gets the same
    // transform as the corresponding real content.
    let cards = [Rect::new(0.0, 0.0, 400.0, 100.0), Rect::new(0.0, 112.0, 400.0, 188.0)];
    let multi = shadow_geometry(&cards, (400.0, 300.0), 22.0, &pose, (120.0, 135.0), (400.0, 300.0));
    assert_eq!(multi.parts, vec![(Rect::new(120.0, 135.0, 400.0, 100.0), 22.0), (Rect::new(120.0, 247.0, 400.0, 188.0), 22.0)]);
    assert_eq!((multi.k, multi.dx, multi.dy), (pose.k, pose.dx, pose.dy));
    // Only opacity changes: the cached shadow texture is still valid.
    let faded = Pose { opacity: 0.8, ..pose };
    assert_eq!(shade, shadow_geometry(&[], (400.0, 300.0), 22.0, &faded, (120.0, 135.0), (400.0, 300.0)));
}

#[test]
fn popup_frame_couples_shadow_opacity_and_reuses_resting_texture() {
    unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED).ok().ok() };
    let mut g = Gfx::new(1.5).unwrap();
    let a = Anchor { side: Side::Bottom, button: (1000, 846, 1032, 886), bar: (0, 846, 1440, 900), screen: (1440, 900), origin: (0, 0) };
    let mut grab = |_x, _y, w: i32, h: i32| Some(vec![0xff10_1010u32; (w * h) as usize]);
    let mut p = Popup::new(&mut g, Box::new(TrayPanel::new(cells, |_, _, _| {})), a, 0, &mut grab);
    let first = p.frame(&mut g, 0);
    assert!(first.ready, "backing surfaces are valid before reveal");
    assert_eq!(first.shadow_alpha, first.alpha);
    let middle = p.frame(&mut g, 70);
    assert!(middle.ready);
    assert_eq!(middle.shadow_alpha, middle.alpha);
    assert_ne!(middle.shadow_gen, first.shadow_gen, "the shadow follows the moving panel");
    let rest = p.frame(&mut g, 5000);
    assert!(rest.ready && rest.alpha == 255 && rest.shadow_alpha == 255);
    assert_eq!(rest.shadow_gen, p.frame(&mut g, 5100).shadow_gen, "resting shadow is not repainted each pulse");
    assert!(rest.shadow.0 <= rest.win.0 && rest.shadow.1 <= rest.win.1, "motion room is included in shadow padding");
    assert!(rest.shadow.0 + rest.shadow.2 >= rest.win.0 + rest.win.2);
    assert!(rest.shadow.1 + rest.shadow.3 >= rest.win.1 + rest.win.3);
}
