//! Shared themed filesystem picker, drawn in the caller's existing window.
//! No shell namespace hooks or process-wide association changes. Save and
//! opt-in destination pickers can explicitly review and create one folder.
use std::{
    fs, io,
    path::{Component, Path, PathBuf, Prefix},
    sync::mpsc::{self, Receiver, TryRecvError},
};
use crate::{
    anim::now_ms,
    frame::{Button, Cx, Frame, Id, Mods},
    gfx::{Align, Canvas, Font, Rect},
    widgets::{button::{button, Kind}, field, field_model::{Ev, TextField}, look},
};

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
const FIRST: Id = 250;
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
struct Entry { name: std::ffi::OsString, dir: bool }

struct Listing { dir: PathBuf, entries: Vec<Entry>, truncated: bool }

/// Only normal drive paths are handled in the native browser. UNC, device
/// namespaces and drive-relative paths stay in the explicit system fallback.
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
            entries.push(Entry { name: item.file_name(), dir: ty.is_dir() });
        }
    }
    entries.sort_by_cached_key(|e| (!e.dir, e.name.to_string_lossy().to_lowercase()));
    Ok(Listing { dir, entries, truncated })
}

/// An owned file-type group supplied by an explicit compatibility client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompatFilter { pub label: String, pub extensions: Vec<String> }

