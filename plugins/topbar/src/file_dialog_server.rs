//! A COM server for `FileOpenDialog` that answers with the WinRust picker. It is what the Settings toggle "WinRust file picker
//! instead of the built-in one" points the per-user CLSID at: `LocalServer32` is `topbar.exe --file-dialog-server`.
//!
//! Both dialogs are served: `FileOpenDialog` (one or several files, or folders) and `FileSaveDialog` (a name in a folder; the default
//! extension is added, and replacing a file is asked first, as the system dialog does under FOS_OVERWRITEPROMPT). Not covered yet:
//! `IFileDialogEvents` are accepted but never called (`OnFileOk` and the others), `IFileDialogCustomize` and `IFileDialog2` are not
//! offered, saved properties (`IFileSaveDialog::SetProperties`, `ApplyProperties`) are accepted and ignored, and the picker's
//! "System dialog" button counts as Cancel (there is no original dialog to hand over to).
//!
//! The class object is registered on its own MTA thread, so a modal `Show` never blocks the bar's window thread. It is registered
//! only while the override in the registry points at this exe, and revoked as soon as the toggle is turned off.
use std::{
    ffi::c_void,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, atomic::{AtomicIsize, AtomicUsize, Ordering}},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{CLASS_E_NOAGGREGATION, E_FAIL, E_INVALIDARG, E_NOTIMPL, E_OUTOFMEMORY, E_POINTER, E_UNEXPECTED, HWND, PROPERTYKEY, RECT, S_FALSE},
        System::{
            Com::{CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED, CoInitializeEx, CoRegisterClassObject, CoRevokeClassObject, CoTaskMemAlloc,
                CoTaskMemFree, CoUninitialize, IBindCtx, IClassFactory, IClassFactory_Impl, REGCLS_MULTIPLEUSE},
            SystemServices::SFGAO_FLAGS,
        },
        UI::{
            Shell::{
                Common::COMDLG_FILTERSPEC, FDAP, FOS_ALLOWMULTISELECT, FOS_FILEMUSTEXIST, FOS_NOCHANGEDIR, FOS_NOREADONLYRETURN, FOS_OVERWRITEPROMPT,
                FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, FileSaveDialog, IEnumShellItems, IEnumShellItems_Impl, IFileDialogEvents,
                IFileDialog_Impl, IFileOpenDialog, IFileOpenDialog_Impl, IFileOperationProgressSink, IFileSaveDialog, IFileSaveDialog_Impl,
                IModalWindow_Impl, IShellItem, IShellItemArray, IShellItemArray_Impl, IShellItemFilter, SHCreateItemFromParsingName,
                SIATTRIBFLAGS, SIGDN_FILESYSPATH, FILEOPENDIALOGOPTIONS,
                PropertiesSystem::{GETPROPERTYSTOREFLAGS, IPropertyDescriptionList, IPropertyStore},
            },
            WindowsAndMessaging::{GetWindowRect, GetWindowThreadProcessId},
        },
    },
    core::{BOOL, Error, GUID, HRESULT, HSTRING, IUnknown, Interface, PCWSTR, PWSTR, Ref, Result, implement},
};
use winrust_ui::widgets::{
    browse::{self, Assist},
    picker::{Choice, CompatFilter, Mode},
};

/// `LocalServer32` of the override must be this program with this argument.
pub const SERVER_ARG: &str = "--file-dialog-server";
const OPEN_KEY: &str = r"HKCU\Software\Classes\CLSID\{DC1C5A9C-E88A-4dde-A5A1-60F82A20AEF7}\LocalServer32";
const SAVE_KEY: &str = r"HKCU\Software\Classes\CLSID\{C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}\LocalServer32";
/// A server started by COM leaves this long after its last dialog.
const IDLE_EXIT: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_secs(1);

/// Dialog objects alive plus `LockServer` locks: the server is busy while this is not zero.
static LIVE: AtomicUsize = AtomicUsize::new(0);
static LOCKS: AtomicIsize = AtomicIsize::new(0);

// ---- what is decided without COM -------------------------------------------------------------------------------------

/// The ERROR_CANCELLED result of a dialog the person closed.
pub fn cancelled() -> Error {
    Error::from(HRESULT(0x8007_04C7_u32 as i32))
}

/// Whether the registry value is exactly the command that starts this program as the server.
pub fn override_active(value: Option<&str>, exe: &str) -> bool {
    value.is_some_and(|v| v.eq_ignore_ascii_case(&format!("\"{exe}\" {SERVER_ARG}")))
}

