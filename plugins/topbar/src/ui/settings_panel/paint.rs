//! Painting the settings panel: each kind of item (rows, segments, chips, switches, the bar's preview, the update hero).
use super::*;

/// What painting needs besides the items.
pub(super) struct Dc<'a> {
    pub(super) walls: Option<&'a Walls>,
    pub(super) accent: Rgba,
    pub(super) now: u64,
    pub(super) open_at: u64,
    pub(super) upd: Upd,
    pub(super) prog: Option<winrust_common::update_progress::Progress>,
    pub(super) version: String,
    pub(super) themes: Vec<Theme>,
}

/// What the mockup puts under its previews: `#0b0d14` with the user's wallpaper over it at `opacity` (.92 on the cards, .6 on
/// the thumbnails, .85 on the bar preview), cut to the rounded box. The cards and the bar preview keep that dark base in both
/// modes (`base` = false: a literal), so the picture reads as it is on paper too; the thumbnails' base is the token `--h0b0d14`.
/// Without a wallpaper file a dark gradient stands in.
fn wallpaper(c: &mut Canvas<'_>, r: Rect, radius: f32, pic: Option<&Picture>, opacity: f32, token_base: bool) {
    c.fill(r, radius, if token_base { Rgba::css(11, 13, 20, 1.0) } else { Rgba::new(11.0 / 255.0, 13.0 / 255.0, 20.0 / 255.0, 1.0) });
    match pic {
        Some(p) => c.picture_cover(p, r, radius, opacity),
        None => c.gradient(r, radius, Rgba::css(36, 48, 92, 0.6), Rgba::css(10, 12, 22, 0.6)),
    }
}

/// A bar in miniature: the fill, the half-pixel ring, and optionally the three squares.
fn mini_bar(c: &mut Canvas<'_>, r: Rect, radius: f32, accent: Rgba, o: f32, dots: bool) {
    let p = pal();
    c.faded(o, |c| {
        c.fill(r, radius, Rgba::colorref(p.bg));
        c.ring(r, radius, 0.5, Rgba::colorref(p.line));
        if dots {
            let fg = Rgba::colorref(p.text).fade(0.55);
            let x0 = r.cx() - 8.0;
            let y = r.cy() - 2.0;
            for (k, col) in [accent, fg, fg].into_iter().enumerate() {
                c.fill(Rect::new(x0 + k as f32 * 6.0, y, 4.0, 4.0), 1.0, col);
            }
        }
    });
}

