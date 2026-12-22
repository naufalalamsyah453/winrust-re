//! The Font viewer: every installed family, set in itself at several sizes. It only reads; no font is installed or removed here.
use winrust_ui::{core::App, frame::{Button, Cx, Frame, Id, Mods}, gfx::{family_name, Align, Canvas, Font, Rect},
    widgets::{caption, look, button::{button, Kind}}, window::{Options, quit, run as run_window}};

const ROWS: usize = 16;
const ROW_FIRST: Id = 100;
const SMALLER: Id = 1;
const LARGER: Id = 2;
const BOLD: Id = 3;
const COPY: Id = 4;
const PREV: Id = 5;
const NEXT: Id = 6;
const SAMPLE: &str = "The quick brown fox jumps over the lazy dog. 0123456789";

/// The installed families, sorted, without the vertical variants GDI lists with a leading `@`.
fn installed() -> Vec<String> {
    use windows_sys::Win32::Graphics::Gdi::{EnumFontFamiliesExW, GetDC, ReleaseDC, DEFAULT_CHARSET, LOGFONTW};
    unsafe extern "system" fn each(lf: *const LOGFONTW, _: *const windows_sys::Win32::Graphics::Gdi::TEXTMETRICW, _: u32, out: isize) -> i32 {
        // SAFETY: GDI passes a live LOGFONTW; `out` is the `Vec` below, alive for the whole enumeration.
        let (lf, out) = unsafe { (&*lf, &mut *(out as *mut Vec<String>)) };
        let end = lf.lfFaceName.iter().position(|&c| c == 0).unwrap_or(lf.lfFaceName.len());
        out.push(String::from_utf16_lossy(&lf.lfFaceName[..end]));
        1
    }
    let mut out: Vec<String> = Vec::new();
    // SAFETY: a screen DC for the enumeration only; the callback gets the vector's address and nothing else holds it.
    unsafe {
        let dc = GetDC(std::ptr::null_mut());
        let mut lf: LOGFONTW = std::mem::zeroed();
        lf.lfCharSet = DEFAULT_CHARSET;
        EnumFontFamiliesExW(dc, &lf, Some(each), std::ptr::addr_of_mut!(out) as isize, 0);
        ReleaseDC(std::ptr::null_mut(), dc);
    }
    tidy(out)
}

/// Sorted without case, no duplicates, no `@` variants and no blanks.
fn tidy(mut names: Vec<String>) -> Vec<String> {
    names.retain(|n| !n.is_empty() && !n.starts_with('@'));
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    names
}

struct Fonts {
    all: Vec<String>,
    query: String,
    sel: usize,
    page: usize,
    size: f32,
    bold: bool,
}

impl Fonts {
    fn new(all: Vec<String>) -> Self { Self { all, query: String::new(), sel: 0, page: 0, size: 28.0, bold: false } }
    fn shown(&self) -> Vec<&str> {
        let q = self.query.to_lowercase();
        self.all.iter().map(String::as_str).filter(|n| q.is_empty() || n.to_lowercase().contains(&q)).collect()
    }
    fn pages(&self) -> usize { self.shown().len().div_ceil(ROWS).max(1) }
    fn select(&mut self, i: usize) {
        let n = self.shown().len();
        self.sel = i.min(n.saturating_sub(1));
        self.page = self.sel / ROWS;
    }
    fn go(&mut self, next: bool) {
        let n = self.shown().len();
        if n == 0 { return }
        self.select(if next { self.sel + 1 } else { self.sel.saturating_sub(1) });
    }
    fn page_by(&mut self, next: bool) {
        self.page = if next { (self.page + 1).min(self.pages() - 1) } else { self.page.saturating_sub(1) };
        self.sel = (self.page * ROWS).min(self.shown().len().saturating_sub(1));
    }
    fn current(&self) -> Option<String> { self.shown().get(self.sel).map(|s| (*s).to_owned()) }
}

