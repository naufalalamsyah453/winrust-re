//! What the launcher draws besides its grid: the list of recent files, and what stands over the rest
//! (an open folder, a menu, the toast, the app being dragged).
use super::*;

impl StartPanel {
    /// "Show all": every recent file in a list, by day, with the kinds to keep to on the right of its head.
    pub(super) fn draw_recent_view(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, accent: Rgba) {
        let label = t!("Недавние", "Recent", ja: "最近", pt: "Recentes", zh: "最近");
        self.back_w = (6.0 + 18.0 + 6.0 + c.measure(label, Font::new(15.0, 600)) + 12.0).ceil();
        let back = self.back_rect();
        c.fill(back, 10.0, Rgba::white(0.1 * f.hover(BACK, 200, EASE)));
        c.icon(G_LEFT, (back.x + 6.0 + 9.0, back.cy()), 18.0, 2.2, INK, 0.0);
        c.text(label, Rect::new(back.x + 30.0, back.y, back.w - 30.0, back.h), Font::new(15.0, 600), INK, Align::Start);
        let labels = [
            t!("Все", "All", ja: "すべて", pt: "Todos", zh: "全部"),
            t!("Папки", "Folders", ja: "フォルダー", pt: "Pastas", zh: "文件夹"),
            t!("Изображения", "Images", ja: "画像", pt: "Imagens", zh: "图片"),
            t!("Документы", "Documents", ja: "文書", pt: "Documentos", zh: "文档"),
        ];
        let font = Font::new(12.5, 500);
        let mut x = self.lay.cx + self.lay.wide() / 2.0;
        for k in (0..4).rev() {
            let count = self.recent.iter().filter(|r| FILTER_KIND[k] == 0 || recent_kind(r) == FILTER_KIND[k]).count().to_string();
            let (lw, nw) = (c.measure(labels[k], font), c.measure(&count, font.tabular()));
            let w = (12.0 + lw + 6.0 + nw + 12.0).ceil();
            x -= w;
            let r = Rect::new(x, back.y + 3.0, w, 30.0);
            self.filter_rects[k] = r;
            let on = self.recent_filter == k;
            let hot = f.hover(FILTER + k as i32, 200, EASE);
            if on {
                c.fill(r, 15.0, accent.accent_fill());
            } else {
                c.fill(r, 15.0, Rgba::white(0.08 + 0.06 * hot));
                c.ring(r, 15.0, 1.0, Rgba::white(0.07));
            }
            c.text(labels[k], Rect::new(r.x + 12.0, r.y, lw + 2.0, r.h), font, if on { ON_ACCENT } else { SOFT }, Align::Start);
            c.text(&count, Rect::new(r.x + 12.0 + lw + 6.0, r.y, nw + 2.0, r.h), font.tabular(), if on { ON_ACCENT.fade(0.7) } else { DIM }, Align::Start);
            x -= 4.0;
        }
        let list = self.list_rect();
        c.shadow(list, 20.0, 24.0, 60.0, Rgba::new(0.0, 0.0, 0.0, 0.35));
        Self::card(c, list, 20.0, 0.72, 0.09);
        let rows = self.recent_rows();
        if rows.is_empty() {
            c.icon(CLOCK, (list.cx(), list.cy() - 26.0), 26.0, 1.7, DIM, 0.0);
            c.text(t!("Здесь пока ничего нет", "Nothing here yet", ja: "ここにはまだ何もありません", pt: "Nada por aqui ainda", zh: "这里还没有内容"), Rect::new(list.x, list.cy() - 4.0, list.w, 18.0), Font::new(13.0, 500), SOFT, Align::Center);
            c.text(t!("Здесь появятся недавно открытые файлы", "Files you open will show up here", ja: "最近開いたファイルがここに表示されます", pt: "Os arquivos abertos recentemente aparecem aqui", zh: "最近打开的文件会显示在这里"), Rect::new(list.x, list.cy() + 18.0, list.w, 16.0), Font::new(12.0, 400), DIM, Align::Center);
        }
        c.clipped(list, |c| {
        for (i, r, cap) in rows {
            let day = self.recent[i].day;
            if let Some(y) = cap {
                let title = match day {
                    0 => t!("Сегодня", "Today", ja: "今日", pt: "Hoje", zh: "今天"),
                    1 => t!("Вчера", "Yesterday", ja: "昨日", pt: "Ontem", zh: "昨天"),
                    _ => t!("Ранее", "Earlier", ja: "以前", pt: "Anteriormente", zh: "更早"),
                };
                c.text(title, Rect::new(r.x + 12.0, y + 10.0, 300.0, 16.0), Font::new(12.0, 500), DIM, Align::Start);
            }
            let buttons = self.row_buttons(i, r);
            let on = f.hover == Some(R_OPEN + i as i32) || buttons.iter().any(|(id, _)| f.hover == Some(*id));
            let hot = f.tween(R_OPEN + i as i32, 1, f32::from(on), 150, EASE);
            c.fill(r, 12.0, Rgba::white(0.06 * hot));
            self.draw_file(c, i, Rect::new(r.x + 12.0, r.cy() - 18.0, 36.0, 36.0));
            let it = &self.recent[i];
            let tx = r.x + 12.0 + 36.0 + 12.0;
            let tw = r.x + r.w - 8.0 - buttons.len() as f32 * 34.0 - 12.0 - tx;
            c.text_fit(&it.name, Rect::new(tx, r.cy() - 17.0, tw, 16.0), Font::new(13.0, 500), INK, Align::Start);
            let parent = std::path::Path::new(&it.path).parent().map_or_else(String::new, |p| p.to_string_lossy().into_owned());
            c.text_fit(&parent, Rect::new(tx, r.cy() + 1.0, tw, 15.0), Font::new(12.0, 400), DIM, Align::Start);
            if hot > 0.5 {
                for (id, b) in buttons {
                    c.fill(b, 8.0, Rgba::white(0.1 * f.hover(id, 200, EASE)));
                    match id {
                        id if id >= R_TERM => c.icon(TERMINAL, (b.cx(), b.cy()), 15.0, 1.9, SOFT, 0.0),
                        id if id >= R_REMOVE => c.icon(CROSS, (b.cx(), b.cy()), 11.0, 2.6, SOFT, 0.0),
                        _ => c.icon(G_REVEAL, (b.cx(), b.cy()), 15.0, 1.9, SOFT, 0.0),
                    }
                }
            } else {
                let when = it.when.rsplit_once(", ").map_or(it.when.as_str(), |(_, time)| time);
                c.text_fit(when, Rect::new(r.x + r.w - 8.0 - 150.0, r.y, 150.0, r.h), Font::new(12.0, 400).tabular(), DIM, Align::End);
            }
        }
        });
        self.draw_scrollbar(c, f, SCROLL_RECENT);
    }

