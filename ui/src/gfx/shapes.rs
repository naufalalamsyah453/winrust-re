//! Shapes: rectangles, lines, arcs, gradients, the design's SVG icons, and the paths of charts.

use super::*;

impl Canvas<'_> {
    /// Fills a rounded rectangle (`r = 0` is square).
    pub fn fill(&mut self, r: Rect, radius: f32, c: Rgba) {
        if c.a <= 0.0 || r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let (rt, b) = (self.rt(), self.brush(c));
        // SAFETY: drawing inside BeginDraw/EndDraw.
        unsafe {
            if radius > 0.0 {
                rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius }, &b);
            } else {
                rt.FillRectangle(&r.d2d(), &b);
            }
        }
    }

    /// CSS `box-shadow: inset 0 0 0 <w>px <c>`: a border drawn inside `r`.
    pub fn ring(&mut self, r: Rect, radius: f32, w: f32, c: Rgba) {
        if c.a <= 0.0 {
            return;
        }
        let half = w / 2.0;
        let rr = r.inset(half);
        let (rt, b) = (self.rt(), self.brush(c));
        // SAFETY: drawing inside BeginDraw/EndDraw.
        unsafe {
            rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect: rr.d2d(), radiusX: (radius - half).max(0.0), radiusY: (radius - half).max(0.0) },
                &b,
                w,
                None,
            );
        }
    }

    /// A dashed border (CSS `border: <w>px dashed`) centred on the rectangle `r`'s edge; `dash` and `gap` are in units of `w`.
    pub fn dashed_rect(&mut self, r: Rect, w: f32, dash: f32, gap: f32, c: Rgba) {
        if c.a <= 0.0 || r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let (rt, b) = (self.rt(), self.brush(c));
        let props = D2D1_STROKE_STYLE_PROPERTIES1 {
            startCap: D2D1_CAP_STYLE_FLAT,
            endCap: D2D1_CAP_STYLE_FLAT,
            dashCap: D2D1_CAP_STYLE_FLAT,
            lineJoin: D2D1_LINE_JOIN_MITER,
            miterLimit: 10.0,
            dashStyle: D2D1_DASH_STYLE_CUSTOM,
            dashOffset: 0.0,
            transformType: D2D1_STROKE_TRANSFORM_TYPE_NORMAL,
        };
        // SAFETY: a stroke style made and used inside BeginDraw/EndDraw.
        unsafe {
            if let Ok(style) = self.g.factory.CreateStrokeStyle(&props, Some(&[dash, gap])) {
                rt.DrawRectangle(&r.d2d(), &b, w, &style);
            }
        }
    }

    pub fn line(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, w: f32, c: Rgba) {
        let (rt, b) = (self.rt(), self.brush(c));
        // SAFETY: drawing inside BeginDraw/EndDraw.
        unsafe { rt.DrawLine(Vector2 { X: x0, Y: y0 }, Vector2 { X: x1, Y: y1 }, &b, w, None) };
    }

    /// The part of a disc (centre, radius) that lies inside the rounded rectangle `r`: the `clip-path: circle(..)` fill of an
    /// `overflow: hidden` tile (quick settings' tiles fill from the chip outwards).
    pub fn fill_disc_in(&mut self, r: Rect, radius: f32, (cx, cy): (f32, f32), disc: f32, c: Rgba) {
        if c.a <= 0.0 || disc <= 0.0 {
            return;
        }
        let (rt, b) = (self.rt(), self.brush(c));
        let f = &self.g.factory;
        // SAFETY: geometry creation on the factory; the result is drawn inside BeginDraw/EndDraw.
        unsafe {
            let Ok(rr) = f.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius }) else { return };
            let Ok(el) = f.CreateEllipseGeometry(&D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: disc, radiusY: disc }) else { return };
            let Ok(out) = f.CreatePathGeometry() else { return };
            let Ok(sink) = out.Open() else { return };
            let combined = rr.CombineWithGeometry(&el, windows::Win32::Graphics::Direct2D::D2D1_COMBINE_MODE_INTERSECT, None, 0.1, &sink);
            if combined.is_ok() && sink.Close().is_ok() {
                rt.FillGeometry(&out, &b, None);
            }
        }
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, c: Rgba) {
        let (rt, b) = (self.rt(), self.brush(c));
        // SAFETY: drawing inside BeginDraw/EndDraw.
        unsafe {
            rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: r, radiusY: r }, &b);
        }
    }

    /// An arc of a circle, stroked `w` wide with round caps (SVG `stroke-linecap: round`): from `start` degrees (0 is three
    /// o'clock, clockwise is positive) over `sweep` degrees, at most one turn. The power dialog's countdown ring and spinner.
    pub fn arc(&mut self, (cx, cy): (f32, f32), r: f32, start: f32, sweep: f32, w: f32, c: Rgba) {
        if c.a <= 0.0 || sweep <= 0.0 {
            return;
        }
        // cubic pieces of at most a quarter turn: the control arms are 4/3 tan(a/4) of the radius long
        let sweep = sweep.min(360.0);
        let n = (sweep / 90.0).ceil() as usize;
        let step = (sweep / n as f32).to_radians();
        let arm = 4.0 / 3.0 * (step / 4.0).tan() * r;
        let at = |a: f32| svg::Pt { x: cx + r * a.cos(), y: cy + r * a.sin() };
        let a0 = start.to_radians();
        let mut segs = vec![Seg::Move(at(a0))];
        for i in 0..n {
            let (p, q) = (a0 + step * i as f32, a0 + step * (i + 1) as f32);
            let (from, to) = (at(p), at(q));
            let c1 = svg::Pt { x: from.x - arm * p.sin(), y: from.y + arm * p.cos() };
            let c2 = svg::Pt { x: to.x + arm * q.sin(), y: to.y - arm * q.cos() };
            segs.push(Seg::Cubic(c1, c2, to));
        }
        let Ok(geo) = build_path(&self.g.factory, &segs) else { return };
        let (rt, b, round) = (self.rt(), self.brush(c), self.g.round.clone());
        // SAFETY: drawing inside BeginDraw/EndDraw.
        unsafe { rt.DrawGeometry(&geo, &b, w, &round) };
    }

    /// A 1-px separator that fades out at both ends, like the design's
    /// `linear-gradient(transparent, c 30%, c 70%, transparent)`; `vertical` runs top to bottom.
    pub fn fade_line(&mut self, r: Rect, vertical: bool, edge: f32, c: Rgba) {
        let rt = self.rt();
        let stops = [
            D2D1_GRADIENT_STOP { position: 0.0, color: c.alpha(0.0).d2d() },
            D2D1_GRADIENT_STOP { position: edge, color: c.d2d() },
            D2D1_GRADIENT_STOP { position: 1.0 - edge, color: c.d2d() },
            D2D1_GRADIENT_STOP { position: 1.0, color: c.alpha(0.0).d2d() },
        ];
        let (start, end) = if vertical {
            (Vector2 { X: r.cx(), Y: r.y }, Vector2 { X: r.cx(), Y: r.y + r.h })
        } else {
            (Vector2 { X: r.x, Y: r.cy() }, Vector2 { X: r.x + r.w, Y: r.cy() })
        };
        // SAFETY: drawing inside BeginDraw/EndDraw.
        unsafe {
            let Some(coll) = self.stops(&stops) else { return };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: start, endPoint: end };
            if let Ok(b) = rt.CreateLinearGradientBrush(&props, None, &coll) {
                rt.FillRectangle(&r.d2d(), &b);
            }
        }
    }

    /// A rounded rectangle filled with a vertical gradient, CSS `linear-gradient(180deg, top, bottom)`.
    pub fn gradient(&mut self, r: Rect, radius: f32, top: Rgba, bottom: Rgba) {
        if r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let rt = self.rt();
        let stops = [D2D1_GRADIENT_STOP { position: 0.0, color: top.d2d() }, D2D1_GRADIENT_STOP { position: 1.0, color: bottom.d2d() }];
        let rr = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius };
        // SAFETY: drawing inside BeginDraw/EndDraw.
        unsafe {
            let Some(coll) = self.stops(&stops) else { return };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: r.cx(), Y: r.y }, endPoint: Vector2 { X: r.cx(), Y: r.y + r.h } };
            if let Ok(b) = rt.CreateLinearGradientBrush(&props, None, &coll) {
                rt.FillRoundedRectangle(&rr, &b);
            }
        }
    }

    /// A rounded rectangle filled with a diagonal gradient, CSS `linear-gradient(135deg, from, to)` of a square.
    pub fn gradient_diagonal(&mut self, r: Rect, radius: f32, from: Rgba, to: Rgba) {
        if r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let rt = self.rt();
        let stops = [D2D1_GRADIENT_STOP { position: 0.0, color: from.d2d() }, D2D1_GRADIENT_STOP { position: 1.0, color: to.d2d() }];
        let rr = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius };
        // SAFETY: drawing inside BeginDraw/EndDraw.
        unsafe {
            let Some(coll) = self.stops(&stops) else { return };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: r.x, Y: r.y }, endPoint: Vector2 { X: r.x + r.w, Y: r.y + r.h } };
            if let Ok(b) = rt.CreateLinearGradientBrush(&props, None, &coll) {
                rt.FillRoundedRectangle(&rr, &b);
            }
        }
    }

    /// Like [`Canvas::gradient_diagonal`] with any number of stops (position 0..1, colour): CSS
    /// `linear-gradient(135deg, a, b 55%, c)` of a square.
    pub fn gradient_diagonal_stops(&mut self, r: Rect, radius: f32, stops: &[(f32, Rgba)]) {
        if r.w <= 0.0 || r.h <= 0.0 || stops.len() < 2 {
            return;
        }
        let rt = self.rt();
        let stops: Vec<D2D1_GRADIENT_STOP> = stops.iter().map(|&(position, c)| D2D1_GRADIENT_STOP { position, color: c.d2d() }).collect();
        let rr = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius };
        // SAFETY: drawing inside BeginDraw/EndDraw.
        unsafe {
            let Some(coll) = self.stops(&stops) else { return };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: r.x, Y: r.y }, endPoint: Vector2 { X: r.x + r.w, Y: r.y + r.h } };
            if let Ok(b) = rt.CreateLinearGradientBrush(&props, None, &coll) {
                rt.FillRoundedRectangle(&rr, &b);
            }
        }
    }

    /// Erases the inside of a rounded rectangle, preserving the surrounding pixels.
    /// Unlike an ordinary transparent fill, COPY replaces the destination alpha.
    pub(crate) fn erase_rounded(&mut self, r: Rect, radius: f32) {
        if r.w <= 0.0 || r.h <= 0.0 { return; }
        let ctx = self.dev().cur.clone();
        let b = self.brush(Rgba::TRANSPARENT);
        unsafe {
            ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
            ctx.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius }, &b);
            ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
        }
    }

    /// Makes what lies outside the rounded rectangle `r` (inside the box `r`) transparent, antialiased: the round corners of a
    /// window drawn square. `r` is where the corners are; nothing outside the box is touched.
    pub fn round_corners(&mut self, r: Rect, radius: f32) {
        if radius <= 0.0 || r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let f = &self.g.factory;
        let rr = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius };
        // SAFETY: plain geometry work on the factory; the result is filled inside BeginDraw/EndDraw, the blend mode restored.
        unsafe {
            let corners = (|| -> Result<ID2D1PathGeometry> {
                let (all, round) = (f.CreateRectangleGeometry(&r.d2d())?, f.CreateRoundedRectangleGeometry(&rr)?);
                let path = f.CreatePathGeometry()?;
                let sink = path.Open()?;
                all.CombineWithGeometry(&round, D2D1_COMBINE_MODE_EXCLUDE, None, 0.1, &sink)?;
                sink.Close()?;
                path.cast()
            })();
            let Ok(shape) = corners else { return };
            let ctx = self.dev().cur.clone();
            let b = self.brush(Rgba::TRANSPARENT);
            ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
            ctx.FillGeometry(&shape, &b, None);
            ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
        }
    }

    /// A rounded rectangle with a radial gradient, CSS `radial-gradient(rx ry at (cx, cy), c, transparent <end>)`: `c` at the
    /// centre fading out to nothing at `end` (0..1 of the radius) and staying clear beyond.
    pub fn radial(&mut self, r: Rect, radius: f32, (cx, cy): (f32, f32), (rx, ry): (f32, f32), c: Rgba, end: f32) {
        if r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let rt = self.rt();
        let stops = [
            D2D1_GRADIENT_STOP { position: 0.0, color: c.d2d() },
            D2D1_GRADIENT_STOP { position: end, color: c.alpha(0.0).d2d() },
            D2D1_GRADIENT_STOP { position: 1.0, color: c.alpha(0.0).d2d() },
        ];
        let rr = D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius };
        // SAFETY: drawing inside BeginDraw/EndDraw.
        unsafe {
            let Some(coll) = self.stops(&stops) else { return };
            let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                center: Vector2 { X: cx, Y: cy },
                gradientOriginOffset: Vector2 { X: 0.0, Y: 0.0 },
                radiusX: rx,
                radiusY: ry,
            };
            if let Ok(b) = rt.CreateRadialGradientBrush(&props, None, &coll) {
                rt.FillRoundedRectangle(&rr, &b);
            }
        }
    }

    /// Strokes a 24×24 design icon (SVG path data) into a `size`-DIP square centred at `(cx, cy)`, with round caps
    /// and joins; `stroke` is the SVG `stroke-width` in icon units. `turn` rotates it in degrees around its centre.
    pub fn icon(&mut self, d: &'static str, (cx, cy): (f32, f32), size: f32, stroke: f32, c: Rgba, turn: f32) {
        let Some(geo) = self.g.path(d) else { return };
        let k = size / 24.0;
        let m = Matrix3x2::translation(-12.0, -12.0)
            * Matrix3x2::rotation(turn)
            * Matrix3x2::scale(k, k)
            * Matrix3x2::translation(cx, cy);
        let (rt, b, round) = (self.rt(), self.brush(c), self.g.round.clone());
        let cur = self.world();
        // SAFETY: drawing inside BeginDraw/EndDraw; the transform is restored.
        unsafe {
            rt.SetTransform(&(m * cur));
            rt.DrawGeometry(&geo, &b, stroke, &round);
            rt.SetTransform(&cur);
        }
    }

    /// Fills a 24×24 design path (no stroke) into a `size`-DIP square centred at `(cx, cy)`.
    pub fn glyph(&mut self, d: &'static str, (cx, cy): (f32, f32), size: f32, c: Rgba) {
        let Some(geo) = self.g.path(d) else { return };
        let k = size / 24.0;
        let m = Matrix3x2::translation(-12.0, -12.0) * Matrix3x2::scale(k, k) * Matrix3x2::translation(cx, cy);
        let (rt, b) = (self.rt(), self.brush(c));
        let cur = self.world();
        // SAFETY: drawing inside BeginDraw/EndDraw; the transform is restored.
        unsafe {
            rt.SetTransform(&(m * cur));
            rt.FillGeometry(&geo, &b, None);
            rt.SetTransform(&cur);
        }
    }

    /// CSS `box-shadow: inset 0 <dy>px 0 <c>` on a rounded rectangle: the strip of the box that a copy of itself moved by `dy`
    /// leaves uncovered (`dy > 0` lights the top edge, `dy < 0` the bottom one), following the corners.
    pub fn inset_edge(&mut self, r: Rect, radius: f32, dy: f32, c: Rgba) {
        if c.a <= 0.0 || r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let rounded = |r: Rect| D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius };
        let (rt, b) = (self.rt(), self.brush(c));
        let f = &self.g.factory;
        // SAFETY: plain geometry work on the factory; the result is filled inside BeginDraw/EndDraw.
        unsafe {
            let strip = (|| -> Result<ID2D1PathGeometry> {
                let (a, moved) = (f.CreateRoundedRectangleGeometry(&rounded(r))?, f.CreateRoundedRectangleGeometry(&rounded(r.shift(0.0, dy)))?);
                let path = f.CreatePathGeometry()?;
                let sink = path.Open()?;
                a.CombineWithGeometry(&moved, D2D1_COMBINE_MODE_EXCLUDE, None, 0.1, &sink)?;
                sink.Close()?;
                path.cast()
            })();
            if let Ok(path) = strip {
                rt.FillGeometry(&path, &b, None);
            }
        }
    }

    /// CSS `border: <w>px dashed` round a rounded rectangle: `r` is the border box, the dashes lie inside it, `dash` and `gap` are in
    /// units of `w`.
    pub fn dashed_round(&mut self, r: Rect, radius: f32, w: f32, dash: f32, gap: f32, c: Rgba) {
        if c.a <= 0.0 || r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let b = self.brush(c);
        let props = D2D1_STROKE_STYLE_PROPERTIES1 {
            startCap: D2D1_CAP_STYLE_FLAT,
            endCap: D2D1_CAP_STYLE_FLAT,
            dashCap: D2D1_CAP_STYLE_FLAT,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            miterLimit: 10.0,
            dashStyle: D2D1_DASH_STYLE_CUSTOM,
            dashOffset: 0.0,
            transformType: D2D1_STROKE_TRANSFORM_TYPE_NORMAL,
        };
        let ctx = self.dev().cur.clone();
        let factory = self.g.factory.clone();
        let rad = (radius - w / 2.0).max(0.0);
        let rr = D2D1_ROUNDED_RECT { rect: r.inset(w / 2.0).d2d(), radiusX: rad, radiusY: rad };
        // SAFETY: a stroke style and a geometry made and used inside BeginDraw/EndDraw.
        unsafe {
            let Ok(style) = factory.CreateStrokeStyle(&props, Some(&[dash, gap])) else { return };
            let Ok(geo) = factory.CreateRoundedRectangleGeometry(&rr) else { return };
            ctx.DrawGeometry(&geo, &b, w, &style);
        }
    }

    /// CSS `linear-gradient(<deg>deg, stops..)` in a rounded rectangle: 0 is towards the top, 90 towards the right, 180 down.
    pub fn gradient_angle(&mut self, r: Rect, radius: f32, deg: f32, stops: &[(f32, Rgba)]) {
        let stops: Vec<D2D1_GRADIENT_STOP> = stops.iter().map(|(p, c)| D2D1_GRADIENT_STOP { position: *p, color: c.d2d() }).collect();
        let (rt, rr) = (self.rt(), D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius });
        let a = deg.to_radians();
        let (dx, dy) = (a.sin(), -a.cos());
        let half = (r.w * dx.abs() + r.h * dy.abs()) / 2.0;
        // SAFETY: drawing inside BeginDraw/EndDraw.
        unsafe {
            let Some(coll) = self.stops(&stops) else { return };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: Vector2 { X: r.cx() - dx * half, Y: r.cy() - dy * half },
                endPoint: Vector2 { X: r.cx() + dx * half, Y: r.cy() + dy * half },
            };
            if let Ok(b) = rt.CreateLinearGradientBrush(&props, None, &coll) {
                rt.FillRoundedRectangle(&rr, &b);
            }
        }
    }
}

