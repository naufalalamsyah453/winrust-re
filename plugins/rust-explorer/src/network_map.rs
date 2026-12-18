//! Map an explicitly entered SMB share without the Explorer mapping wizard.
//! Use the current Windows logon credentials by default; WinRust never
//! stores passwords. The user may explicitly open the compatibility wizard
//! for providers that require an interactive sign-in.
use std::{ptr::{null,null_mut},sync::{Arc,Mutex},collections::HashSet};
use winrust_common::wide;
use winrust_ui::{
    anim::now_ms, core::App, frame::{Button,Cx,Frame,Id,Mods},
    gfx::{Align,Canvas,Font,Rect},
    widgets::{button::{button,Kind},field,field_model::{Ev,TextField},look},
    window::{Options,run as run_window},
};
use windows_sys::Win32::{
    NetworkManagement::WNet::{WNetAddConnection2W,WNetOpenEnumW,WNetEnumResourceW,WNetCloseEnum,NETRESOURCEW,RESOURCETYPE_DISK,RESOURCE_CONNECTED,RESOURCE_REMEMBERED,RESOURCE_GLOBALNET,RESOURCEUSAGE_CONTAINER,CONNECT_TEMPORARY,CONNECT_UPDATE_PROFILE},
    Storage::FileSystem::GetLogicalDrives,
};
use crate::fm::live::{MSG_PLACES,MSG_SAY,post_boxed};

const INPUT:Id=10;
const LETTER:Id=11;
const REMEMBER:Id=12;
const CONNECT:Id=13;
const CLOSE:Id=14;
const ADVANCED:Id=15;
const DONE:u32=0x8000+79;
const DISCOVER:Id=16;
const PREV:Id=17;
const NEXT:Id=18;
const SHARE:Id=30;
const DISCOVER_DONE:u32=0x8000+80;
const PAGE:usize=4;


/// Accept only an explicit server and share, not device paths, URLs,
/// ambiguous components or commands. A trailing backslash is harmless.
fn share_name(value:&str)->Option<String>{
    let value=value.trim();
    if value.contains('\0') || !value.starts_with(r"\\"){return None}
    let name=value.strip_prefix(r"\\")?.trim_end_matches('\\');
    let parts:Vec<_>=name.split('\\').collect();
    if parts.len()!=2{return None}
    let valid=|s:&str|!s.is_empty() && s!="." && s!=".." && !s.ends_with(['.',' '])
        && !s.chars().any(|c|c.is_control()||matches!(c,'/'|':'|'*'|'?'|'"'|'<'|'>'|'|'));
    if !valid(parts[0])||!valid(parts[1]){return None}
    Some(format!(r"\\{}\{}",parts[0],parts[1]))
}

fn free_letters(mask:u32)->Vec<char>{
    // A–C are not offered. Remembered disconnected mappings can still be
    // rejected by WNet itself; never disconnect or replace them automatically.
    (3..26).rev().filter(|&i|mask&(1u32<<i)==0).map(|i|(b'A'+i as u8) as char).collect()
}

fn connect(letter:char,share:&str,remember:bool)->Result<(),String>{
    if !letter.is_ascii_uppercase() || letter<'D' || share_name(share).as_deref()!=Some(share){
        return Err("Invalid drive letter or share path.".into())
    }
    let mask=unsafe{GetLogicalDrives()};
    let slot=letter as u32-'A' as u32;
    if mask==0 || mask&(1u32<<slot)!=0{return Err("That drive letter is unavailable. Select another letter.".into())}
    let mut local=wide(&format!("{letter}:"));
    let mut remote=wide(share);
    let mut rn:NETRESOURCEW=unsafe{std::mem::zeroed()};
    rn.dwType=RESOURCETYPE_DISK;
    rn.lpLocalName=local.as_mut_ptr();
    rn.lpRemoteName=remote.as_mut_ptr();
    let flags=if remember{CONNECT_UPDATE_PROFILE}else{CONNECT_TEMPORARY};
    let code=unsafe{WNetAddConnection2W(&rn,null(),null(),flags)};
    if code==0{return Ok(())}
    let error=std::io::Error::from_raw_os_error(code as i32);
    Err(format!("Could not connect ({code}): {error}"))
}


