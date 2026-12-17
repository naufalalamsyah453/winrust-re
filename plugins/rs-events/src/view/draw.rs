//! Painting, by the mockup's measures: the caption (44), the logs (216 wide), the bar over the events (52), the events (rows of 56
//! under the headings of their days), the details (348 wide, or all the room when expanded), the status bar (28).
use winrust_common::style;
use winrust_ui::anim::now_ms;
use winrust_ui::frame::{Frame, WIN_CLOSE, WIN_MAX, WIN_MIN};
use winrust_ui::gfx::{Align, Canvas, Font, Rect, Rgba};
use winrust_ui::widgets::button::{self, Kind as Btn};
use winrust_ui::widgets::field::{self, FieldStyle};
use winrust_ui::widgets::list::{Heading, ListLook, list_grouped};
use winrust_ui::widgets::look::{self as wl, T1, T2, T3};
use winrust_ui::widgets::scroll;

use super::look::*;
use super::*;
use crate::model::source;
use crate::query::LEVELS;
use crate::values::{Kind, Row};

pub const CAPTION: f32 = 44.0;
const NAV_W: f32 = 216.0;
const BAR_H: f32 = 52.0;
const STATUS_H: f32 = 28.0;
const DET_W: f32 = 348.0;
const ROW_H: f32 = 56.0;
const HEAD_H: f32 = 32.0;
const LIST: ListLook = ListLook { gap: 0.0, radius: 8.0, inset: 8.0, top: 0.0, bottom: 8.0 };
/// What the details show of a message at most (a log can hold one of megabytes); the copy has all of it.
const SHOWN_TEXT: usize = 20_000;

fn ink(a: f32) -> Rgba {
    Rgba::white(a)
}

/// `.fld`: the box is drawn here (ink .06, an edge of .08, the accent ring when focused), the toolkit's field does the text.
fn fld(c: &mut Canvas<'_>, f: &mut Frame<'_>, id: Id, r: Rect, tf: &mut TextField, placeholder: &str) {
    const ST: FieldStyle = FieldStyle { font: BODY, icon: Some(SEARCH), clear: true, bare: true, radius: 8.0, pad: 8.0 };
    let focused = f.focused(id);
    c.fill(r, 8.0, ink(0.06));
    c.ring(r.inset(0.5), 7.5, 1.0, ink(0.08));
    if focused {
        c.ring(r.inset(0.75), 7.25, 1.5, wl::accent());
    }
    field::field_with(c, f, id, r, tf, placeholder, &ST);
}

/// Groups of three digits: "1 000".
pub fn group(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push('\u{2009}');
        }
        out.push(ch);
    }
    out
}

/// The logs the list at the left shows: the four of Windows and the others, as the search finds them.
pub fn nav_logs(v: &Viewer) -> (Vec<String>, Vec<String>) {
    let words = v.lq.text.as_str();
    let win = logs::WINDOWS.iter().filter(|p| logs::windows_match(p, words)).map(|p| (*p).to_owned()).collect();
    let others = logs::find(&v.others, words).into_iter().map(|l| l.path.clone()).collect();
    (win, others)
}

pub fn paint(v: &mut Viewer, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
    let (w, h) = f.size;
    c.fill(Rect::new(0.0, 0.0, w, h), 0.0, WIN);
    caption(v, c, f, Rect::new(0.0, 0.0, w, CAPTION));
    nav(v, c, f, Rect::new(0.0, CAPTION, NAV_W, h - CAPTION));
    main(v, c, f, Rect::new(NAV_W, CAPTION, w - NAV_W, h - CAPTION));
    if v.clicks.contains(&ID_DEMO_DIALOG) {
        f.item(ID_DEMO_DIALOG, Rect::new(w / 2.0, h / 2.0, 1.0, 1.0));
    }
}