impl App for Fonts {
    fn title(&self) -> String { "WinRust Font viewer".into() }
    fn caption_height(&self) -> f32 { 38.0 }
    fn min_size(&self) -> (f32, f32) { (860.0, 600.0) }
    fn draw(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
        let (w, h) = f.size;
        c.fill(Rect::new(0.0, 0.0, w, h), 0.0, look::WELL);
        let cap = Rect::new(0.0, 0.0, w, 38.0);
        c.fill(cap, 0.0, look::MENU_SOLID);
        let right = caption::window_buttons(c, f, cap);
        c.text_fit("WinRust Font viewer", Rect::new(16.0, 0.0, right - 30.0, 38.0), look::BODY, look::T1, Align::Start);
        let names = self.shown();
        let list = Rect::new(20.0, 96.0, 300.0, h - 150.0);
        c.fill(Rect::new(20.0, 52.0, 300.0, 34.0), 8.0, look::CARD);
        let q = if self.query.is_empty() { "Type to filter families".to_owned() } else { self.query.clone() };
        c.text_fit(&q, Rect::new(32.0, 52.0, 280.0, 34.0), look::BODY, if self.query.is_empty() { look::T3 } else { look::T1 }, Align::Start);
        c.fill(list, 9.0, look::CARD);
        let rh = list.h / ROWS as f32;
        for (i, name) in names.iter().enumerate().skip(self.page * ROWS).take(ROWS) {
            let r = Rect::new(list.x, list.y + (i - self.page * ROWS) as f32 * rh, list.w, rh);
            let hot = f.focusable(ROW_FIRST + (i - self.page * ROWS) as Id, r);
            f.hand();
            if i == self.sel { c.fill(r, 6.0, look::accent().alpha(0.18)); }
            c.fill(r, 6.0, look::T1.alpha(0.06 * hot.hover));
            c.text_fit(name, Rect::new(r.x + 12.0, r.y, r.w - 24.0, r.h), look::BODY, look::T1, Align::Start);
        }
        let foot = Rect::new(20.0, h - 48.0, 300.0, 32.0);
        button(c, f, PREV, Rect::new(foot.x, foot.y, 36.0, 32.0), "‹", Kind::Quiet);
        button(c, f, NEXT, Rect::new(foot.x + 40.0, foot.y, 36.0, 32.0), "›", Kind::Quiet);
        c.text_fit(&format!("{} of {} · {} families", self.page + 1, self.pages(), names.len()), Rect::new(foot.x + 88.0, foot.y, 212.0, 32.0), look::BODY, look::T2, Align::Start);

        let x = 344.0;
        let pw = w - x - 20.0;
        let Some(name) = names.get(self.sel).map(|s| (*s).to_owned()) else {
            c.text_fit("No family matches.", Rect::new(x, 96.0, pw, 32.0), look::BODY, look::T2, Align::Start);
            return
        };
        let fam = family_name(&name);
        let weight = if self.bold { 700 } else { 400 };
        c.text_fit(&name, Rect::new(x, 52.0, pw - 330.0, 34.0), Font::new(21.0, 600), look::T1, Align::Start);
        button(c, f, SMALLER, Rect::new(w - 330.0, 52.0, 36.0, 32.0), "−", Kind::Quiet);
        c.text_fit(&format!("{} px", self.size as u32), Rect::new(w - 290.0, 52.0, 64.0, 32.0), look::BODY, look::T2, Align::Center);
        button(c, f, LARGER, Rect::new(w - 222.0, 52.0, 36.0, 32.0), "+", Kind::Quiet);
        button(c, f, BOLD, Rect::new(w - 180.0, 52.0, 64.0, 32.0), "Bold", if self.bold { Kind::Accent } else { Kind::Quiet });
        button(c, f, COPY, Rect::new(w - 108.0, 52.0, 88.0, 32.0), "Copy name", Kind::Quiet);
        let card = Rect::new(x, 96.0, pw, h - 150.0);
        c.fill(card, 9.0, look::CARD);
        let mut y = card.y + 14.0;
        c.text_fit(SAMPLE, Rect::new(card.x + 18.0, y, card.w - 36.0, self.size * 1.6), Font::new(self.size, weight).family(fam), look::T1, Align::Start);
        y += self.size * 1.6 + 12.0;
        for s in [12.0, 16.0, 20.0, 32.0, 48.0] {
            if y + s * 1.5 > card.y + card.h { break }
            c.text_fit("Sphinx of black quartz, judge my vow", Rect::new(card.x + 18.0, y, card.w - 36.0, s * 1.5), Font::new(s, weight).family(fam), look::T2, Align::Start);
            y += s * 1.5 + 4.0;
        }
        c.text_fit("ABCDEFGHIJKLMNOPQRSTUVWXYZ  abcdefghijklmnopqrstuvwxyz", Rect::new(card.x + 18.0, card.y + card.h - 44.0, card.w - 36.0, 30.0), Font::new(18.0, weight).family(fam), look::T3, Align::Start);
    }
    fn click(&mut self, id: Id, b: Button, _: f32, _: f32, cx: &mut Cx) {
        if b != Button::Left { return }
        match id {
            SMALLER => self.size = (self.size - 4.0).max(12.0),
            LARGER => self.size = (self.size + 4.0).min(72.0),
            BOLD => self.bold = !self.bold,
            PREV => self.page_by(false),
            NEXT => self.page_by(true),
            COPY => if let Some(n) = self.current() { cx.set_clipboard_text(n); cx.toast("Copied the family name.", None); },
            id if id >= ROW_FIRST => self.select(self.page * ROWS + (id - ROW_FIRST) as usize),
            _ => {}
        }
        cx.invalidate();
    }
    fn text(&mut self, v: &str, cx: &mut Cx) {
        self.query.extend(v.chars().filter(|c| !c.is_control()).take(60usize.saturating_sub(self.query.chars().count())));
        self.select(0);
        cx.invalidate();
    }
    fn key(&mut self, vk: u32, _: Mods, cx: &mut Cx) -> bool {
        match vk {
            8 => { self.query.pop(); self.select(0); }
            27 => { if self.query.is_empty() { cx.close_window(); } else { self.query.clear(); self.select(0); } }
            38 => self.go(false),
            40 => self.go(true),
            33 => self.page_by(false),
            34 => self.page_by(true),
            _ => return false,
        }
        cx.invalidate();
        true
    }
    fn wheel(&mut self, _: Option<Id>, _: f32, dy: f32, _: Mods, cx: &mut Cx) { self.page_by(dy < 0.0); cx.invalidate(); }
}

