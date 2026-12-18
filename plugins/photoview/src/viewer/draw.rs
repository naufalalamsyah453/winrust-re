//! How the viewer is drawn (PhotoViewer.html): the caption, the stage with the picture, the arrows, the navigator and the zoom
//! HUD, the cards of a broken picture, an empty window and a drop, the filmstrip and the details panel.
use super::*;

// ---------------------------------------------------------------------------------------------------------------------
// drawing: the caption

/// A square button of the caption (`.tb`): the icon, a plate that comes up under the pointer, `on` when it is pressed in.
#[allow(clippy::too_many_arguments)]
fn tool(c: &mut Canvas<'_>, f: &mut Frame<'_>, id: Id, r: Rect, icon: Option<&'static str>, tip: &'static str, on: bool, danger: bool) {
    let hot = f.focusable(id, r);
    f.hand();
    f.tip(tip);
    c.transformed(r.cx(), r.cy(), 1.0 - 0.08 * hot.press, 0.0, 0.0, |c| {
        let plate = if danger {
            Rgba::css(229, 72, 77, 0.18 * hot.hover)
        } else {
            Rgba::white(if on { 0.12_f32.max(0.09 * hot.hover) } else { 0.09 * hot.hover })
        };
        c.fill(r, 9.0, plate);
        let ink = if danger {
            ui_look::T2.mix(ui_look::RED, hot.hover)
        } else if on {
            ui_look::T1
        } else {
            ui_look::T2.mix(ui_look::T1, hot.hover)
        };
        match icon {
            Some(d) => c.icon(d, (r.cx(), r.cy()), 16.0, 1.9, ink, 0.0),
            // the three dots of "More": filled circles of 1.6 in a 24 box
            None => {
                for dx in [-4.33, 0.0, 4.33] {
                    c.circle(r.cx() + dx, r.cy(), 1.07, ink);
                }
            }
        }
    });
    if hot.focus {
        c.ring(r.inset(-3.0), 12.0, 2.0, ui_look::focus_ring().fade(0.9));
    }
}

