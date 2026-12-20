//! Background file jobs, faster than the shell's: copying (several files at once on SSDs, unbuffered I/O for big files),
//! ZIP packing (files compressed on all cores, by our own deflate) and unpacking ZIP / 7z. Progress shows in the status line (`status_text`),
//! the end comes to the window as WM_JOB.
use std::{
    fs,
    collections::{VecDeque,HashMap,HashSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicU8, AtomicIsize, Ordering::Relaxed},
    },
    time::Instant,
};
use winrust_common::{t, tf};

pub(crate) mod recovery;
pub(crate) mod device_export;

pub struct Progress {
    pub what: String, // "Copying", "Packing x.zip"...
    pub files: AtomicU64,
    pub total_files: AtomicU64,
    pub bytes: AtomicU64,
    pub total_bytes: AtomicU64,
    pub(crate) cancel: AtomicBool,
    control: Mutex<()>,
    pub(crate) paused: AtomicBool,
    pub(crate) pausable: AtomicBool,
    pub(crate) finalizing: AtomicBool,
    // Shell work units are estimates, NOT bytes or item counts.
    pub(crate) system_assisted: AtomicBool,
    shell_work: AtomicU64,
    pub(crate) popup_open: AtomicBool,
    pub(crate) popup_hwnd: AtomicIsize,
    pub(crate) waiting_conflict: AtomicBool,
    pub(crate) conflict_hwnd: AtomicIsize,
    pub(crate) current: Mutex<String>,
    pub(crate) route: Mutex<String>, // Esc: packing and unpacking stop at the next step
    pub(crate) done: AtomicBool, // this job's own end: its ticker stops on it, not on the shared scheduler
    started: Instant,
}

impl Progress {
    fn new(what: String) -> Arc<Progress> {
        Arc::new(Progress { what, files: 0.into(), total_files: 0.into(), bytes: 0.into(), total_bytes: 0.into(), cancel: false.into(), control: Mutex::new(()), paused: false.into(), pausable: false.into(), finalizing: false.into(), system_assisted: false.into(), shell_work: 0.into(), popup_open: false.into(), popup_hwnd: 0.into(), waiting_conflict: false.into(), conflict_hwnd: 0.into(), current: Mutex::new(String::new()), route: Mutex::new(String::new()), done: false.into(), started: Instant::now() })
    }

    pub(crate) fn fraction(&self) -> Option<f64> {
        if self.system_assisted.load(Relaxed) {
            let work = self.shell_work.load(Relaxed);
            let total = work >> 32;
            return (total > 0).then(|| (work as u32 as f64 / total as f64).clamp(0.0, 1.0));
        }
        let (b,tb,f,tf) = (self.bytes.load(Relaxed), self.total_bytes.load(Relaxed), self.files.load(Relaxed), self.total_files.load(Relaxed));
        if tb > 0 { Some((b as f64 / tb as f64).clamp(0.0,1.0)) }
        else if tf > 0 { Some((f as f64 / tf as f64).clamp(0.0,1.0)) }
        else { None }
    }
    pub(crate) fn system_progress(&self, total: u32, done: u32) {
        self.shell_work.store((u64::from(total) << 32) | u64::from(done.min(total)), Relaxed);
    }
    pub(crate) fn cancelled(&self) -> bool {
        self.cancel.load(Relaxed)
    }
    pub(crate) fn request_cancel(&self){let _guard=self.control.lock().unwrap();if !self.finalizing.load(Relaxed){self.cancel.store(true,Relaxed);self.paused.store(false,Relaxed);}}
    pub(crate) fn toggle_pause(&self){let _guard=self.control.lock().unwrap();if self.pausable.load(Relaxed)&&!self.finalizing.load(Relaxed)&&!self.cancelled(){self.paused.fetch_xor(true,Relaxed);}}
    fn begin_finalize(&self)->bool{let _guard=self.control.lock().unwrap();if self.cancelled(){return false}self.finalizing.store(true,Relaxed);self.paused.store(false,Relaxed);true}
    fn wait_copy(&self) -> bool {
        while self.paused.load(Relaxed) && !self.cancelled() { std::thread::sleep(std::time::Duration::from_millis(35)); }
        !self.cancelled()
    }
}

static JOB: Mutex<Option<Arc<Progress>>> = Mutex::new(None);
type Work=Box<dyn FnOnce(&Arc<Progress>)->Result<(),String>+Send+'static>;
struct JobSpec{owner:isize,what:String,cut:Option<(Vec<PathBuf>,u32)>,work:Work,queued:bool,ticket:i32,queue_route:Option<(QueueKind,String,String)>}
/// Explicitly admitted operation classes. A clipboard move needs its own
/// guarded worker; ordinary copy eligibility must never admit a cut.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum QueueKind{Copy,Cut,Recycle}
impl QueueKind{
    pub(crate) fn label(self)->&'static str{match self{Self::Copy=>"Copy",Self::Cut=>"Move",Self::Recycle=>"Recycle"}}
}
/// The immutable identity and reviewed route of a waiting transfer.
#[derive(Clone,Debug,PartialEq,Eq)]
pub(crate) struct QueueEntry{pub(crate) ticket:i32,pub(crate) kind:QueueKind,pub(crate) source:String,pub(crate) destination:String}
// Keep the ticket range distinct from the popup’s fixed control IDs.
pub(crate) const QUEUE_TICKET_BASE:i32=1000;
#[derive(Default)]
struct Scheduler{running:bool,exclusive:bool,pending:VecDeque<JobSpec>,last_ticket:i32}
enum Admission{Start(JobSpec),Queued(usize),Rejected}
const QUEUE_LIMIT:usize=16;
impl Scheduler{
    fn reserve_exclusive(&mut self)->bool{
        if self.running||self.exclusive||!self.pending.is_empty(){return false}
        self.exclusive=true;true
    }
    fn admit(&mut self,mut job:JobSpec,queueable:bool)->Admission{
        if self.exclusive{return Admission::Rejected}
        if !self.running{self.running=true;return Admission::Start(job)}
        let eligible=matches!((job.queue_route.as_ref().map(|(kind,_,_)|*kind),job.cut.is_some()),(Some(QueueKind::Copy),false)|(Some(QueueKind::Recycle),false)|(Some(QueueKind::Cut),true));
        if !queueable||!eligible||self.pending.len()>=QUEUE_LIMIT{return Admission::Rejected}
        // Never reuse an ID, even after a job starts or is cancelled. A delayed
        // click on an old row must not cancel a newly admitted job.
        let Some(ticket)=self.last_ticket.max(QUEUE_TICKET_BASE-1).checked_add(1) else{return Admission::Rejected};
        self.last_ticket=ticket;job.ticket=ticket;job.queued=true;self.pending.push_back(job);Admission::Queued(self.pending.len())
    }
    fn complete(&mut self)->Option<JobSpec>{
        let next=self.pending.pop_front();self.running=next.is_some();next
    }
    /// A job already taken by the worker is deliberately not cancellable here.
    fn drop_ticket(&mut self,ticket:i32)->Option<JobSpec>{
        let index=self.pending.iter().position(|j|j.ticket==ticket)?;
        self.pending.remove(index)
    }
    fn entries(&self)->Vec<QueueEntry>{self.pending.iter().filter_map(|j|{
        let (kind,source,destination)=j.queue_route.as_ref()?;
        Some(QueueEntry{ticket:j.ticket,kind:*kind,source:source.clone(),destination:destination.clone()})
    }).collect()}
}
static SCHEDULER:Mutex<Scheduler>=Mutex::new(Scheduler{running:false,exclusive:false,pending:VecDeque::new(),last_ticket:0});
// Recovery and device removal operate outside the transfer queue. Reserve
// the same admission gate for their entire operation, including worker start.
pub(crate) struct ExclusiveSlot;
impl ExclusiveSlot{
    pub(crate) fn acquire()->Option<Self>{
        let reserved=SCHEDULER.lock().unwrap().reserve_exclusive();
        if reserved{Some(Self)}else{None}
    }
}
impl Drop for ExclusiveSlot{
    fn drop(&mut self){SCHEDULER.lock().unwrap().exclusive=false;}
}
pub(crate) fn queued_count()->usize{SCHEDULER.lock().unwrap().pending.len()}
/// Removes only the exact waiting transfer displayed in the popup.
pub(crate) fn skip_ticket(ticket:i32)->bool{
    let job=SCHEDULER.lock().unwrap().drop_ticket(ticket);
    match job{
        Some(j)=>{crate::fm::live::post_boxed(j.owner,crate::fm::live::MSG_SAY,format!("Queued transfer skipped: {}",j.queue_route.as_ref().map_or(j.what.as_str(),|(_,source,_)|source.as_str())));true}
        None=>false,
    }
}
/// Snapshot in FIFO order; every row carries its own lifetime-stable ID.
pub(crate) fn queued_entries()->Vec<QueueEntry>{SCHEDULER.lock().unwrap().entries()}
pub(crate) fn clear_pending()->usize{
    let removed=std::mem::take(&mut SCHEDULER.lock().unwrap().pending);
    let count=removed.len();
    let owners:std::collections::HashSet<_>=removed.iter().map(|j|j.owner).collect();
    for owner in owners{
        crate::fm::live::post_boxed(owner,crate::fm::live::MSG_SAY,"Queued transfers cancelled.".to_owned());
    }
    count
}

/// The label of the job that runs and how far it is, 0 to 1 (None while its size is not known yet): what the window's status line draws.
pub fn progress() -> Option<(String, Option<f32>)> {
    let p = JOB.lock().unwrap().clone()?;
    let (b,tb)=(p.bytes.load(Relaxed),p.total_bytes.load(Relaxed));
    let frac=p.fraction().map(|f|f as f32);
    // "Copying Temp  ·  46%  ·  112 MB/s": the design's label, with how far and how fast
    let mut label = p.what.clone();
    if let Some(x) = frac {
        label += &format!("  \u{00B7}  {}%", (x * 100.0).round());
    }
    if tb > 0 && !p.system_assisted.load(Relaxed) {
        let secs = p.started.elapsed().as_secs_f64().max(0.1);
        label += &format!("  \u{00B7}  {}", tf!("{}/с", "{}/s", ja: "{}/秒", pt: "{}/s", zh: "{}/秒", super::size_text((b as f64 / secs) as u64)));
    }
    let queued=queued_count();if queued>0{label+=&format!("  ·  {queued} queued");}
    Some((label, frac))
}

pub fn show_progress() {
    let p=JOB.lock().unwrap().clone();
    if let Some(p)=p { crate::transfer_popup::show(p); }
}

pub fn busy() -> bool {
    let s=SCHEDULER.lock().unwrap();s.running||s.exclusive
}

/// Asks the running job to stop: a copy stops inside the file it is on (what was copied before stays, a move deletes nothing), a pack
/// or unpack removes its half-made archive or folder. Only a 7z unpack cannot be stopped (its library has no hook).
pub fn cancel() {
    if let Some(p) = JOB.lock().unwrap().as_ref() {
        p.request_cancel();
    }
}

/// Each completion owns its exact clipboard transaction, not a shared global
/// pending cut which could be consumed by a different job's late message.
pub(crate) struct JobDone {
    pub(crate) error: Option<String>,
    pub(crate) cut: Option<(Vec<PathBuf>, u32)>,
}

fn spawn(h: isize, what: String, f: impl FnOnce(&Arc<Progress>) -> Result<(), String> + Send + 'static) -> bool {
    spawn_with_cut(h, what, None, f)
}

/// Runs the operation on a worker; the completion is posted to h as WM_JOB.
fn spawn_with_cut(h: isize, what: String, cut: Option<(Vec<PathBuf>,u32)>, f: impl FnOnce(&Arc<Progress>) -> Result<(), String> + Send + 'static) -> bool {
    schedule(h,what,cut,None,f)
}
fn schedule(h:isize,what:String,cut:Option<(Vec<PathBuf>,u32)>,queue_route:Option<(QueueKind,String,String)>,f:impl FnOnce(&Arc<Progress>)->Result<(),String>+Send+'static)->bool{
    let queueable=queue_route.is_some();
    let label=queue_route.as_ref().map_or("Transfer",|(kind,_,_)|kind.label());
    let admission=SCHEDULER.lock().unwrap().admit(JobSpec{owner:h,what,cut,work:Box::new(f),queued:false,ticket:0,queue_route},queueable);
    match admission{
        Admission::Start(job)=>{launch_job(job);true}
        Admission::Queued(n)=>{
            crate::fm::live::post_boxed(h,crate::fm::live::MSG_SAY,format!("{label} queued ({n} waiting)."));
            true
        }
        Admission::Rejected=>false,
    }
}
fn launch_job(job:JobSpec){
    let JobSpec{owner:h,what,cut,work:f,queued,..}=job;
    let p=Progress::new(what);
    *JOB.lock().unwrap() = Some(p.clone());
    let delayed=p.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(450));
        // Never put the progress window over a question that must be answered first.
        while delayed.waiting_conflict.load(Relaxed) && !delayed.done.load(Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        if !delayed.done.load(Relaxed) && !delayed.cancelled() {
            crate::transfer_popup::show_automatically(delayed);
        }
    });
    let ticker = std::thread::spawn({
        let p = p.clone();
        move || {
            // tell the window a few times a second while the job runs: it draws the progress
            while !p.done.load(Relaxed) {
                unsafe { windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(h as _, super::fm::live::MSG_TICK, 0, 0) };
                let popup=p.popup_hwnd.load(Relaxed);
                if popup!=0 { winrust_ui::window::post(popup,crate::transfer_popup::TICK,0,0); }
                let question=p.conflict_hwnd.load(Relaxed);
                if question!=0 { winrust_ui::window::post(question,crate::transfer_popup::TICK,0,0); }
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            drop(p);
        }
    });
    std::thread::spawn(move || {
        // A queued request whose originating Explorer window disappeared
        // is not executed in the background.
        let r=if queued&&unsafe{windows_sys::Win32::UI::WindowsAndMessaging::IsWindow(h as _)}==0{
            Err("Queued transfer cancelled: originating window closed.".into())
        }else{f(&p)};
        *JOB.lock().unwrap() = None;
        p.done.store(true, Relaxed);
        let popup=p.popup_hwnd.load(Relaxed);
        if popup!=0 { winrust_ui::window::post(popup,crate::transfer_popup::TICK,0,0); }
        let _ = ticker.join();
        let msg = Box::into_raw(Box::new(JobDone { error: r.err(), cut }));
        unsafe {
            if windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(h as _, super::WM_JOB, msg as usize, 0) == 0 {
                drop(Box::from_raw(msg));
            }
        }
        let next=SCHEDULER.lock().unwrap().complete();
        if let Some(next)=next{launch_job(next);}
    });
}

/// Delete only the explicitly selected paths. Recycle uses the Windows storage API
/// silently (never an Explorer window); permanent removal uses Rust's filesystem API.
/// The count measures selected items, not descendants. Cancel stops before the next item.
pub fn delete(h: isize, paths: Vec<PathBuf>, permanent: bool) -> bool {
    if paths.is_empty() { return false; }
    spawn(h, if permanent { "Deleting permanently".into() } else { "Moving to Recycle Bin".into() }, move |p| {
        p.total_files.store(paths.len() as u64, Relaxed);
        *p.route.lock().unwrap() = if permanent { "Permanent deletion".into() } else { "Recycle Bin".into() };
        p.pausable.store(true, Relaxed);
        // A worker needs its own COM apartment for the silent recycling service.
        use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
        let com = !permanent && unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok() };
        if !permanent && !com { return Err("Could not initialize the recycling service. Nothing deleted.".into()); }
        struct Apartment(bool);
        impl Drop for Apartment { fn drop(&mut self) { if self.0 { unsafe { CoUninitialize() }; } } }
        let _apartment = Apartment(com);
        let mut failed = Vec::new();
        let mut removed = 0usize;
        for path in paths {
            if !p.wait_copy() { return Err(format!("Deletion cancelled. {removed} selected item(s) completed; remaining items were not processed.{}",
                if failed.is_empty() { String::new() } else { format!("\n{}", failed.join("\n")) })); }
            *p.current.lock().unwrap() = path.display().to_string();
            match delete_one(&path, permanent) {
                Ok(()) => removed += 1,
                Err(e) => failed.push(format!("{}: {e}", path.display())),
            }
            p.files.fetch_add(1, Relaxed);
        }
        if failed.is_empty() { Ok(()) } else {
            Err(format!("{removed} item(s) completed; {} failed:\n{}", failed.len(), failed.join("\n")))
        }
    })
}

fn delete_one(path: &Path, permanent: bool) -> Result<(), String> {
    if !path.is_absolute() || path.file_name().is_none() || path.components().any(|c| matches!(c, std::path::Component::ParentDir)) ||
        path.components().any(|c| c.as_os_str().eq_ignore_ascii_case("$Recycle.Bin")) {
        return Err("Not a deletable filesystem item".into());
    }
    let m = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if permanent {
        // Windows remove_dir_all does not follow symlinks or directory junctions.
        use std::os::windows::fs::MetadataExt;
        let result = if m.is_dir() {
            if m.file_attributes() & 0x400 != 0 { fs::remove_dir(path) } else { fs::remove_dir_all(path) }
        } else { fs::remove_file(path) };
        return result.map_err(|e| e.to_string());
    }
    // Remote/unsupported volumes must never silently become permanent deletes.
    let mut components = path.components();
    let root = match components.next() {
        Some(std::path::Component::Prefix(prefix)) if matches!(prefix.kind(), std::path::Prefix::Disk(_)) =>
            PathBuf::from(prefix.as_os_str()).join("\\"),
        _ => return Err("This location cannot be recycled. Use Shift+Delete only if you want permanent deletion.".into()),
    };
    let root = crate::w(&root.to_string_lossy());
    if unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(root.as_ptr()) } != 3 {
        return Err("This drive cannot be safely recycled. No permanent deletion was attempted.".into());
    }
    crate::sh::fileop(std::ptr::null_mut(), crate::sh::Op::Delete, &[path.to_path_buf()], &PathBuf::new())
        .map_err(|e| e.to_string())
}

// ---------- walking ----------

/// A file or folder to create: (source, path relative to the destination, size; None = folder).
type Entry = (PathBuf, PathBuf, Option<u64>);

/// Everything under `src`, folders before their contents. Links and junctions to folders are not followed (no loops).
fn walk(src: &Path, rel: PathBuf, out: &mut Vec<Entry>) -> std::io::Result<()> {
    walk_links(src, rel, out, &mut vec![])
}

/// [`walk`] that also says which folder links it left out.
fn walk_links(src: &Path, rel: PathBuf, out: &mut Vec<Entry>, links: &mut Vec<PathBuf>) -> std::io::Result<()> {
    let md = fs::symlink_metadata(src)?;
    use std::os::windows::fs::MetadataExt;
    if md.file_attributes() & 0x400 != 0 && (md.is_dir() || fs::metadata(src).is_ok_and(|m| m.is_dir())) {
        links.push(src.to_path_buf());
    } else if md.is_dir() {
        out.push((src.to_path_buf(), rel.clone(), None));
        for e in fs::read_dir(src)? {
            let e = e?;
            walk_links(&e.path(), rel.join(e.file_name()), out, links)?;
        }
    } else {
        out.push((src.to_path_buf(), rel, Some(fs::metadata(src).map_or(md.len(), |m| m.len()))));
    }
    Ok(())
}

/// `name`, or "name (2).ext", "name (3).ext"... the first that does not exist in `dir`.
pub fn free_name(dir: &Path, name: &str, is_dir: bool) -> PathBuf {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !is_dir && !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    // only "not found" means the name is free: access denied or a network glitch on a name that is there must not hand it out (the copy
    // would merge into that folder). Any other error counts as taken; after 10,000 tries (a name Windows refuses outright, which no
    // number helps) the last candidate is returned and the operation reports the real error.
    let free = |p: &Path| fs::symlink_metadata(p).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
    let cand = |n: u32| dir.join(if n == 1 { name.to_string() } else { format!("{stem} ({n}){ext}") });
    (1..10_000).map(cand).find(|p| free(p)).unwrap_or_else(|| cand(10_000))
}

/// Creates the file `path` for writing, or "name (2).ext"... when that name is taken. The name is claimed by the creation itself
/// (`create_new`), not by a look beforehand: a file that appeared after the name was picked is never truncated. Gives the file and
/// the path it got.
pub fn create_free_file(path: &Path) -> std::io::Result<(fs::File, PathBuf)> {
    reserve(path, false, |p| fs::OpenOptions::new().write(true).create_new(true).open(p))
}

/// [`create_free_file`] for a folder (`create_dir`: the parent must exist).
pub fn create_free_dir(path: &Path) -> std::io::Result<PathBuf> {
    reserve(path, true, |p| fs::create_dir(p)).map(|(_, p)| p)
}

