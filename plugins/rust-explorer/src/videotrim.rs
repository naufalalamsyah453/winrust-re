//! The video wallpaper's trimmer (`--wallpaper-video`): a picture of the video, a timeline with a start and an end handle, play and
//! pause for a preview, and Save, which writes the part that loops to the setting file. Any decoding problem is shown in the window
//! (and in `video-wallpaper.log`) instead of a wallpaper that silently does nothing.
use crate::desktop::video::{Frame as Pic, Preview};
use winrust_common::videowall;
use winrust_ui::{
    anim::now_ms,
    core::App,
    frame::{Button, Cx, Frame, Id, Mods},
    gfx::{Align, Canvas, Font, Picture, Rect},
    widgets::{button::{button, Kind}, look},
    window::{quit, run as run_window, Options},
};

const HEAD: f32 = 46.0;
const PLAY: Id = 10;
const SAVE: Id = 11;
const CLOSE: Id = 12;
const WHOLE: Id = 13;
const TRACK: Id = 20;
const H_START: Id = 21;
const H_END: Id = 22;
/// The shortest part that can be kept, in milliseconds.
const MIN_LEN: u64 = 500;
const PAD: f32 = 28.0;

/// `m:ss.t` for a time in milliseconds.
pub fn clock(ms: u64) -> String {
    format!("{}:{:02}.{}", ms / 60_000, ms / 1000 % 60, ms / 100 % 10)
}

/// The time under pixel `x` of a track that starts at `x0` and is `w` wide, for a video of `dur` milliseconds.
pub fn time_at(x: f32, x0: f32, w: f32, dur: u64) -> u64 {
    if w <= 0.0 { return 0 }
    ((x - x0) / w).clamp(0.0, 1.0).mul_add(dur as f32, 0.0) as u64
}

/// The two handles kept apart by `MIN_LEN` and inside the video; `moved` is the one the user moved.
pub fn keep_apart(start: u64, end: u64, dur: u64, start_moved: bool) -> (u64, u64) {
    let min = MIN_LEN.min(dur);
    if start_moved {
        let s = start.min(end.saturating_sub(min));
        (s, end.min(dur))
    } else {
        let e = end.max(start + min).min(dur);
        (start.min(e.saturating_sub(min)), e)
    }
}

struct Trim {
    video: Result<Preview, String>,
    name: String,
    dur: u64,
    start: u64,
    end: u64,
    /// Where the picture on screen is, in milliseconds.
    pos: u64,
    playing: bool,
    /// While playing: the clock's origin (`now_ms`) and the video time it stood for.
    clock: (u64, u64),
    frame: Option<Pic>,
    pic: Option<Picture>,
    /// A seek the user asked for, done at the next wake (a drag asks many times).
    seek: Option<u64>,
    drag: Option<Id>,
    /// The track's place, from the last draw.
    track: Rect,
}

impl Trim {
    fn new() -> Self {
        let s = videowall::read();
        let name = s.path.as_ref().and_then(|p| p.file_name()).map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let video = match &s.path {
            Some(p) if p.is_file() => Preview::open(p),
            Some(_) => Err("The file is gone.".to_string()),
            None => Err("No video chosen yet.".to_string()),
        };
        if let (Err(e), Some(p)) = (&video, &s.path) { videowall::log(&format!("{}: trimmer: {e}", p.display())); }
        let dur = video.as_ref().map_or(0, |v| v.duration_ms);
        let end = if s.end_ms == 0 || s.end_ms > dur { dur } else { s.end_ms };
        let start = if s.start_ms >= end { 0 } else { s.start_ms };
        let mut t = Self { video, name, dur, start, end, pos: start, playing: false, clock: (0, 0), frame: None, pic: None, seek: None, drag: None, track: Rect::new(0.0, 0.0, 1.0, 1.0) };
        t.show(start);
        t
    }

    /// The picture at `ms`.
    fn show(&mut self, ms: u64) {
        let Ok(v) = self.video.as_mut() else { return };
        if let Some((at, f)) = v.at(ms) {
            self.pos = at;
            self.frame = Some(f);
            self.pic = None;
        }
    }

    fn toggle_play(&mut self, cx: &mut Cx) {
        if self.video.is_err() { return }
        self.playing = !self.playing;
        if self.playing {
            if self.pos < self.start || self.pos >= self.end { self.show(self.start); }
            self.clock = (now_ms(), self.pos);
            cx.wake_in(15);
        }
        cx.invalidate();
    }

    fn save(&mut self, cx: &mut Cx) {
        let mut s = videowall::read();
        s.start_ms = self.start;
        s.end_ms = if self.end >= self.dur { 0 } else { self.end };
        s.on = true;
        if videowall::write(&s) {
            videowall::notify();
            cx.close_window();
        } else {
            cx.toast("Could not save the setting.", None);
        }
    }

