//! Read-only System Configuration in the WinRust theme. This window does not
//! change boot settings, services or registry values. Unsupported boot editing
//! is an explicit Windows hand-off; startup management uses WinRust Task Manager.
use std::{
    path::PathBuf,
    ptr::null,
    sync::mpsc::{self, Receiver, TryRecvError},
};
use winrust_common::{reg, wide};
use winrust_ui::{
    anim::now_ms,
    core::App,
    frame::{Button, Cx, Frame, Id, Mods},
    gfx::{Align, Canvas, Font, Rect},
    widgets::{button::{button, Kind}, caption, field, field_model::{Ev, TextField}, look},
    window::{Options, quit, run as run_window},
};
use windows_sys::Win32::{
    Foundation::{ERROR_MORE_DATA, GetLastError},
    System::Services::*,
    UI::WindowsAndMessaging::{GetSystemMetrics, SM_CLEANBOOT, SW_SHOWNORMAL},
};

const OVERVIEW: Id = 10;
const SERVICES: Id = 11;
const REFRESH: Id = 12;
const WINDOWS: Id = 13;
const STARTUP: Id = 14;
const CLOSE: Id = 15;
const SEARCH: Id = 20;
const PREV: Id = 22;
const NEXT: Id = 23;
const FILTER_FIRST: Id = 30;
const SERVICE_ROW_FIRST: Id = 100;
const PAGE: usize = 5;
const MAX_SERVICES: usize = 4096;
const MAX_PASSES: usize = 32;
const BUFFER_BYTES: usize = 256 * 1024;

fn boot_label(value: i32) -> &'static str {
    match value {
        0 => "Normal boot",
        1 => "Safe Mode",
        2 => "Safe Mode with networking",
        _ => "Unknown boot mode",
    }
}

fn current_boot() -> &'static str {
    boot_label(unsafe { GetSystemMetrics(SM_CLEANBOOT) })
}

fn state_label(state: u32) -> &'static str {
    match state {
        SERVICE_STOPPED => "Stopped",
        SERVICE_START_PENDING => "Starting",
        SERVICE_STOP_PENDING => "Stopping",
        SERVICE_RUNNING => "Running",
        SERVICE_CONTINUE_PENDING => "Resuming",
        SERVICE_PAUSE_PENDING => "Pausing",
        SERVICE_PAUSED => "Paused",
        _ => "Unknown",
    }
}

fn start_label(start: Option<u32>, delayed: Option<u32>) -> &'static str {
    match start {
        Some(0) => "Boot",
        Some(1) => "System",
        Some(2) if delayed == Some(1) => "Auto (delayed)",
        Some(2) => "Automatic",
        Some(3) => "Manual",
        Some(4) => "Disabled",
        _ => "Unavailable",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Service {
    name: String,
    display: String,
    state: &'static str,
    start: &'static str,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum StatusFilter {
    #[default]
    All,
    Running,
    Stopped,
    Other,
}

impl StatusFilter {
    const OPTIONS: [Self; 4] = [Self::All, Self::Running, Self::Stopped, Self::Other];

    fn label(self) -> &'static str {
        match self { Self::All => "All", Self::Running => "Running", Self::Stopped => "Stopped", Self::Other => "Other" }
    }

    fn hint(self) -> &'static str {
        match self {
            Self::All => "All service statuses",
            Self::Running => "Services currently running",
            Self::Stopped => "Services currently stopped",
            Self::Other => "Paused, starting, stopping, resuming, pausing or unknown status",
        }
    }

    fn matches(self, row: &Service) -> bool {
        match self {
            Self::All => true,
            Self::Running => row.state == "Running",
            Self::Stopped => row.state == "Stopped",
            Self::Other => !matches!(row.state, "Running" | "Stopped"),
        }
    }

    fn for_id(id: Id) -> Option<Self> {
        let index = id.checked_sub(FILTER_FIRST)?;
        Self::OPTIONS.get(usize::try_from(index).ok()?).copied()
    }
}

