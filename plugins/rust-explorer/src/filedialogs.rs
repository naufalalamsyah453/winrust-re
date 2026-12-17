//! Standalone, Explorer-independent file dialogs. They use the same host,
//! theme, DPI-aware drawing and caption controls as the file manager.
//! Opening once never changes the user's file associations.
use std::{path::{Path, PathBuf}, os::windows::fs::MetadataExt};
use winrust_common::reg;
use winrust_ui::{
    anim::now_ms,
    core::App,
    frame::{Button, Cx, Frame, Id, Mods},
    gfx::{Align, Canvas, Font, Rect},
    widgets::{button::{button, Kind}, caption::window_buttons, field, field_model::{Ev, TextField}, look},
    window::{Options, run as run_window, quit},
};

const HEAD: f32 = 46.0;
const INPUT: Id = 10;
const OPEN: Id = 12;
const BROWSE: Id = 13;
const NEXT: Id = 14;
const PREV: Id = 15;
const CLOSE: Id = 16;
const ADVANCED: Id = 17;
const CALCULATE: Id = 18;
const FIRST: Id = 30;
const PAGE: usize = 5;
const SCAN_DONE: u32 = 0x8000 + 51;
const BROWSE_DONE: u32 = 0x8000 + 52;

fn label(p: &Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

fn exe_path(s: &str) -> Option<PathBuf> {
    let s = s.trim();
    let p = if let Some(rest) = s.strip_prefix('"') {
        rest.split_once('"')?.0
    } else {
        let end = s.to_ascii_lowercase().find(".exe")? + 4;
        s.get(..end)?
    };
    let p = PathBuf::from(p);
    (p.is_absolute() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"))).then_some(p)
}

fn add_app(out: &mut Vec<PathBuf>, p: PathBuf) {
    // Do not probe remote registration paths while opening the dialog.
    if p.is_absolute() && !p.to_string_lossy().starts_with(r"\\") && p.is_file()
        && !out.iter().any(|q| q.as_os_str().eq_ignore_ascii_case(p.as_os_str())) {
        out.push(p);
    }
}

fn registered_apps(file: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(ext) = file.extension().and_then(|e| e.to_str()) {
        let key = format!(r"HKCR\.{ext}");
        if let Some(prog) = reg::get_text(&key, "") {
            if let Some(p) = reg::get_text(&format!(r"HKCR\{prog}\shell\open\command"), "").and_then(|s| exe_path(&s)) {
                add_app(&mut out, p);
            }
        }
        let list = format!(r"HKCR\.{ext}\OpenWithList");
        for name in reg::subkeys(&list) {
            if let Some(p) = reg::get_text(&format!(r"HKCR\Applications\{name}\shell\open\command"), "").and_then(|s| exe_path(&s)) {
                add_app(&mut out, p);
            }
        }
    }
    // Registered desktop programs; the list is intentionally not a list of all
    // executables on disk. Browse also supports unregistered/portable programs.
    for root in [r"HKCU\Software\Microsoft\Windows\CurrentVersion\App Paths", r"HKLM\Software\Microsoft\Windows\CurrentVersion\App Paths"] {
        for name in reg::subkeys(root) {
            if let Some(p) = reg::get_text(&format!(r"{root}\{name}"), "").and_then(|s| exe_path(&s)) {
                add_app(&mut out, p);
            }
        }
    }
    for name in reg::subkeys(r"HKCR\Applications") {
        if let Some(p) = reg::get_text(&format!(r"HKCR\Applications\{name}\shell\open\command"), "").and_then(|s| exe_path(&s)) {
            add_app(&mut out, p);
        }
    }
    if let Some(root) = std::env::var_os("ProgramFiles") {
        add_app(&mut out, PathBuf::from(root).join(r"rs-notepad\rs-notepad.exe"));
    }
    if let Some(root) = std::env::var_os("SystemRoot") {
        add_app(&mut out, PathBuf::from(root).join(r"System32\notepad.exe"));
    }
    out
}

fn browse_exe(owner: isize) -> Option<String> {
    use windows::{core::w, Win32::{Foundation::HWND, System::Com::{CoInitializeEx, CoUninitialize, CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED}, UI::Shell::{FileOpenDialog, IFileOpenDialog, FOS_FORCEFILESYSTEM, FOS_FILEMUSTEXIST, SIGDN_FILESYSPATH}}};
    // Separate STA, not inside an App borrow or the main window's drawing loop.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok()?;
        let value = (|| {
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            d.SetTitle(w!("Choose an application (.exe)")).ok()?;
            d.SetOptions(d.GetOptions().ok()? | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST).ok()?;
            d.Show(Some(HWND(owner as *mut _))).ok()?;
            let p = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let result = p.to_string().ok();
            CoTaskMemFree(Some(p.0.cast()));
            result
        })();
        CoUninitialize();
        value
    }
}

#[derive(Default)]
struct SizeScan { bytes: u64, files: u64, dirs: u64, skipped: u64 }

fn scan_folder(root: PathBuf) -> SizeScan {
    let mut total = SizeScan::default();
    let mut stack = vec![root];
    while let Some(p) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&p) else { total.skipped += 1; continue };
        for entry in entries {
            let Ok(entry) = entry else { total.skipped += 1; continue };
            let Ok(m) = std::fs::symlink_metadata(entry.path()) else { total.skipped += 1; continue };
            // Junctions/symlinks/mountpoints can lead outside the tree or cycle.
            if m.file_attributes() & 0x400 != 0 { total.skipped += 1; continue }
            if m.is_dir() { total.dirs += 1; stack.push(entry.path()); }
            else { total.files += 1; total.bytes = total.bytes.saturating_add(m.len()); }
        }
    }
    total
}

