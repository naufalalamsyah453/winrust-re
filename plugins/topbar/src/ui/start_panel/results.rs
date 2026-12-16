//! The launcher with a query typed, as in the "Search" design: chips under the field keep the list to one kind (All, Apps, Files,
//! Settings, Actions, each with its count; Tab goes round them), the best match stands in the "Top hit" card with its quick
//! buttons, and under it the sections: apps in tiles, settings and files in cards, actions in chips. A setting that is a switch
//! (Dark mode, Do not disturb) turns where it stands.
//!
//! Everything listed is the machine's own: the apps of the launcher's own list, the files opened last and what the rust-search
//! service answers for the query, the pages of Settings and the switches of Quick settings, and the few things the bar can do
//! itself (a screenshot, lock, sleep, restart, shut down, a new desktop). The chips also offer the query itself: run it as a
//! command when it is one, search the web for it, ask Claude about it when Claude is installed. How a query is scored and
//! arranged is in `query.rs`.
use super::query::{self, Cand, Hit, Kind};
use super::*;

/// The field and the list are this wide (the design's 720) where the screen has the room.
pub(super) const LIST_W: f32 = 720.0;
const TOP_H: f32 = 80.0;
/// A section's caption: the space over it, its height, the space under it.
const HEAD: (f32, f32, f32) = (18.0, 22.0, 8.0);
const APP_ROW: f32 = 104.0;
/// A card and a chip: the height, the gap to the next.
const CARD: (f32, f32) = (56.0, 8.0);
const CHIP: (f32, f32) = (36.0, 8.0);
const PILL_H: f32 = 30.0;
/// The list's window fades out over this much of its edge where the list goes on beyond it (the design's 26 px mask); the
/// 30 under the last row let it be scrolled clear of that.
const FADE: f32 = 26.0;
/// The room "nothing matches" takes over the list: the picture, two lines and the space around them.
const NONE_H: f32 = 159.0;

/// Where the web is searched: the address the query is added to, opened in the default browser.
pub(super) const WEB: &str = "https://www.bing.com/search?q=";
/// Claude's own address for a new chat with a question in it.
pub(super) const CLAUDE: &str = "claude://claude.ai/new?q=";

const G_ALL: &str = "M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z";
const G_APPS: &str = "M5 5h5v5H5zM14 5h5v5h-5zM5 14h5v5H5zM14 14h5v5h-5z";
const G_FILES: &str = "M6 3h8l4.5 4.5V21H6zM14 3v4.5h4.5";
const G_BOLT: &str = "M13 3L5 14h6l-1 7 8-11h-6z";
const G_SNIP: &str = "M6 9a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM6 21a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM8.1 7.9L20 20M8.1 16.1L20 4";
const G_GLOBE: &str = "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM3 12h18M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18";
const G_SPARKLE: &str = "M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8zM19 16l.8 2.2L22 19l-2.2.8L19 22l-.8-2.2L16 19l2.2-.8z";
const G_BELL_OFF: &str = "M6 16V11a6 6 0 0 1 9.5-4.9M18 11v5l1.5 2h-15M10 20.5a2 2 0 0 0 4 0M3 3l18 18";
const G_PLANE: &str = "M10.5 3.5a1.5 1.5 0 0 1 3 0V9l7 4v2l-7-2v4.5l2 1.5V20.5l-3.5-1-3.5 1V19l2-1.5V13l-7 2v-2l7-4z";
const G_LEAF: &str = "M5 19c0-8 5-13 14-14 0 9-5 14-13 14zM5 19l7-7";
const G_HOTSPOT: &str = "M12 13a1 1 0 1 0 0-2 1 1 0 0 0 0 2zM8.5 15.5a5 5 0 0 1 0-7M15.5 8.5a5 5 0 0 1 0 7M5.6 18.4a9 9 0 0 1 0-12.8M18.4 5.6a9 9 0 0 1 0 12.8";
/// The Enter key's bent arrow (the design's `↵`, which the bar's font draws too small to read).
const G_ENTER: &str = "M19 6v6a2 2 0 0 1-2 2H6M10 10l-4 4 4 4";

/// A setting the bar can turn by itself: the tiles of Quick settings, and Do not disturb of the notification centre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Switch {
    Bluetooth,
    Wifi,
    Airplane,
    Saver,
    Dark,
    Hotspot,
    Night,
    Dnd,
}

/// Something the bar does itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Sys {
    Shot,
    Lock,
    Sleep,
    Restart,
    ShutDown,
    NewDesk,
}

/// What a found thing does.
#[derive(Clone)]
pub(super) enum Do {
    App(App),
    File { path: String, dir: bool },
    /// A page of Settings, by its address.
    Page(&'static str),
    /// A switch, the state it was last read in (`None`: unknown) and the page it lives on.
    Switch(Switch, Option<bool>, &'static str),
    Sys(Sys),
    /// The query itself: run as a command, searched on the web, asked of Claude.
    Run(String),
    Web(String),
    Claude(String),
}

/// How a found thing is opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum How {
    /// Enter, a click.
    Open,
    /// Ctrl+Enter: a file or an app is shown in its folder, a switch's page opens.
    Second,
    /// Ctrl+Shift+Enter: as administrator.
    Admin,
}

/// What the list knows of a found thing besides its name.
#[derive(Clone)]
pub(super) struct Thing {
    /// The line under the name: an app's folder, a file's, a setting's page.
    pub(super) sub: String,
    /// A value at the card's right end ("64%"), or when a file was opened last.
    extra: String,
    glyph: &'static str,
    /// The colour of its tile; 0: the plain one.
    tint: u32,
    pub(super) what: Do,
}

impl Thing {
    fn new(sub: impl Into<String>, what: Do) -> Self {
        Self { sub: sub.into(), extra: String::new(), glyph: "", tint: 0, what }
    }

    fn tile(self, glyph: &'static str, tint: u32) -> Self {
        Self { glyph, tint, ..self }
    }
}

impl Switch {
    fn bit(self) -> u8 {
        1 << self as u8
    }

    /// What the machine says of it now; `None`: it does not say (a radio that has not answered yet).
    fn read(self) -> Option<bool> {
        match self {
            Self::Bluetooth => crate::quick::bluetooth(),
            // the radio itself: a radio that is on and connected to nothing is on
            Self::Wifi => crate::quick::wifi_radio_on(),
            Self::Airplane => crate::quick::airplane(),
            Self::Saver => Some(crate::quick::energy_saver()),
            Self::Dark => Some(!style::light()),
            Self::Hotspot => crate::quick::hotspot(),
            Self::Night => crate::quick::night_light(),
            Self::Dnd => Some(crate::notify::with(|s| s.dnd())),
        }
    }

