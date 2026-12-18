//! The dialogs of the design, drawn by the window itself over a dimmed window: the editors per type, the name of a new or renamed key
//! or value, the questions before a delete and an import, the protected key, the permissions and the backups. A dialog is a list of
//! blocks: its height is measured first, then it is drawn in the middle of the window. Nothing is written before its main button.
use std::path::PathBuf;

use winrust_ui::anim::now_ms;
use winrust_ui::frame::{Cx, Frame, Id, Mods};
use winrust_ui::gfx::{Align, Canvas, Font, Rect, Rgba};
use winrust_ui::widgets::field::{self, FieldStyle};
use winrust_ui::widgets::field_model::{Ev, TextField};
use winrust_ui::widgets::look::{BODY, MENU_SOLID, RED, T1, T2, T3, T4, accent};
use winrust_ui::widgets::scroll;
use winrust_ui::widgets::scroll_model::Scroll;

use super::draw::{Kind, button, check, mono, ring_focus};
use super::{TAG_RESTORE, View, toast};
use crate::model::{self, EditAs, Hex, NumErr, REG_DWORD, REG_EXPAND_SZ, REG_MULTI_SZ, REG_QWORD, REG_SZ, Value, leaf, parent};
use crate::ops::{self, Refused};
use crate::reg::Ace;
use crate::regfile::{Op, Summary};
use crate::texts;

pub const ID_FIELD: Id = 100;
const ID_OK: Id = 101;
pub(super) const ID_CANCEL: Id = 102;
const ID_SEG: Id = 103; // .. 104
const ID_ADD: Id = 105;
const ID_GRID: Id = 106;
pub const ID_LIST: Id = 110; // and its bar, 111
const ID_SCRIM: Id = 99;
const ID_MROW: Id = 1000; // a row of a multi-string: 1000 + 2i the field, + 1 its remove button
pub const ID_CELL: Id = 3000;
const ID_RESTORE: Id = 9000;

const PAD: f32 = 20.0;
const TITLE: Font = Font::new(16.0, 600);
const SMALL: Font = Font::new(12.0, 400);
const NOTE: Font = Font::new(12.5, 400);
const FIELD: Rgba = Rgba::white(0.06);
const CELL: f32 = 28.0;
const CELL_H: f32 = 24.0;
/// The rows of a list a dialog shows before it scrolls.
const MULTI_MAX: f32 = 196.0;
const GRID_LINES: usize = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Key,
    Val,
}

pub enum Editor {
    Text(TextField),
    Number { tf: TextField, hex: bool, bits: u32 },
    Multi(Vec<TextField>),
    Bytes(Hex),
}

pub enum Dlg {
    Edit { v: Value, ed: Editor },
    Name { target: Target, new: bool, kind: Option<u32>, from: String, tf: TextField, err: Option<String> },
    DelVal(String),
    DelKey,
    Protected,
    Import { sum: Summary, file: PathBuf, ops: Vec<Op> },
    ImportBad { file: PathBuf, line: usize },
    ExportOverwrite { key: String, file: PathBuf, target: winrust_common::guarded_save::SaveTarget },
    Elevation,
    Perms(Vec<Ace>),
    Backups,
}

fn tf_of(s: &str) -> TextField {
    let mut t = TextField::new();
    t.set_text(s);
    t
}

impl Dlg {
    pub fn edit(_key: &str, v: Value) -> Self {
        let ed = match model::edit_as(&v) {
            EditAs::Text => Editor::Text(tf_of(&model::sz_text(&v.data))),
            EditAs::Number => {
                let bits = if v.kind == REG_QWORD { 64 } else { 32 };
                Editor::Number { tf: tf_of(&format!("{:x}", model::number(&v).unwrap_or(0))), hex: true, bits }
            }
            EditAs::Multi => {
                let mut rows: Vec<TextField> = model::multi_exact(&v.data).unwrap_or_default().iter().map(|s| tf_of(s)).collect();
                if rows.is_empty() {
                    rows.push(TextField::new());
                }
                Editor::Multi(rows)
            }
            _ => Editor::Bytes(Hex::new(v.data.clone())),
        };
        Dlg::Edit { v, ed }
    }

    pub fn name(target: Target, new: bool, name: &str, kind: Option<u32>) -> Self {
        let mut tf = tf_of(name);
        tf.anchor = 0;
        tf.caret = tf.text.len();
        Dlg::Name { target, new, kind, from: name.to_string(), tf, err: None }
    }

    pub fn field_mut(&mut self, id: Id) -> Option<&mut TextField> {
        match (self, id) {
            (Dlg::Edit { ed: Editor::Text(tf) | Editor::Number { tf, .. }, .. } | Dlg::Name { tf, .. }, ID_FIELD) => Some(tf),
            (Dlg::Edit { ed: Editor::Multi(rows), .. }, id) if id >= ID_MROW && (id - ID_MROW) % 2 == 0 => rows.get_mut(((id - ID_MROW) / 2) as usize),
            _ => None,
        }
    }
}