    /// The open folder: the launcher dims behind it and its apps stand in a box that grew out of its tile.
    pub(super) fn draw_folder(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, accent: Rgba) {
        let open = f.tween(K_FOLDER, 0, f32::from(self.folder.is_some()), if self.folder.is_some() { 320 } else { 180 }, SNAP);
        if open <= 0.005 {
            self.folder_was = self.folder;
            return;
        }
        let Some(slot) = self.folder.or(self.folder_was) else { return };
        let Some((b, cols, origin)) = self.folder_box(slot) else { return };
        let Some((_, name, apps)) = self.folder_cell(slot).map(|(i, n, a)| (i, n.to_string(), a.to_vec())) else { return };
        let a = self.lay.area;
        c.fill(a, 0.0, Rgba::css(5, 7, 12, 0.42 * open));
        c.faded(open, |c| {
            c.transformed(origin.0, origin.1, 0.16 + 0.84 * open, 0.0, 0.0, |c| {
                c.shadow(b, 28.0, 40.0, 100.0, Rgba::new(0.0, 0.0, 0.0, 0.6));
                c.ring(b.inset(-1.0), 29.0, 1.0, Rgba::new(0.0, 0.0, 0.0, 0.5));
                c.fill(b, 28.0, Rgba::css(16, 17, 24, 0.84));
                c.ring(b, 28.0, 1.0, Rgba::white(0.1));
                c.inset_edge(b, 28.0, 1.0, Rgba::white(0.08));
                let font = Font::new(17.0, 600);
                let title = Rect::new(b.x + 24.0, b.y + 14.0, b.w - 48.0, 44.0);
                if let Edit::Folder { name } = &self.edit {
                    let w = (c.measure(name, font).max(70.0) + 32.0).min(title.w - 40.0);
                    Self::draw_input(c, f, Rect::new(title.cx() - w / 2.0, title.cy() - 18.0, w, 36.0), (10.0, font, true), (name, self.all, ""), accent);
                } else {
                    let w = (c.measure(&name, font) + 24.0).min(title.w - 40.0);
                    let r = Rect::new(title.cx() - w / 2.0, title.cy() - 18.0, w, 36.0);
                    c.fill(r, 10.0, Rgba::white(0.08 * f.hover(F_TITLE, 200, EASE)));
                    c.text_fit(&name, r, font, INK, Align::Center);
                }
                let x = Rect::new(b.x + b.w - 16.0 - 30.0, b.y + 14.0 + 7.0, 30.0, 30.0);
                let hot = f.hover(F_CLOSE, 180, EASE);
                c.circle(x.cx(), x.cy(), 15.0, Rgba::white(0.07 + 0.09 * hot));
                c.icon(CROSS, (x.cx(), x.cy()), 12.0, 2.4, MUTED.mix(INK, hot), 90.0 * hot);
                let v = Self::folder_view(b);
                c.clipped(v, |c| {
                for (k, app) in apps.iter().enumerate() {
                    let r = self.folder_kid(b, cols, k);
                    if r.y + r.h < v.y || r.y > v.y + v.h { continue; }
                    let id = KID + k as i32;
                    let hot = f.hover(id, 300, SPRING);
                    let by_keys = self.keys.get() && f.hover == Some(id);
                    if by_keys {
                        c.fill(r, 18.0, Rgba::white(0.09));
                        c.ring(r, 18.0, 1.5, accent.alpha(0.55));
                    }
                    let (cx, cy) = (r.cx(), r.y + 9.0 + 36.0);
                    c.transformed(cx, cy, 1.0 + 0.06 * hot, 0.0, -3.0 * hot, |c| Self::draw_art(c, self.art(app), (cx, cy), TILE));
                    c.text_fit(&app.name, Rect::new(r.x + 4.0, r.y + 87.0, r.w - 8.0, 16.0), Font::new(12.5, 500), INK, Align::Center);
                }
                });
                if self.folder.is_some() { self.draw_scrollbar(c, f, SCROLL_FOLDER); }
            });
        });
    }

