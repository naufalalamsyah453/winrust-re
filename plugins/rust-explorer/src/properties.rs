//! WinRust filesystem Properties: no Explorer property sheet or shell UI.
use std::{path::{Path, PathBuf}, os::windows::{fs::MetadataExt, io::AsRawHandle}};
use winrust_common::{reg, wide_os};
use winrust_ui::{core::App, frame::{Button,Cx,Frame,Id,Mods}, gfx::{Align,Canvas,Font,Rect}, widgets::{button::{button,Kind},field,field_model::{Ev,TextField},look}, window::{Options,run as run_window,quit}};
type Rows = Vec<(String,String)>;
mod acl;
mod shares;
mod versions;
mod file_history;
mod size_scan;
const TABS: [&str;5] = ["General","Details","Permissions","Sharing","Versions"];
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
const PAGE: usize = 9;
const NAME: Id = 20;
const APPLY: Id = 21;
const DEFAULT_APPS: Id = 22;
const ARCHIVE:Id=23;
const SYSTEM:Id=24;
const EDIT_MODIFIED:Id=25;
const EDIT_CREATED:Id=29;
const EDIT_ACCESSED:Id=35;
const TIME_FIELD:Id=26;
const SAVE_TIME:Id=27;
const CANCEL_TIME:Id=28;
const EDITABLE_FLAGS:u32=0x27;
const ACL_EDIT:Id=100;
const ACL_RIGHT:Id=120;
const ACL_SAVE:Id=130;
const ACL_CANCEL:Id=131;
const ACL_ADD:Id=132;
const ACL_SID:Id=133;
const ACL_REVIEW_ADD:Id=134;
const ACL_REVIEW_REMOVE:Id=135;
const ACL_CURRENT:Id=136;
const ACL_USE_ACCOUNT:Id=137;
const ACL_OWNER:Id=138;
const ACL_OWNER_CONFIRM:Id=139;
const ACL_LOOKUP_MESSAGE:u32=0x8000+57;
const SHARE_CREATE:Id=140;
const SHARE_NAME:Id=160;
const SHARE_CONFIRM:Id=161;
const SHARE_CANCEL:Id=162;
const ACL_DISABLE_INHERIT:Id=163;
const ACL_INHERIT_CONFIRM:Id=164;
const ACL_ENABLE_INHERIT:Id=165;
const ACL_ENABLE_CONFIRM:Id=166;
const ACL_INHERIT_PREV:Id=167;
const ACL_INHERIT_NEXT:Id=168;
const ACL_DENY_ADD:Id=169;
const ACL_DENY_REVIEW:Id=183;
const ACL_DENY_REMOVE:Id=184;
const ACL_DENY_CONFIRM:Id=185;
const ACL_EFFECTIVE:Id=186;
const ACL_EFFECTIVE_PREV:Id=187;
const ACL_EFFECTIVE_NEXT:Id=188;
const ACL_EFFECTIVE_COPY:Id=189;
const ACL_EFFECTIVE_CURRENT:Id=190;
const ACL_EFFECTIVE_USER:Id=191;
const ACL_SCOPE_OPEN:Id=192;
const ACL_SCOPE_BACK:Id=193;
const ACL_SCOPE_CONFIRM:Id=194;
const ACL_SCOPE_CHOICE:Id=195;
const ACL_PROPAGATION_PREVIEW:Id=202;
const ACL_PROPAGATION_PREV:Id=203;
const ACL_PROPAGATION_NEXT:Id=204;
const ACL_PROPAGATION_COPY:Id=205;
const ACL_PROPAGATION_REVIEW:Id=206;
const ACL_PROPAGATION_CONFIRM:Id=207;
const ACL_PROPAGATION_BACK:Id=208;
const ACL_ADVANCED:Id=209;
const ACL_EXTRA_RIGHT:Id=210;
const ACL_SCOPE_DEPTH:Id=214;
const SHARE_READ:Id=215;
const SHARE_CHANGE:Id=216;
const SHARE_DETAILS_PREV:Id=217;
const SHARE_DETAILS_NEXT:Id=218;
const SHARE_DETAILS_CLOSE:Id=219;
const SHARE_DETAILS:Id=220;
const SHARE_DETAILS_REMOVE:Id=229;
const SHARE_DETAILS_COPY:Id=230;
const SHARE_PICK:Id=231;
const SHARE_ACCOUNT:Id=232;
const SHARE_FIND:Id=233;
const SHARE_CURRENT:Id=234;
const SHARE_USE:Id=235;
const SHARE_DETAILS_EDIT:Id=236;
const SHARE_LOOKUP_MESSAGE:u32=0x8000+61;
const ACL_PROPAGATION_APPLY_MESSAGE:u32=0x8000+60;
const ACL_PROPAGATION_MESSAGE:u32=0x8000+59;
const ACL_EFFECTIVE_MESSAGE:u32=0x8000+58;
const SHARE_MESSAGE:u32=0x8000+54;
const VERSION_COPY:Id=170;
const VERSION_NAME:Id=180;
const VERSION_CONFIRM:Id=181;
const VERSION_CANCEL:Id=182;
const VERSION_MESSAGE:u32=0x8000+55;
const HISTORY_MESSAGE:u32=0x8000+56;
fn attribute_change(current:u32,original:u32,desired:u32,dir:bool)->u32{
    let mask=(original^desired)&(if dir{EDITABLE_FLAGS&!1}else{EDITABLE_FLAGS});
    let a=(current&0x3127&!mask)|(desired&mask);
    if a==0{0x80}else{a}
}
fn row(k: &str, v: impl Into<String>) -> (String,String) {(k.into(),v.into())}
fn bytes(n: u64) -> String {format!("{} ({} bytes)",crate::size_text(n),n)}
fn label(p: &Path)->String {p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned()}
fn date(t:u64)->String {if t==0 {"Unavailable".into()} else {crate::date_text(t)}}
fn extension(p:&Path)->String{p.extension().map_or(String::new(),|s|s.to_string_lossy().into_owned())}
fn association(p:&Path)->(String,String){
    let ext=extension(p);
    if ext.is_empty(){return ("File".into(),"No association".into())}
    let key=format!(r"HKCR\.{ext}");
    let user=format!(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.{ext}\UserChoice");
    let prog=reg::get_text(&user,"ProgId").or_else(||reg::get_text(&key,"")).filter(|s|!s.is_empty());
    let fallback=format!("{} file (.{})",ext.to_uppercase(),ext);
    let Some(prog)=prog else{return (fallback,"No association".into())};
    let root=format!(r"HKCR\{prog}");
    let friendly=reg::get_text(&root,"").filter(|s|!s.is_empty()&&!s.starts_with('@')).unwrap_or(fallback);
    let app=reg::get_text(&format!(r"{root}\Application"),"ApplicationName").filter(|s|!s.is_empty()&&!s.starts_with('@'))
        .or_else(||reg::get_text(&format!(r"{root}\shell\open\command"),"").and_then(|s|{
            let s=s.trim();
            let name=if let Some(q)=s.strip_prefix('"'){q.split_once('"')?.0}else{s.get(..s.to_ascii_lowercase().find(".exe")?+4)?};
            Path::new(name).file_name().map(|s|s.to_string_lossy().into_owned())
        })).unwrap_or(prog);
    (friendly,app)
}
fn valid_name(name:&str)->bool{
    !name.is_empty()&&name!="."&&name!=".."&&!name.ends_with(['.',' '])&&!name.chars().any(|c|c.is_control()||matches!(c,'\\'|'/'|':'|'*'|'?'|'"'|'<'|'>'|'|'))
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
use windows_sys::Win32::Foundation::{FILETIME,SYSTEMTIME};
#[derive(Clone,Copy,PartialEq,Eq,Debug)]
struct TimeStamp{volume:u32,index:u64,created:u64,modified:u64,accessed:u64}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum TimeField{Created,Modified,Accessed}
impl TimeField{
    fn label(self)->&'static str{match self{Self::Created=>"Created",Self::Modified=>"Modified",Self::Accessed=>"Accessed"}}
    fn value(self,stamp:TimeStamp)->u64{match self{Self::Created=>stamp.created,Self::Modified=>stamp.modified,Self::Accessed=>stamp.accessed}}
    fn id(self)->Id{match self{Self::Created=>EDIT_CREATED,Self::Modified=>EDIT_MODIFIED,Self::Accessed=>EDIT_ACCESSED}}
    fn from_label(label:&str)->Option<Self>{match label{"Created"=>Some(Self::Created),"Modified"=>Some(Self::Modified),"Accessed"=>Some(Self::Accessed),_=>None}}
    fn unchanged(self,expected:TimeStamp,current:TimeStamp)->bool{
        expected.volume==current.volume&&expected.index==current.index
            &&expected.created==current.created&&expected.modified==current.modified
            &&self.value(expected)==self.value(current)
    }
}
struct TimeEdit{stamp:TimeStamp,kind:TimeField,field:TextField}
fn time_handle(path:&Path)->Result<(std::fs::File,TimeStamp),String>{
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_READ_ATTRIBUTES,FILE_WRITE_ATTRIBUTES,FILE_FLAG_BACKUP_SEMANTICS,FILE_FLAG_OPEN_REPARSE_POINT,GetFileInformationByHandle,BY_HANDLE_FILE_INFORMATION};
    let file=std::fs::OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES|FILE_WRITE_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS|FILE_FLAG_OPEN_REPARSE_POINT).open(path)
        .map_err(|e|format!("Cannot open file attributes: {e}"))?;
    let mut info:BY_HANDLE_FILE_INFORMATION=unsafe{std::mem::zeroed()};
    if unsafe{GetFileInformationByHandle(file.as_raw_handle(),&mut info)}==0{
        return Err(format!("Cannot read file identity: {}",std::io::Error::last_os_error()))
    }
    let index=(u64::from(info.nFileIndexHigh)<<32)|u64::from(info.nFileIndexLow);
    if index==0||info.dwFileAttributes&0x400!=0{return Err("Timestamp editing is unavailable for this item.".into())}
    let ticks=|ft:FILETIME|(u64::from(ft.dwHighDateTime)<<32)|u64::from(ft.dwLowDateTime);
    Ok((file,TimeStamp{volume:info.dwVolumeSerialNumber,index,created:ticks(info.ftCreationTime),modified:ticks(info.ftLastWriteTime),accessed:ticks(info.ftLastAccessTime)}))
}
fn file_time(t:u64)->FILETIME{FILETIME{dwLowDateTime:t as u32,dwHighDateTime:(t>>32) as u32}}
fn utc_text(ft:FILETIME)->Option<String>{
    use windows_sys::Win32::System::Time::FileTimeToSystemTime;
    let mut st:SYSTEMTIME=unsafe{std::mem::zeroed()};
    if unsafe{FileTimeToSystemTime(&ft,&mut st)}==0{return None}
    Some(format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}",st.wYear,st.wMonth,st.wDay,st.wHour,st.wMinute,st.wSecond))
}
fn parse_utc(value:&str)->Option<FILETIME>{
    use windows_sys::Win32::System::Time::SystemTimeToFileTime;
    let s=value.trim();
    if s.len()!=19||!s.is_ascii(){return None}
    let bytes=s.as_bytes();
    for (i,b) in bytes.iter().enumerate(){
        if let Some(expected)=match i{4|7=>Some(b'-'),10=>Some(b' '),13|16=>Some(b':'),_=>None}{
            if *b!=expected{return None}
        }else if !b.is_ascii_digit(){return None}
    }
    let n=|a,b|s.get(a..b)?.parse::<u16>().ok();
    let st=SYSTEMTIME{wYear:n(0,4)?,wMonth:n(5,7)?,wDay:n(8,10)?,wDayOfWeek:0,wHour:n(11,13)?,wMinute:n(14,16)?,wSecond:n(17,19)?,wMilliseconds:0};
    if st.wYear<1601||!(1..=12).contains(&st.wMonth)||!(1..=31).contains(&st.wDay)||st.wHour>23||st.wMinute>59||st.wSecond>59{return None}
    let mut ft:FILETIME=unsafe{std::mem::zeroed()};
    if unsafe{SystemTimeToFileTime(&st,&mut ft)}==0||ft.dwHighDateTime==0&&ft.dwLowDateTime==0{return None}
    (utc_text(ft).as_deref()==Some(s)).then_some(ft)
}
fn write_timestamp(path:&Path,expected:TimeStamp,kind:TimeField,ft:FILETIME)->Result<(),String>{
    use windows_sys::Win32::Storage::FileSystem::SetFileTime;
    let (file,current)=time_handle(path)?;
    if !kind.unchanged(expected,current){return Err("The file or its timestamp changed. Reopen the editor before trying again.".into())}
    // Null for unchanged fields. Opening a file can cause an automatic
    // access-time update, so only compare that field when editing it.
    let selected=|field|if kind==field{&ft as *const FILETIME}else{std::ptr::null()};
    if unsafe{SetFileTime(file.as_raw_handle(),selected(TimeField::Created),selected(TimeField::Accessed),selected(TimeField::Modified))}==0{
        return Err(format!("Timestamp not saved: {}",std::io::Error::last_os_error()))
    }
    Ok(())
}

enum ShareState{Idle,Loading,Ready(shares::Inspection),Error(String)}
// Pick/Looking/Review carry the draft share name and access while a named grantee is chosen.
enum ShareEdit{Create(TextField,shares::Access),CreateConfirm(String,shares::Access),Details(shares::Share,usize),Remove(shares::Share),Pick(TextField,String,shares::Access),Looking(String,String,shares::Access),Review(acl::Account,String,shares::Access),Edit(shares::Share,shares::Access)}
enum ShareAction{Create(String,shares::Access),Remove(shares::Share),Edit(shares::Share,shares::Access)}
enum AclState{Sid(TextField),Looking(String),Account(acl::Account),Review(acl::Edit),AllowScope(acl::Edit),AllowConfirm(acl::Edit),DenyReview(acl::DenyEdit),DenyScope(acl::DenyEdit),DenyConfirm(acl::DenyEdit),Owner(acl::OwnerEdit),Inheritance(acl::InheritanceEdit),EnableInheritance(acl::EnableInheritanceEdit),EffectiveChoice,EffectiveLoading,EffectiveError(String),Effective{report:acl::AccessReport,page:usize},PropagationLoading,PropagationError(String),Propagation{report:acl::PropagationReport,page:usize},PropagationConfirm{report:acl::PropagationReport,page:usize},PropagationApplying{total:usize,deny:bool},PropagationResult(Result<acl::PropagationOutcome,String>)}
type AccountLookup=std::sync::Arc<std::sync::Mutex<Option<Result<acl::Account,String>>>>;
type EffectiveLookup=std::sync::Arc<std::sync::Mutex<Option<Result<acl::AccessReport,String>>>>;
type PropagationLookup=(std::sync::Arc<std::sync::atomic::AtomicBool>,std::sync::Arc<std::sync::Mutex<Option<Result<acl::PropagationReport,String>>>>);
type PropagationApplyLookup=(std::sync::Arc<std::sync::atomic::AtomicBool>,std::sync::Arc<std::sync::atomic::AtomicUsize>,std::sync::Arc<std::sync::Mutex<Option<Result<acl::PropagationOutcome,String>>>>);
enum ShareMessage{Inspected(Result<shares::Inspection,String>),Done(Result<String,String>,Result<shares::Inspection,String>)}
enum VersionState{Idle,Loading,Ready(versions::Inspection),Error(String)}
enum VersionRow{Vss(usize),History(usize)}
enum VersionChoice{Vss{info:versions::Inspection,item:versions::Version},History(file_history::Review)}
impl VersionChoice{
    fn is_folder(&self)->bool{matches!(self,Self::Vss{item,..} if item.is_folder())}
    fn target(&self)->&Path{match self{Self::Vss{info,..}=>&info.target.path,Self::History(review)=>review.target()}}
    fn date(&self)->String{match self{Self::Vss{item,..}=>item.date(),Self::History(review)=>review.date()}}
    fn size(&self)->String{match self{Self::Vss{item,..}=>item.size(),Self::History(review)=>review.size()}}
    fn label(&self)->&str{match self{Self::Vss{..}=>"VSS snapshot",Self::History(_)=>"File History direct copy · catalog unverified"}}
    fn source(&self)->String{match self{Self::Vss{..}=>"Existing local shadow snapshot".into(),Self::History(review)=>review.source().display().to_string()}}
    fn suggested_name(&self)->String{match self{Self::Vss{info,item}=>item.suggested_name(&info.target.path),Self::History(review)=>review.suggested_name()}}
}
struct VersionEdit{choice:VersionChoice,name:TextField}
enum VersionMessage{Inspected(Result<versions::Inspection,String>),Done(Result<String,String>,Result<versions::Inspection,String>),HistoryDone(Result<String,String>,file_history::View)}
struct Props{path:PathBuf,meta:Option<std::fs::Metadata>,tab:usize,page:usize,scan:Option<size_scan::View>,scan_worker:Option<std::sync::Arc<size_scan::Worker>>,details:Rows,security:Result<acl::Snapshot,String>,sharing:ShareState,
    name:TextField,flags:u32,original_flags:u32,extension_confirm:Option<String>,hwnd:isize,file_type:String,opens_with:String,time_edit:Option<TimeEdit>,acl_edit:Option<AclState>,acl_owner_mode:bool,acl_deny_mode:bool,acl_effective_mode:bool,acl_lookup:Option<AccountLookup>,effective_lookup:Option<EffectiveLookup>,propagation_lookup:Option<PropagationLookup>,propagation_apply_lookup:Option<PropagationApplyLookup>,share_edit:Option<ShareEdit>,share_grantee:Option<acl::Account>,share_lookup:Option<AccountLookup>,share_generation:u64,share_working:bool,versions:VersionState,version_edit:Option<VersionEdit>,version_generation:u64,version_working:bool,history_generation:u64,history:file_history::View}