// dynamic paths: the charts of the Task Manager and the sparklines (an icon's path is `&'static str`; these come from data)

impl Canvas<'_> {
    /// A line through `pts` (DIPs), `w` wide, round joins and caps, in one colour: a chart's curve.
    pub fn polyline(&mut self, pts: &[(f32, f32)], w: f32, c: Rgba) {
        if c.a <= 0.0 || pts.len() < 2 {
            return;
        }
        let at = |p: &(f32, f32)| svg::Pt { x: p.0, y: p.1 };
        let mut segs = vec![Seg::Move(at(&pts[0]))];
        segs.extend(pts[1..].iter().map(|p| Seg::Line(at(p))));
        let Ok(geo) = build_path(&self.g.factory, &segs) else { return };
        let (rt, b, round) = (self.rt(), self.brush(c), self.g.round.clone());
        // SAFETY: drawing inside BeginDraw/EndDraw.
        unsafe { rt.DrawGeometry(&geo, &b, w, &round) };
    }

    /// The area between the line through `pts` and the horizontal `base_y`, filled with a vertical gradient from `top` (at the
    /// highest point of the line) to `bottom` (at `base_y`); the same colour twice is a flat fill.
    pub fn area(&mut self, pts: &[(f32, f32)], base_y: f32, top: Rgba, bottom: Rgba) {
        if pts.len() < 2 || (top.a <= 0.0 && bottom.a <= 0.0) {
            return;
        }
        let at = |x: f32, y: f32| svg::Pt { x, y };
        let mut segs = vec![Seg::Move(at(pts[0].0, base_y))];
        segs.extend(pts.iter().map(|p| Seg::Line(at(p.0, p.1))));
        segs.push(Seg::Line(at(pts[pts.len() - 1].0, base_y)));
        segs.push(Seg::Close);
        let Ok(geo) = build_path(&self.g.factory, &segs) else { return };
        let rt = self.rt();
        // SAFETY: drawing inside BeginDraw/EndDraw.
        unsafe {
            if top == bottom {
                let b = self.brush(top);
                rt.FillGeometry(&geo, &b, None);
                return;
            }
            let high = pts.iter().map(|p| p.1).fold(f32::MAX, f32::min).min(base_y);
            let stops = [D2D1_GRADIENT_STOP { position: 0.0, color: top.d2d() }, D2D1_GRADIENT_STOP { position: 1.0, color: bottom.d2d() }];
            let Some(coll) = self.stops(&stops) else { return };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: 0.0, Y: high }, endPoint: Vector2 { X: 0.0, Y: base_y.max(high + 1.0) } };
            if let Ok(b) = rt.CreateLinearGradientBrush(&props, None, &coll) {
                rt.FillGeometry(&geo, &b, None);
            }
        }
    }
}

