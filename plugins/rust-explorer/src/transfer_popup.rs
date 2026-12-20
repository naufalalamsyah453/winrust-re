//! Hiding the transient window never cancels the transfer.
use std::{sync::{Arc,atomic::Ordering::Relaxed},time::Instant,collections::VecDeque};
use crate::jobs::Progress;
use winrust_ui::{core::App,frame::{Button,Cx,Frame,Id,Mods},gfx::{Align,Canvas,Font,Rect},widgets::{button::{button,Kind},look,field::{self,FieldStyle},field_model::{TextField,Ev}},window::{Options,run}};
pub(crate) const TICK:u32=0x8000+76;
const HIDE:Id=10;const CANCEL:Id=11;const PAUSE:Id=12;const CLEAR_QUEUE:Id=13;const OPEN_QUEUE:Id=14;const QUEUE_BACK:Id=15;const QUEUE_PREV:Id=16;const QUEUE_NEXT:Id=17;
const QUEUE_PAGE_SIZE:usize=3;
/// Explicit clicks reveal the existing window. The delayed automatic request
/// never reopens a popup the user has already hidden.
pub fn show(p:Arc<Progress>){show_impl(p,true)}
pub fn show_automatically(p:Arc<Progress>){show_impl(p,false)}
fn show_impl(p:Arc<Progress>,explicit:bool){
    if p.done.load(Relaxed){return}
    if p.waiting_conflict.load(Relaxed) {
        if explicit {
            let hwnd=p.conflict_hwnd.load(Relaxed);
            if hwnd!=0 {winrust_ui::window::reveal_popup(hwnd);}
        }
        return
    }
    if p.popup_open.swap(true,std::sync::atomic::Ordering::AcqRel){
        if explicit {
            let hwnd=p.popup_hwnd.load(std::sync::atomic::Ordering::Acquire);
            if hwnd!=0 {winrust_ui::window::reveal_popup(hwnd);}
            // A zero HWND here means the initial window is still being created.
        }
        return
    }
    let p2=p.clone();
    if std::thread::Builder::new().name("transfer-popup".into()).spawn(move||{
        if !p2.done.load(Relaxed){
            let _=run(Box::new(Transfer::new(p2.clone())),Options{class:"WinRustTransferPopup",size:(510.0,380.0),icon:0,place_file:None});
        }
        p2.popup_hwnd.store(0,std::sync::atomic::Ordering::Release);
        p2.popup_open.store(false,std::sync::atomic::Ordering::Release);
    }).is_err(){p.popup_open.store(false,std::sync::atomic::Ordering::Release);}
}
struct Transfer{p:Arc<Progress>,last:Instant,bytes:u64,speed:f64,history:VecDeque<f64>,queue_page:Option<usize>}
impl Transfer{
    fn new(p:Arc<Progress>)->Self{let bytes=if p.total_bytes.load(Relaxed)==0 {p.files.load(Relaxed)} else {p.bytes.load(Relaxed)};Self{p,last:Instant::now(),bytes,speed:0.0,history:VecDeque::new(),queue_page:None}}
    fn draw_queue(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>,entries:&[crate::jobs::QueueEntry]){
        let(w,h)=f.size;let count=entries.len();
        let last=count.saturating_sub(1)/QUEUE_PAGE_SIZE;
        let page=self.queue_page.unwrap_or(0).min(last);
        self.queue_page=Some(page);
        c.text_fit("Waiting transfers",Rect::new(20.0,14.0,w-40.0,38.0),Font::new(24.0,600),look::T1,Align::Start);
        c.text_fit(&format!("{count} waiting · the active transfer continues"),Rect::new(20.0,53.0,w-40.0,25.0),look::BODY,look::T2,Align::Start);
        if count==0{
            c.text_fit("No transfers waiting.",Rect::new(20.0,112.0,w-40.0,40.0),look::BODY,look::T2,Align::Center);
        }
        for (i,entry) in entries.iter().skip(page*QUEUE_PAGE_SIZE).take(QUEUE_PAGE_SIZE).enumerate(){
            let y=86.0+i as f32*66.0;
            c.fill(Rect::new(20.0,y,w-40.0,60.0),8.0,look::CARD);
            c.text_fit(&format!("{}. {}: {}",page*QUEUE_PAGE_SIZE+i+1,entry.kind.label(),entry.source),Rect::new(30.0,y+5.0,w-150.0,24.0),look::BODY,look::T1,Align::Start);
            c.text_fit(&format!("To: {}",entry.destination),Rect::new(30.0,y+30.0,w-150.0,24.0),look::BODY,look::T2,Align::Start);
            button(c,f,entry.ticket,Rect::new(w-108.0,y+16.0,78.0,28.0),"Cancel",Kind::Quiet);
        }
        if count>QUEUE_PAGE_SIZE{
            if page>0{button(c,f,QUEUE_PREV,Rect::new(20.0,288.0,90.0,28.0),"Previous",Kind::Quiet);}
            c.text_fit(&format!("Page {} of {}",page+1,last+1),Rect::new(115.0,288.0,w-230.0,28.0),look::BODY,look::T2,Align::Center);
            if page<last{button(c,f,QUEUE_NEXT,Rect::new(w-110.0,288.0,90.0,28.0),"Next",Kind::Quiet);}
        }
        button(c,f,QUEUE_BACK,Rect::new(20.0,h-46.0,100.0,30.0),"Back",Kind::Quiet);
        if count>0{button(c,f,CLEAR_QUEUE,Rect::new(w-152.0,h-46.0,132.0,30.0),"Clear waiting",Kind::Quiet);}
    }
    fn sample(&mut self){
        let b=if self.p.total_bytes.load(Relaxed)==0 {self.p.files.load(Relaxed)} else {self.p.bytes.load(Relaxed)};let now=Instant::now();let dt=now.duration_since(self.last).as_secs_f64().max(0.01);
        let rate=b.saturating_sub(self.bytes) as f64/dt;
        self.speed=if self.p.paused.load(Relaxed){0.0}else{self.speed*0.55+rate*0.45};
        self.last=now;self.bytes=b;self.history.push_back(rate);if self.history.len()>45{self.history.pop_front();}
    }
}
impl App for Transfer{
    fn title(&self)->String{self.p.what.clone()}
    fn popup(&self)->bool{true}
    fn keep_popup_on_close(&self)->bool{!self.p.done.load(Relaxed)}
    fn caption_height(&self)->f32{0.0}
    fn min_size(&self)->(f32,f32){(450.0,380.0)}
    fn start(&mut self,h:isize){self.p.popup_hwnd.store(h,std::sync::atomic::Ordering::Release);winrust_ui::window::post(h,TICK,0,0);}
    fn draw(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>){
        let(w,h)=f.size;c.fill(Rect::new(0.0,0.0,w,h),0.0,look::WELL);
        let entries=crate::jobs::queued_entries();
        if self.queue_page.is_some(){self.draw_queue(c,f,&entries);return}
        let p=&self.p;
        let total=p.total_bytes.load(Relaxed);let b=p.bytes.load(Relaxed);let files=p.files.load(Relaxed);let tf=p.total_files.load(Relaxed);
        let frac=p.fraction();let system=p.system_assisted.load(Relaxed);
        let title=if p.finalizing.load(Relaxed){"Finishing operation…"}else if p.cancel.load(Relaxed){"Cancelling…"}else if p.paused.load(Relaxed){"Paused"}else{p.what.as_str()};
        c.text_fit(title,Rect::new(20.0,14.0,w-40.0,38.0),Font::new(24.0,600),look::T1,Align::Start);
        let queued=entries.len();
        c.text_fit(&p.route.lock().unwrap(),Rect::new(20.0,53.0,w-40.0-if queued>0{142.0}else{0.0},24.0),look::BODY,look::T2,Align::Start);
        if queued>0{button(c,f,OPEN_QUEUE,Rect::new(w-156.0,51.0,136.0,28.0),&format!("Queue ({queued})"),Kind::Quiet);}
        let percent=frac.map_or(if system {"Working…".into()}else{"Preparing…".into()},|n|format!("{:.0}%",n*100.0));
        c.text_fit(&percent,Rect::new(20.0,80.0,w/2.0,36.0),Font::new(28.0,600),look::accent(),Align::Start);
        let rate=if system {"System-assisted".into()}else if total==0 {format!("{:.1} items/s",self.speed)} else {format!("{}/s",crate::size_text(self.speed as u64))};
        c.text_fit(&rate,Rect::new(w/2.0,80.0,w/2.0-20.0,36.0),look::BODY,look::T1,Align::End);
        let track=Rect::new(20.0,125.0,w-40.0,8.0);c.fill(track,4.0,look::T1.alpha(0.12));
        if let Some(n)=frac{c.fill(Rect::new(track.x,track.y,track.w*n as f32,8.0),4.0,look::accent());}
        let graph=Rect::new(20.0,146.0,w-40.0,60.0);c.fill(graph,8.0,look::CARD);
        if system {
            // The shell reports weighted work, not bytes. Never display fake MB/s.
            c.text_fit("Transfer speed unavailable for this operation",graph.inset(12.0),look::BODY,look::T2,Align::Center);
        } else {
            let max=self.history.iter().copied().fold(1.0,f64::max);let bw=graph.w/45.0;
            for(i,v)in self.history.iter().enumerate(){let bh=(graph.h*(*v/max) as f32).max(1.0);c.fill(Rect::new(graph.x+i as f32*bw,graph.y+graph.h-bh,(bw-2.0).max(1.0),bh),1.0,look::accent().alpha(0.65));}
        }
        let remaining=if total==0 {tf.saturating_sub(files)} else {total.saturating_sub(b)};
        let eta=if system {"Estimated progress · cancellation at next system callback".into()}else if remaining>0&&self.speed>0.0&&!p.paused.load(Relaxed){format!("~{} s remaining",(remaining as f64/self.speed).ceil() as u64)}else{"Estimating time…".into()};
        let counts=if system {format!("{} items reported complete",files)}else if total==0 {format!("{} / {} items",files,tf)} else {format!("{} / {} files · {} / {}",files,tf,crate::size_text(b),crate::size_text(total))};
        c.text_fit(&counts,Rect::new(20.0,214.0,w-40.0,25.0),look::BODY,look::T1,Align::Start);
        c.text_fit(&eta,Rect::new(20.0,240.0,w-40.0,25.0),look::BODY,look::T2,Align::Start);
        c.text_fit(&p.current.lock().unwrap(),Rect::new(20.0,266.0,w-40.0,25.0),look::BODY,look::T2,Align::Start);
        if let Some(next)=entries.first(){
            let more=if queued>1{format!(" (+{} more)",queued-1)}else{String::new()};
            c.text_fit(&format!("Next: {}: {}{more}",next.kind.label(),next.source),Rect::new(20.0,292.0,w-40.0-136.0,25.0),look::BODY,look::T2,Align::Start);
            button(c,f,next.ticket,Rect::new(w-156.0,290.0,136.0,28.0),"Skip next",Kind::Quiet);
        }
        button(c,f,HIDE,Rect::new(20.0,h-46.0,90.0,30.0),"Hide",Kind::Quiet);
        if !p.finalizing.load(Relaxed)&&!p.cancel.load(Relaxed){
            if p.pausable.load(Relaxed){button(c,f,PAUSE,Rect::new(w-220.0,h-46.0,95.0,30.0),if p.paused.load(Relaxed){"Resume"}else{"Pause"},Kind::Quiet);}
            button(c,f,CANCEL,Rect::new(w-112.0,h-46.0,92.0,30.0),"Cancel",Kind::Quiet);
        }
    }
    fn click(&mut self,id:Id,_:Button,_:f32,_:f32,cx:&mut Cx){
        match id{HIDE=>cx.close_window(),OPEN_QUEUE=>{self.queue_page=Some(0);},QUEUE_BACK=>{self.queue_page=None;},QUEUE_PREV=>{self.queue_page=self.queue_page.map(|n|n.saturating_sub(1));},QUEUE_NEXT=>{self.queue_page=self.queue_page.map(|n|n.saturating_add(1));},CLEAR_QUEUE=>{crate::jobs::clear_pending();},ticket if ticket>=crate::jobs::QUEUE_TICKET_BASE=>{crate::jobs::skip_ticket(ticket);},CANCEL if !self.p.finalizing.load(Relaxed)=>{self.p.request_cancel();},PAUSE if !self.p.finalizing.load(Relaxed)&&self.p.pausable.load(Relaxed)=>{self.p.toggle_pause();},_=>{}}cx.invalidate();
    }
    fn key(&mut self,vk:u32,_:Mods,cx:&mut Cx)->bool{if vk==0x1b{if self.queue_page.take().is_some(){cx.invalidate();}else{cx.close_window();}true}else{false}}
    fn message(&mut self,msg:u32,_:usize,_:isize,cx:&mut Cx){
        if msg==TICK{
            if self.p.done.load(Relaxed){cx.close_window()}
            else {
                self.sample(); // preserve speed history even while hidden
                let hwnd=self.p.popup_hwnd.load(Relaxed);
                if hwnd!=0 && unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(hwnd as _)!=0 } {cx.invalidate();}
            }
        }
    }
}

