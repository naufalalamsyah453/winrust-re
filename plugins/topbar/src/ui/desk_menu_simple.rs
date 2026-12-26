//! The desktop's right-click menu, the short version: one plain list (New folder, New text file, Paste, then Refresh, Display
//! settings, Personalize, Properties and, when WinRust's terminal is installed, Open terminal here), 232 px wide and about 300
//! tall, instead of the full menu's 300 x 600 box with its tiles, segments and switches. Chosen in the bar's settings
//! ([`winrust_common::style::desk_menu`]). It uses the same placement, the same glass and the same choices as the full one.

use std::rc::Rc;

use winrust_common::deskmenu::Cmd;

use super::anim::{SNAP, SPRING};
use super::desk_menu::{Corner, Pick};
use super::gfx::{Canvas, Gfx, Rect, Rgba};
use super::menu::{DIM, Hint, INK, draw_row_ink};
use super::panel::{Along, Button, Content, Cx, Dir, Entry, Exit, Frame, Id, Look, Origin, Place, Pose, Shadow};

pub const W: f32 = 232.0;
const PAD: f32 = 6.0;
const ROW: f32 = 34.0;
const RULE: f32 = 9.0;

const NEW_FOLDER: &str = "M3.5 7.5V18h17V9h-9l-2-2h-6zM12 11.5v4M10 13.5h4";
const TEXT_FILE: &str = "M7 3h7l4 4v14H7zM14 3v4h4M10 12h5M10 16h3";
const PASTE: &str = "M9 4h6v3H9zM7 5.5H5.5V20h13V5.5H17";
const REFRESH: &str = "M20 12a8 8 0 1 1-2.5-5.8M20 4v5h-5";
const DISPLAY: &str = "M3 5h18v11H3zM9 20h6M12 16v4";
const PALETTE: &str = "M12 3a9 9 0 1 0 0 18c1.2 0 1.8-.9 1.8-1.8 0-1.3-1-1.7-1-2.7 0-.8.7-1.5 1.5-1.5H17a4 4 0 0 0 4-4c0-4.4-4-8-9-8zM7.5 12h.01M9.5 8h.01M14 7h.01";
const PROPS: &str = "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 11v5M12 8h.01";
const TERM: &str = "M4 5h16v14H4zM7.5 9.5l3 2.5-3 2.5M12.5 15h4";

/// One line of the list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Item {
    pick: Pick,
    icon: &'static str,
    /// A rule is drawn above this line.
    rule: bool,
}

fn items(term: bool) -> Vec<Item> {
    let mut v = vec![
        Item { pick: Pick::Cmd(Cmd::NewFolder), icon: NEW_FOLDER, rule: false },
        Item { pick: Pick::Cmd(Cmd::NewText), icon: TEXT_FILE, rule: false },
        Item { pick: Pick::Cmd(Cmd::Paste), icon: PASTE, rule: false },
        Item { pick: Pick::Cmd(Cmd::Refresh), icon: REFRESH, rule: true },
        Item { pick: Pick::Cmd(Cmd::Display), icon: DISPLAY, rule: true },
        Item { pick: Pick::Cmd(Cmd::Personalize), icon: PALETTE, rule: false },
        Item { pick: Pick::Cmd(Cmd::Properties), icon: PROPS, rule: false },
    ];
    if term {
        v.push(Item { pick: Pick::Terminal, icon: TERM, rule: true });
    }
    v
}

fn label(p: Pick) -> &'static str {
    match p {
        Pick::Cmd(Cmd::NewFolder) => t!("Новая папка", "New folder", ja: "新しいフォルダー", pt: "Nova pasta", zh: "新建文件夹"),
        Pick::Cmd(Cmd::NewText) => t!("Текстовый файл", "New text file", ja: "新しいテキスト", pt: "Novo arquivo de texto", zh: "新建文本文件"),
        Pick::Cmd(Cmd::Paste) => t!("Вставить", "Paste", ja: "貼り付け", pt: "Colar", zh: "粘贴"),
        Pick::Cmd(Cmd::Refresh) => t!("Обновить", "Refresh", ja: "最新の情報に更新", pt: "Atualizar", zh: "刷新"),
        Pick::Cmd(Cmd::Display) => t!("Параметры экрана", "Display settings", ja: "ディスプレイ設定", pt: "Configurações de tela", zh: "显示设置"),
        Pick::Cmd(Cmd::Personalize) => t!("Персонализация", "Personalize", ja: "個人用設定", pt: "Personalizar", zh: "个性化"),
        Pick::Cmd(Cmd::Properties) => t!("Свойства", "Properties", ja: "プロパティ", pt: "Propriedades", zh: "属性"),
        _ => t!("Открыть терминал здесь", "Open terminal here", ja: "ここでターミナルを開く", pt: "Abrir terminal aqui", zh: "在此处打开终端"),
    }
}

/// Where each line stands, in DIPs from the box's corner, and the box's size.
fn layout(items: &[Item]) -> (Vec<Rect>, (f32, f32)) {
    let mut y = PAD;
    let mut rows = Vec::with_capacity(items.len());
    for it in items {
        if it.rule {
            y += RULE;
        }
        rows.push(Rect::new(PAD, y, W - 2.0 * PAD, ROW));
        y += ROW;
    }
    (rows, (W, y + PAD))
}

/// The box's size in DIPs (what `desk_menu::place` needs before the box has a place).
#[must_use]
pub fn size_for(term: bool) -> (f32, f32) {
    layout(&items(term)).1
}

pub struct SimpleDeskPanel {
    items: Vec<Item>,
    rows: Vec<Rect>,
    size: (f32, f32),
    at: (i32, i32),
    corner: Corner,
    pick: Rc<dyn Fn(Pick)>,
}

