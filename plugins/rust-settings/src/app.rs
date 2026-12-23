//! The Settings window as an [`App`] of `winrust-ui`: what is open, what waits for a second click, the fields, the countdown of a
//! display change, and what a click, a key or a message from a worker does. It never sees a window, and it reads and changes the system
//! only through `os()`, so `--render`, `--bench` and the tests run it on the demo source (see os.rs).
//! How it looks is draw.rs.
use std::sync::{
    Arc,
    atomic::{AtomicIsize, Ordering::Relaxed},
};

use winrust_ui::{
    anim,
    core::{App, place_path},
    frame::{Button, Cx, Frame, Id, Mods},
    gfx::{Canvas, Rect},
    widgets::{
        field::{self, FieldStyle},
        field_model::{Ev, TextField},
        overlay::MenuItem,
        picker::{Choice as WallpaperChoice, Picker},
        scroll::{self},
        scroll_model::Scroll,
    },
    window::{Options, post, quit, run as run_window},
};
use windows_sys::Win32::NetworkManagement::WiFi::wlan_notification_acm_connection_complete;

use crate::{
    pair::{self, Dialog, Eff, Left, Stage},
    Cmd, Done, GAct, Line, Op, Page, Row, audio, bt, choices, choose, display, finish_confirm, forget_programs, is_seg, listed, more, os::{Note, Ping, os}, page, pages, search, slider_value, toggle_adapter, wifi,
    APPS_PAGE, BT_PAGE, CONFIRM_SECS, NET_PAGE, PAGES, PERSONALIZE, PERSONAL_PAGE, POWER_PAGE,
};

mod fields; // the text fields of the lines that unfold, the pointer in a field or on a slider
mod host; // the `App` impl: the frame, the pointer, the keys, the messages; the timer
mod pairing; // the Bluetooth pairing dialog's state
mod states; // what the demo does to reach a state of the design
pub use fields::*;

// ---------------------------------------------------------------------------------------------------------------------
// ids of the window's items (0 and up; the host's are negative)

/// The first drop-down of the page: what the host's self-test and benchmark click as their menu.
pub const ID_FIRST_SELECT: Id = 1;
pub const ID_BACK: Id = 2;
pub const ID_PROFILE: Id = 3;
pub const ID_SEARCH: Id = 200; // and 201, its clear button
pub const ID_AQ: Id = 202; // the Apps page's own search box, and 203, its clear button
pub const ID_NAV: Id = 10; // + the page
pub const ID_SCROLL: Id = 40; // and 41, its bar
pub const ID_SIDE_SCROLL: Id = 42; // and 43, independent sidebar scrollbar
pub const ID_RD_NO: Id = 33; // the "Restart now?" dialog's buttons, and 35, its scrim
pub const ID_RD_OK: Id = 34;
pub const ID_RD_SCRIM: Id = 35;
pub const ID_DLG_SCRIM: Id = 30;
pub const ID_DLG_REVERT: Id = 31;
pub const ID_DLG_KEEP: Id = 32;
pub const ID_PAIR_SCRIM: Id = 560; // the pairing dialog: its scrim, the dialog itself (where the focus rests while nothing is to be
pub const ID_PAIR_DLG: Id = 561; // typed or pressed), the PIN field, and the two buttons
pub const ID_PAIR_PIN: Id = 562;
pub const ID_PAIR_SEC: Id = 564;
pub const ID_PAIR_PRI: Id = 565;
pub const ID_ARR: Id = 500; // + the display
pub const ID_IDENTIFY: Id = 510;
pub const ID_HERO: Id = 511;
pub const ID_GACT: Id = 520; // + the group
pub const ID_WALL: Id = 540; // + the picture; the last one is "Choose..."
pub const ID_MENU_TAB: Id = 640; // + what the Right-click menu page's picture is of (File, Folder, Background, Drive)
pub const ID_ROW: Id = 1000; // + 32 per line, + the part
pub const ID_HIT: Id = 100_000; // + the hit of a search

pub const P_BODY: Id = 0;
pub const P_CTL: Id = 1;
pub const P_MUTE: Id = 3;
pub const P_SEG: Id = 8;
pub const P_FIELD: Id = 16;
pub const P_ACT: Id = 24;

#[must_use]
pub const fn row_id(flat: usize, part: Id) -> Id {
    ID_ROW + flat as Id * 32 + part
}

pub const TAG_PICK: u32 = 1;

/// A worker thread says a line for the toast (`WM_APP + 3`, `lParam` a `Box<String>`), asks for the page to be read again (`WM_APP + 4`).
pub const MSG_NOTE: u32 = 0x8000 + 3;
pub const MSG_REFRESH: u32 = 0x8000 + 4;
/// Posted to ourselves at the start: the first message asks the host for the timer of the 4-second reading.
pub const MSG_KICK: u32 = 0x8000 + 5;
/// The pairing thread has something to say: Windows asks the person for something, or the pairing is over.
pub const MSG_PAIR: u32 = 0x8000 + 6;

static MAIN: AtomicIsize = AtomicIsize::new(0);

/// Asks the window (from any thread) to read the page again.
fn ping() -> Ping {
    Box::new(|| {
        let h = MAIN.load(Relaxed);
        if h != 0 {
            post(h, MSG_REFRESH, 0, 0);
        }
    })
}

/// What the pairing thread calls to wake the window (from any thread): the window then reads what was said, on its own thread.
fn pair_notify() -> bt::Notify {
    Arc::new(|| {
        let h = MAIN.load(Relaxed);
        if h != 0 {
            post(h, MSG_PAIR, 0, 0);
        }
    })
}

/// Says `s` in the toast and reads the page again (from any thread).
fn note() -> Note {
    Box::new(|s| {
        let h = MAIN.load(Relaxed);
        if h != 0 {
            post(h, MSG_NOTE, 0, Box::into_raw(Box::new(s)) as isize);
        }
    })
}

// ---------------------------------------------------------------------------------------------------------------------
// the state

/// A display of the arrangement picture being dragged (desktop pixels).
pub struct ArrDrag {
    pub idx: usize,
    pub grab: (i32, i32), // pointer minus the display's corner
    pub cur: (i32, i32),  // where the corner is now
    pub moved: bool,
}

/// A slider being dragged.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hold {
    Volume(audio::Src),
    /// The night-light strength.
    Night,
    /// A gauge of the Keyboard page.
    Gauge,
}

/// The countdown of a display change that waits for "Keep".
pub struct Confirm {
    pub left: u32,
    pub what: String,
    /// When the last second began (the ring runs from it).
    pub since: u64,
}

