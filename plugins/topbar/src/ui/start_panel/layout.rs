//! Where everything of the launcher stands: the measures for a screen and a bar (`Lay`), and the boxes of the desktops,
//! chips, pages, shelf, foot, lists, folders and menus the drawing and the pointer share.
use super::*;

/// Where everything stands for a screen, a bar and a number of pages.
#[derive(Clone, Copy, Debug)]
pub(super) struct Lay {
    /// The screen without the bar, in the box's own DIPs.
    pub(super) area: Rect,
    pub(super) cx: f32,
    pub(super) cols: usize,
    pub(super) rows: usize,
    pub(super) desks: bool,
    pub(super) shelf: bool,
    pub(super) top: f32,
}

impl Lay {
    /// The design is drawn for 1440 × 844 above a bar of 56. A lower screen gives up, in this order, the desktops, a row of the
    /// grid and the recent files; a narrower one columns; a higher one moves everything down a little.
    pub(super) fn new(screen: (f32, f32), side: Side, bar: f32, want_desks: bool) -> Self {
        let area = match side {
            Side::Bottom => Rect::new(0.0, 0.0, screen.0, screen.1 - bar),
            Side::Left => Rect::new(bar, 0.0, screen.0 - bar, screen.1),
            Side::Right => Rect::new(0.0, 0.0, screen.0 - bar, screen.1),
        };
        let cols = (((area.w - 48.0) / CELL).floor() as usize).clamp(1, 8);
        let need = |desks: bool, rows: usize, shelf: bool| {
            28.0 + if desks { DESKS_H + 28.0 } else { 0.0 } + FIELD_H + 12.0 + 44.0 + 16.0 + rows as f32 * CELL + 26.0 + if shelf { 12.0 + 94.0 } else { 0.0 } + 12.0 + 48.0 + 16.0
        };
        let (mut desks, mut rows, mut shelf) = (want_desks, 3, true);
        if need(desks, rows, shelf) > area.h {
            desks = false;
        }
        if need(desks, rows, shelf) > area.h {
            rows = 2;
        }
        if need(desks, rows, shelf) > area.h {
            shelf = false;
        }
        let spare = (area.h - need(desks, rows, shelf)).max(0.0);
        Self { area, cx: (area.x + area.w / 2.0).round(), cols, rows, desks, shelf, top: area.y + 28.0 + (spare * 0.3).floor() }
    }

    /// Windows 11-like floating launcher: app grid, two-column recommendations and account footer.
    pub(super) fn compact(screen: (f32, f32)) -> Self {
        let area = Rect::new(0.0, 0.0, screen.0, screen.1);
        let cols = (((area.w - 32.0) / CELL).floor() as usize).clamp(1, 6);
        let need = |rows: usize, shelf: bool| 24.0 + FIELD_H + 12.0 + 44.0 + 16.0 + rows as f32 * CELL + 26.0 + if shelf { 168.0 } else { 0.0 } + 12.0 + 48.0 + 16.0;
        let mut rows = 3;
        while rows > 1 && need(rows, true) > area.h { rows -= 1; }
        let shelf = need(rows, true) <= area.h;
        if !shelf {
            rows = 3;
            while rows > 1 && need(rows, false) > area.h { rows -= 1; }
        }
        let spare = (area.h - need(rows, shelf)).max(0.0);
        Self { area, cx: (area.w / 2.0).round(), cols, rows, desks: false, shelf, top: 24.0 + (spare * 0.15).floor() }
    }

    pub(super) fn per_page(&self) -> usize {
        self.cols * self.rows
    }

    fn grid_w(&self) -> f32 {
        self.cols as f32 * CELL
    }

    /// The width of the recent files, the picker's head and the foot.
    pub(super) fn wide(&self) -> f32 {
        WIDE.min((self.area.w - 24.0).max(1.0)).min((self.grid_w() - 56.0).max(96.0))
    }

