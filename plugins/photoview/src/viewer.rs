//! The photo viewer's window: the state of what is open, and how the mockup (PhotoViewer.html) draws it. It is an [`App`] of
//! `winrust-ui`: it never sees a window, so `--render`, `--bench` and the tests run it with none.
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicIsize, Ordering},
    },
    time::SystemTime,
};

use winrust_ui::{
    anim::{self, CubicBezier, EASE, LINEAR, SPRING},
    core::App,
    frame::{Button, Cursor, Cx, Frame, Id, Mods},
    gfx::{Align, Canvas, Font, Picture, Rect, Rgba, Sample, Xf},
    widgets::{
        button::{self, Kind},
        caption::{Caption, caption},
        look as ui_look,
        overlay::MenuItem,
        picker::{Choice as PickChoice,Mode as PickMode,Picker},
    },
};

mod demo;
pub use demo::{STATES, demo};
mod draw;

use crate::{
    decode::{self},
    decoder::{Decoded, Decoder, Meta},
    folder::{Folder, Hidden, is_pic},
    look, shell,
    view::{Geo, Zoom, strip_layout, zoom_label},
};

// ids of the window's items (0 and up); `1` is what the host's self-test and benchmark open as the menu
pub const ID_MORE: Id = 1;
pub const ID_INFO: Id = 2;
pub const ID_DELETE: Id = 3;
pub const ID_ROTATE: Id = 4;
const ID_ZOOM_OUT: Id = 5;
const ID_ZOOM: Id = 6;
const ID_ZOOM_IN: Id = 7;
const ID_STAGE: Id = 10;
const ID_PREV: Id = 11;
const ID_NEXT: Id = 12;
const ID_BROWSE: Id = 13;
const ID_BROWSE_FOLDER: Id = 17;
const ID_ERR_SHOW: Id = 14;
const ID_ERR_NEXT: Id = 15;
const ID_PANEL: Id = 16;
const ID_WALL: Id = 20;
const ID_SHOW: Id = 21;
const ID_SWATCH: Id = 30;
const ID_THUMB: Id = 1000;

// `Cx::menu`, `Cx::toast`: what comes back as `App::command`
const TAG_MENU: u32 = 1;
const TAG_UNDO: u32 = 2;

// what a worker thread posts (`WM_APP + n`)
const MSG_READY: u32 = 0x8000 + 1;
const MSG_COPIED: u32 = 0x8000 + 2;
const MSG_RECYCLE: u32 = 0x8000 + 3;

// the keys of the tweens (an item's own use its id)
const K_ZOOM: i32 = 9001;
const K_OX: i32 = 9002;
const K_OY: i32 = 9003;
const K_ROT: i32 = 9004;
const K_SLIDE: i32 = 9005; // and the next
const K_HUD: i32 = 9007; // and the next
const K_CARD: i32 = 9009;
const K_DROP: i32 = 9010;
const K_SCROLL: i32 = 9011;

const CAPTION: f32 = 48.0;
const INFO_W: f32 = 288.0;
const STRIP_H: f32 = 76.0;
/// The toast stays 4.2 s; a picture that was deleted goes to the Recycle Bin a moment after it has gone.
const TOAST_MS: u64 = 4200;
const HUD_MS: u64 = 1100;
const NEAR: usize = 1;

/// The picture put on the GPU, and what the window keeps of how it was made.
struct Gpu {
    pic: Picture,
    /// The small blurred copy behind the picture (its ambient light).
    ambient: Option<Picture>,
    /// Pixels (the picture's own, or less when it was cut down to what the GPU takes).
    w: u32,
    h: u32,
    meta: Meta,
    palette: [u32; 5],
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Dir {
    Right,
    Left,
    Fade,
}

/// The mockup's `slide` animation: a picture arriving.
struct Slide {
    dir: Dir,
    shot: u32,
    fresh: bool,
}

struct Hud {
    text: String,
    shot: u32,
    fresh: bool,
    until: u64,
}

struct Pending {
    hidden: Hidden,
    /// When the toast is gone and the picture goes to the Recycle Bin.
    due: u64,
}

struct Drag {
    from: (f32, f32),
    zoom: Zoom,
}

/// What the picture on the stage is, or why there is none.
enum Cur {
    /// No file is open.
    None,
    /// The file is being decoded.
    Loading,
    Ready,
    Failed,
}

type Bin = Arc<dyn Fn(&Hidden) -> Result<(), String> + Send + Sync>;

pub struct Viewer {
    /// Side effects on the user's machine (the Recycle Bin, the clipboard, the wallpaper, Explorer) happen only when this is set; a
    /// render, a benchmark and a test run with it off.
    live: bool,
    hwnd: Arc<AtomicIsize>,
    posted: Arc<AtomicBool>,
    dec: Decoder,
    folder: Option<Folder>,
    picker: Option<Picker>,
    where_: String,
    /// Pictures finished off the screen thread, waiting for the next frame to put them on the GPU.
    inbox: Vec<(PathBuf, Decoded)>,
    gpu: HashMap<PathBuf, Gpu>,
    thumbs: HashMap<PathBuf, (Arc<crate::decoder::Thumb>, Picture)>,
    /// The picture on the stage; the new one's file may still be decoding while the old one stays.
    shown: Option<PathBuf>,
    /// Quarter turns the user gave each picture, in degrees (they add up: turning on goes on round, never back).
    rot: HashMap<PathBuf, i32>,
    zm: Option<Zoom>,
    info: bool,
    strip: bool,
    drop_on: bool,
    hud: Option<Hud>,
    hud_shots: u32,
    slide: Option<Slide>,
    slide_shots: u32,
    arrive: Dir,
    pending: Option<Pending>,
    bin: Bin,
    commits: Vec<std::thread::JoinHandle<()>>,
    failed: Arc<Mutex<Vec<(Hidden, String)>>>,
    drag: Option<Drag>,
    click_at: (f32, f32),
    info_scroll: f32,
    info_max: f32,
    win: (f32, f32),
    scale: f32,
    last_stage: (f32, f32),
    /// The next frame puts the picture where it belongs at once (a window resized, a picture that has just come, a drag).
    snap: bool,
    card_fresh: bool,
    card_for: Option<PathBuf>,
    drop_fresh: bool,
    wants: bool,
    /// What `--render` clicks first (the state of the design needs a menu or a toast open).
    demo_clicks: Vec<Id>,
    title_sent: String,
}

fn hex(c: u32) -> String {
    format!("#{:06x}", c & 0xff_ffff)
}

fn color(c: u32) -> Rgba {
    Rgba::new(((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0, 1.0)
}

fn fmt_size(b: u64) -> String {
    if b >= 1_048_576 { format!("{:.1} MB", b as f64 / 1_048_576.0) } else { format!("{} KB", (b as f64 / 1024.0).round() as u64) }
}

/// `Today, 07:58`, or `Nov 12, 2026, 23:41`: the mockup's way to write when a file was changed.
fn fmt_modified(t: SystemTime) -> String {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let local = |t: SystemTime| -> Option<SYSTEMTIME> {
        let ticks = t.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_nanos() / 100 + 116_444_736_000_000_000;
        let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
        // SAFETY: plain conversions into locals.
        unsafe {
            let (mut utc, mut loc): (SYSTEMTIME, SYSTEMTIME) = (std::mem::zeroed(), std::mem::zeroed());
            (FileTimeToSystemTime(&ft, &mut utc) != 0 && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut loc) != 0).then_some(loc)
        }
    };
    let Some(m) = local(t) else { return "—".into() };
    let now = local(SystemTime::now());
    if now.is_some_and(|n| (n.wYear, n.wMonth, n.wDay) == (m.wYear, m.wMonth, m.wDay)) {
        return format!("Today, {:02}:{:02}", m.wHour, m.wMinute);
    }
    let month = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][(m.wMonth as usize).clamp(1, 12) - 1];
    format!("{month} {}, {}, {:02}:{:02}", m.wDay, m.wYear, m.wHour, m.wMinute)
}

fn kind_of(name: &str) -> String {
    let ext = name.rsplit('.').next().unwrap_or("").to_uppercase();
    match ext.as_str() {
        "JPG" | "JPEG" | "JFIF" => "JPEG image".into(),
        "PNG" => "PNG image".into(),
        "HEIC" => "HEIC image".into(),
        "WEBP" => "WebP image".into(),
        "GIF" => "GIF image".into(),
        _ => format!("{ext} file"),
    }
}

/// Why a picture cannot be shown, in the mockup's words.
fn error_text(name: &str) -> &'static str {
    match name.rsplit('.').next().map(str::to_ascii_lowercase).as_deref() {
        Some("heic" | "heif") => "HEIC pictures need the HEIF Image Extension from Microsoft Store. You can also convert it to JPEG on your phone.",
        Some("avif") => "AVIF pictures need the AV1 Video Extension from Microsoft Store.",
        _ => "This file is damaged or in a format the viewer doesn’t support.",
    }
}