/// What kind of picker the dialog asks for, and whether it takes several items. A save dialog is always one name.
pub fn mode_for(options: u32, save: bool) -> (Mode, bool) {
    if save {
        (Mode::Save, false)
    } else if options & FOS_PICKFOLDERS.0 != 0 {
        (Mode::Folder, options & FOS_ALLOWMULTISELECT.0 != 0)
    } else {
        (Mode::Open, options & FOS_ALLOWMULTISELECT.0 != 0)
    }
}

/// The options a new dialog has before the application sets any: what the system's own dialogs start with.
pub fn default_options(save: bool) -> u32 {
    let common = FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR;
    (if save { common | FOS_OVERWRITEPROMPT | FOS_NOREADONLYRETURN } else { common | FOS_FILEMUSTEXIST }).0
}

/// Only the file name of what the application put in the name box: never a folder from it.
pub fn file_name_only(text: &str) -> Option<PathBuf> {
    let name = text.trim().trim_matches('"').rsplit(['\\', '/']).next()?;
    (!name.is_empty() && name.chars().count() <= 255 && !name.chars().any(|c| c.is_control() || matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|')))
        .then(|| PathBuf::from(name))
}

/// A saved name without an extension gets the application's default one (`SetDefaultExtension`, with or without the dot).
pub fn with_default_extension(path: PathBuf, default: &str) -> PathBuf {
    let ext = default.trim().trim_start_matches('.');
    if ext.is_empty() || path.extension().is_some() || ext.chars().any(|c| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))) {
        return path;
    }
    let mut named = path;
    named.set_extension(ext);
    named
}

/// Whether choosing this name must first be confirmed: the dialog is to ask before replacing, and the file is there.
pub fn must_confirm(options: u32, exists: bool) -> bool {
    exists && options & FOS_OVERWRITEPROMPT.0 != 0
}

/// The question about replacing a file.
pub fn overwrite_question(path: &Path) -> String {
    let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    format!("{name} already exists.\nDo you want to replace it?")
}

fn confirm_overwrite(path: &Path) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, MessageBoxW};
    let (text, title) = (winrust_common::wide(&overwrite_question(path)), winrust_common::wide("Confirm Save As"));
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_SETFOREGROUND | MB_TOPMOST) == IDYES }
}

/// A file type of `SetFileTypes` as the picker's filter: its name and the extensions of `*.txt;*.md`. None for all files.
pub fn filter_from(name: &str, spec: &str) -> Option<CompatFilter> {
    crate::file_assist::parse_filter(spec).map(|mut f| {
        f.label = name.chars().filter(|c| !c.is_control()).take(80).collect();
        f
    })
}

/// The paths the picker handed over, or None when the dialog is to report Cancel. "System dialog" counts as Cancel: there is no
/// original dialog behind this server.
pub fn outcome(choice: Choice, mode: Mode, multiple: bool) -> Option<Vec<PathBuf>> {
    match choice {
        Choice::Open(paths) if mode == Mode::Open && !paths.is_empty() && (multiple || paths.len() == 1) => Some(paths),
        Choice::Folder(path) if mode == Mode::Folder => Some(vec![path]),
        Choice::Save(path) if mode == Mode::Save => Some(vec![path]),
        _ => None,
    }
}

/// The items `Next(count)` takes from position `pos` of `len`: the range.
pub fn take_range(pos: usize, len: usize, count: u32) -> std::ops::Range<usize> {
    let start = pos.min(len);
    start..start.saturating_add(count as usize).min(len)
}

/// `GetAttributes` over several items: AND (1), OR (2) or the app-compat form (3, which asks for the AND of the same values).
pub fn combine_attributes(flags: i32, values: &[u32]) -> Option<u32> {
    match flags {
        1 | 3 => values.iter().copied().reduce(|a, b| a & b),
        2 => Some(values.iter().fold(0, |a, b| a | b)),
        _ => None,
    }
}

// ---- the dialog object -----------------------------------------------------------------------------------------------

struct State {
    options: u32,
    title: String,
    filters: Vec<(String, String)>,
    /// 1-based, as `IFileDialog` has it.
    type_index: u32,
    folder: Option<PathBuf>,
    default_folder: Option<PathBuf>,
    name: String,
    default_ext: String,
    paths: Vec<PathBuf>,
    next_cookie: u32,
    save: bool,
}

