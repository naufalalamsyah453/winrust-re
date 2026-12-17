//! How the window is drawn: the caption, the categories on the left, the search and the list in the middle, the status bar. Sizes
//! are the design's (DeviceManager.dc.html), DIPs from the window's top left corner; the middle takes what the two sides leave.
use winrust_common::style;
use winrust_ui::frame::{Hot, WIN_CLOSE, WIN_MAX, WIN_MIN};
use winrust_ui::gfx::{Align, Font, Rgba};
use winrust_ui::widgets::field::FieldStyle;
use winrust_ui::widgets::look::{BODY, DANGER, T1, T2, T3, accent};

use super::*;

pub(super) const WIN: Rgba = Rgba::pair(0x1b1c22, 0xfbfbfc);
pub(super) const BAR: Rgba = Rgba::pair(0x141519, 0xeef0f3);
pub(super) const WELL: Rgba = Rgba::pair(0x16171c, 0xf1f2f5);
pub(super) const OK: Rgba = Rgba::pair(0x4cc38a, 0x16a34a);
pub(super) const WARN: Rgba = Rgba::pair(0xf0b35a, 0xb45309);
const TEAL: Rgba = Rgba::new(0x4f as f32 / 255.0, 0xb3 as f32 / 255.0, 0xa5 as f32 / 255.0, 1.0);
const TEAL_INK: Rgba = Rgba::new(0x05 as f32 / 255.0, 0x26 as f32 / 255.0, 0x22 as f32 / 255.0, 1.0);

pub(super) const HEAD: f32 = 44.0;
pub(super) const STATUS: f32 = 28.0;
pub(super) const NAV_W: f32 = 244.0;
pub(super) const SIDE_W: f32 = 372.0;
const TOOL_H: f32 = 52.0;
const NAV_ROW: f32 = 34.0;
const ROW: f32 = 56.0;
/// The list's heading, a class's heading.
const LIST_HEAD: f32 = 40.0;
const GROUP_HEAD: f32 = 31.0;

pub(super) const D_WARN: &str = "M12 8.5v5M12 16.5h.01M10.3 3.9L2.5 17.5a2 2 0 0 0 1.7 3h15.6a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0z";
pub(super) const D_OFF: &str = "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM5.6 5.6l12.8 12.8";
pub(super) const D_OK: &str = "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM8 12.5l2.8 2.8L16 9.5";
pub(super) const D_DOTS: &str = "M5.5 12h.01M12 12h.01M18.5 12h.01";
const D_ALL: &str = "M4 6h16M4 12h16M4 18h16";
const D_SEARCH: &str = "M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14zM20 20l-4-4";
const D_SCAN: &str = "M20 12a8 8 0 1 1-2.6-5.9M20 4.5V9h-4.5";
const D_SHIELD: &str = "M12 3l7 3v5.5c0 4.2-2.9 7.6-7 9-4.1-1.4-7-4.8-7-9V6z";
const D_MIN: &str = "M6 12h12";
const D_MAX: &str = "M6 6h12v12H6z";
const D_RESTORE: &str = "M8 8h8v8H8z";
const D_CLOSE: &str = "M6 6l12 12M18 6L6 18";

const D_AUDIO: &str = "M4 9.5v5h3.5L12 18V6L7.5 9.5zM15.5 9.5a3.5 3.5 0 0 1 0 5";
const D_BT: &str = "M7 8l10 8-5 4V4l5 4-10 8";
const D_CAM: &str = "M4 7h3l1.5-2h7L17 7h3v12H4zM12 16a3 3 0 1 0 0-6 3 3 0 0 0 0 6z";
pub(super) const D_SCREEN: &str = "M4 5h16v11H4zM9 20h6M12 16v4";
const D_DISK: &str = "M4 6h16v12H4zM4 14h16M16.5 16.5h.01";
const D_KBD: &str = "M3 7h18v10H3zM7 10.5h.01M11 10.5h.01M15 10.5h.01M8 14h8";
const D_MOUSE: &str = "M12 3a5 5 0 0 1 5 5v8a5 5 0 0 1-10 0V8a5 5 0 0 1 5-5zM12 7v3";
const D_NET: &str = "M5 12.5a10 10 0 0 1 14 0M8 15.5a6 6 0 0 1 8 0M12 19h.01";
const D_OTHER: &str = "M9.5 9a2.5 2.5 0 1 1 3.5 2.3c-.7.4-1 1-1 1.7M12 17h.01M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18z";
pub(super) const D_CHIP: &str = "M8 8h8v8H8zM10 4v4M14 4v4M10 16v4M14 16v4M4 10h4M4 14h4M16 10h4M16 14h4";
const D_USB: &str = "M12 21V7M12 7l-3 3M12 7l3 3M8 13v3l4 2M16 11v3l-4 2";
const D_BATTERY: &str = "M3 8h15v8H3zM21 11v2";
const D_PRINTER: &str = "M7 9V4h10v5M6 17H4V9h16v8h-2M7 14h10v6H7z";
const D_BOX: &str = "M12 3l8 4.5v9L12 21l-8-4.5v-9zM12 12l8-4.5M12 12v9M12 12L4 7.5";

