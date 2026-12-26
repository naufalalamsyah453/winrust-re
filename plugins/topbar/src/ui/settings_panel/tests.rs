use super::*;

fn panel(page: Page, themes: usize) -> SettingsPanel {
    let info = Info { version: "0.5.9".into(), auto: || None, act: |_| {}, system: System::default, wallpaper: String::new };
    let themes = (0..themes).map(|i| Theme { name: format!("T{i}"), style: Style::Classic, colors: [u32::MAX; 7], opacity: 85, accent: Accent::Blue }).collect();
    SettingsPanel::new(info, themes, page).following("", "") // not the machine's own pair
}

fn gfx() -> Gfx {
    // SAFETY: COM for WIC on this test thread.
    unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED).ok().ok() };
    Gfx::new(1.0).unwrap()
}

#[test]
fn pages_are_as_tall_as_the_mockups() {
    let mut g = gfx();
    // measured from the mockup's DOM: the pages whose height does not depend on a setting or on how a text wraps
    for (page, themes, h) in [(Page::Main, 0, 643.0), (Page::Colors, 0, 532.0), (Page::Templates, 0, 240.0), (Page::Lang, 0, 326.0), (Page::Help, 0, 260.0), (Page::Reset, 0, 230.0), (Page::Rollback, 0, 230.0)] {
        assert_eq!(panel(page, themes).size(&mut g), (392.0, h), "{page:?}");
    }
    // two templates: rows of 48 with a gap replace the empty note (56 + 8), and "delete a template" joins the save row (41);
    // under them the "Follow Windows" group: its title (4 + 15 + 7) and a card of two rows (4 + 44 + 44 + 2)
    assert_eq!(panel(Page::Templates, 2).size(&mut g).1, 240.0 - 64.0 + 97.0 + 41.0 + 26.0 + 94.0);
}

#[test]
fn the_templates_page_offers_to_follow_windows_once_a_template_is_saved() {
    let mut g = gfx();
    let mut rows = |mut p: SettingsPanel| {
        p.size(&mut g);
        let val = |id| p.items.iter().find_map(|it| match &it.k {
            K::Row(r) if it.id == id => Some(r.val.clone()),
            _ => None,
        });
        [val(FOLLOW), val(FOLLOW_DARK), val(FIXED)]
    };
    assert!(rows(panel(Page::Templates, 0)) == [None, None, None], "nothing to choose from");
    // the two rows; "Use the fixed look" comes with the first choice
    let [light, dark, fixed] = rows(panel(Page::Templates, 2));
    assert!(light.is_some() && light == dark && fixed.is_none());
    // a row shows its template; one whose template was deleted asks to choose, like an empty one
    let [chosen, gone, fixed] = rows(panel(Page::Templates, 2).following("T1", "deleted"));
    assert!(chosen == Some(Val::Text("T1".into())) && gone == light && fixed == Some(Val::None));
    // while templates are being deleted the page is the list alone
    let mut p = panel(Page::Templates, 2).following("T1", "T0");
    p.del = true;
    assert!(rows(p) == [None, None, None]);
}

#[test]
fn the_main_page_answers_hits_and_keys() {
    let mut g = gfx();
    let mut p = panel(Page::Main, 0);
    p.size(&mut g);
    // the tiles: two columns of 183 with 6 between, rows of 58 with 6 between, from y 335; the first row is Colors, Templates
    assert_eq!([(11.0, 336.0), (192.0, 392.0), (200.0, 350.0)].map(|(x, y)| p.hit(x, y)), [Some(GO_COLORS), Some(GO_COLORS), Some(GO_TEMPLATES)]);
    assert_eq!(p.hit(196.0, 350.0), None); // between the columns
    let grid = [[GO_COLORS, GO_TEMPLATES], [GO_LAYOUT, GO_WIDGETS], [GO_WINDOWS, GO_KEYS], [GO_SYSTEM, GO_LANG]];
    for (row, ids) in grid.into_iter().enumerate() {
        assert_eq!([100.0, 290.0].map(|x| p.hit(x, 360.0 + row as f32 * 64.0)), ids.map(Some), "row {row}");
    }
    // under them Updates and Troubleshooting share the row
    assert_eq!([20.0, 370.0].map(|x| p.hit(x, 612.0)), [Some(GO_UPD), Some(GO_HELP)]);
    assert_eq!(p.hit(100.0, 150.0), Some(THEME)); // the first theme card
    assert_eq!(p.hit(100.0, 324.5), None); // the rule
    assert_eq!(p.hit(100.0, 86.0), None); // the search field: typing goes to it, a click does nothing
    // the Appearance row: Light, Dark, Auto in a 262 px control that ends 6 px short of the panel's padding
    assert_eq!([120.0, 250.0, 374.0].map(|x| p.hit(x, 294.0)), [Some(APPEARANCE), Some(APPEARANCE + 1), Some(APPEARANCE + 2)]);
    assert_eq!(p.hit(112.0, 294.0), None);
    assert_eq!(p.nav(None, Dir::Down), Some(THEME));
    assert_eq!(p.nav(Some(GO_HELP), Dir::Down), Some(GO_HELP));
}

