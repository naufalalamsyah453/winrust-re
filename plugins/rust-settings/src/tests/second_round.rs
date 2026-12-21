//! The pages of the second design round: Notifications, Privacy & security, Keyboard & mouse, Date & time;
//! then the Apps, Personalization, About and Default apps pages.

use super::*;

#[test]
fn the_new_pages_are_in_the_sidebars_order_and_the_search_finds_their_lines() {
    assert_eq!(look::NAV.len(), PAGES);
    let pgs = pages();
    assert!(pgs.iter().all(|p| !p.groups.is_empty()));
    // (under test the language is Russian: ask for a line by the label the page itself has)
    let label = |p: usize, pred: fn(&Row) -> bool| pgs[p].groups.iter().flat_map(|g| &g.rows).find(|l| pred(&l.row)).unwrap().row.label().to_lowercase();
    let f = search::search(&pgs, &label(PRIVACY_PAGE, |r| matches!(r, Row::Info(_, v) if v == "On" || v == "Включён")));
    assert!(f.iter().any(|f| f.page == PRIVACY_PAGE), "{f:?}");
    let f = search::search(&pgs, &label(KEYBOARD_PAGE, |r| matches!(r, Row::Gauge(_, Gauge::Pointer))));
    assert!(f.iter().any(|f| f.page == KEYBOARD_PAGE), "{f:?}");
}

#[test]
fn a_notifying_app_unfolds_and_its_way_reaches_the_system() {
    let (mut s, d) = win("notify");
    let tg = |l: &Line| l.key == "na:telegram";
    press(&mut s, tg, P_BODY);
    assert_eq!(s.open.as_deref(), Some("na:telegram"), "a click unfolds it");
    let flat = s.flat_of(tg).unwrap();
    let acts = s.expansion(s.line(flat).unwrap());
    assert!(matches!(acts.as_slice(), [draw::ExpItem::Acts(a)] if a.len() == 3 && a[0].kind == draw::BKind::Chosen), "{acts:?}");
    click(&mut s, row_id(flat, P_ACT + 1)); // only in the centre
    assert_eq!(d.log(), vec!["notify_set telegram 1"]);
    assert_eq!(s.line(flat).unwrap().cur, Some(1), "the page was read again");
    click(&mut s, row_id(flat, P_ACT + 2)); // off
    assert_eq!(d.log().last().map(String::as_str), Some("notify_set telegram 2"));
}

#[test]
fn the_master_switch_dims_what_depends_on_it_and_do_not_disturb_is_the_bars_file() {
    let (mut s, d) = win("notify");
    press(&mut s, |l| matches!(&l.row, Row::Flag(_, Flag::Dnd)), P_CTL);
    assert_eq!(d.log(), vec!["flag_set Dnd true"]);
    d.clear_log();
    press(&mut s, |l| matches!(&l.row, Row::Toggle { name: "ToastEnabled", .. }), P_CTL);
    assert_eq!(d.log(), vec!["reg_set_dword ToastEnabled 0"]);
    d.clear_log();
    // everything that depends on it is dimmed and does nothing
    assert!(s.line(s.flat_of(|l| matches!(&l.row, Row::Flag(_, Flag::Dnd))).unwrap()).unwrap().dis);
    press(&mut s, |l| matches!(&l.row, Row::Flag(_, Flag::Dnd)), P_CTL);
    press(&mut s, |l| matches!(&l.row, Row::Toggle { name: "NOC_GLOBAL_SETTING_ALLOW_NOTIFICATION_SOUND", .. }), P_CTL);
    assert!(d.log().is_empty(), "{:?}", d.log());
    // a drawn frame of the dimmed page
    Rig::new("notify-off").frame();
}

