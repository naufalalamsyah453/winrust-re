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
    widgets::{button::{button, Kind}, field, field_model::{Ev, TextField}, look, picker::{Picker,Choice}},
    window::{Options, run as run_window, quit},
};

const HEAD: f32 = 46.0;
const INPUT: Id = 10;
const OPEN: Id = 12;
const BROWSE: Id = 13;
const NEXT: Id = 14;
const PREV: Id = 15;
const CLOSE: Id = 16;
const FIRST: Id = 30;
const PAGE: usize = 5;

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

struct FileDialog {
    path: PathBuf,
    choose: bool,
    picker: Option<Picker>,
    apps: Vec<PathBuf>,
    input: TextField,
    page: usize,

}

impl FileDialog {
    fn new(choose: bool, path: PathBuf) -> Self {
        let apps = if choose { registered_apps(&path) } else { Vec::new() };
        Self { path, choose, picker: None, apps, input: TextField::default(), page: 0 }
    }

    fn open(&mut self, cx: &mut Cx) {
        let p = PathBuf::from(self.input.text.trim().trim_matches('"'));
        if !valid_executable(&p) {
            cx.toast("Choose an existing application executable (.exe).", None);
            return;
        }
        // Use the normal session token even if Explorer was started elevated.
        match winrust_common::proc::spawn_as_user(&p, &[self.path.to_string_lossy().into_owned()]) {
            Ok(_) => cx.close_window(),
            Err(e) => cx.toast(format!("Could not open file: {e}"), None),
        }
    }

    fn browse(&mut self,cx:&mut Cx){
        if self.picker.is_some(){return}
        // The shared picker starts near the parent of a file path. For a
        // typed directory, use a placeholder path without probing it on UI.
        let typed=PathBuf::from(self.input.text.trim().trim_matches('"'));
        let near=if typed.is_absolute()&&!typed.to_string_lossy().starts_with(r"\\"){
            if typed.extension().is_some_and(|e|e.eq_ignore_ascii_case("exe")){typed}else{typed.join("application.exe")}
        }else{std::env::var_os("ProgramFiles").map(PathBuf::from).unwrap_or_else(||PathBuf::from(r"C:\Program Files")).join("application.exe")};
        self.picker=Some(Picker::open_filtered(Some(&near),"Choose application","Applications (*.exe)",&["exe"],cx).local_only());
        cx.wake_in(50);cx.invalidate();
    }
    fn finish_picker(&mut self,choice:Choice,cx:&mut Cx){
        self.picker=None;
        match choice{
            Choice::Open(paths)=>{
                if let [path]=paths.as_slice(){
                    if valid_executable(path){
                        // Selection is not authorization to run a program.
                        // Return to the chooser; Open once is a separate action.
                        if let Some(name)=path.to_str(){self.input.set_text(name);}
                    }else{cx.toast("Choose an existing application executable (.exe).",None);}
                }else{cx.toast("Choose exactly one application.",None);}
            }
            Choice::Cancel=>{}
            _=>cx.toast("Choose a local application or enter its full path.",None),
        }
        cx.focus(INPUT);cx.invalidate();
    }
    fn items(&self)->&[PathBuf]{&self.apps}