impl Viewer {
    pub(super) fn draw_caption(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, w: f32) {
        let n = self.n();
        let name = self.current().map_or_else(|| "Photo viewer".to_string(), |e| e.name.clone());
        let pos = if n > 0 { format!("{} of {n}", self.index() + 1) } else { String::new() };
        let has_pic = self.shown_gpu().is_some();
        let label = match self.geo() {
            Some(g) if has_pic => zoom_label(self.zm, g.fit()),
            _ => "—".to_string(),
        };
        let zf = Font::new(12.0, 600).tabular();
        let zc_w = (c.measure(&label, zf).ceil() + 16.0).max(58.0);
        let group_w = zc_w + 68.0;
        let tools_w = if n > 0 { group_w + 187.0 } else { 0.0 };
        let cap = Caption {
            bg: look::BAR,
            title: &name,
            sub: &pos,
            glyph: look::GLYPH,
            tile: [Rgba::hex(0xffb46b), Rgba::hex(0xe86a8e), Rgba::hex(0x7b6cf0)],
            max: f.maximized(),
            tools_w,
        };
        let tools = caption(c, f, Rect::new(0.0, 0.0, w, CAPTION), &cap);
        if n == 0 {
            return;
        }
        // the zoom group: - 100 % +, in a plate of its own
        let g = Rect::new(tools.x, 8.0, group_w, 32.0);
        c.fill(g, 10.0, Rgba::white(0.05));
        let small = |c: &mut Canvas<'_>, f: &mut Frame<'_>, id: Id, r: Rect, icon: &'static str, tip: &'static str| {
            let hot = f.focusable(id, r);
            f.hand();
            f.tip(tip);
            c.transformed(r.cx(), r.cy(), 1.0 - 0.08 * hot.press, 0.0, 0.0, |c| {
                c.fill(r, 8.0, Rgba::white(0.09 * hot.hover));
                c.icon(icon, (r.cx(), r.cy()), 15.0, 2.0, ui_look::T2.mix(ui_look::T1, hot.hover), 0.0);
            });
            if hot.focus {
                c.ring(r.inset(-3.0), 11.0, 2.0, ui_look::focus_ring().fade(0.9));
            }
        };
        small(c, f, ID_ZOOM_OUT, Rect::new(g.x + 2.0, 10.0, 30.0, 28.0), look::ICON_MINUS, "Zoom out (−)");
        let zr = Rect::new(g.x + 34.0, 10.0, zc_w, 28.0);
        let hot = f.focusable(ID_ZOOM, zr);
        f.hand();
        f.tip("Fit ↔ 100% (F, 1)");
        c.fill(zr, 8.0, Rgba::white(0.1 * hot.hover));
        c.text(&label, zr, zf, ui_look::T1, Align::Center);
        if hot.focus {
            c.ring(zr.inset(-3.0), 11.0, 2.0, ui_look::focus_ring().fade(0.9));
        }
        small(c, f, ID_ZOOM_IN, Rect::new(zr.x + zr.w + 2.0, 10.0, 30.0, 28.0), look::ICON_PLUS, "Zoom in (+)");
        // a hairline, then the four buttons, 10 apart
        let sep = g.x + g.w + 10.0 + 4.0;
        c.fill(Rect::new(sep, 14.0, 1.0, 20.0), 0.0, Rgba::white(0.08));
        let x0 = sep + 1.0 + 4.0 + 10.0;
        let more = f.menu_open();
        tool(c, f, ID_ROTATE, Rect::new(x0, 8.0, 32.0, 32.0), Some(look::ICON_ROTATE), "Rotate (R)", false, false);
        tool(c, f, ID_INFO, Rect::new(x0 + 42.0, 8.0, 32.0, 32.0), Some(look::ICON_INFO), "Details (I)", self.info, false);
        tool(c, f, ID_DELETE, Rect::new(x0 + 84.0, 8.0, 32.0, 32.0), Some(look::ICON_TRASH), "Move to Recycle Bin (Del)", false, true);
        tool(c, f, ID_MORE, Rect::new(x0 + 126.0, 8.0, 32.0, 32.0), None, "More", more, false);
    }

    // -------------------------------------------------------------------------------------------------------------
    // the stage

    pub(super) fn draw_stage(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, st: Rect) {
        c.fill(st, 0.0, look::STAGE);
        f.item(ID_STAGE, st);
        if self.zm.is_some() {
            f.hand();
        }
        let over = matches!(f.hover, Some(ID_STAGE | ID_PREV | ID_NEXT));
        let state = self.cur_state();
        let cur = self.current().map(|e| (e.path.clone(), e.name.clone()));
        if self.card_for != cur.as_ref().map(|c| c.0.clone()) {
            self.card_for = cur.as_ref().map(|c| c.0.clone());
            self.card_fresh = true;
        }
        self.draw_picture(c, f, st);
        match (&state, &cur) {
            (Cur::Failed, Some((_, name))) => self.draw_error(c, f, st, name),
            (Cur::None, _) if !self.drop_on => self.draw_empty(c, f, st),
            _ => {}
        }
        if self.shown_gpu().is_some() {
            self.draw_nav(c, f, st, over);
            self.draw_navigator(c, st);
        }
        self.draw_hud(c, f, st);
        if self.drop_on {
            self.draw_drop(c, f, st);
        }
    }