#[test]
fn the_lists_of_the_new_pages_reach_opt_set_and_a_refusal_says_so() {
    // a segmented row: a segment picks its entry
    let (mut s, d) = win("notify");
    press(&mut s, |l| matches!(&l.row, Row::Cycle(_, _, Op::Opt(Opt::Toast))), P_SEG + 3);
    assert_eq!(d.log(), vec!["opt_set Toast 3"]);
    // a drop-down: the same list the model has, a pick reaches it
    let (mut s, d) = win("time");
    let at = id(&s, |l| matches!(&l.row, Row::Cycle(_, _, Op::Opt(Opt::Zone))), P_CTL);
    let cx = click(&mut s, at);
    let (tag, items) = menu(&cx).expect("a list");
    assert_eq!(tag, TAG_PICK);
    assert_eq!(items.iter().map(|m| m.text.clone()).collect::<Vec<_>>(), choices(Op::Opt(Opt::Zone)).unwrap().0);
    let mut cx = Cx::default();
    s.command(TAG_PICK, 2, &mut cx);
    assert_eq!(d.log(), vec!["opt_set Zone 2"]);
    assert!(toasts(&cx).is_empty());
    // Windows refuses (no administrator rights): a toast says so, and the list is read again
    d.deny_admin();
    s.click(at, Button::Left, 0.0, 0.0, &mut Cx::default());
    let mut cx = Cx::default();
    s.command(TAG_PICK, 3, &mut cx);
    assert_eq!(toasts(&cx).len(), 1, "{:?}", toasts(&cx));
    assert_eq!(choices(Op::Opt(Opt::Zone)).unwrap().1, Some(2), "the zone did not move");
    // the clock preview follows the 12-hour choice
    press(&mut s, |l| matches!(&l.row, Row::Cycle(_, _, Op::Opt(Opt::Clock))), P_SEG + 1);
    assert!(s.pg.groups[0].rows[0].row.label().contains("AM"), "{}", s.pg.groups[0].rows[0].row.label());
}

#[test]
fn the_gauges_snap_to_their_steps_and_say_it_in_words() {
    let (mut s, d) = win("keyboard");
    let flat = s.flat_of(|l| matches!(&l.row, Row::Gauge(_, Gauge::KeyDelay))).unwrap();
    s.tracks.push((flat, 100.0, 400.0));
    let at = row_id(flat, P_CTL);
    let mut cx = Cx::default();
    s.down(at, Button::Left, 391.0, 0.0, &mut cx);
    assert_eq!(d.log().last().map(String::as_str), Some("gauge_set KeyDelay 1.00"));
    let slowest = s.line(flat).unwrap().sub.clone();
    s.drag(at, 109.0, 0.0, &mut cx);
    assert_ne!(s.line(flat).unwrap().sub, slowest, "the words follow the gauge");
    s.release(at, &mut cx);
    assert!(s.hold.is_none());
    let flat = s.flat_of(|l| matches!(&l.row, Row::Gauge(_, Gauge::Pointer))).unwrap();
    s.tracks.push((flat, 100.0, 400.0));
    s.down(row_id(flat, P_CTL), Button::Left, 250.0, 0.0, &mut cx);
    assert_eq!(d.log().last().map(String::as_str), Some("gauge_set Pointer 0.50"));
}

#[test]
fn pointer_precision_and_the_clock_service_are_flags_and_a_refusal_is_told() {
    let (mut s, d) = win("keyboard");
    press(&mut s, |l| matches!(&l.row, Row::Flag(_, Flag::MouseAccel)), P_CTL);
    assert_eq!(d.log(), vec!["flag_set MouseAccel false"]);
    assert_eq!(s.line(s.flat_of(|l| matches!(&l.row, Row::Flag(_, Flag::MouseAccel))).unwrap()).unwrap().on, Some(false));
    let (mut s, d) = win("time");
    d.deny_admin();
    let cx = press(&mut s, |l| matches!(&l.row, Row::Flag(_, Flag::AutoTime)), P_CTL);
    assert_eq!(toasts(&cx).len(), 1, "the time service needs administrator rights");
    assert_eq!(os().flag(&Flag::AutoTime), Some(true), "nothing changed");
}

