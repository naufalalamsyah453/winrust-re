//! How the Task Manager looks: TaskManager.html drawn with `winrust-ui` (the sidebar, the head, the ten pages, the toast). It
//! only reads the window's state ([`Tm`]) and names its items; what a click does is `app.rs`.
use std::sync::LazyLock;

use crate::{
    app::*,
    boost,
    data::*,
    look::{self, *},
    model::*,
    perfview::*,
};
use winrust_ui::{
    anim::{EASE, LINEAR, SPRING},
    frame::{Frame, Hot, Id, WIN_CLOSE, WIN_MAX, WIN_MIN},
    gfx::{Align, Canvas, Font, Rect, Rgba},
    widgets::{
        field::{FieldStyle, field_with},
        list::{ListLook, columns as header, grips, list_with},
        scroll::scroll,
    },
};

pub mod slowpage;
mod perfpage;
mod procpage;
mod runpage;
mod setpage;
mod speedpage;
mod tablepage;
mod userpage;
pub use speedpage::*;
pub use userpage::*;

pub const HEAD_H: f32 = 64.0;
pub const SIDE_W: f32 = 228.0;
fn side_width(w: f32) -> f32 { if w < 1000.0 { 64.0 } else { SIDE_W } }
const F13: Font = Font::new(13.0, 400);
const F13M: Font = Font::new(13.0, 500);
const F12: Font = Font::new(12.0, 400);
const F12M: Font = Font::new(12.0, 500);

fn ink(a: f32) -> Rgba {
    Rgba::white(a)
}

/// `.cell`-sized numbers: 13 px, digits of one width.
fn num() -> Font {
    F13.tabular()
}

// ---------------------------------------------------------------------------------------------------------------------
// what the pages are made of

/// What a toast, a tip or a menu says of a process: the reasons on one line (the mockup's `title`), without the first line's
/// "Why flagged:" and the rating words.
pub fn tip_line(tip: &str) -> String {
    tip.lines().skip(1).map(|l| l.split_once(" — ").map_or(l, |(_, r)| r)).collect::<Vec<_>>().join(" · ")
}

/// What the memory card shows: bytes in use, in the standby cache, free, and in all.
#[derive(Clone, Copy, Debug)]
pub struct MemView {
    pub total: u64,
    pub used: u64,
    pub standby: u64,
    pub free: u64,
}

impl Tm {
    pub fn mem_view(&self) -> MemView {
        if let Some(dm) = &self.demo {
            return dm.mem;
        }
        let d = &self.d;
        let (total, used) = (d.sys.total_memory(), d.sys.used_memory());
        let standby = (d.sample.mem_standby + d.sample.mem_modified).min(total.saturating_sub(used));
        MemView { total, used, standby, free: total.saturating_sub(used + standby) }
    }

    pub fn proc_count(&self) -> usize {
        self.demo.as_ref().map_or_else(|| self.d.meminfo.processes as usize, |dm| dm.processes)
    }

