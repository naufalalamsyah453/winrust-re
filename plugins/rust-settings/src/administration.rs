//! The Administration window: lists, properties and reviewed changes. A change
//! needs a second, explicit click; nothing changes by opening a page.
use std::sync::mpsc::{self, Receiver};
use winrust_ui::{core::App, frame::{Button, Cx, Frame, Id, Mods}, gfx::{Align, Canvas, Font, Rect},
    widgets::{caption, look, button::{button, Kind}}, window::{Options, post, quit, run as run_window}};
use crate::{admin_monitor::{Monitor, HISTORY}, admin_ops::{self as ops, Action, Entry, Snapshot, Tab}};

use crate::system_configuration::{review_startup, StartupReview};
use winrust_ui::widgets::picker::{Picker, Choice};
use winrust_common::guarded_save::SaveTarget;

mod firewall;
mod records;
const RECORD: Id = 16;
const RULE: Id = 15;
const STARTUP: Id = 13;
const EXPORT: Id = 14;
const READY: u32 = 0x8041;
const PAGE: usize = 10;
const INTERVAL: u32 = 2000;
const REFRESH: Id = 1;
const COPY: Id = 2;
const PREV: Id = 3;
const NEXT: Id = 4;
const CONSOLE: Id = 5;
const PAUSE: Id = 6;
const ELEVATE: Id = 7;
const CLEAR: Id = 8;
const BACK: Id = 9;
const CANCEL: Id = 10;
const CONFIRM: Id = 11;
const TAB_FIRST: Id = 20;
const ACTION_FIRST: Id = 40;
const ROW_FIRST: Id = 200;

/// What a worker brings back: a list, or one object's properties after a
/// change (its error, if the change failed).
enum Reply { Written(Result<Entry, String>), Startup(Result<StartupReview, String>), Saved(Result<(), String>), List(Snapshot), Detail(Option<String>, Snapshot) }

#[derive(Default)]
struct Detail { key: String, name: String, rows: Vec<Entry>, page: usize, confirm: Option<Action>, startup: Option<StartupReview> }

struct Admin {
    tab: Tab,
    page: usize,
    data: Vec<Entry>,
    query: String,
    status: String,
    rx: Option<Receiver<Reply>>,
    detail: Option<Detail>,
    picker: Option<Picker>,
    saving: bool,
    editor: Option<firewall::Editor>,
    form: Option<records::Form>,
    monitor: Monitor,
    paused: bool,
    hwnd: isize,
    elevated: bool,
}

fn mib(bytes: u64) -> f64 { bytes as f64 / (1024.0 * 1024.0) }

fn bytes_rate(v: f64) -> String {
    if v >= 1024.0 * 1024.0 { format!("{:.1} MiB/s", v / (1024.0 * 1024.0)) }
    else { format!("{:.0} KiB/s", v / 1024.0) }
}

fn live_rows(tab: Tab, m: &Monitor) -> Vec<Entry> {
    let row = |a: String, b: String, c: String| [a, b, c, String::new()];
    if tab == Tab::Resources {
        return m.processes.iter().map(|p| row(
            format!("{} ({})", p.name, p.pid),
            format!("{} · {:.1} MiB · {}",p.cpu.map_or("—".into(),|c|format!("{c:.1}%")),
                mib(p.memory),p.io.map_or("—".into(),bytes_rate)),
            format!("{} / {}",p.disk.map_or("—".into(),bytes_rate),p.net.map_or("—".into(),bytes_rate)),
        )).collect();
    }
    let t = &m.totals;
    [
        ("CPU", format!("{:.1}", t.cpu), "% of all processors"),
        ("Memory in use", format!("{:.1}", t.memory), "%"),
        ("Physical memory", format!("{:.0} of {:.0}", mib(t.used), mib(t.total)), "MiB"),
        ("Committed", format!("{:.0}", mib(t.commit)), "MiB"),
        ("Network received", bytes_rate(t.received), "physical adapters"),
        ("Network sent", bytes_rate(t.sent), "physical adapters"),
        ("Processes", t.processes.to_string(), "count"),
        ("Threads", t.threads.to_string(), "count"),
        ("Handles", t.handles.to_string(), "count"),
    ].into_iter().map(|(a, b, c)| row(a.into(), b, c.into())).collect()
}

fn open_console(tab: Tab) -> bool {
    let (program, args) = tab.console();
    let args: Vec<String> = args.iter().map(|s| msc_path(s)).collect();
    winrust_common::proc::spawn_as_user(&ops::system().join(program), &args).is_ok()
}

fn msc_path(s: &str) -> String {
    if s.ends_with(".msc") { ops::system().join(s).to_string_lossy().into_owned() } else { s.into() }
}