/// The ids of the rows `groups` hold (a switch the machine has greyed out is 0).
fn ids(groups: &[Grp]) -> Vec<i32> {
    groups.iter().flat_map(|g| &g.rows).map(|r| match r {
        R::Sw { id, .. } | R::Link(id, _) => *id,
        R::Seg { base, .. } => *base,
    }).collect()
}

#[test]
fn every_setting_of_the_old_pages_is_on_a_page() {
    let p = panel(Page::Main, 0);
    let cats = p.cats();
    assert_eq!(cats.iter().map(|c| c.page).collect::<Vec<_>>(), [Page::Layout, Page::Widgets, Page::Windows, Page::Keys, Page::System, Page::Help, Page::Buttons]);
    let on = |page: Page| ids(&cats.iter().find(|c| c.page == page).unwrap().groups);
    // (a switch that the dock or a vertical bar greys out answers 0, so the count is what is asserted for those)
    assert_eq!(on(Page::Layout).len(), 9); // position, size; hide, buttons left, Start left; all displays, apps on, other bars
    for id in [SIDE, SIZE, AUTOHIDE, SHOW_ALL, APPS_ON, OTHER_BARS] {
        assert!(on(Page::Layout).contains(&id), "{id}");
    }
    // auto-hide is a choice of three now (Off, Under windows, Always) in place of the switch
    let mut g = gfx();
    let mut p = panel(Page::Layout, 0);
    let h = p.size(&mut g).1;
    assert_eq!(p.items.iter().filter(|it| (AUTOHIDE..AUTOHIDE + 3).contains(&it.id)).count(), 3);
    assert!(p.items.iter().all(|it| it.id != BEHAVIOR), "the old switch is gone");
    // and the page still fits a 900 px screen over its 54 px bar and the 12 px between them (16 more: the notes under the two
    // switches that a dock or a vertical bar greys out)
    assert!(h <= 900.0 - 54.0 - 12.0 + 16.0, "{h}");
    assert_eq!(on(Page::Buttons), (BEHAVIOR + 12..BEHAVIOR + 18).chain([APP_ICON, START_ICON, START_LAYOUT, START_HOME]).collect::<Vec<_>>());
    let mut buttons = panel(Page::Buttons, 0);
    assert!(buttons.size(&mut g).1 <= 840.0);
    assert_eq!(buttons.items.iter().filter(|it| (START_LAYOUT..START_LAYOUT + 2).contains(&it.id)).count(), 2);
    assert_eq!(on(Page::Widgets)[..5], [ISLAND, ISLAND_SHAPE, ISLAND_FOLD, BEHAVIOR + 8, BEHAVIOR + 9]); // the island; processor, memory; then the graph and the other monitors' tray
    assert_eq!((on(Page::Widgets).len(), on(Page::Widgets)[6]), (7, BEHAVIOR + 11));
    assert_eq!(on(Page::Windows), [BEHAVIOR + 4, EDGE_SNAP, ASSIST, TILE_MODE, TILE_KEY, TILE, BEHAVIOR + 3, BEHAVIOR + 5, BEHAVIOR + 6, BEHAVIOR + 18, BEHAVIOR + 19, CAPTION_STYLE, ANIM, WINDOW_MOTION, START_MOTION, DESK_MENU, TRANSFER_ENGINE]); // + 18: never combine, + 19: End process
    assert_eq!(on(Page::Keys), [ALT_SPACE, 0, 0, BEHAVIOR + 7, EMOJI_KEY, EMOJI_CLICK, EMOJI_GIF, SHOT_COPY, SHOT_NOTIFY, REC_RES, REC_BITRATE, REC_INTERNAL, REC_NOTIFY]); // Ctrl+Shift+Esc and Win+V are the installer's
    assert_eq!(on(Page::System), [0,0,0,0,FILE_ASSIST]);
    assert_eq!(on(Page::Help), [OPEN_LOG, RESTART, GO_RESET]);
}