    fn gb(b: u64) -> String {
        format!("{:.1} GB", b as f64 / 1_073_741_824.0)
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// small shapes

/// A pill (`height:22px; padding:0 8px; border-radius:6px; 12px/500`) with an optional icon; its width, drawn at `x`, centred on `cy`.
#[allow(clippy::too_many_arguments)] // the design's pill: where, what, the two colours, the icon, the dot
fn pill(c: &mut Canvas<'_>, x: f32, cy: f32, text: &str, bg: Rgba, fg: Rgba, icon: Option<(&'static str, f32)>, dot: bool) -> f32 {
    let tw = c.measure(text, F12M).ceil();
    let lead = if icon.is_some() { icon.map_or(0.0, |i| i.1) + 5.0 } else if dot { 6.0 + 6.0 } else { 0.0 };
    let w = 16.0 + lead + tw;
    let r = Rect::new(x, cy - 11.0, w, 22.0);
    c.fill(r, 6.0, bg);
    let mut tx = x + 8.0;
    if let Some((d, s)) = icon {
        c.icon(d, (tx + s / 2.0, cy), s, 2.4, fg, 0.0);
        tx += s + 5.0;
    } else if dot {
        c.circle(tx + 3.0, cy, 3.0, fg);
        tx += 12.0;
    }
    c.text(text, Rect::new(tx, r.y, tw + 2.0, r.h), F12M, fg, Align::Start);
    w
}

fn pill_w(c: &mut Canvas<'_>, text: &str, icon: Option<f32>, dot: bool) -> f32 {
    16.0 + icon.map_or(if dot { 12.0 } else { 0.0 }, |s| s + 5.0) + c.measure(text, F12M).ceil()
}

/// The switch of the design: 36 x 20, a knob of 16. `id` is its item.
fn switch(c: &mut Canvas<'_>, f: &mut Frame<'_>, id: Id, x: f32, cy: f32, on: bool) -> Hot {
    let r = Rect::new(x, cy - 10.0, 36.0, 20.0);
    let hot = f.focusable(id, r);
    f.hand();
    let t = f.tween(id, 2, f32::from(on), 180, SPRING);
    c.fill(r, 10.0, ink(0.16).mix(accent(), t.clamp(0.0, 1.0)));
    c.circle(r.x + 10.0 + 16.0 * t, r.cy(), 8.0, Rgba::pure_white(1.0));
    if hot.focus {
        c.ring(r.inset(-3.0), 13.0, 2.0, focus_ring().fade(0.9));
    }
    hot
}

/// A segmented control of the design (`role=radiogroup`): the trough `well`, the chosen segment raised in `ink .1`; item `id + i`.
fn seg(c: &mut Canvas<'_>, f: &mut Frame<'_>, id: Id, right: f32, cy: f32, labels: &[&str], sel: usize) {
    let widths: Vec<f32> = labels.iter().map(|l| c.measure(l, F12M).ceil() + 24.0).collect();
    let total: f32 = widths.iter().sum::<f32>() + 4.0;
    let r = Rect::new(right - total, cy - 16.0, total, 32.0);
    c.fill(r, 9.0, WELL);
    let mut x = r.x + 2.0;
    for (i, l) in labels.iter().enumerate() {
        let b = Rect::new(x, r.y + 2.0, widths[i], 28.0);
        let hot = f.focusable(id + i as Id, b);
        f.hand();
        let on = f.tween(id + i as Id, 2, f32::from(i == sel), 180, EASE);
        c.fill(b, 7.0, ink(0.10 * on + 0.04 * hot.hover * (1.0 - on)));
        c.text(l, b, F12M, T3.mix(T1, on.max(0.6 * hot.hover)), Align::Center);
        if hot.focus {
            c.ring(b.inset(-2.0), 9.0, 2.0, focus_ring().fade(0.9));
        }
        x += widths[i];
    }
}

/// A button of the design's `.btn.ghost`: `bg` and `fg` at rest, the plate takes more ink under the pointer.
#[allow(clippy::too_many_arguments)] // the design's `.btn.ghost`: where, what, its colours at rest and under the pointer
fn ghost(c: &mut Canvas<'_>, f: &mut Frame<'_>, id: Id, r: Rect, label: &str, bg: Rgba, fg: Rgba, hover_bg: Rgba) -> Hot {
    let hot = f.focusable(id, r);
    f.hand();
    c.transformed(r.cx(), r.cy(), 1.0 - 0.03 * hot.press, 0.0, 0.0, |c| {
        c.fill(r, 9.0, bg.mix(hover_bg, hot.hover));
        c.text(label, r, F12M, fg, Align::Center);
    });
    if hot.focus {
        c.ring(r.inset(-3.0), 12.0, 2.0, focus_ring().fade(0.9));
    }
    hot
}

/// The tile of an app that has none of its own (or a made-up one): a gradient and a glyph.
fn tile(c: &mut Canvas<'_>, r: Rect, t: Tile) {
    c.gradient_angle(r, (r.w / 4.0).round().max(4.0), 160.0, &[(0.0, rgb(t.from)), (1.0, rgb(t.to))]);
    c.icon(t.glyph, (r.cx(), r.cy()), r.w * 0.6, 2.2, Rgba::pure_white(1.0), 0.0);
}

impl Tm {
    /// The icon of the file at `path` in `r`: a made-up app's tile, the file's own icon, or the system's "application".
    fn app_icon(&self, c: &mut Canvas<'_>, path: Option<&str>, r: Rect) {
        use windows::Win32::UI::WindowsAndMessaging::HICON;
        if let Some(p) = path
            && let Some(t) = crate::demo::tile_of(p)
        {
            return tile(c, r, t);
        }
        let icon = path.and_then(|p| self.d.res.get(p)).map_or(0, |x| x.icon);
        let icon = if icon != 0 { icon } else { self.d.res.generic_icon };
        if icon != 0 {
            c.hicon(HICON(icon as *mut _), r, 1.0);
        } else {
            tile(c, r, T_APP);
        }
    }