#[test]
fn about_has_the_auto_update_switch_only_where_winrust_is_installed_and_a_declined_prompt_is_no_error() {
    let auto = |l: &Line| matches!(&l.row, Row::Flag(_, Flag::AutoUpdate));
    // the installer's value: missing is on, 0 is off
    assert!(crate::sysx::auto_update_on(None) && crate::sysx::auto_update_on(Some(1)) && !crate::sysx::auto_update_on(Some(0)));
    // no WinRust.exe: no switch
    let (s, _d) = win("about");
    assert!(s.flat_of(auto).is_none());
    // installed: the switch stands right under the version, and a click asks the installer
    let (mut s, d) = win("about-update");
    let flat = s.flat_of(auto).expect("the switch");
    assert!(matches!(&s.line(flat - 1).unwrap().row, Row::Info(l, _) if l == "WinRust"), "under the version row");
    assert_eq!(s.line(flat).unwrap().on, Some(true));
    let cx = press(&mut s, auto, P_CTL);
    assert_eq!(d.log(), vec!["flag_set AutoUpdate false"]);
    assert!(toasts(&cx).is_empty());
    assert_eq!(s.line(s.flat_of(auto).unwrap()).unwrap().on, Some(false), "the switch shows what is set now");
    // the prompt for administrator rights was declined: the switch stays as it was, and nothing is said
    d.deny_admin();
    let cx = press(&mut s, auto, P_CTL);
    assert!(toasts(&cx).is_empty(), "no error for a declined prompt");
    assert_eq!(s.line(s.flat_of(auto).unwrap()).unwrap().on, Some(false));
}

#[test]
fn the_try_it_field_takes_keys_and_does_nothing_with_them() {
    let (mut s, d) = win("keyboard");
    let flat = s.flat_of(|l| matches!(&l.row, Row::Cycle(_, _, Op::Try))).unwrap();
    assert_eq!(s.fields_of(flat), vec![app::Fid::Try]);
    let mut cx = Cx { focus: Some(row_id(flat, P_FIELD)), ..Cx::default() };
    s.text("abc", &mut cx);
    assert_eq!(s.fields.tryit.text, "abc");
    s.key(0x0D, Mods::default(), &mut cx);
    assert!(d.log().is_empty(), "{:?}", d.log());
}

#[test]
fn privacy_tabs_follow_the_pick_and_the_permissions_reach_the_consent_store() {
    let (mut s, d) = win("privacy");
    assert_eq!(more::pv_tab(), Cap::Mic);
    // "Right now": a click on the camera line opens its tab and scrolls to the list
    press(&mut s, |l| l.key == "now:webcam", P_BODY);
    assert_eq!(more::pv_tab(), Cap::Cam);
    assert_eq!(s.reveal.as_deref(), Some("pvtab"));
    assert!(s.pg.groups[2].rows.iter().any(|l| l.key == "webcam:wcam"), "the camera's apps are listed");
    // the tab control picks another
    press(&mut s, |l| l.key == "pvtab", P_SEG + 2);
    assert_eq!(more::pv_tab(), Cap::Loc);
    assert!(s.pg.groups[2].rows.iter().any(|l| l.key == "location:weather"));
    // one Store app's switch, the user's switch
    press(&mut s, |l| l.key == "location:weather", P_CTL);
    press(&mut s, |l| l.key == "location:user", P_CTL);
    assert_eq!(d.log(), vec![format!("flag_set {:?} false", Flag::Access(Cap::Loc, Who::App("weather".into()))), format!("flag_set {:?} false", Flag::Access(Cap::Loc, Who::User))]);
    d.clear_log();
    // with the user's switch off the apps below are dimmed and do nothing
    press(&mut s, |l| l.key == "location:maps", P_CTL);
    assert!(d.log().is_empty(), "{:?}", d.log());
    // the PC's switch is the administrator's
    d.deny_admin();
    let cx = press(&mut s, |l| l.key == "location:dev", P_CTL);
    assert_eq!(toasts(&cx).len(), 1);
}

#[test]
fn a_camera_off_for_the_pc_says_blocked_for_every_app_in_right_now() {
    let (s, _d) = win("privacy-camera-off");
    let cam = s.pg.groups[0].rows.iter().find(|l| l.key == "now:webcam").unwrap();
    assert!(cam.sub.contains("Blocked") || cam.sub.contains("Закрыт"), "{}", cam.sub);
    assert!(cam.badge.is_some());
    // and in use: the microphone says who has it
    let (s, _d) = win("privacy");
    let mic = s.pg.groups[0].rows.iter().find(|l| l.key == "now:microphone").unwrap();
    assert!(mic.sub.contains("Discord") && mic.badge.is_some(), "{}", mic.sub);
}