pub fn run() {
    let code = run_window(Box::new(Fonts::new(installed())), Options { class: "WinRustFonts", size: (1030.0, 700.0), icon: 1, place_file: None });
    quit(code as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn names(v: &[&str]) -> Vec<String> { v.iter().map(|s| (*s).into()).collect() }

    #[test]
    fn the_list_is_sorted_unique_and_without_vertical_variants() {
        let t = tidy(names(&["Verdana", "@MS Gothic", "arial", "Arial", "", "Calibri"]));
        assert_eq!(t, ["arial", "Calibri", "Verdana"]);
    }

    #[test]
    fn filter_and_paging_stay_inside_the_list() {
        let many: Vec<String> = (0..40).map(|i| format!("Font {i:02}")).collect();
        let mut f = Fonts::new(many);
        assert_eq!(f.pages(), 3);
        f.page_by(true);
        assert_eq!(f.sel, ROWS);
        f.page_by(true); f.page_by(true);
        assert_eq!(f.page, 2);
        f.query = "font 3".into();
        f.select(0);
        assert_eq!(f.shown().len(), 10);
        f.go(true);
        f.select(99);
        assert_eq!(f.sel, 9);
        assert_eq!(f.current().as_deref(), Some("Font 39"));
    }

    #[test]
    fn the_preview_font_names_its_family() {
        let n = family_name("Segoe UI");
        assert_eq!(Font::new(20.0, 400).family(n).family, Some("Segoe UI"));
        assert!(std::ptr::eq(n, family_name("Segoe UI")));
    }
}