fn caption(v: &mut Viewer, c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect) {
    c.fill(r, 0.0, BAR);
    let tile = Rect::new(12.0, r.cy() - 10.0, 20.0, 20.0);
    c.fill(tile, 6.0, Rgba::hex(0x8b7ff0).alpha(1.0));
    c.icon(APP_GLYPH, (tile.cx(), tile.cy()), 12.0, 2.6, Rgba::new(0x15 as f32 / 255.0, 0x0f as f32 / 255.0, 0x3d as f32 / 255.0, 1.0), 0.0);
    c.text(&v.title_text(), Rect::new(40.0, r.y, 400.0, r.h), Font::new(13.0, 500), T1, Align::Start);
    // the window's buttons: 28, 8 apart, 8 from the edge
    let first = if !winrust_common::style::ROUND_CAPTION.get() {
        winrust_ui::widgets::caption::win11_buttons(c, f, r, &winrust_ui::widgets::caption::THREE_BUTTONS)
    } else {
    let mut x = r.w - 8.0 - 3.0 * 28.0 - 2.0 * 8.0;
    let max_d = if f.maximized() { "M8 8h8v8H8z" } else { "M6 6h12v12H6z" };
    let btns = [(WIN_MIN, "M6 12h12"), (WIN_MAX, max_d), (WIN_CLOSE, "M6 6l12 12M18 6L6 18")];
    let first = x;
    for (id, d) in btns {
        let b = Rect::new(x, r.cy() - 14.0, 28.0, 28.0);
        let hot = f.item(id, b);
        f.hand();
        f.tip(match id {
            WIN_MIN => t!("Свернуть", "Minimize", ja: "最小化", pt: "Minimizar", zh: "最小化"),
            WIN_MAX if f.maximized() => t!("Восстановить", "Restore", ja: "元に戻す", pt: "Restaurar", zh: "还原"),
            WIN_MAX => t!("Развернуть", "Maximize", ja: "最大化", pt: "Maximizar", zh: "最大化"),
            _ => t!("Закрыть", "Close", ja: "閉じる", pt: "Fechar", zh: "关闭"),
        });
        let k = 1.0 - 0.08 * hot.press;
        c.transformed(b.cx(), b.cy(), k, 0.0, 0.0, |c| {
            if id == WIN_CLOSE && hot.hover > 0.0 {
                c.fill(b, 14.0, ink(0.07).mix(wl::DANGER, hot.hover));
                c.icon(d, (b.cx(), b.cy()), 12.0, 2.2, T2.mix(Rgba::pure_white(1.0), hot.hover), 0.0);
            } else {
                c.fill(b, 14.0, ink(0.07 + 0.07 * hot.hover));
                c.icon(d, (b.cx(), b.cy()), 12.0, 2.2, T2.mix(T1, hot.hover), 0.0);
            }
        });
        if hot.focus {
            c.ring(b.inset(-3.0), 17.0, 2.0, wl::focus_ring());
        }
        x += 36.0;
    }
        first
    };
    if !v.admin {
        let font = SMALL;
        let label = admin_label();
        let bw = 10.0 + 13.0 + 6.0 + c.measure(label, font).ceil() + 10.0;
        let b = Rect::new(first - 8.0 - bw, r.cy() - 14.0, bw, 28.0);
        let hot = f.focusable(ID_ADM, b);
        f.hand();
        f.tip(t!("Без прав администратора журнал «Безопасность» закрыт и журналы нельзя очищать", "Without administrator rights the Security log is closed and logs can’t be cleared", ja: "管理者権限がないと、セキュリティ ログは開けず、ログを消去することもできません", pt: "Sem direitos de administrador, o log de Segurança fica fechado e os logs não podem ser limpos", zh: "没有管理员权限时，安全日志无法打开，也不能清除日志"));
        c.fill(b, 8.0, ink(0.07 + 0.05 * hot.hover));
        let col = T2.mix(T1, hot.hover);
        c.icon(SHIELD, (b.x + 10.0 + 6.5, b.cy()), 13.0, 2.0, col, 0.0);
        c.text(label, Rect::new(b.x + 29.0, b.y, bw - 29.0, b.h), font, col, Align::Start);
        focus(c, b, 8.0, hot.focus);
    }
}