#[test]
fn windows_security_scans_and_opens() {
    let (mut s, d) = win("privacy");
    press(&mut s, |l| l.key == "sec:av", P_CTL);
    assert_eq!(d.log(), vec!["quick_scan"]);
    d.clear_log();
    press(&mut s, |l| l.key == "sec:open", P_BODY);
    assert_eq!(d.log(), vec!["open_security"]);
    // a scan under way: the button is busy and does nothing
    let (mut s, d) = win("privacy-scanning");
    assert!(s.pg.groups[1].rows[0].busy);
    press(&mut s, |l| l.key == "sec:av", P_CTL);
    assert!(d.log().is_empty());
}

#[test]
fn sync_now_runs_once_until_the_time_service_answers() {
    let (mut s, d) = win("time");
    press(&mut s, |l| l.key == "sync", P_CTL);
    assert_eq!(d.log(), vec!["time_sync"]);
    assert!(s.syncing);
    press(&mut s, |l| l.key == "sync", P_CTL);
    assert_eq!(d.log().len(), 1, "a second click waits");
    // the answer (the worker's note) frees the button
    s.message(app::MSG_NOTE, 0, Box::into_raw(Box::new("Clock synced".to_string())) as isize, &mut Cx::default());
    assert!(!s.syncing);
}

#[test]
fn names_dates_and_times_of_the_new_pages_read_well() {
    assert_eq!(more::app_name("Microsoft.WindowsCamera_8wekyb3d8bbwe"), "Windows Camera");
    assert_eq!(more::app_name("C:#Program Files#Discord#discord.exe"), "Discord");
    assert_eq!(more::app_name("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"), "Windows Terminal");
    assert_eq!(more::app_name("Chrome"), "Chrome");
    assert_eq!(more::app_name("\u{5FAE}\u{4FE1}"), "\u{5FAE}\u{4FE1}", "6 bytes of 3-byte characters: no slice inside a character");
    assert_eq!(more::fmt_date("dd.MM.yyyy", 2026, 11, 7), "07.11.2026");
    assert_eq!(more::fmt_date("M/d/yy", 2026, 11, 7), "11/7/26");
    assert_eq!(more::fmt_date("yyyy-MM-dd", 2026, 1, 27), "2026-01-27");
    let w = |ago| more::When { days_ago: ago, hour: 8, min: 5, day: 20, month: 11 };
    assert!(more::when_text(w(0)).ends_with("08:05") && more::when_text(w(1)).ends_with("08:05"));
    assert!(more::when_text(w(5)).starts_with("20 "));
}

#[test]
fn an_app_that_installs_into_a_new_folder_each_update_is_one_row_and_a_crash_is_not_in_use() {
    use crate::more::{CApp, RawDesk, When, group_desktop};
    let w = |ago: u32| When { days_ago: ago, hour: 9, min: 0, day: 1, month: 1 };
    let k = |key: &str, start: u64, stop: u64, ago: u32| RawDesk { key: key.into(), start, stop, start_when: Some(w(ago)), stop_when: (stop != 0).then(|| w(ago)) };
    let raw = || vec![k("C:#x#Discord#app-1.0.9248#DISCORD.EXE", 100, 0, 130), k("C:#x#Discord#app-1.0.9251#Discord.exe", 200, 0, 100), k("C:#x#Edge#1#msedgewebview2.exe", 10, 20, 9), k("C:#x#Edge#2#msedgewebview2.exe", 30, 40, 7)];
    let named = |_: &str| None;
    // not running: two crashed keys, none of them "in use"; one row per exe, the latest start speaks for it
    let apps: Vec<CApp> = group_desktop(raw(), &|_| false, &named);
    assert_eq!(apps.len(), 2, "{apps:?}");
    let d = apps.iter().find(|a| a.id.contains("9251")).expect("the latest Discord key");
    assert!(!d.live && d.last == Some(w(100)), "a crash left it open: it was last used at its start: {d:?}");
    let e = apps.iter().find(|a| a.id.contains("#2#")).unwrap();
    assert_eq!(e.last, Some(w(7)), "the closed one: its stop time");
    // running: the newest key was never closed and Discord runs: in use now
    assert!(group_desktop(raw(), &|exe| exe == "discord.exe", &named).iter().any(|a| a.id.contains("9251") && a.live));
    // the name comes from the exe's own description when it is there, else the prettified file name
    let apps = group_desktop(raw(), &|_| false, &|p| p.ends_with("msedgewebview2.exe").then(|| "Microsoft Edge WebView2".to_string()));
    assert!(apps.iter().any(|a| a.name == "Microsoft Edge WebView2") && apps.iter().any(|a| a.name == "Discord"), "{apps:?}");
}

