//! A click on each kind of line reaches what it reached before.

use super::*;

#[test]
fn every_list_row_opens_the_same_list_and_a_choice_reaches_choose() {
    // (state, the op, the index to choose)
    let cases = [
        ("display", Op::Res, 3),
        ("display", Op::Hz, 1),
        ("display", Op::Scale, 3),
        ("display", Op::Orient, 1),
        ("power", Op::Screen, 4),
        ("power", Op::Sleep, 1),
        ("power-plans-many", Op::Plan, 2),
        ("sound", Op::OutDev, 1),
        ("sound", Op::InDev, 1),
        ("personal", Op::UiLang, 2), // (under test the language is Russian: Japanese is another one)
    ];
    for (state, op, i) in cases {
        let (mut s, d) = win(state);
        let at = id(&s, |l| matches!(&l.row, Row::Cycle(_, _, o) if *o == op), P_CTL);
        let cx = click(&mut s, at);
        let (tag, items) = menu(&cx).unwrap_or_else(|| panic!("{op:?} opens a list"));
        assert_eq!(tag, TAG_PICK);
        let (names, cur) = choices(op).expect("values");
        assert_eq!(items.iter().map(|m| m.text.clone()).collect::<Vec<_>>(), names, "{op:?}: the list is the one of choices()");
        assert_eq!(items.iter().position(|m| m.radio == Some(true)), cur, "{op:?}: the current value is ticked");
        s.command(TAG_PICK, i, &mut Cx::default());
        assert_eq!(d.log(), via_choose(state, op, i), "{op:?}: the same calls as choose()");
        assert!(!d.log().is_empty(), "{op:?} changed something");
    }
}

#[test]
fn the_segmented_rows_choose_the_same_as_before() {
    for (state, op, i) in [("display", Op::Topology, 1), ("power", Op::Plan, 2)] {
        let (mut s, d) = win(state);
        let at = id(&s, |l| matches!(&l.row, Row::Cycle(_, _, o) if *o == op), P_SEG + i as Id);
        click(&mut s, at);
        assert_eq!(d.log(), via_choose(state, op, i), "{op:?}");
        assert!(!d.log().is_empty());
    }
}

#[test]
fn a_changed_display_mode_asks_to_be_kept_and_goes_back_on_its_own_after_fifteen_seconds() {
    let (mut s, d) = win("display");
    let at = id(&s, |l| matches!(&l.row, Row::Cycle(_, _, Op::Res)), P_CTL);
    click(&mut s, at);
    s.command(TAG_PICK, 3, &mut Cx::default()); // 1920 x 1200
    assert_eq!(s.confirm.as_ref().map(|c| c.left), Some(CONFIRM_SECS), "the countdown starts at its full length");
    let before = d.log();
    assert!(before.iter().any(|l| l.ends_with("save=false")), "the mode is temporary: {before:?}");
    // a tick a second: 14 more seconds count down, nothing is decided yet
    let t0 = anim::now_ms();
    for k in 1..=14u64 {
        s.tick(t0 + 1000 * k + 5, &mut Cx::default());
        assert_eq!(s.confirm.as_ref().map(|c| c.left), Some(CONFIRM_SECS - k as u32));
    }
    assert!(!d.log().iter().any(|l| l == "display_revert"));
    // the fifteenth: it goes back by itself
    s.tick(t0 + 15_000 + 5, &mut Cx::default());
    assert!(s.confirm.is_none());
    assert_eq!(d.log().last().map(String::as_str), Some("display_revert"));
    assert_eq!(os().display_current().map(|m| (m.w, m.h)), Some((2560, 1600)), "the old mode is back");
}

