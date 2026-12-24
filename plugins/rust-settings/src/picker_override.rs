//! Registers (and unregisters) WinRust as the per-user `FileOpenDialog` / `FileSaveDialog` COM server under
//! `HKCU\Software\Classes\CLSID\...`, so this account's apps get the WinRust picker instead of the native one. Per-user (HKCU), so no
//! admin rights are needed for the write itself; the Settings toggle still relaunches elevated, purely as a native, disclosed UAC
//! consent prompt before the write.
//!
//! Two entries per dialog: `LocalServer32` (the running bar answers applications that ask for any context) and, when the shim DLL
//! is installed, `InprocServer32` (applications that ask `CLSCTX_INPROC_SERVER` never look at `LocalServer32`; the shim answers them
//! and hands the request to the bar, or to the system's own dialog when it cannot).
//!
//! This only swaps the dialogs' activation target. It does not touch Windows Security / Defender in any way.

/// The `FileOpenDialog` CLSID (`{DC1C5A9C-E88A-4dde-A5A1-60F82A20AEF7}`).
pub const FILE_OPEN_DIALOG_CLSID: &str = "{DC1C5A9C-E88A-4dde-A5A1-60F82A20AEF7}";
/// The `FileSaveDialog` CLSID (`{C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}`).
pub const FILE_SAVE_DIALOG_CLSID: &str = "{C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}";
/// Both dialogs are overridden together: the person turns the picker on or off, not one of its two halves.
pub const CLSIDS: [&str; 2] = [FILE_OPEN_DIALOG_CLSID, FILE_SAVE_DIALOG_CLSID];

fn key(clsid: &str) -> String {
    format!(r"HKCU\Software\Classes\CLSID\{clsid}\LocalServer32")
}

fn inproc_key(clsid: &str) -> String {
    format!(r"HKCU\Software\Classes\CLSID\{clsid}\InprocServer32")
}

/// The command line COM should launch for these CLSIDs: `topbar.exe` with the
/// marker argument it checks at startup to register as the class server.
pub fn command_line(topbar_exe: &str) -> String {
    format!("\"{topbar_exe}\" --file-dialog-server")
}

/// Points the CLSID's `LocalServer32` default value at `command_line` and, when `dll` is given, its `InprocServer32` at that DLL
/// (threading model `Both`: the shim keeps no state). true when every write reports success.
pub fn install(clsid: &str, command_line: &str, dll: Option<&str>, mut write: impl FnMut(&str, &str, &str) -> bool) -> bool {
    write(&key(clsid), "", command_line)
        && dll.is_none_or(|d| write(&inproc_key(clsid), "", d) && write(&inproc_key(clsid), "ThreadingModel", "Both"))
}

/// The CLSID key that `LocalServer32` sits under.
fn parent(clsid: &str) -> String {
    format!(r"HKCU\Software\Classes\CLSID\{clsid}")
}

/// Removes the override so the CLSID falls back to Windows' own HKCR entry. The per-user CLSID key that held it is then offered to
/// `tidy`, which removes it only when nothing else is in it: a per-user key that stays behind empty could keep shadowing the system's.
/// true when the override is gone (also true if it was already gone).
pub fn uninstall(clsid: &str, mut delete: impl FnMut(&str), tidy: impl FnOnce(&str)) -> bool {
    delete(&key(clsid));
    delete(&inproc_key(clsid));
    tidy(&parent(clsid));
    true
}

/// Whether the CLSID is currently overridden to the given command line (and, when the shim is installed, to the shim).
pub fn is_installed(clsid: &str, command_line: &str, dll: Option<&str>, mut read: impl FnMut(&str, &str) -> Option<String>) -> bool {
    read(&key(clsid), "").as_deref() == Some(command_line)
        && dll.is_none_or(|d| read(&inproc_key(clsid), "").as_deref().is_some_and(|v| v.eq_ignore_ascii_case(d)))
}