/// The icon of a class and its hue (`CL` and `HUE` of the design; the classes it did not draw have hues of their own).
pub(super) fn look(k: Kind) -> (&'static str, f32) {
    match k {
        Kind::Audio => (D_AUDIO, 305.0),
        Kind::Bluetooth => (D_BT, 255.0),
        Kind::Camera => (D_CAM, 25.0),
        Kind::Display => (D_SCREEN, 155.0),
        Kind::Monitor => (D_SCREEN, 175.0),
        Kind::Disk => (D_DISK, 205.0),
        Kind::Keyboard => (D_KBD, 280.0),
        Kind::Mouse => (D_MOUSE, 340.0),
        Kind::Net => (D_NET, 235.0),
        Kind::Other => (D_OTHER, 70.0),
        Kind::Cpu => (D_CHIP, 120.0),
        Kind::System => (D_CHIP, 220.0),
        Kind::Usb => (D_USB, 185.0),
        Kind::Battery => (D_BATTERY, 100.0),
        Kind::Printer => (D_PRINTER, 260.0),
        Kind::Generic => (D_BOX, 250.0),
    }
}

/// CSS `oklch(l c h / a)` in sRGB.
fn oklch(l: f32, c: f32, h: f32, a: f32) -> Rgba {
    let (s, co) = h.to_radians().sin_cos();
    let (aa, bb) = (c * co, c * s);
    let l_ = (l + 0.396_337_8 * aa + 0.215_803_76 * bb).powi(3);
    let m_ = (l - 0.105_561_346 * aa - 0.063_854_17 * bb).powi(3);
    let s_ = (l - 0.089_484_18 * aa - 1.291_485_5 * bb).powi(3);
    let gamma = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        if x <= 0.003_130_8 { 12.92 * x } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 }
    };
    Rgba::new(
        gamma(4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_),
        gamma(-1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_38 * s_),
        gamma(-0.004_196_086_3 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_),
        a,
    )
}

/// `.ti`: a class's tile, its icon in the class's hue on a tint of it.
pub(super) fn tile(c: &mut Canvas<'_>, r: Rect, radius: f32, (d, h): (&'static str, f32), size: f32, stroke: f32) {
    let (ink, plate) = if style::light() { (oklch(0.48, 0.13, h, 1.0), oklch(0.6, 0.14, h, 0.13)) } else { (oklch(0.8, 0.1, h, 1.0), oklch(0.7, 0.13, h, 0.2)) };
    c.fill(r, radius, plate);
    c.icon(d, (r.cx(), r.cy()), size, stroke, ink, 0.0);
}

/// `.ni`: a class's icon in the list of categories.
fn hue_ink(h: f32) -> Rgba {
    if style::light() { oklch(0.5, 0.12, h, 1.0) } else { oklch(0.78, 0.09, h, 1.0) }
}

/// `:focus-visible` of a button: 2 px, 1 px away.
pub(super) fn ring(c: &mut Canvas<'_>, r: Rect, radius: f32, hot: Hot) {
    if hot.focus {
        c.ring(r.inset(-3.0), radius + 3.0, 2.0, winrust_ui::widgets::look::focus_ring().fade(0.9));
    }
}

/// `:focus-visible` of a row: an accent line inside it.
fn inner_ring(c: &mut Canvas<'_>, r: Rect, radius: f32, hot: Hot) {
    if hot.focus {
        c.ring(r.inset(0.75), radius - 0.75, 1.5, accent());
    }
}

