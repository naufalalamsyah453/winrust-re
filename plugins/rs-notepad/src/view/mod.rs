//! The window: its tabs, what is open over the text, and what happens to it. Drawing is in `draw`, files in `files`, finding in `panel`.
pub mod demo;
mod draw;
mod files;
mod panel;
#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use winrust_ui::anim::now_ms;
use winrust_ui::core::{App, DropFx};
use winrust_ui::frame::{Button, Cx, Frame, Id, Mods};
use winrust_ui::gfx::{Canvas, ParaStyle, Rect};
use winrust_ui::widgets::field;
use winrust_ui::widgets::field_model::{Ev, TextField};
use winrust_ui::widgets::overlay::{Dialog, MenuItem};
use winrust_ui::widgets::picker::{Choice as PickChoice, Mode as PickMode, Picker};
use crate::save::SaveTarget;

use crate::doc::Doc;
use crate::drafts::Drafts;
use crate::editor::Move;
use crate::encoding::{Enc, Eol};
use crate::store::{self, Settings};
use crate::undo::Kind;

// the items of the window
pub const FILE: Id = 1;
pub const EDIT: Id = 2;
pub const VIEW: Id = 3;
pub const FIND_BTN: Id = 4;
pub const NEW_TAB: Id = 5;
pub const POS: Id = 6;
pub const ENC: Id = 7;
pub const EOL: Id = 8;
pub const ZOOM: Id = 9;
/// The text; its bars are the next two.
pub const TEXT: Id = 10;
pub const FIND: Id = 20;
pub const WITH: Id = 22;
pub const CHEVRON: Id = 24;
pub const PREV: Id = 25;
pub const NEXT: Id = 26;
pub const CASE: Id = 27;
pub const WORD: Id = 28;
pub const FIND_X: Id = 29;
pub const ONE: Id = 30;
pub const ALL: Id = 31;
pub const LINE: Id = 32;
pub const GO: Id = 34;
/// Tab `i` is `TAB + 2 i`, its close button the next.
pub const TAB: Id = 1000;

// the tags of menus, dialogs and toasts
const T_CMD: u32 = 1;
const T_ASK: u32 = 2;
const T_UNDO: u32 = 3;
const T_RESTORE: u32 = 4;

/// What worker threads and the start post (`WM_APP + n`).
const M_START: u32 = 0x8001;
const M_FOUND: u32 = 0x8002;
const M_PRINTED: u32 = 0x8003;

/// Everything a menu or a key asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cmd {
    New,
    Open,
    Save,
    SaveAs,
    Print,
    CloseTab,
    Exit,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Find,
    FindNext,
    Replace,
    GoTo,
    SelectAll,
    Wrap,
    Numbers,
    Font,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    Enc(Enc),
    Eol(Eol),
}

impl Cmd {
    const ALL: [Cmd; 31] = [
        Cmd::New, Cmd::Open, Cmd::Save, Cmd::SaveAs, Cmd::Print, Cmd::CloseTab, Cmd::Exit, Cmd::Undo, Cmd::Redo, Cmd::Cut, Cmd::Copy, Cmd::Paste, Cmd::Find, Cmd::FindNext, Cmd::Replace, Cmd::GoTo,
        Cmd::SelectAll, Cmd::Wrap, Cmd::Numbers, Cmd::Font, Cmd::ZoomIn, Cmd::ZoomOut, Cmd::ZoomReset, Cmd::Enc(Enc::Utf8), Cmd::Enc(Enc::Utf8Bom), Cmd::Enc(Enc::Utf16Le), Cmd::Enc(Enc::Utf16Be),
        Cmd::Enc(Enc::Ansi), Cmd::Eol(Eol::Crlf), Cmd::Eol(Eol::Lf), Cmd::Eol(Eol::Cr),
    ];
    fn row(self, text: impl Into<String>, keys: &str) -> MenuItem {
        MenuItem::new(text).kbd(keys).radio(false).value(Self::ALL.iter().position(|c| *c == self).unwrap_or(0))
    }
}

/// What goes on after a tab is saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum After {
    Stay,
    CloseTab,
    CloseWindow,
}

/// The question on the screen, with what its answer needs. There is one at a time; `id` is the tab's.
#[derive(Clone, Debug, PartialEq)]
enum Ask {
    /// Save before closing?
    Save { id: u32, after: After },
    /// Characters the encoding does not have.
    Lossy { id: u32, path: PathBuf, after: After, target: Option<SaveTarget> },
    /// The file was changed since it was read; write over it?
    Over { id: u32, path: PathBuf, after: After, target: Option<SaveTarget> },
    /// Explicit replacement of an existing file picked in Save As.
    PickOverwrite { id: u32, path: PathBuf, after: After, target: SaveTarget },
    /// It could not be written.
    Failed { id: u32, after: After },
    /// The path of the command line has no file.
    Create { path: PathBuf },
    /// Another program wrote the file.
    Changed { id: u32 },
    /// The file is gone.
    Gone { id: u32 },
}

