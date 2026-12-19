//! A window's backing store, a DirectComposition surface or a DIB, and how a frame reaches the screen.

use super::*;

/// A window's backing store: a DirectComposition surface ([`Surface::composed`]) or a top-down 32-bit premultiplied DIB
/// selected into its own memory DC ([`Surface::new`]).
pub struct Surface {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    pub(super) bits: *mut u32,
    w: i32,
    h: i32,
    /// The GPU side of painting a DIB.
    pub(super) gpu: Option<Gpu>,
    pub(super) comp: Option<Comp>,
    pub(super) composed: bool,
}

/// What a DIB frame is drawn into on the GPU, and the CPU-readable copy it is read back through.
pub(super) struct Gpu {
    pub(super) target: ID2D1Bitmap1,
    pub(super) copy: ID2D1Bitmap1,
    pub(super) epoch: u32,
    pub(super) w: i32,
    pub(super) h: i32,
}

/// The DirectComposition surface of a window, and which window's visual shows it.
pub(super) struct Comp {
    pub(super) surf: IDCompositionSurface,
    pub(super) w: i32,
    pub(super) h: i32,
    // Actual painted viewport, independent of the reserved allocation.
    pub(super) frame_size: (i32, i32),
    pub(super) epoch: u32,
    pub(super) bound: Cell<Option<isize>>,
}