#[test]
fn enter_keeps_the_display_mode_and_esc_goes_back_and_the_dialogs_buttons_do_the_same() {
    for (how, keep) in [("enter", true), ("esc", false), ("button keep", true), ("button revert", false)] {
        let (mut s, d) = win("display");
        let at = id(&s, |l| matches!(&l.row, Row::Cycle(_, _, Op::Hz)), P_CTL);
        click(&mut s, at);
        s.command(TAG_PICK, 1, &mut Cx::default()); // 120 Hz
        assert!(s.confirm.is_some(), "{how}");
        d.clear_log();
        let mut cx = Cx::default();
        match how {
            "enter" => assert!(s.key(0x0D, Mods::default(), &mut cx)),
            "esc" => assert!(s.key(0x1B, Mods::default(), &mut cx)),
            "button keep" => s.click(ID_DLG_KEEP, Button::Left, 0.0, 0.0, &mut cx),
            _ => s.click(ID_DLG_REVERT, Button::Left, 0.0, 0.0, &mut cx),
        }
        assert!(s.confirm.is_none(), "{how}");
        let log = d.log();
        if keep {
            assert_eq!(log, vec!["display_apply 2560x1600@120 save=true"], "{how}: the current mode is saved");
        } else {
            assert_eq!(log, vec!["display_revert"], "{how}");
        }
    }
}

#[test]
fn while_the_dialog_is_up_other_keys_do_nothing() {
    let (mut s, d) = win("dialog-keep-display");
    assert!(s.confirm.is_some());
    assert!(s.key(0x28, Mods::default(), &mut Cx::default()), "Down is taken");
    assert_eq!(s.page, 0);
    assert!(d.log().is_empty());
}

#[test]
fn switches_and_buttons_do_what_display_or_mute_did() {
    type Pred = fn(&Line) -> bool;
    let cases: [(&str, Pred, &str); 7] = [
        ("sound", |l| matches!(&l.row, Row::Slider(_, audio::Src::Mic)), "audio_set_mute mic=true true"),
        ("bluetooth", |l| matches!(&l.row, Row::Switch(_, _, Op::Bt)), "bt_set_bluetooth false"),
        ("bluetooth", |l| matches!(&l.row, Row::Switch(_, _, Op::Air)), "bt_set_airplane true"),
        ("network", |l| matches!(&l.row, Row::Switch(_, _, Op::Radio)), "wifi_set_radio false"),
        ("display", |l| matches!(&l.row, Row::Switch(_, _, Op::Night)), "night_set 5500"),
        ("display", |l| matches!(&l.row, Row::Cycle(_, _, Op::Primary)), "display_make_primary"),
        ("sound", |l| matches!(&l.row, Row::Slider(_, audio::Src::Out)), "audio_set_mute mic=false true"),
    ];
    for (state, pred, expect) in cases {
        let (mut s, d) = win(state);
        let part = if state == "sound" { P_MUTE } else { P_CTL };
        // the Primary line of a display that is the main one has no button: pick the second display first
        if expect == "display_make_primary" {
            os().display_select(1);
            s.reread();
            s.number_lines();
            d.clear_log();
        }
        let at = id(&s, pred, part);
        click(&mut s, at);
        assert_eq!(d.log().last().map(String::as_str), Some(expect), "{state}: {expect}");
    }
}

#[test]
fn hdr_switches_on_a_display_that_can_and_has_no_line_on_one_that_cannot() {
    let (s, _d) = win("display");
    assert!(s.flat_of(|l| matches!(&l.row, Row::Switch(_, _, Op::Hdr))).is_none(), "the built-in display has no HDR");
    let (mut s, d) = win("display");
    os().display_select(1);
    s.reread();
    s.number_lines();
    d.clear_log();
    let at = id(&s, |l| matches!(&l.row, Row::Switch(_, _, Op::Hdr)), P_CTL);
    click(&mut s, at);
    assert_eq!(d.log().last().map(String::as_str), Some("display_set_hdr false"));
}