pub(super) fn draw_item(c: &mut Canvas<'_>, f: &mut Frame<'_>, it: &Item, d: &Dc<'_>) {
    let r = it.r;
    match &it.k {
        K::Header => {
            let tile = Rect::new(r.x + 8.0, r.y + 8.0, 40.0, 40.0);
            c.fill(tile, 12.0, d.accent.fade(0.2));
            c.icon(icons::GEAR, (tile.cx(), tile.cy()), 20.0, 1.8, d.accent.accent_text(), 0.0);
            c.text(t!("Настройки панели", "Bar settings", ja: "バーの設定", pt: "Configurações da barra", zh: "任务栏设置"), Rect::new(r.x + 60.0, r.y + 10.0, 300.0, 19.0), Font::new(15.0, 600), INK, Align::Start);
            c.text(t!("Вид панели и программ WinRust REfork", "Look of the bar and the WinRust REfork programs", ja: "バーと WinRust REfork プログラムの外観", pt: "Aparência da barra e dos programas da WinRust REfork", zh: "任务栏与 WinRust REfork 程序的外观"), Rect::new(r.x + 60.0, r.y + 31.0, 300.0, 15.0), SMALL, DIM, Align::Start);
        }
        K::Text { s, font, ink, align } => c.text(s, r, *font, ink.rgba(d.accent), *align),
        K::Rule(col) => c.fill(r, 0.0, *col),
        K::Theme(st) => {
            let on = *st == style::style();
            let hot = f.hover(it.id, 160, EASE);
            let prev = Rect::new(r.x, r.y, r.w, 64.0);
            wallpaper(c, prev, 10.0, d.walls.and_then(|w| w.card.as_ref()), 0.92, false);
            let (l, bottom, rad) = match st {
                Style::Classic => (0.0, 0.0, 0.0),
                Style::Floating => (5.0, 5.0, 4.0),
                Style::Dock => (prev.w * 0.26, 5.0, 4.0),
            };
            let bar = Rect::new(prev.x + l, prev.y + prev.h - bottom - 10.0, prev.w - 2.0 * l, 10.0);
            if rad == 0.0 {
                // flush with the card's rounded corners
                c.clipped(bar, |c| mini_bar(c, Rect::new(bar.x, bar.y - 10.0, bar.w, 20.0), 10.0, d.accent, 1.0, false));
                let fg = Rgba::colorref(pal().text).fade(0.55);
                for (k, col) in [d.accent, fg, fg].into_iter().enumerate() {
                    c.fill(Rect::new(bar.cx() - 8.0 + k as f32 * 6.0, bar.cy() - 2.0, 4.0, 4.0), 1.0, col);
                }
            } else {
                mini_bar(c, bar, rad, d.accent, 1.0, true);
            }
            let ring = Rgba::white(0.1).mix(Rgba::white(0.3), hot);
            if on {
                c.ring(prev, 10.0, 2.0, d.accent);
            } else {
                c.ring(prev, 10.0, 1.0 + 0.5 * hot, ring);
            }
            c.text(style_name(*st), Rect::new(r.x, r.y + 70.0, r.w, 15.0), LABEL, if on { INK } else { SOFT }, Align::Center);
        }
        K::Dot(a) => {
            let on = *a == style::accent() && style::custom_colors().is_none_or(|c| c[4] == u32::MAX);
            let k = 1.0 + 0.1 * f.hover(it.id, 200, SPRING);
            let col = Rgba::colorref(a.color());
            let (cx, cy) = (r.cx(), r.cy());
            c.transformed(cx, cy, k, 0.0, 0.0, |c| {
                if on {
                    c.ring(Rect::new(cx - 11.0, cy - 11.0, 22.0, 22.0), 11.0, 1.6, col);
                }
                c.circle(cx, cy, if on { 7.0 } else { 9.0 }, col);
            });
        }
        K::Appearance => draw_appearance(c, f, r),
        K::Row(row) => draw_row(c, f, it, row, d),
        K::Back => {
            let hot = f.hover(it.id, 140, SPRING);
            c.fill(r, 10.0, Rgba::white(0.09 * hot));
            c.icon(BACK_ARROW, (r.x + 14.0, r.cy()), 16.0, 2.2, SOFT, 0.0);
            c.text(t!("Назад", "Back", ja: "戻る", pt: "Voltar", zh: "返回"), Rect::new(r.x + 30.0, r.y, r.w, r.h), BODY, SOFT, Align::Start);
        }
        K::ColorRow { i, open } => {
            let hot = f.hover(it.id, 140, SPRING);
            let p = pal();
            let cols = style::custom_colors();
            let eff = [p.bg, p.line, p.hover, p.active, p.accent, p.text, p.dim][*i];
            let set = cols.is_some_and(|c| c[*i] != u32::MAX);
            if *open {
                c.fill(Rect::new(r.x, r.y, r.w, 108.0), 12.0, Rgba::white(0.05));
            }
            c.fill(r, 10.0, Rgba::white(0.09 * hot));
            let (cx, cy) = (r.x + 10.0 + 10.0, r.cy());
            c.circle(cx, cy, 9.0, Rgba::colorref(eff));
            c.ring(Rect::new(cx - 9.5, cy - 9.5, 19.0, 19.0), 9.5, 1.0, Rgba::white(0.22));
            c.text(color_name(*i), Rect::new(r.x + 42.0, r.y, 280.0, r.h), BODY, INK, Align::Start);
            c.circle(r.x + r.w - 10.0 - 4.0, cy, 4.0, d.accent.fade(f32::from(set)));
        }
        K::Chip { i, hex } => {
            let sel = style::custom_colors().is_some_and(|c| c[*i] == colorref(*hex));
            let k = 1.0 + 0.12 * f.hover(it.id, 160, SPRING);
            let (cx, cy) = (r.cx(), r.cy());
            let e = chips_in(d);
            c.faded(e.0, |c| {
                c.transformed(cx, cy, k, 0.0, 0.0, |c| {
                    if sel {
                        c.ring(Rect::new(cx - 11.0, cy - 11.0, 22.0, 22.0), 11.0, 1.5, Rgba::pure_white(1.0));
                    }
                    c.circle(cx, cy, 8.0, Rgba::colorref(colorref(*hex))); // already the mode's value (see `chip`)
                    c.ring(Rect::new(cx - 8.0, cy - 8.0, 16.0, 16.0), 8.0, 0.75, Rgba::white(0.2));
                });
            });
        }
        K::ChipReset(s) => {
            let hot = f.hover(it.id, 140, SPRING);
            let e = chips_in(d);
            c.faded(e.0, |c| {
                c.fill(r, 7.0, Rgba::white(0.06).mix(Rgba::white(0.09), hot));
                c.text(s, r, Font::new(11.0, 400), SOFT, Align::Center);
            });
        }
        K::Seg { labels, cur, base } => draw_seg(c, f, r, labels, *cur, *base),
        K::Hit => {}
        K::Switch { label, sub, kbd, on, off } => {
            let hot = if *off { 0.0 } else { f.hover(it.id, 140, SPRING) };
            c.faded(if *off { 0.45 } else { 1.0 }, |c| {
                c.fill(r, 11.0, Rgba::white(0.09 * hot));
                // the label and the line under it, in the middle of the row (lines of 1.35)
                let h = 17.55 * label.len() as f32 + if sub.is_empty() { 0.0 } else { 2.0 + 16.2 * sub.len() as f32 };
                let mut y = r.cy() - h / 2.0;
                for l in label {
                    c.text(l, Rect::new(r.x + 10.0, y, r.w - 66.0, 17.55), BODY, INK, Align::Start);
                    y += 17.55;
                }
                y += 2.0;
                for l in sub {
                    c.text(l, Rect::new(r.x + 10.0, y, r.w - 66.0, 16.2), SMALL, DIM, Align::Start);
                    y += 16.2;
                }
                let at = r.x + r.w - 10.0 - 36.0;
                switch(c, f, it.id, (at, r.cy() - 10.0), *on, d.accent);
                // the keys of the shortcut (`.bkb`), 10 px before the switch and 3 px apart
                let mut x = at - 10.0;
                for k in kbd.iter().rev() {
                    let w = c.measure(k, KBD) + 12.0;
                    let key = Rect::new(x - w, r.cy() - 11.0, w, 22.0);
                    c.fill(key, 6.0, Rgba::white(0.07));
                    c.clipped(Rect::new(key.x, key.y + 21.0, w, 1.0), |c| c.fill(key, 6.0, Rgba::white(0.12)));
                    c.ring(key, 6.0, 1.0, Rgba::white(0.07));
                    c.text(k, key, KBD, SOFT, Align::Center);
                    x -= w + 3.0;
                }
            });
        }
        K::Search(q) => {
            // `.bsq`; once something is typed the field shows its focus (`:focus-within`), the caret and the cross
            let on = !q.is_empty();
            c.fill(r, 11.0, Rgba::white(if on { 0.08 } else { 0.06 }));
            if on {
                c.ring(r, 11.0, 1.5, d.accent.fade(0.65));
            } else {
                c.ring(r, 11.0, 1.0, Rgba::white(0.06));
            }
            c.icon(SEARCH, (r.x + 11.0 + 7.5, r.cy()), 15.0, 2.0, DIM, 0.0);
            let tx = Rect::new(r.x + 34.0, r.y, r.w - 34.0 - 38.0, r.h);
            if on {
                let w = c.measure(q, BODY);
                let shown = Rect::new(tx.x - (w - tx.w + 2.0).max(0.0), tx.y, w.max(tx.w), tx.h);
                c.clipped(tx, |c| c.text(q, shown, BODY, INK, Align::Start));
                if (d.now / 530).is_multiple_of(2) {
                    c.fill(Rect::new(tx.x + w.min(tx.w - 2.0) + 1.0, r.cy() - 8.0, 1.0, 16.0), 0.0, INK);
                }
                let x = Rect::new(r.x + r.w - 30.0, r.y + 6.0, 24.0, 24.0);
                c.fill(x, 7.0, Rgba::white(0.08).mix(Rgba::white(0.14), f.hover(CLEAR, 140, SPRING)));
                c.icon(CROSS, (x.cx(), x.cy()), 11.0, 2.6, SOFT, 0.0);
            } else {
                c.text(t!("Поиск настроек", "Search settings", ja: "設定を検索", pt: "Pesquisar configurações", zh: "搜索设置"), tx, BODY, DIM, Align::Start);
            }
        }
        K::Tile { icon, label, sum, dots } => {
            // `.bt`: the icon on a 32 px tile, the page's name and under it what the page holds
            let hot = f.hover(it.id, 160, EASE);
            let press = f.tween(it.id, 3, if f.press == Some(it.id) { 0.98 } else { 1.0 }, 160, SNAP);
            c.transformed(r.cx(), r.cy(), press, 0.0, 0.0, |c| {
                c.fill(r, 14.0, Rgba::white(0.045).mix(Rgba::white(0.1), hot));
                let tile = Rect::new(r.x + 10.0, r.cy() - 16.0, 32.0, 32.0);
                c.fill(tile, 10.0, Rgba::white(0.07));
                c.icon(icon, (tile.cx(), tile.cy()), 17.0, 1.8, INK, 0.0);
                let (x, w) = (r.x + 52.0, r.w - 62.0);
                if *dots {
                    c.text_fit(label, Rect::new(x, r.cy() - 15.0, w, 16.0), MEDIUM, INK, Align::Start);
                    let p = pal();
                    for (k, col) in [p.bg, p.accent, p.text].into_iter().enumerate() {
                        let cx = x + 5.0 + k as f32 * 13.0;
                        c.circle(cx, r.cy() + 10.0, 4.5, Rgba::colorref(col));
                        c.ring(Rect::new(cx - 4.75, r.cy() + 5.25, 9.5, 9.5), 4.75, 0.5, Rgba::white(0.2));
                    }
                } else {
                    c.text_fit(label, Rect::new(x, r.cy() - 16.5, w, 16.0), MEDIUM, INK, Align::Start);
                    c.text_fit(sum, Rect::new(x, r.cy() + 1.5, w, 15.0), SMALL, DIM, Align::Start);
                }
            });
        }
        K::Foot { icon, label, version } => {
            let hot = f.hover(it.id, 140, SPRING);
            c.fill(r, 12.0, Rgba::white(0.09 * hot));
            c.icon(icon, (r.x + 12.0 + 8.5, r.cy()), 17.0, 1.8, SOFT, 0.0);
            let right = r.x + r.w - 12.0;
            let end = match version {
                Some(v) => {
                    let tw = c.measure(v, SMALL);
                    c.text(v, Rect::new(right - tw - 4.0, r.cy() - 7.5, tw + 4.0, 15.0), SMALL, DIM, Align::End);
                    c.circle(right - tw - 6.0 - 3.5, r.cy(), 3.5, GREEN);
                    right - tw - 13.0
                }
                None => {
                    c.icon(CHEVRON, (right - 7.0, r.cy()), 14.0, 2.4, DIM, 0.0);
                    right - 14.0
                }
            };
            c.text_fit(label, Rect::new(r.x + 39.0, r.y, end - 10.0 - r.x - 39.0 + 4.0, r.h), BODY, INK, Align::Start);
        }
        K::PageHead { icon, title, sub } => {
            let tile = Rect::new(r.x + 10.0, r.y + 4.0, 36.0, 36.0);
            c.fill(tile, 11.0, d.accent.fade(0.2));
            c.icon(icon, (tile.cx(), tile.cy()), 18.0, 1.8, d.accent.accent_text(), 0.0);
            c.text(title, Rect::new(r.x + 58.0, r.y + 4.0, r.w - 68.0, 19.0), Font::new(15.0, 600), INK, Align::Start);
            c.text(sub, Rect::new(r.x + 58.0, r.y + 25.0, r.w - 68.0, 15.0), SMALL, DIM, Align::Start);
        }
        K::Grp => c.fill(r, 14.0, Rgba::white(0.035)),
        K::Preview => draw_preview(c, f, r, d),
        K::Template { name, sub, th, del } => {
            let hot = f.hover(it.id, 140, SPRING);
            let hov = if *del { Rgba::css(229, 72, 77, 0.14) } else { Rgba::white(0.09) };
            c.fill(r, 10.0, hov.fade(hot));
            let thm = &d.themes[*th];
            let thumb = Rect::new(r.x + 10.0, r.cy() - 14.0, 44.0, 28.0);
            let bg = if thm.colors[0] != u32::MAX { thm.colors[0] } else { style::BASE.bg };
            let acc = if thm.colors[4] != u32::MAX { thm.colors[4] } else { thm.accent.color() };
            wallpaper(c, thumb, 6.0, d.walls.and_then(|w| w.thumb.as_ref()), 0.6, true);
            c.clipped(Rect::new(thumb.x, thumb.y + 21.0, 44.0, 7.0), |c| c.fill(Rect::new(thumb.x, thumb.y + 8.0, 44.0, 20.0), 6.0, Rgba::colorref(bg)));
            c.fill(Rect::new(thumb.x + 19.0, thumb.y + 28.0 - 2.0 - 3.0, 6.0, 3.0), 1.0, Rgba::colorref(acc));
            c.text(name, Rect::new(r.x + 66.0, r.y + 8.0, 250.0, 16.0), MEDIUM, INK, Align::Start);
            c.text(sub, Rect::new(r.x + 66.0, r.y + 25.0, 250.0, 15.0), SMALL, DIM, Align::Start);
            let (ic, col) = if *del { (CROSS, BAD) } else { (CHEVRON, DIM) };
            c.icon(ic, (r.x + r.w - 10.0 - 8.0, r.cy()), 16.0, 2.0, col, 0.0);
        }
        K::Note(s) => {
            c.fill(r, 12.0, Rgba::white(0.04));
            c.text(s, r, BODY, DIM, Align::Center);
        }
        K::Action { icon, label, ink, h } => {
            let hot = f.hover(it.id, 140, SPRING);
            let hov = if *ink == Tone::Bad { Rgba::css(229, 72, 77, 0.14) } else { Rgba::white(0.09) };
            c.fill(r, 10.0, hov.fade(hot));
            c.icon(icon, (r.x + 19.0, r.y + h / 2.0), 18.0, 1.8, ink.rgba(d.accent), 0.0);
            let (font, text) = if *ink == Tone::Accent { (MEDIUM, d.accent.accent_text()) } else { (BODY, ink.rgba(d.accent)) }; // the label is `aT`, the plus stays the accent
            c.text(label, Rect::new(r.x + 40.0, r.y, r.w - 50.0, *h), font, text, Align::Start);
        }
        K::LangRow { code, name, on } => {
            let hot = f.hover(it.id, 140, SPRING);
            c.fill(r, 10.0, Rgba::white(if *on { 0.05 } else { 0.0 }).mix(Rgba::white(0.09), hot));
            let chip = Rect::new(r.x + 12.0, r.cy() - 10.0, 28.0, 20.0);
            c.fill(chip, 5.0, Rgba::white(0.08));
            c.text(code, chip, Font::new(10.0, 600).tracking(0.02), SOFT, Align::Center);
            c.text(name, Rect::new(r.x + 52.0, r.y, 240.0, r.h), MEDIUM, INK, Align::Start);
            if *on {
                c.icon(CHECK, (r.x + r.w - 12.0 - 8.0, r.cy()), 16.0, 2.6, d.accent, 0.0);
            }
        }
        K::Badge(icon) => {
            c.circle(r.cx(), r.cy(), 24.0, Rgba::css(229, 72, 77, 0.14));
            c.icon(icon, (r.cx(), r.cy()), 22.0, 2.0, BAD, 0.0);
        }
        K::Button { label, red } => {
            let hot = f.hover(it.id, 200, EASE);
            let press = f.tween(it.id, 3, if f.press == Some(it.id) { 0.96 } else { 1.0 }, 200, SPRING);
            c.transformed(r.cx(), r.cy(), if *red { press } else { 1.0 }, 0.0, 0.0, |c| {
                if *red {
                    let k = 1.0 + 0.15 * hot;
                    c.fill(r, 12.0, Rgba::new((RED.r * k).min(1.0), (RED.g * k).min(1.0), (RED.b * k).min(1.0), 1.0));
                    c.text(label, r, Font::new(13.0, 600), Rgba::pure_white(1.0), Align::Center);
                } else {
                    c.fill(r, 12.0, Rgba::white(0.07).mix(Rgba::white(0.09), hot));
                    c.text(label, r, MEDIUM, INK, Align::Center);
                }
            });
        }
        K::Hero { when } => draw_hero(c, f, r, when, d),
        K::Card => {
            c.fill(r, 16.0, Rgba::white(0.04));
            c.ring(r, 16.0, 1.0, Rgba::white(0.06));
        }
        K::UpdToggle { label, sub, on } => {
            let hot = if on.is_some() { f.hover(it.id, 140, SPRING) } else { 0.0 };
            c.clipped(r, |c| c.fill(Rect::new(r.x, r.y, r.w, r.h + 200.0), 16.0, Rgba::white(0.09 * hot)));
            let tile = Rect::new(r.x + 12.0, r.y + 12.0, 32.0, 32.0);
            c.fill(tile, 9.0, Rgba::white(0.06));
            c.icon(REFRESH, (tile.cx(), tile.cy()), 17.0, 1.8, SOFT, 0.0);
            c.text(label, Rect::new(r.x + 56.0, r.y + 12.0, 254.0, 17.5), MEDIUM, INK, Align::Start);
            for (k, l) in sub.iter().enumerate() {
                c.text(l, Rect::new(r.x + 56.0, r.y + 12.0 + 19.5 + k as f32 * 16.2, 254.0, 16.2), SMALL, DIM, Align::Start);
            }
            c.faded(if on.is_some() { 1.0 } else { 0.45 }, |c| switch(c, f, it.id, (r.x + r.w - 14.0 - 36.0, r.cy() - 10.0), on.unwrap_or(false), d.accent));
        }
        K::Signed { label, sub } => {
            let tile = Rect::new(r.x + 12.0, r.y + 12.0, 32.0, 32.0);
            c.fill(tile, 9.0, GREEN.alpha(0.12));
            c.icon(SHIELD, (tile.cx(), tile.cy()), 17.0, 1.8, GREEN, 0.0);
            c.text(label, Rect::new(r.x + 56.0, r.y + 12.0, 302.0, 17.5), MEDIUM, INK, Align::Start);
            for (k, l) in sub.iter().enumerate() {
                c.text(l, Rect::new(r.x + 56.0, r.y + 12.0 + 19.5 + k as f32 * 16.2, 302.0, 16.2), SMALL, DIM, Align::Start);
            }
        }
        K::NewsHead => {
            c.text(t!("Что нового", "What's new"), Rect::new(r.x, r.y, 120.0, 20.0), Font::new(13.0, 600), INK, Align::Start);
            let tw = c.measure(t!("Что нового", "What's new"), Font::new(13.0, 600)).ceil();
            let badge = Rect::new(r.x + tw + 8.0, r.y, c.measure(&d.version, Font::new(11.0, 600)).ceil() + 14.0, 20.0);
            c.fill(badge, 6.0, d.accent.fade(0.2));
            c.text(&d.version, badge, Font::new(11.0, 600), d.accent.accent_text(), Align::Center);
        }
        K::News { icon, title, sub, first } => {
            if !first {
                c.fill(Rect::new(r.x, r.y, r.w, 1.0), 0.0, Rgba::white(0.06));
            }
            let top = r.y + if *first { 8.0 } else { 9.0 };
            let tile = Rect::new(r.x, top, 24.0, 24.0);
            c.fill(tile, 7.0, Rgba::white(0.06));
            c.icon(icon, (tile.cx(), tile.cy()), 14.0, 2.0, SOFT, 0.0);
            c.text(title, Rect::new(r.x + 36.0, top, 308.0, 18.2), MEDIUM, INK, Align::Start);
            for (k, l) in sub.iter().enumerate() {
                c.text(l, Rect::new(r.x + 36.0, top + 19.2 + k as f32 * 16.8, 308.0, 16.8), SMALL, DIM, Align::Start);
            }
        }
        K::Remove(label) => {
            let hot = f.hover(it.id, 140, SPRING);
            c.fill(r, 10.0, Rgba::css(229, 72, 77, 0.14).fade(hot));
            let tw = c.measure(label, SMALL).ceil();
            let x = r.cx() - (14.0 + 8.0 + tw) / 2.0;
            c.icon(TRASH, (x + 7.0, r.cy()), 14.0, 2.0, BAD, 0.0);
            c.text(label, Rect::new(x + 22.0, r.y, tw + 4.0, r.h), SMALL, BAD, Align::Start);
        }
    }
}

