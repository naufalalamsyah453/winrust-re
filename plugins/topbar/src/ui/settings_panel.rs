//! The bar settings panel (the gear on the bar), drawn like the Obsidian mockup's `Bar settings`: a 392 px glass panel. Its
//! first page is a hub: a search over every setting, the theme cards, accent dots and the Appearance control, eight tiles that
//! each say in a line what their page holds, and Updates and Troubleshooting under them. The six pages of switches (bar layout,
//! widgets and tray, windows, shortcuts, Windows integration, troubleshooting) are one list of categories ([`Cat`]): a page
//! draws its category's groups, and the search draws the rows it finds, grouped by page, which switch where they are found.
//! Colours, templates, the language and the updates keep pages of their own.
//!
//! The panel keeps to the corner above the bar and changes size with its page (`resized`); the page changes with the mockup's
//! `pgF`/`pgB` slide, the first page's blocks rise in one after another (`bsiIn`), and the panel itself opens and closes with the
//! `bsIn`/`bsOut` reveal out of the gear. Choices go straight to `winrust_common::style` (the bar and every other WinRust
//! window follow); what needs the bar itself (a repaint, tiling, a restart, a toast) goes through [`Act`].
//!
//! Layout is built as a list of [`Item`]s (geometry and content, no drawing), so the same numbers serve the size, the hit test
//! and the painting. Every number is the mockup's own, measured from its DOM.

use winrust_common::style::{self, Accent, Anim, ModePref, Side, Style, Theme, pal};
use winrust_common::{Lang, lang};
use winrust_ui::widgets::look;

use super::anim::{self, EASE, SNAP, SPRING};
use super::gfx::{Align, Canvas, Font, Gfx, Picture, Rect, Rgba};
use super::icons;
use super::panel::{Along, Button, Content, Cx, Dir, Entry, Exit, Frame, Id, Inset, Look, Place, Rise, Shadow};

mod paint;
use paint::*;
pub(crate) use paint::switch;

const W: f32 = 392.0;
const PAD: f32 = 8.0;
/// The width of what sits inside the panel's padding.
const CW: f32 = W - 2.0 * PAD;
/// Height of the main page: the panel opens on it (the reveal's clip is measured from it).
const MAIN_H: f32 = 643.0;

const INK: Rgba = Rgba::css(236, 238, 244, 1.0);
const DIM: Rgba = Rgba::css(138, 144, 162, 1.0);
const SOFT: Rgba = Rgba::css(163, 169, 184, 1.0);
/// The text of a destructive row (`--dangerT`): pink on the dark style, a deep red on the light one.
const BAD: Rgba = Rgba::pair(0xff8a8f, 0xc8333a);
const RED: Rgba = Rgba::css(229, 72, 77, 1.0);
const GREEN: Rgba = Rgba::css(76, 195, 138, 1.0);
const GREEN_INK: Rgba = Rgba::pair(0x7fe0ad, 0x18804d); // the green of "Up to date": lighter on dark, deeper on light

const BODY: Font = Font::new(13.0, 400);
/// The Appearance control: 2 px padding and three 86 px options.
const AP_W: f32 = 86.0;
const APPEARANCE_W: f32 = 4.0 + 3.0 * AP_W;
const MEDIUM: Font = Font::new(13.0, 500);
const SMALL: Font = Font::new(12.0, 400);
const LABEL: Font = Font::new(12.0, 500);
/// A key of a shortcut (`.bkb`).
const KBD: Font = Font::new(11.5, 500);

const PALETTE: &str = "M12 21a9 9 0 1 1 9-9c0 2-1.5 3-3 3h-2a2 2 0 0 0-1.5 3.3A2 2 0 0 1 12 21zM7.5 11h.01M10 7.5h.01M14.5 7.5h.01";
const GRID: &str = "M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z";
const GLOBE: &str = "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM3 12h18M12 3c2.5 2.6 3.7 5.6 3.7 9s-1.2 6.4-3.7 9c-2.5-2.6-3.7-5.6-3.7-9S9.5 5.6 12 3z";
const BAR_ICON: &str = "M3 5h18v14H3zM3 15h18";
const TILE_ICON: &str = "M4 4h7v16H4zM14 4h6v7h-6zM14 14h6v6h-6z";
const WIDGETS: &str = "M3 17l4-6 4 3 4-7 6 8M3 20h18";
const KEYS: &str = "M3 7h18v10H3zM7 11h.01M11 11h.01M15 11h.01M8 14h8";
const SYSTEM: &str = "M4 5l7-1v7H4zM13 3.7l7-1V11h-7zM4 13h7v7l-7-1zM13 13h7v8.3l-7-1z";
const HELP: &str = "M14.5 6.5a4 4 0 0 0-5.3 5.3L4 17v3h3l5.2-5.2a4 4 0 0 0 5.3-5.3L15 12l-3-3z";
const SEARCH: &str = "M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14zM20 20l-4-4";
const DOWNLOAD: &str = "M12 4v11M7 10.5l5 5 5-5M5 20h14";
const RESET: &str = "M3 12a9 9 0 1 0 3-6.7M3 4v5h5";
const CHEVRON: &str = "M9 6l6 6-6 6";
const BACK_ARROW: &str = "M15 5l-7 7 7 7";
const CHECK: &str = "M5 12.5l4.5 4.5L19 7.5";
const SUN: &str = "M12 16a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4";
const MOON: &str = "M20 14.5A8 8 0 1 1 9.5 4 6.5 6.5 0 0 0 20 14.5z";
const TRASH: &str = "M5 7h14M10 7V4h4v3M7 7l1 13h8l1-13";
const PLUS: &str = "M12 5v14M5 12h14";
const CROSS: &str = "M7 7l10 10M17 7L7 17";
const FILE: &str = "M7 3h7l4 4v14H7zM14 3v4h4M10 12h5M10 16h5";
const REFRESH: &str = "M20 12a8 8 0 1 1-2.5-5.8M20 4v5h-5";
const SHIELD: &str = "M12 3l7 3v5c0 5-3 8-7 10-4-2-7-5-7-10V6zM9 12l2 2 4-4";
const SPIN_ARC: &str = "M12 3a9 9 0 0 1 9 9";
const NEWS_FOLDER: &str = "M3.5 7.5V18h17V9h-9l-2-2h-6z";
const NEWS_GRID: &str = "M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z";
const NEWS_SMILE: &str = "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM8.5 14a4.5 4.5 0 0 0 7 0M9 9.5h.01M15 9.5h.01";
const NEWS_SHIELD: &str = "M12 3l8 3v6c0 5-3.5 8-8 9-4.5-1-8-4-8-9V6z";

/// The twelve chips of a colour row.
const CHIPS: [u32; 12] = [0x14151b, 0x0b0d14, 0x1d1e24, 0x2a2b33, 0xeceef4, 0xffffff, 0xa3a9b8, 0x62a0ea, 0x5bc8af, 0xc0a5f5, 0xffa348, 0xf08aa6];
const OPACITIES: [u8; 5] = [100, 85, 70, 55, 40];

// ids of what can be hovered and clicked
const BACK: i32 = 1;
const THEME: i32 = 10;
const ACCENT: i32 = 20;
const GO_COLORS: i32 = 30;
const GO_TEMPLATES: i32 = 31;
const GO_LANG: i32 = 32;
const GO_LAYOUT: i32 = 33;
const TILE: i32 = 34;
const EDGE_SNAP: i32 = 1060;
const ASSIST: i32 = 1061;
const TILE_KEY: i32 = 1062;
const TILE_MODE: i32 = 1070;
const GO_WIDGETS: i32 = 35;
const GO_UPD: i32 = 36;
const GO_RESET: i32 = 37;
const GO_WINDOWS: i32 = 38;
const GO_KEYS: i32 = 39;
const GO_SYSTEM: i32 = 40;
const GO_HELP: i32 = 41;
/// The cross of the search field.
const CLEAR: i32 = 42;
const GO_BUTTONS: i32 = 43;
const START_ICON: i32 = 44;
const EMOJI_GIF: i32 = 45;
const FILE_ASSIST: i32 = 46;
const EMOJI_KEY: i32 = 47;
const EMOJI_CLICK: i32 = 48;
const COLOR_ROW: i32 = 100; // + row
const CHIP: i32 = 2000; // + row * 20 + chip (12 is "as in the theme")
const OPACITY: i32 = 300;
const RESET_COLORS: i32 = 320;
const TEMPLATE: i32 = 400; // + n, below MAX_TEMPLATES
const MAX_TEMPLATES: usize = 50; // the ids from TEMPLATE to SAVE: more rows would answer to Save, Delete and the Language rows
const SAVE: i32 = 450;
const DELETE: i32 = 451;
const FOLLOW: i32 = 460; // the light mode's template
const FOLLOW_DARK: i32 = FOLLOW + 1;
const FIXED: i32 = 462;
const LANG: i32 = 500;
const SIDE: i32 = 600;
const SIZE: i32 = 610;
const APPEARANCE: i32 = 670; // + 0 light, 1 dark, 2 auto
const BEHAVIOR: i32 = 620; // + a switch of `toggle`, below SWITCHES
const SWITCHES: i32 = 20;
const SHOW_ALL: i32 = 640;
const APPS_ON: i32 = 650; // + 0 all bars, 1 where the window is
const OTHER_BARS: i32 = 660; // + 0 like Windows 11, 1 the same as the main bar
const APP_ICON: i32 = 680; // + the place in `style::APP_ICON_SIZES`
const AUTOHIDE: i32 = 690; // + the place in `style::AutoHide::ALL`
const ISLAND: i32 = 693; // the Dynamic Island
const ISLAND_FOLD: i32 = 694; // its "fold to a thin line"
const START_HOME: i32 = 960;
const CAPTION_STYLE: i32 = 1030;
const WINDOW_MOTION: i32 = 1040;
const START_MOTION: i32 = 1080; // + 0 zoom, 1 slide up
const DESK_MENU: i32 = 1090; // + 0 full, 1 short list
const TRANSFER_ENGINE: i32 = 1050;
const SETTINGS_SCROLL: i32 = 980;
const SHOT_COPY: i32 = 990;
const REC_RES: i32 = 1000;
const REC_BITRATE: i32 = 1010;
const REC_INTERNAL: i32 = 1020;
const SHOT_NOTIFY: i32 = 1021;
const REC_NOTIFY: i32 = 1022;
const START_LAYOUT: i32 = 697; // + 0 fullscreen, 1 Windows 11
const ISLAND_SHAPE: i32 = 695; // + 0 island, 1 notch
const CANCEL: i32 = 700;
const YES: i32 = 701;
const ANIM: i32 = 820;
const ALT_SPACE: i32 = 840;
const OPEN_LOG: i32 = 830;
const RESTART: i32 = 831;
const CHECK_NOW: i32 = 900;
const AUTO_UPDATE: i32 = 901;
const REMOVE: i32 = 902;
const UNDO: i32 = 950;
const REMOVE_YES: i32 = 951;
/// Tween keys of things that are not hovered.
const PREVIEW: i32 = 9000;

/// The pages of the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Main,
    Colors,
    Templates,
    Lang,
    /// Where the bar is, its size, what it does and the bars of the other monitors.
    Layout,
    Buttons,
    Widgets,
    Windows,
    Keys,
    System,
    Help,
    Reset,
    Upd,
    Rollback,
}

impl Page {
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "main" => Self::Main,
            "colors" => Self::Colors,
            "templates" => Self::Templates,
            "lang" => Self::Lang,
            "layout" => Self::Layout,
            "buttons" => Self::Buttons,
            "widgets" => Self::Widgets,
            "windows" => Self::Windows,
            "keys" => Self::Keys,
            "system" => Self::System,
            "help" => Self::Help,
            "reset" => Self::Reset,
            "upd" => Self::Upd,
            "rollback" => Self::Rollback,
            _ => return None,
        })
    }
}

/// What the panel asks the bar to do (always after the click is over, with the panel still open).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    StartIcon,
    EmojiGif,
    /// The emoji picker's new shortcut, `modifiers << 8 | virtual key`.
    EmojiKey(u32),
    /// The emoji picker on a click in a text field, on or off.
    EmojiClick,
    FileAssist,
    /// The bar's look, size or side changed: repaint, move, and bring the panel along.
    Relook,
    /// The language changed.
    Language,
    /// Light, dark or auto was picked: the bar and whatever is open are painted again in the mode.
    Mode,
    /// Tile the open windows.
    Tile,
    OpenLog,
    Restart,
    /// Remove every plugin (the installer asks for its UAC prompt).
    Remove,
    /// Ask the updater for a new release.
    CheckUpdate,
    AutoUpdate(bool),
    /// Alt+Space opens the bar's search (true) or is left to the program in front (false).
    AltSpace(bool),
    /// A toast (the text of the mockup for that switch).
    Say(&'static str),
}

/// What the panel needs from the program around it.
pub struct Info {
    /// The installed WinRust version, `0.5.9`.
    pub version: String,
    /// Whether the updater's scheduled task is on; `None` when it is not there.
    pub auto: fn() -> Option<bool>,
    pub act: fn(Act),
    /// Whether the machine runs WinRust as its shell, has `rs-launcher` and the task manager installed (the Shortcuts and
    /// Integration pages show them; the installer changes them).
    pub system: fn() -> System,
    /// The file of the desktop wallpaper (empty when there is none): it goes under the previews.
    pub wallpaper: fn() -> String,
}

