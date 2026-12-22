//! Emoji picker. It opens next to a text field that has the caret, from a shortcut of your choice or by clicking the field, and
//! never takes the focus from it. One click types the emoji into that field. Keystrokes go only to the window that was in
//! front when the picker opened and only after that click; if it is gone, the emoji goes to the clipboard instead.
use std::sync::atomic::{AtomicBool,AtomicI32,AtomicU32,Ordering::{Relaxed,AcqRel,Release}};
use windows::Win32::{Foundation::RECT as WRect,System::Com::{CoCreateInstance,CoInitializeEx,CLSCTX_INPROC_SERVER,COINIT_APARTMENTTHREADED},
    UI::Accessibility::{CUIAutomation,IUIAutomation,IUIAutomationValuePattern}};
use windows_sys::Win32::{Foundation::{HWND,POINT},Graphics::Gdi::ClientToScreen,UI::{Input::KeyboardAndMouse::*,WindowsAndMessaging::*}};
use windows::core::Interface;
use winrust_ui::{core::App,frame::{Button,Cx,Frame,Id,Mods},gfx::{Align,Canvas,Rect,Font},
    widgets::{button::{button,Kind},explorer as ex,picker::Choice,browse},window::{run,Options}};

static OPEN:AtomicBool=AtomicBool::new(false);
static AUTO:AtomicBool=AtomicBool::new(true);
static KEY_MODS:AtomicU32=AtomicU32::new(MOD_CONTROL|MOD_ALT);
static KEY_VK:AtomicU32=AtomicU32::new(0xbe);
static CLICK_X:AtomicI32=AtomicI32::new(0);
static CLICK_Y:AtomicI32=AtomicI32::new(0);
static HOOK:AtomicI32=AtomicI32::new(0);
/// Posted to the bar by the mouse hook after a left click.
pub const CLICKED:u32=WM_APP+0x2c1;
/// Posted by the picker to the bar: wp mods, lp key. The bar registers it, keeps it, and says so.
pub const REKEY:u32=WM_APP+0x2c2;
pub const CLICK_TIMER:usize=0x2c1;
const HOTKEY:i32=902;

const ICONS:[&str;72]=[
    "😀","😃","😄","😁","😆","😅","😂","🤣","🥹",
    "😊","🙂","😉","😍","🥰","😘","😋","😎","🤩",
    "🤔","🙄","😴","😭","😤","😡","🥳","😱","🤗",
    "👍","👎","👏","🙌","🙏","🤝","👋","💪","👀",
    "❤️","🧡","💛","💚","💙","💜","🖤","🤍","💔",
    "🔥","✨","🎉","🌈","⚡","🚀","⭐","💡","💯",
    "✅","❌","⚠️","❓","❗","☕","🍕","🎂","🍀",
    "🐶","🐱","🦊","🐼","🌻","🌍","📌","📎","🔒"];

fn key_file()->Option<std::path::PathBuf>{winrust_common::data_file("emoji-key.txt")}
fn auto_file()->Option<std::path::PathBuf>{winrust_common::data_file("emoji-auto.txt")}
/// Windows' own modifier bits.
const MOD_ALT:u32=1;const MOD_CONTROL:u32=2;const MOD_SHIFT:u32=4;const MOD_WIN:u32=8;

pub fn parse_key(text:&str)->Option<(u32,u32)>{
    let (m,v)=text.trim().split_once(' ')?;
    let (m,v):(u32,u32)=(m.parse().ok()?,v.trim().parse().ok()?);
    valid_key(m,v).then_some((m,v))
}
/// A shortcut needs Ctrl, Alt or Win, or is a function key. Plain letters would eat the typing.
fn valid_key(mods:u32,vk:u32)->bool{
    mods<=15 && (0x08..=0xfe).contains(&vk) && !is_modifier(vk) && !(1..=6).contains(&vk)
        && (mods&(MOD_ALT|MOD_CONTROL|MOD_WIN)!=0 || (0x70..=0x87).contains(&vk))
}
fn is_modifier(vk:u32)->bool{matches!(vk,0x10..=0x12|0x5b|0x5c|0xa0..=0xa5)}

