//! What the Start menu and the search box show, from the machine: the shortcuts of the Start menu and the shell's Apps
//! folder, what the user pinned, how a typed query ranks them, the recent files, the account, the power actions.
//! (Split out of `fly.rs`, where the old Start panel kept it; the panels themselves are `ui::start_panel` and `ui::search_panel`.)
use super::*;
use std::sync::Mutex;
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering::Relaxed as Rlx};

/// An app of the Start menu: its name and what to open (a shortcut, an exe, `shell:AppsFolder\<id>` for a Store app, or
/// `steam://rungameid/<id>` for a game of Steam's library), NUL-terminated. The path is also the app's key in the tabs, the folders and
/// the Start pins, which is why a game's is its address: it is the same after a restart whatever folder the game lives in.
#[derive(Clone, PartialEq)]
pub struct App {
    pub name: String,
    pub path: Vec<u16>,
}

static APPS: Mutex<Vec<(String, Vec<u16>)>> = Mutex::new(Vec::new());
// Disk-search results are transient, never registered in the Start grid.
static LOOSE_EXES: Mutex<(String, Vec<(String, Vec<u16>)>)> = Mutex::new((String::new(), Vec::new()));
static RANKS: Mutex<Option<HashMap<Vec<u16>, u8>>> = Mutex::new(None); // by path: where the app stands in the launcher's "All apps"
static PINNED: Mutex<Vec<String>> = Mutex::new(Vec::new()); // paths of .lnk / .exe files, in the order they were added
static JUST: Mutex<(String, u64)> = Mutex::new((String::new(), 0)); // the app pinned last and when: its tile pulses
static NOTE: Mutex<(String, u64)> = Mutex::new((String::new(), 0)); // a line for the Start menu's footer and when it was set
static ICONS: Mutex<Option<HashMap<Vec<u16>, (usize, std::time::Instant)>>> = Mutex::new(None); // by path, as HICON values: the list is reloaded and reordered
static EXE_GEN: AtomicU32 = AtomicU32::new(0);
/// Counts changes of the app list from a background thread (a loose exe found): a panel that sees it change repaints.
pub static GEN: AtomicU32 = AtomicU32::new(0);
static ICON_PX: AtomicI32 = AtomicI32::new(64);

/// The size app icons are loaded at, in device pixels: the largest the panels draw (44 dip) at the screen's scale.
pub fn set_icon_px(px: i32) {
    ICON_PX.store(px.max(48), Rlx);
}

fn pin_file() -> PathBuf {
    appdata_file("topbar-start.txt")
}

pub fn pinned_load() {
    *PINNED.lock().unwrap() = std::fs::read_to_string(pin_file()).map(|s| s.lines().filter(|l| !l.is_empty()).map(str::to_string).collect()).unwrap_or_default();
}

// ---------- the app list ----------

/// Launchable program targets, not documents, folder shortcuts or web links.
fn executable_target(path: &str) -> bool {
    std::path::Path::new(path).extension().is_some_and(|x| {
        ["exe", "com", "msc", "cmd", "bat"].iter().any(|ext| x.eq_ignore_ascii_case(*ext))
    })
}

fn app_shortcut(path: &std::path::Path) -> bool {
    link_info(path).is_some_and(|(target, directory)| !directory && executable_target(&target))
}

fn app_id(id: &str) -> bool {
    let id = id.to_lowercase();
    id.contains('!') || id.ends_with(".exe") || id.starts_with("microsoft.windows.")
}

/// A manually pinned app can be outside Start Menu Programs, but must still be launchable.
fn pinnable(path: &str) -> bool {
    let lower = path.to_lowercase();
    if let Some(id) = lower.strip_prefix(r"shell:appsfolder\") {
        return app_id(id);
    }
    if steam_id(&wide(path)).is_some() {
        return true;
    }
    let p = std::path::Path::new(path);
    p.is_file() && (executable_target(path) || (p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) && app_shortcut(p)))
}

pub fn loose_apps(q: &str) -> Vec<App> {
    let found = LOOSE_EXES.lock().unwrap();
    if found.0 != q.trim().to_lowercase() {
        return Vec::new();
    }
    found.1.iter().map(|a| App { name: a.0.clone(), path: a.1.clone() }).collect()
}

/// Background: collects the Start menu shortcuts and the Store apps, then warms the icons of what is pinned.
pub fn load() {
    fn walk(dir: &std::path::Path, depth: u8, out: &mut Vec<(String, Vec<u16>)>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() && depth < 4 {
                walk(&p, depth + 1, out);
            } else if p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) && app_shortcut(&p) {
                let name = p.file_stem().unwrap_or_default().to_string_lossy().to_string();
                if !name.to_lowercase().contains("uninstall") {
                    out.push((name, wide(&p.to_string_lossy())));
                }
            }
        }
    }
    // apps_folder initializes COM on this loader thread before resolving .lnk targets.
    let shell_apps = apps_folder();
    let mut v = Vec::new();
    for (var, sub) in [("ProgramData", r"Microsoft\Windows\Start Menu\Programs"), ("APPDATA", r"Microsoft\Windows\Start Menu\Programs")] {
        if let Some(b) = std::env::var_os(var) {
            walk(&PathBuf::from(b).join(sub), 0, &mut v);
        }
    }
    // Store apps (Settings, Calculator, Terminal, Photos...) have no .lnk: the shell's Apps folder lists them
    let have: std::collections::HashSet<String> = v.iter().map(|a| a.0.to_lowercase()).collect();
    for (name, id) in shell_apps {
        let ok = app_id(&id); // apps, not docs / web links
        if ok && !have.contains(&name.to_lowercase()) && !name.to_lowercase().contains("uninstall") {
            v.push((name, wide(&format!(r"shell:AppsFolder\{id}"))));
        }
    }
    v.sort_by_key(|a| a.0.to_lowercase());
    v.dedup_by(|a, b| a.0.eq_ignore_ascii_case(&b.0));
    // what each entry leads to (a shortcut's target): read once, for the games below and for the ranks
    let mut targets: Vec<String> = v.iter().map(|(_, p)| target_of(p)).collect();
    // Steam's games are entries of their own, from the library (not from the Start menu's .url files); one that has an entry
    // already (a shortcut into its folder) is left out. No Steam: nothing but one registry lookup.
    add_games(&mut v, &mut targets, &steam_games());
    // the classic panels: found by search, not listed among the apps
    let sys32 = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join("System32");
    let names: Vec<String> = v.iter().map(|a| a.0.clone()).collect();
    *PANELS.lock().unwrap() = classic_panels(&names, &sys32.to_string_lossy(), |p| std::path::Path::new(p).is_file()).into_iter().map(|(n, p)| (n, wide(&p))).collect();
    // where each app stands in "All apps" is settled before the list is published, so the first open is already in order
    *RANKS.lock().unwrap() = Some(rank_all(&v, &targets));
    *APPS.lock().unwrap() = v;
    GEN.fetch_add(1, Rlx);
    ui::panel::refresh(); // a panel that opened before the list was ready fills in
    // the grid is drawn the moment the menu opens: its first page's icons should be there (all apps' when nothing is pinned)
    let first = pinned();
    let first = if first.is_empty() { launcher_all().into_iter().take(12).collect() } else { first };
    for app in first {
        icon(&app.path);
    }
    avatar();
}

/// The classic panels Windows' own search finds and neither the Start menu's shortcuts nor the Apps folder have (#307): the name
/// in the five languages (ru, en, ja, pt, zh) and the file in System32.
pub const CLASSIC: [(&str, &str, &str, &str, &str, &str); 5] = [
    ("Программы и компоненты", "Programs and Features", "プログラムと機能", "Programas e Recursos", "程序和功能", "appwiz.cpl"),
    ("Диспетчер устройств", "Device Manager", "デバイス マネージャー", "Gerenciador de Dispositivos", "设备管理器", "devmgmt.msc"),
    ("Управление дисками", "Disk Management", "ディスクの管理", "Gerenciamento de Disco", "磁盘管理", "diskmgmt.msc"),
    ("Сетевые подключения", "Network Connections", "ネットワーク接続", "Conexões de Rede", "网络连接", "ncpa.cpl"),
    ("Свойства системы", "System Properties", "システムのプロパティ", "Propriedades do Sistema", "系统属性", "sysdm.cpl"),
];

static PANELS: Mutex<Vec<(String, Vec<u16>)>> = Mutex::new(Vec::new()); // the classic panels this machine has, set by `load`

/// The classic panels as (name in the user's language, full path): those whose file is in `sys32` (`exists`), and not one whose
/// name an app of the list already has (a shortcut of the same name would be the same thing twice).
fn classic_panels(names: &[String], sys32: &str, exists: impl Fn(&str) -> bool) -> Vec<(String, String)> {
    CLASSIC
        .iter()
        .map(|&(ru, en, ja, pt, zh, file)| (t!(ru, en, ja: ja, pt: pt, zh: zh).to_string(), format!(r"{sys32}\{file}")))
        .filter(|(name, path)| exists(path) && !names.iter().any(|n| n.eq_ignore_ascii_case(name)))
        .collect()
}

/// The classic panels search finds besides the apps (none in the made-up machine of the previews: only `load` sets them).
pub fn panels() -> Vec<App> {
    PANELS.lock().unwrap().iter().map(|a| App { name: a.0.clone(), path: a.1.clone() }).collect()
}

/// (display name, app id) of everything in the shell's Apps folder (what the Windows Start menu lists).
pub fn apps_folder() -> Vec<(String, String)> {
    use windows::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, KF_FLAG_DEFAULT, SHGetKnownFolderItem, SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING},
    };
    let mut out = vec![];
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); // this runs on its own thread
        let Ok(folder) = SHGetKnownFolderItem::<IShellItem>(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None) else { return out };
        let Ok(en) = folder.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else { return out };
        loop {
            let mut items = [None];
            let mut got = 0u32;
            if en.Next(&mut items, Some(&mut got)).is_err() || got == 0 {
                break;
            }
            let Some(it) = items[0].take() else { break };
            let name = |k: SIGDN| {
                it.GetDisplayName(k).ok().map(|p| {
                    let s = p.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(p.0 as *const _));
                    s
                })
            };
            if let (Some(n), Some(id)) = (name(SIGDN_NORMALDISPLAY), name(SIGDN_PARENTRELATIVEPARSING)) {
                out.push((n, id));
            }
        }
    }
    out
}

const EN_KEYS: &str = "qwertyuiop[]asdfghjkl;'zxcvbnm,.`";
const RU_KEYS: &str = "йцукенгшщзхъфывапролджэячсмитьбюё";

/// The same keys typed in the other layout: "сркщьу" -> "chrome", "ntktuhfv" -> "телеграм".
pub fn flip_layout(q: &str) -> String {
    let (en, ru): (Vec<char>, Vec<char>) = (EN_KEYS.chars().collect(), RU_KEYS.chars().collect());
    q.chars().map(|c| en.iter().position(|&x| x == c).map(|i| ru[i]).or_else(|| ru.iter().position(|&x| x == c).map(|i| en[i])).unwrap_or(c)).collect()
}

/// How well an app name matches the query (both lower-case): 0 the name starts with it, 1 a word does, 2 the word
/// initials do ("vsc" = Visual Studio Code), 3 it is somewhere inside; None = no match.
pub fn score(name: &str, q: &str) -> Option<u8> {
    if q.is_empty() {
        return None;
    }
    let words: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let initials: String = words.iter().filter_map(|w| w.chars().next()).collect();
    if name.starts_with(q) {
        Some(0)
    } else if words.iter().any(|w| w.starts_with(q)) {
        Some(1)
    } else if q.chars().count() >= 2 && initials.starts_with(q) {
        Some(2)
    } else if name.contains(q) {
        Some(3)
    } else {
        None
    }
}

