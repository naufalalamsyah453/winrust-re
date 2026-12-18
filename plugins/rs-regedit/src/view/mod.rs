//! The window: the tree of keys, the values of the chosen one, the address, find, the menus and what the pointer and the keyboard do.
//! `draw.rs` draws it, `dialog.rs` has the dialogs and the editors, `demo.rs` the states of the design.
//!
//! Reading happens on worker threads: the subkeys of a key and the values of the chosen one are read by a thread that posts the window
//! when it is done, so a key of ten thousand subkeys (HKEY_CLASSES_ROOT) opens without the window stopping. A render or a test has no
//! window and reads at once. Writing goes through `ops` on the window's thread, one action at a time. At rest no thread runs and no
//! timer is set: a search asks for a frame every 100 ms only while it runs.
//!
//! Keys: arrows, Home, End in the tree and the values (Left and Right close and open a branch, Backspace goes up), Enter edits, F2
//! renames, Delete deletes, Ctrl+F opens find, F3 finds the next, F5 reads everything again, Esc stops a search or closes what is open,
//! Shift+F10 or the menu key opens the menu of what is chosen, Ctrl+C copies the path or the value's name, Tab goes round the controls.
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};

use winrust_ui::anim::now_ms;
use winrust_ui::core::App;
use winrust_ui::frame::{Button, Cx, Frame, Id, Mods};
use winrust_ui::gfx::{Canvas, Rect};
use winrust_ui::widgets::field;
use winrust_ui::widgets::picker::{Choice as PickChoice, Picker};
use winrust_common::guarded_save::SaveTarget;
use winrust_ui::widgets::field_model::{Ev, TextField};
use winrust_ui::widgets::overlay::MenuItem;
use winrust_ui::widgets::scroll;
use winrust_ui::widgets::scroll_model::Scroll;

use crate::find::{self, MAX_HITS, Query, Search};
use crate::model::{self, EditAs, REG_BINARY, REG_DWORD, REG_EXPAND_SZ, REG_MULTI_SZ, REG_QWORD, REG_SZ, ROOTS, Value, leaf, parent};
use crate::ops::{self, Backups, Refused};
use crate::reg::{Registry, sorted_subkeys};
use crate::regfile;
use crate::settings::Settings;
use crate::{shell, texts};

pub mod demo;
mod dialog;
mod draw;
mod events;
mod finding;
mod menus;

use dialog::{Dlg, Editor, Target};

// the window's items
const ID_ADMIN: Id = 1;
const ID_MENU: Id = 2; // .. 4
const ID_ADDR: Id = 10;
const ID_STAR: Id = 12;
const ID_FIND: Id = 13;
const ID_FIND_FIELD: Id = 20;
const ID_OPT: Id = 22; // .. 24
const ID_FIND_GO: Id = 25;
const ID_FIND_CLOSE: Id = 27;
const ID_TREE: Id = 30;
const ID_VALS: Id = 32;
const ID_TREE_SC: Id = 34; // and its bar, 35
const ID_VALS_SC: Id = 36; // and its bar, 37
const ID_NEW: Id = 40;
const ID_BAKS: Id = 41;
const ID_ROW: Id = 20_000_000;
const ID_CHEV: Id = 40_000_000;
const ID_VAL: Id = 60_000_000;

// the menus
const MENU_FILE: u32 = 1;
const MENU_EDIT: u32 = 2;
const MENU_FAV: u32 = 3;
const MENU_KEY: u32 = 4;
const MENU_VAL: u32 = 5;
const MENU_NEW: u32 = 6;
/// The toast's Restore after a key was deleted.
const TAG_RESTORE: u32 = 20;

// what a menu row does
const C_ADMIN: usize = 1;
const C_REFRESH: usize = 2;
const C_IMPORT: usize = 3;
const C_EXPORT: usize = 4;
const C_BAKS: usize = 5;
const C_MODIFY: usize = 6;
const C_RENAME: usize = 7;
const C_DELETE: usize = 8;
const C_PERMS: usize = 9;
const C_COPY_PATH: usize = 10;
const C_FAV: usize = 11;
const C_COPY_NAME: usize = 13;
const C_COPY_DATA: usize = 14;
/// The New rows: the key, then [`NEW_KINDS`].
const C_NEW: usize = 20;
const C_FAV_GO: usize = 100;
const NEW_KINDS: [u32; 6] = [REG_SZ, REG_DWORD, REG_QWORD, REG_MULTI_SZ, REG_EXPAND_SZ, REG_BINARY];

