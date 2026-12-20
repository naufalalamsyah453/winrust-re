//! The small painters of draw.rs: words of two weights, the tiles of a row, the hero card, the battery, the drives, the
//! wallpapers and the Bluetooth radar.

use super::*;

/// Words of two weights wrapped into `r` line by line (19.5 apart): the seconds of the dialog are bold. A part that starts with
/// punctuation sticks to the word before it.
pub(super) fn paint_rich(c: &mut Canvas<'_>, r: Rect, parts: &[(&str, bool)]) {
    let space = c.measure(" ", BODY);
    let (mut x, mut y) = (0.0, 0.0);
    for (text, bold) in parts {
        let font = if *bold { Font::new(13.0, 600).tabular() } else { BODY };
        let ink = if *bold { T1 } else { T2 };
        let glued = text.starts_with([',', '.', ';', ':']);
        for (i, word) in text.split_whitespace().enumerate() {
            let w = c.measure(word, font).ceil();
            let sticks = glued && i == 0;
            let lead = if x == 0.0 || sticks { 0.0 } else { space };
            if x + lead + w > r.w && x > 0.0 {
                (x, y) = (0.0, y + 19.5);
            }
            let at = if x == 0.0 { 0.0 } else { x + lead };
            c.text(word, Rect::new(r.x + at, r.y + y, w + 2.0, 19.5), font, ink, Align::Start);
            x = at + w;
        }
    }
}

pub(super) trait Weight {
    fn weight600(self) -> Self;
}

