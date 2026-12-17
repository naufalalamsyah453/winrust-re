//! Optional taskbar motion: a short click-through bitmap transition, separate
//! from the real app's restore protocol. No app style/geometry/focus changes.
//! Only the currently visible foreground window is sampled. The small preview
//! stays in RAM, never written to disk; on restore without a preview skip.
use super::*;
use std::{rc::Rc,collections::VecDeque};
use i18n::style::{Anim,WindowMotion};
pub const TIMER:usize=0x5752;
struct Bitmap{h:HBITMAP,w:i32,hgt:i32}
impl Drop for Bitmap{fn drop(&mut self){unsafe{DeleteObject(self.h);}}}
struct Preview{target:isize,pid:u32,rect:RECT,bitmap:Rc<Bitmap>}
struct Motion{hwnd:HWND,bar:HWND,target:isize,pid:u32,from:RECT,to:RECT,bitmap:Rc<Bitmap>,began:u64,ms:u64,restore:bool}
thread_local!{
    static CACHE:RefCell<VecDeque<Preview>>=const{RefCell::new(VecDeque::new())};
    static LIVE:RefCell<Option<Motion>>=const{RefCell::new(None)};
}
unsafe fn capture(w:HWND)->Option<(RECT,Rc<Bitmap>)>{
    if GetForegroundWindow()!=w||IsIconic(w)!=0{return None}
    let(l,t,r,b)=ui::live::frame_of(w as isize);
    let rect=RECT{left:l,top:t,right:r,bottom:b};
    let mut mi:MONITORINFO=zeroed();mi.cbSize=size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(MonitorFromWindow(w,MONITOR_DEFAULTTONEAREST),&mut mi)==0{return None}
    // Don't sample off-screen areas or other monitors. A spanning window
    // takes the normal immediate path.
    if l<mi.rcMonitor.left||t<mi.rcMonitor.top||r>mi.rcMonitor.right||b>mi.rcMonitor.bottom{return None}
    let(wd,ht)=(r-l,b-t);if wd<32||ht<32{return None}
    let sw=wd.min(512);let sh=((ht as i64*sw as i64/wd as i64)as i32).max(1).min(1024);
    let dc=GetDC(null_mut());if dc.is_null(){return None}
    let mem=CreateCompatibleDC(dc);let bmp=CreateCompatibleBitmap(dc,sw,sh);
    let mut good=false;
    if !mem.is_null()&&!bmp.is_null(){
        let old=SelectObject(mem,bmp);
        SetStretchBltMode(mem,HALFTONE);
        good=StretchBlt(mem,0,0,sw,sh,dc,l,t,wd,ht,SRCCOPY)!=0;
        SelectObject(mem,old);
    }
    if !mem.is_null(){DeleteDC(mem);}ReleaseDC(null_mut(),dc);
    if !good{if !bmp.is_null(){DeleteObject(bmp);}return None}
    Some((rect,Rc::new(Bitmap{h:bmp,w:sw,hgt:sh})))
}
fn small(x:i32,y:i32)->RECT{RECT{left:x-16,top:y-12,right:x+16,bottom:y+12}}
fn lerp(a:RECT,b:RECT,t:f32)->RECT{
    let mix=|a:i32,b:i32|a+((b-a)as f32*t).round()as i32;
    RECT{left:mix(a.left,b.left),top:mix(a.top,b.top),right:mix(a.right,b.right),bottom:mix(a.bottom,b.bottom)}
}
unsafe extern "system" fn proc(hwnd:HWND,msg:u32,wp:WPARAM,lp:LPARAM)->LRESULT{
    match msg{
        WM_NCHITTEST=>HTTRANSPARENT as isize,
        WM_MOUSEACTIVATE=>MA_NOACTIVATE as isize,
        WM_ERASEBKGND=>1,
        WM_PAINT=>{
            let mut ps:PAINTSTRUCT=zeroed();let dc=BeginPaint(hwnd,&mut ps);
            LIVE.with_borrow(|s|{if let Some(m)=s.as_ref().filter(|m|m.hwnd==hwnd){
                let mut r:RECT=zeroed();GetClientRect(hwnd,&mut r);
                let mem=CreateCompatibleDC(dc);
                if !mem.is_null(){let old=SelectObject(mem,m.bitmap.h);SetStretchBltMode(dc,HALFTONE);StretchBlt(dc,0,0,r.right,r.bottom,mem,0,0,m.bitmap.w,m.bitmap.hgt,SRCCOPY);SelectObject(mem,old);DeleteDC(mem);}
            }});
            EndPaint(hwnd,&ps);0
        }
        _=>DefWindowProcW(hwnd,msg,wp,lp)
    }
}
pub unsafe fn stop(){
    let m=LIVE.with_borrow_mut(|s|s.take());
    if let Some(m)=m{KillTimer(m.bar,TIMER);DestroyWindow(m.hwnd);}
}
pub unsafe fn begin(w:HWND,anchor:Option<(i32,i32)>,restore:bool){
    stop();
    let mode=i18n::style::window_motion();let motion=i18n::style::anim();
    if mode==WindowMotion::Off||motion==Anim::Off||!desks_slide::may_animate(){CACHE.with_borrow_mut(|c|c.clear());return}
    let mut pid=0;GetWindowThreadProcessId(w,&mut pid);if pid==0{return}
    let sample=if restore{
        CACHE.with_borrow_mut(|c|{let index=c.iter().position(|p|p.target==w as isize&&p.pid==pid)?;let p=c.remove(index)?;Some((p.rect,p.bitmap))})
    }else{
        let found=capture(w);
        if let Some((r,b))=&found{CACHE.with_borrow_mut(|c|{c.retain(|p|p.target!=w as isize);c.push_back(Preview{target:w as isize,pid,rect:*r,bitmap:b.clone()});while c.len()>4{c.pop_front();}});}
        found
    };
    let Some((large,bitmap))=sample else{return};
    let mut mi:MONITORINFO=zeroed();mi.cbSize=size_of::<MONITORINFO>()as u32;
    if GetMonitorInfoW(MonitorFromWindow(w,MONITOR_DEFAULTTONEAREST),&mut mi)==0{return}
    let center=((mi.rcWork.left+mi.rcWork.right)/2,(mi.rcWork.top+mi.rcWork.bottom)/2);
    let(x,y)=if mode==WindowMotion::Icon{anchor.unwrap_or(center)}else{center};
    let tiny=small(x,y);let(from,to)=if restore{(tiny,large)}else{(large,tiny)};
    let class=wide("WinRustWindowMotion");let hi=GetModuleHandleW(null());
    RegisterClassW(&WNDCLASSW{lpfnWndProc:Some(proc),hInstance:hi,lpszClassName:class.as_ptr(),..zeroed()});
    let ex=WS_EX_LAYERED|WS_EX_TRANSPARENT|WS_EX_NOACTIVATE|WS_EX_TOOLWINDOW|WS_EX_TOPMOST;
    let hwnd=CreateWindowExW(ex,class.as_ptr(),null(),WS_POPUP,from.left,from.top,from.right-from.left,from.bottom-from.top,null_mut(),null_mut(),hi,null());
    if hwnd.is_null(){return}
    let bar=BAR.load(Relaxed) as HWND;
    if bar.is_null(){DestroyWindow(hwnd);return}
    let ms=if motion==Anim::Reduced{85}else{220};
    LIVE.set(Some(Motion{hwnd,bar,target:w as isize,pid,from,to,bitmap,began:GetTickCount64(),ms,restore}));
    SetLayeredWindowAttributes(hwnd,0,if restore{190}else{245},LWA_ALPHA);
    if SetTimer(bar,TIMER,15,None)==0{stop();return}
    ShowWindow(hwnd,SW_SHOWNOACTIVATE);InvalidateRect(hwnd,null(),0);
}
pub unsafe fn tick(bar:HWND){
    let data=LIVE.with_borrow(|s|s.as_ref().map(|m|(m.hwnd,m.target,m.pid,m.from,m.to,m.began,m.ms,m.restore)));
    let Some((hwnd,target,pid,from,to,began,ms,restore))=data else{KillTimer(bar,TIMER);return};
    let mut actual=0;GetWindowThreadProcessId(target as HWND,&mut actual);
    let u=(GetTickCount64().saturating_sub(began)as f32/ms as f32).clamp(0.0,1.0);
    if actual!=pid||u>=1.0||i18n::style::window_motion()==WindowMotion::Off{stop();return}
    let t=1.0-(1.0-u).powi(3);let r=lerp(from,to,t);
    let alpha=if restore{(190.0*(1.0-u.powi(3)))as u8}else{(245.0*(1.0-u.powi(3)))as u8};
    SetLayeredWindowAttributes(hwnd,0,alpha,LWA_ALPHA);
    SetWindowPos(hwnd,HWND_TOPMOST,r.left,r.top,(r.right-r.left).max(1),(r.bottom-r.top).max(1),SWP_NOACTIVATE);
    InvalidateRect(hwnd,null(),0);
}
#[cfg(test)]mod tests{use super::*;#[test]fn transition_endpoints(){let a=small(100,200);let b=RECT{left:0,top:0,right:1000,bottom:800};assert_eq!(lerp(a,b,0.0).left,a.left);assert_eq!(lerp(a,b,1.0).right,b.right);}}
