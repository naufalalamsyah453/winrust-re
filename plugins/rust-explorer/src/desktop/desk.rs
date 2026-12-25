#![allow(unsafe_op_in_unsafe_fn)]
use super::*;
use std::{cell::{Cell, RefCell}, collections::{HashMap, HashSet}, time::Instant};
use windows_sys::Win32::Graphics::Gdi::{CreateSolidBrush, DeleteObject, FillRect, HDC, ScreenToClient};

pub const SPAWN_WORKERW: u32 = 0x052C; // what wallpaper apps send to "Progman" to get a window behind the icons
const KEY: u32 = 0x0001_0001; // rgb(1, 0, 1): the list's background colour, made see-through while a live wallpaper runs

thread_local! {
    static DRAG_FROM: Cell<Option<(i32, i32)>> = const { Cell::new(None) }; // our own icon drag: where it started (list coords)
    static DROP_AT: Cell<Option<(i32, i32)>> = const { Cell::new(None) }; // ...and where it was dropped (screen coords)
    static WORKERW: Cell<isize> = const { Cell::new(0) };
    static LIVE: Cell<bool> = const { Cell::new(false) }; // a live wallpaper is running in WORKERW
    /// The layout the icons were last put on: the virtual screen's top left (list coordinates start there) and every
    /// monitor's icon area. What the saved positions are relative to, and what a change of monitors or bar carries icons from.
    static LAST: RefCell<((i32, i32), Vec<Area>)> = const { RefCell::new(((0, 0), Vec::new())) };
    static CLICK: Cell<(i32, i32)> = const { Cell::new((0, 0)) }; // where the desktop menu was last opened (screen coords)
    static WANT: Cell<Option<((i32, i32), Instant)>> = const { Cell::new(None) }; // where the next new icons should appear
    /// How far the list's item position lies from its cell's top left (see `measure_inset`).
    static INSET: Cell<(i32, i32)> = const { Cell::new((0, 0)) };
    /// The icons put somewhere other than where they were saved, because that was off every monitor's cells (a monitor that is
    /// gone, a bar strip that grew), by `key` of their names. `save` keeps writing the saved place for as long as the icon stays where
    /// it was put, a reload keeps it on the cell it was put on, and the monitor coming back (a sleeping one, a cable) brings it back.
    static HOMED: RefCell<HashMap<String, Homed>> = RefCell::new(HashMap::new());
}

/// The live-wallpaper window follows the desktop's size (monitors added, removed or resized).
pub unsafe fn size_workerw(cw: i32, ch: i32) {
    let ww = WORKERW.get() as HWND;
    if !ww.is_null() && IsWindow(ww) != 0 {
        MoveWindow(ww, 0, 0, cw, ch, 1);
    }
}

pub fn pos_file() -> PathBuf {
    PathBuf::from(env::var_os("APPDATA").unwrap_or_default()).join(r"rust-explorer\desktop-icons.txt")
}

/// Where the desktop menu was opened: what "New folder" and the others from it are placed near.
pub fn clicked(at: (i32, i32)) { CLICK.set(at); }
pub fn want_near_click() { want_near(CLICK.get()); }
/// The icons that appear next (dropped files, new items) go to the free cells nearest to `at` (screen coords), whichever
/// monitor it is on. Good for a few seconds: a drop whose files never come must not place something unrelated later.
pub fn want_near(at: (i32, i32)) { WANT.set(Some((at, Instant::now()))); }
fn wanted() -> Option<(i32, i32)> { WANT.get().filter(|(_, t)| t.elapsed().as_secs() < 15).map(|(p, _)| p) }

/// A name as the places are matched by it: Windows does not tell names apart by letter case, so another program renaming
/// Report.txt to report.txt is no new icon. (The user's Desktop has plain names and the public one whole paths: they stay apart.)
fn key(name: &str) -> String { name.to_lowercase() }

/// Saved icon positions: name (by `key`) -> (x, y) in pixels from the primary monitor's icon area corner (so the file written before
/// there was a second monitor still means the same cells; a monitor left of or above the primary has negative ones).
fn saved() -> HashMap<String, (i32, i32)> { parse_saved(&fs::read_to_string(pos_file()).unwrap_or_default()) }

/// One line of the places file: x, y, name (the name may hold anything but a line break). A garbled line is none.
fn parse_line(l: &str) -> Option<(i32, i32, String)> {
    let mut p = l.splitn(3, '\t');
    let (x, y, n) = (p.next()?.parse().ok()?, p.next()?.parse().ok()?, p.next()?);
    (!n.is_empty()).then(|| (x, y, n.to_string()))
}

fn parse_saved(text: &str) -> HashMap<String, (i32, i32)> {
    text.lines().filter_map(parse_line).map(|(x, y, n)| (key(&n), (x, y))).collect()
}

fn saved_text<'a>(items: impl Iterator<Item = (&'a str, (i32, i32))>) -> String {
    items.map(|(n, (x, y))| format!("{x}\t{y}\t{n}\n")).collect()
}

/// How many places of names that are surely gone the file keeps.
const KEPT: usize = 200;

/// The places file for the icons that stand now, followed by the places the file already had of names that are not listed now: a
/// listing that is short for a moment (the public Desktop unreachable, a folder being rewritten by a sync client) must not forget
/// where those icons stood, and a file that comes back (restored from the bin) finds its place again. Of those, at most `KEPT` whose
/// absence is certain (`confirmed_absent`: the file is not there, and its folder could be read) are kept, the oldest (last in the
/// file) dropped first; the others (the file is there but hidden, or its folder cannot be read now) are never dropped.
fn merged_text(now: &[(&str, (i32, i32))], old: &str, confirmed_absent: &dyn Fn(&str) -> bool) -> String {
    let here: HashSet<String> = now.iter().map(|&(n, _)| key(n)).collect();
    let mut seen = HashSet::new();
    let rest: Vec<(i32, i32, String)> = old.lines().filter_map(parse_line).filter(|(_, _, n)| { let k = key(n); !here.contains(&k) && seen.insert(k) }).collect();
    let mut room = KEPT;
    let kept: Vec<(i32, i32, String)> = if rest.len() <= KEPT { rest } else {
        rest.into_iter().filter(|(_, _, n)| !confirmed_absent(n) || room > 0 && { room -= 1; true }).collect()
    };
    saved_text(now.iter().copied()) + &kept.into_iter().map(|(x, y, n)| format!("{x}\t{y}\t{n}\n")).collect::<String>()
}

/// Writes a file whole or not at all: to a name of its own (one per process, so two desktops cannot write one temporary file
/// together) first, then over the old one (a crash or a full disk in between leaves the old places, not an empty file).
fn write_atomic(f: &Path, text: &str) {
    let _ = fs::create_dir_all(f.parent().unwrap_or(f));
    let tmp = f.with_extension(format!("txt.{}.tmp", std::process::id()));
    if fs::write(&tmp, text).is_ok() && fs::rename(&tmp, f).is_ok() { return; }
    let _ = fs::remove_file(&tmp);
}

/// The lock of the places file between desktop processes (rs-shell starts a new one while the old one is still ending): a named mutex.
struct PlacesLock(windows::Win32::Foundation::HANDLE, bool);

impl PlacesLock {
    fn take() -> Option<PlacesLock> {
        use windows::Win32::{Foundation::{WAIT_ABANDONED, WAIT_OBJECT_0}, System::Threading::{CreateMutexW, WaitForSingleObject}};
        // SAFETY: a named mutex of ours. Not getting it in time (3 s) leaves the write unlocked, which is what it was.
        unsafe {
            let m = CreateMutexW(None, false, windows::core::w!(r"Local\WinRust-rust-explorer-desktop-places")).ok()?;
            let r = WaitForSingleObject(m, 3000);
            Some(PlacesLock(m, r == WAIT_OBJECT_0 || r == WAIT_ABANDONED))
        }
    }
}

