//! The launcher as a panel: what it draws, where the pointer and the keys go, and what a click does.
use super::*;

impl Content for StartPanel {
    fn id(&self) -> Id {
        Id::Start
    }

    /// The veil: `rgba(5,7,12,.56)` over the screen blurred 32 and saturated 1.25 (denser on the light style: `--veilA`). The
    /// cards on it have no glass of their own: what is under them is blurred already.
    fn look(&self) -> Look {
        if self.compact {
            return Look::dense(12.0, Shadow { dy: 12.0, blur: 36.0, color: Rgba::css(0, 0, 0, 0.44) });
        }
        Look {
            radius: 0.0,
            tint: Rgba::css(5, 7, 12, if style::light() { 0.84 } else { 0.56 }),
            blur: 32.0,
            saturate: 1.25,
            ring_out: Rgba::TRANSPARENT,
            ring_in: Rgba::TRANSPARENT,
            top_light: Rgba::TRANSPARENT,
            shadow: Shadow { dy: 0.0, blur: 0.0, color: Rgba::TRANSPARENT },
            scrim: None,
        }
    }

    /// The whole screen: the bar stays above it (and takes its own clicks), the launcher keeps to the rest.
    fn place(&self) -> Place {
        if self.compact { Place { along: Along::Center, gap: 10.0 } } else { Place { along: Along::Fill, gap: 0.0 } }
    }

    fn fit(&mut self, screen: (f32, f32)) {
        self.screen = if self.compact {
            let available = if self.side == Side::Bottom { (screen.0, screen.1 - self.bar) } else { (screen.0 - self.bar, screen.1) };
            ((available.0 - 24.0).clamp(1.0, 720.0), (available.1 - 24.0).clamp(1.0, 760.0))
        } else {
            screen
        };
        self.relay();
        self.fill();
        if let Some(slot) = self.folder {
            if let Some((b, cols, _)) = self.folder_box(slot) {
                self.folder_scroll = self.folder_scroll.clamp(0.0, self.folder_scroll_max(slot, b, cols));
            }
        }
        if self.searching() {
            // the list's window is this screen's now: what the keys are on (a preview's `sel`) stays in it
            self.lay_list();
            self.reveal_sel();
        }
    }

    /// `veilIn`: the veil fades in over .2 s; what stands on it zooms in by itself (see `draw`).
    fn entry(&self) -> Entry {
        // sliding: the veil takes as long as the menu does, so it does not stand ready before what rides on it
        let dur = if style::start_motion() == style::StartMotion::Slide { 300 } else { 200 };
        Entry { from: Pose { opacity: 0.0, dx: 0.0, dy: 0.0, k: 1.0, clip: None }, dur, ease: EASE, origin: Origin::Frac(0.5, 0.5) }
    }

    /// `zoomOut`: gone in .16 s.
    fn exit(&self) -> Exit {
        Exit { to: Pose { opacity: 0.0, dx: 0.0, dy: 0.0, k: 1.0, clip: None }, dur: style::start_motion().close_ms(), ease: EXIT, origin: Origin::Frac(0.5, 0.5) }
    }

    fn size(&mut self, _g: &mut Gfx) -> (f32, f32) {
        self.screen
    }

    fn settle(&self) -> u32 {
        700 // the last app of a page rises in at 30 + 60 + 56 ms and takes 300
    }

    /// A caret blinks in the field that has the keys: a frame every 106 ms (a fifth of the blink) shows it; a frame on every
    /// tick of the screen would repaint the launcher 360 times a second for it.
    fn pulse(&self) -> u32 {
        if self.pending.is_some() {
            20 // the answer of a lookup is waited for
        } else if self.focus || !matches!(self.edit, Edit::None) {
            106
        } else {
            0
        }
    }

