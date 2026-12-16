//! The window's events as `winrust-ui` hands them over (the App impl): clicks, drags, keys, the wheel, messages, the timer, closing.
use super::*;

impl App for Tm {
    fn title(&self) -> String {
        t!("Диспетчер задач", "Task Manager", ja: "タスク マネージャー", pt: "Gerenciador de Tarefas", zh: "任务管理器").into()
    }

    fn min_size(&self) -> (f32, f32) {
        (800.0, 560.0)
    }

    fn caption_height(&self) -> f32 {
        crate::draw::HEAD_H
    }

    fn start(&mut self, hwnd: isize) {
        self.hwnd = hwnd;
        self.apply_theme();
        if !self.is_demo() {
            self.tick(); // the first numbers, so that the first frame has a table
            self.m.tray_add(hwnd);
            crate::single::accept(hwnd); // a second start without administrator rights asks this one to show itself
        }
        self.refresh_tray_menu();
        // the timer needs a `Cx`: the first message gives it one
        winrust_ui::window::post(hwnd, MSG_START, 0, 0);
    }

    fn start_hidden(&self) -> bool {
        self.hidden_start
    }

    fn demo_clicks(&self) -> Vec<Id> {
        self.demo_click_ids()
    }

    fn draw(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
        self.paint(c, f);
    }

    fn click(&mut self, id: Id, b: Button, x: f32, y: f32, cx: &mut Cx) {
        if self.run.is_some() {
            self.run_click(id, b, cx);
        } else {
            self.on_click(id, b, x, y, cx);
        }
        cx.invalidate();
    }

    fn down(&mut self, id: Id, _b: Button, x: f32, y: f32, cx: &mut Cx) {
        let now = now_ms();
        if id == ID_SEARCH {
            self.search.mouse_down(x, cx.mods.shift, now);
        } else if let Some(r) = self.run.as_mut().filter(|_| id == ID_RUN_FIELD) {
            r.field.mouse_down(x, cx.mods.shift, now);
        } else if id == scroll::bar_id(ID_PROC) {
            scroll::bar_down(&mut self.proc_sc, y, now);
        } else if id == scroll::bar_id(ID_TABLE) {
            scroll::bar_down(&mut self.list.scroll, y, now);
        } else if id == scroll::bar_id(ID_SCROLL_USERS) {
            scroll::bar_down(&mut self.u_sc, y, now);
        } else if id == scroll::bar_id(ID_SCROLL_SPEED) {
            scroll::bar_down(&mut self.speed_sc, y, now);
        } else if id == scroll::bar_id(ID_SCROLL_SET) {
            scroll::bar_down(&mut self.set_sc, y, now);
        } else if id == scroll::bar_id(ID_SCROLL_INS) {
            scroll::bar_down(&mut self.ins_sc, y, now);
        } else if let Some(ColItem::Grip(k)) = col_of(ID_COLS, id) {
            self.cols.grip_down(k, x);
        }
        cx.invalidate();
    }

    fn drag(&mut self, id: Id, x: f32, y: f32, cx: &mut Cx) {
        let now = now_ms();
        if id == ID_SEARCH {
            self.search.mouse_drag(x, now);
        } else if let Some(r) = self.run.as_mut().filter(|_| id == ID_RUN_FIELD) {
            r.field.mouse_drag(x, now);
        } else if id == scroll::bar_id(ID_PROC) {
            scroll::bar_drag(&mut self.proc_sc, y, now);
        } else if id == scroll::bar_id(ID_TABLE) {
            scroll::bar_drag(&mut self.list.scroll, y, now);
        } else if id == scroll::bar_id(ID_SCROLL_USERS) {
            scroll::bar_drag(&mut self.u_sc, y, now);
        } else if id == scroll::bar_id(ID_SCROLL_SPEED) {
            scroll::bar_drag(&mut self.speed_sc, y, now);
        } else if id == scroll::bar_id(ID_SCROLL_SET) {
            scroll::bar_drag(&mut self.set_sc, y, now);
        } else if id == scroll::bar_id(ID_SCROLL_INS) {
            scroll::bar_drag(&mut self.ins_sc, y, now);
        } else if matches!(col_of(ID_COLS, id), Some(ColItem::Grip(_))) {
            self.cols.grip_drag(x);
        }
        cx.invalidate();
    }

