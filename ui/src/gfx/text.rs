//! Text: the built-in Inter, DirectWrite formats and the cached layouts of one line, and wrapped text.

use super::*;

/// Horizontal text alignment inside the given rectangle (text is always centred vertically).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
}

/// One text style of the design: size in px, CSS weight, letter spacing in em, CSS `font-variant-numeric: tabular-nums`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Font {
    pub size: f32,
    pub weight: u16,
    pub tracking: f32,
    pub tabular: bool,
    /// An installed family to draw with instead of the built-in Inter (a font preview); see [`family_name`].
    pub family: Option<&'static str>,
}

/// Interns a family name for [`Font::family`]. Each distinct name is kept for the life of the process, which is bounded by the
/// number of installed families.
#[must_use]
pub fn family_name(name: &str) -> &'static str {
    use std::sync::Mutex;
    static NAMES: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut names = NAMES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(n) = names.iter().find(|n| **n == name) {
        return n;
    }
    let n: &'static str = Box::leak(name.to_owned().into_boxed_str());
    names.push(n);
    n
}

impl Font {
    #[must_use]
    pub const fn new(size: f32, weight: u16) -> Self {
        Self { size, weight, tracking: 0.0, tabular: false, family: None }
    }

    /// The same style set in an installed family.
    #[must_use]
    pub const fn family(self, name: &'static str) -> Self {
        Self { family: Some(name), ..self }
    }

    #[must_use]
    pub const fn tracking(self, em: f32) -> Self {
        Self { tracking: em, ..self }
    }

    /// Digits of one width, so a ticking clock does not jitter.
    #[must_use]
    pub const fn tabular(self) -> Self {
        Self { tabular: true, ..self }
    }
}

/// The design's typeface, built in: a Latin + Cyrillic subset of Inter's variable font (SIL OFL 1.1, `fonts/OFL.txt`).
static INTER: &[u8] = include_bytes!("../../fonts/InterVariable.ttf");
const INTER_FAMILY: &str = "Inter Variable";

/// Android's emoji: Noto Color Emoji (SIL OFL 1.1) without the skin-tone variants, 4.4 MB. It is NOT built into this crate: every program
/// of the shell links it, and one copy each made the installer three times as large. The program that draws emoji (the bar's picker)
/// hands it over with [`set_emoji_font`] before its first window; the others draw emoji with the system's own font.
static EMOJI: std::sync::OnceLock<&'static [u8]> = std::sync::OnceLock::new();

/// Gives the font data for text set in [`EMOJI_FAMILY`]; call it once, before the first window is made.
pub fn set_emoji_font(data: &'static [u8]) {
    let _ = EMOJI.set(data);
}
/// The family name of the built-in emoji font.
pub const EMOJI_FAMILY: &str = "Noto Color Emoji";

/// Fallbacks when the system cannot load a variable font from memory (DirectWrite before Windows 10 1709).
const FACES: [&str; 3] = ["Inter", "Segoe UI Variable Text", "Segoe UI"];

impl Gfx {
    /// Width of `s` in DIPs (no frame needed: the bar lays itself out before it paints).
    pub fn measure(&mut self, s: &str, f: Font) -> f32 {
        let Some(lay) = self.layout(s, f, 4096.0, f.size * 2.0, Align::Start, false) else { return 0.0 };
        let mut m = DWRITE_TEXT_METRICS::default();
        // SAFETY: `lay` is live; `m` is a local out-param.
        unsafe { lay.GetMetrics(&mut m).map_or(0.0, |()| m.widthIncludingTrailingWhitespace) }
    }

    /// Keeps a layout in the younger generation; a full one becomes the older.
    fn remember(&mut self, key: LayoutKey, lay: IDWriteTextLayout1) {
        if self.layouts.len() >= self.layout_budget {
            self.layouts_old = std::mem::take(&mut self.layouts);
        }
        self.layouts.insert(key, lay);
    }

    /// The caret position (a UTF-16 index into `s`) nearest to `x` DIPs from the start of the line, as a click puts it: the
    /// edges of clusters, never inside one.
    pub fn text_hit(&mut self, s: &str, f: Font, x: f32) -> usize {
        let Some(lay) = self.layout(s, f, 4096.0, f.size * 2.0, Align::Start, false) else { return 0 };
        let (mut trailing, mut inside) = (windows::core::BOOL(0), windows::core::BOOL(0));
        let mut m = DWRITE_HIT_TEST_METRICS::default();
        // SAFETY: `lay` is live; the out-params are locals.
        unsafe {
            if lay.HitTestPoint(x, f.size, &mut trailing, &mut inside, &mut m).is_err() {
                return 0;
            }
        }
        (m.textPosition + if trailing.as_bool() { m.length } else { 0 }) as usize
    }

