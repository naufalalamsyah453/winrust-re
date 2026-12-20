//! The window: what the host asks of the `App` (the frame, the pointer, the keys, the messages of the workers) and the
//! timer.

use super::*;
use winrust_ui::{gfx::Align, widgets::{caption, look as picker_look}};

const PICKER_CAPTION: f32 = 36.0;

impl App for Settings {
    fn title(&self) -> String {
        t!("Параметры", "Settings", ja: "設定", pt: "Configurações", zh: "设置").into()
    }

    fn min_size(&self) -> (f32, f32) {
        (640.0, 460.0) // the sidebar has its own scrollbar on short windows
    }

    fn caption_height(&self) -> f32 {
        if self.wallpaper_picker.is_some() { PICKER_CAPTION } else { 56.0 }
    }

    fn draw(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
        self.win = f.size;
        if let Some(picker) = &mut self.wallpaper_picker {
            let (w, h) = f.size;
            let title = Rect::new(0.0, 0.0, w, PICKER_CAPTION);
            c.fill(title, 0.0, picker_look::MENU_SOLID);
            let right = caption::window_buttons(c, f, title);
            c.text_fit(t!("Параметры", "Settings", ja: "設定", pt: "Configurações", zh: "设置"), Rect::new(14.0, 0.0, (right-28.0).max(1.0), PICKER_CAPTION), picker_look::BODY, picker_look::T1, Align::Start);
            picker.draw(c, f, Rect::new(0.0, PICKER_CAPTION, w, (h-PICKER_CAPTION).max(0.0)));
        } else { self.paint(c, f); }
    }

    fn start(&mut self, hwnd: isize) {
        self.hwnd = hwnd;
        MAIN.store(hwnd, Relaxed);
        os().start(hwnd);
        self.enter(self.page); // the page the window opens on needs the same as one that is gone to
        if hwnd != 0 {
            post(hwnd, MSG_KICK, 0, 0);
        }
    }

    fn demo_clicks(&self) -> Vec<Id> {
        self.demo_clicks.clone()
    }

    /// The window is closing: a pairing that waits for an answer is let go, nothing is accepted.
    fn close(&mut self, cx: &mut Cx) -> bool {
        if self.wallpaper_picker.is_some() { self.finish_wallpaper_picker(WallpaperChoice::Cancel, cx); return false; }
        self.pair_abort();
        true
    }

    fn down(&mut self, id: Id, b: Button, x: f32, y: f32, cx: &mut Cx) {
        if let Some(p) = &mut self.wallpaper_picker { if b == Button::Left { p.down(id, x, cx); } return; }
        let now = anim::now_ms();
        match id {
            ID_PAIR_PIN => self.fields.pin.mouse_down(x, cx.mods.shift, now),
            _ if self.pair_shown() => {}
            ID_SEARCH => self.q.mouse_down(x, cx.mods.shift, now),
            ID_AQ => self.aq.mouse_down(x, cx.mods.shift, now),
            i if i == scroll::bar_id(ID_SCROLL) => {
                scroll::bar_down(&mut self.scroll, y, now);
            }
            i if i == scroll::bar_id(ID_SIDE_SCROLL) => {
                scroll::bar_down(&mut self.side_scroll, y, now);
            }
            i if (ID_ARR..ID_ARR + 8).contains(&i) => {
                let idx = (i - ID_ARR) as usize;
                if let (Some(bx), Some(m)) = (self.arr_box, self.mons.get(idx)) {
                    let (px, py) = crate::arr_map(&self.mons, bx).desk(x as i32, y as i32);
                    self.arr = Some(ArrDrag { idx, grab: (px - m.x, py - m.y), cur: (m.x, m.y), moved: false });
                }
            }
            i if (ID_ROW..ID_HIT).contains(&i) => {
                let (flat, part) = ((i - ID_ROW) / 32, (i - ID_ROW) % 32);
                self.down_line(flat as usize, part, x, cx);
            }
            _ => {}
        }
        cx.invalidate();
    }

