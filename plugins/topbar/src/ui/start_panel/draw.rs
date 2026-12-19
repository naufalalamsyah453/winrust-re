//! What the launcher draws of its own page: the desktops, the field, the tabs, the grid and its pages, the empty tab, the
//! welcome card, the shelf of recent files and the foot.
use super::*;

impl StartPanel {
    // ---- drawing ----

    /// The picture of an app: the design's glyph for a built-in one, else its icon once the icon thread has it.
    pub(super) fn art(&self, app: &App) -> Art {
        if self.fixed {
            return crate::start_demo::art(&key_of(app));
        }
        match apps::glyph_ready(&app.path) {
            Some(d) => {
                let (a, b) = apps::glyph_tint(d);
                Art::Tile(d, a, b)
            }
            None => apps::icon_ready(&app.path).filter(|ic| !ic.is_invalid()).map_or(Art::Wait, Art::Icon),
        }
    }

    /// An app's picture in a square of `size` around a point: the tile of the design (`.tile`: radius 16 of 56, a lit top edge,
    /// a shadow under it) or the icon.
    pub(super) fn draw_art(c: &mut Canvas<'_>, art: Art, (cx, cy): (f32, f32), size: f32) {
        let r = Rect::new(cx - size / 2.0, cy - size / 2.0, size, size);
        let k = size / TILE;
        match art {
            Art::Tile(d, a, b) => {
                let dark = a == 0x3d404b;
                if size >= 40.0 {
                    c.shadow(r, 16.0 * k, 6.0, 14.0, Rgba::new(0.0, 0.0, 0.0, 0.28));
                }
                c.gradient_angle(r, 16.0 * k, 160.0, &[(0.0, raw(a)), (1.0, raw(b))]);
                c.inset_edge(r, 16.0 * k, 1.0, Rgba::pure_white(if dark { 0.14 } else { 0.3 }));
                c.ring(r, 16.0 * k, if dark { 1.0 } else { 0.5 }, if dark { Rgba::pure_white(0.07) } else { Rgba::new(0.0, 0.0, 0.0, 0.25) });
                c.icon(d, (cx, cy), 26.0 * k, 1.8, Rgba::pure_white(1.0), 0.0);
            }
            Art::Icon(ic) => c.hicon(ic, r, 1.0),
            Art::Wait => {}
        }
    }

    /// One of the small squares a folder's tile shows for its apps.
    fn draw_mini(c: &mut Canvas<'_>, art: Art, r: Rect) {
        match art {
            Art::Tile(_, a, b) => {
                c.gradient_angle(r, 3.5, 160.0, &[(0.0, raw(a)), (1.0, raw(b))]);
                c.inset_edge(r, 3.5, 0.5, Rgba::pure_white(0.3));
            }
            Art::Icon(ic) => c.hicon(ic, r, 1.0),
            Art::Wait => c.fill(r, 3.5, Rgba::white(0.3)),
        }
    }

    /// `<kbd>` of the design: 11 px, a faint plate with a lit lower edge. Returns its width.
    pub(super) fn kbd(c: &mut Canvas<'_>, x: f32, cy: f32, key: &str) -> f32 {
        let w = (c.measure(key, Font::new(11.0, 500)) + 12.0).ceil();
        let r = Rect::new(x, cy - 9.0, w, 18.0);
        c.fill(r, 4.0, Rgba::white(0.08));
        c.inset_edge(r, 4.0, -1.0, Rgba::white(0.1));
        c.text(key, r, Font::new(11.0, 500), MUTED, Align::Center);
        w
    }

    /// A card of the design on the veil (`.glass` and its like): the tint, a dark ring outside, a faint one inside.
    pub(super) fn card(c: &mut Canvas<'_>, r: Rect, radius: f32, alpha: f32, ring: f32) {
        c.ring(r.inset(-1.0), radius + 1.0, 1.0, Rgba::new(0.0, 0.0, 0.0, 0.4));
        c.fill(r, radius, Rgba::css(16, 17, 24, alpha));
        c.ring(r, radius, 1.0, Rgba::white(ring));
    }

    /// The solid button of the design (`.pbtn`): the accent, 36 high, round ends. Returns the width it takes.
    fn solid_button(c: &mut Canvas<'_>, f: &mut Frame<'_>, id: i32, r: Rect, label: &str, accent: Rgba) {
        let hot = f.hover(id, 200, EASE);
        let k = f.tween(id, 2, if f.press == Some(id) { 0.96 } else { 1.0 }, 150, EASE);
        c.transformed(r.cx(), r.cy(), k, 0.0, 0.0, |c| {
            c.fill(r, 18.0, accent.accent_fill());
            c.fill(r, 18.0, Rgba::pure_white(0.1 * hot));
            c.text(label, r, Font::new(13.0, 600), ON_ACCENT, Align::Center);
        });
    }

    fn draw_desks(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, accent: Rgba) {
        let (tiles, add) = self.desk_rects();
        if self.walls.is_none() {
            self.walls = Some(self.desks.iter().map(|d| if d.wallpaper.is_empty() { None } else { c.image(&d.wallpaper, DESK.0, DESK.1) }).collect());
        }
        for (i, &r) in tiles.iter().enumerate() {
            let d = &self.desks[i];
            // `dropIn`: each tile comes down 12 px, 30 ms after the one before it
            let rise = f.rise(i as u32 * 30, 300, SNAP, -12.0, 1.0);
            let hot = f.hover(DESK_ID + i as i32, 300, SPRING);
            let wall = self.walls.as_ref().and_then(|w| w.get(i)).and_then(Option::as_ref);
            rise.draw(c, (r.cx(), r.cy()), |c| {
                let r = r.shift(0.0, -2.0 * hot);
                c.shadow(r, 10.0, 10.0, 26.0, Rgba::new(0.0, 0.0, 0.0, if d.current { 0.45 } else { 0.32 }));
                if d.current {
                    c.ring(r.inset(-2.0), 12.0, 2.0, accent);
                } else {
                    c.ring(r.inset(-1.0), 11.0, 1.0, Rgba::white(0.16));
                }
                c.fill(r, 10.0, Rgba::new(11.0 / 255.0, 13.0 / 255.0, 20.0 / 255.0, 1.0));
                match wall {
                    Some(p) => c.picture_cover(p, r, 10.0, 0.62),
                    // no wallpaper to show: the tile is lit from its corner, like a desktop at night
                    None => c.gradient_angle(r, 10.0, 150.0, &[(0.0, raw(0x233352)), (1.0, raw(0x0b0d14))]),
                }
                c.clipped(r, |c| {
                    for (k, &(_, m)) in d.wins.iter().enumerate() {
                        let m = super::taskview::mini(r, m);
                        super::taskview::draw_mini(c, m, 4.0, 7.0, d.icons.get(k).and_then(Option::as_ref));
                    }
                });
                // the bar at the tile's foot
                c.clipped(Rect::new(r.x, r.y + r.h - 6.0, r.w, 6.0), |c| c.fill(r, 10.0, Rgba::css(20, 21, 27, 0.9)));
                c.text_fit(&d.name, Rect::new(r.x - 10.0, self.lay.top + DESK.1 + 8.0, r.w + 20.0, 16.0), Font::new(12.0, 500), if d.current { INK } else { MUTED }, Align::Center);
            });
        }
        if let Some(r) = add {
            let rise = f.rise(120, 300, SNAP, -12.0, 1.0);
            let hot = f.hover(NEW_DESK, 300, SPRING);
            rise.draw(c, (r.cx(), r.cy()), |c| {
                let r = r.shift(0.0, -2.0 * hot);
                c.fill(r, 10.0, Rgba::white(0.07 + 0.03 * hot));
                c.ring(r, 10.0, 1.0, Rgba::white(0.12));
                c.icon(PLUS, (r.cx(), r.cy()), 20.0, 2.0, MUTED, 0.0);
                let label = t!("Новый рабочий стол", "New desktop", ja: "新しいデスクトップ", pt: "Nova área de trabalho", zh: "新建桌面");
                c.text_fit(label, Rect::new(r.x - 30.0, self.lay.top + DESK.1 + 8.0, r.w + 60.0, 16.0), Font::new(12.0, 500), MUTED, Align::Center);
            });
        }
    }