impl Drop for PlacesLock {
    fn drop(&mut self) {
        // SAFETY: our own mutex, released by the thread that took it and closed once.
        unsafe {
            if self.1 { let _ = windows::Win32::System::Threading::ReleaseMutex(self.0); }
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

/// Reads the places file, makes the new text of it from the old one (`None`: leave it) and writes it, all under the lock: two
/// desktops doing it at once would lose one of the changes.
fn update_places(f: &Path, make: impl FnOnce(&str) -> Option<String>) {
    let _lock = PlacesLock::take();
    if let Some(t) = make(&fs::read_to_string(f).unwrap_or_default()) { write_atomic(f, &t); }
}

/// The text of the places file after the icon `old` was renamed to `new`: its place goes with it. None: the file has no place of it.
fn rename_entry(text: &str, old: &str, new: &str) -> Option<String> {
    let (ko, kn) = (key(old), key(new));
    let at = text.lines().filter_map(parse_line).find(|(_, _, n)| key(n) == ko).map(|(x, y, _)| (x, y))?;
    let rest = text.lines().filter_map(parse_line).filter(|(_, _, n)| { let k = key(n); k != ko && k != kn });
    Some(std::iter::once(format!("{}\t{}\t{new}\n", at.0, at.1)).chain(rest.map(|(x, y, n)| format!("{x}\t{y}\t{n}\n"))).collect())
}

/// An icon was renamed (by us, from its label): the place it had goes to its new name, so it stays where it is.
pub fn renamed(old: &str, new: &str) { update_places(&pos_file(), |text| rename_entry(text, old, new)); }

fn names() -> Vec<String> { ST.with_borrow(|st| st.rows.iter().map(|r| r.name.clone()).collect()) }

/// The primary monitor's icon area corner of the last layout: the zero of the saved positions.
fn origin() -> (i32, i32) { LAST.with_borrow(|l| l.1.first().map_or((0, 0), |a| (a.work.0, a.work.1))) }

/// Icon i's position in screen coordinates (the list's own start at the virtual screen's top left).
fn pos(list: HWND, i: usize) -> (i32, i32) {
    let (x, y) = raw_pos(list, i);
    let (vx, vy, ..) = virt();
    (x + vx, y + vy)
}

/// Icon i's cell's top left in list coordinates. (What the list calls an item's position is the top left of its picture: its cell
/// starts `INSET` before that.)
fn raw_pos(list: HWND, i: usize) -> (i32, i32) {
    let mut p = POINT { x: 0, y: 0 };
    put(list, LVM_GETITEMPOSITION, i, &mut p as *mut _ as isize);
    cell_of_item((p.x, p.y), INSET.get())
}

/// Puts icon i's cell with its top left at `(x, y)` (screen pixels).
fn set_pos(list: HWND, i: usize, cell: (i32, i32)) {
    let (vx, vy, ..) = virt();
    let (x, y) = item_pos_of(cell, (vx, vy), INSET.get());
    let p = POINT { x, y };
    put(list, LVM_SETITEMPOSITION32, i, &p as *const _ as isize);
}

/// The position to give the list for a cell whose top left is `cell` (screen), the list starting at `v` of the screen.
fn item_pos_of(cell: (i32, i32), v: (i32, i32), inset: (i32, i32)) -> (i32, i32) { (cell.0 - v.0 + inset.0, cell.1 - v.1 + inset.1) }

/// The top left of the cell of an item the list says is at `pos`.
fn cell_of_item(pos: (i32, i32), inset: (i32, i32)) -> (i32, i32) { (pos.0 - inset.0, pos.1 - inset.1) }

/// The list takes the position it is given for the top left of an item's picture, and draws the item's cell from `inset` before it
/// (half of what the cell is wider than the picture; a little above it): an icon "at x = 0" is drawn 28 px left of the monitor's
/// edge, its label cut by it. Measured, not computed, from item 0's position and its cell (`bounds`, LVM_GETITEMRECT, which needs the
/// list not scrolled: LVS_NOSCROLL).
fn inset_of(pos: (i32, i32), bounds: (i32, i32)) -> (i32, i32) { (pos.0 - bounds.0, pos.1 - bounds.1) }

/// Takes the inset from the list's first item. No item: what it was.
fn measure_inset(list: HWND) {
    if put(list, LVM_GETITEMCOUNT, 0, 0) < 1 { return; }
    let mut p = POINT { x: 0, y: 0 };
    put(list, LVM_GETITEMPOSITION, 0, &mut p as *mut _ as isize);
    let mut r: RECT = unsafe { std::mem::zeroed() };
    r.left = LVIR_BOUNDS as i32;
    if put(list, LVM_GETITEMRECT, 0, &mut r as *mut _ as isize) == 0 { return; }
    let i = inset_of((p.x, p.y), (r.left, r.top));
    if (0..=4096).contains(&i.0) && (0..=4096).contains(&i.1) { INSET.set(i); }
}

/// Writes every icon's position (after a move or a fresh layout). "Arrange automatically" keeps none: the layout is the
/// sort order, so the positions from before stay put for when it is switched off (which writes them anew).
pub fn save(list: HWND) {
    if view().auto { return; }
    let (ox, oy) = origin();
    let names = names();
    let dir = cur_dir();
    let now: Vec<(&str, (i32, i32))> = HOMED.with_borrow_mut(|h| {
        names.iter().enumerate().map(|(i, n)| {
            let (at, k) = (pos(list, i), key(n));
            let place = saved_place(h.get(&k), at, (ox, oy));
            if place == (at.0 - ox, at.1 - oy) { h.remove(&k); } // moved since (or never put off its place): it is where it wants to be
            (n.as_str(), place)
        }).collect()
    });
    // gone for sure: not there, in a folder that can be read (a name of the public Desktop is a whole path, which `join` takes as it is)
    let gone = |n: &str| { let p = dir.join(n); !p.exists() && p.parent().is_some_and(|d| fs::read_dir(d).is_ok()) };
    update_places(&pos_file(), |old| Some(merged_text(&now, old, &gone)));
}

/// An icon put off its saved place.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Homed {
    /// The place it was saved at, from the primary's icon area corner (what the file keeps).
    wish: (i32, i32),
    /// The monitor that place was on (`Area::id`, 0: not known) and the place's offset from that monitor's icon area corner: with
    /// the monitor back at another position or size the icon goes to the same corner-relative place on it.
    dev: u64,
    off: (i32, i32),
    /// Where it was put (screen).
    put: (i32, i32),
}
/// What a layout gives: where each icon goes, and for those put off their saved place, the place they asked for (screen).
type Planned = (Vec<(i32, i32)>, Vec<Option<(i32, i32)>>);

/// A grid cell (slot): monitor (index into the grid's monitors), column, row.
type Slot = (usize, i32, i32);

/// One monitor's part of the grid: its icon area and how many cells fit in it.
struct Mon { area: Area, cols: i32, rows: i32 }

/// The icon grid: one cell size for all (the list has one DPI, the primary's), and per monitor a block of cells from the
/// top left of its icon area, so an icon stands on a monitor (never in the gap between two) and the primary comes first.
struct Grid { cx: i32, cy: i32, mons: Vec<Mon> }

/// Squared distance from a point to a rectangle (0 inside it).
fn gap2(r: (i32, i32, i32, i32), (x, y): (i32, i32)) -> i64 {
    let (dx, dy) = ((r.0 - x).max(0).max(x - r.2) as i64, (r.1 - y).max(0).max(y - r.3) as i64);
    dx * dx + dy * dy
}
fn d2(a: (i32, i32), b: (i32, i32)) -> i64 { let (dx, dy) = ((a.0 - b.0) as i64, (a.1 - b.1) as i64); dx * dx + dy * dy }

impl Grid {
    /// The grid for the monitors as they are now; remembers them as the layout in force (see `LAST`).
    fn of(list: HWND) -> Grid {
        let s = put(list, LVM_GETITEMSPACING, 0, 0) as u32;
        let (cx, cy) = (((s & 0xFFFF) as i32).max(1), ((s >> 16) as i32).max(1));
        let (vx, vy, ..) = virt();
        let areas = areas();
        LAST.replace(((vx, vy), areas.clone()));
        measure_inset(list);
        Grid::new(cx, cy, &areas)
    }
    fn new(cx: i32, cy: i32, areas: &[Area]) -> Grid {
        let mons = areas.iter().map(|&area| {
            let w = area.work;
            Mon { area, cols: ((w.2 - w.0) / cx).max(1), rows: ((w.3 - w.1) / cy).max(1) }
        }).collect();
        Grid { cx, cy, mons }
    }
    fn all(&self) -> impl Iterator<Item = Slot> + '_ {
        self.mons.iter().enumerate().flat_map(|(m, mo)| (0..mo.cols).flat_map(move |c| (0..mo.rows).map(move |r| (m, c, r))))
    }
    fn at(&self, (m, c, r): Slot) -> (i32, i32) { let w = self.mons[m].area.work; (w.0 + c * self.cx, w.1 + r * self.cy) }
    /// The cell nearest to a position, free or not: on the monitor it is on, else on the nearest one (a gap between
    /// monitors of different sizes, a monitor that is gone), at its nearest edge cell.
    fn snap(&self, (x, y): (i32, i32)) -> Slot {
        let cell = |m: usize, mo: &Mon| {
            let w = mo.area.work;
            (m, (x - w.0 + self.cx / 2).div_euclid(self.cx).clamp(0, mo.cols - 1), (y - w.1 + self.cy / 2).div_euclid(self.cy).clamp(0, mo.rows - 1))
        };
        self.mons.iter().enumerate().map(|(m, mo)| cell(m, mo)).min_by_key(|&c| d2(self.at(c), (x, y))).unwrap_or((0, 0, 0))
    }
    /// The cell a position is on (within half a cell of it); None if it is off every monitor's cells.
    fn on(&self, p: (i32, i32)) -> Option<Slot> {
        let c = self.snap(p);
        let a = self.at(c);
        ((a.0 - p.0).abs() * 2 <= self.cx && (a.1 - p.1).abs() * 2 <= self.cy).then_some(c)
    }
    /// Free cell nearest to `want`; with no wish the first free one: the primary monitor's, going down the columns, like
    /// Windows (the next monitor's only when the primary is full).
    fn free(&self, taken: &HashSet<Slot>, want: Option<(i32, i32)>) -> Slot {
        let all = self.all().filter(|c| !taken.contains(c));
        match want {
            Some(p) => all.min_by_key(|&c| d2(self.at(c), p)),
            None => all.min(),
        }
        .unwrap_or((0, 0, 0))
    }
    /// Where an icon at `p` of the layout `old` goes when the layout is this one: with its monitor's icon area, so the
    /// bar coming or growing keeps every icon on its cell. A monitor that is gone or changed size (no monitor of this
    /// grid has its rectangle) leaves the position as it is, for `snap` to put on the nearest cell.
    fn carry(&self, old: &[Area], p: (i32, i32)) -> (i32, i32) {
        let Some(o) = old.iter().min_by_key(|a| gap2(a.work, p)) else { return p };
        match self.mons.iter().find(|m| m.area.rect == o.rect) {
            Some(m) => (p.0 + m.area.work.0 - o.work.0, p.1 + m.area.work.1 - o.work.1),
            None => p,
        }
    }
}

/// Fills the (non-virtual) desktop list with `n` rows and puts every icon on its saved cell, new ones on free cells. `before`: the
/// names (by `key`) the list had a moment ago.
pub fn fill(list: HWND, n: usize, before: &HashSet<String>) {
    for i in 0..n {
        let mut it: LVITEMW = unsafe { std::mem::zeroed() };
        it.mask = LVIF_TEXT | LVIF_IMAGE;
        it.iItem = i as i32;
        it.pszText = usize::MAX as *mut u16; // LPSTR_TEXTCALLBACKW: text and icon come from LVN_GETDISPINFO
        it.iImage = -1; // I_IMAGECALLBACK
        put(list, LVM_INSERTITEMW, 0, &it as *const _ as isize);
    }
    let was = LAST.with_borrow(|l| l.1.clone());
    let g = Grid::of(list);
    let o = origin();
    let auto = view().auto;
    let names = names();
    let near = if auto { None } else { wanted() };
    let old = if auto { HashMap::new() } else { wishes(saved(), o, near.is_some(), before) };
    let homed = if auto { HashMap::new() } else { HOMED.with_borrow(|h| h.clone()) };
    let fresh = names.iter().any(|n| !old.contains_key(&key(n)));
    let laid = lay_out(&g, o, &names, old, &homed, &was, near);
    for (i, &p) in laid.put.iter().enumerate() { set_pos(list, i, p); }
    HOMED.set(laid.homed);
    if near.is_some() && fresh { WANT.set(None); } // the new icons came: used up
    save(list);
}

/// The monitors or the bar changed (a monitor came, went or resized; the bar came, went or changed its strip): every icon
/// goes with its monitor's icon area, or when its monitor is gone to the nearest free cell of another.
pub fn relayout(list: HWND) {
    let names = names();
    if put(list, LVM_GETITEMCOUNT, 0, 0) as usize != names.len() { return; } // not loaded yet: the first fill lays out
    let (old_v, was) = LAST.take();
    let g = Grid::of(list);
    let o = origin();
    let all = HOMED.with_borrow(|h| h.clone());
    let (mut cur, mut homed) = (HashMap::new(), HashMap::new());
    if !view().auto {
        for (i, n) in names.iter().enumerate() {
            let (x, y) = raw_pos(list, i);
            let (at, k) = ((x + old_v.0, y + old_v.1), key(n));
            match all.get(&k) {
                Some(h) if h.put == at => { homed.insert(k, *h); } // still where it was put: `lay_out` knows what to do with it
                _ => { cur.insert(k, g.carry(&was, at)); }
            }
        }
    }
    let laid = lay_out(&g, o, &names, cur, &homed, &was, None);
    for (i, &p) in laid.put.iter().enumerate() { set_pos(list, i, p); }
    HOMED.set(laid.homed);
    save(list);
}

/// Where each icon goes (screen pixels, in the order of `names`): on its saved cell when that is on a monitor's grid and
/// nobody else has it; the icons whose position is off every grid (a gap between monitors, a monitor that went away) or
/// whose cell is taken on the nearest free cells to where they were; new ones (`near`: where they should appear, such as
/// the point of a drop) on the free cells nearest to it, else the first free cells going down the primary monitor's columns.
/// With nothing saved (arranging automatically) that is the sort order, column after column.
fn plan(g: &Grid, names: &[String], old: &HashMap<String, (i32, i32)>, near: Option<(i32, i32)>) -> Vec<(i32, i32)> { plan_homed(g, names, old, near, &HashMap::new()).0 }

/// [`plan`], and for each icon that was put elsewhere because its place is off every grid, the place it asked for. `kept`: the places
/// (by `key`) of icons that are put off them already and stay so: they ask for them still.
fn plan_homed(g: &Grid, names: &[String], old: &HashMap<String, (i32, i32)>, near: Option<(i32, i32)>, kept: &HashMap<String, (i32, i32)>) -> Planned {
    let mut taken = HashSet::new();
    let mut out = vec![(0, 0); names.len()];
    let mut wish = vec![None; names.len()];
    let (mut moved, mut fresh) = (vec![], vec![]);
    for (i, name) in names.iter().enumerate() {
        match old.get(&key(name)) {
            Some(&p) => match g.on(p) {
                Some(c) if !taken.contains(&c) => { taken.insert(c); out[i] = g.at(c); }
                on => moved.push((i, p, on.is_none())),
            },
            None => fresh.push(i),
        }
    }
    for (i, p, off) in moved {
        let c = g.free(&taken, Some(p));
        taken.insert(c);
        out[i] = g.at(c);
        if off { wish[i] = Some(p); }
    }
    for i in fresh {
        let c = g.free(&taken, near);
        taken.insert(c);
        out[i] = g.at(c);
    }
    for (i, name) in names.iter().enumerate() {
        if let Some(&w) = kept.get(&key(name)) { wish[i] = Some(w); }
    }
    (out, wish)
}

/// The result of a layout: where each icon goes (screen pixels, in the order of the names) and which are put off their saved place.
struct Laid { put: Vec<(i32, i32)>, homed: HashMap<String, Homed> }

/// Where an icon put off its place goes now that `g` is the grid, if its monitor is back: the monitor by its identity (where it is now
/// and as big as it is now: the same place from its corner, kept inside it), or, when the monitor was not known, the saved place
/// if it is on a grid again. `o`: the primary's icon area corner.
fn homed_target(g: &Grid, h: &Homed, o: (i32, i32)) -> Option<(i32, i32)> {
    if h.dev != 0 {
        let w = g.mons.iter().find(|m| m.area.id == h.dev)?.area.work;
        return Some(((w.0 + h.off.0).clamp(w.0, (w.2 - g.cx).max(w.0)), (w.1 + h.off.1).clamp(w.1, (w.3 - g.cy).max(w.1))));
    }
    let p = (h.wish.0 + o.0, h.wish.1 + o.1);
    g.on(p).map(|_| p)
}

/// Lays the icons out. `old`: the places they ask for, by `key`. `homed`: the icons that are put off their places now (by `key`):
/// those whose monitor is back go to it; the others stay on the cell they were put on (a reload, a delete of another icon, a bar
/// strip moving, none of it sends them into the cell that was freed) and go on asking for their place. `was`: the monitors of the
/// layout they were put on (a bar strip that came or went moves their cell with its monitor's icon area).
fn lay_out(g: &Grid, o: (i32, i32), names: &[String], mut old: HashMap<String, (i32, i32)>, homed: &HashMap<String, Homed>, was: &[Area], near: Option<(i32, i32)>) -> Laid {
    let mut kept = HashMap::new();
    for n in names {
        let k = key(n);
        let Some(h) = homed.get(&k) else { continue };
        let wish = (h.wish.0 + o.0, h.wish.1 + o.1);
        match homed_target(g, h, o) {
            Some(p) => { old.insert(k, p); }
            None => {
                let at = g.carry(was, h.put);
                old.insert(k.clone(), if g.on(at).is_some() { at } else { wish });
                kept.insert(k, wish);
            }
        }
    }
    let (put, wish) = plan_homed(g, names, &old, near, &kept);
    let mut out = HashMap::new();
    for ((n, &at), w) in names.iter().zip(&put).zip(&wish) {
        let Some(w) = *w else { continue };
        let k = key(n);
        let h = match homed.get(&k).filter(|_| kept.contains_key(&k)) {
            Some(h) => Homed { put: at, ..*h },
            // a new one: on which monitor did its place lie (none: it did not lie on any, or none was laid out before)
            None => {
                let (dev, off) = was.iter().find(|a| gap2(a.work, w) == 0).map_or((0, (0, 0)), |a| (a.id, (w.0 - a.work.0, w.1 - a.work.1)));
                Homed { wish: (w.0 - o.0, w.1 - o.1), dev, off, put: at }
            }
        };
        out.insert(k, h);
    }
    Laid { put, homed: out }
}

/// What goes into the places file for an icon that stands at `at` (screen), `homed` being what `HOMED` has of it: the place it was
/// saved at when it was put elsewhere and has not been moved since, else where it stands (from the corner `o`).
fn saved_place(homed: Option<&Homed>, at: (i32, i32), o: (i32, i32)) -> (i32, i32) {
    match homed { Some(h) if h.put == at => h.wish, _ => (at.0 - o.0, at.1 - o.1) }
}

/// Which saved places count for this layout: those of `saved` (from the corner `o`), and when new icons are wanted near a point,
/// only those of names that were on the desktop a moment ago (`before`, by `key`): a name that was not is a new icon, whatever the
/// file remembers of it (a deleted "New folder" and the next one).
fn wishes(saved: HashMap<String, (i32, i32)>, (ox, oy): (i32, i32), near: bool, before: &HashSet<String>) -> HashMap<String, (i32, i32)> {
    saved.into_iter().filter(|(n, _)| !near || before.contains(n)).map(|(n, (x, y))| (n, (x + ox, y + oy))).collect()
}

// ---------- moving icons ----------

/// Our own drag of desktop icons starts (`from` in list coordinates).
pub fn drag_start(from: (i32, i32)) { DRAG_FROM.set(Some(from)); DROP_AT.set(None); }
pub fn dragging() -> bool { DRAG_FROM.get().is_some() }
/// Called by the drop target: the drag ended on the desktop itself at screen point `at`.
pub fn dropped_here(at: (i32, i32)) { DROP_AT.set(Some(at)); }

/// After the drag: on a folder icon (not one of the dragged) the selection moves into that folder; anywhere else the
/// icons move by the drag distance (on any monitor), each to the nearest free cell. true = handled here.
pub fn drag_end(h: HWND, list: HWND) -> bool {
    let Some(from) = DRAG_FROM.take() else { return false };
    // normally our drop target recorded where it ended; over a live wallpaper OLE never reaches it (the wallpaper window of
    // another process is under the pointer), so then: the pointer is over our desktop window = the drop was on the desktop
    let at = DROP_AT.take().or_else(|| unsafe {
        let mut c = POINT { x: 0, y: 0 };
        GetCursorPos(&mut c);
        (GetAncestor(WindowFromPoint(c), GA_ROOT) == h).then_some((c.x, c.y))
    });
    let Some(at) = at else { return false };
    let mut pt = POINT { x: at.0, y: at.1 };
    unsafe { ScreenToClient(list, &mut pt) };
    let (_, dir, paths) = selected();
    let mut sel = vec![];
    let mut i = -1isize;
    loop {
        i = put(list, LVM_GETNEXTITEM, i as usize, LVNI_SELECTED as isize);
        if i < 0 { break; }
        sel.push(i as usize);
    }
    // onto a folder icon
    let mut ht: LVHITTESTINFO = unsafe { std::mem::zeroed() };
    ht.pt = pt;
    let tgt = put(list, LVM_HITTEST, 0, &mut ht as *mut _ as isize);
    if tgt >= 0 && !sel.contains(&(tgt as usize)) {
        let target = ST.with_borrow(|st| st.rows.get(tgt as usize).filter(|r| r.dir || r.name == recycle::NAME).map(|r| row_path(&st.dir, &r.name)));
        let paths = without_bin(&paths); // the Recycle Bin itself goes nowhere but along with the pointer
        if let (Some(t), false) = (target, paths.is_empty()) {
            // onto the Recycle Bin: into the bin; onto a folder: into the folder
            if recycle::is_bin(&t) {
                crate::transfer_popup::ask_delete(h as isize, paths, false);
            } else {
                if !crate::jobs::transfer(h as isize, paths, t, true, None) { crate::transfer_popup::job_error("Another file operation is running. Try again.".into()); }
            }
            let _ = dir;
            unsafe { PostMessageW(h, WM_APP, 0, 0) }; // reload: the moved icons are gone from here
            return true;
        }
    }
    let g = Grid::of(list);
    if view().auto { // nothing stays where it was dropped: everything goes back to the order of the sort
        for (i, p) in plan(&g, &names(), &HashMap::new(), None).into_iter().enumerate() { set_pos(list, i, p); }
        return true;
    }
    let n = put(list, LVM_GETITEMCOUNT, 0, 0).max(0) as usize;
    let mut taken: HashSet<Slot> = (0..n).filter(|i| !sel.contains(i)).map(|i| g.snap(pos(list, i))).collect();
    let (dx, dy) = (pt.x - from.0, pt.y - from.1);
    for &i in &sel {
        let (x, y) = pos(list, i);
        let c = g.free(&taken, Some((x + dx, y + dy))); // dropped between monitors or off them: the nearest cell there is
        taken.insert(c);
        set_pos(list, i, g.at(c));
    }
    save(list);
    true
}

// ---------- Wallpaper Engine (and other live wallpapers) ----------
//
// They look for the "Progman" window (that is our desktop's class), send it 0x052C and put their window into the
// "WorkerW" that appears: Windows 11 24H2 has it as a child of Progman, under the icons. Ours is the same, and while it
// holds a wallpaper the icon list turns see-through (colour key) so the wallpaper shows between the icons.

pub unsafe fn spawn_workerw(h: HWND) {
    if WORKERW.get() != 0 && IsWindow(WORKERW.get() as HWND) != 0 { return; }
    let mut r: RECT = std::mem::zeroed();
    GetClientRect(h, &mut r);
    let ww = CreateWindowExW(0, w("WorkerW").as_ptr(), ptr::null(), WS_CHILD | WS_VISIBLE, 0, 0, r.right, r.bottom, h, 0 as _, GetModuleHandleW(ptr::null()), ptr::null());
    SetWindowPos(ww, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); // under the icon list
    WORKERW.set(ww as isize);
}

/// A live wallpaper of another program is showing through the icon list.
pub fn live() -> bool { LIVE.get() }

/// Every couple of seconds: a wallpaper window inside WorkerW = live mode on, none = back to the picture.
pub unsafe fn check_live(list: HWND) {
    let ww = WORKERW.get() as HWND;
    let live = !ww.is_null() && IsWindow(ww) != 0 && !GetWindow(ww, GW_CHILD).is_null();
    if live == LIVE.replace(live) { return; }
    // the list stays "transparent" (its background is what the desktop paints: the key colour while live, see erase()),
    // so it keeps drawing the label shadows; the colour key then cuts the background out
    let ex = GetWindowLongPtrW(list, GWL_EXSTYLE);
    if live {
        SetWindowLongPtrW(list, GWL_EXSTYLE, ex | WS_EX_LAYERED as isize);
        SetLayeredWindowAttributes(list, KEY, 0, LWA_COLORKEY);
    } else {
        SetWindowLongPtrW(list, GWL_EXSTYLE, ex & !(WS_EX_LAYERED as isize));
    }
    InvalidateRect(list, ptr::null(), 1);
}

/// The desktop's background: the key colour while a live wallpaper shows through, else the picture. false = none to paint.
pub unsafe fn erase(dc: HDC, h: HWND) -> bool {
    let (bmp, cw, ch) = WALL.get();
    if LIVE.get() {
        let mut r: RECT = std::mem::zeroed();
        GetClientRect(h, &mut r);
        let b = CreateSolidBrush(KEY);
        FillRect(dc, &r, b);
        DeleteObject(b);
    } else if bmp != 0 {
        wall::paint(dc, bmp, cw, ch);
    } else {
        return false;
    }
    true
}

/// WorkerW without a wallpaper in it shows the picture wallpaper, like the desktop behind it.
pub unsafe extern "system" fn workerw_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if m == WM_ERASEBKGND {
        let (bmp, cw, ch) = WALL.get();
        if bmp != 0 { wall::paint(wp as _, bmp, cw, ch); } else { let mut r: RECT = std::mem::zeroed(); GetClientRect(h, &mut r); FillRect(wp as _, &r, windows_sys::Win32::Graphics::Gdi::GetSysColorBrush(1) as _); }
        return 1;
    }
    DefWindowProcW(h, m, wp, lp)
}