pub struct Settings {
    pub page: usize,
    pub pg: Page,
    pub hist: Vec<usize>,
    pub q: TextField,
    /// The Apps page's own search box (what the sidebar's `q` is for every page).
    pub aq: TextField,
    pub found: Vec<search::Found>,
    index: Option<Vec<Page>>,
    pub scroll: Scroll,
    pub side_scroll: Scroll,
    /// The line the search sent us to: flashes, and is scrolled to once the page is laid out.
    pub flash: Option<(String, u64)>,
    pub reveal: Option<String>,
    /// The line that is unfolded.
    pub open: Option<String>,
    /// The line whose destructive action waits for a second click.
    pub armed: Option<String>,
    pub fields: Fields,
    pub field_err: String,
    /// The key of the line the error is under.
    pub field_err_key: String,
    /// (SSID, profile, made just now): a connection is being waited for.
    pub connecting: Option<(String, String, bool)>,
    /// The Bluetooth pairing that runs, or that is shown as it ended (its dialog, and the state of the device's row).
    pub pair: Option<Dialog>,
    /// What the row of a device says after its dialog closed: the device's id, and how it ended.
    pub pair_note: Option<(String, Left)>,
    /// The number of the last pairing attempt (each one has its own, so a late word of an abandoned one is ignored).
    pair_seq: u32,
    /// The change of stage the focus has followed.
    pair_seen: u32,
    pub cleaning: bool,
    /// "Sync now" is waiting for the time service.
    pub syncing: bool,
    pub confirm: Option<Confirm>,
    pub arr: Option<ArrDrag>,
    pub mons: Vec<display::Mon>,
    /// The display the rows below the picture act on.
    pub sel_mon: usize,
    /// How many updates wait: the red dot of the Windows Update entry.
    pub wu_badge: usize,
    /// `--render state=identify`: the numbers of the Identify button are drawn over the window.
    pub demo_identify: bool,
    pub arr_box: Option<crate::Box4>,
    pub hold: Option<Hold>,
    /// Where the select buttons of the last frame are, by the number of their line (a menu opens under one).
    pub anchors: Vec<(usize, Rect)>,
    /// The line of the drop-down that answers to `ID_FIRST_SELECT`.
    pub first_select: Option<usize>,
    /// The track of each slider of the last frame: (flat number, left, right).
    pub tracks: Vec<(usize, f32, f32)>,
    /// The line of each id of the last frame: flat number -> (group, line).
    pub flat: Vec<(usize, usize)>,
    pub flat_base: Vec<usize>,
    pub pick: Option<Op>,
    pub hwnd: isize,
    ticks: u32,
    sig: String,
    next_refresh: u64,
    follow: Option<u64>,
    give_up: Option<u64>,
    tick_at: Option<u64>,
    pub demo_clicks: Vec<Id>,
    /// The "Restart now?" dialog is up: the apps a restart would close.
    pub rd: Option<Vec<String>>,
    /// Where the "Pick a time" chip of the last frame is (the list opens under it).
    pub wu_chip: Option<Rect>,
    /// The thumbnails of the Personalization page's wallpapers as pictures of the device (by the thumbnail's address).
    pub wall_pics: Vec<(usize, winrust_ui::gfx::Picture)>,
    pub(crate) wallpaper_picker: Option<Picker>,
    /// The size of the window, DIPs (the picture of the arrangement is mapped from it).
    pub win: (f32, f32),
    /// The Right-click menu page: a switch was flipped since the page was opened ("Saved. ..." under the description).
    pub menu_dirty: bool,
    /// The extension that was just shown again, and when: its line of the picture is lit for a moment.
    pub menu_new: Option<(String, u64)>,
}

const REFRESH_MS: u64 = 4000;
const FOLLOW_MS: u64 = 1500;
const CONNECT_MS: u64 = 30_000;

pub fn style_search() -> FieldStyle {
    FieldStyle { font: crate::look::ui::BODY, icon: Some(crate::look::SEARCH), clear: true, bare: false, radius: 9.0, pad: 10.0 }
}

impl Settings {
    /// A window on page `start`, with what the system says now.
    #[must_use]
    pub fn new(start: usize) -> Self {
        let mut s = Self {
            page: start.min(PAGES - 1),
            pg: Page { title: String::new(), groups: Vec::new() },
            hist: Vec::new(),
            q: TextField::new(),
            aq: TextField::new(),
            found: Vec::new(),
            index: None,
            scroll: Scroll::default(),
            side_scroll: Scroll::default(),
            flash: None,
            reveal: None,
            open: None,
            armed: None,
            fields: Fields::new(),
            field_err: String::new(),
            field_err_key: String::new(),
            connecting: None,
            pair: None,
            pair_note: None,
            pair_seq: 0,
            pair_seen: 0,
            cleaning: false,
            syncing: false,
            confirm: None,
            arr: None,
            mons: Vec::new(),
            sel_mon: 0,
            wu_badge: 0,
            demo_identify: false,
            arr_box: None,
            hold: None,
            anchors: Vec::new(),
            first_select: None,
            tracks: Vec::new(),
            flat: Vec::new(),
            flat_base: Vec::new(),
            pick: None,
            hwnd: 0,
            ticks: 0,
            sig: String::new(),
            next_refresh: anim::now_ms() + REFRESH_MS,
            follow: None,
            give_up: None,
            tick_at: None,
            demo_clicks: Vec::new(),
            rd: None,
            wu_chip: None,
            wall_pics: Vec::new(),
            wallpaper_picker: None,
            win: (1000.0, 720.0),
            menu_dirty: false,
            menu_new: None,
        };
        s.read_page();
        s
    }

    /// Starts with `q` in the Apps (or Default apps) page's own search box, as when it was typed there.
    pub fn search_apps(&mut self, q: &str) {
        if q.trim().is_empty() || ![crate::APPS_PAGE, crate::MENU_PAGE, crate::DEFAULTS_PAGE].contains(&self.page) {
            return;
        }
        self.aq.set_text(q);
        self.edited_apps_text();
    }

    /// Reads the page on show again.
    fn read_page(&mut self) {
        self.pg = page(self.page);
        if self.page == 0 {
            self.mons = os().display_layout();
            self.sel_mon = os().display_selected();
        }
        let (wu, extra) = (os().wu_state(), os().wu_extra());
        self.wu_badge = if wu.phase == crate::wu::Phase::Idle { wu.found.as_ref().map_or(0, |f| f.iter().filter(|u| !u.optional).count()) + usize::from(extra.restart || wu.failed.is_some()) } else { 0 };
        self.sig = format!("{}|{}", page_sig(&self.pg), self.wu_badge);
    }

