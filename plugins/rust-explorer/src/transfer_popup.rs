//! Hiding the transient window never cancels the transfer.
use std::{sync::{Arc,atomic::Ordering::Relaxed},time::Instant,collections::VecDeque};
use crate::jobs::Progress;
use winrust_ui::{core::App,frame::{Button,Cx,Frame,Id,Mods},gfx::{Align,Canvas,Font,Rect},widgets::{button::{button,Kind},look},window::{Options,run}};
pub(crate) const TICK:u32=0x8000+76;
const HIDE:Id=10;const CANCEL:Id=11;const PAUSE:Id=12;
pub fn show(p:Arc<Progress>){
    if p.done.load(Relaxed)||p.popup_open.swap(true,Relaxed){return}
    let p2=p.clone();
    if std::thread::Builder::new().name("transfer-popup".into()).spawn(move||{
        if !p2.done.load(Relaxed){
            let _=run(Box::new(Transfer::new(p2.clone())),Options{class:"WinRustTransferPopup",size:(510.0,350.0),icon:0,place_file:None});
        }
        p2.popup_hwnd.store(0,Relaxed);p2.popup_open.store(false,Relaxed);
    }).is_err(){p.popup_open.store(false,Relaxed);}
}
struct Transfer{p:Arc<Progress>,last:Instant,bytes:u64,speed:f64,history:VecDeque<f64>}
impl Transfer{
    fn new(p:Arc<Progress>)->Self{let bytes=p.bytes.load(Relaxed);Self{p,last:Instant::now(),bytes,speed:0.0,history:VecDeque::new()}}
    fn sample(&mut self){
        let b=self.p.bytes.load(Relaxed);let now=Instant::now();let dt=now.duration_since(self.last).as_secs_f64().max(0.01);
        let rate=b.saturating_sub(self.bytes) as f64/dt;
        self.speed=if self.p.paused.load(Relaxed){0.0}else{self.speed*0.55+rate*0.45};
        self.last=now;self.bytes=b;self.history.push_back(rate);if self.history.len()>45{self.history.pop_front();}
    }
}
impl App for Transfer{
    fn title(&self)->String{"File transfer".into()}
    fn popup(&self)->bool{true}
    fn caption_height(&self)->f32{0.0}
    fn min_size(&self)->(f32,f32){(450.0,350.0)}
    fn start(&mut self,h:isize){self.p.popup_hwnd.store(h,Relaxed);winrust_ui::window::post(h,TICK,0,0);}
    fn draw(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>){
        let(w,h)=f.size;let p=&self.p;c.fill(Rect::new(0.0,0.0,w,h),0.0,look::WELL);
        let total=p.total_bytes.load(Relaxed);let b=p.bytes.load(Relaxed);let files=p.files.load(Relaxed);let tf=p.total_files.load(Relaxed);
        let frac=if total>0{Some((b as f64/total as f64).clamp(0.0,1.0))}else if tf>0{Some((files as f64/tf as f64).clamp(0.0,1.0))}else{None};
        let title=if p.finalizing.load(Relaxed){"Finishing move…"}else if p.cancel.load(Relaxed){"Cancelling…"}else if p.paused.load(Relaxed){"Paused"}else{p.what.as_str()};
        c.text_fit(title,Rect::new(20.0,14.0,w-40.0,38.0),Font::new(24.0,600),look::T1,Align::Start);
        c.text_fit(&p.route.lock().unwrap(),Rect::new(20.0,53.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);
        let percent=frac.map_or("Preparing…".into(),|n|format!("{:.0}%",n*100.0));
        c.text_fit(&percent,Rect::new(20.0,80.0,w/2.0,36.0),Font::new(28.0,600),look::accent(),Align::Start);
        c.text_fit(&format!("{}/s",crate::size_text(self.speed as u64)),Rect::new(w/2.0,80.0,w/2.0-20.0,36.0),look::BODY,look::T1,Align::End);
        let track=Rect::new(20.0,125.0,w-40.0,8.0);c.fill(track,4.0,look::T1.alpha(0.12));
        if let Some(n)=frac{c.fill(Rect::new(track.x,track.y,track.w*n as f32,8.0),4.0,look::accent());}
        let graph=Rect::new(20.0,146.0,w-40.0,60.0);c.fill(graph,8.0,look::CARD);
        let max=self.history.iter().copied().fold(1.0,f64::max);let bw=graph.w/45.0;
        for(i,v)in self.history.iter().enumerate(){let bh=(graph.h*(*v/max) as f32).max(1.0);c.fill(Rect::new(graph.x+i as f32*bw,graph.y+graph.h-bh,(bw-2.0).max(1.0),bh),1.0,look::accent().alpha(0.65));}
        let eta=if total>b&&self.speed>1.0&&!p.paused.load(Relaxed){format!("~{} s remaining",((total-b)as f64/self.speed).ceil() as u64)}else{"Estimating time…".into()};
        c.text_fit(&format!("{} / {} files · {} / {}",files,tf,crate::size_text(b),crate::size_text(total)),Rect::new(20.0,214.0,w-40.0,25.0),look::BODY,look::T1,Align::Start);
        c.text_fit(&eta,Rect::new(20.0,240.0,w-40.0,25.0),look::BODY,look::T2,Align::Start);
        c.text_fit(&p.current.lock().unwrap(),Rect::new(20.0,266.0,w-40.0,25.0),look::BODY,look::T2,Align::Start);
        button(c,f,HIDE,Rect::new(20.0,h-46.0,90.0,30.0),"Hide",Kind::Quiet);
        if !p.finalizing.load(Relaxed)&&!p.cancel.load(Relaxed){
            if p.pausable.load(Relaxed){button(c,f,PAUSE,Rect::new(w-220.0,h-46.0,95.0,30.0),if p.paused.load(Relaxed){"Resume"}else{"Pause"},Kind::Quiet);}
            button(c,f,CANCEL,Rect::new(w-112.0,h-46.0,92.0,30.0),"Cancel",Kind::Quiet);
        }
    }
    fn click(&mut self,id:Id,_:Button,_:f32,_:f32,cx:&mut Cx){
        match id{HIDE=>cx.close_window(),CANCEL if !self.p.finalizing.load(Relaxed)=>{self.p.cancel.store(true,Relaxed);self.p.paused.store(false,Relaxed);},PAUSE if !self.p.finalizing.load(Relaxed)&&self.p.pausable.load(Relaxed)=>{self.p.paused.fetch_xor(true,Relaxed);},_=>{}}cx.invalidate();
    }
    fn key(&mut self,vk:u32,_:Mods,cx:&mut Cx)->bool{if vk==0x1b{cx.close_window();true}else{false}}
    fn message(&mut self,msg:u32,_:usize,_:isize,cx:&mut Cx){if msg==TICK{if self.p.done.load(Relaxed){cx.close_window()}else{self.sample();cx.invalidate();}}}
}