#[cfg(test)]
mod tests {
    use super::{Area, Grid, KEPT, area_of, cell_of_item, inset_of, item_pos_of, key, lay_out, merged_text, parse_saved, plan, rename_entry, saved_place, saved_text, update_places, wishes, write_atomic};
    use std::collections::{HashMap, HashSet};

    /// A monitor of size w x h at (x, y) whose icon area is the whole of it (no bar).
    fn mon(x: i32, y: i32, w: i32, h: i32) -> Area { Area { id: 0, rect: (x, y, x + w, y + h), work: (x, y, x + w, y + h) } }
    /// Cells of 100 x 90, so a 300 x 180 monitor holds 3 x 2.
    fn grid(areas: &[Area]) -> Grid { Grid::new(100, 90, areas) }

    #[test]
    fn grid_cells() {
        let g = grid(&[mon(0, 0, 500, 360)]); // 5 x 4
        assert_eq!(g.snap((0, 0)), (0, 0, 0));
        assert_eq!(g.on((149, 44)), Some((0, 1, 0))); // rounds to the nearest cell
        assert_eq!(g.on((900, 0)), None); // off the grid
        assert_eq!(g.snap((900, 0)), (0, 4, 0)); // ... and its nearest edge cell
        assert_eq!(g.at((0, 4, 3)), (400, 270));
        let mut taken: HashSet<_> = [(0, 0, 0), (0, 0, 1)].into();
        assert_eq!(g.free(&taken, None), (0, 0, 2)); // down the first column first
        taken.insert((0, 2, 2));
        assert_eq!(g.free(&taken, Some((200, 180))), (0, 2, 1)); // nearest free to the wish: cells are taller than wide, so above it (ties: lowest)
    }

