//! What the window hears: the pointer, the keys, the typed text, the menus' choices and the readers' posts.
use super::*;

impl App for View {
    fn title(&self) -> String {
        texts::app().into()
    }

    fn min_size(&self) -> (f32, f32) {
        (760.0, 480.0)
    }

    fn caption_height(&self) -> f32 {
        44.0
    }

    fn draw(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
        self.paint(c, f);
    }

    fn start(&mut self, hwnd: isize) {
        self.hwnd = hwnd;
    }

    fn message(&mut self, msg: u32, _wp: usize, _lp: isize, cx: &mut Cx) {
        if msg == WM_READ {
            self.take_reads();
            self.find_tick(cx);
            cx.invalidate();
        }
    }

    fn wake(&mut self, cx: &mut Cx) {
        self.find_tick(cx);
        if let Some(flow) = &mut self.picker {
            flow.picker.poll(cx);
            if flow.picker.loading() { cx.wake_in(50); }
        }
    }

    fn down(&mut self, id: Id, _b: Button, x: f32, y: f32, cx: &mut Cx) {
        if let Some(flow) = &mut self.picker { flow.picker.down(id, x, cx); return; }
        let (shift, now) = (cx.mods.shift, now_ms());
        if let Some(tf) = self.field_mut(id) {
            tf.mouse_down(x, shift, now);
            return;
        }
        let now = now_ms();
        if id == scroll::bar_id(ID_TREE_SC) {
            scroll::bar_down(&mut self.tree_scroll, y, now);
        } else if id == scroll::bar_id(ID_VALS_SC) {
            scroll::bar_down(&mut self.vals_scroll, y, now);
        } else if id == scroll::bar_id(dialog::ID_LIST) {
            scroll::bar_down(&mut self.dlg_scroll, y, now);
        }
    }

    fn drag(&mut self, id: Id, x: f32, y: f32, cx: &mut Cx) {
        if let Some(flow) = &mut self.picker { flow.picker.drag(id, x, cx); return; }
        let now = now_ms();
        if let Some(tf) = self.field_mut(id) {
            tf.mouse_drag(x, now);
        } else if id == scroll::bar_id(ID_TREE_SC) {
            scroll::bar_drag(&mut self.tree_scroll, y, now);
        } else if id == scroll::bar_id(ID_VALS_SC) {
            scroll::bar_drag(&mut self.vals_scroll, y, now);
        } else if id == scroll::bar_id(dialog::ID_LIST) {
            scroll::bar_drag(&mut self.dlg_scroll, y, now);
        }
    }

    fn release(&mut self, id: Id, _cx: &mut Cx) {
        if let Some(flow) = &mut self.picker { flow.picker.release(id); return; }
        if let Some(tf) = self.field_mut(id) {
            tf.mouse_up();
        }
        scroll::bar_up(&mut self.tree_scroll);
        scroll::bar_up(&mut self.vals_scroll);
        scroll::bar_up(&mut self.dlg_scroll);
    }

    fn wheel(&mut self, _id: Option<Id>, _dx: f32, dy: f32, _mods: Mods, cx: &mut Cx) {
        if let Some(flow) = &mut self.picker { flow.picker.wheel(dy, cx); return; }
        let now = now_ms();
        if self.dlg.is_some() {
            scroll::wheel(&mut self.dlg_scroll, cx.pointer, dy, 38.0, now);
            return;
        }
        let _ = scroll::wheel(&mut self.tree_scroll, cx.pointer, dy, 56.0, now) || scroll::wheel(&mut self.vals_scroll, cx.pointer, dy, 72.0, now);
    }

    fn click(&mut self, id: Id, b: Button, x: f32, y: f32, cx: &mut Cx) {
        if let Some(flow) = &mut self.picker {
            if let Some(choice) = flow.picker.click(id,b,cx) { self.picker_choice(choice,cx); }
            return;
        }
        if self.dlg.is_some() {
            return self.dlg_click(id, cx);
        }
        // a render's click that stands for a right click (the renders click with the left button)
        let right = b == Button::Right || std::mem::take(&mut self.demo_menu);
        let at = Rect::new(x, y, 0.0, 0.0);
        if (ID_ROW..ID_CHEV).contains(&id) || (ID_CHEV..ID_VAL).contains(&id) {
            let i = ((id - ID_ROW) % (ID_CHEV - ID_ROW)) as usize;
            let Some(row) = self.rows.get(i).cloned() else { return };
            if id >= ID_CHEV && !right {
                return self.toggle(&row.path);
            }
            if !row.path.eq_ignore_ascii_case(&self.key) {
                self.go(&row.path, None);
            }
            self.on_vals = false;
            cx.focus(ID_TREE);
            if right {
                self.open_menu(MENU_KEY, at, cx);
            }
            return;
        }
        if id >= ID_VAL {
            let Some(v) = self.vals.get((id - ID_VAL) as usize) else { return };
            (self.sel, self.on_vals) = (Some(v.name.clone()), true);
            cx.focus(ID_VALS);
            if right {
                self.open_menu(MENU_VAL, at, cx);
            }
            return;
        }
        if right {
            if id == ID_VALS {
                self.open_menu(MENU_NEW, at, cx);
            }
            return;
        }
        match id {
            ID_ADMIN => self.elevate(cx),
            i if (ID_MENU..ID_MENU + 3).contains(&i) => self.open_menu([MENU_FILE, MENU_EDIT, MENU_FAV][(i - ID_MENU) as usize], draw::menu_anchor(self, i), cx),
            ID_STAR => self.toggle_fav(cx),
            ID_FIND => self.open_find(cx),
            i if (ID_OPT..ID_OPT + 3).contains(&i) => {
                if let Some(f) = &mut self.find {
                    let k = (i - ID_OPT) as usize;
                    f.opts[k] = !f.opts[k];
                }
                self.find_changed();
            }
            ID_FIND_GO if self.find_running() => self.stop_find(),
            ID_FIND_GO => self.find_next(cx),
            ID_FIND_CLOSE => self.close_find(),
            ID_NEW => self.open_menu(MENU_NEW, draw::new_anchor(self), cx),
            ID_BAKS => self.dlg = Some(Dlg::Backups),
            ID_TREE => {
                self.on_vals = false;
                cx.focus(ID_TREE);
            }
            ID_VALS => cx.focus(ID_VALS),
            _ => {}
        }
    }