    fn draw_picture(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, st: Rect) {
        let (Some(geo), Some(p)) = (self.geo(), self.shown.clone()) else { return };
        let target = geo.shown(self.zm);
        let stage_changed = self.last_stage != (st.w, st.h);
        self.last_stage = (st.w, st.h);
        // a window being resized or a picture being dragged does not trail behind: only the user's own moves glide
        let dur = if self.snap || self.drag.is_some() || stage_changed { 0 } else { 340 };
        self.snap = false;
        let (z, ox, oy) = (f.tween(K_ZOOM, 0, target.z, dur, SPRING), f.tween(K_OX, 0, target.ox, dur, SPRING), f.tween(K_OY, 0, target.oy, dur, SPRING));
        let rot = f.tween(K_ROT, 0, self.rot_of(&p) as f32, dur, SPRING);
        // the slide: 0.42 s from the side (or a fade), and what makes the stage's frames while it runs
        let (t, dir) = match self.slide.as_mut() {
            Some(s) => {
                let t = play(f, K_SLIDE + (s.shot % 2) as i32, s.fresh, 420, SPRING);
                s.fresh = false;
                (t, s.dir)
            }
            None => (1.0, Dir::Fade),
        };
        if t >= 0.999 {
            self.slide = None;
        }
        let (dx, k) = match dir {
            Dir::Right => (36.0, 0.985),
            Dir::Left => (-36.0, 0.985),
            Dir::Fade => (0.0, 0.97),
        };
        let (dx, k) = (dx * (1.0 - t), k + (1.0 - k) * t);
        let Some(g) = self.gpu.get(&p) else { return };
        let s = self.scale;
        if let Some(a) = &g.ambient {
            // `left/top -10 %, 120 % x 120 %, object-fit: cover, opacity .32`
            let b = Rect::new(st.x - 0.1 * st.w, st.y - 0.1 * st.h, 1.2 * st.w, 1.2 * st.h);
            let m = (b.w / a.w).max(b.h / a.h);
            c.picture_in(a, Rect::new(b.cx() - a.w * m / 2.0, b.cy() - a.h * m / 2.0, a.w * m, a.h * m), 0.0, 0.32, Sample::Linear);
        }
        let (iw, ih) = (g.w as f32 / s * z, g.h as f32 / s * z);
        let r = Rect::new(st.cx() + ox - iw / 2.0, st.cy() + oy - ih / 2.0, iw, ih);
        let (sin, cos) = (rot.to_radians().sin().abs(), rot.to_radians().cos().abs());
        let (bw, bh) = (iw * cos + ih * sin, iw * sin + ih * cos);
        let bound = Rect::new(r.cx() - bw / 2.0, r.cy() - bh / 2.0, bw, bh);
        let sample = if z < 0.999 { Sample::Smooth } else if z >= 2.0 { Sample::Nearest } else { Sample::Linear };
        let covers = bound.x <= st.x && bound.y <= st.y && bound.x + bound.w >= st.x + st.w && bound.y + bound.h >= st.y + st.h;
        c.faded(t, |c| {
            c.transformed(st.cx(), st.cy(), k, dx, 0.0, |c| {
                if !covers {
                    c.shadow(bound, 3.0, 20.0, 60.0, Rgba::new(0.0, 0.0, 0.0, 0.45));
                }
                c.picture_in(&g.pic, r, rot, 1.0, sample);
            });
        });
    }

    /// The round arrows at the edges: they come up while the pointer is over the stage, and are not there at the ends of the list.
    fn draw_nav(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, st: Rect, over: bool) {
        let (i, n) = (self.index(), self.n());
        for (id, enabled, x, d) in [(ID_PREV, i > 0, st.x + 16.0, look::ICON_PREV), (ID_NEXT, i + 1 < n, st.x + st.w - 16.0 - 44.0, look::ICON_NEXT)] {
            let op = f.tween(id, 3, f32::from(over && enabled), 200, EASE);
            if !enabled {
                continue;
            }
            let r = Rect::new(x, st.cy() - 22.0, 44.0, 44.0);
            let hot = f.item(id, r);
            f.hand();
            if op <= 0.003 {
                continue;
            }
            c.faded(op, |c| {
                c.transformed(r.cx(), r.cy(), 1.0 - 0.08 * hot.press, 0.0, 0.0, |c| {
                    c.outside(r, 22.0, |c| c.shadow(r, 22.0, 8.0, 24.0, Rgba::new(0.0, 0.0, 0.0, 0.4)));
                    c.fill(r, 22.0, Rgba::css(20, 21, 26, 0.66).mix(Rgba::css(30, 31, 38, 0.86), hot.hover));
                    c.ring(r.inset(-1.0), 23.0, 1.0, Rgba::white(0.12));
                    c.icon(d, (r.cx(), r.cy()), 18.0, 2.4, Rgba::pure_white(1.0), 0.0);
                });
            });
        }
    }

