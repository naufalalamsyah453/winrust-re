//! The desktop's drop target: files dragged onto it, or onto one of its folder icons.

use std::{ffi::c_void, path::PathBuf};
use windows::{core::*, Win32::{Foundation::*, System::{Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IDataObject}, Ole::*, SystemServices::MODIFIERKEYS_FLAGS}, UI::{Shell::{CLSID_DragDropHelper, IDropTargetHelper}, WindowsAndMessaging::*}}};

use crate::sh::hdrop_paths;

#[implement(IDropTarget)]
struct DropT { main: isize, own: isize, dragged: std::cell::RefCell<Vec<PathBuf>>, lit: std::cell::Cell<isize>, from_bin: std::cell::Cell<bool>, helper: Option<IDropTargetHelper> }

/// Whether what is dragged is items of the Recycle Bin (their `$R` files, see `sh::drag`): they go into a folder as a move, under their
/// old names, and onto the bin itself (or anywhere that is no folder) nothing happens.
fn from_bin(paths: &[PathBuf]) -> bool {
    !paths.is_empty() && paths.iter().all(|p| crate::recycle::is_bin_data(p))
}

/// The effect of dropping items of the bin (`data`, their `$R` files) on `to`: a move into a folder of the drive they are on; anything
/// else (the bin itself, an archive, another drive: that is Restore's) is no drop.
fn bin_effect(data: &[PathBuf], to: Option<&std::path::Path>) -> DROPEFFECT {
    if to.is_some_and(|t| !crate::recycle::is_bin(t) && data.iter().all(|d| crate::recycle::same_drive(d, t))) { DROPEFFECT_MOVE } else { DROPEFFECT_NONE }
}

/// Puts items of the bin into `to` on a worker (across drives it is a copy of whatever they hold) and has the desktop listed again; what
/// failed is said the way the file manager says it.
fn take_from_bin(main: isize, ids: Vec<PathBuf>, to: PathBuf) {
    std::thread::spawn(move || {
        let done = crate::recycle::run_into(&ids, &to);
        if !done.failed.is_empty() {
            crate::warn(main as *mut c_void, &crate::fm::bin::done_text(&done));
        }
        unsafe { let _ = PostMessageW(Some(HWND(main as *mut c_void)), WM_APP, WPARAM(0), LPARAM(0)); }
    });
}

/// Same drive moves, another drive copies, Ctrl forces a copy, like Explorer.
fn copies(k: MODIFIERKEYS_FLAGS, from: Option<&PathBuf>, to: &std::path::Path) -> bool {
    k.0 & 8 != 0 || from.and_then(|p| p.components().next()) != to.components().next() // 8 = MK_CONTROL
}

/// What a drop onto `to` really has to do: nothing for a folder onto itself, or a move into the folder it is in.
pub(super) fn to_do(paths: Vec<PathBuf>, to: &std::path::Path, copy: bool) -> Vec<PathBuf> {
    paths.into_iter().filter(|p| p != to && (copy || p.parent() != Some(to))).collect()
}

/// What a drop on the Recycle Bin answers the source: a move when the files were deleted, nothing when they were not.
fn bin_drop_effect(deleted: bool) -> DROPEFFECT {
    if deleted { DROPEFFECT_MOVE } else { DROPEFFECT_NONE }
}

impl DropT {
    /// The folder a drop at screen point `pt` goes into, lighting what the pointer is over (#187): a folder icon,
    /// else the folder the desktop shows.
    fn target(&self, pt: &POINTL) -> Option<PathBuf> {
        use windows_sys::Win32::{Foundation::POINT, Graphics::Gdi::ScreenToClient};
        let mut p = POINT { x: pt.x, y: pt.y };
        let list = super::ST.with_borrow(|st| st.list);
        unsafe { ScreenToClient(list, &mut p) };
        let mut ht: super::LVHITTESTINFO = unsafe { std::mem::zeroed() };
        ht.pt = p;
        let i = super::put(list, super::LVM_HITTEST, 0, &mut ht as *mut _ as isize);
        // a folder icon, or the Recycle Bin's
        let row = super::ST.with_borrow(|st| usize::try_from(i).ok().and_then(|i| st.rows.get(i)).filter(|r| (r.dir || r.name == crate::recycle::NAME) && !r.hdr).map(|r| super::row_path(&st.dir, &r.name)));
        // a folder that is being dragged is no target for itself
        let row = row.filter(|t| !self.dragged.borrow().contains(t));
        self.light(if row.is_some() { i } else { -1 });
        if super::in_zip() { return None; } // nothing can be dropped into an archive
        Some(row.unwrap_or_else(super::cur_dir))
    }

