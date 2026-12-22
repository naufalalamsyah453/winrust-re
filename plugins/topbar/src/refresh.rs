//! topbar: what the bar shows, gathered: the windows and their buttons (on window events and as a safety net) and the status
//! polled once a second (split out of main.rs; shares its items through `super::*`).
use super::*;

thread_local! {
    static EXE_CACHE: RefCell<HashMap<usize, (u32, String)>> = RefCell::new(HashMap::new()); // hwnd -> (pid, exe): refresh runs twice a second
}

pub(crate) unsafe fn exe_of(h: HWND) -> String {
    let mut pid = 0u32;
    GetWindowThreadProcessId(h, &mut pid);
    if let Some(e) = EXE_CACHE.with_borrow(|c| c.get(&(h as usize)).filter(|(p, e)| *p == pid && !e.is_empty()).map(|(_, e)| e.clone())) {
        return e;
    }
    let p = OpenProcess(0x1000, 0, pid); // PROCESS_QUERY_LIMITED_INFORMATION
    if p.is_null() {
        return String::new();
    }
    let (mut b, mut n) = ([0u16; 520], 520u32);
    let ok = QueryFullProcessImageNameW(p, 0, b.as_mut_ptr(), &mut n);
    CloseHandle(p);
    let exe = if ok == 0 { String::new() } else { String::from_utf16_lossy(&b[..n as usize]).to_lowercase() };
    EXE_CACHE.with_borrow_mut(|c| {
        if c.len() > 512 {
            c.clear(); // closed windows never leave on their own
        }
        c.insert(h as usize, (pid, exe.clone()));
    });
    exe
}

pub(crate) unsafe extern "system" fn collect(h: HWND, lp: LPARAM) -> i32 {
    let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
    let mut cloaked = 0u32; // UWP windows that are suspended / on another desktop are visible but cloaked
    DwmGetWindowAttribute(h, 14, &mut cloaked as *mut _ as *mut _, 4);
    let mut cls = [0u16; 32];
    let n = GetClassNameW(h, cls.as_mut_ptr(), 32) as usize;
    let ours = matches!(String::from_utf16_lossy(&cls[..n]).as_str(), "topbar" | "topbar_extra" | "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd");
    let skipped = SKIP.with_borrow(|s| s.contains(&h));
    // a Store app's frame parked (minimized) on another of the bar's own desktops is still in Windows' lists: not here
    if IsWindowVisible(h) != 0 && GetWindow(h, GW_OWNER).is_null() && cloaked == 0 && !ours && GetWindowTextLengthW(h) > 0 && app_style(ex) && !skipped && !desks_win::elsewhere(h) {
        (*(lp as *mut Vec<HWND>)).push(h);
    }
    1
}

/// Extended styles of a window that gets a button: not a tool window unless it asks for one (WS_EX_APPWINDOW), and never a tool
/// window that cannot be activated: that is an overlay (a full-screen layer of a tray app), even with WS_EX_APPWINDOW. Such apps
/// also call ITaskbarList::DeleteTab (SKIP), but one that did it before the bar started is only caught here (#482).
pub(crate) fn app_style(ex: u32) -> bool {
    let overlay = ex & WS_EX_TOOLWINDOW != 0 && ex & WS_EX_NOACTIVATE != 0;
    (ex & WS_EX_TOOLWINDOW == 0 || ex & WS_EX_APPWINDOW != 0) && !overlay
}

