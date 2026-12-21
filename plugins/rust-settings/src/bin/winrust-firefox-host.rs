#![windows_subsystem="windows"]
//! Opt-in Firefox native messaging endpoint. Only a freshly named, bounded
//! image in the user's Windows Downloads/WinRust image staging/<token> folder
//! can be exported, and only after the user selects a new destination.
//! No downloads, network calls, privilege changes, commands or file deletion.
use std::{
    fs::{File,OpenOptions},io::{self,Read,Write},os::windows::{fs::OpenOptionsExt,io::AsRawHandle},
    path::{Path,PathBuf},sync::{Arc,Mutex},
};
use windows::Win32::{System::Com::CoTaskMemFree,UI::Shell::{FOLDERID_Downloads,KF_FLAG_DEFAULT,SHGetKnownFolderPath}};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION,GetFileInformationByHandle,FILE_FLAG_BACKUP_SEMANTICS,FILE_FLAG_OPEN_REPARSE_POINT,
    FILE_READ_ATTRIBUTES,FILE_SHARE_READ,FILE_SHARE_WRITE,
};
use winrust_common::guarded_save::SaveTarget;
use winrust_ui::{core::App,frame::{Button,Cx,Frame,Id,Mods},gfx::{Align,Canvas,Rect},
    widgets::{caption,look,picker::{Picker,Choice}},window::{Options,run as run_window,post}};

