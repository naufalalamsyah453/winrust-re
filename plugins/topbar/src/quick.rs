//! The quick-settings tiles that have a state of their own: Bluetooth and airplane mode (Windows.Devices.Radios), energy saver
//! (the "best power efficiency" power mode), accessibility (sticky keys, filter keys, and whether Narrator / Magnifier run).
//! Radio calls wait, so they run in a thread; the flyout reads the cached answer when it repaints.
use std::sync::atomic::{AtomicBool, AtomicI8, Ordering::Relaxed};
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows_sys::{
    Win32::{
        System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
        UI::{Accessibility::*, WindowsAndMessaging::*},
    },
    core::GUID,
};

// -1: no such radio, 0 off, 1 on, -2 not read yet
static BT: AtomicI8 = AtomicI8::new(-2);
static AIR: AtomicI8 = AtomicI8::new(-2);
static WIFI_RADIO: AtomicI8 = AtomicI8::new(-2);
/// Radio work goes one job at a time (a click's change and a refresh would otherwise read and write the radios over each
/// other), and a switch applies what was asked last by the time its turn comes: clicks in a row end where the last one did.
static RADIO: std::sync::Mutex<()> = std::sync::Mutex::new(());
static PENDING: AtomicBool = AtomicBool::new(false); // a refresh is queued for its turn
static WANT_BT: AtomicI8 = AtomicI8::new(-1); // what the last click asked for (-1: nothing yet)
static WANT_AIR: AtomicI8 = AtomicI8::new(-1);

fn radios() -> Vec<Radio> {
    // the worker threads run WinRT calls: without COM on the thread they fail at once and no radio is ever found
    unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
    let _ = Radio::RequestAccessAsync().and_then(|a| a.join());
    Radio::GetRadiosAsync().and_then(|a| a.join()).map(|v| v.into_iter().collect()).unwrap_or_default()
}

/// Reads the radios again (one thread at a time).
pub fn refresh() {
    refresh_media();
    if PENDING.swap(true, Relaxed) {
        return; // one is queued and has not started: it will read what this one would
    }
    std::thread::spawn(|| {
        let _turn = RADIO.lock().unwrap_or_else(|e| e.into_inner());
        PENDING.store(false, Relaxed); // from here a new request must read again
        let rs = radios();
        let on = |r: &Radio| r.State().is_ok_and(|s| s == RadioState::On);
        let bt: Vec<_> = rs.iter().filter(|r| r.Kind().is_ok_and(|k| k == RadioKind::Bluetooth)).collect();
        BT.store(if bt.is_empty() { -1 } else { bt.iter().any(|r| on(r)) as i8 }, Relaxed);
        AIR.store(if rs.is_empty() { -1 } else { rs.iter().all(|r| !on(r)) as i8 }, Relaxed);
        let wifi: Vec<_> = rs.iter().filter(|r| r.Kind().is_ok_and(|k| k == RadioKind::WiFi)).collect();
        WIFI_RADIO.store(if wifi.is_empty() { -1 } else { wifi.iter().any(|r| on(r)) as i8 }, Relaxed);
        read_hotspot();
    });
}