fn color_name(i: usize) -> &'static str {
    [
        t!("Фон", "Background", ja: "背景", pt: "Fundo", zh: "背景"),
        t!("Линии и рамки", "Lines and borders", ja: "線と枠", pt: "Linhas e bordas", zh: "线条与边框"),
        t!("Наведение", "Hover", ja: "ホバー", pt: "Passar o mouse", zh: "悬停"),
        t!("Нажатие и выбранное", "Pressed and selected", ja: "押下中と選択中", pt: "Pressionado e selecionado", zh: "按下和选中"),
        t!("Акцент", "Accent", ja: "アクセント", pt: "Destaque", zh: "强调色"),
        t!("Текст", "Text", ja: "テキスト", pt: "Texto", zh: "文本"),
        t!("Второстепенный текст", "Secondary text", ja: "補助テキスト", pt: "Texto secundário", zh: "次要文本"),
    ][i]
}

/// `chipsIn`: the chips of a row that has just opened fade in and settle 4 px (opacity, dy).
fn chips_in(d: &Dc<'_>) -> (f32, f32) {
    let (dur, _) = anim::timing(style::anim(), 220, 0);
    if dur == 0 {
        return (1.0, 0.0);
    }
    let e = SNAP.ease((d.now.saturating_sub(d.open_at) as f32 / dur as f32).clamp(0.0, 1.0));
    (e, anim::lerp(-4.0, 0.0, e))
}

