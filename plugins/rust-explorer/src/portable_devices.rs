//! Windows Portable Devices browser (MTP/PTP and other WPD providers).
//! WPD object IDs are opaque, session-scoped UTF-16 identifiers, not file paths.
//! All COM interfaces and the connection stay on one dedicated worker.
//! Browse/copy-out use read-only access. Copy-in opens a separate write session only
//! after explicit review, creates a new object, and verifies its primary data.
use std::{
    collections::HashSet,
    ptr::null_mut,
    path::PathBuf,
    io::{self,Read,Write,Seek,SeekFrom},
    sync::{Arc,atomic::{AtomicBool,AtomicU8,AtomicU64,AtomicUsize,Ordering},mpsc::{self,Receiver,Sender}},
};
use windows::{
    core::{GUID,PCWSTR,PWSTR,Interface,w},
    Win32::{
        Devices::PortableDevices::*,
        Foundation::{GENERIC_READ,GENERIC_WRITE},
        System::Com::{CoCreateInstance,CoInitializeEx,CoTaskMemFree,CoUninitialize,CLSCTX_INPROC_SERVER,COINIT_MULTITHREADED,IStream,STGM_READ,STGC_DEFAULT},
    },
};
use winrust_ui::{
    core::App,frame::{Button,Cx,Frame,Id,Mods},
    gfx::{Align,Canvas,Font,Rect},
    widgets::{button::{button,Kind},look,picker::{Picker,Choice}},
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
use crate::jobs::{ExclusiveSlot,device_export::{Target,PublishedFile,NewLocalTree,ImportSource,ImportFolder,ImportTree,LockedImport,ImportFormat,IMPORT_EXTENSIONS,MAX_TRANSFER_BATCH,MAX_BATCH_BYTES,MAX_TREE_DIRS,MAX_TREE_DEPTH,valid_leaf}};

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
struct Entry{id:Vec<u16>,name:String,kind:ObjectKind,size:Option<u64>,copy:Option<SourceStamp>,folder:Option<UploadFolder>,collision_names:Option<Vec<String>>}
#[derive(Clone,Debug,PartialEq,Eq)]
struct DisplayRow{name:String,kind:ObjectKind,size:Option<u64>,copyable:bool,batchable:bool,folder_copyable:bool}
impl From<&Entry> for DisplayRow{
    fn from(e:&Entry)->Self{Self{name:e.name.clone(),kind:e.kind.clone(),size:e.copy.as_ref().map(|s|s.size).or(e.size),copyable:e.copy.is_some(),batchable:e.copy.as_ref().is_some_and(|s|s.name.is_ascii()),folder_copyable:e.folder.as_ref().is_some_and(|f|f.name.is_ascii()&&f.name==e.name)}}
}
// The provider's shortened display labels are not sufficient to rule out
// collisions. Refuse a folder containing unknown or non-ASCII sibling names
// rather than guessing the provider's case/normalization rules.
fn exact_names(kind:&ObjectKind,original:Option<&[u16]>,label:Option<&[u16]>)->Option<Vec<String>>{
    if label.is_none()||*kind==ObjectKind::File&&original.is_none(){return None}
    let mut names=Vec::new();
    for raw in [original,label].into_iter().flatten(){
        let name=String::from_utf16(raw).ok()?;
        if !name.is_ascii()||!valid_leaf(&name){return None}
        names.push(name);
    }
    (!names.is_empty()).then_some(names)
}
fn folder_names_conflict(a:&str,b:&str)->bool{
    let astem=std::path::Path::new(a).file_stem().and_then(|n|n.to_str()).unwrap_or(a);
    let bstem=std::path::Path::new(b).file_stem().and_then(|n|n.to_str()).unwrap_or(b);
    [a,astem].into_iter().any(|a|[b,bstem].into_iter().any(|b|a.eq_ignore_ascii_case(b)))
}
struct Catalog{entries:Vec<Entry>,partial:bool}
impl Catalog{
    fn empty()->Self{Self{entries:Vec::new(),partial:false}}
    // A folder copy must represent every immediate child, never a silently
    // filtered subset. Nested folders, empty/partial or oversized catalogs
    // and unsupported children are refused before any local file is created.
    fn flat_sources(&self,folder:&UploadFolder)->WpdResult<Vec<SourceStamp>>{
        if self.partial||self.entries.is_empty()||self.entries.len()>MAX_TRANSFER_BATCH{
            return Err("Copy contents requires a complete, nonempty folder of at most sixteen files.".into())
        }
        let mut sources=Vec::with_capacity(self.entries.len());
        for entry in &self.entries{
            let source=entry.copy.as_ref().filter(|s|entry.kind==ObjectKind::File&&s.id==entry.id
                &&s.parent==folder.id&&s.persistent!=folder.persistent&&s.name.is_ascii())
                .ok_or("Folder contains a nested folder or an unsupported, ambiguous or unverifiable item. Nothing copied.")?;
            sources.push(source.clone());
        }
        validate_copy_sources(&sources)?;
        // Provider enumeration order is not identity. Canonicalize by opaque ID
        // so a reordered but otherwise identical complete listing is accepted.
        sources.sort_by(|a,b|a.id.cmp(&b.id));
        Ok(sources)
    }
    // Enumerate all children of a tree node, including directory entries.
    // Nothing is silently skipped. Check the name of every eventual local
    // item against both ordinary names and reserved partial filenames.
    fn tree_children(&self,parent:&UploadFolder)->WpdResult<Vec<TreeChild>>{
        if self.partial||self.entries.len()>MAX_TRANSFER_BATCH+MAX_TREE_DIRS{
            return Err("Tree nodes require a complete and bounded listing.".into())
        }
        let mut children=Vec::new();
        let mut names=HashSet::new();
        for entry in &self.entries{
            let child=match (&entry.kind,&entry.copy,&entry.folder){
                (ObjectKind::Folder,None,Some(f)) if f.id==entry.id&&f.parent==parent.id&&f.name==entry.name=>TreeChild::Folder(f.clone()),
                (ObjectKind::File,Some(f),None) if f.id==entry.id&&f.parent==parent.id=>TreeChild::File(f.clone()),
                _=>return Err("Unsupported or unverifiable child in the device tree.".into())
            };
            let name=child.name();
            if !name.is_ascii()||!valid_leaf(name)||!names.insert(name.to_ascii_lowercase()){
                return Err("Unsafe or duplicate local destination name in device tree.".into())
            }
            if matches!(&child,TreeChild::File(_))&&!names.insert(format!("{}.winrust-partial",name.to_ascii_lowercase())){
                return Err("File or partial-name collision in device tree.".into())
            }
            children.push(child);
        }
        children.sort_by(|a,b|a.id().cmp(b.id()));
        Ok(children)
    }
    fn require_confirmed(&self,confirmed:&[SourceStamp])->WpdResult<()>{
        if self.partial&&!confirmed.is_empty(){return Err("The device no longer reports a complete list of prior uploads.".into())}
        for expected in confirmed{
            if !self.entries.iter().any(|e|e.copy.as_ref()==Some(expected)){
                return Err("A previously verified upload is no longer listed with its exact identity and metadata. Inspect the folder; no later upload attempted.".into())
            }
        }
        Ok(())
    }
    // Folder creation is stricter than ordinary uploads: all siblings must
    // have unambiguous names and unique persistent identities.
    fn sibling_ids(&self,parent:&UploadFolder)->WpdResult<HashSet<Vec<u16>>>{
        if self.partial{return Err("Incomplete destination sibling listing.".into())}
        let mut ids=HashSet::new();
        let mut persistent=HashSet::new();
        for entry in &self.entries{
            let (id,owner,stamp)=match (&entry.kind,&entry.copy,&entry.folder){
                (ObjectKind::File,Some(s),None)=>(&s.id,&s.parent,&s.persistent),
                (ObjectKind::Folder,None,Some(s))=>(&s.id,&s.parent,&s.persistent),
                _=>return Err("Unverifiable sibling identity. New folder creation refused.".into())
            };
            let names=entry.collision_names.as_ref().ok_or("Unverifiable sibling names.")?;
            if id!=&entry.id||owner!=&parent.id||id==&parent.id||stamp==&parent.persistent
                ||!valid_id(id)||!valid_id(stamp)||!ids.insert(id.clone())||!persistent.insert(stamp.clone())
                ||names.is_empty()||names.iter().any(|n|!n.is_ascii()||!valid_leaf(n)){
                return Err("Duplicate or ambiguous sibling identity or name.".into())
            }
        }
        Ok(persistent)
    }
    fn require_free_folder(&self,parent:&UploadFolder,name:&str)->WpdResult<HashSet<Vec<u16>>>{
        if !name.is_ascii()||!valid_leaf(name){return Err("Unsafe new folder name.".into())}
        let ids=self.sibling_ids(parent)?;
        for entry in &self.entries{
            if entry.collision_names.as_ref().is_some_and(|names|names.iter().any(|n|folder_names_conflict(n,name))){
                return Err("A sibling name or filename stem conflicts with the proposed folder. No merge or replacement.".into())
            }
        }
        Ok(ids)
    }
    fn require_created_folder(&self,parent:&UploadFolder,new:&UploadFolder)->WpdResult<()>{
        self.sibling_ids(parent)?;
        let mut found=false;
        for entry in &self.entries{
            if entry.id==new.id{
                if entry.folder.as_ref()!=Some(new)||entry.collision_names.as_ref().is_none_or(|names|names.iter().any(|n|n!=&new.name)){
                    return Err("The created folder's listed identity or name is uncertain.".into())
                }
                found=true;
            }else if entry.collision_names.as_ref().is_some_and(|names|names.iter().any(|n|folder_names_conflict(n,&new.name))){
                return Err("A conflicting sibling appeared beside the created folder.".into())
            }
        }
        if found{Ok(())}else{Err("The created folder is not in its parent's complete listing.".into())}
    }
    fn require_exact_tree_children(&self,parent:&UploadFolder,folders:&[UploadFolder],files:&[SourceStamp])->WpdResult<()>{
        self.sibling_ids(parent)?;
        self.require_confirmed(files)?;
        if self.entries.len()!=folders.len()+files.len()||self.entries.iter().any(|entry|{
            if let Some(expected)=folders.iter().find(|folder|folder.id==entry.id){
                entry.folder.as_ref()!=Some(expected)||entry.collision_names.as_ref().is_none_or(|names|names.iter().any(|name|name!=&expected.name))
            }else{!files.iter().any(|file|file.id==entry.id&&entry.copy.as_ref()==Some(file))}
        })||folders.iter().any(|folder|!self.entries.iter().any(|entry|entry.folder.as_ref()==Some(folder))){
            return Err("A created device directory contains unexpected, missing or changed objects.".into())
        }
        Ok(())
    }
    fn require_exact_confirmed(&self,confirmed:&[SourceStamp])->WpdResult<()>{
        self.require_confirmed(confirmed)?;
        if self.partial||self.entries.len()!=confirmed.len()||self.entries.iter().any(|entry|
            !confirmed.iter().any(|stamp|entry.id==stamp.id&&entry.copy.as_ref()==Some(stamp))){
            return Err("The new folder contains unexpected, missing or changed objects. No further uploads.".into())
        }
        Ok(())
    }
    fn require_free_name(&self,name:&str)->WpdResult<()>{
        if self.partial{return Err("The device folder listing is incomplete. Copy-in refused.".into())}
        let stem=std::path::Path::new(name).file_stem().and_then(|s|s.to_str()).ok_or("Invalid filename.")?;
        for entry in &self.entries{
            let names=entry.collision_names.as_ref().ok_or("A device item has an ambiguous original name. Copy-in refused.")?;
            if names.iter().any(|n|n.eq_ignore_ascii_case(name)||n.eq_ignore_ascii_case(stem)){
                return Err("The device already reports this name. Nothing replaced.".into())
            }
        }
        Ok(())
    }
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
        entries.push(Entry{id,name:title,kind:ObjectKind::Device,size:None,copy:None,folder:None,collision_names:None});
    }
    Ok(Catalog{entries,partial:false})
}

/// The names of the portable devices that are connected now, for the sidebar (nothing is opened or read from them). Empty when the
/// list cannot be made (a thread whose COM mode is another one, no device manager).
pub(crate) fn names()->Vec<String>{
    let Ok(_apartment)=ComApartment::new()else{return Vec::new()};
    discover().map(|c|c.entries.into_iter().map(|e|e.name).collect()).unwrap_or_default()
}

#[derive(Clone,Debug,PartialEq,Eq)]
struct UploadFolder{id:Vec<u16>,parent:Vec<u16>,persistent:Vec<u16>,name:String}
struct CreatedFolder{parent:UploadFolder,folder:UploadFolder}
struct CreatedTreeFolder{relative:PathBuf,created:CreatedFolder}
struct CreatedUploadTree{parent:UploadFolder,folders:Vec<CreatedTreeFolder>,files:Vec<SourceStamp>}
impl CreatedUploadTree{
    fn new(parent:&UploadFolder)->Self{Self{parent:parent.clone(),folders:Vec::new(),files:Vec::new()}}
    fn identity_free(&self,id:&[u16],persistent:&[u16])->bool{
        valid_id(id)&&valid_id(persistent)&&id!=self.parent.id.as_slice()&&id!=self.parent.parent.as_slice()
            &&persistent!=self.parent.persistent.as_slice()
            &&self.folders.iter().all(|f|f.created.folder.id.as_slice()!=id&&f.created.folder.persistent.as_slice()!=persistent)
            &&self.files.iter().all(|f|f.id.as_slice()!=id&&f.persistent.as_slice()!=persistent)
    }
    fn folder_for(&self,relative:&std::path::Path)->WpdResult<&UploadFolder>{
        self.folders.iter().find(|entry|entry.relative.as_path()==relative).map(|entry|&entry.created.folder).ok_or_else(||"Missing verified created directory.".into())
    }
    fn record_folder(&mut self,relative:PathBuf,created:CreatedFolder)->WpdResult<()>{
        let parent=if relative.as_os_str().is_empty(){&self.parent}else{self.folder_for(relative.parent().ok_or("Missing relative parent.")?)?};
        if &created.parent!=parent||created.folder.parent!=parent.id||self.folders.iter().any(|f|f.relative==relative)
            ||!self.identity_free(&created.folder.id,&created.folder.persistent){
            return Err("Provider returned an unexpected or reused directory identity; inspect the device.".into())
        }
        self.folders.push(CreatedTreeFolder{relative,created});
        Ok(())
    }
    fn record_file(&mut self,folder:&UploadFolder,stamp:SourceStamp)->WpdResult<()>{
        if stamp.parent!=folder.id||!self.identity_free(&stamp.id,&stamp.persistent){
            return Err("Provider returned a reused or unexpected file identity; inspect the device.".into())
        }
        self.files.push(stamp);
        Ok(())
    }
}
#[derive(Clone,Debug,PartialEq,Eq)]
enum TreeChild{Folder(UploadFolder),File(SourceStamp)}
impl TreeChild{
    fn id(&self)->&[u16]{match self{Self::Folder(f)=>&f.id,Self::File(f)=>&f.id}}
    fn persistent(&self)->&[u16]{match self{Self::Folder(f)=>&f.persistent,Self::File(f)=>&f.persistent}}
    fn name(&self)->&str{match self{Self::Folder(f)=>&f.name,Self::File(f)=>&f.name}}
}
#[derive(Clone,Debug,PartialEq,Eq)]
struct TreeFolder{stamp:UploadFolder,relative:PathBuf}
#[derive(Clone,Debug,PartialEq,Eq)]
struct TreeFile{stamp:SourceStamp,relative:PathBuf}
#[derive(Clone,Debug,PartialEq,Eq)]
struct TreeExport{root:UploadFolder,folders:Vec<TreeFolder>,files:Vec<TreeFile>,size:u64}
impl TreeExport{
    fn review(root:&UploadFolder,mut query:impl FnMut(&UploadFolder)->WpdResult<Vec<TreeChild>>)->WpdResult<Self>{
        let mut output=Self{root:root.clone(),folders:vec![],files:vec![],size:0};
        let mut ids=HashSet::new();
        let mut persistent=HashSet::new();
        ids.insert(root.id.clone());
        ids.insert(root.parent.clone());
        persistent.insert(root.persistent.clone());
        let mut todo=vec![(root.clone(),PathBuf::new(),0usize)];
        while let Some((folder,relative,depth))=todo.pop(){
            if output.folders.len()>=MAX_TREE_DIRS||depth>MAX_TREE_DEPTH{
                return Err("Device tree exceeds the sixteen-folder or four-subfolder-level limit.".into())
            }
            output.folders.push(TreeFolder{stamp:folder.clone(),relative:relative.clone()});
            for child in query(&folder)?{
                if !valid_id(child.id())||!valid_id(child.persistent())||!ids.insert(child.id().to_vec())||!persistent.insert(child.persistent().to_vec()){
                    return Err("The device tree repeats an object or persistent identity.".into())
                }
                let path=relative.join(child.name());
                match child{
                    TreeChild::Folder(f)=>{
                        if todo.len()+output.folders.len()>=MAX_TREE_DIRS||depth>=MAX_TREE_DEPTH{return Err("Device tree is too deep or contains too many folders.".into())}
                        todo.push((f,path,depth+1));
                    }
                    TreeChild::File(f)=>{
                        if output.files.len()>=MAX_TRANSFER_BATCH||f.size>MAX_COPY_BYTES{return Err("Device tree exceeds the sixteen-file or per-file size limit.".into())}
                        output.size=output.size.checked_add(f.size).filter(|n|*n<=MAX_BATCH_BYTES).ok_or("Device tree exceeds 32 GiB.")?;
                        output.files.push(TreeFile{stamp:f,relative:path});
                    }
                }
            }
        }
        // Enumeration is deterministic: catalogs are sorted by opaque ID,
        // and every parent appears before its children.
        Ok(output)
    }
}

fn verified_folder(v:&IPortableDeviceValues,id:&[u16],parent:&[u16])->Option<UploadFolder>{
    if !valid_id(id)||!valid_id(parent)||id==parent||property_string(v,&WPD_OBJECT_ID).as_deref()!=Some(id)
        ||property_string(v,&WPD_OBJECT_PARENT_ID).as_deref()!=Some(parent)
        ||unsafe{v.GetGuidValue(&WPD_OBJECT_CONTENT_TYPE)}.ok()!=Some(WPD_CONTENT_TYPE_FOLDER){return None}
    let persistent=property_string(v,&WPD_OBJECT_PERSISTENT_UNIQUE_ID)?;
    let name=String::from_utf16(&property_string(v,&WPD_OBJECT_NAME)?).ok()?;
    if !valid_leaf(&name){return None}
    Some(UploadFolder{id:id.to_vec(),parent:parent.to_vec(),persistent,name})
}

