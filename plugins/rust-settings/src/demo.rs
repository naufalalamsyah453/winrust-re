//! The demo source: the mockup's data (two displays, a laptop battery, paired and nearby devices, six Wi-Fi networks, twelve programs,
//! the update states, twelve extensions of the right-click menu), changes kept in memory, every call that would change the machine written to a log. `--render`, `--bench`,
//! `--selftest` and the tests run on it: nothing here reads or writes anything of the system (the registry, the displays, the audio
//! devices, the radios, the network, the files), and no window is made.
//!
//! `cli` is the command line of those modes; `app(state)` is the window in a state of the design's "Preview states" list.
use std::{cell::RefCell, net::Ipv4Addr, rc::Rc};

use winrust_ui::core::App;

use crate::{
    Fill, Wall, audio, bt,
    display::{Mode, Mon, Topo},
    ext, menu,
    more::{Assoc, CApp, Cap, Consent, DATE_PATS, DefApp, DefKind, Flag, Gauge, Layout, NotifyApp, Opt, RawDesk, Security, When, Who, fmt_date, group_desktop},
    net,
    os::{Battery, Note, Os, Ping, WuExtra, set_os},
    power, wifi, wu,
};
use crate::{
    bt::{PairKind, PairOutcome},
    pair::{Dialog, Fail, Left},
};
use windows_sys::core::GUID;

mod answers; // impl Os for Demo

/// What `--render-all` goes through: the states of the design's "Preview states" list, the pages, and a few more.
pub const STATES: [&str; 90] = [
    "display", "sound", "power", "network", "bluetooth", "apps", "update", "personal", "personal-wallpaper-picker", "about", "battery-charging", "battery-on-battery", "battery-low", "battery-none", "net-wifi", "net-ethernet", "net-no-wifi-adapter",
    "net-offline", "net-airplane", "identify", "bt-paired", "bt-searching", "bt-needs-pin", "bt-off", "wu-up-to-date", "wu-available", "wu-installing", "wu-restart", "dialog-none", "dialog-keep-display", "appearance-dark",
    "appearance-light", "appearance-night-light", "wifi-password", "wifi-connected-open", "adapter-open", "dropdown", "search", "search-page", "search-none", "display-single", "sound-muted", "power-plans-many", "update-checking",
    "bt-pairing", "network-hidden", "proxy-on", "personal-light", "apps-many", "apps-search", "apps-none", "notify", "notify-open", "notify-off", "keyboard", "time", "privacy", "privacy-camera-off", "privacy-scanning",
    "privacy-location", "defaults", "defaults-lookup", "defaults-none", "wu-stale", "wu-available-optional", "wu-downloading", "wu-restart-schedule", "wu-scheduled", "wu-failed", "wu-history", "wu-restart-dialog",
    "bt-pair-compare", "bt-pair-compare-late", "bt-pair-display", "bt-pair-pin", "bt-pair-pin-wrong", "bt-pair-connecting", "bt-pair-connected",
    "bt-pair-failed", "bt-pair-timeout", "bt-pair-other", "bt-pair-long-name", "bt-pair-cancelled", "bt-pair-unsupported", "bt-pair-row-failed",
    "menu", "menu-saved", "menu-search", "menu-loading", "menu-empty", "about-update",
];

fn guid() -> GUID {
    GUID { data1: 0, data2: 0, data3: 0, data4: [0; 8] }
}

fn mode(w: u32, h: u32, hz: u32) -> Mode {
    Mode { w, h, hz }
}

const GB: u64 = 1 << 30;

/// Everything the demo keeps.
struct State {
    mons: Vec<Mon>,
    sel: usize,
    names: Vec<String>,
    modes: Vec<Vec<Mode>>,
    cur: Vec<Mode>,
    scales: Vec<usize>,
    orient: Vec<u32>,
    prev: Option<(Vec<Mode>, Vec<u32>, Topo)>,
    topo: Topo,
    hdr: Vec<Option<bool>>,
    night: u32,
    out: Vec<(String, String)>,
    inp: Vec<(String, String)>,
    out_def: usize,
    in_def: usize,
    vol: [f32; 2],
    mute: [bool; 2],
    apps: Vec<(u32, String, f32)>,
    bt: bt::State,
    battery: Option<Battery>,
    plans: Vec<String>,
    plan: usize,
    screen: usize,
    sleep: usize,
    temp_ready: bool,
    bin: u64,
    adapters: Vec<net::Adapter>,
    radio: Option<(bool, bool)>,
    nets: Vec<wifi::Net>,
    vpns: Vec<ext::Vpn>,
    reg: std::collections::HashMap<(String, String), u32>,
    proxy: String,
    pac: String,
    programs: Vec<ext::App>,
    wu: wu::State,
    wu_extra: WuExtra,
    walls: Vec<(String, Fill)>,
    wall: usize,
    lang: winrust_common::Lang,
    /// The new pages: the entry each list is on, the gauges, the flags that are not one registry value, the apps.
    opts: std::collections::HashMap<String, usize>,
    gauges: [f32; 3],
    flags: std::collections::HashMap<String, bool>,
    notify: Vec<NotifyApp>,
    consent: Vec<(Cap, Vec<CApp>)>,
    security: Security,
    /// Changes that need administrator rights are refused.
    deny_admin: bool,
    /// The WinRust accent (an index of `style::Accent::ALL`).
    accent: usize,
    /// A rename waits for a restart.
    pc_pending: Option<String>,
    /// The default app of each group of types (by `demo_assoc`'s group name): the index in its list.
    assoc: std::collections::HashMap<&'static str, usize>,
    /// The extensions of the right-click menu; None: still being read.
    menu: Option<Vec<menu::Entry>>,
}

/// The demo source. `log` says what a test or a render asked it to change.
pub struct Demo {
    s: RefCell<State>,
    log: RefCell<Vec<String>>,
    /// What the Bluetooth pairing "said" and the window has not read yet (a test or a state of the design puts it there).
    said: RefCell<Vec<bt::PairEvent>>,
}

fn ipv4(a: u8, b: u8, c: u8, d: u8) -> Ipv4Addr {
    Ipv4Addr::new(a, b, c, d)
}