    fn drag(&mut self, id: Id, x: f32, y: f32, cx: &mut Cx) {
        if let Some(p) = &mut self.wallpaper_picker { p.drag(id, x, cx); return; }
        let now = anim::now_ms();
        match id {
            ID_PAIR_PIN => self.fields.pin.mouse_drag(x, now),
            ID_SEARCH => self.q.mouse_drag(x, now),
            ID_AQ => self.aq.mouse_drag(x, now),
            i if i == scroll::bar_id(ID_SCROLL) => scroll::bar_drag(&mut self.scroll, y, now),
            i if i == scroll::bar_id(ID_SIDE_SCROLL) => scroll::bar_drag(&mut self.side_scroll, y, now),
            i if (ID_ARR..ID_ARR + 8).contains(&i) => {
                if let Some(bx) = self.arr_box {
                    let (px, py) = crate::arr_map(&self.mons, bx).desk(x as i32, y as i32);
                    let mons = &self.mons;
                    if let Some(d) = self.arr.as_mut() {
                        d.cur = (px - d.grab.0, py - d.grab.1);
                        let m = mons[d.idx];
                        d.moved |= (d.cur.0 - m.x).abs() + (d.cur.1 - m.y).abs() > 60;
                    }
                }
            }
            i if (ID_ROW..ID_HIT).contains(&i) => {
                let (flat, part) = ((i - ID_ROW) / 32, (i - ID_ROW) % 32);
                if part == P_CTL {
                    self.drag_slider(flat as usize, x, cx);
                } else {
                    self.drag_field(flat as usize, part, x, now);
                }
            }
            _ => {}
        }
        cx.invalidate();
    }

    fn release(&mut self, id: Id, cx: &mut Cx) {
        if let Some(p) = &mut self.wallpaper_picker { p.release(id); return; }
        match id {
            ID_SEARCH => self.q.mouse_up(),
            ID_AQ => self.aq.mouse_up(),
            i if i == scroll::bar_id(ID_SCROLL) => scroll::bar_up(&mut self.scroll),
            i if i == scroll::bar_id(ID_SIDE_SCROLL) => scroll::bar_up(&mut self.side_scroll),
            _ => {}
        }
        self.hold = None;
        for f in [Fid::User, Fid::Pass, Fid::Ssid, Fid::Pass2, Fid::Proxy, Fid::Pac, Fid::Try, Fid::Pin] {
            self.fields.get(f).mouse_up();
        }
        if let Some(d) = self.arr.take() {
            let mons = self.mons.clone();
            let m = mons[d.idx];
            if d.moved {
                // flush against the nearest edge of another display; Windows refuses gaps and overlaps
                let others: Vec<_> = mons.iter().enumerate().filter(|(j, _)| *j != d.idx).map(|(_, m)| *m).collect();
                let (x, y) = display::snap(d.cur.0, d.cur.1, m.w, m.h, &others);
                if (x, y) != (m.x, m.y) && !os().display_move_monitor(d.idx, x, y) {
                    self.say(t!("Windows не приняла такое расположение", "Windows did not accept that arrangement", ja: "Windows がその配置を受け付けませんでした", pt: "O Windows não aceitou essa disposição", zh: "Windows 未接受该排列"), cx);
                }
            } else {
                self.pick_value(Op::Monitor, d.idx, cx); // a click picks the display the rows below act on
            }
            self.read_page();
        }
        cx.invalidate();
    }