    /// The answer of "Uninstall"'s lookup: the launcher closes and the answer is acted on, unless something else was chosen meanwhile
    /// (then the lookup was dropped with the choice).
    fn tick(&mut self, _age: u64, cx: &mut Cx) {
        let Some((name, rx)) = &self.pending else { return };
        match rx.try_recv() {
            Ok(out) => {
                let name = name.clone();
                self.pending = None;
                cx.close_then(move || crate::uninstall::perform(&name, out));
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => self.pending = None,
        }
    }

    fn animating(&self, now: u64) -> bool {
        let live = !self.fixed && (apps::just_pinned().is_some() || apps::current_note().is_some() || apps::GEN.load(std::sync::atomic::Ordering::Relaxed) != self.gen_seen);
        live || now < self.busy_until || self.reread_at != 0 || self.toast.as_ref().is_some_and(|t| t.t0.is_none()) || self.grid_t0.is_none() || self.pulse.is_some()
    }

    fn draw(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
        if !self.fixed && apps::GEN.load(std::sync::atomic::Ordering::Relaxed) != self.gen_seen {
            self.update();
        }
        // the files the service found since the last frame, a switch that settled
        let settled = self.reread_at != 0 && f.now >= self.reread_at;
        if settled {
            self.reread_at = 0;
        }
        // (the list is made again, and what the keys are on is found in it again: its place may have changed)
        if self.searching() && (settled || (!self.fixed && (find::files_changed(&self.files_seen) || results::command_changed(self.cmd_seen)))) {
            self.refound();
        }
        // the keys moved the hover to an app on another page, or to another row of what was found: the pages follow, and
        // what Enter opens follows the pointer or the keys when they move, not while they rest
        if f.hover != self.last_hover {
            self.last_hover = f.hover;
            match f.hover {
                Some(h) if self.menu.is_some() && (MENU..MENU_DIM).contains(&h) => self.hover_menu(h),
                Some(h) if self.searching() && (RESULT..RESULT + self.found.flat.len() as i32).contains(&h) => {
                    self.sel = (h - RESULT) as usize;
                    if self.keys.get() {
                        self.reveal_sel(); // the keys reached an item beyond the window's edge: the list scrolls to it
                    }
                }
                Some(h) if self.searching() && (QUICK..QUICK + 4).contains(&h) => self.sel = 0,
                Some(h) if (0..self.cells.len() as i32).contains(&h) && self.folder.is_none() => {
                    self.page = h as usize / self.lay.per_page();
                    if self.keys.get() { self.reveal_home(h as usize); }
                }
                Some(h) if (KID..F_CLOSE).contains(&h) && self.keys.get() => {
                    if let Some(slot) = self.folder { self.reveal_folder(slot, (h - KID) as usize); }
                }
                Some(h) if (R_OPEN..R_FOLDER).contains(&h) && self.recent_view => {
                    // a row the keys reached beyond the list's foot: the list scrolls until it is in view
                    let (i, order) = ((h - R_OPEN) as usize, self.recent_indices());
                    if let Some(pos) = order.iter().position(|&x| x == i) {
                        self.recent_scroll = self.recent_scroll.min(pos);
                        while self.recent_scroll < pos && !self.recent_rows().iter().any(|r| r.0 == i) {
                            self.recent_scroll += 1;
                        }
                    }
                }
                _ => {}
            }
        }
        if let Some((_, t0)) = &mut self.pulse {
            let since = *t0.get_or_insert(f.now);
            if f.now >= since + 600 {
                self.pulse = None;
            } else {
                self.busy_until = self.busy_until.max(since + 620);
            }
        }
        // What has just changed is stamped here, not where it is drawn: the first frame of the opening draws nothing yet (the veil
        // is still clear), and what the launcher opens with was there from the opening, however late its first frame comes.
        let since = f.now.saturating_sub(if self.fresh { f.age } else { 0 });
        self.grid_t0.get_or_insert(since);
        if let Some(t) = &mut self.toast {
            t.t0.get_or_insert(f.now);
        }
        self.fresh = false;
        let accent = Rgba::colorref(pal().accent);
        // `zoomIn`: what stands on the veil comes from 1.045 to its size in .28 s; `zoomOut`: it goes to 1.035 in .16 s.
        // Slide: it rises from the bottom edge of the screen to its place in .34 s and sinks back in .24 s, at full opacity (the veil
        // is what fades), so it reads as a surface that moves, not one that dissolves.
        let motion = style::start_motion();
        let (dur, _) = anim::timing(style::anim(), motion.open_ms(), 0);
        let e = if dur == 0 { 1.0 } else { SNAP.ease((f.age as f32 / dur as f32).min(1.0)) };
        let out = if f.leaving > 0 { EXIT.ease((f.leaving as f32 / motion.close_ms() as f32).min(1.0)) } else { 0.0 };
        let a = self.lay.area;
        match motion {
            style::StartMotion::Zoom => c.faded(e * (1.0 - out), |c| c.transformed(a.cx(), a.cy(), 1.045 - 0.045 * e + 0.035 * out, 0.0, 0.0, |c| self.draw_body(c, f, accent))),
            style::StartMotion::Slide => {
                let below = slide_offset(a.y, a.h, e, out);
                c.transformed(a.cx(), a.cy(), 1.0, 0.0, below, |c| self.draw_body(c, f, accent));
            }
        }
    }

    fn hit(&self, x: f32, y: f32) -> Option<i32> {
        self.keys.set(false); // the pointer has the hover again
        let a = self.lay.area;
        if !a.contains(x, y) {
            return None; // the bar's own strip of the screen
        }
        if self.undo_rect.is_some_and(|r| r.contains(x, y)) {
            return Some(UNDO);
        }
        if self.menu.is_some() {
            let live = |r: Option<&MenuRow>| matches!(r, Some(MenuRow::Item { .. } | MenuRow::Sub { .. }));
            // the submenu stands over the menu's edge: it is asked first
            if let Some((i, _)) = self.sub_rows().into_iter().find(|(i, r)| r.contains(x, y) && live(self.menu_row(MENU_SUB + *i as i32))) {
                return Some(MENU_SUB + i as i32);
            }
            let row = self.menu_rows().into_iter().find(|(i, r)| r.contains(x, y) && live(self.menu_row(MENU + *i as i32)));
            if let Some((i, _)) = row {
                return Some(MENU + i as i32);
            }
            // Clicking the footer's Power button a second time toggles only its own flyout.
            return Some(if self.power_menu_open() && self.foot_rects()[2].contains(x, y) { POWER } else { MENU_DIM });
        }
        if let Some((b, cols, _)) = self.folder.and_then(|s| self.folder_box(s)) {
            let n = self.folder.and_then(|s| self.folder_cell(s)).map_or(0, |f| f.2.len());
            if !b.contains(x, y) {
                return Some(F_DIM);
            }
            if Rect::new(b.x + b.w - 16.0 - 30.0, b.y + 21.0, 30.0, 30.0).contains(x, y) {
                return Some(F_CLOSE);
            }
            if Rect::new(b.x + 64.0, b.y + 18.0, b.w - 128.0, 36.0).contains(x, y) {
                return Some(F_TITLE);
            }
            if self.scroll_hit(SCROLL_FOLDER, x, y) { return Some(SCROLL_FOLDER); }
            if !Self::folder_view(b).contains(x, y) { return Some(F_BOX); }
            return Some((0..n).find(|&k| self.folder_kid(b, cols, k).contains(x, y)).map_or(F_BOX, |k| KID + k as i32));
        }
        let (tiles, add) = self.desk_rects();
        let in_row = self.desk_row().contains(x, y);
        if let Some(i) = tiles.iter().position(|r| r.contains(x, y)).filter(|_| in_row) {
            return Some(DESK_ID + i as i32);
        }
        if add.is_some_and(|r| r.contains(x, y)) && in_row {
            return Some(NEW_DESK);
        }
        if !self.query.is_empty() && self.clear_rect().contains(x, y) {
            return Some(CLEAR);
        }
        if self.field().contains(x, y) {
            return Some(FIELD);
        }
        let foot = [USER, SETTINGS, POWER].into_iter().zip(self.foot_rects()).find(|(_, r)| r.contains(x, y)).map(|(id, _)| id);
        if foot.is_some() {
            return foot;
        }
        if self.searching() {
            if self.scroll_hit(SCROLL_LIST, x, y) { return Some(SCROLL_LIST); }
            return Some(self.list_hit(x, y).unwrap_or(VEIL));
        }
        if self.recent_view {
            if self.back_rect().contains(x, y) {
                return Some(BACK);
            }
            if let Some(k) = self.filter_rects.iter().position(|r| r.contains(x, y)) {
                return Some(FILTER + k as i32);
            }
            if self.scroll_hit(SCROLL_RECENT, x, y) { return Some(SCROLL_RECENT); }
            for (i, r, _) in self.recent_rows() {
                if self.list_rect().contains(x, y) && r.contains(x, y) {
                    return Some(self.row_buttons(i, r).into_iter().find(|(_, b)| b.contains(x, y)).map_or(R_OPEN + i as i32, |(id, _)| id));
                }
            }
            // the list's own card is not the veil: a click between its rows does not close the launcher
            return Some(if self.list_rect().contains(x, y) { F_BOX } else { VEIL });
        }
        if self.compact_home() && self.lay.tabs_row().contains(x, y) {
            return Some(if self.compact_apps_rect().contains(x, y) { COMPACT_APPS } else { F_BOX });
        }
        match (self.picking, self.chip_at(x, y)) {
            (Some(_), _) if self.pick_done_rect().contains(x, y) => return Some(PICK_DONE),
            (None, Some(None)) => return Some(if matches!(self.edit, Edit::NewTab { .. }) { EDIT } else { TAB_ADD }),
            (None, Some(Some(i))) => return Some(if matches!(self.edit, Edit::Rename { tab, .. } if tab + 1 == i) { EDIT } else { TAB + i as i32 }),
            _ => {}
        }
        if self.scroll_hit(SCROLL_HOME, x, y) { return Some(SCROLL_HOME); }
        if !self.home_view().contains(x, y) {
            return Some(VEIL);
        }
        let y = y + self.home_scroll;
        if self.empty_tab() && self.choose_rect().contains(x, y) {
            return Some(CHOOSE);
        }
        if self.lay.grid().contains(x, y) {
            let per = self.lay.per_page();
            let i = (self.page * per..self.cells.len().min((self.page + 1) * per)).find(|&i| self.lay.cell(i, self.page as f32).contains(x, y));
            return Some(i.map_or(VEIL, |i| i as i32));
        }
        if let Some(&(p, _)) = self.dots().iter().find(|(_, r)| r.contains(x, y)) {
            return Some(DOT + p as i32);
        }
        if self.lay.shelf && self.welcome() {
            if self.got_it_rect().contains(x, y) {
                return Some(GOT_IT);
            }
        } else if self.shelf_shown() && !self.recent.is_empty() {
            if self.show_all_rect().contains(x, y) {
                return Some(SHOW_ALL);
            }
            if let Some(n) = (0..self.recent.len().min(4)).find(|&n| self.shelf_card(n).contains(x, y)) {
                return Some(RECENT + n as i32);
            }
        }
        Some(VEIL)
    }

    fn click(&mut self, id: i32, b: Button, cx: &mut Cx) {
        let at = cx.pointer.unwrap_or_else(|| {
            // a click the keys or the renderer played has no pointer: the menu opens at the item
            let r = if (0..self.cells.len() as i32).contains(&id) { self.lay.cell(id as usize, self.page as f32) } else { self.chip((id - TAB).max(0) as usize).unwrap_or(self.field()) };
            (r.cx(), r.cy())
        });
        // a click beside the name that is being typed takes the name as it is (the design's `blur`)
        if id != EDIT && !matches!(self.edit, Edit::None) && !(id == F_BOX || (id == F_TITLE && matches!(self.edit, Edit::Folder { .. }))) {
            self.commit();
        }
        // with the menu open a click chooses from it, or only closes it
        if self.menu.is_some() {
            // A secondary mouse button must not trigger a power action.
            if self.power_menu_open() && b != Button::Left {
                return;
            }
            match (MENU..MENU_DIM).contains(&id).then(|| self.menu_row(id)).flatten() {
                Some(MenuRow::Item { act, .. }) => {
                    let act = act.clone();
                    self.act(act, cx);
                }
                // a row with a submenu opens it and the menu stays
                Some(MenuRow::Sub { of, .. }) => {
                    let of = *of;
                    self.open_sub(of);
                }
                _ if id != UNDO => self.menu = None,
                _ => {}
            }
            if id != UNDO {
                return;
            }
        }
        match id {
            SCROLL_HOME | SCROLL_LIST | SCROLL_RECENT | SCROLL_FOLDER if b == Button::Left => {
                if let Some((_, thumb, _)) = self.scroll_geometry(id) {
                    let grab = if thumb.contains(at.0, at.1) { at.1 - thumb.y } else { thumb.h / 2.0 };
                    self.scroll_drag = Some((id, grab));
                    self.scroll_pointer(id, at.1, grab);
                }
            }
            VEIL => cx.close(),
            UNDO => self.undo(),
            FIELD => self.focus = true,
            CLEAR => {
                self.all = false;
                self.set_query(String::new());
            }
            COMPACT_APPS if b == Button::Left => {
                self.compact_all = !self.compact_all;
                self.show_tab(None);
            }
            EDIT | F_BOX => {}
            F_DIM | F_CLOSE => self.close_folder(),
            F_TITLE => {
                if let (Some(slot), Edit::None) = (self.folder, &self.edit) {
                    self.open_folder(slot, true);
                }
            }
            TAB_ADD => match b {
                Button::Right => self.open_menu(MenuOf::Tabs, at),
                _ => self.start_tab(None),
            },
            PICK_DONE => {
                let t = self.picking.take();
                self.show_tab(t);
            }
            CHOOSE => {
                self.picking = self.tab;
                let t = self.tab;
                self.show_tab(t);
            }
            GOT_IT => self.tabs.set_seen(),
            SHOW_ALL => (self.recent_view, self.recent_filter, self.recent_scroll) = (true, 0, 0),
            BACK => self.recent_view = false,
            USER => cx.close_then(|| open_str("ms-settings:yourinfo")),
            SETTINGS => cx.close_then(|| open_str("ms-settings:")),
            POWER if b == Button::Left => self.open_menu(MenuOf::Power, at),
            NEW_DESK => {
                let on = self.on_desk.clone();
                cx.close_then(move || on(DeskPick::New));
            }
            n if (DESK_ID..NEW_DESK).contains(&n) && b == Button::Right && self.desk_walls => self.open_menu(MenuOf::Desk((n - DESK_ID) as usize), at),
            n if (DESK_ID..NEW_DESK).contains(&n) => self.go_desk((n - DESK_ID) as usize, cx),
            n if (FILTER..FILTER + 4).contains(&n) => (self.recent_filter, self.recent_scroll) = ((n - FILTER) as usize, 0),
            n if (DOT..PICK_DONE).contains(&n) => {
                self.page = ((n - DOT) as usize).min(self.pages() - 1);
                self.home_scroll = 0.0;
            }
            n if (RECENT..RECENT + 4).contains(&n) => self.open_recent((n - RECENT) as usize, cx),
            n if (RESULT..BACK).contains(&n) => {
                self.sel = (n - RESULT) as usize;
                match b {
                    Button::Left => self.run_hit(self.sel, results::How::Open, cx),
                    Button::Right => self.hit_menu(self.sel, at),
                    Button::Middle => {}
                }
            }
            n if (SCOPE..SCOPE + 5).contains(&n) => {
                if let Some(&scope) = self.found.scopes(self.scope).get((n - SCOPE) as usize) {
                    self.set_scope(scope);
                }
            }
            n if (MORE..QUICK).contains(&n) => {
                if let Some(kind) = self.found.secs.get((n - MORE) as usize).and_then(|s| s.kind) {
                    self.set_scope(Some(kind)); // "Show all": the list keeps to that kind
                }
            }
            n if (QUICK..QUICK + 4).contains(&n) => {
                if let Some(&(_, how)) = self.quick().get((n - QUICK) as usize) {
                    self.sel = 0;
                    self.run_hit(0, how, cx);
                }
            }
            n if (R_TERM..KID).contains(&n) => {
                if let (Some(term), Some(dir)) = (self.term.clone(), self.recent.get((n - R_TERM) as usize).map(|r| r.path.clone())) {
                    cx.close_then(move || {
                        let args = winrust_common::terminal::args(&term, Some(std::path::Path::new(&dir)));
                        let _ = std::process::Command::new(term).args(args).spawn();
                    });
                }
            }
            n if (R_REMOVE..R_TERM).contains(&n) => {
                let i = (n - R_REMOVE) as usize;
                if let Some(path) = self.recent.get(i).map(|r| r.path.clone())
                    && (self.fixed || apps::remove_recent(&path))
                {
                    self.recent.remove(i);
                    self.pictures.remove(&path);
                    self.recent_scroll = self.recent_scroll.min(self.recent_scroll_max());
                    self.say(t!("Убрано из недавних", "Removed from Recent", ja: "最近の項目から削除しました", pt: "Removido dos recentes", zh: "已从最近中移除").to_string(), None);
                }
            }
            n if (R_FOLDER..R_REMOVE).contains(&n) => {
                if let Some(path) = self.recent.get((n - R_FOLDER) as usize).map(|r| r.path.clone()).filter(|_| !self.fixed) {
                    cx.close_then(move || winrust_common::reveal(&path));
                }
            }
            n if (R_OPEN..R_FOLDER).contains(&n) => self.open_recent((n - R_OPEN) as usize, cx),
            n if (KID..F_CLOSE).contains(&n) => {
                let app = self.folder.and_then(|s| self.folder_cell(s)).and_then(|f| f.2.get((n - KID) as usize)).cloned();
                match (app, b, self.folder) {
                    (Some(app), Button::Left, _) => self.launch(app, cx),
                    (Some(app), Button::Right, Some(slot)) => self.open_menu(MenuOf::App(app, Some(slot)), at),
                    _ => {}
                }
            }
            n if (TAB..TAB_ADD).contains(&n) => {
                let i = (n - TAB) as usize;
                match b {
                    Button::Right => self.open_menu(if i == 0 { MenuOf::Tabs } else { MenuOf::Tab(i - 1) }, at),
                    Button::Left => {
                        // a second click on a tab of the user's renames it
                        let twice = self.last_tab_click.take().is_some_and(|(t, when)| t == i && when.elapsed().as_millis() < 500);
                        if twice && i > 0 {
                            self.rename_tab(i - 1);
                        } else {
                            self.last_tab_click = Some((i, std::time::Instant::now()));
                            if i == 0 && self.tab.is_none() && !self.fixed && !self.compact {
                                self.pinned_home = !self.pinned_home;
                                self.show_tab(None);
                            } else if self.tab != i.checked_sub(1) { self.show_tab(i.checked_sub(1)); }
                        }
                    }
                    Button::Middle => {}
                }
            }
            n if (0..self.cells.len() as i32).contains(&n) => {
                let i = n as usize;
                match (b, self.cells[i].clone()) {
                    // the app starts when the button comes up, unless it was dragged away by then (see `released`)
                    (Button::Left, Cell::App(app)) if self.picking.is_none() => self.drag = Some(Drag { cell: i, app, from: None, at, live: false, over: None }),
                    (Button::Left, _) => self.activate(i, cx),
                    (Button::Right, Cell::App(app)) if self.picking.is_none() => self.open_menu(MenuOf::App(app, None), at),
                    (Button::Right, Cell::Folder { slot, .. }) => self.open_menu(MenuOf::Folder(slot), at),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    /// The pointer moves with the button down on an app: past six pixels it is a drag, and the app follows the pointer over
    /// the chips and the other apps.
    fn drag(&mut self, _id: i32, x: f32, y: f32) {
        if let Some((id, grab)) = self.scroll_drag {
            self.scroll_pointer(id, y, grab);
            return;
        }
        if self.compact_home() {
            // Compact mode does not create folder tiles by dragging one app onto another.
            return;
        }
        let Some(d) = &mut self.drag else { return };
        let from = *d.from.get_or_insert((x, y));
        d.at = (x, y);
        if !d.live && (x - from.0).hypot(y - from.1) > 6.0 {
            d.live = true;
        }
        if d.live {
            let over = self.drop_at(x, y);
            if let Some(d) = &mut self.drag {
                d.over = over;
            }
        }
    }

    fn released(&mut self, _id: i32, cx: &mut Cx) {
        if self.scroll_drag.take().is_some() { return; }
        let Some(d) = self.drag.take() else { return };
        if !d.live {
            return self.activate(d.cell, cx);
        }
        if let Some(target) = self.drop_at(d.at.0, d.at.1) {
            self.drop_on(d.app, target);
        }
    }

    fn enter(&mut self, hover: Option<i32>, mods: Mods, cx: &mut Cx) {
        if !matches!(self.edit, Edit::None) {
            return self.commit();
        }
        if self.menu.is_some() {
            if let Some(id) = hover.filter(|h| (MENU..MENU_DIM).contains(h)) {
                self.click(id, Button::Left, cx);
            }
            return;
        }
        if self.searching() {
            // Enter opens what is chosen; with Ctrl it shows it in its folder, with Ctrl+Shift it starts as administrator
            let how = match (mods.ctrl, mods.shift) {
                (true, true) => results::How::Admin,
                (true, false) => results::How::Second,
                _ => results::How::Open,
            };
            return self.run_hit(self.sel, how, cx);
        }
        match hover {
            Some(h) if (0..self.cells.len() as i32).contains(&h) && self.folder.is_none() && !self.recent_view => self.activate(h as usize, cx),
            Some(h) if h != VEIL => self.click(h, Button::Left, cx),
            _ if self.picking.is_some() && !self.query.trim().is_empty() && !self.cells.is_empty() => self.activate(0, cx),
            _ => {}
        }
    }

    fn nav(&self, from: Option<i32>, dir: Dir) -> Option<i32> {
        if !matches!(self.edit, Edit::None) {
            return None;
        }
        self.keys.set(true);
        // a list: the menu's rows, what was found, the recent files
        let step = |ids: &[i32], at: Option<usize>| {
            let last = ids.len().checked_sub(1)?;
            let i = match (at, dir) {
                (_, Dir::First) | (None, Dir::Down | Dir::Right) => 0,
                (_, Dir::Last) | (None, Dir::Up | Dir::Left) => last,
                (Some(i), Dir::Up | Dir::Left) => i.saturating_sub(1),
                (Some(i), Dir::Down | Dir::Right) => (i + 1).min(last),
            };
            Some(ids[i])
        };
        if let Some(m) = &self.menu {
            let live = |rows: &[MenuRow], base: i32| rows.iter().enumerate().filter(|(_, r)| matches!(r, MenuRow::Item { .. } | MenuRow::Sub { .. })).map(|(i, _)| base + i as i32).collect::<Vec<i32>>();
            let ids = live(&m.rows, MENU);
            if let Some((of, rows)) = &m.sub {
                let sub = live(rows, MENU_SUB);
                let opener = m.rows.iter().position(|r| matches!(r, MenuRow::Sub { of: o, .. } if o == of)).map(|i| MENU + i as i32);
                match (from, dir) {
                    // in the submenu: Left goes back to the row that opened it, the other keys walk its rows
                    (Some(h), Dir::Left) if h >= MENU_SUB => return opener,
                    (Some(h), _) if h >= MENU_SUB => return step(&sub, sub.iter().position(|&i| i == h)),
                    // on the opening row: Right goes in
                    (Some(h), Dir::Right) if Some(h) == opener => return sub.first().copied(),
                    _ => {}
                }
            }
            return step(&ids, from.and_then(|h| ids.iter().position(|&i| i == h)));
        }
        // a grid of `n` things in `cols` columns, from item `at` (the page's first or last when the keys start from nowhere)
        let grid = |n: i32, cols: i32, at: Option<i32>, first: i32, last: i32| {
            let i = match (at, dir) {
                (_, Dir::First) => 0,
                (_, Dir::Last) => n - 1,
                (None, Dir::Down | Dir::Right) => first,
                (None, Dir::Up | Dir::Left) => last,
                (Some(i), Dir::Left) => i - 1,
                (Some(i), Dir::Right) => i + 1,
                (Some(i), Dir::Up) => i - cols,
                (Some(i), Dir::Down) => i + cols,
            };
            (n > 0).then(|| i.clamp(0, n - 1))
        };
        if let Some(slot) = self.folder {
            let (n, cols) = (self.folder_cell(slot).map_or(0, |f| f.2.len()) as i32, self.folder_box(slot).map_or(3, |b| b.1) as i32);
            return grid(n, cols, from.filter(|h| (KID..F_CLOSE).contains(h)).map(|h| h - KID), 0, n - 1).map(|i| KID + i);
        }
        if self.searching() {
            // the arrows walk the list as it stands: along a row of tiles or cards, down to the section under it
            let last = self.found.flat.len().checked_sub(1)?;
            let i = match dir {
                Dir::First => 0,
                Dir::Last => last,
                Dir::Up => query::step(&self.found.pos, self.sel, 0, -1),
                Dir::Down => query::step(&self.found.pos, self.sel, 0, 1),
                Dir::Left => query::step(&self.found.pos, self.sel, -1, 0),
                Dir::Right => query::step(&self.found.pos, self.sel, 1, 0),
            };
            return Some(RESULT + i as i32);
        }
        if self.recent_view {
            let ids: Vec<i32> = self.recent_indices().into_iter().map(|i| R_OPEN + i as i32).collect();
            return step(&ids, from.and_then(|h| ids.iter().position(|&i| i == h)));
        }
        let (n, per) = (self.cells.len() as i32, self.lay.per_page() as i32);
        let first = self.page as i32 * per;
        grid(n, self.lay.cols as i32, from.filter(|&h| (0..n).contains(&h)), first, (first + per).min(n) - 1)
    }

    /// Page Up and Page Down turn the pages of the grid; Ctrl+1..9 go to a desktop; with a query typed Tab goes round the
    /// filters (Shift+Tab the other way).
    fn key(&mut self, vk: u32, cx: &mut Cx) -> bool {
        const VK_TAB: u32 = 0x09;
        const VK_PRIOR: u32 = 0x21;
        const VK_NEXT: u32 = 0x22;
        if cx.mods.ctrl && (0x31..=0x39).contains(&vk) {
            if self.power_menu_open() { return true; }
            self.go_desk((vk - 0x31) as usize, cx);
            return true;
        }
        if vk == VK_TAB && self.searching() && matches!(self.edit, Edit::None) && self.menu.is_none() {
            self.set_scope(self.found.next_scope(self.scope, cx.mods.shift));
            return true;
        }
        let plain = matches!(self.edit, Edit::None) && self.menu.is_none() && self.folder.is_none() && !self.searching() && !self.recent_view;
        if plain && vk == VK_TAB && self.compact_home() {
            self.compact_all = !self.compact_all;
            self.show_tab(None);
            return true;
        }
        if plain && (vk == VK_PRIOR || vk == VK_NEXT) {
            if self.pages() == 1 && self.home_scroll_max() > 0.0 {
                let step = self.home_view().h.max(1.0);
                self.home_scroll = (self.home_scroll + if vk == VK_PRIOR { -step } else { step }).clamp(0.0, self.home_scroll_max());
            } else {
                self.page = if vk == VK_PRIOR { self.page.saturating_sub(1) } else { (self.page + 1).min(self.pages() - 1) };
                self.home_scroll = 0.0;
            }
            return true;
        }
        false
    }

    fn typing(&self) -> bool {
        true
    }

    fn text(&mut self, ch: char, _cx: &mut Cx) {
        if self.menu.is_some() {
            return;
        }
        match &mut self.edit {
            Edit::NewTab { name, .. } | Edit::Rename { name, .. } | Edit::Folder { name } => {
                edit_text(name, &mut self.all, ch, NAME_MAX);
                self.lay_chips();
            }
            Edit::None => {
                self.focus = true;
                let mut q = std::mem::take(&mut self.query);
                edit_text(&mut q, &mut self.all, ch, 200);
                self.set_query(q);
            }
        }
    }

    /// Esc steps back once: out of a name's field, the menu, the folder, the list of recent files, the picker, the search;
    /// with nothing of those left, it closes the launcher.
    fn escape(&mut self) -> bool {
        if !matches!(self.edit, Edit::None) {
            (self.edit, self.all) = (Edit::None, false);
            self.lay_chips();
        } else if self.menu.as_ref().is_some_and(|m| m.sub.is_some()) {
            if let Some(m) = &mut self.menu {
                m.sub = None;
            }
        } else if self.menu.is_some() {
            self.menu = None;
        } else if self.folder.is_some() {
            self.folder = None;
        } else if !self.query.is_empty() {
            self.all = false;
            self.set_query(String::new());
        } else if self.recent_view {
            self.recent_view = false;
        } else if let Some(t) = self.picking.take() {
            self.show_tab(Some(t));
        } else {
            return false;
        }
        true
    }

    fn wheel(&mut self, x: f32, y: f32, up: bool) {
        if self.menu.is_some() { return; }
        if let Some(slot) = self.folder {
            if let Some((b, cols, _)) = self.folder_box(slot) {
                if b.contains(x, y) {
                    self.folder_scroll = (self.folder_scroll + if up { -96.0 } else { 96.0 }).clamp(0.0, self.folder_scroll_max(slot, b, cols));
                }
            }
            return;
        }
        if self.searching() {
            if self.list_view().contains(x, y) {
                self.scroll_list(up);
            }
        } else if self.recent_view {
            self.recent_scroll = if up { self.recent_scroll.saturating_sub(1) } else { (self.recent_scroll + 1).min(self.recent_scroll_max()) };
        } else if self.lay.desks && self.desk_row().contains(x, y) && self.desks_w() > self.desk_row().w {
            // more desktops than the screen is wide for: the row scrolls sideways
            let over = self.desks_w() - self.desk_row().w;
            self.desk_scroll = Some((self.desk_offset() + if up { -120.0 } else { 120.0 }).clamp(0.0, over));
        } else if self.lay.tabs_row().contains(x, y) && self.picking.is_none() {
            // a row of more chips than fit scrolls sideways
            let room = self.lay.tabs_row().w - 16.0;
            self.tabs_scroll = (self.tabs_scroll + if up { -120.0 } else { 120.0 }).clamp(0.0, (self.chips_w - room).max(0.0));
        } else if self.home_view().contains(x, y) {
            let max = self.home_scroll_max();
            let g = self.lay.grid();
            let grid_fits = g.y + g.h <= self.home_view().y + self.home_view().h;
            // Preserve paging on a full-size grid. A narrow/short grid and compact mode scroll vertically;
            // the gutter and the recommendations also scroll, even when the paged grid itself fits.
            if self.pages() > 1 && grid_fits && g.contains(x, y + self.home_scroll) {
                if self.wheel_gate.turn(super::anim::now_ms()) {
                    self.page = if up { self.page.saturating_sub(1) } else { (self.page + 1).min(self.pages() - 1) };
                    self.home_scroll = 0.0;
                }
            } else if max > 0.0 {
                self.home_scroll = (self.home_scroll + if up { -96.0 } else { 96.0 }).clamp(0.0, max);
            }
        }
    }

    fn files(&mut self, paths: Vec<String>, _cx: &mut Cx) {
        if self.fixed {
            return;
        }
        apps::pin_dropped(&paths);
        self.query.clear();
        self.picking = None;
        self.show_tab(None);
        self.update();
        if let Some((path, _)) = apps::just_pinned()
            && let Some(i) = self.cells.iter().position(|c| matches!(c, Cell::App(a) if a.path == path))
        {
            self.page = i / self.lay.per_page();
        }
    }

    fn keeps_open_on_drag(&self) -> bool {
        true
    }
}

impl StartPanel {
    fn go_desk(&mut self, i: usize, cx: &mut Cx) {
        if self.desks.get(i).is_some_and(|d| !d.current) {
            let on = self.on_desk.clone();
            cx.close_then(move || on(DeskPick::Go(i)));
        }
    }

    fn open_recent(&mut self, n: usize, cx: &mut Cx) {
        if self.fixed {
            return cx.close();
        }
        if let Some(path) = self.recent.get(n).map(|r| r.path.clone()) {
            cx.close_then(move || open_str(&path));
        }
    }

}

pub(super) fn open_str(what: &str) {
    // SAFETY: `open` hands the path to the shell.
    unsafe { crate::open(&crate::wide(what)) };
}

/// How far down (in px) the sliding menu stands: the whole way from `area_top` to the bottom of the screen at the start of the opening
/// (`open` 0) and at the end of the closing (`out` 1), none at rest. `h` is the menu's area height.
fn slide_offset(area_top: f32, h: f32, open: f32, out: f32) -> f32 {
    let travel = area_top + h; // the area's top edge down to the bottom of the screen and past it
    travel * ((1.0 - open) + out).clamp(0.0, 1.0)
}

#[cfg(test)]
mod slide_tests {
    use super::slide_offset;

    #[test]
    fn rests_in_place_open_and_leaves_through_the_bottom() {
        assert_eq!(slide_offset(40.0, 900.0, 1.0, 0.0), 0.0);
        assert_eq!(slide_offset(40.0, 900.0, 0.0, 0.0), 940.0);
        assert_eq!(slide_offset(40.0, 900.0, 1.0, 1.0), 940.0);
        assert_eq!(slide_offset(40.0, 900.0, 1.0, 0.5), 470.0);
    }

    #[test]
    fn never_overshoots() {
        assert_eq!(slide_offset(40.0, 900.0, 1.2, 0.0), 0.0);
        assert_eq!(slide_offset(40.0, 900.0, 0.0, 1.0), 940.0);
    }
}