    fn draw_field(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, accent: Rgba) {
        // with a query typed the field is the "Search" design's: 720 wide, a little higher, its text 19 px; it grows into that
        let wide = f.tween(FIELD, 3, f32::from(self.searching()), 220, EASE);
        let (a, b) = (self.lay.field(), self.wide_field());
        let r = Rect::new(anim::lerp(a.x, b.x, wide), anim::lerp(a.y, b.y, wide), anim::lerp(a.w, b.w, wide), a.h);
        let on = f.tween(FIELD, 1, f32::from(self.focus && matches!(self.edit, Edit::None)), 160, EASE);
        c.shadow(r, 18.0, 24.0, 60.0, Rgba::new(0.0, 0.0, 0.0, 0.45));
        c.ring(r.inset(-1.0), 19.0, 1.0, Rgba::new(0.0, 0.0, 0.0, 0.5));
        c.fill(r, 18.0, Rgba::css(16, 17, 24, 0.8 + 0.06 * on));
        c.ring(r, 18.0, 1.0, Rgba::white(0.12 * (1.0 - on)));
        c.inset_edge(r, 18.0, 1.0, Rgba::white(0.08 * (1.0 - on)));
        c.ring(r, 18.0, 1.5, accent.accent_text().fade(on));
        c.icon(icons::SEARCH, (r.x + 20.0 + 2.0 * wide + 10.0, r.cy()), 20.0 + wide, 2.0, accent.accent_text(), 0.0);

        // the two keys at the right end: Alt Space (what opens WinRust's own search from anywhere)
        let mut x = r.x + r.w - 12.0;
        for key in ["Space", "Alt"] {
            let w = (c.measure(key, Font::new(11.0, 500)) + 12.0).ceil();
            x -= w;
            Self::kbd(c, x, r.cy(), key);
            x -= 4.0;
        }
        if !self.query.is_empty() {
            let b = Self::clear_in(r);
            let hot = f.hover(CLEAR, 180, EASE);
            c.circle(b.cx(), b.cy(), 13.0, Rgba::white(0.07 + 0.09 * hot));
            c.icon(CROSS, (b.cx(), b.cy()), 12.0, 2.4, MUTED.mix(INK, hot), 90.0 * hot);
            x = b.x;
        }
        let tx = r.x + 20.0 + 20.0 + 12.0 + 5.0 * wide;
        let text = Rect::new(tx, r.cy() - 22.0, x - 8.0 - tx, 44.0);
        let font = Font::new(if self.searching() { 19.0 } else { 17.0 }, 500);
        if self.query.is_empty() {
            let hint = match self.picking.and_then(|t| self.tabs.tabs.get(t)) {
                Some(tab) => tf!("Найти приложения для «{}»", "Find apps for “{}”", ja: "「{}」に追加するアプリを検索", pt: "Encontrar apps para “{}”", zh: "查找要添加到“{}”的应用", tab.name),
                None => t!("Поиск приложений, файлов, параметров", "Type to search apps, files, settings", ja: "アプリ、ファイル、設定を検索", pt: "Digite para pesquisar apps, arquivos, configurações", zh: "输入以搜索应用、文件、设置").to_string(),
            };
            c.text_fit(&hint, text, font, DIM, Align::Start);
        } else {
            if self.all && matches!(self.edit, Edit::None) {
                let w = c.measure(&self.query, font).min(text.w);
                c.fill(Rect::new(tx, r.cy() - 11.0, w, 22.0), 2.0, accent.alpha(0.45));
            }
            c.text_fit(&self.query, text, font, INK, Align::Start);
        }
        // the caret blinks while the field has the keys
        if self.focus && matches!(self.edit, Edit::None) && (f.now / 530).is_multiple_of(2) {
            let w = c.measure(&self.query, font).min(text.w);
            c.fill(Rect::new(tx + w, r.cy() - 10.0, 1.0, 20.0), 0.0, accent.accent_text());
        }
    }

    /// The field a name is typed in, in a chip's place (`.chip-in`) or over a folder's title: its radius, font and whether the
    /// text is centred; the name, whether all of it is selected, and what an empty field says.
    pub(super) fn draw_input(c: &mut Canvas<'_>, f: &Frame<'_>, r: Rect, (radius, font, centre): (f32, Font, bool), (name, all, placeholder): (&str, bool, &str), accent: Rgba) {
        c.shadow(r, radius, 8.0, 20.0, Rgba::new(0.0, 0.0, 0.0, 0.3));
        c.fill(r, radius, Rgba::css(16, 17, 24, 0.88));
        c.ring(r, radius, 1.5, accent.accent_text());
        let w = c.measure(name, font);
        let tx = if centre { r.cx() - w / 2.0 } else { r.x + 16.0 };
        if name.is_empty() {
            c.text(placeholder, Rect::new(r.x + 16.0, r.y, r.w - 32.0, r.h), font, DIM, if centre { Align::Center } else { Align::Start });
        } else {
            if all {
                c.fill(Rect::new(tx - 1.0, r.cy() - font.size * 0.75, w + 2.0, font.size * 1.5), 2.0, accent.alpha(0.45));
            }
            c.text(name, Rect::new(tx, r.y, w + 2.0, r.h), font, INK, Align::Start);
        }
        if (f.now / 530).is_multiple_of(2) {
            c.fill(Rect::new(tx + if name.is_empty() { 0.0 } else { w }, r.cy() - font.size * 0.7, 1.0, font.size * 1.4), 0.0, accent.accent_text());
        }
    }