fn adapter(name: &str, desc: &str, wifi: bool, up: bool, speed: u64, ip: Option<Ipv4Addr>) -> net::Adapter {
    net::Adapter {
        name: name.into(),
        desc: desc.into(),
        wifi,
        up,
        speed,
        ipv4: ip.map(|i| vec![(i, 24)]).unwrap_or_default(),
        ipv6: Vec::new(),
        gateway: ip.map(|_| vec!["192.168.1.1".into()]).unwrap_or_default(),
        dns: if ip.is_some() { vec!["1.1.1.1".into(), "8.8.8.8".into()] } else { Vec::new() },
        mac: if wifi { "A4:C3:F0:5B:19:7E".into() } else { "00:E0:4C:68:02:11".into() },
        traffic: if up { (3_400_000_000, 210_000_000) } else { (0, 0) },
        dhcp: true,
        internet: ip.map(|_| true),
    }
}

fn net(ssid: &str, quality: u32, sec: Option<wifi::Sec>, eap: Option<&'static str>, saved: bool, connected: bool) -> wifi::Net {
    wifi::Net { ssid: ssid.into(), raw: ssid.as_bytes().to_vec(), quality, connected, profile: saved.then(|| ssid.to_string()), sec, eap, iface: guid() }
}

/// A moment of the demo's day: Friday 27 November, `ago` days back, at `h:m`.
fn when(ago: u32, h: u8, m: u8) -> When {
    let day = 27 - ago.min(26) as u8;
    When { days_ago: ago, hour: h, min: m, day, month: 11 }
}

/// What the design's Privacy page lists: Store apps and desktop apps for each of camera, microphone and location.
/// The desktop apps of the microphone as the registry has them: Discord and Edge WebView2 keep one key for every version they ever installed
/// (two of Discord's were left open by a crash); they must come out as one row each, and Discord is the one in use now.
fn demo_desktop_mic() -> Vec<CApp> {
    let key = |k: &str, start: u64, stop: u64, ws: When, we: Option<When>| RawDesk { key: k.into(), start, stop, start_when: Some(ws), stop_when: we };
    let raw = vec![
        key("C:#Users#me#AppData#Local#Discord#app-1.0.9248#Discord.exe", 100, 0, when(130, 10, 0), None),
        key("C:#Users#me#AppData#Local#Discord#app-1.0.9251#Discord.exe", 200, 0, when(108, 21, 30), None),
        key("C:#Users#me#AppData#Local#Discord#app-1.0.9260#Discord.exe", 300, 0, when(0, 9, 14), None),
        key("C:#Program Files (x86)#Microsoft#EdgeWebView#Application#131.0.2903#msedgewebview2.exe", 50, 60, when(9, 18, 0), Some(when(9, 18, 2))),
        key("C:#Program Files (x86)#Microsoft#EdgeWebView#Application#132.0.1#MSEDGEWEBVIEW2.EXE", 70, 80, when(7, 18, 0), Some(when(7, 18, 2))),
    ];
    group_desktop(raw, &|exe| exe == "discord.exe", &|path| {
        let exe = path.rsplit('\\').next().unwrap_or("").to_lowercase();
        match exe.as_str() {
            "discord.exe" => Some("Discord".into()),
            "msedgewebview2.exe" => Some("Microsoft Edge WebView2".into()),
            _ => None,
        }
    })
}

fn demo_consent() -> Vec<(Cap, Vec<CApp>)> {
    let app = |id: &str, name: &str, desktop: bool, last: Option<When>, live: bool| CApp { id: id.into(), name: name.into(), desktop, last, live };
    vec![
        (Cap::Cam, vec![app("wcam", "Camera", false, Some(when(0, 8, 31)), false), app("plink", "Phone Link", false, None, false), app("telegram", "Telegram", true, Some(when(1, 21, 40)), false), app("discord", "Discord", true, Some(when(3, 12, 5)), false), app("edge", "Microsoft Edge", true, None, false)]),
        (
            Cap::Mic,
            vec![
                app("vrec", "Voice Recorder", false, Some(when(15, 9, 0)), false),
                app("plink", "Phone Link", false, None, false),
                app("telegram", "Telegram", true, Some(when(1, 21, 40)), false),
                                app("winrust", "WinRust screen recorder", true, Some(when(0, 12, 40)), false),
            ]
            .into_iter()
            .chain(demo_desktop_mic())
            .collect(),
        ),
        (Cap::Loc, vec![app("weather", "Weather", false, Some(when(0, 9, 11)), false), app("maps", "Maps", false, Some(when(9, 14, 20)), false), app("edge", "Microsoft Edge", true, None, false), app("telegram", "Telegram", true, None, false)]),
    ]
}