#[test]
fn registry_toggles_write_the_same_values_and_tell_who_must_know() {
    let (mut s, d) = win("personal");
    let at = id(&s, |l| matches!(&l.row, Row::Toggle { name: "AppsUseLightTheme", .. }), P_CTL);
    click(&mut s, at);
    assert_eq!(d.log(), vec!["reg_set_dword AppsUseLightTheme 1", "announce_theme"], "dark theme off: the value 1 (light), and the system is told");
    // the accent on title bars: off by default, a click turns it on; no broadcast
    d.clear_log();
    let at = id(&s, |l| matches!(&l.row, Row::Toggle { name: "ColorPrevalence", .. }), P_CTL);
    click(&mut s, at);
    assert_eq!(d.log(), vec!["reg_set_dword ColorPrevalence 1"]);
    // Storage Sense (a value of 1 is "on"): a click writes 0
    let (mut s, d) = win("power");
    let at = id(&s, |l| matches!(&l.row, Row::Toggle { name: "01", .. }), P_CTL);
    click(&mut s, at);
    assert_eq!(d.log(), vec!["reg_set_dword 01 0"]);
    // the proxy: written, then the running programs are told
    let (mut s, d) = win("network");
    let at = id(&s, |l| matches!(&l.row, Row::Toggle { name: "ProxyEnable", .. }), P_CTL);
    click(&mut s, at);
    assert_eq!(d.log(), vec!["reg_set_dword ProxyEnable 1", "proxy_changed"]);
}

#[test]
fn a_slider_sets_the_volume_where_it_is_pressed_and_dragged() {
    let (mut s, d) = win("sound");
    let flat = s.flat_of(|l| matches!(&l.row, Row::Slider(_, audio::Src::Out))).unwrap();
    s.tracks.push((flat, 100.0, 400.0)); // what a frame names
    let at = row_id(flat, P_CTL);
    let mut cx = Cx::default();
    s.down(at, Button::Left, 250.0, 0.0, &mut cx);
    assert_eq!(d.log().last().map(String::as_str), Some("audio_set_volume Out 0.50"));
    s.drag(at, 391.0, 0.0, &mut cx);
    assert_eq!(d.log().last().map(String::as_str), Some("audio_set_volume Out 1.00"), "dragged to the end");
    s.drag(at, -50.0, 0.0, &mut cx);
    assert_eq!(d.log().last().map(String::as_str), Some("audio_set_volume Out 0.00"), "past the start");
    // an app's slider is its own source
    let flat = s.flat_of(|l| matches!(&l.row, Row::Slider(_, audio::Src::App(102)))).unwrap();
    s.tracks.push((flat, 100.0, 400.0));
    s.down(row_id(flat, P_CTL), Button::Left, 109.0, 0.0, &mut cx);
    assert_eq!(d.log().last().map(String::as_str), Some("audio_set_volume App(102) 0.00"));
}

#[test]
fn the_night_light_strength_is_four_steps_that_reach_choose() {
    let (mut s, d) = win("display");
    os().night_set(4800);
    d.clear_log();
    s.reread();
    s.number_lines();
    let flat = s.flat_of(|l| matches!(&l.row, Row::Cycle(_, _, Op::Night))).expect("the strength shows while it is on");
    s.tracks.push((flat, 100.0, 400.0));
    s.down(row_id(flat, P_CTL), Button::Left, 391.0, 0.0, &mut Cx::default());
    assert_eq!(d.log(), via_choose("display", Op::Night, 4), "the right end is Maximum, entry 4 of choices()");
}

#[test]
fn the_buttons_of_item_rows_run_the_same_commands() {
    type Pred = fn(&Line) -> bool;
    let cases: [(&str, Pred, &str); 4] = [
        ("network", |l| matches!(&l.row, Row::Item(_, _, Cmd::Vpn(_))), "vpn_dial Work VPN"),
        ("power", |l| matches!(&l.row, Row::Item(_, _, Cmd::CleanTemp)), "temp_clean"),
        ("power", |l| matches!(&l.row, Row::Item(_, _, Cmd::EmptyBin)), "bin_empty"),
        ("bt-searching", |l| matches!(&l.row, Row::Item(_, _, Cmd::BtPair(_))), "bt_pair px #1"),
    ];
    for (state, pred, expect) in cases {
        let (mut s, d) = win(state);
        let at = id(&s, pred, P_CTL);
        click(&mut s, at);
        assert_eq!(d.log().last().map(String::as_str), Some(expect), "{state}");
    }
    // a paired device has no button of its own: it unfolds (below)
    let (mut s, d) = win("bt-paired");
    let at = id(&s, |l| matches!(&l.row, Row::Item(_, _, Cmd::BtUnpair(_))), P_CTL);
    click(&mut s, at);
    assert!(d.log().is_empty());
}