    /// The small picture at the corner with the part in view outlined (when the picture is bigger than the stage).
    fn draw_navigator(&self, c: &mut Canvas<'_>, st: Rect) {
        let (Some(geo), Some((p, g))) = (self.geo(), self.shown_gpu()) else { return };
        let Some(n) = geo.navigator(self.zm, self.rot_of(p).rem_euclid(180) != 0) else { return };
        let r = Rect::new(st.x + st.w - 16.0 - n.w, st.y + st.h - 16.0 - n.h, n.w, n.h);
        c.outside(r, 8.0, |c| c.shadow(r, 8.0, 10.0, 30.0, Rgba::new(0.0, 0.0, 0.0, 0.5)));
        c.masked(r, 8.0, Xf::NONE, |c| {
            c.picture_in(&g.pic, r, 0.0, 0.75, Sample::Smooth);
            let v = Rect::new(r.x + n.x, r.y + n.y, n.vw, n.vh);
            // `box-shadow: 0 0 0 999px rgba(0,0,0,.45)` round the outline: the rest of the small picture is dimmed
            let dim = Rgba::new(0.0, 0.0, 0.0, 0.45);
            c.fill(Rect::new(r.x, r.y, r.w, v.y - r.y), 0.0, dim);
            c.fill(Rect::new(r.x, v.y + v.h, r.w, r.y + r.h - v.y - v.h), 0.0, dim);
            c.fill(Rect::new(r.x, v.y, v.x - r.x, v.h), 0.0, dim);
            c.fill(Rect::new(v.x + v.w, v.y, r.x + r.w - v.x - v.w, v.h), 0.0, dim);
            c.ring(v, 3.0, 1.5, Rgba::pure_white(1.0));
        });
        c.ring(r.inset(-1.0), 9.0, 1.0, Rgba::white(0.18));
    }

    /// The zoom in the middle of the stage: it comes in over 14 % of 1.1 s, stays, and goes.
    fn draw_hud(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, st: Rect) {
        let Some(h) = self.hud.as_mut() else { return };
        let t = play(f, K_HUD + (h.shot % 2) as i32, h.fresh, HUD_MS as u32, LINEAR);
        h.fresh = false;
        let (op, k) = if t < 0.14 {
            let e = EASE.ease(t / 0.14);
            (e, 0.92 + 0.08 * e)
        } else if t < 0.78 {
            (1.0, 1.0)
        } else {
            let e = EASE.ease(((t - 0.78) / 0.22).min(1.0));
            (1.0 - e, 1.0 - 0.02 * e)
        };
        let font = Font::new(15.0, 600).tabular();
        let tw = c.measure(&h.text, font).ceil();
        let r = Rect::new((st.cx() - (tw + 28.0) / 2.0).round(), (st.cy() - 17.0).round(), tw + 28.0, 34.0);
        let text = h.text.clone();
        c.faded(op, |c| {
            c.transformed(st.cx(), st.cy(), k, 0.0, 0.0, |c| {
                c.fill(r, 12.0, Rgba::css(16, 17, 22, 0.78));
                c.text(&text, r, font, look::ON_DARK, Align::Center);
            });
        });
    }

    /// A card in the middle of the stage: it comes up 8 DIPs over 0.4 s.
    fn card(&mut self, f: &mut Frame<'_>) -> (f32, f32) {
        let t = play(f, K_CARD, self.card_fresh, 400, SPRING);
        self.card_fresh = false;
        (t, 8.0 * (1.0 - t))
    }