    fn paint_chooser(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, w: f32, h: f32) {
        c.text_fit("Choose an application", Rect::new(20.0, 57.0, w - 40.0, 32.0), Font::new(22.0, 600), look::T1, Align::Start);
        c.text_fit(&label(&self.path), Rect::new(20.0, 91.0, w - 40.0, 24.0), look::BODY, look::T2, Align::Start);
        for i in 0..PAGE {
            let Some(p) = self.items().get(self.page * PAGE + i) else { break };
            let r = Rect::new(20.0, 124.0 + i as f32 * 39.0, w - 40.0, 35.0);
            let hot = f.focusable(FIRST + i as Id, r);
            f.hand();
            let selected = self.input.text.eq_ignore_ascii_case(&p.to_string_lossy());
            c.fill(r, 8.0, if selected { look::accent().alpha(0.18) } else { look::T1.alpha(0.04 + 0.06 * hot.hover) });
            if selected { c.ring(r, 8.0, 1.0, look::accent()); }
            c.text_fit(&label(p), Rect::new(r.x + 12.0, r.y, r.w * 0.40, r.h), look::BODY, look::T1, Align::Start);
            c.text_fit(&p.display().to_string(), Rect::new(r.x + r.w * 0.43, r.y, r.w * 0.54, r.h), Font::new(11.0, 400), look::T2, Align::Start);
        }
        let pages = self.items().len().div_ceil(PAGE).max(1);
        if self.page > 0 { button(c, f, PREV, Rect::new(20.0, 323.0, 70.0, 30.0), "Previous", Kind::Quiet); }
        if self.page + 1 < pages { button(c, f, NEXT, Rect::new(w - 90.0, 323.0, 70.0, 30.0), "Next", Kind::Quiet); }
        c.text_fit(&format!("{} / {}", self.page + 1, pages), Rect::new(100.0, 323.0, w - 200.0, 30.0), look::BODY, look::T2, Align::Center);
        field::field(c, f, INPUT, Rect::new(20.0, 363.0, w - 148.0, 34.0), &mut self.input, "Full path to an .exe");
        button(c, f, BROWSE, Rect::new(w - 120.0, 363.0, 100.0, 34.0), "Browse…", Kind::Quiet);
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
    fn popup(&self) -> bool { true }
    fn caption_height(&self) -> f32 { 0.0 }
    fn draw(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
        let (w,h) = f.size;
        c.fill(Rect::new(0.0, 0.0, w, h), 0.0, look::WELL);
        let r = Rect::new(0.0, 0.0, w, HEAD);
        c.fill(r, 0.0, look::MENU_SOLID);
        c.text_fit(&self.title(), Rect::new(20.0, 0.0, w - 40.0, HEAD), Font::new(13.0, 600), look::T1, Align::Start);
        if let Some(picker)=self.picker.as_mut(){picker.draw(c,f,Rect::new(0.0,HEAD,w,h-HEAD));return}
        self.paint_chooser(c, f, w, h);
    }
    fn click(&mut self, id: Id, b: Button, _x: f32, _y: f32, cx: &mut Cx) {
        if b!=Button::Left{return}
        if let Some(picker)=self.picker.as_mut(){if let Some(choice)=picker.click(id,b,cx){self.finish_picker(choice,cx);}return}
        match id {
            CLOSE => cx.close_window(),
            OPEN if self.choose => self.open(cx),
            i if i == INPUT + 1 => self.input.set_text(""),
            NEXT if (self.page + 1) * PAGE < self.items().len() => self.page += 1,
            PREV => self.page = self.page.saturating_sub(1),
            BROWSE => self.browse(cx),
            i if i >= FIRST && i < FIRST + PAGE as Id => {
                if let Some(p) = self.items().get(self.page * PAGE + (i - FIRST) as usize).cloned() {
                    self.input.set_text(&p.to_string_lossy());
                }
            }
            _ => {}
        }
        cx.invalidate();
    }
    fn down(&mut self, id: Id, b: Button, x: f32, _y: f32, cx: &mut Cx) {
        if b!=Button::Left{return}
        if let Some(picker)=self.picker.as_mut(){picker.down(id,x,cx);return}
        if id == INPUT { self.input.mouse_down(x, cx.mods.shift, now_ms()); }
    }
    fn drag(&mut self,id:Id,x:f32,_y:f32,cx:&mut Cx){if let Some(picker)=self.picker.as_mut(){picker.drag(id,x,cx);}else if id==INPUT{self.input.mouse_drag(x,now_ms());cx.invalidate();}}
    fn release(&mut self,id:Id,_cx:&mut Cx){if let Some(picker)=self.picker.as_mut(){picker.release(id);}else if id==INPUT{self.input.mouse_up();}}
    fn wheel(&mut self,_id:Option<Id>,_dx:f32,dy:f32,_mods:Mods,cx:&mut Cx){if let Some(picker)=self.picker.as_mut(){picker.wheel(dy,cx);}}
    fn wake(&mut self,cx:&mut Cx){if let Some(picker)=self.picker.as_mut(){picker.poll(cx);if picker.loading(){cx.wake_in(50);}}}
    fn close(&mut self,cx:&mut Cx)->bool{if self.picker.is_some(){self.finish_picker(Choice::Cancel,cx);false}else{true}}
    fn key(&mut self, vk: u32, mods: Mods, cx: &mut Cx) -> bool {
        if let Some(picker)=self.picker.as_mut(){let (used,choice)=picker.key(vk,mods,cx);if let Some(choice)=choice{self.finish_picker(choice,cx);}return used}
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
        if let Some(picker)=self.picker.as_mut(){picker.text(s,cx);return}
        if self.choose && cx.focus == Some(INPUT) { field::text(&mut self.input, s, now_ms()); cx.invalidate(); }
    }

}

pub fn run(choose: bool, path: PathBuf) {
    if !choose { return crate::properties::run(path); }
    let app = FileDialog::new(choose, path);
    let code = run_window(Box::new(app), Options { class: "WinRustFileDialog", size: (550.0, if choose { 495.0 } else { 435.0 }), icon: 1, place_file: None });
    quit(code as u32);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chooser_picker_cancellation_and_selection_never_launch_or_change_default(){
        let mut cx=Cx::default();
        let mut dialog=FileDialog{path:PathBuf::from(r"C:\readme.txt"),choose:true,picker:None,apps:vec![],input:TextField::default(),page:0};
        dialog.input.set_text(r"C:\Old\editor.exe");
        dialog.picker=Some(Picker::preview_images("Choose application","Apps",&["exe"],&mut cx).local_only());
        dialog.click(OPEN,Button::Left,0.0,0.0,&mut cx);
        assert!(dialog.picker.is_some());
        assert!(!dialog.close(&mut cx));
        assert!(dialog.picker.is_none());assert_eq!(dialog.input.text,r"C:\Old\editor.exe");
        let dir=std::env::temp_dir().join(format!("wr-choose-app-{}",std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let app=dir.join("example.EXE");let other=dir.join("example.txt");
        std::fs::write(&app,b"test only, never executed").unwrap();
        std::fs::write(&other,b"not an executable").unwrap();
        dialog.finish_picker(Choice::Open(vec![other]),&mut cx);
        assert_eq!(dialog.input.text,r"C:\Old\editor.exe");
        dialog.finish_picker(Choice::Open(vec![app.clone(),app.clone()]),&mut cx);
        assert_eq!(dialog.input.text,r"C:\Old\editor.exe");
        dialog.finish_picker(Choice::Open(vec![app.clone()]),&mut cx);
        assert_eq!(dialog.input.text,app.to_str().unwrap());
        assert!(dialog.picker.is_none());assert!(cx.reqs.iter().any(|r|matches!(r,winrust_ui::frame::Req::Focus(id) if *id==INPUT)));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn chooser_only_parses_absolute_exe_paths_not_commands() {
        assert_eq!(exe_path(r#""C:\Program Files\Editor\editor.exe" "%1""#), Some(PathBuf::from(r"C:\Program Files\Editor\editor.exe")));
        assert_eq!(exe_path(r"C:\Windows\notepad.exe %1"), Some(PathBuf::from(r"C:\Windows\notepad.exe")));
        assert!(exe_path("notepad.exe").is_none());
        assert!(exe_path(r"C:\some\file.dll").is_none());
    }
}