pub struct Picker {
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
}
impl Picker {
    pub fn new(mode: Mode, near: Option<&Path>, suggested: Option<&Path>, cx: &mut Cx) -> Self {
        let dir = near.and_then(Path::parent).filter(|p| drive_path(p)).map(Path::to_owned).unwrap_or_else(home);
        let mut s = Self::blank(mode, dir.clone(), suggested);
        s.navigate(dir, cx);
        cx.focus(if mode == Mode::Save { NAME } else { ADDRESS });
        s
    }
    fn blank(mode: Mode, dir: PathBuf, suggested: Option<&Path>) -> Self {
        let mut name = TextField::new();
        let txt = mode == Mode::Save && suggested.is_none_or(|p| p.extension().is_none_or(|e| e.eq_ignore_ascii_case("txt")));
        if let Some(n) = suggested.and_then(Path::file_name) { name.set_text(&n.to_string_lossy()); }
        Self { mode, dir, address: TextField::new(), name,
            entries: Vec::new(), visible: Vec::new(), chosen: Vec::new(), txt,
            filter_name: "Text (*.txt)".into(), title: match mode { Mode::Open => "Open files", Mode::Save => "Save as", Mode::Folder => "Select folder" }.into(), default_ext: "txt".into(), extensions: vec!["txt".into()], compat_groups: None, compat_index: 0, compat_extension: String::new(), multiple: true, max_selection: MAX_SELECTION,
            page: 0, rows: 3, pending: None, ready: false, truncated: false, error: String::new(), preview: false, allow_system: true,allow_new_folder:mode==Mode::Save,folder_name:None,folder_review:None,folder_capture:None,folder_create:None,folder_fitted:false }
    }
    /// Deterministic, in-memory picture picker for renderers and demo models.
    /// Never starts a scan or checks files on the machine, even when navigating.
    pub fn preview_images(title: &'static str, label: &'static str, extensions: &'static [&'static str], cx: &mut Cx) -> Self {
        let dir = PathBuf::from(r"C:\Pictures");
        let mut s = Self::blank(Mode::Open, dir.clone(), None);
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
                self.entries = ["Forest.jpg", "Sunset.png", "notes.txt"].into_iter().map(|name| Entry { name: name.into(), dir: false }).collect();
                self.ready = true; self.error.clear(); self.refilter();
            } else { self.error = "The demo uses a sample folder only.".into(); }
            cx.invalidate(); return;
        }
        if self.pending.is_some() { return; } // one bounded background scan at a time
        if !drive_path(&dir) {
            self.error = if self.allow_system{"Use the system dialog for network or virtual locations.".into()}else{"Choose an ordinary local drive folder.".into()};
            cx.invalidate(); return;
        }
        self.address.set_text(&dir.to_string_lossy());
        self.ready = false;
        self.chosen.clear(); self.entries.clear(); self.visible.clear(); self.page = 0;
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
                self.dir = list.dir;
                self.address.set_text(&self.dir.to_string_lossy());
                self.entries = list.entries; self.truncated = list.truncated; self.ready = true;
                self.refilter();
            }
            Err(e) => self.error = format!("Cannot read this folder: {e}"),
        }
        cx.invalidate();
    }
    fn refilter(&mut self) {
        self.visible = self.entries.iter().enumerate().filter_map(|(i, e)|
            (e.dir || (self.mode != Mode::Folder && (!self.txt || Path::new(&e.name).extension().is_some_and(|ext|self.extensions.iter().any(|n|ext.eq_ignore_ascii_case(n)))))).then_some(i)).collect();
        self.chosen.clear();
        self.page = 0;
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
    pub fn down(&mut self, id: Id, x: f32, cx: &mut Cx) {
        if let Some(f) = self.field(id) { f.mouse_down(x, cx.mods.shift, now_ms()); cx.invalidate(); }
    }
    pub fn drag(&mut self, id: Id, x: f32, cx: &mut Cx) {
        if let Some(f) = self.field(id) { f.mouse_drag(x, now_ms()); cx.invalidate(); }
    }
    pub fn release(&mut self, id: Id) { if let Some(f) = self.field(id) { f.mouse_up(); } }
    pub fn text(&mut self, value: &str, cx: &mut Cx) {
        if let Some(id) = cx.focus {
            if let Some(f) = self.field(id) { field::text(f, value, now_ms()); }
            if id == NAME { self.chosen.clear(); }
        }
        cx.invalidate();
    }
    pub fn click(&mut self, id: Id, b: Button, cx: &mut Cx) -> Option<Choice> {
        if b != Button::Left { return None; }
        if self.folder_active(){
            match id{FOLDER_CANCEL=>self.cancel_folder(cx),FOLDER_REVIEW if self.folder_review.is_none()=>self.review_folder(cx),FOLDER_CREATE=>self.create_folder(cx),_=>{}}
            return None
        }
        let result = match id {
            NEW_FOLDER=>{self.begin_folder(cx);None},
            CANCEL => Some(Choice::Cancel),
            SYSTEM if self.allow_system => Some(Choice::System),
            GO => { self.navigate(PathBuf::from(self.address.text.trim()), cx); None }
            HOME => { let dir = if self.preview { self.dir.clone() } else { home() }; self.navigate(dir, cx); None }
            UP => { if let Some(p) = self.dir.parent().map(Path::to_owned) { self.navigate(p, cx); } None }
            FILTER if self.mode != Mode::Folder => {
                if let Some(groups)=&self.compat_groups{
                    self.compat_index=(self.compat_index+1)%groups.len();
                    self.set_compat_filter();
                }else{self.txt = !self.txt; self.refilter();}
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
        if dy > 0.0 { self.page = self.page.saturating_sub(1); }
        if dy < 0.0 { self.page = (self.page + 1).min(self.pages() - 1); }
        cx.invalidate();
    }
    /// Draws only into this application's content area. The caller retains its
    /// own caption; no duplicate window, transparent snapshot or shell hook.
    pub fn draw(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, area: Rect) {
        let (x, y, w, h) = (area.x, area.y, area.w, area.h);
        c.fill(area, 0.0, look::WELL);
        if self.folder_active(){
            c.text_fit("New folder",Rect::new(x+16.0,y+4.0,w-32.0,30.0),Font::new(20.0,600),look::T1,Align::Start);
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
        let create=self.can_new_folder();
        c.text_fit(self.title(), Rect::new(x+16.0,y+4.0,w-if create{140.0}else{32.0},30.0), Font::new(20.0,600),look::T1,Align::Start);
        if create{button(c,f,NEW_FOLDER,Rect::new(x+w-122.0,y+4.0,110.0,30.0),"New folder",Kind::Quiet);}
        button(c,f,HOME,Rect::new(x+12.0,y+40.0,62.0,30.0),"Home",Kind::Quiet);
        button(c,f,UP,Rect::new(x+80.0,y+40.0,46.0,30.0),"Up",Kind::Quiet);
        field::field(c,f,ADDRESS,Rect::new(x+132.0,y+40.0,w-202.0,30.0),&mut self.address,"Folder path");
        button(c,f,GO,Rect::new(x+w-64.0,y+40.0,52.0,30.0),"Go",Kind::Quiet);
        let row_top = y+78.0;
        let foot = y+h-103.0;
        self.rows = (((foot-row_top-28.0)/26.0).floor().max(1.0) as usize).min(50);
        self.page = self.page.min(self.pages()-1);
        let list = Rect::new(x+12.0,row_top,w-24.0,foot-row_top);
        c.fill(list,8.0,look::CARD);
        if self.loading() || !self.ready || self.visible.is_empty() {
            let message = if self.loading() { "Reading folder…" } else if !self.ready { "Folder unavailable" } else { "No matching files" };
            c.text_fit(message,Rect::new(x+22.0,row_top,w-44.0,26.0),look::BODY,look::T2,Align::Start);
        }
        for (n, &i) in self.visible.iter().skip(self.page*self.rows).take(self.rows).enumerate() {
            let e = &self.entries[i];
            let r = Rect::new(x+16.0,row_top+n as f32*26.0,w-32.0,25.0);
            let hot = f.focusable(FIRST+n as Id,r);
            f.hand();
            let selected = self.chosen.contains(&i);
            c.fill(r,6.0,if selected { look::accent().alpha(0.20) } else { look::T1.alpha(0.055*hot.hover) });
            if hot.focus || selected { c.ring(r,6.0,1.0,look::accent()); }
            let glyph = if e.dir { "M3 5h7l2 3h9v12H3z" } else { "M6 3h8l4 4v14H6zM14 3v5h4" };
            c.icon(glyph,(r.x+16.0,r.cy()),16.0,1.6,look::T2,0.0);
            c.text_fit(&e.name.to_string_lossy(),Rect::new(r.x+32.0,r.y,r.w-44.0,r.h),look::BODY,look::T1,Align::Start);
        }
        let py=foot-27.0;
        if self.page > 0 { button(c,f,PREV,Rect::new(x+16.0,py,74.0,24.0),"Previous",Kind::Quiet); }
        if self.page+1 < self.pages() { button(c,f,NEXT,Rect::new(x+w-88.0,py,72.0,24.0),"Next",Kind::Quiet); }
        let detail=if self.truncated { " · limited list" } else { "" };
        c.text_fit(&format!("{} / {} · {} selected{detail}",self.page+1,self.pages(),self.chosen.len()),Rect::new(x+92.0,py,w-184.0,24.0),Font::new(11.0,400),look::T2,Align::Center);
        if self.mode != Mode::Folder {
            field::field(c,f,NAME,Rect::new(x+12.0,foot+5.0,w-160.0,30.0),&mut self.name,"File name");
            button(c,f,FILTER,Rect::new(x+w-142.0,foot+5.0,130.0,30.0),if self.txt || self.compat_groups.is_some() {self.filter_name.as_str()}else{"All files"},Kind::Quiet);
        } else {
            c.text_fit(&self.dir.to_string_lossy(),Rect::new(x+12.0,foot+5.0,w-24.0,30.0),look::BODY,look::T2,Align::Start);
        }
        let multi_hint=format!("Ctrl-click to select up to {} files.",self.max_selection);
        let message=if !self.error.is_empty(){self.error.as_str()}else if self.mode==Mode::Open && self.multiple {multi_hint.as_str()}else{""};
        c.text_fit(message,Rect::new(x+12.0,foot+36.0,w-24.0,24.0),Font::new(11.0,400),if self.error.is_empty(){look::T2}else{look::RED},Align::Start);
        if self.allow_system{button(c,f,SYSTEM,Rect::new(x+12.0,y+h-39.0,134.0,30.0),if self.mode==Mode::Folder{"System (pick file)"}else{"System dialog…"},Kind::Quiet);}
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
    assert_eq!(p.visible.len(), 2);
    assert!(p.click(FIRST, Button::Left, &mut cx).is_none());
    assert_eq!(p.click(ACCEPT, Button::Left, &mut cx), Some(Choice::Open(vec![PathBuf::from(r"C:\Pictures\Forest.jpg")])));
    p.navigate(PathBuf::from(r"C:\Windows"), &mut cx);
    assert!(!p.loading());
    let _ = p.click(HOME, Button::Left, &mut cx);
    assert!(!p.loading());
    assert_eq!(p.visible.len(), 2);
}

#[cfg(test)]
mod tests {
    use super::*;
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
