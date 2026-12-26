#![windows_subsystem = "windows"]
// rust-settings [page]   A small Settings window that does not need Explorer or the Store Settings app, in the Obsidian design.
// Pages: Display (resolution, refresh rate, scale, orientation, HDR, night light, arrangement of several displays by dragging), Sound (output/input
// device, volume, mute, volume per app), Power & storage (battery, power plan, drives, disk cleanup), Network (adapters, Wi-Fi on every adapter:
// radio, connect with a password or 802.1X user name/password, hidden networks, disconnect/forget; VPN; proxy), Bluetooth (radio,
// airplane mode, paired and nearby devices), Apps (installed programs, uninstall), Right-click menu (the extensions programs add to it: a
// switch hides one for this user), Notifications (the master switch, Do not disturb, how long a
// pop-up stays, a sound, how each app notifies), Windows Update (check, install), Personalization, Privacy & security (who uses the camera,
// microphone and location, what Windows Security says, a quick scan, what each app may use), Keyboard & mouse (layouts, the key that switches
// them, key repeat, pointer speed and precision, the main button, the wheel), Date & time (12/24 hours, date format, first day of the week,
// time zone, the time service), About. Not here, because Windows has no way to set them from a program: the design's Default apps page
// (Windows protects the choice of each file type), its Shortcuts page (WinRust's hotkeys are fixed in the bar), the automatic Do-not-disturb
// rules, adding and removing keyboard layouts, the touchpad, the clock's seconds and date on the bar, the screen-recording switches.
// `page` is a name or an ms-settings: address; anything unknown opens the first page. Ctrl+Up/Down change the page, Ctrl+F searches.
// A new resolution or refresh rate is temporary until confirmed: Enter keeps it, Esc or 15 s without a key goes back.
// Safety: only documented Win32/WinRT calls (the one undocumented piece is the default-device switch of the sound panel, see audio.rs);
// written are the HKCU values in `pages()`, the proxy values, the display mode and layout, the audio volume/mute/default device,
// Wi-Fi profiles through the WLAN API (a password typed here goes only into the profile Windows stores), the night-light setting; for the
// Right-click menu page: values of `HKCU\...\Shell Extensions\Blocked` with the data "WinRust" (menu.rs); for the
// new pages (sysx.rs): the notification and consent-store values of `HKCU`, the keyboard, mouse and international values, the bar's own
// dnd.txt, and with administrator rights the time service's type and the PC-wide permission; `tzutil /s`, `w32tm /resync` and Defender's
// `MpCmdRun -Scan -ScanType 1` are started with fixed arguments; About's "Update automatically" runs WinRust's installer with
// `autoupdate on|off` and administrator rights (Windows asks) and shows what the installer's value says afterwards;
// started: a program's own uninstaller after a second click, and this exe again for the night-light filter. No shell, no strings run as commands.
// Display: resolution, refresh rate, scale (undocumented DisplayConfig type -4, the one Windows' Settings uses), orientation, HDR.
// Several displays: pick the display the rows act on, extend/duplicate/one screen only (confirmed like a resolution), make main.
// shortcut: night light is a colour filter of our own (a gamma ramp kept by a helper process), not Windows' schedule-driven one (an undocumented per-build blob).
//
// rust-settings --render <png> state=<name> [light] [scale=1.5] [w=1080 h=800]   a state of the design as a picture (no window, demo data)
// rust-settings --render-all <dir>                                                  every state, dark and light, scale 1 and 1.5
// rust-settings --bench [open|hover|menu|type|scroll|resize|rest]                   what the window costs (off the screen, demo data)
// rust-settings --selftest window | widgets | memory | identify                     the host and the Identify windows (off the screen, demo data)
// None of those touches a setting of the machine: they run on `demo::Demo` (see os.rs).
#[macro_use]
extern crate winrust_common;
mod app;
mod audio;
mod bt;
mod demo;
mod display;
mod draw;
mod ext;
mod identify;
mod look;
mod menu;
mod menupage;
mod more;
mod net;
mod os;
mod page_rows;
mod picker_override;
mod pair;
mod power;
mod search;
mod sys;
mod sysx;
mod system_properties;
mod system_configuration;
mod directx_diagnostics;
mod admin_monitor;
mod admin_ops;
mod administration;
mod fonts;
mod wall;
mod wifi;
mod wu;
mod wupage;
#[cfg(test)]
mod tests;

use os::os;
use page_rows::*;

pub const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
pub const STORAGE_SENSE: &str = r"Software\Microsoft\Windows\CurrentVersion\StorageSense\Parameters\StoragePolicy";
pub const NT: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";

