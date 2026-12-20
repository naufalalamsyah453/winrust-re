//! Read-only Windows Portable Devices browser (MTP/PTP and other WPD providers).
//! WPD object IDs are opaque, session-scoped UTF-16 identifiers, not file paths.
//! All COM interfaces and the connection stay on one dedicated worker.
//! This increment does not open, copy, delete, rename or otherwise modify objects.
use std::{
    collections::HashSet,
    ptr::null_mut,
    sync::{atomic::{AtomicBool,Ordering},mpsc::{self,Receiver,Sender}},
};
use windows::{
    core::{GUID,PCWSTR,PWSTR,w},
    Win32::{
        Devices::PortableDevices::*,
        Foundation::GENERIC_READ,
        System::Com::{CoCreateInstance,CoInitializeEx,CoTaskMemFree,CoUninitialize,CLSCTX_INPROC_SERVER,COINIT_MULTITHREADED},
    },
};
use winrust_ui::{
    core::App,frame::{Button,Cx,Frame,Id,Mods},
    gfx::{Align,Canvas,Font,Rect},
    widgets::{button::{button,Kind},look},
    window::{Options,run as run_window},
};

const MAX_DEVICES:usize=32;
const MAX_OBJECTS:usize=512;
const MAX_ID_UNITS:usize=4096;
const MAX_DEPTH:usize=32;
const BATCH:usize=16;
const PAGE:usize=7;

type WpdResult<T>=Result<T,String>;

fn api<T>(r:windows::core::Result<T>,operation:&str)->WpdResult<T>{
    r.map_err(|e|format!("{operation} failed (0x{:08X}). Check the device connection and permissions, then try again.",e.code().0 as u32))
}

// Each returned PWSTR is owned by the caller and must be released with
// CoTaskMemFree, including partially populated arrays on failure.
struct TaskStrings(Vec<PWSTR>);
impl TaskStrings{
    fn empty(n:usize)->Self{Self(vec![PWSTR(null_mut());n])}
    fn read(&self,i:usize)->Option<Vec<u16>>{
        let p=self.0.get(i)?.0;
        if p.is_null(){return None}
        // WPD promises a NUL-terminated allocated string. Do not accept
        // identifiers beyond our bound, empty strings or truncated IDs.
        for n in 0..=MAX_ID_UNITS{
            if unsafe{*p.add(n)}==0{
                let v=unsafe{std::slice::from_raw_parts(p,n)}.to_vec();
                return valid_id(&v).then_some(v)
            }
        }
        None
    }
    fn exact(&self,n:usize)->bool{
        n<=self.0.len()&&self.0[..n].iter().all(|p|!p.0.is_null())&&self.0[n..].iter().all(|p|p.0.is_null())
    }
}
impl Drop for TaskStrings{
    fn drop(&mut self){
        let mut freed=HashSet::new();
        for p in &self.0{
            if !p.0.is_null()&&freed.insert(p.0 as usize){unsafe{CoTaskMemFree(Some(p.0.cast()));}}
        }
    }
}
fn valid_id(id:&[u16])->bool{!id.is_empty()&&id.len()<=MAX_ID_UNITS&&!id.contains(&0)}
fn nul(id:&[u16])->Vec<u16>{id.iter().copied().chain([0]).collect()}
fn root_id()->Vec<u16>{"DEVICE".encode_utf16().collect()}

