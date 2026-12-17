use super::*;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

fn gfx() -> Gfx {
    // SAFETY: COM for WIC on the test thread.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok() };
    Gfx::new(1.0).expect("direct2d")
}

fn frame(g: &mut Gfx, s: &mut Surface) {
    g.paint(s, 64, 32, |c| {
        c.fill(Rect::new(4.0, 4.0, 40.0, 20.0), 6.0, Rgba::hex(0x3366cc).alpha(0.8));
        c.text("Ab", Rect::new(6.0, 4.0, 40.0, 20.0), Font::new(13.0, 600), Rgba::pure_white(1.0), Align::Start);
    })
    .expect("a frame");
}

#[test]
fn a_dark_literal_becomes_its_light_token_and_keeps_its_alpha() {
    let near = |a: Rgba, b: Rgba| (a.r - b.r).abs() < 0.002 && (a.g - b.g).abs() < 0.002 && (a.b - b.b).abs() < 0.002 && (a.a - b.a).abs() < 1e-6;
    assert!(near(Rgba::css(236, 238, 244, 0.5).in_light(), Rgba::css(27, 29, 35, 0.5)), "--t1");
    assert!(near(Rgba::hex(0x2c2d34).in_light(), Rgba::hex(0xe6e7e9)), "--h2c2d34");
    assert!(near(Rgba::css(16, 17, 24, 0.9).in_light(), Rgba::css(243, 244, 246, 1.0)), "--s16_17_24, and .1 denser (--pAdd)");
    assert!(near(Rgba::css(16, 17, 24, 0.72).in_light(), Rgba::css(243, 244, 246, 0.82)), "the Start panel's glass");
    assert!(near(Rgba::css(5, 7, 12, 0.5).in_light(), Rgba::css(236, 238, 244, 0.5)), "the scrim keeps its alpha");
    assert!(near(Rgba::css(27, 28, 34, 0.94).fade(0.0).in_light(), Rgba::css(238, 239, 241, 0.0)), "a surface faded out does not come back");
    assert!(near(Rgba::white(0.1).in_light(), Rgba::css(20, 22, 30, 0.1)), "the ink");
    assert!(near(Rgba::strong(1.0).in_light(), Rgba::css(27, 29, 35, 1.0)), "white that is --t1");
    // literals stay: shadows, white on accent fills, the accent, text on it, colours of the system
    for c in [Rgba::css(0, 0, 0, 0.5), Rgba::pure_white(1.0), Rgba::hex(0xffffff), Rgba::hex(0x62a0ea), Rgba::css(11, 18, 32, 1.0), Rgba::colorref(0x00_f1_f2_f4)] {
        assert_eq!(c.in_light(), c);
    }
    // a colour that kept its token through `alpha` and `fade`, and loses it when mixed (the blend is of what is drawn)
    assert!(near(Rgba::white(1.0).alpha(0.3).fade(0.5).in_light(), Rgba::css(20, 22, 30, 0.15)));
    // dark mode draws the literal itself
    assert_eq!(Rgba::css(236, 238, 244, 0.5).themed(), Rgba::new(236.0 / 255.0, 238.0 / 255.0, 244.0 / 255.0, 0.5));
}

#[test]
fn an_apps_own_pair_is_the_dark_value_and_its_light_twin_with_the_alpha_kept() {
    let near = |a: Rgba, b: Rgba| (a.r - b.r).abs() < 0.002 && (a.g - b.g).abs() < 0.002 && (a.b - b.b).abs() < 0.002 && a.a == b.a;
    let win = Rgba::pair(0x16171b, 0xf7f7f9);
    assert!(near(win, Rgba::hex(0x16171b)), "dark is what it was written as");
    assert!(near(win.in_light(), Rgba::hex(0xf7f7f9)));
    assert!(near(win.alpha(0.4).in_light(), Rgba::hex(0xf7f7f9).alpha(0.4)), "through alpha and fade it keeps its twin");
    assert!(near(win.fade(0.5).in_light(), Rgba::hex(0xf7f7f9).alpha(0.5)));
    // a pair of black: the light value 0 is a colour, not "none"
    assert!(near(Rgba::pair(0xffffff, 0x000000).in_light(), Rgba::new(0.0, 0.0, 0.0, 1.0)));
    // the bar's literals are untouched by it: no token, no pair
    assert_eq!(Rgba::new(0.5, 0.5, 0.5, 1.0).in_light(), Rgba::new(0.5, 0.5, 0.5, 1.0));
}