fn draw_row(c: &mut Canvas<'_>, f: &mut Frame<'_>, it: &Item, row: &Row, d: &Dc<'_>) {
    let r = it.r;
    let hot = f.hover(it.id, 140, SPRING);
    let hov = if row.danger { Rgba::css(229, 72, 77, 0.14) } else { Rgba::white(0.09) };
    c.fill(r, if r.h > 40.0 { 11.0 } else { 10.0 }, hov.fade(hot)); // a row of a group is 42 high with corners of 11
    let ink = if row.danger { BAD } else { INK };
    c.icon(row.icon, (r.x + 19.0, r.cy()), 18.0, 1.8, if row.danger { BAD } else { SOFT }, 0.0);
    if row.sub.is_empty() {
        c.text(&row.label, Rect::new(r.x + 40.0, r.y, r.w - 50.0, r.h), BODY, ink, Align::Start);
    } else {
        c.text(&row.label, Rect::new(r.x + 40.0, r.cy() - 16.0, r.w - 76.0, 16.0), BODY, ink, Align::Start);
        c.text_fit(row.sub, Rect::new(r.x + 40.0, r.cy() + 2.0, r.w - 76.0, 14.0), Font::new(11.5, 400), DIM, Align::Start);
    }
    let mut right = r.x + r.w - 10.0;
    if row.chevron {
        c.icon(CHEVRON, (right - 7.0, r.cy()), 14.0, 2.4, DIM, 0.0);
        right -= 14.0 + 12.0;
    }
    if row.check {
        c.icon(CHECK, (r.x + r.w - 10.0 - 8.0, r.cy()), 16.0, 2.6, d.accent, 0.0);
        right -= 16.0 + 8.0;
    }
    match &row.val {
        Val::None => {}
        Val::Text(s) => c.text(s, Rect::new(right - 200.0, r.cy() - 7.5, 200.0, 15.0), SMALL, DIM, Align::End),
    }
}

