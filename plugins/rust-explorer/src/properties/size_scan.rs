//! Live, coalesced Properties size counting. No guessed percentage or total.
//! Disk I/O stays on the worker; the window displays the last observed totals.
use std::{fs::{File, OpenOptions}, os::windows::{fs::{MetadataExt, OpenOptionsExt}, io::AsRawHandle}, path::{Path, PathBuf},
    sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}}, time::{Duration, Instant}};
use windows_sys::Win32::{
    Foundation::HWND,
    Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_STANDARD_INFO,
        FileStandardInfo, GetFileInformationByHandle, GetFileInformationByHandleEx},
    UI::WindowsAndMessaging::PostMessageW,
};

const REPARSE:u32=0x400;
const REFRESH_INTERVAL:Duration=Duration::from_millis(100);

/// Query allocation without opening the file's data stream or following a
/// reparse point. A changing/unavailable file contributes an unknown allocation.
fn allocated(path:&Path,expected:u64)->Option<u64>{
    let f:File=OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ|FILE_SHARE_WRITE|FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(path).ok()?;
    let mut attrs:BY_HANDLE_FILE_INFORMATION=unsafe{std::mem::zeroed()};
    if unsafe{GetFileInformationByHandle(f.as_raw_handle(),&mut attrs)}==0||attrs.dwFileAttributes&(0x10|REPARSE)!=0{return None}
    let mut info:FILE_STANDARD_INFO=unsafe{std::mem::zeroed()};
    if unsafe{GetFileInformationByHandleEx(f.as_raw_handle(),FileStandardInfo,(&mut info as *mut FILE_STANDARD_INFO).cast(),size_of::<FILE_STANDARD_INFO>() as u32)}==0
        ||info.Directory!=0||info.EndOfFile<0||info.EndOfFile as u64!=expected||info.AllocationSize<0{return None}
    Some(info.AllocationSize as u64)
}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub(super) struct Totals{
    pub(super) files:u64,pub(super) dirs:u64,pub(super) bytes:u64,
    allocated:u64,allocated_files:u64,unknown:u64,skipped:u64,
}
impl Totals{
    fn record_allocation(&mut self,amount:Option<u64>){
        if let Some(n)=amount{self.allocated=self.allocated.saturating_add(n);self.allocated_files=self.allocated_files.saturating_add(1);}
        else{self.unknown=self.unknown.saturating_add(1);}
    }
    fn skip(&mut self){self.skipped=self.skipped.saturating_add(1);}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super) enum Phase{Running,Complete,Stopped,Failed}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super) struct View{pub(super) totals:Totals,pub(super) phase:Phase}

impl View{
    pub(super) fn running(&self)->bool{self.phase==Phase::Running}
    fn status(&self,partial:bool)->&'static str{
        match self.phase{Phase::Running=>"so far",Phase::Stopped=>"stopped · partial",Phase::Failed=>"unavailable",
            Phase::Complete if partial=>"partial",Phase::Complete=>""}
    }
    fn amount(&self,n:u64,partial:bool)->String{
        if self.phase==Phase::Failed{return "Unavailable".into()}
        let state=self.status(partial);
        if state.is_empty(){super::bytes(n)}else{format!("{} · {state} ({} bytes)",crate::size_text(n),n)}
    }
    pub(super) fn contains(&self)->String{
        if self.phase==Phase::Failed{return "Unavailable".into()}
        let t=self.totals;let mut text=format!("{} file{}, {} folder{}",t.files,if t.files==1{""}else{"s"},t.dirs,if t.dirs==1{""}else{"s"});
        let state=self.status(t.skipped>0);
        if !state.is_empty(){text.push_str(&format!(" · {state}"))}
        if t.skipped>0{text.push_str(&format!(" · {} skipped",t.skipped))}
        text
    }
    pub(super) fn size(&self)->String{self.amount(self.totals.bytes,self.totals.skipped>0)}
    pub(super) fn logical_bytes(&self)->String{
        if self.phase==Phase::Failed{return "Unavailable".into()}
        let state=self.status(self.totals.skipped>0);
        if state.is_empty(){self.totals.bytes.to_string()}else{format!("{} · {state}",self.totals.bytes)}
    }
    pub(super) fn disk(&self,is_folder:bool)->String{
        let t=self.totals;
        if self.phase==Phase::Failed{return "Unavailable".into()}
        if t.allocated_files==0&&t.files>0{
            if self.phase==Phase::Running{
                return if is_folder{format!("Not measured yet · {} files found",t.files)}else{"Reading allocation · 1 file".into()}
            }
            return if self.phase==Phase::Stopped{"Not measured · stopped".into()}else{format!("Unavailable · {} unmeasured",t.unknown)}
        }
        let mut text=self.amount(t.allocated,t.unknown>0||t.skipped>0);
        if t.unknown>0{text.push_str(&format!(" · {} unmeasured",t.unknown))}
        text
    }
}

