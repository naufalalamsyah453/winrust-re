//! Shell integration through COM (windows crate): file operations, context menu, drag and drop.

use std::{ffi::c_void, path::PathBuf};
use windows::{core::*, Win32::{Foundation::*, System::{Com::*, DataExchange::{IsClipboardFormatAvailable, RegisterClipboardFormatW}, Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock}, Ole::*}, UI::{Shell::{Common::ITEMIDLIST, *}, WindowsAndMessaging::*}}};

#[derive(Clone, Copy)]
pub enum Op {
    Copy,
    Move,
    Delete,
    /// Deleted for good, past the Recycle Bin. `ask`: Windows' own "delete permanently?" box asks first (the caller has no question
    /// of its own to put up).
    Purge { ask: bool },
}

/// A known folder where Windows says it is (it may be moved to another drive).
pub fn known_dir(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const c_void));
        s.map(PathBuf::from)
    }
}

pub fn init() { unsafe { let _ = OleInitialize(None); } }

use winrust_common::wide_os as wide;

/// The flags of a delete for good (None for the other operations): never the undo that would send it to the Recycle Bin, and Windows'
/// question only when the caller did not ask.
fn purge_flags(op: Op) -> Option<FILEOPERATION_FLAGS> {
    match op {
        Op::Purge { ask: true } => Some(FILEOPERATION_FLAGS(0)),
        Op::Purge { ask: false } => Some(FOF_NOCONFIRMATION),
        _ => None,
    }
}

/// Copy / move into `to`, recycle, or delete for good. Must not be called while ST is borrowed (the shell pumps messages).
/// A name that is taken in `to` gets Explorer's own box (replace, skip, decide for each; a replaced file goes to the Recycle Bin); a copy
/// into the folder it came from still becomes "name - Copy". Renaming every clash on the quiet doubled folders and left the old file
/// under the name people open (#433).
pub fn fileop(h: *mut c_void, op: Op, from: &[PathBuf], to: &PathBuf) -> Result<()> {
    unsafe {
        let fo: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        fo.SetOwnerWindow(HWND(h))?;
        fo.SetOperationFlags(purge_flags(op).unwrap_or(if matches!(op, Op::Delete) { FOF_ALLOWUNDO | FOF_SILENT | FOF_NOCONFIRMATION | FOF_NOERRORUI | FILEOPERATION_FLAGS(0x00080000 | 0x00100000) } else { transfer_flags() }))?;
        let item = |p: &PathBuf| SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(wide(p).as_ptr()), None);
        let dest = if matches!(op, Op::Delete | Op::Purge { .. }) { None } else { Some(item(to)?) };
        for p in from {
            let it = item(p)?;
            match (op, &dest) {
                (Op::Copy, Some(d)) => fo.CopyItem(&it, d, PCWSTR::null(), None)?,
                (Op::Move, Some(d)) => fo.MoveItem(&it, d, PCWSTR::null(), None)?,
                _ => fo.DeleteItem(&it, None)?,
            }
        }
        fo.PerformOperations()?;
        // a delete, or a paste onto a taken name, that the user cancelled in the shell's dialog is no error of PerformOperations: it
        // says so here (a cut keeps the clipboard, a drop tells its source nothing moved)
        if fo.GetAnyOperationsAborted()?.as_bool() {
            return Err(windows::Win32::Foundation::E_ABORT.into());
        }
        Ok(())
    }
}

/// Puts `paths` on the system clipboard like Explorer: the shell's own data object plus the "Preferred DropEffect"
/// marker (copy or cut), so Ctrl+V works in a real Explorer window and in other file managers.
pub fn clip_set(h: *mut c_void, paths: &[PathBuf], cut: bool) -> Result<()> {
    if paths.is_empty() { return Err(E_INVALIDARG.into()); }
    // For real paths use durable CF_HDROP + Preferred DropEffect, not a
    // shell IDataObject whose SetData or delayed rendering may require Explorer.
    // Shell namespace items retain the original IDataObject route.
    if paths.iter().all(|p| p.is_absolute()) {
        return clip_files(h, paths, cut);
    }
    unsafe {
        let data: IDataObject = ui(HWND(h), paths)?;
        let fmt = FORMATETC { cfFormat: RegisterClipboardFormatW(w!("Preferred DropEffect")) as u16, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
        let hg = GlobalAlloc(GMEM_MOVEABLE, 4)?;
        let effect = GlobalLock(hg) as *mut u32;
        if effect.is_null() { // a failed lock must not be written through
            let _ = GlobalFree(Some(hg));
            return Err(windows::core::Error::from_thread());
        }
        *effect = if cut { DROPEFFECT_MOVE.0 } else { DROPEFFECT_COPY.0 };
        let _ = GlobalUnlock(hg);
        let med = STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: hg }, pUnkForRelease: std::mem::ManuallyDrop::new(None) };
        if let Err(e) = data.SetData(&fmt, &med, true) {
            let _ = GlobalFree(Some(hg));
            return Err(e);
        }
        OleSetClipboard(&data)
    }
}