#[test]
fn an_adapter_unfolds_its_details_on_a_click() {
    let (mut s, _d) = win("network");
    let eth = |l: &Line| matches!(&l.row, Row::Adapter(a, _) if !a.wifi);
    let l = s.pg.groups.iter().flat_map(|g| &g.rows).find(|l| eth(l)).unwrap();
    assert!(s.expansion(l).is_empty(), "folded at first");
    press(&mut s, eth, P_BODY_FOR_TEST);
    let l = s.pg.groups.iter().flat_map(|g| &g.rows).find(|l| eth(l)).unwrap();
    assert!(matches!(&l.row, Row::Adapter(_, true)));
    assert!(s.expansion(l).iter().any(|e| matches!(e, draw::ExpItem::Fact(..))), "its facts are there");
    press(&mut s, eth, P_BODY_FOR_TEST);
    let l = s.pg.groups.iter().flat_map(|g| &g.rows).find(|l| eth(l)).unwrap();
    assert!(matches!(&l.row, Row::Adapter(_, false)), "a second click folds it");
}

#[test]
fn a_connected_vpn_hangs_up() {
    let (mut s, d) = win("network");
    let at = id(&s, |l| matches!(&l.row, Row::Item(_, _, Cmd::Vpn(_))), P_CTL);
    click(&mut s, at);
    s.number_lines();
    let at = id(&s, |l| matches!(&l.row, Row::Item(_, _, Cmd::Vpn(v)) if v.on), P_CTL);
    click(&mut s, at);
    assert_eq!(d.log().last().map(String::as_str), Some("vpn_hang_up Work VPN"));
}

#[test]
fn the_buttons_of_the_group_titles_and_the_picture_run_their_commands() {
    // "Find devices" is a Cmd::BtScan
    let (mut s, d) = win("bt-paired");
    let gi = s.pg.groups.iter().position(|g| g.act.as_ref().is_some_and(|a| matches!(a.what, GAct::Cmd(Cmd::BtScan)))).expect("the nearby group has the button");
    click(&mut s, ID_GACT + gi as Id);
    assert_eq!(d.log(), vec!["bt_scan"]);
    // "Refresh" looks for Wi-Fi again
    let (mut s, d) = win("network");
    let gi = s.pg.groups.iter().position(|g| g.act.as_ref().is_some_and(|a| matches!(a.what, GAct::WifiRefresh))).unwrap();
    click(&mut s, ID_GACT + gi as Id);
    assert_eq!(d.log(), vec!["wifi_scan"]);
    // "Identify" asks for the numbers of the displays
    let (mut s, d) = win("display");
    click(&mut s, ID_IDENTIFY);
    assert_eq!(d.log(), vec!["identify 2"]);
    // "Choose..." of the backgrounds is the picker, and a picture of the demo is a pick of the demo
    let (mut s, d) = win("personal");
    click(&mut s, ID_WALL + 5);
    assert!(s.wallpaper_picker.is_some());
    assert!(d.log().is_empty(), "opening the picker doesn't apply a picture");
    s.finish_wallpaper_picker(winrust_ui::widgets::picker::Choice::System, &mut Cx::default());
    click(&mut s, ID_WALL + 2);
    assert_eq!(d.log(), vec!["wallpaper_pick", "wallpaper_select 2"]);
    // "Copy" puts the device details on the clipboard (the window's request; the demo has no clipboard to touch)
    let (mut s, _d) = win("about");
    let gi = s.pg.groups.iter().position(|g| g.act.as_ref().is_some_and(|a| matches!(a.what, GAct::Copy))).unwrap();
    let cx = click(&mut s, ID_GACT + gi as Id);
    assert!(cx.reqs.iter().any(|r| matches!(r, Req::Clipboard(t) if t.contains("ALEX-PC"))));
}