pub fn bluetooth() -> Option<bool> {
    match BT.load(Relaxed) {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// The Wi-Fi radio itself, on or off, whatever it is connected to; `None`: there is none, or it has not been read yet.
pub fn wifi_radio_on() -> Option<bool> {
    match WIFI_RADIO.load(Relaxed) {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

pub fn airplane() -> Option<bool> {
    match AIR.load(Relaxed) {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// Switches Bluetooth, or airplane mode (everything off; back from it Wi-Fi and Bluetooth come on).
pub fn set(air: bool, on: bool) {
    if air {
        AIR.store(on as i8, Relaxed); // the tile follows the click at once; refresh() corrects it
        WANT_AIR.store(on as i8, Relaxed);
    } else {
        BT.store(on as i8, Relaxed);
        WANT_BT.store(on as i8, Relaxed);
    }
    std::thread::spawn(move || {
        let _turn = RADIO.lock().unwrap_or_else(|e| e.into_inner());
        let on = (if air { &WANT_AIR } else { &WANT_BT }).load(Relaxed) == 1; // the latest click, not this one's
        for r in radios() {
            let kind = r.Kind().ok();
            let (hit, state) = if air { (on || matches!(kind, Some(RadioKind::WiFi | RadioKind::Bluetooth)), if on { RadioState::Off } else { RadioState::On }) } else { (kind == Some(RadioKind::Bluetooth), if on { RadioState::On } else { RadioState::Off }) };
            if hit {
                let _ = r.SetStateAsync(state).and_then(|a| a.join());
            }
        }
        drop(_turn);
        refresh();
    });
}

/// Switches Wi-Fi through Windows' radio manager, like Settings does: the WLAN API alone cannot turn on a radio that airplane
/// mode or Settings switched off ("Wi-Fi is locked"). `fallback` runs when there is no Wi-Fi radio to ask or it refuses.
pub fn set_wifi(on: bool, fallback: impl FnOnce() + Send + 'static) {
    std::thread::spawn(move || {
        let _turn = RADIO.lock().unwrap_or_else(|e| e.into_inner());
        let state = if on { RadioState::On } else { RadioState::Off };
        let done = radios().iter().filter(|r| r.Kind().is_ok_and(|k| k == RadioKind::WiFi)).fold(None, |acc: Option<bool>, r| {
            let ok = r.SetStateAsync(state).and_then(|a| a.join()).is_ok_and(|s| s == windows::Devices::Radios::RadioAccessStatus::Allowed);
            Some(acc.unwrap_or(true) && ok)
        });
        if done != Some(true) {
            fallback();
        }
        drop(_turn);
        refresh();
    });
}
// ---- energy saver ----

const EFFICIENCY: GUID = GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a);
const BALANCED: GUID = GUID::from_u128(0);

/// An export of powrprof.dll that its import library does not list, so it is looked up at run time.
fn powrprof(name: &[u8]) -> Option<usize> {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    // loaded once: every LoadLibraryW counts a reference, and this is asked for on each frame of the quick settings
    static DLL: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let dll = *DLL.get_or_init(|| {
        let w: Vec<u16> = "powrprof.dll".encode_utf16().chain([0]).collect();
        unsafe { LoadLibraryW(w.as_ptr()) as usize }
    });
    if dll == 0 {
        return None;
    }
    unsafe { GetProcAddress(dll as _, name.as_ptr()).map(|f| f as usize) }
}

/// The power mode in force (None where Windows has no such setting).
fn overlay() -> Option<GUID> {
    let f = powrprof(b"PowerGetActualOverlayScheme\0")?;
    let mut g = BALANCED;
    (unsafe { std::mem::transmute::<usize, unsafe extern "system" fn(*mut GUID) -> u32>(f)(&mut g) } == 0).then_some(g)
}

/// On while the power mode is "best power efficiency" or Windows' battery saver is on.
pub fn energy_saver() -> bool {
    let eco = overlay().is_some_and(|g| (g.data1, g.data2, g.data3, g.data4) == (EFFICIENCY.data1, EFFICIENCY.data2, EFFICIENCY.data3, EFFICIENCY.data4));
    let mut s: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    eco || (unsafe { GetSystemPowerStatus(&mut s) } != 0 && s.SystemStatusFlag == 1)
}

pub fn set_energy_saver(on: bool) {
    if let Some(f) = powrprof(b"PowerSetActiveOverlayScheme\0") {
        unsafe { std::mem::transmute::<usize, unsafe extern "system" fn(GUID) -> u32>(f)(if on { EFFICIENCY } else { BALANCED }) };
    }
}

// ---- accessibility ----

const SKF_ON: u32 = 1; // STICKYKEYS / FILTERKEYS: the feature is on

pub fn sticky_keys() -> bool {
    let mut k = STICKYKEYS { cbSize: size_of::<STICKYKEYS>() as u32, dwFlags: 0 };
    unsafe { SystemParametersInfoW(SPI_GETSTICKYKEYS, k.cbSize, &mut k as *mut _ as _, 0) != 0 && k.dwFlags & SKF_ON != 0 }
}

pub fn filter_keys() -> bool {
    let mut k = FILTERKEYS { cbSize: size_of::<FILTERKEYS>() as u32, dwFlags: 0, iWaitMSec: 0, iDelayMSec: 0, iRepeatMSec: 0, iBounceMSec: 0 };
    unsafe { SystemParametersInfoW(SPI_GETFILTERKEYS, k.cbSize, &mut k as *mut _ as _, 0) != 0 && k.dwFlags & SKF_ON != 0 }
}

/// Switches sticky keys (`filter` false) or filter keys; the setting is kept for the user.
pub fn set_keys(filter: bool, on: bool) {
    unsafe {
        if filter {
            let mut k = FILTERKEYS { cbSize: size_of::<FILTERKEYS>() as u32, dwFlags: 0, iWaitMSec: 0, iDelayMSec: 0, iRepeatMSec: 0, iBounceMSec: 0 };
            SystemParametersInfoW(SPI_GETFILTERKEYS, k.cbSize, &mut k as *mut _ as _, 0);
            k.dwFlags = if on { k.dwFlags | SKF_ON } else { k.dwFlags & !SKF_ON };
            SystemParametersInfoW(SPI_SETFILTERKEYS, k.cbSize, &mut k as *mut _ as _, SPIF_UPDATEINIFILE | SPIF_SENDCHANGE);
        } else {
            let mut k = STICKYKEYS { cbSize: size_of::<STICKYKEYS>() as u32, dwFlags: 0 };
            SystemParametersInfoW(SPI_GETSTICKYKEYS, k.cbSize, &mut k as *mut _ as _, 0);
            k.dwFlags = if on { k.dwFlags | SKF_ON } else { k.dwFlags & !SKF_ON };
            SystemParametersInfoW(SPI_SETSTICKYKEYS, k.cbSize, &mut k as *mut _ as _, SPIF_UPDATEINIFILE | SPIF_SENDCHANGE);
        }
    }
}

/// Whether a program of that exe name is running (Narrator.exe, Magnify.exe).
pub fn running(exe: &str) -> bool {
    use windows_sys::Win32::{Foundation::CloseHandle, System::Diagnostics::ToolHelp::*};
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut found = false;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        while ok && !found {
            let n = &e.szExeFile[..e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len())];
            found = String::from_utf16_lossy(n).eq_ignore_ascii_case(exe);
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
        found
    }
}

/// Anything of the accessibility group is on (lights the tile).
pub fn accessibility_on() -> bool {
    sticky_keys() || filter_keys() || running("Narrator.exe") || running("Magnify.exe")
}

// ---- mobile hotspot (#176) ----

// -1: no internet connection to share (or no hotspot), 0 off, 1 on, -2 not read yet
static HOT: AtomicI8 = AtomicI8::new(-2);

fn tethering() -> Option<windows::Networking::NetworkOperators::NetworkOperatorTetheringManager> {
    use windows::Networking::{Connectivity::NetworkInformation, NetworkOperators::NetworkOperatorTetheringManager};
    unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
    let p = NetworkInformation::GetInternetConnectionProfile().ok()?;
    NetworkOperatorTetheringManager::CreateFromConnectionProfile(&p).ok()
}

fn read_hotspot() {
    use windows::Networking::NetworkOperators::TetheringOperationalState;
    let s = tethering().and_then(|m| m.TetheringOperationalState().ok());
    HOT.store(match s { Some(TetheringOperationalState::On | TetheringOperationalState::InTransition) => 1, Some(TetheringOperationalState::Off) => 0, _ => -1 }, Relaxed);
}

pub fn hotspot() -> Option<bool> {
    match HOT.load(Relaxed) {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// Starts or stops sharing the internet connection over Wi-Fi (the network name and password are the ones set in Windows).
pub fn set_hotspot(on: bool) {
    HOT.store(on as i8, Relaxed);
    std::thread::spawn(move || {
        if let Some(m) = tethering() {
            let _ = if on { m.StartTetheringAsync().and_then(|a| a.join()).map(|_| ()) } else { m.StopTetheringAsync().and_then(|a| a.join()).map(|_| ()) };
        }
        read_hotspot();
    });
}

// ---- night light (#166) ----
// Windows keeps it in a CloudStore blob; byte 18 is 0x15 when on, 0x13 when off, and "on" carries two more bytes (10 00) at 23.
// shortcut: the blob layout is undocumented (the same as the community toggles use); if Windows changes it the tile shows None.

const NL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.bluelightreductionstate\windows.data.bluelightreduction.bluelightreductionstate";

fn nl_read() -> Option<Vec<u8>> {
    use windows_sys::Win32::System::Registry::*;
    let (key, val): (Vec<u16>, Vec<u16>) = (NL_KEY.encode_utf16().chain([0]).collect(), "Data".encode_utf16().chain([0]).collect());
    let mut buf = vec![0u8; 256];
    let mut len = buf.len() as u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), val.as_ptr(), RRF_RT_REG_BINARY, std::ptr::null_mut(), buf.as_mut_ptr() as _, &mut len) };
    (r == 0).then(|| {
        buf.truncate(len as usize);
        buf
    })
}

/// The night-light state the blob says (None: no blob or a layout we do not know).
pub fn night_light_of(d: &[u8]) -> Option<bool> {
    match d.get(18)? {
        0x15 => Some(true),
        0x13 => Some(false),
        _ => None,
    }
}

/// The blob switched to `on`, with its change counter bumped so Windows applies it; None when it is already so or unknown.
pub fn night_light_blob(d: &[u8], on: bool) -> Option<Vec<u8>> {
    if night_light_of(d)? == on || d.len() < 25 {
        return None;
    }
    let mut v = d.to_vec();
    v[18] = if on { 0x15 } else { 0x13 };
    if on {
        v.splice(23..23, [0x10, 0x00]);
    } else {
        v.drain(23..25);
    }
    if let Some(b) = v[10..15].iter_mut().find(|b| **b != 0xff) {
        *b += 1;
    }
    Some(v)
}

/// WinRust Settings' own colour filter (its Display page), the same registry key it keeps it in.
const OWN_NIGHT: &str = r"HKCU\Software\WinRust\NightLight";

/// What the tile was last switched to while `rust-settings --nightset` still runs: -1 none, else 0 / 1.
static NIGHT_PENDING: AtomicI8 = AtomicI8::new(-1);

/// Without Explorer Windows' own night light stops working (after sleep it does not come back, #225): then the tile switches WinRust
/// Settings' filter instead, when it is installed.
fn own_filter() -> Option<std::path::PathBuf> {
    if super::EXPLORER_UP.load(Relaxed) {
        return None;
    }
    winrust_common::installed(r"rust-settings\rust-settings.exe")
}

pub fn night_light() -> Option<bool> {
    let windows = nl_read().as_deref().and_then(night_light_of);
    if own_filter().is_none() {
        return windows;
    }
    match NIGHT_PENDING.load(Relaxed) {
        -1 => Some(winrust_common::reg::get_dword(OWN_NIGHT, "Kelvin").unwrap_or(0) > 0 || windows == Some(true)),
        p => Some(p == 1),
    }
}

/// The `--nightset` argument that switches WinRust Settings' filter: the strength the user last chose there (`Strength`, kept while
/// it is off) or, never chosen, `on` (WinRust Settings' own default); 0 = off.
pub fn night_arg(on: bool, saved: Option<u32>) -> String {
    match (on, saved.filter(|&k| k > 0)) {
        (false, _) => "0".into(),
        (true, Some(k)) => k.to_string(),
        (true, None) => "on".into(),
    }
}

pub fn set_night_light(on: bool) -> bool {
    let Some(exe) = own_filter() else { return set_windows_night_light(on) };
    if !on {
        set_windows_night_light(false); // whichever of the two was on
    }
    let saved = winrust_common::reg::get_dword(OWN_NIGHT, "Strength");
    NIGHT_PENDING.store(on as i8, Relaxed);
    // off the UI thread: the tile shows the new state at once (NIGHT_PENDING) and the filter follows when the process is done
    std::thread::spawn(move || {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new(exe).args(["--nightset", &night_arg(on, saved)]).creation_flags(0x0800_0000).status();
        NIGHT_PENDING.store(-1, Relaxed);
    });
    true
}

fn set_windows_night_light(on: bool) -> bool {
    use windows_sys::Win32::System::Registry::*;
    let Some(v) = nl_read().and_then(|d| night_light_blob(&d, on)) else { return false };
    let (key, val): (Vec<u16>, Vec<u16>) = (NL_KEY.encode_utf16().chain([0]).collect(), "Data".encode_utf16().chain([0]).collect());
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), val.as_ptr(), REG_BINARY, v.as_ptr() as _, v.len() as u32) == 0 }
}