/// The pin a window belongs to, by the exes it may be known by (the app's, then its own): pins of one exe (two browser profiles,
/// #132) tell their windows apart by AppUserModelID `id`; a pin or window without one takes any window of its exe.
pub(crate) fn pin_of_window(p: &[Pin], exes: &[&str], id: &str) -> Option<usize> {
    // the window's own app id is the surest word: the pin that has exactly it, whatever its exe (a Store window finds the Store pin, not
    // the pin of ApplicationFrameHost.exe)
    // (the file manager's pin takes its windows by their class, in `refresh_buttons`: Explorer's own windows are not its windows)
    if !id.is_empty()
        && let Some(i) = (0..p.len()).find(|&i| !p[i].file_manager && p[i].aumid == id)
    {
        return Some(i);
    }
    // the pin of a Steam game is found by its id alone: its exe is only a guess (or Steam's own, which is Steam's windows' pin to take)
    let by_exe = |i: usize| !p[i].file_manager && !p[i].aumid.starts_with(crate::pins::STEAM_PIN);
    exes.iter().find_map(|exe| {
        let mine: Vec<usize> = (0..p.len()).filter(|&i| by_exe(i) && !p[i].target.is_empty() && p[i].target == *exe).collect();
        if mine.is_empty() {
            return (0..p.len()).find(|&i| by_exe(i) && pin_of_other_exe(&p[i].target, &p[i].args, &p[i].aumid, exe, id));
        }
        // a pin with no id takes a window with none; a window that has one belongs to the pin of that id, not to the pin of a host exe
        // (ApplicationFrameHost.exe, javaw.exe) that says nothing
        mine.iter().copied().find(|&i| id.is_empty() || (p[i].aumid.is_empty() && !is_host(exe)))
    })
}

/// [`pin_of_window`], for a window that may be a Steam game's (`game` is its app id): the pin of that game (made from its window or
/// the launcher) carries the id [`steam_pin_id`] makes, and is found by it whatever id the window has itself; only a pin of that id
/// counts in that first look, the rest is matched as for any window (by the window's own id and exes).
pub(crate) fn pin_of_window_or_game(p: &[Pin], exes: &[&str], id: &str, game: Option<u32>) -> Option<usize> {
    if let Some(n) = game {
        let own = steam_pin_id(n);
        if let Some(i) = pin_of_window(p, exes, &own).filter(|&i| p[i].aumid == own) {
            return Some(i);
        }
    }
    pin_of_window(p, exes, id)
}

pub(crate) fn refresh_buttons() {
    let mut wins: Vec<HWND> = Vec::new();
    unsafe { EnumWindows(Some(collect), &mut wins as *mut _ as LPARAM) };
    appid::forget_gone(&wins);
    let mut btns = vec![Btn { pin: None, wins: vec![], icon: null_mut(), app: 0 }];
    PINS.with_borrow(|pins| btns.extend((0..pins.len()).map(|i| Btn { pin: Some(i), wins: vec![], icon: null_mut(), app: 0 })));
    let mut loose: Vec<HWND> = Vec::new();
    let explorer = file_explorer_exe();
    // rust-explorer replacing Explorer: its windows have the file manager's one button (if the user left it on the bar), whatever
    // else is pinned; the older rule below is for installs that keep Explorer
    let active = file_manager::replacement().is_some();
    let manager = PINS.with_borrow(|p| p.iter().position(|p| p.file_manager));
    let explorer_pinned = !active && PINS.with_borrow(|p| p.iter().any(|p| p.target == explorer));
    for w in wins {
        let exe = unsafe { exe_of(w) };
        if active && unsafe { file_manager::window(w, &exe) } {
            match manager {
                Some(i) => btns[1 + i].wins.push(w),
                None => loose.push(w),
            }
            continue;
        }
        let exe = as_pinned_exe(&exe, &explorer, explorer_pinned);
        let id = unsafe { win_meta(w).0 };
        // the app the window stands for (Steam for a window of steamwebhelper.exe): its pin first, then the window's own exe's as before
        let app = unsafe { appid::of(w, &id) };
        let app_exe = as_pinned_exe(&app.exe, &explorer, explorer_pinned);
        let id = match &app.launch {
            appid::Launch::Aumid(a) if id.is_empty() => a.to_lowercase(),
            _ => id,
        };
        let game = if let appid::Launch::Steam(n) = &app.launch { Some(*n) } else { None };
        let pin = PINS.with_borrow(|p| pin_of_window_or_game(p, &[&app_exe, &exe], &id, game));
        match pin {
            Some(i) => btns[1 + i].wins.push(w),
            None => loose.push(w),
        }
    }
    // EnumWindows lists by z-order, so clicking a window would jump its button to the front: keep the order they first appeared in
    let mut keys: Vec<String> = vec![String::new(); btns.len()]; // keys[i] belongs to btns[i]; "" matches nothing
    ORDER.with_borrow_mut(|o| {
        o.retain(|w| loose.contains(w));
        o.extend(loose.iter().filter(|w| !o.contains(w)).copied().collect::<Vec<_>>());
        for &w in o.iter() {
            // windows of one app share a button (a click then offers the list); generic hosts (Store apps, java...) stay apart (#90)
            // the window's own AppUserModelID is part of the key: a web app installed from Brave runs as brave.exe too (#118, #117)
            let exe = unsafe { exe_of(w) };
            let app = unsafe { appid::of(w, &win_meta(w).0) };
            let key = app.group();
            // a host's windows stay apart unless they were traced to the app they belong to (a java app of its own shortcut)
            let found = matches!(app.via, appid::Via::Shortcut | appid::Via::Ancestor | appid::Via::Relaunch);
            let same = (!exe.is_empty() && (!is_host(&exe) || found)).then(|| keys.iter().position(|k| *k == key)).flatten();
            match same {
                Some(i) => btns[i].wins.push(w),
                None => {
                    btns.push(Btn { pin: None, wins: vec![w], icon: unsafe { win_meta(w).1 }, app: 0 });
                    keys.push(key);
                }
            }
        }
    });
    let split = i18n::style::NEVER_COMBINE.get();
    BTNS.set(SEEN.with_borrow_mut(|seen| btns_of(btns, split, seen, |w| unsafe { win_meta(w).1 })));
    unsafe { bars::rebuild_buttons() };
}

