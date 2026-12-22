//! Shared themed filesystem picker, drawn in the caller's existing window.
//! No shell namespace hooks or process-wide association changes. Save and
//! opt-in destination pickers can explicitly review and create one folder.
use std::{
    fs, io,
    collections::{BTreeSet, HashMap},
    path::{Component, Path, PathBuf, Prefix},
    sync::mpsc::{self, Receiver, TryRecvError},
};
use crate::{
    anim::now_ms,
    frame::{Button, Cx, Frame, Id, Mods},
    gfx::{Align, Canvas, Font, Picture, Rect},
    widgets::{band::Band, button::{button, Kind}, field, list_model::drag_threshold, field_model::{Ev, TextField}, look},
};

use super::explorer::{self as ex, IconKind, DriveKind, Special};

const BACKDROP: Id = 226;
const SIDE_PREV: Id = 301;
const SIDE_NEXT: Id = 302;
const PLACE: Id = 310;

struct Place {
    label: String,
    path: PathBuf,
    icon: IconKind,
    used: Option<u32>,
}

// Run on the listing worker, never during paint or a demo.
fn places() -> Vec<Place> {
    let mut result = vec![Place { used: None, label: "Home".into(), path: home(), icon: IconKind::Home }];
    let known = super::pins::known_dirs();
    let kinds = [Special::Desktop, Special::Downloads, Special::Documents,
                 Special::Pictures, Special::Music, Special::Videos];
    for path in super::pins::pins().into_iter().filter(|p| drive_path(p)).take(90) {
        let special = known.iter().position(|p| p.as_ref() == Some(&path)).map(|i| kinds[i]);
        let label = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
        result.push(Place { used: None, label, path, icon: IconKind::Folder(special) });
    }
    for letter in winrust_common::search::drive_letters() {
        use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetVolumeInformationW, GetDiskFreeSpaceExW};
        let root = format!(r"{letter}:\");
        let wide = winrust_common::wide(&root);
        let mut used = None;
        // Only query capacities of local volumes. Offline mapped shares may stall.
        let (kind, base) = unsafe {
            let ty = GetDriveTypeW(wide.as_ptr());
            match ty {
                4 => (DriveKind::Net, "Network Drive".to_string()),
                2 | 3 => {
                    let mut name = [0u16; 64];
                    let nil = std::ptr::null_mut();
                    let ok = GetVolumeInformationW(wide.as_ptr(), name.as_mut_ptr(), 64, nil, nil, nil, std::ptr::null_mut(), 0);
                    let (mut free, mut total) = (0u64, 0u64);
                    if GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, &mut total, std::ptr::null_mut()) != 0 && total > 0 {
                        used = Some(((total.saturating_sub(free) as u128 * 100) / total as u128) as u32);
                    }
                    let label = if ok != 0 && name[0] != 0 { winrust_common::from_wide(&name) }
                        else if ty == 2 { "USB Drive".into() } else { "Local Disk".into() };
                    (if ty == 2 { DriveKind::Usb } else { DriveKind::Hdd }, label)
                }
                _ => continue,
            }
        };
        result.push(Place { label: format!("{base} ({letter}:)"), path: root.into(), icon: IconKind::Drive(kind), used });
    }
    result
}

fn side_width(w: f32, h: f32) -> f32 {
    if w < 416.0 || h < 120.0 { 0.0 } else { (w * 0.24).clamp(116.0, 184.0) }
}

const ADDRESS: Id = 230;
const NAME: Id = 232;
const GO: Id = 234;
const HOME: Id = 235;
const UP: Id = 236;
const FILTER: Id = 237;
const PREV: Id = 238;
const NEXT: Id = 239;
const ACCEPT: Id = 240;
const CANCEL: Id = 241;
const SYSTEM: Id = 242;
const NEW_FOLDER: Id = 243;
const FOLDER_NAME: Id = 244;
const FOLDER_REVIEW: Id = 246;
const FOLDER_CANCEL: Id = 247;
const FOLDER_CREATE: Id = 248;
const BACK: Id = 249;
const SORT_NAME: Id = 227;
const SORT_SIZE: Id = 228;
const SORT_MODIFIED: Id = 229;
const FIRST: Id = 250;
const VIEW: Id = 225;
const CELL_W: f32 = 104.0;
const CELL_H: f32 = 96.0;
const THUMB_W: f32 = 80.0;
const THUMB_H: f32 = 56.0;
const THUMB_MAX_BYTES: u64 = 8 * 1024 * 1024;
const THUMBS_PER_FRAME: usize = 2;
const GRID_PREF: &str = "PickerGrid";
const MAX_HISTORY: usize = 32;
const MAX_ENTRIES: usize = 8192;
const MAX_SELECTION: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode { Open, Save, Folder }

#[derive(Debug, PartialEq, Eq)]
pub enum Choice {
    Cancel,
    System,
    Open(Vec<PathBuf>),
    Save(PathBuf),
    Folder(PathBuf),
}

#[derive(Debug)]
struct Entry { name: std::ffi::OsString, dir: bool, size: u64, modified: Option<std::time::SystemTime> }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SortBy { Name, Size, Modified }

/// Folders stay first in every order, as in Rust Explorer.
fn sort_entries(entries: &mut [Entry], by: SortBy, descending: bool) {
    entries.sort_by_cached_key(|e| e.name.to_string_lossy().to_lowercase());
    match by {
        SortBy::Name => if descending { entries.reverse() },
        SortBy::Size => entries.sort_by(|a, b| if descending { b.size.cmp(&a.size) } else { a.size.cmp(&b.size) }),
        SortBy::Modified => entries.sort_by(|a, b| if descending { b.modified.cmp(&a.modified) } else { a.modified.cmp(&b.modified) }),
    }
    entries.sort_by_key(|e| !e.dir);
}

fn size_text(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{:.0} KB", bytes as f64 / 1024.0),
        1_048_576..1_073_741_824 => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
        _ => format!("{:.1} GB", bytes as f64 / 1_073_741_824.0),
    }
}

/// Local date of a file time; empty when Windows cannot convert it.
fn date_text(time: Option<std::time::SystemTime>) -> String {
    use windows_sys::Win32::{Foundation::{FILETIME, SYSTEMTIME}, Storage::FileSystem::FileTimeToLocalFileTime, System::Time::FileTimeToSystemTime};
    let Some(since) = time.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()) else { return String::new() };
    // 100 ns ticks since 1601.
    let ticks = since.as_secs().saturating_add(11_644_473_600).saturating_mul(10_000_000);
    let utc = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    unsafe {
        let (mut local, mut s): (FILETIME, SYSTEMTIME) = (std::mem::zeroed(), std::mem::zeroed());
        if FileTimeToLocalFileTime(&utc, &mut local) == 0 || FileTimeToSystemTime(&local, &mut s) == 0 { return String::new() }
        format!("{:04}-{:02}-{:02} {:02}:{:02}", s.wYear, s.wMonth, s.wDay, s.wHour, s.wMinute)
    }
}

struct Listing { dir: PathBuf, entries: Vec<Entry>, truncated: bool }

/// Only normal drive paths are handled in the native browser. UNC, device
/// namespaces and drive-relative paths stay in the explicit system fallback.
/// A file type label as the button shows it: "Videos (*.mp4;*.mov)" becomes "Videos" when the list does not fit, and a name that is
/// still too long ends in an ellipsis, so the text never runs out of the button into the box beside it.
fn filter_caption(label:&str,max:usize)->String{
    let max=max.max(4);
    if label.chars().count()<=max{return label.to_owned()}
    let name=label.split(" (").next().unwrap_or(label).trim();
    if name.chars().count()<=max{return name.to_owned()}
    name.chars().take(max-1).collect::<String>()+"…"
}