    fn handle_x(&self, ms: u64) -> f32 {
        self.track.x + self.track.w * (ms as f32 / self.dur.max(1) as f32)
    }

    fn moved(&mut self, id: Id, x: f32, cx: &mut Cx) {
        if self.dur == 0 { return }
        let t = time_at(x, self.track.x, self.track.w, self.dur);
        match id {
            H_START => { (self.start, self.end) = keep_apart(t, self.end, self.dur, true); self.seek = Some(self.start); }
            H_END => { (self.start, self.end) = keep_apart(self.start, t, self.dur, false); self.seek = Some(self.end.saturating_sub(200).max(self.start)); }
            _ => self.seek = Some(t),
        }
        self.playing = false;
        cx.wake_in(10);
        cx.invalidate();
    }

    fn paint(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, w: f32, h: f32) {
        // the picture
        let area = Rect::new(PAD, HEAD + 14.0, w - 2.0 * PAD, (h - HEAD - 200.0).max(80.0));
        c.fill(area, 10.0, look::T1.alpha(0.06));
        if self.pic.is_none() {
            if let Some(fr) = &self.frame {
                let px: Vec<u32> = fr.bgra.chunks_exact(4).map(|p| u32::from_le_bytes([p[0], p[1], p[2], 0xFF])).collect();
                self.pic = c.pixels(&px, fr.w as i32, fr.h as i32);
            }
        }
        match (&self.pic, &self.video) {
            (Some(p), _) => c.picture_cover(p, area, 10.0, 1.0),
            (None, Err(e)) => {
                c.text_fit("This video cannot be shown", Rect::new(area.x + 16.0, area.y + area.h / 2.0 - 30.0, area.w - 32.0, 26.0), Font::new(16.0, 600), look::T1, Align::Center);
                c.text_fit(e, Rect::new(area.x + 16.0, area.y + area.h / 2.0, area.w - 32.0, 40.0), Font::new(12.0, 400), look::T2, Align::Center);
            }
            (None, Ok(_)) => c.text_fit("No picture at this point", area, look::BODY, look::T2, Align::Center),
        }
        c.text_fit(&self.name, Rect::new(PAD, HEAD + 14.0 + area.h + 6.0, w - 2.0 * PAD, 20.0), Font::new(12.0, 400), look::T2, Align::Start);

        // the timeline
        let y = h - 112.0;
        self.track = Rect::new(PAD + 8.0, y, w - 2.0 * PAD - 16.0, 8.0);
        let tr = self.track;
        let hit = Rect::new(tr.x - 8.0, tr.y - 14.0, tr.w + 16.0, 36.0);
        f.focusable(TRACK, hit);
        c.fill(tr, 4.0, look::T1.alpha(0.16));
        if self.dur > 0 {
            let (xs, xe, xp) = (self.handle_x(self.start), self.handle_x(self.end), self.handle_x(self.pos));
            c.fill(Rect::new(xs, tr.y, (xe - xs).max(1.0), tr.h), 4.0, look::accent());
            c.fill(Rect::new(xp - 1.0, tr.y - 6.0, 2.0, tr.h + 12.0), 1.0, look::T1);
            for (id, x) in [(H_START, xs), (H_END, xe)] {
                let r = Rect::new(x - 7.0, tr.y - 9.0, 14.0, 26.0);
                let hot = f.focusable(id, r);
                f.hand();
                c.fill(r, 5.0, look::accent());
                c.ring(r, 5.0, 1.0 + hot.hover, look::T1.alpha(0.7));
            }
        }
        let tl = Font::new(12.0, 400);
        c.text_fit(&format!("Start {}", clock(self.start)), Rect::new(PAD, y + 24.0, 140.0, 18.0), tl, look::T1, Align::Start);
        c.text_fit(&format!("{} / {}", clock(self.pos), clock(self.dur)), Rect::new(w / 2.0 - 80.0, y + 24.0, 160.0, 18.0), tl, look::T2, Align::Center);
        c.text_fit(&format!("End {}", clock(self.end)), Rect::new(w - PAD - 140.0, y + 24.0, 140.0, 18.0), tl, look::T1, Align::End);
        c.text_fit(&format!("Loop: {}", clock(self.end.saturating_sub(self.start))), Rect::new(PAD, y + 44.0, 200.0, 18.0), tl, look::T2, Align::Start);

        // the buttons
        let by = h - 50.0;
        button(c, f, PLAY, Rect::new(PAD, by, 96.0, 32.0), if self.playing { "Pause" } else { "Preview" }, Kind::Quiet);
        button(c, f, WHOLE, Rect::new(PAD + 104.0, by, 110.0, 32.0), "Whole video", Kind::Quiet);
        button(c, f, CLOSE, Rect::new(w - PAD - 190.0, by, 90.0, 32.0), "Cancel", Kind::Quiet);
        button(c, f, SAVE, Rect::new(w - PAD - 92.0, by, 92.0, 32.0), "Save", Kind::Accent);
    }
}