    fn release(&mut self, id: Id, cx: &mut Cx) {
        if id == ID_SEARCH {
            self.search.mouse_up();
        } else if let Some(r) = self.run.as_mut().filter(|_| id == ID_RUN_FIELD) {
            r.field.mouse_up();
        } else if id == scroll::bar_id(ID_PROC) {
            scroll::bar_up(&mut self.proc_sc);
        } else if id == scroll::bar_id(ID_TABLE) {
            scroll::bar_up(&mut self.list.scroll);
        } else if id == scroll::bar_id(ID_SCROLL_USERS) {
            scroll::bar_up(&mut self.u_sc);
        } else if id == scroll::bar_id(ID_SCROLL_SPEED) {
            scroll::bar_up(&mut self.speed_sc);
        } else if id == scroll::bar_id(ID_SCROLL_SET) {
            scroll::bar_up(&mut self.set_sc);
        } else if id == scroll::bar_id(ID_SCROLL_INS) {
            scroll::bar_up(&mut self.ins_sc);
        } else if matches!(col_of(ID_COLS, id), Some(ColItem::Grip(_))) {
            self.cols.grip_up();
            self.keep_widths();
        }
        cx.invalidate();
    }

    fn double(&mut self, id: Id, _cx: &mut Cx) {
        if self.page == Page::Processes
            && (ID_PROW..ID_PROW + 20_000).contains(&id)
            && let Some(k) = self.rows.get((id - ID_PROW) as usize).filter(|r| r.expandable).map(|r| r.key.clone())
        {
            self.toggle_expand(&k);
        }
    }

    fn wheel(&mut self, _id: Option<Id>, _dx: f32, dy: f32, _m: Mods, cx: &mut Cx) {
        if self.run.is_some() {
            return;
        }
        let now = now_ms();
        let p = cx.pointer;
        match self.page {
            Page::Processes => scroll::wheel(&mut self.proc_sc, p, dy, ROW_H, now),
            Page::Users => scroll::wheel(&mut self.u_sc, p, dy, 56.0, now),
            Page::Boost => scroll::wheel(&mut self.speed_sc, p, dy, 60.0, now),
            Page::Settings => scroll::wheel(&mut self.set_sc, p, dy, 68.0, now),
            Page::Insights => scroll::wheel(&mut self.ins_sc, p, dy, 60.0, now),
            Page::Performance => false,
            _ => scroll::wheel(&mut self.list.scroll, p, dy, ROW_H, now),
        };
        cx.invalidate();
    }

    fn key(&mut self, vk: u32, m: Mods, cx: &mut Cx) -> bool {
        const ESC: u32 = 0x1B;
        const DEL: u32 = 0x2E;
        const F5: u32 = 0x74;
        const F: u32 = 0x46;
        const LEFT: u32 = 0x25;
        const RIGHT: u32 = 0x27;
        if self.run.is_some() {
            return self.run_key(vk, m, cx);
        }
        let now = now_ms();
        if cx.focus == Some(ID_SEARCH) && self.page_has_search() {
            match field::key(&mut self.search, cx, vk, m, now) {
                Ev::Edited => {
                    self.on_search_edited();
                    cx.invalidate();
                    return true;
                }
                Ev::Esc => {
                    if !self.search.text.is_empty() {
                        self.search.set_text("");
                        self.on_search_edited();
                    }
                    cx.invalidate();
                    return true;
                }
                Ev::Ignored => {}
                _ => {
                    cx.invalidate();
                    return true;
                }
            }
        }
        if m.ctrl && vk == F && self.page_has_search() {
            cx.focus(ID_SEARCH);
            cx.invalidate();
            return true;
        }
        let used = match vk {
            ESC => self.sel.take().is_some(),
            DEL => self.delete_key(cx),
            F5 => {
                self.tick();
                true
            }
            LEFT | RIGHT if self.page == Page::Processes => {
                if let Some((open, expandable, key)) = self.selected_row().map(|r| (r.expanded, r.expandable, r.key.clone()))
                    && expandable
                    && (vk == RIGHT) != open
                {
                    self.toggle_expand(&key);
                    true
                } else {
                    self.selected_row().is_some()
                }
            }
            _ => self.move_sel(vk),
        };
        if used {
            cx.invalidate();
        }
        used
    }

    fn text(&mut self, s: &str, cx: &mut Cx) {
        if self.run.is_some() {
            return self.run_text(s, cx);
        }
        if cx.focus == Some(ID_SEARCH) && self.page_has_search() {
            field::text(&mut self.search, s, now_ms());
            self.on_search_edited();
            cx.invalidate();
        }
    }