    fn draw_tabs(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, accent: Rgba) {
        if self.compact_home() {
            let row = self.lay.tabs_row();
            let pinned = t!("Закреплённые", "Pinned", ja: "ピン留め済み", pt: "Fixados", zh: "已固定");
            let (heading, action) = if self.compact_all { (Self::all_label(), pinned) } else { (pinned, Self::all_label()) };
            c.text_fit(heading, Rect::new(row.x + 8.0, row.y, row.w - 132.0, row.h), Font::new(15.0, 600), INK, Align::Start);
            let button = self.compact_apps_rect();
            c.fill(button, 6.0, Rgba::white(0.08 + 0.10 * f.hover(COMPACT_APPS, 160, EASE)));
            c.ring(button, 6.0, 1.0, Rgba::white(0.10));
            c.text_fit(action, Rect::new(button.x + 6.0, button.y, button.w - 12.0, button.h), Font::new(13.0, 500), INK, Align::Center);
            return;
        }
        // the chips' widths as the text really is: the hit tests read them from the next click on
        let font = Font::new(13.0, 500);
        let mut texts: Vec<String> = std::iter::once(self.home_label().to_string()).chain(self.tabs.tabs.iter().map(|t| t.name.clone())).collect();
        texts.extend(self.add_label().map(str::to_string));
        match &self.edit {
            Edit::NewTab { name, .. } | Edit::Rename { name, .. } => texts.push(Self::edit_shown(name).to_string()),
            _ => {}
        }
        for t in texts {
            let w = c.measure(&t, font);
            self.widths.insert(t, w);
        }
        self.lay_chips();

        let row = self.lay.tabs_row();
        let dragging = self.drag.as_ref().filter(|d| d.live).map(|d| d.over);
        let shown = if self.picking.is_some() { None } else { Some(self.tab.map_or(0, |t| t + 1)) };
        let add = self.add_rect();
        let chips: Vec<Rect> = (0..self.chips.len()).filter_map(|i| self.chip(i)).collect();
        let pulse = self.pulse.and_then(|(t, t0)| t0.map(|t0| (t, f.now.saturating_sub(t0) as f32 / 600.0))).filter(|p| p.1 < 1.0);
        c.clipped(Rect::new(row.x, row.y - 6.0, row.w, row.h + 12.0), |c| {
            for (i, &r) in chips.iter().enumerate() {
                if let Edit::Rename { tab, name } = &self.edit
                    && tab + 1 == i
                {
                    Self::draw_input(c, f, r, (18.0, font, false), (name, self.all, ""), accent);
                    continue;
                }
                let id = TAB + i as i32;
                let on = shown == Some(i);
                let hot = f.hover(id, 200, EASE);
                let over = i > 0 && dragging == Some(Some(Drop::Tab(i - 1)));
                let k_over = f.tween(id, 2, f32::from(over), 200, SPRING);
                // `pulse`: the chip swells to 1.12 and back as an app joins its tab
                let bump = pulse.filter(|p| p.0 + 1 == i).map_or(0.0, |p| (p.1 / 0.35).min(1.0) * (1.0 - ((p.1 - 0.35) / 0.65).clamp(0.0, 1.0)));
                let label = if i == 0 { self.home_label().to_string() } else { self.tabs.tabs[i - 1].name.clone() };
                c.transformed(r.cx(), r.cy(), 1.0 + 0.07 * k_over + 0.12 * bump, 0.0, 0.0, |c| {
                    if bump > 0.0 {
                        c.ring(r.inset(-6.0 * bump), 18.0 + 6.0 * bump, 6.0 * bump, accent.alpha(0.3 * (1.0 - bump)));
                    }
                    if on {
                        c.fill(r, 18.0, accent.accent_fill());
                    } else {
                        c.fill(r, 18.0, Rgba::white(0.08 + 0.06 * hot));
                        c.ring(r, 18.0, 1.0, Rgba::white(0.07));
                        c.fill(r, 18.0, accent.alpha(0.3 * k_over));
                    }
                    if i > 0 && dragging.is_some() {
                        if over {
                            c.ring(r, 18.0, 1.5, accent);
                        } else {
                            c.dashed_round(r, 18.0, 1.5, 3.0, 2.5, Rgba::white(0.38));
                        }
                    }
                    c.text(&label, r, font, if on { ON_ACCENT } else { SOFT.mix(INK, hot.max(k_over)) }, Align::Center);
                });
            }
            if let Edit::NewTab { name, .. } = &self.edit {
                let placeholder = Self::edit_shown("");
                Self::draw_input(c, f, add, (18.0, font, false), (name, self.all, placeholder), accent);
            } else {
                let hot = f.hover(TAB_ADD, 200, EASE);
                let over = dragging == Some(Some(Drop::NewTab));
                let k_over = f.tween(TAB_ADD, 2, f32::from(over), 200, SPRING);
                c.transformed(add.cx(), add.cy(), 1.0 + 0.07 * k_over, 0.0, 0.0, |c| {
                    c.fill(add, 18.0, Rgba::white(0.08 + 0.06 * hot));
                    c.ring(add, 18.0, 1.0, Rgba::white(0.07));
                    c.fill(add, 18.0, accent.alpha(0.3 * k_over));
                    if dragging.is_some() {
                        if over {
                            c.ring(add, 18.0, 1.5, accent);
                        } else {
                            c.dashed_round(add, 18.0, 1.5, 3.0, 2.5, Rgba::white(0.38));
                        }
                    }
                    match self.add_label() {
                        Some(label) => {
                            c.icon(PLUS, (add.x + 12.0 + 8.0, add.cy()), 16.0, 2.2, SOFT, 0.0);
                            c.text(label, Rect::new(add.x + 34.0, add.y, add.w - 34.0 - 16.0 + 2.0, add.h), font, SOFT.mix(INK, hot), Align::Start);
                        }
                        None => c.icon(PLUS, (add.cx(), add.cy()), 16.0, 2.2, MUTED.mix(INK, hot), 0.0),
                    }
                });
            }
        });
    }

