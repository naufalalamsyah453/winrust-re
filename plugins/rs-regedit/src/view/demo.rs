//! The states the design shows ("States" of RegistryEditor.dc.html), for the renders. They run on a made-up registry (`Fake`) with
//! the keys and values of the design: nothing of this machine is read and nothing is written anywhere.
use super::*;
use crate::find::Hit;
use crate::model::REG_NONE;
use crate::reg::{Ace, Fake};
use crate::regfile::Summary;

pub const STATES: [&str; 34] = [
    "key", "tree-focus", "read-only", "no-such-key", "edit-string", "edit-hex", "edit-decimal", "edit-error", "edit-multi", "edit-binary", "delete-key", "delete-value", "protected", "rename-key", "name-taken", "find-options", "find-searching", "find-found",
    "find-no-more", "menu-file", "menu-edit", "menu-fav", "menu-key", "menu-value", "import", "permissions", "backups", "admin", "maximized",
    // not in the mockup: the menu of New, a type that is shown and not edited, an empty key, nothing found
    "menu-new", "unknown-type", "empty-key", "find-nothing", "elevation",
];

/// The window of a state, and whether it fills the stage.
pub fn window_of(state: &str) -> (f32, f32, bool) {
    if state == "maximized" { (1240.0, 820.0, true) } else { (1000.0, 640.0, false) }
}

const BAR: &str = "HKEY_CURRENT_USER\\Software\\WinRust\\Bar";
const HKLM_RUN: &str = "HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run";

fn expand(name: &str, s: &str) -> Value {
    Value::new(name, REG_EXPAND_SZ, model::sz_bytes(s))
}

/// The registry of the design.
pub fn registry() -> Fake {
    let r = Fake::new();
    let multi = |n: &str, l: &[&str]| Value::new(n, REG_MULTI_SZ, model::multi_bytes(&l.iter().map(|s| s.to_string()).collect::<Vec<_>>()));
    r.put("HKEY_CLASSES_ROOT\\.txt", vec![Value::sz("", "txtfile"), Value::sz("Content Type", "text/plain")])
        .put("HKEY_CLASSES_ROOT\\Directory\\shell", vec![])
        .put("HKEY_CURRENT_USER\\Console", vec![Value::dword("FontSize", 0x100000)])
        .put("HKEY_CURRENT_USER\\Control Panel\\Desktop", vec![Value::sz("WallPaper", "C:\\Windows\\Web\\Wallpaper\\Windows\\img0.jpg"), Value::sz("MenuShowDelay", "400")])
        .put("HKEY_CURRENT_USER\\Control Panel\\Mouse", vec![])
        .put("HKEY_CURRENT_USER\\Environment", vec![expand("TEMP", "%USERPROFILE%\\AppData\\Local\\Temp")])
        .put("HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer", vec![])
        .put("HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Run", vec![Value::sz("OneDrive", "\"C:\\Program Files\\Microsoft OneDrive\\OneDrive.exe\" /background"), Value::sz("WinRust", "\"C:\\Program Files\\WinRust\\topbar.exe\"")])
        .put(
            BAR,
            vec![
                Value::new("", REG_SZ, Vec::new()),
                Value::dword("AutoHide", 1),
                Value::dword("IconSize", 24),
                expand("InstallDir", "%LOCALAPPDATA%\\WinRust"),
                Value::new("LastRun", REG_QWORD, 134_102_657_410_000_000u64.to_le_bytes().to_vec()),
                Value::new("Layout", REG_BINARY, vec![1, 0, 0, 0, 0x2c, 1, 0, 0, 0x80, 7, 0, 0, 0x30, 0, 0, 0, 0x57, 0x52, 0x42, 0x41, 0x52, 0]),
                Value::dword("Opacity", 85),
                multi("PinnedApps", &["explorer.exe", "terminal.exe", "notepad.exe", "videoplayer.exe"]),
                Value::sz("Position", "bottom"),
            ],
        )
        .put("HKEY_CURRENT_USER\\Software\\WinRust\\Bar\\Widgets", vec![Value::sz("Clock", "on")])
        .put("HKEY_CURRENT_USER\\Software\\WinRust\\Island", vec![Value::dword("Enabled", 1), Value::sz("Shape", "island")])
        .put("HKEY_CURRENT_USER\\Software\\WinRust\\Themes", vec![Value::sz("", "Obsidian"), Value::dword("FollowWindows", 0)])
        .put("HKEY_CURRENT_USER\\Software\\WinRust", vec![Value::sz("Version", "0.8.3")])
        .put("HKEY_CURRENT_USER\\Software\\WinRust\\Empty", vec![])
        .put("HKEY_CURRENT_USER\\Software\\WinRust\\Odd", vec![Value::new("Marker", REG_NONE, vec![0xde, 0xad]), Value::new("Resource", 8, vec![1, 2, 3])])
        .put("HKEY_LOCAL_MACHINE\\HARDWARE", vec![])
        .put("HKEY_LOCAL_MACHINE\\SAM", vec![])
        .put(HKLM_RUN, vec![expand("SecurityHealth", "%windir%\\system32\\SecurityHealthSystray.exe"), Value::sz("RtkAudUService", "\"C:\\Windows\\System32\\RtkAudUService64.exe\" -background")])
        .put("HKEY_LOCAL_MACHINE\\SOFTWARE\\WinRust", vec![Value::sz("InstallPath", "C:\\Program Files\\WinRust"), Value::dword("Bar", 1)])
        .put("HKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet", vec![])
        .put("HKEY_USERS\\.DEFAULT", vec![])
        .put("HKEY_USERS\\S-1-5-18", vec![])
        .put("HKEY_CURRENT_CONFIG\\Software", vec![])
        .put("HKEY_CURRENT_CONFIG\\System", vec![]);
    r.set_acl(vec![
        Ace { who: "SYSTEM".into(), full: true, read: true },
        Ace { who: "Administrators".into(), full: true, read: true },
        Ace { who: "User (PC\\User)".into(), full: true, read: true },
        Ace { who: "ALL APPLICATION PACKAGES".into(), full: false, read: true },
    ]);
    r
}