// WPD media content/format IDs are chosen from the reviewed signature,
// not guessed by the provider. PDF/ZIP remain generic primary-data files.
#[derive(Clone,Copy)]
struct UploadSpec{content:GUID,format:GUID,require_format:bool}
impl UploadSpec{
    fn for_format(format:ImportFormat)->Self{
        use ImportFormat::*;
        let (content,format,require_format)=match format{
            Text=>(WPD_CONTENT_TYPE_GENERIC_FILE,WPD_OBJECT_FORMAT_TEXT,false),
            Binary|Pdf|Zip|SevenZip|Gzip|OfficeZip|Webp=>(WPD_CONTENT_TYPE_GENERIC_FILE,WPD_OBJECT_FORMAT_UNSPECIFIED,false),
            Jpeg=>(WPD_CONTENT_TYPE_IMAGE,WPD_OBJECT_FORMAT_EXIF,true),
            Jfif=>(WPD_CONTENT_TYPE_IMAGE,WPD_OBJECT_FORMAT_JFIF,true),
            Png=>(WPD_CONTENT_TYPE_IMAGE,WPD_OBJECT_FORMAT_PNG,true),
            Gif=>(WPD_CONTENT_TYPE_IMAGE,WPD_OBJECT_FORMAT_GIF,true),
            Bmp=>(WPD_CONTENT_TYPE_IMAGE,WPD_OBJECT_FORMAT_BMP,true),
            Tiff=>(WPD_CONTENT_TYPE_IMAGE,WPD_OBJECT_FORMAT_TIFF,true),
            Mp3=>(WPD_CONTENT_TYPE_AUDIO,WPD_OBJECT_FORMAT_MP3,true),
            Wav=>(WPD_CONTENT_TYPE_AUDIO,WPD_OBJECT_FORMAT_WAVE,true),
            Flac=>(WPD_CONTENT_TYPE_AUDIO,WPD_OBJECT_FORMAT_FLAC,true),
            Mp4=>(WPD_CONTENT_TYPE_VIDEO,WPD_OBJECT_FORMAT_MP4,true),
            Avi=>(WPD_CONTENT_TYPE_VIDEO,WPD_OBJECT_FORMAT_AVI,true),
        };
        Self{content,format,require_format}
    }
    fn accepts_format(&self,reported:Option<GUID>)->bool{
        if !self.require_format{return true}
        // Several devices report the equivalent JPEG family identifier
        // regardless of the requested JFIF/Exif variant. Byte verification
        // still rejects any actual transcoding or changed metadata bytes.
        reported==Some(self.format)
            ||[WPD_OBJECT_FORMAT_EXIF,WPD_OBJECT_FORMAT_JFIF].contains(&self.format)
                &&reported.is_some_and(|f|[WPD_OBJECT_FORMAT_EXIF,WPD_OBJECT_FORMAT_JFIF].contains(&f))
    }
}

struct Device(IPortableDevice);
impl Drop for Device{fn drop(&mut self){let _=unsafe{self.0.Close()};}}
impl Device{
    fn open(id:&[u16])->WpdResult<Self>{Self::open_access(id,false)}
    fn open_access(id:&[u16],write:bool)->WpdResult<Self>{
        if !valid_id(id){return Err("Invalid device identifier.".into())}
        let client:IPortableDeviceValues=api(unsafe{CoCreateInstance(&PortableDeviceValues,None,CLSCTX_INPROC_SERVER)},"Create device client")?;
        unsafe{
            api(client.SetStringValue(&WPD_CLIENT_NAME,w!("WinRust Explorer")),"Set client name")?;
            api(client.SetUnsignedIntegerValue(&WPD_CLIENT_MAJOR_VERSION,1),"Set client version")?;
            api(client.SetUnsignedIntegerValue(&WPD_CLIENT_MINOR_VERSION,0),"Set client version")?;
            api(client.SetUnsignedIntegerValue(&WPD_CLIENT_REVISION,0),"Set client revision")?;
            api(client.SetUnsignedIntegerValue(&WPD_CLIENT_DESIRED_ACCESS,GENERIC_READ.0|if write{GENERIC_WRITE.0}else{0}),"Request reviewed access")?;
        }
        let device:IPortableDevice=api(unsafe{CoCreateInstance(&PortableDeviceFTM,None,CLSCTX_INPROC_SERVER)},"Create device session")?;
        let idw=nul(id);
        api(unsafe{device.Open(PCWSTR(idw.as_ptr()),&client)},if write{"Open device for reviewed copy-in"}else{"Open device read-only"})?;
        Ok(Self(device))
    }