#[test]
fn round_corners_cut_the_four_corners_and_nothing_else() {
    let mut g = gfx();
    let mut s = Surface::new();
    g.paint(&mut s, 60, 40, |c| {
        c.fill(Rect::new(0.0, 0.0, 60.0, 40.0), 0.0, Rgba::hex(0x3366cc));
        c.round_corners(Rect::new(0.0, 0.0, 60.0, 40.0), 16.0);
    })
    .expect("a frame");
    let a = |x: usize, y: usize| s.pixels()[y * 60 + x] >> 24;
    assert_eq!((a(0, 0), a(59, 0), a(0, 39), a(59, 39)), (0, 0, 0, 0), "the corners are transparent");
    assert_eq!((a(30, 0), a(0, 20), a(59, 20), a(30, 39), a(30, 20)), (255, 255, 255, 255, 255), "the edges and the middle are not");
    let rim = (0..16).map(|i| a(i, 15 - i)).filter(|&v| v != 0 && v != 255).count();
    assert!(rim > 0, "the rim of the corner is antialiased, not a hard cut");
}

#[test]
fn application_shadow_never_dims_the_window_interior() {
    let mut g = gfx();
    let mut s = Surface::new();
    let (w, h) = crate::window::shadow_extent(640.0, 440.0);
    let (w, h) = (w as i32, h as i32);
    g.paint(&mut s, w, h, |c| crate::window::paint_shadow(c, 640.0, 440.0)).expect("shadow frame");
    let a = |x: usize, y: usize| s.pixels()[y * w as usize + x] >> 24;
    let p = crate::window::SHADOW_PAD as usize;
    assert_eq!(a(p + 320, p + 220), 0, "the center must be completely transparent");
    assert_eq!(a(p + 80, p + 80), 0, "the body must be transparent");
    assert!(a(p + 320, p + 450) > 0, "the exterior shadow remains visible");
}

#[test]
fn a_new_scale_draws_the_next_frame_at_the_new_size() {
    let mut g = gfx();
    let mut s = Surface::new();
    let draw = |g: &mut Gfx, s: &mut Surface| g.paint(s, 20, 20, |c| c.fill(Rect::new(0.0, 0.0, 10.0, 10.0), 0.0, Rgba::hex(0xff0000))).expect("a frame");
    draw(&mut g, &mut s);
    let filled = |s: &Surface| s.pixels().iter().filter(|&&p| p >> 24 == 255).count();
    assert_eq!(filled(&s), 100, "10 x 10 DIPs at scale 1");
    g.set_scale(2.0);
    draw(&mut g, &mut s);
    assert_eq!(filled(&s), 400, "20 x 20 pixels at scale 2");
    assert_eq!(g.scale(), 2.0);
    // a DIB surface has no visual to show
    assert!(!s.show(HWND(std::ptr::null_mut())));
}

#[test]
fn one_device_per_thread() {
    let (mut a, mut b) = (gfx(), gfx());
    let (mut sa, mut sb) = (Surface::new(), Surface::new());
    frame(&mut a, &mut sa);
    let first = current_dev().expect("a device");
    frame(&mut b, &mut sb);
    assert!(Rc::ptr_eq(&first, &current_dev().expect("still one")), "the second renderer made a device of its own");
    assert_eq!(sa.pixels(), sb.pixels(), "same drawing, same pixels");
}

#[test]
fn paint_survives_device_loss() {
    let mut g = gfx();
    let mut s = Surface::new();
    frame(&mut g, &mut s);
    let before = s.pixels().to_vec();
    assert!(before.iter().any(|&p| p >> 24 != 0), "something was drawn");
    let epoch = current_dev().expect("a device").epoch;
    lose_device();
    frame(&mut g, &mut s);
    assert!(current_dev().expect("a new device").epoch > epoch);
    assert_eq!(before, s.pixels(), "the frame after the loss is the same frame");
}

#[test]
fn layouts_in_use_survive_a_full_cache() {
    let mut g = gfx();
    let f = Font::new(13.0, 400);
    let key = |i: usize| format!("row {i}");
    let hot = g.layout("hot", f, 100.0, 20.0, Align::Start, false).expect("a layout");
    for i in 0..2 * LAYOUTS_PER_GENERATION + 100 {
        g.layout(&key(i), f, 100.0, 20.0, Align::Start, false).expect("a layout");
        if i % 500 == 0 {
            // a list that scrolls draws its visible rows again at every frame: they must not be rebuilt when the cache turns over
            let again = g.layout("hot", f, 100.0, 20.0, Align::Start, false).expect("a layout");
            assert!(again.as_raw() == hot.as_raw(), "the layout in use was dropped at row {i}");
        }
    }
    assert!(g.layouts.len() <= LAYOUTS_PER_GENERATION && g.layouts_old.len() <= LAYOUTS_PER_GENERATION, "two generations at most");
    // what has not been asked for since a whole generation went by is gone: the cache is bounded
    assert!(g.layouts.len() + g.layouts_old.len() <= 2 * LAYOUTS_PER_GENERATION);
}

