//! topbar: the bar window's messages (every bar's, see `bars::cur`), what a click on a bar element does, and the keyboard's
//! Win+1..9 and Tile the windows (split out of main.rs; shares its items through `super::*`).
use super::*;

/// Win+1..9: opens the n-th app's pin, or brings its window up (a second press on the only window minimizes it,
/// with several windows each press moves on to the next one, whether they share a button or have one each).
unsafe fn win_num(n: usize) {
    window_motion::stop();
    let Some((pin, wins)) = app_at(n) else { return };
    if wins.is_empty() {
        cancel_pending_restore();
        if let Some(l) = pin.and_then(|p| PINS.with_borrow(|p2| p2.get(p).map(|x| x.lnk.clone()))) {
            open(&l);
        }
        return;
    }
    let i = wins.iter().position(|&w| w == GetForegroundWindow());
    let w = i.map_or(wins[0], |i| wins[(i + 1) % wins.len()]);
    if wins.len() == 1 && i.is_some() && IsIconic(w) == 0 {
        if !window_motion::begin(w,None,false) { minimize_from_bar(w); }
    } else if IsIconic(w)==0 || !window_motion::begin(w,None,true) {
        bring(w);
    }
}

/// Puts the open, not minimized windows side by side in the work area.
pub(crate) unsafe fn tile_windows() {
    let wins: Vec<HWND> = BTNS.with_borrow(|b| b.iter().flat_map(|b| b.wins.iter().copied()).filter(|&w| IsIconic(w) == 0).collect());
    if wins.is_empty() {
        return;
    }
    let mut wa: RECT = zeroed();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut wa as *mut _ as *mut _, 0);
    for &w in &wins {
        ShowWindow(w, SW_RESTORE); // a maximized window ignores tiling
    }
    TileWindows(null_mut(), MDITILE_VERTICAL, &wa, wins.len() as u32, wins.as_ptr());
}