/// The demo's handlers for a type: the group it belongs to and the apps (the design's lists); an unknown type has none.
fn demo_assoc(a: &Assoc) -> Option<(&'static str, &'static [&'static str])> {
    let n = a.name.trim_start_matches('.');
    Some(match n {
        "http" | "html" | "htm" | "url" => ("web", &["Microsoft Edge", "Google Chrome", "Firefox"]),
        "mailto" => ("mail", &["Microsoft Outlook", "Microsoft Edge"]),
        "jpg" | "jpeg" | "png" | "webp" | "heic" | "gif" | "bmp" => ("photos", &["WinRust Photos", "Windows Photos", "Paint"]),
        "mp4" | "mkv" | "mov" | "avi" => ("video", &["Media Player", "VLC media player"]),
        "pdf" => ("pdf", &["Microsoft Edge", "Adobe Acrobat", "Google Chrome"]),
        "txt" | "md" | "toml" | "json" | "log" | "rs" => ("text", &["Visual Studio Code", "Notepad"]),
        _ => return None,
    })
}

/// The design's updates: three required and three optional.
fn demo_updates() -> Vec<wu::Upd> {
    let u = |id: &str, title: &str, kb: &str, cat, mb, restart, optional| wu::Upd { id: id.into(), title: title.into(), kb: kb.into(), cat, mb, restart, optional };
    use wu::Cat::*;
    vec![
        u("cu", "2026-11 Cumulative Update for Windows 11 Version 24H2 for x64-based Systems", "KB5046617", Security, 612, true, false),
        u("net", "2026-11 Cumulative Update for .NET Framework 3.5 and 4.8.1 for Windows 11, version 24H2", "KB5045934", Net, 74, true, false),
        u("def", "Security Intelligence Update for Microsoft Defender Antivirus \u{2013} 1.421.411.0", "KB2267602", Definitions, 18, false, false),
        u("nv", "NVIDIA \u{2013} Display \u{2013} 32.0.15.6614", "", Driver, 712, true, true),
        u("rt", "Realtek Semiconductor Corp. \u{2013} Extension \u{2013} 10.0.26100.31337", "", Driver, 2, false, true),
        u("pv", "2026-11 Cumulative Update Preview for Windows 11 Version 24H2 (KB5046740)", "KB5046740", Preview, 640, true, true),
    ]
}

/// The design's update history, the latest first.
fn demo_history() -> Vec<wu::Hist> {
    use wu::HGroup::*;
    let h = |group, title: &str, kb: &str, when: &str, ok: bool| wu::Hist { group, title: title.into(), kb: kb.into(), when: when.into(), ok, code: if ok { String::new() } else { "0x80070643".into() } };
    vec![
        h(Definition, "Security Intelligence Update for Microsoft Defender \u{2013} 1.421.316.0", "KB2267602", "Today, 15:12", true),
        h(Driver, "Intel \u{2013} System \u{2013} 10.1.48.6", "", "20 Nov", true),
        h(Quality, "2026-10 Cumulative Update for Windows 11 Version 24H2", "KB5044284", "16 Oct", true),
        h(Quality, "2026-10 Cumulative Update for .NET Framework 3.5 and 4.8.1", "KB5044035", "9 Oct", true),
        h(Quality, "2026-09 Cumulative Update for Windows 11 Version 24H2", "KB5043080", "11 Sep", false),
        h(Driver, "NVIDIA \u{2013} Display \u{2013} 32.0.15.6094", "", "2 Oct", true),
        h(Definition, "Security Intelligence Update for Microsoft Defender \u{2013} 1.421.288.0", "KB2267602", "Yesterday, 09:40", true),
        h(Other, "Windows Malicious Software Removal Tool x64 \u{2013} v5.131", "KB890830", "16 Oct", true),
    ]
}

/// The mockup's extensions of the right-click menu: two hidden, two the organization manages, one the registry has no name for.
fn demo_menu() -> Vec<menu::Entry> {
    use menu::{Lock, Target::*};
    const BOX: &str = "M4 7h16v13H4zM4 7l2-3h12l2 3M10 11h4";
    const CLOUD: &str = "M7 18a4 4 0 0 1-.5-8 6 6 0 0 1 11.5 1.5A3.5 3.5 0 0 1 17.5 18z";
    [
        ("7-Zip", "7-Zip", 0x2b8a3e, BOX, &[File, Folder, Drive][..], true, Lock::Free),
        ("Visual Studio Code", "Open with Code", 0x1f7ad1, "M8 7l-5 5 5 5M16 7l5 5-5 5M14 4l-4 16", &[File, Folder, Bg], true, Lock::Free),
        ("Git", "Open Git Bash here", 0xe8590c, "M6 3v12M18 9a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM6 21a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM18 9a9 9 0 0 1-9 9", &[Folder, Bg], true, Lock::Free),
        ("Microsoft Defender", "Scan with Microsoft Defender", 0x1971c2, "M12 3l8 3v6c0 5-3.5 8-8 9-4.5-1-8-4-8-9V6z", &[File, Folder, Drive], true, Lock::Admin),
        ("OneDrive", "Always keep on this device", 0x1c7ed6, CLOUD, &[File, Folder], true, Lock::Free),
        ("Dropbox", "Share with Dropbox", 0x3b5bdb, "M12 3l8 4.5v9L12 21l-8-4.5v-9zM4 7.5l8 4.5 8-4.5M12 12v9", &[File, Folder], true, Lock::Free),
        ("Notepad++", "Edit with Notepad++", 0x5c940d, "M4 20h4L19 9l-4-4L4 16zM13.5 6.5l4 4", &[File], true, Lock::Free),
        ("VLC media player", "Add to VLC playlist", 0xf08c00, "M7 5l12 7-12 7z", &[File, Folder], true, Lock::Free),
        ("WinRAR", "WinRAR", 0x862e9c, BOX, &[File, Folder], false, Lock::Free),
        ("NVIDIA Control Panel", "NVIDIA Control Panel", 0x5c940d, "M7 7h10v10H7zM10 3v4M14 3v4M10 17v4M14 17v4M3 10h4M3 14h4M17 10h4M17 14h4", &[Bg], false, Lock::Free),
        ("BitLocker", "Turn on BitLocker", 0x495057, "M6 11h12v9H6zM8.5 11V8a3.5 3.5 0 0 1 7 0v3", &[Drive], true, Lock::Admin),
        ("", "Shell extension", 0x6b7187, menu::GLYPH, &[File], true, Lock::Free),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (name, item, color, glyph, targets, on, lock))| menu::Entry {
        clsid: if name.is_empty() { "{B41DB860-64E4-11D2-9906-E49FADC173CA}".into() } else { format!("{{D3700000-0000-4000-8000-{:012}}}", i + 1) },
        name: name.into(),
        item: item.into(),
        on,
        lock,
        targets: targets.to_vec(),
        glyph,
        color,
    })
    .collect()
}

fn app_entry(name: &str, version: &str, publisher: &str) -> ext::App {
    // a size and a day of the demo's own, the same for the same name
    let h: u64 = name.bytes().map(u64::from).sum();
    ext::App { name: name.into(), version: version.into(), publisher: publisher.into(), uninstall: format!("demo-uninstall {name}"), size_kb: 20_000 + (h % 90) * 13_000, date: Some((2026, 1 + (h % 11) as u32, 1 + (h % 27) as u32)), ..ext::App::default() }
}