// The provider owns the strings inside the enumeration buffer. Bound every
// read by that buffer, including the terminating UTF-16 zero.
fn enum_string(ptr:*const u16,buf:&[usize])->Option<String>{
    if ptr.is_null(){return None}
    let start=buf.as_ptr() as usize;let end=start.checked_add(std::mem::size_of_val(buf))?;
    let addr=ptr as usize;
    if addr<start||addr>=end||addr%2!=0{return None}
    let words=unsafe{std::slice::from_raw_parts(ptr,(end-addr)/2)};
    let n=words.iter().position(|&v|v==0)?;
    Some(String::from_utf16_lossy(&words[..n]))
}
#[derive(Default)]
struct Discovery{shares:Vec<String>,partial:bool,visited:HashSet<String>,calls:usize}
struct EnumHandle(windows_sys::Win32::Foundation::HANDLE);
impl Drop for EnumHandle{fn drop(&mut self){unsafe{WNetCloseEnum(self.0);}}}

fn enumerate(scope:u32,parent:*const NETRESOURCEW,depth:usize,out:&mut Discovery){
    const LIMIT:usize=128;
    if depth>5||out.calls>=LIMIT||out.shares.len()>=256{out.partial=true;return}
    out.calls+=1;
    let mut raw=null_mut();
    let code=unsafe{WNetOpenEnumW(scope,RESOURCETYPE_DISK,0,parent,&mut raw)};
    if code!=0{out.partial=true;return}
    let handle=EnumHandle(raw);
    let word=size_of::<usize>();
    let mut buf=vec![0usize;65536/word];
    loop{
        if out.calls>=LIMIT||out.shares.len()>=256{out.partial=true;return}
        out.calls+=1;
        let mut bytes=(buf.len()*word) as u32;let mut count=u32::MAX;
        let code=unsafe{WNetEnumResourceW(handle.0,&mut count,buf.as_mut_ptr().cast(),&mut bytes)};
        if code==259{return} // ERROR_NO_MORE_ITEMS
        if code==234{ // ERROR_MORE_DATA
            if bytes as usize<=buf.len()*word||bytes>1024*1024{out.partial=true;return}
            buf.resize((bytes as usize).div_ceil(word),0);continue
        }
        if code!=0||count==0||count as usize>buf.len()*word/size_of::<NETRESOURCEW>(){out.partial=true;return}
        for i in 0..count as usize{
            let item=unsafe{&*buf.as_ptr().cast::<NETRESOURCEW>().add(i)};
            let remote=enum_string(item.lpRemoteName,&buf);
            if let Some(share)=remote.as_deref().and_then(share_name){
                if !out.shares.iter().any(|s|s.eq_ignore_ascii_case(&share)){out.shares.push(share);}
            }
            if scope==RESOURCE_GLOBALNET&&item.dwUsage&RESOURCEUSAGE_CONTAINER!=0{
                let provider=enum_string(item.lpProvider,&buf).unwrap_or_default();
                let comment=enum_string(item.lpComment,&buf).unwrap_or_default();
                let key=format!("{provider}|{}|{comment}|{}",remote.as_deref().unwrap_or(""),item.dwDisplayType).to_lowercase();
                // Provider container strings must point inside our live buffer.
                let valid=[item.lpLocalName,item.lpRemoteName,item.lpComment,item.lpProvider].iter()
                    .all(|&p|p.is_null()||enum_string(p,&buf).is_some());
                if valid&&out.visited.insert(key){enumerate(scope,item,depth+1,out);}
            }
            if out.shares.len()>=256{out.partial=true;return}
        }
    }
}
fn discover()->Discovery{
    let mut out=Discovery::default();
    for scope in [RESOURCE_CONNECTED,RESOURCE_REMEMBERED,RESOURCE_GLOBALNET]{enumerate(scope,null(),0,&mut out);}
    out.shares.sort_by_key(|s|s.to_lowercase());out
}

