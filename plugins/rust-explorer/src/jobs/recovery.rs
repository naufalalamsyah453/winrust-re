//! Inspection and non-destructive copy-out of retained transfer files.
//! Recovery plans are untrusted display hints, NEVER instructions or targets.
use super::{fixed_path,queue_dir,replace_stamp,replace_stamp_handle,QueueDir,ReplaceStamp};
use std::{collections::HashMap,fs::{self,File,OpenOptions},io::{self,BufRead,BufReader,Read,Seek,SeekFrom},os::windows::{fs::OpenOptionsExt,io::AsRawHandle},path::{Component,Path,PathBuf,Prefix},sync::{Arc,Mutex,atomic::{AtomicBool,AtomicIsize,Ordering::Relaxed}},time::Instant};
use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle,BY_HANDLE_FILE_INFORMATION,FILE_FLAG_BACKUP_SEMANTICS,FILE_FLAG_OPEN_REPARSE_POINT,FILE_READ_ATTRIBUTES,FILE_SHARE_READ,FILE_SHARE_WRITE};
use winrust_ui::{core::App,frame::{Button,Cx,Frame,Id,Mods},gfx::{Align,Canvas,Font,Rect},widgets::{button::{button,Kind},field::{self,FieldStyle},field_model::{Ev,TextField},look},window::{Options,run}};

const REPLACEMENT:&str="WinRust replacement backup";
const ORIGINAL:&str="WinRust cross-volume source backup";
const LIMIT:usize=100_000;
const ROWS:usize=6;
const SEARCH:Id=20;const TARGET:Id=30;const PREV:Id=22;const NEXT:Id=23;
const CLOSE:Id=24;const COPY:Id=25;const PLAN:Id=26;const ROW:Id=40;
const COMPLETE:u32=0x8000+79;
static ACTIVE:AtomicBool=AtomicBool::new(false);
static ACTIVE_HWND:AtomicIsize=AtomicIsize::new(0);
static COPYING:AtomicBool=AtomicBool::new(false);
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
fn safe_name(s:&str)->bool{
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
struct Entry{path:PathBuf,root:PathBuf,root_id:QueueDir,plan:PathBuf,kind:&'static str,stamp:ReplaceStamp,hint:String}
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
                result.entries.push(Entry{path,root:root.clone(),root_id:root_id.clone(),plan:plan.clone(),kind:label,stamp,hint});
            }
        }
    }
    result.entries.sort_by(|a,b|a.path.cmp(&b.path));
    Ok(result)
}

fn recover(entry:&Entry,target:&Path)->Result<(),String>{
    if !safe_path(target)||target.file_name().is_none()||target.ancestors().any(|p|root_kind(p).is_some()){
        return Err(err("Enter a new ordinary file path outside recovery folders."))
    }
    if !entry.path.starts_with(&entry.root)||root_kind(&entry.root).is_none(){return Err(err("Invalid recovery entry."))}
    let _source_dirs=lock_dirs(entry.path.parent().ok_or_else(||err("Missing source folder."))?)?;
    let _target_dirs=lock_dirs(target.parent().ok_or_else(||err("Missing destination folder."))?)?;
    if queue_dir(&entry.root).as_ref()!=Some(&entry.root_id){return Err(err("Recovery folder changed. Reopen Recovery Manager."))}
    let mut source=open_locked(&entry.path).map_err(|e|format!("Cannot lock backup: {e}"))?;
    if replace_stamp_handle(&source).as_ref()!=Some(&entry.stamp){return Err(err("Backup changed. Reopen Recovery Manager."))}
    // create_new is the overwrite gate, not a separate existence check.
    let mut dest=OpenOptions::new().read(true).write(true).create_new(true).share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(target).map_err(|e|format!("Cannot create a NEW file: {e}"))?;
    let copy=(||->io::Result<()>{
        if io::copy(&mut source,&mut dest)?!=entry.stamp.size{return Err(io::ErrorKind::InvalidData.into())}
        dest.sync_all()?;
        source.seek(SeekFrom::Start(0))?;dest.seek(SeekFrom::Start(0))?;
        let mut a=vec![0u8;256*1024];let mut b=vec![0u8;256*1024];
        let mut left=entry.stamp.size;
        while left!=0{
            let n=left.min(a.len() as u64) as usize;
            source.read_exact(&mut a[..n])?;dest.read_exact(&mut b[..n])?;
            if a[..n]!=b[..n]{return Err(io::ErrorKind::InvalidData.into())}
            left-=n as u64;
        }
        if source.read(&mut a[..1])?!=0||dest.read(&mut b[..1])?!=0{return Err(io::ErrorKind::InvalidData.into())}
        Ok(())
    })();
    // On uncertain failure retain the partial new file and the original;
    // never delete by pathname or claim a complete copy.
    copy.map_err(|e|format!("Copy incomplete: {e}. A partial new file may remain; original backup unchanged."))
}