    fn click(&mut self, id: Id, b: Button, _x: f32, _y: f32, cx: &mut Cx) {
        if let Some(p) = &mut self.wallpaper_picker {
            let choice = p.click(id, b, cx);
            if let Some(choice) = choice { self.finish_wallpaper_picker(choice, cx); }
            self.schedule(cx);
            return;
        }
        // the pairing dialog is modal: its own buttons, and nothing under the scrim
        if self.pair_shown() {
            self.pair_click(id, cx);
            self.schedule(cx);
            return;
        }
        match id {
            ID_FIRST_SELECT => {
                if let Some(f) = self.first_select {
                    self.click_line(f, P_CTL, cx);
                }
            }
            ID_BACK => self.go_back(cx),
            ID_PROFILE => {
                self.q.set_text("");
                self.run_search();
                self.goto(PAGES - 1, true);
            }
            i if (ID_NAV..ID_NAV + PAGES as Id).contains(&i) => {
                let p = (i - ID_NAV) as usize;
                let searching = !self.q.text.trim().is_empty();
                if searching {
                    self.q.set_text("");
                    self.run_search();
                }
                if p != self.page || searching {
                    self.goto(p, p != self.page);
                }
            }
            i if i == ID_SEARCH + 1 => {
                self.q.set_text("");
                self.edited_query(cx);
                cx.focus(ID_SEARCH);
            }
            i if i == ID_AQ + 1 => {
                self.aq.set_text("");
                self.edited_apps(cx);
                cx.focus(ID_AQ);
            }
            ID_DLG_KEEP => self.end_confirm(true, cx),
            ID_DLG_REVERT => self.end_confirm(false, cx),
            ID_IDENTIFY => {
                let mons = self.mons.clone();
                os().identify(&mons);
            }
            ID_HERO => {
                let op = self.pg.groups.iter().find_map(|g| if let crate::Extra::Hero(h) = &g.extra { h.act.as_ref().map(|a| a.1) } else { None });
                if let Some(op) = op {
                    self.do_op(op, cx);
                }
            }
            i if (ID_GACT..ID_GACT + 16).contains(&i) => self.group_act((i - ID_GACT) as usize, cx),
            i if (ID_MENU_TAB..ID_MENU_TAB + 4).contains(&i) => {
                // only the picture changes: the list below is always whole
                crate::menupage::set_tab(crate::menu::Target::ALL[(i - ID_MENU_TAB) as usize]);
                self.read_page();
            }
            i if (crate::draw::ID_WU..crate::draw::ID_WU + 8).contains(&i) => self.wu_act((i - crate::draw::ID_WU) as usize, cx),
            i if (crate::draw::ID_WUCHIP..crate::draw::ID_WUCHIP + 4).contains(&i) => self.wu_chip_click((i - crate::draw::ID_WUCHIP) as usize, cx),
            ID_RD_OK => {
                self.rd = None;
                if os().restart_now() {
                    self.say(t!("Перезагрузка…", "Restarting\u{2026}"), cx);
                } else {
                    self.say(t!("Windows не разрешила перезагрузку", "Windows did not allow the restart"), cx);
                }
            }
            ID_RD_NO | ID_RD_SCRIM => self.rd = None,
            i if (ID_WALL..ID_WALL + 16).contains(&i) => {
                let n = self.pg.groups.iter().find_map(|g| if let crate::Extra::Walls(w) = &g.extra { Some(w.len()) } else { None }).unwrap_or(0);
                let k = (i - ID_WALL) as usize;
                if k >= n {
                    self.run_cmd("", "", Cmd::Wallpaper, cx);
                } else {
                    os().wallpaper_select(k, note());
                    self.read_page();
                }
            }
            i if i >= ID_HIT => {
                let n = (i - ID_HIT) as usize;
                let hit = self.found.iter().flat_map(|f| &f.hits).nth(n).cloned();
                if let Some(h) = hit {
                    self.open_hit(h.page, h.key, cx);
                }
            }
            i if i >= ID_ROW => {
                let (flat, part) = (((i - ID_ROW) / 32) as usize, (i - ID_ROW) % 32);
                if b == Button::Right {
                    self.context(flat, part);
                } else {
                    self.click_line(flat, part, cx);
                }
            }
            _ => {}
        }
        self.schedule(cx);
        cx.invalidate();
    }

    fn wheel(&mut self, _id: Option<Id>, _dx: f32, dy: f32, _m: Mods, cx: &mut Cx) {
        if let Some(p) = &mut self.wallpaper_picker { p.wheel(dy, cx); return; }
        if self.pair_shown() {
            return;
        }
        let now = anim::now_ms();
        if !scroll::wheel(&mut self.side_scroll, cx.pointer, dy, 36.0, now) {
            scroll::wheel(&mut self.scroll, cx.pointer, dy, 48.0, now);
        }
        cx.invalidate();
    }

    fn command(&mut self, tag: u32, choice: usize, cx: &mut Cx) {
        if self.wallpaper_picker.is_some() { return; }
        if tag == TAG_PICK
            && let Some(op) = self.pick.take()
        {
            self.pick_value(op, choice, cx);
        }
        self.schedule(cx);
    }