/// Shared geometry keeps the search and the four status controls on one row
/// at the supported minimum width, with the same right margin as the list.
fn service_controls(w: f32) -> (Rect, [Rect; 4]) {
    let filter_start = w - 354.0;
    (Rect::new(24.0, 156.0, filter_start - 36.0, 34.0),
        std::array::from_fn(|i| Rect::new(filter_start + i as f32 * 84.0, 156.0, 78.0, 34.0)))
}

#[derive(Default)]
struct Snapshot {
    rows: Vec<Service>,
    limited: bool,
}

/// Validate the embedded SCM string pointers against the initialized buffer.
fn buffer_text(buf: &[usize], p: *const u16) -> Option<String> {
    let base = buf.as_ptr() as usize;
    let len = std::mem::size_of_val(buf);
    let offset = (p as usize).checked_sub(base)?;
    if offset >= len || offset % std::mem::align_of::<u16>() != 0 {
        return None;
    }
    // SAFETY: initialized, aligned buffer; use its own pointer provenance.
    let words = unsafe {
        std::slice::from_raw_parts(buf.as_ptr().cast::<u8>().add(offset).cast::<u16>(), (len - offset) / 2)
    };
    let end = words.iter().position(|&w| w == 0)?;
    Some(String::from_utf16_lossy(&words[..end]))
}

fn scan_services() -> Result<Snapshot, String> {
    // SAFETY: local SCM, read-only enumeration rights. Close on every exit.
    let scm = unsafe { OpenSCManagerW(null(), null(), SC_MANAGER_ENUMERATE_SERVICE) };
    if scm.is_null() {
        return Err(format!("Cannot open Service Control Manager (Windows error {}).", unsafe { GetLastError() }));
    }
    struct Handle(SC_HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) { unsafe { CloseServiceHandle(self.0); } }
    }
    let scm = Handle(scm);
    let mut result = Snapshot::default();
    let mut resume = 0u32;
    let mut known = std::collections::HashSet::new();
    let mut buf = vec![0usize; BUFFER_BYTES / std::mem::size_of::<usize>()];
    for _ in 0..MAX_PASSES {
        buf.fill(0);
        let before = resume;
        let (mut needed, mut count) = (0u32, 0u32);
        // SAFETY: aligned initialized buffer, exact size and valid out-pointers.
        // ERROR_MORE_DATA can still return valid rows and a resume handle.
        let ok = unsafe {
            EnumServicesStatusExW(scm.0, SC_ENUM_PROCESS_INFO, SERVICE_WIN32_OWN_PROCESS | SERVICE_WIN32_SHARE_PROCESS, SERVICE_STATE_ALL,
                buf.as_mut_ptr().cast(), BUFFER_BYTES as u32, &mut needed, &mut count, &mut resume, null())
        };
        let error = if ok == 0 { unsafe { GetLastError() } } else { 0 };
        if ok == 0 && error != ERROR_MORE_DATA {
            return Err(format!("Service enumeration failed (Windows error {error})."));
        }
        if count as usize > BUFFER_BYTES / std::mem::size_of::<ENUM_SERVICE_STATUS_PROCESSW>() {
            return Err("Invalid service enumeration result.".into());
        }
        // SAFETY: count checked against allocation; Windows initialized these
        // records. Embedded UTF-16 pointers are separately bounds-checked.
        let entries = unsafe {
            std::slice::from_raw_parts(buf.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>(), count as usize)
        };
        for entry in entries {
            let name = buffer_text(&buf, entry.lpServiceName).ok_or("Invalid service name in enumeration.")?;
            let display = buffer_text(&buf, entry.lpDisplayName).ok_or("Invalid display name in enumeration.")?;
            if name.is_empty() || name.contains(['\\', '/', '\0']) {
                return Err("Invalid service identity.".into());
            }
            if !known.insert(name.to_lowercase()) { continue; }
            if result.rows.len() == MAX_SERVICES {
                result.limited = true;
                break;
            }
            let key = format!(r"HKLM\SYSTEM\CurrentControlSet\Services\{name}");
            result.rows.push(Service {
                name, display,
                state: state_label(entry.ServiceStatusProcess.dwCurrentState),
                start: start_label(reg::get_dword(&key, "Start"), reg::get_dword(&key, "DelayedAutoStart")),
            });
        }
        if ok != 0 || result.limited {
            result.rows.sort_by_cached_key(|s| (s.display.to_lowercase(), s.name.to_lowercase()));
            return Ok(result);
        }
        if count == 0 || resume == 0 || resume == before {
            return Err("Service enumeration made no progress. Try refreshing.".into());
        }
    }
    result.limited = true;
    result.rows.sort_by_cached_key(|s| (s.display.to_lowercase(), s.name.to_lowercase()));
    Ok(result)
}