/// The apps a query finds, best match first, then the most launched, then A to Z. Typed in the wrong layout, they come after
/// the direct matches.
pub fn search(q: &str) -> Vec<App> {
    let q = q.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let fq = flip_layout(&q);
    let (apps, panels) = (APPS.lock().unwrap(), PANELS.lock().unwrap());
    let loose: Vec<_> = loose_apps(&q).into_iter().filter(|a| !apps.iter().any(|b| b.1 == a.path)).map(|a| (a.name, a.path)).collect();
    let all: Vec<&(String, Vec<u16>)> = apps.iter().chain(panels.iter()).chain(loose.iter()).collect(); // loose executables are search-only
    let mut v: Vec<(u8, u32, usize)> = all
        .iter()
        .enumerate()
        .filter_map(|(i, a)| {
            let n = a.0.to_lowercase();
            let s = score(&n, &q).or_else(|| score(&n, &fq).map(|s| s + 4))?;
            Some((s, u32::MAX - uses(&n), i))
        })
        .collect();
    v.sort_unstable(); // the list is sorted by name, so the index breaks the last tie
    v.into_iter().map(|x| App { name: all[x.2].0.clone(), path: all[x.2].1.clone() }).collect()
}

/// Every app, A to Z.
pub fn all() -> Vec<App> {
    APPS.lock().unwrap().iter().map(|a| App { name: a.0.clone(), path: a.1.clone() }).collect()
}

/// Every app in the order of the launcher's "All apps": WinRust's own, the default browser, the built-in apps the design draws as
/// glyphs, then the rest A to Z. ([`all`] stays A to Z for search and the uninstall list.)
pub fn launcher_all() -> Vec<App> {
    let ranks = RANKS.lock().unwrap();
    launcher_order(all(), |a| ranks.as_ref().and_then(|m| m.get(&a.path)).copied().unwrap_or(REST))
}

const OURS: [&str; 8] = ["rust-explorer.exe", "rtaskmgr-win32.exe", "rust-settings.exe", "warp-oss.exe", "rs-term.exe", "photoview.exe", "videoview.exe", "winrust-disk.exe"]; // by exe, the order they are listed in
const BROWSER_RANK: u8 = 10;
const GLYPH_RANK: u8 = 20;
const REST: u8 = 30;
/// The browsers looked for when the default one has no entry among the apps, in this order (by exe).
const BROWSERS: [&str; 9] = ["msedge.exe", "chrome.exe", "firefox.exe", "brave.exe", "opera.exe", "vivaldi.exe", "browser.exe", "arc.exe", "zen.exe"];

/// Stable sort by rank; A to Z (any case) inside a rank below [`REST`]. The rest keeps the order it came in (A to Z from `load`, apps
/// found later at the end), so nothing moves when one is added.
fn launcher_order(mut list: Vec<App>, rank: impl Fn(&App) -> u8) -> Vec<App> {
    list.sort_by_cached_key(|a| {
        let r = rank(a);
        (r, if r < REST { a.name.to_lowercase() } else { String::new() })
    });
    list
}

/// 0..=7 one of ours (in the order of [`OURS`]), 20 a built-in app with a design glyph, 30 any other. A shortcut that only runs a
/// shell (the Visual Studio and Node.js prompts all target cmd.exe or PowerShell) wears the terminal glyph but is not a built-in app.
fn rank_of(exe: &str, glyph: bool) -> u8 {
    const SHELLS: [&str; 3] = ["cmd.exe", "powershell.exe", "pwsh.exe"];
    OURS.iter().position(|o| *o == exe).map_or(if glyph && !SHELLS.contains(&exe) { GLYPH_RANK } else { REST }, |i| i as u8)
}

/// The one browser that goes up front: the default one if the apps have it (by exe), else the first known browser they have.
fn pick_browser(default: Option<&str>, exes: &[String]) -> Option<usize> {
    default.filter(|d| !d.is_empty()).and_then(|d| exes.iter().position(|e| e == d)).or_else(|| BROWSERS.iter().find_map(|b| exes.iter().position(|e| e == b)))
}

/// The exe of the default handler of `https`, as Windows reads it (the same association Settings shows), lower case.
fn default_browser_exe() -> Option<String> {
    let path = https_handler()?;
    Some(path.rsplit(['\\', '/']).next().unwrap_or(&path).to_lowercase())
}

/// The program that opens `https` links (the default browser), by its full path.
pub fn https_handler() -> Option<String> {
    use windows_sys::Win32::UI::Shell::AssocQueryStringW;
    const NOTRUNCATE: u32 = 0x20;
    const IS_PROTOCOL: u32 = 0x1000;
    const EXECUTABLE: i32 = 2;
    let mut buf = [0u16; 520];
    let mut n = buf.len() as u32;
    // SAFETY: the text goes into a local buffer of the size given.
    let rc = unsafe { AssocQueryStringW(NOTRUNCATE | IS_PROTOCOL, EXECUTABLE, wide("https").as_ptr(), std::ptr::null(), buf.as_mut_ptr(), &mut n) };
    (rc == 0 && n > 1).then(|| String::from_utf16_lossy(&buf[..(n as usize - 1).min(buf.len())]))
}

/// What an entry of the list leads to: a shortcut's target, else the entry itself (an exe, `shell:AppsFolder\<id>`, a game's address).
/// Reads the shortcut through COM on this thread.
fn target_of(p: &[u16]) -> String {
    let s = wstr_of(p);
    // SAFETY: a shell link read on this thread (COM is up: the Apps folder was listed here).
    if s.to_lowercase().ends_with(".lnk") { unsafe { lnk_target(p) } } else { s }
}

/// Where every app of the list stands in "All apps" (`targets`: what each leads to, see [`target_of`]). Runs on the loading thread:
/// it tells ours and the browsers apart by the exe and so settles each glyph too, which the panels then find in the cache.
fn rank_all(list: &[(String, Vec<u16>)], targets: &[String]) -> HashMap<Vec<u16>, u8> {
    let exes: Vec<String> = list
        .iter()
        .zip(targets)
        .map(|((_, p), target)| {
            glyph_with(p, || target.clone());
            let exe = target.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase();
            if exe.ends_with(".exe") { exe } else { String::new() }
        })
        .collect();
    let browser = pick_browser(default_browser_exe().as_deref(), &exes);
    list.iter().zip(&exes).enumerate().map(|(i, ((_, p), exe))| (p.clone(), if Some(i) == browser { BROWSER_RANK } else { rank_of(exe, glyph_ready(p).is_some()) })).collect()
}

// ---------- Steam games ----------

use winrust_common::steam;

static GAMES: Mutex<Vec<steam::Game>> = Mutex::new(Vec::new()); // what the last read of Steam's libraries found
static STEAM_SEEN: Mutex<Option<(PathBuf, u64)>> = Mutex::new(None); // the Steam folder, and the stamp of its libraries, GAMES was read at

/// The app id when `path` is a game's launch address (`steam://rungameid/<id>`): how an entry of the list says it is a game, and
/// the key a tab, a folder or a pin keeps it by. Nothing is looked up.
pub fn steam_id(path: &[u16]) -> Option<u32> {
    steam::appid_of_uri(&wstr_of(path))
}

/// What the search says under a game's name.
pub fn steam_game_label() -> &'static str {
    t!("Игра Steam", "Steam game", ja: "Steam ゲーム", pt: "Jogo da Steam", zh: "Steam 游戏")
}

/// The game an entry of the list stands for, as the library has it.
pub fn game_of(path: &[u16]) -> Option<steam::Game> {
    let id = steam_id(path)?;
    GAMES.lock().unwrap().iter().find(|g| g.appid == id).cloned()
}

/// Every game the library has, for matching a running window to one.
pub fn games() -> Vec<steam::Game> {
    GAMES.lock().unwrap().clone()
}

/// A stamp of what Steam keeps its game list in: the libraries' list, each library's `steamapps` folder and its manifests, and the
/// folder of pictures. It moves when a game is installed, finished updating or removed, or its picture arrived.
fn steam_stamp(root: &std::path::Path) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let mut mix = |p: &std::path::Path| {
        if let Ok(m) = std::fs::metadata(p) {
            (p, m.modified().ok(), m.len()).hash(&mut h);
        }
    };
    mix(&root.join("steamapps").join("libraryfolders.vdf"));
    mix(&root.join("appcache").join("librarycache"));
    for lib in steam::libraries(root) {
        let apps = lib.join("steamapps");
        mix(&apps);
        for e in std::fs::read_dir(&apps).into_iter().flatten().flatten() {
            if e.file_name().to_string_lossy().to_lowercase().starts_with("appmanifest_") {
                mix(&e.path());
            }
        }
    }
    h.finish()
}

/// Steam's installed games. Read from the manifests only when the stamp of the libraries moved since the last read; a launcher open
/// that changed nothing reads a few folder entries. No Steam on the machine: one registry lookup, nothing else.
fn steam_games() -> Vec<steam::Game> {
    let Some(root) = steam::root() else {
        *STEAM_SEEN.lock().unwrap() = None;
        GAMES.lock().unwrap().clear();
        return Vec::new();
    };
    let stamp = steam_stamp(&root);
    if STEAM_SEEN.lock().unwrap().as_ref().is_some_and(|s| s.0 == root && s.1 == stamp) {
        return games();
    }
    let found = steam::games_in(&root);
    *GAMES.lock().unwrap() = found.clone();
    *STEAM_SEEN.lock().unwrap() = Some((root, stamp));
    found
}

/// A Start menu shortcut that is only a second entry of a game: its target is the game's main program (as the library read it) or it
/// is named as the game is, in any case. A shortcut that merely leads into the game's folder (a settings tool, a mod manager) is its
/// own program and stays.
fn duplicates(name: &str, path: &[u16], target: &str, g: &steam::Game) -> bool {
    wstr_of(path).to_lowercase().ends_with(".lnk")
        && (name.eq_ignore_ascii_case(&g.name) || g.exe.as_ref().is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case(target)))
}

/// Puts the games in the list, which stays A to Z (a game stands among the others by its name; two of one name keep the order they
/// came in), and keeps `targets` beside it, entry for entry. Every game has its entry, once; the shortcuts that only duplicate it
/// (see [`duplicates`]) are taken out. Runs on the load thread: nothing here looks at the disk.
fn add_games(v: &mut Vec<(String, Vec<u16>)>, targets: &mut Vec<String>, games: &[steam::Game]) {
    if games.is_empty() {
        return;
    }
    let mut both: Vec<_> = std::mem::take(v).into_iter().zip(std::mem::take(targets)).filter(|((n, p), t)| !games.iter().any(|g| duplicates(n, p, t, g))).collect();
    for g in games {
        let uri = steam::run_uri(g.appid);
        // an entry that is already the game's own address (the same `steam://` a .url holds) is its entry
        if !both.iter().any(|((_, p), _)| wstr_of(p).eq_ignore_ascii_case(&uri)) {
            both.push(((g.name.clone(), wide(&uri)), uri));
        }
    }
    both.sort_by_key(|(a, _)| a.0.to_lowercase());
    (*v, *targets) = both.into_iter().unzip();
}

/// Steam's own program as the last load knew it (for what needs an exe of Steam's and must not look it up on the bar's thread).
pub fn steam_exe() -> Option<PathBuf> {
    STEAM_SEEN.lock().unwrap().as_ref().map(|s| s.0.join("steam.exe"))
}

/// The picture of a game as an icon of `px` pixels: its Steam picture, else its program's icon, else Steam's own. On the icon
/// thread: the files are read and decoded here.
unsafe fn game_icon(path: &[u16], px: i32) -> HICON {
    let Some(g) = game_of(path) else { return null_mut() };
    let from_exe = |f: &std::path::Path| lnk_icon(&wide(&f.to_string_lossy()), &f.to_string_lossy().to_lowercase(), px);
    if let Some(file) = &g.icon {
        if file.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) {
            let ic = from_exe(file);
            if !ic.is_null() {
                return ic;
            }
        } else if let Some(ic) = picture_icon(file, px) {
            return ic;
        }
    }
    let exe = g.exe.into_iter().chain(steam_exe()).map(|f| from_exe(&f)).find(|i| !i.is_null());
    exe.unwrap_or(null_mut())
}

/// A picture the launcher is willing to decode: not empty, no side over 8192, no more than 32 megapixels.
fn sane_size(w: u32, h: u32) -> bool {
    w > 0 && h > 0 && w <= 8192 && h <= 8192 && u64::from(w) * u64::from(h) <= 32 << 20
}