    fn names(v: &[&str]) -> Vec<String> { v.iter().map(|s| s.to_string()).collect() }

    #[test]
    fn saved_cells_are_kept_and_the_rest_fills_the_free_ones() {
        let g = grid(&[mon(0, 0, 300, 180)]); // 3 x 2
        let old: HashMap<_, _> = [("b".to_string(), (200, 90)), ("gone".to_string(), (0, 0)), ("off".to_string(), (900, 900))].into();
        // b keeps (2, 1); "off" (its position is off the grid) takes the free cell nearest to where it was, a and c (new) the
        // first free ones down the columns
        let p = plan(&g, &names(&["a", "b", "c", "off"]), &old, None);
        assert_eq!(p, vec![(0, 0), (200, 90), (0, 90), (100, 90)]);
    }

    #[test]
    fn arranging_automatically_ignores_the_saved_cells_and_follows_the_order_down_the_columns() {
        let g = grid(&[mon(0, 0, 300, 180)]);
        let p = plan(&g, &names(&["a", "b", "c", "d"]), &HashMap::new(), None);
        assert_eq!(p, vec![(0, 0), (0, 90), (100, 0), (100, 90)]);
        // the same names with a different sort order: a different layout, whatever was saved
        let p = plan(&g, &names(&["d", "c", "b", "a"]), &[("a".to_string(), (200, 90))].into(), None);
        assert_eq!(p[3], (200, 90)); // not auto: a keeps its cell
        assert_eq!(plan(&g, &names(&["d", "c", "b", "a"]), &HashMap::new(), None)[3], (100, 90)); // auto: it is the fourth
    }