/// Windows shows its own consent prompt. Only the tab number is passed on.
fn open_elevated(tab: Tab) -> bool {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let Ok(exe) = std::env::current_exe() else { return false };
    let index = Tab::ALL.iter().position(|t| *t == tab).unwrap_or(0);
    let wide = winrust_common::wide;
    unsafe {
        ShellExecuteW(std::ptr::null_mut(), wide("runas").as_ptr(), winrust_common::wide_os(&exe).as_ptr(),
            wide(&format!("--administration {index}")).as_ptr(), std::ptr::null(), SW_SHOWNORMAL) as isize > 32
    }
}

impl Admin {
    fn new(tab: Tab) -> Self {
        Self { tab, page: 0, data: vec![], query: String::new(), status: String::new(), rx: None, detail: None,
            picker: None, saving: false, editor: None, form: None, monitor: Monitor::default(), paused: false, hwnd: 0, elevated: false }
    }
    /// Start a worker. A newer one simply replaces the receiver, so a late
    /// answer of an abandoned page is dropped.
    fn work(&mut self, job: impl FnOnce() -> Reply + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        let hwnd = self.hwnd;
        match std::thread::Builder::new().name("admin-worker".into()).spawn(move || {
            let _ = tx.send(job());
            post(hwnd, READY, 0, 0);
        }) {
            Ok(_) => self.rx = Some(rx),
            Err(_) => self.status = "Unable to start the request.".into(),
        }
    }
    fn start_live(&mut self,cx:&mut Cx) {
        self.monitor.restart();
        self.status=if self.tab==Tab::Resources {
            if !self.elevated { "Run as administrator for disk and network rates. A dash means unavailable." }
            else if self.monitor.start_trace() { "Disk and network totals per second. Short-lived threads may be missed." }
            else { "Windows tracing unavailable. Disk and network rates are hidden." }
        } else { "Live: updates every 2 seconds." }.into();
        self.monitor.sample();
        self.data=live_rows(self.tab,&self.monitor);
        cx.wake_in(INTERVAL);
    }
    fn refresh(&mut self, cx: &mut Cx) {
        self.page = 0;
        self.detail = None;
        let tab = self.tab;
        if tab.live() {
            self.rx = None;
            self.paused = false;
            self.start_live(cx);
            return;
        }
        self.data.clear();
        self.status = "Reading local data…".into();
        self.work(move || Reply::List(ops::list(tab)));
    }
    fn switch(&mut self, tab: Tab, cx: &mut Cx) {
        // A change in flight must report its outcome before the page moves on.
        if self.detail.is_some() && self.rx.is_some() { return }
        self.monitor.stop_trace();
        self.tab = tab;
        self.query.clear();
        self.refresh(cx);
    }
    fn rows(&self) -> Vec<&Entry> {
        let q = self.query.to_lowercase();
        self.data.iter().filter(|e| q.is_empty() || e[..3].iter().any(|v| v.to_lowercase().contains(&q))).collect()
    }
    fn count(&self) -> usize { self.detail.as_ref().map_or_else(|| self.rows().len(), |d| d.rows.len()) }
    fn advance(&mut self, next: bool) {
        let last = self.count().saturating_sub(1) / PAGE;
        let page = match &mut self.detail { Some(d) => &mut d.page, None => &mut self.page };
        *page = if next { (*page + 1).min(last) } else { page.saturating_sub(1).min(last) };
    }
    fn open_row(&mut self, index: usize, cx: &mut Cx) {
        if self.rx.is_some() { return }
        let Some(row) = self.rows().get(self.page * PAGE + index).map(|r| (*r).clone()) else { return };
        let [name, _, _, key] = row;
        if key.is_empty() { return }
        if let Some(index) = key.strip_prefix("tab:") {
            if let Some(&tab) = index.parse::<usize>().ok().and_then(|i| Tab::ALL.get(i)) { self.switch(tab, cx); }
            return;
        }
        if let Some(msc) = key.strip_prefix("msc:") {
            if winrust_common::proc::spawn_as_user(&ops::system().join("mmc.exe"), &[msc_path(msc)]).is_err() {
                cx.toast("Windows could not open this tool.", None);
            }
            return;
        }
        let tab = self.tab;
        self.detail = Some(Detail { key: key.clone(), name, ..Detail::default() });
        self.status = "Reading properties…".into();
        self.work(move || Reply::Detail(None, ops::detail(tab, &key)));
    }
    fn preview_startup(&mut self) {
        if self.tab != Tab::Services || !self.elevated || self.rx.is_some() { return }
        let Some(d) = &self.detail else { return };
        if d.rows.is_empty() || ops::critical(&d.key) || d.confirm.is_some() || d.startup.is_some() { return }
        let (key, name) = (d.key.clone(), d.name.clone());
        self.status = "Checking startup configuration…".into();
        self.work(move || Reply::Startup(review_startup(&key, &name)));
    }
    fn picker_choice(&mut self, choice: Choice, cx: &mut Cx) {
        if let Some(form) = &mut self.form {
            if let Choice::Open(paths) = choice {
                if !form.choose(&paths) { cx.toast("Choose a local .exe file.",None); return }
            }
            self.picker=None;
            cx.invalidate();
            return
        }
        if let Some(editor) = &mut self.editor {
            if let Choice::Open(paths) = choice {
                if let Err(e) = editor.choose_program(&paths) { cx.toast(e, None); return }
            }
            self.picker = None;
            cx.invalidate();
            return
        }
        if let Choice::Save(path) = choice {
            if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv")) {
                cx.toast("Choose a new .csv filename.", None);
                return
            }
            let Ok(target @ SaveTarget::New(_)) = SaveTarget::capture(&path) else {
                cx.toast("Choose a new file. Existing files are never replaced.", None);
                return
            };
            let Some(bytes) = self.monitor.log.csv() else { return };
            self.status = "Saving performance log…".into();
            self.work(move || Reply::Saved(target.write(&path, &bytes).map(|_| ()).map_err(|e| e.to_string())));
            self.saving = self.rx.is_some();
        } else { self.status = "Export cancelled.".into(); }
        self.picker = None;
        if !self.paused {
            self.monitor.restart();
            self.monitor.sample();
            self.data = live_rows(self.tab, &self.monitor);
            cx.wake_in(INTERVAL);
        }
        cx.invalidate();
    }
    fn confirm(&mut self) {
        if self.rx.is_some() { return }
        let tab = self.tab;
        let Some(d) = &mut self.detail else { return };
        if let Some(edit) = d.startup.take() {
            let key = d.key.clone();
            self.status = "Updating startup type…".into();
            self.work(move || {
                let error = edit.apply().err().unwrap_or_default();
                Reply::Detail(Some(error), ops::detail(Tab::Services, &key))
            });
            return
        }
        let Some(action) = d.confirm.take() else { return };
        let key = d.key.clone();
        self.status = format!("{}: waiting for Windows…", action.label());
        self.work(move || {
            let failed = ops::apply(tab, action, &key).err();
            // Read the object again: the status shown is what Windows reports now.
            let after = if action == Action::Delete && failed.is_none() { Ok(vec![]) } else { ops::detail(tab, &key) };
            Reply::Detail(Some(failed.unwrap_or_default()), after)
        });
    }
    fn finish(&mut self, reply: Reply) {
        match reply {
            Reply::Written(result) => {
                self.saving = false;
                match result {
                    Err(e) => {
                        self.status = e;
                        if let Some(d) = &mut self.detail { d.rows.clear(); }
                    }
                    Ok([_, name, _, key]) => {
                        self.detail = Some(Detail { key: key.clone(), name, ..Detail::default() });
                        self.status = "Saved. Reading current properties…".into();
                        let tab = self.tab;
                        self.work(move || Reply::Detail(Some(String::new()), ops::detail(tab, &key)));
                    }
                }
            }
            Reply::Saved(result) => {
                self.saving = false;
                self.status = match result {
                    Ok(()) => "Performance log saved.".into(),
                    Err(e) => format!("Could not save the log: {e}"),
                };
            }
            Reply::Startup(Err(e)) => self.status = e,
            Reply::Startup(Ok(edit)) => {
                if let Some(d) = &mut self.detail { d.startup = Some(edit); }
                self.status.clear();
            }
            Reply::List(Ok(rows)) => {
                self.status = match self.tab {
                    Tab::Credentials => "Existing passwords stay hidden. Use New credential to add a generic entry.".into(),
                    _ if rows.len() >= 4096 => "First 4,096 entries. Use Windows for the complete list.".into(),
                    Tab::Performance | Tab::Resources => String::new(),
                    _ => "Snapshot. Click a row to open it, F5 to refresh.".into(),
                };
                self.data = rows;
            }
            Reply::List(Err(e)) => self.status = e,
            Reply::Detail(change, result) => {
                let Some(d) = &mut self.detail else { return };
                d.page = 0;
                let read_error = match result {
                    Ok(rows) => { d.rows = rows; None }
                    Err(e) => { d.rows.clear(); Some(e) }
                };
                self.status = match change {
                    Some(failed) if !failed.is_empty() => format!("Not changed or uncertain: {failed}"),
                    Some(_) => read_error.map_or_else(|| "Done. The current state is shown.".into(),
                        |e| format!("Done, but the state could not be read: {e}")),
                    None if read_error.is_none() && self.tab == Tab::Firewall && ops::profile(&d.key).is_some() => {
                        if !self.elevated { "Run as administrator to change this profile.".into() }
                        else if ops::available(self.tab, &d.key, &d.rows, true).is_empty() {
                            "Local and effective settings differ or are unavailable. Check Windows policy.".into()
                        } else { "Changes affect all connections using this profile.".into() }
                    }
                    None => read_error.unwrap_or_default(),
                };
            }
        }
    }
    fn graph(&self, c: &mut Canvas<'_>, r: Rect) {
        c.fill(r, 9.0, look::CARD);
        c.text_fit("CPU (accent) and memory, last 2 minutes", Rect::new(r.x + 12.0, r.y + 4.0, r.w - 24.0, 20.0), Font::new(11.0, 400), look::T2, Align::Start);
        let plot = Rect::new(r.x + 12.0, r.y + 28.0, r.w - 24.0, r.h - 36.0);
        let bar = plot.w / HISTORY as f32;
        let first = HISTORY - self.monitor.history.len();
        for (i, &(cpu, memory)) in self.monitor.history.iter().enumerate() {
            let x = plot.x + (first + i) as f32 * bar;
            let mut column = |value: f32, width: f32, colour| {
                let h = plot.h * value.clamp(0.0, 100.0) / 100.0;
                c.fill(Rect::new(x, plot.y + plot.h - h, width, h), 1.0, colour);
            };
            column(memory, (bar - 2.0).max(1.0), look::T1.alpha(0.16));
            column(cpu, (bar - 2.0).max(1.0), look::accent());
        }
    }
    fn table(&self, c: &mut Canvas<'_>, f: &mut Frame<'_>, area: Rect, header: [&str; 3], widths: [f32; 3], rows: &[&Entry], page: usize, clickable: bool) {
        let rh = area.h / (PAGE + 1) as f32;
        c.fill(area, 9.0, look::CARD);
        for i in 0..=PAGE {
            let y = area.y + i as f32 * rh;
            let row = if i == 0 { None } else { rows.get(page * PAGE + i - 1) };
            if i != 0 && row.is_none() { break }
            if let Some(e) = row {
                let r = Rect::new(area.x, y, area.w, rh);
                let id = ROW_FIRST + i as Id - 1;
                if clickable && !e[3].is_empty() {
                    let hot = f.focusable(id, r);
                    f.hand();
                    c.fill(r, 6.0, look::T1.alpha(0.06 * hot.hover));
                    if hot.focus { c.ring(r, 6.0, 1.0, look::accent()); }
                } else {
                    f.item(id, r);
                }
                f.tip(e[..3].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" · "));
            }
            let mut x = area.x + 10.0;
            for j in 0..3 {
                let width = area.w * widths[j];
                c.text_fit(row.map_or(header[j], |e| e[j].as_str()), Rect::new(x, y, (width - 18.0).max(1.0), rh), look::BODY,
                    if i == 0 { look::T2 } else { look::T1 }, Align::Start);
                x += width;
            }
        }
    }
}