/// Text centred in `r` from its top, wrapped at spaces (or anywhere, for a language without them), `line` DIPs a line.
pub(super) fn centred(c: &mut Canvas<'_>, s: &str, r: Rect, font: Font, ink: Rgba, line: f32) -> f32 {
    let spaced = s.contains(' ');
    let words: Vec<String> = if spaced { s.split(' ').map(String::from).collect() } else { s.chars().map(String::from).collect() };
    let mut lines: Vec<String> = Vec::new();
    for w in words {
        let joined = match lines.last() {
            Some(l) if spaced => format!("{l} {w}"),
            Some(l) => format!("{l}{w}"),
            None => w.clone(),
        };
        match lines.last_mut() {
            Some(l) if c.measure(&joined, font) <= r.w => *l = joined,
            _ => lines.push(w),
        }
    }
    for (i, l) in lines.iter().enumerate() {
        c.text(l, Rect::new(r.x, r.y + line * i as f32, r.w, line), font, ink, Align::Center);
    }
    line * lines.len() as f32
}

/// The row's second line (`rowOf(..).sub`): the trouble, or the maker.
fn row_sub(d: &Dev) -> String {
    match d.st {
        St::Problem => texts::state_coded(d.st, d.code),
        St::NoDriver | St::Off | St::Gone => texts::state(d.st, d.code).into(),
        St::Ok => d.mfr.replace(['(', ')'], ""),
    }
}

impl View {
    pub(super) fn paint(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
        let (w, h) = f.size;
        c.fill(Rect::new(0.0, 0.0, w, h), 0.0, WIN);
        let vis = self.visible();
        // the categories and the status bar count the machine, not the search
        let all = model::visible(&self.devs, self.show_gone, "");
        let cur = self.current();
        let body = h - HEAD - STATUS;
        self.nav(c, f, &all, Rect::new(0.0, HEAD, NAV_W, body));
        self.middle(c, f, &vis, Rect::new(NAV_W, HEAD, w - NAV_W - SIDE_W, body));
        self.side(c, f, cur, Rect::new(w - SIDE_W, HEAD, SIDE_W, body));
        self.status(c, &all, Rect::new(0.0, h - STATUS, w, STATUS));
        self.caption(c, f, w);
        if self.opening.is_some() {
            f.item(ID_DEMO, Rect::new(w / 2.0, h - 2.0, 1.0, 1.0));
        }
    }

    fn caption(&self, c: &mut Canvas<'_>, f: &mut Frame<'_>, w: f32) {
        c.fill(Rect::new(0.0, 0.0, w, HEAD), 0.0, BAR);
        let t = Rect::new(12.0, 12.0, 20.0, 20.0);
        c.fill(t, 6.0, TEAL);
        c.icon(D_CHIP, (t.cx(), t.cy()), 12.0, 2.4, TEAL_INK, 0.0);
        let bx = if !winrust_common::style::ROUND_CAPTION.get() {
            winrust_ui::widgets::caption::win11_buttons(c, f, Rect::new(0.0, 0.0, w, HEAD), &winrust_ui::widgets::caption::THREE_BUTTONS)
        } else {
        let bx = w - 8.0 - 3.0 * 28.0 - 2.0 * 8.0;
        let max = f.maximized();
        let btns = [(WIN_MIN, D_MIN, texts::minimize()), (WIN_MAX, if max { D_RESTORE } else { D_MAX }, if max { texts::restore() } else { texts::maximize() }), (WIN_CLOSE, D_CLOSE, texts::close())];
        for (i, (id, d, tip)) in btns.into_iter().enumerate() {
            let b = Rect::new(bx + 36.0 * i as f32, 8.0, 28.0, 28.0);
            let hot = f.item(id, b);
            f.hand();
            f.tip(tip);
            let plate = Rgba::white(0.07 + 0.07 * hot.hover);
            let (plate, ink) = if id == WIN_CLOSE { (plate.mix(DANGER, hot.hover), T2.mix(Rgba::pure_white(1.0), hot.hover)) } else { (plate, T2.mix(T1, hot.hover)) };
            c.transformed(b.cx(), b.cy(), 1.0 - 0.08 * hot.press, 0.0, 0.0, |c| {
                c.fill(b, 14.0, plate);
                c.icon(d, (b.cx(), b.cy()), 12.0, 2.2, ink, 0.0);
            });
            ring(c, b, 14.0, hot);
        }
            bx
        };
        let mut right = bx - 8.0;
        if !self.admin {
            let font = Font::new(12.0, 400);
            let label = texts::run_as_admin();
            let bw = 10.0 + 13.0 + 6.0 + c.measure(label, font).ceil() + 10.0;
            let b = Rect::new(right - bw, 8.0, bw, 28.0);
            let hot = f.focusable(ID_ADMIN, b);
            f.hand();
            f.tip(texts::admin_tip());
            c.fill(b, 8.0, Rgba::white(0.07 + 0.05 * hot.hover));
            let ink = T2.mix(T1, hot.hover);
            c.icon(D_SHIELD, (b.x + 16.5, b.cy()), 13.0, 2.0, ink, 0.0);
            c.text(label, Rect::new(b.x + 29.0, b.y, bw - 29.0, b.h), font, ink, Align::Start);
            ring(c, b, 8.0, hot);
            right = b.x - 8.0;
        }
        c.text_fit(texts::app(), Rect::new(40.0, 0.0, (right - 40.0).max(0.0), HEAD), Font::new(13.0, 500), T1, Align::Start);
    }

