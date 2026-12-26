// topbar: replaces the Windows taskbar with a panel at the bottom of the screen (the name stayed from when it sat on top),
// drawn in the Windows 11 taskbar palette: Start, pinned apps and open windows in the center; tray apps, language, wifi,
// volume, battery and date/time on the right. `--restore` brings the normal taskbar back (used by uninstall).
#![windows_subsystem = "windows"]
#![allow(unsafe_op_in_unsafe_fn)]
use std::{
    cell::{Cell, RefCell},
    mem::{size_of, zeroed},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::Command,
    ptr::{null, null_mut},
    thread,
    sync::Mutex,
    collections::HashMap,
    sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed},
};
#[macro_use]
extern crate winrust_common;
use winrust_common as i18n;
use winrust_common::style::{Side, Style, pal, style, ui_face};
mod snip;
mod hist;
mod fly;
mod apps;
mod uninstall;
mod tabs;
mod start_demo;
mod audio;
mod quick;
mod tray;
mod status;
mod run;
mod shot;
mod snapshots;
mod window_motion;
mod lang;
mod qs;
mod settings;
mod start_icon;
mod emoji;
mod emoji_data;
mod focus;
mod file_assist;
mod file_dialog_server;
mod menus;
mod filemenu;
mod filemenu_demo;
mod recent;
mod ui;
mod vdesk;
mod desks;
mod desks_safe;
mod desks_win;
mod desks_wall;
mod desks_slide;
mod desks_demo;
#[cfg(test)]
mod desks_probe;
#[cfg(test)]
mod desks_probe_games;
#[cfg(test)]
mod restore_probe;
#[cfg(test)]
mod workspace_probe;
mod wins;
mod wmi;
mod render;
mod selftest;
mod bars;
use winrust_ui::pacing;
mod notify;
mod rec;
mod peek;
mod fs_peek;
mod appbar;
mod icons;
mod pins;
mod file_manager;
mod appid;
mod fullscreen;
mod drag_hover;
mod snap;
mod arrange;
mod launch;
mod jumplist;
mod wndproc;
mod refresh;
mod frame;
mod alarms;
mod alarms_live;
mod reminders;
mod load;
mod island;
mod now_playing;
use ui::bar::{self as barui, keys::*};
use {tray::*, status::*, run::*, shot::*, lang::*, settings::*, qs::*, wins::*, appbar::*, icons::*, pins::*, fullscreen::*, snap::*, launch::*, jumplist::*, wndproc::*, refresh::*, frame::*};
use windows::{
    Win32::{
        Media::Audio::{Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender},
        System::Com::{CLSCTX_ALL, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, IPersistFile, STGM},
        UI::Shell::{IShellLinkW, ShellLink},
    },
    core::{Interface, PCWSTR},
};
use windows_sys::Win32::{
    Foundation::*,
    Globalization::{GetDateFormatW, GetLocaleInfoW, GetTimeFormatW},
    Graphics::{
        Dwm::DwmGetWindowAttribute,
        Gdi::*,
        GdiPlus::{
            FillModeAlternate, GdipAddPathArc, GdipClosePathFigure, GdipCreateFromHDC, GdipCreatePath, GdipCreateSolidFill, GdipDeleteBrush, GdipDeleteGraphics, GdipDeletePath, GdipFillPath, GdipSetPixelOffsetMode,
            GdipSetSmoothingMode, GdiplusStartup, GdiplusStartupInput, GpBrush, GpGraphics, GpPath, GpSolidFill, PixelOffsetModeHalf, SmoothingModeAntiAlias,
        },
    },
    NetworkManagement::WiFi::*,
    System::{
        LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW},
        Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
        SystemInformation::{GetLocalTime, GetTickCount64},
        Threading::{OpenProcess, QueryFullProcessImageNameW, TerminateProcess},
    },
    UI::{Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};

/// A corner radius in logical px.
fn rr(v: i32) -> i32 {
    sc(v)
}
/// The bar stands on the left or right edge of the screen (it spans the screen height).
fn vert() -> bool {
    i18n::style::side() != i18n::style::Side::Bottom
}
/// The dock: a pill in the middle of the edge, as long as its content.
fn dock() -> bool {
    style() == Style::Dock
}
/// The bar's look now: thickness, gap to the screen edge, corner radius (spec section 1).
fn shape() -> barui::Shape {
    barui::shape(style(), i18n::style::side(), i18n::style::bar_size())
}
/// Design pixels to device pixels, rounded like the renderer does.
fn dp(v: f32) -> i32 {
    (v * SCALE.get()).round() as i32
}
/// Thickness plus the gap to the screen edge ("barOuter"): popups stand 12 dip beyond it.
fn bar_outer() -> i32 {
    dp(shape().outer())
}
/// Screen y of the top edge of a bottom bar (with its gap) when it is in place.
unsafe fn bar_top() -> i32 {
    GetSystemMetrics(SM_CYSCREEN) - bar_outer()
}
/// Screen x of a popup of width `w` next to a side bar.
unsafe fn side_x(w: i32) -> i32 {
    let o = bar_outer() + dp(12.0);
    if i18n::style::side() == i18n::style::Side::Left { o } else { GetSystemMetrics(SM_CXSCREEN) - o - w }
}
/// Screen y of a popup of height `h` above the bar (beside a side bar: standing 12 dip above the screen's bottom).
unsafe fn pop_y(h: i32) -> i32 {
    if vert() { GetSystemMetrics(SM_CYSCREEN) - dp(12.0) - h } else { bar_top() - dp(12.0) - h }
}
/// The main bar window's rectangle on screen as (left, top, width, height), including the strip above a bottom bar.
fn bar_win() -> (i32, i32, i32, i32) {
    bars::main_bar().map_or((0, 0, 0, 0), |b| b.win())
}
const BAD: u32 = winrust_common::style::BAD;
const CALLBACK: u32 = WM_APP + 1;
const WM_MOUSELEAVE: u32 = 0x02A3; // not exported under the enabled features
const NO_WINDOW: u32 = 0x0800_0000;
// hit-test keys (Start 0, app buttons >= 1, tray slots TAPP + n): see ui::bar::keys
const WIN_START: u32 = WM_APP + 10; // posted by the keyboard hook: Win key pressed alone
const ALT_TAB: u32 = WM_APP + 11; // posted by the keyboard hook: Alt+Tab (wp 1 = Shift held: backwards)
const ALT_UP: u32 = WM_APP + 12; // posted by the keyboard hook: Alt released while switching (wp 1 = Esc: cancel)
static SWITCHING: AtomicBool = AtomicBool::new(false); // Alt+Tab switcher open (the hook thread reads it)
static FULLSCREEN: AtomicBool = AtomicBool::new(false);
static WIN_ALONE: AtomicBool = AtomicBool::new(false);
static BAR: AtomicIsize = AtomicIsize::new(0); // the bar window, for the hook thread
const TILE_WINDOWS: u32 = WM_APP + 23; // posted by the keyboard hook: configured shortcut = the gear menu's "Tile the windows", Ctrl+Alt+T = the terminal (run::ctrl_alt)
const DESK_KEY: u32 = WM_APP + 24; // posted by the keyboard hook without Explorer: Win+Ctrl+Left/Right/D/F4, Win+Ctrl+Shift+Left/Right (desks_win::key)
const SYNC_BARS: u32 = WM_APP + 22; // posted by a bar when its monitor's scale changed: the main bar makes the bars match the monitors
const WIN_NUM: u32 = WM_APP + 15; // posted by the keyboard hook: Win+1..9 (wp 0..8) = the n-th button of the bar
const WIN_X: u32 = WM_APP + 17; // posted by the keyboard hook: Win+X = our power-user menu (start_menu)
const IME_MODE_CHANGED: u32 = WM_APP + 27; // posted by lang's worker: the input method of a Chinese layout went to another mode
const NEXT_LANG: u32 = WM_APP + 16; // posted by the keyboard hook: Win+Space with no explorer (wp 1 = Shift held: previous layout)
const VOLKEY: u32 = WM_APP + 14; // posted by the keyboard hook: a volume key (wp 0 up, 1 down, 2 mute)
const WIN_V: u32 = WM_APP + 18; // posted by the keyboard hook: Win+V with no explorer (our clipboard history, #171)
const ALT_SPACE: u32 = WM_APP + 19; // posted by the keyboard hook: Alt+Space = our search panel (not rs-launcher's card)
const SNIP: u32 = WM_APP + 13; // posted by the keyboard hook: PrtSc / Win+Shift+S with no explorer to handle them
static EXPLORER_UP: AtomicBool = AtomicBool::new(true); // explorer's taskbar exists (it handles PrtSc itself then); refreshed by the bar
static SHELL_EXPLORER: AtomicBool = AtomicBool::new(true); // Explorer is the shell, even without a taskbar of its own (#400)