#[test]
fn the_microphone_list_shows_discord_once_and_names_the_webview_properly() {
    let (s, _d) = win("privacy");
    let rows = &s.pg.groups[2].rows;
    assert_eq!(rows.iter().filter(|l| l.row.label() == "Discord").count(), 1, "one Discord row");
    assert!(rows.iter().any(|l| l.row.label() == "Microsoft Edge WebView2"));
    assert!(rows.iter().filter(|l| l.badge.is_some()).count() >= 2, "the PC's Admin badge and Discord's In use now");
    let mic = s.pg.groups[0].rows.iter().find(|l| l.key == "now:microphone").unwrap();
    assert!(mic.sub.contains("Discord"), "{}", mic.sub);
}

#[test]
fn the_accent_swatches_reach_the_accent_and_show_the_current_one() {
    let (mut s, d) = win("personal");
    let line = |s: &Settings| s.pg.groups[1].rows.iter().find(|l| l.key == "accent").map(|l| (l.opts.len(), l.cur)).unwrap();
    assert_eq!(line(&s), (winrust_common::style::Accent::ALL.len(), Some(0)), "the demo's accent is the first");
    press(&mut s, |l| matches!(&l.row, Row::Cycle(_, _, Op::Accent)), P_SEG + 3);
    assert_eq!(d.log(), vec!["accent_set 3"]);
    assert_eq!(line(&s), (5, Some(3)), "the page was read again");
    Rig::new("personal").frame();
}

#[test]
fn a_wallpaper_tile_reaches_the_system_and_the_current_one_is_marked() {
    let (mut s, d) = win("personal");
    let on = |s: &Settings| match &s.pg.groups[0].extra {
        Extra::Walls(w) => w.iter().position(|w| w.on),
        _ => None,
    };
    assert_eq!(on(&s), Some(0));
    click(&mut s, ID_WALL + 2);
    assert_eq!(d.log(), vec!["wallpaper_select 2"]);
    assert_eq!(on(&s), Some(2), "the picked preset is the selected one");
    // the "Choose..." tile is the last one
    d.clear_log();
    click(&mut s, ID_WALL + 5);
    assert!(s.wallpaper_picker.is_some());
    assert!(d.log().is_empty(), "the picker is not an apply operation");
    s.finish_wallpaper_picker(winrust_ui::widgets::picker::Choice::Cancel, &mut Cx::default());
    assert_eq!(on(&s), Some(2), "cancel retains the selected preset");
}

#[test]
fn copy_on_the_about_page_takes_every_fact() {
    let (mut s, _d) = win("about");
    let cx = {
        let mut cx = Cx::default();
        s.click(ID_GACT, Button::Left, 0.0, 0.0, &mut cx);
        cx
    };
    let copied = cx.reqs.iter().find_map(|r| if let Req::Clipboard(t) = r { Some(t.clone()) } else { None });
    let copied = copied.expect("the details are on the clipboard");
    for want in ["ALEX-PC", "Ryzen", "32 GB", "Radeon 780M", "x64", "26100.2314", "0.5.9"] {
        assert!(copied.contains(want), "{want} in {copied}");
    }
}