enum PickPurpose { Open { near: Option<PathBuf> }, Save { id: u32, after: After, name: PathBuf } }
struct PickerFlow { picker: Picker, purpose: PickPurpose }

/// What is outside the window, so that a render, a test and the benchmark touch nothing of the user's.
#[derive(Default)]
pub struct Env {
    pub drafts: Option<Arc<Mutex<Drafts>>>,
    pub settings: Option<PathBuf>,
    /// A clipboard of its own instead of Windows'.
    pub clip: Option<String>,
    /// The files of the command line and how to read them.
    pub files: Vec<PathBuf>,
    pub force: Option<Enc>,
    /// System dialogs may be shown.
    pub live: bool,
}

pub struct View {
    pub docs: Vec<Doc>,
    pub cur: usize,
    next_id: u32,
    pub set: Settings,
    /// The face in use.
    family: String,
    pub find: panel::Find,
    env: Env,
    hwnd: isize,
    ask: Option<Ask>,
    picker: Option<PickerFlow>,
    /// Closing the window: the tabs whose changes may go.
    discard: Vec<u32>,
    /// Every tab has been asked about.
    leave: bool,
    title: String,
    /// The presses of a double and a triple click: when, where, how many.
    press: (u64, f32, f32, u8),
    /// What a drag over the text selects by.
    unit: std::ops::Range<usize>,
    by: u8,
    /// The pointer is held outside the text: it scrolls by this much at a time.
    pull: Option<(f32, f32)>,
    draft_at: Option<u64>,
    draft_job: Option<std::thread::JoinHandle<()>>,
    /// The wheel's glide: where it goes to, and how much of it the text has done.
    glide: (f32, f32),
    tabs_x: f32,
    tabs_show: bool,
    /// Where the three menus were drawn, how big the window is, and whose menu opened last.
    anchors: [Rect; 3],
    size: (f32, f32),
    menu: Option<Id>,
    /// Nothing has the keyboard (the host's self-test, which wants a window at rest).
    pub quiet: bool,
    last_print: Arc<Mutex<Option<(String, u32)>>>,
}

impl View {
    pub fn new(env: Env) -> Self {
        let set = env.settings.as_deref().map_or_else(Settings::default, Settings::load);
        let mut v = Self {
            docs: vec![Doc::new(1)],
            cur: 0,
            next_id: 2,
            set,
            family: String::new(),
            find: panel::Find::default(),
            env,
            hwnd: 0,
            ask: None,
            picker: None,
            discard: Vec::new(),
            leave: false,
            title: String::new(),
            press: (0, 0.0, 0.0, 0),
            unit: 0..0,
            by: 1,
            pull: None,
            draft_at: None,
            draft_job: None,
            glide: (0.0, 0.0),
            tabs_x: 0.0,
            tabs_show: true,
            anchors: [Rect::default(); 3],
            size: (860.0, 600.0),
            menu: None,
            quiet: false,
            last_print: Arc::default(),
        };
        v.restyle();
        v
    }

    pub fn doc(&mut self) -> &mut Doc {
        &mut self.docs[self.cur]
    }
    fn add(&mut self, mut d: Doc) -> u32 {
        d.id = self.next_id;
        self.next_id += 1;
        let id = d.id;
        // the tab nobody has used gives its place up
        if self.docs[self.cur].untouched() {
            self.docs[self.cur] = d;
        } else {
            self.docs.push(d);
            self.cur = self.docs.len() - 1;
        }
        self.restyle();
        self.switched();
        id
    }
    /// Another tab is in front.
    fn switched(&mut self) {
        self.tabs_show = true;
        self.glide.1 = self.glide.0;
        self.docs[self.cur].changes.clear();
        self.find.forget();
        let st = self.style();
        let wrap = self.set.wrap;
        self.docs[self.cur].ed.set_style(&st, wrap);
    }
    fn show(&mut self, i: usize) {
        if i < self.docs.len() && i != self.cur {
            self.cur = i;
            self.switched();
        }
    }