impl App for Admin {
    fn title(&self) -> String { "WinRust Administration".into() }
    fn caption_height(&self) -> f32 { 38.0 }
    fn min_size(&self) -> (f32, f32) { (900.0, 640.0) }
    fn start(&mut self, h: isize) {
        self.hwnd = h;
        self.elevated = winrust_common::proc::elevated();
        post(h, READY, 1, 0);
    }
    fn message(&mut self, msg: u32, first: usize, _: isize, cx: &mut Cx) {
        if msg != READY { return }
        if first == 1 { self.refresh(cx); }
        else {
            let Some(rx) = self.rx.take() else { return };
            match rx.try_recv() {
                Ok(reply) => self.finish(reply),
                Err(mpsc::TryRecvError::Empty) => self.rx = Some(rx),
                Err(mpsc::TryRecvError::Disconnected) => { self.saving = false; self.status = "The request stopped. Refresh to check the result.".into(); }
            }
        }
        cx.invalidate();
    }
    fn wake(&mut self, cx: &mut Cx) {
        if let Some(p) = &mut self.picker { p.poll(cx); return }
        if !self.tab.live() || self.paused { return }
        self.monitor.sample();
        self.data = live_rows(self.tab, &self.monitor);
        self.advance_to_valid();
        cx.wake_in(INTERVAL);
        cx.invalidate();
    }
    fn draw(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
        let (w, h) = f.size;
        c.fill(Rect::new(0.0, 0.0, w, h), 0.0, look::WELL);
        let cap = Rect::new(0.0, 0.0, w, 38.0);
        c.fill(cap, 0.0, look::MENU_SOLID);
        let right = caption::window_buttons(c, f, cap);
        c.text_fit(if self.elevated { "WinRust Administration (administrator)" } else { "WinRust Administration" },
            Rect::new(16.0, 0.0, right - 30.0, 38.0), look::BODY, look::T1, Align::Start);
        if let Some(p) = &mut self.picker {
            p.draw(c, f, Rect::new(12.0, 46.0, w - 24.0, h - 58.0));
            return
        }
        if let Some(form) = &self.form { form.draw(c,f); return }
        if let Some(editor) = &self.editor { editor.draw(c, f); return }
        let tw = (w - 40.0) / Tab::ALL.len() as f32;
        for (i, t) in Tab::ALL.iter().enumerate() {
            button(c, f, TAB_FIRST + i as Id, Rect::new(20.0 + i as f32 * tw, 52.0, tw - 4.0, 34.0), t.title(),
                if *t == self.tab { Kind::Accent } else { Kind::Quiet });
        }
        let foot = h - 52.0;
        // The pager of a long property list and the question of a change share this line.
        let paged = self.detail.as_ref().is_some_and(|d| d.rows.len() > PAGE);
        let asking = self.detail.as_ref().is_some_and(|d| d.confirm.is_some() || d.startup.is_some());
        let status = Rect::new(22.0, h - 95.0, w - if paged { 236.0 } else { 44.0 }, 32.0);
        if !asking {
            f.item(12, status);
            f.tip(self.status.clone());
            c.text_fit(&self.status, status, look::BODY, look::T2, Align::Start);
        }
        let mut table = Rect::new(20.0, 142.0, w - 40.0, h - 243.0);

        if let Some(d) = &self.detail {
            button(c, f, BACK, Rect::new(20.0, 96.0, 76.0, 32.0), "Back", Kind::Quiet);
            c.text_fit(&d.name, Rect::new(108.0, 95.0, w - 130.0, 36.0), Font::new(21.0, 600), look::T1, Align::Start);
            let rows: Vec<&Entry> = d.rows.iter().collect();
            self.table(c, f, table, ["Property", "Value", ""], [0.20, 0.80, 0.0], &rows, d.page, false);
            if asking {
                let (label, summary) = if let Some(edit) = &d.startup {
                    ("Apply startup", edit.summary())
                } else {
                    let action = d.confirm.unwrap();
                    if self.tab == Tab::Firewall && ops::profile(&d.key).is_some() {
                        let impact = if action == Action::Disable {
                            "Firewall protection will be off on these networks."
                        } else { "Traffic that violates the rules may be blocked." };
                        (action.label(), format!("{} firewall for {}? {impact}", action.label(), d.name))
                    } else {
                        (action.label(), format!("{} “{}”?", action.label(), d.name))
                    }
                };
                f.item(12, status);
                f.tip(summary.clone());
                c.text_fit(&summary, status, look::BODY, look::RED, Align::Start);
                // Cancel sits where the action button was: a double click never confirms.
                button(c, f, CANCEL, Rect::new(20.0, foot, 110.0, 32.0), "Cancel", Kind::Quiet);
                button(c, f, CONFIRM, Rect::new(w - 180.0, foot, 160.0, 32.0), label, Kind::Accent);
            } else if self.rx.is_none() && !d.rows.is_empty() {
                let mut x = 20.0;
                for (i, a) in ops::available(self.tab, &d.key, &d.rows, self.elevated).iter().enumerate() {
                    button(c, f, ACTION_FIRST + i as Id, Rect::new(x, foot, 110.0, 32.0), a.label(), Kind::Quiet);
                    x += 118.0;
                }
                if self.tab == Tab::Tasks || self.tab == Tab::Credentials {
                    button(c,f,RECORD,Rect::new(x,foot,125.,32.),"Edit",Kind::Quiet);
                    x += 130.;
                }
                if self.tab == Tab::Firewall && self.elevated && d.key.starts_with("rule:") {
                    button(c, f, RULE, Rect::new(x, foot, 145., 32.), "Edit port rule", Kind::Quiet);
                }
                if self.tab == Tab::Services && self.elevated && !ops::critical(&d.key) {
                    button(c, f, STARTUP, Rect::new(x, foot, 145.0, 32.0), "Startup type", Kind::Quiet);
                }
                if self.tab.needs_admin() && !self.elevated {
                    button(c, f, ELEVATE, Rect::new(x + 8.0, foot, 180.0, 32.0), "Run as administrator", Kind::Quiet);
                }
                button(c, f, CONSOLE, Rect::new(w - 208.0, foot, 188.0, 32.0), "Open in Windows", Kind::Quiet);
            }
            if d.rows.len() > PAGE {
                if d.page > 0 { button(c, f, PREV, Rect::new(w - 190.0, h - 95.0, 80.0, 30.0), "Previous", Kind::Quiet); }
                if (d.page + 1) * PAGE < d.rows.len() { button(c, f, NEXT, Rect::new(w - 102.0, h - 95.0, 80.0, 30.0), "Next", Kind::Quiet); }
            }
            return;
        }

        let rows = self.rows();
        c.text_fit(&format!("{}   ·   {}", self.tab.title(), rows.len()), Rect::new(22.0, 95.0, w * 0.4, 36.0), Font::new(21.0, 600), look::T1, Align::Start);
        let filter = if self.query.is_empty() { "Type to filter".into() } else { format!("Filter: {}", self.query) };
        c.text_fit(&filter, Rect::new(w * 0.42, 95.0, w * 0.58 - 116.0, 36.0), look::BODY, look::T2, Align::Start);
        if !self.query.is_empty() { button(c, f, CLEAR, Rect::new(w - 100.0, 96.0, 78.0, 32.0), "Clear", Kind::Quiet); }
        if self.tab == Tab::Performance {
            let graph = Rect::new(20.0, 142.0, w - 40.0, 130.0);
            self.graph(c, graph);
            table = Rect::new(20.0, 280.0, w - 40.0, h - 381.0);
        }
        let widths=if self.tab==Tab::Resources {[0.35,0.37,0.28]} else {[0.47,0.25,0.28]};
        self.table(c, f, table, self.tab.columns(), widths, &rows, self.page, true);
        button(c, f, REFRESH, Rect::new(20.0, foot, 100.0, 32.0), "Refresh", Kind::Quiet);
        if !rows.is_empty() { button(c, f, COPY, Rect::new(128.0, foot, 126.0, 32.0), "Copy filtered", Kind::Quiet); }
        if self.page > 0 { button(c, f, PREV, Rect::new(270.0, foot, 92.0, 32.0), "Previous", Kind::Quiet); }
        if self.tab == Tab::Performance {
            button(c, f, EXPORT, Rect::new(345.0, foot, 128.0, 32.0), "Save CSV", Kind::Quiet);
        } else {
            c.text_fit(&format!("{} / {}", self.page + 1, rows.len().div_ceil(PAGE).max(1)), Rect::new(370.0, foot, 90.0, 32.0), look::BODY, look::T2, Align::Center);
        }
        if (self.page + 1) * PAGE < rows.len() { button(c, f, NEXT, Rect::new(465.0, foot, 76.0, 32.0), "Next", Kind::Quiet); }
        if matches!(self.tab,Tab::Tasks|Tab::Credentials) && self.rx.is_none() {
            button(c,f,RECORD,Rect::new(550.,foot,170.,32.),if self.tab==Tab::Tasks {"New daily task"} else {"New credential"},Kind::Quiet);
        }
        if self.tab == Tab::Firewall && self.rx.is_none() {
            button(c, f, if self.elevated { RULE } else { ELEVATE }, Rect::new(550., foot, 166., 32.),
                if self.elevated { "New port rule" } else { "Run as administrator" }, Kind::Quiet);
        }
        if self.tab==Tab::Resources && !self.elevated {
            button(c,f,ELEVATE,Rect::new(646.,foot,145.,32.),"Administrator",Kind::Quiet);
        }
        if self.tab.live() { button(c, f, PAUSE, Rect::new(549.0, foot, 92.0, 32.0), if self.paused { "Resume" } else { "Pause" }, Kind::Quiet); }
        button(c, f, CONSOLE, Rect::new(w - 208.0, foot, 188.0, 32.0), "Open in Windows", Kind::Accent);
    }
    fn click(&mut self, id: Id, b: Button, _: f32, _: f32, cx: &mut Cx) {
        if let Some(p) = &mut self.picker {
            if let Some(choice) = p.click(id, b, cx) { self.picker_choice(choice, cx); }
            return
        }
        if b != Button::Left || self.saving { return }
        if let Some(form)=&mut self.form {
            if id==CANCEL { self.form=None; }
            else if form.click(id,cx,&mut self.picker) {
                let request=self.form.take().unwrap();
                self.status="Saving and verifying…".into();
                self.work(move|| Reply::Written(request.save()));
                self.saving=self.rx.is_some();
            }
            cx.invalidate();
            return
        }
        if let Some(editor) = &mut self.editor {
            if id == CANCEL { self.editor = None; }
            else if id == firewall::PROGRAM && editor.can_browse() {
                self.picker = Some(Picker::open_filtered(None, "Select firewall program",
                    "Applications (*.exe)", &["exe"], cx).local_only());
            }
            else if let Some(data) = editor.click(id, cx) {
                self.editor = None;
                self.status = "Saving disabled rule…".into();
                self.work(move || Reply::Written(firewall::write(data)));
                self.saving = self.rx.is_some();
            }
            cx.invalidate();
            return
        }
        if self.detail.as_ref().is_some_and(|d| d.confirm.is_some() || d.startup.is_some())
            && !matches!(id, CONFIRM | CANCEL) { return }
        match id {
            RECORD if matches!(self.tab, Tab::Tasks|Tab::Credentials) && self.rx.is_none() => {
                match records::Form::new(self.tab,self.detail.as_ref()) {
                    Ok(form)=>self.form=Some(form),
                    Err(e)=>{self.status=e.into(); cx.toast(e,None);}
                }
            }
            RULE if self.tab == Tab::Firewall && self.elevated && self.rx.is_none() => {
                self.editor = match &self.detail {
                    Some(d) => firewall::Editor::load(&d.key, &d.rows),
                    None => Some(firewall::Editor::new()),
                };
                if self.editor.is_none() {
                    self.status = "Edit disabled local TCP/UDP rules with up to 16 ports or ranges. Use Windows for other rules.".into();
                }
            }
            STARTUP => { self.preview_startup(); cx.focus(CANCEL); }
            EXPORT if self.tab == Tab::Performance && self.rx.is_none() => {
                if self.monitor.log.is_empty() { cx.toast("Wait for a performance sample first.", None); }
                else {
                    self.picker = Some(Picker::save_filtered(None, Some(std::path::Path::new("WinRust-Performance.csv")),
                        "Save performance log", "CSV (*.csv)", &["csv"], "csv", cx).local_only());
                }
            }
            i if (TAB_FIRST..TAB_FIRST + Tab::ALL.len() as Id).contains(&i) => self.switch(Tab::ALL[(i - TAB_FIRST) as usize], cx),
            i if (ROW_FIRST..ROW_FIRST + PAGE as Id).contains(&i) && self.detail.is_none() => self.open_row((i - ROW_FIRST) as usize, cx),
            i if i >= ACTION_FIRST && i < ROW_FIRST => {
                let tab = self.tab;
                if let Some(d) = &mut self.detail {
                    if let Some(&action) = ops::available(tab, &d.key, &d.rows, self.elevated).get((i - ACTION_FIRST) as usize) {
                        match ops::refusal(tab, action, &d.key) {
                            Some(why) => self.status = why.into(),
                            None if self.rx.is_none() => { d.confirm = Some(action); cx.focus(CANCEL); }
                            None => {}
                        }
                    }
                }
            }
            CANCEL => if let Some(d) = &mut self.detail { d.confirm = None; d.startup = None; },
            CONFIRM => self.confirm(),
            BACK => if self.rx.is_none() { self.back(cx); },
            REFRESH => self.refresh(cx),
            COPY => {
                cx.set_clipboard_text(self.rows().iter().map(|e| e[..3].join("\t")).collect::<Vec<_>>().join("\r\n"));
                cx.toast("Copied filtered rows.", None);
            }
            PREV => self.advance(false),
            NEXT => self.advance(true),
            PAUSE => {
                self.paused = !self.paused;
                if self.paused { self.monitor.stop_trace(); self.status = "Paused.".into(); }
                else { self.start_live(cx); }
            }
            ELEVATE => if !open_elevated(self.tab) { cx.toast("Not started. The prompt was cancelled or refused.", None); },
            CONSOLE => if !open_console(self.tab) { cx.toast("Windows could not open this console.", None); },
            CLEAR => { self.query.clear(); self.page = 0; }
            _ => {}
        }
        cx.invalidate();
    }
    fn text(&mut self, v: &str, cx: &mut Cx) {
        if let Some(p) = &mut self.picker { p.text(v, cx); return }
        if let Some(form)=&mut self.form {form.text(v);cx.invalidate();return}
        if let Some(editor) = &mut self.editor { editor.text(v); cx.invalidate(); return }
        if self.detail.is_some() || self.saving { return }
        self.query.extend(v.chars().filter(|c| !c.is_control()).take(100usize.saturating_sub(self.query.chars().count())));
        self.page = 0;
        cx.invalidate();
    }
    fn key(&mut self, vk: u32, mods: Mods, cx: &mut Cx) -> bool {
        if let Some(p) = &mut self.picker {
            let (used, choice) = p.key(vk, mods, cx);
            if let Some(choice) = choice { self.picker_choice(choice, cx); }
            return used
        }
        if self.saving { return true }
        if let Some(form)=&mut self.form {
            if form.key(vk) {self.form=None;}
            cx.invalidate();
            return true
        }
        if let Some(editor) = &mut self.editor {
            if editor.key(vk) { self.editor = None; }
            cx.invalidate();
            return true
        }
        match vk {
            8 if self.detail.is_none() => { self.query.pop(); self.page = 0; }
            27 => {
                if let Some(d) = &mut self.detail {
                    if d.startup.take().is_none() && d.confirm.take().is_none() && self.rx.is_none() { self.back(cx); }
                } else if !self.query.is_empty() { self.query.clear(); self.page = 0; }
                else { cx.close_window(); }
            }
            33 => self.advance(false),
            34 => self.advance(true),
            116 if self.detail.is_none() => self.refresh(cx),
            _ => return false,
        }
        cx.invalidate();
        true
    }
    fn down(&mut self,id:Id,b:Button,x:f32,_:f32,cx:&mut Cx){if b==Button::Left{if let Some(p)=&mut self.picker{p.down(id,x,cx);}}}
    fn drag(&mut self,id:Id,x:f32,_:f32,cx:&mut Cx){if let Some(p)=&mut self.picker{p.drag(id,x,cx);}}
    fn release(&mut self,id:Id,_:&mut Cx){if let Some(p)=&mut self.picker{p.release(id);}}
    fn close(&mut self, cx: &mut Cx) -> bool {
        if self.picker.is_some() { self.picker_choice(Choice::Cancel, cx); return false }
        if self.form.take().is_some() || self.editor.take().is_some() { cx.invalidate(); return false }
        self.monitor.stop_trace();
        !(self.saving || (self.detail.is_some() && self.rx.is_some()))
    }
    fn wheel(&mut self, _: Option<Id>, _: f32, dy: f32, _: Mods, cx: &mut Cx) { if let Some(p) = &mut self.picker { p.wheel(dy, cx); return } if self.form.is_some() || self.editor.is_some() { return } self.advance(dy < 0.0); cx.invalidate(); }
}