/// A picture file (JPEG or PNG) as a square icon: the middle of it, `px` wide, with the rounded corners of an app's tile.
fn picture_icon(file: &std::path::Path, px: i32) -> Option<HICON> {
    use std::io::Read;
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapInterpolationModeHighQualityCubic,
        WICBitmapPaletteTypeMedianCut, WICDecodeMetadataCacheOnDemand, WICRect,
    };
    let mut data = Vec::new();
    std::fs::File::open(file).ok()?.take(8 << 20).read_to_end(&mut data).ok()?;
    let n = px.clamp(48, 256) as u32;
    // SAFETY: WIC on this thread (COM is up); every buffer outlives the calls that read it.
    let mut pixels = unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromMemory(&data).ok()?;
        let frame = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?.GetFrame(0).ok()?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h).ok()?;
        if !sane_size(w, h) {
            return None; // not a picture of Steam's: nothing is scaled from it
        }
        let side = w.min(h);
        // a poster or a header is not square: its middle is what the tile shows
        let clip = wic.CreateBitmapClipper().ok()?;
        clip.Initialize(&frame, &WICRect { X: ((w - side) / 2) as i32, Y: ((h - side) / 2) as i32, Width: side as i32, Height: side as i32 }).ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&clip, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
        let scaler = wic.CreateBitmapScaler().ok()?;
        scaler.Initialize(&conv, n, n, WICBitmapInterpolationModeHighQualityCubic).ok()?;
        let mut buf = vec![0u8; (n * n * 4) as usize];
        scaler.CopyPixels(std::ptr::null(), n * 4, &mut buf).ok()?;
        buf
    };
    round_corners(&mut pixels, n);
    // SAFETY: GDI bitmaps built from the buffer and handed to an icon, which copies them.
    unsafe {
        let color = CreateBitmap(n as i32, n as i32, 1, 32, pixels.as_ptr().cast());
        let mask = CreateBitmap(n as i32, n as i32, 1, 1, null());
        let ii = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let ic = CreateIconIndirect(&ii);
        DeleteObject(mask);
        DeleteObject(color);
        (!ic.is_null()).then_some(ic)
    }
}

/// Cuts the corners of a square of premultiplied BGRA pixels, `n` a side, to the radius of the launcher's tile (16 of 56), by the
/// pixel's coverage so the edge is smooth.
fn round_corners(px: &mut [u8], n: u32) {
    let (half, r) = (n as f32 / 2.0, n as f32 * 16.0 / 56.0);
    for (i, p) in px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i as u32 % n) as f32 + 0.5, (i as u32 / n) as f32 + 0.5);
        let (dx, dy) = ((x - half).abs() - (half - r), (y - half).abs() - (half - r));
        let d = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt() - r;
        let cov = (0.5 - d).clamp(0.0, 1.0);
        p.iter_mut().for_each(|c| *c = (f32::from(*c) * cov).round() as u8);
    }
}

/// What the user pinned to Start, in the order they pinned it (an app that is not a Start menu shortcut joins the list).
pub fn pinned() -> Vec<App> {
    let pinned = PINNED.lock().unwrap().clone();
    let mut apps = APPS.lock().unwrap();
    // an app that was uninstalled leaves its pin behind: the file is gone, so is the tile (the pin stays for the day it is back); a
    // game has no file of its own, it stays while the library has it
    let here: Vec<&String> = pinned
        .iter()
        .filter(|p| {
            let w = wide(p);
            if steam_id(&w).is_some() {
                apps.iter().any(|a| a.1 == w)
            } else {
                pinnable(p)
            }
        })
        .collect();
    here.into_iter()
        .map(|p| {
            let w = wide(p);
            let i = apps.iter().position(|a| a.1 == w).unwrap_or_else(|| {
                let stem = std::path::Path::new(p).file_stem().unwrap_or_default().to_string_lossy().to_string();
                let name: String = stem.chars().take(1).flat_map(char::to_uppercase).chain(stem.chars().skip(1)).collect();
                apps.push((name, w));
                apps.len() - 1
            });
            App { name: apps[i].0.clone(), path: apps[i].1.clone() }
        })
        .collect()
}

pub fn start_pinned(path: &str) -> bool {
    PINNED.lock().unwrap().iter().any(|p| p.eq_ignore_ascii_case(path))
}

/// Adds the app to the Start menu, or removes it when it is already there.
pub fn start_toggle(path: &str) {
    let mut p = PINNED.lock().unwrap();
    match p.iter().position(|x| x.eq_ignore_ascii_case(path)) {
        Some(i) => drop(p.remove(i)),
        None if pinnable(path) => p.push(path.to_string()),
        None => return,
    }
    let _ = std::fs::write(pin_file(), p.join("\n"));
    GEN.fetch_add(1, Rlx); // an open Start menu takes the new list
}

/// Adds the app to the Start menu unless it is already there (a drop on the Start button or the panel). true = it was added.
pub fn start_pin(path: &str) -> bool {
    if start_pinned(path) || !pinnable(path) {
        return false;
    }
    start_toggle(path);
    *JUST.lock().unwrap() = (path.to_string(), unsafe { now_ms() });
    true
}

/// Files dropped on the Start menu or on its button: pins them and says so in the footer.
pub fn pin_dropped(files: &[String]) {
    let added: Vec<&String> = files.iter().filter(|f| start_pin(f)).collect();
    let name = |p: &str| std::path::Path::new(p).file_stem().unwrap_or_default().to_string_lossy().to_string();
    note(&match added.len() {
        0 => t!("Уже в Пуске", "Already in Start", ja: "すでにスタートにあります", pt: "Já está no Iniciar", zh: "已在开始菜单中").to_string(),
        1 => format!("Added to Start: {}", name(added[0])),
        n => format!("Added {n} items to Start"),
    });
}

/// The app pinned last, if it was pinned a moment ago, and how many ms ago.
pub fn just_pinned() -> Option<(Vec<u16>, u64)> {
    let j = JUST.lock().unwrap();
    let age = unsafe { now_ms() }.saturating_sub(j.1);
    (!j.0.is_empty() && age < 1200).then(|| (wide(&j.0), age))
}

/// A short line for the Start menu's footer ("Added to Start: ...").
pub fn note(s: &str) {
    *NOTE.lock().unwrap() = (s.to_string(), unsafe { now_ms() });
}

/// The footer's line while it is fresh.
pub fn current_note() -> Option<String> {
    let n = NOTE.lock().unwrap();
    (!n.0.is_empty() && unsafe { now_ms() }.saturating_sub(n.1) < 3500).then(|| n.0.clone())
}

/// Programs that have no Start menu shortcut (a loose loliland.exe): asks rust-search for .exe files matching what is typed
/// and keeps them in a query-scoped cache, separate from the installed app list. Debounced; panels repaint when they arrive.
pub fn find_loose_exes(q: &str) {
    let q = q.trim().to_string();
    let gen_ = EXE_GEN.fetch_add(1, Rlx) + 1;
    let rs = PathBuf::from(std::env::var_os("ProgramFiles").unwrap_or_default()).join(r"rs-search\rs.exe");
    if q.chars().count() < 2 || !rs.is_file() {
        return;
    }
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(200));
        if EXE_GEN.load(Rlx) != gen_ {
            return; // typed on: a newer search is coming
        }
        // straight to the service's pipe: no rs.exe process per query (and no full disk scan when the service is down)
        let found = winrust_common::search::indexed(&q);
        if EXE_GEN.load(Rlx) != gen_ {
            return; // the answer took long enough for the query to move on: its exes are not what is typed now
        }
        let mut matches = Vec::new();
        for line in found.iter().filter(|l| l.to_lowercase().ends_with(".exe")).take(12) {
            let w = wide(line);
            if matches.iter().any(|a: &(String, Vec<u16>)| a.1 == w) || !std::path::Path::new(line).is_file() {
                continue;
            }
            let name = std::path::Path::new(line).file_stem().unwrap_or_default().to_string_lossy().to_string();
            matches.push((name, w));
        }
        let mut cache = LOOSE_EXES.lock().unwrap();
        if EXE_GEN.load(Rlx) != gen_ {
            return;
        }
        *cache = (q.to_lowercase(), matches);
        drop(cache);
        GEN.fetch_add(1, Rlx);
        ui::panel::refresh();
    });
}

// ---------- icons ----------

/// The app's icon, loaded once (the shell's, at the size the panels draw it); null if it has none, and for an app the design
/// draws as a line glyph ([`glyph`]): its icon is never extracted.
pub fn icon(path: &[u16]) -> windows::Win32::UI::WindowsAndMessaging::HICON {
    if let Some(h) = icon_ready(path) {
        return h;
    }
    if steam_id(path).is_some() {
        warm_icons([path.to_vec()]); // a picture to decode: the icon thread does it, the caller draws a placeholder meanwhile
        return wicon(std::ptr::null_mut());
    }
    // SAFETY: shell calls on this thread; the icon is kept for the life of the process.
    let target = unsafe { lnk_target(path) };
    if glyph_with(path, || target.clone()).is_some() {
        return wicon(std::ptr::null_mut());
    }
    // SAFETY: as above.
    let ic = unsafe { lnk_icon(path, &target, ICON_PX.load(Rlx)) };
    wicon(keep_icon(path.to_vec(), ic))
}

/// Puts a loaded icon in the cache, or keeps the one another thread put there meanwhile (and frees this one).
fn keep_icon(path: Vec<u16>, ic: HICON) -> HICON {
    let mut m = ICONS.lock().unwrap();
    let entry = m.get_or_insert_with(HashMap::new).entry(path).or_insert((ic as usize, std::time::Instant::now()));
    entry.1 = std::time::Instant::now();
    let kept = entry.0 as HICON;
    if kept != ic && !ic.is_null() {
        // SAFETY: our own icon, never handed out.
        unsafe { DestroyIcon(ic) };
    }
    kept
}

/// A cached icon unused for five minutes may be removed between frames.
fn icon_expired(age: std::time::Duration) -> bool {
    age >= std::time::Duration::from_secs(300)
}

/// Takes the icons nobody asked for since `now - 5 minutes` out of the cache and returns their handles (0 = the app has none).
fn take_expired(m: &mut HashMap<Vec<u16>, (usize, std::time::Instant)>, now: std::time::Instant) -> Vec<usize> {
    let mut gone = Vec::new();
    m.retain(|_, &mut (h, used)| {
        let keep = !icon_expired(now.saturating_duration_since(used));
        if !keep && h != 0 {
            gone.push(h);
        }
        keep
    });
    gone
}

/// Frees the icons not drawn for five minutes. Only on the bar's thread, from a timer: the panels draw on it too, so no frame is
/// in progress and no handle taken from [`icon`] / [`icon_ready`] is still in use. Not while a panel is open: its icons are
/// drawn from the cache again on every repaint, and nothing would load an evicted one back for a panel left standing.
pub(crate) fn prune_icons() {
    if !ui::panel::hwnd().is_null() {
        return;
    }
    let gone = take_expired(ICONS.lock().unwrap().get_or_insert_with(HashMap::new), std::time::Instant::now());
    for h in gone {
        // SAFETY: the cache owned the icon and no longer holds it; the renderer drops its bitmaps of it first, as its handle value
        // is handed out again.
        unsafe {
            ui::gfx::retire_icon(wicon(h as HICON));
            DestroyIcon(h as HICON);
        }
    }
}

#[cfg(test)]
mod icon_cache_tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn unused_icons_expire_after_five_minutes() {
        assert!(!icon_expired(Duration::from_secs(299)));
        assert!(icon_expired(Duration::from_secs(300)));
    }

    #[test]
    fn only_the_icons_not_used_for_five_minutes_leave_the_cache() {
        let t0 = Instant::now();
        let now = t0 + Duration::from_secs(400);
        let mut m = HashMap::new();
        m.insert(vec![1u16], (11usize, t0)); // idle
        m.insert(vec![2u16], (0usize, t0)); // idle, an app without an icon: nothing to free
        m.insert(vec![3u16], (33usize, now - Duration::from_secs(10))); // drawn a moment ago
        assert_eq!(take_expired(&mut m, now), [11]);
        assert_eq!(m.len(), 1);
        assert!(m.contains_key(&vec![3u16]));
    }
}