    /// Turns it, the way its tile in Quick settings does. `None`: it could not be turned from here, and its page was opened.
    fn turn(self, was: Option<bool>, page: &'static str, cx: &mut Cx) -> Option<bool> {
        let on = !was.unwrap_or(false);
        let ask = |cx: &mut Cx| cx.close_then(move || super::content::open_str(page));
        // SAFETY: the calls of the Quick settings tiles, on the bar's own thread.
        unsafe {
            match (self, was) {
                (Self::Bluetooth | Self::Hotspot, None) => {
                    crate::quick::refresh();
                    ask(cx);
                    return None;
                }
                (Self::Bluetooth, _) => crate::quick::set(false, on),
                (Self::Wifi, _) => crate::wifi_radio(on),
                (Self::Airplane, _) => crate::quick::set(true, on),
                (Self::Saver, _) => crate::quick::set_energy_saver(on),
                (Self::Dark, _) => {
                    style::toggle_dark_style();
                    crate::theme_changed();
                }
                (Self::Hotspot, _) => crate::quick::set_hotspot(on),
                (Self::Night, _) => {
                    if !crate::quick::set_night_light(on) {
                        ask(cx);
                        return None;
                    }
                }
                (Self::Dnd, _) => crate::ui::notice::toggle_dnd(),
            }
        }
        Some(on)
    }
}

/// What a page of Settings is found by besides its names, the colour of its tile, and the switch it is when it is one.
fn page_extra(uri: &str) -> (u32, &'static str, Option<Switch>) {
    match uri {
        "ms-settings:display" => (0x3b82f6, "screen monitor resolution scale brightness экран монитор разрешение масштаб яркость", None),
        "ms-settings:sound" => (0xe2477a, "volume audio speaker loud громкость динамик аудио", None),
        "ms-settings:nightlight" => (0xf08c1a, "blue light warm eyes тёплый", Some(Switch::Night)),
        "ms-settings:bluetooth" => (0x2563eb, "wireless headphones pair devices наушники устройства", Some(Switch::Bluetooth)),
        "ms-settings:network-wifi" => (0x2f7bf6, "wifi wireless internet network сеть интернет вайфай", Some(Switch::Wifi)),
        "ms-settings:personalization" => (0xf08c1a, "wallpaper background theme colors обои фон тема цвета", None),
        "ms-settings:appsfeatures" => (0x0891b2, "programs uninstall default программы удалить", None),
        "ms-settings:windowsupdate" => (0x0ea5a4, "upgrade patch updates обновления", None),
        "ms-settings:powersleep" => (0x2f9e5b, "sleep performance saver сон производительность", None),
        "ms-settings:storagesense" => (0x0d9488, "disk space drive диск место", None),
        "ms-settings:privacy" => (0x64748b, "security camera microphone location безопасность камера микрофон", None),
        "ms-settings:regionlanguage" => (0x64748b, "layout input раскладка ввод", None),
        "ms-settings:dateandtime" => (0x64748b, "clock zone часы часовой пояс", None),
        _ => (0x64748b, "version system pc версия система", None),
    }
}

impl Do {
    /// What it is, whatever place of the list it stands at: the list is made again while it is shown, and what the keys are
    /// on is found again by this.
    pub(super) fn id(&self) -> String {
        match self {
            Self::App(a) => format!("app:{}", key_of(a)),
            Self::File { path, .. } => format!("file:{path}"),
            Self::Page(uri) => format!("page:{uri}"),
            Self::Switch(sw, ..) => format!("switch:{sw:?}"),
            Self::Sys(sys) => format!("sys:{sys:?}"),
            Self::Run(_) => "run".to_string(),
            Self::Web(_) => "web".to_string(),
            Self::Claude(_) => "claude".to_string(),
        }
    }
}

/// What is known of the word a typed command begins with: the word, and whether the shell would run it (`None`: being asked).
static COMMAND: std::sync::Mutex<(String, Option<bool>)> = std::sync::Mutex::new((String::new(), None));
static COMMAND_ASK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// Counts the answers: a launcher that sees it change makes its list again.
static COMMAND_DONE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The word of what was typed that would be the program: the first one, or all of a part in double quotes (without them).
pub(super) fn command_word(q: &str) -> Option<String> {
    let q = q.trim();
    let word = match q.strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or(""),
        None => q.split_whitespace().next().unwrap_or(""),
    };
    (!word.trim().is_empty()).then(|| word.trim().to_string())
}

/// Would the shell run it? Its name is on PATH, or it is a path that exists. This looks at the disk, and at the network for a
/// share or a mapped drive, which can take as long as a dead server likes: only ever off the bar's thread (`ask_command`).
fn runnable(word: &str) -> bool {
    let plain = crate::expand_env(word);
    if plain.contains(['\\', '/', ':']) {
        return std::path::Path::new(&plain).exists();
    }
    // SAFETY: a lookup on PATH.
    unsafe { crate::resolve_cmd(word) != plain }
}

/// Finds out, off the bar's thread and after a short pause in the typing, whether what is typed begins with a command; the
/// launcher is painted again when it is known (its "Run" chip appears then).
pub(super) fn ask_command(q: &str) {
    use std::sync::atomic::Ordering::Relaxed;
    let Some(word) = command_word(q) else { return };
    {
        let mut known = COMMAND.lock().unwrap();
        if known.0 == word {
            return; // asked already: the arguments typed after it change nothing, and do not call the asking off
        }
        *known = (word.clone(), None);
    }
    let turn = COMMAND_ASK.fetch_add(1, Relaxed) + 1;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(120));
        if COMMAND_ASK.load(Relaxed) != turn {
            let mut known = COMMAND.lock().unwrap();
            if known.0 == word && known.1.is_none() {
                known.0.clear(); // typed on: whoever asks for this word again starts anew
            }
            return;
        }
        let yes = runnable(&word);
        let mut known = COMMAND.lock().unwrap();
        if known.0 == word {
            known.1 = Some(yes);
            drop(known);
            COMMAND_DONE.fetch_add(1, Relaxed);
            super::super::panel::refresh();
        }
    });
}

/// What `ask_command` has found out about what is typed; `None`: nothing yet.
pub(super) fn command_known(q: &str) -> Option<bool> {
    let known = COMMAND.lock().unwrap();
    command_word(q).filter(|w| *w == known.0).and(known.1)
}

/// An answer has come since the list was made at count `seen`.
pub(super) fn command_changed(seen: u32) -> bool {
    COMMAND_DONE.load(std::sync::atomic::Ordering::Relaxed) != seen
}

/// Says what the answer about a word is (the tests: nothing is looked up).
#[cfg(test)]
pub(super) fn set_command(word: &str, yes: bool) {
    *COMMAND.lock().unwrap() = (word.to_string(), Some(yes));
}

/// `q` with everything but letters and digits written as `%XX`, for an address.
fn escaped(q: &str) -> String {
    q.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// The address that hands the query to a service (`WEB`, `CLAUDE`): the query written so that nothing in it means anything
/// to a command line or to the address itself (a space, `&`, `"`, `%`, `#`, letters of any alphabet), and no longer than an
/// address may be (2000 in all): what does not fit is left off at a whole character.
pub(super) fn link(base: &str, q: &str) -> String {
    let mut out = String::from(base);
    for ch in q.trim().chars() {
        let part = escaped(ch.encode_utf8(&mut [0; 4]));
        if out.len() + part.len() > 2000 {
            break;
        }
        out.push_str(&part);
    }
    out
}

/// Where Claude's address (`claude:`) is registered when Claude is installed: for the user, for the machine, and the two as
/// Windows merges them. The merged view alone is not asked: a process sees it as it was when it first looked, and the bar
/// starts before much else at sign-in.
const CLAUDE_KEYS: [&str; 3] = [r"HKCU\Software\Classes\claude\shell\open\command", r"HKLM\SOFTWARE\Classes\claude\shell\open\command", r"HKCR\claude\shell\open\command"];
/// Claude's package among the apps (`shell:AppsFolder\Claude_pzs8sxrjxfjjc!Claude`), lower case.
const CLAUDE_APP: &str = "claude_pzs8sxrjxfjjc!";

/// Is Claude installed? Its address is registered (`key_exists` says whether a registry key is there), or its package is
/// among the apps of the launcher's list.
pub(super) fn has_claude(key_exists: impl Fn(&str) -> bool, apps: &[App]) -> bool {
    CLAUDE_KEYS.iter().any(|k| key_exists(k)) || apps.iter().any(|a| key_of(a).to_lowercase().contains(CLAUDE_APP))
}

/// A section's title; `None` is the chips.
fn title_of(kind: Option<Kind>) -> &'static str {
    match kind {
        Some(Kind::App) => t!("Приложения", "Apps", ja: "アプリ", pt: "Aplicativos", zh: "应用"),
        Some(Kind::File) => t!("Файлы", "Files", ja: "ファイル", pt: "Arquivos", zh: "文件"),
        Some(Kind::Setting) => t!("Параметры", "Settings", ja: "設定", pt: "Configurações", zh: "设置"),
        Some(Kind::Action) | None => t!("Действия", "Actions", ja: "アクション", pt: "Ações", zh: "操作"),
    }
}

impl StartPanel {
    // ---- what there is to find ----


    /// A switch as it stands: the machine's, or the made-up machine's own.
    fn switch_on(&self, sw: Switch) -> Option<bool> {
        if self.fixed { Some(if sw == Switch::Dark { !style::light() } else { self.demo_on & sw.bit() != 0 }) } else { sw.read() }
    }