/// What a line of a page is, and so what a click on it does.
pub enum Row {
    /// On when the DWORD equals `on_when`; a missing value counts as `default`.
    Toggle { label: String, key: &'static str, name: &'static str, on_when: u32, default: u32 },
    Info(String, String),
    /// A click does `Op`; the value shown was read when the page was built.
    Cycle(String, fn() -> String, Op),
    /// The volume of the speakers, the microphone or one app.
    Slider(String, audio::Src),
    /// A row that does `Cmd` on a click; the value is shown dim on the right.
    Item(String, String, Cmd),
    /// A network adapter; a click shows or hides its details when `bool` is set.
    Adapter(net::Adapter, bool),
    /// A switch whose state is read when the page is built (None: no such device, drawn disabled); a click does `Op`.
    Switch(String, fn() -> Option<bool>, Op),
    /// A visible Wi-Fi network and its status text: a click opens it (the password goes there), Connect connects.
    Wifi(wifi::Net, String),
    /// One update of the Windows Update page (a checkbox, its words, a state).
    Upd(Box<wupage::UpdRow>),
    /// A slider of a number the system keeps as a step of a scale (key repeat, pointer speed); the line's `vol` is 0..=1.
    Gauge(String, more::Gauge),
    /// A switch of a yes/no that is not one DWORD of `HKCU` (Do not disturb, a permission, pointer precision); a click flips it.
    Flag(String, more::Flag),
    /// An extension of the right-click menu (its name, its CLSID, who decides): a click on the line or its switch hides or shows it.
    Ext(String, String, menu::Lock),
}