fn draw_seg(c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect, labels: &[String], cur: usize, base: i32) {
    look::seg_track(c, r, 10.0);
    let n = labels.len();
    let w = (r.w - 6.0) / n as f32;
    let pos = f.tween(base, 7, cur as f32, 320, SNAP);
    let thumb = Rect::new(r.x + 3.0 + pos * w, r.y + 3.0, w, 28.0);
    look::seg_thumb(c, thumb, 7.0);
    for (k, l) in labels.iter().enumerate() {
        let id = base + k as i32;
        let sel = f.tween(id, 8, f32::from(k == cur), 200, EASE);
        let hot = f.hover(id, 200, EASE);
        let col = DIM.mix(INK, sel.max(hot));
        c.text(l, Rect::new(r.x + 3.0 + k as f32 * w, r.y + 3.0, w, 28.0), LABEL, col, Align::Center);
    }
}

/// The Appearance control (`apRow`): Light, Dark and Auto in a 262×32 trough, the chosen one on a `--segOn` thumb that glides
/// (`.3s`); each option an icon and a label, `--t1` when chosen and `--t2` otherwise.
fn draw_appearance(c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect) {
    const AUTO: &str = "M12 3a9 9 0 1 0 0 18 9 9 0 1 0 0-18zM12 3v18M12 7.5h4.5M12 12h6M12 16.5h4.5";
    c.fill(r, 10.0, Rgba::white(0.07));
    let cur = ModePref::ALL.iter().position(|&p| p == style::mode_pref()).unwrap_or(2);
    let pos = f.tween(APPEARANCE, 7, cur as f32, 300, SNAP);
    let thumb = Rect::new(r.x + 2.0 + pos * AP_W, r.y + 2.0, AP_W, 28.0);
    c.outside(thumb, 8.0, |c| c.shadow(thumb, 8.0, 1.0, 3.0, Rgba::css(0, 0, 0, 0.18)));
    c.fill(thumb, 8.0, if style::light() { Rgba::pure_white(1.0) } else { Rgba::pure_white(0.14) }); // `--segOn`
    c.ring(thumb, 8.0, 0.5, Rgba::white(0.08));
    let options = [(SUN, t!("Светлое", "Light", ja: "ライト", pt: "Claro", zh: "浅色")), (MOON, t!("Тёмное", "Dark", ja: "ダーク", pt: "Escuro", zh: "深色")), (AUTO, t!("Авто", "Auto", ja: "自動", pt: "Auto", zh: "自动"))];
    for (k, (icon, label)) in options.into_iter().enumerate() {
        let sel = f.tween(APPEARANCE + k as i32, 8, f32::from(k == cur), 200, EASE);
        let col = SOFT.mix(INK, sel);
        let b = Rect::new(r.x + 2.0 + k as f32 * AP_W, r.y + 2.0, AP_W, 28.0);
        let tw = c.measure(label, LABEL).ceil();
        let x = b.cx() - (14.0 + 5.0 + tw) / 2.0;
        c.icon(icon, (x + 7.0, b.cy()), 14.0, 2.0, col, 0.0);
        c.text(label, Rect::new(x + 19.0, b.y, tw + 4.0, b.h), LABEL, col, Align::Start);
    }
}

