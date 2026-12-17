//! The hidden tray icons panel (the arrow on the bar): a grid of four 40 px buttons with 4 px gaps, padding 8, radius 16, on the
//! dense glass; `qsIn` opens it. The icons are the programs' own, the clicks go to them as in the real tray.

use windows::Win32::UI::WindowsAndMessaging::HICON;

use super::anim::EASE;
use super::gfx::{Align, Canvas, Font, Gfx, Rect, Rgba};
use super::panel::{Button, Content, Cx, Dir, Frame, Id, Look, Shadow};

const COLS: usize = 4;
const CELL: f32 = 40.0;
const GAP: f32 = 4.0;
const PAD: f32 = 8.0;

/// One icon of the panel: the program's icon, its tooltip, and what the owner of the panel needs to find it again.
pub struct Cell {
    pub icon: HICON,
    pub tip: String,
    pub token: usize,
}

pub struct TrayPanel {
    cells: Vec<Cell>,
    read: fn() -> Vec<Cell>,
    /// A click on the cell with this token; the cell's rectangle on the screen (device pixels) goes along.
    act: fn(usize, Button, (i32, i32, i32, i32)),
    size: (f32, f32),
}

impl TrayPanel {
    #[must_use]
    pub fn new(read: fn() -> Vec<Cell>, act: fn(usize, Button, (i32, i32, i32, i32))) -> Self {
        let mut p = Self { cells: read(), read, act, size: (0.0, 0.0) };
        p.size = p.measure();
        p
    }

    /// The box for the icons there are: rows of four, one row (for the line that says so) when there is none.
    fn measure(&self) -> (f32, f32) {
        let r = self.cells.len().div_ceil(COLS).max(1) as f32;
        let cols = if self.cells.is_empty() { COLS } else { self.cells.len().min(COLS) } as f32;
        (2.0 * PAD + cols * CELL + (cols - 1.0) * GAP, 2.0 * PAD + r * CELL + (r - 1.0) * GAP)
    }

    fn cell_rect(i: usize) -> Rect {
        let (col, row) = ((i % COLS) as f32, (i / COLS) as f32);
        Rect::new(PAD + col * (CELL + GAP), PAD + row * (CELL + GAP), CELL, CELL)
    }

    fn empty_text() -> &'static str {
        t!("Больше значков нет", "No more icons", ja: "他のアイコンはありません", pt: "Sem mais ícones", zh: "没有更多图标")
    }
}

impl Content for TrayPanel {
    fn id(&self) -> Id {
        Id::Tray
    }

    fn look(&self) -> Look {
        Look::dense(16.0, Shadow { dy: 20.0, blur: 50.0, color: Rgba::css(4, 6, 20, 0.6) })
    }

    fn size(&mut self, _g: &mut Gfx) -> (f32, f32) {
        self.size
    }

    fn resized(&mut self, _g: &mut Gfx, _now: u64) -> Option<(f32, f32)> {
        // the icons come and go while the panel is open (a program starts, a middle click moves one to the bar): the box follows
        self.cells = (self.read)();
        let now = self.measure();
        (now != self.size).then(|| {
            self.size = now;
            now
        })
    }

    fn draw(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
        if self.cells.is_empty() {
            let r = Rect::new(PAD, PAD, f.size.0 - 2.0 * PAD, CELL);
            c.text(Self::empty_text(), r, Font::new(12.0, 500), Rgba::css(138, 144, 162, 1.0), Align::Center);
            return;
        }
        for (i, cell) in self.cells.iter().enumerate() {
            let r = Self::cell_rect(i);
            let t = f.hover(i as i32, 250, EASE);
            c.fill(r, 10.0, Rgba::white(0.1 * t));
            c.hicon(cell.icon, Rect::new(r.cx() - 9.0, r.cy() - 9.0, 18.0, 18.0), 1.0);
        }
    }

    fn hit(&self, x: f32, y: f32) -> Option<i32> {
        (0..self.cells.len()).find(|&i| Self::cell_rect(i).contains(x, y)).map(|i| i as i32)
    }

    fn click(&mut self, id: i32, b: Button, cx: &mut Cx) {
        let Some(token) = self.cells.get(id as usize).map(|c| c.token) else { return };
        let act = self.act;
        // the panel stays (#396): the program's menu opens over it, on the cell (the program asks where its icon is, and this
        // is where), and the next icon is a click away. `panel::lend` is what keeps it open and closes it in the end.
        let screen = cx.screen_rect(Self::cell_rect(id as usize));
        cx.run(move || act(token, b, screen));
    }