impl Row {
    #[must_use]
    pub fn label(&self) -> &str {
        match self {
            Row::Toggle { label, .. } | Row::Info(label, _) | Row::Cycle(label, ..) | Row::Slider(label, _) | Row::Item(label, ..) | Row::Switch(label, ..) | Row::Gauge(label, _) | Row::Flag(label, _) | Row::Ext(label, ..) => label,
            Row::Upd(u) => &u.upd.title,
            Row::Adapter(a, _) => &a.name,
            Row::Wifi(n, _) => &n.ssid,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Op {
    Res,
    Hz,
    Mute,
    MicMute,
    Orient,
    Scale,
    Hdr,
    Monitor,  // which display the rows below act on
    Topology, // extend / duplicate / one screen only
    Primary,  // make the selected display the main one
    Screen,
    Sleep,
    Plan,
    Radio,  // Wi-Fi on/off
    Hidden, // the hidden network's name and password
    OutDev, // playback device
    InDev,  // recording device
    Night,  // night-light strength
    Proxy,  // the proxy address
    Pac,    // the proxy script address
    Bt,     // Bluetooth radio
    Air,    // airplane mode
    UiLang, // the language of every WinRust program
    /// A value of the new pages picked from a list (more.rs `Opt`).
    Opt(more::Opt),
    /// The tab of the Privacy page's App access list.
    PvTab,
    /// The default app of a kind of file or link (the Default apps page).
    Def(more::DefKind),
    /// The default app of the file type typed in that page's box.
    DefExt,
    /// The time of a restart picked from the list of the chips.
    WuTime,
    /// The accent colour of every WinRust program (the swatches of Personalization).
    Accent,
    /// How the Apps page orders its programs (name, size, install date).
    AppSort,
    /// The Keyboard page's "Try it" field: nothing to do, the field is only there to hold keys down in.
    Try,
}

/// The languages the drop-down offers, in the order it shows them.
pub const LANGS: [winrust_common::Lang; 5] = [winrust_common::Lang::En, winrust_common::Lang::Ru, winrust_common::Lang::Ja, winrust_common::Lang::Pt, winrust_common::Lang::Zh];

fn lang_text() -> String {
    lang!().name().to_string()
}

#[derive(Clone)]
pub enum Cmd {
    Vpn(ext::Vpn),
    CleanTemp,
    EmptyBin,
    /// A program's own uninstaller (with where its entry came from: a per-user one never runs elevated).
    Uninstall(Box<ext::App>),
    BtPair(String),
    BtUnpair(String),
    BtScan,
    Wallpaper,
    /// The video wallpaper's file: a click opens the file dialog.
    VideoFile,
    /// The video wallpaper's trimmer and preview window.
    VideoTrim,
    /// A notifying app of the Notifications page: a click unfolds its three ways.
    NotifyApp(String),
    /// App id, way (0 banner, 1 only in the centre, 2 off).
    NotifyMode(String, usize),
    /// A line of the Privacy page's "Right now": opens its tab of App access.
    PrivGo(more::Cap),
    QuickScan,
    OpenSecurity,
    Administration,
    Fonts,
    SyncTime,
    /// The About page's Computer name: a click unfolds the name field.
    Rename,
    /// Windows Update: the list of installed updates (Windows' own uninstaller), and the advanced options of Windows' settings.
    WuUninstall,
    WuAdvanced,
}

pub const CONFIRM_SECS: u32 = 15;

/// The colour of a line's second row, a badge, a hero's icon.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tone {
    #[default]
    Dim,
    Good,
    Warn,
    Bad,
    Accent,
    /// Dimmer than `Dim` (an app that is off).
    Faint,
}

/// The tile in front of a line.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Tile {
    #[default]
    None,
    /// A quiet plate and a grey glyph.
    Quiet(&'static str),
    /// A plate and a glyph in the accent.
    Lit(&'static str),
    /// A coloured plate and a white glyph.
    Solid(&'static str, u32),
    /// A plate and a glyph in the colour of a tone.
    Soft(&'static str, Tone),
}

/// A line of a page: what it is (`row`, with the values read when the page was built) and how the design shows it.
pub struct Line {
    pub row: Row,
    /// Names the line over a refresh (what is open, what waits for a second click, what the search flashes).
    pub key: String,
    pub sub: String,
    pub tone: Tone,
    pub tile: Tile,
    pub lock: bool,
    /// The four signal bars lit (Wi-Fi), 1..=4.
    pub bars: Option<u32>,
    pub badge: Option<(String, Tone)>,
    pub weight: u16,
    /// A spinner: something is going on.
    pub busy: bool,
    /// The value of a `Cycle`, read when the page was built.
    pub val: String,
    /// The state of a `Switch` or `Toggle`; None: no such device (drawn disabled).
    pub on: Option<bool>,
    /// The volume of a `Slider`; None: nothing to set.
    pub vol: Option<f32>,
    /// The mute button beside a slider: what it does and whether it is muted now.
    pub mute: Option<(Op, bool)>,
    /// The values of a segmented row (`Topology`, `Plan`) and the current one.
    pub opts: Vec<String>,
    pub cur: Option<usize>,
    /// Drawn dim and not clickable (a switch whose master switch is off).
    pub dis: bool,
    /// A height of its own, DIPs.
    pub h: Option<f32>,
}

impl Line {
    /// A line for `row`; the live values it shows are read now.
    #[must_use]
    pub fn new(row: Row) -> Self {
        let mut l = Self {
            key: row.label().to_string(),
            row,
            sub: String::new(),
            tone: Tone::Dim,
            tile: Tile::None,
            lock: false,
            bars: None,
            badge: None,
            weight: 500,
            busy: false,
            val: String::new(),
            on: None,
            vol: None,
            mute: None,
            opts: Vec::new(),
            cur: None,
            dis: false,
            h: None,
        };
        match &l.row {
            Row::Cycle(_, value, op) => {
                l.val = value();
                if is_seg(*op) {
                    (l.opts, l.cur) = choices(*op).unwrap_or_default();
                } else if matches!(op, Op::Opt(_) | Op::Def(_) | Op::DefExt | Op::AppSort) {
                    l.val = choices(*op).and_then(|(v, c)| c.and_then(|c| v.get(c).cloned())).unwrap_or_else(|| "?".into());
                }
            }
            Row::Upd(_) => {}
            Row::Gauge(_, g) => {
                l.vol = os().gauge(*g);
                l.sub = more::gauge_text(*g, l.vol);
            }
            Row::Flag(_, f) => l.on = os().flag(f),
            Row::Switch(_, value, _) => l.on = value(),
            Row::Toggle { key, name, on_when, default, .. } => l.on = Some(is_on(os().reg_dword(key, name), *on_when, *default)),
            Row::Slider(_, src) => l.vol = os().audio_volume(*src),
            Row::Item(_, value, _) | Row::Info(_, value) => l.val = value.clone(),
            Row::Adapter(..) | Row::Wifi(..) | Row::Ext(..) => {}
        }
        l
    }

    #[must_use]
    pub fn key(mut self, k: impl Into<String>) -> Self {
        self.key = k.into();
        self
    }

    #[must_use]
    pub fn subtitle(mut self, s: impl Into<String>) -> Self {
        self.sub = s.into();
        self
    }

    #[must_use]
    pub fn tone(mut self, t: Tone) -> Self {
        self.tone = t;
        self
    }

    #[must_use]
    pub fn tile(mut self, t: Tile) -> Self {
        self.tile = t;
        self
    }

    #[must_use]
    pub fn weight(mut self, w: u16) -> Self {
        self.weight = w;
        self
    }

    #[must_use]
    pub fn busy(mut self, b: bool) -> Self {
        self.busy = b;
        self
    }

    #[must_use]
    pub fn mute(mut self, op: Op, muted: bool) -> Self {
        self.mute = Some((op, muted));
        self
    }
}

/// What a group shows besides its rows (and before them).
pub enum Extra {
    None,
    /// The picture of the displays and how they sit on the desk.
    Arrange,
    Hero(Hero),
    /// The battery card; None: this PC has no battery.
    Battery(Option<os::Battery>),
    Drives(Vec<Drive>),
    /// The desktop backgrounds the window offers (the demo's; the real one only has "Choose…").
    Walls(Vec<Wall>),
    /// The search box of a page's own list (the Apps page): what it says of the result ("3 of 12"), empty while nothing is typed.
    Search(String),
    /// The Windows Update page's status card.
    WuCard(Box<wupage::WuCard>),
    /// The Right-click menu page's card: what the page says and the picture of a menu.
    Menu(Box<menupage::MenuCard>),
}

/// A big status card (the Network page).
pub struct Hero {
    pub d: &'static str,
    pub tone: Tone,
    pub title: String,
    pub sub: String,
    /// A button and what it does.
    pub act: Option<(String, Op)>,
}

/// The colour of a part of a drive's bar.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hue {
    Accent,
    /// The accent at 45 %.
    Soft,
    Yellow,
}

/// A drive: its name, the text at the right, and the parts of its bar: (share 0..1, colour, legend).
pub struct Drive {
    pub name: String,
    pub txt: String,
    pub parts: Vec<(f32, Hue, String)>,
}

pub struct Wall {
    pub label: String,
    pub fill: Fill,
    pub on: bool,
    /// The picture itself (the real wallpaper's thumbnail), when it has been decoded; else `fill` is drawn.
    pub pic: Option<std::sync::Arc<wall::Thumb>>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fill {
    Solid(u32),
    /// 160 degrees: top, middle (at the given position, 0..1), bottom.
    Gradient(u32, u32, u32, f32),
}

/// The button at the right of a group's title.
pub struct GroupAct {
    pub label: String,
    pub busy: bool,
    pub what: GAct,
}

#[derive(Clone)]
pub enum GAct {
    /// Looks for Wi-Fi networks again.
    WifiRefresh,
    Cmd(Cmd),
    /// Puts the device details on the clipboard.
    Copy,
    /// Windows Update: tick every required update (true) or none; show or hide the optional ones; the whole history or the latest.
    WuSel(bool),
    WuOpt,
    WuHist,
    /// The Right-click menu page: every extension hidden there shows again.
    MenuShowAll,
}

pub struct Group {
    pub title: String,
    pub note: String,
    pub act: Option<GroupAct>,
    pub extra: Extra,
    pub rows: Vec<Line>,
    /// The Bluetooth radar under the rows (it moves while a search runs).
    pub radar: bool,
    pub empty: String,
    pub foot: String,
}

impl Group {
    #[must_use]
    pub fn new(title: impl Into<String>) -> Self {
        Self { title: title.into(), note: String::new(), act: None, extra: Extra::None, rows: Vec::new(), radar: false, empty: String::new(), foot: String::new() }
    }

    #[must_use]
    pub fn rows(mut self, rows: Vec<Line>) -> Self {
        self.rows = rows;
        self
    }

    #[must_use]
    pub fn note(mut self, n: impl Into<String>) -> Self {
        self.note = n.into();
        self
    }

    #[must_use]
    pub fn extra(mut self, e: Extra) -> Self {
        self.extra = e;
        self
    }

    #[must_use]
    pub fn empty(mut self, e: impl Into<String>) -> Self {
        self.empty = e.into();
        self
    }

    #[must_use]
    pub fn foot(mut self, f: impl Into<String>) -> Self {
        self.foot = f.into();
        self
    }

    #[must_use]
    pub fn act(mut self, label: impl Into<String>, busy: bool, what: GAct) -> Self {
        self.act = Some(GroupAct { label: label.into(), busy, what });
        self
    }
}

pub struct Page {
    pub title: String,
    pub groups: Vec<Group>,
}

pub fn is_on(val: Option<u32>, on_when: u32, default: u32) -> bool {
    val.unwrap_or(default) == on_when
}

fn os_name(product: &str, build: u32) -> String {
    // the registry still says "Windows 10" on Windows 11
    if build >= 22000 { product.replace("Windows 10", "Windows 11") } else { product.to_string() }
}

pub fn gb(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / (1u64 << 30) as f64)
}

/// Words that select each page, in the order of `pages()`.
const PAGE_KEYS: [&[&str]; 15] = [
    &["display"],
    &["sound"],
    &["power", "battery", "storage"],
    &["network", "wifi", "ethernet"],
    &["bluetooth", "airplane"],
    &["apps"],
    &["contextmenu", "rightclick", "right-click"],
    &["defaultapps"],
    &["notification"],
    &["personal", "color", "theme"],
    &["privacy", "webcam", "microphone", "location", "windowsdefender", "yourinfo", "accounts"],
    &["keyboard", "mouse", "typing", "touchpad", "easeofaccess", "accessibility"],
    &["dateandtime", "time", "region"],
    &["update"],
    &["about"],
];

/// The page a name or an ms-settings: address points at; the first page when nothing matches.
pub fn page_for(arg: &str) -> usize {
    let a = arg.to_ascii_lowercase();
    // the longest key that matches wins ("defaultapps" is not the Apps page)
    let mut best: Option<(usize, usize)> = None;
    for (i, ks) in PAGE_KEYS.iter().enumerate() {
        if let Some(len) = ks.iter().filter(|k| a.contains(**k)).map(|k| k.len()).max()
            && best.is_none_or(|b| len > b.1)
        {
            best = Some((i, len));
        }
    }
    best.map_or(0, |b| b.0)
}

fn res_text() -> String {
    os().display_current().map_or("?".into(), |m| format!("{} x {}", m.w, m.h))
}

fn hz_text() -> String {
    os().display_current().map_or("?".into(), |m| format!("{} Hz", m.hz))
}

fn topo_text() -> String {
    if os().display_connected() < 2 {
        return t!("Один экран", "Single display", ja: "単一ディスプレイ", pt: "Tela única", zh: "单显示器").into();
    }
    os().display_topology().map_or("?".into(), |t| topo_name(t).into())
}

fn topo_name(t: display::Topo) -> &'static str {
    use display::Topo::*;
    match t {
        Extend => t!("Расширить", "Extend", ja: "拡張", pt: "Estender", zh: "扩展"),
        Duplicate => t!("Повторять", "Duplicate", ja: "複製", pt: "Duplicar", zh: "复制"),
        PcOnly => t!("Только этот ПК", "PC screen only", ja: "PC 画面のみ", pt: "Somente a tela do PC", zh: "仅电脑屏幕"),
        SecondOnly => t!("Только второй экран", "Second screen only", ja: "2 番目の画面のみ", pt: "Somente a segunda tela", zh: "仅第二屏幕"),
    }
}

/// The short names of the segmented control (the design's "Only 1", "Only 2").
pub fn topo_short(t: display::Topo) -> &'static str {
    use display::Topo::*;
    match t {
        Extend => t!("Расширить", "Extend"),
        Duplicate => t!("Повторять", "Duplicate"),
        PcOnly => t!("Только 1", "Only 1"),
        SecondOnly => t!("Только 2", "Only 2"),
    }
}

fn primary_text() -> String {
    match os().display_monitor_info() {
        Some((_, _, _, true)) => t!("Этот дисплей основной", "This is the main display", ja: "これがメイン ディスプレイです", pt: "Esta é a tela principal", zh: "这是主显示器").into(),
        Some(_) => t!("Сделать основным", "Make main", ja: "メインにする", pt: "Tornar principal", zh: "设为主显示器").into(),
        None => "?".into(),
    }
}

fn scale_text() -> String {
    os().display_scale().map_or("?".into(), |p| format!("{p}%"))
}

/// The HDR switch: None (drawn disabled) when the display cannot do HDR.
fn hdr_on() -> Option<bool> {
    os().display_hdr()
}

fn orient_text() -> String {
    os().display_orientation().and_then(|o| orient_names().get(o as usize).copied()).unwrap_or("?").into()
}

fn orient_names() -> [&'static str; 4] {
    [t!("Альбомная", "Landscape", ja: "横", pt: "Paisagem", zh: "横向"), t!("Книжная", "Portrait", ja: "縦", pt: "Retrato", zh: "纵向"), t!("Альбомная (перевёрнутая)", "Landscape (flipped)", ja: "横 (反転)", pt: "Paisagem (invertida)", zh: "横向（翻转）"), t!("Книжная (перевёрнутая)", "Portrait (flipped)", ja: "縦 (反転)", pt: "Retrato (invertido)", zh: "纵向（翻转）")]
}

/// Rows whose value is picked from a list (the others act on a click). Screen modes need a second screen.
pub fn listed(op: Op) -> bool {
    matches!(op, Op::Res | Op::Hz | Op::Orient | Op::Scale | Op::Monitor | Op::Plan | Op::Screen | Op::Sleep | Op::OutDev | Op::InDev | Op::Night | Op::UiLang | Op::Opt(_) | Op::PvTab | Op::Def(_) | Op::DefExt | Op::AppSort | Op::WuTime)
        || (matches!(op, Op::Topology) && os().display_connected() > 1)
}

/// What Windows is asked about for a Default apps row.
#[must_use]
pub fn def_assoc(op: Op) -> Option<more::Assoc> {
    match op {
        Op::Def(k) => k.assoc(),
        Op::DefExt => more::clean_assoc(&more::ext_query()),
        _ => None,
    }
}

/// Rows drawn as a segmented control whenever they have a list (a click on a segment picks it).
pub fn is_seg(op: Op) -> bool {
    matches!(op, Op::Topology | Op::Plan | Op::PvTab | Op::Accent) || matches!(op, Op::Opt(o) if o.segmented())
}

/// The values a list offers and the index of the current one. None when there is nothing to choose.
pub fn choices(op: Op) -> Option<(Vec<String>, Option<usize>)> {
    let o = os();
    let list = match op {
        Op::UiLang => (LANGS.iter().map(|l| l.name().to_string()).collect(), LANGS.iter().position(|l| *l == lang!())),
        Op::Res => {
            let (modes, c) = (o.display_modes(), o.display_current()?);
            let r = display::resolutions(&modes);
            (r.iter().map(|(w, h)| format!("{w} x {h}")).collect(), r.iter().position(|&x| x == (c.w, c.h)))
        }
        Op::Hz => {
            let (modes, c) = (o.display_modes(), o.display_current()?);
            let r = display::rates_at(&modes, c);
            (r.iter().map(|h| format!("{h} Hz")).collect(), r.iter().position(|&h| h == c.hz))
        }
        Op::Orient => (orient_names().iter().map(|s| s.to_string()).collect(), o.display_orientation().map(|x| x as usize)),
        Op::Scale => {
            let (v, i) = o.display_scales()?;
            (v.iter().map(|p| format!("{p}%")).collect(), Some(i))
        }
        Op::Monitor => (o.display_monitor_names(), Some(o.display_selected())),
        Op::Topology if o.display_connected() > 1 => {
            let cur = o.display_topology();
            (display::Topo::ALL.iter().map(|&t| topo_short(t).to_string()).collect(), display::Topo::ALL.iter().position(|&t| Some(t) == cur))
        }
        Op::OutDev | Op::InDev => {
            let d = o.audio_devices(matches!(op, Op::InDev));
            (d.iter().map(|d| d.name.clone()).collect(), d.iter().position(|d| d.default))
        }
        Op::Night => (night_labels(), ext::NIGHT_STEPS.iter().position(|&k| k == o.night_kelvin())),
        Op::Opt(x) => o.opt_list(x),
        Op::Def(_) | Op::DefExt => {
            let (apps, cur) = o.assoc_apps(&def_assoc(op)?);
            (apps.into_iter().map(|a| a.name).collect(), cur)
        }
        Op::WuTime => (WU_TIMES.iter().map(|s| (*s).to_string()).collect(), None),
        Op::AppSort => (APP_SORTS.iter().map(|s| s().to_string()).collect(), Some(APP_SORT.get())),
        Op::Accent => (winrust_common::style::Accent::ALL.iter().map(|a| a.name().to_string()).collect(), Some(o.accent())),
        Op::PvTab => (more::Cap::ALL.iter().map(|c| c.name().to_string()).collect(), more::Cap::ALL.iter().position(|&c| c == more::pv_tab())),
        Op::Plan => o.power_plans(),
        Op::Screen => o.power_timeouts(power::Timeout::Screen),
        Op::Sleep => o.power_timeouts(power::Timeout::Sleep),
        _ => return None,
    };
    (!list.0.is_empty()).then_some(list)
}

/// What `choose` leaves for the window to do.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Done {
    Nothing,
    /// A display mode was changed: the window asks whether to keep it (15 s, then it goes back).
    Confirm,
    /// The interface language changed; the flag says whether the other programs will see it (lang.txt was written).
    Lang(bool),
    /// Windows did not take the change (usually: it needs administrator rights).
    Denied,
}

/// Applies entry `i` of `choices(op)`. Display modes are temporary until confirmed (the 15 s countdown, `Done::Confirm`).
pub fn choose(op: Op, i: usize) -> Done {
    let o = os();
    let (modes, cur) = (o.display_modes(), o.display_current());
    let mut done = Done::Nothing;
    match (op, cur) {
        (Op::Res, Some(c)) => {
            if let Some(&(w, h)) = display::resolutions(&modes).get(i) {
                let m = display::with_res(&modes, c, w, h);
                if m != c && o.display_apply(m, false) {
                    done = Done::Confirm;
                }
            }
        }
        (Op::Hz, Some(c)) => {
            if let Some(&hz) = display::rates_at(&modes, c).get(i)
                && hz != c.hz
                && o.display_apply(display::Mode { hz, ..c }, false)
            {
                done = Done::Confirm;
            }
        }
        (Op::Orient, _) if o.display_orientation() != Some(i as u32) && o.display_set_orientation(i as u32, false) => done = Done::Confirm,
        (Op::Scale, _) => drop(o.display_set_scale_index(i)),
        (Op::Monitor, _) => o.display_select(i),
        (Op::UiLang, _) => {
            if let Some(&l) = LANGS.get(i)
                && l != lang!()
            {
                done = Done::Lang(o.set_lang(l));
            }
        }
        (Op::Topology, _) => {
            if display::Topo::ALL.get(i).is_some_and(|&t| o.display_set_topology(t)) {
                done = Done::Confirm;
            }
        }
        (Op::OutDev | Op::InDev, _) => {
            if let Some(d) = o.audio_devices(matches!(op, Op::InDev)).get(i) {
                o.audio_set_default(&d.id);
            }
        }
        (Op::Night, _) => o.night_set(ext::NIGHT_STEPS.get(i).copied().unwrap_or(0)),
        (Op::Opt(x), _) => {
            if !o.opt_set(x, i) {
                done = Done::Denied;
            }
        }
        (Op::Accent, _) => o.accent_set(i),
        (Op::WuTime, _) => {
            if let Some((h, m)) = WU_TIMES.get(i).and_then(|t| t.split_once(':')).and_then(|(h, m)| Some((h.parse().ok()?, m.parse().ok()?))) {
                o.wu_schedule(wu::Sched::At(h, m));
                wupage::set_chips(false);
            }
        }
        (Op::AppSort, _) => APP_SORT.set(i.min(APP_SORTS.len() - 1)),
        (Op::PvTab, _) => {
            if let Some(&c) = more::Cap::ALL.get(i) {
                more::set_pv_tab(c);
            }
        }
        (Op::Plan, _) => o.power_set_plan(i),
        (Op::Screen, _) => o.power_set_timeout(power::Timeout::Screen, i),
        (Op::Sleep, _) => o.power_set_timeout(power::Timeout::Sleep, i),
        _ => {}
    }
    done
}

/// The note the window shows after the language changed.
#[must_use]
pub fn lang_note(written: bool) -> String {
    if written {
        t!(
            "Язык изменён. Перезапустите программы WinRust (или выйдите из системы), чтобы он применился везде.",
            "Language changed. Restart the WinRust programs (or sign out) to apply it everywhere.",
            ja: "言語を変更しました。すべてに反映するには WinRust の各プログラムを再起動 (またはサインアウト) してください。",
            pt: "Idioma alterado. Reinicie os programas da WinRust (ou saia da sessão) para aplicá-lo em todos.",
            zh: "语言已切换。请重启 WinRust 程序（或注销后重新登录），让所有程序都生效。"
        )
    } else {
        t!(
            "Язык переключён только в этом окне: %ProgramData%\\WinRust\\lang.txt защищён от записи. Запустите установщик от имени администратора, чтобы он применился везде.",
            "Only this window switched: %ProgramData%\\WinRust\\lang.txt could not be written. Run the installer as administrator to apply the language everywhere.",
            ja: "このウィンドウだけが切り替わりました: %ProgramData%\\WinRust\\lang.txt に書き込めません。すべてに反映するにはインストーラーを管理者として実行してください。",
            pt: "Somente esta janela mudou: não foi possível gravar %ProgramData%\\WinRust\\lang.txt. Execute o instalador como administrador para aplicar o idioma em todos.",
            zh: "只有这个窗口切换了：无法写入 %ProgramData%\\WinRust\\lang.txt。请以管理员身份运行安装程序，才能让所有程序都生效。"
        )
    }
    .to_string()
}

pub fn night_labels() -> Vec<String> {
    ext::NIGHT_STEPS
        .iter()
        .map(|&k| match k {
            0 => t!("Выкл.", "Off", ja: "オフ", pt: "Desligado", zh: "关").to_string(),
            5500 => tf!("Слабый · {} K", "Low · {} K", ja: "弱 · {} K", pt: "Fraco · {} K", zh: "弱 · {} K", k),
            4800 => tf!("Средний · {} K", "Medium · {} K", ja: "中 · {} K", pt: "Médio · {} K", zh: "中 · {} K", k),
            4200 => tf!("Сильный · {} K", "Strong · {} K", ja: "強 · {} K", pt: "Forte · {} K", zh: "强 · {} K", k),
            _ => tf!("Максимальный · {} K", "Maximum · {} K", ja: "最大 · {} K", pt: "Máximo · {} K", zh: "最高 · {} K", k),
        })
        .collect()
}

fn night_text() -> String {
    os().night_text()
}

fn night_on() -> Option<bool> {
    Some(os().night_kelvin() != 0)
}

fn out_dev_text() -> String {
    os().audio_default_name(false)
}

fn in_dev_text() -> String {
    os().audio_default_name(true)
}

fn bt_on() -> Option<bool> {
    os().bt_state().bt
}

fn air_on() -> Option<bool> {
    os().bt_state().air
}

fn screen_text() -> String {
    os().power_timeout_text(power::Timeout::Screen)
}

fn sleep_text() -> String {
    os().power_timeout_text(power::Timeout::Sleep)
}

fn plan_text() -> String {
    os().power_plan_text()
}

fn proxy_text() -> String {
    os().proxy_text()
}

fn pac_text() -> String {
    os().pac_text()
}

pub const NET_PAGE: usize = 3;
pub const BT_PAGE: usize = 4;
pub const APPS_PAGE: usize = 5;
pub const MENU_PAGE: usize = 6;
pub const DEFAULTS_PAGE: usize = 7;
pub const NOTIFY_PAGE: usize = 8;
pub const PERSONAL_PAGE: usize = 9;
pub const PRIVACY_PAGE: usize = 10;
pub const KEYBOARD_PAGE: usize = 11;
pub const TIME_PAGE: usize = 12;
pub const WU_PAGE: usize = 13;
pub const ABOUT_PAGE: usize = 14;
pub const POWER_PAGE: usize = 2;

/// The titles of the pages, in the order of the sidebar.
#[must_use]
pub fn page_title(i: usize) -> String {
    match i {
        0 => t!("Экран", "Display", ja: "ディスプレイ", pt: "Tela", zh: "显示器"),
        1 => t!("Звук", "Sound", ja: "サウンド", pt: "Som", zh: "声音"),
        2 => t!("Питание и диски", "Power & storage", ja: "電源とストレージ", pt: "Energia e armazenamento", zh: "电源和存储"),
        3 => t!("Сеть", "Network", ja: "ネットワーク", pt: "Rede", zh: "网络"),
        4 => "Bluetooth",
        5 => t!("Приложения", "Apps", ja: "アプリ", pt: "Apps", zh: "应用"),
        MENU_PAGE => t!("Меню правой кнопки", "Right-click menu", ja: "右クリック メニュー", pt: "Menu do botão direito", zh: "右键菜单"),
        DEFAULTS_PAGE => t!("Приложения по умолчанию", "Default apps", ja: "既定のアプリ", pt: "Apps padrão", zh: "默认应用"),
        NOTIFY_PAGE => t!("Уведомления", "Notifications", ja: "通知", pt: "Notificações", zh: "通知"),
        PERSONAL_PAGE => t!("Персонализация", "Personalization", ja: "個人用設定", pt: "Personalização", zh: "个性化"),
        PRIVACY_PAGE => t!("Конфиденциальность и защита", "Privacy & security", ja: "プライバシーとセキュリティ", pt: "Privacidade e segurança", zh: "隐私和安全"),
        KEYBOARD_PAGE => t!("Клавиатура и мышь", "Keyboard & mouse", ja: "キーボードとマウス", pt: "Teclado e mouse", zh: "键盘和鼠标"),
        TIME_PAGE => t!("Дата и время", "Date & time", ja: "日付と時刻", pt: "Data e hora", zh: "日期和时间"),
        WU_PAGE => t!("Центр обновления", "Windows Update", ja: "Windows Update", pt: "Windows Update", zh: "Windows 更新"),
        _ => t!("О системе", "About", ja: "バージョン情報", pt: "Sobre", zh: "关于"),
    }
    .into()
}

pub const PAGES: usize = PAGE_KEYS.len();

/// Page `i`, built from what the system says now (the Apps page keeps the list of programs it read when it was opened).
#[must_use]
pub fn page(i: usize) -> Page {
    page_with(i, &APP_QUERY.with_borrow(Clone::clone))
}

/// Page `i` with `apps` in the page's own search box (the Apps and the Right-click menu pages have one).
fn page_with(i: usize, apps: &str) -> Page {
    let groups = match i {
        0 => display_rows(),
        1 => sound_rows(),
        2 => power_rows(),
        NET_PAGE => network_rows(),
        BT_PAGE => bt_rows(),
        APPS_PAGE => apps_rows(apps),
        MENU_PAGE => menupage::menu_rows(apps),
        DEFAULTS_PAGE => more::defaults_rows(),
        NOTIFY_PAGE => more::notify_rows(),
        PERSONAL_PAGE => personal_rows(),
        PRIVACY_PAGE => more::account_groups(),
        KEYBOARD_PAGE => more::input_groups(),
        TIME_PAGE => more::time_rows(),
        WU_PAGE => wupage::wu_rows(),
        _ => about_rows(),
    };
    Page { title: page_title(i), groups }
}

/// Every page (what the search looks through).
#[must_use]
pub fn pages() -> Vec<Page> {
    (0..PAGES).map(|i| page_with(i, "")).collect()
}

// ---------------------------------------------------------------------------------------------------------------------
// the arrangement picture

/// Desktop pixels <-> the picture's pixels.
pub struct Map {
    s: f32,
    cx: f32,
    cy: f32,
    ox: f32,
    oy: f32,
}

/// A rectangle in whole pixels (what `windows_sys` calls a `RECT`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Box4 {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Map {
    pub fn dev(&self, x: i32, y: i32) -> (i32, i32) {
        ((self.ox + (x as f32 - self.cx) * self.s) as i32, (self.oy + (y as f32 - self.cy) * self.s) as i32)
    }
    pub fn desk(&self, x: i32, y: i32) -> (i32, i32) {
        (((x as f32 - self.ox) / self.s + self.cx) as i32, ((y as f32 - self.oy) / self.s + self.cy) as i32)
    }
}