fn reserve<T>(path: &Path, is_dir: bool, make: impl Fn(&Path) -> std::io::Result<T>) -> std::io::Result<(T, PathBuf)> {
    let dir = path.parent().unwrap_or(Path::new(""));
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mut p = path.to_path_buf();
    for _ in 0..100 {
        match make(&p) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => p = free_name(dir, &name, is_dir),
            r => return r.map(|t| (t, p)),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// Plain paths on a drive (not shell items like a phone or a library), and the destination not inside a source.
pub fn can_fast_copy(from: &[PathBuf], to: &Path) -> bool {
    if !to.is_dir() || !to.has_root() || from.is_empty() {return false}
    // Windows paths have aliases and are usually case-insensitive. Do not
    // walk a tree into itself via differently cased paths, mounts or links.
    let Ok(canonical_to)=fs::canonicalize(to) else{return false};
    let folded=|p:&Path|PathBuf::from(p.to_string_lossy().to_lowercase());
    let dest=folded(&canonical_to);
    from.iter().all(|p|{
        if !p.has_root(){return false}
        let Ok(meta)=fs::symlink_metadata(p) else{return false};
        if meta.is_dir() || fs::metadata(p).is_ok_and(|m|m.is_dir()) {
            fs::canonicalize(p).is_ok_and(|src|!dest.starts_with(folded(&src)))
        }else{true}
    })
}

/// Only a definite not-found is considered free. An unavailable path is never
/// treated as an invitation to overwrite an existing item.
fn destination_free(path: &Path) -> bool {
    fs::symlink_metadata(path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
}

/// The first available source for each name, in selection order, without
/// touching the destination. Later duplicates are conflicts too.
fn nonconflicting(from: &[PathBuf], to: &Path) -> Vec<PathBuf> {
    let mut names=std::collections::HashSet::new();
    from.iter().filter(|p| p.file_name().is_some_and(|n|
        names.insert(n.to_string_lossy().to_lowercase()) && destination_free(&to.join(n))
    )).cloned().collect()
}

pub fn clashes(from: &[PathBuf], to: &Path) -> bool {
    nonconflicting(from, to).len() != from.len()
}

/// Plan distinct destination names for the entire batch, not just the
/// files already present on disk. A late arrival must fail atomically at
/// creation/rename; we never merge into an existing destination directory.
fn plan_roots(from: &[PathBuf], to: &Path, keep_both: bool) -> Result<Vec<(PathBuf,PathBuf)>,String> {
    let mut reserved=std::collections::HashSet::new();
    let mut roots=Vec::with_capacity(from.len());
    for src in from {
        let name=src.file_name().ok_or_else(||format!("{}: no name",src.display()))?;
        let name=name.to_string_lossy();
        let (stem,ext)=match name.rsplit_once('.') {
            Some((s,e)) if !src.is_dir() && !s.is_empty()=>(s.to_owned(),format!(".{e}")),
            _=>(name.to_string(),String::new()),
        };
        let limit=if keep_both {10_000} else {1};
        let mut chosen=None;
        for n in 1..=limit {
            let candidate=if n==1 {name.to_string()} else {format!("{stem} ({n}){ext}")};
            let key=candidate.to_lowercase();
            if !reserved.contains(&key) && destination_free(&to.join(&candidate)) {
                reserved.insert(key);
                chosen=Some(PathBuf::from(candidate));
                break;
            }
        }
        roots.push((src.clone(),chosen.ok_or_else(||format!("Destination name unavailable: {}",to.join(&*name).display()))?));
    }
    Ok(roots)
}

/// The destination accepts new files without elevation (otherwise the shell copy asks for it).
pub fn writable(dir: &Path) -> bool {
    // `create_new`: a file that is already there (the user's own, or a probe left by a crash) is never truncated, and only a probe made
    // here is removed. A taken name tries the next one.
    for n in 0..8 {
        let t = dir.join(format!(".winrust-{}-{n}.tmp", std::process::id()));
        match fs::OpenOptions::new().write(true).create_new(true).open(&t) {
            Ok(_) => {
                let _ = fs::remove_file(&t);
                return true;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return false,
        }
    }
    false
}

/// Same volume: a move is a rename there, the shell does that instantly.
pub fn same_volume(a: &Path, b: &Path) -> bool {
    let root = |p: &Path| p.components().next().map(|c| c.as_os_str().to_string_lossy().to_lowercase());
    root(a).is_some() && root(a) == root(b)
}

// ---------- copying ----------

/// What was found out about each drive letter: 0 not asked yet, 1 solid state, 2 spinning disk. Asking opens the volume, which is not
/// free on a disk that is asleep or resetting, so it is asked once for each letter (until `clear_seek_cache`).
static SEEK_CACHE: [AtomicU8; 26] = [const { AtomicU8::new(0) }; 26];

/// The slot of `p`'s drive letter in `SEEK_CACHE` (`C:\...` and `\\?\C:\...`); none for a network path or a relative one.
fn drive_slot(p: &Path) -> Option<usize> {
    use std::path::{Component, Prefix};
    let Some(Component::Prefix(pre)) = p.components().next() else { return None };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = pre.kind() else { return None };
    let upper = letter.to_ascii_uppercase();
    upper.is_ascii_uppercase().then(|| (upper - b'A') as usize)
}

/// Forgets what was found about the drives: one came or went, and a letter may be another disk now.
pub(crate) fn clear_seek_cache() {
    for c in &SEEK_CACHE {
        c.store(0, Relaxed);
    }
}

/// Whether the volume of `p` is a spinning disk (seeking costs time: copy and pack one file at a time there, no walks of whole trees).
pub fn seek_penalty(p: &Path) -> bool {
    use windows_sys::Win32::{Foundation::*, Storage::FileSystem::*, System::{IO::DeviceIoControl, Ioctl::*}};
    let Some(slot) = drive_slot(p) else { return false };
    match SEEK_CACHE[slot].load(Relaxed) {
        1 => return false,
        2 => return true,
        _ => {}
    }
    let letter = (b'A' + slot as u8) as char;
    let dev: Vec<u16> = format!(r"\\.\{letter}:").encode_utf16().chain([0]).collect();
    unsafe {
        let h = CreateFileW(dev.as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut());
        if h == INVALID_HANDLE_VALUE {
            return false;
        }
        let q = STORAGE_PROPERTY_QUERY { PropertyId: StorageDeviceSeekPenaltyProperty, QueryType: PropertyStandardQuery, AdditionalParameters: [0] };
        let mut d: DEVICE_SEEK_PENALTY_DESCRIPTOR = std::mem::zeroed();
        let mut n = 0u32;
        let ok = DeviceIoControl(h, IOCTL_STORAGE_QUERY_PROPERTY, &q as *const _ as _, size_of::<STORAGE_PROPERTY_QUERY>() as u32, &mut d as *mut _ as _, size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>() as u32, &mut n, std::ptr::null_mut()) != 0;
        CloseHandle(h);
        // an answer is kept, a failure (the volume would not open) is asked again next time
        if ok { SEEK_CACHE[slot].store(if d.IncursSeekPenalty { 2 } else { 1 }, Relaxed); }
        ok && d.IncursSeekPenalty
    }
}

const BIG: u64 = 256 << 20;

/// CopyFileExW; big files without the cache (faster for them, and they do not push everything else out of memory).
fn copy_file(src: &Path, dst: &Path, size: u64, p: &Progress) -> std::io::Result<()> {
    use windows_sys::Win32::Storage::FileSystem::{COPY_FILE_FAIL_IF_EXISTS, COPY_FILE_NO_BUFFERING, CopyFileExW};
    unsafe extern "system" fn cb(_total: i64, done: i64, _st: i64, _sd: i64, _id: u32, _r: u32, _s: *mut core::ffi::c_void, _d: *mut core::ffi::c_void, data: *const core::ffi::c_void) -> u32 {
        let (prog, last) = unsafe { &mut *(data as *mut (&Progress, u64)) };
        let n=(done.max(0) as u64).max(*last);
        prog.bytes.fetch_add(n.saturating_sub(*last), Relaxed);
        *last = n;
        if !prog.wait_copy() { 1 } else { 0 } // PROGRESS_CANCEL: the copy of this file stops and its half-written target is deleted by Windows
    }
    // a path past MAX_PATH goes to CopyFileExW in its \\?\ form (it would not find the file otherwise)
    let w = |p: &Path| -> Vec<u16> { crate::longpath::wide(p) };
    let mut state: (&Progress, u64) = (p, 0);
    let flags = COPY_FILE_FAIL_IF_EXISTS | if size >= BIG { COPY_FILE_NO_BUFFERING } else { 0 };
    let ok = unsafe { CopyFileExW(w(src).as_ptr(), w(dst).as_ptr(), Some(cb), &mut state as *mut _ as _, std::ptr::null_mut(), flags) } != 0;
    if ok { p.bytes.fetch_add(size.saturating_sub(state.1), Relaxed); } // empty files and anything the callback did not report
    if ok { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}

/// Native rename for explicitly resolved conflicts on the same volume. No
/// REPLACE_EXISTING or COPY_ALLOWED: a late arrival or mount-point boundary
/// fails instead of overwriting or silently turning into copy/delete.
fn move_resolved(from: &[PathBuf], to: &Path, keep_both: bool, p: &Progress) -> Result<(), String> {
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
    let roots=plan_roots(from,to,keep_both)?;
    p.total_files.store(roots.len() as u64,Relaxed);
    for (src,rel) in roots {
        if !p.wait_copy(){return Err("Move cancelled; completed items remain at the destination.".into())}
        let dst=to.join(rel);
        *p.current.lock().unwrap()=src.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if unsafe { MoveFileExW(crate::longpath::wide(&src).as_ptr(),crate::longpath::wide(&dst).as_ptr(),0) }==0 {
            return Err(format!("Could not move {}: {}. Completed items remain at the destination.",src.display(),std::io::Error::last_os_error()));
        }
        p.files.fetch_add(1,Relaxed);
    }
    Ok(())
}

/// A handle-derived identity, not a guessed pathname or timestamp alone.
/// Refuse reparse points, protected attributes and multi-link names.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ReplaceStamp {
    volume: u32,
    index: u64,
    size: u64,
    write: u64,
    attributes: u32,
}
fn replace_stamp(path: &Path) -> Option<ReplaceStamp> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
    let f=fs::OpenOptions::new().read(true).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(path).ok()?;
    replace_stamp_handle(&f)
}
fn replace_stamp_handle(f:&fs::File)->Option<ReplaceStamp>{
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle,BY_HANDLE_FILE_INFORMATION};
    let mut i:BY_HANDLE_FILE_INFORMATION=unsafe{std::mem::zeroed()};
    if unsafe { GetFileInformationByHandle(f.as_raw_handle(),&mut i) }==0{return None}
    let index=(u64::from(i.nFileIndexHigh)<<32)|u64::from(i.nFileIndexLow);
    // Read-only, system, directory, reparse point, offline: use system review
    // instead. Do not infer identity on a provider returning zero.
    if index==0 || i.nNumberOfLinks!=1 || i.dwFileAttributes&(1|4|16|0x400|0x1000)!=0{return None}
    Some(ReplaceStamp{
        volume:i.dwVolumeSerialNumber,index,
        size:(u64::from(i.nFileSizeHigh)<<32)|u64::from(i.nFileSizeLow),
        write:(u64::from(i.ftLastWriteTime.dwHighDateTime)<<32)|u64::from(i.ftLastWriteTime.dwLowDateTime),
        attributes:i.dwFileAttributes,
    })
}

fn fixed_path(p:&Path)->bool{
    let Some(i)=drive_slot(p) else{return false};
    let root=crate::w(&format!("{}:\\",(b'A'+i as u8) as char));
    unsafe{windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(root.as_ptr())==3}
}
/// Keep queued copy deliberately limited to ordinary files and folders on reliable local
/// drives, and capture the destination directory rather than just a path.
#[derive(Clone,PartialEq,Eq,Debug)]
struct QueueDir{canonical:PathBuf,volume:u32,index:u64}
fn queue_dir(path:&Path)->Option<QueueDir>{
    use std::os::windows::{fs::OpenOptionsExt,io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle,BY_HANDLE_FILE_INFORMATION,FILE_FLAG_BACKUP_SEMANTICS,FILE_FLAG_OPEN_REPARSE_POINT,FILE_READ_ATTRIBUTES};
    if !fixed_path(path){return None}
    let canonical=fs::canonicalize(path).ok()?;
    if !fixed_path(&canonical){return None}
    let file=fs::OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS|FILE_FLAG_OPEN_REPARSE_POINT).open(path).ok()?;
    let mut info:BY_HANDLE_FILE_INFORMATION=unsafe{std::mem::zeroed()};
    if unsafe{GetFileInformationByHandle(file.as_raw_handle(),&mut info)}==0||info.dwFileAttributes&16==0||info.dwFileAttributes&0x400!=0{return None}
    let index=(u64::from(info.nFileIndexHigh)<<32)|u64::from(info.nFileIndexLow);
    if index==0{return None}
    Some(QueueDir{canonical,volume:info.dwVolumeSerialNumber,index})
}
/// What a waiting source must still be when its turn comes: an ordinary file keeps its full stamp; a folder keeps its identity
/// (volume and file index, no reparse point). A folder's contents are read when the copy runs, as an immediate paste would.
#[derive(Clone,PartialEq,Eq,Debug)]
enum QueueSource{File(ReplaceStamp),Dir(QueueDir)}
fn queue_source(path:&Path)->Option<QueueSource>{
    let is_dir=fs::symlink_metadata(path).ok()?.is_dir();
    if is_dir{queue_dir(path).map(QueueSource::Dir)}else{replace_stamp(path).map(QueueSource::File)}
}
struct QueueGuard{sources:Vec<(PathBuf,QueueSource)>,target:QueueDir}
impl QueueGuard{
    fn capture(sources:&[PathBuf],to:&Path)->Option<Self>{
        if sources.is_empty()||sources.len()>64{return None}
        let target=queue_dir(to)?;
        let mut stamps=Vec::with_capacity(sources.len());
        for source in sources{
            let canonical=fs::canonicalize(source).ok()?;
            if !fixed_path(source)||!fixed_path(&canonical){return None}
            let stamp=queue_source(source)?;
            // A folder is never queued into itself or one of its own subfolders.
            if matches!(stamp,QueueSource::Dir(_))&&target.canonical.starts_with(&canonical){return None}
            stamps.push((source.clone(),stamp));
        }
        Some(Self{sources:stamps,target})
    }
    fn unchanged(&self,to:&Path)->bool{
        queue_dir(to).as_ref()==Some(&self.target)&&self.sources.iter().all(|(path,stamp)|queue_source(path).as_ref()==Some(stamp))
    }
}

/// Narrow first deferred-CUT path: one ordinary file, same actual NTFS volume,
/// no replacement, no path-based deletion, no shell/privilege fallback.
struct QueuedCut {
    source:PathBuf,destination:PathBuf,source_parent:QueueDir,target_parent:QueueDir,
    stamp:ReplaceStamp,sequence:u32,
}
impl QueuedCut{
    fn capture(from:&[PathBuf],to:&Path,sequence:u32)->Option<Self>{
        let [source]=from else{return None};
        if sequence==0{return None}
        let destination=to.join(source.file_name()?);
        // Never schedule moves into or out of the Recycle Bin or the system
        // volume metadata directory, even if an external clipboard names them.
        let excluded=|path:&Path|path.components().any(|c|
            c.as_os_str().eq_ignore_ascii_case("$Recycle.Bin")||c.as_os_str().eq_ignore_ascii_case("System Volume Information"));
        if excluded(source)||excluded(&destination){return None}
        // Reuse the recovery path guard: ordinary fixed drive, valid path
        // spelling, no reparse parent, no alias into a retained backup.
        let (_source_locks,source_parent)=recovery::lock_external_parent(source).ok()?;
        let (_target_locks,target_parent)=recovery::lock_external_parent(&destination).ok()?;
        if excluded(&source_parent.canonical)||excluded(&target_parent.canonical){return None}
        // Refuse a short-name alias rather than moving under the alias's
        // spelling. Capture the stamp on a real file on NTFS.
        if !fs::canonicalize(source).ok()?.file_name()?.eq_ignore_ascii_case(source.file_name()?){return None}
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        let file=fs::OpenOptions::new().read(true).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(source).ok()?;
        if !cut_ntfs(&file){return None}
        let stamp=replace_stamp_handle(&file)?;
        if stamp.volume!=source_parent.volume||stamp.volume!=target_parent.volume||!destination_free(&destination){return None}
        Some(Self{source:source.clone(),destination,source_parent,target_parent,stamp,sequence})
    }
    fn execute(&self,p:&Progress,commit:impl FnOnce(u32,&fs::File,&Path,&Progress)->Result<(),String>)->Result<(),String>{
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::{Foundation::GENERIC_READ,Storage::FileSystem::{DELETE,FILE_FLAG_OPEN_REPARSE_POINT}};
        p.total_files.store(1,Relaxed);
        *p.current.lock().unwrap()=self.source.display().to_string();
        *p.route.lock().unwrap()=format!("{} → {}",self.source.display(),self.destination.display());
        if p.cancelled(){return Err("Queued move cancelled. Nothing moved.".into())}
        // Lock both ordinary directory chains and compare their captured
        // identities before opening the exact source for mutation.
        let (_source_locks,source_parent)=recovery::lock_external_parent(&self.source)?;
        let (_target_locks,target_parent)=recovery::lock_external_parent(&self.destination)?;
        if source_parent!=self.source_parent||target_parent!=self.target_parent||!destination_free(&self.destination){
            return Err("Queued move skipped: source or destination folder changed, or target already exists. Nothing moved.".into())
        }
        let file=fs::OpenOptions::new().read(true).access_mode(GENERIC_READ|DELETE).share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(&self.source)
            .map_err(|e|format!("Cannot lock queued move source: {e}. Nothing moved."))?;
        if !cut_ntfs(&file)||replace_stamp_handle(&file).as_ref()!=Some(&self.stamp){
            return Err("Queued move skipped: source changed or is not on NTFS. Nothing moved.".into())
        }
        // The commit holds the clipboard generation stable and the file
        // handle exclusive. No fallback to unchecked pathname operations.
        commit(self.sequence,&file,&self.destination,p)?;
        drop(file);
        if !replace_stamp(&self.destination).is_some_and(|s|s.volume==self.stamp.volume&&s.index==self.stamp.index&&s.size==self.stamp.size&&s.write==self.stamp.write)
            ||!destination_free(&self.source){
            return Err("Move reported success, but a location changed or could not be confirmed. Inspect both locations; the cut clipboard is retained.".into())
        }
        p.files.store(1,Relaxed);
        Ok(())
    }
}

/// Query the filesystem of the actual opened file, not merely its drive
/// letter (a mounted volume or substituted path is not a trustworthy guess).
fn cut_ntfs(file:&fs::File)->bool{
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::GetVolumeInformationByHandleW;
    let mut name=[0u16;32];
    let ok=unsafe{GetVolumeInformationByHandleW(file.as_raw_handle(),std::ptr::null_mut(),0,
        std::ptr::null_mut(),std::ptr::null_mut(),std::ptr::null_mut(),name.as_mut_ptr(),name.len() as u32)}!=0;
    ok&&name[..5]==[b'N' as u16,b'T' as u16,b'F' as u16,b'S' as u16,0]
}

/// The clipboard has already been locked by the production caller. Tests
/// inject observed generations without altering the runner's clipboard.
fn commit_cut_at_sequence(expected:u32,observed:u32,file:&fs::File,target:&Path,p:&Progress)->Result<(),String>{
    if expected==0||expected!=observed{return Err("Queued move skipped: the clipboard changed. Nothing moved.".into())}
    if !p.begin_finalize(){return Err("Queued move cancelled. Nothing moved.".into())}
    recovery::rename_locked(file,target).map_err(|e|format!("Queued move refused: {e}. Nothing moved."))
}
fn with_cut_clipboard(commit:impl FnOnce(u32)->Result<(),String>)->Result<(),String>{
    use windows::Win32::System::DataExchange::{OpenClipboard,CloseClipboard};
    // Fail rather than wait for a busy clipboard. Hold it over only the
    // bounded final rename phase so a new cut cannot race its generation.
    unsafe{OpenClipboard(None)}.map_err(|e|format!("Queued move skipped: clipboard unavailable ({e}). Nothing moved."))?;
    struct ClipboardLock;
    impl Drop for ClipboardLock{fn drop(&mut self){unsafe{let _=CloseClipboard();}}}
    let _lock=ClipboardLock;
    commit(crate::sh::clipboard_sequence())
}
fn commit_clipboard_cut(expected:u32,file:&fs::File,target:&Path,p:&Progress)->Result<(),String>{
    with_cut_clipboard(|observed|commit_cut_at_sequence(expected,observed,file,target,p))
}

// Bounded same-volume batches from reviewed ordinary folders. All sources are verified and held
// exclusively before the first rename. A batch is not a transaction: stop
// at the first failed/uncertain rename, never roll back by pathname.
const QUEUED_CUT_BATCH_LIMIT:usize=32;
struct QueuedCutBatch{items:Vec<QueuedCut>}
impl QueuedCutBatch{
    fn capture(from:&[PathBuf],to:&Path,sequence:u32)->Option<Self>{
        if !(2..=QUEUED_CUT_BATCH_LIMIT).contains(&from.len())||sequence==0{return None}
        if nonconflicting(from,to).len()!=from.len(){return None}
        let items:Vec<QueuedCut>=from.iter().map(|src|QueuedCut::capture(std::slice::from_ref(src),to,sequence)).collect::<Option<Vec<_>>>()?;
        let first=items.first()?;
        let mut identities=HashSet::new();
        if items.iter().any(|item|item.target_parent!=first.target_parent
            ||!identities.insert((item.stamp.volume,item.stamp.index))){return None}
        Some(Self{items})
    }
    fn execute(&self,p:&Progress,commit:impl FnOnce(&Self,Vec<fs::File>,&Progress)->Result<(),String>)->Result<(),String>{
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::{Foundation::GENERIC_READ,Storage::FileSystem::{DELETE,FILE_FLAG_OPEN_REPARSE_POINT}};
        let first=&self.items[0];
        p.total_files.store(self.items.len() as u64,Relaxed);
        let from_label=if self.items.iter().all(|item|item.source_parent==first.source_parent){first.source.parent().unwrap_or(&first.source).display().to_string()}else{format!("{} files from reviewed folders",self.items.len())};
        *p.route.lock().unwrap()=format!("{from_label} → {}",first.destination.parent().unwrap_or(&first.destination).display());
        if p.cancelled(){return Err("Queued move cancelled. Nothing moved.".into())}
        let (_target_locks,target_parent)=recovery::lock_external_parent(&first.destination)?;
        if target_parent!=first.target_parent{
            return Err("Queued move skipped: source or destination folder changed. Nothing moved.".into())
        }
        let mut source_locks=Vec::new();
        let mut files=Vec::with_capacity(self.items.len());
        for item in &self.items{
            if p.cancelled(){return Err("Queued move cancelled. Nothing moved.".into())}
            let (locks,actual)=recovery::lock_external_parent(&item.source)?;
            if actual!=item.source_parent{return Err(format!("Queued move skipped: source folder changed for {}. Nothing moved.",item.source.display()))}
            source_locks.extend(locks);
            *p.current.lock().unwrap()=format!("Checking {}",item.source.display());
            if !destination_free(&item.destination){
                return Err(format!("Queued move skipped: target already exists: {}. Nothing moved.",item.destination.display()))
            }
            let file=fs::OpenOptions::new().read(true).access_mode(GENERIC_READ|DELETE).share_mode(0)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(&item.source)
                .map_err(|e|format!("Cannot lock {}: {e}. Nothing moved.",item.source.display()))?;
            if !cut_ntfs(&file)||replace_stamp_handle(&file).as_ref()!=Some(&item.stamp){
                return Err(format!("Queued move skipped: {} changed or is not NTFS. Nothing moved.",item.source.display()))
            }
            files.push(file);
        }
        // Every source parent chain and the destination chain stay locked
        // for the whole commit. Every source handle is held until its rename.
        let result=commit(self,files,p);
        drop(source_locks);result
    }
    fn commit_at_sequence(&self,observed:u32,files:Vec<fs::File>,p:&Progress,
        mut rename:impl FnMut(&fs::File,&Path)->std::io::Result<()>)->Result<(),String>{
        let expected=self.items[0].sequence;
        if expected==0||expected!=observed{return Err("Queued move skipped: the clipboard changed. Nothing moved.".into())}
        if files.len()!=self.items.len()||self.items.iter().any(|item|!destination_free(&item.destination)){
            return Err("Queued move skipped: a target appeared during preflight. Nothing moved.".into())
        }
        if !p.begin_finalize(){return Err("Queued move cancelled. Nothing moved.".into())}
        let total=self.items.len();
        for (i,(item,file)) in self.items.iter().zip(files).enumerate(){
            *p.current.lock().unwrap()=item.source.display().to_string();
            // FILE_RENAME_INFO never replaces an existing destination.
            // A late collision stops this batch, including all later files.
            if let Err(e)=rename(&file,&item.destination){
                return Err(format!("{i}/{total} moves verified. Stopped at {}: {e}.\nLater files were not attempted. Inspect both folders and reselect the remaining files; cut clipboard retained.",item.source.display()))
            }
            drop(file);
            if !replace_stamp(&item.destination).is_some_and(|s|s.volume==item.stamp.volume&&s.index==item.stamp.index&&s.size==item.stamp.size&&s.write==item.stamp.write)
                ||!destination_free(&item.source){
                return Err(format!("{i}/{total} moves verified. Could not confirm the result for {}.\nLater files were not attempted. Inspect both folders and reselect the remaining files; cut clipboard retained.",item.source.display()))
            }
            p.files.fetch_add(1,Relaxed);
        }
        Ok(())
    }
}

/// A queued recycle is a deferred *review*, never an unattended deletion.
/// The Shell recycle API is pathname-based. Hold parent locks, block writers
/// and verify the exact item again at the Shell's pre-delete callback.
#[derive(Clone)]
struct QueuedRecycle{source:PathBuf,parent:QueueDir,stamp:ReplaceStamp}
impl QueuedRecycle{
    fn capture(paths:&[PathBuf])->Option<Self>{
        let [source]=paths else{return None};
        let excluded=|path:&Path|path.components().any(|c|
            c.as_os_str().eq_ignore_ascii_case("$Recycle.Bin")||c.as_os_str().eq_ignore_ascii_case("System Volume Information"));
        if excluded(source){return None}
        let (_locks,parent)=recovery::lock_external_parent(source).ok()?;
        if excluded(&parent.canonical)||!fs::canonicalize(source).ok()?.file_name()?.eq_ignore_ascii_case(source.file_name()?){return None}
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        let file=fs::OpenOptions::new().read(true).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(source).ok()?;
        if !cut_ntfs(&file){return None}
        let stamp=replace_stamp_handle(&file)?;
        if stamp.volume!=parent.volume{return None}
        Some(Self{source:source.clone(),parent,stamp})
    }
    fn matches(&self,candidate:&Path)->bool{
        // The callback must name the reviewed file in the same actual parent,
        // not another path, even if the Shell returns a differently cased name.
        candidate.file_name().zip(self.source.file_name()).is_some_and(|(a,b)|a.eq_ignore_ascii_case(b))
            &&candidate.parent().and_then(queue_dir).as_ref()==Some(&self.parent)
            &&replace_stamp(candidate).as_ref()==Some(&self.stamp)
            &&self.source.parent().and_then(queue_dir).as_ref()==Some(&self.parent)
            &&replace_stamp(&self.source).as_ref()==Some(&self.stamp)
    }
    fn lock_source(&self)->Result<fs::File,String>{
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ,FILE_SHARE_DELETE,FILE_FLAG_OPEN_REPARSE_POINT};
        // Allow the Shell to rename to the Recycle Bin, but deny writers.
        // This is NOT an exclusive handle rename.
        let file=fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ|FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(&self.source)
            .map_err(|e|format!("Cannot hold {}: {e}.",self.source.display()))?;
        if !cut_ntfs(&file)||replace_stamp_handle(&file).as_ref()!=Some(&self.stamp)||!self.matches(&self.source){
            return Err(format!("Queued recycle skipped: {} changed during review.",self.source.display()))
        }
        Ok(file)
    }
    fn execute(&self,p:&Arc<Progress>,review:impl FnOnce()->bool,commit:impl FnOnce(&Self,&Arc<Progress>)->Result<(),String>)->Result<(),String>{
        p.total_files.store(1,Relaxed);
        *p.current.lock().unwrap()=self.source.display().to_string();
        *p.route.lock().unwrap()=format!("{} → Recycle Bin",self.source.display());
        if p.cancelled()||!self.matches(&self.source){return Err("Queued recycle skipped: file or parent changed, or request cancelled. Nothing recycled.".into())}
        // No handles are held while the user decides. Revalidate afterwards.
        if !review()||p.cancelled(){return Err("Queued recycle cancelled. Nothing recycled.".into())}
        let (_locks,parent)=recovery::lock_external_parent(&self.source)?;
        if parent!=self.parent{return Err("Queued recycle skipped: parent changed during review.".into())}
        let file=self.lock_source().map_err(|e|format!("{e} Nothing recycled."))?;
        if !p.begin_finalize(){return Err("Queued recycle cancelled. Nothing recycled.".into())}
        commit(self,p)?;
        drop(file);
        if !destination_free(&self.source){
            return Err("Windows reported recycling, but the original path still exists or could not be checked. Inspect both locations.".into())
        }
        p.files.store(1,Relaxed);
        Ok(())
    }
}

// A bounded selection from ordinary reviewed folders can share a fresh review. All
// items must be admitted/preflighted before any mutation, and each later
// Shell call gets its own exact identity/intent/result proof. No batch
// transaction or application-level permanent-delete fallback.
pub(crate) const QUEUED_RECYCLE_LIMIT:usize=32;
struct QueuedRecycleBatch{items:Vec<QueuedRecycle>}
impl QueuedRecycleBatch{
    fn capture(paths:&[PathBuf])->Option<Self>{
        if !(2..=QUEUED_RECYCLE_LIMIT).contains(&paths.len()){return None}
        let items:Vec<QueuedRecycle>=paths.iter().map(|path|QueuedRecycle::capture(std::slice::from_ref(path))).collect::<Option<Vec<_>>>()?;
        let mut ids=HashSet::new();
        let mut names=HashSet::new();
        if items.iter().any(|item|!ids.insert((item.stamp.volume,item.stamp.index))
            ||!names.insert(item.parent.canonical.join(item.source.file_name().unwrap_or(item.source.as_os_str())).to_string_lossy().to_lowercase())){
            return None
        }
        Some(Self{items})
    }
    fn execute(&self,p:&Arc<Progress>,review:impl FnOnce()->bool,mut commit:impl FnMut(&QueuedRecycle,&Arc<Progress>)->Result<(),String>)->Result<(),String>{
        let total=self.items.len();
        let first=&self.items[0];
        p.total_files.store(total as u64,Relaxed);
        let label=if self.items.iter().all(|item|item.parent==first.parent){first.source.parent().unwrap_or(&first.source).display().to_string()}else{format!("{total} files from reviewed folders")};
        *p.route.lock().unwrap()=format!("{label} → Recycle Bin");
        *p.current.lock().unwrap()=format!("Checking {total} selected files");
        if p.cancelled()||self.items.iter().any(|item|!item.matches(&item.source)){
            return Err("Queued recycle skipped: selection changed or request cancelled. Nothing recycled.".into())
        }
        // Let the user review without retaining locks. Revalidate everything
        // afterwards; no item from a stale selection is sent to the Shell.
        if !review()||p.cancelled(){return Err("Queued recycle cancelled. Nothing recycled.".into())}
        let mut parent_locks=Vec::new();
        let mut files=Vec::with_capacity(total);
        for item in &self.items{
            if p.cancelled(){return Err("Queued recycle cancelled. Nothing recycled.".into())}
            let (locks,parent)=recovery::lock_external_parent(&item.source)?;
            if parent!=item.parent{return Err(format!("Queued recycle skipped: parent changed for {}. Nothing recycled.",item.source.display()))}
            parent_locks.extend(locks);
            files.push(item.lock_source().map_err(|e|format!("{e} Nothing recycled."))?);
        }
        if p.cancelled()||self.items.iter().any(|item|!item.matches(&item.source)){
            return Err("Queued recycle skipped: selection changed during preflight or request cancelled. Nothing recycled.".into())
        }
        // All remaining handles deny writes and every reviewed parent is held.
        // Delete sharing is required by Shell, so recheck each pathname
        // immediately before its operation and again in its pre-delete sink.
        // Keep item-count progress (not per-operation Shell work units).
        for (i,(item,file)) in self.items.iter().zip(files).enumerate(){
            if p.cancelled(){
                return Err(format!("{i}/{total} files verified recycled. Cancelled; later files were not attempted."))
            }
            *p.current.lock().unwrap()=item.source.display().to_string();
            if replace_stamp_handle(&file).as_ref()!=Some(&item.stamp)||!item.matches(&item.source){
                return Err(format!("{i}/{total} files verified recycled. Stopped: {} changed.\nThis and later files were not submitted.",item.source.display()))
            }
            // Only one approved file per Shell operation; cancellation may
            // abort at the callback, but never starts another item afterward.
            if let Err(e)=commit(item,p){
                return Err(format!("{i}/{total} files verified recycled. Stopped at {}.\n{e}\nLater files were not attempted; inspect the original folder and Recycle Bin.",item.source.display()))
            }
            drop(file);
            if !destination_free(&item.source){
                return Err(format!("{i}/{total} files verified recycled. Could not verify removal of {}.\nLater files were not attempted; inspect both locations.",item.source.display()))
            }
            p.files.fetch_add(1,Relaxed);
        }
        Ok(())
    }
}

fn recycle_checked(owner:isize,checked:&QueuedRecycle,p:&Arc<Progress>)->Result<(),String>{
    let owner_alive=||unsafe{windows_sys::Win32::UI::WindowsAndMessaging::IsWindow(owner as _)}!=0;
    if p.cancelled()||!owner_alive(){
        return Err("Queued recycle cancelled or originating window closed.".into())
    }
    let verifier=(*checked).clone();
    crate::sh::recycle_reviewed_file(owner,&checked.source,p.clone(),move|path|
        unsafe{windows_sys::Win32::UI::WindowsAndMessaging::IsWindow(owner as _)}!=0&&verifier.matches(path))
        .map_err(|e|format!("Queued recycle refused or not confirmed by Windows: {e}. Inspect the original location and Recycle Bin; no permanent fallback was requested."))
}

/// Only called by the initial WinRust delete confirmation. Even if the
/// scheduler becomes idle before admission, the fresh review is mandatory.
pub(crate) fn queue_recycle(owner:isize,paths:&[PathBuf])->bool{
    if paths.len()==1{
        let Some(guard)=QueuedRecycle::capture(paths)else{return false};
        let route=Some((QueueKind::Recycle,guard.source.display().to_string(),"Recycle Bin (review required)".into()));
        return schedule(owner,"Review queued recycle".into(),None,route,move|p|{
            guard.execute(p,
                ||crate::transfer_popup::ask_queued_recycle(owner,p.clone(),vec![(guard.source.clone(),guard.stamp.size)]),
                |checked,p|recycle_checked(owner,checked,p))
        })
    }
    let Some(batch)=QueuedRecycleBatch::capture(paths)else{return false};
    let route=Some((QueueKind::Recycle,format!("{} (+{} more)",batch.items[0].source.display(),batch.items.len()-1),"Recycle Bin (review required)".into()));
    schedule(owner,"Recycling reviewed files".into(),None,route,move|p|{
        batch.execute(p,
            ||crate::transfer_popup::ask_queued_recycle(owner,p.clone(),batch.items.iter().map(|item|(item.source.clone(),item.stamp.size)).collect()),
            |checked,p|recycle_checked(owner,checked,p))
    })
}

const REPLACE_BATCH_LIMIT:usize=64;
// Separate limits for a reviewed tree, rather than increasing the limit
// on unrelated top-level selections/queued operations.
const MERGE_FILE_LIMIT:usize=50_000;
const MERGE_DIR_LIMIT:usize=8_192;
const MERGE_DEPTH_LIMIT:usize=32;
// Refuse pathological long-path trees before retaining unbounded manifests.
const MERGE_PATH_BUDGET:usize=64*1024*1024;

struct MergeSourceDir {
    path:PathBuf,
    identity:QueueDir,
    names:Vec<std::ffi::OsString>,
}
struct FolderMerge {
    target:PathBuf,
    source_dirs:Vec<MergeSourceDir>,
    source_index:HashMap<PathBuf,usize>,
    existing_dirs:HashMap<PathBuf,QueueDir>,
    create_dirs:Vec<PathBuf>,
    create_index:HashSet<PathBuf>,
    skipped:usize,
}
impl FolderMerge {
    fn destinations_unchanged(&self)->bool{
        self.existing_dirs.iter().all(|(path,id)|queue_dir(path).as_ref()==Some(id))
    }
    // Check each ancestor of the current source path, not every unrelated
    // directory per file. The full source manifest is checked at phase
    // boundaries as well.
    fn source_branch_unchanged(&self,path:&Path)->bool{
        let Some(root)=self.source_dirs.first().map(|d|d.path.as_path())else{return false};
        let mut current=path;
        loop{
            let Some(&i)=self.source_index.get(current)else{return false};
            if queue_dir(current).as_ref()!=Some(&self.source_dirs[i].identity){return false}
            if current==root{return true}
            let Some(parent)=current.parent()else{return false};
            current=parent;
        }
    }
    fn source_dirs_unchanged(&self)->bool{
        self.source_dirs.iter().all(|d|queue_dir(&d.path).as_ref()==Some(&d.identity))
    }
    fn source_unchanged(&self)->bool{
        self.source_dirs_unchanged()
            && self.source_dirs.iter().all(|d|merge_names(&d.path).as_ref()==Some(&d.names))
    }
    // Before removing any source directory, check the exact expected
    // remainder: selected file names are gone, skipped names and all
    // original child directories still exist. No unexpected additions.
    fn source_remainder_matches(&self,moved:&[ReplaceEntry])->bool{
        let moved_names:HashSet<&Path>=moved.iter().map(|e|e.source.as_path()).collect();
        self.source_dirs_unchanged()&&self.source_dirs.iter().all(|d|{
            let expected:Vec<_>=d.names.iter().filter(|name|
                !moved_names.contains(&d.path.join(name).as_path())).cloned().collect();
            merge_names(&d.path).as_ref()==Some(&expected)
        })
    }
    fn snapshot_unchanged(&self)->bool{
        self.destinations_unchanged()
            && self.create_dirs.iter().all(|d|destination_free(d))
            && self.source_unchanged()
    }
}

// Read just one bounded directory at a time; a changed or oversized tree
// must be reviewed through Windows rather than partially merged.
fn merge_names(path:&Path)->Option<Vec<std::ffi::OsString>>{
    let mut names=Vec::new();
    let mut folded=std::collections::HashSet::new();
    for item in fs::read_dir(path).ok()?{
        if names.len()>=MERGE_FILE_LIMIT+MERGE_DIR_LIMIT{return None}
        let name=item.ok()?.file_name();
        if name.to_string_lossy().contains(':')||!folded.insert(name.to_string_lossy().to_lowercase()){return None}
        names.push(name);
    }
    names.sort();
    Some(names)
}
fn merge_dir(path:&Path)->Option<QueueDir>{
    use std::os::windows::fs::MetadataExt;
    let meta=fs::symlink_metadata(path).ok()?;
    if !meta.is_dir()||meta.file_attributes()&(1|4|0x400|0x1000)!=0{return None}
    queue_dir(path)
}