    fn key(&mut self, vk: u32, m: Mods, cx: &mut Cx) -> bool {
        if let Some(p) = &mut self.wallpaper_picker {
            let (used, choice) = p.key(vk, m, cx);
            if let Some(choice) = choice { self.finish_wallpaper_picker(choice, cx); }
            self.schedule(cx);
            return used;
        }
        const ENTER: u32 = 0x0D;
        const ESC: u32 = 0x1B;
        const UP: u32 = 0x26;
        const DOWN: u32 = 0x28;
        const LEFT: u32 = 0x25;
        const F: u32 = 0x46;
        let now = anim::now_ms();
        // the "Restart now?" dialog takes Esc; nothing else reaches the page behind it
        if self.rd.is_some() {
            if vk == ESC {
                self.rd = None;
                cx.invalidate();
            }
            return true;
        }
        // the pairing dialog takes every key: Esc, Tab round its own items, Enter on the one that has the focus, the PIN field's keys
        if self.pair_shown() {
            return self.pair_key(vk, m, cx);
        }
        // the confirmation of a display change takes Enter and Esc before anything
        if self.confirm.is_some() {
            match vk {
                ENTER => self.end_confirm(true, cx),
                ESC => self.end_confirm(false, cx),
                _ => return true,
            }
            self.schedule(cx);
            return true;
        }
        // a focused field takes its keys
        if let Some(fid) = self.focus_field(cx.focus) {
            let ev = {
                let tf = self.fields.get(fid);
                field::key(tf, cx, vk, m, now)
            };
            match ev {
                Ev::Enter => self.submit_field(fid, cx),
                Ev::Esc => {
                    if matches!(fid, Fid::Pass | Fid::User | Fid::Ssid | Fid::Pass2 | Fid::Pc) {
                        self.open = None;
                        self.field_err.clear();
                    }
                }
                Ev::Edited => self.field_err.clear(),
                _ => {}
            }
            cx.invalidate();
            return ev.used();
        }
        if cx.focus == Some(ID_SEARCH) {
            let ev = field::key(&mut self.q, cx, vk, m, now);
            match ev {
                Ev::Edited => self.edited_query(cx),
                Ev::Esc => {
                    if self.q.text.is_empty() {
                        return false;
                    }
                    self.q.set_text("");
                    self.edited_query(cx);
                }
                Ev::Enter => {
                    if let Some((p, k)) = self.first_hit() {
                        self.open_hit(p, k, cx);
                    }
                }
                _ => {}
            }
            cx.invalidate();
            return ev.used();
        }
        if cx.focus == Some(ID_AQ) {
            let ev = field::key(&mut self.aq, cx, vk, m, now);
            match ev {
                Ev::Edited => self.edited_apps(cx),
                Ev::Esc => {
                    // Esc empties the box before it does anything else
                    if self.aq.text.is_empty() {
                        return false;
                    }
                    self.aq.set_text("");
                    self.edited_apps(cx);
                }
                _ => {}
            }
            cx.invalidate();
            return ev.used();
        }
        let used = match vk {
            F if m.ctrl => {
                cx.focus(ID_SEARCH);
                true
            }
            LEFT if cx.alt => {
                self.go_back(cx);
                true
            }
            UP | DOWN if m.ctrl || cx.focus.is_none() => {
                let to = if vk == UP { self.page.saturating_sub(1) } else { (self.page + 1).min(PAGES - 1) };
                self.q.set_text("");
                self.run_search();
                self.goto(to, true);
                true
            }
            ESC if self.open.is_some() => {
                // Esc folds an unfolded line before it closes the window
                self.open = None;
                self.field_err.clear();
                true
            }
            ESC => {
                cx.close_window();
                true
            }
            _ => false,
        };
        if used {
            self.schedule(cx);
            cx.invalidate();
        }
        used
    }

    fn text(&mut self, s: &str, cx: &mut Cx) {
        if let Some(p) = &mut self.wallpaper_picker { p.text(s, cx); return; }
        let now = anim::now_ms();
        if cx.focus == Some(ID_PAIR_PIN) {
            if self.pair_shown() {
                // a PIN is up to 16 characters without spaces; typing takes away the "wrong PIN" under the field
                field::text(&mut self.fields.pin, &s.chars().filter(|c| !c.is_whitespace() && !c.is_control()).collect::<String>(), now);
                if self.fields.pin.text.chars().count() > pair::PIN_MAX {
                    let cut: String = self.fields.pin.text.chars().take(pair::PIN_MAX).collect();
                    self.fields.pin.set_text(&cut);
                }
                if let Some(d) = self.pair.as_mut() {
                    d.wrong_pin = false;
                }
            }
        } else if let Some(fid) = self.focus_field(cx.focus) {
            field::text(self.fields.get(fid), s, now);
            self.field_err.clear();
        } else if cx.focus == Some(ID_SEARCH) {
            field::text(&mut self.q, s, now);
            self.edited_query(cx);
        } else if cx.focus == Some(ID_AQ) {
            field::text(&mut self.aq, s, now);
            self.edited_apps(cx);
        }
        cx.invalidate();
    }