/// Observe each discovered item before its potentially slower allocation query.
/// A false callback cancels between filesystem operations. Traversal is not
/// a filesystem snapshot; live files may change and inaccessible paths are skipped.
fn walk(root:&Path,mut observe:impl FnMut(Totals)->bool)->Option<Totals>{
    let mut s=Totals::default();let mut dirs=vec![root.to_path_buf()];
    while let Some(p)=dirs.pop(){
        if !observe(s){return None}
        // Recheck before entering a queued folder; avoid ordinary directory links.
        if !std::fs::symlink_metadata(&p).is_ok_and(|m|m.is_dir()&&m.file_attributes()&REPARSE==0){
            s.skip();if !observe(s){return None}continue
        }
        let mut rd=match std::fs::read_dir(p){Ok(rd)=>rd,Err(_)=>{s.skip();if !observe(s){return None}continue}};
        loop{
            if !observe(s){return None}
            let Some(entry)=rd.next()else{break};
            let Ok(entry)=entry else{s.skip();if !observe(s){return None}continue};
            let path=entry.path();let Ok(m)=std::fs::symlink_metadata(&path)else{s.skip();if !observe(s){return None}continue};
            if m.file_attributes()&REPARSE!=0{s.skip();if !observe(s){return None}continue}
            if m.is_dir(){
                s.dirs=s.dirs.saturating_add(1);dirs.push(path);
            }else if m.is_file(){
                s.files=s.files.saturating_add(1);s.bytes=s.bytes.saturating_add(m.len());
                // Logical bytes are already known. Publish them before querying
                // allocation, so denied/slow handles do not hide useful progress.
                if !observe(s){return None}
                s.record_allocation(allocated(&path,m.len()));
            }else{s.skip();}
            if !observe(s){return None}
        }
    }
    Some(s)
}
#[derive(Clone,Copy)]
pub(super) enum Kind{Folder,File(u64)}
impl Kind{
    fn initial(self)->Totals{match self{Self::Folder=>Totals::default(),Self::File(bytes)=>Totals{files:1,bytes,..Totals::default()}}}
}