/// A switch: the 36×20 track and the 16 px knob (`.16s` colour, `.18s` slide).
pub(crate) fn switch(c: &mut Canvas<'_>, f: &mut Frame<'_>, key: i32, (x, y): (f32, f32), on: bool, accent: Rgba) {
    let k = f.tween(key, 1, f32::from(on), 160, EASE);
    let slide = f.tween(key, 2, f32::from(on), 180, SPRING);
    c.fill(Rect::new(x, y, 36.0, 20.0), 10.0, Rgba::white(0.16).mix(accent, k));
    c.circle(x + 2.0 + 8.0 + 16.0 * slide, y + 10.0, 8.0, Rgba::pure_white(1.0));
}

fn draw_preview(c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect, d: &Dc<'_>) {
    let (side, st, size) = (style::side(), style::style(), style::bar_size().min(2));
    let classic = st == Style::Classic;
    let pill = st == Style::Dock;
    let thick = [9.0, 11.0, 13.0][usize::from(size)];
    let (w, h) = (r.w, r.h);
    let edge = if classic { 0.0 } else { 6.0 };
    // the box of the bar inside the preview, as the mockup's left/right/top/bottom
    let (x0, y0, x1, y1) = match side {
        Side::Bottom => {
            let l = if classic { 0.0 } else if pill { w * 0.28 } else { 6.0 };
            (l, h - edge - thick, w - l, h - edge)
        }
        Side::Left => (edge, edge, edge + thick, h - edge),
        Side::Right => (w - edge - thick, edge, w - edge, h - edge),
    };
    let rad = if classic { 0.0 } else { 6.0 };
    let mut g = |slot: u8, to: f32| f.tween(PREVIEW, slot, to, 350, SNAP);
    let (x0, y0, x1, y1) = (g(0, x0), g(1, y0), g(2, x1), g(3, y1));
    let rad = f.tween(PREVIEW, 4, rad, 350, EASE);
    let o = f.tween(PREVIEW, 5, if style::autohide_mode() == style::AutoHide::Always { 0.35 } else { 1.0 }, 300, EASE);
    wallpaper(c, r, 12.0, d.walls.and_then(|w| w.preview.as_ref()), 0.85, false);
    let bar = Rect::new(r.x + x0, r.y + y0, x1 - x0, y1 - y0);
    let bg = Rgba::colorref(pal().bg).alpha(f32::from(style::bar_opacity()) / 100.0);
    c.clipped(r, |c| {
        c.faded(o, |c| {
            c.fill(bar, rad, bg);
            c.ring(bar, rad, 0.5, Rgba::white(0.2));
        });
    });
    c.ring(r, 12.0, 1.0, Rgba::white(0.08));
}