    /// Everything a query is tried on.
    fn cands(&self) -> Vec<Cand<Thing>> {
        let cand = |kind, name: &str, kw: String, floor, what| Cand { kind, name: name.to_string(), kw, floor, what };
        let mut v = Vec::with_capacity(self.base.len() + self.recent.len() + 32);
        // the apps of the launcher's own list; one that lives in a folder says which
        let folders: HashMap<String, &str> =
            self.tabs.all.iter().filter_map(|it| if let Item::Folder(f) = it { Some(f) } else { None }).flat_map(|f| f.apps.iter().map(move |a| (a.to_lowercase(), f.name.as_str()))).collect();
        let app = t!("Приложение", "App", ja: "アプリ", pt: "App", zh: "应用");
        for a in &self.base {
            let kind = if apps::steam_id(&a.path).is_some() { apps::steam_game_label() } else { app };
            let sub = folders.get(&key_of(a).to_lowercase()).map_or_else(|| kind.to_string(), |f| tf!("В папке «{}»", "In {}", ja: "{} 内", pt: "Em {}", zh: "在 {} 中", f));
            v.push(cand(Kind::App, &a.name, String::new(), 0, Thing::new(sub, Do::App(a.clone()))));
        }
        // the classic panels Windows' own search finds (#307), by their names in every language and their file; one the list has
        // already (pinned, or a shortcut of the same name) is not there twice. The made-up machine has none.
        if !self.fixed {
            for a in apps::loose_apps(&self.query) {
                if !self.base.iter().any(|b| b.path == a.path) {
                    let name = a.name.clone();
                    v.push(cand(Kind::App, &name, String::new(), 0, Thing::new(app, Do::App(a))));
                }
            }
            let panel = t!("Панель управления", "Control Panel", ja: "コントロール パネル", pt: "Painel de Controle", zh: "控制面板");
            for a in apps::panels() {
                if self.base.iter().any(|b| b.path == a.path || b.name.eq_ignore_ascii_case(&a.name)) {
                    continue;
                }
                let path = String::from_utf16_lossy(&a.path[..a.path.iter().position(|&c| c == 0).unwrap_or(a.path.len())]).to_lowercase();
                let kw = apps::CLASSIC.iter().find(|c| path.ends_with(&format!(r"\{}", c.5))).map_or_else(String::new, |c| format!("{} {} {} {} {} {}", c.0, c.1, c.2, c.3, c.4, c.5));
                let name = a.name.clone();
                v.push(cand(Kind::App, &name, kw, 0, Thing::new(panel, Do::App(a))));
            }
        }
        // the files opened last, then what the search service has answered for this very query
        let mut seen = std::collections::HashSet::new();
        for r in &self.recent {
            if seen.insert(r.path.to_lowercase()) {
                let what = Thing { extra: r.when.clone(), ..Thing::new(find::parent_of(&r.path), Do::File { path: r.path.clone(), dir: r.dir }) };
                v.push(cand(Kind::File, &r.name, String::new(), 0, what));
            }
        }
        for (path, dir) in find::files(&self.query.trim().to_lowercase()).0 {
            if seen.insert(path.to_lowercase()) {
                let name = std::path::Path::new(&path).file_name().map_or_else(|| path.clone(), |n| n.to_string_lossy().to_string());
                v.push(cand(Kind::File, &name, String::new(), 300, Thing::new(find::parent_of(&path), Do::File { path, dir })));
            }
        }
        // the pages of Settings; three of them are switches, and Sound says how loud it is
        let settings = title_of(Some(Kind::Setting));
        for p in find::PAGES {
            let (tint, kw, switch) = page_extra(p.5);
            // Wi-Fi is a switch only while its radio's state is known: turning a radio "on" on a guess could turn it off
            let what = match switch.map(|s| (s, self.switch_on(s))) {
                Some((Switch::Wifi, None)) | None => Do::Page(p.5),
                Some((s, on)) => Do::Switch(s, on, p.5),
            };
            let volume = if self.fixed { 64 } else { crate::VOL.get().0 };
            let extra = if p.5 == "ms-settings:sound" && volume >= 0 { format!("{volume}%") } else { String::new() };
            let name = t!(p.0, p.1, ja: p.2, pt: p.3, zh: p.4);
            v.push(cand(Kind::Setting, name, format!("{} {} {} {} {} {kw}", p.0, p.1, p.2, p.3, p.4), 0, Thing { extra, ..Thing::new(settings, what).tile(p.6, tint) }));
        }
        // the other switches of Quick settings and of the notification centre, each with the page it lives on
        let (look, net, power) = (find::PAGES[5], find::PAGES[4], find::PAGES[9]);
        let page = |p: (&'static str, &'static str, &'static str, &'static str, &'static str, &'static str, &'static str)| t!(p.0, p.1, ja: p.2, pt: p.3, zh: p.4);
        let switches: [(Switch, &str, &str, &'static str, &'static str, u32, &str); 5] = [
            (Switch::Dark, t!("Тёмная тема", "Dark mode", ja: "ダーク モード", pt: "Modo escuro", zh: "深色模式"), page(look), "ms-settings:colors", crate::menus::MOON, 0x4f46e5, "theme appearance light night style тема оформление светлая стиль"),
            (Switch::Dnd, t!("Не беспокоить", "Do not disturb", ja: "応答不可", pt: "Não perturbe", zh: "请勿打扰"), t!("Уведомления", "Notifications", ja: "通知", pt: "Notificações", zh: "通知"), "ms-settings:notifications", G_BELL_OFF, 0xc026d3, "focus quiet silence notifications dnd уведомления тишина"),
            (Switch::Airplane, t!("Авиарежим", "Airplane mode", ja: "機内モード", pt: "Modo avião", zh: "飞行模式"), page(net), "ms-settings:network-airplanemode", G_PLANE, 0x64748b, "flight radio самолёт полёт"),
            (Switch::Saver, t!("Экономия энергии", "Energy saver", ja: "省エネ", pt: "Economia de energia", zh: "节能模式"), page(power), "ms-settings:batterysaver", G_LEAF, 0x2f9e5b, "battery power saving батарея заряд"),
            (Switch::Hotspot, t!("Точка доступа", "Mobile hotspot", ja: "モバイル ホットスポット", pt: "Hotspot móvel", zh: "移动热点"), page(net), "ms-settings:network-mobilehotspot", G_HOTSPOT, 0x2f7bf6, "share internet tethering раздать интернет"),
        ];
        for (sw, name, sub, uri, glyph, tint, kw) in switches {
            v.push(cand(Kind::Setting, name, kw.to_string(), 0, Thing::new(sub, Do::Switch(sw, self.switch_on(sw), uri)).tile(glyph, tint)));
        }
        // what the bar does itself
        let mut acts = vec![
            (Sys::Shot, t!("Сделать снимок экрана", "Take a screenshot", ja: "スクリーンショットを撮る", pt: "Fazer uma captura de tela", zh: "截取屏幕"), G_SNIP, "snip capture print screen screenshot скриншот снимок"),
            (Sys::Lock, t!("Блокировка", "Lock", ja: "ロック", pt: "Bloquear", zh: "锁定"), crate::menus::LOCK, "lock screen заблокировать экран"),
            (Sys::Sleep, t!("Сон", "Sleep", ja: "スリープ", pt: "Suspender", zh: "睡眠"), crate::menus::MOON, "suspend спящий режим"),
            (Sys::Restart, t!("Перезагрузка", "Restart", ja: "再起動", pt: "Reiniciar", zh: "重启"), icons::RESTART, "reboot перезагрузить"),
            (Sys::ShutDown, t!("Завершение работы", "Shut down", ja: "シャットダウン", pt: "Desligar", zh: "关机"), icons::POWER, "power off turn выключить"),
        ];
        if self.can_add_desk && !self.desks.is_empty() {
            acts.push((Sys::NewDesk, t!("Новый рабочий стол", "New desktop", ja: "新しいデスクトップ", pt: "Nova área de trabalho", zh: "新建桌面"), icons::TASK_VIEW, "virtual workspace виртуальный"));
        }
        for (sys, name, glyph, kw) in acts {
            v.push(cand(Kind::Action, name, kw.to_string(), 0, Thing::new("", Do::Sys(sys)).tile(glyph, 0)));
        }
        v
    }

    /// Is what was typed a command the shell would run ("ping 1.1.1.1", "%appdata%", a path)? What `ask_command` has found out
    /// about its first word so far: until it has answered, it is not. The made-up machine knows a few by name.
    fn is_command(&self, q: &str) -> bool {
        if self.fixed {
            return command_word(q).is_some_and(|w| ["git", "npm", "ping", "cmd", "ipconfig", "winget", "cargo", "python"].contains(&w.to_lowercase().as_str()));
        }
        command_known(q) == Some(true)
    }

    /// The chips of the query itself: run it (`forced`: it was typed after `>`, or it is a command), search the web for it,
    /// ask Claude about it.
    fn tail(&self, q: &str, forced: bool) -> Vec<Hit<Thing>> {
        let hit = |name: String, thing: Thing| Hit { kind: Kind::Action, name, hits: Vec::new(), score: 0, what: thing };
        let mut v = Vec::new();
        if q.is_empty() {
            return v;
        }
        if forced || self.is_command(q) {
            v.push(hit(tf!("Запустить «{}»", "Run “{}”", ja: "「{}」を実行", pt: "Executar “{}”", zh: "运行“{}”", q), Thing::new("", Do::Run(q.to_string())).tile(TERMINAL, 0)));
        }
        v.push(hit(tf!("Искать «{}» в интернете", "Search the web for “{}”", ja: "「{}」をウェブで検索", pt: "Pesquisar “{}” na web", zh: "在网上搜索“{}”", q), Thing::new("", Do::Web(q.to_string())).tile(G_GLOBE, 0x22a6c9)));
        if self.claude {
            v.push(hit(tf!("Спросить Claude о «{}»", "Ask Claude about “{}”", ja: "「{}」について Claude に聞く", pt: "Perguntar ao Claude sobre “{}”", zh: "向 Claude 询问“{}”", q), Thing::new("", Do::Claude(q.to_string())).tile(G_SPARKLE, 0xd97757)));
        }
        v
    }

    /// Finds what the query asks for and lays the list out under the field.
    pub(super) fn found(&mut self) {
        let q = self.query.trim().to_string();
        self.alt = None;
        if q.is_empty() || self.picking.is_some() {
            (self.found, self.scope) = (query::Found::default(), None);
            self.spots.clear();
            self.heads.clear();
            return;
        }
        self.files_seen = find::files(&q.to_lowercase()).1;
        self.cmd_seen = COMMAND_DONE.load(std::sync::atomic::Ordering::Relaxed);
        let (hits, tail) = match q.strip_prefix('>') {
            Some(cmd) => (Vec::new(), self.tail(cmd.trim(), true)),
            None => {
                let mut hits = query::search(self.cands(), &q);
                // the same keys in the other layout, when it is they that say something ("еуд" is "tel")
                let other = apps::flip_layout(&q.to_lowercase());
                if other != q.to_lowercase() && hits.first().is_none_or(|h| h.score < 600) {
                    let flipped = query::search(self.cands(), &other);
                    if flipped.first().is_some_and(|h| h.score >= 700) {
                        (hits, self.alt) = (flipped, Some(other));
                    }
                }
                (hits, self.tail(&q, false))
            }
        };
        self.found = query::arrange(hits, self.scope, tail);
        self.sel = self.sel.min(self.found.flat.len().saturating_sub(1));
        if !self.fixed {
            apps::warm_icons(self.found.flat.iter().filter_map(|h| if let Do::App(a) = &h.what.what { Some(a.path.clone()) } else { None }));
        }
        self.lay_list();
    }

    /// Makes the list again for the same query (the file service has answered, a switch has settled, the app list changed):
    /// things may stand elsewhere now, and the keys stay on the thing they were on, not on its old place. Gone: the first.
    pub(super) fn refound(&mut self) {
        let was = self.found.flat.get(self.sel).map(|h| h.what.what.id());
        self.found();
        self.sel = was.and_then(|id| self.found.flat.iter().position(|h| h.what.what.id() == id)).unwrap_or(0);
    }

    /// Keeps the list to one kind (`None`: everything), from its first item.
    pub(super) fn set_scope(&mut self, scope: Option<Kind>) {
        (self.scope, self.sel, self.list_scroll) = (scope, 0, 0.0);
        self.found();
    }

    /// The query matched nothing of the machine (the chips of the query itself may still be there).
    pub(super) fn nothing(&self) -> bool {
        self.searching() && !self.found.top && self.found.secs.iter().all(|s| s.kind.is_none() && s.n == 0) && !self.query.trim_start().starts_with('>')
    }

    // ---- where things stand ----

    /// The field of the "Search" design: 720 wide, 24 under the desktops.
    pub(super) fn wide_field(&self) -> Rect {
        let f = self.lay.field();
        let w = LIST_W.min(self.lay.area.w - 32.0);
        Rect::new(self.lay.cx - w / 2.0, f.y - if self.lay.desks { 4.0 } else { 0.0 }, w, f.h)
    }

    /// The field where it stands now: the wide one while a query is typed.
    pub(super) fn field(&self) -> Rect {
        if self.searching() { self.wide_field() } else { self.lay.field() }
    }

    fn pills_y(&self) -> f32 {
        let f = self.field();
        f.y + f.h + 10.0
    }

    /// The window the list scrolls in: from under the chips down 500, or to the foot.
    pub(super) fn list_view(&self) -> Rect {
        let f = self.field();
        let top = self.pills_y() + PILL_H + if self.alt.is_some() { 40.0 } else { 0.0 } + 8.0;
        let bottom = (top + 500.0).min(self.lay.foot().y - 8.0);
        Rect::new(f.x - 8.0, top, f.w + 16.0, (bottom - top).max(0.0))
    }

    pub(super) fn list_scroll_max(&self) -> f32 {
        (self.list_h - self.list_view().h).max(0.0)
    }

    /// Where every item of the list stands (`spots`, in the list's own coordinates: 0 is the top of its window before the
    /// scroll), and every section's caption.
    pub(super) fn lay_list(&mut self) {
        let f = self.field();
        let (x0, w) = (f.x, f.w);
        let mut y = 6.0 + if self.nothing() { NONE_H } else { 0.0 };
        let mut spots = Vec::with_capacity(self.found.flat.len());
        self.heads.clear();
        if self.found.top {
            spots.push(Rect::new(x0, y, w, TOP_H));
            y += TOP_H;
        }
        for sec in &self.found.secs {
            y += HEAD.0;
            self.heads.push(y);
            y += HEAD.1 + HEAD.2;
            let n = sec.items.len();
            match sec.kind {
                Some(Kind::App) => {
                    let cols = (((w + 8.0) / 90.0).floor() as usize).clamp(1, 8);
                    let cw = (w + 8.0) / cols as f32;
                    spots.extend((0..n).map(|i| Rect::new(x0 - 4.0 + (i % cols) as f32 * cw, y + (i / cols) as f32 * APP_ROW, cw, APP_ROW)));
                    y += n.div_ceil(cols) as f32 * APP_ROW;
                }
                Some(_) => {
                    let cols = (((w + CARD.1) / 210.0).floor() as usize).clamp(1, 3);
                    let cw = (w - (cols - 1) as f32 * CARD.1) / cols as f32;
                    spots.extend((0..n).map(|i| Rect::new(x0 + (i % cols) as f32 * (cw + CARD.1), y + (i / cols) as f32 * (CARD.0 + CARD.1), cw, CARD.0)));
                    y += n.div_ceil(cols) as f32 * (CARD.0 + CARD.1) - CARD.1;
                }
                None => {
                    // the chips run on and wrap; a chip is as wide as its name (300 at most)
                    let (mut x, mut row) = (0.0, 0.0);
                    for hit in &self.found.flat[sec.items.clone()] {
                        let cw = (6.0 + 24.0 + 8.0 + self.text_w(&hit.name).min(300.0) + 14.0).ceil().min(w);
                        if x > 0.0 && x + cw > w {
                            (x, row) = (0.0, row + 1.0);
                        }
                        spots.push(Rect::new(x0 + x, y + row * (CHIP.0 + CHIP.1), cw, CHIP.0));
                        x += cw + CHIP.1;
                    }
                    y += (row + 1.0) * (CHIP.0 + CHIP.1) - CHIP.1;
                }
            }
        }
        self.spots = spots;
        self.list_h = y + 30.0;
        self.list_scroll = self.list_scroll.clamp(0.0, self.list_scroll_max());
    }

    /// How much of the window's lower and upper edge fades out (`FADE`) while there is more of the list beyond it.
    pub(super) fn list_fades(&self, scroll: f32) -> (f32, f32) {
        let fade = FADE.min(self.list_view().h / 6.0);
        if self.list_scroll_max() <= 0.0 { (0.0, 0.0) } else { (scroll.clamp(0.0, fade), fade) }
    }

    /// Scrolls the list until the item the keys are on is whole in its window, clear of the edges that fade: going up, with
    /// the caption of its section when it stands under one; going down, with the room under it.
    pub(super) fn reveal_sel(&mut self) {
        let (v, Some(r)) = (self.list_view(), self.spots.get(self.sel).copied()) else { return };
        // the caption over the item's row, when the row is the first of its section
        let head = self.found.secs.iter().zip(&self.heads).find(|(s, _)| s.items.contains(&self.sel)).map(|(s, &y)| (self.spots[s.items.start].y, y));
        let top = match head {
            Some((first_row, y)) if first_row == r.y => y,
            _ => r.y,
        };
        let fade = FADE.min(v.h / 6.0);
        if r.h + 2.0 * fade > v.h {
            self.list_scroll = r.y - fade;
        } else if top - fade < self.list_scroll {
            self.list_scroll = top - fade - 4.0;
        } else if r.y + r.h + fade > self.list_scroll + v.h {
            self.list_scroll = r.y + r.h + fade + 4.0 - v.h;
        }
        self.list_scroll = self.list_scroll.clamp(0.0, self.list_scroll_max());
    }

    /// The wheel over the list.
    pub(super) fn scroll_list(&mut self, up: bool) {
        self.list_scroll = (self.list_scroll + if up { -96.0 } else { 96.0 }).clamp(0.0, self.list_scroll_max());
    }

    /// The quick buttons of the top hit, left of its main one, each with its icon and how it opens the hit: an app as
    /// administrator and in its folder, a file in its folder, a switch on its page of Settings.
    pub(super) fn quick(&self) -> Vec<(&'static str, How)> {
        match self.found.flat.first().filter(|_| self.found.top).map(|h| &h.what.what) {
            Some(Do::App(a)) if apps::steam_id(&a.path).is_some() => vec![(G_FOLDER, How::Second)],
            Some(Do::App(a)) if self.fixed || apps::is_file(a) => vec![(G_SHIELD, How::Admin), (G_FOLDER, How::Second)],
            Some(Do::File { .. }) => vec![(G_FOLDER, How::Second)],
            Some(Do::Switch(..)) => vec![(icons::GEAR, How::Second)],
            _ => Vec::new(),
        }
    }

    /// The top hit's main button and its quick ones, in the list's coordinates.
    fn top_buttons(&self) -> (Rect, Vec<Rect>) {
        let Some(r) = self.spots.first().copied().filter(|_| self.found.top) else { return (Rect::new(0.0, 0.0, 0.0, 0.0), Vec::new()) };
        let go = Rect::new(r.x + r.w - 16.0 - self.go_w, r.cy() - 18.0, self.go_w, 36.0);
        let n = self.quick().len();
        let x = go.x - 6.0 - n as f32 * 32.0 - n.saturating_sub(1) as f32 * 4.0;
        (go, (0..n).map(|i| Rect::new(x + i as f32 * 36.0, r.cy() - 16.0, 32.0, 32.0)).collect())
    }

    /// "Show all" at the right end of section `s`'s caption.
    fn more_rect(&self, s: usize) -> Rect {
        let f = self.field();
        Rect::new(f.x + f.w - 2.0 - self.more_w, self.heads.get(s).copied().unwrap_or(0.0), self.more_w, HEAD.1)
    }

    /// The item of the search under a point: a filter chip, a quick button, "Show all", something found.
    pub(super) fn list_hit(&self, x: f32, y: f32) -> Option<i32> {
        if let Some(k) = self.pills.iter().position(|r| r.contains(x, y)) {
            return Some(SCOPE + k as i32);
        }
        let v = self.list_view();
        if !v.contains(x, y) {
            return None;
        }
        let y = y - v.y + self.list_scroll;
        if let Some(n) = self.top_buttons().1.iter().position(|r| r.contains(x, y)) {
            return Some(QUICK + n as i32);
        }
        if let Some(s) = (0..self.found.secs.len()).find(|&s| self.found.secs[s].more && self.more_rect(s).contains(x, y)) {
            return Some(MORE + s as i32);
        }
        self.spots.iter().position(|r| r.contains(x, y)).map(|i| RESULT + i as i32)
    }

    // ---- what a found thing does ----

    /// A right click on item `i` of the list: an app (the top hit's card or a tile) opens the menu of a search hit (open, as
    /// administrator, its folder, Start, the tabs, Uninstall); the other kinds have no menu.
    pub(super) fn hit_menu(&mut self, i: usize, at: (f32, f32)) {
        if let Some(Do::App(app)) = self.found.flat.get(i).map(|h| h.what.what.clone()) {
            self.open_menu(MenuOf::Hit(app), at);
        }
    }

    /// Opens item `i` of the list. A switch turns in place and the launcher stays; everything else closes it.
    pub(super) fn run_hit(&mut self, i: usize, how: How, cx: &mut Cx) {
        let Some(what) = self.found.flat.get(i).map(|h| h.what.what.clone()) else { return };
        if let (Do::Switch(sw, was, page), How::Open) = (&what, how) {
            return self.flip(i, *sw, *was, page, cx);
        }
        if self.fixed {
            return cx.close(); // the made-up machine has nothing to start
        }
        let open = super::content::open_str;
        match (what, how) {
            (Do::App(a), How::Admin) if apps::is_file(&a) => cx.close_then(move || apps::launch_admin(&a)),
            (Do::App(a), How::Second) if apps::has_place(&a) => cx.close_then(move || apps::reveal(&a)),
            (Do::App(a), _) => cx.close_then(move || apps::launch(&a)),
            (Do::File { path, .. }, How::Second) => cx.close_then(move || winrust_common::reveal(&path)),
            (Do::File { path, .. }, _) => cx.close_then(move || open(&path)),
            (Do::Page(uri) | Do::Switch(_, _, uri), _) => cx.close_then(move || open(uri)),
            (Do::Sys(Sys::Shot), _) => cx.close_then(|| crate::snip::open(crate::ui::snip::Kind::Shot)),
            (Do::Sys(Sys::Lock), _) => cx.close_then(apps::lock),
            (Do::Sys(Sys::Sleep), _) => cx.close_then(apps::sleep),
            // SAFETY: the bar's own Restart and Shut down buttons: their dialog asks first.
            (Do::Sys(Sys::Restart), _) => cx.close_then(|| unsafe { crate::power_click(crate::POW_R) }),
            // SAFETY: as above.
            (Do::Sys(Sys::ShutDown), _) => cx.close_then(|| unsafe { crate::power_click(crate::POW_S) }),
            (Do::Sys(Sys::NewDesk), _) => {
                let on = self.on_desk.clone();
                cx.close_then(move || on(DeskPick::New));
            }
            (Do::Run(cmd), how) => find::run_typed(&cmd, how == How::Admin, cx),
            (Do::Web(q), _) => cx.close_then(move || open(&link(WEB, &q))),
            (Do::Claude(q), _) => cx.close_then(move || open(&link(CLAUDE, &q))),
        }
    }

    /// Turns the switch of item `i` where it stands: its card shows the new state at once, and reads the machine's a moment
    /// later.
    fn flip(&mut self, i: usize, sw: Switch, was: Option<bool>, page: &'static str, cx: &mut Cx) {
        let now = if self.fixed {
            if sw != Switch::Dark {
                self.demo_on ^= sw.bit();
            }
            Some(!was.unwrap_or(false))
        } else {
            self.reread_at = find::reread_time();
            sw.turn(was, page, cx)
        };
        let Some(on) = now else { return };
        if let Some(hit) = self.found.flat.get_mut(i) {
            hit.what.what = Do::Switch(sw, Some(on), page);
            let text = if on {
                tf!("«{}»: включено", "{} turned on", ja: "{}をオンにしました", pt: "{}: ativado", zh: "已开启{}", hit.name)
            } else {
                tf!("«{}»: выключено", "{} turned off", ja: "{}をオフにしました", pt: "{}: desativado", zh: "已关闭{}", hit.name)
            };
            self.say(text, None);
        }
    }

    // ---- drawing ----

    /// The picture of a found thing in a square of `size` around a point.
    fn draw_thing(&self, c: &mut Canvas<'_>, hit: &Hit<Thing>, (cx, cy): (f32, f32), size: f32) {
        let tile = |c: &mut Canvas<'_>, glyph: &'static str, tint: u32| {
            let r = Rect::new(cx - size / 2.0, cy - size / 2.0, size, size);
            if tint == 0 {
                c.fill(r, size * 0.3, Rgba::white(0.12));
                c.icon(glyph, (cx, cy), size * 0.58, 1.9, INK, 0.0);
            } else {
                c.fill(r, size * 0.3, raw(tint));
                c.inset_edge(r, size * 0.3, 1.0, Rgba::pure_white(0.22));
                c.icon(glyph, (cx, cy), size * 0.58, 1.9, Rgba::pure_white(1.0), 0.0);
            }
        };
        match &hit.what.what {
            Do::App(a) => match self.art(a) {
                art @ Art::Tile(..) => Self::draw_art(c, art, (cx, cy), size),
                art @ Art::Icon(_) => Self::draw_art(c, art, (cx, cy), size * 1.06),
                // the icon thread has not come to it yet (`found` asked it to): the place stays empty until it has, and the
                // panel is painted again then. Never looked up here: a shortcut to a dead share would stop the bar's thread.
                Art::Wait => {}
            },
            Do::File { path, dir } => match (!self.fixed).then(|| apps::image(path)).flatten() {
                Some(img) => c.hicon(img.icon, Rect::new(cx - size * 0.47, cy - size * 0.47, size * 0.94, size * 0.94), 1.0),
                None => {
                    let art = if self.fixed { crate::start_demo::file_art(path) } else { None };
                    let (shape, back, front) = match art {
                        Some(a) => (if a.kind == 2 { IMG_ART } else { DOC_ART }, a.back, a.front),
                        None if *dir => (DIR_ART, 0xd49a2a, 0xf6c453),
                        None => (DOC_ART, 0x6f7486, 0xc9cdd8),
                    };
                    c.glyph(shape.0, (cx, cy), size * 0.9, raw(back));
                    c.glyph(shape.1, (cx, cy), size * 0.9, raw(front));
                }
            },
            _ => tile(c, hit.what.glyph, hit.what.tint),
        }
    }

    /// The colour a found thing lights its card with (`--c`): its tile's, a folder's yellow, else the accent.
    fn tone(&self, hit: &Hit<Thing>, accent: Rgba) -> Rgba {
        match &hit.what.what {
            Do::App(a) => match self.art(a) {
                Art::Tile(_, top, bottom) if top != 0x3d404b => raw(bottom),
                _ => accent,
            },
            Do::File { dir: true, .. } => raw(0xe0a63a),
            Do::File { path, .. } => self.fixed.then(|| crate::start_demo::file_art(path)).flatten().map_or(accent, |a| raw(a.back)),
            _ if hit.what.tint != 0 => raw(hit.what.tint),
            _ => accent,
        }
    }

    /// A name with its matched letters marked: in `strong` (the cards), or underlined in the accent (`under`: the tiles).
    /// A name too long for `r` is cut with an ellipsis and not marked.
    fn draw_name(c: &mut Canvas<'_>, hit: &Hit<Thing>, r: Rect, (font, ink): (Font, Rgba), strong: Option<(Font, Rgba)>, under: Option<Rgba>, align: Align) {
        let name = hit.name.as_str();
        let marks = query::ranges(name, &hit.hits);
        if let Some(line) = under {
            let w = c.measure(name, font);
            c.text_fit(name, r, font, ink, align);
            if w <= r.w {
                let x0 = if matches!(align, Align::Center) { r.cx() - w / 2.0 } else { r.x };
                let at = |c: &mut Canvas<'_>, b: usize| c.text_x(name, font, name[..b].encode_utf16().count());
                for m in marks {
                    let (a, b) = (at(c, m.start), at(c, m.end));
                    c.fill(Rect::new(x0 + a, r.y + r.h, b - a, 2.0), 1.0, line);
                }
            }
            return;
        }
        let Some((bold, lit)) = strong.filter(|_| !marks.is_empty()) else { return c.text_fit(name, r, font, ink, align) };
        // the name in pieces: plain, marked, plain..
        let mut parts: Vec<(&str, bool)> = Vec::new();
        let mut at = 0;
        for m in marks {
            parts.push((&name[at..m.start], false));
            parts.push((&name[m.clone()], true));
            at = m.end;
        }
        parts.push((&name[at..], false));
        parts.retain(|p| !p.0.is_empty());
        let widths: Vec<f32> = parts.iter().map(|&(s, on)| c.measure(s, if on { bold } else { font })).collect();
        if widths.iter().sum::<f32>() > r.w {
            return c.text_fit(name, r, font, ink, align);
        }
        let mut x = r.x;
        for (&(s, on), w) in parts.iter().zip(widths) {
            c.text(s, Rect::new(x, r.y, w + 2.0, r.h), if on { bold } else { font }, if on { lit } else { ink }, Align::Start);
            x += w;
        }
    }

    /// The switch of the design (`.sw`): 34 by 20, the knob at its `on` end.
    fn draw_switch(c: &mut Canvas<'_>, (x, cy): (f32, f32), on: f32, accent: Rgba) {
        let r = Rect::new(x, cy - 10.0, 34.0, 20.0);
        c.fill(r, 10.0, Rgba::white(0.22).mix(accent.accent_fill(), on));
        c.shadow(Rect::new(x + 2.0 + 14.0 * on, cy - 8.0, 16.0, 16.0), 8.0, 1.0, 3.0, Rgba::new(0.0, 0.0, 0.0, 0.3));
        c.circle(x + 10.0 + 14.0 * on, cy, 8.0, Rgba::pure_white(1.0));
    }

    /// The plate of a card or a chip (`.cr`, `.cchip`): quiet, lighter under the pointer, ringed in the accent when chosen.
    fn draw_plate(c: &mut Canvas<'_>, r: Rect, radius: f32, hot: f32, on: f32, accent: Rgba) {
        c.ring(r.inset(-1.0), radius + 1.0, 1.0, Rgba::new(0.0, 0.0, 0.0, 0.3));
        c.fill(r, radius, Rgba::css(16, 17, 24, 0.6).mix(Rgba::css(24, 25, 31, 0.72 + 0.06 * on), hot.max(on)));
        c.ring(r, radius, 1.0, Rgba::white(0.07 * (1.0 - on)));
        c.ring(r, radius, 1.5, accent.alpha(0.7 * on));
    }

    /// The filter chips under the field: All and every kind that has something, each with its count.
    fn draw_pills(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, accent: Rgba) {
        let scopes = self.found.scopes(self.scope);
        let font = Font::new(12.5, 500);
        let items: Vec<(&'static str, &'static str, String)> = scopes
            .iter()
            .map(|s| match s {
                None => (G_ALL, t!("Все", "All", ja: "すべて", pt: "Todos", zh: "全部"), self.found.total().to_string()),
                Some(k) => {
                    let glyph = [G_APPS, G_FILES, icons::GEAR, G_BOLT][Kind::ALL.iter().position(|x| x == k).unwrap_or(0)];
                    (glyph, title_of(Some(*k)), self.found.counts[Kind::ALL.iter().position(|x| x == k).unwrap_or(0)].to_string())
                }
            })
            .collect();
        let widths: Vec<(f32, f32)> = items.iter().map(|(_, label, n)| (c.measure(label, font), c.measure(n, font.tabular()))).collect();
        let total: f32 = widths.iter().map(|(l, n)| (10.0 + 13.0 + 7.0 + l + 7.0 + n + 12.0).ceil()).sum::<f32>() + (items.len() as f32 - 1.0) * 4.0;
        let mut x = (self.lay.cx - total / 2.0).round();
        let y = self.pills_y();
        self.pills.clear();
        for (k, ((glyph, label, n), (lw, nw))) in items.iter().zip(widths).enumerate() {
            let r = Rect::new(x, y, (10.0 + 13.0 + 7.0 + lw + 7.0 + nw + 12.0).ceil(), PILL_H);
            self.pills.push(r);
            let on = scopes[k] == self.scope;
            let hot = f.hover(SCOPE + k as i32, 150, EASE);
            if on {
                c.ring(r.inset(-1.0), 16.0, 1.0, Rgba::new(0.0, 0.0, 0.0, 0.3));
                c.fill(r, 15.0, Rgba::css(16, 17, 24, 0.7));
                c.ring(r, 15.0, 1.0, Rgba::white(0.12));
            } else {
                c.fill(r, 15.0, Rgba::white(0.08 * hot));
            }
            let ink = if on { INK } else { MUTED.mix(INK, hot) };
            c.icon(glyph, (r.x + 10.0 + 6.5, r.cy()), 13.0, 2.0, if on { accent.accent_text() } else { ink.fade(0.75) }, 0.0);
            c.text(label, Rect::new(r.x + 30.0, r.y, lw + 2.0, r.h), font, ink, Align::Start);
            c.text(n, Rect::new(r.x + 30.0 + lw + 7.0, r.y, nw + 2.0, r.h), font.tabular(), DIM, Align::Start);
            x += r.w + 4.0;
        }
    }

    /// The top hit's card (`.cr.top`).
    fn draw_top(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, accent: Rgba) {
        let (Some(hit), Some(r)) = (self.found.flat.first().cloned(), self.spots.first().copied()) else { return };
        let quick = self.quick();
        let verb = match &hit.what.what {
            Do::Switch(_, Some(true), _) => t!("Выключить", "Turn off", ja: "オフにする", pt: "Desativar", zh: "关闭"),
            Do::Switch(..) => t!("Включить", "Turn on", ja: "オンにする", pt: "Ativar", zh: "开启"),
            Do::Sys(_) | Do::Run(_) => t!("Запустить", "Run", ja: "実行", pt: "Executar", zh: "运行"),
            Do::Web(_) => t!("Искать", "Search", ja: "検索", pt: "Pesquisar", zh: "搜索"),
            Do::Claude(_) => t!("Спросить", "Ask", ja: "聞く", pt: "Perguntar", zh: "询问"),
            _ => t!("Открыть", "Open", ja: "開く", pt: "Abrir", zh: "打开"),
        };
        let vf = Font::new(13.0, 600);
        let (vw, kw) = (c.measure(verb, vf), 22.0);
        self.go_w = (16.0 + vw + 8.0 + kw + 10.0).ceil();
        let (go, buttons) = self.top_buttons();
        let on = f.tween(RESULT, 1, f32::from(self.sel == 0), 160, EASE);
        let hot = f.hover(RESULT, 160, EASE);
        let tone = self.tone(&hit, accent);
        c.shadow(r, 20.0, 14.0, 36.0, Rgba::new(0.0, 0.0, 0.0, 0.28 * on));
        c.ring(r.inset(-1.0), 21.0, 1.0, Rgba::new(0.0, 0.0, 0.0, 0.3));
        c.fill(r, 20.0, Rgba::css(16, 17, 24, 0.66).mix(Rgba::css(24, 25, 31, 0.78), hot.max(on)));
        // `radial-gradient(52% 170% at 0% 50%, c 26%, transparent 72%)`: the card is lit from its left end in the thing's colour
        c.radial(r, 20.0, (r.x, r.cy()), (r.w * 0.52, r.h * 1.7), tone.alpha(0.26 + 0.06 * hot.max(on)), 0.72);
        c.ring(r, 20.0, 1.0, Rgba::white(0.07 * (1.0 - on)));
        c.ring(r, 20.0, 1.5, accent.alpha(0.7 * on));
        self.draw_thing(c, &hit, (r.x + 16.0 + 24.0, r.cy()), 48.0);

        // the right end: the switch, the quick buttons, the main button with its key
        let mut right = buttons.first().map_or(go.x - 6.0, |b| b.x);
        if let Do::Switch(_, state, _) = &hit.what.what {
            right -= 34.0 + 6.0;
            let k = f.tween(RESULT, 5, f32::from(*state == Some(true)), 280, SPRING);
            Self::draw_switch(c, (right, r.cy()), k, accent);
        }
        for (n, (b, &(glyph, _))) in buttons.iter().zip(&quick).enumerate() {
            let hot = f.hover(QUICK + n as i32, 120, EASE);
            c.fill(*b, 10.0, Rgba::white(0.12 * hot));
            c.icon(glyph, (b.cx(), b.cy()), 16.0, 1.9, MUTED.mix(INK, hot), 0.0);
        }
        c.fill(go, 18.0, accent.accent_fill());
        c.inset_edge(go, 18.0, 1.0, Rgba::pure_white(0.2));
        c.fill(go, 18.0, Rgba::pure_white(0.1 * hot));
        c.text(verb, Rect::new(go.x + 16.0, go.y, vw + 2.0, go.h), vf, ON_ACCENT, Align::Start);
        let key = Rect::new(go.x + 16.0 + vw + 8.0, go.cy() - 9.0, kw, 18.0);
        c.fill(key, 4.0, ON_ACCENT.alpha(0.16));
        c.icon(G_ENTER, (key.cx(), key.cy()), 14.0, 2.0, ON_ACCENT, 0.0);

        // the name, and under it what it is
        let tx = r.x + 16.0 + 48.0 + 16.0;
        let tw = right - 12.0 - tx;
        Self::draw_name(c, &hit, Rect::new(tx, r.cy() - 19.0, tw, 18.0), (Font::new(15.0, 600), INK), Some((Font::new(15.0, 600), accent.accent_text())), None, Align::Start);
        let kind = match &hit.what.what {
            Do::App(_) => t!("Приложение", "App", ja: "アプリ", pt: "App", zh: "应用"),
            Do::File { .. } => t!("Файл", "File", ja: "ファイル", pt: "Arquivo", zh: "文件"),
            Do::Page(_) | Do::Switch(..) => t!("Параметр", "Setting", ja: "設定", pt: "Configuração", zh: "设置"),
            Do::Sys(_) => t!("Действие", "Action", ja: "アクション", pt: "Ação", zh: "操作"),
            Do::Run(_) => t!("Команда", "Command", ja: "コマンド", pt: "Comando", zh: "命令"),
            Do::Web(_) => t!("Интернет", "Web", ja: "ウェブ", pt: "Web", zh: "网络"),
            Do::Claude(_) => "Claude",
        };
        // an app's folder, a file's folder and when it was opened, the page a switch lives on
        let more: &[&str] = match &hit.what.what {
            Do::App(_) | Do::Switch(..) => &[&hit.what.sub],
            Do::File { .. } => &[&hit.what.sub, &hit.what.extra],
            _ => &[],
        };
        let mut what = format!(" \u{b7} {kind}");
        for more in more.iter().filter(|m| !m.is_empty() && **m != kind && **m != title_of(Some(Kind::Setting))) {
            what.push_str(&format!(" \u{b7} {more}"));
        }
        let label = t!("Лучшее совпадение", "Top hit", ja: "トップヒット", pt: "Melhor resultado", zh: "最佳匹配");
        let lw = c.measure(label, Font::new(12.5, 500));
        c.text(label, Rect::new(tx, r.cy() + 3.0, lw + 2.0, 16.0), Font::new(12.5, 500), MUTED, Align::Start);
        c.text_fit(&what, Rect::new(tx + lw, r.cy() + 3.0, tw - lw, 16.0), Font::new(12.5, 400), DIM, Align::Start);
    }

    /// One item of a section: an app's tile, a card, a chip.
    fn draw_item(&self, c: &mut Canvas<'_>, f: &mut Frame<'_>, i: usize, kind: Option<Kind>, accent: Rgba) {
        let (hit, r) = (&self.found.flat[i], self.spots[i]);
        let id = RESULT + i as i32;
        let on = f.tween(id, 1, f32::from(i == self.sel), 160, EASE);
        let hot = f.hover(id, 200, EASE);
        match kind {
            Some(Kind::App) => {
                // `.it`: the grid's own tile, 104 high here; chosen, it has the plate the keys give a tile of the grid
                c.fill(r.inset(0.5), 18.0, Rgba::white(0.09 * on));
                c.ring(r.inset(0.5), 18.0, 1.5, accent.alpha(0.55 * on));
                let (cx, cy) = (r.cx(), r.y + 5.0 + 36.0);
                c.transformed(cx, cy, 1.0 + 0.06 * hot + 0.04 * on, 0.0, -3.0 * hot - 2.0 * on, |c| self.draw_thing(c, hit, (cx, cy), TILE));
                let label = Rect::new(r.x + 4.0, r.y + 5.0 + 72.0 + 6.0, r.w - 8.0, 16.0);
                Self::draw_name(c, hit, label, (Font::new(12.5, 500), INK), None, Some(accent), Align::Center);
            }
            Some(_) => {
                Self::draw_plate(c, r, 14.0, hot, on, accent);
                self.draw_thing(c, hit, (r.x + 10.0 + 16.0, r.cy()), 32.0);
                // the right end: a switch, a value, or the chevron of a page
                let end = r.x + r.w - 12.0;
                let right = match &hit.what.what {
                    Do::Switch(_, state, _) => {
                        let k = f.tween(id, 5, f32::from(*state == Some(true)), 280, SPRING);
                        Self::draw_switch(c, (end - 34.0, r.cy()), k, accent);
                        end - 34.0
                    }
                    Do::Page(_) if !hit.what.extra.is_empty() => {
                        let font = Font::new(12.5, 600).tabular();
                        let w = c.measure(&hit.what.extra, font);
                        c.text(&hit.what.extra, Rect::new(end - w - 2.0, r.y, w + 2.0, r.h), font, MUTED, Align::End);
                        end - w
                    }
                    Do::Page(_) => {
                        c.icon(G_RIGHT, (end - 7.0, r.cy()), 14.0, 2.0, DIM, 0.0);
                        end - 14.0
                    }
                    _ => end,
                };
                let tx = r.x + 10.0 + 32.0 + 12.0;
                let tw = right - 8.0 - tx;
                Self::draw_name(c, hit, Rect::new(tx, r.cy() - 17.0, tw, 16.0), (Font::new(13.0, 500), SOFT), Some((Font::new(13.0, 600), accent.accent_text())), None, Align::Start);
                c.text_fit(&hit.what.sub, Rect::new(tx, r.cy() + 1.0, tw, 15.0), Font::new(12.0, 400), DIM, Align::Start);
            }
            None => {
                Self::draw_plate(c, r, 18.0, hot, on, accent);
                self.draw_thing(c, hit, (r.x + 6.0 + 12.0, r.cy()), 24.0);
                let text = Rect::new(r.x + 38.0, r.y, r.w - 38.0 - 14.0 + 2.0, r.h);
                Self::draw_name(c, hit, text, (Font::new(13.0, 500), INK), Some((Font::new(13.0, 600), accent.accent_text())), None, Align::Start);
            }
        }
    }

    /// "Nothing on this PC matches": the picture and two lines over whatever chips the query still has.
    fn draw_nothing(&self, c: &mut Canvas<'_>) {
        let cx = self.lay.cx;
        let b = Rect::new(cx - 30.0, 32.0, 60.0, 60.0);
        c.ring(b.inset(-1.0), 21.0, 1.0, Rgba::new(0.0, 0.0, 0.0, 0.3));
        c.fill(b, 20.0, Rgba::css(16, 17, 24, 0.6));
        c.ring(b, 20.0, 1.0, Rgba::white(0.1));
        c.icon(icons::SEARCH, (b.cx(), b.cy()), 24.0, 2.0, MUTED, 0.0);
        let q = self.query.trim();
        let (title, sub) = match self.scope {
            None => (
                tf!("На этом компьютере нет ничего по запросу «{}»", "Nothing on this PC matches “{}”", ja: "この PC に「{}」に一致するものはありません", pt: "Nada neste PC corresponde a “{}”", zh: "此电脑上没有与“{}”匹配的内容", q),
                t!("Попробуйте ввести меньше букв или поищите в интернете.", "Try fewer letters \u{2014} or ask the web.", ja: "文字を減らすか、ウェブで検索してみてください。", pt: "Tente menos letras \u{2014} ou pesquise na web.", zh: "试试减少字母，或在网上搜索。"),
            ),
            Some(k) => (
                tf!("В разделе «{}» нет ничего по запросу «{}»", "No {} match “{}”", ja: "{}に「{}」に一致するものはありません", pt: "Nada em {} corresponde a “{}”", zh: "{}中没有与“{}”匹配的内容", title_of(Some(k)).to_lowercase(), q),
                t!("Нажмите Esc, чтобы искать везде.", "Press Esc to search everything.", ja: "Esc キーですべてを検索します。", pt: "Pressione Esc para pesquisar em tudo.", zh: "按 Esc 搜索全部。"),
            ),
        };
        let w = self.field().w;
        c.text_fit(&title, Rect::new(cx - w / 2.0, 106.0, w, 21.0), Font::new(17.0, 600), INK, Align::Center);
        c.text_fit(sub, Rect::new(cx - w / 2.0, 135.0, w, 16.0), Font::new(13.0, 400), MUTED, Align::Center);
    }

    /// What the query found: the filter chips, and under them the list in its window.
    pub(super) fn draw_list(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, accent: Rgba) {
        // the chips' names as wide as the text really is: where they stand follows (and so do the hit tests)
        let names: Vec<String> = self.found.secs.iter().filter(|s| s.kind.is_none()).flat_map(|s| self.found.flat[s.items.clone()].iter().map(|h| h.name.clone())).collect();
        for name in names {
            let w = c.measure(&name, Font::new(13.0, 500));
            self.widths.insert(name, w);
        }
        let more = t!("Показать все", "Show all", ja: "すべて表示", pt: "Mostrar tudo", zh: "显示全部");
        self.more_w = (c.measure(more, Font::new(12.0, 500)) + 16.0).ceil();
        self.lay_list();
        self.draw_pills(c, f, accent);
        if let Some(alt) = &self.alt {
            // the keys were in the other layout: say what was looked for
            let text = tf!("Показаны результаты для «{}»", "Showing results for “{}”", ja: "「{}」の結果を表示しています", pt: "Mostrando resultados para “{}”", zh: "显示“{}”的结果", alt);
            let font = Font::new(12.5, 400);
            let w = (12.0 + 15.0 + 8.0 + c.measure(&text, font) + 12.0).ceil();
            let r = Rect::new((self.lay.cx - w / 2.0).round(), self.pills_y() + PILL_H + 10.0, w, 30.0);
            c.fill(r, 10.0, Rgba::white(0.06));
            c.icon("M3 7h18v10H3zM7 11h.01M11 11h.01M15 11h.01M8 14h8", (r.x + 12.0 + 7.5, r.cy()), 15.0, 1.9, MUTED, 0.0);
            c.text(&text, Rect::new(r.x + 35.0, r.y, w - 35.0, r.h), font, MUTED, Align::Start);
        }
        let v = self.list_view();
        // Exact scroll position keeps the thumb, drawing, and hit testing in sync.
        let scroll = self.list_scroll;
        if v.h <= 0.0 { return; }
        // The list is kept to its window; sideways a card's shadow has all the room it wants. A list taller than the window
        // fades out at the lower edge (the design's `mask-image`), and at the upper one once it is scrolled: that there is
        // more is seen, and nothing is ever cut in half.
        let (top, bottom) = self.list_fades(scroll);
        c.faded_edges(Rect::new(self.lay.area.x, v.y, self.lay.area.w, v.h), top, bottom, |c| {
            c.transformed(0.0, 0.0, 1.0, 0.0, v.y - scroll, |c| {
                if self.nothing() {
                    self.draw_nothing(c);
                }
                if self.found.top {
                    self.draw_top(c, f, accent);
                }
                let x = self.field().x;
                for s in 0..self.found.secs.len() {
                    let sec = self.found.secs[s].clone();
                    let y = self.heads[s];
                    let title = title_of(sec.kind);
                    let font = Font::new(12.0, 600);
                    let tw = c.measure(title, font);
                    c.text(title, Rect::new(x + 2.0, y, tw + 2.0, HEAD.1), font, MUTED, Align::Start);
                    if sec.kind.is_some() {
                        c.text(&sec.n.to_string(), Rect::new(x + 2.0 + tw + 6.0, y, 60.0, HEAD.1), Font::new(12.0, 500).tabular(), DIM, Align::Start);
                    }
                    if sec.more {
                        let r = self.more_rect(s);
                        let hot = f.hover(MORE + s as i32, 120, EASE);
                        c.fill(r, 6.0, Rgba::white(0.08 * hot));
                        c.text(more, r, Font::new(12.0, 500), MUTED.mix(INK, hot), Align::Center);
                    }
                    for i in sec.items.clone() {
                        self.draw_item(c, f, i, sec.kind, accent);
                    }
                }
            });
        });
        self.draw_scrollbar(c, f, SCROLL_LIST);
    }
}