    pub(super) fn field(&self) -> Rect {
        let w = FIELD_W.min((self.area.w - 32.0).max(1.0));
        let short = self.area.h < 400.0;
        let top = if short { self.area.y + 8.0 } else { self.top };
        Rect::new(self.cx - w / 2.0, top + if self.desks { DESKS_H + 28.0 } else { 0.0 }, w, if short { 44.0 } else { FIELD_H })
    }

    /// The row of chips: 12 under the field, 44 high.
    pub(super) fn tabs_row(&self) -> Rect {
        let f = self.field();
        let gap = if self.area.h < 400.0 { 6.0 } else { 12.0 };
        Rect::new(self.cx - self.grid_w() / 2.0, f.y + f.h + gap, self.grid_w(), 44.0)
    }

    pub(super) fn grid(&self) -> Rect {
        let t = self.tabs_row();
        Rect::new(t.x, t.y + t.h + if self.area.h < 400.0 { 8.0 } else { 16.0 }, self.grid_w(), self.rows as f32 * CELL)
    }

    /// The box of cell `i` when the pages stand at `page` (a fraction while they slide).
    pub(super) fn cell(&self, i: usize, page: f32) -> Rect {
        let (g, per) = (self.grid(), self.per_page());
        let (p, k) = (i / per, i % per);
        Rect::new(g.x + (k % self.cols) as f32 * CELL + (p as f32 - page) * g.w, g.y + (k / self.cols) as f32 * CELL, CELL, CELL)
    }

    /// The top of what stands under the grid (the recent files, the card): 12 under the grid, or under its page dots.
    pub(super) fn under_grid(&self, paged: bool) -> f32 {
        let g = self.grid();
        g.y + g.h + if paged { 26.0 } else { 0.0 } + 12.0
    }

    pub(super) fn foot(&self) -> Rect {
        Rect::new(self.cx - self.wide() / 2.0, self.area.y + self.area.h - 16.0 - 48.0, self.wide(), 48.0)
    }
}

impl StartPanel {
    // ---- geometry ----

    /// Scrollable body below the fixed search and tabs and above the fixed footer.
    pub(super) fn home_view(&self) -> Rect {
        let a = self.lay.area;
        let top = self.lay.grid().y - 8.0;
        Rect::new(a.x, top, a.w, (self.lay.foot().y - 8.0 - top).max(0.0))
    }

    pub(super) fn home_scroll_max(&self) -> f32 {
        let g = self.lay.grid();
        let mut end = g.y + g.h + if self.pages() > 1 { 26.0 } else { 0.0 };
        if self.empty_tab() {
            end = end.max(self.empty_top() + 190.0);
        }
        if self.lay.shelf && self.welcome() {
            end = end.max(self.shelf_head().y + 118.0);
        } else if self.shelf_shown() {
            let head = self.shelf_head();
            let bottom = if self.recent.is_empty() { head.y + 94.0 } else {
                let r = self.shelf_card(self.recent.len().min(4) - 1);
                r.y + r.h
            };
            end = end.max(bottom);
        }
        let v = self.home_view();
        (end + 8.0 - v.y - v.h).max(0.0)
    }

    pub(super) fn reveal_home(&mut self, i: usize) {
        let r = self.lay.cell(i, self.page as f32);
        let v = self.home_view();
        self.home_scroll = Self::reveal_scroll(self.home_scroll, r.y, r.y + r.h, v, self.home_scroll_max());
    }

    fn reveal_scroll(offset: f32, top: f32, bottom: f32, view: Rect, max: f32) -> f32 {
        let next = if top < view.y + offset || bottom - top > view.h { top - view.y }
            else if bottom > view.y + view.h + offset { bottom - view.y - view.h } else { offset };
        next.clamp(0.0, max)
    }

