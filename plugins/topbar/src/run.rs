//! topbar: run (split out of main.rs; shares its items through `super::*`).
use super::*;

/// The Windows "Run" box. `rundll32 shell32.dll,#61` cannot do it: ordinal 61 is RunFileDlg(hwnd, icon, dir, title,
/// prompt, flags) and rundll32 passes other arguments. Its own thread: the box runs a modal loop until closed.
pub(crate) fn run_dialog() {
    std::thread::spawn(|| unsafe {
        let sh = LoadLibraryW(wide("shell32.dll").as_ptr());
        if let Some(f) = GetProcAddress(sh, 61 as *const u8) {
            type RunFileDlg = unsafe extern "system" fn(HWND, HICON, *const u16, *const u16, *const u16, u32);
            std::mem::transmute::<unsafe extern "system" fn() -> isize, RunFileDlg>(f)(null_mut(), null_mut(), null(), null(), null(), 0);
        }
        FreeLibrary(sh); // LoadLibraryW counted a reference per dialog
    });
}

/// Win+R and the Start menu's "Run": rs-launcher's own Run mode when it runs (history, folder completion, the WinRust
/// look), else the bundled Run helper, then Windows if the helper is unavailable.
pub(crate) unsafe fn run_box() {
    let mut h: HWND = null_mut();
    EnumWindows(Some(find_launcher), &mut h as *mut _ as LPARAM);
    if h.is_null() {
        // Do not block the keyboard hook while starting the helper.
        static STARTING: AtomicBool = AtomicBool::new(false);
        if !STARTING.swap(true, Relaxed) {
            std::thread::spawn(|| {
                let helper = std::env::current_exe().ok().and_then(|p|
                    p.parent().map(|dir| dir.join("winrust-run.exe")));
                let child = helper.and_then(|exe|
                    winrust_common::proc::spawn_as_user(&exe, &["--run-once".into()]).ok());
                if let Some(child) = child {
                    unsafe { AllowSetForegroundWindow(child.pid()); }
                    std::thread::sleep(std::time::Duration::from_millis(400));
                } else {
                    run_dialog();
                }
                STARTING.store(false, Relaxed);
            });
        }
        return;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(h, &mut pid);
    AllowSetForegroundWindow(pid); // the card must take the keyboard, or the typing goes to the window below
    PostMessageW(h, WM_HOTKEY, 2, 0); // id 2: Run mode (1 is its Alt+Space)
}

/// Alt+Space is down (the hook swallowed it): its key repeat must not toggle the panel again.
static ALT_SPACE_HELD: AtomicBool = AtomicBool::new(false);
/// The configured tiling or terminal shortcut was taken: its key repeat must not tile or open a terminal again, and its release is swallowed too.
static TILE_KEY_DOWN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static TERM_KEY_DOWN: AtomicBool = AtomicBool::new(false);

/// What the hook's Ctrl+Alt keys ask the bar for: the `wp` of `TILE_WINDOWS`.
pub(crate) const CTRL_ALT_W: WPARAM = 0;
pub(crate) const CTRL_ALT_T: WPARAM = 1;

/// The bar's Ctrl+Alt key that `vk` is with these modifiers down, None for any other. Only with the left Alt: AltGr reaches Windows as
/// Ctrl + right Alt, and AltGr+W types "|" on a Hungarian keyboard.
fn ctrl_alt_key(vk: u32, ctrl: bool, left_alt: bool, shift: bool, win: bool) -> Option<WPARAM> {
    configured_key(vk,ctrl,left_alt,shift,win,arrange::shortcut())
}

fn configured_key(vk:u32,ctrl:bool,left_alt:bool,shift:bool,win:bool,tile:u32) -> Option<WPARAM> {
    if !ctrl || !left_alt || shift || win {
        return None;
    }
    match vk {
        0x54 => Some(CTRL_ALT_T), // T
        k if tile != 0 && k == tile => Some(CTRL_ALT_W),
        _ => None,
    }
}

/// Win+I is ours (Settings) while Explorer is not the shell: without it Windows half-opens its Settings, a black window that eats the
/// clicks (after upstream #464). Only the plain chord: Win alone with I, no Ctrl, Alt or Shift.
fn win_i_ours(explorer_up: bool, vk: u32, win: bool, ctrl: bool, alt: bool, shift: bool) -> bool {
    !explorer_up && vk == b'I' as u32 && win && !ctrl && !alt && !shift
}

/// Win+Ctrl+D or F4 was taken: its key repeat must not make or delete more desktops.
static DESK_KEY_DOWN: AtomicBool = AtomicBool::new(false);

/// The bar's own desktops' key that `vk` is with Win and Ctrl down (`DESK_KEY`'s `wp`): Left / Right go to the desktop beside,
/// with Shift the window in front comes along; D makes a desktop and goes to it, F4 deletes the current one.
fn desk_key(vk: u32, shift: bool) -> Option<WPARAM> {
    match (vk, shift) {
        (0x25, false) => Some(desks_win::KEY_LEFT),
        (0x27, false) => Some(desks_win::KEY_RIGHT),
        (0x25, true) => Some(desks_win::KEY_TAKE_LEFT),
        (0x27, true) => Some(desks_win::KEY_TAKE_RIGHT),
        (0x44, false) => Some(desks_win::KEY_NEW),
        (0x73, false) => Some(desks_win::KEY_CLOSE),
        _ => None,
    }
}

/// Keep the old terminal fallback only with the original tiling shortcut.
pub(crate) unsafe fn ctrl_alt(wp: WPARAM) {
    if wp == CTRL_ALT_T && terminal_exe().is_some() {
        // the key went to the hook, not to the window in front, so the bar may not be allowed to bring the new window up by itself
        AllowSetForegroundWindow(ASFW_ANY);
        open_terminal(None);
    } else if wp == CTRL_ALT_W || (wp == CTRL_ALT_T && arrange::shortcut() == b'W' as u32) {
        tile_windows();
    } else if wp == CTRL_ALT_T {
        say("WinRust Terminal is not installed.");
    }
}

/// Win key on its own opens our Start. Runs on its own thread so a busy bar can never stall the system keyboard.
pub(crate) unsafe extern "system" fn kb_hook(n: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if n >= 0 {
        let k = &*(l as *const KBDLLHOOKSTRUCT);
        let down0 = w == WM_KEYDOWN as usize || w == WM_SYSKEYDOWN as usize;
        // without explorer nobody handles the volume keys, and Surface's power + volume-up arrives as an injected Win+PrtSc
        // (the injected events are skipped below, so these two are taken before that check)
        if !EXPLORER_UP.load(Relaxed) {
            let vol = [(VK_VOLUME_UP, 0), (VK_VOLUME_DOWN, 1), (VK_VOLUME_MUTE, 2)].into_iter().find(|&(vk, _)| k.vkCode == vk as u32);
            if let Some((_, v)) = vol {
                if down0 {
                    PostMessageW(BAR.load(Relaxed) as HWND, VOLKEY, v, 0);
                }
                return 1;
            }
            if k.vkCode == VK_SNAPSHOT as u32 && k.flags & LLKHF_INJECTED != 0 {
                if down0 {
                    PostMessageW(BAR.load(Relaxed) as HWND, SNIP, 1, 0);
                }
                return 1;
            }
        }
        // 0xE8 means "Win was used": reshell swallows Win+E before this hook sees E, and sends the 0xE8 instead (#452). It is
        // injected, so the block below skips it
        if k.vkCode == 0xE8 && down0 {
            WIN_ALONE.store(false, Relaxed);
        }
        if k.flags & LLKHF_INJECTED == 0 {
            // Win+Shift+S is our own screenshot picker (also under Explorer); without explorer nobody opens the screen
            // capture either: PrtSc (when Windows is set to snip with it; otherwise it copies the screen by itself) does it here
            let held = |vk: u16| GetAsyncKeyState(vk as i32) < 0;
            // Keep the swallowed key until its own release even if the shortcut changes.
            let vk = k.vkCode;
            let terminal = vk == b'T' as u32;
            let tile_down = TILE_KEY_DOWN.load(Relaxed);
            if terminal || (vk != 0 && (vk == arrange::shortcut() || vk == tile_down)) {
                if !down0 {
                    if terminal && TERM_KEY_DOWN.swap(false,Relaxed) { return 1; }
                    if !terminal && vk == tile_down { TILE_KEY_DOWN.store(0,Relaxed); return 1; }
                } else if (terminal && TERM_KEY_DOWN.load(Relaxed)) || vk == tile_down {
                    return 1;
                } else if !held(VK_RMENU) && (terminal || tile_down == 0) {
                    if let Some(wp) = ctrl_alt_key(vk,held(VK_CONTROL),held(VK_LMENU),held(VK_SHIFT),held(VK_LWIN)||held(VK_RWIN)) {
                        if PostMessageW(BAR.load(Relaxed) as HWND,TILE_WINDOWS,wp,0) != 0 {
                            if terminal { TERM_KEY_DOWN.store(true,Relaxed); } else { TILE_KEY_DOWN.store(vk,Relaxed); }
                            return 1;
                        }
                    }
                }
            }
            let snip_key = !EXPLORER_UP.load(Relaxed) && k.vkCode == VK_SNAPSHOT as u32;
            let win_shift_s = k.vkCode == b'S' as u32 && down0 && (held(VK_LWIN) || held(VK_RWIN)) && held(VK_SHIFT);
            // Win+Shift+R is the screen recording: starts the picker for one, or stops the one in progress
            let win_shift_r = k.vkCode == b'R' as u32 && down0 && (held(VK_LWIN) || held(VK_RWIN)) && held(VK_SHIFT) && !held(VK_CONTROL) && !held(VK_MENU);
            if win_shift_r {
                WIN_ALONE.store(false, Relaxed);
                keybd_event(0xE8, 0, 0, 0); // a key between Win down and up, so Windows does not open its Start menu on the release
                keybd_event(0xE8, 0, KEYEVENTF_KEYUP, 0);
                PostMessageW(BAR.load(Relaxed) as HWND, SNIP, 3, 0);
                return 1;
            }
            // Esc during a screenshot's delay or a recording's countdown stops it (the disc has no window that could take keys)
            if k.vkCode == VK_ESCAPE as u32 && down0 && snip::COUNTING.load(Relaxed) {
                snip::cancel();
            }
            if snip_key || win_shift_s {
                if down0 {
                    WIN_ALONE.store(false, Relaxed);
                    if win_shift_s {
                        // a key between Win down and up, so Windows does not open its Start menu on the release
                        keybd_event(0xE8, 0, 0, 0);
                        keybd_event(0xE8, 0, KEYEVENTF_KEYUP, 0);
                    }
                    PostMessageW(BAR.load(Relaxed) as HWND, SNIP, snip_key as usize, 0); // wp 1: PrtSc, 0: Win+Shift+S
                }
                return 1;
            }
            // Win+Ctrl+Left/Right/D/F4 and Win+Ctrl+Shift+Left/Right: the bar's own desktops, while Explorer (which has these
            // keys for Windows' desktops) is not running. An arrow repeats as it is held (one desktop further each time, as
            // Windows does); D and F4 count once per press.
            if !EXPLORER_UP.load(Relaxed) && (held(VK_LWIN) || held(VK_RWIN)) && held(VK_CONTROL) && !held(VK_MENU)
                && let Some(wp) = desk_key(k.vkCode, held(VK_SHIFT))
            {
                let once = wp == desks_win::KEY_NEW || wp == desks_win::KEY_CLOSE;
                if !down0 {
                    if once {
                        DESK_KEY_DOWN.store(false, Relaxed);
                    }
                } else if !once || !DESK_KEY_DOWN.swap(true, Relaxed) {
                    WIN_ALONE.store(false, Relaxed);
                    keybd_event(0xE8, 0, 0, 0); // a key between Win down and up: no Start menu on release
                    keybd_event(0xE8, 0, KEYEVENTF_KEYUP, 0);
                    PostMessageW(BAR.load(Relaxed) as HWND, DESK_KEY, wp, 0);
                }
                return 1;
            }
            // Win+1..9: the n-th app button of the bar (Windows 11 taskbar behaviour)
            if (0x31..=0x39).contains(&k.vkCode) && (held(VK_LWIN) || held(VK_RWIN)) && !held(VK_CONTROL) && !held(VK_MENU) && !held(VK_SHIFT) {
                if down0 {
                    WIN_ALONE.store(false, Relaxed);
                    keybd_event(0xE8, 0, 0, 0); // a key between Win down and up: no Start menu on release
                    keybd_event(0xE8, 0, KEYEVENTF_KEYUP, 0);
                    PostMessageW(BAR.load(Relaxed) as HWND, WIN_NUM, k.vkCode as usize - 0x31, 0);
                }
                return 1;
            }
            // Win+Space / Win+Shift+Space: without explorer nobody switches the keyboard layout (Alt+Shift still works, the
            // system handles that one itself). Our own Start in front: the system switcher's request never reaches the elevated
            // bar (UIPI drops it), so it is done here too (#105).
            if (!system_switcher() || own_foreground()) && k.vkCode == VK_SPACE as u32 && (held(VK_LWIN) || held(VK_RWIN)) && !held(VK_CONTROL) && !held(VK_MENU) {
                if down0 {
                    WIN_ALONE.store(false, Relaxed);
                    keybd_event(0xE8, 0, 0, 0); // a key between Win down and up: no Start menu on release
                    keybd_event(0xE8, 0, KEYEVENTF_KEYUP, 0);
                    PostMessageW(BAR.load(Relaxed) as HWND, NEXT_LANG, held(VK_SHIFT) as usize, 0);
                }
                return 1;
            }
            // Win+R: always our Run box, also while Explorer runs (lent to Settings, or not replaced): its own box is the plain one
            if k.vkCode == b'R' as u32 && (held(VK_LWIN) || held(VK_RWIN)) && !held(VK_CONTROL) && !held(VK_MENU) && !held(VK_SHIFT) {
                if down0 {
                    WIN_ALONE.store(false, Relaxed);
                    keybd_event(0xE8, 0, 0, 0); // a key between Win down and up: no Start menu on release
                    keybd_event(0xE8, 0, KEYEVENTF_KEYUP, 0);
                    run_box();
                }
                return 1;
            }
            // Win+I: Settings, ours while Explorer is not the shell (see `win_i_ours`)
            if win_i_ours(EXPLORER_UP.load(Relaxed), k.vkCode, held(VK_LWIN) || held(VK_RWIN), held(VK_CONTROL), held(VK_MENU), held(VK_SHIFT)) {
                if down0 {
                    WIN_ALONE.store(false, Relaxed);
                    keybd_event(0xE8, 0, 0, 0); // a key between Win down and up: no Start menu on release
                    keybd_event(0xE8, 0, KEYEVENTF_KEYUP, 0);
                    std::thread::spawn(|| winrust_common::settings::open("ms-settings:")); // the hook must not wait for it
                }
                return 1;
            }
            // Win+V: clipboard history is Explorer's; without it, ours (#171)
            if !EXPLORER_UP.load(Relaxed) && k.vkCode == b'V' as u32 && (held(VK_LWIN) || held(VK_RWIN)) && !held(VK_CONTROL) && !held(VK_MENU) && !held(VK_SHIFT) {
                if down0 {
                    WIN_ALONE.store(false, Relaxed);
                    keybd_event(0xE8, 0, 0, 0); // a key between Win down and up: no Start menu on release
                    keybd_event(0xE8, 0, KEYEVENTF_KEYUP, 0);
                    PostMessageW(BAR.load(Relaxed) as HWND, WIN_V, 0, 0);
                }
                return 1;
            }
            // Win+X: our power-user menu (the one Start's right click opens); Explorer's needs its own taskbar, which is hidden
            if k.vkCode == b'X' as u32 && (held(VK_LWIN) || held(VK_RWIN)) && !held(VK_CONTROL) && !held(VK_MENU) && !held(VK_SHIFT) {
                if down0 {
                    WIN_ALONE.store(false, Relaxed);
                    keybd_event(0xE8, 0, 0, 0); // a key between Win down and up: no Start menu on release
                    keybd_event(0xE8, 0, KEYEVENTF_KEYUP, 0);
                    PostMessageW(BAR.load(Relaxed) as HWND, WIN_X, 0, 0);
                }
                return 1;
            }
            let down = w == WM_KEYDOWN as usize || w == WM_SYSKEYDOWN as usize;
            let bar = BAR.load(Relaxed) as HWND;
            // Alt+Space on its own (no Ctrl, Shift or Win): our search panel. The key is swallowed, so rs-launcher's own hotkey
            // (the old search card) and the window menu never see it; the switch on the advanced page turns this off.
            if k.vkCode == VK_SPACE as u32 && !down {
                ALT_SPACE_HELD.store(false, Relaxed); // Alt may come up before the space does: any release ends the hold
            }
            if k.vkCode == VK_SPACE as u32 && k.flags & LLKHF_ALTDOWN != 0 && !held(VK_CONTROL) && !held(VK_SHIFT) && !held(VK_LWIN) && !held(VK_RWIN) && alt_space() {
                if down && !ALT_SPACE_HELD.swap(true, Relaxed) { // key repeat sends more downs: only the first one counts
                    keys(&[0xE8]); // a key between Alt down and up: the program in front does not take the lone Alt as "open the menu bar"
                    PostMessageW(bar, ALT_SPACE, 0, 0);
                }
                return 1;
            }
            // Alt+Tab: our own switcher. Without explorer Windows only flips to the next window blindly, and a fullscreen
            // game often takes the focus straight back.
            if k.vkCode == VK_TAB as u32 && k.flags & LLKHF_ALTDOWN != 0 && GetAsyncKeyState(VK_CONTROL as i32) >= 0 {
                if down {
                    SWITCHING.store(true, Relaxed);
                    PostMessageW(bar, ALT_TAB, (GetAsyncKeyState(VK_SHIFT as i32) < 0) as usize, 0);
                }
                return 1;
            }
            if SWITCHING.load(Relaxed) {
                if k.vkCode == VK_ESCAPE as u32 && down {
                    SWITCHING.store(false, Relaxed);
                    PostMessageW(bar, ALT_UP, 1, 0);
                    return 1;
                }
                // the switcher owns these keys while open (they must not reach the app behind it, #92)
                if matches!(k.vkCode as u16, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_DELETE | VK_Q | VK_RETURN) {
                    if down {
                        match k.vkCode as u16 {
                            VK_LEFT | VK_UP => { PostMessageW(bar, ALT_TAB, 1, 0); }
                            VK_RIGHT | VK_DOWN => { PostMessageW(bar, ALT_TAB, 0, 0); }
                            VK_DELETE | VK_Q => { PostMessageW(bar, ALT_UP, 2, 0); } // Q closes the chosen window, as the hint says
                            _ => {
                                // Enter: switch now; the Alt release afterwards must not open the menu bar
                                SWITCHING.store(false, Relaxed);
                                PostMessageW(bar, ALT_UP, 0, 0);
                                keys(&[0xE8]);
                            }
                        }
                    }
                    return 1;
                }
                if matches!(k.vkCode as u16, VK_LMENU | VK_RMENU | VK_MENU) && !down {
                    SWITCHING.store(false, Relaxed);
                    keys(&[0xE8]); // the target app must not take the lone Alt release as "open the menu bar"
                    PostMessageW(bar, ALT_UP, 0, 0);
                }
            }
            if k.vkCode == VK_LWIN as u32 || k.vkCode == VK_RWIN as u32 {
                if down {
                    WIN_ALONE.store(true, Relaxed);
                } else if WIN_ALONE.swap(false, Relaxed) {
                    // A lone Win *release* is what opens Windows' own Start. An E8 sent from here used to be queued behind
                    // the release already being dispatched, so the shell sometimes saw no other key in time and opened its
                    // Start on top of ours. Swallow the real release and hand the shell an E8 and then a synthetic Win-up:
                    // it sees a key between down and up (so no Start), and the synthetic up still clears the Win key for
                    // everything else (our own hook skips it: injected). A Win+key chord never reaches here: the key down
                    // clears WIN_ALONE before the release.
                    let sent = win_release(k.vkCode as u16);
                    PostMessageW(BAR.load(Relaxed) as HWND, WIN_START, 0, 0);
                    if sent {
                        return 1;
                    }
                    // not sent (an elevated window in front, the secure desktop): the real release must get through,
                    // or Win stays held for everything typed after it (#308)
                }
            } else if down {
                WIN_ALONE.store(false, Relaxed); // Win+something else: a shortcut, not a Start press
            }
        }
    }
    CallNextHookEx(null_mut(), n, w, l)
}

// ---------- drawing ----------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remapped_tiling_leaves_the_old_chord_and_altgr_alone() {
        assert_eq!(configured_key(71,true,true,false,false,71),Some(CTRL_ALT_W));
        assert_eq!(configured_key(87,true,true,false,false,71),None);
        assert_eq!(configured_key(71,true,false,false,false,71),None);
        assert_eq!(configured_key(87,true,true,false,false,0),None);
        assert_eq!(configured_key(84,true,true,false,false,0),Some(CTRL_ALT_T));
    }

    #[test]
    fn ctrl_alt_t_is_the_terminal_and_ctrl_alt_w_the_tiling() {
        assert_eq!(ctrl_alt_key(0x54, true, true, false, false), Some(CTRL_ALT_T));
        assert_eq!(ctrl_alt_key(0x57, true, true, false, false), Some(CTRL_ALT_W));
        assert_eq!(ctrl_alt_key(0x52, true, true, false, false), None, "only these two keys");
    }

    #[test]
    fn win_i_is_taken_only_without_explorer_and_only_as_the_plain_chord() {
        assert!(win_i_ours(false, 0x49, true, false, false, false));
        assert!(!win_i_ours(true, 0x49, true, false, false, false), "Explorer is the shell: its own Win+I");
        assert!(!win_i_ours(false, 0x49, false, false, false, false), "I without Win");
        assert!(!win_i_ours(false, 0x49, true, true, false, false) && !win_i_ours(false, 0x49, true, false, true, false) && !win_i_ours(false, 0x49, true, false, false, true));
        assert!(!win_i_ours(false, 0x4F, true, false, false, false), "another key");
    }
    #[test]
    fn the_desktop_keys() {
        assert_eq!(desk_key(0x25, false), Some(desks_win::KEY_LEFT));
        assert_eq!(desk_key(0x27, false), Some(desks_win::KEY_RIGHT));
        assert_eq!(desk_key(0x27, true), Some(desks_win::KEY_TAKE_RIGHT), "Shift: the window in front comes along");
        assert_eq!(desk_key(0x44, false), Some(desks_win::KEY_NEW));
        assert_eq!(desk_key(0x73, false), Some(desks_win::KEY_CLOSE));
        assert_eq!(desk_key(0x44, true), None, "Win+Ctrl+Shift+D is not ours");
        assert_eq!(desk_key(0x26, false), None, "nor Up");
    }

    #[test]
    fn altgr_shift_and_win_leave_the_keys_to_the_app() {
        assert_eq!(ctrl_alt_key(0x57, true, false, false, false), None, "AltGr is Ctrl + right Alt: AltGr+W types | on a Hungarian keyboard");
        assert_eq!(ctrl_alt_key(0x54, false, true, false, false), None);
        assert_eq!(ctrl_alt_key(0x54, true, true, true, false), None);
        assert_eq!(ctrl_alt_key(0x57, true, true, false, true), None);
    }
}