/// Fits the displays into `bx`, with room around them to drag a display to the other side.
pub fn arr_map(mons: &[display::Mon], bx: Box4) -> Map {
    let l = mons.iter().map(|m| m.x).min().unwrap_or(0);
    let t = mons.iter().map(|m| m.y).min().unwrap_or(0);
    let r = mons.iter().map(|m| m.x + m.w).max().unwrap_or(1);
    let b = mons.iter().map(|m| m.y + m.h).max().unwrap_or(1);
    let (w, h) = (((r - l) as f32 * 1.8).max(1.0), ((b - t) as f32 * 1.8).max(1.0));
    let s = ((bx.right - bx.left) as f32 / w).min((bx.bottom - bx.top) as f32 / h).max(0.0001);
    Map { s, cx: (l + r) as f32 / 2.0, cy: (t + b) as f32 / 2.0, ox: (bx.left + bx.right) as f32 / 2.0, oy: (bx.top + bx.bottom) as f32 / 2.0 }
}

/// The volume (0..=1) a click or drag at `x` means on a slider whose bar runs from `l` to `r`.
pub fn slider_value(x: i32, l: i32, r: i32) -> f32 {
    (((x - l) as f32 / (r - l).max(1) as f32).clamp(0.0, 1.0) * 100.0).round() / 100.0
}