    fn light(&self, i: isize) {
        let old = self.lit.replace(i);
        if old == i { return; }
        let list = super::ST.with_borrow(|st| st.list);
        for (row, state) in [(old, 0), (i, super::LVIS_DROPHILITED)] {
            if row < 0 { continue; }
            let mut it: super::LVITEMW = unsafe { std::mem::zeroed() };
            it.stateMask = super::LVIS_DROPHILITED;
            it.state = state;
            super::put(list, super::LVM_SETITEMSTATE, row as usize, &it as *const _ as isize);
            super::put(list, super::LVM_REDRAWITEMS, row as usize, row);
        }
    }

    /// Tells the shell's drag picture (the translucent icon next to the pointer) where the drag is and what it is going to do.
    fn follow(&self, pt: &POINTL, e: DROPEFFECT, enter: Option<&IDataObject>) {
        let Some(h) = &self.helper else { return };
        let p = POINT { x: pt.x, y: pt.y };
        unsafe {
            let _ = match enter { Some(o) => h.DragEnter(HWND(self.own as *mut c_void), o, &p, e), None => h.DragOver(&p, e) };
        }
    }

    /// The drop is decided with the effect `e`: the picture goes (before a file operation that may ask something).
    fn dropped(&self, o: &Ref<'_, IDataObject>, pt: &POINTL, e: DROPEFFECT) {
        if let (Some(h), Ok(obj)) = (&self.helper, o.ok()) {
            let p = POINT { x: pt.x, y: pt.y };
            unsafe { let _ = h.Drop(obj, &p, e); }
        }
    }

    unsafe fn offer(&self, k: MODIFIERKEYS_FLAGS, pt: &POINTL, e: *mut DROPEFFECT) {
        let to = self.target(pt);
        if self.from_bin.get() {
            unsafe { *e = bin_effect(&self.dragged.borrow(), to.as_deref()) };
            return;
        }
        unsafe {
            *e = match to {
                None => DROPEFFECT_NONE,
                Some(to) if crate::recycle::is_bin(&to) => DROPEFFECT_MOVE, // into the bin: it can be undone, as in Explorer
                Some(to) if copies(k, self.dragged.borrow().first(), &to) => DROPEFFECT_COPY,
                Some(_) => DROPEFFECT_MOVE,
            }
        };
    }
}

