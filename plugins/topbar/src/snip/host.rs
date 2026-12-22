//! The capture thread's state machine: the picker, the countdown and the recording, driven by the commands, the timers and
//! the windows' input.
use super::*;

impl Host {
    pub(super) fn idle(&self) -> bool {
        self.pick.is_none() && self.count.is_none() && self.rec.is_none() && self.starting.is_none()
    }

    /// Wants a frame at the screen's next tick.
    fn request(&self) {
        crate::pacing::set(self.ctl as isize, true);
    }

    pub(super) unsafe fn command(&mut self, c: Cmd) {
        match c {
            Cmd::Run(f) => f(self),
            Cmd::Open(k) => self.open(k),
            Cmd::ToggleRec if self.rec.as_ref().is_some_and(|r| r.leaving.is_none()) => self.stop_rec(),
            Cmd::ToggleRec => self.open(Kind::Rec),
            Cmd::StopRec => self.stop_rec(),
            Cmd::Cancel => {
                if let Some(cancelled) = &self.starting {
                    cancelled.store(true, Relaxed); // the recording that is starting is thrown away when it is up
                    if let Some(p) = &mut self.pick {
                        p.snip.counting = false;
                    }
                }
                if self.count.is_some() {
                    self.drop_count();
                }
                self.cancel_pick();
            }
        }
    }

    unsafe fn open(&mut self, kind: Kind) {
        if !can_open(kind, self.starting.is_some(), self.count.is_some(), self.pick.is_some(), self.rec.is_some()) {
            return;
        }
        let t = now();
        let staged = STAGED.load(Relaxed);
        let (mons, wins, frozen, raw) = match STAGE.lock().unwrap_or_else(|e| e.into_inner()).take() {
            Some(s) => (s.mons, s.wins, s.frozen, Vec::new()),
            None => {
                let mons = monitors();
                let wins = windows_on_screen();
                let raw = strip_windows();
                let frozen = freeze(&mons); // before any window of ours is up: this is the picture the picker works on
                (mons, wins, frozen, raw)
            }
        };
        if mons.is_empty() {
            return;
        }
        let mut opts = load_opts();
        opts.kind = kind;
        let at = if staged { 0 } else { model::mon_at(&mons, cursor_pos()) };
        let mut views = Vec::new();
        for (i, m) in mons.iter().enumerate() {
            if let Some(v) = View::new(*m, i, "topbar_snip", 0, true) {
                views.push(v);
            }
        }
        if views.len() != mons.len() {
            return;
        }
        let mut snip = Snip::new(mons, wins, opts, at, t);
        snip.rec_blocked = self.rec.is_some();
        // the strip of windows: their icons and pictures come from a thread of its own (those in sight from the frozen screen)
        let mut strip = model::strip_of(&raw, &snip.mons, at);
        strip.truncate(40);
        let feed: Vec<Feed> = strip
            .iter()
            .map(|w| {
                let mi = model::mon_at(&snip.mons, ((w.rect.l + w.rect.r) / 2, (w.rect.t + w.rect.b) / 2));
                let seen = w.rect.intersect(snip.mons[mi].rect).filter(|_| w.at == Where::Visible);
                Feed { hwnd: w.hwnd, at: w.at, crop: seen.map(|r| crop(&frozen[mi], snip.mons[mi].rect, r)) }
            })
            .collect();
        let scale = snip.mons[at].scale;
        snip.set_strip(strip, t);
        if !staged && !feed.is_empty() {
            feed_strip(feed, scale);
        }
        if !staged {
            snip.move_to(cursor_pos(), t); // the guides are on the pointer from the first frame
        }
        CURSOR.set(IDC_CROSS as usize);
        self.pick = Some(Pick { snip, views, frozen, last_click: (0, (0, 0)), busy: false, hidden: false, raising: None });
        self.frame();
        if let Some(p) = &self.pick {
            for v in &p.views {
                show(v.hwnd, v.mon == at && !staged);
            }
            if !staged {
                super::force_fg(p.views[at].hwnd);
            }
        }
        self.request();
    }

    unsafe fn cancel_pick(&mut self) {
        let Some(p) = &mut self.pick else { return };
        if p.busy {
            return;
        }
        save_opts(&p.snip.opts);
        self.end_pick(true);
    }

