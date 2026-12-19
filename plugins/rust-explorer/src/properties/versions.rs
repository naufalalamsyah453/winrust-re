//! Previous Versions from existing local client-accessible VSS snapshots.
//! Queries only; never creates, deletes, mounts, or restores a shadow volume.
//! An explicitly selected ordinary saved file or bounded directory can be exported as a NEW sibling.
use super::{Rows, row};
mod folders;
use std::{fs::{File, OpenOptions}, io::{self, Read, Seek, SeekFrom}, os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::{Component, Path, PathBuf, Prefix}, time::{Duration, Instant}};
use windows::{
    Win32::System::{
        Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CoUninitialize, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE},
        Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE},
        Variant::{VARIANT, VT_BOOL, VT_BSTR, VariantClear},
        Wmi::{IWbemClassObject, IWbemLocator, WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY, WbemLocator},
    },
    core::{BSTR, HSTRING},
};
use windows_sys::Win32::{
    Foundation::{FILETIME, SYSTEMTIME, GENERIC_READ, GENERIC_WRITE},
    Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, DELETE, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_RENAME_INFO, FILE_STREAM_INFO,
        FileRenameInfo, FileStreamInfo, GetDriveTypeW, GetFileInformationByHandle, GetFileInformationByHandleEx,
        GetFinalPathNameByHandleW, GetVolumeInformationByHandleW, SetFileInformationByHandle},
    System::Time::SystemTimeToFileTime,
};
const MAX_SNAPSHOTS: usize = 256;
pub(super) const MAX_EXPORT: u64 = 2 * 1024 * 1024 * 1024; // one bounded primary-stream copy, verified byte-for-byte
const DIR:u32=0x10;
const REPARSE:u32=0x400;
const UNSUPPORTED_FILE:u32=0x4000|0x1000|0x0040_0000; // encrypted, offline or recall-on-data-access