    /// The launcher's own menu (`.cm`): 236 wide, rows of 36 with an icon, captions and rules between the groups; a submenu stands
    /// beside it in the same style.
    pub(super) fn draw_menu(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, accent: Rgba) {
        let open = f.tween(K_MENU, 0, f32::from(self.menu.is_some()), 140, SNAP);
        let Some(m) = &self.menu else { return };
        let b = self.menu_rect(m);
        let (rows, sub) = (self.menu_rows(), self.sub_rect().zip(m.sub.as_ref()));
        let sub_rows = self.sub_rows();
        c.faded(open, |c| {
            let (ox, oy) = if matches!(&m.of, MenuOf::Power) { (b.x + b.w, b.y + b.h) } else { (b.x, b.y) };
            c.transformed(ox, oy, 0.95 + 0.05 * open, 0.0, 0.0, |c| {
                Self::draw_menu_box(c, f, accent, b, &m.rows, rows, MENU, sub.map(|s| s.1.0));
                if let Some((sb, (_, srows))) = sub {
                    Self::draw_menu_box(c, f, accent, sb, srows, sub_rows, MENU_SUB, None);
                }
            });
        });
    }

    /// One box of the menu: `ids` are the rows' places, `base` the first id (`MENU` or `MENU_SUB`), `open` the submenu that is open
    /// beside it (its row stays lit).
    #[allow(clippy::too_many_arguments)]
    fn draw_menu_box(c: &mut Canvas<'_>, f: &mut Frame<'_>, accent: Rgba, b: Rect, menu: &[MenuRow], ids: Vec<(usize, Rect)>, base: i32, open: Option<SubOf>) {
        c.shadow(b, 14.0, 20.0, 50.0, Rgba::new(0.0, 0.0, 0.0, 0.5));
        c.ring(b.inset(-1.0), 15.0, 1.0, Rgba::new(0.0, 0.0, 0.0, 0.5));
        c.fill(b, 14.0, Rgba::css(16, 17, 24, 0.92));
        c.ring(b, 14.0, 1.0, Rgba::white(0.1));
        for (i, r) in ids {
            match &menu[i] {
                MenuRow::Rule => c.fill(Rect::new(r.x + 2.0, r.y + 5.0, r.w - 4.0, 1.0), 0.0, Rgba::white(0.08)),
                MenuRow::Head(text) => c.text_fit(text, Rect::new(r.x + 10.0, r.y + 7.0, r.w - 20.0, 16.0), Font::new(12.0, 500), DIM, Align::Start),
                MenuRow::Sub { icon, label, note, of } => {
                    let hot = f.hover(base + i as i32, 120, EASE).max(f32::from(open == Some(*of)));
                    c.fill(r, 9.0, Rgba::white(0.09 * hot));
                    c.icon(icon, (r.x + 10.0 + 8.0, r.cy()), 16.0, 1.9, MUTED, 0.0);
                    let chevron = r.x + r.w - 10.0 - 7.0;
                    c.icon(G_RIGHT, (chevron, r.cy()), 14.0, 2.0, DIM, 0.0);
                    let mut right = chevron - 7.0 - 6.0;
                    if !note.is_empty() {
                        let w = c.measure(note, Font::new(12.0, 500));
                        c.text(note, Rect::new(right - w, r.y, w, r.h), Font::new(12.0, 500), DIM, Align::Start);
                        right -= w + 8.0;
                    }
                    c.text_fit(label, Rect::new(r.x + 36.0, r.y, (right - r.x - 36.0).max(0.0), r.h), Font::new(13.0, 400), INK, Align::Start);
                }
                MenuRow::Item { icon, label, danger, on, hint, .. } => {
                    let hot = f.hover(base + i as i32, 120, EASE);
                    c.fill(r, 9.0, if *danger { Rgba::new(229.0 / 255.0, 72.0 / 255.0, 77.0 / 255.0, 0.14 * hot) } else { Rgba::white(0.09 * hot) });
                    c.icon(icon, (r.x + 10.0 + 8.0, r.cy()), 16.0, 1.9, if *danger { DANGER } else { MUTED }, 0.0);
                    let mut tw = r.w - 36.0 - 10.0 - if *on { 22.0 } else { 0.0 };
                    if !hint.is_empty() {
                        let left = crate::ui::menu::kbd(c, r.x + r.w - 10.0, r.cy(), hint);
                        tw = tw.min(left - (r.x + 36.0));
                    }
                    c.text_fit(label, Rect::new(r.x + 36.0, r.y, tw, r.h), Font::new(13.0, 400), if *danger { DANGER } else { INK }, Align::Start);
                    if *on {
                        c.icon(CHECK, (r.x + r.w - 10.0 - 7.5, r.cy()), 15.0, 2.6, accent.accent_text(), 0.0);
                    }
                }
            }
        }
    }

