//! The emoji picker and the local GIF copier.
//!
//! The picker opens as a small popup at the caret of a text field of another application (by the shortcut, or by a click in the
//! field), and types the chosen emoji into it as Unicode key events (`focus::type_into`). That is the one place the bar sends
//! keystrokes to another program, and only for a click on an emoji in this popup; if they cannot be sent (an elevated target, a
//! window that went away) the emoji goes to the clipboard instead. GIFs cannot be typed, so they are still copied for pasting.
use std::sync::atomic::{AtomicBool,Ordering};
use crate::emoji_data::CATEGORIES;
use winrust_ui::{anim::now_ms,core::App,frame::{Button,Cx,Frame,Id,Mods},gfx::{Align,Canvas,Font,Rect,EMOJI_FAMILY},
    widgets::{button::{button,Kind},caption,explorer as ex,list::{grid,row_of},list_model::ListState,picker::{Choice,Picker},
        scroll::{bar_down,bar_drag,bar_id,bar_up,wheel}},
    window::{run,Options}};
static OPEN:AtomicBool=AtomicBool::new(false);
/// The popup's size, and the height of its drag strip.
const POP:(f32,f32)=(376.0,372.0);
const TAB:Id=120;
const GRID:Id=300;
const GRIP:f32=18.0;
/// An emoji popup: the window the emoji is typed into and the screen point it opens at.
struct Pop { target:isize, anchor:(i32,i32) }
struct Editor { picker:Option<Picker>, pop:Option<Pop>, cat:usize, list:ListState }
impl Editor{
    /// The category tabs and, under them, the emoji of the category in a scrolling grid.
    fn emoji_area(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>,r:Rect){
        let tw=r.w/CATEGORIES.len() as f32;
        for (k,(label,name,_)) in CATEGORIES.iter().enumerate(){
            let t=Rect::new(r.x+k as f32*tw,r.y,tw,32.0);
            let hot=f.item(TAB+k as Id,t);
            f.hand();
            f.tip((*name).to_owned());
            c.fill(t,6.0,ex::ink(0.07*hot.hover));
            c.text_fit(label,t,Font::new(18.0,400).family(EMOJI_FAMILY),ex::T1,Align::Center);
            if k==self.cat{c.fill(Rect::new(t.x+6.0,t.y+t.h-3.0,t.w-12.0,2.0),1.0,ex::T1);}
        }
        let items=CATEGORIES[self.cat].2;
        let area=Rect::new(r.x,r.y+36.0,r.w,(r.h-36.0).max(0.0));
        grid(c,f,GRID,area,&mut self.list,items.len(),40.0,40.0,|c,_,i,rect,_|{
            c.text_fit(items[i],rect,Font::new(24.0,400).family(EMOJI_FAMILY),ex::T1,Align::Center);
        });
    }
    fn new(pop:Option<Pop>)->Self{Self{picker:None,pop,cat:0,list:ListState::default()}}
}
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
    fn popup(&self)->bool{self.pop.is_some()}
    fn popup_topmost(&self)->bool{self.pop.is_some()}
    /// The strip at the top and the hint text are handles: dragging them moves the popup.
    fn popup_grip(&self,x:f32,y:f32)->bool{self.pop.is_some()&&(y<GRIP||(y>POP.1-40.0&&y<POP.1-10.0&&x<POP.0-110.0))}
    fn popup_anchor(&self)->Option<(i32,i32)>{self.pop.as_ref().map(|p|p.anchor)}
    fn caption_height(&self)->f32{if self.pop.is_some(){0.0}else{36.0}}
    fn min_size(&self)->(f32,f32){if self.pop.is_some(){(100.0,100.0)}else{(530.0,420.0)}}
    fn draw(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>){
        let (w,h)=f.size;
        if self.pop.is_some(){
            c.fill(Rect::new(0.0,0.0,w,h),0.0,ex::BAR);
            c.fill(Rect::new(1.0,1.0,w-2.0,h-2.0),0.0,ex::WIN);
            c.fill(Rect::new(w/2.0-16.0,7.0,32.0,4.0),2.0,ex::T2);
            self.emoji_area(c,f,Rect::new(8.0,GRIP+2.0,w-16.0,h-GRIP-2.0-48.0));
            c.text_fit("Click an emoji to type it",Rect::new(14.0,h-40.0,w-110.0,30.0),ex::BODY_M,ex::T2,Align::Start);
            button(c,f,81,Rect::new(w-86.0,h-40.0,74.0,30.0),"GIF…",Kind::Quiet);
            return
        }
        c.fill(Rect::new(0.0,0.0,w,h),0.0,ex::WIN);
        let cap=Rect::new(0.0,0.0,w,36.0);
        c.fill(cap,0.0,ex::BAR);
        let right=caption::window_buttons(c,f,cap);
        c.text_fit("Emoji and GIFs",Rect::new(16.0,0.0,right-20.0,36.0),ex::BODY_M,ex::T1,Align::Start);
        if let Some(p)=&mut self.picker{p.draw(c,f,Rect::new(0.0,36.0,w,h-36.0));return}
        self.emoji_area(c,f,Rect::new(12.0,42.0,w-24.0,h-42.0-62.0));
        c.text_fit("Select an emoji to copy it, then paste with Ctrl+V.",Rect::new(16.0,h-54.0,w-175.0,36.0),ex::BODY_M,ex::T2,Align::Start);
        button(c,f,80,Rect::new(w-150.0,h-54.0,134.0,36.0),"Choose GIF…",Kind::Accent);
    }
    fn click(&mut self,id:Id,b:Button,_:f32,_:f32,cx:&mut Cx){
        if b!=Button::Left{return}
        if let Some(p)=&mut self.picker{
            if let Some(choice)=p.click(id,b,cx){self.finish(choice,cx)}
        }else if id==81{
            cx.close_window();
            show_gif();
        }else if id==80{
            self.picker=Some(Picker::open_filtered(None,"Copy GIF","GIF images",&["gif"],cx).local_only());
            cx.invalidate();
        }else if (TAB..TAB+CATEGORIES.len() as Id).contains(&id){
            self.cat=(id-TAB) as usize;
            self.list=ListState::default();
            cx.invalidate();
        }else if let Some(i)=row_of(GRID,id).filter(|&i|i<CATEGORIES[self.cat].2.len()){
            let text=CATEGORIES[self.cat].2[i];
            if let Some(pop)=&self.pop{
                let target=pop.target;
                std::thread::spawn(move||{
                    if !crate::focus::type_into(target,text){
                        // not typed (an elevated or vanished target): leave it on the clipboard for Ctrl+V
                        unsafe{crate::hist::set_text(BAR.load(Ordering::Relaxed) as _,text)};
                    }
                });
                cx.close_window();
            }else if unsafe{crate::hist::set_text(crate::BAR.load(Ordering::Relaxed) as _,text)}{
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
    fn down(&mut self,id:Id,b:Button,x:f32,y:f32,cx:&mut Cx){
        if b!=Button::Left{return}
        if let Some(p)=&mut self.picker{p.down(id,x,cx);}
        else if id==bar_id(GRID){bar_down(&mut self.list.scroll,y,now_ms());}
    }
    fn drag(&mut self,id:Id,x:f32,y:f32,cx:&mut Cx){
        if let Some(p)=&mut self.picker{p.drag(id,x,cx);}
        else if id==bar_id(GRID){bar_drag(&mut self.list.scroll,y,now_ms());cx.invalidate();}
    }
    fn release(&mut self,id:Id,_:&mut Cx){
        if let Some(p)=&mut self.picker{p.release(id);}
        else if id==bar_id(GRID){bar_up(&mut self.list.scroll);}
    }
    fn text(&mut self,v:&str,cx:&mut Cx){if let Some(p)=&mut self.picker{p.text(v,cx);}}
    fn wheel(&mut self,_:Option<Id>,_:f32,dy:f32,_:Mods,cx:&mut Cx){
        if let Some(p)=&mut self.picker{p.wheel(dy,cx);}
        else{wheel(&mut self.list.scroll,cx.pointer,dy,40.0,now_ms());cx.invalidate();}
    }
    fn wake(&mut self,cx:&mut Cx){if let Some(p)=&mut self.picker{p.poll(cx);}}
}

use crate::BAR;
use std::sync::{Mutex,atomic::AtomicU32};
use winrust_common::reg;

const KEY:&str=r"HKCU\Software\WinRust\Topbar";
const HOTKEY:&str="EmojiHotkey";
const CLICK:&str="EmojiOnClick";
const MOD_ALT:u32=1;const MOD_CTRL:u32=2;const MOD_SHIFT:u32=4;const MOD_WIN:u32=8;
/// Ctrl+Alt+period, as `modifiers << 8 | virtual key`.
pub const DEFAULT:u32=((MOD_ALT|MOD_CTRL)<<8)|0xbe;
/// Posted to the bar when the shortcut changed: the hotkey is registered on the bar's own thread.
pub const REKEY:u32=windows_sys::Win32::UI::WindowsAndMessaging::WM_APP+31;
const ID:i32=902;
static SHORTCUT:AtomicU32=AtomicU32::new(DEFAULT);
static ON_CLICK:AtomicBool=AtomicBool::new(true);
static WATCHING:AtomicBool=AtomicBool::new(false);
static LAST:Mutex<Option<(isize,i32,i32,i32,i32)>>=Mutex::new(None);

/// A shortcut is usable when it has a real key and at least one of Ctrl, Alt or Win (Shift alone would break typing).
pub fn shortcut_ok(packed:u32)->bool{
    let (mods,vk)=(packed>>8,packed&255);
    mods<=15&&mods&(MOD_ALT|MOD_CTRL|MOD_WIN)!=0&&vk!=0&&vk!=255&&!matches!(vk,0x10..=0x12|0x5b|0x5c|0xa0..=0xa5)
}
/// "Ctrl+Alt+." for a packed shortcut.
pub fn label(packed:u32)->String{
    let (mods,vk)=(packed>>8,packed&255);
    let mut out=String::new();
    for (bit,name) in [(MOD_CTRL,"Ctrl"),(MOD_ALT,"Alt"),(MOD_SHIFT,"Shift"),(MOD_WIN,"Win")]{
        if mods&bit!=0{out+=name;out.push('+')}
    }
    match vk{
        0x30..=0x39|0x41..=0x5a=>out.push(vk as u8 as char),
        0x70..=0x87=>out+=&format!("F{}",vk-0x6f),
        0xba=>out.push(';'),0xbb=>out.push('='),0xbc=>out.push(','),0xbd=>out.push('-'),0xbe=>out.push('.'),0xbf=>out.push('/'),
        0xc0=>out.push('`'),0xdb=>out.push('['),0xdc=>out.push('\\'),0xdd=>out.push(']'),0xde=>out.push('\''),
        0x20=>out+="Space",0x09=>out+="Tab",0x0d=>out+="Enter",0x2d=>out+="Insert",
        _=>out+=&format!("key {vk:#x}"),
    }
    out
}
pub fn shortcut()->u32{SHORTCUT.load(Ordering::Relaxed)}
pub fn on_click()->bool{ON_CLICK.load(Ordering::Relaxed)}

pub fn init(){
    let path=reg::user_path(KEY);
    let saved=reg::get_dword(&path,HOTKEY).filter(|&v|shortcut_ok(v)).unwrap_or(DEFAULT);
    SHORTCUT.store(saved,Ordering::Relaxed);
    ON_CLICK.store(reg::get_dword(&path,CLICK)!=Some(0),Ordering::Relaxed);
    if on_click(){watch()}
}
/// Registers the shortcut with the bar's window (replacing the earlier one). The bar's thread only.
pub unsafe fn register(hwnd:windows_sys::Win32::Foundation::HWND)->bool{
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey,UnregisterHotKey};
    UnregisterHotKey(hwnd,ID);
    let p=shortcut();
    RegisterHotKey(hwnd,ID,(p>>8)|0x4000,p&255)!=0 // MOD_NOREPEAT
}
pub fn set_shortcut(packed:u32)->bool{
    if !shortcut_ok(packed)||!reg::set_dword(&reg::user_path(KEY),HOTKEY,packed){return false}
    SHORTCUT.store(packed,Ordering::Relaxed);
    unsafe{windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(BAR.load(Ordering::Relaxed) as _,REKEY,0,0)};
    true
}
pub fn toggle_on_click()->bool{
    let on=!on_click();
    if !reg::set_dword(&reg::user_path(KEY),CLICK,on as u32){return false}
    ON_CLICK.store(on,Ordering::Relaxed);
    if on{watch()}
    true
}

/// The shortcut was pressed: the picker opens only if a text field of another application has the focus.
pub fn hotkey(){
    let _=std::thread::Builder::new().name("emoji-focus".into()).spawn(||{
        if let Some(field)=crate::focus::active_field(){
            *LAST.lock().unwrap()=Some(field.key);
            open_at(field);
        }
    });
}
/// Watches for the end of a left click and opens the picker when it landed in another field than the last one.
fn watch(){
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState,VK_LBUTTON};
    if WATCHING.swap(true,Ordering::AcqRel){return}
    let started=std::thread::Builder::new().name("emoji-click".into()).spawn(||{
        let mut was=false;
        loop{
            std::thread::sleep(std::time::Duration::from_millis(30));
            let down=unsafe{GetAsyncKeyState(VK_LBUTTON as i32)}<0;
            let released=was&&!down;
            was=down;
            if !released||!on_click()||OPEN.load(Ordering::Acquire){continue}
            std::thread::sleep(std::time::Duration::from_millis(130)); // the field takes the focus and the caret
            let field=crate::focus::active_field();
            let key=field.map(|f|f.key);
            let fresh={let mut last=LAST.lock().unwrap();let fresh=key.is_some()&&*last!=key;*last=key;fresh};
            if let (true,Some(field))=(fresh,field){open_at(field)}
        }
    }).is_ok();
    if !started{WATCHING.store(false,Ordering::Release)}
}

