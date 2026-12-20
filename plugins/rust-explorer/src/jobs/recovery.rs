//! Inspect and recover retained transfer files. Mutating operations require an
//! explicit frozen review and never execute the paths from recovery plans.
//! Recovery plans are untrusted display hints, NEVER instructions or targets.
use super::{fixed_path,queue_dir,replace_stamp,replace_stamp_handle,QueueDir,ReplaceStamp};
use std::{collections::HashMap,fs::{self,File,OpenOptions},io::{self,BufRead,BufReader,Read,Seek,SeekFrom,Write},os::windows::{fs::OpenOptionsExt,io::AsRawHandle},path::{Component,Path,PathBuf,Prefix},sync::{Arc,Mutex,atomic::{AtomicBool,AtomicIsize,AtomicUsize,Ordering::Relaxed}},time::Instant};
use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle,BY_HANDLE_FILE_INFORMATION,FILE_FLAG_BACKUP_SEMANTICS,FILE_FLAG_OPEN_REPARSE_POINT,FILE_READ_ATTRIBUTES,FILE_SHARE_READ,FILE_SHARE_WRITE};
use winrust_ui::{core::App,frame::{Button,Cx,Frame,Id,Mods},gfx::{Align,Canvas,Font,Rect},widgets::{button::{button,Kind},field::{self,FieldStyle},field_model::{Ev,TextField},look},window::{Options,run}};

const REPLACEMENT:&str="WinRust replacement backup";
const ORIGINAL:&str="WinRust cross-volume source backup";
const LIMIT:usize=100_000;
const ROWS:usize=6;
const SEARCH:Id=20;const TARGET:Id=30;const PREV:Id=22;const NEXT:Id=23;
const CLOSE:Id=24;const COPY:Id=25;const PLAN:Id=26;const ROW:Id=40;
const RESTORE:Id=27;const CLEANUP:Id=28;const CONFIRM:Id=29;const BACK:Id=31;const HINT:Id=32;
const EXPORT:Id=33;const EXPORT_CONFIRM:Id=34;const STOP:Id=35;
const COMPLETE:u32=0x8000+79;
const EXPORT_PROGRESS:u32=0x8000+80;
const EXPORT_LIMIT:usize=16;
const EXPORT_MAP:&str="WinRust recovery export.txt";
static ACTIVE:AtomicBool=AtomicBool::new(false);
static ACTIVE_HWND:AtomicIsize=AtomicIsize::new(0);
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum RootKind{Replacement,Original}
fn root_kind(path:&Path)->Option<RootKind>{
    let name=path.file_name()?.to_str()?;
    for (base,kind) in [(REPLACEMENT,RootKind::Replacement),(ORIGINAL,RootKind::Original)]{
        if name.eq_ignore_ascii_case(base){return Some(kind)}
        let lower=name.to_ascii_lowercase();
        let base=base.to_ascii_lowercase();
        if let Some(n)=lower.strip_prefix(base.as_str()).and_then(|s|s.strip_prefix(" (")).and_then(|s|s.strip_suffix(')')){
            if n.parse::<usize>().ok().is_some_and(|n| (2..=10_000).contains(&n)){return Some(kind)}
        }
    }
    None
}
pub(super) fn safe_name(s:&str)->bool{
    if s.is_empty()||s.ends_with(['.',' '])||s.chars().any(|c|c<' '||"<>:\"/\\|?*".contains(c)){return false}
    let stem=s.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    !matches!(stem.as_str(),"CON"|"PRN"|"AUX"|"NUL"|"CONIN$"|"CONOUT$")
        &&!["COM","LPT"].iter().any(|p|stem.strip_prefix(*p).is_some_and(|s|matches!(s,"1"|"2"|"3"|"4"|"5"|"6"|"7"|"8"|"9"|"¹"|"²"|"³")))
}
fn safe_path(path:&Path)->bool{
    path.is_absolute()&&fixed_path(path)&&matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)|Prefix::VerbatimDisk(_)))&&path.components().all(|c|match c{
        Component::Prefix(_)|Component::RootDir=>true,
        Component::Normal(s)=>s.to_str().is_some_and(safe_name),
        _=>false,
    })
}
fn err(s:&str)->String{s.to_owned()}

/// Hold directory handles without delete sharing from the root down.
/// Refuse junctions/symlinks anywhere along the path, not only at its leaf.
fn lock_dirs(path:&Path)->Result<Vec<File>,String>{
    if !safe_path(path){return Err(err("Only ordinary local fixed-disk paths are supported."))}
    let chain:Vec<_>=path.ancestors().filter(|p|p.is_absolute()).collect();
    let mut locks=Vec::with_capacity(chain.len());
    for dir in chain.into_iter().rev(){
        let f=OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES).share_mode(FILE_SHARE_READ|FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS|FILE_FLAG_OPEN_REPARSE_POINT).open(dir)
            .map_err(|e|format!("Cannot lock folder {}: {e}",dir.display()))?;
        let mut info:BY_HANDLE_FILE_INFORMATION=unsafe{std::mem::zeroed()};
        if unsafe{GetFileInformationByHandle(f.as_raw_handle(),&mut info)}==0||info.dwFileAttributes&16==0||info.dwFileAttributes&0x400!=0{
            return Err(format!("Not an ordinary folder: {}",dir.display()))
        }
        locks.push(f);
    }
    Ok(locks)
}
fn open_locked(path:&Path)->io::Result<File>{
    OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(path)
}
fn plan_path(root:&Path,kind:RootKind)->PathBuf{
    root.join(if kind==RootKind::Original{"Cross-volume move plan.txt"}else{"Recovery plan.txt"})
}
/// Cap hint parsing; maps can be incomplete after a crash. Never trust the
/// mapped name as a filesystem path to open, create, move, or delete.
fn hints(plan:&Path)->HashMap<String,String>{
    let mut result=HashMap::new();
    let Ok(file)=open_locked(plan)else{return result};
    if replace_stamp_handle(&file).is_none(){return result}
    let mut input=BufReader::new(file.take(64*1024*1024));
    let mut line=String::new();
    let mut source=String::new();let mut dest=String::new();
    loop{
        line.clear();
        // Limit allocations even for a malicious/malformed one-line plan.
        let Ok(n)=(&mut input).take(64*1024).read_line(&mut line)else{break};
        if n==0||!line.ends_with('\n'){break}
        let line=line.trim_end_matches(['\r','\n']);
        if let Some(s)=line.strip_prefix("Source: ").or_else(||line.strip_prefix("Original source: ")){
            source=s.to_owned();dest.clear();
        }else if let Some(s)=line.strip_prefix("Destination: "){dest=s.to_owned();}
        else if let Some(s)=line.strip_prefix("Previous destination: "){
            if !dest.is_empty()&&result.len()<LIMIT{result.insert(s.to_owned(),dest.clone());}
        }else if let Some(s)=line.strip_prefix("Staged incoming: ").or_else(||line.strip_prefix("Staged copy: ")).or_else(||line.strip_prefix("Retained original: ")){
            if !source.is_empty()&&result.len()<LIMIT{result.insert(s.to_owned(),source.clone());}
        }
    }
    result
}