// Never use a provider-supplied display name as an identifier or a local path.
// Strip controls/newlines from the display only; original IDs remain untouched.
fn display_name(raw:&[u16],fallback:&str)->String{
    let s=String::from_utf16_lossy(raw);
    let cleaned:String=s.chars().filter(|c|!c.is_control()&&!matches!(*c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')).take(120).collect();
    if cleaned.trim().is_empty(){fallback.to_owned()}else{cleaned}
}
fn property_string(v:&IPortableDeviceValues,key:&windows::Win32::Foundation::PROPERTYKEY)->Option<Vec<u16>>{
    let p=unsafe{v.GetStringValue(key)}.ok()?;
    TaskStrings(vec![p]).read(0)
}

#[derive(Clone,Debug,PartialEq,Eq)]
enum ObjectKind{Device,Storage,Folder,File,Other}
impl ObjectKind{
    fn navigable(&self)->bool{matches!(self,Self::Device|Self::Storage|Self::Folder)}
    fn label(&self)->&'static str{
        match self{Self::Device=>"Portable device",Self::Storage=>"Storage",Self::Folder=>"Folder",Self::File=>"File",Self::Other=>"Device object (not browsable)"}
    }
}
fn classify(content:Option<GUID>,category:Option<GUID>)->ObjectKind{
    match content{
        Some(c) if c==WPD_CONTENT_TYPE_FOLDER=>ObjectKind::Folder,
        Some(c) if c==WPD_CONTENT_TYPE_FUNCTIONAL_OBJECT&&category==Some(WPD_FUNCTIONAL_CATEGORY_STORAGE)=>ObjectKind::Storage,
        Some(c) if c==WPD_CONTENT_TYPE_FUNCTIONAL_OBJECT=>ObjectKind::Other,
        Some(c) if [WPD_CONTENT_TYPE_GENERIC_FILE,WPD_CONTENT_TYPE_IMAGE,WPD_CONTENT_TYPE_AUDIO,WPD_CONTENT_TYPE_VIDEO,WPD_CONTENT_TYPE_DOCUMENT].contains(&c)=>ObjectKind::File,
        _=>ObjectKind::Other,
    }
}

#[derive(Clone,Debug)]
struct Entry{id:Vec<u16>,name:String,kind:ObjectKind,size:Option<u64>}
#[derive(Clone,Debug,PartialEq,Eq)]
struct DisplayRow{name:String,kind:ObjectKind,size:Option<u64>}
impl From<&Entry> for DisplayRow{
    fn from(e:&Entry)->Self{Self{name:e.name.clone(),kind:e.kind.clone(),size:e.size}}
}
struct Catalog{entries:Vec<Entry>,partial:bool}
impl Catalog{
    fn empty()->Self{Self{entries:Vec::new(),partial:false}}
}

fn discover()->WpdResult<Catalog>{
    let manager:IPortableDeviceManager=api(unsafe{CoCreateInstance(&PortableDeviceManager,None,CLSCTX_INPROC_SERVER)},"Portable device manager")?;
    api(unsafe{manager.RefreshDeviceList()},"Refresh devices")?;
    let mut count=0u32;
    api(unsafe{manager.GetDevices(null_mut(),&mut count)},"Count devices")?;
    if count==0{return Ok(Catalog::empty())}
    if count as usize>MAX_DEVICES{return Err("Too many portable devices to list safely. Disconnect unused devices, then refresh.".into())}
    let mut raw=TaskStrings::empty(count as usize);
    api(unsafe{manager.GetDevices(raw.0.as_mut_ptr(),&mut count)},"List devices")?;
    if !raw.exact(count as usize){return Err("The device list changed or is incomplete. Refresh and try again.".into())}
    let mut entries=Vec::new();
    let mut seen=HashSet::new();
    for i in 0..count as usize{
        let id=raw.read(i).ok_or("A device returned an invalid identifier. Refresh and try again.")?;
        if !seen.insert(id.clone()){return Err("A device was returned twice. Refresh and try again.".into())}
        let idw=nul(&id);
        let mut name=[0u16;512];
        let mut len=name.len() as u32;
        let ok=unsafe{manager.GetDeviceFriendlyName(PCWSTR(idw.as_ptr()),PWSTR(name.as_mut_ptr()),&mut len)}.is_ok();
        let title=if ok&&len as usize<=name.len(){
            name.iter().position(|&c|c==0).map(|n|display_name(&name[..n],"Unnamed portable device")).unwrap_or_else(||"Unnamed portable device".into())
        }else{"Unnamed portable device".into()};
        entries.push(Entry{id,name:title,kind:ObjectKind::Device,size:None});
    }
    Ok(Catalog{entries,partial:false})
}

struct Device(IPortableDevice);
impl Drop for Device{fn drop(&mut self){let _=unsafe{self.0.Close()};}}
impl Device{
    fn open(id:&[u16])->WpdResult<Self>{
        if !valid_id(id){return Err("Invalid device identifier.".into())}
        let client:IPortableDeviceValues=api(unsafe{CoCreateInstance(&PortableDeviceValues,None,CLSCTX_INPROC_SERVER)},"Create read-only client")?;
        unsafe{
            api(client.SetStringValue(&WPD_CLIENT_NAME,w!("WinRust Explorer")),"Set client name")?;
            api(client.SetUnsignedIntegerValue(&WPD_CLIENT_MAJOR_VERSION,1),"Set client version")?;
            api(client.SetUnsignedIntegerValue(&WPD_CLIENT_MINOR_VERSION,0),"Set client version")?;
            api(client.SetUnsignedIntegerValue(&WPD_CLIENT_REVISION,0),"Set client revision")?;
            api(client.SetUnsignedIntegerValue(&WPD_CLIENT_DESIRED_ACCESS,GENERIC_READ.0),"Request read-only access")?;
        }
        let device:IPortableDevice=api(unsafe{CoCreateInstance(&PortableDeviceFTM,None,CLSCTX_INPROC_SERVER)},"Create device session")?;
        let idw=nul(id);
        api(unsafe{device.Open(PCWSTR(idw.as_ptr()),&client)},"Open device read-only")?;
        Ok(Self(device))
    }

    fn children(&self,parent:&[u16])->WpdResult<Catalog>{
        if !valid_id(parent){return Err("Invalid device folder identifier.".into())}
        let parentw=nul(parent);
        let content=api(unsafe{self.0.Content()},"Read device content")?;
        let properties=api(unsafe{content.Properties()},"Read object properties")?;
        let keys:IPortableDeviceKeyCollection=api(unsafe{CoCreateInstance(&PortableDeviceKeyCollection,None,CLSCTX_INPROC_SERVER)},"Create property query")?;
        for k in [&WPD_OBJECT_ID,&WPD_OBJECT_PARENT_ID,&WPD_OBJECT_NAME,&WPD_OBJECT_ORIGINAL_FILE_NAME,&WPD_OBJECT_CONTENT_TYPE,&WPD_FUNCTIONAL_OBJECT_CATEGORY,&WPD_OBJECT_SIZE]{
            api(unsafe{keys.Add(k)},"Add property query")?;
        }
        let objects=api(unsafe{content.EnumObjects(0,PCWSTR(parentw.as_ptr()),None)},"Enumerate folder")?;
        let mut out=Catalog::empty();
        let mut seen=HashSet::new();
        let mut examined=0usize;
        while examined<MAX_OBJECTS{
            let mut raw=TaskStrings::empty(BATCH.min(MAX_OBJECTS-examined));
            let mut fetched=0u32;
            let hr=unsafe{objects.Next(&mut raw.0,&mut fetched)};
            api(hr.ok(),"Enumerate folder items")?;
            let count=fetched as usize;
            if !raw.exact(count)||count==0&&hr.0!=1{return Err("The provider returned an incomplete object list. Reopen the device and try again.".into())}
            examined+=count;
            for i in 0..count{
                let Some(id)=raw.read(i)else{out.partial=true;continue};
                if id.as_slice()==parent||!seen.insert(id.clone()){out.partial=true;continue}
                let idw=nul(&id);
                let Ok(v)=(unsafe{properties.GetValues(PCWSTR(idw.as_ptr()),&keys)})else{out.partial=true;continue};
                // Omit objects whose identity or immediate parent can't be confirmed.
                if property_string(&v,&WPD_OBJECT_ID).as_deref()!=Some(id.as_slice())
                    ||property_string(&v,&WPD_OBJECT_PARENT_ID).as_deref()!=Some(parent){
                    out.partial=true;continue
                }
                let kind=classify(unsafe{v.GetGuidValue(&WPD_OBJECT_CONTENT_TYPE)}.ok(),unsafe{v.GetGuidValue(&WPD_FUNCTIONAL_OBJECT_CATEGORY)}.ok());
                if kind==ObjectKind::Other{out.partial=true;}
                let name=property_string(&v,&WPD_OBJECT_ORIGINAL_FILE_NAME).or_else(||property_string(&v,&WPD_OBJECT_NAME))
                    .map(|name|display_name(&name,"Unnamed object")).unwrap_or_else(||"Unnamed object".into());
                let size=if kind==ObjectKind::File{unsafe{v.GetUnsignedLargeIntegerValue(&WPD_OBJECT_SIZE)}.ok()}else{None};
                out.entries.push(Entry{id,name,kind,size});
            }
            if hr.0==1{break}
            if count<raw.0.len(){out.partial=true;break}
            if examined==MAX_OBJECTS{out.partial=true;}
        }
        // Navigable objects first; names are display data only.
        out.entries.sort_by(|a,b|b.kind.navigable().cmp(&a.kind.navigable()).then_with(||a.name.to_lowercase().cmp(&b.name.to_lowercase())).then_with(||a.id.cmp(&b.id)));
        Ok(out)
    }
}

#[derive(Debug)]
enum Request{Devices,Refresh,Back,Open{revision:u64,index:usize}}
#[derive(Clone,Debug)]
struct Snapshot{revision:u64,trail:Vec<String>,rows:Vec<DisplayRow>,partial:bool}
impl Snapshot{
    fn empty()->Self{Self{revision:0,trail:Vec::new(),rows:Vec::new(),partial:false}}
}
#[derive(Clone)]
struct Folder{id:Vec<u16>,name:String}
struct Session{device:Device,stack:Vec<Folder>}
struct Browser{session:Option<Session>,catalog:Catalog,revision:u64}
impl Browser{
    fn new()->Self{Self{session:None,catalog:Catalog::empty(),revision:0}}
    fn reset(&mut self){
        self.session=None;
        self.catalog=Catalog::empty();
    }
    fn load_devices(&mut self)->WpdResult<()>{
        self.reset();
        self.catalog=discover()?;
        Ok(())
    }
    fn open_row(&mut self,revision:u64,index:usize)->WpdResult<()>{
        if revision!=self.revision{return Err("The listing changed. Refresh and select again.".into())}
        let entry=self.catalog.entries.get(index).filter(|e|e.kind.navigable()).cloned().ok_or("This item is not a browsable device or folder.")?;
        if let Some(s)=self.session.as_mut(){
            if !may_descend(&s.stack,&entry.id){return Err("This folder is already in the current path, or the navigation limit was reached.".into())}
            let catalog=s.device.children(&entry.id)?;
            s.stack.push(Folder{id:entry.id,name:entry.name});
            self.catalog=catalog;
        }else{
            if entry.kind!=ObjectKind::Device{return Err("The device listing changed.".into())}
            let device=Device::open(&entry.id)?;
            let id=root_id();
            let catalog=device.children(&id)?;
            self.session=Some(Session{device,stack:vec![Folder{id,name:entry.name}]});
            self.catalog=catalog;
        }
        Ok(())
    }
    fn refresh(&mut self)->WpdResult<()>{
        if let Some(s)=self.session.as_ref(){
            let parent=&s.stack.last().ok_or("The device folder is unavailable.")?.id;
            self.catalog=s.device.children(parent)?;
            Ok(())
        }else{self.load_devices()}
    }
    fn back(&mut self)->WpdResult<()>{
        if let Some(s)=self.session.as_mut(){
            if s.stack.len()>1{
                s.stack.pop();
                return self.refresh()
            }
        }
        self.load_devices()
    }
    fn handle(&mut self,request:Request)->WpdResult<Snapshot>{
        let result=match request{
            Request::Devices=>self.load_devices(),Request::Refresh=>self.refresh(),Request::Back=>self.back(),
            Request::Open{revision,index}=>self.open_row(revision,index),
        };
        self.revision=self.revision.wrapping_add(1);
        if let Err(e)=result{self.reset();return Err(e)}
        Ok(Snapshot{
            revision:self.revision,
            trail:self.session.as_ref().map(|s|s.stack.iter().map(|p|p.name.clone()).collect()).unwrap_or_default(),
            rows:self.catalog.entries.iter().map(DisplayRow::from).collect(),
            partial:self.catalog.partial,
        })
    }
}
fn may_descend(stack:&[Folder],id:&[u16])->bool{
    valid_id(id)&&stack.len()<MAX_DEPTH&&!stack.iter().any(|p|p.id.as_slice()==id)
}

static BROWSER_OPEN:AtomicBool=AtomicBool::new(false);
static WORKER_ACTIVE:AtomicBool=AtomicBool::new(false);
struct Flag(&'static AtomicBool);
impl Flag{
    fn acquire(flag:&'static AtomicBool)->Option<Self>{
        if flag.swap(true,Ordering::AcqRel){None}else{Some(Self(flag))}
    }
}
impl Drop for Flag{fn drop(&mut self){self.0.store(false,Ordering::Release);}}
struct ComApartment;
impl ComApartment{
    fn new()->WpdResult<Self>{
        api(unsafe{CoInitializeEx(None,COINIT_MULTITHREADED)}.ok(),"Initialize portable device worker")?;
        Ok(Self)
    }
}
impl Drop for ComApartment{fn drop(&mut self){unsafe{CoUninitialize();}}}

const DONE:u32=0x8000+93;
fn worker(hwnd:isize,commands:Receiver<Request>,results:Sender<WpdResult<Snapshot>>,_guard:Flag){
    let apartment=match ComApartment::new(){
        Ok(a)=>a,
        Err(e)=>{let _=results.send(Err(e));winrust_ui::window::post(hwnd,DONE,0,0);return}
    };
    let mut browser=Browser::new();
    while let Ok(request)=commands.recv(){
        let response=browser.handle(request);
        if results.send(response).is_err(){break}
        // Only a wake-up message: no raw pointer can be leaked to a closed or reused HWND.
        winrust_ui::window::post(hwnd,DONE,0,0);
    }
    drop(browser);
    drop(apartment);
}

const CLOSE:Id=10;
const DEVICES:Id=11;
const REFRESH:Id=12;
const BACK:Id=13;
const PREV:Id=14;
const NEXT:Id=15;
const STATUS:Id=16;
const ROW:Id=30;

struct DeviceDialog{
    hwnd:isize,tx:Option<Sender<Request>>,rx:Option<Receiver<WpdResult<Snapshot>>>,
    snapshot:Snapshot,page:usize,busy:bool,error:String,
}
impl DeviceDialog{
    fn new()->Self{Self{hwnd:0,tx:None,rx:None,snapshot:Snapshot::empty(),page:0,busy:false,error:String::new()}}
    fn start_worker(&mut self){
        let Some(guard)=Flag::acquire(&WORKER_ACTIVE)else{self.error="A previous device request is still running. Close and reopen when it has finished.".into();return};
        let (tx,commands)=mpsc::channel();
        let (results,rx)=mpsc::channel();
        let hwnd=self.hwnd;
        if std::thread::Builder::new().name("wpd-browser".into()).spawn(move||worker(hwnd,commands,results,guard)).is_err(){
            self.error="Could not start the portable device worker.".into();return
        }
        self.tx=Some(tx);self.rx=Some(rx);
        self.request(Request::Devices);
    }
    fn request(&mut self,request:Request){
        if self.busy{return}
        self.error.clear();
        if self.tx.as_ref().is_some_and(|tx|tx.send(request).is_ok()){
            self.busy=true;
        }else{
            self.error="The device worker is unavailable. Close and reopen this window.".into();
            self.snapshot=Snapshot::empty();self.page=0;
        }
    }
    fn pages(&self)->usize{self.snapshot.rows.len().div_ceil(PAGE).max(1)}
    fn open_index(&self,id:Id)->Option<usize>{
        let item=id.checked_sub(ROW)? as usize;
        if self.busy||item>=PAGE{return None}
        let index=self.page.checked_mul(PAGE)?.checked_add(item)?;
        self.snapshot.rows.get(index).filter(|r|r.kind.navigable()).map(|_|index)
    }
    fn finished(&mut self){
        let Some(rx)=self.rx.as_ref()else{return};
        match rx.try_recv(){
            Ok(result)=>{
                self.busy=false;self.page=0;
                match result{Ok(s)=>{self.snapshot=s;self.error.clear();},Err(e)=>{self.snapshot=Snapshot::empty();self.error=e;}}
            }
            Err(mpsc::TryRecvError::Disconnected)=>{
                self.busy=false;self.page=0;self.snapshot=Snapshot::empty();self.error="The portable device worker stopped. Close and reopen this window.".into();
            }
            Err(mpsc::TryRecvError::Empty)=>{}
        }
    }
}
impl App for DeviceDialog{
    fn title(&self)->String{"Portable devices".into()}
    fn popup(&self)->bool{true}
    fn caption_height(&self)->f32{0.0}
    fn min_size(&self)->(f32,f32){(660.0,506.0)}
    fn start(&mut self,hwnd:isize){self.hwnd=hwnd;self.start_worker();}
    fn draw(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>){
        let(w,h)=f.size;
        c.fill(Rect::new(0.0,0.0,w,h),0.0,look::WELL);
        c.text_fit("Portable devices",Rect::new(20.0,12.0,w-40.0,34.0),Font::new(23.0,600),look::T1,Align::Start);
        c.text_fit("Browse photos, storage and folders over WPD · read-only",Rect::new(20.0,48.0,w-40.0,22.0),look::BODY,look::T2,Align::Start);
        if !self.busy&&self.tx.is_some(){
            button(c,f,DEVICES,Rect::new(20.0,80.0,104.0,30.0),"Devices",Kind::Quiet);
            if !self.snapshot.trail.is_empty(){button(c,f,BACK,Rect::new(132.0,80.0,80.0,30.0),"Back",Kind::Quiet);}
            button(c,f,REFRESH,Rect::new(w-120.0,80.0,100.0,30.0),"Refresh",Kind::Quiet);
        }
        let trail=if self.snapshot.trail.is_empty(){"Connected devices".into()}else{self.snapshot.trail.join("  /  ")};
        c.text_fit(&trail,Rect::new(20.0,118.0,w-40.0,25.0),Font::new(16.0,600),look::T1,Align::Start);
        if self.busy{
            c.text_fit("Reading the device… You can close this window while waiting.",Rect::new(20.0,158.0,w-40.0,30.0),look::BODY,look::T2,Align::Start);
        }else if !self.error.is_empty(){
            let area=Rect::new(20.0,158.0,w-40.0,36.0);
            f.item(STATUS,area);f.tip(self.error.clone());
            c.text_fit(&self.error,area,look::BODY,look::T1,Align::Start);
            c.text_fit("Select Devices or Refresh to retry. Close if the provider is unavailable.",Rect::new(20.0,202.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);
        }else if self.snapshot.rows.is_empty(){
            let empty=if self.snapshot.partial{"No verified items; provider results may be incomplete."}else if self.snapshot.trail.is_empty(){"No portable devices found."}else{"This folder has no reported items."};
            c.text_fit(empty,Rect::new(20.0,158.0,w-40.0,30.0),look::BODY,look::T2,Align::Start);
            if self.snapshot.trail.is_empty()&&!self.snapshot.partial{
                c.text_fit("Unlock your phone and select File transfer or Photo transfer, then Refresh.",Rect::new(20.0,192.0,w-40.0,30.0),look::BODY,look::T2,Align::Start);
            }
        }else{
            for(i,r)in self.snapshot.rows.iter().skip(self.page*PAGE).take(PAGE).enumerate(){
                let row=Rect::new(20.0,150.0+i as f32*41.0,w-40.0,38.0);
                if r.kind.navigable(){
                    let hot=f.focusable(ROW+i as Id,row);
                    f.hand();f.tip(r.name.clone());
                    c.fill(row,7.0,look::CARD.fade(0.5+0.5*hot.hover));
                    if hot.focus{c.ring(row,7.0,2.0,look::focus_ring());}
                }
                let detail=match r.size{Some(n)=>format!("{} · {} bytes",r.kind.label(),n),None=>r.kind.label().into()};
                c.text_fit(&r.name,Rect::new(row.x+12.0,row.y,row.w-220.0,row.h),look::BODY,look::T1,Align::Start);
                c.text_fit(&detail,Rect::new(row.x+row.w-207.0,row.y,181.0,row.h),Font::new(12.0,400),look::T2,Align::End);
                if r.kind.navigable(){c.text("›",Rect::new(row.x+row.w-22.0,row.y,18.0,row.h),look::BODY,look::T2,Align::Center);}
            }
        }
        if !self.busy&&self.error.is_empty(){
            let status=format!("{} item(s){}",self.snapshot.rows.len(),if self.snapshot.partial{" · incomplete/limited listing"}else{""});
            c.text_fit(&status,Rect::new(20.0,h-66.0,w-40.0,20.0),look::BODY,look::T2,Align::Start);
            if self.page>0{button(c,f,PREV,Rect::new(20.0,h-38.0,94.0,28.0),"Previous",Kind::Quiet);}
            if self.page+1<self.pages(){button(c,f,NEXT,Rect::new(122.0,h-38.0,94.0,28.0),"Next",Kind::Quiet);}
            if self.pages()>1{c.text(&format!("Page {} of {}",self.page+1,self.pages()),Rect::new(224.0,h-38.0,160.0,28.0),look::BODY,look::T2,Align::Start);}
        }
        button(c,f,CLOSE,Rect::new(w-120.0,h-38.0,100.0,28.0),"Close",Kind::Quiet);
    }
    fn click(&mut self,id:Id,b:Button,_:f32,_:f32,cx:&mut Cx){
        if b!=Button::Left{return}
        if id==CLOSE{cx.close_window();return}
        if self.busy{return}
        match id{
            DEVICES=>self.request(Request::Devices),
            REFRESH=>self.request(Request::Refresh),
            BACK if !self.snapshot.trail.is_empty()=>self.request(Request::Back),
            PREV=>self.page=self.page.saturating_sub(1),
            NEXT if self.page+1<self.pages()=>self.page+=1,
            _=>{if let Some(index)=self.open_index(id){
                self.request(Request::Open{revision:self.snapshot.revision,index});
            }}
        }
        cx.invalidate();
    }
    fn key(&mut self,vk:u32,_:Mods,cx:&mut Cx)->bool{
        if vk==0x1b{cx.close_window();true}
        else if vk==0x74&&!self.busy{self.request(Request::Refresh);cx.invalidate();true}
        else{false}
    }
    fn message(&mut self,msg:u32,_:usize,_:isize,cx:&mut Cx){
        if msg==DONE{self.finished();cx.invalidate();}
    }
}

pub(crate) fn show(owner:isize){
    let Some(_guard)=Flag::acquire(&BROWSER_OPEN)else{
        crate::fm::live::post_boxed(owner,crate::fm::live::MSG_SAY,"Portable devices is already open.".to_owned());
        return
    };
    let _=run_window(Box::new(DeviceDialog::new()),Options{class:"WinRustPortableDevices",size:(720.0,520.0),icon:0,place_file:None});
}

#[cfg(test)]
mod tests{
    use super::*;

    #[test]
    fn wpd_ids_are_opaque_not_filesystem_paths(){
        let id:Vec<u16>=r"object/ID:?\123".encode_utf16().collect();
        assert!(valid_id(&id));
        assert_eq!(nul(&id),id.iter().copied().chain([0]).collect::<Vec<_>>());
        assert!(!valid_id(&[]));
        assert!(!valid_id(&[1,0,2]));
        assert!(!valid_id(&vec![1;MAX_ID_UNITS+1]));
        assert_eq!(display_name(&"A\nB\u{202e}C".encode_utf16().collect::<Vec<_>>(),"none"),"ABC");
    }

    #[test]
    fn only_folders_and_storage_functional_objects_are_browsable(){
        assert_eq!(classify(Some(WPD_CONTENT_TYPE_FOLDER),None),ObjectKind::Folder);
        assert_eq!(classify(Some(WPD_CONTENT_TYPE_FUNCTIONAL_OBJECT),Some(WPD_FUNCTIONAL_CATEGORY_STORAGE)),ObjectKind::Storage);
        assert_eq!(classify(Some(WPD_CONTENT_TYPE_FUNCTIONAL_OBJECT),None),ObjectKind::Other);
        assert!(!classify(Some(WPD_CONTENT_TYPE_GENERIC_FILE),None).navigable());
        assert!(!classify(None,None).navigable());
    }

    #[test]
    fn depth_and_cycles_are_rejected_before_navigation(){
        let root=Folder{id:root_id(),name:"phone".into()};
        assert!(!may_descend(&[root.clone()],&root.id));
        assert!(may_descend(&[root.clone()],[65u16].as_slice()));
        assert!(!may_descend(&vec![root;MAX_DEPTH],[65u16].as_slice()));
    }

    #[test]
    fn visible_page_index_never_opens_files_or_stale_busy_rows(){
        let mut dialog=DeviceDialog::new();
        dialog.snapshot.rows=(0..PAGE+2).map(|i|DisplayRow{name:format!("item {i}"),kind:if i==PAGE{ObjectKind::File}else{ObjectKind::Folder},size:None}).collect();
        assert_eq!(dialog.pages(),2);
        assert_eq!(dialog.open_index(ROW),Some(0));
        dialog.page=1;
        assert_eq!(dialog.open_index(ROW),None);
        assert_eq!(dialog.open_index(ROW+1),Some(PAGE+1));
        assert_eq!(dialog.open_index(ROW+2),None);
        dialog.busy=true;
        assert_eq!(dialog.open_index(ROW+1),None);
    }

    #[test]
    fn stale_selection_does_not_open_a_device_session(){
        let mut browser=Browser::new();
        browser.revision=4;
        browser.catalog.entries.push(Entry{id:vec![65],name:"phone".into(),kind:ObjectKind::Device,size:None});
        assert!(browser.handle(Request::Open{revision:3,index:0}).is_err());
        assert!(browser.session.is_none()&&browser.catalog.entries.is_empty());
    }

    #[test]
    fn closed_worker_guard_does_not_release_another_workers_slot(){
        static FLAG:AtomicBool=AtomicBool::new(false);
        let guard=Flag::acquire(&FLAG).unwrap();
        assert!(Flag::acquire(&FLAG).is_none());
        assert!(FLAG.load(Ordering::Acquire));
        drop(guard);
        assert!(!FLAG.load(Ordering::Acquire));
    }
}