// ---- media (#166): what plays now, through Windows' media sessions (the same source as the volume flyout's player) ----

#[derive(Clone, Default)]
pub struct Media {
    pub title: String,
    pub artist: String,
    pub playing: bool,
}

pub static MEDIA: std::sync::Mutex<Option<Media>> = std::sync::Mutex::new(None);

fn session() -> Option<windows::Media::Control::GlobalSystemMediaTransportControlsSession> {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as M;
    unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
    let manager = M::RequestAsync().ok()?.join().ok()?;
    crate::now_playing::select_session(&manager)
}

static MEDIA_PENDING: AtomicBool = AtomicBool::new(false);
pub(crate) fn refresh_media() {
    if MEDIA_PENDING.swap(true, Relaxed) { return; }
    std::thread::spawn(|| { read_media(); MEDIA_PENDING.store(false, Relaxed); });
}

fn read_media() {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus as S;
    let m = session().and_then(|s| {
        let p = s.TryGetMediaPropertiesAsync().ok().and_then(|a| a.join().ok());
        let playing = s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).is_ok_and(|st| st == S::Playing);
        let title = p.as_ref().and_then(|p| p.Title().ok()).map(|t| t.to_string()).filter(|t| !t.trim().is_empty()).unwrap_or_else(|| crate::now_playing::source_name(&s));
        let artist = p.as_ref().and_then(|p| p.Artist().ok()).map(|t| t.to_string()).unwrap_or_default();
        Some(Media { title, artist, playing })
    });
    *MEDIA.lock().unwrap() = m;
}