    /// The face the text is set in, at the zoom.
    fn style(&self) -> ParaStyle {
        let z = self.set.zoom as f32 / 100.0;
        // the mockup's line box: 22 for 13
        ParaStyle { family: self.family.clone(), size: self.set.size * z, weight: self.set.weight, italic: self.set.italic, line: (self.set.size * z * 22.0 / 13.0).round().max(1.0), wrap: None, tab: 4.0 }
    }
    fn restyle(&mut self) {
        self.family = self.set.face();
        let (st, wrap) = (self.style(), self.set.wrap);
        self.docs[self.cur].ed.set_style(&st, wrap);
    }
    fn setting(&mut self) {
        self.restyle();
        if let Some(p) = &self.env.settings {
            self.set.keep(p);
        }
    }
    fn zoom(&mut self, to: i64) {
        self.set.zoom = to.clamp(i64::from(*store::ZOOM.start()), i64::from(*store::ZOOM.end())) as u32;
        self.setting();
    }

    /// After anything that may have changed something: the find marks, the title, the drafts' timer.
    fn sync(&mut self, cx: &mut Cx) {
        self.follow_changes(cx);
        let t = App::title(self);
        if t != self.title {
            cx.set_title(t.clone());
            self.title = t;
        }
        if self.env.drafts.is_some() && self.draft_at.is_none() && self.docs.iter().any(Doc::draft_due) {
            // a long text is written less often: each time costs its whole length
            let units = self.docs.iter().filter(|d| d.draft_due()).map(|d| d.buf.len()).sum::<usize>();
            let ms = 3000 + (units >> 20) as u32 * 1000;
            self.draft_at = Some(now_ms() + u64::from(ms));
            self.arm(cx);
        }
        cx.invalidate();
    }
    /// The one timer of the window: the scrolling of a drag, or the next draft.
    fn arm(&self, cx: &mut Cx) {
        if self.picker.as_ref().is_some_and(|p| p.picker.loading()) {
            cx.wake_in(50);
        } else if self.pull.is_some() {
            cx.wake_in(30);
        } else if let Some(t) = self.draft_at {
            cx.wake_in(t.saturating_sub(now_ms()).max(1) as u32);
        }
    }

