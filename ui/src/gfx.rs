//! Direct2D + DirectWrite drawing, shown through DirectComposition (or, as a fallback, layered windows).
//!
//! Everything is drawn in DIPs (the design's CSS pixels): the context's DPI is `96 * scale`, so the numbers from the
//! Obsidian mockup are used as they are, and D2D scales strokes, text and blur.
//!
//! One D3D11 device, one D2D device and one DirectComposition device serve the whole thread (the adapter the bar's monitor is
//! plugged into; WARP if that fails). Every [`Gfx`] draws with a device context of its own on that device, so bitmaps and
//! pictures are shared and the bar, the panels, the tip and the toast cost one device, not four.
//!
//! A [`Surface`] is one window's backing store, in one of two forms:
//! * a DirectComposition surface ([`Surface::composed`], windows made with [`window_ex`]): D2D draws into it on the GPU,
//!   [`Surface::present`] sets it as the window's visual with a whole-window opacity, and nothing is copied. Such a window has no
//!   per-pixel hit test, so what must not catch the mouse is cut out of it with [`shape`] (a window region);
//! * a 32-bit premultiplied DIB ([`Surface::new`]): the frame is drawn on the GPU, read back, and [`Surface::present`] hands it to
//!   `UpdateLayeredWindow` (transparent pixels click through). `--render`, `--render-panel`, the screen grab behind a panel's
//!   glass and the fallback without DirectComposition (`WINRUST_ULW=1`, or no DComp on this machine) use this form.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

thread_local! {
    static BENCH_END: std::cell::Cell<Option<std::time::Duration>> = const { std::cell::Cell::new(None) };
}

pub fn bench_start() { BENCH_END.set(Some(std::time::Duration::ZERO)); }
pub fn bench_end() -> std::time::Duration { BENCH_END.replace(None).unwrap_or_default() }

use windows::Win32::Foundation::{COLORREF, E_FAIL, HMODULE, HWND, POINT, SIZE};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device};
use windows::Win32::Graphics::DirectComposition::{DCompositionCreateDevice2, IDCompositionDesktopDevice, IDCompositionSurface, IDCompositionTarget, IDCompositionVisual3};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter, IDXGIDevice, IDXGIDevice3, IDXGIFactory1};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_COMPOSITE_MODE_SOURCE_OVER,
    D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_FILL_MODE_WINDING, D2D1_GRADIENT_STOP,
    D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    CLSID_D2D1ColorMatrix, CLSID_D2D1GaussianBlur, CLSID_D2D1Shadow, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_PROPERTIES,
    D2D1_COLORMATRIX_PROP_COLOR_MATRIX, D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
    D2D1_LAYER_PARAMETERS1, D2D1_PROPERTY_TYPE_MATRIX_5X4, ID2D1Geometry, ID2D1Image, D2D1_CAP_STYLE_FLAT, D2D1_CAP_STYLE_ROUND, D2D1_COMBINE_MODE_EXCLUDE, D2D1_COMBINE_MODE_INTERSECT,
    D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE, D2D1_DASH_STYLE_CUSTOM, D2D1_DASH_STYLE_SOLID, D2D1_DRAW_TEXT_OPTIONS, D2D1_ELLIPSE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2,
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_LINE_JOIN_MITER, D2D1_LINE_JOIN_ROUND,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES, D2D1_PROPERTY_TYPE_FLOAT, D2D1_PROPERTY_TYPE_VECTOR4,
    D2D1_ROUNDED_RECT, D2D1_SHADOW_PROP_BLUR_STANDARD_DEVIATION,
    D2D1_SHADOW_PROP_COLOR, D2D1_STROKE_STYLE_PROPERTIES1, D2D1_STROKE_TRANSFORM_TYPE_NORMAL, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
    D2D1CreateFactory, D2D1_PRIMITIVE_BLEND_COPY, D2D1_PRIMITIVE_BLEND_SOURCE_OVER, ID2D1Bitmap, ID2D1Bitmap1, ID2D1BitmapRenderTarget, ID2D1Device, ID2D1DeviceContext, ID2D1Factory1, ID2D1GradientStopCollection, ID2D1PathGeometry, ID2D1RenderTarget,
    ID2D1SolidColorBrush, ID2D1StrokeStyle1, D2D1_ANTIALIAS_MODE_ALIASED, D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_CPU_READ, D2D1_BITMAP_OPTIONS_TARGET,
    D2D1_BITMAP_PROPERTIES1, D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_MAP_OPTIONS_READ,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_METRICS, DWRITE_TEXT_RANGE, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWRITE_FONT_AXIS_TAG_OPTICAL_SIZE, DWRITE_FONT_AXIS_TAG_WEIGHT, DWRITE_FONT_AXIS_VALUE, DWRITE_FONT_FAMILY_MODEL_TYPOGRAPHIC,
    DWRITE_FONT_FEATURE, DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, DWRITE_HIT_TEST_METRICS, DWriteCreateFactory, IDWriteFactory, IDWriteFactory6,
    IDWriteFontCollection2, IDWriteFontSetBuilder1, IDWriteTextFormat, IDWriteTextLayout1,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, BitBlt, CAPTUREBLT, CombineRgn, CreateCompatibleDC,
    CreateDIBSection, CreateRectRgn, CreateRoundRectRgn, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HBITMAP, HDC, HGDIOBJ, HRGN,
    MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint, RGN_OR, ROP_CODE, ReleaseDC, SRCCOPY, SelectObject, SetWindowRgn,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICBitmapDitherTypeNone,
    WICBitmapPaletteTypeMedianCut,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, HICON, IsWindow, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOREDRAW, SWP_NOZORDER, SetWindowPos, ULW_ALPHA, UpdateLayeredWindow,
    LWA_ALPHA, SetLayeredWindowAttributes, WS_EX_LAYERED, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{HSTRING, IUnknown, Interface, Result, w};