    /// The picker's head in the chips' place: whose apps are being chosen, how many are, and "Done".
    fn draw_pick_head(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, accent: Rgba, t: usize) {
        let row = self.lay.tabs_row();
        let x = self.lay.cx - self.lay.wide() / 2.0;
        let name = self.tabs.tabs.get(t).map_or("", |t| t.name.as_str());
        let title = tf!("Приложения для «{}»", "Choose apps for “{}”", ja: "「{}」のアプリを選択", pt: "Escolha os apps para “{}”", zh: "为“{}”选择应用", name);
        let font = Font::new(15.0, 600);
        let w = c.measure(&title, font);
        c.text(&title, Rect::new(x, row.y, w + 2.0, row.h), font, INK, Align::Start);
        let count = match self.tabs.count(t) {
            0 => t!("Пока ничего не выбрано", "Nothing selected yet", ja: "まだ何も選択されていません", pt: "Nada selecionado ainda", zh: "尚未选择").to_string(),
            1 => t!("Выбрано приложений: 1", "1 app selected", ja: "1 個のアプリを選択", pt: "1 app selecionado", zh: "已选择 1 个应用").to_string(),
            n => tf!("Выбрано приложений: {}", "{} apps selected", ja: "{} 個のアプリを選択", pt: "{} apps selecionados", zh: "已选择 {} 个应用", n),
        };
        c.text_fit(&count, Rect::new(x + w + 10.0, row.y + 1.0, 300.0, row.h), Font::new(13.0, 400), MUTED, Align::Start);
        let label = t!("Готово", "Done", ja: "完了", pt: "Concluir", zh: "完成");
        self.done_w = (c.measure(label, Font::new(13.0, 600)) + 36.0).ceil();
        Self::solid_button(c, f, PICK_DONE, self.pick_done_rect(), label, accent);
    }

    fn draw_grid(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, accent: Rgba) {
        let g = self.lay.grid();
        let page = f.tween(K_PAGE, 0, self.page as f32, 450, SPRING);
        let t0 = self.grid_t0.unwrap_or(f.now); // stamped by `draw`
        if f.now < t0 + 900 {
            self.busy_until = self.busy_until.max(t0 + 900);
        }
        let per = self.lay.per_page();
        // the pages slide inside the grid's box; a tile that lifts or swells under the pointer may reach a little beyond it
        c.clipped(Rect::new(g.x, g.y - 8.0, g.w, g.h + 16.0), |c| {
            for i in 0..self.cells.len() {
                let r = self.lay.cell(i, page);
                let v = self.home_view();
                if r.x + r.w < g.x || r.x > g.x + g.w || r.y + r.h - self.home_scroll < v.y - 8.0 || r.y - self.home_scroll > v.y + v.h + 8.0 {
                    continue;
                }
                // `itA`: each app rises 10 px into place, a row after a row and a column after a column
                let k = i % per;
                let rise = rise_since(f.now, t0, 30 + (k / self.lay.cols) as u32 * 30 + (k % self.lay.cols) as u32 * 8, 300, SNAP, 10.0, 0.94);
                rise.draw(c, (r.cx(), r.cy()), |c| self.draw_cell(c, f, i, r, accent));
            }
        });
    }

    fn draw_cell(&self, c: &mut Canvas<'_>, f: &mut Frame<'_>, i: usize, r: Rect, accent: Rgba) {
        let id = i as i32;
        let drag = self.drag.as_ref().filter(|d| d.live);
        let dragged = drag.is_some_and(|d| d.cell == i);
        let merge = f.tween(id, 3, f32::from(drag.is_some_and(|d| d.over == Some(Drop::Cell(i)))), 200, SPRING);
        let by_keys = self.keys.get() && f.hover == Some(id) && self.menu.is_none();
        let hot = if drag.is_some() { 0.0 } else { f.hover(id, 300, SPRING) };
        let down = f.tween(id, 2, f32::from(f.press == Some(id) && drag.is_none()), 150, SPRING);
        let ticked = self.picking.and_then(|t| match &self.cells[i] {
            Cell::App(a) => Some(self.tabs.has(t, &key_of(a))),
            Cell::Folder { .. } => None,
        });
        if by_keys {
            c.fill(r, 18.0, Rgba::white(0.09));
            c.ring(r, 18.0, 1.5, accent.alpha(0.55));
        }
        if merge > 0.0 {
            c.fill(r, 18.0, accent.alpha(0.2 * merge));
            c.ring(r, 18.0, 1.5, accent.alpha(merge));
        }
        let (cx, cy) = (r.cx(), r.y + 9.0 + 36.0);
        let scale = (1.0 + 0.06 * hot + 0.14 * merge) * (1.0 - 0.06 * down) * if dragged { 0.9 } else { 1.0 };
        let opacity = if dragged { 0.35 } else if ticked == Some(false) { 0.5 + 0.35 * hot } else { 1.0 };
        c.faded(opacity, |c| {
            c.transformed(cx, cy, scale, 0.0, -3.0 * hot, |c| match &self.cells[i] {
                Cell::App(a) => Self::draw_art(c, self.art(a), (cx, cy), if self.compact { 44.0 } else { TILE }),
                Cell::Folder { apps, .. } => self.draw_folder_tile(c, apps, (cx, cy)),
            });
        });
        if let Some(on) = ticked {
            // `.ck`: a round tick at the picture's top right corner
            let (x, y) = (r.cx() + 36.0 - 2.0 - 12.0, r.y + 9.0 + 2.0 + 12.0);
            let k = f.tween(id, 4, f32::from(on), 250, SPRING);
            c.circle(x, y, 12.0, Rgba::new(10.0 / 255.0, 12.0 / 255.0, 18.0 / 255.0, 0.55));
            c.ring(Rect::new(x - 12.0, y - 12.0, 24.0, 24.0), 12.0, 1.5, Rgba::pure_white(0.75 * (1.0 - k)));
            c.circle(x, y, 12.0, accent.accent_fill().fade(k));
            c.transformed(x, y, 0.4 + 0.6 * k, 0.0, 0.0, |c| c.icon(CHECK, (x, y), 12.0, 3.2, ON_ACCENT.fade(k), 0.0));
        }
        let name = match &self.cells[i] {
            Cell::App(a) => a.name.as_str(),
            Cell::Folder { name, .. } => name.as_str(),
        };
        c.text_fit(name, Rect::new(r.x + 3.0, r.y + 9.0 + 72.0 + 6.0, r.w - 6.0, 16.0), Font::new(12.5, 500), INK, Align::Center);
    }