pub(crate) fn show(owner:isize,dir:PathBuf){
    if super::busy(){crate::transfer_popup::job_error("Finish the active transfer before inspecting recovery files.".into());return}
    if ACTIVE.swap(true,Relaxed){let hwnd=ACTIVE_HWND.load(Relaxed);if hwnd!=0{winrust_ui::window::reveal_popup(hwnd);}return}
    if std::thread::Builder::new().name("recovery-manager".into()).spawn(move||{
        match scan(&dir){
            Ok(catalog)=>{
                let filtered=(0..catalog.entries.len()).collect();
                let app=Manager{owner,dir,catalog,filtered,selected:None,page:0,search:TextField::new(),target:TextField::new(),status:String::new(),hwnd:0,clock:Instant::now(),working:false,result:Arc::new(Mutex::new(None))};
                let _=run(Box::new(app),Options{class:"WinRustRecoveryManager",size:(690.0,610.0),icon:0,place_file:None});
            }
            Err(e)=>crate::transfer_popup::job_error(format!("Recovery Manager: {e}")),
        }
        ACTIVE_HWND.store(0,Relaxed);
        ACTIVE.store(false,Relaxed);
    }).is_err(){ACTIVE.store(false,Relaxed);crate::transfer_popup::job_error("Could not open Recovery Manager.".into());}
}
struct Manager{owner:isize,dir:PathBuf,catalog:Catalog,filtered:Vec<usize>,selected:Option<usize>,page:usize,search:TextField,target:TextField,status:String,hwnd:isize,clock:Instant,working:bool,result:Arc<Mutex<Option<String>>>}
impl Manager{
    fn now(&self)->u64{self.clock.elapsed().as_millis() as u64}
    fn pages(&self)->usize{self.filtered.len().div_ceil(ROWS).max(1)}
    fn refilter(&mut self){
        let q=self.search.text.trim().to_lowercase();
        self.filtered=self.catalog.entries.iter().enumerate().filter(|(_,e)|q.is_empty()||e.path.to_string_lossy().to_lowercase().contains(&q)||e.hint.to_lowercase().contains(&q)||e.kind.to_lowercase().contains(&q)).map(|(i,_)|i).collect();
        self.page=0;self.selected=None;
    }
    fn copy(&mut self){
        let Some(i)=self.selected else{return};
        if super::busy()||COPYING.swap(true,Relaxed){self.status="A file operation is running. Try again.".into();return}
        let target=PathBuf::from(self.target.text.trim());
        let entry=self.catalog.entries[i].clone();
        let owner=self.owner;let hwnd=self.hwnd;let result=self.result.clone();
        self.working=true;self.status="Copying and verifying primary data…".into();
        if std::thread::Builder::new().name("recovery-copy".into()).spawn(move||{
            let message=match recover(&entry,&target){
                Ok(())=>"Recovered copy verified. Original backup kept.".to_owned(),
                Err(e)=>e,
            };
            *result.lock().unwrap()=Some(message.clone());
            COPYING.store(false,Relaxed);
            winrust_ui::window::post(hwnd,COMPLETE,0,0);
            crate::fm::live::post_boxed(owner,crate::fm::live::MSG_SAY,message);
            winrust_ui::window::post(owner,crate::fm::live::MSG_RELOAD,0,0);
        }).is_err(){COPYING.store(false,Relaxed);self.working=false;self.status="Could not start recovery copy.".into();}
    }
}
impl App for Manager{
    fn title(&self)->String{"Recovery Manager".into()}
    fn popup(&self)->bool{true}
    fn caption_height(&self)->f32{0.0}
    fn min_size(&self)->(f32,f32){(690.0,610.0)}
    fn start(&mut self,h:isize){self.hwnd=h;ACTIVE_HWND.store(h,Relaxed)}
    fn draw(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>){
        let(w,h)=f.size;c.fill(Rect::new(0.0,0.0,w,h),0.0,look::WELL);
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
            c.text_fit(&e.path.display().to_string(),Rect::new(20.0,445.0,w-166.0,25.0),look::BODY,look::T1,Align::Start);
            button(c,f,PLAN,Rect::new(w-145.0,445.0,125.0,25.0),"Copy plan path",Kind::Quiet);
        }else{c.text_fit("Select a file to recover. Plan hints are not proof of completion.",Rect::new(20.0,445.0,w-40.0,25.0),look::BODY,look::T2,Align::Start);}
        field::field_with(c,f,TARGET,Rect::new(20.0,477.0,w-40.0,32.0),&mut self.target,"New full file path (e.g. C:\\Recovered\\file.txt)",&FieldStyle::INPUT);
        c.text_fit("Copies primary data only; never replaces or removes an existing file.",Rect::new(20.0,514.0,w-40.0,22.0),look::BODY,look::T2,Align::Start);
        c.text_fit(&self.status,Rect::new(20.0,540.0,w-40.0,24.0),look::BODY,look::T1,Align::Start);
        button(c,f,CLOSE,Rect::new(20.0,h-38.0,90.0,30.0),if self.working{"Hide"}else{"Close"},Kind::Quiet);
        if self.selected.is_some()&&!self.target.text.trim().is_empty()&&!self.working{
            button(c,f,COPY,Rect::new(w-170.0,h-38.0,150.0,30.0),"Recover copy",Kind::Accent);
        }
    }
    fn click(&mut self,id:Id,_:Button,_:f32,_:f32,cx:&mut Cx){
        match id{
            CLOSE=>cx.close_window(),
            id if id==SEARCH+1=>{self.search.set_text("");self.refilter();},
            PREV=>self.page=self.page.saturating_sub(1),
            NEXT=>self.page=(self.page+1).min(self.pages()-1),
            COPY if !self.working=>self.copy(),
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
        let now=self.now();match id{SEARCH=>self.search.mouse_down(x,cx.mods.shift,now),TARGET=>self.target.mouse_down(x,cx.mods.shift,now),_=>return};cx.invalidate();
    }
    fn drag(&mut self,id:Id,x:f32,_:f32,cx:&mut Cx){
        let now=self.now();match id{SEARCH=>self.search.mouse_drag(x,now),TARGET=>self.target.mouse_drag(x,now),_=>return};cx.invalidate();
    }
    fn release(&mut self,id:Id,_:&mut Cx){match id{SEARCH=>self.search.mouse_up(),TARGET=>self.target.mouse_up(),_=>{}}}
    fn key(&mut self,vk:u32,m:Mods,cx:&mut Cx)->bool{
        if vk==0x1b{cx.close_window();return true}
        let now=self.now();
        match cx.focus{
            Some(SEARCH)=>{let ev=field::key(&mut self.search,cx,vk,m,now);if ev==Ev::Edited{self.refilter()}if ev.used(){cx.invalidate();return true}},
            Some(TARGET)=>{let ev=field::key(&mut self.target,cx,vk,m,now);if ev.used(){cx.invalidate();return true}},
            _=>{}
        }
        false
    }
    fn text(&mut self,s:&str,cx:&mut Cx){
        let now=self.now();
        match cx.focus{Some(SEARCH)=>{field::text(&mut self.search,s,now);self.refilter()},Some(TARGET)=>field::text(&mut self.target,s,now),_=>return};
        cx.invalidate()
    }
    fn message(&mut self,msg:u32,_:usize,_:isize,cx:&mut Cx){
        if msg==COMPLETE{if let Some(s)=self.result.lock().unwrap().take(){self.status=s;self.working=false;}cx.invalidate();}
    }
}

