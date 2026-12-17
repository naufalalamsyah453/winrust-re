//! Painting, by the mockup's measures: the caption (44), the disks (padding 8 20 20; a section per disk with its head of 40, its bar
//! of 56 and rows of 48), the aside (340 wide, padding 24, the running operation at its foot), the status bar (28).
use winrust_common::style;
use winrust_ui::anim::now_ms;
use winrust_ui::frame::{Frame, Hot, Motion, WIN_CLOSE, WIN_MAX, WIN_MIN};
use winrust_ui::gfx::{Align, Canvas, Font, Rect, Rgba};
use winrust_ui::widgets::look::{T1, T2, T3};
use winrust_ui::widgets::scroll;

use super::dialog::DlgKind;
use super::look::*;
use super::*;
use crate::layout::{Health, Scheme};

pub const CAPTION: f32 = 44.0;
pub const ASIDE_W: f32 = 340.0;
pub const STATUS_H: f32 = 28.0;
const ROW_H: f32 = 48.0;
const SVC_H: f32 = 36.0;
const SEG_H: f32 = 56.0;
const HEAD_H: f32 = 40.0;

/// How a `.btn` looks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Btn {
    Quiet,
    Primary,
    Danger,
}

pub fn focus(c: &mut Canvas<'_>, r: Rect, radius: f32, on: bool) {
    if on {
        c.ring(r.inset(-3.0), radius + 3.0, 2.0, winrust_ui::widgets::look::focus_ring());
    }
}

/// `.btn` of the mockup (radius 8, 32 high, 14 to the sides); `off` is `.dis`: faded, and no item to click or Tab to.
pub fn btn(c: &mut Canvas<'_>, f: &mut Frame<'_>, id: Id, r: Rect, label: &str, kind: Btn, off: bool) -> Hot {
    let hot = if off { Hot::default() } else { f.focusable(id, r) };
    if !off {
        f.hand();
    }
    let (font, plate, text) = match kind {
        Btn::Quiet => (STRONG, ink(0.08 + 0.05 * hot.hover), T1),
        Btn::Primary => (Font::new(13.0, 600), accent(), winrust_ui::widgets::look::ON_ACCENT),
        Btn::Danger => (Font::new(13.0, 600), RED_FILL, Rgba::pure_white(1.0)),
    };
    let alpha = if off { 0.42 } else { 1.0 };
    c.faded(alpha, |c| {
        c.transformed(r.cx(), r.cy(), 1.0 - 0.03 * hot.press, 0.0, 0.0, |c| {
            c.fill(r, 8.0, plate);
            if kind != Btn::Quiet && hot.hover > 0.0 {
                c.fill(r, 8.0, Rgba::pure_white(0.1 * hot.hover));
            }
            c.text(label, r, font, text, Align::Center);
        });
    });
    focus(c, r, 8.0, hot.focus);
    hot
}

pub fn btn_width(c: &mut Canvas<'_>, label: &str, kind: Btn) -> f32 {
    let font = if kind == Btn::Quiet { STRONG } else { Font::new(13.0, 600) };
    c.measure(label, font).ceil() + 28.0
}

/// `.pill` at `(x, y)`, its width; `ok` draws the dot and the colour of a state.
fn pill(c: &mut Canvas<'_>, x: f32, y: f32, s: &str, tone: Option<Rgba>) -> f32 {
    let font = NOTE;
    let tw = c.measure(s, font).ceil();
    let dot = if tone.is_some() { 12.0 } else { 0.0 };
    let r = Rect::new(x, y, 10.0 + dot + tw + 10.0, 24.0);
    let col = tone.unwrap_or(T2);
    c.fill(r, 12.0, if tone.is_some() { col.alpha(0.14 * col.themed().a) } else { ink(0.08) });
    if tone.is_some() {
        c.circle(r.x + 13.0, r.cy(), 3.0, col);
    }
    c.text(s, Rect::new(r.x + 10.0 + dot, y, tw + 1.0, 24.0), font, col, Align::Start);
    r.w
}

fn health_tone(h: Health) -> Rgba {
    match h {
        Health::Healthy => OK,
        Health::Warning | Health::Unknown => WARN,
        Health::Unhealthy => winrust_ui::widgets::look::RED,
    }
}

pub fn paint(v: &mut View, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
    if v.dlg.is_some() {
        // behind a dialog the window is a picture: nothing of it takes a click, a key or Tab
        let mut mo = Motion::default();
        mo.maximized = f.maximized();
        let mut inert = Frame { now: f.now, age: f.age, leaving: 0, hover: None, press: None, size: f.size, opacity: 1.0, mo: &mut mo };
        window(v, c, &mut inert);
        super::draw_dlg::paint(v, c, f);
    } else {
        window(v, c, f);
    }
}