impl Demo {
    /// The mockup's first state: two displays, Wi-Fi connected to Home-5G, a charging laptop, an up-to-date Windows.
    #[must_use]
    pub fn new() -> Self {
        let light = winrust_common::style::light();
        let mut reg = std::collections::HashMap::new();
        for (k, n, v) in [(crate::PERSONALIZE, "AppsUseLightTheme", u32::from(light)), (crate::PERSONALIZE, "SystemUsesLightTheme", 0), (crate::PERSONALIZE, "EnableTransparency", 1), (r"Software\Microsoft\Windows\DWM", "ColorPrevalence", 0), (crate::STORAGE_SENSE, "01", 1), (ext::INET, "ProxyEnable", 0)] {
            reg.insert((k.to_string(), n.to_string()), v);
        }
        let dev = |id: &str, name: &str| (id.to_string(), name.to_string());
        let s = State {
            mons: vec![Mon { x: 0, y: 0, w: 2560, h: 1600, primary: true }, Mon { x: 2560, y: 0, w: 3840, h: 2160, primary: false }],
            sel: 0,
            names: vec!["Built-in display".into(), "DELL U2723QE".into()],
            modes: vec![
                vec![mode(2560, 1600, 60), mode(2560, 1600, 120), mode(2560, 1600, 165), mode(1920, 1200, 60), mode(1920, 1200, 120), mode(1680, 1050, 60), mode(1280, 800, 60)],
                vec![mode(3840, 2160, 30), mode(3840, 2160, 60), mode(2560, 1440, 60), mode(1920, 1080, 60)],
            ],
            cur: vec![mode(2560, 1600, 165), mode(3840, 2160, 60)],
            scales: vec![2, 2],
            orient: vec![0, 0],
            prev: None,
            topo: Topo::Extend,
            hdr: vec![None, Some(true)],
            night: 0,
            out: vec![dev("spk", "Speakers \u{b7} Realtek Audio"), dev("bt", "WH-1000XM5 \u{b7} Bluetooth"), dev("hdmi", "DELL U2723QE \u{b7} HDMI")],
            inp: vec![dev("mic", "Microphone Array \u{b7} Realtek"), dev("btmic", "WH-1000XM5 \u{b7} Bluetooth")],
            out_def: 0,
            in_def: 0,
            vol: [0.62, 0.70],
            mute: [false, false],
            apps: vec![(101, "Spotify".into(), 0.70), (102, "Discord".into(), 0.55), (103, "Microsoft Edge".into(), 0.40), (104, "System sounds".into(), 0.80)],
            bt: bt::State {
                bt: Some(true),
                air: Some(false),
                paired: vec![bt::Dev { id: "xm5".into(), name: "WH-1000XM5".into(), connected: true }, bt::Dev { id: "mx".into(), name: "MX Master 3S".into(), connected: true }, bt::Dev { id: "k3".into(), name: "Keychron K3".into(), connected: false }],
                nearby: Vec::new(),
                scanning: false,
                note: String::new(),
            },
            battery: Some(Battery { pct: 78, ac: true, charging: true, left: None }),
            plans: vec!["Battery saver".into(), "Balanced".into(), "Best performance".into()],
            plan: 1,
            screen: 2,
            sleep: 2,
            temp_ready: true,
            bin: 860 << 20,
            adapters: vec![adapter("Wi-Fi", "Intel Wi-Fi 6E AX211", true, true, 866_000_000, Some(ipv4(192, 168, 1, 24))), adapter("Ethernet", "Realtek USB GbE Family Controller", false, false, 0, None)],
            radio: Some((true, true)),
            nets: vec![
                net("Home-5G", 90, Some(wifi::Sec::Wpa3), None, true, true),
                net("Home-2.4G", 60, Some(wifi::Sec::Wpa2 { tkip: false }), None, true, false),
                net("TurkTelekom_ZT4F2", 35, Some(wifi::Sec::Wpa2 { tkip: false }), None, false, false),
                net("Office-Corp", 35, None, Some("WPA2"), false, false),
                net("Kepez_Free", 35, Some(wifi::Sec::Open), None, false, false),
                net("DIRECT-HP-LaserJet", 10, Some(wifi::Sec::Wpa2 { tkip: false }), None, false, false),
            ],
            vpns: vec![ext::Vpn { name: "Work VPN".into(), pbk: None, on: false }],
            reg,
            proxy: String::new(),
            pac: String::new(),
            programs: vec![
                app_entry("7-Zip", "24.08", "Igor Pavlov"),
                app_entry("Claude", "1.0.1890", "Anthropic"),
                app_entry("Discord", "1.0.9172", "Discord Inc."),
                app_entry("Figma", "124.5.4", "Figma, Inc."),
                app_entry("Git", "2.47.0", "The Git Development Community"),
                app_entry("Microsoft Edge", "131.0.2903", "Microsoft Corporation"),
                app_entry("Microsoft Outlook", "1.2024.1120", "Microsoft Corporation"),
                app_entry("NVIDIA Broadcast", "1.4.0", "NVIDIA Corporation"),
                app_entry("Spotify", "1.2.52", "Spotify AB"),
                app_entry("Steam", "2.10.91", "Valve Corporation"),
                app_entry("Telegram Desktop", "5.8.3", "Telegram FZ-LLC"),
                app_entry("Visual Studio Code", "1.95.3", "Microsoft Corporation"),
            ],
            wu: wu::State { found: Some(Vec::new()), ..wu::State::default() },
            wu_extra: WuExtra { last_check: Some(when(0, 17, 2)), last_install: Some(when(7, 8, 40)), history: demo_history(), active: Some((8, 17)), ..WuExtra::default() },
            walls: vec![
                ("Obsidian (current)".into(), Fill::Gradient(0x1a2a46, 0x14203a, 0x0a0f1a, 0.6)),
                ("Dusk".into(), Fill::Gradient(0x1e2a4a, 0x4a2a5e, 0xc2546a, 0.6)),
                ("Sea".into(), Fill::Gradient(0x0b3d4f, 0x1f7a8c, 0x9fd3c7, 0.55)),
                ("Sand".into(), Fill::Gradient(0x3b2f2a, 0x8c6a4f, 0xe7c9a0, 0.55)),
                ("Graphite".into(), Fill::Solid(0x2a2c33)),
            ],
            wall: 0,
            lang: winrust_common::Lang::En,
            opts: [("Wheel", 1), ("Zone", 0)].into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
            gauges: [0.33, 0.70, 0.50],
            flags: [(Flag::MouseAccel, true), (Flag::AutoTime, true)].into_iter().chain([("vrec", Cap::Mic, true), ("plink", Cap::Mic, false), ("wcam", Cap::Cam, true), ("plink", Cap::Cam, false), ("weather", Cap::Loc, true), ("maps", Cap::Loc, true)].map(|(id, c, on)| (Flag::Access(c, Who::App(id.into())), on))).map(|(f, on)| (format!("{f:?}"), on)).collect(),
            notify: [("telegram", "Telegram", 0), ("discord", "Discord", 0), ("outlook", "Microsoft Outlook", 0), ("taskmgr", "Task Manager", 0), ("update", "Windows Update", 1), ("edge", "Microsoft Edge", 1), ("spotify", "Spotify", 2)].map(|(id, name, mode)| NotifyApp { id: id.into(), name: name.into(), mode }).to_vec(),
            consent: demo_consent(),
            security: Security { av: Some(true), fw: Some(true), sig: "1.421.316.0".into(), sig_when: Some(when(0, 7, 14)), smart: "Warn".into(), scanning: false, scanned: false },
            deny_admin: false,
            accent: 0,
            pc_pending: None,
            assoc: std::collections::HashMap::new(),
            menu: Some(demo_menu()),
        };
        Self { s: RefCell::new(s), log: RefCell::new(Vec::new()), said: RefCell::new(Vec::new()) }
    }