    fn draw_error(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, st: Rect, name: &str) {
        let (op, dy) = self.card(f);
        let msg = error_text(name);
        let (tf, mf) = (Font::new(16.0, 600), Font::new(13.0, 400));
        let lines = c.lines(msg, mf, 420.0).max(1);
        let text_h = 19.0 + 6.0 + lines as f32 * 19.5;
        let total = 72.0 + 14.0 + text_h + 14.0 + 4.0 + 34.0;
        let top = (st.cy() - total / 2.0).round();
        let x = st.cx();
        let can_next = self.index() + 1 < self.n();
        c.faded(op, |c| {
            c.transformed(0.0, 0.0, 1.0, 0.0, dy, |c| {
                let tile = Rect::new(x - 36.0, top, 72.0, 72.0);
                c.fill(tile, 20.0, Rgba::white(0.05));
                c.ring(tile, 20.0, 1.0, Rgba::white(0.08));
                c.icon(look::ICON_BAD, (tile.cx(), tile.cy()), 30.0, 1.7, ui_look::T3, 0.0);
                let ty = top + 72.0 + 14.0;
                let title = format!("Can’t open {name}");
                c.text_fit(&title, Rect::new(x - 210.0, ty, 420.0, 19.0), tf, ui_look::T1, Align::Center);
                for (i, line) in wrap_lines(c, msg, mf, 420.0).iter().enumerate() {
                    c.text(line, Rect::new(x - 210.0, ty + 19.0 + 6.0 + i as f32 * 19.5, 420.0, 19.5), mf, ui_look::T2, Align::Center);
                }
                let by = ty + text_h + 14.0 + 4.0;
                let lw = |c: &mut Canvas<'_>, l: &str| c.measure(l, Font::new(13.0, 600)).ceil() + 28.0;
                let (w1, w2) = (lw(c, "Show in folder"), lw(c, "Next picture"));
                let total_w = w1 + if can_next { 8.0 + w2 } else { 0.0 };
                let bx = x - total_w / 2.0;
                button::button(c, f, ID_ERR_SHOW, Rect::new(bx, by, w1, 34.0), "Show in folder", Kind::Quiet);
                if can_next {
                    button::button(c, f, ID_ERR_NEXT, Rect::new(bx + w1 + 8.0, by, w2, 34.0), "Next picture", Kind::Accent);
                }
            });
        });
    }

    fn draw_empty(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, st: Rect) {
        let (op, dy) = self.card(f);
        let total = 80.0 + 16.0 + (21.0 + 6.0 + 16.0) + 16.0 + 36.0;
        let top = (st.cy() - total / 2.0).round();
        let x = st.cx();
        c.faded(op, |c| {
            c.transformed(0.0, 0.0, 1.0, 0.0, dy, |c| {
                // two pictures on top of each other, the front one lit
                let (ox, oy) = (x - 48.0, top);
                let back = Rect::new(ox + 8.0, oy + 10.0, 64.0, 52.0);
                c.rotated(back.cx(), back.cy(), -9.0, |c| {
                    c.shadow(back, 10.0, 8.0, 20.0, Rgba::new(0.0, 0.0, 0.0, 0.4));
                    c.fill(back, 10.0, Rgba::pair(0x2a2b33, 0x2a2b33));
                });
                let front = Rect::new(ox + 22.0, oy + 6.0, 66.0, 54.0);
                c.rotated(front.cx(), front.cy(), 6.0, |c| {
                    c.shadow(front, 10.0, 10.0, 26.0, Rgba::new(0.0, 0.0, 0.0, 0.5));
                    c.gradient_angle(front, 10.0, 160.0, &[(0.0, Rgba::hex(0xffb46b)), (0.55, Rgba::hex(0xe86a8e)), (1.0, Rgba::hex(0x7b6cf0))]);
                    c.masked(front, 10.0, Xf { cx: front.cx(), cy: front.cy(), k: 1.0, dx: 0.0, dy: 0.0 }, |c| {
                        c.glyph("M0 44l18-16 12 10 10-8 26 20v4H0z", (front.x + 12.0, front.y + 12.0), 24.0, Rgba::new(20.0 / 255.0, 14.0 / 255.0, 40.0 / 255.0, 0.55));
                    });
                    c.circle(front.x + 48.0, front.y + 16.0, 5.0, Rgba::pure_white(0.85));
                    c.ring(front, 10.0, 3.0, Rgba::pure_white(0.9));
                });
                let ty = top + 80.0 + 16.0;
                c.text("No picture open", Rect::new(x - 250.0, ty, 500.0, 21.0), Font::new(17.0, 600), ui_look::T1, Align::Center);
                c.text("Open a picture with this program, or drop one here", Rect::new(x - 250.0, ty + 27.0, 500.0, 16.0), ui_look::BODY, ui_look::T2, Align::Center);
                let bw = c.measure("Browse Pictures", Font::new(13.0, 600)).ceil() + 32.0;
                let fw = c.measure("Open Folder", Font::new(13.0, 500)).ceil() + 30.0;
                let bx = x-(bw+fw+8.0)/2.0;
                button::button(c, f, ID_BROWSE, Rect::new(bx, ty + 43.0 + 16.0, bw, 36.0), "Browse Pictures", Kind::Accent);
                button::button(c, f, ID_BROWSE_FOLDER,Rect::new(bx+bw+8.0,ty+59.0,fw,36.0),"Open Folder",Kind::Quiet);
            });
        });
    }