fn matches_query(row: &Service, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    row.name.to_lowercase().contains(&query) || row.display.to_lowercase().contains(&query)
}

fn start_startup() -> bool {
    let Some(exe) = std::env::var_os("ProgramFiles").map(PathBuf::from)
        .map(|path| path.join(r"rtaskmgr\rtaskmgr-win32.exe")) else { return false };
    exe.is_file() && winrust_common::proc::spawn_as_user(&exe, &["--startup".into()]).is_ok()
}

fn open_windows(hwnd: isize) -> bool {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    // Ask Windows for its system directory rather than trusting a process
    // environment variable for the executable of an explicit fallback.
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    let mut buffer = [0u16; 1024];
    let n = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    if n == 0 || n >= buffer.len() { return false; }
    let Ok(root) = String::from_utf16(&buffer[..n]) else { return false };
    let exe = PathBuf::from(root).join("msconfig.exe");
    if !exe.is_file() { return false; }
    // Explicit user action, exact executable, Windows still owns any UAC.
    unsafe {
        ShellExecuteW(hwnd as _, wide("open").as_ptr(), wide(&exe.to_string_lossy()).as_ptr(),
            null(), null(), SW_SHOWNORMAL) as isize > 32
    }
}

struct Config {
    services: bool,
    boot: &'static str,
    snapshot: Option<Snapshot>,
    pending: Option<Receiver<Result<Snapshot, String>>>,
    error: String,
    search: TextField,
    filter: StatusFilter,
    page: usize,
}

impl Config {
    fn new() -> Self { Self::with_boot(current_boot()) }

    fn with_boot(boot: &'static str) -> Self {
        Self { services: false, boot, snapshot: None, pending: None,
            error: String::new(), search: TextField::default(), filter: StatusFilter::All, page: 0 }
    }

    fn scan(&mut self, cx: &mut Cx) {
        if self.pending.is_some() { return; }
        self.snapshot = None;
        self.error.clear();
        self.page = 0;
        let (tx, rx) = mpsc::channel();
        match std::thread::Builder::new().name("winrust-scm-read".into()).spawn(move || {
            let _ = tx.send(scan_services());
        }) {
            Ok(_) => { self.pending = Some(rx); cx.wake_in(75); }
            Err(e) => self.error = format!("Could not start service scan: {e}"),
        }
    }

    fn filtered(&self) -> Vec<&Service> {
        self.snapshot.as_ref().map(|s| s.rows.iter().filter(|r| self.filter.matches(r) && matches_query(r, &self.search.text)).collect()).unwrap_or_default()
    }