struct ReplaceEntry {
    source:PathBuf,
    target:PathBuf,
    source_stamp:ReplaceStamp,
    target_stamp:Option<ReplaceStamp>,
    // For a rename, recovery must address the original directory object,
    // not a directory that later appeared at the same name.
    source_parent:Option<QueueDir>,
}
impl ReplaceEntry {
    fn source_parent_unchanged(&self)->bool{
        self.source_parent.as_ref().is_none_or(|expected|
            self.source.parent().and_then(queue_dir).as_ref()==Some(expected))
    }
    fn source_unchanged(&self)->bool{
        self.source_parent_unchanged()
            && replace_stamp(&self.source).as_ref()==Some(&self.source_stamp)
    }
    fn unchanged(&self)->bool{
        self.source_unchanged()
            && match &self.target_stamp {
                Some(stamp)=>replace_stamp(&self.target).as_ref()==Some(stamp),
                None=>destination_free(&self.target),
            }
    }
}
struct ReplacePlan {
    entries:Vec<ReplaceEntry>,
    destination:PathBuf,
    parent:QueueDir,
    moving:bool,
    folder:Option<FolderMerge>,
}
impl ReplacePlan {
    fn new(from:&[PathBuf],to:&Path,moving:bool)->Option<Self>{
        // A bounded batch of ordinary fixed-drive files only: no folder merge,
        // duplicate names, hardlinks, reparse points or protected items.
        // Cut replacement is a same-volume rename only, never copy/delete.
        if from.is_empty()||from.len()>REPLACE_BATCH_LIMIT{return None}
        let parent=queue_dir(to)?;
        let mut names=std::collections::HashSet::new();
        let mut sources=std::collections::HashSet::new();
        let mut entries=Vec::with_capacity(from.len());
        for source in from {
            if !fixed_path(source)||!fixed_path(&fs::canonicalize(source).ok()?){return None}
            let name=source.file_name()?;
            if name.to_string_lossy().contains(':')||!names.insert(name.to_string_lossy().to_lowercase()){return None}
            let source_stamp=replace_stamp(source)?;
            if !sources.insert((source_stamp.volume,source_stamp.index)){return None}
            let source_parent=if moving {
                let dir=queue_dir(source.parent()?)?;
                if dir.volume!=parent.volume||source_stamp.volume!=parent.volume{return None}
                Some(dir)
            }else{None};
            let target=to.join(name);
            let target_stamp=if destination_free(&target){None}else{Some(replace_stamp(&target)?)};
            if target_stamp.as_ref().is_some_and(|t|t.volume!=parent.volume){return None}
            entries.push(ReplaceEntry{source:source.clone(),target,source_stamp,target_stamp,source_parent});
        }
        if !entries.iter().any(|e|e.target_stamp.is_some()){return None}
        if entries.iter().any(|e|e.target_stamp.as_ref().is_some_and(|t|sources.contains(&(t.volume,t.index)))){return None}
        Some(Self{entries,destination:to.to_owned(),parent,moving,folder:None})
    }
    /// A single ordinary source folder and its existing namesake. Cut
    /// merge is restricted to a same-volume rename of the original files.
    /// Capture every planned directory and file before offering choices.
    #[cfg(test)]
    fn for_merge(source:&Path,to:&Path,p:&Progress)->Option<Self>{
        Self::for_merge_operation(source,to,false,p)
    }
    fn for_merge_operation(source:&Path,to:&Path,moving:bool,p:&Progress)->Option<Self>{
        let parent=queue_dir(to)?;
        let source_id=merge_dir(source)?;
        let root=to.join(source.file_name()?);
        let root_id=merge_dir(&root)?;
        if root_id.volume!=parent.volume||(moving&&source_id.volume!=parent.volume){return None}
        let folded=|path:&Path|PathBuf::from(path.to_string_lossy().to_lowercase());
        let a=folded(&source_id.canonical);
        let b=folded(&root_id.canonical);
        if a.starts_with(&b)||b.starts_with(&a){return None}
        let mut folder=FolderMerge{target:root.clone(),source_dirs:Vec::new(),source_index:HashMap::new(),existing_dirs:HashMap::new(),create_dirs:Vec::new(),create_index:HashSet::new(),skipped:0};
        let mut entries=Vec::new();
        let mut sources=std::collections::HashSet::new();
        // Iterative bounded scan, parents are always recorded before children.
        let mut pending=vec![(source.to_owned(),root,0usize)];
        let mut path_bytes=0usize;
        while let Some((src,dst,depth))=pending.pop(){
            path_bytes=path_bytes.saturating_add(src.as_os_str().len()).saturating_add(dst.as_os_str().len());
            if path_bytes>MERGE_PATH_BUDGET{return None}
            if p.cancelled()||depth>MERGE_DEPTH_LIMIT||folder.source_dirs.len()>=MERGE_DIR_LIMIT{return None}
            let source_dir=merge_dir(&src)?;
            if (depth==0&&source_dir!=source_id)||(moving&&source_dir.volume!=parent.volume){return None}
            let names=merge_names(&src)?;
            *p.current.lock().unwrap()=format!("Reviewing {} ({} files)",src.display(),entries.len());
            if destination_free(&dst){
                if depth==0{return None}
                folder.create_index.insert(dst.clone());
                folder.create_dirs.push(dst.clone());
            }else{
                let identity=merge_dir(&dst)?;
                if identity.volume!=parent.volume||(depth==0&&identity!=root_id){return None}
                folder.existing_dirs.insert(dst.clone(),identity);
            }
            for name in &names{
                if p.cancelled(){return None}
                let src_file=src.join(name);
                let dst_file=dst.join(name);
                path_bytes=path_bytes.saturating_add(src_file.as_os_str().len())
                    .saturating_add(dst_file.as_os_str().len())
                    .saturating_add(source_dir.canonical.as_os_str().len())
                    .saturating_add(name.len());
                if path_bytes>MERGE_PATH_BUDGET{return None}
                let meta=fs::symlink_metadata(&src_file).ok()?;
                if meta.is_dir(){
                    if pending.len()+folder.source_dirs.len()+1>=MERGE_DIR_LIMIT{return None}
                    // No junction traversal or file/directory type collision.
                    merge_dir(&src_file)?;
                    pending.push((src_file,dst_file,depth+1));
                }else{
                    if entries.len()>=MERGE_FILE_LIMIT{return None}
                    if entries.len()%128==0{*p.current.lock().unwrap()=format!("Reviewing {} files",entries.len());}
                    let source_stamp=replace_stamp(&src_file)?;
                    if moving&&source_stamp.volume!=parent.volume{return None}
                    if !sources.insert((source_stamp.volume,source_stamp.index)){return None}
                    let target_stamp=if destination_free(&dst_file){None}else{Some(replace_stamp(&dst_file)?)};
                    if target_stamp.as_ref().is_some_and(|t|t.volume!=parent.volume){return None}
                    entries.push(ReplaceEntry{source:src_file,target:dst_file,source_stamp,target_stamp,source_parent:Some(source_dir.clone())});
                }
            }
            folder.source_index.insert(src.clone(),folder.source_dirs.len());
            folder.source_dirs.push(MergeSourceDir{path:src,identity:source_dir,names});
        }
        if entries.iter().any(|e|e.target_stamp.as_ref().is_some_and(|t|sources.contains(&(t.volume,t.index)))){return None}
        // Determine stable ordering for review and numeric recovery names.
        entries.sort_by(|a,b|a.target.cmp(&b.target));
        let plan=Self{entries,destination:to.to_owned(),parent,moving,folder:Some(folder)};
        if !plan.unchanged(){return None}
        Some(plan)
    }
    fn merge_conflicts(&self)->Vec<crate::transfer_popup::MergeConflict>{
        let Some(folder)=&self.folder else{return Vec::new()};
        self.entries.iter().filter_map(|e|e.target_stamp.as_ref().map(|old|crate::transfer_popup::MergeConflict{
            relative:e.target.strip_prefix(&folder.target).unwrap_or(&e.target).display().to_string(),
            incoming_size:e.source_stamp.size,existing_size:old.size,
        })).collect()
    }
    fn select_merge(&mut self,replace:&[bool])->bool{
        if self.folder.is_none()||self.conflicts()!=replace.len()||!self.unchanged(){return false}
        let mut selected=replace.iter();
        let before=self.entries.len();
        self.entries.retain(|e|e.target_stamp.is_none()||selected.next().copied().unwrap_or(false));
        self.folder.as_mut().unwrap().skipped=before-self.entries.len();
        true
    }
    fn conflicts(&self)->usize{self.entries.iter().filter(|e|e.target_stamp.is_some()).count()}
    fn base_parent_unchanged(&self)->bool{
        queue_dir(&self.destination).as_ref()==Some(&self.parent)
    }
    fn parent_unchanged(&self)->bool{
        self.base_parent_unchanged()
            && self.folder.as_ref().is_none_or(FolderMerge::destinations_unchanged)
    }
    fn source_branch_unchanged(&self,entry:&ReplaceEntry)->bool{
        self.folder.as_ref().is_none_or(|folder|
            entry.source.parent().is_some_and(|parent|folder.source_branch_unchanged(parent)))
    }
    fn unchanged(&self)->bool{
        self.parent_unchanged()
            && self.folder.as_ref().is_none_or(FolderMerge::snapshot_unchanged)
            && self.entries.iter().all(ReplaceEntry::unchanged)
    }
}
/// No overwrite on installation or rollback. A competing arrival must
/// survive even if it prevents automatic recovery of an original name.
fn rename_without_replace(from:&Path,to:&Path)->std::io::Result<()>{
    use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
    if unsafe{MoveFileExW(crate::longpath::wide(from).as_ptr(),crate::longpath::wide(to).as_ptr(),0)}==0{
        Err(std::io::Error::last_os_error())
    }else{Ok(())}
}
struct StagedEntry {
    incoming:PathBuf,
    previous:PathBuf,
    stamp:ReplaceStamp,
    saved_old:bool,
    installed:bool,
}
struct StagedBatch {
    recovery:PathBuf,
    incoming_dir:PathBuf,
    previous_dir:PathBuf,
    recovery_id:QueueDir,
    incoming_id:QueueDir,
    previous_id:QueueDir,
    entries:Vec<StagedEntry>,
    // The only directories an automatic rollback may remove, and only
    // when still the object created by us, empty, with parents unchanged.
    created_dirs:Vec<(PathBuf,Option<QueueDir>)>,
    created_index:HashMap<PathBuf,usize>,
}
impl StagedBatch {
    fn base_directories_unchanged(&self,plan:&ReplacePlan)->bool{
        plan.base_parent_unchanged()
            && queue_dir(&self.recovery).as_ref()==Some(&self.recovery_id)
            && queue_dir(&self.incoming_dir).as_ref()==Some(&self.incoming_id)
            && queue_dir(&self.previous_dir).as_ref()==Some(&self.previous_id)
    }
    fn directories_unchanged(&self,plan:&ReplacePlan)->bool{
        self.base_directories_unchanged(plan)
            &&plan.folder.as_ref().is_none_or(FolderMerge::destinations_unchanged)
            &&self.created_dirs.iter().all(|(path,id)|id.as_ref().is_some_and(|expected|queue_dir(path).as_ref()==Some(expected)))
    }
    // During staging, reviewed absent directories may still be missing.
    // During installation/rollback every ancestor must have the recorded
    // identity. Unknown paths never pass. O(depth), not O(all directories).
    fn destination_branch_unchanged(&self,plan:&ReplacePlan,path:&Path,allow_missing:bool)->bool{
        if !self.base_directories_unchanged(plan){return false}
        if path==plan.destination.as_path(){return true}
        let Some(folder)=&plan.folder else{return false};
        let mut current=path;
        loop{
            if let Some(expected)=folder.existing_dirs.get(current){
                if queue_dir(current).as_ref()!=Some(expected){return false}
            }else if let Some(&i)=self.created_index.get(current){
                if !self.created_dirs[i].1.as_ref().is_some_and(|expected|queue_dir(current).as_ref()==Some(expected)){return false}
            }else if !(allow_missing&&folder.create_index.contains(current)&&destination_free(current)){
                return false
            }
            if current==folder.target.as_path(){return true}
            let Some(parent)=current.parent()else{return false};
            current=parent;
        }
    }
    fn entry_branch_unchanged(&self,plan:&ReplacePlan,entry:&ReplaceEntry,allow_missing:bool)->bool{
        entry.target.parent().is_some_and(|parent|self.destination_branch_unchanged(plan,parent,allow_missing))
    }
}
fn reserve_recovery(plan:&ReplacePlan)->std::io::Result<PathBuf>{
    // A new selected filename could itself be "WinRust replacement backup".
    // Never reserve the planned destination of an item as a staging directory.
    let names:std::collections::HashSet<_>=plan.entries.iter()
        .filter(|e|e.target.parent()==Some(plan.destination.as_path()))
        .filter_map(|e|e.target.file_name()).map(|n|n.to_string_lossy().to_lowercase()).collect();
    for n in 1..=10_000 {
        let name=if n==1{"WinRust replacement backup".to_owned()}else{format!("WinRust replacement backup ({n})")};
        if names.contains(&name.to_lowercase()){continue}
        let path=plan.destination.join(name);
        match fs::create_dir(&path){
            Ok(())=>return Ok(path),
            Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},
            Err(e)=>return Err(e),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}
fn stage_replacement(plan:&ReplacePlan,p:&Progress)->Result<StagedBatch,String>{
    if !p.wait_copy()||!plan.unchanged(){return Err("Replacement cancelled or files changed. No destination file was changed.".into())}
    let recovery=reserve_recovery(plan)
        .map_err(|e|format!("Could not reserve recovery folder: {e}"))?;
    let incoming_dir=recovery.join("incoming");
    let previous_dir=recovery.join("previous");
    let stage_error=|e:&str|format!("{e}. No destination file replaced; work folder: {}",recovery.display());
    fs::create_dir(&incoming_dir).map_err(|e|stage_error(&format!("Cannot create staging folder: {e}")))?;
    fs::create_dir(&previous_dir).map_err(|e|stage_error(&format!("Cannot create backup folder: {e}")))?;
    let recovery_id=queue_dir(&recovery).ok_or_else(||stage_error("Recovery folder identity unavailable"))?;
    let incoming_id=queue_dir(&incoming_dir).ok_or_else(||stage_error("Staging folder identity unavailable"))?;
    let previous_id=queue_dir(&previous_dir).ok_or_else(||stage_error("Backup folder identity unavailable"))?;
    let mut batch=StagedBatch{recovery:recovery.clone(),incoming_dir,previous_dir,recovery_id,incoming_id,previous_id,entries:Vec::new(),created_dirs:Vec::new(),created_index:HashMap::new()};
    p.total_files.store(plan.entries.len() as u64,Relaxed);
    // Same-volume moves are metadata operations: item progress only.
    // Do not claim that the file's full size was physically transferred.
    p.total_bytes.store(if plan.moving {0}else{plan.entries.iter().fold(0u64,|n,e|n.saturating_add(e.source_stamp.size))},Relaxed);
    for (i,entry) in plan.entries.iter().enumerate(){
        if !p.wait_copy()||!batch.entry_branch_unchanged(plan,entry,true)||!plan.source_branch_unchanged(entry)||!entry.unchanged(){
            return Err(stage_error("Replacement cancelled or an item changed"))
        }
        let name=if plan.folder.is_some(){
            // Nested files can share a leaf. Distinct short slots avoid
            // both collisions and overly long backup names; map them below.
            std::ffi::OsString::from(format!("{:04}.file",i+1))
        }else{entry.target.file_name().ok_or_else(||stage_error("Missing file name"))?.to_owned()};
        let incoming=batch.incoming_dir.join(&name);
        let previous=batch.previous_dir.join(&name);
        *p.current.lock().unwrap()=entry.source.display().to_string();
        let stamp=if plan.moving {
            // Preparation does not move the source or replace a destination.
            // Its original handle identity must still match at finalization.
            entry.source_stamp.clone()
        }else{
            copy_file(&entry.source,&incoming,entry.source_stamp.size,p)
                .map_err(|e|stage_error(&format!("Staging {} failed: {e}",entry.source.display())))?;
            replace_stamp(&incoming).filter(|s|s.size==entry.source_stamp.size)
                .ok_or_else(||stage_error("Staged file could not be verified"))?
        };
        batch.entries.push(StagedEntry{incoming,previous,stamp,saved_old:false,installed:false});
    }
    // Persist a human-readable recovery map before any rename, even if
    // the process is interrupted. This is a plan, not a crash-proof journal.
    if !batch.directories_unchanged(plan)||!plan.unchanged(){
        return Err(stage_error("An item or recovery folder changed during preparation"))
    }
    use std::io::Write;
    let note=batch.recovery.join("Recovery plan.txt");
    let file=fs::OpenOptions::new().write(true).create_new(true).open(&note)
        .map_err(|e|stage_error(&format!("Cannot create recovery plan: {e}")))?;
    let mut f=std::io::BufWriter::with_capacity(128*1024,file);
    let write_plan=(||->std::io::Result<()> {
        writeln!(f,"WinRust {}. Planned locations, NOT a record of completed changes.",if plan.folder.is_some(){if plan.moving{"move folder merge"}else{"copy folder merge"}}else if plan.moving{"move replacement"}else{"copy replacement"})?;
        writeln!(f,"Inspect actual files and never overwrite a competing arrival when recovering.\n")?;
        if let Some(folder)=&plan.folder{
            for path in &folder.create_dirs{writeln!(f,"Planned new folder: {}",path.display())?;}
            if plan.moving{
                writeln!(f,"Only after all renames succeed: remove verified empty source directories. Recreate missing directories before restoring files manually.")?;
                for dir in &folder.source_dirs{writeln!(f,"Original source directory: {}",dir.path.display())?;}
                writeln!(f,"Skipped files left in source: {}",folder.skipped)?;
            }
            writeln!(f)?;
        }
        for (entry,staged) in plan.entries.iter().zip(&batch.entries){
            writeln!(f,"Source: {}\nDestination: {}\nPrevious destination: {}\nStaged incoming: {}\n",entry.source.display(),entry.target.display(),
                if entry.target_stamp.is_some(){staged.previous.display().to_string()}else{"(none at confirmation)".into()},
                if plan.moving{"(direct rename; no staged copy)".into()}else{staged.incoming.display().to_string()})?;
        }
        f.flush()?;
        f.get_ref().sync_all()
    })();
    write_plan.map_err(|e|stage_error(&format!("Cannot flush recovery plan: {e}")))?;
    Ok(batch)
}
fn create_merge_dirs(plan:&ReplacePlan,batch:&mut StagedBatch)->Result<(),String>{
    let Some(folder)=&plan.folder else{return Ok(())};
    for path in &folder.create_dirs{
        if !path.parent().is_some_and(|parent|batch.destination_branch_unchanged(plan,parent,false))||!destination_free(path){
            return Err(format!("New folder unavailable or changed: {}",path.display()))
        }
        fs::create_dir(path).map_err(|e|format!("Could not create {}: {e}",path.display()))?;
        let identity=queue_dir(path);
        let known=identity.is_some();
        batch.created_index.insert(path.clone(),batch.created_dirs.len());
        batch.created_dirs.push((path.clone(),identity));
        if !known{return Err(format!("Created folder could not be verified: {}",path.display()))}
    }
    Ok(())
}
/// Remove only the specific verified empty directory. Open without delete
/// sharing so another process cannot rename this directory while we mark the
/// same handle for deletion. Windows refuses nonempty directories.
fn remove_verified_empty_dir(path:&Path,id:&QueueDir)->bool{
    use std::os::windows::{fs::OpenOptionsExt,io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle,BY_HANDLE_FILE_INFORMATION,FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT,FILE_READ_ATTRIBUTES,FILE_SHARE_READ,FILE_SHARE_WRITE,
        DELETE,FILE_DISPOSITION_INFO,FileDispositionInfo,SetFileInformationByHandle,
    };
    if merge_dir(path).as_ref()!=Some(id)||!merge_names(path).is_some_and(|n|n.is_empty()){return false}
    let Ok(file)=fs::OpenOptions::new().access_mode(DELETE|FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ|FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS|FILE_FLAG_OPEN_REPARSE_POINT).open(path)else{return false};
    let mut info:BY_HANDLE_FILE_INFORMATION=unsafe{std::mem::zeroed()};
    if unsafe{GetFileInformationByHandle(file.as_raw_handle(),&mut info)}==0
        ||info.dwFileAttributes&16==0||info.dwFileAttributes&(1|4|0x400|0x1000)!=0
        ||info.dwVolumeSerialNumber!=id.volume
        ||(u64::from(info.nFileIndexHigh)<<32|u64::from(info.nFileIndexLow))!=id.index{return false}
    let disposition=FILE_DISPOSITION_INFO{DeleteFile:true};
    let ok=unsafe{SetFileInformationByHandle(file.as_raw_handle(),FileDispositionInfo,(&disposition as *const FILE_DISPOSITION_INFO).cast(),std::mem::size_of::<FILE_DISPOSITION_INFO>() as u32)}!=0;
    drop(file);
    ok&&destination_free(path)
}
/// Reverse creation order, never recursively remove or touch an existing
/// folder. A changed guard or nonempty directory is retained for review.
fn rollback_created(plan:&ReplacePlan,batch:&mut StagedBatch)->usize{
    let mut unresolved=0;
    while let Some((path,id))=batch.created_dirs.pop(){
        batch.created_index.remove(&path);
        if !path.parent().is_some_and(|parent|batch.destination_branch_unchanged(plan,parent,false))
            ||!id.as_ref().is_some_and(|id|remove_verified_empty_dir(&path,id)){
            unresolved+=1;
        }
    }
    unresolved
}
fn install_staged(plan:&ReplacePlan,batch:&mut StagedBatch,i:usize)->Result<(),String>{
    let entry=&plan.entries[i];
    if !batch.entry_branch_unchanged(plan,entry,false){return Err("Destination or recovery folder changed".into())}
    if !plan.source_branch_unchanged(entry){
        return Err("Source folder changed before installation".into())
    }
    let staged=&mut batch.entries[i];
    if !entry.unchanged()||(!plan.moving&&replace_stamp(&staged.incoming).as_ref()!=Some(&staged.stamp)){
        return Err(format!("File changed before installation: {}",entry.target.display()))
    }
    if let Some(expected)=&entry.target_stamp{
        rename_without_replace(&entry.target,&staged.previous)
            .map_err(|e|format!("Could not preserve {}: {e}",entry.target.display()))?;
        staged.saved_old=true;
        // Verify the file that actually moved; never discard an unexpected
        // arrival that appeared between validation and rename.
        if replace_stamp(&staged.previous).as_ref()!=Some(expected){
            return Err(format!("Original changed during backup: {}",entry.target.display()))
        }
    }
    if !batch.entry_branch_unchanged(plan,entry,false){return Err("Destination or recovery folder changed during backup".into())}
    let staged=&mut batch.entries[i];
    // A cut moves the source object itself, preserving its identity and
    // streams. No REPLACE_EXISTING, COPY_ALLOWED, or source deletion.
    let incoming=if plan.moving {
        if !entry.source_unchanged(){
            return Err(format!("Source changed before move: {}",entry.source.display()))
        }
        &entry.source
    }else{
        if replace_stamp(&staged.incoming).as_ref()!=Some(&staged.stamp){
            return Err(format!("Staged copy changed: {}",staged.incoming.display()))
        }
        &staged.incoming
    };
    rename_without_replace(incoming,&entry.target)
        .map_err(|e|format!("Could not install {}: {e}",entry.target.display()))?;
    staged.installed=true;
    if replace_stamp(&entry.target).as_ref()!=Some(&staged.stamp){
        return Err(format!("Installed file changed: {}",entry.target.display()))
    }
    Ok(())
}
/// Restore only an unchanged installed copy or the verified original and
/// only into a free name. Any competing change is left for manual review.
fn rollback_staged(plan:&ReplacePlan,batch:&mut StagedBatch)->usize{
    let mut unresolved=0;
    for i in (0..batch.entries.len()).rev(){
        let entry=&plan.entries[i];
        if !batch.entries[i].installed&&!batch.entries[i].saved_old{continue}
        if !batch.entry_branch_unchanged(plan,entry,false)
            ||(plan.moving&&!plan.source_branch_unchanged(entry)){
            unresolved+=1;continue
        }
        let staged=&mut batch.entries[i];
        if staged.installed{
            let restore=if plan.moving{&entry.source}else{&staged.incoming};
            if (plan.moving&&!entry.source_parent_unchanged())
                || replace_stamp(&entry.target).as_ref()!=Some(&staged.stamp)
                || !destination_free(restore)
                || rename_without_replace(&entry.target,restore).is_err(){
                unresolved+=1;continue
            }
            // If the name changed in the validation/rename gap, restore the
            // actual file to its name if free, and leave the older backup for
            // manual review. Never silently discard the competing object.
            if (plan.moving&&!entry.source_parent_unchanged())||replace_stamp(restore).as_ref()!=Some(&staged.stamp){
                if !plan.moving||entry.source_parent_unchanged(){let _=rename_without_replace(restore,&entry.target);}
                unresolved+=1;continue
            }
            staged.installed=false;
        }
        if staged.saved_old{
            if replace_stamp(&staged.previous).as_ref()!=entry.target_stamp.as_ref()
                || rename_without_replace(&staged.previous,&entry.target).is_err(){
                unresolved+=1;continue
            }
            staged.saved_old=false;
            if replace_stamp(&entry.target).as_ref()!=entry.target_stamp.as_ref(){unresolved+=1;}
        }
    }
    unresolved
}
// Full linear checkpoint at phase boundaries. Local guards protect each
// mutation; the checkpoint also detects unrelated branch changes.
fn installed_entry_unchanged(entry:&ReplaceEntry,staged:&StagedEntry)->bool{
    staged.installed&&replace_stamp(&entry.target).as_ref()==Some(&staged.stamp)
        &&entry.target_stamp.as_ref().is_none_or(|old|staged.saved_old&&replace_stamp(&staged.previous).as_ref()==Some(old))
}
fn installed_batch_unchanged(plan:&ReplacePlan,batch:&StagedBatch)->bool{
    batch.entries.len()==plan.entries.len()
        &&plan.folder.as_ref().is_none_or(|f|f.create_dirs.len()==batch.created_dirs.len())
        &&batch.directories_unchanged(plan)
        &&plan.entries.iter().zip(&batch.entries).all(|(entry,staged)|installed_entry_unchanged(entry,staged))
}
// After successful file renames, source cleanup is a separate, nonrecursive
// phase. Never roll back into a source tree after removing its directories.
// Retain the cut transaction on skips, races or permission errors.
fn finish_folder_move(plan:&ReplacePlan,batch:&StagedBatch)->Result<(),String>{
    let folder=plan.folder.as_ref().ok_or("Missing folder move plan")?;
    let recovery=||batch.recovery.display().to_string();
    let destinations_ok=||installed_batch_unchanged(plan,batch);
    if !destinations_ok()||!folder.source_remainder_matches(&plan.entries){
        return Err(format!("Files moved, but the source remainder or destination changed. No source folders removed; inspect recovery plan: {}",recovery()))
    }
    let root=&folder.source_dirs.first().ok_or("Missing source root")?.path;
    let mut failed=0;
    // Parents precede children in the scan, so reverse order is deepest
    // first within each subtree. Nonempty folders (e.g. skipped files)
    // stay at the source; never recursively delete anything.
    for dir in folder.source_dirs.iter().rev(){
        let relative=dir.path.strip_prefix(root).map_err(|_|"Invalid source directory in move plan")?;
        let target=if relative.as_os_str().is_empty(){folder.target.clone()}else{folder.target.join(relative)};
        if !batch.destination_branch_unchanged(plan,&target,false){
            return Err(format!("Destination branch changed during source cleanup. Inspect recovery plan: {}",recovery()))
        }
        if !folder.source_branch_unchanged(&dir.path){failed+=1;continue}
        match merge_names(&dir.path){
            Some(names) if !names.is_empty()=>{},
            Some(_) if remove_verified_empty_dir(&dir.path,&dir.identity)=>{},
            _=>failed+=1,
        }
    }
    if failed!=0||folder.skipped!=0||!destination_free(root)||!destinations_ok(){
        return Err(format!("Moved {} file(s); {} skipped by choice. Source folders or files remain or require review. Recovery plan: {}",plan.entries.len(),folder.skipped,recovery()))
    }
    Ok(())
}
fn replace_files(plan:&ReplacePlan,p:&Progress)->Result<PathBuf,String>{
    let mut batch=stage_replacement(plan,p)?;
    if !p.wait_copy()||!plan.unchanged()||!batch.directories_unchanged(plan)||!p.begin_finalize(){
        return Err(format!("Replacement cancelled or files changed. Original files untouched by WinRust; recovery plan: {}",batch.recovery.display()))
    }
    // All copies or the whole rename plan are prepared before cancellation
    // is disabled. No cancellation can interrupt the critical rename sequence.
    if let Err(e)=create_merge_dirs(plan,&mut batch){
        let unresolved=rollback_created(plan,&mut batch);
        return Err(format!("{e}. {unresolved} new folder(s) need review. Recovery plan: {}",batch.recovery.display()))
    }
    for i in 0..plan.entries.len(){
        *p.current.lock().unwrap()=plan.entries[i].source.display().to_string();
        if let Err(e)=install_staged(plan,&mut batch,i){
            let unresolved=rollback_staged(plan,&mut batch)+rollback_created(plan,&mut batch);
            p.files.store(0,Relaxed);
            return Err(format!("{e}. {}. Recovery files: {}",
                if unresolved==0{"Completed changes rolled back".into()}else{format!("{unresolved} item(s) require manual recovery")},
                batch.recovery.display()))
        }
        p.files.fetch_add(1,Relaxed);
    }
    if !installed_batch_unchanged(plan,&batch){
        // Original sources/old destinations are still recoverable. Avoid
        // reporting success if an unrelated destination changed late.
        let unresolved=rollback_staged(plan,&mut batch)+rollback_created(plan,&mut batch);
        p.files.store(0,Relaxed);
        return Err(format!("Destination changed after installation. {unresolved} item(s) require review. Recovery: {}",batch.recovery.display()))
    }
    // A competing process may recreate a source name after its move.
    // Do not report a fully completed cut (and clear its clipboard) then.
    if plan.moving && plan.entries.iter().any(|e|!e.source_parent_unchanged()||!destination_free(&e.source)){
        return Err(format!("Move installed, but a source location changed or was recreated. Verify the files; recovery plan: {}",batch.recovery.display()))
    }
    if plan.moving&&plan.folder.is_some(){
        finish_folder_move(plan,&batch)?;
    }
    if !plan.moving&&plan.folder.is_some()&&(plan.folder.as_ref().is_some_and(|f|!f.source_unchanged())||plan.entries.iter().any(|e|!e.source_unchanged())){
        return Err(format!("Reviewed folder snapshot installed, but source folder contents changed; inspect for files not copied or updated. Recovery plan: {}",batch.recovery.display()))
    }
    Ok(batch.previous_dir)
}

/// The first native cross-volume conflict replacement is intentionally
/// bounded to one verified source directory of files or one folder tree on a fixed volume.
/// Reuse the Copy plan for staging/install/rollback; never ask the same-
/// volume rename path to move a staged copy back across volumes.
struct CrossVolumePlan{
    copy:ReplacePlan,
    source_parent:PathBuf,
    source_id:QueueDir,
}
impl CrossVolumePlan{
    fn new(from:&[PathBuf],to:&Path)->Option<Self>{
        let mut copy=ReplacePlan::new(from,to,false)?;
        let source_parent=from.first()?.parent()?.to_owned();
        let source_id=queue_dir(&source_parent)?;
        if source_id.volume==copy.parent.volume{return None}
        for entry in &mut copy.entries{
            let dir=queue_dir(entry.source.parent()?)?;
            if dir!=source_id||entry.source_stamp.volume!=source_id.volume{return None}
            entry.source_parent=Some(dir);
        }
        let plan=Self{copy,source_parent,source_id};
        if !plan.unchanged(){return None}
        Some(plan)
    }
    fn for_folder(source:&Path,to:&Path,p:&Progress)->Option<Self>{
        // Reuse the copy-only merge scan and choices, because destination
        // installation copies across volumes. Original source files are
        // retained by same-volume rename into a sibling recovery directory.
        let copy=ReplacePlan::for_merge_operation(source,to,false,p)?;
        let source_parent=source.parent()?.to_owned();
        let source_id=queue_dir(&source_parent)?;
        if source_id.volume==copy.parent.volume{return None}
        let folder=copy.folder.as_ref()?;
        if folder.source_dirs.is_empty()
            ||folder.source_dirs.iter().any(|d|d.identity.volume!=source_id.volume)
            ||copy.entries.iter().any(|e|e.source_stamp.volume!=source_id.volume
                ||e.source_parent.as_ref().is_none_or(|d|d.volume!=source_id.volume)){
            return None
        }
        let plan=Self{copy,source_parent,source_id};
        if !plan.unchanged(){return None}
        Some(plan)
    }
    fn source_parent_unchanged(&self)->bool{
        queue_dir(&self.source_parent).as_ref()==Some(&self.source_id)
    }
    fn unchanged(&self)->bool{
        self.source_parent_unchanged()&&self.copy.unchanged()
    }
}
struct CrossSourceRecovery{
    folder:PathBuf,
    identity:QueueDir,
    slots:Vec<PathBuf>,
    moved:Vec<bool>,
}
impl CrossSourceRecovery{
    fn unchanged(&self,plan:&CrossVolumePlan)->bool{
        plan.source_parent_unchanged()&&queue_dir(&self.folder).as_ref()==Some(&self.identity)
    }
}
fn reserve_source_recovery(plan:&CrossVolumePlan)->Result<CrossSourceRecovery,String>{
    if !plan.unchanged(){return Err("Source or destination changed before source recovery preparation.".into())}
    for n in 1..=10_000{
        if !plan.source_parent_unchanged()||!plan.copy.base_parent_unchanged(){
            return Err("Source or destination parent changed before recovery preparation.".into())
        }
        let name=if n==1{"WinRust cross-volume source backup".to_owned()}else{format!("WinRust cross-volume source backup ({n})")};
        let folder=plan.source_parent.join(name);
        match fs::create_dir(&folder){
            Ok(())=>{
                let identity=queue_dir(&folder).filter(|d|d.volume==plan.source_id.volume)
                    .ok_or_else(||format!("Cannot verify source recovery folder: {}",folder.display()))?;
                let slots=(0..plan.copy.entries.len()).map(|i|folder.join(format!("{:04}.file",i+1))).collect();
                let recovery=CrossSourceRecovery{folder,identity,slots,moved:vec![false;plan.copy.entries.len()]};
                if !recovery.unchanged(plan){return Err("Source recovery folder changed.".into())}
                return Ok(recovery)
            }
            Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{},
            Err(e)=>return Err(format!("Cannot reserve source recovery: {e}")),
        }
    }
    Err("No available source recovery folder name.".into())
}
/// Before installing any destination or moving any original source, compare
/// the primary data streams, flush the staged copy and guard against writes
/// during comparison. Alternate streams/security metadata are not claimed
/// as verified; the source object remains in recovery for that reason too.
fn verify_cross_copy(entry:&ReplaceEntry,staged:&StagedEntry,p:&Progress)->Result<(),String>{
    use std::{io::Read,os::windows::fs::OpenOptionsExt};
    use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
    if !p.wait_copy()||!entry.unchanged()||replace_stamp(&staged.incoming).as_ref()!=Some(&staged.stamp){
        return Err("Cross-volume verification cancelled or an item changed.".into())
    }
    *p.current.lock().unwrap()=format!("Verifying {}",entry.source.display());
    let mut source=fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(&entry.source)
        .map_err(|e|format!("Cannot lock source for verification: {e}"))?;
    let mut dest=fs::OpenOptions::new().read(true).write(true).share_mode(FILE_SHARE_READ).open(&staged.incoming)
        .map_err(|e|format!("Cannot lock staged copy for verification: {e}"))?;
    dest.sync_all().map_err(|e|format!("Cannot flush staged copy: {e}"))?;
    let mut a=vec![0u8;256*1024];
    let mut b=vec![0u8;256*1024];
    let mut left=entry.source_stamp.size;
    while left>0{
        if !p.wait_copy(){return Err("Cross-volume verification cancelled.".into())}
        let n=left.min(a.len() as u64) as usize;
        source.read_exact(&mut a[..n]).map_err(|e|format!("Cannot verify source: {e}"))?;
        dest.read_exact(&mut b[..n]).map_err(|e|format!("Cannot verify staged file: {e}"))?;
        if a[..n]!=b[..n]{return Err(format!("Staged file differs from source: {}",entry.source.display()))}
        left-=n as u64;
    }
    if source.read(&mut a[..1]).map_err(|e|e.to_string())?!=0||dest.read(&mut b[..1]).map_err(|e|e.to_string())?!=0{
        return Err("File length changed during verification.".into())
    }
    drop(source);drop(dest);
    if !p.wait_copy()||!entry.unchanged()||replace_stamp(&staged.incoming).as_ref()!=Some(&staged.stamp){
        return Err("File changed after verification or operation cancelled.".into())
    }
    Ok(())
}
fn write_cross_map_contents(out:&mut impl std::io::Write,plan:&CrossVolumePlan,batch:&StagedBatch,recovery:&CrossSourceRecovery)->std::io::Result<()>{
        writeln!(out,"WinRust cross-volume move with retained originals. Planned locations, NOT a record of completed changes.")?;
        writeln!(out,"The source recovery files are ORIGINAL file objects. Source volume space is not freed. The destination copies were checked for primary stream bytes; other streams and metadata are not independently verified.")?;
        writeln!(out,"Do not delete recovery files before checking actual data. Restore only into a free name.")?;
        writeln!(out,"Destination recovery: {}\nSource recovery: {}\n",batch.recovery.display(),recovery.folder.display())?;
        if let Some(folder)=&plan.copy.folder{
            writeln!(out,"Folder merge: only after original files are retained and verified, remove verified empty source directories. Restore missing original directories manually before restoring files.")?;
            writeln!(out,"Skipped files retained in place: {}",folder.skipped)?;
            for dir in &folder.source_dirs{writeln!(out,"Original source directory: {}",dir.path.display())?;}
            for path in &folder.create_dirs{writeln!(out,"Planned new destination directory: {}",path.display())?;}
            writeln!(out)?;
        }
        for (i,entry) in plan.copy.entries.iter().enumerate(){
            writeln!(out,"Original source: {}\nRetained original: {}\nDestination: {}\nPrevious destination: {}\nStaged copy: {}\n",
                entry.source.display(),recovery.slots[i].display(),entry.target.display(),
                if entry.target_stamp.is_some(){batch.entries[i].previous.display().to_string()}else{"(none at confirmation)".into()},
                batch.entries[i].incoming.display())?;
        }
    Ok(())
}
fn write_cross_recovery_map(plan:&CrossVolumePlan,batch:&StagedBatch,recovery:&CrossSourceRecovery)->Result<(),String>{
    use std::io::Write;
    for folder in [&batch.recovery,&recovery.folder]{
        if !batch.directories_unchanged(&plan.copy)||!recovery.unchanged(plan)||!plan.unchanged(){
            return Err("A recovery location or reviewed item changed before finalization.".into())
        }
        let path=folder.join("Cross-volume move plan.txt");
        let file=fs::OpenOptions::new().write(true).create_new(true).open(&path)
            .map_err(|e|format!("Cannot create {}: {e}",path.display()))?;
        let mut out=std::io::BufWriter::with_capacity(128*1024,file);
        write_cross_map_contents(&mut out,plan,batch,recovery)
            .and_then(|_|out.flush()).and_then(|_|out.get_ref().sync_all())
            .map_err(|e|format!("Cannot flush {}: {e}",path.display()))?;
    }
    Ok(())
}
fn cross_destinations_installed(plan:&CrossVolumePlan,batch:&StagedBatch)->bool{
    installed_batch_unchanged(&plan.copy,batch)
}
fn quarantine_cross_source(plan:&CrossVolumePlan,batch:&StagedBatch,recovery:&mut CrossSourceRecovery,i:usize)->Result<(),String>{
    let entry=&plan.copy.entries[i];
    if !batch.entry_branch_unchanged(&plan.copy,entry,false)
        ||!installed_entry_unchanged(entry,&batch.entries[i])||!recovery.unchanged(plan)
        ||!plan.copy.source_branch_unchanged(entry)
        ||!entry.source_unchanged()||!destination_free(&recovery.slots[i]){
        return Err(format!("Source or destination changed before retaining original: {}",entry.source.display()))
    }
    // A same-volume no-overwrite rename only. Never delete original data.
    rename_without_replace(&entry.source,&recovery.slots[i])
        .map_err(|e|format!("Cannot preserve original {}: {e}",entry.source.display()))?;
    recovery.moved[i]=true;
    if replace_stamp(&recovery.slots[i]).as_ref()!=Some(&entry.source_stamp)||!destination_free(&entry.source){
        return Err(format!("Original or source name changed during retention: {}",entry.source.display()))
    }
    Ok(())
}
fn rollback_cross_sources(plan:&CrossVolumePlan,recovery:&mut CrossSourceRecovery)->usize{
    let mut unresolved=0;
    for i in (0..recovery.moved.len()).rev(){
        if !recovery.moved[i]{continue}
        let entry=&plan.copy.entries[i];
        if !recovery.unchanged(plan)||!entry.source_parent_unchanged()||!plan.copy.source_branch_unchanged(entry)
            ||replace_stamp(&recovery.slots[i]).as_ref()!=Some(&entry.source_stamp)
            ||!destination_free(&entry.source)
            ||rename_without_replace(&recovery.slots[i],&entry.source).is_err(){
            unresolved+=1;continue
        }
        recovery.moved[i]=false;
        if !entry.source_unchanged(){unresolved+=1}
    }
    unresolved
}
fn cross_move_failure(plan:&CrossVolumePlan,batch:&mut StagedBatch,recovery:&mut CrossSourceRecovery,reason:&str)->String{
    let unresolved=rollback_cross_sources(plan,recovery);
    // Do not remove any installed copy while an original is unverified or
    // cannot be returned to its exact source name. Both volumes retain data.
    let result=if unresolved==0&&plan.copy.entries.iter().all(ReplaceEntry::source_unchanged){
        let dest_unresolved=rollback_staged(&plan.copy,batch)+rollback_created(&plan.copy,batch);
        if dest_unresolved==0{"Completed changes rolled back.".into()}else{format!("{dest_unresolved} destination item(s) require review.")}
    }else{
        format!("Source restoration uncertain ({unresolved} unresolved rename(s)); installed destination copies kept for review.")
    };
    format!("{reason}. {result} Destination recovery: {}. Source recovery: {}",batch.recovery.display(),recovery.folder.display())
}
// After files are installed and their original objects retained, directory
// cleanup is a separate nonrecursive step. Once a source directory has
// been removed, never attempt rollback into that missing tree.
fn finish_cross_folder(plan:&CrossVolumePlan,batch:&StagedBatch,recovery:&CrossSourceRecovery)->Result<(),String>{
    let folder=plan.copy.folder.as_ref().ok_or("Missing cross-volume folder plan")?;
    let locations=||format!("Destination recovery: {}. Source recovery: {}",batch.recovery.display(),recovery.folder.display());
    // Source file parent directories will disappear during cleanup. Verify
    // the retained originals by their recovery slots, not via missing paths.
    let retained_ok=||cross_destinations_installed(plan,batch)&&recovery.unchanged(plan)
        &&plan.copy.entries.iter().enumerate().all(|(i,entry)|
            recovery.moved[i]&&replace_stamp(&recovery.slots[i]).as_ref()==Some(&entry.source_stamp));
    if !retained_ok()||!folder.source_remainder_matches(&plan.copy.entries){
        return Err(format!("Copies installed and originals retained, but folder contents changed. No original directories removed. {}",locations()))
    }
    let root=&folder.source_dirs.first().ok_or("Missing source root")?.path;
    let mut failed=0;
    for dir in folder.source_dirs.iter().rev(){
        let relative=dir.path.strip_prefix(root).map_err(|_|"Invalid source directory in cross-volume plan")?;
        let target=if relative.as_os_str().is_empty(){folder.target.clone()}else{folder.target.join(relative)};
        if !recovery.unchanged(plan)||!batch.destination_branch_unchanged(&plan.copy,&target,false){
            return Err(format!("Destination branch or original recovery changed during source folder cleanup. {}",locations()))
        }
        if !folder.source_branch_unchanged(&dir.path){failed+=1;continue}
        match merge_names(&dir.path){
            Some(names) if !names.is_empty()=>{},
            Some(_) if remove_verified_empty_dir(&dir.path,&dir.identity)=>{},
            _=>failed+=1,
        }
    }
    if failed!=0||folder.skipped!=0||!destination_free(root)||!retained_ok(){
        return Err(format!("Moved {} file(s); {} skipped by choice. Source folder remains or requires review. Original data retained; source space not freed. {}",plan.copy.entries.len(),folder.skipped,locations()))
    }
    Ok(())
}
fn replace_cross_volume(plan:&CrossVolumePlan,p:&Progress)->Result<(PathBuf,PathBuf),String>{
    let mut batch=stage_replacement(&plan.copy,p)?;
    for (entry,staged) in plan.copy.entries.iter().zip(&batch.entries){
        if !batch.entry_branch_unchanged(&plan.copy,entry,true)||!plan.copy.source_branch_unchanged(entry){
            return Err(format!("Destination or source branch changed: {}",batch.recovery.display()))
        }
        verify_cross_copy(entry,staged,p)
            .map_err(|e|format!("{e}. Originals untouched by WinRust. Destination recovery: {}",batch.recovery.display()))?;
    }
    if !p.wait_copy()||!plan.unchanged(){
        return Err(format!("Operation cancelled or files changed. Originals untouched by WinRust. Destination recovery: {}",batch.recovery.display()))
    }
    let mut recovery=reserve_source_recovery(plan)
        .map_err(|e|format!("{e}. Originals untouched by WinRust. Destination recovery: {}",batch.recovery.display()))?;
    write_cross_recovery_map(plan,&batch,&recovery)
        .map_err(|e|format!("{e}. Originals untouched by WinRust. Recovery: {} and {}",batch.recovery.display(),recovery.folder.display()))?;
    if !plan.unchanged()||!batch.directories_unchanged(&plan.copy)||!recovery.unchanged(plan)||!p.begin_finalize(){
        return Err(format!("Operation cancelled or items changed before finalization. Originals untouched by WinRust. Recovery: {} and {}",batch.recovery.display(),recovery.folder.display()))
    }
    if let Err(e)=create_merge_dirs(&plan.copy,&mut batch){
        return Err(cross_move_failure(plan,&mut batch,&mut recovery,&e))
    }
    for i in 0..plan.copy.entries.len(){
        *p.current.lock().unwrap()=format!("Installing {}",plan.copy.entries[i].target.display());
        if let Err(e)=install_staged(&plan.copy,&mut batch,i){
            return Err(cross_move_failure(plan,&mut batch,&mut recovery,&e))
        }
    }
    if !cross_destinations_installed(plan,&batch)||!recovery.unchanged(plan){
        return Err(cross_move_failure(plan,&mut batch,&mut recovery,"Destination changed before retaining originals"))
    }
    for i in 0..plan.copy.entries.len(){
        *p.current.lock().unwrap()=format!("Retaining original {}",plan.copy.entries[i].source.display());
        if let Err(e)=quarantine_cross_source(plan,&batch,&mut recovery,i){
            p.files.store(0,Relaxed);
            return Err(cross_move_failure(plan,&mut batch,&mut recovery,&e))
        }
        p.files.fetch_add(1,Relaxed);
    }
    if !cross_destinations_installed(plan,&batch)||!recovery.unchanged(plan)||plan.copy.entries.iter().enumerate().any(|(i,entry)|
        !entry.source_parent_unchanged()||!destination_free(&entry.source)||replace_stamp(&recovery.slots[i]).as_ref()!=Some(&entry.source_stamp)){
        p.files.store(0,Relaxed);
        return Err(cross_move_failure(plan,&mut batch,&mut recovery,"Source or destination changed after cross-volume move"))
    }
    if let Some(folder)=&plan.copy.folder{
        // No source-directory deletion has happened yet, so this exact
        // remainder check can still trigger a normal reverse rollback.
        if !folder.source_remainder_matches(&plan.copy.entries){
            p.files.store(0,Relaxed);
            return Err(cross_move_failure(plan,&mut batch,&mut recovery,"Source folder remainder changed before cleanup"))
        }
        finish_cross_folder(plan,&batch,&recovery)?;
    }
    Ok((batch.recovery,recovery.folder))
}

/// All filesystem moves and copies use the same job/popup. Plain writable
/// destinations get WinRust conflict choices before anything is copied.
/// Protected or non-filesystem operations retain system confirmation.
pub fn transfer(h: isize, from: Vec<PathBuf>, to: PathBuf, moving: bool, cut_seq: Option<u32>) -> bool {
    if from.is_empty() { return false; }
    let what = if moving { t!("Перемещение", "Moving", ja: "移動中", pt: "Movendo", zh: "正在移动") } else { t!("Копирование", "Copying", ja: "コピー中", pt: "Copiando", zh: "正在复制") }.to_string();
    let cut = cut_seq.filter(|_| moving).map(|seq| (from.clone(),seq));
    let waiting=busy();
    // A deferred cut is a distinct narrow handle-based operation. It never
    // drops into the ordinary move/conflict pipeline after waiting.
    if moving&&waiting {
        let Some(seq)=cut_seq.filter(|&seq|seq==crate::sh::clipboard_sequence())else{return false};
        if from.len()==1{
            let Some(guard)=QueuedCut::capture(&from,&to,seq)else{return false};
            let route=Some((QueueKind::Cut,guard.source.display().to_string(),to.display().to_string()));
            return schedule(h,what,cut,route,move|p|guard.execute(p,commit_clipboard_cut))
        }
        let Some(guard)=QueuedCutBatch::capture(&from,&to,seq)else{return false};
        let route=Some((QueueKind::Cut,format!("{} (+{} more)",from[0].display(),from.len()-1),to.display().to_string()));
        return schedule(h,what,cut,route,move|p|guard.execute(p,|batch,files,p|{
            if unsafe{windows_sys::Win32::UI::WindowsAndMessaging::IsWindow(h as _)}==0{
                return Err("Queued move cancelled: originating window closed. Nothing moved.".into())
            }
            with_cut_clipboard(|observed|batch.commit_at_sequence(observed,files,p,recovery::rename_locked))
        }))
    }
    // Only guarded, already-resolved local file/folder copies may otherwise
    // wait. Unsupported cuts, permanent deletes and virtual items remain immediate-only.
    let guard=if !moving&&waiting{QueueGuard::capture(&from,&to)}else{None};
    let queue_route=guard.as_ref().map(|_|{
        let mut source=from[0].display().to_string();
        if from.len()>1{source+=&format!(" (+{} more)",from.len()-1);}
        (QueueKind::Copy,source,to.display().to_string())
    });
    schedule(h,what,cut,queue_route,move |p| {
        if let Some(guard)=guard{
            if !guard.unchanged(&to){return Err("Queued copy skipped: source or destination changed while waiting.".into())}
        }
        *p.route.lock().unwrap()=format!("{} → {}",from.first().and_then(|p|p.parent()).map_or(String::new(),|p|p.display().to_string()),to.display());
        if p.cancelled() { return Err("Cancelled".into()); }
        let native = can_fast_copy(&from, &to) && writable(&to);
        let same_drive = moving && from.iter().all(|src| same_volume(src, &to));
        let can_copy = if native { nonconflicting(&from,&to) } else { Vec::new() };
        let conflict_count = if native { from.len()-can_copy.len() } else { 0 };
        if conflict_count>0 {
            use crate::transfer_popup::ConflictChoice;
            let replacement=ReplacePlan::new(&from,&to,moving).filter(|plan|plan.conflicts()==conflict_count);
            let cross=if moving&&replacement.is_none(){CrossVolumePlan::new(&from,&to).filter(|p|p.copy.conflicts()==conflict_count)}else{None};
            let merge=if from.len()==1{ReplacePlan::for_merge_operation(&from[0],&to,moving,p)}else{None};
            let cross_merge=if moving&&from.len()==1&&merge.is_none(){CrossVolumePlan::for_folder(&from[0],&to,p)}else{None};
            let action=if let Some(mut plan)=merge{
                use crate::transfer_popup::MergeChoice;
                let folder=plan.folder.as_ref().unwrap();
                match crate::transfer_popup::ask_merge(p.clone(),folder.target.clone(),plan.entries.len(),folder.create_dirs.len(),plan.merge_conflicts(),plan.moving,false){
                    MergeChoice::Merge(choices)=>{
                        if p.cancelled()||!plan.select_merge(&choices){
                            return Err("Folder merge cancelled or reviewed files changed. No items changed.".into())
                        }
                        if !plan.moving&&plan.entries.is_empty()&&plan.folder.as_ref().is_some_and(|f|f.create_dirs.is_empty()){
                            crate::fm::live::post_boxed(h,crate::fm::live::MSG_SAY,"No changes needed; existing files kept.".to_string());
                            return Ok(())
                        }
                        p.pausable.store(!plan.moving,Relaxed);
                        let backup=replace_files(&plan,p)?;
                        crate::fm::live::post_boxed(h,crate::fm::live::MSG_SAY,format!("{} folder merge completed. Recovery: {}",if plan.moving{"Move"}else{"Copy"},backup.parent().unwrap_or(&backup).display()));
                        return Ok(())
                    }
                    MergeChoice::KeepBoth=>ConflictChoice::KeepBoth,
                    MergeChoice::SystemReview=>ConflictChoice::SystemReview,
                    MergeChoice::Cancel=>ConflictChoice::Cancel,
                }
            }else if let Some(mut plan)=cross_merge{
                use crate::transfer_popup::MergeChoice;
                let folder=plan.copy.folder.as_ref().unwrap();
                match crate::transfer_popup::ask_merge(p.clone(),folder.target.clone(),plan.copy.entries.len(),folder.create_dirs.len(),plan.copy.merge_conflicts(),true,true){
                    MergeChoice::Merge(choices)=>{
                        if p.cancelled()||!plan.copy.select_merge(&choices){
                            return Err("Folder merge cancelled or reviewed files changed. No items changed.".into())
                        }
                        p.pausable.store(true,Relaxed);
                        let (dest,src)=replace_cross_volume(&plan,p)?;
                        crate::fm::live::post_boxed(h,crate::fm::live::MSG_SAY,format!("Folder move completed. Originals retained (space not freed): {}. Previous destination: {}",src.display(),dest.display()));
                        return Ok(())
                    }
                    MergeChoice::KeepBoth=>ConflictChoice::KeepBoth,
                    MergeChoice::SystemReview=>ConflictChoice::SystemReview,
                    MergeChoice::Cancel=>ConflictChoice::Cancel,
                }
            }else{crate::transfer_popup::ask_conflict(p.clone(),conflict_count,from.len(),to.clone(),replacement.is_some()||cross.is_some(),cross.is_some())};
            if action==ConflictChoice::ReplaceBackup {
                if let Some(plan)=cross{
                    p.pausable.store(true,Relaxed);
                    let (dest,src)=replace_cross_volume(&plan,p)?;
                    crate::fm::live::post_boxed(h,crate::fm::live::MSG_SAY,format!("Move completed. Original source retained (space not freed): {}. Previous destination: {}",src.display(),dest.display()));
                    return Ok(())
                }
                let plan=replacement.ok_or("Native replacement is unavailable for this selection.")?;
                p.pausable.store(!plan.moving,Relaxed);
                let backup=replace_files(&plan,p)?;
                crate::fm::live::post_boxed(h,crate::fm::live::MSG_SAY,format!("{} completed. Previous files: {}",if plan.moving{"Move"}else{"Copy"},backup.display()));
                return Ok(())
            }
            if p.cancelled() || action==ConflictChoice::Cancel {return Err("File operation cancelled; no items changed.".into())}
            if action!=ConflictChoice::SystemReview {
                let keep=action==ConflictChoice::KeepBoth;
                let selected=if keep {from.as_slice()} else {can_copy.as_slice()};
                if !selected.is_empty() {
                    p.pausable.store(true,Relaxed);
                    if same_drive {move_resolved(selected,&to,keep,p)?;}
                    else {
                        let adaptive=adaptive_copy();
                        copy_with_policy(selected,&to,moving,p,adaptive,keep)?;
                    }
                }
                // Retain the exact cut transaction on partial moves.
                if moving && selected.len()!=from.len() {
                    return Err(format!("Moved {} item(s); {} skipped and retained at the source.",selected.len(),from.len()-selected.len()));
                }
                return Ok(());
            }
        }
        if native && !same_drive && conflict_count==0 {
            p.pausable.store(true,Relaxed);
            copy_with_policy(&from,&to,moving,p,adaptive_copy(),false)
        } else {
            p.system_assisted.store(true,Relaxed);
            crate::sh::transfer_with_progress(h, &from, &to, moving, p.clone()).map_err(|e| e.to_string())?;
            // A shell move can skip a conflict; do not clear cut unless all
            // exact source paths actually disappeared. Never delete them here.
            if moving && from.iter().any(|src| !fs::symlink_metadata(src).is_err_and(|e| e.kind()==std::io::ErrorKind::NotFound)) {
                return Err("Move incomplete: one or more source items remain.".into());
            }
            Ok(())
        }
    })
}

/// Shell namespace clipboard items (phone, compressed folders) also get our
/// progress popup. Capture the sequence so a newer clipboard isn't pasted.
pub fn transfer_virtual(h: isize, to: PathBuf, seq: u32) -> bool {
    spawn(h, "Copying".into(), move |p| {
        p.system_assisted.store(true,Relaxed);
        *p.route.lock().unwrap()=format!("Clipboard → {}",to.display());
        crate::sh::paste_items_with_progress(h,&to,seq,p.clone()).map_err(|e|e.to_string())
    })
}

fn adaptive_copy()->bool{
    std::env::var("WINRUST_TRANSFER_ENGINE").map_or_else(|_|winrust_common::style::ADAPTIVE_TRANSFER.get(),|s|s.eq_ignore_ascii_case("adaptive"))
}
fn copy_now(from: &[PathBuf], to: &Path, then_delete: bool, p: &Progress) -> Result<(), String> {
    copy_with_mode(from,to,then_delete,p,adaptive_copy())
}
fn copy_with_mode(from: &[PathBuf], to: &Path, then_delete: bool, p: &Progress, adaptive:bool) -> Result<(), String> {
    copy_with_policy(from,to,then_delete,p,adaptive,true)
}
fn copy_with_policy(from: &[PathBuf], to: &Path, then_delete: bool, p: &Progress, adaptive:bool,keep_both:bool) -> Result<(), String> {
    let mut entries = vec![];
    let mut links = vec![];
    let seek=from.iter().any(|p|drive_slot(p).is_none()||seek_penalty(p))||drive_slot(to).is_none()||seek_penalty(to);
    let roots=plan_roots(from,to,keep_both)?;
    if adaptive && !seek {
        let (found, skipped)=winrust_transfer::scan(&roots,winrust_transfer::worker_count(false,16,0),||p.wait_copy()).map_err(|e|e.to_string())?;
        entries=found;links=skipped;
    } else {
        for (src,rel) in roots {
            if !p.wait_copy(){return Err(t!("Отменено", "Cancelled", ja: "キャンセルされました", pt: "Cancelado", zh: "已取消").to_string());}
            walk_links(&src,rel,&mut entries,&mut links).map_err(|e|format!("{}: {e}",src.display()))?;
        }
    }
    // A move deletes the source tree, and the folder links in it are not copied (a link may point anywhere): refuse before anything is touched.
    if then_delete && !links.is_empty() {
        return Err(format!("A folder link ({}) cannot be moved to another drive. Nothing was moved.", links[0].display()));
    }
    // Capture length and last-write time for every source before a cross-volume move.
    // Reparse points are not silently converted to ordinary files during a move.
    let original:Vec<_>=if then_delete {
        use std::os::windows::fs::MetadataExt;
        entries.iter().filter_map(|(src,rel,size)|size.map(|n|(src,rel,n))).map(|(src,rel,n)|{
            let m=fs::symlink_metadata(src).map_err(|e|format!("{}: {e}",src.display()))?;
            if m.file_attributes()&0x400!=0||m.len()!=n{return Err(format!("Source is a reparse point or changed during scan: {}",src.display()))}
            Ok((src.clone(),rel.clone(),n,m.last_write_time()))
        }).collect::<Result<Vec<_>,String>>()?
    }else{Vec::new()};
    p.total_files.store(entries.iter().filter(|e| e.2.is_some()).count() as u64, Relaxed);
    p.total_bytes.store(entries.iter().filter_map(|e| e.2).sum(), Relaxed);
    for (_, rel, size) in &entries {
        if !p.wait_copy(){return Err(t!("Отменено", "Cancelled", ja: "キャンセルされました", pt: "Cancelado", zh: "已取消").to_string());}
        if size.is_none() {
            // Both scanners emit parents before children. create_dir is
            // intentional: create_dir_all would silently merge a late collision.
            fs::create_dir(to.join(rel)).map_err(|e| format!("{}: {e}", to.join(rel).display()))?;
        }
    }
    let mut files: Vec<&Entry> = entries.iter().filter(|e| e.2.is_some()).collect();
    files.sort_by_key(|e| std::cmp::Reverse(e.2)); // big ones first: the small ones fill the gaps at the end
    let threads = if adaptive { winrust_transfer::worker_count(seek,files.len(),p.total_bytes.load(Relaxed)) } else if seek { 1 } else { std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 8) };
    let next = AtomicU64::new(0);
    let errors: Mutex<Vec<String>> = Mutex::new(vec![]);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                while let Some(e) = files.get(next.fetch_add(1, Relaxed) as usize) {
                    if !p.wait_copy() { break; }
                    if let Ok(mut name)=p.current.try_lock(){*name=e.0.file_name().unwrap_or_default().to_string_lossy().into_owned();}
                    let dst = to.join(&e.1);
                    match copy_file(&e.0, &dst, e.2.unwrap(), p) {
                        Ok(()) => _ = p.files.fetch_add(1, Relaxed),
                        Err(err) => errors.lock().unwrap().push(format!("{}: {err}", e.0.display())),
                    }
                }
            });
        }
    });
    let errors = errors.into_inner().unwrap();
    if p.cancelled() {
        // stopped on request: the files that were stopped are not listed as errors, a move deletes nothing, and the window is told
        // (an error, so that a cut stays on the clipboard)
        return Err(t!("Отменено", "Cancelled", ja: "キャンセルされました", pt: "Cancelado", zh: "已取消").to_string());
    }
    if !errors.is_empty() {
        let more = if errors.len() > 5 { format!("\n... and {} more", errors.len() - 5) } else { String::new() };
        let kept = if then_delete { "\nNothing was deleted from the source." } else { "" };
        return Err(format!("{} file(s) were not copied:\n{}{more}{kept}", errors.len(), errors[..errors.len().min(5)].join("\n")));
    }
    if then_delete {
        use std::os::windows::fs::MetadataExt;
        for (src,rel,n,modified) in &original {
            if !p.wait_copy(){return Err(t!("Отменено", "Cancelled", ja: "キャンセルされました", pt: "Cancelado", zh: "已取消").to_string());}
            let unchanged=fs::symlink_metadata(src).is_ok_and(|m|m.is_file()&&m.file_attributes()&0x400==0&&m.len()==*n&&m.last_write_time()==*modified);
            let copied=fs::symlink_metadata(to.join(rel)).is_ok_and(|m|m.is_file()&&m.file_attributes()&0x400==0&&m.len()==*n);
            if !unchanged||!copied{return Err(format!("File changed or destination size mismatch: {}. Source files retained.",src.display()));}
        }
        if !p.begin_finalize(){return Err(t!("Отменено", "Cancelled", ja: "キャンセルされました", pt: "Cancelado", zh: "已取消").to_string());}
        let stayed = remove_moved(&entries);
        if !stayed.is_empty() {
            let more = if stayed.len() > 5 { format!("\n... and {} more", stayed.len() - 5) } else { String::new() };
            return Err(format!("Copied, but {} item(s) stayed in the source (changed or added after the move began, or could not be removed):\n{}{more}", stayed.len(), stayed[..stayed.len().min(5)].join("\n")));
        }
    }
    Ok(())
}