    /// Opens page `i` (the pages that change by themselves are read fresh; what a page needs started starts now).
    pub fn goto(&mut self, i: usize, push: bool) {
        let i = i.min(PAGES - 1);
        if push && i != self.page {
            self.hist.push(self.page);
            if self.hist.len() > 20 {
                self.hist.remove(0);
            }
        }
        (self.open, self.armed, self.field_err) = (None, None, String::new());
        if i != self.page {
            // the page's own search box starts empty (the Apps, Right-click menu and Default apps pages share it)
            (self.menu_dirty, self.menu_new) = (false, None);
            self.aq.set_text("");
            crate::set_app_query("");
            more::set_ext_query("");
        }
        self.fields.wipe_wifi();
        self.page = i;
        self.scroll = Scroll::default();
        if i == APPS_PAGE {
            forget_programs(); // the programs are read again
        }
        self.enter(i);
        self.read_page();
    }

    /// What a page needs started when it opens: a Wi-Fi scan, the Bluetooth lists, the size of the temporary files.
    fn enter(&self, i: usize) {
        let o = os();
        match i {
            NET_PAGE => o.wifi_scan(),
            crate::PERSONAL_PAGE => o.wall_prepare(ping()),
            BT_PAGE => o.bt_refresh(ping()),
            POWER_PAGE if !o.temp_measured() => o.temp_measure(ping()),
            _ => {}
        }
    }

    /// The page is read again (a worker finished, a setting changed): a frame is asked for when something on it moved.
    pub fn refresh(&mut self, cx: &mut Cx) {
        if self.pick.is_some() || self.hold.is_some() || self.arr.is_some() || self.confirm.is_some() {
            return; // not while a list is open or something is being dragged
        }
        let before = std::mem::take(&mut self.sig);
        self.read_page();
        if self.sig != before {
            cx.invalidate();
        }
        // what the page shows of a search is looked up again with it
        if !self.q.text.trim().is_empty() {
            self.index = None;
            self.run_search();
        }
    }

    fn run_search(&mut self) {
        if self.q.text.trim().is_empty() {
            (self.found, self.index) = (Vec::new(), None);
            return;
        }
        let index = self.index.get_or_insert_with(pages);
        self.found = search::search(index, &self.q.text);
    }

    // -----------------------------------------------------------------------------------------------------------------
    // timers: one one-shot timer of the host, asked for the nearest of the deadlines