fn open_at(field:crate::focus::Field){
    start("emoji-popup",Editor::new(Some(Pop{target:field.window,anchor:field.caret})),"WinRustEmojiPop",POP);
}
fn show_gif(){
    start("emoji-gif",Editor::new(None),"WinRustEmojiGif",(680.0,504.0));
}
pub fn show(){show_gif()}
fn start(name:&str,app:Editor,class:&'static str,size:(f32,f32)){
    if OPEN.swap(true,Ordering::AcqRel) { return; }
    if std::thread::Builder::new().name(name.into()).spawn(move|| {
        struct Guard;
        impl Drop for Guard { fn drop(&mut self) { OPEN.store(false,Ordering::Release); } }
        let _guard = Guard;
        run(Box::new(app),Options { class,size,icon:0,place_file:None });
    }).is_err() { OPEN.store(false,Ordering::Release); }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn the_popup_is_dragged_by_its_top_strip_and_hint_and_stays_on_top(){
        let popup=Editor::new(Some(Pop{target:0,anchor:(0,0)}));
        assert!(popup.popup_topmost());
        assert!(popup.popup_grip(100.0,5.0),"the strip");
        assert!(popup.popup_grip(40.0,POP.1-25.0),"the hint");
        assert!(!popup.popup_grip(100.0,100.0),"an emoji");
        assert!(!popup.popup_grip(POP.0-40.0,POP.1-25.0),"the GIF button");
        assert!(!Editor::new(None).popup_topmost());
    }
    #[test] fn the_default_is_ctrl_alt_period_and_reads_as_such(){
        assert!(shortcut_ok(DEFAULT));
        assert_eq!(label(DEFAULT),"Ctrl+Alt+.");
        assert_eq!(label(((MOD_WIN|MOD_SHIFT)<<8)|b'E' as u32),"Shift+Win+E");
        assert_eq!(label((MOD_CTRL<<8)|0x71),"Ctrl+F2");
    }
    #[test] fn a_shortcut_needs_a_real_key_and_a_modifier_that_does_not_break_typing(){
        assert!(!shortcut_ok(b'E' as u32),"no modifier");
        assert!(!shortcut_ok((MOD_SHIFT<<8)|b'E' as u32),"shift alone types capitals");
        assert!(!shortcut_ok((MOD_CTRL<<8)|0x11),"a modifier is no key");
        assert!(!shortcut_ok(MOD_CTRL<<8),"no key");
        assert!(!shortcut_ok((16<<8)|b'E' as u32),"unknown modifier bit");
        assert!(shortcut_ok((MOD_ALT<<8)|0x20));
    }
}