    fn read_source(&self,id:&[u16],parent:&[u16])->WpdResult<SourceStamp>{
        let content=api(unsafe{self.0.Content()},"Read source content")?;
        let properties=api(unsafe{content.Properties()},"Read source properties")?;
        let keys:IPortableDeviceKeyCollection=api(unsafe{CoCreateInstance(&PortableDeviceKeyCollection,None,CLSCTX_INPROC_SERVER)},"Create source query")?;
        for k in [&WPD_OBJECT_ID,&WPD_OBJECT_PARENT_ID,&WPD_OBJECT_PERSISTENT_UNIQUE_ID,&WPD_OBJECT_ORIGINAL_FILE_NAME,&WPD_OBJECT_CONTENT_TYPE,&WPD_OBJECT_SIZE]{
            api(unsafe{keys.Add(k)},"Add source query")?;
        }
        let idw=nul(id);
        let values=api(unsafe{properties.GetValues(PCWSTR(idw.as_ptr()),&keys)},"Recheck source identity")?;
        source_stamp(&values,id,parent).ok_or_else(||"The device file identity, name, or size could not be verified.".into())
    }
    fn check_source(&self,expected:&SourceStamp)->WpdResult<()>{
        if &self.read_source(&expected.id,&expected.parent)?!=expected{return Err("The selected device file or its metadata changed. Refresh and review again.".into())}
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

    fn copy_out(&self,plan:&CopyItem,folder:Option<&FolderExport>,p:&TransferProgress,mut guard:impl FnMut(Option<&std::path::Path>)->WpdResult<()>)->WpdResult<(String,PublishedFile)>{
        p.check()?;
        p.verifying.store(false,Ordering::Release);
        if let Some(folder)=folder{self.check_flat_folder(folder)?;}
        guard(None)?;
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
            if let Some(folder)=folder{self.check_flat_folder(folder)?;}
            guard(Some(&plan.target.partial_path))?;
            p.begin_finalize()?;
            Ok(())
        })();
        if let Err(e)=result{return Err(format!("{e} Incomplete/unpublished data retained at {}.",plan.target.partial_path.display()))}
        let published=stage.publish(plan.source.size)?;
        Ok((format!("Copied and byte-verified {} bytes to {}. WinRust did not modify the device source.",plan.source.size,plan.target.final_path.display()),published))
    }

    fn upload_folder(&self,id:&[u16],parent:&[u16])->WpdResult<UploadFolder>{
        if !valid_id(id)||!valid_id(parent)||id==parent{return Err("Invalid device folder identity.".into())}
        let content=api(unsafe{self.0.Content()},"Open destination content")?;
        let properties=api(unsafe{content.Properties()},"Open destination properties")?;
        let keys:IPortableDeviceKeyCollection=api(unsafe{CoCreateInstance(&PortableDeviceKeyCollection,None,CLSCTX_INPROC_SERVER)},"Create destination query")?;
        for k in [&WPD_OBJECT_ID,&WPD_OBJECT_PARENT_ID,&WPD_OBJECT_PERSISTENT_UNIQUE_ID,&WPD_OBJECT_NAME,&WPD_OBJECT_CONTENT_TYPE]{
            api(unsafe{keys.Add(k)},"Add destination query")?;
        }
        let idw=nul(id);
        let values=api(unsafe{properties.GetValues(PCWSTR(idw.as_ptr()),&keys)},"Recheck destination folder")?;
        verified_folder(&values,id,parent).ok_or_else(||"Cannot verify the ordinary device folder's exact identity, name or parent.".into())
    }

    fn review_tree(&self,root:&UploadFolder)->WpdResult<TreeExport>{
        TreeExport::review(root,|folder|{
            if &self.upload_folder(&folder.id,&folder.parent)?!=folder{return Err("Device tree folder identity changed.".into())}
            let entries=self.children(&folder.id)?.tree_children(folder)?;
            if &self.upload_folder(&folder.id,&folder.parent)?!=folder{return Err("Device tree folder changed during enumeration.".into())}
            Ok(entries)
        })
    }
    fn export_tree(&self,plan:&TreeCopyPlan,current:&[u16],progress:&TransferProgress)->WpdResult<String>{
        if plan.source.root.parent.as_slice()!=current{return Err("The reviewed tree parent changed.".into())}
        progress.check()?;
        self.check_tree(&plan.source)?;
        // Preflight every file and tree node before creating any local path.
        for file in &plan.source.files{progress.check()?;self.check_source(&file.stamp)?;}
        let local=plan.destination.begin(||{
            progress.check()?;
            self.check_tree(&plan.source)?;
            progress.begin_folder_create()
        },||{progress.folder_created()?;progress.check()})?;
        let mut confirmed=Vec::new();
        let count=plan.source.files.len();
        let result=(||->WpdResult<String>{
            // Required even for a tree consisting only of empty directories.
            progress.check()?;self.check_tree(&plan.source)?;local.check(&confirmed,None)?;
            for (i,file) in plan.source.files.iter().enumerate(){
                let attempt=(||->WpdResult<PublishedFile>{
                    progress.check()?;
                    let target=local.target(&plan.destination.root.join(&file.relative))?;
                    let item=CopyItem{source:file.stamp.clone(),target};
                    let (_,published)=self.copy_out(&item,None,progress,|partial|{
                        self.check_tree(&plan.source)?;
                        local.check(&confirmed,partial)
                    })?;
                    Ok(published)
                })();
                match attempt{
                    Ok(published)=>{
                        confirmed.push(published);
                        progress.published()?;
                        if let Err(e)=self.check_tree(&plan.source).and_then(|_|local.check(&confirmed,None)){
                            return Err(format!("Copied and verified {}/{count} reviewed files. {e} No later files attempted.",i+1))
                        }
                    }
                    Err(e)=>return Err(format!("Copied and verified {i}/{count} files. Stopped at {}: {e} No later files attempted.",file.relative.display()))
                }
            }
            self.check_tree(&plan.source)?;local.check(&confirmed,None)?;progress.check()?;
            Ok(format!("Created {} ({} directories) and copied {count} byte-verified files ({} bytes), preserving the reviewed folder structure. The device was not changed.",plan.destination.root.display(),plan.source.folders.len(),plan.source.size))
        })();
        result.map_err(|e|format!("{e} Created folders, confirmed files and any partial file remain at {}. No rollback or automatic retry.",plan.destination.root.display()))
    }
    fn check_tree(&self,expected:&TreeExport)->WpdResult<()>{
        if &self.review_tree(&expected.root)?!=expected{return Err("The complete device tree or its metadata changed. Review again.".into())}
        Ok(())
    }
    fn check_flat_folder(&self,reviewed:&FolderExport)->WpdResult<()>{
        if self.upload_folder(&reviewed.folder.id,&reviewed.folder.parent)?!=reviewed.folder{
            return Err("The reviewed source folder changed. Review again.".into())
        }
        reviewed.check_catalog(&self.children(&reviewed.folder.id)?)?;
        if self.upload_folder(&reviewed.folder.id,&reviewed.folder.parent)?!=reviewed.folder{
            return Err("The reviewed source folder changed during enumeration. Review again.".into())
        }
        Ok(())
    }

    fn upload_preflight(&self,folder:&UploadFolder,name:&str)->WpdResult<Catalog>{
        if &self.upload_folder(&folder.id,&folder.parent)?!=folder{
            return Err("The reviewed destination folder changed. Nothing uploaded.".into())
        }
        let listing=self.children(&folder.id)?;
        listing.require_free_name(name)?;
        Ok(listing)
    }

    fn new_folder_preflight(&self,parent:&UploadFolder,name:&str)->WpdResult<(Catalog,HashSet<Vec<u16>>)>{
        if &self.upload_folder(&parent.id,&parent.parent)?!=parent{return Err("The reviewed parent folder changed.".into())}
        let catalog=self.children(&parent.id)?;
        let ids=catalog.require_free_folder(parent,name)?;
        Ok((catalog,ids))
    }
    fn check_created_folder(&self,new:&CreatedFolder)->WpdResult<()>{
        if self.upload_folder(&new.parent.id,&new.parent.parent)?!=new.parent{return Err("The created folder's parent changed.".into())}
        let folder=&new.folder;
        if &self.upload_folder(&folder.id,&folder.parent)?!=folder{return Err("The created folder identity changed.".into())}
        self.check_object_format(&folder.id,&folder.parent,&folder.persistent,UploadSpec{content:WPD_CONTENT_TYPE_FOLDER,format:WPD_OBJECT_FORMAT_PROPERTIES_ONLY,require_format:true})?;
        self.children(&new.parent.id)?.require_created_folder(&new.parent,folder)
    }
    fn create_upload_folder(&self,parent:&UploadFolder,name:&str,p:&TransferProgress,mut guard:impl FnMut()->WpdResult<()>)->WpdResult<CreatedFolder>{
        let (before,ids)=self.new_folder_preflight(parent,name)?;
        let content=api(unsafe{self.0.Content()},"Open folder creation content")?;
        let values:IPortableDeviceValues=api(unsafe{CoCreateInstance(&PortableDeviceValues,None,CLSCTX_INPROC_SERVER)},"Create folder properties")?;
        let parentw=nul(&parent.id);
        let namew=nul(&name.encode_utf16().collect::<Vec<_>>());
        unsafe{
            api(values.SetStringValue(&WPD_OBJECT_PARENT_ID,PCWSTR(parentw.as_ptr())),"Set exact folder parent")?;
            api(values.SetStringValue(&WPD_OBJECT_NAME,PCWSTR(namew.as_ptr())),"Set exact folder name")?;
            api(values.SetGuidValue(&WPD_OBJECT_CONTENT_TYPE,&WPD_CONTENT_TYPE_FOLDER),"Set folder content type")?;
            api(values.SetGuidValue(&WPD_OBJECT_FORMAT,&WPD_OBJECT_FORMAT_PROPERTIES_ONLY),"Set folder format")?;
        }
        guard()?;
        let (latest,latest_ids)=self.new_folder_preflight(parent,name)?;
        p.begin_folder_create()?;
        let mut raw=PWSTR(null_mut());
        let result=unsafe{content.CreateObjectWithPropertiesOnly(&values,&mut raw)};
        let raw=TaskStrings(vec![raw]);
        let verify=(||->WpdResult<CreatedFolder>{
            api(result,"Create new device folder")?;
            let id=raw.read(0).ok_or("Provider returned no valid new folder ID.")?;
            if id==parent.id||id==parent.parent||before.entries.iter().chain(&latest.entries).any(|e|e.id==id){
                return Err("Provider reused an existing object ID.".into())
            }
            let folder=self.upload_folder(&id,&parent.id)?;
            if folder.name!=name||folder.persistent==parent.persistent||ids.contains(&folder.persistent)||latest_ids.contains(&folder.persistent){
                return Err("Provider returned an unexpected name or reused persistent identity.".into())
            }
            let new=CreatedFolder{parent:parent.clone(),folder};
            self.check_created_folder(&new)?;
            self.children(&new.folder.id)?.require_exact_confirmed(&[])?;
            Ok(new)
        })();
        verify.map_err(|e|format!("{e} No files uploaded. A folder may have been created; inspect the device. No automatic retry, delete or rollback."))
    }
    fn check_created_tree(&self,tree:&CreatedUploadTree)->WpdResult<()>{
        for entry in &tree.folders{
            self.check_created_folder(&entry.created)?;
            let folder=&entry.created.folder;
            let dirs=tree.folders.iter().filter(|child|child.created.folder.parent==folder.id).map(|child|child.created.folder.clone()).collect::<Vec<_>>();
            let files=tree.files.iter().filter(|file|file.parent==folder.id).cloned().collect::<Vec<_>>();
            self.children(&folder.id)?.require_exact_tree_children(folder,&dirs,&files)?;
        }
        Ok(())
    }
    fn import_tree(&self,source_tree:&ImportTree,items:&[ImportSource],locked:&mut [LockedImport],parent:&UploadFolder,p:&TransferProgress)->WpdResult<String>{
        if items.len()!=locked.len()||items.len()!=p.items||source_tree.size!=p.total{return Err("Reviewed upload tree size changed.".into())}
        source_tree.check()?;
        self.new_folder_preflight(parent,&source_tree.name)?;
        let mut tree=CreatedUploadTree::new(parent);
        let result=(||->WpdResult<String>{
            for dir in &source_tree.folders{
                p.check()?;
                let (dest,name)=if dir.relative.as_os_str().is_empty(){(parent.clone(),source_tree.name.clone())}else{
                    let parent=tree.folder_for(dir.relative.parent().ok_or("Missing relative parent.")?)?.clone();
                    (parent,dir.relative.file_name().and_then(|n|n.to_str()).ok_or("Invalid subfolder name.")?.to_owned())
                };
                let created=self.create_upload_folder(&dest,&name,p,||{
                    source_tree.check()?;
                    self.check_created_tree(&tree)
                })?;
                tree.record_folder(dir.relative.clone(),created)?;
                self.check_created_tree(&tree)?;
                p.folder_created()?;
                p.check()?;
            }
            let count=items.len();
            for (i,(reviewed,source)) in items.iter().zip(locked.iter_mut()).enumerate(){
                let relative=source_tree.relative_file(reviewed)?;
                let folder=tree.folder_for(relative.parent().ok_or("Missing tree file parent.")?)?.clone();
                let prior=tree.files.iter().filter(|stamp|stamp.parent==folder.id).cloned().collect::<Vec<_>>();
                let attempt=self.copy_in(&folder,reviewed,source,&prior,None,None,p,||{
                    source_tree.check()?;
                    self.check_created_tree(&tree)
                });
                match attempt{
                    Ok((_,stamp))=>{
                        tree.record_file(&folder,stamp)?;
                        p.published()?;
                        if let Err(e)=source_tree.check().and_then(|_|self.check_created_tree(&tree)){
                            return Err(format!("Uploaded and byte-verified {}/{count} files. {e} No later uploads attempted.",i+1))
                        }
                    }
                    Err(e)=>return Err(format!("Uploaded and byte-verified {i}/{count} files. Stopped at {}: {e} No later files attempted.",relative.display()))
                }
            }
            // Fileless trees still require exact final source and device manifests.
            source_tree.check()?;self.check_created_tree(&tree)?;p.check()?;
            Ok(format!("Created device folder tree {} ({} directories) and uploaded {count} byte-verified files ({} bytes). The local sources were not changed.",source_tree.name,tree.folders.len(),source_tree.size))
        })();
        result.map_err(|e|format!("{e} Confirmed {} folder(s), {} file(s). Any created or uncertain object remains on device under the reviewed parent; inspect it. No merge, rollback, deletion or automatic retry.",tree.folders.len(),tree.files.len()))
    }
    fn check_upload_format(&self,source:&SourceStamp,spec:UploadSpec)->WpdResult<()>{
        self.check_object_format(&source.id,&source.parent,&source.persistent,spec)
    }
    fn check_object_format(&self,id:&[u16],parent:&[u16],persistent:&[u16],spec:UploadSpec)->WpdResult<()>{
        if !spec.require_format{return Ok(())}
        let content=api(unsafe{self.0.Content()},"Open uploaded content")?;
        let properties=api(unsafe{content.Properties()},"Read uploaded format properties")?;
        let keys:IPortableDeviceKeyCollection=api(unsafe{CoCreateInstance(&PortableDeviceKeyCollection,None,CLSCTX_INPROC_SERVER)},"Create upload format query")?;
        for k in [&WPD_OBJECT_ID,&WPD_OBJECT_PARENT_ID,&WPD_OBJECT_PERSISTENT_UNIQUE_ID,&WPD_OBJECT_FORMAT]{
            api(unsafe{keys.Add(k)},"Add upload format query")?;
        }
        let idw=nul(id);
        let values=api(unsafe{properties.GetValues(PCWSTR(idw.as_ptr()),&keys)},"Verify uploaded object format")?;
        if property_string(&values,&WPD_OBJECT_ID).as_deref()!=Some(id)
            ||property_string(&values,&WPD_OBJECT_PARENT_ID).as_deref()!=Some(parent)
            ||property_string(&values,&WPD_OBJECT_PERSISTENT_UNIQUE_ID).as_deref()!=Some(persistent)
            ||!spec.accepts_format(unsafe{values.GetGuidValue(&WPD_OBJECT_FORMAT)}.ok()){
            return Err("The device did not confirm the reviewed media format and object identity.".into())
        }
        Ok(())
    }

    fn copy_in(&self,folder:&UploadFolder,reviewed:&ImportSource,source:&mut LockedImport,confirmed:&[SourceStamp],source_folder:Option<&ImportFolder>,created:Option<&CreatedFolder>,p:&TransferProgress,mut guard:impl FnMut()->WpdResult<()>)->WpdResult<(String,SourceStamp)>{
        p.check()?;
        source.check(reviewed)?;
        source.file.seek(SeekFrom::Start(0)).map_err(|e|format!("Cannot rewind locked source: {e}"))?;
        p.verifying.store(false,Ordering::Release);
        if let Some(created)=created{self.check_created_folder(created)?;}
        let before=self.upload_preflight(folder,&reviewed.name)?;
        before.require_confirmed(confirmed)?;
        if created.is_some(){before.require_exact_confirmed(confirmed)?;}
        p.check()?;
        let content=api(unsafe{self.0.Content()},"Open destination content")?;
        let values:IPortableDeviceValues=api(unsafe{CoCreateInstance(&PortableDeviceValues,None,CLSCTX_INPROC_SERVER)},"Create upload properties")?;
        let parent=nul(&folder.id);
        let name=nul(&reviewed.name.encode_utf16().collect::<Vec<_>>());
        let spec=UploadSpec::for_format(reviewed.format);
        unsafe{
            api(values.SetStringValue(&WPD_OBJECT_PARENT_ID,PCWSTR(parent.as_ptr())),"Set exact destination")?;
            api(values.SetStringValue(&WPD_OBJECT_NAME,PCWSTR(name.as_ptr())),"Set object name")?;
            api(values.SetStringValue(&WPD_OBJECT_ORIGINAL_FILE_NAME,PCWSTR(name.as_ptr())),"Set filename")?;
            api(values.SetUnsignedLargeIntegerValue(&WPD_OBJECT_SIZE,reviewed.size),"Set file size")?;
            api(values.SetGuidValue(&WPD_OBJECT_CONTENT_TYPE,&spec.content),"Set reviewed content type")?;
            api(values.SetGuidValue(&WPD_OBJECT_FORMAT,&spec.format),"Set reviewed file format")?;
        }
        if let Some(source_folder)=source_folder{source_folder.check()?;}
        guard()?;
        p.check()?;
        let mut stream=None;let mut optimal=0;let mut cookie=PWSTR(null_mut());
        let create=unsafe{content.CreateObjectWithPropertiesAndData(&values,&mut stream,&mut optimal,&mut cookie)};
        // The optional cookie belongs to COM even if creation fails.
        let _cookie=TaskStrings(vec![cookie]);
        api(create,"Create new upload stream").map_err(|e|format!("{e} Inspect the device folder before retrying."))?;
        let stream=stream.ok_or("Provider did not return an upload stream. Inspect the device folder.")?;
        let data:IPortableDeviceDataStream=match api(stream.cast(),"Open new object data stream"){
            Ok(data)=>data,Err(e)=>{let _=unsafe{stream.Revert()};return Err(format!("{e} Inspect the device folder; no commit requested."))}
        };
        // Revert only the not-yet-committed stream. Never call Delete or
        // update an existing object, even when commit/readback is uncertain.
        let precommit=(||->WpdResult<Catalog>{
            let mut writer=ResourceWriter(&stream);
            copy_exact(&mut source.file,&mut writer,reviewed.size,p)?;
            source.check(reviewed)?;
            if let Some(created)=created{self.check_created_folder(created)?;}
            guard()?;
            let latest=self.upload_preflight(folder,&reviewed.name)?;
            latest.require_confirmed(confirmed)?;
            if created.is_some(){latest.require_exact_confirmed(confirmed)?;}
            source.check(reviewed)?;
            if let Some(source_folder)=source_folder{source_folder.check()?;}
            p.begin_finalize()?;
            Ok(latest)
        })();
        let latest=match precommit{
            Ok(list)=>list,
            Err(e)=>{
                let reverted=unsafe{stream.Revert()}.is_ok();
                return Err(format!("{e} {} Inspect the device folder before retrying.",if reverted{"Uncommitted stream reverted."}else{"Stream revert could not be confirmed."}))
            }
        };
        let after_commit=(||->WpdResult<SourceStamp>{
            api(unsafe{stream.Commit(STGC_DEFAULT)},"Commit new object")?;
            let raw=api(unsafe{data.GetObjectID()},"Get new object ID")?;
            let id=TaskStrings(vec![raw]).read(0).ok_or("Provider returned no valid new object ID.")?;
            if before.entries.iter().chain(&latest.entries).any(|e|e.id==id)||confirmed.iter().any(|e|e.id==id)||id==folder.id||id==folder.parent{
                return Err("Provider returned an existing object ID, not a new object.".into())
            }
            drop(data);drop(stream);
            let actual=self.read_source(&id,&folder.id)?;
            if actual.name!=reviewed.name||actual.size!=reviewed.size||actual.content!=spec.content
                ||before.entries.iter().chain(&latest.entries).any(|e|e.copy.as_ref().is_some_and(|s|s.persistent==actual.persistent)||e.folder.as_ref().is_some_and(|f|f.persistent==actual.persistent))
                ||confirmed.iter().any(|e|e.persistent==actual.persistent)||actual.persistent==folder.persistent{
                return Err("The new object identity, name, type, or size does not match the reviewed upload.".into())
            }
            self.check_upload_format(&actual,spec)?;
            p.verifying.store(true,Ordering::Release);
            let mut readback=self.resource(&actual)?;
            source.file.seek(SeekFrom::Start(0)).map_err(|e|format!("Local readback seek failed: {e}"))?;
            verify_exact(&mut readback,&mut source.file,reviewed.size,p)?;
            self.check_source(&actual)?;
            self.check_upload_format(&actual,spec)?;
            source.check(reviewed)?;
            if &self.upload_folder(&folder.id,&folder.parent)?!=folder{
                return Err("The destination folder changed after commit.".into())
            }
            Ok(actual)
        })();
        let actual=after_commit.map_err(|e|format!("{e} An object may have been created on the device. Inspect the folder; WinRust will not delete or retry it."))?;
        Ok((format!("Uploaded and byte-verified {} bytes: {}. The local source was not changed.",reviewed.size,reviewed.name),actual))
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
                let original=property_string(&v,&WPD_OBJECT_ORIGINAL_FILE_NAME);
                let label=property_string(&v,&WPD_OBJECT_NAME);
                let collision_names=exact_names(&kind,original.as_deref(),label.as_deref());
                let name=original.or(label).map(|name|display_name(&name,"Unnamed object")).unwrap_or_else(||"Unnamed object".into());
                let size=if kind==ObjectKind::File{unsafe{v.GetUnsignedLargeIntegerValue(&WPD_OBJECT_SIZE)}.ok()}else{None};
                let copy=if kind==ObjectKind::File{source_stamp(&v,&id,parent)}else{None};
                let folder=if kind==ObjectKind::Folder{verified_folder(&v,&id,parent)}else{None};
                out.entries.push(Entry{id,name,kind,size,copy,folder,collision_names});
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
struct ResourceWriter<'a>(&'a IStream);
impl Write for ResourceWriter<'_>{
    fn write(&mut self,buf:&[u8])->io::Result<usize>{
        if buf.is_empty(){return Ok(0)}
        let len=buf.len().min(u32::MAX as usize);
        let mut written=0u32;
        let hr=unsafe{self.0.Write(buf.as_ptr().cast(),len as u32,Some(&mut written))};
        hr.ok().map_err(|e|io::Error::other(format!("Device stream write failed: 0x{:08X}",e.code().0 as u32)))?;
        if written==0||written as usize>len{return Err(io::Error::other("Invalid device stream write length"))}
        Ok(written as usize)
    }
    // Commit is an explicit, separately arbitrated operation, not a flush.
    fn flush(&mut self)->io::Result<()>{Ok(())}
}
const RUNNING:u8=0;
const CANCELLED:u8=1;
const FINALIZING:u8=2;
const CREATING_FOLDER:u8=3;
struct TransferProgress{total:u64,written:AtomicU64,verified:AtomicU64,verifying:AtomicBool,state:AtomicU8,items:usize,completed:AtomicUsize,stop_after_current:AtomicBool}
impl TransferProgress{
    fn new(total:u64)->Self{Self::batch(total,1)}
    fn batch(total:u64,items:usize)->Self{Self{total,written:AtomicU64::new(0),verified:AtomicU64::new(0),verifying:AtomicBool::new(false),state:AtomicU8::new(RUNNING),items,completed:AtomicUsize::new(0),stop_after_current:AtomicBool::new(false)}}
    fn cancel(&self)->bool{self.state.compare_exchange(RUNNING,CANCELLED,Ordering::AcqRel,Ordering::Acquire).is_ok()}
    fn stop(&self){self.stop_after_current.store(true,Ordering::Release);self.cancel();}
    fn check(&self)->WpdResult<()>{
        if self.state.load(Ordering::Acquire)!=CANCELLED{Ok(())}else{Err("Copy canceled before final publication.".into())}
    }
    fn begin_finalize(&self)->WpdResult<()>{
        self.state.compare_exchange(RUNNING,FINALIZING,Ordering::AcqRel,Ordering::Acquire).map(|_|()).map_err(|_|"Copy canceled before final publication.".into())
    }
    fn begin_folder_create(&self)->WpdResult<()>{
        self.state.compare_exchange(RUNNING,CREATING_FOLDER,Ordering::AcqRel,Ordering::Acquire).map(|_|()).map_err(|_|"Copy canceled before folder creation.".into())
    }
    fn folder_created(&self)->WpdResult<()>{
        self.state.compare_exchange(CREATING_FOLDER,RUNNING,Ordering::AcqRel,Ordering::Acquire).map_err(|_|"Folder creation state could not be confirmed.")?;
        if self.stop_after_current.load(Ordering::Acquire){self.cancel();}
        Ok(())
    }
    // Only the worker transitions out of FINALIZING, after confirmed local
    // publication or confirmed device commit and readback. Cancellation during publication cannot undo a file; it
    // becomes available again for the next item, never rolls back completed files.
    fn published(&self)->WpdResult<usize>{
        let done=self.completed.load(Ordering::Acquire);
        if self.state.load(Ordering::Acquire)!=FINALIZING||done>=self.items{return Err("Publication state could not be confirmed.".into())}
        let done=done+1;
        self.completed.store(done,Ordering::Release);
        if done<self.items{
            self.verifying.store(false,Ordering::Release);
            self.state.store(RUNNING,Ordering::Release);
            if self.stop_after_current.load(Ordering::Acquire){self.cancel();}
        }
        Ok(done)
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
        let n=reader.read(&mut buffer[..want]).map_err(|e|format!("Source read failed: {e}"))?;
        if n==0||n>want{return Err("Resource ended before the reviewed size or returned invalid data.".into())}
        p.check()?;
        writer.write_all(&buffer[..n]).map_err(|e|format!("Destination write failed: {e}"))?;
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
// Review every exact source and both destination names before any export.
// The bounded first batch is ASCII-only; do not guess the target volume's
// Unicode equivalence or case rules. Single-file copy-out keeps Unicode support.
fn validate_copy_sources(sources:&[SourceStamp])->WpdResult<u64>{
    let first=sources.first().ok_or("No files selected.")?;
    if sources.len()>MAX_TRANSFER_BATCH{return Err("Select at most sixteen files.".into())}
    if !valid_id(&first.parent){return Err("Invalid selected folder identity.".into())}
    let mut names=HashSet::new();let mut ids=HashSet::new();let mut persistent=HashSet::new();
    let mut total=0u64;
    for source in sources{
        if source.parent!=first.parent||source.id==source.parent||!valid_id(&source.id)||!valid_id(&source.persistent)
            ||!ids.insert(source.id.as_slice())||!persistent.insert(source.persistent.as_slice())
            ||!valid_leaf(&source.name)||source.size>MAX_COPY_BYTES{
            return Err("A selected file has a duplicate, invalid or mismatched identity/name/size.".into())
        }
        if sources.len()>1{
            if !source.name.is_ascii(){return Err("Batch copy-out requires ASCII filenames; copy other files individually.".into())}
            let name=source.name.to_ascii_lowercase();
            if !names.insert(name.clone())||!names.insert(format!("{name}.winrust-partial")){
                return Err("Selected final or temporary filenames conflict. Select different files.".into())
            }
        }
        total=total.checked_add(source.size).ok_or("Batch size overflow.")?;
        if total>MAX_BATCH_BYTES{return Err("Select at most 32 GiB per batch.".into())}
    }
    Ok(total)
}
struct CopyItem{source:SourceStamp,target:Target}
struct FolderExport{folder:UploadFolder,sources:Vec<SourceStamp>}
impl FolderExport{
    fn check_catalog(&self,catalog:&Catalog)->WpdResult<()>{
        if catalog.flat_sources(&self.folder)?!=self.sources{return Err("The source folder contents changed. No later files copied; review again.".into())}
        Ok(())
    }
}
struct TreeCopyPlan{source:TreeExport,destination:NewLocalTree}
struct CopyPlan{token:u64,size:u64,items:Vec<CopyItem>,folder:Option<FolderExport>,tree:Option<TreeCopyPlan>}
struct ImportPlan{token:u64,device_id:Vec<u16>,size:u64,items:Vec<ImportSource>,folder:UploadFolder,source_folder:Option<ImportFolder>,new_folder:Option<String>,tree:Option<ImportTree>}
#[derive(Clone,Debug)]
struct ImportItemPreview{source:PathBuf,name:String,size:u64,format:ImportFormat}
#[derive(Clone,Debug)]
struct DirectoryPreview{source:String,destination:String}
#[derive(Clone,Debug)]
struct ImportPreview{token:u64,size:u64,items:Vec<ImportItemPreview>,folders:Vec<DirectoryPreview>,folder:String,trail:String,source_folder:Option<String>,new_folder:Option<String>,tree:bool}
impl ImportPreview{
    fn pages(&self)->usize{self.folders.len()+self.items.len()}
}
#[derive(Clone,Debug)]
struct CopyItemPreview{name:String,size:u64,final_path:PathBuf,partial_path:PathBuf}
#[derive(Clone,Debug)]
struct CopyPreview{token:u64,size:u64,items:Vec<CopyItemPreview>,folders:Vec<DirectoryPreview>,folder:Option<String>,tree:bool}
impl CopyPreview{
    fn pages(&self)->usize{self.folders.len()+self.items.len()}
}
fn relative_label(path:&std::path::Path)->WpdResult<String>{
    Ok(path.components().map(|part|part.as_os_str().to_str().map(str::to_owned).ok_or("Unreviewable tree path.")).collect::<Result<Vec<_>,_>>()?.join(" / "))
}
fn append_trail(base:&str,relative:&std::path::Path)->WpdResult<String>{
    let suffix=relative_label(relative)?;
    Ok(if suffix.is_empty(){base.to_owned()}else{format!("{base} / {suffix}")})
}
enum Request{
    Devices,Refresh,Back,Open{revision:u64,index:usize},
    PrepareCopy{revision:u64,indices:Vec<usize>,folder:PathBuf,tree:bool},
    Export{token:u64,progress:Arc<TransferProgress>,slot:ExclusiveSlot},
    PrepareImport{revision:u64,paths:Vec<PathBuf>},
    PrepareImportFolder{revision:u64,path:PathBuf,preserve:bool},
    Import{token:u64,progress:Arc<TransferProgress>,slot:ExclusiveSlot},
    DiscardReview,
}
enum Response{Listing(WpdResult<Snapshot>),Review(WpdResult<CopyPreview>),Export(WpdResult<String>),ImportReview(WpdResult<ImportPreview>),Import(WpdResult<String>,WpdResult<Snapshot>)}
#[derive(Clone,Debug)]
struct Snapshot{revision:u64,trail:Vec<String>,rows:Vec<DisplayRow>,partial:bool,can_import:bool}
impl Snapshot{
    fn empty()->Self{Self{revision:0,trail:Vec::new(),rows:Vec::new(),partial:false,can_import:false}}
}
#[derive(Clone)]
struct Folder{id:Vec<u16>,name:String,kind:ObjectKind}
struct Session{device:Device,device_id:Vec<u16>,stack:Vec<Folder>}
struct Browser{session:Option<Session>,catalog:Catalog,revision:u64,pending:Option<CopyPlan>,pending_import:Option<ImportPlan>,last_token:u64}
impl Browser{
    fn new()->Self{Self{session:None,catalog:Catalog::empty(),revision:0,pending:None,pending_import:None,last_token:0}}
    fn reset(&mut self){
        self.pending=None;self.pending_import=None;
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
            s.stack.push(Folder{id:entry.id,name:entry.name,kind:entry.kind});
            self.catalog=catalog;
        }else{
            if entry.kind!=ObjectKind::Device{return Err("The device listing changed.".into())}
            let device=Device::open(&entry.id)?;
            let id=root_id();
            let catalog=device.children(&id)?;
            self.session=Some(Session{device,device_id:entry.id,stack:vec![Folder{id,name:entry.name,kind:ObjectKind::Device}]});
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
    fn prepare_copy(&mut self,revision:u64,indices:&[usize],folder:PathBuf,tree:bool)->WpdResult<CopyPreview>{
        self.pending=None;self.pending_import=None;
        if revision!=self.revision{return Err("The listing changed before review. Refresh the device.".into())}
        if indices.is_empty()||indices.len()>MAX_TRANSFER_BATCH{return Err("Select one to sixteen files.".into())}
        let session=self.session.as_ref().ok_or("No device session is open.")?;
        let current=&session.stack.last().ok_or("The device folder is unavailable.")?.id;
        if tree{
            if indices.len()!=1||self.catalog.partial{return Err("Select one fully listed device folder.".into())}
            let entry=self.catalog.entries.get(indices[0]).filter(|e|e.kind==ObjectKind::Folder).ok_or("Select an ordinary device folder.")?;
            let root=entry.folder.as_ref().filter(|f|&f.parent==current&&f.id==entry.id&&f.name==entry.name&&f.name.is_ascii())
                .ok_or("The selected folder has no exact reviewable name or identity.")?;
            if !may_descend(&session.stack,&root.id){return Err("The selected folder repeats an ancestor.".into())}
            let source=session.device.review_tree(root)?;
            let dirs=source.folders.iter().map(|dir|dir.relative.clone()).collect::<Vec<_>>();
            let files=source.files.iter().map(|file|file.relative.clone()).collect::<Vec<_>>();
            let destination=NewLocalTree::review(&folder,&root.name,&dirs,&files)?;
            let mut previews=Vec::with_capacity(source.files.len());
            for file in &source.files{
                session.device.check_source(&file.stamp)?;
                let final_path=destination.root.join(&file.relative);
                let partial_path=final_path.with_file_name(format!("{}.winrust-partial",file.stamp.name));
                previews.push(CopyItemPreview{name:file.relative.display().to_string(),size:file.stamp.size,final_path,partial_path});
            }
            session.device.check_tree(&source)?;
            let label=format!("{} / {}",session.stack.iter().map(|p|p.name.as_str()).collect::<Vec<_>>().join(" / "),root.name);
            if !reviewable_trail(&label){return Err("The displayed device folder trail cannot be safely reviewed.".into())}
            self.last_token=self.last_token.checked_add(1).ok_or("Review limit reached. Reopen the device browser.")?;
            let token=self.last_token;
            let size=source.size;
            // Every directory, including an empty root or leaf, gets its
            // own exact review page. The file count remains independent.
            let folders=source.folders.iter().map(|dir|->WpdResult<DirectoryPreview>{
                Ok(DirectoryPreview{source:append_trail(&label,&dir.relative)?,destination:if dir.relative.as_os_str().is_empty(){destination.root.display().to_string()}else{destination.root.join(&dir.relative).display().to_string()}})
            }).collect::<WpdResult<Vec<_>>>()?;
            self.pending=Some(CopyPlan{token,size,items:vec![],folder:None,tree:Some(TreeCopyPlan{source,destination})});
            return Ok(CopyPreview{token,size,items:previews,folders,folder:Some(label),tree:true})
        }
        let folder_export=if indices.len()==1{
            if let Some(entry)=self.catalog.entries.get(indices[0]).filter(|e|e.kind==ObjectKind::Folder){
                if self.catalog.partial{return Err("The parent listing is incomplete. Refresh before copying folder contents.".into())}
                let stamp=entry.folder.as_ref().filter(|f|&f.parent==current&&f.id==entry.id&&f.name==entry.name&&f.name.is_ascii())
                    .ok_or("The selected folder has no exact reviewable name or persistent identity.")?;
                if !may_descend(&session.stack,&stamp.id)||session.device.upload_folder(&stamp.id,current)?!=*stamp{
                    return Err("The selected folder identity changed. Refresh before copying.".into())
                }
                let sources=session.device.children(&stamp.id)?.flat_sources(stamp)?;
                Some(FolderExport{folder:stamp.clone(),sources})
            }else{None}
        }else{None};
        let sources=if let Some(reviewed)=&folder_export{reviewed.sources.clone()}else{
            indices.iter().map(|index|self.catalog.entries.get(*index).and_then(|e|e.copy.clone())
                .ok_or_else(||"A selected file has no verifiable export identity, name or size.".to_owned())).collect::<WpdResult<Vec<_>>>()?
        };
        let size=validate_copy_sources(&sources)?;
        let mut items:Vec<CopyItem>=Vec::with_capacity(sources.len());
        let mut previews=Vec::with_capacity(sources.len());
        for source in sources{
            if folder_export.as_ref().map(|f|&f.folder.id).unwrap_or(current)!=&source.parent{return Err("The selected folder changed.".into())}
            session.device.check_source(&source)?;
            let target=Target::review(&folder,&source.name)?;
            if items.first().is_some_and(|i|!i.target.same_parent(&target)){return Err("The destination folder changed during review.".into())}
            previews.push(CopyItemPreview{name:source.name.clone(),size:source.size,final_path:target.final_path.clone(),partial_path:target.partial_path.clone()});
            items.push(CopyItem{source,target});
        }
        if let Some(reviewed)=&folder_export{session.device.check_flat_folder(reviewed)?;}
        // Ancestor labels are display context; the leaf is the exact verified
        // ASCII folder name, never a synthesized filesystem path.
        let folder_label=folder_export.as_ref().map(|f|format!("{} / {}",session.stack.iter().map(|p|p.name.as_str()).collect::<Vec<_>>().join(" / "),f.folder.name));
        if folder_label.as_ref().is_some_and(|label|!reviewable_trail(label)){
            return Err("The displayed device folder trail cannot be safely reviewed.".into())
        }
        self.last_token=self.last_token.checked_add(1).ok_or("Review limit reached. Reopen the device browser.")?;
        let token=self.last_token;
        self.pending=Some(CopyPlan{token,size,items,folder:folder_export,tree:None});
        Ok(CopyPreview{token,size,items:previews,folders:vec![],folder:folder_label,tree:false})
    }
    fn export(&mut self,token:u64,progress:Arc<TransferProgress>,_slot:ExclusiveSlot)->WpdResult<String>{
        let plan=self.pending.take().filter(|p|p.token==token).ok_or("The copy review expired. Review again.")?;
        if progress.total!=plan.size||progress.items!=plan.tree.as_ref().map(|tree|tree.source.files.len()).unwrap_or(plan.items.len()){return Err("The reviewed resource count or size changed.".into())}
        let session=self.session.as_ref().ok_or("The device session closed.")?;
        let current=&session.stack.last().ok_or("The device folder is unavailable.")?.id;
        if let Some(tree)=&plan.tree{return session.device.export_tree(tree,current,&progress)}
        if let Some(folder)=&plan.folder{
            progress.check()?;
            if &folder.folder.parent!=current{return Err("The reviewed source folder's parent changed.".into())}
            session.device.check_flat_folder(folder)?;
        }
        // Review and execution both preflight every item. Locks are reopened
        // and identities checked again immediately before each individual copy.
        for item in &plan.items{
            let checked=(||->WpdResult<()>{
                progress.check()?;
                if plan.folder.as_ref().map(|f|&f.folder.id).unwrap_or(current)!=&item.source.parent{return Err("The selected folder changed.".into())}
                session.device.check_source(&item.source)?;
                item.target.preflight()?;
                Ok(())
            })();
            if let Err(e)=checked{return Err(format!("No files copied. Preflight failed for {}: {e}",item.source.name))}
        }
        let count=plan.items.len();
        for (i,item) in plan.items.iter().enumerate(){
            match session.device.copy_out(item,plan.folder.as_ref(),&progress,|_|Ok(())){
                Ok((status,_))=>{
                    progress.published()?;
                    if count==1&&plan.folder.is_none(){return Ok(status)}
                }
                Err(e)=>return Err(format!("Copied and verified {i}/{count} files. Stopped at {}: {e} No later items attempted.",item.source.name)),
            }
        }
        let what=if plan.folder.is_some(){"Reviewed flat folder contents"}else{"Selected files"};
        Ok(format!("{what}: copied and byte-verified {count} files ({} bytes). The device sources were not changed.",plan.size))
    }
    fn prepare_import(&mut self,revision:u64,paths:&[PathBuf],source_folder:Option<PathBuf>,preserve:bool)->WpdResult<ImportPreview>{
        self.pending=None;self.pending_import=None;
        if revision!=self.revision{return Err("The listing changed before review. Refresh the device.".into())}
        if preserve&&source_folder.is_none()||source_folder.is_some()&&!paths.is_empty()||source_folder.is_none()&&(paths.is_empty()||paths.len()>MAX_TRANSFER_BATCH){
            return Err("Select one to sixteen files or one supported source folder tree.".into())
        }
        let session=self.session.as_ref().ok_or("No device session is open.")?;
        let [..,parent,folder]=session.stack.as_slice()else{return Err("Open an ordinary device folder first.".into())};
        if folder.kind!=ObjectKind::Folder{return Err("Copy-in is supported only in ordinary device folders.".into())}
        let (source_folder,sources,tree)=if let Some(path)=source_folder{
            match ImportFolder::review(&path){
                Ok((folder,items))=>(Some(folder),items,None),
                Err(_) if preserve=>{
                    let (tree,items)=ImportTree::review(&path)?;
                    (None,items,Some(tree))
                }
                Err(e)=>return Err(e),
            }
        }else{
            (None,paths.iter().map(|path|ImportSource::review(path)).collect::<WpdResult<Vec<_>>>()?,None)
        };
        let size=if let Some(tree)=&tree{tree.size}else{ImportSource::validate_batch(&sources)?};
        let target=session.device.upload_folder(&folder.id,&parent.id)?;
        let new_folder=if let Some(tree)=&tree{Some(tree.name.clone())}else if preserve{Some(source_folder.as_ref().ok_or("Select a source folder.")?.preserved_name()?)}else{None};
        let trail=session.stack.iter().map(|p|p.name.as_str()).collect::<Vec<_>>().join(" / ");
        // Check every proposed name against the same complete destination
        // catalog before displaying review, without opening write access.
        if let Some(name)=&new_folder{session.device.new_folder_preflight(&target,name)?;}
        else{
            let first=sources.first().ok_or("No files selected.")?;
            let catalog=session.device.upload_preflight(&target,&first.name)?;
            for source in &sources{catalog.require_free_name(&source.name)?;}
        }
        if let Some(folder)=&source_folder{folder.check()?;}
        if let Some(tree)=&tree{tree.check()?;}
        self.last_token=self.last_token.checked_add(1).ok_or("Review limit reached. Reopen the device browser.")?;
        let token=self.last_token;
        if !reviewable_trail(&trail){return Err("The device folder trail cannot be safely reviewed.".into())}
        let items=sources.iter().map(|source|->WpdResult<ImportItemPreview>{
            let name=if let Some(tree)=&tree{
                relative_label(&tree.relative_file(source)?)?
            }else{source.name.clone()};
            Ok(ImportItemPreview{source:source.path.clone(),name,size:source.size,format:source.format})
        }).collect::<WpdResult<Vec<_>>>()?;
        let folders=if let Some(tree)=&tree{
            let base=format!("{trail} / {}",tree.name);
            tree.folders.iter().map(|dir|->WpdResult<DirectoryPreview>{
                let path=if dir.relative.as_os_str().is_empty(){tree.path.clone()}else{tree.path.join(&dir.relative)};
                Ok(DirectoryPreview{source:path.display().to_string(),destination:append_trail(&base,&dir.relative)?})
            }).collect::<WpdResult<Vec<_>>>()?
        }else{vec![]};
        let preview=ImportPreview{token,size,items,folders,folder:target.name.clone(),trail,source_folder:tree.as_ref().map(|f|f.path.display().to_string()).or_else(||source_folder.as_ref().map(|f|f.path.display().to_string())),new_folder:new_folder.clone(),tree:tree.is_some()};
        self.pending_import=Some(ImportPlan{token,device_id:session.device_id.clone(),size,items:sources,folder:target,source_folder,new_folder,tree});
        Ok(preview)
    }
    fn import(&mut self,token:u64,progress:Arc<TransferProgress>,_slot:ExclusiveSlot)->WpdResult<String>{
        let plan=self.pending_import.take().filter(|p|p.token==token).ok_or("The copy-in review expired. Review again.")?;
        if progress.total!=plan.size||progress.items!=plan.items.len(){return Err("The reviewed source count or size changed.".into())}
        let session=self.session.as_ref().ok_or("The device session closed.")?;
        if session.device_id!=plan.device_id||session.stack.last().map(|f|&f.id)!=Some(&plan.folder.id){
            return Err("The selected device or folder changed.".into())
        }
        if let Some(tree)=&plan.tree{
            let (_directory_locks,mut files)=tree.lock_all(&plan.items,||progress.check()).map_err(|e|format!("No files uploaded. Local tree preflight failed: {e}"))?;
            progress.check()?;
            let write_device=Device::open_access(&plan.device_id,true)?;
            return write_device.import_tree(tree,&plan.items,&mut files,&plan.folder,&progress)
        }
        // Freeze all local files, their directory chains and reviewed signatures
        // before opening a separate read/write session. On any refusal, none
        // is uploaded and the local locks are released.
        let mut locked=ImportSource::lock_batch(&plan.items,||progress.check()).map_err(|e|format!("No files uploaded. Local preflight failed: {e}"))?;
        if let Some(folder)=&plan.source_folder{folder.check().map_err(|e|format!("No files uploaded. Source folder preflight failed: {e}"))?;}
        progress.check()?;
        let write_device=Device::open_access(&plan.device_id,true)?;
        let created=if let Some(name)=&plan.new_folder{
            let source=plan.source_folder.as_ref().ok_or("Missing reviewed folder manifest.")?;
            if source.preserved_name()?!=*name{return Err("The source folder name changed.".into())}
            Some(write_device.create_upload_folder(&plan.folder,name,&progress,||source.check())?)
        }else{None};
        let target=created.as_ref().map(|new|&new.folder).unwrap_or(&plan.folder);
        let outcome=(||->WpdResult<String>{
        if created.is_some(){progress.folder_created().and_then(|_|progress.check()).map_err(|e|format!("No files uploaded. {e}"))?;}
        if let Some(source)=&plan.source_folder{source.check()?;}
        if let Some(new)=&created{write_device.check_created_folder(new)?;}
        let first=plan.items.first().ok_or("No files selected.")?;
        let catalog=write_device.upload_preflight(target,&first.name)?;
        if created.is_some(){catalog.require_exact_confirmed(&[])?;}
        for source in &plan.items{
            progress.check()?;
            catalog.require_free_name(&source.name).map_err(|e|format!("No files uploaded. Destination preflight failed for {}: {e}",source.name))?;
        }
        // Keep all sources locked and the exclusive slot for the entire batch.
        // Each item independently rechecks the destination, commits once, and
        // verifies its exact new object/format/bytes, before attempting the next.
        let count=plan.items.len();
        let mut confirmed=Vec::with_capacity(count);
        for (i,(reviewed,source)) in plan.items.iter().zip(locked.iter_mut()).enumerate(){
            match write_device.copy_in(target,reviewed,source,&confirmed,plan.source_folder.as_ref(),created.as_ref(),&progress,||Ok(())){
                Ok((status,stamp))=>{
                    confirmed.push(stamp);
                    progress.published()?;
                    if let Some(new)=&created{
                        let verified=write_device.check_created_folder(new).and_then(|_|write_device.children(&new.folder.id)).and_then(|catalog|catalog.require_exact_confirmed(&confirmed));
                        if let Err(e)=verified{return Err(format!("Uploaded and byte-verified {}/{count} files. {e} No later files attempted.",i+1))}
                    }
                    // Count this object only after exact readback. If the
                    // local namespace changed during commit/readback, stop
                    // without claiming that the whole folder was transferred.
                    if let Some(folder)=&plan.source_folder{
                        if let Err(e)=folder.check(){
                            return Err(format!("Uploaded and byte-verified {}/{count} reviewed files. {e} No later files attempted.",i+1))
                        }
                    }else if count==1{return Ok(status)}
                }
                Err(e)=>return Err(format!("Uploaded and byte-verified {i}/{count} files. Stopped at {}: {e} No later files attempted.",reviewed.name))
            }
        }
        let what=if let Some(new)=&created{format!("Created and verified folder {}",new.folder.name)}else if plan.source_folder.is_some(){"Reviewed flat folder contents".into()}else{"Selected files".into()};
        Ok(format!("{what}: uploaded and byte-verified {count} files ({} bytes). The local sources were not changed.",plan.size))
        })();
        if let Some(new)=&created{
            outcome.map_err(|e|format!("New folder {} was created and verified. {e} Folder and any confirmed files retained; inspect the device. No rollback or automatic retry.",new.folder.name))
        }else{outcome}
    }
    fn snapshot(&self)->Snapshot{
        Snapshot{
            revision:self.revision,
            trail:self.session.as_ref().map(|s|s.stack.iter().map(|p|p.name.clone()).collect()).unwrap_or_default(),
            rows:self.catalog.entries.iter().map(DisplayRow::from).collect(),
            partial:self.catalog.partial,
            can_import:!self.catalog.partial&&self.session.as_ref().and_then(|s|s.stack.last()).is_some_and(|f|f.kind==ObjectKind::Folder),
        }
    }
    fn handle(&mut self,request:Request)->WpdResult<Snapshot>{
        self.pending=None;self.pending_import=None;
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
fn reviewable_trail(label:&str)->bool{
    !label.chars().any(|c|c.is_control()||matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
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
            Request::PrepareCopy{revision,indices,folder,tree}=>Response::Review(browser.prepare_copy(revision,&indices,folder,tree)),
            Request::Export{token,progress,slot}=>Response::Export(browser.export(token,progress,slot)),
            Request::PrepareImport{revision,paths}=>Response::ImportReview(browser.prepare_import(revision,&paths,None,false)),
            Request::PrepareImportFolder{revision,path,preserve}=>Response::ImportReview(browser.prepare_import(revision,&[],Some(path),preserve)),
            Request::Import{token,progress,slot}=>{
                let result=browser.import(token,progress,slot);
                // Always invalidate stale navigation rows after an upload attempt.
                let listing=browser.handle(Request::Refresh);
                Response::Import(result,listing)
            }
            Request::DiscardReview=>{browser.pending=None;browser.pending_import=None;Response::Listing(Ok(browser.snapshot()))}
            other=>Response::Listing(browser.handle(other)),
        };
        if let Response::Export(result)|Response::Import(result,_)=&response{
            let status=match result{Ok(text)|Err(text)=>text.clone()};
            crate::fm::live::post_boxed(owner,crate::fm::live::MSG_SAY,status);
            // A failed/canceled export may still have completed files or a retained partial sibling.
            if result.is_ok()||matches!(&response,Response::Export(_)){winrust_ui::window::post(owner,crate::fm::live::MSG_RELOAD,0,0);}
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
const COPY_IN:Id=17;
const SELECT_BATCH:Id=18;
const COPY_SELECTED:Id=19;
const FOLDER_IN:Id=20;
const PRESERVE_FOLDER_IN:Id=21;
const ROW:Id=30;
const COPY_ROW:Id=50;
const FOLDER_COPY_ROW:Id=60;
const REVIEW_CANCEL:Id=70;
const REVIEW_GO:Id=71;
const CANCEL_COPY:Id=72;
const CANCEL_CLOSE:Id=73;
const REVIEW_PREV:Id=74;
const REVIEW_NEXT:Id=75;
const TREE_COPY_ROW:Id=80;

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum ImportChoice{Files,Contents,PreserveFolder}
struct DeviceDialog{
    hwnd:isize,owner:isize,tx:Option<Sender<Request>>,rx:Option<Receiver<Response>>,
    snapshot:Snapshot,page:usize,busy:bool,error:String,status:String,
    selecting:bool,selected:Vec<usize>,
    near:Option<PathBuf>,open_device:Option<String>,picker:Option<Picker>,pick_source:Option<(u64,Vec<usize>,bool)>,pick_import:Option<(u64,ImportChoice)>,
    review:Option<CopyPreview>,import_review:Option<ImportPreview>,review_fitted:bool,review_page:usize,review_seen:Vec<bool>,progress:Option<Arc<TransferProgress>>,progress_import:bool,allow_close:bool,
}
impl DeviceDialog{
    fn new()->Self{Self{hwnd:0,owner:0,tx:None,rx:None,snapshot:Snapshot::empty(),page:0,busy:false,error:String::new(),status:String::new(),selecting:false,selected:Vec::new(),near:None,open_device:None,picker:None,pick_source:None,pick_import:None,review:None,import_review:None,review_fitted:false,review_page:0,review_seen:Vec::new(),progress:None,progress_import:false,allow_close:false}}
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
        if self.busy||self.selecting||!self.error.is_empty()||item>=PAGE{return None}
        let index=self.page.checked_mul(PAGE)?.checked_add(item)?;
        self.snapshot.rows.get(index).filter(|r|r.kind.navigable()).map(|_|index)
    }
    fn copy_index(&self,id:Id)->Option<usize>{
        let item=id.checked_sub(COPY_ROW)? as usize;
        if self.busy||!self.error.is_empty()||item>=PAGE{return None}
        let index=self.page.checked_mul(PAGE)?.checked_add(item)?;
        self.snapshot.rows.get(index).filter(|r|if self.selecting{r.batchable}else{r.copyable}).map(|_|index)
    }
    fn folder_copy_index(&self,id:Id)->Option<usize>{
        let item=id.checked_sub(FOLDER_COPY_ROW)? as usize;
        if self.busy||self.selecting||!self.error.is_empty()||self.snapshot.partial||self.snapshot.trail.is_empty()||item>=PAGE{return None}
        let index=self.page.checked_mul(PAGE)?.checked_add(item)?;
        self.snapshot.rows.get(index).filter(|r|r.kind==ObjectKind::Folder&&r.folder_copyable).map(|_|index)
    }
    fn tree_copy_index(&self,id:Id)->Option<usize>{
        let item=id.checked_sub(TREE_COPY_ROW)?;
        if item as usize>=PAGE{return None}
        self.folder_copy_index(FOLDER_COPY_ROW+item)
    }
    fn clear_selection(&mut self){self.selecting=false;self.selected.clear();}
    fn toggle_batch(&mut self){
        if self.busy||!self.error.is_empty(){return}
        self.status.clear();
        if self.selecting{self.clear_selection();}
        else if self.snapshot.rows.iter().filter(|r|r.batchable).count()>=2{self.selecting=true;}
    }
    fn selected_bytes(&self)->Option<u64>{
        self.selected.iter().try_fold(0u64,|total,i|total.checked_add(self.snapshot.rows.get(*i)?.size?))
    }
    fn toggle_selected(&mut self,index:usize){
        if !self.selecting||self.busy||!self.error.is_empty(){return}
        if let Some(i)=self.selected.iter().position(|&i|i==index){self.selected.remove(i);self.status.clear();return}
        let Some(row)=self.snapshot.rows.get(index).filter(|r|r.batchable)else{return};
        if self.selected.len()>=MAX_TRANSFER_BATCH{
            self.status="Select at most sixteen files.".into();return
        }
        if self.selected_bytes().and_then(|n|n.checked_add(row.size?)).is_none_or(|n|n>MAX_BATCH_BYTES){
            self.status="Select at most 32 GiB per batch.".into();return
        }
        self.selected.push(index);self.status.clear();
    }
    fn choose_folder(&mut self,indices:Vec<usize>,cx:&mut Cx,tree:bool){
        if tree&&(indices.len()!=1||!indices.first().and_then(|i|self.snapshot.rows.get(*i)).is_some_and(|r|r.kind==ObjectKind::Folder&&r.folder_copyable)){return}
        if self.busy||!self.error.is_empty()||indices.is_empty()||indices.len()>MAX_TRANSFER_BATCH
            ||indices.iter().any(|&i|!self.snapshot.rows.get(i).is_some_and(|r|r.copyable&&(indices.len()==1||r.batchable)
                ||indices.len()==1&&!self.selecting&&!self.snapshot.partial&&!self.snapshot.trail.is_empty()&&r.kind==ObjectKind::Folder&&r.folder_copyable)){return}
        self.pick_import=None;self.pick_source=Some((self.snapshot.revision,indices,tree));
        let near=self.near.as_ref().map(|p|p.join("placeholder"));
        self.picker=Some(Picker::folder_with_title(near.as_deref(),if tree{"Select parent for a new local folder tree"}else{"Select local destination folder"},cx).local_only().with_new_folder());
        cx.invalidate();
    }
    fn choose_upload(&mut self,cx:&mut Cx,mode:ImportChoice){
        if self.busy||self.selecting||!self.snapshot.can_import||!self.error.is_empty(){return}
        self.pick_source=None;self.pick_import=Some((self.snapshot.revision,mode));
        let near=self.near.as_ref().map(|p|p.join("placeholder"));
        self.picker=Some(if mode!=ImportChoice::Files{
            Picker::folder_with_title(near.as_deref(),if mode==ImportChoice::PreserveFolder{"Select local folder to create on device"}else{"Select local folder contents to copy in"},cx).local_only()
        }else{
            Picker::open_filtered_multi(near.as_deref(),"Select local files to copy in","Supported media, documents, archives, TXT, BIN",IMPORT_EXTENSIONS,cx).with_selection_limit(MAX_TRANSFER_BATCH).local_only()
        });
        cx.invalidate();
    }
    fn picker_choice(&mut self,choice:Option<Choice>,cx:&mut Cx){
        let Some(choice)=choice else{return};
        self.picker=None;
        let source=self.pick_source.take();
        if let Some((revision,folder_mode))=self.pick_import.take(){
            match (folder_mode,choice){
                (ImportChoice::Files,Choice::Open(paths))=>{
                    if !paths.is_empty()&&paths.len()<=MAX_TRANSFER_BATCH{
                        self.near=paths.first().and_then(|path|path.parent()).map(std::path::Path::to_owned);
                        self.request(Request::PrepareImport{revision,paths});
                    }else{self.error="Select one to sixteen local files.".into();}
                }
                (ImportChoice::Contents|ImportChoice::PreserveFolder,Choice::Folder(path))=>{
                    self.near=Some(path.clone());
                    self.request(Request::PrepareImportFolder{revision,path,preserve:folder_mode==ImportChoice::PreserveFolder});
                }
                _=>{}
            }
        }else if let (Choice::Folder(folder),Some((revision,indices,tree)))=(choice,source){
            self.near=Some(folder.clone());
            self.request(Request::PrepareCopy{revision,indices,folder,tree});
        }
        cx.invalidate();
    }
    fn review_count(&self)->usize{
        self.import_review.as_ref().map(ImportPreview::pages).or_else(||self.review.as_ref().map(CopyPreview::pages)).unwrap_or(0)
    }
    fn review_ready(&self)->bool{
        let count=self.review_count();
        self.review_fitted&&count>0&&self.review_seen.len()==count&&self.review_seen.iter().all(|seen|*seen)
    }
    fn move_review(&mut self,forward:bool){
        let count=self.review_count();
        if count==0{return}
        let next=if forward{self.review_page.saturating_add(1).min(count-1)}
            else{self.review_page.saturating_sub(1)};
        if next!=self.review_page{self.review_page=next;self.review_fitted=false;}
    }
    fn confirm_copy(&mut self,cx:&mut Cx){
        if self.busy||!self.review_ready(){return}
        let (token,size,items,import)=if let Some(review)=&self.import_review{(review.token,review.size,review.items.len(),true)}
            else if let Some(review)=&self.review{(review.token,review.size,review.items.len(),false)}else{return};
        let Some(slot)=ExclusiveSlot::acquire()else{
            self.status="A file operation is active. Try again when it finishes.".into();cx.invalidate();return
        };
        let progress=Arc::new(if items==1{TransferProgress::new(size)}else{TransferProgress::batch(size,items)});
        self.progress=Some(progress.clone());self.progress_import=import;
        self.review=None;self.import_review=None;self.review_fitted=false;self.review_seen.clear();self.review_page=0;self.allow_close=false;self.clear_selection();
        self.request(if import{Request::Import{token,progress,slot}}else{Request::Export{token,progress,slot}});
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
                        self.page=0;self.review=None;self.import_review=None;self.review_fitted=false;self.review_page=0;self.review_seen.clear();self.clear_selection();
                        match result{Ok(s)=>{self.snapshot=s;self.error.clear();},Err(e)=>{self.snapshot=Snapshot::empty();self.error=e;}}
                        // opened from the sidebar's device row: the device list is only the way in, go inside the device named
                        if let Some(index)=self.open_device.take().and_then(|n|self.snapshot.rows.iter().position(|r|r.kind==ObjectKind::Device&&r.name==n)){
                            self.request(Request::Open{revision:self.snapshot.revision,index});
                        }
                    }
                    Response::Review(result)=>match result{
                        Ok(preview)=>{self.review_seen=vec![false;preview.pages()];self.review_page=0;self.review=Some(preview);self.review_fitted=false;cx.focus(REVIEW_CANCEL);}
                        Err(e)=>self.error=e,
                    },
                    Response::ImportReview(result)=>match result{
                        Ok(preview)=>{self.review_seen=vec![false;preview.pages()];self.review_page=0;self.import_review=Some(preview);self.review_fitted=false;cx.focus(REVIEW_CANCEL);}
                        Err(e)=>self.error=e,
                    },
                    Response::Import(result,listing)=>{
                        self.progress=None;self.progress_import=false;self.allow_close=false;self.page=0;
                        let outcome=match result{Ok(status)=>{self.status=status.clone();status},Err(e)=>{self.error=e.clone();e}};
                        match listing{Ok(snapshot)=>self.snapshot=snapshot,Err(e)=>{self.snapshot=Snapshot::empty();self.error=format!("{outcome} Refresh failed: {e}");}}
                    }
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
                self.progress=None;self.review=None;self.import_review=None;self.review_fitted=false;self.review_seen.clear();self.review_page=0;self.clear_selection();
            }
            Err(mpsc::TryRecvError::Empty)=>{}
        }
        cx.invalidate();
    }
    fn draw_directory_review(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>,dir:DirectoryPreview,count:usize,import:bool){
        let(w,h)=f.size;
        let title=format!("Review new directory · {} of {count}",self.review_page+1);
        c.text_fit(&title,Rect::new(20.0,14.0,w-40.0,34.0),Font::new(23.0,600),look::T1,Align::Start);
        let font=Font::new(13.0,400);
        let fields=[(if import{"Exact local source folder"}else{"Exact device source folder"},dir.source),
            (if import{"New device folder"}else{"New local directory"},dir.destination)];
        let notice="Create this directory only if the name is free. No merge or replacement.";
        let warning=if import{"Device changes are not atomic. Created folders remain on stop."}else{"The device remains read-only. Created directories remain on stop."};
        self.review_fitted=w>=660.0&&h>=506.0&&fields.iter().all(|(_,s)|c.measure(s,font)<=w-40.0)
            &&c.measure(notice,look::BODY)<=w-40.0&&c.measure(warning,look::BODY)<=w-40.0;
        if let Some(seen)=self.review_seen.get_mut(self.review_page){*seen=self.review_fitted;}
        for(i,(label,value))in fields.iter().enumerate(){
            let y=67.0+i as f32*85.0;
            c.text_fit(label,Rect::new(20.0,y,w-40.0,25.0),look::BODY,look::T2,Align::Start);
            c.text_fit(value,Rect::new(20.0,y+25.0,w-40.0,34.0),font,look::T1,Align::Start);
        }
        c.text_fit(notice,Rect::new(20.0,260.0,w-40.0,26.0),look::BODY,look::T1,Align::Start);
        c.text_fit(warning,Rect::new(20.0,302.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);
        let status=if !self.review_fitted{"Enlarge this window to review the full paths."}
            else if !self.status.is_empty(){self.status.as_str()}else if !self.review_ready(){"Review every directory and file before confirming."}else{""};
        c.text_fit(status,Rect::new(20.0,375.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);
        button(c,f,REVIEW_CANCEL,Rect::new(20.0,h-48.0,100.0,32.0),"Cancel",Kind::Quiet);
        if self.review_page>0{button(c,f,REVIEW_PREV,Rect::new(130.0,h-48.0,94.0,32.0),"Previous",Kind::Quiet);}
        if self.review_page+1<count{button(c,f,REVIEW_NEXT,Rect::new(234.0,h-48.0,94.0,32.0),"Next",Kind::Quiet);}
        if self.review_ready(){button(c,f,REVIEW_GO,Rect::new(w-202.0,h-48.0,182.0,32.0),"Create tree and verify",Kind::Accent);}
    }
    fn draw_review(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>){
        let(w,h)=f.size;
        let Some(r)=self.review.as_ref()else{return};
        let count=r.pages();
        if let Some(dir)=r.folders.get(self.review_page).cloned(){self.draw_directory_review(c,f,dir,count,false);return}
        let Some(item)=self.review_page.checked_sub(r.folders.len()).and_then(|i|r.items.get(i))else{self.review_fitted=false;return};
        let title=if r.tree{format!("Review folder tree · {} of {count}",self.review_page+1)}else if r.folder.is_some(){format!("Review folder contents · {} of {count}",self.review_page+1)}
            else if count>1{format!("Review copy from device · {} of {count}",self.review_page+1)}else{"Review copy from device".into()};
        c.text_fit(&title,Rect::new(20.0,14.0,w-40.0,34.0),Font::new(23.0,600),look::T1,Align::Start);
        let mut fields=Vec::new();
        if let Some(folder)=&r.folder{fields.push(("Device folder",folder.clone()));}
        fields.extend([(if r.tree{"Relative device file path"}else{"Device filename"},item.name.clone()),("New local file",item.final_path.display().to_string()),("Temporary name (retained if interrupted)",item.partial_path.display().to_string())]);
        let font=Font::new(13.0,400);
        let summary=if count>1{format!("{} bytes · {} total bytes · primary data only",item.size,r.size)}else{format!("{} bytes · primary data only",item.size)};
        self.review_fitted=w>=660.0&&h>=506.0&&fields.iter().all(|(_,s)|c.measure(s,font)<=w-40.0)&&c.measure(&summary,look::BODY)<=w-40.0;
        if let Some(seen)=self.review_seen.get_mut(self.review_page){*seen=self.review_fitted;}
        for(i,(title,value))in fields.iter().enumerate(){
            let y=58.0+i as f32*(if r.folder.is_some(){51.0}else{64.0});
            c.text_fit(title,Rect::new(20.0,y,w-40.0,22.0),look::BODY,look::T2,Align::Start);
            c.text_fit(value,Rect::new(20.0,y+22.0,w-40.0,26.0),font,look::T1,Align::Start);
        }
        c.text_fit(&summary,Rect::new(20.0,268.0,w-40.0,30.0),look::BODY,look::T1,Align::Start);
        c.text_fit("No overwrite. Read the device twice to verify the copied bytes.",Rect::new(20.0,307.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);
        c.text_fit(if r.tree{"Creates a new folder tree; no merging. Created folders and files stay on stop."}else if r.folder.is_some(){"Copy all files into the chosen existing folder; no subfolders created."}
            else if count>1{"Device remains read-only. Completed files remain if a later copy stops."}else{"The device remains read-only. Cancellation may leave the partial file."},Rect::new(20.0,335.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);
        if !self.review_fitted{
            c.text_fit("The complete path does not fit. Enlarge the window or select a shorter folder.",Rect::new(20.0,375.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);
        }else if !self.status.is_empty(){
            c.text_fit(&self.status,Rect::new(20.0,375.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);
        }else if count>1&&!self.review_ready(){
            c.text_fit("Review every directory and file before copying.",Rect::new(20.0,375.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);
        }
        button(c,f,REVIEW_CANCEL,Rect::new(20.0,h-48.0,100.0,32.0),"Cancel",Kind::Quiet);
        if self.review_page>0{button(c,f,REVIEW_PREV,Rect::new(130.0,h-48.0,94.0,32.0),"Previous",Kind::Quiet);}
        if self.review_page+1<count{button(c,f,REVIEW_NEXT,Rect::new(234.0,h-48.0,94.0,32.0),"Next",Kind::Quiet);}
        if self.review_ready(){button(c,f,REVIEW_GO,Rect::new(w-185.0,h-48.0,165.0,32.0),if count>1||r.folder.is_some(){"Copy all and verify"}else{"Copy and verify"},Kind::Accent);}
    }
    fn draw_import_review(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>){
        let(w,h)=f.size;
        let Some(r)=self.import_review.as_ref()else{return};
        let count=r.pages();
        if let Some(dir)=r.folders.get(self.review_page).cloned(){self.draw_directory_review(c,f,dir,count,true);return}
        let Some(item)=self.review_page.checked_sub(r.folders.len()).and_then(|i|r.items.get(i))else{self.review_fitted=false;return};
        let title=if r.tree{format!("Review new device folder tree · {} of {count}",self.review_page+1)}else if r.new_folder.is_some(){format!("Review new device folder · {} of {count}",self.review_page+1)}else if r.source_folder.is_some(){format!("Review folder files to device · {} of {count}",self.review_page+1)}
            else if count>1{format!("Review copy to device · {} of {count}",self.review_page+1)}else{"Review copy to device".into()};
        c.text_fit(&title,Rect::new(20.0,14.0,w-40.0,34.0),Font::new(23.0,600),look::T1,Align::Start);
        let mut fields=Vec::new();
        if let Some(folder)=&r.source_folder{fields.push(("Whole local source folder",folder.clone()));}
        fields.extend([("Local source (kept unchanged)",item.source.display().to_string()),("Selected device / folder",r.trail.clone()),("Exact destination folder / new filename",if let Some(new)=&r.new_folder{format!("{} / {} / {}",r.folder,new,item.name)}else{format!("{} / {}",r.folder,item.name)})]);
        let font=Font::new(13.0,400);
        let warning="Device-side changes are not atomic; do not modify this folder during upload.";
        let notice=if r.tree{"Creates a new folder tree; no merge. Folders and verified files stay on stop."}else if r.new_folder.is_some(){"Creates one new folder; no merge. Folder and verified files remain on stop."}else if r.source_folder.is_some(){"Copies all reviewed files into the current device folder; no subfolder created."}
            else if count>1{"Creates new objects only. Earlier verified uploads remain if a later file stops."}else{"Creates a new device object only. Name conflicts are refused."};
        let summary=if count>1{format!("{} bytes · {} total bytes · {} · primary data only",item.size,r.size,item.format.label())}
            else{format!("{} bytes · {} · primary data only",item.size,item.format.label())};
        self.review_fitted=w>=660.0&&h>=506.0&&fields.iter().all(|(_,s)|c.measure(s,font)<=w-40.0)&&c.measure(warning,look::BODY)<=w-40.0&&c.measure(notice,look::BODY)<=w-40.0&&c.measure(&summary,look::BODY)<=w-40.0;
        if let Some(seen)=self.review_seen.get_mut(self.review_page){*seen=self.review_fitted;}
        for(i,(title,value))in fields.iter().enumerate(){
            let y=58.0+i as f32*(if r.source_folder.is_some(){51.0}else{64.0});
            c.text_fit(title,Rect::new(20.0,y,w-40.0,22.0),look::BODY,look::T2,Align::Start);
            c.text_fit(value,Rect::new(20.0,y+22.0,w-40.0,26.0),font,look::T1,Align::Start);
        }
        c.text_fit(&summary,Rect::new(20.0,268.0,w-40.0,30.0),look::BODY,look::T1,Align::Start);
        c.text_fit(notice,Rect::new(20.0,307.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);
        c.text_fit(warning,Rect::new(20.0,335.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);
        if !self.review_fitted{
            c.text_fit("The full review does not fit. Enlarge this window or choose a shorter path.",Rect::new(20.0,375.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);
        }else if !self.status.is_empty(){
            c.text_fit(&self.status,Rect::new(20.0,375.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);
        }else if count>1&&!self.review_ready(){
            c.text_fit("Review every directory and file before uploading.",Rect::new(20.0,375.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);
        }
        button(c,f,REVIEW_CANCEL,Rect::new(20.0,h-48.0,100.0,32.0),"Cancel",Kind::Quiet);
        if self.review_page>0{button(c,f,REVIEW_PREV,Rect::new(130.0,h-48.0,94.0,32.0),"Previous",Kind::Quiet);}
        if self.review_page+1<count{button(c,f,REVIEW_NEXT,Rect::new(234.0,h-48.0,94.0,32.0),"Next",Kind::Quiet);}
        if self.review_ready(){button(c,f,REVIEW_GO,Rect::new(w-190.0,h-48.0,170.0,32.0),if count>1||r.source_folder.is_some(){"Upload all and verify"}else{"Upload and verify"},Kind::Accent);}
    }
    fn draw_progress(&self,c:&mut Canvas<'_>,f:&mut Frame<'_>,p:&TransferProgress){
        let(w,h)=f.size;
        let state=p.state.load(Ordering::Acquire);
        let verifying=p.verifying.load(Ordering::Acquire);
        let title=if state==CREATING_FOLDER{if self.progress_import{"Creating and verifying new folder…"}else{"Creating and verifying local directory…"}}else if state==CANCELLED{"Canceling copy…"}else if state==FINALIZING&&p.items>1&&p.stop_after_current.load(Ordering::Acquire){"Finishing current file, then stopping…"}else if state==FINALIZING&&!self.progress_import{"Publishing verified file…"}else if verifying{"Verifying copied bytes…"}else if state==FINALIZING{"Committing new device object…"}else if p.items==0{"Checking reviewed folder tree…"}else if self.progress_import{"Copying to device…"}else{"Copying from device…"};
        c.text_fit(title,Rect::new(20.0,24.0,w-40.0,40.0),Font::new(23.0,600),look::T1,Align::Start);
        if p.items==0{c.text_fit("Directory-only transfer · no file data to copy",Rect::new(20.0,67.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);}
        if p.items>1{c.text_fit(&format!("{} of {} files {}",p.completed.load(Ordering::Acquire),p.items,if self.progress_import{"uploaded and verified"}else{"published and verified"}),Rect::new(20.0,67.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);}
        if p.items!=0{for(i,(label,done))in [("Copied",p.written.load(Ordering::Acquire)),("Verified",p.verified.load(Ordering::Acquire))].into_iter().enumerate(){
            let y=100.0+i as f32*68.0;
            c.text_fit(&format!("{label}: {done} / {} bytes",p.total),Rect::new(20.0,y,w-40.0,24.0),look::BODY,look::T1,Align::Start);
            let track=Rect::new(20.0,y+30.0,w-40.0,8.0);
            c.fill(track,4.0,look::CARD);
            let fraction=if p.total==0{0.0}else{(done as f64/p.total as f64).clamp(0.0,1.0) as f32};
            if fraction>0.0{c.fill(Rect::new(track.x,track.y,track.w*fraction,track.h),4.0,look::accent());}
        }}
        c.text_fit("Cancellation stops between provider calls; a blocked device call may take time.",Rect::new(20.0,260.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);
        c.text_fit(if p.items==0{
            "Created directories remain on stop; no files are copied or replaced."
        }else if self.progress_import{
            if state==CREATING_FOLDER{"Stop after folder creation, before uploading any files."}else if p.items>1{"Stop after current commit/readback; inspect any uncertain device object."}else{"Cancellation ends before commit. An uncertain device result needs inspection."}
        }else if state==CREATING_FOLDER{"Stop after the current directory creation; no files copied yet."}else{"No existing files are replaced. Unpublished data uses the .winrust-partial name."},Rect::new(20.0,290.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);
        if state==RUNNING{button(c,f,CANCEL_COPY,Rect::new(20.0,h-48.0,110.0,32.0),"Cancel",Kind::Quiet);}
        else if state==CREATING_FOLDER&&!p.stop_after_current.load(Ordering::Acquire){
            button(c,f,CANCEL_COPY,Rect::new(20.0,h-48.0,220.0,32.0),"Stop after folder creation",Kind::Quiet);
        }else if state==FINALIZING&&p.items>1&&p.completed.load(Ordering::Acquire)+1<p.items&&!p.stop_after_current.load(Ordering::Acquire){
            button(c,f,CANCEL_COPY,Rect::new(20.0,h-48.0,160.0,32.0),"Stop after this file",Kind::Quiet);
        }
        if state!=FINALIZING&&state!=CREATING_FOLDER{button(c,f,CANCEL_CLOSE,Rect::new(w-190.0,h-48.0,170.0,32.0),"Cancel & close",Kind::Quiet);}
    }
}
impl Drop for DeviceDialog{
    fn drop(&mut self){if let Some(p)=&self.progress{p.stop();}}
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
        if self.import_review.is_some(){self.draw_import_review(c,f);return}
        if self.review.is_some(){self.draw_review(c,f);return}
        c.text_fit("Portable devices",Rect::new(20.0,12.0,w-40.0,34.0),Font::new(23.0,600),look::T1,Align::Start);
        c.text_fit("Browse devices and transfer supported files and folders",Rect::new(20.0,48.0,w-40.0,22.0),look::BODY,look::T2,Align::Start);
        if !self.busy&&self.tx.is_some(){
            if self.selecting&&self.error.is_empty(){
                button(c,f,SELECT_BATCH,Rect::new(20.0,80.0,156.0,30.0),"Cancel selection",Kind::Quiet);
                if self.selected.len()>=2{
                    button(c,f,COPY_SELECTED,Rect::new(186.0,80.0,156.0,30.0),&format!("Copy {} files…",self.selected.len()),Kind::Accent);
                }
            }else{
                button(c,f,DEVICES,Rect::new(20.0,80.0,82.0,30.0),"Devices",Kind::Quiet);
                if !self.snapshot.trail.is_empty(){button(c,f,BACK,Rect::new(108.0,80.0,60.0,30.0),"Back",Kind::Quiet);}
                let can_import=self.snapshot.can_import&&self.error.is_empty();
                if can_import{
                    button(c,f,COPY_IN,Rect::new(174.0,80.0,90.0,30.0),"Files in…",Kind::Quiet);
                    button(c,f,FOLDER_IN,Rect::new(270.0,80.0,126.0,30.0),"Contents in…",Kind::Quiet);
                    button(c,f,PRESERVE_FOLDER_IN,Rect::new(402.0,80.0,124.0,30.0),"New folder in…",Kind::Quiet);
                }
                button(c,f,REFRESH,Rect::new(w-120.0,80.0,100.0,30.0),"Refresh",Kind::Quiet);
            }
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
                let folder_action=!self.selecting&&!self.snapshot.partial&&!self.snapshot.trail.is_empty()&&r.kind==ObjectKind::Folder&&r.folder_copyable;
                if r.kind.navigable()&&!self.selecting{
                    let open_area=if folder_action{Rect::new(row.x,row.y,row.w-232.0,row.h)}else{row};
                    let hot=f.focusable(ROW+i as Id,open_area);
                    f.hand();f.tip(r.name.clone());
                    c.fill(row,7.0,look::CARD.fade(0.5+0.5*hot.hover));
                    if hot.focus{c.ring(open_area,7.0,2.0,look::focus_ring());}
                }
                let actionable=if self.selecting{r.batchable}else{r.copyable};
                if actionable{
                    let selected=self.selecting&&self.selected.contains(&(self.page*PAGE+i));
                    let label=if selected{"Selected"}else if self.selecting{"Select"}else{"Copy out"};
                    button(c,f,COPY_ROW+i as Id,Rect::new(row.x+row.w-99.0,row.y+5.0,94.0,28.0),label,if selected{Kind::Accent}else{Kind::Quiet});
                }
                if folder_action{
                    button(c,f,FOLDER_COPY_ROW+i as Id,Rect::new(row.x+row.w-229.0,row.y+5.0,116.0,28.0),"Copy contents",Kind::Quiet);
                    button(c,f,TREE_COPY_ROW+i as Id,Rect::new(row.x+row.w-109.0,row.y+5.0,104.0,28.0),"Copy folder",Kind::Quiet);
                }
                let detail=if folder_action{"Folder".into()}
                    else if r.kind==ObjectKind::File&&!r.copyable{"File · export unavailable".into()}
                    else if self.selecting&&r.copyable&&!r.batchable{"Individual copy only".into()}
                    else{match r.size{Some(n)=>format!("{} · {} bytes",r.kind.label(),n),None=>r.kind.label().into()}};
                let reserve=if folder_action{238.0}else if actionable{108.0}else{26.0};
                c.text_fit(&r.name,Rect::new(row.x+12.0,row.y,row.w-reserve-193.0,row.h),look::BODY,look::T1,Align::Start);
                c.text_fit(&detail,Rect::new(row.x+row.w-reserve-181.0,row.y,181.0,row.h),Font::new(12.0,400),look::T2,Align::End);
                if r.kind.navigable()&&!self.selecting&&!folder_action{c.text("›",Rect::new(row.x+row.w-22.0,row.y,18.0,row.h),look::BODY,look::T2,Align::Center);}
            }
        }
        if !self.busy&&self.error.is_empty(){
            let status=if !self.status.is_empty(){self.status.clone()}
                else if self.selecting{format!("{} selected · {} bytes · select 2–16 files (max 32 GiB)",self.selected.len(),self.selected_bytes().unwrap_or(0))}
                else{format!("{} item(s){}",self.snapshot.rows.len(),if self.snapshot.partial{" · incomplete/limited listing"}else{""})};
            let area=Rect::new(20.0,h-66.0,w-40.0,20.0);
            if !self.status.is_empty(){f.item(STATUS,area);f.tip(status.clone());}
            c.text_fit(&status,area,look::BODY,look::T2,Align::Start);
            if self.page>0{button(c,f,PREV,Rect::new(20.0,h-38.0,94.0,28.0),"Previous",Kind::Quiet);}
            if self.page+1<self.pages(){button(c,f,NEXT,Rect::new(122.0,h-38.0,94.0,28.0),"Next",Kind::Quiet);}
            if self.pages()>1{c.text(&format!("Page {} of {}",self.page+1,self.pages()),Rect::new(224.0,h-38.0,160.0,28.0),look::BODY,look::T2,Align::Start);}
            if self.tx.is_some()&&!self.selecting&&self.snapshot.rows.iter().filter(|r|r.batchable).count()>=2{
                button(c,f,SELECT_BATCH,Rect::new(w-240.0,h-38.0,110.0,28.0),"Select files",Kind::Quiet);
            }
        }
        button(c,f,CLOSE,Rect::new(w-120.0,h-38.0,100.0,28.0),"Close",Kind::Quiet);
    }
    fn click(&mut self,id:Id,b:Button,_:f32,_:f32,cx:&mut Cx){
        if let Some(picker)=self.picker.as_mut(){let choice=picker.click(id,b,cx);self.picker_choice(choice,cx);return}
        if b!=Button::Left{return}
        if let Some(p)=self.progress.as_ref(){
            if id==CANCEL_COPY{p.stop();cx.invalidate();}
            if id==CANCEL_CLOSE&&(p.cancel()||p.state.load(Ordering::Acquire)==CANCELLED){self.allow_close=true;cx.close_window();}
            return
        }
        if self.review.is_some()||self.import_review.is_some(){
            match id{
                REVIEW_CANCEL=>{self.review=None;self.import_review=None;self.review_fitted=false;self.review_seen.clear();self.review_page=0;self.request(Request::DiscardReview);cx.invalidate();},
                REVIEW_PREV=>{self.move_review(false);cx.invalidate();},
                REVIEW_NEXT=>{self.move_review(true);cx.invalidate();},
                REVIEW_GO=>self.confirm_copy(cx),_=>{}
            }
            return
        }
        if id==CLOSE{cx.close_window();return}
        if self.busy{return}
        if self.selecting&&self.error.is_empty()&&!matches!(id,SELECT_BATCH|COPY_SELECTED|PREV|NEXT)&&self.copy_index(id).is_none(){return}
        match id{
            SELECT_BATCH=>self.toggle_batch(),
            COPY_SELECTED if self.selecting&&self.selected.len()>=2=>self.choose_folder(self.selected.clone(),cx,false),
            DEVICES=>self.request(Request::Devices),
            REFRESH=>self.request(Request::Refresh),
            COPY_IN=>self.choose_upload(cx,ImportChoice::Files),
            FOLDER_IN=>self.choose_upload(cx,ImportChoice::Contents),
            PRESERVE_FOLDER_IN=>self.choose_upload(cx,ImportChoice::PreserveFolder),
            BACK if !self.snapshot.trail.is_empty()=>self.request(Request::Back),
            PREV=>self.page=self.page.saturating_sub(1),
            NEXT if self.page+1<self.pages()=>self.page+=1,
            _=>{if let Some(index)=self.copy_index(id){if self.selecting{self.toggle_selected(index);}else{self.choose_folder(vec![index],cx,false);}}
                else if let Some(index)=self.folder_copy_index(id){self.choose_folder(vec![index],cx,false);}
                else if let Some(index)=self.tree_copy_index(id){self.choose_folder(vec![index],cx,true);}
                else if let Some(index)=self.open_index(id){self.request(Request::Open{revision:self.snapshot.revision,index});}}
        }
        cx.invalidate();
    }
    fn key(&mut self,vk:u32,mods:Mods,cx:&mut Cx)->bool{
        if let Some(picker)=self.picker.as_mut(){let (used,choice)=picker.key(vk,mods,cx);self.picker_choice(choice,cx);return used}
        if let Some(p)=self.progress.as_ref(){if vk==0x1b{p.stop();cx.invalidate();return true}return false}
        if self.review.is_some()||self.import_review.is_some(){if vk==0x1b{self.review=None;self.import_review=None;self.review_fitted=false;self.review_seen.clear();self.review_page=0;self.request(Request::DiscardReview);cx.invalidate();return true}if vk==0x0d{return true}return false}
        if vk==0x1b&&self.selecting&&!self.busy{self.clear_selection();self.status.clear();cx.invalidate();true}
        else if vk==0x1b{cx.close_window();true}
        else if vk==0x74&&!self.busy&&!self.selecting{self.request(Request::Refresh);cx.invalidate();true}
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

pub(crate) fn show(owner:isize,near:PathBuf,open_device:Option<String>){
    let Some(_guard)=Flag::acquire(&BROWSER_OPEN)else{
        crate::fm::live::post_boxed(owner,crate::fm::live::MSG_SAY,"Portable devices is already open.".to_owned());
        return
    };
    let mut dialog=DeviceDialog::new();dialog.owner=owner;dialog.near=Some(near);dialog.open_device=open_device;
    let _=run_window(Box::new(dialog),Options{class:"WinRustPortableDevices",size:(720.0,520.0),icon:0,place_file:None});
}

#[cfg(test)]
mod tests{
    use super::*;

    fn batch_stamp(id:u16,name:&str,size:u64)->SourceStamp{
        SourceStamp{id:vec![id],parent:vec![900],persistent:vec![id,1],name:name.into(),size,content:WPD_CONTENT_TYPE_GENERIC_FILE}
    }

    #[test]
    fn batch_source_preflight_rejects_collisions_duplicates_and_limits(){
        let a=batch_stamp(1,"file.bin",MAX_COPY_BYTES);
        let b=batch_stamp(2,"next.bin",MAX_COPY_BYTES);
        assert_eq!(validate_copy_sources(&[a.clone(),b.clone()]).unwrap(),MAX_BATCH_BYTES);
        assert!(validate_copy_sources(&[a.clone(),b.clone(),batch_stamp(3,"third.bin",1)]).is_err());
        assert!(validate_copy_sources(&[a.clone(),batch_stamp(2,"FILE.BIN",0)]).is_err());
        assert!(validate_copy_sources(&[a.clone(),batch_stamp(2,"file.bin.winrust-partial",0)]).is_err());
        assert!(validate_copy_sources(&[a.clone(),a.clone()]).is_err());
        let mut duplicate=b.clone();duplicate.persistent=a.persistent.clone();
        assert!(validate_copy_sources(&[a.clone(),duplicate]).is_err());
        let mut foreign=b.clone();foreign.parent=vec![901];
        assert!(validate_copy_sources(&[a.clone(),foreign]).is_err());
        let unicode=batch_stamp(3,"旅行.jpg",1);
        assert!(validate_copy_sources(&[unicode.clone()]).is_ok());
        assert!(validate_copy_sources(&[a,unicode]).is_err());
        assert!(validate_copy_sources(&(1..=(MAX_TRANSFER_BATCH as u16+1)).map(|i|batch_stamp(i,&format!("{i}.bin"),0)).collect::<Vec<_>>()).is_err());
    }

    fn flat_catalog(sources:&[SourceStamp])->Catalog{
        Catalog{partial:false,entries:sources.iter().map(|source|Entry{
            id:source.id.clone(),name:source.name.clone(),kind:ObjectKind::File,size:Some(source.size),
            copy:Some(source.clone()),folder:None,collision_names:Some(vec![source.name.clone()])
        }).collect()}
    }
    fn reviewed_test_folder()->UploadFolder{
        UploadFolder{id:vec![900],parent:vec![901],persistent:vec![99],name:"DCIM".into()}
    }

    fn catalog_folder(folder:&UploadFolder)->Entry{
        Entry{id:folder.id.clone(),name:folder.name.clone(),kind:ObjectKind::Folder,size:None,copy:None,folder:Some(folder.clone()),collision_names:Some(vec![folder.name.clone()])}
    }

    #[test]
    fn uploaded_tree_children_must_match_both_confirmed_folders_and_files(){
        let parent=reviewed_test_folder();
        let child=UploadFolder{id:vec![902],parent:parent.id.clone(),persistent:vec![102],name:"Nested".into()};
        let file=batch_stamp(1,"one.bin",3);
        let mut catalog=flat_catalog(&[file.clone()]);
        catalog.entries.push(catalog_folder(&child));
        assert!(catalog.require_exact_tree_children(&parent,&[child.clone()],&[file.clone()]).is_ok());
        assert!(catalog.require_exact_tree_children(&parent,&[],&[file.clone()]).is_err());
        assert!(catalog.require_exact_tree_children(&parent,&[child.clone()],&[]).is_err());
        catalog.entries[1].collision_names=Some(vec!["Renamed".into()]);
        assert!(catalog.require_exact_tree_children(&parent,&[child],&[file]).is_err());
    }

    #[test]
    fn uploaded_tree_rejects_reused_ids_across_different_parents(){
        let parent=reviewed_test_folder();
        let root=UploadFolder{id:vec![902],parent:parent.id.clone(),persistent:vec![102],name:"Album".into()};
        let nested=UploadFolder{id:vec![903],parent:root.id.clone(),persistent:vec![103],name:"Nested".into()};
        let mut tree=CreatedUploadTree::new(&parent);
        tree.record_folder(PathBuf::new(),CreatedFolder{parent:parent.clone(),folder:root.clone()}).unwrap();
        tree.record_folder(PathBuf::from("Nested"),CreatedFolder{parent:root.clone(),folder:nested.clone()}).unwrap();
        assert_eq!(tree.folder_for(std::path::Path::new("Nested")).unwrap(),&nested);
        let mut file=batch_stamp(1,"one.bin",3);file.parent=root.id.clone();
        tree.record_file(&root,file.clone()).unwrap();
        let mut duplicate=batch_stamp(2,"two.bin",2);duplicate.parent=nested.id.clone();duplicate.persistent=file.persistent.clone();
        assert!(tree.record_file(&nested,duplicate).is_err());
        let reused=UploadFolder{id:vec![1],parent:nested.id.clone(),persistent:vec![104],name:"Other".into()};
        assert!(tree.record_folder(PathBuf::from("Nested").join("Other"),CreatedFolder{parent:nested.clone(),folder:reused}).is_err());
        assert_eq!(tree.files.len(),1);
        assert_eq!(tree.folders.len(),2);
    }

    #[test]
    fn new_folder_preflight_rejects_stems_and_ambiguous_siblings(){
        let parent=reviewed_test_folder();
        let a=batch_stamp(1,"Album.bin",3);
        let mut catalog=flat_catalog(&[a.clone()]);
        assert!(catalog.require_free_folder(&parent,"Album").is_err());
        assert!(catalog.require_free_folder(&parent,"ALBUM.jpg").is_err());
        assert!(catalog.require_free_folder(&parent,"Videos").is_ok());
        catalog.entries[0].collision_names=None;
        assert!(catalog.require_free_folder(&parent,"Videos").is_err());
        let mut duplicate=batch_stamp(2,"Other.bin",3);
        duplicate.persistent=a.persistent.clone();
        assert!(flat_catalog(&[a,duplicate]).require_free_folder(&parent,"Videos").is_err());
        assert!(Catalog{entries:vec![],partial:true}.require_free_folder(&parent,"Videos").is_err());
    }

    #[test]
    fn created_folder_requires_exact_parent_listing_and_no_conflict(){
        let parent=reviewed_test_folder();
        let new=UploadFolder{id:vec![903],parent:parent.id.clone(),persistent:vec![103],name:"Album".into()};
        let mut catalog=Catalog{entries:vec![catalog_folder(&new)],partial:false};
        assert!(catalog.require_created_folder(&parent,&new).is_ok());
        catalog.entries[0].collision_names=Some(vec!["Album renamed".into()]);
        assert!(catalog.require_created_folder(&parent,&new).is_err());
        catalog.entries[0]=catalog_folder(&new);
        catalog.entries.extend(flat_catalog(&[batch_stamp(1,"album.jpg",3)]).entries);
        assert!(catalog.require_created_folder(&parent,&new).is_err());
        assert!(Catalog::empty().require_created_folder(&parent,&new).is_err());
    }

    #[test]
    fn new_folder_child_manifest_requires_exact_confirmed_files(){
        let a=batch_stamp(1,"One.bin",1);
        let b=batch_stamp(2,"Two.bin",2);
        assert!(Catalog::empty().require_exact_confirmed(&[]).is_ok());
        assert!(flat_catalog(&[a.clone()]).require_exact_confirmed(&[a.clone()]).is_ok());
        assert!(flat_catalog(&[a.clone(),b]).require_exact_confirmed(&[a.clone()]).is_err());
        assert!(Catalog::empty().require_exact_confirmed(&[a]).is_err());
    }

    #[test]
    fn creating_folder_is_not_counted_as_file_and_stop_rearms(){
        let p=TransferProgress::batch(10,2);
        p.begin_folder_create().unwrap();
        assert_eq!(p.state.load(Ordering::Acquire),CREATING_FOLDER);
        p.stop();
        assert!(p.check().is_ok());
        assert!(p.published().is_err());
        p.folder_created().unwrap();
        assert!(p.check().is_err());
        assert_eq!(p.completed.load(Ordering::Acquire),0);
        let p=TransferProgress::new(10);
        p.begin_folder_create().unwrap();p.folder_created().unwrap();
        p.begin_finalize().unwrap();
        assert_eq!(p.published().unwrap(),1);
    }

    #[test]
    fn tree_manifest_preserves_relative_paths_and_checks_every_child(){
        let root=reviewed_test_folder();
        let sub=UploadFolder{id:vec![902],parent:root.id.clone(),persistent:vec![102],name:"Nested".into()};
        let mut nested_file=batch_stamp(3,"three.bin",3);nested_file.parent=sub.id.clone();
        let top=batch_stamp(1,"one.bin",2);
        let query=|folder:&UploadFolder|->WpdResult<Vec<TreeChild>>{
            if folder==&root{
                let mut catalog=flat_catalog(&[top.clone()]);
                catalog.entries.push(catalog_folder(&sub));
                catalog.tree_children(folder)
            }else{
                flat_catalog(&[nested_file.clone()]).tree_children(folder)
            }
        };
        let tree=TreeExport::review(&root,|folder|query(folder)).unwrap();
        assert_eq!(tree.size,5);
        assert_eq!(tree.folders.iter().map(|f|f.relative.clone()).collect::<Vec<_>>(),vec![PathBuf::new(),PathBuf::from("Nested")]);
        assert_eq!(tree.files.iter().map(|f|f.relative.clone()).collect::<Vec<_>>(),vec![PathBuf::from("one.bin"),PathBuf::from("Nested").join("three.bin")]);
        let mut added=nested_file.clone();added.id=vec![4];added.persistent=vec![4,1];added.name="four.bin".into();
        let changed=TreeExport::review(&root,|folder|{
            if folder==&root{query(folder)}else{flat_catalog(&[nested_file.clone(),added.clone()]).tree_children(folder)}
        }).unwrap();
        assert_ne!(tree,changed);
    }

    #[test]
    fn tree_listing_accepts_empty_but_refuses_partial_and_directory_partial_name_collisions(){
        let root=reviewed_test_folder();
        let top=batch_stamp(1,"one.bin",2);
        let sub=UploadFolder{id:vec![902],parent:root.id.clone(),persistent:vec![102],name:"ONE.BIN.winrust-partial".into()};
        let mut catalog=flat_catalog(&[top]);
        catalog.entries.push(catalog_folder(&sub));
        assert!(catalog.tree_children(&root).is_err());
        assert!(Catalog::empty().tree_children(&root).unwrap().is_empty());
        let mut incomplete=flat_catalog(&[batch_stamp(2,"two.bin",3)]);
        incomplete.partial=true;
        assert!(incomplete.tree_children(&root).is_err());
    }

    #[test]
    fn fileless_device_tree_preserves_all_folders_and_detects_late_child(){
        let root=reviewed_test_folder();
        let sub=UploadFolder{id:vec![902],parent:root.id.clone(),persistent:vec![102],name:"Empty".into()};
        let query=|folder:&UploadFolder|->WpdResult<Vec<TreeChild>>{
            if folder==&root{Catalog{entries:vec![catalog_folder(&sub)],partial:false}.tree_children(folder)}
            else{Catalog::empty().tree_children(folder)}
        };
        let single=TreeExport::review(&root,|folder|Catalog::empty().tree_children(folder)).unwrap();
        assert_eq!(single.folders.len(),1);assert!(single.files.is_empty());assert_eq!(single.size,0);
        let tree=TreeExport::review(&root,query).unwrap();
        assert_eq!(tree.folders.len(),2);assert!(tree.files.is_empty());assert_eq!(tree.size,0);
        assert_eq!(tree.folders[1].relative,PathBuf::from("Empty"));
        let mut late=batch_stamp(3,"late.bin",1);late.parent=sub.id.clone();
        let changed=TreeExport::review(&root,|folder|if folder==&root{
            Catalog{entries:vec![catalog_folder(&sub)],partial:false}.tree_children(folder)
        }else{flat_catalog(&[late.clone()]).tree_children(folder)}).unwrap();
        assert_ne!(tree,changed);
    }

    #[test]
    fn directory_only_review_cannot_confirm_unseen_pages_or_count_folders_as_files(){
        let mut dialog=DeviceDialog::new();
        let root=DirectoryPreview{source:"Phone / Album".into(),destination:r"C:\Album".into()};
        let child=DirectoryPreview{source:append_trail(&root.source,&PathBuf::from("Empty")).unwrap(),destination:r"C:\Album\Empty".into()};
        dialog.review=Some(CopyPreview{token:1,size:0,items:vec![],folders:vec![root.clone(),child.clone()],folder:Some("Phone / Album".into()),tree:true});
        dialog.review_seen=vec![true,false];dialog.review_fitted=true;
        assert_eq!(dialog.review_count(),2);assert!(!dialog.review_ready());
        dialog.move_review(true);assert!(!dialog.review_fitted);
        dialog.review_seen[1]=true;dialog.review_fitted=true;
        assert!(dialog.review_ready());assert!(dialog.review.as_ref().unwrap().items.is_empty());
        dialog.review=None;
        dialog.import_review=Some(ImportPreview{token:2,size:0,items:vec![],folders:vec![root,child],folder:"Album".into(),trail:"Phone / Album".into(),source_folder:Some(r"C:\Album".into()),new_folder:Some("Empty".into()),tree:true});
        assert_eq!(dialog.review_count(),2);assert!(dialog.import_review.as_ref().unwrap().items.is_empty());
        let progress=TransferProgress::batch(0,0);
        progress.begin_folder_create().unwrap();progress.folder_created().unwrap();
        progress.begin_folder_create().unwrap();progress.stop();progress.folder_created().unwrap();
        assert!(progress.check().is_err());assert_eq!(progress.completed.load(Ordering::Acquire),0);
    }

    #[test]
    fn tree_review_refuses_persistent_reuse_and_depth_and_total_size_overflow(){
        let root=reviewed_test_folder();
        let mut duplicate=batch_stamp(1,"one.bin",2);
        duplicate.persistent=root.persistent.clone();
        assert!(TreeExport::review(&root,|folder|flat_catalog(&[duplicate.clone()]).tree_children(folder)).is_err());
        assert!(TreeExport::review(&root,|folder|{
            let next=folder.id[0]+1;
            let sub=UploadFolder{id:vec![next+100],parent:folder.id.clone(),persistent:vec![next+100,1],name:"Nested".into()};
            Catalog{entries:vec![catalog_folder(&sub)],partial:false}.tree_children(folder)
        }).is_err());
        assert!(TreeExport::review(&root,|folder|flat_catalog(&[batch_stamp(1,"a.bin",MAX_COPY_BYTES),batch_stamp(2,"b.bin",MAX_COPY_BYTES),batch_stamp(3,"c.bin",1)]).tree_children(folder)).is_err());
    }

    #[test]
    fn flat_folder_requires_every_child_to_be_supported_and_bounded(){
        let folder=reviewed_test_folder();
        let a=batch_stamp(1,"a.bin",1);
        let b=batch_stamp(2,"b.bin",2);
        let good=flat_catalog(&[a.clone(),b.clone()]);
        assert_eq!(good.flat_sources(&folder).unwrap(),vec![a.clone(),b.clone()]);
        assert!(Catalog::empty().flat_sources(&folder).is_err());
        let mut partial=flat_catalog(&[a.clone()]);partial.partial=true;
        assert!(partial.flat_sources(&folder).is_err());
        let mut nested=flat_catalog(&[a.clone(),b.clone()]);
        nested.entries[1].kind=ObjectKind::Folder;nested.entries[1].copy=None;
        assert!(nested.flat_sources(&folder).is_err());
        nested.entries[1].kind=ObjectKind::File;
        assert!(nested.flat_sources(&folder).is_err());
        assert!(flat_catalog(&[batch_stamp(3,"旅行.jpg",1)]).flat_sources(&folder).is_err());
        let mut foreign=b.clone();foreign.parent=vec![902];
        assert!(flat_catalog(&[a.clone(),foreign]).flat_sources(&folder).is_err());
        let mut alias=b.clone();alias.persistent=folder.persistent.clone();
        assert!(flat_catalog(&[a.clone(),alias]).flat_sources(&folder).is_err());
        assert!(flat_catalog(&[a.clone(),batch_stamp(2,"A.BIN",1)]).flat_sources(&folder).is_err());
        assert!(flat_catalog(&(1..=(MAX_TRANSFER_BATCH as u16+1)).map(|i|batch_stamp(i,&format!("{i}.bin"),1)).collect::<Vec<_>>()).flat_sources(&folder).is_err());
        assert!(flat_catalog(&[batch_stamp(1,"a.bin",MAX_COPY_BYTES),batch_stamp(2,"b.bin",MAX_COPY_BYTES),batch_stamp(3,"c.bin",1)]).flat_sources(&folder).is_err());
    }

    #[test]
    fn reviewed_folder_refuses_any_added_removed_or_changed_child(){
        let a=batch_stamp(1,"a.bin",1);
        let b=batch_stamp(2,"b.bin",2);
        let folder=reviewed_test_folder();
        let sources=flat_catalog(&[b.clone(),a.clone()]).flat_sources(&folder).unwrap();
        let review=FolderExport{folder,sources};
        assert!(review.check_catalog(&flat_catalog(&[a.clone(),b.clone()])).is_ok());
        assert!(review.check_catalog(&flat_catalog(&[a.clone()])).is_err());
        assert!(review.check_catalog(&flat_catalog(&[a.clone(),b.clone(),batch_stamp(3,"c.bin",5)])).is_err());
        let mut changed=b.clone();changed.size=9;
        assert!(review.check_catalog(&flat_catalog(&[a.clone(),changed])).is_err());
        let mut changed=b;changed.persistent=vec![44];
        assert!(review.check_catalog(&flat_catalog(&[a,changed])).is_err());
    }

    #[test]
    fn folder_contents_action_is_separate_from_open_and_file_selection(){
        let mut dialog=DeviceDialog::new();
        let folder=reviewed_test_folder();
        let entry=Entry{id:folder.id.clone(),name:folder.name.clone(),kind:ObjectKind::Folder,size:None,copy:None,folder:Some(folder),collision_names:None};
        dialog.snapshot.rows=vec![DisplayRow::from(&entry)];
        assert!(dialog.snapshot.rows[0].folder_copyable);
        assert_eq!(dialog.folder_copy_index(FOLDER_COPY_ROW),None);
        dialog.snapshot.trail=vec!["Phone".into(),"Storage".into()];
        assert_eq!(dialog.folder_copy_index(FOLDER_COPY_ROW),Some(0));
        assert_eq!(dialog.tree_copy_index(TREE_COPY_ROW),Some(0));
        assert_eq!(dialog.tree_copy_index(FOLDER_COPY_ROW),None);
        assert_eq!(dialog.open_index(ROW),Some(0));
        assert_eq!(dialog.copy_index(COPY_ROW),None);
        dialog.snapshot.partial=true;
        assert_eq!(dialog.folder_copy_index(FOLDER_COPY_ROW),None);
        assert_eq!(dialog.tree_copy_index(TREE_COPY_ROW),None);
        dialog.snapshot.partial=false;dialog.selecting=true;
        assert_eq!(dialog.folder_copy_index(FOLDER_COPY_ROW),None);
        dialog.selecting=false;dialog.busy=true;
        assert_eq!(dialog.folder_copy_index(FOLDER_COPY_ROW),None);
        let mut ambiguous=entry;ambiguous.name="shortened name".into();
        assert!(!DisplayRow::from(&ambiguous).folder_copyable);
    }

    #[test]
    fn batch_publication_preserves_completed_count_and_rearms_cancel(){
        let progress=TransferProgress::batch(8,2);
        let mut bytes=Vec::new();
        copy_exact(&mut &b"data"[..],&mut bytes,4,&progress).unwrap();
        verify_exact(&mut &b"data"[..],&mut bytes.as_slice(),4,&progress).unwrap();
        progress.begin_finalize().unwrap();
        assert!(!progress.cancel()); // publication wins
        assert_eq!(progress.published().unwrap(),1);
        assert_eq!(progress.state.load(Ordering::Acquire),RUNNING);
        assert!(progress.cancel());
        assert!(copy_exact(&mut &b"next"[..],&mut Vec::new(),4,&progress).is_err());
        assert_eq!(progress.completed.load(Ordering::Acquire),1);
        assert_eq!(progress.written.load(Ordering::Acquire),4);
        assert_eq!(progress.verified.load(Ordering::Acquire),4);

        let all=TransferProgress::batch(8,2);
        for expected in [b"data",b"next"]{
            let mut local=Vec::new();
            copy_exact(&mut &expected[..],&mut local,4,&all).unwrap();
            verify_exact(&mut &expected[..],&mut local.as_slice(),4,&all).unwrap();
            all.begin_finalize().unwrap();
            all.published().unwrap();
        }
        assert_eq!(all.completed.load(Ordering::Acquire),2);
        assert_eq!(all.written.load(Ordering::Acquire),8);
        assert_eq!(all.verified.load(Ordering::Acquire),8);
        assert_eq!(all.state.load(Ordering::Acquire),FINALIZING);
        assert!(!all.cancel());
    }

    #[test]
    fn stop_during_batch_publication_stops_before_next_file(){
        let progress=TransferProgress::batch(2,2);
        progress.begin_finalize().unwrap();
        progress.stop();
        assert_eq!(progress.state.load(Ordering::Acquire),FINALIZING);
        assert_eq!(progress.published().unwrap(),1);
        assert_eq!(progress.state.load(Ordering::Acquire),CANCELLED);
        assert!(progress.check().is_err());
        assert!(progress.begin_finalize().is_err());
        assert_eq!(progress.completed.load(Ordering::Acquire),1);
    }

    #[test]
    fn batch_selection_and_review_require_explicit_bounded_current_pages(){
        let mut dialog=DeviceDialog::new();
        dialog.snapshot.rows=(0..MAX_TRANSFER_BATCH+3).map(|i|DisplayRow{
            name:format!("{i}.bin"),kind:ObjectKind::File,size:Some(1),copyable:true,batchable:i!=MAX_TRANSFER_BATCH+2,folder_copyable:false
        }).collect();
        dialog.toggle_batch();
        assert!(dialog.selecting);
        for i in 0..MAX_TRANSFER_BATCH{dialog.toggle_selected(i);}
        dialog.toggle_selected(MAX_TRANSFER_BATCH);
        assert_eq!(dialog.selected.len(),MAX_TRANSFER_BATCH);
        dialog.toggle_selected(0);
        dialog.toggle_selected(MAX_TRANSFER_BATCH+2);
        assert_eq!(dialog.selected.len(),MAX_TRANSFER_BATCH-1);
        let last=MAX_TRANSFER_BATCH+2;dialog.page=last/PAGE;assert_eq!(dialog.copy_index(COPY_ROW+(last%PAGE) as Id),None);
        dialog.clear_selection();
        assert!(dialog.selected.is_empty()&&!dialog.selecting);
        let item=CopyItemPreview{name:"file.bin".into(),size:1,final_path:PathBuf::from("out"),partial_path:PathBuf::from("partial")};
        dialog.review=Some(CopyPreview{token:1,size:2,items:vec![item.clone(),item],folders:vec![],folder:None,tree:false});
        dialog.review_seen=vec![true,false];dialog.review_fitted=true;
        assert!(!dialog.review_ready());
        dialog.move_review(true);
        assert_eq!(dialog.review_page,1);assert!(!dialog.review_fitted);
        dialog.review_seen[1]=true;dialog.review_fitted=true;
        assert!(dialog.review_ready());
        dialog.move_review(false);
        assert!(!dialog.review_ready(),"must render the current page again");
    }

    #[test]
    fn batch_upload_requires_previously_verified_identity_to_remain_visible(){
        let previous=batch_stamp(1,"finished.txt",3);
        let mut catalog=Catalog::empty();
        assert!(catalog.require_confirmed(&[]).is_ok());
        assert!(catalog.require_confirmed(&[previous.clone()]).is_err());
        catalog.entries.push(Entry{id:previous.id.clone(),name:previous.name.clone(),kind:ObjectKind::File,size:Some(previous.size),copy:Some(previous.clone()),folder:None,collision_names:Some(vec![previous.name.clone()])});
        assert!(catalog.require_confirmed(&[previous.clone()]).is_ok());
        catalog.entries[0].copy.as_mut().unwrap().persistent=vec![9];
        assert!(catalog.require_confirmed(&[previous.clone()]).is_err());
        catalog.entries[0].copy=Some(previous.clone());
        catalog.entries[0].copy.as_mut().unwrap().size=4;
        assert!(catalog.require_confirmed(&[previous]).is_err());
    }

    #[test]
    fn batch_upload_review_requires_all_pages_and_fresh_current_layout(){
        let mut dialog=DeviceDialog::new();
        let first=ImportItemPreview{source:PathBuf::from("a.txt"),name:"a.txt".into(),size:1,format:ImportFormat::Text};
        let second=ImportItemPreview{source:PathBuf::from("b.bin"),name:"b.bin".into(),size:2,format:ImportFormat::Binary};
        dialog.import_review=Some(ImportPreview{token:1,size:3,items:vec![first,second],folders:vec![],folder:"Target".into(),trail:"Phone / Target".into(),source_folder:None,new_folder:None,tree:false});
        dialog.review_seen=vec![true,false];dialog.review_fitted=true;
        assert_eq!(dialog.review_count(),2);
        assert!(!dialog.review_ready());
        dialog.move_review(true);
        assert_eq!(dialog.review_page,1);
        assert!(!dialog.review_fitted);
        dialog.review_seen[1]=true;dialog.review_fitted=true;
        assert!(dialog.review_ready());
        dialog.move_review(false);
        assert!(!dialog.review_ready());
        // An oversized page cannot be approved merely because it was visited earlier.
        dialog.review_seen[0]=false;dialog.review_fitted=false;
        dialog.move_review(true);dialog.review_fitted=true;
        assert!(!dialog.review_ready());
    }

    #[test]
    fn stopping_batch_upload_during_commit_keeps_readback_and_stops_next(){
        let progress=TransferProgress::batch(4,2);
        let mut written=Vec::new();
        copy_exact(&mut &b"ab"[..],&mut written,2,&progress).unwrap();
        progress.begin_finalize().unwrap();
        progress.stop();
        assert_eq!(progress.state.load(Ordering::Acquire),FINALIZING);
        verify_exact(&mut written.as_slice(),&mut &b"ab"[..],2,&progress).unwrap();
        assert_eq!(progress.published().unwrap(),1);
        assert_eq!(progress.state.load(Ordering::Acquire),CANCELLED);
        assert!(copy_exact(&mut &b"cd"[..],&mut Vec::new(),2,&progress).is_err());
        assert_eq!(progress.written.load(Ordering::Acquire),2);
        assert_eq!(progress.verified.load(Ordering::Acquire),2);
    }

    #[test]
    fn upload_media_spec_requires_reported_format_and_only_jpeg_family_aliases(){
        use ImportFormat::*;
        for (input,content,format) in [
            (Jpeg,WPD_CONTENT_TYPE_IMAGE,WPD_OBJECT_FORMAT_EXIF),
            (Jfif,WPD_CONTENT_TYPE_IMAGE,WPD_OBJECT_FORMAT_JFIF),
            (Png,WPD_CONTENT_TYPE_IMAGE,WPD_OBJECT_FORMAT_PNG),
            (Gif,WPD_CONTENT_TYPE_IMAGE,WPD_OBJECT_FORMAT_GIF),
            (Bmp,WPD_CONTENT_TYPE_IMAGE,WPD_OBJECT_FORMAT_BMP),
            (Tiff,WPD_CONTENT_TYPE_IMAGE,WPD_OBJECT_FORMAT_TIFF),
            (Mp3,WPD_CONTENT_TYPE_AUDIO,WPD_OBJECT_FORMAT_MP3),
            (Wav,WPD_CONTENT_TYPE_AUDIO,WPD_OBJECT_FORMAT_WAVE),
            (Flac,WPD_CONTENT_TYPE_AUDIO,WPD_OBJECT_FORMAT_FLAC),
            (Mp4,WPD_CONTENT_TYPE_VIDEO,WPD_OBJECT_FORMAT_MP4),
            (Avi,WPD_CONTENT_TYPE_VIDEO,WPD_OBJECT_FORMAT_AVI),
        ]{
            let spec=UploadSpec::for_format(input);
            assert_eq!(spec.content,content);
            assert_eq!(spec.format,format);
            assert!(spec.accepts_format(Some(format)));
            assert!(!spec.accepts_format(None));
            assert!(!spec.accepts_format(Some(WPD_OBJECT_FORMAT_UNSPECIFIED)));
        }
        assert!(UploadSpec::for_format(Jpeg).accepts_format(Some(WPD_OBJECT_FORMAT_JFIF)));
        assert!(UploadSpec::for_format(Jfif).accepts_format(Some(WPD_OBJECT_FORMAT_EXIF)));
        assert!(!UploadSpec::for_format(Png).accepts_format(Some(WPD_OBJECT_FORMAT_JFIF)));
        for input in [Text,Binary,Pdf,Zip,SevenZip,Gzip,OfficeZip,Webp]{
            let spec=UploadSpec::for_format(input);
            assert_eq!(spec.content,WPD_CONTENT_TYPE_GENERIC_FILE);
            assert!(spec.accepts_format(None));
        }
    }

    #[test]
    fn upload_rejects_unknown_names_partial_lists_and_case_collisions(){
        let original="Photo.TXT".encode_utf16().collect::<Vec<_>>();
        let label="Photo".encode_utf16().collect::<Vec<_>>();
        let names=exact_names(&ObjectKind::File,Some(&original),Some(&label)).unwrap();
        assert!(exact_names(&ObjectKind::File,None,Some(&label)).is_none());
        assert!(exact_names(&ObjectKind::Folder,None,Some(&"旅行".encode_utf16().collect::<Vec<_>>())).is_none());
        let mut catalog=Catalog::empty();
        assert!(catalog.require_free_name("data.bin").is_ok());
        catalog.entries.push(Entry{id:vec![1],name:"Photo".into(),kind:ObjectKind::File,size:Some(3),copy:None,folder:None,collision_names:Some(names)});
        assert!(catalog.require_free_name("photo.txt").is_err());
        assert!(catalog.require_free_name("photo.bin").is_err());
        assert!(catalog.require_free_name("data.bin").is_ok());
        catalog.entries[0].collision_names=None;
        assert!(catalog.require_free_name("data.bin").is_err());
        catalog.entries.clear();catalog.partial=true;
        assert!(catalog.require_free_name("data.bin").is_err());
    }

    #[test]
    fn folder_upload_picker_dispatches_only_the_review_request_for_current_revision(){
        let mut dialog=DeviceDialog::new();
        let (tx,rx)=mpsc::channel();
        dialog.tx=Some(tx);
        dialog.snapshot.revision=42;
        dialog.snapshot.can_import=true;
        let path=std::env::temp_dir();
        dialog.near=Some(path.clone());
        let mut cx=Cx::default();
        dialog.choose_upload(&mut cx,ImportChoice::Contents);
        assert_eq!(dialog.picker.as_ref().map(|p|p.title()),Some("Select local folder contents to copy in"));
        assert_eq!(dialog.pick_import,Some((42,ImportChoice::Contents)));
        dialog.picker_choice(Some(Choice::Cancel),&mut cx);
        assert!(rx.try_recv().is_err());
        assert!(dialog.pick_import.is_none()&&!dialog.busy);
        dialog.choose_upload(&mut cx,ImportChoice::Contents);
        dialog.picker_choice(Some(Choice::Folder(path.clone())),&mut cx);
        assert!(matches!(rx.try_recv(),Ok(Request::PrepareImportFolder{revision:42,path:p,preserve:false}) if p==path));
        assert!(dialog.busy&&dialog.picker.is_none());
        dialog.busy=false;
        dialog.choose_upload(&mut cx,ImportChoice::PreserveFolder);
        assert_eq!(dialog.pick_import,Some((42,ImportChoice::PreserveFolder)));
        dialog.picker_choice(Some(Choice::Folder(path.clone())),&mut cx);
        assert!(matches!(rx.try_recv(),Ok(Request::PrepareImportFolder{revision:42,path:p,preserve:true}) if p==path));
    }

    #[test]
    fn upload_requires_current_folder_revision_and_open_session(){
        let mut browser=Browser::new();
        browser.revision=9;
        assert!(browser.prepare_import(8,&[PathBuf::from("data.txt")],None,false).is_err());
        assert!(browser.pending_import.is_none());
        assert!(browser.prepare_import(9,&[PathBuf::from("data.txt")],None,false).is_err());
        assert!(browser.prepare_import(8,&[],Some(PathBuf::from("folder")),false).is_err());
        assert!(browser.prepare_import(9,&[],Some(PathBuf::from("folder")),false).is_err());
        assert!(browser.prepare_import(8,&[],Some(PathBuf::from("folder")),true).is_err());
        assert!(browser.prepare_import(9,&[PathBuf::from("data.txt")],None,true).is_err());
        assert!(browser.prepare_import(9,&[PathBuf::from("data.txt")],Some(PathBuf::from("folder")),false).is_err());
        assert!(!browser.snapshot().can_import);
        assert!(browser.pending_import.is_none());
    }

    #[test]
    fn committed_upload_can_verify_but_no_longer_cancel(){
        let data=b"data";
        let progress=TransferProgress::new(data.len() as u64);
        copy_exact(&mut &data[..],&mut Vec::new(),4,&progress).unwrap();
        progress.begin_finalize().unwrap();
        assert!(!progress.cancel());
        verify_exact(&mut &data[..],&mut &data[..],4,&progress).unwrap();
        assert_eq!(progress.verified.load(Ordering::Acquire),4);
    }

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
        let root=Folder{id:root_id(),name:"phone".into(),kind:ObjectKind::Device};
        assert!(!may_descend(&[root.clone()],&root.id));
        assert!(may_descend(&[root.clone()],[65u16].as_slice()));
        assert!(!may_descend(&vec![root;MAX_DEPTH],[65u16].as_slice()));
    }

    #[test]
    fn visible_page_index_never_opens_files_or_stale_busy_rows(){
        let mut dialog=DeviceDialog::new();
        dialog.snapshot.rows=(0..PAGE+2).map(|i|DisplayRow{name:format!("item {i}"),kind:if i==PAGE{ObjectKind::File}else{ObjectKind::Folder},size:None,copyable:i==PAGE,batchable:i==PAGE,folder_copyable:false}).collect();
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
        browser.catalog.entries.push(Entry{id:vec![65],name:"phone".into(),kind:ObjectKind::Device,size:None,copy:None,folder:None,collision_names:None});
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
        dialog.snapshot.rows=(0..PAGE+2).map(|i|DisplayRow{name:format!("item {i}"),kind:ObjectKind::File,size:Some(4),copyable:i==PAGE,batchable:i==PAGE,folder_copyable:false}).collect();
        assert_eq!(dialog.copy_index(COPY_ROW),None);
        dialog.page=1;
        assert_eq!(dialog.copy_index(COPY_ROW),Some(PAGE));
        assert_eq!(dialog.open_index(ROW),None);
        assert_eq!(dialog.copy_index(COPY_ROW+1),None);
        dialog.busy=true;
        assert_eq!(dialog.copy_index(COPY_ROW),None);
    }

}
