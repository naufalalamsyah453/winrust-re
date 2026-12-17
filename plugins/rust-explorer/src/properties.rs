//! WinRust filesystem Properties: no Explorer property sheet or shell UI.
use std::{path::{Path, PathBuf}, os::windows::{fs::MetadataExt, io::AsRawHandle}};
use winrust_common::{reg, wide_os};
use winrust_ui::{core::App, frame::{Button,Cx,Frame,Id,Mods}, gfx::{Align,Canvas,Font,Rect}, widgets::{button::{button,Kind},caption::window_buttons,look}, window::{Options,run as run_window,quit}};
type Rows = Vec<(String,String)>;
const TABS: [&str;5] = ["General","Details","Security","Sharing","Previous versions"];
const TAB: Id = 30;
const CLOSE: Id = 10;
const COPY: Id = 11;
const PREV: Id = 12;
const NEXT: Id = 13;
const CALC: Id = 14;
const READONLY: Id = 15;
const HIDDEN: Id = 16;
const REFRESH: Id = 17;
const SCAN: u32 = 0x8000 + 53;
const PAGE: usize = 10;
fn row(k: &str, v: impl Into<String>) -> (String,String) {(k.into(),v.into())}
fn bytes(n: u64) -> String {format!("{} ({} bytes)",crate::size_text(n),n)}
fn label(p: &Path)->String {p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned()}
fn date(t:u64)->String {if t==0 {"Unavailable".into()} else {crate::date_text(t)}}