unsafe fn click(h: i32, left: bool, mid: bool) {
    window_motion::stop(); // a newer click supersedes an outstanding visual transition
    if h <= 0 || !left { cancel_pending_restore(); }
    match h {
        SEARCH if left => search_toggle(),
        // Task view: our own (`ui::taskview`): the windows of the desktop live, the virtual desktops in a row (#83, #120)
        TASKVIEW if left => taskview_toggle(),
        // left: the language picker; right: straight to the next one (Win+Space is explorer's, gone under rs-shell)
        LANG if left => lang_toggle(),
        LANG => next_lang(BAR.load(Relaxed) as HWND, false),
        WIFI_I if left => quick_toggle(h),
        WIFI_I => wifi_toggle(), // right click: the network list
        VOL_I | BAT_I => quick_toggle(h),
        REC_I if left => snip::stop_rec(),
        ALARM_I if left => alarms_live::toggle_panel(),
        CLOCK if left => cal_toggle(),
        CLOCK => {
            // right click: like Windows 11, a menu with the date and time and notification settings (#126)
            if let Some(a) = anchor(CLOCK) {
                menus::bar_menu("clock", a);
            }
        }
        SHOWDESK if left => show_desktop(),
        POW_R | POW_S if left => power_click(h),
        GEAR => settings_toggle(),
        MON_CPU | MON_RAM if left => load::open_perf(),
        // a lighter bar's own arrow and the icons chosen for the other monitors
        TAPP2 if left => tray2_toggle(),
        TAPP2..=-1900 if h > TAPP2 && !mid => tray2_click((h - TAPP2 - 1) as usize, left),
        TAPP..=-900 => {
            let slot = (h - TAPP) as usize;
            if slot == 0 {
                if left {
                    tray_toggle();
                } else if !mid {
                    tray_list(); // right click: which icons stand on the bar
                }
            } else if moves_icon(mid, left, GetAsyncKeyState(VK_CONTROL as i32) < 0) {
                if let Some(k) = bar_idx().get(slot - 1).and_then(|&i| TAPPS.with_borrow(|t| t.get(i).map(|x| x.key.clone()))) {
                    toggle_shown(&k); // back into the flyout
                    ui::panel::refresh(); // which has it at once when it is open
                }
            } else {
                let ti = bar_idx().get(slot - 1).and_then(|&i| TAPPS.with_borrow(|t| t.get(i).map(|x| (x.hwnd, x.uid, x.cb, x.ver))));
                forget_click();
                ti.into_iter().for_each(|ti| tray_click(ti, left));
            }
        }
        0 if left => start_toggle(),
        0 => start_menu(),
        1.. => {
            let (wins, lnk, target) = btn_at(h)
                .map(|(pin, wins, _)| {
                    let p = pin.and_then(|p| PINS.with_borrow(|p2| p2.get(p).map(|x| (x.lnk.clone(), x.target.clone()))));
                    (wins, p.as_ref().map(|p| p.0.clone()), p.map(|p| p.1).unwrap_or_default())
                })
                .unwrap_or_default();
            if wins.len() != 1 { cancel_pending_restore(); }
            match (wins.first(), left) {
                // the app runs with its window hidden in the tray (Claude, Discord, Telegram): a new start only wakes the running
                // copy, which may show nothing (Claude did not); its tray icon brings the window back, as the user's own click does
                (None, true) if let Some(ti) = tray_icon_of(&target) => tray_click(ti, true),
                // not running: launch the pinned app (a Store app may have updated since the pins were loaded)
                (None, true) => lnk.iter().for_each(|l| {
                    PINS.with_borrow_mut(|p| p.iter_mut().filter(|x| x.lnk == *l).for_each(|x| x.target = fix_msix_pin(l, &x.target).unwrap_or(std::mem::take(&mut x.target))));
                    open(l)
                }),
                (Some(&w), false) => close_window(w), // right / middle click
                // several windows of one app: pick which one (the same list the right-click menu opens with)
                // or their previews, when the settings say so (the press has closed the ones the pointer brought)
                (Some(_), true) if wins.len() > 1 && i18n::style::PREVIEW_ON_CLICK.get() => _ = preview_open(h, false, 0),
                (Some(_), true) if wins.len() > 1 => jump_list(h),
                (Some(&w), true) => {
                    // like the Windows taskbar: the active app's button minimizes it, a minimized one restores, any other raises
                    let fg = GetForegroundWindow();
                    let icon_rect=bars::cur().and_then(|b|b.ui.borrow().as_ref().and_then(|u|u.screen_rect(h)));
                    let anchor=icon_rect.map(|(l,t,r,b)|((l+r)/2,(t+b)/2));
                    if wins.contains(&fg) && IsIconic(fg) == 0 {
                        window_motion::remember_anchor(fg,icon_rect);
                        if !window_motion::begin(fg,anchor,false) { minimize_from_bar(fg); }
                    } else {
                        // The preview expands while the real window is still minimized.
                        // Only the completion callback invokes the existing restore path.
                        window_motion::remember_anchor(w,icon_rect);
                        if IsIconic(w)==0 || !window_motion::begin(w,anchor,true) { bring(w); }
                    }
                }
                _ => {}
            }
        }
        _ => {}
    }
}

#[repr(C)]
struct ShellHookInfo {
    hwnd: HWND,
    rc: RECT,
}