/// After a move across drives: deletes from the source only what was scanned and copied (a file whose size changed since the scan was
/// copied as it was then, so it stays), and a folder only when it is empty by then. Gives what stayed, with why.
fn remove_moved(entries: &[Entry]) -> Vec<String> {
    let mut stayed = vec![];
    for (src, _, size) in entries.iter().rev() { // contents before their folder
        let r = match size {
            Some(n) if fs::metadata(src).is_ok_and(|m| m.len() != *n) => Err(std::io::Error::other("it changed after it was scanned")),
            Some(_) => fs::remove_file(src),
            None => fs::remove_dir(src), // not empty = something new is in it
        };
        if let Err(e) = r.or_else(|e| if e.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(e) }) {
            stayed.push(format!("{}: {e}", src.display()));
        }
    }
    stayed
}

// ---------- ZIP / 7z ----------

/// Files at most this big are compressed on worker threads in memory; bigger ones are streamed by the writer itself.
const PAR_MAX: u64 = 64 << 20;

pub fn zip(h: isize, from: Vec<PathBuf>, dest: PathBuf) -> bool {
    let what = tf!("Упаковка {}", "Packing {}", ja: "{} を圧縮中", pt: "Compactando {}", zh: "正在压缩 {}", dest.file_name().unwrap_or_default().to_string_lossy());
    spawn(h, what, move |p| zip_now(&from, &dest, p).or_else(|e| if p.cancelled() { Ok(()) } else { Err(e) }))
}