impl State {
    fn new(save: bool) -> Self {
        Self {
            options: default_options(save),
            title: String::new(),
            filters: Vec::new(),
            type_index: 1,
            folder: None,
            default_folder: None,
            name: String::new(),
            default_ext: String::new(),
            paths: Vec::new(),
            next_cookie: 1,
            save,
        }
    }
}

#[implement(IFileOpenDialog)]
struct OpenDialog {
    state: Mutex<State>,
}

impl OpenDialog {
    fn new() -> Self {
        LIVE.fetch_add(1, Ordering::SeqCst);
        Self { state: Mutex::new(State::new(false)) }
    }
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Drop for OpenDialog {
    fn drop(&mut self) {
        LIVE.fetch_sub(1, Ordering::SeqCst);
    }
}

fn item_for(path: &Path) -> Result<IShellItem> {
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(path.to_string_lossy().as_ref()), None::<&IBindCtx>) }
}

fn item_path(item: &IShellItem) -> Result<PathBuf> {
    unsafe {
        let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
        let text = name.to_string();
        CoTaskMemFree(Some(name.0.cast::<c_void>().cast_const()));
        text.map(PathBuf::from).map_err(|_| Error::from(E_FAIL))
    }
}

fn co_string(text: &str) -> Result<PWSTR> {
    let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let p = CoTaskMemAlloc(wide.len() * 2).cast::<u16>();
        if p.is_null() {
            return Err(E_OUTOFMEMORY.into());
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
        Ok(PWSTR(p))
    }
}

fn text_of(p: &PCWSTR) -> String {
    if p.is_null() { String::new() } else { unsafe { p.to_string().unwrap_or_default() } }
}

/// The application's name for the picker's heading, and where its window is.
fn owner_info(owner: HWND) -> (String, Option<[i32; 4]>) {
    if owner.0.is_null() {
        return ("an application".into(), None);
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(owner, Some(&mut pid)) };
    let app = winrust_common::proc::exe_name(pid).filter(|n| !n.is_empty()).unwrap_or_else(|| "an application".into());
    let mut r = RECT::default();
    let over = unsafe { GetWindowRect(owner, &mut r) }.is_ok().then_some([r.left, r.top, r.right, r.bottom]);
    (app, over)
}

#[implement(IFileSaveDialog)]
struct SaveDialog {
    state: Mutex<State>,
}

