//! Native, read-only DirectX diagnostics. The Windows SDK provider supplies
//! data; we never launch dxdiag.exe or change graphics/audio settings.
use std::{ffi::c_void,path::{Path,PathBuf},ptr::null_mut,sync::mpsc::{self,Receiver,TryRecvError}};
use windows::core::{GUID,HRESULT,Interface,PCWSTR,PWSTR};
use windows::Win32::System::{
    Com::{CoInitializeEx,CoUninitialize,CoCreateInstance,CoTaskMemFree,COINIT_APARTMENTTHREADED,CLSCTX_INPROC_SERVER},
    Variant::{VARIANT,VariantToStringAlloc,VT_BSTR,VT_BOOL,VT_I1,VT_I2,VT_I4,VT_I8,VT_UI1,VT_UI2,VT_UI4,VT_UI8,VT_R4,VT_R8,VT_INT,VT_UINT},
};
use winrust_common::guarded_save::SaveTarget;
use winrust_ui::{
    core::App,frame::{Button,Cx,Frame,Id,Mods},gfx::{Align,Canvas,Font,Rect},
    widgets::{caption,look,button::{button,Kind},picker::{Picker,Choice}},
    window::{Options,run as run_window,quit,post},
};

// The SDK dxdiag.h interfaces are not projected by windows-rs. Bind just
// their documented vtable slots; COM pointers and VARIANTs stay on one worker.
#[repr(C)]
struct InitParams{size:u32,version:u32,allow_whql:i32,reserved:*mut c_void}
#[windows::core::interface("9c6b4cb0-23f8-49cc-a3ed-45a55000a6d2")]
unsafe trait IDxDiagProvider: windows::core::IUnknown {
    fn Initialize(&self,params:*const InitParams)->HRESULT;
    fn GetRootContainer(&self,out:*mut *mut c_void)->HRESULT;
}
#[windows::core::interface("7d0f462f-4064-4862-bc7f-933e5058c10f")]
unsafe trait IDxDiagContainer: windows::core::IUnknown {
    fn GetNumberOfChildContainers(&self,count:*mut u32)->HRESULT;
    fn EnumChildContainerNames(&self,index:u32,name:PWSTR,capacity:u32)->HRESULT;
    fn GetChildContainer(&self,name:PCWSTR,out:*mut *mut c_void)->HRESULT;
    fn GetNumberOfProps(&self,count:*mut u32)->HRESULT;
    fn EnumPropNames(&self,index:u32,name:PWSTR,capacity:u32)->HRESULT;
    fn GetProp(&self,name:PCWSTR,out:*mut VARIANT)->HRESULT;
}
const PROVIDER:GUID=GUID::from_u128(0xa65b8071_3bfe_4213_9a5b_491da4461ca7);
const SECTIONS:[(&str,&str);7]=[
    ("System","DxDiag_SystemInfo"),("Display","DxDiag_DisplayDevices"),
    ("Sound","DxDiag_DirectSound"),("Input","DxDiag_DirectInput"),
    ("DirectX files","DxDiag_DirectXFiles"),("Devices","DxDiag_SystemDevices"),
    ("DirectShow","DxDiag_DirectShow"),
];
const MAX_PROPERTIES:usize=1024;
const MAX_CONTAINERS:usize=160;
const MAX_DEPTH:usize=6;
const PAGE:usize=9;
const TAB_FIRST:Id=20;
const REFRESH:Id=100;
const SAVE:Id=101;
const PREV:Id=102;
const NEXT:Id=103;
const COPY:Id=104;
const CLOSE:Id=105;
const FIELD_FIRST:Id=200;
const READY:u32=0x8001;
const SAVED:u32=0x8002;