pub(crate) fn show(owner:isize){
    let mask=unsafe{GetLogicalDrives()};
    let letters=if mask==0{Vec::new()}else{free_letters(mask)};
    let wizard=std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let _=run_window(Box::new(MapDialog{owner,hwnd:0,letters,index:0,path:TextField::default(),remember:false,busy:false,error:String::new(),wizard:wizard.clone(),discovery:None,shares:Vec::new(),page:0,discovery_status:String::new()}),Options{class:"WinRustMapNetworkDrive",size:(540.0,510.0),icon:0,place_file:None});
    if wizard.load(std::sync::atomic::Ordering::Relaxed){
        crate::files::map_drive_dialog(owner as _);
        winrust_ui::window::post(owner,MSG_PLACES,0,0);
    }
}

struct MapDialog{
    owner:isize,hwnd:isize,letters:Vec<char>,index:usize,path:TextField,remember:bool,busy:bool,error:String,
    wizard:std::sync::Arc<std::sync::atomic::AtomicBool>,
    discovery:Option<Arc<Mutex<Option<Discovery>>>>,shares:Vec<String>,page:usize,discovery_status:String,
}
impl MapDialog{
    fn start_discovery(&mut self,cx:&mut Cx){
        if self.discovery.is_some()||self.busy{return}
        let result=Arc::new(Mutex::new(None));let worker=result.clone();let hwnd=self.hwnd;
        self.discovery=Some(result);self.discovery_status="Searching Windows network providers…".into();
        if std::thread::Builder::new().name("network-discovery".into()).spawn(move||{
            let value=discover();
            if let Ok(mut v)=worker.lock(){*v=Some(value);}
            winrust_ui::window::post(hwnd,DISCOVER_DONE,0,0);
        }).is_err(){self.discovery=None;self.discovery_status="Could not start discovery.".into();}
        cx.invalidate();
    }
    fn submit(&mut self,cx:&mut Cx){
        if self.busy{return}
        let Some(letter)=self.letters.get(self.index).copied()else{self.error="No available drive letter.".into();cx.invalidate();return};
        let Some(share)=share_name(&self.path.text)else{self.error=r"Enter a share in the form \\server\share.".into();cx.invalidate();return};
        self.busy=true;self.error.clear();cx.invalidate();
        let(owner,hwnd,remember)=(self.owner,self.hwnd,self.remember);
        if std::thread::Builder::new().name("network-map-connect".into()).spawn(move||{
            let result=connect(letter,&share,remember);
            if result.is_ok(){
                winrust_ui::window::post(owner,MSG_PLACES,0,0);
                post_boxed(owner,MSG_SAY,format!("Connected {letter}: to {share}."));
            }
            post_boxed(hwnd,DONE,result);
        }).is_err(){self.busy=false;self.error="Could not start the network operation.".into();cx.invalidate();}
    }
}
impl App for MapDialog{
    fn title(&self)->String{"Map network drive".into()}
    fn popup(&self)->bool{true}
    fn caption_height(&self)->f32{0.0}
    fn min_size(&self)->(f32,f32){(500.0,510.0)}
    fn start(&mut self,h:isize){self.hwnd=h;}
    fn close(&mut self,_:&mut Cx)->bool{!self.busy}
    fn draw(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>){
        let(w,h)=f.size;
        c.fill(Rect::new(0.0,0.0,w,h),0.0,look::WELL);
        c.text_fit("Map network drive",Rect::new(20.0,14.0,w-40.0,36.0),Font::new(23.0,600),look::T1,Align::Start);
        c.text_fit("Drive letter",Rect::new(20.0,62.0,118.0,30.0),look::BODY,look::T1,Align::Start);
        let chosen=self.letters.get(self.index).map_or("Unavailable".into(),|v|format!("{v}:  · Change"));
        if self.busy{c.text_fit(&chosen,Rect::new(140.0,62.0,150.0,30.0),look::BODY,look::T2,Align::Start);}
        else{button(c,f,LETTER,Rect::new(140.0,62.0,150.0,30.0),&chosen,Kind::Quiet);}
        c.text_fit("Network share",Rect::new(20.0,103.0,118.0,34.0),look::BODY,look::T1,Align::Start);
        if self.busy{c.text_fit(&self.path.text,Rect::new(140.0,103.0,w-160.0,34.0),look::BODY,look::T2,Align::Start);}
        else{field::field(c,f,INPUT,Rect::new(140.0,103.0,w-160.0,34.0),&mut self.path,r"\\server\share");}
        if !self.busy{button(c,f,REMEMBER,Rect::new(20.0,150.0,w-40.0,30.0),if self.remember{"☑ Reconnect at sign-in"}else{"☐ Reconnect at sign-in"},Kind::Quiet);}
        c.text_fit(if self.busy{"Connecting using the current Windows credentials…"}else{"Uses your current Windows credentials. No password is stored by WinRust."},Rect::new(20.0,186.0,w-40.0,25.0),look::BODY,look::T2,Align::Start);
        if !self.error.is_empty(){c.text_fit(&self.error,Rect::new(20.0,214.0,w-40.0,35.0),look::BODY,look::T1,Align::Start);}
        c.text_fit("Available network shares",Rect::new(20.0,254.0,w-170.0,28.0),look::BODY,look::T1,Align::Start);
        if !self.busy&&self.discovery.is_none(){button(c,f,DISCOVER,Rect::new(w-142.0,252.0,122.0,30.0),"Discover",Kind::Quiet);}
        c.text_fit(&self.discovery_status,Rect::new(20.0,284.0,w-40.0,22.0),look::BODY,look::T2,Align::Start);
        for(i,share)in self.shares.iter().skip(self.page*PAGE).take(PAGE).enumerate(){
            let rect=Rect::new(20.0,310.0+i as f32*28.0,w-40.0,27.0);
            if self.busy{c.text_fit(share,rect,look::BODY,look::T2,Align::Start);}
            else{button(c,f,SHARE+i as Id,rect,share,Kind::Quiet);}
        }
        if self.shares.len()>PAGE&&!self.busy{
            button(c,f,PREV,Rect::new(20.0,424.0,78.0,27.0),"Previous",Kind::Quiet);
            button(c,f,NEXT,Rect::new(w-98.0,424.0,78.0,27.0),"Next",Kind::Quiet);
            c.text_fit(&format!("{} / {}",self.page+1,self.shares.len().div_ceil(PAGE)),Rect::new(100.0,424.0,w-200.0,27.0),look::BODY,look::T2,Align::Center);
        }
        if !self.busy{
            button(c,f,ADVANCED,Rect::new(20.0,h-48.0,180.0,32.0),"Windows wizard…",Kind::Quiet);
            button(c,f,CLOSE,Rect::new(w-214.0,h-48.0,90.0,32.0),"Cancel",Kind::Quiet);
            button(c,f,CONNECT,Rect::new(w-114.0,h-48.0,94.0,32.0),"Connect",Kind::Accent);
        }
    }
    fn click(&mut self,id:Id,_:Button,_:f32,_:f32,cx:&mut Cx){
        if self.busy{return}
        match id{
            DISCOVER=>self.start_discovery(cx),
            PREV=>self.page=self.page.saturating_sub(1),
            NEXT=>self.page=(self.page+1).min(self.shares.len().div_ceil(PAGE).max(1)-1),
            id if id>=SHARE&&id<SHARE+PAGE as Id=>{if let Some(share)=self.shares.get(self.page*PAGE+(id-SHARE)as usize){self.path.set_text(share);}},
            LETTER=>{if !self.letters.is_empty(){self.index=(self.index+1)%self.letters.len();}},
            REMEMBER=>self.remember=!self.remember,
            CONNECT=>self.submit(cx),
            CLOSE=>cx.close_window(),
            ADVANCED=>{self.wizard.store(true,std::sync::atomic::Ordering::Relaxed);cx.close_window();},
            _=>{},
        }
        cx.invalidate();
    }
    fn down(&mut self,id:Id,_:Button,x:f32,_:f32,cx:&mut Cx){if id==INPUT&&!self.busy{self.path.mouse_down(x,cx.mods.shift,now_ms());}}
    fn key(&mut self,vk:u32,mods:Mods,cx:&mut Cx)->bool{
        if self.busy{return true}
        if vk==0x1b{cx.close_window();return true}
        if cx.focus==Some(INPUT){
            let ev=field::key(&mut self.path,cx,vk,mods,now_ms());
            if ev==Ev::Enter{self.submit(cx);}
            cx.invalidate();return ev.used();
        }
        false
    }
    fn text(&mut self,s:&str,cx:&mut Cx){if !self.busy&&cx.focus==Some(INPUT){field::text(&mut self.path,s,now_ms());cx.invalidate();}}
    fn message(&mut self,msg:u32,wp:usize,_:isize,cx:&mut Cx){
        if msg==DISCOVER_DONE{
            let result=self.discovery.as_ref().and_then(|r|r.lock().ok()?.take());
            if let Some(result)=result{
                self.discovery=None;self.page=0;self.shares=result.shares;
                self.discovery_status=if self.shares.is_empty(){if result.partial{"No shares found; provider results may be incomplete.".into()}else{"No shares found. Enter a UNC path manually.".into()}}
                    else{format!("{} share(s) found{}",self.shares.len(),if result.partial{" · provider results may be incomplete"}else{""})};
                cx.invalidate();
            }
        }
        if msg==DONE{
            let result=unsafe{*Box::from_raw(wp as *mut Result<(),String>)};
            self.busy=false;
            match result{Ok(())=>cx.close_window(),Err(error)=>{self.error=error;cx.invalidate();}}
        }
    }
}