/// The message the readers post when they are done.
const WM_READ: u32 = 0x8000 + 1;
/// Where the toasts stand: over the status bar.
const TOAST_AT: f32 = 44.0;

/// A subkey as the tree needs it.
#[derive(Clone, Debug)]
struct Kid {
    name: String,
    has: bool,
}

/// A row of the tree as drawn.
#[derive(Clone, Debug)]
struct Row {
    path: String,
    depth: usize,
    has: bool,
}

/// What a reader brought back.
enum Read {
    Kids(String, Vec<Kid>),
    Vals { key: String, vals: Vec<Value>, subs: usize, writable: bool },
}

/// The find bar.
pub struct Find {
    tf: TextField,
    opts: [bool; 3],
    run: Option<Arc<Search>>,
    /// The hit shown.
    at: Option<usize>,
    msg: Msg,
    /// Find next was asked before the next hit came in.
    waiting: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Msg {
    None,
    Stopped,
    NoMore,
    Nothing,
}

enum PickPurpose { Import, Export(String) }

struct PickerFlow { picker: Picker, purpose: PickPurpose }

pub struct View {
    reg: Arc<dyn Registry>,
    bk: Backups,
    settings: Option<PathBuf>,
    admin: bool,
    hwnd: isize,
    key: String,
    /// Lower-case paths of the open branches.
    open: HashSet<String>,
    /// Lower-case path: its subkeys, once read.
    kids: HashMap<String, Vec<Kid>>,
    reading: HashSet<String>,
    rows: Vec<Row>,
    rows_dirty: bool,
    tree_scroll: Scroll,
    /// Bring the chosen row (and value) into view at the next frame.
    reveal: bool,
    reveal_val: bool,
    /// The values of `vals_of`, sorted, the default one first (made up when the key has none: `synthetic`).
    vals: Vec<Value>,
    synthetic: bool,
    vals_of: String,
    subs: usize,
    writable: bool,
    /// Roots that cannot be written without rights (the lock in the tree).
    roots_ro: [bool; 5],
    sel: Option<String>,
    on_vals: bool,
    vals_scroll: Scroll,
    addr: TextField,
    addr_bad: bool,
    find: Option<Find>,
    find_opts: [bool; 3],
    favs: Vec<String>,
    dlg: Option<Dlg>,
    picker: Option<PickerFlow>,
    dlg_scroll: Scroll,
    /// The backups listed in a render (none are read from the disk there).
    demo_baks: Option<Vec<ops::Bak>>,
    last_backup: Option<PathBuf>,
    done: Arc<Mutex<Vec<Read>>>,
    clicks: Vec<Id>,
    /// A render: the next click is a right click.
    demo_menu: bool,
    /// Where the last frame put what a menu hangs from.
    spots: Spots,
    /// How many backups the status line names; read again after a write.
    bak_count: Option<usize>,
}

#[derive(Clone, Copy, Debug, Default)]
struct Spots {
    menus: [Rect; 3],
    new: Rect,
    key_row: Rect,
    val_row: Rect,
}

/// Where the window's things come from.
pub struct Env {
    pub reg: Arc<dyn Registry>,
    pub backups: PathBuf,
    pub settings: Option<PathBuf>,
    pub admin: bool,
}

/// The subkeys of `path` for the tree, sorted, each with whether it has its own.
fn kids_of(r: &dyn Registry, path: &str) -> Vec<Kid> {
    sorted_subkeys(r, path).unwrap_or_default().into_iter().map(|name| Kid { has: r.has_subkeys(&format!("{path}\\{name}")), name }).collect()
}

/// How many subkeys a key shows in the tree, read as the tree reads them (the bench).
pub fn kids_count(r: &dyn Registry, path: &str) -> usize {
    kids_of(r, path).len()
}

fn toast(cx: &mut Cx, text: impl Into<String>) {
    cx.toast_at(text, None, TOAST_AT);
}

impl View {
    pub fn new(env: Env) -> Self {
        let s = env.settings.as_deref().map(Settings::load).unwrap_or_default();
        let roots_ro = ROOTS.map(|r| !env.reg.writable(r));
        let mut v = Self {
            reg: env.reg,
            bk: Backups::new(env.backups),
            settings: env.settings,
            admin: env.admin,
            hwnd: 0,
            key: String::new(),
            open: s.open.iter().map(|p| p.to_lowercase()).collect(),
            kids: HashMap::new(),
            reading: HashSet::new(),
            rows: Vec::new(),
            rows_dirty: true,
            tree_scroll: Scroll::default(),
            reveal: true,
            reveal_val: false,
            vals: Vec::new(),
            synthetic: false,
            vals_of: String::new(),
            subs: 0,
            writable: false,
            roots_ro,
            sel: None,
            on_vals: false,
            vals_scroll: Scroll::default(),
            addr: TextField::new(),
            addr_bad: false,
            find: None,
            find_opts: s.find,
            favs: s.favs,
            dlg: None,
            picker: None,
            dlg_scroll: Scroll::default(),
            demo_baks: None,
            last_backup: None,
            done: Arc::new(Mutex::new(Vec::new())),
            clicks: Vec::new(),
            demo_menu: false,
            spots: Spots::default(),
            bak_count: None,
        };
        for p in &s.open {
            v.read_kids(p);
        }
        let key = if v.reg.exists(&s.key) { s.key } else { "HKEY_CURRENT_USER".into() };
        v.go(&key, None);
        v
    }