/// HSHELL_GETMINRECT: a window is minimizing / restoring and asks where its taskbar button is: the shrink animation
/// flies there instead of to the bottom left corner of the screen.
unsafe fn min_rect(info: *mut ShellHookInfo, _bar: HWND) {
    let w = (*info).hwnd;
    // Windows may run its own native minimize animation, including when a
    // GPU preview is unavailable. Never unconditionally target the icon.
    match i18n::style::window_motion(){
        i18n::style::WindowMotion::Center=>{
            if let Some(r)=window_motion::native_center(w){(*info).rc=r;window_motion::note("native anchor: center");return}
        }
        i18n::style::WindowMotion::Icon=>{
            if let Some(r)=window_motion::native_icon(w){(*info).rc=r;window_motion::note("native anchor: clicked icon");return}
        }
        i18n::style::WindowMotion::Off=>{
            // The custom engine is off. Use the current window frame rather
            // than advertising a long shrink towards a taskbar button.
            if let Some(r)=window_motion::native_frame(w){(*info).rc=r;window_motion::note("native anchor: window frame (Off)");return}
        }
    }
    let exe = exe_of(w);
    // the button on the bar of the window's own monitor (the others when it has none there), by the window, else by its exe
    let at = bars::monitor_of(w);
    let mut bars_in_order = bars::all();
    bars_in_order.sort_by_key(|b| b.mon.get().id != at);
    for b in bars_in_order {
        let shown = b.btns.borrow();
        let key = shown.iter().position(|x| x.wins.contains(&w)).or_else(|| shown.iter().position(|x| !exe.is_empty() && x.wins.first().is_some_and(|&y| exe_of(y) == exe)));
        drop(shown);
        // no button (yet): fly to Start
        if let Some((left, top, right, bottom)) = b.ui.borrow().as_ref().and_then(|u| u.screen_rect(key.map_or(0, |i| i as i32 + 1))) {
            (*info).rc = RECT { left, top, right, bottom };
            return;
        }
    }
}

/// A bar's window procedure: every bar's messages are handled with that bar being served (see `bars::cur`); the keyboard's
/// shortcuts, posted to the main bar, mean the bar on the monitor the pointer is on.
pub(crate) unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let on = if matches!(msg, WIN_START | ALT_SPACE | WIN_X | WIN_NUM | WIN_V | ALT_TAB) { bars::at_pointer().map_or(hwnd, |b| b.hwnd) } else { hwnd };
    bars::serving(on, || bar_proc(hwnd, msg, wp, lp))
}