struct FileDialog {
    path: PathBuf,
    choose: bool,
    meta: Option<std::fs::Metadata>,
    apps: Vec<PathBuf>,
    input: TextField,
    page: usize,
    scan: Option<SizeScan>,
    scanning: bool,
    browsing: bool,
}

impl FileDialog {
    fn new(choose: bool, path: PathBuf) -> Self {
        let apps = if choose { registered_apps(&path) } else { Vec::new() };
        let meta = std::fs::symlink_metadata(&path).ok();
        Self { path, choose, meta, apps, input: TextField::default(), page: 0, scan: None, scanning: false, browsing: false }
    }

    fn open(&mut self, cx: &mut Cx) {
        let p = PathBuf::from(self.input.text.trim().trim_matches('"'));
        if !p.is_absolute() || !p.is_file() || !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
            cx.toast("Choose an existing application executable (.exe).", None);
            return;
        }
        // Use the normal session token even if Explorer was started elevated.
        match winrust_common::proc::spawn_as_user(&p, &[self.path.to_string_lossy().into_owned()]) {
            Ok(_) => cx.close_window(),
            Err(e) => cx.toast(format!("Could not open file: {e}"), None),
        }
    }

    fn paint_properties(&self, c: &mut Canvas<'_>, f: &mut Frame<'_>, w: f32, h: f32) {
        c.text_fit(&label(&self.path), Rect::new(20.0, 64.0, w - 40.0, 34.0), Font::new(22.0, 600), look::T1, Align::Start);
        let Some(m) = &self.meta else {
            c.text_fit("Item is missing or access is denied.", Rect::new(20.0, 116.0, w - 40.0, 32.0), look::BODY, look::T2, Align::Start);
            button(c, f, CLOSE, Rect::new(w - 112.0, h - 52.0, 92.0, 32.0), "Close", Kind::Accent);
            return;
        };
        let dir = m.is_dir();
        let typ = if dir { "Folder".to_owned() } else { self.path.extension().map_or("File".to_owned(), |e| format!("{} file", e.to_string_lossy().to_uppercase())) };
        let loc = self.path.parent().map_or_else(|| self.path.display().to_string(), |p| p.display().to_string());
        let size = if let Some(s) = &self.scan { crate::size_text(s.bytes) } else if dir { if self.scanning { "Calculating…".into() } else { "Not calculated".into() } } else { crate::size_text(m.len()) };
        let contains = self.scan.as_ref().map_or_else(|| "—".to_string(), |s| format!("{} files, {} folders{}", s.files, s.dirs, if s.skipped > 0 { format!(" ({} skipped)", s.skipped) } else { String::new() }));
        let clock = { use crate::fm::backend::Backend; crate::fm::backend::Real.clock() };
        let attrs = format!("{}{}", if m.permissions().readonly() { "Read-only attribute" } else { "No read-only attribute" }, if m.file_attributes() & 2 != 0 { ", Hidden" } else { "" });
        let rows = [("Type", typ), ("Location", loc), ("Size", size), ("Contains", contains), ("Created", crate::fm::text::date(m.creation_time(), clock)), ("Modified", crate::fm::text::date(m.last_write_time(), clock)), ("Attributes", attrs)];
        c.fill(Rect::new(16.0, 108.0, w - 32.0, 218.0), 12.0, look::CARD);
        for (i, (key, val)) in rows.iter().enumerate() {
            let y = 110.0 + i as f32 * 30.0;
            c.text_fit(key, Rect::new(28.0, y, 90.0, 30.0), look::BODY, look::T2, Align::Start);
            c.text_fit(val, Rect::new(120.0, y, w - 148.0, 30.0), look::BODY, look::T1, Align::Start);
        }
        if dir && !self.scanning && m.file_attributes() & 0x400 == 0 {
            button(c, f, CALCULATE, Rect::new(20.0, 336.0, 132.0, 32.0), "Calculate size", Kind::Quiet);
        }
        button(c, f, ADVANCED, Rect::new(20.0, h - 52.0, 188.0, 32.0), "Windows properties", Kind::Quiet);
        button(c, f, CLOSE, Rect::new(w - 112.0, h - 52.0, 92.0, 32.0), "Close", Kind::Accent);
    }

    fn paint_chooser(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, w: f32, h: f32) {
        c.text_fit("Choose an application", Rect::new(20.0, 57.0, w - 40.0, 32.0), Font::new(22.0, 600), look::T1, Align::Start);
        c.text_fit(&label(&self.path), Rect::new(20.0, 91.0, w - 40.0, 24.0), look::BODY, look::T2, Align::Start);
        for i in 0..PAGE {
            let Some(p) = self.apps.get(self.page * PAGE + i) else { break };
            let r = Rect::new(20.0, 124.0 + i as f32 * 39.0, w - 40.0, 35.0);
            let hot = f.focusable(FIRST + i as Id, r);
            f.hand();
            let selected = self.input.text.eq_ignore_ascii_case(&p.to_string_lossy());
            c.fill(r, 8.0, if selected { look::accent().alpha(0.18) } else { look::T1.alpha(0.04 + 0.06 * hot.hover) });
            if selected { c.ring(r, 8.0, 1.0, look::accent()); }
            c.text_fit(&label(p), Rect::new(r.x + 12.0, r.y, r.w * 0.40, r.h), look::BODY, look::T1, Align::Start);
            c.text_fit(&p.display().to_string(), Rect::new(r.x + r.w * 0.43, r.y, r.w * 0.54, r.h), Font::new(11.0, 400), look::T2, Align::Start);
        }
        let pages = self.apps.len().div_ceil(PAGE).max(1);
        if self.page > 0 { button(c, f, PREV, Rect::new(20.0, 323.0, 70.0, 30.0), "Previous", Kind::Quiet); }
        if self.page + 1 < pages { button(c, f, NEXT, Rect::new(w - 90.0, 323.0, 70.0, 30.0), "Next", Kind::Quiet); }
        c.text_fit(&format!("{} / {}", self.page + 1, pages), Rect::new(100.0, 323.0, w - 200.0, 30.0), look::BODY, look::T2, Align::Center);
        field::field(c, f, INPUT, Rect::new(20.0, 363.0, w - 148.0, 34.0), &mut self.input, "Full path to an .exe");
        if !self.browsing { button(c, f, BROWSE, Rect::new(w - 120.0, 363.0, 100.0, 34.0), "Browse…", Kind::Quiet); }
        c.text_fit("Opens this file once; default app is not changed.", Rect::new(20.0, 407.0, w - 40.0, 24.0), Font::new(12.0, 400), look::T2, Align::Start);
        button(c, f, CLOSE, Rect::new(w - 220.0, h - 50.0, 92.0, 32.0), "Cancel", Kind::Quiet);
        button(c, f, OPEN, Rect::new(w - 120.0, h - 50.0, 100.0, 32.0), "Open once", Kind::Accent);
    }
}