/// The paths of `assets/logo.svg` scaled from its 1254 units to the 24 of [`Canvas::glyph`].
const LOGO_PANE_TOP: &str = "M6.239 6.01H10.22C10.718 6.01 11.1 6.411 11.1 6.89V10.947C11.1 11.426 10.718 11.809 10.239 11.809H6.086C5.435 11.809 4.9 11.273 4.9 10.622V7.311C4.9 6.584 5.512 6.01 6.239 6.01Z";
const LOGO_PANE_BOTTOM: &str = "M6.048 12.565H10.239C10.718 12.565 11.12 12.957 11.12 13.435L11.1 17.684C11.1 18.163 10.718 18.555 10.22 18.555H6.239C5.512 18.555 4.919 17.99 4.919 17.244V13.703C4.919 13.072 5.416 12.565 6.048 12.565Z";
const LOGO_R: &str = "M12.632 6H16.727C17.129 6 17.435 6.201 17.799 6.565L19.617 8.536C19.789 8.727 19.789 8.957 19.617 9.148L16.459 12.383L19.541 15.598C19.694 15.751 19.694 15.962 19.541 16.115L17.761 17.99C17.416 18.354 17.11 18.545 16.708 18.545H12.632C12.134 18.545 11.78 18.163 11.78 17.684V12.871H12.344C12.746 12.88 13.014 13.014 13.321 13.34L14.852 15.043C15.234 15.483 15.617 15.722 16.153 15.722H16.689V14.498H16.287C16.019 14.488 15.847 14.392 15.656 14.201L14.316 12.766C14.086 12.517 14.086 12.134 14.335 11.866L15.656 10.469C15.847 10.258 16.019 10.172 16.325 10.172H16.66V8.938H16.134C15.598 8.938 15.273 9.148 14.89 9.55L13.321 11.158C12.976 11.522 12.689 11.675 12.211 11.675H11.77V6.852C11.77 6.373 12.153 6 12.632 6Z";