    #[test]
    fn two_monitors_side_by_side_of_different_heights_leave_a_gap_no_icon_stands_in() {
        // primary 500 x 360 at the origin, the second 300 x 180 right of it, its top aligned: below it is a gap
        let g = grid(&[mon(0, 0, 500, 360), mon(500, 0, 300, 180)]);
        assert_eq!(g.on((500, 0)), Some((1, 0, 0))); // the second monitor's first cell
        assert_eq!(g.on((700, 90)), Some((1, 2, 1)));
        assert_eq!(g.on((600, 270)), None); // in the gap under the second monitor
        assert_eq!(g.snap((600, 270)), (1, 1, 1)); // nearest is the second monitor's bottom row (it is closer than the primary)
        assert_eq!(g.snap((450, 300)), (0, 4, 3)); // ... but here the primary's
        assert_eq!(g.at((1, 2, 1)), (700, 90));
        // new icons start on the primary, and go on to the second monitor only when it is full
        let many: Vec<String> = (0..21).map(|i| format!("n{i}")).collect();
        let p = plan(&g, &many, &HashMap::new(), None);
        assert_eq!(p[19], (400, 270)); // the primary's last cell (5 x 4 = 20 cells)
        assert_eq!(p[20], (500, 0)); // the 21st: the second monitor
    }

    #[test]
    fn a_monitor_above_the_primary_and_one_left_of_it_have_negative_coordinates() {
        let g = grid(&[mon(0, 0, 300, 180), mon(0, -180, 300, 180), mon(-300, 0, 300, 180)]);
        assert_eq!(g.on((0, -90)), Some((1, 0, 1)));
        assert_eq!(g.on((-100, 0)), Some((2, 2, 0)));
        // a point between the two outer monitors' corners lands on a cell of a real monitor
        for p in [(-50, -50), (310, 200), (-400, 400), (150, -500)] {
            let c = g.snap(p);
            let a = g.at(c);
            assert!(g.all().any(|x| x == c), "{p:?} -> {c:?} is no cell");
            assert!(g.mons.iter().any(|m| a.0 >= m.area.work.0 && a.0 < m.area.work.2 && a.1 >= m.area.work.1 && a.1 < m.area.work.3));
        }
    }

    #[test]
    fn icons_of_a_removed_monitor_snap_to_the_nearest_free_cells_of_the_rest() {
        let both = grid(&[mon(0, 0, 300, 180), mon(300, 0, 300, 180)]);
        let names = names(&["a", "b", "c", "d"]);
        // a and b on the second monitor (x >= 300), c and d on the primary
        let old: HashMap<_, _> = [("a", (300, 0)), ("b", (400, 90)), ("c", (0, 0)), ("d", (100, 0))].map(|(n, p)| (n.to_string(), p)).into();
        assert_eq!(plan(&both, &names, &old, None), vec![(300, 0), (400, 90), (0, 0), (100, 0)]); // unchanged while both are there
        let one = grid(&[mon(0, 0, 300, 180)]); // the second one is unplugged
        let p = plan(&one, &names, &old, None);
        assert_eq!(p[2], (0, 0));
        assert_eq!(p[3], (100, 0)); // the ones that stayed keep their cells
        assert_eq!(p[0], (200, 0)); // a: the nearest free cell to (300, 0) is the primary's right column, top
        assert_eq!(p[1], (200, 90)); // b: next to it
        assert_eq!(p.iter().collect::<HashSet<_>>().len(), 4, "no two icons on one cell");
    }

