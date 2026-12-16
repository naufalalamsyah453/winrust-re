//! topbar: the panels about windows: the previews over an app button, Task view and the Alt+Tab switcher.
//! (split out of main.rs; shares its items through `super::*`)
//!
//! All three show windows live: each window is a hole in the panel and DWM draws its thumbnail through it
//! (`ui::live`); the previews and the switcher do not take the keyboard focus from the app under them.
use super::*;
use std::rc::Rc;
use ui::panel::{self, Id};
use ui::preview::{self, Card, PreviewPanel};
use ui::taskview::{self, Desk, DeskCard, OwnedIcon, Switch, Switcher, TaskView, WinCard};

thread_local! {
    /// The switcher's windows (z-order, the active one first) and the selected item: index `len` is the desktop's card after them
    /// when there is one (`SW_DESK`).
    static SW: RefCell<(Vec<HWND>, usize)> = const { RefCell::new((Vec::new(), 0)) };
    /// The list has the desktop's card after its one window.
    static SW_DESK: Cell<bool> = const { Cell::new(false) };
    // where the pointer was when the switcher opened: a window appearing under a still pointer gets a WM_MOUSEMOVE,
    // which must not pick the card under it (#183, #116); None once the pointer really moved
    static SW_PT: Cell<Option<(i32, i32)>> = const { Cell::new(None) };
    /// A game's cursor clip when the switcher opened, and its window: put back on close when we return to it (#194).
    static SW_CLIP: Cell<Option<(RECT, HWND)>> = const { Cell::new(None) };
    /// The monitor it is shown on (left, top, right, bottom).
    static SW_MON: Cell<(i32, i32, i32, i32)> = const { Cell::new((0, 0, 0, 0)) };
    /// The list holds the windows of one monitor only (the setting asked for it and there was another window to switch to).
    static SW_PER: Cell<bool> = const { Cell::new(false) };
    /// The app button the previews are open for, and when the pointer was last seen away from both.
    static PV_BTN: Cell<i32> = const { Cell::new(NONE) };
    static PV_AWAY: Cell<u64> = const { Cell::new(0) };
    static PV_BAR: Cell<HWND> = const { Cell::new(null_mut()) }; // the bar whose button the previews are for
    /// A window was closed from a panel: which panel (the app button, or `TASKVIEW`) lays itself out again, without it.
    static REOPEN: Cell<(i32, isize)> = const { Cell::new((NONE, 0)) };
    /// The window chosen in the switcher while the desktop was on: it is made the front one again once the others are back.
    static SW_BACK: Cell<isize> = const { Cell::new(0) };
}

/// The timer (on the bar) that keeps letting the pointer go while the switcher is up.
pub(crate) const SW_CLIP_TIMER: usize = 41; // not 14: that is `frame::PULSE_TIMER` on the same window, whose arm came first and ate this one
/// The timer (on the bar) that brings the chosen window to the front again after Show desktop has put the others back.
pub(crate) const SW_BACK_TIMER: usize = 24;

/// A clip smaller than the whole virtual desktop: a game (or another app) has confined the pointer.
unsafe fn clipped(c: &RECT) -> bool {
    c.left > GetSystemMetrics(SM_XVIRTUALSCREEN)
        || c.top > GetSystemMetrics(SM_YVIRTUALSCREEN)
        || c.right < GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN)
        || c.bottom < GetSystemMetrics(SM_YVIRTUALSCREEN) + GetSystemMetrics(SM_CYVIRTUALSCREEN)
}

pub(crate) unsafe fn cursor() -> (i32, i32) {
    let mut p: POINT = zeroed();
    GetCursorPos(&mut p);
    (p.x, p.y)
}

pub(crate) unsafe fn window_title(w: HWND) -> String {
    let mut b = [0u16; 256];
    let n = GetWindowTextW(w, b.as_mut_ptr(), 256).max(0) as usize;
    String::from_utf16_lossy(&b[..n])
}

/// The icon a window's card shows: its program's own (48 px), or the window's for the hosts that stand for many apps.
/// The caller owns the copy.
unsafe fn card_icon(w: HWND) -> HICON {
    let exe = exe_of(w);
    // generic hosts represent many unrelated applications; preserve the window's icon
    let shell = if exe.is_empty() || is_host(&exe) { null_mut() } else { item_icon(&exe, sc(48)) };
    if !shell.is_null() {
        return shell;
    }
    let own = icon_of(w);
    CopyIcon(if own.is_null() { LoadIconW(null_mut(), IDI_APPLICATION) } else { own })
}

