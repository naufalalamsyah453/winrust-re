//! The Start button stores only a normalized premultiplied bitmap, never a source path.
use std::{cell::RefCell, io::Read, path::Path, sync::atomic::{AtomicBool, AtomicUsize, Ordering}};
use winrust_common::reg;
use winrust_ui::{
    core::App, frame::{Button, Cx, Frame, Id, Mods},
    gfx::{Align, Canvas, Font, Picture, Rect, Sample},
    widgets::{button::{button, Kind}, caption, explorer as ex, picker::{Choice, Picker}},
    window::{post, run, Options},
};

const SIDE: u32 = 96;
const KEY: &str = r"HKCU\Software\WinRust\Topbar";
const VALUE: &str = "StartIcon96";
const TYPES: &[&str] = &["png", "ico", "jpg", "jpeg", "bmp"];
pub const CHANGED: u32 = 0x8048;
static REVISION: AtomicUsize = AtomicUsize::new(1);
static OPEN: AtomicBool = AtomicBool::new(false);

fn unpack(bytes: &[u8]) -> Option<Vec<u32>> {
    if bytes.len() != (SIDE * SIDE * 4) as usize { return None; }
    let mut visible = false;
    let mut out = Vec::with_capacity(bytes.len()/4);
    for p in bytes.chunks_exact(4) {
        if p[..3].iter().any(|&v| v > p[3]) { return None; }
        visible |= p[3] != 0;
        out.push(u32::from_le_bytes([p[0],p[1],p[2],p[3]]));
    }
    visible.then_some(out)
}

fn load() -> Option<Vec<u32>> {
    unpack(&reg::fixed_binary(&reg::user_path(KEY), VALUE, SIDE * SIDE * 4)?)
}

pub fn save(pixels: Option<&[u32]>) -> bool {
    let key = reg::user_path(KEY);
    let ok = match pixels {
        Some(px) => {
            let bytes: Vec<_> = px.iter().flat_map(|p| p.to_le_bytes()).collect();
            unpack(&bytes).is_some() && reg::set_binary(&key, VALUE, &bytes)
        }
        None => reg::delete_value(&key, VALUE),
    };
    if ok {
        REVISION.fetch_add(1, Ordering::Release);
        let hwnd = crate::BAR.load(Ordering::Relaxed) as isize;
        if hwnd != 0 { post(hwnd, CHANGED, 0, 0); }
    }
    ok
}

#[derive(Default)]
struct Icon {
    pixels: Option<Vec<u32>>,
    picture: Option<Picture>,
}
impl Icon {
    fn draw(&mut self, c: &mut Canvas<'_>, x: f32, y: f32, size: f32) -> bool {
        let Some(px) = &self.pixels else { return false };
        if self.picture.as_ref().is_none_or(|p| !c.is_current(p)) {
            self.picture = c.pixels(px, SIDE as i32, SIDE as i32);
        }
        let Some(pic) = &self.picture else { return false };
        c.picture_in(pic, Rect::new(x-size/2.0,y-size/2.0,size,size),0.0,1.0,Sample::Smooth);
        true
    }
}
thread_local! {
    static CACHE: RefCell<(usize,Icon)> = RefCell::new((0,Icon::default()));
}

pub fn paint(c: &mut Canvas<'_>, x: f32, y: f32) -> bool {
    CACHE.with(|cache| {
        let mut state = cache.borrow_mut();
        let rev = REVISION.load(Ordering::Acquire);
        if state.0 != rev {
            *state = (rev, Icon { pixels: load(), picture: None });
        }
        state.1.draw(c,x,y,20.0)
    })
}

fn fit(w: u32, h: u32) -> Option<(u32,u32)> {
    if w == 0 || h == 0 || w > 8192 || h > 8192 || w*h > 32 << 20 { return None; }
    let side = w.max(h);
    let scale = |n: u32| ((n*SIDE + side/2)/side).max(1);
    Some((scale(w),scale(h)))
}