#[test]
fn a_destructive_row_needs_a_second_click_on_the_same_row() {
    // uninstalling a program
    let (mut s, d) = win("apps");
    let first = id(&s, |l| l.row.label() == "7-Zip", P_CTL);
    let second = id(&s, |l| l.row.label() == "Claude", P_CTL);
    click(&mut s, first);
    assert!(d.log().is_empty(), "the first click only arms it");
    click(&mut s, second);
    assert!(d.log().is_empty(), "another row's click arms that one instead");
    click(&mut s, second);
    assert_eq!(d.log(), vec!["uninstall demo-uninstall Claude"]);
    click(&mut s, first);
    assert_eq!(d.log().len(), 1, "it was disarmed by the other click");
    // removing a paired device
    let (mut s, d) = win("bt-paired");
    let row = id(&s, |l| matches!(&l.row, Row::Item(_, _, Cmd::BtUnpair(_))), P_BODY_FOR_TEST);
    click(&mut s, row); // unfolds it
    s.number_lines();
    let remove = id(&s, |l| matches!(&l.row, Row::Item(_, _, Cmd::BtUnpair(_))), P_ACT);
    click(&mut s, remove);
    assert!(d.log().is_empty(), "first click arms");
    click(&mut s, remove);
    assert_eq!(d.log(), vec!["bt_unpair xm5"]);
}

#[test]
fn the_apps_page_has_a_search_box_of_its_own() {
    let (mut s, d) = win("apps");
    let names = |s: &Settings| s.pg.groups.iter().flat_map(|g| g.rows.iter().filter(|l| l.key != "app-sort").map(|l| l.row.label().to_string())).collect::<Vec<_>>();
    assert_eq!(names(&s).len(), 12);
    let count = |s: &Settings| s.pg.groups.iter().find_map(|g| if let Extra::Search(c) = &g.extra { Some(c.clone()) } else { None }).expect("the box is on the page");
    assert_eq!(count(&s), "", "nothing typed: no count");
    // the name or the publisher, any case
    let mut cx = Cx { focus: Some(app::ID_AQ), ..Cx::default() };
    s.text("MICRO", &mut cx);
    assert_eq!(names(&s), ["Microsoft Edge", "Microsoft Outlook", "Visual Studio Code"], "Visual Studio Code is by Microsoft Corporation");
    assert!(count(&s).starts_with('3') && count(&s).ends_with("12"), "3 of 12: {}", count(&s));
    s.number_lines();
    assert!(invalidated(&cx));
    // the title still says how many there are in all, and the sidebar's search does not see the filter
    assert!(s.pg.groups[0].title.contains("12"));
    assert_eq!(pages()[APPS_PAGE].groups.iter().flat_map(|g| &g.rows).filter(|l| l.key != "app-sort").count(), 12);
    // a click on Uninstall arms the row; typing disarms it, and the second click does not uninstall what was armed before
    let edge = id(&s, |l| l.row.label() == "Microsoft Edge", P_CTL);
    click(&mut s, edge);
    assert!(s.armed.is_some());
    s.text("o", &mut cx);
    assert!(s.armed.is_none() && d.log().is_empty());
    // nothing matches: the line says so
    s.aq.set_text("");
    s.text("photoshop", &mut cx);
    assert!(names(&s).is_empty());
    assert!(s.pg.groups.iter().any(|g| g.empty.contains("photoshop")), "the empty line names the query");
    // Esc empties the box first; with it empty Esc is the window's
    assert!(s.key(0x1B, Mods::default(), &mut cx));
    assert!(s.aq.text.is_empty() && names(&s).len() == 12 && count(&s).is_empty());
    assert!(!s.key(0x1B, Mods::default(), &mut cx), "an empty box lets Esc through");
    // the clear button
    s.text("git", &mut cx);
    assert_eq!(names(&s), ["Git"]);
    click(&mut s, app::ID_AQ + 1);
    assert!(s.aq.text.is_empty() && names(&s).len() == 12);
}

#[test]
fn the_apps_page_can_open_with_a_name_in_its_search_box_as_the_bars_uninstall_asks() {
    let (mut s, _d) = win("apps");
    let names = |s: &Settings| s.pg.groups.iter().flat_map(|g| g.rows.iter().filter(|l| l.key != "app-sort").map(|l| l.row.label().to_string())).collect::<Vec<_>>();
    s.search_apps("git");
    assert_eq!(s.aq.text, "git");
    assert_eq!(names(&s), ["Git"], "the page shows the app that was asked for, and the box says so");
    // a blank name leaves the page as it is, and another page has no such box
    let (mut s, _d) = win("apps");
    s.search_apps("  ");
    assert!(s.aq.text.is_empty() && names(&s).len() == 12);
    let (mut s, _d) = win("sound");
    s.search_apps("git");
    assert!(s.aq.text.is_empty());
    set_app_query(""); // the query is a thread's own: leave it as found
}

