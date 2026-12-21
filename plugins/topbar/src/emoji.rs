//! Local-only emoji and GIF picker. Never send keystrokes to another application.
use std::sync::atomic::{AtomicBool,Ordering};
use winrust_ui::{core::App,frame::{Button,Cx,Frame,Id,Mods},gfx::{Align,Canvas,Rect},
    widgets::{button::{button,Kind},caption,explorer as ex,picker::{Choice,Picker}},
    window::{run,Options}};
static OPEN:AtomicBool=AtomicBool::new(false);
const ICONS:[&str;48]=[
    "😀","😂","🥹","😍","😎","🤔","😭","😅",
    "🥰","🤣","🤩","😉","🙃","😴","😤","🥳",
    "👍","👎","👏","🙌","🙏","🤝","👋","💪",
    "❤️","🧡","💛","💚","💙","💜","🖤","🤍",
    "🔥","✨","🎉","🌈","⚡","🚀","⭐","💡",
    "✅","❌","⚠️","💯","👀","🌻","🍀","☕"];
struct Editor { picker:Option<Picker> }
fn valid(path:&std::path::Path)->bool {
    use std::io::Read;
    let mut bytes=[0;6];
    path.extension().is_some_and(|x|x.eq_ignore_ascii_case("gif")) && path.is_file()
        && std::fs::File::open(path).and_then(|mut f|f.read_exact(&mut bytes)).is_ok()
        && (&bytes==b"GIF87a" || &bytes==b"GIF89a")
}
impl Editor{
    fn finish(&mut self,choice:Choice,cx:&mut Cx){
        self.picker=None;
        if let Choice::Open(paths)=choice {
            if let [path]=paths.as_slice(){
                if valid(path) && unsafe{crate::hist::gif(crate::BAR.load(Ordering::Relaxed) as _,path)}{
                    cx.close_window();return
                }
            }
            cx.toast("Could not copy GIF. Check the file and try again.",None);
        }
        cx.invalidate();
    }
}
impl App for Editor{
    fn title(&self)->String{"Emoji and GIFs".into()}
    fn caption_height(&self)->f32{36.0}
    fn min_size(&self)->(f32,f32){(530.0,420.0)}
    fn draw(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>){
        let (w,h)=f.size;
        c.fill(Rect::new(0.0,0.0,w,h),0.0,ex::WIN);
        let cap=Rect::new(0.0,0.0,w,36.0);
        c.fill(cap,0.0,ex::BAR);
        let right=caption::window_buttons(c,f,cap);
        c.text_fit("Emoji and GIFs",Rect::new(16.0,0.0,right-20.0,36.0),ex::BODY_M,ex::T1,Align::Start);
        if let Some(p)=&mut self.picker{p.draw(c,f,Rect::new(0.0,36.0,w,h-36.0));return}
        let (dx,dy)=((w-24.0)/8.0,(h-112.0)/6.0);
        for (i,item) in ICONS.iter().enumerate(){
            button(c,f,100+i as Id,Rect::new(14.0+(i%8) as f32*dx,46.0+(i/8) as f32*dy,dx-4.0,dy-4.0),item,Kind::Quiet);
        }
        c.text_fit("Select to copy, then paste with Ctrl+V.",Rect::new(16.0,h-54.0,w-175.0,36.0),ex::BODY_M,ex::T2,Align::Start);
        button(c,f,80,Rect::new(w-150.0,h-54.0,134.0,36.0),"Choose GIF…",Kind::Accent);
    }
    fn click(&mut self,id:Id,b:Button,_:f32,_:f32,cx:&mut Cx){
        if b!=Button::Left{return}
        if let Some(p)=&mut self.picker{
            if let Some(choice)=p.click(id,b,cx){self.finish(choice,cx)}
        }else if id==80{
            self.picker=Some(Picker::open_filtered(None,"Copy GIF","GIF images",&["gif"],cx).local_only());
            cx.invalidate();
        }else if (100..148).contains(&id){
            if unsafe{crate::hist::set_text(crate::BAR.load(Ordering::Relaxed) as _,ICONS[(id-100) as usize])}{
                cx.close_window()
            }else{cx.toast("Clipboard busy. Try again.",None);}
        }
    }
    fn close(&mut self,cx:&mut Cx)->bool {
        if self.picker.is_some() { self.finish(Choice::Cancel,cx); false } else { true }
    }
    fn key(&mut self,vk:u32,mods:Mods,cx:&mut Cx)->bool {
        if let Some(p) = &mut self.picker {
            let (used,choice) = p.key(vk,mods,cx);
            if let Some(choice) = choice { self.finish(choice,cx); }
            return used;
        }
        if vk == 0x1b { cx.close_window(); return true; }
        false
    }
    fn down(&mut self,id:Id,b:Button,x:f32,_:f32,cx:&mut Cx){if b==Button::Left{if let Some(p)=&mut self.picker{p.down(id,x,cx);}}}
    fn drag(&mut self,id:Id,x:f32,_:f32,cx:&mut Cx){if let Some(p)=&mut self.picker{p.drag(id,x,cx);}}
    fn release(&mut self,id:Id,_:&mut Cx){if let Some(p)=&mut self.picker{p.release(id);}}
    fn text(&mut self,v:&str,cx:&mut Cx){if let Some(p)=&mut self.picker{p.text(v,cx);}}
    fn wheel(&mut self,_:Option<Id>,_:f32,dy:f32,_:Mods,cx:&mut Cx){if let Some(p)=&mut self.picker{p.wheel(dy,cx);}}
    fn wake(&mut self,cx:&mut Cx){if let Some(p)=&mut self.picker{p.poll(cx);}}
}

pub fn show() {
    if OPEN.swap(true,Ordering::AcqRel) { return; }
    if std::thread::Builder::new().name("emoji-gif".into()).spawn(|| {
        struct Guard;
        impl Drop for Guard { fn drop(&mut self) { OPEN.store(false,Ordering::Release); } }
        let _guard = Guard;
        let app = Editor { picker: None };
        run(Box::new(app),Options { class:"WinRustEmojiGif",size:(680.0,504.0),icon:0,place_file:None });
    }).is_err() { OPEN.store(false,Ordering::Release); }
}