/// What the Shortcuts and Integration pages can tell about the machine.
#[derive(Clone, Copy, Debug, Default)]
pub struct System {
    pub shell: bool,
    pub tray: Option<bool>,
    /// Whether Alt+Space opens the bar's search (the switch on the Shortcuts page; the bar keeps it in a file).
    pub search_key: bool,
    pub taskmgr_key: bool,
    pub clipboard: bool,
    pub wsearch_off: Option<bool>,
    pub taskbar_hidden: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Upd {
    Idle,
    /// Checking since (`None` until the next frame stamps it).
    Busy(Option<u64>),
    Done(u64),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tone {
    Ink,
    Dim,
    Soft,
    Bad,
    Accent,
}

impl Tone {
    fn rgba(self, accent: Rgba) -> Rgba {
        match self {
            Self::Ink => INK,
            Self::Dim => DIM,
            Self::Soft => SOFT,
            Self::Bad => BAD,
            Self::Accent => accent,
        }
    }
}

#[derive(Clone, PartialEq)]
enum Val {
    None,
    Text(String),
}

#[derive(Clone)]
struct Row {
    icon: &'static str,
    label: String,
    /// A second line under the label (the path of the install log).
    sub: &'static str,
    val: Val,
    chevron: bool,
    danger: bool,
    /// The tick of "Tile the windows".
    check: bool,
}

impl Row {
    fn new(icon: &'static str, label: &str) -> Self {
        Self { icon, label: label.to_string(), sub: "", val: Val::None, chevron: false, danger: false, check: false }
    }

    fn val(self, val: Val) -> Self {
        Self { val, chevron: true, ..self }
    }

    fn chevron(self) -> Self {
        Self { chevron: true, ..self }
    }

    fn danger(self) -> Self {
        Self { danger: true, ..self }
    }
}

#[derive(Clone)]
enum K {
    Header,
    Text { s: String, font: Font, ink: Tone, align: Align },
    Rule(Rgba),
    Theme(Style),
    Dot(Accent),
    /// The Appearance row's three-way control (Light, Dark, Auto); its options are `K::Hit` areas.
    Appearance,
    Row(Row),
    Back,
    ColorRow { i: usize, open: bool },
    Chip { i: usize, hex: u32 },
    ChipReset(&'static str),
    Seg { labels: Vec<String>, cur: usize, base: i32 },
    /// An option of a segmented control (hit area only).
    Hit,
    /// A switch of a group: the label and the line under it as they wrap, the keys of a shortcut before the switch.
    Switch { label: Vec<String>, sub: Vec<String>, kbd: &'static [&'static str], on: bool, off: bool },
    /// The search field of the main page and what is typed in it.
    Search(String),
    /// A tile of the main page: a page's name and what it holds now (`dots`: the three colours of the bar instead).
    Tile { icon: &'static str, label: &'static str, sum: String, dots: bool },
    /// Updates and Troubleshooting under the tiles.
    Foot { icon: &'static str, label: &'static str, version: Option<String> },
    /// The icon tile, title and subtitle of a page of switches.
    PageHead { icon: &'static str, title: &'static str, sub: &'static str },
    /// The card a group's rows stand on.
    Grp,
    Preview,
    Template { name: String, sub: String, th: usize, del: bool },
    Note(String),
    Action { icon: &'static str, label: String, ink: Tone, h: f32 },
    LangRow { code: &'static str, name: &'static str, on: bool },
    Badge(&'static str),
    Button { label: String, red: bool },
    Hero { when: String },
    Card,
    UpdToggle { label: String, sub: Vec<String>, on: Option<bool> },
    Signed { label: String, sub: Vec<String> },
    NewsHead,
    News { icon: &'static str, title: String, sub: Vec<String>, first: bool },
    Remove(String),
}

/// A row of a page of switches, and of what the search finds.
#[derive(Clone)]
enum R {
    /// `id` 0: not something the bar can change, shown as the machine has it and greyed out.
    Sw { id: i32, label: &'static str, sub: &'static str, kbd: &'static [&'static str], on: bool },
    Seg { base: i32, label: &'static str, opts: Vec<&'static str>, cur: usize },
    Link(i32, Row),
}

/// A switch without a shortcut.
fn sw(id: i32, label: &'static str, sub: &'static str, on: bool) -> R {
    R::Sw { id, label, sub, kbd: &[], on }
}

struct Grp {
    title: &'static str,
    rows: Vec<R>,
}

/// A page of switches: its tile on the main page (`short`, `sum`), its head and its groups.
struct Cat {
    page: Page,
    go: i32,
    icon: &'static str,
    short: &'static str,
    title: &'static str,
    sub: &'static str,
    sum: String,
    groups: Vec<Grp>,
}

#[derive(Clone)]
struct Item {
    id: i32,
    r: Rect,
    /// The `.bsi` child of the main page this belongs to; the others do not rise.
    stage: u8,
    k: K,
}

struct B {
    items: Vec<Item>,
    stage: u8,
}

const NO_STAGE: u8 = 255;

impl B {
    fn put(&mut self, id: i32, r: Rect, k: K) {
        self.items.push(Item { id, r, stage: self.stage, k });
    }

    fn text(&mut self, r: Rect, s: impl Into<String>, font: Font, ink: Tone) {
        self.put(0, r, K::Text { s: s.into(), font, ink, align: Align::Start });
    }
}

type Measure<'a> = &'a mut dyn FnMut(&str, Font) -> f32;

/// Breaks `s` into lines no wider than `w`: at spaces, or between letters when a word is too long (Chinese, Japanese).
fn wrap(m: Measure<'_>, s: &str, f: Font, w: f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in s.split_inclusive(' ') {
        if m(&(cur.clone() + word), f) <= w + 0.01 || cur.is_empty() && m(word, f) <= w {
            cur.push_str(word);
            continue;
        }
        if !cur.is_empty() {
            lines.push(cur.trim_end().to_string());
            cur.clear();
        }
        for ch in word.chars() {
            let mut next = cur.clone();
            next.push(ch);
            if m(next.trim_end(), f) > w && !cur.is_empty() {
                lines.push(cur.trim_end().to_string());
                cur = ch.to_string();
            } else {
                cur = next;
            }
        }
    }
    if !cur.is_empty() {
        lines.push(cur.trim_end().to_string());
    }
    lines
}

/// The panel's own sub-page animation and rise delays.
const RISE_DELAYS: [u32; 12] = [0, 30, 60, 85, 105, 0, 0, 0, 0, 0, 0, 0];

/// The wallpaper under the previews, made once for each of the three boxes it fills (`object-fit: cover`).
struct Walls {
    path: String,
    card: Option<Picture>,
    thumb: Option<Picture>,
    preview: Option<Picture>,
}

/// The boxes of the previews: a theme card, a template's thumbnail, the bar page's preview (width, height).
const CARD: (f32, f32) = ((CW - 8.0 - 16.0) / 3.0, 64.0);
const THUMB: (f32, f32) = (44.0, 28.0);
const PREVIEW_BOX: (f32, f32) = (CW, 112.0);

pub struct SettingsPanel {
    info: Info,
    walls: Option<Walls>,
    page: Page,
    /// How the page arrived: `Some(true)` forward (`pgF`), `Some(false)` back (`pgB`), `None` it was the first one.
    dir: Option<bool>,
    /// When the page was mounted (`None` until the next frame stamps it).
    page_at: Option<u64>,
    open: Option<usize>,
    open_at: Option<u64>,
    del: bool,
    themes: Vec<Theme>,
    /// The "Follow Windows" rows of the templates page.
    follow: style::Follow,
    tiled: bool,
    choosing_key: bool,
    /// The emoji picker's shortcut is being recorded.
    choosing_emoji: bool,
    upd: Upd,
    /// What the updater says it is doing (`winrust_common::update_progress`), read while a check runs and kept for its result.
    prog: Option<winrust_common::update_progress::Progress>,
    prog_read: u64,
    /// When "Check now" was pressed (Unix milliseconds): a progress file from before it is an earlier run's.
    click_unix: u64,
    /// What is typed in the search field of the main page.
    query: String,
    items: Vec<Item>,
    size: (f32, f32),
    height_limit: f32,
    content_height: f32,
    scroll: f32,
    sys: System,
    /// What the layout was made for: the language (texts), so a new language relays out.
    built: Option<(Page, Lang, bool)>,
}

impl SettingsPanel {
    #[must_use]
    pub fn new(info: Info, themes: Vec<Theme>, page: Page) -> Self {
        let sys = (info.system)();
        Self {
            info,
            walls: None,
            page,
            dir: None,
            page_at: None,
            open: None,
            open_at: None,
            del: false,
            themes,
            follow: style::follow(),
            tiled: false,
            choosing_key: false,
            choosing_emoji: false,
            upd: Upd::Idle,
            prog: None,
            prog_read: 0,
            click_unix: 0,
            query: String::new(),
            items: Vec::new(),
            size: (W, MAIN_H),
            height_limit: f32::INFINITY,
            content_height: MAIN_H,
            scroll: 0.0,
            sys,
            built: None,
        }
    }

    /// For the renderer: the state a page shows in the mockup's screenshots.
    pub fn show(&mut self, open: Option<usize>, upd: Upd, tiled: bool, del: bool, dir: Option<bool>) {
        self.dir = dir;
        self.open = open;
        self.upd = upd;
        if upd == Upd::Idle { self.prog = None; }
        self.tiled = tiled;
        self.del = del;
    }

    /// For the renderer and the tests: the "Follow Windows" rows hold these templates, whatever the settings say.
    #[must_use]
    pub fn following(mut self, light: &str, dark: &str) -> Self {
        self.follow = style::Follow::of(light, dark);
        self
    }

    /// For the renderer: the main page with `q` typed in its search field.
    #[must_use]
    pub fn typed(mut self, q: &str) -> Self {
        self.query = q.to_string();
        self
    }

    fn scrollbar(&self) -> Option<(Rect, Rect)> {
        if self.content_height <= self.size.1 || self.size.1 < 20.0 { return None; }
        let track = Rect::new(W - 7.0, 6.0, 5.0, self.size.1 - 12.0);
        let h = (track.h * self.size.1 / self.content_height).clamp(12.0_f32.min(track.h), track.h);
        let y = track.y + (track.h - h) * self.scroll / (self.content_height - self.size.1);
        Some((track, Rect::new(track.x, y, track.w, h)))
    }

    fn go(&mut self, page: Page, forward: bool) {
        self.page = page;
        self.scroll = 0.0;
        self.query.clear();
        self.dir = Some(forward);
        self.page_at = None;
        self.open = None;
        self.del = false;
    }

    /// Loads the wallpaper for the three previews, unless the cached one is the file that is the wallpaper now.
    fn load_walls(&mut self, c: &mut Canvas<'_>) {
        let path = (self.info.wallpaper)();
        if self.walls.as_ref().is_some_and(|w| w.path == path) {
            return;
        }
        let mut load = |(w, h): (f32, f32)| if path.is_empty() { None } else { c.image(&path, w, h) };
        self.walls = Some(Walls { card: load(CARD), thumb: load(THUMB), preview: load(PREVIEW_BOX), path: path.clone() });
    }

    fn say(&self, cx: &mut Cx, text: &'static str) {
        let act = self.info.act;
        cx.run(move || {
            act(Act::Relook);
            act(Act::Say(text));
        });
    }

    fn relook(&self, cx: &mut Cx) {
        let act = self.info.act;
        cx.run(move || act(Act::Relook));
    }

    // ----------------------------------------------------------------------------------------------------------------
    // layout

    fn build(&self, m: Measure<'_>) -> (Vec<Item>, f32) {
        let mut b = B { items: Vec::new(), stage: NO_STAGE };
        let h = match self.page {
            Page::Main => self.main_page(&mut b, m),
            Page::Colors => self.colors_page(&mut b, m),
            Page::Templates => self.templates_page(&mut b, m),
            Page::Lang => self.lang_page(&mut b, m),
            Page::Layout | Page::Buttons | Page::Widgets | Page::Windows | Page::Keys | Page::System | Page::Help => self.cat_page(&mut b, m),
            Page::Reset => self.confirm_page(&mut b, m, RESET, true),
            Page::Rollback => self.confirm_page(&mut b, m, TRASH, false),
            Page::Upd => self.upd_page(&mut b, m),
        };
        (b.items, h)
    }

    /// The back button and the page title; returns the y below them.
    fn head(&self, b: &mut B, m: Measure<'_>, title: &str, sub: &str) -> f32 {
        let back = t!("Назад", "Back", ja: "戻る", pt: "Voltar", zh: "返回");
        let w = 6.0 + 16.0 + 8.0 + m(back, BODY).ceil() + 10.0;
        b.put(BACK, Rect::new(PAD, PAD, w, 36.0), K::Back);
        b.text(Rect::new(18.0, 48.0, 356.0, 19.0), title, Font::new(15.0, 600), Tone::Ink);
        b.text(Rect::new(18.0, 69.0, 356.0, 15.0), sub, SMALL, Tone::Dim);
        94.0
    }

    /// A 40 px row at `y`; returns the y under it.
    fn row(b: &mut B, id: i32, y: f32, row: Row) -> f32 {
        b.put(id, Rect::new(PAD, y, CW, 40.0), K::Row(row));
        y + 40.0
    }

    fn main_page(&self, b: &mut B, m: Measure<'_>) -> f32 {
        b.stage = 0;
        b.put(0, Rect::new(PAD, PAD, CW, 60.0), K::Header);
        b.stage = 1;
        // `.bsq`: 36 high, 6 from the panel's padding; its cross is 24 px, 6 from the field's right edge
        b.put(0, Rect::new(14.0, 68.0, 364.0, 36.0), K::Search(self.query.clone()));
        if !self.query.is_empty() {
            b.put(CLEAR, Rect::new(348.0, 74.0, 24.0, 24.0), K::Hit);
        }
        let q = self.query.trim().to_lowercase();
        if !q.is_empty() {
            // what the search found stands in place of the hub, and does not rise
            b.stage = NO_STAGE;
            let found = self.found(&q);
            if found.is_empty() {
                let none = tf!("Ничего не нашлось по запросу «{}». Попробуйте другое слово.", "No setting matches “{}”. Try another word.", ja: "「{}」に一致する設定はありません。別の言葉をお試しください。", pt: "Nenhuma configuração corresponde a “{}”. Tente outra palavra.", zh: "没有与“{}”匹配的设置。请换个词试试。", self.query.trim());
                let mut y = 116.0 + 36.0;
                for line in wrap(m, &none, BODY, CW - 40.0) {
                    b.put(0, Rect::new(PAD + 20.0, y, CW - 40.0, 19.5), K::Text { s: line, font: BODY, ink: Tone::Dim, align: Align::Center });
                    y += 19.5;
                }
                return y + 40.0 + 4.0 + PAD;
            }
            return Self::groups(b, m, 116.0, &found) + 4.0 + PAD;
        }
        b.stage = 2;
        let (look, theme) = (t!("Внешний вид", "Look", ja: "外観", pt: "Aparência", zh: "外观"), t!("Тема", "Theme", ja: "テーマ", pt: "Tema", zh: "主题"));
        b.text(Rect::new(18.0, 116.0, 340.0, 15.0), format!("{look} · {theme}"), LABEL, Tone::Dim);
        b.stage = 3;
        let cw = CARD.0;
        for (i, _) in style::ALL.iter().enumerate() {
            b.put(THEME + i as i32, Rect::new(12.0 + i as f32 * (cw + 8.0), 139.0, cw, 85.0), K::Theme(style::ALL[i]));
        }
        b.stage = 4;
        b.text(Rect::new(18.0, 243.0, 120.0, 16.0), t!("Акцент", "Accent", ja: "アクセント", pt: "Destaque", zh: "强调色"), MEDIUM, Tone::Ink);
        for (i, a) in Accent::ALL.iter().enumerate() {
            b.put(ACCENT + i as i32, Rect::new(220.0 + i as f32 * 32.0, 236.0, 30.0, 30.0), K::Dot(*a));
        }
        b.stage = 5;
        // Appearance: Light / Dark / Auto, a 262 x 32 control at the row's right (the design's `apRow`)
        b.text(Rect::new(18.0, 286.0, 96.0, 16.0), t!("Оформление", "Appearance", ja: "外観", pt: "Aparência", zh: "外观"), MEDIUM, Tone::Ink);
        let ap = Rect::new(W - PAD - 6.0 - APPEARANCE_W, 278.0, APPEARANCE_W, 32.0);
        b.put(0, ap, K::Appearance);
        for k in 0..3 {
            b.put(APPEARANCE + k, Rect::new(ap.x + 2.0 + k as f32 * AP_W, ap.y + 2.0, AP_W, 28.0), K::Hit);
        }
        b.stage = 6;
        b.put(0, Rect::new(18.0, 324.0, 356.0, 1.0), K::Rule(Rgba::white(0.07)));
        // the tiles: two columns of 183 x 58 with 6 between, 2 from the panel's padding
        b.stage = 7;
        let n = self.themes.len();
        let saved = if n > 0 {
            tf!("{} сохранено", "{} saved", ja: "{} 件保存済み", pt: "{} salvos", zh: "{} 个已保存", n)
        } else {
            t!("Сохранить свой вид", "Save your own look", ja: "外観を保存", pt: "Salve seu visual", zh: "保存自己的外观").to_string()
        };
        let mut tiles = vec![
            (GO_COLORS, PALETTE, t!("Цвета", "Colors", ja: "色", pt: "Cores", zh: "颜色"), String::new()),
            (GO_TEMPLATES, GRID, t!("Шаблоны", "Templates", ja: "テンプレート", pt: "Modelos", zh: "模板"), saved),
        ];
        tiles.extend(self.cats().into_iter().filter(|c| c.page != Page::Help && c.page != Page::Buttons).map(|c| (c.go, c.icon, c.short, c.sum)));
        tiles.push((GO_LANG, GLOBE, t!("Язык", "Language", ja: "言語", pt: "Idioma", zh: "语言"), lang().name().to_string()));
        for (i, (id, icon, label, sum)) in tiles.into_iter().enumerate() {
            let r = Rect::new(10.0 + (i % 2) as f32 * 189.0, 335.0 + (i / 2) as f32 * 64.0, 183.0, 58.0);
            b.put(id, r, K::Tile { icon, label, sum, dots: id == GO_COLORS });
        }
        // Updates and Troubleshooting: each as wide as what it holds, and half of the room that is left (`flex: 1 1 auto`)
        b.stage = 8;
        let y = 335.0 + 4.0 * 64.0 - 6.0 + 8.0;
        let version = format!("v{}", self.info.version);
        let (upd, help) = (updates_name(), t!("Диагностика", "Troubleshooting", ja: "トラブル対応", pt: "Diagnóstico", zh: "疑难解答"));
        let w1 = 39.0 + m(upd, BODY) + 10.0 + 13.0 + m(&version, SMALL) + 12.0;
        let w2 = 39.0 + m(help, BODY) + 10.0 + 14.0 + 12.0;
        let w1 = w1 + (372.0 - 6.0 - w1 - w2) / 2.0;
        b.put(GO_UPD, Rect::new(10.0, y, w1, 40.0), K::Foot { icon: DOWNLOAD, label: upd, version: Some(version) });
        b.put(GO_HELP, Rect::new(16.0 + w1, y, 366.0 - w1, 40.0), K::Foot { icon: HELP, label: help, version: None });
        y + 40.0 + 2.0 + PAD
    }

    fn colors_page(&self, b: &mut B, m: Measure<'_>) -> f32 {
        let mut y = self.head(b, m, t!("Цвета и прозрачность", "Colors and transparency", ja: "色と透明度", pt: "Cores e transparência", zh: "颜色与透明度"), t!("Поверх выбранной темы", "On top of the chosen theme", ja: "選択したテーマの上に適用", pt: "Sobre o tema escolhido", zh: "在所选主题之上"));
        b.text(Rect::new(18.0, y, 356.0, 15.0), t!("Цвета (точка справа: изменён вами)", "Colors (dot on the right: changed by you)", ja: "色 (右の点: 変更済み)", pt: "Cores (ponto à direita: alterada por você)", zh: "颜色（右侧圆点：已由你更改）"), LABEL, Tone::Dim);
        y += 21.0;
        for i in 0..7 {
            let open = self.open == Some(i);
            let h = if open { 108.0 } else { 40.0 };
            b.put(COLOR_ROW + i as i32, Rect::new(PAD, y, CW, 40.0), K::ColorRow { i, open });
            if open {
                for (k, &hex) in CHIPS.iter().take(11).enumerate() {
                    b.put(CHIP + (i * 20 + k) as i32, Rect::new(50.0 + k as f32 * 30.0, y + 42.0, 24.0, 24.0), K::Chip { i, hex: chip(hex) });
                }
                b.put(CHIP + (i * 20 + 11) as i32, Rect::new(50.0, y + 72.0, 24.0, 24.0), K::Chip { i, hex: chip(CHIPS[11]) });
                let theme = t!("Как в теме", "Theme", ja: "テーマ", pt: "Tema", zh: "主题");
                let w = m(theme, Font::new(11.0, 400)).ceil() + 16.0;
                b.put(CHIP + (i * 20 + 12) as i32, Rect::new(80.0, y + 72.0, w, 24.0), K::ChipReset(theme));
            }
            y += h + 1.0;
        }
        y -= 1.0;
        b.text(Rect::new(18.0, y + 14.0, 340.0, 15.0), t!("Непрозрачность панели", "Bar opacity", ja: "バーの不透明度", pt: "Opacidade da barra", zh: "任务栏不透明度"), LABEL, Tone::Dim);
        y += 37.0;
        let labels: Vec<String> = OPACITIES.iter().map(|v| format!("{v}%")).collect();
        let cur = OPACITIES.iter().position(|&v| v == style::bar_opacity()).unwrap_or(1);
        Self::seg(b, OPACITY, Rect::new(14.0, y, 364.0, 34.0), labels, cur);
        y += 42.0 + 4.0;
        y = Self::row(b, RESET_COLORS, y, Row::new(RESET, t!("Вернуть цвета темы", "Back to the theme's colors", ja: "テーマの色に戻す", pt: "Voltar às cores do tema", zh: "恢复主题颜色")).danger());
        y + PAD
    }

    /// A segmented control in `r` (34 high) and the hit areas of its options.
    fn seg(b: &mut B, base: i32, r: Rect, labels: Vec<String>, cur: usize) {
        let n = labels.len();
        let w = (r.w - 6.0) / n as f32;
        b.put(0, r, K::Seg { labels, cur, base });
        for k in 0..n {
            b.put(base + k as i32, Rect::new(r.x + 3.0 + k as f32 * w, r.y + 3.0, w, 28.0), K::Hit);
        }
    }

    fn templates_page(&self, b: &mut B, m: Measure<'_>) -> f32 {
        let (title, sub) = if self.del {
            (t!("Удалить шаблон", "Delete a template", ja: "テンプレートを削除", pt: "Excluir um modelo", zh: "删除模板"), t!("Нажмите на шаблон, чтобы удалить", "Click a template to delete it", ja: "削除するテンプレートをクリック", pt: "Clique em um modelo para excluí-lo", zh: "点击模板即可删除"))
        } else {
            (t!("Шаблоны", "Templates", ja: "テンプレート", pt: "Modelos", zh: "模板"), t!("Свои наборы на любое настроение", "Your own looks for any mood", ja: "気分に合わせたオリジナルの外観", pt: "Suas próprias aparências para qualquer humor", zh: "随心保存自己的外观"))
        };
        let mut y = self.head(b, m, title, sub);
        b.text(Rect::new(18.0, y, 356.0, 15.0), t!("Мои шаблоны", "My templates", ja: "マイ テンプレート", pt: "Meus modelos", zh: "我的模板"), LABEL, Tone::Dim);
        y += 21.0;
        if self.themes.is_empty() {
            b.put(0, Rect::new(14.0, y, 364.0, 56.0), K::Note(t!("Пока пусто: настройте вид и сохраните", "None yet: set up a look and save it", ja: "まだありません: 外観を設定して保存してください", pt: "Nenhum ainda: monte uma aparência e salve", zh: "暂无：设置好外观后保存").to_string()));
            y += 56.0 + 8.0;
        }
        for (i, th) in self.themes.iter().enumerate().take(MAX_TEMPLATES) {
            let sub = format!("{} · {}%", style_name(th.style), th.opacity);
            b.put(TEMPLATE + i as i32, Rect::new(PAD, y, CW, 48.0), K::Template { name: th.name.clone(), sub, th: i, del: self.del });
            y += 49.0;
        }
        if !self.themes.is_empty() {
            y -= 1.0;
        }
        y += 6.0;
        b.put(0, Rect::new(PAD, y, CW, 1.0), K::Rule(Rgba::white(0.07)));
        y += 7.0;
        let save = t!("Сохранить текущий вид как шаблон", "Save the current look as a template", ja: "現在の外観をテンプレートとして保存", pt: "Salvar a aparência atual como modelo", zh: "将当前外观保存为模板");
        b.put(SAVE, Rect::new(PAD, y, CW, 40.0), K::Action { icon: PLUS, label: save.to_string(), ink: Tone::Accent, h: 40.0 });
        y += 40.0;
        if !self.themes.is_empty() {
            let label = if self.del { t!("Назад", "Back", ja: "戻る", pt: "Voltar", zh: "返回") } else { t!("Удалить шаблон…", "Delete a template…", ja: "テンプレートを削除…", pt: "Excluir um modelo…", zh: "删除模板…") };
            b.put(DELETE, Rect::new(PAD, y + 1.0, CW, 40.0), K::Action { icon: TRASH, label: label.to_string(), ink: Tone::Bad, h: 40.0 });
            y += 41.0;
        }
        // Follow Windows: a template for the light mode and one for the dark; with both chosen the bar wears the one of its mode
        if !self.themes.is_empty() && !self.del {
            let val = |name: &str| {
                let saved = self.themes.iter().any(|t| t.name == name);
                Val::Text(if saved { name.to_string() } else { t!("Выбрать…", "Choose…", ja: "選択…", pt: "Escolher…", zh: "选择…").to_string() })
            };
            let mut rows = vec![
                R::Link(FOLLOW, Row::new(SUN, t!("Светлый", "Light", ja: "ライト", pt: "Claro", zh: "浅色")).val(val(&self.follow.light))),
                R::Link(FOLLOW_DARK, Row::new(MOON, t!("Тёмный", "Dark", ja: "ダーク", pt: "Escuro", zh: "深色")).val(val(&self.follow.dark))),
            ];
            if self.follow.any() {
                rows.push(R::Link(FIXED, Row::new(RESET, t!("Использовать постоянный вид", "Use the fixed look", ja: "固定の外観を使う", pt: "Usar a aparência fixa", zh: "使用固定外观"))));
            }
            y = Self::groups(b, m, y, &[Grp { title: t!("Как в Windows", "Follow Windows", ja: "Windows に合わせる", pt: "Seguir o Windows", zh: "跟随 Windows"), rows }]);
        }
        y + PAD
    }

    fn lang_page(&self, b: &mut B, m: Measure<'_>) -> f32 {
        let mut y = self.head(b, m, t!("Язык", "Language", ja: "言語", pt: "Idioma", zh: "语言"), t!("Язык всех программ WinRust REfork", "The language of every WinRust REfork program", ja: "すべての WinRust REfork プログラムの言語", pt: "O idioma de todos os programas da WinRust REfork", zh: "所有 WinRust REfork 程序的语言"));
        let cur = lang();
        for (i, (l, code)) in [(Lang::En, "EN"), (Lang::Ru, "RU"), (Lang::Ja, "JA"), (Lang::Pt, "PT"), (Lang::Zh, "ZH")].into_iter().enumerate() {
            b.put(LANG + i as i32, Rect::new(PAD, y, CW, 44.0), K::LangRow { code, name: l.name(), on: l == cur });
            y += 45.0;
        }
        y - 1.0 + PAD
    }

    /// The pages of switches, as the machine and the settings are now.
    fn cats(&self) -> Vec<Cat> {
        use style::{ALTTAB_HOVER, CPU_WIDGET, LOAD_GRAPH, PREVIEW_ON_CLICK, PRTSC_REGION, RAM_WIDGET, TRAY_OTHER_MONITORS};
        let s = self.sys;
        let (side, size) = (style::side(), style::bar_size());
        let dock = style::style() == Style::Dock;
        let left_off = dock || side != Side::Bottom;
        let left_sub = if !left_off {
            ""
        } else if side != Side::Bottom {
            t!("Только когда панель снизу", "Only when the bar is at the bottom", ja: "バーが下にあるときのみ", pt: "Só com a barra embaixo", zh: "仅当任务栏在底部时")
        } else {
            t!("В доке кнопки всегда по центру", "The dock keeps buttons centered", ja: "ドックではボタンは常に中央", pt: "No dock os botões ficam no centro", zh: "停靠模式下按钮始终居中")
        };
        let start_sub = if dock { t!("В доке Пуск всегда среди кнопок", "The dock keeps Start among the buttons", ja: "ドックではスタートはボタンの間", pt: "No dock o Iniciar fica entre os botões", zh: "停靠模式下开始按钮在按钮之间") } else { "" };
        let sides = [Side::Bottom, Side::Left, Side::Right];
        let layout = Cat {
            page: Page::Layout,
            go: GO_LAYOUT,
            icon: BAR_ICON,
            short: t!("Панель", "Bar layout", ja: "バー", pt: "Barra", zh: "任务栏"),
            title: t!("Расположение панели", "Bar layout", ja: "バーのレイアウト", pt: "Layout da barra", zh: "任务栏布局"),
            sub: t!("Где она стоит и какого размера", "Where it sits and how big it is", ja: "位置とサイズ", pt: "Onde fica e o tamanho", zh: "位置和大小"),
            sum: format!("{} · {}", side_name(side), size_name(size)),
            groups: vec![
                Grp {
                    title: "",
                    rows: vec![
                        R::Seg { base: SIDE, label: t!("Положение", "Position", ja: "位置", pt: "Posição", zh: "位置"), opts: sides.iter().map(|&s| side_name(s)).collect(), cur: sides.iter().position(|&s| s == side).unwrap_or(0) },
                        R::Seg { base: SIZE, label: t!("Размер", "Size", ja: "サイズ", pt: "Tamanho", zh: "大小"), opts: (0..3).map(size_name).collect(), cur: usize::from(size.min(2)) },
                        // three choices take 31 px more than the switch this was; the switches under it stand on this card too,
                        // where they had one of their own, and that gives back 14: the page still fits a 900 px screen
                        R::Seg {
                            base: AUTOHIDE,
                            label: t!("Скрывать автоматически", "Hide automatically", ja: "自動的に隠す", pt: "Ocultar automaticamente", zh: "自动隐藏"),
                            opts: vec![t!("Нет", "Off", ja: "オフ", pt: "Não", zh: "关闭"), t!("Под окнами", "Under windows", ja: "ウィンドウの下", pt: "Sob janelas", zh: "被窗口遮挡时"), t!("Всегда", "Always", ja: "常に", pt: "Sempre", zh: "始终")],
                            cur: style::AutoHide::ALL.iter().position(|&m| m == style::autohide_mode()).unwrap_or(0),
                        },
                        sw(if left_off { 0 } else { BEHAVIOR + 1 }, t!("Кнопки слева, как в Windows 10", "Buttons on the left, like Windows 10", ja: "ボタンを左に配置 (Windows 10 風)", pt: "Botões à esquerda, como no Windows 10", zh: "按钮靠左，如同 Windows 10"), left_sub, style::align_left() && !left_off),
                        R::Link(GO_BUTTONS, Row::new(BAR_ICON, t!("Кнопки на панели", "Buttons on the bar", ja: "バーのボタン", pt: "Botões na barra", zh: "任务栏按钮")).chevron()),
                        sw(if dock { 0 } else { BEHAVIOR + 2 }, t!("Кнопка «Пуск» слева", "Start button on the left", ja: "スタートボタンを左に配置", pt: "Botão Iniciar à esquerda", zh: "开始按钮靠左"), start_sub, style::start_left() && !dock),
                    ],
                },
                // the monitors: whether every one has a bar, where the app buttons are and what the other bars hold
                Grp {
                    title: t!("Дисплеи", "Displays", ja: "ディスプレイ", pt: "Monitores", zh: "显示器"),
                    rows: vec![
                        sw(SHOW_ALL, t!("Панель на всех дисплеях", "Show the bar on all displays", ja: "すべてのディスプレイにバーを表示", pt: "Mostrar a barra em todos os monitores", zh: "在所有显示器上显示任务栏"), "", style::bar_on_all_displays()),
                        R::Seg {
                            base: APPS_ON,
                            label: t!("Кнопки приложений", "Apps on", ja: "アプリのボタン", pt: "Aplicativos em", zh: "应用按钮显示于"),
                            opts: vec![t!("На всех панелях", "All bars", ja: "すべてのバー", pt: "Todas as barras", zh: "所有任务栏"), t!("Где окно", "Where the window is", ja: "ウィンドウのある画面", pt: "Onde a janela está", zh: "窗口所在的显示器")],
                            cur: style::apps_on() as usize,
                        },
                        R::Seg {
                            base: OTHER_BARS,
                            label: t!("Остальные панели", "Other bars", ja: "ほかのバー", pt: "Outras barras", zh: "其他任务栏"),
                            opts: vec![t!("Как в Windows 11", "Like Windows 11", ja: "Windows 11 と同じ", pt: "Como no Windows 11", zh: "如 Windows 11"), t!("Как главная", "Same as main", ja: "メインと同じ", pt: "Como a principal", zh: "与主任务栏相同")],
                            cur: style::other_bars() as usize,
                        },
                    ],
                },
            ],
        };
        // the widgets and the second tray are the bar's to draw; the switches keep what was chosen
        let (cpu, ram, tray) = (CPU_WIDGET.get(), RAM_WIDGET.get(), TRAY_OTHER_MONITORS.get());
        let any = cpu || ram;
        let shown: Vec<&str> = [style::ISLAND.get().then_some(t!("Остров", "Island", ja: "アイランド", pt: "Ilha", zh: "灵动岛")), cpu.then_some("CPU"), ram.then_some("RAM"), tray.then_some(t!("трей", "tray", ja: "トレイ", pt: "bandeja", zh: "托盘"))].into_iter().flatten().collect();
        let widgets = Cat {
            page: Page::Widgets,
            go: GO_WIDGETS,
            icon: WIDGETS,
            short: t!("Виджеты и трей", "Widgets & tray", ja: "ウィジェット", pt: "Widgets", zh: "小组件"),
            title: t!("Виджеты и трей", "Widgets and tray", ja: "ウィジェットとトレイ", pt: "Widgets e bandeja", zh: "小组件和托盘"),
            sub: t!("Что ещё показывать на панели", "What else the bar shows", ja: "バーに表示する項目", pt: "O que mais a barra mostra", zh: "任务栏上还显示什么"),
            sum: if shown.is_empty() { t!("Выключены", "Off", ja: "オフ", pt: "Desativados", zh: "已关闭").to_string() } else { shown.join(" · ") },
            groups: vec![
                Grp {
                    title: "Dynamic Island",
                    rows: vec![
                        sw(
                            ISLAND,
                            t!("Показывать вверху экрана", "Show at the top of the screen", ja: "画面上部に表示", pt: "Mostrar no topo da tela", zh: "在屏幕顶部显示"),
                            t!("Часы, музыка и батарея. Наведите, чтобы раскрыть; щелчок оставляет открытым, правый щелчок сворачивает", "Clock, music and battery. Hover to expand; click keeps it open, right-click folds it", ja: "時計・音楽・バッテリー。ホバーで展開、クリックで固定、右クリックで折りたたみ", pt: "Relógio, música e bateria. Passe o mouse para expandir; clique mantém aberto, botão direito recolhe", zh: "时钟、音乐和电池。悬停展开；单击保持打开，右键收起"),
                            style::ISLAND.get(),
                        ),
                        R::Seg {
                            base: ISLAND_SHAPE,
                            label: t!("Форма", "Shape", ja: "形", pt: "Forma", zh: "形状"),
                            opts: vec![t!("Остров", "Island", ja: "アイランド", pt: "Ilha", zh: "灵动岛"), t!("Вырез", "Notch", ja: "ノッチ", pt: "Entalhe", zh: "刘海")],
                            cur: usize::from(style::ISLAND_NOTCH.get()),
                        },
                        sw(ISLAND_FOLD, t!("Сворачивать в тонкую линию", "Fold to a thin line", ja: "細い線に折りたたむ", pt: "Recolher em linha fina", zh: "收起为细线"), t!("Когда ничего не происходит", "When nothing is happening", ja: "何も起きていないとき", pt: "Quando nada está acontecendo", zh: "空闲时"), style::ISLAND_THIN.get()),
                    ],
                },
                Grp {
                    title: t!("Нагрузка системы", "System load", ja: "システム負荷", pt: "Carga do sistema", zh: "系统负载"),
                    rows: vec![
                        sw(BEHAVIOR + 8, t!("Процессор на панели", "Processor on the bar", ja: "バーにプロセッサを表示", pt: "Processador na barra", zh: "在任务栏显示处理器"), t!("Обновляется раз в секунду", "Updates once a second", ja: "1 秒ごとに更新", pt: "Atualiza a cada segundo", zh: "每秒更新一次"), cpu),
                        sw(BEHAVIOR + 9, t!("Память на панели", "Memory on the bar", ja: "バーにメモリを表示", pt: "Memória na barra", zh: "在任务栏显示内存"), "", ram),
                        sw(
                            if any { BEHAVIOR + 10 } else { 0 },
                            t!("График за последнюю минуту", "Graph of the last minute", ja: "直近 1 分のグラフ", pt: "Gráfico do último minuto", zh: "最近一分钟的图表"),
                            if any {
                                t!("Вместо кольца-индикатора", "Instead of the ring gauge", ja: "リング ゲージの代わりに", pt: "Em vez do anel", zh: "代替环形指示")
                            } else {
                                t!("Сначала включите процессор или память", "Turn on processor or memory first", ja: "先にプロセッサかメモリをオンに", pt: "Ative processador ou memória primeiro", zh: "请先开启处理器或内存")
                            },
                            any && LOAD_GRAPH.get(),
                        ),
                    ],
                },
                Grp {
                    title: t!("Другие мониторы", "Other monitors", ja: "ほかのモニター", pt: "Outros monitores", zh: "其他显示器"),
                    rows: vec![sw(
                        BEHAVIOR + 11,
                        t!("Значки трея на других мониторах", "Tray icons on other monitors", ja: "ほかのモニターにトレイ アイコン", pt: "Ícones da bandeja em outros monitores", zh: "在其他显示器显示托盘图标"),
                        t!("Выбранные значки — в меню «⌃» на втором мониторе", "Pick the icons from the “⌃” menu on the second monitor", ja: "2 台目のモニターの「⌃」メニューで選択", pt: "Escolha os ícones no menu “⌃” do segundo monitor", zh: "在第二台显示器的“⌃”菜单中选择图标"),
                        tray,
                    )],
                },
            ],
        };
        let shortcut = crate::arrange::label();
        let edge = !crate::arrange::enabled(crate::arrange::NO_EDGES);
        let key = Row {
            val: Val::Text(if self.choosing_key { "Press a letter".into() } else { shortcut.clone() }),
            sub: if self.choosing_key { "Esc cancels · Delete disables · T is reserved" } else { "Ctrl + left Alt + letter" },
            ..Row::new(TILE_ICON,"Tiling shortcut")
        };
        let tile = Row { val: Val::Text(shortcut), check: self.tiled, ..Row::new(TILE_ICON, t!("Разложить окна плиткой", "Tile the windows", ja: "ウィンドウを並べて表示", pt: "Lado a lado", zh: "平铺窗口")) };
        let windows = Cat {
            page: Page::Windows,
            go: GO_WINDOWS,
            icon: TILE_ICON,
            short: t!("Окна", "Windows", ja: "ウィンドウ", pt: "Janelas", zh: "窗口"),
            title: t!("Окна", "Windows", ja: "ウィンドウ", pt: "Janelas", zh: "窗口"),
            sub: t!("Как окна встают, переключаются и двигаются", "How windows snap, switch and move", ja: "スナップ、切り替え、アニメーション", pt: "Como as janelas encaixam e alternam", zh: "窗口的吸附、切换与动画"),
            sum: t!("Alt+Tab, анимации", "Snapping, Alt+Tab", ja: "スナップ、Alt+Tab", pt: "Encaixe, Alt+Tab", zh: "吸附、Alt+Tab").to_string(),
            groups: vec![
                Grp {
                    title: t!("Расстановка", "Arranging", ja: "配置", pt: "Organização", zh: "排列"),
                    rows: vec![sw(BEHAVIOR + 4, t!("Окна прилипают к краям и друг к другу", "Windows stick to edges and each other", ja: "ウィンドウを端やほかのウィンドウに吸着", pt: "Janelas grudam nas bordas e umas nas outras", zh: "窗口吸附到屏幕边缘和其他窗口"), "", crate::stick()), sw(EDGE_SNAP,"Snap at screen edges","Drag to a side for half or to the top to maximize",edge),
                        sw(if edge { ASSIST } else { 0 },"Snap Assist","Suggest a window for the other half",edge && crate::arrange::enabled(crate::arrange::ASSIST)),
                        R::Seg { base:TILE_MODE,label:"Tiling layout",opts:vec!["Auto","Columns","Rows","Grid"],cur:crate::arrange::layout() },
                        R::Link(TILE_KEY,key), R::Link(TILE, tile)],
                },
                Grp {
                    title: "Alt+Tab",
                    rows: vec![
                        sw(BEHAVIOR + 3, t!("Только окна этого монитора", "Only windows on this monitor", ja: "このモニターのウィンドウのみ", pt: "Só janelas deste monitor", zh: "仅此显示器上的窗口"), "", style::alttab_per_monitor()),
                        sw(BEHAVIOR + 5, t!("Выбирать окно наведением мыши", "Pointing at a window selects it", ja: "ポインターを合わせて選択", pt: "Apontar seleciona a janela", zh: "鼠标指向即选中窗口"), "", ALTTAB_HOVER.get()),
                    ],
                },
                Grp {
                    title: t!("Кнопки приложений", "App buttons", ja: "アプリ ボタン", pt: "Botões de apps", zh: "应用按钮"),
                    rows: vec![sw(BEHAVIOR + 6, t!("Клик показывает превью, если окон несколько", "A click shows previews when an app has several windows", ja: "複数ウィンドウのときはクリックでプレビュー", pt: "Clique mostra prévias com várias janelas", zh: "有多个窗口时单击显示预览"), "", PREVIEW_ON_CLICK.get()), sw(BEHAVIOR + 18, t!("Никогда не объединять кнопки панели задач", "Never combine taskbar buttons", ja: "タスク バーのボタンを結合しない", pt: "Nunca combinar os botões da barra de tarefas", zh: "从不合并任务栏按钮"), t!("Своя кнопка у каждого окна", "Every window gets its own button", ja: "ウィンドウごとにボタンを表示", pt: "Um botão para cada janela", zh: "每个窗口都有自己的按钮"), style::NEVER_COMBINE.get()),
                        sw(BEHAVIOR + 19, t!("«Завершить процесс» в меню приложения", "End process in the app's menu", ja: "アプリのメニューに「プロセスを終了」", pt: "Finalizar processo no menu do app", zh: "应用菜单中的“结束进程”"), "", style::SHOW_KILL.get()),
                    ],
                },
                Grp {
                    title: "Window controls",
                    rows: vec![R::Seg { base: CAPTION_STYLE, label: "Window button style", opts: vec!["Windows 11", "Round"], cur: usize::from(style::ROUND_CAPTION.get()) }],
                },
                Grp {
                    title: t!("Анимации", "Animations", ja: "アニメーション", pt: "Animações", zh: "动画"),
                    rows: vec![R::Seg {
                        base: ANIM,
                        label: t!("Движение интерфейса", "Interface motion", ja: "インターフェイスの動き", pt: "Movimento da interface", zh: "界面动效"),
                        opts: vec![t!("Полные", "Full", ja: "フル", pt: "Completas", zh: "完整"), t!("Короткие", "Reduced", ja: "控えめ", pt: "Reduzidas", zh: "精简"), t!("Выкл.", "Off", ja: "オフ", pt: "Desl.", zh: "关闭")],
                        cur: style::anim() as usize,
                    }, R::Seg { base: WINDOW_MOTION, label: "Minimize / restore animation", opts: vec!["Off", "Screen center", "Taskbar icon"], cur: style::window_motion() as usize }, R::Seg { base: START_MOTION, label: "Start menu animation", opts: vec!["Zoom", "Slide up"], cur: style::start_motion() as usize }, R::Seg { base: DESK_MENU, label: "Desktop right-click menu", opts: vec!["Full", "Simple"], cur: style::desk_menu() as usize }],
                },
                Grp { title: "File transfer", rows: vec![R::Seg {base:TRANSFER_ENGINE,label:"Copy engine (experimental)",opts:vec!["Stable","Adaptive"],cur:usize::from(style::ADAPTIVE_TRANSFER.get())}] },
            ],
        };
        // what the installer set up is shown as the machine has it (`id` 0); Alt+Space and PrtSc are the bar's own
        let prt = PRTSC_REGION.get();
        let on = [s.search_key, s.taskmgr_key, s.clipboard, prt].into_iter().filter(|&on| on).count();
        let capture = crate::snip::load_opts();
        let keys = Cat {
            page: Page::Keys,
            go: GO_KEYS,
            icon: KEYS,
            short: t!("Клавиши", "Shortcuts", ja: "ショートカット", pt: "Atalhos", zh: "快捷键"),
            title: t!("Горячие клавиши", "Keyboard shortcuts", ja: "ショートカット キー", pt: "Atalhos de teclado", zh: "键盘快捷键"),
            sub: t!("Какие сочетания WinRust REfork берёт на себя", "Which shortcuts WinRust REfork takes over", ja: "WinRust REfork が受け持つショートカット", pt: "Quais atalhos o WinRust REfork assume", zh: "WinRust REfork 接管哪些快捷键"),
            sum: tf!("{} из 4 вкл.", "{} of 4 on", ja: "{} / 4 オン", pt: "{} de 4 ativos", zh: "{} / 4 已开启", on),
            groups: vec![Grp {
                title: "",
                rows: vec![
                    R::Sw { id: ALT_SPACE, label: t!("Поиск WinRust REfork", "WinRust REfork search", ja: "WinRust REfork 検索", pt: "Pesquisa do WinRust REfork", zh: "WinRust REfork 搜索"), sub: "", kbd: &["Alt", "Space"], on: s.search_key },
                    R::Sw { id: 0, label: t!("Диспетчер задач WinRust REfork", "WinRust REfork Task Manager", ja: "WinRust REfork タスク マネージャー", pt: "Gerenciador de Tarefas do WinRust REfork", zh: "WinRust REfork 任务管理器"), sub: "", kbd: &["Ctrl", "Shift", "Esc"], on: s.taskmgr_key },
                    R::Sw {
                        id: 0,
                        label: t!("История буфера обмена", "Clipboard history", ja: "クリップボードの履歴", pt: "Histórico da área de transferência", zh: "剪贴板历史记录"),
                        sub: t!("Текст, хранится в памяти. Когда Проводник не оболочка", "Text, kept in memory. When Explorer is not the shell", ja: "テキストをメモリに保持。エクスプローラーがシェルでないとき", pt: "Texto, mantido na memória. Quando o Explorer não é o shell", zh: "文本，保存在内存中。资源管理器不是外壳时"),
                        kbd: &["Win", "V"],
                        on: s.clipboard,
                    },
                    R::Sw { id: BEHAVIOR + 7, label: t!("Снимок выделенной области", "Capture a region", ja: "範囲を選択してキャプチャ", pt: "Capturar uma região", zh: "截取所选区域"), sub: t!("Вместо снимка всего экрана", "Instead of the whole screen", ja: "全画面の代わりに", pt: "Em vez da tela inteira", zh: "代替全屏截图"), kbd: &["PrtSc"], on: prt },
                    R::Link(EMOJI_KEY, Row {
                        val: Val::Text(if self.choosing_emoji { "Press the shortcut".into() } else { crate::emoji::label(crate::emoji::shortcut()) }),
                        sub: if self.choosing_emoji { "Hold Ctrl, Alt or Win and press a key · Esc cancels" } else { "Opens only at a text field you are typing in" },
                        ..Row::new(KEYS, "Emoji picker shortcut")
                    }),
                    sw(EMOJI_CLICK, "Emoji picker on click", "Pops up at a text field when you click it, and types the emoji for you", crate::emoji::on_click()),
                    R::Link(EMOJI_GIF, Row::new(KEYS, "Emoji and GIFs window").chevron()),
                ],
            }, Grp { title: "Screenshot", rows: vec![
                R::Seg { base: SHOT_COPY, label: "Copy selection shortcut", opts: vec!["Ctrl+C", "Ctrl+Shift+C", "Alt+C"], cur: usize::from(capture.copy_key) },
                sw(SHOT_NOTIFY, "Screenshot notifications", "Show a notification after a successful capture", capture.notify),
            ] }, Grp { title: "Screen recording", rows: vec![
                R::Seg { base: REC_RES, label: "Maximum resolution", opts: vec!["Native", "720p", "1080p", "1440p"], cur: [0, 720, 1080, 1440].iter().position(|&n| n == capture.resolution).unwrap_or(0) },
                R::Seg { base: REC_BITRATE, label: "Video bitrate (Mbps)", opts: vec!["Auto", "4", "8", "16", "24"], cur: [0, 4, 8, 16, 24].iter().position(|&n| n == capture.bitrate).unwrap_or(0) },
                sw(REC_INTERNAL, "System audio", "Record audio from the default playback device", capture.internal),
                sw(REC_NOTIFY, "Recording notifications", "Show a notification when the video is saved", capture.rec_notify),
            ] }],
        };
        let system = Cat {
            page: Page::System,
            go: GO_SYSTEM,
            icon: SYSTEM,
            short: t!("Интеграция", "Integration", ja: "統合", pt: "Integração", zh: "集成"),
            title: t!("Интеграция с Windows", "Windows integration", ja: "Windows との統合", pt: "Integração com o Windows", zh: "与 Windows 集成"),
            sub: t!("Что WinRust REfork заменяет в системе", "What WinRust REfork replaces in the system", ja: "WinRust REfork が置き換えるもの", pt: "O que o WinRust REfork substitui", zh: "WinRust REfork 在系统中替换的内容"),
            sum: t!("Оболочка и поиск", "Shell and search", ja: "シェルと検索", pt: "Shell e pesquisa", zh: "外壳和搜索").to_string(),
            groups: vec![
                Grp {
                    title: t!("Оболочка", "Shell", ja: "シェル", pt: "Shell", zh: "外壳"),
                    rows: vec![
                        sw(0, t!("WinRust REfork вместо Проводника как оболочка", "WinRust REfork replaces Explorer as the shell", ja: "エクスプローラーの代わりに WinRust REfork をシェルにする", pt: "WinRust REfork substitui o Explorer como shell", zh: "WinRust REfork 代替资源管理器作为外壳"), t!("Применится после повторного входа", "Applies after you sign in again", ja: "次回のサインイン後に適用", pt: "Vale após entrar novamente", zh: "重新登录后生效"), s.shell),
                        sw(0, t!("Диспетчер задач остаётся в трее при закрытии", "Task Manager stays in the tray when closed", ja: "タスク マネージャーを閉じてもトレイに残す", pt: "O Gerenciador de Tarefas fica na bandeja ao fechar", zh: "关闭任务管理器时保留在托盘"), "", s.tray.unwrap_or(false)),
                    ],
                },
                Grp {
                    title: t!("Части Windows", "Parts of Windows", ja: "Windows の機能", pt: "Partes do Windows", zh: "Windows 组件"),
                    rows: vec![
                        sw(0, t!("Отключить поиск Windows (WSearch)", "Turn off Windows Search (WSearch)", ja: "Windows Search (WSearch) をオフにする", pt: "Desativar a Pesquisa do Windows (WSearch)", zh: "关闭 Windows 搜索 (WSearch)"), t!("При удалении всё вернётся как было", "Put back when WinRust is removed", ja: "WinRust の削除時に元に戻ります", pt: "Volta ao normal ao remover o WinRust", zh: "卸载 WinRust 时恢复"), s.wsearch_off.unwrap_or(false)),
                        sw(0, t!("Скрыть панель задач Windows", "Hide the Windows taskbar", ja: "Windows のタスク バーを隠す", pt: "Ocultar a barra de tarefas do Windows", zh: "隐藏 Windows 任务栏"), "", s.taskbar_hidden),
                        sw(FILE_ASSIST,"WinRust file dialogs","Help with Open and Save As in other apps. Confirm in the original window.",crate::file_assist::enabled()),
                    ],
                },
            ],
        };
        let log = Row { sub: "%ProgramData%\\plugin-launcher\\install.log", ..Row::new(FILE, t!("Открыть журнал установки", "Open the install log", ja: "インストール ログを開く", pt: "Abrir o log de instalação", zh: "打开安装日志")).chevron() };
        let help = Cat {
            page: Page::Help,
            go: GO_HELP,
            icon: HELP,
            short: "",
            title: t!("Диагностика и сброс", "Troubleshooting", ja: "トラブルシューティング", pt: "Solução de problemas", zh: "疑难解答"),
            sub: t!("Если что-то пошло не так", "When something goes wrong", ja: "問題が起きたとき", pt: "Quando algo dá errado", zh: "出现问题时"),
            sum: String::new(),
            groups: vec![
                Grp { title: "", rows: vec![R::Link(OPEN_LOG, log), R::Link(RESTART, Row::new(REFRESH, t!("Перезапустить панель", "Restart the bar", ja: "バーを再起動", pt: "Reiniciar a barra", zh: "重启任务栏")))] },
                Grp { title: "", rows: vec![R::Link(GO_RESET, Row::new(RESET, t!("Сбросить всё по умолчанию…", "Reset everything to defaults…", ja: "すべて初期設定に戻す…", pt: "Restaurar tudo ao padrão…", zh: "将所有设置恢复默认…")).chevron().danger())] },
            ],
        };
        let buttons = Cat {
            page: Page::Buttons, go: GO_BUTTONS, icon: BAR_ICON,
            short: t!("Кнопки на панели", "Buttons on the bar", ja: "バーのボタン", pt: "Botões na barra", zh: "任务栏按钮"), title: t!("Кнопки на панели", "Buttons on the bar", ja: "バーのボタン", pt: "Botões na barra", zh: "任务栏按钮"),
            sub: t!("Выберите видимые кнопки", "Choose which buttons are visible", ja: "表示するボタンを選択", pt: "Escolha os botões visíveis", zh: "选择显示的按钮"),
            sum: String::new(),
            groups: vec![Grp { title: "", rows: vec![
                sw(BEHAVIOR + 12, t!("Настройки панели", "Bar settings", ja: "バーの設定", pt: "Configurações da barra", zh: "任务栏设置"), "", style::SHOW_GEAR.get()),
                sw(BEHAVIOR + 13, t!("Поиск", "Search", ja: "検索", pt: "Pesquisa", zh: "搜索"), "", style::SHOW_SEARCH.get()),
                sw(BEHAVIOR + 14, t!("Представление задач", "Task View", ja: "タスク ビュー", pt: "Visão de tarefas", zh: "任务视图"), "", style::SHOW_TASKVIEW.get()),
                sw(BEHAVIOR + 15, t!("Язык ввода", "Input language", ja: "入力言語", pt: "Idioma de entrada", zh: "输入语言"), "", style::SHOW_INPUT_LANGUAGE.get()),
                sw(BEHAVIOR + 16, t!("Перезагрузка", "Restart", ja: "再起動", pt: "Reiniciar", zh: "重启"), "", style::SHOW_RESTART.get()),
                sw(BEHAVIOR + 17, t!("Выключение", "Shutdown", ja: "シャットダウン", pt: "Desligar", zh: "关机"), "", style::SHOW_SHUTDOWN.get()),
            ] }, Grp { title: "", rows: vec![R::Seg {
                // here and not beside Size: the layout page is as tall as a 900 px screen lets it be
                base: APP_ICON,
                label: t!("Значки программ", "App icons", ja: "アプリのアイコン", pt: "Ícones dos aplicativos", zh: "应用图标"),
                opts: vec![t!("Авто", "Auto", ja: "自動", pt: "Auto", zh: "自动"), "16 px", "20 px", "24 px", "28 px", "32 px"],
                cur: style::APP_ICON_SIZES.iter().position(|&s| s == style::app_icon()).unwrap_or(0),
            }, R::Link(START_ICON, Row::new("M3 3h8v8H3zM13 3h8v8h-8zM3 13h8v8H3zM13 13h8v8h-8z", "Start button icon").chevron()), R::Seg {
                base: START_LAYOUT,
                label: t!("Меню Пуск", "Start menu layout", ja: "スタートメニューのレイアウト", pt: "Layout do menu Iniciar", zh: "开始菜单布局"),
                opts: vec![t!("Полноэкранный", "Fullscreen", ja: "全画面", pt: "Tela inteira", zh: "全屏"), "Windows 11"],
                cur: usize::from(super::start_panel::compact_start()),
            }, R::Seg { base: START_HOME, label: "Start menu home", opts: vec!["Pinned apps", "All apps"], cur: usize::from(super::start_panel::start_home_all()) }] }],
        };
        vec![layout, widgets, windows, keys, system, help, buttons]
    }

    /// What the search finds for `q` (case-insensitive): the rows of every page whose label, second line, shortcut, options, group
    /// or page name has it, under their page's name, then the pages that have no rows of switches.
    fn found(&self, q: &str) -> Vec<Grp> {
        let q = q.to_lowercase();
        let has = |parts: &[&str]| parts.join(" ").to_lowercase().contains(q.as_str());
        let mut out: Vec<Grp> = Vec::new();
        for c in self.cats() {
            let mut rows = Vec::new();
            for g in c.groups {
                rows.extend(g.rows.into_iter().filter(|r| match r {
                    R::Sw { label, sub, kbd, .. } => has(&[label, sub, c.title, g.title, &kbd.join("+")]),
                    R::Seg { label, opts, .. } => has(&[label, c.title, g.title, &opts.join(" ")]),
                    R::Link(_, row) => has(&[&row.label, row.sub, c.title, g.title]),
                }));
            }
            if !rows.is_empty() {
                out.push(Grp { title: c.title, rows });
            }
        }
        let n = self.themes.len();
        let version = format!("v{}", self.info.version);
        let pages = [
            (GO_COLORS, PALETTE, t!("Цвета и прозрачность", "Colors and transparency", ja: "色と透明度", pt: "Cores e transparência", zh: "颜色与透明度"), String::new()),
            (GO_TEMPLATES, GRID, t!("Шаблоны", "Templates", ja: "テンプレート", pt: "Modelos", zh: "模板"), if n > 0 { n.to_string() } else { String::new() }),
            (GO_LANG, GLOBE, t!("Язык", "Language", ja: "言語", pt: "Idioma", zh: "语言"), lang().name().to_string()),
            (GO_UPD, DOWNLOAD, updates_name(), version),
        ];
        let rows: Vec<R> = pages.into_iter().filter(|(_, _, label, val)| has(&[label, val])).map(|(id, icon, label, val)| R::Link(id, Row::new(icon, label).val(Val::Text(val)))).collect();
        if !rows.is_empty() {
            out.push(Grp { title: t!("Разделы", "Pages", ja: "ページ", pt: "Páginas", zh: "页面"), rows });
        }
        out
    }

    /// Groups from `y` down (`.bgt`, `.bgrp`): a title, then a card with the rows 4 px inside it and 2 px apart; two cards with
    /// no title between them stand 8 px apart. Returns the y under the last card.
    fn groups(b: &mut B, m: Measure<'_>, mut y: f32, groups: &[Grp]) -> f32 {
        let (x, w) = (PAD + 4.0, CW - 8.0);
        for (i, g) in groups.iter().enumerate() {
            if !g.title.is_empty() {
                let top = if i == 0 { 4.0 } else { 16.0 };
                b.text(Rect::new(PAD + 12.0, y + top, CW - 24.0, 15.0), g.title, LABEL, Tone::Dim);
                y += top + 15.0 + 7.0;
            } else if i > 0 {
                y += 8.0;
            }
            let card = b.items.len();
            b.put(0, Rect::new(PAD, y, CW, 0.0), K::Grp);
            let mut ry = y + 4.0;
            for r in &g.rows {
                let h = match r {
                    R::Sw { id, label, sub, kbd, on } => {
                        // the label has what the switch and the keys leave: 10 px padding, 10 px gaps, 3 px between the keys
                        let keys: f32 = kbd.iter().map(|k| m(k, KBD) + 12.0 + 3.0).sum::<f32>() + if kbd.is_empty() { 0.0 } else { 7.0 };
                        let tw = w - 20.0 - 10.0 - 36.0 - keys;
                        let label = wrap(m, label, BODY, tw);
                        let sub = if sub.is_empty() { vec![] } else { wrap(m, sub, SMALL, tw) };
                        let h = (14.0 + 17.55 * label.len() as f32 + if sub.is_empty() { 0.0 } else { 2.0 + 16.2 * sub.len() as f32 }).max(42.0);
                        b.put(*id, Rect::new(x, ry, w, h), K::Switch { label, sub, kbd, on: *on, off: *id == 0 });
                        h
                    }
                    R::Seg { base, label, opts, cur } => {
                        b.text(Rect::new(x + 10.0, ry + 9.0, w - 20.0, 16.0), *label, BODY, Tone::Ink);
                        Self::seg(b, *base, Rect::new(x + 7.0, ry + 32.0, w - 14.0, 34.0), opts.iter().map(ToString::to_string).collect(), *cur);
                        73.0
                    }
                    R::Link(id, row) => {
                        let h = if row.sub.is_empty() { 42.0 } else { 44.0 };
                        b.put(*id, Rect::new(x, ry, w, h), K::Row(row.clone()));
                        h
                    }
                };
                ry += h + 2.0;
            }
            b.items[card].r.h = ry + 2.0 - y;
            y = ry + 2.0;
        }
        y
    }

    /// A page of switches: Back, the head and the category's groups (the bar's preview first on the layout page).
    fn cat_page(&self, b: &mut B, m: Measure<'_>) -> f32 {
        let Some(cat) = self.cats().into_iter().find(|c| c.page == self.page) else { return MAIN_H };
        let back = t!("Назад", "Back", ja: "戻る", pt: "Voltar", zh: "返回");
        b.put(BACK, Rect::new(PAD, PAD, 6.0 + 16.0 + 8.0 + m(back, BODY).ceil() + 10.0, 36.0), K::Back);
        b.put(0, Rect::new(PAD, 44.0, CW, 52.0), K::PageHead { icon: cat.icon, title: cat.title, sub: cat.sub });
        let mut y = 96.0;
        if cat.page == Page::Layout {
            b.put(0, Rect::new(PAD, y, CW, 112.0), K::Preview);
            y += 112.0 + 4.0;
        }
        Self::groups(b, m, y, &cat.groups) + 2.0 + PAD
    }

    fn confirm_page(&self, b: &mut B, m: Measure<'_>, icon: &'static str, reset: bool) -> f32 {
        let back = t!("Назад", "Back", ja: "戻る", pt: "Voltar", zh: "返回");
        b.put(BACK, Rect::new(PAD, PAD, 6.0 + 16.0 + 8.0 + m(back, BODY).ceil() + 10.0, 36.0), K::Back);
        b.put(0, Rect::new(172.0, 56.0, 48.0, 48.0), K::Badge(icon));
        let (q, sub) = if reset {
            (t!("Сбросить всё?", "Reset everything?", ja: "すべてをリセットしますか?", pt: "Restaurar tudo?", zh: "全部重置？"), t!("Тема, цвета, панель. Шаблоны останутся", "Theme, colors, bar. Templates stay", ja: "テーマ、色、バー。テンプレートは残ります", pt: "Tema, cores, barra. Os modelos permanecem", zh: "主题、颜色、任务栏。模板保留"))
        } else {
            (t!("Удалить все плагины?", "Remove every plugin?"), t!("Исходные настройки Windows вернутся на место", "The original Windows settings are put back"))
        };
        b.put(0, Rect::new(PAD, 116.0, CW, 20.0), K::Text { s: q.to_string(), font: Font::new(16.0, 600), ink: Tone::Ink, align: Align::Center });
        b.put(0, Rect::new(PAD, 142.0, CW, 16.0), K::Text { s: sub.to_string(), font: BODY, ink: Tone::Soft, align: Align::Center });
        let cancel = t!("Отмена", "Cancel", ja: "キャンセル", pt: "Cancelar", zh: "取消");
        let yes = if reset { t!("Да, сбросить", "Yes, reset", ja: "はい、リセットします", pt: "Sim, restaurar", zh: "是，重置") } else { t!("Да, удалить", "Yes, remove") };
        b.put(if reset { CANCEL } else { UNDO }, Rect::new(14.0, 176.0, 178.0, 40.0), K::Button { label: cancel.to_string(), red: false });
        b.put(if reset { YES } else { REMOVE_YES }, Rect::new(200.0, 176.0, 178.0, 40.0), K::Button { label: yes.to_string(), red: true });
        176.0 + 40.0 + 6.0 + PAD
    }

    fn upd_page(&self, b: &mut B, m: Measure<'_>) -> f32 {
        let back = t!("Назад", "Back", ja: "戻る", pt: "Voltar", zh: "返回");
        b.put(BACK, Rect::new(PAD, PAD, 6.0 + 16.0 + 8.0 + m(back, BODY).ceil() + 10.0, 36.0), K::Back);
        // the hero: padding 20 18 18, the logo row 56, the check row 34 after 16
        let hero_h = if self.prog.is_some() || matches!(self.upd, Upd::Busy(_)) { 170.0 } else { 144.0 };
        b.put(0, Rect::new(10.0, 48.0, 372.0, hero_h), K::Hero { when: self.when_text() });
        b.put(CHECK_NOW, Rect::new(10.0 + 372.0 - 18.0 - 118.5, 140.0, 118.5, 34.0), K::Hit);
        let mut y = 56.0 + hero_h;
        // the card of switches: the updater and the signatures
        let auto = (self.info.auto)();
        let t1 = t!("Обновлять автоматически", "Install updates automatically");
        let s1 = wrap(m, t!("Раз в день, файлы заменяются на месте", "Once a day, files are swapped in place"), SMALL, 254.0);
        let h1 = 12.0 + 17.5 + 2.0 + 16.2 * s1.len() as f32 + 12.0;
        let t2 = t!("Обновления подписаны", "Updates are signed");
        let s2 = wrap(m, t!("Перед установкой релиз сверяется с ключом WinRust", "Each release is checked against the WinRust key before it is installed"), SMALL, 302.0);
        let h2 = 12.0 + 17.5 + 2.0 + 16.2 * s2.len() as f32 + 12.0;
        b.put(0, Rect::new(10.0, y, 372.0, h1 + 1.0 + h2), K::Card);
        b.put(if auto.is_some() { AUTO_UPDATE } else { 0 }, Rect::new(10.0, y, 372.0, h1), K::UpdToggle { label: t1.to_string(), sub: s1, on: auto });
        b.put(0, Rect::new(66.0, y + h1, 302.0, 1.0), K::Rule(Rgba::white(0.06)));
        b.put(0, Rect::new(10.0, y + h1 + 1.0, 372.0, h2), K::Signed { label: t2.to_string(), sub: s2 });
        y += h1 + 1.0 + h2 + 8.0;
        // what's new
        let news = [
            (NEWS_GRID, t!("Выбор файлов со значками", "File picker with icons"), t!("Назад, Домой, Вверх, Перейти и вид «Сетка» или «Список» — значки с подсказками", "Back, Home, Up, Go and the Grid or List view are icons with tooltips")),
            (NEWS_FOLDER, t!("Диалоги файлов без мигания", "File dialogs stay quiet"), t!("Исходный диалог скрыт сразу; закрытие выбора отменяет его, фокус возвращается в программу", "The original dialog is hidden at once; closing the picker cancels it and focus returns to your app")),
            (NEWS_SMILE, t!("Эмодзи у курсора", "Emoji at the caret"), t!("1898 эмодзи, прокрутка, цветной шрифт Noto и своё сочетание клавиш", "1,898 emoji, scrolling, colour Noto font and a custom shortcut")),
            (NEWS_SHIELD, t!("Администрирование", "Administration"), t!("Задачи, учётные данные и брандмауэр с проверкой и подтверждением; диск и сеть по процессам", "Tasks, credentials and firewall with review and confirmation; disk and network per process")),
        ];
        let rows: Vec<(&str, &str, Vec<String>)> = news.iter().map(|&(i, t, s)| (i, t, wrap(m, s, SMALL, 308.0))).collect();
        let total: f32 = 14.0 + 20.0 + 6.0 + rows.iter().enumerate().map(|(i, r)| 16.0 + 18.2 + 1.0 + 16.8 * r.2.len() as f32 + if i > 0 { 1.0 } else { 0.0 }).sum::<f32>() + 6.0;
        b.put(0, Rect::new(10.0, y, 372.0, total), K::Card);
        b.put(0, Rect::new(24.0, y + 14.0, 340.0, 20.0), K::NewsHead);
        let mut iy = y + 14.0 + 20.0 + 6.0;
        for (i, (icon, title, sub)) in rows.into_iter().enumerate() {
            let h = 16.0 + 18.2 + 1.0 + 16.8 * sub.len() as f32 + if i > 0 { 1.0 } else { 0.0 };
            b.put(0, Rect::new(24.0, iy, 344.0, h), K::News { icon, title: title.to_string(), sub, first: i == 0 });
            iy += h;
        }
        y += total + 6.0;
        b.put(REMOVE, Rect::new(PAD, y, CW, 38.0), K::Remove(t!("Удалить все плагины…", "Remove every plugin…").to_string()));
        y += 38.0;
        y + PAD
    }

    /// The updater's file, when it is of the run that "Check now" started.
    fn read_progress(&self) -> Option<winrust_common::update_progress::Progress> {
        let dir = winrust_common::installed(r"WinRust\WinRust.exe")?.parent()?.to_path_buf();
        winrust_common::update_progress::read(&dir).filter(|p| p.at + 2000 >= self.click_unix)
    }

    fn when_text(&self) -> String {
        if let Some(p) = &self.prog { return progress_label(p); }
        match self.upd {
            Upd::Busy(_) => t!("Связываюсь с GitHub…", "Contacting GitHub…").to_string(),
            Upd::Done(_) => t!("Проверка запущена", "The check was started").to_string(),
            Upd::Idle => t!("Релизы на GitHub", "Releases on GitHub").to_string(),
        }
    }
}

fn updates_name() -> &'static str {
    t!("Обновления", "Updates", ja: "更新", pt: "Atualizações", zh: "更新")
}

fn side_name(s: Side) -> &'static str {
    match s {
        Side::Bottom => t!("Снизу", "Bottom", ja: "下", pt: "Embaixo", zh: "底部"),
        Side::Left => t!("Слева", "Left", ja: "左", pt: "Esquerda", zh: "左侧"),
        Side::Right => t!("Справа", "Right", ja: "右", pt: "Direita", zh: "右侧"),
    }
}

fn size_name(n: u8) -> &'static str {
    match n {
        0 => t!("Маленькая", "Small", ja: "小", pt: "Pequeno", zh: "小"),
        1 => t!("Обычная", "Normal", ja: "通常", pt: "Normal", zh: "正常"),
        _ => t!("Большая", "Large", ja: "大", pt: "Grande", zh: "大"),
    }
}

fn style_name(s: Style) -> &'static str {
    match s {
        Style::Classic => t!("Классика", "Classic", ja: "クラシック", pt: "Clássico", zh: "经典"),
        Style::Floating => t!("Парящая", "Floating", ja: "フローティング", pt: "Flutuante", zh: "悬浮"),
        Style::Dock => t!("Док", "Dock", ja: "ドック", pt: "Dock", zh: "停靠"),
    }
}