#[test]
fn wifi_a_saved_network_connects_and_forgets_and_a_connected_one_disconnects() {
    let (mut s, d) = win("network");
    let home24 = |l: &Line| matches!(&l.row, Row::Wifi(n, _) if n.ssid == "Home-2.4G");
    press(&mut s, home24, P_BODY_FOR_TEST); // unfold
    s.number_lines();
    press(&mut s, home24, P_ACT); // Connect
    assert_eq!(d.log(), vec!["wifi_connect Home-2.4G"]);
    press(&mut s, home24, P_ACT + 1); // Forget
    assert_eq!(d.log().last().map(String::as_str), Some("wifi_forget Home-2.4G"));
    let home5 = |l: &Line| matches!(&l.row, Row::Wifi(n, _) if n.ssid == "Home-5G");
    press(&mut s, home5, P_BODY_FOR_TEST);
    s.number_lines();
    press(&mut s, home5, P_ACT);
    assert_eq!(d.log().last().map(String::as_str), Some("wifi_disconnect"));
}

#[test]
fn a_right_click_on_a_saved_network_unfolds_it_and_on_an_unsaved_one_does_not() {
    let (mut s, _d) = win("network");
    let right = |s: &mut Settings, ssid: &str| {
        let ssid = ssid.to_string();
        let at = id(s, |l| matches!(&l.row, Row::Wifi(n, _) if n.ssid == ssid), P_BODY_FOR_TEST);
        s.click(at, Button::Right, 0.0, 0.0, &mut Cx::default());
    };
    right(&mut s, "Home-2.4G");
    assert_eq!(s.open.as_deref(), Some("wifi:Home-2.4G"));
    right(&mut s, "Home-2.4G");
    assert_eq!(s.open.as_deref(), Some("wifi:Home-2.4G"), "a second right click keeps it open");
    s.open = None;
    right(&mut s, "Kepez_Free");
    assert!(s.open.is_none(), "nothing to forget or disconnect: a right click does nothing");
}

#[test]
fn wifi_a_password_goes_into_the_profile_and_nowhere_else() {
    let (mut s, d) = win("network");
    let net = |l: &Line| matches!(&l.row, Row::Wifi(n, _) if n.ssid == "TurkTelekom_ZT4F2");
    press(&mut s, net, P_BODY_FOR_TEST);
    s.number_lines();
    let field = id(&s, net, P_FIELD);
    // a short password is refused by the profile code (8 to 63), and the field keeps it for another try
    let mut cx = Cx { focus: Some(field), ..Cx::default() };
    s.text("short", &mut cx);
    press(&mut s, net, P_ACT);
    assert!(!s.field_err.is_empty(), "the reason is shown under the field");
    assert_eq!(s.fields.pass.text, "short");
    s.text("-and-long-enough", &mut cx);
    let secret = s.fields.pass.text.clone();
    press(&mut s, net, P_ACT);
    let log = d.log();
    assert!(log.last().is_some_and(|l| l.starts_with("wifi_add_and_connect TurkTelekom_ZT4F2") && l.contains("key_len=21")), "{log:?}");
    assert!(log.iter().all(|l| !l.contains(&secret)), "the password is not in what was asked of the system, only its length");
    assert!(s.fields.pass.text.is_empty(), "it is wiped from the field once it has gone into the profile");
    assert!(s.field_err.is_empty());
    assert!(s.connecting.is_some(), "the connection is waited for");
}