    /// Where the caret at the UTF-16 index `idx` of `s` stands: DIPs from the start of the line.
    pub fn text_x(&mut self, s: &str, f: Font, idx: usize) -> f32 {
        let Some(lay) = self.layout(s, f, 4096.0, f.size * 2.0, Align::Start, false) else { return 0.0 };
        let (mut x, mut y) = (0.0, 0.0);
        let mut m = DWRITE_HIT_TEST_METRICS::default();
        // SAFETY: `lay` is live; the out-params are locals.
        unsafe { lay.HitTestTextPosition(idx as u32, false, &mut x, &mut y, &mut m).map_or(0.0, |()| x) }
    }

    /// Lays out one line of text; `None` if the font could not be made.
    pub(super) fn layout(&mut self, s: &str, f: Font, w: f32, h: f32, align: Align, trim: bool) -> Option<IDWriteTextLayout1> {
        let key = (s.to_owned(), f.family, f.size.to_bits(), f.weight, f.tracking.to_bits(), f.tabular, w.to_bits(), h.to_bits(), align as u8, trim);
        if let Some(layout) = self.layouts.get(&key) { return Some(layout.clone()); }
        if let Some(layout) = self.layouts_old.remove(&key) {
            self.remember(key, layout.clone());
            return Some(layout);
        }
        let fmt = self.format(f)?;
        let wide: Vec<u16> = s.encode_utf16().collect();
        // SAFETY: plain DirectWrite layout creation.
        unsafe {
            let lay = self.dwrite.CreateTextLayout(&wide, &fmt, w.max(1.0), h.max(1.0)).ok()?;
            let _ = lay.SetTextAlignment(match align {
                Align::Start => DWRITE_TEXT_ALIGNMENT(0),
                Align::End => DWRITE_TEXT_ALIGNMENT(1),
                Align::Center => DWRITE_TEXT_ALIGNMENT(2),
            });
            if trim {
                // what does not fit ends in an ellipsis (`text-overflow: ellipsis`)
                let sign = self.dwrite.CreateEllipsisTrimmingSign(&fmt).ok();
                let t = windows::Win32::Graphics::DirectWrite::DWRITE_TRIMMING { granularity: windows::Win32::Graphics::DirectWrite::DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
                let _ = lay.SetTrimming(&t, sign.as_ref());
            }
            let lay = lay.cast::<IDWriteTextLayout1>().ok()?;
            let all = DWRITE_TEXT_RANGE { startPosition: 0, length: wide.len() as u32 };
            if f.tracking != 0.0 {
                let _ = lay.SetCharacterSpacing(0.0, f.tracking * f.size, 0.0, all);
            }
            if f.tabular
                && let Ok(ty) = self.dwrite.CreateTypography()
            {
                let _ = ty.AddFontFeature(DWRITE_FONT_FEATURE { nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, parameter: 1 });
                let _ = lay.SetTypography(&ty, all);
            }
            self.remember(key, lay.clone());
            Some(lay)
        }
    }

    fn format(&mut self, f: Font) -> Option<IDWriteTextFormat> {
        let key = (f.family, f.size.to_bits(), f.weight);
        if let Some(t) = self.formats.get(&key) {
            return Some(t.clone());
        }
        // SAFETY: plain DirectWrite object creation.
        let t: IDWriteTextFormat = unsafe {
            match (&self.inter, f.family) {
                (_, Some(EMOJI_FAMILY)) => {
                    let coll = self.emoji.as_ref().and_then(|c| c.cast::<windows::Win32::Graphics::DirectWrite::IDWriteFontCollection>().ok());
                    let fam = if coll.is_some() { EMOJI_FAMILY } else { "Segoe UI Emoji" };
                    self.dwrite
                        .CreateTextFormat(&HSTRING::from(fam), coll.as_ref(), DWRITE_FONT_WEIGHT(400), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, f.size, w!("en-us"))
                        .ok()?
                }
                (_, Some(fam)) => self
                    .dwrite
                    .CreateTextFormat(&HSTRING::from(fam), None, DWRITE_FONT_WEIGHT(i32::from(f.weight)), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, f.size, w!("en-us"))
                    .ok()?,
                // the axes set by hand, as a browser does: the CSS weight, and the optical size following the text size
                // (`font-optical-sizing: auto`; Inter's opsz axis spans 14..32)
                (Some((f6, coll)), None) => {
                    let axes = [
                        DWRITE_FONT_AXIS_VALUE { axisTag: DWRITE_FONT_AXIS_TAG_WEIGHT, value: f32::from(f.weight) },
                        DWRITE_FONT_AXIS_VALUE { axisTag: DWRITE_FONT_AXIS_TAG_OPTICAL_SIZE, value: f.size.clamp(14.0, 32.0) },
                    ];
                    f6.CreateTextFormat(&HSTRING::from(INTER_FAMILY), coll, &axes, f.size, w!("en-us")).ok()?.cast().ok()?
                }
                (None, None) => self
                    .dwrite
                    .CreateTextFormat(
                        &HSTRING::from(self.face),
                        None,
                        DWRITE_FONT_WEIGHT(i32::from(f.weight)),
                        DWRITE_FONT_STYLE_NORMAL,
                        DWRITE_FONT_STRETCH_NORMAL,
                        f.size,
                        w!("en-us"),
                    )
                    .ok()?,
            }
        };
        // SAFETY: `t` is a live text format.
        unsafe {
            let _ = t.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = t.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        }
        self.formats.insert(key, t.clone());
        Some(t)
    }
}

/// The built-in Inter as a font collection of its own; `None` where DirectWrite cannot load a variable font from memory.
pub(super) fn inter(dw: &IDWriteFactory) -> Option<(IDWriteFactory6, IDWriteFontCollection2)> {
    // SAFETY: the font data is 'static, so the in-memory file reference never outlives it.
    unsafe {
        let f6 = dw.cast::<IDWriteFactory6>().ok()?;
        let loader = f6.CreateInMemoryFontFileLoader().ok()?;
        f6.RegisterFontFileLoader(&loader).ok()?;
        let file = loader.CreateInMemoryFontFileReference(&f6, INTER.as_ptr().cast(), INTER.len() as u32, None::<&IUnknown>).ok()?;
        let builder = f6.CreateFontSetBuilder().ok()?;
        let from_memory: &IDWriteFontSetBuilder1 = &builder; // Builder2's own AddFontFile takes a path
        from_memory.AddFontFile(&file).ok()?;
        let set = builder.CreateFontSet().ok()?;
        let coll = f6.CreateFontCollectionFromFontSet(&set, DWRITE_FONT_FAMILY_MODEL_TYPOGRAPHIC).ok()?;
        Some((f6, coll))
    }
}

/// The built-in emoji font as a font collection of its own; `None` where DirectWrite cannot load a font from memory (Windows before 10
/// 1703), and the system's own emoji font is used then.
pub(super) fn emoji(dw: &IDWriteFactory) -> Option<IDWriteFontCollection2> {
    // SAFETY: the font data is 'static, so the in-memory file reference never outlives it.
    unsafe {
        let f6 = dw.cast::<IDWriteFactory6>().ok()?;
        let loader = f6.CreateInMemoryFontFileLoader().ok()?;
        f6.RegisterFontFileLoader(&loader).ok()?;
        let data = EMOJI.get().copied().filter(|d| !d.is_empty())?;
        let file = loader.CreateInMemoryFontFileReference(&f6, data.as_ptr().cast(), data.len() as u32, None::<&IUnknown>).ok()?;
        let builder = f6.CreateFontSetBuilder().ok()?;
        let from_memory: &IDWriteFontSetBuilder1 = &builder;
        from_memory.AddFontFile(&file).ok()?;
        let set = builder.CreateFontSet().ok()?;
        f6.CreateFontCollectionFromFontSet(&set, windows::Win32::Graphics::DirectWrite::DWRITE_FONT_FAMILY_MODEL_WEIGHT_STRETCH_STYLE).ok()
    }
}

/// `Inter` when installed, else the Windows UI font (used only without the built-in Inter).
pub(super) fn pick_face(dw: &IDWriteFactory) -> &'static str {
    let mut coll = None;
    // SAFETY: reads the system font collection.
    unsafe {
        if dw.GetSystemFontCollection(&mut coll, false).is_err() {
            return FACES[2];
        }
    }
    let Some(coll) = coll else { return FACES[2] };
    for face in FACES {
        let (mut idx, mut found) = (0u32, windows::core::BOOL(0));
        // SAFETY: `coll` is live; out-params are locals.
        if unsafe { coll.FindFamilyName(&HSTRING::from(face), &mut idx, &mut found) }.is_ok() && found.as_bool() {
            return face;
        }
    }
    FACES[2]
}

