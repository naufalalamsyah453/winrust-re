//! Read-only Windows Portable Devices browser (MTP/PTP and other WPD providers).
//! WPD object IDs are opaque, session-scoped UTF-16 identifiers, not file paths.
//! All COM interfaces and the connection stay on one dedicated worker.
//! Copy-out reads and verifies the default resource without modifying device objects.
use std::{
    collections::HashSet,
    ptr::null_mut,
    path::PathBuf,
    io::{self,Read,Write,Seek,SeekFrom},
    sync::{Arc,atomic::{AtomicBool,AtomicU8,AtomicU64,Ordering},mpsc::{self,Receiver,Sender}},
};
use windows::{
    core::{GUID,PCWSTR,PWSTR,w},
    Win32::{
        Devices::PortableDevices::*,
        Foundation::GENERIC_READ,
        System::Com::{CoCreateInstance,CoInitializeEx,CoTaskMemFree,CoUninitialize,CLSCTX_INPROC_SERVER,COINIT_MULTITHREADED,IStream,STGM_READ},
    },
};
use winrust_ui::{
    core::App,frame::{Button,Cx,Frame,Id,Mods},
    gfx::{Align,Canvas,Font,Rect},
    widgets::{button::{button,Kind},look,picker::{Picker,Mode,Choice}},
    window::{Options,run as run_window},
};

const MAX_DEVICES:usize=32;
const MAX_OBJECTS:usize=512;
const MAX_ID_UNITS:usize=4096;
const MAX_DEPTH:usize=32;
const BATCH:usize=16;
const PAGE:usize=7;
const MAX_COPY_BYTES:u64=16*1024*1024*1024;
const COPY_CHUNK:usize=256*1024;
use crate::jobs::{ExclusiveSlot,device_export::Target};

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

#[derive(Clone,Debug,PartialEq,Eq)]
struct SourceStamp{id:Vec<u16>,parent:Vec<u16>,persistent:Vec<u16>,name:String,size:u64,content:GUID}

fn source_stamp(v:&IPortableDeviceValues,id:&[u16],parent:&[u16])->Option<SourceStamp>{
    if property_string(v,&WPD_OBJECT_ID).as_deref()!=Some(id)||property_string(v,&WPD_OBJECT_PARENT_ID).as_deref()!=Some(parent){return None}
    let content=unsafe{v.GetGuidValue(&WPD_OBJECT_CONTENT_TYPE)}.ok()?;
    if classify(Some(content),None)!=ObjectKind::File{return None}
    let name=String::from_utf16(&property_string(v,&WPD_OBJECT_ORIGINAL_FILE_NAME)?).ok()?;
    if !crate::jobs::device_export::valid_leaf(&name){return None}
    let size=unsafe{v.GetUnsignedLargeIntegerValue(&WPD_OBJECT_SIZE)}.ok()?;
    if size>MAX_COPY_BYTES{return None}
    Some(SourceStamp{id:id.to_vec(),parent:parent.to_vec(),persistent:property_string(v,&WPD_OBJECT_PERSISTENT_UNIQUE_ID)?,name,size,content})
}

#[derive(Clone,Debug)]
struct Entry{id:Vec<u16>,name:String,kind:ObjectKind,size:Option<u64>,copy:Option<SourceStamp>}
#[derive(Clone,Debug,PartialEq,Eq)]
struct DisplayRow{name:String,kind:ObjectKind,size:Option<u64>,copyable:bool}
impl From<&Entry> for DisplayRow{
    fn from(e:&Entry)->Self{Self{name:e.name.clone(),kind:e.kind.clone(),size:e.size,copyable:e.copy.is_some()}}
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
        entries.push(Entry{id,name:title,kind:ObjectKind::Device,size:None,copy:None});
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

    fn check_source(&self,expected:&SourceStamp)->WpdResult<()>{
        let content=api(unsafe{self.0.Content()},"Read source content")?;
        let properties=api(unsafe{content.Properties()},"Read source properties")?;
        let keys:IPortableDeviceKeyCollection=api(unsafe{CoCreateInstance(&PortableDeviceKeyCollection,None,CLSCTX_INPROC_SERVER)},"Create source query")?;
        for k in [&WPD_OBJECT_ID,&WPD_OBJECT_PARENT_ID,&WPD_OBJECT_PERSISTENT_UNIQUE_ID,&WPD_OBJECT_ORIGINAL_FILE_NAME,&WPD_OBJECT_CONTENT_TYPE,&WPD_OBJECT_SIZE]{
            api(unsafe{keys.Add(k)},"Add source query")?;
        }
        let idw=nul(&expected.id);
        let values=api(unsafe{properties.GetValues(PCWSTR(idw.as_ptr()),&keys)},"Recheck source identity")?;
        if source_stamp(&values,&expected.id,&expected.parent).as_ref()!=Some(expected){return Err("The selected device file or its metadata changed. Refresh and review again.".into())}
        Ok(())
    }