fn window(v: &mut View, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
    let (w, h) = f.size;
    c.fill(Rect::new(0.0, 0.0, w, h), 0.0, WIN);
    caption(v, c, f, Rect::new(0.0, 0.0, w, CAPTION));
    let body_h = h - CAPTION - STATUS_H;
    disks(v, c, f, Rect::new(0.0, CAPTION, w - ASIDE_W, body_h));
    aside(v, c, f, Rect::new(w - ASIDE_W, CAPTION, ASIDE_W, body_h));
    status(v, c, Rect::new(0.0, h - STATUS_H, w, STATUS_H));
}

fn caption(v: &mut View, c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect) {
    c.fill(r, 0.0, BAR);
    let tile = Rect::new(12.0, r.cy() - 10.0, 20.0, 20.0);
    c.fill(tile, 6.0, Rgba::hex(0x7fb2e6));
    c.icon(APP, (tile.cx(), tile.cy()), 12.0, 2.6, Rgba::hex(0x0b2440), 0.0);
    c.text(texts::app(), Rect::new(40.0, r.y, 400.0, r.h), STRONG, T1, Align::Start);
    // the window's buttons: 28, 8 apart, 8 from the edge
    let first = if !winrust_common::style::ROUND_CAPTION.get() {
        winrust_ui::widgets::caption::win11_buttons(c, f, r, &winrust_ui::widgets::caption::THREE_BUTTONS)
    } else {
    let mut x = r.w - 8.0 - 3.0 * 28.0 - 2.0 * 8.0;
    let first = x;
    let max_d = if f.maximized() { "M8 8h8v8H8z" } else { "M6 6h12v12H6z" };
    for (id, d) in [(WIN_MIN, "M6 12h12"), (WIN_MAX, max_d), (WIN_CLOSE, "M6 6l12 12M18 6L6 18")] {
        let b = Rect::new(x, r.cy() - 14.0, 28.0, 28.0);
        let hot = f.item(id, b);
        f.hand();
        f.tip(match id {
            WIN_MIN => texts::minimize(),
            WIN_MAX => texts::maximize(f.maximized()),
            _ => texts::close(),
        });
        c.transformed(b.cx(), b.cy(), 1.0 - 0.08 * hot.press, 0.0, 0.0, |c| {
            if id == WIN_CLOSE && hot.hover > 0.0 {
                c.fill(b, 14.0, ink(0.07).mix(winrust_ui::widgets::look::DANGER, hot.hover));
                c.icon(d, (b.cx(), b.cy()), 12.0, 2.2, T2.mix(Rgba::pure_white(1.0), hot.hover), 0.0);
            } else {
                c.fill(b, 14.0, ink(0.07 + 0.07 * hot.hover));
                c.icon(d, (b.cx(), b.cy()), 12.0, 2.2, T2.mix(T1, hot.hover), 0.0);
            }
        });
        focus(c, b, 14.0, hot.focus);
        x += 36.0;
    }
        first
    };
    // refresh (`.ib` of 28), turning while the disks are read
    let rb = Rect::new(first - 8.0 - 28.0, r.cy() - 14.0, 28.0, 28.0);
    let hot = f.focusable(ID_REFRESH, rb);
    f.hand();
    f.tip(format!("{} (F5)", texts::refresh()));
    c.fill(rb, 8.0, ink(0.08 * hot.hover));
    let turning = v.refreshing || v.phase == Phase::Reading;
    let turn = if turning && style::anim() != style::Anim::Off {
        f.due(f.now + 33);
        (now_ms() % 900) as f32 / 900.0 * 360.0
    } else {
        0.0
    };
    c.icon(REFRESH, (rb.cx(), rb.cy()), 14.0, 2.0, T2.mix(T1, hot.hover), turn);
    focus(c, rb, 8.0, hot.focus);
    if !v.admin {
        let label = texts::admin();
        let bw = 10.0 + 13.0 + 6.0 + c.measure(label, SMALL).ceil() + 10.0;
        let b = Rect::new(rb.x - 8.0 - bw, r.cy() - 14.0, bw, 28.0);
        let hot = f.focusable(ID_ADM, b);
        f.hand();
        f.tip(texts::admin_tip());
        c.fill(b, 8.0, ink(0.07 + 0.05 * hot.hover));
        let col = T2.mix(T1, hot.hover);
        c.icon(SHIELD, (b.x + 10.0 + 6.5, b.cy()), 13.0, 2.0, col, 0.0);
        c.text(label, Rect::new(b.x + 29.0, b.y, bw - 29.0, b.h), SMALL, col, Align::Start);
        focus(c, b, 8.0, hot.focus);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// the disks

fn rows_height(d: &Disk) -> f32 {
    let rows = d.parts.iter().filter(|p| p.is_volume() || p.kind == Kind::Free).count() as f32;
    let svc = d.parts.iter().any(Part::is_service);
    rows * ROW_H + if svc { SVC_H } else { 0.0 }
}

fn disks(v: &mut View, c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect) {
    if v.layout.disks.is_empty() {
        let s = match &v.phase {
            Phase::Failed(e) => texts::read_failed(e),
            _ => texts::reading().to_owned(),
        };
        c.text_wrapped(&s, Rect::new(r.x + 40.0, r.y + 72.0, r.w - 80.0, 60.0), BODY, T3, 20.0, 3);
        return;
    }
    let inner = r.w - 40.0;
    let content = 8.0 + v.layout.disks.iter().map(|d| 16.0 + HEAD_H + 12.0 + SEG_H + 8.0 + rows_height(d)).sum::<f32>() + 20.0;
    let (layout, sel, busy, admin) = (&v.layout, v.sel, v.op.is_some(), v.admin);
    let create_ok = |p: &Part| layout.disk(p.key.disk).is_some_and(|d| rules::check(Act::Create, p, d, admin).is_ok());
    scroll::scroll(c, f, ID_LEFT, r, &mut v.left, content, |c, f, view| {
        let mut y = 8.0;
        let mut flat = 0usize;
        for (di, d) in layout.disks.iter().enumerate() {
            y += 16.0;
            head(c, d, Rect::new(r.x + 20.0, view.at(y), inner, HEAD_H));
            y += HEAD_H + 12.0;
            bar(c, f, d, Rect::new(r.x + 20.0, view.at(y), inner, SEG_H), flat, sel);
            y += SEG_H + 8.0;
            for (i, p) in d.parts.iter().enumerate() {
                let id = ID_ROW + (flat + i) as Id;
                let rr = Rect::new(r.x + 12.0, view.at(y), inner + 16.0, ROW_H);
                let on = sel == Some(p.key);
                if p.is_volume() {
                    vol_row(c, f, p, d, rr, id, on, busy && on);
                    y += ROW_H;
                } else if p.kind == Kind::Free {
                    free_row(c, f, p, rr, id, on, !busy && create_ok(p), flat + i);
                    y += ROW_H;
                }
            }
            let svc: Vec<&Part> = d.parts.iter().filter(|p| p.is_service()).collect();
            if !svc.is_empty() {
                let rr = Rect::new(r.x + 12.0, view.at(y), inner + 16.0, SVC_H);
                let on = svc.iter().any(|p| sel == Some(p.key));
                svc_row(c, f, &svc, rr, ID_SVC + di as Id, on);
                y += SVC_H;
            }
            flat += d.parts.len();
        }
    });
}

fn disk_meta(d: &Disk) -> String {
    let scheme = match d.scheme {
        Scheme::Gpt => "GPT",
        Scheme::Mbr => "MBR",
        Scheme::Raw => texts::not_initialized(),
    };
    let mut s = crate::size::text(d.size);
    for part in [d.bus.as_str(), scheme] {
        if !part.is_empty() {
            s += " · ";
            s += part;
        }
    }
    if d.offline {
        s += " · ";
        s += texts::offline();
    } else if d.read_only {
        s += " · ";
        s += texts::read_only();
    }
    s
}

fn head(c: &mut Canvas<'_>, d: &Disk, r: Rect) {
    let hue = if d.external { 285.0 } else { 205.0 };
    let (ti, tb) = tile(hue);
    let t = Rect::new(r.x, r.y, 40.0, 40.0);
    c.fill(t, 10.0, tb);
    c.icon(if d.external { USB } else { APP }, (t.cx(), t.cy()), 20.0, 1.8, ti, 0.0);
    let tone = health_tone(d.health);
    let hs = texts::health(d.health);
    let pw = c.measure(hs, NOTE).ceil() + 32.0;
    pill(c, r.x + r.w - pw, r.cy() - 12.0, hs, Some(tone));
    let tx = t.x + 40.0 + 12.0;
    let room = (r.x + r.w - pw - 12.0 - tx).max(0.0);
    let title = texts::disk(d.number);
    let tw = c.measure(&title, Font::new(15.0, 600)).ceil();
    c.text(&title, Rect::new(tx, r.y + 1.0, tw.min(room), 20.0), Font::new(15.0, 600), T1, Align::Start);
    if !d.model.is_empty() {
        c.text_fit(&format!(" · {}", d.model), Rect::new(tx + tw, r.y + 1.0, (room - tw).max(0.0), 20.0), Font::new(15.0, 400), T2, Align::Start);
    }
    c.text_fit(&disk_meta(d), Rect::new(tx, r.y + 21.0, room, 18.0), NOTE.tabular(), T3, Align::Start);
}

/// The short name inside a segment: "D: Data", "EFI", "Unallocated".
fn seg_name(p: &Part) -> String {
    match p.kind {
        Kind::Volume => match p.letter {
            Some(l) => format!("{l}: {}", p.label.trim()).trim().to_owned(),
            None => View::name(p),
        },
        k => crate::texts::kind_short(k).to_owned(),
    }
}

fn hatch(c: &mut Canvas<'_>, r: Rect) {
    // `repeating-linear-gradient(135deg, ink .07 0 5px, transparent 5px 10px)`: stripes rising to the right, 10 apart across them
    let col = ink(0.07);
    let step = 10.0 * std::f32::consts::SQRT_2;
    c.clipped(r, |c| {
        let mut x = r.x - r.h;
        while x < r.x + r.w + r.h {
            c.line(x, r.y + r.h, x + r.h, r.y, 5.0 / std::f32::consts::SQRT_2 * 1.42, col);
            x += step;
        }
    });
}

fn bar(c: &mut Canvas<'_>, f: &mut Frame<'_>, d: &Disk, r: Rect, flat: usize, sel: Option<Key>) {
    let widths = map::widths(&map::weights(d), r.w);
    let mut x = r.x;
    for (i, (p, w)) in d.parts.iter().zip(widths).enumerate() {
        let s = Rect::new(x, r.y, w, r.h);
        x += w + map::GAP;
        let id = ID_SEG + (flat + i) as Id;
        let hot = f.focusable(id, s);
        f.hand();
        f.tip(format!("{} · {}", View::name(p), crate::size::text(p.size)));
        let on = sel == Some(p.key);
        let hue = hue(p.letter);
        let mut ink_col = T1;
        match p.kind {
            Kind::Free => {
                c.fill(s, 8.0, ink(0.03 * hot.hover));
                hatch(c, s);
                if !on {
                    c.ring(s.inset(0.5), 7.5, 1.0, ink(0.12));
                }
                ink_col = T2;
            }
            Kind::Volume => {
                let (plate, used) = seg_vol(hue, on, hot.hover);
                c.fill(s, 8.0, plate);
                if let Some(u) = p.used.filter(|_| p.size > 0) {
                    let uw = s.w * (u as f64 / p.size as f64).min(1.0) as f32;
                    c.clipped(Rect::new(s.x, s.y, uw, s.h), |c| c.fill(s, 8.0, used));
                }
            }
            _ => {
                c.fill(s, 8.0, ink(0.04 + 0.03 * hot.hover));
                ink_col = T3;
            }
        }
        if on {
            let ring = if p.kind == Kind::Volume { seg_ring(hue) } else { accent() };
            if p.kind != Kind::Volume && p.kind != Kind::Free {
                c.fill(s, 8.0, accent().alpha(0.1));
            }
            c.ring(s.inset(0.75), 7.25, 1.5, ring);
        }
        if hot.focus {
            c.ring(s.inset(0.75), 7.25, 1.5, accent());
        }
        let share = map::share(p, d);
        if map::wide(p, d) {
            let (name, size) = if p.kind == Kind::Free && share < 0.2 { (crate::size::text(p.size), String::new()) } else { (seg_name(p), crate::size::text(p.size)) };
            let tr = Rect::new(s.x + 12.0, s.y, (s.w - 24.0).max(0.0), s.h);
            if size.is_empty() {
                c.text_fit(&name, tr, STRONG, ink_col, Align::Start);
            } else {
                c.text_fit(&name, Rect::new(tr.x, s.cy() - 17.0, tr.w, 17.0), STRONG, ink_col, Align::Start);
                c.text_fit(&size, Rect::new(tr.x, s.cy() + 1.0, tr.w, 16.0), SMALL.tabular(), T2, Align::Start);
            }
        } else if p.is_service() {
            c.icon(LOCK, (s.cx(), s.cy()), 12.0, 2.0, ink_col, 0.0);
        }
    }
}

/// The plate of a row: the selection's tint, the hover's, and the focus ring inside.
fn row_plate(c: &mut Canvas<'_>, r: Rect, on: bool, hot: Hot) {
    if on {
        c.fill(r, 8.0, accent().alpha(0.16));
    } else if hot.hover > 0.0 {
        c.fill(r, 8.0, ink(0.05 * hot.hover));
    }
    if hot.focus {
        c.ring(r.inset(0.75), 7.25, 1.5, accent());
    }
}

#[allow(clippy::too_many_arguments)]
fn vol_row(c: &mut Canvas<'_>, f: &mut Frame<'_>, p: &Part, d: &Disk, r: Rect, id: Id, on: bool, busy: bool) {
    let hot = f.focusable(id, r);
    f.hand();
    row_plate(c, r, on, hot);
    let h = hue(p.letter);
    let (ti, tb) = tile(h);
    let b = Rect::new(r.x + 8.0, r.cy() - 16.0, 36.0, 32.0);
    c.fill(b, 8.0, if on { tile_on(h) } else { tb });
    let letter = p.letter.map_or_else(|| "—".to_owned(), |l| format!("{l}:"));
    let cell = c.mono_cell(12.5, 1.0);
    let lw = cell.0 * letter.chars().count() as f32;
    c.mono_text(&letter, b.cx() - lw / 2.0, b.cy() - cell.1 / 2.0, cell, 12.5, true, false, ti);
    // at the right: "444 GB free of 800 GB" in 188, the bar of 112 before it
    let right = Rect::new(r.x + r.w - 12.0 - 188.0, r.y, 188.0, r.h);
    let size = crate::size::text(p.size);
    if let Some(used) = p.used {
        let of = format!(" {}", texts::of(&size));
        let free = texts::free_of(&crate::size::text(p.size.saturating_sub(used)));
        let ow = c.measure(&of, BODY.tabular()).ceil();
        let fw = c.measure(&free, BODY.tabular()).ceil();
        c.text(&of, Rect::new(right.x + right.w - ow, r.y, ow, r.h), BODY.tabular(), T3, Align::Start);
        c.text_fit(&free, Rect::new((right.x + right.w - ow - fw).max(right.x), r.y, fw.min(right.w - ow), r.h), BODY.tabular(), T1, Align::Start);
        let bar = Rect::new(right.x - 12.0 - 112.0, r.cy() - 2.0, 112.0, 4.0);
        c.fill(bar, 2.0, ink(0.1));
        let pct = if p.size == 0 { 0.0 } else { (used as f64 / p.size as f64).min(1.0) as f32 };
        c.fill(Rect::new(bar.x, bar.y, bar.w * pct, 4.0), 2.0, bar_fill(h));
    } else {
        c.text(&size, right, BODY.tabular(), T3, Align::End);
    }
    // the name, its file system and its tag
    let x0 = b.x + 36.0 + 12.0;
    let x1 = right.x - 12.0 - 112.0 - 12.0;
    let name = if p.label.trim().is_empty() { texts::volume() } else { p.label.trim() };
    let nw = c.measure(name, STRONG).ceil().min((x1 - x0).max(0.0));
    c.text_fit(name, Rect::new(x0, r.y, nw, r.h), STRONG, T1, Align::Start);
    let mut x = x0 + nw + 8.0;
    let mut extra = vec![if p.fs.is_empty() { "RAW".to_owned() } else { p.fs.clone() }];
    if p.holds.windows {
        extra.push(format!("· {}", texts::system_tag()));
    }
    let _ = d;
    for s in extra {
        let w = c.measure(&s, SMALL).ceil();
        if x + w > x1 {
            break;
        }
        c.text(&s, Rect::new(x, r.y + 1.0, w, r.h), SMALL, T3, Align::Start);
        x += w + 8.0;
    }
    if busy && x + 12.0 <= x1 {
        let turn = if style::anim() != style::Anim::Off {
            f.due(f.now + 33);
            (now_ms() % 900) as f32 / 900.0 * 360.0
        } else {
            0.0
        };
        c.icon(SPIN, (x + 6.0, r.cy()), 12.0, 2.6, T2, turn);
    }
}

#[allow(clippy::too_many_arguments)]
fn free_row(c: &mut Canvas<'_>, f: &mut Frame<'_>, p: &Part, r: Rect, id: Id, on: bool, can_new: bool, flat: usize) {
    let hot = f.focusable(id, r);
    row_plate(c, r, on, hot);
    let b = Rect::new(r.x + 8.0, r.cy() - 16.0, 36.0, 32.0);
    c.ring(b.inset(0.5), 7.5, 1.0, ink(0.18));
    c.icon(PLUS, (b.cx(), b.cy()), 12.0, 2.4, T3, 0.0);
    let x0 = b.x + 36.0 + 12.0;
    let name = texts::unallocated();
    let nw = c.measure(name, BODY).ceil();
    c.text(name, Rect::new(x0, r.y, nw, r.h), BODY, T2, Align::Start);
    c.text(&crate::size::text(p.size), Rect::new(x0 + nw + 8.0, r.y + 1.0, 200.0, r.h), SMALL.tabular(), T3, Align::Start);
    if can_new {
        let label = texts::new_volume_btn();
        let bw = btn_width(c, label, Btn::Quiet);
        btn(c, f, ID_NEW_IN_ROW + flat as Id, Rect::new(r.x + r.w - 12.0 - bw, r.cy() - 14.0, bw, 28.0), label, Btn::Quiet, false);
    }
}

fn svc_row(c: &mut Canvas<'_>, f: &mut Frame<'_>, svc: &[&Part], r: Rect, id: Id, on: bool) {
    let hot = f.focusable(id, r);
    f.hand();
    row_plate(c, r, on, hot);
    c.icon(LOCK, (r.x + 8.0 + 16.0, r.cy()), 12.0, 2.0, T3, 0.0);
    let list: Vec<String> = svc.iter().map(|p| format!("{} {}", texts::kind_short(p.kind), crate::size::text(p.size))).collect();
    let s = format!("{}{}", texts::service_row(), list.join(" · "));
    c.text_fit(&s, Rect::new(r.x + 8.0 + 32.0 + 12.0, r.y, r.w - 64.0, r.h), NOTE.tabular(), T3, Align::Start);
}

// ---------------------------------------------------------------------------------------------------------------------
// the aside

/// The aside's main buttons for `p`: "Open in Explorer" for a volume with a letter, "New volume…" for unallocated space.
fn main_action(v: &View, p: &Part) -> Option<(&'static str, Btn)> {
    match p.kind {
        Kind::Volume if v.allowed(Act::Open).is_ok() => Some((texts::open_explorer(), Btn::Quiet)),
        Kind::Free if v.allowed(Act::Create).is_ok() => Some((texts::new_volume_btn(), Btn::Primary)),
        _ => None,
    }
}

pub fn list_label(a: Act) -> &'static str {
    match a {
        Act::Resize => texts::act_resize(),
        Act::Letter => texts::act_letter(),
        Act::Label => texts::act_label(),
        Act::Format => texts::act_format(),
        _ => texts::act_delete(),
    }
}

fn list_hint(a: Act, p: &Part) -> String {
    match a {
        Act::Resize => crate::size::text(p.size),
        Act::Letter => p.letter.map_or_else(|| "—".to_owned(), |l| format!("{l}:")),
        Act::Label if p.label.trim().is_empty() => texts::none().to_owned(),
        Act::Label => p.label.trim().to_owned(),
        Act::Format => p.fs.clone(),
        _ => String::new(),
    }
}

fn facts(v: &View, p: &Part) -> Vec<(&'static str, String)> {
    let d = v.disk_of(p.key);
    let scheme = d.map_or("", |d| match d.scheme {
        Scheme::Gpt => "GPT",
        Scheme::Mbr => "MBR",
        Scheme::Raw => "RAW",
    });
    let bus = d.map_or(String::new(), |d| if d.bus.is_empty() { "—".into() } else { d.bus.clone() });
    let status = texts::health(p.health).to_owned();
    let ty = texts::type_name(p.kind, p.holds.windows || p.holds.system).to_owned();
    match p.kind {
        Kind::Free => vec![(texts::f_size(), crate::size::text(p.size)), (texts::f_status(), texts::not_partitioned().to_owned())],
        Kind::Volume => vec![(texts::f_type(), ty), (texts::f_status(), status), (texts::f_layout(), scheme.to_owned()), (texts::f_bus(), bus)],
        _ => vec![
            (texts::f_size(), crate::size::text(p.size)),
            (texts::f_fs(), if p.fs.is_empty() { "—".into() } else { p.fs.clone() }),
            (texts::f_type(), ty),
            (texts::f_status(), status),
            (texts::f_layout(), scheme.to_owned()),
            (texts::f_bus(), bus),
        ],
    }
}

fn op_height(c: &mut Canvas<'_>, w: f32) -> f32 {
    16.0 + 20.0 + 8.0 + 4.0 + 8.0 + c.lines(texts::op_note(), NOTE, w - 48.0) as f32 * 18.0 + 20.0
}

fn aside(v: &mut View, c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect) {
    c.fill(r, 0.0, WELL);
    c.fill(Rect::new(r.x, r.y, 1.0, r.h), 0.0, ink(0.07));
    let op_h = if v.op.is_some() { op_height(c, r.w) } else { 0.0 };
    let body = Rect::new(r.x + 1.0, r.y, r.w - 1.0, r.h - op_h);
    if v.selected().is_some() {
        // the content's height, measured by drawing it nowhere
        let content = {
            let mut mo = Motion::default();
            let mut dry = Frame { now: f.now, age: f.age, leaving: 0, hover: None, press: None, size: f.size, opacity: 1.0, mo: &mut mo };
            let mut hgt = 0.0;
            c.clipped(Rect::new(0.0, 0.0, 0.0, 0.0), |c| hgt = aside_content(v, c, &mut dry, body.x + 24.0, body.w - 48.0, &|y| y));
            hgt
        };
        let mut sc = std::mem::take(&mut v.right);
        scroll::scroll(c, f, ID_RIGHT, body, &mut sc, content, |c, f, view| {
            aside_content(v, c, f, body.x + 24.0, body.w - 48.0, &|y| view.at(y));
        });
        v.right = sc;
    }
    if let Some(op) = &v.op {
        let o = Rect::new(r.x + 1.0, r.y + r.h - op_h, r.w - 1.0, op_h);
        c.fill(Rect::new(o.x, o.y, o.w, 1.0), 0.0, ink(0.07));
        let x = o.x + 24.0;
        let w = o.w - 48.0;
        let pct = format!("{}%", op.pct);
        let pw = c.measure(&pct, BODY.tabular()).ceil();
        c.text_fit(&op.text, Rect::new(x, o.y + 16.0, w - pw - 8.0, 20.0), STRONG, T1, Align::Start);
        c.text(&pct, Rect::new(x + w - pw, o.y + 16.0, pw, 20.0), BODY.tabular(), T2, Align::Start);
        let bar = Rect::new(x, o.y + 16.0 + 20.0 + 8.0, w, 4.0);
        c.fill(bar, 2.0, ink(0.1));
        c.fill(Rect::new(bar.x, bar.y, w * op.pct.min(100) as f32 / 100.0, 4.0), 2.0, accent());
        c.text_wrapped(texts::op_note(), Rect::new(x, bar.y + 4.0 + 8.0, w, 60.0), NOTE, T3, 18.0, 0);
    }
}

/// The aside's content from its top (`at` maps a content y to the window), its height.
fn aside_content(v: &View, c: &mut Canvas<'_>, f: &mut Frame<'_>, x: f32, w: f32, at: &dyn Fn(f32) -> f32) -> f32 {
    let Some(p) = v.selected() else { return 0.0 };
    let busy = v.busy();
    let mut y = 24.0;
    // the tile, the name, where it is
    let t = Rect::new(x, at(y), 52.0, 52.0);
    let h = hue(p.letter);
    if p.is_volume() {
        let (ti, tb) = tile(h);
        c.fill(t, 14.0, tb);
        let letter = p.letter.map_or_else(|| "—".to_owned(), |l| format!("{l}:"));
        let cell = c.mono_cell(18.0, 1.0);
        let lw = cell.0 * letter.chars().count() as f32;
        c.mono_text(&letter, t.cx() - lw / 2.0, t.cy() - cell.1 / 2.0, cell, 18.0, true, false, ti);
    } else {
        c.ring(t.inset(0.5), 13.5, 1.0, ink(0.18));
        c.icon(if p.kind == Kind::Free { PLUS } else { LOCK }, (t.cx(), t.cy()), 22.0, 1.8, T3, 0.0);
    }
    let d = v.disk_of(p.key);
    let where_ = d.map_or(String::new(), |d| if d.model.is_empty() { texts::disk(d.number) } else { format!("{} · {}", texts::disk(d.number), d.model) });
    c.text_fit(&View::name(p), Rect::new(x + 66.0, t.y + 5.0, w - 66.0, 22.0), Font::new(17.0, 600), T1, Align::Start);
    c.text_fit(&where_, Rect::new(x + 66.0, t.y + 29.0, w - 66.0, 17.0), NOTE, T3, Align::Start);
    y += 52.0;
    if p.is_volume() {
        // the pills, how full it is
        y += 16.0;
        let mut px = x;
        px += pill(c, px, at(y), texts::health(p.health), Some(health_tone(p.health))) + 6.0;
        if !p.fs.is_empty() {
            px += pill(c, px, at(y), &p.fs, None) + 6.0;
        }
        let tag = if p.holds.windows { Some(texts::system_pill()) } else if d.is_some_and(|d| d.external) { Some(texts::external_pill()) } else { None };
        if let Some(tag) = tag {
            pill(c, px, at(y), tag, None);
        }
        y += 24.0;
        if let Some(used) = p.used {
            y += 16.0;
            let bar = Rect::new(x, at(y), w, 8.0);
            c.fill(bar, 4.0, ink(0.1));
            let pct = if p.size == 0 { 0.0 } else { (used as f64 / p.size as f64).min(1.0) as f32 };
            c.fill(Rect::new(x, bar.y, w * pct, 8.0), 4.0, bar_fill(h));
            y += 8.0 + 8.0;
            let size = crate::size::text(p.size);
            let free = texts::free_lower(&crate::size::text(p.size.saturating_sub(used)));
            let fw = c.measure(&free, NOTE.tabular()).ceil();
            c.text_fit(&texts::used_of(&crate::size::text(used), &size), Rect::new(x, at(y), w - fw - 8.0, 17.0), NOTE.tabular(), T1, Align::Start);
            c.text(&free, Rect::new(x + w - fw, at(y), fw, 17.0), NOTE.tabular(), T2, Align::Start);
            y += 17.0;
        }
    }
    if let Some(why) = v.why() {
        y += 16.0;
        let lines = c.lines(&why, BODY, w - 22.0).max(1) as f32;
        c.icon(LOCK, (x + 7.0, at(y) + 10.0), 14.0, 2.0, T3, 0.0);
        c.text_wrapped(&why, Rect::new(x + 22.0, at(y), w - 22.0, lines * 20.0 + 2.0), BODY, T2, 20.0, 0);
        y += lines * 20.0;
    }
    if let Some((label, kind)) = main_action(v, p) {
        y += 20.0;
        let bw = btn_width(c, label, kind);
        btn(c, f, ID_ACT, Rect::new(x, at(y), bw, 32.0), label, kind, busy);
        y += 32.0;
    }
    let dk = d.cloned();
    let after = dk.as_ref().and_then(|d| map::free_after(d, p.key)).filter(|_| v.allowed(Act::Resize).is_ok());
    if let Some(after) = after {
        y += 12.0;
        let label = texts::extend();
        let bw = btn_width(c, label, Btn::Quiet);
        let text = texts::after_volume(&crate::size::text(after));
        let tw = w - 14.0 - 12.0 - bw - 10.0;
        let lines = c.lines(&text, NOTE, tw).max(1) as f32;
        let ch = (lines * 18.0).max(28.0) + 20.0;
        let card = Rect::new(x, at(y), w, ch);
        c.fill(card, 12.0, ink(0.045));
        c.ring(card.inset(0.5), 11.5, 1.0, ink(0.05));
        c.text_wrapped(&text, Rect::new(x + 14.0, card.cy() - lines * 9.0, tw, lines * 18.0 + 2.0), NOTE, T2, 18.0, 0);
        btn(c, f, ID_EXT, Rect::new(x + w - 10.0 - bw, card.cy() - 14.0, bw, 28.0), label, Btn::Quiet, busy);
        y += ch;
    }
    let acts: Vec<(usize, Act)> = LIST.iter().copied().enumerate().filter(|(_, a)| v.allowed(*a).is_ok()).collect();
    if !acts.is_empty() {
        y += 16.0;
        let card = Rect::new(x, at(y), w, acts.len() as f32 * 40.0);
        c.fill(card, 12.0, ink(0.045));
        c.ring(card.inset(0.5), 11.5, 1.0, ink(0.05));
        for (k, (i, a)) in acts.iter().enumerate() {
            let rr = Rect::new(x, card.y + k as f32 * 40.0, w, 40.0);
            if k > 0 {
                c.fill(Rect::new(x, rr.y, w, 1.0), 0.0, ink(0.06));
            }
            let hot = if busy { Hot::default() } else { f.focusable(ID_LIST + *i as Id, rr) };
            if !busy {
                f.hand();
            }
            c.faded(if busy { 0.4 } else { 1.0 }, |c| {
                if hot.hover > 0.0 {
                    let first = k == 0;
                    let last = k + 1 == acts.len();
                    let rad = if first || last { 12.0 } else { 0.0 };
                    c.clipped(rr, |c| c.fill(Rect::new(rr.x, rr.y - if first { 0.0 } else { 12.0 }, rr.w, rr.h + if first && last { 0.0 } else { 12.0 }), rad, ink(0.04 * hot.hover)));
                }
                let col = if *a == Act::Delete { winrust_ui::widgets::look::RED } else { T1 };
                let hint = list_hint(*a, p);
                let hw = c.measure(&hint, NOTE.tabular()).ceil().min(140.0);
                let label = list_label(*a);
                c.text_fit(label, Rect::new(rr.x + 14.0, rr.y, rr.w - 14.0 - 10.0 - 12.0 - 8.0 - hw - 8.0, rr.h), BODY, col, Align::Start);
                if hw > 0.0 {
                    c.text_fit(&hint, Rect::new(rr.x + rr.w - 10.0 - 12.0 - 8.0 - hw, rr.y, hw, rr.h), NOTE.tabular(), T3, Align::End);
                }
                c.icon(CHEVRON, (rr.x + rr.w - 10.0 - 6.0 + 2.0 * hot.hover, rr.cy()), 12.0, 2.4, if *a == Act::Delete { col } else { T3.mix(T1, hot.hover) }, 0.0);
            });
            if hot.focus {
                c.ring(rr.inset(0.75), 6.0, 1.5, accent());
            }
        }
        y += card.h;
    }
    // the details
    y += 24.0;
    c.text(texts::details(), Rect::new(x, at(y), w, 16.0), SMALL, T3, Align::Start);
    y += 16.0 + 8.0;
    let facts = facts(v, p);
    let card = Rect::new(x, at(y), w, facts.len() as f32 * 36.0);
    c.fill(card, 12.0, ink(0.045));
    c.ring(card.inset(0.5), 11.5, 1.0, ink(0.05));
    for (i, (k, val)) in facts.iter().enumerate() {
        let kr = Rect::new(x + 14.0, card.y + i as f32 * 36.0, w - 28.0, 36.0);
        if i > 0 {
            c.fill(Rect::new(x, kr.y, w, 1.0), 0.0, ink(0.06));
        }
        let kw = c.measure(k, BODY).ceil();
        c.text(k, kr, BODY, T2, Align::Start);
        c.text_fit(val, Rect::new(kr.x + kw + 12.0, kr.y, (kr.w - kw - 12.0).max(0.0), kr.h), BODY.tabular(), T1, Align::End);
    }
    y += card.h + 24.0;
    let _ = DlgKind::Resize;
    y
}

fn status(v: &View, c: &mut Canvas<'_>, r: Rect) {
    c.fill(r, 0.0, BAR);
    c.text_fit(&v.status_text(), Rect::new(r.x + 16.0, r.y, r.w - 32.0, r.h), SMALL.tabular(), T2, Align::Start);
}