/// Windows' own Win+Space switcher lives in Explorer, with a taskbar or not: only without Explorer is the layout switched here.
fn system_switcher() -> bool {
    EXPLORER_UP.load(Relaxed) || SHELL_EXPLORER.load(Relaxed)
}

struct Pin {
    lnk: Vec<u16>,
    target: String, // lower-case exe path, "" if unknown
    args: String,   // what the shortcut passes to it (browser profile), "" if none
    aumid: String,  // lower-case AppUserModelID the shortcut carries (a browser profile's own, #132), "" if none
    icon: HICON,
    file_manager: bool, // the one button of the file manager that replaces Explorer: Explorer's pin and rust-explorer's merged (`file_manager`)
}
struct Btn {
    pin: Option<usize>,
    wins: Vec<HWND>,
    icon: HICON, // the window's icon for unpinned buttons, looked up on refresh, not every animation frame
    app: usize,  // which app it is of: the same for the buttons of one app's windows when each has its own (`btns_of`)
}

/// One notification-area icon, as an app registered it through Shell_NotifyIcon (we own the "Shell_TrayWnd" they talk to).
struct TIcon {
    hwnd: HWND, // the app's callback window
    uid: u32,
    guid: [u8; 16], // zero unless the app identifies the icon by GUID
    icon: HICON,    // our own copy
    cb: u32,        // uCallbackMessage
    ver: u32,       // NIM_SETVERSION value; >= 4 means the NOTIFYICON_VERSION_4 message format
    hidden: bool,
    tip: String,
    key: String, // owner exe file name, lower-case: what the "keep on the bar" choice is stored under
    exe: String, // its full path, lower-case ("" if unknown): the program's name and, once it has closed, its icon
    changed: [u32; 3], // ticks of the last three times the program changed the icon's picture (see `tray::blinks`)
}
const WM_COPYDATA: u32 = 0x4A;
#[repr(C)]
struct Cds {
    dw: usize,
    cb: u32,
    p: *const u8,
}
static USAGE: Mutex<Option<HashMap<String, u32>>> = Mutex::new(None); // launches per shortcut name, lower-case

fn appdata_file(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(name)
}
fn uses(name: &str) -> u32 {
    USAGE
        .lock()
        .unwrap()
        .get_or_insert_with(|| std::fs::read_to_string(appdata_file("topbar-usage.txt")).unwrap_or_default().lines().filter_map(|l| l.rsplit_once('\t')).filter_map(|(k, n)| Some((k.to_string(), n.parse().ok()?))).collect())
        .get(name)
        .copied()
        .unwrap_or(0)
}
/// Counts one launch of the shortcut at `path` (by file name, so the same app pinned and in Start counts together).
fn bump(path: &str) {
    bump_name(&std::path::Path::new(path).file_stem().unwrap_or_default().to_string_lossy());
}
/// Counts one launch of the app called `name` (Start search ranks by it).
fn bump_name(name: &str) {
    let name = name.to_lowercase();
    uses(&name); // loads the file first
    let mut g = USAGE.lock().unwrap();
    let m = g.as_mut().unwrap();
    *m.entry(name).or_insert(0) += 1;
    let _ = std::fs::write(appdata_file("topbar-usage.txt"), m.iter().map(|(k, n)| format!("{k}\t{n}\n")).collect::<String>());
}
fn lnk_uses(lnk: &std::path::Path) -> u32 {
    uses(&lnk.file_stem().unwrap_or_default().to_string_lossy().to_lowercase())
}

thread_local! {
    static HOST: Cell<HWND> = const { Cell::new(null_mut()) };
    static SKIP: RefCell<Vec<HWND>> = const { RefCell::new(Vec::new()) }; // windows their app took off the taskbar (ITaskbarList::DeleteTab)
    static PINS: RefCell<Vec<Pin>> = const { RefCell::new(Vec::new()) };
    static BTNS: RefCell<Vec<Btn>> = const { RefCell::new(Vec::new()) }; // [0] is always Start (pin None, no wins)
    static TAPPS: RefCell<Vec<TIcon>> = const { RefCell::new(Vec::new()) };
    static SHOWN: RefCell<Option<Vec<String>>> = const { RefCell::new(None) }; // tray icons kept on the bar (by exe); None = none: every tray icon lives in the chevron flyout
    static ORDER: RefCell<Vec<HWND>> = const { RefCell::new(Vec::new()) }; // unpinned windows in the order their buttons were added
    static HV: RefCell<HashMap<i32, (f32, u64)>> = RefCell::new(HashMap::new()); // hover fade per element: (0..1, last update ms)
    static BUSY: Cell<bool> = const { Cell::new(false) }; // a fade is still running: the painter asks for another frame
    static SCALE: Cell<f32> = const { Cell::new(1.0) };
    static OLD_STATE: Cell<usize> = const { Cell::new(ABS_ALWAYSONTOP as usize) };
    static BAT: Cell<(i32, bool)> = const { Cell::new((-1, false)) }; // (percent or -1 = no battery, on AC)
    static VOL: Cell<(i32, bool)> = const { Cell::new((-1, false)) }; // (percent or -1 = unknown, muted)
    static WIFI: Cell<i32> = const { Cell::new(-1) }; // signal quality 0..100, -1 = not on wifi
    static INET: Cell<bool> = const { Cell::new(true) }; // Windows sees a way to the internet (any adapter)
    static TICK: Cell<u32> = const { Cell::new(0) };
    static EP: RefCell<Option<IAudioEndpointVolume>> = const { RefCell::new(None) };
    static TB_MSG: Cell<u32> = const { Cell::new(0) }; // "TaskbarCreated"
    static LEND_MSG: Cell<u32> = const { Cell::new(0) }; // Explorer is being lent for a Windows Settings page (common::settings)
    static SH_MSG: Cell<u32> = const { Cell::new(0) }; // "SHELLHOOK": window events for the shell (we are the shell hook window without explorer)
    static EXP_TRAY: Cell<HWND> = const { Cell::new(null_mut()) }; // explorer's taskbar we registered with
    static SYNC_PENDING: Cell<bool> = const { Cell::new(false) }; // a SYNC_BARS is posted and not yet handled (one per burst of WM_DPICHANGED)
    static FLASH: RefCell<Vec<HWND>> = const { RefCell::new(Vec::new()) }; // windows asking for attention (FlashWindowEx) until activated (#129)
    static APP_FG: Cell<HWND> = const { Cell::new(null_mut()) }; // last foreground window that is not ours: the language button acts on it
    static JL_KEY: Cell<Option<i32>> = const { Cell::new(None) }; // the app button whose jump list was opened last
    static LANG_TRY: Cell<(u32, usize, usize)> = const { Cell::new((0, 0, 0)) }; // (thread, layout before, layout asked for) of the last switch, checked by timer 7
}