#[cfg(test)]
mod tests{
    use super::*;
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
        let target=d.join("restored.txt");recover(e,&target).unwrap();
        assert_eq!(fs::read(&target).unwrap(),b"old backup");assert_eq!(fs::read(&f).unwrap(),b"old backup");
        fs::write(&target,b"competing").unwrap();assert!(recover(e,&target).is_err());assert_eq!(fs::read(&target).unwrap(),b"competing");
        assert!(recover(e,&root.join("bad.txt")).is_err());
        fs::write(&f,b"changed contents").unwrap();assert!(recover(e,&d.join("new.txt")).is_err());assert!(!d.join("new.txt").exists());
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
    #[test]
    fn original_recovery_only_lists_numbered_slots_and_can_recover_without_plan(){
        let d=scratch("original");let root=d.join(ORIGINAL);fs::create_dir(&root).unwrap();
        fs::write(root.join("0012.file"),b"original").unwrap();fs::write(root.join("unrelated.txt"),b"untouched").unwrap();
        let c=scan(&root).unwrap();assert_eq!(c.entries.len(),1);assert_eq!(c.entries[0].kind,"Retained original");
        recover(&c.entries[0],&d.join("restored.bin")).unwrap();
        assert_eq!(fs::read(d.join("restored.bin")).unwrap(),b"original");
        assert_eq!(fs::read(root.join("0012.file")).unwrap(),b"original");
        fs::remove_dir_all(d).unwrap();
    }
}
