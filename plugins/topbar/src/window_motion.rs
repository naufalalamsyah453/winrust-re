//! GPU-composited taskbar minimize/restore. The real app's renderer and
//! restore protocol are untouched. A fixed, non-activating cover hosts a
//! native-resolution snapshot; DWM animates scale, translation and opacity
//! together at the monitor cadence. No WM_PAINT or SetWindowPos per frame.
use super::*;
use i18n::style::{Anim,WindowMotion};
use std::collections::VecDeque;
use windows::Win32::Graphics::{
    Direct3D11::{D3D11_BOX,ID3D11DeviceContext,ID3D11Texture2D,ID3D11Device},
    DirectComposition::{IDCompositionAnimation,IDCompositionDevice,IDCompositionSurface,IDCompositionTarget,IDCompositionVisual,IDCompositionVisual3,DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR},
    Dxgi::{IDXGIAdapter1,IDXGIOutput1,IDXGIResource,DXGI_OUTDUPL_FRAME_INFO},
    Dxgi::Common::{DXGI_ALPHA_MODE_IGNORE,DXGI_FORMAT_B8G8R8A8_UNORM,DXGI_MODE_ROTATION_IDENTITY},
};
use windows_sys::Win32::Graphics::Dwm::DwmFlush;

pub const TIMER:usize=0x5752;
const FULL_MS:u32=300;
const ICON_MS:u32=340;
const FALLBACK_TIMER:usize=0x5753;
const CACHE_LIMIT:u64=64<<20;