impl Canvas<'_> {
    /// Width of `s` in DIPs.
    pub fn measure(&mut self, s: &str, f: Font) -> f32 {
        self.g.measure(s, f)
    }

    /// One line of text, vertically centred in `r`.
    pub fn text(&mut self, s: &str, r: Rect, f: Font, c: Rgba, align: Align) {
        self.draw_text(s, r, f, c, align, false);
    }

    /// See [`Gfx::text_hit`].
    pub fn text_hit(&mut self, s: &str, f: Font, x: f32) -> usize {
        self.g.text_hit(s, f, x)
    }

    /// See [`Gfx::text_x`].
    pub fn text_x(&mut self, s: &str, f: Font, idx: usize) -> f32 {
        self.g.text_x(s, f, idx)
    }

    /// Like [`Canvas::text`], and what does not fit in `r` ends in an ellipsis.
    pub fn text_fit(&mut self, s: &str, r: Rect, f: Font, c: Rgba, align: Align) {
        self.draw_text(s, r, f, c, align, true);
    }

    fn draw_text(&mut self, s: &str, r: Rect, f: Font, c: Rgba, align: Align, trim: bool) {
        if c.a <= 0.0 {
            return;
        }
        let Some(lay) = self.g.layout(s, f, r.w, r.h, align, trim) else { return };
        let (rt, b) = (self.rt(), self.brush(c));
        // SAFETY: drawing inside BeginDraw/EndDraw.
        unsafe { rt.DrawTextLayout(Vector2 { X: r.x, Y: r.y }, &lay, &b, D2D1_DRAW_TEXT_OPTIONS(4)) };
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// wrapped text (the notification cards)

impl Gfx {
    /// Lays out `s` wrapped to `w` DIPs, `line` DIPs per line, at most `max` lines high (what does not fit ends in an ellipsis);
    /// `max = 0` is no limit.
    fn wrapped(&mut self, s: &str, f: Font, w: f32, line: f32, max: usize) -> Option<windows::Win32::Graphics::DirectWrite::IDWriteTextLayout> {
        use windows::Win32::Graphics::DirectWrite::{
            DWRITE_LINE_SPACING_METHOD_UNIFORM, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
            DWRITE_WORD_WRAPPING_WRAP,
        };
        let fmt = self.format(f)?;
        let wide: Vec<u16> = s.encode_utf16().collect();
        let h = if max == 0 { 1e4 } else { line * max as f32 };
        // SAFETY: plain DirectWrite layout creation and settings on a layout of ours.
        unsafe {
            let lay = self.dwrite.CreateTextLayout(&wide, &fmt, w.max(1.0), h).ok()?;
            let _ = lay.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            let _ = lay.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
            // `line-height` of the design: the glyphs sit a little below the middle of their line box
            let _ = lay.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, line, line * 0.78);
            if max > 0 {
                let sign = self.dwrite.CreateEllipsisTrimmingSign(&fmt).ok();
                let t = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
                let _ = lay.SetTrimming(&t, sign.as_ref());
            }
            Some(lay)
        }
    }

    /// How many lines `s` takes wrapped to `w` DIPs (at least one).
    pub fn lines(&mut self, s: &str, f: Font, w: f32) -> usize {
        let Some(lay) = self.wrapped(s, f, w, f.size * 1.45, 0) else { return 1 };
        let mut m = DWRITE_TEXT_METRICS::default();
        // SAFETY: `lay` is live; `m` is a local out-param.
        unsafe { lay.GetMetrics(&mut m).map_or(1, |()| m.lineCount.max(1) as usize) }
    }
}