    /// Release only capture owned by the picker, never the independent recording control.
    unsafe fn reset_pick_input(&self) {
        if let Some(p) = &self.pick {
            if p.views.iter().any(|v| v.hwnd == GetCapture()) { ReleaseCapture(); }
            reset_pick_cursor();
        }
    }

    /// A capture is taken: from here the picker's windows pass every click on to the program below, so a slow or failed
    /// teardown can never leave the screen unreachable; a last timer removes the picker whatever happens.
    unsafe fn finish_capture(&mut self) {
        if let Some(p) = &self.pick {
            for v in &p.views { gfx::through(ui::panel::whwnd(v.hwnd)); }
        }
        SetTimer(self.ctl, T_SAFE, 1500, None);
    }

    /// One teardown for capture, cancel, and recording startup; clear visuals and cursor before returning to the app.
    unsafe fn drop_pick(&mut self) {
        self.reset_pick_input();
        for id in [T_FLASH, T_END, T_RAISED, T_SAFE] { KillTimer(self.ctl, id); }
        if let Some(p) = self.pick.take() {
            for v in &p.views { ShowWindow(v.hwnd, SW_HIDE); }
            drop(p);
            gfx::commit();
            reset_pick_cursor();
            gfx::trim();
        }
    }

    /// Takes the picker away: with its fade (`animate`), or at once.
    unsafe fn end_pick(&mut self, animate: bool) {
        self.reset_pick_input();
        let Some(p) = &mut self.pick else { return };
        if animate && !p.hidden {
            p.busy = true;
            p.snip.close(now());
            if SetTimer(self.ctl, T_END, 190, None) == 0 { self.drop_pick(); return; }
            self.request();
        } else {
            self.drop_pick();
        }
    }

    fn paint_pick(&mut self, t: u64) {
        let Some(p) = &mut self.pick else { return };
        if p.hidden {
            return;
        }
        let alpha = (255.0 * p.snip.opacity(t)).round() as u8;
        for (vi, v) in p.views.iter_mut().enumerate() {
            let m = p.snip.mons[v.mon];
            let px = p.frozen[vi].as_slice();
            let (snip, mon) = (&p.snip, v.mon);
            let _ = v.gfx.paint(&mut v.surf, m.rect.w(), m.rect.h(), |c| {
                if v.pic.as_ref().is_none_or(|pic| !c.is_current(pic)) {
                    v.pic = c.pixels(px, m.rect.w(), m.rect.h());
                }
                snip.paint(c, mon, v.pic.as_ref(), t);
            });
            let _ = v.surf.present(ui::panel::whwnd(v.hwnd), m.rect.l, m.rect.t, alpha);
        }
        gfx::commit();
        p.snip.dirty = false;
    }

    /// One frame of whatever is on screen.
    pub(super) fn frame(&mut self) {
        let t = now();
        let mut busy = false;
        if let Some(p) = &self.pick
            && (p.snip.dirty || p.snip.busy(t))
        {
            self.paint_pick(t);
        }
        if let Some(p) = &self.pick {
            busy |= p.snip.busy(t) || p.snip.dirty;
        }
        if let Some(c) = &mut self.count {
            let sz = 180.0;
            let px = (sz * c.view.gfx.scale()).round() as i32;
            let (n, since) = (c.left.shown(), c.since);
            let _ = c.view.gfx.paint(&mut c.view.surf, px, px, |cv| model::paint_count(cv, sz, n, since, t));
            if let Some(m) = self.pick.as_ref().map(|p| p.snip.mons[c.view.mon]) {
                let (x, y) = (m.rect.l + (m.rect.w() - px) / 2, m.rect.t + (m.rect.h() - px) / 2);
                let _ = c.view.surf.present(ui::panel::whwnd(c.view.hwnd), x, y, 255);
                gfx::commit();
                if !c.view.shown {
                    c.view.shown = true;
                    // SAFETY: showing our own window without activating it.
                    unsafe { show(c.view.hwnd, false) };
                }
            }
            busy |= t.saturating_sub(c.since) < 450;
        }
        crate::pacing::set(self.ctl as isize, busy);
    }

