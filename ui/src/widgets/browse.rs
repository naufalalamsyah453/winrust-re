//! Compact browser for callers that already dispatch Browse to a dedicated thread.
use crate::{
    core::App, frame::{Button, Cx, Frame, Id, Mods}, gfx::{Align, Canvas, Rect},
    window::{Options, post, run},
};
use super::{caption, explorer, picker::{Choice, CompatFilter, Picker, Mode}};
use std::{path::PathBuf, sync::mpsc::{self, Sender}};

/// Put the picker where the dialog it stands in for is.
fn center_over(hwnd: isize, [left, top, right, bottom]: [i32; 4]) {
    use windows_sys::Win32::{Foundation::RECT, UI::WindowsAndMessaging::{GetWindowRect, SetWindowPos, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER}};
    unsafe {
        let mut own: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd as _, &mut own) == 0 { return }
        let x = left + (right - left - (own.right - own.left)) / 2;
        let y = top + (bottom - top - (own.bottom - own.top)) / 2;
        SetWindowPos(hwnd as _, std::ptr::null_mut(), x, y.max(top.min(0)), 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

const READY: u32 = 0x8001;

/// Call only on a fresh worker with its own message queue.
/// Cancellation and host failure never launch a second dialog.
pub fn open(title: &'static str, label: &'static str, extensions: &'static [&'static str]) -> Choice {
    display(title, label, extensions, None)
}

/// What an assisted picker copies from the dialog it stands in for.
pub struct Assist {
    pub mode: Mode,
    /// The application's name, shown in the heading.
    pub app: String,
    /// The file name the application proposed (Save only).
    pub suggested: Option<PathBuf>,
    /// The application's selected file type; "All files" is always added.
    pub filter: Option<CompatFilter>,
    /// The original dialog's left, top, right and bottom, in screen pixels.
    pub over: Option<[i32; 4]>,
    /// The original Open dialog takes several files.
    pub multiple: bool,
    /// The folder the application asked to start in, when there is one.
    pub start: Option<PathBuf>,
}

/// The folder the picker opens in: the application's own choice when it exists, else the profile.
fn start_dir(a: &Assist) -> PathBuf {
    a.start.clone().filter(|p| p.is_dir()).or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from)).unwrap_or_default()
}

/// Assisted selection leaves the caller responsible for validation and confirmation.
pub fn assist(request: Assist) -> Choice {
    display("WinRust Explorer", "All files", &[], Some(request))
}

fn display(title: &'static str, label: &'static str, extensions: &'static [&'static str], assist: Option<Assist>) -> Choice {
    let (send, recv) = mpsc::channel();
    let dialog = Browser { title, label, extensions, assist, picker: None, send };
    let code = run(Box::new(dialog), Options {
        class: "WinRustCompactBrowse", size: (744.0, 540.0), icon: 0, place_file: None,
    });
    if code != 0 { return Choice::Cancel; }
    recv.try_recv().unwrap_or(Choice::Cancel)
}

struct Browser {
    title: &'static str,
    label: &'static str,
    extensions: &'static [&'static str],
    assist: Option<Assist>,
    picker: Option<Picker>,
    send: Sender<Choice>,
}

impl Browser {
    fn finish(&mut self, choice: Choice, cx: &mut Cx) {
        if let Choice::Open(paths) = &choice {
            let multiple = self.assist.as_ref().is_some_and(|a| a.multiple);
            if !acceptable(paths, multiple) {
                cx.toast("Choose an existing file.", None);
                return;
            }
        }
        let _ = self.send.send(choice);
        cx.close_window();
    }
}

/// Existing files only, and one unless the caller takes several.
fn acceptable(paths: &[PathBuf], multiple: bool) -> bool {
    !paths.is_empty() && (multiple || paths.len() == 1) && paths.iter().all(|p| p.is_file())
}