unsafe fn win_cards(wins: &[HWND]) -> Vec<WinCard> {
    wins.iter()
        .map(|&w| {
            let iconic = IsIconic(w) != 0;
            let mut frame = ui::live::frame_of(w as isize);
            if iconic {
                let mut placement: WINDOWPLACEMENT = zeroed();
                placement.length = size_of::<WINDOWPLACEMENT>() as u32;
                if GetWindowPlacement(w, &mut placement) != 0 {
                    let r = placement.rcNormalPosition;
                    if r.right > r.left && r.bottom > r.top { frame = (r.left, r.top, r.right, r.bottom); }
                }
            }
            WinCard {
                hwnd: w as isize,
                title: window_title(w),
                icon: Rc::new(OwnedIcon(wicon(card_icon(w)))),
                frame,
                minimized: iconic || !ui::live::drawable(BAR.load(Relaxed) as HWND, w),
            }
        })
        .collect()
}

/// A click on a card: the window comes to the front (restored if it was minimized).
unsafe fn show(w: HWND) {
    crate::bring(w);
}

/// A window was closed from a panel: after a moment the panel is laid out again without it.
unsafe fn closed(key: i32, w: HWND) {
    close_window(w);
    REOPEN.set((key, w as isize));
    SetTimer(BAR.load(Relaxed) as HWND, 10, 180, None);
}