use winrust_common::wide;
fn sc(v: i32) -> i32 {
    (v as f32 * SCALE.get()) as i32
}
/// Tooltip text of a bar element ("" = none).
unsafe fn tip_text(h: i32) -> String {
    match h {
        SEARCH => "Search".into(),
        TASKVIEW => t!("Представление задач", "Task View", ja: "タスク ビュー", pt: "Visão de Tarefas").into(),
        POW_R => t!("Перезагрузка", "Restart", ja: "再起動", pt: "Reiniciar", zh: "重启").into(),
        POW_S => t!("Завершение работы", "Shut down", ja: "シャットダウン", pt: "Desligar", zh: "关机").into(),
        0 => "Start".into(),
        TAPP => "Hidden icons".into(),
        TAPP2 => t!("Выбрать значки трея для этой панели", "Choose tray icons for this bar", ja: "このバーのトレイ アイコンを選択", pt: "Escolher ícones da bandeja para esta barra", zh: "选择此任务栏的托盘图标").into(),
        t if t > TAPP2 && t < TAPP2 + 100 => tray2_idx().get((t - TAPP2 - 1) as usize).and_then(|&i| TAPPS.with_borrow(|t| t.get(i).map(|i| i.tip.clone()))).unwrap_or_default(),
        ALARM_I => alarms_live::pill_tip(),
        REC_I => t!("Остановить запись (Win+Shift+R)", "Stop and save (Win+Shift+R)", ja: "録画を停止して保存 (Win+Shift+R)", pt: "Parar e salvar (Win+Shift+R)", zh: "停止并保存 (Win+Shift+R)").into(),
        GEAR => t!("Настройки панели", "Bar settings", ja: "バーの設定", pt: "Configurações da barra", zh: "任务栏设置").into(),
        SHOWDESK if desk_on() => t!("Вернуть окна · Win+D · наведите, чтобы заглянуть", "Bring the windows back · Win+D · hover to peek", ja: "ウィンドウを元に戻す · Win+D · ポイントでプレビュー", pt: "Trazer as janelas de volta · Win+D · aponte para espiar", zh: "还原窗口 · Win+D · 悬停以预览").into(),
        SHOWDESK => t!("Показать рабочий стол · Win+D · наведите, чтобы заглянуть", "Show desktop · Win+D · hover to peek", ja: "デスクトップを表示 · Win+D · ポイントでプレビュー", pt: "Mostrar a área de trabalho · Win+D · aponte para espiar", zh: "显示桌面 · Win+D · 悬停以预览").into(),
        CLOCK => {
            let mut t: SYSTEMTIME = zeroed();
            GetLocalTime(&mut t);
            let mut b = [0u16; 80];
            let n = GetDateFormatW(0x0400, 2, &t, null(), b.as_mut_ptr(), 80).max(1) as usize - 1; // DATE_LONGDATE
            String::from_utf16_lossy(&b[..n])
        }
        LANG => tf!("Язык ввода: {}", "Input language: {}", ja: "入力言語: {}", pt: "Idioma de entrada: {}", zh: "输入语言：{}", layout_names(layouts().1).0),
        WIFI_I => match net() {
            Link::Wifi(q) => tf!("Wi‑Fi · сигнал {q}%", "Wi‑Fi · signal {q}%", ja: "Wi‑Fi · 信号 {q}%", pt: "Wi‑Fi · sinal {q}%", zh: "Wi‑Fi · 信号 {q}%"),
            Link::NoInternet(_) => t!("Wi‑Fi подключён, но интернета нет", "Wi‑Fi connected, no internet", ja: "Wi‑Fi 接続済み、インターネットなし", pt: "Wi‑Fi conectado, sem internet", zh: "Wi‑Fi 已连接，无 Internet").into(),
            Link::Cable => t!("Интернет по кабелю", "Internet over a cable", ja: "有線のインターネット", pt: "Internet por cabo", zh: "有线网络").into(),
            Link::Offline => t!("Нет подключения к сети", "Not connected", ja: "未接続", pt: "Não conectado", zh: "未连接").into(),
        },
        VOL_I => vol_tip(),
        BAT_I => match BAT.get() {
            (p, ac) if p >= 0 => format!("Battery {p}%{}", if ac { " · plugged in" } else { "" }),
            _ => String::new(),
        },
        t if t > TAPP && t < TAPP + 100 => bar_idx().get((t - TAPP - 1) as usize).and_then(|&i| TAPPS.with_borrow(|t| t.get(i).map(|i| i.tip.clone()))).unwrap_or_default(),
        i if i >= 1 => {
            let (wins, lnk) = btn_at(i).map(|(pin, wins, _)| (wins, pin.and_then(|p| PINS.with_borrow(|p2| p2.get(p).map(|x| (wstr_of(&x.lnk), x.file_manager)))))).unwrap_or_default();
            let title = |w: HWND| {
                let mut b = [0u16; 256];
                let n = GetWindowTextW(w, b.as_mut_ptr(), 256).max(0) as usize;
                String::from_utf16_lossy(&b[..n])
            };
            match (wins.first(), lnk) {
                (Some(&w), _) if wins.len() > 1 => format!("{}  (+{})", title(w), wins.len() - 1),
                (Some(&w), _) => title(w),
                (None, Some((_, true))) => file_manager::NAME.into(),
                (None, Some((l, _))) => std::path::Path::new(&l).file_stem().unwrap_or_default().to_string_lossy().into(),
                _ => String::new(),
            }
        }
        _ => String::new(),
    }
}

fn vol_tip() -> String {
    match VOL.get() {
        (v, false) if v >= 0 => format!("Volume {v}%"),
        (_, true) => "Muted".into(),
        _ => "Volume".into(),
    }
}

/// The hint of bar element `key` after `delay` ms (the mockup waits .25 s), `hold` ms at most.
unsafe fn key_tip(key: i32, text: String, delay: u32, hold: Option<u32>) {
    // a lighter bar has no volume button for the wheel's readout, and so on: nothing to hang the hint on
    if bars::cur().is_none_or(|b| b.ui.borrow().as_ref().is_none_or(|u| u.layout().rect_of(key).is_none())) {
        return;
    }
    let Some(a) = anchor(key) else { return };
    let along = tip_cx(key);
    let scale = bars::cur().map_or(SCALE.get(), |b| b.scale.get());
    ui::tip::show(&text, ui::tip::Place::button(a.side, a.button, along, scale).on((a.origin.0, a.origin.1, a.screen.0, a.screen.1)), delay, hold);
}

/// The app button `key` (>= 1) of the bar being served: its pin, the windows it shows on that bar and its icon. A bar's keys
/// count the buttons it shows (with every window on every bar they are `BTNS`' indices).
fn btn_at(key: i32) -> Option<(Option<usize>, Vec<HWND>, HICON)> {
    let b = bars::cur()?;
    let bb = b.btns.borrow().get((key as usize).checked_sub(1)?).cloned()?;
    BTNS.with_borrow(|v| v.get(bb.idx).map(|x| (x.pin, bb.wins, x.icon)))
}

/// The `n`-th app (0..) of the bar being served, for Win+1..9: its pin and its windows on that bar. An app whose windows each
/// have a button ("never combine") is still one app here, as on Windows' taskbar: the numbers do not move as windows open.
fn app_at(n: usize) -> Option<(Option<usize>, Vec<HWND>)> {
    let b = bars::cur()?;
    let shown: Vec<(usize, Option<usize>, Vec<HWND>)> = BTNS.with_borrow(|v| b.btns.borrow().iter().filter_map(|bb| v.get(bb.idx).map(|x| (x.app, x.pin, bb.wins.clone()))).collect());
    nth_app(shown, n)
}

/// The `n`-th app among buttons given as (app, pin, windows): neighbours of one app are one, with the windows of them all.
fn nth_app<W>(shown: Vec<(usize, Option<usize>, Vec<W>)>, n: usize) -> Option<(Option<usize>, Vec<W>)> {
    let mut apps: Vec<(usize, Option<usize>, Vec<W>)> = Vec::new();
    for (app, pin, wins) in shown {
        match apps.last_mut() {
            Some(last) if last.0 == app => last.2.extend(wins),
            _ => apps.push((app, pin, wins)),
        }
    }
    apps.into_iter().nth(n).map(|a| (a.1, a.2))
}

/// Where a bar element is, for the panel that belongs to it (`NONE`: the bar as a whole), in device pixels with the bar at rest.
unsafe fn anchor(key: i32) -> Option<ui::panel::Anchor> {
    anchor_of(&*bars::cur()?, key)
}

/// [`anchor`] on the main bar whatever bar is being served (the notification pop-ups and the toasts live there).
unsafe fn anchor_main(key: i32) -> Option<ui::panel::Anchor> {
    anchor_of(&*bars::main_bar()?, key)
}

unsafe fn anchor_of(bar: &bars::BarCx, key: i32) -> Option<ui::panel::Anchor> {
    let ui = bar.ui.borrow();
    let b = ui.as_ref()?;
    let p = b.placement();
    let (dx, dy) = (p.rest.0 - p.bar.0, p.rest.1 - p.bar.1);
    let button = b.screen_rect(key).map_or((0, 0, 0, 0), |r| (r.0 + dx, r.1 + dy, r.2 + dx, r.3 + dy));
    let mon = bar.mon.get();
    Some(ui::panel::Anchor {
        side: i18n::style::side(),
        button,
        bar: (p.rest.0, p.rest.1, p.rest.0 + p.rest.2, p.rest.1 + p.rest.3),
        screen: (mon.w(), mon.h()),
        origin: (mon.rect.0, mon.rect.1),
    })
}