impl Canvas<'_> {
    /// How many lines `s` takes wrapped to `w` DIPs (at least one).
    pub fn lines(&mut self, s: &str, f: Font, w: f32) -> usize {
        self.g.lines(s, f, w)
    }

    /// Text wrapped inside `r` from its top, `line` DIPs per line (CSS `line-height`), at most `max` lines; what does not fit
    /// ends in an ellipsis (`-webkit-line-clamp`).
    pub fn text_wrapped(&mut self, s: &str, r: Rect, f: Font, c: Rgba, line: f32, max: usize) {
        if c.a <= 0.0 {
            return;
        }
        let Some(lay) = self.g.wrapped(s, f, r.w, line, max) else { return };
        let (rt, b) = (self.rt(), self.brush(c));
        // SAFETY: drawing inside BeginDraw/EndDraw.
        unsafe { rt.DrawTextLayout(Vector2 { X: r.x, Y: r.y }, &lay, &b, windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP) };
    }
}

#[cfg(test)]
mod emoji_font_tests {
    use super::*;
    #[test]
    fn the_built_in_emoji_font_loads_and_names_its_family() {
        // SAFETY: a DirectWrite factory of this test's own.
        unsafe {
            set_emoji_font(include_bytes!("../../../plugins/topbar/fonts/NotoColorEmoji.ttf"));
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap();
            let Some(coll) = emoji(&dw) else {
                assert!(std::env::var_os("GITHUB_ACTIONS").is_none(), "the CI runner loads fonts from memory");
                return; // an older Windows uses the system emoji font
            };
            let (mut idx, mut found) = (0u32, windows::core::BOOL(0));
            coll.FindFamilyName(&HSTRING::from(EMOJI_FAMILY), &mut idx, &mut found).unwrap();
            assert!(found.as_bool(), "the family {EMOJI_FAMILY} is in the built-in collection");
        }
    }
}