#[cfg(test)]
mod polyline_tests {
    use super::*;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};

    #[test]
    fn a_polyline_and_an_area_draw_where_their_points_are_and_nowhere_else() {
        // SAFETY: COM for WIC on the test thread.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok() };
        let mut g = Gfx::new(1.0).expect("direct2d");
        let mut s = Surface::new();
        g.paint(&mut s, 100, 60, |c| {
            let pts = [(10.0, 40.0), (50.0, 20.0), (90.0, 40.0)];
            c.area(&pts, 55.0, Rgba::hex(0x3366cc), Rgba::hex(0x3366cc));
            c.polyline(&pts, 2.0, Rgba::hex(0xff0000));
        })
        .expect("a frame");
        let px = |x: usize, y: usize| s.pixels()[y * 100 + x];
        assert_eq!(px(50, 45) >> 24, 255, "under the peak, inside the area");
        assert_eq!(px(50, 10) >> 24, 0, "above the line nothing is drawn");
        assert_eq!(px(5, 45) >> 24, 0, "left of the first point nothing is drawn");
        assert_eq!(px(50, 58) >> 24, 0, "below the base nothing is drawn");
        assert!(((px(50, 20) >> 16) & 255) > 200 && (px(50, 20) & 255) < 60, "the line is red where it peaks");
        // too few points, or a clear colour, draw nothing and do not fail
        let mut s2 = Surface::new();
        g.paint(&mut s2, 20, 20, |c| {
            c.polyline(&[(1.0, 1.0)], 2.0, Rgba::hex(0xff0000));
            c.area(&[(1.0, 1.0), (9.0, 9.0)], 15.0, Rgba::TRANSPARENT, Rgba::TRANSPARENT);
        })
        .expect("a frame");
        assert!(s2.pixels().iter().all(|p| p >> 24 == 0));
    }
}
