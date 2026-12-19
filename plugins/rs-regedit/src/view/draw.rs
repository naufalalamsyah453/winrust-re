//! How the window is drawn, in the design's sizes (RegistryEditor.dc.html), DIPs from the window's top left corner: the caption, the
//! toolbar with the menus and the address, the find bar, the tree, the values of the chosen key and the status line.
use winrust_common::style::light;
use winrust_ui::anim::EASE;
use winrust_ui::frame::{Frame, Hot, Id};
use winrust_ui::gfx::{Align, Canvas, Font, Rect, Rgba};
use winrust_ui::widgets::caption::window_buttons;
use winrust_ui::widgets::field::{self, FieldStyle};
use winrust_ui::widgets::look::{BODY, ON_ACCENT, RED, T1, T2, T3, accent, focus_ring};
use winrust_ui::widgets::scroll;

use super::*;

const WIN: Rgba = Rgba::pair(0x1b1c22, 0xfbfbfc);
const BAR: Rgba = Rgba::pair(0x141519, 0xeef0f3);
const WELL: Rgba = Rgba::pair(0x16171c, 0xf1f2f5);
const RED_FILL: Rgba = Rgba::pair(0xe5484d, 0xdc2626);
const HAIR: Rgba = Rgba::white(0.07);

const HEAD: f32 = 44.0;
const TOOLS: f32 = 44.0;
const FIND_H: f32 = 44.0;
const STATUS: f32 = 28.0;
const TREE_W: f32 = 300.0;
const ROW_H: f32 = 28.0;
const VAL_H: f32 = 36.0;
const COL_NAME: f32 = 232.0;
const COL_TYPE: f32 = 132.0;

const D_TILE: &str = "M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z";
const D_SHIELD: &str = "M12 3l7 3v5.5c0 4.2-2.9 7.6-7 9-4.1-1.4-7-4.8-7-9V6z";
const D_STAR: &str = "M12 3.5l2.6 5.4 5.9.8-4.3 4.1 1 5.9L12 16.9l-5.2 2.8 1-5.9L3.5 9.7l5.9-.8z";
const D_FIND: &str = "M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14zM20 20l-4-4";
const D_CHEV: &str = "M9 6l6 6-6 6";
const D_FOLDER: &str = "M3.5 6.5h6l2 2.5h9v10.5h-17z";
const D_LOCK: &str = "M7 11V8a5 5 0 0 1 10 0v3M6 11h12v9H6z";
const D_DOWN: &str = "M6 9l6 6 6-6";
const D_TICK: &str = "M5 12.5l4.5 4.5L19 7.5";
const D_CLOSE: &str = "M6 6l12 12M18 6L6 18";

/// The hue of a root's folders.
fn hue(path: &str) -> f32 {
    match model::root_name(path.split('\\').next().unwrap_or("")) {
        Some("HKEY_CLASSES_ROOT") => 285.0,
        Some("HKEY_CURRENT_USER") => 160.0,
        Some("HKEY_LOCAL_MACHINE") => 235.0,
        Some("HKEY_USERS") => 30.0,
        _ => 100.0,
    }
}

/// CSS `oklch(l c h / a)`.
pub(super) fn oklch(l: f32, c: f32, h: f32, a: f32) -> Rgba {
    let (s, co) = h.to_radians().sin_cos();
    let (aa, bb) = (c * co, c * s);
    let l_ = l + 0.396_337_78 * aa + 0.215_803_76 * bb;
    let m_ = l - 0.105_561_346 * aa - 0.063_854_17 * bb;
    let s_ = l - 0.089_484_18 * aa - 1.291_485_5 * bb;
    let (l3, m3, s3) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_);
    let lin = [
        4.076_741_7 * l3 - 3.307_711_6 * m3 + 0.230_969_94 * s3,
        -1.268_438 * l3 + 2.609_757_4 * m3 - 0.341_319_38 * s3,
        -0.004_196_086_3 * l3 - 0.703_418_6 * m3 + 1.707_614_7 * s3,
    ];
    let g = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        if x <= 0.003_130_8 { 12.92 * x } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 }
    };
    Rgba::new(g(lin[0]), g(lin[1]), g(lin[2]), a)
}