fn allocated(p:&Path)->Option<u64>{
    use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandleEx,FileStandardInfo,FILE_STANDARD_INFO};
    let f=std::fs::File::open(p).ok()?;
    let mut i:FILE_STANDARD_INFO=unsafe{std::mem::zeroed()};
    (unsafe{GetFileInformationByHandleEx(f.as_raw_handle(),FileStandardInfo,(&mut i as *mut FILE_STANDARD_INFO).cast(),size_of::<FILE_STANDARD_INFO>() as u32)}!=0).then_some(i.AllocationSize.max(0) as u64)
}
#[derive(Default)]
struct Scan {files:u64,dirs:u64,bytes:u64,allocated:u64,unknown:u64,skipped:u64}
fn scan(root:PathBuf)->Scan{
    let mut s=Scan::default();let mut dirs=vec![root];
    while let Some(p)=dirs.pop(){
        let Ok(rd)=std::fs::read_dir(p) else {s.skipped+=1;continue};
        for e in rd{
            let Ok(e)=e else{s.skipped+=1;continue};
            let Ok(m)=std::fs::symlink_metadata(e.path()) else{s.skipped+=1;continue};
            if m.file_attributes()&0x400!=0{s.skipped+=1;continue}
            if m.is_dir(){s.dirs+=1;dirs.push(e.path())}
            else{s.files+=1;s.bytes=s.bytes.saturating_add(m.len());if let Some(n)=allocated(&e.path()){s.allocated=s.allocated.saturating_add(n)}else{s.unknown+=1}}
        }
    }s
}
fn attrs(a:u32)->String{
    [(1,"Read-only"),(2,"Hidden"),(4,"System"),(32,"Archive"),(0x200,"Sparse"),(0x400,"Reparse point"),(0x800,"Compressed"),(0x1000,"Offline"),(0x4000,"Encrypted")].iter().filter(|(b,_)|a&b!=0).map(|(_,n)|*n).collect::<Vec<_>>().join(", ")
}
fn version(p:&Path)->Rows{
    use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW,GetFileVersionInfoW,VerQueryValueW,VS_FIXEDFILEINFO};
    let mut out=Vec::new();let w=wide_os(p);let mut unused=0;
    unsafe{
        let n=GetFileVersionInfoSizeW(w.as_ptr(),&mut unused);
        if n==0||n>32*1024*1024{return out}
        let mut data=vec![0u8;n as usize];
        if GetFileVersionInfoW(w.as_ptr(),0,n,data.as_mut_ptr().cast())==0{return out}
        let mut ptr=std::ptr::null_mut();let mut len=0;
        let root=winrust_common::wide("\\");
        if VerQueryValueW(data.as_ptr().cast(),root.as_ptr(),&mut ptr,&mut len)!=0&&!ptr.is_null()&&len as usize>=size_of::<VS_FIXEDFILEINFO>(){
            let v=std::ptr::read_unaligned(ptr.cast::<VS_FIXEDFILEINFO>());
            let fmt=|a:u32,b:u32|format!("{}.{}.{}.{}",a>>16,a&65535,b>>16,b&65535);
            out.push(row("File version",fmt(v.dwFileVersionMS,v.dwFileVersionLS)));
            out.push(row("Product version",fmt(v.dwProductVersionMS,v.dwProductVersionLS)));
        }
        let key=winrust_common::wide(r"\VarFileInfo\Translation");
        if VerQueryValueW(data.as_ptr().cast(),key.as_ptr(),&mut ptr,&mut len)!=0&&!ptr.is_null()&&len>=4{
            let lang=std::ptr::read_unaligned(ptr.cast::<u16>());let cp=std::ptr::read_unaligned(ptr.cast::<u16>().add(1));
            for (k,n) in [("FileDescription","Description"),("ProductName","Product"),("CompanyName","Company"),("OriginalFilename","Original filename"),("LegalCopyright","Copyright"),("InternalName","Internal name")]{
                let key=winrust_common::wide(&format!(r"\StringFileInfo\{lang:04x}{cp:04x}\{k}"));
                if VerQueryValueW(data.as_ptr().cast(),key.as_ptr(),&mut ptr,&mut len)!=0&&!ptr.is_null()&&len>0{
                    let v=String::from_utf16_lossy(std::slice::from_raw_parts(ptr.cast::<u16>(),len as usize)).trim_end_matches('\0').to_owned();
                    if !v.is_empty(){out.push(row(n,v))}
                }
            }
        }
    }out
}
fn principal(s:&str)->String{
    match s {"BA"=>"Administrators","BU"=>"Users","SY"=>"SYSTEM","WD"=>"Everyone","AU"=>"Authenticated users","CO"=>"Creator owner","OW"=>"Owner rights","BG"=>"Guests",_=>s}.to_owned()
}
fn security(p:&Path)->Rows{
    use windows_sys::Win32::{Foundation::LocalFree,Security::{OWNER_SECURITY_INFORMATION,GROUP_SECURITY_INFORMATION,DACL_SECURITY_INFORMATION},Security::Authorization::{GetNamedSecurityInfoW,ConvertSecurityDescriptorToStringSecurityDescriptorW,SE_FILE_OBJECT,SDDL_REVISION_1}};
    let mut out=Vec::new();
    let info=OWNER_SECURITY_INFORMATION|GROUP_SECURITY_INFORMATION|DACL_SECURITY_INFORMATION;
    let mut sd=std::ptr::null_mut();
    let w=wide_os(p);
    unsafe{
        let code=GetNamedSecurityInfoW(w.as_ptr(),SE_FILE_OBJECT,info,std::ptr::null_mut(),std::ptr::null_mut(),std::ptr::null_mut(),std::ptr::null_mut(),&mut sd);
        if code!=0{return vec![row("Security descriptor",format!("Unavailable (Windows error {code})"))]}
        let mut text=std::ptr::null_mut();let mut len=0;
        let ok=ConvertSecurityDescriptorToStringSecurityDescriptorW(sd,SDDL_REVISION_1,info,&mut text,&mut len);
        let _=LocalFree(sd.cast());
        if ok==0||text.is_null(){return vec![row("Security descriptor","Unavailable")]}
        let value=String::from_utf16_lossy(std::slice::from_raw_parts(text,len as usize)).trim_end_matches('\0').to_owned();
        let _=LocalFree(text.cast());
        if let Some(o)=value.strip_prefix("O:"){let n=o.split("G:").next().unwrap_or(o).split("D:").next().unwrap_or(o);out.push(row("Owner",principal(n)))}
        if let Some(g)=value.split("G:").nth(1){out.push(row("Primary group",principal(g.split("D:").next().unwrap_or(g))))}
        for ace in value.split('(').skip(1){
            let a=ace.split(')').next().unwrap_or(ace);let f:Vec<_>=a.split(';').collect();
            if f.len()>=6 {
                let mode=match f[0]{"A"=>"Allow","D"=>"Deny",v=>v};
                let rights=match f[2]{"FA"=>"Full control","FR"=>"Read","FW"=>"Write","FX"=>"Execute","GA"=>"Generic all","GR"=>"Generic read","GW"=>"Generic write",v=>v};
                out.push(row(&principal(f[5]),format!("{mode}: {rights} · flags {}",f[1])));
            }
        }
        out.push(row("Raw SDDL",value));
    }out
}
fn sharing(p:&Path)->Rows{
    if !p.is_dir(){return vec![row("Sharing","Files inherit access through their containing share.")]}
    let root=r"HKLM\SYSTEM\CurrentControlSet\Services\LanmanServer\Shares";
    let mut out=Vec::new();
    let target=p.to_string_lossy();
    for (name,ty,b) in reg::values(root){
        if ty!=7{continue}
        let words:Vec<u16>=b.chunks_exact(2).map(|c|u16::from_le_bytes([c[0],c[1]])).collect();
        let v=String::from_utf16_lossy(&words);
        for path in v.split('\0').filter_map(|x|x.strip_prefix("Path=")){
            if path.trim_end_matches('\\').eq_ignore_ascii_case(target.trim_end_matches('\\')){
                out.push(row("Persistent SMB share",format!(r"\\{}\{}",std::env::var("COMPUTERNAME").unwrap_or_default(),name)));
            }
        }
    }
    if out.is_empty(){out.push(row("Persistent SMB shares","No matching explicit share found in the local registry."))}
    out.push(row("Scope","Does not enumerate administrative, temporary or parent shares."));
    out
}