fn decode(path: &Path) -> Option<Vec<u32>> {
    use windows::Win32::{Graphics::Imaging::*, System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER}};
    let ext = path.extension()?.to_str()?;
    if !TYPES.iter().any(|s| s.eq_ignore_ascii_case(ext)) || !path.is_file() { return None; }
    const LIMIT: u64 = 8 << 20;
    let mut data = Vec::new();
    std::fs::File::open(path).ok()?.take(LIMIT+1).read_to_end(&mut data).ok()?;
    if data.is_empty() || data.len() > LIMIT as usize { return None; }
    // SAFETY: the window host initialized COM. The stream and decoder are dropped before data.
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory,None,CLSCTX_INPROC_SERVER).ok()?;
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromMemory(&data).ok()?;
        let dec = wic.CreateDecoderFromStream(&stream,std::ptr::null(),WICDecodeMetadataCacheOnDemand).ok()?;
        let mut best = None;
        let mut score = 0;
        for i in 0..dec.GetFrameCount().ok()?.min(64) {
            let frame = dec.GetFrame(i).ok()?;
            let (mut w,mut h) = (0,0);
            frame.GetSize(&mut w,&mut h).ok()?;
            if let Some((pw,ph)) = fit(w,h) {
                if w*h > score { best = Some((frame,pw,ph)); score = w*h; }
            }
        }
        let (frame,w,h) = best?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&frame,&GUID_WICPixelFormat32bppPBGRA,WICBitmapDitherTypeNone,None,0.0,WICBitmapPaletteTypeMedianCut).ok()?;
        let scaler = wic.CreateBitmapScaler().ok()?;
        scaler.Initialize(&conv,w,h,WICBitmapInterpolationModeFant).ok()?;
        let mut src = vec![0u8;(w*h*4) as usize];
        scaler.CopyPixels(std::ptr::null(),w*4,&mut src).ok()?;
        let mut dst = vec![0u8;(SIDE*SIDE*4) as usize];
        for (y,row) in src.chunks_exact((w*4) as usize).enumerate() {
            let offset = (((SIDE-h)/2+y as u32)*SIDE+(SIDE-w)/2) as usize*4;
            dst[offset..offset+row.len()].copy_from_slice(row);
        }
        unpack(&dst)
    }
}

const CHOOSE: Id = 70;
const RESET: Id = 71;
const APPLY: Id = 72;
const CANCEL: Id = 73;

struct Editor {
    icon: Icon,
    picker: Option<Picker>,
    status: String,
}
impl Editor {
    fn finish(&mut self, choice: Choice, cx: &mut Cx) {
        if let Choice::Open(paths) = choice {
            let Some(px) = paths.first().and_then(|p| decode(p)) else {
                cx.toast("Choose a visible PNG, ICO, JPG or BMP up to 8 MB.", None);
                return;
            };
            self.icon = Icon { pixels: Some(px), picture: None };
            self.status = paths[0].file_name().unwrap_or_default().to_string_lossy().into_owned();
        }
        self.picker = None;
        cx.focus(CHOOSE);
        cx.invalidate();
    }
}
impl App for Editor {
    fn title(&self) -> String { "Start button icon".into() }
    fn min_size(&self) -> (f32,f32) { (460.0,380.0) }
    fn caption_height(&self) -> f32 { 36.0 }
    fn draw(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
        let (w,h) = f.size;
        c.fill(Rect::new(0.0,0.0,w,h),0.0,ex::WIN);
        let cap = Rect::new(0.0,0.0,w,36.0);
        c.fill(cap,0.0,ex::BAR);
        let right = caption::window_buttons(c,f,cap);
        c.text_fit("Start button icon",Rect::new(16.0,0.0,right-24.0,36.0),ex::BODY_M,ex::T1,Align::Start);
        if let Some(p) = &mut self.picker {
            p.draw(c,f,Rect::new(0.0,36.0,w,h-36.0));
            return;
        }
        let mid = w/2.0;
        let y = (h-36.0)/2.0;
        c.text_fit("Preview",Rect::new(20.0,y-118.0,w-40.0,30.0),Font::new(18.0,600),ex::T1,Align::Center);
        for (x, size) in [(mid-58.0,64.0),(mid+58.0,20.0)] {
            c.fill(Rect::new(x-50.0,y-72.0,100.0,100.0),12.0,ex::BAR);
            if !self.icon.draw(c,x,y-22.0,size) {
                for (a,b) in crate::ui::icons::START_SQUARES {
                    let u = size/24.0;
                    c.fill(Rect::new(x+(a-12.0)*u,y-22.0+(b-12.0)*u,7.5*u,7.5*u),1.8*u,ex::accent());
                }
            }
        }
        c.text_fit(&self.status,Rect::new(20.0,y+34.0,w-40.0,24.0),ex::BODY_M,ex::T1,Align::Center);
        c.text_fit("PNG, ICO, JPG or BMP  ·  Up to 8 MB",Rect::new(20.0,y+58.0,w-40.0,22.0),ex::SMALL,ex::T2,Align::Center);
        button(c,f,CHOOSE,Rect::new(mid-135.0,y+88.0,130.0,32.0),"Choose image…",Kind::Quiet);
        button(c,f,RESET,Rect::new(mid+5.0,y+88.0,130.0,32.0),"Restore default",Kind::Quiet);
        button(c,f,CANCEL,Rect::new(w-208.0,h-48.0,90.0,32.0),"Cancel",Kind::Quiet);
        button(c,f,APPLY,Rect::new(w-108.0,h-48.0,90.0,32.0),"Apply",Kind::Accent);
    }
    fn click(&mut self,id:Id,b:Button,_:f32,_:f32,cx:&mut Cx) {
        if b != Button::Left { return; }
        if let Some(p) = &mut self.picker {
            if let Some(choice) = p.click(id,b,cx) { self.finish(choice,cx); }
            return;
        }
        match id {
            CHOOSE => self.picker = Some(Picker::open_filtered(None,"Choose Start icon","Images",TYPES,cx).local_only()),
            RESET => { self.icon = Icon::default(); self.status = "Default".into(); }
            CANCEL => cx.close_window(),
            APPLY => {
                if save(self.icon.pixels.as_deref()) { cx.close_window(); }
                else { cx.toast("Could not save the Start icon.",None); }
            }
            _ => {}
        }
        cx.invalidate();
    }
    fn close(&mut self,cx:&mut Cx)->bool {
        if self.picker.is_some() { self.finish(Choice::Cancel,cx); false } else { true }
    }
    fn key(&mut self,vk:u32,mods:Mods,cx:&mut Cx)->bool {
        if let Some(p) = &mut self.picker {
            let (used,choice) = p.key(vk,mods,cx);
            if let Some(choice) = choice { self.finish(choice,cx); }
            return used;
        }
        if vk == 0x1b { cx.close_window(); return true; }
        false
    }
    fn down(&mut self,id:Id,b:Button,x:f32,_:f32,cx:&mut Cx){if b==Button::Left{if let Some(p)=&mut self.picker{p.down(id,x,cx);}}}
    fn drag(&mut self,id:Id,x:f32,_:f32,cx:&mut Cx){if let Some(p)=&mut self.picker{p.drag(id,x,cx);}}
    fn release(&mut self,id:Id,_:&mut Cx){if let Some(p)=&mut self.picker{p.release(id);}}
    fn text(&mut self,v:&str,cx:&mut Cx){if let Some(p)=&mut self.picker{p.text(v,cx);}}
    fn wheel(&mut self,_:Option<Id>,_:f32,dy:f32,_:Mods,cx:&mut Cx){if let Some(p)=&mut self.picker{p.wheel(dy,cx);}}
    fn wake(&mut self,cx:&mut Cx){if let Some(p)=&mut self.picker{p.poll(cx);}}
}

