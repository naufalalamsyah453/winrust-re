//! Registers (and unregisters) WinRust as the per-user `FileOpenDialog` COM
//! server under `HKCU\Software\Classes\CLSID\...`, so this account's apps get
//! the WinRust picker instead of the native one. Per-user (HKCU), so no admin
//! rights are needed for the write itself; the Settings toggle still relaunches
//! elevated, purely as a native, disclosed UAC consent prompt before the write.
//!
//! This only swaps the `FileOpenDialog` activation target. It does not touch
//! Windows Security / Defender in any way.

/// The `IFileOpenDialog` CLSID (`{DC1C5A9C-E88A-4dde-A5A1-60F82A20AEF7}`).
pub const FILE_OPEN_DIALOG_CLSID: &str = "{DC1C5A9C-E88A-4dde-A5A1-60F82A20AEF7}";

fn key(clsid: &str) -> String {
    format!(r"HKCU\Software\Classes\CLSID\{clsid}\LocalServer32")
}

/// The command line COM should launch for this CLSID: `topbar.exe` with the
/// marker argument it checks at startup to register as the class server.
pub fn command_line(topbar_exe: &str) -> String {
    format!("\"{topbar_exe}\" --file-dialog-server")
}

/// Points the CLSID's `LocalServer32` default value at `command_line`.
/// true when the registry write reports success.
pub fn install(clsid: &str, command_line: &str, write: impl FnOnce(&str, &str, &str) -> bool) -> bool {
    write(&key(clsid), "", command_line)
}

/// Removes the override so the CLSID falls back to Windows' own HKCR entry.
/// true when the key is gone (also true if it was already gone).
pub fn uninstall(clsid: &str, delete: impl FnOnce(&str)) -> bool {
    delete(&key(clsid));
    true
}

/// Whether the CLSID is currently overridden to the given command line.
pub fn is_installed(clsid: &str, command_line: &str, read: impl FnOnce(&str, &str) -> Option<String>) -> bool {
    read(&key(clsid), "").as_deref() == Some(command_line)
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
    const CMD: &str = "\"C:\\Program Files\\WinRust\\topbar.exe\" --file-dialog-server";

    #[test]
    fn installs_then_reports_installed() {
        let reg = Registry::default();
        assert!(!is_installed(CLSID, CMD, |p, n| reg.read(p, n)));
        assert!(install(CLSID, CMD, |p, n, v| reg.write(p, n, v)));
        assert!(is_installed(CLSID, CMD, |p, n| reg.read(p, n)));
        assert_eq!(reg.read(&key(CLSID), ""), Some(CMD.into()));
    }

    #[test]
    fn uninstall_removes_the_override() {
        let reg = Registry::default();
        install(CLSID, CMD, |p, n, v| reg.write(p, n, v));
        assert!(uninstall(CLSID, |p| reg.delete(p)));
        assert!(!is_installed(CLSID, CMD, |p, n| reg.read(p, n)));
    }

    #[test]
    fn a_stale_or_foreign_value_does_not_read_as_installed() {
        let reg = Registry::default();
        reg.write(&key(CLSID), "", "\"notepad.exe\"");
        assert!(!is_installed(CLSID, CMD, |p, n| reg.read(p, n)));
    }
}