static ICON_QUEUE: Mutex<Vec<Vec<u16>>> = Mutex::new(Vec::new()); // paths the icon thread loads next, in order
static ICON_THREAD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The app's icon if it is loaded already. A panel that pages through many apps draws with this and hands the rest to
/// [`warm_icons`]: one icon through the shell takes milliseconds, and the twelve of a page loaded in the first frame of its
/// slide stalled the slide.
pub fn icon_ready(path: &[u16]) -> Option<windows::Win32::UI::WindowsAndMessaging::HICON> {
    ICONS.lock().unwrap().as_mut().and_then(|m| m.get_mut(path)).map(|entry| {
        entry.1 = std::time::Instant::now();
        wicon(entry.0 as HICON)
    })
}

/// Loads the icons of `paths` that are not loaded yet, in this order, on a thread of its own; the open panel repaints as they
/// come in.
pub fn warm_icons(paths: impl IntoIterator<Item = Vec<u16>>) {
    let mut q = ICON_QUEUE.lock().unwrap();
    {
        let have = ICONS.lock().unwrap();
        for p in paths {
            if !have.as_ref().is_some_and(|m| m.contains_key(&p)) && glyph_ready(&p).is_none() && !q.contains(&p) {
                q.push(p);
            }
        }
    }
    // decided under the queue's lock: the thread only gives up while holding it, so no path is left behind
    if q.is_empty() || ICON_THREAD.swap(true, Rlx) {
        return;
    }
    drop(q);
    std::thread::spawn(|| {
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
        // SAFETY: COM for the shell's icon calls on this thread, ended when it is done.
        let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
        let mut n = 0u32;
        loop {
            let next = {
                let mut q = ICON_QUEUE.lock().unwrap();
                if q.is_empty() {
                    ICON_THREAD.store(false, Rlx);
                    None
                } else {
                    Some(q.remove(0))
                }
            };
            let Some(p) = next else { break };
            if icon_ready(&p).is_none() {
                if steam_id(&p).is_some() {
                    // SAFETY: the game's picture decoded on this thread (COM is up); the icon is kept for the life of the process.
                    let ic = unsafe { game_icon(&p, ICON_PX.load(Rlx)) };
                    keep_icon(p, ic);
                    n += 1;
                    if n.is_multiple_of(6) {
                        ui::panel::refresh();
                    }
                    continue;
                }
                // SAFETY: shell calls on this thread (COM is up); the icon is kept for the life of the process.
                let target = unsafe { lnk_target(&p) };
                // a built-in app is drawn as the design's glyph: no icon to extract, the panel just repaints with it
                if glyph_with(&p, || target.clone()).is_none() {
                    let ic = unsafe { lnk_icon(&p, &target, ICON_PX.load(Rlx)) };
                    keep_icon(p, ic);
                }
                n += 1;
                if n.is_multiple_of(6) {
                    ui::panel::refresh(); // half a page at a time: icons appear while the rest load
                }
            }
        }
        ui::panel::refresh();
        if com {
            // SAFETY: pairs the CoInitializeEx above.
            unsafe { CoUninitialize() };
        }
    });
}

/// A shell image of a file: its thumbnail when available, else its icon. Size in device pixels of what came back.
pub struct Image {
    pub icon: windows::Win32::UI::WindowsAndMessaging::HICON,
    pub w: i32,
    pub h: i32,
    pub thumb: bool,
}

/// What the shell gave for a path: the icon as a handle value (0 = none), its size and whether it is a thumbnail.
type Shot = (usize, i32, i32, bool);
static IMAGES: Mutex<Option<HashMap<String, Shot>>> = Mutex::new(None);

pub fn image(path: &str) -> Option<Image> {
    if let Some(&(h, w, ht, thumb)) = IMAGES.lock().unwrap().as_ref().and_then(|m| m.get(path)) {
        return (h != 0).then(|| Image { icon: wicon(h as HICON), w, h: ht, thumb });
    }
    if on_network(path) {
        return None; // the shell would wait for the share on this thread (once per frame, if it is down)
    }
    let px = ICON_PX.load(Rlx);
    // SAFETY: shell calls on this thread.
    let got = unsafe { shell_image(path, px, true).map(|(i, w, h)| (i, w, h, true)).or_else(|| shell_image(path, px, false).map(|(i, w, h)| (i, w, h, false))) };
    let (h, w, ht, thumb) = got.map_or((0, 0, 0, false), |(i, w, h, t)| (i as usize, w, h, t));
    let mut all = IMAGES.lock().unwrap();
    let all = all.get_or_insert_with(HashMap::new);
    if all.len() >= 256 {
        // the paths of recent files and search results come and go: start over rather than keep every icon for the whole session
        for (_, (old, ..)) in all.drain().filter(|(_, v)| v.0 != 0) {
            // SAFETY: icons made by `shell_image`, owned by this cache; the renderer drops its bitmaps of them first.
            unsafe {
                ui::gfx::retire_icon(wicon(old as HICON));
                DestroyIcon(old as HICON);
            }
        }
    }
    all.insert(path.to_string(), (h, w, ht, thumb));
    (h != 0).then(|| Image { icon: wicon(h as HICON), w, h: ht, thumb })
}

/// The shell's picture of a file: the cached thumbnail (`thumb`) or the icon. The icon and the size the shell made it at.
unsafe fn shell_image(path: &str, px: i32, thumb: bool) -> Option<(HICON, i32, i32)> {
    use windows::{
        Win32::{
            Foundation::SIZE,
            UI::Shell::{IShellItem, IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY, SIIGBF_INCACHEONLY, SIIGBF_THUMBNAILONLY},
        },
        core::Interface as _,
    };
    let item = SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(wide(path).as_ptr()), None).ok()?;
    let f = item.cast::<IShellItemImageFactory>().ok()?;
    // only a cached thumbnail: making one here would stall the frame that asked (search results, Start); the pictures that must
    // show without a cache are decoded by the panel itself (`Canvas::image`)
    let flags = if thumb { SIIGBF_THUMBNAILONLY | SIIGBF_INCACHEONLY } else { SIIGBF_ICONONLY };
    let bmp = f.GetImage(SIZE { cx: px, cy: px }, flags).ok()?;
    let color = bmp.0 as HBITMAP;
    let mut info: BITMAP = zeroed();
    GetObjectW(color, size_of::<BITMAP>() as i32, &mut info as *mut _ as *mut _);
    let (w, h) = (info.bmWidth.max(1), info.bmHeight.max(1));
    let mask = CreateBitmap(w, h, 1, 1, null()); // ignored: the 32-bit colour bitmap carries the alpha
    let ii = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
    let ic = CreateIconIndirect(&ii);
    DeleteObject(mask);
    DeleteObject(color);
    (!ic.is_null()).then_some((ic, w, h))
}

// ---------- launching ----------

/// Starts an app and counts the launch (the search ranks by it).
pub fn launch(app: &App) {
    if wstr_of(&app.path).starts_with("shell:") || steam_id(&app.path).is_some() {
        bump_name(&app.name); // open() counts only .lnk files
    }
    // SAFETY: `open` hands the path to the shell.
    unsafe { open(&app.path) };
}

pub fn launch_admin(app: &App) {
    // SAFETY: a shell call with NUL-terminated strings.
    unsafe { ShellExecuteW(null_mut(), wide("runas").as_ptr(), app.path.as_ptr(), null(), null(), SW_SHOWNORMAL) };
}

/// Shows the shortcut's folder, or a game's own folder (Store apps have no file to show).
pub fn reveal(app: &App) {
    match game_of(&app.path) {
        Some(g) => winrust_common::reveal(&g.dir.to_string_lossy()),
        None => winrust_common::reveal(&wstr_of(&app.path)),
    }
}

/// An app that has a file to run elevated (not a Store app, not a game: Steam starts those).
pub fn is_file(app: &App) -> bool {
    !wstr_of(&app.path).starts_with("shell:") && steam_id(&app.path).is_none()
}

/// An app that has a place to show in a folder: a file, or a game's folder.
pub fn has_place(app: &App) -> bool {
    is_file(app) || steam_id(&app.path).is_some()
}

// ---------- recent files ----------

pub struct Recent {
    pub name: String,
    pub path: String,
    /// "Today, 08:12", "Yesterday, 18:20" or the date.
    pub when: String,
    pub day: usize,
    /// A folder, looked up once here: drawing must not touch the disk (it can be a network share that went away).
    pub dir: bool,
}

/// The files and folders the user opened last, newest first: the shortcuts of the shell's Recent folder, resolved.
pub fn recent(n: usize) -> Vec<Recent> {
    let Some(dir) = recent_dir() else { return Vec::new() };
    let mut lnks: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    lnks.sort_by_key(|l| std::cmp::Reverse(l.0));
    let mut out: Vec<Recent> = Vec::new();
    for (t, lnk) in lnks.into_iter().take(120) {
        let Some((target, was_dir)) = link_info(&lnk) else { continue };
        let tp = std::path::Path::new(&target);
        // a share that is down would hold the bar for the length of the network's timeout, once per file: the shortcut's own
        // record says whether it is a folder, and a file on a share is taken to still be there
        let net = on_network(&target);
        if (!net && !tp.exists()) || out.iter().any(|r| r.path.eq_ignore_ascii_case(&target)) {
            continue;
        }
        let name = tp.file_name().map_or_else(|| target.clone(), |n| n.to_string_lossy().to_string());
        let dir = if net { was_dir } else { tp.is_dir() };
        let (when, day) = when_label(t);
        let when = if dir { format!("{} · {when}", t!("Папка", "Folder", ja: "フォルダー", pt: "Pasta", zh: "文件夹")) } else { when };
        out.push(Recent { name, path: target, when, day, dir });
        if out.len() == n {
            break;
        }
    }
    out
}

fn recent_dir() -> Option<PathBuf> {
    use windows::Win32::UI::Shell::{FOLDERID_Recent, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    // SAFETY: the returned shell string is freed once.
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Recent, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().unwrap_or_default();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
        Some(PathBuf::from(s))
    }
}

/// Remove all shortcuts to this target so a duplicate cannot reappear on the next refresh.
pub fn remove_recent(target: &str) -> bool {
    recent_dir().is_some_and(|dir| remove_recent_in(&dir, target))
}

fn remove_recent_in(dir: &std::path::Path, target: &str) -> bool {
    remove_recent_with(dir, target, link_path)
}

fn remove_recent_with(dir: &std::path::Path, target: &str, resolve: impl Fn(&std::path::Path) -> Option<String>) -> bool {
    let mut removed = false;
    let mut failed = false;
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) && resolve(&path).is_some_and(|p| p.eq_ignore_ascii_case(target)) {
            if std::fs::remove_file(path).is_ok() { removed = true; } else { failed = true; }
        }
    }
    removed && !failed
}

/// What a shortcut points at, as written in it (not lower-cased).
pub(crate) fn link_path(lnk: &std::path::Path) -> Option<String> {
    link_info(lnk).map(|i| i.0)
}

/// What a shortcut points at, and whether it pointed at a folder when the shortcut was written (read from the shortcut, the
/// target is not touched).
fn link_info(lnk: &std::path::Path) -> Option<(String, bool)> {
    use windows::Win32::Storage::FileSystem::WIN32_FIND_DATAW;
    let w = wide(&lnk.to_string_lossy());
    // SAFETY: COM on this thread; the buffers are locals.
    unsafe {
        let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        sl.cast::<IPersistFile>().ok()?.Load(PCWSTR(w.as_ptr()), STGM(0)).ok()?;
        let mut b = [0u16; 520];
        let mut fd: WIN32_FIND_DATAW = zeroed();
        sl.GetPath(&mut b, &mut fd, 0).ok()?;
        let p = String::from_utf16_lossy(&b[..b.iter().position(|&c| c == 0)?]);
        (!p.is_empty()).then_some((p, fd.dwFileAttributes & 0x10 != 0))
    }
}

/// A path on a network share (UNC, or a mapped drive): touching it can wait for the network.
fn on_network(p: &str) -> bool {
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    let b = p.as_bytes();
    // SAFETY: a NUL-terminated root string.
    p.starts_with(r"\\") || (b.len() >= 2 && b[1] == b':' && unsafe { GetDriveTypeW(wide(&format!("{}:\\", b[0] as char)).as_ptr()) } == 4) // DRIVE_REMOTE
}

