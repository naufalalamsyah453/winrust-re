//! In-process stand-in for the system's file dialogs (`InprocServer32` under HKCU, written by the Settings switch).
//!
//! It is loaded into other applications, so it must never take one down: nothing here panics (the release profile aborts), every
//! failure ends in the system's own dialog, and it never unloads itself. The order of attempts for each request:
//!  1. the running bar (`topbar.exe`) through its `LocalServer32` class object, only when the bar is already running (a COM
//!     launch of a bar that is not running could hang the application's dialog);
//!  2. the system's own class factory from `shell32.dll`.
//! The bar's own process skips step 1 (a dialog of the bar asking the bar would wait for itself).
#![allow(non_snake_case)]

use std::ffi::c_void;
use std::ptr::null_mut;
use windows::{
    Win32::{
        Foundation::{CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_POINTER, S_FALSE},
        System::{
            Com::{CLSCTX_LOCAL_SERVER, CoGetClassObject, IClassFactory, IClassFactory_Impl},
            Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
            LibraryLoader::{GetModuleFileNameW, GetProcAddress, LoadLibraryW},
            SystemInformation::GetSystemDirectoryW,
        },
    },
    core::{BOOL, GUID, HRESULT, IUnknown, Interface, PCWSTR, Ref, Result, implement, s},
};

const FILE_OPEN_DIALOG: GUID = GUID::from_u128(0xDC1C5A9C_E88A_4dde_A5A1_60F82A20AEF7);
const FILE_SAVE_DIALOG: GUID = GUID::from_u128(0xC0B4E2F3_BA21_4773_8DBA_335EC946EB8B);

/// Whether a path (or bare file name) is the bar's executable.
pub fn is_bar_exe(path: &str) -> bool {
    path.rsplit(['\\', '/']).next().is_some_and(|n| n.eq_ignore_ascii_case("topbar.exe"))
}

/// Whether this shim serves the class.
pub fn serves(clsid: &GUID) -> bool {
    *clsid == FILE_OPEN_DIALOG || *clsid == FILE_SAVE_DIALOG
}

fn utf16(buf: &[u16]) -> String {
    String::from_utf16_lossy(buf.split(|&c| c == 0).next().unwrap_or(&[]))
}

/// This process is the bar itself.
fn in_the_bar() -> bool {
    let mut buf = [0u16; 520];
    let n = unsafe { GetModuleFileNameW(None, &mut buf) } as usize;
    n > 0 && n <= buf.len() && is_bar_exe(&utf16(&buf[..n]))
}

/// A `topbar.exe` process exists.
fn bar_running() -> bool {
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = false;
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            if is_bar_exe(&utf16(&e.szExeFile)) {
                found = true;
                break;
            }
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = windows::Win32::Foundation::CloseHandle(snap);
        found
    }
}

/// Asks `factory` for the object; the result goes straight into `ppv`.
unsafe fn create_from(factory: &IClassFactory, riid: *const GUID, ppv: *mut *mut c_void) -> Result<()> {
    unsafe { (Interface::vtable(factory).CreateInstance)(factory.as_raw(), null_mut(), riid, ppv).ok() }
}

/// The running bar's class object for the CLSID.
fn from_bar(clsid: &GUID, riid: *const GUID, ppv: *mut *mut c_void) -> Result<()> {
    unsafe {
        let factory: IClassFactory = CoGetClassObject(clsid, CLSCTX_LOCAL_SERVER, None)?;
        create_from(&factory, riid, ppv)
    }
}

/// The system's own class factory: `DllGetClassObject` of `shell32.dll` (already loaded in any application that has a dialog).
fn from_system(clsid: &GUID, riid: *const GUID, ppv: *mut *mut c_void) -> Result<()> {
    unsafe {
        let mut dir = [0u16; 260];
        let n = GetSystemDirectoryW(Some(&mut dir)) as usize;
        if n == 0 || n >= dir.len() {
            return Err(E_FAIL.into());
        }
        let mut path: Vec<u16> = dir[..n].to_vec();
        path.extend(r"\shell32.dll".encode_utf16());
        path.push(0);
        let module = LoadLibraryW(PCWSTR(path.as_ptr()))?;
        let Some(entry) = GetProcAddress(module, s!("DllGetClassObject")) else { return Err(E_FAIL.into()) };
        type Entry = unsafe extern "system" fn(*const GUID, *const GUID, *mut *mut c_void) -> HRESULT;
        let entry: Entry = std::mem::transmute(entry);
        let mut raw = null_mut();
        entry(clsid, &IClassFactory::IID, &mut raw).ok()?;
        if raw.is_null() {
            return Err(E_FAIL.into());
        }
        let factory = IClassFactory::from_raw(raw);
        create_from(&factory, riid, ppv)
    }
}

#[implement(IClassFactory)]
struct Shim {
    clsid: GUID,
}

impl IClassFactory_Impl for Shim_Impl {
    fn CreateInstance(&self, punkouter: Ref<IUnknown>, riid: *const GUID, ppvobject: *mut *mut c_void) -> Result<()> {
        if ppvobject.is_null() || riid.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe { *ppvobject = null_mut() };
        if !punkouter.is_null() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        if !in_the_bar() && bar_running() && from_bar(&self.clsid, riid, ppvobject).is_ok() {
            return Ok(());
        }
        unsafe { *ppvobject = null_mut() };
        from_system(&self.clsid, riid, ppvobject)
    }
    fn LockServer(&self, _lock: BOOL) -> Result<()> {
        Ok(())
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(rclsid: *const GUID, riid: *const GUID, ppv: *mut *mut c_void) -> HRESULT {
    if rclsid.is_null() || riid.is_null() || ppv.is_null() {
        return E_POINTER;
    }
    unsafe { *ppv = null_mut() };
    let clsid = unsafe { *rclsid };
    if !serves(&clsid) {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let factory: IClassFactory = Shim { clsid }.into();
    unsafe { factory.query(riid, ppv) }
}

/// Never unloads: an application may still hold objects of the system's dialog that this DLL's code created.
#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    S_FALSE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_bar_is_the_bar() {
        assert!(is_bar_exe(r"C:\Program Files\topbar\topbar.exe"));
        assert!(is_bar_exe("TopBar.EXE"));
        assert!(!is_bar_exe(r"C:\Windows\notepad.exe"));
        assert!(!is_bar_exe(r"C:\x\topbar.exe.bak"));
        assert!(!is_bar_exe(""));
    }

    #[test]
    fn serves_the_open_and_save_dialogs_only() {
        assert!(serves(&FILE_OPEN_DIALOG) && serves(&FILE_SAVE_DIALOG));
        assert!(!serves(&GUID::from_u128(1)));
    }

    #[test]
    fn utf16_stops_at_the_first_nul() {
        assert_eq!(utf16(&[b'a' as u16, b'b' as u16, 0, b'c' as u16]), "ab");
        assert_eq!(utf16(&[]), "");
    }

    #[test]
    fn clsids_match_the_ones_the_settings_switch_writes() {
        assert_eq!(format!("{:?}", FILE_OPEN_DIALOG).to_uppercase(), "DC1C5A9C-E88A-4DDE-A5A1-60F82A20AEF7");
        assert_eq!(format!("{:?}", FILE_SAVE_DIALOG).to_uppercase(), "C0B4E2F3-BA21-4773-8DBA-335EC946EB8B");
    }
}