    /// "Drop to open": a dashed frame over the stage while a file is dragged over the window.
    fn draw_drop(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, st: Rect) {
        let t = play(f, K_DROP, std::mem::take(&mut self.drop_fresh), 200, SPRING);
        let r = Rect::new(st.x + 14.0, st.y + 14.0, st.w - 28.0, st.h - 28.0);
        let acc = ui_look::accent();
        c.faded(t, |c| {
            c.transformed(r.cx(), r.cy(), 0.98 + 0.02 * t, 0.0, 0.0, |c| {
                c.fill(r, 18.0, look::STAGE.mix(acc, 0.08));
                c.dashed_round(r, 18.0, 2.0, 3.0, 3.0, acc.fade(0.8));
                let top = r.cy() - 44.0;
                c.icon(look::ICON_DROP, (r.cx(), top + 17.0), 34.0, 1.8, acc, 0.0);
                c.text("Drop to open", Rect::new(r.x, top + 44.0, r.w, 18.0), Font::new(15.0, 600), ui_look::T1, Align::Center);
                c.text("JPEG, PNG, WebP, GIF, BMP", Rect::new(r.x, top + 72.0, r.w, 16.0), ui_look::BODY, ui_look::T2, Align::Center);
            });
        });
    }

    // -------------------------------------------------------------------------------------------------------------
    // the filmstrip

    pub(super) fn draw_strip(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect) {
        c.fill(r, 0.0, look::BAR);
        c.fill(Rect::new(r.x, r.y - 1.0, r.w, 1.0), 0.0, Rgba::white(0.06));
        let Some(fol) = self.folder.as_ref() else { return };
        let (cur, es) = (fol.index(), fol.entries());
        let half = (r.w / 2.0 / 40.0).ceil() as usize + 2;
        let (lo, hi) = (cur.saturating_sub(half), (cur + half + 1).min(es.len()));
        let cells: Vec<f32> = es[lo..hi]
            .iter()
            .map(|e| {
                let ar = self.thumbs.get(&e.path).map_or(1.3, |(t, _)| (t.w as f32 / t.h as f32).clamp(0.75, 1.6));
                (46.0 * ar).round()
            })
            .collect();
        let xs = strip_layout(&cells, cur - lo, r.w, 16.0, 8.0);
        let acc = ui_look::accent();
        f.clipped(c, r, |c, f| {
            for (k, j) in (lo..hi).enumerate() {
                let e = &es[j];
                let b = Rect::new(r.x + xs[k], r.y + 15.0, cells[k], 46.0);
                if b.x + b.w < r.x || b.x > r.x + r.w {
                    continue;
                }
                let id = ID_THUMB + j as Id;
                let on = j == cur;
                let hot = f.focusable(id, b);
                f.hand();
                f.tip(e.name.clone());
                let cur_t = f.tween(id, 3, f32::from(on), 280, SPRING);
                let (k_s, dy) = (1.0 + 0.08 * cur_t, -2.0 * hot.hover);
                let op = if on { 1.0 } else { 0.55 + 0.45 * hot.hover };
                let xf = Xf { cx: b.cx(), cy: b.cy(), k: k_s, dx: 0.0, dy };
                c.faded(op, |c| {
                    c.transformed(b.cx(), b.cy(), k_s, 0.0, dy, |c| {
                        if on {
                            c.outside(b, 8.0, |c| c.shadow(b, 8.0, 6.0, 16.0, Rgba::new(0.0, 0.0, 0.0, 0.45)));
                        }
                        c.fill(b, 8.0, look::THUMB_BG);
                    });
                    match self.thumbs.get(&e.path) {
                        Some((_, pic)) => c.masked(b, 8.0, xf, |c| c.transformed(b.cx(), b.cy(), k_s, 0.0, dy, |c| c.picture_in(pic, b, 0.0, 1.0, Sample::Smooth))),
                        None if self.dec.thumb_failed(&e.path) => c.transformed(b.cx(), b.cy(), k_s, 0.0, dy, |c| c.icon(look::ICON_BAD_SMALL, (b.cx(), b.cy()), 16.0, 1.8, ui_look::T3, 0.0)),
                        None => {}
                    }
                    c.transformed(b.cx(), b.cy(), k_s, 0.0, dy, |c| {
                        if on {
                            c.ring(b.inset(-2.0), 10.0, 2.0, acc);
                        } else {
                            c.ring(b, 8.0, 1.0, Rgba::pure_white(0.06));
                        }
                    });
                });
                if hot.focus {
                    c.ring(b.inset(-3.0), 11.0, 2.0, ui_look::focus_ring().fade(0.9));
                }
            }
        });
    }