    fn command(&mut self, tag: u32, choice: usize, cx: &mut Cx) {
        match tag {
            TAG_ROW_MENU | TAG_MORE_MENU => {
                if let Some(&a) = self.menu_acts.get(choice) {
                    self.do_act(a, cx);
                }
            }
            TAG_END => {
                if choice == 1
                    && let Some(Ask::End(act, pids)) = self.ask.take()
                {
                    self.run_process_act(act, &pids, cx);
                }
                self.ask = None;
            }
            TAG_BOOST => {
                if choice == 1
                    && let Some(Ask::Boost(id)) = self.ask.take()
                {
                    self.run_boost(id, true);
                }
                self.ask = None;
            }
            TAG_TRAY => {
                // "keep it in the tray when the window is closed?": 0 cancel, 1 quit, 2 keep
                if choice >= 1 {
                    self.d.cfg.to_tray = choice == 2;
                    self.d.cfg.tray_asked = true;
                    self.refresh_tray_menu();
                    if choice == 2 {
                        self.hide_to_tray();
                    } else {
                        self.quitting = true;
                        cx.close_window();
                    }
                }
            }
            _ => {}
        }
        cx.invalidate();
    }

    fn message(&mut self, msg: u32, wp: usize, _lp: isize, cx: &mut Cx) {
        match msg {
            MSG_START => {
                if !self.hidden_start {
                    cx.invalidate();
                }
                cx.wake_in(if self.hidden_start { 5000 } else { 1000 });
            }
            MSG_TRAY_SHOW => {
                self.show_window(cx);
                if wp == crate::single::SHOW_STARTUP {
                    self.go_page(Page::Startup); // a second `taskmgr /0 /startup` (Settings' startup apps)
                } else if wp == crate::single::SHOW_PERFORMANCE {
                    self.go_page(Page::Performance); // a second `taskmgr /performance` (the bar's processor and memory widgets)
                }
            }
            MSG_RUN => self.run_answers(cx),
            MSG_TRAY_CMD => {
                let act = match wp {
                    1 => Act::ShowWindow,
                    2 => Act::ToggleTray,
                    3 => Act::ToggleAutostart,
                    4 => Act::ToggleEtw,
                    5 => Act::RelaunchAdmin,
                    6 => Act::Exit,
                    _ => return,
                };
                self.do_act(act, cx);
                cx.invalidate();
            }
            _ => {}
        }
    }

    fn wake(&mut self, cx: &mut Cx) {
        // a window shown from outside (not by us) is not "away" any more; one that was hidden or minimized is
        self.away = self.hidden();
        self.tick();
        if !self.away {
            cx.invalidate();
        }
        cx.wake_in(if self.away { 5000 } else { 1000 });
    }

    fn close(&mut self, cx: &mut Cx) -> bool {
        if self.quitting {
            return self.finish();
        }
        let (asked, to_tray) = (self.d.cfg.tray_asked, self.d.cfg.to_tray);
        if !asked {
            // the first close asks: keep it in the tray, or quit?
            cx.dialog(
                TAG_TRAY,
                Dialog::new(
                    t!("Диспетчер задач", "Task Manager", ja: "タスク マネージャー", pt: "Gerenciador de Tarefas", zh: "任务管理器"),
                    t!(
                        "Оставить диспетчер задач работать в трее при закрытии окна?\n\nВ трее он продолжает собирать историю и применять правила. Изменить это можно в настройках или в меню значка в трее.",
                        "Keep Task Manager running in the tray when you close the window?\n\nIn the tray it keeps collecting history and applying rules. You can change this later in Settings or in the tray icon's menu.",
                        ja: "ウィンドウを閉じたときにタスク マネージャーをトレイで動作させたままにしますか?\n\nトレイでは履歴の収集とルールの適用を続けます。この設定は後で [設定] またはトレイ アイコンのメニューで変更できます。",
                        pt: "Manter o Gerenciador de Tarefas em execução na bandeja ao fechar a janela?\n\nNa bandeja ele continua coletando o histórico e aplicando as regras. Você pode mudar isso depois em Configurações ou no menu do ícone da bandeja.",
                        zh: "关闭窗口时让任务管理器继续在托盘中运行吗？\n\n在托盘中它会继续收集历史记录并执行规则。以后可以在设置或托盘图标的菜单中更改。"
                    ),
                    &[t!("Отмена", "Cancel", ja: "キャンセル", pt: "Cancelar", zh: "取消"), t!("Выйти", "Quit", ja: "終了", pt: "Sair", zh: "退出"), t!("Оставить в трее", "Keep in tray", ja: "トレイに残す", pt: "Manter na bandeja", zh: "留在托盘")],
                ),
            );
            cx.invalidate();
            return false;
        }
        if to_tray {
            self.hide_to_tray();
            return false;
        }
        self.finish()
    }
}

impl Tm {
    /// The window really closes: the settings are written, the ETW session stopped, the icon taken away.
    fn finish(&mut self) -> bool {
        self.save_settings();
        if let Some(s) = self.d.etw.take() {
            self.m.etw_stop(s);
        }
        self.m.tray_remove();
        true
    }
}