impl App for Browser {
    fn title(&self) -> String { self.title.into() }
    fn min_size(&self) -> (f32, f32) { (440.0, 362.0) }
    fn caption_height(&self) -> f32 { 36.0 }
    fn start(&mut self, hwnd: isize) {
        if let Some(over) = self.assist.as_ref().and_then(|a| a.over) { center_over(hwnd, over); }
        post(hwnd, READY, 0, 0);
    }
    fn message(&mut self, msg: u32, _: usize, _: isize, cx: &mut Cx) {
        if msg == READY && self.picker.is_none() {
            self.picker = Some(if let Some(a) = &self.assist {
                let action = match a.mode { Mode::Open => "Open", Mode::Save => "Save as", Mode::Folder => "Select folder" };
                let dir = start_dir(a);
                let mut groups: Vec<CompatFilter> = a.filter.clone().into_iter().collect();
                groups.push(CompatFilter { label: "All files".into(), extensions: vec![] });
                Picker::compatibility(a.mode, &dir, a.suggested.as_deref(), &format!("{action} for {}", a.app), groups, 0, "", a.multiple, cx)
            } else { Picker::open_filtered(None, self.title, self.label, self.extensions, cx) });
            cx.invalidate();
        }
    }
    fn draw(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
        let (w,h) = f.size;
        c.fill(Rect::new(0.0,0.0,w,h),0.0,explorer::WIN);
        let cap = Rect::new(0.0,0.0,w,36.0);
        c.fill(cap,0.0,explorer::BAR);
        let right = caption::window_buttons(c,f,cap);
        c.text_fit(if self.assist.is_some() { "WinRust Explorer  ·  The choice goes to the app" } else { "WinRust Explorer" },Rect::new(14.0,0.0,right-24.0,36.0),
                   explorer::BODY_M,explorer::T1,Align::Start);
        if let Some(p) = &mut self.picker { p.draw(c,f,Rect::new(0.0,36.0,w,h-36.0)); }
    }
    fn click(&mut self,id:Id,b:Button,_:f32,_:f32,cx:&mut Cx){if b==Button::Left{if let Some(p)=&mut self.picker{if let Some(choice)=p.click(id,b,cx){self.finish(choice,cx);}}}}
    fn key(&mut self,vk:u32,mods:Mods,cx:&mut Cx)->bool{if let Some(p)=&mut self.picker{let(used,choice)=p.key(vk,mods,cx);if let Some(choice)=choice{self.finish(choice,cx);}return used}false}
    fn down(&mut self,id:Id,b:Button,x:f32,_:f32,cx:&mut Cx){if b==Button::Left{if let Some(p)=&mut self.picker{p.down(id,x,cx);}}}
    fn drag(&mut self,id:Id,x:f32,_:f32,cx:&mut Cx){if let Some(p)=&mut self.picker{p.drag(id,x,cx);}}
    fn release(&mut self,id:Id,_:&mut Cx){if let Some(p)=&mut self.picker{p.release(id);}}
    fn text(&mut self,v:&str,cx:&mut Cx){if let Some(p)=&mut self.picker{p.text(v,cx);}}
    fn wheel(&mut self,_:Option<Id>,_:f32,dy:f32,_:Mods,cx:&mut Cx){if let Some(p)=&mut self.picker{p.wheel(dy,cx);}}
    fn wake(&mut self,cx:&mut Cx){if let Some(p)=&mut self.picker{p.poll(cx);}}
}

#[cfg(test)]
mod start_tests {
    use super::*;
    fn assist(start: Option<PathBuf>) -> Assist {
        Assist { mode: Mode::Open, app: "x".into(), suggested: None, filter: None, over: None, multiple: false, start }
    }
    #[test]
    fn the_applications_folder_is_used_only_when_it_exists() {
        let here = std::env::temp_dir();
        assert_eq!(start_dir(&assist(Some(here.clone()))), here);
        assert_ne!(start_dir(&assist(Some(here.join("wr-no-such-folder")))), here.join("wr-no-such-folder"));
        assert_eq!(start_dir(&assist(None)), std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default());
    }
}

#[cfg(test)]
#[test]
fn several_files_only_when_the_caller_takes_them() {
    let file = std::env::current_exe().unwrap();
    let two = [file.clone(), file.clone()];
    assert!(acceptable(&two[..1], false));
    assert!(!acceptable(&two, false));
    assert!(acceptable(&two, true));
    assert!(!acceptable(&[], true));
    assert!(!acceptable(&[file, PathBuf::from(r"C:\wr-missing-file")], true));
}