    /// A folder's tile (`.tile.folder`): a pane of ink with up to nine of its apps in three columns.
    fn draw_folder_tile(&self, c: &mut Canvas<'_>, apps: &[App], (cx, cy): (f32, f32)) {
        let r = Rect::new(cx - TILE / 2.0, cy - TILE / 2.0, TILE, TILE);
        c.shadow(r, 16.0, 6.0, 14.0, Rgba::new(0.0, 0.0, 0.0, 0.22));
        c.fill(r, 16.0, Rgba::white(0.13));
        c.ring(r, 16.0, 1.0, Rgba::white(0.13));
        c.inset_edge(r, 16.0, 1.0, Rgba::white(0.12));
        let n = apps.len().min(9);
        let rows = n.div_ceil(3) as f32;
        let top = cy - (rows * 12.0 + (rows - 1.0) * 4.0) / 2.0;
        for (k, a) in apps.iter().take(9).enumerate() {
            Self::draw_mini(c, self.art(a), Rect::new(cx - 22.0 + (k % 3) as f32 * 16.0, top + (k / 3) as f32 * 16.0, 12.0, 12.0));
        }
    }

    fn draw_dots(&self, c: &mut Canvas<'_>, f: &mut Frame<'_>, accent: Rgba) {
        let dots = self.dots();
        let (n, last) = (self.pages(), dots.len().saturating_sub(1));
        for (i, &(p, r)) in dots.iter().enumerate() {
            let on = f32::from(p == self.page);
            let w = f.tween(DOT + p as i32, 1, 6.0 + 12.0 * on, 350, SPRING);
            let k = f.tween(DOT + p as i32, 2, on, 300, EASE);
            // an end dot with more pages beyond it is smaller
            let more = (i == 0 && p > 0) || (i == last && p + 1 < n);
            let ink = Rgba::white(0.3).mix(accent.accent_text(), k);
            if more && on < 0.5 {
                c.circle(r.cx(), r.cy(), 2.0, ink);
            } else {
                c.fill(Rect::new(r.cx() - w / 2.0, r.cy() - 3.0, w, 6.0), 3.0, ink);
            }
        }
    }

    /// A tab with nothing in it yet: what to do about it, in the grid's place.
    /// The picker's field matches no app.
    fn draw_no_match(&self, c: &mut Canvas<'_>) {
        let g = self.lay.grid();
        let text = tf!("Нет приложений по запросу «{}»", "No apps match “{}”", ja: "「{}」に一致するアプリはありません", pt: "Nenhum app corresponde a “{}”", zh: "没有与“{}”匹配的应用", self.query.trim());
        c.text_fit(&text, Rect::new(g.x, g.y + 40.0, g.w, 22.0), Font::new(15.0, 500), MUTED, Align::Center);
    }

    fn draw_empty(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, accent: Rgba) {
        let (cx, top) = (self.lay.cx, self.empty_top());
        let name = self.tab.and_then(|t| self.tabs.tabs.get(t)).map_or("", |t| t.name.as_str());
        let t0 = self.grid_t0.unwrap_or(f.now);
        let rise = rise_since(f.now, t0, 0, 300, SNAP, 8.0, 1.0);
        let title = tf!("Во вкладке «{}» пусто", "“{}” is empty", ja: "「{}」は空です", pt: "“{}” está vazia", zh: "“{}”是空的", name);
        let label = t!("Выбрать приложения", "Choose apps", ja: "アプリを選択", pt: "Escolher apps", zh: "选择应用");
        self.choose_w = (c.measure(label, Font::new(13.0, 600)) + 36.0).ceil();
        let button = self.choose_rect();
        rise.draw(c, (cx, top + 95.0), |c| {
            let tile = Rect::new(cx - 28.0, top, 56.0, 56.0);
            c.dashed_round(tile, 16.0, 1.5, 3.0, 2.5, Rgba::white(0.32));
            c.icon(PLUS, (cx, top + 28.0), 22.0, 2.0, MUTED, 0.0);
            c.text_fit(&title, Rect::new(cx - 300.0, top + 70.0, 600.0, 18.0), Font::new(15.0, 600), INK, Align::Center);
            let lines = [
                t!("Выберите приложения для этой вкладки", "Choose apps for this tab, or drag any app", ja: "このタブのアプリを選ぶか、", pt: "Escolha os apps desta aba ou arraste", zh: "为此标签页选择应用，"),
                t!("или перетащите на неё любое из «Все приложения».", "from All apps onto it.", ja: "「すべてのアプリ」からドラッグしてください。", pt: "qualquer app de Todos os apps para ela.", zh: "或从“所有应用”中拖入任意应用。"),
            ];
            for (n, line) in lines.iter().enumerate() {
                c.text(line, Rect::new(cx - 300.0, top + 98.0 + n as f32 * 19.0, 600.0, 19.0), Font::new(13.0, 400), MUTED, Align::Center);
            }
            Self::solid_button(c, f, CHOOSE, button, label, accent);
        });
    }