impl SaveDialog {
    fn new() -> Self {
        LIVE.fetch_add(1, Ordering::SeqCst);
        Self { state: Mutex::new(State::new(true)) }
    }
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Drop for SaveDialog {
    fn drop(&mut self) {
        LIVE.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Runs the picker for a dialog and records what was chosen. Save: the default extension is added and replacing a file is asked first.
fn show(state: &Mutex<State>, owner: HWND) -> Result<()> {
    let lock = || state.lock().unwrap_or_else(|e| e.into_inner());
    let (options, save, filters, type_index, start, default_ext, mut suggested) = {
        let s = lock();
        (s.options, s.save, s.filters.clone(), s.type_index, s.folder.clone().or_else(|| s.default_folder.clone()), s.default_ext.clone(),
            if s.save { file_name_only(&s.name) } else { None })
    };
    let (mode, multiple) = mode_for(options, save);
    let filter = type_index.checked_sub(1).and_then(|i| filters.get(i as usize)).and_then(|(name, spec)| filter_from(name, spec));
    let (app, over) = owner_info(owner);
    loop {
        let request = Assist { mode, app: app.clone(), suggested: suggested.clone(), filter: filter.clone(), over, multiple, start: start.clone() };
        // The picker is a window with its own message loop: it gets a thread of its own, and this call waits for it.
        let choice = std::thread::Builder::new()
            .name("file-dialog-picker".into())
            .spawn(move || browse::assist(request))
            .map_err(|_| Error::from(E_FAIL))?
            .join()
            .map_err(|_| Error::from(E_FAIL))?;
        let Some(mut paths) = outcome(choice, mode, multiple) else {
            lock().paths.clear();
            return Err(cancelled());
        };
        if save {
            let path = with_default_extension(paths.remove(0), &default_ext);
            if must_confirm(options, path.exists()) && !confirm_overwrite(&path) {
                // "No": back to the picker with that name, as the system dialog goes back to its own
                suggested = path.file_name().map(PathBuf::from);
                continue;
            }
            paths = vec![path];
        }
        lock().paths = paths;
        return Ok(());
    }
}

/// What both dialogs have in common: the modal window and the `IFileDialog` methods.
macro_rules! file_dialog_impls {
    ($imp:ident) => {
impl IModalWindow_Impl for $imp {
        fn Show(&self, hwndowner: HWND) -> Result<()> {
            show(&self.state, hwndowner)
        }
    }

    impl IFileDialog_Impl for $imp {
        fn SetFileTypes(&self, cfiletypes: u32, rgfilterspec: *const COMDLG_FILTERSPEC) -> Result<()> {
            if rgfilterspec.is_null() || cfiletypes > 256 {
                return Err(E_INVALIDARG.into());
            }
            let specs = unsafe { std::slice::from_raw_parts(rgfilterspec, cfiletypes as usize) };
            self.state().filters = specs.iter().map(|s| (text_of(&PCWSTR(s.pszName.0)), text_of(&PCWSTR(s.pszSpec.0)))).collect();
            Ok(())
        }
        fn SetFileTypeIndex(&self, ifiletype: u32) -> Result<()> {
            self.state().type_index = ifiletype.max(1);
            Ok(())
        }
        fn GetFileTypeIndex(&self) -> Result<u32> {
            Ok(self.state().type_index)
        }
        fn Advise(&self, _pfde: Ref<IFileDialogEvents>) -> Result<u32> {
            // accepted so the application goes on; its handlers are not called yet
            let mut s = self.state();
            let cookie = s.next_cookie;
            s.next_cookie += 1;
            Ok(cookie)
        }
        fn Unadvise(&self, _dwcookie: u32) -> Result<()> {
            Ok(())
        }
        fn SetOptions(&self, fos: FILEOPENDIALOGOPTIONS) -> Result<()> {
            self.state().options = fos.0;
            Ok(())
        }
        fn GetOptions(&self) -> Result<FILEOPENDIALOGOPTIONS> {
            Ok(FILEOPENDIALOGOPTIONS(self.state().options))
        }
        fn SetDefaultFolder(&self, psi: Ref<IShellItem>) -> Result<()> {
            let path = item_path(psi.ok()?)?;
            self.state().default_folder = Some(path);
            Ok(())
        }
        fn SetFolder(&self, psi: Ref<IShellItem>) -> Result<()> {
            let path = item_path(psi.ok()?)?;
            self.state().folder = Some(path);
            Ok(())
        }
        fn GetFolder(&self) -> Result<IShellItem> {
            let s = self.state();
            let folder = s.paths.first().and_then(|p| p.parent().map(Path::to_path_buf)).or_else(|| s.folder.clone()).or_else(|| s.default_folder.clone());
            item_for(&folder.ok_or_else(|| Error::from(E_FAIL))?)
        }
        fn GetCurrentSelection(&self) -> Result<IShellItem> {
            let path = self.state().paths.first().cloned().ok_or_else(|| Error::from(E_FAIL))?;
            item_for(&path)
        }
        fn SetFileName(&self, pszname: &PCWSTR) -> Result<()> {
            self.state().name = text_of(pszname);
            Ok(())
        }
        fn GetFileName(&self) -> Result<PWSTR> {
            let s = self.state();
            let name = s.paths.first().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| s.name.clone());
            co_string(&name)
        }
        fn SetTitle(&self, psztitle: &PCWSTR) -> Result<()> {
            self.state().title = text_of(psztitle);
            Ok(())
        }
        fn SetOkButtonLabel(&self, _psztext: &PCWSTR) -> Result<()> {
            Ok(())
        }
        fn SetFileNameLabel(&self, _pszlabel: &PCWSTR) -> Result<()> {
            Ok(())
        }
        fn GetResult(&self) -> Result<IShellItem> {
            // only after a successful Show; with several files this is the first
            let path = self.state().paths.first().cloned().ok_or_else(|| Error::from(E_UNEXPECTED))?;
            item_for(&path)
        }
        fn AddPlace(&self, _psi: Ref<IShellItem>, _fdap: FDAP) -> Result<()> {
            Ok(())
        }
        fn SetDefaultExtension(&self, pszdefaultextension: &PCWSTR) -> Result<()> {
            self.state().default_ext = text_of(pszdefaultextension);
            Ok(())
        }
        fn Close(&self, _hr: HRESULT) -> Result<()> {
            Ok(())
        }
        fn SetClientGuid(&self, _guid: *const GUID) -> Result<()> {
            Ok(())
        }
        fn ClearClientData(&self) -> Result<()> {
            Ok(())
        }
        fn SetFilter(&self, _pfilter: Ref<IShellItemFilter>) -> Result<()> {
            Ok(())
        }
    }
    };
}

file_dialog_impls!(OpenDialog_Impl);
file_dialog_impls!(SaveDialog_Impl);

impl IFileOpenDialog_Impl for OpenDialog_Impl {
    fn GetResults(&self) -> Result<IShellItemArray> {
        let paths = self.state().paths.clone();
        if paths.is_empty() {
            return Err(E_UNEXPECTED.into());
        }
        items_array(&paths)
    }
    fn GetSelectedItems(&self) -> Result<IShellItemArray> {
        self.GetResults()
    }
}

impl IFileSaveDialog_Impl for SaveDialog_Impl {
    fn SetSaveAsItem(&self, psi: Ref<IShellItem>) -> Result<()> {
        // an existing item to save as: its name is proposed, its folder is where the picker starts
        let path = item_path(psi.ok()?)?;
        let mut s = self.state();
        s.name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        s.folder = path.parent().map(Path::to_path_buf);
        Ok(())
    }
    fn SetProperties(&self, _pstore: Ref<IPropertyStore>) -> Result<()> {
        Ok(())
    }
    fn SetCollectedProperties(&self, _plist: Ref<IPropertyDescriptionList>, _fappenddefault: BOOL) -> Result<()> {
        Ok(())
    }
    fn GetProperties(&self) -> Result<IPropertyStore> {
        Err(E_NOTIMPL.into())
    }
    fn ApplyProperties(&self, _psi: Ref<IShellItem>, _pstore: Ref<IPropertyStore>, _hwnd: HWND, _psink: Ref<IFileOperationProgressSink>) -> Result<()> {
        Ok(())
    }
}

// ---- the result array ------------------------------------------------------------------------------------------------

/// Real shell items (made by Windows from the paths) behind a small array and enumerator of our own.
#[implement(IShellItemArray)]
struct ItemArray {
    items: Vec<IShellItem>,
}

#[implement(IEnumShellItems)]
struct ItemEnum {
    items: Vec<IShellItem>,
    pos: Mutex<usize>,
}

pub(crate) fn items_array(paths: &[PathBuf]) -> Result<IShellItemArray> {
    let items = paths.iter().map(|p| item_for(p)).collect::<Result<Vec<_>>>()?;
    Ok(ItemArray { items }.into())
}

impl IShellItemArray_Impl for ItemArray_Impl {
    fn BindToHandler(&self, _pbc: Ref<IBindCtx>, _bhid: *const GUID, _riid: *const GUID, _ppvout: *mut *mut c_void) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn GetPropertyStore(&self, _flags: GETPROPERTYSTOREFLAGS, _riid: *const GUID, _ppv: *mut *mut c_void) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn GetPropertyDescriptionList(&self, _keytype: *const PROPERTYKEY, _riid: *const GUID, _ppv: *mut *mut c_void) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn GetAttributes(&self, attribflags: SIATTRIBFLAGS, sfgaomask: SFGAO_FLAGS) -> Result<SFGAO_FLAGS> {
        let values = self.items.iter().map(|i| unsafe { i.GetAttributes(sfgaomask) }.map(|f| f.0)).collect::<Result<Vec<_>>>()?;
        combine_attributes(attribflags.0, &values).map(SFGAO_FLAGS).ok_or_else(|| Error::from(E_INVALIDARG))
    }
    fn GetCount(&self) -> Result<u32> {
        Ok(self.items.len() as u32)
    }
    fn GetItemAt(&self, dwindex: u32) -> Result<IShellItem> {
        self.items.get(dwindex as usize).cloned().ok_or_else(|| Error::from(E_INVALIDARG))
    }
    fn EnumItems(&self) -> Result<IEnumShellItems> {
        Ok(ItemEnum { items: self.items.clone(), pos: Mutex::new(0) }.into())
    }
}

impl IEnumShellItems_Impl for ItemEnum_Impl {
    fn Next(&self, celt: u32, rgelt: *mut Option<IShellItem>, pceltfetched: *mut u32) -> Result<()> {
        let mut pos = self.pos.lock().unwrap_or_else(|e| e.into_inner());
        let range = take_range(*pos, self.items.len(), celt);
        for (slot, item) in range.clone().enumerate() {
            // the caller's memory is not initialised: write, do not assign
            unsafe { rgelt.add(slot).write(Some(self.items[item].clone())) };
        }
        let got = range.len();
        *pos = range.end;
        if !pceltfetched.is_null() {
            unsafe { *pceltfetched = got as u32 };
        }
        if got as u32 == celt { Ok(()) } else { Err(S_FALSE.into()) }
    }
    fn Skip(&self, celt: u32) -> Result<()> {
        let mut pos = self.pos.lock().unwrap_or_else(|e| e.into_inner());
        let range = take_range(*pos, self.items.len(), celt);
        *pos = range.end;
        if range.len() as u32 == celt { Ok(()) } else { Err(S_FALSE.into()) }
    }
    fn Reset(&self) -> Result<()> {
        *self.pos.lock().unwrap_or_else(|e| e.into_inner()) = 0;
        Ok(())
    }
    fn Clone(&self) -> Result<IEnumShellItems> {
        let pos = *self.pos.lock().unwrap_or_else(|e| e.into_inner());
        Ok(ItemEnum { items: self.items.clone(), pos: Mutex::new(pos) }.into())
    }
}

// ---- the class object and its registration ---------------------------------------------------------------------------

#[implement(IClassFactory)]
struct Factory {
    save: bool,
}

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, punkouter: Ref<IUnknown>, riid: *const GUID, ppvobject: *mut *mut c_void) -> Result<()> {
        if ppvobject.is_null() || riid.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe { *ppvobject = std::ptr::null_mut() };
        if !punkouter.is_null() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        if self.save {
            let dialog: IFileSaveDialog = SaveDialog::new().into();
            unsafe { dialog.query(riid, ppvobject).ok() }
        } else {
            let dialog: IFileOpenDialog = OpenDialog::new().into();
            unsafe { dialog.query(riid, ppvobject).ok() }
        }
    }
    fn LockServer(&self, flock: BOOL) -> Result<()> {
        LOCKS.fetch_add(if flock.as_bool() { 1 } else { -1 }, Ordering::SeqCst);
        Ok(())
    }
}