    fn double(&mut self, id: Id, cx: &mut Cx) {
        if self.picker.is_some() || self.dlg.is_some() {
            return;
        }
        if (ID_ROW..ID_CHEV).contains(&id) {
            if let Some(r) = self.rows.get((id - ID_ROW) as usize).cloned().filter(|r| r.has) {
                self.toggle(&r.path);
            }
        } else if id >= ID_VAL
            && let Some(n) = self.vals.get((id - ID_VAL) as usize).map(|v| v.name.clone())
        {
            self.edit(&n, cx);
        }
    }

    fn key(&mut self, vk: u32, mods: Mods, cx: &mut Cx) -> bool {
        if let Some(flow) = &mut self.picker {
            let (used, choice) = flow.picker.key(vk,mods,cx);
            if let Some(choice) = choice { self.picker_choice(choice,cx); }
            return used;
        }
        if self.dlg.is_some() {
            return self.dlg_key(vk, mods, cx);
        }
        let now = now_ms();
        let focus = cx.focus;
        // the fields first: they keep what they use
        if let Some(id) = focus.filter(|&id| id == ID_ADDR || id == ID_FIND_FIELD)
            && let Some(tf) = self.field_mut(id)
        {
            let before = tf.text.clone();
            match field::key(tf, cx, vk, mods, now) {
                Ev::Enter if id == ID_ADDR => self.submit_addr(cx),
                Ev::Enter => self.find_next(cx),
                Ev::Esc if id == ID_ADDR => {
                    let k = self.key.clone();
                    self.addr.set_text(&k);
                    self.addr_bad = false;
                    cx.focus(ID_TREE);
                }
                Ev::Esc if self.find_running() => self.stop_find(),
                Ev::Esc => self.close_find(),
                Ev::Edited if id == ID_ADDR => self.addr_bad = false,
                Ev::Edited => {
                    if self.find.as_ref().is_some_and(|f| f.tf.text != before) {
                        self.find_changed();
                    }
                }
                Ev::Ignored => {}
                _ => return true,
            }
            if !matches!(vk, 0x72 | 0x74) || mods.ctrl {
                return true;
            }
        }
        if mods.ctrl {
            match vk {
                0x46 => self.open_find(cx),
                0x43 => {
                    let t = if self.on_vals { self.sel.clone().unwrap_or_default() } else { self.key.clone() };
                    cx.set_clipboard_text(t);
                }
                0x4C => cx.focus(ID_ADDR),
                _ => return false,
            }
            return true;
        }
        match vk {
            0x72 => self.find_next(cx),
            0x74 => {
                self.refresh();
                toast(cx, texts::refreshed());
            }
            0x1B if self.find_running() => self.stop_find(),
            0x1B if self.find.is_some() => self.close_find(),
            0x0D if self.on_vals => {
                if let Some(n) = self.sel.clone() {
                    self.edit(&n, cx);
                }
            }
            0x2E => self.ask_delete(cx),
            0x71 => self.ask_rename(cx),
            0x5D | 0x79 if vk == 0x5D || mods.shift => {
                // the menu of what is chosen, at its row
                let (tag, at) = draw::chosen_anchor(self);
                self.open_menu(tag, at, cx);
            }
            0x21..=0x28 | 0x08 if focus.is_none_or(|f| f == ID_TREE || f == ID_VALS) => return self.step(vk, cx),
            _ => return false,
        }
        true
    }

    fn text(&mut self, s: &str, cx: &mut Cx) {
        if let Some(flow) = &mut self.picker { flow.picker.text(s,cx); return; }
        let now = now_ms();
        if self.dlg.is_some() {
            return self.dlg_text(s, cx);
        }
        match cx.focus {
            Some(ID_ADDR) => {
                field::text(&mut self.addr, s, now);
                self.addr_bad = false;
            }
            Some(ID_FIND_FIELD) => {
                if let Some(f) = &mut self.find {
                    field::text(&mut f.tf, s, now);
                }
                self.find_changed();
            }
            _ => {}
        }
    }

    fn command(&mut self, tag: u32, choice: usize, cx: &mut Cx) {
        if self.picker.is_some() || self.dlg.is_some() { return; }
        if tag == TAG_RESTORE {
            if let Some(f) = self.last_backup.clone() {
                self.restore(&f, cx);
            }
            return;
        }
        self.run(choice, cx);
    }

    fn close(&mut self, _cx: &mut Cx) -> bool {
        self.close_find();
        self.save_settings();
        true
    }

    fn end_session(&mut self, _cx: &mut Cx) -> bool {
        self.save_settings();
        true
    }

    fn demo_clicks(&self) -> Vec<Id> {
        self.clicks.clone()
    }
}