/// A panel opened or closed: the bars redraw the button that is lit for it.
fn panel_changed() {
    ui::notice_pop::restack(); // the cards stand over a panel that opened in their corner
    // SAFETY: invalidating our own bar windows.
    unsafe { bars::invalidate_all() };
}

/// The panel host's notice: a panel opened or closed, from the bar being served (see `bars::opened`).
fn panel_notice() {
    bars::opened();
    panel_changed();
}

/// A popup (a panel of the new frame, or an old flyout) is open: hints stay away and the bar stays put.
fn popup_open() -> bool {
    // the previews over an app button are not in the way of the hints and of the next preview
    fly::any_open() || (ui::panel::any_open() && !ui::panel::is_open(ui::panel::Id::Preview))
}

// (the Alt+Tab switcher, the previews over an app button and Task view are in wins.rs)

unsafe fn hide_tip(bar: HWND) {
    KillTimer(bar, 2);
    ui::tip::hide();
}

// ---------- Restart and Shut down on the bar (#173): one pill between the system group and the clock ----------

/// Restart or shut down after the dialog of the mockup (a minute's countdown; Esc or Cancel refuse), so a stray click does not
/// end the session.
unsafe fn power_click(key: i32) {
    let kind = if key == POW_R { ui::power_popup::Kind::Restart } else { ui::power_popup::Kind::Shutdown };
    ui::panel::toggle(ui::panel::Id::Power, || {
        let a = anchor(key)?;
        Some((Box::new(ui::power_popup::PowerPanel::new(kind, power_run)), a))
    });
}

/// What the dialog's action does: the same command whether the user confirmed or the countdown ran out.
fn power_run(kind: ui::power_popup::Kind) {
    let arg = if kind == ui::power_popup::Kind::Restart { "/r" } else { "/s" };
    let _ = Command::new("shutdown.exe").args([arg, "/t", "0"]).creation_flags(NO_WINDOW).spawn();
}

/// The bar element under a client point of the bar window (device pixels), straight from the frame's layout table.
unsafe fn hit(bar: &bars::BarCx, x: i32, y: i32) -> i32 {
    bar.ui.borrow().as_ref().map_or(NONE, |b| b.hit(x, y))
}

/// Screen position (x for a bottom bar, y for a side bar) of the middle of a bar element, for its tooltip and menus.
unsafe fn tip_cx(h: i32) -> i32 {
    bars::cur().and_then(|b| b.ui.borrow().as_ref().and_then(|u| u.screen_center(h))).map_or(0, |(x, y)| if vert() { y } else { x })
}

// ---------- animation ----------

fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| {
        let (x, y) = (((a >> s) & 255) as f32, ((b >> s) & 255) as f32);
        (x + (y - x) * t) as u32
    };
    ch(0) | ch(8) << 8 | ch(16) << 16
}