#[derive(Clone,Debug,PartialEq,Eq)]
struct Field{group:String,name:String,value:String}
#[derive(Clone,Debug,PartialEq,Eq)]
struct Section{title:&'static str,fields:Vec<Field>,partial:bool}
#[derive(Clone,Debug,PartialEq,Eq)]
struct Report{sections:Vec<Section>}
fn sanitize(value:&str)->(String,bool){
    let mut truncated=false;let mut out=String::new();
    for (i,ch) in value.chars().enumerate(){
        if i>=2048{truncated=true;break}
        if ch.is_control()||matches!(ch,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'){
            out.push(' ');truncated=true;
        }else{out.push(ch)}
    }
    (out,truncated)
}
fn human(name:&str)->&str{
    match name{
        "szMachineName"=>"Computer name","szOSExLongEnglish"|"szOSExEnglish"=>"Operating system",
        "szSystemManufacturerEnglish"=>"Manufacturer","szSystemModelEnglish"=>"Model",
        "szBIOSEnglish"=>"BIOS","szProcessorEnglish"=>"Processor","szPhysicalMemoryEnglish"=>"Memory",
        "szDirectXVersionLongEnglish"=>"DirectX version","szDescription"=>"Description","szDeviceName"=>"Device",
        "szManufacturer"=>"Manufacturer","szChipType"=>"Chip type","szDACType"=>"DAC type",
        "szDisplayMemoryEnglish"=>"Display memory","szDedicatedMemoryEnglish"=>"Dedicated memory",
        "szSharedMemoryEnglish"=>"Shared memory","szDriverName"=>"Driver file",
        "szDriverVersion"=>"Driver version","szDriverDateEnglish"=>"Driver date",
        "szDDIVersionEnglish"=>"DDI version","szFeatureLevels"=>"Feature levels","szCurrentModeEnglish"=>"Current display mode",
        "szDriverModelEnglish"=>"Driver model","szDeviceID"=>"Device ID",_=>name
    }
}
impl Report{
    fn export(&self)->String{
        let mut out=String::from("WinRust DirectX Diagnostics\r\nRead-only DirectX SDK provider snapshot. Online WHQL checks disabled.\r\nSections marked partial may contain unavailable or truncated data.\r\n\r\n");
        for s in &self.sections{
            out.push_str(&format!("[{}{}]\r\n",s.title,if s.partial{" — partial / unavailable"}else{""}));
            if s.fields.is_empty(){out.push_str("No entries returned.\r\n");}
            for f in &s.fields{out.push_str(&format!("{} / {}: {}\r\n",f.group,f.name,f.value));}
            out.push_str("\r\n");
        }
        out
    }
}
fn child(parent:&IDxDiagContainer,name:&str)->Result<IDxDiagContainer,String>{
    let name=winrust_common::wide(name);let mut out=null_mut();
    unsafe{parent.GetChildContainer(PCWSTR(name.as_ptr()),&mut out).ok().map_err(|e|e.to_string())?;}
    if out.is_null(){return Err("Provider returned no child.".into())}
    Ok(unsafe{IDxDiagContainer::from_raw(out)})
}
fn read_name(container:&IDxDiagContainer,index:u32,property:bool)->Option<String>{
    let mut buf=[0u16;512];
    let status=unsafe{if property {container.EnumPropNames(index,PWSTR(buf.as_mut_ptr()),buf.len() as u32)} else {container.EnumChildContainerNames(index,PWSTR(buf.as_mut_ptr()),buf.len() as u32)}};
    if status.is_err(){return None}
    let end=buf.iter().position(|v|*v==0)?;
    if end==0{return None}
    let name=String::from_utf16(&buf[..end]).ok()?;
    let (_,changed)=sanitize(&name);
    (!changed).then_some(name)
}
fn get_value(container:&IDxDiagContainer,name:&str)->Option<String>{
    let name=winrust_common::wide(name);let mut variant=VARIANT::default();
    unsafe{container.GetProp(PCWSTR(name.as_ptr()),&mut variant).ok().ok()?;}
    if ![VT_BSTR,VT_BOOL,VT_I1,VT_I2,VT_I4,VT_I8,VT_UI1,VT_UI2,VT_UI4,VT_UI8,VT_R4,VT_R8,VT_INT,VT_UINT].contains(&variant.vt()){return None}
    let value=unsafe{VariantToStringAlloc(&variant).ok()?};
    if value.is_null(){return None}
    let result=unsafe{value.to_string().ok()};
    unsafe{CoTaskMemFree(Some(value.0.cast()))};
    result
}
fn enumerate(container:&IDxDiagContainer,group:&str,depth:usize,visited:&mut usize,section:&mut Section){
    if depth>MAX_DEPTH||*visited>=MAX_CONTAINERS||section.fields.len()>=MAX_PROPERTIES{section.partial=true;return}
    *visited+=1;
    let mut props=0u32;
    if unsafe{container.GetNumberOfProps(&mut props)}.is_err(){section.partial=true;}else{
        let limit=(MAX_PROPERTIES-section.fields.len()).min(props as usize);
        if limit<props as usize{section.partial=true;}
        for i in 0..limit{
            let Some(name)=read_name(container,i as u32,true)else{section.partial=true;continue};
            let value=match get_value(container,&name){
                Some(v)=>{let(v,changed)=sanitize(&v);section.partial|=changed;v}
                None=>{section.partial=true;"Unavailable".into()}
            };
            section.fields.push(Field{group:group.into(),name,value});
        }
    }
    let mut count=0u32;
    if unsafe{container.GetNumberOfChildContainers(&mut count)}.is_err(){section.partial=true;return}
    let limit=(MAX_CONTAINERS-*visited).min(count as usize);
    if limit<count as usize{section.partial=true;}
    for i in 0..limit{
        if *visited>=MAX_CONTAINERS||section.fields.len()>=MAX_PROPERTIES{section.partial=true;break}
        let Some(name)=read_name(container,i as u32,false)else{section.partial=true;continue};
        match child(container,&name){
            Ok(c)=>enumerate(&c,&format!("{group}/{name}"),depth+1,visited,section),
            Err(_)=>section.partial=true,
        }
    }
}
fn collect()->Result<Report,String>{
    // dxdiagn.dll is an apartment-threaded server whose interfaces have no proxy
    // registration. From an MTA thread every call is marshaled and fails with
    // 0x80004002, so the worker is its own STA and calls the provider directly.
    let init=unsafe{CoInitializeEx(None,COINIT_APARTMENTTHREADED)};
    init.ok().map_err(|e|format!("COM initialization: {e}"))?;
    struct Com;
    impl Drop for Com{fn drop(&mut self){unsafe{CoUninitialize()}}}
    let _com=Com;
    let provider:IDxDiagProvider=unsafe{CoCreateInstance(&PROVIDER,None,CLSCTX_INPROC_SERVER)}
        .map_err(|e|format!("DirectX diagnostic provider unavailable: {e}"))?;
    let params=InitParams{size:std::mem::size_of::<InitParams>() as u32,version:111,allow_whql:0,reserved:null_mut()};
    unsafe{provider.Initialize(&params)}.ok().map_err(|e|format!("Provider initialization: {e}"))?;
    let mut raw=null_mut();unsafe{provider.GetRootContainer(&mut raw)}.ok().map_err(|e|format!("Provider root: {e}"))?;
    if raw.is_null(){return Err("Provider returned no root.".into())}
    let root=unsafe{IDxDiagContainer::from_raw(raw)};
    let mut sections=Vec::new();
    for (title,key) in SECTIONS{
        let mut section=Section{title,fields:vec![],partial:false};
        match child(&root,key){Ok(c)=>{let mut count=0;enumerate(&c,key,0,&mut count,&mut section)},Err(_)=>section.partial=true}
        sections.push(section);
    }
    Ok(Report{sections})
}
struct DxApp{
    report:Option<Report>,pending:Option<Receiver<Result<Report,String>>>,
    saving:Option<Receiver<Result<PathBuf,String>>>,picker:Option<Picker>,
    tab:usize,page:usize,status:String,
}
impl DxApp{
    fn new()->Self{Self{report:None,pending:None,saving:None,picker:None,tab:0,page:0,status:String::new()}}
    fn refresh(&mut self,hwnd:isize){
        if self.pending.is_some()||self.saving.is_some()||self.picker.is_some(){return}
        self.report=None;self.page=0;self.status="Reading local DirectX data…".into();
        let(tx,rx)=mpsc::channel();
        match std::thread::Builder::new().name("winrust-directx-query".into()).spawn(move||{let _=tx.send(collect());post(hwnd,READY,0,0);}){
            Ok(_)=>self.pending=Some(rx),Err(e)=>self.status=format!("Cannot start diagnostic query: {e}")
        }
    }
    fn section(&self)->Option<&Section>{self.report.as_ref()?.sections.get(self.tab)}
    fn pages(&self)->usize{self.section().map_or(1,|s|s.fields.len().div_ceil(PAGE).max(1))}
    fn start_save(&mut self,cx:&mut Cx){
        if self.pending.is_some()||self.saving.is_some()||self.report.is_none(){return}
        self.picker=Some(Picker::save_filtered(None,Some(Path::new("WinRust-DxDiag.txt")),"Save diagnostic report","Text report (*.txt)",&["txt"],"txt",cx).local_only());
    }
    fn choice(&mut self,choice:Choice,cx:&mut Cx){
        match choice{
            Choice::Cancel=>{self.picker=None;self.status="Export cancelled.".into();}
            Choice::Save(path)=>{
                if !path.extension().is_some_and(|e|e.eq_ignore_ascii_case("txt")){self.status="Choose a new .txt filename.".into();cx.toast(self.status.clone(),None);return}
                let target=match SaveTarget::capture(&path){Ok(target@SaveTarget::New(_))=>target,_=>{self.status="Choose a new, ordinary file. Existing files are not replaced.".into();cx.toast(self.status.clone(),None);return}};
                let Some(report)=&self.report else{return};
                let data=report.export().into_bytes();let hwnd=cx.hwnd();
                self.picker=None;
                let(tx,rx)=mpsc::channel();
                match std::thread::Builder::new().name("winrust-directx-export".into()).spawn(move||{
                    let result=target.write(&path,&data).map(|_|path).map_err(|e|e.to_string());let _=tx.send(result);post(hwnd,SAVED,0,0);
                }){
                    Ok(_)=>{self.saving=Some(rx);self.status="Saving report…".into();}
                    Err(e)=>self.status=format!("Could not start export: {e}"),
                }
            }
            _=>{}
        }
        cx.invalidate();
    }
}
impl App for DxApp{
    fn title(&self)->String{"DirectX Diagnostics".into()}
    fn min_size(&self)->(f32,f32){(740.0,650.0)}
    fn caption_height(&self)->f32{38.0}
    fn start(&mut self,hwnd:isize){self.refresh(hwnd);}
    fn draw(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>){
        let(w,h)=f.size;c.fill(Rect::new(0.0,0.0,w,h),0.0,look::WELL);
        let title=Rect::new(0.0,0.0,w,38.0);c.fill(title,0.0,look::MENU_SOLID);
        let right=caption::window_buttons(c,f,title);
        c.text_fit("DirectX Diagnostics",Rect::new(16.0,0.0,(right-28.0).max(1.0),38.0),look::BODY,look::T1,Align::Start);
        if let Some(p)=&mut self.picker{p.draw(c,f,Rect::new(16.0,48.0,w-32.0,h-64.0));return}
        c.text_fit("DirectX and device information",Rect::new(24.0,50.0,w-48.0,34.0),Font::new(23.0,600),look::T1,Align::Start);
        c.text_fit("Local read-only snapshot · online driver signature checks are off",Rect::new(24.0,88.0,w-48.0,24.0),look::BODY,look::T2,Align::Start);
        let tw=(w-48.0)/SECTIONS.len() as f32;
        for(i,(label,_))in SECTIONS.iter().enumerate(){button(c,f,TAB_FIRST+i as Id,Rect::new(24.0+i as f32*tw,120.0,tw-4.0,32.0),label,if self.tab==i{Kind::Accent}else{Kind::Quiet});}
        c.fill(Rect::new(24.0,166.0,w-48.0,350.0),10.0,look::CARD);
        if let Some(s)=self.section(){
            for(i,value)in s.fields.iter().skip(self.page*PAGE).take(PAGE).enumerate(){
                let y=172.0+i as f32*37.0;let a=Rect::new(32.0,y,w-64.0,36.0);
                f.item(FIELD_FIRST+i as Id,a);f.tip(format!("{}/{}\n{}",value.group,value.name,value.value));
                let label=human(&value.name);
                c.text_fit(label,Rect::new(36.0,y,w*0.33-42.0,22.0),look::BODY,look::T1,Align::Start);
                c.text_fit(value.group.rsplit('/').next().unwrap_or(&value.group),Rect::new(36.0,y+20.0,w*0.33-42.0,15.0),Font::new(11.0,400),look::T2,Align::Start);
                c.text_fit(&value.value,Rect::new(w*0.33,y,w*0.67-38.0,36.0),look::BODY,look::T1,Align::Start);
            }
            if s.fields.is_empty(){c.text_fit(if s.partial{"Not available from this provider."}else{"No entries returned."},Rect::new(36.0,212.0,w-72.0,48.0),look::BODY,look::T2,Align::Center);}
            c.text_fit(&format!("{} properties{}",s.fields.len(),if s.partial{" · partial / unavailable values"}else{""}),Rect::new(24.0,522.0,w-270.0,30.0),look::BODY,look::T2,Align::Start);
            if self.page>0{button(c,f,PREV,Rect::new(w-248.0,522.0,76.0,30.0),"Previous",Kind::Quiet);}
            c.text_fit(&format!("{}/{}",self.page+1,self.pages()),Rect::new(w-168.0,522.0,58.0,30.0),look::BODY,look::T2,Align::Center);
            if self.page+1<self.pages(){button(c,f,NEXT,Rect::new(w-106.0,522.0,82.0,30.0),"Next",Kind::Quiet);}
        }else{c.text_fit(if self.pending.is_some(){"Collecting diagnostics…"}else{&self.status},Rect::new(36.0,230.0,w-72.0,50.0),look::BODY,look::T2,Align::Center);}
        if !self.status.is_empty(){let area=Rect::new(24.0,h-86.0,w-48.0,26.0);f.item(110,area);f.tip(self.status.clone());c.text_fit(&self.status,area,look::BODY,look::T2,Align::Start);}
        if self.pending.is_none()&&self.saving.is_none(){button(c,f,REFRESH,Rect::new(24.0,h-46.0,96.0,30.0),"Refresh",Kind::Quiet);}
        if self.report.is_some()&&self.saving.is_none(){
            button(c,f,COPY,Rect::new(128.0,h-46.0,142.0,30.0),"Copy this section",Kind::Quiet);
            button(c,f,SAVE,Rect::new(w-236.0,h-46.0,128.0,30.0),"Save all info",Kind::Accent);
        }
        button(c,f,CLOSE,Rect::new(w-100.0,h-46.0,76.0,30.0),"Close",Kind::Quiet);
    }
    fn click(&mut self,id:Id,b:Button,_:f32,_:f32,cx:&mut Cx){
        if b!=Button::Left{return}
        if let Some(p)=&mut self.picker{if let Some(choice)=p.click(id,b,cx){self.choice(choice,cx);}return}
        match id{
            id if id>=TAB_FIRST&&id<TAB_FIRST+SECTIONS.len() as Id=>{self.tab=(id-TAB_FIRST) as usize;self.page=0;}
            REFRESH=>self.refresh(cx.hwnd()),SAVE=>self.start_save(cx),
            PREV=>self.page=self.page.saturating_sub(1),NEXT=>self.page=(self.page+1).min(self.pages()-1),
            COPY=>if let Some(s)=self.section(){cx.set_clipboard_text(Report{sections:vec![s.clone()]}.export());cx.toast("Section copied.",None);}
            CLOSE=>cx.close_window(),_=>{}
        }
        cx.invalidate();
    }
    fn down(&mut self,id:Id,b:Button,x:f32,_:f32,cx:&mut Cx){if b==Button::Left{if let Some(p)=&mut self.picker{p.down(id,x,cx);}}}
    fn drag(&mut self,id:Id,x:f32,_:f32,cx:&mut Cx){if let Some(p)=&mut self.picker{p.drag(id,x,cx);}}
    fn release(&mut self,id:Id,_:&mut Cx){if let Some(p)=&mut self.picker{p.release(id);}}
    fn wheel(&mut self,_:Option<Id>,_:f32,dy:f32,_:Mods,cx:&mut Cx){if let Some(p)=&mut self.picker{p.wheel(dy,cx);}else{self.page=if dy>0.0{self.page.saturating_sub(1)}else{(self.page+1).min(self.pages()-1)};cx.invalidate();}}
    fn text(&mut self,v:&str,cx:&mut Cx){if let Some(p)=&mut self.picker{p.text(v,cx);}}
    fn key(&mut self,vk:u32,mods:Mods,cx:&mut Cx)->bool{
        if let Some(p)=&mut self.picker{let(used,choice)=p.key(vk,mods,cx);if let Some(choice)=choice{self.choice(choice,cx);}return used}
        if vk==0x1b{cx.close_window();return true}
        false
    }
    fn close(&mut self,cx:&mut Cx)->bool{
        if self.picker.take().is_some(){cx.invalidate();return false}
        self.saving.is_none()
    }
    fn wake(&mut self,cx:&mut Cx){if let Some(p)=&mut self.picker{p.poll(cx);}}
    fn message(&mut self,msg:u32,_:usize,_:isize,cx:&mut Cx){
        if msg==READY{if let Some(rx)=&self.pending{match rx.try_recv(){
            Ok(result)=>{self.pending=None;match result{Ok(r)=>{self.status=if r.sections.iter().any(|s|s.partial){"Snapshot collected with partial sections.".into()}else{"Snapshot collected.".into()};self.report=Some(r);},Err(e)=>self.status=e}}
            Err(TryRecvError::Disconnected)=>{self.pending=None;self.status="Diagnostic worker stopped.".into();},Err(TryRecvError::Empty)=>{}
        }}}
        if msg==SAVED{if let Some(rx)=&self.saving{match rx.try_recv(){
            Ok(result)=>{self.saving=None;self.status=match result{Ok(path)=>format!("Saved {}",path.display()),Err(e)=>format!("Export failed: {e}")};cx.toast(self.status.clone(),None);}
            Err(TryRecvError::Disconnected)=>{self.saving=None;self.status="Export worker stopped. Inspect the selected location.".into();}Err(TryRecvError::Empty)=>{}
        }}}
        cx.invalidate();
    }
}
pub fn run(){let code=run_window(Box::new(DxApp::new()),Options{class:"WinRustDirectXDiagnostics",size:(960.0,680.0),icon:1,place_file:None});quit(code as u32);}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn report_marks_partial_and_preserves_raw_fields(){
        let (value,partial)=sanitize("GPU\u{202e}\nname");assert!(partial);assert_eq!(value,"GPU  name");
        let r=Report{sections:vec![Section{title:"Display",fields:vec![Field{group:"Display/0".into(),name:"szDriverVersion".into(),value}],partial:true}]};
        let text=r.export();assert!(text.contains("Display — partial"));assert!(text.contains("Display/0 / szDriverVersion: GPU  name"));
        assert_eq!(human("szDriverVersion"),"Driver version");
    }
    /// The real provider on the CI machine: whatever the hardware, the query must
    /// not fail on COM marshaling (E_NOINTERFACE, "proxy registration").
    #[test]
    fn provider_is_called_in_its_own_apartment(){
        let result=std::thread::spawn(collect).join().unwrap();
        if let Err(e)=result{
            assert!(!e.contains("0x80004002") && !e.contains("proxy registration"),"{e}");
        }
    }
    #[test]
    fn stable_categories_and_bounded_view_pages(){
        let mut a=DxApp::new();assert_eq!(a.pages(),1);assert_eq!(SECTIONS.len(),7);
        let f=Field{group:"GPU".into(),name:"szDescription".into(),value:"card".into()};
        a.report=Some(Report{sections:vec![Section{title:"System",fields:vec![f;PAGE+1],partial:false}]});assert_eq!(a.pages(),2);
        assert!(sanitize(&"x".repeat(2049)).1);
    }
}