    /// The left column: the computer, "Needs attention", "All devices" and the classes.
    #[allow(clippy::type_complexity)]
    fn nav(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, vis: &[usize], r: Rect) {
        c.fill(r, 0.0, WELL);
        c.fill(Rect::new(r.x + r.w - 1.0, r.y, 1.0, r.h), 0.0, Rgba::white(0.07));
        let devs = &self.devs;
        let bad = vis.iter().filter(|&&i| devs[i].st.bad()).count();
        let shown = model::shown(&self.pick.cat, devs, vis);
        let searching = self.searching();
        // (category, label, icon, ink of the icon, count, a problem in it)
        let mut rows: Vec<(Cat, String, &'static str, Option<Rgba>, usize, bool)> = Vec::new();
        if bad > 0 {
            rows.push((Cat::Attention, texts::attention().into(), D_WARN, Some(WARN), bad, false));
        }
        rows.push((Cat::All, texts::all().into(), D_ALL, None, vis.len(), false));
        let classes = model::groups(devs, vis);
        for g in &classes {
            let of: Vec<usize> = vis.iter().copied().filter(|&i| &devs[i].group == g).collect();
            let (d, h) = look(model::kind(&devs[of[0]].class));
            rows.push((Cat::Group(g.clone()), g.clone(), d, Some(hue_ink(h)), of.len(), of.iter().any(|&i| devs[i].st.bad())));
        }
        self.navs = rows.iter().map(|x| x.0.clone()).collect();
        let first_class = rows.len() - classes.len();
        let content = 12.0 + 56.0 + NAV_ROW * rows.len() as f32 + 32.0 + 12.0;
        let sub = if bad > 0 { format!("{} · {}", texts::devices(vis.len()), texts::problems(bad)) } else { texts::devices(vis.len()) };
        let machine = self.machine.clone();
        let mut s = std::mem::take(&mut self.nav_s);
        scroll::scroll(c, f, ID_NAV_AREA, r, &mut s, content, |c, f, v| {
            let t = Rect::new(r.x + 16.0, v.at(16.0), 36.0, 36.0);
            tile(c, t, 10.0, (D_SCREEN, 230.0), 18.0, 1.8);
            let tx = t.x + 46.0;
            c.text_fit(&machine, Rect::new(tx, t.y + 1.0, r.w - 8.0 - tx, 17.0), Font::new(13.0, 600), T1, Align::Start);
            c.text_fit(&sub, Rect::new(tx, t.y + 19.0, r.w - 8.0 - tx, 16.0), Font::new(12.0, 400), T3, Align::Start);
            let mut y = 12.0 + 56.0;
            for (i, (cat, label, d, ink, n, flag)) in rows.iter().enumerate() {
                if i == first_class {
                    c.text(texts::categories(), Rect::new(r.x + 16.0, v.at(y + 12.0), r.w - 32.0, 16.0), Font::new(12.0, 400), T3, Align::Start);
                    y += 32.0;
                }
                let b = Rect::new(r.x + 8.0, v.at(y), r.w - 16.0, NAV_ROW);
                y += NAV_ROW;
                let hot = f.focusable(ID_NAV + i as Id, b);
                f.hand();
                let on = !searching && *cat == shown;
                c.fill(b, 8.0, Rgba::white(if on { 0.1 } else { 0.06 * hot.hover }));
                if on {
                    c.fill(Rect::new(r.x, b.y + 9.0, 3.0, 16.0), 1.5, accent());
                }
                let text = if on { T1 } else { T2.mix(T1, hot.hover) };
                c.icon(d, (b.x + 16.0, b.cy()), 16.0, 1.8, ink.unwrap_or(text), 0.0);
                let count = n.to_string();
                let small = Font::new(12.0, 400).tabular();
                let cw = c.measure(&count, small).ceil().max(16.0);
                let cx0 = b.x + b.w - 8.0 - cw;
                c.text(&count, Rect::new(cx0, b.y, cw, b.h), small, T3, Align::End);
                let mut end = cx0 - 8.0;
                if *flag {
                    c.circle(end - 3.0, b.cy(), 3.0, WARN);
                    end -= 14.0;
                }
                c.text_fit(label, Rect::new(b.x + 32.0, b.y, (end - b.x - 32.0).max(0.0), b.h), BODY, text, Align::Start);
                inner_ring(c, b, 8.0, hot);
            }
        });
        self.nav_s = s;
    }

    /// The search, the two tools, and the list of the category (or of the search).
    fn middle(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, vis: &[usize], r: Rect) {
        // the bar: the field takes what the two buttons leave
        let fr = Rect::new(r.x + 12.0, r.y + 10.0, r.w - 12.0 - 8.0 - 2.0 * 36.0, 32.0);
        let focused = f.focused(ID_SEARCH);
        c.fill(fr, 8.0, Rgba::white(0.06));
        c.ring(fr, 8.0, 1.0, if focused { accent() } else { Rgba::white(0.08) });
        let style = FieldStyle { font: BODY, icon: Some(D_SEARCH), clear: true, bare: true, radius: 8.0, pad: 8.0 };
        field::field_with(c, f, ID_SEARCH, fr, &mut self.q, texts::find(), &style);
        let scan = Rect::new(fr.x + fr.w + 4.0, fr.y, 32.0, 32.0);
        self.view_r = Rect::new(scan.x + 36.0, fr.y, 32.0, 32.0);
        let turn = if self.scanning {
            f.due(f.now + 16);
            (f.now % 900) as f32 / 900.0 * 360.0
        } else {
            0.0
        };
        let scan_tip = format!("{} (F5)", texts::scan());
        for (id, b, d, tip) in [(ID_SCAN, scan, D_SCAN, scan_tip), (ID_VIEW, self.view_r, D_DOTS, texts::view().to_string())] {
            let hot = f.focusable(id, b);
            f.hand();
            f.tip(tip);
            c.fill(b, 8.0, Rgba::white(0.08 * hot.hover));
            let (size, stroke, angle) = if id == ID_SCAN { (15.0, 2.0, turn) } else { (16.0, 3.4, 0.0) };
            c.icon(d, (b.cx(), b.cy()), size, stroke, T2.mix(T1, hot.hover), angle);
            ring(c, b, 8.0, hot);
        }

        // the list
        let lr = Rect::new(r.x, r.y + TOOL_H, r.w, r.h - TOOL_H);
        let devs = &self.devs;
        let searching = self.searching();
        let shown = model::shown(&self.pick.cat, devs, vis);
        let sections = model::listing(devs, vis, &self.pick.cat, searching);
        let n: usize = sections.iter().map(|s| s.1.len()).sum();
        let title = if searching {
            texts::search_results().to_string()
        } else {
            match &shown {
                Cat::Attention => texts::attention().into(),
                Cat::All => texts::all().into(),
                Cat::Group(g) => g.clone(),
            }
        };
        let note = match &shown {
            Cat::Group(_) if !searching => {
                let it = &sections[0].1;
                if it.iter().any(|&i| devs[i].st.bad()) {
                    texts::has_problems()
                } else if it.iter().all(|&i| devs[i].st == St::Ok) {
                    texts::all_working()
                } else {
                    ""
                }
            }
            _ => "",
        };
        let heads = sections.iter().filter(|s| !s.0.is_empty()).count();
        let content = LIST_HEAD + GROUP_HEAD * heads as f32 + ROW * n as f32 + 8.0;
        let content = if n == 0 { LIST_HEAD + 72.0 + 60.0 } else { content };
        let sel = self.pick.sel.clone();
        let (mut flat, mut tops, mut titles) = (Vec::new(), Vec::new(), Vec::new());
        let loaded = self.loaded;
        let mut s = std::mem::take(&mut self.list_s);
        scroll::scroll(c, f, ID_LIST_AREA, lr, &mut s, content, |c, f, v| {
            let (x0, w) = (lr.x + 8.0, lr.w - 16.0);
            let tf = Font::new(17.0, 600);
            let y = v.at(8.0);
            let tw = c.measure(&title, tf).ceil().min(w - 24.0);
            c.text_fit(&title, Rect::new(x0 + 12.0, y, tw, 22.0), tf, T1, Align::Start);
            let small = Font::new(12.5, 400).tabular();
            if loaded {
                c.text(&n.to_string(), Rect::new(x0 + 12.0 + tw + 8.0, y + 2.0, 60.0, 22.0), small, T3, Align::Start);
            }
            c.text(note, Rect::new(x0, y + 2.0, w - 12.0, 22.0), small, T3, Align::End);
            let mut y = LIST_HEAD;
            for (title, items) in &sections {
                if !title.is_empty() {
                    let b = Rect::new(x0, v.at(y), w, GROUP_HEAD);
                    let hot = f.item(ID_HEAD + titles.len() as Id, b);
                    f.hand();
                    c.text_fit(title, Rect::new(b.x + 12.0, b.y + 12.0, b.w - 24.0, 15.0), Font::new(12.0, 400), T3.mix(T2, hot.hover), Align::Start);
                    titles.push(title.clone());
                    y += GROUP_HEAD;
                }
                for &i in items {
                    let b = Rect::new(x0, v.at(y), w, ROW);
                    let id = ID_ROW + flat.len() as Id;
                    flat.push(i);
                    tops.push(y);
                    y += ROW;
                    if b.y + b.h < lr.y || b.y > lr.y + lr.h {
                        continue;
                    }
                    let d = &devs[i];
                    let on = sel.as_ref() == Some(&d.id);
                    let hot = if on { f.focusable(id, b) } else { f.item(id, b) };
                    f.hand();
                    c.fill(b, 8.0, if on { accent().alpha(0.16) } else { Rgba::white(0.05 * hot.hover) });
                    tile(c, Rect::new(b.x + 10.0, b.cy() - 18.0, 36.0, 36.0), 10.0, look(model::kind(&d.class)), 18.0, 1.8);
                    let tx = b.x + 58.0;
                    let room = b.x + b.w - 12.0 - 8.0 - 12.0 - tx;
                    let gone = d.st == St::Gone;
                    c.text_fit(&d.name, Rect::new(tx, b.cy() - 17.0, room, 17.0), Font::new(13.0, 500), if gone { T3 } else { T1 }, Align::Start);
                    c.text_fit(&row_sub(d), Rect::new(tx, b.cy() + 2.0, room, 16.0), Font::new(12.5, 400), if d.st.bad() { WARN } else { T3 }, Align::Start);
                    let dot = if d.st.bad() { WARN } else if d.st == St::Ok { OK } else { Rgba::white(0.25) };
                    c.circle(b.x + b.w - 12.0 - 4.0, b.cy(), 4.0, dot);
                    inner_ring(c, b, 8.0, hot);
                }
            }
            if n == 0 && loaded {
                let t = Rect::new(x0 + 24.0, v.at(LIST_HEAD + 72.0), w - 48.0, 20.0);
                c.text(texts::nothing(), t, Font::new(13.0, 500), T2, Align::Center);
                centred(c, texts::nothing_hint(), Rect::new(t.x, t.y + 28.0, t.w, 20.0), BODY, T3, 20.0);
            }
        });
        self.list_s = s;
        (self.flat, self.row_top, self.heads) = (flat, tops, titles);
    }

    fn status(&self, c: &mut Canvas<'_>, vis: &[usize], r: Rect) {
        c.fill(r, 0.0, BAR);
        let bad = vis.iter().filter(|&&i| self.devs[i].st.bad()).count();
        let text = if self.scanning {
            texts::scanning().to_string()
        } else if !self.loaded {
            texts::reading().to_string()
        } else if bad > 0 {
            format!("{} · {}", texts::devices(vis.len()), texts::with_problems(bad))
        } else {
            texts::devices(vis.len())
        };
        c.text_fit(&text, Rect::new(r.x + 16.0, r.y, r.w - 32.0, r.h), Font::new(12.0, 400).tabular(), T2, Align::Start);
    }
}