fn ease(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

unsafe fn now_ms() -> u64 {
    ui::anim::now_ms()
}

/// Eased 0..1 hover value of one element: glides toward `on` (1) / off (0) instead of jumping. Sets BUSY while it moves,
/// the painter then schedules another frame.
unsafe fn hv(key: i32, on: bool) -> f32 {
    let now = now_ms();
    let target = if on { 1.0 } else { 0.0 };
    let v = HV.with_borrow_mut(|m| {
        let e = m.entry(key).or_insert((0.0, now));
        let dt = now.saturating_sub(e.1).min(50) as f32; // a long pause must not make the first frame jump
        e.1 = now;
        e.0 = if e.0 < target { (e.0 + dt / 130.0).min(target) } else { (e.0 - dt / 180.0).max(target) };
        e.0
    });
    if v != target {
        BUSY.set(true);
    }
    ease(v)
}

/// Rounded highlight that fades in and out (the flyouts' rows); `from` is the colour it sits on.
unsafe fn glow(dc: HDC, key: i32, on: bool, r: RECT, from: u32, to: u32, rad: i32) {
    let t = hv(key, on);
    if t > 0.01 {
        fill(dc, r, mix(from, to, t), rad);
    }
}

/// Marks `key` as just pressed on the bar being served: its icon squeezes for a moment.
unsafe fn press(key: i32) {
    if let Some(b) = bars::cur() {
        b.press.set((key, now_ms()));
    }
}

/// SetForegroundWindow that also works when the request comes from a keyboard hook (we have not "received input" then).
unsafe fn force_fg(hw: HWND) {
    winrust_common::fg::force(hw);
}

/// Activate a visible window without changing its geometry; restore a minimized one once.
pub(crate) unsafe fn bring(w: HWND) {
    window_motion::stop(); // normal restore must never race a DComp transition
    if IsWindow(w) == 0 { return; }
    if restore_pending(w) { return; }
    cancel_pending_restore();
    cancel_present_refresh();
    if begin_host_restore(w) {
        bars::invalidate_all();
        return;
    }
    // Older WinRust builds and third-party apps keep the Win32 fallback.
    if IsIconic(w) == 0 {
        if GetForegroundWindow() != w { force_fg(w); }
        queue_present_refresh(w);
        bars::invalidate_all();
        return;
    }
    let mut p: WINDOWPLACEMENT = zeroed();
    p.length = size_of::<WINDOWPLACEMENT>() as u32;
    let flags = if GetWindowPlacement(w, &mut p) != 0 { p.flags } else { 0 };
    let mut pid = 0u32;
    let tid = GetWindowThreadProcessId(w, &mut pid);
    let bar = BAR.load(Relaxed) as HWND;
    if !bar.is_null() && tid != 0 && SetTimer(bar, RESTORE_TIMER, RESTORE_POLL_MS, None) != 0 {
        PENDING_RESTORE.set(Some(PendingRestore { w, tid, pid, from: GetForegroundWindow(), started: GetTickCount64(), token: 0 }));
    }
    if ShowWindowAsync(w, restore_cmd(flags)) == 0 { cancel_pending_restore(); }
    bars::invalidate_all();
}

pub(crate) const RESTORE_TIMER: usize = 0x5253;

#[derive(Clone, Copy)]
struct PendingRestore { w: HWND, tid: u32, pid: u32, from: HWND, started: u64, token: usize }

thread_local! {
    static PENDING_RESTORE: Cell<Option<PendingRestore>> = const { Cell::new(None) };
}

unsafe fn begin_host_restore(w: HWND) -> bool {
    use winrust_ui::window::{supports_taskbar_restore, publish_taskbar_restore, clear_taskbar_restore, WM_TASKBAR_RESTORE};
    if !supports_taskbar_restore(w) { return false; }
    let bar = BAR.load(Relaxed) as HWND;
    let mut pid = 0;
    let tid = GetWindowThreadProcessId(w, &mut pid);
    if bar.is_null() || tid == 0 { return false; }
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
    let token = NEXT.fetch_add(1, Relaxed).max(1);
    let from = GetForegroundWindow();
    if SetTimer(bar, RESTORE_TIMER, RESTORE_POLL_MS, None) == 0 { return false; }
    if !publish_taskbar_restore(bar, w, from, token) {
        KillTimer(bar, RESTORE_TIMER);
        return false;
    }
    PENDING_RESTORE.set(Some(PendingRestore { w, tid, pid, from, started: GetTickCount64(), token }));
    // Transfer foreground permission when Windows grants it. If UIPI blocks
    // the private message (an elevated app), use the ordinary Win32 path.
    let _ = AllowSetForegroundWindow(pid);
    if PostMessageW(w, WM_TASKBAR_RESTORE, token, bar as isize) == 0 {
        cancel_pending_restore();
        clear_taskbar_restore(bar);
        return false;
    }
    true
}

fn host_restore_current(p: PendingRestore, w: HWND, token: usize) -> bool {
    p.token != 0 && p.token == token && p.w == w
}

pub(crate) unsafe fn host_restore_ack(w: HWND, token: usize) {
    let Some(p) = PENDING_RESTORE.get().filter(|p| host_restore_current(*p, w, token)) else { return; };
    let mut pid = 0;
    let same = IsWindow(w) != 0 && GetWindowThreadProcessId(w, &mut pid) == p.tid && pid == p.pid;
    let fg = GetForegroundWindow();
    if same && IsWindowVisible(w) != 0 && IsIconic(w) == 0 && (fg == p.from || fg.is_null()) {
        SetForegroundWindow(w);
    }
    cancel_pending_restore();
    bars::invalidate_all();
}

/// Do not cancel a legitimate transition to its target or back to the original
/// foreground. A different foreground means the user has moved on.
pub(crate) unsafe fn host_restore_foreground(w: HWND) {
    if PENDING_RESTORE.get().is_some_and(|p| p.token != 0 && !w.is_null() && w != p.w && w != p.from) {
        cancel_pending_restore();
    }
}

pub(crate) fn restore_pending(w: HWND) -> bool {
    PENDING_RESTORE.get().is_some_and(|p| p.w == w)
}

pub(crate) unsafe fn cancel_pending_restore() {
    if let Some(p) = PENDING_RESTORE.take() {
        let bar = BAR.load(Relaxed) as HWND;
        if !bar.is_null() {
            KillTimer(bar, RESTORE_TIMER);
            if p.token != 0 { winrust_ui::window::clear_taskbar_restore(bar); }
        }
    }
}

pub(crate) unsafe fn minimize_from_bar(w: HWND) {
    cancel_pending_restore();
    cancel_present_refresh();
    if IsWindow(w) != 0 && IsIconic(w) == 0 { ShowWindow(w, SW_MINIMIZE); }
    bars::invalidate_all();
}

#[derive(Debug, PartialEq, Eq)]
enum RestoreFollowup { Wait, Stop, Focus }

// Do not post another show command: it can undo a subsequent minimize.
// Only focus a restored window while the original foreground is unchanged.
fn restore_followup(elapsed: u64, same_window: bool, minimized: bool, target_active: bool, foreground_unchanged: bool) -> RestoreFollowup {
    if !same_window || elapsed >= u64::from(RESTORE_WAIT_MS) || (!target_active && !foreground_unchanged) {
        RestoreFollowup::Stop
    } else if minimized {
        RestoreFollowup::Wait
    } else if target_active {
        RestoreFollowup::Stop
    } else {
        RestoreFollowup::Focus
    }
}

pub(crate) unsafe fn restore_tick(bar: HWND) {
    let Some(p) = PENDING_RESTORE.get() else { KillTimer(bar, RESTORE_TIMER); return; };
    let mut pid = 0u32;
    let tid = GetWindowThreadProcessId(p.w, &mut pid);
    let same = IsWindow(p.w) != 0 && tid == p.tid && pid == p.pid;
    let fg = GetForegroundWindow();
    if p.token != 0 {
        // Wait for the host's acknowledgement rather than interpreting an
        // active HWND as a successfully rendered window. Never re-show a late
        // request, which could undo a newer minimize.
        if !same || GetTickCount64().saturating_sub(p.started) >= u64::from(RESTORE_WAIT_MS)
            || (!fg.is_null() && fg != p.w && fg != p.from && fg != bar) {
            cancel_pending_restore();
        }
        return;
    }
    match restore_followup(GetTickCount64().saturating_sub(p.started), same, IsIconic(p.w) != 0, fg == p.w, fg == p.from || fg.is_null()) {
        RestoreFollowup::Wait => {}
        RestoreFollowup::Stop => cancel_pending_restore(),
        RestoreFollowup::Focus => {
            cancel_pending_restore();
            if IsWindow(p.w) != 0 && IsIconic(p.w) == 0
                && (GetForegroundWindow() == p.from || GetForegroundWindow().is_null()) {
                SetForegroundWindow(p.w);
            }
        }
    }
    if same && IsIconic(p.w) == 0 && GetForegroundWindow() == p.w {
        queue_present_refresh(p.w);
    }
    bars::invalidate_all();
}

/// A foreground handle is not proof of a presented frame. On the affected Rust
/// app hosts, request a fresh application frame and a real bar composition pass
/// after the window manager's asynchronous activation has settled. No focus,
/// geometry, opacity or z-order manipulation is needed here.
pub(crate) const PRESENT_TIMER: usize = 0x5254;
const PRESENT_DELAY_MS: u32 = 70;
const PRESENT_RETRY_MS: u32 = 150;

#[derive(Clone, Copy)]
struct PendingPresent { w: HWND, tid: u32, pid: u32, remaining: u8 }

thread_local! {
    static PENDING_PRESENT: Cell<Option<PendingPresent>> = const { Cell::new(None) };
}

fn should_present(same: bool, active: bool, visible: bool, minimized: bool, remaining: u8) -> bool {
    same && active && visible && !minimized && remaining != 0
}

pub(crate) unsafe fn cancel_present_refresh() {
    PENDING_PRESENT.set(None);
    let bar = BAR.load(Relaxed) as HWND;
    if !bar.is_null() { KillTimer(bar, PRESENT_TIMER); }
}

pub(crate) unsafe fn queue_present_refresh(w: HWND) {
    if w.is_null() || GetForegroundWindow() != w || IsIconic(w) != 0 || IsWindowVisible(w) == 0 { return; }
    // Only our app hosts implement the private refresh message. Never send it
    // to arbitrary third-party windows where WM_APP may have another meaning.
    if GetPropW(w, wide("WinRust.ClientFrame").as_ptr()).is_null()
        || winrust_ui::window::supports_taskbar_restore(w) { return; }
    let mut pid = 0;
    let tid = GetWindowThreadProcessId(w, &mut pid);
    if tid == 0 { return; }
    if PENDING_PRESENT.get().is_some_and(|p| p.w == w && p.tid == tid && p.pid == pid) { return; }
    cancel_present_refresh();
    let bar = BAR.load(Relaxed) as HWND;
    if !bar.is_null() && SetTimer(bar, PRESENT_TIMER, PRESENT_DELAY_MS, None) != 0 {
        PENDING_PRESENT.set(Some(PendingPresent { w, tid, pid, remaining: 2 }));
    }
}

pub(crate) unsafe fn present_tick(bar: HWND) {
    KillTimer(bar, PRESENT_TIMER);
    let Some(mut p) = PENDING_PRESENT.take() else { return };
    let mut pid = 0;
    let tid = GetWindowThreadProcessId(p.w, &mut pid);
    let same = IsWindow(p.w) != 0 && tid == p.tid && pid == p.pid
        && !GetPropW(p.w, wide("WinRust.ClientFrame").as_ptr()).is_null();
    if !should_present(same, GetForegroundWindow() == p.w, IsWindowVisible(p.w) != 0, IsIconic(p.w) != 0, p.remaining) { return; }

    // A WM_PAINT invalidation alone can wait indefinitely behind other messages.
    // Draw the bar now, commit its visual tree and synchronize with the DWM.
    // The app receives a separate asynchronous refresh on its own UI thread.
    PostMessageW(p.w, winrust_ui::window::WM_PRESENT_REFRESH, 0, 0);
    redraw(bar);
    winrust_ui::gfx::commit();
    let _ = windows_sys::Win32::Graphics::Dwm::DwmFlush();

    p.remaining -= 1;
    if p.remaining != 0 && SetTimer(bar, PRESENT_TIMER, PRESENT_RETRY_MS, None) != 0 {
        PENDING_PRESENT.set(Some(p));
    }
}

/// How long a window gets to come back from `SwitchToThisWindow` before `bring` asks again, and how often it is looked at.
const RESTORE_WAIT_MS: u32 = 2000;
const RESTORE_POLL_MS: u32 = 50;

/// The latest `bring` (or minimize by the bar) per window: a delayed restore that is no longer it does nothing.
static REQUESTS: std::sync::Mutex<Vec<(isize, u64)>> = std::sync::Mutex::new(Vec::new());

fn requests() -> std::sync::MutexGuard<'static, Vec<(isize, u64)>> {
    REQUESTS.lock().unwrap_or_else(|e| e.into_inner())
}

/// A request for `w` that makes every earlier one obsolete.
pub(crate) fn new_request(w: HWND) -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let n = NEXT.fetch_add(1, Relaxed);
    let mut r = requests();
    r.retain(|x| x.0 != w as isize);
    r.push((w as isize, n));
    n
}

fn is_current_request(w: isize, n: u64) -> bool {
    requests().contains(&(w, n))
}

fn end_request(w: isize, n: u64) {
    requests().retain(|x| *x != (w, n));
}

#[derive(Debug, PartialEq)]
enum Look {
    Wait,
    Stop,
    Restore(i32),
}

/// What the delayed restore of `bring` does at one look at the window, `waited` ms after the click: it stops as soon as the
/// window is not minimized (the restore worked, and a window minimized again since is the user's doing), is not the window it
/// was (its handle was reused) or a newer request came for it; otherwise it waits, and asks for the restore after
/// `RESTORE_WAIT_MS`, as what the window was.
fn restore_look(waited: u32, same_window: bool, current: bool, minimized: bool, placement_flags: u32) -> Look {
    if !same_window || !current || !minimized {
        Look::Stop
    } else if waited < RESTORE_WAIT_MS {
        Look::Wait
    } else {
        Look::Restore(restore_cmd(placement_flags))
    }
}