/// Choices refer to top-level selected items, not every nested file. Folder
/// replacement/merge is deliberately not an unattended destructive operation.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum ConflictChoice { Cancel, KeepBoth, Skip, SystemReview, ReplaceBackup }

const KEEP_BOTH:Id=31;
const SKIP_CONFLICTS:Id=32;
const REVIEW_SYSTEM:Id=33;
const CANCEL_CONFLICT:Id=34;
const REPLACE_BACKUP:Id=35;

/// Runs on the file job's worker, never the file manager's UI thread.
/// Closing it, clicking outside, Esc, a creation failure, or a cancelled
/// progress job all leave the default answer at Cancel.
pub(crate) fn ask_conflict(p:Arc<Progress>,count:usize,total:usize,to:std::path::PathBuf,replace:bool,cross_volume:bool)->ConflictChoice {
    if p.cancelled(){return ConflictChoice::Cancel}
    p.waiting_conflict.store(true,Relaxed);
    let answer=Arc::new(std::sync::Mutex::new(ConflictChoice::Cancel));
    let _=run(Box::new(ConflictPrompt{p:p.clone(),answer:answer.clone(),count,total,to,replace,cross_volume}),Options{
        class:"WinRustFileConflict",size:(560.0,if replace {330.0}else{285.0}),icon:0,place_file:None
    });
    p.conflict_hwnd.store(0,Relaxed);
    p.waiting_conflict.store(false,Relaxed);
    if p.cancelled(){return ConflictChoice::Cancel}
    let choice=*answer.lock().unwrap();
    choice
}