fn bak(key: &str, when: &str, size: u64) -> ops::Bak {
    ops::Bak { file: PathBuf::from(format!("{}.reg", leaf(key))), key: key.into(), when: when.into(), size }
}

pub fn demo(state: &str) -> Box<dyn App> {
    let admin = state == "admin";
    let reg = registry();
    reg.set_admin(admin);
    let mut v = View::new(Env { reg: Arc::new(reg), backups: std::env::temp_dir().join("rs-regedit-demo-never-written"), settings: None, admin });
    v.favs = vec!["HKEY_CURRENT_USER\\Software\\WinRust".into(), HKLM_RUN.into()];
    v.demo_baks = Some(vec![
        bak("HKEY_CURRENT_USER\\Software\\WinRust\\Island", "2026-12-15 16:24", 1_182),
        bak("HKEY_CURRENT_USER\\Software\\Microsoft\\Windows\\CurrentVersion\\Run", "2026-12-14 09:02", 734),
        bak("HKEY_CURRENT_USER\\Software\\WinRust\\Bar\\Widgets", "2026-12-11 21:47", 18_406),
    ]);
    for p in ["HKEY_CURRENT_USER\\Software\\WinRust", "HKEY_LOCAL_MACHINE"] {
        v.open.insert(p.to_lowercase());
        v.read_kids(p);
    }
    let key = match state {
        "read-only" => HKLM_RUN,
        "protected" => "HKEY_LOCAL_MACHINE\\SOFTWARE",
        "unknown-type" => "HKEY_CURRENT_USER\\Software\\WinRust\\Odd",
        "empty-key" => "HKEY_CURRENT_USER\\Software\\WinRust\\Empty",
        _ => BAR,
    };
    let val = match state {
        "read-only" => Some("SecurityHealth"),
        "protected" | "empty-key" | "tree-focus" | "delete-key" | "rename-key" | "name-taken" | "menu-key" => None,
        "unknown-type" => Some("Marker"),
        "edit-string" => Some("Position"),
        "edit-multi" => Some("PinnedApps"),
        "edit-binary" => Some("Layout"),
        _ => Some("Opacity"),
    };
    v.go(key, val.map(String::from));
    v.rebuild_rows();
    let row = v.row_at().unwrap_or(0) as Id;
    let at_val = v.val_at().unwrap_or(0) as Id;
    let value = |v: &View, n: &str| v.vals.iter().find(|x| x.name == n).cloned().unwrap_or_else(|| Value::sz(n, ""));
    let find = |text: &str| {
        let mut tf = TextField::new();
        tf.set_text(text);
        Find { tf, opts: [true; 3], run: None, at: None, msg: Msg::None, waiting: false }
    };
    v.clicks = if val.is_some() { vec![ID_VAL + at_val] } else { vec![ID_ROW + row] };
    match state {
        "no-such-key" => {
            v.addr.set_text("HKEY_CURRENT_USER\\Software\\WinRust\\Bra");
            v.addr_bad = true;
            v.clicks = vec![ID_ADDR];
        }
        "edit-string" | "edit-hex" | "edit-multi" | "edit-binary" => v.dlg = Some(Dlg::edit(key, value(&v, val.unwrap_or("")))),
        "edit-decimal" | "edit-error" => {
            let mut d = Dlg::edit(key, value(&v, "Opacity"));
            if let Dlg::Edit { ed: Editor::Number { tf, hex, .. }, .. } = &mut d {
                if state == "edit-decimal" {
                    tf.set_text("85");
                    *hex = false;
                } else {
                    tf.set_text("1FFFFFFFF");
                }
            }
            v.dlg = Some(d);
        }
        "delete-key" => v.dlg = Some(Dlg::DelKey),
        "delete-value" => v.dlg = Some(Dlg::DelVal("Opacity".into())),
        "protected" => v.dlg = Some(Dlg::Protected),
        "rename-key" => v.dlg = Some(Dlg::name(Target::Key, false, "Bar", None)),
        "name-taken" => {
            let mut d = Dlg::name(Target::Key, false, "Bar", None);
            if let Some(tf) = d.field_mut(dialog::ID_FIELD) {
                tf.set_text("Island");
            }
            v.dlg = Some(d);
            v.check_name();
        }
        "find-options" | "find-found" | "find-nothing" => {
            v.find = Some(find(match state {
                "find-nothing" => "obsidian-glass",
                "find-found" => "winrust",
                _ => "",
            }));
            if state == "find-options" {
                v.clicks = vec![ID_FIND_FIELD];
            } else {
                v.clicks = vec![ID_FIND_GO];
            }
        }
        "find-searching" => {
            let s = Arc::new(Search::default());
            s.permille.store(380, Relaxed);
            *s.at.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = "HKEY_CURRENT_USER\\Software\\Microsoft".into();
            let mut f = find("winrust");
            (f.run, f.waiting) = (Some(s), true);
            v.find = Some(f);
        }
        "find-no-more" => {
            let s = Arc::new(Search::default());
            s.done.store(true, Relaxed);
            s.hits().extend([Hit { key: BAR.into(), value: None }, Hit { key: BAR.into(), value: Some("InstallDir".into()) }]);
            let mut f = find("winrust");
            f.msg = Msg::NoMore;
            v.find = Some(f);
        }
        "menu-file" => v.clicks = vec![ID_MENU],
        "menu-edit" => v.clicks.push(ID_MENU + 1),
        "menu-fav" => v.clicks = vec![ID_MENU + 2],
        "menu-new" => v.clicks.push(ID_NEW),
        "menu-key" | "menu-value" => v.demo_menu = true,
        "import" => {
            let sum = Summary { keys: 3, values: 11, removes: 0, under: "HKEY_CURRENT_USER\\Software\\WinRust".into() };
            v.dlg = Some(Dlg::Import { sum, file: PathBuf::from("D:\\Downloads\\winrust-settings.reg"), ops: Vec::new() });
        }
        "elevation" => v.dlg = Some(Dlg::Elevation),
        "permissions" => v.dlg = Some(Dlg::Perms(v.reg.access(&v.key))),
        "backups" => v.dlg = Some(Dlg::Backups),
        _ => {}
    }
    if let Some(Dlg::Edit { ed: Editor::Bytes(h), .. }) = &mut v.dlg {
        h.cur = 5;
        v.clicks = vec![dialog::ID_CELL + 5];
    } else if matches!(v.dlg, Some(Dlg::Edit { .. } | Dlg::Name { .. })) {
        v.clicks = vec![dialog::ID_FIELD];
    } else if v.dlg.is_some() {
        v.clicks.clear();
    }
    Box::new(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelling_picker_or_admin_preflight_preserves_registry_and_selection() {
        let r = registry();
        let mut v = View::new(Env { reg: Arc::new(r), backups: std::env::temp_dir().join("rs-regedit-cancel-never-written"), settings: None, admin: false });
        v.go(BAR, Some("Opacity".into()));
        let mut cx = Cx::default();
        let before = v.reg.values(BAR).unwrap();
        v.open_import(&mut cx);
        assert!(v.picker.is_some());
        v.picker_choice(PickChoice::Cancel, &mut cx);
        assert!(v.picker.is_none() && v.dlg.is_none());
        assert_eq!(v.key, BAR);
        v.export(&mut cx);
        v.picker_choice(PickChoice::Cancel, &mut cx);
        assert!(v.picker.is_none() && v.dlg.is_none());
        cx.reqs.clear();
        v.elevate(&mut cx);
        assert!(matches!(v.dlg, Some(Dlg::Elevation)));
        // Cx::focus queues a host request; a headless test has no window
        // host to update Cx::focus. Verify the actual requested focus.
        assert!(cx.reqs.iter().any(|r| matches!(r, winrust_ui::frame::Req::Focus(id) if *id == dialog::ID_CANCEL)));
        assert!(!v.key(0x0d, Mods::default(), &mut cx));
        assert!(matches!(v.dlg, Some(Dlg::Elevation)));
        cx.focus = Some(dialog::ID_CANCEL);
        assert!(v.key(0x1b, Mods::default(), &mut cx));
        assert!(v.dlg.is_none());
        assert!(!v.admin);
        assert_eq!(v.reg.values(BAR).unwrap(), before);
    }
}
