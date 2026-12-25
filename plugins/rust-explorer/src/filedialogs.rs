//! Standalone, Explorer-independent file dialogs. They use the same host,
//! theme, DPI-aware drawing and caption controls as the file manager.
//! Opening once never changes the user's file associations.
use std::path::{Path, PathBuf};
use winrust_common::reg;
use winrust_ui::{
    anim::now_ms,
    core::App,
    frame::{Button, Cx, Frame, Id, Mods},
    gfx::{Align, Canvas, Font, Rect},
    widgets::{button::{button, toggle, Kind}, field, field_model::{Ev, TextField}, look, picker::{Picker,Choice}},
    window::{Options, run as run_window, quit},
};

const HEAD: f32 = 46.0;
const OPEN: Id = 12;
const BROWSE: Id = 13;
const ALWAYS: Id = 14;
const CLOSE: Id = 16;
const FIRST: Id = 30;
/// The most rows on screen at once (the window can be made taller).
const MAX_ROWS: usize = 12;
const ROW: f32 = 48.0;
const LIST_TOP: f32 = 124.0;
/// What stands under the list: the "always" switch with its line, then the buttons.
const FOOT: f32 = 142.0;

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

fn valid_executable(path:&Path)->bool{
    path.is_absolute()&&path.to_str().is_some()&&path.extension().is_some_and(|e|e.eq_ignore_ascii_case("exe"))&&path.is_file()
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

/// The name a program is listed by: its file name without `.exe`, first letter up (`notepad.exe` is "Notepad").
fn app_name(p: &Path) -> String {
    let stem = p.file_stem().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let mut c = stem.chars();
    c.next().map_or(stem.clone(), |f| f.to_uppercase().chain(c).collect())
}

struct FileDialog {
    path: PathBuf,
    choose: bool,
    picker: Option<Picker>,
    apps: Vec<PathBuf>,
    /// The program picked in the list or with Browse.
    selected: Option<PathBuf>,
    /// "Always use this app for .ext files" (WinRust's own list: `winrust_common::openwith`).
    always: bool,
    /// The first row on screen.
    top: usize,
}

impl FileDialog {
    fn new(choose: bool, path: PathBuf) -> Self {
        let mut apps = if choose { registered_apps(&path) } else { Vec::new() };
        // what was chosen as "always" before is the one that stands ready, and is on the list even if nothing else lists it
        let before = path.extension().and_then(|e| e.to_str()).and_then(winrust_common::openwith::get);
        if let Some(p) = &before {
            apps.retain(|a| !a.as_os_str().eq_ignore_ascii_case(p.as_os_str()));
            apps.insert(0, p.clone());
        }
        let selected = apps.first().cloned();
        Self { path, choose, picker: None, apps, selected, always: before.is_some(), top: 0 }
    }

    fn ext(&self) -> Option<&str> {
        self.path.extension().and_then(|e| e.to_str()).filter(|e| !e.is_empty())
    }

    /// Rows that fit under the header at the window's height.
    fn rows_fit(h: f32) -> usize {
        (((h - LIST_TOP - FOOT) / ROW).floor().max(1.0) as usize).min(MAX_ROWS)
    }

    fn open(&mut self, cx: &mut Cx) {
        let Some(p) = self.selected.clone().filter(|p| valid_executable(p)) else {
            cx.toast("Choose an application first.", None);
            return;
        };
        // "always" is kept for this kind of file; leaving it off clears an earlier choice (back to Windows' own default)
        if let Some(ext) = self.ext() {
            if !winrust_common::openwith::set(ext, self.always.then_some(p.as_path())) {
                cx.toast("Could not save the choice.", None);
            }
        }
        // Use the normal session token even if Explorer was started elevated.
        match winrust_common::proc::spawn_as_user(&p, &[self.path.to_string_lossy().into_owned()]) {
            Ok(_) => cx.close_window(),
            Err(e) => cx.toast(format!("Could not open file: {e}"), None),
        }
    }

    fn browse(&mut self, cx: &mut Cx) {
        if self.picker.is_some() { return }
        let near = std::env::var_os("ProgramFiles").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Program Files")).join("application.exe");
        self.picker = Some(Picker::open_filtered(Some(&near), "Choose application", "Applications (*.exe)", &["exe"], cx).local_only());
        cx.wake_in(50);
        cx.invalidate();
    }

    fn finish_picker(&mut self, choice: Choice, cx: &mut Cx) {
        self.picker = None;
        match choice {
            Choice::Open(paths) => {
                if let [path] = paths.as_slice() {
                    if valid_executable(path) {
                        // Picking is not authorization to run a program: it only selects it; Open is a separate action.
                        if !self.apps.iter().any(|a| a.as_os_str().eq_ignore_ascii_case(path.as_os_str())) {
                            self.apps.insert(0, path.clone());
                        }
                        self.selected = Some(path.clone());
                        self.top = self.apps.iter().position(|a| Some(a) == self.selected.as_ref()).unwrap_or(0);
                    } else { cx.toast("Choose an existing application executable (.exe).", None); }
                } else { cx.toast("Choose exactly one application.", None); }
            }
            Choice::Cancel => {}
            _ => cx.toast("Choose a local application.", None),
        }
        cx.invalidate();
    }

    fn paint_chooser(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, w: f32, h: f32) {
        c.text_fit("Choose an app to open this file", Rect::new(20.0, 57.0, w - 40.0, 32.0), Font::new(20.0, 600), look::T1, Align::Start);
        c.text_fit(&label(&self.path), Rect::new(20.0, 91.0, w - 40.0, 24.0), look::BODY, look::T2, Align::Start);
        let fit = Self::rows_fit(h);
        self.top = self.top.min(self.apps.len().saturating_sub(fit));
        for i in 0..fit {
            let Some(p) = self.apps.get(self.top + i) else { break };
            let r = Rect::new(20.0, LIST_TOP + i as f32 * ROW, w - 40.0, ROW - 4.0);
            let hot = f.focusable(FIRST + i as Id, r);
            f.hand();
            let selected = self.selected.as_deref().is_some_and(|s| s.as_os_str().eq_ignore_ascii_case(p.as_os_str()));
            c.fill(r, 8.0, if selected { look::accent().alpha(0.18) } else { look::T1.alpha(0.04 + 0.06 * hot.hover) });
            if selected { c.ring(r, 8.0, 1.0, look::accent()); }
            c.text_fit(&app_name(p), Rect::new(r.x + 14.0, r.y + 4.0, r.w - 28.0, 20.0), Font::new(14.0, 600), look::T1, Align::Start);
            c.text_fit(&p.display().to_string(), Rect::new(r.x + 14.0, r.y + 23.0, r.w - 28.0, 16.0), Font::new(11.0, 400), look::T2, Align::Start);
        }
        if self.apps.is_empty() {
            c.text_fit("No apps found for this file. Use Browse to pick one.", Rect::new(20.0, LIST_TOP + 8.0, w - 40.0, 24.0), look::BODY, look::T2, Align::Start);
        } else if self.apps.len() > fit {
            let n = self.apps.len();
            c.text_fit(&format!("{}–{} of {n}", self.top + 1, (self.top + fit).min(n)), Rect::new(w - 170.0, 57.0, 150.0, 20.0), Font::new(11.0, 400), look::T2, Align::End);
        }
        // the switch, its label and what it does
        let y = h - FOOT + 14.0;
        let on = self.always;
        toggle(c, f, ALWAYS, Rect::new(22.0, y, 38.0, 22.0), on);
        let what = self.ext().map_or("Always use this app for this kind of file".to_string(), |e| format!("Always use this app for .{} files", e.to_ascii_lowercase()));
        c.text_fit(&what, Rect::new(72.0, y - 1.0, w - 92.0, 24.0), look::BODY, look::T1, Align::Start);
        let note = if on { "Only in WinRust: its windows and desktop. Windows' own default app is not changed." } else { "Opens this file once; the default app is not changed." };
        c.text_fit(note, Rect::new(72.0, y + 24.0, w - 92.0, 20.0), Font::new(12.0, 400), look::T2, Align::Start);
        button(c, f, BROWSE, Rect::new(20.0, h - 50.0, 100.0, 32.0), "Browse…", Kind::Quiet);
        button(c, f, CLOSE, Rect::new(w - 212.0, h - 50.0, 92.0, 32.0), "Cancel", Kind::Quiet);
        button(c, f, OPEN, Rect::new(w - 112.0, h - 50.0, 92.0, 32.0), "Open", Kind::Accent);
    }
}

impl App for FileDialog {
    fn title(&self) -> String {
        if self.choose { "Open with".into() } else { format!("{} — Properties", label(&self.path)) }
    }
    fn min_size(&self) -> (f32, f32) { (440.0, if self.choose { 480.0 } else { 430.0 }) }
    fn popup(&self) -> bool { true }
    fn caption_height(&self) -> f32 { 0.0 }
    fn draw(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
        let (w, h) = f.size;
        c.fill(Rect::new(0.0, 0.0, w, h), 0.0, look::WELL);
        let r = Rect::new(0.0, 0.0, w, HEAD);
        c.fill(r, 0.0, look::MENU_SOLID);
        c.text_fit(&self.title(), Rect::new(20.0, 0.0, w - 40.0, HEAD), Font::new(13.0, 600), look::T1, Align::Start);
        if let Some(picker) = self.picker.as_mut() { picker.draw(c, f, Rect::new(0.0, HEAD, w, h - HEAD)); return }
        self.paint_chooser(c, f, w, h);
    }
    fn click(&mut self, id: Id, b: Button, _x: f32, _y: f32, cx: &mut Cx) {
        if b != Button::Left { return }
        if let Some(picker) = self.picker.as_mut() { if let Some(choice) = picker.click(id, b, cx) { self.finish_picker(choice, cx); } return }
        match id {
            CLOSE => cx.close_window(),
            OPEN if self.choose => self.open(cx),
            ALWAYS => self.always = !self.always,
            BROWSE => self.browse(cx),
            i if (FIRST..FIRST + MAX_ROWS as Id).contains(&i) => {
                if let Some(p) = self.apps.get(self.top + (i - FIRST) as usize).cloned() { self.selected = Some(p); }
            }
            _ => {}
        }
        cx.invalidate();
    }
    /// A double click on a program opens the file with it.
    fn double(&mut self, id: Id, cx: &mut Cx) {
        if self.picker.is_none() && (FIRST..FIRST + MAX_ROWS as Id).contains(&id) && self.selected.is_some() { self.open(cx); }
    }
    fn down(&mut self, id: Id, b: Button, x: f32, _y: f32, cx: &mut Cx) {
        if b != Button::Left { return }
        if let Some(picker) = self.picker.as_mut() { picker.down(id, x, cx); }
    }
    fn drag(&mut self, id: Id, x: f32, _y: f32, cx: &mut Cx) { if let Some(picker) = self.picker.as_mut() { picker.drag(id, x, cx); } }
    fn release(&mut self, id: Id, _cx: &mut Cx) { if let Some(picker) = self.picker.as_mut() { picker.release(id); } }
    fn wheel(&mut self, _id: Option<Id>, _dx: f32, dy: f32, _mods: Mods, cx: &mut Cx) {
        if let Some(picker) = self.picker.as_mut() { picker.wheel(dy, cx); return }
        if dy > 0.0 { self.top = self.top.saturating_sub(1); }
        if dy < 0.0 { self.top = (self.top + 1).min(self.apps.len().saturating_sub(1)); }
        cx.invalidate();
    }
    fn wake(&mut self, cx: &mut Cx) { if let Some(picker) = self.picker.as_mut() { picker.poll(cx); if picker.loading() { cx.wake_in(50); } } }
    fn close(&mut self, cx: &mut Cx) -> bool { if self.picker.is_some() { self.finish_picker(Choice::Cancel, cx); false } else { true } }
    fn key(&mut self, vk: u32, mods: Mods, cx: &mut Cx) -> bool {
        if let Some(picker) = self.picker.as_mut() { let (used, choice) = picker.key(vk, mods, cx); if let Some(choice) = choice { self.finish_picker(choice, cx); } return used }
        let at = self.selected.as_ref().and_then(|s| self.apps.iter().position(|a| a == s));
        match vk {
            0x1b => { cx.close_window(); true }
            0x0d => { self.open(cx); true }
            0x26 | 0x28 if !self.apps.is_empty() => {
                // up / down move the selection
                let i = match (vk, at) { (0x26, Some(i)) => i.saturating_sub(1), (0x28, Some(i)) => (i + 1).min(self.apps.len() - 1), _ => 0 };
                self.selected = Some(self.apps[i].clone());
                let fit = Self::rows_fit(self.min_size().1);
                if i < self.top { self.top = i; } else if i >= self.top + fit { self.top = i + 1 - fit; }
                cx.invalidate();
                true
            }
            _ => false,
        }
    }
    fn text(&mut self, s: &str, cx: &mut Cx) { if let Some(picker) = self.picker.as_mut() { picker.text(s, cx); } }
}

pub fn run(choose: bool, path: PathBuf) {
    if !choose { return crate::properties::run(path); }
    let app = FileDialog::new(choose, path);
    let code = run_window(Box::new(app), Options { class: "WinRustFileDialog", size: (550.0, if choose { 560.0 } else { 435.0 }), icon: 1, place_file: None });
    quit(code as u32);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dialog() -> FileDialog {
        FileDialog { path: PathBuf::from(r"C:\readme.txt"), choose: true, picker: None, apps: vec![], selected: None, always: false, top: 0 }
    }

    #[test]
    fn chooser_picker_cancellation_and_selection_never_launch_or_change_default() {
        let mut cx = Cx::default();
        let mut d = dialog();
        d.selected = Some(PathBuf::from(r"C:\Old\editor.exe"));
        d.picker = Some(Picker::preview_images("Choose application", "Apps", &["exe"], &mut cx).local_only());
        d.click(OPEN, Button::Left, 0.0, 0.0, &mut cx);
        assert!(d.picker.is_some());
        assert!(!d.close(&mut cx));
        assert!(d.picker.is_none());
        assert_eq!(d.selected, Some(PathBuf::from(r"C:\Old\editor.exe")));
        let dir = std::env::temp_dir().join(format!("wr-choose-app-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let app = dir.join("example.EXE");
        let other = dir.join("example.txt");
        std::fs::write(&app, b"test only, never executed").unwrap();
        std::fs::write(&other, b"not an executable").unwrap();
        d.finish_picker(Choice::Open(vec![other]), &mut cx);
        assert_eq!(d.selected, Some(PathBuf::from(r"C:\Old\editor.exe")));
        d.finish_picker(Choice::Open(vec![app.clone(), app.clone()]), &mut cx);
        assert_eq!(d.selected, Some(PathBuf::from(r"C:\Old\editor.exe")));
        d.finish_picker(Choice::Open(vec![app.clone()]), &mut cx);
        assert_eq!(d.selected, Some(app.clone()), "Browse selects, it does not open");
        assert_eq!(d.apps.first(), Some(&app), "and the program joins the list");
        assert!(d.picker.is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_row_selects_the_always_switch_flips_and_nothing_opens_without_a_valid_app() {
        let mut cx = Cx::default();
        let mut d = dialog();
        d.apps = vec![PathBuf::from(r"C:\A\a.exe"), PathBuf::from(r"C:\B\b.exe")];
        d.click(FIRST + 1, Button::Left, 0.0, 0.0, &mut cx);
        assert_eq!(d.selected, Some(PathBuf::from(r"C:\B\b.exe")));
        d.click(ALWAYS, Button::Left, 0.0, 0.0, &mut cx);
        assert!(d.always);
        d.click(ALWAYS, Button::Left, 0.0, 0.0, &mut cx);
        assert!(!d.always);
        // the program does not exist: nothing is saved and nothing starts (the dialog stays)
        d.click(OPEN, Button::Left, 0.0, 0.0, &mut cx);
        assert!(!cx.reqs.iter().any(|r| matches!(r, winrust_ui::frame::Req::Close)));
    }

    #[test]
    fn names_and_rows() {
        assert_eq!(app_name(Path::new(r"C:\Windows\notepad.exe")), "Notepad");
        assert_eq!(app_name(Path::new(r"C:\x\VLC.exe")), "VLC");
        assert_eq!(FileDialog::rows_fit(560.0), 6);
        assert_eq!(FileDialog::rows_fit(100.0), 1, "never none");
        assert_eq!(FileDialog::rows_fit(5000.0), MAX_ROWS);
    }

    #[test]
    fn chooser_only_parses_absolute_exe_paths_not_commands() {
        assert_eq!(exe_path(r#""C:\Program Files\Editor\editor.exe" "%1""#), Some(PathBuf::from(r"C:\Program Files\Editor\editor.exe")));
        assert_eq!(exe_path(r"C:\Windows\notepad.exe %1"), Some(PathBuf::from(r"C:\Windows\notepad.exe")));
        assert!(exe_path("notepad.exe").is_none());
        assert!(exe_path(r"C:\some\file.dll").is_none());
    }
}