#[test]
fn wifi_an_open_network_connects_with_no_password_and_an_enterprise_one_asks_for_a_name() {
    let (mut s, d) = win("network");
    let open = |l: &Line| matches!(&l.row, Row::Wifi(n, _) if n.ssid == "Kepez_Free");
    press(&mut s, open, P_BODY_FOR_TEST);
    s.number_lines();
    assert!(s.fields_of(s.flat_of(open).unwrap()).is_empty(), "no field for an open network");
    press(&mut s, open, P_ACT);
    assert!(d.log().last().unwrap().starts_with("wifi_add_and_connect Kepez_Free Open key_len=0"));
    // 802.1X: a user name first
    let (mut s, d) = win("network");
    let corp = |l: &Line| matches!(&l.row, Row::Wifi(n, _) if n.ssid == "Office-Corp");
    press(&mut s, corp, P_BODY_FOR_TEST);
    s.number_lines();
    press(&mut s, corp, P_ACT);
    assert!(d.log().is_empty() && !s.field_err.is_empty(), "no name: nothing is asked of the system");
    let flat = s.flat_of(corp).unwrap();
    let mut cx = Cx { focus: Some(row_id(flat, P_FIELD)), ..Cx::default() };
    s.text("corp\\anna", &mut cx);
    cx.focus = Some(row_id(flat, P_FIELD + 1));
    s.text("p4ss", &mut cx);
    press(&mut s, corp, P_ACT);
    assert_eq!(d.log(), vec!["wifi_add_eap_and_connect Office-Corp WPA2 user=corp\\anna pass_len=4 hidden=false"]);
    assert!(s.fields.pass.text.is_empty());
}

#[test]
fn wifi_a_hidden_network_takes_its_name_and_an_empty_password_means_open() {
    let (mut s, d) = win("network");
    let other = |l: &Line| l.key == "wifi:other";
    press(&mut s, other, P_BODY_FOR_TEST);
    s.number_lines();
    let flat = s.flat_of(other).unwrap();
    press(&mut s, other, P_ACT);
    assert!(d.log().is_empty() && !s.field_err.is_empty(), "a name is needed");
    let mut cx = Cx { focus: Some(row_id(flat, P_FIELD)), ..Cx::default() };
    s.text("Secret SSID", &mut cx);
    press(&mut s, other, P_ACT);
    assert_eq!(d.log(), vec!["wifi_add_and_connect Secret SSID Open key_len=0 hidden=true"]);
}

#[test]
fn the_proxy_fields_save_a_valid_address_on_enter_and_refuse_a_bad_one() {
    let (mut s, d) = win("proxy-on");
    let proxy = |l: &Line| matches!(&l.row, Row::Cycle(_, _, Op::Proxy));
    let flat = s.flat_of(proxy).expect("the address line shows while the proxy is on");
    let mut cx = Cx { focus: Some(row_id(flat, P_FIELD)), ..Cx::default() };
    s.fields.proxy.set_text("");
    s.text("bad address", &mut cx);
    assert!(s.key(0x0D, Mods::default(), &mut cx));
    assert!(d.log().is_empty() && !s.field_err.is_empty(), "a space is not a proxy address");
    s.fields.proxy.set_text("proxy.example.com:3128");
    s.key(0x0D, Mods::default(), &mut cx);
    assert_eq!(d.log(), vec!["proxy_set pac=false proxy.example.com:3128"]);
    // the script address is the line below, with a field of its own
    let pac = s.flat_of(|l| matches!(&l.row, Row::Cycle(_, _, Op::Pac))).expect("the script line");
    cx.focus = Some(row_id(pac, P_FIELD));
    s.fields.pac.set_text("ftp://nope");
    s.key(0x0D, Mods::default(), &mut cx);
    assert_eq!(d.log().len(), 1, "a script address must be http, https or file");
    s.fields.pac.set_text("https://example.com/proxy.pac");
    s.key(0x0D, Mods::default(), &mut cx);
    assert_eq!(d.log().last().map(String::as_str), Some("proxy_set pac=true https://example.com/proxy.pac"));
}