    /// Whether the file at `path` has an icon to show (else the page draws a letter tile).
    pub(super) fn has_icon(&self, path: &str) -> bool {
        crate::demo::tile_of(path).is_some() || self.d.res.get(path).is_some_and(|r| r.icon != 0)
    }

    /// The icon for a process named `name` (what the history says is the top consumer).
    fn icon_named(&self, name: &str) -> Option<String> {
        if self.is_demo() {
            return crate::demo::path_named(name);
        }
        let key = name.to_lowercase();
        self.d.procs.iter().find(|p| p.name.to_lowercase().trim_end_matches(".exe") == key.trim_end_matches(".exe")).and_then(|p| p.exe.clone())
    }

    // -----------------------------------------------------------------------------------------------------------------
    // the frame

    pub fn paint(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
        let (w, h) = f.size;
        self.size = (w, h);
        self.apply_theme();
        c.fill(Rect::new(0.0, 0.0, w, h), 0.0, WIN);
        let side = side_width(w);
        self.sidebar(c, f, h);
        let mw = w - side;
        self.head(c, f, side, mw);
        let body = Rect::new(side, HEAD_H, mw, h - HEAD_H);
        match self.page {
            Page::Processes => self.page_processes(c, f, body),
            Page::Performance => self.page_perf(c, f, body),
            Page::Users => self.page_users(c, f, body),
            Page::Boost => self.page_speed(c, f, body),
            Page::Settings => self.page_settings(c, f, body),
            Page::Insights => self.page_insights(c, f, body),
            _ => self.page_table(c, f, body),
        }
        if self.demo.as_ref().is_some_and(|d| d.hook != crate::demo::Hook::None) {
            f.item(ID_DEMO, Rect::new(0.0, 0.0, 1.0, 1.0));
        }
        self.draw_run(c, f, w, h);
        self.draw_toast(c, f, w, h);
    }

    // -----------------------------------------------------------------------------------------------------------------
    // the sidebar

    fn nav_count(&self, p: Page) -> String {
        match p {
            Page::Processes => self.proc_count().to_string(),
            Page::Startup => self.d.startup.iter().filter(|s| s.enabled).count().to_string(),
            Page::Services => self.demo.as_ref().map_or(self.d.svcs.len(), |dm| dm.svc_total).to_string(),
            Page::Rules => self.d.rules.len().to_string(),
            Page::Insights if self.slow.n > 0 => self.slow.n.to_string(),
            _ => String::new(),
        }
    }