impl App for Trim {
    fn title(&self) -> String { "Video wallpaper — trim and preview".into() }
    fn min_size(&self) -> (f32, f32) { (520.0, 480.0) }
    fn popup(&self) -> bool { true }
    fn caption_height(&self) -> f32 { 0.0 }
    fn draw(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
        let (w, h) = f.size;
        c.fill(Rect::new(0.0, 0.0, w, h), 0.0, look::WELL);
        c.fill(Rect::new(0.0, 0.0, w, HEAD), 0.0, look::MENU_SOLID);
        c.text_fit(&self.title(), Rect::new(20.0, 0.0, w - 40.0, HEAD), Font::new(13.0, 600), look::T1, Align::Start);
        self.paint(c, f, w, h);
    }
    fn click(&mut self, id: Id, b: Button, _x: f32, _y: f32, cx: &mut Cx) {
        if b != Button::Left { return }
        match id {
            PLAY => self.toggle_play(cx),
            SAVE => self.save(cx),
            CLOSE => cx.close_window(),
            WHOLE => { self.start = 0; self.end = self.dur; self.seek = Some(0); cx.wake_in(10); }
            _ => {}
        }
        cx.invalidate();
    }
    fn down(&mut self, id: Id, b: Button, x: f32, _y: f32, cx: &mut Cx) {
        if b == Button::Left && matches!(id, TRACK | H_START | H_END) {
            self.drag = Some(id);
            self.moved(id, x, cx);
        }
    }
    fn drag(&mut self, _id: Id, x: f32, _y: f32, cx: &mut Cx) {
        if let Some(id) = self.drag { self.moved(id, x, cx); }
    }
    fn release(&mut self, _id: Id, cx: &mut Cx) {
        if self.drag.take().is_some() { cx.wake_in(10); }
    }
    fn wake(&mut self, cx: &mut Cx) {
        if let Some(ms) = self.seek.take() {
            self.show(ms);
            cx.invalidate();
        }
        if self.playing && self.drag.is_none() {
            let want = self.clock.1 + (now_ms() - self.clock.0);
            if want >= self.end {
                self.show(self.start);
                self.clock = (now_ms(), self.pos);
            } else {
                // read until the picture is not behind the clock (a slow disk or a big video skips pictures, it does not slow down)
                for _ in 0..6 {
                    let Ok(v) = self.video.as_mut() else { break };
                    match v.next() {
                        Some((at, f)) => {
                            self.pos = at;
                            self.frame = Some(f);
                            self.pic = None;
                            if at >= want { break }
                        }
                        None => { self.show(self.start); self.clock = (now_ms(), self.pos); break }
                    }
                }
            }
            cx.invalidate();
            cx.wake_in(15);
        }
    }
    fn key(&mut self, vk: u32, _mods: Mods, cx: &mut Cx) -> bool {
        match vk {
            0x1b => { cx.close_window(); true }
            0x20 => { self.toggle_play(cx); true }
            0x0d => { self.save(cx); true }
            _ => false,
        }
    }
}

pub fn run() {
    let code = run_window(Box::new(Trim::new()), Options { class: "WinRustVideoTrim", size: (680.0, 560.0), icon: 1, place_file: None });
    quit(code as u32);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_m_ss_t() {
        assert_eq!(clock(0), "0:00.0");
        assert_eq!(clock(83_400), "1:23.4");
        assert_eq!(clock(600_000), "10:00.0");
    }

    #[test]
    fn a_pixel_is_a_time_inside_the_video() {
        assert_eq!(time_at(100.0, 100.0, 200.0, 10_000), 0);
        assert_eq!(time_at(200.0, 100.0, 200.0, 10_000), 5_000);
        assert_eq!(time_at(5000.0, 100.0, 200.0, 10_000), 10_000, "past the end stays on the end");
        assert_eq!(time_at(-9.0, 100.0, 200.0, 10_000), 0);
        assert_eq!(time_at(150.0, 100.0, 0.0, 10_000), 0, "no width, no division by zero");
    }

    #[test]
    fn the_handles_never_cross_and_stay_in_the_video() {
        assert_eq!(keep_apart(9_900, 10_000, 10_000, true), (9_500, 10_000));
        assert_eq!(keep_apart(0, 100, 10_000, false), (0, 500));
        assert_eq!(keep_apart(2_000, 20_000, 10_000, false), (2_000, 10_000));
        assert_eq!(keep_apart(1_000, 8_000, 10_000, true), (1_000, 8_000));
        let (s, e) = keep_apart(0, 0, 200, false);
        assert!(s <= e && e <= 200, "a video shorter than the minimum still gives a valid range");
    }
}