pub fn key_label(mods:u32,vk:u32)->String{
    let mut s=String::new();
    for (bit,name) in [(MOD_CONTROL,"Ctrl"),(MOD_ALT,"Alt"),(MOD_SHIFT,"Shift"),(MOD_WIN,"Win")]{
        if mods&bit!=0{s.push_str(name);s.push('+')}
    }
    s.push_str(&match vk{
        0x70..=0x87=>format!("F{}",vk-0x6f),
        0xbe=>".".into(),0xbc=>",".into(),0xbf=>"/".into(),0xba=>";".into(),0xde=>"'".into(),0xdb=>"[".into(),0xdd=>"]".into(),
        0xdc=>"\\".into(),0xbd=>"-".into(),0xbb=>"=".into(),0xc0=>"`".into(),0x20=>"Space".into(),0x0d=>"Enter".into(),
        0x09=>"Tab".into(),0x08=>"Backspace".into(),0x2d=>"Insert".into(),0x2e=>"Delete".into(),0x24=>"Home".into(),0x23=>"End".into(),
        0x21=>"PageUp".into(),0x22=>"PageDown".into(),0x25=>"Left".into(),0x26=>"Up".into(),0x27=>"Right".into(),0x28=>"Down".into(),
        0x30..=0x39|0x41..=0x5a=>(vk as u8 as char).to_string(),
        _=>format!("key {vk:#x}"),
    });
    s
}
pub fn shortcut()->String{key_label(KEY_MODS.load(Relaxed),KEY_VK.load(Relaxed))}
pub fn auto_on()->bool{AUTO.load(Relaxed)}

/// Read the saved choices, register the shortcut and, if wanted, start watching clicks. Bar thread.
pub unsafe fn init(bar:HWND){
    if let Some((m,v))=key_file().and_then(|f|std::fs::read_to_string(f).ok()).and_then(|t|parse_key(&t)){
        KEY_MODS.store(m,Relaxed);KEY_VK.store(v,Relaxed);
    }
    AUTO.store(auto_file().and_then(|f|std::fs::read_to_string(f).ok()).is_none_or(|t|t.trim()!="0"),Relaxed);
    if RegisterHotKey(bar,HOTKEY,KEY_MODS.load(Relaxed)|0x4000,KEY_VK.load(Relaxed))==0{
        // taken by another program: the picker still opens from the settings page, and a new key can be chosen there
        KEY_MODS.store(0,Relaxed);
    }
    hook();
}
unsafe fn save(file:Option<std::path::PathBuf>,text:&str)->bool{
    let Some(f)=file else{return false};
    let _=std::fs::create_dir_all(f.parent().unwrap_or(&f));
    std::fs::write(f,text).is_ok()
}
pub unsafe fn toggle_auto(bar:HWND)->bool{
    let on=!auto_on();
    if !save(auto_file(),if on{"1"}else{"0"}){return false}
    AUTO.store(on,Relaxed);
    let _=bar;
    hook();
    true
}
/// The low level mouse hook runs only while the picker is set to open on a click. It does nothing but post a message.
unsafe fn hook(){
    let want=AUTO.load(Relaxed);
    let have=HOOK.load(Relaxed);
    if want && have==0{
        let h=SetWindowsHookExW(WH_MOUSE_LL,Some(mouse),std::ptr::null_mut(),0);
        HOOK.store(h as isize as i32,Relaxed);
        // an HHOOK is pointer sized: keep it whole
        HOOK_FULL.store(h as isize,std::sync::atomic::Ordering::Relaxed);
    }else if !want && have!=0{
        UnhookWindowsHookEx(HOOK_FULL.swap(0,Relaxed) as _);
        HOOK.store(0,Relaxed);
    }
}
static HOOK_FULL:std::sync::atomic::AtomicIsize=std::sync::atomic::AtomicIsize::new(0);
unsafe extern "system" fn mouse(code:i32,wp:usize,lp:isize)->isize{
    if code==HC_ACTION as i32 && wp==WM_LBUTTONUP as usize && lp!=0{
        let m=&*(lp as *const MSLLHOOKSTRUCT);
        CLICK_X.store(m.pt.x,Relaxed);CLICK_Y.store(m.pt.y,Relaxed);
        let bar=crate::BAR.load(Relaxed) as HWND;
        if !bar.is_null(){PostMessageW(bar,CLICKED,0,0);}
    }
    CallNextHookEx(std::ptr::null_mut(),code,wp,lp)
}
/// Bar thread: a click happened. Wait a moment so the field has taken its focus, then look.
pub unsafe fn clicked(bar:HWND){if auto_on(){SetTimer(bar,CLICK_TIMER,170,None);}}
pub unsafe fn click_settled(bar:HWND){
    KillTimer(bar,CLICK_TIMER);
    if !auto_on()||OPEN.load(Relaxed){return}
    let at=POINT{x:CLICK_X.load(Relaxed),y:CLICK_Y.load(Relaxed)};
    let under=WindowFromPoint(at);
    let mut pid=0;
    if under.is_null()||{GetWindowThreadProcessId(under,&mut pid);pid==std::process::id()}{return}
    start(Some(at));
}
/// The shortcut itself, or the settings page: a visible, active text field is needed only for the first.
pub unsafe fn hotkey(){
    if OPEN.load(Relaxed){close();return}
    start(None);
}
/// Bar thread: the picker asks for another shortcut.
pub unsafe fn rekey(bar:HWND,mods:u32,vk:u32){
    if !valid_key(mods,vk){say("This shortcut is not allowed. Use Ctrl, Alt or Win, or a function key.");return}
    let (om,ov)=(KEY_MODS.load(Relaxed),KEY_VK.load(Relaxed));
    UnregisterHotKey(bar,HOTKEY);
    if RegisterHotKey(bar,HOTKEY,mods|0x4000,vk)==0{
        if om!=0{RegisterHotKey(bar,HOTKEY,om|0x4000,ov);}
        say("Another program uses this shortcut. The old one stays.");
        return
    }
    if !save(key_file(),&format!("{mods} {vk}")){say("The shortcut works now but could not be saved.")}
    KEY_MODS.store(mods,Relaxed);KEY_VK.store(vk,Relaxed);
    say(&format!("Emoji shortcut: {}",key_label(mods,vk)));
}
pub unsafe fn unregister(bar:HWND){UnregisterHotKey(bar,HOTKEY);if HOOK_FULL.load(Relaxed)!=0{UnhookWindowsHookEx(HOOK_FULL.swap(0,Relaxed) as _);}}
unsafe fn say(t:&str){crate::settings::say(t)}