/// "Today, 08:12" / "Yesterday, 18:20" / "11/20/2026, 09:05" in the user's own format.
fn when_label(t: std::time::SystemTime) -> (String, usize) {
    use windows_sys::Win32::{Foundation::FILETIME, System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime}};
    let secs = t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let ticks = (secs + 11_644_473_600) * 10_000_000;
    // SAFETY: plain conversions into locals.
    let (then, now) = unsafe {
        let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
        let (mut utc, mut local): (SYSTEMTIME, SYSTEMTIME) = (zeroed(), zeroed());
        FileTimeToSystemTime(&ft, &mut utc);
        SystemTimeToTzSpecificLocalTime(null(), &utc, &mut local);
        let mut now: SYSTEMTIME = zeroed();
        GetLocalTime(&mut now);
        (local, now)
    };
    let days_ago = day_number(now.wMonth, now.wDay, now.wYear) - day_number(then.wMonth, then.wDay, then.wYear);
    // SAFETY: formatting into local buffers.
    let (date, time) = unsafe {
        let mut d = [0u16; 40];
        let mut tm = [0u16; 20];
        let nd = GetDateFormatW(0x0400, 1, &then, null(), d.as_mut_ptr(), 40).max(1) as usize - 1; // DATE_SHORTDATE
        let nt = GetTimeFormatW(0x0400, 2, &then, null(), tm.as_mut_ptr(), 20).max(1) as usize - 1; // TIME_NOSECONDS
        (String::from_utf16_lossy(&d[..nd]), String::from_utf16_lossy(&tm[..nt]))
    };
    (day_label(days_ago, &date, &time), day_group(days_ago))
}

fn day_group(days_ago: i64) -> usize { if days_ago <= 0 { 0 } else if days_ago == 1 { 1 } else { 2 } }

fn day_label(days_ago: i64, date: &str, time: &str) -> String {
    match days_ago {
        0 => format!("{}, {time}", t!("Сегодня", "Today", ja: "今日", pt: "Hoje", zh: "今天")),
        1 => format!("{}, {time}", t!("Вчера", "Yesterday", ja: "昨日", pt: "Ontem", zh: "昨天")),
        _ => format!("{date}, {time}"),
    }
}

/// Days from a fixed epoch to a calendar day (the usual civil-date arithmetic), to tell today from yesterday.
fn day_number(m: u16, d: u16, y: u16) -> i64 {
    let (y, m, d) = (i64::from(y) - i64::from(m <= 2), i64::from(m), i64::from(d));
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy
}

// ---------- the Run box's history ----------

/// What was typed in the Run box last (Windows keeps it under `RunMRU`, newest first in `MRUList`), without the `\1` it appends.
pub fn run_history(n: usize) -> Vec<String> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Explorer\RunMRU");
    let read = |name: &str| -> Option<String> {
        let (mut buf, mut len) = ([0u16; 520], 1040u32);
        // SAFETY: a local buffer and its size in bytes.
        let ok = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, null_mut(), buf.as_mut_ptr().cast(), &mut len) };
        (ok == 0).then(|| String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)]))
    };
    let order = read("MRUList").unwrap_or_default();
    order.chars().filter_map(|c| read(&c.to_string())).map(|s| s.trim_end_matches(r"\1").to_string()).filter(|s| !s.is_empty()).take(n).collect()
}

// ---------- the account ----------

/// The name of the Windows account (its full name when it has one) and a second line under it.
pub fn user() -> (String, String) {
    use windows_sys::Win32::Security::Authentication::Identity::{GetUserNameExW, NameDisplay};
    let login = std::env::var("USERNAME").unwrap_or_default();
    // SAFETY: a local buffer and its size.
    let full = unsafe {
        let (mut b, mut n) = ([0u16; 256], 256u32);
        if GetUserNameExW(NameDisplay, b.as_mut_ptr(), &mut n) { String::from_utf16_lossy(&b[..n as usize]) } else { String::new() }
    };
    let name = if full.trim().is_empty() { login.clone() } else { full };
    // the account's name under its full name; without a full name, the computer it lives on
    let sub = if name.eq_ignore_ascii_case(&login) { std::env::var("COMPUTERNAME").unwrap_or_default() } else { login };
    (name, sub)
}

/// The account's picture as a round icon (64 px), or null when the account has none. Windows keeps it in
/// `%APPDATA%\Microsoft\Windows\AccountPictures\*.accountpicture-ms`, a container with the picture in several sizes as JPEG or PNG
/// streams; older and domain setups leave a plain `<user>.png`/`.jpg` under `ProgramData\Microsoft\User Account Pictures`.
pub fn avatar() -> windows::Win32::UI::WindowsAndMessaging::HICON {
    static AVATAR: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let ic = *AVATAR.get_or_init(|| {
        let mut files: Vec<(std::time::SystemTime, PathBuf)> = std::env::var_os("APPDATA")
            .map(|a| PathBuf::from(a).join(r"Microsoft\Windows\AccountPictures"))
            .and_then(|d| std::fs::read_dir(d).ok())
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("accountpicture-ms")))
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
            .collect();
        files.sort_by_key(|f| std::cmp::Reverse(f.0));
        let user = std::env::var("USERNAME").unwrap_or_default();
        let plain = ["png", "jpg"].map(|x| PathBuf::from(std::env::var_os("ProgramData").unwrap_or_default()).join(format!(r"Microsoft\User Account Pictures\{user}.{x}")));
        let paths = files.into_iter().map(|f| f.1).chain(plain);
        paths.filter_map(|p| std::fs::read(p).ok()).find_map(|b| round_picture(&b)).map_or(0, |ic| ic as usize)
    });
    wicon(ic as HICON)
}

/// The biggest picture found in `data` (JPEG and PNG streams, wherever they start), cut to a circle of 64 px.
fn round_picture(data: &[u8]) -> Option<HICON> {
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapInterpolationModeHighQualityCubic,
        WICBitmapPaletteTypeMedianCut, WICDecodeMetadataCacheOnDemand,
    };
    const N: u32 = 64;
    let starts: Vec<usize> = (0..data.len().saturating_sub(4)).filter(|&i| data[i..].starts_with(&[0xFF, 0xD8, 0xFF]) || data[i..].starts_with(&[0x89, 0x50, 0x4E, 0x47])).collect();
    // SAFETY: WIC on this thread; every buffer outlives the calls that read it.
    let best = unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let mut best: Option<(u32, Vec<u8>)> = None;
        for (n, &s) in starts.iter().enumerate() {
            let part = &data[s..starts.get(n + 1).copied().unwrap_or(data.len())];
            let decoded = (|| {
                let stream = wic.CreateStream().ok()?;
                stream.InitializeFromMemory(part).ok()?;
                let frame = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?.GetFrame(0).ok()?;
                let (mut w, mut h) = (0, 0);
                frame.GetSize(&mut w, &mut h).ok()?;
                let conv = wic.CreateFormatConverter().ok()?;
                conv.Initialize(&frame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
                let scaler = wic.CreateBitmapScaler().ok()?;
                scaler.Initialize(&conv, N, N, WICBitmapInterpolationModeHighQualityCubic).ok()?;
                let mut px = vec![0u8; (N * N * 4) as usize];
                scaler.CopyPixels(std::ptr::null(), N * 4, &mut px).ok()?;
                Some((w.min(h), px))
            })();
            if let Some((side, px)) = decoded
                && side >= 32
                && best.as_ref().is_none_or(|b| side > b.0)
            {
                best = Some((side, px));
            }
        }
        best?.1
    };
    // the circle: a pixel's coverage by its distance from the middle, the colour premultiplied by it
    let mut px = best;
    for (i, p) in px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i as u32 % N) as f32 + 0.5, (i as u32 / N) as f32 + 0.5);
        let d = ((x - N as f32 / 2.0).powi(2) + (y - N as f32 / 2.0).powi(2)).sqrt();
        let cov = (N as f32 / 2.0 - d + 0.5).clamp(0.0, 1.0);
        p.iter_mut().for_each(|c| *c = (f32::from(*c) * cov).round() as u8);
    }
    // SAFETY: GDI bitmaps built from the buffer and handed to an icon, which copies them.
    unsafe {
        let color = CreateBitmap(N as i32, N as i32, 1, 32, px.as_ptr().cast());
        let mask = CreateBitmap(N as i32, N as i32, 1, 1, null());
        let ii = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let ic = CreateIconIndirect(&ii);
        DeleteObject(mask);
        DeleteObject(color);
        (!ic.is_null()).then_some(ic)
    }
}

// ---------- power ----------

/// Lock and sleep (restart and shut down ask first, in `power_click`).
pub fn lock() {
    let _ = Command::new("rundll32.exe").args(["user32.dll,LockWorkStation"]).creation_flags(NO_WINDOW).spawn();
}

/// Sleep (S3 / modern standby), never hibernate. SetSuspendState needs the shutdown privilege switched on in our token; it
/// returns only after wake-up, so it runs on its own thread. (Not `rundll32 powrprof.dll,SetSuspendState`: rundll32 passes garbage
/// arguments and the PC hibernates instead of sleeping whenever hibernation is on.)
pub fn sleep() {
    std::thread::spawn(sleep_now);
}

pub fn sleep_now() {
    use windows_sys::Win32::{
        Security::{AdjustTokenPrivileges, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES},
        System::{Power::SetSuspendState, Threading::{GetCurrentProcess, OpenProcessToken}},
    };
    unsafe {
        let mut tok = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES, &mut tok) != 0 {
            let mut tp: TOKEN_PRIVILEGES = zeroed();
            tp.PrivilegeCount = 1;
            tp.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
            if LookupPrivilegeValueW(null(), wide("SeShutdownPrivilege").as_ptr(), &mut tp.Privileges[0].Luid) != 0 {
                AdjustTokenPrivileges(tok, 0, &tp, 0, null_mut(), null_mut());
            }
            CloseHandle(tok);
        }
        SetSuspendState(false, false, false);
    }
}

// ---------- the design's glyphs for built-in apps ----------

// the line icons of the Obsidian mockup's app tables (`P1`, `P2`, `CMDS` in Main.v5.html), on a 24 x 24 grid
const G_TERMINAL: &str = "M4 5h16v14H4zM7.5 10l3 2.5-3 2.5M13 15h4";
const G_PHOTOS: &str = "M4 5h16v14H4zM4 16l5-5 4 4 3-3 4 4M15.5 9.5h.01";
const G_DISK: &str = "M4 4h9v10H4zM15 4h5v6h-5zM15 12h5v8h-5zM4 16h9v4H4z";
const G_VIDEO: &str = "M4 6h16v12H4zM10 9.5v5l4.5-2.5z"; // the video player's mockup (VideoPlayer.dc.html): a screen with a play triangle
const G_CALC: &str = "M6 3h12v18H6zM9 7h6M9 11h.01M12 11h.01M15 11h.01M9 14h.01M12 14h.01M15 14h.01M9 17h.01M12 17h.01M15 17h.01";
const G_NOTEPAD: &str = "M6 3h9l3 3v15H6zM9 9h6M9 13h6M9 17h4";
const G_CALENDAR: &str = "M4 6h16v14H4zM4 10h16M8 3v4M16 3v4";
const G_CLOCK: &str = "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 7v5l3 2";
const G_CAMERA: &str = "M4 8h4l2-3h4l2 3h4v11H4zM12 16.5a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7z";
const G_PAINT: &str = "M12 21a9 9 0 1 1 9-9c0 2-1.5 3-3 3h-2a2 2 0 0 0-1.5 3.3A2 2 0 0 1 12 21zM7.5 11h.01M10 7.5h.01M14.5 7.5h.01";
const G_SNIPPING: &str = "M6 9a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM6 21a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM8.1 7.9L20 20M8.1 16.1L20 4";
const G_MAPS: &str = "M9 4L3 6v14l6-2 6 2 6-2V4l-6 2zM9 4v14M15 6v14";
const G_WEATHER: &str = "M7 18a4 4 0 0 1-.5-8 5.5 5.5 0 0 1 10.6-1.3A4.5 4.5 0 0 1 17 18z";
const G_STORE: &str = "M4 8h16l-1 12H5zM9 8V6a3 3 0 0 1 6 0v2";
const G_RECORDER: &str = "M12 3a3 3 0 0 0-3 3v6a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3zM5 11a7 7 0 0 0 14 0M12 18v3";
const G_CONTROL: &str = "M4 7h10M18 7h2M4 17h2M10 17h10M14 5v4M6 15v4";
const G_REGISTRY: &str = "M12 3l8 4.5v9L12 21l-8-4.5v-9zM12 12l8-4.5M12 12v9M12 12L4 7.5";
const G_GEAR: &str = ui::icons::GEAR;