#[test]
fn the_search_finds_switches_by_page_and_they_switch_where_they_are_found() {
    let mut g = gfx();
    let p = panel(Page::Main, 0);
    // the group's name finds its rows, a key finds its shortcut, a page without switches is a link to it
    assert_eq!(ids(&p.found("alt+tab")), [BEHAVIOR + 3, BEHAVIOR + 5]);
    assert_eq!(ids(&p.found("prtsc")), [BEHAVIOR + 7]);
    assert_eq!(ids(&p.found("v0.5.9")), [GO_UPD]);
    assert!(p.found("no such setting").is_empty());
    // the rows stand under the field with the ids they have on their page
    let mut p = p.typed("Alt+Tab");
    let (_, h) = p.size(&mut g);
    assert_eq!(h, 116.0 + 26.0 + 4.0 + 42.0 + 2.0 + 42.0 + 4.0 + 4.0 + 8.0);
    assert_eq!([150.0, 190.0].map(|y| p.hit(100.0, y)), [Some(BEHAVIOR + 3), Some(BEHAVIOR + 5)]);
    assert_eq!(p.hit(360.0, 86.0), Some(CLEAR));
    // nothing found: the hub does not come back, a line says so
    let mut p = p.typed("no such setting");
    p.size(&mut g);
    assert!(p.items.iter().all(|it| it.id == 0 || it.id == CLEAR));
    assert!(p.escape() && p.query.is_empty() && !p.escape()); // Esc empties the field, the next one closes the panel
}

#[test]
fn a_page_change_resizes_the_panel_and_keeps_its_bottom_against_the_bar() {
    use crate::ui::panel::{Anchor, Popup};
    let mut g = gfx();
    let anchor = Anchor { side: Side::Bottom, button: (10, 846, 50, 886), bar: (0, 846, 1440, 900), screen: (1440, 900), origin: (0, 0) };
    let mut grab = |_x, _y, w: i32, h: i32| Some(vec![0xff10_1010u32; (w * h) as usize]);
    let mut p = Popup::new(&mut g, Box::new(panel(Page::Main, 0)), anchor, 0, &mut grab);
    let shown = p.frame(&mut g, 0);
    let (x, y, w, h) = p.rect();
    assert_eq!((w, h, y + h), (392, 643, 846 - 12)); // 12 above the bar, as the mockup's `bottom: var(--pb)`
    assert_eq!(x, 12);
    // a click on the Colors tile (client coordinates: the room m around the box is in the window)
    p.button(x - shown.win.0 + 100, y - shown.win.1 + 360, Button::Left);
    p.frame(&mut g, 16);
    let (x2, y2, w2, h2) = p.rect();
    assert_eq!((x2, w2, h2), (12, 392, 532));
    assert_eq!(y2 + h2, 846 - 12);
    p.frame(&mut g, 400);
}

#[test]
fn every_page_has_its_own_ids() {
    let mut g = gfx();
    let pages = [Page::Main, Page::Colors, Page::Templates, Page::Lang, Page::Layout, Page::Buttons, Page::Widgets, Page::Windows, Page::Keys, Page::System, Page::Help, Page::Reset, Page::Upd, Page::Rollback];
    // and the main page with a search that finds rows of every page at once
    for (page, q) in pages.into_iter().map(|p| (p, "")).chain([(Page::Main, "a"), (Page::Main, "o")]) {
        let mut p = panel(page, 2).typed(q);
        p.open = Some(0);
        p.size(&mut g);
        let mut ids: Vec<i32> = p.items.iter().map(|it| it.id).filter(|&i| i != 0).collect();
        let n = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), n, "{page:?} reuses an id");
        // the colour chips own a range of their own: the opacity segments and the reset row must not fall into it
        for id in ids.iter().filter(|&&i| (CHIP..CHIP + 140).contains(&i)) {
            assert!(matches!(p.items.iter().find(|it| it.id == *id).map(|it| &it.k), Some(K::Chip { .. } | K::ChipReset(_))), "{page:?}: {id}");
        }
    }
}

#[test]
fn words_wrap_at_the_width() {
    let mut g = gfx();
    let mut m = |s: &str, f: Font| g.measure(s, f);
    let lines = wrap(&mut m, "Each release is checked against the WinRust key before it is installed", SMALL, 302.0);
    assert_eq!(lines.len(), 2);
    assert!(lines.iter().all(|l| m(l, SMALL) <= 302.5));
    assert_eq!(wrap(&mut m, "short", SMALL, 302.0), ["short"]);
    // a text with no spaces breaks between letters
    let cjk = "每个版本在安装之前都会与密钥核对每个版本在安装之前都会与密钥核对每个版本在安装之前都会与密钥核对";
    assert!(wrap(&mut m, cjk, SMALL, 200.0).len() >= 2);
}