    fn overview(&self, c: &mut Canvas<'_>, f: &mut Frame<'_>, w: f32) {
        c.text_fit("Startup and troubleshooting", Rect::new(24.0, 90.0, w-48.0, 30.0), Font::new(23.0, 600), look::T1, Align::Start);
        c.text_fit("Review the current session before making changes.", Rect::new(24.0, 124.0, w-48.0, 24.0), look::BODY, look::T2, Align::Start);
        c.fill(Rect::new(20.0, 164.0, w-40.0, 96.0), 12.0, look::CARD);
        c.text_fit("Current boot mode", Rect::new(36.0, 174.0, w-72.0, 22.0), look::BODY, look::T2, Align::Start);
        c.text_fit(self.boot, Rect::new(36.0, 199.0, w-72.0, 30.0), Font::new(21.0, 600), look::T1, Align::Start);
        c.text_fit("Read-only • Not a prediction of the next boot.", Rect::new(36.0, 231.0, w-72.0, 20.0), look::BODY, look::T2, Align::Start);
        c.fill(Rect::new(20.0, 272.0, w-40.0, 82.0), 12.0, look::CARD);
        c.text_fit("Startup apps", Rect::new(36.0, 283.0, w-284.0, 24.0), Font::new(15.0, 600), look::T1, Align::Start);
        c.text_fit("Manage apps that start with Windows.", Rect::new(36.0, 310.0, w-284.0, 22.0), look::BODY, look::T2, Align::Start);
        button(c, f, STARTUP, Rect::new(w-230.0, 296.0, 194.0, 34.0), "WinRust Task Manager", Kind::Accent);
        c.fill(Rect::new(20.0, 366.0, w-40.0, 96.0), 12.0, look::CARD);
        c.text_fit("Boot and advanced settings", Rect::new(36.0, 377.0, w-284.0, 24.0), Font::new(15.0, 600), look::T1, Align::Start);
        c.text_fit("Not editable in WinRust yet.", Rect::new(36.0, 403.0, w-284.0, 21.0), look::BODY, look::T2, Align::Start);
        c.text_fit("Windows may request administrator consent.", Rect::new(36.0, 425.0, w-284.0, 21.0), look::BODY, look::T2, Align::Start);
        button(c, f, WINDOWS, Rect::new(w-230.0, 395.0, 194.0, 34.0), "Open Windows msconfig", Kind::Quiet);
    }

    fn service_page(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, w: f32) {
        c.text_fit("Services", Rect::new(24.0, 90.0, w-48.0, 30.0), Font::new(23.0, 600), look::T1, Align::Start);
        c.text_fit("Read-only snapshot of services visible to your account.", Rect::new(24.0, 124.0, w-48.0, 24.0), look::BODY, look::T2, Align::Start);
        let (search, filters) = service_controls(w);
        field::field(c, f, SEARCH, search, &mut self.search, "Search display or service name");
        for (i, filter) in StatusFilter::OPTIONS.into_iter().enumerate() {
            button(c, f, FILTER_FIRST + i as Id, filters[i], filter.label(),
                if self.filter == filter { Kind::Accent } else { Kind::Quiet });
            f.tip(filter.hint());
        }
        c.fill(Rect::new(20.0, 202.0, w-40.0, 254.0), 12.0, look::CARD);
        let name_w = w - 300.0;
        c.text_fit("Service", Rect::new(32.0, 207.0, name_w-8.0, 25.0), look::BODY, look::T2, Align::Start);
        c.text_fit("Status", Rect::new(w-258.0, 207.0, 96.0, 25.0), look::BODY, look::T2, Align::Start);
        c.text_fit("Startup (registry)", Rect::new(w-152.0, 207.0, 112.0, 25.0), look::BODY, look::T2, Align::Start);
        let rows = self.filtered();
        let pages = rows.len().div_ceil(PAGE).max(1);
        let page = self.page.min(pages-1);
        for (i, row) in rows.iter().skip(page*PAGE).take(PAGE).enumerate() {
            let y = 236.0 + i as f32*42.0;
            f.item(SERVICE_ROW_FIRST + i as Id, Rect::new(24.0, y, w-48.0, 40.0));
            f.tip(format!("{} ({}) • Status: {} • Startup: {}", row.display, row.name, row.state, row.start));
            c.text_fit(&row.display, Rect::new(32.0, y, name_w-8.0, 21.0), Font::new(13.0, 600), look::T1, Align::Start);
            c.text_fit(&row.name, Rect::new(32.0, y+21.0, name_w-8.0, 18.0), Font::new(12.0, 400), look::T2, Align::Start);
            c.text_fit(row.state, Rect::new(w-258.0, y, 96.0, 38.0), look::BODY, look::T1, Align::Start);
            c.text_fit(row.start, Rect::new(w-152.0, y, 112.0, 38.0), look::BODY, look::T1, Align::Start);
        }
        if rows.is_empty() {
            let text = if self.pending.is_some() { "Reading local services..." } else if !self.error.is_empty() {
                &self.error
            } else if self.snapshot.as_ref().is_some_and(|s| s.rows.is_empty()) {
                "No services were returned for this account."
            } else if self.snapshot.is_some() { "No matches. Try another status or search term." } else { "Refresh to read services." };
            c.text_fit(text, Rect::new(36.0, 255.0, w-72.0, 40.0), look::BODY, look::T2, Align::Center);
        }
        let count = if self.pending.is_some() { "Scanning…".into() } else if let Some(s) = &self.snapshot {
            if s.limited { format!("{} of {} found • scan limit", rows.len(), s.rows.len()) }
            else { format!("{} of {} services", rows.len(), s.rows.len()) }
        } else { "No snapshot".into() };
        c.text_fit(&count, Rect::new(24.0, 462.0, w-300.0, 30.0), look::BODY, look::T2, Align::Start);
        if !rows.is_empty() {
            if page > 0 { button(c, f, PREV, Rect::new(w-250.0, 462.0, 74.0, 30.0), "Previous", Kind::Quiet); }
            c.text_fit(&format!("{} / {}", page+1, pages), Rect::new(w-170.0, 462.0, 64.0, 30.0), look::BODY, look::T2, Align::Center);
            if page+1 < pages { button(c, f, NEXT, Rect::new(w-100.0, 462.0, 76.0, 30.0), "Next", Kind::Quiet); }
        }
    }
}