fn draw_hero(c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect, when: &str, d: &Dc<'_>) {
    c.fill(r, 18.0, Rgba::white(0.04));
    c.radial(r, 18.0, (r.x, r.y), (r.w * 1.2, r.h * 0.9), d.accent.fade(0.2), 0.6);
    c.ring(r, 18.0, 1.0, Rgba::white(0.07));
    // the logo tile
    let logo = Rect::new(r.x + 18.0, r.y + 20.0, 56.0, 56.0);
    c.outside(logo, 16.0, |c| c.shadow(logo, 16.0, 8.0, 20.0, Rgba::css(0, 0, 0, 0.35)));
    // the owner's logo (assets/logo.svg, 1254 units drawn into a 24 unit square): navy tile, two teal panes, the pale R
    c.gradient(logo, 16.0, Rgba::css(1, 8, 86, 1.0), Rgba::css(1, 31, 219, 1.0));
    c.ring(logo, 16.0, 1.0, Rgba::white(0.08));
    let at = (logo.cx(), logo.cy());
    let size = logo.w * 1254.0 / 1179.0; // the tile of the svg covers 1179 of its 1254 units
    for d in [LOGO_PANE_TOP, LOGO_PANE_BOTTOM] {
        c.glyph(d, at, size, Rgba::css(6, 249, 206, 1.0));
    }
    c.glyph(LOGO_R, at, size, Rgba::css(186, 249, 211, 1.0));
    c.text("WinRust REfork", Rect::new(r.x + 88.0, r.y + 26.5, 150.0, 15.0), SMALL, SOFT, Align::Start);
    c.text(&d.version, Rect::new(r.x + 88.0, r.y + 45.5, 150.0, 24.0), Font::new(24.0, 600).tracking(-0.02).tabular(), INK, Align::Start);
    // the status chip
    let busy = matches!(d.upd, Upd::Busy(_));
    let phase = d.prog.as_ref().map_or("", |p| p.phase.as_str());
    let failed = phase == "error";
    let chip_text = match (d.upd, phase) {
        (Upd::Busy(_), "download") => t!("Загрузка", "Downloading"),
        (Upd::Busy(_), "install") => t!("Установка", "Installing"),
        (Upd::Busy(_), _) => t!("Проверяю", "Checking"),
        (Upd::Done(_), "done") => t!("Обновлено", "Updated"),
        (Upd::Done(_), "uptodate") => t!("Актуально", "Up to date"),
        (Upd::Done(_), "off") => t!("Выключено", "Off"),
        (Upd::Done(_), "error") => t!("Ошибка", "Failed"),
        (Upd::Done(_), _) => t!("Проверка запущена", "Check started"),
        (Upd::Idle, _) => t!("Установлена", "Installed"),
    };
    let tw = c.measure(chip_text, MEDIUM.with_size(12.0)).ceil();
    let cw = 10.0 + 12.0 + 6.0 + tw + 10.0;
    let chip = Rect::new(r.x + r.w - 18.0 - cw, r.y + 35.0, cw, 26.0);
    let pulse = if let Upd::Done(at) = d.upd { SNAP.ease((d.now.saturating_sub(at) as f32 / 350.0).clamp(0.0, 1.0)) } else { 1.0 };
    let (bg, fg) = if busy || failed || phase == "off" { (Rgba::white(0.08), SOFT) } else { (GREEN.alpha(0.14), GREEN_INK) };
    c.transformed(chip.cx(), chip.cy(), anim::lerp(0.9, 1.0, pulse), 0.0, 0.0, |c| {
        c.faded(anim::lerp(0.4, 1.0, pulse), |c| {
            c.fill(chip, 13.0, bg);
            let ic = (chip.x + 10.0 + 6.0, chip.cy());
            if busy {
                c.ring(Rect::new(ic.0 - 4.5, ic.1 - 4.5, 9.0, 9.0), 4.5, 1.5, Rgba::white(0.18));
                let turn = (d.now % 900) as f32 / 900.0 * 360.0;
                c.icon(SPIN_ARC, ic, 12.0, 3.0, fg, turn);
            } else if failed || phase == "off" {
                c.ring(Rect::new(ic.0 - 4.5, ic.1 - 4.5, 9.0, 9.0), 4.5, 1.5, fg);
            } else {
                c.icon(CHECK, ic, 12.0, 3.0, fg, 0.0);
            }
            c.text(chip_text, Rect::new(chip.x + 10.0 + 12.0 + 6.0, chip.y, tw + 4.0, chip.h), MEDIUM.with_size(12.0), fg, Align::Start);
        });
    });
    // the check row
    if d.prog.is_some() {
        // the bar of the whole update, and under it what the updater is doing
        let p = d.prog.as_ref().map_or(0.0, |p| p.pct);
        let track = Rect::new(r.x + 18.0, r.y + 140.0, r.w - 36.0, 6.0);
        c.fill(track, 3.0, Rgba::white(0.1));
        let share = if busy { p } else if failed { p } else { 100.0 };
        c.fill(Rect::new(track.x, track.y, (track.w * (share / 100.0)).max(6.0).min(track.w), track.h), 3.0, if failed { RED } else { d.accent });
        let label = format!("{}%", share.round() as u32);
        let lw = c.measure(&label, SMALL).ceil() + 4.0;
        c.text_fit(when, Rect::new(r.x + 18.0, r.y + 148.0, r.w - 36.0 - lw - 6.0, 16.0), SMALL, DIM, Align::Start);
        c.text(&label, Rect::new(r.x + r.w - 18.0 - lw, r.y + 148.0, lw, 16.0), SMALL, DIM, Align::End);
    } else {
        c.text(when, Rect::new(r.x + 18.0, r.y + 101.5, 200.0, 15.0), SMALL, DIM, Align::Start);
    }
    let btn = Rect::new(r.x + r.w - 18.0 - 118.5, r.y + 92.0, 118.5, 34.0);
    let hot = f.hover(CHECK_NOW, 160, EASE);
    c.fill(btn, 10.0, Rgba::white(0.1).mix(Rgba::white(0.16), hot));
    c.ring(btn, 10.0, 1.0, Rgba::white(0.08));
    let turn = if busy { (d.now % 900) as f32 / 900.0 * 360.0 } else { 0.0 };
    c.icon(REFRESH, (btn.x + 12.0 + 7.5, btn.cy()), 15.0, 2.2, INK, turn);
    let label = if !busy { t!("Проверить", "Check now") } else if matches!(phase, "download" | "install") { t!("Обновляю…", "Updating…") } else { t!("Проверяю…", "Checking…") };
    c.text(label, Rect::new(btn.x + 12.0 + 15.0 + 8.0, btn.y, 90.0, btn.h), MEDIUM, INK, Align::Start);
}

trait WithSize {
    fn with_size(self, s: f32) -> Self;
}
impl WithSize for Font {
    fn with_size(self, s: f32) -> Self {
        Self { size: s, ..self }
    }
}
