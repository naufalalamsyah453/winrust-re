//! GPU-composited taskbar minimize/restore. The real app's renderer and
//! restore protocol are untouched. A fixed, non-activating cover hosts a
//! native-resolution opaque snapshot; DWM animates only scale and position.
//! The real HWND's native transition is suppressed for the duration.
use super::*;
use i18n::style::{Anim,WindowMotion};
use std::collections::VecDeque;
use windows::Win32::Graphics::{
    Direct3D11::{D3D11_BOX,D3D11_TEXTURE2D_DESC,D3D11_USAGE_STAGING,D3D11_CPU_ACCESS_READ,D3D11_MAP_READ,D3D11_MAPPED_SUBRESOURCE,ID3D11DeviceContext,ID3D11Texture2D,ID3D11Device},
    DirectComposition::{IDCompositionAnimation,IDCompositionDevice,IDCompositionSurface,IDCompositionTarget,IDCompositionVisual,DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR},
    Dxgi::{IDXGIAdapter1,IDXGIOutput1,IDXGIResource,IDXGISurface,DXGI_OUTDUPL_FRAME_INFO},
    Dxgi::Common::{DXGI_ALPHA_MODE_PREMULTIPLIED,DXGI_FORMAT_B8G8R8A8_UNORM,DXGI_MODE_ROTATION_IDENTITY,DXGI_SAMPLE_DESC},
};
use windows_sys::Win32::Graphics::Dwm::{DwmFlush,DwmGetWindowAttribute,DwmSetWindowAttribute,DWMWA_TRANSITIONS_FORCEDISABLED};