struct Props{path:PathBuf,meta:Option<std::fs::Metadata>,tab:usize,page:usize,scan:Option<Scan>,scanning:bool,details:Rows,security:Rows,sharing:Rows,allocation:Option<u64>}
impl Props{
    fn new(path:PathBuf)->Self{
        let mut p=Self{path,meta:None,tab:0,page:0,scan:None,scanning:false,details:Vec::new(),security:Vec::new(),sharing:Vec::new(),allocation:None};
        p.refresh();p
    }
    fn refresh(&mut self){
        self.meta=std::fs::symlink_metadata(&self.path).ok();
        self.allocation=self.meta.as_ref().filter(|m|m.is_file()&&m.file_attributes()&0x400==0).and_then(|_|allocated(&self.path));
        self.details=if self.meta.as_ref().is_some_and(|m|m.is_file()&&m.file_attributes()&0x400==0){version(&self.path)}else{Vec::new()};self.security=security(&self.path);self.sharing=sharing(&self.path);
    }
    fn rows(&self)->Rows{
        let Some(m)=&self.meta else{return vec![row("Error","File or folder is unavailable.")]};
        let a=m.file_attributes();let dir=m.is_dir();
        match self.tab{
            0=>vec![
                row("Type",if dir{"Folder".into()}else{self.path.extension().map_or("File".into(),|e|format!("{} file",e.to_string_lossy().to_uppercase()))}),
                row("Location",self.path.parent().unwrap_or(&self.path).display().to_string()),
                row("Size",if dir{self.scan.as_ref().map_or(if self.scanning{"Calculating…".into()}else{"Select Calculate size".into()},|s|bytes(s.bytes))}else{bytes(m.len())}),
                row("Size on disk",if dir{self.scan.as_ref().map_or("Not calculated".into(),|s|format!("{}{}",bytes(s.allocated),if s.unknown>0||s.skipped>0{" (partial)"}else{""}))}else{self.allocation.map_or("Unavailable".into(),bytes)}),
                row("Contains",self.scan.as_ref().map_or("—".into(),|s|format!("{} files, {} folders; {} skipped",s.files,s.dirs,s.skipped))),
                row("Created",date(m.creation_time())),row("Modified",date(m.last_write_time())),row("Accessed",date(m.last_access_time())),
                row("Attributes",attrs(a)),row("Attribute flags",format!("0x{a:08X}"))],
            1=>{let mut r=vec![row("Full path",self.path.display().to_string()),row("Name",label(&self.path)),row("Extension",self.path.extension().map_or("—".into(),|s|s.to_string_lossy().into_owned())),row("Logical bytes",if dir{self.scan.as_ref().map_or("Not calculated".into(),|s|s.bytes.to_string())}else{m.len().to_string()}),row("Attributes",attrs(a)),row("Created",date(m.creation_time())),row("Modified",date(m.last_write_time())),row("Accessed",date(m.last_access_time()))];r.extend(self.details.clone());r},
            2=>self.security.clone(),
            3=>self.sharing.clone(),
            _=>vec![row("Previous versions","Snapshot and File History enumeration is not implemented."),row("Note","This does not mean there are no backups.")],
        }
    }
    fn toggle(&mut self,mask:u32,cx:&mut Cx){
        use windows_sys::Win32::Storage::FileSystem::SetFileAttributesW;
        let Some(m)=std::fs::symlink_metadata(&self.path).ok() else{return};
        if m.file_attributes()&0x400!=0 {cx.toast("Attributes of reparse points are not edited.",None);return}
        // SetFileAttributes supports this subset; do not change compression/encryption.
        let mut a=(m.file_attributes()&0x3127)^mask;
        if a==0{a=0x80}
        if unsafe{SetFileAttributesW(wide_os(&self.path).as_ptr(),a)}==0{cx.toast(format!("Cannot change attributes: {}",std::io::Error::last_os_error()),None)}
        else{self.refresh();cx.toast("Attributes updated.",None)}
    }
}
impl App for Props{
    fn title(&self)->String{format!("{} — Properties",label(&self.path))}
    fn min_size(&self)->(f32,f32){(510.0,550.0)}
    fn caption_height(&self)->f32{46.0}
    fn draw(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>){
        let(w,h)=f.size;
        c.fill(Rect::new(0.0,0.0,w,h),0.0,look::WELL);
        let head=Rect::new(0.0,0.0,w,46.0);c.fill(head,0.0,look::MENU_SOLID);
        let end=window_buttons(c,f,head);c.text_fit(&self.title(),Rect::new(16.0,0.0,(end-24.0).max(0.0),46.0),look::BODY,look::T1,Align::Start);
        c.text_fit(&label(&self.path),Rect::new(20.0,50.0,w-40.0,38.0),Font::new(22.0,600),look::T1,Align::Start);
        let tw=(w-40.0)/TABS.len() as f32;
        for(i,name)in TABS.iter().enumerate(){button(c,f,TAB+i as Id,Rect::new(20.0+i as f32*tw,92.0,tw-4.0,32.0),name,if self.tab==i{Kind::Accent}else{Kind::Quiet});}
        let rows=self.rows();let pages=rows.len().div_ceil(PAGE).max(1);self.page=self.page.min(pages-1);
        let card=Rect::new(16.0,136.0,w-32.0,320.0);c.fill(card,12.0,look::CARD);
        for(i,(k,v))in rows.iter().skip(self.page*PAGE).take(PAGE).enumerate(){
            let y=140.0+i as f32*31.0;let kw=(w*0.34).clamp(112.0,170.0);
            c.text_fit(k,Rect::new(28.0,y,kw-12.0,30.0),look::BODY,look::T2,Align::Start);
            c.text_fit(v,Rect::new(28.0+kw,y,w-56.0-kw,30.0),look::BODY,look::T1,Align::Start);
        }
        if pages>1{button(c,f,PREV,Rect::new(20.0,464.0,80.0,30.0),"Previous",Kind::Quiet);button(c,f,NEXT,Rect::new(w-100.0,464.0,80.0,30.0),"Next",Kind::Quiet);c.text_fit(&format!("{} / {}",self.page+1,pages),Rect::new(110.0,464.0,w-220.0,30.0),look::BODY,look::T2,Align::Center)}
        if self.tab==0&&pages==1{
            if let Some(m)=&self.meta{
                let a=m.file_attributes();
                if m.is_dir()&&!self.scanning&&a&0x400==0{button(c,f,CALC,Rect::new(20.0,464.0,132.0,30.0),"Calculate size",Kind::Quiet);}
                if a&0x400==0 {
                    button(c,f,READONLY,Rect::new(160.0,464.0,142.0,30.0),if a&1!=0{"Read-only: on"}else{"Read-only: off"},Kind::Quiet);
                    button(c,f,HIDDEN,Rect::new(310.0,464.0,120.0,30.0),if a&2!=0{"Hidden: on"}else{"Hidden: off"},Kind::Quiet);
                }
            }
        }
        button(c,f,COPY,Rect::new(20.0,h-48.0,116.0,30.0),"Copy details",Kind::Quiet);
        button(c,f,REFRESH,Rect::new(144.0,h-48.0,94.0,30.0),"Refresh",Kind::Quiet);
        button(c,f,CLOSE,Rect::new(w-112.0,h-48.0,92.0,30.0),"Close",Kind::Accent);
    }
    fn click(&mut self,id:Id,_:Button,_:f32,_:f32,cx:&mut Cx){
        match id{
            CLOSE=>cx.close_window(),
            COPY=>cx.set_clipboard_text(self.rows().iter().map(|(k,v)|format!("{k}: {v}")).collect::<Vec<_>>().join("\r\n")),
            REFRESH=>{self.refresh();self.scan=None;},
            PREV=>self.page=self.page.saturating_sub(1),
            NEXT=>self.page=(self.page+1).min(self.rows().len().div_ceil(PAGE).max(1)-1),
            READONLY=>self.toggle(1,cx),HIDDEN=>self.toggle(2,cx),
            CALC if !self.scanning=>{self.scanning=true;let p=self.path.clone();let hwnd=cx.hwnd();std::thread::spawn(move||{crate::fm::live::post_boxed(hwnd,SCAN,scan(p));});}
            i if i>=TAB&&i<TAB+TABS.len() as Id=>{self.tab=(i-TAB)as usize;self.page=0;}
            _=>{}
        }cx.invalidate();
    }
    fn key(&mut self,vk:u32,_:Mods,cx:&mut Cx)->bool{if vk==0x1b{cx.close_window();true}else{false}}
    fn message(&mut self,msg:u32,wp:usize,_:isize,cx:&mut Cx){if msg==SCAN{self.scan=Some(unsafe{*Box::from_raw(wp as *mut Scan)});self.scanning=false;cx.invalidate();}}
}
pub fn run(path:PathBuf){let code=run_window(Box::new(Props::new(path)),Options{class:"WinRustProperties",size:(650.0,565.0),icon:1,place_file:None});quit(code as u32);}
#[cfg(test)]
mod tests{use super::*;#[test]fn flags_are_not_guessed(){assert_eq!(attrs(3),"Read-only, Hidden");assert_eq!(principal("BA"),"Administrators");assert_eq!(principal("S-1-5-21-1"),"S-1-5-21-1");}}