impl IDropTarget_Impl for DropT_Impl {
    fn DragEnter(&self, o: Ref<'_, IDataObject>, k: MODIFIERKEYS_FLAGS, pt: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        *self.dragged.borrow_mut() = o.ok().and_then(hdrop_paths).unwrap_or_default();
        self.from_bin.set(from_bin(&self.dragged.borrow()));
        unsafe { self.offer(k, pt, e) };
        if let Ok(obj) = o.ok() { self.follow(pt, unsafe { *e }, Some(obj)); }
        Ok(())
    }
    fn DragOver(&self, k: MODIFIERKEYS_FLAGS, pt: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        unsafe { self.offer(k, pt, e) };
        self.follow(pt, unsafe { *e }, None);
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        self.light(-1);
        if let Some(h) = &self.helper { unsafe { let _ = h.DragLeave(); } }
        Ok(())
    }
    fn Drop(&self, o: Ref<'_, IDataObject>, k: MODIFIERKEYS_FLAGS, pt: &POINTL, e: *mut DROPEFFECT) -> Result<()> {
        let to = self.target(pt);
        self.light(-1);
        if super::desk::dragging() {
            // desktop icons dropped back on the desktop: a move of the icons, not of the files (the dragger finishes it)
            super::desk::dropped_here((pt.x, pt.y));
            unsafe { *e = DROPEFFECT_NONE };
            self.dropped(&o, pt, DROPEFFECT_NONE);
            return Ok(());
        }
        let Some(to) = to else { // nothing can be dropped into an archive here
            unsafe { *e = DROPEFFECT_NONE };
            self.dropped(&o, pt, DROPEFFECT_NONE);
            return Ok(());
        };
        let paths = hdrop_paths(o.ok()?)?;
        if from_bin(&paths) {
            // done here by a worker: the source is told nothing was moved, and takes nothing away (the `$R` files go as they are put back)
            unsafe { *e = DROPEFFECT_NONE };
            self.dropped(&o, pt, DROPEFFECT_NONE);
            let ids: Vec<PathBuf> = paths.iter().filter_map(|p| crate::recycle::item_of_data(p)).map(|i| i.info).collect();
            if bin_effect(&paths, Some(&to)) == DROPEFFECT_MOVE && !ids.is_empty() {
                if super::desk() { super::desk::want_near((pt.x, pt.y)); } // the icons appear at the drop point
                take_from_bin(self.main, ids, to);
            }
            return Ok(());
        }
        if crate::recycle::is_bin(&to) {
            // The asynchronous WinRust confirmation owns the deletion. Never tell
            // the drag source to remove its originals, even if the user confirms later.
            self.dropped(&o, pt, DROPEFFECT_NONE);
            unsafe { *e = bin_drop_effect(false) };
            crate::transfer_popup::ask_delete(self.main, paths, false);
            return Ok(());
        }
        if super::desk() { super::desk::want_near((pt.x, pt.y)); } // the new icons appear at the drop point, on whichever monitor
        let copy = copies(k, paths.first(), &to);
        let paths = to_do(paths, &to, copy);
        if paths.is_empty() {
            unsafe { *e = DROPEFFECT_NONE };
            self.dropped(&o, pt, DROPEFFECT_NONE);
            return Ok(());
        }
        // The worker owns the actual move. An async drop must never tell
        // the source to delete files while the destination is still copying.
        let started=crate::jobs::transfer(self.main, paths, to, !copy, None);
        let effect=if started && copy { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
        unsafe { *e=effect; }
        self.dropped(&o,pt,effect);
        if !started { crate::transfer_popup::job_error("Another file operation is running. Try again.".into()); }
        Ok(())
    }
}

/// Makes `list` (a window of the desktop) take drops. `main` is the desktop window, which is told to list again.
pub fn register_drop(list: *mut c_void, main: isize) -> Result<()> {
    let helper = unsafe { CoCreateInstance::<_, IDropTargetHelper>(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok() };
    let t: IDropTarget = DropT { main, own: list as isize, dragged: Default::default(), lit: std::cell::Cell::new(-1), from_bin: std::cell::Cell::new(false), helper }.into();
    unsafe { RegisterDragDrop(HWND(list), &t) }
}

#[cfg(test)]
mod drop_tests {
    use std::path::PathBuf;

    #[test]
    fn a_drop_on_the_bin_is_a_move_only_when_the_delete_went_through() {
        assert_eq!(super::bin_drop_effect(true), super::DROPEFFECT_MOVE);
        assert_eq!(super::bin_drop_effect(false), super::DROPEFFECT_NONE, "cancelled or failed: the source keeps its originals");
    }

    #[test]
    fn items_of_the_bin_are_a_move_into_a_folder_and_nothing_on_the_bin_or_off_the_desktop() {
        let p = |s: &str| PathBuf::from(s);
        let data = [p(r"C:\$Recycle.Bin\S-1-5-21-1\$RAB12.txt")];
        assert!(super::from_bin(&data));
        assert!(!super::from_bin(&[]) && !super::from_bin(&[p(r"C:\Users\x\Desktop\a.txt")]) && !super::from_bin(&[data[0].clone(), p(r"C:\x\b.txt")]));
        assert_eq!(super::bin_effect(&data, Some(&p(r"C:\Users\x\Desktop"))), super::DROPEFFECT_MOVE, "no copy, whatever Ctrl says");
        assert_eq!(super::bin_effect(&data, Some(&p(r"D:\Stuff"))), super::DROPEFFECT_NONE, "another drive is Restore's");
        assert_eq!(super::bin_effect(&data, Some(&p(crate::recycle::NAME))), super::DROPEFFECT_NONE, "onto the bin itself nothing happens");
        assert_eq!(super::bin_effect(&data, Some(&p(&format!(r"C:\Users\x\Desktop\{}", crate::recycle::NAME)))), super::DROPEFFECT_NONE);
        assert_eq!(super::bin_effect(&data, None), super::DROPEFFECT_NONE, "inside an archive");
    }

    #[test]
    fn a_drop_that_changes_nothing_is_skipped() {
        let p = |s: &str| PathBuf::from(s);
        let to = p(r"C:\a");
        let list = || vec![p(r"C:\a"), p(r"C:\a\x.txt"), p(r"C:\b\y.txt")];
        assert_eq!(super::to_do(list(), &to, false), [p(r"C:\b\y.txt")]);
        assert_eq!(super::to_do(list(), &to, true), [p(r"C:\a\x.txt"), p(r"C:\b\y.txt")]); // Ctrl: a copy next to it
    }
}