    /// What was asked of the "system" so far (only what would change something).
    #[cfg(test)]
    #[must_use]
    pub fn log(&self) -> Vec<String> {
        self.log.borrow().clone()
    }

    /// From now on the changes that need administrator rights are refused.
    #[cfg(test)]
    pub fn deny_admin(&self) {
        self.with(|s| s.deny_admin = true);
    }

    #[cfg(test)]
    pub fn clear_log(&self) {
        self.log.borrow_mut().clear();
    }

    /// Makes the pairing of `session` say `what` (the window reads it on its next `bt_pair_poll`).
    #[cfg(test)]
    pub fn say(&self, session: u32, what: bt::PairWhat) {
        self.said.borrow_mut().push(bt::PairEvent { session, what });
    }

    fn note(&self, s: impl Into<String>) {
        self.log.borrow_mut().push(s.into());
    }

    fn with<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        f(&mut self.s.borrow_mut())
    }

    /// The demo in the state `name` of the design (the data; what the window itself shows is `app`).
    #[must_use]
    pub fn for_state(name: &str) -> Self {
        let d = Self::new();
        d.with(|s| match name {
            "battery-on-battery" => s.battery = Some(Battery { pct: 64, ac: false, charging: false, left: Some(4 * 3600 + 20 * 60) }),
            "battery-low" => s.battery = Some(Battery { pct: 14, ac: false, charging: false, left: Some(38 * 60) }),
            "battery-none" => (s.battery, s.plans[0]) = (None, "Power saver".into()),
            "net-ethernet" => {
                s.adapters = vec![adapter("Ethernet", "Realtek USB GbE Family Controller", false, true, 1_000_000_000, Some(ipv4(192, 168, 1, 31))), adapter("Wi-Fi", "Intel Wi-Fi 6E AX211", true, true, 866_000_000, Some(ipv4(192, 168, 1, 24)))];
            }
            "net-no-wifi-adapter" => {
                s.adapters = vec![adapter("Ethernet", "Realtek USB GbE Family Controller", false, true, 1_000_000_000, Some(ipv4(192, 168, 1, 31)))];
                (s.radio, s.nets) = (None, Vec::new());
            }
            "net-offline" => {
                s.adapters = vec![adapter("Wi-Fi", "Intel Wi-Fi 6E AX211", true, false, 0, None), adapter("Ethernet", "Realtek USB GbE Family Controller", false, false, 0, None)];
                s.radio = Some((false, true));
                s.nets.iter_mut().for_each(|n| n.connected = false);
            }
            "net-airplane" => {
                s.adapters = vec![adapter("Wi-Fi", "Intel Wi-Fi 6E AX211", true, false, 0, None), adapter("Ethernet", "Realtek USB GbE Family Controller", false, false, 0, None)];
                s.radio = Some((false, true));
                s.bt.air = Some(true);
                s.nets.iter_mut().for_each(|n| n.connected = false);
            }
            "bt-searching" | "bt-pairing" => {
                s.bt.scanning = name == "bt-searching";
                s.bt.nearby = vec![bt::Dev { id: "px".into(), name: "Pixel 8 Pro".into(), connected: false }];
            }
            // the states of the pairing dialog: the nearby list of the prototype
            n if n.starts_with("bt-pair-") => {
                let dev = |id: &str, name: &str| bt::Dev { id: id.into(), name: name.into(), connected: false };
                s.bt.nearby = vec![dev("px", "Pixel 8 Pro"), dev("mxk", "MX Keys"), dev("jvc", "JVC Car Audio"), dev("jbl", "JBL Flip 6"), dev("tab", "Galaxy Tab S9")];
                if n == "bt-pair-long-name" {
                    s.bt.nearby[0].name = "Alex\u{2019}s Pixel 8 Pro (work phone, second SIM, do not disturb)".into();
                }
            }
            "bt-needs-pin" => s.bt.nearby = vec![bt::Dev { id: "gb".into(), name: "Galaxy Buds2".into(), connected: false }],
            "bt-off" => s.bt.bt = Some(false),
            "wu-available" | "wu-available-optional" => s.wu = wu::State { found: Some(demo_updates()), ..wu::State::default() },
            "wu-stale" => {
                s.wu = wu::State::default();
                s.wu_extra.last_check = Some(when(1, 21, 40));
            }
            "wu-downloading" | "wu-installing" => {
                let installing = name == "wu-installing";
                s.wu = wu::State { found: Some(demo_updates()), phase: if installing { wu::Phase::Installing } else { wu::Phase::Downloading }, pct: if installing { 84.0 } else { 38.0 }, run: demo_updates().into_iter().filter(|u| !u.optional).collect(), ..wu::State::default() };
            }
            "wu-restart-schedule" | "wu-restart-dialog" => {
                s.wu = wu::State { found: Some(Vec::new()), run: demo_updates().into_iter().filter(|u| !u.optional).collect(), ..wu::State::default() };
                s.wu_extra.restart = true;
            }
            "wu-scheduled" => {
                s.wu = wu::State { found: Some(Vec::new()), sched: Some("03:00".into()), run: demo_updates().into_iter().filter(|u| !u.optional).collect(), ..wu::State::default() };
                s.wu_extra.restart = true;
            }
            "wu-failed" => {
                s.wu = wu::State {
                    found: Some(Vec::new()),
                    run: demo_updates().into_iter().filter(|u| !u.optional).collect(),
                    failed: Some(wu::Failure { title: "2026-11 Cumulative Update for .NET Framework 3.5 and 4.8.1 for Windows 11, version 24H2".into(), kb: "KB5045934".into(), code: "0x800f0922".into(), text: "Windows couldn\u{2019}t finish setting it up and rolled it back. This usually fixes itself on the next try; if it keeps failing, free up space on C: or turn off a VPN while it downloads.".into() }),
                    ..wu::State::default()
                };
            }
            "wu-checking" | "update-checking" => s.wu = wu::State { phase: wu::Phase::Checking, ..wu::State::default() },
            "wu-restart" => {
                s.wu = wu::State { found: Some(Vec::new()), run: demo_updates().into_iter().filter(|u| !u.optional).collect(), ..wu::State::default() };
                s.wu_extra.restart = true;
            }
            "appearance-night-light" => s.night = 4800,
            "display-single" => {
                s.mons.truncate(1);
                s.names.truncate(1);
            }
            "apps-many" => s.programs = (0..400).map(|i| app_entry(&format!("Program {i:03}"), &format!("{}.{}.{}", i % 9 + 1, i % 7, i % 13), "")).collect(),
            "sound-muted" => s.mute = [true, true],
            "power-plans-many" => s.plans = vec!["Power saver".into(), "Balanced".into(), "High performance".into(), "Ultimate Performance".into()],
            "notify-off" => {
                s.reg.insert((crate::more::TOAST.to_string(), "ToastEnabled".to_string()), 0);
            }
            "privacy-camera-off" => {
                s.flags.insert(format!("{:?}", Flag::Access(Cap::Cam, Who::Pc)), false);
            }
            "privacy-scanning" => s.security.scanning = true,
            "about-update" => {
                s.flags.insert(format!("{:?}", Flag::AutoUpdate), true); // WinRust is installed, and updates itself
            }
            "menu-loading" => s.menu = None,
            "menu-empty" => s.menu = Some(Vec::new()),
            // "After hiding one" of the design: Dropbox is hidden too
            "menu-saved" => s.menu.iter_mut().flatten().filter(|e| e.name == "Dropbox").for_each(|e| e.on = false),
            "proxy-on" => {
                s.reg.insert((ext::INET.to_string(), "ProxyEnable".to_string()), 1);
                s.proxy = "proxy.example.com:8080".into();
            }
            _ => {}
        });
        d
    }
}