impl Surface {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            dc: HDC(std::ptr::null_mut()),
            bmp: HBITMAP(std::ptr::null_mut()),
            old: HGDIOBJ(std::ptr::null_mut()),
            bits: std::ptr::null_mut(),
            w: 0,
            h: 0,
            gpu: None,
            comp: None,
            composed: false,
        }
    }

    /// The surface of a window made with [`window_ex`]: a DirectComposition surface while [`compose_windows`] has switched
    /// composition on, the DIB of a layered window otherwise.
    #[must_use]
    pub fn composed() -> Self {
        let mut s = Self::new();
        s.composed = composing();
        s
    }

    /// Size in device pixels.
    #[must_use]
    pub fn size(&self) -> (i32, i32) {
        self.comp.as_ref().map_or((self.w, self.h), |c| c.frame_size)
    }

    pub(super) fn ensure(&mut self, w: i32, h: i32) -> bool {
        if self.w == w && self.h == h && !self.dc.is_invalid() {
            return true;
        }
        self.free();
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: plain GDI object creation; every handle is released in `free`.
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let Ok(bmp) = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteDC(dc);
                return false;
            };
            self.old = SelectObject(dc, bmp.into());
            (self.dc, self.bmp, self.bits, self.w, self.h) = (dc, bmp, bits.cast(), w, h);
        }
        true
    }

    /// The last frame's premultiplied BGRA pixels, row by row (empty before the first paint, and for a composed surface:
    /// those pixels live on the GPU).
    #[must_use]
    pub fn pixels(&self) -> &[u32] {
        if self.bits.is_null() {
            return &[];
        }
        // SAFETY: the DIB section owns `w * h` 32-bit pixels for as long as `self` keeps it.
        unsafe { std::slice::from_raw_parts(self.bits, (self.w * self.h) as usize) }
    }

    /// Copies a rectangle of the screen (device pixels, entirely on the screen, layered windows included) into this surface
    /// and makes every pixel opaque. This is what a panel's glass blurs.
    pub fn grab(&mut self, x: i32, y: i32, w: i32, h: i32) -> bool {
        if w <= 0 || h <= 0 || !self.ensure(w, h) {
            return false;
        }
        // SAFETY: the screen DC is released at once; the DIB belongs to `self` and holds `w * h` pixels.
        unsafe {
            let screen = GetDC(None);
            let ok = BitBlt(self.dc, 0, 0, w, h, Some(screen), x, y, ROP_CODE(SRCCOPY.0 | CAPTUREBLT.0)).is_ok();
            ReleaseDC(None, screen);
            if ok {
                std::slice::from_raw_parts_mut(self.bits, (w * h) as usize).iter_mut().for_each(|p| *p |= 0xff00_0000);
            }
            ok
        }
    }

    /// Whether what was painted into it is still there. A lost device takes a composed surface's pixels with it; whoever paints
    /// a surface only when its look changes must paint it again then.
    #[must_use]
    pub fn is_current(&self) -> bool {
        match &self.comp {
            Some(c) => current_dev().is_some_and(|d| d.epoch == c.epoch),
            None => !self.composed && !self.dc.is_invalid(),
        }
    }

    /// Gives the memory back (a screen grab that has been blurred into a picture is not needed any more).
    pub fn free(&mut self) {
        self.gpu = None;
        if self.dc.is_invalid() {
            return;
        }
        let (dc, bmp, old) = (self.dc, self.bmp, self.old);
        // reset first: assigning a fresh `Self` would drop the old value and call this again
        (self.dc, self.bmp, self.old, self.bits, self.w, self.h) =
            (HDC(std::ptr::null_mut()), HBITMAP(std::ptr::null_mut()), HGDIOBJ(std::ptr::null_mut()), std::ptr::null_mut(), 0, 0);
        // SAFETY: the handles were created in `ensure` and are not used after this.
        unsafe {
            SelectObject(dc, old);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(dc);
        }
    }

    /// Puts the last painted frame on screen at `(x, y)` (device pixels) with a whole-window opacity; false if Windows refused.
    /// A composed surface also resizes the window to the frame; what reaches the screen is cut by the next [`commit`].
    pub fn present(&self, hwnd: HWND, x: i32, y: i32, alpha: u8) -> bool {
        if self.composed {
            return self.present_comp(hwnd, x, y, alpha);
        }
        if self.dc.is_invalid() {
            return false;
        }
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: alpha, AlphaFormat: AC_SRC_ALPHA as u8 };
        // SAFETY: `self.dc` holds a live 32-bit DIB of the given size.
        unsafe {
            UpdateLayeredWindow(
                hwnd,
                None,
                Some(&POINT { x, y }),
                Some(&SIZE { cx: self.w, cy: self.h }),
                Some(self.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
            .is_ok()
        }
    }

    /// Puts the last painted frame on a window that is not moved by it (an application window: its size is the user's, the
    /// surface follows it): only the visual's content is set. A DirectComposition target's origin is the window's client area,
    /// so a frame of the client's size fits. What reaches the screen is cut by the next [`commit`]. False for a DIB surface
    /// (see [`Surface::blit`]) or a lost device.
    pub fn show(&self, hwnd: HWND) -> bool {
        self.show_inner(hwnd, false)
    }

    /// Reassert the visual after activation/restore even if the cached surface has not changed.
    pub(crate) fn rebind(&self, hwnd: HWND) -> bool {
        self.show_inner(hwnd, true)
    }

    fn show_inner(&self, hwnd: HWND, rebind: bool) -> bool {
        let Some(c) = self.comp.as_ref().filter(|_| self.composed) else { return false };
        let Some(dev) = current_dev().filter(|d| d.epoch == c.epoch) else { return false };
        let key = hwnd.0 as isize;
        let mut targets = dev.targets.borrow_mut();
        if !targets.contains_key(&key) {
            prune_targets(&mut targets);
        }
        let tgt = match targets.entry(key) {
            std::collections::hash_map::Entry::Occupied(o) => o.into_mut(),
            std::collections::hash_map::Entry::Vacant(v) => match make_target(&dev, hwnd) {
                Ok(t) => v.insert(t),
                Err(_) => return false,
            },
        };
        let mut ok = true;
        // SAFETY: calls on our own visual; the surface is alive for the whole call.
        unsafe {
            let id = c.surf.as_raw() as usize;
            if rebind || tgt.content != id {
                let bound = tgt.visual.SetContent(&c.surf).is_ok();
                if bound { tgt.content = id; }
                ok &= bound;
            }
            if rebind || tgt.opacity != 255 {
                let opaque = tgt.visual.SetOpacity2(1.0).is_ok();
                if opaque { tgt.opacity = 255; }
                ok &= opaque;
            }
        }
        if ok { c.bound.set(Some(key)); }
        ok
    }

    /// Copies the last painted DIB frame to a window's device context at `(x, y)` (the fallback without DirectComposition:
    /// a `WM_PAINT` of an ordinary window).
    pub fn blit(&self, hdc: HDC, x: i32, y: i32) -> bool {
        if self.dc.is_invalid() {
            return false;
        }
        // SAFETY: `self.dc` holds a live DIB of `w` by `h` pixels; `hdc` is the caller's.
        unsafe { BitBlt(hdc, x, y, self.w, self.h, Some(self.dc), 0, 0, SRCCOPY).is_ok() }
    }

    fn present_comp(&self, hwnd: HWND, x: i32, y: i32, alpha: u8) -> bool {
        let Some(c) = &self.comp else { return false };
        let Some(dev) = current_dev().filter(|d| d.epoch == c.epoch) else { return false };
        let key = hwnd.0 as isize;
        let mut targets = dev.targets.borrow_mut();
        if !targets.contains_key(&key) {
            prune_targets(&mut targets);
        }
        let tgt = match targets.entry(key) {
            std::collections::hash_map::Entry::Occupied(o) => o.into_mut(),
            std::collections::hash_map::Entry::Vacant(v) => match make_target(&dev, hwnd) {
                Ok(t) => v.insert(t),
                Err(_) => return false,
            },
        };
        let mut ok = true;
        // SAFETY: calls on our own visual and window; the surface is alive for the whole call.
        unsafe {
            let id = c.surf.as_raw() as usize;
            if tgt.content != id {
                let bound = tgt.visual.SetContent(&c.surf).is_ok();
                if bound { tgt.content = id; }
                ok &= bound;
            }
            if tgt.opacity != alpha {
                let faded = tgt.visual.SetOpacity2(f32::from(alpha) / 255.0).is_ok();
                if faded { tgt.opacity = alpha; }
                ok &= faded;
            }
            let rect = (x, y, c.w, c.h);
            if tgt.rect != rect {
                let moved = SetWindowPos(hwnd, None, x, y, c.w, c.h, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOREDRAW).is_ok();
                if moved { tgt.rect = rect; }
                ok &= moved;
            }
        }
        // Record only successful content binding; even if another aspect
        // failed, dropping this surface must correctly detach its visual.
        if tgt.content == c.surf.as_raw() as usize { c.bound.set(Some(key)); }
        ok
    }
}

impl Default for Surface {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        self.free();
    }
}

impl Drop for Comp {
    /// A surface that goes away takes itself off its window's visual (the next [`commit`] shows it), so a closed panel gives
    /// its GPU memory back at once.
    fn drop(&mut self) {
        let Some(window) = self.bound.get() else { return };
        let id = self.surf.as_raw() as usize;
        let _ = DEV.try_with(|d| {
            let Ok(d) = d.try_borrow() else { return };
            let Some(dev) = d.as_ref().filter(|dev| dev.epoch == self.epoch) else { return };
            let Ok(mut targets) = dev.targets.try_borrow_mut() else { return };
            if let Some(t) = targets.get_mut(&window).filter(|t| t.content == id) {
                // SAFETY: our own visual.
                unsafe {
                    let _ = t.visual.SetContent(None::<&IUnknown>);
                }
                t.content = 0;
            }
        });
    }
}