    fn resource(&self,source:&SourceStamp)->WpdResult<ResourceReader>{
        let content=api(unsafe{self.0.Content()},"Open file content")?;
        let resources=api(unsafe{content.Transfer()},"Open default resource")?;
        let idw=nul(&source.id);
        let mut optimal=0u32;
        let mut stream=None;
        api(unsafe{resources.GetStream(PCWSTR(idw.as_ptr()),&WPD_RESOURCE_DEFAULT,STGM_READ.0 as u32,&mut optimal,&mut stream)},"Open file data read-only")?;
        Ok(ResourceReader{stream:stream.ok_or("No file data stream was returned.")?,_resources:resources})
    }

    fn copy_out(&self,plan:&CopyPlan,p:&TransferProgress)->WpdResult<String>{
        p.check()?;
        self.check_source(&plan.source)?;
        let mut reader=self.resource(&plan.source)?;
        p.check()?;
        let mut stage=plan.target.begin()?;
        let result=(||->WpdResult<()>{
            copy_exact(&mut reader,&mut stage.file,plan.source.size,p)?;
            drop(reader);
            stage.file.sync_all().map_err(|e|format!("Flush failed: {e}"))?;
            p.check()?;
            self.check_source(&plan.source)?;
            p.verifying.store(true,Ordering::Release);
            let mut second=self.resource(&plan.source)?;
            stage.file.seek(SeekFrom::Start(0)).map_err(|e|format!("Readback seek failed: {e}"))?;
            verify_exact(&mut second,&mut stage.file,plan.source.size,p)?;
            drop(second);
            self.check_source(&plan.source)?;
            p.begin_finalize()?;
            Ok(())
        })();
        if let Err(e)=result{return Err(format!("{e} Incomplete/unpublished data retained at {}.",plan.target.partial_path.display()))}
        stage.publish(plan.source.size)?;
        Ok(format!("Copied and byte-verified {} bytes to {}. WinRust did not modify the device source.",plan.source.size,plan.target.final_path.display()))
    }