/// DROPFILES is a fixed 20-byte Win32 header, followed by double-NUL
/// terminated UTF-16 paths. No pointer-sized fields or lossy conversion.
fn hdrop_bytes(paths: &[PathBuf]) -> Vec<u8> {
    let mut data = vec![0u8; 20];
    data[..4].copy_from_slice(&20u32.to_le_bytes());
    data[16..20].copy_from_slice(&1u32.to_le_bytes()); // fWide
    for p in paths {
        for u in wide(p) { data.extend_from_slice(&u.to_le_bytes()); }
    }
    data.extend_from_slice(&0u16.to_le_bytes());
    data
}

fn clip_files(h: *mut c_void, paths: &[PathBuf], cut: bool) -> Result<()> {
    use windows::Win32::System::DataExchange::{OpenClipboard, CloseClipboard, EmptyClipboard, SetClipboardData};
    fn block(bytes: &[u8]) -> Result<HGLOBAL> {
        unsafe {
            let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
            let p = GlobalLock(h).cast::<u8>();
            if p.is_null() { let _ = GlobalFree(Some(h)); return Err(Error::from_thread()); }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
            let _ = GlobalUnlock(h);
            Ok(h)
        }
    }
    let effect = if cut { DROPEFFECT_MOVE.0 } else { DROPEFFECT_COPY.0 };
    unsafe {
        let fmt = RegisterClipboardFormatW(w!("Preferred DropEffect"));
        if fmt == 0 { return Err(Error::from_thread()); }
        let mut eff = Some(block(&effect.to_le_bytes())?);
        let mut files = match block(&hdrop_bytes(paths)) {
            Ok(h) => Some(h),
            Err(e) => { let _ = GlobalFree(eff.take()); return Err(e); }
        };
        // Allocate both before touching the previous clipboard. Briefly retry
        // transient ownership conflicts, then report rather than failing silently.
        let mut opened = false;
        for _ in 0..6 {
            if OpenClipboard(Some(HWND(h))).is_ok() { opened = true; break; }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        let result = if opened {
            let r = (|| -> Result<()> {
                EmptyClipboard()?;
                SetClipboardData(fmt, Some(HANDLE(eff.unwrap().0)))?;
                eff = None;
                SetClipboardData(CF_HDROP.0 as u32, Some(HANDLE(files.unwrap().0)))?;
                files = None;
                Ok(())
            })();
            if r.is_err() && eff.is_none() { let _ = EmptyClipboard(); }
            let _ = CloseClipboard();
            r
        } else { Err(Error::from_thread()) };
        if let Some(h) = eff { let _ = GlobalFree(Some(h)); }
        if let Some(h) = files { let _ = GlobalFree(Some(h)); }
        result
    }
}

pub fn clipboard_sequence() -> u32 {
    unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() }
}

thread_local! {
    static CUT_CACHE: std::cell::RefCell<Option<(u32, Vec<PathBuf>)>> = const { std::cell::RefCell::new(None) };
}

/// Shared clipboard state across Explorer windows, cached by the OS sequence
/// number: no COM clipboard reads for every animated frame.
pub fn cut_paths() -> Vec<PathBuf> {
    let seq = clipboard_sequence();
    if let Some(paths) = CUT_CACHE.with_borrow(|cache| cache.as_ref().filter(|(s, _)| *s == seq).map(|(_, p)| p.clone())) {
        return paths;
    }
    // Do not hold the cache borrow across OLE calls; they may pump messages.
    let paths = if unsafe { IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_ok() } {
        let Some((paths, cut)) = clip_get() else { return Vec::new(); };
        if cut { paths } else { Vec::new() }
    } else { Vec::new() };
    if clipboard_sequence() == seq { CUT_CACHE.with_borrow_mut(|cache| *cache = Some((seq, paths.clone()))); }
    paths
}

/// Clear only the exact clipboard generation whose move completed.
pub fn clear_cut_if(seq: u32, paths: &[PathBuf]) {
    if clipboard_sequence() == seq && crate::clears_cut(paths, true, clip_get()) && clipboard_sequence() == seq {
        clip_clear();
    }
}

/// Something Paste can take is on the clipboard: files, or shell items such as a phone's (#160). Without either it is greyed out (#438).
pub fn can_paste() -> bool {
    unsafe { IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_ok() || IsClipboardFormatAvailable(RegisterClipboardFormatW(w!("Shell IDList Array"))).is_ok() }
}