/// The show command that brings a minimized window back to what it was (`SW_RESTORE` is not that when it arrives after the
/// window came back: it restores a maximized one to its normal size). A window that was maximized when it was minimized
/// (`WPF_RESTORETOMAXIMIZED`) is shown maximized, any other normal.
fn restore_cmd(placement_flags: u32) -> i32 {
    if placement_flags & WPF_RESTORETOMAXIMIZED != 0 { SW_SHOWMAXIMIZED } else { SW_SHOWNORMAL }
}

/// Fills `r` (right / bottom exclusive) in colour `c`; `rad` > 0 rounds the corners (rad = corner diameter), anti-aliased
/// through GDI+. Plain GDI for square boxes and when GDI+ is not available.
unsafe fn fill(dc: HDC, r: RECT, c: u32, rad: i32) {
    let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let mut g: *mut GpGraphics = null_mut();
    if rad <= 0 || GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
        let b = CreateSolidBrush(c);
        if rad <= 0 {
            FillRect(dc, &r, b);
        } else {
            let (ob, op) = (SelectObject(dc, b), SelectObject(dc, GetStockObject(NULL_PEN)));
            RoundRect(dc, r.left, r.top, r.right + 1, r.bottom + 1, rad, rad);
            SelectObject(dc, ob);
            SelectObject(dc, op);
        }
        DeleteObject(b);
        return;
    }
    GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    GdipSetPixelOffsetMode(g, PixelOffsetModeHalf); // pixel i spans [i, i+1): straight edges stay crisp
    let (x, y, d) = (r.left as f32, r.top as f32, (rad as f32).min(w).min(h));
    let mut path: *mut GpPath = null_mut();
    GdipCreatePath(FillModeAlternate, &mut path);
    GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
    GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
    GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
    GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
    GdipClosePathFigure(path);
    let mut br: *mut GpSolidFill = null_mut();
    GdipCreateSolidFill(0xFF00_0000 | (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255), &mut br); // COLORREF -> ARGB
    GdipFillPath(g, br as *mut GpBrush, path);
    GdipDeleteBrush(br as *mut GpBrush);
    GdipDeletePath(path);
    GdipDeleteGraphics(g);
}

unsafe fn text(dc: HDC, s: &str, mut r: RECT, c: u32, flags: u32) {
    SetTextColor(dc, c);
    let w = wide(s);
    DrawTextW(dc, w.as_ptr(), -1, &mut r, flags | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS);
}

/// The app window the user is typing in: the foreground window, or, while our own bar / panel / menu holds the
/// foreground (after a right click, a closed Start...), the last app window that had it.
unsafe fn app_window() -> HWND {
    let fg = GetForegroundWindow();
    let mut pid = 0u32;
    GetWindowThreadProcessId(fg, &mut pid);
    if !fg.is_null() && pid != std::process::id() {
        APP_FG.set(fg);
        return fg;
    }
    let last = APP_FG.get();
    if IsWindow(last) != 0 { last } else { fg }
}

fn whwnd(h: HWND) -> windows::Win32::Foundation::HWND {
    windows::Win32::Foundation::HWND(h.cast())
}

fn wicon(ic: HICON) -> windows::Win32::UI::WindowsAndMessaging::HICON {
    windows::Win32::UI::WindowsAndMessaging::HICON(ic.cast())
}

fn main() {
    winrust_common::crash::install("topbar"); // a panic leaves its message in %LOCALAPPDATA%\WinRust\crash.log before the abort
    // the emoji picker's font (4.4 MB, SIL OFL: fonts/NotoColorEmoji-LICENSE.txt) lives in this exe only, not in every program of the shell
    winrust_ui::gfx::set_emoji_font(include_bytes!("../fonts/NotoColorEmoji.ttf"));
    run();
    quit(0);
}

/// Ends the process without the loader's teardown. The main thread's thread-locals hold Direct3D / Direct2D objects; released in
/// DLL_PROCESS_DETACH, after DXGI has been torn down, they made DXGI raise an exception (0x87A: the crash dialog when the bar
/// closed, and the odd exit code of --render). What must reach the disk or the system is done before this (WM_DESTROY, the
/// renderers); other threads were cut off at exit before too.
fn quit(code: u32) -> ! {
    let _ = std::io::Write::flush(&mut std::io::stdout()); // the reports of --bench and the self-tests
    // SAFETY: ends this process.
    unsafe { windows_sys::Win32::System::Threading::TerminateProcess(windows_sys::Win32::System::Threading::GetCurrentProcess(), code) };
    std::process::exit(code as i32)
}

// Windows 10 can leave a restored foreground window visually absent while the
// bar uses DirectComposition. A device A/B test on build 19045 reproduced
// 3/3 failed restores with DComp and 4/4 visible restores with layered Topbar,
// with identical app processes and both app renderer types represented.
// Keep this policy local to the live bar, not the shared app renderer.
// WINRUST_ULW=0 explicitly opts into DComp; any other set value forces ULW,
// matching gfx::compose_windows(). Unknown builds choose the safer fallback.
fn live_bar_uses_dcomp(build: Option<u32>, ulw: Option<&std::ffi::OsStr>) -> bool {
    match ulw {
        Some(value) => value == "0",
        None => build.is_some_and(|b| b >= 22000),
    }
}