    /// The little picture on a tip of the onboarding card: the design animates each; here it stands at its telling moment.
    fn draw_well(c: &mut Canvas<'_>, r: Rect, n: usize, accent: Rgba) {
        c.fill(r, 14.0, Rgba::white(0.035));
        c.radial(r, 14.0, (r.cx(), r.y), (r.w * 0.6, r.h * 0.9), accent.alpha(0.16), 0.7);
        c.ring(r, 14.0, 1.0, Rgba::white(0.08));
        let at = |x: f32, y: f32, w: f32, h: f32| Rect::new(r.x + x, r.y + y, w, h);
        let tones = [(0xff9cba, 0xd6507d), (0xd4bbff, 0x8a60e6), (0x66d8c0, 0x21806c), (0xffc56e, 0xdf861c), (0x88ceff, 0x3a7de0), (0x72e3a3, 0x21925a)];
        let tile = |c: &mut Canvas<'_>, b: Rect, radius: f32, k: usize| c.gradient_angle(b, radius, 160.0, &[(0.0, raw(tones[k % 6].0)), (1.0, raw(tones[k % 6].1))]);
        match n {
            0 => {
                // a row of chips, the new one lit beside the plus, and its apps under it
                c.fill(at(12.0, 11.0, 20.0, 9.0), 4.5, Rgba::white(0.2));
                c.fill(at(35.0, 11.0, 15.0, 9.0), 4.5, Rgba::white(0.2));
                c.fill(at(53.0, 11.0, 17.0, 9.0), 4.5, accent.accent_fill());
                c.ring(at(73.0, 11.0, 9.0, 9.0), 4.5, 1.2, Rgba::white(0.55));
                c.icon(PLUS, (r.x + 77.5, r.y + 15.5), 5.0, 4.0, Rgba::white(0.85), 0.0);
                for k in 0..6 {
                    tile(c, at(26.0 + (k % 4) as f32 * 12.0, 30.0 + (k / 4) as f32 * 12.0, 8.0, 8.0), 2.5, k);
                }
            }
            1 => {
                // one app carried onto another, the folder's pane already around them
                c.fill(at(17.0, 18.0, 28.0, 28.0), 9.0, Rgba::white(0.16));
                c.ring(at(17.0, 18.0, 28.0, 28.0), 9.0, 1.0, Rgba::white(0.18));
                tile(c, at(21.0, 26.0, 10.0, 10.0), 3.0, 0);
                tile(c, at(33.0, 26.0, 10.0, 10.0), 3.0, 1);
                c.fill(at(21.0, 50.0, 20.0, 3.0), 2.0, Rgba::white(0.45));
                c.ring(at(56.0, 23.0, 18.0, 18.0), 5.5, 1.0, Rgba::white(0.22));
            }
            _ => {
                // the field with a word in it, what it found, and the two keys
                c.fill(at(12.0, 8.0, 72.0, 16.0), 8.0, Rgba::css(16, 17, 24, 0.94));
                c.ring(at(12.0, 8.0, 72.0, 16.0), 8.0, 1.5, accent.accent_text());
                c.icon(icons::SEARCH, (r.x + 21.0, r.y + 16.0), 8.0, 3.0, accent.accent_text(), 0.0);
                c.fill(at(29.0, 14.5, 30.0, 3.0), 2.0, Rgba::white(0.65));
                c.fill(at(12.0, 28.0, 72.0, 14.0), 5.0, accent.alpha(0.24));
                tile(c, at(16.0, 31.0, 8.0, 8.0), 2.5, 0);
                c.fill(at(28.0, 33.5, 26.0, 3.0), 2.0, Rgba::white(0.7));
                for (x, w, key) in [(17.0, 20.0, "Alt"), (40.0, 39.0, "Space")] {
                    c.fill(at(x, 46.0, w, 12.0), 3.5, Rgba::white(0.12));
                    c.inset_edge(at(x, 46.0, w, 12.0), 3.5, -1.5, Rgba::white(0.16));
                    c.text(key, at(x, 46.0, w, 11.0), Font::new(6.5, 600), MUTED, Align::Center);
                }
            }
        }
    }

    /// "Make it yours · three things to try": stands where the recent files will, until "Got it".
    fn draw_welcome(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, accent: Rgba) {
        let head = self.shelf_head();
        let rise = f.rise(160, 300, SNAP, 8.0, 1.0);
        let label = t!("Понятно", "Got it", ja: "OK", pt: "Entendi", zh: "知道了");
        self.got_w = (c.measure(label, Font::new(12.0, 600)) + 24.0).ceil();
        let got = self.got_it_rect();
        let hot = f.hover(GOT_IT, 200, EASE);
        let tips = [
            (t!("Группируйте приложения по вкладкам", "Group apps into tabs", ja: "アプリをタブにまとめる", pt: "Agrupe apps em abas", zh: "用标签页给应用分组"), t!("Нажмите + рядом со «Все приложения»", "Press + next to All apps", ja: "「すべてのアプリ」の横の + を押す", pt: "Pressione + ao lado de Todos os apps", zh: "点击“所有应用”旁的 +")),
            (t!("Создайте папку", "Make a folder", ja: "フォルダーを作る", pt: "Crie uma pasta", zh: "创建文件夹"), t!("Перетащите одно приложение на другое", "Drop an app on another", ja: "アプリを別のアプリに重ねる", pt: "Solte um app sobre outro", zh: "把一个应用拖到另一个上")),
            (t!("Поиск откуда угодно", "Search anywhere", ja: "どこからでも検索", pt: "Pesquise de qualquer lugar", zh: "随处搜索"), t!("Нажмите", "Press", ja: "押す:", pt: "Pressione", zh: "按")),
        ];
        rise.draw(c, (head.cx(), head.y + 60.0), |c| {
            let title = t!("Настройте под себя", "Make it yours", ja: "自分好みに", pt: "Deixe do seu jeito", zh: "打造你的专属");
            let w = c.measure(title, Font::new(13.0, 600));
            c.text(title, Rect::new(head.x, head.y, w + 2.0, head.h), Font::new(13.0, 600), INK, Align::Start);
            let rest = t!(" · три вещи, которые стоит попробовать", " · three things to try", ja: " · 試してほしい 3 つのこと", pt: " · três coisas para experimentar", zh: " · 三件值得一试的事");
            c.text_fit(rest, Rect::new(head.x + w, head.y, head.w - w - got.w - 12.0, head.h), Font::new(13.0, 400), MUTED, Align::Start);
            c.fill(got, 14.0, Rgba::white(0.08 + 0.04 * hot));
            c.text(label, got, Font::new(12.0, 600), INK, Align::Center);
            let w = (head.w - 24.0) / 3.0;
            for (n, (title, sub)) in tips.iter().enumerate() {
                let r = Rect::new(head.x + n as f32 * (w + 12.0), head.y + 34.0, w, 84.0);
                Self::card(c, r, 18.0, 0.62, 0.08);
                Self::draw_well(c, Rect::new(r.x + 10.0, r.y + 10.0, 96.0, 64.0), n, accent);
                let tx = r.x + 10.0 + 96.0 + 12.0;
                let tw = r.x + r.w - 12.0 - tx;
                c.text_fit(title, Rect::new(tx, r.cy() - 19.0, tw, 17.0), Font::new(13.0, 600), INK, Align::Start);
                let sw = c.measure(sub, Font::new(12.0, 400)).min(tw);
                c.text_fit(sub, Rect::new(tx, r.cy() + 1.0, tw, 16.0), Font::new(12.0, 400), MUTED, Align::Start);
                if n == 2 {
                    // the keys that open the search, after "Press"
                    let mut x = tx + sw + 4.0;
                    for key in ["Alt", "Space"] {
                        x += Self::kbd(c, x, r.cy() + 9.0, key) + 4.0;
                    }
                }
            }
        });
    }