impl Admin {
    /// Back to the list, read again because the object may have changed.
    fn back(&mut self, cx: &mut Cx) {
        let page = self.page;
        self.refresh(cx);
        self.page = page;
    }
    fn advance_to_valid(&mut self) {
        self.page = self.page.min(self.rows().len().saturating_sub(1) / PAGE);
    }
}

pub fn run(tab: usize) {
    let tab = Tab::ALL.get(tab).copied().unwrap_or(Tab::Services);
    let code = run_window(Box::new(Admin::new(tab)), Options { class: "WinRustAdministration", size: (1030.0, 700.0), icon: 1, place_file: None });
    quit(code as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(a: &str, key: &str) -> Entry { [a.into(), "stopped".into(), "manual".into(), key.into()] }

    #[test]
    fn startup_review_blocks_unelevated_and_critical_services() {
        let mut a = Admin::new(Tab::Services);
        a.detail = Some(Detail { key: "Example".into(), rows: vec![row("Name", "")], ..Detail::default() });
        a.preview_startup();
        assert!(a.rx.is_none());
        a.elevated = true;
        a.detail.as_mut().unwrap().key = "RpcSs".into();
        a.preview_startup();
        assert!(a.rx.is_none());
    }

    #[test]
    fn firewall_review_cancels_without_a_worker() {
        let mut a = Admin::new(Tab::Firewall);
        a.elevated = true;
        a.detail = Some(Detail {
            key: "profile:Public".into(), name: "Public profile".into(),
            rows: ops::parse(b"Profile\tPublic\t\t\nEffective\tTrue\t\t\nLocal\tTrue\t\t").unwrap(),
            ..Detail::default()
        });
        let mut cx = Cx::default();
        a.click(ACTION_FIRST, Button::Left, 0.0, 0.0, &mut cx);
        assert_eq!(a.detail.as_ref().unwrap().confirm, Some(Action::Disable));
        a.click(CANCEL, Button::Left, 0.0, 0.0, &mut cx);
        assert!(a.detail.unwrap().confirm.is_none() && a.rx.is_none());
    }

    #[test]
    fn filter_ignores_the_hidden_key() {
        let mut a = Admin::new(Tab::Services);
        a.data = vec![row("One", "secret"), row("Two", "")];
        a.query = "secret".into();
        assert!(a.rows().is_empty());
        a.query = "TWO".into();
        assert_eq!(a.rows().len(), 1);
    }

    #[test]
    fn a_change_needs_a_confirmation_and_critical_services_get_none() {
        let mut cx = Cx::default();
        let mut a = Admin::new(Tab::Services);
        a.detail = Some(Detail { key: "Spooler".into(), rows: vec![row("Name", "")], ..Detail::default() });
        a.click(CONFIRM, Button::Left, 0.0, 0.0, &mut cx);
        assert!(a.rx.is_none(), "nothing to confirm");
        a.click(ACTION_FIRST + 1, Button::Left, 0.0, 0.0, &mut cx);
        assert_eq!(a.detail.as_ref().unwrap().confirm, Some(Action::Stop));
        assert!(a.rx.is_none(), "review alone changes nothing");
        a.click(CANCEL, Button::Left, 0.0, 0.0, &mut cx);
        assert_eq!(a.detail.as_ref().unwrap().confirm, None);
        a.detail.as_mut().unwrap().key = "RpcSs".into();
        a.click(ACTION_FIRST + 1, Button::Left, 0.0, 0.0, &mut cx);
        assert_eq!(a.detail.as_ref().unwrap().confirm, None);
    }

    #[test]
    fn live_views_have_rows_and_stay_on_a_valid_page() {
        let mut m = Monitor::default();
        m.sample();
        assert!(!live_rows(Tab::Resources, &m).is_empty());
        assert_eq!(live_rows(Tab::Performance, &m).len(), 9);
        let mut a = Admin::new(Tab::Resources);
        a.page = 99;
        a.data = vec![row("One", "")];
        a.advance_to_valid();
        assert_eq!(a.page, 0);
    }
}