impl Weight for Font {
    fn weight600(self) -> Self {
        Font { weight: 600, ..self }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// the pieces of a line

pub(super) enum RItem {
    Sig(u32),
    Val(String),
    Spin(f32),
    Chev(bool),
    Switch(Option<bool>, bool),
    Select(String),
    Seg(Vec<String>, usize),
    Btns(Vec<RBtn>),
    Slider { w: f32, v: Option<f32>, mute: Option<(Op, bool)> },
    Steps(usize, String),
    /// The accent swatches: how many, which is chosen.
    Swatches(usize, usize),
}

pub(super) struct RBtn {
    pub(super) label: String,
    pub(super) kind: BKind,
    pub(super) busy: bool,
    pub(super) dis: bool,
}

pub(super) fn btn_width(c: &mut Canvas<'_>, b: &RBtn) -> f32 {
    c.measure(&b.label, Font::new(12.5, 500)).ceil() + 24.0 + if b.busy { 17.0 } else { 0.0 }
}

pub(super) fn item_width(c: &mut Canvas<'_>, it: &RItem) -> f32 {
    match it {
        RItem::Sig(_) => 18.0,
        RItem::Val(s) => c.measure(s, BODY.tabular()).ceil(),
        RItem::Spin(d) => *d,
        RItem::Chev(_) => 12.0,
        RItem::Switch(..) => 38.0,
        RItem::Select(s) => (c.measure(s, Font::new(12.5, 500)).ceil() + 11.0 + 8.0 + 10.0 + 8.0).min(280.0),
        RItem::Seg(l, _) => {
            let names: Vec<&str> = l.iter().map(String::as_str).collect();
            segmented_width(c, &names)
        }
        RItem::Btns(list) => list.iter().map(|b| btn_width(c, b)).sum::<f32>() + 6.0 * (list.len().saturating_sub(1)) as f32,
        RItem::Slider { w, .. } => *w,
        RItem::Steps(..) => 300.0,
        RItem::Swatches(n, _) => *n as f32 * SWATCH,
    }
}

pub(super) fn btn_colors(k: BKind) -> (Rgba, Rgba) {
    match k {
        BKind::Quiet => (ink(0.08), T1),
        BKind::Primary => (acc().accent_fill(), Rgba::pure_white(1.0)),
        BKind::Danger => (Rgba::css(229, 72, 77, 0.16), RED),
        BKind::Chosen => (acc_at(0.20), T1),
        BKind::Soft => (ink(0.06), T2),
    }
}

pub(super) fn paint_tile(c: &mut Canvas<'_>, r: Rect, t: Tile) {
    let (bg, fg, d): (Rgba, Rgba, &'static str) = match t {
        Tile::None => return,
        Tile::Quiet(d) => (ink(0.06), T2, d),
        Tile::Lit(d) => (acc_at(0.20), acc().accent_text(), d),
        Tile::Solid(d, col) => (look::rgb(col), Rgba::pure_white(1.0), d),
        Tile::Soft(d, tone) => {
            let (bg, fg) = match tone {
                Tone::Good => (Rgba::css(76, 195, 138, 0.16), GREEN),
                Tone::Warn => (Rgba::css(255, 163, 72, 0.16), AMBER),
                Tone::Bad => (Rgba::css(229, 72, 77, 0.14), RED),
                Tone::Accent => (acc_at(0.18), acc().accent_text()),
                Tone::Dim | Tone::Faint => (ink(0.06), T2),
            };
            (bg, fg, d)
        }
    };
    c.fill(r, 8.0, bg);
    c.icon(d, (r.cx(), r.cy()), 16.0, 2.0, fg, 0.0);
}

pub(super) fn lock_badge(c: &mut Canvas<'_>, tile: Rect) {
    let (x, y) = (tile.x + tile.w + 2.0 - 11.0, tile.y + tile.h + 2.0 - 11.0);
    c.fill(Rect::new(x + 2.5, y + 5.5, 6.0, 5.0), 1.0, CARD);
    c.ring(Rect::new(x + 2.5, y + 5.5, 6.0, 5.0), 1.0, 1.1, T2);
    c.icon("M8 11V8a4 4 0 0 1 8 0v3", (x + 5.5, y + 3.7), 11.0 * 0.58, 2.2, T2, 0.0);
}

/// A spinning ring: a faint circle and an accent quarter of it, once round in 0.8 s.
pub(super) fn spinner(c: &mut Canvas<'_>, f: &mut Frame<'_>, (cx, cy): (f32, f32), d: f32, col: Rgba) {
    let (r, w) = (d * 6.0 / 16.0, d * 2.4 / 16.0);
    c.arc((cx, cy), r, 0.0, 360.0, w, Rgba::css(127, 127, 127, 0.3));
    c.arc((cx, cy), r, -90.0 + (f.now % 800) as f32 / 800.0 * 360.0, 90.0, w, col);
    f.due(f.now + 16);
}

pub(super) fn paint_hero(c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect, h: &Hero) {
    let t = Rect::new(r.x + 18.0, r.y + 18.0, 48.0, 48.0);
    let (bg, fg) = match h.tone {
        Tone::Good => (Rgba::css(76, 195, 138, 0.16), GREEN),
        Tone::Bad => (Rgba::css(229, 72, 77, 0.14), RED),
        _ => (acc_at(0.18), acc().accent_text()),
    };
    c.fill(t, 12.0, bg);
    c.icon(h.d, (t.cx(), t.cy()), 24.0, 1.9, fg, 0.0);
    let mut right = r.x + r.w - 18.0;
    if let Some((label, _)) = &h.act {
        let bw = c.measure(label, BODY_M).ceil() + 24.0;
        let b = Rect::new(right - bw, r.cy() - 15.0, bw, 30.0);
        let hot = f.focusable(ID_HERO, b);
        f.hand();
        c.transformed(b.cx(), b.cy(), 1.0 - 0.03 * hot.press, 0.0, 0.0, |c| {
            c.fill(b, 8.0, acc().accent_fill());
            c.fill(b, 8.0, Rgba::pure_white(0.1 * hot.hover));
            c.text(label, b, BODY_M, Rgba::pure_white(1.0), Align::Center);
        });
        right = b.x - 16.0;
    }
    let tx = t.x + 48.0 + 16.0;
    c.text_fit(&h.title, Rect::new(tx, r.cy() - 19.5, right - tx, 20.0), Font::new(17.0, 600).tracking(-0.01), T1, Align::Start);
    c.text_fit(&h.sub, Rect::new(tx, r.cy() + 3.5, right - tx, 16.0), BODY, T3, Align::Start);
}

/// The battery card's words: (the big label, the line under it, whether it is low).
#[must_use]
pub fn battery_words(b: &Battery) -> (String, String, bool) {
    let low = b.pct <= 20 && !b.ac;
    let left = b.left.map(|s| {
        let (h, m) = (s / 3600, s % 3600 / 60);
        if h > 0 { tf!("около {} ч {} мин", "about {} h {} min", h, m) } else { tf!("около {} мин", "about {} min", m.max(1)) }
    });
    let sub = if b.ac {
        if b.charging { t!("От сети · идёт зарядка", "Plugged in \u{b7} charging").to_string() } else { t!("От сети", "Plugged in").to_string() }
    } else {
        let mut s = t!("От батареи", "On battery").to_string();
        if let Some(l) = left {
            s = format!("{s} \u{b7} {}", tf!("осталось {}", "{} left", l));
        }
        if low {
            s.push_str(t!(" · скоро подключите питание", " \u{b7} plug in soon"));
        }
        s
    };
    (format!("{}%", b.pct), sub, low)
}

pub(super) fn paint_battery(c: &mut Canvas<'_>, r: Rect, b: Option<&Battery>) {
    let ic = Rect::new(r.x + 18.0, r.cy() - 20.0, 86.0, 40.0);
    let tx = if b.is_some() { ic.x + 86.0 + 18.0 } else { r.x + 18.0 + 48.0 + 18.0 };
    match b {
        Some(b) => {
            let (label, sub, low) = battery_words(b);
            c.ring(ic, 9.0, 2.0, ink(0.28));
            let fill = Rect::new(ic.x + 4.0, ic.y + 4.0, (86.0 - 8.0) * f32::from(b.pct) / 100.0, 32.0);
            c.fill(fill, 5.0, if low { Rgba::hex(0xffa348) } else { GREEN });
            c.fill(Rect::new(ic.x + 88.0, ic.y + 13.0, 4.0, 14.0), 2.0, ink(0.28));
            if b.charging {
                let bc = (ic.x + 35.0 + 8.0, ic.y + 12.0 + 8.0);
                c.glyph("M13 2L5 13h6l-1 9 8-12h-6z", bc, 16.0, Rgba::pure_white(1.0));
                c.icon("M13 2L5 13h6l-1 9 8-12h-6z", bc, 16.0, 1.0, Rgba::css(0, 0, 0, 0.4), 0.0);
            }
            c.text(&label, Rect::new(tx, r.cy() - 22.5, 500.0, 26.0), Font::new(22.0, 600).tracking(-0.01), if low { AMBER } else { T1 }, Align::Start);
            c.text_fit(&sub, Rect::new(tx, r.cy() + 3.5, r.x + r.w - 18.0 - tx, 16.0), BODY, T3, Align::Start);
        }
        None => {
            let t = Rect::new(r.x + 18.0, r.cy() - 24.0, 48.0, 48.0);
            c.fill(t, 12.0, ink(0.06));
            c.icon(look::PLUG, (t.cx(), t.cy()), 24.0, 1.8, T2, 0.0);
            c.text(t!("От сети", "Plugged in"), Rect::new(tx, r.cy() - 22.5, 500.0, 26.0), Font::new(22.0, 600).tracking(-0.01), T1, Align::Start);
            c.text_fit(t!("Этот ПК работает от сети и не имеет батареи", "This PC runs on mains power and has no battery"), Rect::new(tx, r.cy() + 3.5, r.x + r.w - 18.0 - tx, 16.0), BODY, T3, Align::Start);
        }
    }
}

fn hue(h: Hue) -> Rgba {
    match h {
        Hue::Accent => acc(),
        Hue::Soft => acc_at(0.45),
        Hue::Yellow => Rgba::hex(0xf2cc6b),
    }
}

pub(super) fn paint_drives(c: &mut Canvas<'_>, r: Rect, drives: &[Drive]) {
    let mut y = r.y;
    for (i, d) in drives.iter().enumerate() {
        if i > 0 {
            c.fill(Rect::new(r.x, y, r.w, 1.0), 0.0, ink(0.06));
            y += 1.0;
        }
        let x = r.x + 16.0;
        let w = r.w - 32.0;
        c.icon(look::DRIVE, (x + 8.0, y + 12.0 + 8.0), 16.0, 1.9, T2, 0.0);
        let nw = c.measure(&d.name, BODY_M).ceil();
        c.text(&d.name, Rect::new(x + 26.0, y + 12.0, nw, 16.0), BODY_M, T1, Align::Start);
        c.text(&d.txt, Rect::new(x, y + 12.0 + 0.5, w, 15.0), SMALL.tabular(), T3, Align::End);
        let bar = Rect::new(x, y + 12.0 + 16.0 + 8.0, w, 6.0);
        c.fill(bar, 3.0, ink(0.08));
        c.clipped(bar, |c| {
            let mut px = bar.x;
            for (share, h, _) in &d.parts {
                let pw = bar.w * share.clamp(0.0, 1.0);
                c.fill(Rect::new(px, bar.y, pw, 6.0), 0.0, hue(*h));
                px += pw;
            }
        });
        let mut lx = x;
        for (_, h, text) in &d.parts {
            c.fill(Rect::new(lx, bar.y + 6.0 + 8.0 + 3.5, 7.0, 7.0), 2.0, hue(*h));
            let tw = c.measure(text, Font::new(11.5, 400)).ceil();
            c.text(text, Rect::new(lx + 12.0, bar.y + 6.0 + 8.0, tw, 14.0), Font::new(11.5, 400), T3, Align::Start);
            lx += 12.0 + tw + 14.0;
        }
        y += 76.0;
    }
}

pub(super) fn paint_walls(c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect, walls: &[crate::Wall], pics: &mut Vec<(usize, Picture)>) {
    for (i, w) in walls.iter().enumerate() {
        let b = wall_tile(r, i);
        let hot = f.focusable(ID_WALL + i as Id, b);
        f.hand();
        f.tip(w.label.clone());
        let lift = f.tween(ID_WALL + i as Id, 13, hot.hover, 200, SPRING);
        let b = b.shift(0.0, -2.0 * lift);
        // the real wallpaper's thumbnail is made into a picture once (again after a lost device)
        let pic = w.pic.as_ref().and_then(|t| {
            let key = std::sync::Arc::as_ptr(t) as usize;
            let at = pics.iter().position(|(k, p)| *k == key && c.is_current(p));
            at.or_else(|| {
                pics.retain(|(k, _)| *k != key);
                c.pixels(&t.px, t.w as i32, t.h as i32).map(|p| {
                    pics.push((key, p));
                    pics.len() - 1
                })
            })
        });
        match w.fill {
            _ if pic.is_some() => {
                let p = &pics[pic.unwrap_or(0)].1;
                c.masked(b, 9.0, Xf::NONE, |c| c.picture_in(p, b, 0.0, 1.0, Sample::Smooth));
            }
            Fill::Solid(col) => c.fill(b, 9.0, look::rgb(col)),
            Fill::Gradient(a, m, z, at) => c.gradient_angle(b, 9.0, 160.0, &[(0.0, look::rgb(a)), (at, look::rgb(m)), (1.0, look::rgb(z))]),
        }
        if w.on {
            c.ring(b.inset(-2.0), 11.0, 2.0, CARD);
            c.ring(b.inset(-4.0), 13.0, 2.0, acc());
        } else {
            c.ring(b, 9.0, 1.0, ink(0.1));
        }
        if hot.focus { c.ring(b.inset(-6.0), 15.0, 1.5, T1); }
    }
    let b = wall_tile(r, walls.len());
    let hot = f.focusable(ID_WALL + walls.len() as Id, b);
    f.hand();
    let lift = f.tween(ID_WALL + walls.len() as Id, 13, hot.hover, 200, SPRING);
    let b = b.shift(0.0, -2.0 * lift);
    c.fill(b, 9.0, ink(0.05));
    c.ring(b, 9.0, 1.0, ink(0.14));
    if hot.focus { c.ring(b.inset(-3.0), 12.0, 1.5, acc()); }
    c.icon(look::PLUS, (b.cx(), b.cy() - 8.0 - 2.0 + 2.0), 16.0, 2.0, T2, 0.0);
    c.text(t!("Выбрать…", "Choose\u{2026}"), Rect::new(b.x, b.cy() + 4.0, b.w, 14.0), Font::new(11.5, 400), T2, Align::Center);
}

/// The Bluetooth radar: two rings growing out of a dot, one half a period behind the other.
pub(super) fn paint_radar(c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect, _on: bool) {
    c.fill(Rect::new(r.x, r.y - 1.0, r.w, 1.0), 0.0, ink(0.06));
    let (cx, cy) = (r.x + 16.0 + 15.0, r.cy());
    for k in 0..2 {
        let t = ((f.now + 1600 - 800 * k) % 1600) as f32 / 1600.0;
        let e = 1.0 - (1.0 - t).powi(3);
        let (s, op) = (0.4 + 1.8 * e, 0.8 * (1.0 - e));
        let rr = 8.0 * s;
        c.ring(Rect::new(cx - rr, cy - rr, 2.0 * rr, 2.0 * rr), rr, 2.0, acc().fade(op));
    }
    c.circle(cx, cy, 4.0, acc());
    f.due(f.now + 16);
    c.text(t!("Ищем устройства поблизости. Переведите своё в режим сопряжения.", "Looking for devices nearby. Put yours in pairing mode."), Rect::new(r.x + 16.0 + 30.0 + 14.0, r.y, r.w - 80.0, r.h), BODY, T2, Align::Start);
}