    // -------------------------------------------------------------------------------------------------------------
    // the details panel

    fn facts(&self) -> Vec<(&'static str, String)> {
        let Some(e) = self.current() else { return Vec::new() };
        let g = self.gpu.get(&e.path);
        let dash = || "—".to_string();
        let (dims, mp) = g.map_or((dash(), dash()), |g| {
            (format!("{} × {}", g.meta.width, g.meta.height), format!("{:.1} MP", f64::from(g.meta.width) * f64::from(g.meta.height) / 1e6))
        });
        let mut v = vec![("Dimensions", dims), ("Resolution", mp), ("Size", fmt_size(e.size)), ("Modified", fmt_modified(e.modified)), ("Folder", self.where_.clone())];
        if let Some(m) = g.map(|g| &g.meta) {
            for (k, val) in [("Taken", m.taken.clone()), ("Camera", m.camera.clone()), ("Lens", m.lens.clone()), ("Exposure", m.exposure.clone()), ("ISO", m.iso.map(|i| i.to_string()))] {
                v.extend(val.map(|s| (k, s)));
            }
        }
        v
    }

    pub(super) fn draw_info(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect) {
        c.fill(r, 0.0, look::BAR);
        c.fill(Rect::new(r.x - 1.0, r.y, 1.0, r.h), 0.0, Rgba::white(0.06));
        f.item(ID_PANEL, r);
        let Some(e) = self.current() else { return };
        let (name, kind, has_pic) = (e.name.clone(), kind_of(&e.name), self.gpu.contains_key(&e.path));
        let facts = self.facts();
        let palette = self.gpu.get(&e.path).map(|g| g.palette);
        let scroll = f.tween(K_SCROLL, 0, self.info_scroll, 150, EASE);
        let (x, w) = (r.x + 18.0, r.w - 36.0);
        let name_f = Font::new(15.0, 600);
        let lines = c.lines(&name, name_f, w).clamp(1, 4);
        let mut y = r.y + 18.0 - scroll;
        f.clipped(c, r, |c, f| {
            c.text_wrapped(&name, Rect::new(x, y, w, lines as f32 * 19.5), name_f, ui_look::T1, 19.5, 4);
            y += lines as f32 * 19.5 + 4.0;
            c.text(&kind, Rect::new(x, y, w, 16.0), ui_look::BODY, ui_look::T3, Align::Start);
            y += 16.0 + 18.0;
            let ff = Font::new(12.5, 400).tabular();
            for (k, v) in &facts {
                c.text(k, Rect::new(x, y, 92.0, 15.0), ff, ui_look::T3, Align::Start);
                c.text_fit(v, Rect::new(x + 102.0, y, w - 102.0, 15.0), ff, ui_look::T1, Align::End);
                y += 15.0 + 9.0;
            }
            y += 18.0 - 9.0;
            if let Some(pal) = palette {
                c.fill(Rect::new(x, y, w, 1.0), 0.0, Rgba::white(0.06));
                y += 1.0 + 16.0;
                c.text("Colors", Rect::new(x, y, 120.0, 16.0), Font::new(13.0, 600), ui_look::T1, Align::Start);
                c.text("Click to copy", Rect::new(x + w - 120.0, y, 120.0, 16.0), Font::new(12.0, 400), ui_look::T3, Align::End);
                y += 16.0 + 10.0;
                let sw = (w - 4.0 * 8.0) / 5.0;
                for (i, col) in pal.iter().enumerate() {
                    let b = Rect::new(x + i as f32 * (sw + 8.0), y, sw, 36.0);
                    let hot = f.item(ID_SWATCH + i as Id, b);
                    f.hand();
                    f.tip(hex(*col));
                    c.transformed(b.cx(), b.cy(), 1.0 + 0.06 * hot.hover, 0.0, -2.0 * hot.hover, |c| {
                        c.fill(b, 9.0, color(*col));
                        c.ring(b, 9.0, 1.0, Rgba::pure_white(0.12));
                    });
                }
                y += 36.0 + 18.0;
            }
            c.fill(Rect::new(x, y, w, 1.0), 0.0, Rgba::white(0.06));
            y += 1.0 + 16.0;
            if has_pic {
                wide_button(c, f, ID_WALL, Rect::new(x, y, w, 34.0), look::ICON_WALL, "Set as wallpaper", false);
                y += 34.0 + 8.0;
            }
            wide_button(c, f, ID_SHOW, Rect::new(x, y, w, 34.0), look::ICON_FOLDER, "Show in folder", true);
            y += 34.0;
        });
        self.info_max = (y + scroll + 18.0 - r.y - r.h).max(0.0);
        self.info_scroll = self.info_scroll.min(self.info_max);
    }
}