    fn nav(&self, from: Option<i32>, dir: Dir) -> Option<i32> {
        let n = self.cells.len() as i32;
        let cols = COLS as i32;
        let i = match (from, dir) {
            (_, Dir::First) | (None, Dir::Down | Dir::Right) => 0,
            (_, Dir::Last) | (None, Dir::Up | Dir::Left) => n - 1,
            (Some(i), Dir::Left) => i - 1,
            (Some(i), Dir::Right) => i + 1,
            (Some(i), Dir::Up) => i - cols,
            (Some(i), Dir::Down) => i + cols,
        };
        (n > 0).then(|| i.clamp(0, n - 1))
    }

    fn tip(&self, id: i32) -> Option<(String, Rect)> {
        let cell = self.cells.get(id as usize)?;
        let hint = t!("средняя кнопка или Ctrl+клик: на панель", "middle click or Ctrl+click: pin to the bar", ja: "中クリックまたは Ctrl+クリック: バーに固定", pt: "clique do meio ou Ctrl+clique: fixar na barra", zh: "中键或 Ctrl+单击：固定到任务栏");
        let text = if cell.tip.is_empty() { hint.to_string() } else { format!("{}  ·  {hint}", cell.tip) };
        Some((text, Self::cell_rect(id as usize)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    thread_local! {
        static ICONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
        static LOG: RefCell<Vec<(usize, Button, (i32, i32, i32, i32))>> = const { RefCell::new(Vec::new()) };
    }

    fn panel(n: usize) -> (TrayPanel, Gfx) {
        // SAFETY: COM for WIC on the test thread.
        unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED).ok().ok() };
        ICONS.set(n);
        LOG.set(Vec::new());
        let read = || (0..ICONS.get()).map(|i| Cell { icon: HICON(std::ptr::null_mut()), tip: String::new(), token: 100 + i }).collect();
        (TrayPanel::new(read, |t, b, r| LOG.with_borrow_mut(|l| l.push((t, b, r)))), Gfx::new(1.0).expect("direct2d"))
    }

    #[test]
    fn a_click_goes_to_the_program_with_the_cells_place_on_the_screen_and_the_panel_stays() {
        let (mut p, _g) = panel(6);
        for b in [Button::Left, Button::Right, Button::Middle] {
            let mut cx = Cx { at: (1000, 700), scale: 1.5, ..Cx::default() };
            p.click(5, b, &mut cx);
            assert!(!cx.close, "{b:?}: the panel stays open for the next icon");
            cx.run_for_test();
        }
        // the sixth icon: second row, second column; 40 px cells 4 apart inside 8 of padding, at 150 %
        let cell = (1000 + 78, 700 + 78, 1000 + 138, 700 + 138);
        assert_eq!(LOG.take(), [(105, Button::Left, cell), (105, Button::Right, cell), (105, Button::Middle, cell)]);
    }

    #[test]
    fn the_box_follows_the_icons_while_it_is_open() {
        let (mut p, mut g) = panel(5);
        assert_eq!(p.size(&mut g), (188.0,100.0), "two rows");
        assert_eq!(p.resized(&mut g, 0), None, "nothing moved: no new box");
        ICONS.set(4); // one was moved to the bar
        assert_eq!(p.resized(&mut g, 16), Some((188.0,56.0)), "the row it left empty goes");
        assert_eq!((p.hit(190.0 - 20.0, 28.0), p.hit(28.0, 72.0)), (Some(3), None));
        for (n, width) in [(3, 144.0), (2, 100.0), (1, 56.0)] {
            ICONS.set(n);
            assert_eq!(p.resized(&mut g, 24), Some((width, 56.0)));
            assert_eq!(p.hit(width - PAD - 1.0, 28.0), Some(n as i32 - 1));
        }
        ICONS.set(0);
        assert_eq!(p.resized(&mut g, 32), Some((188.0, 56.0)), "room for the empty message");
        assert_eq!(p.hit(28.0, 28.0), None);
        ICONS.set(9); // and back from the bar, with others
        assert_eq!(p.resized(&mut g, 48), Some((188.0,144.0)));
        assert_eq!(p.hit(28.0, 116.0), Some(8));
    }
}