    fn schedule(&mut self, cx: &mut Cx) {
        let now = anim::now_ms();
        let pair = self.pair.as_ref().and_then(Dialog::due);
        let picker = self.wallpaper_picker.as_ref().filter(|p| p.loading()).map(|_| now + 50);
        let next = [Some(self.next_refresh), self.follow, self.give_up, self.tick_at, pair, picker].into_iter().flatten().min();
        if let Some(t) = next {
            cx.wake_in(t.saturating_sub(now).clamp(1, u64::from(u32::MAX)) as u32);
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // what a worker said

    /// An error under the fields of the line `key`.
    fn fail(&mut self, key: &str, msg: impl Into<String>) {
        self.field_err = msg.into();
        self.field_err_key = key.to_string();
    }

    fn open_key(&self) -> String {
        self.open.clone().unwrap_or_default()
    }

    fn say(&mut self, text: impl Into<String>, cx: &mut Cx) {
        cx.toast(text, None);
    }

    fn start_wait(&mut self, ssid: String, profile: String, new: bool, cx: &mut Cx) {
        self.connecting = Some((ssid, profile, new));
        self.give_up = Some(anim::now_ms() + CONNECT_MS);
        self.follow = Some(anim::now_ms() + FOLLOW_MS); // look again soon: the list changes as the connection goes
        cx.invalidate();
    }

    // -----------------------------------------------------------------------------------------------------------------
    // the countdown of a display change

    fn begin_confirm(&mut self, op: Op, cx: &mut Cx) {
        let what = match op {
            Op::Res => tf!("Разрешение: {}", "Resolution: {}", crate::res_text().replace(" x ", " \u{d7} ")),
            Op::Hz => tf!("Частота обновления: {}", "Refresh rate: {}", crate::hz_text()),
            Op::Orient => tf!("Ориентация: {}", "Orientation: {}", crate::orient_text()),
            _ => tf!("Экраны: {}", "Displays: {}", crate::topo_text()),
        };
        self.confirm = Some(Confirm { left: CONFIRM_SECS, what, since: anim::now_ms() });
        self.tick_at = Some(anim::now_ms() + 1000);
        cx.invalidate();
    }

    /// Ends the confirmation: `keep` saves the mode, otherwise the saved one comes back.
    pub fn end_confirm(&mut self, keep: bool, cx: &mut Cx) {
        if self.confirm.take().is_none() {
            return;
        }
        self.tick_at = None;
        finish_confirm(keep);
        self.read_page();
        if keep {
            self.say(t!("Настройки экрана сохранены", "Display settings kept"), cx);
        } else {
            self.say(t!("Вернули прежние настройки экрана", "Went back to the previous display settings"), cx);
        }
        cx.invalidate();
    }

    // -----------------------------------------------------------------------------------------------------------------
    // choosing

    /// Applies entry `i` of `choices(op)` and does what the window must after it.
    pub fn pick_value(&mut self, op: Op, i: usize, cx: &mut Cx) {
        // Native association manager: use the per-user fallback or an approved sign-in policy.
        if let Some(a) = crate::def_assoc(op) {
            os().assoc_pick(&a, i, self.hwnd, note());
            self.say("Checking the selected association...", cx);
            self.read_page();
            cx.invalidate();
            return;
        }
        match choose(op, i) {
            Done::Nothing => {}
            Done::Confirm => self.begin_confirm(op, cx),
            Done::Lang(written) => {
                let m = crate::lang_note(written);
                self.say(m, cx);
            }
            Done::Denied => self.say(denied(), cx),
        }
        self.read_page();
        cx.invalidate();
    }

    /// What a click on a switch or a button that is not a list does.
    pub fn do_op(&mut self, op: Op, cx: &mut Cx) {
        let o = os();
        match op {
            Op::Mute => o.audio_set_mute(false, !o.audio_muted(false).unwrap_or(false)),
            Op::MicMute => o.audio_set_mute(true, !o.audio_muted(true).unwrap_or(false)),
            Op::Primary => drop(o.display_make_primary()),
            Op::Hdr => {
                if let Some(on) = o.display_hdr() {
                    o.display_set_hdr(!on);
                }
            }
            Op::Bt => {
                if let Some(on) = o.bt_state().bt {
                    o.bt_set_bluetooth(!on, ping());
                }
            }
            Op::Air => {
                if let Some(on) = o.bt_state().air {
                    o.bt_set_airplane(!on, ping());
                }
            }
            Op::Radio => {
                o.wifi_set_radio(!crate::RADIO.get().is_some_and(|r| r.0));
                self.follow = Some(anim::now_ms() + FOLLOW_MS);
            }
            Op::Night => self.pick_value(Op::Night, if o.night_kelvin() == 0 { 1 } else { 0 }, cx),
            _ => {}
        }
        self.read_page();
        cx.invalidate();
    }

    /// A switch of a registry value.
    fn flip(&mut self, key: &'static str, name: &'static str, to: u32, cx: &mut Cx) {
        let o = os();
        if o.reg_set_dword(key, name, to) {
            if key == PERSONALIZE {
                o.announce_theme();
            } else if key == crate::ext::INET {
                o.proxy_changed();
            }
        }
        self.read_page();
        cx.invalidate();
    }

    /// A second click confirms what the first armed.
    fn once_more(&mut self, key: &str) -> bool {
        let again = self.armed.as_deref() == Some(key);
        self.armed = if again { None } else { Some(key.to_string()) };
        again
    }

    /// What a click on a button of a line does.
    pub fn run_cmd(&mut self, key: &str, label: &str, cmd: Cmd, cx: &mut Cx) {
        let o = os();
        match cmd {
            // destructive ones need a second click on the same row
            Cmd::Uninstall(p) => {
                if self.once_more(key) {
                    let m = if o.uninstall(&p) { tf!("Запущено удаление «{}»", "Uninstalling \"{}\"", ja: "「{}」をアンインストールしています", pt: "Desinstalando \"{}\"", zh: "正在卸载“{}”", label) } else { tf!("Не удалось запустить удаление «{}»", "Could not start uninstalling \"{}\"", ja: "「{}」のアンインストールを開始できませんでした", pt: "Não foi possível iniciar a desinstalação de \"{}\"", zh: "无法开始卸载“{}”", label) };
                    self.say(m, cx);
                }
            }
            Cmd::BtUnpair(id) => {
                if self.once_more(key) {
                    o.bt_unpair(id, ping());
                    self.open = None;
                }
            }
            c => {
                self.armed = None;
                match c {
                    Cmd::Vpn(v) => {
                        if v.on {
                            o.vpn_hang_up(v.name.clone(), note());
                        } else {
                            self.say(tf!("Подключение к «{}»…", "Connecting to \"{}\"…", ja: "「{}」に接続中…", pt: "Conectando a \"{}\"…", zh: "正在连接“{}”…", v.name), cx);
                            o.vpn_dial(v.name.clone(), v.pbk.clone(), note());
                        }
                    }
                    Cmd::CleanTemp => {
                        self.cleaning = true;
                        o.temp_clean(note());
                    }
                    Cmd::Wallpaper => self.begin_wallpaper_picker(cx),
                    Cmd::EmptyBin => {
                        if o.bin_empty(self.hwnd) {
                            self.say(t!("Корзина очищена", "Recycle Bin emptied", ja: "ごみ箱を空にしました", pt: "Lixeira esvaziada", zh: "回收站已清空"), cx);
                        }
                    }
                    Cmd::BtPair(id) => {
                        if self.pair_note.as_ref().is_some_and(|(n, l)| *n == id && *l == Left::Unsupported) {
                            o.open_link("ms-settings:bluetooth"); // a device that wants a password: Windows' own settings ask for it
                        } else {
                            self.pair_start(id, label.to_string(), cx);
                        }
                    }
                    Cmd::BtScan => {
                        if self.pair.is_some() {
                            return; // one thing at a time: the search starts again once the pairing is over
                        }
                        self.pair_note = None;
                        o.bt_scan(ping());
                    }
                    Cmd::WuUninstall => o.open_link("shell:::{d450a8a1-9568-45c7-9c0e-b4f9fb4537bd}"),
                    Cmd::WuAdvanced => o.open_link("ms-settings:windowsupdate-options"),
                    // opens Windows' own exclusions page; nothing is added or changed here, the user adds it there themselves
                    Cmd::DefenderExclusions => o.open_link("windowsdefender://threatsettings"),
                    Cmd::WinrustExclusion(add) => {
                        let msg = if crate::sysx::winrust_exclusion(add) {
                            t!("Подтвердите запрос Windows: окно закроется само", "Confirm Windows' prompt: the window closes by itself")
                        } else {
                            t!("debloat.exe не найден: используйте страницу Windows выше", "debloat.exe was not found: use Windows' own page above")
                        };
                        self.say(msg, cx);
                    }
                    Cmd::NotifyMode(id, mode) => {
                        if !o.notify_set(&id, mode) {
                            self.say(denied(), cx);
                        }
                    }
                    Cmd::PrivGo(cap) => {
                        more::set_pv_tab(cap);
                        self.reveal = Some("pvtab".into());
                    }
                    Cmd::QuickScan => o.quick_scan(ping()),
                    Cmd::OpenSecurity => o.open_security(),
                    Cmd::Fonts => if !o.fonts(){self.say("Could not open the Font viewer.",cx);},
                    Cmd::Administration => if !o.administration(){self.say("Could not open Administration.",cx);},
                    Cmd::SyncTime => {
                        self.syncing = true;
                        o.time_sync(note());
                    }
                    Cmd::Rename => {
                        // unfolds the name field with the current name in it (or folds it)
                        let open = self.open.as_deref() == Some(key);
                        self.open = if open { None } else { Some(key.to_string()) };
                        self.field_err.clear();
                        if !open {
                            self.fields.pc.set_text(&o.computer_name());
                        }
                    }
                    Cmd::NotifyApp(_) | Cmd::Uninstall(_) | Cmd::BtUnpair(_) => {}
                }
            }
        }
        self.read_page();
        cx.invalidate();
    }

    /// The wallpaper browser uses the same in-window picker as PhotoView.
    /// The demo OS supplies an in-memory listing; no system setting changes
    /// before the user confirms a single valid picture.
    fn begin_wallpaper_picker(&mut self, cx: &mut Cx) {
        if self.page != PERSONAL_PAGE || self.wallpaper_picker.is_some() || self.confirm.is_some() || self.rd.is_some() || self.pair_shown() { return; }
        self.pick = None;
        self.wallpaper_picker = Some(os().wallpaper_picker(cx));
        self.schedule(cx);
        cx.invalidate();
    }

    pub(crate) fn finish_wallpaper_picker(&mut self, choice: WallpaperChoice, cx: &mut Cx) {
        if self.wallpaper_picker.take().is_none() { return; }
        let result = match choice {
            WallpaperChoice::Cancel => Ok(false),
            WallpaperChoice::System => os().wallpaper_pick(self.hwnd),
            WallpaperChoice::Open(paths) if paths.len() == 1 => {
                os().wallpaper_apply(&paths[0]).map(|_| true)
            }
            _ => Err(()),
        };
        match result {
            Ok(true) => {
                self.say(t!("Обои изменены", "Wallpaper changed", ja: "壁紙を変更しました", pt: "Plano de fundo alterado"), cx);
                self.read_page();
            }
            Ok(false) => {}
            Err(()) => self.say("Could not apply the selected wallpaper. Choose an existing supported image.", cx),
        }
        let n = self.pg.groups.iter().find_map(|g| if let crate::Extra::Walls(w) = &g.extra { Some(w.len()) } else { None }).unwrap_or(0);
        cx.focus(ID_WALL + n as Id);
        self.schedule(cx);
        cx.invalidate();
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Wi-Fi: what the unfolded line's buttons do

    /// Connect on the network `n` (a saved one, an open one, one with the password typed in the field).
    pub fn wifi_connect(&mut self, n: &wifi::Net, cx: &mut Cx) {
        let o = os();
        match (&n.profile, n.sec) {
            (Some(p), _) => {
                if o.wifi_connect(p, &n.iface) {
                    self.start_wait(n.ssid.clone(), p.clone(), false, cx);
                }
            }
            (None, Some(s)) if !s.needs_key() => drop(self.add_network(n, s, "", false, cx)),
            (None, Some(s)) => {
                let key = self.fields.pass.text.clone();
                self.add_network(n, s, &key, false, cx);
                wipe(key);
            }
            (None, None) if n.eap.is_some() => {
                let user = self.fields.user.text.trim().to_string();
                if user.is_empty() {
                    let k = self.open_key();
                    self.fail(&k, t!("Введите имя пользователя", "Enter the user name", ja: "ユーザー名を入力してください", pt: "Digite o nome de usuário", zh: "输入用户名"));
                    return;
                }
                let pass = self.fields.pass.text.clone();
                match o.wifi_add_eap_and_connect(&n.ssid, &n.raw, n.eap.unwrap_or("WPA2"), &user, &pass, false, Some(&n.iface)) {
                    Ok(profile) => {
                        self.fields.wipe_wifi();
                        self.field_err.clear();
                        self.start_wait(n.ssid.clone(), profile, true, cx);
                    }
                    Err(e) => {
                        let k = self.open_key();
                        self.fail(&k, e);
                    }
                }
                wipe(pass);
            }
            (None, None) => self.say(t!("Эта сеть входит сертификатом: такие сети не поддерживаются", "This network signs in with a certificate: not supported", ja: "このネットワークは証明書でサインインします: 非対応です", pt: "Esta rede entra com um certificado: sem suporte", zh: "此网络使用证书登录：不支持"), cx),
        }
        cx.invalidate();
    }

    /// A new network: saves its profile and connects, or says why not.
    fn add_network(&mut self, n: &wifi::Net, sec: wifi::Sec, key: &str, hidden: bool, cx: &mut Cx) -> bool {
        match os().wifi_add_and_connect(&n.ssid, &n.raw, sec, key, hidden, Some(&n.iface)) {
            Ok(p) => {
                self.fields.wipe_wifi();
                self.field_err.clear();
                self.start_wait(n.ssid.clone(), p, true, cx);
                true
            }
            Err(e) => {
                let k = self.open_key();
                self.fail(&k, e);
                false
            }
        }
    }

    /// "Other network…": the name leads to the connection; an empty password means an open network.
    fn connect_hidden(&mut self, cx: &mut Cx) {
        let s = self.fields.ssid.text.clone();
        if s.trim().is_empty() || s.len() > 32 {
            let k = self.open_key();
            self.fail(&k, t!("Имя сети: от 1 до 32 байт", "Network name: 1 to 32 bytes", ja: "ネットワーク名: 1 ～ 32 バイト", pt: "Nome da rede: de 1 a 32 bytes", zh: "网络名称：1 到 32 字节"));
            return;
        }
        // SAFETY: the interface id is a plain value; the zero one is what the profile code was always given for a hidden network.
        let n = wifi::Net { raw: s.as_bytes().to_vec(), ssid: s, quality: 0, connected: false, profile: None, sec: Some(wifi::Sec::Wpa2 { tkip: false }), eap: None, iface: unsafe { std::mem::zeroed() } };
        let key = self.fields.pass2.text.clone();
        let sec = if key.is_empty() { wifi::Sec::Open } else { n.sec.unwrap_or(wifi::Sec::Wpa2 { tkip: false }) };
        self.add_network(&n, sec, &key, true, cx);
        wipe(key);
        cx.invalidate();
    }

    fn wifi_disconnect(&mut self, iface: &windows_sys::core::GUID, cx: &mut Cx) {
        os().wifi_disconnect(iface);
        self.follow = Some(anim::now_ms() + FOLLOW_MS);
        self.open = None;
        cx.invalidate();
    }

    fn wifi_forget(&mut self, profile: &str, iface: &windows_sys::core::GUID, cx: &mut Cx) {
        os().wifi_forget(profile, Some(iface));
        self.follow = Some(anim::now_ms() + FOLLOW_MS);
        self.open = None;
        cx.invalidate();
    }

    /// Save in the Computer name line: a valid name (letters, digits, hyphens, up to 15) goes to Windows, which keeps it for the next start.
    fn save_rename(&mut self, cx: &mut Cx) {
        let name = self.fields.pc.text.trim().to_uppercase();
        if !more::valid_pc_name(&name) {
            self.fail("pcname", t!("Только буквы, цифры и дефисы, до 15 знаков, не только цифры, без дефиса в начале и в конце", "Use 1\u{2013}15 letters, digits or hyphens, not only digits, not starting or ending with a hyphen"));
            return;
        }
        match os().rename_pc(&name) {
            Ok(()) => {
                self.open = None;
                self.field_err.clear();
                self.read_page();
                self.say(tf!("Переименовано в {} · применится после перезагрузки", "Renamed to {} \u{b7} restart to apply", name), cx);
            }
            Err(e) => self.fail("pcname", e),
        }
        cx.invalidate();
    }

    /// Enter in a field of the proxy line: the address is saved when it is one.
    fn commit_proxy(&mut self, pac: bool, cx: &mut Cx) {
        let v = if pac { self.fields.pac.text.trim().to_string() } else { self.fields.proxy.text.trim().to_string() };
        let ok = if pac { crate::ext::valid_pac(&v) } else { crate::ext::valid_proxy(&v) };
        if ok {
            os().proxy_set(pac, &v);
            self.field_err.clear();
            self.read_page();
        } else {
            self.fail(if pac { "pac-addr" } else { "proxy-addr" }, t!("Неверный адрес", "Not a valid address", ja: "無効なアドレスです", pt: "Endereço inválido", zh: "地址无效"));
        }
        cx.invalidate();
    }

    // -----------------------------------------------------------------------------------------------------------------
    // lines

    /// The line behind a flat number of the last frame.
    #[must_use]
    pub fn line(&self, flat: usize) -> Option<&Line> {
        let &(g, r) = self.flat.get(flat)?;
        self.pg.groups.get(g)?.rows.get(r)
    }

    /// A button of Windows Update's status card.
    fn wu_act(&mut self, k: usize, cx: &mut Cx) {
        use crate::wupage::WuAct;
        let Some(act) = self.pg.groups.first().and_then(|g| if let crate::Extra::WuCard(w) = &g.extra { w.btns.get(k).map(|b| b.act) } else { None }) else { return };
        let o = os();
        match act {
            WuAct::Check => o.wu_check(ping()),
            WuAct::Cancel => o.wu_cancel(),
            WuAct::Install => {
                let st = o.wu_state();
                // after a failure the same updates are tried again; otherwise the ticked ones
                let ids: Vec<String> = if st.failed.is_some() { st.run.iter().map(|u| u.id.clone()).collect() } else { st.found.unwrap_or_default().iter().filter(|u| crate::wupage::selected(u)).map(|u| u.id.clone()).collect() };
                if ids.is_empty() {
                    self.say(t!("Выберите хотя бы одно обновление", "Pick at least one update"), cx);
                } else {
                    o.wu_install(ids, ping());
                }
            }
            WuAct::RestartDlg => self.rd = Some(o.restart_apps()),
            WuAct::Sched => crate::wupage::flip_chips(),
            WuAct::Unsched => {
                if o.wu_unschedule() {
                    self.say(t!("Запланированная перезагрузка отменена", "Scheduled restart cancelled"), cx);
                } else {
                    // `shutdown /a` failed: it may have run or been cancelled already, or it was refused; the page shows no schedule now
                    self.say(t!("Windows не подтвердила отмену перезагрузки", "Windows did not confirm that the restart was cancelled"), cx);
                }
            }
            WuAct::Details => crate::wupage::flip_details(),
        }
        self.read_page();
        cx.invalidate();
    }

    /// A chip of the restart row: tonight at 03:00, in an hour, or a list of times.
    fn wu_chip_click(&mut self, i: usize, cx: &mut Cx) {
        use crate::wu::Sched;
        let o = os();
        let sched = match i {
            0 => Sched::At(3, 0),
            1 => Sched::In(60),
            _ => {
                let items = crate::WU_TIMES.iter().enumerate().map(|(k, t)| MenuItem::new((*t).to_string()).value(k)).collect();
                self.pick = Some(Op::WuTime);
                cx.menu(TAG_PICK, items, self.wu_chip.unwrap_or_default());
                return;
            }
        };
        if o.wu_schedule(sched) {
            crate::wupage::set_chips(false);
            let at = o.wu_state().sched.unwrap_or_default();
            self.say(tf!("Перезагрузка запланирована на {}", "Restart scheduled for {}", at), cx);
        } else {
            self.say(t!("Windows не приняла перезагрузку по расписанию", "Windows did not take the scheduled restart"), cx);
        }
        self.read_page();
        cx.invalidate();
    }

    /// The group's action (the button at the right of its title).
    fn group_act(&mut self, g: usize, cx: &mut Cx) {
        let Some(what) = self.pg.groups.get(g).and_then(|g| g.act.as_ref()).map(|a| a.what.clone()) else { return };
        match what {
            GAct::WifiRefresh => os().wifi_scan(),
            GAct::WuSel(on) => {
                let found = os().wu_state().found.unwrap_or_default();
                crate::wupage::set_required(&found, on);
            }
            GAct::WuOpt => crate::wupage::flip_optional(),
            GAct::WuHist => crate::wupage::flip_history(),
            GAct::MenuShowAll => {
                let n = crate::menupage::show_all();
                (self.menu_dirty, self.menu_new) = (true, None);
                let m = if n == 1 {
                    t!("Расширение снова в меню", "1 extension is back in the menu", ja: "1 個の拡張機能がメニューに戻りました", pt: "1 extensão voltou ao menu", zh: "1 个扩展已回到菜单").to_string()
                } else {
                    tf!("Снова в меню: {}", "{} extensions are back in the menu", ja: "{} 個の拡張機能がメニューに戻りました", pt: "{} extensões voltaram ao menu", zh: "{} 个扩展已回到菜单", n)
                };
                self.say(m, cx);
            }
            GAct::Cmd(c) => self.run_cmd("", "", c, cx),
            GAct::Copy => {
                // every fact of the page: the name (its line holds the button), the values, the build
                let text = self
                    .pg
                    .groups
                    .iter()
                    .flat_map(|g| &g.rows)
                    .filter_map(|l| match &l.row {
                        Row::Info(a, b) => Some(format!("{a}: {b}")),
                        Row::Item(a, _, Cmd::Rename) => Some(format!("{a}: {}", l.sub)),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join(" \u{b7} ");
                cx.set_clipboard_text(text);
                self.say(t!("Сведения об устройстве скопированы", "Device details copied"), cx);
            }
        }
        self.read_page();
        cx.invalidate();
    }

    /// A right click on a line: a network that is saved or connected unfolds (its Disconnect and Forget are there), as the old menu offered.
    fn context(&mut self, flat: usize, part: Id) {
        if part != P_BODY {
            return;
        }
        if let Some(l) = self.line(flat)
            && matches!(&l.row, Row::Wifi(n, _) if n.profile.is_some() || n.connected)
        {
            self.open = Some(l.key.clone());
            self.field_err.clear();
        }
    }

    /// A click on a line (`part`: which of its items).
    fn click_line(&mut self, flat: usize, part: Id, cx: &mut Cx) {
        let Some(&(g, r)) = self.flat.get(flat) else { return };
        let Some(line) = self.pg.groups.get(g).and_then(|g| g.rows.get(r)) else { return };
        let (key, label) = (line.key.clone(), line.row.label().to_string());
        // what the line does, decided on an immutable look so that the state can then change
        enum Do {
            Nothing,
            Toggle,
            Pick(Op),
            Choose(Op, usize),
            Op(Op),
            Flip(&'static str, &'static str, u32),
            Cmd(Cmd),
            Flag(more::Flag),
            RenameSave,
            RenameCancel,
            WifiConnect(wifi::Net),
            Adapter(String),
            Forget(String, windows_sys::core::GUID),
            Disconnect(windows_sys::core::GUID),
            Hidden,
            WuToggle(String, bool),
            WuKb(String),
            Ext(String, bool, crate::menu::Lock),
        }
        let seg = (P_SEG..P_SEG + 8).contains(&part);
        let act = match (&line.row, part) {
            (Row::Toggle { .. }, P_CTL) if line.dis => Do::Nothing,
            (Row::Toggle { key, name, on_when, .. }, P_CTL) => Do::Flip(key, name, if line.on == Some(true) { 1 - on_when } else { *on_when }),
            (Row::Switch(_, _, op), P_CTL) if line.on.is_some() => Do::Op(*op),
            (Row::Cycle(_, _, Op::Primary), P_CTL) => Do::Op(Op::Primary),
            (Row::Flag(_, f), P_CTL) if line.on.is_some() && !line.dis => Do::Flag(f.clone()),
            (Row::Cycle(_, _, op), p) if seg && (matches!(op, Op::Topology | Op::Plan) || is_seg(*op)) => Do::Choose(*op, (p - P_SEG) as usize),
            (Row::Cycle(_, _, Op::Hidden), P_BODY) => Do::Toggle,
            (Row::Cycle(_, _, Op::Hidden), P_ACT) => Do::Hidden,
            (Row::Cycle(_, _, op), P_CTL) if listed(*op) && !matches!(op, Op::Night | Op::Topology) => Do::Pick(*op),
            (Row::Slider(..), P_MUTE) => line.mute.map_or(Do::Nothing, |(op, _)| Do::Op(op)),
            (Row::Item(_, _, Cmd::BtUnpair(_) | Cmd::NotifyApp(_)), P_BODY) => Do::Toggle,
            (Row::Item(_, _, Cmd::NotifyApp(id)), p) if p >= P_ACT => Do::Cmd(Cmd::NotifyMode(id.clone(), (p - P_ACT) as usize)),
            (Row::Item(_, _, cmd @ (Cmd::PrivGo(_) | Cmd::Administration | Cmd::Fonts | Cmd::OpenSecurity)), P_BODY) => Do::Cmd(cmd.clone()),
            (Row::Item(_, _, cmd @ Cmd::BtUnpair(_)), P_ACT) => Do::Cmd(cmd.clone()),
            (Row::Upd(u), P_BODY) if matches!(u.mode, crate::wupage::UMode::Pick(_)) => Do::WuToggle(u.upd.id.clone(), !crate::wupage::selected(&u.upd)),
            (Row::Upd(u), P_CTL) if !u.upd.kb.is_empty() => Do::WuKb(u.upd.kb.clone()),
            (Row::Item(_, _, cmd @ (Cmd::WuUninstall | Cmd::WuAdvanced | Cmd::DefenderExclusions | Cmd::WinrustExclusion(_))), P_BODY) => Do::Cmd(cmd.clone()),
            (Row::Item(_, _, Cmd::SyncTime), P_CTL) if self.syncing => Do::Nothing,
            (Row::Item(_, _, Cmd::Rename), P_ACT) => Do::RenameSave,
            (Row::Item(_, _, Cmd::Rename), p) if p == P_ACT + 1 => Do::RenameCancel,
            (Row::Item(_, _, cmd), P_CTL) if !line.busy && !(matches!(cmd, Cmd::BtPair(_)) && self.pair.is_some()) => Do::Cmd(cmd.clone()),
            (Row::Ext(_, id, lock), P_BODY | P_CTL) => Do::Ext(id.clone(), line.on == Some(true), *lock),
            (Row::Adapter(a, _), P_BODY) => Do::Adapter(a.name.clone()),
            (Row::Wifi(..), P_BODY) => Do::Toggle,
            (Row::Wifi(n, _), P_ACT) if n.connected => Do::Disconnect(n.iface),
            (Row::Wifi(n, _), P_ACT) => Do::WifiConnect(n.clone()),
            (Row::Wifi(n, _), p) if p == P_ACT + 1 => n.profile.clone().map_or(Do::Nothing, |p| Do::Forget(p, n.iface)),
            _ => Do::Nothing,
        };
        match act {
            Do::Nothing => {}
            Do::Toggle => {
                self.field_err.clear();
                self.armed = None;
                self.fields.wipe_wifi();
                self.open = if self.open.as_deref() == Some(key.as_str()) { None } else { Some(key) };
            }
            Do::Pick(op) => {
                if let Some((names, cur)) = choices(op) {
                    let items = names.iter().enumerate().map(|(i, n)| MenuItem::new(n.clone()).radio(cur == Some(i)).value(i)).collect();
                    let at = self.anchors.iter().find(|(n, _)| *n == flat).map_or(Rect::default(), |a| a.1);
                    self.pick = Some(op);
                    cx.menu(TAG_PICK, items, at);
                }
            }
            Do::Choose(op, i) => self.pick_value(op, i, cx),
            Do::Op(op) => self.do_op(op, cx),
            Do::Flip(k, n, v) => self.flip(k, n, v, cx),
            Do::RenameSave => self.save_rename(cx),
            Do::RenameCancel => {
                self.open = None;
                self.field_err.clear();
            }
            Do::Flag(f) => {
                let on = os().flag(&f).unwrap_or(false);
                if !os().flag_set(&f, !on) {
                    self.say(denied(), cx);
                }
                self.read_page();
            }
            Do::Cmd(c) => self.run_cmd(&key, &label, c, cx),
            Do::WifiConnect(n) => self.wifi_connect(&n, cx),
            Do::Adapter(name) => {
                toggle_adapter(&name);
                self.read_page();
            }
            Do::Forget(p, iface) => self.wifi_forget(&p, &iface, cx),
            Do::Disconnect(iface) => self.wifi_disconnect(&iface, cx),
            Do::Hidden => self.connect_hidden(cx),
            Do::WuToggle(id, on) => {
                crate::wupage::toggle(&id, on);
                self.read_page();
            }
            Do::Ext(id, on, lock) => {
                if lock != crate::menu::Lock::Free {
                    self.say(crate::menupage::lock_text(lock), cx);
                } else if os().menu_set(&id, !on) {
                    self.menu_dirty = true;
                    self.menu_new = (!on).then(|| (id, anim::now_ms()));
                } else {
                    self.say(denied(), cx);
                }
                self.read_page();
            }
            Do::WuKb(kb) => os().open_link(&format!("https://support.microsoft.com/help/{}", kb.trim_start_matches("KB"))),
        }
        cx.invalidate();
    }

    /// The row of a slider (flat number) was pressed or dragged at x (DIPs): the track is `l..r`.
    pub fn set_slider(&mut self, flat: usize, x: f32, l: f32, r: f32, cx: &mut Cx) {
        let Some(line) = self.line(flat) else { return };
        let v = slider_value(x.round() as i32, l.round() as i32, r.round() as i32);
        match &line.row {
            Row::Slider(_, src) => {
                let src = *src;
                os().audio_set_volume(src, v);
                self.hold = Some(Hold::Volume(src));
                self.set_vol_cache(flat, v);
            }
            Row::Gauge(_, g) => {
                let g = *g;
                os().gauge_set(g, v);
                self.hold = Some(Hold::Gauge);
                if let Some(&(gi, r)) = self.flat.get(flat)
                    && let Some(l) = self.pg.groups.get_mut(gi).and_then(|g| g.rows.get_mut(r))
                {
                    l.vol = os().gauge(g);
                    l.sub = more::gauge_text(g, l.vol);
                }
            }
            Row::Cycle(_, _, Op::Night) => {
                // four steps from Low to Maximum
                let i = 1 + (v * 3.0).round() as usize;
                if os().night_kelvin() != crate::ext::NIGHT_STEPS[i] {
                    self.pick_value(Op::Night, i, cx);
                }
                self.hold = Some(Hold::Night);
            }
            _ => {}
        }
        cx.invalidate();
    }

    fn set_vol_cache(&mut self, flat: usize, v: f32) {
        if let Some(&(g, r)) = self.flat.get(flat)
            && let Some(l) = self.pg.groups.get_mut(g).and_then(|g| g.rows.get_mut(r))
        {
            l.vol = Some(v);
            l.mute = l.mute.map(|(op, _)| (op, false));
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // the search

    fn open_hit(&mut self, page: usize, key: Option<String>, cx: &mut Cx) {
        self.q.set_text("");
        self.run_search();
        self.goto(page, true);
        if let Some(k) = key {
            self.flash = Some((k.clone(), anim::now_ms()));
            self.reveal = Some(k);
        }
        cx.invalidate();
    }

    fn edited_query(&mut self, cx: &mut Cx) {
        self.pick = None;
        self.run_search();
        self.scroll = Scroll::default();
        cx.invalidate();
    }

    /// The Apps page's own search box changed: the list is built again with it.
    fn edited_apps(&mut self, cx: &mut Cx) {
        self.edited_apps_text();
        cx.invalidate();
    }

    fn edited_apps_text(&mut self) {
        crate::set_app_query(&self.aq.text);
        more::set_ext_query(&self.aq.text);
        self.armed = None;
        self.scroll = Scroll::default();
        self.read_page();
    }

    /// The first hit's line, as Enter in the search box opens it.
    fn first_hit(&self) -> Option<(usize, Option<String>)> {
        self.found.first().and_then(|f| f.hits.first()).map(|h| (h.page, h.key.clone()))
    }

    fn go_back(&mut self, cx: &mut Cx) {
        if let Some(p) = self.hist.pop() {
            self.q.set_text("");
            self.run_search();
            self.goto(p, false);
            cx.invalidate();
        }
    }
}

/// What the toast says when Windows did not take a change.
fn denied() -> String {
    t!("Windows не приняла изменение: возможно, нужны права администратора", "Windows did not take that change \u{b7} it may need administrator rights").into()
}

/// The copy of a network (`wifi::Net` is Clone; this keeps the call sites short).
fn clone_net(n: &wifi::Net) -> wifi::Net {
    n.clone()
}

/// A password that was in a string is overwritten before the string goes.
fn wipe(mut s: String) {
    // SAFETY: zero bytes are valid UTF-8.
    unsafe { s.as_bytes_mut().fill(0) };
}

/// A signature of what a page shows, to tell whether reading it again changed anything.
#[must_use]
pub fn page_sig(pg: &Page) -> String {
    use std::fmt::Write;
    let mut s = String::new();
    for g in &pg.groups {
        let _ = write!(s, "[{}|{}|{}|{}", g.title, g.note, g.radar, g.empty);
        if let Some(a) = &g.act {
            let _ = write!(s, "|{}{}", a.label, a.busy);
        }
        match &g.extra {
            crate::Extra::Hero(h) => {
                let _ = write!(s, "|{}{}{:?}", h.title, h.sub, h.tone);
            }
            crate::Extra::Battery(b) => {
                let _ = write!(s, "|{b:?}");
            }
            crate::Extra::Drives(d) => {
                for d in d {
                    let _ = write!(s, "|{}{}{:?}", d.name, d.txt, d.parts.iter().map(|p| p.2.as_str()).collect::<Vec<_>>());
                }
            }
            crate::Extra::Walls(w) => {
                let _ = write!(s, "|{}", w.iter().map(|w| format!("{}{}", w.label, w.on)).collect::<String>());
            }
            crate::Extra::Menu(m) => {
                let _ = write!(s, "|{}{:?}{}", m.title, m.tab, m.items.iter().map(|i| format!("{}{}", i.label, i.on)).collect::<String>());
            }
            _ => {}
        }
        for l in &g.rows {
            let _ = write!(s, "{{{}|{}|{}|{:?}|{:?}|{}|{:?}|{}|{:?}|{:?}|{}", l.key, l.sub, l.val, l.on, l.vol, l.busy, l.bars, l.row.label(), l.cur, l.badge, l.dis);
            if let Row::Adapter(a, open) = &l.row {
                let _ = write!(s, "|{}{open}", a.summary());
            }
            s.push('}');
        }
        s.push(']');
    }
    s
}

/// The host's options for this window (the design's 1000 x 720).
#[must_use]
pub fn options() -> Options {
    Options { class: "WinRustSettings", size: (1000.0, 720.0), icon: 1, place_file: place_path("rust-settings") }
}

/// A normal start: the real system, on page `start`.
pub fn run(start: usize, query: &str) {
    os().init();
    let mut app = Settings::new(start);
    app.search_apps(query);
    let code = run_window(Box::new(app), options());
    quit(code as u32);
}
