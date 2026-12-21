//! Rubber band selection: the box dragged over a list or a grid. The corner where
//! the drag began is kept in content coordinates, so it stays with its rows while
//! the list scrolls.
use crate::{gfx::{Canvas, Rect}, widgets::look};
use std::collections::BTreeSet;

/// How often an app should call [`Band::select`] again while the button is held
/// (the list may be scrolling under a pointer that does not move).
pub const TICK_MS: u32 = 30;

#[derive(Debug)]
pub struct Band {
    anchor: (f32, f32),
    pointer: (f32, f32),
    /// The selection when the drag began.
    base: BTreeSet<usize>,
    ctrl: bool,
}

impl Band {
    /// `from` and `to` are window points, `offset` is how far the list was scrolled
    /// at `from`. Ctrl inverts what the box covers, Shift adds to what was selected,
    /// otherwise the box replaces it.
    #[must_use]
    pub fn new(area: Rect, offset: f32, from: (f32, f32), to: (f32, f32), selected: &BTreeSet<usize>, ctrl: bool, shift: bool) -> Self {
        let base = if ctrl || shift { selected.clone() } else { BTreeSet::new() };
        Self { anchor: (from.0 - area.x, from.1 - area.y + offset), pointer: to, base, ctrl }
    }
    pub fn moved(&mut self, x: f32, y: f32) {
        self.pointer = (x, y);
    }
    /// The selection as it was before the drag (for Escape).
    #[must_use]
    pub fn original(&self) -> &BTreeSet<usize> {
        &self.base
    }
    /// The box in content coordinates of the list drawn in `area`.
    fn content(&self, area: Rect, offset: f32) -> Rect {
        let x = (self.pointer.0 - area.x).clamp(0.0, area.w);
        let y = self.pointer.1.clamp(area.y, area.y + area.h) - area.y + offset;
        let (ax, ay) = self.anchor;
        Rect::new(ax.min(x), ay.min(y), (ax - x).abs(), (ay - y).abs())
    }
    /// What is selected now: `n` items, `item(i)` where item `i` is in the content.
    #[must_use]
    pub fn select(&self, area: Rect, offset: f32, n: usize, item: impl Fn(usize) -> Rect) -> BTreeSet<usize> {
        let b = self.content(area, offset);
        let mut out = self.base.clone();
        for i in 0..n {
            let r = item(i);
            if r.x < b.x + b.w && b.x < r.x + r.w && r.y < b.y + b.h && b.y < r.y + r.h
                && !out.insert(i) && self.ctrl
            {
                out.remove(&i);
            }
        }
        out
    }
    /// How far to scroll on this tick: nothing while the pointer is inside `area`,
    /// faster the farther out it is.
    #[must_use]
    pub fn scroll_step(&self, area: Rect) -> f32 {
        let y = self.pointer.1;
        let out = if y < area.y { y - area.y } else if y > area.y + area.h { y - (area.y + area.h) } else { return 0.0 };
        (out * 0.5).clamp(-48.0, 48.0)
    }
    pub fn draw(&self, c: &mut Canvas<'_>, area: Rect, offset: f32) {
        let b = self.content(area, offset);
        let top = (b.y - offset).max(0.0);
        let bottom = (b.y + b.h - offset).min(area.h);
        if bottom <= top { return }
        let r = Rect::new(area.x + b.x, area.y + top, b.w, bottom - top);
        c.fill(r, 2.0, look::accent().alpha(0.18));
        c.ring(r, 2.0, 1.0, look::accent());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect { x: 100.0, y: 50.0, w: 200.0, h: 100.0 };
    fn row(i: usize) -> Rect {
        Rect::new(8.0, i as f32 * 20.0, 184.0, 19.0)
    }
    fn set(v: &[usize]) -> BTreeSet<usize> {
        v.iter().copied().collect()
    }

    #[test]
    fn covers_what_it_crosses_and_follows_the_scroll() {
        let none = set(&[]);
        let mut b = Band::new(AREA, 0.0, (105.0, 55.0), (150.0, 92.0), &none, false, false);
        assert_eq!(b.select(AREA, 0.0, 20, row), set(&[0, 1, 2]));
        // the list scrolls, the pointer stays: the start stays with its row
        assert_eq!(b.select(AREA, 100.0, 20, row), set(&[0, 1, 2, 3, 4, 5, 6, 7]));
        // back up to where it began, beside the rows
        b.moved(101.0, 55.0);
        assert_eq!(b.select(AREA, 0.0, 20, row), none);
    }
    #[test]
    fn ctrl_inverts_shift_adds_plain_replaces() {
        let had = set(&[1, 9]);
        let drag = |ctrl, shift| Band::new(AREA, 0.0, (105.0, 55.0), (150.0, 92.0), &had, ctrl, shift).select(AREA, 0.0, 20, row);
        assert_eq!(drag(false, false), set(&[0, 1, 2]));
        assert_eq!(drag(true, false), set(&[0, 2, 9]));
        assert_eq!(drag(false, true), set(&[0, 1, 2, 9]));
    }
    #[test]
    fn scrolls_only_past_an_edge() {
        let mut b = Band::new(AREA, 0.0, (105.0, 55.0), (105.0, 55.0), &set(&[]), false, false);
        assert_eq!(b.scroll_step(AREA), 0.0);
        b.moved(105.0, 170.0);
        assert_eq!(b.scroll_step(AREA), 10.0);
        b.moved(105.0, -500.0);
        assert_eq!(b.scroll_step(AREA), -48.0);
    }
}