#[derive(Clone,Debug)]
struct Entry{path:PathBuf,root:PathBuf,root_id:QueueDir,parent_id:QueueDir,plan:PathBuf,kind:&'static str,stamp:ReplaceStamp,hint:String}
struct Catalog{entries:Vec<Entry>,omitted:usize,truncated:bool,roots:usize}
fn scan(dir:&Path)->Result<Catalog,String>{
    let _dirs=lock_dirs(dir)?;
    let mut roots=Vec::new();
    if let Some(kind)=root_kind(dir){roots.push((dir.to_path_buf(),kind));}
    else if let Some((parent,kind))=dir.parent().and_then(|p|root_kind(p).map(|k|(p,k))) {
        roots.push((parent.to_path_buf(),kind));
    }else{
        for f in fs::read_dir(dir).map_err(|e|e.to_string())?{
            let f=f.map_err(|e|e.to_string())?;
            if let Some(kind)=root_kind(&f.path()){roots.push((f.path(),kind));}
        }
    }
    roots.sort_by(|a,b|a.0.cmp(&b.0));
    let mut result=Catalog{entries:Vec::new(),omitted:0,truncated:false,roots:0};
    for (root,kind) in roots{
        let Ok(_root_locks)=lock_dirs(&root)else{result.omitted+=1;continue};
        let Some(root_id)=queue_dir(&root)else{result.omitted+=1;continue};
        let plan=plan_path(&root,kind);
        // Also show incomplete staging after a failed plan write. Plans
        // need not exist; no action is ever inferred from their contents.
        let map=hints(&plan);
        result.roots+=1;
        let groups=if kind==RootKind::Original{vec![(root.clone(),"Retained original")]}else{
            vec![(root.join("previous"),"Previous destination"),(root.join("incoming"),"Staged incoming")]
        };
        for (folder,label) in groups{
            let Ok(_locks)=lock_dirs(&folder)else{result.omitted+=1;continue};
            let Some(parent_id)=queue_dir(&folder)else{result.omitted+=1;continue};
            let Ok(files)=fs::read_dir(&folder)else{result.omitted+=1;continue};
            for f in files{
                if result.entries.len()>=LIMIT{result.truncated=true;return Ok(result)}
                let Ok(f)=f else{result.omitted+=1;continue};
                let path=f.path();
                if kind==RootKind::Original{
                    let numbered=path.file_name().and_then(|n|n.to_str()).and_then(|s|s.strip_suffix(".file"))
                        .is_some_and(|s|s.len()>=4&&s.bytes().all(|c|c.is_ascii_digit()));
                    if !numbered{continue}
                }
                if !safe_path(&path){result.omitted+=1;continue}
                let Some(stamp)=replace_stamp(&path)else{result.omitted+=1;continue};
                let hint=map.get(&path.display().to_string()).cloned().unwrap_or_default();
                result.entries.push(Entry{path,root:root.clone(),root_id:root_id.clone(),parent_id:parent_id.clone(),plan:plan.clone(),kind:label,stamp,hint});
            }
        }
    }
    result.entries.sort_by(|a,b|a.path.cmp(&b.path));
    Ok(result)
}

/// Check both the spelling of the user's path and the actual parent folder.
/// A DOS short name for a recovery folder must not bypass the exclusion.
fn outside_path(path:&Path)->bool{
    safe_path(path)&&path.file_name().is_some()&&!path.ancestors().any(|p|root_kind(p).is_some())
}
pub(super) fn lock_external_parent(path:&Path)->Result<(Vec<File>,QueueDir),String>{
    if !outside_path(path){return Err(err("Enter an ordinary full file path outside recovery folders."))}
    let parent=path.parent().ok_or_else(||err("Missing parent folder."))?;
    let locks=lock_dirs(parent)?;
    let id=queue_dir(parent).ok_or_else(||err("Cannot verify parent folder."))?;
    if id.canonical.ancestors().any(|p|root_kind(p).is_some()){return Err(err("The path resolves inside a recovery folder."))}
    Ok((locks,id))
}
fn lock_entry_dirs(entry:&Entry)->Result<Vec<File>,String>{
    let parent=entry.path.parent().ok_or_else(||err("Missing backup folder."))?;
    let valid=match root_kind(&entry.root){
        Some(RootKind::Original)=>parent==entry.root.as_path(),
        Some(RootKind::Replacement)=>parent==entry.root.join("previous").as_path()||parent==entry.root.join("incoming").as_path(),
        None=>false,
    };
    if !valid||!safe_path(&entry.path){return Err(err("Invalid recovery entry."))}
    let locks=lock_dirs(parent)?;
    if queue_dir(&entry.root).as_ref()!=Some(&entry.root_id)||queue_dir(parent).as_ref()!=Some(&entry.parent_id){
        return Err(err("Recovery folder changed. Reopen Recovery Manager."))
    }
    Ok(locks)
}
fn checked_backup(entry:&Entry,mutating:bool)->Result<File,String>{
    use windows_sys::Win32::{Foundation::GENERIC_READ,Storage::FileSystem::DELETE};
    // For removal or rename keep DELETE plus read access on the very handle
    // we verified. Never release the handle and perform a pathname mutation.
    let f=if mutating{
        OpenOptions::new().read(true).access_mode(GENERIC_READ|DELETE).share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(&entry.path)
    }else{open_locked(&entry.path)}.map_err(|e|format!("Cannot lock backup: {e}"))?;
    if replace_stamp_handle(&f).as_ref()!=Some(&entry.stamp){return Err(err("Backup changed. Reopen Recovery Manager."))}
    Ok(f)
}
fn compare_primary(left:&mut File,right:&mut File,size:u64)->io::Result<()>{
    left.seek(SeekFrom::Start(0))?;right.seek(SeekFrom::Start(0))?;
    let mut a=vec![0u8;256*1024];let mut b=vec![0u8;256*1024];
    let mut remaining=size;
    while remaining!=0{
        let n=remaining.min(a.len() as u64) as usize;
        left.read_exact(&mut a[..n])?;right.read_exact(&mut b[..n])?;
        if a[..n]!=b[..n]{return Err(io::ErrorKind::InvalidData.into())}
        remaining-=n as u64;
    }
    if left.read(&mut a[..1])?!=0||right.read(&mut b[..1])?!=0{return Err(io::ErrorKind::InvalidData.into())}
    Ok(())
}
fn recover(entry:&Entry,target:&Path,reviewed_parent:&QueueDir)->Result<CopyMetadata,String>{
    let _source_dirs=lock_entry_dirs(entry)?;
    let (_target_dirs,target_id)=lock_external_parent(target)?;
    if &target_id!=reviewed_parent{return Err(err("Destination folder changed. Review the recovery again."))}

    let mut source=checked_backup(entry,false)?;
    let dest_ntfs=_target_dirs.last().is_some_and(super::cut_ntfs);
    let mut streams=PreparedStreams::capture(&source,&entry.path,entry.stamp.size,dest_ntfs)?;
    copy_verified(&mut source,entry.stamp.size,target,&mut streams)
}
// Preserve only creation and modification time, never access time (reads
// themselves can change it). A successful primary data copy stays usable
// even on filesystems that cannot preserve these timestamps exactly.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
struct CopyTimes{created:u64,modified:u64}
impl CopyTimes{
    fn read(file:&File)->Option<Self>{
        use windows_sys::Win32::Foundation::FILETIME;
        let mut info:BY_HANDLE_FILE_INFORMATION=unsafe{std::mem::zeroed()};
        if unsafe{GetFileInformationByHandle(file.as_raw_handle(),&mut info)}==0{return None}
        let ticks=|ft:FILETIME|(u64::from(ft.dwHighDateTime)<<32)|u64::from(ft.dwLowDateTime);
        let times=Self{created:ticks(info.ftCreationTime),modified:ticks(info.ftLastWriteTime)};
        // Zero and all-ones FILETIME values have special meanings to
        // SetFileTime; never use them as literal recovered timestamps.
        if [times.created,times.modified].iter().any(|&t|t==0||t==u64::MAX){None}else{Some(times)}
    }
    fn apply(self,file:&File)->bool{
        use windows_sys::Win32::{Foundation::FILETIME,Storage::FileSystem::SetFileTime};
        let ft=|t:u64|FILETIME{dwLowDateTime:t as u32,dwHighDateTime:(t>>32) as u32};
        if [self.created,self.modified].iter().any(|&t|t==0||t==u64::MAX){return false}
        let created=ft(self.created);let modified=ft(self.modified);
        // Only called for a newly created output by the copy path.
        // Do not edit the original backup or an existing destination.
        if unsafe{SetFileTime(file.as_raw_handle(),&created,std::ptr::null(),&modified)}==0{return false}
        file.sync_all().is_ok()&&Self::read(file)==Some(self)
    }
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum CopyTimeStatus{Matched,NotVerified}
impl CopyTimeStatus{
    fn report(self)->&'static str{
        match self{Self::Matched=>"creation/modified times matched on copy handle",Self::NotVerified=>"creation/modified times not verified"}
    }
}
// Only these ordinary flags can be safely applied by this copy-out path.
// Never copy readonly/system, storage, sparse, compression or encryption
// flags as if they were equivalent to actual filesystem state.
const COPY_FLAGS:u32=0x2|0x20|0x2000; // hidden, archive, not content indexed
const NORMAL_FLAG:u32=0x80;
const ENCRYPTED_FLAG:u32=0x4000;
fn copy_attributes(file:&File)->Option<u32>{
    let mut info:BY_HANDLE_FILE_INFORMATION=unsafe{std::mem::zeroed()};
    if unsafe{GetFileInformationByHandle(file.as_raw_handle(),&mut info)}==0{None}else{Some(info.dwFileAttributes)}
}
fn apply_copy_flags(file:&File,expected:u32)->bool{
    use windows_sys::Win32::Storage::FileSystem::{FILE_BASIC_INFO,FileBasicInfo,SetFileInformationByHandle};
    if expected&!COPY_FLAGS!=0{return false}
    let Some(current)=copy_attributes(file)else{return false};
    if current&COPY_FLAGS==expected{return true}
    // Do not clear or rewrite attributes outside the supported ordinary
    // subset, including inherited compression/encryption on the output.
    if current&!(COPY_FLAGS|NORMAL_FLAG)!=0{return false}
    // Zero times leave them untouched. NORMAL alone clears basic flags.
    let mut basic:FILE_BASIC_INFO=unsafe{std::mem::zeroed()};
    basic.FileAttributes=if expected==0{NORMAL_FLAG}else{expected};
    if unsafe{SetFileInformationByHandle(file.as_raw_handle(),FileBasicInfo,(&basic as *const FILE_BASIC_INFO).cast(),std::mem::size_of::<FILE_BASIC_INFO>() as u32)}==0{return false}
    file.sync_all().is_ok()&&copy_attributes(file).is_some_and(|a|a&COPY_FLAGS==expected)
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
struct CopyMetadata{times:CopyTimeStatus,flags_matched:bool,streams:StreamCopyStatus}
impl CopyMetadata{
    fn report(self)->String{
        format!("{} | {} | {}",self.times.report(),
            if self.flags_matched{"hidden/archive/not-indexed flags matched"}else{"basic flags not verified"},self.streams.report())
    }
    fn single_message(self)->String{
        format!("Data OK · dates {} · flags {} · {} · backup kept",
            if self.times==CopyTimeStatus::Matched{"OK"}else{"unverified"},
            if self.flags_matched{"OK"}else{"unverified"},self.streams.short())
    }
}
fn copy_verified(source:&mut File,size:u64,target:&Path,streams:&mut PreparedStreams)->Result<CopyMetadata,String>{
    let times=CopyTimes::read(source);
    let attrs=copy_attributes(source).ok_or_else(||err("Source attributes could not be checked. Backup kept."))?;
    if attrs&ENCRYPTED_FLAG!=0{return Err(err("Encrypted backup: use Restore original or explicit Windows review. Copy-out could lose encryption."))}
    streams.check_source(source,size)?;
    // create_new is the overwrite gate, not a separate existence check.
    let mut dest=OpenOptions::new().read(true).write(true).create_new(true).share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(target).map_err(|e|format!("Cannot create a NEW file: {e}"))?;
    // Copy named streams before primary data. If ADS creation/verification
    // fails, the partial new file has no exported primary payload.
    let _output_stream_locks=streams.copy_into(&dest,target,source,size)
        .map_err(|e|format!("Stream copy incomplete: {e}. A new partial file may remain; original backup kept."))?;
    let copy=(||->io::Result<()>{
        if io::copy(source,&mut dest)?!=size{return Err(io::ErrorKind::InvalidData.into())}
        dest.sync_all()?;
        compare_primary(source,&mut dest,size)
    })();
    // On uncertain failure retain the partial new file and the original;
    // never delete by pathname or claim a complete copy.
    copy.map_err(|e|format!("Copy incomplete: {e}. A partial new file may remain; original backup unchanged."))?;
    // Source and output are still held by the same verified handles.
    // A timestamp mismatch is distinct from a failed primary-data copy.
    let flags=attrs&COPY_FLAGS;
    let flags_applied=copy_attributes(source).is_some_and(|a|a&COPY_FLAGS==flags)&&apply_copy_flags(&dest,flags);
    let status=match times{
        Some(expected) if CopyTimes::read(source)==Some(expected)&&expected.apply(&dest)=>CopyTimeStatus::Matched,
        _=>CopyTimeStatus::NotVerified,
    };
    // The source and reopened destination stream handles are still held.
    // A changed/unavailable final catalog is not a verified copy.
    streams.check_source(source,size)?;
    streams.check_output(&dest,size)?;
    let flags_matched=flags_applied&&copy_attributes(&dest).is_some_and(|a|a&COPY_FLAGS==flags);
    Ok(CopyMetadata{times:status,flags_matched,streams:streams.status()})
}

fn export_name(i:usize)->String{format!("Recovered {:04}.file",i+1)}
#[derive(Clone)]
struct ExportPlan{items:Vec<Entry>,folder:PathBuf,id:QueueDir}
impl ExportPlan{
    fn capture(items:Vec<Entry>,folder:PathBuf)->Result<Self,String>{
        if !(2..=EXPORT_LIMIT).contains(&items.len()){return Err(err("Filter to 2–16 backup files."))}
        if items.iter().any(|e|e.stamp.attributes&ENCRYPTED_FLAG!=0){return Err(err("Encrypted backup selected. Use Restore original or explicit Windows review."))}
        if review_lines(&folder).is_none()||items.iter().any(|e|review_lines(&e.path).is_none()){
            return Err(err("A reviewed path is too long. Recover individual copies instead."))
        }
        let (_locks,id)=lock_external_parent(&folder.join(EXPORT_MAP))?;
        let plan=Self{items,folder,id};plan.check_names()?;Ok(plan)
    }
    fn check_names(&self)->Result<(),String>{
        for name in std::iter::once(EXPORT_MAP.to_owned()).chain((0..self.items.len()).map(export_name)){
            if !super::destination_free(&self.folder.join(&name)){
                return Err(format!("Output exists or cannot be checked: {name}. Choose another folder."))
            }
        }
        Ok(())
    }
    // Lock and recheck all reviewed inputs before creating even the manifest.
    // A late collision still fails atomically at create_new. No cleanup or
    // rename of an existing file is ever attempted by this export.
    fn execute(&self,cancel:&AtomicBool,mut progress:impl FnMut(usize))->Result<usize,String>{
        let (_target_dirs,id)=lock_external_parent(&self.folder.join(EXPORT_MAP))?;
        if id!=self.id{return Err(err("Destination folder changed. Review the export again."))}
        let mut source_dirs=Vec::new();let mut sources=Vec::new();
        let dest_ntfs=_target_dirs.last().is_some_and(super::cut_ntfs);
        for item in &self.items{
            if cancel.load(Relaxed){return Ok(0)}
            source_dirs.push(lock_entry_dirs(item)?);
            let source=checked_backup(item,false)?;
            if copy_attributes(&source).is_none_or(|a|a&ENCRYPTED_FLAG!=0){return Err(err("Encrypted or unverified backup attributes. No export started."))}
            let streams=PreparedStreams::capture(&source,&item.path,item.stamp.size,dest_ntfs)?;
            sources.push((source,streams));
        }
        self.check_names()?;
        if cancel.load(Relaxed){return Ok(0)}
        let mut map=OpenOptions::new().write(true).create_new(true).share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(self.folder.join(EXPORT_MAP))
            .map_err(|e|format!("Cannot create new export list: {e}"))?;
        let planned=(||->io::Result<()>{
            writeln!(map,"WinRust recovery export — verified primary data and supported named streams; basic times/flags reported separately. Other metadata not copied. PLANNED is not proof of completion.")?;
            for (i,item) in self.items.iter().enumerate(){
                writeln!(map,"PLANNED {} <- {:?} | {} bytes | untrusted hint: {:?}",export_name(i),item.path,item.stamp.size,item.hint)?;
            }
            map.sync_all()
        })();
        planned.map_err(|e|format!("Cannot write export list: {e}. A partial list may remain; originals kept."))?;
        let mut done=0;
        for (i,(item,(source,streams))) in self.items.iter().zip(sources.iter_mut()).enumerate(){
            if cancel.load(Relaxed){break}
            let metadata=copy_verified(source,item.stamp.size,&self.folder.join(export_name(i)),streams)
                .map_err(|e|format!("{done}/{} verified. {e}",self.items.len()))?;
            done+=1;
            progress(done);
            writeln!(map,"VERIFIED {} | {}",export_name(i),metadata.report()).and_then(|_|map.sync_all())
                .map_err(|e|format!("{done}/{} copies verified, but export list update failed: {e}. Originals kept.",self.items.len()))?;
        }
        Ok(done)
    }
}

/// Same-volume restore moves the verified file object itself. This keeps its
/// identity and named streams rather than copying only primary-stream bytes.
/// FILE_RENAME_INFO with ReplaceIfExists=false makes collision refusal atomic.
fn restore_original(entry:&Entry,target:&Path,reviewed_parent:&QueueDir)->Result<(),String>{
    let _source_dirs=lock_entry_dirs(entry)?;
    let (_target_dirs,target_id)=lock_external_parent(target)?;
    if &target_id!=reviewed_parent{return Err(err("Destination folder changed. Review the restore again."))}

    if target_id.volume!=entry.stamp.volume{return Err(err("Restore original requires the same volume. Use Recover copy for another disk."))}
    if !super::destination_free(target){return Err(err("Target exists or cannot be checked. Choose a free name."))}
    let source=checked_backup(entry,true)?;
    rename_locked(&source,target).map_err(|e|format!("Restore refused: {e}"))?;
    drop(source);
    if replace_stamp(target).is_some_and(|s|s.volume==entry.stamp.volume&&s.index==entry.stamp.index&&s.size==entry.stamp.size&&s.write==entry.stamp.write){
        Ok(())
    }else{Err(err("Rename reported success but the target changed or could not be confirmed. Inspect both locations; no rollback was attempted."))}
}

/// Rename the verified, already-open file without replacing any name.
/// The caller holds both directory chains and the exclusive file handle.
pub(super) fn rename_locked(source:&File,target:&Path)->io::Result<()>{
    use windows_sys::Win32::Storage::FileSystem::{FILE_RENAME_INFO,FileRenameInfo,SetFileInformationByHandle};
    let wide=crate::longpath::wide(target);
    let offset=std::mem::offset_of!(FILE_RENAME_INFO,FileName);
    let size=std::mem::size_of::<FILE_RENAME_INFO>()+wide.len()*2;
    // Aligned variable-size FILE_RENAME_INFO. Zero flags mean NO replacement;
    // a null root handle means the explicitly entered absolute path.
    let mut data=vec![0u64;size.div_ceil(8)];
    let info=data.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    unsafe{
        std::ptr::addr_of_mut!((*info).FileNameLength).write(((wide.len()-1)*2) as u32);
        std::ptr::copy_nonoverlapping(wide.as_ptr(),data.as_mut_ptr().cast::<u8>().add(offset).cast::<u16>(),wide.len());
        if SetFileInformationByHandle(source.as_raw_handle(),FileRenameInfo,data.as_ptr().cast(),size as u32)==0{
            return Err(io::Error::last_os_error())
        }
    }
    Ok(())
}

/// Inspect FILE_STREAM_INFO on the actual handle, not path-derived guesses.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum StreamState{PrimaryOnly,Additional,Unavailable}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum StreamCopyStatus{PrimaryOnly,Preserved(usize),ProviderNoStreams}
impl StreamCopyStatus{
    fn report(self)->String{
        match self{
            Self::PrimaryOnly=>"source primary stream only at inspection".into(),
            Self::Preserved(n)=>format!("{n} named data streams copied and verified"),
            Self::ProviderNoStreams=>"source provider reports no named-stream support".into(),
        }
    }
    fn short(self)->String{
        match self{
            Self::PrimaryOnly=>"no extra streams".into(),Self::Preserved(n)=>format!("{n} ADS verified"),
            Self::ProviderNoStreams=>"no ADS support".into(),
        }
    }
}
#[derive(Clone,Debug,PartialEq,Eq,PartialOrd,Ord)]
struct StreamRecord{name:Vec<u16>,size:u64}
// FILE_STREAM_INFO: 4+4+8+8-byte fixed header, WCHAR name, 8-byte
// aligned next-entry offsets. Preserve exact spelling, bound the buffer,
// and require exactly one size-matched primary stream. Never use raw
// returned names as paths; a separate strict admission gate does that.
fn parse_stream_table(buf:&[u8],size:u64)->Option<Vec<StreamRecord>>{
    use windows_sys::Win32::Storage::FileSystem::FILE_STREAM_INFO;
    const HEADER:usize=std::mem::offset_of!(FILE_STREAM_INFO,StreamName);
    const PRIMARY:[u8;14]=[58,0,58,0,36,0,68,0,65,0,84,0,65,0];
    let mut offset=0usize;let mut primary=false;let mut extra=Vec::new();
    loop{
        let row=buf.get(offset..)?;
        if row.len()<HEADER{return None}
        let next=u32::from_le_bytes(row[0..4].try_into().ok()?) as usize;
        let len=u32::from_le_bytes(row[4..8].try_into().ok()?) as usize;
        let stream_size=i64::from_le_bytes(row[8..16].try_into().ok()?);
        let end=HEADER.checked_add(len)?;
        if len==0||len%2!=0||end>row.len()||stream_size<0{return None}
        if row[HEADER..end]==PRIMARY{
            if primary||stream_size as u64!=size{return None}
            primary=true;
        }else{
            let name=row[HEADER..end].chunks_exact(2).map(|pair|u16::from_le_bytes([pair[0],pair[1]])).collect();
            extra.push(StreamRecord{name,size:stream_size as u64});
        }
        if next==0{break}
        if next%8!=0||next<end||next>=row.len(){return None}
        offset+=next;
    }
    if !primary{return None}
    extra.sort();
    if extra.windows(2).any(|p|p[0].name==p[1].name){return None}
    Some(extra)
}
#[cfg(test)]
fn classify_stream_table(buf:&[u8],size:u64)->StreamState{
    match parse_stream_table(buf,size){
        Some(extra) if extra.is_empty()=>StreamState::PrimaryOnly,
        Some(_)=>StreamState::Additional,None=>StreamState::Unavailable,
    }
}
fn read_stream_table(file:&File,size:u64)->Option<Vec<StreamRecord>>{
    use windows_sys::Win32::Storage::FileSystem::{FileStreamInfo,GetFileInformationByHandleEx};
    let mut buf=[0u64;512];
    if unsafe{GetFileInformationByHandleEx(file.as_raw_handle(),FileStreamInfo,buf.as_mut_ptr().cast(),4096)}==0{return None}
    let bytes=unsafe{std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(),std::mem::size_of_val(&buf))};
    parse_stream_table(bytes,size)
}
fn inspect_streams(file:&File,size:u64)->StreamState{
    match read_stream_table(file,size){
        Some(extra) if extra.is_empty()=>StreamState::PrimaryOnly,
        Some(_)=>StreamState::Additional,None=>StreamState::Unavailable,
    }
}
/// Cleanup remains fail-closed for any extra or unverified streams.
pub(super) fn only_primary_stream(file:&File,size:u64)->bool{
    inspect_streams(file,size)==StreamState::PrimaryOnly
}
fn volume_named_streams(file:&File)->Option<bool>{
    use windows_sys::Win32::Storage::FileSystem::GetVolumeInformationByHandleW;
    let mut flags=0u32;
    let ok=unsafe{GetVolumeInformationByHandleW(file.as_raw_handle(),std::ptr::null_mut(),0,
        std::ptr::null_mut(),std::ptr::null_mut(),&mut flags,std::ptr::null_mut(),0)}!=0;
    ok.then_some(flags&0x0004_0000!=0) // FILE_NAMED_STREAMS
}
const ADS_LIMIT:usize=16;
const ADS_BYTES:u64=16*1024*1024;
fn eligible_stream_name(record:&StreamRecord)->Option<String>{
    let full=String::from_utf16(&record.name).ok()?;
    let name=full.strip_prefix(':')?.strip_suffix(":$DATA")?;
    if name.is_empty()||name.len()>128||name.starts_with('.')||name.ends_with('.')||
        !name.bytes().all(|c|c.is_ascii_alphanumeric()||matches!(c,b'.'|b'_'|b'-')){return None}
    Some(name.to_owned())
}
fn named_stream_path(base:&Path,name:&str)->PathBuf{
    let mut path=base.as_os_str().to_os_string();path.push(":");path.push(name);path.push(":$DATA");
    PathBuf::from(path)
}
fn stream_object_id(file:&File)->Option<(u32,u64)>{
    let mut i:BY_HANDLE_FILE_INFORMATION=unsafe{std::mem::zeroed()};
    if unsafe{GetFileInformationByHandle(file.as_raw_handle(),&mut i)}==0||i.nNumberOfLinks!=1||i.dwFileAttributes&0x400!=0{return None}
    let index=(u64::from(i.nFileIndexHigh)<<32)|u64::from(i.nFileIndexLow);
    (index!=0).then_some((i.dwVolumeSerialNumber,index))
}
fn admit_streams(records:&[StreamRecord])->Result<Vec<String>,String>{
    if records.len()>ADS_LIMIT{return Err(err("Too many named streams. Use Restore original or explicit Windows review."))}
    let mut names=Vec::with_capacity(records.len());let mut unique=std::collections::HashSet::new();let mut total=0u64;
    for record in records{
        let name=eligible_stream_name(record).ok_or_else(||err("Unsupported named stream spelling/type. Backup kept."))?;
        if !unique.insert(name.to_ascii_lowercase()){return Err(err("Ambiguous named stream names. Backup kept."))}
        total=total.checked_add(record.size).ok_or_else(||err("Named stream size overflow."))?;
        if total>ADS_BYTES{return Err(err("Named streams exceed 16 MiB. Use Restore original or explicit Windows review."))}
        names.push(name);
    }
    Ok(names)
}
struct LockedStream{name:String,size:u64,file:File}
struct PreparedStreams{table:Option<Vec<StreamRecord>>,named:Vec<LockedStream>}
impl PreparedStreams{
    // All source directory chains and primary handles are held by the
    // caller. Acquire every admitted ADS handle (read-only, denies write
    // and delete sharing) before creating any output.
    fn capture(source:&File,path:&Path,size:u64,dest_ntfs:bool)->Result<Self,String>{
        let table=read_stream_table(source,size);
        let Some(records)=table.as_ref()else{
            if volume_named_streams(source)==Some(false){return Ok(Self{table:None,named:Vec::new()})}
            return Err(err("Cannot verify source streams. Use Restore original or explicit Windows review."))
        };
        let names=admit_streams(records)?;
        if !names.is_empty()&&(!super::cut_ntfs(source)||!dest_ntfs){
            return Err(err("Named stream copy requires local NTFS source and destination. Backup kept."))
        }
        let id=stream_object_id(source).ok_or_else(||err("Cannot verify source file identity."))?;
        let mut named=Vec::new();
        for (record,name) in records.iter().zip(names){
            let file=open_locked(&named_stream_path(path,&name)).map_err(|e|format!("Cannot lock source named stream: {e}"))?;
            if stream_object_id(&file)!=Some(id){return Err(err("Named stream identity changed. Backup kept."))}
            named.push(LockedStream{name,size:record.size,file});
        }
        let prepared=Self{table,named};prepared.check_source(source,size)?;Ok(prepared)
    }
    fn check_source(&self,source:&File,size:u64)->Result<(),String>{
        let matches=match &self.table{
            Some(expected)=>read_stream_table(source,size).as_ref()==Some(expected),
            None=>volume_named_streams(source)==Some(false),
        };
        if !matches{return Err(err("Source stream table changed or became unavailable. Original backup kept; any new partial file is not verified."))}
        Ok(())
    }
    fn check_output(&self,dest:&File,size:u64)->Result<(),String>{
        let expected=self.table.as_deref().unwrap_or_default();
        let matches=match read_stream_table(dest,size){
            Some(actual)=>actual.as_slice()==expected,
            None=>expected.is_empty()&&volume_named_streams(dest)==Some(false),
        };
        if !matches{return Err(err("Output stream table mismatch. Original backup kept; new file is not verified."))}
        Ok(())
    }
    fn status(&self)->StreamCopyStatus{
        if !self.named.is_empty(){StreamCopyStatus::Preserved(self.named.len())}
        else if self.table.is_none(){StreamCopyStatus::ProviderNoStreams}
        else{StreamCopyStatus::PrimaryOnly}
    }
    fn copy_into(&mut self,dest:&File,target:&Path,source:&File,source_size:u64)->Result<Vec<File>,String>{
        if self.named.is_empty(){return Ok(Vec::new())}
        if !super::cut_ntfs(dest)||read_stream_table(dest,0).is_none_or(|v|!v.is_empty()){
            return Err(err("New output is not verified empty NTFS. No named data written."))
        }
        let id=stream_object_id(dest).ok_or_else(||err("Cannot verify new output identity."))?;
        let mut written=Vec::new();
        for item in &mut self.named{
            let path=named_stream_path(target,&item.name);
            let mut out=OpenOptions::new().read(true).write(true).create_new(true).share_mode(FILE_SHARE_READ)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(&path).map_err(|e|format!("Cannot create a NEW named stream: {e}"))?;
            if stream_object_id(&out)!=Some(id){return Err(err("Output stream identity mismatch."))}
            let copied=(||->io::Result<()>{
                item.file.seek(SeekFrom::Start(0))?;
                if io::copy(&mut (&mut item.file).take(item.size+1),&mut out)?!=item.size{return Err(io::ErrorKind::InvalidData.into())}
                out.sync_all()?;compare_primary(&mut item.file,&mut out,item.size)
            })();
            copied.map_err(|e|format!("Named stream copy/compare failed: {e}"))?;
            written.push(out);
        }
        self.check_source(source,source_size)?;
        self.check_output(dest,0)?;
        // Windows may finalize file times when writers close. Close ADS
        // writers, then reopen exact output streams read-locked and compare
        // again; retain those locks through primary copy and metadata checks.
        drop(written);
        let mut output_locks=Vec::new();
        for item in &mut self.named{
            let mut out=open_locked(&named_stream_path(target,&item.name)).map_err(|e|format!("Cannot re-lock output named stream: {e}"))?;
            if stream_object_id(&out)!=Some(id){return Err(err("Reopened output stream identity mismatch."))}
            compare_primary(&mut item.file,&mut out,item.size).map_err(|e|format!("Reopened stream verification failed: {e}"))?;
            output_locks.push(out);
        }
        self.check_source(source,source_size)?;self.check_output(dest,0)?;
        Ok(output_locks)
    }
}

/// Only one inspected backup, only after explicit user authorization.
/// The comparison file is separately selected, outside recovery folders,
/// read-locked, and is NOT deleted or modified. ADS are refused, not ignored.
/// Filesystem metadata (ACL, timestamps, attributes, EAs) is not compared;
/// the confirmation makes that limitation and permanent deletion explicit.
fn cleanup_verified(entry:&Entry,peer_path:&Path,reviewed_parent:&QueueDir,reviewed_peer:&ReplaceStamp)->Result<(),String>{
    use windows_sys::Win32::Storage::FileSystem::{FILE_DISPOSITION_INFO,FileDispositionInfo,SetFileInformationByHandle};
    let _source_dirs=lock_entry_dirs(entry)?;
    let (_peer_dirs,peer_id)=lock_external_parent(peer_path)?;
    if &peer_id!=reviewed_parent{return Err(err("Comparison folder changed. Review cleanup again; backup kept."))}
    let mut source=checked_backup(entry,true)?;
    let mut peer=open_locked(peer_path).map_err(|e|format!("Cannot lock comparison file: {e}"))?;
    let peer_stamp=replace_stamp_handle(&peer).ok_or_else(||err("Comparison file is not an ordinary unlinked file."))?;
    if &peer_stamp!=reviewed_peer{return Err(err("Comparison file changed since review. Backup kept."))}
    if peer_stamp.size!=entry.stamp.size||(peer_stamp.volume==entry.stamp.volume&&peer_stamp.index==entry.stamp.index){
        return Err(err("Comparison file must be a distinct file of the same size. Backup kept."))
    }
    // Refuse encrypted files and cases where non-primary streams cannot be
    // confidently enumerated; the original object may have extra data.
    if (entry.stamp.attributes|peer_stamp.attributes)&0x4000!=0||!only_primary_stream(&source,entry.stamp.size)||!only_primary_stream(&peer,peer_stamp.size){
        return Err(err("Named streams, encryption, or stream verification unavailable. Backup kept."))
    }
    compare_primary(&mut source,&mut peer,entry.stamp.size).map_err(|e|format!("Comparison failed: {e}. Backup kept."))?;
    if replace_stamp_handle(&source).as_ref()!=Some(&entry.stamp)||replace_stamp_handle(&peer).as_ref()!=Some(&peer_stamp)
        ||!only_primary_stream(&source,entry.stamp.size)||!only_primary_stream(&peer,peer_stamp.size){
        return Err(err("A file or stream table changed during verification. Backup kept."))
    }
    let disposition=FILE_DISPOSITION_INFO{DeleteFile:true};
    if unsafe{SetFileInformationByHandle(source.as_raw_handle(),FileDispositionInfo,(&disposition as *const FILE_DISPOSITION_INFO).cast(),std::mem::size_of::<FILE_DISPOSITION_INFO>() as u32)}==0{
        return Err(format!("Cleanup refused: {}. Backup kept.",io::Error::last_os_error()))
    }
    drop(source);
    // The comparison handle and both parent chains remain held through
    // deletion. Do not retry by pathname if another entry appears.
    if super::destination_free(&entry.path){Ok(())}else{Err(err("Deletion requested but the backup name is not confirmed free. Inspect the folder; comparison file kept."))}
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Action{Copy,Restore,Cleanup}
#[derive(Clone)]
struct Review{entry:Entry,target:PathBuf,action:Action,target_id:QueueDir,peer_stamp:Option<ReplaceStamp>}
impl Review{
    fn capture(entry:Entry,target:PathBuf,action:Action)->Result<Self,String>{
        let (_dirs,target_id)=lock_external_parent(&target)?;
        let peer_stamp=match action{
            Action::Cleanup=>{
                let peer=open_locked(&target).map_err(|e|format!("Cannot review comparison file: {e}"))?;
                let stamp=replace_stamp_handle(&peer).ok_or_else(||err("Comparison file is not an ordinary unlinked file."))?;
                if stamp.size!=entry.stamp.size||(stamp.volume==entry.stamp.volume&&stamp.index==entry.stamp.index){
                    return Err(err("Choose a distinct comparison file of the same size. Backup kept."))
                }
                Some(stamp)
            }
            Action::Copy|Action::Restore=>{
                if action==Action::Copy&&entry.stamp.attributes&ENCRYPTED_FLAG!=0{
                    return Err(err("Encrypted backup: use Restore original or explicit Windows review."))
                }
                if action==Action::Restore&&target_id.volume!=entry.stamp.volume{
                    return Err(err("Restore original requires the same volume. Use Recover copy for another disk."))
                }
                if !super::destination_free(&target){return Err(err("Target exists or cannot be checked. Choose a free name."))}
                None
            }
        };
        Ok(Self{entry,target,action,target_id,peer_stamp})
    }
    fn execute(&self)->Result<Option<CopyMetadata>,String>{
        match self.action{
            Action::Copy=>recover(&self.entry,&self.target,&self.target_id).map(Some),
            Action::Restore=>restore_original(&self.entry,&self.target,&self.target_id).map(|_|None),
            Action::Cleanup=>{
                let peer=self.peer_stamp.as_ref().ok_or_else(||err("Comparison file was not reviewed. Backup kept."))?;
                cleanup_verified(&self.entry,&self.target,&self.target_id,peer).map(|_|None)
            }
        }
    }
}
struct Outcome{message:String,removed:Option<PathBuf>}
// Render the full reviewed paths rather than hiding the important tail with
// an ellipsis. Longer paths still support non-destructive Recover copy.
const REVIEW_CHUNK:usize=42;
const REVIEW_LINES:usize=8;
fn review_lines(path:&Path)->Option<Vec<String>>{
    let text=path.to_str()?;
    if text.chars().count()>REVIEW_CHUNK*REVIEW_LINES{return None}
    let chars:Vec<char>=text.chars().collect();
    Some(chars.chunks(REVIEW_CHUNK).map(|x|x.iter().collect()).collect())
}

pub(crate) fn show(owner:isize,dir:PathBuf){
    if ACTIVE.load(Relaxed){let hwnd=ACTIVE_HWND.load(Relaxed);if hwnd!=0{winrust_ui::window::reveal_popup(hwnd);}return}
    if super::busy(){crate::transfer_popup::job_error("Finish the active transfer before inspecting recovery files.".into());return}
    if ACTIVE.swap(true,Relaxed){let hwnd=ACTIVE_HWND.load(Relaxed);if hwnd!=0{winrust_ui::window::reveal_popup(hwnd);}return}
    if std::thread::Builder::new().name("recovery-manager".into()).spawn(move||{
        match scan(&dir){
            Ok(catalog)=>{
                let app=Manager::new(owner,dir,catalog);
                let _=run(Box::new(app),Options{class:"WinRustRecoveryManager",size:(690.0,650.0),icon:0,place_file:None});
            }
            Err(e)=>crate::transfer_popup::job_error(format!("Recovery Manager: {e}")),
        }
        ACTIVE_HWND.store(0,Relaxed);
        ACTIVE.store(false,Relaxed);
    }).is_err(){ACTIVE.store(false,Relaxed);crate::transfer_popup::job_error("Could not open Recovery Manager.".into());}
}
struct Manager{owner:isize,dir:PathBuf,catalog:Catalog,filtered:Vec<usize>,selected:Option<usize>,page:usize,search:TextField,target:TextField,status:String,hwnd:isize,clock:Instant,working:bool,review:Option<Review>,export_review:Option<ExportPlan>,export_page:usize,export_total:usize,export_cancel:Arc<AtomicBool>,export_progress:Arc<AtomicUsize>,result:Arc<Mutex<Option<Outcome>>>}
impl Manager{
    fn new(owner:isize,dir:PathBuf,catalog:Catalog)->Self{
        let filtered=(0..catalog.entries.len()).collect();
        Self{owner,dir,catalog,filtered,selected:None,page:0,search:TextField::new(),target:TextField::new(),status:String::new(),hwnd:0,clock:Instant::now(),working:false,review:None,export_review:None,export_page:0,export_total:0,export_cancel:Arc::new(AtomicBool::new(false)),export_progress:Arc::new(AtomicUsize::new(0)),result:Arc::new(Mutex::new(None))}
    }
    fn now(&self)->u64{self.clock.elapsed().as_millis() as u64}
    fn pages(&self)->usize{self.filtered.len().div_ceil(ROWS).max(1)}
    fn refilter(&mut self){
        let q=self.search.text.trim().to_lowercase();
        self.filtered=self.catalog.entries.iter().enumerate().filter(|(_,e)|q.is_empty()||e.path.to_string_lossy().to_lowercase().contains(&q)||e.hint.to_lowercase().contains(&q)||e.kind.to_lowercase().contains(&q)).map(|(i,_)|i).collect();
        self.page=0;self.selected=None;
    }
    fn begin(&mut self,action:Action){
        if self.working||self.review.is_some()||self.export_review.is_some(){return}
        let Some(i)=self.selected else{return};
        if self.target.text.trim().is_empty(){return}
        let target=PathBuf::from(self.target.text.trim());
        let entry=self.catalog.entries[i].clone();
        // No filesystem mutation occurs here. Freeze the selected backup,
        // destination folder identity and (for cleanup) comparison stamp.
        if action!=Action::Copy&&(review_lines(&entry.path).is_none()||review_lines(&target).is_none()){
            self.status="Path too long for full confirmation. Recover copy remains available.".into();return
        }
        match Review::capture(entry,target,action){
            Ok(review) if action==Action::Copy=>self.start_work(review),
            Ok(review)=>self.review=Some(review),
            Err(e)=>self.status=e,
        }
    }
    fn start_work(&mut self,review:Review){
        if self.working{return}
        let Some(slot)=super::ExclusiveSlot::acquire()else{self.status="A file operation is running. Try again.".into();return};
        let action=review.action;
        let owner=self.owner;let hwnd=self.hwnd;let result=self.result.clone();
        self.working=true;self.status=match action{
            Action::Copy=>"Copying and verifying primary data…",
            Action::Restore=>"Restoring the original file object…",
            Action::Cleanup=>"Verifying a separate copy before cleanup…",
        }.into();
        if std::thread::Builder::new().name("recovery-operation".into()).spawn(move||{
            let outcome=review.execute();
            let (message,removed)=match outcome{
                Ok(metadata)=>(match action{
                    Action::Copy=>metadata.map(CopyMetadata::single_message).unwrap_or_else(||"Copy data verified; metadata unverified. Backup kept.".into()),
                    Action::Restore=>"Original file restored to the reviewed path.".into(),
                    Action::Cleanup=>"Backup removed. Verified comparison file kept.".into(),
                },if action==Action::Copy{None}else{Some(review.entry.path.clone())}),
                Err(e)=>(e,None),
            };
            *result.lock().unwrap()=Some(Outcome{message:message.clone(),removed});
            drop(slot);
            winrust_ui::window::post(hwnd,COMPLETE,0,0);
            crate::fm::live::post_boxed(owner,crate::fm::live::MSG_SAY,message);
            winrust_ui::window::post(owner,crate::fm::live::MSG_RELOAD,0,0);
        }).is_err(){self.working=false;self.status="Could not start recovery operation.".into();}
    }
    fn begin_export(&mut self){
        if self.working||self.review.is_some()||self.export_review.is_some(){return}
        if self.catalog.truncated{self.status="Limited catalog: recover individual copies instead.".into();return}
        let items=self.filtered.iter().map(|i|self.catalog.entries[*i].clone()).collect();
        match ExportPlan::capture(items,PathBuf::from(self.target.text.trim())){
            Ok(plan)=>{self.export_review=Some(plan);self.export_page=0;},
            Err(e)=>self.status=e,
        }
    }
    fn start_export(&mut self,plan:ExportPlan){
        if self.working{return}
        let Some(slot)=super::ExclusiveSlot::acquire()else{self.status="A file operation is running. Try again.".into();return};
        let owner=self.owner;let hwnd=self.hwnd;let result=self.result.clone();
        let cancel=self.export_cancel.clone();let progress=self.export_progress.clone();
        let total=plan.items.len();
        cancel.store(false,Relaxed);progress.store(0,Relaxed);
        self.export_total=total;self.working=true;self.status=format!("0/{total} copies verified…");
        if std::thread::Builder::new().name("recovery-export".into()).spawn(move||{
            let outcome=plan.execute(&cancel,|n|{progress.store(n,Relaxed);winrust_ui::window::post(hwnd,EXPORT_PROGRESS,0,0);});
            let message=match outcome{
                Ok(n) if n==total=>format!("{n}/{total} copies verified; metadata results in export list. Backups kept."),
                Ok(0)=>"Stopped before any verified copy. Backups kept.".into(),
                Ok(n)=>format!("Stopped at {n}/{total}; metadata results in list. Backups kept."),
                Err(e)=>e,
            };
            *result.lock().unwrap()=Some(Outcome{message:message.clone(),removed:None});
            drop(slot);
            winrust_ui::window::post(hwnd,COMPLETE,0,0);
            crate::fm::live::post_boxed(owner,crate::fm::live::MSG_SAY,message);
            winrust_ui::window::post(owner,crate::fm::live::MSG_RELOAD,0,0);
        }).is_err(){self.working=false;self.export_total=0;self.status="Could not start export.".into();}
    }
    fn draw_export_review(&self,c:&mut Canvas<'_>,f:&mut Frame<'_>,plan:&ExportPlan){
        let(w,h)=f.size;let i=self.export_page;let item=&plan.items[i];
        c.text_fit(&format!("Recover {} copies?",plan.items.len()),Rect::new(20.0,12.0,w-40.0,38.0),Font::new(24.0,600),look::T1,Align::Start);
        c.text_fit("Existing destination folder",Rect::new(20.0,56.0,w-40.0,23.0),look::BODY,look::T2,Align::Start);
        let mut y=81.0;
        for line in review_lines(&plan.folder).unwrap_or_default(){
            c.text_fit(&line,Rect::new(24.0,y,w-48.0,20.0),look::BODY,look::T1,Align::Start);y+=20.0;
        }
        c.text_fit(&format!("Backup {} of {} · {} · {}",i+1,plan.items.len(),export_name(i),crate::size_text(item.stamp.size)),Rect::new(20.0,y+8.0,w-40.0,23.0),look::BODY,look::T2,Align::Start);y+=34.0;
        for line in review_lines(&item.path).unwrap_or_default(){
            c.text_fit(&line,Rect::new(24.0,y,w-48.0,20.0),look::BODY,look::T1,Align::Start);y+=20.0;
        }
        y+=12.0;
        for line in ["All reviewed matches are copied to separate new files, with a text mapping list.",
            "Primary data + supported NTFS streams (16 / 16 MiB). Dates/flags where verified.",
            "No overwrite or removal. Failure stops export; new partial files may remain."]{
            c.text_fit(line,Rect::new(20.0,y,w-40.0,23.0),look::BODY,look::T2,Align::Start);y+=23.0;
        }
        button(c,f,BACK,Rect::new(20.0,h-46.0,110.0,32.0),"Cancel",Kind::Quiet);
        if i>0{button(c,f,PREV,Rect::new(140.0,h-46.0,94.0,32.0),"Previous",Kind::Quiet);}
        if i+1<plan.items.len(){button(c,f,NEXT,Rect::new(240.0,h-46.0,94.0,32.0),"Next",Kind::Quiet);}
        button(c,f,EXPORT_CONFIRM,Rect::new(w-220.0,h-46.0,200.0,32.0),"Recover all copies",Kind::Accent);
    }
    fn draw_review(&self,c:&mut Canvas<'_>,f:&mut Frame<'_>,review:&Review){
        let(w,h)=f.size;let cleanup=review.action==Action::Cleanup;
        c.text_fit(if cleanup{"Permanently remove this backup?"}else{"Restore original file?"},Rect::new(20.0,12.0,w-40.0,38.0),Font::new(24.0,600),look::T1,Align::Start);
        c.text_fit(&format!("Selected backup · {}",crate::size_text(review.entry.stamp.size)),Rect::new(20.0,56.0,w-40.0,23.0),look::BODY,look::T2,Align::Start);
        let mut y=81.0;
        for line in review_lines(&review.entry.path).unwrap_or_default(){
            c.text_fit(&line,Rect::new(24.0,y,w-48.0,20.0),look::BODY,look::T1,Align::Start);y+=20.0;
        }
        c.text_fit(if cleanup{"Separate comparison file to keep"}else{"New unused destination path"},Rect::new(20.0,y+8.0,w-40.0,23.0),look::BODY,look::T2,Align::Start);y+=34.0;
        for line in review_lines(&review.target).unwrap_or_default(){
            c.text_fit(&line,Rect::new(24.0,y,w-48.0,20.0),look::BODY,look::T1,Align::Start);y+=20.0;
        }
        y+=12.0;
        let lines=if cleanup{[
            "Only this backup is removed (not sent to Recycle Bin).",
            "The reviewed comparison file must be unchanged, byte-equal and primary-only.",
            "ACL, timestamps and other metadata are not compared.",
            "Cancel if original metadata is important. Restore original preserves the object.",
        ]}else{[
            "The original file object will move; the backup name will disappear.",
            "Same volume and unchanged reviewed folder only. No name replacement.",
            "The plan is not proof of completion; check both paths above.",
            "Use Recover copy instead if you need to keep the backup.",
        ]};
        for line in lines{c.text_fit(line,Rect::new(20.0,y,w-40.0,23.0),look::BODY,look::T2,Align::Start);y+=23.0;}
        button(c,f,BACK,Rect::new(20.0,h-46.0,110.0,32.0),"Cancel",Kind::Quiet);
        button(c,f,CONFIRM,Rect::new(w-220.0,h-46.0,200.0,32.0),if cleanup{"Verify and remove"}else{"Restore original"},if cleanup{Kind::Danger}else{Kind::Accent});
    }
}
impl App for Manager{
    fn title(&self)->String{"Recovery Manager".into()}
    fn popup(&self)->bool{true}
    fn caption_height(&self)->f32{0.0}
    fn min_size(&self)->(f32,f32){(690.0,650.0)}
    fn start(&mut self,h:isize){self.hwnd=h;ACTIVE_HWND.store(h,Relaxed)}
    fn draw(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>){
        let(w,h)=f.size;c.fill(Rect::new(0.0,0.0,w,h),0.0,look::WELL);
        if let Some(review)=&self.review{self.draw_review(c,f,review);return}
        if let Some(plan)=&self.export_review{self.draw_export_review(c,f,plan);return}
        c.text_fit("Recovery Manager",Rect::new(20.0,12.0,w-40.0,36.0),Font::new(24.0,600),look::T1,Align::Start);
        c.text_fit(&self.dir.display().to_string(),Rect::new(20.0,49.0,w-40.0,22.0),look::BODY,look::T2,Align::Start);
        let count=format!("{} files · {} recovery folders · {} unavailable{}",self.catalog.entries.len(),self.catalog.roots,self.catalog.omitted,if self.catalog.truncated{" · limited list"}else{""});
        c.text_fit(&count,Rect::new(20.0,72.0,w-40.0,22.0),look::BODY,look::T2,Align::Start);
        field::field_with(c,f,SEARCH,Rect::new(20.0,100.0,w-40.0,30.0),&mut self.search,"Find backup, original path hint, or type…",&FieldStyle::SEARCH);
        if self.filtered.is_empty(){c.text_fit("No available recovery files here.",Rect::new(20.0,146.0,w-40.0,28.0),look::BODY,look::T2,Align::Start);}
        for (row,&i) in self.filtered.iter().skip(self.page*ROWS).take(ROWS).enumerate(){
            let e=&self.catalog.entries[i];let y=140.0+row as f32*45.0;
            c.fill(Rect::new(20.0,y,w-40.0,42.0),6.0,look::CARD);
            c.text_fit(&format!("{} · {}",e.kind,e.path.file_name().unwrap_or_default().to_string_lossy()),Rect::new(29.0,y+1.0,w-170.0,20.0),look::BODY,look::T1,Align::Start);
            let detail=if e.hint.is_empty(){e.path.display().to_string()}else{format!("Plan hint: {}",e.hint)};
            c.text_fit(&format!("{} · {}",crate::size_text(e.stamp.size),detail),Rect::new(29.0,y+21.0,w-170.0,18.0),look::BODY,look::T2,Align::Start);
            button(c,f,ROW+row as Id,Rect::new(w-125.0,y+5.0,96.0,31.0),if self.selected==Some(i){"Selected"}else{"Select"},if self.selected==Some(i){Kind::Accent}else{Kind::Quiet});
        }
        if self.page>0{button(c,f,PREV,Rect::new(20.0,412.0,94.0,27.0),"Previous",Kind::Quiet);}
        if self.page+1<self.pages(){button(c,f,NEXT,Rect::new(w-114.0,412.0,94.0,27.0),"Next",Kind::Quiet);}
        c.text_fit(&format!("Page {} of {} · {} matches",self.page+1,self.pages(),self.filtered.len()),Rect::new(120.0,412.0,w-240.0,27.0),look::BODY,look::T2,Align::Center);
        if let Some(i)=self.selected{
            let e=&self.catalog.entries[i];
            c.text_fit(&e.path.display().to_string(),Rect::new(20.0,445.0,w-270.0,25.0),look::BODY,look::T1,Align::Start);
            button(c,f,PLAN,Rect::new(w-145.0,445.0,125.0,25.0),"Copy plan path",Kind::Quiet);
            if !e.hint.is_empty(){button(c,f,HINT,Rect::new(w-244.0,445.0,94.0,25.0),"Copy hint",Kind::Quiet);}
        }else{c.text_fit("Select a file to recover. Plan hints are not proof of completion.",Rect::new(20.0,445.0,w-40.0,25.0),look::BODY,look::T2,Align::Start);}
        field::field_with(c,f,TARGET,Rect::new(20.0,477.0,w-40.0,32.0),&mut self.target,"Full file path, or existing folder for batch copies",&FieldStyle::INPUT);
        c.text_fit("Copy/restore: unused file. Batch: existing folder. Cleanup: comparison file.",Rect::new(20.0,514.0,w-40.0,22.0),look::BODY,look::T2,Align::Start);
        c.text_fit("Copies: data + supported NTFS streams, basic dates/flags. No ACL. Backups kept.",Rect::new(20.0,537.0,w-40.0,22.0),look::BODY,look::T2,Align::Start);
        c.text_fit(&self.status,Rect::new(20.0,562.0,w-40.0,24.0),look::BODY,look::T1,Align::Start);
        button(c,f,CLOSE,Rect::new(20.0,h-38.0,90.0,30.0),if self.working{"Hide"}else{"Close"},Kind::Quiet);
        if self.working&&self.export_total>0&&!self.export_cancel.load(Relaxed){
            button(c,f,STOP,Rect::new(115.0,h-38.0,150.0,30.0),"Stop after file",Kind::Quiet);
        }
        if !self.working&&!self.catalog.truncated&&(2..=EXPORT_LIMIT).contains(&self.filtered.len())&&!self.target.text.trim().is_empty(){
            button(c,f,EXPORT,Rect::new(115.0,h-38.0,150.0,30.0),&format!("Review {} copies",self.filtered.len()),Kind::Quiet);
        }
        if self.selected.is_some()&&!self.target.text.trim().is_empty()&&!self.working{
            button(c,f,CLEANUP,Rect::new(w-420.0,h-38.0,120.0,30.0),"Review cleanup",Kind::Quiet);
            button(c,f,RESTORE,Rect::new(w-295.0,h-38.0,130.0,30.0),"Restore original",Kind::Quiet);
            button(c,f,COPY,Rect::new(w-160.0,h-38.0,140.0,30.0),"Recover copy",Kind::Accent);
        }
    }
    fn click(&mut self,id:Id,b:Button,_:f32,_:f32,cx:&mut Cx){
        if b!=Button::Left{return}
        if let Some(plan)=&self.export_review{
            match id{
                BACK=>self.export_review=None,
                PREV=>self.export_page=self.export_page.saturating_sub(1),
                NEXT=>self.export_page=(self.export_page+1).min(plan.items.len()-1),
                EXPORT_CONFIRM=>if let Some(plan)=self.export_review.take(){self.start_export(plan);},
                _=>{}
            }
            cx.invalidate();return
        }
        if self.review.is_some(){
            match id{BACK=>self.review=None,CONFIRM=>{if let Some(review)=self.review.take(){self.start_work(review);}},_=>{}}
            cx.invalidate();return
        }
        match id{
            CLOSE=>cx.close_window(),
            id if id==SEARCH+1=>{self.search.set_text("");self.refilter();},
            PREV=>self.page=self.page.saturating_sub(1),
            NEXT=>self.page=(self.page+1).min(self.pages()-1),
            EXPORT=>self.begin_export(),
            STOP=>if self.working&&self.export_total>0{self.export_cancel.store(true,Relaxed);self.status="Stopping after the current file…".into();},
            COPY=>self.begin(Action::Copy),
            RESTORE=>self.begin(Action::Restore),
            CLEANUP=>self.begin(Action::Cleanup),
            HINT=>if let Some(i)=self.selected{cx.set_clipboard_text(&self.catalog.entries[i].hint);self.status="Plan hint requested on clipboard; verify before using it.".into();},
            PLAN=>if let Some(i)=self.selected{
                crate::shellmenu::copy_paths_text(self.hwnd as _,&[self.catalog.entries[i].plan.clone()]);
                self.status="Plan path requested on clipboard. Open as text; planned paths are hints.".into();
            },
            id if (ROW..ROW+ROWS as Id).contains(&id)=>self.selected=self.filtered.get(self.page*ROWS+(id-ROW)as usize).copied(),
            _=>{}
        }
        cx.invalidate();
    }
    fn down(&mut self,id:Id,_:Button,x:f32,_:f32,cx:&mut Cx){
        if self.review.is_some()||self.export_review.is_some(){return}
        let now=self.now();match id{SEARCH=>self.search.mouse_down(x,cx.mods.shift,now),TARGET=>self.target.mouse_down(x,cx.mods.shift,now),_=>return};cx.invalidate();
    }
    fn drag(&mut self,id:Id,x:f32,_:f32,cx:&mut Cx){
        if self.review.is_some()||self.export_review.is_some(){return}
        let now=self.now();match id{SEARCH=>self.search.mouse_drag(x,now),TARGET=>self.target.mouse_drag(x,now),_=>return};cx.invalidate();
    }
    fn release(&mut self,id:Id,_:&mut Cx){match id{SEARCH=>self.search.mouse_up(),TARGET=>self.target.mouse_up(),_=>{}}}
    fn key(&mut self,vk:u32,m:Mods,cx:&mut Cx)->bool{
        if vk==0x1b{if self.review.take().is_some()||self.export_review.take().is_some(){cx.invalidate()}else{cx.close_window()}return true}
        if self.review.is_some()||self.export_review.is_some(){return false}
        let now=self.now();
        match cx.focus{
            Some(SEARCH)=>{let ev=field::key(&mut self.search,cx,vk,m,now);if ev==Ev::Edited{self.refilter()}if ev.used(){cx.invalidate();return true}},
            Some(TARGET)=>{let ev=field::key(&mut self.target,cx,vk,m,now);if ev.used(){cx.invalidate();return true}},
            _=>{}
        }
        false
    }
    fn text(&mut self,s:&str,cx:&mut Cx){
        if self.review.is_some()||self.export_review.is_some(){return}
        let now=self.now();
        match cx.focus{Some(SEARCH)=>{field::text(&mut self.search,s,now);self.refilter()},Some(TARGET)=>field::text(&mut self.target,s,now),_=>return};
        cx.invalidate()
    }
    fn message(&mut self,msg:u32,_:usize,_:isize,cx:&mut Cx){
        if msg==EXPORT_PROGRESS&&self.working&&self.export_total>0{
            self.status=format!("{}/{} copies verified{}",self.export_progress.load(Relaxed),self.export_total,if self.export_cancel.load(Relaxed){" · stopping…"}else{"…"});cx.invalidate();
        }
        if msg==COMPLETE{
            let outcome=self.result.lock().unwrap().take();
            if let Some(outcome)=outcome{
                self.status=outcome.message;self.working=false;self.export_total=0;
                if let Some(path)=outcome.removed{self.catalog.entries.retain(|e|e.path!=path);self.refilter();}
            }
            cx.invalidate();
        }
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    fn review_copy(entry:&Entry,target:&Path)->Result<(),String>{
        Review::capture(entry.clone(),target.to_path_buf(),Action::Copy)?.execute().map(|_|())
    }
    fn review_restore(entry:&Entry,target:&Path)->Result<(),String>{
        Review::capture(entry.clone(),target.to_path_buf(),Action::Restore)?.execute().map(|_|())
    }
    fn review_cleanup(entry:&Entry,target:&Path)->Result<(),String>{
        Review::capture(entry.clone(),target.to_path_buf(),Action::Cleanup)?.execute().map(|_|())
    }
    fn scratch(tag:&str)->PathBuf{
        let p=std::env::temp_dir().join(format!("winrust-recovery-{tag}-{}",std::process::id()));
        let _=fs::remove_dir_all(&p);fs::create_dir_all(&p).unwrap();p
    }
    #[test]
    fn recognises_only_generated_names_and_rejects_unsafe_leaf_names(){
        assert_eq!(root_kind(Path::new(REPLACEMENT)),Some(RootKind::Replacement));
        assert_eq!(root_kind(Path::new("WinRust cross-volume source backup (42)")),Some(RootKind::Original));
        for n in ["WinRust replacement backup (1)","WinRust replacement backup (10001)","WinRust replacement backups","backup"]{assert_eq!(root_kind(Path::new(n)),None);}
        for n in ["x:stream","..","a.","CON.txt","LPT1","a/b","a\\b","a "]{assert!(!safe_name(n),"{n}");}
        assert!(safe_name("report (2).txt"));
    }
    #[test]
    fn scan_and_copy_never_overwrite_or_remove_original(){
        let d=scratch("copy");let root=d.join(REPLACEMENT);let previous=root.join("previous");let incoming=root.join("incoming");
        fs::create_dir_all(&previous).unwrap();fs::create_dir_all(&incoming).unwrap();
        let f=previous.join("0001.file");fs::write(&f,b"old backup").unwrap();
        fs::write(incoming.join("0002.file"),b"staged").unwrap();
        fs::write(root.join("Recovery plan.txt"),format!("Source: C:\\fake\\incoming.txt\nDestination: C:\\fake\\original.txt\nPrevious destination: {}\nStaged incoming: {}\n",f.display(),incoming.join("0002.file").display())).unwrap();
        let c=scan(&d).unwrap();assert_eq!(c.entries.len(),2);
        let e=c.entries.iter().find(|e|e.path==f).unwrap();
        assert_eq!(e.hint,"C:\\fake\\original.txt");
        let target=d.join("restored.txt");review_copy(e,&target).unwrap();
        assert_eq!(fs::read(&target).unwrap(),b"old backup");assert_eq!(fs::read(&f).unwrap(),b"old backup");
        fs::write(&target,b"competing").unwrap();assert!(review_copy(e,&target).is_err());assert_eq!(fs::read(&target).unwrap(),b"competing");
        assert!(review_copy(e,&root.join("bad.txt")).is_err());
        fs::write(&f,b"changed contents").unwrap();assert!(review_copy(e,&d.join("new.txt")).is_err());assert!(!d.join("new.txt").exists());
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn multi_link_backup_is_not_offered_as_a_recovery_file(){
        let d=scratch("hardlink");let root=d.join(REPLACEMENT);let previous=root.join("previous");
        fs::create_dir_all(&previous).unwrap();fs::create_dir(root.join("incoming")).unwrap();
        let f=previous.join("0001.file");fs::write(&f,b"linked").unwrap();
        fs::hard_link(&f,d.join("other.txt")).unwrap();
        let c=scan(&root).unwrap();assert!(c.entries.is_empty());assert!(c.omitted>0);
        assert_eq!(fs::read(d.join("other.txt")).unwrap(),b"linked");
        fs::remove_dir_all(d).unwrap();
    }
    fn sample(tag:&str)->(PathBuf,PathBuf,PathBuf){
        let d=scratch(tag);let root=d.join(REPLACEMENT);
        fs::create_dir_all(root.join("previous")).unwrap();fs::create_dir(root.join("incoming")).unwrap();
        let file=root.join("previous/0001.file");fs::write(&file,b"backup data").unwrap();
        (d,root,file)
    }
    fn get_entry(root:&Path,file:&Path)->Entry{
        scan(root).unwrap().entries.into_iter().find(|e|e.path==file).unwrap()
    }
    fn stream_path(path:&Path)->PathBuf{
        PathBuf::from(format!("{}:winrust-extra",path.display()))
    }
    #[test]
    fn recovered_copy_preserves_created_and_modified_times_on_ntfs(){
        let(d,root,file)=sample("copy-times");
        let expected=CopyTimes{created:132_537_600_000_000_000,modified:132_537_601_234_567_890};
        {
            let f=OpenOptions::new().read(true).write(true).open(&file).unwrap();
            assert!(expected.apply(&f));
        }
        let before=CopyTimes::read(&open_locked(&file).unwrap()).unwrap();
        assert_eq!(before,expected);
        let entry=get_entry(&root,&file);
        let target=d.join("copy.txt");
        let review=Review::capture(entry,target.clone(),Action::Copy).unwrap();
        assert_eq!(review.execute().unwrap().unwrap().times,CopyTimeStatus::Matched);
        assert_eq!(CopyTimes::read(&open_locked(&target).unwrap()),Some(expected));
        assert_eq!(CopyTimes::read(&open_locked(&file).unwrap()),Some(expected));
        assert_eq!(fs::read(&target).unwrap(),b"backup data");
        assert_eq!(fs::read(&file).unwrap(),b"backup data");
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn recovery_copy_matches_basic_flags_without_changing_source(){
        let(d,root,file)=sample("copy-flags");
        let expected=0x2|0x2000; // hidden + not indexed; archive cleared
        {
            let f=OpenOptions::new().read(true).write(true).open(&file).unwrap();
            assert!(apply_copy_flags(&f,expected));
        }
        let source_flags=copy_attributes(&open_locked(&file).unwrap()).unwrap();
        assert_eq!(source_flags&COPY_FLAGS,expected);
        let entry=get_entry(&root,&file);
        let target=d.join("copy.txt");
        let metadata=Review::capture(entry,target.clone(),Action::Copy).unwrap().execute().unwrap().unwrap();
        assert!(metadata.flags_matched);
        assert_eq!(copy_attributes(&open_locked(&target).unwrap()).unwrap()&COPY_FLAGS,expected);
        assert_eq!(copy_attributes(&open_locked(&file).unwrap()).unwrap(),source_flags);
        assert_eq!(fs::read(&target).unwrap(),b"backup data");
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn recovery_copies_named_streams_and_keeps_backup(){
        let(d,root,file)=sample("copy-streams");
        fs::write(stream_path(&file),b"additional bytes").unwrap();
        fs::write(named_stream_path(&file,"Zone.Identifier"),b"[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
        fs::write(named_stream_path(&file,"empty"),b"").unwrap();
        let entry=get_entry(&root,&file);
        let source=open_locked(&file).unwrap();
        assert_eq!(inspect_streams(&source,entry.stamp.size),StreamState::Additional);
        assert!(!only_primary_stream(&source,entry.stamp.size));
        drop(source);
        let target=d.join("copy.txt");
        let result=Review::capture(entry,target.clone(),Action::Copy).unwrap().execute().unwrap().unwrap();
        assert_eq!(result.streams,StreamCopyStatus::Preserved(3));
        assert_eq!(fs::read(stream_path(&target)).unwrap(),b"additional bytes");
        assert_eq!(fs::read(named_stream_path(&target,"Zone.Identifier")).unwrap(),b"[ZoneTransfer]\r\nZoneId=3\r\n");
        assert!(fs::read(named_stream_path(&target,"empty")).unwrap().is_empty());
        assert_eq!(fs::read(stream_path(&file)).unwrap(),b"additional bytes");
        assert_eq!(fs::read(&target).unwrap(),b"backup data");
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn ads_admission_refuses_unsafe_spelling_duplicates_types_and_limits(){
        let record=|name:&str,size|StreamRecord{name:name.encode_utf16().collect(),size};
        assert_eq!(admit_streams(&[record(":Zone.Identifier:$DATA",8)]).unwrap(),vec!["Zone.Identifier".to_owned()]);
        for name in [":..:$DATA",":a/b:$DATA",":a:b:$DATA",":bad name:$DATA",":abc:$INDEX_ALLOCATION",":foo.:$DATA",":x\\y:$DATA"]{
            assert!(admit_streams(&[record(name,1)]).is_err(),"{name}");
        }
        assert!(admit_streams(&[record(":One:$DATA",1),record(":one:$DATA",2)]).is_err());
        assert!(admit_streams(&[record(":large:$DATA",ADS_BYTES+1)]).is_err());
        let many:Vec<_>=(0..ADS_LIMIT+1).map(|i|record(&format!(":s{i}:$DATA"),1)).collect();
        assert!(admit_streams(&many).is_err());
    }
    #[test]
    fn locked_or_late_source_stream_refuses_before_primary_output(){
        let(d,root,file)=sample("ads-refused");
        let path=named_stream_path(&file,"locked");fs::write(&path,b"named").unwrap();
        let entry=get_entry(&root,&file);
        let writer=OpenOptions::new().write(true).open(&path).unwrap();
        let target=d.join("copy.txt");
        assert!(Review::capture(entry.clone(),target.clone(),Action::Copy).unwrap().execute().is_err());
        assert!(!target.exists());drop(writer);
        let entry=get_entry(&root,&file);
        let source=checked_backup(&entry,false).unwrap();
        let prepared=PreparedStreams::capture(&source,&file,entry.stamp.size,true).unwrap();
        fs::write(named_stream_path(&file,"late"),b"new").unwrap();
        assert!(prepared.check_source(&source,entry.stamp.size).is_err());
        drop(prepared);drop(source);
        assert_eq!(fs::read(&file).unwrap(),b"backup data");
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn ads_copy_refuses_non_ntfs_target_or_preexisting_output_stream(){
        let(d,root,file)=sample("ads-collision");
        fs::write(named_stream_path(&file,"extra"),b"source stream").unwrap();
        let entry=get_entry(&root,&file);
        let source=checked_backup(&entry,false).unwrap();
        assert!(PreparedStreams::capture(&source,&file,entry.stamp.size,false).is_err());
        let mut prepared=PreparedStreams::capture(&source,&file,entry.stamp.size,true).unwrap();
        let target=d.join("copy.txt");
        let dest=OpenOptions::new().read(true).write(true).create_new(true).share_mode(FILE_SHARE_READ).open(&target).unwrap();
        let competing=named_stream_path(&target,"extra");fs::write(&competing,b"competing").unwrap();
        assert!(prepared.copy_into(&dest,&target,&source,entry.stamp.size).is_err());
        assert_eq!(fs::read(&competing).unwrap(),b"competing");
        assert_eq!(fs::read(named_stream_path(&file,"extra")).unwrap(),b"source stream");
        drop(dest);drop(prepared);drop(source);
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn ads_batch_preflights_all_sources_and_reports_copied_streams(){
        let(d,output,items)=export_sample("ads-batch");
        fs::write(named_stream_path(&items[0].path,"Zone.Identifier"),b"zone").unwrap();
        fs::write(named_stream_path(&items[1].path,"bad name"),b"unsupported").unwrap();
        let root=items[0].root.clone();let items=scan(&root).unwrap().entries;
        let plan=ExportPlan::capture(items.clone(),output.clone()).unwrap();
        assert!(plan.execute(&AtomicBool::new(false),|_|{}).is_err());
        assert_eq!(fs::read_dir(&output).unwrap().count(),0);
        fs::remove_file(named_stream_path(&items[1].path,"bad name")).unwrap();
        let items=scan(&root).unwrap().entries;
        let plan=ExportPlan::capture(items.clone(),output.clone()).unwrap();
        assert_eq!(plan.execute(&AtomicBool::new(false),|_|{}).unwrap(),2);
        let index=items.iter().position(|e|fs::read(named_stream_path(&e.path,"Zone.Identifier")).is_ok()).unwrap();
        assert_eq!(fs::read(named_stream_path(&output.join(export_name(index)),"Zone.Identifier")).unwrap(),b"zone");
        let map=fs::read_to_string(output.join(EXPORT_MAP)).unwrap();
        assert!(map.contains("1 named data streams copied and verified"));
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn encrypted_stamp_blocks_copy_review_and_batch_before_creating_output(){
        let(d,output,mut items)=export_sample("encrypted-review");
        items[0].stamp.attributes|=ENCRYPTED_FLAG;
        let target=output.join("new.txt");
        assert!(Review::capture(items[0].clone(),target.clone(),Action::Copy).is_err());
        assert!(ExportPlan::capture(items,output.clone()).is_err());
        assert!(!target.exists());assert_eq!(fs::read_dir(&output).unwrap().count(),0);
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn malformed_stream_table_never_certifies_primary_only(){
        let mut buf=[0u8;64];
        buf[4..8].copy_from_slice(&14u32.to_le_bytes());
        buf[8..16].copy_from_slice(&7i64.to_le_bytes());
        buf[24..38].copy_from_slice(&[58,0,58,0,36,0,68,0,65,0,84,0,65,0]);
        assert_eq!(classify_stream_table(&buf,7),StreamState::PrimaryOnly);
        assert_eq!(classify_stream_table(&buf[..30],7),StreamState::Unavailable);
        assert_eq!(classify_stream_table(&buf,8),StreamState::Unavailable);
        for next in [8u32,39,64,u32::MAX]{
            buf[0..4].copy_from_slice(&next.to_le_bytes());
            assert_eq!(classify_stream_table(&buf,7),StreamState::Unavailable);
        }
    }
    #[test]
    fn timestamp_write_refuses_read_only_handle_and_special_values(){
        let(d,_root,file)=sample("copy-times-refused");
        let f=open_locked(&file).unwrap();
        let before=CopyTimes::read(&f).unwrap();
        let different=CopyTimes{created:132_537_600_000_000_000,modified:132_537_601_000_000_000};
        assert!(!different.apply(&f));
        assert!(!(CopyTimes{created:0,modified:u64::MAX}).apply(&f));
        assert_eq!(CopyTimes::read(&f),Some(before));
        drop(f);
        assert_eq!(fs::read(&file).unwrap(),b"backup data");
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn restore_moves_exact_original_object_and_keeps_named_stream(){
        let(d,root,file)=sample("restore-original");
        fs::write(stream_path(&file),b"alternate stream").unwrap();
        let entry=get_entry(&root,&file);
        let dest=d.join("restored.txt");
        fs::write(&dest,b"competing arrival").unwrap();
        assert!(review_restore(&entry,&dest).is_err());
        assert_eq!(fs::read(&dest).unwrap(),b"competing arrival");
        assert_eq!(fs::read(&file).unwrap(),b"backup data");
        fs::remove_file(&dest).unwrap();
        review_restore(&entry,&dest).expect("handle rename must succeed on the local NTFS runner");
        assert!(!file.exists());
        let after=replace_stamp(&dest).unwrap();
        assert_eq!((after.volume,after.index),(entry.stamp.volume,entry.stamp.index));
        assert_eq!(fs::read(&dest).unwrap(),b"backup data");
        assert_eq!(fs::read(stream_path(&dest)).unwrap(),b"alternate stream");
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn cleanup_requires_distinct_equal_comparison_and_preserves_other_entries(){
        let(d,root,file)=sample("cleanup-verified");
        let sibling=root.join("previous/0002.file");fs::write(&sibling,b"unrelated!").unwrap();
        let entry=get_entry(&root,&file);
        let peer=d.join("confirmed-copy.txt");
        assert!(review_cleanup(&entry,&peer).is_err(),"missing peer");
        fs::write(&peer,b"backup DATA").unwrap();
        assert!(review_cleanup(&entry,&peer).is_err(),"same length, different bytes");
        assert_eq!(fs::read(&file).unwrap(),b"backup data");
        fs::write(&peer,b"backup data").unwrap();
        assert!(review_cleanup(&entry,&file).is_err(),"cannot compare to the backup itself");
        assert!(review_cleanup(&entry,&sibling).is_err(),"cannot use another recovery slot as the kept copy");
        let lock=open_locked(&file).unwrap();
        assert!(review_cleanup(&entry,&peer).is_err(),"locked backup cannot be removed");
        drop(lock);
        review_cleanup(&entry,&peer).expect("identical, unlinked primary-only files on a local NTFS volume");
        assert!(!file.exists());assert_eq!(fs::read(&peer).unwrap(),b"backup data");
        assert_eq!(fs::read(&sibling).unwrap(),b"unrelated!");
        assert!(root.exists(),"no recursive purge, plan/root not removed");
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn cleanup_refuses_named_streams_on_either_file(){
        let(d,root,file)=sample("cleanup-ads");
        let peer=d.join("copy.txt");fs::write(&peer,b"backup data").unwrap();
        fs::write(stream_path(&peer),b"peer extra").unwrap();
        let entry=get_entry(&root,&file);
        assert!(review_cleanup(&entry,&peer).is_err());
        assert_eq!(fs::read(&file).unwrap(),b"backup data");
        fs::remove_file(stream_path(&peer)).unwrap();
        fs::write(stream_path(&file),b"original extra").unwrap();
        let entry=get_entry(&root,&file);
        assert!(review_cleanup(&entry,&peer).is_err());
        assert_eq!(fs::read(stream_path(&file)).unwrap(),b"original extra");
        assert_eq!(fs::read(&peer).unwrap(),b"backup data");
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn mutated_recovery_parent_refuses_restore_and_cleanup_even_for_same_file_object(){
        let(d,root,file)=sample("changed-parent");
        let entry=get_entry(&root,&file);
        let old=root.join("old-previous");
        fs::rename(root.join("previous"),&old).unwrap();
        fs::create_dir(root.join("previous")).unwrap();
        fs::rename(old.join("0001.file"),&file).unwrap();
        let peer=d.join("copy.txt");fs::write(&peer,b"backup data").unwrap();
        assert_eq!(replace_stamp(&file).unwrap().index,entry.stamp.index);
        assert!(review_restore(&entry,&d.join("restore.txt")).is_err());
        assert!(review_cleanup(&entry,&peer).is_err());
        assert_eq!(fs::read(&file).unwrap(),b"backup data");
        assert!(!d.join("restore.txt").exists());
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn reviewed_restore_refuses_replaced_target_parent(){
        let(d,root,file)=sample("review-restore-parent");
        let entry=get_entry(&root,&file);
        let output=d.join("output");fs::create_dir(&output).unwrap();
        let target=output.join("restored.txt");
        let review=Review::capture(entry,target.clone(),Action::Restore).unwrap();
        let old=d.join("old-output");fs::rename(&output,&old).unwrap();
        fs::create_dir(&output).unwrap();
        assert!(review.execute().is_err());
        assert!(file.exists());assert!(!target.exists());
        assert!(!old.join("restored.txt").exists());
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn reviewed_copy_and_cleanup_refuse_replaced_peer_parent(){
        let(d,root,file)=sample("review-peer-parent");
        let entry=get_entry(&root,&file);
        let output=d.join("output");fs::create_dir(&output).unwrap();
        let peer=output.join("copy.txt");fs::write(&peer,b"backup data").unwrap();
        let target=output.join("new.txt");
        let cleanup=Review::capture(entry.clone(),peer.clone(),Action::Cleanup).unwrap();
        let copy=Review::capture(entry,target.clone(),Action::Copy).unwrap();
        let old=d.join("old-output");fs::rename(&output,&old).unwrap();
        fs::create_dir(&output).unwrap();
        fs::rename(old.join("copy.txt"),&peer).unwrap();
        assert!(cleanup.execute().is_err());assert!(copy.execute().is_err());
        assert!(file.exists());assert!(peer.exists());assert!(!target.exists());
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn reviewed_cleanup_refuses_replaced_peer_even_if_bytes_match(){
        let(d,root,file)=sample("review-peer");
        let entry=get_entry(&root,&file);
        let peer=d.join("copy.txt");fs::write(&peer,b"backup data").unwrap();
        let review=Review::capture(entry,peer.clone(),Action::Cleanup).unwrap();
        let old=d.join("old-copy.txt");fs::rename(&peer,&old).unwrap();
        fs::write(&peer,b"backup data").unwrap();
        assert!(review.execute().is_err());
        assert_eq!(fs::read(&file).unwrap(),b"backup data");
        assert_eq!(fs::read(&peer).unwrap(),b"backup data");
        assert_eq!(fs::read(&old).unwrap(),b"backup data");
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn reviewed_cleanup_refuses_changed_peer_content(){
        let(d,root,file)=sample("review-peer-change");
        let entry=get_entry(&root,&file);
        let peer=d.join("copy.txt");fs::write(&peer,b"backup data").unwrap();
        let review=Review::capture(entry,peer.clone(),Action::Cleanup).unwrap();
        fs::write(&peer,b"changed length and content").unwrap();
        assert!(review.execute().is_err());
        assert_eq!(fs::read(&file).unwrap(),b"backup data");
        assert_eq!(fs::read(&peer).unwrap(),b"changed length and content");
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn review_is_frozen_and_cancel_never_starts_mutation(){
        let(d,root,file)=sample("review");
        let peer=d.join("copy.txt");fs::write(&peer,b"backup data").unwrap();
        let mut m=Manager::new(0,root.clone(),scan(&root).unwrap());
        m.selected=Some(0);m.target.set_text(peer.to_str().unwrap());
        m.begin(Action::Cleanup);
        let review=m.review.as_ref().unwrap();
        assert_eq!(review.target,peer);assert_eq!(review.entry.path,file);
        m.target.set_text(d.join("elsewhere.txt").to_str().unwrap());
        assert_eq!(m.review.as_ref().unwrap().target,peer,"edited fields cannot retarget a pending review");
        // Even if a stale main-page event is delivered, confirmation is the only operation.
        m.click(COPY,Button::Left,0.0,0.0,&mut Cx::default());
        assert!(!m.working);assert!(m.review.is_some());assert!(file.exists());
        m.click(BACK,Button::Left,0.0,0.0,&mut Cx::default());
        assert!(m.review.is_none());assert!(!m.working);
        assert_eq!(fs::read(&file).unwrap(),b"backup data");
        assert_eq!(fs::read(&peer).unwrap(),b"backup data");
        fs::remove_dir_all(d).unwrap();
    }
    fn export_sample(tag:&str)->(PathBuf,PathBuf,Vec<Entry>){
        let d=scratch(tag);let root=d.join(REPLACEMENT);
        let previous=root.join("previous");let incoming=root.join("incoming");
        fs::create_dir_all(&previous).unwrap();fs::create_dir_all(&incoming).unwrap();
        fs::write(previous.join("0001.file"),b"previous").unwrap();
        fs::write(incoming.join("0001.file"),b"incoming").unwrap();
        let output=d.join("export");fs::create_dir(&output).unwrap();
        let entries=scan(&d).unwrap().entries;assert_eq!(entries.len(),2);
        (d,output,entries)
    }
    #[test]
    fn batch_export_maps_duplicate_leaf_names_and_keeps_originals(){
        let(d,output,items)=export_sample("export-complete");
        let plan=ExportPlan::capture(items.clone(),output.clone()).unwrap();
        let mut progress=Vec::new();
        assert_eq!(plan.execute(&AtomicBool::new(false),|n|progress.push(n)).unwrap(),2);
        assert_eq!(progress,vec![1,2]);
        let map=fs::read_to_string(output.join(EXPORT_MAP)).unwrap();
        for (i,item) in items.iter().enumerate(){
            assert_eq!(fs::read(output.join(export_name(i))).unwrap(),fs::read(&item.path).unwrap());
            assert!(map.contains(&format!("PLANNED {}",export_name(i))));
            assert!(map.contains(&format!("VERIFIED {} | creation/modified times matched on copy handle | hidden/archive/not-indexed flags matched | source primary stream only at inspection",export_name(i))));
            let source=CopyTimes::read(&open_locked(&item.path).unwrap()).unwrap();
            assert_eq!(CopyTimes::read(&open_locked(&output.join(export_name(i))).unwrap()),Some(source));
        }
        assert!(ExportPlan::capture(items,output).is_err());
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn batch_export_rejects_stale_sources_and_late_preflight_collisions(){
        let(d,output,items)=export_sample("export-stale");
        let plan=ExportPlan::capture(items.clone(),output.clone()).unwrap();
        let collision=output.join(export_name(1));
        fs::write(&collision,b"keep").unwrap();
        assert!(plan.execute(&AtomicBool::new(false),|_|{}).is_err());
        assert!(!output.join(EXPORT_MAP).exists());
        assert_eq!(fs::read(&collision).unwrap(),b"keep");
        fs::remove_file(collision).unwrap();
        fs::write(&items[1].path,b"changed content and length").unwrap();
        assert!(plan.execute(&AtomicBool::new(false),|_|{}).is_err());
        assert!(!output.join(export_name(0)).exists());
        assert!(!output.join(EXPORT_MAP).exists());
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn batch_export_refuses_replaced_destination_folder(){
        let(d,output,items)=export_sample("export-destination");
        let plan=ExportPlan::capture(items,output.clone()).unwrap();
        let old=d.join("old export");fs::rename(&output,&old).unwrap();
        fs::create_dir(&output).unwrap();
        assert!(plan.execute(&AtomicBool::new(false),|_|{}).is_err());
        assert_eq!(fs::read_dir(&output).unwrap().count(),0);
        assert_eq!(fs::read_dir(&old).unwrap().count(),0);
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn batch_export_stops_between_verified_files_and_refuses_late_overwrite(){
        let(d,output,items)=export_sample("export-stop");
        let plan=ExportPlan::capture(items.clone(),output.clone()).unwrap();
        let cancel=AtomicBool::new(false);
        assert_eq!(plan.execute(&cancel,|_|cancel.store(true,Relaxed)).unwrap(),1);
        assert!(output.join(export_name(0)).exists());
        assert!(!output.join(export_name(1)).exists());
        let map=fs::read_to_string(output.join(EXPORT_MAP)).unwrap();
        assert!(map.contains("VERIFIED Recovered 0001.file"));
        assert!(!map.contains("VERIFIED Recovered 0002.file"));
        let other=d.join("another export");fs::create_dir(&other).unwrap();
        let plan=ExportPlan::capture(items.clone(),other.clone()).unwrap();
        let e=plan.execute(&AtomicBool::new(false),|_|fs::write(other.join(export_name(1)),b"late collision").unwrap()).unwrap_err();
        assert!(e.contains("1/2 verified"));
        assert_eq!(fs::read(other.join(export_name(1))).unwrap(),b"late collision");
        assert!(items.iter().all(|item|item.path.is_file()));
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn original_recovery_only_lists_numbered_slots_and_can_recover_without_plan(){
        let d=scratch("original");let root=d.join(ORIGINAL);fs::create_dir(&root).unwrap();
        fs::write(root.join("0012.file"),b"original").unwrap();fs::write(root.join("unrelated.txt"),b"untouched").unwrap();
        let c=scan(&root).unwrap();assert_eq!(c.entries.len(),1);assert_eq!(c.entries[0].kind,"Retained original");
        review_copy(&c.entries[0],&d.join("restored.bin")).unwrap();
        assert_eq!(fs::read(d.join("restored.bin")).unwrap(),b"original");
        assert_eq!(fs::read(root.join("0012.file")).unwrap(),b"original");
        fs::remove_dir_all(d).unwrap();
    }
}