impl App for Config {
    fn title(&self) -> String { "System Configuration".into() }
    fn min_size(&self) -> (f32, f32) { (700.0, 562.0) }
    fn caption_height(&self) -> f32 { 38.0 }
    fn draw(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
        let (w, h) = f.size;
        c.fill(Rect::new(0.0, 0.0, w, h), 0.0, look::WELL);
        let title = Rect::new(0.0, 0.0, w, 38.0);
        c.fill(title, 0.0, look::MENU_SOLID);
        let right = caption::window_buttons(c, f, title);
        c.text_fit("System Configuration", Rect::new(16.0, 0.0, (right-28.0).max(1.0), 38.0), look::BODY, look::T1, Align::Start);
        button(c, f, OVERVIEW, Rect::new(24.0, 48.0, 118.0, 32.0), "Overview", if self.services { Kind::Quiet } else { Kind::Accent });
        button(c, f, SERVICES, Rect::new(150.0, 48.0, 118.0, 32.0), "Services", if self.services { Kind::Accent } else { Kind::Quiet });
        if self.services { self.service_page(c, f, w); } else { self.overview(c, f, w); }
        if self.pending.is_none() {
            button(c, f, REFRESH, Rect::new(24.0, h-48.0, 96.0, 32.0), "Refresh", Kind::Quiet);
        }
        button(c, f, CLOSE, Rect::new(w-120.0, h-48.0, 96.0, 32.0), "Close", Kind::Quiet);
    }

    fn click(&mut self, id: Id, b: Button, _x: f32, _y: f32, cx: &mut Cx) {
        if b != Button::Left { return; }
        match id {
            OVERVIEW => self.services = false,
            SERVICES => {
                self.services = true;
                if self.snapshot.is_none() && self.pending.is_none() { self.scan(cx); }
            }
            REFRESH => {
                self.boot = current_boot();
                if self.services { self.scan(cx); }
            }
            STARTUP if !self.services => {
                if !start_startup() { cx.toast("WinRust Task Manager is not installed or could not start.", None); }
            }
            WINDOWS if !self.services => {
                if !open_windows(cx.hwnd()) { cx.toast("Windows System Configuration could not start or was cancelled.", None); }
            }
            id if self.services && StatusFilter::for_id(id).is_some() => {
                self.filter = StatusFilter::for_id(id).unwrap_or_default();
                self.page = 0;
            }
            PREV if self.services => self.page = self.page.saturating_sub(1),
            NEXT if self.services => self.page = (self.page+1).min(self.filtered().len().div_ceil(PAGE).max(1)-1),
            id if self.services && id == SEARCH+1 => { self.search.set_text(""); self.page=0; }
            CLOSE => cx.close_window(),
            _ => {}
        }
        cx.invalidate();
    }