/// What is on the system clipboard as files: (paths, cut?). None = no files there.
pub fn clip_get() -> Option<(Vec<PathBuf>, bool)> {
    unsafe {
        let o = OleGetClipboard().ok()?;
        let paths = hdrop_paths(&o).ok().filter(|p| !p.is_empty())?;
        let fmt = FORMATETC { cfFormat: RegisterClipboardFormatW(w!("Preferred DropEffect")) as u16, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
        let cut = o.GetData(&fmt).ok().is_some_and(|mut m| {
            let p = GlobalLock(m.u.hGlobal) as *const u32;
            let v = if p.is_null() { 0 } else { *p };
            let _ = GlobalUnlock(m.u.hGlobal);
            ReleaseStgMedium(&mut m);
            v & DROPEFFECT_MOVE.0 != 0
        });
        Some((paths, cut))
    }
}

// System-assisted transfers keep the existing permission and conflict
// decisions, but the only transfer progress UI is WinRust's own popup.
use std::sync::{Arc, Mutex, atomic::{AtomicBool,Ordering::Relaxed}};
use crate::jobs::Progress;

/// Explicit deferred recycle proof. The callback must see the same guarded
/// filesystem item, the recycle intent flag, and a returned recycle item.
struct RecycleProof{
    verify:Box<dyn Fn(&std::path::Path)->bool+Send+Sync>,
    pre:AtomicBool,post:AtomicBool,
}
impl RecycleProof{
    fn new(verify:impl Fn(&std::path::Path)->bool+Send+Sync+'static)->Self{
        Self{verify:Box::new(verify),pre:false.into(),post:false.into()}
    }
    fn allow(&self,flags:u32,path:Option<&std::path::Path>)->bool{
        // TSF_DELETE_RECYCLE_IF_POSSIBLE (0x80). Missing intent is a veto.
        flags&0x80!=0&&path.is_some_and(|p|(self.verify)(p))&&!self.pre.swap(true,Relaxed)
    }
    fn finish(&self,hr:HRESULT,recycled_item:bool)->bool{
        let ok=self.pre.load(Relaxed)&&hr==S_OK&&recycled_item;
        self.post.store(ok,Relaxed);ok
    }
    fn confirmed(&self)->bool{self.pre.load(Relaxed)&&self.post.load(Relaxed)}
}
#[implement(IFileOperationProgressSink)]
struct TransferSink {
    progress: Arc<Progress>,
    failure: Arc<Mutex<Option<HRESULT>>>,
    recycle: Option<Arc<RecycleProof>>,
}
impl TransferSink {
    fn check(&self) -> Result<()> {
        if self.progress.cancelled() { Err(E_ABORT.into()) } else { Ok(()) }
    }
    fn pre(&self, item: Ref<'_, IShellItem>) -> Result<()> {
        self.check()?;
        if self.recycle.is_some(){self.record_failure(E_ABORT);return Err(E_ABORT.into())}
        if let Ok(item) = item.ok() {
            unsafe {
                if let Ok(name) = item.GetDisplayName(SIGDN_NORMALDISPLAY) {
                    let value = name.to_string().ok();
                    CoTaskMemFree(Some(name.0 as *const c_void));
                    if let (Some(value),Ok(mut current))=(value,self.progress.current.try_lock()) { *current=value; }
                }
            }
        }
        Ok(())
    }
    fn record_failure(&self, hr: HRESULT) {
        if hr.is_err() {
            let mut failure = self.failure.lock().unwrap();
            if failure.is_none() { *failure = Some(hr); }
        }
    }
    fn post(&self, hr: HRESULT) -> Result<()> {
        self.record_failure(hr);
        if hr == S_OK { self.progress.files.fetch_add(1, Relaxed); }
        self.check()
    }
}

impl IFileOperationProgressSink_Impl for TransferSink_Impl {
    fn StartOperations(&self) -> Result<()> { self.check() }
    fn FinishOperations(&self, hrresult: HRESULT) -> Result<()> { self.record_failure(hrresult); Ok(()) }
    fn PreRenameItem(&self, _: u32, item: Ref<'_, IShellItem>, _: &PCWSTR) -> Result<()> { self.pre(item) }
    fn PostRenameItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR, hr: HRESULT, _: Ref<'_, IShellItem>) -> Result<()> { self.post(hr) }
    fn PreMoveItem(&self, _: u32, item: Ref<'_, IShellItem>, _: Ref<'_, IShellItem>, _: &PCWSTR) -> Result<()> { self.pre(item) }
    fn PostMoveItem(&self, _: u32, _: Ref<'_, IShellItem>, _: Ref<'_, IShellItem>, _: &PCWSTR, hr: HRESULT, _: Ref<'_, IShellItem>) -> Result<()> { self.post(hr) }
    fn PreCopyItem(&self, _: u32, item: Ref<'_, IShellItem>, _: Ref<'_, IShellItem>, _: &PCWSTR) -> Result<()> { self.pre(item) }
    fn PostCopyItem(&self, _: u32, _: Ref<'_, IShellItem>, _: Ref<'_, IShellItem>, _: &PCWSTR, hr: HRESULT, _: Ref<'_, IShellItem>) -> Result<()> { self.post(hr) }
    fn PreDeleteItem(&self, flags: u32, item: Ref<'_, IShellItem>) -> Result<()> {
        let Some(proof)=&self.recycle else{return self.pre(item)};
        self.check()?;
        let path=item.ok().ok().and_then(|item|unsafe{
            let name=item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let path=name.to_string().ok().map(PathBuf::from);
            CoTaskMemFree(Some(name.0 as *const c_void));path
        });
        if !proof.allow(flags,path.as_deref()){
            self.record_failure(E_ABORT);
            return Err(E_ABORT.into())
        }
        Ok(())
    }
    fn PostDeleteItem(&self, _: u32, _: Ref<'_, IShellItem>, hr: HRESULT, new_item: Ref<'_, IShellItem>) -> Result<()> {
        let Some(proof)=&self.recycle else{return self.post(hr)};
        self.record_failure(hr);
        // A null new item means no Recycle Bin result; do not claim success.
        if !proof.finish(hr,new_item.ok().is_ok()){
            self.record_failure(E_ABORT);
            return Err(E_ABORT.into())
        }
        Ok(())
    }
    fn PreNewItem(&self, _: u32, item: Ref<'_, IShellItem>, _: &PCWSTR) -> Result<()> { self.pre(item) }
    fn PostNewItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, hr: HRESULT, _: Ref<'_, IShellItem>) -> Result<()> { self.post(hr) }
    fn UpdateProgress(&self, total: u32, done: u32) -> Result<()> {
        self.progress.system_progress(total, done);
        self.check()
    }
    fn ResetTimer(&self) -> Result<()> { self.check() }
    fn PauseTimer(&self) -> Result<()> { Ok(()) }
    fn ResumeTimer(&self) -> Result<()> { self.check() }
}

/// Initialize this worker's OLE apartment, without passing COM objects across threads.
struct OleApartment;
impl OleApartment {
    fn new() -> Result<Self> { unsafe { OleInitialize(None)?; } Ok(Self) }
}
impl Drop for OleApartment {
    fn drop(&mut self) { unsafe { OleUninitialize(); } }
}

/// Only the progress dialog is suppressed. Elevation, conflicts, and errors
/// still use the system's explicit decisions; never set NOCONFIRMATION here.
fn transfer_flags() -> FILEOPERATION_FLAGS { FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR | FOF_SILENT }

fn transfer_operation(owner: isize) -> Result<IFileOperation> {
    unsafe {
        let fo: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        fo.SetOwnerWindow(HWND(owner as *mut c_void))?;
        fo.SetOperationFlags(transfer_flags())?;
        Ok(fo)
    }
}

fn perform_with_progress(fo: &IFileOperation, progress: Arc<Progress>) -> Result<()> {
    if progress.cancelled() { return Err(E_ABORT.into()); }
    let failure = Arc::new(Mutex::new(None));
    let sink: IFileOperationProgressSink = TransferSink { progress: progress.clone(), failure: failure.clone(), recycle:None }.into();
    unsafe {
        let cookie = fo.Advise(&sink)?;
        let performed = fo.PerformOperations();
        // Even S_OK may hide a partial operation or a cancelled confirmation.
        let aborted = fo.GetAnyOperationsAborted();
        let _ = fo.Unadvise(cookie);
        performed?;
        if aborted?.as_bool() || progress.cancelled() { return Err(E_ABORT.into()); }
        let failed = *failure.lock().unwrap();
        if let Some(hr) = failed { hr.ok()?; }
    }
    Ok(())
}

pub(crate) fn transfer_with_progress(owner: isize, from: &[PathBuf], to: &PathBuf, moving: bool, progress: Arc<Progress>) -> Result<()> {
    if progress.cancelled() { return Err(E_ABORT.into()); }
    let _apartment = OleApartment::new()?;
    let fo = transfer_operation(owner)?;
    unsafe {
        let item = |p: &PathBuf| SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(wide(p).as_ptr()), None);
        let dest = item(to)?;
        for src in from {
            if progress.cancelled() { return Err(E_ABORT.into()); }
            let it = item(src)?;
            if moving { fo.MoveItem(&it, &dest, PCWSTR::null(), None)?; }
            else { fo.CopyItem(&it, &dest, PCWSTR::null(), None)?; }
        }
    }
    perform_with_progress(&fo, progress)
}

/// Request recycling and preserve Windows' warnings. Never use the silent
/// normal-delete flags for a deferred, explicitly reviewed request.
fn reviewed_recycle_flags()->FILEOPERATION_FLAGS{
    // FOFX_RECYCLEONDELETE (0x00080000), FOF_WANTNUKEWARNING (0x4000).
    FOF_ALLOWUNDO|FOF_SILENT|FILEOPERATION_FLAGS(0x00080000|0x4000)
}
pub(crate) fn recycle_reviewed_file(owner:isize,path:&PathBuf,progress:Arc<Progress>,
    verify:impl Fn(&std::path::Path)->bool+Send+Sync+'static)->Result<()>{
    if progress.cancelled(){return Err(E_ABORT.into())}
    let _apartment=OleApartment::new()?;
    let proof=Arc::new(RecycleProof::new(verify));
    let failure=Arc::new(Mutex::new(None));
    let sink:IFileOperationProgressSink=TransferSink{
        progress:progress.clone(),failure:failure.clone(),recycle:Some(proof.clone())
    }.into();
    unsafe{
        let fo:IFileOperation=CoCreateInstance(&FileOperation,None,CLSCTX_ALL)?;
        fo.SetOwnerWindow(HWND(owner as *mut c_void))?;
        fo.SetOperationFlags(reviewed_recycle_flags())?;
        let item:IShellItem=SHCreateItemFromParsingName(PCWSTR(wide(path).as_ptr()),None)?;
        let cookie=fo.Advise(&sink)?;
        let queued=fo.DeleteItem(&item,None);
        let performed=queued.and_then(|_|fo.PerformOperations());
        let aborted=fo.GetAnyOperationsAborted();
        let _=fo.Unadvise(cookie);
        performed?;
        if aborted?.as_bool()||!proof.confirmed(){return Err(E_ABORT.into())}
        if let Some(hr)=*failure.lock().unwrap(){hr.ok()?;}
    }
    Ok(())
}

/// Clipboard data with virtual items (phones, archives) must stay in its
/// own STA, and a changed clipboard is never pasted by the delayed worker.
pub(crate) fn paste_items_with_progress(owner: isize, to: &PathBuf, seq: u32, progress: Arc<Progress>) -> Result<()> {
    if progress.cancelled() { return Err(E_ABORT.into()); }
    let _apartment = OleApartment::new()?;
    unsafe {
        if clipboard_sequence() != seq { return Err(E_ABORT.into()); }
        let o = OleGetClipboard()?;
        if clipboard_sequence() != seq { return Err(E_ABORT.into()); }
        let fmt = FORMATETC { cfFormat: RegisterClipboardFormatW(w!("Shell IDList Array")) as u16, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
        if o.QueryGetData(&fmt) != S_OK { return Ok(()); }
        let fo = transfer_operation(owner)?;
        let dest: IShellItem = SHCreateItemFromParsingName(PCWSTR(wide(to).as_ptr()), None)?;
        fo.CopyItems(&o, &dest)?;
        perform_with_progress(&fo, progress)
    }
}

pub fn clip_clear() { unsafe { let _ = OleSetClipboard(None); } }

struct Pidls(Vec<*mut ITEMIDLIST>);
impl Drop for Pidls { fn drop(&mut self) { for p in &self.0 { unsafe { CoTaskMemFree(Some(*p as *const c_void)) }; } } }

/// Whether all the items sit in one folder. The desktop lists the user's Desktop and the Public one together, and search results
/// come from anywhere, so a selection can span folders (and hold the same name twice).
pub(crate) fn one_folder(paths: &[PathBuf]) -> bool {
    paths.windows(2).all(|p| p[0].parent() == p[1].parent())
}

/// A shell UI object (IContextMenu, IDataObject...) for the items. Items of one folder are asked of that folder; items of several
/// are asked of the desktop folder by their full item id lists, so none is taken for a same-named file of the first one's folder.
pub(crate) fn ui<T: Interface>(h: HWND, paths: &[PathBuf]) -> Result<T> {
    unsafe {
        let mut abs = Pidls(vec![]);
        for p in paths {
            let mut pidl = std::ptr::null_mut();
            SHParseDisplayName(PCWSTR(wide(p).as_ptr()), None, &mut pidl, 0, None)?;
            abs.0.push(pidl);
        }
        if !one_folder(paths) {
            let ids: Vec<*const ITEMIDLIST> = abs.0.iter().map(|p| p.cast_const()).collect();
            return SHGetDesktopFolder()?.GetUIObjectOf(h, &ids, None);
        }
        let parent: IShellFolder = SHBindToParent(abs.0[0], None)?;
        let kids: Vec<*const ITEMIDLIST> = abs.0.iter().map(|&p| ILFindLastID(p) as *const _).collect();
        parent.GetUIObjectOf(h, &kids, None)
    }
}

/// The name Windows shows for its own "Send to > Compressed (zipped) folder": the stem of the .ZFSendToTarget file in SendTo.
pub(crate) fn system_zip_name() -> Option<String> {
    let dir = PathBuf::from(std::env::var_os("APPDATA")?).join(r"Microsoft\Windows\SendTo");
    let f = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("ZFSendToTarget")))?;
    f.file_stem().map(|s| s.to_string_lossy().into_owned())
}

unsafe extern "system" fn collect(h: HWND, lp: LPARAM) -> BOOL {
    unsafe { (*(lp.0 as *mut Vec<isize>)).push(h.0 as isize); }
    TRUE
}

pub(crate) fn top_windows() -> Vec<isize> {
    let mut v: Vec<isize> = vec![];
    unsafe { let _ = EnumWindows(Some(collect), LPARAM(&mut v as *mut _ as isize)); }
    v
}

/// Dialogs the shell opens for a command ("Open with" > choose another app, Properties) can land partly off screen on some
/// setups. For a few seconds after the command, any new window that sticks out of its monitor is moved back inside.
pub(crate) fn keep_on_screen(before: Vec<isize>) {
    std::thread::spawn(move || unsafe {
        for _ in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(150));
            for h in top_windows().into_iter().filter(|h| !before.contains(h)) {
                let h = HWND(h as *mut c_void);
                // only what the command put up for our window (a dialog owned by it, or one of this process): the app that "Open"
                // started is placed by its own settings, and a window meant to straddle two monitors is left where it is
                let pid_of = |w: HWND| { let mut p = 0u32; GetWindowThreadProcessId(w, Some(&mut p)); p };
                let owner = GetWindow(h, GW_OWNER).unwrap_or_default();
                let mine = std::process::id();
                if pid_of(h) != mine && (owner.0.is_null() || pid_of(owner) != mine) { continue; }
                let mut r = RECT::default();
                if !IsWindowVisible(h).as_bool() || IsZoomed(h).as_bool() || GetWindowRect(h, &mut r).is_err() || r.right <= r.left { continue; }
                let mut mi = windows::Win32::Graphics::Gdi::MONITORINFO { cbSize: size_of::<windows::Win32::Graphics::Gdi::MONITORINFO>() as u32, ..Default::default() };
                let mon = windows::Win32::Graphics::Gdi::MonitorFromWindow(h, windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST);
                if !windows::Win32::Graphics::Gdi::GetMonitorInfoW(mon, &mut mi).as_bool() { continue; }
                let a = mi.rcWork;
                if r.right - r.left > a.right - a.left || r.bottom - r.top > a.bottom - a.top { continue; } // maximized-like: not a stray dialog
                let x = r.left.min(a.right - (r.right - r.left)).max(a.left);
                let y = r.top.min(a.bottom - (r.bottom - r.top)).max(a.top);
                if (x, y) != (r.left, r.top) {
                    let _ = SetWindowPos(h, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                }
            }
        }
    });
}

/// A small popup of our own rows (`extra`: id, text; id 0 is a greyed line), at the pointer: the id picked, None when nothing was. It
/// never asks the shell for a context menu, which can hang (see `shellmenu`).
pub fn own_menu(h: *mut c_void, extra: &[(u32, &str)]) -> Option<u32> {
    unsafe {
        let hwnd = HWND(h);
        let menu = CreatePopupMenu().ok()?;
        for (id, text) in extra {
            let t: Vec<u16> = text.encode_utf16().chain([0]).collect();
            let _ = AppendMenuW(menu, if *id == 0 { MF_STRING | MF_GRAYED } else { MF_STRING }, *id as usize, PCWSTR(t.as_ptr()));
        }
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let id = TrackPopupMenuEx(menu, TPM_RETURNCMD.0 | TPM_RIGHTBUTTON.0, pt.x, pt.y, hwnd, None).0;
        let _ = DestroyMenu(menu);
        u32::try_from(id).ok().filter(|i| *i > 0)
    }
}

/// Starts an OLE drag of `paths` (blocks until dropped). True when it ended in a drop on something the drag source may drop on: always
/// false for ordinary files (nobody asks); for items out of the Recycle Bin, whether the drop went to a window of ours (see [`BinSource`]).
pub fn drag(h: *mut c_void, paths: &[PathBuf]) -> Result<bool> { drag_with(h, paths, None) }

/// The picture the shell shows next to the pointer during a drag: a 32-bit bitmap with alpha (the shell owns it from the call on) and its size.
pub struct Ghost { pub bitmap: windows::Win32::Graphics::Gdi::HBITMAP, pub w: i32, pub h: i32 }

/// [`drag`] with a picture of its own to show, translucent (through `IDragSourceHelper`), in place of the shell's plain cursor.
pub fn drag_with(h: *mut c_void, paths: &[PathBuf], ghost: Option<Ghost>) -> Result<bool> {
    unsafe {
        let hwnd = HWND(h);
        let data: IDataObject = ui(hwnd, paths)?;
        // the helper stays alive until the drag is over
        let helper = CoCreateInstance::<_, IDragSourceHelper>(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok();
        if let Some(g) = ghost.filter(|g| !g.bitmap.is_invalid() && g.w > 0 && g.h > 0) {
            let shdi = SHDRAGIMAGE { sizeDragImage: SIZE { cx: g.w, cy: g.h }, ptOffset: POINT { x: g.w / 2, y: g.h / 2 }, hbmpDragImage: g.bitmap, crColorKey: COLORREF(0x00FF_00FF) };
            // not taken: the bitmap is still ours
            if helper.as_ref().is_none_or(|hp| hp.InitializeFromBitmap(&shdi, &data).is_err()) { let _ = windows::Win32::Graphics::Gdi::DeleteObject(windows::Win32::Graphics::Gdi::HGDIOBJ(g.bitmap.0)); }
        }
        if !paths.is_empty() && paths.iter().all(|p| crate::recycle::is_bin_data(p)) {
            let dropped = std::rc::Rc::new(std::cell::Cell::new(false));
            let src: IDropSource = BinSource { dropped: dropped.clone() }.into();
            // no link: a shortcut to a `$R` file is not what anyone means
            SHDoDragDrop(Some(hwnd), &data, &src, DROPEFFECT_COPY | DROPEFFECT_MOVE)?;
            return Ok(dropped.get());
        }
        SHDoDragDrop(Some(hwnd), &data, None, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK)?;
        Ok(false)
    }
}

/// The drag source of items out of the Recycle Bin. What they carry are the bin's own `$R` files, which only our windows know how to put
/// back (under the old name, with their `$I` taken away): anything else would take a file called `$R3F9A2B.zip` and leave the bin's
/// record of it behind. So the drag may end only on a window of ours: over any other the cursor says "no" and letting go cancels.
#[implement(IDropSource)]
struct BinSource {
    dropped: std::rc::Rc<std::cell::Cell<bool>>,
}

impl IDropSource_Impl for BinSource_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS) -> HRESULT {
        if escape.as_bool() || keys.0 & 2 != 0 { // 2 = MK_RBUTTON
            return DRAGDROP_S_CANCEL;
        }
        if keys.0 & 1 != 0 { // 1 = MK_LBUTTON: still held
            return S_OK;
        }
        if ours_at_pointer() {
            self.dropped.set(true);
            DRAGDROP_S_DROP
        } else {
            DRAGDROP_S_CANCEL
        }
    }

    fn GiveFeedback(&self, _effect: DROPEFFECT) -> HRESULT {
        if ours_at_pointer() {
            return DRAGDROP_S_USEDEFAULTCURSORS;
        }
        // SAFETY: a stock cursor, set for the drag.
        unsafe { SetCursor(LoadCursorW(None, IDC_NO).ok()) };
        S_OK
    }
}

/// Whether an executable's full path is the one this program runs from (case ignored): the file manager windows and the desktop are
/// processes of the same exe; another copy of it, or any other program, is foreign.
fn is_our_exe(other: &std::path::Path) -> bool {
    std::env::current_exe().is_ok_and(|me| me.to_string_lossy().to_lowercase() == other.to_string_lossy().to_lowercase())
}

/// Whether the window under the pointer is one of a program of ours. Anything not known (no window, a process that cannot be asked
/// about) is not.
fn ours_at_pointer() -> bool {
    use windows::Win32::{Foundation::CloseHandle, System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW}};
    // SAFETY: plain queries about the window under the pointer; the process handle is closed.
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_err() {
            return false;
        }
        let is_image = |w: HWND| {
            let mut name = [0u16; 32];
            let n = GetClassNameW(w, &mut name) as usize;
            String::from_utf16_lossy(&name[..n]) == "SysDragImage"
        };
        let mut w = WindowFromPoint(pt);
        // the drag image is a window of ours that follows the pointer: what is under it is what counts
        if is_image(w) {
            for _ in 0..512 {
                w = GetWindow(w, GW_HWNDNEXT).unwrap_or_default();
                let mut r = RECT::default();
                if w.0.is_null() || (IsWindowVisible(w).as_bool() && GetWindowRect(w, &mut r).is_ok() && (r.left..r.right).contains(&pt.x) && (r.top..r.bottom).contains(&pt.y) && !is_image(w)) {
                    break;
                }
            }
        }
        if w.0.is_null() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(w, Some(&mut pid));
        if pid == std::process::id() {
            return true;
        }
        let Ok(proc) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(proc, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(proc);
        ok && is_our_exe(std::path::Path::new(&String::from_utf16_lossy(&buf[..len as usize])))
    }
}