fn override_is_on(key: &str, exe: &str) -> bool {
    override_active(winrust_common::reg::get_text(key, "").as_deref(), exe)
}

/// One class served here: its CLSID, the registry key of its override, its factory and its registration while there is one.
struct Served {
    clsid: GUID,
    key: &'static str,
    factory: IClassFactory,
    cookie: Option<u32>,
}

/// Registers each class object while its override points here and revokes it when it does not. With `idle` it also returns once no
/// override is left, or nothing has used the server for that long (a server COM started for one dialog).
fn serve(idle: Option<Duration>) {
    let Ok(exe) = std::env::current_exe() else { return };
    let exe = exe.to_string_lossy().into_owned();
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return;
        }
    }
    let mut served = [
        Served { clsid: FileOpenDialog, key: OPEN_KEY, factory: Factory { save: false }.into(), cookie: None },
        Served { clsid: FileSaveDialog, key: SAVE_KEY, factory: Factory { save: true }.into(), cookie: None },
    ];
    let mut last_used = Instant::now();
    loop {
        let mut any = false;
        for c in &mut served {
            let on = override_is_on(c.key, &exe);
            any |= on;
            match (on, c.cookie) {
                (true, None) => c.cookie = unsafe { CoRegisterClassObject(&c.clsid, &c.factory, CLSCTX_LOCAL_SERVER, REGCLS_MULTIPLEUSE) }.ok(),
                (false, Some(cookie)) => {
                    unsafe { let _ = CoRevokeClassObject(cookie); }
                    c.cookie = None;
                }
                _ => {}
            }
        }
        if LIVE.load(Ordering::SeqCst) > 0 || LOCKS.load(Ordering::SeqCst) > 0 {
            last_used = Instant::now();
        }
        if let Some(limit) = idle {
            if !any || last_used.elapsed() > limit {
                break;
            }
        }
        std::thread::sleep(POLL);
    }
    for c in &mut served {
        if let Some(cookie) = c.cookie.take() {
            unsafe { let _ = CoRevokeClassObject(cookie); }
        }
    }
    drop(served);
    unsafe { CoUninitialize() };
}

/// In the running bar: a background thread that serves while the toggle is on.
pub fn start_in_bar() {
    let _ = std::thread::Builder::new().name("file-dialog-server".into()).spawn(|| serve(None));
}

/// `topbar.exe --file-dialog-server`: the process COM starts when the bar is not running to answer.
pub fn run_standalone() {
    serve(Some(IDLE_EXIT));
}

#[cfg(test)]
#[path = "file_dialog_server_tests.rs"]
mod tests;