    /// (viewport, maximum offset, current offset). Recent uses row indices; the other views use DIPs.
    pub(super) fn scroll_spec(&self, id: i32) -> Option<(Rect, f32, f32)> {
        let (mut v, max, offset) = match id {
            SCROLL_HOME => (self.home_view(), self.home_scroll_max(), self.home_scroll),
            SCROLL_LIST => (self.list_view(), self.list_scroll_max(), self.list_scroll),
            SCROLL_RECENT => (self.list_rect(), self.recent_scroll_max() as f32, self.recent_scroll as f32),
            SCROLL_FOLDER => {
                let slot = self.folder.or(self.folder_was)?;
                let (b, cols, _) = self.folder_box(slot)?;
                (Self::folder_view(b), self.folder_scroll_max(slot, b, cols), self.folder_scroll)
            }
            _ => return None,
        };
        if max <= 0.0 || v.h <= 1.0 { return None; }
        // Put the handle in the right gutter, never over the last application.
        if id == SCROLL_HOME {
            let g = self.lay.grid();
            let a = self.lay.area;
            let right = (g.x + g.w + 12.0).min(a.x + a.w - 6.0);
            v.x = right - 12.0;
            v.w = 12.0;
        } else {
            v.x += v.w - 12.0;
            v.w = 12.0;
        }
        Some((v, max, offset.clamp(0.0, max)))
    }

    pub(super) fn scroll_geometry(&self, id: i32) -> Option<(Rect, Rect, f32)> {
        let (v, max, offset) = self.scroll_spec(id)?;
        let track = Rect::new(v.x, v.y + 2.0, v.w, (v.h - 4.0).max(1.0));
        let ratio = if id == SCROLL_RECENT {
            let n = self.recent_indices().len().max(1) as f32;
            ((n - max) / n).clamp(0.0, 1.0)
        } else { v.h / (v.h + max) };
        let h = (track.h * ratio).max(20.0).min(track.h);
        let thumb = Rect::new(track.x, track.y + (track.h - h) * offset / max, track.w, h);
        Some((track, thumb, max))
    }

    pub(super) fn scroll_hit(&self, id: i32, x: f32, y: f32) -> bool {
        self.scroll_geometry(id).is_some_and(|(track, _, _)| track.contains(x, y))
    }

    pub(super) fn scroll_pointer(&mut self, id: i32, y: f32, grab: f32) {
        let Some((track, thumb, max)) = self.scroll_geometry(id) else { return };
        let travel = track.h - thumb.h;
        let offset = if travel > 0.0 { ((y - track.y - grab) / travel).clamp(0.0, 1.0) * max } else { 0.0 };
        match id {
            SCROLL_HOME => self.home_scroll = offset,
            SCROLL_LIST => self.list_scroll = offset,
            SCROLL_RECENT => self.recent_scroll = offset.round() as usize,
            SCROLL_FOLDER => self.folder_scroll = offset,
            _ => {}
        }
    }

    pub(super) fn draw_scrollbar(&self, c: &mut Canvas<'_>, f: &mut Frame<'_>, id: i32) {
        if let Some((track, thumb, _)) = self.scroll_geometry(id) {
            let hot = f.hover(id, 120, EASE);
            c.fill(Rect::new(track.cx() - 2.0, track.y, 4.0, track.h), 2.0, Rgba::white(0.09));
            c.fill(Rect::new(thumb.cx() - 2.0 - hot, thumb.y, 4.0 + 2.0 * hot, thumb.h), 3.0, Rgba::white(0.35 + 0.25 * hot));
        }
    }

    /// The width of the row of desktops with the "new desktop" tile.
    pub(super) fn desks_w(&self) -> f32 {
        let n = self.desks.len() as f32;
        n * DESK.0 + (n - 1.0).max(0.0) * 14.0 + if self.can_add_desk { 14.0 + 90.0 } else { 0.0 }
    }

    /// The part of the screen the row of desktops may take (24 from each side), with their names under the tiles.
    pub(super) fn desk_row(&self) -> Rect {
        Rect::new(self.lay.area.x + 24.0, self.lay.top - 6.0, self.lay.area.w - 48.0, DESK.1 + 34.0)
    }