/// 0 previous, 1 play / pause, 2 next.
pub fn media(cmd: u8) {
    if let Some(m) = MEDIA.lock().unwrap().as_mut().filter(|_| cmd == 1) {
        m.playing = !m.playing; // the button follows the click at once
    }
    std::thread::spawn(move || {
        if let Some(s) = session() {
            let _ = match cmd {
                0 => s.TrySkipPreviousAsync().and_then(|a| a.join()),
                2 => s.TrySkipNextAsync().and_then(|a| a.join()),
                _ => s.TryTogglePlayPauseAsync().and_then(|a| a.join()),
            };
            std::thread::sleep(std::time::Duration::from_millis(300)); // the player needs a moment to report the new track
        }
        read_media();
        crate::now_playing::refresh(); // the island's button has followed the click already: this is what the player made of it
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_tile_switches_winrust_settings_filter_on_at_the_saved_strength() {
        assert_eq!(super::night_arg(true, Some(4200)), "4200");
        assert_eq!(super::night_arg(true, None), "on", "never chosen: WinRust Settings' own default, not a number of ours");
        assert_eq!(super::night_arg(true, Some(0)), "on");
        assert_eq!(super::night_arg(false, Some(4200)), "0");
    }

    #[test]
    fn night_light_blob_round_trip() {
        let mut off = vec![0x43, 0x42, 0x01, 0x00, 0x0A, 0x02, 0x01, 0x00, 0x2A, 0x06, 0x10, 0x20, 0x30, 0x40, 0x50, 0x00, 0x2A, 0x2B, 0x0E, 0x10, 0x43, 0x42, 0x01, 0x00, 0xD0, 0x0A, 0x02, 0xC6, 0x14, 0x00, 0x00];
        off[18] = 0x13;
        assert_eq!(super::night_light_of(&off), Some(false));
        let on = super::night_light_blob(&off, true).unwrap();
        assert_eq!((super::night_light_of(&on), on.len(), &on[23..25], on[10]), (Some(true), off.len() + 2, &[0x10u8, 0x00][..], 0x11));
        assert!(super::night_light_blob(&on, true).is_none()); // already on
        let back = super::night_light_blob(&on, false).unwrap();
        assert_eq!((super::night_light_of(&back), back.len(), back[11]), (Some(false), off.len(), 0x20)); // the counter moved on: [10] is 0x12
        assert_eq!(back[10], 0x12);
        assert_eq!(super::night_light_of(&[0u8; 5]), None);
    }
}