    #[test]
    fn the_bar_changing_moves_the_icons_with_their_monitor_and_a_gone_monitor_does_not() {
        let before = [mon(0, 0, 300, 180), mon(300, 0, 300, 180)];
        // a bar appears on the primary: its icon area starts 40 px lower; the second monitor is unchanged
        let mut after = before;
        after[0].work.1 += 40;
        let g = grid(&after);
        assert_eq!(g.carry(&before, (100, 90)), (100, 130)); // on the primary: down with the area, so the same cell
        assert_eq!(g.carry(&before, (400, 0)), (400, 0)); // on the second monitor: where it was
        // a monitor that changed size is no longer there: the position is left for `snap`
        let g = grid(&[mon(0, 0, 300, 180), mon(300, 0, 200, 180)]);
        assert_eq!(g.carry(&before, (400, 90)), (400, 90));
        assert_eq!(g.carry(&[], (5, 6)), (5, 6));
    }

    #[test]
    fn new_icons_appear_near_the_drop_point_on_any_monitor() {
        let g = grid(&[mon(0, 0, 300, 180), mon(300, 0, 300, 180)]);
        let old: HashMap<_, _> = [("a".to_string(), (400, 90))].into();
        // two dropped files at the second monitor's (410, 10): a is on a cell near it, they take the free ones around it
        let p = plan(&g, &names(&["a", "x", "y"]), &old, Some((410, 10)));
        assert_eq!(p[0], (400, 90));
        assert_eq!(p[1], (400, 0));
        assert_eq!(p[2], (500, 0)); // then the next nearest
        // without a wish they go to the primary
        assert_eq!(plan(&g, &names(&["a", "x"]), &old, None)[1], (0, 0));
    }

    #[test]
    fn the_bar_strips_shape_each_monitors_icon_area() {
        // no bar: a small gap at the top and bottom
        let a = area_of((1920, 0, 3840, 1080), (1920, 0, 3840, 1080), false);
        assert_eq!(a.work, (1920, 8, 3840, 1072));
        // a bar reserving 40 px on top, another 36 px at the bottom
        let a = area_of((0, 0, 2560, 1440), (0, 40, 2560, 1404), false);
        assert_eq!(a.work, (0, 48, 2560, 1400));
        // the dock floats over the bottom edge without reserving: a fixed gap
        let a = area_of((0, 0, 1920, 1080), (0, 0, 1920, 1080), true);
        assert_eq!(a.work, (0, 8, 1920, 1028));
        // a side bar's strip is outside the work area already
        assert_eq!(area_of((0, 0, 1920, 1080), (60, 0, 1920, 1080), false).work.0, 60);
    }

    /// The user's real layout: the primary 2560 x 1440 with the bar's strip, a second 1920 x 1080 monitor LEFT of it and 204 px higher.
    fn user_layout() -> [Area; 2] {
        [Area { id: 11, ..area_of((0, 0, 2560, 1440), (0, 0, 2560, 1378), false) }, Area { id: 22, ..area_of((-1920, -204, 0, 876), (-1920, -204, 0, 814), false) }]
    }

    /// The desktop as a whole, as `fill` and `save` make it: the layout, the file's text and what is homed.
    struct Desk { areas: Vec<Area>, o: (i32, i32), text: String, homed: HashMap<String, super::Homed>, cell: (i32, i32) }

    impl Desk {
        fn new(areas: Vec<Area>) -> Desk { let o = (areas[0].work.0, areas[0].work.1); Desk { areas, o, text: String::new(), homed: HashMap::new(), cell: (104, 112) } }
        /// A load of the folder with these names (`before`: what was there a moment ago; `near`: where new icons are wanted).
        fn show(&mut self, names: &[String], before: &[String], near: Option<(i32, i32)>) -> HashMap<String, (i32, i32)> {
            let g = Grid::new(self.cell.0, self.cell.1, &self.areas);
            let before: HashSet<String> = before.iter().map(|n| key(n)).collect();
            let old = wishes(parse_saved(&self.text), self.o, near.is_some(), &before);
            let laid = lay_out(&g, self.o, names, old, &self.homed, &self.areas, near);
            self.homed = laid.homed;
            let now: Vec<(&str, (i32, i32))> = names.iter().zip(&laid.put).map(|(n, &at)| (n.as_str(), saved_place(self.homed.get(&key(n)), at, self.o))).collect();
            self.text = merged_text(&now, &self.text, &|_| true);
            names.iter().cloned().zip(laid.put).collect()
        }
        /// The monitors change (the list is laid out again from where the icons stand, like `relayout`).
        fn relayout(&mut self, areas: Vec<Area>, names: &[String], at: &HashMap<String, (i32, i32)>) -> HashMap<String, (i32, i32)> {
            let g = Grid::new(self.cell.0, self.cell.1, &areas);
            let o = (areas[0].work.0, areas[0].work.1);
            let (mut cur, mut homed) = (HashMap::new(), HashMap::new());
            for n in names {
                match self.homed.get(&key(n)) {
                    Some(h) if h.put == at[n] => { homed.insert(key(n), *h); }
                    _ => { cur.insert(key(n), g.carry(&self.areas, at[n])); }
                }
            }
            let laid = lay_out(&g, o, names, cur, &homed, &self.areas, None);
            self.areas = areas;
            self.o = o;
            self.homed = laid.homed;
            let now: Vec<(&str, (i32, i32))> = names.iter().zip(&laid.put).map(|(n, &at)| (n.as_str(), saved_place(self.homed.get(&key(n)), at, o))).collect();
            self.text = merged_text(&now, &self.text, &|_| true);
            names.iter().cloned().zip(laid.put).collect()
        }
    }

    fn user_desk() -> (Desk, Vec<String>, HashMap<String, (i32, i32)>) {
        let mut d = Desk::new(user_layout().to_vec());
        let ns: Vec<String> = (0..24).map(|i| format!("f{i:02}")).collect();
        let g = Grid::new(d.cell.0, d.cell.1, &d.areas);
        // half of them on the left monitor (the second of the grid's monitors), half on the primary
        let seeded: Vec<(&str, (i32, i32))> = ns.iter().enumerate().map(|(i, n)| {
            let k = (i / 2) as i32;
            let p = g.at((if i % 2 == 0 { 1 } else { 0 }, k % 5, k / 5));
            (n.as_str(), (p.0 - d.o.0, p.1 - d.o.1))
        }).collect();
        d.text = saved_text(seeded.iter().copied());
        let at = d.show(&ns, &ns, None);
        (d, ns, at)
    }

    #[test]
    fn deleting_renaming_or_adding_one_icon_moves_no_other_and_keeps_every_icon_on_its_own_monitor() {
        let (mut d, ns, at) = user_desk();
        let g = Grid::new(104, 112, &d.areas);
        let mon = |p: (i32, i32)| g.on(p).map(|c| c.0);
        for (i, n) in ns.iter().enumerate() { assert_eq!(mon(at[n]), Some(if i % 2 == 0 { 1 } else { 0 }), "{n} starts on the wrong monitor"); }
        // a delete on the left monitor, then one on the primary: a reload each (the watcher's, or the one after our own operation)
        let mut now = ns.clone();
        for gone in ["f04", "f05"] {
            let before = now.clone();
            now.retain(|n| n != gone);
            let shown = d.show(&now, &before, None);
            for n in &now { assert_eq!(shown[n], at[n], "{n} moved when {gone} was deleted"); }
        }
        // our own rename of f06 (left monitor): the place goes with the name
        d.text = rename_entry(&d.text, "f06", "g06").unwrap();
        let before = now.clone();
        now.iter_mut().for_each(|n| if n == "f06" { *n = "g06".into(); });
        let after = d.show(&now, &before, None);
        assert_eq!(after["g06"], at["f06"], "the renamed icon moved");
        for n in now.iter().filter(|n| *n != "g06") { assert_eq!(after[n], at[n], "{n} moved when f06 was renamed"); }
        // a new file with nothing said about where: the first free cell of the primary, nobody else moves
        let before = now.clone();
        now.push("new.txt".into());
        let after = d.show(&now, &before, None);
        assert_eq!(mon(after["new.txt"]), Some(0));
        for n in before.iter().filter(|n| *n != "g06") { assert_eq!(after[n], at[n], "{n} moved when a file appeared"); }
        // a new file made from the menu opened on the left monitor goes near that point, there
        let before = now.clone();
        now.push("made.txt".into());
        let click = g.at((1, 12, 5));
        let after = d.show(&now, &before, Some(click));
        assert_eq!(mon(after["made.txt"]), Some(1));
        assert!((after["made.txt"].0 - click.0).abs() <= 104 && (after["made.txt"].1 - click.1).abs() <= 112, "{:?} is not near {click:?}", after["made.txt"]);
        for n in before.iter().filter(|n| at.contains_key(*n) && *n != "g06") { assert_eq!(after[n], at[n], "{n} moved when made.txt appeared"); }
        // no two on one cell
        assert_eq!(after.values().collect::<HashSet<_>>().len(), after.len());
    }