#[test]
fn a_computer_name_is_checked_before_windows_sees_it_and_a_refusal_is_told() {
    assert!(more::valid_pc_name("ALEX-PC") && more::valid_pc_name("A"));
    for bad in ["", "-A", "A-", "MY PC", "ABCDEFGHIJKLMNOP", "123", "A_B", "\u{43f}\u{43a}"] {
        assert!(!more::valid_pc_name(bad), "{bad:?}");
    }
    let (mut s, d) = win("about");
    let at = |l: &Line| l.key == "pcname";
    press(&mut s, at, P_CTL);
    assert_eq!(s.open.as_deref(), Some("pcname"));
    assert_eq!(s.fields.pc.text, "ALEX-PC", "the field starts with the current name");
    let flat = s.flat_of(at).unwrap();
    // a bad name: an error under the field, nothing reaches Windows
    s.fields.pc.set_text("my pc");
    press(&mut s, at, P_ACT);
    assert!(!s.field_err.is_empty() && d.log().is_empty(), "{:?}", d.log());
    // an administrator is needed: the error is said and nothing changes
    d.deny_admin();
    s.fields.pc.set_text("new-pc");
    press(&mut s, at, P_ACT);
    assert_eq!(d.log(), vec!["rename_pc NEW-PC"]);
    assert!(s.field_err.contains("dmin") || s.field_err.contains("дминистр"), "{}", s.field_err);
    assert_eq!(s.open.as_deref(), Some("pcname"), "it stays open to try again");
    // Enter in the field saves too; the name waits for a restart
    let (mut s, d) = win("about");
    press(&mut s, at, P_CTL);
    s.fields.pc.set_text("new-pc");
    let mut cx = Cx { focus: Some(row_id(flat, P_FIELD)), ..Cx::default() };
    s.key(0x0D, Mods::default(), &mut cx);
    assert_eq!(d.log(), vec!["rename_pc NEW-PC"]);
    assert_eq!(toasts(&cx).len(), 1);
    assert!(s.open.is_none());
    assert!(s.line(flat).unwrap().sub.contains("NEW-PC"), "{}", s.line(flat).unwrap().sub);
    // Cancel folds it without a call
    let (mut s, d) = win("about");
    press(&mut s, at, P_CTL);
    press(&mut s, at, P_ACT + 1);
    assert!(s.open.is_none() && d.log().is_empty());
}

#[test]
fn default_apps_list_real_defaults_and_send_native_association_requests() {
    assert_eq!((page_for("ms-settings:defaultapps"), page_for("ms-settings:appsfeatures")), (DEFAULTS_PAGE, APPS_PAGE));
    assert_eq!((more::clean_ext("*.WebP"), more::clean_ext(".mkv"), more::clean_ext("a b"), more::clean_ext("C:/x"), more::clean_ext(" ")), (Some(".webp".into()), Some(".mkv".into()), None, None, None));
    assert_eq!(more::clean_assoc("HTTPS:"), Some(more::Assoc { name: "https".into(), protocol: true }));
    assert_eq!(more::clean_assoc(".pdf"), Some(more::Assoc { name: ".pdf".into(), protocol: false }));
    let (mut s, d) = win("defaults");
    let rows = &s.pg.groups[0].rows;
    assert_eq!(rows.len(), 8, "the design's eight rows");
    assert!(matches!(&rows[1].row, Row::Info(..)) && matches!(&rows[6].row, Row::Info(..)), "the file manager and the terminal are WinRust's own: shown, not offered");
    let photos = |s: &Settings| s.pg.groups[0].rows.iter().find(|l| l.key == "def:Photos").map(|l| l.val.clone()).unwrap();
    assert_eq!(photos(&s), "WinRust Photos");
    // the list is the one Windows gave, the default is ticked; a pick asks Windows, which asks the user
    let at = id(&s, |l| l.key == "def:Photos", P_CTL);
    let cx = click(&mut s, at);
    let (tag, items) = menu(&cx).expect("a list of the registered apps");
    assert_eq!((tag, items.iter().map(|m| m.text.as_str()).collect::<Vec<_>>()), (TAG_PICK, vec!["WinRust Photos", "Windows Photos", "Paint"]));
    assert_eq!(items.iter().position(|m| m.radio == Some(true)), Some(0));
    let mut cx = Cx::default();
    s.command(TAG_PICK, 2, &mut cx);
    assert_eq!(d.log(), vec!["assoc_pick .jpg 2".to_string()], "the native association manager receives the request");
    assert_eq!(toasts(&cx).len(), 1, "the toast says the association is being checked");
    assert_eq!(photos(&s), "WinRust Photos", "the current default does not change until the backend verifies it");
    // the rows that are WinRust's own do nothing
    d.clear_log();
    press(&mut s, |l| l.key == "def:Files", P_CTL);
    assert!(d.log().is_empty());
    // a link scheme goes to the same native manager
    let at = id(&s, |l| l.key == "def:Web", P_CTL);
    click(&mut s, at);
    s.command(TAG_PICK, 1, &mut Cx::default());
    assert_eq!(d.log(), vec!["assoc_pick http 1"]);
}