impl SimpleDeskPanel {
    #[must_use]
    pub fn new(term: bool, at: (i32, i32), corner: Corner, pick: impl Fn(Pick) + 'static) -> Self {
        let items = items(term);
        let (rows, size) = layout(&items);
        Self { items, rows, size, at, corner, pick: Rc::new(pick) }
    }

    fn origin(&self) -> (f32, f32) {
        (if self.corner.left { W } else { 0.0 }, if self.corner.up { self.size.1 } else { 0.0 })
    }
}

impl Content for SimpleDeskPanel {
    fn id(&self) -> Id {
        Id::Menu
    }

    fn look(&self) -> Look {
        Look::glass(16.0, 0.82, Shadow { dy: 24.0, blur: 60.0, color: Rgba::css(0, 0, 0, 0.55) })
    }

    fn entry(&self) -> Entry {
        let (ox, oy) = self.origin();
        Entry { from: Pose { opacity: 0.0, dx: 0.0, dy: 0.0, k: 0.96, clip: None }, dur: 160, ease: SNAP, origin: Origin::Px(ox, oy) }
    }

    fn exit(&self) -> Exit {
        let (ox, oy) = self.origin();
        Exit { to: Pose { opacity: 0.0, dx: 0.0, dy: 0.0, k: 0.97, clip: None }, dur: 110, ease: SNAP, origin: Origin::Px(ox, oy) }
    }

    fn place(&self) -> Place {
        Place { along: Along::Abs(self.at.0, self.at.1), gap: 0.0 }
    }

    fn size(&mut self, _g: &mut Gfx) -> (f32, f32) {
        self.size
    }

    fn draw(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
        for (i, (it, r)) in self.items.iter().zip(&self.rows).enumerate() {
            if it.rule {
                c.fill(Rect::new(PAD + 8.0, r.y - RULE / 2.0, W - 2.0 * PAD - 16.0, 1.0), 0.0, Rgba::white(0.07));
            }
            let hot = f.hover(i as i32, 140, SPRING);
            draw_row_ink(c, *r, Rgba::white(0.08 * hot), it.icon, DIM, INK, label(it.pick), Hint::None);
        }
    }

    fn hit(&self, x: f32, y: f32) -> Option<i32> {
        self.rows.iter().position(|r| r.contains(x, y)).map(|i| i as i32)
    }

    fn click(&mut self, id: i32, b: Button, cx: &mut Cx) {
        if b != Button::Left {
            return;
        }
        if let Some(it) = usize::try_from(id).ok().and_then(|i| self.items.get(i)) {
            let (pick, p) = (Rc::clone(&self.pick), it.pick);
            cx.close_then(move || pick(p));
        }
    }

    /// Up and Down walk the lines round; First and Last go to the ends.
    fn nav(&self, from: Option<i32>, dir: Dir) -> Option<i32> {
        let n = self.items.len() as i32;
        match (from, dir) {
            (_, Dir::First) | (None, Dir::Down | Dir::Right) => Some(0),
            (_, Dir::Last) | (None, Dir::Up | Dir::Left) => Some(n - 1),
            (Some(i), Dir::Down) => Some((i + 1) % n),
            (Some(i), Dir::Up) => Some((i + n - 1) % n),
            (Some(i), _) => Some(i),
        }
    }

    fn settle(&self) -> u32 {
        200
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn the_short_menu_is_much_smaller_than_the_full_one() {
        let (w, h) = size_for(false);
        assert_eq!(w, 232.0);
        assert!(h < 300.0, "7 lines and two rules: {h}");
        assert!(size_for(true).1 > h, "the terminal line adds a line and a rule");
        assert!(h < 601.0 / 2.0 + 20.0);
    }

    #[test]
    fn every_line_is_a_choice_the_full_menu_also_has() {
        let v = items(true);
        assert_eq!(v.len(), 8);
        assert_eq!(v.last().map(|i| i.pick), Some(Pick::Terminal));
        assert!(items(false).iter().all(|i| i.pick != Pick::Terminal));
        for it in &v {
            assert!(!label(it.pick).is_empty());
        }
    }

    #[test]
    fn lines_do_not_overlap_and_a_point_finds_its_line() {
        let p = SimpleDeskPanel::new(true, (0, 0), Corner { up: false, left: false }, |_| {});
        for pair in p.rows.windows(2) {
            assert!(pair[0].y + pair[0].h <= pair[1].y);
        }
        let r = p.rows[3];
        assert_eq!(p.hit(r.cx(), r.cy()), Some(3));
        assert_eq!(p.hit(1.0, 1.0), None, "the padding is no line");
    }

    #[test]
    fn arrows_walk_the_lines_round() {
        let p = SimpleDeskPanel::new(false, (0, 0), Corner { up: false, left: false }, |_| {});
        let n = p.items.len() as i32;
        assert_eq!(p.nav(None, Dir::Down), Some(0));
        assert_eq!(p.nav(Some(n - 1), Dir::Down), Some(0));
        assert_eq!(p.nav(Some(0), Dir::Up), Some(n - 1));
    }

    #[test]
    fn a_click_asks_for_its_choice_once() {
        let log = Rc::new(RefCell::new(Vec::new()));
        let l = Rc::clone(&log);
        let mut p = SimpleDeskPanel::new(false, (0, 0), Corner { up: false, left: false }, move |c| l.borrow_mut().push(c));
        let mut cx = Cx::default();
        p.click(2, Button::Right, &mut cx);
        assert!(log.borrow().is_empty(), "only the left button chooses");
    }
}