thread_local! {
    // every window with a button, in the order it was first seen: the order of an app's windows when each has a button of its own
    static SEEN: RefCell<Vec<HWND>> = const { RefCell::new(Vec::new()) };
}

/// The bar's buttons, from its apps (`apps`: Start, the pins, the apps that are not pinned, each with all its windows). This
/// is the one place that says whether an app's windows share a button: they do, unless `split` ("never combine") gives every
/// window its own, side by side where the app's button stood and in the order the windows were first seen (`seen`; Windows
/// lists them by z-order, and they would trade places at every click). Each button keeps its app's pin, so the rest of the bar
/// treats it as that app with one window; `icon` is asked for a window of an app that is not pinned.
pub(crate) fn btns_of(apps: Vec<Btn>, split: bool, seen: &mut Vec<HWND>, icon: impl Fn(HWND) -> HICON) -> Vec<Btn> {
    let all: Vec<HWND> = if split { apps.iter().flat_map(|b| b.wins.iter().copied()).collect() } else { Vec::new() };
    seen.retain(|w| all.contains(w));
    for w in all {
        if !seen.contains(&w) {
            seen.push(w);
        }
    }
    let mut out = Vec::with_capacity(apps.len());
    for (app, mut b) in apps.into_iter().enumerate() {
        b.app = app;
        if !split || b.wins.len() < 2 {
            out.push(b);
            continue;
        }
        b.wins.sort_by_key(|w| seen.iter().position(|s| s == w));
        out.extend(b.wins.iter().map(|&w| Btn { pin: b.pin, wins: vec![w], icon: if b.pin.is_some() { b.icon } else { icon(w) }, app }));
    }
    out
}

thread_local! {
    // hwnd -> (pid, when read, AppUserModelID, icon): the AUMID is a COM call and a host app's icon up to two 40 ms
    // WM_GETICON round trips, too much for every refresh; re-read after META_TTL (apps set both shortly after start)
    static META: RefCell<HashMap<usize, Meta>> = RefCell::new(HashMap::new());
}

/// The next refresh reads every window again (its icon is wanted at another size).
pub(crate) fn forget_meta() {
    META.with_borrow_mut(|m| m.clear());
}

/// What was read of a window: its process, when, its AppUserModelID, its icon, and how many times it has been read.
type Meta = (u32, u64, String, HICON, u8);

/// How long what was read of a window stays good, by how many times it was read: the second read comes after 4 s (apps set the id
/// and the icon shortly after they start), then they are asked again only every 30 s. Re-reading every window every 4 s on each
/// refresh was ~0.3 ms per window (a COM call and an icon round trip), about a millisecond of CPU a second with a dozen windows.
pub(crate) fn meta_ttl(reads: u8) -> u64 {
    if reads < 2 { 4000 } else { 30_000 }
}