    /// How far the row is scrolled now: 0 while it fits; when it does not, as the wheel left it, or at first with the current
    /// desktop's tile in the middle (as far as the ends allow).
    pub(super) fn desk_offset(&self) -> f32 {
        let room = self.desk_row().w;
        let over = (self.desks_w() - room).max(0.0);
        if over == 0.0 {
            return 0.0;
        }
        let cur = self.desks.iter().position(|d| d.current).unwrap_or(0) as f32;
        self.desk_scroll.unwrap_or(cur * (DESK.0 + 14.0) + DESK.0 / 2.0 - room / 2.0).clamp(0.0, over).round()
    }

    /// The tiles of the desktops and the "new desktop" one: centred while they fit, scrolled sideways when they do not.
    pub(super) fn desk_rects(&self) -> (Vec<Rect>, Option<Rect>) {
        if !self.lay.desks {
            return (Vec::new(), None);
        }
        let (n, total, row) = (self.desks.len() as f32, self.desks_w(), self.desk_row());
        let x0 = if total <= row.w { (self.lay.cx - total / 2.0).floor() } else { row.x - self.desk_offset() };
        let tiles = (0..self.desks.len()).map(|i| Rect::new(x0 + i as f32 * (DESK.0 + 14.0), self.lay.top, DESK.0, DESK.1)).collect();
        (tiles, self.can_add_desk.then(|| Rect::new(x0 + n * (DESK.0 + 14.0), self.lay.top, 90.0, 90.0)))
    }

    pub(super) fn clear_rect(&self) -> Rect {
        Self::clear_in(self.field())
    }

    /// The cross that clears the field, in a field that stands at `f`.
    pub(super) fn clear_in(f: Rect) -> Rect {
        Rect::new(f.x + f.w - 12.0 - 88.0 - 8.0 - 26.0, f.cy() - 13.0, 26.0, 26.0)
    }

    /// The width of a chip's text: as it was measured when drawn, an estimate before that.
    pub(super) fn text_w(&self, s: &str) -> f32 {
        self.widths.get(s).copied().unwrap_or_else(|| s.chars().count() as f32 * 7.4)
    }