/// Built-in apps and our own, by what is the same in every language and on every machine: a Store app's package family name
/// (`Microsoft.WindowsCalculator_8wekyb3d8bbwe!App` -> `microsoft.windowscalculator`, or `family!app` where one package holds several
/// apps), the id of a shell app (`Microsoft.Windows.ControlPanel`), or the file name of an exe (also a shortcut's target). Lower case.
const BUILTIN: &[(&str, &str)] = &[
    // ours
    ("rust-settings.exe", G_GEAR),
    ("warp-oss.exe", G_TERMINAL), // WinRust Terminal, the Warp-based one the installer downloads
    ("rs-term.exe", G_TERMINAL), // the old built-in terminal's exe; its crate is rust-term
    ("photoview.exe", G_PHOTOS),
    ("videoview.exe", G_VIDEO),
    ("winrust-disk.exe", G_DISK),
    ("wiztree.exe", G_DISK), // the name before v0.5.10: shortcuts and pins made then still point at it
    // Windows: the design's tables
    ("windows.immersivecontrolpanel", G_GEAR), // Settings
    ("microsoft.windowsterminal", G_TERMINAL),
    ("microsoft.windowsterminalpreview", G_TERMINAL),
    ("wt.exe", G_TERMINAL),
    ("windowsterminal.exe", G_TERMINAL),
    ("cmd.exe", G_TERMINAL),
    ("powershell.exe", G_TERMINAL),
    ("pwsh.exe", G_TERMINAL),
    ("microsoft.windows.photos", G_PHOTOS),
    ("microsoft.windowscalculator", G_CALC),
    ("calc.exe", G_CALC),
    ("microsoft.windowsnotepad", G_NOTEPAD),
    ("notepad.exe", G_NOTEPAD),
    ("microsoft.windowscommunicationsapps!microsoft.windowslive.calendar", G_CALENDAR),
    ("microsoft.windowsalarms", G_CLOCK),
    ("microsoft.windowscamera", G_CAMERA),
    ("microsoft.paint", G_PAINT),
    ("mspaint.exe", G_PAINT),
    ("microsoft.screensketch", G_SNIPPING),
    ("snippingtool.exe", G_SNIPPING),
    ("microsoft.windowsmaps", G_MAPS),
    ("microsoft.bingweather", G_WEATHER),
    ("microsoft.windowsstore", G_STORE),
    ("microsoft.windowssoundrecorder", G_RECORDER),
    ("soundrecorder.exe", G_RECORDER),
    ("microsoft.windows.controlpanel", G_CONTROL),
    ("regedit.exe", G_REGISTRY),
    ("msconfig.exe", G_GEAR),
];

/// The design's glyph for a built-in app, if `what` is one: a `shell:AppsFolder\<id>` path or a bare app id, an exe path, or a
/// `.lnk` (its target is asked from `target`, which is only called for a shortcut). Case and language do not matter.
pub fn builtin_glyph(what: &str, target: impl FnOnce() -> String) -> Option<&'static str> {
    let w = what.trim().to_lowercase();
    let by = |k: &str| BUILTIN.iter().find(|(name, _)| *name == k).map(|(_, d)| *d);
    let by_file = |p: &str| by(p.rsplit(['\\', '/']).next().unwrap_or(p));
    if w.ends_with(".lnk") {
        return by_file(&target().to_lowercase());
    }
    let id = w.strip_prefix(r"shell:appsfolder\").unwrap_or(&w);
    if let Some((family, app)) = id.split_once('!') {
        let family = family.split('_').next().unwrap_or(family);
        return by(&format!("{family}!{app}")).or_else(|| by(family));
    }
    if id.ends_with(".exe") { by_file(id) } else { by(id) }
}

static GLYPHS: Mutex<Option<HashMap<Vec<u16>, Option<&'static str>>>> = Mutex::new(None); // by path; None = it keeps its real icon

fn glyph_with(path: &[u16], target: impl FnOnce() -> String) -> Option<&'static str> {
    if let Some(&g) = GLYPHS.lock().unwrap().as_ref().and_then(|m| m.get(path)) {
        return g;
    }
    let g = builtin_glyph(&wstr_of(path), target);
    GLYPHS.lock().unwrap().get_or_insert_with(HashMap::new).insert(path.to_vec(), g);
    g
}

/// The design's line glyph an app is drawn with instead of its icon (a built-in Windows app, or one of ours); None = it keeps its
/// real icon. Looked up once per path; a shortcut's target is read on the first ask.
pub fn glyph(path: &[u16]) -> Option<&'static str> {
    // SAFETY: a shell link read on this thread (COM is up on the UI threads and on the icon thread).
    glyph_with(path, || unsafe { lnk_target(path) })
}

/// The glyph if it has been looked up already: a panel that draws every frame must not read shortcuts. [`icon`] and the icon thread
/// ([`warm_icons`]) look up what a page needs.
pub fn glyph_ready(path: &[u16]) -> Option<&'static str> {
    GLYPHS.lock().unwrap().as_ref().and_then(|m| m.get(path)).copied().flatten()
}

/// The two colours of the tile a built-in app's glyph stands on in the Start launcher (the design's `C` table: a gradient from the
/// first down to the second), by the glyph itself: Settings is steel, Photos rose, Terminal the dark tile.
pub fn glyph_tint(d: &str) -> (u32, u32) {
    const DARK: (u32, u32) = (0x3d404b, 0x17181d);
    [
        (G_GEAR, (0xa9b1c4, 0x596178)),
        (G_PHOTOS, (0xff9cba, 0xd6507d)),
        (G_VIDEO, (0xff8a65, 0xd6452b)), // the player's own tile (look::tile::FROM, TO)
        (G_DISK, (0x66d8c0, 0x21806c)),
        (G_NOTEPAD, (0xffc56e, 0xdf861c)),
        (G_CALENDAR, (0xff8a8a, 0xcf3b45)),
        (G_PAINT, (0xd4bbff, 0x8a60e6)),
        (G_SNIPPING, (0xff9cba, 0xd6507d)),
        (G_MAPS, (0x72e3a3, 0x21925a)),
        (G_WEATHER, (0x88ceff, 0x3a7de0)),
        (G_STORE, (0x6eaaff, 0x2f5fc8)),
        (G_RECORDER, (0xff8a8a, 0xcf3b45)),
        (G_CONTROL, (0x5aa9ff, 0x2f6fe0)),
        (G_REGISTRY, (0x9aa3b8, 0x596178)),
    ]
    .into_iter()
    .find(|(g, _)| *g == d)
    .map_or(DARK, |(_, c)| c)
}

/// For `--render-panel start`: the app list is the design's own and nothing is pinned, so that a published picture shows none of
/// this machine's apps. The list is kept in the order given (the design's), not A to Z.
pub fn set_demo(list: Vec<(String, Vec<u16>)>) {
    *APPS.lock().unwrap() = list;
    *RANKS.lock().unwrap() = None;
    PINNED.lock().unwrap().clear();
}