fn run() {
    if std::env::args_os().nth(1).is_some_and(|s|s=="--assist-file"){return file_assist::assist()}
    if std::env::args_os().nth(1).is_some_and(|s|s==file_dialog_server::SERVER_ARG){return file_dialog_server::run_standalone()}
    unsafe {
        if std::env::args().any(|a| a == "--restore") {
            // the windows a killed bar had hidden for its desktops: shown when the bar ends for good (uninstall, the give-back to
            // Explorer); a plain --restore (an update, the watchdog's restart) leaves them to the bar that starts next
            if desks_safe::shows_hidden(&std::env::args().collect::<Vec<_>>()) {
                desks_safe::restore_all();
            }
            show_taskbar(saved_taskbar_state().unwrap_or(ABS_ALWAYSONTOP as usize));
            forget_taskbar_state();
            for m in bars::monitors() {
                set_work_area(RECT { left: m.rect.0, top: m.rect.1, right: m.rect.2, bottom: m.rect.3 }, m.id); // a killed bar's reserved strips, on every monitor
            }
            announce(); // a killed bar took its tray icons with it; apps re-register with explorer
            // the bar is going for good and none is running: an Explorer that could not become the taskbar is started again
            if desks_safe::shows_hidden(&std::env::args().collect::<Vec<_>>())
                && FindWindowW(wide("topbar").as_ptr(), null()).is_null()
                && let Err(e) = winrust_common::proc::repair_shell_explorer()
            {
                eprintln!("Could not repair shell Explorer: {e}");
                quit(1);
            }
            return;
        }
        // the renderers draw dark unless `light` is among the arguments: the registry's choice is the live bar's, not theirs
        if ["--render", "--render-panel", "--render-thumbs", "--bench", "--selftest"].iter().any(|f| std::env::args().any(|a| a == *f)) {
            i18n::style::set_light(std::env::args().any(|a| a == "light"));
        }
        // `topbar --render <file.png> [classic|floating|dock] [bottom|left|right] [0|1|2] ...`: one frame of the bar into a PNG, no windows
        if let Some(i) = std::env::args().position(|a| a == "--render") {
            render::render(&std::env::args().skip(i + 1).collect::<Vec<_>>());
            return;
        }
        // `topbar --render-panel <file.png> tray|lang|tip ...`: one popup panel (or the hint over a button) next to the bar, into a PNG
        if let Some(i) = std::env::args().position(|a| a == "--render-panel") {
            let rest = std::env::args().skip(i + 1).collect::<Vec<_>>();
            if rest.get(1).is_some_and(|w| w == "shot-live") {
                snip::smoke(&rest[..1]); // the real windows on a stage in the top left corner (snip.rs)
                return;
            }
            if rest.get(1).is_some_and(|w| w.starts_with("shot") || w.starts_with("rec-")) {
                snip::render(&rest); // the screenshot picker and the recording overlay (snip.rs)
                return;
            }
            if rest.get(1).is_some_and(|w| w == "island") {
                render::render_island(&rest); // the Dynamic Island (render/island.rs)
                return;
            }
            render::render_panel(&std::env::args().skip(i + 1).collect::<Vec<_>>());
            return;
        }
        // `topbar --rec-selftest <out.mp4> [mic]`: 3 s of the primary monitor's top-left 640x360 through the real screen-recording path
        // (and the microphone with `mic`), prints the frame counts (see rec.rs). Opt-in: it records the screen.
        if let Some(i) = std::env::args().position(|a| a == "--rec-selftest") {
            SetProcessDPIAware();
            quit(if rec::selftest(&std::env::args().skip(i + 1).collect::<Vec<_>>()) { 0 } else { 1 });
        }
        if std::env::args().any(|a| a == "--bench") {
            render::bench();
            return;
        }
        // `topbar --selftest [<dir>] [scene]`: the composed windows on a stage in the top left corner, checked against the layered path (selftest.rs)
        if let Some(i) = std::env::args().position(|a| a == "--selftest") {
            selftest::run(&std::env::args().skip(i + 1).collect::<Vec<_>>());
            return;
        }
        // `topbar --render-thumbs <file.png>`: whether DWM thumbnails show in the windows the panels are made of (see render.rs)
        if let Some(i) = std::env::args().position(|a| a == "--render-thumbs") {
            render::render_thumbs(&std::env::args().skip(i + 1).collect::<Vec<_>>());
            return;
        }
        if std::env::args().any(|a| a == "--shot") {
            SetProcessDPIAware();
            let (mut tok, mut inp): (usize, GdiplusStartupInput) = (0, zeroed());
            inp.GdiplusVersion = 1;
            GdiplusStartup(&mut tok, &inp, null_mut());
            screenshot();
            return;
        }
        // Atomic single-instance guard (FindWindow alone raced when two launchers started us at once); the handle lives until exit.
        let m = windows_sys::Win32::System::Threading::CreateMutexW(null(), 0, wide("Local\\topbar-single").as_ptr());
        if m.is_null() || GetLastError() == ERROR_ALREADY_EXISTS || !FindWindowW(wide("topbar").as_ptr(), null()).is_null() {
            return; // already running
        }
        // our Shell_TrayWnd up before Explorer's kept a sign-in Explorer from becoming the shell (no Settings, no Win+I)
        winrust_common::settings::wait_for_explorer(std::time::Duration::from_secs(45));
        // windows a bar before this one hid for its desktops (an update, a crash, a restart) go back onto their desktops, hidden
        desks_win::adopt_at_start();
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        file_dialog_server::start_in_bar(); // answers FileOpenDialog with the WinRust picker while the Settings toggle is on
        // Without explorer nobody hides minimized windows: they sit as small caption stubs at the bottom left of the screen.
        // ARW_HIDE moves them off screen (this session only: fWinIni 0 does not touch the saved setting).
        let mut mm: MINIMIZEDMETRICS = zeroed();
        mm.cbSize = size_of::<MINIMIZEDMETRICS>() as u32;
        if SystemParametersInfoW(SPI_GETMINIMIZEDMETRICS, mm.cbSize, &mut mm as *mut _ as *mut _, 0) != 0 {
            mm.iArrange |= ARW_HIDE;
            SystemParametersInfoW(SPI_SETMINIMIZEDMETRICS, mm.cbSize, &mut mm as *mut _ as *mut _, 0);
        }
        let (mut gtok, mut gin): (usize, GdiplusStartupInput) = (0, zeroed());
        gin.GdiplusVersion = 1;
        GdiplusStartup(&mut gtok, &gin, null_mut()); // anti-aliased shapes; fill() falls back to GDI if this failed
        i18n::style::follow_system(); // light or dark, as Windows has it: read here and again on its broadcast
        i18n::style::follow_sync(); // and the saved look chosen for that mode ("Follow Windows"), if it changed while the bar was away
        TB_MSG.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));
        LEND_MSG.set(RegisterWindowMessageW(wide(winrust_common::settings::LEND_MSG).as_ptr()));
        SH_MSG.set(RegisterWindowMessageW(wide("SHELLHOOK").as_ptr()));
        // per monitor (v2): the windows are in physical pixels on every monitor, whatever its scale, so a bar on a second monitor
        // with another scale is not stretched by the system; without it (an old Windows) the system's scale for all
        if windows_sys::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(-4isize as _) == 0 {
            SetProcessDPIAware();
        }
        SCALE.set(bars::monitors().iter().find(|m| m.primary).map_or(1.0, bars::Mon::scale));
        SHOWN.set(std::fs::read_to_string(appdata_file("topbar-tray.txt")).ok().map(|s| s.lines().map(str::to_string).collect()));
        load_pins();
        fly::init(GetModuleHandleW(null()));
        apps::pinned_load();
        reload_resized(); // notes the size the pins' icons have
        apps::set_icon_px(icon_load_px(0, SCALE.get())); // the panels' icons: whatever size the bar's are set to
        thread::spawn(apps::load);
        qs::read_audio_soon(); // quick settings opens with the sound devices already read
        thread::spawn(winrust_common::eco::auto_loop); // efficiency mode for background CPU hogs while the Game profile is on
        thread::spawn(winrust_common::mem::auto_loop); // standby purge when memory runs short, switched on from the task manager's Speed page
        let hi = GetModuleHandleW(null());
        let class = wide("topbar");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hi, hCursor: LoadCursorW(null_mut(), IDC_ARROW), lpszClassName: class.as_ptr(), ..zeroed() };
        RegisterClassW(&wc);
        // Choose the live bar backend before creating any of its windows.
        // CurrentBuildNumber is the actual OS build (Windows 11 starts at 22000).
        // This is a read-only query; never set a process/user/system environment variable.
        let build = i18n::reg::get_text(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber")
            .and_then(|s| s.trim().parse::<u32>().ok());
        let ulw = std::env::var_os("WINRUST_ULW");
        if live_bar_uses_dcomp(build, ulw.as_deref()) {
            ui::gfx::compose_windows();
        } else {
            ui::gfx::compose_off();
        }
        // The main bar's window (the primary monitor) with its shadow window; the bars of the other monitors come with `bars::sync`
        let Some(main_bar) = bars::create_main() else { return };
        let hwnd = main_bar.hwnd;
        // Our own Shell_TrayWnd (hidden, topmost, so apps find it before explorer's): apps register their tray icons here.
        let tc = wide("Shell_TrayWnd");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(tray_proc), hInstance: hi, lpszClassName: tc.as_ptr(), ..zeroed() });
        HOST.set(CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE, tc.as_ptr(), null(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), hi, null()));
        // The bar may run elevated while apps and explorer do not; UIPI would drop their messages to us (icon data, appbar callbacks).
        ChangeWindowMessageFilterEx(HOST.get(), WM_COPYDATA, MSGFLT_ALLOW, null_mut());
        // ITaskbarList::HrInit reads the task band from this property of the first Shell_TrayWnd, which is ours: without it
        // HrInit failed (E_NOTIMPL) for every app while the bar ran. DeleteTab / AddTab then come here (tray_proc).
        SetPropW(HOST.get(), wide("TaskbandHWND").as_ptr(), HOST.get());
        ChangeWindowMessageFilterEx(HOST.get(), SH_MSG.get(), MSGFLT_ALLOW, null_mut());
        ui::panel::init(hi, SCALE.get(), hwnd, panel_notice);
        ui::tip::init(hi, SCALE.get(), (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)));
        ui::toast::init(hi, SCALE.get(), (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)));
        {
            // the notification pop-ups, and the icons their cards draw (the shell's, at the size they are drawn)
            let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            ui::notice_pop::init(hi, SCALE.get(), ui::panel::Anchor { side: i18n::style::side(), button: (0, 0, 0, 0), bar: (0, sh - 54, sw, sh), screen: (sw, sh), origin: (0, 0) });
            ui::notice::set_icon_loader(|p| item_icon(p, sc(32)) as isize);
            notify::with(|s| s.set_dnd(notify::load_dnd()));
        }
        OLD_STATE.set(remember_taskbar_state());
        bars::appbar_register(&main_bar);
        EXP_TRAY.set(tray()[0]);
        // the taskman role (see taskman_sync); Explorer lending messages may come from an unelevated Settings
        ChangeWindowMessageFilterEx(hwnd, LEND_MSG.get(), MSGFLT_ALLOW, null_mut());
        taskman_sync(hwnd);
        // window events for the shell (minimize target, HSHELL_FLASH): also next to explorer, whose taskbar we hide
        RegisterShellHookWindow(hwnd);
        hide_taskbar();
        place(hwnd);
        refresh();
        announce(); // apps already running re-add their icons to us
        SetTimer(hwnd, 1, 1000, None); // status poll; windows come from win_event
        SetTimer(hwnd, file_assist::TIMER, 100, None); // a file dialog is taken over within a tenth of a second, before it is seen
        arrange::init();
        BAR.store(hwnd as isize, Relaxed);
        file_assist::init();
        emoji::init();
        emoji::register(hwnd); // the emoji picker's shortcut (Ctrl+Alt+period unless it was changed)
        // the photo viewer may offer a picture for the current desktop from a normal-rights process (UIPI would drop it)
        ChangeWindowMessageFilterEx(hwnd, WM_COPYDATA, MSGFLT_ALLOW, null_mut());
        if find_other("Shell_TrayWnd").is_null() {
            desks_wall::start(); // the current desktop's picture, and the conversions still to do
        }
        bars::sync(); // the bars of the other monitors, if the setting asks for them
        hist::init(hwnd);
        alarms_live::init(); // the alarms ring from the bar: their store, and one timer for the next one due
        SetTimer(hwnd, 3, 250, None); // fullscreen watch
        windows_sys::Win32::UI::Accessibility::SetWinEventHook(0x000A, 0x000B, null_mut(), Some(snap_proc), 0, 0, 0); // EVENT_SYSTEM_MOVESIZESTART..END
        // foreground, minimize start/end, create..hide, name, cloaked/uncloaked (2 = WINEVENT_SKIPOWNPROCESS). Not
        // LOCATIONCHANGE: it fires for every caret and cursor move; a fullscreen switch comes as ABN_FULLSCREENAPP and the 1 s tick
        for (a, b) in [(0x0003, 0x0003), (0x0016, 0x0017), (0x8000, 0x8003), (0x800C, 0x800C), (0x8017, 0x8018)] {
            windows_sys::Win32::UI::Accessibility::SetWinEventHook(a, b, null_mut(), Some(win_event), 0, 0, 2);
        }
        thread::spawn(|| {
            // every key in the system waits for this thread: a game using all cores must not delay it (#308)
            use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL};
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
            let mut hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_hook), GetModuleHandleW(null()), 0);
            // Windows silently drops a low-level hook that once answers too slowly (busy boot), leaving Win+R, Start and
            // Alt+Tab dead with no explorer to fall back on: set it again now and then. Callbacks run only inside
            // GetMessageW on this thread, so swapping here never delivers a key twice.
            SetTimer(null_mut(), 0, 30_000, None);
            let mut m: MSG = zeroed();
            while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
                if m.message == WM_TIMER {
                    let new = SetWindowsHookExW(WH_KEYBOARD_LL, Some(kb_hook), GetModuleHandleW(null()), 0);
                    if !new.is_null() {
                        if !hook.is_null() {
                            UnhookWindowsHookEx(hook);
                        }
                        hook = new;
                    }
                }
            }
        });
        let mut m: MSG = zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn live_bar_uses_layered_on_windows_10_and_keeps_windows_11_default() {
        use super::live_bar_uses_dcomp as d;
        use std::ffi::OsStr;
        assert!(!d(Some(19045), None));
        assert!(!d(Some(19044), None));
        assert!(!d(Some(17763), None));
        assert!(!d(None, None));
        assert!(d(Some(22000), None));
        assert!(d(Some(26100), None));
        assert!(d(Some(19045), Some(OsStr::new("0"))));
        assert!(!d(Some(26100), Some(OsStr::new("1"))));
        assert!(!d(Some(26100), Some(OsStr::new(""))));
        assert!(!d(Some(19045), Some(OsStr::new("unexpected"))));
    }

    #[test]
    fn the_delayed_restore_acts_only_on_the_same_window_still_minimized_after_two_seconds() {
        use super::{Look, RESTORE_WAIT_MS as T, restore_look as look};
        use windows_sys::Win32::UI::WindowsAndMessaging::{SW_SHOWMAXIMIZED, SW_SHOWNORMAL, WPF_RESTORETOMAXIMIZED};
        assert_eq!(look(50, true, true, true, 0), Look::Wait);
        assert_eq!(look(T - 50, true, true, true, 0), Look::Wait);
        assert_eq!(look(T, true, true, true, 0), Look::Restore(SW_SHOWNORMAL));
        assert_eq!(look(T, true, true, true, WPF_RESTORETOMAXIMIZED), Look::Restore(SW_SHOWMAXIMIZED));
        assert_eq!(look(100, true, true, false, 0), Look::Stop, "the first restore worked");
        assert_eq!(look(T, true, true, false, WPF_RESTORETOMAXIMIZED), Look::Stop, "minimized again by the user: left alone");
        assert_eq!(look(T, false, true, true, 0), Look::Stop, "the handle belongs to another window now");
        assert_eq!(look(T, true, false, true, 0), Look::Stop, "a newer bring or minimize for the window");
    }

    #[test]
    fn a_newer_request_for_a_window_ends_the_older_one() {
        let w = 0x7777_0001 as super::HWND;
        let (a, b) = (super::new_request(w), super::new_request(w));
        assert!(!super::is_current_request(w as isize, a) && super::is_current_request(w as isize, b));
        super::end_request(w as isize, b);
        assert!(!super::is_current_request(w as isize, b));
        assert!(super::is_current_request(w as isize, super::new_request(w)), "another window's requests are its own");
    }

    #[test]
    fn restore_followup_does_not_repeat_show_or_steal_focus() {
        use super::{RestoreFollowup as F, restore_followup as look};
        assert_eq!(look(50, true, true, false, true), F::Wait);
        assert_eq!(look(100, true, false, false, true), F::Focus);
        assert_eq!(look(100, true, false, true, false), F::Stop);
        assert_eq!(look(100, true, true, true, false), F::Wait);
        assert_eq!(look(2000, true, true, false, true), F::Stop);
        assert_eq!(look(50, false, false, false, true), F::Stop);
        assert_eq!(look(50, true, false, false, false), F::Stop);
        assert_eq!(look(50, true, true, false, false), F::Stop);
    }

    #[test]
    fn restore_ack_rejects_stale_tokens_and_other_windows() {
        let w = 1usize as super::HWND;
        let p = super::PendingRestore { w, tid: 1, pid: 1, from: std::ptr::null_mut(), started: 0, token: 42 };
        assert!(super::host_restore_current(p, w, 42));
        assert!(!super::host_restore_current(p, w, 41));
        assert!(!super::host_restore_current(p, 2usize as super::HWND, 42));
        assert!(!super::host_restore_current(super::PendingRestore { token: 0, ..p }, w, 0));
    }

    #[test]
    fn present_refresh_is_bounded_and_only_for_the_current_visible_window() {
        use super::should_present as p;
        assert!(p(true, true, true, false, 2));
        assert!(p(true, true, true, false, 1));
        assert!(!p(true, true, true, false, 0));
        assert!(!p(false, true, true, false, 2));
        assert!(!p(true, false, true, false, 2));
        assert!(!p(true, true, false, false, 2));
        assert!(!p(true, true, true, true, 2));
    }

    #[test]
    fn a_minimized_window_comes_back_as_it_was() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{SW_SHOWMAXIMIZED, SW_SHOWNORMAL, WPF_RESTORETOMAXIMIZED, WPF_SETMINPOSITION};
        assert_eq!(super::restore_cmd(WPF_RESTORETOMAXIMIZED), SW_SHOWMAXIMIZED, "maximized before it was minimized");
        assert_eq!(super::restore_cmd(WPF_RESTORETOMAXIMIZED | WPF_SETMINPOSITION), SW_SHOWMAXIMIZED);
        assert_eq!(super::restore_cmd(0), SW_SHOWNORMAL);
        assert_eq!(super::restore_cmd(WPF_SETMINPOSITION), SW_SHOWNORMAL);
    }

    #[test]
    fn mix_blends() {
        use winrust_common::style::rgb;
        assert_eq!(super::mix(rgb(0, 0, 0), rgb(200, 100, 50), 0.0), rgb(0, 0, 0));
        assert_eq!(super::mix(rgb(0, 0, 0), rgb(200, 100, 50), 1.0), rgb(200, 100, 50));
        assert_eq!(super::mix(rgb(0, 0, 0), rgb(200, 100, 50), 0.5), rgb(100, 50, 25));
    }
}