use windows_numerics::{Matrix3x2, Vector2};

use super::svg::{self, Seg};
use winrust_common::style;

mod color;
mod device;
mod effects;
mod images;
mod mono;
mod para;
mod shapes;
mod surface;
mod text;
#[cfg(test)]
mod tests;

pub use color::*;
pub use device::*;
pub use effects::*;
pub use images::*;
pub use para::*;
pub use surface::*;
pub use text::*;

/// A rectangle in DIPs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    #[must_use]
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    #[must_use]
    pub fn cx(self) -> f32 {
        self.x + self.w / 2.0
    }

    #[must_use]
    pub fn cy(self) -> f32 {
        self.y + self.h / 2.0
    }

    #[must_use]
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    /// Shrinks every side by `d` (negative grows).
    #[must_use]
    pub fn inset(self, d: f32) -> Self {
        Self::new(self.x + d, self.y + d, self.w - 2.0 * d, self.h - 2.0 * d)
    }

    /// Scales around the centre, like CSS `transform: scale(k)`.
    #[must_use]
    pub fn scale(self, k: f32) -> Self {
        let (w, h) = (self.w * k, self.h * k);
        Self::new(self.cx() - w / 2.0, self.cy() - h / 2.0, w, h)
    }

    #[must_use]
    pub fn shift(self, dx: f32, dy: f32) -> Self {
        Self::new(self.x + dx, self.y + dy, self.w, self.h)
    }

    fn d2d(self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h }
    }
}

/// A baked picture that stays in the render target's memory: the blurred desktop behind a panel. It belongs to the device
/// it was made on, so a panel makes a new one each time it opens.
pub struct Picture {
    bmp: ID2D1Bitmap,
    /// The device it was made on: after a lost device it is not drawn.
    epoch: u32,
    /// Size in DIPs.
    pub w: f32,
    pub h: f32,
}

/// What one [`Gfx`] keeps on the device: its own device context (resources made on any context of the device are shared), the
/// context the frame in progress is drawn with, and the bitmaps cached for it. Rebuilt when the device is.
struct Device {
    epoch: u32,
    /// The context that makes resources and draws DIB frames.
    ctx: ID2D1DeviceContext,
    /// What `ctx` targets between DIB frames: an off-screen target made from a context takes its pixel format from the
    /// context's target, so it must always have one.
    idle: ID2D1Bitmap1,
    /// The context of the frame in progress: `ctx`, or the one a DirectComposition surface hands out.
    cur: ID2D1DeviceContext,
    /// Where the frame's origin is on its target (a DirectComposition surface sits somewhere inside a shared texture), DIPs.
    base: Matrix3x2,
    brush: ID2D1SolidColorBrush,
    icons: HashMap<usize, ID2D1Bitmap>,
    shadows: HashMap<[u32; 6], (ID2D1Bitmap, f32)>,
    /// The last number of `RETIRED` this device has applied to `icons` and `shadows`.
    retired: u64,
    /// Gradient stop collections by their stops (a separator's gradient is the same every frame).
    grads: HashMap<Vec<u32>, ID2D1GradientStopCollection>,
}