#[cfg(test)]mod tests{
    use super::*;
    #[test]fn validates_explicit_share(){
        assert_eq!(share_name(r"\\server\my share\"),Some(r"\\server\my share".into()));
        for bad in ["",r"C:\share",r"\\server",r"\\?\C:",r"\\.\pipe",r"\\server\..\x",r"\\server\share\sub",r"\\server\sh*re","\\\\server\\share\0"]{assert_eq!(share_name(bad),None,"{bad:?}");}
    }
    #[test]fn free_letters_are_ordered_and_never_replace(){
        let letters=free_letters((1<<25)|(1<<20));
        assert_eq!(letters[0],'Y');assert!(!letters.contains(&'Z')&&!letters.contains(&'U')&&!letters.contains(&'C'));
        assert!(free_letters((1<<26)-1).is_empty());
    }
}

#[cfg(test)]
#[test]
fn enumeration_strings_are_bounded(){
    let mut buffer=vec![0usize;8];
    let ptr=buffer.as_mut_ptr().cast::<u16>();
    unsafe{ptr.write(65);ptr.add(1).write(0);}
    assert_eq!(enum_string(ptr,&buffer),Some("A".into()));
    assert_eq!(enum_string(null(),&buffer),None);
    assert_eq!(enum_string((buffer.as_ptr() as usize+1) as *const u16,&buffer),None);
    let last=unsafe{ptr.add(size_of::<usize>()*buffer.len()/2-1)};
    unsafe{last.write(65);}
    assert_eq!(enum_string(last,&buffer),None);
}