/// A block of a dialog, top to bottom.
enum B {
    Title(String),
    Text(String),
    /// The file a dialog is about: a file icon and the path in the fixed-pitch face.
    Chip(String),
    Label(&'static str),
    Field { err: bool, prefix: bool, seg: Option<bool> },
    Err(String),
    Line(String),
    Note(String),
    Multi(usize),
    Grid(usize),
    Perms(usize),
    Baks(usize),
    Buttons(Vec<(Id, &'static str, Kind)>),
}

impl B {
    fn height(&self, c: &mut Canvas<'_>, w: f32) -> f32 {
        match self {
            B::Title(_) => 24.0,
            B::Text(s) => 8.0 + 20.0 * c.lines(s, BODY, w) as f32,
            B::Chip(_) => 12.0 + 36.0,
            B::Label(_) => 16.0 + 16.0 + 6.0,
            B::Field { .. } => 32.0,
            B::Err(_) | B::Line(_) => 8.0 + 18.0,
            B::Note(s) => 12.0 + 18.0 * c.lines(s, SMALL, w) as f32,
            B::Multi(n) => 16.0 + (*n as f32 * 38.0).min(MULTI_MAX) + 8.0 + 32.0,
            B::Grid(n) => 16.0 + (n.div_ceil(8).clamp(1, GRID_LINES) as f32) * (CELL_H + 2.0) + 10.0 + 22.0,
            B::Perms(n) => 16.0 + 32.0 + (*n as f32 * 36.0).clamp(36.0, 216.0),
            B::Baks(n) => 16.0 + (*n as f32 * 48.0).clamp(48.0, 288.0),
            B::Buttons(_) => 20.0 + 32.0,
        }
    }
}

fn number_err(e: NumErr, hex: bool, bits: u32) -> String {
    match e {
        NumErr::Empty => texts::enter_number().into(),
        NumErr::Digits if hex => texts::hex_digits().into(),
        NumErr::Digits => texts::dec_digits().into(),
        NumErr::Big => texts::above_max(&match (hex, bits) {
            (true, 32) => "FFFFFFFF".to_string(),
            (true, _) => "FFFFFFFFFFFFFFFF".to_string(),
            (false, 32) => u32::MAX.to_string(),
            (false, _) => u64::MAX.to_string(),
        }),
    }
}

/// The data a new value starts with.
fn empty_data(kind: u32) -> Vec<u8> {
    match kind {
        REG_SZ | REG_EXPAND_SZ => model::sz_bytes(""),
        REG_DWORD => vec![0; 4],
        REG_QWORD => vec![0; 8],
        REG_MULTI_SZ => model::multi_bytes(&[]),
        _ => Vec::new(),
    }
}

impl View {
    /// The blocks of the dialog that is open.
    fn blocks(&self) -> (f32, Vec<B>) {
        let cancel_ok = |ok: &'static str, kind: Kind| B::Buttons(vec![(ID_CANCEL, texts::cancel(), Kind::Plain), (ID_OK, ok, kind)]);
        let Some(d) = &self.dlg else { return (440.0, Vec::new()) };
        match d {
            Dlg::Edit { v, ed } => {
                let name = if v.name.is_empty() { texts::default_name().to_string() } else { v.name.clone() };
                let mut b = vec![B::Title(name), B::Text(format!("{} · {}", texts::kind(v.kind), model::short(&self.key))), B::Label(texts::col_data())];
                match ed {
                    Editor::Text(_) => b.push(B::Field { err: false, prefix: false, seg: None }),
                    Editor::Number { tf, hex, bits } => {
                        let r = model::parse_num(&tf.text, *hex, *bits);
                        b.push(B::Field { err: r.is_err(), prefix: *hex, seg: Some(*hex) });
                        b.push(match r {
                            Ok(n) => B::Line(texts::other_base(*hex, &if *hex { n.to_string() } else { format!("0x{n:x}") })),
                            Err(e) => B::Err(number_err(e, *hex, *bits)),
                        });
                    }
                    Editor::Multi(rows) => {
                        b.pop();
                        b.push(B::Multi(rows.len()));
                    }
                    Editor::Bytes(h) => {
                        b.pop();
                        b.push(B::Grid(h.bytes.len() + 1));
                    }
                }
                b.push(cancel_ok(texts::save(), Kind::Primary));
                (if matches!(ed, Editor::Bytes(_)) { 480.0 } else { 440.0 }, b)
            }
            Dlg::Name { target, new, err, .. } => {
                let title = match (target, new) {
                    (Target::Key, true) => texts::new_key_title(),
                    (Target::Val, true) => texts::new_value_title(),
                    (Target::Key, false) => texts::rename_key(),
                    (Target::Val, false) => texts::rename_value(),
                };
                let mut b = vec![B::Title(title.into())];
                if !new {
                    b.push(B::Text(texts::rename_note().into()));
                }
                b.extend([B::Label(texts::name()), B::Field { err: err.is_some(), prefix: false, seg: None }]);
                if let Some(e) = err {
                    b.push(B::Err(e.clone()));
                }
                b.push(cancel_ok(if *new { texts::create() } else { texts::rename_button() }, Kind::Primary));
                (440.0, b)
            }
            Dlg::DelVal(n) => {
                let name = if n.is_empty() { texts::default_name() } else { n };
                (440.0, vec![B::Title(texts::del_value_title(name)), B::Text(texts::del_value_text(&self.key)), cancel_ok(texts::del_value_ok(), Kind::Danger)])
            }
            Dlg::DelKey => (
                440.0,
                vec![B::Title(texts::del_key_title(leaf(&self.key))), B::Text(texts::del_key_text(&texts::counts_and(self.real_vals(), self.subs))), B::Chip(self.key.clone()), cancel_ok(texts::del_key_ok(), Kind::Danger)],
            ),
            Dlg::Protected => (440.0, vec![B::Title(texts::protected_title().into()), B::Text(texts::protected_text().into()), B::Buttons(vec![(ID_OK, texts::got_it(), Kind::Primary)])]),
            Dlg::Import { sum, file, .. } => (
                440.0,
                vec![B::Title(texts::import_title().into()), B::Text(texts::import_text(sum.keys, sum.values, sum.removes, &sum.under)), B::Chip(file.to_string_lossy().into_owned()), cancel_ok(texts::import_ok(), Kind::Danger)],
            ),
            Dlg::ImportBad { file, line } => {
                (440.0, vec![B::Title(texts::import_bad_title().into()), B::Text(texts::import_bad_text(*line)), B::Chip(file.to_string_lossy().into_owned()), B::Buttons(vec![(ID_OK, texts::got_it(), Kind::Primary)])])
            }
            Dlg::ExportOverwrite { key, file, .. } => (
                480.0,
                vec![B::Title(texts::export_replace_title().into()), B::Text(texts::export_replace_note().into()), B::Chip(file.to_string_lossy().into_owned()), B::Note(key.clone()), cancel_ok(texts::export_replace_ok(), Kind::Danger)],
            ),
            Dlg::Elevation => (
                440.0,
                vec![B::Title(texts::admin().into()), B::Text(texts::elevation_note().into()), cancel_ok(texts::elevation_continue(), Kind::Primary)],
            ),
            Dlg::Perms(list) => (
                480.0,
                vec![B::Title(texts::perms_title(leaf(&self.key))), B::Perms(list.len()), B::Note(texts::perm_note().into()), B::Buttons(vec![(ID_OK, texts::close(), Kind::Plain)])],
            ),
            Dlg::Backups => {
                let n = self.backups().len();
                (520.0, vec![B::Title(texts::backups().into()), B::Baks(n), B::Note(texts::backups_note().into()), B::Buttons(vec![(ID_OK, texts::close(), Kind::Plain)])])
            }
        }
    }

    pub(super) fn backups(&self) -> Vec<ops::Bak> {
        self.demo_baks.clone().unwrap_or_else(|| self.bk.list())
    }

    pub(super) fn paint_dlg(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
        let (ww, wh) = f.size;
        let (w, blocks) = self.blocks();
        f.item(ID_SCRIM, Rect::new(0.0, 0.0, ww, wh));
        c.fill(Rect::new(0.0, 0.0, ww, wh), 14.0, Rgba::pair(0x000000, 0x14161e).alpha(0.42));
        let inner = w - 2.0 * PAD;
        let h = 2.0 * PAD + blocks.iter().map(|b| b.height(c, inner)).sum::<f32>();
        let card = Rect::new(((ww - w) / 2.0).round(), ((wh - h) / 2.0 - 10.0).max(8.0).round(), w, h);
        c.shadow(card, 16.0, 16.0, 48.0, Rgba::new(0.0, 0.0, 0.0, 0.45));
        c.fill(card, 16.0, MENU_SOLID);
        c.ring(card, 16.0, 1.0, Rgba::white(0.08));
        let (x, mut y) = (card.x + PAD, card.y + PAD);
        for b in &blocks {
            let bh = b.height(c, inner);
            self.block(c, f, b, Rect::new(x, y, inner, bh));
            y += bh;
        }
    }

    fn block(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, b: &B, r: Rect) {
        match b {
            B::Title(s) => c.text_fit(s, Rect::new(r.x, r.y, r.w, 24.0), TITLE, T1, Align::Start),
            B::Text(s) => c.text_wrapped(s, Rect::new(r.x, r.y + 8.0, r.w, r.h), BODY, T2, 20.0, 12),
            B::Chip(s) => {
                let chip = Rect::new(r.x, r.y + 12.0, r.w, 36.0);
                c.fill(chip, 8.0, Rgba::white(0.05));
                c.icon("M6 3.5h8l4 4V20.5H6zM14 3.5v4h4", (chip.x + 20.0, chip.cy()), 14.0, 1.8, T3, 0.0);
                mono(c, s, Rect::new(chip.x + 34.0, chip.y, chip.w - 46.0, 36.0), 12.0, T2);
            }
            B::Label(s) => c.text(s, Rect::new(r.x, r.y + 16.0, r.w, 16.0), SMALL, T3, Align::Start),
            B::Field { err, prefix, seg } => self.field_block(c, f, r, *err, *prefix, *seg),
            B::Err(s) => c.text_fit(s, Rect::new(r.x, r.y + 8.0, r.w, 18.0), NOTE, RED, Align::Start),
            B::Line(s) => c.text_fit(s, Rect::new(r.x, r.y + 8.0, r.w, 18.0), NOTE, T3, Align::Start),
            B::Note(s) => c.text_wrapped(s, Rect::new(r.x, r.y + 12.0, r.w, r.h), SMALL, T3, 18.0, 4),
            B::Multi(_) => self.multi_block(c, f, r),
            B::Grid(_) => self.grid_block(c, f, r),
            B::Perms(_) => self.perms_block(c, f, r),
            B::Baks(_) => self.baks_block(c, f, r),
            B::Buttons(list) => {
                let mut right = r.x + r.w;
                for (id, label, kind) in list.iter().rev() {
                    let bw = c.measure(label, Font::new(13.0, 500)) + 28.0;
                    button(c, f, *id, Rect::new(right - bw, r.y + 20.0, bw, 32.0), label, *kind);
                    right -= bw + 8.0;
                }
            }
        }
    }

    fn field_block(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect, err: bool, prefix: bool, seg: Option<bool>) {
        let fw = if seg.is_some() { r.w - 176.0 - 8.0 } else { r.w };
        let fr = Rect::new(r.x, r.y, fw, 32.0);
        c.fill(fr, 8.0, FIELD);
        c.ring(fr, 8.0, 1.0, Rgba::white(0.06));
        let mut text_r = fr;
        if prefix {
            c.text("0x", Rect::new(fr.x + 10.0, fr.y, 20.0, 32.0), BODY, T3, Align::Start);
            text_r = Rect::new(fr.x + 22.0, fr.y, fw - 22.0, 32.0);
        }
        let st = FieldStyle { bare: true, radius: 8.0, ..FieldStyle::INPUT };
        let hot = match self.dlg.as_mut().and_then(|d| d.field_mut(ID_FIELD)) {
            Some(tf) => field::field_with(c, f, ID_FIELD, text_r, tf, "", &st),
            None => return,
        };
        if err {
            c.ring(fr, 8.0, 1.5, RED);
        } else if hot.focus {
            c.ring(fr, 8.0, 1.5, accent());
        }
        if let Some(hex) = seg {
            let sr = Rect::new(r.x + fw + 8.0, r.y, 176.0, 32.0);
            c.fill(sr, 8.0, Rgba::white(0.06));
            for (i, name) in texts::base_names().into_iter().enumerate() {
                let on = (i == 0) == hex;
                let b = Rect::new(sr.x + 2.0 + 86.0 * i as f32, sr.y + 2.0, 86.0, 28.0);
                let hot = f.focusable(ID_SEG + i as Id, b);
                f.hand();
                c.fill(b, 6.0, if on { Rgba::pair(0x494a4e, 0xffffff) } else { Rgba::white(0.06 * hot.hover) });
                c.text(name, b, Font::new(12.5, 500), if on { T1 } else { T2 }, Align::Center);
                ring_focus(c, b, 6.0, hot);
            }
        }
    }

    fn multi_block(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect) {
        let Some(Dlg::Edit { ed: Editor::Multi(rows), .. }) = &mut self.dlg else { return };
        let n = rows.len();
        let list = Rect::new(r.x, r.y + 16.0, r.w, (n as f32 * 38.0).min(MULTI_MAX));
        let st = FieldStyle { radius: 8.0, ..FieldStyle::INPUT };
        scroll::scroll(c, f, ID_LIST, list, &mut self.dlg_scroll, n as f32 * 38.0, |c, f, v| {
            for (i, tf) in rows.iter_mut().enumerate() {
                let y = v.at(i as f32 * 38.0);
                if y + 32.0 < list.y || y > list.y + list.h {
                    continue;
                }
                c.text(&format!("{}", i + 1), Rect::new(list.x, y, 18.0, 32.0), Font::new(12.0, 500).tabular(), T3, Align::End);
                let fr = Rect::new(list.x + 26.0, y, list.w - 26.0 - 36.0 - 4.0, 32.0);
                let id = ID_MROW + 2 * i as Id;
                let hot = field::field_with(c, f, id, fr, tf, "", &st);
                if hot.focus {
                    c.ring(fr, 8.0, 1.5, accent());
                }
                let x = Rect::new(fr.x + fr.w + 4.0, y + 2.0, 28.0, 28.0);
                let hx = f.focusable(id + 1, x);
                f.hand();
                f.tip(texts::remove_string());
                c.fill(x, 8.0, Rgba::white(0.08 * hx.hover));
                c.icon("M6 6l12 12M18 6L6 18", (x.cx(), x.cy()), 12.0, 2.0, T3.mix(T1, hx.hover), 0.0);
                ring_focus(c, x, 8.0, hx);
            }
        });
        let label = texts::add_string();
        let bw = c.measure(label, Font::new(13.0, 500)) + 44.0;
        let b = Rect::new(r.x + 26.0, list.y + list.h + 8.0, bw, 32.0);
        let hot = f.focusable(ID_ADD, b);
        f.hand();
        c.fill(b, 8.0, Rgba::white(0.06 + 0.04 * hot.hover));
        c.icon("M12 5v14M5 12h14", (b.x + 16.0, b.cy()), 13.0, 2.0, T2, 0.0);
        c.text(label, Rect::new(b.x + 28.0, b.y, bw - 28.0, 32.0), Font::new(13.0, 500), T1, Align::Start);
        ring_focus(c, b, 8.0, hot);
    }

    fn grid_block(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect) {
        let Some(Dlg::Edit { ed: Editor::Bytes(h), .. }) = &mut self.dlg else { return };
        let cells = h.bytes.len() + 1;
        let lines = cells.div_ceil(8);
        let box_r = Rect::new(r.x, r.y + 16.0, r.w, lines.min(GRID_LINES) as f32 * (CELL_H + 2.0));
        let gh = f.focusable(ID_GRID, box_r);
        let focused = gh.focus;
        let cell_w = c.mono_cell(12.5, 1.0).0;
        let reveal = h.cur / 8;
        // the caret's line is in view
        let top = self.dlg_scroll.offset(f.now);
        let line_y = reveal as f32 * (CELL_H + 2.0);
        if line_y < top || line_y + CELL_H > top + box_r.h {
            let to = if line_y < top { line_y } else { line_y + CELL_H + 2.0 - box_r.h };
            self.dlg_scroll.scroll_to(to.max(0.0), f.now);
        }
        let Some(Dlg::Edit { ed: Editor::Bytes(h), .. }) = &mut self.dlg else { return };
        scroll::scroll(c, f, ID_LIST, box_r, &mut self.dlg_scroll, lines as f32 * (CELL_H + 2.0), |c, f, v| {
            for line in 0..lines {
                let y = v.at(line as f32 * (CELL_H + 2.0));
                if y + CELL_H < box_r.y || y > box_r.y + box_r.h {
                    continue;
                }
                mono(c, &format!("{:04X}", line * 8), Rect::new(box_r.x, y, 44.0, CELL_H), 12.0, T4);
                let mut ascii = String::new();
                for k in 0..8 {
                    let i = line * 8 + k;
                    if i >= cells {
                        break;
                    }
                    let cr = Rect::new(box_r.x + 44.0 + k as f32 * (CELL + 2.0), y, CELL, CELL_H);
                    let hot = f.item(ID_CELL + i as Id, cr);
                    f.hand();
                    let cur = i == h.cur;
                    c.fill(cr, 5.0, if cur { accent().alpha(if focused { 0.28 } else { 0.16 }) } else { Rgba::white(0.05 + 0.05 * hot.hover) });
                    if cur && focused {
                        c.ring(cr, 5.0, 1.5, accent());
                    }
                    let s = if i < h.bytes.len() {
                        let b = h.bytes[i];
                        ascii.push(if (0x20..0x7f).contains(&b) { b as char } else { '.' });
                        match (cur, h.hi) {
                            (true, Some(d)) => format!("{d:X}_"),
                            _ => format!("{b:02X}"),
                        }
                    } else {
                        match h.hi {
                            Some(d) if cur => format!("{d:X}_"),
                            _ => "+".to_string(),
                        }
                    };
                    let ink = if i < h.bytes.len() || cur { T1 } else { T3 };
                    c.mono_text(&s, cr.x + (CELL - cell_w * s.chars().count() as f32) / 2.0, cr.y, (cell_w, CELL_H), 12.5, false, false, ink);
                }
                mono(c, &ascii, Rect::new(box_r.x + 44.0 + 8.0 * (CELL + 2.0) + 12.0, y, 8.0 * cell_w + 4.0, CELL_H), 12.5, T3);
            }
        });
        let fy = box_r.y + box_r.h + 10.0;
        c.text(&texts::bytes_n(h.bytes.len()), Rect::new(r.x, fy, 160.0, 22.0), SMALL, T3, Align::Start);
        let mut right = r.x + r.w;
        for chip in ["Del", "0–9 A–F"] {
            let cw = c.measure(chip, Font::new(11.0, 500)) + 12.0;
            let cr = Rect::new(right - cw, fy + 2.0, cw, 18.0);
            c.fill(cr, 5.0, Rgba::white(0.07));
            c.text(chip, cr, Font::new(11.0, 500), T2, Align::Center);
            right -= cw + 6.0;
        }
    }

    fn perms_block(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect) {
        let Some(Dlg::Perms(list)) = &self.dlg else { return };
        let list = list.clone();
        let head = Rect::new(r.x, r.y + 16.0, r.w, 32.0);
        let cols = [(texts::who(), head.x + 12.0, head.w - 12.0 - 96.0 - 72.0, Align::Start), (texts::full_control(), head.x + head.w - 168.0, 96.0, Align::Center), (texts::read(), head.x + head.w - 72.0, 72.0, Align::Center)];
        for (s, x, w, a) in cols {
            c.text_fit(s, Rect::new(x, head.y, w, 32.0), SMALL, T3, a);
        }
        c.line(head.x, head.y + 31.5, head.x + head.w, head.y + 31.5, 1.0, Rgba::white(0.08));
        let body = Rect::new(r.x, head.y + 32.0, r.w, r.h - 48.0);
        let n = list.len();
        scroll::scroll(c, f, ID_LIST, body, &mut self.dlg_scroll, n as f32 * 36.0, |c, _f, v| {
            if list.is_empty() {
                c.text(texts::nothing_yet(), Rect::new(body.x + 12.0, body.y, body.w, 36.0), BODY, T3, Align::Start);
            }
            for (i, a) in list.iter().enumerate() {
                let y = v.at(i as f32 * 36.0);
                c.text_fit(&a.who, Rect::new(body.x + 12.0, y, body.w - 12.0 - 168.0 - 8.0, 36.0), BODY, T1, Align::Start);
                check(c, (body.x + body.w - 120.0, y + 18.0), a.full);
                check(c, (body.x + body.w - 36.0, y + 18.0), a.read);
            }
        });
    }

    fn baks_block(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect) {
        let list = self.backups();
        let body = Rect::new(r.x, r.y + 16.0, r.w, r.h - 16.0);
        let n = list.len();
        scroll::scroll(c, f, ID_LIST, body, &mut self.dlg_scroll, n as f32 * 48.0, |c, f, v| {
            if list.is_empty() {
                c.text(texts::no_backups(), Rect::new(body.x, body.y, body.w, 48.0), BODY, T3, Align::Center);
            }
            for (i, b) in list.iter().enumerate() {
                let y = v.at(i as f32 * 48.0);
                if i > 0 {
                    c.line(body.x, y + 0.5, body.x + body.w, y + 0.5, 1.0, Rgba::white(0.06));
                }
                let label = texts::restore();
                let bw = c.measure(label, Font::new(12.5, 500)) + 24.0;
                mono(c, &model::short(&b.key), Rect::new(body.x + 4.0, y + 6.0, body.w - bw - 20.0, 20.0), 12.5, T1);
                let size = if b.size < 10_240 { format!("{} B", b.size) } else { format!("{} KB", b.size / 1024) };
                c.text_fit(&format!("{} · {size}", b.when), Rect::new(body.x + 4.0, y + 26.0, body.w - bw - 20.0, 16.0), SMALL, T3, Align::Start);
                button(c, f, ID_RESTORE + i as Id, Rect::new(body.x + body.w - bw - 4.0, y + 10.0, bw, 28.0), label, Kind::Small);
            }
        });
    }

    // -----------------------------------------------------------------------------------------------------------------
    // what the dialogs do

    fn close_dlg(&mut self, cx: &mut Cx) {
        self.dlg = None;
        self.dlg_scroll = Scroll::default();
        cx.focus(if self.on_vals { super::ID_VALS } else { super::ID_TREE });
    }

    /// The name typed is checked as it is typed: a wrong one shows why, and the main button does nothing with it.
    pub(super) fn check_name(&mut self) {
        let siblings = |v: &View, target: Target, new: bool| -> Vec<String> {
            match target {
                Target::Key => v.reg.subkeys(if new { &v.key } else { parent(&v.key) }).unwrap_or_default(),
                Target::Val => v.vals.iter().filter(|x| !(x.name.is_empty() && v.synthetic)).map(|x| x.name.clone()).collect(),
            }
        };
        let Some(Dlg::Name { target, new, from, tf, .. }) = &self.dlg else { return };
        let (target, new, name) = (*target, *new, tf.text.clone());
        let same = !new && name == *from;
        let err = if !model::name_ok(&name) {
            Some(texts::bad_name().to_string())
        } else if !same && siblings(self, target, new).iter().any(|s| s.eq_ignore_ascii_case(&name) && (new || !s.eq_ignore_ascii_case(from) || target == Target::Val)) {
            Some(if target == Target::Key { texts::key_exists() } else { texts::value_exists() }.to_string())
        } else {
            None
        };
        if let Some(Dlg::Name { err: e, .. }) = &mut self.dlg {
            *e = err;
        }
    }

    fn after_write(&mut self, cx: &mut Cx, text: &str, backup: Option<PathBuf>) {
        self.bak_count = None;
        match backup {
            Some(b) => {
                self.last_backup = Some(b);
                cx.toast_action(text, texts::restore(), TAG_RESTORE, super::TOAST_AT);
            }
            None => toast(cx, text),
        }
    }

    fn dlg_ok(&mut self, cx: &mut Cx) {
        let Some(d) = self.dlg.take() else { return };
        let (reg, key) = (self.reg.clone(), self.key.clone());
        let done: Result<(), Refused> = match &d {
            Dlg::Edit { v, ed } => {
                let data = match ed {
                    Editor::Text(tf) => Ok(model::sz_bytes(&tf.text)),
                    Editor::Number { tf, hex, bits } => model::parse_num(&tf.text, *hex, *bits).map(|n| model::num_bytes(n, *bits)),
                    // an empty string would end the list early: empty rows are left out
                    Editor::Multi(rows) => Ok(model::multi_bytes(&rows.iter().map(|t| t.text.clone()).filter(|s| !s.is_empty()).collect::<Vec<_>>())),
                    Editor::Bytes(h) => Ok(h.bytes.clone()),
                };
                let Ok(data) = data else {
                    self.dlg = Some(d); // the error is on the screen already
                    return;
                };
                let nv = Value::new(&v.name, v.kind, data);
                ops::save_value(&*reg, &key, &nv).map(|()| {
                    toast(cx, texts::saved());
                    self.sel = Some(nv.name.clone());
                })
            }
            Dlg::Name { target, new, kind, from, tf, .. } => {
                self.dlg = Some(Dlg::Name { target: *target, new: *new, kind: *kind, from: from.clone(), tf: tf_of(&tf.text), err: None });
                self.check_name();
                if matches!(&self.dlg, Some(Dlg::Name { err: Some(_), .. })) {
                    return;
                }
                self.dlg = None;
                let name = tf.text.clone();
                match (target, new) {
                    (_, false) if name == *from => Ok(()),
                    (Target::Key, true) => ops::create_key(&*reg, &key, &name).map(|p| {
                        self.reread(&key);
                        self.go(&p, None);
                    }),
                    (Target::Val, true) => {
                        let k = kind.unwrap_or(REG_SZ);
                        ops::create_value(&*reg, &key, &Value::new(&name, k, empty_data(k))).map(|()| self.sel = Some(name.clone()))
                    }
                    (Target::Key, false) => ops::rename_key(&*reg, &self.bk, &key, &name).map(|(p, b)| {
                        self.reread(parent(&key));
                        self.go(&p, None);
                        self.after_write(cx, texts::key_renamed(), Some(b));
                    }),
                    (Target::Val, false) => ops::rename_value(&*reg, &self.bk, &key, from, &name).map(|b| {
                        self.sel = Some(name.clone());
                        self.after_write(cx, texts::value_renamed(), Some(b));
                    }),
                }
            }
            Dlg::DelVal(n) => ops::delete_value(&*reg, &self.bk, &key, n).map(|b| {
                self.sel = None;
                self.after_write(cx, texts::value_deleted(), Some(b));
            }),
            Dlg::DelKey => ops::delete_key(&*reg, &self.bk, &key).map(|b| {
                let up = parent(&key).to_string();
                self.reread(&up);
                self.go(&up, None);
                self.after_write(cx, texts::key_deleted(), Some(b));
            }),
            Dlg::Import { ops, .. } => ops::import(&*reg, &self.bk, ops, "import").map(|(s, _)| {
                self.refresh();
                toast(cx, texts::imported(s.keys, s.values));
            }),
            Dlg::ExportOverwrite { key, file, target } => {
                self.write_export(key, file, *target, cx);
                Ok(())
            }
            Dlg::Elevation => {
                self.close_dlg(cx);
                self.request_elevation(cx);
                return;
            }
            Dlg::Protected | Dlg::ImportBad { .. } | Dlg::Perms(_) | Dlg::Backups => Ok(()),
        };
        if self.dlg.is_none() {
            self.close_dlg(cx);
        }
        self.read_vals_keep();
        if let Err(r) = done {
            self.refused(&r, cx);
        }
    }

    pub(super) fn dlg_click(&mut self, id: Id, cx: &mut Cx) {
        match id {
            ID_OK => self.dlg_ok(cx),
            ID_CANCEL => self.close_dlg(cx),
            103 | 104 => {
                if let Some(Dlg::Edit { ed: Editor::Number { tf, hex, bits }, .. }) = &mut self.dlg {
                    let want = id == ID_SEG;
                    if want != *hex {
                        if let Ok(n) = model::parse_num(&tf.text, *hex, *bits) {
                            tf.set_text(&if want { format!("{n:x}") } else { n.to_string() });
                        }
                        *hex = want;
                    }
                }
                cx.focus(ID_FIELD);
            }
            ID_ADD => {
                if let Some(Dlg::Edit { ed: Editor::Multi(rows), .. }) = &mut self.dlg {
                    rows.push(TextField::new());
                    let n = rows.len();
                    self.dlg_scroll.scroll_to(n as f32 * 38.0, now_ms());
                    cx.focus(ID_MROW + 2 * (n as Id - 1));
                }
            }
            id if (ID_MROW..ID_CELL).contains(&id) && (id - ID_MROW) % 2 == 1 => {
                if let Some(Dlg::Edit { ed: Editor::Multi(rows), .. }) = &mut self.dlg {
                    let i = ((id - ID_MROW) / 2) as usize;
                    if i < rows.len() {
                        rows.remove(i);
                    }
                    if rows.is_empty() {
                        rows.push(TextField::new());
                    }
                }
            }
            id if (ID_CELL..ID_RESTORE).contains(&id) => {
                if let Some(Dlg::Edit { ed: Editor::Bytes(h), .. }) = &mut self.dlg {
                    (h.cur, h.hi) = (((id - ID_CELL) as usize).min(h.bytes.len()), None);
                }
                cx.focus(ID_GRID);
            }
            id if id >= ID_RESTORE => {
                if let Some(b) = self.backups().get((id - ID_RESTORE) as usize) {
                    let f = b.file.clone();
                    self.restore(&f, cx);
                }
            }
            _ => {}
        }
    }

    pub(super) fn dlg_key(&mut self, vk: u32, mods: Mods, cx: &mut Cx) -> bool {
        let focus = cx.focus;
        if vk == 0x1B {
            self.close_dlg(cx);
            return true;
        }
        if focus == Some(ID_GRID)
            && let Some(Dlg::Edit { ed: Editor::Bytes(h), .. }) = &mut self.dlg
        {
            if vk == 0x0D {
                self.dlg_ok(cx);
                return true;
            }
            return h.key(vk, None);
        }
        if let Some(id) = focus
            && let Some(d) = &mut self.dlg
            && let Some(tf) = d.field_mut(id)
        {
            let before = tf.text.clone();
            let ev = field::key(tf, cx, vk, mods, now_ms());
            let changed = tf.text != before;
            match ev {
                Ev::Enter => self.dlg_ok(cx),
                Ev::Esc => self.close_dlg(cx),
                _ if changed => self.check_name_if_name(),
                Ev::Ignored => return false,
                _ => {}
            }
            return true;
        }
        // New overwrite and elevation questions require an explicitly focused
        // button; a lost focus must not turn Enter into consent.
        if vk == 0x0D && focus.is_none() && !matches!(self.dlg, Some(Dlg::ExportOverwrite { .. } | Dlg::Elevation)) {
            self.dlg_ok(cx);
            return true;
        }
        false
    }

    pub(super) fn dlg_text(&mut self, s: &str, cx: &mut Cx) {
        let focus = cx.focus;
        if focus == Some(ID_GRID) {
            if let Some(Dlg::Edit { ed: Editor::Bytes(h), .. }) = &mut self.dlg {
                for d in s.chars().filter_map(model::hex_digit) {
                    h.key(0, Some(d));
                }
            }
            return;
        }
        if let Some(id) = focus
            && let Some(tf) = self.dlg.as_mut().and_then(|d| d.field_mut(id))
        {
            field::text(tf, s, now_ms());
            self.check_name_if_name();
        }
    }

    fn check_name_if_name(&mut self) {
        if matches!(self.dlg, Some(Dlg::Name { .. })) {
            self.check_name();
        }
    }

    /// The values are read again after a write, and the chosen one stays chosen.
    fn read_vals_keep(&mut self) {
        let sel = self.sel.clone();
        self.read_vals();
        self.sel = sel;
    }
}
