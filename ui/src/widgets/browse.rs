//! Single-file browser for callers that already dispatch Browse to a dedicated thread.
use crate::{
    core::App, frame::{Button, Cx, Frame, Id, Mods}, gfx::{Align, Canvas, Rect},
    window::{Options, post, run},
};
use super::{caption, explorer, picker::{Choice, Picker, Mode}};
use std::{sync::mpsc::{self, Sender}};

const READY: u32 = 0x8001;

/// Call only on a fresh worker with its own message queue.
/// Cancellation and host failure never launch a second dialog.
pub fn open(title: &'static str, label: &'static str, extensions: &'static [&'static str]) -> Choice {
    display(title, label, extensions, None)
}

/// Assisted selection leaves the caller responsible for validation and confirmation.
pub fn assist(mode: Mode, app: String) -> Choice {
    display("WinRust Explorer", "All files", &[], Some((mode, app)))
}

fn display(title: &'static str, label: &'static str, extensions: &'static [&'static str], assist: Option<(Mode,String)>) -> Choice {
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
    assist: Option<(Mode,String)>,
    picker: Option<Picker>,
    send: Sender<Choice>,
}

impl Browser {
    fn finish(&mut self, choice: Choice, cx: &mut Cx) {
        if let Choice::Open(paths) = &choice {
            if paths.len() != 1 || !paths[0].is_file() {
                cx.toast("Choose an existing file.", None);
                return;
            }
        }
        let _ = self.send.send(choice);
        cx.close_window();
    }
}

impl App for Browser {
    fn title(&self) -> String { self.title.into() }
    fn min_size(&self) -> (f32, f32) { (440.0, 362.0) }
    fn caption_height(&self) -> f32 { 36.0 }
    fn start(&mut self, hwnd: isize) { post(hwnd, READY, 0, 0); }
    fn message(&mut self, msg: u32, _: usize, _: isize, cx: &mut Cx) {
        if msg == READY && self.picker.is_none() {
            self.picker = Some(if let Some((mode, app)) = &self.assist {
                let action = match mode { Mode::Open => "Open", Mode::Save => "Save as", Mode::Folder => "Select folder" };
                let dir = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from).unwrap_or_default();
                Picker::compatibility(*mode, &dir, None, &format!("{action} for {app}"), vec![], 0, "", false, cx)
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
        c.text_fit(if self.assist.is_some() { "WinRust Explorer  ·  Confirm in the original app" } else { "WinRust Explorer" },Rect::new(14.0,0.0,right-24.0,36.0),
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