pub const TIMER:usize=0x5752;
const FULL_MS:u32=240;
const ICON_MS:u32=260;
const HANDOFF_TIMER:usize=0x5753;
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
    _target:IDCompositionTarget,_picture:Picture,_native:NativeTransition,
}
struct Handoff{motion:Motion,started:u64}
// DWMWA_TRANSITIONS_FORCEDISABLED is documented for Set, not Get.
// Some builds accept Set but reject Get with E_INVALIDARG. Reading the
// previous policy is best effort; default to enabling transitions afterward.
fn previous_transition_policy(hr:i32,value:i32)->i32{
    if hr>=0{value}else{0}
}
struct NativeTransition{w:HWND,previous:i32,pid:u32,tid:u32}
impl NativeTransition{
    unsafe fn suppress(w:HWND,pid:u32,tid:u32)->Option<Self>{
        let mut previous=0i32;
        let attr=DWMWA_TRANSITIONS_FORCEDISABLED as u32;
        let read=DwmGetWindowAttribute(w,attr,(&mut previous as *mut i32).cast(),4);
        let previous=previous_transition_policy(read,previous);
        if read<0{note(&format!("native transition policy query unsupported: HRESULT {read:#010x}; trying setter"));}
        let disabled=1i32;
        let result=DwmSetWindowAttribute(w,attr,(&disabled as *const i32).cast(),4);
        if result<0{
            note(&format!("native transition suppression failed: HRESULT {result:#010x}"));
            return None
        }
        Some(Self{w,previous,pid,tid})
    }
}
impl Drop for NativeTransition{
    fn drop(&mut self){unsafe{
        let mut pid=0;let tid=GetWindowThreadProcessId(self.w,&mut pid);
        if pid==self.pid&&tid==self.tid&&IsWindow(self.w)!=0{
            let _=DwmSetWindowAttribute(self.w,DWMWA_TRANSITIONS_FORCEDISABLED as u32,(&self.previous as *const i32).cast(),4);
        }
    }}
}
thread_local!{
    static CACHE:RefCell<VecDeque<Preview>>=const{RefCell::new(VecDeque::new())};
    static LIVE:RefCell<Option<Motion>>=const{RefCell::new(None)};
    static HANDOFF:RefCell<Option<Handoff>>=const{RefCell::new(None)};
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
struct Pose{x:f32,y:f32,scale:f32}
fn poses(rect:RECT,anchor:(i32,i32),_icon:bool)->(RECT,Pose,Pose){
    let(w,h)=bounds(rect);let scale=(36.0/w.max(h) as f32).clamp(0.012,0.35);
    let(x,y)=(anchor.0 as f32-w as f32*scale/2.0,anchor.1 as f32-h as f32*scale/2.0);
    let tiny=RECT{left:x.floor()as i32,top:y.floor()as i32,right:(x+w as f32*scale).ceil()as i32,bottom:(y+h as f32*scale).ceil()as i32};
    let host=union(rect,tiny);
    (host,Pose{x:(rect.left-host.left)as f32,y:(rect.top-host.top)as f32,scale:1.0},
     Pose{x:x-host.left as f32,y:y-host.top as f32,scale})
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
/// Screen pixels are never accepted merely because the capture API returned
/// success. In particular a fully black redirection surface can otherwise be
/// displayed for the entire animation. Sample the interior, not wallpaper
/// visible in the rounded corners. Truly black windows use the native path.
fn usable_pixels(pixels:&[u32],w:usize,h:usize)->bool{
    if w<32||h<32||pixels.len()!=w*h{return false}
    let mut visible=0;
    for y in 1..8{for x in 1..8{
        let p=pixels[(h*y/8)*w+w*x/8];
        if p&0x00ff_ffff!=0 && ((p>>16)&255).max((p>>8)&255).max(p&255)>12{visible+=1;}
    }}
    visible>=3
}
/// Screen captures have undefined alpha. Make window content explicitly
/// opaque; trim only the custom rounded corners (not the whole host).
fn normalize_pixels(pixels:&mut[u32],w:usize,h:usize,radius:usize){
    for p in pixels.iter_mut(){*p|=0xff00_0000;}
    let r=radius.min(w/2).min(h/2);
    if r==0{return}
    for y in 0..r{for x in 0..r{
        let dx=r as f32-x as f32-0.5;let dy=r as f32-y as f32-0.5;
        let alpha=(r as f32-(dx*dx+dy*dy).sqrt()+0.5).clamp(0.0,1.0);
        if alpha>=1.0{continue}
        for i in [y*w+x,y*w+(w-1-x),(h-1-y)*w+x,(h-1-y)*w+(w-1-x)]{
            let p=pixels[i];
            let ch=|s:u32| ((((p>>s)&255) as f32*alpha).round() as u32)<<s;
            pixels[i]=ch(24)|ch(16)|ch(8)|ch(0);
        }
    }}
}
/// Capture only the visible client for WinRust's self-drawn window frame.
unsafe fn capture_frame(w:HWND)->(RECT,bool){
    let ours=!GetPropW(w,wide("WinRust.ClientFrame").as_ptr()).is_null();
    if ours{
        let mut rect:RECT=zeroed();let mut p:POINT=zeroed();
        if GetClientRect(w,&mut rect)!=0&&ClientToScreen(w,&mut p)!=0{
            rect.left+=p.x;rect.right+=p.x;rect.top+=p.y;rect.bottom+=p.y;
            return (rect,true)
        }
    }
    let(l,t,r,b)=ui::live::frame_of(w as isize);
    (RECT{left:l,top:t,right:r,bottom:b},false)
}
/// Validated DXGI fallback in case screen DC capture is not available.
unsafe fn duplicate_pixels(rect:RECT,ctx:&ID3D11DeviceContext,dev:&ID3D11Device,adapter:&IDXGIAdapter1)->Option<Vec<u32>>{
    let(w,h)=bounds(rect);let mut i=0;
    while let Ok(output)=adapter.EnumOutputs(i){
        i+=1;
        let Ok(desc)=output.GetDesc()else{continue};
        let r=desc.DesktopCoordinates;
        let screen=RECT{left:r.left,top:r.top,right:r.right,bottom:r.bottom};
        if !contains(screen,rect)||desc.Rotation!=DXGI_MODE_ROTATION_IDENTITY{continue}
        let o=output.cast::<IDXGIOutput1>().ok()?;
        let dup=o.DuplicateOutput(dev).ok()?;
        let mut info=DXGI_OUTDUPL_FRAME_INFO::default();let mut resource:Option<IDXGIResource>=None;
        dup.AcquireNextFrame(40,&mut info,&mut resource).ok()?;
        let result=(||->Option<Vec<u32>>{
            let tex=resource?.cast::<ID3D11Texture2D>().ok()?;
            let desc=D3D11_TEXTURE2D_DESC{Width:w as u32,Height:h as u32,MipLevels:1,ArraySize:1,Format:DXGI_FORMAT_B8G8R8A8_UNORM,SampleDesc:DXGI_SAMPLE_DESC{Count:1,Quality:0},Usage:D3D11_USAGE_STAGING,CPUAccessFlags:D3D11_CPU_ACCESS_READ.0 as u32,..Default::default()};
            let mut stage=None;dev.CreateTexture2D(&desc,None,Some(&mut stage)).ok()?;
            let stage=stage?;
            let area=D3D11_BOX{left:(rect.left-r.left)as u32,top:(rect.top-r.top)as u32,front:0,right:(rect.right-r.left)as u32,bottom:(rect.bottom-r.top)as u32,back:1};
            ctx.CopySubresourceRegion(&stage,0,0,0,0,&tex,0,Some(&area));
            let mut mapped=D3D11_MAPPED_SUBRESOURCE::default();
            ctx.Map(&stage,0,D3D11_MAP_READ,0,Some(&mut mapped)).ok()?;
            let mut pixels=vec![0u32;w as usize*h as usize];
            for y in 0..h as usize{
                std::ptr::copy_nonoverlapping((mapped.pData as *const u8).add(y*mapped.RowPitch as usize),pixels.as_mut_ptr().add(y*w as usize).cast::<u8>(),w as usize*4);
            }
            ctx.Unmap(&stage,0);
            Some(pixels)
        })();
        let _=dup.ReleaseFrame();return result
    }
    None
}
/// BeginDraw documents IDXGISurface, then query its D3D texture. Always
/// EndDraw after a successful BeginDraw, even if the upload fails.
unsafe fn upload_pixels(w:i32,h:i32,pixels:&[u32],ctx:&ID3D11DeviceContext,surface:&IDCompositionSurface)->bool{
    let mut at=windows::Win32::Foundation::POINT::default();
    let Ok(dst)=surface.BeginDraw::<IDXGISurface>(None,&mut at)else{return false};
    let uploaded=if let Ok(tex)=dst.cast::<ID3D11Texture2D>(){
        let b=D3D11_BOX{left:at.x as u32,top:at.y as u32,front:0,right:at.x as u32+w as u32,bottom:at.y as u32+h as u32,back:1};
        ctx.UpdateSubresource(&tex,0,Some(&b),pixels.as_ptr().cast(),(w*4)as u32,0);
        true
    }else{false};
    let ended=surface.EndDraw().is_ok();ctx.Flush();
    uploaded&&ended
}
#[link(name="user32")] unsafe extern "system"{fn PrintWindow(window:HWND,dc:HDC,flags:u32)->i32;}
/// Where `rect` sits inside a picture of `base`, and whether it fits: the offset of its top-left corner.
fn crop_origin(base:RECT,rect:RECT)->Option<(usize,usize)>{
    if rect.left<base.left||rect.top<base.top||rect.right>base.right||rect.bottom>base.bottom{return None}
    Some(((rect.left-base.left) as usize,(rect.top-base.top) as usize))
}
/// Copies the `w`x`h` block at (`ox`,`oy`) out of `src` (`sw` wide); None when it does not lie inside.
fn crop(src:&[u32],sw:usize,ox:usize,oy:usize,w:usize,h:usize)->Option<Vec<u32>>{
    if w==0||h==0||ox+w>sw||src.len()<sw*(oy+h){return None}
    let mut out=Vec::with_capacity(w*h);
    for y in 0..h{let at=(oy+y)*sw+ox;out.extend_from_slice(&src[at..at+w]);}
    Some(out)
}
/// The window's own pixels, asked of the window itself (`PrintWindow`), not read off the screen: whatever lies over the window (another
/// window, a tooltip, a menu) is not in them, so it does not freeze into the shrinking picture. `client_base` is the client area
/// in screen coordinates for the bar's own self-drawn windows; any other window is printed whole and `rect` cut out of it. None when the
/// window does not answer within 100 ms (the bar's thread must not wait for a hung program) or paints nothing into it.
unsafe fn print_window(w:HWND,rect:RECT,client_base:Option<RECT>)->Option<Vec<u32>>{
    let mut answer=0usize;
    if SendMessageTimeoutW(w,WM_NULL,0,0,SMTO_ABORTIFHUNG|SMTO_BLOCK,100,&mut answer)==0{return None}
    let(base,flags)=match client_base{
        Some(c)=>(c,3u32), // PW_CLIENTONLY | PW_RENDERFULLCONTENT
        None=>{let mut r:RECT=zeroed();if GetWindowRect(w,&mut r)==0{return None}(r,2u32)}
    };
    let(bw,bh)=bounds(base);
    if bw<32||bh<32||bw>8192||bh>8192{return None}
    let(ox,oy)=crop_origin(base,rect)?;
    let(wd,ht)=bounds(rect);
    let screen=GetDC(null_mut());
    if screen.is_null(){return None}
    let mem=CreateCompatibleDC(screen);
    let mut info:BITMAPINFO=zeroed();
    info.bmiHeader.biSize=size_of::<BITMAPINFOHEADER>()as u32;
    info.bmiHeader.biWidth=bw;info.bmiHeader.biHeight=-bh;info.bmiHeader.biPlanes=1;info.bmiHeader.biBitCount=32;info.bmiHeader.biCompression=BI_RGB;
    let mut bits=null_mut();
    let dib=CreateDIBSection(screen,&info,DIB_RGB_COLORS,&mut bits,null_mut(),0);
    let mut out=None;
    if !mem.is_null()&&!dib.is_null()&&!bits.is_null(){
        let old=SelectObject(mem,dib);
        if PrintWindow(w,mem,flags)!=0{
            let all=std::slice::from_raw_parts(bits as *const u32,(bw*bh) as usize);
            out=crop(all,bw as usize,ox,oy,wd as usize,ht as usize);
        }
        SelectObject(mem,old);
    }
    if !dib.is_null(){DeleteObject(dib);}
    if !mem.is_null(){DeleteDC(mem);}
    ReleaseDC(null_mut(),screen);
    out
}
unsafe fn capture(w:HWND)->Option<Picture>{
    if GetForegroundWindow()!=w||IsIconic(w)!=0{note("capture skipped: not visible foreground");return None}
    let mut affinity=0u32;if GetWindowDisplayAffinity(w,&mut affinity)!=0&&affinity!=0{return None}
    let(rect,own_client)=capture_frame(w);
    let mut mi:MONITORINFO=zeroed();mi.cbSize=size_of::<MONITORINFO>()as u32;
    if GetMonitorInfoW(MonitorFromWindow(w,MONITOR_DEFAULTTONEAREST),&mut mi)==0{note("capture skipped: monitor unavailable");return None}
    let orig=rect;
    let rect=RECT{left:rect.left.max(mi.rcMonitor.left),top:rect.top.max(mi.rcMonitor.top),right:rect.right.min(mi.rcMonitor.right),bottom:rect.bottom.min(mi.rcMonitor.bottom)};
    let(wd,ht)=bounds(rect);if wd<32||ht<32||wd as u64*ht as u64*4>CACHE_LIMIT{return None}
    let Some((dc,ctx,dev,adapter))=desks_slide::motion_device()else{note("capture skipped: GPU device unavailable");return None};
    let _=DwmFlush();
    // CAPTUREBLT includes composed/layered windows; the ordinary SRCCOPY
    // fallback used before could report success with only a black surface.
    let mut shot=winrust_ui::gfx::Surface::new();
    // the window's own pixels first: a screen grab also takes whatever lies over the window and shrinks that along with it
    let own=print_window(w,rect,own_client.then_some(orig)).filter(|p|usable_pixels(p,wd as usize,ht as usize));
    let mut pixels=if let Some(p)=own{
        note("capture: window pixels (PrintWindow)");p
    }else if shot.grab(rect.left,rect.top,wd,ht)&&usable_pixels(shot.pixels(),wd as usize,ht as usize){
        note("capture: validated screen pixels");shot.pixels().to_vec()
    }else{
        let p=duplicate_pixels(rect,&ctx,&dev,&adapter)?;
        if !usable_pixels(&p,wd as usize,ht as usize){note("capture rejected: black or empty window");return None}
        note("capture: validated DXGI pixels");p
    };
    drop(shot);
    let work=mi.rcWork;
    let fills_height=(rect.top-work.top).abs()<=2&&(rect.bottom-work.bottom).abs()<=2;
    let touches_side=(rect.left-work.left).abs()<=2||(rect.right-work.right).abs()<=2;
    let round=own_client&&IsZoomed(w)==0&&!(fills_height&&touches_side)&&contains(rect,orig);
    let radius=if round{let dpi=windows_sys::Win32::UI::HiDpi::GetDpiForWindow(w);(16.0*dpi.max(96) as f32/96.0).round()as usize}else{0};
    normalize_pixels(&mut pixels,wd as usize,ht as usize,radius);
    let surface=dc.CreateSurface(wd as u32,ht as u32,DXGI_FORMAT_B8G8R8A8_UNORM,DXGI_ALPHA_MODE_PREMULTIPLIED).ok()?;
    if !upload_pixels(wd,ht,&pixels,&ctx,&surface){note("capture: DComp texture upload failed");return None}
    dc.Commit().ok()?;dc.WaitForCommitCompletion().ok()?;
    Some(Picture{rect,dc,surface})
}
unsafe extern "system" fn proc(hwnd:HWND,msg:u32,wp:WPARAM,lp:LPARAM)->LRESULT{
    match msg{WM_NCHITTEST=>HTTRANSPARENT as isize,WM_MOUSEACTIVATE=>MA_NOACTIVATE as isize,WM_ERASEBKGND=>1,_=>DefWindowProcW(hwnd,msg,wp,lp)}
}
pub unsafe fn stop(){
    if let Some(m)=LIVE.with_borrow_mut(|s|s.take()){KillTimer(m.bar,TIMER);drop(m);}
    if let Some(h)=HANDOFF.with_borrow_mut(|s|s.take()){KillTimer(h.motion.bar,HANDOFF_TIMER);drop(h);}
}
pub unsafe fn reset(){stop();CACHE.with_borrow_mut(|c|c.clear());ANCHOR.set(None);LAST_FRAME.set(None);}
/// A destroyed or independently restored window cannot reuse an old picture.
pub unsafe fn forget(w:HWND){
    CACHE.with_borrow_mut(|c|c.retain(|p|p.target!=w as isize));
    if LIVE.with_borrow(|s|s.as_ref().is_some_and(|m|m.restore&&m.target==w)){stop();}
}
/// Don't activate a delayed restore after the user changed foreground.
pub unsafe fn foreground(w:HWND){
    if LIVE.with_borrow(|s|s.as_ref().is_some_and(|m|m.restore&&w!=m.from&&w!=m.target&&w!=m.bar)) || HANDOFF.with_borrow(|s|s.as_ref().is_some_and(|h|w!=h.motion.from&&w!=h.motion.target&&w!=h.motion.bar)){stop();}
}
unsafe fn show(picture:Picture,anchor:(i32,i32),icon:bool,restore:bool,w:HWND,pid:u32,tid:u32,ms:u32)->Option<()>{
    let(host,full,tiny)=poses(picture.rect,anchor,icon);
    let(start,end)=if restore{(tiny,full)}else{(full,tiny)};
    let dc=&picture.dc;
    let class=wide("WinRustWindowMotionGpu");let hi=GetModuleHandleW(null());
    RegisterClassW(&WNDCLASSW{lpfnWndProc:Some(proc),hInstance:hi,lpszClassName:class.as_ptr(),..zeroed()});
    // A pure no-redirection DComp host has transparent space outside the
    // moving visual; a layered constant-alpha host can expose a black
    // backing rectangle. HTTRANSPARENT also passes taskbar-thread clicks.
    let ex=WS_EX_NOREDIRECTIONBITMAP|WS_EX_TRANSPARENT|WS_EX_NOACTIVATE|WS_EX_TOOLWINDOW|WS_EX_TOPMOST;
    let(wd,ht)=bounds(host);
    let hwnd=CreateWindowExW(ex,class.as_ptr(),null(),WS_POPUP,host.left,host.top,wd,ht,null_mut(),null_mut(),hi,null());
    if hwnd.is_null(){return None}let cover=Cover(hwnd);
    let disabled=1i32;
    let _=DwmSetWindowAttribute(hwnd,DWMWA_TRANSITIONS_FORCEDISABLED as u32,(&disabled as *const i32).cast(),4);
    let target=dc.CreateTargetForHwnd(whwnd(hwnd),true).ok()?;
    // DComp applies a visual's offset BEFORE its transform. Separate the
    // translation parent from the scaled child, so the anchor is not scaled.
    let root:IDCompositionVisual=dc.CreateVisual().ok()?;
    let visual:IDCompositionVisual=dc.CreateVisual().ok()?;
    let scale=dc.CreateScaleTransform().ok()?;
    scale.SetScaleX2(start.scale).ok()?;scale.SetScaleY2(start.scale).ok()?;
    visual.SetTransform(&scale).ok()?;
    visual.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR).ok()?;
    visual.SetContent(&picture.surface).ok()?;
    root.SetOffsetX2(start.x).ok()?;root.SetOffsetY2(start.y).ok()?;
    root.AddVisual(&visual,false,None::<&IDCompositionVisual>).ok()?;
    target.SetRoot(&root).ok()?;dc.Commit().ok()?;dc.WaitForCommitCompletion().ok()?;
    let bar=BAR.load(Relaxed) as HWND;if bar.is_null(){return None}
    // Prepare curves before changing the real window. If native motion
    // cannot be suppressed, don't present a second animation.
    let ax=curve(dc,start.x,end.x,ms,restore)?;let ay=curve(dc,start.y,end.y,ms,restore)?;
    let a_scale=curve(dc,start.scale,end.scale,ms,restore)?;
    let native=NativeTransition::suppress(w,pid,tid)?;
    // Show the initial pose once; later frames are compositor-generated.
    // A secondary bar can be in a different z-order band; explicitly stay above the app.
    if SetWindowPos(hwnd,HWND_TOPMOST,0,0,0,0,SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE|SWP_SHOWWINDOW)==0{return None}
    // Present the fully opaque initial frame before the real window changes.
    let _=DwmFlush();
    // Minimize while the opaque full-size cover is stationary. Starting
    // resize before SW_MINIMIZE has completed exposes the real HWND behind
    // the shrinking cover for a frame (ghosting).
    if !restore{
        minimize_from_bar(w);
        if IsIconic(w)==0{
            note("GPU transition aborted: real window did not minimize");
            return None
        }
        let _=DwmFlush();
    }
    root.SetOffsetX(&ax).ok()?;root.SetOffsetY(&ay).ok()?;
    scale.SetScaleX(&a_scale).ok()?;scale.SetScaleY(&a_scale).ok()?;
    dc.Commit().ok()?;
    // One completion timer, not a rendering timer. Keep the last opaque
    // frame visible until the actual restored window has presented.
    if SetTimer(bar,TIMER,ms+24,None)==0{return None}
    LIVE.set(Some(Motion{_cover:cover,bar,target:w,pid,tid,from:GetForegroundWindow(),restore,_target:target,_picture:picture,_native:native}));
    Some(())
}
/// True if the visual transition was accepted; false means act immediately.
pub unsafe fn begin(w:HWND,anchor:Option<(i32,i32)>,restore:bool)->bool{
    stop();let mode=i18n::style::window_motion();let motion=i18n::style::anim();
    note(&format!("request mode={mode:?} interface={motion:?} restore={restore} anchor={anchor:?}"));
    let disabled=if mode==WindowMotion::Off{Some("window motion Off")}else if motion==Anim::Off{Some("interface animation Off")}else if !desks_slide::may_animate(){Some("Windows accessibility/power policy")}else{None};
    if let Some(reason)=disabled{
        note(&format!("custom motion disabled: {reason}"));
        CACHE.with_borrow_mut(|c|c.clear());return false
    }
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
    if picture.is_none(){note(if restore{"native fallback: no cached window snapshot"}else{"native fallback: window capture failed"});}
    let ok=picture.is_some_and(|p|show(p,at,icon,restore,w,pid,tid,ms).is_some());
    note(&format!("GPU transition accepted={ok} origin={at:?} duration={ms}ms"));
    // No second thumbnail/opacity animation when capture is unavailable.
    // Use the single existing native restore/minimize path instead.
    ok
}
pub unsafe fn tick(bar:HWND){
    KillTimer(bar,TIMER);
    let Some(m)=LIVE.with_borrow_mut(|s|s.take())else{return};
    let mut pid=0;let tid=GetWindowThreadProcessId(m.target,&mut pid);
    let w=m.target;let fg=GetForegroundWindow();
    let restore=m.restore&&pid==m.pid&&tid==m.tid&&IsWindow(w)!=0&&IsIconic(w)!=0&&(fg==m.from||fg==m.bar||fg.is_null());
    if !restore{return}
    // bring() clears global animation state, but the local motion still owns
    // the cover and native-transition guard. Keep them through the handoff.
    bring(w);
    let started=GetTickCount64();
    if SetTimer(bar,HANDOFF_TIMER,15,None)!=0 {
        HANDOFF.set(Some(Handoff{motion:m,started}));
    }else{let _=DwmFlush();}
}
pub const RESTORE_HANDOFF_TIMER:usize=HANDOFF_TIMER;
pub unsafe fn handoff_tick(bar:HWND){
    let Some(h)=HANDOFF.with_borrow_mut(|s|s.take())else{KillTimer(bar,HANDOFF_TIMER);return};
    let m=&h.motion;let w=m.target;
    let mut pid=0;let tid=GetWindowThreadProcessId(w,&mut pid);
    let valid=IsWindow(w)!=0&&pid==m.pid&&tid==m.tid;
    let elapsed=GetTickCount64().saturating_sub(h.started);
    // Host-protocol windows acknowledge after submitting their new surface.
    // Third-party windows use their visibility and the compositor fence.
    let ready=valid&&IsIconic(w)==0&&IsWindowVisible(w)!=0&&!restore_pending(w);
    if valid&&!ready&&elapsed<900{
        HANDOFF.set(Some(h));return
    }
    KillTimer(bar,HANDOFF_TIMER);
    if ready{let _=DwmFlush();}
    drop(h);
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn rejects_black_capture_and_preserves_window_alpha(){
        let mut p=vec![0u32;64*64];
        assert!(!usable_pixels(&p,64,64));
        p.fill(0x00202020);
        assert!(usable_pixels(&p,64,64));
        normalize_pixels(&mut p,64,64,12);
        assert_eq!(p[0],0);
        assert_eq!(p[32*64+32],0xff202020);
        assert_eq!(p[63],0);
    }
    #[test]fn unsupported_policy_read_uses_default_instead_of_canceling_motion(){
        assert_eq!(previous_transition_policy(0,1),1);
        assert_eq!(previous_transition_policy(0,0),0);
        assert_eq!(previous_transition_policy(0x80070057u32 as i32,1),0);
    }
    #[test]fn the_window_is_cut_out_of_its_own_picture(){
        let base=RECT{left:100,top:50,right:104,bottom:53}; // 4x3 picture of the whole window
        let pic:Vec<u32>=(0..12).collect();
        let rect=RECT{left:101,top:51,right:103,bottom:53}; // the visible frame inside it: 2x2 from (1,1)
        assert_eq!(crop_origin(base,rect),Some((1,1)));
        assert_eq!(crop(&pic,4,1,1,2,2),Some(vec![5,6,9,10]));
        assert_eq!(crop_origin(base,RECT{left:99,top:50,right:103,bottom:53}),None,"a frame outside the picture is refused");
        assert_eq!(crop(&pic,4,3,0,2,1),None,"a block past the right edge is refused");
        assert_eq!(crop(&pic,4,0,2,4,2),None,"a block past the bottom is refused");
    }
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