/// An animation that is started at will: 0 to 1 over `dur`. The tween is put back to 0 first when `fresh`.
fn play(f: &mut Frame<'_>, key: i32, fresh: bool, dur: u32, ease: CubicBezier) -> f32 {
    if fresh {
        f.tween(key, 0, 0.0, 0, LINEAR);
    }
    f.tween(key, 0, 1.0, dur, ease)
}

impl Viewer {
    /// The viewer on `path` (a picture or a folder); no picture open when there is none. Decoding starts at once.
    pub fn open(path: Option<&Path>, live: bool) -> Self {
        let hwnd = Arc::new(AtomicIsize::new(0));
        let posted = Arc::new(AtomicBool::new(false));
        let dec = {
            let (hwnd, posted) = (hwnd.clone(), posted.clone());
            Decoder::new(move || {
                let h = hwnd.load(Ordering::Relaxed);
                // one message at a time: the window picks up everything that is ready when it answers
                if h != 0 && !posted.swap(true, Ordering::AcqRel) {
                    winrust_ui::window::post(h, MSG_READY, 0, 0);
                }
            })
        };
        let bin: Bin = if live { Arc::new(Folder::commit) } else { Arc::new(|_| Ok(())) };
        let mut v = Self {
            live,
            hwnd,
            posted,
            dec,
            folder: None,
            picker: None,
            where_: String::new(),
            inbox: Vec::new(),
            gpu: HashMap::new(),
            thumbs: HashMap::new(),
            shown: None,
            rot: HashMap::new(),
            zm: None,
            info: true,
            strip: true,
            drop_on: false,
            hud: None,
            hud_shots: 0,
            slide: None,
            slide_shots: 0,
            arrive: Dir::Fade,
            pending: None,
            bin,
            commits: Vec::new(),
            failed: Arc::new(Mutex::new(Vec::new())),
            drag: None,
            click_at: (0.0, 0.0),
            info_scroll: 0.0,
            info_max: 0.0,
            win: (1160.0, 740.0),
            scale: 1.0,
            last_stage: (0.0, 0.0),
            snap: true,
            card_fresh: true,
            card_for: None,
            drop_fresh: true,
            wants: true,
            demo_clicks: Vec::new(),
            title_sent: String::new(),
        };
        if let Some(p) = path {
            v.set_folder(Folder::open(p));
        }
        v
    }

    fn set_folder(&mut self, f: Option<Folder>) {
        self.where_ = f.as_ref().and_then(|f| f.current()).and_then(|e| e.path.parent()).map(|p| p.display().to_string()).unwrap_or_default();
        self.folder = f;
        self.wants = true;
        self.want();
    }

    // -----------------------------------------------------------------------------------------------------------------
    // what is open

    fn n(&self) -> usize {
        self.folder.as_ref().map_or(0, Folder::len)
    }

    fn index(&self) -> usize {
        self.folder.as_ref().map_or(0, Folder::index)
    }

    fn current(&self) -> Option<&crate::folder::Entry> {
        self.folder.as_ref().and_then(|f| f.current())
    }

    fn cur_state(&self) -> Cur {
        let Some(e) = self.current() else { return Cur::None };
        if self.gpu.contains_key(&e.path) {
            return Cur::Ready;
        }
        if self.dec.error(&e.path).is_some() { Cur::Failed } else { Cur::Loading }
    }