#[derive(Clone,Debug,PartialEq,Eq)]
pub(super) struct Stamp { volume:u32,index:u64,created:u64,modified:u64,pub(super) bytes:u64,pub(super) attrs:u32 }
impl Stamp {
    pub(super) fn dir(&self)->bool{self.attrs&DIR!=0}
    pub(super) fn same_object(&self,b:&Self)->bool{self.volume==b.volume&&self.index==b.index&&self.created==b.created&&self.dir()==b.dir()}
}
pub(super) fn stamp(file:&File)->Result<Stamp,String>{
    let mut i:BY_HANDLE_FILE_INFORMATION=unsafe{std::mem::zeroed()};
    if unsafe{GetFileInformationByHandle(file.as_raw_handle(),&mut i)}==0{return Err(format!("Cannot verify file identity: {}",io::Error::last_os_error()))}
    let index=(u64::from(i.nFileIndexHigh)<<32)|u64::from(i.nFileIndexLow);
    if index==0||i.dwFileAttributes&REPARSE!=0{return Err("Reparse point or unverified file identity.".into())}
    let ticks=|f:FILETIME|(u64::from(f.dwHighDateTime)<<32)|u64::from(f.dwLowDateTime);
    Ok(Stamp{volume:i.dwVolumeSerialNumber,index,created:ticks(i.ftCreationTime),modified:ticks(i.ftLastWriteTime),
        bytes:(u64::from(i.nFileSizeHigh)<<32)|u64::from(i.nFileSizeLow),attrs:i.dwFileAttributes})
}
fn open_attr(path:&Path)->io::Result<File>{
    OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES).share_mode(FILE_SHARE_READ|FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS|FILE_FLAG_OPEN_REPARSE_POINT).open(path)
}
pub(super) fn final_path(file:&File,flags:u32)->Result<String,String>{
    let mut w=vec![0u16;32768];
    let n=unsafe{GetFinalPathNameByHandleW(file.as_raw_handle(),w.as_mut_ptr(),w.len()as u32,flags)}as usize;
    if n==0||n>=w.len(){return Err("Cannot resolve the handle's volume path.".into())}
    String::from_utf16(&w[..n]).map_err(|_|"Unsupported file name encoding.".into())
}
fn guid(s:&str)->bool {
    let b=s.as_bytes();
    b.len()==38&&b[0]==b'{'&&b[37]==b'}'&&b[1..37].iter().enumerate().all(|(i,x)|if matches!(i,8|13|18|23){*x==b'-'}else{x.is_ascii_hexdigit()})
}
fn volume_path(s:&str)->Option<(String,Vec<String>)>{
    let tail=s.strip_prefix(r"\\?\Volume")?;
    let (id,rel)=tail.split_once('\\')?;
    if !guid(id){return None}
    let parts:Vec<String>=if rel.is_empty(){Vec::new()}else{rel.split('\\').map(str::to_owned).collect()};
    if parts.iter().any(|p|!valid_component(p)){return None}
    Some((format!(r"\\?\Volume{id}\"),parts))
}
fn volume_equal(a:&str,b:&str)->bool{a.trim_end_matches('\\').eq_ignore_ascii_case(b.trim_end_matches('\\'))}
fn device(s:&str)->bool{
    let Some(n)=s.strip_prefix(r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy")else{return false};
    !n.is_empty()&&n.len()<=10&&n.bytes().all(|x|x.is_ascii_digit())
}
pub(super) fn valid_component(s:&str)->bool{
    if s.is_empty()||s=="."||s==".."||s.ends_with(['.',' '])||s.encode_utf16().count()>255||s.chars().any(|c|c.is_control()||matches!(c,'\\'|'/'|':'|'*'|'?'|'"'|'<'|'>'|'|')){return false}
    let stem=s.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    !matches!(stem.as_str(),"CON"|"PRN"|"AUX"|"NUL"|"CONIN$"|"CONOUT$")
        && !["COM","LPT"].iter().any(|p|stem.strip_prefix(*p).is_some_and(|n|matches!(n,"1"|"2"|"3"|"4"|"5"|"6"|"7"|"8"|"9"|"¹"|"²"|"³")))
}
fn fixed_path(path:&Path)->bool{
    let mut c=path.components();
    let Some(Component::Prefix(prefix))=c.next()else{return false};
    let drive=match prefix.kind(){Prefix::Disk(n)|Prefix::VerbatimDisk(n)=>n,_=>return false};
    if !matches!(c.next(),Some(Component::RootDir)){return false}
    if !c.all(|x|matches!(x,Component::Normal(n) if n.to_str().is_some_and(valid_component))){return false}
    let root=winrust_common::wide(&format!("{}:\\",drive as char));
    unsafe{GetDriveTypeW(root.as_ptr())==3}
}
// Refuse junctions anywhere in the selected local path. Keep parent directory
// handles open without delete sharing throughout an actual copy/publication.
fn lock_parents(path:&Path)->Result<Vec<File>,String>{
    if !fixed_path(path){return Err("Only ordinary local fixed-drive paths are supported.".into())}
    let parent=path.parent().ok_or("Drive roots are not supported.")?;
    let chain:Vec<_>=parent.ancestors().filter(|p|p.is_absolute()).collect();
    let mut locks=Vec::with_capacity(chain.len());
    for p in chain.into_iter().rev(){
        let f=open_attr(p).map_err(|e|format!("Cannot open parent folder: {e}"))?;
        if !stamp(&f)?.dir(){return Err("Parent is not an ordinary folder.".into())}
        locks.push(f);
    }
    Ok(locks)
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub(super) struct Target{pub(super) path:PathBuf,pub(super) volume:String,pub(super) parts:Vec<String>,pub(super) stamp:Stamp}
pub(super) fn target(path:&Path)->Result<(Target,File,Vec<File>),String>{
    let locks=lock_parents(path)?;
    let f=open_attr(path).map_err(|e|format!("Cannot open selected item: {e}"))?;
    let stamp=stamp(&f)?;
    let canonical=final_path(&f,0)?;
    let dos=canonical.strip_prefix(r"\\?\").ok_or("Cannot resolve the local DOS path.")?;
    let canonical=PathBuf::from(dos);
    if !fixed_path(&canonical){return Err("Selected item is not on a local fixed drive.".into())}
    if !ntfs(&f){return Err("Only NTFS volumes are supported.".into())}
    let (volume,parts)=volume_path(&final_path(&f,1)?).ok_or("Cannot resolve volume GUID and ordinary relative path.")?;
    if parts.is_empty(){return Err("Drive roots are not supported.".into())}
    Ok((Target{path:canonical,volume,parts,stamp},f,locks))
}
pub(super) fn ntfs(f:&File)->bool{
    let mut fs=[0u16;32];
    let ok=unsafe{GetVolumeInformationByHandleW(f.as_raw_handle(),std::ptr::null_mut(),0,std::ptr::null_mut(),std::ptr::null_mut(),std::ptr::null_mut(),fs.as_mut_ptr(),fs.len()as u32)};
    ok!=0&&String::from_utf16_lossy(&fs).trim_end_matches('\0').eq_ignore_ascii_case("NTFS")
}
pub(super) fn same_target(a:&Target,b:&Target)->bool{a.path==b.path&&a.volume==b.volume&&a.parts==b.parts&&a.stamp.same_object(&b.stamp)}

struct Com;
impl Com {
    fn init()->Result<Self,String>{unsafe{CoInitializeEx(None,COINIT_MULTITHREADED)}.ok().map_err(|e|format!("WMI COM initialization failed: {e}"))?;Ok(Self)}
}
impl Drop for Com{fn drop(&mut self){unsafe{CoUninitialize()}}}
fn wmi_text(o:&IWbemClassObject,name:&str)->Result<String,String>{
    let mut v=VARIANT::default();
    let result=unsafe{
        let r=o.Get(&HSTRING::from(name),0,&mut v,None,None);
        let out=match r{
            Ok(())=>{let inner=&v.Anonymous.Anonymous;if inner.vt==VT_BSTR{Ok(inner.Anonymous.bstrVal.to_string())}else{Err(format!("WMI {name} is unavailable."))}},
            Err(e)=>Err(format!("Cannot read WMI {name}: {e}")),
        };
        let _=VariantClear(&mut v);out
    };
    result
}
fn wmi_bool(o:&IWbemClassObject,name:&str)->Result<bool,String>{
    let mut v=VARIANT::default();
    unsafe{
        let r=o.Get(&HSTRING::from(name),0,&mut v,None,None);
        let out=match r{
            Ok(())=>{let inner=&v.Anonymous.Anonymous;if inner.vt==VT_BOOL{Ok(inner.Anonymous.boolVal.0!=0)}else{Err(format!("WMI {name} is unavailable."))}},
            Err(e)=>Err(format!("Cannot read WMI {name}: {e}")),
        };
        let _=VariantClear(&mut v);out
    }
}
/// DMTF datetime includes a signed minute offset. Convert to UTC for display
/// and chronological sorting; invalid/unspecified times stay unknown.
pub(super) fn dmtf(s:&str)->Option<(u64,String)>{
    use windows_sys::Win32::System::Time::FileTimeToSystemTime;
    let b=s.as_bytes();
    if b.len()!=25||b[14]!=b'.'||!matches!(b[21],b'+'|b'-')||!b[..14].iter().chain(&b[15..21]).chain(&b[22..]).all(|x|x.is_ascii_digit()){return None}
    let n=|a,b|s.get(a..b)?.parse::<u16>().ok();
    let (year,month,day,hour,min,sec)=(n(0,4)?,n(4,6)?,n(6,8)?,n(8,10)?,n(10,12)?,n(12,14)?);
    if year<1601||!(1..=12).contains(&month)||!(1..=31).contains(&day)||hour>23||min>59||sec>59{return None}
    let st=SYSTEMTIME{wYear:year,wMonth:month,wDay:day,wHour:hour,wMinute:min,wSecond:sec,wMilliseconds:0,wDayOfWeek:0};
    let mut ft:FILETIME=unsafe{std::mem::zeroed()};
    if unsafe{SystemTimeToFileTime(&st,&mut ft)}==0{return None}
    let mut round: SYSTEMTIME=unsafe{std::mem::zeroed()};
    if unsafe{FileTimeToSystemTime(&ft,&mut round)}==0||(round.wYear,round.wMonth,round.wDay,round.wHour,round.wMinute,round.wSecond)!=(year,month,day,hour,min,sec){return None}
    let ticks=(u64::from(ft.dwHighDateTime)<<32)|u64::from(ft.dwLowDateTime);
    let micros=s[15..21].parse::<u64>().ok()?.checked_mul(10)?;
    let offset=u64::from(n(22,25)?).checked_mul(60*10_000_000)?;
    let ticks=ticks.checked_add(micros)?;
    let ticks=if b[21]==b'+'{ticks.checked_sub(offset)?}else{ticks.checked_add(offset)?};
    let ft=FILETIME{dwLowDateTime:ticks as u32,dwHighDateTime:(ticks>>32)as u32};
    if unsafe{FileTimeToSystemTime(&ft,&mut round)}==0||round.wYear>9999{return None}
    Some((ticks,format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC",round.wYear,round.wMonth,round.wDay,round.wHour,round.wMinute,round.wSecond)))
}
#[derive(Clone,Debug,PartialEq,Eq)]
struct Shadow{id:String,volume:String,device:String,date:String}
struct Query{shadows:Vec<Shadow>,unreadable:usize}
fn query(volume:&str)->Result<Query,String>{
    let _com=Com::init()?;
    unsafe{
        let loc:IWbemLocator=CoCreateInstance(&WbemLocator,None,CLSCTX_INPROC_SERVER).map_err(|e|format!("WMI locator unavailable: {e}"))?;
        // Local namespace, current caller; WBEM_FLAG_CONNECT_USE_MAX_WAIT.
        let svc=loc.ConnectServer(&BSTR::from(r"ROOT\CIMV2"),&BSTR::new(),&BSTR::new(),&BSTR::new(),128,&BSTR::new(),None)
            .map_err(|e|format!("WMI connection unavailable: {e}"))?;
        CoSetProxyBlanket(&svc,RPC_C_AUTHN_WINNT,RPC_C_AUTHZ_NONE,None,RPC_C_AUTHN_LEVEL_CALL,RPC_C_IMP_LEVEL_IMPERSONATE,None,EOAC_NONE)
            .map_err(|e|format!("WMI authorization unavailable: {e}"))?;
        let en=svc.ExecQuery(&BSTR::from("WQL"),&BSTR::from("SELECT ID, VolumeName, DeviceObject, InstallDate, ClientAccessible FROM Win32_ShadowCopy"),
            WBEM_FLAG_FORWARD_ONLY|WBEM_FLAG_RETURN_IMMEDIATELY,None).map_err(|e|format!("VSS snapshot query unavailable: {e}"))?;
        let mut out=Query{shadows:Vec::new(),unreadable:0};
        let start=Instant::now();
        let mut count=0usize;
        loop{
            if start.elapsed()>Duration::from_secs(20){return Err("Snapshot enumeration timed out; results may be incomplete.".into())}
            let mut objects=[None];let mut n=0;
            let hr=en.Next(1000,&mut objects,&mut n);
            hr.ok().map_err(|e|format!("Snapshot enumeration failed: {e}"))?;
            if n==0{
                if hr.0==1{return Ok(out)} // WBEM_S_FALSE: end of enumeration
                if hr.0==0x0004_0004{continue} // WBEM_S_TIMEDOUT
                return Err(format!("Incomplete snapshot enumeration (0x{:08X}).",hr.0))
            }
            count+=1;if count>MAX_SNAPSHOTS{return Err("Snapshot enumeration exceeded its safe limit.".into())}
            let Some(o)=objects[0].take()else{return Err("Invalid WMI snapshot record.".into())};
            let readable=(||->Result<Option<Shadow>,String>{
                let v=wmi_text(&o,"VolumeName")?;
                if !volume_equal(&v,volume)||!wmi_bool(&o,"ClientAccessible")?{return Ok(None)}
                let id=wmi_text(&o,"ID")?;let dev=wmi_text(&o,"DeviceObject")?;
                if !guid(&id)||!device(&dev){return Err("Unsupported snapshot identity or device.".into())}
                let date=wmi_text(&o,"InstallDate").unwrap_or_default();
                Ok(Some(Shadow{id,volume:v,device:dev,date}))
            })();
            match readable{Ok(Some(s))=>out.shadows.push(s),Ok(None)=>{},Err(_)=>out.unreadable+=1}
        }
    }
}
fn matching_shadow(a:&Shadow,b:&Shadow)->bool{a.id.eq_ignore_ascii_case(&b.id)&&volume_equal(&a.volume,&b.volume)&&a.device==b.device&&a.date==b.date}

#[derive(Debug)]
enum Probe{Missing,Unavailable(String)}
fn snapshot_open(shadow:&Shadow,target:&Target,read:bool)->Result<(File,Stamp),Probe>{
    if !device(&shadow.device)||!volume_equal(&shadow.volume,&target.volume){return Err(Probe::Unavailable("Snapshot volume mismatch.".into()))}
    let mut path=PathBuf::from(format!("{}\\",shadow.device));
    // A VSS namespace is read-only here; reject all intermediate reparse points,
    // including folders that may no longer be links in the live filesystem.
    for (i,p) in target.parts.iter().enumerate(){
        if !valid_component(p){return Err(Probe::Unavailable("Unsupported path component.".into()))}
        path.push(p);
        let last=i+1==target.parts.len();
        let f=if last&&read{
            OpenOptions::new().read(true).share_mode(FILE_SHARE_READ)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(&path)
        }else{open_attr(&path)};
        let f=f.map_err(|e|if matches!(e.raw_os_error(),Some(2|3)){Probe::Missing}else{Probe::Unavailable(format!("Snapshot path unavailable: {e}"))})?;
        let st=stamp(&f).map_err(Probe::Unavailable)?;
        if !last&&!st.dir(){return Err(Probe::Missing)}
        if last{
            if st.dir()!=target.stamp.dir(){return Err(Probe::Missing)}
            // Additional NT device check: no followed link may escape to the live volume.
            let expected=shadow.device.strip_prefix(r"\\?\GLOBALROOT").unwrap();
            let actual=final_path(&f,2).map_err(Probe::Unavailable)?;
            if !actual.strip_prefix(expected).is_some_and(|rest|rest.starts_with('\\')){
                return Err(Probe::Unavailable("Cannot verify the snapshot device of the file handle.".into()))
            }
            return Ok((f,st))
        }
    }
    Err(Probe::Unavailable("Missing relative snapshot path.".into()))
}
#[derive(Clone,Debug)]
pub(super) struct Version{shadow:Shadow,stamp:Stamp}
impl Version{
    pub(super) fn date(&self)->String{dmtf(&self.shadow.date).map_or("Unknown snapshot date".into(),|x|x.1)}
    pub(super) fn size(&self)->String{if self.stamp.dir(){"Folder".into()}else{super::bytes(self.stamp.bytes)}}
    pub(super) fn is_folder(&self)->bool{self.stamp.dir()}
    pub(super) fn exportable(&self)->bool{(self.stamp.dir()||self.stamp.bytes<=MAX_EXPORT)&&self.stamp.attrs&UNSUPPORTED_FILE==0}
    pub(super) fn suggested_name(&self,path:&Path)->String{
        let date=dmtf(&self.shadow.date).map(|x|x.1[..19].replace(['-',':',' '],"")).unwrap_or_else(||"unknown-date".into());
        let stem=if self.stamp.dir(){path.file_name()}else{path.file_stem()}.and_then(|s|s.to_str()).unwrap_or("Item");
        let ext=(!self.stamp.dir()).then(||path.extension()).flatten().and_then(|s|s.to_str()).filter(|s|s.encode_utf16().count()<=24).map_or(String::new(),|s|format!(".{s}"));
        let candidate=format!("{stem}.previous-{date}{ext}");
        if valid_name(&candidate){candidate}else{format!("Previous-version-{date}")}
    }
}
pub(super) fn valid_name(s:&str)->bool{valid_component(s)&&s.encode_utf16().count()<=180}
#[derive(Clone,Debug)]
pub(super) struct Inspection{pub(super) target:Target,pub(super) versions:Vec<Version>,unavailable:usize,missing:usize,candidates:usize,diagnostic:Option<String>}
impl Inspection{
    pub(super) fn rows(&self)->Rows{
        let mut rows=vec![
            row("VSS versions",self.versions.len().to_string()),
            row("VSS scope",format!("{} matching client-accessible snapshots",self.candidates)),
            row("Unavailable",if self.unavailable==0{"None reported".into()}else{format!("{} unreadable; {}",self.unavailable,self.diagnostic.as_deref().unwrap_or("results partial"))}),
            row("Not present",format!("{} paths missing or different type",self.missing)),
        ];
        rows.extend(self.versions.iter().map(|v|row(&v.date(),if v.stamp.dir(){if v.exportable(){"Folder · bounded copy".into()}else{"Folder · list only".into()}}else if v.exportable(){crate::size_text(v.stamp.bytes)}else{format!("{} · list only",crate::size_text(v.stamp.bytes))})));
        rows
    }
    pub(super) fn export_row(&self,row:usize)->Option<usize>{let i=row.checked_sub(4)?;self.versions.get(i)?.exportable().then_some(i)}
}
pub(super) fn inspect(path:&Path)->Result<Inspection,String>{
    let(target,_file,_locks)=target(path)?;
    let records=query(&target.volume)?;
    let mut info=Inspection{target,versions:Vec::new(),unavailable:records.unreadable,missing:0,candidates:records.shadows.len(),
        diagnostic:(records.unreadable>0).then(||"WMI record unavailable".into())};
    for shadow in records.shadows{
        match snapshot_open(&shadow,&info.target,false){
            Ok((_f,stamp))=>info.versions.push(Version{shadow,stamp}),
            Err(Probe::Missing)=>info.missing+=1,
            Err(Probe::Unavailable(e))=>{info.unavailable+=1;if info.diagnostic.is_none(){info.diagnostic=Some(e)}},
        }
    }
    info.versions.sort_by_key(|v|std::cmp::Reverse(dmtf(&v.shadow.date).map_or(0,|x|x.0)));
    Ok(info)
}
// Stream inspection on an opened ordinary NTFS file. Never silently discard ADS.
fn only_primary_stream(file:&File,size:u64)->bool{
    let mut buf=[0u64;512];
    if unsafe{GetFileInformationByHandleEx(file.as_raw_handle(),FileStreamInfo,buf.as_mut_ptr().cast(),4096)}==0{return false}
    let info=unsafe{&*buf.as_ptr().cast::<FILE_STREAM_INFO>()};
    let unnamed:Vec<u16>="::$DATA".encode_utf16().collect();
    let offset=std::mem::offset_of!(FILE_STREAM_INFO,StreamName);
    if info.NextEntryOffset!=0||info.StreamNameLength as usize!=unnamed.len()*2||info.StreamSize<0||info.StreamSize as u64!=size||offset+unnamed.len()*2>4096{return false}
    let name=unsafe{std::slice::from_raw_parts(buf.as_ptr().cast::<u8>().add(offset).cast::<u16>(),unnamed.len())};
    name==unnamed.as_slice()
}
fn compare(left:&mut File,right:&mut File,size:u64)->io::Result<()>{
    left.seek(SeekFrom::Start(0))?;right.seek(SeekFrom::Start(0))?;
    let mut a=vec![0u8;256*1024];let mut b=vec![0u8;256*1024];let mut remaining=size;
    while remaining!=0{
        let n=remaining.min(a.len()as u64)as usize;
        left.read_exact(&mut a[..n])?;right.read_exact(&mut b[..n])?;
        if a[..n]!=b[..n]{return Err(io::ErrorKind::InvalidData.into())}
        remaining-=n as u64;
    }
    if left.read(&mut a[..1])?!=0||right.read(&mut b[..1])?!=0{return Err(io::ErrorKind::InvalidData.into())}
    Ok(())
}
fn stage(parent:&Path)->Result<(File,PathBuf),String>{
    use std::sync::atomic::{AtomicU32,Ordering};
    static NEXT:AtomicU32=AtomicU32::new(1);
    for _ in 0..32{
        let name=format!(".winrust-previous-{}-{}.partial",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed));
        let path=parent.join(name);
        match OpenOptions::new().read(true).write(true).create_new(true).access_mode(GENERIC_READ|GENERIC_WRITE|DELETE)
            .share_mode(FILE_SHARE_READ).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(&path){
            Ok(file)=>return Ok((file,path)),
            Err(e)if e.kind()==io::ErrorKind::AlreadyExists=>continue,
            Err(e)=>return Err(format!("Cannot create a new staging file: {e}")),
        }
    }
    Err("Cannot reserve a unique staging file.".into())
}
// Same verified open destination handle; Windows performs the no-replace check
// atomically at rename time. A conflicting destination is never overwritten.
fn publish(file:&File,target:&Path)->io::Result<()>{
    let wide=crate::longpath::wide(target);
    let offset=std::mem::offset_of!(FILE_RENAME_INFO,FileName);
    let size=std::mem::size_of::<FILE_RENAME_INFO>()+wide.len()*2;
    let mut data=vec![0u64;size.div_ceil(8)];
    let info=data.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    unsafe{
        std::ptr::addr_of_mut!((*info).FileNameLength).write(((wide.len()-1)*2)as u32);
        std::ptr::copy_nonoverlapping(wide.as_ptr(),data.as_mut_ptr().cast::<u8>().add(offset).cast::<u16>(),wide.len());
        if SetFileInformationByHandle(file.as_raw_handle(),FileRenameInfo,data.as_ptr().cast(),size as u32)==0{return Err(io::Error::last_os_error())}
    }
    Ok(())
}
pub(super) fn export(path:&Path,inspection:&Inspection,version:&Version,name:&str)->Result<String,String>{
    if !valid_name(name)||!version.exportable(){return Err("Invalid name or unsupported snapshot item.".into())}
    let(current,_live,_locks)=target(path)?;
    if !same_target(&current,&inspection.target){return Err("Selected item changed. Refresh Previous Versions.".into())}
    let parent=current.path.parent().ok_or("Missing output folder.")?;
    let dest=parent.join(name);
    if current.path.file_name().and_then(|s|s.to_str()).is_some_and(|s|s.eq_ignore_ascii_case(name)){return Err("Choose a different name; the original is never overwritten.".into())}
    // A snapshot can disappear or its device number be reused. Re-enumerate
    // and require the same ID, volume, device and timestamp before opening.
    let records=query(&current.volume)?;
    let shadow=records.shadows.iter().find(|s|matching_shadow(s,&version.shadow)).ok_or("Snapshot is no longer available. Refresh.")?;
    let(mut source,st)=snapshot_open(shadow,&current,!version.stamp.dir()).map_err(|e|match e{Probe::Missing=>"Snapshot file no longer present.".into(),Probe::Unavailable(e)=>e})?;
    if st!=version.stamp||st.attrs&UNSUPPORTED_FILE!=0||(!st.dir()&&st.bytes>MAX_EXPORT){return Err("Snapshot file changed or is not eligible for export.".into())}
    if st.dir(){return folders::export(&current,shadow,&source,&st,&dest)}
    if !only_primary_stream(&source,st.bytes){return Err("Named streams or unsupported stream information; no copy created.".into())}
    // Recheck the provider after opening the exact verified snapshot handle.
    let check=query(&current.volume)?;
    if !check.shadows.iter().any(|s|matching_shadow(s,shadow)){return Err("Snapshot changed during review; no copy created.".into())}
    verified_copy(&mut source,&st,&dest)
}
// Shared no-replace publication. Callers keep verified source/destination
// parent handles alive and validate their source provider before this call.
pub(super) fn verified_copy(source:&mut File,st:&Stamp,dest:&Path)->Result<String,String>{
    if st.dir()||st.bytes>MAX_EXPORT||st.attrs&UNSUPPORTED_FILE!=0||stamp(source)?!=*st{
        return Err("Source changed or is not eligible for export.".into())
    }
    if !only_primary_stream(source,st.bytes){return Err("Named streams or unsupported stream information; no copy created.".into())}
    let parent=dest.parent().ok_or("Missing output folder.")?;
    source.seek(SeekFrom::Start(0)).map_err(|e|format!("Cannot read source: {e}"))?;
    let(mut output,partial)=stage(parent)?;
    let result=(||->io::Result<()>{
        if io::copy(&mut (&mut *source).take(st.bytes+1),&mut output)?!=st.bytes{return Err(io::ErrorKind::InvalidData.into())}
        output.sync_all()?;compare(source,&mut output,st.bytes)?;
        if stamp(source).map_err(io::Error::other)?!=*st||!only_primary_stream(source,st.bytes){return Err(io::ErrorKind::InvalidData.into())}
        publish(&output,dest)
    })();
    if let Err(e)=result{return Err(format!("Copy not published: {e}. Staging file may remain: {}. Original unchanged.",partial.display()))}
    let expected=stamp(&output).map_err(|e|format!("Copy published but verification failed: {e}. Review {}",dest.display()))?;
    drop(output);
    let actual=open_attr(dest).and_then(|f|stamp(&f).map_err(io::Error::other));
    if !actual.is_ok_and(|s|expected.same_object(&s)&&s.bytes==st.bytes){return Err(format!("Copy published but target could not be verified. Review {}.",dest.display()))}
    Ok(format!("Verified copy saved: {}",dest.display()))
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn paths_are_bounded_to_exact_snapshot_and_volume(){
        let id="{12345678-1234-5678-90ab-1234567890ab}";
        assert!(guid(id));
        let(v,parts)=volume_path(&format!(r"\\?\Volume{id}\Folder\file.txt")).unwrap();
        assert!(volume_equal(&v,&format!(r"\\?\Volume{id}\")));
        assert_eq!(parts,["Folder","file.txt"]);
        assert!(volume_path(&format!(r"\\?\Volume{id}\..\file.txt")).is_none());
        assert!(device(r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy42"));
        assert!(!device(r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy42\.."));
        assert!(!device(r"\\?\C:\"));
        for bad in ["","..","a/b","a:b","COM1.txt","a.","a "]{assert!(!valid_name(bad),"{bad}")}
    }
    #[test]fn timestamps_sort_in_utc_without_guessing(){
        let a=dmtf("20261219090000.000000+420").unwrap();
        let b=dmtf("20261219020000.000000+000").unwrap();
        assert_eq!(a,b);assert_eq!(a.1,"2026-12-19 02:00:00 UTC");
        assert!(dmtf("20260229090000.000000+000").is_none());
        assert!(dmtf("20261219090000.000000+***").is_none());
    }
    #[test]fn verified_copy_publication_never_replaces_existing_destination(){
        let root=std::env::temp_dir().join(format!("wr-prev-copy-{}",std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let existing=root.join("existing.txt");std::fs::write(&existing,b"existing").unwrap();
        let source=root.join("source.txt");std::fs::write(&source,b"snapshot bytes").unwrap();
        let mut read=File::open(&source).unwrap();
        let(mut out,partial)=stage(&root).unwrap();
        let size=io::copy(&mut read,&mut out).unwrap();
        out.sync_all().unwrap();compare(&mut read,&mut out,size).unwrap();
        assert!(publish(&out,&existing).is_err());
        let new=root.join("new.txt");publish(&out,&new).unwrap();drop(out);
        assert!(!partial.exists());
        assert_eq!(std::fs::read(&existing).unwrap(),b"existing");
        assert_eq!(std::fs::read(&source).unwrap(),b"snapshot bytes");
        assert_eq!(std::fs::read(&new).unwrap(),b"snapshot bytes");
        drop(read);std::fs::remove_dir_all(root).unwrap();
    }
    #[test]fn shared_verified_copy_refuses_stale_source_and_named_streams(){
        let root=std::env::temp_dir().join(format!("wr-prev-verified-{}",std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let source=root.join("source.txt");let dest=root.join("copy.txt");
        std::fs::write(&source,b"old").unwrap();
        let before={let f=File::open(&source).unwrap();stamp(&f).unwrap()};
        std::fs::write(&source,b"changed data").unwrap();
        let mut f=OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(&source).unwrap();
        assert!(verified_copy(&mut f,&before,&dest).is_err());assert!(!dest.exists());
        let current=stamp(&f).unwrap();
        verified_copy(&mut f,&current,&dest).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(),b"changed data");assert_eq!(std::fs::read(&source).unwrap(),b"changed data");
        assert!(verified_copy(&mut f,&current,&dest).is_err());
        drop(f);
        // NTFS alternate stream must not be silently omitted.
        let stream=source.with_file_name("source.txt:extra");
        std::fs::write(&stream,b"extra data").unwrap();
        let mut f=OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(&source).unwrap();
        let current=stamp(&f).unwrap();let other=root.join("other.txt");
        assert!(verified_copy(&mut f,&current,&other).is_err());assert!(!other.exists());
        drop(f);std::fs::remove_dir_all(root).unwrap();
    }

}