struct ConflictPrompt {
    p:Arc<Progress>,
    answer:Arc<std::sync::Mutex<ConflictChoice>>,
    count:usize,
    total:usize,
    to:std::path::PathBuf,
    replace:bool,
    cross_volume:bool,
}
impl App for ConflictPrompt {
    fn title(&self)->String{"File name conflict".into()}
    fn popup(&self)->bool{true}
    fn caption_height(&self)->f32{0.0}
    fn min_size(&self)->(f32,f32){(520.0,if self.replace {330.0}else{285.0})}
    fn start(&mut self,h:isize){
        self.p.conflict_hwnd.store(h,Relaxed);
        winrust_ui::window::post(h,TICK,0,0);
    }
    fn draw(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>){
        let(w,h)=f.size;
        c.fill(Rect::new(0.0,0.0,w,h),0.0,look::WELL);
        c.text_fit("Items have the same name",Rect::new(20.0,14.0,w-40.0,37.0),Font::new(23.0,600),look::T1,Align::Start);
        c.text_fit(&format!("{} of {} selected items have a conflicting name.",self.count,self.total),Rect::new(20.0,56.0,w-40.0,27.0),look::BODY,look::T1,Align::Start);
        c.text_fit(&self.to.display().to_string(),Rect::new(20.0,84.0,w-40.0,26.0),look::BODY,look::T2,Align::Start);
        c.text_fit(if self.cross_volume{"Cross-volume replacement keeps originals on the source drive."}else{"Keep both uses a new name; Skip leaves existing items as they are."},Rect::new(20.0,122.0,w-40.0,25.0),look::BODY,look::T2,Align::Start);
        c.text_fit(if self.cross_volume{"Source space is not freed. Use Windows review for a normal move."}else{"Windows review opens system confirmation for individual items."},Rect::new(20.0,151.0,w-40.0,25.0),look::BODY,look::T2,Align::Start);
        let bw=(w-50.0)/2.0;
        let first=if self.replace {h-132.0}else{h-88.0};
        button(c,f,KEEP_BOTH,Rect::new(20.0,first,bw,32.0),"Keep both",Kind::Accent);
        button(c,f,SKIP_CONFLICTS,Rect::new(30.0+bw,first,bw,32.0),"Skip conflicts",Kind::Quiet);
        if self.replace {
            button(c,f,REPLACE_BACKUP,Rect::new(20.0,h-88.0,bw,32.0),if self.cross_volume{"Move (keep both backups)"}else{"Replace (keep backups)"},Kind::Quiet);
            button(c,f,REVIEW_SYSTEM,Rect::new(30.0+bw,h-88.0,bw,32.0),"Windows review…",Kind::Quiet);
            c.text_fit(if self.cross_volume{"Both drives keep recovery files."}else{"Previous destinations kept in recovery."},Rect::new(20.0,h-46.0,bw,32.0),look::BODY,look::T2,Align::Start);
        }else{
            button(c,f,REVIEW_SYSTEM,Rect::new(20.0,h-46.0,bw,32.0),"Review replacement…",Kind::Quiet);
        }
        button(c,f,CANCEL_CONFLICT,Rect::new(30.0+bw,h-46.0,bw,32.0),"Cancel",Kind::Quiet);
    }
    fn click(&mut self,id:Id,_:Button,_:f32,_:f32,cx:&mut Cx){
        let choice=match id {
            KEEP_BOTH=>ConflictChoice::KeepBoth,
            SKIP_CONFLICTS=>ConflictChoice::Skip,
            REVIEW_SYSTEM=>ConflictChoice::SystemReview,
            REPLACE_BACKUP if self.replace=>ConflictChoice::ReplaceBackup,
            CANCEL_CONFLICT=>ConflictChoice::Cancel,
            _=>return,
        };
        if !self.p.cancelled(){*self.answer.lock().unwrap()=choice;}
        cx.close_window();
    }
    fn key(&mut self,vk:u32,_:Mods,cx:&mut Cx)->bool{
        if vk==0x1b{cx.close_window();true}else{false}
    }
    fn message(&mut self,msg:u32,_:usize,_:isize,cx:&mut Cx){
        if msg==TICK && self.p.cancelled(){cx.close_window();}
    }
}