/// `#rrggbb` as the GDI colour the style module stores.
fn colorref(hex: u32) -> u32 {
    ((hex >> 16) & 255) | (hex & 0xff00) | ((hex & 255) << 16)
}

/// A swatch as it is in the current mode: the design's dark literals are colour tokens, so in light mode the first swatches
/// are the light surfaces and the text shades (and what a click stores is what is shown).
fn chip(hex: u32) -> u32 {
    match style::token((hex >> 16) as u8, (hex >> 8) as u8, hex as u8) {
        0 => hex,
        t => style::token_rgb(t),
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// the panel's contract with the frame

impl Content for SettingsPanel {
    fn id(&self) -> Id {
        Id::Bar
    }

    fn look(&self) -> Look {
        Look::glass(22.0, 0.86, Shadow { dy: 30.0, blur: 80.0, color: Rgba::css(0, 0, 0, 0.6) })
    }

    fn place(&self) -> Place {
        Place { along: Along::Corner, gap: 12.0 }
    }

    /// `bsIn`: from a button-sized rounded square above the gear, 40 px lower, to the whole panel.
    fn entry(&self) -> Entry {
        Entry::reveal(40.0, Inset::new(MAIN_H - 40.0, W - 44.0, 0.0, 4.0, 10.0), 0.9, 360)
    }

    /// `bsOut`: back into that square, 220 ms.
    fn exit(&self) -> Exit {
        Exit::reveal(40.0, Inset::new(self.size.1 - 40.0, W - 44.0, 0.0, 4.0, 10.0), 0.5, 220)
    }

    fn fit(&mut self, screen: (f32, f32)) { self.height_limit = (screen.1 - 24.0).max(1.0); }

    fn size(&mut self, g: &mut Gfx) -> (f32, f32) {
        let (items, h) = self.build(&mut |s, f| g.measure(s, f));
        self.items = items;
        self.content_height = h;
        self.size = (W, h.min(self.height_limit));
        self.scroll = self.scroll.clamp(0.0, (h - self.size.1).max(0.0));
        self.built = Some((self.page, lang(), self.tiled));
        self.size
    }

    fn max_size(&mut self, _g: &mut Gfx) -> Option<(f32, f32)> {
        Some((W, 1200.0_f32.min(self.height_limit).max(self.size.1)))
    }

    /// The main page has the search field: what is typed goes to it.
    fn typing(&self) -> bool {
        self.page == Page::Main
    }

    fn text(&mut self, ch: char, _cx: &mut Cx) {
        if self.page != Page::Main {
            return;
        }
        match ch {
            '\u{8}' => _ = self.query.pop(),
            '\u{7f}' => {
                let end = self.query.trim_end().len();
                self.query.truncate(self.query[..end].rfind(' ').map_or(0, |i| i + 1));
            }
            ch if !ch.is_control() && self.query.chars().count() < 40 => self.query.push(ch),
            _ => {}
        }
    }

    /// Esc empties the search field first.
    fn escape(&mut self) -> bool {
        let used = self.page == Page::Main && !self.query.is_empty();
        self.query.clear();
        used
    }

    /// The caret of the search field blinks while something is typed in it.
    fn pulse(&self) -> u32 {
        if self.page == Page::Main && !self.query.is_empty() { 106 } else { 0 }
    }

    fn resized(&mut self, g: &mut Gfx, _now: u64) -> Option<(f32, f32)> {
        let (items, h) = self.build(&mut |s, f| g.measure(s, f));
        self.items = items;
        self.content_height = h;
        let new = (W, h.min(self.height_limit));
        self.scroll = self.scroll.clamp(0.0, (h - new.1).max(0.0));
        (new != std::mem::replace(&mut self.size, new)).then_some(new)
    }

    fn draw(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
        let now = f.now;
        if self.walls.is_none() || self.page_at.is_none() {
            self.load_walls(c); // when the panel opens and when a page arrives: the wallpaper may have changed
        }
        let page_at = *self.page_at.get_or_insert(now);
        let open_at = *self.open_at.get_or_insert(now);
        match self.upd {
            Upd::Busy(None) => self.upd = Upd::Busy(Some(now)),
            Upd::Busy(Some(at)) => {
                if now.saturating_sub(self.prog_read) >= 250 {
                    self.prog_read = now;
                    self.prog = self.read_progress();
                }
                // done when the updater says so; when it says nothing at all (the task did not start) the check ends after 30 s
                if self.prog.as_ref().is_some_and(|p| p.finished()) || (self.prog.is_none() && now.saturating_sub(at) >= 30_000) {
                    self.upd = Upd::Done(now);
                }
            }
            _ => {}
        }
        let d = Dc { prog: self.prog.clone(), walls: self.walls.as_ref(), accent: Rgba::colorref(pal().accent), now, open_at, upd: self.upd, version: self.info.version.clone(), themes: self.themes.clone() };
        let leave = f.fade_out(100);
        // the page arrives: pgF / pgB, .3 s
        let (po, pdx) = match self.dir {
            Some(fwd) => {
                let (dur, _) = anim::timing(style::anim(), 300, 0);
                let e = if dur == 0 { 1.0 } else { SNAP.ease((now.saturating_sub(page_at) as f32 / dur as f32).clamp(0.0, 1.0)) };
                (e, if fwd { 28.0 } else { -28.0 } * (1.0 - e))
            }
            None => (1.0, 0.0),
        };
        let items = &self.items;
        c.clipped(Rect::new(0.0, 0.0, W, self.size.1), |c| c.faded(po, |c| {
            c.transformed(0.0, 0.0, 1.0, pdx, -self.scroll, |c| {
                let mut i = 0;
                while i < items.len() {
                    // one run of items of the same stage rises together
                    let stage = items[i].stage;
                    let j = i + items[i..].iter().take_while(|it| it.stage == stage).count();
                    let rise = if stage == NO_STAGE || self.page != Page::Main {
                        None
                    } else {
                        let (dur, delay) = anim::timing(style::anim(), 300, RISE_DELAYS[usize::from(stage).min(11)]);
                        let age = now.saturating_sub(page_at) as f32;
                        let e = if dur == 0 { 1.0 } else { SNAP.ease(((age - delay as f32) / dur as f32).clamp(0.0, 1.0)) };
                        Some(Rise { opacity: e * leave, dy: anim::lerp(14.0, 0.0, e), k: 1.0 })
                    };
                    let run = &items[i..j];
                    let mut paint = |c: &mut Canvas<'_>| {
                        for it in run {
                            draw_item(c, f, it, &d);
                        }
                    };
                    match rise {
                        Some(r) => r.draw(c, (0.0, 0.0), paint),
                        None => paint(c),
                    }
                    i = j;
                }
            });
        }));
        if let Some((track, thumb)) = self.scrollbar() {
            c.fill(track, 3.0, Rgba::white(0.06));
            c.fill(thumb, 3.0, Rgba::white(0.36 + 0.18 * f.hover(SETTINGS_SCROLL, 120, EASE)));
        }
    }

    fn hit(&self, x: f32, y: f32) -> Option<i32> {
        if y < 0.0 || y >= self.size.1 { return None; }
        if self.scrollbar().is_some_and(|(track, _)| track.inset(-3.0).contains(x, y)) { return Some(SETTINGS_SCROLL); }
        self.items.iter().rev().find(|it| it.id != 0 && it.r.contains(x, y + self.scroll)).map(|it| it.id)
    }

    fn wheel(&mut self, _x: f32, _y: f32, up: bool) {
        self.scroll = (self.scroll + if up { -80.0 } else { 80.0 }).clamp(0.0, (self.content_height - self.size.1).max(0.0));
    }

    fn drag(&mut self, id: i32, _x: f32, y: f32) {
        if id == SETTINGS_SCROLL {
            if let Some((track, thumb)) = self.scrollbar() {
                self.scroll = ((y - track.y - thumb.h / 2.0) / (track.h - thumb.h).max(1.0)).clamp(0.0, 1.0) * (self.content_height - self.size.1).max(0.0);
            }
        }
    }

    fn key(&mut self, vk: u32, _cx: &mut Cx) -> bool {
        if self.choosing_emoji {
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
            let act = self.info.act;
            if vk == 0x1b { self.choosing_emoji = false; return true }
            if matches!(vk, 0x10..=0x12 | 0x5b | 0x5c | 0xa0..=0xa5) { return true } // a modifier alone: wait for the key
            // SAFETY: a query of the keyboard state.
            let held = |k: i32| unsafe { GetAsyncKeyState(k) } < 0;
            let mods = u32::from(held(0x12)) | u32::from(held(0x11)) << 1 | u32::from(held(0x10)) << 2 | u32::from(held(0x5b) || held(0x5c)) << 3;
            let packed = mods << 8 | vk;
            if crate::emoji::shortcut_ok(packed) {
                self.choosing_emoji = false;
                _cx.run(move || act(Act::EmojiKey(packed)));
            } else { _cx.run(move || act(Act::Say("Use Ctrl, Alt or Win together with a key."))); }
            return true;
        }
        if self.choosing_key {
            let act = self.info.act;
            match vk {
                0x1b => self.choosing_key = false,
                84 => _cx.run(move || act(Act::Say("Ctrl+Alt+T is reserved for Terminal."))),
                65..=90 | 0x2e => {
                    if crate::arrange::set_key(if vk == 0x2e { 0 } else { vk }) {
                        self.choosing_key = false;
                    } else { _cx.run(move || act(Act::Say("Could not save the shortcut."))); }
                }
                _ => {}
            }
            return true;
        }
        let max = (self.content_height - self.size.1).max(0.0);
        if max <= 0.0 { return false; }
        self.scroll = match vk { 0x21 => self.scroll - self.size.1 * 0.8, 0x22 => self.scroll + self.size.1 * 0.8, 0x24 => 0.0, 0x23 => max, _ => return false }.clamp(0.0, max);
        true
    }

    fn click(&mut self, id: i32, b: Button, cx: &mut Cx) {
        if b != Button::Left {
            return;
        }
        let act = self.info.act;
        if id != TILE_KEY { self.choosing_key = false; }
        if id != EMOJI_KEY { self.choosing_emoji = false; }
        match id {
            EDGE_SNAP | ASSIST => {
                if !crate::arrange::toggle(if id == EDGE_SNAP { crate::arrange::NO_EDGES } else { crate::arrange::ASSIST }) {
                    cx.run(move || act(Act::Say("Could not save snapping settings.")));
                }
            }
            i if (TILE_MODE..TILE_MODE+4).contains(&i) => {
                if !crate::arrange::set_layout((i-TILE_MODE) as u32) {
                    cx.run(move || act(Act::Say("Could not save the layout.")));
                }
            }
            TILE_KEY => {
                if self.page != Page::Windows { self.go(Page::Windows,true); }
                self.choosing_key = !self.choosing_key;
            }
            BACK => self.go(if self.page == Page::Reset { Page::Help } else if self.page == Page::Buttons { Page::Layout } else { Page::Main }, false),
            CLEAR => self.query.clear(),
            i if (THEME..THEME + 3).contains(&i) => {
                style::set_style(style::ALL[(i - THEME) as usize]);
                self.relook(cx);
            }
            i if (ACCENT..ACCENT + 5).contains(&i) => {
                style::set_accent(Accent::ALL[(i - ACCENT) as usize]);
                self.relook(cx);
            }
            i if (APPEARANCE..APPEARANCE + 3).contains(&i) => {
                // the bar's own pick; Windows' setting stays as it is (Auto follows it)
                if style::set_mode_pref(ModePref::ALL[(i - APPEARANCE) as usize]) {
                    cx.run(move || act(Act::Mode));
                }
            }
            GO_COLORS => self.go(Page::Colors, true),
            GO_TEMPLATES => {
                self.follow = style::follow(); // a look set by hand on another page has ended the following
                self.go(Page::Templates, true);
            }
            GO_LANG => self.go(Page::Lang, true),
            GO_LAYOUT => self.go(Page::Layout, true),
            GO_BUTTONS => self.go(Page::Buttons, true),
            START_ICON => cx.run(move || act(Act::StartIcon)),
            EMOJI_GIF => cx.run(move || act(Act::EmojiGif)),
            EMOJI_KEY => self.choosing_emoji = !self.choosing_emoji,
            EMOJI_CLICK => cx.run(move || act(Act::EmojiClick)),
            FILE_ASSIST => cx.run(move || act(Act::FileAssist)),
            GO_WIDGETS => self.go(Page::Widgets, true),
            GO_WINDOWS => self.go(Page::Windows, true),
            GO_KEYS => self.go(Page::Keys, true),
            GO_SYSTEM => self.go(Page::System, true),
            GO_HELP => self.go(Page::Help, true),
            GO_UPD => self.go(Page::Upd, true),
            GO_RESET => self.go(Page::Reset, true),
            TILE => {
                self.tiled = true;
                cx.run(move || act(Act::Tile));
            }
            i if (COLOR_ROW..COLOR_ROW + 7).contains(&i) => {
                let row = (i - COLOR_ROW) as usize;
                self.open = if self.open == Some(row) { None } else { Some(row) };
                self.open_at = None;
            }
            i if (CHIP..CHIP + 140).contains(&i) => {
                let (row, k) = (((i - CHIP) / 20) as usize, ((i - CHIP) % 20) as usize);
                style::set_custom_color(row, CHIPS.get(k).map(|&h| colorref(chip(h))));
                self.relook(cx);
            }
            i if (OPACITY..OPACITY + 5).contains(&i) => {
                style::set_bar_opacity(OPACITIES[(i - OPACITY) as usize]);
                self.relook(cx);
            }
            RESET_COLORS => {
                style::reset_custom();
                self.open = None;
                self.relook(cx);
            }
            i if (TEMPLATE..TEMPLATE + MAX_TEMPLATES as i32).contains(&i) => {
                let n = (i - TEMPLATE) as usize;
                if n >= self.themes.len() {
                    return;
                }
                if self.del {
                    self.themes.remove(n);
                    style::save_themes(&self.themes);
                    self.del = !self.themes.is_empty();
                    // one of the pair that follows Windows: the fixed look is back
                    if style::follow_sync() {
                        self.relook(cx);
                    }
                } else {
                    self.themes[n].apply();
                    self.relook(cx);
                }
                self.follow = style::follow();
            }
            FOLLOW | FOLLOW_DARK => {
                // the next saved template, round and round
                let light = id == FOLLOW;
                let cur = if light { &self.follow.light } else { &self.follow.dark };
                let next = self.themes.iter().position(|t| t.name == *cur).map_or(0, |n| (n + 1) % self.themes.len());
                if let Some(t) = self.themes.get(next) {
                    style::set_follow(light, &t.name);
                    self.follow = style::follow();
                    self.relook(cx);
                }
            }
            FIXED => {
                style::follow_off();
                self.follow = style::follow();
                self.relook(cx);
            }
            SAVE if self.themes.len() >= MAX_TEMPLATES => {} // a full list: the new one would have no row to be pressed on
            SAVE => {
                let name = |n: usize| format!("{} {n}", t!("Шаблон", "Template", ja: "テンプレート", pt: "Modelo", zh: "模板"));
                let n = (1..).find(|&n| !self.themes.iter().any(|t| t.name == name(n))).unwrap_or(1);
                self.themes.push(Theme::current(&name(n)));
                style::save_themes(&self.themes);
                self.del = false;
            }
            DELETE => self.del = !self.del,
            i if (LANG..LANG + 5).contains(&i) => {
                let l = [Lang::En, Lang::Ru, Lang::Ja, Lang::Pt, Lang::Zh][(i - LANG) as usize];
                winrust_common::set_lang(l);
                cx.run(move || act(Act::Language));
            }
            i if (SIDE..SIDE + 3).contains(&i) => {
                style::set_side([Side::Bottom, Side::Left, Side::Right][(i - SIDE) as usize]);
                self.relook(cx);
            }
            i if (SIZE..SIZE + 3).contains(&i) => {
                style::set_bar_size((i - SIZE) as u8);
                self.relook(cx);
            }
            i if (SHOT_COPY..SHOT_COPY + 3).contains(&i) => {
                let mut o = crate::snip::load_opts(); o.copy_key = (i - SHOT_COPY) as u8; crate::snip::save_opts(&o);
            }
            i if (REC_RES..REC_RES + 4).contains(&i) => {
                let mut o = crate::snip::load_opts(); o.resolution = [0, 720, 1080, 1440][(i - REC_RES) as usize]; crate::snip::save_opts(&o);
            }
            i if (REC_BITRATE..REC_BITRATE + 5).contains(&i) => {
                let mut o = crate::snip::load_opts(); o.bitrate = [0, 4, 8, 16, 24][(i - REC_BITRATE) as usize]; crate::snip::save_opts(&o);
            }
            SHOT_NOTIFY => {
                let mut o = crate::snip::load_opts(); o.notify = !o.notify; crate::snip::save_opts(&o);
            }
            REC_NOTIFY => {
                let mut o = crate::snip::load_opts(); o.rec_notify = !o.rec_notify; crate::snip::save_opts(&o);
            }
            REC_INTERNAL => {
                let mut o = crate::snip::load_opts(); o.internal = !o.internal; crate::snip::save_opts(&o);
            }
            i if (CAPTION_STYLE..CAPTION_STYLE + 2).contains(&i) => { style::ROUND_CAPTION.set(i == CAPTION_STYLE + 1); }
            i if (START_HOME..START_HOME + 2).contains(&i) => { super::start_panel::set_start_home_all(i == START_HOME + 1); }
            i if (START_LAYOUT..START_LAYOUT + 2).contains(&i) => {
                super::start_panel::set_compact_start(i == START_LAYOUT + 1);
            }
            i if (BEHAVIOR..BEHAVIOR + SWITCHES).contains(&i) => self.toggle((i - BEHAVIOR) as usize, cx),
            SHOW_ALL => {
                let on = !style::bar_on_all_displays();
                style::set_bar_on_all_displays(on);
                self.say(cx, if on {
                    t!("Панель на каждом дисплее", "A bar on every display", ja: "すべてのディスプレイにバーを表示します", pt: "Uma barra em cada monitor", zh: "每个显示器上都有任务栏")
                } else {
                    t!("Панель только на главном дисплее", "The bar stays on the main display", ja: "メイン ディスプレイのみにバーを表示します", pt: "A barra fica só no monitor principal", zh: "任务栏仅在主显示器上")
                });
            }
            ISLAND | ISLAND_FOLD => {
                let f = if id == ISLAND { &style::ISLAND } else { &style::ISLAND_THIN };
                f.set(!f.get());
                self.relook(cx);
            }
            i if (ISLAND_SHAPE..ISLAND_SHAPE + 2).contains(&i) => {
                style::ISLAND_NOTCH.set(i > ISLAND_SHAPE);
                self.relook(cx);
            }
            i if (APPS_ON..APPS_ON + 2).contains(&i) => {
                style::set_apps_on(style::AppsOn::ALL[(i - APPS_ON) as usize]);
                self.relook(cx);
            }
            i if (OTHER_BARS..OTHER_BARS + 2).contains(&i) => {
                style::set_other_bars(style::OtherBars::ALL[(i - OTHER_BARS) as usize]);
                self.relook(cx);
            }
            i if (APP_ICON..APP_ICON + style::APP_ICON_SIZES.len() as i32).contains(&i) => {
                style::set_app_icon(style::APP_ICON_SIZES[(i - APP_ICON) as usize]);
                self.relook(cx);
            }
            i if (AUTOHIDE..AUTOHIDE + 3).contains(&i) => {
                let mode = style::AutoHide::ALL[(i - AUTOHIDE) as usize];
                style::set_autohide(mode);
                self.say(cx, match mode {
                    style::AutoHide::Off => t!("Панель всегда на виду", "The bar stays visible", ja: "バーを常に表示", pt: "A barra fica visível", zh: "任务栏始终显示"),
                    style::AutoHide::Smart => t!("Панель прячется под окнами — наведите на край экрана", "The bar hides under windows — point at the screen edge", ja: "バーはウィンドウの下に隠れます — 画面の端にポインターを", pt: "A barra se oculta sob janelas — aponte para a borda", zh: "任务栏被窗口遮挡时隐藏 — 指向屏幕边缘"),
                    style::AutoHide::Always => t!("Панель прячется — наведите на край экрана", "The bar hides — point at the screen edge", ja: "バーが隠れます — 画面の端にポインターを", pt: "A barra se oculta — aponte para a borda", zh: "任务栏已隐藏 — 指向屏幕边缘"),
                });
            }
            CANCEL => self.go(Page::Help, false),
            YES => {
                style::reset_all();
                if !crate::arrange::reset() { cx.run(move || act(Act::Say("Could not reset window layout."))); }
                if !crate::start_icon::save(None) { cx.run(move || act(Act::Say("Could not reset the Start icon."))); }
                super::qs_order::reset(); // the quick settings tiles go back to the design's order too
                crate::reset_shown(); // the tray icons kept on the bar: none
                crate::set_stick(false); // windows do not stick to edges
                super::start_panel::set_compact_start(false);
                super::start_panel::set_start_home_all(false);
                self.tiled = false;
                self.go(Page::Main, false);
                self.relook(cx);
            }
            i if (ANIM..ANIM + 3).contains(&i) => style::set_anim(Anim::ALL[(i - ANIM) as usize]),
            i if (WINDOW_MOTION..WINDOW_MOTION+3).contains(&i) => {
                let mode=style::WindowMotion::ALL[(i-WINDOW_MOTION) as usize];
                if style::set_window_motion(mode) {
                    unsafe { crate::window_motion::stop(); }
                    self.say(cx,match mode{style::WindowMotion::Off=>"Window motion: Off",style::WindowMotion::Center=>"Window motion: Screen center",style::WindowMotion::Icon=>"Window motion: Taskbar icon"});
                } else { self.say(cx,"Could not save window motion setting. Check WinRust folder permissions."); }
            }
            i if (START_MOTION..START_MOTION + 2).contains(&i) => style::set_start_motion(style::StartMotion::ALL[(i - START_MOTION) as usize]),
            i if (DESK_MENU..DESK_MENU + 2).contains(&i) => style::set_desk_menu(style::DeskMenu::ALL[(i - DESK_MENU) as usize]),
            i if (TRANSFER_ENGINE..TRANSFER_ENGINE+2).contains(&i) => style::ADAPTIVE_TRANSFER.set(i==TRANSFER_ENGINE+1),
            ALT_SPACE => {
                self.sys.search_key = !self.sys.search_key;
                let on = self.sys.search_key;
                cx.run(move || act(Act::AltSpace(on)));
            }
            OPEN_LOG => cx.run(move || act(Act::OpenLog)),
            RESTART => cx.close_then(move || act(Act::Restart)),
            CHECK_NOW => {
                if !matches!(self.upd, Upd::Busy(_)) {
                    self.upd = Upd::Busy(None);
                    self.prog = None;
                    self.click_unix = winrust_common::update_progress::now();
                    cx.run(move || act(Act::CheckUpdate));
                }
            }
            AUTO_UPDATE => {
                if let Some(on) = (self.info.auto)() {
                    cx.run(move || act(Act::AutoUpdate(!on)));
                }
            }
            REMOVE => self.go(Page::Rollback, true),
            UNDO => self.go(Page::Upd, false),
            REMOVE_YES => {
                self.go(Page::Upd, false);
                cx.run(move || act(Act::Remove));
            }
            _ => {}
        }
    }

    fn nav(&self, from: Option<i32>, dir: Dir) -> Option<i32> {
        let order: Vec<i32> = self.items.iter().filter(|it| it.id != 0 && it.r.y + it.r.h > self.scroll && it.r.y < self.scroll + self.size.1).map(|it| it.id).collect();
        let n = order.len();
        if n == 0 { return None; }
        let at = from.and_then(|f| order.iter().position(|&o| o == f));
        let i = match (at, dir) {
            (_, Dir::First) | (None, Dir::Down | Dir::Right) => 0,
            (_, Dir::Last) | (None, Dir::Up | Dir::Left) => n.checked_sub(1)?,
            (Some(i), Dir::Up | Dir::Left) => i.saturating_sub(1),
            (Some(i), Dir::Down | Dir::Right) => (i + 1).min(n - 1),
        };
        order.get(i).copied()
    }

    fn settle(&self) -> u32 {
        420
    }

    fn animating(&self, now: u64) -> bool {
        let page = self.page_at.is_none_or(|t| now < t + 420) || self.open_at.is_none_or(|t| now < t + 240);
        page || matches!(self.upd, Upd::Busy(_)) || matches!(self.upd, Upd::Done(t) if now < t + 400)
    }
}

impl SettingsPanel {
    /// One of the switches of the pages (`BEHAVIOR + n`); the ones the bar shows at once say so in a toast.
    fn toggle(&mut self, n: usize, cx: &mut Cx) {
        use style::{ALTTAB_HOVER, CPU_WIDGET, LOAD_GRAPH, PREVIEW_ON_CLICK, PRTSC_REGION, RAM_WIDGET, TRAY_OTHER_MONITORS};
        let text: &'static str = match n {
            0 => return, // was "Hide automatically": the AUTOHIDE row now
            1 => {
                let on = !style::align_left();
                style::set_align_left(on);
                if on {
                    t!("Кнопки прижаты влево", "Buttons are on the left", ja: "ボタンを左に配置しました", pt: "Botões à esquerda", zh: "按钮已靠左")
                } else {
                    t!("Кнопки по центру", "Buttons are centered", ja: "ボタンを中央に配置しました", pt: "Botões centralizados", zh: "按钮已居中")
                }
            }
            2 => {
                let on = !style::start_left();
                style::set_start_left(on);
                if on {
                    t!("Кнопка «Пуск» в левом углу", "Start is in the left corner", ja: "スタートを左端に配置しました", pt: "Iniciar no canto esquerdo", zh: "开始按钮已移到左角")
                } else {
                    t!("Кнопка «Пуск» среди кнопок", "Start is among the buttons", ja: "スタートをボタンの間に戻しました", pt: "Iniciar entre os botões", zh: "开始按钮回到按钮之间")
                }
            }
            3 => {
                let on = !style::alttab_per_monitor();
                style::set_alttab_per_monitor(on);
                if on {
                    t!("Alt+Tab покажет окна только этого монитора", "Alt+Tab lists windows from this monitor only", ja: "Alt+Tab はこのモニターのウィンドウのみ", pt: "Alt+Tab mostra só as janelas deste monitor", zh: "Alt+Tab 仅显示此显示器的窗口")
                } else {
                    t!("Alt+Tab покажет окна всех мониторов", "Alt+Tab lists windows from every monitor", ja: "Alt+Tab はすべてのモニターのウィンドウ", pt: "Alt+Tab mostra as janelas de todos os monitores", zh: "Alt+Tab 显示所有显示器的窗口")
                }
            }
            5..=10 => {
                let f = [&ALTTAB_HOVER, &PREVIEW_ON_CLICK, &PRTSC_REGION, &CPU_WIDGET, &RAM_WIDGET, &LOAD_GRAPH][n - 5];
                f.set(!f.get());
                return self.relook(cx);
            }
            11 => {
                let on = !TRAY_OTHER_MONITORS.get();
                TRAY_OTHER_MONITORS.set(on);
                if on {
                    t!("Выберите значки в меню «⌃» на втором мониторе", "Pick the icons in the “⌃” menu on the second monitor", ja: "2 台目のモニターの「⌃」で選択", pt: "Escolha os ícones no “⌃” do segundo monitor", zh: "在第二台显示器的“⌃”菜单中选择图标")
                } else {
                    t!("На других мониторах трей скрыт", "The tray is hidden on other monitors", ja: "ほかのモニターではトレイを非表示", pt: "Bandeja oculta nos outros monitores", zh: "其他显示器上已隐藏托盘")
                }
            }
            12..=17 => {
                let f = style::BAR_BUTTONS[n - 12];
                f.set(!f.get());
                return self.relook(cx);
            }
            18 => {
                style::NEVER_COMBINE.set(!style::NEVER_COMBINE.get());
                return self.relook(cx);
            }
            19 => {
                style::SHOW_KILL.set(!style::SHOW_KILL.get());
                return self.relook(cx);
            }
            _ => {
                let on = !crate::stick();
                crate::set_stick(on);
                if on {
                    t!("Окна прилипают к краям и друг к другу", "Windows snap to edges and each other", ja: "ウィンドウが端やほかのウィンドウに吸着します", pt: "As janelas grudam nas bordas", zh: "窗口会吸附到边缘和其他窗口")
                } else {
                    t!("Окна двигаются свободно", "Windows move freely", ja: "ウィンドウは自由に移動します", pt: "As janelas se movem livremente", zh: "窗口可自由移动")
                }
            }
        };
        self.say(cx, text);
    }
}