/// Ends the confirmation of a display change: `keep` saves the mode, otherwise the saved one comes back.
pub fn finish_confirm(keep: bool) {
    let o = os();
    match (keep, o.display_current()) {
        (true, Some(m)) => {
            o.display_apply(m, true);
        }
        _ => o.display_revert(),
    }
}

fn main() {
    winrust_common::crash::install("rust-settings"); // a panic leaves its message in %LOCALAPPDATA%\WinRust\crash.log before the abort
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--fonts") { return fonts::run(); }
    if args.first().map(String::as_str) == Some("--administration") { return administration::run(args.get(1).and_then(|a| a.parse().ok()).unwrap_or(0)); }
    if args.first().map(String::as_str) == Some("--directx-diagnostics") {
        return directx_diagnostics::run();
    }
    if args.first().map(String::as_str) == Some("--system-configuration") {
        return system_configuration::run();
    }
    if args.first().map(String::as_str) == Some("--system-properties") {
        return system_properties::run(args.get(1).map_or("computer",String::as_str));
    }
    if args.first().map(String::as_str) == Some("--assoc-policy") {
        std::process::exit(if os::association_policy_cli(&args[1..]) { 0 } else { 1 });
    }
    // the elevated child `set_file_picker_override` relaunches into: does the registry write/remove and exits, no window
    if let Some(on) = match args.first().map(String::as_str) {
        Some("--file-picker-install") => Some(true),
        Some("--file-picker-uninstall") => Some(false),
        _ => None,
    } {
        std::process::exit(if sysx::apply_file_picker_override(on) { 0 } else { 1 });
    }
    if args.first().map(String::as_str) == Some("--nightlight") {
        return ext::night_helper(); // the colour filter's background process, see ext.rs
    }
    // the bar's night light tile switches the same filter as the Display page (#225), with no window
    if let [cmd, k] = args.as_slice() && cmd == "--nightset" {
        return ext::night_cli(k);
    }
    if let Some(code) = demo::cli(&args) {
        winrust_ui::window::quit(code as u32);
    }
    // `rust-settings apps <text>`: the Apps page with the text in its search box (the bar's Start menu: "Uninstall" of an app)
    app::run(args.first().map_or(0, |a| page_for(a)), args.get(1).map_or("", String::as_str));
}