pub(crate) unsafe fn win_meta(w: HWND) -> (String, HICON) {
    let mut pid = 0u32;
    GetWindowThreadProcessId(w, &mut pid);
    let now = now_ms();
    if let Some(v) = META.with_borrow(|m| m.get(&(w as usize)).filter(|e| e.0 == pid && now.saturating_sub(e.1) < meta_ttl(e.4)).map(|e| (e.2.clone(), e.3))) {
        return v;
    }
    let aumid = win_aumid(w);
    let v = (aumid.clone(), win_icon(w, &aumid));
    META.with_borrow_mut(|m| {
        let reads = m.get(&(w as usize)).filter(|e| e.0 == pid).map_or(0, |e| e.4.saturating_add(1));
        if m.len() > 512 {
            m.clear(); // closed windows never leave on their own
        }
        m.insert(w as usize, (pid, now, v.0.clone(), v.1, reads));
    });
    v
}

/// A minimized window that Windows left as a caption stub on the desktop (it sits at the bottom left with its restore /
/// maximize / close buttons) goes off screen, as explorer's taskbar would have done. Restoring it is unaffected.
pub(crate) unsafe fn hide_stub(w: HWND) {
    // The new host manages its own transition: never queue a cross-thread move
    // to -32000 that could execute after its next restore.
    if winrust_ui::window::supports_taskbar_restore(w) { return; }
    let mut r: RECT = zeroed();
    if !restore_pending(w) && IsIconic(w) != 0 && GetWindowRect(w, &mut r) != 0 && r.left > -30000 {
        // async: this runs on every refresh, and a busy app must not make the bar wait for it
        SetWindowPos(w, null_mut(), -32000, -32000, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
    }
}

pub(crate) fn refresh() {
    refresh_windows();
    refresh_status();
}

/// The buttons: on window events (win_event) and every few seconds as a safety net.
pub(crate) fn refresh_windows() {
    unsafe { desks_win::sync() }; // the bar's own desktops learn of new and closed windows (nothing while Explorer runs)
    refresh_buttons();
    BTNS.with_borrow(|b| b.iter().flat_map(|b| &b.wins).for_each(|&w| unsafe { hide_stub(w); fit_normal(w) }));
}

/// Everything polled once a second: battery, volume, wifi, explorer, dead tray icons.
pub(crate) fn refresh_status() {
    apps::prune_icons();
    let n = TICK.get();
    TICK.set(n + 1);
    unsafe {
        let mut p: SYSTEM_POWER_STATUS = zeroed();
        let ok = GetSystemPowerStatus(&mut p) != 0 && p.BatteryFlag & 128 == 0 && p.BatteryLifePercent <= 100;
        BAT.set(if ok { (p.BatteryLifePercent as i32, p.ACLineStatus == 1) } else { (-1, false) });
        read_volume();
        let up = !find_other("Shell_TrayWnd").is_null();
        // asked again only for a new shell window: it walks the process list
        thread_local!(static SHELL: Cell<usize> = const { Cell::new(usize::MAX) });
        let shell = windows_sys::Win32::UI::WindowsAndMessaging::GetShellWindow() as usize;
        if SHELL.replace(shell) != shell {
            SHELL_EXPLORER.store(winrust_common::settings::explorer_shell(), Relaxed);
        }
        let was = EXPLORER_UP.swap(up, Relaxed);
        if was != up {
            desks_win::explorer(up); // Windows' desktops while it runs; what the bar hid comes back if it stays
        }
        if was && !up {
            bars::all().iter().for_each(|b| place(b.hwnd)); // Explorer (started for Settings) is gone and took the reserved strips with it
            // icons that apps put into Explorer's (hidden) tray went with it: ask every app to register again, now with us.
            // The empty-tray check below misses this when some icons already reached the bar.
            announce();
        }
        // no icons yet (apps started before us, or explorer restarted): ask them to register again. Every 4 s for the first
        // minute, then once a minute: a PC with no tray apps at all should not wake every window in the session forever (#482)
        if announce_due(n) && TAPPS.with_borrow(|t| t.is_empty()) {
            announce();
        }
        if n.is_multiple_of(3) {
            read_wifi();
        }
    }
    unsafe {
        // icons of apps that died without NIM_DELETE
        TAPPS.with_borrow_mut(|t| {
            t.retain(|x| {
                let alive = IsWindow(x.hwnd) != 0;
                if !alive {
                    destroy_icon(x.icon);
                }
                alive
            })
        });
        // explorer re-raises its own Shell_TrayWnd now and then; ours must stay in front so apps keep finding it first
        SetWindowPos(HOST.get(), HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

/// Whether tick `n` of the status loop may ask the apps to register their tray icons again (when there are none).
fn announce_due(n: u32) -> bool {
    if n < 60 { n % 4 == 2 } else { n % 60 == 2 }
}

thread_local! {
    pub(crate) static WIN_DIRTY: Cell<bool> = const { Cell::new(false) }; // a window refresh is already scheduled (timer 8)
}

/// Window events (WINEVENT_OUTOFCONTEXT: delivered on the bar's thread inside GetMessageW). Instead of enumerating every
/// window twice a second, the bar looks again ~30 ms after something that can change a button happened.
pub(crate) unsafe extern "system" fn win_event(_: windows_sys::Win32::UI::Accessibility::HWINEVENTHOOK, ev: u32, w: HWND, id: i32, child: i32, _: u32, _: u32) {
    if id != 0 || child != 0 || w.is_null() {
        return; // only whole windows (not carets, cursors, parts of controls)
    }
    if ev == 0x8002 { crate::file_assist::shown(w); } // a file dialog is put away before its first frame
    if ev == 0x8001 && restore_pending(w) { cancel_pending_restore(); }
    if ev == 0x8001 || ev == 0x0017 { window_motion::forget(w); }
    if ev == 0x0003 { window_motion::foreground(w); }
    if ev == 0x0017 || ev == 0x8001 { snapshots::remove(w as isize); }
    if ev == 0x8001 || (ev == 0x8003 && IsWindowVisible(w) == 0) { sw_forget(w); } // destroyed, or hidden (an app that closes to its tray): off the Alt+Tab cards
    let bar = BAR.load(Relaxed) as HWND;
    if bar.is_null() {
        return;
    }
    // Explorer's own taskbars (shown for some seconds at sign-in, one per monitor) are no button: a show is undone at once, so the
    // taskbar over the bar is on screen for one frame, not until the next timer; the hide that follows (ours) and the rest are
    // not worth a window refresh, which is what kept this loop turning with every show and hide of them.
    if matches!(ev, 0x8000 | 0x8002 | 0x8003 | 0x8017 | 0x8018) && is_taskbar(w) {
        if matches!(ev, 0x8000 | 0x8002) {
            hide_taskbar_if_shown();
        }
        return;
    }
    let known = || BTNS.with_borrow(|b| b.iter().any(|b| b.wins.contains(&w)));
    let top = || GetAncestor(w, GA_PARENT) == GetDesktopWindow();
    let relevant = match ev {
        0x0003 => {
            host_restore_foreground(w);
            desks_win::focused(w); // the bar's own desktop gives the focus back to this window when the user returns to it
            remaximize_lost(w); // in front now: a window under the bar's strip that lost its maximized state is put right
            fs_update(bar); // EVENT_SYSTEM_FOREGROUND: the active button and fullscreen may change
            true
        }
        0x8001 => known(),           // destroyed: it can no longer be asked anything, but it may be one of ours
        0x800C => !known() && top(), // title set: a window with no title had no button yet
        _ => top() || known(),       // created, shown, hidden, cloaked, uncloaked, minimized, restored
    };
    if relevant && ev == 0x0016 { snapshots::capture(w, bar); }
    if matches!(ev, 0x0003 | 0x0017) && GetForegroundWindow() == w {
        queue_present_refresh(w);
    }
    if relevant && !WIN_DIRTY.replace(true) {
        SetTimer(bar, 8, 30, None);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_overlay_of_a_tray_app_gets_no_button() {
        use super::app_style;
        use windows_sys::Win32::UI::WindowsAndMessaging::{WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW};
        assert!(app_style(0), "an ordinary window");
        assert!(app_style(WS_EX_APPWINDOW));
        assert!(app_style(WS_EX_TOOLWINDOW | WS_EX_APPWINDOW), "a tool window that asks for a button");
        assert!(!app_style(WS_EX_TOOLWINDOW), "a plain tool window");
        assert!(!app_style(WS_EX_TOOLWINDOW | WS_EX_APPWINDOW | WS_EX_NOACTIVATE), "a full-screen layer that cannot be activated");
        assert!(app_style(WS_EX_NOACTIVATE), "no-activate alone is not a tool window: it keeps its button");
    }

    #[test]
    fn the_tray_announce_slows_down_after_a_minute() {
        use super::announce_due;
        assert!(announce_due(2) && announce_due(6) && announce_due(58) && !announce_due(3));
        assert!(!announce_due(66), "past the first minute: not every 4 s");
        assert!(announce_due(62) && announce_due(122), "once a minute");
        assert_eq!((60..300u32).filter(|&n| announce_due(n)).count(), 4);
    }

    #[test]
    fn a_windows_id_and_icon_are_read_again_once_soon_and_then_rarely() {
        assert_eq!(super::meta_ttl(0), 4000, "the first read may be too early: apps set both after they start");
        assert_eq!(super::meta_ttl(1), 4000);
        assert_eq!(super::meta_ttl(2), 30_000);
        assert_eq!(super::meta_ttl(255), 30_000);
    }

    /// Start, Edge pinned with windows 3, 1, 2 (z-order), Files pinned and not running, Notepad unpinned with windows 8 and 7.
    fn apps() -> Vec<crate::Btn> {
        let b = |pin, wins: &[usize]| crate::Btn { pin, wins: wins.iter().map(|&w| w as crate::HWND).collect(), icon: 100 as crate::HICON, app: 0 };
        vec![b(None, &[]), b(Some(0), &[3, 1, 2]), b(Some(1), &[]), b(None, &[8, 7])]
    }

    /// (app, pin, windows, icon) of each button.
    fn told(btns: &[crate::Btn]) -> Vec<(usize, Option<usize>, Vec<usize>, usize)> {
        btns.iter().map(|b| (b.app, b.pin, b.wins.iter().map(|&w| w as usize).collect(), b.icon as usize)).collect()
    }

    #[test]
    fn the_windows_of_an_app_share_its_button_unless_they_are_never_combined() {
        use super::btns_of;
        let icon = |w: crate::HWND| (w as usize + 200) as crate::HICON;
        let mut seen = Vec::new();
        // combined: the apps as they came, each knowing which it is; nothing is remembered
        assert_eq!(told(&btns_of(apps(), false, &mut seen, icon)), [(0, None, vec![], 100), (1, Some(0), vec![3, 1, 2], 100), (2, Some(1), vec![], 100), (3, None, vec![8, 7], 100)]);
        assert!(seen.is_empty());
        // never combined: a button for every window where the app's stood, with the app's pin (and its icon), or the window's own
        // icon when the app is not pinned; Start and the pin that is not running are as they were
        let split = btns_of(apps(), true, &mut seen, icon);
        let want = [(0, None, vec![], 100), (1, Some(0), vec![3], 100), (1, Some(0), vec![1], 100), (1, Some(0), vec![2], 100), (2, Some(1), vec![], 100), (3, None, vec![8], 208), (3, None, vec![7], 207)];
        assert_eq!(told(&split), want);
        // a click changes the z-order (2 comes to the front), not the buttons' order; a new window (4) stands after its app's
        let mut later = apps();
        later[1].wins = [2usize, 4, 3, 1].iter().map(|&w| w as crate::HWND).collect();
        later[3].wins.reverse();
        let split = btns_of(later, true, &mut seen, icon);
        assert_eq!(told(&split).iter().map(|b| b.2[..].to_vec()).collect::<Vec<_>>().concat(), [3, 1, 2, 4, 8, 7]);
        // a window that closed is forgotten; a single window left is the app's plain button again
        let mut fewer = apps();
        fewer[1].wins.truncate(1);
        assert_eq!(told(&btns_of(fewer, true, &mut seen, icon))[1], (1, Some(0), vec![3], 100));
        assert!(!seen.contains(&(1 as crate::HWND)) && !seen.contains(&(4 as crate::HWND)));
    }

    #[test]
    fn win_and_a_number_counts_apps_whether_their_windows_share_a_button_or_not() {
        use super::btns_of;
        let shown = |split| btns_of(apps(), split, &mut Vec::new(), |_| std::ptr::null_mut()).into_iter().skip(1).map(|b| (b.app, b.pin, b.wins)).collect::<Vec<_>>();
        for split in [false, true] {
            let at = |n| crate::nth_app(shown(split), n).map(|(pin, wins)| (pin, wins.len()));
            assert_eq!([at(0), at(1), at(2), at(3)], [Some((Some(0), 3)), Some((Some(1), 0)), Some((None, 2)), None], "never combined: {split}");
        }
    }

    fn pin(target: &str, args: &str, aumid: &str) -> crate::Pin {
        crate::Pin { lnk: Vec::new(), target: target.to_string(), args: args.to_string(), aumid: aumid.to_string(), icon: std::ptr::null_mut(), file_manager: false }
    }

    #[test]
    fn the_file_managers_one_button_takes_no_window_by_exe_or_id() {
        use super::pin_of_window;
        let rx = r"c:\program files\rust-explorer\rust-explorer.exe";
        let mut manager = pin(rx, "", "microsoft.windows.explorer");
        manager.file_manager = true;
        // its windows are matched by their class (`refresh_buttons`); a window of Explorer itself, or one with Explorer's id, is not its own
        assert_eq!(pin_of_window(std::slice::from_ref(&manager), &[rx], ""), None);
        assert_eq!(pin_of_window(std::slice::from_ref(&manager), &[r"c:\windows\explorer.exe"], "microsoft.windows.explorer"), None);
    }

    #[test]
    fn a_window_of_a_helper_finds_the_pin_of_its_app_and_an_old_pin_of_the_helper_keeps_working() {
        use super::pin_of_window;
        let (steam, helper) = (r"c:\steam\steam.exe", r"c:\steam\bin\cef\steamwebhelper.exe");
        // Steam's pin takes the window of its helper (the app's exe is asked first), and the window of Steam itself
        let pins = [pin(r"c:\other\x.exe", "", ""), pin(steam, "", "")];
        assert_eq!(pin_of_window(&pins, &[steam, helper], ""), Some(1));
        assert_eq!(pin_of_window(&pins, &[steam, steam], ""), Some(1));
        // a pin the user made of the helper before this stays the pin of the helper's windows
        let old = [pin(helper, "", "")];
        assert_eq!(pin_of_window(&old, &[steam, helper], ""), Some(0));
        // both there: the app's own wins
        let both = [pin(helper, "", ""), pin(steam, "", "")];
        assert_eq!(pin_of_window(&both, &[steam, helper], ""), Some(1));
        // a Squirrel pin (the updater with the app's name in its arguments) takes the app's windows, a Store pin the app's id
        let up = r"c:\d\update.exe";
        let sq = [pin(up, "--processStart Discord.exe", "")];
        assert_eq!(pin_of_window(&sq, &[up, r"c:\d\app-1\discord.exe"], ""), Some(0));
        let store = [pin("", "", "calc!app")];
        assert_eq!(pin_of_window(&store, &[r"c:\windows\system32\applicationframehost.exe"], "calc!app"), Some(0));
        assert_eq!(pin_of_window(&store, &[r"c:\windows\system32\applicationframehost.exe"], "other!app"), None);
        // two profiles of one browser: the window's own id tells them apart
        let two = [pin(r"c:\b\brave.exe", "", "brave.a"), pin(r"c:\b\brave.exe", "", "brave.b")];
        assert_eq!(pin_of_window(&two, &[r"c:\b\brave.exe"], "brave.b"), Some(1));
    }

    #[test]
    fn a_game_window_finds_the_pin_of_its_game_by_the_id_and_the_launchers_pin_row_sees_it() {
        use super::pin_of_window;
        let id = crate::pins::steam_pin_id(1466860);
        let (game, other) = (r"h:\lib\steamapps\common\aoe\relicardinal.exe", r"h:\lib\steamapps\common\other\other.exe");
        // the pin made from the launcher guessed another exe of the game: the window is found by the id all the same
        let pins = || [pin(other, "", &crate::pins::steam_pin_id(5)), pin(r"h:\lib\steamapps\common\aoe\launcher.exe", "", &id)];
        assert_eq!(pin_of_window(&pins(), &[game, game], &id), Some(1));
        // a game that has no pin is a loose button, though another game's pin stands there
        assert_eq!(pin_of_window(&pins()[..1], &[game, game], &id), None);
        // a window of the game that has an id of its own still belongs to the pin of its game (a pin of that id is the only one that counts)
        let native = "com.vendor.game";
        assert_eq!(pin_of_window(&pins(), &[game, game], native), None, "the window's own id alone finds nothing");
        assert_eq!(super::pin_of_window_or_game(&pins(), &[game, game], native, Some(1466860)), Some(1), "the Steam id does");
        assert_eq!(super::pin_of_window_or_game(&pins(), &[game, game], &id, None), Some(1), "a window not known as a game: as before");
        let both = [pin(other, "", native), pin(game, "", &id)];
        assert_eq!(super::pin_of_window_or_game(&both, &[game, game], native, Some(1466860)), Some(1), "the game's pin before a pin of the native id");
        assert_eq!(super::pin_of_window_or_game(&both[..1], &[game, game], native, Some(1466860)), Some(0), "no pin of the game: the old rules");
        // a pin that guessed Steam's own exe is not the pin of Steam's windows: Steam's pin is
        let steam = r"c:\steam\steam.exe";
        let guessed = [pin(steam, "", &crate::pins::steam_pin_id(730)), pin(steam, "", "")];
        assert_eq!(pin_of_window(&guessed, &[steam, steam], ""), Some(1));
        assert_eq!(pin_of_window(&guessed[..1], &[steam, steam], ""), None);
        // the launcher's "Pin to the bar" row finds the pin of a game by its address
        crate::PINS.with_borrow_mut(|p| *p = pins().into());
        // SAFETY: reads the pin list of this thread; no shortcut is opened for a game's address.
        let at = |uri: &str| unsafe { crate::pins::bar_pin_of(uri) };
        assert_eq!(at("steam://rungameid/1466860"), Some(1));
        assert_eq!(at("steam://rungameid/5"), Some(0));
        assert_eq!(at("steam://rungameid/6"), None);
        crate::PINS.with_borrow_mut(Vec::clear);
    }

    #[test]
    fn a_window_finds_the_pin_with_its_exact_app_id_before_any_pin_that_says_nothing() {
        use super::pin_of_window;
        let afh = r"c:\windows\system32\applicationframehost.exe";
        // a Store window: the Store pin, whichever stands first, and never the pin of the frame host that has no id
        let pins = [pin(afh, "", ""), pin("", "", "calc!app")];
        assert_eq!(pin_of_window(&pins, &[afh], "calc!app"), Some(1));
        assert_eq!(pin_of_window(&pins[..1], &[afh], "calc!app"), None, "a host's pin is no pin of its apps' windows");
        assert_eq!(pin_of_window(&pins[..1], &[afh], ""), Some(0), "a window with no id still takes it");
        // two browser profiles, the one that was just pinned from a shortcut first with no id: the window's own id decides
        let brave = r"c:\b\brave.exe";
        let two = [pin(brave, "", ""), pin(brave, "", "brave.b")];
        assert_eq!(pin_of_window(&two, &[brave], "brave.b"), Some(1));
        assert_eq!(pin_of_window(&two, &[brave], "brave.zzz"), Some(0), "an id no pin has: the pin that says none");
        assert_eq!(pin_of_window(&two, &[brave], ""), Some(0));
    }
}