impl Props{
    fn new(path:PathBuf)->Self{
        let mut p=Self{path,meta:None,tab:0,page:0,scan:None,scan_worker:None,details:Vec::new(),security:Err("Permissions not read".into()),sharing:ShareState::Idle,
            name:TextField::new(),flags:0,original_flags:0,extension_confirm:None,hwnd:0,file_type:String::new(),opens_with:String::new(),time_edit:None,acl_edit:None,acl_owner_mode:false,acl_deny_mode:false,acl_effective_mode:false,acl_lookup:None,effective_lookup:None,propagation_lookup:None,propagation_apply_lookup:None,share_edit:None,share_grantee:None,share_lookup:None,share_generation:0,share_working:false,versions:VersionState::Idle,version_edit:None,version_generation:0,version_working:false,history_generation:0,history:file_history::View::Idle};
        p.refresh();p
    }
    fn refresh(&mut self){
        self.cancel_propagation();self.stop_scan();self.scan=None;
        self.meta=std::fs::symlink_metadata(&self.path).ok();
        self.name.set_text(&label(&self.path));self.extension_confirm=None;self.time_edit=None;self.acl_edit=None;self.acl_owner_mode=false;self.acl_deny_mode=false;self.acl_effective_mode=false;
        self.original_flags=self.meta.as_ref().map_or(0,|m|m.file_attributes()&EDITABLE_FLAGS);self.flags=self.original_flags;
        (self.file_type,self.opens_with)=if self.meta.as_ref().is_some_and(|m|m.is_dir()){("File folder".into(),String::new())}else{association(&self.path)};
        self.details=if self.meta.as_ref().is_some_and(|m|m.is_file()&&m.file_attributes()&0x400==0){version(&self.path)}else{Vec::new()};self.security=acl::inspect(&self.path);self.share_generation=self.share_generation.wrapping_add(1);self.sharing=ShareState::Idle;self.share_edit=None;
        self.version_generation=self.version_generation.wrapping_add(1);self.versions=VersionState::Idle;self.version_edit=None;
        self.history_generation=self.history_generation.wrapping_add(1);self.history=file_history::View::Idle;
    }
    fn rows(&self)->Rows{
        let Some(m)=&self.meta else{return vec![row("Error","File or folder is unavailable.")]};
        let a=m.file_attributes();let dir=m.is_dir();let no_size=if a&0x400!=0{"Reparse point · not measured"}else{"Not measured"};
        match self.tab{
            0=>vec![
                row("Type",self.file_type.clone()),
                row(if dir{"Contains"}else{"Opens with"},if dir{self.scan.as_ref().map_or(no_size.into(),size_scan::View::contains)}else{self.opens_with.clone()}),
                row("Location",self.path.parent().unwrap_or(&self.path).display().to_string()),
                row("Size",if dir{self.scan.as_ref().map_or(no_size.into(),size_scan::View::size)}else{bytes(m.len())}),
                row("Size on disk",self.scan.as_ref().map_or(no_size.into(),|s|s.disk(dir))),
                row("Created",date(m.creation_time())),row("Modified",date(m.last_write_time())),row("Accessed",date(m.last_access_time())),
                row("Attributes",attrs((a&!EDITABLE_FLAGS)|self.flags))],
            1=>{let mut r=vec![row("Full path",self.path.display().to_string()),row("Name",label(&self.path)),row("Extension",self.path.extension().map_or("—".into(),|s|s.to_string_lossy().into_owned())),row("Logical bytes",if dir{self.scan.as_ref().map_or(no_size.into(),size_scan::View::logical_bytes)}else{m.len().to_string()}),row("Attributes",attrs(a)),row("Created",date(m.creation_time())),row("Modified",date(m.last_write_time())),row("Accessed",date(m.last_access_time()))];r.extend(self.details.clone());r},
            2=>match &self.security{Ok(snapshot)=>snapshot.rows(),Err(e)=>vec![row("Permissions",e.clone())]},
            3=>match &self.sharing{
                ShareState::Idle=>vec![row("Sharing","Select Refresh to query active SMB shares.")],
                ShareState::Loading=>vec![row("Sharing","Checking local SMB shares…")],
                ShareState::Ready(info)=>info.rows(),
                ShareState::Error(err)=>vec![row("Sharing","Live SMB information is unavailable."),row("Reason",err.clone())],
            },
            _=>{
                let mut rows=self.history.rows();
                rows.extend(match &self.versions{
                    VersionState::Idle=>vec![row("VSS versions","Select Refresh to query local snapshots.")],
                    VersionState::Loading=>vec![row("VSS versions","Checking local snapshots…")],
                    VersionState::Ready(info)=>info.rows(),
                    VersionState::Error(err)=>vec![row("VSS versions","Information unavailable."),row("Reason",err.clone()),row("Note","This does not mean there are no backups.")],
                });
                rows.extend(self.history.candidate_rows());
                rows
            },
        }
    }
    fn folder(&self)->bool{self.meta.as_ref().is_some_and(|m|m.is_dir())}
    fn editable(&self)->bool{self.path.file_name().is_some()&&self.meta.as_ref().is_some_and(|m|m.file_attributes()&0x400==0)}
    fn dirty(&self)->bool{self.editable()&&(self.name.text!=label(&self.path)||self.flags!=self.original_flags)}
    fn scanning(&self)->bool{self.scan.as_ref().is_some_and(size_scan::View::running)}
    fn stop_scan(&mut self){
        if let Some(worker)=self.scan_worker.take(){self.scan=Some(worker.stop());}
    }
    fn start_scan(&mut self){
        self.stop_scan();self.scan=None;
        if self.hwnd==0{return}
        let Some(m)=&self.meta else{return};
        if m.file_attributes()&0x400!=0{return}
        let kind=if m.is_dir(){size_scan::Kind::Folder}else if m.is_file(){size_scan::Kind::File(m.len())}else{return};
        let worker=size_scan::launch(self.path.clone(),kind,self.hwnd,SCAN);
        self.scan=Some(worker.peek());self.scan_worker=Some(worker);
    }
    fn start_shares(&mut self){
        if self.hwnd==0||self.tab!=3||!self.folder()||self.share_working{return}
        self.share_generation=self.share_generation.wrapping_add(1);
        self.sharing=ShareState::Loading;let p=self.path.clone();let hwnd=self.hwnd;let generation=self.share_generation;
        std::thread::spawn(move||crate::fm::live::post_boxed(hwnd,SHARE_MESSAGE,(generation,ShareMessage::Inspected(shares::inspect(&p)))));
    }
    fn share_detail_row(&self,row:usize)->Option<usize>{
        if self.tab!=3||self.share_working||self.dirty(){return None}
        let ShareState::Ready(info)=&self.sharing else{return None};
        let index=row.checked_sub(2)?;
        info.shares.get(index).map(|_|index)
    }
    fn new_share(&mut self,cx:&mut Cx){
        if self.tab!=3||self.dirty()||self.share_working||!matches!(&self.sharing,ShareState::Ready(_)){return}
        let mut name=TextField::new();name.set_text(&shares::suggestion(&label(&self.path)));
        self.share_grantee=None;
        self.share_edit=Some(ShareEdit::Create(name,shares::Access::Read));cx.invalidate();
    }
    fn pick_share_account(&mut self,cx:&mut Cx){
        if self.share_working||self.dirty(){return}
        let Some(ShareEdit::Create(field,access))=&self.share_edit else{return};
        self.share_edit=Some(ShareEdit::Pick(TextField::new(),field.text.clone(),*access));cx.invalidate();
    }
    fn use_current_share_account(&mut self,cx:&mut Cx){
        let Some(ShareEdit::Pick(_,name,access))=&self.share_edit else{return};
        let mut field=TextField::new();field.set_text(name);
        self.share_grantee=None;self.share_edit=Some(ShareEdit::Create(field,*access));cx.invalidate();
    }
    fn find_share_account(&mut self,cx:&mut Cx){
        let Some(ShareEdit::Pick(field,name,access))=&self.share_edit else{return};
        let query=field.text.trim().to_owned();
        // Named selection is for exact Windows user names; raw SIDs are not accepted here.
        if query.starts_with("S-")||!acl::valid_account_query(&query){cx.toast("Enter one exact Windows user name, such as PC\\username.",None);return}
        if self.share_lookup.is_some(){cx.toast("A previous account lookup is still running. Try again when it finishes.",None);return}
        let slot:AccountLookup=std::sync::Arc::new(std::sync::Mutex::new(None));
        let worker=slot.clone();let h=cx.hwnd();let input=query.clone();
        // Wake-only message; the worker holds no file handle and cannot change a share.
        let spawned=std::thread::Builder::new().name("winrust-share-account-lookup".into()).spawn(move||{
            let result=acl::resolve_account(&input);
            if let Ok(mut cell)=worker.lock(){*cell=Some(result);}
            unsafe{windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(h as *mut _,SHARE_LOOKUP_MESSAGE,0,0);}
        });
        if let Err(e)=spawned{cx.toast(format!("Could not start account lookup: {e}"),None);return}
        self.share_lookup=Some(slot);
        self.share_edit=Some(ShareEdit::Looking(query,name.clone(),*access));cx.invalidate();
    }
    fn finish_share_lookup(&mut self,cx:&mut Cx){
        let result=self.share_lookup.as_ref().and_then(|slot|slot.lock().ok()?.take());
        let Some(result)=result else{return};
        self.share_lookup=None;
        // A cancelled review discards a late result.
        if !matches!(&self.share_edit,Some(ShareEdit::Looking(..))){return}
        let Some(ShareEdit::Looking(query,name,access))=self.share_edit.take()else{return};
        let checked=result.and_then(|account|{
            let ShareState::Ready(info)=&self.sharing else{return Err("Share information is not ready. Refresh and try again.".to_owned())};
            shares::check_grantee(&account,&info.sid)?;Ok(account)
        });
        match checked{
            Ok(account)=>self.share_edit=Some(ShareEdit::Review(account,name,access)),
            Err(e)=>{let mut field=TextField::new();field.set_text(&query);self.share_edit=Some(ShareEdit::Pick(field,name,access));cx.toast(e,None);}
        }
        cx.invalidate();
    }
    fn use_share_account(&mut self,cx:&mut Cx){
        let Some(ShareEdit::Review(account,name,access))=&self.share_edit else{return};
        let mut field=TextField::new();field.set_text(name);
        let (account,access)=(account.clone(),*access);
        self.share_grantee=Some(account);self.share_edit=Some(ShareEdit::Create(field,access));cx.invalidate();
    }
    fn share_details(&mut self,row:usize,cx:&mut Cx){
        let Some(i)=self.share_detail_row(row)else{return};
        let ShareState::Ready(info)=&self.sharing else{return};
        self.share_edit=Some(ShareEdit::Details(info.shares[i].clone(),0));cx.invalidate();
    }
    fn review_share_remove(&mut self,cx:&mut Cx){
        let Some(ShareEdit::Details(share,_))=&self.share_edit else{return};
        let ShareState::Ready(info)=&self.sharing else{return};
        if self.dirty()||self.share_working||!share.removable(&info.target,&info.sid){return}
        self.share_edit=Some(ShareEdit::Remove(share.clone()));cx.invalidate();
    }
    fn review_share_edit(&mut self,cx:&mut Cx){
        let Some(ShareEdit::Details(share,_))=&self.share_edit else{return};
        let ShareState::Ready(info)=&self.sharing else{return};
        if self.dirty()||self.share_working{return}
        let Some(old)=share.editable(&info.target,&info.sid)else{return};
        let new=if old==shares::Access::Read{shares::Access::Change}else{shares::Access::Read};
        self.share_edit=Some(ShareEdit::Edit(share.clone(),new));cx.invalidate();
    }
    fn confirm_share(&mut self,cx:&mut Cx){
        if self.share_working||self.dirty(){return}
        if let Some(ShareEdit::Create(field,access))=&self.share_edit{
            if !shares::valid_name(&field.text){cx.toast("Use 1–64 letters, digits, underscore or hyphen.",None);return}
            self.share_edit=Some(ShareEdit::CreateConfirm(field.text.clone(),*access));cx.invalidate();return
        }
        if !matches!(&self.share_edit,Some(ShareEdit::CreateConfirm(..)|ShareEdit::Remove(_)|ShareEdit::Edit(..))){return}
        let ShareState::Ready(info)=&self.sharing else{return};
        let info=info.clone();let Some(edit)=self.share_edit.take()else{return};
        // Move only plain data to the worker; no UI or handle borrowed across threads.
        let action=match edit{ShareEdit::CreateConfirm(name,access)=>ShareAction::Create(name,access),ShareEdit::Remove(share)=>ShareAction::Remove(share),ShareEdit::Edit(share,access)=>ShareAction::Edit(share,access),_=>return};
        let grantee=self.share_grantee.clone();
        self.share_working=true;self.share_generation=self.share_generation.wrapping_add(1);
        let generation=self.share_generation;let hwnd=self.hwnd;let path=self.path.clone();
        std::thread::spawn(move||{
            let result=match action{ShareAction::Create(name,access)=>shares::create(&path,&info,&name,access,grantee.as_ref()),ShareAction::Remove(share)=>shares::remove(&path,&info,&share),ShareAction::Edit(share,access)=>shares::change_access(&path,&info,&share,access)};
            let latest=shares::inspect(&path);
            crate::fm::live::post_boxed(hwnd,SHARE_MESSAGE,(generation,ShareMessage::Done(result,latest)));
        });cx.invalidate();
    }
    fn start_versions(&mut self){
        if self.hwnd==0||self.tab!=4||self.meta.is_none()||self.version_working{return}
        self.history_generation=self.history_generation.wrapping_add(1);self.history=file_history::View::Loading;
        let hg=self.history_generation;let hwnd=self.hwnd;let history_path=self.path.clone();
        std::thread::spawn(move||{
            let view=file_history::inspect(&history_path,|view|{crate::fm::live::post_boxed(hwnd,HISTORY_MESSAGE,(hg,view));});
            crate::fm::live::post_boxed(hwnd,HISTORY_MESSAGE,(hg,view));
        });
        self.version_generation=self.version_generation.wrapping_add(1);self.versions=VersionState::Loading;
        let generation=self.version_generation;let hwnd=self.hwnd;let path=self.path.clone();
        std::thread::spawn(move||crate::fm::live::post_boxed(hwnd,VERSION_MESSAGE,(generation,VersionMessage::Inspected(versions::inspect(&path)))));
    }
    fn version_row(&self,row:usize)->Option<VersionRow>{
        if self.tab!=4||self.version_working||self.dirty(){return None}
        let relative=file_history::vss_row(row)?;
        let count=match &self.versions{
            VersionState::Ready(info)=>{
                if let Some(i)=info.export_row(relative){return Some(VersionRow::Vss(i))}
                4+info.versions.len()
            }
            VersionState::Error(_)=>3,
            // No History button until the number of preceding VSS rows
            // is settled. A delayed VSS query cannot remap a live button.
            VersionState::Idle|VersionState::Loading=>return None,
        };
        let index=relative.checked_sub(count)?;
        self.history.can_copy(index).then_some(VersionRow::History(index))
    }
    fn open_version(&mut self,row:usize,cx:&mut Cx){
        let Some(index)=self.version_row(row)else{return};
        let choice=match index{
            VersionRow::Vss(i)=>{
                let VersionState::Ready(info)=&self.versions else{return};
                VersionChoice::Vss{info:info.clone(),item:info.versions[i].clone()}
            }
            VersionRow::History(i)=>{
                let Some(review)=self.history.review(i)else{return};
                VersionChoice::History(review)
            }
        };
        let mut name=TextField::new();name.set_text(&choice.suggested_name());
        self.version_edit=Some(VersionEdit{choice,name});cx.invalidate();
    }
    fn confirm_version(&mut self,cx:&mut Cx){
        if self.version_working||self.dirty(){return}
        let Some(edit)=&self.version_edit else{return};
        if !versions::valid_name(&edit.name.text){cx.toast("Choose a valid new file name (up to 180 characters).",None);return}
        let edit=self.version_edit.take().unwrap();
        let name=edit.name.text;
        self.version_working=true;self.version_generation=self.version_generation.wrapping_add(1);
        let generation=self.version_generation;let hwnd=self.hwnd;let path=self.path.clone();
        // Freeze both provider generations when a reviewed copy starts.
        // A queued history result cannot replace the reviewed candidate.
        if matches!(&edit.choice,VersionChoice::History(_)){self.history_generation=self.history_generation.wrapping_add(1);}
        std::thread::spawn(move||{
            let message=match edit.choice{
                VersionChoice::Vss{info,item}=>{
                    let result=versions::export(&path,&info,&item,&name);
                    VersionMessage::Done(result,versions::inspect(&path))
                }
                VersionChoice::History(review)=>{
                    let result=file_history::export(&path,&review,&name);
                    VersionMessage::HistoryDone(result,file_history::inspect(&path,|_|{}))
                }
            };
            crate::fm::live::post_boxed(hwnd,VERSION_MESSAGE,(generation,message));
        });cx.invalidate();
    }
    fn toggle(&mut self,mask:u32){
        if self.editable()&&!(mask==1&&self.folder()){self.flags^=mask;}
    }
    fn edit_timestamp(&mut self,kind:TimeField,cx:&mut Cx){
        if !self.editable(){return}
        if self.dirty(){cx.toast("Apply or refresh pending properties before editing the timestamp.",None);return}
        match time_handle(&self.path){
            Ok((_,stamp))=>{
                let mut field=TextField::new();
                if let Some(value)=utc_text(file_time(kind.value(stamp))){field.set_text(&value);}
                self.time_edit=Some(TimeEdit{stamp,kind,field});cx.invalidate();
            }
            Err(err)=>cx.toast(err,None),
        }
    }
    fn save_timestamp(&mut self,cx:&mut Cx){
        let Some(edit)=&self.time_edit else{return};
        let Some(ft)=parse_utc(&edit.field.text)else{cx.toast("Enter a valid UTC date: YYYY-MM-DD HH:MM:SS.",None);return};
        // A Save with unchanged display text is a no-op, preserving subsecond precision.
        if utc_text(file_time(edit.kind.value(edit.stamp))).as_deref()==Some(edit.field.text.trim()){
            self.time_edit=None;cx.invalidate();return
        }
        let label=edit.kind.label();
        match write_timestamp(&self.path,edit.stamp,edit.kind,ft){
            Ok(())=>{self.refresh();self.start_scan();cx.toast(format!("{label} timestamp saved."),None);}
            Err(err)=>cx.toast(err,None),
        }
        cx.invalidate();
    }
    fn can_effective_access(&self)->bool{
        self.tab==2&&!self.dirty()&&self.editable()&&self.security.is_ok()
    }
    fn start_effective_access(&mut self,cx:&mut Cx){
        if !self.can_effective_access(){return}
        if self.effective_lookup.is_some(){cx.toast("A previous access check is still finishing. Try again shortly.",None);return}
        self.acl_owner_mode=false;self.acl_deny_mode=false;self.acl_effective_mode=false;
        self.acl_edit=Some(AclState::EffectiveChoice);cx.invalidate();
    }
    fn choose_effective_user(&mut self,cx:&mut Cx){
        if !matches!(&self.acl_edit,Some(AclState::EffectiveChoice)){return}
        self.acl_owner_mode=false;self.acl_deny_mode=false;self.acl_effective_mode=true;
        self.acl_edit=Some(AclState::Sid(TextField::new()));cx.invalidate();
    }
    fn launch_effective(&mut self,account:Option<acl::Account>,cx:&mut Cx){
        if !self.can_effective_access(){return}
        if self.effective_lookup.is_some(){cx.toast("A previous access check is still finishing. Try again shortly.",None);return}
        let Ok(expected)=&self.security else{return};
        let expected=expected.clone();let path=self.path.clone();let hwnd=cx.hwnd();
        let slot:EffectiveLookup=std::sync::Arc::new(std::sync::Mutex::new(None));
        let worker=slot.clone();
        let spawned=std::thread::Builder::new().name("winrust-effective-access".into()).spawn(move||{
            let result=match account{
                Some(account)=>acl::effective_named(&path,&expected,&account),
                None=>acl::effective_current(&path,&expected),
            };
            if let Ok(mut cell)=worker.lock(){*cell=Some(result);}
            // Wake only. No raw allocation is sent to a possibly closed dialog.
            unsafe{windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(hwnd as *mut _,ACL_EFFECTIVE_MESSAGE,0,0);}
        });
        if let Err(e)=spawned{cx.toast(format!("Could not start access check: {e}"),None);return}
        self.effective_lookup=Some(slot);self.acl_edit=Some(AclState::EffectiveLoading);cx.invalidate();
    }
    fn cancel_propagation(&self){
        if let Some((cancel,_))=&self.propagation_lookup{cancel.store(true,std::sync::atomic::Ordering::Relaxed);}
        if let Some((cancel,_,_))=&self.propagation_apply_lookup{cancel.store(true,std::sync::atomic::Ordering::Relaxed);}
    }
    fn launch_propagation(&mut self,cx:&mut Cx){
        if self.propagation_lookup.is_some(){cx.toast("Previous preview is still finishing. Try again shortly.",None);return}
        let rule=match &self.acl_edit{
            Some(AclState::Review(edit))=>edit.preview_rule(),
            Some(AclState::DenyReview(edit))=>edit.preview_rule(),
            _=>None,
        };
        let (Some(rule),Ok(expected))=(rule,&self.security)else{return};
        let expected=expected.clone();let path=self.path.clone();let hwnd=cx.hwnd();
        let cancel=std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let slot:std::sync::Arc<std::sync::Mutex<Option<Result<acl::PropagationReport,String>>>>=std::sync::Arc::new(std::sync::Mutex::new(None));
        let flag=cancel.clone();let worker=slot.clone();
        let spawned=std::thread::Builder::new().name("winrust-acl-child-preview".into()).spawn(move||{
            let result=acl::preview_propagation(&path,&expected,&rule,&flag);
            if let Ok(mut cell)=worker.lock(){*cell=Some(result);}
            unsafe{windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(hwnd as *mut _,ACL_PROPAGATION_MESSAGE,0,0);}
        });
        if let Err(e)=spawned{cx.toast(format!("Could not start child preview: {e}"),None);return}
        self.propagation_lookup=Some((cancel,slot));self.acl_edit=Some(AclState::PropagationLoading);cx.invalidate();
    }
    fn launch_propagation_apply(&mut self,cx:&mut Cx){
        if self.propagation_apply_lookup.is_some(){return}
        let Some(AclState::PropagationConfirm{report,..})=self.acl_edit.take()else{return};
        let total=report.apply_count();let deny=report.rule.is_deny();
        if total==0{self.acl_edit=Some(AclState::Propagation{report,page:0});cx.invalidate();return}
        self.stop_scan();
        let cancel=std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let count=std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let slot:std::sync::Arc<std::sync::Mutex<Option<Result<acl::PropagationOutcome,String>>>>=std::sync::Arc::new(std::sync::Mutex::new(None));
        let flag=cancel.clone();let progress=count.clone();let worker=slot.clone();let hwnd=cx.hwnd();
        let spawned=std::thread::Builder::new().name("winrust-acl-child-apply".into()).spawn(move||{
            let result=acl::apply_propagation(&report,&flag,|n|{
                progress.store(n,std::sync::atomic::Ordering::Relaxed);
                unsafe{windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(hwnd as *mut _,ACL_PROPAGATION_APPLY_MESSAGE,0,0);}
            });
            if let Ok(mut cell)=worker.lock(){*cell=Some(result);}
            unsafe{windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(hwnd as *mut _,ACL_PROPAGATION_APPLY_MESSAGE,0,0);}
        });
        match spawned{
            Ok(_)=>{self.propagation_apply_lookup=Some((cancel,count,slot));self.acl_edit=Some(AclState::PropagationApplying{total,deny});}
            Err(e)=>{self.acl_edit=Some(AclState::PropagationResult(Err(format!("Could not start Apply: {e}"))));}
        }
        cx.invalidate();
    }
    fn finish_propagation_apply(&mut self,cx:&mut Cx){
        let result=self.propagation_apply_lookup.as_ref().and_then(|(_,_,slot)|slot.lock().ok()?.take());
        if let Some(result)=result{
            self.propagation_apply_lookup=None;
            self.security=acl::inspect(&self.path);
            self.acl_edit=Some(AclState::PropagationResult(result));
        }
        cx.invalidate();
    }
    fn finish_propagation(&mut self,cx:&mut Cx){
        let result=self.propagation_lookup.as_ref().and_then(|(_,slot)|slot.lock().ok()?.take());
        let Some(result)=result else{return};
        self.propagation_lookup=None;
        if !matches!(&self.acl_edit,Some(AclState::PropagationLoading)){return}
        self.acl_edit=Some(match result{
            Ok(report)=>AclState::Propagation{report,page:0},
            Err(error)=>AclState::PropagationError(error),
        });cx.invalidate();
    }
    fn finish_effective_access(&mut self,cx:&mut Cx){
        let result=self.effective_lookup.as_ref().and_then(|slot|slot.lock().ok()?.take());
        let Some(result)=result else{return};
        self.effective_lookup=None;
        if !matches!(&self.acl_edit,Some(AclState::EffectiveLoading)){return}
        self.acl_edit=Some(match result{
            Ok(report)=>AclState::Effective{report,page:0},
            Err(error)=>AclState::EffectiveError(error),
        });
        cx.invalidate();
    }
    fn acl_row(&self,i:usize)->Option<usize>{
        if self.tab!=2||!self.editable(){return None}
        self.security.as_ref().ok()?.editable_row(i)
    }
    fn open_acl(&mut self,row:usize,cx:&mut Cx){
        if self.dirty(){cx.toast("Apply or refresh pending properties before editing permissions.",None);return}
        let Some(index)=self.acl_row(row)else{return};
        let Ok(snapshot)=&self.security else{return};
        self.acl_owner_mode=false;self.acl_deny_mode=false;self.acl_effective_mode=false;
        if snapshot.entries.get(index).is_some_and(|a|a.is_deny()){
            match acl::DenyEdit::begin_existing(&self.path,snapshot,index){
                Ok(edit)=>{self.acl_edit=Some(AclState::DenyReview(edit));cx.invalidate();}
                Err(e)=>cx.toast(e,None),
            }
            return
        }
        match acl::Edit::begin(&self.path,snapshot,index){
            Ok(edit)=>{self.acl_edit=Some(AclState::Review(edit));cx.invalidate();}
            Err(err)=>cx.toast(err,None),
        }
    }
    fn can_add_acl(&self)->bool{
        self.tab==2&&self.editable()&&self.security.as_ref().is_ok_and(|s|s.can_add())
    }
    fn add_acl(&mut self,cx:&mut Cx){
        if !self.can_add_acl(){return}
        if self.dirty(){cx.toast("Apply or refresh pending properties before editing permissions.",None);return}
        self.acl_owner_mode=false;self.acl_deny_mode=false;self.acl_effective_mode=false;self.acl_edit=Some(AclState::Sid(TextField::new()));cx.invalidate();
    }
    fn can_add_deny(&self)->bool{
        self.tab==2&&self.editable()&&self.security.as_ref().is_ok_and(|s|s.can_add_deny())
    }
    fn choose_deny(&mut self,cx:&mut Cx){
        if !self.can_add_deny(){return}
        if self.dirty(){cx.toast("Apply or refresh pending properties before editing permissions.",None);return}
        self.acl_owner_mode=false;self.acl_deny_mode=true;self.acl_effective_mode=false;self.acl_edit=Some(AclState::Sid(TextField::new()));cx.invalidate();
    }
    fn review_deny(&mut self,remove:bool,cx:&mut Cx){
        if !matches!(&self.acl_edit,Some(AclState::DenyReview(_))){return}
        let Some(AclState::DenyReview(mut edit))=self.acl_edit.take()else{return};
        if remove&&edit.can_remove(){edit.review_remove();}
        if edit.can_review(){self.acl_edit=Some(AclState::DenyConfirm(edit));}
        else{self.acl_edit=Some(AclState::DenyReview(edit));}
        cx.invalidate();
    }
    fn save_deny(&mut self,cx:&mut Cx){
        if !matches!(&self.acl_edit,Some(AclState::DenyConfirm(_))){return}
        let Some(AclState::DenyConfirm(edit))=self.acl_edit.take()else{return};
        if edit.folder(){self.stop_scan();}
        let result=edit.save();drop(edit);self.refresh();self.start_scan();
        match result{Ok(())=>cx.toast("Deny rule change saved and verified.",None),Err(e)=>cx.toast(e,None)}
        cx.invalidate();
    }
    fn can_change_owner(&self)->bool{
        self.tab==2&&self.editable()&&self.security.as_ref().is_ok_and(|s|s.can_change_owner())
    }
    fn choose_owner(&mut self,cx:&mut Cx){
        if !self.can_change_owner(){return}
        if self.dirty(){cx.toast("Apply or refresh pending properties before changing the owner.",None);return}
        self.acl_owner_mode=true;self.acl_deny_mode=false;self.acl_effective_mode=false;self.acl_edit=Some(AclState::Sid(TextField::new()));cx.invalidate();
    }
    fn can_disable_inheritance(&self)->bool{
        self.tab==2&&self.editable()&&self.security.as_ref().is_ok_and(|s|s.can_disable_inheritance())
    }
    fn can_enable_inheritance(&self)->bool{
        self.tab==2&&self.editable()&&self.security.as_ref().is_ok_and(|s|s.can_enable_inheritance())
    }
    fn review_enable_inheritance(&mut self,cx:&mut Cx){
        if !self.can_enable_inheritance(){return}
        if self.dirty(){cx.toast("Apply or refresh pending properties before changing inheritance.",None);return}
        let Ok(snapshot)=&self.security else{return};
        match acl::EnableInheritanceEdit::begin(&self.path,snapshot){
            Ok(edit)=>{self.acl_edit=Some(AclState::EnableInheritance(edit));cx.invalidate();}
            Err(e)=>cx.toast(e,None),
        }
    }
    fn save_enable_inheritance(&mut self,cx:&mut Cx){
        if !matches!(&self.acl_edit,Some(AclState::EnableInheritance(_))){return}
        if !matches!(&self.acl_edit,Some(AclState::EnableInheritance(edit)) if edit.page+1==edit.pages()){return}
        let Some(AclState::EnableInheritance(edit))=self.acl_edit.take()else{return};
        if edit.folder(){self.stop_scan();}
        let result=edit.save();drop(edit);
        self.refresh();self.start_scan();
        match result{Ok(())=>cx.toast("Inheritance enabled; reviewed parent rules verified.",None),Err(e)=>cx.toast(e,None)}
        cx.invalidate();
    }
    fn review_inheritance(&mut self,cx:&mut Cx){
        if !self.can_disable_inheritance(){return}
        if self.dirty(){cx.toast("Apply or refresh pending properties before changing inheritance.",None);return}
        let Ok(snapshot)=&self.security else{return};
        match acl::InheritanceEdit::begin(&self.path,snapshot){
            Ok(edit)=>{self.acl_edit=Some(AclState::Inheritance(edit));cx.invalidate();}
            Err(e)=>cx.toast(e,None),
        }
    }
    fn save_inheritance(&mut self,cx:&mut Cx){
        if !matches!(&self.acl_edit,Some(AclState::Inheritance(_))){return}
        let Some(AclState::Inheritance(edit))=self.acl_edit.take()else{return};
        if edit.folder(){self.stop_scan();}
        let result=edit.save();drop(edit);
        self.refresh();self.start_scan();
        match result{Ok(())=>cx.toast("Inheritance disabled; existing access rules retained and verified.",None),Err(e)=>cx.toast(e,None)}
        cx.invalidate();
    }
    fn begin_add_sid(&mut self,sid:&str,cx:&mut Cx){
        let Ok(snapshot)=&self.security else{return};
        match acl::Edit::begin_add(&self.path,snapshot,sid){
            Ok(edit)=>{self.acl_edit=Some(AclState::Review(edit));cx.invalidate();}
            Err(err)=>cx.toast(err,None),
        }
    }
    fn review_add_acl(&mut self,cx:&mut Cx){
        let Some(AclState::Sid(field))=&self.acl_edit else{return};
        let query=field.text.trim().to_owned();
        if query.starts_with("S-") {
            if self.acl_effective_mode{cx.toast("Search for an exact Windows user name to evaluate its account context.",None);return}
            if self.acl_deny_mode{cx.toast("For a new or stronger Deny, search for the exact Windows user name.",None);return}
            if self.acl_owner_mode{cx.toast("Choose a resolvable account name or the current WinRust account for ownership.",None);return}
            self.begin_add_sid(&query,cx);return
        }
        if !acl::valid_account_query(&query){cx.toast("Enter an exact Windows account or group name.",None);return}
        if self.acl_lookup.is_some(){cx.toast("A previous account lookup is still running. Try again when it finishes.",None);return}
        let slot:AccountLookup=std::sync::Arc::new(std::sync::Mutex::new(None));
        let worker=slot.clone();
        let h=cx.hwnd();let input=query.clone();
        // The worker has no file handle and cannot modify permissions. Message
        // is wake-only; no raw heap allocation can leak on dialog close.
        let spawned=std::thread::Builder::new().name("winrust-account-lookup".into()).spawn(move||{
            let result=acl::resolve_account(&input);
            if let Ok(mut cell)=worker.lock(){*cell=Some(result);}
            unsafe{windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(h as *mut _,ACL_LOOKUP_MESSAGE,0,0);}
        });
        if let Err(e)=spawned{cx.toast(format!("Could not start account lookup: {e}"),None);return}
        self.acl_lookup=Some(slot);
        self.acl_edit=Some(AclState::Looking(query));cx.invalidate();
    }
    fn current_acl_account(&mut self,cx:&mut Cx){
        if self.acl_deny_mode||self.acl_effective_mode||!matches!(&self.acl_edit,Some(AclState::Sid(_))){return}
        match acl::process_account(){
            Ok(account)=>{self.acl_edit=Some(AclState::Account(account));cx.invalidate();}
            Err(e)=>cx.toast(e,None),
        }
    }
    fn use_acl_account(&mut self,cx:&mut Cx){
        let Some(AclState::Account(account))=&self.acl_edit else{return};
        if self.acl_effective_mode{
            if !acl::effective_account_candidate(account){cx.toast("Choose a Windows user. A group alone is not a user access context.",None);return}
            let account=account.clone();self.launch_effective(Some(account),cx);
        }else if self.acl_owner_mode{
            let account=account.clone();
            let Ok(snapshot)=&self.security else{return};
            match acl::OwnerEdit::begin(&self.path,snapshot,account){
                Ok(edit)=>{self.acl_edit=Some(AclState::Owner(edit));cx.invalidate();}
                Err(e)=>cx.toast(e,None),
            }
        }else if self.acl_deny_mode{
            let Ok(snapshot)=&self.security else{return};
            match acl::DenyEdit::begin_for_account(&self.path,snapshot,account){
                Ok(edit)=>{self.acl_edit=Some(AclState::DenyReview(edit));cx.invalidate();}
                Err(e)=>cx.toast(e,None),
            }
        }else{
            let sid=account.sid.clone();
            self.begin_add_sid(&sid,cx);
        }
    }
    fn finish_acl_lookup(&mut self,cx:&mut Cx){
        let result=self.acl_lookup.as_ref().and_then(|slot|slot.lock().ok()?.take());
        let Some(result)=result else{return};
        self.acl_lookup=None;
        // Cancelled or replaced review: discard the result. A new name lookup
        // cannot start while an earlier OS lookup is still outstanding.
        if !matches!(&self.acl_edit,Some(AclState::Looking(_))){return}
        let Some(AclState::Looking(query))=self.acl_edit.take()else{return};
        match result{
            Ok(account)=>self.acl_edit=Some(AclState::Account(account)),
            Err(e)=>{let mut field=TextField::new();field.set_text(&query);self.acl_edit=Some(AclState::Sid(field));cx.toast(e,None);}
        }
        cx.invalidate();
    }
    fn save_owner(&mut self,cx:&mut Cx){
        if !matches!(&self.acl_edit,Some(AclState::Owner(_))){return}
        let Some(AclState::Owner(edit))=self.acl_edit.take()else{return};
        let result=edit.save();
        drop(edit);
        self.refresh();self.start_scan();
        match result{Ok(())=>cx.toast("Owner changed and verified.",None),Err(e)=>cx.toast(e,None)}
        cx.invalidate();
    }
    fn review_allow(&mut self,cx:&mut Cx){
        if !matches!(&self.acl_edit,Some(AclState::Review(_))){return}
        let Some(AclState::Review(edit))=self.acl_edit.take()else{return};
        if edit.can_review()&&edit.needs_confirmation()&&!edit.unchanged(){
            self.acl_edit=Some(AclState::AllowConfirm(edit));cx.invalidate();
        }else{
            let ready=edit.can_review();self.acl_edit=Some(AclState::Review(edit));
            if ready{self.save_acl(cx)}else{cx.toast("Select a valid scope and at least one right.",None)}
        }
    }
    fn save_acl(&mut self,cx:&mut Cx){
        if !matches!(&self.acl_edit,Some(AclState::Review(e)) if !e.needs_confirmation()||e.unchanged())&&
            !matches!(&self.acl_edit,Some(AclState::AllowConfirm(_))){return}
        let edit=match self.acl_edit.take(){Some(AclState::Review(e)|AclState::AllowConfirm(e))=>e,_=>return};
        if !edit.can_review(){self.acl_edit=Some(AclState::Review(edit));cx.invalidate();return}
        if edit.folder(){self.stop_scan();}
        let unchanged=edit.unchanged();
        let result=edit.save();
        drop(edit); // release the non-delete-sharing handle before refreshing the view
        self.refresh();self.start_scan();
        match result{
            Ok(())=>cx.toast(if unchanged{"Permissions unchanged."}else{"Permissions saved and verified."},None),
            Err(err)=>cx.toast(err,None),
        }
        cx.invalidate();
    }
    fn apply(&mut self,cx:&mut Cx){
        use windows_sys::Win32::Storage::FileSystem::{MoveFileExW,SetFileAttributesW};
        if !self.dirty(){return}
        let name=self.name.text.clone();let old=label(&self.path);
        let flags=self.flags;let original=self.original_flags;
        if name!=old{
            if !valid_name(&name){cx.toast("Invalid file or folder name.",None);return}
            let Some(parent)=self.path.parent()else{return};
            let dest=parent.join(&name);
            if !self.folder()&&!extension(&self.path).eq_ignore_ascii_case(&extension(&dest))&&self.extension_confirm.as_ref()!=Some(&name){
                self.extension_confirm=Some(name);cx.toast("File extension changed. Press Apply again to confirm.",None);return
            }
            // No MOVEFILE_REPLACE_EXISTING: never overwrite a different file.
            if unsafe{MoveFileExW(wide_os(&self.path).as_ptr(),wide_os(&dest).as_ptr(),0)}==0{
                cx.toast(format!("Rename failed: {}",std::io::Error::last_os_error()),None);return
            }
            self.path=dest;
            self.refresh();self.start_scan();self.flags=flags;
        }
        if flags!=original{
            let Some(m)=std::fs::symlink_metadata(&self.path).ok()else{cx.toast("File no longer available.",None);return};
            if m.file_attributes()&0x400!=0{cx.toast("Reparse point attributes are not edited.",None);return}
            // Apply only explicitly changed flags; do not revert unrelated
            // external updates or directory read-only semantics.
            let a=attribute_change(m.file_attributes(),original,flags,m.is_dir());
            if unsafe{SetFileAttributesW(wide_os(&self.path).as_ptr(),a)}==0{
                cx.toast(format!("Attributes not saved: {}",std::io::Error::last_os_error()),None);return
            }
        }
        self.refresh();self.start_scan();self.start_shares();self.start_versions();cx.toast("Properties saved.",None);
    }

}
impl Drop for Props{fn drop(&mut self){self.cancel_propagation();self.stop_scan();}}
impl App for Props{
    fn title(&self)->String{format!("{} — Properties",label(&self.path))}
    fn min_size(&self)->(f32,f32){(424.0,432.0)}
    fn popup(&self)->bool{true}
    fn caption_height(&self)->f32{0.0}
    fn start(&mut self,hwnd:isize){self.hwnd=hwnd;self.start_scan();}
    fn draw(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>){
        let(w,h)=f.size;
        c.fill(Rect::new(0.0,0.0,w,h),0.0,look::WELL);
        if self.version_working{
            c.text_fit("Saving previous version…",Rect::new(16.0,14.0,w-32.0,36.0),Font::new(20.0,600),look::T1,Align::Start);
            c.text_fit("Copying and verifying the selected version.",Rect::new(16.0,65.0,w-32.0,28.0),look::BODY,look::T2,Align::Start);
            c.text_fit("The original will not be overwritten.",Rect::new(16.0,96.0,w-32.0,28.0),look::BODY,look::T1,Align::Start);
            return
        }
        if let Some(edit)=&mut self.version_edit{
            c.text_fit("Save previous version as copy",Rect::new(16.0,12.0,w-32.0,36.0),Font::new(20.0,600),look::T1,Align::Start);
            c.text_fit(edit.choice.label(),Rect::new(16.0,49.0,w-32.0,24.0),look::BODY,look::T1,Align::Start);
            c.text_fit(&format!("{} · {}",edit.choice.date(),edit.choice.size()),Rect::new(16.0,75.0,w-32.0,24.0),look::BODY,look::T2,Align::Start);
            c.text_fit(&edit.choice.source(),Rect::new(16.0,101.0,w-32.0,24.0),look::BODY,look::T2,Align::Start);
            c.text_fit("Save in the original folder",Rect::new(16.0,128.0,w-32.0,24.0),look::BODY,look::T2,Align::Start);
            let target=edit.choice.target();
            c.text_fit(&target.parent().unwrap_or(target).display().to_string(),Rect::new(16.0,152.0,w-32.0,26.0),look::BODY,look::T1,Align::Start);
            c.text_fit(if edit.choice.is_folder(){"New folder name"}else{"New file name"},Rect::new(16.0,181.0,w-32.0,24.0),look::BODY,look::T2,Align::Start);
            field::field(c,f,VERSION_NAME,Rect::new(16.0,207.0,w-32.0,34.0),&mut edit.name,"New name");
            c.text_fit(if edit.choice.is_folder(){"Max 1,024 entries / 2 GiB; no original metadata restored."}else{"Default data stream only; no original metadata restored."},Rect::new(16.0,248.0,w-32.0,26.0),look::BODY,look::T2,Align::Start);
            c.text_fit("Copy inherits the destination folder permissions.",Rect::new(16.0,279.0,w-32.0,26.0),look::BODY,look::T2,Align::Start);
            c.text_fit("Existing files are never overwritten.",Rect::new(16.0,310.0,w-32.0,26.0),look::BODY,look::T1,Align::Start);
            button(c,f,VERSION_CANCEL,Rect::new(w-224.0,h-46.0,96.0,30.0),"Cancel",Kind::Quiet);
            button(c,f,VERSION_CONFIRM,Rect::new(w-120.0,h-46.0,104.0,30.0),"Save copy",Kind::Accent);
            return
        }
        if self.share_working{
            c.text_fit("Updating SMB share…",Rect::new(16.0,14.0,w-32.0,36.0),Font::new(20.0,600),look::T1,Align::Start);
            c.text_fit("Waiting for Windows to complete and verify the request.",Rect::new(16.0,65.0,w-32.0,28.0),look::BODY,look::T2,Align::Start);
            c.text_fit(&label(&self.path),Rect::new(16.0,96.0,w-32.0,28.0),look::BODY,look::T1,Align::Start);
            return
        }
        if let Some(edit)=&mut self.share_edit{
            let ShareState::Ready(info)=&self.sharing else{return};
            let heading=match edit{ShareEdit::Create(..)=>"Create SMB share",ShareEdit::CreateConfirm(..)=>"Review network access",ShareEdit::Details(..)=>"Share permissions",ShareEdit::Remove(_)=>"Remove SMB share",ShareEdit::Pick(..)|ShareEdit::Looking(..)=>"Choose who gets access",ShareEdit::Review(..)=>"Review account",ShareEdit::Edit(..)=>"Change share permission"};
            let details=matches!(edit,ShareEdit::Details(..));
            c.text_fit(heading,Rect::new(16.0,12.0,if details{w-142.0}else{w-32.0},36.0),Font::new(20.0,600),look::T1,Align::Start);
            if details{button(c,f,SHARE_DETAILS_COPY,Rect::new(w-112.0,16.0,96.0,28.0),"Copy details",Kind::Quiet);}
            c.text_fit("Folder",Rect::new(16.0,56.0,w-32.0,24.0),look::BODY,look::T2,Align::Start);
            c.text_fit(&info.target.path,Rect::new(16.0,80.0,w-32.0,26.0),look::BODY,look::T1,Align::Start);
            match edit{
                ShareEdit::Create(field,access)=>{
                    c.text_fit("Share name",Rect::new(16.0,116.0,w-32.0,24.0),look::BODY,look::T2,Align::Start);
                    field::field(c,f,SHARE_NAME,Rect::new(16.0,143.0,w-32.0,34.0),field,"Share name");
                    c.text_fit(&shares::unc(&field.text),Rect::new(16.0,183.0,w-32.0,25.0),look::BODY,look::T1,Align::Start);
                    let bw=(w-40.0)/2.0;
                    button(c,f,SHARE_READ,Rect::new(16.0,216.0,bw,34.0),if *access==shares::Access::Read{"● Read"}else{"○ Read"},if *access==shares::Access::Read{Kind::Accent}else{Kind::Quiet});
                    button(c,f,SHARE_CHANGE,Rect::new(24.0+bw,216.0,bw,34.0),if *access==shares::Access::Change{"● Change"}else{"○ Change"},if *access==shares::Access::Change{Kind::Accent}else{Kind::Quiet});
                    c.text_fit(access.description(),Rect::new(16.0,255.0,w-32.0,24.0),look::BODY,look::T1,Align::Start);
                    let who=match &self.share_grantee{Some(a)=>format!("Account: {} · NTFS permissions still apply.",a.name),None=>"Current Windows account only. NTFS permissions still apply.".to_owned()};
                    c.text_fit(&who,Rect::new(16.0,284.0,w-32.0,23.0),Font::new(12.0,400),look::T2,Align::Start);
                    button(c,f,SHARE_PICK,Rect::new(16.0,h-46.0,150.0,30.0),"Choose account…",Kind::Quiet);
                    c.text_fit("No firewall or Windows service changes.",Rect::new(16.0,309.0,w-32.0,23.0),look::BODY,look::T2,Align::Start);
                    button(c,f,SHARE_CONFIRM,Rect::new(w-134.0,h-46.0,118.0,30.0),"Review share",Kind::Accent);
                }
                ShareEdit::CreateConfirm(name,access)=>{
                    c.text_fit(&shares::unc(name),Rect::new(16.0,116.0,w-32.0,30.0),Font::new(17.0,600),look::T1,Align::Start);
                    c.text_fit(&format!("{} · {}",access.label(),access.description()),Rect::new(16.0,151.0,w-32.0,26.0),look::BODY,look::T1,Align::Start);
                    let (who,sid)=match &self.share_grantee{
                        Some(a)=>(format!("Only the reviewed account {}:",a.name),a.sid.as_str()),
                        None=>("Only the reviewed current Windows account:".to_owned(),info.sid.as_str()),
                    };
                    c.text_fit(&who,Rect::new(16.0,181.0,w-32.0,23.0),look::BODY,look::T2,Align::Start);
                    for (i,line) in sid.as_bytes().chunks(48).take(4).enumerate(){
                        c.text_fit(std::str::from_utf8(line).unwrap_or("Unavailable"),Rect::new(16.0,205.0+i as f32*17.0,w-32.0,17.0),Font::new(12.0,400),look::T1,Align::Start);
                    }
                    c.text_fit(if *access==shares::Access::Change{"Change may allow file deletion over the network."}else{"Read does not grant write or delete access."},Rect::new(16.0,282.0,w-32.0,24.0),look::BODY,look::T1,Align::Start);
                    c.text_fit("NTFS permissions still apply; no NTFS ACL changes.",Rect::new(16.0,310.0,w-32.0,24.0),Font::new(12.0,400),look::T2,Align::Start);
                    button(c,f,SHARE_CONFIRM,Rect::new(w-134.0,h-46.0,118.0,30.0),"Create share",Kind::Accent);
                }
                ShareEdit::Details(share,page)=>{
                    c.text_fit(&shares::unc(&share.name),Rect::new(16.0,114.0,w-32.0,25.0),Font::new(15.0,600),look::T1,Align::Start);
                    c.text_fit(&format!("{} connections · {}",share.connections,share.acl_note()),Rect::new(16.0,140.0,w-32.0,25.0),Font::new(12.0,400),look::T2,Align::Start);
                    *page=(*page).min(share.pages()-1);
                    for (i,rule) in share.rules().iter().skip(*page*2).take(2).enumerate(){
                        let y=169.0+i as f32*82.0;
                        c.fill(Rect::new(12.0,y,w-24.0,77.0),6.0,look::CARD);
                        c.text_fit(&rule.caption(),Rect::new(20.0,y+4.0,w-40.0,21.0),Font::new(12.0,600),look::T1,Align::Start);
                        c.text_fit(&rule.mask_label(),Rect::new(20.0,y+26.0,w-40.0,17.0),Font::new(11.0,400),look::T2,Align::Start);
                        if let Some(sid)=&rule.sid{
                            for (n,line) in sid.as_bytes().chunks(48).take(2).enumerate(){
                                c.text_fit(std::str::from_utf8(line).unwrap_or("Unavailable"),Rect::new(20.0,y+43.0+n as f32*15.0,w-40.0,15.0),Font::new(11.0,400),look::T1,Align::Start);
                            }
                        }else{c.text_fit("Advanced principal · inspect only",Rect::new(20.0,y+43.0,w-40.0,20.0),Font::new(11.0,400),look::T2,Align::Start);}
                    }
                    c.text_fit("Share layer only; NTFS also applies. Copy for full SIDs.",Rect::new(16.0,336.0,w-32.0,20.0),Font::new(12.0,400),look::T2,Align::Start);
                    if share.pages()>1{
                        if *page>0{button(c,f,SHARE_DETAILS_PREV,Rect::new(16.0,h-46.0,38.0,30.0),"‹",Kind::Quiet);}
                        c.text_fit(&format!("{} / {}",*page+1,share.pages()),Rect::new(56.0,h-46.0,64.0,30.0),look::BODY,look::T2,Align::Center);
                        if *page+1<share.pages(){button(c,f,SHARE_DETAILS_NEXT,Rect::new(122.0,h-46.0,38.0,30.0),"›",Kind::Quiet);}
                    }
                    if let Some(old)=share.editable(&info.target,&info.sid){button(c,f,SHARE_DETAILS_EDIT,Rect::new(w-329.0,h-46.0,96.0,30.0),if old==shares::Access::Read{"To Change"}else{"To Read"},Kind::Quiet);}
                    if share.removable(&info.target,&info.sid){button(c,f,SHARE_DETAILS_REMOVE,Rect::new(w-225.0,h-46.0,112.0,30.0),"Remove share…",Kind::Quiet);}
                    button(c,f,SHARE_DETAILS_CLOSE,Rect::new(w-104.0,h-46.0,88.0,30.0),"Close",Kind::Accent);
                    return
                }
                ShareEdit::Pick(field,..)=>{
                    c.text_fit("Exact Windows user name",Rect::new(16.0,116.0,w-32.0,24.0),look::BODY,look::T2,Align::Start);
                    field::field(c,f,SHARE_ACCOUNT,Rect::new(16.0,143.0,w-32.0,34.0),field,r"PC\username or DOMAIN\username");
                    c.text_fit("A qualified name avoids choosing the wrong account.",Rect::new(16.0,191.0,w-32.0,23.0),Font::new(12.0,400),look::T2,Align::Start);
                    c.text_fit("Only a user account is accepted: no group, Everyone or Full Control.",Rect::new(16.0,216.0,w-32.0,23.0),Font::new(12.0,400),look::T2,Align::Start);
                    c.text_fit("Windows may look up names in connected domains.",Rect::new(16.0,241.0,w-32.0,23.0),Font::new(12.0,400),look::T2,Align::Start);
                    button(c,f,SHARE_CURRENT,Rect::new(16.0,h-46.0,170.0,30.0),"Use current account",Kind::Quiet);
                    button(c,f,SHARE_FIND,Rect::new(w-134.0,h-46.0,118.0,30.0),"Find account",Kind::Accent);
                }
                ShareEdit::Looking(query,..)=>{
                    c.text_fit("Looking up the account…",Rect::new(16.0,116.0,w-32.0,28.0),look::BODY,look::T1,Align::Start);
                    c.text_fit(query,Rect::new(16.0,150.0,w-32.0,26.0),look::BODY,look::T2,Align::Start);
                    c.text_fit("Nothing is changed during the lookup.",Rect::new(16.0,184.0,w-32.0,24.0),Font::new(12.0,400),look::T2,Align::Start);
                }
                ShareEdit::Review(account,..)=>{
                    c.text_fit(&account.name,Rect::new(16.0,116.0,w-32.0,30.0),Font::new(17.0,600),look::T1,Align::Start);
                    c.text_fit(account.kind,Rect::new(16.0,151.0,w-32.0,24.0),look::BODY,look::T1,Align::Start);
                    for (i,line) in account.sid.as_bytes().chunks(48).take(3).enumerate(){
                        c.text_fit(std::str::from_utf8(line).unwrap_or("Unavailable"),Rect::new(16.0,180.0+i as f32*17.0,w-32.0,17.0),Font::new(12.0,400),look::T1,Align::Start);
                    }
                    c.text_fit("Check the full SID. The name is resolved again before the share is created.",Rect::new(16.0,240.0,w-32.0,24.0),Font::new(12.0,400),look::T2,Align::Start);
                    button(c,f,SHARE_USE,Rect::new(w-134.0,h-46.0,118.0,30.0),"Use account",Kind::Accent);
                }
                ShareEdit::Edit(share,new)=>{
                    let old=share.managed_access(&info.target,&info.sid).unwrap_or(*new);
                    c.text_fit(&shares::unc(&share.name),Rect::new(16.0,116.0,w-32.0,30.0),Font::new(17.0,600),look::T1,Align::Start);
                    c.text_fit(&format!("From: {} · {}",old.label(),old.description()),Rect::new(16.0,151.0,w-32.0,24.0),look::BODY,look::T2,Align::Start);
                    c.text_fit(&format!("To: {} · {}",new.label(),new.description()),Rect::new(16.0,177.0,w-32.0,24.0),look::BODY,look::T1,Align::Start);
                    c.text_fit("Only this reviewed account:",Rect::new(16.0,207.0,w-32.0,22.0),look::BODY,look::T2,Align::Start);
                    for (i,line) in share.grantee_sid().unwrap_or("Unavailable").as_bytes().chunks(48).take(3).enumerate(){
                        c.text_fit(std::str::from_utf8(line).unwrap_or("Unavailable"),Rect::new(16.0,230.0+i as f32*17.0,w-32.0,17.0),Font::new(12.0,400),look::T1,Align::Start);
                    }
                    c.text_fit(if *new==shares::Access::Change{"Change may allow file deletion over the network."}else{"Read does not grant write or delete access."},Rect::new(16.0,286.0,w-32.0,24.0),look::BODY,look::T1,Align::Start);
                    c.text_fit("Idle shares only; connections are rechecked. NTFS is unchanged.",Rect::new(16.0,312.0,w-32.0,22.0),Font::new(12.0,400),look::T2,Align::Start);
                    button(c,f,SHARE_CONFIRM,Rect::new(w-134.0,h-46.0,118.0,30.0),"Apply change",Kind::Accent);
                }
                ShareEdit::Remove(share)=>{
                    c.text_fit(&shares::unc(&share.name),Rect::new(16.0,130.0,w-32.0,34.0),Font::new(17.0,600),look::T1,Align::Start);
                    c.text_fit("Remove network access via this share.",Rect::new(16.0,178.0,w-32.0,26.0),look::BODY,look::T1,Align::Start);
                    c.text_fit("The folder and its files will not be deleted.",Rect::new(16.0,211.0,w-32.0,26.0),look::BODY,look::T2,Align::Start);
                    c.text_fit("Active connections are rechecked before removal.",Rect::new(16.0,244.0,w-32.0,26.0),look::BODY,look::T2,Align::Start);
                    c.text_fit("A connection could still arrive during removal.",Rect::new(16.0,277.0,w-32.0,26.0),look::BODY,look::T2,Align::Start);
                    button(c,f,SHARE_CONFIRM,Rect::new(w-134.0,h-46.0,118.0,30.0),"Remove share",Kind::Accent);
                }
            }
            button(c,f,SHARE_CANCEL,Rect::new(w-238.0,h-46.0,96.0,30.0),"Cancel",Kind::Quiet);
            return
        }
        // Read the selected item type before borrowing the account input mutably.
        let owner_folder=self.folder();
        if let Some(AclState::Sid(sid))=&mut self.acl_edit{
            c.text_fit(if self.acl_owner_mode{if owner_folder{"Choose a new folder owner"}else{"Choose a new file owner"}}else if self.acl_deny_mode{"Choose the user to restrict"}else if self.acl_effective_mode{"Choose the user to evaluate"}else{"Choose who gets access"},Rect::new(16.0,10.0,w-32.0,36.0),Font::new(20.0,600),look::T1,Align::Start);
            c.text_fit(&label(&self.path),Rect::new(16.0,54.0,w-32.0,26.0),look::BODY,look::T1,Align::Start);
            c.text_fit(if self.acl_deny_mode||self.acl_effective_mode{"Exact Windows user name"}else if self.acl_owner_mode{"Windows account or group"}else{"Windows account, group, or exact SID"},Rect::new(16.0,106.0,w-32.0,24.0),look::BODY,look::T2,Align::Start);
            field::field(c,f,ACL_SID,Rect::new(16.0,133.0,w-32.0,34.0),sid,if self.acl_deny_mode||self.acl_effective_mode{r"PC\username or DOMAIN\username"}else if self.acl_owner_mode{r"PC\username or DOMAIN\group"}else{r"PC\username, DOMAIN\group, or S-1-…"});
            c.text_fit("A qualified name avoids choosing the wrong account.",Rect::new(16.0,181.0,w-32.0,24.0),Font::new(12.0,400),look::T2,Align::Start);
            c.text_fit("Windows may look up names in connected domains.",Rect::new(16.0,207.0,w-32.0,24.0),Font::new(12.0,400),look::T2,Align::Start);
            if !self.acl_deny_mode&&!self.acl_effective_mode{button(c,f,ACL_CURRENT,Rect::new(16.0,249.0,192.0,32.0),"Current WinRust account",Kind::Quiet);}
            c.text_fit(if self.acl_effective_mode{"Windows must obtain this user's group context."}else if self.acl_deny_mode{"New or stronger Deny rules are for another verified user."}else if self.acl_owner_mode{"Windows decides whether you may assign this owner."}else{"Manual SID entry does not verify an account name."},Rect::new(16.0,293.0,w-32.0,24.0),Font::new(12.0,400),look::T2,Align::Start);
            button(c,f,ACL_CANCEL,Rect::new(w-224.0,h-46.0,96.0,30.0),"Cancel",Kind::Quiet);
            let search=if !self.acl_owner_mode&&!self.acl_deny_mode&&!self.acl_effective_mode&&sid.text.trim().starts_with("S-"){"Review SID"}else{"Find account"};
            button(c,f,ACL_REVIEW_ADD,Rect::new(w-120.0,h-46.0,104.0,30.0),search,Kind::Accent);
            return
        }
        if let Some(AclState::Looking(query))=&self.acl_edit{
            c.text_fit("Finding Windows account…",Rect::new(16.0,14.0,w-32.0,36.0),Font::new(20.0,600),look::T1,Align::Start);
            c.text_fit(query,Rect::new(16.0,67.0,w-32.0,28.0),look::BODY,look::T1,Align::Start);
            c.text_fit("Waiting for Windows to resolve the account.",Rect::new(16.0,103.0,w-32.0,28.0),look::BODY,look::T2,Align::Start);
            c.text_fit("No permission changes have been made.",Rect::new(16.0,140.0,w-32.0,28.0),look::BODY,look::T2,Align::Start);
            button(c,f,ACL_CANCEL,Rect::new(w-112.0,h-46.0,96.0,30.0),"Cancel",Kind::Quiet);
            return
        }
        if let Some(AclState::Account(account))=&self.acl_edit{
            c.text_fit("Confirm the account",Rect::new(16.0,10.0,w-32.0,36.0),Font::new(20.0,600),look::T1,Align::Start);
            c.text_fit(&label(&self.path),Rect::new(16.0,54.0,w-32.0,26.0),look::BODY,look::T1,Align::Start);
            c.text_fit(account.kind,Rect::new(16.0,86.0,w-32.0,22.0),look::BODY,look::T2,Align::Start);
            // Short conservative chunks avoid hiding a qualified Unicode account
            // name behind ellipsis at the minimum dialog width.
            let chars:Vec<char>=account.name.chars().collect();
            for (i,part) in chars.chunks(26).enumerate(){
                let line:String=part.iter().collect();
                c.text_fit(&line,Rect::new(16.0,110.0+i as f32*21.0,w-32.0,21.0),Font::new(13.0,500),look::T1,Align::Start);
            }
            c.text_fit("Exact security ID (SID)",Rect::new(16.0,202.0,w-32.0,22.0),look::BODY,look::T2,Align::Start);
            for (i,line) in account.sid.as_bytes().chunks(48).enumerate(){
                c.text_fit(std::str::from_utf8(line).unwrap_or("Unsupported SID"),Rect::new(16.0,226.0+i as f32*20.0,w-32.0,20.0),Font::new(12.0,400),look::T1,Align::Start);
            }
            c.text_fit(if account.kind=="Process token user"{"This may differ from your signed-in account after elevation."}else if self.acl_owner_mode{"Verify this identity before reviewing the owner change."}else if self.acl_deny_mode{"Verify this identity before choosing denied rights."}else if self.acl_effective_mode{"Verify this identity before evaluating its group context."}else{"Verify this identity before choosing its allowed rights."},Rect::new(16.0,281.0,w-32.0,24.0),Font::new(12.0,400),look::T2,Align::Start);
            button(c,f,ACL_CANCEL,Rect::new(w-238.0,h-46.0,96.0,30.0),"Cancel",Kind::Quiet);
            if (!self.acl_deny_mode||acl::deny_account_candidate(account))&&(!self.acl_effective_mode||acl::effective_account_candidate(account)){
                button(c,f,ACL_USE_ACCOUNT,Rect::new(w-134.0,h-46.0,118.0,30.0),if self.acl_effective_mode{"Check access"}else if self.acl_owner_mode{"Review change"}else{"Choose rights"},Kind::Accent);
            }else{
                c.text_fit(if self.acl_effective_mode{"Choose a user; a group alone has no user access context."}else{"Only ordinary user accounts are supported for new Deny rules."},Rect::new(16.0,309.0,w-32.0,25.0),Font::new(12.0,400),look::T2,Align::Start);
            }
            return
        }
        if matches!(&self.acl_edit,Some(AclState::EffectiveChoice)){
            c.text_fit("Check effective access",Rect::new(16.0,10.0,w-32.0,36.0),Font::new(20.0,600),look::T1,Align::Start);
            c.text_fit(&label(&self.path),Rect::new(16.0,54.0,w-32.0,26.0),look::BODY,look::T1,Align::Start);
            c.fill(Rect::new(12.0,91.0,w-24.0,100.0),8.0,look::CARD);
            c.text_fit("Use the current process token and its actual groups.",Rect::new(20.0,100.0,w-40.0,23.0),look::BODY,look::T2,Align::Start);
            button(c,f,ACL_EFFECTIVE_CURRENT,Rect::new(20.0,138.0,w-40.0,35.0),"Current WinRust account",Kind::Accent);
            c.fill(Rect::new(12.0,204.0,w-24.0,124.0),8.0,look::CARD);
            c.text_fit("Estimate access for a local or domain Windows user.",Rect::new(20.0,212.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);
            c.text_fit("Requires an available Windows account group context.",Rect::new(20.0,240.0,w-40.0,23.0),Font::new(12.0,400),look::T2,Align::Start);
            button(c,f,ACL_EFFECTIVE_USER,Rect::new(20.0,274.0,w-40.0,35.0),"Another Windows user…",Kind::Quiet);
            c.text_fit("Read-only check. Permissions are not changed.",Rect::new(16.0,342.0,w-32.0,26.0),look::BODY,look::T2,Align::Start);
            button(c,f,ACL_CANCEL,Rect::new(w-112.0,h-46.0,96.0,30.0),"Cancel",Kind::Quiet);
            return
        }
        if matches!(&self.acl_edit,Some(AclState::PropagationLoading)){
            c.text_fit("Checking existing children…",Rect::new(16.0,10.0,w-32.0,36.0),Font::new(20.0,600),look::T1,Align::Start);
            c.text_fit(&label(&self.path),Rect::new(16.0,53.0,w-32.0,26.0),look::BODY,look::T1,Align::Start);
            c.text_fit("Reviewing up to 256 existing files and folders.",Rect::new(16.0,105.0,w-32.0,28.0),look::BODY,look::T2,Align::Start);
            c.text_fit("No permissions or file contents are changed.",Rect::new(16.0,140.0,w-32.0,28.0),look::BODY,look::T2,Align::Start);
            button(c,f,ACL_CANCEL,Rect::new(w-112.0,h-46.0,96.0,30.0),"Cancel",Kind::Quiet);
            return
        }
        if let Some(AclState::PropagationError(error))=&self.acl_edit{
            c.text_fit("Child preview unavailable",Rect::new(16.0,10.0,w-32.0,36.0),Font::new(20.0,600),look::T1,Align::Start);
            let mut lines=Vec::new();let mut line=String::new();
            for word in error.split_whitespace(){
                if !line.is_empty()&&line.chars().count()+word.chars().count()+1>48{lines.push(std::mem::take(&mut line));}
                if !line.is_empty(){line.push(' ');}line.push_str(word);
            }
            if !line.is_empty(){lines.push(line)}
            for (i,line) in lines.iter().take(8).enumerate(){
                c.text_fit(line,Rect::new(16.0,78.0+i as f32*24.0,w-32.0,24.0),look::BODY,look::T1,Align::Start);
            }
            c.text_fit("Nothing was changed. Refresh and retry if appropriate.",Rect::new(16.0,318.0,w-32.0,24.0),Font::new(12.0,400),look::T2,Align::Start);
            button(c,f,ACL_CANCEL,Rect::new(w-112.0,h-46.0,96.0,30.0),"Close",Kind::Accent);
            return
        }
        if let Some(AclState::Propagation{report,page})=&self.acl_edit{
            c.text_fit("Preview existing children",Rect::new(16.0,10.0,w-32.0,34.0),Font::new(20.0,600),look::T1,Align::Start);
            c.text_fit(&report.summary(),Rect::new(16.0,46.0,w-32.0,24.0),Font::new(12.0,500),look::T1,Align::Start);
            c.text_fit(&format!("{} · {} · 0x{:08X}",if report.rule.is_deny(){"Deny"}else{"Allow"},report.scope(),report.rule.mask),Rect::new(16.0,72.0,w-32.0,21.0),Font::new(12.0,400),look::T2,Align::Start);
            for (i,line) in report.rule.sid.as_bytes().chunks(48).take(2).enumerate(){
                c.text_fit(std::str::from_utf8(line).unwrap_or("Unsupported SID"),Rect::new(16.0,94.0+i as f32*17.0,w-32.0,17.0),Font::new(12.0,400),look::T2,Align::Start);
            }
            if report.rows.is_empty(){
                c.text_fit("No existing children found.",Rect::new(16.0,162.0,w-32.0,32.0),look::BODY,look::T2,Align::Center);
            }
            for (i,row) in report.rows.iter().skip(*page*3).take(3).enumerate(){
                let y=132.0+i as f32*55.0;
                c.fill(Rect::new(12.0,y,w-24.0,50.0),8.0,look::CARD);
                c.text_fit(&row.path,Rect::new(20.0,y+3.0,w-40.0,22.0),look::BODY,look::T1,Align::Start);
                c.text_fit(&format!("{}{}",row.status.label(),row.flags.map_or_else(String::new,|f|format!("  ·  0x{f:02X}"))),Rect::new(20.0,y+25.0,w-40.0,20.0),Font::new(12.0,400),look::T2,Align::Start);
            }
            if *page>0{button(c,f,ACL_PROPAGATION_PREV,Rect::new(12.0,302.0,78.0,26.0),"Previous",Kind::Quiet);}
            if *page+1<report.pages(){button(c,f,ACL_PROPAGATION_NEXT,Rect::new(w-90.0,302.0,78.0,26.0),"Next",Kind::Quiet);}
            c.text_fit(&format!("{} / {}",*page+1,report.pages()),Rect::new(96.0,302.0,w-192.0,26.0),look::BODY,look::T2,Align::Center);
            c.text_fit(if report.partial{"Partial preview: blocked branches or scan limit."}else{"Point-in-time review. Matching rules may have other origins."},Rect::new(16.0,333.0,w-32.0,24.0),Font::new(12.0,400),look::T2,Align::Start);
            c.text_fit(report.apply_note(),Rect::new(16.0,357.0,w-32.0,22.0),Font::new(11.0,400),look::T2,Align::Start);
            button(c,f,ACL_PROPAGATION_COPY,Rect::new(16.0,h-46.0,108.0,30.0),"Copy report",Kind::Quiet);
            if report.apply_count()>0{button(c,f,ACL_PROPAGATION_REVIEW,Rect::new((w-128.0)/2.0,h-46.0,128.0,30.0),"Review apply…",Kind::Accent);}
            button(c,f,ACL_CANCEL,Rect::new(w-112.0,h-46.0,96.0,30.0),"Close",Kind::Quiet);
            return
        }
        if let Some(AclState::PropagationConfirm{report,..})=&self.acl_edit{
            let deny=report.rule.is_deny();
            c.text_fit(if deny{"Apply Deny to existing children?"}else{"Apply Allow to existing children?"},Rect::new(16.0,10.0,w-32.0,36.0),Font::new(20.0,600),look::T1,Align::Start);
            c.text_fit(&label(&self.path),Rect::new(16.0,48.0,w-32.0,24.0),look::BODY,look::T1,Align::Start);
            if let Some(account)=&report.deny_account{
                c.text_fit(&format!("Verified user: {}",account.name),Rect::new(16.0,71.0,w-32.0,22.0),Font::new(12.0,500),look::T1,Align::Start);
            }
            c.text_fit(&format!("{} missing rules · {}",report.apply_count(),report.scope()),Rect::new(16.0,94.0,w-32.0,24.0),look::BODY,look::T1,Align::Start);
            c.text_fit(&format!("{} mask 0x{:08X}",if deny{"Deny"}else{"Allow"},report.rule.mask),Rect::new(16.0,117.0,w-32.0,20.0),Font::new(12.0,400),look::T2,Align::Start);
            for (i,line) in report.rule.sid.as_bytes().chunks(48).take(2).enumerate(){
                c.text_fit(std::str::from_utf8(line).unwrap_or("Unsupported SID"),Rect::new(16.0,137.0+i as f32*20.0,w-32.0,20.0),Font::new(12.0,400),look::T2,Align::Start);
            }
            c.fill(Rect::new(12.0,184.0,w-24.0,118.0),8.0,look::CARD);
            let lines=if deny{["This can remove the selected user's access.","Only the reviewed missing Deny will be added.","Operator access is checked; S4U is an estimate.","Blocked or changed permissions stop the operation."]}
                else{["This can grant access to existing files and folders.","Only the reviewed missing Allow will be added.","The original folder and unrelated rules stay unchanged.","Changed or blocked permissions stop the operation."]};
            for (i,line) in lines.iter().enumerate(){
                c.text_fit(line,Rect::new(20.0,190.0+i as f32*25.0,w-40.0,24.0),Font::new(12.0,400),look::T1,Align::Start);
            }
            c.text_fit("Windows does not provide an atomic tree ACL write.",Rect::new(16.0,316.0,w-32.0,24.0),Font::new(12.0,400),look::T2,Align::Start);
            c.text_fit("Partial changes may remain if stopped; no automatic undo.",Rect::new(16.0,340.0,w-32.0,24.0),Font::new(12.0,400),look::T2,Align::Start);
            button(c,f,ACL_PROPAGATION_BACK,Rect::new(16.0,h-46.0,96.0,30.0),"Back",Kind::Quiet);
            button(c,f,ACL_PROPAGATION_CONFIRM,Rect::new(w-156.0,h-46.0,140.0,30.0),if deny{"Apply Deny"}else{"Apply Allow"},Kind::Accent);
            return
        }
        if let Some(AclState::PropagationApplying{total,deny})=&self.acl_edit{
            let (cancelled,done)=self.propagation_apply_lookup.as_ref().map_or((false,0),|(c,n,_)|(c.load(std::sync::atomic::Ordering::Relaxed),n.load(std::sync::atomic::Ordering::Relaxed)));
            c.text_fit(if cancelled{"Stopping after current item…"}else if *deny{"Applying reviewed Deny…"}else{"Applying reviewed Allow…"},Rect::new(16.0,10.0,w-32.0,36.0),Font::new(20.0,600),look::T1,Align::Start);
            c.text_fit(&format!("{done} / {total} writes verified"),Rect::new(16.0,70.0,w-32.0,28.0),look::BODY,look::T1,Align::Start);
            c.fill(Rect::new(16.0,106.0,w-32.0,8.0),4.0,look::CARD);
            if done>0{c.fill(Rect::new(16.0,106.0,(w-32.0)*done as f32/(*total).max(1) as f32,8.0),4.0,look::T1);}
            c.text_fit(if done==0{"Rechecking tree, permissions and write access."}else if done==*total{"Rechecking the completed tree."}else{"Verifying each changed descriptor."},Rect::new(16.0,140.0,w-32.0,28.0),look::BODY,look::T2,Align::Start);
            c.text_fit("Please keep this dialog open to see the final report.",Rect::new(16.0,180.0,w-32.0,28.0),Font::new(12.0,400),look::T2,Align::Start);
            if !cancelled{button(c,f,ACL_CANCEL,Rect::new(w-132.0,h-46.0,116.0,30.0),"Stop safely",Kind::Quiet);}
            return
        }
        if let Some(AclState::PropagationResult(result))=&self.acl_edit{
            let (title,summary,detail)=match result{
                Ok(outcome)=>(if outcome.failure.is_some(){"Apply stopped or incomplete"}else if outcome.deny{"Deny permissions applied"}else{"Allow permissions applied"},
                    format!("{} / {} writes verified",outcome.verified.len(),outcome.total),
                    outcome.failure.clone().unwrap_or_else(||"Final tree recheck passed.".into())),
                Err(error)=>("Apply not started","No writes attempted".into(),error.clone()),
            };
            c.text_fit(title,Rect::new(16.0,10.0,w-32.0,36.0),Font::new(20.0,600),look::T1,Align::Start);
            c.text_fit(&summary,Rect::new(16.0,58.0,w-32.0,28.0),look::BODY,look::T1,Align::Start);
            let mut lines=Vec::new();let mut line=String::new();
            for word in detail.split_whitespace(){if !line.is_empty()&&line.chars().count()+word.chars().count()+1>48{lines.push(std::mem::take(&mut line));}if !line.is_empty(){line.push(' ');}line.push_str(word);}
            if !line.is_empty(){lines.push(line);}
            for (i,line) in lines.iter().take(7).enumerate(){c.text_fit(line,Rect::new(16.0,100.0+i as f32*24.0,w-32.0,24.0),look::BODY,look::T2,Align::Start);}
            if result.as_ref().is_ok_and(|r|r.uncertain.is_some()){
                c.text_fit("A write result is uncertain; see the copied report.",Rect::new(16.0,280.0,w-32.0,26.0),look::BODY,look::T1,Align::Start);
            }
            c.text_fit("Refresh permissions before retrying. No automatic rollback.",Rect::new(16.0,330.0,w-32.0,26.0),Font::new(12.0,400),look::T2,Align::Start);
            button(c,f,ACL_PROPAGATION_COPY,Rect::new(16.0,h-46.0,118.0,30.0),"Copy result",Kind::Quiet);
            button(c,f,ACL_CANCEL,Rect::new(w-112.0,h-46.0,96.0,30.0),"Close",Kind::Accent);
            return
        }
        if matches!(&self.acl_edit,Some(AclState::EffectiveLoading)){
            c.text_fit("Checking effective access…",Rect::new(16.0,10.0,w-32.0,36.0),Font::new(20.0,600),look::T1,Align::Start);
            c.text_fit(&label(&self.path),Rect::new(16.0,53.0,w-32.0,26.0),look::BODY,look::T1,Align::Start);
            c.text_fit(if self.acl_effective_mode{"Windows is obtaining the user's authorization context."}else{"Windows is evaluating the current WinRust process token."},Rect::new(16.0,103.0,w-32.0,28.0),look::BODY,look::T2,Align::Start);
            c.text_fit("No permissions or file contents are changed.",Rect::new(16.0,140.0,w-32.0,28.0),look::BODY,look::T2,Align::Start);
            button(c,f,ACL_CANCEL,Rect::new(w-112.0,h-46.0,96.0,30.0),"Cancel",Kind::Quiet);
            return
        }
        if let Some(AclState::EffectiveError(error))=&self.acl_edit{
            c.text_fit("Effective access unavailable",Rect::new(16.0,10.0,w-32.0,36.0),Font::new(20.0,600),look::T1,Align::Start);
            c.text_fit(&label(&self.path),Rect::new(16.0,53.0,w-32.0,26.0),look::BODY,look::T1,Align::Start);
            // Word wrapping without hiding an OS error behind ellipsis.
            let mut lines=Vec::new();let mut line=String::new();
            for word in error.split_whitespace(){
                if line.chars().count()+word.chars().count()+1>48&&!line.is_empty(){lines.push(std::mem::take(&mut line));}
                if !line.is_empty(){line.push(' ');}line.push_str(word);
            }
            if !line.is_empty(){lines.push(line)}
            for (i,line) in lines.iter().take(8).enumerate(){
                c.text_fit(line,Rect::new(16.0,108.0+i as f32*24.0,w-32.0,24.0),look::BODY,look::T1,Align::Start);
            }
            c.text_fit("An unavailable result is not an access denial.",Rect::new(16.0,318.0,w-32.0,24.0),Font::new(12.0,400),look::T2,Align::Start);
            button(c,f,ACL_CANCEL,Rect::new(w-112.0,h-46.0,96.0,30.0),"Close",Kind::Accent);
            return
        }
        if let Some(AclState::Effective{report,page})=&self.acl_edit{
            c.text_fit(if report.named_user.is_some(){"Effective access · User estimate"}else{"Effective access · ACL review"},Rect::new(16.0,10.0,w-32.0,34.0),Font::new(20.0,600),look::T1,Align::Start);
            c.text_fit(&label(&self.path),Rect::new(16.0,46.0,w-32.0,24.0),look::BODY,look::T1,Align::Start);
            let account=report.named_user.as_ref().map_or_else(||"Current WinRust process token".to_owned(),|name|format!("S4U: {name}"));
            c.text_fit(&account,Rect::new(16.0,72.0,w-32.0,21.0),look::BODY,look::T2,Align::Start);
            for (i,line) in report.sid.as_bytes().chunks(48).enumerate(){
                c.text_fit(std::str::from_utf8(line).unwrap_or("Unsupported SID"),Rect::new(16.0,94.0+i as f32*17.0,w-32.0,17.0),Font::new(12.0,400),look::T2,Align::Start);
            }
            c.fill(Rect::new(12.0,132.0,w-24.0,164.0),8.0,look::CARD);
            for (i,right) in report.rights.iter().skip(*page*7).take(7).enumerate(){
                let y=136.0+i as f32*22.0;
                c.text_fit(right.label,Rect::new(20.0,y,w-194.0,22.0),look::BODY,look::T1,Align::Start);
                c.text_fit(right.status(),Rect::new(w-174.0,y,154.0,22.0),Font::new(12.0,500),if right.granted{look::T1}else{look::T2},Align::End);
            }
            if *page>0{button(c,f,ACL_EFFECTIVE_PREV,Rect::new(12.0,302.0,78.0,26.0),"Previous",Kind::Quiet);}
            if *page+1<report.pages(){button(c,f,ACL_EFFECTIVE_NEXT,Rect::new(w-90.0,302.0,78.0,26.0),"Next",Kind::Quiet);}
            c.text_fit(&format!("{} / {}",*page+1,report.pages()),Rect::new(96.0,302.0,w-192.0,26.0),look::BODY,look::T2,Align::Center);
            c.text_fit(if report.null_dacl{"Null/absent DACL: no discretionary restriction."}else if report.named_user.is_some(){"S4U estimate, not the user's actual logon token."}else{"ACL result only; not an actual file-open test."},Rect::new(16.0,335.0,w-32.0,22.0),Font::new(12.0,400),look::T2,Align::Start);
            c.text_fit("Excludes integrity, policy, shares, path, encryption and locks.",Rect::new(16.0,357.0,w-32.0,22.0),Font::new(11.0,400),look::T2,Align::Start);
            button(c,f,ACL_EFFECTIVE_COPY,Rect::new(16.0,h-46.0,118.0,30.0),"Copy result",Kind::Quiet);
            button(c,f,ACL_CANCEL,Rect::new(w-112.0,h-46.0,96.0,30.0),"Close",Kind::Accent);
            return
        }
        if let Some(AclState::DenyScope(edit))=&self.acl_edit{
            c.text_fit("Choose Deny scope",Rect::new(16.0,10.0,w-32.0,36.0),Font::new(20.0,600),look::T1,Align::Start);
            c.text_fit(&label(&self.path),Rect::new(16.0,49.0,w-32.0,26.0),look::BODY,look::T1,Align::Start);
            for (i,(flags,name)) in acl::folder_scope_options(edit.scope_immediate).iter().enumerate(){
                let rect=Rect::new(12.0,82.0+i as f32*32.0,w-24.0,29.0);
                let selected=edit.selected_scope()==*flags;
                if edit.scope_available(*flags){
                    button(c,f,ACL_SCOPE_CHOICE+i as Id,rect,&format!("{} {name}",if selected{"●"}else{"○"}),if selected{Kind::Accent}else{Kind::Quiet});
                }else{
                    c.text_fit(&format!("Unavailable · {name}"),rect,look::BODY,look::T2,Align::Center);
                }
            }
            button(c,f,ACL_SCOPE_DEPTH,Rect::new(12.0,310.0,w-24.0,28.0),if edit.scope_immediate{"Show all descendant scopes ↔"}else{"Show direct-child-only scopes ↔"},Kind::Quiet);
            c.text_fit(if edit.scope_immediate{"Direct-child scope stops after one level. Choose an option."}else{"Existing child ACLs stay; Deny may block access."},Rect::new(16.0,341.0,w-32.0,23.0),Font::new(12.0,400),look::T2,Align::Start);
            button(c,f,ACL_CANCEL,Rect::new(w-238.0,h-46.0,96.0,30.0),"Cancel",Kind::Quiet);
            button(c,f,ACL_SCOPE_BACK,Rect::new(w-134.0,h-46.0,118.0,30.0),"Back",Kind::Quiet);
            return
        }
        if let Some(AclState::DenyReview(edit))=&self.acl_edit{
            c.text_fit(if edit.can_strengthen(){"Choose the rights to deny"}else{"Reduce denied rights"},Rect::new(16.0,10.0,w-32.0,36.0),Font::new(20.0,600),look::T1,Align::Start);
            let preview=edit.preview_rule().is_some();
            c.text_fit(&label(&self.path),Rect::new(16.0,49.0,if preview{w-168.0}else{w-32.0},26.0),look::BODY,look::T1,Align::Start);
            if preview{button(c,f,ACL_PROPAGATION_PREVIEW,Rect::new(w-148.0,49.0,132.0,26.0),"Preview children…",Kind::Quiet);}
            for (i,line) in edit.ace().sid.as_bytes().chunks(48).enumerate(){
                c.text_fit(std::str::from_utf8(line).unwrap_or("Unsupported SID"),Rect::new(16.0,76.0+i as f32*17.0,w-32.0,17.0),Font::new(12.0,400),look::T2,Align::Start);
            }
            c.fill(Rect::new(12.0,113.0,w-24.0,168.0),8.0,look::CARD);
            let bw=(w-40.0)/2.0;
            let rights:&[(u32,&str)]=if edit.advanced{edit.extra_rights()}else{edit.rights()};
            let start=if edit.advanced{ACL_EXTRA_RIGHT}else{ACL_RIGHT};
            for (i,(mask,label)) in rights.iter().enumerate(){
                let x=16.0+(i%2)as f32*(bw+8.0);let y=119.0+(i/2)as f32*39.0;
                let mark=if edit.wanted&*mask!=0{"☑"}else{"☐"};
                let caption=format!("{mark} {label}");
                let rect=Rect::new(x,y,bw,35.0);
                if edit.can_toggle(*mask){button(c,f,start+i as Id,rect,&caption,Kind::Quiet);}
                else{c.text_fit(&caption,rect,look::BODY,look::T2,Align::Center);}
            }
            if edit.advanced{
                c.text_fit("Delete: deny removing this item.",Rect::new(20.0,165.0,w-40.0,24.0),Font::new(12.0,400),look::T2,Align::Start);
                if edit.folder(){c.text_fit("Delete children requires a scope without files.",Rect::new(20.0,191.0,w-40.0,24.0),Font::new(12.0,400),look::T2,Align::Start);}
                c.text_fit("Read permissions, synchronize and ownership are not editable.",Rect::new(20.0,237.0,w-40.0,25.0),Font::new(12.0,400),look::T2,Align::Start);
            }
            c.text_fit(&format!("Mask: 0x{:08X} → 0x{:08X}",edit.ace().mask,edit.wanted),Rect::new(16.0,287.0,w-160.0,26.0),Font::new(12.0,400),look::T1,Align::Start);
            button(c,f,ACL_ADVANCED,Rect::new(w-142.0,287.0,126.0,26.0),if edit.advanced{"Basic rights"}else{"Advanced rights"},Kind::Quiet);
            if edit.folder(){
                if edit.can_choose_scope(){
                    button(c,f,ACL_SCOPE_OPEN,Rect::new(12.0,317.0,w-24.0,28.0),&format!("Applies to: {}  ›",edit.scope_label()),Kind::Quiet);
                }else{
                    c.text_fit(&format!("Applies to: {}",edit.scope_label()),Rect::new(16.0,318.0,w-32.0,26.0),look::BODY,look::T1,Align::Start);
                }
                c.text_fit(if edit.can_strengthen(){"Deny may block access to this folder and its paths."}else{"To change scope or add rights, choose verified user via Deny…"},Rect::new(16.0,346.0,w-32.0,23.0),Font::new(12.0,400),look::T2,Align::Start);
            }else{
                c.text_fit(if edit.can_strengthen(){"Deny can override a group Allow and block file access."}else{"To add denied rights, choose the verified user via Deny…"},Rect::new(16.0,319.0,w-32.0,23.0),Font::new(12.0,400),look::T2,Align::Start);
                c.text_fit("Scope: this file only. Effective access is not calculated.",Rect::new(16.0,345.0,w-32.0,23.0),Font::new(12.0,400),look::T2,Align::Start);
            }
            if edit.can_remove(){button(c,f,ACL_DENY_REMOVE,Rect::new(16.0,h-46.0,112.0,30.0),"Remove rule…",Kind::Quiet);}
            button(c,f,ACL_CANCEL,Rect::new(w-238.0,h-46.0,96.0,30.0),"Cancel",Kind::Quiet);
            if edit.can_review(){button(c,f,ACL_DENY_REVIEW,Rect::new(w-134.0,h-46.0,118.0,30.0),"Review change",Kind::Accent);}
            return
        }
        if let Some(AclState::DenyConfirm(edit))=&self.acl_edit{
            c.text_fit(if edit.removing(){"Confirm Deny removal"}else if edit.adding(){"Confirm new Deny rule"}else{"Confirm Deny change"},Rect::new(16.0,10.0,w-32.0,36.0),Font::new(20.0,600),look::T1,Align::Start);
            c.text_fit(&label(&self.path),Rect::new(16.0,49.0,w-32.0,26.0),look::BODY,look::T1,Align::Start);
            for (i,line) in edit.ace().sid.as_bytes().chunks(48).enumerate(){
                c.text_fit(std::str::from_utf8(line).unwrap_or("Unsupported SID"),Rect::new(16.0,76.0+i as f32*17.0,w-32.0,17.0),Font::new(12.0,400),look::T2,Align::Start);
            }
            let folder=edit.folder();
            if folder{
                c.text_fit(&format!("Previous: {}",if edit.adding(){"No rule"}else{edit.original_scope_label()}),Rect::new(16.0,109.0,w-32.0,20.0),look::BODY,look::T2,Align::Start);
                c.text_fit(&format!("New: {}",if edit.removing(){"Remove rule"}else{edit.scope_label()}),Rect::new(16.0,130.0,w-32.0,20.0),look::BODY,look::T1,Align::Start);
            }
            c.text_fit(&format!("Denied: 0x{:08X} → 0x{:08X}",edit.ace().mask,edit.wanted),Rect::new(16.0,if folder{150.0}else{112.0},w-32.0,25.0),look::BODY,look::T1,Align::Start);
            let mut i=0;
            let bw=(w-40.0)/2.0;
            for &(bit,label) in edit.rights().iter().chain(edit.extra_rights()){
                let old=edit.ace().mask&bit!=0;let new=edit.wanted&bit!=0;
                if old!=new{
                    let x=16.0+(i%2)as f32*(bw+8.0);let y=177.0+(i/2)as f32*22.0;
                    c.text_fit(&format!("{} {label}",if new{"+ Deny"}else{"− Deny"}),Rect::new(x,y,bw,20.0),Font::new(12.0,400),look::T1,Align::Start);i+=1;
                }
            }
            c.text_fit("Adding Deny may block access; removing Deny may grant it.",Rect::new(16.0,321.0,w-32.0,20.0),Font::new(12.0,400),look::T2,Align::Start);
            if folder{
                c.text_fit("Child ACLs stay; access via this folder may change.",Rect::new(16.0,342.0,w-32.0,20.0),Font::new(12.0,400),look::T2,Align::Start);
                c.text_fit("New children may inherit changed Deny rules.",Rect::new(16.0,362.0,w-32.0,20.0),Font::new(12.0,400),look::T2,Align::Start);
            }else{
                c.text_fit("Only the reviewed explicit entry changes. No elevation.",Rect::new(16.0,346.0,w-32.0,23.0),Font::new(12.0,400),look::T2,Align::Start);
            }
            button(c,f,ACL_CANCEL,Rect::new(w-238.0,h-46.0,96.0,30.0),"Cancel",Kind::Quiet);
            button(c,f,ACL_DENY_CONFIRM,Rect::new(w-134.0,h-46.0,118.0,30.0),"Confirm change",Kind::Accent);
            return
        }
        if let Some(AclState::EnableInheritance(edit))=&self.acl_edit{
            c.text_fit("Enable permission inheritance",Rect::new(16.0,10.0,w-32.0,36.0),Font::new(20.0,600),look::T1,Align::Start);
            c.text_fit(&label(&self.path),Rect::new(16.0,49.0,w-32.0,24.0),look::BODY,look::T1,Align::Start);
            let (direct,inherited)=edit.counts();
            c.text_fit(&format!("{direct} direct rules kept · {inherited} rules from parent"),Rect::new(16.0,76.0,w-32.0,26.0),look::BODY,look::T2,Align::Start);
            if inherited==0{
                c.text_fit(if edit.folder(){"No parent rules currently apply to this folder."}else{"No parent rules currently apply to files."},Rect::new(16.0,128.0,w-32.0,28.0),look::BODY,look::T1,Align::Start);
            }
            let limit=edit.page_size();
            for (i,rule) in edit.rules().iter().skip(edit.page*limit).take(limit).enumerate(){
                let folder=edit.folder();
                let y=106.0+i as f32*(if folder{102.0}else{70.0});
                c.fill(Rect::new(12.0,y,w-24.0,if folder{94.0}else{64.0}),6.0,look::CARD);
                c.text_fit(&rule.inheritance_caption(folder),Rect::new(20.0,y+4.0,w-40.0,20.0),Font::new(12.0,600),look::T1,Align::Start);
                if folder{
                    c.text_fit(&rule.folder_inheritance_scope(),Rect::new(20.0,y+24.0,w-40.0,20.0),Font::new(12.0,400),look::T1,Align::Start);
                }
                for (line,chunk) in rule.sid.as_bytes().chunks(48).enumerate(){
                    c.text_fit(std::str::from_utf8(chunk).unwrap_or("Unsupported SID"),Rect::new(20.0,y+(if folder{44.0}else{24.0})+line as f32*17.0,w-40.0,17.0),Font::new(12.0,400),look::T2,Align::Start);
                }
            }
            if edit.pages()>1{
                if edit.page>0{button(c,f,ACL_INHERIT_PREV,Rect::new(12.0,319.0,78.0,26.0),"Previous",Kind::Quiet);}
                if edit.page+1<edit.pages(){button(c,f,ACL_INHERIT_NEXT,Rect::new(w-90.0,319.0,78.0,26.0),"Next",Kind::Quiet);}
                c.text_fit(&format!("{} / {}",edit.page+1,edit.pages()),Rect::new(96.0,319.0,w-192.0,26.0),look::BODY,look::T2,Align::Center);
            }
            if edit.folder(){
                c.text_fit("Existing child ACLs stay; new children may inherit.",Rect::new(16.0,346.0,w-32.0,19.0),Font::new(12.0,400),look::T2,Align::Start);
                c.text_fit("Access may change now and with future parent updates.",Rect::new(16.0,365.0,w-32.0,19.0),Font::new(12.0,400),look::T2,Align::Start);
            }else{
                c.text_fit("Future changes in the parent may change this file's access.",Rect::new(16.0,351.0,w-32.0,23.0),Font::new(12.0,400),look::T2,Align::Start);
            }
            button(c,f,ACL_CANCEL,Rect::new(w-238.0,h-46.0,96.0,30.0),"Cancel",Kind::Quiet);
            if edit.page+1==edit.pages(){
                button(c,f,ACL_ENABLE_CONFIRM,Rect::new(w-134.0,h-46.0,118.0,30.0),"Enable",Kind::Accent);
            }else{
                c.text_fit("Review all rules",Rect::new(w-136.0,h-46.0,120.0,30.0),look::BODY,look::T2,Align::Center);
            }
            return
        }
        if let Some(AclState::Inheritance(edit))=&self.acl_edit{
            c.text_fit("Disable permission inheritance",Rect::new(16.0,10.0,w-32.0,36.0),Font::new(20.0,600),look::T1,Align::Start);
            c.text_fit(&label(&self.path),Rect::new(16.0,54.0,w-32.0,26.0),look::BODY,look::T1,Align::Start);
            let (direct,inherited)=edit.counts();
            c.fill(Rect::new(12.0,92.0,w-24.0,112.0),8.0,look::CARD);
            c.text_fit(&format!("{direct} direct rules retained"),Rect::new(20.0,104.0,w-40.0,26.0),look::BODY,look::T1,Align::Start);
            c.text_fit(&format!("{inherited} inherited rules become direct rules"),Rect::new(20.0,136.0,w-40.0,26.0),look::BODY,look::T1,Align::Start);
            c.text_fit("No rules or rights are removed.",Rect::new(20.0,168.0,w-40.0,26.0),look::BODY,look::T2,Align::Start);
            c.text_fit("Future permission changes in the parent will not flow",Rect::new(16.0,221.0,w-32.0,22.0),look::BODY,look::T1,Align::Start);
            c.text_fit(if edit.folder(){"to this folder automatically."}else{"to this file automatically."},Rect::new(16.0,244.0,w-32.0,22.0),look::BODY,look::T1,Align::Start);
            c.text_fit(if edit.folder(){"Existing child permissions are not rewritten."}else{"This affects one file only."},Rect::new(16.0,279.0,w-32.0,24.0),look::BODY,look::T2,Align::Start);
            c.text_fit(if edit.folder(){"New children may still inherit these retained rules."}else{"Re-enable later to review and add eligible parent rules."},Rect::new(16.0,307.0,w-32.0,24.0),Font::new(12.0,400),look::T2,Align::Start);
            if edit.folder(){c.text_fit("Re-enable later to review eligible parent rules.",Rect::new(16.0,333.0,w-32.0,24.0),Font::new(12.0,400),look::T2,Align::Start);}
            button(c,f,ACL_CANCEL,Rect::new(w-252.0,h-46.0,96.0,30.0),"Cancel",Kind::Quiet);
            button(c,f,ACL_INHERIT_CONFIRM,Rect::new(w-148.0,h-46.0,132.0,30.0),"Keep & disable",Kind::Accent);
            return
        }
        if let Some(AclState::Owner(edit))=&self.acl_edit{
            c.text_fit(if edit.folder(){"Review folder owner change"}else{"Review file owner change"},Rect::new(16.0,10.0,w-32.0,36.0),Font::new(20.0,600),look::T1,Align::Start);
            c.text_fit(&label(&self.path),Rect::new(16.0,54.0,w-32.0,26.0),look::BODY,look::T1,Align::Start);
            c.text_fit("Current owner SID",Rect::new(16.0,87.0,w-32.0,22.0),look::BODY,look::T2,Align::Start);
            for (i,line) in edit.old_sid().as_bytes().chunks(48).enumerate(){
                c.text_fit(std::str::from_utf8(line).unwrap_or("Unsupported SID"),Rect::new(16.0,111.0+i as f32*20.0,w-32.0,20.0),Font::new(12.0,400),look::T1,Align::Start);
            }
            c.text_fit("New owner SID (confirmed account)",Rect::new(16.0,162.0,w-32.0,22.0),look::BODY,look::T2,Align::Start);
            for (i,line) in edit.account.sid.as_bytes().chunks(48).enumerate(){
                c.text_fit(std::str::from_utf8(line).unwrap_or("Unsupported SID"),Rect::new(16.0,186.0+i as f32*20.0,w-32.0,20.0),Font::new(12.0,400),look::T1,Align::Start);
            }
            c.text_fit(if edit.folder(){"This folder only. Files and subfolders are not changed."}else{"Only the owner of this file is requested to change."},Rect::new(16.0,245.0,w-32.0,24.0),look::BODY,look::T1,Align::Start);
            c.text_fit("Existing access rules and primary group are verified.",Rect::new(16.0,272.0,w-32.0,24.0),Font::new(12.0,400),look::T2,Align::Start);
            c.text_fit("The new owner may be able to manage access rules.",Rect::new(16.0,299.0,w-32.0,24.0),Font::new(12.0,400),look::T2,Align::Start);
            c.text_fit("Windows may refuse the change. No automatic elevation.",Rect::new(16.0,326.0,w-32.0,24.0),Font::new(12.0,400),look::T2,Align::Start);
            button(c,f,ACL_CANCEL,Rect::new(w-238.0,h-46.0,96.0,30.0),"Cancel",Kind::Quiet);
            button(c,f,ACL_OWNER_CONFIRM,Rect::new(w-134.0,h-46.0,118.0,30.0),"Change owner",Kind::Accent);
            return
        }
        if let Some(AclState::AllowScope(edit))=&self.acl_edit{
            c.text_fit("Choose permission scope",Rect::new(16.0,10.0,w-32.0,36.0),Font::new(20.0,600),look::T1,Align::Start);
            c.text_fit(&label(&self.path),Rect::new(16.0,49.0,w-32.0,26.0),look::BODY,look::T1,Align::Start);
            for (i,(flags,name)) in acl::folder_scope_options(edit.scope_immediate).iter().enumerate(){
                let rect=Rect::new(12.0,82.0+i as f32*32.0,w-24.0,29.0);
                let selected=edit.selected_scope()==Some(*flags);
                if edit.scope_available(*flags){
                    button(c,f,ACL_SCOPE_CHOICE+i as Id,rect,&format!("{} {name}",if selected{"●"}else{"○"}),if selected{Kind::Accent}else{Kind::Quiet});
                }else{
                    c.text_fit(&format!("Unavailable · {name}"),rect,look::BODY,look::T2,Align::Center);
                }
            }
            button(c,f,ACL_SCOPE_DEPTH,Rect::new(12.0,310.0,w-24.0,28.0),if edit.scope_immediate{"Show all descendant scopes ↔"}else{"Show direct-child-only scopes ↔"},Kind::Quiet);
            c.text_fit(if edit.scope_immediate{"Direct-child scope stops after one level. Choose an option."}else{"Existing child ACLs stay; new children may inherit."},Rect::new(16.0,341.0,w-32.0,23.0),Font::new(12.0,400),look::T2,Align::Start);
            button(c,f,ACL_CANCEL,Rect::new(w-238.0,h-46.0,96.0,30.0),"Cancel",Kind::Quiet);
            button(c,f,ACL_SCOPE_BACK,Rect::new(w-134.0,h-46.0,118.0,30.0),"Back",Kind::Quiet);
            return
        }
        if let Some(AclState::AllowConfirm(edit))=&self.acl_edit{
            c.text_fit(if edit.removing(){"Confirm Allow removal"}else{"Confirm Allow change"},Rect::new(16.0,10.0,w-32.0,36.0),Font::new(20.0,600),look::T1,Align::Start);
            c.text_fit(&label(&self.path),Rect::new(16.0,49.0,w-32.0,26.0),look::BODY,look::T1,Align::Start);
            for (i,line) in edit.ace().sid.as_bytes().chunks(48).enumerate(){
                c.text_fit(std::str::from_utf8(line).unwrap_or("Unsupported SID"),Rect::new(16.0,76.0+i as f32*17.0,w-32.0,17.0),Font::new(12.0,400),look::T2,Align::Start);
            }
            let folder=edit.folder();
            c.text_fit(&format!("Previous: {}",if edit.adding(){"No rule"}else if folder{edit.original_scope_label()}else{"This file only"}),Rect::new(16.0,109.0,w-32.0,20.0),look::BODY,look::T2,Align::Start);
            c.text_fit(&format!("New: {}",if edit.removing(){"Remove reviewed rule"}else if folder{edit.scope_label()}else{"This file only"}),Rect::new(16.0,130.0,w-32.0,20.0),look::BODY,look::T1,Align::Start);
            let wanted=if edit.removing(){0}else{edit.wanted};
            c.text_fit(&format!("Allow: 0x{:08X} → 0x{:08X}",edit.ace().mask,wanted),Rect::new(16.0,151.0,w-32.0,25.0),look::BODY,look::T1,Align::Start);
            let mut i=0;let bw=(w-40.0)/2.0;
            for &(bit,label) in edit.rights().iter().chain(edit.extra_rights()){
                let old=edit.ace().mask&bit!=0;let new=wanted&bit!=0;
                if old!=new{
                    let x=16.0+(i%2)as f32*(bw+8.0);let y=180.0+(i/2)as f32*21.0;
                    c.text_fit(&format!("{} {label}",if new{"+ Allow"}else{"− Allow"}),Rect::new(x,y,bw,20.0),Font::new(12.0,400),look::T1,Align::Start);i+=1;
                }
            }
            c.text_fit(if edit.removing(){"Entire reviewed rule is removed, including any other rights."}else{"Only the reviewed rights and scope change."},Rect::new(16.0,318.0,w-32.0,20.0),Font::new(12.0,400),look::T2,Align::Start);
            if folder{
                c.text_fit("Existing child ACLs stay; access via this folder may change.",Rect::new(16.0,342.0,w-32.0,20.0),Font::new(12.0,400),look::T2,Align::Start);
                c.text_fit("New children may inherit from their immediate parent.",Rect::new(16.0,362.0,w-32.0,20.0),Font::new(12.0,400),look::T2,Align::Start);
            }else{
                c.text_fit("Other entries remain unchanged. Effective access may change.",Rect::new(16.0,346.0,w-32.0,23.0),Font::new(12.0,400),look::T2,Align::Start);
            }
            button(c,f,ACL_CANCEL,Rect::new(w-238.0,h-46.0,96.0,30.0),"Cancel",Kind::Quiet);
            button(c,f,ACL_SCOPE_CONFIRM,Rect::new(w-134.0,h-46.0,118.0,30.0),"Confirm change",Kind::Accent);
            return
        }
        if let Some(AclState::Review(edit))=&self.acl_edit{
            if edit.removing(){
                c.text_fit("Remove explicit Allow entry",Rect::new(16.0,10.0,w-32.0,36.0),Font::new(20.0,600),look::T1,Align::Start);
                c.text_fit(&label(&self.path),Rect::new(16.0,54.0,w-32.0,26.0),look::BODY,look::T1,Align::Start);
                c.text_fit("Reviewed SID (only this entry)",Rect::new(16.0,88.0,w-32.0,24.0),look::BODY,look::T2,Align::Start);
                for (i,line) in edit.ace().sid.as_bytes().chunks(48).enumerate(){
                    c.text_fit(std::str::from_utf8(line).unwrap_or("Unsupported SID"),Rect::new(16.0,115.0+i as f32*19.0,w-32.0,19.0),Font::new(12.0,400),look::T1,Align::Start);
                }
                c.text_fit(&format!("Remove mask 0x{:08X}",edit.ace().mask),Rect::new(16.0,205.0,w-32.0,26.0),look::BODY,look::T1,Align::Start);
                c.text_fit(if edit.folder(){"Removing this rule can affect folder or future child access."}else{"Removing this entry can revoke access to this file."},Rect::new(16.0,247.0,w-32.0,26.0),look::BODY,look::T1,Align::Start);
                c.text_fit(if edit.folder(){edit.original_scope_label()}else{"Other entries are retained; effective access is not computed."},Rect::new(16.0,279.0,w-32.0,26.0),Font::new(12.0,400),look::T2,Align::Start);
                if edit.folder(){c.text_fit("Existing child ACLs will not be rewritten.",Rect::new(16.0,307.0,w-32.0,26.0),Font::new(12.0,400),look::T2,Align::Start);}
                button(c,f,ACL_CANCEL,Rect::new(w-238.0,h-46.0,96.0,30.0),"Cancel",Kind::Quiet);
                button(c,f,ACL_SAVE,Rect::new(w-134.0,h-46.0,118.0,30.0),if edit.needs_confirmation(){"Review change"}else{"Remove entry"},Kind::Accent);
                return
            }
            c.text_fit(if edit.adding(){"Add explicit Allow permissions"}else{"Edit explicit Allow permissions"},Rect::new(16.0,10.0,w-32.0,32.0),Font::new(18.0,600),look::T1,Align::Start);
            let preview=edit.preview_rule().is_some();
            c.text_fit(&label(&self.path),Rect::new(16.0,48.0,if preview{w-168.0}else{w-32.0},26.0),look::BODY,look::T1,Align::Start);
            if preview{button(c,f,ACL_PROPAGATION_PREVIEW,Rect::new(w-148.0,48.0,132.0,26.0),"Preview children…",Kind::Quiet);}
            for (i,line) in edit.ace().sid.as_bytes().chunks(48).take(2).enumerate(){
                c.text_fit(std::str::from_utf8(line).unwrap_or("Unsupported SID"),Rect::new(16.0,74.0+i as f32*18.0,w-32.0,18.0),Font::new(12.0,400),look::T2,Align::Start);
            }
            c.fill(Rect::new(12.0,110.0,w-24.0,174.0),8.0,look::CARD);
            let bw=(w-40.0)/2.0;
            let rights:&[(u32,&str)]=if edit.advanced{edit.extra_rights()}else{edit.rights()};
            let start=if edit.advanced{ACL_EXTRA_RIGHT}else{ACL_RIGHT};
            for (i,(mask,label)) in rights.iter().enumerate(){
                let x=16.0+(i%2)as f32*(bw+8.0);let y=117.0+(i/2)as f32*40.0;
                let mark=if edit.wanted&*mask!=0{"☑"}else{"☐"};
                let rect=Rect::new(x,y,bw,36.0);let caption=format!("{mark} {label}");
                if edit.can_toggle(*mask){button(c,f,start+i as Id,rect,&caption,Kind::Quiet);}
                else{c.text_fit(&caption,rect,look::BODY,look::T2,Align::Center);}
            }
            if edit.advanced{
                c.text_fit("Delete removes this item; Read permissions reads its ACL.",Rect::new(20.0,202.0,w-40.0,20.0),Font::new(12.0,400),look::T2,Align::Start);
                c.text_fit(if edit.folder(){"Delete children requires a scope without files."}else{"Synchronize enables waiting on the file handle."},Rect::new(20.0,226.0,w-40.0,20.0),Font::new(12.0,400),look::T2,Align::Start);
                c.text_fit("Changing permissions or ownership is not editable here.",Rect::new(20.0,250.0,w-40.0,20.0),Font::new(12.0,400),look::T2,Align::Start);
            }
            c.text_fit(&format!("Mask: 0x{:08X} → 0x{:08X}",edit.ace().mask,edit.wanted),Rect::new(16.0,291.0,w-160.0,26.0),Font::new(12.0,400),look::T1,Align::Start);
            button(c,f,ACL_ADVANCED,Rect::new(w-142.0,291.0,126.0,26.0),if edit.advanced{"Basic rights"}else{"Advanced rights"},Kind::Quiet);
            if edit.folder(){
                if edit.can_choose_scope(){
                    button(c,f,ACL_SCOPE_OPEN,Rect::new(12.0,319.0,w-24.0,27.0),&format!("Applies to: {}  ›",edit.scope_label()),Kind::Quiet);
                }else{
                    c.text_fit(&format!("Applies to: {}",edit.scope_label()),Rect::new(16.0,320.0,w-32.0,23.0),look::BODY,look::T2,Align::Start);
                }
                c.text_fit("Existing child ACLs stay; new children may inherit.",Rect::new(16.0,348.0,w-32.0,23.0),Font::new(12.0,400),look::T2,Align::Start);
            }else{
                c.text_fit("Other rights and ACL entries are retained.",Rect::new(16.0,320.0,w-32.0,23.0),look::BODY,look::T2,Align::Start);
                c.text_fit(if edit.adding(){"Grants selected rights only; not effective access."}else{"Changes may affect access to this file."},Rect::new(16.0,345.0,w-32.0,23.0),look::BODY,look::T2,Align::Start);
            }
            if edit.can_remove(){button(c,f,ACL_REVIEW_REMOVE,Rect::new(16.0,h-46.0,118.0,30.0),"Remove…",Kind::Quiet);}
            button(c,f,ACL_CANCEL,Rect::new(w-238.0,h-46.0,96.0,30.0),"Cancel",Kind::Quiet);
            if edit.can_review(){
                button(c,f,ACL_SAVE,Rect::new(w-134.0,h-46.0,118.0,30.0),if edit.needs_confirmation()&&!edit.unchanged(){"Review change"}else if edit.adding(){"Add entry"}else{"Save permissions"},Kind::Accent);
            }
            return
        }
        if let Some(edit)=&mut self.time_edit{
            c.text_fit(&format!("Edit {} timestamp",edit.kind.label().to_lowercase()),Rect::new(16.0,12.0,w-32.0,36.0),Font::new(22.0,600),look::T1,Align::Start);
            c.text_fit(&label(&self.path),Rect::new(16.0,58.0,w-32.0,30.0),look::BODY,look::T2,Align::Start);
            c.text_fit(&format!("{} (UTC)",edit.kind.label()),Rect::new(16.0,112.0,w-32.0,28.0),look::BODY,look::T1,Align::Start);
            field::field(c,f,TIME_FIELD,Rect::new(16.0,146.0,w-32.0,36.0),&mut edit.field,"YYYY-MM-DD HH:MM:SS");
            c.text_fit("Format: YYYY-MM-DD HH:MM:SS",Rect::new(16.0,190.0,w-32.0,28.0),look::BODY,look::T2,Align::Start);
            c.text_fit("Other timestamps are not edited directly.",Rect::new(16.0,220.0,w-32.0,28.0),look::BODY,look::T2,Align::Start);
            button(c,f,CANCEL_TIME,Rect::new(w-198.0,h-46.0,82.0,30.0),"Cancel",Kind::Quiet);
            button(c,f,SAVE_TIME,Rect::new(w-106.0,h-46.0,90.0,30.0),"Save",Kind::Accent);
            return
        }
        c.text_fit("Properties",Rect::new(14.0,4.0,w-28.0,26.0),Font::new(13.0,600),look::T1,Align::Start);
        let tabs:Vec<usize>=if self.folder(){vec![0,3,2,4]}else{vec![0,2,1,4]};
        let tw=(w-24.0)/tabs.len()as f32;
        for(i,&tab)in tabs.iter().enumerate(){button(c,f,TAB+tab as Id,Rect::new(12.0+i as f32*tw,32.0,tw-3.0,29.0),TABS[tab],if self.tab==tab{Kind::Accent}else{Kind::Quiet});}
        if self.tab==0&&self.editable(){
            c.text_fit("Name",Rect::new(16.0,69.0,62.0,30.0),look::BODY,look::T2,Align::Start);
            field::field(c,f,NAME,Rect::new(82.0,68.0,w-98.0,32.0),&mut self.name,"File or folder name");
        }else if self.can_add_deny(){
            c.text_fit(&label(&self.path),Rect::new(16.0,68.0,w-236.0,32.0),Font::new(15.0,600),look::T1,Align::Start);
            button(c,f,ACL_ADD,Rect::new(w-214.0,70.0,98.0,28.0),"Add Allow…",Kind::Quiet);
            button(c,f,ACL_DENY_ADD,Rect::new(w-110.0,70.0,94.0,28.0),"Deny…",Kind::Quiet);
        }else if self.can_add_acl(){
            c.text_fit(&label(&self.path),Rect::new(16.0,68.0,w-170.0,32.0),Font::new(15.0,600),look::T1,Align::Start);
            button(c,f,ACL_ADD,Rect::new(w-148.0,70.0,132.0,28.0),"Add permission…",Kind::Quiet);
        }else{c.text_fit(&label(&self.path),Rect::new(16.0,68.0,w-32.0,32.0),Font::new(15.0,600),look::T1,Align::Start);}
        let rows=self.rows();let pages=rows.len().div_ceil(PAGE).max(1);self.page=self.page.min(pages-1);
        let card=Rect::new(12.0,108.0,w-24.0,232.0);c.fill(card,8.0,look::CARD);
        for(i,(k,v))in rows.iter().skip(self.page*PAGE).take(PAGE).enumerate(){
            let y=111.0+i as f32*25.0;let row_index=self.page*PAGE+i;
            let kw=if self.tab==4&&(row_index>=file_history::ROW_COUNT+4||k.starts_with("FH ")){(w*0.46).clamp(178.0,210.0)}else{(w*0.29).clamp(96.0,134.0)};
            c.text_fit(k,Rect::new(20.0,y,kw-7.0,24.0),look::BODY,look::T2,Align::Start);
            let change_app=self.tab==0&&!self.folder()&&k=="Opens with";
            let edit_time=if self.tab==0&&self.editable(){TimeField::from_label(k)}else{None};
            let edit_acl=self.acl_row(self.page*PAGE+i).is_some();
            let change_owner=row_index==0&&self.can_change_owner();
            let disable_inherit=row_index==2&&self.can_disable_inheritance();
            let enable_inherit=row_index==2&&self.can_enable_inheritance();
            let share_details=self.share_detail_row(self.page*PAGE+i).is_some();
            let copy_version=self.version_row(row_index).is_some();
            let reserve=if change_app||edit_time.is_some()||edit_acl||change_owner||disable_inherit||enable_inherit||share_details||copy_version{70.0}else{0.0};
            c.text_fit(v,Rect::new(20.0+kw,y,w-40.0-kw-reserve,24.0),look::BODY,look::T1,Align::Start);
            if change_app{button(c,f,DEFAULT_APPS,Rect::new(w-85.0,y+1.0,64.0,22.0),"Change…",Kind::Quiet);}
            if let Some(kind)=edit_time{button(c,f,kind.id(),Rect::new(w-85.0,y+1.0,64.0,22.0),"Edit…",Kind::Quiet);}
            if edit_acl{button(c,f,ACL_EDIT+i as Id,Rect::new(w-85.0,y+1.0,64.0,22.0),"Edit…",Kind::Quiet);}
            if change_owner{button(c,f,ACL_OWNER,Rect::new(w-85.0,y+1.0,64.0,22.0),"Change…",Kind::Quiet);}
            if disable_inherit{button(c,f,ACL_DISABLE_INHERIT,Rect::new(w-85.0,y+1.0,64.0,22.0),"Disable…",Kind::Quiet);}
            if enable_inherit{button(c,f,ACL_ENABLE_INHERIT,Rect::new(w-85.0,y+1.0,64.0,22.0),"Enable…",Kind::Quiet);}
            if share_details{button(c,f,SHARE_DETAILS+i as Id,Rect::new(w-85.0,y+1.0,64.0,22.0),"Details…",Kind::Quiet);}
            if copy_version{button(c,f,VERSION_COPY+i as Id,Rect::new(w-85.0,y+1.0,64.0,22.0),"Copy…",Kind::Quiet);}
        }
        if self.tab==0&&self.editable(){
            let y=346.0;let bw=(w-30.0)/4.0;
            if !self.folder(){button(c,f,READONLY,Rect::new(12.0,y,bw,28.0),if self.flags&1!=0{"☑ Read-only"}else{"☐ Read-only"},Kind::Quiet);}
            else{button(c,f,CALC,Rect::new(12.0,y,bw,28.0),if self.scanning(){"Stop scan"}else{"Recalculate"},Kind::Quiet);}
            button(c,f,HIDDEN,Rect::new(14.0+bw,y,bw,28.0),if self.flags&2!=0{"☑ Hidden"}else{"☐ Hidden"},Kind::Quiet);
            button(c,f,ARCHIVE,Rect::new(16.0+2.0*bw,y,bw,28.0),if self.flags&32!=0{"☑ Archive"}else{"☐ Archive"},Kind::Quiet);
            button(c,f,SYSTEM,Rect::new(18.0+3.0*bw,y,bw,28.0),if self.flags&4!=0{"☑ System"}else{"☐ System"},Kind::Quiet);
        }else if self.tab==0&&self.folder()&&self.meta.as_ref().is_some_and(|m|m.file_attributes()&0x400==0){
            button(c,f,CALC,Rect::new(12.0,346.0,120.0,28.0),if self.scanning(){"Stop scan"}else{"Recalculate"},Kind::Quiet);
        }else if pages>1{
            button(c,f,PREV,Rect::new(12.0,346.0,78.0,28.0),"Previous",Kind::Quiet);button(c,f,NEXT,Rect::new(w-90.0,346.0,78.0,28.0),"Next",Kind::Quiet);
            c.text_fit(&format!("{} / {}{}",self.page+1,pages,if self.tab==2{if self.folder(){" · Folder permissions"}else{" · Permissions"}}else if self.tab==3{" · Shares"}else if self.tab==4{" · Versions"}else{" · Read-only"}),Rect::new(96.0,346.0,w-192.0,28.0),look::BODY,look::T2,Align::Center);
        }else if self.tab!=0{
            c.text_fit(match self.tab{2=>if self.folder(){if self.can_add_deny(){"Scoped Allow / Deny"}else if self.can_add_acl(){"Direct Allow rules · This folder only"}else if self.can_change_owner(){"Change folder owner · Access rules view only"}else{"Folder permissions · View only"}}else if self.can_add_deny(){"Manage owner and direct Allow / Deny rules"}else{"Manage owner and supported direct Allow rules"},3=>"Exact local folder shares · not parent shares",4=>"Save copy only · File History catalog unverified",_=>"File metadata · Read-only"},Rect::new(16.0,346.0,w-32.0,28.0),look::BODY,look::T2,Align::Start);
        }
        let y=h-42.0;
        button(c,f,COPY,Rect::new(12.0,y,68.0,30.0),"Copy",Kind::Quiet);
        button(c,f,REFRESH,Rect::new(84.0,y,74.0,30.0),"Refresh",Kind::Quiet);
        if self.tab==3&&!self.dirty()&&matches!(&self.sharing,ShareState::Ready(_)){button(c,f,SHARE_CREATE,Rect::new(164.0,y,106.0,30.0),"New share…",Kind::Accent);}
        if self.can_effective_access(){button(c,f,ACL_EFFECTIVE,Rect::new(164.0,y,144.0,30.0),"Effective access…",Kind::Quiet);}
        if self.dirty(){button(c,f,APPLY,Rect::new(w-180.0,y,78.0,30.0),"Apply",Kind::Accent);}
        button(c,f,CLOSE,Rect::new(w-94.0,y,82.0,30.0),"Close",if self.dirty(){Kind::Quiet}else{Kind::Accent});
    }
    fn click(&mut self,id:Id,b:Button,_:f32,_:f32,cx:&mut Cx){
        if self.share_working||self.version_working{return}
        if matches!(&self.acl_edit,Some(AclState::PropagationApplying{..})){if b==Button::Left&&id==ACL_CANCEL{self.cancel_propagation();cx.invalidate();}return}
        if self.version_edit.is_some(){
            if b!=Button::Left{return}
            match id{VERSION_CONFIRM=>self.confirm_version(cx),VERSION_CANCEL=>{self.version_edit=None;cx.invalidate();},_=>{}}
            return
        }
        if self.share_edit.is_some(){
            if b!=Button::Left{return}
            match id{
                SHARE_CONFIRM=>self.confirm_share(cx),
                SHARE_CANCEL|SHARE_DETAILS_CLOSE=>{self.share_edit=None;cx.invalidate();}
                SHARE_READ|SHARE_CHANGE=>{if let Some(ShareEdit::Create(_,access))=&mut self.share_edit{*access=if id==SHARE_READ{shares::Access::Read}else{shares::Access::Change};cx.invalidate();}}
                SHARE_DETAILS_PREV=>{if let Some(ShareEdit::Details(_,page))=&mut self.share_edit{*page=page.saturating_sub(1);cx.invalidate();}}
                SHARE_DETAILS_NEXT=>{if let Some(ShareEdit::Details(share,page))=&mut self.share_edit{*page=(*page+1).min(share.pages()-1);cx.invalidate();}}
                SHARE_DETAILS_REMOVE=>self.review_share_remove(cx),
                SHARE_DETAILS_EDIT=>self.review_share_edit(cx),
                SHARE_PICK=>self.pick_share_account(cx),
                SHARE_FIND=>self.find_share_account(cx),
                SHARE_CURRENT=>self.use_current_share_account(cx),
                SHARE_USE=>self.use_share_account(cx),
                SHARE_DETAILS_COPY=>{if let Some(ShareEdit::Details(share,_))=&self.share_edit{cx.set_clipboard_text(share.copy_text());}},
                _=>{}
            }
            return
        }
        if self.acl_edit.is_some(){
            if b!=Button::Left{return}
            match id{
                ACL_SAVE=>self.review_allow(cx),
                ACL_SCOPE_CONFIRM=>{if matches!(&self.acl_edit,Some(AclState::AllowConfirm(_))){self.save_acl(cx)}},
                ACL_SCOPE_OPEN=>{
                    if matches!(&self.acl_edit,Some(AclState::Review(e)) if e.can_choose_scope()){
                        if let Some(AclState::Review(mut edit))=self.acl_edit.take(){edit.scope_immediate=edit.selected_scope().is_some_and(|f|f&4!=0);self.acl_edit=Some(AclState::AllowScope(edit));cx.invalidate();}
                    }else if matches!(&self.acl_edit,Some(AclState::DenyReview(e)) if e.can_choose_scope()){
                        if let Some(AclState::DenyReview(mut edit))=self.acl_edit.take(){edit.scope_immediate=edit.selected_scope()&4!=0;self.acl_edit=Some(AclState::DenyScope(edit));cx.invalidate();}
                    }
                },
                ACL_SCOPE_BACK=>{
                    if matches!(&self.acl_edit,Some(AclState::AllowScope(_))){
                        if let Some(AclState::AllowScope(edit))=self.acl_edit.take(){self.acl_edit=Some(AclState::Review(edit));cx.invalidate();}
                    }else if matches!(&self.acl_edit,Some(AclState::DenyScope(_))){
                        if let Some(AclState::DenyScope(edit))=self.acl_edit.take(){self.acl_edit=Some(AclState::DenyReview(edit));cx.invalidate();}
                    }
                },
                ACL_SCOPE_DEPTH=>{
                    if let Some(AclState::AllowScope(edit))=&mut self.acl_edit{edit.scope_immediate=!edit.scope_immediate;cx.invalidate();}
                    if let Some(AclState::DenyScope(edit))=&mut self.acl_edit{edit.scope_immediate=!edit.scope_immediate;cx.invalidate();}
                },
                i if (ACL_SCOPE_CHOICE..ACL_SCOPE_CHOICE+acl::FOLDER_SCOPES.len() as Id).contains(&i)=>{
                    let index=(i-ACL_SCOPE_CHOICE)as usize;
                    if matches!(&self.acl_edit,Some(AclState::AllowScope(_))){
                        if let Some(AclState::AllowScope(mut edit))=self.acl_edit.take(){
                            if let Some(&(flags,_))=acl::folder_scope_options(edit.scope_immediate).get(index).filter(|(flags,_)|edit.scope_available(*flags)){edit.choose_scope(flags);self.acl_edit=Some(AclState::Review(edit));}
                            else{self.acl_edit=Some(AclState::AllowScope(edit));}
                            cx.invalidate();
                        }
                    }else if matches!(&self.acl_edit,Some(AclState::DenyScope(_))){
                        if let Some(AclState::DenyScope(mut edit))=self.acl_edit.take(){
                            if let Some(&(flags,_))=acl::folder_scope_options(edit.scope_immediate).get(index).filter(|(flags,_)|edit.scope_available(*flags)){edit.choose_scope(flags);self.acl_edit=Some(AclState::DenyReview(edit));}
                            else{self.acl_edit=Some(AclState::DenyScope(edit));}
                            cx.invalidate();
                        }
                    }
                },
                ACL_REVIEW_ADD=>self.review_add_acl(cx),
                ACL_CURRENT=>self.current_acl_account(cx),
                ACL_USE_ACCOUNT=>self.use_acl_account(cx),
                ACL_OWNER_CONFIRM=>self.save_owner(cx),
                ACL_INHERIT_CONFIRM=>self.save_inheritance(cx),
                ACL_ENABLE_CONFIRM=>self.save_enable_inheritance(cx),
                ACL_DENY_REVIEW=>self.review_deny(false,cx),
                ACL_DENY_REMOVE=>self.review_deny(true,cx),
                ACL_DENY_CONFIRM=>self.save_deny(cx),
                ACL_EFFECTIVE_CURRENT=>{if matches!(&self.acl_edit,Some(AclState::EffectiveChoice)){self.launch_effective(None,cx);}},
                ACL_EFFECTIVE_USER=>self.choose_effective_user(cx),
                ACL_PROPAGATION_PREVIEW=>self.launch_propagation(cx),
                ACL_PROPAGATION_PREV=>{if let Some(AclState::Propagation{page,..})=&mut self.acl_edit{*page=page.saturating_sub(1);cx.invalidate();}},
                ACL_PROPAGATION_NEXT=>{if let Some(AclState::Propagation{report,page})=&mut self.acl_edit{*page=(*page+1).min(report.pages()-1);cx.invalidate();}},
                ACL_PROPAGATION_COPY=>{
                    match &self.acl_edit{
                        Some(AclState::Propagation{report,..})=>{cx.set_clipboard_text(report.copy_text());},
                        Some(AclState::PropagationResult(Ok(outcome)))=>{cx.set_clipboard_text(outcome.copy_text());},
                        Some(AclState::PropagationResult(Err(error)))=>{cx.set_clipboard_text(format!("No writes attempted: {error}"));},
                        _=>{},
                    }
                },
                ACL_PROPAGATION_REVIEW=>{
                    if matches!(&self.acl_edit,Some(AclState::Propagation{report,..}) if report.apply_count()>0){
                        if let Some(AclState::Propagation{report,page})=self.acl_edit.take(){self.acl_edit=Some(AclState::PropagationConfirm{report,page});cx.invalidate();}
                    }
                },
                ACL_PROPAGATION_BACK=>{
                    if matches!(&self.acl_edit,Some(AclState::PropagationConfirm{..})){
                        if let Some(AclState::PropagationConfirm{report,page})=self.acl_edit.take(){self.acl_edit=Some(AclState::Propagation{report,page});cx.invalidate();}
                    }
                },
                ACL_PROPAGATION_CONFIRM=>{if matches!(&self.acl_edit,Some(AclState::PropagationConfirm{..})){self.launch_propagation_apply(cx);}},
                ACL_EFFECTIVE_PREV=>{if let Some(AclState::Effective{page,..})=&mut self.acl_edit{*page=page.saturating_sub(1);cx.invalidate();}},
                ACL_EFFECTIVE_NEXT=>{if let Some(AclState::Effective{report,page})=&mut self.acl_edit{*page=(*page+1).min(report.pages()-1);cx.invalidate();}},
                ACL_EFFECTIVE_COPY=>{if let Some(AclState::Effective{report,..})=&self.acl_edit{cx.set_clipboard_text(report.copy_text());}},
                ACL_INHERIT_PREV=>{if let Some(AclState::EnableInheritance(edit))=&mut self.acl_edit{edit.page=edit.page.saturating_sub(1);cx.invalidate();}},
                ACL_INHERIT_NEXT=>{if let Some(AclState::EnableInheritance(edit))=&mut self.acl_edit{edit.page=(edit.page+1).min(edit.pages()-1);cx.invalidate();}},
                ACL_REVIEW_REMOVE=>{if let Some(AclState::Review(edit))=&mut self.acl_edit{edit.review_remove();cx.invalidate();}},
                ACL_CANCEL=>{self.cancel_propagation();self.acl_edit=None;cx.invalidate();},
                ACL_ADVANCED=>{
                    if let Some(AclState::Review(edit))=&mut self.acl_edit{if !edit.removing(){edit.advanced=!edit.advanced;cx.invalidate();}}
                    if let Some(AclState::DenyReview(edit))=&mut self.acl_edit{edit.advanced=!edit.advanced;cx.invalidate();}
                }
                i if (ACL_EXTRA_RIGHT..ACL_EXTRA_RIGHT+4).contains(&i)=>{
                    if let Some(AclState::Review(edit))=&mut self.acl_edit{if edit.advanced{if let Some(&(bit,_))=edit.extra_rights().get((i-ACL_EXTRA_RIGHT)as usize){edit.toggle(bit);cx.invalidate();}}}
                    if let Some(AclState::DenyReview(edit))=&mut self.acl_edit{if edit.advanced{if let Some(&(bit,_))=edit.extra_rights().get((i-ACL_EXTRA_RIGHT)as usize){edit.toggle(bit);cx.invalidate();}}}
                }
                i if (ACL_RIGHT..ACL_RIGHT+acl::RIGHTS.len() as Id).contains(&i)=>{
                    if let Some(AclState::Review(edit))=&mut self.acl_edit{if !edit.advanced{edit.toggle(acl::RIGHTS[(i-ACL_RIGHT)as usize].0);cx.invalidate();}}
                    if let Some(AclState::DenyReview(edit))=&mut self.acl_edit{if !edit.advanced{edit.toggle(edit.rights()[(i-ACL_RIGHT)as usize].0);cx.invalidate();}}
                }
                _=>{}
            }
            return
        }
        if self.time_edit.is_some(){match id{SAVE_TIME=>self.save_timestamp(cx),CANCEL_TIME=>{self.time_edit=None;cx.invalidate();},_=>{}}return}
        match id{
            i if b==Button::Left&&(VERSION_COPY..VERSION_COPY+PAGE as Id).contains(&i)=>self.open_version(self.page*PAGE+(i-VERSION_COPY)as usize,cx),
            SHARE_CREATE if b==Button::Left=>self.new_share(cx),
            ACL_ADD if b==Button::Left=>self.add_acl(cx),
            ACL_DENY_ADD if b==Button::Left=>self.choose_deny(cx),
            ACL_EFFECTIVE if b==Button::Left=>self.start_effective_access(cx),
            ACL_OWNER if b==Button::Left=>self.choose_owner(cx),
            ACL_DISABLE_INHERIT if b==Button::Left=>self.review_inheritance(cx),
            ACL_ENABLE_INHERIT if b==Button::Left=>self.review_enable_inheritance(cx),
            i if b==Button::Left&&(SHARE_DETAILS..SHARE_DETAILS+PAGE as Id).contains(&i)=>self.share_details(self.page*PAGE+(i-SHARE_DETAILS)as usize,cx),
            i if b==Button::Left&&(ACL_EDIT..ACL_EDIT+PAGE as Id).contains(&i)=>self.open_acl(self.page*PAGE+(i-ACL_EDIT)as usize,cx),
            EDIT_MODIFIED=>self.edit_timestamp(TimeField::Modified,cx),
            EDIT_CREATED=>self.edit_timestamp(TimeField::Created,cx),
            EDIT_ACCESSED=>self.edit_timestamp(TimeField::Accessed,cx),
            CLOSE=>cx.close_window(),
            COPY=>cx.set_clipboard_text(self.rows().iter().map(|(k,v)|format!("{k}: {v}")).collect::<Vec<_>>().join("\r\n")),
            REFRESH=>{self.refresh();self.start_scan();self.start_shares();self.start_versions();},
            PREV=>self.page=self.page.saturating_sub(1),
            NEXT=>self.page=(self.page+1).min(self.rows().len().div_ceil(PAGE).max(1)-1),
            READONLY=>self.toggle(1),HIDDEN=>self.toggle(2),ARCHIVE=>self.toggle(32),SYSTEM=>self.toggle(4),
            CALC=>{if self.scanning(){self.stop_scan();}else{self.start_scan();}},
            APPLY=>self.apply(cx),
            DEFAULT_APPS=>{
                // Use the already-installed Rust Settings association editor,
                // not the one-time Open With launcher.
                if let Some(exe)=winrust_common::installed(r"rust-settings\rust-settings.exe"){
                    if std::process::Command::new(exe).arg("defaultapps").spawn().is_err(){cx.toast("Could not open Rust Settings.",None);}
                    else{cx.toast("Select the file extension in Default apps, then Refresh.",None);}
                }else{cx.toast("Rust Settings is not installed.",None);}
            }
            i if i>=TAB&&i<TAB+TABS.len() as Id=>{self.tab=(i-TAB)as usize;self.page=0;if self.tab==3&&matches!(&self.sharing,ShareState::Idle){self.start_shares();}if self.tab==4&&matches!(&self.versions,VersionState::Idle){self.start_versions();}}
            _=>{}
        }cx.invalidate();
    }
    fn down(&mut self,id:Id,_:Button,x:f32,_:f32,cx:&mut Cx){if self.share_working||self.version_working{return}if let Some(edit)=&mut self.version_edit{if id==VERSION_NAME{edit.name.mouse_down(x,cx.mods.shift,winrust_ui::anim::now_ms());}return}if let Some(edit)=&mut self.share_edit{if let ShareEdit::Create(field,_)=edit{if id==SHARE_NAME{field.mouse_down(x,cx.mods.shift,winrust_ui::anim::now_ms());}}else if let ShareEdit::Pick(field,..)=edit{if id==SHARE_ACCOUNT{field.mouse_down(x,cx.mods.shift,winrust_ui::anim::now_ms());}}return}if let Some(edit)=&mut self.acl_edit{if let AclState::Sid(field)=edit{if id==ACL_SID{field.mouse_down(x,cx.mods.shift,winrust_ui::anim::now_ms());}}return}if let Some(edit)=&mut self.time_edit{if id==TIME_FIELD{edit.field.mouse_down(x,cx.mods.shift,winrust_ui::anim::now_ms());}}else if id==NAME{self.name.mouse_down(x,cx.mods.shift,winrust_ui::anim::now_ms());}}
    fn key(&mut self,vk:u32,mods:Mods,cx:&mut Cx)->bool{
        if self.share_working||self.version_working{return true}
        if matches!(&self.acl_edit,Some(AclState::PropagationApplying{..})){if vk==0x1b{self.cancel_propagation();cx.invalidate();}return true}
        if self.version_edit.is_some(){
            if vk==0x1b{self.version_edit=None;cx.invalidate();return true}
            if cx.focus==Some(VERSION_NAME){let ev=field::key(&mut self.version_edit.as_mut().unwrap().name,cx,vk,mods,winrust_ui::anim::now_ms());cx.invalidate();return ev.used()}
            return false
        }
        if self.share_edit.is_some(){
            if vk==0x1b{self.share_edit=None;cx.invalidate();return true}
            if cx.focus==Some(SHARE_NAME){if let Some(ShareEdit::Create(field,_))=&mut self.share_edit{
                let ev=field::key(field,cx,vk,mods,winrust_ui::anim::now_ms());cx.invalidate();return ev.used()
            }}
            if cx.focus==Some(SHARE_ACCOUNT){if let Some(ShareEdit::Pick(field,..))=&mut self.share_edit{
                let ev=field::key(field,cx,vk,mods,winrust_ui::anim::now_ms());cx.invalidate();return ev.used()
            }}
            return false
        }
        if self.acl_edit.is_some(){
            if vk==0x1b{self.cancel_propagation();self.acl_edit=None;cx.invalidate();return true}
            if cx.focus==Some(ACL_SID){if let Some(AclState::Sid(sid))=&mut self.acl_edit{
                let ev=field::key(sid,cx,vk,mods,winrust_ui::anim::now_ms());if ev==Ev::Enter{self.review_add_acl(cx);return true}cx.invalidate();return ev.used()
            }}
            return false
        }
        if self.time_edit.is_some(){
            if vk==0x1b{self.time_edit=None;cx.invalidate();return true}
            if cx.focus==Some(TIME_FIELD){
                let ev=field::key(&mut self.time_edit.as_mut().unwrap().field,cx,vk,mods,winrust_ui::anim::now_ms());
                if ev==Ev::Enter{self.save_timestamp(cx);}cx.invalidate();return ev.used();
            }
            return false
        }
        if vk==0x1b{cx.close_window();return true}
        if self.tab==0&&cx.focus==Some(NAME){
            let ev=field::key(&mut self.name,cx,vk,mods,winrust_ui::anim::now_ms());
            if ev==Ev::Enter{self.apply(cx);}if ev==Ev::Edited{self.extension_confirm=None;}
            cx.invalidate();return ev.used();
        }false
    }
    fn text(&mut self,s:&str,cx:&mut Cx){if self.share_working||self.version_working{return}if let Some(edit)=&mut self.version_edit{if cx.focus==Some(VERSION_NAME){field::text(&mut edit.name,s,winrust_ui::anim::now_ms());cx.invalidate();}return}if let Some(edit)=&mut self.share_edit{if let ShareEdit::Create(field,_)=edit{if cx.focus==Some(SHARE_NAME){field::text(field,s,winrust_ui::anim::now_ms());cx.invalidate();}}else if let ShareEdit::Pick(field,..)=edit{if cx.focus==Some(SHARE_ACCOUNT){field::text(field,s,winrust_ui::anim::now_ms());cx.invalidate();}}return}if let Some(edit)=&mut self.acl_edit{if let AclState::Sid(sid)=edit{if cx.focus==Some(ACL_SID){field::text(sid,s,winrust_ui::anim::now_ms());cx.invalidate();}}return}if let Some(edit)=&mut self.time_edit{if cx.focus==Some(TIME_FIELD){field::text(&mut edit.field,s,winrust_ui::anim::now_ms());cx.invalidate();}}else if self.tab==0&&cx.focus==Some(NAME){field::text(&mut self.name,s,winrust_ui::anim::now_ms());self.extension_confirm=None;cx.invalidate();}}
    fn message(&mut self,msg:u32,wp:usize,_:isize,cx:&mut Cx){
        if msg==SCAN{
            // Wake only: read the active worker's latest totals. A delayed
            // wake from a stopped/replaced worker cannot restore stale data.
            if let Some(worker)=&self.scan_worker{
                let view=worker.latest();self.scan=Some(view);
                if !view.running(){self.scan_worker=None;}
                if self.tab==0||self.tab==1{cx.invalidate();}
            }
        }
        else if msg==ACL_LOOKUP_MESSAGE{self.finish_acl_lookup(cx);}
        else if msg==SHARE_LOOKUP_MESSAGE{self.finish_share_lookup(cx);}
        else if msg==ACL_EFFECTIVE_MESSAGE{self.finish_effective_access(cx);}
        else if msg==ACL_PROPAGATION_MESSAGE{self.finish_propagation(cx);}
        else if msg==ACL_PROPAGATION_APPLY_MESSAGE{self.finish_propagation_apply(cx);}
        else if msg==SHARE_MESSAGE{
            let(generation,message)=unsafe{*Box::from_raw(wp as *mut (u64,ShareMessage))};
            if generation!=self.share_generation{return}
            let latest=match message{
                ShareMessage::Inspected(result)=>result,
                ShareMessage::Done(result,latest)=>{
                    self.share_working=false;self.page=0;
                    match result{Ok(note)=>cx.toast(note,None),Err(err)=>cx.toast(err,None)}
                    latest
                }
            };
            self.sharing=match latest{Ok(info)=>ShareState::Ready(info),Err(error)=>ShareState::Error(error)};
            cx.invalidate();
        }else if msg==HISTORY_MESSAGE{
            let(generation,view)=unsafe{*Box::from_raw(wp as *mut (u64,file_history::View))};
            if generation!=self.history_generation{return}
            self.history=view;
            if self.tab==4{cx.invalidate();}
        }else if msg==VERSION_MESSAGE{
            let(generation,message)=unsafe{*Box::from_raw(wp as *mut (u64,VersionMessage))};
            if generation!=self.version_generation{return}
            let latest=match message{
                VersionMessage::HistoryDone(result,view)=>{
                    self.history=view;self.version_working=false;self.page=0;
                    match result{Ok(note)=>cx.toast(note,None),Err(err)=>cx.toast(err,None)}
                    cx.invalidate();return
                }
                VersionMessage::Inspected(result)=>result,
                VersionMessage::Done(result,latest)=>{
                    self.version_working=false;self.page=0;
                    match result{Ok(note)=>cx.toast(note,None),Err(err)=>cx.toast(err,None)}
                    latest
                }
            };
            self.versions=match latest{Ok(info)=>VersionState::Ready(info),Err(error)=>VersionState::Error(error)};
            cx.invalidate();
        }
    }
}

pub fn run(path:PathBuf){let code=run_window(Box::new(Props::new(path)),Options{class:"WinRustProperties",size:(452.0,432.0),icon:1,place_file:None});quit(code as u32);}
#[cfg(test)]
mod tests{use super::*;#[test]fn flags_are_not_guessed(){assert_eq!(attrs(3),"Read-only, Hidden");assert_eq!(principal("BA"),"Administrators");assert_eq!(principal("S-1-5-21-1"),"S-1-5-21-1");}}

#[cfg(test)]
#[test]
fn property_rename_rejects_path_components(){for n in ["", ".", "..", "a/b", "a\\b", "a:", "a.", "a "]{assert!(!valid_name(n),"{n}");}assert!(valid_name("New name.txt"));}

#[cfg(test)]
#[test]fn attribute_edits_preserve_other_flags(){
    assert_eq!(attribute_change(0x2020,0,2,false),0x2022);
    assert_eq!(attribute_change(1,1,0,true),1);
    assert_eq!(attribute_change(32,32,0,false),0x80);
    assert_eq!(attribute_change(2,0,4,false),6);
}

#[cfg(test)]
#[test]
fn modified_timestamp_uses_utc_and_strict_calendar_dates(){
    assert_eq!(utc_text(parse_utc("2024-02-29 23:59:59").unwrap()).as_deref(),Some("2024-02-29 23:59:59"));
    for bad in ["2025-02-29 00:00:00","2026-13-01 00:00:00","2026-01-01 24:00:00","2026-01-01 00:00:60","2026/01/01 00:00:00","2026-01-01T00:00:00","1601-01-01 00:00:00"]{assert!(parse_utc(bad).is_none(),"{bad}");}
}
#[cfg(test)]
#[test]
fn modified_time_edits_only_same_file_and_preserves_created(){
    let root=std::env::temp_dir().join(format!("wr-props-time-{}",std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let path=root.join("a.txt");std::fs::write(&path,b"content").unwrap();
    let created=std::fs::metadata(&path).unwrap().creation_time();
    let (_,stamp)=time_handle(&path).unwrap();
    let ft=parse_utc("2020-01-02 03:04:05").unwrap();
    write_timestamp(&path,stamp,TimeField::Modified,ft).unwrap();
    let m=std::fs::metadata(&path).unwrap();
    assert_eq!(m.last_write_time(),(u64::from(ft.dwHighDateTime)<<32)|u64::from(ft.dwLowDateTime));
    assert_eq!(m.creation_time(),created);
    assert_eq!(std::fs::read(&path).unwrap(),b"content");
    assert!(write_timestamp(&path,stamp,TimeField::Modified,ft).is_err());
    std::fs::remove_dir_all(root).unwrap();
}

#[cfg(test)]
#[test]
fn creation_and_access_edit_individual_fields_and_reject_stale_identity(){
    let root=std::env::temp_dir().join(format!("wr-props-extra-time-{}",std::process::id()));
    let _=std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let path=root.join("a.txt");
    std::fs::write(&path,b"content").unwrap();
    let (_,before)=time_handle(&path).unwrap();
    let created=parse_utc("2020-01-02 03:04:05").unwrap();
    write_timestamp(&path,before,TimeField::Created,created).unwrap();
    let (_,after)=time_handle(&path).unwrap();
    assert_eq!(utc_text(file_time(after.created)).as_deref(),Some("2020-01-02 03:04:05"));
    assert_eq!(after.modified,before.modified);
    assert!(write_timestamp(&path,before,TimeField::Created,created).is_err());
    let access=parse_utc("2021-02-03 04:05:06").unwrap();
    write_timestamp(&path,after,TimeField::Accessed,access).unwrap();
    let (_,last)=time_handle(&path).unwrap();
    assert_eq!(utc_text(file_time(last.accessed)).as_deref(),Some("2021-02-03 04:05:06"));
    assert_eq!(last.created,after.created);
    assert_eq!(last.modified,after.modified);
    std::fs::rename(&path,root.join("old.txt")).unwrap();
    std::fs::write(&path,b"new identity").unwrap();
    assert!(write_timestamp(&path,last,TimeField::Accessed,access).is_err());
    assert_eq!(std::fs::read(&path).unwrap(),b"new identity");
    std::fs::remove_dir_all(root).unwrap();
}