#[test]
fn dragging_a_display_moves_it_and_a_click_picks_it() {
    let (mut s, d) = win("display");
    let b4 = Box4 { left: 100, top: 100, right: 600, bottom: 260 };
    s.arr_box = Some(b4);
    let map = arr_map(&s.mons, b4);
    let m2 = s.mons[1];
    let (x, y) = map.dev(m2.x + m2.w / 2, m2.y + m2.h / 2);
    let mut cx = Cx::default();
    // a click: down and up without moving
    s.down(ID_ARR + 1, Button::Left, x as f32, y as f32, &mut cx);
    s.release(ID_ARR + 1, &mut cx);
    assert_eq!(d.log(), vec!["display_select 1"]);
    d.clear_log();
    // a drag below the first display
    s.down(ID_ARR + 1, Button::Left, x as f32, y as f32, &mut cx);
    let (tx, ty) = map.dev(m2.x + m2.w / 2 - 3000, m2.y + m2.h / 2 + 1800);
    s.drag(ID_ARR + 1, tx as f32, ty as f32, &mut cx);
    assert!(s.arr.as_ref().is_some_and(|a| a.moved));
    s.release(ID_ARR + 1, &mut cx);
    let log = d.log();
    assert_eq!(log.len(), 1, "{log:?}");
    assert!(log[0].starts_with("display_move_monitor 1 "), "{log:?}");
}

#[test]
fn a_click_on_every_control_of_every_page_asks_only_the_demo() {
    for p in 0..PAGES {
        let (mut s, _d) = win("display");
        click(&mut s, ID_NAV + p as Id);
        s.number_lines();
        for f in 0..s.flat.len() {
            for part in [0, P_CTL, P_CTL + 1, P_MUTE, P_SEG, P_ACT] {
                s.click(row_id(f, part), Button::Left, 0.0, 0.0, &mut Cx::default());
                s.number_lines();
            }
        }
    }
}

#[test]
fn the_language_row_says_whether_the_other_programs_will_see_it() {
    let (mut s, d) = win("personal");
    let at = id(&s, |l| matches!(&l.row, Row::Cycle(_, _, Op::UiLang)), P_CTL);
    click(&mut s, at);
    let mut cx = Cx::default();
    s.command(TAG_PICK, 2, &mut cx);
    assert_eq!(d.log(), vec!["set_lang Ja"]);
    assert_eq!(toasts(&cx), vec![lang_note(true)]);
}

#[test]
fn native_wallpaper_picker_owns_input_and_cancel_leaves_settings_unchanged() {
    let (mut s, d) = win("personal");
    click(&mut s, ID_WALL + 5);
    assert!(s.wallpaper_picker.is_some());
    click(&mut s, ID_WALL + 2);
    click(&mut s, ID_NAV);
    assert_eq!(s.page, crate::PERSONAL_PAGE);
    assert!(d.log().is_empty(), "no click reaches Settings under the picker");
    assert!(s.key(0x1b, Mods { ctrl: false, shift: false }, &mut Cx::default()));
    assert!(s.wallpaper_picker.is_none());
    assert!(d.log().is_empty());
    click(&mut s, ID_WALL + 5);
    assert!(!s.close(&mut Cx::default()), "window close cancels the picker first");
    assert!(s.wallpaper_picker.is_none());
    assert!(d.log().is_empty());
}

#[test]
fn native_wallpaper_picker_applies_only_one_supported_image() {
    use std::path::PathBuf;
    use winrust_ui::widgets::picker::Choice;
    let (mut s, d) = win("personal");
    let img = PathBuf::from(r"C:\Pictures\Forest.jpg");
    let bad = PathBuf::from(r"C:\Pictures\notes.txt");
    click(&mut s, ID_WALL + 5);
    s.finish_wallpaper_picker(Choice::Open(vec![bad]), &mut Cx::default());
    assert!(d.log().is_empty());
    click(&mut s, ID_WALL + 5);
    s.finish_wallpaper_picker(Choice::Open(vec![img.clone(), img.clone()]), &mut Cx::default());
    assert!(d.log().is_empty());
    click(&mut s, ID_WALL + 5);
    s.finish_wallpaper_picker(Choice::Open(vec![img.clone()]), &mut Cx::default());
    assert_eq!(d.log(), vec![format!("wallpaper_apply {}", img.display())]);
    assert!(s.wallpaper_picker.is_none());
    // A stale duplicate completion from the closed picker is ignored.
    s.finish_wallpaper_picker(Choice::Open(vec![img]), &mut Cx::default());
    assert_eq!(d.log().len(), 1);
}