    fn sidebar(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, h: f32) {
        let side = side_width(self.size.0);
        let compact = side < SIDE_W;
        c.fill(Rect::new(0.0, 0.0, side, h), 0.0, SIDE);
        c.fill(Rect::new(side - 1.0, 0.0, 1.0, h), 0.0, ink(0.05));
        // the title: 22 px mark and "Task Manager"
        let mark = Rect::new(if compact { (side - 22.0) / 2.0 } else { 20.0 }, 23.0, 22.0, 22.0);
        tile(c, mark, T_WIN);
        c.icon(NAV_PERF, (mark.cx(), mark.cy()), 14.0, 2.4, Rgba::pure_white(1.0), 0.0);
        if !compact {
            c.text(t!("Диспетчер задач", "Task Manager", ja: "タスク マネージャー", pt: "Gerenciador de Tarefas", zh: "任务管理器"), Rect::new(52.0, 16.0, 150.0, 36.0), Font::new(14.0, 600), T1, Align::Start);
        }
        let icons = [NAV_PROC, NAV_PERF, NAV_HIST, NAV_START, NAV_USERS, NAV_DET, NAV_SVC, NAV_BOOST, NAV_SLOW, NAV_RULES, NAV_SET];
        for (i, &p) in NAV_PAGES.iter().enumerate() {
            let y = if i < 7 { 66.0 + i as f32 * 38.0 } else { 355.0 + (i - 7) as f32 * 38.0 };
            if i == 7 {
                c.fill(Rect::new(if compact { 12.0 } else { 24.0 }, 342.0, side - if compact { 24.0 } else { 49.0 }, 1.0), 0.0, ink(0.06));
            }
            let r = Rect::new(if compact { 8.0 } else { 12.0 }, y, side - if compact { 16.0 } else { 25.0 }, 36.0);
            let cur = p == self.page;
            let hot = f.focusable(ID_NAV + i as Id, r);
            f.hand();
            let on = f.tween(ID_NAV + i as Id, 2, f32::from(cur), 160, EASE);
            c.fill(r, 10.0, ink(0.05 * hot.hover * (1.0 - on)));
            c.fill(r, 10.0, accent().alpha(0.16 * on));
            let col = T2.mix(T1, on.max(0.0));
            c.icon(icons[i], (if compact { r.cx() } else { r.x + 12.0 + 8.5 }, r.cy()), 17.0, 1.8, col, 0.0);
            if compact {
                f.tip(nav_label(p));
            } else {
                c.text(nav_label(p), Rect::new(r.x + 41.0, r.y, 130.0, r.h), F13M, col, Align::Start);
            }
            let n = self.nav_count(p);
            if !compact && !n.is_empty() {
                c.text(&n, Rect::new(r.x, r.y, r.w - 12.0, r.h), F12.tabular(), T3, Align::End);
            }
            if hot.focus {
                c.ring(r.inset(-2.0), 12.0, 2.0, focus_ring().fade(0.9));
            }
        }
        // the card at the bottom: two meters and the counts
        // Never put the summary card over the last navigation items.
        if compact || h < 680.0 { return; }
        let card = Rect::new(12.0, h - 16.0 - 139.0, side - 25.0, 139.0);
        c.fill(card, 12.0, ink(0.04));
        let (cpu, mem) = (self.d.cpu_total, self.d.mem_pct);
        for (k, (label, v)) in [(t!("ЦП", "CPU", ja: "CPU", pt: "CPU", zh: "CPU"), cpu), (t!("Память", "Memory", ja: "メモリ", pt: "Memória", zh: "内存"), mem)].into_iter().enumerate() {
            let y = card.y + 12.0 + k as f32 * 36.0;
            c.text(label, Rect::new(card.x + 12.0, y, 100.0, 16.0), F12, T2, Align::Start);
            c.text(&format!("{v:.0}%"), Rect::new(card.x + 12.0, y, card.w - 24.0, 16.0), F12.tabular(), T1, Align::End);
            let bar = Rect::new(card.x + 12.0, y + 22.0, card.w - 24.0, 4.0);
            c.fill(bar, 2.0, ink(0.08));
            c.fill(Rect::new(bar.x, bar.y, bar.w * (v / 100.0).clamp(0.0, 1.0), 4.0), 2.0, accent());
        }
        let sy = card.y + 84.0;
        c.fill(Rect::new(card.x + 12.0, sy, card.w - 24.0, 1.0), 0.0, ink(0.06));
        let threads = self.demo.as_ref().map_or(self.d.meminfo.threads, |dm| dm.threads);
        for (k, (label, v)) in [(t!("Процессы", "Processes", ja: "プロセス", pt: "Processos", zh: "进程"), self.proc_count().to_string()), (t!("Потоки", "Threads", ja: "スレッド", pt: "Threads", zh: "线程"), crate::ui::group_thousands(u64::from(threads)).replace(',', " "))].into_iter().enumerate() {
            let y = sy + 9.0 + k as f32 * 19.0;
            c.text(label, Rect::new(card.x + 12.0, y, 100.0, 15.0), F12, T2, Align::Start);
            c.text(&v, Rect::new(card.x + 12.0, y, card.w - 24.0, 15.0), F12.tabular(), T1, Align::End);
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // the head: the title, the search, the buttons of the page, the window's buttons

    fn head(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, x0: f32, mw: f32) {
        let title = nav_label(self.page);
        let tfont = Font::new(20.0, 600).tracking(-0.01);
        let tw = c.measure(title, tfont).ceil();
        // the window's buttons: 26 round, 8 apart, 12 from the edge
        let bx = if !winrust_common::style::ROUND_CAPTION.get() {
            winrust_ui::widgets::caption::win11_buttons(c, f, Rect::new(x0, 0.0, mw, HEAD_H), &winrust_ui::widgets::caption::THREE_BUTTONS)
        } else {
        let right = x0 + mw - 12.0;
        let bx = right - 94.0;
        for (i, (id, d)) in [(WIN_MIN, "M6 12h12"), (WIN_MAX, if f.maximized() { "M8.5 8.5h9v9h-9zM6 15V6h9" } else { "M6.5 6.5h11v11h-11z" }), (WIN_CLOSE, "M7 7l10 10M17 7L7 17")].into_iter().enumerate() {
            let b = Rect::new(bx + i as f32 * 34.0, HEAD_H / 2.0 - 13.0, 26.0, 26.0);
            let hot = f.item(id, b);
            f.hand();
            let glide = f.tween(id, 2, f32::from(f.hover == Some(id)), 280, SPRING);
            let (bg, col) = if id == WIN_CLOSE { (ink(0.07).mix(look::red_soft(0.22), hot.hover), T2.mix(look::RED, hot.hover)) } else { (ink(0.07 + 0.09 * hot.hover), T2.mix(T1, hot.hover)) };
            c.transformed(b.cx(), b.cy(), 1.0 - 0.14 * hot.press, 0.0, 0.0, |c| {
                c.fill(b, 13.0, bg);
                let (dy, k, turn) = match id {
                    WIN_MIN => (2.0 * glide, 1.0, 0.0),
                    WIN_MAX => (0.0, 1.0 + 0.2 * glide, 0.0),
                    _ => (0.0, 1.0, 90.0 * glide),
                };
                c.icon(d, (b.cx(), b.cy() + dy), 12.0 * k, 2.4, col, turn);
            });
            if hot.focus {
                c.ring(b.inset(-3.0), 16.0, 2.0, focus_ring().fade(0.9));
            }
        }
            bx
        };
        // the buttons of the page, right to left
        let acts = self.head_actions();
        let compact = mw < 880.0;
        let mut rx = bx - 20.0;
        let mut rects = vec![Rect::default(); acts.len()];
        for (i, (a, label, icon, enabled)) in acts.iter().enumerate().rev() {
            let labeled = !compact && !label.is_empty();
            let w = if labeled { 12.0 + 15.0 + 8.0 + c.measure(label, F13M).ceil() + 12.0 } else { 34.0 };
            let r = Rect::new(rx - w, 15.0, w, 34.0);
            rx -= w + 8.0;
            rects[i] = r;
            let id = ID_ACT + i as Id;
            let danger = *a == HeadAct::Do(Act::EndTask) || *a == HeadAct::Do(Act::SvcStop) || *a == HeadAct::Do(Act::RuleDelete);
            let pressed = *a == HeadAct::Do(Act::Efficiency) && self.selected_row().is_some_and(|r| !r.pids.is_empty() && r.pids.iter().all(|p| self.d.efficiency.contains(p)));
            let hot = f.focusable(id, r);
            f.hand();
            let (bg, hbg, fg) = if pressed {
                (accent().alpha(0.18), accent().alpha(0.26), acc_text())
            } else if danger && *enabled {
                (look::red_soft(0.12), look::red_soft(0.16), look::RED)
            } else {
                (ink(0.06), ink(0.1), T1)
            };
            let op = if *enabled { 1.0 } else { 0.4 };
            c.transformed(r.cx(), r.cy(), 1.0 - 0.03 * hot.press, 0.0, 0.0, |c| {
                c.faded(op, |c| {
                    c.fill(r, 10.0, bg.mix(hbg, hot.hover));
                    if labeled {
                        c.icon(icon, (r.x + 12.0 + 7.5, r.cy()), 15.0, 2.0, fg, 0.0);
                        c.text(label, Rect::new(r.x + 12.0 + 15.0 + 8.0, r.y, r.w, r.h), F13M, fg, Align::Start);
                    } else {
                        c.icon(icon, (r.cx(), r.cy()), 18.0, 3.0, fg, 0.0);
                    }
                });
            });
            if !label.is_empty() {
                f.tip(*label);
            }
            if hot.focus {
                c.ring(r.inset(-3.0), 13.0, 2.0, focus_ring().fade(0.9));
            }
        }
        self.head_rects = rects;
        // Title and search share the remaining space, after the action and window buttons.
        let room = (rx - x0 - 32.0).max(0.0);
        let title_w = if self.page_has_search() { tw.min((room - 120.0).max(0.0)) } else { tw.min(room) };
        c.text_fit(title, Rect::new(x0 + 24.0, 0.0, title_w + 4.0, HEAD_H), tfont, T1, Align::Start);
        if self.page_has_search() {
            let sx = x0 + 24.0 + title_w + 16.0;
            let sw = 280.0f32.min((rx - sx - 8.0).max(1.0));
            let r = Rect::new(sx, 15.0, sw, 34.0);
            let ph = match self.page {
                Page::Services => t!("Поиск служб", "Search services", ja: "サービスを検索", pt: "Pesquisar serviços", zh: "搜索服务"),
                Page::Startup => t!("Поиск в автозагрузке", "Search startup apps", ja: "スタートアップ アプリを検索", pt: "Pesquisar apps de inicialização", zh: "搜索启动应用"),
                Page::History => t!("Поиск по приложению или времени", "Search by app or time", ja: "アプリまたは時刻で検索", pt: "Pesquisar por app ou hora", zh: "按应用或时间搜索"),
                Page::Rules => t!("Поиск правил", "Search rules", ja: "ルールを検索", pt: "Pesquisar regras", zh: "搜索规则"),
                Page::Details => t!("Поиск по имени, PID или командной строке", "Search by name, PID or command line", ja: "名前、PID、コマンド ラインで検索", pt: "Pesquisar por nome, PID ou linha de comando", zh: "按名称、PID 或命令行搜索"),
                _ => t!("Введите имя, издателя или PID для поиска", "Search by name, publisher or PID", ja: "名前、発行元、または PID で検索", pt: "Pesquisar por nome, editor ou PID", zh: "按名称、发布者或 PID 搜索"),
            };
            let st = FieldStyle { icon: Some(I_SEARCH), clear: false, pad: 12.0, ..FieldStyle::INPUT };
            field_with(c, f, ID_SEARCH, r, &mut self.search, ph, &st);
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // the toast

    fn draw_toast(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, w: f32, h: f32) {
        let Some(t) = self.toast.as_mut() else { return };
        let born = *t.born.get_or_insert(f.now);
        let age = f.now.saturating_sub(born);
        if age >= TOAST_MS {
            self.toast = None;
            return;
        }
        // keeps frames coming for as long as it shows (the glide of an item that was retargeted at its birth)
        f.tween(-5000, 9, t.serial as f32, TOAST_MS as u32, LINEAR);
        let p = age as f32 / TOAST_MS as f32;
        let (op, dy) = if p < 0.12 {
            let k = EASE.ease(p / 0.12);
            (k, 10.0 * (1.0 - k))
        } else if p < 0.85 {
            (1.0, 0.0)
        } else {
            (1.0 - (p - 0.85) / 0.15, 0.0)
        };
        let tw = c.measure(&t.text, F13M).ceil();
        let r = Rect::new(((w - (16.0 + 8.0 + 10.0 + tw + 16.0)) / 2.0).round(), h - 20.0 - 40.0, 16.0 + 8.0 + 10.0 + tw + 16.0, 40.0);
        let (text, dot) = (t.text.clone(), t.dot);
        c.faded(op, |c| {
            c.transformed(0.0, 0.0, 1.0, 0.0, dy, |c| {
                c.outside(r, 20.0, |c| c.shadow(r, 20.0, 16.0, 40.0, Rgba::css(0, 0, 0, 0.5)));
                c.fill(r, 20.0, MENU);
                c.ring(r.inset(-1.0), 21.0, 1.0, Rgba::css(0, 0, 0, 0.5));
                c.ring(r, 20.0, 1.0, ink(0.1));
                c.circle(r.x + 16.0 + 4.0, r.cy(), 4.0, dot);
                c.text(&text, Rect::new(r.x + 16.0 + 8.0 + 10.0, r.y, tw + 2.0, r.h), F13M, T1, Align::Start);
            });
        });
    }
}

use winrust_ui::widgets::look::MENU;

fn lower_first(s: &str) -> String {
    let mut ch = s.chars();
    ch.next().map_or(String::new(), |f| f.to_lowercase().chain(ch).collect())
}

fn nav_name_col() -> &'static str {
    t!("Имя", "Name", ja: "名前", pt: "Nome", zh: "名称")
}

fn suspect_label(sev: u8) -> &'static str {
    crate::suspect::sev_word(sev)
}

/// The sort arrow of a header, `↓` for the descending order (the biggest first), `↑` for the other.
fn arrow(c: &mut Canvas<'_>, cx: f32, cy: f32, col: Rgba, desc: bool) {
    c.icon(I_ARROW_DOWN, (cx, cy), 10.0, 2.6, col, if desc { 0.0 } else { 180.0 });
}

/// The history's time, `2026-11-27 16:58` -> `16:58`, as the design shows it; a time that is only a clock stays.
fn hist_time(s: &str) -> String {
    s.split_whitespace().last().unwrap_or(s).to_string()
}

pub fn fmt_mem_mb(b: u64) -> String {
    let mb = b as f64 / 1_048_576.0;
    if mb >= 100.0 { format!("{} MB", crate::ui::group_thousands(mb.round() as u64).replace(',', " ")) } else { format!("{mb:.1} MB") }
}

/// A user's memory: gigabytes from one up, megabytes below.
pub fn fmt_mem_gb(b: u64) -> String {
    if b >= 1_073_741_824 { format!("{:.1} GB", b as f64 / 1_073_741_824.0) } else { format!("{} MB", (b as f64 / 1_048_576.0).round()) }
}

#[cfg(test)]
mod responsive_sidebar_tests {
    use super::*;
    #[test]
    fn a_half_screen_keeps_navigation_without_wasting_the_body() {
        assert_eq!(side_width(800.0), 64.0);
        assert!(800.0 - side_width(800.0) >= 720.0);
        assert_eq!(side_width(1280.0), SIDE_W);
    }
}