impl Default for Demo {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// the window in a state of the design

/// The window in the state `name` (`""`: the first state) on the demo source: the page it shows, what is open, what has been clicked.
#[must_use]
pub fn settings(name: &str) -> (crate::app::Settings, Rc<Demo>) {
    let d = Rc::new(Demo::for_state(name));
    set_os(d.clone());
    crate::set_app_query(""); // the Apps page's own search box starts empty in every state
    crate::more::set_ext_query("");
    crate::wupage::reset();
    crate::more::set_pv_tab(Cap::Mic); // and the Privacy page's tab is the design's first one
    crate::menupage::set_tab(menu::Target::File); // as is the Right-click menu page's
    let page = match name {
        "sound" | "sound-muted" => 1,
        "power" | "battery-charging" | "battery-on-battery" | "battery-low" | "battery-none" | "power-plans-many" => 2,
        "network" | "net-wifi" | "net-ethernet" | "net-no-wifi-adapter" | "net-offline" | "net-airplane" | "wifi-password" | "wifi-connected-open" | "adapter-open" | "network-hidden" | "proxy-on" => 3,
        "bluetooth" | "bt-paired" | "bt-searching" | "bt-needs-pin" | "bt-off" | "bt-pairing" | "bt-pair-compare" | "bt-pair-compare-late" | "bt-pair-display" | "bt-pair-pin" | "bt-pair-pin-wrong" | "bt-pair-connecting" | "bt-pair-connected" | "bt-pair-failed" | "bt-pair-timeout" | "bt-pair-other" | "bt-pair-long-name" | "bt-pair-cancelled" | "bt-pair-unsupported" | "bt-pair-row-failed" => 4,
        "apps" | "apps-many" | "apps-search" | "apps-none" => 5,
        "update" | "wu-up-to-date" | "wu-available" | "wu-installing" | "wu-restart" | "update-checking" | "wu-stale" | "wu-available-optional" | "wu-downloading" | "wu-restart-schedule" | "wu-scheduled" | "wu-failed" | "wu-history" | "wu-restart-dialog" => crate::WU_PAGE,
        "menu" | "menu-saved" | "menu-search" | "menu-loading" | "menu-empty" => crate::MENU_PAGE,
        "defaults" | "defaults-lookup" | "defaults-none" => crate::DEFAULTS_PAGE,
        "notify" | "notify-open" | "notify-off" => crate::NOTIFY_PAGE,
        "personal" | "personal-wallpaper-picker" | "appearance-dark" | "appearance-light" | "personal-light" => crate::PERSONAL_PAGE,
        "privacy" | "privacy-camera-off" | "privacy-scanning" | "privacy-location" => crate::PRIVACY_PAGE,
        "keyboard" => crate::KEYBOARD_PAGE,
        "time" => crate::TIME_PAGE,
        "about" | "about-update" => crate::ABOUT_PAGE,
        _ => 0,
    };
    let mut s = crate::app::Settings::new(page);
    match name {
        "dialog-keep-display" => s.demo_confirm(),
        "personal-wallpaper-picker" => s.demo_wallpaper_picker(),
        "wifi-password" => s.demo_open("wifi:TurkTelekom_ZT4F2", Some("Password: 8 to 63 characters")),
        "wifi-connected-open" => s.demo_open("wifi:Home-5G", None),
        "adapter-open" => crate::toggle_adapter("Ethernet"),
        "network-hidden" => s.demo_open("wifi:other", None),
        "identify" => s.demo_identify = true,
        "bt-pairing" => s.pair = Some(demo_pair("px", "Pixel 8 Pro", &[(PairKind::ConfirmOnly, "")], 0)),
        "bt-pair-compare" => s.pair = Some(demo_pair("px", "Pixel 8 Pro", &[(PairKind::ConfirmPinMatch, "482915")], 9_000)),
        "bt-pair-compare-late" => s.pair = Some(demo_pair("px", "Pixel 8 Pro", &[(PairKind::ConfirmPinMatch, "482915")], 24_000)),
        "bt-pair-long-name" => s.pair = Some(demo_pair("px", "Alex\u{2019}s Pixel 8 Pro (work phone, second SIM, do not disturb)", &[(PairKind::ConfirmPinMatch, "482915")], 9_000)),
        "bt-pair-display" => s.pair = Some(demo_pair("mxk", "MX Keys", &[(PairKind::DisplayPin, "123456")], 6_000)),
        "bt-pair-pin" => s.pair = Some(demo_pair("jvc", "JVC Car Audio", &[(PairKind::ProvidePin, "")], 4_000)),
        "bt-pair-pin-wrong" => {
            let mut d = demo_pair("jvc", "JVC Car Audio", &[(PairKind::ProvidePin, "")], 0);
            d.primary("0000", winrust_ui::anim::now_ms());
            d.result(PairOutcome::AuthFailed, "AuthenticationFailure", winrust_ui::anim::now_ms());
            s.fields.pin.set_text("0000");
            s.fields.pin.select_all();
            s.pair = Some(d);
        }
        "bt-pair-connecting" => {
            let mut d = demo_pair("jbl", "JBL Flip 6", &[(PairKind::ConfirmPinMatch, "739204")], 0);
            d.primary("", winrust_ui::anim::now_ms());
            s.pair = Some(d);
        }
        "bt-pair-connected" => {
            let mut d = demo_pair("px", "Pixel 8 Pro", &[(PairKind::ConfirmPinMatch, "482915")], 0);
            d.primary("", winrust_ui::anim::now_ms());
            d.result(PairOutcome::Paired, "Paired", winrust_ui::anim::now_ms());
            s.pair = Some(d);
        }
        "bt-pair-failed" | "bt-pair-timeout" | "bt-pair-other" => {
            let mut d = demo_pair("px", "Pixel 8 Pro", &[(PairKind::ConfirmPinMatch, "482915")], 0);
            d.primary("", winrust_ui::anim::now_ms());
            let (o, st) = match name {
                "bt-pair-failed" => (PairOutcome::Declined, "ConnectionRejected"),
                "bt-pair-timeout" => (PairOutcome::TimedOut, "AuthenticationTimeout"),
                _ => (PairOutcome::Other, "HardwareFailure"),
            };
            d.result(o, st, winrust_ui::anim::now_ms());
            s.pair = Some(d);
        }
        "bt-pair-cancelled" => s.pair_note = Some(("px".into(), Left::Cancelled)),
        "bt-pair-unsupported" => s.pair_note = Some(("jvc".into(), Left::Unsupported)),
        "bt-pair-row-failed" => s.pair_note = Some(("px".into(), Left::Failed(Fail::TimedOut))),
        "dropdown" => s.demo_clicks.push(crate::app::ID_FIRST_SELECT), // the Resolution line
        "apps-search" => s.demo_app_search("micro"),
        "apps-none" => s.demo_app_search("photoshop"),
        "notify-open" => s.demo_open("na:telegram", None),
        "defaults-lookup" => s.demo_app_search(".webp"),
        "wu-available-optional" => crate::wupage::set_optional(true),
        "wu-restart-schedule" => crate::wupage::set_chips(true),
        "wu-failed" => crate::wupage::set_details(true),
        "wu-history" => crate::wupage::set_history_all(true),
        "wu-restart-dialog" => s.demo_restart_dialog(),
        "defaults-none" => s.demo_app_search(".xyz"),
        "menu-saved" => s.menu_dirty = true,
        "menu-search" => {
            crate::menupage::set_tab(menu::Target::Folder);
            s.demo_app_search("git");
        }
        "privacy-camera-off" => crate::more::set_pv_tab(Cap::Cam),
        "privacy-location" => crate::more::set_pv_tab(Cap::Loc),
        "search" => s.demo_search("net"),
        "search-page" => s.demo_search("blue"),
        "search-none" => s.demo_search("zzzq"),
        _ => {}
    }
    s.reread();
    (s, d)
}

/// A pairing dialog brought to the stage the requests `asked` lead to, `ago` milliseconds after that stage began (the ring shows it).
fn demo_pair(id: &str, name: &str, asked: &[(PairKind, &str)], ago: u64) -> Dialog {
    let now = winrust_ui::anim::now_ms();
    let mut d = Dialog::new(id, name, 1, now);
    for (kind, pin) in asked {
        d.request(*kind, pin, now);
    }
    d.since = now.saturating_sub(ago);
    d
}

/// The window of `state` as a boxed [`App`] (what `--render`, `--bench` and `--selftest` take).
pub fn app(state: &str) -> Box<dyn App> {
    Box::new(settings(state).0)
}

// ---------------------------------------------------------------------------------------------------------------------
// the command line

/// `--render`, `--render-all`, `--bench` and `--selftest`: on the demo source, with the language file of a folder of our own (so the
/// renders are in English, and nothing is written to the real `%ProgramData%\WinRust`). Some(exit code) when one of them was asked.
pub fn cli(args: &[String]) -> Option<i32> {
    let has = |f: &str| args.iter().any(|a| a == f);
    if !(has("--render") || has("--render-all") || has("--bench") || has("--selftest")) {
        return None;
    }
    let dir = std::env::temp_dir().join("winrust-settings-demo");
    let _ = std::fs::create_dir_all(dir.join("WinRust"));
    let lang = args.iter().find_map(|a| a.strip_prefix("lang=")).unwrap_or("en");
    let _ = std::fs::write(dir.join("WinRust").join("lang.txt"), lang);
    // SAFETY: before any other thread exists and before the language is first read.
    unsafe { std::env::set_var("ProgramData", &dir) };
    set_os(Rc::new(Demo::new()));
    if let Some(i) = args.iter().position(|a| a == "--bench")
        && args.get(i + 1).map(String::as_str) == Some("pages")
    {
        return Some(bench_pages(has("light")));
    }
    if let Some(i) = args.iter().position(|a| a == "--selftest")
        && args.get(i + 1).map(String::as_str) == Some("identify")
    {
        return Some(crate::identify::selftest());
    }
    winrust_ui::render::cli(args, app, &STATES)
}

// ---------------------------------------------------------------------------------------------------------------------
// `--bench pages`

fn stats(v: &mut [f64]) -> (f64, f64, f64) {
    if v.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    v.sort_by(f64::total_cmp);
    (v.iter().sum::<f64>() / v.len() as f64, v[(v.len() * 95).div_ceil(100) - 1], v[v.len() - 1])
}

/// What a page switch and a hover cost: the window drawn into a DIB, no window, the demo source. CPU only (the draw and the
/// copy out of the GPU); the live window's numbers are `--bench hover` and the others of the shared benchmark.
fn bench_pages(light: bool) -> i32 {
    use std::time::Instant;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    use winrust_ui::{
        core::Core,
        frame::Button,
        gfx::{Gfx, Surface},
    };
    // SAFETY: COM for WIC on this thread, once.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    winrust_common::style::set_light(light);
    let scale = 1.0;
    let (w, h) = (1000.0f32, 720.0f32);
    let Ok(mut g) = Gfx::new(scale) else { return 1 };
    let (app, _d) = settings("");
    let mut core = Core::new(Box::new(app), (w, h), scale, 0);
    let mut surf = Surface::new();
    let mut t = 1_000_000u64;
    // (ok, the draw alone, the draw and the copy out of the GPU)
    let mut frame = |core: &mut Core, g: &mut Gfx, t: u64| {
        let t0 = Instant::now();
        let mut draw = 0.0;
        let ok = g
            .paint(&mut surf, w as i32, h as i32, |c| {
                let t1 = Instant::now();
                core.draw(c, t);
                draw = t1.elapsed().as_secs_f64() * 1000.0;
            })
            .is_ok();
        (ok, draw, t0.elapsed().as_secs_f64() * 1000.0)
    };
    for _ in 0..3 {
        t += 400;
        frame(&mut core, &mut g, t);
    }
    let (mut pages, mut hovers, mut pages_all, mut hovers_all) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for _ in 0..12 {
        for p in (1..crate::PAGES).chain([0]) {
            t += 600;
            let Some((x, y)) = core.hits().get(crate::app::ID_NAV + p as winrust_ui::frame::Id).map(|h| (h.r.cx(), h.r.cy())) else { return 1 };
            core.pointer_move(x, y, t);
            core.down(Button::Left, x, y, t);
            core.up(Button::Left, x, y, t);
            core.take_host();
            let (ok, ms, all) = frame(&mut core, &mut g, t);
            if !ok {
                return 1;
            }
            pages.push(ms);
            pages_all.push(all);
            // the pointer walks down the rows: every step moves a hover
            for k in 0..20 {
                t += 8;
                core.pointer_move(500.0 + k as f32 * 5.0, 130.0 + k as f32 * 25.0, t);
                let (_, ms, all) = frame(&mut core, &mut g, t);
                hovers.push(ms);
                hovers_all.push(all);
            }
        }
    }
    // 400 programs on the Apps page, scrolled by the wheel: only the lines in view are drawn
    let (app, _d) = settings("apps-many");
    let mut core = Core::new(Box::new(app), (w, h), scale, 0);
    let (mut scrolls, mut scrolls_all) = (Vec::new(), Vec::new());
    for _ in 0..3 {
        t += 400;
        frame(&mut core, &mut g, t);
    }
    core.pointer_move(600.0, 400.0, t);
    for k in 0..300 {
        t += 8;
        core.wheel(0.0, if (k / 100) % 2 == 0 { -0.4 } else { 0.4 }, Default::default(), t);
        let (_, ms, all) = frame(&mut core, &mut g, t);
        scrolls.push(ms);
        scrolls_all.push(all);
    }
    let (a, b, c, d) = (stats(&mut pages), stats(&mut hovers), stats(&mut pages_all), stats(&mut hovers_all));
    let (e, f) = (stats(&mut scrolls), stats(&mut scrolls_all));
    println!("ms per frame at scale {scale}, {} theme, no window (the draw alone, then with the copy of the frame out of the GPU into a DIB)", if light { "light" } else { "dark" });
    println!("scenario            |  mean    p95    max");
    println!("page switch, draw   | {:6.3} {:6.3} {:6.3}   ({} frames)", a.0, a.1, a.2, pages.len());
    println!("page switch, + copy | {:6.3} {:6.3} {:6.3}", c.0, c.1, c.2);
    println!("hover, draw         | {:6.3} {:6.3} {:6.3}   ({} frames)", b.0, b.1, b.2, hovers.len());
    println!("hover, + copy       | {:6.3} {:6.3} {:6.3}", d.0, d.1, d.2);
    println!("scroll 400, draw    | {:6.3} {:6.3} {:6.3}   ({} frames)", e.0, e.1, e.2, scrolls.len());
    println!("scroll 400, + copy  | {:6.3} {:6.3} {:6.3}", f.0, f.1, f.2);
    0
}