    /// The picture that is drawn: the current one when it is on the GPU, else the one drawn before (until the new one is there).
    fn shown_gpu(&self) -> Option<(&Path, &Gpu)> {
        let p = self.shown.as_deref()?;
        self.gpu.get(p).map(|g| (p, g))
    }

    fn rot_of(&self, p: &Path) -> i32 {
        self.rot.get(p).copied().unwrap_or(0)
    }

    /// The upright picture's size in DIPs at 100 % for the scale the window is drawn at.
    fn geo(&self) -> Option<Geo> {
        let (p, g) = self.shown_gpu()?;
        let (w, h) = (g.w as f32 / self.scale, g.h as f32 / self.scale);
        let pic = if self.rot_of(p).rem_euclid(180) == 90 { (h, w) } else { (w, h) };
        Some(Geo { stage: self.stage_size(), pic })
    }

    fn info_shown(&self) -> bool {
        self.info && self.n() > 0
    }

    fn strip_shown(&self) -> bool {
        self.strip && self.n() > 1
    }

    fn stage_size(&self) -> (f32, f32) {
        let (w, h) = self.win;
        (w - if self.info_shown() { INFO_W } else { 0.0 }, h - CAPTION - if self.strip_shown() { STRIP_H } else { 0.0 })
    }

    fn stage_rect(&self) -> Rect {
        let (w, h) = self.stage_size();
        Rect::new(0.0, CAPTION, w, h)
    }

    /// Tells the decoder what is wanted: the shown picture, those next to it, the thumbnails round it.
    fn want(&mut self) {
        let Some(f) = self.folder.as_ref() else { return };
        let Some(cur) = f.current() else { return };
        let (i, es) = (f.index(), f.entries());
        let near: Vec<PathBuf> = (1..=NEAR).flat_map(|d| [i.checked_sub(d), Some(i + d)]).flatten().filter_map(|j| es.get(j)).map(|e| e.path.clone()).collect();
        let half = (self.stage_size().0 / 2.0 / 40.0).ceil() as usize + 2;
        let (lo, hi) = (i.saturating_sub(half), (i + half + 1).min(es.len()));
        let mut strip: Vec<usize> = (lo..hi).collect();
        strip.sort_by_key(|j| j.abs_diff(i));
        let strip: Vec<PathBuf> = if self.strip_shown() { strip.into_iter().map(|j| es[j].path.clone()).collect() } else { Vec::new() };
        self.dec.want(&cur.path, &near, &strip);
        // the GPU keeps what is wanted and what is on the stage
        let keep: Vec<PathBuf> = std::iter::once(cur.path.clone()).chain(near).chain(self.shown.clone()).collect();
        self.gpu.retain(|p, _| keep.contains(p));
        self.thumbs.retain(|p, _| strip.contains(p));
        self.wants = false;
    }

    fn title_text(&self) -> String {
        self.current().map_or_else(|| "Photo viewer".into(), |e| format!("{} - Photo viewer", e.name))
    }