    /// The picture of a recent file in a 36 px square: an image's own picture, the shell's icon, or the design's two-tone
    /// drawing of its kind with the extension on it.
    pub(super) fn draw_file(&mut self, c: &mut Canvas<'_>, n: usize, tile: Rect) {
        let Some(it) = self.recent.get(n) else { return };
        let (path, kind) = (it.path.clone(), recent_kind(it));
        c.fill(tile, 9.0, Rgba::white(0.07));
        if kind == 2 {
            self.pictures.entry(path.clone()).or_insert_with(|| c.image(&path, tile.w, tile.h));
        }
        if let Some(Some(p)) = self.pictures.get(&path) {
            return c.picture_cover(p, tile, 9.0, 1.0);
        }
        if !self.fixed
            && let Some(img) = apps::image(&path)
        {
            let s = c.scale();
            let (iw, ih) = (img.w as f32 / s, img.h as f32 / s);
            if img.thumb {
                // a thumbnail fills the tile (`object-fit: cover`)
                let k = (tile.w / iw).max(tile.h / ih);
                let dst = Rect::new(tile.cx() - iw * k / 2.0, tile.cy() - ih * k / 2.0, iw * k, ih * k);
                c.clipped(tile, |c| c.hicon(img.icon, dst, 1.0));
            } else {
                c.hicon(img.icon, Rect::new(tile.cx() - 12.0, tile.cy() - 12.0, 24.0, 24.0), 1.0);
            }
            return;
        }
        let art = if self.fixed { crate::start_demo::file_art(&path) } else { None }.unwrap_or(match kind {
            3 => FileArt { kind, back: 0xd49a2a, front: 0xf6c453, tag: "" },
            2 => FileArt { kind, back: 0x2f5fc8, front: 0x9cc4ff, tag: "" },
            _ => FileArt { kind, back: 0x6f7486, front: 0xc9cdd8, tag: "" },
        });
        let (back, front) = match art.kind {
            3 => DIR_ART,
            2 => IMG_ART,
            _ => DOC_ART,
        };
        c.glyph(back, (tile.cx(), tile.cy()), 22.0, raw(art.back));
        c.glyph(front, (tile.cx(), tile.cy()), 22.0, raw(art.front));
        if !art.tag.is_empty() {
            let font = Font::new(6.5, 700);
            let w = (c.measure(art.tag, font) + 4.0).ceil();
            let r = Rect::new(tile.cx() - w / 2.0, tile.y + tile.h - 5.0 - 9.0, w, 9.0);
            c.fill(r, 2.0, raw(art.back));
            c.text(art.tag, r, font, Rgba::pure_white(1.0), Align::Center);
        }
    }

    /// "Recent": the four files opened last, in a row of cards.
    fn draw_shelf(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
        let head = self.shelf_head();
        let heading = if self.compact { t!("Рекомендуемые", "Recommended", ja: "おすすめ", pt: "Recomendados", zh: "推荐") } else { t!("Недавние", "Recent", ja: "最近", pt: "Recentes", zh: "最近") };
        c.text(heading, head, Font::new(13.0, 600), INK, Align::Start);
        if self.recent.is_empty() {
            let r = Rect::new(head.x, head.y + 34.0, head.w, 60.0);
            c.dashed_round(r, 14.0, 1.5, 3.0, 2.5, Rgba::white(0.18));
            let label = t!("Здесь появятся недавно открытые файлы", "Files you open will show up here", ja: "最近開いたファイルがここに表示されます", pt: "Os arquivos abertos recentemente aparecem aqui", zh: "最近打开的文件会显示在这里");
            let w = c.measure(label, Font::new(13.0, 400));
            c.icon(CLOCK, (r.cx() - w / 2.0 - 5.0 - 9.0 + 14.0, r.cy()), 18.0, 1.8, MUTED, 0.0);
            c.text(label, Rect::new(r.cx() - w / 2.0 + 14.0, r.y, w + 2.0, r.h), Font::new(13.0, 400), MUTED, Align::Start);
            return;
        }
        let label = t!("Показать все", "Show all", ja: "すべて表示", pt: "Mostrar tudo", zh: "显示全部");
        let font = Font::new(12.0, 400);
        self.show_w = (c.measure(label, font) + 10.0 + 4.0 + 12.0 + 6.0).ceil();
        let r = self.show_all_rect();
        let hot = f.hover(SHOW_ALL, 200, EASE);
        c.fill(r, 8.0, Rgba::white(0.1 * hot));
        c.text(label, Rect::new(r.x + 10.0, r.y, r.w, r.h), font, MUTED, Align::Start);
        c.icon(G_RIGHT, (r.x + r.w - 6.0 - 6.0, r.cy()), 12.0, 2.4, MUTED, 0.0);
        for n in 0..self.recent.len().min(4) {
            let r = self.shelf_card(n);
            let id = RECENT + n as i32;
            let hot = f.hover(id, 200, EASE);
            Self::card(c, r, 14.0, 0.62 + 0.16 * hot, 0.08);
            self.draw_file(c, n, Rect::new(r.x + 12.0, r.cy() - 18.0, 36.0, 36.0));
            let it = &self.recent[n];
            let tx = r.x + 12.0 + 36.0 + 12.0;
            let tw = r.x + r.w - 12.0 - tx;
            c.text_fit(&it.name, Rect::new(tx, r.cy() - 17.0, tw, 16.0), Font::new(13.0, 500), INK, Align::Start);
            c.text_fit(&it.when, Rect::new(tx, r.cy() + 1.0, tw, 15.0), Font::new(12.0, 400), DIM, Align::Start);
        }
    }