fn focus(c: &mut Canvas<'_>, r: Rect, radius: f32, on: bool) {
    if on {
        c.ring(r.inset(-3.0), radius + 3.0, 2.0, wl::focus_ring());
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// the logs

fn nav(v: &mut Viewer, c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect) {
    c.fill(r, 0.0, WELL);
    c.fill(Rect::new(r.x + r.w - 1.0, r.y, 1.0, r.h), 0.0, ink(0.07));
    // the computer, and its errors of the day
    let (ti, tb) = tile(280.0);
    let tile = Rect::new(16.0, r.y + 16.0, 36.0, 36.0);
    c.fill(tile, 10.0, tb);
    c.icon(PC, (tile.cx(), tile.cy()), 18.0, 1.8, ti, 0.0);
    let tx = tile.x + 46.0;
    let name = if v.computer.is_empty() { "PC" } else { v.computer.as_str() };
    c.text_fit(name, Rect::new(tx, tile.y + 2.0, r.w - tx - 16.0, 16.0), Font::new(13.0, 600), T1, Align::Start);
    c.text_fit(&v.day_errors(), Rect::new(tx, tile.y + 19.0, r.w - tx - 16.0, 15.0), SMALL, T3, Align::Start);
    // the search
    let fr = Rect::new(12.0, r.y + 56.0 + 12.0, r.w - 24.0, 32.0);
    fld(c, f, ID_LQ, fr, &mut v.lq, t!("Найти журнал", "Find a log", ja: "ログを検索", pt: "Localizar um log", zh: "查找日志"));
    // the list
    let lr = Rect::new(0.0, fr.y + 32.0 + 4.0, r.w - 1.0, r.y + r.h - (fr.y + 36.0));
    let (win, others) = nav_logs(v);
    let heads = [(t!("Журналы Windows", "Windows logs", ja: "Windows ログ", pt: "Logs do Windows", zh: "Windows 日志"), win), (t!("Приложения и службы", "Applications and services", ja: "アプリケーションとサービス", pt: "Aplicativos e serviços", zh: "应用程序和服务"), others)];
    let content = heads.iter().filter(|(_, l)| !l.is_empty()).map(|(_, l)| 36.0 + l.len() as f32 * 34.0).sum::<f32>() + 8.0;
    let open = v.log.channel().map(str::to_owned);
    let mut k = 0;
    let errs = v.errors24;
    let denied: Vec<String> = v.windows.iter().chain(v.others.iter()).filter(|l| l.denied).map(|l| l.path.clone()).collect();
    let none = heads.iter().all(|(_, l)| l.is_empty());
    let admin = v.admin;
    scroll::scroll(c, f, ID_NAV, lr, &mut v.nav, content, |c, f, view| {
        let mut y = 0.0;
        for (title, list) in &heads {
            if list.is_empty() {
                continue;
            }
            c.text(title, Rect::new(lr.x + 4.0 + 12.0, view.at(y + 16.0), lr.w - 32.0, 16.0), SMALL, T3, Align::Start);
            y += 36.0;
            for path in list {
                let it = Rect::new(lr.x + 4.0, view.at(y), lr.w - 8.0 + 1.0, 34.0);
                y += 34.0;
                let id = ID_LOG + k;
                k += 1;
                if it.y + it.h < view.r.y || it.y > view.r.y + view.r.h {
                    continue;
                }
                let on = open.as_deref() == Some(path.as_str());
                let hot = f.focusable(id, it);
                f.hand();
                let bg = if on { 0.1 } else { 0.06 * hot.hover };
                c.fill(it, 8.0, ink(bg));
                if on {
                    c.fill(Rect::new(it.x - 4.0, it.y + 9.0, 3.0, it.h - 18.0), 1.5, wl::accent());
                }
                let is_win = logs::WINDOWS.contains(&path.as_str());
                let (d, hue) = if is_win { windows_icon(path) } else { (APP_GLYPH, 205.0) };
                c.icon(d, (it.x + 8.0 + 8.0, it.cy()), 16.0, 1.8, nav_ink(hue), 0.0);
                let col = if on { T1 } else { T2.mix(T1, hot.hover) };
                let (name, tag) = if is_win { (logs::title(&LogId::Channel(path.clone())), "") } else { let (n, t) = logs::parts(path); (n.to_owned(), t) };
                // what stands at the right: the tag, the lock, the errors of the day
                let mut right = it.x + it.w - 8.0;
                let locked = (path == "Security" && !admin) || denied.contains(path);
                let err = match path.as_str() {
                    "System" => errs[0],
                    "Application" => errs[1],
                    _ => None,
                }
                .filter(|&n| n > 0);
                if let Some(n) = err {
                    let s = n.to_string();
                    let bw = (c.measure(&s, Font::new(11.5, 500)).ceil() + 10.0).max(18.0);
                    let b = Rect::new(right - bw, it.cy() - 9.0, bw, 18.0);
                    c.fill(b, 9.0, wl::RED.alpha(0.15));
                    c.text(&s, b, Font::new(11.5, 500).tabular(), wl::RED, Align::Center);
                    right = b.x - 8.0;
                }
                if locked {
                    c.icon(LOCK, (right - 6.0, it.cy()), 12.0, 2.0, T3, 0.0);
                    right -= 20.0;
                }
                if !tag.is_empty() {
                    let tw = c.measure(tag, SMALL).ceil();
                    c.text(tag, Rect::new(right - tw, it.y, tw, it.h), SMALL, T3, Align::Start);
                    right -= tw + 8.0;
                }
                let nx = it.x + 32.0;
                c.text_fit(&name, Rect::new(nx, it.y, (right - nx).max(0.0), it.h), BODY, col, Align::Start);
                if hot.focus {
                    c.ring(it.inset(0.75), 7.25, 1.5, wl::accent());
                }
            }
        }
        if none {
            c.text_wrapped(t!("Таких журналов нет", "No logs match", ja: "一致するログはありません", pt: "Nenhum log corresponde", zh: "没有匹配的日志"), Rect::new(lr.x + 16.0, view.at(24.0), lr.w - 32.0, 40.0), BODY, T3, 20.0, 2);
        }
    });
}

// ---------------------------------------------------------------------------------------------------------------------
// the bar over the events

fn main(v: &mut Viewer, c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect) {
    toolbar(v, c, f, Rect::new(r.x, r.y, r.w, BAR_H));
    let body = Rect::new(r.x, r.y + BAR_H, r.w, r.h - BAR_H - STATUS_H);
    match v.m.phase {
        Phase::Denied => denied(c, f, body),
        Phase::Loading => skeleton(c, f, body),
        _ => table(v, c, f, body),
    }
    status(v, c, f, Rect::new(r.x, r.y + r.h - STATUS_H, r.w, STATUS_H));
}

fn chip_label(i: usize) -> &'static str {
    match i {
        0 => t!("Все", "All", ja: "すべて", pt: "Todos", zh: "全部"),
        1 => t!("Ошибки", "Errors", ja: "エラー", pt: "Erros", zh: "错误"),
        2 => t!("Предупреждения", "Warnings", ja: "警告", pt: "Avisos", zh: "警告"),
        3 => t!("Сведения", "Info", ja: "情報", pt: "Informações", zh: "信息"),
        _ => t!("Подробные", "Verbose", ja: "詳細", pt: "Detalhados", zh: "详细"),
    }
}

fn toolbar(v: &mut Viewer, c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect) {
    c.fill(Rect::new(r.x, r.y + r.h - 1.0, r.w, 1.0), 0.0, ink(0.07));
    let right_tools = 8.0 + 32.0 + 4.0 + 32.0;
    let sw = 264.0_f32.min(r.w - 12.0 - right_tools - 340.0).max(120.0);
    fld(c, f, ID_Q, Rect::new(r.x + 12.0, r.cy() - 16.0, sw, 32.0), &mut v.q, t!("Источник, код или текст", "Source, ID or text", ja: "ソース、ID、テキスト", pt: "Fonte, ID ou texto", zh: "来源、ID 或文本"));
    let counts = if matches!(v.m.phase, Phase::Ready) { v.m.chip_counts() } else { None };
    let mut x = r.x + 12.0 + sw + 4.0 + 8.0 + 4.0;
    for (i, level) in LEVELS.iter().enumerate() {
        let n = counts.map(|c| group(c[i])).unwrap_or_default();
        let kind = [None, Some(Kind::Error), Some(Kind::Warning), Some(Kind::Info), Some(Kind::Verbose)][i];
        let tw = if kind.is_none() { c.measure(chip_label(0), BODY).ceil() } else { 15.0 };
        let nw = if n.is_empty() { 0.0 } else { 6.0 + c.measure(&n, BODY.tabular()).ceil() };
        let b = Rect::new(x, r.cy() - 14.0, 10.0 + tw + nw + 10.0, 28.0);
        x += b.w + 4.0;
        let id = ID_CHIP + i as Id;
        let hot = f.focusable(id, b);
        f.hand();
        f.tip(chip_label(i));
        let on = v.m.level == *level;
        c.fill(b, 8.0, ink(if on { 0.1 } else { 0.07 * hot.hover }));
        let col = if on { T1 } else { T2.mix(T1, hot.hover) };
        match kind {
            None => c.text(chip_label(0), Rect::new(b.x + 10.0, b.y, tw, b.h), BODY, col, Align::Start),
            Some(k) => c.icon(level_icon(k), (b.x + 10.0 + 7.5, b.cy()), 15.0, 2.0, level_color(k), 0.0),
        }
        if !n.is_empty() {
            c.text(&n, Rect::new(b.x + 10.0 + tw + 6.0, b.y, nw, b.h), BODY.tabular(), T3, Align::Start);
        }
        focus(c, b, 8.0, hot.focus);
    }
    let more = Rect::new(r.x + r.w - 8.0 - 32.0, r.cy() - 16.0, 32.0, 32.0);
    let refresh = Rect::new(more.x - 4.0 - 32.0, more.y, 32.0, 32.0);
    v.more_at = more;
    for (id, b, tip) in [(ID_REFRESH, refresh, tf!("{} (F5)", "{} (F5)", ja: "{} (F5)", pt: "{} (F5)", zh: "{} (F5)", t!("Обновить", "Refresh", ja: "更新", pt: "Atualizar", zh: "刷新"))), (ID_MORE, more, t!("Действия", "Actions", ja: "操作", pt: "Ações", zh: "操作").to_owned())] {
        let hot = f.focusable(id, b);
        f.hand();
        f.tip(tip);
        let open = id == ID_MORE && f.menu_open();
        c.fill(b, 8.0, ink(if open { 0.1 } else { 0.08 * hot.hover }));
        let col = if open { T1 } else { T2.mix(T1, hot.hover) };
        if id == ID_REFRESH {
            c.icon(REFRESH, (b.cx(), b.cy()), 15.0, 2.0, col, 0.0);
        } else {
            for dx in [-6.5, 0.0, 6.5] {
                c.circle(b.cx() + dx * 16.0 / 24.0, b.cy(), 1.7 * 16.0 / 24.0, col);
            }
        }
        focus(c, b, 8.0, hot.focus);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// the states of the body

fn denied(c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect) {
    let cy = r.cy();
    let text = t!("Его могут читать только администраторы. Перезапустите программу с правами администратора, чтобы открыть журнал.", "Only administrators can read it. Restart the program as administrator to open this log.", ja: "このログを読めるのは管理者だけです。開くには、管理者としてプログラムを再起動してください。", pt: "Somente administradores podem lê-lo. Reinicie o programa como administrador para abrir este log.", zh: "只有管理员可以读取它。请以管理员身份重新启动程序以打开此日志。");
    let tw = 380.0_f32.min(r.w - 96.0);
    let lines = c.lines(text, BODY, tw) as f32;
    let total = 24.0 + 4.0 + 8.0 + 24.0 + 8.0 + lines * 20.0 + 8.0 + 12.0 + 32.0;
    let mut y = cy - total / 2.0;
    c.icon(LOCK, (r.cx(), y + 12.0), 24.0, 1.6, T3, 0.0);
    y += 24.0 + 4.0 + 8.0;
    c.text(t!("Журнал «Безопасность» закрыт", "The Security log is locked", ja: "セキュリティ ログはロックされています", pt: "O log de Segurança está bloqueado", zh: "安全日志已锁定"), Rect::new(r.x, y, r.w, 24.0), Font::new(16.0, 600), T1, Align::Center);
    y += 24.0 + 8.0;
    centered_wrapped(c, text, Rect::new(r.cx() - tw / 2.0, y, tw, lines * 20.0), BODY, T2);
    y += lines * 20.0 + 8.0 + 12.0;
    let label = admin_label();
    let bw = c.measure(label, Font::new(13.0, 600)).ceil() + 28.0;
    button::button(c, f, ID_DENIED_BTN, Rect::new(r.cx() - bw / 2.0, y, bw, 32.0), label, Btn::Accent);
}

/// Wrapped lines, each centred (`text-align:center`).
fn centered_wrapped(c: &mut Canvas<'_>, s: &str, r: Rect, font: Font, col: Rgba) {
    let mut y = r.y;
    for line in wrap_words(c, s, font, r.w) {
        c.text(&line, Rect::new(r.x, y, r.w, 20.0), font, col, Align::Center);
        y += 20.0;
    }
}

fn wrap_words(c: &mut Canvas<'_>, s: &str, font: Font, w: f32) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for word in s.split(' ') {
        let next = if cur.is_empty() { word.to_owned() } else { format!("{cur} {word}") };
        if !cur.is_empty() && c.measure(&next, font) > w {
            out.push(std::mem::replace(&mut cur, word.to_owned()));
        } else {
            cur = next;
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// `.sk`: the shape of rows while the first ones come.
fn skeleton(c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect) {
    let t = (f.now % 2400) as f32 / 1200.0;
    let pulse = if style::anim() == style::Anim::Off { 1.0 } else { 0.5 + 0.5 * if t < 1.0 { t } else { 2.0 - t } };
    f.due(f.now + 50);
    c.clipped(r, |c| {
        let mut y = r.y + 28.0;
        let col_w = r.w - 40.0 - 26.0;
        for i in 0..10 {
            if y > r.y + r.h {
                break;
            }
            let a = [160.0, 120.0, 200.0, 140.0][i % 4];
            let b = [0.56, 0.72, 0.44, 0.65, 0.8][i % 5] * col_w;
            c.circle(r.x + 20.0 + 7.0, y + 7.0, 7.0, ink(0.08 * pulse));
            c.fill(Rect::new(r.x + 46.0, y, a, 8.0), 4.0, ink(0.08 * pulse));
            c.fill(Rect::new(r.x + 46.0, y + 18.0, b, 8.0), 4.0, ink(0.08 * 0.6 * pulse));
            y += 26.0 + 32.0;
        }
    });
}

fn table(v: &mut Viewer, c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect) {
    let has_sel = v.m.selected().is_some();
    let big = v.big && has_sel;
    let det = if big { r } else { Rect::new(r.x + r.w - DET_W, r.y, DET_W, r.h) };
    if !big {
        rows(v, c, f, Rect::new(r.x, r.y, r.w - DET_W, r.h));
    }
    details(v, c, f, det);
}

fn summary(r: &Row) -> String {
    let t = r.text.as_deref().unwrap_or_default();
    let line: String = t.chars().take(400).map(|c| if c.is_control() { ' ' } else { c }).collect();
    line.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn rows(v: &mut Viewer, c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect) {
    if v.m.shown.is_empty() {
        return empty(v, c, f, r);
    }
    let days = v.m.days(&v.today);
    let heads: Vec<Heading> = days.iter().map(|(b, _)| Heading { before: *b }).collect();
    let n = v.m.shown.len();
    let m = &v.m;
    list_grouped(
        c,
        f,
        ID_LIST,
        r,
        &mut v.list,
        n,
        ROW_H,
        HEAD_H,
        &heads,
        &LIST,
        |c, _f, k, hr| c.text(&days[k].1, Rect::new(hr.x + 12.0, hr.y + 12.0, hr.w - 24.0, 16.0), SMALL, T3, Align::Start),
        |c, _f, i, rr, _st| {
            let Some(row) = m.row(i) else { return };
            let col = level_color(row.kind);
            let tile = Rect::new(rr.x + 10.0, rr.cy() - 16.0, 32.0, 32.0);
            c.fill(tile, 10.0, col.alpha(0.15 * col.a));
            c.icon(level_icon(row.kind), (tile.cx(), tile.cy()), 16.0, 2.0, col, 0.0);
            let tx = tile.x + 32.0 + 12.0;
            let right = rr.x + rr.w - 12.0;
            let clock = row.at.clock();
            let cw = c.measure(&clock, SMALL.tabular()).ceil();
            c.text(&clock, Rect::new(right - cw, rr.y + 11.0, cw, 16.0), SMALL.tabular(), T3, Align::Start);
            let id = row.id.to_string();
            let iw = c.measure(&id, SMALL.tabular()).ceil();
            let src = source(row);
            let room = (right - cw - 8.0 - iw - 8.0 - tx).max(0.0);
            let sw = c.measure(src, Font::new(13.0, 500)).ceil().min(room);
            c.text_fit(src, Rect::new(tx, rr.y + 11.0, sw, 16.0), Font::new(13.0, 500), T1, Align::Start);
            c.text(&id, Rect::new(tx + sw + 8.0, rr.y + 11.5, iw, 16.0), SMALL.tabular(), T3, Align::Start);
            c.text_fit(&summary(row), Rect::new(tx, rr.y + 29.0, right - tx, 17.0), Font::new(12.5, 400), T2, Align::Start);
        },
    );
}

fn empty(v: &mut Viewer, c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect) {
    let (title, sub, btn) = match &v.m.phase {
        Phase::Failed(e) => (t!("Журнал не читается", "This log cannot be read", ja: "このログは読み取れません", pt: "Este log não pode ser lido", zh: "无法读取此日志").to_owned(), evt::reason(*e), false),
        _ if !v.m.rows.is_empty() || (v.m.level != Level::All && v.m.counts.is_some_and(|c| c.iter().sum::<u64>() > 0)) => (
            t!("Ничего не найдено", "Nothing matches", ja: "一致するものはありません", pt: "Nada corresponde", zh: "没有匹配项").to_owned(),
            t!("Поиск идёт по загруженным событиям. Измените запрос или уровень.", "Search covers the loaded events. Try another query or level.", ja: "検索の対象は読み込まれたイベントです。別の語句かレベルを試してください。", pt: "A pesquisa abrange os eventos carregados. Tente outra consulta ou nível.", zh: "搜索范围是已加载的事件。请尝试其他查询或级别。").to_owned(),
            true,
        ),
        _ => (
            t!("В журнале нет событий", "This log has no events", ja: "このログにはイベントがありません", pt: "Este log não tem eventos", zh: "此日志中没有事件").to_owned(),
            if v.cleared { t!("Журнал очищен, копия сохранена.", "The log was cleared and a copy was saved.", ja: "ログは消去され、コピーが保存されました。", pt: "O log foi limpo e uma cópia foi salva.", zh: "日志已清除，并已保存副本。") } else { t!("Сюда ещё ничего не записывалось.", "Nothing has been written here yet.", ja: "まだ何も書き込まれていません。", pt: "Nada foi gravado aqui ainda.", zh: "这里还没有写入任何内容。") }.to_owned(),
            false,
        ),
    };
    let tw = r.w - 48.0;
    let mut y = r.y + 72.0;
    c.text(&title, Rect::new(r.x, y, r.w, 18.0), Font::new(13.0, 500), T2, Align::Center);
    y += 18.0 + 8.0;
    let lines = wrap_words(c, &sub, BODY, tw).len() as f32;
    centered_wrapped(c, &sub, Rect::new(r.x + 24.0, y, tw, lines * 20.0), BODY, T3);
    y += lines * 20.0 + 8.0 + 8.0;
    if btn {
        let label = t!("Сбросить фильтры", "Clear filters", ja: "フィルターをクリア", pt: "Limpar filtros", zh: "清除筛选");
        let bw = c.measure(label, Font::new(13.0, 500)).ceil() + 28.0;
        button::button(c, f, ID_EMPTY_BTN, Rect::new(r.cx() - bw / 2.0, y, bw, 32.0), label, Btn::Quiet);
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// the details

fn details(v: &mut Viewer, c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect) {
    c.fill(r, 0.0, WELL);
    c.fill(Rect::new(r.x, r.y, 1.0, r.h), 0.0, ink(0.07));
    let Some(row) = v.m.selected().cloned() else {
        let text = t!("Выберите событие, чтобы прочитать его целиком", "Pick an event to read it in full", ja: "イベントを選ぶと全文を読めます", pt: "Escolha um evento para lê-lo por completo", zh: "选择一个事件以阅读全文");
        let tw = r.w - 80.0;
        let lines = wrap_words(c, text, BODY, tw).len() as f32;
        centered_wrapped(c, text, Rect::new(r.x + 40.0, r.cy() - lines * 10.0, tw, lines * 20.0), BODY, T3);
        return;
    };
    let foot = Rect::new(r.x, r.y + r.h - 48.0, r.w, 48.0);
    let body = Rect::new(r.x + 1.0, r.y, r.w - 1.0, r.h - 48.0);
    let d = v.detail.as_ref().filter(|d| d.record == row.record);
    let inner_w = (body.w - 40.0).min(680.0);
    let col = level_color(row.kind);
    let (xml, big) = (v.xml, v.big);
    // the text and the XML laid out first: the height of the scrolled content
    let text: String = match d {
        Some(d) => d.text.chars().take(SHOWN_TEXT).collect(),
        None => row.text.as_deref().unwrap_or_default().chars().take(SHOWN_TEXT).collect(),
    };
    let msg_lines = if text.is_empty() { 1 } else { c.lines(&text, BODY, inner_w) };
    let xml_size = if big { 12.5 } else { 11.5 };
    let cell = c.mono_cell(xml_size, 1.0);
    let cols = (((body.w - 40.0 - 24.0) / cell.0).floor() as usize).max(8);
    let xml_lines = d.map(|d| wrap_cols(&d.xml, cols)).unwrap_or_default();
    let head = 48.0 + 16.0 + 24.0;
    let content = 20.0 + head + if xml { 16.0 + 24.0 + xml_lines.len().max(1) as f32 * 18.0 } else { 16.0 + msg_lines as f32 * 20.0 + 20.0 + 4.0 * 36.0 } + 16.0;
    let log_title = logs::title(&v.log);
    scroll::scroll(c, f, ID_DET, body, &mut v.det, content, |c, f, view| {
        let x = body.x + 20.0;
        let mut y = view.at(20.0);
        let tile = Rect::new(x, y, 48.0, 48.0);
        c.fill(tile, 14.0, col.alpha(0.15 * col.a));
        c.icon(level_icon(row.kind), (tile.cx(), tile.cy()), 24.0, 1.8, col, 0.0);
        let tx = x + 48.0 + 14.0;
        let eb = Rect::new(body.x + body.w - 20.0 - 28.0 + 8.0, y - 4.0, 28.0, 28.0);
        c.text_fit(source(&row), Rect::new(tx, y, eb.x - tx - 4.0, 22.0), Font::new(16.0, 600), T1, Align::Start);
        c.text_fit(&row.at.full(), Rect::new(tx, y + 24.0, eb.x - tx, 17.0), Font::new(12.5, 400).tabular(), T3, Align::Start);
        let hot = f.focusable(ID_EXPAND, eb);
        f.hand();
        let tip = if big { t!("Свернуть (Esc)", "Collapse (Esc)", ja: "折りたたむ (Esc)", pt: "Recolher (Esc)", zh: "收起 (Esc)") } else { t!("Развернуть (Enter)", "Expand (Enter)", ja: "展開 (Enter)", pt: "Expandir (Enter)", zh: "展开 (Enter)") };
        f.tip(tip);
        c.fill(eb, 8.0, ink(0.08 * hot.hover));
        c.icon(if big { COLLAPSE } else { EXPAND }, (eb.cx(), eb.cy()), 14.0, 2.0, T2.mix(T1, hot.hover), 0.0);
        focus(c, eb, 8.0, hot.focus);
        y += 48.0 + 16.0;
        // the pills
        let lvl = level_name(row.kind);
        let lw = c.measure(lvl, Font::new(12.5, 400)).ceil() + 18.0;
        let p = Rect::new(x, y, lw, 24.0);
        c.fill(p, 12.0, col.alpha(0.14 * col.a));
        c.text(lvl, Rect::new(p.x + 8.0, p.y, lw - 8.0, 24.0), Font::new(12.5, 400), col, Align::Start);
        let id = tf!("Код {}", "Event {}", ja: "イベント {}", pt: "Evento {}", zh: "事件 {}", row.id);
        let iw = c.measure(&id, Font::new(12.5, 400)).ceil() + 20.0;
        let p2 = Rect::new(p.x + lw + 6.0, y, iw, 24.0);
        c.fill(p2, 12.0, T2.alpha(0.14 * T2.themed().a));
        c.text(&id, p2, Font::new(12.5, 400), T2, Align::Center);
        y += 24.0;
        if xml {
            y += 16.0;
            let h = 24.0 + xml_lines.len().max(1) as f32 * 18.0;
            let pre = Rect::new(x, y, body.w - 40.0, h);
            c.fill(pre, 12.0, ink(0.045));
            c.ring(pre.inset(0.5), 11.5, 1.0, ink(0.05));
            let mut ly = y + 12.0;
            for line in &xml_lines {
                if ly + 18.0 >= view.r.y && ly <= view.r.y + view.r.h {
                    c.mono_text(line, x + 12.0, ly + (18.0 - cell.1) / 2.0, cell, xml_size, false, false, T2);
                }
                ly += 18.0;
            }
        } else {
            y += 16.0;
            if !text.is_empty() {
                c.text_wrapped(&text, Rect::new(x, y, inner_w, msg_lines as f32 * 20.0 + 4.0), BODY, T1, 20.0, 0);
            }
            y += msg_lines as f32 * 20.0 + 20.0;
            let card = Rect::new(x, y, inner_w, 4.0 * 36.0);
            c.fill(card, 12.0, ink(0.045));
            c.ring(card.inset(0.5), 11.5, 1.0, ink(0.05));
            let none = t!("Нет", "None", ja: "なし", pt: "Nenhuma", zh: "无");
            let facts = [
                (t!("Журнал", "Log", ja: "ログ", pt: "Log", zh: "日志"), log_title.clone()),
                (t!("Пользователь", "User", ja: "ユーザー", pt: "Usuário", zh: "用户"), d.map_or(String::new(), |d| if d.user.is_empty() { "—".into() } else { d.user.clone() })),
                (t!("Компьютер", "Computer", ja: "コンピューター", pt: "Computador", zh: "计算机"), d.map_or(String::new(), |d| d.computer.clone())),
                (t!("Задача", "Task", ja: "タスク", pt: "Tarefa", zh: "任务"), d.map_or(String::new(), |d| if d.task.is_empty() { none.into() } else { d.task.clone() })),
            ];
            for (i, (k, val)) in facts.iter().enumerate() {
                let kr = Rect::new(card.x + 14.0, card.y + i as f32 * 36.0, card.w - 28.0, 36.0);
                if i > 0 {
                    c.fill(Rect::new(card.x, kr.y, card.w, 1.0), 0.0, ink(0.06));
                }
                let kw = c.measure(k, BODY).ceil();
                c.text(k, kr, BODY, T2, Align::Start);
                let vx = kr.x + kw + 12.0;
                c.text_fit(val, Rect::new(vx, kr.y, kr.x + kr.w - vx, kr.h), BODY.tabular(), T1, Align::End);
            }
        }
    });
    // the foot: XML or the description, and the copy
    c.fill(Rect::new(foot.x, foot.y, foot.w, 1.0), 0.0, ink(0.07));
    let link = if xml { t!("Показать описание", "Show description", ja: "説明を表示", pt: "Mostrar descrição", zh: "显示说明") } else { t!("Показать XML", "Show XML", ja: "XML を表示", pt: "Mostrar XML", zh: "显示 XML") };
    let lw = c.measure(link, BODY).ceil();
    let lr = Rect::new(foot.x + 20.0, foot.cy() - 10.0, lw, 20.0);
    let hot = f.focusable(ID_XML, lr);
    f.hand();
    let acc = accent_text();
    c.text(link, lr, BODY, acc, Align::Start);
    if hot.hover > 0.5 {
        c.fill(Rect::new(lr.x, lr.y + 16.0, lw, 1.0), 0.0, acc);
    }
    focus(c, lr, 4.0, hot.focus);
    let label = t!("Копировать", "Copy", ja: "コピー", pt: "Copiar", zh: "复制");
    let kc = "Ctrl C";
    let kw = c.mono_cell(11.0, 1.0).0 * kc.len() as f32 + 12.0;
    let tw = c.measure(label, Font::new(13.0, 500)).ceil();
    let bw = 14.0 + tw + 8.0 + kw + 14.0;
    let b = Rect::new(foot.x + foot.w - 12.0 - bw, foot.cy() - 16.0, bw, 32.0);
    let hot = f.focusable(ID_COPY, b);
    f.hand();
    c.transformed(b.cx(), b.cy(), 1.0 - 0.03 * hot.press, 0.0, 0.0, |c| {
        c.fill(b, 8.0, ink(0.08 + 0.05 * hot.hover));
        c.text(label, Rect::new(b.x + 14.0, b.y, tw, b.h), Font::new(13.0, 500), T1, Align::Start);
        let k = Rect::new(b.x + 14.0 + tw + 8.0, b.cy() - 10.0, kw, 20.0);
        c.fill(k, 5.0, ink(0.08));
        c.ring(k.inset(0.5), 4.5, 1.0, ink(0.08));
        let cell = c.mono_cell(11.0, 1.0);
        c.mono_text(kc, k.x + 6.0, k.cy() - cell.1 / 2.0, cell, 11.0, false, false, T2);
    });
    focus(c, b, 8.0, hot.focus);
}

/// `white-space:pre-wrap; overflow-wrap:anywhere` on a grid of `cols` cells.
pub fn wrap_cols(s: &str, cols: usize) -> Vec<String> {
    let mut out = Vec::new();
    for line in s.lines() {
        let chars: Vec<char> = line.chars().collect();
        if chars.is_empty() {
            out.push(String::new());
        }
        for chunk in chars.chunks(cols.max(1)) {
            out.push(chunk.iter().collect());
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------------
// the status bar

fn status(v: &mut Viewer, c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect) {
    c.fill(r, 0.0, BAR);
    let mut x = r.x + 16.0;
    let loading = v.reading || v.m.phase == Phase::Loading;
    if loading {
        let turn = (now_ms() % 900) as f32 / 900.0 * 360.0;
        if style::anim() != style::Anim::Off {
            f.due(f.now + 33);
        }
        c.icon("M12 3a9 9 0 1 0 9 9", (x + 6.0, r.cy()), 12.0, 2.6, T2, turn);
        x += 20.0;
    }
    let mut right = r.x + r.w - 8.0;
    if v.m.more.is_some() && v.m.phase == Phase::Ready && !v.reading {
        let label = t!("Загрузить более старые", "Load older", ja: "古いイベントを読み込む", pt: "Carregar mais antigos", zh: "加载更早的事件");
        let bw = c.measure(label, SMALL).ceil() + 20.0;
        let b = Rect::new(right - bw, r.cy() - 10.0, bw, 20.0);
        let hot = f.focusable(ID_OLDER, b);
        f.hand();
        c.fill(b, 6.0, ink(0.08 * hot.hover));
        c.text(label, b, SMALL, T2.mix(T1, hot.hover), Align::Center);
        focus(c, b, 6.0, hot.focus);
        right = b.x - 8.0;
    }
    c.text_fit(&v.status_text(), Rect::new(x, r.y, (right - x).max(0.0), r.h), SMALL.tabular(), T2, Align::Start);
}

impl Viewer {
    pub fn title_text(&self) -> String {
        t!("Просмотр событий", "Event Viewer", ja: "イベント ビューアー", pt: "Visualizador de Eventos", zh: "事件查看器").to_owned()
    }

    /// Under the computer's name: the errors of the day in System and Application.
    pub fn day_errors(&self) -> String {
        match self.errors24 {
            [None, None] => String::new(),
            [a, b] => match a.unwrap_or(0) + b.unwrap_or(0) {
                0 => t!("Ошибок за сутки нет", "No errors in 24 hours", ja: "24 時間以内のエラーはありません", pt: "Nenhum erro em 24 horas", zh: "24 小时内没有错误").to_owned(),
                1 => tf!("{} ошибка за сутки", "{} error in 24 hours", ja: "24 時間以内のエラー {} 件", pt: "{} erro em 24 horas", zh: "24 小时内 {} 个错误", 1),
                n => tf!("{} ошибок за сутки", "{} errors in 24 hours", ja: "24 時間以内のエラー {} 件", pt: "{} erros em 24 horas", zh: "24 小时内 {} 个错误", group(n)),
            },
        }
    }

    pub fn status_text(&self) -> String {
        let name = logs::title(&self.log);
        match &self.m.phase {
            Phase::Denied => t!("Нет доступа", "Access denied", ja: "アクセスが拒否されました", pt: "Acesso negado", zh: "访问被拒绝").to_owned(),
            Phase::Loading => tf!("Загрузка журнала «{name}»…", "Loading the {name} log…", ja: "「{name}」ログを読み込んでいます…", pt: "Carregando o log {name}…", zh: "正在加载“{name}”日志…"),
            Phase::Failed(e) => evt::reason(*e),
            Phase::Ready => {
                let n = self.m.rows.len() as u64;
                let mut s = if n == 1 { t!("1 событие загружено", "1 event loaded", ja: "1 件のイベントを読み込みました", pt: "1 evento carregado", zh: "已加载 1 个事件").to_owned() } else { tf!("{} событий загружено", "{} events loaded", ja: "{} 件のイベントを読み込みました", pt: "{} eventos carregados", zh: "已加载 {} 个事件", group(n)) };
                if self.m.shown.len() != self.m.rows.len() {
                    s += &tf!(" · показано {}", " · showing {}", ja: " · {} 件を表示", pt: " · mostrando {}", zh: " · 显示 {} 个", group(self.m.shown.len() as u64));
                }
                if self.filter.is_some() {
                    s += t!(" · фильтр командной строки", " · command-line filter", ja: " · コマンド ラインのフィルター", pt: " · filtro da linha de comando", zh: " · 命令行筛选");
                }
                s
            }
        }
    }
}