impl App for FileDialog {
    fn title(&self) -> String {
        if self.choose { "Open with".into() } else { format!("{} — Properties", label(&self.path)) }
    }
    fn min_size(&self) -> (f32, f32) { (440.0, if self.choose { 480.0 } else { 430.0 }) }
    fn caption_height(&self) -> f32 { HEAD }
    fn draw(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
        let (w,h) = f.size;
        c.fill(Rect::new(0.0, 0.0, w, h), 0.0, look::WELL);
        let r = Rect::new(0.0, 0.0, w, HEAD);
        c.fill(r, 0.0, look::MENU_SOLID);
        let end = window_buttons(c, f, r);
        c.text_fit(&self.title(), Rect::new(16.0, 0.0, (end - 24.0).max(0.0), HEAD), Font::new(13.0, 600), look::T1, Align::Start);
        if self.choose { self.paint_chooser(c, f, w, h); } else { self.paint_properties(c, f, w, h); }
    }
    fn click(&mut self, id: Id, _b: Button, _x: f32, _y: f32, cx: &mut Cx) {
        match id {
            CLOSE => cx.close_window(),
            OPEN if self.choose => self.open(cx),
            i if i == INPUT + 1 => self.input.set_text(""),
            NEXT if (self.page + 1) * PAGE < self.apps.len() => self.page += 1,
            PREV => self.page = self.page.saturating_sub(1),
            BROWSE if self.choose && !self.browsing => {
                self.browsing = true;
                let hwnd = cx.hwnd();
                std::thread::spawn(move || {
                    let p = browse_exe(hwnd);
                    crate::fm::live::post_boxed(hwnd, BROWSE_DONE, p);
                });
            }
            ADVANCED if !self.choose => crate::native_properties(&self.path),
            CALCULATE if !self.choose && !self.scanning => {
                self.scanning = true;
                let p = self.path.clone();
                let hwnd = cx.hwnd();
                std::thread::spawn(move || { crate::fm::live::post_boxed(hwnd, SCAN_DONE, scan_folder(p)); });
            }
            i if i >= FIRST && i < FIRST + PAGE as Id => {
                if let Some(p) = self.apps.get(self.page * PAGE + (i - FIRST) as usize) {
                    self.input.set_text(&p.to_string_lossy());
                }
            }
            _ => {}
        }
        cx.invalidate();
    }
    fn down(&mut self, id: Id, _b: Button, x: f32, _y: f32, cx: &mut Cx) {
        if id == INPUT { self.input.mouse_down(x, cx.mods.shift, now_ms()); }
    }
    fn key(&mut self, vk: u32, mods: Mods, cx: &mut Cx) -> bool {
        if vk == 0x1b { cx.close_window(); return true; }
        if self.choose && cx.focus == Some(INPUT) {
            let ev = field::key(&mut self.input, cx, vk, mods, now_ms());
            if ev == Ev::Enter { self.open(cx); }
            cx.invalidate();
            return ev.used();
        }
        false
    }
    fn text(&mut self, s: &str, cx: &mut Cx) {
        if self.choose && cx.focus == Some(INPUT) { field::text(&mut self.input, s, now_ms()); cx.invalidate(); }
    }
    fn message(&mut self, msg: u32, wp: usize, _lp: isize, cx: &mut Cx) {
        match msg {
            SCAN_DONE => { self.scan = Some(unsafe { *Box::from_raw(wp as *mut SizeScan) }); self.scanning = false; }
            BROWSE_DONE => {
                self.browsing = false;
                if let Some(p) = unsafe { *Box::from_raw(wp as *mut Option<String>) } { self.input.set_text(&p); }
            }
            _ => {}
        }
        cx.invalidate();
    }
}

pub fn run(choose: bool, path: PathBuf) {
    let app = FileDialog::new(choose, path);
    let code = run_window(Box::new(app), Options { class: "WinRustFileDialog", size: (550.0, if choose { 495.0 } else { 435.0 }), icon: 1, place_file: None });
    quit(code as u32);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chooser_only_parses_absolute_exe_paths_not_commands() {
        assert_eq!(exe_path(r#""C:\Program Files\Editor\editor.exe" "%1""#), Some(PathBuf::from(r"C:\Program Files\Editor\editor.exe")));
        assert_eq!(exe_path(r"C:\Windows\notepad.exe %1"), Some(PathBuf::from(r"C:\Windows\notepad.exe")));
        assert!(exe_path("notepad.exe").is_none());
        assert!(exe_path(r"C:\some\file.dll").is_none());
    }
}