    #[test]
    fn a_deleted_files_place_is_not_taken_by_a_new_file_of_the_same_name_made_from_the_menu() {
        let (mut d, ns, at) = user_desk();
        let g = Grid::new(104, 112, &d.areas);
        let mut now = ns.clone();
        now.retain(|n| n != "f00"); // f00 stood on the left monitor's first cell
        d.show(&now, &ns, None);
        assert!(d.text.lines().any(|l| l.ends_with("\tf00")), "the file keeps the place of what is not listed");
        // a new "f00" is made from the menu on the primary: it goes there, not back to the old cell on the left monitor
        let before = now.clone();
        now.push("f00".into());
        let click = g.at((0, 20, 8));
        let after = d.show(&now, &before, Some(click));
        assert_ne!(after["f00"], at["f00"]);
        assert_eq!(g.on(after["f00"]).map(|c| c.0), Some(0));
        // restored from the bin (nothing wanted near anywhere): back on its own cell
        let mut d2 = Desk::new(user_layout().to_vec());
        d2.text = saved_text([("f00", (-1920 - d2.o.0, -196 - d2.o.1))].into_iter());
        assert_eq!(d2.show(&names(&["f00"]), &[], None)["f00"], (-1920, -196));
    }

    #[test]
    fn a_monitor_that_goes_and_comes_back_takes_its_icons_with_it_again() {
        let (mut d, ns, at) = user_desk();
        let both = d.areas.clone();
        // the left monitor is gone (sleep, a cable): its icons are put on the primary, none on another's cell, the primary's stay
        let one = vec![both[0]];
        let shown = d.relayout(one.clone(), &ns, &at);
        assert_eq!(shown.values().collect::<HashSet<_>>().len(), ns.len(), "two icons on one cell");
        let g1 = Grid::new(104, 112, &one);
        for (i, n) in ns.iter().enumerate() {
            assert!(g1.on(shown[n]).is_some(), "{n} is off the primary");
            if i % 2 == 1 { assert_eq!(shown[n], at[n], "{n} was on the primary and moved"); }
        }
        // the file still says where they were
        let saved = parse_saved(&d.text);
        let g = Grid::new(104, 112, &both);
        for (i, n) in ns.iter().enumerate().filter(|(i, _)| i % 2 == 0) {
            assert_eq!((saved[n].0 + both[0].work.0, saved[n].1 + both[0].work.1), at[n], "{n} lost its saved place (item {i})");
        }
        // a restart in between (the file alone) puts them the same way, and the monitor's return puts them back
        let restarted = { let mut r = Desk::new(one.clone()); r.text = d.text.clone(); r.show(&ns, &ns, None) };
        assert_eq!(restarted, shown, "a restart without the monitor lays out differently");
        let back = d.relayout(both.clone(), &ns, &shown);
        assert_eq!(back, at, "the icons did not go back to their monitor");
        assert!(ns.iter().all(|n| g.on(back[n]).is_some()));
    }

    #[test]
    fn an_icon_moved_by_the_user_while_its_monitor_is_away_stays_where_it_was_put() {
        let (mut d, ns, at) = user_desk();
        let both = d.areas.clone();
        let one = vec![both[0]];
        let shown = d.relayout(one.clone(), &ns, &at);
        // f00 was on the left monitor; it is dragged to a free cell of the primary (what `save` then writes is where it stands)
        let free = Grid::new(104, 112, &one).at((0, 23, 11));
        assert!(!shown.values().any(|&p| p == free));
        let mut moved = shown.clone();
        moved.insert("f00".into(), free);
        d.homed.remove("f00");
        let now: Vec<(&str, (i32, i32))> = ns.iter().map(|n| (n.as_str(), saved_place(d.homed.get(n), moved[n], d.o))).collect();
        d.text = merged_text(&now, &d.text, &|_| true);
        let back = d.relayout(both, &ns, &moved);
        assert_eq!(back["f00"], free);
        assert_eq!(back["f02"], at["f02"], "the others still go back");
    }

    #[test]
    fn every_cell_of_every_icon_size_lies_wholly_inside_one_monitors_icon_area() {
        for scale in [100, 125, 150, 200] {
            for (cx, cy) in [(76, 64), (88, 96), (104, 112)] {
                let (cx, cy) = (cx * scale / 100, cy * scale / 100);
                let ar = user_layout();
                let g = Grid::new(cx, cy, &ar);
                let mut seen = HashSet::new();
                for slot in g.all() {
                    let (x, y) = g.at(slot);
                    let (r, w) = (ar[slot.0].rect, ar[slot.0].work);
                    assert!(x >= w.0 && y >= w.1 && x + cx <= w.2 && y + cy <= w.3, "{slot:?} of {cx} x {cy} sticks out of {w:?}");
                    assert!(x >= r.0 && y >= r.1 && x + cx <= r.2 && y + cy <= r.3);
                    assert!(seen.insert((x, y)));
                }
            }
        }
    }

    #[test]
    fn the_list_is_given_the_pictures_corner_so_the_cells_edge_stays_on_the_monitor() {
        // the list's item 0 was at (1920, 212) and its cell began at (1892, 210): the picture is 28 px in and 2 down
        let inset = inset_of((1920, 212), (1892, 210));
        assert_eq!(inset, (28, 2));
        // the primary's first cell, at the screen's (0, 8), the list starting at (-1920, -204)
        let p = item_pos_of((0, 8), (-1920, -204), inset);
        assert_eq!(p, (1948, 214));
        assert_eq!(p.0 - inset.0, 1920, "the cell starts at the primary's left edge (list x 1920), not 28 px before it");
        assert_eq!(cell_of_item(p, inset), (1920, 212));
        assert_eq!(item_pos_of((-1920, -196), (-1920, -204), inset), (28, 10)); // the left monitor's own first cell
    }

    #[test]
    fn places_of_names_not_listed_now_are_kept_unless_the_file_is_full_of_them() {
        let old = "10\t20\ta\n30\t40\tb\n50\t60\tc\ngarbled\n70\t80\tb\n";
        // a short listing (only a): b and c stay, once each, and a is the listing's
        let t = merged_text(&[("a", (1, 2))], old, &|_| true);
        assert_eq!(t, "1\t2\ta\n30\t40\tb\n50\t60\tc\n");
        // the places come back with the names
        let all = parse_saved(&t);
        assert_eq!((all["b"], all["c"]), ((30, 40), (50, 60)));
        // an empty listing forgets nothing
        assert_eq!(merged_text(&[], old, &|_| true), "10\t20\ta\n30\t40\tb\n50\t60\tc\n");
        // and the kept ones are limited
        let many: String = (0..KEPT + 50).map(|i| format!("{i}\t0\tn{i}\n")).collect();
        assert_eq!(merged_text(&[("a", (0, 0))], &many, &|_| true).lines().count(), KEPT + 1);
        // names of a folder that could not be listed (the public Desktop) are never dropped, however many; the cap is for the gone ones
        let pubs: String = (0..KEPT + 30).map(|i| format!("{i}\t0\tC:\\pub\\n{i}\n")).collect();
        let mixed = format!("{many}{pubs}");
        let t = merged_text(&[("a", (0, 0))], &mixed, &|n| !n.starts_with("C:"));
        assert_eq!(t.lines().filter(|l| l.contains("C:\\pub")).count(), KEPT + 30, "a place of a name that may still be there was dropped");
        assert_eq!(t.lines().filter(|l| !l.contains("C:\\pub")).count(), KEPT + 1, "the ones that are gone for sure are capped");
        assert!(t.contains("\tn0\n") && !t.contains("\tn249\n"), "the oldest go first");
    }