#[test]
fn the_target_of_a_destroyed_window_does_not_stay_in_the_cache() {
    let mut g = gfx();
    if !compose_windows() {
        return; // a machine without DirectComposition has no targets
    }
    let made = || {
        // SAFETY: a window of the system's STATIC class, never shown, destroyed by the test.
        unsafe { CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW, w!("STATIC"), None, WS_POPUP, 0, 0, 1, 1, None, None, None, None).expect("a window") }
    };
    let targets = || current_dev().expect("a device").targets.borrow().len();
    let (a, b) = (made(), made());
    let mut s = Surface::composed();
    g.paint(&mut s, 64, 32, |c| c.fill(Rect::new(0.0, 0.0, 64.0, 32.0), 0.0, Rgba::hex(0x3366cc))).expect("a frame");
    assert!(s.present(a, 0, 0, 255) && s.present(b, 0, 0, 255));
    assert_eq!(targets(), 2);
    forget_window(a);
    assert_eq!(targets(), 1, "the window that said it was going has no target any more");
    // a window destroyed without saying so is swept when the next target is made
    // SAFETY: our own window.
    unsafe { DestroyWindow(b).expect("destroyed") };
    let c = made();
    assert!(s.present(c, 0, 0, 255));
    assert_eq!(targets(), 1, "only the live window's target is left (a reused handle value finds none of an old window's)");
    // SAFETY: our own window.
    unsafe { DestroyWindow(c).expect("destroyed") };
    // SAFETY: our own window, never given a target again.
    unsafe { DestroyWindow(a).expect("destroyed") };
}

#[test]
fn a_small_budget_bounds_the_layouts_and_a_closed_panel_sheds_the_older_generation() {
    let mut g = gfx();
    g.set_layout_budget(64);
    let f = Font::new(13.0, 400);
    let shown: Vec<String> = (0..40).map(|i| format!("shown {i}")).collect();
    for round in 0..300 {
        // what a panel shows at every frame, and a new string each time (a clock, a query, a month)
        for s in &shown {
            g.layout(s, f, 100.0, 20.0, Align::Start, false).expect("a layout");
        }
        g.layout(&format!("once {round}"), f, 100.0, 20.0, Align::Start, false).expect("a layout");
    }
    assert!(g.layouts.len() <= 64 && g.layouts_old.len() <= 64, "{} + {}", g.layouts.len(), g.layouts_old.len());
    let kept = g.layout(&shown[0], f, 100.0, 20.0, Align::Start, false).expect("a layout");
    g.shed_layouts();
    assert!(g.layouts_old.is_empty());
    let again = g.layout(&shown[0], f, 100.0, 20.0, Align::Start, false).expect("a layout");
    assert!(again.as_raw() == kept.as_raw(), "the layout of the string shown last was not made again");
}

#[test]
fn a_click_lands_on_a_caret_position_and_the_caret_is_drawn_back_where_it_was() {
    let mut g = gfx();
    let f = Font::new(13.0, 400);
    let s = "Hello 😀 мир";
    // UTF-16: "Hello " is 6 units, the emoji 2, then " мир"
    assert_eq!(g.text_hit(s, f, -5.0), 0, "left of the text");
    assert_eq!(g.text_hit(s, f, 4000.0), s.encode_utf16().count(), "right of the text");
    for idx in [0, 3, 6, 8, 9, 12] {
        let x = g.text_x(s, f, idx);
        assert_eq!(g.text_hit(s, f, x + 0.5), idx, "the caret at {idx} (x = {x}) is where a click on it lands");
    }
    assert!(g.text_x(s, f, 6) > g.text_x(s, f, 3) && g.text_x(s, f, 12) > g.text_x(s, f, 9));
    // a click on the middle of the emoji goes to one of its two edges, never between the surrogates
    let (a, b) = (g.text_x(s, f, 6), g.text_x(s, f, 8));
    let mid = g.text_hit(s, f, (a + b) / 2.0 + 1.0);
    assert!(mid == 6 || mid == 8, "inside the emoji: {mid}");
}