#[derive(Clone)]
struct Picture{rect:RECT,dc:IDCompositionDevice,surface:IDCompositionSurface}
impl Picture{fn bytes(&self)->u64{(self.rect.right-self.rect.left) as u64*(self.rect.bottom-self.rect.top) as u64*4}}
struct Preview{target:isize,pid:u32,tid:u32,picture:Picture}
struct Cover(HWND);
impl Drop for Cover{fn drop(&mut self){unsafe{DestroyWindow(self.0);}}}
struct Motion {
    _cover:Cover, bar:HWND, target:HWND,pid:u32,tid:u32,from:HWND,restore:bool,
    // keep composition resources alive through the last frame
    _target:IDCompositionTarget,_picture:Picture,
}
thread_local!{
    static CACHE:RefCell<VecDeque<Preview>>=const{RefCell::new(VecDeque::new())};
    static LIVE:RefCell<Option<Motion>>=const{RefCell::new(None)};
    static FALLBACK:RefCell<Option<ThumbnailMotion>>=const{RefCell::new(None)};
    static ANCHOR:Cell<Option<(isize,RECT,u64)>>=const{Cell::new(None)};
    static LAST_FRAME:Cell<Option<(isize,RECT,u64)>>=const{Cell::new(None)};
}
/// Small bounded diagnostic, with no file names or screenshot contents.
pub fn note(message:&str){
    use std::io::Write;
    let path=winrust_common::local_file("window-motion.log");
    if let Some(dir)=path.parent(){let _=std::fs::create_dir_all(dir);}
    if std::fs::metadata(&path).is_ok_and(|m|m.len()>128*1024){let _=std::fs::remove_file(&path);}
    if let Ok(mut f)=std::fs::OpenOptions::new().create(true).append(true).open(path){let _=writeln!(f,"{message}");}
}
pub unsafe fn remember_anchor(w:HWND,r:Option<(i32,i32,i32,i32)>){
    ANCHOR.set(r.map(|(l,t,r,b)|(w as isize,RECT{left:l,top:t,right:r,bottom:b},GetTickCount64())));
    if IsIconic(w)==0{
        let(l,t,r,b)=ui::live::frame_of(w as isize);
        if r>l&&b>t{LAST_FRAME.set(Some((w as isize,RECT{left:l,top:t,right:r,bottom:b},GetTickCount64())));}
    }
}
pub unsafe fn native_icon(w:HWND)->Option<RECT>{
    ANCHOR.get().filter(|(h,_,at)|*h==w as isize&&GetTickCount64().saturating_sub(*at)<2500).map(|(_,r,_)|r)
}
pub unsafe fn native_frame(w:HWND)->Option<RECT>{
    if let Some((_,r,_))=LAST_FRAME.get().filter(|(h,_,at)|*h==w as isize&&GetTickCount64().saturating_sub(*at)<2500){return Some(r)}
    if let Some(r)=CACHE.with_borrow(|c|c.iter().find(|p|p.target==w as isize).map(|p|p.picture.rect)){return Some(r)}
    if IsIconic(w)==0{let(l,t,r,b)=ui::live::frame_of(w as isize);if r>l&&b>t{return Some(RECT{left:l,top:t,right:r,bottom:b})}}
    // A minimized HWND may be offscreen. Placement's normal rectangle is
    // the next best answer, translated from work-area to screen coordinates.
    let mut p:WINDOWPLACEMENT=zeroed();p.length=size_of::<WINDOWPLACEMENT>()as u32;
    if GetWindowPlacement(w,&mut p)==0{return None}
    let mut mi:MONITORINFO=zeroed();mi.cbSize=size_of::<MONITORINFO>()as u32;
    if GetMonitorInfoW(MonitorFromWindow(w,MONITOR_DEFAULTTONEAREST),&mut mi)==0{return None}
    if p.flags&WPF_RESTORETOMAXIMIZED!=0{return Some(mi.rcWork)}
    let mut r=p.rcNormalPosition;
    if GetWindowLongW(w,GWL_EXSTYLE)as u32&WS_EX_TOOLWINDOW==0{
        let x=mi.rcWork.left-mi.rcMonitor.left;let y=mi.rcWork.top-mi.rcMonitor.top;
        r.left+=x;r.right+=x;r.top+=y;r.bottom+=y;
    }
    (r.right>r.left&&r.bottom>r.top).then_some(r)
}
pub unsafe fn native_center(w:HWND)->Option<RECT>{
    let mon=native_frame(w).map_or_else(||MonitorFromWindow(w,MONITOR_DEFAULTTONEAREST),|r|MonitorFromRect(&r,MONITOR_DEFAULTTONEAREST));
    let mut mi:MONITORINFO=zeroed();mi.cbSize=size_of::<MONITORINFO>()as u32;
    if GetMonitorInfoW(mon,&mut mi)==0{return None}
    let x=(mi.rcWork.left+mi.rcWork.right)/2;let y=(mi.rcWork.top+mi.rcWork.bottom)/2;
    Some(RECT{left:x-18,top:y-12,right:x+18,bottom:y+12})
}
fn bounds(r:RECT)->(i32,i32){(r.right-r.left,r.bottom-r.top)}
fn contains(a:RECT,b:RECT)->bool{a.left<=b.left&&a.top<=b.top&&a.right>=b.right&&a.bottom>=b.bottom}
fn union(a:RECT,b:RECT)->RECT{RECT{left:a.left.min(b.left),top:a.top.min(b.top),right:a.right.max(b.right),bottom:a.bottom.max(b.bottom)}}
#[derive(Clone,Copy,Debug)]
struct Pose{x:f32,y:f32,scale:f32,opacity:f32}
fn poses(rect:RECT,anchor:(i32,i32),icon:bool)->(RECT,Pose,Pose){
    let(w,h)=bounds(rect);let scale=if icon{(36.0/w.max(h) as f32).clamp(0.012,0.35)}else{0.22};
    let(x,y)=(anchor.0 as f32-w as f32*scale/2.0,anchor.1 as f32-h as f32*scale/2.0);
    let tiny=RECT{left:x.floor()as i32,top:y.floor()as i32,right:(x+w as f32*scale).ceil()as i32,bottom:(y+h as f32*scale).ceil()as i32};
    let host=union(rect,tiny);
    (host,Pose{x:(rect.left-host.left)as f32,y:(rect.top-host.top)as f32,scale:1.0,opacity:1.0},
     Pose{x:x-host.left as f32,y:y-host.top as f32,scale,opacity:if icon{0.0}else{0.12}})
}
/// Smoothstep for minimize, the desktop's cubic ease-out for restore.
/// All geometry components use the exact same progress, preserving aspect.
fn coefficients(from:f32,to:f32,ms:u32,restore:bool)->(f32,f32,f32,f32){
    let delta=to-from;let t=ms as f32/1000.0;
    if restore {desks_slide::cubic(from,delta,ms)}else{(from,0.0,3.0*delta/(t*t),-2.0*delta/(t*t*t))}
}
unsafe fn curve(dc:&IDCompositionDevice,from:f32,to:f32,ms:u32,restore:bool)->Option<IDCompositionAnimation>{
    let a=dc.CreateAnimation().ok()?;let(c0,c1,c2,c3)=coefficients(from,to,ms,restore);
    a.AddCubic(0.0,c0,c1,c2,c3).ok()?;a.End(f64::from(ms)/1000.0,to).ok()?;Some(a)
}
/// Copy only the source window rectangle from the newest desktop frame.
/// No screen-wide textures retained, no scaling to a tiny bitmap.
unsafe fn duplicate(rect:RECT,ctx:&ID3D11DeviceContext,dev:&ID3D11Device,adapter:&IDXGIAdapter1,surface:&IDCompositionSurface)->bool{
    let mut i=0;
    while let Ok(output)=adapter.EnumOutputs(i){
        i+=1;
        let Ok(desc)=output.GetDesc()else{continue};
        let r=desc.DesktopCoordinates;
        let screen=RECT{left:r.left,top:r.top,right:r.right,bottom:r.bottom};
        if !contains(screen,rect)||desc.Rotation!=DXGI_MODE_ROTATION_IDENTITY{continue}
        let Ok(o)=output.cast::<IDXGIOutput1>()else{return false};
        let Ok(dup)=o.DuplicateOutput(dev)else{return false};
        let mut info=DXGI_OUTDUPL_FRAME_INFO::default();let mut resource:Option<IDXGIResource>=None;
        if dup.AcquireNextFrame(20,&mut info,&mut resource).is_err(){return false}
        let copied=(||->Option<()>{
            let tex=resource?.cast::<ID3D11Texture2D>().ok()?;
            let box_=D3D11_BOX{left:(rect.left-r.left)as u32,top:(rect.top-r.top)as u32,front:0,right:(rect.right-r.left)as u32,bottom:(rect.bottom-r.top)as u32,back:1};
            let mut at=windows::Win32::Foundation::POINT::default();
            let dst=surface.BeginDraw::<ID3D11Texture2D>(None,&mut at).ok()?;
            ctx.CopySubresourceRegion(&dst,0,at.x as u32,at.y as u32,0,&tex,0,Some(&box_));
            surface.EndDraw().ok()
        })().is_some();
        let _=dup.ReleaseFrame();return copied
    }
    false
}
/// One native-resolution GDI capture/upload only if Desktop Duplication is
/// unavailable (rotated display, another capture app, or secondary adapter).
/// Animation itself always stays on the compositor, never GDI.
unsafe fn upload(rect:RECT,ctx:&ID3D11DeviceContext,surface:&IDCompositionSurface)->bool{
    let(w,h)=bounds(rect);
    let screen=GetDC(null_mut());if screen.is_null(){return false}
    let mem=CreateCompatibleDC(screen);
    let mut info:BITMAPINFO=zeroed();
    info.bmiHeader.biSize=size_of::<BITMAPINFOHEADER>()as u32;
    info.bmiHeader.biWidth=w;info.bmiHeader.biHeight=-h;info.bmiHeader.biPlanes=1;info.bmiHeader.biBitCount=32;info.bmiHeader.biCompression=BI_RGB;
    let mut bits=null_mut();
    let bmp=CreateDIBSection(screen,&info,DIB_RGB_COLORS,&mut bits,null_mut(),0);
    let mut ok=false;
    if !mem.is_null()&&!bmp.is_null()&&!bits.is_null(){
        let previous=SelectObject(mem,bmp);
        if BitBlt(mem,0,0,w,h,screen,rect.left,rect.top,SRCCOPY)!=0{
            let mut at=windows::Win32::Foundation::POINT::default();
            if let Ok(dst)=surface.BeginDraw::<ID3D11Texture2D>(None,&mut at){
                let b=D3D11_BOX{left:at.x as u32,top:at.y as u32,front:0,right:at.x as u32+w as u32,bottom:at.y as u32+h as u32,back:1};
                ctx.UpdateSubresource(&dst,0,Some(&b),bits,(w*4)as u32,0);
                ok=surface.EndDraw().is_ok();
            }
        }
        SelectObject(mem,previous);
    }
    if !bmp.is_null(){DeleteObject(bmp);}if !mem.is_null(){DeleteDC(mem);}ReleaseDC(null_mut(),screen);
    ok
}
unsafe fn capture(w:HWND)->Option<Picture>{
    if GetForegroundWindow()!=w||IsIconic(w)!=0{note("capture skipped: not visible foreground");return None}
    let mut affinity=0u32;if GetWindowDisplayAffinity(w,&mut affinity)!=0&&affinity!=0{return None}
    let(l,t,r,b)=ui::live::frame_of(w as isize);let rect=RECT{left:l,top:t,right:r,bottom:b};
    let mut mi:MONITORINFO=zeroed();mi.cbSize=size_of::<MONITORINFO>()as u32;
    if GetMonitorInfoW(MonitorFromWindow(w,MONITOR_DEFAULTTONEAREST),&mut mi)==0{note("capture skipped: monitor unavailable");return None}
    // Maximized/tiling frames can extend a few pixels beyond the monitor.
    // Clip to the visible portion rather than silently losing all motion.
    let rect=RECT{left:rect.left.max(mi.rcMonitor.left),top:rect.top.max(mi.rcMonitor.top),right:rect.right.min(mi.rcMonitor.right),bottom:rect.bottom.min(mi.rcMonitor.bottom)};
    let(wd,ht)=bounds(rect);if wd<32||ht<32||wd as u64*ht as u64*4>CACHE_LIMIT{return None}
    let Some((dc,ctx,dev,adapter))=desks_slide::motion_device()else{note("capture skipped: GPU device unavailable");return None};
    let surface=dc.CreateSurface(wd as u32,ht as u32,DXGI_FORMAT_B8G8R8A8_UNORM,DXGI_ALPHA_MODE_IGNORE).ok()?;
    if !duplicate(rect,&ctx,&dev,&adapter,&surface)&&!upload(rect,&ctx,&surface){note("capture skipped: DXGI and GDI upload failed");return None}
    dc.Commit().ok()?;
    Some(Picture{rect,dc,surface})
}
unsafe extern "system" fn proc(hwnd:HWND,msg:u32,wp:WPARAM,lp:LPARAM)->LRESULT{
    match msg{WM_NCHITTEST=>HTTRANSPARENT as isize,WM_MOUSEACTIVATE=>MA_NOACTIVATE as isize,WM_ERASEBKGND=>1,_=>DefWindowProcW(hwnd,msg,wp,lp)}
}
pub unsafe fn stop(){
    if let Some(m)=LIVE.with_borrow_mut(|s|s.take()){KillTimer(m.bar,TIMER);drop(m);}
    if let Some(m)=FALLBACK.with_borrow_mut(|s|s.take()){KillTimer(m.bar,FALLBACK_TIMER);drop(m);}
}
pub unsafe fn reset(){stop();CACHE.with_borrow_mut(|c|c.clear());ANCHOR.set(None);LAST_FRAME.set(None);}
/// A destroyed or independently restored window cannot reuse an old picture.
pub unsafe fn forget(w:HWND){
    CACHE.with_borrow_mut(|c|c.retain(|p|p.target!=w as isize));
    if LIVE.with_borrow(|s|s.as_ref().is_some_and(|m|m.restore&&m.target==w)) || FALLBACK.with_borrow(|s|s.as_ref().is_some_and(|m|m.restore&&m.target==w)){stop();}
}
/// Don't activate a delayed restore after the user changed foreground.
pub unsafe fn foreground(w:HWND){
    if LIVE.with_borrow(|s|s.as_ref().is_some_and(|m|m.restore&&w!=m.from&&w!=m.target&&w!=m.bar)) || FALLBACK.with_borrow(|s|s.as_ref().is_some_and(|m|m.restore&&w!=m.from&&w!=m.target&&w!=m.bar)){stop();}
}
unsafe fn show(picture:Picture,anchor:(i32,i32),icon:bool,restore:bool,w:HWND,pid:u32,tid:u32,ms:u32)->Option<()>{
    let(host,full,tiny)=poses(picture.rect,anchor,icon);
    let(start,end)=if restore{(tiny,full)}else{(full,tiny)};
    let dc=&picture.dc;
    let class=wide("WinRustWindowMotionGpu");let hi=GetModuleHandleW(null());
    RegisterClassW(&WNDCLASSW{lpfnWndProc:Some(proc),hInstance:hi,lpszClassName:class.as_ptr(),..zeroed()});
    // Same cover strategy as the desktop slide; isolated from live Topbar.
    let ex=WS_EX_NOREDIRECTIONBITMAP|WS_EX_LAYERED|WS_EX_TRANSPARENT|WS_EX_NOACTIVATE|WS_EX_TOOLWINDOW|WS_EX_TOPMOST;
    let(wd,ht)=bounds(host);
    let hwnd=CreateWindowExW(ex,class.as_ptr(),null(),WS_POPUP,host.left,host.top,wd,ht,null_mut(),null_mut(),hi,null());
    if hwnd.is_null(){return None}let cover=Cover(hwnd);
    if SetLayeredWindowAttributes(hwnd,0,255,LWA_ALPHA)==0{return None}
    let target=dc.CreateTargetForHwnd(whwnd(hwnd),true).ok()?;
    // DComp applies a visual's offset BEFORE its transform. Separate the
    // translation parent from the scaled child, so the anchor is not scaled.
    let root:IDCompositionVisual=dc.CreateVisual().ok()?;
    let visual:IDCompositionVisual=dc.CreateVisual().ok()?;
    let alpha:IDCompositionVisual3=visual.cast().ok()?;
    let scale=dc.CreateScaleTransform().ok()?;
    scale.SetScaleX2(start.scale).ok()?;scale.SetScaleY2(start.scale).ok()?;
    visual.SetTransform(&scale).ok()?;
    visual.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR).ok()?;
    visual.SetContent(&picture.surface).ok()?;
    root.SetOffsetX2(start.x).ok()?;root.SetOffsetY2(start.y).ok()?;alpha.SetOpacity2(start.opacity).ok()?;
    root.AddVisual(&visual,false,None::<&IDCompositionVisual>).ok()?;
    target.SetRoot(&root).ok()?;dc.Commit().ok()?;
    let bar=BAR.load(Relaxed) as HWND;if bar.is_null(){return None}
    // Show the initial pose once; later frames are compositor-generated.
    // A secondary bar can be in a different z-order band; explicitly stay above the app.
    if SetWindowPos(hwnd,HWND_TOPMOST,0,0,0,0,SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE|SWP_SHOWWINDOW)==0{return None}
    if !restore{DwmFlush();}
    let ax=curve(dc,start.x,end.x,ms,restore)?;let ay=curve(dc,start.y,end.y,ms,restore)?;
    let a_scale=curve(dc,start.scale,end.scale,ms,restore)?;
    let opacity=curve(dc,start.opacity,end.opacity,ms,restore)?;
    root.SetOffsetX(&ax).ok()?;root.SetOffsetY(&ay).ok()?;
    scale.SetScaleX(&a_scale).ok()?;scale.SetScaleY(&a_scale).ok()?;
    alpha.SetOpacity(&opacity).ok()?;dc.Commit().ok()?;
    // One completion timer, not a rendering timer. The app is not restored
    // underneath an active animation: Windows 10's proven ULW restore path
    // runs after the temporary DComp HWND has been destroyed.
    if SetTimer(bar,TIMER,ms+24,None)==0{return None}
    LIVE.set(Some(Motion{_cover:cover,bar,target:w,pid,tid,from:GetForegroundWindow(),restore,_target:target,_picture:picture}));
    Some(())
}
/// True if the visual transition was accepted; false means act immediately.
pub unsafe fn begin(w:HWND,anchor:Option<(i32,i32)>,restore:bool)->bool{
    stop();let mode=i18n::style::window_motion();let motion=i18n::style::anim();
    note(&format!("request mode={mode:?} interface={motion:?} restore={restore} anchor={anchor:?}"));
    if mode==WindowMotion::Off||motion==Anim::Off||!desks_slide::may_animate(){note("custom motion disabled by setting or system accessibility/power policy");CACHE.with_borrow_mut(|c|c.clear());return false}
    let mut pid=0;let tid=GetWindowThreadProcessId(w,&mut pid);if pid==0||tid==0{return false}
    let picture=if restore{
        CACHE.with_borrow_mut(|c|{let i=c.iter().position(|p|p.target==w as isize&&p.pid==pid&&p.tid==tid)?;Some(c.remove(i)?.picture)})
    }else{
        let p=capture(w);
        if let Some(pic)=&p{CACHE.with_borrow_mut(|c|{
            c.retain(|p|p.target!=w as isize);
            c.push_back(Preview{target:w as isize,pid,tid,picture:pic.clone()});
            while c.len()>4||c.iter().map(|p|p.picture.bytes()).sum::<u64>()>CACHE_LIMIT{c.pop_front();}
        });}p
    };
    let Some(rect)=picture.as_ref().map(|p|p.rect).or_else(||native_frame(w)) else{note("native fallback: no window geometry");return false};
    let mut mi:MONITORINFO=zeroed();mi.cbSize=size_of::<MONITORINFO>()as u32;
    // Use the cached visible frame rather than a minimized HWND's offscreen
    // rectangle, keeping center-mode correct on secondary monitors.
    if GetMonitorInfoW(MonitorFromRect(&rect,MONITOR_DEFAULTTONEAREST),&mut mi)==0{return false}
    let center=((mi.rcWork.left+mi.rcWork.right)/2,(mi.rcWork.top+mi.rcWork.bottom)/2);
    let icon=mode==WindowMotion::Icon;let at=if icon{anchor.unwrap_or(center)}else{center};
    let ms=if motion==Anim::Reduced{85}else if icon{ICON_MS}else{FULL_MS};
    let ok=picture.is_some_and(|p|show(p,at,icon,restore,w,pid,tid,ms).is_some());
    note(&format!("GPU transition accepted={ok} origin={at:?} duration={ms}ms"));
    if ok{return true}
    let ok=show_thumbnail(rect,at,icon,restore,w,pid,tid,ms).is_some();
    note(&format!("DWM thumbnail fallback accepted={ok}"));ok
}
pub unsafe fn tick(bar:HWND){
    KillTimer(bar,TIMER);
    let Some(m)=LIVE.with_borrow_mut(|s|s.take())else{return};
    let mut pid=0;let tid=GetWindowThreadProcessId(m.target,&mut pid);
    let w=m.target;let fg=GetForegroundWindow();
    let restore=m.restore&&pid==m.pid&&tid==m.tid&&IsWindow(w)!=0&&IsIconic(w)!=0&&(fg==m.from||fg==m.bar||fg.is_null());
    drop(m); // release the temporary HWND before the real app is touched
    if restore{bring(w);}
}
// DWM owns the live thumbnail; no screenshot is required, including for windows
// minimized using their own caption. Only the destination rectangle is updated.
use windows_sys::Win32::Graphics::Dwm::{DwmRegisterThumbnail,DwmUnregisterThumbnail,DwmUpdateThumbnailProperties,DWM_THUMBNAIL_PROPERTIES,DWM_TNP_RECTDESTINATION,DWM_TNP_OPACITY,DWM_TNP_VISIBLE,DWM_TNP_SOURCECLIENTAREAONLY};
struct ThumbnailMotion{
    cover:Cover, thumbnail:isize, bar:HWND,target:HWND,pid:u32,tid:u32,from:HWND,
    restore:bool,host:RECT,full:Pose,tiny:Pose,rect:RECT,started:u64,ms:u32
}
impl Drop for ThumbnailMotion{fn drop(&mut self){unsafe{DwmUnregisterThumbnail(self.thumbnail);}}}
fn interpolate(a:Pose,b:Pose,u:f32)->Pose{
    let lerp=|x:f32,y:f32|x+(y-x)*u;
    Pose{x:lerp(a.x,b.x),y:lerp(a.y,b.y),scale:lerp(a.scale,b.scale),opacity:lerp(a.opacity,b.opacity)}
}
unsafe fn thumbnail_frame(m:&ThumbnailMotion,t:f32)->bool{
    let t=t.clamp(0.0,1.0);
    let u=if m.restore{1.0-(1.0-t).powi(3)}else{t*t*(3.0-2.0*t)};
    let(a,b)=if m.restore{(m.tiny,m.full)}else{(m.full,m.tiny)};
    let p=interpolate(a,b,u);
    let(w,h)=bounds(m.rect);
    let x=p.x.round()as i32;let y=p.y.round()as i32;
    // A thumbnail destination is in the client coordinates of its top-level
    // host. Resize the host to the thumbnail itself to avoid a black surround.
    let ww=(w as f32*p.scale).round().max(1.0)as i32;
    let hh=(h as f32*p.scale).round().max(1.0)as i32;
    if SetWindowPos(m.cover.0,HWND_TOPMOST,m.host.left+x,m.host.top+y,ww,hh,SWP_NOACTIVATE|SWP_NOOWNERZORDER)==0{return false}
    let props=DWM_THUMBNAIL_PROPERTIES{dwFlags:DWM_TNP_RECTDESTINATION|DWM_TNP_OPACITY|DWM_TNP_VISIBLE|DWM_TNP_SOURCECLIENTAREAONLY,
        rcDestination:RECT{left:0,top:0,right:ww,bottom:hh},rcSource:zeroed(),opacity:(p.opacity*255.0).round()as u8,fVisible:1,fSourceClientAreaOnly:0};
    DwmUpdateThumbnailProperties(m.thumbnail,&props)>=0
}
unsafe fn show_thumbnail(rect:RECT,anchor:(i32,i32),icon:bool,restore:bool,w:HWND,pid:u32,tid:u32,ms:u32)->Option<()>{
    let(wd,ht)=bounds(rect);if wd<32||ht<32{return None}
    let mut affinity=0;if GetWindowDisplayAffinity(w,&mut affinity)!=0&&affinity!=0{return None}
    let(host,full,tiny)=poses(rect,anchor,icon);
    let bar=BAR.load(Relaxed)as HWND;if bar.is_null(){return None}
    let class=wide("WinRustWindowMotionThumbnail");let hi=GetModuleHandleW(null());
    RegisterClassW(&WNDCLASSW{lpfnWndProc:Some(proc),hInstance:hi,lpszClassName:class.as_ptr(),..zeroed()});
    let hwnd=CreateWindowExW(WS_EX_TOOLWINDOW|WS_EX_TOPMOST|WS_EX_NOACTIVATE|WS_EX_TRANSPARENT,class.as_ptr(),null(),WS_POPUP,rect.left,rect.top,wd,ht,null_mut(),null_mut(),hi,null());
    if hwnd.is_null(){return None}
    let cover=Cover(hwnd);let mut thumbnail=0isize;
    if DwmRegisterThumbnail(hwnd,w,&mut thumbnail)<0{return None}
    let m=ThumbnailMotion{cover,thumbnail,bar,target:w,pid,tid,from:GetForegroundWindow(),restore,host,full,tiny,rect,started:GetTickCount64(),ms};
    if !thumbnail_frame(&m,0.0){return None}
    if SetWindowPos(hwnd,HWND_TOPMOST,0,0,0,0,SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE|SWP_SHOWWINDOW)==0{return None}
    if SetTimer(bar,FALLBACK_TIMER,15,None)==0{return None}
    FALLBACK.set(Some(m));Some(())
}
pub unsafe fn thumbnail_tick(bar:HWND){
    let Some(m)=FALLBACK.with_borrow_mut(|s|s.take())else{KillTimer(bar,FALLBACK_TIMER);return};
    let elapsed=GetTickCount64().saturating_sub(m.started);
    let mut pid=0;let tid=GetWindowThreadProcessId(m.target,&mut pid);
    let valid=IsWindow(m.target)!=0&&pid==m.pid&&tid==m.tid;
    if valid&&elapsed<u64::from(m.ms)&&thumbnail_frame(&m,elapsed as f32/m.ms as f32){
        FALLBACK.set(Some(m));return
    }
    KillTimer(bar,FALLBACK_TIMER);
    let w=m.target;let fg=GetForegroundWindow();
    let restore=valid&&m.restore&&IsIconic(w)!=0&&(fg==m.from||fg==m.bar||fg.is_null());
    drop(m);
    if restore{bring(w)}
}
pub const THUMBNAIL_TIMER:usize=FALLBACK_TIMER;
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn aspect_and_anchor_are_exact(){
        for (w,h) in [(1600,900),(400,1000),(1000,1000)]{
            let rect=RECT{left:-1900,top:70,right:-1900+w,bottom:70+h};
            for icon in [true,false]{
                let anchor=(-960,1150);
                let(host,full,tiny)=poses(rect,anchor,icon);
                assert_eq!((host.left as f32+full.x,host.top as f32+full.y),(rect.left as f32,rect.top as f32));
                assert!((host.left as f32+tiny.x+w as f32*tiny.scale/2.0-anchor.0 as f32).abs()<0.01);
                assert!((host.top as f32+tiny.y+h as f32*tiny.scale/2.0-anchor.1 as f32).abs()<0.01);
                assert!(tiny.scale>0.0&&tiny.scale<1.0);
            }
        }
    }
    #[test]fn gpu_curve_is_monotonic_and_lands_exactly(){
        for restore in [true,false]{
            let(a,b,c,d)=coefficients(0.0,1.0,240,restore);let mut last=0.0;
            for i in 0..=100{let t=i as f32*0.24/100.0;let n=a+b*t+c*t*t+d*t*t*t;assert!(n>=last-0.0001);last=n;}
            assert!((last-1.0).abs()<0.0001);
        }
    }
}