    pub(super) unsafe fn timer(&mut self, id: usize) {
        let t = now();
        match id {
            T_COUNT => {
                if let Some(c) = &mut self.count {
                    if c.left.tick() {
                        KillTimer(self.ctl, T_COUNT);
                        return self.fire();
                    }
                    self.request();
                }
            }
            T_FLASH => {
                KillTimer(self.ctl, T_FLASH);
                if let Some(p) = &mut self.pick {
                    p.snip.close(t);
                }
                if SetTimer(self.ctl, T_END, 190, None) == 0 { self.drop_pick(); return; }
                self.request();
            }
            T_END | T_SAFE => {
                self.drop_pick();
            }
            T_RAISED => {
                KillTimer(self.ctl, T_RAISED);
                self.raised();
            }
            T_REC => self.rec_tick(t),
            T_RECEND => {
                KillTimer(self.ctl, T_RECEND);
                KillTimer(self.ctl, T_REC);
                self.rec = None;
                gfx::trim();
            }
            _ => {}
        }
        if self.pick.is_none() && self.count.is_none() {
            crate::pacing::set(self.ctl as isize, false); // the control repaints on its own timer, not on the screen's frames
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // the picker's input

    /// The control under a point (the layout of the monitor the point is on).
    fn hit_at(&mut self, pt: (i32, i32)) -> Hit {
        let Some(p) = &mut self.pick else { return Hit::Canvas };
        let mi = model::mon_at(&p.snip.mons, pt);
        let m = p.snip.mons[mi];
        let Some(vi) = p.views.iter().position(|v| v.mon == mi) else { return Hit::Canvas };
        let g = &mut p.views[vi].gfx;
        let lay = p.snip.layout(mi, &mut |s, f| g.measure(s, f));
        lay.hit((pt.0 - m.rect.l) as f32 / m.scale, (pt.1 - m.rect.t) as f32 / m.scale)
    }

    pub(super) unsafe fn on_move(&mut self, pt: (i32, i32)) {
        let hit = self.hit_at(pt);
        let t = now();
        let Some(p) = &mut self.pick else { return };
        if p.locked() {
            return;
        }
        p.snip.point_at(if let Hit::Ctl(c) = hit { Some(c) } else { None }, t);
        p.snip.move_to(pt, t);
        CURSOR.set(cursor_for(&p.snip, pt, hit));
        self.request();
    }

    pub(super) unsafe fn on_press(&mut self, pt: (i32, i32)) {
        let hit = self.hit_at(pt);
        let t = now();
        let Some(p) = &mut self.pick else { return };
        if p.locked() {
            return;
        }
        let double = matches!(hit, Hit::Canvas)
            && t.saturating_sub(p.last_click.0) < 500
            && (pt.0 - p.last_click.1.0).abs() < 5
            && (pt.1 - p.last_click.1.1).abs() < 5
            && p.snip.editable()
            && p.snip.target().is_some_and(|s| s.contains(pt));
        p.last_click = (t, pt);
        let act = if double { Act::Capture { copy_only: false } } else { p.snip.press(pt, hit, t) };
        self.request();
        self.apply(act);
    }

    pub(super) unsafe fn on_release(&mut self) {
        if let Some(p) = self.pick.as_mut().filter(|p| !p.locked()) {
            p.snip.release(now());
            self.request();
        }
    }

    pub(super) unsafe fn on_key(&mut self, vk: u32) {
        let held = |k: u16| GetKeyState(i32::from(k)) < 0;
        let (ctrl, shift, alt, win) = (held(VK_CONTROL), held(VK_SHIFT), held(VK_MENU), held(VK_LWIN) || held(VK_RWIN));
        if let Some(p) = &self.pick {
            if !p.locked() && p.snip.opts.kind == Kind::Shot && copy_matches(p.snip.opts.copy_key, vk, ctrl, shift, alt, win) {
                self.capture(true);
                return;
            }
        }
        if ctrl || alt || win { return; }
        let key = match vk {
            0x1B => Key::Esc,
            0x0D => Key::Enter,
            0x41..=0x5A => Key::Char(vk as u8 as char),
            _ => return,
        };
        let Some(p) = &mut self.pick else { return };
        if p.busy || (p.locked() && key != Key::Esc) {
            return;
        }
        let act = p.snip.key(key, now());
        self.request();
        self.apply(act);
    }

    /// The wheel moves the strip's cards when the pointer is over it.
    pub(super) unsafe fn on_wheel(&mut self, delta: i16) {
        let Some(p) = &mut self.pick else { return };
        if p.locked() || !p.snip.over_strip() {
            return;
        }
        p.snip.scroll_by(-f32::from(delta) / 120.0 * 80.0);
        let pt = cursor_pos();
        self.on_move(pt); // other cards are under the pointer now
        self.request();
    }

    unsafe fn apply(&mut self, act: Act) {
        match act {
            Act::None => {}
            Act::Window(i) => self.pick_window(i),
            Act::Cancel => self.command(Cmd::Cancel),
            Act::Capture { copy_only } => self.capture(copy_only),
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // the strip of windows

    /// A card's icon arrived from the worker (an icon nobody wants any more is destroyed here).
    pub(super) unsafe fn strip_icon(&mut self, hwnd: isize, icon: isize, tint: Option<ui::gfx::Rgba>) {
        match &mut self.pick {
            Some(p) if p.snip.strip.iter().any(|w| w.hwnd == hwnd && w.icon == 0) => {
                p.snip.set_icon(hwnd, icon, tint);
                self.request();
            }
            _ if icon != 0 => destroy_icon(icon as HICON),
            _ => {}
        }
    }

    pub(super) fn strip_thumb(&mut self, hwnd: isize, t: model::Thumb) {
        if let Some(p) = &mut self.pick {
            p.snip.set_thumb(hwnd, t);
            self.request();
        }
    }

    /// A card was picked. A window that is not in sight comes to the front first when it has to be seen to be taken (it is minimized,
    /// or it is a recording, which films the screen); one that is covered or on another monitor is taken as itself.
    unsafe fn pick_window(&mut self, i: usize) {
        let Some(p) = &mut self.pick else { return };
        let Some(w) = p.snip.strip.get(i).cloned() else { return };
        let win = w.hwnd as HWND;
        if IsWindow(win) == 0 {
            return;
        }
        let rec = p.snip.opts.kind == Kind::Rec;
        if w.at == Where::Minimized || (rec && w.at != Where::Visible) {
            // the picker stays up (it is topmost) while the window comes up; taking the focus is not a reason to leave
            p.busy = true;
            p.raising = Some(w);
            if IsIconic(win) != 0 {
                let mut placement: WINDOWPLACEMENT = zeroed();
                placement.length = size_of::<WINDOWPLACEMENT>() as u32;
                let flags = if GetWindowPlacement(win, &mut placement) != 0 { placement.flags } else { 0 };
                ShowWindowAsync(win, crate::restore_cmd(flags));
            }
            super::force_fg(win);
            SetTimer(self.ctl, T_RAISED, 320, None); // the restore animation
        } else {
            self.take_window(w, false);
        }
    }

    /// The raised window is up: it is taken where it stands now.
    unsafe fn raised(&mut self) {
        let Some(p) = &mut self.pick else { return };
        let Some(mut w) = p.raising.take() else { return };
        p.busy = false;
        // a window that is gone, or that would not come up (a program of a higher rank than ours does not obey), is left where it is
        if IsWindow(w.hwnd as HWND) == 0 || IsIconic(w.hwnd as HWND) != 0 {
            return;
        }
        let f = ui::live::frame_of(w.hwnd);
        w.rect = IRect::new(f.0, f.1, f.2, f.3);
        if p.snip.opts.kind == Kind::Rec {
            self.refreeze(); // what the picture of the screen shows is what the recording starts from (and its notification's thumbnail)
        }
        self.take_window(w, true);
    }

    /// What the screen shows now is the picture the picker works on: its windows step aside for the grab.
    unsafe fn refreeze(&mut self) {
        let Some(p) = &mut self.pick else { return };
        for v in &p.views {
            ShowWindow(v.hwnd, SW_HIDE);
        }
        DwmFlush();
        DwmFlush();
        p.frozen = freeze(&p.snip.mons);
        for v in &mut p.views {
            v.pic = None;
            show(v.hwnd, false);
        }
    }

    /// Takes the window of a card as if it had been clicked: its frame is the selection. A window in sight is cut from the frozen
    /// screen; a covered one, one on another monitor and one that was minimized (`raised`) make their own picture (a recording films
    /// the area, so the window was brought up for it).
    unsafe fn take_window(&mut self, w: PickWin, raised: bool) {
        let Some(p) = &mut self.pick else { return };
        let centre = ((w.rect.l + w.rect.r) / 2, (w.rect.t + w.rect.b) / 2);
        let Some(sel) = w.rect.intersect(p.snip.mons[model::mon_at(&p.snip.mons, centre)].rect) else { return };
        p.snip.choose(sel, now());
        let opts = p.snip.opts;
        if opts.kind == Kind::Rec || (w.at == Where::Visible && !raised) {
            return self.capture(false);
        }
        save_opts(&opts);
        p.snip.opts_open = false;
        if opts.wait() > 0 {
            self.begin_count(opts.wait(), Then::Win(sel, w.hwnd));
        } else {
            self.shoot_window(sel, w.hwnd);
        }
    }

    /// Like `shoot`, for a window that makes its own picture (on a thread of its own: the window may be slow).
    unsafe fn shoot_window(&mut self, sel: IRect, hwnd: isize) {
        let Some(p) = &mut self.pick else { return };
        let opts = p.snip.opts;
        thread::spawn(move || unsafe {
            SetThreadDpiAwarenessContext(-4isize as _);
            match print_window(hwnd) {
                Some((px, w, h)) => deliver_now(px, (w, h), opts, false),
                None => {
                    // the window cannot draw itself (a program that draws on the GPU): what the screen shows of it, now
                    let mut s = Surface::new();
                    if sel.w() > 0 && s.grab(sel.l, sel.t, sel.w(), sel.h()) {
                        deliver_now(s.pixels().to_vec(), (sel.w(), sel.h()), opts, false);
                    } else {
                        outcome(Outcome::ShotFailed);
                    }
                }
            }
        });
        p.busy = true;
        p.snip.flash(now());
        self.reset_pick_input();
        self.finish_capture();
        if SetTimer(self.ctl, T_FLASH, 330, None) == 0 { self.drop_pick(); return; }
        self.request();
    }

    // -----------------------------------------------------------------------------------------------------------------
    // taking it

    unsafe fn capture(&mut self, copy_only: bool) {
        let Some(p) = &mut self.pick else { return };
        let Some(sel) = p.snip.target() else { return };
        let opts = p.snip.opts;
        save_opts(&opts);
        p.snip.opts_open = false;
        if opts.kind == Kind::Rec {
            let sel = sel.even();
            return if opts.wait() > 0 { self.begin_count(opts.wait(), Then::Rec(sel)) } else { self.start_rec(sel) };
        }
        if copy_only || opts.wait() == 0 {
            self.shoot(sel, copy_only);
        } else {
            self.begin_count(opts.wait(), Then::Shot(sel, copy_only));
        }
    }

    /// Takes `sel` from the frozen picture and plays the flash.
    unsafe fn shoot(&mut self, sel: IRect, copy_only: bool) {
        let Some(p) = &mut self.pick else { return };
        let mi = model::mon_at(&p.snip.mons, (sel.l, sel.t));
        let mon = p.snip.mons[mi].rect;
        let Some(sel) = sel.intersect(mon) else {
            outcome(Outcome::ShotFailed);
            return self.end_pick(false); // nothing to take: the picker must not stay over the screen
        };
        let (px, w, h) = crop(&p.frozen[mi], mon, sel);
        deliver(px, (w, h), p.snip.opts, copy_only);
        p.busy = true;
        p.snip.flash(now());
        self.reset_pick_input();
        self.finish_capture();
        if SetTimer(self.ctl, T_FLASH, 330, None) == 0 { self.drop_pick(); return; }
        self.request();
    }

    // -----------------------------------------------------------------------------------------------------------------
    // the countdown

    unsafe fn begin_count(&mut self, secs: u8, then: Then) {
        let Some(p) = &mut self.pick else { return };
        let at = match then {
            Then::Shot(r, _) | Then::Rec(r) | Then::Win(r, _) => model::mon_at(&p.snip.mons, (r.l, r.t)),
        };
        let m = p.snip.mons[at];
        let Some(view) = View::new(m, at, "topbar_snip_count", 0, false) else { return };
        if matches!(then, Then::Shot(..) | Then::Win(..)) {
            // a screenshot is taken of the live screen when the count ends: the picker steps aside, so the screen can be arranged
            for v in &p.views {
                ShowWindow(v.hwnd, SW_HIDE);
            }
            p.hidden = true;
        } else {
            // a recording starts from what is on the screen anyway (the picker is kept out of it): it stays, as in the mockup
            p.snip.counting = true;
            p.snip.dirty = true;
        }
        self.count = Some(Count { left: model::Countdown::new(secs), since: now(), then, view });
        COUNTING.store(true, Relaxed);
        SetTimer(self.ctl, T_COUNT, 1000, None);
        self.frame();
    }

    unsafe fn drop_count(&mut self) {
        KillTimer(self.ctl, T_COUNT);
        COUNTING.store(false, Relaxed);
        if self.count.take().is_some() {
            self.drop_pick();
        }
    }

    /// The countdown reached zero.
    unsafe fn fire(&mut self) {
        let Some(c) = self.count.take() else { return };
        COUNTING.store(false, Relaxed);
        let then = c.then;
        ShowWindow(c.view.hwnd, SW_HIDE);
        drop(c);
        DwmFlush();
        DwmFlush(); // the disc is off the screen before anything is taken from it
        match then {
            Then::Rec(sel) => self.start_rec(sel),
            Then::Win(sel, hwnd) => {
                let Some(p) = &mut self.pick else { return };
                p.hidden = false;
                p.busy = false;
                self.shoot_window(sel, hwnd);
                self.frame();
                if let Some(p) = &self.pick {
                    for v in &p.views {
                        show(v.hwnd, false);
                    }
                }
            }
            Then::Shot(sel, copy_only) => {
                let Some(p) = &mut self.pick else { return };
                // what the screen is now, not what it was when the picker opened
                p.frozen = freeze(&p.snip.mons);
                for v in &mut p.views {
                    v.pic = None;
                }
                p.hidden = false;
                p.busy = false;
                self.shoot(sel, copy_only);
                self.frame();
                if let Some(p) = &self.pick {
                    for v in &p.views {
                        show(v.hwnd, false);
                    }
                }
            }
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // the recording

    unsafe fn start_rec(&mut self, area: IRect) {
        if self.rec.is_some() {
            return self.end_pick(false);
        }
        let Some(p) = &mut self.pick else { return };
        let mi = model::mon_at(&p.snip.mons, (area.l, area.t));
        let (m, opts) = (p.snip.mons[mi], p.snip.opts);
        let Some(area) = area.intersect(m.rect).map(IRect::even) else { return self.end_pick(false) };
        let thumb = if opts.rec_notify {
            let (px, w, h) = crop(&p.frozen[mi], m.rect, area);
            let path = temp_png("thumb");
            let bmp = bitmap_of(&px, w, h);
            let ok = !bmp.is_null() && shot::write_png(bmp, &path);
            if !bmp.is_null() {
                DeleteObject(bmp);
            }
            ok.then(|| path.to_string_lossy().into_owned())
        } else { None };
        // Recorder::start waits for the microphone and the first picture: not on the overlay's thread, or a stuck device would freeze
        // the picker (Esc included). It stays up, locked, until the recording is there; Esc throws the start away.
        p.snip.counting = true;
        p.snip.dirty = true;
        let cancelled = std::sync::Arc::new(AtomicBool::new(false));
        self.starting = Some(cancelled.clone());
        let options = rec::RecOptions { area: (area.l, area.t, area.r, area.b), mic: opts.mic, internal: opts.internal, resolution: opts.resolution, bitrate: opts.bitrate, out: rec::default_path(), fps: 30 };
        let out = options.out.clone();
        let spawned = thread::Builder::new().name("rec-start".into()).spawn(move || {
            let recorder = rec::Recorder::start(options);
            send(Cmd::Run(Box::new(move |h| unsafe { h.rec_started(recorder, out, cancelled, (area, m, opts.mic, opts.rec_notify), thumb) })));
        });
        if spawned.is_err() {
            self.starting = None;
            outcome(Outcome::RecFailed("Cannot start the recording thread".into()));
            self.end_pick(false);
        }
        self.request();
    }

    /// The answer of the start thread: the recording is up (or not) and the picker goes.
    unsafe fn rec_started(&mut self, recorder: Result<rec::Recorder, String>, out: PathBuf, cancelled: std::sync::Arc<AtomicBool>, (area, m, mic, notify): (IRect, Mon, bool, bool), thumb: Option<String>) {
        self.starting = None;
        let recorder = match recorder {
            Ok(r) if !cancelled.load(Relaxed) => r,
            Ok(r) => {
                // Esc came first: end it and take its file away, off this thread
                thread::spawn(move || {
                    let _ = r.stop();
                    let _ = std::fs::remove_file(out);
                });
                return self.end_pick(false);
            }
            Err(e) => {
                if !cancelled.load(Relaxed) {
                    outcome(Outcome::RecFailed(e));
                }
                return self.end_pick(false);
            }
        };
        if !self.show_rec(Some(recorder), area, m, (mic, notify), thumb) {
            return self.end_pick(false);
        }
        self.end_pick(true);
    }

    /// The frame and the control of a recording that has begun (`recorder` is `None` only in the smoke test).
    pub(super) unsafe fn show_rec(&mut self, recorder: Option<rec::Recorder>, area: IRect, m: Mon, (mic, notify): (bool, bool), thumb: Option<String>) -> bool {
        let mi = 0;
        let (Some(frame), Some(pill)) = (View::new(m, mi, "topbar_snip_frame", 0, false), View::new(m, mi, "topbar_snip_pill", WS_EX_NOACTIVATE, true)) else {
            if let Some(r) = recorder {
                let _ = r.stop();
            }
            return false;
        };
        let t = now();
        // SAFETY: a plain clock read.
        REC_SINCE.store(windows_sys::Win32::System::SystemInformation::GetTickCount64().max(1), Relaxed);
        self.rec = Some(Rec { recorder, area, mon: m, last: String::new(), frame, pill, mic, thumb, notify, since: t, leaving: None, level: [0.0; 4], hot: false, down: false, ticks: 0 });
        SetTimer(self.ctl, T_REC, 33, None);
        self.rec_tick(t);
        PostMessageW(BAR.load(Relaxed) as HWND, SNIP, 4, 0);
        true
    }

    unsafe fn stop_rec(&mut self) {
        let Some(r) = &mut self.rec else { return };
        if r.leaving.is_some() {
            return;
        }
        r.leaving = Some(now());
        REC_SINCE.store(0, Relaxed);
        PostMessageW(BAR.load(Relaxed) as HWND, SNIP, 4, 0);
        if let Some(recorder) = r.recorder.take() {
            let (thumb, notify) = (r.thumb.clone(), r.notify);
            thread::spawn(move || match recorder.stop_with_stats() {
                Ok((path, stats)) => {
                    let bytes = std::fs::metadata(&path).map_or(0, |m| m.len());
                    outcome(Outcome::Rec { path: path.to_string_lossy().into_owned(), secs: stats.duration.as_secs().max(1), bytes, thumb, notify });
                }
                Err(e) => outcome(Outcome::RecFailed(e)),
            });
        }
        SetTimer(self.ctl, T_RECEND, 190, None);
    }

    /// Paints the frame and the control (the clock of the recording, the meter) and puts them where they belong.
    fn rec_tick(&mut self, t: u64) {
        let Some(r) = &mut self.rec else { return };
        let (m, k) = (r.mon, r.mon.scale);
        let text = rec_time().unwrap_or_else(|| r.last.clone());
        r.last.clone_from(&text);
        let level = r.recorder.as_ref().map_or(0.0, rec::Recorder::mic_level);
        // the bars rise at once and fall by degrees
        let target = model::meter_bars(level, (t % 100_000) as f32 / 1000.0);
        for (l, to) in r.level.iter_mut().zip(target) {
            *l = if to > *l { to } else { *l * 0.8 };
        }
        let view = RecView {
            time: text,
            meter: r.mic.then_some(r.level),
            hot: f32::from(r.hot),
            down: r.down,
            since: r.since,
            leaving: r.leaving,
            window: false,
            full: r.area == m.rect,
        };
        // the frame: the recorded area and a margin, kept to the monitor
        let margin = (8.0 * k).round() as i32;
        let fr = IRect::new(r.area.l - margin, r.area.t - margin, r.area.r + margin, r.area.b + margin).intersect(m.rect).unwrap_or(m.rect);
        let area_dip = r.area.dip(fr, k);
        let _ = r.frame.gfx.paint(&mut r.frame.surf, fr.w(), fr.h(), |c| model::paint_rec_frame(c, area_dip, &view, t));
        let _ = r.frame.surf.present(ui::panel::whwnd(r.frame.hwnd), fr.l, fr.t, 255);
        // the control: a box with room for its shadow, cut to the control itself so the rest does not catch the mouse
        let g = &mut r.pill.gfx;
        let width = model::pill_width(&mut |s, f| g.measure(s, f), r.mic, &view.time);
        let (wd, ht) = (((width + 2.0 * PAD) * k).round() as i32, ((44.0 + 2.0 * PAD) * k).round() as i32);
        let top = model::pill_top(r.area.dip(m.rect, k), m.rect.h() as f32 / k, r.area == m.rect);
        let (x, y) = (m.rect.l + ((m.rect.w() - (width * k).round() as i32) / 2) - (PAD * k).round() as i32, m.rect.t + (top * k).round() as i32 - (PAD * k).round() as i32);
        let _ = r.pill.gfx.paint(&mut r.pill.surf, wd, ht, |c| model::paint_pill(c, (PAD, PAD), &view, t));
        let _ = r.pill.surf.present(ui::panel::whwnd(r.pill.hwnd), x, y, 255);
        let (px, py) = ((PAD * k).round() as i32, (PAD * k).round() as i32);
        gfx::shape(ui::panel::whwnd(r.pill.hwnd), Some(&[gfx::Rgn { x: px, y: py, w: (width * k).round() as i32, h: (44.0 * k).round() as i32, r: (22.0 * k).round() as i32 }]));
        gfx::commit();
        for v in [&mut r.frame, &mut r.pill] {
            if !v.shown {
                v.shown = true;
                // SAFETY: showing our own windows without activating them.
                unsafe { show(v.hwnd, false) };
            }
        }
        r.ticks += 1;
        if r.ticks % 2 == 0 && r.leaving.is_none() {
            // SAFETY: a message to the bar's window (its time and its pulsing dot repaint)
            unsafe { PostMessageW(BAR.load(Relaxed) as HWND, SNIP, 4, 0) };
        }
    }

    /// The pointer over the recording control (client coordinates of its window, device pixels).
    pub(super) unsafe fn pill_pointer(&mut self, x: i32, y: i32, down: Option<bool>) -> bool {
        let Some(r) = &mut self.rec else { return false };
        let m = r.mon;
        let g = &mut r.pill.gfx;
        let s = model::stop_rect(&mut |t, f| g.measure(t, f), r.mic, &r.last);
        let (dx, dy) = (x as f32 / m.scale - PAD, y as f32 / m.scale - PAD);
        let over = s.contains(dx, dy);
        let was = r.hot;
        r.hot = over;
        let mut stop = false;
        match down {
            Some(true) => r.down = over,
            Some(false) => {
                stop = r.down && over;
                r.down = false;
            }
            None => {}
        }
        if was != r.hot || down.is_some() {
            let t = now();
            self.rec_tick(t);
        }
        stop
    }
}

fn can_open(kind: Kind, starting: bool, counting: bool, picking: bool, recording: bool) -> bool {
    !(starting || counting || picking || (recording && kind == Kind::Rec))
}
fn copy_matches(key: u8, vk: u32, ctrl: bool, shift: bool, alt: bool, win: bool) -> bool {
    vk == 0x43 && !win && match key {
        1 => ctrl && shift && !alt,
        2 => alt && !ctrl && !shift,
        _ => ctrl && !shift && !alt,
    }
}
#[cfg(test)]
mod capture_policy_tests {
    use super::*;
    #[test]
    fn only_screenshot_may_open_during_recording_and_no_second_picker() {
        for kind in [Kind::Shot, Kind::Rec] {
            assert!(can_open(kind, false, false, false, false));
            assert!(!can_open(kind, false, false, true, false));
            assert!(!can_open(kind, false, true, false, false));
            assert!(!can_open(kind, true, false, false, false));
        }
        assert!(can_open(Kind::Shot, false, false, false, true));
        assert!(!can_open(Kind::Rec, false, false, false, true));
    }
    #[test]
    fn configurable_copy_shortcuts_are_exact() {
        assert!(copy_matches(0, 0x43, true, false, false, false));
        assert!(copy_matches(1, 0x43, true, true, false, false));
        assert!(copy_matches(2, 0x43, false, false, true, false));
        assert!(!copy_matches(0, 0x43, true, true, false, false));
        assert!(!copy_matches(0, 0x43, true, false, false, true));
    }
}