#[test]
fn a_typed_file_type_shows_its_own_row_and_an_unknown_one_says_so() {
    let (mut s, d) = win("defaults-lookup");
    let g = &s.pg.groups[0];
    assert_eq!(g.rows.len(), 1);
    assert_eq!(g.rows[0].row.label(), ".webp");
    assert!(matches!(&g.extra, Extra::Search(c) if !c.is_empty()), "the box says how many matched");
    assert_eq!(choices(Op::DefExt).unwrap().0, vec!["WinRust Photos", "Windows Photos", "Paint"]);
    let at = id(&s, |l| l.key == "def:.webp", P_CTL);
    click(&mut s, at);
    s.command(TAG_PICK, 1, &mut Cx::default());
    assert_eq!(d.log()[0], "assoc_pick .webp 1");
    // nothing is linked to .xyz: no row, a line that says Windows will ask
    let (s, _d) = win("defaults-none");
    assert!(s.pg.groups[0].rows.is_empty() && !s.pg.groups[0].empty.is_empty());
    // typing in the page's box searches; leaving the page empties it
    let (mut s, _d) = win("defaults");
    let mut cx = Cx { focus: Some(app::ID_AQ), ..Cx::default() };
    s.text(".mkv", &mut cx);
    assert_eq!(s.pg.groups[0].rows.len(), 1);
    click(&mut s, ID_NAV);
    click(&mut s, ID_NAV + DEFAULTS_PAGE as Id);
    assert!(s.aq.text.is_empty() && s.pg.groups[0].rows.len() == 8);
}

#[test]
fn the_apps_page_shows_size_and_date_and_sorts_by_them() {
    let (mut s, _d) = win("apps");
    let first = |s: &Settings| s.pg.groups[1].rows[0].row.label().to_string();
    let first_line = s.pg.groups[1].rows[0].val.clone();
    assert!(first_line.contains("MB") && first_line.contains('\u{b7}'), "size and day at the right: {first_line}");
    assert!(s.pg.groups[0].note.contains("GB"), "the title's note says what they take in all: {}", s.pg.groups[0].note);
    assert_eq!(first(&s), "7-Zip", "by name");
    press(&mut s, |l| l.key == "app-sort", P_CTL);
    s.command(TAG_PICK, 1, &mut Cx::default());
    let biggest = os().programs().into_iter().max_by_key(|a| a.size_kb).unwrap();
    assert_eq!(first(&s), biggest.name, "by size, the biggest first");
    press(&mut s, |l| l.key == "app-sort", P_CTL);
    s.command(TAG_PICK, 0, &mut Cx::default());
    assert_eq!(first(&s), "7-Zip");
    assert_eq!(ext::install_date("20260721"), Some((2026, 7, 21)));
    assert_eq!((ext::install_date("2026-07-21"), ext::install_date("")), (None, None));
}

#[test]
fn association_rows_describe_scope_and_sign_in_policy_without_opening_windows_settings() {
    let (s, _d) = win("defaults");
    let group = &s.pg.groups[0];
    let sub = |k: &str| group.rows.iter().find(|l| l.key == k).map(|l| l.sub.clone()).unwrap();
    assert!(sub("def:Web").contains("HTTP / HTTPS"));
    assert!(sub("def:Mail").contains("Selects mailto"));
    assert!(sub("def:Photos").contains("Selects .jpg"));
    assert!(group.foot.contains("device-wide policy approval and sign-in"));
    assert!(group.foot.contains("No Windows Settings app opens"));
}

#[test]
fn precision_gestures_and_accessibility_are_independent(){
    assert_eq!(page_for("ms-settings:devices-touchpad"),KEYBOARD_PAGE);
    assert_eq!(page_for("ms-settings:yourinfo"),PRIVACY_PAGE);
    let (mut s,_d)=win("keyboard");
    press(&mut s, |l| l.key=="preference:7",P_CTL);
    assert_eq!(os().flag(&Flag::Input(7)),Some(false));
    assert_eq!(os().flag(&Flag::Input(8)),Some(true));
    assert_eq!(os().flag(&Flag::Input(16)),Some(true));
    for scheme in ["tel","webcal","sms","ftp","magnet"]{
        assert!(more::clean_assoc(&format!("{scheme}:")).unwrap().protocol);
    }
    assert!(more::clean_assoc("tel::").is_none());
}