    fn settings_now(&self) -> Settings {
        let mut open: Vec<String> = self.rows.iter().filter(|r| self.open.contains(&r.path.to_lowercase())).map(|r| r.path.clone()).collect();
        open.truncate(2000);
        Settings { key: self.key.clone(), open, favs: self.favs.clone(), find: self.find.as_ref().map_or(self.find_opts, |f| f.opts) }
    }

    fn save_settings(&self) {
        if let Some(p) = &self.settings {
            let _ = self.settings_now().save(p); // a full disk costs the place in the tree, not the registry
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // reading

    /// Runs `job` on a worker thread, which posts the window when it is done; with no window (a render, a test) at once.
    fn read(&mut self, job: impl FnOnce(&dyn Registry) -> Read + Send + 'static) {
        if self.hwnd == 0 {
            let r = job(&*self.reg);
            self.apply(r);
            return;
        }
        let (reg, done, hwnd) = (self.reg.clone(), self.done.clone(), self.hwnd);
        std::thread::spawn(move || {
            let r = job(&*reg);
            done.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(r);
            winrust_ui::window::post(hwnd, WM_READ, 0, 0);
        });
    }

    fn read_kids(&mut self, path: &str) {
        let lp = path.to_lowercase();
        if self.kids.contains_key(&lp) || !self.reading.insert(lp) {
            return;
        }
        let p = path.to_string();
        self.read(move |r| Read::Kids(p.clone(), kids_of(r, &p)));
    }

    fn read_vals(&mut self) {
        let key = self.key.clone();
        self.vals_of = key.to_lowercase();
        self.vals.clear();
        self.read(move |r| Read::Vals { vals: r.values(&key).unwrap_or_default(), subs: r.subkeys(&key).map_or(0, |k| k.len()), writable: r.writable(&key), key });
    }

    fn apply(&mut self, r: Read) {
        match r {
            Read::Kids(p, kids) => {
                let lp = p.to_lowercase();
                self.reading.remove(&lp);
                self.kids.insert(lp, kids);
                self.rows_dirty = true;
            }
            Read::Vals { key, mut vals, subs, writable } => {
                if key.to_lowercase() != self.vals_of {
                    return; // the user has gone on to another key
                }
                vals.sort_by_key(|v| (!v.name.is_empty(), v.name.to_lowercase()));
                self.synthetic = vals.first().is_none_or(|v| !v.name.is_empty());
                if self.synthetic {
                    vals.insert(0, Value::new("", REG_SZ, Vec::new()));
                }
                (self.vals, self.subs, self.writable) = (vals, subs, writable);
                self.reveal_val = self.sel.is_some();
            }
        }
    }

    fn take_reads(&mut self) {
        let list = std::mem::take(&mut *self.done.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        for r in list {
            self.apply(r);
        }
    }

    fn rebuild_rows(&mut self) {
        fn walk(v: &View, path: &str, depth: usize, has: bool, out: &mut Vec<Row>) {
            out.push(Row { path: path.to_string(), depth, has });
            let lp = path.to_lowercase();
            if !v.open.contains(&lp) {
                return;
            }
            if let Some(kids) = v.kids.get(&lp) {
                for k in kids {
                    walk(v, &format!("{path}\\{}", k.name), depth + 1, k.has, out);
                }
            }
        }
        let mut out = Vec::new();
        for r in ROOTS {
            walk(self, r, 0, true, &mut out);
        }
        self.rows = out;
        self.rows_dirty = false;
    }

    /// The count of values the header names (the made-up default one is not one).
    fn real_vals(&self) -> usize {
        self.vals.len() - usize::from(self.synthetic)
    }

    // -----------------------------------------------------------------------------------------------------------------
    // where the window is

    /// Chooses `path` (and the value `val` of it): the branches above it open, its values are read.
    fn go(&mut self, path: &str, val: Option<String>) {
        self.key = path.to_string();
        let mut p = parent(path).to_string();
        while !p.is_empty() {
            self.open.insert(p.to_lowercase());
            self.read_kids(&p);
            p = parent(&p).to_string();
        }
        self.on_vals = val.is_some();
        self.sel = val;
        self.addr.set_text(path);
        self.addr_bad = false;
        self.vals_scroll.scroll_to(0.0, now_ms());
        self.read_vals();
        (self.rows_dirty, self.reveal) = (true, true);
    }

    fn toggle(&mut self, path: &str) {
        let lp = path.to_lowercase();
        if !self.open.remove(&lp) {
            self.open.insert(lp);
            self.read_kids(path);
        }
        self.rows_dirty = true;
    }

    fn row_at(&self) -> Option<usize> {
        self.rows.iter().position(|r| r.path.eq_ignore_ascii_case(&self.key))
    }

    fn val_at(&self) -> Option<usize> {
        let s = self.sel.as_deref()?;
        self.vals.iter().position(|v| v.name == s)
    }

    fn sel_value(&self) -> Option<&Value> {
        self.val_at().map(|i| &self.vals[i])
    }

    /// A key of the tree or of the values (arrows, Home, End).
    fn step(&mut self, vk: u32, cx: &mut Cx) -> bool {
        if self.rows_dirty {
            self.rebuild_rows();
        }
        if self.on_vals {
            let n = self.vals.len();
            if n == 0 {
                return false;
            }
            let i = self.val_at().unwrap_or(0);
            let j = match vk {
                0x26 => i.saturating_sub(1),
                0x28 => (i + 1).min(n - 1),
                0x24 => 0,
                0x23 => n - 1,
                0x21 => i.saturating_sub(10),
                0x22 => (i + 10).min(n - 1),
                0x25 => {
                    self.on_vals = false; // Left goes back to the tree
                    cx.focus(ID_TREE);
                    return true;
                }
                _ => return false,
            };
            self.sel = Some(self.vals[j].name.clone());
            self.reveal_val = true;
            return true;
        }
        let n = self.rows.len();
        let Some(i) = self.row_at() else { return false };
        let row = self.rows[i].clone();
        let open = self.open.contains(&row.path.to_lowercase());
        let j = match vk {
            0x26 => i.saturating_sub(1),
            0x28 => (i + 1).min(n - 1),
            0x24 => 0,
            0x23 => n - 1,
            0x21 => i.saturating_sub(15),
            0x22 => (i + 15).min(n - 1),
            0x27 if row.has && !open => {
                self.toggle(&row.path);
                return true;
            }
            0x27 if open => (i + 1).min(n - 1),
            0x27 => {
                // Right on a key with no subkeys goes over to its values
                self.on_vals = true;
                self.sel = self.vals.first().map(|v| v.name.clone());
                cx.focus(ID_VALS);
                return true;
            }
            0x25 if open => {
                self.toggle(&row.path);
                return true;
            }
            0x25 | 0x08 => match self.rows.iter().position(|r| r.path == parent(&row.path)) {
                Some(p) => p,
                None => return true,
            },
            _ => return false,
        };
        let p = self.rows[j].path.clone();
        self.go(&p, None);
        true
    }

    /// F5: everything is read again; the chosen key and the open branches stay (a key that is gone hands over to the one above it).
    fn refresh(&mut self) {
        self.kids.clear();
        self.reading.clear();
        let mut key = self.key.clone();
        while !self.reg.exists(&key) && key.contains('\\') {
            key = parent(&key).to_string();
        }
        let open: Vec<String> = self.rows.iter().filter(|r| self.open.contains(&r.path.to_lowercase())).map(|r| r.path.clone()).collect();
        for p in &open {
            self.read_kids(p);
        }
        let sel = self.sel.clone();
        self.go(&key, sel);
    }

    /// After a write: what changed under `path` (and the values) is read again.
    fn reread(&mut self, path: &str) {
        self.kids.remove(&path.to_lowercase());
        self.reading.remove(&path.to_lowercase());
        self.read_kids(path);
        if !parent(path).is_empty() {
            let p = parent(path).to_string();
            self.kids.remove(&p.to_lowercase());
            self.reading.remove(&p.to_lowercase());
            self.read_kids(&p);
        }
        self.rows_dirty = true;
    }

    // -----------------------------------------------------------------------------------------------------------------
    // what the user does

    /// The key may be written; if not, the toast says why and nothing is opened.
    fn may_write(&self, cx: &mut Cx) -> bool {
        if !self.writable {
            toast(cx, texts::needs_admin());
        }
        self.writable
    }

    fn refused(&mut self, r: &Refused, cx: &mut Cx) {
        match r {
            Refused::Protected => self.dlg = Some(Dlg::Protected),
            r => toast(cx, texts::refused(r)),
        }
    }

    fn edit(&mut self, name: &str, cx: &mut Cx) {
        let Some(v) = self.vals.iter().find(|v| v.name == name).cloned() else { return };
        self.sel = Some(name.to_string());
        self.on_vals = true;
        if !self.may_write(cx) {
            return;
        }
        if model::edit_as(&v) == EditAs::Not {
            return toast(cx, texts::not_edited());
        }
        self.dlg = Some(Dlg::edit(&self.key, v));
        cx.focus(dialog::ID_FIELD);
    }

    fn ask_delete(&mut self, cx: &mut Cx) {
        if !self.may_write(cx) {
            return;
        }
        if self.on_vals {
            match self.sel.clone() {
                Some(n) if !(n.is_empty() && self.synthetic) => self.dlg = Some(Dlg::DelVal(n)),
                _ => {}
            }
        } else if ops::protected(&self.key) {
            self.dlg = Some(Dlg::Protected);
        } else {
            self.dlg = Some(Dlg::DelKey);
        }
    }

    fn ask_rename(&mut self, cx: &mut Cx) {
        if !self.may_write(cx) {
            return;
        }
        if self.on_vals {
            match self.sel.clone() {
                Some(n) if n.is_empty() => toast(cx, texts::default_no_rename()),
                Some(n) => self.dlg = Some(Dlg::name(Target::Val, false, &n, None)),
                None => {}
            }
        } else if ops::protected(&self.key) {
            self.dlg = Some(Dlg::Protected);
        } else {
            self.dlg = Some(Dlg::name(Target::Key, false, leaf(&self.key), None));
        }
        cx.focus(dialog::ID_FIELD);
    }

    /// New: the name is asked first and nothing is written before it is given.
    fn ask_new(&mut self, i: usize, cx: &mut Cx) {
        if !self.may_write(cx) {
            return;
        }
        if i == 0 {
            let taken = self.reg.subkeys(&self.key).unwrap_or_default();
            self.dlg = Some(Dlg::name(Target::Key, true, &ops::unique(texts::new_key_name(), &taken), None));
        } else {
            let taken: Vec<String> = self.vals.iter().map(|v| v.name.clone()).collect();
            self.dlg = Some(Dlg::name(Target::Val, true, &ops::unique(texts::new_value_name(), &taken), Some(NEW_KINDS[i - 1])));
        }
        cx.focus(dialog::ID_FIELD);
    }

    /// "Import .reg…" or a file on the command line: the question, with what the file holds.
    pub fn ask_import(&mut self, file: &Path) {
        let text = std::fs::read(file).map(|b| regfile::decode(&b)).unwrap_or_default();
        self.dlg = Some(match regfile::parse(&text) {
            Ok(ops) => Dlg::Import { sum: regfile::summary(&ops), file: file.to_path_buf(), ops },
            Err(bad) => Dlg::ImportBad { file: file.to_path_buf(), line: bad.line },
        });
    }

    fn open_import(&mut self, cx: &mut Cx) {
        if let Some(f) = &mut self.find { f.waiting = false; }
        self.picker = Some(PickerFlow {
            picker: Picker::open_filtered(None, texts::import(), texts::reg_files(), &["reg"], cx),
            purpose: PickPurpose::Import,
        });
        cx.invalidate();
    }

    fn export(&mut self, cx: &mut Cx) {
        if let Some(f) = &mut self.find { f.waiting = false; }
        let name = shell::export_name(leaf(&self.key));
        self.picker = Some(PickerFlow {
            picker: Picker::save_filtered(None, Some(Path::new(&name)), texts::export(), texts::reg_files(), &["reg"], "reg", cx),
            purpose: PickPurpose::Export(self.key.clone()),
        });
        cx.invalidate();
    }

    fn picker_choice(&mut self, choice: PickChoice, cx: &mut Cx) {
        let Some(flow) = self.picker.take() else { return };
        cx.focus(if self.on_vals { ID_VALS } else { ID_TREE });
        match (flow.purpose, choice) {
            (PickPurpose::Import, PickChoice::Open(files)) => {
                if let Some(file) = files.first() { self.ask_import(file); }
            }
            (PickPurpose::Import, PickChoice::System) => {
                if let Some(file) = shell::open_reg(cx.hwnd) { self.ask_import(&file); }
            }
            (PickPurpose::Export(key), PickChoice::Save(file)) => self.prepare_export(key, file, cx),
            (PickPurpose::Export(key), PickChoice::System) => {
                if let Some(file) = shell::save_reg(cx.hwnd, leaf(&key)) { self.prepare_export(key, file, cx); }
            }
            _ => {}
        }
        if matches!(self.dlg, Some(Dlg::Import { .. } | Dlg::ExportOverwrite { .. })) { cx.focus(dialog::ID_CANCEL); }
        cx.invalidate();
    }

    fn prepare_export(&mut self, key: String, file: PathBuf, cx: &mut Cx) {
        match SaveTarget::capture(&file) {
            Ok(target @ SaveTarget::Existing(_)) => {
                self.dlg = Some(Dlg::ExportOverwrite { key, file, target });
                cx.focus(dialog::ID_CANCEL);
            }
            Ok(target) => self.write_export(&key, &file, target, cx),
            Err(e) => toast(cx, texts::refused(&Refused::Failed(e.to_string()))),
        }
    }

    fn write_export(&self, key: &str, file: &Path, target: SaveTarget, cx: &mut Cx) {
        match ops::export_guarded(&*self.reg, key, file, target) {
            Ok(()) => toast(cx, texts::exported(&shell::file_name(file))),
            Err(e) => toast(cx, texts::refused(&Refused::Failed(e))),
        }
    }

    /// Puts a backup back (an import of it, with all its rules).
    fn restore(&mut self, file: &Path, cx: &mut Cx) {
        let first = match ops::read_file(file) {
            Ok(list) => match ops::import(&*self.reg, &self.bk, &list, "restore") {
                Ok(_) => list.iter().find_map(|o| if let regfile::Op::Key(p) = o { Some(p.clone()) } else { None }),
                Err(r) => return self.refused(&r, cx),
            },
            Err(e) => return toast(cx, texts::refused(&Refused::Failed(e))),
        };
        self.dlg = None;
        self.bak_count = None;
        toast(cx, texts::restored());
        if let Some(p) = first {
            self.reread(&p);
            self.go(&p, None);
        }
    }

    fn is_fav(&self) -> bool {
        self.favs.iter().any(|f| f.eq_ignore_ascii_case(&self.key))
    }

    fn toggle_fav(&mut self, cx: &mut Cx) {
        let was = self.is_fav();
        if was {
            self.favs.retain(|f| !f.eq_ignore_ascii_case(&self.key));
        } else {
            self.favs.push(self.key.clone());
        }
        self.save_settings();
        toast(cx, texts::fav_done(!was));
    }

    fn elevate(&mut self, cx: &mut Cx) {
        if self.admin || self.picker.is_some() || self.dlg.is_some() { return; }
        if let Some(f) = &mut self.find { f.waiting = false; }
        self.dlg = Some(Dlg::Elevation);
        cx.focus(dialog::ID_CANCEL);
        cx.invalidate();
    }

    fn request_elevation(&mut self, cx: &mut Cx) {
        if self.admin || cx.hwnd == 0 { return; }
        self.save_settings();
        // This requests the real Windows consent/credential flow. The
        // WinRust dialog never grants privileges or collects credentials.
        match shell::restart_elevated(cx.hwnd) {
            Ok(()) => cx.close_window(),
            Err(e) if e.raw_os_error() == Some(1223) => toast(cx, texts::elevation_cancelled()),
            Err(e) => toast(cx, format!("{}: {e}", texts::not_elevated())),
        };
    }

    fn submit_addr(&mut self, cx: &mut Cx) {
        match model::normalize(&self.addr.text).filter(|p| self.reg.exists(p)) {
            Some(p) => {
                self.go(&p, None);
                cx.focus(ID_TREE);
            }
            None => {
                self.addr_bad = true;
                toast(cx, texts::no_such_key());
            }
        }
    }
}
