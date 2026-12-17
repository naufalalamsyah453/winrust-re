//! How the window is drawn: the caption with the modes, the display, the keys, the converter, the history's drawer. Sizes are the design's
//! (Calculator.dc.html), DIPs from the window's top left corner; widths follow the window's, which glides from one mode's to another's.
use winrust_ui::anim::EASE;
use winrust_ui::frame::{Hot, WIN_CLOSE, WIN_MIN};
use winrust_ui::gfx::{Align, Font, Rgba};
use winrust_ui::widgets::look::{DANGER, MENU_SOLID, ON_ACCENT, RED, T1, T2, T3, accent, focus_ring};

use super::*;
use crate::keys::{Key, Look};

const WIN: Rgba = Rgba::pair(0x1b1c22, 0xfbfbfc);
/// `--segOn`: the chosen one of a row (in dark the design's white of 14 % over the trough, made solid).
const CHOSEN: Rgba = Rgba::pair(0x494a4e, 0xffffff);

const HEAD: f32 = 44.0;
/// The margin round the keys, and the edge of the display's text.
const PAD: f32 = 12.0;
const TEXT: f32 = 20.0;
const KEY_H: f32 = 56.0;
const GAP: f32 = 6.0;
/// The flat row of keys, and the first row under it.
const FLAT_Y: f32 = 204.0;
const KEYS_Y: f32 = 250.0;
/// The line with the memory, the value so far and Backspace.
const SUB: f32 = 168.0;
/// The converter's card of two rows.
const CARD_Y: f32 = 88.0;
const ROW: f32 = 64.0;
const CONV_Y: f32 = HEIGHT - PAD - 4.0 * KEY_H - 3.0 * GAP;
/// A line of the history: 8 + 15 + 2 + 24 + 8, and the gap to the next.
const LINE_H: f32 = 57.0;
const LINE_STEP: f32 = LINE_H + 2.0;

const D_MODE: [&str; 4] = [
    "M6 8h5M8.5 5.5v5M14 8h4M6.5 14.5l4 4M10.5 14.5l-4 4M14 15h4M14 18h4",
    "M4 19c3 0 3-14 6-14M5.5 12h6M14 13l5 6M19 13l-5 6",
    "M8 7l-5 5 5 5M16 7l5 5-5 5",
    "M4 8h14M14.5 4.5L18 8l-3.5 3.5M20 16H6M9.5 12.5L6 16l3.5 3.5",
];
const D_HIST: &str = "M4 12a8 8 0 1 0 2.6-5.9M4 4.5V9h4.5M12 8v4.5l3 1.8";
const D_MIN: &str = "M6 12h12";
const D_CLOSE: &str = "M6 6l12 12M18 6L6 18";
const D_DOWN: &str = "M6 9l6 6 6-6";
const D_WARN: &str = "M12 8v5M12 16.5h.01M10.3 3.9L2.5 17.5a2 2 0 0 0 1.7 3h15.6a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0z";
const D_BACK: &str = "M9 6h10a1 1 0 0 1 1 1v10a1 1 0 0 1-1 1H9l-5-6zM12 10l4 4M16 10l-4 4";
const D_SWAP: &str = "M8 4v15M4.5 15.5L8 19l3.5-3.5M16 20V5M12.5 8.5L16 5l3.5 3.5";

/// What a menu hangs from.
pub fn anchor(tag: u32, w: f32) -> Rect {
    match tag {
        MENU_MEM => Rect::new(PAD, SUB + 2.0, 24.0, 24.0),
        MENU_CAT => Rect::new(PAD, HEAD, w - 2.0 * PAD, 36.0),
        MENU_FROM => Rect::new(w - 104.0, CARD_Y + 16.0, 80.0, 32.0),
        _ => Rect::new(w - 104.0, CARD_Y + ROW + 16.0, 80.0, 32.0),
    }
}

fn ring(c: &mut Canvas<'_>, r: Rect, radius: f32, hot: Hot) {
    if hot.focus {
        c.ring(r.inset(-3.0), radius + 3.0, 2.0, focus_ring().fade(0.9));
    }
}