    fn message(&mut self, msg: u32, wp: usize, lp: isize, cx: &mut Cx) {
        match msg {
            wifi::WM_WIFI => {
                if wp as i32 == wlan_notification_acm_connection_complete && lp != 0 {
                    // SAFETY: the Wi-Fi watcher posted a `Box<(u32, String)>` for this message and nobody else takes it back.
                    let (reason, profile) = *unsafe { Box::from_raw(lp as *mut (u32, String)) };
                    // only the connection this window started: Windows also reports its own automatic ones
                    if let Some((ssid, prof, new)) = self.connecting.take_if(|c| c.1 == profile) {
                        self.give_up = None;
                        if reason != 0 {
                            if new {
                                os().wifi_forget(&prof, None); // a wrong password is not kept: the next click asks again
                            }
                            self.say(tf!("Не удалось подключиться к «{}»: {}", "Could not connect to \"{}\": {}", ja: "「{}」に接続できませんでした: {}", pt: "Não foi possível conectar a \"{}\": {}", zh: "无法连接到“{}”：{}", ssid, wifi::reason_text(reason)), cx);
                        }
                    }
                }
                if self.page == NET_PAGE {
                    self.refresh(cx);
                }
                cx.invalidate();
            }
            MSG_NOTE => {
                // SAFETY: `note()` posted a `Box<String>` for this message and nobody else takes it back.
                let m = *unsafe { Box::from_raw(lp as *mut String) };
                self.cleaning = false;
                self.syncing = false;
                self.say(m, cx);
                self.refresh(cx);
                cx.invalidate();
            }
            MSG_PAIR => self.pair_read(cx),
            MSG_REFRESH => {
                self.cleaning = false;
                if let Some(m) = os().bt_take_note() {
                    self.say(m, cx);
                }
                if let Some((id, Left::Connected)) = &self.pair_note
                    && self.pair.is_none()
                    && os().bt_state().paired.iter().any(|d| d.id == *id)
                {
                    self.pair_note = None;
                }
                self.refresh(cx);
                cx.invalidate();
            }
            _ => {}
        }
        self.schedule(cx);
    }

    fn wake(&mut self, cx: &mut Cx) {
        self.tick(anim::now_ms(), cx);
    }
}

impl Settings {
    /// What the timer of the host does at `now` (the tests give their own clock): the countdown of a display change, the Wi-Fi follow-up,
    /// the connection that gave up, the reading of the pages that change by themselves.
    pub fn tick(&mut self, now: u64, cx: &mut Cx) {
        if let Some(p) = &mut self.wallpaper_picker { p.poll(cx); }
        if let Some(d) = self.pair.as_mut() {
            let eff = d.tick(now);
            self.pair_do(eff, now, cx);
        }
        if self.tick_at.is_some_and(|t| t <= now) {
            // the countdown of an unconfirmed display change: at 0 it goes back by itself
            self.tick_at = Some(now + 1000);
            let over = self.confirm.as_mut().is_some_and(|c| {
                c.left = c.left.saturating_sub(1);
                c.since = now;
                c.left == 0
            });
            if over {
                self.end_confirm(false, cx);
            }
            cx.invalidate();
        }
        if self.follow.is_some_and(|t| t <= now) {
            self.follow = None;
            self.refresh(cx);
        }
        if self.give_up.is_some_and(|t| t <= now) {
            self.give_up = None;
            if let Some((ssid, ..)) = self.connecting.take() {
                self.say(tf!("«{}» не ответила за 30 с", "\"{}\" did not answer in 30 s", ja: "「{}」が 30 秒以内に応答しませんでした", pt: "\"{}\" não respondeu em 30 s", zh: "“{}”在 30 s 内未响应", ssid), cx);
                cx.invalidate();
            }
        }
        if self.next_refresh <= now {
            self.ticks += 1;
            let o = os();
            if self.page == NET_PAGE && self.ticks.is_multiple_of(8) {
                o.wifi_scan(); // about every 30 s; the result arrives as an event
            }
            if self.page == BT_PAGE {
                o.bt_refresh(ping());
            }
            if self.page != APPS_PAGE {
                self.refresh(cx); // the pages whose values change by themselves
            }
            self.next_refresh = now + REFRESH_MS;
        }
        self.schedule(cx);
    }
}