/// Timer 10: lays out again the panel a window was closed from.
pub(crate) unsafe fn reopen(bar: HWND) {
    KillTimer(bar, 10);
    let (key, skip) = REOPEN.replace((NONE, 0));
    if key == TASKVIEW && panel::is_open(Id::Task) {
        refresh_windows();
        if let Some((c, a)) = taskview_content(true, skip) {
            panel::open(c, a);
        }
    } else if key >= 1 && panel::is_open(Id::Preview) {
        refresh_windows();
        if !preview_open(key, true, skip) {
            panel::close_id(Id::Preview, false);
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// previews over an app button

/// Shows the windows of app button `btn` as live cards above it. False when it has none (the caller shows the tip).
pub(crate) unsafe fn preview_open(btn: i32, calm: bool, skip: isize) -> bool {
    let (pin, wins, bicon) = btn_at(btn).unwrap_or((None, vec![], null_mut()));
    let wins: Vec<HWND> = wins.into_iter().filter(|&w| IsWindow(w) != 0 && w as isize != skip).collect();
    if wins.is_empty() || btn <= 0 {
        return false;
    }
    let Some(a) = anchor(btn) else { return false };
    let ic = match pin {
        Some(p) => PINS.with_borrow(|pins| pins.get(p).map_or(bicon, |p| p.icon)),
        None => bicon,
    };
    let ic = if ic.is_null() { wins.first().map_or(ic, |&w| icon_of(w)) } else { ic };
    // as many cards as the screen has room for: the rest are in the jump list
    let fit = (((a.screen.0 as f32 / SCALE.get()) - 24.0 - 16.0 + 8.0) / (preview::CARD_W + 8.0)).max(1.0) as usize;
    let fg = GetForegroundWindow();
    let cards: Vec<Card> = wins
        .iter()
        .take(fit)
        .map(|&w| Card { hwnd: w as isize, title: window_title(w), src: ui::live::source_size(w as isize), minimized: IsIconic(w) != 0 || !ui::live::drawable(BAR.load(Relaxed) as HWND, w), current: w == fg })
        .collect();
    PV_BTN.set(btn);
    PV_BAR.set(bars::cur().map_or(null_mut(), |b| b.hwnd));
    PV_AWAY.set(0);
    let panel = PreviewPanel::new(cards, wicon(ic), icon_color(ic), calm, move |p| match p {
        preview::Pick::Window(w) => {
            PV_BTN.set(NONE);
            // SAFETY: handles of other programs' windows, which the system checks.
            unsafe { show(w as HWND) }
        }
        // SAFETY: as above.
        preview::Pick::Close(w) => unsafe { closed(btn, w as HWND) },
    });
    panel::open(Box::new(panel), a);
    SetTimer(BAR.load(Relaxed) as HWND, 9, 80, None);
    true
}

/// Shows a card that belongs to bar element `btn` and lives like the previews: it is there while the pointer is on the
/// element or on the card, and goes .22 s after it has left both (the load capsule's card).
pub(crate) unsafe fn hover_panel(btn: i32, content: Box<dyn panel::Content>, a: panel::Anchor) {
    PV_BTN.set(btn);
    PV_BAR.set(bars::cur().map_or(null_mut(), |b| b.hwnd));
    PV_AWAY.set(0);
    panel::open(content, a);
    SetTimer(BAR.load(Relaxed) as HWND, 9, 80, None);
}

/// The bar element the open previews (or the card) belong to.
pub(crate) fn hover_btn() -> i32 {
    PV_BTN.get()
}

/// Timer 9, while the previews are open: they go once the pointer has been away from the button and from them for 220 ms
/// (the mockup's `hvLeave`), and coming back to either keeps them.
pub(crate) unsafe fn preview_tick(bar: HWND) {
    let Some(r) = panel::rect_of(Id::Preview) else {
        KillTimer(bar, 9);
        PV_BTN.set(NONE);
        return;
    };
    let p = cursor();
    let inside = p.0 >= r.0 && p.0 < r.0 + r.2 && p.1 >= r.1 && p.1 < r.1 + r.3;
    if inside || bars::of(PV_BAR.get()).is_some_and(|b| b.hot.get() == PV_BTN.get()) {
        PV_AWAY.set(0);
    } else if PV_AWAY.get() == 0 {
        PV_AWAY.set(now_ms());
    } else if now_ms().saturating_sub(PV_AWAY.get()) >= 220 {
        hide_preview();
    }
}

pub(crate) unsafe fn hide_preview() {
    panel::close_id(Id::Preview, false);
    KillTimer(BAR.load(Relaxed) as HWND, 9);
    PV_BTN.set(NONE);
}

/// The previews are on the screen for this button.
pub(crate) fn preview_for(btn: i32) -> bool {
    panel::is_open(Id::Preview) && PV_BTN.get() == btn && bars::cur().is_some_and(|b| b.hwnd == PV_BAR.get())
}

// ---------------------------------------------------------------------------------------------------------------------
// Task view

pub(crate) unsafe fn taskview_toggle() {
    panel::toggle(Id::Task, || {
        fly::close_now();
        taskview_content(false, 0)
    });
}

/// Task view again if it is not on the screen: after a desktop of Windows' was closed, which took it away.
pub(crate) unsafe fn taskview_again() {
    if !panel::is_open(Id::Task) {
        taskview_toggle();
    }
}

thread_local! {
    /// The icons of the other desktops' windows, by window: Start shows them every time it opens, and an icon is a shell lookup.
    static DESK_ICONS: RefCell<HashMap<isize, Rc<OwnedIcon>>> = RefCell::new(HashMap::new());
}

/// The tiles of the desktops for Task view and Start: their names and wallpapers, the windows on each (`mini`, from
/// `vdesk::miniatures_on`) and every window's app icon: Start never shows a window live, and Task view draws a current desktop's
/// window as a miniature too when its tile is not whole on the screen.
pub(crate) unsafe fn desk_tiles(desks: &[vdesk::Desktop], cur: usize, mini: crate::desks::Tiles) -> Vec<Desk> {
    let mut used: Vec<isize> = Vec::new();
    let list = desks
        .iter()
        .zip(mini)
        .enumerate()
        .map(|(i, (d, wins))| {
            let icons = wins
                .iter()
                .map(|&(w, _)| {
                    (w != 0 && IsWindow(w as HWND) != 0).then(|| {
                        used.push(w);
                        // SAFETY: the window was just seen to exist; the copy belongs to the cache.
                        DESK_ICONS.with_borrow_mut(|c| Rc::clone(c.entry(w).or_insert_with(|| unsafe { Rc::new(OwnedIcon(wicon(card_icon(w as HWND)))) })))
                    })
                })
                .collect();
            Desk { name: d.name.clone(), current: i == cur, wallpaper: d.wallpaper.clone(), wins, icons, own_wall: d.own_wall }
        })
        .collect();
    DESK_ICONS.with_borrow_mut(|c| c.retain(|w, _| used.contains(w))); // the windows that have come back or closed let theirs go
    list
}

/// Task view changed what is on the desktops (a window dropped on another one, a desktop deleted): after a moment it is laid out
/// again, without the window that left.
unsafe fn relayout(skip: isize) {
    REOPEN.set((TASKVIEW, skip));
    SetTimer(BAR.load(Relaxed) as HWND, 10, 180, None);
}

unsafe fn taskview_content(calm: bool, skip: isize) -> Option<(Box<dyn panel::Content>, panel::Anchor)> {
    let a = anchor(if i18n::style::SHOW_TASKVIEW.get() { TASKVIEW } else { 0 })?;
    let (desks, cur) = vdesk::desktops();
    let mut v: Vec<HWND> = Vec::new();
    EnumWindows(Some(collect), &mut v as *mut _ as LPARAM); // z-order: the active window first
    v.retain(|&w| w as isize != skip); // (`collect` leaves out what DWM cloaks: the windows of the other desktops)
    let mut mini = vdesk::miniatures_on(&desks, cur, a.origin, a.screen);
    // Without Explorer the current desktop is the bar's own: its tile shows the same windows as the cards, the ones kept on top
    // of every desktop too.
    if !EXPLORER_UP.load(Relaxed) && let Some(current) = mini.get_mut(cur) {
        current.clear();
        for &w in v.iter().rev().filter(|&&w| IsIconic(w) == 0) {
            let (l, t, r, b) = ui::live::frame_of(w as isize);
            if let Some(m) = vdesk::on_screen((l - a.origin.0, t - a.origin.1, r - a.origin.0, b - a.origin.1), a.screen.0.max(1) as f32, a.screen.1.max(1) as f32) { current.push((w as isize, m)); }
        }
    }
    let can_add = vdesk::can_add(desks.len());
    let ids: Vec<vdesk::Id> = desks.iter().map(|d| d.id).collect(); // what each tile stands for: a list can change before a tile is clicked
    let list = desk_tiles(&desks, cur, mini);
    let tv = TaskView::new(SCALE.get(), a.screen, list, can_add, win_cards(&v), calm, move |p| {
        // SAFETY: handles of other programs' windows, which the system checks; keys go to the system.
        unsafe {
            match p {
                taskview::Pick::Window(w) => show(w as HWND),
                taskview::Pick::Close(w) => closed(TASKVIEW, w as HWND),
                taskview::Pick::Desktop(i) => vdesk::go(cur, i),
                taskview::Pick::NewDesktop => vdesk::add(),
                taskview::Pick::MoveTo(w, i) => {
                    if vdesk::move_window(w as HWND, i) {
                        relayout(w);
                    }
                }
                taskview::Pick::MoveToNew(w) => {
                    if vdesk::move_to_new(w as HWND) {
                        relayout(w);
                    }
                }
                taskview::Pick::RemoveDesktop(i) => {
                    if vdesk::own() {
                        if vdesk::remove(i) {
                            relayout(0);
                        }
                    } else {
                        // Windows' own: switched to, closed with Explorer's key, switched back; named by the tile's GUID
                        if let Some(&id) = ids.get(i) {
                            vdesk::close_windows(id);
                        }
                    }
                }
                taskview::Pick::ChooseWallpaper(i) => {
                    if let Some(id) = desks_win::with(|m| m.desks.get(i).map(|d| d.id)) {
                        desks_wall::choose(id);
                    }
                }
                taskview::Pick::MainWallpaper(i) => {
                    if let Some(id) = desks_win::with(|m| m.desks.get(i).map(|d| d.id)) {
                        desks_wall::set(id, None);
                        relayout(0);
                    }
                }
                taskview::Pick::ReorderDesktop(from, to) => {
                    if vdesk::reorder(from, to) {
                        relayout(0);
                    }
                }
                taskview::Pick::Scope | taskview::Pick::ShowDesktop => {} // the switcher's own, never sent by Task view
            }
        }
    })
    .movable(vdesk::can_move())
    .removable(true)
    .wallpapers(vdesk::own());
    // the bar's own desktops take a name typed under their tile
    let tv = if vdesk::can_move() {
        tv.on_rename(|i, name| {
            // SAFETY: the bar's own model and file.
            if unsafe { vdesk::rename(i, &name) } {
                // SAFETY: lays out the bar's own panel again.
                unsafe { relayout(0) };
            }
        })
    } else {
        tv
    };
    Some((Box::new(tv), a))
}

// ---------------------------------------------------------------------------------------------------------------------
// Alt+Tab switcher: the windows of the desktop as live cards, most recently used first (#92)

fn sw_selected() -> usize {
    SW.with_borrow(|s| s.1)
}

/// The pointer is still about where the switcher found it: a hand resting on the mouse while typing Alt+Tab nudges it a few px,
/// and that must not take the pick away from the keyboard (#389). Only a real move hands it to the pointer.
fn nudged(at: (i32, i32), now: (i32, i32), slack: i32) -> bool {
    (at.0 - now.0).abs() <= slack && (at.1 - now.1).abs() <= slack
}

/// The pointer is on card `i`: it becomes the selection, unless the pointer has not really moved yet.
fn sw_point(i: usize) {
    if !i18n::style::ALTTAB_HOVER.get() {
        return; // the settings leave the choice to the keys and to a click
    }
    // SAFETY: a plain query.
    if SW_PT.get().is_some_and(|p| nudged(p, unsafe { cursor() }, sc(10))) {
        return;
    }
    SW_PT.set(None);
    SW.with_borrow_mut(|s| {
        if i < s.0.len() + usize::from(SW_DESK.get()) {
            s.1 = i; // `len` itself is the desktop's card, when there is one
        }
    });
}

fn sw_pick(p: taskview::Pick) {
    // SAFETY: handles of other programs' windows, which the system checks; keys go to the system.
    unsafe {
        match p {
            taskview::Pick::Window(w) => {
                SW.with_borrow_mut(|s| {
                    if let Some(i) = s.0.iter().position(|&x| x as isize == w) {
                        s.1 = i;
                    }
                });
                SWITCHING.store(false, Relaxed);
                if GetAsyncKeyState(VK_MENU as i32) < 0 {
                    keys(&[0xE8]); // Alt is still down: its release must not open the menu bar of the app we switch to
                }
                alt_done(false);
            }
            taskview::Pick::ShowDesktop => {
                SW.with_borrow_mut(|s| s.1 = s.0.len());
                SWITCHING.store(false, Relaxed);
                if GetAsyncKeyState(VK_MENU as i32) < 0 {
                    keys(&[0xE8]); // as for a window: Alt's release must not open a menu bar
                }
                alt_done(false);
            }
            taskview::Pick::Close(w) => close_window(w as HWND), // the card leaves when the window is gone (`sw_forget`)
            taskview::Pick::Scope => sw_rescope(),
            _ => {}
        }
    }
}

unsafe fn open_switcher() {
    let mon = SW_MON.get();
    let wins = SW.with_borrow(|(v, _)| v.clone());
    let Some(mut a) = anchor_main(NONE) else { return };
    // the monitor it opens on (the active window's, with the per-monitor setting), wherever it is on the virtual screen
    a.origin = (mon.0, mon.1);
    a.screen = (mon.2 - mon.0, mon.3 - mon.1);
    let sw = Switch { selected: sw_selected, point: sw_point, pick: sw_pick, focus: || SW_CLIP.get().is_some() };
    let panel = Switcher::new(SCALE.get(), mon, win_cards(&wins), SW_PER.get(), sw);
    let panel = if SW_DESK.get() { panel.desktop(DeskCard { wallpaper: desk_picture() }) } else { panel };
    panel::open(Box::new(panel), a);
}

/// The picture of the desktop's card: the current desktop's wallpaper (one of the bar's own desktops has a picture of its own,
/// else the system's), as the small copy the bar keeps for Task view's tiles when it has made one. Only the wallpaper: the
/// desktop's icons belong to another program's window, which is no top-level window DWM could show live through a hole.
unsafe fn desk_picture() -> String {
    let (list, cur) = vdesk::desktops();
    list.get(cur).map(|d| desks_wall::tile_picture(&d.wallpaper)).unwrap_or_default()
}

/// The switcher's windows in their order: z-order, except while Show desktop has the windows away (`desk_on`): then the ones it
/// put away come first, the one that was in front at the head (`remembered` is front to back), so the first card is what a press
/// of Show desktop would bring back to the front. The desktop's card, when there is one, is after these.
fn sw_order(wins: &[isize], remembered: &[isize], desk_on: bool) -> Vec<isize> {
    if !desk_on {
        return wins.to_vec();
    }
    let mut v: Vec<isize> = remembered.iter().copied().filter(|w| wins.contains(w)).collect();
    v.extend(wins.iter().copied().filter(|w| !remembered.contains(w)));
    v
}

/// The list has the desktop's card: only after a lone window that is on screen, so that a quick Alt+Tab goes from it to the desktop
/// and back (a lone fullscreen game too). With more windows Alt+Tab switches between them as before, and from the desktop there is
/// nothing to go to but the windows.
fn sw_has_desk(_n_wins: usize, _on_desktop: bool) -> bool { false }

/// The item selected when the switcher opens with `n_wins` windows (index `n_wins` is the desktop's card when there is one).
/// Alt+Tab moves one on from what is in front and Shift+Alt+Tab one back, round the ring: from the first window to the second (with
/// one window, to the desktop's card); from the desktop (`on_desktop`, no window on screen) to the first window, the one that was
/// in front, or back to the last.
fn sw_start(n_wins: usize, on_desktop: bool, back: bool) -> usize {
    if on_desktop {
        return if back { n_wins.saturating_sub(1) } else { 0 };
    }
    let n = n_wins.max(1);
    if back { (n - 1) % n } else { 1 % n }
}

/// What releasing Alt on the selected item does.
#[derive(Debug, PartialEq, Eq)]
enum SwAction {
    Nothing,
    /// Switch to that window, as before.
    Show(isize),
    /// The desktop's card: what the bar's "Show desktop" button does (every window minimized, remembered for the way back).
    ShowDesktop,
    /// A window Show desktop put away, chosen while the desktop is on: the button's second press (exactly those windows come
    /// back), with that window in front.
    BringBack(isize),
}

/// The action for item `sel` of `wins` (then the desktop's card, when `desk` says the list has it). The desktop's card does nothing
/// once the desktop is on: the windows stay away rather than a second press bringing them back unasked.
fn sw_action(sel: usize, wins: &[isize], desk: bool, desk_on: bool, remembered: &[isize]) -> SwAction {
    match wins.get(sel) {
        Some(&w) if desk_on && remembered.contains(&w) => SwAction::BringBack(w),
        Some(&w) => SwAction::Show(w),
        None if desk && sel == wins.len() && !desk_on => SwAction::ShowDesktop,
        None => SwAction::Nothing,
    }
}

/// The windows listed, in the switcher's order, the monitor, whether the list is one monitor's, and whether the desktop is in
/// front (no listed window is on screen).
unsafe fn sw_list() -> (Vec<HWND>, RECT, bool, bool) {
    let (v, mon, per) = sw_windows();
    let on_desktop = v.iter().all(|&w| IsIconic(w) != 0);
    let ids: Vec<isize> = v.iter().map(|&w| w as isize).collect();
    let v = sw_order(&ids, &winrust_common::desktop::remembered(), desk_on()).into_iter().map(|w| w as HWND).collect();
    (v, mon, per, on_desktop)
}

/// The windows the switcher lists (the active one first, then the one before it) and the monitor they are shown on. With the
/// per-monitor setting on, only those of the active window's monitor, when there is another window there to switch to.
unsafe fn sw_windows() -> (Vec<HWND>, RECT, bool) {
    let mut v: Vec<HWND> = Vec::new();
    EnumWindows(Some(collect), &mut v as *mut _ as LPARAM); // z-order: the active window first, then the one before it
    let mut mon = RECT { left: 0, top: 0, right: GetSystemMetrics(SM_CXSCREEN), bottom: GetSystemMetrics(SM_CYSCREEN) };
    let mut per = false;
    if i18n::style::alttab_per_monitor() && !v.is_empty() {
        let of = |w: HWND| MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST);
        let m0 = of(v[0]);
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(m0, &mut mi) != 0 {
            let same: Vec<HWND> = v.iter().copied().filter(|&w| of(w) == m0).collect();
            if same.len() > 1 {
                v = same;
                mon = mi.rcMonitor;
                per = true;
            }
        }
    }
    (v, mon, per)
}

/// The scope button: flips the setting and lists the windows again, the chosen one staying chosen if it is still there.
unsafe fn sw_rescope() {
    i18n::style::set_alttab_per_monitor(!i18n::style::alttab_per_monitor());
    let keep = SW.with_borrow(|(v, i)| v.get(*i).copied());
    let on_card = SW.with_borrow(|(v, i)| *i == v.len());
    let (v, mon, per, on_desktop) = sw_list();
    if v.is_empty() {
        return;
    }
    // the desktop's card stays chosen too when the other list has it (a lone window there as well)
    let desk = sw_has_desk(v.len(), on_desktop);
    let at = if on_card && desk { v.len() } else { keep.and_then(|w| v.iter().position(|&x| x == w)).unwrap_or(0) };
    SW.set((v, at));
    SW_DESK.set(desk);
    SW_MON.set((mon.left, mon.top, mon.right, mon.bottom));
    SW_PER.set(per);
    open_switcher();
}

pub(crate) unsafe fn alt_tab(back: bool) {
    if !panel::is_open(Id::Switch) {
        let (v, mon, per, on_desktop) = sw_list();
        let n = v.len();
        // with no window open the desktop is all there is, already in front: nothing to switch to, so nothing opens (as before)
        if n == 0 || (n == 1 && !on_desktop) {
            return SWITCHING.store(false, Relaxed);
        }
        // the desktop peek makes every window see-through: it must not be on while the cards show them
        peek_end();
        SW.set((v, sw_start(n, on_desktop, back)));
        SW_DESK.set(sw_has_desk(n, on_desktop));
        SW_PT.set(Some(cursor()));
        SW_MON.set((mon.left, mon.top, mon.right, mon.bottom));
        SW_PER.set(per);
        // a game in mouse-look clips the pointer to a pixel at its center and re-clips it while it keeps the focus, so the
        // pointer snaps back the moment it leaves the cards. The switcher then takes the focus (as the system's does) so the
        // game lets the pointer go anywhere, and the clip is released too in case the game keeps it without the focus (#194).
        let mut c: RECT = zeroed();
        SW_CLIP.set(None);
        if GetClipCursor(&mut c) != 0 && clipped(&c) {
            SW_CLIP.set(Some((c, GetForegroundWindow())));
            ClipCursor(null());
            SetTimer(BAR.load(Relaxed) as HWND, SW_CLIP_TIMER, 10, None);
        }
        open_switcher();
    } else {
        // the ring holds the windows and the desktop's card after them, when there is one
        let desk = usize::from(SW_DESK.get());
        SW.with_borrow_mut(|(v, i)| {
            let n = v.len() + desk;
            if n > 0 { *i = if back { (*i + n - 1) % n } else { (*i + 1) % n }; }
        });
        panel::refresh();
    }
}

/// The selected card's index once the card at `removed` has gone from a list that is `len` long now: the card before it that went
/// shifts the others down by one (the selection stays on its window), and the selection never passes the last card.
fn selected_after_removal(sel: usize, removed: usize, len: usize) -> usize {
    (if removed < sel { sel - 1 } else { sel }).min(len.saturating_sub(1))
}

/// Takes `w` off the switcher once it is gone (destroyed, or hidden by an app that closes to its tray). Not before: the app may
/// refuse the close request, and then its card stays.
pub(crate) unsafe fn sw_forget(w: HWND) {
    let Some(k) = SW.with_borrow(|(v, _)| v.iter().position(|&x| x == w)) else { return };
    SW.with_borrow_mut(|(v, i)| {
        v.remove(k);
        *i = selected_after_removal(*i, k, v.len() + usize::from(SW_DESK.get())); // the desktop's card, if any, is the last one now
    });
    if SW.with_borrow(|(v, _)| v.is_empty()) {
        alt_done(true);
        SWITCHING.store(false, Relaxed);
    } else {
        open_switcher();
    }
}

/// Delete in the switcher: asks the selected window to close; its card goes when the window does.
pub(crate) unsafe fn alt_close() {
    if let Some(w) = SW.with_borrow(|(v, i)| v.get(*i).copied()) {
        close_window(w);
    }
}

/// Alt released: switch to the selected window (restored if minimized), or to the desktop. Esc: just close.
pub(crate) unsafe fn alt_done(cancel: bool) {
    panel::close_id(Id::Switch, true);
    let bar = BAR.load(Relaxed) as HWND;
    KillTimer(bar, SW_CLIP_TIMER);
    let (v, i) = SW.take();
    let ids: Vec<isize> = v.iter().map(|&w| w as isize).collect();
    let action = if cancel { SwAction::Nothing } else { sw_action(i, &ids, SW_DESK.take(), desk_on(), &winrust_common::desktop::remembered()) };
    let target = match action {
        SwAction::Show(w) | SwAction::BringBack(w) => Some(w as HWND),
        SwAction::Nothing | SwAction::ShowDesktop => None,
    };
    if action != SwAction::Nothing {
        fullscreen::alt_tab_left(target.unwrap_or(null_mut())); // another window than the fullscreen one: no settling wait (#269)
    }
    match action {
        SwAction::Show(w) => show(w as HWND),
        // the button's own path: a peek on its way ends first, then Win+D
        SwAction::ShowDesktop => show_desktop(),
        SwAction::BringBack(w) => {
            show_desktop(); // the windows it put away come back, each restored without waiting for its program
            show(w as HWND);
            // those restores land a moment later and one of them may come up over the chosen window: it is put in front again then
            SW_BACK.set(w);
            SetTimer(bar, SW_BACK_TIMER, 150, None);
        }
        SwAction::Nothing => {}
    }
    // the switcher took the focus because a game was clipping the pointer: Esc gives the focus back to that game, and the game
    // has its mouse-look clip again when we stay on it or return to it
    if let Some((c, fg)) = SW_CLIP.take() {
        if cancel {
            force_fg(fg);
        }
        if cancel || target == Some(fg) {
            ClipCursor(&c);
        }
    }
}

/// `SW_BACK_TIMER`: the window chosen from the desktop is made the front one again, unless it already is (a fullscreen game
/// handed the foreground twice can give up on fullscreen, #197).
pub(crate) unsafe fn sw_back(bar: HWND) {
    KillTimer(bar, SW_BACK_TIMER);
    let w = SW_BACK.replace(0) as HWND;
    if !w.is_null() && IsWindow(w) != 0 && GetForegroundWindow() != w {
        show(w);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nudge_does_not_pick_an_alt_tab_card() {
        assert!(nudged((500, 300), (500, 300), 10)); // the switcher appeared under a still pointer
        assert!(nudged((500, 300), (507, 296), 10)); // the hand on the mouse while typing
        assert!(!nudged((500, 300), (512, 300), 10)); // a real move: the pointer picks
        assert!(!nudged((500, 300), (500, 280), 10));
    }

    #[test]
    fn one_window_has_no_desktop_card() {
        assert!(!sw_has_desk(1, false));
        assert_eq!(sw_start(1, false, false), 0);
        assert_eq!(sw_start(1, false, true), 0);
        assert_eq!(sw_action(1, &[7], false, false, &[]), SwAction::Nothing);
    }

    #[test]
    fn two_or_more_windows_have_no_desktop_card() {
        assert!(!sw_has_desk(2, false) && !sw_has_desk(3, false));
        let wins = sw_order(&[3, 1, 2], &[], false);
        assert_eq!(wins, vec![3, 1, 2], "z-order, as before");
        assert_eq!(sw_start(3, false, false), 1, "Alt+Tab: the window before the active one");
        assert_eq!(sw_start(3, false, true), 2, "Shift+Alt+Tab: the last window, as before");
        assert_eq!(sw_start(2, false, false), 1);
        assert_eq!(sw_start(2, false, true), 1);
        assert_eq!(sw_action(3, &wins, false, false, &[]), SwAction::Nothing, "there is no card past the windows");
        assert_eq!(sw_action(0, &wins, false, false, &[]), SwAction::Show(3));
    }

    #[test]
    fn from_the_desktop_the_windows_it_put_away_come_first_the_front_one_at_the_head_and_no_desktop_card() {
        assert!(!sw_has_desk(1, true) && !sw_has_desk(3, true), "the desktop is already in front");
        // Show desktop put away 5 (in front), then 2; 9 was minimized before and is listed between them in z-order
        let wins = sw_order(&[2, 9, 5], &[5, 2], true);
        assert_eq!(wins, vec![5, 2, 9]);
        assert_eq!(sw_start(3, true, false), 0, "from the desktop Alt+Tab lands on the window that was in front");
        assert_eq!(sw_start(3, true, true), 2, "Shift+Alt+Tab: the last window");
        assert_eq!(sw_start(1, true, false), 0, "one window: Alt+Tab from the desktop goes back to it");
        assert_eq!(sw_start(1, true, true), 0);
        // a remembered window that has closed since is simply not there
        assert_eq!(sw_order(&[2, 9], &[5, 2], true), vec![2, 9]);
        // the desktop off: the old list does not reorder anything
        assert_eq!(sw_order(&[2, 9, 5], &[5, 2], false), vec![2, 9, 5]);
    }

    #[test]
    fn choosing_maps_to_show_desktop_bring_back_or_a_plain_switch() {
        let rem = [5, 2];
        assert_eq!(sw_action(0, &[5, 2, 9], false, true, &rem), SwAction::BringBack(5), "the button's second press, 5 in front");
        assert_eq!(sw_action(2, &[5, 2, 9], false, true, &rem), SwAction::Show(9), "a window minimized before: just that one");
        assert_eq!(sw_action(0, &[5], false, true, &[5]), SwAction::BringBack(5), "a lone window comes back the same way");
        assert_eq!(sw_action(1, &[5, 2, 9], false, false, &rem), SwAction::Show(2), "the desktop off: no bring-back");
        assert_eq!(sw_action(1, &[4], true, false, &[]), SwAction::ShowDesktop, "the lone window's desktop card");
        assert_eq!(sw_action(1, &[4], true, true, &[4]), SwAction::Nothing, "the desktop already on: the windows stay away");
        assert_eq!(sw_action(7, &[5, 2, 9], false, false, &rem), SwAction::Nothing, "past the last card");
    }

    #[test]
    fn closing_a_card_before_the_selected_one_keeps_the_selection_on_its_window() {
        // [A, B, C, D] with C selected: closing A leaves [B, C, D], and C is index 1
        assert_eq!(selected_after_removal(2, 0, 3), 1);
        assert_eq!(selected_after_removal(2, 1, 3), 1);
        // after the selected one: unchanged; the selected one itself: the next card takes its place, or the last one
        assert_eq!(selected_after_removal(1, 3, 3), 1);
        assert_eq!(selected_after_removal(1, 1, 3), 1);
        assert_eq!(selected_after_removal(2, 2, 2), 1);
        assert_eq!(selected_after_removal(0, 0, 0), 0);
    }
}