/// The type of the main line: the longer, the smaller (`disp.fs`).
fn main_size(chars: usize, prog: bool) -> f32 {
    match chars {
        n if prog => if n > 26 { 15.0 } else { 22.0 },
        0..=10 => 44.0,
        11..=15 => 36.0,
        16..=24 => 28.0,
        _ => 20.0,
    }
}

/// `s` in the fixed-pitch face, its right end at `right`, made smaller when it is wider than `room`.
fn mono_right(c: &mut Canvas<'_>, s: &str, right: f32, room: f32, y: f32, h: f32, ink: Rgba) {
    let n = s.chars().count() as f32;
    let mut cell = c.mono_cell(13.0, 1.0).0;
    let mut size = 13.0;
    if n * cell > room {
        cell = room / n;
        size = (cell / 0.6).min(13.0);
    }
    c.mono_text(s, right - n * cell, y, (cell, h), size, false, false, ink);
}

impl View {
    /// Names an item; while the drawer lies over the window Tab does not stop at what is under it.
    fn spot(&self, f: &mut Frame<'_>, id: Id, r: Rect) -> Hot {
        if self.drawer() { f.item(id, r) } else { f.focusable(id, r) }
    }

    pub(super) fn paint(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
        let w = f.size.0;
        c.fill(Rect::new(0.0, 0.0, w, f.size.1), 0.0, WIN);
        self.head(c, f, w);
        if self.m.mode == Mode::Conv {
            self.converter(c, f, w);
        } else {
            self.display(c, f, w);
            self.keypad(c, f, w);
        }
        if self.drawer() {
            self.history(c, f, w);
        } else {
            f.tween(ID_DRAWER, 3, 0.0, 0, EASE); // so that it slides in anew
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // the caption

    fn head(&self, c: &mut Canvas<'_>, f: &mut Frame<'_>, w: f32) {
        c.fill(Rect::new(PAD, 7.0, 146.0, 30.0), 9.0, Rgba::white(0.07));
        for (i, m) in MODES.into_iter().enumerate() {
            let r = Rect::new(PAD + 2.0 + 36.0 * i as f32, 9.0, 34.0, 26.0);
            let id = ID_MODE + i as Id;
            let hot = self.spot(f, id, r);
            f.hand();
            f.tip(format!("{} (Ctrl+{})", texts::mode(m), i + 1));
            let on = f.tween(id, 2, f32::from(u8::from(m == self.m.mode)), 150, SPRING);
            chosen(c, r, 7.0, on);
            c.icon(D_MODE[i], (r.cx(), r.cy()), 15.0, 2.0, T3.mix(T1, on.max(hot.hover)), 0.0);
            ring(c, r, 7.0, hot);
        }
        let hist = self.m.mode != Mode::Conv;
        let right = if hist { w - 116.0 } else { w - 80.0 };
        c.text_fit(texts::mode(self.m.mode), Rect::new(170.0, 0.0, (right - 170.0).max(0.0), HEAD), Font::new(13.0, 500), T2, Align::Start);
        if hist {
            let r = Rect::new(w - 108.0, 8.0, 28.0, 28.0);
            let hot = self.spot(f, ID_HIST, r);
            f.hand();
            f.tip(format!("{} (Ctrl+H)", texts::history()));
            let on = f32::from(u8::from(self.drawer()));
            c.fill(r, 14.0, Rgba::white((0.08 * hot.hover).max(0.1 * on)));
            c.icon(D_HIST, (r.cx(), r.cy()), 15.0, 2.0, T2.mix(T1, hot.hover.max(on)), 0.0);
            ring(c, r, 14.0, hot);
        }
        if !winrust_common::style::ROUND_CAPTION.get() {
            winrust_ui::widgets::caption::win11_buttons(c, f, Rect::new(0.0, 0.0, w, HEAD), &[WIN_MIN, WIN_CLOSE]);
        } else {
        for (id, x, d, tip) in [(WIN_MIN, w - 72.0, D_MIN, texts::minimize()), (WIN_CLOSE, w - 36.0, D_CLOSE, texts::close())] {
            let r = Rect::new(x, 8.0, 28.0, 28.0);
            let hot = f.item(id, r);
            f.hand();
            f.tip(tip);
            let plate = Rgba::white(0.07 + 0.07 * hot.hover);
            let (plate, ink) = if id == WIN_CLOSE { (plate.mix(DANGER, hot.hover), Rgba::pure_white(1.0)) } else { (plate, T1) };
            c.transformed(r.cx(), r.cy(), 1.0 - 0.08 * hot.press, 0.0, 0.0, |c| {
                c.fill(r, 14.0, plate);
                c.icon(d, (r.cx(), r.cy()), 12.0, 2.2, T2.mix(ink, hot.hover), 0.0);
            });
            ring(c, r, 14.0, hot);
        }
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // the display

    fn display(&self, c: &mut Canvas<'_>, f: &mut Frame<'_>, w: f32) {
        // a right click anywhere on it copies and pastes
        f.item(ID_DISPLAY, Rect::new(0.0, HEAD, w, FLAT_Y - HEAD));
        let prog = self.m.mode == Mode::Prog;
        if prog { self.bases(c, f, w) } else { self.tape(c, f, w) }

        let parts = self.m.parts();
        let chars = parts.iter().map(|p| p.text.chars().count() + if p.op { 2 } else { 0 }).sum();
        let (y, h) = if prog { (132.0, 32.0) } else { (108.0, 56.0) };
        let room = w - 2.0 * TEXT;
        let mut size = main_size(chars, prog);
        let mut widths: Vec<f32>;
        loop {
            let font = Font::new(size, 400).tracking(-0.01).tabular();
            widths = parts.iter().map(|p| c.measure(&p.text, font) + if p.op { 0.48 * size } else { 0.0 }).collect();
            let all: f32 = widths.iter().sum();
            if all <= room || size <= 15.0 {
                // what is too long even so shows its end: that is where the typing is
                let mut x = w - TEXT - all;
                f.clipped(c, Rect::new(TEXT, y, room, h), |c, _| {
                    for (p, pw) in parts.iter().zip(&widths) {
                        let (at, ink) = if p.op { (x + 0.24 * size, accent().accent_text()) } else { (x, T1) };
                        c.text(&p.text, Rect::new(at, y, pw + 4.0, h), font, ink, Align::Start);
                        x += pw;
                    }
                });
                break;
            }
            size = (size * room / all).floor().max(15.0);
        }

        // the memory
        let mem = self.m.mem_text();
        let small = Font::new(12.0, 400).tabular();
        let mut mw = 16.0 + c.measure("M", Font::new(12.0, 600)).ceil();
        let letter = mw - 16.0;
        if let Some(t) = &mem {
            mw += 6.0 + c.measure(t, small).ceil();
        }
        let r = Rect::new(PAD, SUB + 2.0, mw, 24.0);
        let hot = self.spot(f, ID_MEM, r);
        f.hand();
        f.tip(texts::memory());
        let set = f32::from(u8::from(mem.is_some()));
        c.fill(r, 12.0, Rgba::white((0.07 * set).max(0.08 * hot.hover)));
        let ink = T3.mix(T1, hot.hover.max(set));
        c.text("M", Rect::new(r.x + 8.0, r.y, letter + 2.0, r.h), Font::new(12.0, 600), ink, Align::Start);
        if let Some(t) = &mem {
            c.text(t, Rect::new(r.x + 14.0 + letter, r.y, mw, r.h), small, ink, Align::Start);
        }
        ring(c, r, 12.0, hot);

        // the value so far, or what went wrong
        let line = Rect::new(r.x + mw + 4.0, SUB, w - 48.0 - (r.x + mw + 4.0), 28.0);
        let font = Font::new(15.0, 400).tabular();
        if self.m.err {
            let tw = c.measure(texts::cannot(), font).min(line.w - 20.0);
            c.icon(D_WARN, (line.x + line.w - tw - 13.0, line.cy()), 14.0, 2.2, RED, 0.0);
            c.text_fit(texts::cannot(), Rect::new(line.x + 20.0, line.y, line.w - 20.0, line.h), font, RED, Align::End);
        } else {
            c.text_fit(&self.m.sub(), line, font, T3, Align::End);
        }

        let r = Rect::new(w - 44.0, SUB, 32.0, 28.0);
        let some = !self.m.toks.is_empty();
        let hot = if some { self.spot(f, ID_BACK, r) } else { Hot::default() };
        if some {
            f.hand();
            f.tip(texts::backspace());
        }
        c.fill(r, 8.0, Rgba::white(0.08 * hot.hover));
        c.icon(D_BACK, (r.cx(), r.cy()), 18.0, 1.8, T2.mix(T1, hot.hover).fade(if some { 1.0 } else { 0.4 }), 0.0);
        ring(c, r, 8.0, hot);
    }

    /// The last two calculations over the display.
    fn tape(&self, c: &mut Canvas<'_>, f: &mut Frame<'_>, w: f32) {
        for (i, e) in self.m.hist.iter().take(2).enumerate() {
            let r = Rect::new(TEXT, 88.0 - 20.0 * i as f32, w - 2.0 * TEXT, 20.0);
            let hot = self.spot(f, ID_TAPE + i as Id, r);
            f.hand();
            f.tip(texts::reuse());
            let (font, bold) = (Font::new(13.0, 400).tabular(), Font::new(13.0, 500).tabular());
            let rw = c.measure(&e.text, bold).ceil().min(r.w);
            c.text_fit(&e.text, Rect::new(r.x + r.w - rw, r.y, rw, r.h), bold, T2.mix(T1, hot.hover), Align::End);
            c.text_fit(&format!("{} =", e.expr), Rect::new(r.x, r.y, (r.w - rw - 6.0).max(0.0), r.h), font, T3.mix(T1, hot.hover), Align::End);
            ring(c, r, 4.0, hot);
        }
    }

    /// The value in the four bases; a click types in that one.
    fn bases(&self, c: &mut Canvas<'_>, f: &mut Frame<'_>, w: f32) {
        for (i, (name, base)) in BASES.iter().enumerate() {
            let r = Rect::new(PAD, HEAD + 22.0 * i as f32, w - 2.0 * PAD, 22.0);
            let hot = self.spot(f, ID_BASE + i as Id, r);
            f.hand();
            let on = *base == self.m.base;
            c.fill(r, 6.0, Rgba::white(if on { 0.08 } else { 0.06 * hot.hover }));
            let cell = c.mono_cell(13.0, 1.0).0;
            c.mono_text(name, r.x + 8.0, r.y, (cell, r.h), 13.0, false, false, if on { accent().accent_text() } else { T3 });
            mono_right(c, &self.m.in_base(*base), r.x + r.w - 8.0, r.w - 60.0, r.y, r.h, if on { T1 } else { T2 });
            ring(c, r, 6.0, hot);
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // the keys

    fn keypad(&self, c: &mut Canvas<'_>, f: &mut Frame<'_>, w: f32) {
        let all = w - 2.0 * PAD;
        let side = keys::side(&self.m);
        let sw = if side.is_empty() { 0.0 } else { (all - PAD) * 3.0 / 7.0 };
        if !side.is_empty() {
            let (labels, on): (Vec<&str>, usize) = if self.m.mode == Mode::Prog {
                (WORDS.iter().map(|x| x.0).collect(), WORDS.iter().position(|x| x.1 == self.m.bits).unwrap_or(0))
            } else {
                (vec!["DEG", "RAD"], usize::from(!self.m.deg))
            };
            self.segments(c, f, Rect::new(PAD, FLAT_Y + 4.0, sw, 32.0), &labels, on);
            self.grid(c, f, ID_SIDE, &side, Rect::new(PAD, KEYS_Y, sw, KEY_H), 3);
        }
        let x = PAD + if side.is_empty() { 0.0 } else { sw + PAD };
        self.grid(c, f, ID_FLAT, &keys::flat(&self.m), Rect::new(x, FLAT_Y, w - PAD - x, 40.0), 4);
        self.grid(c, f, ID_MAIN, &keys::main(&self.m), Rect::new(x, KEYS_Y, w - PAD - x, KEY_H), 4);
    }

    /// Degrees and radians, or the words.
    fn segments(&self, c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect, labels: &[&str], sel: usize) {
        c.fill(r, 8.0, Rgba::white(0.07));
        let n = labels.len() as f32;
        let bw = (r.w - 4.0 - 2.0 * (n - 1.0)) / n;
        for (i, l) in labels.iter().enumerate() {
            let b = Rect::new(r.x + 2.0 + (bw + 2.0) * i as f32, r.y + 2.0, bw, 28.0);
            let id = ID_SEG + i as Id;
            let hot = self.spot(f, id, b);
            f.hand();
            if self.m.mode == Mode::Sci {
                f.tip(if i == 0 { texts::degrees() } else { texts::radians() });
            }
            let on = f.tween(id, 2, f32::from(u8::from(i == sel)), 150, SPRING);
            chosen(c, b, 6.0, on);
            let cell = c.mono_cell(12.0, 1.0).0;
            c.mono_text(l, b.cx() - cell * l.len() as f32 / 2.0, b.y, (cell, b.h), 12.0, false, false, T2.mix(T1, on.max(hot.hover)));
            ring(c, b, 6.0, hot);
        }
    }

    /// Keys in rows of `cols`; `first` is the width of all of them and the place and height of the first row.
    fn grid(&self, c: &mut Canvas<'_>, f: &mut Frame<'_>, id: Id, keys: &[Key], first: Rect, cols: usize) {
        let kw = (first.w - GAP * (cols as f32 - 1.0)) / cols as f32;
        let mut at = 0;
        for (i, k) in keys.iter().enumerate() {
            let span = 1 + usize::from(k.wide);
            let (col, row) = (at % cols, at / cols);
            at += span;
            let r = Rect::new(first.x + (kw + GAP) * col as f32, first.y + (first.h + GAP) * row as f32, kw * span as f32 + GAP * (span as f32 - 1.0), first.h);
            self.key_cap(c, f, id + i as Id, k, r);
        }
    }

    fn key_cap(&self, c: &mut Canvas<'_>, f: &mut Frame<'_>, id: Id, k: &Key, r: Rect) {
        let hot = if k.on { self.spot(f, id, r) } else { Hot::default() };
        if k.on {
            f.hand();
            if !k.name.is_empty() {
                f.tip(k.name);
            }
        }
        let (h, p) = (hot.hover, hot.press);
        let (plate, ink, size) = match k.look {
            Look::Digit => (Rgba::white((0.055 + 0.045 * h).max(0.15 * p)), T1, 20.0),
            Look::Op => (Rgba::white((0.09 + 0.05 * h).max(0.15 * p)), accent().accent_text(), 22.0),
            Look::Tool => (Rgba::white((0.09 + 0.05 * h).max(0.15 * p)), T1, 18.0),
            Look::Clear => (Rgba::white((0.09 + 0.05 * h).max(0.15 * p)), RED, 18.0),
            Look::Flat | Look::Side => (Rgba::white((0.07 * h).max(0.15 * p)), T2.mix(T1, h), 15.0),
            Look::Equals => (accent(), ON_ACCENT, 24.0),
        };
        let radius = if k.look == Look::Flat { 12.0 } else { 14.0 };
        c.faded(if k.on { 1.0 } else { 0.28 }, |c| {
            c.transformed(r.cx(), r.cy(), 1.0 - 0.03 * p, 0.0, 0.0, |c| {
                c.fill(r, radius, plate);
                if k.look == Look::Equals {
                    c.fill(r, radius, Rgba::pure_white(0.1 * h));
                }
                if k.look == Look::Side {
                    c.ring(r, radius, 1.0, Rgba::white(0.08));
                }
                c.text(&k.label, r, Font::new(size, 400).tabular(), ink, Align::Center);
            });
        });
        ring(c, r, radius, hot);
    }

    // -----------------------------------------------------------------------------------------------------------------
    // the converter

    /// A button with a chevron that opens a menu (`.sel`).
    fn pick(&self, c: &mut Canvas<'_>, f: &mut Frame<'_>, id: Id, r: Rect, radius: f32, label: &str) {
        let hot = self.spot(f, id, r);
        f.hand();
        c.fill(r, radius, Rgba::white(0.07 + 0.05 * hot.hover));
        c.text_fit(label, Rect::new(r.x + 12.0, r.y, r.w - 38.0, r.h), Font::new(13.0, 400), T1, Align::Start);
        c.icon(D_DOWN, (r.x + r.w - 14.0, r.cy()), 12.0, 2.4, T3, 0.0);
        ring(c, r, radius, hot);
    }

    fn converter(&self, c: &mut Canvas<'_>, f: &mut Frame<'_>, w: f32) {
        let conv = &self.m.conv;
        let units = CATEGORIES[conv.cat].units;
        self.pick(c, f, ID_CAT, Rect::new(PAD, HEAD, w - 2.0 * PAD, 36.0), 10.0, texts::category(conv.cat));

        let card = Rect::new(PAD, CARD_Y, w - 2.0 * PAD, 2.0 * ROW);
        c.fill(card, 14.0, Rgba::white(0.05));
        f.item(ID_DISPLAY, card);
        c.fill(Rect::new(card.x, card.y + ROW - 1.0, card.w, 1.0), 0.0, Rgba::white(0.07));
        for (i, (text, unit, ink)) in [(self.m.conv_typed(), conv.from, T1), (self.m.conv_text(conv.to), conv.to, accent().accent_text())].into_iter().enumerate() {
            let y = card.y + ROW * i as f32;
            let bw = (c.measure(units[unit].0, Font::new(13.0, 400)).ceil() + 38.0).max(52.0);
            let b = Rect::new(card.x + card.w - 12.0 - bw, y + 16.0, bw, 32.0);
            let r = Rect::new(card.x + 16.0, y, b.x - 8.0 - card.x - 16.0, ROW);
            // a number is never cut: it gets smaller
            let tw = c.measure(&text, Font::new(30.0, 400).tracking(-0.01).tabular());
            let size = if tw > r.w { (30.0 * r.w / tw).floor() } else { 30.0 };
            c.text_fit(&text, r, Font::new(size, 400).tracking(-0.01).tabular(), ink, Align::Start);
            self.pick(c, f, [ID_FROM, ID_TO][i], b, 8.0, units[unit].0);
        }
        let r = Rect::new(card.cx() - 16.0, card.cy() - 16.0, 32.0, 32.0);
        let hot = self.spot(f, ID_SWAP, r);
        f.hand();
        f.tip(texts::swap());
        c.fill(r, 16.0, WIN);
        c.fill(r, 16.0, Rgba::white(0.08 * hot.hover));
        c.ring(r, 16.0, 1.0, Rgba::white(0.1));
        c.icon(D_SWAP, (r.cx(), r.cy()), 15.0, 2.0, T2.mix(T1, hot.hover), 0.0);
        ring(c, r, 16.0, hot);

        let also = self.m.also();
        let (top, bottom) = (card.y + card.h, CONV_Y);
        let mut y = (top + bottom - (16.0 * also.len() as f32 + 8.0 * (also.len() as f32 - 1.0))) / 2.0;
        for u in also {
            let r = Rect::new(card.x + 16.0, y, card.w - 32.0, 16.0);
            c.text(&self.m.conv_text(u), r, Font::new(13.0, 400).tabular(), T2, Align::Start);
            c.text(units[u].0, r, Font::new(13.0, 400), T3, Align::End);
            y += 24.0;
        }
        self.grid(c, f, ID_CONV, &keys::conv(&self.m), Rect::new(PAD, CONV_Y, w - 2.0 * PAD, KEY_H), 4);
    }

    // -----------------------------------------------------------------------------------------------------------------
    // the history

    fn history(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, w: f32) {
        let h = f.size.1;
        let t = f.tween(ID_DRAWER, 3, 1.0, 280, SPRING);
        let under = Rect::new(0.0, HEAD, w, h - HEAD);
        f.item(ID_SCRIM, under);
        c.fill(under, 0.0, if style::light() { Rgba::css(20, 22, 30, 0.14 * t) } else { Rgba::css(0, 0, 0, 0.28 * t) });
        let dw = (w - 48.0).min(300.0);
        let d = Rect::new(w - dw + 16.0 * (1.0 - t), HEAD, dw, h - HEAD);
        f.item(ID_DRAWER, d);
        f.clipped(c, under, |c, f| {
            c.faded(t, |c| {
                c.outside(d, 0.0, |c| c.shadow(d, 0.0, 0.0, 40.0, Rgba::css(0, 0, 0, 0.28)));
                c.fill(d, 0.0, MENU_SOLID);
                c.fill(Rect::new(d.x - 1.0, d.y, 1.0, d.h), 0.0, Rgba::white(0.08));
                self.lines(c, f, d);
            });
        });
    }

    fn lines(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, d: Rect) {
        let font = Font::new(12.0, 400);
        let cw = c.measure(texts::clear(), font).ceil() + 20.0;
        let close = Rect::new(d.x + d.w - 36.0, d.y + 8.0, 28.0, 28.0);
        let clear = Rect::new(close.x - cw, d.y + 8.0, cw, 28.0);
        c.text_fit(texts::history(), Rect::new(d.x + 16.0, d.y, clear.x - d.x - 20.0, 44.0), Font::new(13.0, 500), T1, Align::Start);
        if !self.m.hist.is_empty() {
            let hot = f.focusable(ID_HIST_CLEAR, clear);
            f.hand();
            c.fill(clear, 6.0, Rgba::white(0.08 * hot.hover));
            c.text(texts::clear(), clear, font, T2.mix(T1, hot.hover), Align::Center);
            ring(c, clear, 6.0, hot);
        }
        let hot = f.focusable(ID_HIST_CLOSE, close);
        f.hand();
        f.tip(texts::close());
        c.fill(close, 8.0, Rgba::white(0.08 * hot.hover));
        c.icon(D_CLOSE, (close.cx(), close.cy()), 13.0, 2.2, T2.mix(T1, hot.hover), 0.0);
        ring(c, close, 8.0, hot);

        let list = Rect::new(d.x, d.y + 44.0, d.w, d.h - 44.0);
        let hist = &self.m.hist;
        if hist.is_empty() {
            let r = Rect::new(list.x + 24.0, list.y, list.w - 48.0, list.h - 8.0);
            c.text_fit(texts::no_history(), r, Font::new(13.0, 400), T3, Align::Center);
            return;
        }
        scroll::scroll(c, f, ID_LIST, list, &mut self.scroll, LINE_STEP * hist.len() as f32 - 2.0 + 8.0, |c, f, v| {
            for (i, e) in hist.iter().enumerate() {
                let r = Rect::new(list.x + 4.0, v.at(LINE_STEP * i as f32), list.w - 8.0, LINE_H);
                if r.y + r.h < list.y || r.y > list.y + list.h {
                    continue;
                }
                let hot = f.focusable(ID_LINE + i as Id, r);
                f.hand();
                f.tip(texts::reuse());
                c.fill(r, 10.0, Rgba::white(0.07 * hot.hover));
                let t = Rect::new(r.x + 12.0, r.y + 8.0, r.w - 24.0, 15.0);
                c.text_fit(&e.expr, t, Font::new(12.5, 400).tabular(), T3, Align::End);
                c.text_fit(&e.text, Rect::new(t.x, t.y + 17.0, t.w, 24.0), Font::new(20.0, 400).tabular(), T1, Align::End);
                if hot.focus {
                    c.ring(r.inset(1.0), 9.0, 2.0, focus_ring().fade(0.9));
                }
            }
        });
    }
}

/// The plate of the chosen one of a row, `on` of it.
fn chosen(c: &mut Canvas<'_>, r: Rect, radius: f32, on: f32) {
    if on > 0.0 {
        c.faded(on, |c| {
            c.outside(r, radius, |c| c.shadow(r, radius, 1.0, 2.0, Rgba::css(0, 0, 0, 0.14)));
            c.fill(r, radius, CHOSEN);
        });
    }
}