#[test]
fn pages_parse_by_name() {
    assert_eq!(Page::parse("rollback"), Some(Page::Rollback));
    assert_eq!(["layout", "buttons", "widgets", "windows", "keys", "system", "help"].map(Page::parse), [Page::Layout, Page::Buttons, Page::Widgets, Page::Windows, Page::Keys, Page::System, Page::Help].map(Some));
    assert_eq!(Page::parse("nope"), None);
    assert_eq!(colorref(0x62a0ea), 0xea_a0_62);
}

#[test]
fn tall_settings_scroll_to_bottom() {
    let mut p = panel(Page::Layout, 0);
    p.fit((1280.0, 680.0));
    let (_, h) = p.size(&mut gfx());
    assert!(h <= 656.0 && p.content_height > h);
    let (_, thumb) = p.scrollbar().unwrap();
    assert_eq!(p.hit(thumb.cx(), thumb.cy()), Some(SETTINGS_SCROLL));
    for _ in 0..30 { p.wheel(100.0, 300.0, false); }
    assert!((p.scroll - (p.content_height - h)).abs() < 0.01);
}

#[test]
fn new_transfer_and_motion_settings_are_selectable_and_searchable() {
    let mut g = gfx();
    let mut p = panel(Page::Windows, 0);
    p.size(&mut g);
    for (base,n) in [(WINDOW_MOTION,3),(START_MOTION,2),(TRANSFER_ENGINE,2)] {
        assert_eq!(p.items.iter().filter(|it| (base..base+n).contains(&it.id)).count(), n as usize);
    }
    assert!(ids(&p.found("Minimize / restore animation")).contains(&WINDOW_MOTION));
    assert!(ids(&p.found("Copy engine")).contains(&TRANSFER_ENGINE));
    assert!(ids(&p.found("Start menu animation")).contains(&START_MOTION));
}

#[test]
fn the_start_menu_motion_is_named_parsed_and_timed() {
    use winrust_common::style::StartMotion;
    assert_eq!(StartMotion::ALL.map(StartMotion::name), ["zoom", "slide"]);
    for m in StartMotion::ALL { assert_eq!(StartMotion::parse(m.name()), m); }
    assert_eq!(StartMotion::parse(" SLIDE\n"), StartMotion::Slide);
    assert_eq!(StartMotion::parse(""), StartMotion::Zoom, "an empty file means the old zoom");
    assert_eq!(StartMotion::parse("fly"), StartMotion::Zoom);
    // the slide takes a little longer than the zoom, and closes faster than it opens
    assert!(StartMotion::Slide.open_ms() > StartMotion::Zoom.open_ms());
    for m in StartMotion::ALL { assert!(m.close_ms() < m.open_ms()); }
}

#[test]
fn arrangement_rows_are_searchable_and_escape_cancels_shortcut_edit() {
    let mut p = panel(Page::Windows,0);
    let mut cx = Cx::default();
    assert!(ids(&p.found("Snap Assist")).contains(&ASSIST));
    assert!(ids(&p.found("Tiling layout")).contains(&TILE_MODE));
    p.click(TILE_KEY,Button::Left,&mut cx);
    assert!(p.choosing_key);
    assert!(p.key(0x1b,&mut cx));
    assert!(!p.choosing_key);
}

#[test]
fn the_update_line_names_the_phase_the_file_and_the_bytes() {
    use winrust_common::update_progress::Progress;
    let p = |phase: &str| Progress { phase: phase.into(), index: 2, total: 5, name: "topbar.exe".into(), got: 3 << 20, size: 6 << 20, msg: "0.8.44".into(), ..Default::default() };
    let d = super::progress_label(&p("download"));
    assert!(d.contains("2 / 5") && d.contains("topbar.exe") && d.contains("3.0 MB / 6.0 MB"), "{d}");
    let i = super::progress_label(&p("install"));
    assert!(i.contains("2 / 5") && i.contains("topbar.exe") && !i.contains("MB"), "{i}");
    assert!(super::progress_label(&p("done")).contains("0.8.44"));
}

#[test]
fn the_desktop_menu_choice_reads_back_and_defaults_to_the_full_menu() {
    use winrust_common::style::DeskMenu;
    assert_eq!(DeskMenu::ALL.map(DeskMenu::name), ["full", "simple"]);
    for m in DeskMenu::ALL { assert_eq!(DeskMenu::parse(m.name()), m); }
    assert_eq!(DeskMenu::parse(" SIMPLE\n"), DeskMenu::Simple);
    assert_eq!(DeskMenu::parse(""), DeskMenu::Full, "an empty file means the menu there always was");
    assert_eq!(DeskMenu::parse("tiny"), DeskMenu::Full);
}