    fn down(&mut self, id: Id, b: Button, x: f32, _: f32, cx: &mut Cx) {
        if self.services && id == SEARCH && b == Button::Left { self.search.mouse_down(x, cx.mods.shift, now_ms()); cx.invalidate(); }
    }
    fn drag(&mut self, id: Id, x: f32, _: f32, cx: &mut Cx) {
        if self.services && id == SEARCH { self.search.mouse_drag(x, now_ms()); cx.invalidate(); }
    }
    fn release(&mut self, id: Id, _: &mut Cx) {
        if id == SEARCH { self.search.mouse_up(); }
    }
    fn key(&mut self, vk: u32, mods: Mods, cx: &mut Cx) -> bool {
        if self.services && vk == 0x46 && mods.ctrl {
            cx.focus(SEARCH);
            return true;
        }
        if vk == 0x1b {
            if self.services && cx.focus == Some(SEARCH) && !self.search.text.is_empty() {
                self.search.set_text("");
                self.page = 0;
            } else if self.services { self.services = false; } else { cx.close_window(); }
            cx.invalidate();
            return true;
        }
        if self.services && cx.focus == Some(SEARCH) {
            let event = field::key(&mut self.search, cx, vk, mods, now_ms());
            if event == Ev::Edited { self.page = 0; }
            cx.invalidate();
            return event.used();
        }
        false
    }
    fn text(&mut self, value: &str, cx: &mut Cx) {
        if self.services && cx.focus == Some(SEARCH) {
            field::text(&mut self.search, value, now_ms());
            self.page = 0;
            cx.invalidate();
        }
    }
    fn wake(&mut self, cx: &mut Cx) {
        let Some(rx) = &self.pending else { return };
        match rx.try_recv() {
            Ok(result) => {
                self.pending = None;
                match result {
                    Ok(snapshot) => self.snapshot = Some(snapshot),
                    Err(error) => self.error = error,
                }
                self.page = 0;
                cx.invalidate();
            }
            Err(TryRecvError::Disconnected) => {
                self.pending = None;
                self.error = "Service scan stopped. Try refreshing.".into();
                cx.invalidate();
            }
            Err(TryRecvError::Empty) => cx.wake_in(75),
        }
    }
}