/// Icons destroyed by their owners, numbered in order. A handle value is reused by the next icon the system creates, so a cache
/// keyed by it must drop an icon's bitmaps before that: every device applies what it has not seen at its next icon lookup.
static RETIRED: std::sync::Mutex<Vec<(u64, usize)>> = std::sync::Mutex::new(Vec::new());

/// An icon is about to be destroyed (call this before `DestroyIcon`, from any thread): its cached bitmaps and shadow go.
pub fn retire_icon(icon: HICON) {
    let mut r = RETIRED.lock().unwrap();
    let n = r.last().map_or(1, |e| e.0 + 1);
    r.push((n, icon.0 as usize));
    if r.len() > 512 {
        r.remove(0);
    }
}

fn drop_icon(d: &mut Device, key: usize) {
    d.icons.remove(&key);
    d.shadows.retain(|k, _| !(k[5] == 1 && (k[0] as usize | (k[1] as usize) << 32) == key)); // the icon's silhouettes (`icon_shadow`)
}

/// How many text layouts a generation of the cache holds (see `Gfx::layouts`).
const LAYOUTS_PER_GENERATION: usize = 2048;

type LayoutKey = (String, Option<&'static str>, u32, u16, u32, bool, u32, u32, u8, bool);

/// The renderer: factories, the device, and caches of geometry and text formats.
pub struct Gfx {
    factory: ID2D1Factory1,
    dwrite: IDWriteFactory,
    wic: IWICImagingFactory,
    round: ID2D1StrokeStyle1,
    dev: Option<Device>,
    paths: HashMap<&'static str, Option<ID2D1PathGeometry>>,
    formats: HashMap<(Option<&'static str>, u32, u16), IDWriteTextFormat>,
    /// Two generations of text layouts: when `layouts` fills up it becomes `layouts_old` and the older one is let go, so what a
    /// list scrolled past a moment ago is still there, and what is in use is never dropped all at once.
    layouts: HashMap<LayoutKey, IDWriteTextLayout1>,
    layouts_old: HashMap<LayoutKey, IDWriteTextLayout1>,
    /// How many layouts a generation holds. A layout costs ~18 KB of private memory whatever its text, so a renderer that draws
    /// a few hundred strings a frame (the bar's) is given a budget far under the default, which is made for long lists.
    layout_budget: usize,
    /// The built-in Inter, when the system can use it.
    inter: Option<(IDWriteFactory6, IDWriteFontCollection2)>,
    emoji: Option<IDWriteFontCollection2>,
    face: &'static str,
    scale: f32,
}

impl Gfx {
    /// Needs COM initialised on this thread (WIC).
    pub fn new(scale: f32) -> Result<Self> {
        let s = shared()?;
        Ok(Self {
            factory: s.factory.clone(),
            dwrite: s.dwrite.clone(),
            wic: s.wic.clone(),
            round: s.round.clone(),
            dev: None,
            paths: HashMap::new(),
            formats: HashMap::new(),
            layouts: HashMap::new(),
            layouts_old: HashMap::new(),
            layout_budget: LAYOUTS_PER_GENERATION,
            inter: s.inter.clone(),
            emoji: s.emoji.clone(),
            face: s.face,
            scale,
        })
    }

    /// Device pixels per DIP.
    #[must_use]
    pub const fn scale(&self) -> f32 {
        self.scale
    }

    /// How many text layouts one generation of the cache holds (two generations are kept, see `layouts`). It must cover the
    /// strings one frame draws and measures: below that every frame makes layouts again. The default is made for lists of
    /// thousands of rows; a renderer of small panels is better with a few hundred.
    pub fn set_layout_budget(&mut self, per_generation: usize) {
        self.layout_budget = per_generation.max(1);
    }

    /// Lets go of the older generation of text layouts (what has not been asked for since the cache last turned over): a panel
    /// that closed calls it, so what it showed once does not stay for the life of the process, while what it showed last, which
    /// the next opening draws again, does.
    pub fn shed_layouts(&mut self) {
        self.layouts_old = HashMap::new();
    }

    /// The window moved to a screen of another DPI: the next frame is drawn at the new scale. What was made for the old one (the
    /// device context, the bitmaps cached for it) goes; layouts and paths are in DIPs and stay.
    pub fn set_scale(&mut self, scale: f32) {
        if (self.scale - scale).abs() > f32::EPSILON {
            self.scale = scale;
            self.dev = None;
        }
    }

    /// Drops every cached icon bitmap (a panel that drew icons it does not own, whose handles may be reused).
    pub fn forget_icons(&mut self) {
        if let Some(d) = self.dev.as_mut() {
            d.icons.clear();
            d.shadows.retain(|k, _| k[5] != 1);
        }
    }

    /// DIPs to whole device pixels.
    #[must_use]
    pub fn px(&self, dip: f32) -> i32 {
        (dip * self.scale).round() as i32
    }

    fn device(&mut self) -> Result<&mut Device> {
        let d = dev()?;
        if self.dev.as_ref().is_none_or(|x| x.epoch != d.epoch) {
            // SAFETY: a context and a brush on the thread's device; the objects are owned by `Device`.
            let dev = unsafe {
                let ctx = d.d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
                ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE); // ClearType needs an opaque target
                ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                ctx.SetDpi(96.0 * self.scale, 96.0 * self.scale);
                let brush = ctx.CreateSolidColorBrush(&Rgba::TRANSPARENT.d2d(), None)?;
                let idle = ctx.CreateBitmap(
                    D2D_SIZE_U { width: 1, height: 1 },
                    None,
                    0,
                    &D2D1_BITMAP_PROPERTIES1 {
                        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                        dpiX: 96.0,
                        dpiY: 96.0,
                        bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
                        ..Default::default()
                    },
                )?;
                ctx.SetTarget(&idle);
                Device { epoch: d.epoch, cur: ctx.clone(), ctx, idle, base: Matrix3x2::identity(), brush, icons: HashMap::new(), shadows: HashMap::new(), retired: 0, grads: HashMap::new() }
            };
            self.dev = Some(dev);
        }
        Ok(self.dev.as_mut().expect("device was just created"))
    }

    /// Paints one frame of `w`×`h` device pixels into `surf`; `draw` gets a cleared, transparent canvas in DIPs.
    pub fn paint(&mut self, surf: &mut Surface, w: i32, h: i32, draw: impl FnOnce(&mut Canvas<'_>)) -> Result<()> {
        if w <= 0 || h <= 0 {
            return Ok(());
        }
        let r = if surf.composed { self.paint_comp(surf, w, h, false, draw) } else { self.paint_dib(surf, w, h, draw) };
        if let Err(e) = &r
            && device_gone(e)
        {
            lose_device();
        }
        r
    }

    /// Application client drawing: reserve a small GPU allocation bucket while
    /// live resizing, but always clear and paint the exact current viewport.
    /// Other surfaces (panels, taskbar, shadows) retain exact-size semantics.
    pub(crate) fn paint_window(&mut self, surf: &mut Surface, w: i32, h: i32, draw: impl FnOnce(&mut Canvas<'_>)) -> Result<()> {
        if !surf.composed || w <= 0 || h <= 0 {
            return self.paint(surf, w, h, draw);
        }
        let r = self.paint_comp(surf, w, h, true, draw);
        if let Err(e) = &r && device_gone(e) { lose_device(); }
        r
    }

    /// A frame into the surface's DirectComposition texture: no copy at all.
    fn paint_comp(&mut self, surf: &mut Surface, w: i32, h: i32, bucket: bool, draw: impl FnOnce(&mut Canvas<'_>)) -> Result<()> {
        let d = dev()?;
        let epoch = self.device()?.epoch;
        let dc = d.dcomp.as_ref().ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        let up = |n: i32| if bucket { n.checked_add(127).map_or(n, |v| v / 128 * 128) } else { n };
        let (aw, ah) = (up(w), up(h));
        if surf.comp.as_ref().is_none_or(|c| c.w != aw || c.h != ah || c.epoch != epoch) {
            // SAFETY: surface creation on the composition device.
            let s = unsafe { dc.CreateSurface(aw as u32, ah as u32, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED)? };
            if let Some(old) = surf.comp.replace(Comp { surf: s, w: aw, h: ah, frame_size: (0, 0), epoch, bound: Cell::new(None) }) {
                old.bound.set(None); // the window keeps showing it until the new one is presented
            }
        }
        let comp = surf.comp.as_ref().expect("surface was just made");
        let s = self.scale;
        let mut off = POINT::default();
        // SAFETY: BeginDraw hands out the surface's context; everything drawn stays inside the clip until EndDraw.
        let ctx: ID2D1DeviceContext = unsafe { comp.surf.BeginDraw(None, &mut off)? };
        let base = Matrix3x2::translation(off.x as f32 / s, off.y as f32 / s);
        // SAFETY: setting the state of the context for this frame.
        unsafe {
            ctx.SetDpi(96.0 * s, 96.0 * s);
            ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            ctx.SetTransform(&base);
            // Clear even the unused capacity: it must not expose an old frame
            // when the native client grows before the next composition commit.
            ctx.PushAxisAlignedClip(&D2D_RECT_F { left: 0.0, top: 0.0, right: aw as f32 / s, bottom: ah as f32 / s }, D2D1_ANTIALIAS_MODE_ALIASED);
            ctx.Clear(Some(&Rgba::TRANSPARENT.d2d()));
            ctx.PopAxisAlignedClip();
            ctx.PushAxisAlignedClip(&D2D_RECT_F { left: 0.0, top: 0.0, right: w as f32 / s, bottom: h as f32 / s }, D2D1_ANTIALIAS_MODE_ALIASED);
        }
        {
            let dv = self.dev.as_mut().expect("device was just made");
            dv.cur = ctx.clone();
            dv.base = base;
        }
        draw(&mut Canvas { g: self });
        let started = BENCH_END.with(|b| b.get().map(|_| std::time::Instant::now()));
        // SAFETY: matches the BeginDraw above.
        let end = unsafe {
            ctx.PopAxisAlignedClip();
            comp.surf.EndDraw()
        };
        if let Some(started) = started {
            BENCH_END.with(|b| b.set(b.get().map(|d| d + started.elapsed())));
        }
        let dv = self.dev.as_mut().expect("device was just made");
        dv.cur = dv.ctx.clone();
        dv.base = Matrix3x2::identity();
        if end.is_ok() {
            if let Some(comp) = surf.comp.as_mut() { comp.frame_size = (w, h); }
        }
        end
    }

    /// A frame drawn on the GPU into a bitmap, read back and copied into the surface's DIB.
    fn paint_dib(&mut self, surf: &mut Surface, w: i32, h: i32, draw: impl FnOnce(&mut Canvas<'_>)) -> Result<()> {
        if !surf.ensure(w, h) {
            return Ok(());
        }
        let ctx = self.device()?.ctx.clone();
        let epoch = self.dev.as_ref().map_or(0, |d| d.epoch);
        if surf.gpu.as_ref().is_none_or(|g| g.epoch != epoch || g.w != w || g.h != h) {
            let props = |bitmap_options| D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: bitmap_options,
                ..Default::default()
            };
            let size = D2D_SIZE_U { width: w as u32, height: h as u32 };
            // SAFETY: two bitmaps of the frame's size on the thread's device.
            surf.gpu = Some(unsafe {
                Gpu {
                    target: ctx.CreateBitmap(size, None, 0, &props(D2D1_BITMAP_OPTIONS_TARGET))?,
                    copy: ctx.CreateBitmap(size, None, 0, &props(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW))?,
                    epoch,
                    w,
                    h,
                }
            });
        }
        let gpu = surf.gpu.as_ref().expect("bitmaps were just made");
        // SAFETY: the target is ours alone for the frame.
        unsafe {
            ctx.SetTarget(&gpu.target);
            ctx.BeginDraw();
            ctx.SetTransform(&Matrix3x2::identity());
            ctx.Clear(Some(&Rgba::TRANSPARENT.d2d()));
        }
        draw(&mut Canvas { g: self });
        let started = BENCH_END.with(|b| b.get().map(|_| std::time::Instant::now()));
        // SAFETY: matches the BeginDraw above; the copy is mapped for reading only for the time of the row copy, into the
        // DIB that holds `w * h` pixels.
        let end = unsafe {
            let end = ctx.EndDraw(None, None);
            ctx.SetTarget(&self.dev.as_ref().expect("device was just made").idle);
            end.and_then(|()| {
                gpu.copy.CopyFromBitmap(None, &gpu.target, None)?;
                let m = gpu.copy.Map(D2D1_MAP_OPTIONS_READ)?;
                let row = w as usize * 4;
                for y in 0..h as usize {
                    std::ptr::copy_nonoverlapping(m.bits.add(y * m.pitch as usize), surf.bits.cast::<u8>().add(y * row), row);
                }
                gpu.copy.Unmap()
            })
        };
        if let Some(started) = started {
            BENCH_END.with(|b| b.set(b.get().map(|d| d + started.elapsed())));
        }
        end
    }

    fn path(&mut self, d: &'static str) -> Option<ID2D1PathGeometry> {
        if let Some(p) = self.paths.get(d) {
            return p.clone();
        }
        let geo = svg::parse(d).ok().and_then(|segs| build_path(&self.factory, &segs).ok());
        self.paths.insert(d, geo.clone());
        geo
    }
}

fn build_path(factory: &ID2D1Factory1, segs: &[Seg]) -> Result<ID2D1PathGeometry> {
    let v = |p: svg::Pt| Vector2 { X: p.x, Y: p.y };
    // SAFETY: a fresh geometry is filled through its own sink and closed once.
    unsafe {
        let geo = factory.CreatePathGeometry()?;
        let sink = geo.Open()?;
        sink.SetFillMode(D2D1_FILL_MODE_WINDING);
        let mut open = false;
        for s in segs {
            match *s {
                Seg::Move(p) => {
                    if open {
                        sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    }
                    sink.BeginFigure(v(p), D2D1_FIGURE_BEGIN_FILLED);
                    open = true;
                }
                Seg::Line(p) if open => sink.AddLine(v(p)),
                Seg::Cubic(a, b, c) if open => sink.AddBezier(&D2D1_BEZIER_SEGMENT { point1: v(a), point2: v(b), point3: v(c) }),
                Seg::Close if open => {
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    open = false;
                }
                _ => {}
            }
        }
        if open {
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
        }
        sink.Close()?;
        geo.cast()
    }
}

/// Drawing operations for one frame. Coordinates and sizes are DIPs.
pub struct Canvas<'a> {
    g: &'a mut Gfx,
}

impl Canvas<'_> {
    fn dev(&mut self) -> &mut Device {
        self.g.dev.as_mut().expect("a frame always has a device")
    }

    fn brush(&mut self, c: Rgba) -> ID2D1SolidColorBrush {
        let b = self.dev().brush.clone();
        // SAFETY: setting a brush colour.
        unsafe { b.SetColor(&c.d2d()) };
        b
    }

    /// The gradient stop collection of stops (made once, kept: the same gradient is drawn every frame).
    fn stops(&mut self, stops: &[D2D1_GRADIENT_STOP]) -> Option<ID2D1GradientStopCollection> {
        let key: Vec<u32> = stops.iter().flat_map(|s| [s.position.to_bits(), s.color.r.to_bits(), s.color.g.to_bits(), s.color.b.to_bits(), s.color.a.to_bits()]).collect();
        if let Some(c) = self.dev().grads.get(&key) {
            return Some(c.clone());
        }
        let rt = self.own();
        // SAFETY: a stop collection on the thread's device.
        let coll = unsafe { rt.CreateGradientStopCollection(stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()? };
        let grads = &mut self.dev().grads;
        if grads.len() > 64 {
            grads.clear();
        }
        grads.insert(key, coll.clone());
        Some(coll)
    }

    /// The context of the frame in progress (what is drawn goes through it).
    fn rt(&mut self) -> ID2D1RenderTarget {
        self.dev().cur.clone().into()
    }

    /// The renderer's own context: it makes the bitmaps, effects and off-screen targets, which any context of the device draws.
    fn own(&mut self) -> ID2D1RenderTarget {
        self.dev().ctx.clone().into()
    }

    /// Device pixels per DIP.
    #[must_use]
    pub fn scale(&self) -> f32 {
        self.g.scale
    }
}