pub(crate) fn hdrop_paths(o: &IDataObject) -> Result<Vec<PathBuf>> {
    unsafe {
        let fmt = FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
        let mut med = o.GetData(&fmt)?;
        let hd = HDROP(med.u.hGlobal.0);
        let mut out = vec![];
        for i in 0..DragQueryFileW(hd, u32::MAX, None) {
            let mut buf = vec![0u16; DragQueryFileW(hd, i, None) as usize + 1];
            let n = DragQueryFileW(hd, i, Some(&mut buf)) as usize;
            out.push(PathBuf::from(String::from_utf16_lossy(&buf[..n])));
        }
        ReleaseStgMedium(&mut med);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reviewed_recycle_requires_matching_item_and_recycle_proof(){
        let expected=PathBuf::from(r"C:\\a.txt");
        let proof=RecycleProof::new(move|p|p==expected.as_path());
        assert!(!proof.allow(0,Some(std::path::Path::new(r"C:\\a.txt"))));
        assert!(!proof.allow(0x80,None));
        assert!(!proof.allow(0x80,Some(std::path::Path::new(r"C:\\b.txt"))));
        assert!(!proof.finish(S_OK,true));
        assert!(proof.allow(0x80,Some(std::path::Path::new(r"C:\\a.txt"))));
        assert!(!proof.allow(0x80,Some(std::path::Path::new(r"C:\\a.txt"))));
        assert!(!proof.finish(S_OK,false));
        assert!(!proof.confirmed());
        assert!(!proof.finish(E_ABORT,true));
        assert!(proof.finish(S_OK,true));
        assert!(proof.confirmed());
        let flags=reviewed_recycle_flags().0;
        assert_ne!(flags&0x00080000,0);assert_ne!(flags&0x4000,0);
        assert_eq!(flags&(FOF_NOCONFIRMATION.0|FOF_NOERRORUI.0),0);
    }

    #[test]
    fn filesystem_clipboard_has_wide_double_nul_dropfiles() {
        let paths = [PathBuf::from(r"C:\a b\file.txt"), PathBuf::from(r"D:\日本語")];
        let bytes = hdrop_bytes(&paths);
        assert_eq!(&bytes[..4], &20u32.to_le_bytes());
        assert_eq!(&bytes[16..20], &1u32.to_le_bytes());
        let words: Vec<u16> = bytes[20..].chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
        assert_eq!(words, paths.iter().flat_map(|p| wide(p)).chain([0]).collect::<Vec<_>>());
    }

    /// Only windows of our own program take items out of the bin: the other windows of the file manager and the desktop are processes
    /// of the same exe, wherever it is run from; any other program is not.
    #[test]
    fn a_drag_out_of_the_bin_ends_only_on_a_program_of_ours() {
        let me = std::env::current_exe().unwrap();
        assert!(is_our_exe(&me));
        assert!(is_our_exe(std::path::Path::new(&me.to_string_lossy().to_uppercase())), "any case");
        assert!(!is_our_exe(&std::path::Path::new(r"C:\Program Files\WinRust\plugins").join(me.file_name().unwrap())), "the same name elsewhere is another copy");
        for other in [r"C:\Windows\explorer.exe", r"C:\Program Files\Telegram Desktop\Telegram.exe", r"C:\Program Files\WinRust\topbar.exe", "", r"C:\"] {
            assert!(!is_our_exe(std::path::Path::new(other)), "{other}");
        }
    }

    /// Two folders each with a `same.txt` (the user's Desktop and the Public one): the data object of a selection of both holds each
    /// file once, not the first one's twice. Temp files only; nothing is run.
    #[test]
    fn a_selection_from_two_folders_keeps_same_named_files_distinct() {
        init();
        let root = std::env::temp_dir().join(format!("rx-mixed-desktop-{}", std::process::id()));
        let paths = [root.join("user").join("same.txt"), root.join("public").join("same.txt")];
        for p in &paths {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b"desktop selection fixture").unwrap();
        }
        assert!(!one_folder(&paths));
        let data: Result<IDataObject> = ui(HWND::default(), &paths);
        let menu: Result<IContextMenu> = ui(HWND::default(), &paths);
        let got = data.as_ref().ok().and_then(|d| hdrop_paths(d).ok());
        // the shell answers with long names; TEMP may be a short one (RUNNER~1)
        let real = |v: &[PathBuf]| { let mut v: Vec<PathBuf> = v.iter().map(|p| std::fs::canonicalize(p).unwrap()).collect(); v.sort(); v };
        let (got, want) = (got.map(|g| real(&g)), real(&paths));
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(got, Some(want));
        assert!(menu.is_ok(), "{:?}", menu.err());
    }

    #[test]
    fn items_of_one_folder_are_bound_to_it() {
        let a = PathBuf::from(r"C:\a\x.txt");
        assert!(one_folder(&[]) && one_folder(&[a.clone()]) && one_folder(&[a.clone(), PathBuf::from(r"C:\a\y.txt")]));
        assert!(!one_folder(&[a, PathBuf::from(r"C:\b\x.txt")]));
    }

    /// The Recycle Bin on the desktop is dragged like any icon: the shell makes a data object for its address, which is what
    /// `drag` hands to the drag loop (nothing is dragged here).
    #[test]
    fn the_shell_makes_a_drag_object_and_a_menu_for_the_recycle_bin_by_its_address() {
        init();
        let bin = [PathBuf::from(crate::recycle::NAME)];
        let data: Result<IDataObject> = ui(HWND::default(), &bin);
        assert!(data.is_ok(), "{:?}", data.err());
        let menu: Result<IContextMenu> = ui(HWND::default(), &bin);
        assert!(menu.is_ok(), "{:?}", menu.err());
    }
}

#[cfg(test)]
mod transfer_progress_flags_tests {
    use super::*;
    #[test]
    fn only_progress_is_suppressed_not_permissions_or_conflict_confirmation() {
        let flags=transfer_flags().0;
        assert_ne!(flags & FOF_SILENT.0,0);
        assert_eq!(flags & (FOF_NOCONFIRMATION.0|FOF_NOERRORUI.0),0);
    }
}