unsafe fn bar_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg != 0 && msg == SH_MSG.get() {
        if wp == 5 && lp != 0 {
            min_rect(lp as *mut ShellHookInfo, hwnd); // HSHELL_GETMINRECT
            return 1;
        }
        let w = lp as HWND;
        match wp {
            0x8006 => FLASH.with_borrow_mut(|f| if !f.contains(&w) { f.push(w) }), // HSHELL_FLASH
            4 | 0x8004 | 2 => FLASH.with_borrow_mut(|f| f.retain(|&x| x != w)), // activated (HSHELL_WINDOWACTIVATED / RUDEAPPACTIVATED), destroyed
            _ => return 0,
        }
        bars::invalidate_all();
        return 0;
    }
    if msg != 0 && msg == winrust_common::deskmenu::request_msg() {
        // rust-explorer's desktop was right-clicked: the design's menu at the pointer. The desktop is waiting for a yes or a no
        // (no = it shows its own menu), so it gets it before the panel opens.
        let Some(r) = winrust_common::deskmenu::Request::decode(wp, lp) else { return 0 };
        let Some((content, a)) = menus::desk_menu(&r) else { return 0 };
        ReplyMessage(1);
        ui::panel::open(content, a);
        return 1;
    }
    if msg == WM_COPYDATA
        && let Some((tag, from, data)) = winrust_common::filemenu::copydata(wp, lp)
        && menus::is_rust_explorer(from)
    {
        // rust-explorer asks for the menu of a file (the request), or brings the items of a submenu the menu asked for. The data
        // is only valid until this returns: it is decoded first, and the sender is answered before the menu is built.
        use winrust_common::filemenu::{Request, SubReply, TAG_REQUEST, TAG_SUB};
        match tag {
            TAG_REQUEST => {
                let Some(r) = Request::decode(data) else { return 0 };
                if ui::panel::hwnd().is_null() {
                    return 0;
                }
                ReplyMessage(1);
                match menus::file_menu(&r, from) {
                    Some((content, a)) => ui::panel::open(content, a),
                    None => _ = winrust_common::filemenu::send_act(from as isize, r.session, winrust_common::filemenu::Act::Done),
                }
                return 1;
            }
            TAG_SUB => {
                if let Some(r) = SubReply::decode(data) {
                    menus::file_sub(&r);
                }
                return 1;
            }
            _ => {}
        }
    }
    if msg != 0 && msg == LEND_MSG.get() {
        if wp == winrust_common::settings::EXPLORER_STARTING {
            taskman_explorer_starting(BAR.load(Relaxed) as HWND);
        } else {
            taskman_sync(BAR.load(Relaxed) as HWND);
        }
        return 1;
    }
    if msg != 0 && msg == TB_MSG.get() {
        // also our own announce(): act only when explorer's taskbar is a new window (explorer restarted / came back)
        let t = tray()[0];
        if !t.is_null() && t != EXP_TRAY.get() {
            for b in bars::all() {
                bars::appbar_register(&b);
            }
            EXP_TRAY.set(t);
            hide_taskbar();
            for b in bars::all() {
                place(b.hwnd);
            }
        }
        return 0;
    }
    match msg {
        WM_PAINT => {
            ValidateRect(hwnd, null());
            redraw(hwnd);
        }
        WM_ERASEBKGND => return 1,
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        winrust_ui::window::WM_TASKBAR_RESTORED => host_restore_ack(lp as HWND, wp),
        WM_TIMER if wp == window_motion::TIMER => window_motion::tick(hwnd),
        WM_TIMER if wp == window_motion::RESTORE_HANDOFF_TIMER => window_motion::handoff_tick(hwnd),
        WM_TIMER if wp == RESTORE_TIMER => restore_tick(hwnd),
        WM_TIMER if wp == PRESENT_TIMER => present_tick(hwnd),
        WM_TIMER if wp == 2 => {
            KillTimer(hwnd, 2);
            let h = bars::of(hwnd).map_or(NONE, |b| b.hot.get());
            if matches!(h, MON_CPU | MON_RAM) {
                // a segment of the load capsule shows its card
                if !popup_open() && !preview_for(h) {
                    load::card_open(h);
                }
            } else if h != NONE && !popup_open() && !preview_for(h) {
                // an app button with windows shows their live previews (#92), anything else its tip
                if !preview_open(h, false, 0) {
                    hide_preview();
                    key_tip(h, tip_text(h), 0, None);
                }
            }
        }
        WM_TIMER if wp == 13 => {
            // the placing that `place_if_moved` held back: looked at again, with a new budget
            KillTimer(hwnd, 13);
            place_if_moved(hwnd);
        }
        WM_TIMER if wp == 12 => peek_tick(hwnd),
        WM_TIMER if wp == alarms_live::ALARM_TIMER => alarms_live::tick(),
        WM_TIMER if wp == PULSE_TIMER => _ = InvalidateRect(hwnd, null(), 0),
        WM_TIMER if wp == drag_hover::HOVER_TIMER => drag_hover::tick(),
        WM_TIMER if wp == wins::SW_CLIP_TIMER => { ClipCursor(null()); } // the Alt+Tab switcher lets the pointer out of a game's clip (#194)
        WM_TIMER if wp == wins::SW_BACK_TIMER => sw_back(hwnd),
        WM_TIMER if wp == 9 => preview_tick(hwnd),
        WM_TIMER if wp == 10 => reopen(hwnd),
        WM_TIMER if wp == 11 => vdesk::step(hwnd),
        WM_TIMER if wp == vdesk::CLOSE_TIMER => vdesk::close_step(hwnd),
        WM_TIMER if wp == desks_win::FOCUS_TIMER => desks_win::focus_tick(hwnd),
        WM_TIMER if wp == desks_win::EXPLORER_TIMER => desks_win::explorer_stayed(hwnd),
        WM_TIMER if wp == desks_slide::SLIDE_TIMER => desks_slide::done(hwnd),
        WM_TIMER if wp == 6 => hide_tip(hwnd), // the volume readout after a wheel turn
        WM_TIMER if wp == 3 => fs_update(hwnd),
        WM_TIMER if wp == 7 => {
            KillTimer(hwnd, 7);
            let (tid, before, next) = LANG_TRY.get();
            if GetKeyboardLayout(tid) as usize == before && !system_switcher() {
                // no explorer, so no system switcher to fall back on: ask the app's top-level window as well (some apps
                // only listen there, not on the focused child)
                PostMessageW(app_window(), WM_INPUTLANGCHANGEREQUEST, 0, next as isize);
            } else if GetKeyboardLayout(tid) as usize == before {
                let w = app_window();
                if GetForegroundWindow() != w {
                    force_fg(w); // Win+Space switches the window in front: put the app back there first
                }
                keys(&[VK_LWIN, VK_SPACE]); // the app ignored the request: the system switcher always works (with explorer)
            }
            InvalidateRect(hwnd, null(), 0); // the label shows the new language right away
        }
        pacing::FRAME => { if pacing::received(hwnd as isize) { redraw(hwnd); } }
        WIN_START => {
            ui::panel::forget_deact(); // a Win press right after Start closed (by losing the focus) must open it again
            start_toggle();
        }
        ALT_TAB => alt_tab(wp == 1),
        WIN_NUM => win_num(wp),
        WIN_X => start_menu(),
        WIN_V => {
            let (x, _, w, _) = bar_win();
            hist::show(hwnd, x + w / 2);
        }
        0x031D => hist::on_update(hwnd), // WM_CLIPBOARDUPDATE
        ALT_SPACE => {
            ui::panel::forget_deact(); // pressed right after the search closed by losing the focus: it must open again
            search_toggle();
        }
        NEXT_LANG => next_lang(hwnd, wp == 1),
        IME_MODE_CHANGED => repaint_if_changed(hwnd, false), // the language button of every bar says the new mode
        snapshots::SNAPSHOT => snapshots::take_done(),
        notify::APP_NAME => notify::names_done(),
        ALT_UP if wp == 2 => alt_close(),
        ALT_UP => alt_done(wp == 1),
        SNIP if wp == 1 && i18n::style::PRTSC_REGION.get() => snip::open(ui::snip::Kind::Shot), // PrtSc picks a region
        SNIP if wp == 1 => screenshot_notice(hwnd),
        SNIP if wp == 2 => clip_notice(hwnd),
        SNIP if wp == 4 => _ = InvalidateRect(hwnd, null(), 0), // the recording's time and dot move
        SNIP => {
            // Win+Shift+S (0): the screen is frozen as it is, an open menu or panel included (taking a picture of a menu is
            // what the tool is for); they close behind the picker when it takes the focus. Win+Shift+R (3) records the live
            // screen: what is open closes first.
            if wp == 3 {
                ui::tip::hide();
                if ui::panel::any_open() {
                    ui::panel::close_now();
                    windows_sys::Win32::Graphics::Dwm::DwmFlush();
                }
                snip::toggle_rec()
            } else {
                snip::open(ui::snip::Kind::Shot)
            }
        }
        VOLKEY => {
            if wp == 2 { toggle_mute() } else { add_volume(if wp == 0 { 4 } else { -4 }) }
            KillTimer(hwnd, 2);
            key_tip(VOL_I, vol_tip(), 0, None);
            SetTimer(hwnd, 6, 1200, None);
            InvalidateRect(hwnd, null(), 0);
        }
        WM_DROPFILES => on_drop(hwnd, wp as HDROP),
        WM_TIMER if wp == 8 => {
            // window events since the last look (win_event): one refresh for the whole burst
            KillTimer(hwnd, 8);
            WIN_DIRTY.set(false);
            hide_taskbar_if_shown();
            refresh_windows();
            repaint_if_changed(hwnd, false);
        }
        WM_TIMER => {
            hide_taskbar_if_shown();
            taskman_sync(BAR.load(Relaxed) as HWND);
            refresh_status();
            if TICK.get().is_multiple_of(5) {
                refresh_windows(); // safety net for a window event the hook did not report
            }
            fs_update(hwnd); // style switches (auto-hide, dock) take effect without a window event
            load::tick(); // the processor and memory widgets, while one is on
            island::tick(); // the Dynamic Island, while it is on: the clock, the battery, the volume
            drag_hover::arm(); // the left button down: a drag from another window may be coming over the bar (#265)
            repaint_if_changed(hwnd, true);
        }
        WM_MOUSEMOVE => {
            let Some(bar) = bars::of(hwnd) else { return DefWindowProcW(hwnd, msg, wp, lp) };
            let h = hit(&bar, (lp & 0xffff) as i16 as i32, (lp >> 16) as i16 as i32);
            // a pinned button is being dragged: it follows the pointer over the other pinned buttons (a gap or another kind of
            // button leaves it where it is)
            let dragging = BUTTON_DRAG.with_borrow_mut(|d| {
                let d = d.as_mut()?;
                let (px, py) = ((lp & 0xffff) as i16 as i32, (lp >> 16) as i16 as i32);
                if (px - d.start.0).abs() >= bar.dp(4.0) || (py - d.start.1).abs() >= bar.dp(4.0) {
                    d.moved = true;
                }
                d.at = (px, py);
                d.moved.then_some((d.pin, d.carried(vert())))
            });
            if let Some((pin, (cx, cy))) = dragging {
                // it takes the place of the button its middle is over: what is seen to cover a slot is what takes it
                let h = hit(&bar, cx, cy);
                if let Some(to) = pin_of_key(h).filter(|&to| to != pin)
                    && reorder_pins(pin, to)
                {
                    BUTTON_DRAG.with_borrow_mut(|d| d.iter_mut().for_each(|d| d.pin = to));
                }
                hide_tip(hwnd);
                InvalidateRect(hwnd, null(), 0);
                return 0;
            }
            let mut tme = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            TrackMouseEvent(&mut tme);
            let before = bar.hot.replace(h);
            if before != h {
                if before == SHOWDESK || h == SHOWDESK {
                    peek_hover(hwnd, h == SHOWDESK);
                }
                hide_tip(hwnd);
                if h != NONE {
                    let has_wins = h >= 1 && btn_at(h).is_some_and(|b| !b.1.is_empty());
                    let seg = matches!(h, MON_CPU | MON_RAM);
                    if seg {
                        load::hovered();
                    }
                    // the previews come after the mockup's .38 s, at once when others are open (`hvEnter`); the load card after .35 s
                    SetTimer(hwnd, 2, if seg { 350 } else if has_wins { 380 } else { 450 }, None);
                    if ui::panel::is_open(ui::panel::Id::Preview) {
                        if seg {
                            if !preview_for(h) && !popup_open() {
                                load::card_open(h); // the other segment's card is open: this one's takes its place at once
                            }
                        } else if has_wins {
                            if !preview_for(h) && !popup_open() && !preview_open(h, false, 0) {
                                hide_preview();
                            }
                        } else if h >= 1 {
                            hide_preview();
                        }
                    }
                    // the hint comes by itself after the mockup's .25 s; an app with windows shows previews instead
                    if !popup_open() && !has_wins && !seg {
                        key_tip(h, tip_text(h), 250, None);
                    }
                }
                InvalidateRect(hwnd, null(), 0);
            }
        }
        WM_MOUSELEAVE => {
            hide_tip(hwnd);
            peek_hover(hwnd, false);
            if let Some(b) = bars::of(hwnd) {
                b.hot.set(NONE);
            }
            InvalidateRect(hwnd, null(), 0);
        }
        WM_MOUSEWHEEL => {
            add_volume(if (wp >> 16) as i16 > 0 { 2 } else { -2 }); // wheel anywhere on the bar = volume
            press(VOL_I); // the speaker flashes so it is clear what the wheel changed
            KillTimer(hwnd, 2);
            if !popup_open() {
                key_tip(VOL_I, vol_tip(), 0, None); // and the level shows above it for a moment
                SetTimer(hwnd, 6, 1200, None);
            }
            InvalidateRect(hwnd, null(), 0);
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            let Some(bar) = bars::of(hwnd) else { return DefWindowProcW(hwnd, msg, wp, lp) };
            let (px, py) = ((lp & 0xffff) as i16 as i32, (lp >> 16) as i16 as i32);
            let h = hit(&bar, px, py);
            let (wx, wy, ..) = bar.win();
            let x = if vert() { py + wy } else { px + wx }; // screen position along the bar
            hide_tip(hwnd);
            hide_preview();
            if msg == WM_LBUTTONDOWN {
                drag_hover::own_press(); // a press that began on the bar is not a drag from outside
            }
            if h != NONE {
                press(h);
            }
            if msg == WM_LBUTTONDOWN
                && h >= 1
                && let Some(pin) = pin_of_key(h)
            {
                // held, not clicked yet: it is a click when it comes up without a drag
                let mid = bar.ui.borrow().as_ref().and_then(|u| u.layout().center_of(h)).map_or(if vert() { py } else { px }, |(cx, cy)| bar.dp(if vert() { cy } else { cx }));
                let grip = if vert() { py } else { px } - mid;
                let win = btn_at(h).and_then(|b| b.1.first().copied()).unwrap_or(null_mut());
                BUTTON_DRAG.set(Some(ButtonDrag { pin, win, start: (px, py), moved: false, hwnd, at: (px, py), grip }));
                SetCapture(hwnd);
                InvalidateRect(hwnd, null(), 0);
                return 0;
            }
            if h == NONE && msg == WM_RBUTTONDOWN {
                // right click on an empty spot
                if let Some(a) = menus::anchor_at(x) {
                    menus::bar_menu("ctx", a);
                }
            } else if h >= 1 && msg == WM_RBUTTONDOWN {
                jump_list(h);
            } else {
                click(h, msg == WM_LBUTTONDOWN, msg == WM_MBUTTONDOWN);
            }
            InvalidateRect(hwnd, null(), 0);
        }
        WM_LBUTTONUP => {
            if let Some(drag) = BUTTON_DRAG.take() {
                ReleaseCapture();
                if drag.moved {
                    save_pin_order();
                } else if let Some(bar) = bars::of(hwnd) {
                    // no drag: the click the press was holding back, if the pointer is still on the same button
                    let h = hit(&bar, (lp & 0xffff) as i16 as i32, (lp >> 16) as i16 as i32);
                    if h >= 1 && pin_of_key(h) == Some(drag.pin)
                        && (drag.win.is_null() || btn_at(h).is_some_and(|(_, wins, _)| wins.contains(&drag.win))) {
                        click(h, true, false);
                    }
                }
                InvalidateRect(hwnd, null(), 0);
            }
        }
        // the capture went elsewhere (a menu, another window): a button that was moved keeps its place
        WM_CAPTURECHANGED => {
            if BUTTON_DRAG.take().is_some_and(|d| d.moved) {
                save_pin_order();
            }
        }
        CALLBACK => {
            if wp == ABN_FULLSCREENAPP as usize {
                fs_update(hwnd);
            } else if wp == ABN_POSCHANGED as usize {
                place_if_moved(hwnd);
            }
        }
        // a monitor came, went or moved: the bars follow (the main bar's window hears of it first; the others' copies are ignored)
        WM_DISPLAYCHANGE if hwnd == BAR.load(Relaxed) as HWND => { window_motion::reset(); bars::sync(); },
        WM_DISPLAYCHANGE => {}
        // a bar's monitor changed its scale: said to the main bar by another message, so that no bar is taken down inside its own handler
        // (every monitor's scale comes as one of these when the displays start up at sign-in: one sync answers them all)
        WM_DPICHANGED => {
            if !SYNC_PENDING.replace(true) && PostMessageW(BAR.load(Relaxed) as HWND, SYNC_BARS, 0, 0) == 0 {
                SYNC_PENDING.set(false);
            }
        }
        SYNC_BARS => {
            window_motion::reset();
            SYNC_PENDING.set(false);
            bars::sync();
        }
        TILE_WINDOWS => run::ctrl_alt(wp),
        DESK_KEY => desks_win::key(wp),
        desks_wall::WALL_READY => desks_wall::ready(),
        crate::start_icon::CHANGED => bars::invalidate_all(),
        desks_wall::WALL_PICKED => desks_wall::picked(wp, lp),
        // the photo viewer offers a picture for the current desktop (`winrust_common::deskwall::offer_to_bar`): 1 = taken
        WM_COPYDATA if lp != 0 && (*(lp as *const Cds)).dw == winrust_common::deskwall::OFFER => {
            let c = &*(lp as *const Cds);
            let data = if c.p.is_null() { &[][..] } else { std::slice::from_raw_parts(c.p as *const u16, c.cb as usize / 2) };
            return desks_wall::offered(&winrust_common::deskwall::offered_path(data)) as LRESULT;
        }
        // WinRust Settings set the main background: the current desktop shows it
        WM_COPYDATA if lp != 0 && (*(lp as *const Cds)).dw == winrust_common::deskwall::MAIN => return desks_wall::to_main() as LRESULT,
        // the PC woke up (PBT_APMRESUMESUSPEND, PBT_APMRESUMEAUTOMATIC) or the clock was set: what fell due meanwhile rings
        // once if it is a few minutes late at most, and the next wake-up is set from the new time
        WM_POWERBROADCAST if hwnd == BAR.load(Relaxed) as HWND && matches!(wp, 7 | 0x12) => alarms_live::tick(),
        WM_TIMECHANGE if hwnd == BAR.load(Relaxed) as HWND => alarms_live::tick(),
        // Windows' own Settings (or our Dark style tile) switched the theme: read it again and paint everything in it
        WM_SETTINGCHANGE if i18n::style::is_color_change(lp) => {
            if i18n::style::follow_system() {
                follow_windows(); // the saved look chosen for this mode, if "Follow Windows" has a pair
                theme_changed();
            }
            return 0;
        }
        m if m == winrust_common::fg::WM_FORCE => winrust_common::fg::take_foreground(hwnd), // `fg::force` asks a window of ours this way
        WM_DESTROY if hwnd != BAR.load(Relaxed) as HWND => bars::destroyed(hwnd), // another bar's window went
        WM_DESTROY => {
            window_motion::stop();
            cancel_present_refresh();
            cancel_pending_restore();
            desks_win::bar_ends(); // closed for good: the other desktops' windows come back; a restart keeps them for the next bar
            pacing::set(hwnd as isize, false);
            bars::destroy_extra(); // the other bars, with their strips
            let mut ab: APPBARDATA = zeroed();
            ab.cbSize = size_of::<APPBARDATA>() as u32;
            ab.hWnd = hwnd;
            SHAppBarMessage(ABM_REMOVE, &mut ab);
            if let Some(b) = bars::of(hwnd) {
                let r = b.rect();
                set_work_area(RECT { left: r.0, top: r.1, right: r.2, bottom: r.3 }, b.mon.get().id); // ours: give the strip back
                DestroyWindow(b.shadow);
            }
            show_taskbar(OLD_STATE.get());
            forget_taskbar_state();
            DestroyWindow(HOST.replace(null_mut()));
            announce(); // icons go back to explorer's tray
            PostQuitMessage(0);
        }
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
}