fn close(){
    unsafe{
        let w=FindWindowW(winrust_common::wide("WinRustEmojiGif").as_ptr(),std::ptr::null());
        if !w.is_null(){PostMessageW(w,WM_CLOSE,0,0);}
    }
}
/// The settings page: no text field needed, the emoji goes to the clipboard.
pub fn show(){start_with(None,false)}
unsafe fn start(click:Option<POINT>){start_with(click,true)}
fn start_with(click:Option<POINT>,need_field:bool){
    if OPEN.swap(true,AcqRel){return}
    let click=click.map(|p|(p.x,p.y));
    // Another program's text field is the target only if it is in front right now.
    let source=unsafe{GetForegroundWindow()} as isize;
    if std::thread::Builder::new().name("emoji-gif".into()).spawn(move||{
        struct Guard;
        impl Drop for Guard{fn drop(&mut self){OPEN.store(false,Release)}}
        let _guard=Guard;
        let focus=unsafe{find_field(source as HWND,click)};
        if need_field&&focus.is_none(){return}
        let target=focus.map(|f|Target{window:source,anchor:f});
        let app=Editor{target,capture:false};
        run(Box::new(app),Options{class:"WinRustEmojiGif",size:(452.0,430.0),icon:0,place_file:None});
    }).is_err(){OPEN.store(false,Release)}
}

#[derive(Clone,Copy)]
struct Target{window:isize,anchor:(i32,i32)}

/// Where the caret is, if the window in front has a text field that takes typing. A password field never counts.
unsafe fn find_field(fg:HWND,click:Option<(i32,i32)>)->Option<(i32,i32)>{
    if fg.is_null(){return None}
    let mut pid=0;
    let tid=GetWindowThreadProcessId(fg,&mut pid);
    if pid==std::process::id(){return None}
    let mut info:GUITHREADINFO=std::mem::zeroed();
    info.cbSize=size_of::<GUITHREADINFO>() as u32;
    if GetGUIThreadInfo(tid,&mut info)!=0 && !info.hwndCaret.is_null() && !info.hwndFocus.is_null(){
        let style=GetWindowLongW(info.hwndFocus,GWL_STYLE) as u32;
        let mut name=[0u16;32];
        let n=GetClassNameW(info.hwndFocus,name.as_mut_ptr(),32).max(0) as usize;
        let edit=String::from_utf16_lossy(&name[..n]).to_ascii_lowercase();
        // ES_PASSWORD 0x20 and ES_READONLY 0x800 on the classic edit controls
        if edit.contains("edit")&&style&(0x20|0x800)!=0{return None}
        let mut p=POINT{x:info.rcCaret.left,y:info.rcCaret.bottom};
        ClientToScreen(info.hwndCaret,&mut p);
        return Some((p.x,p.y+4));
    }
    uia_field(click)
}
/// Browsers and modern apps draw their own fields. Windows' accessibility tree knows the focused one.
unsafe fn uia_field(click:Option<(i32,i32)>)->Option<(i32,i32)>{
    let _=CoInitializeEx(None,COINIT_APARTMENTTHREADED);
    let ua:IUIAutomation=CoCreateInstance(&CUIAutomation,None,CLSCTX_INPROC_SERVER).ok()?;
    let e=ua.GetFocusedElement().ok()?;
    if e.CurrentIsPassword().ok()?.as_bool(){return None}
    let kind=e.CurrentControlType().ok()?.0;
    // 50004 Edit, 50003 ComboBox, 50030 Document (a page is one too: it needs a writable value)
    let writable=|strict:bool|->bool{
        match e.GetCurrentPattern(windows::Win32::UI::Accessibility::UIA_ValuePatternId).and_then(|p|p.cast::<IUIAutomationValuePattern>()){
            Ok(v)=>v.CurrentIsReadOnly().is_ok_and(|r|!r.as_bool()),
            Err(_)=>!strict,
        }
    };
    let ok=match kind{50004=>writable(false),50003=>writable(true),50030=>writable(true),_=>false};
    if !ok{return None}
    let r:WRect=e.CurrentBoundingRectangle().ok()?;
    if r.right<=r.left||r.bottom<=r.top{return None}
    // an opening by click needs the click to be in that field
    if let Some((x,y))=click{if x<r.left||x>=r.right||y<r.top||y>=r.bottom{return None}}
    Some((click.map_or(r.left,|c|c.0.max(r.left)),r.bottom+4))
}