#[cfg(test)]
mod tests;

/// Bytes as "3.2 MB".
fn size_text(bytes: u64) -> String {
    if bytes >= 1 << 20 { format!("{:.1} MB", bytes as f64 / f64::from(1u32 << 20)) } else { format!("{} KB", bytes.div_ceil(1024)) }
}

/// What the updater is doing, in a line: the phase, the file in hand of how many, and for a download how much of it is in.
pub(super) fn progress_label(p: &winrust_common::update_progress::Progress) -> String {
    match p.phase.as_str() {
        "check" => t!("Связываюсь с GitHub…", "Contacting GitHub…").to_string(),
        "download" => {
            let bytes = if p.size > 0 { format!(" \u{b7} {} / {}", size_text(p.got), size_text(p.size)) } else if p.got > 0 { format!(" \u{b7} {}", size_text(p.got)) } else { String::new() };
            format!("{} {} / {} \u{b7} {}{}", t!("Загрузка", "Downloading"), p.index, p.total, p.name, bytes)
        }
        "install" => format!("{} {} / {} \u{b7} {}", t!("Установка", "Installing"), p.index, p.total, p.name),
        "done" => format!("{} {}", t!("Обновлено до", "Updated to"), p.msg),
        "uptodate" => format!("{} ({})", t!("Установлена последняя версия", "Already up to date"), p.msg),
        "off" => t!("Автообновление выключено: включите его ниже", "Automatic updates are off: turn them on below").to_string(),
        _ => format!("{}: {}", t!("Не удалось обновить", "The update failed"), p.msg.chars().take(70).collect::<String>()),
    }
}