    fn children(&self,parent:&[u16])->WpdResult<Catalog>{
        if !valid_id(parent){return Err("Invalid device folder identifier.".into())}
        let parentw=nul(parent);
        let content=api(unsafe{self.0.Content()},"Read device content")?;
        let properties=api(unsafe{content.Properties()},"Read object properties")?;
        let keys:IPortableDeviceKeyCollection=api(unsafe{CoCreateInstance(&PortableDeviceKeyCollection,None,CLSCTX_INPROC_SERVER)},"Create property query")?;
        for k in [&WPD_OBJECT_ID,&WPD_OBJECT_PARENT_ID,&WPD_OBJECT_NAME,&WPD_OBJECT_ORIGINAL_FILE_NAME,&WPD_OBJECT_CONTENT_TYPE,&WPD_FUNCTIONAL_OBJECT_CATEGORY,&WPD_OBJECT_SIZE,&WPD_OBJECT_PERSISTENT_UNIQUE_ID]{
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
                let copy=if kind==ObjectKind::File{source_stamp(&v,&id,parent)}else{None};
                out.entries.push(Entry{id,name,kind,size,copy});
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

struct ResourceReader{stream:IStream,_resources:IPortableDeviceResources}
impl Read for ResourceReader{
    fn read(&mut self,buf:&mut [u8])->io::Result<usize>{
        if buf.is_empty(){return Ok(0)}
        let len=buf.len().min(u32::MAX as usize);
        let mut got=0u32;
        let hr=unsafe{self.stream.Read(buf.as_mut_ptr().cast(),len as u32,Some(&mut got))};
        hr.ok().map_err(|e|io::Error::other(format!("Device stream read failed: 0x{:08X}",e.code().0 as u32)))?;
        if got as usize>len||got==0&&hr.0==0{return Err(io::Error::other("Invalid device stream length"))}
        Ok(got as usize)
    }
}
const RUNNING:u8=0;
const CANCELLED:u8=1;
const FINALIZING:u8=2;
struct TransferProgress{total:u64,written:AtomicU64,verified:AtomicU64,verifying:AtomicBool,state:AtomicU8}
impl TransferProgress{
    fn new(total:u64)->Self{Self{total,written:AtomicU64::new(0),verified:AtomicU64::new(0),verifying:AtomicBool::new(false),state:AtomicU8::new(RUNNING)}}
    fn cancel(&self)->bool{self.state.compare_exchange(RUNNING,CANCELLED,Ordering::AcqRel,Ordering::Acquire).is_ok()}
    fn check(&self)->WpdResult<()>{
        if self.state.load(Ordering::Acquire)==RUNNING{Ok(())}else{Err("Copy-out canceled before final publication.".into())}
    }
    fn begin_finalize(&self)->WpdResult<()>{
        self.state.compare_exchange(RUNNING,FINALIZING,Ordering::AcqRel,Ordering::Acquire).map(|_|()).map_err(|_|"Copy-out canceled before final publication.".into())
    }
}
fn check_eof(reader:&mut impl Read,p:&TransferProgress)->WpdResult<()>{
    p.check()?;
    let mut extra=[0u8;1];
    if reader.read(&mut extra).map_err(|e|format!("Stream end check failed: {e}"))?!=0{return Err("Resource is longer than the reviewed size.".into())}
    p.check()
}
fn copy_exact(reader:&mut impl Read,writer:&mut impl Write,size:u64,p:&TransferProgress)->WpdResult<()>{
    let mut remaining=size;
    let mut buffer=vec![0u8;COPY_CHUNK];
    while remaining>0{
        p.check()?;
        let want=remaining.min(buffer.len() as u64) as usize;
        let n=reader.read(&mut buffer[..want]).map_err(|e|format!("Device read failed: {e}"))?;
        if n==0||n>want{return Err("Resource ended before the reviewed size or returned invalid data.".into())}
        p.check()?;
        writer.write_all(&buffer[..n]).map_err(|e|format!("Local write failed: {e}"))?;
        remaining-=n as u64;
        p.written.fetch_add(n as u64,Ordering::Release);
    }
    check_eof(reader,p)
}
fn verify_exact(remote:&mut impl Read,local:&mut impl Read,size:u64,p:&TransferProgress)->WpdResult<()>{
    let mut remaining=size;
    let mut device_data=vec![0u8;COPY_CHUNK];
    let mut local_data=vec![0u8;COPY_CHUNK];
    while remaining>0{
        p.check()?;
        let want=remaining.min(device_data.len() as u64) as usize;
        let n=remote.read(&mut device_data[..want]).map_err(|e|format!("Verification device read failed: {e}"))?;
        if n==0||n>want{return Err("Verification resource length changed.".into())}
        p.check()?;
        local.read_exact(&mut local_data[..n]).map_err(|e|format!("Verification local read failed: {e}"))?;
        if device_data[..n]!=local_data[..n]{return Err("Byte verification found different content.".into())}
        remaining-=n as u64;
        p.verified.fetch_add(n as u64,Ordering::Release);
    }
    check_eof(remote,p)?;
    check_eof(local,p)
}
struct CopyPlan{token:u64,source:SourceStamp,target:Target}
#[derive(Clone,Debug)]
struct CopyPreview{token:u64,name:String,size:u64,final_path:PathBuf,partial_path:PathBuf}
enum Request{
    Devices,Refresh,Back,Open{revision:u64,index:usize},
    PrepareCopy{revision:u64,index:usize,folder:PathBuf},
    Export{token:u64,progress:Arc<TransferProgress>,slot:ExclusiveSlot},
    DiscardReview,
}
enum Response{Listing(WpdResult<Snapshot>),Review(WpdResult<CopyPreview>),Export(WpdResult<String>)}
#[derive(Clone,Debug)]
struct Snapshot{revision:u64,trail:Vec<String>,rows:Vec<DisplayRow>,partial:bool}
impl Snapshot{
    fn empty()->Self{Self{revision:0,trail:Vec::new(),rows:Vec::new(),partial:false}}
}
#[derive(Clone)]
struct Folder{id:Vec<u16>,name:String}
struct Session{device:Device,stack:Vec<Folder>}
struct Browser{session:Option<Session>,catalog:Catalog,revision:u64,pending:Option<CopyPlan>,last_token:u64}
impl Browser{
    fn new()->Self{Self{session:None,catalog:Catalog::empty(),revision:0,pending:None,last_token:0}}
    fn reset(&mut self){
        self.pending=None;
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
    fn prepare_copy(&mut self,revision:u64,index:usize,folder:PathBuf)->WpdResult<CopyPreview>{
        self.pending=None;
        if revision!=self.revision{return Err("The listing changed before review. Refresh the device.".into())}
        let source=self.catalog.entries.get(index).and_then(|e|e.copy.clone()).ok_or("This file has no verifiable export identity, name or size.")?;
        let session=self.session.as_ref().ok_or("No device session is open.")?;
        if session.stack.last().map(|f|&f.id)!=Some(&source.parent){return Err("The selected folder changed.".into())}
        session.device.check_source(&source)?;
        let target=Target::review(&folder,&source.name)?;
        self.last_token=self.last_token.checked_add(1).ok_or("Review limit reached. Reopen the device browser.")?;
        let token=self.last_token;
        let preview=CopyPreview{token,name:source.name.clone(),size:source.size,final_path:target.final_path.clone(),partial_path:target.partial_path.clone()};
        self.pending=Some(CopyPlan{token,source,target});
        Ok(preview)
    }
    fn export(&mut self,token:u64,progress:Arc<TransferProgress>,_slot:ExclusiveSlot)->WpdResult<String>{
        let plan=self.pending.take().filter(|p|p.token==token).ok_or("The copy review expired. Review again.")?;
        if progress.total!=plan.source.size{return Err("The reviewed resource size changed.".into())}
        let session=self.session.as_ref().ok_or("The device session closed.")?;
        if session.stack.last().map(|f|&f.id)!=Some(&plan.source.parent){return Err("The selected folder changed.".into())}
        session.device.copy_out(&plan,&progress)
    }
    fn snapshot(&self)->Snapshot{
        Snapshot{
            revision:self.revision,
            trail:self.session.as_ref().map(|s|s.stack.iter().map(|p|p.name.clone()).collect()).unwrap_or_default(),
            rows:self.catalog.entries.iter().map(DisplayRow::from).collect(),
            partial:self.catalog.partial,
        }
    }
    fn handle(&mut self,request:Request)->WpdResult<Snapshot>{
        self.pending=None;
        let result=match request{
            Request::Devices=>self.load_devices(),Request::Refresh=>self.refresh(),Request::Back=>self.back(),
            Request::Open{revision,index}=>self.open_row(revision,index),
            _=>Err("Invalid listing request.".into()),
        };
        self.revision=self.revision.wrapping_add(1);
        if let Err(e)=result{self.reset();return Err(e)}
        Ok(self.snapshot())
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
fn worker(hwnd:isize,owner:isize,commands:Receiver<Request>,results:Sender<Response>,_guard:Flag){
    let apartment=match ComApartment::new(){
        Ok(a)=>a,
        Err(e)=>{let _=results.send(Response::Listing(Err(e)));winrust_ui::window::post(hwnd,DONE,0,0);return}
    };
    let mut browser=Browser::new();
    while let Ok(request)=commands.recv(){
        let response=match request{
            Request::PrepareCopy{revision,index,folder}=>Response::Review(browser.prepare_copy(revision,index,folder)),
            Request::Export{token,progress,slot}=>Response::Export(browser.export(token,progress,slot)),
            Request::DiscardReview=>{browser.pending=None;Response::Listing(Ok(browser.snapshot()))}
            other=>Response::Listing(browser.handle(other)),
        };
        if let Response::Export(result)=&response{
            let status=match result{Ok(text)|Err(text)=>text.clone()};
            crate::fm::live::post_boxed(owner,crate::fm::live::MSG_SAY,status);
            if result.is_ok(){winrust_ui::window::post(owner,crate::fm::live::MSG_RELOAD,0,0);}
        }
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
const COPY_ROW:Id=50;
const REVIEW_CANCEL:Id=70;
const REVIEW_GO:Id=71;
const CANCEL_COPY:Id=72;
const CANCEL_CLOSE:Id=73;

struct DeviceDialog{
    hwnd:isize,owner:isize,tx:Option<Sender<Request>>,rx:Option<Receiver<Response>>,
    snapshot:Snapshot,page:usize,busy:bool,error:String,status:String,
    near:Option<PathBuf>,picker:Option<Picker>,pick_source:Option<(u64,usize)>,
    review:Option<CopyPreview>,review_fitted:bool,progress:Option<Arc<TransferProgress>>,allow_close:bool,
}
impl DeviceDialog{
    fn new()->Self{Self{hwnd:0,owner:0,tx:None,rx:None,snapshot:Snapshot::empty(),page:0,busy:false,error:String::new(),status:String::new(),near:None,picker:None,pick_source:None,review:None,review_fitted:false,progress:None,allow_close:false}}
    fn start_worker(&mut self){
        let Some(guard)=Flag::acquire(&WORKER_ACTIVE)else{self.error="A previous device request is still running. Close and reopen when it has finished.".into();return};
        let (tx,commands)=mpsc::channel();
        let (results,rx)=mpsc::channel();
        let hwnd=self.hwnd;let owner=self.owner;
        if std::thread::Builder::new().name("wpd-browser".into()).spawn(move||worker(hwnd,owner,commands,results,guard)).is_err(){
            self.error="Could not start the portable device worker.".into();return
        }
        self.tx=Some(tx);self.rx=Some(rx);
        self.request(Request::Devices);
    }
    fn request(&mut self,request:Request){
        if self.busy{return}
        self.error.clear();self.status.clear();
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
    fn copy_index(&self,id:Id)->Option<usize>{
        let item=id.checked_sub(COPY_ROW)? as usize;
        if self.busy||item>=PAGE{return None}
        let index=self.page.checked_mul(PAGE)?.checked_add(item)?;
        self.snapshot.rows.get(index).filter(|r|r.copyable).map(|_|index)
    }
    fn choose_folder(&mut self,index:usize,cx:&mut Cx){
        self.pick_source=Some((self.snapshot.revision,index));
        let near=self.near.as_ref().map(|p|p.join("placeholder"));
        self.picker=Some(Picker::new(Mode::Folder,near.as_deref(),None,cx).local_only());
        cx.invalidate();
    }
    fn picker_choice(&mut self,choice:Option<Choice>,cx:&mut Cx){
        let Some(choice)=choice else{return};
        self.picker=None;
        let source=self.pick_source.take();
        if let (Choice::Folder(folder),Some((revision,index)))=(choice,source){
            self.near=Some(folder.clone());
            self.request(Request::PrepareCopy{revision,index,folder});
        }
        cx.invalidate();
    }
    fn confirm_copy(&mut self,cx:&mut Cx){
        if self.busy||!self.review_fitted{return}
        let Some(review)=self.review.as_ref()else{return};
        let Some(slot)=ExclusiveSlot::acquire()else{
            self.status="A file operation is active. Try again when it finishes.".into();cx.invalidate();return
        };
        let token=review.token;
        let progress=Arc::new(TransferProgress::new(review.size));
        self.progress=Some(progress.clone());
        self.review=None;self.review_fitted=false;self.allow_close=false;
        self.request(Request::Export{token,progress,slot});
        if !self.busy{self.progress=None;}
        cx.wake_in(100);cx.invalidate();
    }
    fn finished(&mut self,cx:&mut Cx){
        let Some(rx)=self.rx.as_ref()else{return};
        match rx.try_recv(){
            Ok(response)=>{
                self.busy=false;
                match response{
                    Response::Listing(result)=>{
                        self.page=0;self.review=None;self.review_fitted=false;
                        match result{Ok(s)=>{self.snapshot=s;self.error.clear();},Err(e)=>{self.snapshot=Snapshot::empty();self.error=e;}}
                    }
                    Response::Review(result)=>match result{
                        Ok(preview)=>{self.review=Some(preview);self.review_fitted=false;cx.focus(REVIEW_CANCEL);}
                        Err(e)=>self.error=e,
                    },
                    Response::Export(result)=>{
                        self.progress=None;self.allow_close=false;
                        match result{
                            Ok(status)=>self.status=status,
                            Err(e)=>self.error=e,
                        }
                    }
                }
            }
            Err(mpsc::TryRecvError::Disconnected)=>{
                self.busy=false;self.page=0;self.snapshot=Snapshot::empty();self.error="The portable device worker stopped. Inspect any partial file and reopen the browser.".into();
                self.progress=None;self.review=None;self.review_fitted=false;
            }
            Err(mpsc::TryRecvError::Empty)=>{}
        }
        cx.invalidate();
    }
    fn draw_review(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>){
        let(w,h)=f.size;
        let Some(r)=self.review.as_ref()else{return};
        c.text_fit("Review copy from device",Rect::new(20.0,14.0,w-40.0,34.0),Font::new(23.0,600),look::T1,Align::Start);
        let fields=[("Device filename",r.name.clone()),("New local file",r.final_path.display().to_string()),("Temporary name (retained if interrupted)",r.partial_path.display().to_string())];
        let font=Font::new(13.0,400);
        self.review_fitted=w>=660.0&&h>=506.0&&fields.iter().all(|(_,s)|c.measure(s,font)<=w-40.0);
        for(i,(title,value))in fields.iter().enumerate(){
            let y=66.0+i as f32*64.0;
            c.text_fit(title,Rect::new(20.0,y,w-40.0,22.0),look::BODY,look::T2,Align::Start);
            c.text_fit(value,Rect::new(20.0,y+24.0,w-40.0,30.0),font,look::T1,Align::Start);
        }
        c.text_fit(&format!("{} bytes · primary data only",r.size),Rect::new(20.0,268.0,w-40.0,30.0),look::BODY,look::T1,Align::Start);
        c.text_fit("No overwrite. Read the device twice to verify the copied bytes.",Rect::new(20.0,307.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);
        c.text_fit("The device remains read-only. Cancellation may leave the partial file.",Rect::new(20.0,335.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);
        if !self.review_fitted{
            c.text_fit("The complete path does not fit. Enlarge the window or select a shorter folder.",Rect::new(20.0,375.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);
        }else if !self.status.is_empty(){
            c.text_fit(&self.status,Rect::new(20.0,375.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);
        }
        button(c,f,REVIEW_CANCEL,Rect::new(20.0,h-48.0,100.0,32.0),"Cancel",Kind::Quiet);
        if self.review_fitted{button(c,f,REVIEW_GO,Rect::new(w-185.0,h-48.0,165.0,32.0),"Copy and verify",Kind::Accent);}
    }
    fn draw_progress(&self,c:&mut Canvas<'_>,f:&mut Frame<'_>,p:&TransferProgress){
        let(w,h)=f.size;
        let state=p.state.load(Ordering::Acquire);
        let verifying=p.verifying.load(Ordering::Acquire);
        let title=if state==CANCELLED{"Canceling copy-out…"}else if state==FINALIZING{"Publishing verified file…"}else if verifying{"Verifying copied bytes…"}else{"Copying from device…"};
        c.text_fit(title,Rect::new(20.0,24.0,w-40.0,40.0),Font::new(23.0,600),look::T1,Align::Start);
        for(i,(label,done))in [("Copied",p.written.load(Ordering::Acquire)),("Verified",p.verified.load(Ordering::Acquire))].into_iter().enumerate(){
            let y=100.0+i as f32*68.0;
            c.text_fit(&format!("{label}: {done} / {} bytes",p.total),Rect::new(20.0,y,w-40.0,24.0),look::BODY,look::T1,Align::Start);
            let track=Rect::new(20.0,y+30.0,w-40.0,8.0);
            c.fill(track,4.0,look::CARD);
            let fraction=if p.total==0{0.0}else{(done as f64/p.total as f64).clamp(0.0,1.0) as f32};
            if fraction>0.0{c.fill(Rect::new(track.x,track.y,track.w*fraction,track.h),4.0,look::accent());}
        }
        c.text_fit("Cancellation stops between provider calls; a blocked device call may take time.",Rect::new(20.0,260.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);
        c.text_fit("No existing files are replaced. Unpublished data uses the .winrust-partial name.",Rect::new(20.0,290.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);
        if state==RUNNING{button(c,f,CANCEL_COPY,Rect::new(20.0,h-48.0,110.0,32.0),"Cancel",Kind::Quiet);}
        if state!=FINALIZING{button(c,f,CANCEL_CLOSE,Rect::new(w-190.0,h-48.0,170.0,32.0),"Cancel & close",Kind::Quiet);}
    }
}
impl Drop for DeviceDialog{
    fn drop(&mut self){if let Some(p)=&self.progress{p.cancel();}}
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
        if let Some(picker)=self.picker.as_mut(){picker.draw(c,f,Rect::new(0.0,0.0,w,h));return}
        if let Some(p)=&self.progress{self.draw_progress(c,f,p);return}
        if self.review.is_some(){self.draw_review(c,f);return}
        c.text_fit("Portable devices",Rect::new(20.0,12.0,w-40.0,34.0),Font::new(23.0,600),look::T1,Align::Start);
        c.text_fit("Browse or copy files out over WPD · device remains read-only",Rect::new(20.0,48.0,w-40.0,22.0),look::BODY,look::T2,Align::Start);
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
                if r.copyable{button(c,f,COPY_ROW+i as Id,Rect::new(row.x+row.w-99.0,row.y+5.0,94.0,28.0),"Copy out",Kind::Quiet);}
                let detail=if r.kind==ObjectKind::File&&!r.copyable{"File · export unavailable".into()}else{match r.size{Some(n)=>format!("{} · {} bytes",r.kind.label(),n),None=>r.kind.label().into()}};
                let reserve=if r.copyable{108.0}else{26.0};
                c.text_fit(&r.name,Rect::new(row.x+12.0,row.y,row.w-reserve-193.0,row.h),look::BODY,look::T1,Align::Start);
                c.text_fit(&detail,Rect::new(row.x+row.w-reserve-181.0,row.y,181.0,row.h),Font::new(12.0,400),look::T2,Align::End);
                if r.kind.navigable(){c.text("›",Rect::new(row.x+row.w-22.0,row.y,18.0,row.h),look::BODY,look::T2,Align::Center);}
            }
        }
        if !self.busy&&self.error.is_empty(){
            let status=if self.status.is_empty(){format!("{} item(s){}",self.snapshot.rows.len(),if self.snapshot.partial{" · incomplete/limited listing"}else{""})}else{self.status.clone()};
            c.text_fit(&status,Rect::new(20.0,h-66.0,w-40.0,20.0),look::BODY,look::T2,Align::Start);
            if self.page>0{button(c,f,PREV,Rect::new(20.0,h-38.0,94.0,28.0),"Previous",Kind::Quiet);}
            if self.page+1<self.pages(){button(c,f,NEXT,Rect::new(122.0,h-38.0,94.0,28.0),"Next",Kind::Quiet);}
            if self.pages()>1{c.text(&format!("Page {} of {}",self.page+1,self.pages()),Rect::new(224.0,h-38.0,160.0,28.0),look::BODY,look::T2,Align::Start);}
        }
        button(c,f,CLOSE,Rect::new(w-120.0,h-38.0,100.0,28.0),"Close",Kind::Quiet);
    }
    fn click(&mut self,id:Id,b:Button,_:f32,_:f32,cx:&mut Cx){
        if let Some(picker)=self.picker.as_mut(){let choice=picker.click(id,b,cx);self.picker_choice(choice,cx);return}
        if b!=Button::Left{return}
        if let Some(p)=self.progress.as_ref(){
            if id==CANCEL_COPY{p.cancel();cx.invalidate();}
            if id==CANCEL_CLOSE&&(p.cancel()||p.state.load(Ordering::Acquire)==CANCELLED){self.allow_close=true;cx.close_window();}
            return
        }
        if self.review.is_some(){
            match id{REVIEW_CANCEL=>{self.review=None;self.review_fitted=false;self.request(Request::DiscardReview);cx.invalidate();},REVIEW_GO=>self.confirm_copy(cx),_=>{}}
            return
        }
        if id==CLOSE{cx.close_window();return}
        if self.busy{return}
        match id{
            DEVICES=>self.request(Request::Devices),
            REFRESH=>self.request(Request::Refresh),
            BACK if !self.snapshot.trail.is_empty()=>self.request(Request::Back),
            PREV=>self.page=self.page.saturating_sub(1),
            NEXT if self.page+1<self.pages()=>self.page+=1,
            _=>{if let Some(index)=self.copy_index(id){self.choose_folder(index,cx);}
                else if let Some(index)=self.open_index(id){self.request(Request::Open{revision:self.snapshot.revision,index});}}
        }
        cx.invalidate();
    }
    fn key(&mut self,vk:u32,mods:Mods,cx:&mut Cx)->bool{
        if let Some(picker)=self.picker.as_mut(){let (used,choice)=picker.key(vk,mods,cx);self.picker_choice(choice,cx);return used}
        if let Some(p)=self.progress.as_ref(){if vk==0x1b{p.cancel();cx.invalidate();return true}return false}
        if self.review.is_some(){if vk==0x1b{self.review=None;self.review_fitted=false;self.request(Request::DiscardReview);cx.invalidate();return true}if vk==0x0d{return true}return false}
        if vk==0x1b{cx.close_window();true}
        else if vk==0x74&&!self.busy{self.request(Request::Refresh);cx.invalidate();true}
        else{false}
    }
    fn down(&mut self,id:Id,b:Button,x:f32,_y:f32,cx:&mut Cx){if b==Button::Left{if let Some(p)=self.picker.as_mut(){p.down(id,x,cx);}}}
    fn drag(&mut self,id:Id,x:f32,_y:f32,cx:&mut Cx){if let Some(p)=self.picker.as_mut(){p.drag(id,x,cx);}}
    fn release(&mut self,id:Id,_cx:&mut Cx){if let Some(p)=self.picker.as_mut(){p.release(id);}}
    fn wheel(&mut self,_id:Option<Id>,_dx:f32,dy:f32,_mods:Mods,cx:&mut Cx){if let Some(p)=self.picker.as_mut(){p.wheel(dy,cx);}}
    fn text(&mut self,value:&str,cx:&mut Cx){if let Some(p)=self.picker.as_mut(){p.text(value,cx);}}
    fn wake(&mut self,cx:&mut Cx){if let Some(p)=self.picker.as_mut(){p.poll(cx);if p.loading(){cx.wake_in(50);}}if self.progress.is_some(){cx.invalidate();cx.wake_in(100);}}
    fn close(&mut self,_cx:&mut Cx)->bool{self.progress.is_none()||self.allow_close}
    fn message(&mut self,msg:u32,_:usize,_:isize,cx:&mut Cx){
        if msg==DONE{self.finished(cx);}
    }
}

pub(crate) fn show(owner:isize,near:PathBuf){
    let Some(_guard)=Flag::acquire(&BROWSER_OPEN)else{
        crate::fm::live::post_boxed(owner,crate::fm::live::MSG_SAY,"Portable devices is already open.".to_owned());
        return
    };
    let mut dialog=DeviceDialog::new();dialog.owner=owner;dialog.near=Some(near);
    let _=run_window(Box::new(dialog),Options{class:"WinRustPortableDevices",size:(720.0,520.0),icon:0,place_file:None});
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
        dialog.snapshot.rows=(0..PAGE+2).map(|i|DisplayRow{name:format!("item {i}"),kind:if i==PAGE{ObjectKind::File}else{ObjectKind::Folder},size:None,copyable:i==PAGE}).collect();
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
        browser.catalog.entries.push(Entry{id:vec![65],name:"phone".into(),kind:ObjectKind::Device,size:None,copy:None});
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

    #[test]
    fn copy_stream_checks_exact_size_and_second_readback(){
        let data=b"portable file";
        let p=TransferProgress::new(data.len() as u64);
        let mut written=Vec::new();
        copy_exact(&mut &data[..],&mut written,data.len() as u64,&p).unwrap();
        assert_eq!(written.as_slice(),data.as_slice());
        assert_eq!(p.written.load(Ordering::Acquire),data.len() as u64);
        verify_exact(&mut &data[..],&mut written.as_slice(),data.len() as u64,&p).unwrap();
        assert_eq!(p.verified.load(Ordering::Acquire),data.len() as u64);
        let mut changed=written.clone();changed[0]=b'X';
        assert!(verify_exact(&mut &data[..],&mut changed.as_slice(),data.len() as u64,&p).is_err());
        assert!(copy_exact(&mut &data[..],&mut Vec::new(),2,&p).is_err());
        assert!(copy_exact(&mut &data[..],&mut Vec::new(),100,&p).is_err());
        assert!(verify_exact(&mut &data[..],&mut &data[..5],data.len() as u64,&p).is_err());
        let empty=TransferProgress::new(0);
        copy_exact(&mut &b""[..],&mut Vec::new(),0,&empty).unwrap();
        verify_exact(&mut &b""[..],&mut &b""[..],0,&empty).unwrap();
    }

    #[test]
    fn cancel_and_final_publication_have_one_atomic_winner(){
        let p=TransferProgress::new(4);
        assert!(p.cancel());
        assert!(p.begin_finalize().is_err());
        let mut out=Vec::new();
        assert!(copy_exact(&mut &b"data"[..],&mut out,4,&p).is_err());
        assert!(out.is_empty());
        let p=TransferProgress::new(4);
        assert!(p.begin_finalize().is_ok());
        assert!(!p.cancel());
    }

    #[test]
    fn file_copy_selection_is_separate_from_navigation_and_respects_page(){
        let mut dialog=DeviceDialog::new();
        dialog.snapshot.rows=(0..PAGE+2).map(|i|DisplayRow{name:format!("item {i}"),kind:ObjectKind::File,size:Some(4),copyable:i==PAGE}).collect();
        assert_eq!(dialog.copy_index(COPY_ROW),None);
        dialog.page=1;
        assert_eq!(dialog.copy_index(COPY_ROW),Some(PAGE));
        assert_eq!(dialog.open_index(ROW),None);
        assert_eq!(dialog.copy_index(COPY_ROW+1),None);
        dialog.busy=true;
        assert_eq!(dialog.copy_index(COPY_ROW),None);
    }

}