    #[test]
    fn the_file_is_written_whole_over_the_old_one() {
        let d = std::env::temp_dir().join(format!("rx-places-{}", std::process::id()));
        let f = d.join("sub").join("desktop-icons.txt");
        write_atomic(&f, "1\t2\ta\n");
        write_atomic(&f, "3\t4\tb\n");
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "3\t4\tb\n");
        assert!(std::fs::read_dir(f.parent().unwrap()).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().ends_with(".tmp")), "a temporary file is left behind");
        // a place the file cannot be written at (a folder is there): the old stays and nothing is left over
        let blocked = d.join("blocked.txt");
        std::fs::create_dir_all(&blocked).unwrap();
        write_atomic(&blocked, "x");
        assert!(blocked.is_dir());
        assert!(std::fs::read_dir(&d).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().ends_with(".tmp")));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_rename_carries_the_place_and_drops_a_stale_one_of_the_new_name() {
        let t = "1\t2\ta\n3\t4\tb\n5\t6\tc\n";
        assert_eq!(rename_entry(t, "b", "c").unwrap(), "3\t4\tc\n1\t2\ta\n");
        assert_eq!(rename_entry(t, "zz", "c"), None);
        assert_eq!(rename_entry("1\t2\ttab\tname\n", "tab\tname", "x y").unwrap(), "1\t2\tx y\n");
    }

    #[test]
    fn places_from_other_origins_or_off_every_monitor_end_on_distinct_cells_of_the_monitors() {
        let ar = user_layout();
        let g = Grid::new(104, 112, &ar);
        let ns: Vec<String> = (0..60).map(|i| format!("n{i:02}")).collect();
        let mut seed = 12345u64;
        let mut next = move |m: i64| { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); ((seed >> 33) as i64 % m) as i32 };
        for style in 0..4 {
            let old: HashMap<String, (i32, i32)> = ns.iter().enumerate().map(|(i, n)| (n.clone(), match style {
                0 => (next(12000) - 6000, next(8000) - 4000), // anywhere
                1 => (next(5) * 104 + 1920, next(8) * 112 + 336), // the list's client coordinates of an older build: the primary's corner at 1920
                2 => (0, 336), // everything on one cell
                _ => (i as i32 * 3 - 90, 5), // a smear along a line
            })).collect();
            let p = plan(&g, &ns, &old, None);
            assert_eq!(p.iter().collect::<HashSet<_>>().len(), ns.len(), "style {style}: two icons on one cell");
            for &(x, y) in &p {
                assert!(ar.iter().any(|a| x >= a.work.0 && y >= a.work.1 && x + 104 <= a.work.2 && y + 112 <= a.work.3), "style {style}: ({x}, {y}) is not inside a monitor");
            }
        }
    }

    #[test]
    fn two_desktops_writing_the_places_at_once_lose_no_change() {
        let d = std::env::temp_dir().join(format!("rx-places-lock-{}", std::process::id()));
        let f = d.join("desktop-icons.txt");
        let threads: Vec<_> = (0..4).map(|t| {
            let f = f.clone();
            std::thread::spawn(move || for i in 0..25 { update_places(&f, |old| Some(format!("{old}{i}\t{t}\tn{t}-{i}\n"))); })
        }).collect();
        for t in threads { t.join().unwrap(); }
        assert_eq!(std::fs::read_to_string(&f).unwrap().lines().count(), 100, "an update was lost");
        assert!(std::fs::read_dir(&d).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().ends_with(".tmp")));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn while_a_monitor_is_away_a_delete_moves_no_re_homed_icon_into_the_freed_cell() {
        let (mut d, ns, at) = user_desk();
        let one = vec![d.areas[0]];
        let shown = d.relayout(one, &ns, &at);
        // an icon of the primary is deleted, and one that was re-homed: a reload each; nobody else changes cell
        let mut now = ns.clone();
        for gone in ["f01", "f04"] {
            let before = now.clone();
            now.retain(|n| n != gone);
            let after = d.show(&now, &before, None);
            for n in &now { assert_eq!(after[n], shown[n], "{n} moved into a freed cell when {gone} was deleted"); }
        }
        // and a restart with the monitor still away lays the rest out the same (from the file alone, the wishes being in it)
        // while the monitor's return takes the re-homed ones back, whatever was deleted
        let back = d.relayout(user_layout().to_vec(), &now, &now.iter().map(|n| (n.clone(), shown[n])).collect());
        for n in &now { assert_eq!(back[n], at[n], "{n} did not go back"); }
    }

    #[test]
    fn a_monitor_that_comes_back_elsewhere_or_at_another_size_gets_its_icons_on_its_own_grid() {
        let (mut d, ns, at) = user_desk();
        let both = d.areas.clone();
        let shown = d.relayout(vec![both[0]], &ns, &at);
        // the left monitor (id 22) returns above the primary, and smaller: 1280 x 720 at (0, -720)
        let back_at = Area { id: 22, ..area_of((0, -720, 1280, 0), (0, -720, 1280, 0), false) };
        let g = Grid::new(104, 112, &[both[0], back_at]);
        let back = d.relayout(vec![both[0], back_at], &ns, &shown);
        for (i, n) in ns.iter().enumerate() {
            let c = g.on(back[n]).unwrap_or_else(|| panic!("{n} is off the grid"));
            assert_eq!(c.0, if i % 2 == 0 { 1 } else { 0 }, "{n} is on the wrong monitor");
        }
        assert_eq!(back.values().collect::<HashSet<_>>().len(), ns.len(), "two icons on one cell");
        for (i, n) in ns.iter().enumerate().filter(|(i, _)| i % 2 == 1) { assert_eq!(back[n], at[n], "{n} (item {i}) of the primary moved"); }
        // a monitor of the same name that comes back full of icons of its own does not push the saved places off the grid: the cells nearest
        let again = d.relayout(vec![both[0], back_at], &ns, &back);
        assert_eq!(again, back, "a second layout changed it");
    }

    #[test]
    fn a_name_is_the_same_whatever_its_letter_case() {
        let (mut d, ns, at) = user_desk();
        // another program renames f04 to F04: no new icon
        let before = ns.clone();
        let mut now = ns.clone();
        now[4] = "F04".into();
        let after = d.show(&now, &before, None);
        assert_eq!(after["F04"], at["f04"], "the renamed icon lost its place");
        for n in now.iter().filter(|n| *n != "F04") { assert_eq!(after[n], at[n]); }
        assert!(d.text.lines().filter(|l| l.to_lowercase().ends_with("\tf04")).count() == 1, "one line for it: {}", d.text);
        // the same through our own rename
        assert_eq!(rename_entry("1\t2\tReport.txt\n", "report.TXT", "Final.txt").unwrap(), "1\t2\tFinal.txt\n");
        // the public Desktop's items are whole paths: not the same as a plain name of the user's
        assert_ne!(key("Steam.lnk"), key(r"C:\Users\Public\Desktop\Steam.lnk"));
    }

    #[test]
    fn positions_survive_the_file_both_ways_with_negative_coordinates_and_odd_names() {
        let items = [("a.txt", (0, 0)), ("New folder (2)", (-300, 90)), ("tab\u{e9} \u{65e5}\u{672c}.lnk", (4000, -180))];
        let text = saved_text(items.iter().map(|&(n, p)| (n, p)));
        let back = parse_saved(&text);
        assert_eq!(back.len(), 3);
        for (n, p) in items { assert_eq!(back[&key(n)], p); }
        // a file from before the second monitor read the same way, and a garbled line is skipped
        assert_eq!(parse_saved("76\t64\tx\nnot a line\n\t\t\n")["x"], (76, 64));
        // and the cells come out the same after the round trip
        let g = grid(&[mon(0, 0, 500, 360), mon(500, 0, 300, 180)]);
        let ns = names(&["p", "q"]);
        let old: HashMap<_, _> = [("p".to_string(), (200, 90)), ("q".to_string(), (700, 90))].into();
        let first = plan(&g, &ns, &old, None);
        let again = parse_saved(&saved_text(ns.iter().zip(&first).map(|(n, &p)| (n.as_str(), p))));
        assert_eq!(plan(&g, &ns, &again, None), first);
    }
}