/// The colour of a folder, a tile's glyph and its ground.
fn folder_ink(h: f32) -> Rgba {
    if light() { oklch(0.5, 0.12, h, 1.0) } else { oklch(0.78, 0.09, h, 1.0) }
}

fn tile_colors(h: f32) -> (Rgba, Rgba) {
    if light() { (oklch(0.45, 0.13, h, 1.0), oklch(0.6, 0.14, h, 0.14)) } else { (oklch(0.82, 0.1, h, 1.0), oklch(0.7, 0.13, h, 0.2)) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Plain,
    Primary,
    Danger,
    Small,
}

pub(super) fn ring_focus(c: &mut Canvas<'_>, r: Rect, radius: f32, hot: Hot) {
    if hot.focus {
        c.ring(r.inset(-3.0), radius + 3.0, 2.0, focus_ring().fade(0.9));
    }
}

pub(super) fn button(c: &mut Canvas<'_>, f: &mut Frame<'_>, id: Id, r: Rect, label: &str, kind: Kind) {
    let hot = f.focusable(id, r);
    f.hand();
    let (bg, ink) = match kind {
        Kind::Plain | Kind::Small => (Rgba::white(0.08 + 0.05 * hot.hover), T1),
        Kind::Primary => (accent().accent_fill().fade(1.0 - 0.1 * hot.press), if light() { Rgba::pure_white(1.0) } else { ON_ACCENT }),
        Kind::Danger => (RED_FILL.fade(1.0 - 0.1 * hot.press), Rgba::pure_white(1.0)),
    };
    let radius = if kind == Kind::Small { 7.0 } else { 8.0 };
    c.fill(r, radius, bg);
    if matches!(kind, Kind::Primary | Kind::Danger) && hot.hover > 0.0 {
        c.fill(r, radius, Rgba::pure_white(0.08 * hot.hover));
    }
    c.text(label, r, Font::new(if kind == Kind::Small { 12.5 } else { 13.0 }, 500), ink, Align::Center);
    ring_focus(c, r, radius, hot);
}

/// A box of the find options and the permissions.
pub(super) fn check(c: &mut Canvas<'_>, (x, y): (f32, f32), on: bool) {
    let r = Rect::new(x - 8.0, y - 8.0, 16.0, 16.0);
    if on {
        c.fill(r, 4.0, accent().accent_fill());
        c.icon(D_TICK, (x, y), 12.0, 2.6, if light() { Rgba::pure_white(1.0) } else { ON_ACCENT }, 0.0);
    } else {
        c.ring(r.inset(0.75), 4.0, 1.5, Rgba::white(0.24));
    }
}

/// `s` in the fixed-pitch face in `r`, cut with an ellipsis where it ends.
pub(super) fn mono(c: &mut Canvas<'_>, s: &str, r: Rect, size: f32, ink: Rgba) {
    let cell = c.mono_cell(size, 1.0).0;
    let room = (r.w / cell).floor().max(1.0) as usize;
    let n = s.chars().count();
    let shown: String = if n > room { s.chars().take(room.saturating_sub(1)).chain(['…']).collect() } else { s.to_string() };
    c.mono_text(&shown, r.x, r.y, (cell, r.h), size, false, false, ink);
}

fn ib(c: &mut Canvas<'_>, f: &mut Frame<'_>, hot: Hot, r: Rect, d: &'static str, on: bool) {
    let _ = f;
    c.fill(r, 8.0, Rgba::white(0.08 * hot.hover + if on { 0.06 } else { 0.0 }));
    c.icon(d, (r.cx(), r.cy()), 16.0, 1.8, T2.mix(T1, hot.hover), 0.0);
    ring_focus(c, r, 8.0, hot);
}

impl View {
    /// Names an item; while a dialog is open Tab does not stop at what is under it.
    fn spot(&self, f: &mut Frame<'_>, id: Id, r: Rect) -> Hot {
        if self.dlg.is_some() { f.item(id, r) } else { f.focusable(id, r) }
    }

    fn top(&self) -> f32 {
        HEAD + TOOLS + if self.find.is_some() { FIND_H } else { 0.0 }
    }

    pub(super) fn paint(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
        if self.rows_dirty {
            self.rebuild_rows();
        }
        let (w, h) = f.size;
        let radius = if f.maximized() { 0.0 } else { 14.0 };
        c.fill(Rect::new(0.0, 0.0, w, h), radius, WIN);
        self.head(c, f, w);
        if let Some(flow) = &mut self.picker {
            flow.picker.draw(c, f, Rect::new(0.0, HEAD, w, h - HEAD));
            return;
        }
        self.tools(c, f, w);
        if self.find.is_some() {
            self.find_bar(c, f, w);
        }
        let top = self.top();
        let body_h = h - top - STATUS;
        self.tree(c, f, Rect::new(0.0, top, TREE_W, body_h));
        self.values(c, f, Rect::new(TREE_W, top, w - TREE_W, body_h));
        self.status(c, f, Rect::new(0.0, h - STATUS, w, STATUS), radius);
        if self.dlg.is_some() {
            self.paint_dlg(c, f);
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // the caption

    fn head(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, w: f32) {
        c.fill(Rect::new(12.0, 12.0, 20.0, 20.0), 6.0, Rgba::hex(0xe0a458));
        c.glyph(D_TILE, (22.0, 22.0), 12.0, Rgba::hex(0x3a2406));
        let right = window_buttons(c, f, Rect::new(0.0, 0.0, w, HEAD));
        let mut end = right - 8.0;
        if !self.admin && self.picker.is_none() {
            let label = texts::admin_short();
            let bw = c.measure(label, Font::new(12.0, 400)) + 20.0 + 20.0;
            let r = Rect::new(end - bw, 8.0, bw, 28.0);
            let hot = self.spot(f, ID_ADMIN, r);
            f.hand();
            f.tip(texts::admin_tip());
            c.fill(r, 8.0, Rgba::white(0.07 + 0.05 * hot.hover));
            c.icon(D_SHIELD, (r.x + 18.0, r.cy()), 14.0, 1.8, T2.mix(T1, hot.hover), 0.0);
            c.text(label, Rect::new(r.x + 30.0, r.y, bw - 36.0, 28.0), Font::new(12.0, 400), T2.mix(T1, hot.hover), Align::Start);
            ring_focus(c, r, 8.0, hot);
            end = r.x - 8.0;
        }
        c.text_fit(texts::app(), Rect::new(40.0, 0.0, (end - 40.0).max(0.0), HEAD), Font::new(13.0, 500), T1, Align::Start);
    }

    // -----------------------------------------------------------------------------------------------------------------
    // the toolbar: the menus, the address, find

    fn tools(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, w: f32) {
        let y = HEAD;
        let mut x = 8.0;
        for (i, name) in texts::menus().into_iter().enumerate() {
            let bw = c.measure(name, BODY) + 20.0;
            let r = Rect::new(x, y + 8.0, bw, 28.0);
            let id = ID_MENU + i as Id;
            let hot = self.spot(f, id, r);
            f.hand();
            c.fill(r, 6.0, Rgba::white(0.08 * hot.hover));
            c.text(name, r, BODY, T2.mix(T1, hot.hover), Align::Center);
            ring_focus(c, r, 6.0, hot);
            self.spots.menus[i] = r;
            x += bw + 4.0;
        }
        // find, at the right end
        let fr = Rect::new(w - 8.0 - 32.0, y + 6.0, 32.0, 32.0);
        let hot = self.spot(f, ID_FIND, fr);
        f.hand();
        f.tip(format!("{} (Ctrl+F)", texts::find()));
        ib(c, f, hot, fr, D_FIND, self.find.is_some());
        // the address
        let ar = Rect::new(x + 4.0, y + 6.0, fr.x - 8.0 - x - 4.0, 32.0);
        c.fill(ar, 8.0, Rgba::white(0.06));
        c.ring(ar, 8.0, 1.0, Rgba::white(0.06));
        let star = Rect::new(ar.x + ar.w - 30.0, ar.y + 2.0, 28.0, 28.0);
        let st = FieldStyle { bare: true, radius: 8.0, ..FieldStyle::INPUT };
        let tr = Rect::new(ar.x + 2.0, ar.y, ar.w - 34.0, 32.0);
        let hot = if self.dlg.is_some() {
            f.item(ID_ADDR, tr);
            c.clipped(tr, |c| c.text(&self.addr.text, Rect::new(tr.x + 10.0, tr.y, 4000.0, 32.0), BODY, T1, Align::Start));
            Hot::default()
        } else {
            field::field_with(c, f, ID_ADDR, tr, &mut self.addr, texts::key_path(), &st)
        };
        if self.addr_bad {
            c.ring(ar, 8.0, 1.5, RED);
        } else if hot.focus {
            c.ring(ar, 8.0, 1.5, accent());
        }
        let fav = self.is_fav();
        let hs = self.spot(f, ID_STAR, star);
        f.hand();
        f.tip(texts::fav_toggle(fav));
        c.fill(star, 6.0, Rgba::white(0.08 * hs.hover));
        let gold = Rgba::pair(0xf5c451, 0xc98a00);
        if fav {
            c.glyph(D_STAR, (star.cx(), star.cy()), 15.0, gold);
        } else {
            c.icon(D_STAR, (star.cx(), star.cy()), 15.0, 1.7, T3.mix(T1, hs.hover), 0.0);
        }
        ring_focus(c, star, 6.0, hs);
        c.line(0.0, y + TOOLS - 0.5, w, y + TOOLS - 0.5, 1.0, HAIR);
    }

    // -----------------------------------------------------------------------------------------------------------------
    // find

    fn find_bar(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, w: f32) {
        let y = HEAD + TOOLS;
        let bar = Rect::new(0.0, y, w, FIND_H);
        c.fill(bar, 0.0, WELL);
        let running = self.find_running();
        let msg = self.find_text();
        let Some(find) = &mut self.find else { return };
        let fr = Rect::new(12.0, y + 6.0, 240.0, 32.0);
        let st = FieldStyle { radius: 8.0, ..FieldStyle::INPUT };
        let hot = if self.dlg.is_some() { f.item(ID_FIND_FIELD, fr) } else { field::field_with(c, f, ID_FIND_FIELD, fr, &mut find.tf, texts::find_what(), &st) };
        if hot.focus {
            c.ring(fr, 8.0, 1.5, accent());
        }
        let mut x = fr.x + fr.w + 12.0;
        for (i, name) in texts::find_opts().into_iter().enumerate() {
            let bw = c.measure(name, BODY) + 16.0 + 8.0 + 16.0;
            let r = Rect::new(x, y + 8.0, bw, 28.0);
            let id = ID_OPT + i as Id;
            let hot = if self.dlg.is_some() { f.item(id, r) } else { f.focusable(id, r) };
            f.hand();
            c.fill(r, 6.0, Rgba::white(0.06 * hot.hover));
            check(c, (r.x + 16.0, r.cy()), find.opts[i]);
            c.text(name, Rect::new(r.x + 30.0, r.y, bw - 30.0, 28.0), BODY, T1, Align::Start);
            ring_focus(c, r, 6.0, hot);
            x += bw + 2.0;
        }
        // the close button, the main button and the message, from the right
        let close = Rect::new(w - 8.0 - 28.0, y + 8.0, 28.0, 28.0);
        let hc = if self.dlg.is_some() { f.item(ID_FIND_CLOSE, close) } else { f.focusable(ID_FIND_CLOSE, close) };
        f.hand();
        f.tip(format!("{} (Esc)", texts::close()));
        c.fill(close, 8.0, Rgba::white(0.08 * hc.hover));
        c.icon(D_CLOSE, (close.cx(), close.cy()), 13.0, 2.0, T2.mix(T1, hc.hover), 0.0);
        ring_focus(c, close, 8.0, hc);
        let (label, kbd) = if running { (texts::stop(), "Esc") } else { (texts::find_next(), "F3") };
        let font = Font::new(13.0, 500);
        let kw = c.measure(kbd, Font::new(11.0, 500)) + 10.0;
        let bw = c.measure(label, font) + 28.0 + kw + 8.0;
        let br = Rect::new(close.x - 8.0 - bw, y + 6.0, bw, 32.0);
        let hb = if self.dlg.is_some() { f.item(ID_FIND_GO, br) } else { f.focusable(ID_FIND_GO, br) };
        f.hand();
        c.fill(br, 8.0, Rgba::white(0.08 + 0.05 * hb.hover));
        c.text(label, Rect::new(br.x + 14.0, br.y, bw - kw - 22.0, 32.0), font, T1, Align::Start);
        let kr = Rect::new(br.x + bw - 14.0 - kw, br.y + 7.0, kw, 18.0);
        c.fill(kr, 5.0, Rgba::white(0.08));
        c.text(kbd, kr, Font::new(11.0, 500), T2, Align::Center);
        ring_focus(c, br, 8.0, hb);
        let mr = Rect::new(x + 8.0, y, (br.x - 12.0 - x - 8.0).max(0.0), FIND_H);
        let ink = if matches!(find.msg, Msg::Nothing | Msg::NoMore) { T2 } else { T3 };
        c.text_fit(&msg, mr, Font::new(12.0, 400).tabular(), ink, Align::End);
        if let Some(r) = &find.run
            && running
        {
            let p = r.permille.load(Relaxed) as f32 / 1000.0;
            c.fill(Rect::new(0.0, y + FIND_H - 2.0, w, 2.0), 0.0, Rgba::white(0.06));
            c.fill(Rect::new(0.0, y + FIND_H - 2.0, (w * p).max(24.0), 2.0), 0.0, accent());
        }
        c.line(0.0, y + FIND_H - 0.5, w, y + FIND_H - 0.5, 1.0, HAIR);
    }

    // -----------------------------------------------------------------------------------------------------------------
    // the tree

    fn tree(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect) {
        c.fill(r, 0.0, WELL);
        c.line(r.x + r.w - 0.5, r.y, r.x + r.w - 0.5, r.y + r.h, 1.0, HAIR);
        let list = Rect::new(r.x, r.y + 8.0, r.w - 1.0, r.h - 16.0);
        let focus = self.spot(f, ID_TREE, list).focus;
        let n = self.rows.len();
        let content = n as f32 * ROW_H;
        if std::mem::take(&mut self.reveal)
            && let Some(i) = self.row_at()
        {
            let (top, y) = (self.tree_scroll.offset(f.now), i as f32 * ROW_H);
            if y < top || y + ROW_H > top + list.h {
                let to = (y - list.h / 3.0).clamp(0.0, (content - list.h).max(0.0));
                self.tree_scroll.scroll_to(to, f.now);
                self.tree_scroll.settle();
            }
        }
        let key = self.key.clone();
        let on_tree = !self.on_vals;
        let ro = self.roots_ro;
        let rows = std::mem::take(&mut self.rows);
        let mut chosen = None;
        scroll::scroll(c, f, ID_TREE_SC, list, &mut self.tree_scroll, content, |c, f, v| {
            let first = (v.y / ROW_H).floor().max(0.0) as usize;
            let last = (((v.y + list.h) / ROW_H).ceil() as usize + 1).min(n);
            for (i, row) in rows.iter().enumerate().take(last).skip(first) {
                let y = v.at(i as f32 * ROW_H);
                let rr = Rect::new(list.x + 8.0, y, list.w - 16.0, ROW_H);
                let hot = f.item(ID_ROW + i as Id, rr);
                let sel = row.path.eq_ignore_ascii_case(&key);
                if sel {
                    chosen = Some(rr);
                    if focus && on_tree {
                        c.fill(rr, 6.0, accent().alpha(0.2));
                        c.fill(Rect::new(list.x, y + 6.0, 3.0, ROW_H - 12.0), 1.5, accent());
                    } else {
                        c.fill(rr, 6.0, Rgba::white(0.1));
                    }
                } else if hot.hover > 0.0 {
                    c.fill(rr, 6.0, Rgba::white(0.05 * hot.hover));
                }
                let x = rr.x + 4.0 + row.depth as f32 * 16.0;
                let open = self.open.contains(&row.path.to_lowercase());
                if row.has {
                    let cr = Rect::new(x, y + 6.0, 16.0, 16.0);
                    let hc = f.item(ID_CHEV + i as Id, cr);
                    let turn = f.tween(ID_CHEV + i as Id, 1, if open { 90.0 } else { 0.0 }, 160, EASE);
                    c.icon(D_CHEV, (cr.cx(), cr.cy()), 12.0, 2.0, T3.mix(T1, hc.hover), turn);
                }
                let h = hue(&row.path);
                let fx = x + 16.0 + 4.0;
                if row.depth == 0 {
                    c.glyph(D_FOLDER, (fx + 7.5, y + 14.0), 15.0, folder_ink(h));
                } else {
                    c.icon(D_FOLDER, (fx + 7.5, y + 14.0), 15.0, 1.7, folder_ink(h), 0.0);
                }
                let tx = fx + 15.0 + 8.0;
                let lock = row.depth == 0 && ro[ROOTS.iter().position(|r| r.eq_ignore_ascii_case(&row.path)).unwrap_or(0)];
                let room = rr.x + rr.w - tx - if lock { 22.0 } else { 6.0 };
                let name = if row.depth == 0 { row.path.as_str() } else { leaf(&row.path) };
                c.text_fit(name, Rect::new(tx, y, room.max(0.0), ROW_H), Font::new(13.0, if sel { 500 } else { 400 }), if sel { T1 } else { T1.mix(T2, 0.25) }, Align::Start);
                if lock {
                    c.icon(D_LOCK, (rr.x + rr.w - 12.0, y + 14.0), 12.0, 1.8, T3, 0.0);
                }
            }
        });
        self.rows = rows;
        self.spots.key_row = chosen.unwrap_or(Rect::new(list.x + 8.0, list.y, list.w - 16.0, ROW_H));
    }

    // -----------------------------------------------------------------------------------------------------------------
    // the values

    fn values(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect) {
        // the header: the tile, the name, the counts, Read-only, New
        let h = hue(&self.key);
        let (ink, ground) = tile_colors(h);
        let tile = Rect::new(r.x + 20.0, r.y + 16.0, 40.0, 40.0);
        c.fill(tile, 10.0, ground);
        c.icon(D_FOLDER, (tile.cx(), tile.cy()), 20.0, 1.8, ink, 0.0);
        let label = texts::new();
        let nw = c.measure(label, Font::new(13.0, 500)) + 14.0 + 32.0;
        let nr = Rect::new(r.x + r.w - 16.0 - nw, r.y + 20.0, nw, 32.0);
        let hn = self.spot(f, ID_NEW, nr);
        f.hand();
        let can = self.writable;
        c.fill(nr, 8.0, Rgba::white(0.08 + 0.05 * hn.hover));
        let ink_n = if can { T1 } else { T3 };
        c.text(label, Rect::new(nr.x + 14.0, nr.y, nw - 46.0, 32.0), Font::new(13.0, 500), ink_n, Align::Start);
        c.icon(D_DOWN, (nr.x + nw - 20.0, nr.cy()), 13.0, 2.0, ink_n, 0.0);
        ring_focus(c, nr, 8.0, hn);
        self.spots.new = nr;
        let mut room = nr.x - 12.0 - (tile.x + 52.0);
        if !can {
            let ro = texts::read_only();
            let pw = c.measure(ro, Font::new(12.0, 500)) + 12.0 + 20.0;
            let pr = Rect::new(nr.x - 10.0 - pw, r.y + 24.0, pw, 24.0);
            c.fill(pr, 12.0, Rgba::white(0.08));
            c.icon(D_LOCK, (pr.x + 16.0, pr.cy()), 12.0, 1.8, T2, 0.0);
            c.text(ro, Rect::new(pr.x + 26.0, pr.y, pw - 30.0, 24.0), Font::new(12.0, 500), T2, Align::Start);
            room -= pw + 10.0;
        }
        let name = if model::depth(&self.key) == 0 { self.key.as_str() } else { leaf(&self.key) };
        c.text_fit(name, Rect::new(tile.x + 52.0, tile.y - 1.0, room.max(0.0), 22.0), Font::new(16.0, 600), T1, Align::Start);
        c.text_fit(&texts::counts(self.real_vals(), self.subs), Rect::new(tile.x + 52.0, tile.y + 22.0, room.max(0.0), 18.0), Font::new(12.5, 400), T3, Align::Start);

        // the columns
        let cy = r.y + 16.0 + 40.0 + 8.0;
        let x0 = r.x + 8.0;
        let cols = [(texts::col_name(), x0 + 12.0), (texts::col_type(), x0 + 12.0 + COL_NAME), (texts::col_data(), x0 + 12.0 + COL_NAME + COL_TYPE)];
        for (s, x) in cols {
            c.text(s, Rect::new(x, cy, 120.0, 32.0), Font::new(12.0, 400), T3, Align::Start);
        }
        c.line(r.x + 8.0, cy + 31.5, r.x + r.w - 8.0, cy + 31.5, 1.0, HAIR);
        let list = Rect::new(r.x, cy + 32.0 + 4.0, r.w, r.y + r.h - cy - 36.0 - 4.0);
        let focus = self.spot(f, ID_VALS, list).focus;
        let n = self.vals.len();
        let content = n as f32 * VAL_H + 8.0;
        if std::mem::take(&mut self.reveal_val)
            && let Some(i) = self.val_at()
        {
            let (top, y) = (self.vals_scroll.offset(f.now), i as f32 * VAL_H);
            if y < top || y + VAL_H > top + list.h {
                self.vals_scroll.scroll_to((y - list.h / 3.0).clamp(0.0, (content - list.h).max(0.0)), f.now);
                self.vals_scroll.settle();
            }
        }
        let sel = self.sel.clone();
        let on_vals = self.on_vals;
        let vals = std::mem::take(&mut self.vals);
        let synthetic = self.synthetic;
        let mut chosen = None;
        scroll::scroll(c, f, ID_VALS_SC, list, &mut self.vals_scroll, content, |c, f, v| {
            let first = (v.y / VAL_H).floor().max(0.0) as usize;
            let last = (((v.y + list.h) / VAL_H).ceil() as usize + 1).min(n);
            for (i, val) in vals.iter().enumerate().take(last).skip(first) {
                let y = v.at(i as f32 * VAL_H);
                let rr = Rect::new(x0, y, list.w - 16.0, VAL_H);
                let hot = f.item(ID_VAL + i as Id, rr);
                let is = sel.as_deref() == Some(val.name.as_str());
                if is {
                    chosen = Some(rr);
                    c.fill(rr, 6.0, if focus && on_vals { accent().alpha(0.2) } else { Rgba::white(0.1) });
                } else if hot.hover > 0.0 {
                    c.fill(rr, 6.0, Rgba::white(0.05 * hot.hover));
                }
                let (b, bh) = model::badge(val.kind);
                let (bi, bg) = tile_colors(bh);
                let br = Rect::new(rr.x + 12.0, y + 7.0, 30.0, 22.0);
                c.fill(br, 6.0, bg);
                let cell = c.mono_cell(11.0, 1.0).0;
                c.mono_text(b, br.x + (30.0 - cell * b.chars().count() as f32) / 2.0, br.y, (cell, 22.0), 11.0, true, false, bi);
                let nx = br.x + 40.0;
                let (name, ink) = if val.name.is_empty() { (texts::default_name(), T2) } else { (val.name.as_str(), T1) };
                c.text_fit(name, Rect::new(nx, y, rr.x + 12.0 + COL_NAME - nx - 10.0, VAL_H), BODY, ink, Align::Start);
                let tx = rr.x + 12.0 + COL_NAME;
                mono(c, &model::type_name(val.kind), Rect::new(tx, y, COL_TYPE - 10.0, VAL_H), 12.0, T2);
                let dx = tx + COL_TYPE;
                let dw = rr.x + rr.w - 12.0 - dx;
                match model::data_text(val).filter(|_| !(synthetic && i == 0)) {
                    Some(s) => mono(c, &s, Rect::new(dx, y, dw, VAL_H), 12.0, T1.mix(T2, 0.2)),
                    None => mono(c, texts::not_set(), Rect::new(dx, y, dw, VAL_H), 12.0, T3),
                }
            }
        });
        self.vals = vals;
        self.spots.val_row = chosen.unwrap_or(Rect::new(x0, list.y, list.w - 16.0, VAL_H));
    }

    // -----------------------------------------------------------------------------------------------------------------
    // the status line

    fn status(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect, radius: f32) {
        c.clipped(r, |c| c.fill(Rect::new(r.x, r.y - radius, r.w, r.h + radius), radius, BAR));
        c.line(r.x, r.y + 0.5, r.x + r.w, r.y + 0.5, 1.0, HAIR);
        let n = self.backups_count();
        let label = format!("{} · {n}", texts::backups());
        let font = Font::new(12.0, 400).tabular();
        let bw = c.measure(&label, font) + 16.0;
        let br = Rect::new(r.x + r.w - 16.0 - bw + 8.0, r.y + 4.0, bw, 20.0);
        let hot = self.spot(f, ID_BAKS, br);
        f.hand();
        c.fill(br, 6.0, Rgba::white(0.08 * hot.hover));
        c.text(&label, br, font, T2.mix(T1, hot.hover), Align::Center);
        ring_focus(c, br, 6.0, hot);
        let path = match self.sel_value().filter(|_| self.on_vals) {
            Some(v) if !v.name.is_empty() => format!("{}\\{}", self.key, v.name),
            _ => self.key.clone(),
        };
        c.text_fit(&path, Rect::new(r.x + 16.0, r.y, br.x - 16.0 - r.x - 16.0, r.h), Font::new(12.0, 400), T2, Align::Start);
    }

    fn backups_count(&mut self) -> usize {
        if let Some(d) = &self.demo_baks {
            return d.len();
        }
        // the count is read from the folder when a backup is made, not at every frame
        if self.bak_count.is_none() {
            self.bak_count = Some(self.bk.list().len());
        }
        self.bak_count.unwrap_or(0)
    }
}

/// Where the menu of a menu button hangs from.
pub(super) fn menu_anchor(v: &View, id: Id) -> Rect {
    v.spots.menus[((id - ID_MENU) as usize).min(2)]
}

pub(super) fn new_anchor(v: &View) -> Rect {
    v.spots.new
}

/// The menu of what is chosen, for Shift+F10 and the menu key, at its row.
pub(super) fn chosen_anchor(v: &View) -> (u32, Rect) {
    let r = if v.on_vals { v.spots.val_row } else { v.spots.key_row };
    (if v.on_vals { MENU_VAL } else { MENU_KEY }, Rect::new(r.x + 24.0, r.y + r.h, 0.0, 0.0))
}