    fn sync_title(&mut self, cx: &mut Cx) {
        let t = self.title_text();
        if t != self.title_sent {
            cx.set_title(t.clone());
            self.title_sent = t;
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // doing things

    fn go(&mut self, to: usize, cx: &mut Cx) {
        let Some(f) = self.folder.as_mut() else { return };
        let from = f.index();
        f.go(to);
        let now = f.index();
        if now == from {
            return;
        }
        self.arrive = if now > from { Dir::Right } else { Dir::Left };
        self.arrived(cx);
    }

    /// Another picture is the current one: the zoom starts over, the decoder is told.
    fn arrived(&mut self, cx: &mut Cx) {
        self.zm = None;
        self.drag = None;
        self.info_scroll = 0.0;
        self.want();
        self.sync_title(cx);
        cx.invalidate();
    }

    fn hud(&mut self, text: String, cx: &mut Cx) {
        self.hud_shots += 1;
        self.hud = Some(Hud { text, shot: self.hud_shots, fresh: true, until: anim::now_ms() + HUD_MS });
        self.rearm(cx);
    }

    /// The one timer of the window is set for what is due first: the zoom hint's end, a deleted picture's turn to go.
    fn rearm(&mut self, cx: &mut Cx) {
        let now = anim::now_ms();
        let due = [self.hud.as_ref().map(|h| h.until), self.pending.as_ref().map(|p| p.due), self.picker.as_ref().filter(|p|p.loading()).map(|_|now+50)].into_iter().flatten().min();
        if let Some(d) = due {
            cx.wake_in(d.saturating_sub(now).max(1) as u32);
        }
    }

    fn zoom_by(&mut self, k: f32, at: Option<(f32, f32)>, cx: &mut Cx) {
        let Some(geo) = self.geo() else { return };
        let now = geo.shown(self.zm).z;
        self.zoom_to(now * k, at, cx);
    }

    fn zoom_to(&mut self, to: f32, at: Option<(f32, f32)>, cx: &mut Cx) {
        let Some(geo) = self.geo() else { return };
        self.zm = geo.zoom_to(self.zm, to, at);
        let text = self.zm.map_or_else(|| "Fit".to_string(), |z| format!("{}%", (z.z * 100.0).round()));
        self.hud(text, cx);
        cx.invalidate();
    }

    fn toggle_fit(&mut self, at: Option<(f32, f32)>, cx: &mut Cx) {
        let Some(geo) = self.geo() else { return };
        if self.zm.is_some() || geo.fit() >= 1.0 {
            let was_fit = self.zm.is_none();
            self.zm = None;
            self.hud(if geo.fit() >= 1.0 && was_fit { "100%" } else { "Fit" }.into(), cx);
        } else {
            self.zoom_to(1.0, at, cx);
        }
        cx.invalidate();
    }

    fn rotate(&mut self, deg: i32, cx: &mut Cx) {
        let Some(p) = self.shown.clone().filter(|p| self.gpu.contains_key(p)) else { return };
        *self.rot.entry(p).or_insert(0) += deg;
        self.zm = None;
        cx.invalidate();
    }

    // -----------------------------------------------------------------------------------------------------------------
    // deleting: the picture leaves the list, goes to the Recycle Bin when its toast is gone

    fn delete(&mut self, cx: &mut Cx) {
        if self.current().is_none() {
            return;
        }
        self.flush();
        let Some(h) = self.folder.as_mut().and_then(Folder::hide_current) else { return };
        self.dec.forget(&h.entry.path);
        self.gpu.remove(&h.entry.path);
        let name = h.entry.name.clone();
        self.pending = Some(Pending { hidden: h, due: anim::now_ms() + TOAST_MS + 200 });
        self.arrive = Dir::Fade;
        self.arrived(cx);
        cx.toast_at(format!("Moved {name} to the Recycle Bin"), Some(TAG_UNDO), if self.strip_shown() { 92.0 } else { 18.0 });
        self.rearm(cx);
    }

    /// The picture that was deleted goes to the Recycle Bin now (on a thread of its own: the shell takes its time).
    fn flush(&mut self) {
        let Some(p) = self.pending.take() else { return };
        let (bin, failed, hwnd) = (self.bin.clone(), self.failed.clone(), self.hwnd.clone());
        self.commits.retain(|c| !c.is_finished());
        self.commits.push(std::thread::spawn(move || {
            if let Err(e) = bin(&p.hidden) {
                failed.lock().unwrap().push((p.hidden, e));
                let h = hwnd.load(Ordering::Relaxed);
                if h != 0 {
                    winrust_ui::window::post(h, MSG_RECYCLE, 0, 0);
                }
            }
        }));
    }

    fn undo(&mut self, cx: &mut Cx) {
        let Some(p) = self.pending.take() else { return };
        if let Some(f) = self.folder.as_mut() {
            f.undo(p.hidden);
        }
        self.arrive = Dir::Fade;
        self.arrived(cx);
    }

    // -----------------------------------------------------------------------------------------------------------------
    // the menu and the buttons

    fn menu_items(&self) -> Vec<MenuItem> {
        vec![
            MenuItem::new("Set as wallpaper").icon(look::ICON_WALL),
            MenuItem::new("Copy picture").icon(look::ICON_COPY).kbd("Ctrl+C"),
            MenuItem::new("Copy path").icon(look::ICON_LINK),
            MenuItem::new("Show in folder").icon(look::ICON_FOLDER),
            MenuItem::sep(),
            MenuItem::new("Rotate left").icon(look::ICON_ROTATE_LEFT).kbd("Shift+R"),
            MenuItem::new("Move to Recycle Bin").icon(look::ICON_TRASH).kbd("Del"),
            MenuItem::sep(),
            MenuItem::new("Open picture").kbd("Ctrl+O"),
            MenuItem::new("Open folder").icon(look::ICON_FOLDER).kbd("Ctrl+Shift+O"),
        ]
    }

    fn open_menu(&mut self, at: Option<(f32, f32)>, cx: &mut Cx) {
        if self.current().is_none() {
            return;
        }
        // the mockup's: right edge 98 DIPs from the window's, 46 down; a context menu stands where the pointer is
        let anchor = at.map_or(Rect::new(self.win.0 - 98.0 - 232.0, 46.0, 232.0, 0.0), |(x, y)| Rect::new(x, y, 0.0, 0.0));
        cx.menu(TAG_MENU, self.menu_items(), anchor);
    }

    fn set_wallpaper(&mut self, cx: &mut Cx) {
        let Some(p) = self.current().map(|e| e.path.clone()) else { return };
        let ok = !self.live || shell::set_wallpaper(&p);
        cx.toast_at(if ok { "Set as desktop wallpaper" } else { "Couldn’t set the wallpaper" }, None, self.toast_bottom());
    }

    fn show_in_folder(&mut self, cx: &mut Cx) {
        let Some(p) = self.current().map(|e| e.path.clone()) else { return };
        if self.live {
            shell::show_in_folder(&p);
        } else {
            cx.toast_at(format!("Opening {}", self.where_), None, self.toast_bottom());
        }
    }

    fn copy_path(&mut self, cx: &mut Cx) {
        let Some(p) = self.current().map(|e| e.path.display().to_string()) else { return };
        if self.live {
            cx.set_clipboard_text(p);
        }
        cx.toast_at("Path copied", None, self.toast_bottom());
    }

    fn copy_picture(&mut self, cx: &mut Cx) {
        let Some(p) = self.current().map(|e| e.path.clone()) else { return };
        if !self.live {
            return cx.toast_at("Picture copied", None, self.toast_bottom());
        }
        // the pixels were let go of when they went to the GPU: they are made again, off the window's thread
        let hwnd = self.hwnd.clone();
        std::thread::spawn(move || {
            decode::com_init();
            let ok = decode::decode_model(&p).is_ok_and(|d| shell::copy_picture(&d.px, d.w, d.h));
            winrust_ui::window::post(hwnd.load(Ordering::Relaxed), MSG_COPIED, usize::from(ok), 0);
        });
    }

    fn copy_color(&mut self, i: usize, cx: &mut Cx) {
        let Some(c) = self.shown_gpu().map(|(_, g)| g.palette[i.min(4)]) else { return };
        if self.live {
            cx.set_clipboard_text(hex(c));
        }
        cx.toast_at(format!("Copied {}", hex(c)), None, self.toast_bottom());
    }

    fn toast_bottom(&self) -> f32 {
        if self.strip_shown() { 92.0 } else { 18.0 }
    }

    fn begin_picker(&mut self,mode:PickMode,cx:&mut Cx){
        if self.picker.is_some(){return}
        if !self.live {
            if let Some(p)=demo::folder("pictures"){self.open_path(&p.join("."),cx);}
            return
        }
        self.drag=None;self.drop_on=false;
        let near=self.current().map(|e|e.path.clone());
        let picker=if mode==PickMode::Folder{Picker::new(mode,near.as_deref(),None,cx)}else{
            Picker::open_images(near.as_deref(),&crate::EXTS,cx)
        };
        self.picker=Some(picker);self.rearm(cx);cx.invalidate();
    }
    fn finish_picker(&mut self,choice:PickChoice,cx:&mut Cx){
        let Some(picker)=self.picker.take()else{return};
        let picked=match choice{
            PickChoice::Open(mut paths)=>paths.pop(),
            PickChoice::Folder(folder)=>Some(folder),
            // For the folder mode the system fallback chooses a picture from
            // that folder and starts the viewer at that picture instead.
            PickChoice::System=>shell::browse(cx.hwnd()),
            _=>None,
        };
        if let Some(p)=picked{self.open_path(&p,cx);}
        cx.focus(ID_STAGE);self.sync_title(cx);self.rearm(cx);cx.invalidate();
        drop(picker);
    }
    fn open_path(&mut self, p: &Path, cx: &mut Cx) {
        let Some(f) = Folder::open(p) else {
            self.drop_on = false;
            return cx.toast_at("That isn’t a picture", None, self.toast_bottom());
        };
        self.flush();
        self.gpu.clear();
        self.thumbs.clear();
        self.inbox.clear();
        self.shown = None;
        self.rot.clear();
        self.drop_on = false;
        self.arrive = Dir::Fade;
        self.set_folder(Some(f));
        self.arrived(cx);
    }

    fn next(&mut self, d: isize, cx: &mut Cx) {
        let to = (self.index() as isize + d).clamp(0, self.n().max(1) as isize - 1) as usize;
        self.go(to, cx);
    }

    // -----------------------------------------------------------------------------------------------------------------
    // the GPU: what the decoder finished goes onto it, one frame at a time

    /// Puts what the workers finished on the GPU. The pixels go with it: the window keeps no copy, a 24 MP photo is 96 MB.
    fn absorb(&mut self, c: &mut Canvas<'_>) {
        let Some(f) = self.folder.as_ref() else { return };
        let (i, es) = (f.index(), f.entries());
        let mut wanted: Vec<&Path> = es.get(i).map(|e| e.path.as_path()).into_iter().collect();
        wanted.extend([i.checked_sub(1), Some(i + 1)].into_iter().flatten().filter_map(|j| es.get(j)).map(|e| e.path.as_path()));
        for p in &wanted {
            if let Some(d) = self.dec.take(p) {
                self.inbox.push((p.to_path_buf(), d));
            }
        }
        // a picture made on the WARP device the first frames use would be lost at the swap to the GPU
        if !winrust_ui::gfx::hardware_pending() {
            let any = !self.inbox.is_empty();
            for (p, d) in std::mem::take(&mut self.inbox) {
                if let Some(g) = upload(c, d) {
                    self.gpu.insert(p, g);
                }
            }
            if any {
                // the driver keeps scratch memory from the upload of a picture of 96 MB: let it go
                winrust_ui::gfx::trim();
            }
        }
        // a lost device took them: they are decoded again
        let stale: Vec<PathBuf> = self.gpu.iter().filter(|(_, g)| c.picture_stale(&g.pic)).map(|(p, _)| p.clone()).collect();
        for p in stale {
            self.gpu.remove(&p);
            self.dec.redo(&p);
        }
        let es = self.folder.as_ref().map(|f| f.entries()).unwrap_or_default();
        for e in es {
            if let Some(t) = self.dec.thumb(&e.path) {
                let fresh = self.thumbs.get(&e.path).is_none_or(|(old, pic)| !Arc::ptr_eq(old, &t) || c.picture_stale(pic));
                if fresh && let Some(pic) = c.pixels(&t.px, t.w as i32, t.h as i32) {
                    self.thumbs.insert(e.path.clone(), (t, pic));
                }
            }
        }
    }

    /// The current picture is on the GPU: it goes on the stage with its slide. A failed one clears the stage.
    fn settle(&mut self) {
        match (self.cur_state(), self.current().map(|e| e.path.clone())) {
            (Cur::Ready, Some(p)) if self.shown.as_ref() != Some(&p) => {
                self.shown = Some(p);
                self.snap = true;
                self.slide_shots += 1;
                self.slide = Some(Slide { dir: std::mem::replace(&mut self.arrive, Dir::Fade), shot: self.slide_shots, fresh: true });
            }
            (Cur::None | Cur::Failed, _) => self.shown = None,
            _ => {}
        }
        if self.wants {
            self.want();
        }
    }
}

/// The picture on the GPU, and the small blurred one that lights the stage behind it.
fn upload(c: &mut Canvas<'_>, d: Decoded) -> Option<Gpu> {
    let pic = c.pixels(&d.px, d.w as i32, d.h as i32)?;
    let (sw, sh, px) = &d.small;
    // the mockup's blur(70px) of a picture 120 % of a stage about 1400 DIPs wide: the small copy is blurred by the same share of itself
    let sigma = 70.0 * (*sw as f32 / c.scale()) / 1400.0;
    let ambient = c.blurred(px, *sw as i32, *sh as i32, sigma, 1.4);
    Some(Gpu { pic, ambient, w: d.w, h: d.h, meta: d.meta, palette: d.palette })
}

// ---------------------------------------------------------------------------------------------------------------------
// the App

impl App for Viewer {
    fn title(&self) -> String {
        self.title_text()
    }

    fn min_size(&self) -> (f32, f32) {
        (640.0, 440.0)
    }

    fn start(&mut self, hwnd: isize) {
        self.hwnd.store(hwnd, Ordering::Relaxed);
    }

    fn demo_clicks(&self) -> Vec<Id> {
        self.demo_clicks.clone()
    }

    fn draw(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
        let (w, h) = f.size;
        let scale = c.scale();
        if self.win != (w, h) || (self.scale - scale).abs() > 1e-3 {
            self.win = (w, h);
            self.scale = scale;
            self.snap = true;
            self.wants = true;
        }
        if let Some(picker)=&mut self.picker {
            let title=Rect::new(0.0,0.0,w,CAPTION);
            c.fill(title,0.0,ui_look::MENU_SOLID);
            let right=winrust_ui::widgets::caption::window_buttons(c,f,title);
            c.text_fit("PhotoView",Rect::new(14.0,0.0,(right-28.0).max(1.0),CAPTION),ui_look::BODY,ui_look::T1,Align::Start);
            picker.draw(c,f,Rect::new(0.0,CAPTION,w,h-CAPTION));
            return;
        }
        self.absorb(c);
        self.settle();

        c.fill(Rect::new(0.0, 0.0, w, h), 0.0, look::WIN);
        let stage = self.stage_rect();
        if self.info_shown() {
            self.draw_info(c, f, Rect::new(w - INFO_W, CAPTION, INFO_W, h - CAPTION));
        }
        if self.strip_shown() {
            self.draw_strip(c, f, Rect::new(0.0, h - STRIP_H, stage.w, STRIP_H));
        }
        f.clipped(c, stage, |c, f| self.draw_stage(c, f, stage));
        self.draw_caption(c, f, w);
    }

    fn click(&mut self, id: Id, b: Button, x: f32, y: f32, cx: &mut Cx) {
        if let Some(p)=&mut self.picker{let choice=p.click(id,b,cx);if let Some(choice)=choice{self.finish_picker(choice,cx);}self.rearm(cx);return}
        self.click_at = (x, y);
        match id {
            ID_MORE => self.open_menu(None, cx),
            ID_INFO => {
                self.info = !self.info;
                self.snap = true;
                self.wants = true;
            }
            ID_DELETE => self.delete(cx),
            ID_ROTATE => self.rotate(90, cx),
            ID_ZOOM_OUT => self.zoom_by(1.0 / 1.25, None, cx),
            ID_ZOOM_IN => self.zoom_by(1.25, None, cx),
            ID_ZOOM => self.toggle_fit(None, cx),
            ID_PREV => self.next(-1, cx),
            ID_NEXT | ID_ERR_NEXT => self.next(1, cx),
            ID_BROWSE => self.begin_picker(PickMode::Open,cx),
            ID_BROWSE_FOLDER => self.begin_picker(PickMode::Folder,cx),
            ID_WALL => self.set_wallpaper(cx),
            ID_SHOW | ID_ERR_SHOW => self.show_in_folder(cx),
            ID_STAGE if b == Button::Right => self.open_menu(Some((x, y)), cx),
            i if (ID_SWATCH..ID_SWATCH + 5).contains(&i) => self.copy_color((i - ID_SWATCH) as usize, cx),
            i if i >= ID_THUMB => self.go((i - ID_THUMB) as usize, cx),
            _ => {}
        }
        self.sync_title(cx);
        cx.invalidate();
    }

    fn double(&mut self, id: Id, cx: &mut Cx) {
        if self.picker.is_some(){return}
        if id == ID_STAGE {
            let st = self.stage_rect();
            let (x, y) = self.click_at;
            self.toggle_fit(Some((x - st.x, y - st.y)), cx);
        }
    }

    fn down(&mut self, id: Id, b: Button, x: f32, y: f32, cx: &mut Cx) {
        if let Some(p)=&mut self.picker{if b==Button::Left{p.down(id,x,cx);}return}
        if id == ID_STAGE && b == Button::Left
            && let (Some(z), Some(geo)) = (self.zm, self.geo())
        {
            self.drag = Some(Drag { from: (x, y), zoom: Zoom { z: z.z, ..geo.shown(self.zm) } });
        }
    }

    fn drag(&mut self, id: Id, x: f32, y: f32, cx: &mut Cx) {
        if let Some(p)=&mut self.picker{p.drag(id,x,cx);return}
        let (Some(d), Some(geo)) = (self.drag.as_ref(), self.geo()) else { return };
        if id != ID_STAGE {
            return;
        }
        let (ox, oy) = geo.clamp(d.zoom.z, d.zoom.ox + (x - d.from.0), d.zoom.oy + (y - d.from.1));
        self.zm = Some(Zoom { z: d.zoom.z, ox, oy });
        cx.cursor(Cursor::Move);
        cx.invalidate();
    }

    fn release(&mut self, id: Id, cx: &mut Cx) {
        if let Some(p)=&mut self.picker{p.release(id);return}
        if self.drag.take().is_some() {
            cx.invalidate();
        }
    }

    fn wheel_at(&mut self, _id: Option<Id>, x: f32, y: f32, _dx: f32, dy: f32, _m: Mods, cx: &mut Cx) {
        if let Some(p)=&mut self.picker{p.wheel(dy,cx);return}
        if self.info_shown() && x >= self.win.0 - INFO_W && y >= CAPTION {
            self.info_scroll = (self.info_scroll - dy * 54.0).clamp(0.0, self.info_max);
            return cx.invalidate();
        }
        let st = self.stage_rect();
        if self.shown_gpu().is_some() && st.contains(x, y) {
            self.zoom_by(1.18_f32.powf(dy), Some((x - st.x, y - st.y)), cx);
        }
    }

    fn key(&mut self, vk: u32, m: Mods, cx: &mut Cx) -> bool {
        if let Some(p)=&mut self.picker{let (used,choice)=p.key(vk,m,cx);if let Some(choice)=choice{self.finish_picker(choice,cx);}self.rearm(cx);return used}
        if m.ctrl && vk==u32::from('O') {self.begin_picker(if m.shift{PickMode::Folder}else{PickMode::Open},cx);return true}
        const BACK: u32 = 0x08;
        const ESC: u32 = 0x1B;
        const SPACE: u32 = 0x20;
        const PGUP: u32 = 0x21;
        const PGDN: u32 = 0x22;
        const END: u32 = 0x23;
        const HOME: u32 = 0x24;
        const LEFT: u32 = 0x25;
        const RIGHT: u32 = 0x27;
        const DEL: u32 = 0x2E;
        let key = |k: char| vk == k as u32;
        if m.ctrl {
            if key('C') {
                self.copy_picture(cx);
                return true;
            }
            return false;
        }
        match vk {
            ESC => {
                if self.zm.is_some() {
                    self.zm = None;
                    cx.invalidate();
                } else {
                    cx.close_window();
                }
            }
            RIGHT | SPACE | PGDN => self.next(1, cx),
            LEFT | BACK | PGUP => self.next(-1, cx),
            HOME => self.go(0, cx),
            END => self.go(self.n().saturating_sub(1), cx),
            DEL => self.delete(cx),
            0x31 | 0x61 => self.zoom_to(1.0, None, cx),
            0x30 | 0x60 => {
                self.zm = None;
                self.hud("Fit".into(), cx);
            }
            _ if key('F') => {
                self.zm = None;
                self.hud("Fit".into(), cx);
            }
            0xBB | 0x6B => self.zoom_by(1.25, None, cx),
            0xBD | 0x6D => self.zoom_by(1.0 / 1.25, None, cx),
            _ if key('R') => self.rotate(if m.shift { -90 } else { 90 }, cx),
            _ if key('I') => {
                self.info = !self.info;
                self.snap = true;
                self.wants = true;
            }
            _ => return false,
        }
        self.sync_title(cx);
        cx.invalidate();
        true
    }

    fn text(&mut self, value:&str,cx:&mut Cx){if let Some(p)=&mut self.picker{p.text(value,cx);}}
    fn command(&mut self, tag: u32, choice: usize, cx: &mut Cx) {
        if self.picker.is_some() && tag!=TAG_UNDO{return}
        match (tag, choice) {
            (TAG_UNDO, _) => self.undo(cx),
            (TAG_MENU, 0) => self.set_wallpaper(cx),
            (TAG_MENU, 1) => self.copy_picture(cx),
            (TAG_MENU, 2) => self.copy_path(cx),
            (TAG_MENU, 3) => self.show_in_folder(cx),
            (TAG_MENU, 4) => self.rotate(-90, cx),
            (TAG_MENU, 5) => self.delete(cx),
            (TAG_MENU, 6) => self.begin_picker(PickMode::Open,cx),
            (TAG_MENU, 7) => self.begin_picker(PickMode::Folder,cx),
            _ => {}
        }
        self.sync_title(cx);
        cx.invalidate();
    }

    fn message(&mut self, msg: u32, wp: usize, _lp: isize, cx: &mut Cx) {
        match msg {
            MSG_READY => self.posted.store(false, Ordering::Release),
            MSG_COPIED => cx.toast_at(if wp != 0 { "Picture copied" } else { "Couldn’t copy the picture" }, None, self.toast_bottom()),
            MSG_RECYCLE => {
                let failed = std::mem::take(&mut *self.failed.lock().unwrap());
                for (h, _) in failed {
                    let name = h.entry.name.clone();
                    if let Some(f) = self.folder.as_mut() {
                        f.put_back(h);
                    }
                    cx.toast_at(format!("Couldn’t move {name} to the Recycle Bin"), None, self.toast_bottom());
                }
                self.wants = true;
            }
            _ => {}
        }
        cx.invalidate();
    }

    fn wake(&mut self, cx: &mut Cx) {
        if let Some(p)=&mut self.picker{p.poll(cx);}
        let now = anim::now_ms();
        if self.hud.as_ref().is_some_and(|h| now >= h.until) {
            self.hud = None;
        }
        if self.pending.as_ref().is_some_and(|p| now >= p.due) {
            self.flush();
        }
        self.rearm(cx);
        cx.invalidate();
    }

    fn drag_over(&mut self, paths: &[String], _x: f32, _y: f32) -> bool {
        if self.picker.is_some(){return false}
        let ok = paths.iter().any(|p| is_pic(Path::new(p)) || Path::new(p).is_dir());
        if ok && !self.drop_on {
            self.drop_fresh = true;
        }
        self.drop_on = ok;
        ok
    }

    fn drag_leave(&mut self, _cx: &mut Cx) {
        self.drop_on = false;
    }

    fn drop(&mut self, paths: Vec<String>, _x: f32, _y: f32, cx: &mut Cx) {
        if self.picker.is_some(){return}
        self.drop_on = false;
        match paths.iter().map(Path::new).find(|p| is_pic(p) || p.is_dir()) {
            Some(p) => self.open_path(p, cx),
            None => cx.toast_at("That isn’t a picture", None, self.toast_bottom()),
        }
        self.sync_title(cx);
    }

    fn close(&mut self, cx: &mut Cx) -> bool {
        if self.picker.is_some(){self.finish_picker(PickChoice::Cancel,cx);return false}
        // what was deleted goes to the Recycle Bin before the window is gone
        self.flush();
        for c in self.commits.drain(..) {
            let _ = c.join();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winrust_ui::frame::Req;

    fn folder_of(names: &[&str], tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("photoview-viewer-{tag}-{}-{:?}", std::process::id(), std::thread::current().id()));
        std::fs::create_dir_all(&dir).unwrap();
        for n in names {
            std::fs::write(dir.join(n), crate::decoder::tests::png(2)).unwrap();
        }
        dir
    }

    /// A viewer on `dir` whose Recycle Bin is a list of the names it was asked to take (nothing is deleted).
    fn viewer(dir: &Path, first: &str) -> (Viewer, Arc<Mutex<Vec<String>>>) {
        let mut v = Viewer::open(Some(&dir.join(first)), false);
        let taken = Arc::new(Mutex::new(Vec::new()));
        let t = taken.clone();
        v.bin = Arc::new(move |h: &Hidden| {
            t.lock().unwrap().push(h.entry.name.clone());
            Ok(())
        });
        (v, taken)
    }

    fn name(v: &Viewer) -> String {
        v.current().map(|e| e.name.clone()).unwrap_or_default()
    }

    fn toasts(cx: &Cx) -> Vec<(String, Option<u32>)> {
        cx.reqs.iter().filter_map(|r| if let Req::Toast { text, undo, .. } = r { Some((text.clone(), *undo)) } else { None }).collect()
    }

    #[test]
    fn native_folder_picker_cancel_and_select_preserve_viewer_state() {
        let a=folder_of(&["a.png"],"pick-folder-a");
        let b=folder_of(&["b.png"],"pick-folder-b");
        let (mut v,_)=viewer(&a,"a.png");
        let mut cx=Cx::default();
        let near=a.join("a.png");
        v.picker=Some(Picker::new(PickMode::Folder,Some(&near),None,&mut cx));
        v.finish_picker(PickChoice::Cancel,&mut cx);
        assert_eq!(name(&v),"a.png");
        v.picker=Some(Picker::new(PickMode::Folder,Some(&near),None,&mut cx));
        v.finish_picker(PickChoice::Folder(b.clone()),&mut cx);
        assert_eq!(name(&v),"b.png");
        assert!(v.picker.is_none());
        drop(v);
        let _=std::fs::remove_dir_all(a);let _=std::fs::remove_dir_all(b);
    }

    #[test]
    fn a_deleted_picture_goes_to_the_recycle_bin_only_when_its_toast_is_gone() {
        let dir = folder_of(&["a.png", "b.png", "c.png"], "del");
        let (mut v, taken) = viewer(&dir, "b.png");
        let mut cx = Cx::default();
        assert!(v.key(0x2E, Mods::default(), &mut cx), "Del is used");
        assert_eq!(name(&v), "c.png", "the next picture is shown at once");
        assert_eq!(toasts(&cx), [("Moved b.png to the Recycle Bin".to_string(), Some(TAG_UNDO))], "the toast offers Undo");
        assert!(taken.lock().unwrap().is_empty(), "nothing has gone to the Recycle Bin while the toast is up");
        // the toast is gone: the timer fires
        v.pending.as_mut().unwrap().due = 0;
        v.wake(&mut Cx::default());
        v.commits.drain(..).for_each(|c| c.join().unwrap());
        assert_eq!(*taken.lock().unwrap(), ["b.png"]);
        assert!(v.pending.is_none());
        drop(v); // joins the workers: they hold the files
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn undo_brings_the_picture_back_and_nothing_is_deleted() {
        let dir = folder_of(&["a.png", "b.png", "c.png"], "undo");
        let (mut v, taken) = viewer(&dir, "b.png");
        v.delete(&mut Cx::default());
        v.command(TAG_UNDO, 0, &mut Cx::default());
        assert_eq!((name(&v), v.n()), ("b.png".to_string(), 3), "Undo shows it again where it was");
        v.close(&mut Cx::default());
        assert!(taken.lock().unwrap().is_empty(), "the Recycle Bin was never asked");
        drop(v); // joins the workers: they hold the files
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_next_delete_and_closing_the_window_send_the_waiting_picture_on() {
        let dir = folder_of(&["a.png", "b.png", "c.png", "d.png"], "next");
        let (mut v, taken) = viewer(&dir, "a.png");
        v.delete(&mut Cx::default()); // a waits
        v.delete(&mut Cx::default()); // b is deleted: a goes now
        for c in v.commits.drain(..) {
            c.join().unwrap();
        }
        assert_eq!(*taken.lock().unwrap(), ["a.png"]);
        assert_eq!((v.n(), name(&v)), (2, "c.png".to_string()));
        assert!(v.close(&mut Cx::default()), "closing is allowed");
        let mut got = taken.lock().unwrap().clone();
        got.sort();
        assert_eq!(got, ["a.png", "b.png"], "closing sent the second one");
        drop(v); // joins the workers: they hold the files
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_picture_the_bin_refused_comes_back() {
        let dir = folder_of(&["a.png", "b.png"], "refuse");
        let (mut v, _) = viewer(&dir, "a.png");
        v.bin = Arc::new(|_: &Hidden| Err("locked".to_string()));
        v.delete(&mut Cx::default());
        v.flush();
        for c in v.commits.drain(..) {
            c.join().unwrap();
        }
        let mut cx = Cx::default();
        v.message(MSG_RECYCLE, 0, 0, &mut cx);
        assert_eq!(v.n(), 2, "the file is in the list again");
        assert_eq!(toasts(&cx)[0].0, "Couldn’t move a.png to the Recycle Bin");
        drop(v); // joins the workers: they hold the files
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_keys_of_the_old_viewer_still_work() {
        let dir = folder_of(&["a.png", "b.png", "c.png"], "keys");
        let (mut v, _) = viewer(&dir, "a.png");
        let key = |v: &mut Viewer, vk: u32| v.key(vk, Mods::default(), &mut Cx::default());
        assert!(key(&mut v, 0x27) && name(&v) == "b.png", "Right");
        assert!(key(&mut v, 0x20) && name(&v) == "c.png", "Space");
        assert!(key(&mut v, 0x22) && name(&v) == "c.png", "PgDn at the end stays (the list does not wrap)");
        assert!(key(&mut v, 0x24) && name(&v) == "a.png", "Home");
        assert!(key(&mut v, 0x23) && name(&v) == "c.png", "End");
        assert!(key(&mut v, 0x08) && name(&v) == "b.png", "Backspace");
        assert!(key(&mut v, 0x21) && name(&v) == "a.png", "PgUp");
        assert!(key(&mut v, 0x25) && name(&v) == "a.png", "Left at the start stays");
        assert!(!key(&mut v, 0x41), "a key it does not know is left to the window");
        // Esc leaves the zoom first and closes the window second
        v.zm = Some(Zoom { z: 2.0, ox: 0.0, oy: 0.0 });
        let mut cx = Cx::default();
        v.key(0x1B, Mods::default(), &mut cx);
        assert!(v.zm.is_none() && !cx.reqs.iter().any(|r| matches!(r, Req::Close)));
        let mut cx = Cx::default();
        v.key(0x1B, Mods::default(), &mut cx);
        assert!(cx.reqs.iter().any(|r| matches!(r, Req::Close)), "Esc closes the window");
        drop(v); // joins the workers: they hold the files
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_dragged_file_is_welcome_only_when_it_is_a_picture() {
        let dir = folder_of(&["a.png"], "drag");
        let (mut v, _) = viewer(&dir, "a.png");
        assert!(!v.drag_over(&["C:\\x\\notes.txt".to_string()], 0.0, 0.0) && !v.drop_on);
        assert!(v.drag_over(&[dir.join("a.png").display().to_string()], 0.0, 0.0) && v.drop_on);
        v.drag_leave(&mut Cx::default());
        assert!(!v.drop_on);
        let mut cx = Cx::default();
        v.drop(vec!["C:\\x\\notes.txt".into()], 0.0, 0.0, &mut cx);
        assert_eq!(toasts(&cx)[0].0, "That isn’t a picture");
        drop(v); // joins the workers: they hold the files
        std::fs::remove_dir_all(dir).unwrap();
    }
}