/// For `--render-panel`: builtin apps the machine may not have (this one has no Calculator), first in the list.
pub fn add_demo_builtins() {
    const DEMO: [(&str, &str); 9] = [
        ("Settings", r"shell:AppsFolder\windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel"),
        ("Calculator", r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"),
        ("Notepad", r"shell:AppsFolder\Microsoft.WindowsNotepad_8wekyb3d8bbwe!App"),
        ("Terminal", r"shell:AppsFolder\Microsoft.WindowsTerminal_8wekyb3d8bbwe!App"),
        ("Paint", r"shell:AppsFolder\Microsoft.Paint_8wekyb3d8bbwe!App"),
        ("Snipping Tool", r"shell:AppsFolder\Microsoft.ScreenSketch_8wekyb3d8bbwe!App"),
        ("Clock", r"shell:AppsFolder\Microsoft.WindowsAlarms_8wekyb3d8bbwe!App"),
        ("Microsoft Store", r"shell:AppsFolder\Microsoft.WindowsStore_8wekyb3d8bbwe!App"),
        ("Weather", r"shell:AppsFolder\Microsoft.BingWeather_8wekyb3d8bbwe!App"),
    ];
    let mut apps = APPS.lock().unwrap();
    let mut ranks = RANKS.lock().unwrap();
    for (i, (name, id)) in DEMO.iter().enumerate() {
        apps.insert(i, (name.to_string(), wide(id)));
        ranks.get_or_insert_with(HashMap::new).insert(wide(id), GLYPH_RANK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_program_targets_belong_in_the_app_list() {
        for p in [r"C:\Apps\Firefox.EXE", r"C:\Windows\System32\diskmgmt.msc", r"C:\Apps\launcher.cmd"] {
            assert!(executable_target(p), "{p}");
        }
        for p in [r"C:\Apps\Folder", r"C:\Apps\Manual.pdf", r"C:\Apps\readme.txt", r"C:\Apps\Website.url"] {
            assert!(!executable_target(p), "{p}");
        }
    }

    #[test]
    fn search_finds_the_classic_panels_the_machine_has_once() {
        let sys = r"C:\Windows\System32";
        let all = classic_panels(&[], sys, |_| true);
        assert_eq!(all.len(), CLASSIC.len());
        assert!(all.iter().any(|(_, p)| p == r"C:\Windows\System32\devmgmt.msc"));
        // a missing file (a trimmed Windows) is left out
        let some = classic_panels(&[], sys, |p| !p.ends_with("diskmgmt.msc"));
        assert_eq!(some.len(), CLASSIC.len() - 1);
        // an app of the same name (a shortcut in the Start menu) is not listed twice, whatever its case
        let named = all[0].0.to_uppercase();
        assert!(!classic_panels(std::slice::from_ref(&named), sys, |_| true).iter().any(|(n, _)| n.eq_ignore_ascii_case(&named)));
        // every name is there in every language
        assert!(CLASSIC.iter().all(|c| [c.0, c.1, c.2, c.3, c.4].iter().all(|n| !n.is_empty())));
    }

    #[test]
    fn built_in_apps_are_matched_by_id_or_exe_not_by_name() {
        let no = String::new;
        // Store apps: the package family name, whatever the publisher hash and the app's own id
        assert_eq!(builtin_glyph(r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", no), Some(G_CALC));
        assert_eq!(builtin_glyph("MICROSOFT.WINDOWSNOTEPAD_8WEKYB3D8BBWE!APP", no), Some(G_NOTEPAD));
        assert_eq!(builtin_glyph(r"shell:AppsFolder\Microsoft.Paint_8wekyb3d8bbwe!App", no), Some(G_PAINT));
        assert_eq!(builtin_glyph(r"shell:AppsFolder\Microsoft.ScreenSketch_8wekyb3d8bbwe!App", no), Some(G_SNIPPING));
        assert_eq!(builtin_glyph("Microsoft.WindowsAlarms_8wekyb3d8bbwe!App", no), Some(G_CLOCK));
        assert_eq!(builtin_glyph("Microsoft.WindowsCamera_8wekyb3d8bbwe!App", no), Some(G_CAMERA));
        assert_eq!(builtin_glyph("Microsoft.WindowsMaps_8wekyb3d8bbwe!App", no), Some(G_MAPS));
        assert_eq!(builtin_glyph("Microsoft.BingWeather_8wekyb3d8bbwe!App", no), Some(G_WEATHER));
        assert_eq!(builtin_glyph("Microsoft.WindowsStore_8wekyb3d8bbwe!App", no), Some(G_STORE));
        assert_eq!(builtin_glyph("Microsoft.WindowsSoundRecorder_8wekyb3d8bbwe!App", no), Some(G_RECORDER));
        assert_eq!(builtin_glyph("Microsoft.Windows.Photos_8wekyb3d8bbwe!App", no), Some(G_PHOTOS));
        assert_eq!(builtin_glyph("Microsoft.WindowsTerminal_8wekyb3d8bbwe!App", no), Some(G_TERMINAL));
        assert_eq!(builtin_glyph("windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel", no), Some(G_GEAR));
        assert_eq!(builtin_glyph(r"shell:AppsFolder\Microsoft.Windows.ControlPanel", no), Some(G_CONTROL));
        // one package, several apps: only the calendar of Mail and Calendar
        assert_eq!(builtin_glyph("microsoft.windowscommunicationsapps_8wekyb3d8bbwe!microsoft.windowslive.calendar", no), Some(G_CALENDAR));
        assert_eq!(builtin_glyph("microsoft.windowscommunicationsapps_8wekyb3d8bbwe!microsoft.windowslive.mail", no), None);
        // exes, by path or as the AppsFolder lists them
        assert_eq!(builtin_glyph(r"C:\Windows\System32\NOTEPAD.EXE", no), Some(G_NOTEPAD));
        assert_eq!(builtin_glyph(r"shell:AppsFolder\{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\cmd.exe", no), Some(G_TERMINAL));
        assert_eq!(builtin_glyph(r"shell:AppsFolder\{F38BF404-1D43-42F2-9305-67DE0B28FC23}\regedit.exe", no), Some(G_REGISTRY));
        assert_eq!(builtin_glyph(r"C:\Windows\System32\mspaint.exe", no), Some(G_PAINT));
        assert_eq!(builtin_glyph(r"C:\Windows\System32\SnippingTool.exe", no), Some(G_SNIPPING));
        // control.exe also opens Administrative Tools and the like (their shortcuts differ only in the arguments): not Control Panel
        assert_eq!(builtin_glyph(r"C:\Windows\System32\control.exe", no), None);
        // ours
        assert_eq!(builtin_glyph(r"C:\Program Files\rust-settings\Rust-Settings.exe", no), Some(G_GEAR));
        assert_eq!(builtin_glyph(r"shell:AppsFolder\{6D809377-6AF0-444B-8957-A3773F02200E}\rs-term\rs-term.exe", no), Some(G_TERMINAL));
        assert_eq!(builtin_glyph(r"C:\x\photoview.exe", no), Some(G_PHOTOS));
        assert_eq!(builtin_glyph(r"C:\Program Files\videoview\VideoView.exe", no), Some(G_VIDEO));
        assert_eq!(glyph_tint(G_VIDEO), (0xff8a65, 0xd6452b), "the orange of the player's tile, not the dark default");
        assert_eq!(builtin_glyph(r"C:\x\winrust-disk.exe", no), Some(G_DISK));
        assert_eq!(builtin_glyph(r"C:\x\wiztree.exe", no), Some(G_DISK), "a pin made under the old name");
    }

    #[test]
    fn a_shortcut_is_matched_by_its_target_and_other_apps_keep_their_icons() {
        // the name of the .lnk is localized ("Блокнот.lnk"): only the target counts
        assert_eq!(builtin_glyph(r"C:\ProgramData\Start Menu\Programs\Accessories\Блокнот.lnk", || r"c:\windows\system32\notepad.exe".into()), Some(G_NOTEPAD));
        assert_eq!(builtin_glyph(r"C:\Start Menu\Notepad.lnk", || r"c:\program files\other\other.exe".into()), None); // the name is not looked at
        assert_eq!(builtin_glyph(r"C:\Start Menu\Store app.lnk", String::new), None); // no target
        let never = || -> String { panic!("only a shortcut has a target to read") };
        assert_eq!(builtin_glyph("Chrome", never), None);
        assert_eq!(builtin_glyph(r"shell:AppsFolder\Claude_pzs8sxrjxfjjc!Claude", never), None);
        assert_eq!(builtin_glyph(r"shell:AppsFolder\{6D809377-6AF0-444B-8957-A3773F02200E}\Git\cmd\git-gui.exe", never), None);
        assert_eq!(builtin_glyph(r"C:\Games\notepad-plus-plus.exe", never), None); // the whole file name, not a prefix
        assert_eq!(builtin_glyph("Microsoft.WindowsCalculatorPro_8wekyb3d8bbwe!App", never), None);
    }

    fn game(id: u32, name: &str, dir: &str) -> steam::Game {
        steam::Game { appid: id, name: name.into(), dir: dir.into(), size: 0, last_played: 0, icon: None, exe: None }
    }

    #[test]
    fn a_game_with_an_entry_already_is_not_added_and_the_others_stand_among_the_apps_by_name() {
        let games = [
            game(1466860, "Age of Empires IV", r"H:\SteamLibrary\steamapps\common\Age of Empires IV"),
            game(730, "Counter-Strike 2", r"H:\SteamLibrary\steamapps\common\Counter-Strike Global Offensive"),
            game(1422450, "Deadlock", r"H:\SteamLibrary\steamapps\common\Deadlock"),
            game(1812620, "DSX", r"H:\SteamLibrary\steamapps\common\DSX"),
        ];
        let mut games = games;
        games[2].exe = Some(r"H:\SteamLibrary\steamapps\common\Deadlock\game\bin\win64\deadlock.exe".into());
        let entry = |n: &str, p: &str| (n.to_string(), wide(p));
        let mut v = vec![
            entry("Brave", r"C:\ProgramData\Start Menu\Brave.lnk"),
            entry("Deadlock Launcher", r"C:\ProgramData\Start Menu\Steam\Deadlock.lnk"), // the game's main program: its duplicate, hidden
            entry("Deadlock Config", r"C:\ProgramData\Start Menu\Steam\Deadlock Config.lnk"), // another program of its folder: stays
            entry("age of empires iv", r"C:\ProgramData\Start Menu\AoE.lnk"), // named as the game (any case), whatever it leads to: hidden
            entry("Zoom", r"C:\ProgramData\Start Menu\Zoom.lnk"),
            entry("Steam", r"C:\ProgramData\Start Menu\Steam.lnk"),
            entry("dsx", "steam://rungameid/1812620"), // an entry that is already the game's own address
        ];
        let mut targets: Vec<String> = [
            "c:\\x\\brave.exe",
            r"h:\steamlibrary\steamapps\common\deadlock\game\bin\win64\deadlock.exe",
            r"h:\steamlibrary\steamapps\common\deadlock\game\bin\win64\config.exe",
            r"h:\steamlibrary\steamapps\common\age of empires iv\x.exe",
            "c:\\x\\zoom.exe",
            r"c:\program files (x86)\steam\steam.exe",
            "steam://rungameid/1812620",
        ]
        .map(String::from)
        .to_vec();
        add_games(&mut v, &mut targets, &games);
        let names: Vec<&str> = v.iter().map(|a| a.0.as_str()).collect();
        // every game has its entry, once; the shortcuts that only duplicate one are gone, the others (a config tool of its folder) stay
        assert_eq!(names, ["Age of Empires IV", "Brave", "Counter-Strike 2", "Deadlock", "Deadlock Config", "dsx", "Steam", "Zoom"]);
        assert_eq!(v.len(), targets.len());
        assert_eq!(wstr_of(&v[3].1), "steam://rungameid/1422450");
        assert_eq!(wstr_of(&v[5].1), "steam://rungameid/1812620", "the entry that was the address is the game's");
        // the targets stayed beside their entries
        assert_eq!(wstr_of(&v[0].1), "steam://rungameid/1466860");
        assert_eq!(targets[0], "steam://rungameid/1466860");
        assert_eq!(targets[1], "c:\\x\\brave.exe");
        assert_eq!(targets[4], r"h:\steamlibrary\steamapps\common\deadlock\game\bin\win64\config.exe");
        assert_eq!(targets[6], r"c:\program files (x86)\steam\steam.exe");
        // nothing to add: nothing moves
        let (before, before_t) = (v.clone(), targets.clone());
        add_games(&mut v, &mut targets, &games);
        assert!(v == before && targets == before_t);
        // a library that has no games leaves the list as it is
        add_games(&mut v, &mut targets, &[]);
        assert_eq!(v.len(), 8);
        // a game whose program is not known hides nothing by target (only by name), and a shortcut that is not a .lnk is never hidden
        let mut v2 = vec![entry("Dead", r"C:\a\Dead.lnk"), entry("Other", r"C:\a\Other.lnk"), entry("Dead", "shell:AppsFolder\\x!y")];
        let mut t2 = vec![r"h:\lib\dead\dead.exe".to_string(), r"h:\lib\dead\other.exe".to_string(), "x".to_string()];
        add_games(&mut v2, &mut t2, &[game(1, "Dead", r"H:\Lib\Dead")]);
        // "Dead.lnk" is the game's duplicate by name; the Store-style entry of the same name is no .lnk and stays
        assert_eq!(v2.iter().map(|a| wstr_of(&a.1)).collect::<Vec<_>>(), [r"shell:AppsFolder\x!y", "steam://rungameid/1", r"C:\a\Other.lnk"]);
    }

    /// `cargo test -p topbar --release -- --ignored --nocapture live_steam_games`: what the launcher would list for this machine's Steam and
    /// the picture each game gets (reads files and decodes pictures; starts nothing).
    #[test]
    #[ignore = "reads this machine's Steam"]
    fn live_steam_games() {
        // SAFETY: COM for this test's thread.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok() };
        let games = steam_games();
        println!("steam root: {:?}, {} games", steam::root(), games.len());
        let (mut v, mut targets) = (Vec::new(), Vec::new());
        add_games(&mut v, &mut targets, &games);
        for (name, path) in &v {
            let g = game_of(path).expect("its game");
            // SAFETY: the icon thread's call, here on the test's own.
            let ic = unsafe { game_icon(path, 64) };
            println!("{:<42} {}  | {:?} | icon file {} | icon {} | exe guess {}", name, wstr_of(path), steam_game_label(), g.icon.as_ref().map_or("-".into(), |p| p.display().to_string()), if ic.is_null() { "NONE" } else { "decoded" }, steam::main_exe(&g.dir).map_or("-".into(), |p| p.display().to_string()));
            if !ic.is_null() {
                // SAFETY: ours.
                unsafe { DestroyIcon(ic) };
            }
        }
    }

    #[test]
    fn a_game_is_told_by_its_address_alone_and_its_label_is_not_the_apps() {
        assert_eq!(steam_id(&wide("steam://rungameid/730")), Some(730));
        assert_eq!(steam_id(&wide(r"C:\a\730.lnk")), None);
        assert_eq!(steam_id(&wide(r"shell:AppsFolder\x!y")), None);
        let app = |p: &str| App { name: "X".into(), path: wide(p) };
        let (g, lnk, store) = (app("steam://rungameid/730"), app(r"C:\a\x.lnk"), app(r"shell:AppsFolder\x!y"));
        // a game: no "as administrator", but its folder can be shown; an app has both; a Store app neither
        assert!(!is_file(&g) && has_place(&g));
        assert!(is_file(&lnk) && has_place(&lnk));
        assert!(!is_file(&store) && !has_place(&store));
    }

    /// Steam's files are read again only when the libraries changed: the stamp moves with a manifest, a library folder or the pictures,
    /// and stays when nothing happened.
    #[test]
    fn the_stamp_of_the_libraries_moves_when_a_game_comes_or_goes() {
        let dir = std::env::temp_dir().join(format!("topbar-steam-stamp-{}", std::process::id()));
        let apps = dir.join("steamapps");
        std::fs::create_dir_all(&apps).unwrap();
        std::fs::write(apps.join("libraryfolders.vdf"), "\"libraryfolders\" { }").unwrap();
        let first = steam_stamp(&dir);
        assert_eq!(steam_stamp(&dir), first, "nothing happened");
        std::fs::write(apps.join("appmanifest_1.acf"), "\"AppState\" { \"appid\" \"1\" }").unwrap();
        let second = steam_stamp(&dir);
        assert_ne!(second, first, "a game was installed");
        std::fs::write(apps.join("appmanifest_1.acf"), "\"AppState\" { \"appid\" \"1\" \"StateFlags\" \"4\" }").unwrap();
        let third = steam_stamp(&dir);
        assert_ne!(third, second, "its manifest was rewritten (the install finished)");
        std::fs::remove_file(apps.join("appmanifest_1.acf")).unwrap();
        assert_ne!(steam_stamp(&dir), third, "it was removed");
        std::fs::create_dir_all(dir.join("appcache").join("librarycache").join("1")).unwrap();
        assert_ne!(steam_stamp(&dir), first, "its pictures arrived");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_pinned_game_stays_while_the_list_has_it_and_goes_when_it_is_gone() {
        let _g = LIST.lock().unwrap_or_else(|e| e.into_inner());
        let (key, other) = ("steam://rungameid/730", "steam://rungameid/731");
        *PINNED.lock().unwrap() = vec![key.to_string(), other.to_string()];
        *APPS.lock().unwrap() = vec![("Counter-Strike 2".into(), wide(key))];
        let names = |v: Vec<App>| v.into_iter().map(|a| a.name).collect::<Vec<_>>();
        assert_eq!(names(pinned()), ["Counter-Strike 2"], "the other game is not in the library: its pin waits, no tile");
        *APPS.lock().unwrap() = Vec::new();
        assert!(pinned().is_empty(), "the library does not have it now");
        PINNED.lock().unwrap().clear();
    }

    #[test]
    fn a_game_is_found_by_its_name_like_any_app_and_keeps_its_address() {
        let _g = LIST.lock().unwrap_or_else(|e| e.into_inner());
        *APPS.lock().unwrap() = vec![("Age of Empires IV".into(), wide("steam://rungameid/1466860")), ("Aegis".into(), wide(r"C:\a\aegis.lnk"))];
        let found = |q: &str| search(q).into_iter().map(|a| (a.name, wstr_of(&a.path))).collect::<Vec<_>>();
        assert_eq!(found("age of"), [("Age of Empires IV".to_string(), "steam://rungameid/1466860".to_string())]);
        assert_eq!(found("aoe")[0].0, "Age of Empires IV", "by initials");
        *APPS.lock().unwrap() = Vec::new();
    }

    #[test]
    fn a_picture_becomes_a_round_cornered_square_icon_and_a_broken_one_does_not() {
        // SAFETY: COM for WIC on this test thread.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok() };
        let dir = std::env::temp_dir().join(format!("topbar-game-icon-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // a poster (taller than wide), as Steam keeps library_600x900.jpg
        let g = ui::gfx::Gfx::new(1.0).unwrap();
        let (png, bad) = (dir.join("library_600x900.png"), dir.join("broken.jpg"));
        g.save_png(&png.to_string_lossy(), 60, 90, &vec![0xff30_80c0u32; 60 * 90]).unwrap();
        std::fs::write(&bad, b"not a picture").unwrap();
        let ic = picture_icon(&png, 64).expect("the poster is decoded");
        assert!(!ic.is_null());
        assert!(picture_icon(&bad, 64).is_none());
        // far too big a picture is refused before anything is scaled (a wide one is a small file: 8200 pixels of one colour)
        let huge = dir.join("huge.png");
        g.save_png(&huge.to_string_lossy(), 8200, 4, &vec![0xff30_80c0u32; 8200 * 4]).unwrap();
        assert!(picture_icon(&huge, 64).is_none());
        assert!(sane_size(600, 900) && sane_size(8192, 4096) && !sane_size(0, 10) && !sane_size(8193, 10) && !sane_size(10, 8193) && !sane_size(8192, 8192));
        assert!(sane_size(6000, 5000) && !sane_size(6000, 6000), "32 megapixels is the most");
        assert!(picture_icon(&dir.join("missing.png"), 64).is_none());
        // SAFETY: the icon is ours.
        unsafe { DestroyIcon(ic) };
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_corners_are_cut_and_the_middle_is_kept() {
        let n = 64u32;
        let mut px = vec![255u8; (n * n * 4) as usize];
        round_corners(&mut px, n);
        let alpha = |x: u32, y: u32| px[((y * n + x) * 4 + 3) as usize];
        assert_eq!((alpha(0, 0), alpha(63, 0), alpha(0, 63), alpha(63, 63)), (0, 0, 0, 0), "the four corners are empty");
        assert_eq!((alpha(32, 32), alpha(32, 0), alpha(0, 32), alpha(63, 32)), (255, 255, 255, 255), "the middle and the sides stay");
        assert!(alpha(3, 3) < 255, "the curve is still cutting near the corner");
        let c = |x: u32, y: u32| (0..3).all(|k| px[((y * n + x) * 4 + k) as usize] <= alpha(x, y)); // premultiplied: no channel above the coverage
        assert!(c(2, 2) && c(5, 4));
    }

    #[test]
    fn layout_flip_both_ways() {
        assert_eq!(flip_layout("сркщьу"), "chrome");
        assert_eq!(flip_layout("ntktuhfv"), "телеграм");
        assert_eq!(flip_layout("vs code"), "мы сщву");
    }

    #[test]
    fn ranking() {
        assert_eq!(score("visual studio code", "vis"), Some(0));
        assert_eq!(score("visual studio code", "cod"), Some(1));
        assert_eq!(score("visual studio code", "vsc"), Some(2));
        assert_eq!(score("calculator", "cul"), Some(3));
        assert_eq!(score("calculator", "xyz"), None);
        assert_eq!(score("calculator", ""), None);
        assert_eq!(score("v", "v"), Some(0)); // one-letter initials do not count, the prefix does
    }

    /// The tests that put an app list in the process's one (`APPS`) take this first: they run side by side.
    static LIST: Mutex<()> = Mutex::new(());

    #[test]
    fn a_query_in_the_wrong_layout_ranks_after_the_direct_matches() {
        let _g = LIST.lock().unwrap_or_else(|e| e.into_inner());
        *APPS.lock().unwrap() = vec![("Chrome".into(), wide("a")), ("Chromium".into(), wide("b")), ("Телеграм".into(), wide("c"))];
        let names = |q: &str| search(q).into_iter().map(|a| a.name).collect::<Vec<_>>();
        assert_eq!(names("chrom"), ["Chrome", "Chromium"]);
        assert_eq!(names("сркщь"), ["Chrome", "Chromium"]); // "chrom" on a Russian layout
        assert_eq!(names("ntktu"), ["Телеграм"]);
        assert!(names("  ").is_empty());
    }

    #[test]
    fn all_apps_stand_ours_then_the_browser_then_built_ins_then_the_rest() {
        let no = String::new;
        let aumid = |a: &str| builtin_glyph(a, no).is_some(); // a Store app is known by its AUMID alone
        let list = [
            ("7-Zip File Manager", "7zfm.exe"),
            ("Weather", "Microsoft.BingWeather_8wekyb3d8bbwe!App"),
            ("Terminal", r"shell:AppsFolder\{6D809377-6AF0-444B-8957-A3773F02200E}\rs-term\rs-term.exe"),
            ("calculator", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"),
            ("Brave", "brave.exe"),
            ("Task Manager", "rtaskmgr-win32.exe"),
            ("AdsPower", "adspower.exe"),
            ("Camera", "Microsoft.WindowsCamera_8wekyb3d8bbwe!App"),
            ("File manager", "rust-explorer.exe"),
            ("Chrome", "chrome.exe"),
        ];
        let exes: Vec<String> = list.iter().map(|a| a.1.rsplit(['\\', '/']).next().unwrap().to_lowercase()).collect();
        let browser = pick_browser(Some("brave.exe"), &exes);
        let rank = |a: &App| {
            let i = list.iter().position(|x| x.0 == a.name).unwrap();
            if Some(i) == browser { BROWSER_RANK } else { rank_of(&exes[i], aumid(list[i].1)) }
        };
        let apps: Vec<App> = list.iter().map(|a| App { name: a.0.into(), path: wide(a.1) }).collect();
        let names = |v: Vec<App>| v.into_iter().map(|a| a.name).collect::<Vec<_>>();
        assert_eq!(names(launcher_order(apps, rank)), ["File manager", "Task Manager", "Terminal", "Brave", "calculator", "Camera", "Weather", "7-Zip File Manager", "AdsPower", "Chrome"]);
        // the rest keeps the order it came in
        let rest = |n: &[&str]| names(launcher_order(n.iter().map(|n| App { name: (*n).into(), path: wide(n) }).collect(), |_| REST));
        assert_eq!(rest(&["b", "C", "a"]), ["b", "C", "a"]);
    }

    #[test]
    fn one_browser_goes_up_front() {
        let e = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(pick_browser(Some("brave.exe"), &e(&["chrome.exe", "brave.exe", "msedge.exe"])), Some(1), "the default wins");
        assert_eq!(pick_browser(Some("zen.exe"), &e(&["chrome.exe", "firefox.exe"])), Some(0), "no entry for the default: the first known browser, in the list's order");
        assert_eq!(pick_browser(None, &e(&["firefox.exe", "msedge.exe"])), Some(1), "Edge comes before Firefox in the list");
        assert_eq!(pick_browser(Some(""), &e(&["notepad.exe", "7zfm.exe"])), None, "none installed: nothing goes up");
        assert_eq!(rank_of("rust-settings.exe", true), 2);
        assert_eq!(rank_of("warp-oss.exe", true), 3, "WinRust Terminal, where the old terminal was");
        assert_eq!(rank_of("photoview.exe", true), 5);
        assert_eq!(rank_of("videoview.exe", true), 6, "the video player stands right after the photo viewer");
        assert_eq!(rank_of("winrust-disk.exe", true), 7);
        assert_eq!(rank_of("x.exe", true), GLYPH_RANK);
        assert_eq!(rank_of("powershell.exe", true), REST, "a prompt shortcut is not a built-in app");
        assert_eq!(rank_of("wt.exe", true), GLYPH_RANK);
        assert_eq!(rank_of("", false), REST);
    }

    #[test]
    fn only_a_real_picture_becomes_the_round_avatar() {
        // SAFETY: COM for WIC on this test thread.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok() };
        // a 48 px PNG made by our own encoder, wrapped in the junk a container puts around its pictures
        let path = std::env::temp_dir().join("topbar-avatar-test.png");
        let g = ui::gfx::Gfx::new(1.0).unwrap();
        g.save_png(&path.to_string_lossy(), 48, 48, &vec![0xff30_80c0u32; 48 * 48]).unwrap();
        let png = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let mut blob = vec![0u8; 40];
        blob.extend_from_slice(&png);
        blob.extend_from_slice(&[1, 2, 3]);
        assert!(round_picture(&blob).is_some(), "the picture inside the container is found");
        assert!(round_picture(&blob[..60]).is_none(), "a cut-off picture is not");
        assert!(round_picture(b"no pictures here").is_none());
    }

    #[test]
    fn days_and_labels() {
        assert_eq!(day_number(3, 1, 2026) - day_number(2, 28, 2026), 1);
        assert_eq!(day_number(1, 1, 2027) - day_number(12, 31, 2026), 1);
        assert_eq!(day_number(3, 1, 2024) - day_number(2, 28, 2024), 2); // a leap year
        assert!(day_label(0, "d", "08:12").ends_with(", 08:12"));
        assert_eq!(day_label(5, "11/20/2026", "09:05"), "11/20/2026, 09:05");
    }
}
#[cfg(test)]
mod recent_group_tests {
    use super::*;
    #[test]
    fn group_calendar_day_offsets() {
        assert_eq!((day_group(-1), day_group(0), day_group(1), day_group(2), day_group(300)), (0, 0, 1, 2, 2));
    }
    #[test]
    fn removing_duplicates_only_touches_matching_shortcuts() {
        let dir = std::path::PathBuf::from("target").join(format!("topbar-recent-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["one.lnk", "two.lnk", "other.lnk", "one.txt"] { std::fs::write(dir.join(name), b"test").unwrap(); }
        let resolve = |p: &std::path::Path| Some(if p.file_name().unwrap() == "other.lnk" { "other" } else { "target" }.to_string());
        assert!(remove_recent_with(&dir, "TARGET", resolve));
        assert!(!dir.join("one.lnk").exists() && !dir.join("two.lnk").exists());
        assert!(dir.join("other.lnk").exists() && dir.join("one.txt").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