unsafe fn type_text(s:&str)->bool{
    let mut v:Vec<INPUT>=Vec::new();
    for u in s.encode_utf16(){
        for up in [false,true]{
            let mut i:INPUT=std::mem::zeroed();
            i.r#type=INPUT_KEYBOARD;
            i.Anonymous.ki=KEYBDINPUT{wVk:0,wScan:u,dwFlags:KEYEVENTF_UNICODE|if up{KEYEVENTF_KEYUP}else{0},time:0,dwExtraInfo:0};
            v.push(i);
        }
    }
    SendInput(v.len() as u32,v.as_ptr(),size_of::<INPUT>() as i32)==v.len() as u32
}

struct Editor{target:Option<Target>,capture:bool}
fn mods_down()->u32{
    let down=|vk:i32|unsafe{GetAsyncKeyState(vk)}<0;
    (down(0x11) as u32)*MOD_CONTROL|(down(0x12) as u32)*MOD_ALT|(down(0x10) as u32)*MOD_SHIFT|((down(0x5b)||down(0x5c)) as u32)*MOD_WIN
}
/// The first key pressed that makes a shortcut.
fn captured()->Option<(u32,u32)>{
    let m=mods_down();
    (0x08u32..=0xfe).filter(|&vk|!is_modifier(vk)&&!(1..=6).contains(&vk)&&unsafe{GetAsyncKeyState(vk as i32)}<0)
        .find_map(|vk|valid_key(m,vk).then_some((m,vk)))
}
impl Editor{
    fn insert(&mut self,text:&str,cx:&mut Cx){
        let typed=self.target.is_some_and(|t|unsafe{
            // Only into the window that was in front when the picker opened.
            GetForegroundWindow() as isize==t.window&&type_text(text)});
        if typed{cx.close_window();return}
        let bar=crate::BAR.load(Relaxed) as isize;
        if unsafe{crate::hist::set_text(bar as _,text)}{
            cx.toast(if self.target.is_some(){"That text field is not active any more. Copied: paste with Ctrl+V."}else{"Copied. Paste with Ctrl+V."},None);
        }else{cx.toast("Clipboard busy. Try again.",None)}
    }
}
impl App for Editor{
    fn title(&self)->String{"Emoji".into()}
    fn popup(&self)->bool{true}
    fn no_activate(&self)->bool{true}
    fn anchor(&self)->Option<(i32,i32)>{self.target.map(|t|t.anchor)}
    fn min_size(&self)->(f32,f32){(452.0,430.0)}
    fn fixed_size(&self)->Option<(f32,f32)>{Some((452.0,430.0))}
    fn start(&mut self,_:isize){}
    fn draw(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>){
        let (w,h)=f.size;
        c.fill(Rect::new(0.0,0.0,w,h),12.0,ex::WIN);
        c.ring(Rect::new(0.0,0.0,w,h),12.0,1.0,ex::ink(0.12));
        let (cols,pad)=(9usize,12.0);
        let cell=(w-2.0*pad)/cols as f32;
        for (i,item) in ICONS.iter().enumerate(){
            let r=Rect::new(pad+(i%cols) as f32*cell,pad+(i/cols) as f32*cell,cell-4.0,cell-4.0);
            let hot=f.focusable(100+i as Id,r);
            f.hand();
            c.fill(r,8.0,ex::ink(0.04+0.10*hot.hover));
            c.text_fit(item,r,Font::new(24.0,400),ex::T1,Align::Center);
        }
        let y=h-86.0;
        let label=if self.capture{"Press the new shortcut… (Esc cancels)".to_owned()}else{format!("Shortcut  {}",shortcut())};
        c.text_fit(&label,Rect::new(pad+4.0,y,w-190.0,32.0),ex::SMALL,ex::T2,Align::Start);
        button(c,f,81,Rect::new(w-170.0,y,158.0,32.0),if self.capture{"Cancel"}else{"Change shortcut"},Kind::Quiet);
        let auto=if auto_on(){"Opens when you click a text field: on"}else{"Opens when you click a text field: off"};
        c.text_fit(auto,Rect::new(pad+4.0,y+38.0,w-190.0,32.0),ex::SMALL,ex::T2,Align::Start);
        button(c,f,82,Rect::new(w-170.0,y+38.0,76.0,32.0),if auto_on(){"Turn off"}else{"Turn on"},Kind::Quiet);
        button(c,f,80,Rect::new(w-88.0,y+38.0,76.0,32.0),"GIF…",Kind::Quiet);
    }
    fn click(&mut self,id:Id,b:Button,_:f32,_:f32,cx:&mut Cx){
        if b!=Button::Left{return}
        match id{
            80=>{
                // Its own window: this one never takes the keyboard.
                std::thread::spawn(||{
                    if let Choice::Open(paths)=browse::open("Copy GIF","GIF images",&["gif"]){
                        if let [p]=paths.as_slice(){
                            let ok=p.extension().is_some_and(|x|x.eq_ignore_ascii_case("gif"))&&gif_header(p);
                            if ok{unsafe{crate::hist::gif(crate::BAR.load(Relaxed) as _,p)};}
                        }
                    }
                });
                cx.close_window();
            }
            81=>{self.capture=!self.capture;if self.capture{cx.wake_in(30)}cx.invalidate()}
            82=>{
                let bar=crate::BAR.load(Relaxed) as HWND;
                if !unsafe{toggle_auto(bar)}{cx.toast("Could not save the setting.",None)}
                cx.invalidate();
            }
            100..=171=>self.insert(ICONS[(id-100) as usize],cx),
            _=>{}
        }
    }
    fn wake(&mut self,cx:&mut Cx){
        // Keys are read, not received: the window never has the focus.
        if self.capture{
            if unsafe{GetAsyncKeyState(0x1b)}<0{self.capture=false;cx.invalidate();return}
            if let Some((m,v))=captured(){
                self.capture=false;
                let bar=crate::BAR.load(Relaxed) as HWND;
                unsafe{PostMessageW(bar,REKEY,m as usize,v as isize)};
                cx.invalidate();
                return
            }
            cx.wake_in(30);
        }
    }
    fn key(&mut self,vk:u32,_:Mods,cx:&mut Cx)->bool{if vk==0x1b{cx.close_window();true}else{false}}
}
fn gif_header(path:&std::path::Path)->bool{
    use std::io::Read;
    let mut bytes=[0;6];
    path.is_file()&&std::fs::File::open(path).and_then(|mut f|f.read_exact(&mut bytes)).is_ok()&&(&bytes==b"GIF87a"||&bytes==b"GIF89a")
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn shortcuts_need_a_safe_modifier(){
        assert_eq!(parse_key("3 190"),Some((3,190)));
        assert_eq!(parse_key("0 113"),Some((0,113)),"a function key may stand alone");
        for bad in ["0 65","4 65","3 17","3 1","16 65","x","3","3 999"]{assert_eq!(parse_key(bad),None,"{bad}")}
    }
    #[test]fn labels_are_readable(){
        assert_eq!(key_label(MOD_CONTROL|MOD_ALT,0xbe),"Ctrl+Alt+.");
        assert_eq!(key_label(MOD_WIN|MOD_SHIFT,0x45),"Shift+Win+E");
        assert_eq!(key_label(0,0x7b),"F12");
    }
    #[test]fn the_grid_fills_whole_rows(){assert_eq!(ICONS.len()%9,0);assert!(ICONS.iter().all(|e|!e.is_empty()))}
    #[test]fn gif_headers_are_checked(){
        let p=std::env::temp_dir().join(format!("wr-gif-{}.gif",std::process::id()));
        std::fs::write(&p,b"GIF89a....").unwrap();assert!(gif_header(&p));
        std::fs::write(&p,b"PNG123").unwrap();assert!(!gif_header(&p));
        let _=std::fs::remove_file(&p);
    }
}