/// The merge prompt shows exact nested conflicts. Every conflict defaults
/// to keeping the existing file; choosing Merge is an explicit decision.
#[derive(Clone,Debug)]
pub(crate) struct MergeConflict{
    pub relative:String,
    pub incoming_size:u64,
    pub existing_size:u64,
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub(crate) enum MergeChoice{Cancel,KeepBoth,SystemReview,Merge(Vec<bool>)}
const MERGE_ACCEPT:Id=40;
const MERGE_KEEP_FOLDER:Id=41;
const MERGE_SYSTEM:Id=42;
const MERGE_CANCEL:Id=43;
const MERGE_PREV:Id=44;
const MERGE_NEXT:Id=45;
const MERGE_KEEP_ALL:Id=46;
const MERGE_REPLACE_ALL:Id=47;
const MERGE_ROW:Id=50;
const MERGE_SEARCH:Id=56;
const MERGE_SEARCH_CLEAR:Id=57;
const MERGE_FIRST:Id=58;
const MERGE_LAST:Id=59;
const MERGE_ROWS:usize=5;
// Indices always refer to the complete, stable conflict list. Filtering
// changes visibility only; it never discards a previously made choice.
fn matching_conflicts(conflicts:&[MergeConflict],query:&str)->Vec<usize>{
    let query=query.trim().replace('/',"\\").to_lowercase();
    conflicts.iter().enumerate().filter_map(|(i,c)|
        (query.is_empty()||c.relative.replace('/',"\\").to_lowercase().contains(&query)).then_some(i)).collect()
}

pub(crate) fn ask_merge(p:Arc<Progress>,target:std::path::PathBuf,files:usize,dirs:usize,conflicts:Vec<MergeConflict>,moving:bool,cross_volume:bool)->MergeChoice{
    if p.cancelled(){return MergeChoice::Cancel}
    p.waiting_conflict.store(true,Relaxed);
    let answer=Arc::new(std::sync::Mutex::new(MergeChoice::Cancel));
    let replace=vec![false;conflicts.len()];
    let filtered=(0..conflicts.len()).collect();
    let _=run(Box::new(MergePrompt{p:p.clone(),answer:answer.clone(),target,files,dirs,conflicts,replace,page:0,moving,cross_volume,search:TextField::new(),filtered,clock:(0,Instant::now())}),
        Options{class:"WinRustFolderMerge",size:(720.0,520.0),icon:0,place_file:None});
    p.conflict_hwnd.store(0,Relaxed);
    p.waiting_conflict.store(false,Relaxed);
    if p.cancelled(){return MergeChoice::Cancel}
    let result=answer.lock().unwrap().clone();
    result
}

struct MergePrompt{
    p:Arc<Progress>,
    answer:Arc<std::sync::Mutex<MergeChoice>>,
    target:std::path::PathBuf,
    files:usize,
    dirs:usize,
    conflicts:Vec<MergeConflict>,
    replace:Vec<bool>,
    page:usize,
    moving:bool,
    cross_volume:bool,
    search:TextField,
    filtered:Vec<usize>,
    clock:(u64,Instant),
}
impl MergePrompt{
    fn pages(&self)->usize{self.filtered.len().div_ceil(MERGE_ROWS).max(1)}
    fn now(&self)->u64{self.clock.0.saturating_add(self.clock.1.elapsed().as_millis() as u64)}
    fn refilter(&mut self){
        self.filtered=matching_conflicts(&self.conflicts,&self.search.text);
        self.page=0;
    }
    fn apply_visible(&mut self,value:bool){
        for &i in &self.filtered{self.replace[i]=value;}
    }
    fn respond(&self,answer:MergeChoice,cx:&mut Cx){
        if !self.p.cancelled(){*self.answer.lock().unwrap()=answer;}
        cx.close_window();
    }
}
impl App for MergePrompt{
    fn title(&self)->String{if self.moving{"Move and merge folders"}else{"Copy and merge folders"}.into()}
    fn popup(&self)->bool{true}
    fn caption_height(&self)->f32{0.0}
    fn min_size(&self)->(f32,f32){(680.0,520.0)}
    fn start(&mut self,h:isize){
        self.p.conflict_hwnd.store(h,Relaxed);
        winrust_ui::window::post(h,TICK,0,0);
    }
    fn draw(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>){
        let(w,h)=f.size;
        c.fill(Rect::new(0.0,0.0,w,h),0.0,look::WELL);
        self.clock=(f.now,Instant::now());
        c.text_fit(if self.moving{"Move and merge folders"}else{"Copy and merge folders"},Rect::new(20.0,10.0,w-40.0,38.0),Font::new(23.0,600),look::T1,Align::Start);
        c.text_fit(&self.target.display().to_string(),Rect::new(20.0,50.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);
        c.text_fit(&format!("{} new files · {} new folders · {} conflicting files",self.files.saturating_sub(self.conflicts.len()),self.dirs,self.conflicts.len()),
            Rect::new(20.0,75.0,w-40.0,25.0),look::BODY,look::T1,Align::Start);
        if self.conflicts.is_empty(){
            c.text_fit("No nested file conflicts. Existing files stay unchanged.",Rect::new(20.0,119.0,w-40.0,34.0),look::BODY,look::T2,Align::Start);
        }else{
            field::field_with(c,f,MERGE_SEARCH,Rect::new(20.0,106.0,w-40.0,32.0),&mut self.search,"Find conflicting file or folder…",&FieldStyle::SEARCH);
            let filtering=!self.search.text.trim().is_empty();
            if !self.filtered.is_empty(){
                button(c,f,MERGE_KEEP_ALL,Rect::new(20.0,147.0,150.0,29.0),if filtering{"Keep matches"}else{"Keep all existing"},Kind::Quiet);
                button(c,f,MERGE_REPLACE_ALL,Rect::new(180.0,147.0,150.0,29.0),if filtering{"Replace matches"}else{"Replace all conflicts"},Kind::Quiet);
            }
            let selection=self.replace.iter().filter(|&&v|v).count();
            c.text_fit(&format!("{selection} selected in all conflicts"),Rect::new(340.0,147.0,w-360.0,29.0),look::BODY,look::T2,Align::End);
            if self.filtered.is_empty(){
                c.text_fit("No matching conflicts.",Rect::new(20.0,190.0,w-40.0,34.0),look::BODY,look::T2,Align::Start);
            }
            for (row,&i) in self.filtered.iter().skip(self.page*MERGE_ROWS).take(MERGE_ROWS).enumerate(){
                let conflict=&self.conflicts[i];
                let y=186.0+row as f32*44.0;
                c.fill(Rect::new(20.0,y,w-40.0,41.0),6.0,look::CARD);
                c.text_fit(&conflict.relative,Rect::new(29.0,y+1.0,w-193.0,20.0),look::BODY,look::T1,Align::Start);
                c.text_fit(&format!("Incoming {} · existing {}",crate::size_text(conflict.incoming_size),crate::size_text(conflict.existing_size)),
                    Rect::new(29.0,y+21.0,w-193.0,18.0),look::BODY,look::T2,Align::Start);
                button(c,f,MERGE_ROW+row as Id,Rect::new(w-147.0,y+5.0,118.0,31.0),
                    if self.replace[i]{"Replace"}else{"Keep existing"},Kind::Quiet);
            }
            let y=409.0;
            if self.page>0{
                button(c,f,MERGE_FIRST,Rect::new(20.0,y,65.0,28.0),"First",Kind::Quiet);
                button(c,f,MERGE_PREV,Rect::new(90.0,y,82.0,28.0),"Previous",Kind::Quiet);
            }
            if self.page+1<self.pages(){
                button(c,f,MERGE_NEXT,Rect::new(w-172.0,y,82.0,28.0),"Next",Kind::Quiet);
                button(c,f,MERGE_LAST,Rect::new(w-85.0,y,65.0,28.0),"Last",Kind::Quiet);
            }
            c.text_fit(&format!("{} matches · Page {} of {}",self.filtered.len(),self.page+1,self.pages()),Rect::new(178.0,y,w-356.0,28.0),look::BODY,look::T2,Align::Center);
        }
        if self.cross_volume{
            c.text_fit("Selected originals are retained in source recovery; skipped files stay.",Rect::new(20.0,h-80.0,w-40.0,18.0),look::BODY,look::T2,Align::Start);
            c.text_fit("Source disk space is not freed. Windows review offers a normal move.",Rect::new(20.0,h-61.0,w-40.0,18.0),look::BODY,look::T2,Align::Start);
        }else{
            c.text_fit(if self.moving{"Replaced files are backed up. Skipped files stay at the source."}else{"Replaced files are backed up. The source folder is not modified."},Rect::new(20.0,h-76.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);
        }
        let bw=(w-70.0)/4.0;
        for (i,(id,label,kind)) in [(MERGE_KEEP_FOLDER,"Keep both folders",Kind::Quiet),(MERGE_SYSTEM,"Windows review…",Kind::Quiet),(MERGE_CANCEL,"Cancel",Kind::Quiet),(MERGE_ACCEPT,if self.moving{"Move selected"}else{"Merge selected"},Kind::Accent)].into_iter().enumerate(){
            button(c,f,id,Rect::new(20.0+(bw+10.0)*i as f32,h-42.0,bw,32.0),label,kind);
        }
    }
    fn click(&mut self,id:Id,_:Button,_:f32,_:f32,cx:&mut Cx){
        match id{
            MERGE_PREV=>self.page=self.page.saturating_sub(1),
            MERGE_NEXT=>self.page=(self.page+1).min(self.pages()-1),
            MERGE_FIRST=>self.page=0,
            MERGE_LAST=>self.page=self.pages()-1,
            MERGE_SEARCH_CLEAR=>{self.search.set_text("");self.refilter();cx.focus(MERGE_SEARCH);}
            MERGE_KEEP_ALL=>self.apply_visible(false),
            MERGE_REPLACE_ALL=>self.apply_visible(true),
            MERGE_ACCEPT=>self.respond(MergeChoice::Merge(self.replace.clone()),cx),
            MERGE_KEEP_FOLDER=>self.respond(MergeChoice::KeepBoth,cx),
            MERGE_SYSTEM=>self.respond(MergeChoice::SystemReview,cx),
            MERGE_CANCEL=>self.respond(MergeChoice::Cancel,cx),
            id if (MERGE_ROW..MERGE_ROW+MERGE_ROWS as Id).contains(&id)=>{
                if let Some(&i)=self.filtered.get(self.page*MERGE_ROWS+(id-MERGE_ROW)as usize){self.replace[i]=!self.replace[i];}
            }
            _=>return,
        }
        cx.invalidate();
    }
    fn down(&mut self,id:Id,_:Button,x:f32,_:f32,cx:&mut Cx){
        if id==MERGE_SEARCH{let now=self.now();self.search.mouse_down(x,cx.mods.shift,now);cx.invalidate();}
    }
    fn drag(&mut self,id:Id,x:f32,_:f32,cx:&mut Cx){
        if id==MERGE_SEARCH{let now=self.now();self.search.mouse_drag(x,now);cx.invalidate();}
    }
    fn release(&mut self,id:Id,_:&mut Cx){if id==MERGE_SEARCH{self.search.mouse_up();}}
    fn key(&mut self,vk:u32,m:Mods,cx:&mut Cx)->bool{
        if vk==0x1b{cx.close_window();return true}
        if m.ctrl&&vk==0x46&&!self.conflicts.is_empty(){cx.focus(MERGE_SEARCH);return true}
        if cx.focus==Some(MERGE_SEARCH){
            let now=self.now();
            let ev=field::key(&mut self.search,cx,vk,m,now);
            if ev==Ev::Edited{self.refilter();}
            if ev.used(){cx.invalidate();return true}
        }
        match vk{
            0x21=>self.page=self.page.saturating_sub(10),
            0x22=>self.page=(self.page+10).min(self.pages()-1),
            _=>return false,
        }
        cx.invalidate();true
    }
    fn text(&mut self,s:&str,cx:&mut Cx){
        if cx.focus==Some(MERGE_SEARCH){
            let now=self.now();field::text(&mut self.search,s,now);self.refilter();cx.invalidate();
        }
    }
    fn message(&mut self,msg:u32,_:usize,_:isize,cx:&mut Cx){if msg==TICK&&self.p.cancelled(){cx.close_window();}}
}

const CONFIRM:Id=21;
const DISMISS:Id=22;
static ASKING:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);

/// A single WinRust popup, with no Explorer confirmation or destructive action
/// until the user explicitly chooses the action button.
pub fn ask_delete(owner:isize, paths:Vec<std::path::PathBuf>, permanent:bool){
    if paths.is_empty()||ASKING.swap(true,Relaxed){return}
    let queue_review=!permanent&&crate::jobs::busy();
    if std::thread::Builder::new().name("delete-confirmation".into()).spawn(move||{
        let _=run(Box::new(DeleteConfirm{owner,paths,permanent,busy:false,queue_review}),Options{class:"WinRustDeleteConfirmation",size:(440.0,210.0),icon:0,place_file:None});
        ASKING.store(false,Relaxed);
    }).is_err(){ASKING.store(false,Relaxed);}
}
struct DeleteConfirm{owner:isize,paths:Vec<std::path::PathBuf>,permanent:bool,busy:bool,queue_review:bool}
impl App for DeleteConfirm{
    fn title(&self)->String{"Delete items".into()}
    fn popup(&self)->bool{true}
    fn caption_height(&self)->f32{0.0}
    fn min_size(&self)->(f32,f32){(420.0,210.0)}
    fn draw(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>){
        let(w,h)=f.size;
        c.fill(Rect::new(0.0,0.0,w,h),0.0,look::WELL);
        let waiting=self.queue_review||(!self.permanent&&crate::jobs::busy());
        let title=if self.permanent{"Delete permanently?"}else if waiting{"Queue recycle review?"}else{"Move to Recycle Bin?"};
        c.text_fit(title,Rect::new(20.0,14.0,w-40.0,35.0),Font::new(22.0,600),look::T1,Align::Start);
        let subject=if let [p]=self.paths.as_slice(){p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned()}else{format!("{} selected items",self.paths.len())};
        c.text_fit(&subject,Rect::new(20.0,54.0,w-40.0,28.0),look::BODY,look::T1,Align::Start);
        let body=if self.busy&&waiting{"Queue unavailable or file not supported."}else if self.busy{"Another file operation is running. Try again."}else if self.permanent{"This action cannot be undone."}else if waiting{"Review the selection again when its turn arrives."}else{"You can restore these items from the Recycle Bin."};
        c.text_fit(body,Rect::new(20.0,90.0,w-40.0,28.0),look::BODY,look::T2,Align::Start);
        button(c,f,DISMISS,Rect::new(w-220.0,h-50.0,90.0,32.0),"Cancel",Kind::Quiet);
        if self.busy&&waiting{c.text_fit("Up to 32 ordinary local NTFS files.",Rect::new(20.0,119.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);}
        button(c,f,CONFIRM,Rect::new(w-120.0,h-50.0,100.0,32.0),if self.permanent{"Delete"}else if waiting{"Queue review"}else{"Recycle"},if waiting{Kind::Accent}else{Kind::Danger});
    }
    fn click(&mut self,id:Id,b:Button,_:f32,_:f32,cx:&mut Cx){
        if !matches!(b,Button::Left){return}
        match id{
            DISMISS=>cx.close_window(),
            CONFIRM=>{
                self.queue_review=self.queue_review||(!self.permanent&&crate::jobs::busy());
                let accepted=if self.queue_review{
                    crate::jobs::queue_recycle(self.owner,&self.paths)
                }else{crate::jobs::delete(self.owner,self.paths.clone(),self.permanent)};
                if accepted{cx.close_window()}else{self.busy=true;cx.invalidate();}
            },
            _=>{}
        }
    }
    fn key(&mut self,vk:u32,_:Mods,cx:&mut Cx)->bool{if vk==0x1b{cx.close_window();true}else{false}}
}

const RECYCLE_PREV:Id=61;
const RECYCLE_NEXT:Id=62;
const RECYCLE_COPY_PATHS:Id=63;
const RECYCLE_REVIEW_PAGE:usize=4;
/// The review is an immutable list. Require a visit to each page before
/// activating the destructive action; stale/out-of-range arrow clicks
/// cannot skip pages or turn into confirmation.
fn reviewable_recycle_path(path:&std::path::Path)->Option<&str>{
    path.to_str().filter(|name|!name.chars().any(|ch|ch.is_control()||matches!(ch,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')))
}
struct RecycleReviewPages{count:usize,page:usize,seen:u32,fitted:bool}
impl RecycleReviewPages{
    fn new(count:usize)->Self{Self{count,page:0,seen:0,fitted:false}}
    fn pages(&self)->usize{self.count.div_ceil(RECYCLE_REVIEW_PAGE).max(1)}
    fn visit(&mut self,fitted:bool){self.fitted=fitted;if fitted{self.seen|=1u32<<self.page;}else{self.seen&=!(1u32<<self.page);}}
    fn can_confirm(&self)->bool{self.fitted&&self.count>0&&self.seen==((1u32<<self.pages())-1)}
    fn next(&mut self){let page=(self.page+1).min(self.pages()-1);if page!=self.page{self.page=page;self.fitted=false;}}
    fn previous(&mut self){let page=self.page.saturating_sub(1);if page!=self.page{self.page=page;self.fitted=false;}}
    fn range(&self)->std::ops::Range<usize>{let start=self.page*RECYCLE_REVIEW_PAGE;start..(start+RECYCLE_REVIEW_PAGE).min(self.count)}
}

/// Reuse the progress job's review-window tracking: clicking its status bar
/// reveals the pending confirmation, not a competing progress window.
pub(crate) fn ask_queued_recycle(owner:isize,p:Arc<Progress>,items:Vec<(std::path::PathBuf,u64)>)->bool{
    if items.is_empty()||items.len()>crate::jobs::QUEUED_RECYCLE_LIMIT||p.cancelled()||unsafe{windows_sys::Win32::UI::WindowsAndMessaging::IsWindow(owner as _)}==0{return false}
    p.waiting_conflict.store(true,Relaxed);
    let answer=Arc::new(std::sync::atomic::AtomicBool::new(false));
    let pages=RecycleReviewPages::new(items.len());
    let size=if items.len()==1{(650.0,270.0)}else{(690.0,390.0)};
    let _=run(Box::new(QueuedRecycleReview{owner,p:p.clone(),answer:answer.clone(),items,pages}),Options{
        class:"WinRustQueuedRecycleReview",size,icon:0,place_file:None
    });
    p.conflict_hwnd.store(0,Relaxed);
    p.waiting_conflict.store(false,Relaxed);
    answer.load(Relaxed)&&!p.cancelled()&&unsafe{windows_sys::Win32::UI::WindowsAndMessaging::IsWindow(owner as _)}!=0
}
struct QueuedRecycleReview{
    owner:isize,p:Arc<Progress>,answer:Arc<std::sync::atomic::AtomicBool>,
    items:Vec<(std::path::PathBuf,u64)>,pages:RecycleReviewPages,
}
impl App for QueuedRecycleReview{
    fn title(&self)->String{"Review queued recycle".into()}
    fn popup(&self)->bool{true}
    fn caption_height(&self)->f32{0.0}
    fn min_size(&self)->(f32,f32){if self.items.len()==1{(560.0,270.0)}else{(610.0,390.0)}}
    fn start(&mut self,h:isize){self.p.conflict_hwnd.store(h,Relaxed);winrust_ui::window::post(h,TICK,0,0);}
    fn draw(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>){
        let(w,h)=f.size;c.fill(Rect::new(0.0,0.0,w,h),0.0,look::WELL);
        let count=self.items.len();
        let (source,size)=&self.items[0];
        let parent=source.parent().map_or_else(String::new,|p|p.display().to_string());
        let title=if count==1{"Move waiting file to Recycle Bin?".into()}else{format!("Move {count} waiting files to Recycle Bin?")};
        c.text_fit(&title,Rect::new(20.0,14.0,w-40.0,37.0),Font::new(23.0,600),look::T1,Align::Start);
        if count==1{
            let leaf=source.file_name().unwrap_or(source.as_os_str()).to_string_lossy();
            self.pages.visit(reviewable_recycle_path(source).is_some()&&c.measure(&leaf,look::BODY)<=w-40.0&&c.measure(&parent,look::BODY)<=w-40.0);
            c.text_fit(&leaf,Rect::new(20.0,58.0,w-40.0,27.0),look::BODY,look::T1,Align::Start);
            c.text_fit(&parent,Rect::new(20.0,86.0,w-40.0,26.0),look::BODY,look::T2,Align::Start);
            c.text_fit(&format!("Size: {}",crate::size_text(*size)),Rect::new(20.0,115.0,w-40.0,25.0),look::BODY,look::T2,Align::Start);
            c.text_fit(if self.pages.fitted{"Nothing has been recycled yet. Confirm to continue."}else{"Complete path must fit and contain no hidden direction marks."},Rect::new(20.0,148.0,w-40.0,25.0),look::BODY,look::T1,Align::Start);
            c.text_fit("Cancel any Windows warning about permanent deletion.",Rect::new(20.0,176.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);
        }else{
            let total=self.items.iter().fold(0u64,|sum,(_,size)|sum.saturating_add(*size));
            let path_font=Font::new(12.0,400);
            let fitted=self.pages.range().all(|index|reviewable_recycle_path(&self.items[index].0).is_some_and(|path|c.measure(&format!("{}. {path}",index+1),path_font)<=w-180.0));
            self.pages.visit(fitted);
            c.text_fit("Review each complete source path",Rect::new(20.0,54.0,w-40.0,26.0),look::BODY,look::T2,Align::Start);
            c.text_fit(&format!("{count} regular files · {}",crate::size_text(total)),Rect::new(20.0,82.0,w-40.0,25.0),look::BODY,look::T1,Align::Start);
            c.fill(Rect::new(20.0,110.0,w-40.0,112.0),8.0,look::CARD);
            for (row,index) in self.pages.range().enumerate(){
                let (file,size)=&self.items[index];
                let y=112.0+row as f32*27.0;
                c.text_fit(&format!("{}. {}",index+1,file.display()),Rect::new(30.0,y,w-180.0,26.0),path_font,look::T1,Align::Start);
                c.text_fit(&crate::size_text(*size),Rect::new(w-140.0,y,110.0,26.0),look::BODY,look::T2,Align::End);
            }
            if self.pages.page>0{button(c,f,RECYCLE_PREV,Rect::new(20.0,230.0,98.0,28.0),"Previous",Kind::Quiet);}
            c.text_fit(&format!("Page {} of {}",self.pages.page+1,self.pages.pages()),Rect::new(120.0,230.0,w-240.0,28.0),look::BODY,look::T2,Align::Center);
            if self.pages.page+1<self.pages.pages(){button(c,f,RECYCLE_NEXT,Rect::new(w-118.0,230.0,98.0,28.0),"Next",Kind::Quiet);}
            let guidance=if !self.pages.fitted{"Paths must fit and contain no hidden direction marks."}else if self.pages.can_confirm(){"Nothing has been recycled yet. Confirm to continue."}else{"Review every page to enable Recycle all."};
            c.text_fit(guidance,Rect::new(20.0,263.0,w-40.0,25.0),look::BODY,look::T1,Align::Start);
            c.text_fit("Cancel any Windows warning about permanent deletion.",Rect::new(20.0,291.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);
        }
        button(c,f,RECYCLE_COPY_PATHS,Rect::new(20.0,h-48.0,110.0,30.0),"Copy paths",Kind::Quiet);
        button(c,f,DISMISS,Rect::new(w-240.0,h-48.0,100.0,30.0),"Cancel",Kind::Quiet);
        if self.pages.can_confirm(){button(c,f,CONFIRM,Rect::new(w-130.0,h-48.0,110.0,30.0),if count==1{"Recycle"}else{"Recycle all"},Kind::Danger);}
    }
    fn click(&mut self,id:Id,b:Button,_:f32,_:f32,cx:&mut Cx){
        if !matches!(b,Button::Left){return}
        match id{
            DISMISS=>cx.close_window(),
            RECYCLE_PREV=>{self.pages.previous();cx.invalidate();},
            RECYCLE_NEXT=>{self.pages.next();cx.invalidate();},
            RECYCLE_COPY_PATHS=>cx.set_clipboard_text(self.items.iter().map(|(path,_)|path.display().to_string()).collect::<Vec<_>>().join("\r\n")),
            CONFIRM if self.pages.can_confirm()=>{if !self.p.cancelled()&&unsafe{windows_sys::Win32::UI::WindowsAndMessaging::IsWindow(self.owner as _)}!=0{self.answer.store(true,Relaxed);}cx.close_window()},
            _=>{}
        }
    }
    fn key(&mut self,vk:u32,_:Mods,cx:&mut Cx)->bool{
        match vk{
            0x1b=>{cx.close_window();true},
            0x25=>{self.pages.previous();cx.invalidate();true},
            0x27=>{self.pages.next();cx.invalidate();true},
            _=>false
        }
    }
    fn message(&mut self,msg:u32,_:usize,_:isize,cx:&mut Cx){
        if msg==TICK&&(self.p.cancelled()||unsafe{windows_sys::Win32::UI::WindowsAndMessaging::IsWindow(self.owner as _)}==0){cx.close_window()}
    }
}

pub fn job_error(message:String){
    let _=std::thread::Builder::new().name("file-operation-error".into()).spawn(move||{
        let _=run(Box::new(JobError{message}),Options{class:"WinRustFileOperationError",size:(560.0,300.0),icon:0,place_file:None});
    });
}
struct JobError{message:String}
impl App for JobError{
    fn title(&self)->String{"File operation".into()}
    fn popup(&self)->bool{true}
    fn caption_height(&self)->f32{0.0}
    fn min_size(&self)->(f32,f32){(480.0,300.0)}
    fn draw(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>){
        let(w,h)=f.size;
        c.fill(Rect::new(0.0,0.0,w,h),0.0,look::WELL);
        c.text_fit("File operation incomplete",Rect::new(20.0,14.0,w-40.0,35.0),Font::new(22.0,600),look::T1,Align::Start);
        let mut lines=self.message.lines();
        for i in 0..7 {if let Some(line)=lines.next(){c.text_fit(line,Rect::new(20.0,58.0+i as f32*24.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);}}
        if lines.next().is_some(){c.text_fit("Additional items failed.",Rect::new(20.0,228.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);}
        button(c,f,DISMISS,Rect::new(w-120.0,h-40.0,100.0,30.0),"Close",Kind::Accent);
    }
    fn click(&mut self,id:Id,_:Button,_:f32,_:f32,cx:&mut Cx){if id==DISMISS{cx.close_window()}}
    fn key(&mut self,vk:u32,_:Mods,cx:&mut Cx)->bool{if vk==0x1b{cx.close_window();true}else{false}}
}


#[cfg(test)]
mod merge_filter_tests{
    use super::*;
    #[test]
    fn multi_folder_recycle_review_requires_full_paths_and_current_layout(){
        let mut pages=RecycleReviewPages::new(crate::jobs::QUEUED_RECYCLE_LIMIT);
        assert_eq!(pages.pages(),8);
        for i in 0..pages.pages(){pages.visit(i!=3);if i+1<pages.pages(){pages.next();}}
        assert!(!pages.can_confirm());
        for _ in 0..4{pages.previous();}
        assert_eq!(pages.page,3);assert!(!pages.can_confirm());
        pages.visit(true);assert!(pages.can_confirm());
        pages.next();assert!(!pages.can_confirm());
        pages.visit(false);assert!(!pages.can_confirm());
        pages.visit(true);assert!(pages.can_confirm());
    }

    #[test]
    fn recycle_review_requires_each_page_and_clamps_navigation(){
        let mut pages=RecycleReviewPages::new(16);
        assert!(!pages.can_confirm());
        pages.previous();assert_eq!(pages.range(),0..4);
        pages.visit(true);assert!(!pages.can_confirm());
        pages.next();pages.next();pages.visit(true); // skipping page 2 cannot confirm
        pages.next();pages.next();pages.visit(true);assert_eq!(pages.range(),12..16);
        assert!(!pages.can_confirm());
        pages.previous();pages.previous();assert_eq!(pages.range(),4..8);
        pages.visit(true);assert!(pages.can_confirm());
        let mut single=RecycleReviewPages::new(1);single.visit(true);assert!(single.can_confirm());
        let mut short=RecycleReviewPages::new(5);short.visit(true);short.next();assert_eq!(short.range(),4..5);
        assert!(!short.can_confirm());short.visit(true);assert!(short.can_confirm());
    }
    #[test]
    fn large_conflict_filter_preserves_stable_indices_and_matches_paths(){
        let conflicts:Vec<_>=(0..42_807).map(|i|MergeConflict{
            relative:format!("Folder-{}/File-{i}.txt",i%100),incoming_size:1,existing_size:2,
        }).collect();
        assert_eq!(matching_conflicts(&conflicts,"").len(),42_807);
        assert_eq!(matching_conflicts(&conflicts,"folder-42\\file-42.txt"),vec![42]);
        assert_eq!(matching_conflicts(&conflicts," FOLDER-42/File-42842.txt "),Vec::<usize>::new());
        assert_eq!(matching_conflicts(&conflicts," FOLDER-42/File-42442.txt "),vec![42_442]);
        assert!(matching_conflicts(&conflicts,"not-present").is_empty());
    }
}