pub fn edit() {
    if OPEN.swap(true,Ordering::AcqRel) { return; }
    if std::thread::Builder::new().name("start-icon".into()).spawn(|| {
        struct Guard;
        impl Drop for Guard { fn drop(&mut self) { OPEN.store(false,Ordering::Release); } }
        let _guard = Guard;
        let pixels = load();
        let status = if pixels.is_some() { "Custom icon" } else { "Default" }.into();
        let app = Editor { icon: Icon { pixels, picture: None }, picker: None, status };
        run(Box::new(app),Options { class:"WinRustStartIcon",size:(680.0,504.0),icon:0,place_file:None });
    }).is_err() { OPEN.store(false,Ordering::Release); }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_aspect_and_rejects_oversized_images() {
        assert_eq!(fit(512,256),Some((96,48)));
        assert_eq!(fit(12,24),Some((48,96)));
        assert_eq!(fit(1,8192),Some((1,96)));
        assert_eq!(fit(0,1),None);
        assert_eq!(fit(8192,8192),None);
        assert_eq!(fit(u32::MAX,1),None);
    }
    #[test]
    fn bad_cache_and_invisible_icons_fall_back() {
        let mut bytes = vec![0;(SIDE*SIDE*4) as usize];
        assert!(unpack(&bytes).is_none());
        bytes[0] = 128;
        assert!(unpack(&bytes).is_none());
        bytes[3] = 128;
        assert_eq!(unpack(&bytes).unwrap()[0],0x80000080);
        assert!(unpack(&bytes[1..]).is_none());
    }
    #[test]
    fn png_keeps_alpha_and_transparent_padding() {
        use windows::Win32::System::Com::{CoInitializeEx,CoUninitialize,COINIT_APARTMENTTHREADED};
        let path = std::env::temp_dir().join(format!("winrust-start-{}.png",std::process::id()));
        let png: &[u8] = &[137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 1, 8, 6, 0, 0, 0, 244, 34, 127, 138, 0, 0, 0, 14, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 208, 0, 194, 0, 14, 253, 2, 255, 157, 188, 41, 45, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130];
        let mut file = std::fs::File::create_new(&path).unwrap();
        std::io::Write::write_all(&mut file,png).unwrap();
        drop(file);
        let pixels = unsafe {
            CoInitializeEx(None,COINIT_APARTMENTTHREADED).ok().unwrap();
            let result = decode(&path);
            CoUninitialize();
            result
        };
        std::fs::remove_file(path).unwrap();
        let px = pixels.unwrap();
        assert_eq!(px[0],0);
        assert_eq!(px[48*96+48] >> 24,128);
        assert_eq!(px[95*96],0);
    }
}