/// Overrides every dialog CLSID. If one write fails the ones already made are taken back, so the registry is never left with only
/// one half of the picker. true when all were written.
pub fn install_all(
    command_line: &str,
    dll: Option<&str>,
    mut write: impl FnMut(&str, &str, &str) -> bool,
    mut delete: impl FnMut(&str),
    mut tidy: impl FnMut(&str),
) -> bool {
    for (done, clsid) in CLSIDS.iter().enumerate() {
        if !install(clsid, command_line, dll, &mut write) {
            // what the failed one managed to write, and the ones before it
            for failed_or_earlier in &CLSIDS[..=done] {
                uninstall(failed_or_earlier, &mut delete, &mut tidy);
            }
            return false;
        }
    }
    true
}

/// Removes every dialog override.
pub fn uninstall_all(mut delete: impl FnMut(&str), mut tidy: impl FnMut(&str)) -> bool {
    CLSIDS.iter().fold(true, |ok, clsid| uninstall(clsid, &mut delete, &mut tidy) && ok)
}

/// Whether every dialog CLSID is overridden to the command line (one half is not "on").
pub fn is_installed_all(command_line: &str, dll: Option<&str>, mut read: impl FnMut(&str, &str) -> Option<String>) -> bool {
    CLSIDS.iter().all(|clsid| is_installed(clsid, command_line, dll, &mut read))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, collections::HashMap};

    #[derive(Default)]
    struct Registry(RefCell<HashMap<(String, String), String>>);

    impl Registry {
        fn write(&self, path: &str, name: &str, v: &str) -> bool {
            self.0.borrow_mut().insert((path.into(), name.into()), v.into());
            true
        }
        fn read(&self, path: &str, name: &str) -> Option<String> {
            self.0.borrow().get(&(path.into(), name.into())).cloned()
        }
        fn delete(&self, path: &str) {
            self.0.borrow_mut().retain(|(p, _), _| p != path);
        }
    }

    const CLSID: &str = FILE_OPEN_DIALOG_CLSID;
    const CMD: &str = "\"C:\\Program Files\\topbar\\topbar.exe\" --file-dialog-server";
    const DLL: &str = r"C:\Program Files\topbar\winrust_dialog_shim.dll";

    #[test]
    fn installs_then_reports_installed() {
        let reg = Registry::default();
        assert!(!is_installed(CLSID, CMD, None, |p, n| reg.read(p, n)));
        assert!(install(CLSID, CMD, None, |p, n, v| reg.write(p, n, v)));
        assert!(is_installed(CLSID, CMD, None, |p, n| reg.read(p, n)));
        assert_eq!(reg.read(&key(CLSID), ""), Some(CMD.into()));
        assert_eq!(reg.read(&inproc_key(CLSID), ""), None, "no shim, no InprocServer32");
    }

    #[test]
    fn the_shim_is_registered_in_process_with_a_threading_model() {
        let reg = Registry::default();
        assert!(install(CLSID, CMD, Some(DLL), |p, n, v| reg.write(p, n, v)));
        assert_eq!(reg.read(&inproc_key(CLSID), ""), Some(DLL.into()));
        assert_eq!(reg.read(&inproc_key(CLSID), "ThreadingModel"), Some("Both".into()));
        assert!(is_installed(CLSID, CMD, Some(DLL), |p, n| reg.read(p, n)));
        assert!(is_installed(CLSID, CMD, Some(&DLL.to_lowercase()), |p, n| reg.read(p, n)), "paths compare without case");
    }

    #[test]
    fn an_install_without_the_shim_is_not_on_once_the_shim_exists() {
        // an earlier version wrote LocalServer32 only: the switch reads off until it is turned on again
        let reg = Registry::default();
        install(CLSID, CMD, None, |p, n, v| reg.write(p, n, v));
        assert!(!is_installed(CLSID, CMD, Some(DLL), |p, n| reg.read(p, n)));
    }

    #[test]
    fn uninstall_removes_both_entries() {
        let reg = Registry::default();
        install(CLSID, CMD, Some(DLL), |p, n, v| reg.write(p, n, v));
        assert!(uninstall(CLSID, |p| reg.delete(p), |_| {}));
        assert!(!is_installed(CLSID, CMD, None, |p, n| reg.read(p, n)));
        assert_eq!(reg.read(&inproc_key(CLSID), ""), None);
        assert_eq!(reg.read(&inproc_key(CLSID), "ThreadingModel"), None);
    }

    #[test]
    fn a_stale_or_foreign_value_does_not_read_as_installed() {
        let reg = Registry::default();
        reg.write(&key(CLSID), "", "\"notepad.exe\"");
        assert!(!is_installed(CLSID, CMD, None, |p, n| reg.read(p, n)));
    }

    #[test]
    fn both_dialogs_are_overridden_and_removed_together() {
        let reg = Registry::default();
        assert!(!is_installed_all(CMD, Some(DLL), |p, n| reg.read(p, n)));
        assert!(install_all(CMD, Some(DLL), |p, n, v| reg.write(p, n, v), |p| reg.delete(p), |_| {}));
        assert!(is_installed_all(CMD, Some(DLL), |p, n| reg.read(p, n)));
        assert_eq!(reg.read(&key(FILE_SAVE_DIALOG_CLSID), ""), Some(CMD.into()));
        assert_eq!(reg.read(&inproc_key(FILE_SAVE_DIALOG_CLSID), ""), Some(DLL.into()));
        assert!(uninstall_all(|p| reg.delete(p), |_| {}));
        assert!(!is_installed(FILE_OPEN_DIALOG_CLSID, CMD, None, |p, n| reg.read(p, n)));
        assert!(!is_installed(FILE_SAVE_DIALOG_CLSID, CMD, None, |p, n| reg.read(p, n)));
        assert!(reg.0.borrow().is_empty(), "nothing of the override is left");
    }

    #[test]
    fn one_half_is_not_on_and_a_failed_write_leaves_nothing() {
        let reg = Registry::default();
        install(FILE_OPEN_DIALOG_CLSID, CMD, Some(DLL), |p, n, v| reg.write(p, n, v));
        assert!(!is_installed_all(CMD, Some(DLL), |p, n| reg.read(p, n)), "only the open dialog is overridden");
        // the write of the second dialog fails: everything written before is taken back
        let empty = Registry::default();
        let mut writes = 0;
        let ok = install_all(CMD, Some(DLL), |p, n, v| { writes += 1; writes <= 3 && empty.write(p, n, v) }, |p| empty.delete(p), |_| {});
        assert!(!ok);
        assert!(empty.0.borrow().is_empty());
    }

    #[test]
    fn a_failed_inproc_write_takes_back_the_local_one_too() {
        let reg = Registry::default();
        let ok = install_all(CMD, Some(DLL), |p, n, v| !p.ends_with("InprocServer32") && reg.write(p, n, v), |p| reg.delete(p), |_| {});
        assert!(!ok);
        assert!(reg.0.borrow().is_empty());
    }

    #[test]
    fn the_clsids_are_the_system_ones() {
        assert_eq!(FILE_OPEN_DIALOG_CLSID, "{DC1C5A9C-E88A-4dde-A5A1-60F82A20AEF7}");
        assert_eq!(FILE_SAVE_DIALOG_CLSID, "{C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}");
    }

    #[test]
    fn the_clsid_key_is_offered_for_tidying_after_its_override_goes() {
        let (deleted, tidied) = (RefCell::new(vec![]), RefCell::new(vec![]));
        uninstall_all(|p| deleted.borrow_mut().push(p.to_owned()), |p| tidied.borrow_mut().push(p.to_owned()));
        assert_eq!(tidied.borrow().len(), 2);
        for t in tidied.borrow().iter() {
            assert!(t.starts_with(r"HKCU\Software\Classes\CLSID\{"));
            assert!(deleted.borrow().contains(&format!(r"{t}\LocalServer32")));
            assert!(deleted.borrow().contains(&format!(r"{t}\InprocServer32")));
        }
        // a failed install tidies the key it may have started
        let tidied = RefCell::new(vec![]);
        assert!(!install_all(CMD, None, |_, _, _| false, |_| {}, |p| tidied.borrow_mut().push(p.to_owned())));
        assert_eq!(tidied.borrow().len(), 1);
    }
}