#[test]
fn a_mask_stands_in_the_world_it_was_pushed_in() {
    let mut g = gfx();
    let mut s = Surface::new();
    g.paint(&mut s, 200, 20, |c| {
        c.transformed(0.0, 0.0, 1.0, 50.0, 0.0, |c| {
            c.masked(Rect::new(0.0, 0.0, 100.0, 20.0), 0.0, Xf::NONE, |c| c.fill(Rect::new(-1000.0, -1000.0, 3000.0, 3000.0), 0.0, Rgba::hex(0xff0000)));
        });
    })
    .expect("a frame");
    let row = &s.pixels()[..200];
    let (first, last) = (row.iter().position(|&p| p >> 24 != 0), row.iter().rposition(|&p| p >> 24 != 0));
    // a DirectComposition surface sits at an offset inside its texture and is drawn under that transform: masks follow it
    assert_eq!((first, last), (Some(50), Some(149)), "the mask follows the world transform");
}

#[test]
fn a_texture_written_on_a_second_device_is_drawn_with_the_same_pixels() {
    use windows::Win32::Foundation::{HANDLE, HMODULE, LUID};
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory4, IDXGIResource};
    let mut g = gfx();
    // the player's decoder lives on a second device on the UI's adapter; a machine with no hardware adapter has nothing to share
    let Some(luid) = adapter_luid() else {
        eprintln!("skipped: the UI is on a software renderer, nothing is shared");
        return;
    };
    const W: u32 = 16;
    const H: u32 = 8;
    let px = |x: u32, y: u32| 0xff00_0000 | ((x * 16) << 16) | ((y * 32) << 8) | (0x40 + x + y);
    let data: Vec<u32> = (0..H).flat_map(|y| (0..W).map(move |x| px(x, y))).collect();
    // SAFETY: a second device, one texture and one query, all owned by this test; the pixels outlive CreateTexture2D.
    let (handle, _keep) = unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory1().expect("a factory");
        let adapter = factory.EnumAdapterByLuid::<windows::Win32::Graphics::Dxgi::IDXGIAdapter>(LUID { LowPart: luid as u32, HighPart: (luid >> 32) as i32 });
        let Ok(adapter) = adapter else {
            eprintln!("skipped: the UI's adapter is not found by its LUID");
            return;
        };
        let (mut dev, mut ctx) = (None, None);
        D3D11CreateDevice(&adapter, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx)).expect("a second device");
        let (dev, ctx) = (dev.expect("device"), ctx.expect("context"));
        let desc = D3D11_TEXTURE2D_DESC {
            Width: W,
            Height: H,
            MipLevels: 1,
            ArraySize: 1,
            Format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: D3D11_RESOURCE_MISC_SHARED.0 as u32,
        };
        let mut tex = None;
        dev.CreateTexture2D(&desc, None, Some(&mut tex)).expect("a shared texture");
        let tex = tex.expect("texture");
        // written the way the engine writes: into an existing texture, then flushed
        ctx.UpdateSubresource(&tex, 0, None, data.as_ptr().cast(), W * 4, 0);
        ctx.Flush();
        let handle: HANDLE = tex.cast::<IDXGIResource>().expect("a resource").GetSharedHandle().expect("a handle");
        (handle.0 as isize, (dev, ctx, tex))
    };
    let mut s = Surface::new();
    let mut pic = None;
    g.paint(&mut s, W as i32, H as i32, |c| {
        assert!(c.shared_picture(0, W, H).is_none(), "no handle, no picture");
        assert!(c.shared_picture(handle, W + 1, H).is_none(), "a size that is not the texture's");
        pic = c.shared_picture(handle, W, H);
        let p = pic.as_ref().expect("the shared texture opens on the UI's device");
        assert_eq!((p.w, p.h), (W as f32, H as f32));
        c.picture(p, 0.0, 0.0);
    })
    .expect("a frame");
    assert_eq!(s.pixels(), data.as_slice(), "the UI device drew what the other device wrote");
    // the picture stays valid for later frames and is drawn again, scaled
    g.paint(&mut s, 2 * W as i32, 2 * H as i32, |c| c.picture_in(pic.as_ref().expect("picture"), Rect::new(0.0, 0.0, 2.0 * W as f32, 2.0 * H as f32), 0.0, 1.0, Sample::Nearest)).expect("a frame");
    assert_eq!(s.pixels()[4 * W as usize + 2], px(1, 1), "drawn twice as big, still the same texture");
}