/// A button of the details panel: icon and label in the middle; `quiet` has a ring instead of a plate.
fn wide_button(c: &mut Canvas<'_>, f: &mut Frame<'_>, id: Id, r: Rect, icon: &'static str, label: &str, ring: bool) {
    let hot = f.focusable(id, r);
    f.hand();
    c.transformed(r.cx(), r.cy(), 1.0 - 0.03 * hot.press, 0.0, 0.0, |c| {
        if ring {
            c.fill(r, 10.0, Rgba::white(0.04 * hot.hover));
            c.ring(r, 10.0, 1.0, Rgba::white(0.1 + 0.06 * hot.hover));
        } else {
            c.fill(r, 10.0, Rgba::white(0.08 + 0.05 * hot.hover));
        }
        let ink = if ring { ui_look::T2 } else { ui_look::T1 };
        let font = Font::new(13.0, 500);
        let tw = c.measure(label, font).ceil();
        let x0 = r.cx() - (15.0 + 8.0 + tw) / 2.0;
        c.icon(icon, (x0 + 7.5, r.cy()), 15.0, 1.9, ink, 0.0);
        c.text(label, Rect::new(x0 + 23.0, r.y, tw + 2.0, r.h), font, ink, Align::Start);
    });
    if hot.focus {
        c.ring(r.inset(-3.0), 13.0, 2.0, ui_look::focus_ring().fade(0.9));
    }
}

/// The lines `text` breaks into at `width`, for text drawn line by line (centred paragraphs).
fn wrap_lines(c: &mut Canvas<'_>, text: &str, font: Font, width: f32) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match out.last_mut() {
            Some(l) if c.measure(&format!("{l} {word}"), font) <= width => {
                l.push(' ');
                l.push_str(word);
            }
            _ => out.push(word.to_string()),
        }
    }
    out
}