    fn clip_get(&self, cx: &Cx) -> Option<String> {
        if self.env.clip.is_some() { self.env.clip.clone() } else { cx.clipboard_text() }
    }
    fn clip_set(&mut self, cx: &mut Cx, s: String) {
        match &mut self.env.clip {
            Some(c) => *c = s,
            None => cx.set_clipboard_text(s),
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // commands

    pub fn run(&mut self, cmd: Cmd, cx: &mut Cx) {
        if self.picker.is_some() { return; }
        let now = now_ms();
        match cmd {
            Cmd::New => {
                self.add_empty();
            }
            Cmd::Open => {
                if self.env.live {
                    let near = self.doc().path.clone();
                    self.begin_picker(PickPurpose::Open { near }, cx);
                }
            }
            Cmd::Save | Cmd::SaveAs => self.save(self.cur, cmd == Cmd::SaveAs, After::Stay, cx),
            Cmd::Print => self.print(),
            Cmd::CloseTab => self.close_tab(self.cur, cx),
            Cmd::Exit => cx.close_window(),
            Cmd::Undo => {
                self.doc().undo(false);
            }
            Cmd::Redo => {
                self.doc().undo(true);
            }
            Cmd::Cut | Cmd::Copy => {
                if let Some(t) = self.doc().copy() {
                    self.clip_set(cx, t);
                    if cmd == Cmd::Cut {
                        self.doc().insert(&[], Kind::Other, now);
                    }
                }
            }
            Cmd::Paste => {
                if let Some(t) = self.clip_get(cx).filter(|t| !t.is_empty()) {
                    self.doc().paste(&t, now);
                }
            }
            Cmd::Find | Cmd::Replace => return self.open_find(cmd == Cmd::Replace, cx),
            Cmd::GoTo => return self.open_goto(cx),
            Cmd::FindNext => self.step_hit(true, cx),
            Cmd::SelectAll => {
                let d = self.doc();
                d.hist.seal();
                d.ed.select_all(&d.buf);
            }
            Cmd::Wrap => {
                self.set.wrap = !self.set.wrap;
                self.setting();
            }
            Cmd::Numbers => {
                self.set.numbers = !self.set.numbers;
                self.setting();
            }
            Cmd::Font => {
                let family = self.family.clone();
                if self.env.live && crate::shell::font(self.hwnd, &mut self.set, &family) {
                    self.setting();
                }
            }
            Cmd::ZoomIn => self.zoom(i64::from(self.set.zoom) + 10),
            Cmd::ZoomOut => self.zoom(i64::from(self.set.zoom) - 10),
            Cmd::ZoomReset => self.zoom(100),
            Cmd::Enc(e) => self.doc().set_enc(e),
            Cmd::Eol(e) => self.doc().set_eol(e, now),
        }
        cx.focus(TEXT);
    }
    fn add_empty(&mut self) {
        self.docs.push(Doc::new(self.next_id));
        self.next_id += 1;
        self.cur = self.docs.len() - 1;
        self.switched();
    }

    /// The menu of item `id`, under (or over) it.
    fn open_menu(&mut self, id: Id, cx: &mut Cx) {
        let sep = MenuItem::sep;
        let (undo, redo, sel, hits) = {
            let hits = !self.find.hits.is_empty();
            let d = self.doc();
            (d.hist.can_undo(), d.hist.can_redo(), !d.ed.selection().is_empty(), hits)
        };
        let print = t!("Печать…", "Print…", ja: "印刷…", pt: "Imprimir…", zh: "打印…");
        let items = match id {
            FILE => vec![
                Cmd::New.row(t!("Новая вкладка", "New tab", ja: "新しいタブ", pt: "Nova guia", zh: "新建标签页"), "Ctrl+N"),
                Cmd::Open.row(t!("Открыть…", "Open…", ja: "開く…", pt: "Abrir…", zh: "打开…"), "Ctrl+O"),
                sep(),
                Cmd::Save.row(t!("Сохранить", "Save", ja: "保存", pt: "Salvar", zh: "保存"), "Ctrl+S"),
                Cmd::SaveAs.row(t!("Сохранить как…", "Save as…", ja: "名前を付けて保存…", pt: "Salvar como…", zh: "另存为…"), "Ctrl+Shift+S"),
                Cmd::Print.row(print, "Ctrl+P"),
                sep(),
                Cmd::CloseTab.row(t!("Закрыть вкладку", "Close tab", ja: "タブを閉じる", pt: "Fechar guia", zh: "关闭标签页"), "Ctrl+W"),
                Cmd::Exit.row(t!("Выход", "Exit", ja: "終了", pt: "Sair", zh: "退出"), "Alt+F4"),
            ],
            EDIT | TEXT => {
                let mut v = vec![
                    Cmd::Undo.row(t!("Отменить", "Undo", ja: "元に戻す", pt: "Desfazer", zh: "撤销"), "Ctrl+Z").disabled(!undo),
                    Cmd::Redo.row(t!("Повторить", "Redo", ja: "やり直し", pt: "Refazer", zh: "重做"), "Ctrl+Y").disabled(!redo),
                    sep(),
                    Cmd::Cut.row(t!("Вырезать", "Cut", ja: "切り取り", pt: "Recortar", zh: "剪切"), "Ctrl+X").disabled(!sel),
                    Cmd::Copy.row(t!("Копировать", "Copy", ja: "コピー", pt: "Copiar", zh: "复制"), "Ctrl+C").disabled(!sel),
                    Cmd::Paste.row(t!("Вставить", "Paste", ja: "貼り付け", pt: "Colar", zh: "粘贴"), "Ctrl+V"),
                    sep(),
                ];
                if id == EDIT {
                    v.extend([
                        Cmd::Find.row(t!("Найти…", "Find…", ja: "検索…", pt: "Localizar…", zh: "查找…"), "Ctrl+F"),
                        Cmd::FindNext.row(t!("Найти далее", "Find next", ja: "次を検索", pt: "Localizar próxima", zh: "查找下一个"), "F3").disabled(!hits),
                        Cmd::Replace.row(t!("Заменить…", "Replace…", ja: "置換…", pt: "Substituir…", zh: "替换…"), "Ctrl+H"),
                        Cmd::GoTo.row(t!("Перейти к строке…", "Go to line…", ja: "行へ移動…", pt: "Ir para a linha…", zh: "转到行…"), "Ctrl+G"),
                        sep(),
                    ]);
                }
                v.push(Cmd::SelectAll.row(t!("Выделить всё", "Select all", ja: "すべて選択", pt: "Selecionar tudo", zh: "全选"), "Ctrl+A"));
                v
            }
            VIEW => vec![
                Cmd::Wrap.row(t!("Перенос строк", "Word wrap", ja: "右端での折り返し", pt: "Quebra de linha", zh: "自动换行"), "Alt+Z").radio(self.set.wrap),
                Cmd::Numbers.row(t!("Номера строк", "Line numbers", ja: "行番号", pt: "Números de linha", zh: "行号"), "").radio(self.set.numbers),
                sep(),
                Cmd::Font.row(t!("Шрифт…", "Font…", ja: "フォント…", pt: "Fonte…", zh: "字体…"), ""),
                sep(),
                Cmd::ZoomIn.row(t!("Увеличить", "Zoom in", ja: "拡大", pt: "Ampliar", zh: "放大"), "Ctrl++"),
                Cmd::ZoomOut.row(t!("Уменьшить", "Zoom out", ja: "縮小", pt: "Reduzir", zh: "缩小"), "Ctrl+−"),
                Cmd::ZoomReset.row(t!("Сбросить масштаб", "Reset zoom", ja: "ズームをリセット", pt: "Redefinir zoom", zh: "重置缩放"), "Ctrl+0"),
            ],
            ENC => {
                let now = self.doc().format.enc;
                Enc::ALL.iter().map(|&e| Cmd::Enc(e).row(e.name(), "").radio(e == now)).collect()
            }
            EOL => {
                let now = self.doc().eol;
                [Eol::Crlf, Eol::Lf].iter().map(|&e| Cmd::Eol(e).row(e.name(), "").radio(e == now)).collect()
            }
            _ => return,
        };
        let at = self.menu_anchor(id, cx);
        cx.menu(T_CMD, items, at);
    }

    /// A key of the text. False: nobody's here.
    fn text_key(&mut self, vk: u32, m: Mods, alt: bool) -> bool {
        let ctrl = m.ctrl && !alt;
        let now = now_ms();
        let go = match vk {
            0x25 if ctrl => Move::WordLeft,
            0x25 => Move::Left,
            0x27 if ctrl => Move::WordRight,
            0x27 => Move::Right,
            0x26 | 0x28 if ctrl => {
                let dy = self.style().line * if vk == 0x26 { -1.0 } else { 1.0 };
                let d = self.doc();
                d.ed.scroll(&d.buf, dy);
                return true;
            }
            0x26 => Move::Up,
            0x28 => Move::Down,
            0x21 => Move::PageUp,
            0x22 => Move::PageDown,
            0x24 if ctrl => Move::Top,
            0x24 => Move::Home,
            0x23 if ctrl => Move::Bottom,
            0x23 => Move::End,
            0x08 => {
                self.doc().erase(false, ctrl, now);
                return true;
            }
            0x2E => {
                self.doc().erase(true, ctrl, now);
                return true;
            }
            0x0D => {
                self.doc().enter(now);
                return true;
            }
            0x09 if !ctrl && !alt => {
                if !m.shift {
                    self.doc().insert(&[9], Kind::Other, now);
                }
                return true;
            }
            0x20 => return true, // the blank comes as text
            _ => return false,
        };
        let d = self.doc();
        d.hist.seal();
        d.ed.go(&d.buf, go, m.shift);
        true
    }

    /// The field that has the keyboard.
    fn field(&mut self, focus: Option<Id>) -> Option<&mut TextField> {
        match focus {
            Some(FIND) => Some(&mut self.find.what),
            Some(WITH) => Some(&mut self.find.with),
            Some(LINE) => Some(&mut self.find.line),
            _ => None,
        }
    }
    fn in_text(&self, focus: Option<Id>) -> bool {
        !self.quiet && matches!(focus, None | Some(TEXT))
    }
}

impl App for View {
    fn title(&self) -> String {
        let d = &self.docs[self.cur];
        let app = t!("Блокнот", "Notepad", ja: "メモ帳", pt: "Bloco de Notas", zh: "记事本");
        format!("{}{} — {app}", if d.dirty() { "● " } else { "" }, d.name())
    }
    fn min_size(&self) -> (f32, f32) {
        (480.0, 320.0)
    }
    fn caption_height(&self) -> f32 {
        draw::TITLE
    }
    fn draw(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
        if let Some(flow)=&mut self.picker {
            let (w,h)=f.size;
            let title=Rect::new(0.0,0.0,w,draw::TITLE);
            c.fill(title,0.0,winrust_ui::widgets::look::MENU_SOLID);
            let right=winrust_ui::widgets::caption::window_buttons(c,f,title);
            c.text_fit("Notepad",Rect::new(14.0,0.0,(right-28.0).max(1.0),draw::TITLE),winrust_ui::widgets::look::BODY,winrust_ui::widgets::look::T1,winrust_ui::gfx::Align::Start);
            flow.picker.draw(c,f,Rect::new(0.0,draw::TITLE,w,h-draw::TITLE));
        } else { self.paint(c, f); }
    }
    fn start(&mut self, hwnd: isize) {
        self.hwnd = hwnd;
        if self.env.live {
            winrust_ui::window::post(hwnd, M_START, 0, 0);
        }
    }

    fn down(&mut self, id: Id, b: Button, x: f32, y: f32, cx: &mut Cx) {
        if let Some(flow)=&mut self.picker { if b==Button::Left {flow.picker.down(id,x,cx);} return; }
        let now = now_ms();
        if let Some(t) = self.field(Some(id)) {
            t.mouse_down(x, cx.mods.shift, now);
            return;
        }
        let d = &mut self.docs[self.cur];
        match id {
            TEXT if b == Button::Right => {
                // outside the selection the caret goes there first, as everywhere
                let (p, _) = d.ed.hit(&d.buf, x, y);
                if !d.ed.selection().contains(&p) {
                    d.ed.point(&d.buf, x, y, false);
                }
            }
            TEXT if b == Button::Left => {
                d.hist.seal();
                let (t, px, py, n) = self.press;
                // SAFETY: a plain query.
                let quick = now - t <= u64::from(unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() });
                let n = if quick && (x - px).abs() < 4.0 && (y - py).abs() < 4.0 { n % 3 + 1 } else { 1 };
                self.press = (now, x, y, n);
                let gutter = x < draw::gutter(self.set.numbers, self.set.zoom, d.buf.lines()) - 8.0;
                self.by = if gutter { 3 } else { n };
                let (p, _) = d.ed.hit(&d.buf, x, y);
                match self.by {
                    1 => d.ed.point(&d.buf, x, y, cx.mods.shift),
                    2 => {
                        self.unit = d.ed.word_at(&d.buf, p);
                        d.ed.select(self.unit.start, self.unit.end);
                    }
                    _ => {
                        self.unit = d.buf.start_of_line(p)..d.buf.end_of_line(p).1;
                        d.ed.select(self.unit.start, self.unit.end);
                    }
                }
            }
            _ if id == TEXT + 1 => d.ed.bar_down(&d.buf, y),
            _ if id == TEXT + 2 => d.ed.slide_to(x),
            _ => {}
        }
        cx.invalidate();
    }
    fn drag(&mut self, id: Id, x: f32, y: f32, cx: &mut Cx) {
        if let Some(flow)=&mut self.picker { flow.picker.drag(id,x,cx); return; }
        if let Some(t) = self.field(Some(id)) {
            t.mouse_drag(x, now_ms());
            return;
        }
        match id {
            TEXT => {
                self.pull = Some((x, y));
                self.drag_text(x, y);
                self.arm(cx);
            }
            _ if id == TEXT + 1 => {
                let d = self.doc();
                d.ed.bar_drag(&d.buf, y);
            }
            _ if id == TEXT + 2 => self.doc().ed.slide_to(x),
            _ => {}
        }
        cx.invalidate();
    }
    fn release(&mut self, id: Id, cx: &mut Cx) {
        if let Some(flow)=&mut self.picker { flow.picker.release(id); return; }
        self.pull = None;
        if let Some(t) = self.field(Some(id)) {
            t.mouse_up();
        }
        self.arm(cx);
    }

    fn click(&mut self, id: Id, b: Button, x: f32, y: f32, cx: &mut Cx) {
        if let Some(flow)=&mut self.picker { let choice=flow.picker.click(id,b,cx); if let Some(choice)=choice { self.finish_picker(choice,cx); } self.arm(cx); return; }
        if id >= TAB {
            let (i, x) = (((id - TAB) / 2) as usize, (id - TAB) % 2 == 1);
            match b {
                Button::Left if !x => self.show(i),
                Button::Left | Button::Middle => self.close_tab(i, cx),
                Button::Right => {}
            }
            cx.focus(TEXT);
            return self.sync(cx);
        }
        if b == Button::Right {
            if id == TEXT {
                self.open_menu(TEXT, cx);
            } else if matches!(id, FIND | WITH | LINE) {
                cx.focus(id);
            }
            let _ = (x, y);
            return;
        }
        if b != Button::Left {
            return;
        }
        match id {
            FILE | EDIT | VIEW | ENC | EOL => {
                self.open_menu(id, cx);
                if !self.quiet {
                    cx.focus(TEXT);
                }
            }
            NEW_TAB => self.run(Cmd::New, cx),
            POS => self.run(Cmd::GoTo, cx),
            ZOOM => self.run(Cmd::ZoomReset, cx),
            FIND_BTN if self.find.open && !self.find.goto => self.close_find(cx),
            FIND_BTN => self.run(Cmd::Find, cx),
            _ => self.panel_click(id, cx),
        }
        self.sync(cx);
    }

    fn wheel(&mut self, id: Option<Id>, dx: f32, dy: f32, m: Mods, cx: &mut Cx) {
        if let Some(flow)=&mut self.picker { flow.picker.wheel(dy,cx); return; }
        if m.ctrl {
            if dy != 0.0 {
                self.zoom(i64::from(self.set.zoom) + if dy > 0.0 { 10 } else { -10 });
            }
        } else if id.is_some_and(|i| i >= TAB) {
            self.tabs_x -= dy * 96.0;
        } else if m.shift || dx != 0.0 {
            self.doc().ed.slide(if m.shift { -dy * 60.0 } else { dx * 60.0 });
        } else {
            self.glide.0 -= dy * 3.0 * self.style().line;
        }
        self.sync(cx);
    }

    fn key(&mut self, vk: u32, m: Mods, cx: &mut Cx) -> bool {
        if let Some(flow)=&mut self.picker { let (used,choice)=flow.picker.key(vk,m,cx); if let Some(choice)=choice { self.finish_picker(choice,cx); } self.arm(cx); return used; }
        let alt = cx.alt;
        let ctrl = m.ctrl && !alt;
        let focus = cx.focus;
        let ch = char::from_u32(vk).unwrap_or(' ');
        // the window's own keys, whatever has the keyboard
        let cmd = match (ch, ctrl, m.shift) {
            ('N' | 'T', true, false) => Some(Cmd::New),
            ('O', true, false) => Some(Cmd::Open),
            ('S', true, false) => Some(Cmd::Save),
            ('S', true, true) => Some(Cmd::SaveAs),
            ('P', true, false) => Some(Cmd::Print),
            ('W', true, false) => Some(Cmd::CloseTab),
            ('F', true, false) => Some(Cmd::Find),
            ('H', true, false) => Some(Cmd::Replace),
            ('G', true, false) => Some(Cmd::GoTo),
            ('0' | '\u{60}', true, false) => Some(Cmd::ZoomReset),
            // the plus of the main block and of the number block, then the minuses
            ('\u{BB}' | '\u{6B}', true, _) => Some(Cmd::ZoomIn),
            ('\u{BD}' | '\u{6D}', true, _) => Some(Cmd::ZoomOut),
            ('Z', false, false) if alt && !m.ctrl => Some(Cmd::Wrap),
            _ => None,
        };
        if let Some(c) = cmd {
            if !cx.repeat || matches!(c, Cmd::ZoomIn | Cmd::ZoomOut) {
                self.run(c, cx);
                self.sync(cx);
            }
            return true;
        }
        match vk {
            0x09 if ctrl => {
                let n = self.docs.len();
                self.show((self.cur + if m.shift { n - 1 } else { 1 }) % n);
                cx.focus(TEXT);
                self.sync(cx);
                return true;
            }
            0x72 => {
                // F3
                self.step_hit(!m.shift, cx);
                self.sync(cx);
                return true;
            }
            0x75 => {
                // F6: from the text to the buttons and back
                cx.focus(if self.in_text(focus) { FILE } else { TEXT });
                return true;
            }
            0x79 | 0x46 | 0x45 | 0x56 if (vk == 0x79 && !m.shift) || (alt && !m.ctrl) => {
                // F10, Alt+F, Alt+E, Alt+V
                self.open_menu(if vk == 0x45 { EDIT } else if vk == 0x56 { VIEW } else { FILE }, cx);
                return true;
            }
            0x5D | 0x79 if self.in_text(focus) => {
                self.open_menu(TEXT, cx);
                return true;
            }
            0x1B if self.find.open => {
                self.close_find(cx);
                self.sync(cx);
                return true;
            }
            _ => {}
        }
        if alt && !m.ctrl {
            return false;
        }
        if self.field(focus).is_some() {
            let id = focus.unwrap_or_default();
            let now = now_ms();
            let mut fake = self.env.clip.is_some().then(|| winrust_ui::widgets::field_model::MemClip(self.env.clip.clone()));
            let Some(t) = self.field(focus) else { return false };
            let ev = match &mut fake {
                Some(c) => t.key(vk, m, alt, now, c),
                None => field::key(t, cx, vk, m, now),
            };
            if let Some(c) = fake {
                self.env.clip = c.0;
            }
            match ev {
                Ev::Enter => self.field_enter(id, m.shift, cx),
                Ev::Edited => self.field_edited(id, cx),
                Ev::Ignored => return false,
                _ => {}
            }
            self.sync(cx);
            return true;
        }
        if !self.in_text(focus) {
            return false;
        }
        let cmd = match (ch, ctrl, m.shift) {
            ('Z', true, false) => Some(Cmd::Undo),
            ('Y', true, _) | ('Z', true, true) => Some(Cmd::Redo),
            ('X', true, _) | ('\u{2E}', false, true) => Some(Cmd::Cut),
            ('C', true, _) | ('\u{2D}', true, false) => Some(Cmd::Copy),
            ('V', true, _) | ('\u{2D}', false, true) => Some(Cmd::Paste),
            ('A', true, _) => Some(Cmd::SelectAll),
            _ => None,
        };
        if let Some(c) = cmd {
            self.run(c, cx);
        } else if !self.text_key(vk, m, alt) {
            return false;
        }
        self.sync(cx);
        true
    }

    fn text(&mut self, s: &str, cx: &mut Cx) {
        if let Some(flow)=&mut self.picker { flow.picker.text(s,cx); return; }
        let focus = cx.focus;
        if let Some(t) = self.field(focus) {
            let digits: String = s.chars().filter(char::is_ascii_digit).collect();
            field::text(t, if focus == Some(LINE) { &digits } else { s }, now_ms());
            self.field_edited(focus.unwrap_or_default(), cx);
        } else if self.in_text(focus) {
            self.doc().typed(s, now_ms());
        }
        self.sync(cx);
    }

    fn command(&mut self, tag: u32, choice: usize, cx: &mut Cx) {
        if self.picker.is_some() { return; }
        match tag {
            T_CMD => {
                if let Some(&c) = Cmd::ALL.get(choice) {
                    self.run(c, cx);
                }
            }
            T_ASK => self.answer(choice, cx),
            T_UNDO => {
                self.doc().undo(false);
            }
            T_RESTORE => self.restore(),
            _ => {}
        }
        self.sync(cx);
    }

    fn message(&mut self, msg: u32, _wp: usize, _lp: isize, cx: &mut Cx) {
        match msg {
            M_START => self.begin(cx),
            M_FOUND => self.found(cx),
            M_PRINTED => self.printed(cx),
            _ => {}
        }
        self.sync(cx);
    }
    fn copy_data(&mut self, tag: usize, data: &[u8], cx: &mut Cx) -> bool {
        if tag != crate::single::TAG || self.picker.is_some() {
            return false;
        }
        crate::single::bring_forward(self.hwnd);
        self.open_all(crate::single::unpack(data), cx);
        self.sync(cx);
        true
    }
    fn wake(&mut self, cx: &mut Cx) {
        if let Some(flow)=&mut self.picker { flow.picker.poll(cx); }
        if let Some((x, y)) = self.pull {
            self.drag_text(x, y);
            cx.invalidate();
        }
        if self.draft_at.is_some_and(|t| t <= now_ms()) {
            self.draft_at = None;
            self.write_drafts(false);
        }
        self.arm(cx);
    }

    fn drag_over(&mut self, _paths: &[String], _x: f32, _y: f32) -> bool {
        self.ask.is_none() && self.picker.is_none()
    }
    fn drag_effect(&self, _paths: &[String], _ctrl: bool) -> DropFx {
        DropFx::Copy
    }
    fn drop(&mut self, paths: Vec<String>, _x: f32, _y: f32, cx: &mut Cx) {
        if self.picker.is_some() { return; }
        self.open_all(paths.into_iter().map(PathBuf::from).collect(), cx);
        self.sync(cx);
    }

    fn close(&mut self, cx: &mut Cx) -> bool {
        if self.picker.is_some() { self.finish_picker(PickChoice::Cancel,cx); return false; }
        self.leave || (self.ask.is_none() && self.may_close(cx))
    }
    fn activate(&mut self, on: bool, cx: &mut Cx) {
        if on && self.picker.is_none() {
            self.check_files(cx);
        }
    }
    fn end_session(&mut self, _cx: &mut Cx) -> bool {
        self.write_drafts(true);
        true
    }
}

impl View {
    /// The pointer is at `(x, y)` with the button held since a press on the text; above or below the text it scrolls.
    fn drag_text(&mut self, x: f32, y: f32) {
        let (by, unit, r) = (self.by, self.unit.clone(), self.text_rect());
        let d = &mut self.docs[self.cur];
        let out = if y < r.y { y - r.y } else { (y - r.y - r.h).max(0.0) };
        if out != 0.0 {
            d.ed.scroll(&d.buf, out.clamp(-60.0, 60.0));
        }
        let y = y.clamp(r.y, r.y + r.h - 1.0);
        if by == 1 {
            return d.ed.point(&d.buf, x, y, true);
        }
        let (p, _) = d.ed.hit(&d.buf, x, y);
        let here = if by == 2 { d.ed.word_at(&d.buf, p) } else { d.buf.start_of_line(p)..d.buf.end_of_line(p).1 };
        if p < unit.start {
            d.ed.select(unit.end, here.start);
        } else {
            d.ed.select(unit.start, here.end.max(unit.end));
        }
    }

    fn put(&mut self, ask: Ask, d: Dialog, cx: &mut Cx) {
        self.ask = Some(ask);
        cx.dialog(T_ASK, d);
    }

    /// The text's part of the window.
    fn text_rect(&self) -> Rect {
        self.find.text
    }
}