    /// The line at the foot of the launcher that says what just happened, with Undo for a deleted tab.
    pub(super) fn draw_toast(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, accent: Rgba) {
        self.undo_rect = None;
        let Some(toast) = &mut self.toast else { return };
        let t0 = toast.t0.unwrap_or(f.now); // stamped by `draw`
        let life = if toast.undo.is_some() { 4200.0 } else { 2200.0 };
        let t = if toast.still { 300.0 } else { f.now.saturating_sub(t0) as f32 };
        if t >= life {
            self.toast = None;
            return;
        }
        if !toast.still {
            self.busy_until = self.busy_until.max(t0 + life as u64 + 20);
        }
        // `t2`/`t4`: it rises 10 px in, stands, and sinks 6 px out at the end
        let (rise, fall) = (SNAP.ease((t / 260.0).min(1.0)), ((t - (life - 330.0)) / 330.0).clamp(0.0, 1.0));
        let (font, undo) = (Font::new(13.0, 500), t!("Отменить", "Undo", ja: "元に戻す", pt: "Desfazer", zh: "撤销"));
        let tw = c.measure(&toast.text, font).min(self.lay.wide() - 140.0);
        let uw = if toast.undo.is_some() { (c.measure(undo, Font::new(13.0, 600)) + 24.0).ceil() } else { 0.0 };
        let w = 16.0 + 16.0 + 10.0 + tw + 10.0 + if uw > 0.0 { uw - 4.0 } else { 0.0 } + 6.0;
        let a = self.lay.area;
        let b = Rect::new((self.lay.cx - w / 2.0).round(), a.y + a.h - 20.0 - 40.0, w, 40.0);
        let u = (uw > 0.0).then(|| Rect::new(b.x + b.w - 6.0 - uw, b.y + 5.0, uw, 30.0));
        self.undo_rect = u.filter(|_| fall <= 0.0);
        let text = toast.text.clone();
        c.faded(rise * (1.0 - fall), |c| {
            c.transformed(b.cx(), b.cy(), 1.0, 0.0, 10.0 * (1.0 - rise) + 6.0 * fall, |c| {
                c.shadow(b, 20.0, 16.0, 40.0, Rgba::new(0.0, 0.0, 0.0, 0.5));
                c.ring(b.inset(-1.0), 21.0, 1.0, Rgba::new(0.0, 0.0, 0.0, 0.5));
                c.fill(b, 20.0, Rgba::css(16, 17, 24, 0.92));
                c.ring(b, 20.0, 1.0, Rgba::white(0.1));
                c.icon(CHECK, (b.x + 16.0 + 8.0, b.cy()), 16.0, 2.4, accent.accent_text(), 0.0);
                c.text_fit(&text, Rect::new(b.x + 42.0, b.y, tw + 2.0, b.h), font, INK, Align::Start);
                if let Some(u) = u {
                    c.fill(u, 15.0, Rgba::white(0.08 + 0.06 * f.hover(UNDO, 200, EASE)));
                    c.text(undo, u, Font::new(13.0, 600), accent.accent_text(), Align::Center);
                }
            });
        });
    }

    /// The app being dragged, under the pointer.
    pub(super) fn draw_ghost(&self, c: &mut Canvas<'_>) {
        let Some(d) = self.drag.as_ref().filter(|d| d.live) else { return };
        let (x, y) = d.at;
        c.faded(0.92, |c| c.transformed(x, y, 1.08, 0.0, 0.0, |c| Self::draw_art(c, self.art(&d.app), (x, y), TILE)));
    }
}