    /// The label of the "+" chip while there is no tab yet ("New tab"); just the plus after that.
    pub(super) fn add_label(&self) -> Option<&'static str> {
        self.tabs.tabs.is_empty().then(|| t!("Новая вкладка", "New tab", ja: "新しいタブ", pt: "Nova aba", zh: "新建标签页"))
    }

    pub(super) fn compact_apps_rect(&self) -> Rect {
        let row = self.lay.tabs_row();
        Rect::new(row.x + row.w - 116.0, row.y + 4.0, 108.0, 36.0)
    }

    pub(super) fn compact_home(&self) -> bool {
        self.compact && self.tab.is_none() && self.picking.is_none() && matches!(self.edit, Edit::None)
    }

    pub(super) fn home_label(&self) -> &'static str {
        if !self.fixed && !self.compact { if self.pinned_home { "Pinned apps ⇄" } else { "All apps ⇄" } } else { Self::all_label() }
    }

    pub(super) fn all_label() -> &'static str {
        t!("Все приложения", "All apps", ja: "すべてのアプリ", pt: "Todos os apps", zh: "所有应用")
    }

    /// The text of the chip that is being typed in, or what it shows while it is empty.
    pub(super) fn edit_shown(name: &str) -> &str {
        if name.is_empty() { t!("Название вкладки", "Tab name", ja: "タブ名", pt: "Nome da aba", zh: "标签页名称") } else { name }
    }

    /// Lays the chips out in the row: "All apps", the tabs, "+" (or the field of a tab that is being named), 6 apart.
    pub(super) fn lay_chips(&mut self) {
        let mut x = 0.0;
        let mut chips = Vec::with_capacity(self.tabs.tabs.len() + 1);
        let names = std::iter::once(self.home_label().to_string()).chain(self.tabs.tabs.iter().map(|t| t.name.clone()));
        for (i, name) in names.enumerate() {
            let w = match &self.edit {
                Edit::Rename { tab, name } if tab + 1 == i => self.text_w(Self::edit_shown(name)).max(42.0) + 32.0,
                _ => self.text_w(&name) + 32.0,
            };
            chips.push(Rect::new(x, 4.0, w.round(), CHIP_H));
            x += w.round() + 6.0;
        }
        let w = match (&self.edit, self.add_label()) {
            (Edit::NewTab { name, .. }, _) => self.text_w(Self::edit_shown(name)).max(60.0) + 32.0,
            (_, Some(label)) => 12.0 + 16.0 + 6.0 + self.text_w(label) + 16.0,
            _ => CHIP_H,
        };
        self.add_chip = Rect::new(x, 4.0, w.round(), CHIP_H);
        self.chips = chips;
        self.chips_w = x + w.round();
        let room = self.lay.tabs_row().w - 16.0;
        self.tabs_scroll = self.tabs_scroll.clamp(0.0, (self.chips_w - room).max(0.0));
    }

    /// Where the row's own coordinates start on the screen: the chips are centred while they fit, scrolled when they do not.
    fn chips_origin(&self) -> (f32, f32) {
        let row = self.lay.tabs_row();
        let room = row.w - 16.0;
        let x = if self.chips_w <= room { row.cx() - self.chips_w / 2.0 } else { row.x + 8.0 - self.tabs_scroll };
        (x.round(), row.y)
    }

    pub(super) fn chip(&self, i: usize) -> Option<Rect> {
        let (x, y) = self.chips_origin();
        self.chips.get(i).map(|r| r.shift(x, y))
    }

    pub(super) fn add_rect(&self) -> Rect {
        let (x, y) = self.chips_origin();
        self.add_chip.shift(x, y)
    }

    /// The chip under a point: `Some(None)` is "+" (or the field in its place), `Some(Some(i))` chip `i` (0 = "All apps").
    pub(super) fn chip_at(&self, x: f32, y: f32) -> Option<Option<usize>> {
        if self.picking.is_some() || !self.lay.tabs_row().contains(x, y) {
            return None;
        }
        if self.add_rect().contains(x, y) {
            return Some(None);
        }
        (0..self.chips.len()).find(|&i| self.chip(i).is_some_and(|r| r.contains(x, y))).map(Some)
    }

    /// The page dots and the page each stands for: all of them when they fit, else nine around the current page.
    pub(super) fn dots(&self) -> Vec<(usize, Rect)> {
        const MAX: usize = 9;
        let n = self.pages();
        if n < 2 {
            return Vec::new();
        }
        let shown = n.min(MAX);
        let first = self.page.saturating_sub(shown / 2).min(n - shown);
        let g = self.lay.grid();
        let x0 = self.lay.cx - (shown as f32 * 26.0 - 2.0) / 2.0;
        (0..shown).map(|i| (first + i, Rect::new(x0 + i as f32 * 26.0, g.y + g.h + 6.0, 24.0, 20.0))).collect()
    }

    fn under_grid(&self) -> f32 {
        let (g, paged) = (self.lay.grid(), self.pages() > 1);
        if paged && self.welcome() {
            // the card is higher than the recent files: under the page dots it stands closer to them, to end above the foot
            return g.y + g.h + 22.0;
        }
        self.lay.under_grid(paged)
    }

    /// The row with a title on the left and a small button on the right, over the recent files or the card.
    pub(super) fn shelf_head(&self) -> Rect {
        Rect::new(self.lay.cx - self.lay.wide() / 2.0, self.under_grid(), self.lay.wide(), 24.0)
    }

    pub(super) fn show_all_rect(&self) -> Rect {
        let h = self.shelf_head();
        Rect::new(h.x + h.w + 8.0 - self.show_w, h.y - 2.0, self.show_w, 28.0)
    }

    pub(super) fn got_it_rect(&self) -> Rect {
        let h = self.shelf_head();
        Rect::new(h.x + h.w + 2.0 - self.got_w, h.y - 2.0, self.got_w, 28.0)
    }

    /// The four cards of the files opened last.
    pub(super) fn shelf_card(&self, n: usize) -> Rect {
        let h = self.shelf_head();
        if self.compact {
            let w = (h.w - 12.0) / 2.0;
            Rect::new(h.x + (n % 2) as f32 * (w + 12.0), h.y + 34.0 + (n / 2) as f32 * 64.0, w, 60.0)
        } else {
            let w = (h.w - 36.0) / 4.0;
            Rect::new(h.x + n as f32 * (w + 12.0), h.y + 34.0, w, 60.0)
        }
    }

    pub(super) fn shelf_shown(&self) -> bool {
        self.lay.shelf && self.picking.is_none() && !self.welcome()
    }

    pub(super) fn pick_done_rect(&self) -> Rect {
        let row = self.lay.tabs_row();
        Rect::new(self.lay.cx + self.lay.wide() / 2.0 - self.done_w, row.y + 4.0, self.done_w, 36.0)
    }

    /// The tab that is shown is the user's and has nothing in it yet.
    pub(super) fn empty_tab(&self) -> bool {
        self.picking.is_none() && self.tab.is_some() && self.cells.is_empty()
    }

    /// The top of the "this tab is empty" block (190 high) in the middle of the grid.
    pub(super) fn empty_top(&self) -> f32 {
        let g = self.lay.grid();
        (g.cy() - 95.0).round().max(g.y)
    }

    pub(super) fn choose_rect(&self) -> Rect {
        Rect::new(self.lay.cx - self.choose_w / 2.0, self.empty_top() + 154.0, self.choose_w, 36.0)
    }

    pub(super) fn foot_rects(&self) -> [Rect; 3] {
        let f = self.lay.foot();
        [Rect::new(f.x - 8.0, f.y, self.user_w, 48.0), Rect::new(f.x + f.w + 10.0 - 92.0, f.y + 2.0, 44.0, 44.0), Rect::new(f.x + f.w + 10.0 - 44.0, f.y + 2.0, 44.0, 44.0)]
    }

    // the list of all recent files

    pub(super) fn back_rect(&self) -> Rect {
        let row = self.lay.tabs_row();
        Rect::new(self.lay.cx - self.lay.wide() / 2.0 - 10.0, row.y + 4.0, self.back_w, 36.0)
    }

    pub(super) fn list_rect(&self) -> Rect {
        let (row, foot) = (self.lay.tabs_row(), self.lay.foot());
        let y = row.y + row.h + 10.0;
        Rect::new(self.lay.cx - self.lay.wide() / 2.0, y, self.lay.wide(), (foot.y - 12.0 - y).clamp(0.0, 472.0))
    }

    pub(super) fn recent_indices(&self) -> Vec<usize> {
        let kind = FILTER_KIND[self.recent_filter.min(3)];
        self.recent.iter().enumerate().filter(|(_, r)| kind == 0 || recent_kind(r) == kind).map(|(i, _)| i).collect()
    }

    /// The rows of the list that are in view: the file's number, its box, and the top of the day's caption when the row begins
    /// a day.
    pub(super) fn recent_rows(&self) -> Vec<(usize, Rect, Option<f32>)> {
        let list = self.list_rect();
        let (mut y, mut day) = (list.y + 6.0, None);
        let mut out = Vec::new();
        for i in self.recent_indices().into_iter().skip(self.recent_scroll) {
            let cap = (day != Some(self.recent[i].day)).then_some(y);
            if cap.is_some() {
                y += 30.0;
                day = Some(self.recent[i].day);
            }
            // A partial last row is allowed; the renderer clips it and it remains reachable by scrolling.
            if y >= list.y + list.h - 6.0 || (!out.is_empty() && y + 52.0 > list.y + list.h - 6.0) {
                break;
            }
            out.push((i, Rect::new(list.x + 8.0, y, (list.w - 24.0).max(1.0), 52.0), cap));
            y += 52.0;
        }
        out
    }

    /// How many rows the list can be scrolled by: until the last file stands at its foot.
    pub(super) fn recent_scroll_max(&self) -> usize {
        let n = self.recent_indices().len();
        let fit = (((self.list_rect().h - 12.0 - 30.0) / 52.0).floor() as usize).max(1);
        n.saturating_sub(fit.saturating_sub(1).max(1))
    }

    /// A row's buttons from its right end: remove, show in its folder, and for a folder open it in the terminal.
    pub(super) fn row_buttons(&self, i: usize, r: Rect) -> Vec<(i32, Rect)> {
        let b = |n: f32| Rect::new(r.x + r.w - 8.0 - 32.0 - n * 34.0, r.cy() - 16.0, 32.0, 32.0);
        let mut v = vec![(R_REMOVE + i as i32, b(0.0)), (R_FOLDER + i as i32, b(1.0))];
        if self.term.is_some() && self.recent.get(i).is_some_and(|r| r.dir) {
            v.push((R_TERM + i as i32, b(2.0)));
        }
        v
    }

    // the open folder

    /// The folder's box, how many columns its apps stand in, and the middle of its tile in the grid (the box grows out of it).
    pub(super) fn folder_box(&self, slot: usize) -> Option<(Rect, usize, (f32, f32))> {
        let (i, _, apps) = self.folder_cell(slot)?;
        let n = apps.len();
        let (g, a) = (self.lay.grid(), self.lay.area);
        let cols: usize = if n == 3 { 3 } else if n <= 4 { 2 } else if n <= 9 { 3 } else { 4 };
        let cols = cols.min((((a.w - 72.0) / 128.0).floor() as usize).max(1));
        let rows = n.div_ceil(cols).max(1);
        let (w, h) = ((cols as f32 * 128.0 + 48.0).min((a.w - 16.0).max(1.0)), (78.0 + rows as f32 * CELL).min((a.h - 24.0).max(1.0)));
        let top = (g.cy() - h / 2.0).min(a.y + a.h - h - 12.0).max(a.y + 12.0);
        let mut cell = self.lay.cell(i, self.page as f32);
        cell.y -= self.home_scroll;
        Some((Rect::new((self.lay.cx - w / 2.0).round(), top.round(), w, h), cols, (cell.cx(), cell.y + 45.0)))
    }

    pub(super) fn kid_rect(b: Rect, cols: usize, k: usize) -> Rect {
        Rect::new(b.x + 24.0 + (k % cols) as f32 * 128.0, b.y + 14.0 + 44.0 + 4.0 + (k / cols) as f32 * CELL, 128.0, CELL)
    }

    pub(super) fn folder_view(b: Rect) -> Rect {
        Rect::new(b.x, b.y + 62.0, b.w - 8.0, (b.h - 78.0).max(0.0))
    }

    pub(super) fn folder_scroll_max(&self, slot: usize, b: Rect, cols: usize) -> f32 {
        let n = self.folder_cell(slot).map_or(0, |f| f.2.len());
        (n.div_ceil(cols) as f32 * CELL - Self::folder_view(b).h).max(0.0)
    }

    pub(super) fn folder_kid(&self, b: Rect, cols: usize, k: usize) -> Rect {
        let mut r = Self::kid_rect(b, cols, k);
        r.y -= self.folder_scroll;
        r
    }

    pub(super) fn reveal_folder(&mut self, slot: usize, i: usize) {
        if let Some((b, cols, _)) = self.folder_box(slot) {
            let r = Self::kid_rect(b, cols, i);
            self.folder_scroll = Self::reveal_scroll(self.folder_scroll, r.y, r.y + r.h, Self::folder_view(b), self.folder_scroll_max(slot, b, cols));
        }
    }

    // the menu

    pub(super) fn menu_rect(&self, m: &Menu) -> Rect {
        let h = 12.0 + m.rows.iter().map(MenuRow::height).sum::<f32>();
        let a = self.lay.area;
        if matches!(&m.of, MenuOf::Power) {
            // Anchor to the real footer button, not the cursor or a separate taskbar window.
            let power = self.foot_rects()[2];
            let w = MENU_W.min((a.w - 16.0).max(1.0));
            let x = (power.x + power.w - w).min(a.x + a.w - w - 8.0).max(a.x + 8.0);
            let y = (power.y - h - 6.0).min(a.y + a.h - h - 8.0).max(a.y + 8.0);
            return Rect::new(x.round(), y.round(), w, h);
        }
        let x = m.at.0.min(a.x + a.w - MENU_W - 8.0).max(a.x + 8.0);
        let y = m.at.1.min(a.y + a.h - h - 8.0).max(a.y + 8.0);
        Rect::new(x.round(), y.round(), MENU_W, h)
    }

    /// The rows of the open menu, each with its box.
    pub(super) fn menu_rows(&self) -> Vec<(usize, Rect)> {
        let Some(m) = &self.menu else { return Vec::new() };
        Self::rows_in(self.menu_rect(m), &m.rows)
    }

    fn rows_in(b: Rect, rows: &[MenuRow]) -> Vec<(usize, Rect)> {
        let mut y = b.y + 6.0;
        rows.iter()
            .enumerate()
            .map(|(i, r)| {
                let rect = Rect::new(b.x + 6.0, y, b.w - 12.0, r.height());
                y += r.height();
                (i, rect)
            })
            .collect()
    }

    /// The open submenu's box: beside the menu (on its other side when there is no room), its first row level with the row that
    /// opened it.
    pub(super) fn sub_rect(&self) -> Option<Rect> {
        let m = self.menu.as_ref()?;
        let (of, rows) = m.sub.as_ref()?;
        let b = self.menu_rect(m);
        let at = m.rows.iter().position(|r| matches!(r, MenuRow::Sub { of: o, .. } if o == of))?;
        let top = self.menu_rows().get(at)?.1.y - 6.0;
        let h = 12.0 + rows.iter().map(MenuRow::height).sum::<f32>();
        let a = self.lay.area;
        let x = if b.x + b.w + MENU_W - 4.0 <= a.x + a.w - 8.0 { b.x + b.w - 4.0 } else { b.x - MENU_W + 4.0 };
        let y = top.min(a.y + a.h - h - 8.0).max(a.y + 8.0);
        Some(Rect::new(x.round(), y.round(), MENU_W, h))
    }

    /// The rows of the open submenu, each with its box.
    pub(super) fn sub_rows(&self) -> Vec<(usize, Rect)> {
        match (self.sub_rect(), self.menu.as_ref().and_then(|m| m.sub.as_ref())) {
            (Some(b), Some((_, rows))) => Self::rows_in(b, rows),
            _ => Vec::new(),
        }
    }

    /// What the pointer would drop the dragged app on.
    pub(super) fn drop_at(&self, x: f32, y: f32) -> Option<Drop> {
        let from = self.drag.as_ref().map(|d| d.cell);
        match self.chip_at(x, y) {
            Some(None) => return Some(Drop::NewTab),
            // "All apps" takes no drop: every app is in it already
            Some(Some(i)) => return (i > 0).then(|| Drop::Tab(i - 1)),
            None => {}
        }
        if !self.home_view().contains(x, y) {
            return None;
        }
        let y = y + self.home_scroll;
        if !self.lay.grid().contains(x, y) {
            return None;
        }
        let per = self.lay.per_page();
        (self.page * per..self.cells.len().min((self.page + 1) * per)).find(|&i| Some(i) != from && self.lay.cell(i, self.page as f32).contains(x, y)).map(Drop::Cell)
    }
}