const MAX_MESSAGE:usize=32768;
const MAX_IMAGE:u64=32*1024*1024;
const STAGING:&str="WinRust image staging";
const AWAKE:u32=0x8001;
const HOST_ID:&str="firefox-picker@winrust-re.local";

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
struct Format{extensions:&'static [&'static str],ext:&'static str}
fn identify(data:&[u8])->Option<Format>{
    let at=|offset:usize,bytes:&[u8]|data.get(offset..offset+bytes.len())==Some(bytes);
    let (ext,extensions):(&'static str,&'static [&'static str])=if data.starts_with(b"\x89PNG\r\n\x1a\n"){("png",&["png"])}
        else if data.starts_with(&[0xff,0xd8,0xff]){("jpg",&["jpg","jpeg"])}
        else if data.starts_with(b"GIF87a")||data.starts_with(b"GIF89a"){("gif",&["gif"])}
        else if data.starts_with(b"RIFF")&&at(8,b"WEBP"){("webp",&["webp"])}
        else if data.starts_with(b"BM"){("bmp",&["bmp"])}
        else if data.starts_with(b"II*\0")||data.starts_with(b"MM\0*"){("tiff",&["tiff","tif"])}
        else if data.len()>=16&&at(4,b"ftyp")&&(at(8,b"avif")||at(8,b"avis")){("avif",&["avif"])}
        else{return None};
    Some(Format{extensions,ext})
}
fn hex_decode(s:&str)->Option<String>{
    if s.len()%2!=0||s.len()>MAX_MESSAGE||!s.is_ascii(){return None}
    let mut out=Vec::with_capacity(s.len()/2);
    for pair in s.as_bytes().chunks_exact(2){
        let high=(pair[0] as char).to_digit(16)?;let low=(pair[1] as char).to_digit(16)?;
        out.push((high*16+low) as u8);
    }
    String::from_utf8(out).ok()
}
fn hex_encode(s:&str)->String{s.as_bytes().iter().map(|b|format!("{b:02x}")).collect()}
fn valid_token(s:&str)->bool{s.len()==32&&s.bytes().all(|c|c.is_ascii_digit()||(b'a'..=b'f').contains(&c))}
struct Request{token:String,path:PathBuf,suggested:String}
fn parse_message(json:&[u8])->Option<Request>{
    // The extension sends a JSON STRING containing only strict ASCII
    // protocol tokens. No escape forms or generic JSON object are accepted.
    let text=std::str::from_utf8(json).ok()?;
    let text=text.strip_prefix('"')?.strip_suffix('"')?;
    let mut parts=text.split(' ');
    if parts.next()? != "WR1"{return None}
    let token=parts.next()?;
    if !valid_token(token){return None}
    let path=PathBuf::from(hex_decode(parts.next()?)?);
    let suggested=hex_decode(parts.next()?)?;
    if parts.next().is_some()||!path.is_absolute()||suggested.len()>512{return None}
    Some(Request{token:token.into(),path,suggested})
}
fn read_message(input:&mut impl Read)->io::Result<Vec<u8>>{
    let mut len=[0u8;4];input.read_exact(&mut len)?;
    let n=u32::from_le_bytes(len) as usize;
    if n==0||n>MAX_MESSAGE{return Err(io::Error::other("Invalid native message size."))}
    let mut data=vec![0;n];input.read_exact(&mut data)?;Ok(data)
}
fn send_message(output:&mut impl Write,result:&str)->io::Result<()>{
    // Result strings are hex-encoded for errors; always ASCII safe JSON.
    let json=format!("\"{result}\"");
    output.write_all(&(json.len() as u32).to_le_bytes())?;output.write_all(json.as_bytes())?;output.flush()
}
fn known_downloads()->Result<PathBuf,String>{
    let p=unsafe{SHGetKnownFolderPath(&FOLDERID_Downloads,KF_FLAG_DEFAULT,None)}.map_err(|e|e.to_string())?;
    let path=unsafe{p.to_string().map(PathBuf::from).map_err(|e|e.to_string())};
    unsafe{CoTaskMemFree(Some(p.0.cast()))};
    path
}
fn info(f:&File)->io::Result<BY_HANDLE_FILE_INFORMATION>{
    let mut out:BY_HANDLE_FILE_INFORMATION=unsafe{std::mem::zeroed()};
    if unsafe{GetFileInformationByHandle(f.as_raw_handle().cast(),&mut out)}==0{return Err(io::Error::last_os_error())}
    Ok(out)
}
fn hold_directory(path:&Path)->io::Result<File>{
    let f=OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES).share_mode(FILE_SHARE_READ|FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS|FILE_FLAG_OPEN_REPARSE_POINT).open(path)?;
    let a=info(&f)?.dwFileAttributes;
    if a&16==0||a&0x400!=0{return Err(io::Error::other("Staging path contains a link or non-folder."))}
    Ok(f)
}
fn expected_stage(root:&Path,token:&str)->PathBuf{root.join(STAGING).join(token).join("image.bin")}
fn same_path(a:&Path,b:&Path)->bool{a.as_os_str().eq_ignore_ascii_case(b.as_os_str())}
fn open_stage(req:&Request)->Result<Vec<u8>,String>{
    let root=known_downloads()?;
    // No custom browser Downloads directory in this first increment. Refuse
    // before opening data unless the exact reviewed relative path matches.
    let expected=expected_stage(&root,&req.token);
    if !same_path(&expected,&req.path){return Err("Firefox must use the Windows Downloads folder for this integration. The browser download was kept.".into())}
    let root=std::fs::canonicalize(root).map_err(|e|e.to_string())?;
    let staging=root.join(STAGING);let folder=staging.join(&req.token);
    let _root=hold_directory(&root).map_err(|e|e.to_string())?;
    let _stage=hold_directory(&staging).map_err(|e|e.to_string())?;
    let _folder=hold_directory(&folder).map_err(|e|e.to_string())?;
    let expected=folder.join("image.bin");
    if !same_path(&std::fs::canonicalize(&expected).map_err(|e|e.to_string())?,&expected){return Err("Staging file identity could not be verified.".into())}
    let mut f=OpenOptions::new().read(true).share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(&expected).map_err(|e|e.to_string())?;
    let stat=info(&f).map_err(|e|e.to_string())?;
    let size=(u64::from(stat.nFileSizeHigh)<<32)|u64::from(stat.nFileSizeLow);
    if stat.dwFileAttributes&(16|0x400|0x1000|0x4000)!=0||stat.nNumberOfLinks!=1||size==0||size>MAX_IMAGE{
        return Err("Only an ordinary single-link image of at most 32 MiB is supported.".into())
    }
    let mut data=Vec::with_capacity(size as usize);
    (&mut f).take(MAX_IMAGE+1).read_to_end(&mut data).map_err(|e|e.to_string())?;
    if data.len() as u64!=size{return Err("Staged image changed or could not be read fully.".into())}
    Ok(data)
}
fn suggested_name(input:&str,format:Format)->PathBuf{
    let raw=Path::new(input).file_stem().and_then(|s|s.to_str()).unwrap_or("");
    // A URL-derived suggestion is not a path. The user can edit it freely.
    let name:String=raw.chars().take(80).map(|c|if c.is_ascii_alphanumeric()||matches!(c,'-'|'_'|' '){c}else{'_'}).collect();
    let stem=name.trim();
    // Prefix prevents Windows reserved names (CON, COM1, etc.) and aliases.
    PathBuf::from(format!("image{}{}.{}",if stem.is_empty(){""}else{"-"},stem,format.ext))
}
type Picked=Arc<Mutex<Option<(PathBuf,SaveTarget)>>>;
struct SaveImage{suggested:PathBuf,format:Format,picker:Option<Picker>,picked:Picked}
impl SaveImage{
    fn finish(&mut self,choice:Choice,cx:&mut Cx){
        match choice{
            Choice::Cancel=>cx.close_window(),
            Choice::Save(path)=>{
                if !path.extension().is_some_and(|e|self.format.extensions.iter().any(|x|e.eq_ignore_ascii_case(x))){
                    cx.toast(format!("Choose a .{} filename for this image.",self.format.ext),None);return
                }
                match SaveTarget::capture(&path){
                    Ok(target@SaveTarget::New(_))=>{*self.picked.lock().unwrap()=Some((path,target));cx.close_window();}
                    _=>cx.toast("Choose a new ordinary filename; existing files are not overwritten.",None),
                }
            }
            _=>{}
        }
    }
}
impl App for SaveImage{
    fn title(&self)->String{"WinRust · Save image as".into()}
    fn min_size(&self)->(f32,f32){(720.0,560.0)}
    fn caption_height(&self)->f32{38.0}
    fn start(&mut self,hwnd:isize){post(hwnd,AWAKE,0,0);}
    fn message(&mut self,msg:u32,_:usize,_:isize,cx:&mut Cx){
        if msg==AWAKE&&self.picker.is_none(){
            self.picker=Some(Picker::save_filtered(None,Some(&self.suggested),"Save image as","Image",self.format.extensions,self.format.ext,cx).local_only());
            cx.invalidate();
        }
    }
    fn draw(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>){
        let(w,h)=f.size;c.fill(Rect::new(0.0,0.0,w,h),0.0,look::WELL);
        let title=Rect::new(0.0,0.0,w,38.0);c.fill(title,0.0,look::MENU_SOLID);
        let right=caption::window_buttons(c,f,title);
        c.text_fit("WinRust · Firefox image",Rect::new(16.0,0.0,(right-28.0).max(1.0),38.0),look::BODY,look::T1,Align::Start);
        if let Some(p)=&mut self.picker{p.draw(c,f,Rect::new(16.0,48.0,w-32.0,h-64.0));}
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
fn run_request(req:Request)->Result<&'static str,String>{
    let data=open_stage(&req)?;
    let format=identify(&data).ok_or("Unsupported image signature. The original browser download was kept.")?;
    let picked:Picked=Arc::new(Mutex::new(None));
    let dialog=SaveImage{suggested:suggested_name(&req.suggested,format),format,picker:None,picked:picked.clone()};
    let code=run_window(Box::new(dialog),Options{class:"WinRustFirefoxImageSave",size:(820.0,620.0),icon:0,place_file:None});
    if code!=0{return Err("The WinRust picker could not open.".into())}
    let Some((path,target))=picked.lock().unwrap().take()else{return Ok("WR1 cancel")};
    // SaveTarget freezes the ordinary destination directory on confirmation;
    // a late arrival is never replaced. The browser download is always kept.
    target.write_new_internet(&path,&data).map_err(|e|format!("Image export failed: {e}"))?;
    Ok("WR1 ok")
}
fn main(){
    // Firefox supplies the manifest path and extension ID as command-line
    // arguments. The manifest itself also allowlists this exact extension.
    // No elevated execution (even from a manually invoked host).
    let caller=std::env::args().skip(1).any(|a|a==HOST_ID);
    if !caller||winrust_common::proc::elevated(){return}
    let result=read_message(&mut io::stdin().lock()).map_err(|e|e.to_string())
        .and_then(|data|if data.as_slice()==b"\"WR1 ping\""{Ok("WR1 ready")}else{parse_message(&data).ok_or("Invalid WinRust native message.".into()).and_then(run_request)});
    let response=match result{Ok(s)=>s.to_owned(),Err(e)=>format!("WR1 error {}",hex_encode(&e))};
    let _=send_message(&mut io::stdout().lock(),&response);
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn protocol_strict_and_bounded(){
        let token="ed010123456789abcdef0123456789ab";
        let path=r"C:\Users\test\Downloads\WinRust image staging\ed010123456789abcdef0123456789ab\image.bin";
        let wire=format!("\"WR1 {token} {} {}\"",hex_encode(path),hex_encode("picture.png"));
        let q=parse_message(wire.as_bytes()).unwrap();assert_eq!(q.token,token);assert_eq!(q.path,PathBuf::from(path));
        assert!(parse_message(wire.replace(token,"../bad").as_bytes()).is_none());
        assert!(parse_message(b"\"WR1 1234 bad bad\"").is_none());
        assert!(hex_decode("ff").is_none());let mut bad=&u32::MAX.to_le_bytes()[..];assert!(read_message(&mut bad).is_err());
    }
    #[test]fn admits_only_supported_image_signatures(){
        assert_eq!(identify(b"\x89PNG\r\n\x1a\n").unwrap().ext,"png");
        assert_eq!(identify(b"\xff\xd8\xff").unwrap().ext,"jpg");
        assert_eq!(identify(b"RIFF\0\0\0\0WEBP").unwrap().ext,"webp");
        assert!(identify(b"<svg/>").is_none());assert!(identify(b"MZ").is_none());
        assert_eq!(suggested_name(r"..\CON.exe",identify(b"\xff\xd8\xff").unwrap()),PathBuf::from("image-CON.jpg"));
    }
    #[test]fn staged_filename_is_fixed(){let root=Path::new(r"C:\Users\Test\Downloads");assert_eq!(expected_stage(root,"abc"),root.join(STAGING).join("abc").join("image.bin"));}
}