pub fn run() {
    let code = run_window(Box::new(Config::new()), Options {
        class: "WinRustSystemConfiguration", size: (760.0, 580.0), icon: 1, place_file: None,
    });
    quit(code as u32);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boot_and_service_labels_are_explicit() {
        assert_eq!(boot_label(0), "Normal boot");
        assert_eq!(boot_label(2), "Safe Mode with networking");
        assert_eq!(boot_label(3), "Unknown boot mode");
        assert_eq!(state_label(SERVICE_STOP_PENDING), "Stopping");
        assert_eq!(state_label(SERVICE_PAUSED), "Paused");
        assert_eq!(state_label(100), "Unknown");
        assert_eq!(start_label(None, None), "Unavailable");
        assert_eq!(start_label(Some(2), Some(1)), "Auto (delayed)");
        assert_eq!(start_label(Some(4), None), "Disabled");
    }

    #[test]
    fn service_search_checks_name_and_display_case_insensitively() {
        let row = Service { name: "W32Time".into(), display: "Windows Time".into(), state: "Running", start: "Manual" };
        assert!(matches_query(&row, " w32 "));
        assert!(matches_query(&row, "WINDOWS TIME"));
        assert!(!matches_query(&row, "running"));
    }

    #[test]
    fn status_filter_and_search_intersect_without_touching_the_system() {
        let mut config = Config::with_boot("Normal boot");
        config.services = true;
        let states = ["Running", "Stopped", "Paused", "Starting", "Unknown", "Running"];
        config.snapshot = Some(Snapshot {
            rows: states.into_iter().enumerate().map(|(i, state)| Service {
                name: format!("service{i}"), display: format!("Example service {i}"),
                state, start: "Manual",
            }).collect(),
            limited: false,
        });
        let mut cx = Cx::default();
        config.click(NEXT, Button::Left, 0.0, 0.0, &mut cx);
        assert_eq!(config.page, 1);
        config.click(FILTER_FIRST + 1, Button::Left, 0.0, 0.0, &mut cx);
        assert_eq!(config.page, 0);
        assert_eq!(config.filtered().len(), 2);
        assert!(config.filtered().iter().all(|row| row.state == "Running"));
        config.search.set_text("service5");
        assert_eq!(config.filtered().len(), 1);
        config.click(FILTER_FIRST + 2, Button::Left, 0.0, 0.0, &mut cx);
        assert!(config.filtered().is_empty());
        config.click(SEARCH + 1, Button::Left, 0.0, 0.0, &mut cx);
        assert_eq!(config.filtered().len(), 1);
        config.click(FILTER_FIRST + 3, Button::Left, 0.0, 0.0, &mut cx);
        assert_eq!(config.filtered().iter().map(|row| row.state).collect::<Vec<_>>(), vec!["Paused", "Starting", "Unknown"]);
        config.click(FILTER_FIRST, Button::Left, 0.0, 0.0, &mut cx);
        assert_eq!(config.filtered().len(), 6);
        assert!(config.pending.is_none());
        assert_eq!(StatusFilter::for_id(FILTER_FIRST - 1), None);
        assert_eq!(StatusFilter::for_id(FILTER_FIRST + 4), None);
    }

    #[test]
    fn service_search_shortcut_and_escape_preserve_the_snapshot() {
        let mut config = Config::with_boot("Normal boot");
        config.services = true;
        config.filter = StatusFilter::Stopped;
        config.snapshot = Some(Snapshot::default());
        let mut cx = Cx::default();
        assert!(config.key(0x46, Mods { ctrl: true, shift: false }, &mut cx));
        assert!(cx.reqs.iter().any(|req| matches!(req, winrust_ui::frame::Req::Focus(id) if *id == SEARCH)));
        config.search.set_text("example");
        config.page = 2;
        let mut cx = Cx { focus: Some(SEARCH), ..Cx::default() };
        assert!(config.key(0x1b, Mods::default(), &mut cx));
        assert!(config.search.text.is_empty());
        assert_eq!(config.page, 0);
        assert_eq!(config.filter, StatusFilter::Stopped);
        assert!(config.services && config.snapshot.is_some() && config.pending.is_none());
        assert!(config.key(0x1b, Mods::default(), &mut cx));
        assert!(!config.services);
    }

    #[test]
    fn service_controls_fit_minimum_and_wide_windows() {
        for w in [700.0, 760.0, 1200.0] {
            let (search, filters) = service_controls(w);
            assert!(search.w >= 280.0);
            assert!(search.x + search.w + 10.0 <= filters[0].x);
            for pair in filters.windows(2) {
                assert!(pair[0].x + pair[0].w <= pair[1].x);
            }
            assert!(filters[3].x + filters[3].w <= w - 24.0);
        }
    }

    #[test]
    fn scm_strings_must_be_bounded_and_terminated() {
        let mut buf = [0usize; 4];
        let p = buf.as_mut_ptr().cast::<u16>();
        unsafe { p.write('A' as u16); p.add(1).write(0); }
        assert_eq!(buffer_text(&buf, p).as_deref(), Some("A"));
        assert_eq!(buffer_text(&buf, std::ptr::null()), None);
        assert_eq!(buffer_text(&buf, p.wrapping_add(std::mem::size_of_val(&buf)/2)), None);
        buf.fill(usize::MAX);
        assert_eq!(buffer_text(&buf, p), None);
    }
}