fn drive_path(path: &Path) -> bool {
    path.is_absolute() && matches!(path.components().next(),
        Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
}

/// No path separators, alternate streams, trailing ambiguous characters or
/// DOS device aliases in an editable filename. Existing unusual Unicode
/// names can be selected directly from the directory listing.
fn valid_leaf(name: &str) -> bool {
    if name.is_empty() || name == "." || name == ".." || name.ends_with(['.', ' '])
        || name.chars().any(|c| c.is_control() || matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')) { return false; }
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        && !["COM", "LPT"].iter().any(|p| stem.strip_prefix(*p).is_some_and(|s|
            matches!(s, "1"|"2"|"3"|"4"|"5"|"6"|"7"|"8"|"9"|"¹"|"²"|"³")))
}
fn leaf(name: &str, default_ext: Option<&str>) -> Option<PathBuf> {
    if !valid_leaf(name) { return None; }
    let mut path = PathBuf::from(name);
    if let Some(ext) = default_ext.filter(|_| path.extension().is_none()) { path.set_extension(ext); }
    Some(path)
}
#[cfg(test)]
fn text_file(name: &std::ffi::OsStr) -> bool {
    Path::new(name).extension().is_some_and(|e| e.eq_ignore_ascii_case("txt"))
}
fn home() -> PathBuf {
    std::env::var_os("USERPROFILE").map(PathBuf::from).filter(|p| drive_path(p))
        .or_else(|| std::env::current_dir().ok().filter(|p| drive_path(p)))
        .unwrap_or_else(|| PathBuf::from(r"C:\"))
}
fn read_listing(dir: PathBuf) -> io::Result<Listing> {
    if !drive_path(&dir) { return Err(io::Error::other("Use the system dialog for network or virtual locations.")); }
    let mut entries = Vec::new();
    let mut truncated = false;
    for (n, item) in fs::read_dir(&dir)?.enumerate() {
        if n == MAX_ENTRIES { truncated = true; break; }
        let Ok(item) = item else { truncated=true; continue };
        let Ok(ty) = item.file_type() else { truncated=true; continue };
        if ty.is_dir() || ty.is_file() {
            // Windows fills this from the directory scan itself.
            let meta = item.metadata().ok();
            entries.push(Entry { name: item.file_name(), dir: ty.is_dir(),
                size: meta.as_ref().map_or(0, |m| if m.is_dir() { 0 } else { m.len() }),
                modified: meta.and_then(|m| m.modified().ok()) });
        }
    }
    sort_entries(&mut entries, SortBy::Name, false);
    Ok(Listing { dir, entries, truncated })
}

/// An owned file-type group supplied by an explicit compatibility client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompatFilter { pub label: String, pub extensions: Vec<String> }

pub struct Picker {
    places: Vec<Place>,
    side_page: usize,
    side_pages: usize,
    places_rx: Option<Receiver<Vec<Place>>>,
    mode: Mode,
    dir: PathBuf,
    address: TextField,
    name: TextField,
    entries: Vec<Entry>,
    visible: Vec<usize>,
    chosen: Vec<usize>,
    txt: bool,
    filter_name: String,
    title: String,
    default_ext: String,
    extensions: Vec<String>,
    compat_groups: Option<Vec<CompatFilter>>,
    compat_index: usize,
    compat_extension: String,
    multiple: bool,
    max_selection: usize,
    page: usize,
    rows: usize,
    pending: Option<Receiver<io::Result<Listing>>>,
    ready: bool,
    truncated: bool,
    error: String,
    // The render/demo harness can use an in-memory picture listing without reading the real filesystem.
    preview: bool,
    allow_system: bool,
    allow_new_folder:bool,
    folder_name:Option<TextField>,
    folder_review:Option<winrust_common::guarded_save::FolderTarget>,
    folder_capture:Option<Receiver<io::Result<winrust_common::guarded_save::FolderTarget>>>,
    folder_create:Option<Receiver<io::Result<PathBuf>>>,
    folder_fitted:bool,
    history: Vec<PathBuf>,
    going_back: bool,
    sort: SortBy,
    descending: bool,
    /// Where the rows of this page were drawn, and from which x a drag on a row draws a box.
    list_area: Rect,
    band_edge: f32,
    /// A press that a drag turns into a rubber band: where, with Ctrl, with Shift, and the selection then.
    band_from: Option<(f32, f32, bool, bool, Vec<usize>)>,
    band: Option<Band>,
    /// The press became a rubber band: its release is no click.
    banded: bool,
    /// Icons in a grid instead of one row per file.
    grid: bool,
    /// Files per line in the grid; 1 in the list.
    cols: usize,
    thumbs: HashMap<std::ffi::OsString, Option<Picture>>,
}

fn pref_key() -> String { winrust_common::reg::user_path(r"HKCU\Software\WinRust\Picker") }

fn has_thumbnail(name: &std::ffi::OsStr) -> bool {
    Path::new(name).extension().is_some_and(|e| ["jpg", "jpeg", "png", "gif", "bmp", "webp"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Small local pictures only: nothing that would download a cloud file or stall the window.
fn may_decode(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    // offline, recall on open, recall on data access
    const REMOTE: u32 = 0x1000 | 0x4_0000 | 0x40_0000;
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() <= THUMB_MAX_BYTES && m.file_attributes() & REMOTE == 0)
}

/// Where the `k`th entry of a page sits, relative to the list.
fn cell(k: usize, cols: usize, grid: bool, width: f32) -> Rect {
    if grid {
        Rect::new(4.0 + (k % cols) as f32 * CELL_W, (k / cols) as f32 * CELL_H, CELL_W - 4.0, CELL_H - 4.0)
    } else {
        Rect::new(4.0, k as f32 * 26.0, width - 8.0, 25.0)
    }
}

impl Picker {
    pub fn new(mode: Mode, near: Option<&Path>, suggested: Option<&Path>, cx: &mut Cx) -> Self {
        let dir = near.and_then(Path::parent).filter(|p| drive_path(p)).map(Path::to_owned).unwrap_or_else(home);
        let mut s = Self::blank(mode, dir.clone(), suggested);
        s.grid = winrust_common::reg::get_dword(&pref_key(), GRID_PREF) == Some(1);
        s.navigate(dir, cx);
        cx.focus(if mode == Mode::Save { NAME } else { ADDRESS });
        s
    }
    fn blank(mode: Mode, dir: PathBuf, suggested: Option<&Path>) -> Self {
        let mut name = TextField::new();
        let txt = mode == Mode::Save && suggested.is_none_or(|p| p.extension().is_none_or(|e| e.eq_ignore_ascii_case("txt")));
        if let Some(n) = suggested.and_then(Path::file_name) { name.set_text(&n.to_string_lossy()); }
        Self { places: Vec::new(), side_page: 0, side_pages: 1, places_rx: None, mode, dir, address: TextField::new(), name,
            entries: Vec::new(), visible: Vec::new(), chosen: Vec::new(), txt,
            filter_name: "Text (*.txt)".into(), title: match mode { Mode::Open => "Open files", Mode::Save => "Save as", Mode::Folder => "Select folder" }.into(), default_ext: "txt".into(), extensions: vec!["txt".into()], compat_groups: None, compat_index: 0, compat_extension: String::new(), multiple: true, max_selection: MAX_SELECTION,
            page: 0, rows: 3, pending: None, ready: false, truncated: false, error: String::new(), preview: false, allow_system: true,allow_new_folder:mode==Mode::Save,folder_name:None,folder_review:None,folder_capture:None,folder_create:None,folder_fitted:false,history:Vec::new(),going_back:false,sort:SortBy::Name,descending:false,list_area:Rect::new(0.0,0.0,0.0,0.0),band_edge:f32::MAX,band_from:None,band:None,banded:false,grid:false,cols:1,thumbs:HashMap::new() }
    }
    /// Deterministic, in-memory picture picker for renderers and demo models.
    /// Never starts a scan or checks files on the machine, even when navigating.
    pub fn preview_images(title: &'static str, label: &'static str, extensions: &'static [&'static str], cx: &mut Cx) -> Self {
        let dir = PathBuf::from(r"C:\Pictures");
        let mut s = Self::blank(Mode::Open, dir.clone(), None);
        s.places = vec![
            Place { label: "Pictures".into(), path: dir.clone(), icon: IconKind::Folder(Some(Special::Pictures)), used: None },
            Place { label: "Local Disk (C:)".into(), path: PathBuf::from(r"C:\"), icon: IconKind::Drive(DriveKind::Ssd), used: Some(42) },
        ];
        s.preview = true; s.title = title.into(); s.filter_name = label.into(); s.extensions = extensions.iter().map(|s|(*s).into()).collect(); s.txt = true; s.multiple = false;
        s.navigate(dir, cx);
        cx.focus(ADDRESS);
        s
    }
    pub fn open_images(near:Option<&Path>,extensions:&'static [&'static str],cx:&mut Cx)->Self{
        Self::open_filtered(near, "Open picture", "Pictures", extensions, cx)
    }
    pub fn open_filtered(near: Option<&Path>, title: &'static str, label: &'static str, extensions: &'static [&'static str], cx: &mut Cx) -> Self {
        Self::filtered_open(near,title,label,extensions,false,cx)
    }
    /// Filtered Open with the original bounded Ctrl-click multiselection.
    pub fn open_filtered_multi(near: Option<&Path>, title: &'static str, label: &'static str, extensions: &'static [&'static str], cx: &mut Cx) -> Self {
        Self::filtered_open(near,title,label,extensions,true,cx)
    }
    fn filtered_open(near: Option<&Path>, title: &'static str, label: &'static str, extensions: &'static [&'static str], multiple:bool, cx: &mut Cx) -> Self {
        let mut s = Self::new(Mode::Open, near, None, cx);
        s.title=title.into(); s.filter_name=label.into(); s.extensions=extensions.iter().map(|s|(*s).into()).collect(); s.txt=true; s.multiple=multiple; s.refilter(); s
    }
    pub fn save_filtered(near: Option<&Path>, suggested: Option<&Path>, title: &'static str, label: &'static str, extensions: &'static [&'static str], default_ext: &'static str, cx: &mut Cx) -> Self {
        let mut s = Self::new(Mode::Save, near, suggested, cx);
        s.title=title.into(); s.filter_name=label.into(); s.extensions=extensions.iter().map(|s|(*s).into()).collect(); s.default_ext=default_ext.into(); s.txt=true; s.multiple=false; s.refilter(); s
    }
    /// Folder-mode picker with an explicit source/destination action title.
    pub fn folder_with_title(near:Option<&Path>,title:&'static str,cx:&mut Cx)->Self{
        let mut picker=Self::new(Mode::Folder,near,None,cx);
        picker.title=title.into();
        picker
    }
    /// A restricted caller must not offer a Shell fallback when it can only accept local folders.
    pub fn local_only(mut self)->Self{self.allow_system=false;self}
    /// Restricted callers can lower (never raise) the shared multiselect bound.
    pub fn with_selection_limit(mut self,limit:usize)->Self{
        self.max_selection=self.max_selection.min(limit.clamp(1,MAX_SELECTION));
        self
    }
    /// Enable reviewed creation only when this picker selects a destination.
    pub fn with_new_folder(mut self)->Self{if self.mode!=Mode::Open{self.allow_new_folder=true;}self}
    fn folder_active(&self)->bool{self.folder_name.is_some()||self.folder_review.is_some()||self.folder_capture.is_some()||self.folder_create.is_some()}
    fn can_new_folder(&self)->bool{self.allow_new_folder&&!self.preview&&self.ready&&!self.loading()&&self.address.text.as_str()==self.dir.to_string_lossy().as_ref()}
    pub fn mode(&self)->Mode{self.mode}
    pub fn title(&self) -> &str { &self.title }
    /// Owned request data, with a caller-controlled list of file-type groups.
    /// The index is zero-based here (COM exposes it as one-based).
    pub fn compatibility(mode: Mode, directory: &Path, suggested: Option<&Path>, title: &str,
        groups: Vec<CompatFilter>, index: usize, extension: &str, multiple: bool, cx: &mut Cx) -> Self {
        let near=directory.join("WinRust-picker");
        let mut s=Self::new(mode,Some(&near),suggested,cx).local_only();
        s.title=title.to_owned();
        s.default_ext=extension.to_owned();s.compat_extension=extension.to_owned();
        s.multiple=mode==Mode::Open && multiple;
        s.allow_new_folder=false; // this adapter returns a path, never creates files/folders
        s.compat_groups=Some(if groups.is_empty(){vec![CompatFilter{label:"All files".into(),extensions:vec![]}]}else{groups});
        s.compat_index=index.min(s.compat_groups.as_ref().unwrap().len()-1);
        s.set_compat_filter();
        s
    }
    pub fn compatibility_index(&self)->usize { self.compat_index }
    fn set_compat_filter(&mut self){
        if let Some(group)=self.compat_groups.as_ref().and_then(|g|g.get(self.compat_index)){
            self.filter_name=group.label.clone();self.extensions=group.extensions.clone();self.txt=!self.extensions.is_empty();
            self.default_ext=if self.txt && !self.extensions.iter().any(|e|e.eq_ignore_ascii_case(&self.compat_extension)){
                self.extensions[0].clone()
            }else{self.compat_extension.clone()};
        }
        self.refilter();
    }
    fn navigate(&mut self, dir: PathBuf, cx: &mut Cx) {
        if self.preview {
            if dir == self.dir {
                self.address.set_text(&self.dir.to_string_lossy()); self.name.set_text("");
                self.entries = ["Forest.jpg", "Sunset.png", "notes.txt"].into_iter().map(|name| Entry { name: name.into(), dir: false, size: 0, modified: None }).collect();
                self.ready = true; self.error.clear(); self.refilter();
            } else { self.error = "The demo uses a sample folder only.".into(); }
            cx.invalidate(); return;
        }
        if self.places.is_empty() && self.places_rx.is_none() {
            let (tx, rx) = mpsc::channel();
            if std::thread::Builder::new().name("picker-places".into()).spawn(move || {
                let _ = tx.send(places());
            }).is_ok() {
                self.places_rx = Some(rx);
                cx.wake_in(50);
            }
        }
        if self.pending.is_some() { return; } // one bounded background scan at a time
        if !drive_path(&dir) {
            self.error = if self.allow_system{"Use the system dialog for network or virtual locations.".into()}else{"Choose an ordinary local drive folder.".into()};
            cx.invalidate(); return;
        }
        self.address.set_text(&dir.to_string_lossy());
        self.ready = false;
        self.chosen.clear(); self.entries.clear(); self.visible.clear(); self.thumbs.clear(); self.page = 0; self.drop_band();
        self.error.clear(); self.truncated = false;
        if self.mode == Mode::Open { self.name.set_text(""); }
        let (tx, rx) = mpsc::channel();
        match std::thread::Builder::new().name("winrust-picker".into()).spawn(move || { let _ = tx.send(read_listing(dir)); }) {
            Ok(_) => { self.pending = Some(rx); cx.wake_in(50); }
            Err(e) => { self.error = format!("Could not start folder scan: {e}"); }
        }
        cx.invalidate();
    }
    /// Caller keeps the wake timer armed until the scan has finished.
    pub fn loading(&self) -> bool { self.pending.is_some()||self.folder_capture.is_some()||self.folder_create.is_some() }
    pub fn poll(&mut self, cx: &mut Cx) {
        if let Some(rx) = &self.places_rx {
            match rx.try_recv() {
                Ok(items) => { self.places = items; self.places_rx = None; cx.invalidate(); }
                Err(TryRecvError::Empty) => cx.wake_in(50),
                Err(TryRecvError::Disconnected) => self.places_rx = None,
            }
        }
        if self.pending.is_some() { cx.wake_in(50); }
        if let Some(rx)=&self.folder_capture{
            match rx.try_recv(){
                Ok(result)=>{self.folder_capture=None;match result{Ok(target)=>{self.folder_review=Some(target);self.folder_fitted=false;cx.focus(FOLDER_CANCEL);},Err(e)=>{self.error=format!("Cannot review new folder: {e}");cx.focus(FOLDER_NAME);}}cx.invalidate();}
                Err(TryRecvError::Disconnected)=>{self.folder_capture=None;self.error="Folder review stopped.".into();cx.focus(FOLDER_NAME);cx.invalidate();}
                Err(TryRecvError::Empty)=>{}
            }
            return
        }
        if let Some(rx)=&self.folder_create{
            match rx.try_recv(){
                Ok(result)=>{self.folder_create=None;self.folder_review=None;self.folder_name=None;self.folder_fitted=false;match result{Ok(path)=>{self.navigate(path,cx);cx.focus(if self.mode==Mode::Save{NAME}else{ADDRESS});},Err(e)=>{self.error=format!("Cannot confirm new folder: {e}");cx.focus(ADDRESS);}}cx.invalidate();}
                Err(TryRecvError::Disconnected)=>{self.folder_create=None;self.folder_review=None;self.folder_name=None;self.folder_fitted=false;self.error="Folder creation worker stopped. Inspect the current directory before retrying.".into();cx.invalidate();}
                Err(TryRecvError::Empty)=>{}
            }
            return
        }
        let Some(rx) = &self.pending else { return };
        let result = match rx.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(io::Error::other("Folder scan stopped.")),
        };
        self.pending = None;
        match result {
            Ok(list) => {
                let back = std::mem::take(&mut self.going_back);
                if back { self.history.pop(); }
                else if list.dir != self.dir {
                    self.history.push(self.dir.clone());
                    if self.history.len() > MAX_HISTORY { self.history.remove(0); }
                }
                self.dir = list.dir;
                self.address.set_text(&self.dir.to_string_lossy());
                self.entries = list.entries; self.truncated = list.truncated; self.ready = true;
                sort_entries(&mut self.entries, self.sort, self.descending);
                self.refilter();
            }
            Err(e) => { self.going_back = false; self.error = format!("Cannot read this folder: {e}"); }
        }
        cx.invalidate();
    }
    fn refilter(&mut self) {
        self.visible = self.entries.iter().enumerate().filter_map(|(i, e)|
            (e.dir || (self.mode != Mode::Folder && (!self.txt || Path::new(&e.name).extension().is_some_and(|ext|self.extensions.iter().any(|n|ext.eq_ignore_ascii_case(n)))))).then_some(i)).collect();
        self.chosen.clear();
        self.page = 0;
        self.drop_band();
    }
    fn pages(&self) -> usize { self.visible.len().div_ceil(self.rows.max(1)).max(1) }
    fn select(&mut self, i: usize, ctrl: bool, cx: &mut Cx) {
        let Some(e) = self.entries.get(i) else { return };
        if e.dir {
            let dir = self.dir.join(&e.name);
            self.navigate(dir, cx);
            return;
        }
        if self.mode == Mode::Folder { return; }
        if self.mode == Mode::Open && self.multiple && ctrl {
            if let Some(at) = self.chosen.iter().position(|&n| n == i) { self.chosen.remove(at); }
            else if self.chosen.len() < self.max_selection { self.chosen.push(i); }
            else { self.error = format!("Select at most {} files.",self.max_selection); return; }
        } else { self.chosen = vec![i]; }
        if self.chosen.len() == 1 { self.name.set_text(&self.entries[self.chosen[0]].name.to_string_lossy()); }
        else { self.name.set_text(""); }
        self.error.clear();
    }
    fn accept(&mut self) -> Option<Choice> {
        if self.folder_active(){return None}
        if !self.ready { self.error = "Choose a readable folder first.".into(); return None; }
        if self.address.text.as_str() != self.dir.to_string_lossy().as_ref() {
            self.error = "Use Go to navigate to the folder before confirming.".into(); return None;
        }
        if self.mode == Mode::Folder { return Some(Choice::Folder(self.dir.clone())); }
        if self.chosen.len()>self.max_selection {self.error=format!("Select at most {} files.",self.max_selection);return None;}
        if !self.chosen.is_empty() {
            let paths: Vec<_> = self.chosen.iter().map(|&i| self.dir.join(&self.entries[i].name)).collect();
            return Some(match self.mode {
                Mode::Open => Choice::Open(paths),
                Mode::Save => Choice::Save(paths[0].clone()),
                Mode::Folder => unreachable!(),
            });
        }
        let Some(name) = leaf(&self.name.text, (self.mode == Mode::Save && !self.default_ext.is_empty() && (self.txt || self.compat_groups.is_some())).then_some(self.default_ext.as_str())) else {
            self.error = "Enter a valid file name (not a path).".into(); return None;
        };
        let path = self.dir.join(name);
        let existing = self.mode != Mode::Open || if self.preview { self.entries.iter().any(|e| !e.dir && path.file_name() == Some(e.name.as_os_str())) } else { fs::symlink_metadata(&path).is_ok_and(|m|m.is_file()) };
        if self.mode == Mode::Open && !existing {
            self.error = "Choose an existing file.".into(); return None;
        }
        Some(match self.mode {
            Mode::Open => Choice::Open(vec![path]),
            Mode::Save => Choice::Save(path),
            Mode::Folder => unreachable!(),
        })
    }
    fn begin_folder(&mut self,cx:&mut Cx){
        if !self.can_new_folder()||self.folder_active(){return}
        self.error.clear();self.folder_name=Some(TextField::new());self.folder_fitted=false;cx.focus(FOLDER_NAME);cx.invalidate();
    }
    fn review_folder(&mut self,cx:&mut Cx){
        if self.preview||!self.allow_new_folder||self.folder_review.is_some()||self.folder_capture.is_some()||self.folder_create.is_some(){return}
        let Some(name)=self.folder_name.as_ref().map(|field|field.text.clone())else{return};
        if !valid_leaf(&name){self.error="Enter a valid folder name, not a path.".into();cx.invalidate();return}
        let parent=self.dir.clone();let(tx,rx)=mpsc::channel();
        self.error.clear();
        if std::thread::Builder::new().name("winrust-folder-review".into()).spawn(move||{let _=tx.send(winrust_common::guarded_save::FolderTarget::capture(&parent,&name));}).is_ok(){self.folder_capture=Some(rx);cx.wake_in(50);}
        else{self.error="Could not start folder review.".into();}
        cx.invalidate();
    }
    fn create_folder(&mut self,cx:&mut Cx){
        if self.preview||!self.allow_new_folder||!self.folder_fitted||self.folder_create.is_some(){return}
        let Some(target)=self.folder_review.take()else{return};
        self.folder_fitted=false;let(tx,rx)=mpsc::channel();
        if std::thread::Builder::new().name("winrust-folder-create".into()).spawn(move||{let _=tx.send(target.create());}).is_ok(){self.folder_create=Some(rx);cx.wake_in(50);}
        else{self.error="Could not start directory creation.".into();self.folder_name=None;cx.focus(ADDRESS);}
        cx.invalidate();
    }
    fn cancel_folder(&mut self,cx:&mut Cx){
        if self.folder_create.is_some(){return}
        self.folder_name=None;self.folder_review=None;self.folder_capture=None;self.folder_fitted=false;self.error.clear();cx.focus(ADDRESS);cx.invalidate();
    }
    fn field(&mut self, id: Id) -> Option<&mut TextField> {
        if self.folder_active(){return if id==FOLDER_NAME&&self.folder_review.is_none()&&self.folder_capture.is_none()&&self.folder_create.is_none(){self.folder_name.as_mut()}else{None}}
        match id { ADDRESS => Some(&mut self.address), NAME if self.mode != Mode::Folder => Some(&mut self.name), _ => None }
    }
    fn drop_band(&mut self) { self.band_from = None; self.band = None; }
    fn band_to(&mut self, x: f32, y: f32) {
        if let Some(band) = self.band.as_mut() {
            band.moved(x, y);
        } else if let Some((px, py, ctrl, shift, before)) = &self.band_from {
            if !drag_threshold(x - px, y - py) { return }
            let start = self.page * self.rows;
            let on_page: BTreeSet<usize> = self.visible.iter().skip(start).take(self.rows).enumerate()
                .filter_map(|(k, i)| before.contains(i).then_some(k)).collect();
            self.band = Some(Band::new(self.list_area, 0.0, (*px, *py), (x, y), &on_page, *ctrl, *shift));
            self.banded = true;
        }
        self.band_select();
    }
    /// What the box covers on this page. Ctrl and Shift keep what was picked on other pages; folders are never picked.
    fn band_select(&mut self) {
        let (Some(band), Some((_, _, ctrl, shift, before))) = (&self.band, &self.band_from) else { return };
        let page: Vec<usize> = self.visible.iter().skip(self.page * self.rows).take(self.rows).copied().collect();
        let width = self.list_area.w;
        let (cols, grid) = (self.cols, self.grid);
        let covered = band.select(self.list_area, 0.0, page.len(), |k| cell(k, cols, grid, width));
        let mut chosen: Vec<usize> = if *ctrl || *shift { before.iter().copied().filter(|i| !page.contains(i)).collect() } else { Vec::new() };
        chosen.extend(covered.iter().map(|&k| page[k]).filter(|&i| !self.entries[i].dir));
        self.error = if chosen.len() > self.max_selection { format!("Select at most {} files.", self.max_selection) } else { String::new() };
        chosen.truncate(self.max_selection);
        self.chosen = chosen;
        if self.chosen.len() == 1 { self.name.set_text(&self.entries[self.chosen[0]].name.to_string_lossy()); }
        else { self.name.set_text(""); }
    }
    pub fn down(&mut self, id: Id, x: f32, cx: &mut Cx) {
        self.drop_band();
        self.banded = false;
        if self.mode == Mode::Open && self.multiple && !self.folder_active() {
            let row = id >= FIRST && (id - FIRST) < self.rows as Id;
            if let Some((_, y)) = cx.pointer {
                if self.list_area.contains(x, y) && (id == BACKDROP || row && x >= self.band_edge) {
                    self.band_from = Some((x, y, cx.mods.ctrl, cx.mods.shift, self.chosen.clone()));
                }
            }
        }
        if let Some(f) = self.field(id) { f.mouse_down(x, cx.mods.shift, now_ms()); cx.invalidate(); }
    }
    pub fn drag(&mut self, id: Id, x: f32, cx: &mut Cx) {
        if self.band_from.is_some() {
            if let Some((_, y)) = cx.pointer { self.band_to(x, y); cx.invalidate(); }
            return;
        }
        if let Some(f) = self.field(id) { f.mouse_drag(x, now_ms()); cx.invalidate(); }
    }
    pub fn release(&mut self, id: Id) { self.drop_band(); if let Some(f) = self.field(id) { f.mouse_up(); } }
    pub fn text(&mut self, value: &str, cx: &mut Cx) {
        if let Some(id) = cx.focus {
            if let Some(f) = self.field(id) { field::text(f, value, now_ms()); }
            if id == NAME { self.chosen.clear(); }
        }
        cx.invalidate();
    }
    pub fn click(&mut self, id: Id, b: Button, cx: &mut Cx) -> Option<Choice> {
        if b != Button::Left { return None; }
        if self.banded && (id == BACKDROP || id >= FIRST && (id - FIRST) < self.rows as Id) { return None; }
        if self.folder_active(){
            match id{FOLDER_CANCEL=>self.cancel_folder(cx),FOLDER_REVIEW if self.folder_review.is_none()=>self.review_folder(cx),FOLDER_CREATE=>self.create_folder(cx),_=>{}}
            return None
        }
        let result = match id {
            SIDE_PREV => { self.side_page = self.side_page.saturating_sub(1); None }
            SIDE_NEXT => { self.side_page = (self.side_page + 1).min(self.side_pages - 1); None }
            i if (PLACE..PLACE+117).contains(&i) => {
                if let Some(place) = self.places.get((i-PLACE) as usize) {
                    self.navigate(place.path.clone(), cx);
                }
                None
            }
            NEW_FOLDER=>{self.begin_folder(cx);None},
            CANCEL => Some(Choice::Cancel),
            SYSTEM if self.allow_system => Some(Choice::System),
            GO => { self.navigate(PathBuf::from(self.address.text.trim()), cx); None }
            HOME => { let dir = if self.preview { self.dir.clone() } else { home() }; self.navigate(dir, cx); None }
            BACK => {
                if self.pending.is_none() { if let Some(p) = self.history.last().cloned() { self.going_back = true; self.navigate(p, cx); } }
                None
            }
            SORT_NAME | SORT_SIZE | SORT_MODIFIED => {
                let by = match id { SORT_SIZE => SortBy::Size, SORT_MODIFIED => SortBy::Modified, _ => SortBy::Name };
                self.descending = self.sort == by && !self.descending;
                self.sort = by;
                sort_entries(&mut self.entries, by, self.descending);
                self.refilter();
                None
            }
            UP => { if let Some(p) = self.dir.parent().map(Path::to_owned) { self.navigate(p, cx); } None }
            FILTER if self.mode != Mode::Folder => {
                if let Some(groups)=&self.compat_groups{
                    self.compat_index=(self.compat_index+1)%groups.len();
                    self.set_compat_filter();
                }else{self.txt = !self.txt; self.refilter();}
                None
            }
            VIEW => {
                // keep the first file of this page in sight
                let first = self.page * self.rows;
                self.grid = !self.grid;
                self.drop_band();
                // demo pickers never touch the machine
                if !self.preview { winrust_common::reg::set_dword(&pref_key(), GRID_PREF, self.grid as u32); }
                self.page = first / self.rows.max(1);
                None
            }
            PREV => { self.page = self.page.saturating_sub(1); None }
            NEXT => { self.page = (self.page + 1).min(self.pages() - 1); None }
            ACCEPT => self.accept(),
            i if i >= FIRST && (i - FIRST) < self.rows as Id => {
                if let Some(&n) = self.visible.get(self.page * self.rows + (i - FIRST) as usize) {
                    self.select(n, cx.mods.ctrl, cx);
                }
                None
            }
            _ => None,
        };
        cx.invalidate();
        result
    }
    pub fn key(&mut self, vk: u32, mods: Mods, cx: &mut Cx) -> (bool, Option<Choice>) {
        if self.folder_active(){
            if vk==0x1b{self.cancel_folder(cx);return (true,None)}
            if cx.focus==Some(FOLDER_NAME){if let Some(field)=self.field(FOLDER_NAME){let ev=field::key(field,cx,vk,mods,now_ms());if ev==Ev::Enter{self.review_folder(cx);}cx.invalidate();return (ev.used(),None)}}
            if vk==0x0d&&self.folder_review.is_some(){if cx.focus==Some(FOLDER_CREATE){self.create_folder(cx)}else if cx.focus==Some(FOLDER_CANCEL){self.cancel_folder(cx)}return (true,None)}
            if self.folder_capture.is_some()||self.folder_create.is_some(){return (true,None)}
            return (false,None)
        }
        if vk == 0x1b && self.band.is_some() {
            if let Some((.., before)) = self.band_from.take() { self.chosen = before; }
            self.band = None;
            cx.invalidate();
            return (true, None);
        }
        self.banded = false;
        if vk == 0x1b { return (true, Some(Choice::Cancel)); }
        if let Some(id) = cx.focus {
            if let Some(f) = self.field(id) {
                let ev = field::key(f, cx, vk, mods, now_ms());
                if ev == Ev::Edited && id == NAME { self.chosen.clear(); }
                cx.invalidate();
                if ev == Ev::Enter {
                    return (true, self.click(if id == ADDRESS { GO } else { ACCEPT }, Button::Left, cx));
                }
                return (ev.used(), None);
            }
        }
        // Tab and Enter/Space on buttons use the host's normal focus order.
        (false, None)
    }
    pub fn wheel(&mut self, dy: f32, cx: &mut Cx) {
        if self.folder_active(){return}
        self.drop_band();
        if dy > 0.0 { self.page = self.page.saturating_sub(1); }
        if dy < 0.0 { self.page = (self.page + 1).min(self.pages() - 1); }
        cx.invalidate();
    }
    /// Draws only into this application's content area. The caller retains its
    /// own caption; no duplicate window, transparent snapshot or shell hook.
    fn sidebar(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, r: Rect) {
        c.fill(r, 0.0, ex::SIDE);
        let full = ((r.h - 44.0) / 24.0).floor().max(1.0) as usize;
        let capacity = if self.places.len() <= full { full } else {
            ((r.h - 72.0) / 24.0).floor().max(1.0) as usize
        };
        self.side_pages = self.places.len().div_ceil(capacity).max(1);
        self.side_page = self.side_page.min(self.side_pages - 1);
        let start = self.side_page * capacity;
        let mut y = r.y;
        let mut drives = None;
        for (i, item) in self.places.iter().enumerate().skip(start).take(capacity) {
            let disk = matches!(item.icon, IconKind::Drive(_));
            if drives != Some(disk) {
                c.text_fit(if disk { "This PC" } else { "Quick access" },
                    Rect::new(r.x+10.0,y,r.w-14.0,22.0), Font::new(11.0,600),ex::T2,Align::Start);
                y += 22.0;
                drives = Some(disk);
            }
            let row = Rect::new(r.x+4.0,y,r.w-8.0,23.0);
            let hot = f.focusable(PLACE+i as Id,row);
            f.hand();
            f.tip(item.path.display().to_string());
            let active = self.dir.as_os_str().eq_ignore_ascii_case(item.path.as_os_str())
                || (disk && self.dir.starts_with(&item.path));
            c.fill(row,4.0,if active { ex::accent().alpha(0.16) } else { ex::ink(0.06*hot.hover) });
            if hot.focus { c.ring(row,4.0,1.0,ex::accent()); }
            let glyph = match item.icon {
                IconKind::Drive(kind) => ex::drive_glyph(kind),
                other => ex::place_glyph(other),
            };
            c.icon(glyph,(row.x+13.0,row.cy()),15.0,1.8,if active {ex::accent()} else {ex::T3},0.0);
            if let Some(percent) = item.used {
                let track = Rect::new(row.x+26.0,y+20.0,row.w-34.0,2.0);
                c.fill(track,1.0,ex::ink(0.12));
                if percent > 0 {
                    c.fill(Rect::new(track.x,track.y,track.w*percent as f32/100.0,track.h),1.0,ex::bar_colour(percent));
                }
            }
            c.text_fit(&item.label,Rect::new(row.x+26.0,y,row.w-30.0,if disk {19.0} else {23.0}),ex::SMALL,if active {ex::T1} else {ex::T2},Align::Start);
            y += 24.0;
        }
        if self.side_pages > 1 {
            let bottom = r.y+r.h-26.0;
            if self.side_page > 0 { button(c,f,SIDE_PREV,Rect::new(r.x+3.0,bottom,30.0,24.0),"‹",Kind::Quiet); }
            if self.side_page+1 < self.side_pages { button(c,f,SIDE_NEXT,Rect::new(r.x+r.w-33.0,bottom,30.0,24.0),"›",Kind::Quiet); }
            c.text_fit(&format!("{}/{}",self.side_page+1,self.side_pages),Rect::new(r.x+33.0,bottom,r.w-66.0,24.0),ex::SMALL,ex::T2,Align::Center);
        }
    }

    pub fn draw(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, area: Rect) {
        let (x, y, w, h) = (area.x, area.y, area.w, area.h);
        c.fill(area, 0.0, ex::WIN);
        if self.folder_active(){
            c.text_fit("New folder",Rect::new(x+16.0,y+4.0,w-32.0,30.0),Font::new(15.0,600),look::T1,Align::Start);
            if self.folder_create.is_some()||self.folder_capture.is_some(){
                c.text_fit(if self.folder_create.is_some(){"Creating and verifying the new folder…"}else{"Checking the destination folder…"},Rect::new(x+16.0,y+52.0,w-32.0,36.0),look::BODY,look::T1,Align::Start);
            }else if let Some(target)=&self.folder_review{
                let value=target.path().display().to_string();let font=Font::new(13.0,400);
                self.folder_fitted=w>=300.0&&h>=210.0&&c.measure(&value,font)<=w-32.0;
                c.text_fit("Create this exact new directory:",Rect::new(x+16.0,y+52.0,w-32.0,24.0),look::BODY,look::T2,Align::Start);
                c.text_fit(&value,Rect::new(x+16.0,y+80.0,w-32.0,36.0),font,look::T1,Align::Start);
                c.text_fit(if self.folder_fitted{"Existing files or folders are never replaced."}else{"Enlarge the window to review the complete path."},Rect::new(x+16.0,y+120.0,w-32.0,24.0),look::BODY,look::T2,Align::Start);
                if self.folder_fitted{button(c,f,FOLDER_CREATE,Rect::new(x+w-124.0,y+h-39.0,112.0,30.0),"Create folder",Kind::Accent);}
            }else if let Some(name)=self.folder_name.as_mut(){
                c.text_fit(&self.dir.to_string_lossy(),Rect::new(x+16.0,y+44.0,w-32.0,30.0),look::BODY,look::T2,Align::Start);
                field::field(c,f,FOLDER_NAME,Rect::new(x+16.0,y+80.0,w-32.0,34.0),name,"Folder name");
                c.text_fit(&self.error,Rect::new(x+16.0,y+120.0,w-32.0,26.0),look::BODY,look::RED,Align::Start);
                if h>=210.0{button(c,f,FOLDER_REVIEW,Rect::new(x+w-124.0,y+h-39.0,112.0,30.0),"Review",Kind::Accent);}
            }
            if self.folder_create.is_none(){button(c,f,FOLDER_CANCEL,Rect::new(x+12.0,y+h-39.0,80.0,30.0),"Cancel",Kind::Quiet);}
            return
        }
        c.fill(Rect::new(x,y,w,76.0),0.0,ex::BAR);
        let create=self.can_new_folder();
        c.text_fit(self.title(), Rect::new(x+16.0,y+4.0,w-if create{212.0}else{104.0},30.0), Font::new(15.0,600),look::T1,Align::Start);
        button(c,f,VIEW,Rect::new(x+w-if create{190.0}else{82.0},y+4.0,64.0,30.0),if self.grid{"List"}else{"Grid"},Kind::Quiet);
        if create{button(c,f,NEW_FOLDER,Rect::new(x+w-122.0,y+4.0,110.0,30.0),"New folder",Kind::Quiet);}
        let back = if self.history.is_empty() { 0.0 } else { 50.0 };
        if back > 0.0 { button(c,f,BACK,Rect::new(x+12.0,y+40.0,46.0,30.0),"Back",Kind::Quiet); }
        button(c,f,HOME,Rect::new(x+12.0+back,y+40.0,54.0,30.0),"Home",Kind::Quiet);
        button(c,f,UP,Rect::new(x+70.0+back,y+40.0,36.0,30.0),"Up",Kind::Quiet);
        field::field(c,f,ADDRESS,Rect::new(x+112.0+back,y+40.0,(w-182.0-back).max(1.0),30.0),&mut self.address,"Folder path");
        button(c,f,GO,Rect::new(x+w-64.0,y+40.0,52.0,30.0),"Go",Kind::Quiet);
        let foot = y+h-103.0;
        let body = (foot-y-76.0).max(0.0);
        let side = side_width(w,body);
        if side > 0.0 { self.sidebar(c,f,Rect::new(x,y+76.0,side,body)); }
        let left = x+side;
        let width = w-side;
        let header = if body >= 84.0 { 24.0 } else { 0.0 };
        let row_top = y+76.0+header;
        let details = width >= 360.0;
        let columns = width >= 540.0;
        // Right-hand columns, measured from the right edge: Modified, Type, Size.
        let (modified_x, type_x, size_x) = if columns { (left+width-260.0, left+width-142.0, left+width-76.0) }
            else { (0.0, left+width-104.0, 0.0) };
        if header > 0.0 {
            c.fill(Rect::new(left,y+76.0,width,header),0.0,ex::SIDE);
            let arrow = if self.descending { " ↓" } else { " ↑" };
            let heading = |c: &mut Canvas<'_>, f: &mut Frame<'_>, id: Id, text: &str, by: SortBy, r: Rect| {
                let hot = f.focusable(id, r);
                f.hand();
                c.fill(r, 4.0, ex::ink(0.06*hot.hover));
                let label = if self.sort == by { format!("{text}{arrow}") } else { text.to_owned() };
                c.text_fit(&label, r, ex::SMALL, ex::T2, Align::Start);
            };
            let name_end = if columns { modified_x } else if details { type_x } else { left+width };
            heading(c,f,SORT_NAME,"Name",SortBy::Name,Rect::new(left+36.0,y+76.0,(name_end-left-42.0).max(1.0),header));
            if columns {
                heading(c,f,SORT_MODIFIED,"Modified",SortBy::Modified,Rect::new(modified_x,y+76.0,112.0,header));
                heading(c,f,SORT_SIZE,"Size",SortBy::Size,Rect::new(size_x,y+76.0,68.0,header));
            }
            if details { c.text_fit("Type",Rect::new(type_x,y+76.0,62.0,header),ex::SMALL,ex::T2,Align::Start); }
        }
        let space = foot-row_top-28.0;
        let grid = self.grid;
        self.cols = if grid { (((width-8.0)/CELL_W).floor().max(1.0) as usize).min(50) } else { 1 };
        // `rows` is the number of entries on a page; their ids stay below the sidebar's
        self.rows = if grid { ((space/CELL_H).floor().max(1.0) as usize * self.cols).min(50) }
            else { ((space/26.0).floor().max(1.0) as usize).min(50) };
        self.page = self.page.min(self.pages()-1);
        c.fill(Rect::new(x,foot,w,103.0),0.0,ex::BAR);
        if self.loading() || !self.ready || self.visible.is_empty() {
            let message = if self.loading() { "Reading folder…" } else if !self.ready { "Folder unavailable" } else { "No matching files" };
            c.text_fit(message,Rect::new(left+12.0,row_top,width-24.0,26.0),look::BODY,look::T2,Align::Start);
        }
        self.list_area = Rect::new(left,row_top,width,(foot-27.0-row_top).max(0.0));
        self.band_edge = if grid { f32::MAX } else if columns { modified_x } else if details { type_x } else { f32::MAX };
        if self.mode == Mode::Open && self.multiple { f.item(BACKDROP, self.list_area); }
        let cols = self.cols;
        let mut decoded = 0;
        let mut waiting = false;
        for (n, &i) in self.visible.iter().skip(self.page*self.rows).take(self.rows).enumerate() {
            let e = &self.entries[i];
            let at = cell(n,cols,grid,width);
            let r = Rect::new(left+at.x,row_top+at.y,at.w,at.h);
            let hot = f.focusable(FIRST+n as Id,r);
            f.hand();
            let selected = self.chosen.contains(&i);
            c.fill(r,6.0,if selected { look::accent().alpha(0.20) } else { look::T1.alpha(0.055*hot.hover) });
            if hot.focus || selected { c.ring(r,6.0,1.0,look::accent()); }
            let name = e.name.to_string_lossy();
            let icon = if e.dir { IconKind::Folder(None) } else { IconKind::File(ex::ext_of(&name)) };
            if grid {
                let frame = Rect::new(r.cx()-THUMB_W/2.0,r.y+6.0,THUMB_W,THUMB_H);
                if !e.dir && !self.preview && has_thumbnail(&e.name) {
                    if self.thumbs.get(&e.name).and_then(Option::as_ref).is_some_and(|p| c.picture_stale(p)) { self.thumbs.remove(&e.name); }
                    if !self.thumbs.contains_key(&e.name) {
                        if decoded < THUMBS_PER_FRAME {
                            decoded += 1;
                            let path = self.dir.join(&e.name);
                            let picture = path.to_str().filter(|_| may_decode(&path)).and_then(|p| c.image(p,THUMB_W,THUMB_H));
                            self.thumbs.insert(e.name.clone(),picture);
                        } else { waiting = true; }
                    }
                }
                match self.thumbs.get(&e.name).and_then(Option::as_ref) {
                    Some(picture) => c.picture_cover(picture,frame,4.0,1.0),
                    None => ex::icon(c,icon,(frame.cx(),frame.cy()),48.0,1.5,false),
                }
                f.tip(name.to_string());
                c.text_fit(&name,Rect::new(r.x+4.0,r.y+66.0,r.w-8.0,22.0),ex::SMALL,ex::T1,Align::Center);
                continue;
            }
            ex::icon(c,icon,(r.x+16.0,r.cy()),18.0,1.5,false);
            f.tip(name.to_string());
            let reserve = if columns { 300.0 } else if details { 144.0 } else { 40.0 };
            c.text_fit(&name,Rect::new(r.x+32.0,r.y,r.w-reserve,r.h),ex::BODY,ex::T1,Align::Start);
            if details {
                let kind = if e.dir { "Folder".to_owned() } else {
                    Path::new(&e.name).extension().map_or_else(|| "File".into(), |ext| format!("{} file",ext.to_string_lossy().to_ascii_uppercase()))
                };
                let kind_width = if columns { 62.0 } else { 96.0 };
                c.text_fit(&kind,Rect::new(type_x,r.y,kind_width,r.h),ex::SMALL,ex::T2,Align::Start);
            }
            if columns {
                c.text_fit(&date_text(e.modified),Rect::new(modified_x,r.y,112.0,r.h),ex::SMALL,ex::T3,Align::Start);
                if !e.dir { c.text_fit(&size_text(e.size),Rect::new(size_x,r.y,68.0,r.h),ex::SMALL,ex::T3,Align::Start); }
            }
        }
        // the remaining thumbnails follow in the next frames
        if waiting { f.due(now_ms()); }
        if let Some(band) = &self.band { band.draw(c, self.list_area, 0.0); }
        let py=foot-27.0;
        if self.page > 0 { button(c,f,PREV,Rect::new(left+6.0,py,74.0,24.0),"Previous",Kind::Quiet); }
        if self.page+1 < self.pages() { button(c,f,NEXT,Rect::new(x+w-88.0,py,72.0,24.0),"Next",Kind::Quiet); }
        let detail=if self.truncated { " · limited list" } else { "" };
        c.text_fit(&format!("{} / {} · {} selected{detail}",self.page+1,self.pages(),self.chosen.len()),Rect::new(left+82.0,py,width-170.0,24.0),Font::new(11.0,400),look::T2,Align::Center);
        if self.mode != Mode::Folder {
            let filter_width = (w*0.32).clamp(100.0,245.0);
            field::field(c,f,NAME,Rect::new(x+12.0,foot+5.0,w-30.0-filter_width,30.0),&mut self.name,"File name");
            let caption=filter_caption(if self.txt || self.compat_groups.is_some() {self.filter_name.as_str()}else{"All files"},((filter_width-24.0)/7.5) as usize);
            button(c,f,FILTER,Rect::new(x+w-12.0-filter_width,foot+5.0,filter_width,30.0),&caption,Kind::Quiet);
        } else {
            c.text_fit(&self.dir.to_string_lossy(),Rect::new(x+12.0,foot+5.0,w-24.0,30.0),look::BODY,look::T2,Align::Start);
        }
        let multi_hint=format!("Ctrl-click or drag a box to select up to {} files.",self.max_selection);
        let message=if !self.error.is_empty(){self.error.as_str()}else if self.mode==Mode::Open && self.multiple {multi_hint.as_str()}else{""};
        c.text_fit(message,Rect::new(x+12.0,foot+36.0,w-24.0,24.0),Font::new(11.0,400),if self.error.is_empty(){look::T2}else{look::RED},Align::Start);
        if self.allow_system{button(c,f,SYSTEM,Rect::new(x+12.0,y+h-39.0,(w-216.0).clamp(1.0,134.0),30.0),if self.mode==Mode::Folder{"System (pick file)"}else{"System dialog…"},Kind::Quiet);}
        button(c,f,CANCEL,Rect::new(x+w-198.0,y+h-39.0,80.0,30.0),"Cancel",Kind::Quiet);
        button(c,f,ACCEPT,Rect::new(x+w-110.0,y+h-39.0,98.0,30.0),match self.mode {Mode::Open=>"Open",Mode::Save=>"Save",Mode::Folder=>"Select"},Kind::Accent);
    }
}

#[cfg(test)]
#[test]
fn demo_picture_picker_never_scans_the_filesystem() {
    let mut cx = Cx::default();
    let mut p = Picker::preview_images("Choose wallpaper", "Pictures", &["jpg", "png"], &mut cx);
    assert!(!p.loading());
    assert!(p.places_rx.is_none());
    assert_eq!(p.visible.len(), 2);
    assert!(p.click(PLACE, Button::Left, &mut cx).is_none());
    assert!(p.places_rx.is_none());
    assert!(p.click(FIRST, Button::Left, &mut cx).is_none());
    assert_eq!(p.click(ACCEPT, Button::Left, &mut cx), Some(Choice::Open(vec![PathBuf::from(r"C:\Pictures\Forest.jpg")])));
    p.navigate(PathBuf::from(r"C:\Windows"), &mut cx);
    assert!(!p.loading());
    let _ = p.click(HOME, Button::Left, &mut cx);
    assert!(!p.loading());
    assert!(p.places_rx.is_none());
    assert_eq!(p.visible.len(), 2);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grid_cells_wrap_and_never_overlap() {
        let a = cell(0, 3, true, 400.0);
        let b = cell(1, 3, true, 400.0);
        let d = cell(3, 3, true, 400.0);
        assert!(a.x + a.w <= b.x && a.y == b.y);
        assert!(a.x == d.x && a.y + a.h <= d.y);
        assert_eq!(cell(2, 1, false, 400.0).y, 52.0);
        assert!(has_thumbnail(std::ffi::OsStr::new("a.JPEG")));
        assert!(!has_thumbnail(std::ffi::OsStr::new("a.txt")));
    }
    #[test]
    fn strict_paths_and_leaf_names() {
        assert!(drive_path(Path::new(r"C:\Users")));
        assert!(!drive_path(Path::new(r"C:relative")));
        assert!(!drive_path(Path::new(r"\\server\share")));
        assert!(!drive_path(Path::new(r"\\.\PhysicalDrive0")));
        for n in ["", ".", "..", "x:y", "a\\b", "a/b", "a.", "a ", "NUL.txt", "COM1", "LPT².txt", "CON .txt"] {
            assert!(!valid_leaf(n), "{n}");
        }
        assert_eq!(leaf("Hello",Some("txt")),Some(PathBuf::from("Hello.txt")));
        assert_eq!(leaf("Makefile",None),Some(PathBuf::from("Makefile")));
        assert_eq!(leaf("hello.log",Some("txt")),Some(PathBuf::from("hello.log")));
        assert_eq!(leaf("backup",Some("reg")),Some(PathBuf::from("backup.reg")));
    }
    #[test]
    fn listing_directories_before_files_and_preserves_unicode() {
        let dir=std::env::temp_dir().join(format!("wr-picker-{}",std::process::id()));
        let _=fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("Folder")).unwrap();
        fs::write(dir.join("日本語.txt"),b"x").unwrap();
        fs::write(dir.join("data.bin"),b"x").unwrap();
        let list=read_listing(dir.clone()).unwrap();
        assert_eq!(list.entries.len(),3);
        assert!(list.entries[0].dir);
        assert!(list.entries.iter().any(|e| e.name=="日本語.txt"));
        assert!(text_file(std::ffi::OsStr::new("example.TXT")));
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn a_long_type_label_is_shortened_to_fit_its_button(){
        assert_eq!(filter_caption("Text (*.txt)",20),"Text (*.txt)");
        assert_eq!(filter_caption("All Supported Types (*.mp4;*.mov;*.mpv;*.vob;*.asf;*.wtv)",24),"All Supported Types");
        assert_eq!(filter_caption("An extremely long name of a type (*.x)",10),"An extrem…");
    }
    #[test]
    fn image_open_filters_supported_extensions_and_stays_single_selection() {
        let dir=std::env::temp_dir().join(format!("wr-picker-image-{}",std::process::id()));
        let _=fs::remove_dir_all(&dir);fs::create_dir_all(&dir).unwrap();
        for n in ["a.JPG","b.png","c.txt"]{fs::write(dir.join(n),b"x").unwrap();}
        let near=dir.join("a.JPG");
        let mut cx=Cx::default();
        let mut p=Picker::open_images(Some(&near),&["jpg","png"],&mut cx);
        for _ in 0..200{
            p.poll(&mut cx);
            if !p.loading(){break}
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(p.ready);
        assert_eq!(p.visible.len(),2);
        p.select(0,false,&mut cx);p.select(1,true,&mut cx);
        assert_eq!(p.accept(),Some(Choice::Open(vec![dir.join("b.png")])));
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn video_filter_keeps_ctrl_multiselection(){
        let dir=std::env::temp_dir().join(format!("wr-picker-video-{}",std::process::id()));
        let _=fs::remove_dir_all(&dir);fs::create_dir_all(&dir).unwrap();
        for n in ["a.MP4","b.mkv","c.srt"]{fs::write(dir.join(n),b"x").unwrap();}
        let near=dir.join("a.MP4");
        let mut cx=Cx::default();
        let mut p=Picker::open_filtered_multi(Some(&near),"Open videos","Videos",&["mp4","mkv"],&mut cx);
        for _ in 0..200{
            p.poll(&mut cx);
            if !p.loading(){break}
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(p.ready);assert_eq!(p.visible.len(),2);
        p.select(0,false,&mut cx);p.select(1,true,&mut cx);
        assert_eq!(p.accept(),Some(Choice::Open(vec![dir.join("a.MP4"),dir.join("b.mkv")])));
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn restricted_multiselect_never_accepts_more_than_its_limit(){
        let mut cx=Cx::default();
        let mut p=Picker::preview_images("Open files","Pictures",&["jpg","png","txt"],&mut cx).with_selection_limit(2);
        p.multiple=true;
        assert_eq!(p.visible.len(),3);
        p.select(0,false,&mut cx);
        p.select(1,true,&mut cx);
        p.select(2,true,&mut cx);
        assert_eq!(p.chosen.len(),2);
        assert!(p.error.contains("at most 2"));
        assert!(matches!(p.accept(),Some(Choice::Open(paths)) if paths.len()==2));
        p.select(0,true,&mut cx);p.select(2,true,&mut cx);
        assert_eq!(p.chosen.len(),2);
        p.chosen.push(0); // even a stale model cannot bypass accept()
        assert!(p.accept().is_none());
    }
    #[test]
    fn dragging_a_box_picks_the_rows_it_crosses() {
        let mut cx = Cx::default();
        let mut p = Picker::preview_images("Open files", "Pictures", &["jpg", "png", "txt"], &mut cx);
        p.multiple = true;
        p.rows = 10;
        p.list_area = Rect::new(100.0, 100.0, 400.0, 260.0);
        p.band_edge = 300.0;
        let drag = |p: &mut Picker, cx: &mut Cx, id: Id, from: (f32, f32), to: (f32, f32)| {
            cx.pointer = Some(from);
            p.down(id, from.0, cx);
            cx.pointer = Some(to);
            p.drag(id, to.0, cx);
            p.release(id);
        };
        // from the empty space below the rows, up across the last two
        drag(&mut p, &mut cx, BACKDROP, (110.0, 300.0), (200.0, 130.0));
        assert_eq!(p.chosen, [1, 2]);
        // the release is not a click on the row it started on
        assert!(p.click(BACKDROP, Button::Left, &mut cx).is_none());
        // Ctrl inverts what the box crosses
        cx.mods.ctrl = true;
        drag(&mut p, &mut cx, BACKDROP, (110.0, 300.0), (200.0, 160.0));
        assert_eq!(p.chosen, [1]);
        cx.mods.ctrl = false;
        // past the name a row starts a box too; on the name it does not
        drag(&mut p, &mut cx, FIRST, (350.0, 105.0), (360.0, 135.0));
        assert_eq!(p.chosen, [0, 1]);
        drag(&mut p, &mut cx, FIRST + 2, (150.0, 160.0), (160.0, 105.0));
        assert_eq!(p.chosen, [0, 1]);
        // a single-selection picker has no box
        p.multiple = false;
        drag(&mut p, &mut cx, BACKDROP, (110.0, 300.0), (200.0, 130.0));
        assert_eq!(p.chosen, [0, 1]);
    }
    #[test]
    fn registry_picker_filters_and_defaults_to_reg_extension() {
        let dir=std::env::temp_dir().join(format!("wr-picker-registry-{}",std::process::id()));
        let _=fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        for n in ["a.REG","b.txt"] { fs::write(dir.join(n),b"x").unwrap(); }
        let near=dir.join("a.REG");
        let mut cx=Cx::default();
        let mut p=Picker::save_filtered(Some(&near),Some(Path::new("backup")),"Export","Registry files",&["reg"],"reg",&mut cx);
        for _ in 0..200 {
            p.poll(&mut cx);
            if !p.loading(){break}
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(p.ready);
        assert_eq!(p.title(),"Export");
        assert_eq!(p.visible.len(),1);
        assert_eq!(p.accept(),Some(Choice::Save(dir.join("backup.reg"))));
        assert_eq!(p.click(CANCEL,Button::Left,&mut cx),Some(Choice::Cancel));
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn folder_and_multi_open_return_only_selected_paths() {
        let dir=std::env::temp_dir().join(format!("wr-picker-modes-{}",std::process::id()));
        let _=fs::remove_dir_all(&dir);fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("a.txt"),b"a").unwrap();
        fs::write(dir.join("b.txt"),b"b").unwrap();
        let mut cx=Cx::default();
        let near=dir.join("old.txt");
        let wait=|picker:&mut Picker,cx:&mut Cx|{
            for _ in 0..200 {
                picker.poll(cx);
                if !picker.loading(){return}
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            panic!("directory listing timed out")
        };
        let mut open=Picker::new(Mode::Open,Some(&near),None,&mut cx);
        wait(&mut open,&mut cx);
        open.select(0,false,&mut cx);open.select(1,true,&mut cx);
        assert_eq!(open.accept(),Some(Choice::Open(vec![dir.join("a.txt"),dir.join("b.txt")])));
        let mut folder=Picker::folder_with_title(Some(&near),"Select local folder contents to copy in",&mut cx).local_only();
        wait(&mut folder,&mut cx);
        assert_eq!(folder.title(),"Select local folder contents to copy in");
        assert_eq!(folder.mode(),Mode::Folder);
        assert!(!folder.allow_system);
        assert_eq!(folder.accept(),Some(Choice::Folder(dir.clone())));
        assert_eq!(folder.click(CANCEL,Button::Left,&mut cx),Some(Choice::Cancel));
        fs::remove_dir_all(dir).unwrap();
    }

}

#[cfg(test)]
#[test]
fn restricted_picker_refuses_the_system_fallback_command(){
    let mut cx=Cx::default();
    let mut picker=Picker::preview_images("Test","Images",&["jpg"],&mut cx).local_only();
    assert!(picker.click(SYSTEM,Button::Left,&mut cx).is_none());
}


#[cfg(test)]
#[test]
fn folder_creation_is_opt_in_and_modal_without_touching_disk(){
    let mut cx=Cx::default();
    let dir=PathBuf::from(r"C:\Example");
    let make=|mode|{let mut p=Picker::blank(mode,dir.clone(),None);p.ready=true;p.address.set_text(&dir.to_string_lossy());p};
    let mut open=make(Mode::Open).with_new_folder();
    assert!(open.click(NEW_FOLDER,Button::Left,&mut cx).is_none());
    assert!(!open.folder_active());
    let mut folder=make(Mode::Folder);
    assert!(!folder.can_new_folder());
    folder=folder.with_new_folder();
    assert!(folder.can_new_folder());
    let mut save=make(Mode::Save);
    assert!(save.can_new_folder());
    assert!(save.click(NEW_FOLDER,Button::Left,&mut cx).is_none());
    assert!(save.folder_active());
    assert!(save.accept().is_none());
    assert!(save.click(ACCEPT,Button::Left,&mut cx).is_none());
    assert!(save.click(FOLDER_CREATE,Button::Left,&mut cx).is_none());
    assert!(save.folder_create.is_none());
    assert_eq!(save.key(0x1b,Mods::default(),&mut cx),(true,None));
    assert!(!save.folder_active());
    save.preview=true;
    assert!(!save.can_new_folder());
}


#[cfg(test)]
#[test]
fn compatibility_filters_are_owned_and_report_one_selected_group(){
    let dir=std::env::temp_dir().join(format!("wr-compat-owned-filter-{}",std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut cx=Cx::default();
    let groups=vec![CompatFilter{label:"Images".into(),extensions:vec!["png".into()]},
        CompatFilter{label:"Text".into(),extensions:vec!["txt".into()]},
        CompatFilter{label:"All files".into(),extensions:vec![]}];
    let mut p=Picker::compatibility(Mode::Save,&dir,Some(Path::new("example")),"Compat",groups,1,"txt",false,&mut cx);
    for _ in 0..200{p.poll(&mut cx);if !p.loading(){break}std::thread::sleep(std::time::Duration::from_millis(5));}
    assert!(p.ready);assert_eq!(p.compatibility_index(),1);
    assert_eq!(p.accept(),Some(Choice::Save(dir.join("example.txt"))));
    p.click(FILTER,Button::Left,&mut cx);assert_eq!(p.compatibility_index(),2);
    p.click(FILTER,Button::Left,&mut cx);assert_eq!(p.compatibility_index(),0);
    assert_eq!(p.accept(),Some(Choice::Save(dir.join("example.png"))));
    assert!(!p.allow_system);assert!(!p.allow_new_folder);
    std::fs::remove_dir_all(dir).unwrap();
}


#[test]
fn compact_navigation_reserves_list_space() {
    assert_eq!(side_width(390.0,320.0),0.0);
    assert_eq!(side_width(800.0,100.0),0.0);
    for width in 416..1600 {
        let side = side_width(width as f32,240.0);
        assert!((116.0..=184.0).contains(&side));
        assert!(width as f32 - side >= 300.0);
    }
}

#[cfg(test)]
#[test]
fn sorting_keeps_folders_first_and_back_needs_history(){
    let at=|s|Some(std::time::UNIX_EPOCH+std::time::Duration::from_secs(s));
    let e=|n:&str,dir,size,t|Entry{name:n.into(),dir,size,modified:at(t)};
    let mut list=vec![e("b",false,1,3),e("z",true,0,1),e("a",false,9,2)];
    let names=|l:&[Entry]|l.iter().map(|e|e.name.to_string_lossy().into_owned()).collect::<Vec<_>>();
    sort_entries(&mut list,SortBy::Name,false);assert_eq!(names(&list),["z","a","b"]);
    sort_entries(&mut list,SortBy::Size,true);assert_eq!(names(&list),["z","a","b"]);
    sort_entries(&mut list,SortBy::Modified,true);assert_eq!(names(&list),["z","b","a"]);
    assert_eq!(size_text(1536),"2 KB");
    assert!(date_text(at(1_700_000_000)).starts_with("2023-11-1"));
    let mut cx=Cx::default();
    let mut p=Picker::preview_images("Test","Images",&["jpg"],&mut cx);
    assert!(p.history.is_empty());
    assert!(p.click(BACK,Button::Left,&mut cx).is_none());
    assert!(!p.going_back);
}