/// One latest-value mailbox. The wake message carries no allocation/pointer:
/// at most one pending wake per worker, even if the UI is busy or the window closes.
pub(super) struct Worker{
    inner:Mutex<(View,bool)>,
    cancelled:AtomicBool,
}
impl Worker{
    fn new(kind:Kind)->Self{Self{inner:Mutex::new((View{totals:kind.initial(),phase:Phase::Running},false)),cancelled:AtomicBool::new(false)}}
    fn publish(&self,view:View,wake:impl FnOnce()->bool)->bool{
        let mut state=self.inner.lock().unwrap_or_else(|e|e.into_inner());
        if self.cancelled.load(Ordering::Acquire){return false}
        state.0=view;
        if state.1{return true}
        state.1=true;
        if wake(){true}else{state.1=false;self.cancelled.store(true,Ordering::Release);false}
    }
    // The initial read does not consume a queued wake.
    pub(super) fn peek(&self)->View{
        self.inner.lock().unwrap_or_else(|e|e.into_inner()).0
    }
    /// Clear the pending flag while holding the same lock as the producer:
    /// a newer update either appears in this read or queues another wake.
    pub(super) fn latest(&self)->View{
        let mut state=self.inner.lock().unwrap_or_else(|e|e.into_inner());
        state.1=false;state.0
    }
    pub(super) fn stop(&self)->View{
        self.cancelled.store(true,Ordering::Release);
        let mut state=self.inner.lock().unwrap_or_else(|e|e.into_inner());
        state.1=false;
        if state.0.phase==Phase::Running{state.0.phase=Phase::Stopped;}
        state.0
    }
}
pub(super) fn launch(path:PathBuf,kind:Kind,hwnd:isize,message:u32)->Arc<Worker>{
    let worker=Arc::new(Worker::new(kind));
    let task=worker.clone();
    let spawn=std::thread::Builder::new().name("wr-properties-size".into()).spawn(move||{
        let wake=||unsafe{PostMessageW(hwnd as HWND,message,0,0)!=0};
        let mut last:Option<Instant>=None;
        let mut sent=kind.initial();
        let mut observe=|totals:Totals|{
            if task.cancelled.load(Ordering::Acquire){return false}
            if totals!=sent&&last.is_none_or(|at|at.elapsed()>=REFRESH_INTERVAL){
                if !task.publish(View{totals,phase:Phase::Running},&wake){return false}
                sent=totals;last=Some(Instant::now());
            }
            true
        };
        let final_totals=match kind{
            Kind::Folder=>walk(&path,&mut observe),
            Kind::File(size)=>{
                let mut totals=kind.initial();
                if !observe(totals){return}
                totals.record_allocation(allocated(&path,size));
                Some(totals)
            }
        };
        if let Some(totals)=final_totals{task.publish(View{totals,phase:Phase::Complete},&wake);}
    });
    if spawn.is_err(){
        worker.publish(View{totals:kind.initial(),phase:Phase::Failed},||unsafe{PostMessageW(hwnd as HWND,message,0,0)!=0});
    }
    worker
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn progressive_walk_observes_actual_counts_before_completion(){
        let root=std::env::temp_dir().join(format!("wr-properties-progress-{}",std::process::id()));
        std::fs::create_dir_all(root.join("nested")).unwrap();
        std::fs::write(root.join("one.txt"),b"123").unwrap();
        std::fs::write(root.join("nested").join("two.txt"),b"12345").unwrap();
        let mut seen=Vec::new();
        let final_totals=walk(&root,|s|{seen.push(s);true}).unwrap();
        assert!(seen.iter().any(|s|s.files==1&&s.bytes>0&&s.bytes<8));
        assert!(seen.iter().any(|s|s.files>s.allocated_files+s.unknown),"logical size is observed before allocation");
        assert!(seen.windows(2).all(|w|w[0].files<=w[1].files&&w[0].dirs<=w[1].dirs&&w[0].bytes<=w[1].bytes&&w[0].allocated<=w[1].allocated));
        assert_eq!((final_totals.files,final_totals.dirs,final_totals.bytes),(2,1,8));
        assert_eq!(final_totals.allocated_files+final_totals.unknown,2);
        assert!(walk(&root,|s|s.files==0).is_none(),"cancel after observing the first file");
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]fn mailbox_coalesces_updates_and_stop_freezes_progress(){
        let w=Worker::new(Kind::Folder);let mut wakes=0;
        let first=View{totals:Totals{files:1,bytes:100,..Totals::default()},phase:Phase::Running};
        let next=View{totals:Totals{files:2,bytes:300,..Totals::default()},phase:Phase::Running};
        assert!(w.publish(first,||{wakes+=1;true}));
        assert!(w.publish(next,||{wakes+=1;true}));
        assert_eq!(wakes,1);assert_eq!(w.latest(),next);
        assert!(w.publish(first,||{wakes+=1;true}));assert_eq!(wakes,2);
        assert_eq!(w.stop().phase,Phase::Stopped);
        assert!(!w.publish(next,||panic!("cancelled worker must not wake UI")));
        assert_eq!(w.latest().totals,first.totals);
    }
    #[test]fn display_distinguishes_progress_completion_partial_and_unknown(){
        let mut v=View{totals:Totals{files:2,dirs:1,bytes:1024,allocated:4096,allocated_files:1,..Totals::default()},phase:Phase::Running};
        assert!(v.contains().contains("2 files, 1 folder · so far"));
        assert!(v.size().contains("so far")&&v.size().contains("1024 bytes"));
        assert!(v.disk(true).contains("so far"));
        assert_eq!(v.logical_bytes(),"1024 · so far");
        v.phase=Phase::Complete;v.totals.unknown=1;
        assert!(!v.size().contains("so far"));assert!(v.disk(true).contains("partial"));
        v.totals.skipped=1;assert!(v.contains().contains("1 skipped"));assert!(v.size().contains("partial"));
        v.phase=Phase::Stopped;assert!(v.size().contains("stopped"));
        let file=View{totals:Kind::File(512).initial(),phase:Phase::Running};
        assert_eq!(file.totals.bytes,512);assert!(file.disk(false).contains("1 file"));
        let failed=View{totals:Totals{unknown:1,..file.totals},phase:Phase::Complete};
        assert!(failed.disk(false).starts_with("Unavailable"));
    }
    #[test]fn empty_folder_is_zero_not_unknown(){
        let v=View{totals:Totals::default(),phase:Phase::Complete};
        assert_eq!(v.contains(),"0 files, 0 folders");
        assert!(v.size().contains("0 bytes"));assert!(v.disk(true).contains("0 bytes"));
    }
}