    /// The foot: the account, what the keys do, the settings and the power button.
    fn draw_foot(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, accent: Rgba) {
        let foot = self.lay.foot();
        if self.compact {
            let a = self.lay.area;
            c.fill(Rect::new(a.x, foot.y - 8.0, a.w, a.y + a.h - foot.y + 8.0), 0.0, Rgba::white(0.035));
            c.fill(Rect::new(a.x, foot.y - 8.0, a.w, 1.0), 0.0, Rgba::white(0.09));
        }
        let cy = foot.cy();
        let (name, sub) = (&self.user.0, &self.user.1);
        let (nf, sf) = (Font::new(13.0, 500), Font::new(12.0, 400));
        let tw = c.measure(name, nf).max(c.measure(sub, sf)).ceil().min(220.0).min((foot.w - 160.0).max(1.0));
        self.user_w = 8.0 + 32.0 + 10.0 + tw + 12.0;
        let [user, settings, power] = self.foot_rects();
        c.fill(user, 12.0, Rgba::white(0.1 * f.hover(USER, 200, EASE)));
        let (bx, by) = (user.x + 8.0 + 16.0, cy);
        let face = Rect::new(bx - 16.0, by - 16.0, 32.0, 32.0);
        let picture = if self.fixed { HICON::default() } else { apps::avatar() };
        if picture.is_invalid() {
            // the initial on a solid accent fill (`aF`, `onA`)
            c.circle(bx, by, 16.0, accent.accent_fill());
            let initial: String = name.chars().next().into_iter().flat_map(char::to_uppercase).collect();
            c.text(&initial, face, Font::new(13.0, 600), ON_ACCENT, Align::Center);
        } else {
            c.hicon(picture, face, 1.0);
            c.ring(face, 16.0, 1.0, accent.alpha(0.4));
        }
        let tx = user.x + 8.0 + 32.0 + 10.0;
        c.text_fit(name, Rect::new(tx, cy - 16.0, tw + 2.0, 16.0), nf, INK, Align::Start);
        // the foot's own line (a file was pinned) takes the second line for a moment
        match (!self.fixed).then(apps::current_note).flatten() {
            Some(note) => c.text_fit(&note, Rect::new(tx, cy + 1.0, 300.0, 15.0), sf, accent.accent_text(), Align::Start),
            None => c.text_fit(sub, Rect::new(tx, cy + 1.0, tw + 2.0, 15.0), sf, MUTED, Align::Start),
        }

        for (id, r, glyph) in [(SETTINGS, settings, icons::GEAR), (POWER, power, icons::POWER)] {
            let hot = f.hover(id, 200, EASE).max(f32::from(id == POWER && self.power_menu_open()));
            c.fill(r, 12.0, Rgba::white(0.1 * hot));
            c.icon(glyph, (r.cx(), r.cy()), 18.0, 1.8, SOFT, 0.0);
        }

        // the keys, in the middle: only where the foot is wide enough for them
        let esc = if self.folder.is_some() {
            t!("закрыть папку", "close folder", ja: "フォルダーを閉じる", pt: "fechar pasta", zh: "关闭文件夹")
        } else if self.recent_view || (self.picking.is_some() && self.query.is_empty()) {
            t!("назад", "back", ja: "戻る", pt: "voltar", zh: "返回")
        } else if !self.query.is_empty() {
            t!("очистить", "clear", ja: "クリア", pt: "limpar", zh: "清除")
        } else {
            t!("закрыть", "close", ja: "閉じる", pt: "fechar", zh: "关闭")
        };
        let hints: [(&[&str], &str); 4] = [
            (&["\u{2191}\u{2193}\u{2190}\u{2192}"], t!("выбор", "move", ja: "移動", pt: "mover", zh: "移动")),
            (&["Enter"], t!("открыть", "open", ja: "開く", pt: "abrir", zh: "打开")),
            (&["Ctrl", "1\u{2013}9"], t!("рабочие столы", "desktops", ja: "デスクトップ", pt: "áreas de trabalho", zh: "桌面")),
            (&["Esc"], esc),
        ];
        // with a query typed the keys are the search's: Ctrl+Enter and Tab stand where the desktops' did
        let found: [(&[&str], &str); 2] = [
            (&["Ctrl", "Enter"], t!("показать в папке", "show in folder", ja: "フォルダーに表示", pt: "mostrar na pasta", zh: "在文件夹中显示")),
            (&["Tab"], t!("фильтр", "filter", ja: "フィルター", pt: "filtro", zh: "筛选")),
        ];
        let (kf, hf) = (Font::new(11.0, 500), Font::new(12.0, 400));
        let shown: Vec<&(&[&str], &str)> = if self.searching() {
            vec![&hints[0], &hints[1], &found[0], &found[1], &hints[3]]
        } else {
            hints.iter().enumerate().filter(|(i, _)| *i != 2 || (self.lay.desks && self.desks.len() > 1)).map(|(_, h)| h).collect()
        };
        let width = |c: &mut Canvas<'_>, h: &(&[&str], &str)| h.0.iter().map(|k| (c.measure(k, kf) + 12.0).ceil()).sum::<f32>() + (h.0.len() as f32 - 1.0) * 3.0 + 6.0 + c.measure(h.1, hf);
        let total: f32 = shown.iter().map(|h| width(c, h)).sum::<f32>() + (shown.len() as f32 - 1.0) * 16.0;
        if total > settings.x - (user.x + user.w) - 32.0 {
            return;
        }
        let mut x = (foot.cx() - total / 2.0).max(user.x + user.w + 16.0).round();
        for h in shown {
            for (n, key) in h.0.iter().enumerate() {
                x += Self::kbd(c, x, cy, key) + if n + 1 < h.0.len() { 3.0 } else { 6.0 };
            }
            let w = c.measure(h.1, hf);
            c.text(h.1, Rect::new(x, cy - 9.0, w + 2.0, 18.0), hf, MUTED, Align::Start);
            x += w + 16.0;
        }
    }

    pub(super) fn draw_body(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, accent: Rgba) {
        if self.lay.desks {
            // a row wider than the screen is cut at the row's ends (and scrolls with the wheel)
            let row = self.desk_row();
            c.clipped(Rect::new(row.x, row.y - 30.0, row.w, row.h + 40.0), |c| self.draw_desks(c, f, accent));
        }
        self.draw_field(c, f, accent);
        if self.searching() {
            self.draw_list(c, f, accent);
        } else {
            // the list of all recent files slides in over the tabs and the grid, which slide away
            let view = f.tween(K_VIEW, 0, f32::from(self.recent_view), 300, SNAP);
            if view > 0.0 {
                c.faded(view, |c| c.transformed(0.0, 0.0, 1.0, 0.0, 8.0 * (1.0 - view), |c| self.draw_recent_view(c, f, accent)));
            }
            if view < 1.0 {
                c.faded(1.0 - view, |c| {
                    match self.picking {
                        Some(t) => self.draw_pick_head(c, f, accent, t),
                        None => self.draw_tabs(c, f, accent),
                    }
                    let v = self.home_view();
                    if v.h > 0.0 {
                    c.clipped(v, |c| c.transformed(0.0, 0.0, 1.0, 0.0, -self.home_scroll, |c| {
                    self.draw_grid(c, f, accent);
                    if ((self.compact_home() && !self.compact_all) || (!self.compact && self.pinned_home && self.tab.is_none() && self.picking.is_none())) && self.cells.is_empty() {
                        let g = self.lay.grid();
                        let msg = t!("Закрепите приложения из списка всех приложений", "Pin apps from All apps", ja: "すべてのアプリからピン留め", pt: "Fixe apps em Todos os apps", zh: "从所有应用中固定应用");
                        c.text_fit(msg, g, Font::new(14.0, 400), MUTED, Align::Center);
                    }
                    if self.empty_tab() {
                        self.draw_empty(c, f, accent);
                    }
                    if self.picking.is_some() && self.cells.is_empty() {
                        self.draw_no_match(c);
                    }
                    self.draw_dots(c, f, accent);
                    if self.lay.shelf && self.welcome() {
                        self.draw_welcome(c, f, accent);
                    } else if self.shelf_shown() {
                        self.draw_shelf(c, f);
                    }
                    }));
                    self.draw_scrollbar(c, f, SCROLL_HOME);
                    }
                });
            }
        }
        self.draw_foot(c, f, accent);
        self.draw_folder(c, f, accent);
        self.draw_ghost(c);
        self.draw_menu(c, f, accent);
        self.draw_toast(c, f, accent);
    }
}