/// Archive name of an entry: forward slashes, as ZIP wants.
fn zip_name(rel: &Path) -> String {
    rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

/// Packs `from` into the archive `dest`. The archive is created first, with `create_new` (a name that got taken meanwhile moves on to
/// "name (2).zip", nothing is truncated), and a failed or cancelled pack removes that file and only that one.
fn zip_now(from: &[PathBuf], dest: &Path, p: &Progress) -> Result<(), String> {
    let (file, dest) = create_free_file(dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    zip_into(from, &dest, file, p).inspect_err(|_| _ = fs::remove_file(&dest))
}

fn zip_into(from: &[PathBuf], dest: &Path, file: fs::File, p: &Progress) -> Result<(), String> {
    use crate::zipx::{self, Prepared, Writer};
    let mut entries = vec![];
    for src in from {
        let name = src.file_name().ok_or_else(|| format!("{}: no name", src.display()))?;
        walk(src, PathBuf::from(name), &mut entries).map_err(|e| format!("{}: {e}", src.display()))?;
    }
    entries.retain(|e| e.0 != dest); // packing the folder the archive is written into
    p.total_files.store(entries.iter().filter(|e| e.2.is_some()).count() as u64, Relaxed);
    p.total_bytes.store(entries.iter().filter_map(|e| e.2).sum(), Relaxed);
    let mut w = Writer::new(std::io::BufWriter::with_capacity(1 << 20, file));
    let err = |e: &dyn std::fmt::Display, path: &Path| format!("{}: {e}", path.display());
    for (src, rel, size) in &entries {
        if size.is_none() {
            w.add_dir(&zip_name(rel), zipx::dos_time(src)).map_err(|e| err(&e, src))?;
        }
    }
    let small: Vec<&Entry> = entries.iter().filter(|e| e.2.is_some_and(|s| s <= PAR_MAX)).collect();
    // one file at a time when a spinning disk is read from or written to: the threads would only make the heads travel
    let hdd = from.iter().any(|p| seek_penalty(p)) || seek_penalty(dest);
    let threads = if hdd { 1 } else { std::thread::available_parallelism().map_or(4, |n| n.get()) };
    let next = AtomicU64::new(0);
    let (tx, rx) = std::sync::mpsc::sync_channel::<Result<Prepared, String>>(threads * 2); // bounded: memory stays small
    let written: Result<(), String> = std::thread::scope(|s| {
        for _ in 0..threads {
            let tx = tx.clone();
            let (small, next) = (&small, &next);
            s.spawn(move || {
                while let Some(e) = small.get(next.fetch_add(1, Relaxed) as usize) {
                    let r = zipx::prepare(zip_name(&e.1), &e.0).map_err(|x| format!("{}: {x}", e.0.display()));
                    if tx.send(r).is_err() {
                        break; // the writer gave up
                    }
                }
            });
        }
        drop(tx);
        for r in rx {
            if p.cancelled() {
                return Err(t!("Отменено", "Cancelled", ja: "キャンセルされました", pt: "Cancelado", zh: "已取消").to_string());
            }
            let f = r?;
            let n = f.uncompressed_size();
            w.add_prepared(f).map_err(|e| e.to_string())?;
            p.bytes.fetch_add(n, Relaxed);
            p.files.fetch_add(1, Relaxed);
        }
        Ok(())
    });
    written?;
    for (src, rel, _) in entries.iter().filter(|e| e.2.is_some_and(|s| s > PAR_MAX)) {
        w.add_stream(zip_name(rel), src, |n| { p.bytes.fetch_add(n, Relaxed); !p.cancelled() }).map_err(|e| err(&e, src))?;
        p.files.fetch_add(1, Relaxed);
    }
    w.finish().map_err(|e| err(&e, dest))?;
    Ok(())
}

pub fn is_archive(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip") || e.eq_ignore_ascii_case("7z"))
}

/// Unpacks each archive into a new folder named after it, next to it.
pub fn extract(h: isize, archives: Vec<PathBuf>, dir: PathBuf) -> bool {
    let what = tf!("Распаковка {}", "Extracting {}", ja: "{} を展開中", pt: "Extraindo {}", zh: "正在解压 {}", archives.iter().map(|a| a.file_name().unwrap_or_default().to_string_lossy()).collect::<Vec<_>>().join(", "));
    spawn(h, what, move |p| extract_now(&archives, &dir, p))
}

fn extract_now(archives: &[PathBuf], dir: &Path, p: &Progress) -> Result<(), String> {
    p.total_files.store(archives.len() as u64, Relaxed);
    for a in archives {
        let stem = a.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        // the folder is made here, with create_dir (a name that got taken meanwhile moves on to "name (2)"), so a cancel below removes a folder this job made
        let out = create_free_dir(&dir.join(&stem)).map_err(|e| format!("{}: {e}", a.display()))?;
        let r = extract_with(a, &out, p);
        if r.is_err() && p.cancelled() {
            let _ = fs::remove_dir_all(&out);
            return Ok(());
        }
        r.map_err(|e| format!("{}: {e}", a.display()))?;
        p.files.fetch_add(1, Relaxed);
    }
    Ok(())
}

/// Takes the given things out of an archive that is browsed like a folder into a new folder `want` ("name (2)" if taken), as a job:
/// its end, with any error, reaches the window like any other job's.
pub fn extract_selected(h: isize, archive: PathBuf, names: Vec<String>, want: PathBuf) -> bool {
    let what = tf!("Распаковка {}", "Extracting {}", ja: "{} を展開中", pt: "Extraindo {}", zh: "正在解压 {}", archive.file_name().unwrap_or_default().to_string_lossy());
    spawn(h, what, move |_| extract_selected_now(&archive, &names, &want))
}

fn extract_selected_now(archive: &Path, names: &[String], want: &Path) -> Result<(), String> {
    let out = create_free_dir(want).map_err(|e| format!("{}: {e}", want.display()))?;
    crate::zipx::extract_some(archive, names, &out).map_err(|e| {
        // an empty folder is of no use to anybody; one with something in it is the partial result, and the message says where it is
        let kept = if fs::remove_dir(&out).is_ok() { String::new() } else { format!("\nWhat was unpacked before the error is in {}", out.display()) };
        format!("{}: {e}{kept}", archive.display())
    })
}

/// Entry names that would land outside `out` are refused (zip-slip).
#[cfg(test)]
fn extract_one(archive: &Path, out: &Path) -> Result<(), String> {
    extract_with(archive, out, &Progress::new(String::new()))
}

fn extract_with(archive: &Path, out: &Path, p: &Progress) -> Result<(), String> {
    let is7z = archive.extension().is_some_and(|e| e.eq_ignore_ascii_case("7z"));
    if is7z {
        return sevenz_rust2::decompress_file(archive, out).map_err(|e| e.to_string());
    }
    crate::zipx::extract(archive, out, |t| _ = p.total_bytes.fetch_add(t, Relaxed), |n| { p.bytes.fetch_add(n, Relaxed); !p.cancelled() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rx-jobs-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn tree(root: &Path) {
        fs::create_dir_all(root.join("src/a/b")).unwrap();
        fs::write(root.join("src/one.txt"), "hello").unwrap();
        fs::write(root.join("src/a/two.bin"), vec![7u8; 300_000]).unwrap();
        fs::write(root.join("src/a/b/empty"), "").unwrap();
    }

    #[test]
    fn free_names() {
        let d = tmp("names");
        fs::write(d.join("x.txt"), "").unwrap();
        fs::create_dir(d.join("dir.v2")).unwrap();
        assert_eq!(free_name(&d, "x.txt", false), d.join("x (2).txt"));
        assert_eq!(free_name(&d, "y.txt", false), d.join("y.txt"));
        assert_eq!(free_name(&d, "dir.v2", true), d.join("dir.v2 (2)"));
        assert_eq!(free_name(&d, ".gitignore", false), d.join(".gitignore"));
        // a name Windows refuses (every stat fails with something other than "not found") ends after a bounded search, not never
        let t = std::time::Instant::now();
        let bad = free_name(&d, "a<b.txt", false);
        assert!(bad.starts_with(&d) && t.elapsed().as_secs() < 20, "{bad:?}");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_taken_name_is_a_clash() {
        let (src, dst) = (tmp("clash-src"), tmp("clash-dst"));
        fs::write(src.join("a.txt"), "src").unwrap();
        fs::write(src.join("b.txt"), "b").unwrap();
        fs::create_dir(src.join("sub")).unwrap();
        assert!(!clashes(&[src.join("a.txt"), src.join("b.txt"), src.join("sub")], &dst), "an empty destination");
        fs::write(dst.join("A.TXT"), "dst").unwrap(); // names are compared the way NTFS does: case aside
        assert!(clashes(&[src.join("b.txt"), src.join("a.txt")], &dst));
        assert!(!clashes(&[src.join("b.txt")], &dst));
        fs::create_dir(dst.join("sub")).unwrap();
        assert!(clashes(&[src.join("sub")], &dst), "a folder of the same name");
        assert!(clashes(&[src.join("b.txt")], &src), "a paste into the folder it came from");
        let _ = (fs::remove_dir_all(&src), fs::remove_dir_all(&dst));
    }

    #[test]
    fn duplicate_names_are_reserved_before_any_copy() {
        let d=tmp("reserved-roots");
        for sub in ["a","b","dst"] {fs::create_dir(d.join(sub)).unwrap();}
        fs::write(d.join("a/x.txt"),b"first").unwrap();
        fs::write(d.join("b/X.txt"),b"second").unwrap();
        let from=vec![d.join("a/x.txt"),d.join("b/X.txt")];
        let dst=d.join("dst");
        assert_eq!(nonconflicting(&from,&dst),vec![from[0].clone()]);
        assert!(plan_roots(&from,&dst,false).is_err());
        let roots=plan_roots(&from,&dst,true).unwrap();
        assert_eq!(roots[0].1,PathBuf::from("x.txt"));
        assert_eq!(roots[1].1,PathBuf::from("X (2).txt"));
        copy_with_policy(&from,&dst,false,&Progress::new(String::new()),true,true).unwrap();
        assert_eq!(fs::read(dst.join("x.txt")).unwrap(),b"first");
        assert_eq!(fs::read(dst.join("X (2).txt")).unwrap(),b"second");
        assert!(plan_roots(&from,&dst,false).is_err(), "late arrivals are not replaced");
        let _=fs::remove_dir_all(&d);
    }

    #[test]
    fn resolved_move_keeps_existing_file_and_moves_to_new_name() {
        let d=tmp("resolved-move");
        fs::create_dir(d.join("out")).unwrap();
        fs::write(d.join("x.txt"),b"source").unwrap();
        fs::write(d.join("out/x.txt"),b"existing").unwrap();
        let src=d.join("x.txt");let to=d.join("out");
        move_resolved(std::slice::from_ref(&src),&to,true,&Progress::new(String::new())).unwrap();
        assert!(!src.exists());
        assert_eq!(fs::read(to.join("x.txt")).unwrap(),b"existing");
        assert_eq!(fs::read(to.join("x (2).txt")).unwrap(),b"source");
        let _=fs::remove_dir_all(&d);
    }


    #[test]
    fn native_replace_preserves_original_and_source() {
        let d=tmp("native-replace");
        fs::create_dir(d.join("out")).unwrap();
        let src=d.join("x.txt");let dst=d.join("out/x.txt");
        fs::write(&src,b"new").unwrap();fs::write(&dst,b"old").unwrap();
        let plan=ReplacePlan::new(std::slice::from_ref(&src),&d.join("out"),false).unwrap();
        let backup=replace_files(&plan,&Progress::new("Copy".into())).unwrap();
        assert_eq!(fs::read(&src).unwrap(),b"new");
        assert_eq!(fs::read(&dst).unwrap(),b"new");
        assert_eq!(fs::read(backup.join("x.txt")).unwrap(),b"old");
        let _=fs::remove_dir_all(d);
    }

    #[test]
    fn replace_rejects_same_file_late_change_and_cancel() {
        let d=tmp("replace-guards");fs::create_dir(d.join("out")).unwrap();
        let src=d.join("x.txt");let dst=d.join("out/x.txt");
        fs::write(&src,b"new").unwrap();fs::write(&dst,b"old").unwrap();
        assert!(ReplacePlan::new(std::slice::from_ref(&src),&d,false).is_none());
        assert!(ReplacePlan::new(std::slice::from_ref(&src),&d,true).is_none());
        let plan=ReplacePlan::new(std::slice::from_ref(&src),&d.join("out"),false).unwrap();
        let p=Progress::new("Copy".into());p.request_cancel();
        assert!(replace_files(&plan,&p).is_err());assert_eq!(fs::read(&dst).unwrap(),b"old");
        fs::write(&dst,b"changed content").unwrap();
        assert!(replace_files(&plan,&Progress::new("Copy".into())).is_err());
        assert_eq!(fs::read(&dst).unwrap(),b"changed content");
        assert_eq!(fs::read(&src).unwrap(),b"new");
        let _=fs::remove_dir_all(d);
    }

    #[test]
    fn cut_replace_moves_original_objects_and_preserves_previous_files(){
        let d=tmp("cut-replace");
        let out=d.join("out");fs::create_dir(&out).unwrap();
        let from=[d.join("a.txt"),d.join("b.txt")];
        fs::write(&from[0],b"new a").unwrap();fs::write(&from[1],b"new b").unwrap();
        fs::write(out.join("a.txt"),b"old a").unwrap();
        let plan=ReplacePlan::new(&from,&out,true).unwrap();
        assert_eq!(plan.conflicts(),1);
        assert!(plan.moving);
        let p=Progress::new("Move".into());
        let previous=replace_files(&plan,&p).unwrap();
        assert!(from.iter().all(|path|destination_free(path)));
        for entry in &plan.entries{
            assert_eq!(replace_stamp(&entry.target).as_ref(),Some(&entry.source_stamp));
        }
        assert_eq!(fs::read(out.join("a.txt")).unwrap(),b"new a");
        assert_eq!(fs::read(out.join("b.txt")).unwrap(),b"new b");
        assert_eq!(fs::read(previous.join("a.txt")).unwrap(),b"old a");
        assert!(!previous.join("b.txt").exists());
        let note=fs::read_to_string(previous.parent().unwrap().join("Recovery plan.txt")).unwrap();
        assert!(note.contains("Planned locations")&&note.contains("direct rename"));
        assert_eq!(p.total_bytes.load(Relaxed),0);
        assert_eq!(p.bytes.load(Relaxed),0);
        assert_eq!(p.fraction(),Some(1.0));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn cut_replace_cancel_or_source_folder_change_preserves_files(){
        let d=tmp("cut-replace-cancel");
        let origin=d.join("origin");let out=d.join("out");
        fs::create_dir(&origin).unwrap();fs::create_dir(&out).unwrap();
        let from=[origin.join("a.txt")];
        fs::write(&from[0],b"source").unwrap();fs::write(out.join("a.txt"),b"old").unwrap();
        let plan=ReplacePlan::new(&from,&out,true).unwrap();
        let p=Progress::new("Move".into());p.request_cancel();
        assert!(replace_files(&plan,&p).is_err());
        assert_eq!(fs::read(&from[0]).unwrap(),b"source");
        assert_eq!(fs::read(out.join("a.txt")).unwrap(),b"old");
        fs::rename(&origin,d.join("original-folder")).unwrap();fs::create_dir(&origin).unwrap();
        fs::write(&from[0],b"replacement source").unwrap();
        assert!(replace_files(&plan,&Progress::new("Move".into())).is_err());
        assert_eq!(fs::read(&from[0]).unwrap(),b"replacement source");
        assert_eq!(fs::read(d.join("original-folder/a.txt")).unwrap(),b"source");
        assert_eq!(fs::read(out.join("a.txt")).unwrap(),b"old");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn cut_replace_rolls_back_without_touching_late_destination(){
        let d=tmp("cut-replace-rollback");
        let out=d.join("out");fs::create_dir(&out).unwrap();
        let from=[d.join("a.txt"),d.join("b.txt")];
        fs::write(&from[0],b"source a").unwrap();fs::write(&from[1],b"source b").unwrap();
        fs::write(out.join("a.txt"),b"old a").unwrap();
        let plan=ReplacePlan::new(&from,&out,true).unwrap();
        let mut batch=stage_replacement(&plan,&Progress::new("Move".into())).unwrap();
        assert_eq!(fs::read(&from[0]).unwrap(),b"source a");
        install_staged(&plan,&mut batch,0).unwrap();
        fs::write(out.join("b.txt"),b"late").unwrap();
        assert!(install_staged(&plan,&mut batch,1).is_err());
        assert_eq!(rollback_staged(&plan,&mut batch),0);
        assert_eq!(fs::read(&from[0]).unwrap(),b"source a");
        assert_eq!(fs::read(&from[1]).unwrap(),b"source b");
        assert_eq!(fs::read(out.join("a.txt")).unwrap(),b"old a");
        assert_eq!(fs::read(out.join("b.txt")).unwrap(),b"late");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn cut_replace_rollback_never_overwrites_recreated_source(){
        let d=tmp("cut-replace-recreated");
        let out=d.join("out");fs::create_dir(&out).unwrap();
        let from=[d.join("a.txt")];
        fs::write(&from[0],b"source").unwrap();fs::write(out.join("a.txt"),b"old").unwrap();
        let plan=ReplacePlan::new(&from,&out,true).unwrap();
        let mut batch=stage_replacement(&plan,&Progress::new("Move".into())).unwrap();
        install_staged(&plan,&mut batch,0).unwrap();
        fs::write(&from[0],b"competing source").unwrap();
        assert_eq!(rollback_staged(&plan,&mut batch),1);
        assert_eq!(fs::read(&from[0]).unwrap(),b"competing source");
        assert_eq!(fs::read(out.join("a.txt")).unwrap(),b"source");
        assert_eq!(fs::read(batch.previous_dir.join("a.txt")).unwrap(),b"old");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn cut_replace_source_lock_restores_previous_destination(){
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
        let d=tmp("cut-replace-lock");
        let out=d.join("out");fs::create_dir(&out).unwrap();
        let from=[d.join("a.txt")];
        fs::write(&from[0],b"source").unwrap();fs::write(out.join("a.txt"),b"old").unwrap();
        let plan=ReplacePlan::new(&from,&out,true).unwrap();
        let lock=fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(&from[0]).unwrap();
        assert!(replace_files(&plan,&Progress::new("Move".into())).is_err());
        assert_eq!(fs::read(&from[0]).unwrap(),b"source");
        assert_eq!(fs::read(out.join("a.txt")).unwrap(),b"old");
        drop(lock);
        fs::remove_dir_all(d).unwrap();
    }

    // Run the actual staging, install, quarantine and recovery protocol
    // on a single Windows test volume. The production constructor separately
    // requires distinct actual volume serials and one shared source parent.
    fn cross_protocol_fixture(from:&[PathBuf],to:&Path)->CrossVolumePlan{
        let mut copy=ReplacePlan::new(from,to,false).unwrap();
        let source_parent=from[0].parent().unwrap().to_owned();
        let source_id=queue_dir(&source_parent).unwrap();
        for e in &mut copy.entries{e.source_parent=Some(queue_dir(e.source.parent().unwrap()).unwrap());}
        CrossVolumePlan{copy,source_parent,source_id}
    }

    // Exercise the folder protocol using one real test volume, while the
    // production constructor refuses a move unless volume serials differ.
    fn cross_folder_protocol_fixture(source:&Path,to:&Path,p:&Progress)->CrossVolumePlan{
        let copy=ReplacePlan::for_merge_operation(source,to,false,p).unwrap();
        let source_parent=source.parent().unwrap().to_owned();
        let source_id=queue_dir(&source_parent).unwrap();
        CrossVolumePlan{copy,source_parent,source_id}
    }

    #[test]
    fn large_folder_merge_copies_over_a_thousand_files_with_nested_conflicts(){
        let d=tmp("large-merge");
        let src=d.join("src/Tree");let out=d.join("out");let dst=out.join("Tree");
        fs::create_dir_all(&dst).unwrap();
        // 1,024 files in 128 directories, including 64 existing folders.
        // Exercise real staged copy + installation above both former limits.
        for dir in 0..128{
            let name=format!("dir-{dir:03}");
            fs::create_dir_all(src.join(&name)).unwrap();
            if dir%2==0{
                fs::create_dir_all(dst.join(&name)).unwrap();
                fs::write(dst.join(&name).join("item-0"),b"previous").unwrap();
            }
            for file in 0..8{
                fs::write(src.join(&name).join(format!("item-{file}")),format!("{dir}:{file}")).unwrap();
            }
        }
        let p=Progress::new("Copy".into());
        let mut plan=ReplacePlan::for_merge_operation(&src,&out,false,&p).unwrap();
        assert_eq!(plan.entries.len(),1024);
        assert_eq!(plan.folder.as_ref().unwrap().source_dirs.len(),129);
        assert_eq!(plan.conflicts(),64);
        assert!(plan.select_merge(&vec![true;64]));
        let backup=replace_files(&plan,&p).unwrap();
        assert_eq!(p.files.load(Relaxed),1024);
        for (i,e) in plan.entries.iter().enumerate(){
            assert_eq!(fs::read(&e.source).unwrap(),fs::read(&e.target).unwrap());
            if e.target_stamp.is_some(){assert_eq!(fs::read(backup.join(format!("{:04}.file",i+1))).unwrap(),b"previous");}
        }
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn large_cross_folder_protocol_moves_more_than_old_limit(){
        let d=tmp("large-cross-merge");
        let src=d.join("src/Tree");let out=d.join("out");let dst=out.join("Tree");
        fs::create_dir_all(&dst).unwrap();
        for i in 0..160{
            fs::create_dir_all(src.join(format!("sub-{}",i%10))).unwrap();
            fs::write(src.join(format!("sub-{}",i%10)).join(format!("item-{i}")),format!("data {i}")).unwrap();
        }
        fs::create_dir_all(dst.join("sub-0")).unwrap();
        fs::write(dst.join("sub-0/item-0"),b"previous").unwrap();
        let p=Progress::new("Move".into());
        let mut plan=cross_folder_protocol_fixture(&src,&out,&p);
        assert_eq!(plan.copy.entries.len(),160);
        assert!(plan.copy.select_merge(&[true]));
        let (dest,source)=replace_cross_volume(&plan,&p).unwrap();
        assert!(destination_free(&src));
        assert_eq!(p.files.load(Relaxed),160);
        for (i,e) in plan.copy.entries.iter().enumerate(){
            let slot=format!("{:04}.file",i+1);
            assert_eq!(replace_stamp(&source.join(&slot)).as_ref(),Some(&e.source_stamp));
            assert_eq!(fs::read(source.join(&slot)).unwrap(),fs::read(&e.target).unwrap());
            if e.target_stamp.is_some(){assert_eq!(fs::read(dest.join("previous").join(slot)).unwrap(),b"previous");}
        }
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn indexed_destination_guard_rejects_changed_branch_without_harming_others(){
        let d=tmp("indexed-branch-guard");
        let src=d.join("src/Tree");let out=d.join("out");let dst=out.join("Tree");
        for root in [&src,&dst]{for name in ["a","b"]{fs::create_dir_all(root.join(name)).unwrap();}}
        for name in ["a","b"]{
            fs::write(src.join(name).join("x"),b"new").unwrap();
            fs::write(dst.join(name).join("x"),b"old").unwrap();
        }
        let p=Progress::new("Copy".into());
        let plan=ReplacePlan::for_merge_operation(&src,&out,false,&p).unwrap();
        let mut batch=stage_replacement(&plan,&p).unwrap();
        let a=plan.entries.iter().position(|e|e.target==dst.join("a/x")).unwrap();
        let b=plan.entries.iter().position(|e|e.target==dst.join("b/x")).unwrap();
        fs::rename(dst.join("b"),dst.join("renamed-b")).unwrap();
        fs::create_dir(dst.join("b")).unwrap();
        fs::write(dst.join("b/x"),b"late arrival").unwrap();
        assert!(batch.entry_branch_unchanged(&plan,&plan.entries[a],false));
        assert!(!batch.entry_branch_unchanged(&plan,&plan.entries[b],false));
        assert!(!batch.directories_unchanged(&plan));
        install_staged(&plan,&mut batch,a).unwrap();
        assert!(install_staged(&plan,&mut batch,b).is_err());
        assert!(!installed_batch_unchanged(&plan,&batch));
        assert_eq!(rollback_staged(&plan,&mut batch),0);
        assert_eq!(fs::read(dst.join("a/x")).unwrap(),b"old");
        assert_eq!(fs::read(dst.join("renamed-b/x")).unwrap(),b"old");
        assert_eq!(fs::read(dst.join("b/x")).unwrap(),b"late arrival");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn indexed_source_guard_checks_ancestors_even_if_direct_parent_survives(){
        let d=tmp("indexed-source-ancestor");
        let src=d.join("src/Tree");let out=d.join("out");let dst=out.join("Tree");
        fs::create_dir_all(src.join("a/sub")).unwrap();fs::create_dir_all(dst.join("a/sub")).unwrap();
        fs::write(src.join("a/sub/x"),b"new").unwrap();fs::write(dst.join("a/sub/x"),b"old").unwrap();
        let p=Progress::new("Copy".into());
        let plan=ReplacePlan::for_merge_operation(&src,&out,false,&p).unwrap();
        let mut batch=stage_replacement(&plan,&p).unwrap();
        fs::rename(src.join("a"),src.join("old-a")).unwrap();
        fs::create_dir(src.join("a")).unwrap();
        fs::rename(src.join("old-a/sub"),src.join("a/sub")).unwrap();
        assert!(plan.entries[0].source_parent_unchanged());
        assert!(!plan.source_branch_unchanged(&plan.entries[0]));
        assert!(install_staged(&plan,&mut batch,0).is_err());
        assert_eq!(fs::read(dst.join("a/sub/x")).unwrap(),b"old");
        assert_eq!(fs::read(src.join("a/sub/x")).unwrap(),b"new");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn final_linear_checkpoint_detects_previously_installed_file_modified(){
        let d=tmp("indexed-final-check");
        let src=d.join("src/Tree");let out=d.join("out");let dst=out.join("Tree");
        fs::create_dir_all(&src).unwrap();fs::create_dir_all(&dst).unwrap();
        for name in ["a","b"]{fs::write(src.join(name),b"new").unwrap();fs::write(dst.join(name),b"old").unwrap();}
        let p=Progress::new("Copy".into());
        let plan=ReplacePlan::for_merge_operation(&src,&out,false,&p).unwrap();
        let mut batch=stage_replacement(&plan,&p).unwrap();
        for i in 0..2{install_staged(&plan,&mut batch,i).unwrap();}
        assert!(installed_batch_unchanged(&plan,&batch));
        fs::write(dst.join("a"),b"late edit").unwrap();
        assert!(!installed_batch_unchanged(&plan,&batch));
        assert_eq!(rollback_staged(&plan,&mut batch),1);
        assert_eq!(fs::read(dst.join("a")).unwrap(),b"late edit");
        assert_eq!(fs::read(dst.join("b")).unwrap(),b"old");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn cross_folder_merge_preserves_nested_originals_and_old_destinations(){
        let d=tmp("cross-folder-full");
        let src=d.join("src/Tree");let out=d.join("out");let dst=out.join("Tree");
        for root in [&src,&dst]{for name in ["a","b"]{fs::create_dir_all(root.join(name)).unwrap();}}
        fs::create_dir_all(src.join("empty")).unwrap();
        fs::write(src.join("a/x"),b"new a").unwrap();fs::write(dst.join("a/x"),b"old a").unwrap();
        fs::write(src.join("b/x"),b"new b").unwrap();fs::write(dst.join("b/x"),b"old b").unwrap();
        fs::write(src.join("unique"),b"unique").unwrap();fs::write(dst.join("unrelated"),b"keep").unwrap();
        let p=Progress::new("Move".into());
        assert!(CrossVolumePlan::for_folder(&src,&out,&p).is_none());
        let mut plan=cross_folder_protocol_fixture(&src,&out,&p);
        assert!(plan.copy.select_merge(&[true,true]));
        let (dest_recovery,source_recovery)=replace_cross_volume(&plan,&p).unwrap();
        assert!(destination_free(&src));assert!(dst.join("empty").is_dir());
        assert_eq!(fs::read(dst.join("unrelated")).unwrap(),b"keep");
        for (i,entry) in plan.copy.entries.iter().enumerate(){
            let slot=format!("{:04}.file",i+1);
            let original=source_recovery.join(&slot);
            assert_eq!(replace_stamp(&original).as_ref(),Some(&entry.source_stamp));
            assert_eq!(fs::read(&original).unwrap(),fs::read(&entry.target).unwrap());
            if entry.target_stamp.is_some(){
                assert_eq!(replace_stamp(&dest_recovery.join("previous").join(&slot)).as_ref(),entry.target_stamp.as_ref());
            }
        }
        assert_eq!(fs::read(dst.join("a/x")).unwrap(),b"new a");
        assert_eq!(fs::read(dst.join("b/x")).unwrap(),b"new b");
        assert_eq!(p.files.load(Relaxed),3);
        let map=fs::read(dest_recovery.join("Cross-volume move plan.txt")).unwrap();
        assert_eq!(map,fs::read(source_recovery.join("Cross-volume move plan.txt")).unwrap());
        assert!(String::from_utf8(map).unwrap().contains("Original source directory:"));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn cross_folder_merge_keeps_skipped_file_in_source_and_reports_partial(){
        let d=tmp("cross-folder-skip");
        let src=d.join("src/Tree");let out=d.join("out");let dst=out.join("Tree");
        for root in [&src,&dst]{for name in ["a","b"]{fs::create_dir_all(root.join(name)).unwrap();}}
        fs::create_dir_all(src.join("empty")).unwrap();
        fs::write(src.join("a/x"),b"new a").unwrap();fs::write(dst.join("a/x"),b"old a").unwrap();
        fs::write(src.join("b/x"),b"new b").unwrap();fs::write(dst.join("b/x"),b"old b").unwrap();
        let p=Progress::new("Move".into());
        let mut plan=cross_folder_protocol_fixture(&src,&out,&p);
        let choices:Vec<_>=plan.copy.merge_conflicts().iter().map(|c|Path::new(&c.relative)==Path::new("a/x")).collect();
        assert_eq!(choices.iter().filter(|&&v|v).count(),1);
        assert!(plan.copy.select_merge(&choices));
        let err=replace_cross_volume(&plan,&p).unwrap_err();
        assert!(err.contains("1 skipped by choice"),"{err}");
        assert_eq!(fs::read(src.join("b/x")).unwrap(),b"new b");
        assert_eq!(fs::read(dst.join("b/x")).unwrap(),b"old b");
        assert_eq!(fs::read(dst.join("a/x")).unwrap(),b"new a");
        assert!(destination_free(&src.join("a")));assert!(destination_free(&src.join("empty")));
        assert!(dst.join("empty").is_dir()&&src.is_dir());
        let source_backup=src.parent().unwrap().join("WinRust cross-volume source backup");
        assert_eq!(fs::read(source_backup.join("0001.file")).unwrap(),b"new a");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn cross_folder_merge_moves_empty_trees_without_changing_existing_directory(){
        let d=tmp("cross-folder-empty");
        let src=d.join("src/Tree");let out=d.join("out");let dst=out.join("Tree");
        fs::create_dir_all(src.join("existing")).unwrap();fs::create_dir_all(src.join("new/nested")).unwrap();
        fs::create_dir_all(dst.join("existing")).unwrap();
        let id=queue_dir(&dst.join("existing")).unwrap();
        let p=Progress::new("Move".into());
        let mut plan=cross_folder_protocol_fixture(&src,&out,&p);
        assert!(plan.copy.entries.is_empty());assert!(plan.copy.select_merge(&[]));
        replace_cross_volume(&plan,&p).unwrap();
        assert!(destination_free(&src));assert!(dst.join("new/nested").is_dir());
        assert_eq!(queue_dir(&dst.join("existing")).as_ref(),Some(&id));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn cross_folder_merge_rollback_only_removes_empty_new_destination_directories(){
        let d=tmp("cross-folder-rollback");
        let src=d.join("src/Tree");let out=d.join("out");let dst=out.join("Tree");
        fs::create_dir_all(src.join("empty")).unwrap();fs::create_dir_all(src.join("new")).unwrap();
        fs::create_dir_all(&dst).unwrap();
        fs::write(src.join("x"),b"new").unwrap();fs::write(dst.join("x"),b"old").unwrap();
        fs::write(src.join("new/y"),b"incoming").unwrap();
        let p=Progress::new("Move".into());
        let plan=cross_folder_protocol_fixture(&src,&out,&p);
        let mut batch=stage_replacement(&plan.copy,&p).unwrap();
        let mut recovery=reserve_source_recovery(&plan).unwrap();
        write_cross_recovery_map(&plan,&batch,&recovery).unwrap();
        create_merge_dirs(&plan.copy,&mut batch).unwrap();
        let x=plan.copy.entries.iter().position(|e|e.target==dst.join("x")).unwrap();
        let y=plan.copy.entries.iter().position(|e|e.target==dst.join("new/y")).unwrap();
        install_staged(&plan.copy,&mut batch,x).unwrap();
        fs::write(dst.join("new/y"),b"late").unwrap();
        let err=install_staged(&plan.copy,&mut batch,y).unwrap_err();
        let message=cross_move_failure(&plan,&mut batch,&mut recovery,&err);
        assert!(message.contains("1 destination item(s) require review"),"{message}");
        assert_eq!(fs::read(dst.join("x")).unwrap(),b"old");
        assert_eq!(fs::read(src.join("x")).unwrap(),b"new");
        assert_eq!(fs::read(dst.join("new/y")).unwrap(),b"late");
        assert_eq!(fs::read(src.join("new/y")).unwrap(),b"incoming");
        assert!(destination_free(&dst.join("empty"))&&src.join("empty").is_dir());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn cross_folder_merge_late_source_stops_empty_directory_cleanup(){
        let d=tmp("cross-folder-late");
        let src=d.join("src/Tree");let out=d.join("out");let dst=out.join("Tree");
        fs::create_dir_all(src.join("empty")).unwrap();fs::create_dir_all(&dst).unwrap();
        fs::write(src.join("x"),b"new").unwrap();fs::write(dst.join("x"),b"old").unwrap();
        let p=Progress::new("Move".into());
        let plan=cross_folder_protocol_fixture(&src,&out,&p);
        let mut batch=stage_replacement(&plan.copy,&p).unwrap();
        let mut recovery=reserve_source_recovery(&plan).unwrap();
        create_merge_dirs(&plan.copy,&mut batch).unwrap();
        install_staged(&plan.copy,&mut batch,0).unwrap();
        quarantine_cross_source(&plan,&batch,&mut recovery,0).unwrap();
        fs::write(src.join("arrival"),b"late").unwrap();
        assert!(finish_cross_folder(&plan,&batch,&recovery).is_err());
        assert!(src.join("empty").is_dir());
        assert_eq!(fs::read(src.join("arrival")).unwrap(),b"late");
        assert_eq!(fs::read(&recovery.slots[0]).unwrap(),b"new");
        let message=cross_move_failure(&plan,&mut batch,&mut recovery,"late arrival");
        assert!(message.contains("Completed changes rolled back"));
        assert_eq!(fs::read(src.join("x")).unwrap(),b"new");
        assert_eq!(fs::read(dst.join("x")).unwrap(),b"old");
        assert_eq!(fs::read(src.join("arrival")).unwrap(),b"late");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn cross_folder_merge_recreated_nested_source_retains_installed_copies(){
        let d=tmp("cross-folder-source-recreated");
        let src=d.join("src/Tree");let out=d.join("out");let dst=out.join("Tree");
        fs::create_dir_all(src.join("sub")).unwrap();fs::create_dir_all(dst.join("sub")).unwrap();
        fs::write(src.join("sub/x"),b"new").unwrap();fs::write(dst.join("sub/x"),b"old").unwrap();
        let p=Progress::new("Move".into());
        let plan=cross_folder_protocol_fixture(&src,&out,&p);
        let mut batch=stage_replacement(&plan.copy,&p).unwrap();
        let mut recovery=reserve_source_recovery(&plan).unwrap();
        create_merge_dirs(&plan.copy,&mut batch).unwrap();
        install_staged(&plan.copy,&mut batch,0).unwrap();
        quarantine_cross_source(&plan,&batch,&mut recovery,0).unwrap();
        fs::write(src.join("sub/x"),b"arrival").unwrap();
        let message=cross_move_failure(&plan,&mut batch,&mut recovery,"source recreated");
        assert!(message.contains("installed destination copies kept"),"{message}");
        assert_eq!(fs::read(src.join("sub/x")).unwrap(),b"arrival");
        assert_eq!(fs::read(dst.join("sub/x")).unwrap(),b"new");
        assert_eq!(fs::read(&recovery.slots[0]).unwrap(),b"new");
        assert_eq!(fs::read(&batch.entries[0].previous).unwrap(),b"old");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn cross_folder_merge_cancel_before_copy_leaves_both_trees_untouched(){
        let d=tmp("cross-folder-cancel");
        let src=d.join("src/Tree");let out=d.join("out");let dst=out.join("Tree");
        fs::create_dir_all(src.join("empty")).unwrap();fs::create_dir_all(&dst).unwrap();
        fs::write(src.join("x"),b"new").unwrap();fs::write(dst.join("x"),b"old").unwrap();
        let p=Progress::new("Move".into());
        let plan=cross_folder_protocol_fixture(&src,&out,&p);
        p.cancel.store(true,Relaxed);
        assert!(replace_cross_volume(&plan,&p).is_err());
        assert_eq!(fs::read(src.join("x")).unwrap(),b"new");
        assert_eq!(fs::read(dst.join("x")).unwrap(),b"old");
        assert!(src.join("empty").is_dir()&&destination_free(&dst.join("empty")));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn cross_volume_move_protocol_preserves_originals_and_previous_destination(){
        let d=tmp("cross-full");
        let src=d.join("src");let dst=d.join("dst");
        fs::create_dir_all(&src).unwrap();fs::create_dir_all(&dst).unwrap();
        let from=vec![src.join("a"),src.join("b")];
        fs::write(&from[0],b"new a").unwrap();fs::write(&from[1],b"new b").unwrap();
        fs::write(dst.join("a"),b"old a").unwrap();fs::write(dst.join("unrelated"),b"keep").unwrap();
        assert!(CrossVolumePlan::new(&from,&dst).is_none(),"same volume must use direct rename");
        let plan=cross_protocol_fixture(&from,&dst);
        let p=Progress::new("Move".into());
        let (destination,source)=replace_cross_volume(&plan,&p).unwrap();
        for (i,entry) in plan.copy.entries.iter().enumerate(){
            assert!(destination_free(&entry.source));
            let slot=source.join(format!("{:04}.file",i+1));
            assert_eq!(replace_stamp(&slot).as_ref(),Some(&entry.source_stamp));
            assert_eq!(fs::read(&slot).unwrap(),fs::read(&entry.target).unwrap());
        }
        assert_eq!(fs::read(destination.join("previous/a")).unwrap(),b"old a");
        assert_eq!(fs::read(dst.join("unrelated")).unwrap(),b"keep");
        assert_eq!(p.total_files.load(Relaxed),2);assert_eq!(p.files.load(Relaxed),2);
        assert_eq!(p.total_bytes.load(Relaxed),10);assert_eq!(p.bytes.load(Relaxed),10);
        let map=fs::read(destination.join("Cross-volume move plan.txt")).unwrap();
        assert_eq!(map,fs::read(source.join("Cross-volume move plan.txt")).unwrap());
        assert!(String::from_utf8(map).unwrap().contains("Source volume space is not freed"));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn cross_volume_verification_detects_equal_length_corruption(){
        let d=tmp("cross-corrupt");
        let src=d.join("src");let dst=d.join("dst");
        fs::create_dir_all(&src).unwrap();fs::create_dir_all(&dst).unwrap();
        let from=vec![src.join("a")];
        fs::write(&from[0],b"good").unwrap();fs::write(dst.join("a"),b"old").unwrap();
        let plan=cross_protocol_fixture(&from,&dst);
        let p=Progress::new("Move".into());
        let mut batch=stage_replacement(&plan.copy,&p).unwrap();
        fs::write(&batch.entries[0].incoming,b"evil").unwrap();
        // Even if the recorded staging stamp agrees, bytes must agree.
        batch.entries[0].stamp=replace_stamp(&batch.entries[0].incoming).unwrap();
        assert!(verify_cross_copy(&plan.copy.entries[0],&batch.entries[0],&p).unwrap_err().contains("differs"));
        assert_eq!(fs::read(&from[0]).unwrap(),b"good");
        assert_eq!(fs::read(dst.join("a")).unwrap(),b"old");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn cross_volume_cancelled_verification_does_not_move_original(){
        let d=tmp("cross-cancel");
        let src=d.join("src");let dst=d.join("dst");
        fs::create_dir_all(&src).unwrap();fs::create_dir_all(&dst).unwrap();
        let from=vec![src.join("a")];
        fs::write(&from[0],b"new").unwrap();fs::write(dst.join("a"),b"old").unwrap();
        let plan=cross_protocol_fixture(&from,&dst);
        let p=Progress::new("Move".into());
        let batch=stage_replacement(&plan.copy,&p).unwrap();
        p.cancel.store(true,Relaxed);
        assert!(verify_cross_copy(&plan.copy.entries[0],&batch.entries[0],&p).is_err());
        assert!(replace_cross_volume(&plan,&p).is_err());
        assert_eq!(fs::read(&from[0]).unwrap(),b"new");
        assert_eq!(fs::read(dst.join("a")).unwrap(),b"old");
        assert_eq!(fs::read_dir(&src).unwrap().count(),1);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn cross_volume_late_recovery_slot_rolls_back_both_volumes(){
        let d=tmp("cross-rollback");
        let src=d.join("src");let dst=d.join("dst");
        fs::create_dir_all(&src).unwrap();fs::create_dir_all(&dst).unwrap();
        let from=vec![src.join("a"),src.join("b")];
        fs::write(&from[0],b"new a").unwrap();fs::write(&from[1],b"new b").unwrap();
        fs::write(dst.join("a"),b"old a").unwrap();
        let plan=cross_protocol_fixture(&from,&dst);
        let p=Progress::new("Move".into());
        let mut batch=stage_replacement(&plan.copy,&p).unwrap();
        let mut recovery=reserve_source_recovery(&plan).unwrap();
        write_cross_recovery_map(&plan,&batch,&recovery).unwrap();
        for i in 0..2{install_staged(&plan.copy,&mut batch,i).unwrap();}
        quarantine_cross_source(&plan,&batch,&mut recovery,0).unwrap();
        fs::write(&recovery.slots[1],b"arrival").unwrap();
        let e=quarantine_cross_source(&plan,&batch,&mut recovery,1).unwrap_err();
        let result=cross_move_failure(&plan,&mut batch,&mut recovery,&e);
        assert!(result.contains("Completed changes rolled back"));
        assert_eq!(replace_stamp(&from[0]).as_ref(),Some(&plan.copy.entries[0].source_stamp));
        assert_eq!(fs::read(&from[1]).unwrap(),b"new b");
        assert_eq!(fs::read(dst.join("a")).unwrap(),b"old a");
        assert!(destination_free(&dst.join("b")));
        assert_eq!(fs::read(&recovery.slots[1]).unwrap(),b"arrival");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn cross_volume_recreated_source_keeps_installed_copies_and_original_backup(){
        let d=tmp("cross-recreated-source");
        let src=d.join("src");let dst=d.join("dst");
        fs::create_dir_all(&src).unwrap();fs::create_dir_all(&dst).unwrap();
        let from=vec![src.join("a"),src.join("b")];
        fs::write(&from[0],b"new a").unwrap();fs::write(&from[1],b"new b").unwrap();
        fs::write(dst.join("a"),b"old a").unwrap();
        let plan=cross_protocol_fixture(&from,&dst);
        let p=Progress::new("Move".into());
        let mut batch=stage_replacement(&plan.copy,&p).unwrap();
        let mut recovery=reserve_source_recovery(&plan).unwrap();
        for i in 0..2{install_staged(&plan.copy,&mut batch,i).unwrap();}
        quarantine_cross_source(&plan,&batch,&mut recovery,0).unwrap();
        fs::write(&from[0],b"new arrival").unwrap();
        let message=cross_move_failure(&plan,&mut batch,&mut recovery,"late arrival");
        assert!(message.contains("installed destination copies kept"));
        assert_eq!(fs::read(&from[0]).unwrap(),b"new arrival");
        assert_eq!(fs::read(&recovery.slots[0]).unwrap(),b"new a");
        assert_eq!(fs::read(dst.join("a")).unwrap(),b"new a");
        assert_eq!(fs::read(dst.join("b")).unwrap(),b"new b");
        assert_eq!(fs::read(&batch.entries[0].previous).unwrap(),b"old a");
        assert_eq!(fs::read(&from[1]).unwrap(),b"new b");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn cross_volume_changed_destination_stops_source_quarantine(){
        let d=tmp("cross-destination-changed");
        let src=d.join("src");let dst=d.join("dst");
        fs::create_dir_all(&src).unwrap();fs::create_dir_all(&dst).unwrap();
        let from=vec![src.join("a")];
        fs::write(&from[0],b"new").unwrap();fs::write(dst.join("a"),b"old").unwrap();
        let plan=cross_protocol_fixture(&from,&dst);
        let p=Progress::new("Move".into());
        let mut batch=stage_replacement(&plan.copy,&p).unwrap();
        let mut recovery=reserve_source_recovery(&plan).unwrap();
        install_staged(&plan.copy,&mut batch,0).unwrap();
        fs::write(dst.join("a"),b"changed by another process").unwrap();
        assert!(quarantine_cross_source(&plan,&batch,&mut recovery,0).is_err());
        let result=cross_move_failure(&plan,&mut batch,&mut recovery,"late destination");
        assert!(result.contains("destination item(s) require review"));
        assert_eq!(fs::read(&from[0]).unwrap(),b"new");
        assert_eq!(fs::read(dst.join("a")).unwrap(),b"changed by another process");
        assert_eq!(fs::read(&batch.entries[0].previous).unwrap(),b"old");
        assert!(destination_free(&recovery.slots[0]));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn cross_volume_recovery_folder_is_reserved_without_overwriting(){
        let d=tmp("cross-reserve");
        let src=d.join("src");let dst=d.join("dst");
        fs::create_dir_all(&src).unwrap();fs::create_dir_all(&dst).unwrap();
        let from=vec![src.join("a")];
        fs::write(&from[0],b"new").unwrap();fs::write(dst.join("a"),b"old").unwrap();
        let existing=src.join("WinRust cross-volume source backup");
        fs::create_dir(&existing).unwrap();fs::write(existing.join("keep"),b"keep").unwrap();
        let plan=cross_protocol_fixture(&from,&dst);
        let recovery=reserve_source_recovery(&plan).unwrap();
        assert_eq!(recovery.folder,src.join("WinRust cross-volume source backup (2)"));
        assert_eq!(fs::read(existing.join("keep")).unwrap(),b"keep");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn folder_move_merge_preserves_file_identity_and_removes_empty_source_tree(){
        let d=tmp("move-merge-full");
        let src=d.join("src/Tree");let out=d.join("out");let dst=out.join("Tree");
        fs::create_dir_all(src.join("sub/empty")).unwrap();fs::create_dir_all(dst.join("sub")).unwrap();
        fs::write(src.join("sub/x"),b"new").unwrap();fs::write(dst.join("sub/x"),b"old").unwrap();
        fs::write(src.join("y"),b"unique").unwrap();fs::write(dst.join("unrelated"),b"keep").unwrap();
        let stamp=replace_stamp(&src.join("sub/x")).unwrap();
        let p=Progress::new("Move".into());
        let mut plan=ReplacePlan::for_merge_operation(&src,&out,true,&p).unwrap();
        assert!(plan.select_merge(&[true]));
        let index=plan.entries.iter().position(|e|e.target==dst.join("sub/x")).unwrap();
        let backup=replace_files(&plan,&p).unwrap();
        assert!(destination_free(&src));
        assert!(dst.join("sub/empty").is_dir());
        assert_eq!(replace_stamp(&dst.join("sub/x")).as_ref(),Some(&stamp));
        assert_eq!(fs::read(dst.join("y")).unwrap(),b"unique");
        assert_eq!(fs::read(dst.join("unrelated")).unwrap(),b"keep");
        assert_eq!(fs::read(backup.join(format!("{:04}.file",index+1))).unwrap(),b"old");
        assert_eq!(p.files.load(Relaxed),2);
        assert_eq!(p.bytes.load(Relaxed),0);assert_eq!(p.total_bytes.load(Relaxed),0);
        let note=fs::read_to_string(backup.parent().unwrap().join("Recovery plan.txt")).unwrap();
        assert!(note.contains("Original source directory:"));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn folder_move_merge_keeps_skipped_sources_and_reports_partial(){
        let d=tmp("move-merge-skip");
        let src=d.join("src/Tree");let out=d.join("out");let dst=out.join("Tree");
        fs::create_dir_all(src.join("empty")).unwrap();fs::create_dir_all(&dst).unwrap();
        fs::write(src.join("skip"),b"incoming").unwrap();fs::write(dst.join("skip"),b"existing").unwrap();
        fs::write(src.join("new"),b"new").unwrap();
        let p=Progress::new("Move".into());
        let mut plan=ReplacePlan::for_merge_operation(&src,&out,true,&p).unwrap();
        assert!(plan.select_merge(&[false]));
        let err=replace_files(&plan,&p).unwrap_err();
        assert!(err.contains("1 skipped by choice"));
        assert_eq!(fs::read(src.join("skip")).unwrap(),b"incoming");
        assert_eq!(fs::read(dst.join("skip")).unwrap(),b"existing");
        assert!(destination_free(&src.join("new")));
        assert_eq!(fs::read(dst.join("new")).unwrap(),b"new");
        assert!(destination_free(&src.join("empty")));assert!(dst.join("empty").is_dir());
        assert!(src.is_dir());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn folder_move_merge_handles_empty_matching_trees(){
        let d=tmp("move-merge-empty");
        let src=d.join("src/Tree");let out=d.join("out");let dst=out.join("Tree");
        fs::create_dir_all(src.join("sub")).unwrap();fs::create_dir_all(dst.join("sub")).unwrap();
        let dest_id=queue_dir(&dst.join("sub")).unwrap();
        let p=Progress::new("Move".into());
        let mut plan=ReplacePlan::for_merge_operation(&src,&out,true,&p).unwrap();
        assert!(plan.entries.is_empty());assert!(plan.select_merge(&[]));
        replace_files(&plan,&p).unwrap();
        assert!(destination_free(&src));
        assert_eq!(queue_dir(&dst.join("sub")).as_ref(),Some(&dest_id));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn folder_move_merge_late_source_stops_cleanup(){
        let d=tmp("move-merge-arrival");
        let src=d.join("src/Tree");let out=d.join("out");let dst=out.join("Tree");
        fs::create_dir_all(src.join("empty")).unwrap();fs::create_dir_all(&dst).unwrap();
        fs::write(src.join("x"),b"new").unwrap();fs::write(dst.join("x"),b"old").unwrap();
        let p=Progress::new("Move".into());
        let plan=ReplacePlan::for_merge_operation(&src,&out,true,&p).unwrap();
        let mut batch=stage_replacement(&plan,&p).unwrap();
        create_merge_dirs(&plan,&mut batch).unwrap();
        install_staged(&plan,&mut batch,0).unwrap();
        fs::write(src.join("arrival"),b"unreviewed").unwrap();
        assert!(finish_folder_move(&plan,&batch).is_err());
        assert!(src.join("empty").is_dir());
        assert_eq!(fs::read(src.join("arrival")).unwrap(),b"unreviewed");
        assert_eq!(fs::read(dst.join("x")).unwrap(),b"new");
        assert_eq!(fs::read(&batch.entries[0].previous).unwrap(),b"old");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn folder_move_merge_changed_destination_stops_source_cleanup(){
        let d=tmp("move-merge-destination-changed");
        let src=d.join("src/Tree");let out=d.join("out");let dst=out.join("Tree");
        fs::create_dir_all(src.join("empty")).unwrap();fs::create_dir_all(&dst).unwrap();
        fs::write(src.join("x"),b"new").unwrap();fs::write(dst.join("x"),b"old").unwrap();
        let p=Progress::new("Move".into());
        let plan=ReplacePlan::for_merge_operation(&src,&out,true,&p).unwrap();
        let mut batch=stage_replacement(&plan,&p).unwrap();
        create_merge_dirs(&plan,&mut batch).unwrap();
        install_staged(&plan,&mut batch,0).unwrap();
        fs::write(dst.join("x"),b"changed by another application").unwrap();
        assert!(finish_folder_move(&plan,&batch).is_err());
        assert!(src.join("empty").is_dir());
        assert_eq!(fs::read(dst.join("x")).unwrap(),b"changed by another application");
        assert_eq!(fs::read(&batch.entries[0].previous).unwrap(),b"old");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn folder_move_merge_rolls_back_renames_without_removing_late_arrival(){
        let d=tmp("move-merge-rollback");
        let src=d.join("src/Tree");let out=d.join("out");let dst=out.join("Tree");
        for name in ["empty","new"]{fs::create_dir_all(src.join(name)).unwrap();}
        fs::create_dir_all(&dst).unwrap();
        fs::write(src.join("x"),b"new").unwrap();fs::write(dst.join("x"),b"old").unwrap();
        fs::write(src.join("new/y"),b"incoming").unwrap();
        let stamp=replace_stamp(&src.join("x")).unwrap();
        let p=Progress::new("Move".into());
        let plan=ReplacePlan::for_merge_operation(&src,&out,true,&p).unwrap();
        let mut batch=stage_replacement(&plan,&p).unwrap();
        create_merge_dirs(&plan,&mut batch).unwrap();
        let x=plan.entries.iter().position(|e|e.target==dst.join("x")).unwrap();
        let y=plan.entries.iter().position(|e|e.target==dst.join("new/y")).unwrap();
        install_staged(&plan,&mut batch,x).unwrap();
        fs::write(dst.join("new/y"),b"late").unwrap();
        assert!(install_staged(&plan,&mut batch,y).is_err());
        assert_eq!(rollback_staged(&plan,&mut batch),0);
        assert_eq!(rollback_created(&plan,&mut batch),1);
        assert_eq!(replace_stamp(&src.join("x")).as_ref(),Some(&stamp));
        assert_eq!(fs::read(dst.join("x")).unwrap(),b"old");
        assert_eq!(fs::read(src.join("new/y")).unwrap(),b"incoming");
        assert_eq!(fs::read(dst.join("new/y")).unwrap(),b"late");
        assert!(!dst.join("empty").exists());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn verified_directory_cleanup_refuses_replacement_and_nonempty_directory(){
        let d=tmp("move-merge-dir-guard");
        let original=d.join("original");let renamed=d.join("renamed");
        fs::create_dir(&original).unwrap();
        let id=queue_dir(&original).unwrap();
        fs::rename(&original,&renamed).unwrap();
        fs::create_dir(&original).unwrap();
        assert!(!remove_verified_empty_dir(&original,&id));
        assert!(original.is_dir()&&renamed.is_dir());
        let current=queue_dir(&original).unwrap();
        fs::write(original.join("keep"),b"keep").unwrap();
        assert!(!remove_verified_empty_dir(&original,&current));
        assert_eq!(fs::read(original.join("keep")).unwrap(),b"keep");
        fs::remove_file(original.join("keep")).unwrap();
        assert!(remove_verified_empty_dir(&original,&current));
        assert!(destination_free(&original));
        assert!(renamed.is_dir());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn folder_move_merge_cancel_before_rename_preserves_both_trees(){
        let d=tmp("move-merge-cancel");
        let src=d.join("src/Tree");let out=d.join("out");let dst=out.join("Tree");
        fs::create_dir_all(src.join("empty")).unwrap();fs::create_dir_all(&dst).unwrap();
        fs::write(src.join("x"),b"new").unwrap();fs::write(dst.join("x"),b"old").unwrap();
        let p=Progress::new("Move".into());
        let plan=ReplacePlan::for_merge_operation(&src,&out,true,&p).unwrap();
        p.cancel.store(true,Relaxed);
        assert!(replace_files(&plan,&p).is_err());
        assert_eq!(fs::read(src.join("x")).unwrap(),b"new");
        assert_eq!(fs::read(dst.join("x")).unwrap(),b"old");
        assert!(src.join("empty").is_dir()&&!dst.join("empty").exists());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn folder_merge_replaces_only_selected_and_keeps_nested_names_distinct(){
        let d=tmp("merge-select");
        let src=d.join("src/Tree");let out=d.join("out");let dst=out.join("Tree");
        for root in [&src,&dst]{for name in ["a","b"]{fs::create_dir_all(root.join(name)).unwrap();}}
        fs::create_dir_all(src.join("empty")).unwrap();
        fs::create_dir_all(src.join("newdir")).unwrap();
        fs::write(src.join("a/same.txt"),b"new a").unwrap();
        fs::write(src.join("b/same.txt"),b"new b").unwrap();
        fs::write(dst.join("a/same.txt"),b"old a").unwrap();
        fs::write(dst.join("b/same.txt"),b"old b").unwrap();
        fs::write(src.join("new.txt"),b"new root").unwrap();
        fs::write(src.join("newdir/leaf.txt"),b"new leaf").unwrap();
        fs::write(dst.join("unrelated"),b"other").unwrap();
        let p=Progress::new("Copy".into());
        let mut plan=ReplacePlan::for_merge(&src,&out,&p).unwrap();
        let conflicts=plan.merge_conflicts();
        assert_eq!(conflicts.len(),2);
        assert_eq!(plan.folder.as_ref().unwrap().create_dirs.len(),2);
        let choices:Vec<_>=conflicts.iter().map(|c|Path::new(&c.relative)==Path::new("a/same.txt")).collect();
        assert_eq!(choices.iter().filter(|&&x|x).count(),1);
        assert!(plan.select_merge(&choices));
        let index=plan.entries.iter().position(|e|e.target==dst.join("a/same.txt")).unwrap();
        let backup=replace_files(&plan,&p).unwrap();
        assert_eq!(p.files.load(Relaxed),3);
        assert_eq!(fs::read(backup.join(format!("{:04}.file",index+1))).unwrap(),b"old a");
        assert_eq!(fs::read(dst.join("a/same.txt")).unwrap(),b"new a");
        assert_eq!(fs::read(dst.join("b/same.txt")).unwrap(),b"old b");
        assert_eq!(fs::read(dst.join("new.txt")).unwrap(),b"new root");
        assert_eq!(fs::read(dst.join("newdir/leaf.txt")).unwrap(),b"new leaf");
        assert_eq!(fs::read(dst.join("unrelated")).unwrap(),b"other");
        assert!(dst.join("empty").is_dir());
        assert_eq!(fs::read(src.join("b/same.txt")).unwrap(),b"new b");
        let note=fs::read_to_string(backup.parent().unwrap().join("Recovery plan.txt")).unwrap();
        assert!(note.contains(&dst.join("a").join("same.txt").display().to_string()));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn folder_merge_backs_up_duplicate_leaf_names_separately(){
        let d=tmp("merge-dupe");
        let src=d.join("src/Tree");let out=d.join("out");let dst=out.join("Tree");
        for root in [&src,&dst]{for name in ["a","b"]{fs::create_dir_all(root.join(name)).unwrap();}}
        for name in ["a","b"]{
            fs::write(src.join(name).join("same"),format!("new {name}")).unwrap();
            fs::write(dst.join(name).join("same"),format!("old {name}")).unwrap();
        }
        let p=Progress::new("Copy".into());
        let mut plan=ReplacePlan::for_merge(&src,&out,&p).unwrap();
        assert!(plan.select_merge(&[true,true]));
        let backup=replace_files(&plan,&p).unwrap();
        for (i,entry) in plan.entries.iter().enumerate(){
            let name=entry.target.parent().unwrap().file_name().unwrap().to_string_lossy();
            assert_eq!(fs::read_to_string(backup.join(format!("{:04}.file",i+1))).unwrap(),format!("old {name}"));
            assert_eq!(fs::read_to_string(&entry.target).unwrap(),format!("new {name}"));
        }
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn folder_merge_refuses_type_collision_and_overlapping_roots(){
        let d=tmp("merge-reject");
        let src=d.join("src/Tree");let out=d.join("out");let dst=out.join("Tree");
        fs::create_dir_all(&src).unwrap();fs::create_dir_all(dst.join("x")).unwrap();
        fs::write(src.join("x"),b"file").unwrap();
        let p=Progress::new("Copy".into());
        assert!(ReplacePlan::for_merge(&src,&out,&p).is_none());
        assert!(ReplacePlan::for_merge(&src,src.parent().unwrap(),&p).is_none());
        assert!(dst.join("x").is_dir());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn folder_merge_refuses_late_source_and_destination_directory(){
        let d=tmp("merge-late");
        let src=d.join("src/Tree");let out=d.join("out");let dst=out.join("Tree");
        fs::create_dir_all(src.join("future")).unwrap();fs::create_dir_all(&dst).unwrap();
        fs::write(src.join("x"),b"new").unwrap();fs::write(dst.join("x"),b"old").unwrap();
        let p=Progress::new("Copy".into());
        let plan=ReplacePlan::for_merge(&src,&out,&p).unwrap();
        fs::write(src.join("late"),b"late source").unwrap();
        assert!(replace_files(&plan,&p).is_err());
        assert_eq!(fs::read(dst.join("x")).unwrap(),b"old");
        let plan=ReplacePlan::for_merge(&src,&out,&p).unwrap();
        fs::create_dir(dst.join("future")).unwrap();
        fs::write(dst.join("future/arrival"),b"late destination").unwrap();
        assert!(replace_files(&plan,&p).is_err());
        assert_eq!(fs::read(dst.join("future/arrival")).unwrap(),b"late destination");
        assert!(!dst.join("late").exists());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn folder_merge_rolls_back_files_and_only_empty_created_dirs(){
        let d=tmp("merge-rollback");
        let src=d.join("src/Tree");let out=d.join("out");let dst=out.join("Tree");
        for name in ["empty","new"]{fs::create_dir_all(src.join(name)).unwrap();}
        fs::create_dir_all(&dst).unwrap();
        fs::write(src.join("x"),b"new").unwrap();fs::write(dst.join("x"),b"old").unwrap();
        fs::write(src.join("new/y"),b"incoming").unwrap();
        let p=Progress::new("Copy".into());
        let plan=ReplacePlan::for_merge(&src,&out,&p).unwrap();
        let mut batch=stage_replacement(&plan,&p).unwrap();
        create_merge_dirs(&plan,&mut batch).unwrap();
        let x=plan.entries.iter().position(|e|e.target==dst.join("x")).unwrap();
        let y=plan.entries.iter().position(|e|e.target==dst.join("new/y")).unwrap();
        install_staged(&plan,&mut batch,x).unwrap();
        fs::write(dst.join("new/y"),b"late").unwrap();
        assert!(install_staged(&plan,&mut batch,y).is_err());
        assert_eq!(rollback_staged(&plan,&mut batch),0);
        assert_eq!(rollback_created(&plan,&mut batch),1);
        assert_eq!(fs::read(dst.join("x")).unwrap(),b"old");
        assert_eq!(fs::read(dst.join("new/y")).unwrap(),b"late");
        assert!(!dst.join("empty").exists());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn folder_merge_cancel_leaves_existing_and_source_untouched(){
        let d=tmp("merge-cancel");
        let src=d.join("src/Tree");let out=d.join("out");let dst=out.join("Tree");
        fs::create_dir_all(src.join("empty")).unwrap();fs::create_dir_all(&dst).unwrap();
        fs::write(src.join("x"),b"new").unwrap();fs::write(dst.join("x"),b"old").unwrap();
        let p=Progress::new("Copy".into());
        let plan=ReplacePlan::for_merge(&src,&out,&p).unwrap();
        p.cancel.store(true,Relaxed);
        assert!(replace_files(&plan,&p).is_err());
        assert_eq!(fs::read(dst.join("x")).unwrap(),b"old");
        assert_eq!(fs::read(src.join("x")).unwrap(),b"new");
        assert!(!dst.join("empty").exists());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn batch_replace_stages_all_conflicts_and_new_names(){
        let d=tmp("replace-batch");
        let out=d.join("out");fs::create_dir(&out).unwrap();
        let names=["one.txt","two.txt","three.txt"];
        let from:Vec<_>=names.iter().map(|n|d.join(n)).collect();
        for (i,path) in from.iter().enumerate(){fs::write(path,format!("new {i}")).unwrap();}
        fs::write(out.join(names[0]),b"old one").unwrap();
        fs::write(out.join(names[1]),b"old two").unwrap();
        let plan=ReplacePlan::new(&from,&out,false).unwrap();
        assert_eq!(plan.conflicts(),2);
        let progress=Progress::new("Copy".into());
        let previous=replace_files(&plan,&progress).unwrap();
        assert_eq!(progress.files.load(Relaxed),3);
        assert_eq!(fs::read(previous.join(names[0])).unwrap(),b"old one");
        assert_eq!(fs::read(previous.join(names[1])).unwrap(),b"old two");
        assert!(!previous.join(names[2]).exists());
        for (i,path) in from.iter().enumerate(){
            assert_eq!(fs::read_to_string(path).unwrap(),format!("new {i}"));
            assert_eq!(fs::read_to_string(out.join(names[i])).unwrap(),format!("new {i}"));
        }
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn batch_replacement_reserves_recovery_outside_all_planned_names(){
        let d=tmp("replace-batch-recovery");
        let out=d.join("out");fs::create_dir(&out).unwrap();
        let from=[d.join("a.txt"),d.join("WinRust replacement backup"),d.join("WinRust replacement backup (2)")];
        for path in &from{fs::write(path,b"new").unwrap();}
        fs::write(out.join("a.txt"),b"old").unwrap();
        let plan=ReplacePlan::new(&from,&out,false).unwrap();
        let previous=replace_files(&plan,&Progress::new("Copy".into())).unwrap();
        assert_eq!(previous.parent().unwrap(),out.join("WinRust replacement backup (3)"));
        assert_eq!(fs::read(out.join("WinRust replacement backup")).unwrap(),b"new");
        assert_eq!(fs::read(out.join("WinRust replacement backup (2)")).unwrap(),b"new");
        assert_eq!(fs::read(previous.join("a.txt")).unwrap(),b"old");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn batch_replace_refuses_duplicate_and_folder_names(){
        let d=tmp("replace-batch-reject");
        let a=d.join("a");let b=d.join("b");let out=d.join("out");
        for p in [&a,&b,&out]{fs::create_dir(p).unwrap();}
        fs::write(a.join("x.txt"),b"a").unwrap();fs::write(b.join("X.txt"),b"b").unwrap();
        fs::write(out.join("x.txt"),b"old").unwrap();
        assert!(ReplacePlan::new(&[a.join("x.txt"),b.join("X.txt")],&out,false).is_none());
        assert!(ReplacePlan::new(&[a.join("x.txt"),b],&out,false).is_none());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn batch_replace_rolls_back_completed_item_without_touching_late_arrival(){
        let d=tmp("replace-batch-rollback");
        let out=d.join("out");fs::create_dir(&out).unwrap();
        let from=[d.join("a.txt"),d.join("b.txt")];
        fs::write(&from[0],b"new a").unwrap();fs::write(&from[1],b"new b").unwrap();
        fs::write(out.join("a.txt"),b"old a").unwrap();
        let plan=ReplacePlan::new(&from,&out,false).unwrap();
        let p=Progress::new("Copy".into());
        let mut batch=stage_replacement(&plan,&p).unwrap();
        install_staged(&plan,&mut batch,0).unwrap();
        fs::write(out.join("b.txt"),b"late arrival").unwrap();
        assert!(install_staged(&plan,&mut batch,1).is_err());
        assert_eq!(rollback_staged(&plan,&mut batch),0);
        assert_eq!(fs::read(out.join("a.txt")).unwrap(),b"old a");
        assert_eq!(fs::read(out.join("b.txt")).unwrap(),b"late arrival");
        assert_eq!(fs::read(batch.incoming_dir.join("a.txt")).unwrap(),b"new a");
        assert_eq!(fs::read(batch.incoming_dir.join("b.txt")).unwrap(),b"new b");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn batch_rollback_preserves_externally_changed_installed_file_and_backup(){
        let d=tmp("replace-batch-external");
        let out=d.join("out");fs::create_dir(&out).unwrap();
        let source=d.join("a.txt");fs::write(&source,b"new").unwrap();
        fs::write(out.join("a.txt"),b"old").unwrap();
        let plan=ReplacePlan::new(&[source],&out,false).unwrap();
        let mut batch=stage_replacement(&plan,&Progress::new("Copy".into())).unwrap();
        install_staged(&plan,&mut batch,0).unwrap();
        fs::write(out.join("a.txt"),b"externally changed").unwrap();
        assert_eq!(rollback_staged(&plan,&mut batch),1);
        assert_eq!(fs::read(out.join("a.txt")).unwrap(),b"externally changed");
        assert_eq!(fs::read(batch.previous_dir.join("a.txt")).unwrap(),b"old");
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn copies_a_tree_and_moves_it() {
        let d = tmp("copy");
        tree(&d);
        fs::create_dir(d.join("dst")).unwrap();
        let p = Progress::new(String::new());
        copy_now(&[d.join("src")], &d.join("dst"), false, &p).unwrap();
        assert_eq!(fs::read_to_string(d.join("dst/src/one.txt")).unwrap(), "hello");
        assert_eq!(fs::read(d.join("dst/src/a/two.bin")).unwrap().len(), 300_000);
        assert!(d.join("dst/src/a/b/empty").is_file());
        assert_eq!((p.files.load(Relaxed), p.total_files.load(Relaxed)), (3, 3));
        assert_eq!(p.bytes.load(Relaxed), p.total_bytes.load(Relaxed));
        // again: the existing name gets " (2)", and as a move the source goes away
        copy_now(&[d.join("src")], &d.join("dst"), true, &Progress::new(String::new())).unwrap();
        assert!(d.join("dst/src (2)/a/two.bin").is_file() && !d.join("src").exists());
        assert!(!can_fast_copy(&[d.join("dst")], &d.join("dst/src")), "into itself");
        assert!(!can_fast_copy(&[d.join("dst")], &d.join("DST/SRC")), "case aliases are not safe copy destinations");
        let _ = fs::remove_dir_all(&d);
    }

    /// Review finding: a file of 256 MiB or more is copied with COPY_FILE_NO_BUFFERING, which older Windows refused for a size that is
    /// not a sector multiple. Measured on this machine (it writes 257 MB, so it is not run by default).
    #[test]
    #[ignore = "writes 257 MB"]
    fn a_big_file_of_an_odd_size_copies_unbuffered() {
        let d = tmp("bigodd");
        let size = BIG + 12_345; // not a multiple of any sector size
        let src = d.join("big.bin");
        let f = fs::File::create(&src).unwrap();
        f.set_len(size).unwrap();
        drop(f);
        let p = Progress::new(String::new());
        copy_file(&src, &d.join("copy.bin"), size, &p).unwrap();
        assert_eq!(fs::metadata(d.join("copy.bin")).unwrap().len(), size);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_copy_stops_on_cancel_leaves_no_half_file_and_a_move_deletes_nothing() {
        let d = tmp("cancel");
        tree(&d);
        fs::create_dir(d.join("dst")).unwrap();
        // cancelled before it starts: nothing is copied, nothing deleted, the answer is an error (so a cut stays on the clipboard)
        let p = Progress::new(String::new());
        p.cancel.store(true, Relaxed);
        let r = copy_now(&[d.join("src")], &d.join("dst"), true, &p);
        assert_eq!(r, Err("Отменено".to_string()), "tests run in Russian");
        assert!(d.join("src/one.txt").is_file() && d.join("src/a/two.bin").is_file(), "the source is whole");
        assert!(!d.join("dst/src/one.txt").exists());
        // cancelled inside a file (the callback of CopyFileExW says stop): an error and no half-written target
        let (src, dst) = (d.join("big.bin"), d.join("big-copy.bin"));
        fs::write(&src, vec![3u8; 8 << 20]).unwrap();
        assert!(copy_file(&src, &dst, 8 << 20, &p).is_err());
        assert!(!dst.exists(), "Windows deletes the half-written file");
        // not cancelled: the same call works
        assert!(copy_file(&src, &dst, 8 << 20, &Progress::new(String::new())).is_ok());
        let _ = fs::remove_dir_all(&d);
    }

    /// A tree whose paths pass MAX_PATH (260): std's own calls cope, CopyFileExW does not without the \\?\ form.
    #[test]
    fn copies_a_tree_deeper_than_max_path() {
        let d = tmp("long");
        let mut deep = d.join("src");
        for _ in 0..5 {
            deep.push("a-folder-name-that-is-rather-long-so-that-five-of-them-pass-the-limit");
        }
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join("file.txt"), "deep hello").unwrap();
        assert!(deep.join("file.txt").as_os_str().len() > 300, "the test needs a path past MAX_PATH");
        fs::create_dir(d.join("dst")).unwrap();
        let p = Progress::new(String::new());
        copy_now(&[d.join("src")], &d.join("dst"), true, &p).unwrap(); // a move across drives: copy, then delete the source
        let back = deep.strip_prefix(&d).unwrap().to_path_buf();
        assert_eq!(fs::read_to_string(d.join("dst").join(back).join("file.txt")).unwrap(), "deep hello");
        assert!(!d.join("src").exists(), "the source went away");
        assert_eq!((p.files.load(Relaxed), p.total_files.load(Relaxed)), (1, 1));
        let _ = fs::remove_dir_all(&d);
    }

    /// Review finding: the archive name chosen before the job ran may be taken by then; packing must not truncate that file, and a failed
    /// pack must not delete it. The same for the folder an unpack makes and a cancelled unpack removes.
    #[test]
    fn a_pack_and_an_unpack_leave_a_name_that_got_taken_alone() {
        let d = tmp("taken");
        tree(&d);
        fs::write(d.join("out.zip"), "theirs").unwrap();
        // a pack that fails (the source is gone): its own half-made archive is removed, theirs stays
        assert!(zip_now(&[d.join("missing")], &d.join("out.zip"), &Progress::new(String::new())).is_err());
        assert_eq!(fs::read_to_string(d.join("out.zip")).unwrap(), "theirs");
        assert!(!d.join("out (2).zip").exists(), "the failed pack's file is gone");
        // a pack that works goes to the next name
        zip_now(&[d.join("src")], &d.join("out.zip"), &Progress::new(String::new())).unwrap();
        assert_eq!(fs::read_to_string(d.join("out.zip")).unwrap(), "theirs");
        assert!(fs::metadata(d.join("out (2).zip")).unwrap().len() > 100);
        // a cancelled unpack removes the folder it made, not the folder that took its name meanwhile
        fs::copy(d.join("out (2).zip"), d.join("pack.zip")).unwrap();
        fs::create_dir_all(d.join("pack")).unwrap();
        fs::write(d.join("pack/keep.txt"), "theirs").unwrap();
        let p = Progress::new(String::new());
        p.cancel.store(true, Relaxed);
        extract_now(&[d.join("pack.zip")], &d, &p).unwrap(); // a cancel is not an error
        assert_eq!(fs::read_to_string(d.join("pack/keep.txt")).unwrap(), "theirs");
        assert!(!d.join("pack (2)").exists(), "the folder it made is gone");
        let _ = fs::remove_dir_all(&d);
    }

    /// Review finding: a move across drives deleted whole source folders, and with them files made there after the scan.
    #[test]
    fn a_move_deletes_only_what_it_scanned_and_copied() {
        let d = tmp("late");
        tree(&d);
        let mut entries = vec![];
        walk(&d.join("src"), PathBuf::from("src"), &mut entries).unwrap();
        fs::write(d.join("src/a/late.txt"), "made after the scan").unwrap();
        fs::write(d.join("src/one.txt"), "hello, and more than it was").unwrap(); // grew after the scan
        let stayed = remove_moved(&entries);
        assert_eq!(fs::read_to_string(d.join("src/a/late.txt")).unwrap(), "made after the scan");
        assert_eq!(fs::read_to_string(d.join("src/one.txt")).unwrap(), "hello, and more than it was");
        assert!(!d.join("src/a/two.bin").exists() && !d.join("src/a/b").exists(), "what was copied is gone, an emptied folder too");
        assert!(d.join("src/a").is_dir(), "a folder with something left in it stays");
        assert!(stayed.iter().any(|s| s.contains("one.txt")) && stayed.iter().any(|s| s.contains("src")), "it says what stayed: {stayed:?}");
        // nothing new: everything goes, as before
        let d2 = tmp("late2");
        tree(&d2);
        let mut e2 = vec![];
        walk(&d2.join("src"), PathBuf::from("src"), &mut e2).unwrap();
        assert!(remove_moved(&e2).is_empty() && !d2.join("src").exists());
        let _ = fs::remove_dir_all(&d);
        let _ = fs::remove_dir_all(&d2);
    }

    /// Review finding: unpacking a few things from a browsed archive ran on a bare thread and its error was dropped.
    #[test]
    fn unpacking_selected_items_reports_its_error_and_names_the_partial_folder() {
        let d = tmp("some");
        tree(&d);
        let z = d.join("t.zip");
        zip_now(&[d.join("src")], &z, &Progress::new(String::new())).unwrap();
        extract_selected_now(&z, &["src/one.txt".to_string()], &d.join("t")).unwrap();
        assert_eq!(fs::read_to_string(d.join("t/one.txt")).unwrap(), "hello");
        // a damaged archive: an error comes back, and the folder that was made is not left empty
        fs::write(d.join("bad.zip"), b"not an archive at all").unwrap();
        let e = extract_selected_now(&d.join("bad.zip"), &["x".to_string()], &d.join("bad")).unwrap_err();
        assert!(e.contains("bad.zip") && !d.join("bad").exists(), "{e}");
        // an entry that fails after something was unpacked: the error says where the partial result is
        let mut bytes = fs::read(&z).unwrap();
        let at = bytes.windows(4).rposition(|w| w == [0x50, 0x4b, 0x01, 0x02]).unwrap(); // the last central directory entry
        bytes[at + 16] ^= 0xff; // its checksum
        fs::write(d.join("half.zip"), &bytes).unwrap();
        let e = extract_selected_now(&d.join("half.zip"), &["src".to_string()], &d.join("half")).unwrap_err();
        assert!(d.join("half").is_dir() && e.contains("is in"), "{e}");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn zip_round_trip() {
        let d = tmp("zip");
        tree(&d);
        let z = d.join("out.zip");
        zip_now(&[d.join("src")], &z, &Progress::new(String::new())).unwrap();
        extract_one(&z, &d.join("back")).unwrap();
        assert_eq!(fs::read_to_string(d.join("back/src/one.txt")).unwrap(), "hello");
        assert_eq!(fs::read(d.join("back/src/a/two.bin")).unwrap(), vec![7u8; 300_000]);
        assert!(d.join("back/src/a/b/empty").is_file());
        assert!(extract_one(&d.join("src/one.txt"), &d.join("bad")).is_err(), "not an archive");
        let _ = fs::remove_dir_all(&d);
    }

    /// Our ZIP against an independent implementation, both ways, and against Windows' own tar.
    #[test]
    fn zip_agrees_with_other_implementations() {
        use std::io::{Read, Write};
        let d = tmp("xzip");
        tree(&d);
        let z = d.join("ours.zip");
        zip_now(&[d.join("src")], &z, &Progress::new(String::new())).unwrap();
        let mut a = zip::ZipArchive::new(fs::File::open(&z).unwrap()).unwrap();
        let mut two = vec![];
        a.by_name("src/a/two.bin").unwrap().read_to_end(&mut two).unwrap(); // the crate checks the CRC itself
        assert_eq!(two, vec![7u8; 300_000]);
        assert!(a.by_name("src/a/b/").is_ok() && a.by_name("src/one.txt").is_ok());
        let t = std::process::Command::new("tar").arg("-xf").arg(&z).arg("-C").arg(&d).current_dir(&d).status();
        if let Ok(t) = t {
            assert!(t.success(), "tar could not read our zip");
            assert_eq!(fs::read(d.join("src/a/two.bin")).unwrap().len(), 300_000);
        }
        // theirs, with deflate and with stored entries
        let theirs = d.join("theirs.zip");
        let mut w = zip::ZipWriter::new(fs::File::create(&theirs).unwrap());
        let (def, sto) = (zip::write::SimpleFileOptions::default(), zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored));
        w.start_file("a/x.txt", def).unwrap();
        w.write_all(&b"hello hello hello ".repeat(5000)).unwrap();
        w.start_file("raw.bin", sto).unwrap();
        w.write_all(&[1, 2, 3]).unwrap();
        w.add_directory("empty/", def).unwrap();
        w.finish().unwrap();
        extract_one(&theirs, &d.join("theirs")).unwrap();
        assert_eq!(fs::read(d.join("theirs/a/x.txt")).unwrap().len(), 90_000);
        assert_eq!(fs::read(d.join("theirs/raw.bin")).unwrap(), [1, 2, 3]);
        assert!(d.join("theirs/empty").is_dir());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn unpacks_7z() {
        let d = tmp("7z");
        tree(&d);
        let a = d.join("t.7z");
        sevenz_rust2::compress_to_path(d.join("src"), &a).unwrap();
        extract_one(&a, &d.join("back")).unwrap();
        let found: Vec<PathBuf> = {
            let mut v = vec![];
            walk(&d.join("back"), PathBuf::new(), &mut v).unwrap();
            v.into_iter().filter(|e| e.2.is_some()).map(|e| e.1).collect()
        };
        assert_eq!(found.len(), 3, "{found:?}");
        let two = found.iter().find(|p| p.ends_with("two.bin")).unwrap();
        assert_eq!(fs::read(d.join("back").join(two)).unwrap(), vec![7u8; 300_000]);
        let _ = fs::remove_dir_all(&d);
    }

    /// By hand, on real data: `set RX_LIVE=<folder>` then `cargo test -p rust-explorer --release live_zip -- --ignored --nocapture`.
    /// Packs the folder with our engine, unpacks it with Windows' tar, PowerShell's Expand-Archive and our own, and compares every file.
    #[test]
    #[ignore]
    fn live_zip() {
        let Some(src) = std::env::var_os("RX_LIVE").map(PathBuf::from) else { return };
        let d = tmp("live");
        let z = d.join("live.zip");
        let t = Instant::now();
        zip_now(std::slice::from_ref(&src), &z, &Progress::new(String::new())).unwrap();
        let mut files = vec![];
        walk(&src, PathBuf::new(), &mut files).unwrap();
        let raw: u64 = files.iter().filter_map(|e| e.2).sum();
        println!("LIVE packed {} files, {} -> {} bytes in {:?}", files.iter().filter(|e| e.2.is_some()).count(), raw, fs::metadata(&z).unwrap().len(), t.elapsed());
        let name = src.file_name().unwrap();
        let (a, b, c) = (d.join("tar"), d.join("ps"), d.join("ours"));
        for o in [&a, &b] {
            fs::create_dir_all(o).unwrap();
        }
        let t = Instant::now();
        assert!(std::process::Command::new("tar").arg("-xf").arg(&z).arg("-C").arg(&a).status().unwrap().success());
        println!("LIVE tar unpacked in {:?}", t.elapsed());
        let t = Instant::now();
        let ps = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &format!("Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force", z.display(), b.display())]).status().unwrap();
        println!("LIVE Expand-Archive {} in {:?}", ps.success(), t.elapsed());
        assert!(ps.success());
        let t = Instant::now();
        extract_one(&z, &c).unwrap();
        println!("LIVE ours unpacked in {:?}", t.elapsed());
        let mut bad = 0;
        for (path, rel, size) in &files {
            if size.is_none() {
                continue;
            }
            let want = fs::read(path).unwrap();
            for root in [&a, &b, &c] {
                let got = fs::read(root.join(name).join(rel.strip_prefix(name).unwrap_or(rel)));
                let got = got.or_else(|_| fs::read(root.join(rel)));
                if got.as_deref().ok() != Some(&want[..]) {
                    bad += 1;
                    println!("LIVE MISMATCH {} in {}", rel.display(), root.display());
                }
            }
        }
        println!("LIVE compared {} files x 3 unpackers, {bad} mismatches", files.iter().filter(|e| e.2.is_some()).count());
        let _ = fs::remove_dir_all(&d);
        assert_eq!(bad, 0);
    }

    #[test]
    fn write_probe_keeps_existing_files() {
        let d = tmp("probe");
        let mine = d.join(format!(".winrust-{}-0.tmp", std::process::id()));
        fs::write(&mine, "user data").unwrap();
        assert!(writable(&d));
        assert_eq!(fs::read_to_string(&mine).unwrap(), "user data", "a file with the probe's name is left alone");
        assert!(!writable(&d.join("missing")));
        let _ = fs::remove_dir_all(&d);
    }

    /// A move to another drive must not delete a folder link it did not copy (a junction needs no privilege to make).
    #[test]
    fn move_refuses_folder_links() {
        let d = tmp("links");
        tree(&d);
        fs::create_dir(d.join("dst")).unwrap();
        let made = std::process::Command::new("cmd").arg("/c").arg("mklink").arg("/J").arg(d.join("src/jn")).arg(d.join("dst")).output().is_ok_and(|o| o.status.success());
        if made {
            let e = copy_now(&[d.join("src")], &d.join("dst"), true, &Progress::new(String::new())).unwrap_err();
            assert!(e.contains("jn") && d.join("src/one.txt").is_file() && !d.join("dst/src").exists(), "{e}");
            // a plain copy still goes on, without the link
            copy_now(&[d.join("src")], &d.join("dst"), false, &Progress::new(String::new())).unwrap();
            assert!(d.join("dst/src/one.txt").is_file() && !d.join("dst/src/jn").exists());
            let _ = fs::remove_dir(d.join("src/jn")); // the junction itself, not what it points at
        }
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn volumes_and_names() {
        assert!(same_volume(Path::new(r"C:\a"), Path::new(r"c:\b\c")));
        assert!(!same_volume(Path::new(r"C:\a"), Path::new(r"D:\a")));
        assert_eq!(zip_name(Path::new(r"a\b\c.txt")), "a/b/c.txt");
        assert!(is_archive(Path::new("x.ZIP")) && is_archive(Path::new("y.7z")) && !is_archive(Path::new("z.rar")));
    }

    #[test]
    fn a_drive_is_asked_about_once_for_its_letter_in_any_form_of_its_path_until_the_cache_is_cleared() {
        assert_eq!(drive_slot(Path::new(r"C:\Windows")), Some(2));
        assert_eq!(drive_slot(Path::new(r"d:\Games")), Some(3));
        assert_eq!(drive_slot(Path::new(r"\\?\E:\data")), Some(4), "the long form names a drive too");
        assert_eq!(drive_slot(Path::new("F:")), Some(5));
        assert_eq!(drive_slot(Path::new(r"\\server\share\file")), None);
        assert_eq!(drive_slot(Path::new(r"relative\path")), None);
        assert_eq!(drive_slot(Path::new("")), None);
        // Z: is a letter nothing else here asks about: a kept answer is given back without opening the volume
        SEEK_CACHE[25].store(2, Relaxed);
        assert!(seek_penalty(Path::new(r"Z:\Games")) && seek_penalty(Path::new(r"\\?\z:\x")));
        SEEK_CACHE[25].store(1, Relaxed);
        assert!(!seek_penalty(Path::new(r"Z:\Games")));
        clear_seek_cache();
        assert_eq!(SEEK_CACHE[25].load(Relaxed), 0);
    }
}
#[cfg(test)]
mod adaptive_benchmark {
    use super::*;
    // Opt-in disk benchmark: no heavy transfers during normal CI.
    // RX_BENCH_SRC must name an existing directory; sources are read only.
    #[test]
    #[ignore = "real disk benchmark"]
    fn compare_transfer_engines() {
        let Some(src)=std::env::var_os("RX_BENCH_SRC").map(PathBuf::from)else{panic!("Set RX_BENCH_SRC to a representative source directory")};
        assert!(src.is_dir());
        let root=std::env::var_os("RX_BENCH_DEST").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let dir=root.join(format!("winrust-transfer-bench-{}",std::process::id()));
        fs::create_dir(&dir).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
        let _cleanup=Cleanup(dir.clone());
        for (i,adaptive) in [false,true,true,false,false,true].into_iter().enumerate(){
            let to=dir.join(i.to_string());fs::create_dir(&to).unwrap();
            let p=Progress::new(String::new());let start=Instant::now();
            copy_with_mode(std::slice::from_ref(&src),&to,false,&p,adaptive).unwrap();
            let secs=start.elapsed().as_secs_f64();
            println!("{}: {:.3}s, {} files, {} bytes, {:.1} MiB/s",if adaptive{"adaptive"}else{"stable"},secs,p.files.load(Relaxed),p.bytes.load(Relaxed),p.bytes.load(Relaxed)as f64/secs/(1<<20)as f64);
            fs::remove_dir_all(to).unwrap();
        }
    }
    #[test]
    fn finalization_refuses_late_cancel_and_pause(){
        let p=Progress::new(String::new());p.pausable.store(true,Relaxed);assert!(p.begin_finalize());
        p.request_cancel();p.toggle_pause();assert!(!p.cancelled());assert!(!p.paused.load(Relaxed));
        let q=Progress::new(String::new());q.request_cancel();assert!(!q.begin_finalize());
    }
}

#[cfg(test)]
mod delete_tests {
    use super::*;
    #[test]
    fn permanent_delete_removes_only_requested_items_and_refuses_roots() {
        let root=std::env::temp_dir().join(format!("wr-delete-{}",std::process::id()));
        let _=fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("folder")).unwrap();
        fs::write(root.join("folder").join("inside.txt"),b"inside").unwrap();
        fs::write(root.join("keep.txt"),b"keep").unwrap();
        fs::write(root.join("delete.txt"),b"delete").unwrap();
        assert!(delete_one(Path::new("C:\\"),true).is_err());
        assert!(delete_one(Path::new("relative.txt"),true).is_err());
        delete_one(&root.join("delete.txt"),true).unwrap();
        delete_one(&root.join("folder"),true).unwrap();
        assert!(!root.join("delete.txt").exists());
        assert!(!root.join("folder").exists());
        assert_eq!(fs::read(root.join("keep.txt")).unwrap(),b"keep");
        fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod shell_transfer_tests {
    use super::*;
    #[test]
    fn shell_points_are_fraction_not_fake_bytes() {
        let p=Progress::new("Moving".into());
        p.system_assisted.store(true,Relaxed);
        assert_eq!(p.fraction(),None);
        p.system_progress(20,8);
        assert_eq!(p.fraction(),Some(0.4));
        assert_eq!(p.bytes.load(Relaxed),0);
        assert_eq!(p.total_bytes.load(Relaxed),0);
        p.system_progress(20,30);
        assert_eq!(p.fraction(),Some(1.0));
        p.system_progress(0,20);
        assert_eq!(p.fraction(),None);
    }

    #[test]
    fn system_assisted_copy_move_and_cancel_use_the_same_progress_object() {
        let root=std::env::temp_dir().join(format!("winrust-shell-transfer-{}",std::process::id()));
        let _=fs::remove_dir_all(&root);
        struct Cleanup(PathBuf);
        impl Drop for Cleanup { fn drop(&mut self) { let _=fs::remove_dir_all(&self.0); } }
        let _cleanup=Cleanup(root.clone());
        let src=root.join("src");
        let dst=root.join("dst");
        fs::create_dir_all(&src).unwrap();fs::create_dir_all(&dst).unwrap();
        let source=src.join("sample.txt");
        fs::write(&source,b"winrust").unwrap();
        let p=Progress::new("Copying".into());p.system_assisted.store(true,Relaxed);
        crate::sh::transfer_with_progress(0,std::slice::from_ref(&source),&dst,false,p).unwrap();
        assert_eq!(fs::read(dst.join("sample.txt")).unwrap(),b"winrust");
        assert!(source.exists());
        let second=src.join("moved.txt");
        fs::write(&second,b"move").unwrap();
        let p=Progress::new("Moving".into());p.system_assisted.store(true,Relaxed);
        crate::sh::transfer_with_progress(0,std::slice::from_ref(&second),&dst,true,p).unwrap();
        assert_eq!(fs::read(dst.join("moved.txt")).unwrap(),b"move");
        assert!(!second.exists());
        let cancelled=src.join("cancelled.txt");
        fs::write(&cancelled,b"keep").unwrap();
        let p=Progress::new("Moving".into());p.request_cancel();
        assert!(crate::sh::transfer_with_progress(0,std::slice::from_ref(&cancelled),&dst,true,p).is_err());
        assert!(cancelled.exists());
        assert!(!dst.join("cancelled.txt").exists());
    }
}


#[cfg(test)]
mod queue_tests{
    use super::*;
    fn spec(label:&str)->JobSpec{JobSpec{owner:0,what:label.into(),cut:None,work:Box::new(|_|Ok(())),queued:false,ticket:0,queue_route:Some((QueueKind::Copy,label.into(),"destination".into()))}}
    #[test]
    fn exclusive_reservation_excludes_transfer_recovery_and_device_removal(){
        let mut q=Scheduler::default();
        assert!(q.reserve_exclusive());
        assert!(!q.reserve_exclusive());
        assert!(matches!(q.admit(spec("copy"),true),Admission::Rejected));
        assert!(matches!(q.admit(spec("delete"),false),Admission::Rejected));
        assert!(q.pending.is_empty());
        q.exclusive=false;
        assert!(matches!(q.admit(spec("copy"),true),Admission::Start(_)));
        assert!(!q.reserve_exclusive());
        assert!(q.complete().is_none());
        assert!(q.reserve_exclusive());
        q.exclusive=false;
        assert!(matches!(q.admit(spec("active"),false),Admission::Start(_)));
        assert!(matches!(q.admit(spec("waiting"),true),Admission::Queued(1)));
        assert!(!q.reserve_exclusive());
        assert!(q.complete().is_some());
        assert!(!q.reserve_exclusive());
        assert!(q.complete().is_none());
        assert!(q.reserve_exclusive());
    }
    #[test]
    fn scheduler_serializes_only_explicitly_safe_jobs(){
        let mut q=Scheduler::default();
        assert!(matches!(q.admit(spec("first"),false),Admission::Start(_)));
        assert!(matches!(q.admit(spec("delete"),false),Admission::Rejected));
        assert!(matches!(q.admit(spec("second"),true),Admission::Queued(1)));
        assert!(matches!(q.admit(spec("third"),true),Admission::Queued(2)));
        let mut cut=spec("cut");
        cut.cut=Some((vec![],1));
        assert!(matches!(q.admit(cut,true),Admission::Rejected));
        let next=q.complete().unwrap();assert_eq!(next.what,"second");assert!(next.queued&&q.running);
        assert_eq!(q.complete().unwrap().what,"third");assert!(q.running);
        assert!(q.complete().is_none());assert!(!q.running);
    }
    #[test]
    fn scheduler_admits_only_explicit_guarded_cut_route(){
        let mut q=Scheduler::default();
        assert!(matches!(q.admit(spec("active"),false),Admission::Start(_)));
        let mut mismatched=spec("invalid");
        mismatched.queue_route=Some((QueueKind::Cut,"src".into(),"dst".into()));
        assert!(matches!(q.admit(mismatched,true),Admission::Rejected));
        let mut cut=spec("cut");
        cut.queue_route=Some((QueueKind::Cut,"src".into(),"dst".into()));
        cut.cut=Some((vec![PathBuf::from("src")],1));
        assert!(matches!(q.admit(cut,true),Admission::Queued(1)));
        assert_eq!(q.entries()[0].kind,QueueKind::Cut);
        assert_eq!(q.complete().unwrap().what,"cut");
    }
    #[test]
    fn scheduler_admits_reviewed_recycle_but_not_permanent_delete(){
        let mut q=Scheduler::default();
        assert!(matches!(q.admit(spec("active"),false),Admission::Start(_)));
        let mut recycle=spec("recycle");
        recycle.queue_route=Some((QueueKind::Recycle,"src".into(),"Recycle Bin".into()));
        assert!(matches!(q.admit(recycle,true),Admission::Queued(1)));
        assert_eq!(q.entries()[0].kind,QueueKind::Recycle);
        let mut permanent=spec("permanent");
        permanent.queue_route=None;
        assert!(matches!(q.admit(permanent,true),Admission::Rejected));
        let ticket=q.entries()[0].ticket;
        assert!(q.drop_ticket(ticket).is_some());assert!(q.complete().is_none());
    }
    #[test]
    fn queued_recycle_requires_fresh_review_and_refuses_changed_file_or_parent(){
        let root=std::env::temp_dir().join(format!("wr-queue-recycle-{}",std::process::id()));
        let _=fs::remove_dir_all(&root);
        let parent=root.join("parent");fs::create_dir_all(&parent).unwrap();
        let source=parent.join("a.txt");fs::write(&source,b"original").unwrap();
        let capture=||QueuedRecycle::capture(std::slice::from_ref(&source)).expect("ordinary local NTFS file");
        let guard=capture();
        assert!(guard.execute(&Progress::new("Review".into()),||false,|_,_|panic!("no commit without review")).is_err());
        assert_eq!(fs::read(&source).unwrap(),b"original");
        assert!(guard.execute(&Progress::new("Review".into()),||{fs::write(&source,b"changed during review").unwrap();true},|_,_|panic!("changed source")).is_err());
        assert_eq!(fs::read(&source).unwrap(),b"changed during review");
        let guard=capture();
        fs::rename(&parent,root.join("old-parent")).unwrap();fs::create_dir(&parent).unwrap();
        fs::rename(root.join("old-parent").join("a.txt"),&source).unwrap();
        assert!(guard.execute(&Progress::new("Review".into()),||panic!("stale parent"),|_,_|panic!("stale parent")).is_err());
        let guard=capture();let other=parent.join("other.txt");fs::write(&other,b"other").unwrap();
        assert!(!guard.matches(&other));
        assert!(guard.execute(&Progress::new("Review".into()),||true,|checked,_|{
            assert!(checked.matches(&source));Ok(()) // No actual deletion in CI.
        }).is_err(),"a success without removal is not accepted");
        assert!(source.exists()&&other.exists());
        assert!(QueuedRecycle::capture(&[source.clone(),other]).is_none());
        assert!(QueuedRecycle::capture(std::slice::from_ref(&parent)).is_none());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn queued_recycle_batch_refuses_stale_review_and_partial_results(){
        let root=std::env::temp_dir().join(format!("wr-queue-recycle-batch-{}",std::process::id()));
        let _=fs::remove_dir_all(&root);
        let parent=root.join("parent");let bin=root.join("simulated-bin");
        fs::create_dir_all(&parent).unwrap();fs::create_dir_all(&bin).unwrap();
        let sources:Vec<_>=["a.txt","b.txt","c.txt"].iter().map(|n|parent.join(n)).collect();
        for (i,source) in sources.iter().enumerate(){fs::write(source,format!("original {i}")).unwrap();}
        let capture=||QueuedRecycleBatch::capture(&sources).expect("ordinary local NTFS files");
        let untouched=||assert!(sources.iter().all(|p|p.exists()));
        let g=capture();let p=Progress::new("Review".into());
        assert!(g.execute(&p,||false,|_,_|panic!("no consent")).is_err());untouched();
        let p=Progress::new("Review".into());p.request_cancel();
        assert!(g.execute(&p,||panic!("cancelled before review"),|_,_|panic!("cancelled")).is_err());untouched();
        assert!(g.execute(&Progress::new("Review".into()),||{
            fs::write(&sources[1],b"changed during review").unwrap();true
        },|_,_|panic!("no mutation on stale second source")).is_err());untouched();
        let g=capture();
        fs::rename(&parent,root.join("old-parent")).unwrap();fs::create_dir(&parent).unwrap();
        for file in &sources{fs::rename(root.join("old-parent").join(file.file_name().unwrap()),file).unwrap();}
        assert!(g.execute(&Progress::new("Review".into()),||panic!("stale parent"),|_,_|panic!("stale parent")).is_err());untouched();
        assert!(QueuedRecycleBatch::capture(&[sources[0].clone(),sources[0].clone()]).is_none());
        assert!(QueuedRecycleBatch::capture(&[sources[0].clone(),parent.clone()]).is_none());
        let other=root.join("other.txt");fs::write(&other,b"other").unwrap();
        assert!(QueuedRecycleBatch::capture(&[sources[0].clone(),other]).is_some());
        assert!(QueuedRecycleBatch::capture(&vec![sources[0].clone();QUEUED_RECYCLE_LIMIT+1]).is_none());
        let g=capture();let p=Progress::new("Review".into());
        let mut calls=0;
        let error=g.execute(&p,||true,|checked,_|{
            calls+=1;assert!(checked.matches(&sources[0]));
            Ok(()) // A false success without source removal must stop.
        }).unwrap_err();
        assert_eq!(calls,1);assert_eq!(p.files.load(Relaxed),0);
        assert!(error.contains("0/3 files verified recycled"));untouched();

        // Simulate a reversible Shell rename with disposable local files,
        // never call the actual Recycle Bin or permanent-delete APIs on CI.
        let g=capture();let p=Progress::new("Review".into());let mut calls=0;
        let error=g.execute(&p,||true,|checked,_|{
            assert!(checked.matches(&checked.source));calls+=1;
            if calls==2{return Err("Simulated Shell refusal.".into())}
            fs::rename(&checked.source,bin.join(checked.source.file_name().unwrap())).map_err(|e|e.to_string())
        }).unwrap_err();
        assert_eq!(calls,2);assert_eq!(p.files.load(Relaxed),1);
        assert!(error.contains("1/3 files verified recycled"));
        assert!(!sources[0].exists());assert_eq!(fs::read(bin.join("a.txt")).unwrap(),b"original 0");
        assert_eq!(fs::read(&sources[1]).unwrap(),b"changed during review");assert!(sources[2].exists());

        let g=QueuedRecycleBatch::capture(&sources[1..]).unwrap();
        let p=Progress::new("Review".into());let mut calls=0;
        let error=g.execute(&p,||true,|checked,p|{
            calls+=1;
            fs::rename(&checked.source,bin.join(checked.source.file_name().unwrap())).map_err(|e|e.to_string())?;
            p.request_cancel();Ok(())
        }).unwrap_err();
        assert_eq!(calls,1);assert_eq!(p.files.load(Relaxed),1);
        assert!(error.contains("1/2 files verified recycled"));assert!(!sources[1].exists()&&sources[2].exists());
        assert_eq!(fs::read(bin.join("b.txt")).unwrap(),b"changed during review");
        let d=parent.join("d.txt");fs::write(&d,b"another").unwrap();
        let remaining=QueuedRecycleBatch::capture(&[sources[2].clone(),d.clone()]).unwrap();
        let p=Progress::new("Review".into());
        remaining.execute(&p,||true,|checked,_|{
            assert!(checked.matches(&checked.source));
            fs::rename(&checked.source,bin.join(checked.source.file_name().unwrap())).map_err(|e|e.to_string())
        }).unwrap();
        assert_eq!(p.files.load(Relaxed),2);assert_eq!(p.fraction(),Some(1.0));
        assert!(!sources[2].exists()&&!d.exists());
        assert_eq!(fs::read(bin.join("c.txt")).unwrap(),b"original 2");
        assert_eq!(fs::read(bin.join("d.txt")).unwrap(),b"another");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn queued_recycle_batch_rechecks_later_sources_after_an_earlier_commit(){
        let root=std::env::temp_dir().join(format!("wr-queue-recycle-batch-stale-{}",std::process::id()));
        let _=fs::remove_dir_all(&root);
        let parent=root.join("parent");let bin=root.join("simulated-bin");
        fs::create_dir_all(&parent).unwrap();fs::create_dir_all(&bin).unwrap();
        let a=parent.join("a.txt");let b=parent.join("b.txt");let c=parent.join("c.txt");
        for source in [&a,&b,&c]{fs::write(source,b"original").unwrap();}
        let guard=QueuedRecycleBatch::capture(&[a.clone(),b.clone(),c.clone()]).unwrap();
        let p=Progress::new("Review".into());let mut calls=0;
        let error=guard.execute(&p,||true,|checked,_|{
            calls+=1;assert_eq!(checked.source,a);
            fs::rename(&checked.source,bin.join("a.txt")).map_err(|e|e.to_string())?;
            // Delete sharing leaves a possible external rename race. The
            // next exact identity check must reject the newly occupied path.
            fs::rename(&b,parent.join("retained-b.txt")).map_err(|e|e.to_string())?;
            fs::write(&b,b"replacement").map_err(|e|e.to_string())?;
            Ok(())
        }).unwrap_err();
        assert_eq!(calls,1);assert_eq!(p.files.load(Relaxed),1);assert!(error.contains("1/3 files verified recycled"));
        assert_eq!(fs::read(&b).unwrap(),b"replacement");
        assert_eq!(fs::read(parent.join("retained-b.txt")).unwrap(),b"original");assert!(c.exists());
        assert_eq!(fs::read(bin.join("a.txt")).unwrap(),b"original");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn scheduler_lists_waiting_routes_in_run_order(){
        let mut q=Scheduler::default();
        assert!(q.entries().is_empty());
        assert!(matches!(q.admit(spec("active"),false),Admission::Start(_)));
        for name in ["one","two","three"]{assert!(matches!(q.admit(spec(name),true),Admission::Queued(_)));}
        let entries=q.entries();
        assert_eq!(entries.iter().map(|e|e.source.as_str()).collect::<Vec<_>>(),vec!["one","two","three"]);
        assert!(entries.iter().all(|e|e.destination=="destination"));
        assert!(entries.windows(2).all(|w|w[0].ticket<w[1].ticket));
        assert_eq!(q.complete().unwrap().what,"one");
        assert_eq!(q.entries(),entries[1..].to_vec());
    }
    #[test]
    fn scheduler_cancels_exact_waiting_ticket_and_rejects_stale_click(){
        let mut q=Scheduler::default();
        assert!(matches!(q.admit(spec("active"),false),Admission::Start(_)));
        for name in ["one","two","three"]{assert!(matches!(q.admit(spec(name),true),Admission::Queued(_)));}
        let entries=q.entries();
        assert_eq!(q.drop_ticket(entries[1].ticket).unwrap().what,"two");
        assert_eq!(q.complete().unwrap().what,"one");
        assert!(q.drop_ticket(entries[0].ticket).is_none()); // now running
        assert!(q.drop_ticket(entries[1].ticket).is_none()); // already cancelled
        assert!(matches!(q.admit(spec("four"),true),Admission::Queued(2)));
        let remaining=q.entries();
        assert_eq!(remaining[0],entries[2]);
        assert!(remaining[1].ticket>entries[2].ticket);
        assert_eq!(q.complete().unwrap().what,"three");
        assert_eq!(q.complete().unwrap().what,"four");
        assert!(q.complete().is_none());
    }
    #[test]
    fn exhausted_ticket_range_rejects_instead_of_reusing_id(){
        let mut q=Scheduler::default();
        assert!(matches!(q.admit(spec("active"),false),Admission::Start(_)));
        q.last_ticket=i32::MAX;
        assert!(matches!(q.admit(spec("next"),true),Admission::Rejected));
        assert!(q.entries().is_empty()&&q.running);
    }
    #[test]
    fn scheduler_caps_and_can_clear_waiting_copies(){
        let mut q=Scheduler::default();
        assert!(matches!(q.admit(spec("active"),false),Admission::Start(_)));
        for i in 1..=QUEUE_LIMIT{assert!(matches!(q.admit(spec("copy"),true),Admission::Queued(n) if n==i));}
        assert!(matches!(q.admit(spec("excess"),true),Admission::Rejected));
        q.pending.clear();assert!(q.running);
        assert!(q.complete().is_none());assert!(!q.running);
    }
    #[test]
    fn queued_cut_is_handle_rename_and_refuses_stale_clipboard_source_or_target(){
        let root=std::env::temp_dir().join(format!("wr-queue-cut-{}",std::process::id()));
        let _=fs::remove_dir_all(&root);
        let from=root.join("from");let to=root.join("to");
        fs::create_dir_all(&from).unwrap();fs::create_dir_all(&to).unwrap();
        let source=from.join("a.txt");let dest=to.join("a.txt");
        fs::write(&source,b"original").unwrap();
        let capture=||QueuedCut::capture(std::slice::from_ref(&source),&to,51).expect("ordinary local file");
        let run=|guard:&QueuedCut,observed:u32,p:&Progress|guard.execute(p,|expected,file,target,p|commit_cut_at_sequence(expected,observed,file,target,p));
        let guard=capture();
        assert!(run(&guard,52,&Progress::new("Moving".into())).is_err());
        assert_eq!(fs::read(&source).unwrap(),b"original");assert!(!dest.exists());
        let p=Progress::new("Moving".into());p.request_cancel();
        assert!(run(&guard,51,&p).is_err());assert!(source.exists()&&!dest.exists());
        fs::write(&source,b"changed file").unwrap();
        assert!(run(&guard,51,&Progress::new("Moving".into())).is_err());
        assert_eq!(fs::read(&source).unwrap(),b"changed file");assert!(!dest.exists());
        let guard=capture();fs::write(&dest,b"existing").unwrap();
        assert!(run(&guard,51,&Progress::new("Moving".into())).is_err());
        assert_eq!(fs::read(&dest).unwrap(),b"existing");assert!(source.exists());
        assert!(QueuedCut::capture(std::slice::from_ref(&source),&to,51).is_none());
        fs::remove_file(&dest).unwrap();
        let guard=capture();
        let p=Progress::new("Moving".into());
        assert!(guard.execute(&p,|expected,file,target,p|{
            fs::write(target,b"late collision").unwrap();
            commit_cut_at_sequence(expected,51,file,target,p)
        }).is_err());
        assert_eq!(fs::read(&dest).unwrap(),b"late collision");assert!(source.exists());
        fs::remove_file(&dest).unwrap();
        let guard=capture();
        fs::rename(&to,root.join("old-to")).unwrap();fs::create_dir(&to).unwrap();
        assert!(run(&guard,51,&Progress::new("Moving".into())).is_err());assert!(source.exists()&&!dest.exists());
        let guard=capture();
        let old_from=root.join("old-from");
        fs::rename(&from,&old_from).unwrap();fs::create_dir(&from).unwrap();
        // Keep exactly the same file identity under the replaced parent.
        fs::rename(old_from.join("a.txt"),&source).unwrap();
        assert!(run(&guard,51,&Progress::new("Moving".into())).is_err());assert!(source.exists()&&!dest.exists());
        let guard=capture();
        fs::rename(&source,from.join("old-a.txt")).unwrap();fs::write(&source,b"new identity").unwrap();
        assert!(run(&guard,51,&Progress::new("Moving".into())).is_err());
        assert_eq!(fs::read(&source).unwrap(),b"new identity");assert!(!dest.exists());
        let guard=capture();let stamp=guard.stamp.clone();
        let p=Progress::new("Moving".into());run(&guard,51,&p).expect("same volume verified rename");
        assert!(!source.exists());assert_eq!(fs::read(&dest).unwrap(),b"new identity");
        assert_eq!(replace_stamp(&dest).unwrap().index,stamp.index);
        assert_eq!(p.files.load(Relaxed),1);
        assert!(QueuedCut::capture(std::slice::from_ref(&from),&to,51).is_none());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn queued_cut_batch_preflights_every_file_and_stops_on_late_collision(){
        let root=std::env::temp_dir().join(format!("wr-queue-cut-batch-{}",std::process::id()));
        let _=fs::remove_dir_all(&root);
        let from=root.join("from");let to=root.join("to");
        fs::create_dir_all(&from).unwrap();fs::create_dir_all(&to).unwrap();
        let sources:Vec<_>=["a.txt","b.txt","c.txt"].iter().map(|n|from.join(n)).collect();
        let targets:Vec<_>=["a.txt","b.txt","c.txt"].iter().map(|n|to.join(n)).collect();
        for (i,source) in sources.iter().enumerate(){fs::write(source,format!("original {i}")).unwrap();}
        let capture=||QueuedCutBatch::capture(&sources,&to,71).expect("ordinary local files");
        let untouched=||{assert!(sources.iter().all(|s|s.exists()));assert!(targets.iter().all(|t|!t.exists()));};
        let guard=capture();
        let p=Progress::new("Moving".into());
        assert!(guard.execute(&p,|batch,files,p|batch.commit_at_sequence(72,files,p,recovery::rename_locked)).is_err());
        untouched();assert_eq!(p.files.load(Relaxed),0);
        let p=Progress::new("Moving".into());p.request_cancel();
        assert!(guard.execute(&p,|_,_,_|panic!("cancelled batch")).is_err());untouched();
        fs::write(&sources[1],b"modified during wait").unwrap();
        assert!(guard.execute(&Progress::new("Moving".into()),|_,_,_|panic!("stale second file")).is_err());untouched();
        let guard=capture();
        fs::write(&targets[2],b"existing destination").unwrap();
        assert!(guard.execute(&Progress::new("Moving".into()),|_,_,_|panic!("third target collision")).is_err());
        assert_eq!(fs::read(&targets[2]).unwrap(),b"existing destination");assert!(sources.iter().all(|s|s.exists()));
        fs::remove_file(&targets[2]).unwrap();
        let guard=capture();
        let p=Progress::new("Moving".into());
        assert!(guard.execute(&p,|batch,files,p|{
            fs::write(&targets[2],b"appeared after locking").unwrap();
            batch.commit_at_sequence(71,files,p,|_,_|panic!("collision during preflight"))
        }).is_err());
        assert!(sources.iter().all(|s|s.exists()));fs::remove_file(&targets[2]).unwrap();
        let guard=capture();let stamp=guard.items[0].stamp.clone();
        let p=Progress::new("Moving".into());
        let result=guard.execute(&p,|batch,files,p|{
            batch.commit_at_sequence(71,files,p,|file,target|{
                if target==targets[1].as_path(){fs::write(target,b"late collision").unwrap();}
                recovery::rename_locked(file,target)
            })
        });
        assert!(result.unwrap_err().contains("1/3 moves verified"));
        assert_eq!(p.files.load(Relaxed),1);
        assert!(!sources[0].exists());assert_eq!(replace_stamp(&targets[0]).unwrap().index,stamp.index);
        assert_eq!(fs::read(&targets[0]).unwrap(),b"original 0");
        assert_eq!(fs::read(&targets[1]).unwrap(),b"late collision");
        assert_eq!(fs::read(&sources[1]).unwrap(),b"modified during wait");
        assert!(sources[2].exists()&&!targets[2].exists());
        fs::remove_file(&targets[1]).unwrap();
        let remaining=QueuedCutBatch::capture(&sources[1..],&to,73).expect("reselect remaining");
        let stamps:Vec<_>=remaining.items.iter().map(|item|item.stamp.index).collect();
        let p=Progress::new("Moving".into());
        remaining.execute(&p,|batch,files,p|batch.commit_at_sequence(73,files,p,recovery::rename_locked)).unwrap();
        assert_eq!(p.files.load(Relaxed),2);
        assert!(sources.iter().all(|s|!s.exists()));
        assert_eq!(replace_stamp(&targets[1]).unwrap().index,stamps[0]);
        assert_eq!(replace_stamp(&targets[2]).unwrap().index,stamps[1]);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn queued_cut_batch_rejects_duplicates_and_replaced_parent(){
        let root=std::env::temp_dir().join(format!("wr-queue-cut-batch-parent-{}",std::process::id()));
        let _=fs::remove_dir_all(&root);
        let from=root.join("from");let to=root.join("to");
        fs::create_dir_all(&from).unwrap();fs::create_dir_all(&to).unwrap();
        let a=from.join("a.txt");let b=from.join("b.txt");let other=root.join("other.txt");
        for f in [&a,&b,&other]{fs::write(f,b"data").unwrap();}
        assert!(QueuedCutBatch::capture(&[a.clone(),a.clone()],&to,1).is_none());
        assert!(QueuedCutBatch::capture(&[a.clone(),other],&to,1).is_some());
        assert!(QueuedCutBatch::capture(&[a.clone(),from.clone()],&to,1).is_none());
        assert!(QueuedCutBatch::capture(&vec![a.clone();QUEUED_CUT_BATCH_LIMIT+1],&to,1).is_none());
        let guard=QueuedCutBatch::capture(&[a.clone(),b.clone()],&to,1).unwrap();
        fs::rename(&to,root.join("old-to")).unwrap();fs::create_dir(&to).unwrap();
        assert!(guard.execute(&Progress::new("Moving".into()),|_,_,_|panic!("stale destination folder")).is_err());
        assert!(a.exists()&&b.exists()&&fs::read_dir(&to).unwrap().next().is_none());
        let guard=QueuedCutBatch::capture(&[a.clone(),b.clone()],&to,1).unwrap();
        fs::rename(&from,root.join("old-from")).unwrap();fs::create_dir(&from).unwrap();
        for source in [&a,&b]{fs::rename(root.join("old-from").join(source.file_name().unwrap()),source).unwrap();}
        assert!(guard.execute(&Progress::new("Moving".into()),|_,_,_|panic!("stale source folder")).is_err());
        assert!(a.exists()&&b.exists()&&fs::read_dir(&to).unwrap().next().is_none());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn multi_parent_queued_operations_require_all_reviewed_parents_before_mutation(){
        let root=std::env::temp_dir().join(format!("wr-queue-multiple-parents-{}",std::process::id()));
        let _=fs::remove_dir_all(&root);
        let first=root.join("first");let second=root.join("second");let to=root.join("to");
        for p in [&first,&second,&to]{fs::create_dir_all(p).unwrap();}
        let a=first.join("a.txt");let b=second.join("b.txt");let collision=second.join("a.txt");
        for p in [&a,&b,&collision]{fs::write(p,b"data").unwrap();}
        assert!(QueuedCutBatch::capture(&[a.clone(),collision.clone()],&to,1).is_none());
        assert!(QueuedRecycleBatch::capture(&[a.clone(),collision.clone()]).is_some());
        let from=vec![a.clone(),b.clone()];
        let move_plan=QueuedCutBatch::capture(&from,&to,1).unwrap();
        let recycle_plan=QueuedRecycleBatch::capture(&from).unwrap();
        fs::rename(&second,root.join("old-second")).unwrap();fs::create_dir(&second).unwrap();
        fs::rename(root.join("old-second").join("b.txt"),&b).unwrap();
        assert!(move_plan.execute(&Progress::new("Move".into()),|_,_,_|panic!("stale second parent")).is_err());
        assert!(recycle_plan.execute(&Progress::new("Recycle".into()),||panic!("stale parent"),|_,_|panic!("no mutation")).is_err());
        assert!(a.is_file()&&b.is_file()&&fs::read_dir(&to).unwrap().next().is_none());
        let move_plan=QueuedCutBatch::capture(&from,&to,1).unwrap();
        let p=Progress::new("Move".into());
        move_plan.execute(&p,|batch,files,p|{
            assert_eq!(files.len(),2);assert_eq!(batch.items.len(),2);
            // Holding all validated handles must refuse a parent rename.
            assert!(fs::rename(&second,root.join("cannot-rename")).is_err());
            batch.commit_at_sequence(1,files,p,recovery::rename_locked)
        }).unwrap();
        assert!(!a.exists()&&!b.exists()&&to.join("a.txt").is_file()&&to.join("b.txt").is_file());
        assert_eq!(p.files.load(Relaxed),2);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn queued_copy_rejects_changed_file_or_directory(){
        let root=std::env::temp_dir().join(format!("wr-queue-guard-{}",std::process::id()));
        let _=fs::remove_dir_all(&root);
        let dest=root.join("dest");fs::create_dir_all(&dest).unwrap();
        let source=root.join("source.txt");fs::write(&source,b"old").unwrap();
        let guard=QueueGuard::capture(std::slice::from_ref(&source),&dest).unwrap();
        assert!(guard.unchanged(&dest));
        fs::write(&source,b"changed content").unwrap();assert!(!guard.unchanged(&dest));
        let guard=QueueGuard::capture(std::slice::from_ref(&source),&dest).unwrap();
        fs::rename(&dest,root.join("previous")).unwrap();fs::create_dir(&dest).unwrap();
        assert!(!guard.unchanged(&dest));
        assert!(QueueGuard::capture(std::slice::from_ref(&dest),&dest).is_none());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn queued_folder_copy_guards_identity_not_contents(){
        let root=std::env::temp_dir().join(format!("wr-queue-folder-{}",std::process::id()));
        let _=fs::remove_dir_all(&root);
        let dest=root.join("dest");fs::create_dir_all(&dest).unwrap();
        let folder=root.join("folder");fs::create_dir_all(folder.join("inner")).unwrap();
        fs::write(folder.join("a.txt"),b"one").unwrap();
        let guard=QueueGuard::capture(std::slice::from_ref(&folder),&dest).expect("ordinary local folder can wait");
        assert!(guard.unchanged(&dest));
        fs::write(folder.join("b.txt"),b"added while waiting").unwrap();
        assert!(guard.unchanged(&dest),"contents are read when the copy runs");
        fs::remove_dir_all(&folder).unwrap();fs::create_dir_all(&folder).unwrap();
        assert!(!guard.unchanged(&dest),"a replaced folder is a different folder");
        fs::remove_dir_all(&folder).unwrap();
        assert!(!guard.unchanged(&dest),"a missing folder is refused");
        fs::create_dir_all(folder.join("inner")).unwrap();
        assert!(QueueGuard::capture(std::slice::from_ref(&folder),&folder.join("inner")).is_none(),"never into itself");
        assert!(QueueGuard::capture(std::slice::from_ref(&folder),&folder).is_none());
        fs::remove_dir_all(root).unwrap();
    }
}
