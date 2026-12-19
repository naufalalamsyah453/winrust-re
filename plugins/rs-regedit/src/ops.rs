//! What may be done to the registry, and in which order: the safety rules live here, as plain functions over a `dyn Registry`, so the
//! window, `/s` and the tests all go through the same steps.
//!
//! * The roots and their first level (HKEY_LOCAL_MACHINE\SOFTWARE, HKEY_CURRENT_USER\Software..) are never deleted or renamed.
//! * Before a delete or a rename the key is written to a .reg file in `%LOCALAPPDATA%\WinRust\regedit-backups` and read back; when either
//!   fails, or what is read is not what was meant, nothing is changed.
//! * A rename is a copy, a check that the copy holds the same as the original, and only then the delete of the original. Windows'
//!   RegRenameKey is not used: its documentation does not say that it is atomic or what happens to a key that is half renamed.
//! * Creating never overwrites a name that is there.
//! * An import is checked whole before it starts (a protected key it would remove refuses all of it), what it changes is backed up
//!   first, and it writes through the same trait.
use std::io;
use std::path::{Path, PathBuf};

use crate::model::{Value, depth, leaf, name_ok, parent};
use crate::reg::{Registry, sections};
use crate::regfile::{self, Op, Section, Summary};

/// Why an action did nothing (or stopped).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// A root or a key of the first level.
    Protected,
    /// The name is taken.
    Exists,
    BadName,
    /// The default value has no name to change.
    DefaultName,
    Missing,
    /// No rights to write there.
    Denied,
    /// The backup could not be written or read back.
    Backup(String),
    /// The copy of a rename does not hold what the original does; the original is left alone.
    Check,
    Failed(String),
}

fn io_err(e: io::Error) -> Refused {
    match e.kind() {
        io::ErrorKind::PermissionDenied => Refused::Denied,
        io::ErrorKind::NotFound => Refused::Missing,
        _ => Refused::Failed(e.to_string()),
    }
}

/// A root or a key right under one.
pub fn protected(path: &str) -> bool {
    depth(path) <= 1
}

/// The backups: one .reg file per delete, rename or import, the newest [`KEEP`] kept.
pub struct Backups {
    pub dir: PathBuf,
    /// Tests only: the file is spoilt between writing and reading it back.
    #[cfg(test)]
    pub spoil: bool,
}

pub const KEEP: usize = 20;

/// The local time as the backups' names have it: 2026-12-15-1624.
pub fn stamp() -> String {
    // SAFETY: fills a plain structure.
    let t = unsafe {
        let mut t = std::mem::zeroed();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t);
        t
    };
    format!("{:04}-{:02}-{:02}-{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute)
}

/// One backup as the backups page lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bak {
    pub file: PathBuf,
    /// The first key in it.
    pub key: String,
    /// "2026-12-15 16:24", from its name.
    pub when: String,
    pub size: u64,
}

impl Backups {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            #[cfg(test)]
            spoil: false,
        }
    }

    /// Writes `s` to a new file named after `label`, reads it back and compares. The file, or why there is none.
    pub fn keep(&self, label: &str, s: &[Section]) -> Result<PathBuf, Refused> {
        let fail = |e: io::Error| Refused::Backup(e.to_string());
        std::fs::create_dir_all(&self.dir).map_err(fail)?;
        let base: String = label.chars().map(|c| if c.is_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' }).take(60).collect();
        let base = format!("{}-{}", if base.is_empty() { "key".into() } else { base }, stamp());
        let file = (1..).map(|i| self.dir.join(if i == 1 { format!("{base}.reg") } else { format!("{base}-{i}.reg") })).find(|p| !p.exists()).expect("a free name");
        let bytes = regfile::export(s);
        std::fs::write(&file, &bytes).map_err(fail)?;
        #[cfg(test)]
        if self.spoil {
            let _ = std::fs::write(&file, &bytes[..bytes.len() / 2]);
        }
        let back = std::fs::read(&file).map_err(fail)?;
        if regfile::parse(&regfile::decode(&back)).ok() != Some(regfile::sections_ops(s)) {
            let _ = std::fs::remove_file(&file);
            return Err(Refused::Backup("the copy read back is not what was written".into()));
        }
        self.prune(&file);
        Ok(file)
    }

    /// The newest first.
    pub fn list(&self) -> Vec<Bak> {
        let Ok(rd) = std::fs::read_dir(&self.dir) else { return Vec::new() };
        let mut all: Vec<(std::time::SystemTime, Bak)> = rd
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("reg")))
            .filter_map(|e| {
                let m = e.metadata().ok()?;
                let file = e.path();
                Some((m.modified().ok()?, Bak { key: first_key(&file).unwrap_or_default(), when: when_of(&file), size: m.len(), file }))
            })
            .collect();
        all.sort_by_key(|a| std::cmp::Reverse(a.0));
        all.into_iter().map(|x| x.1).collect()
    }

    /// Only the newest [`KEEP`] stay; `fresh` is never taken.
    fn prune(&self, fresh: &Path) {
        for b in self.list().into_iter().skip(KEEP) {
            if b.file != fresh {
                let _ = std::fs::remove_file(&b.file);
            }
        }
    }
}

fn first_key(file: &Path) -> Option<String> {
    let t = regfile::decode(&std::fs::read(file).ok()?);
    t.lines().find_map(|l| l.trim().strip_prefix('[')?.strip_suffix(']').map(|k| k.trim_start_matches('-').to_string()))
}

/// The time in a backup's name: `<name>-2026-12-15-1624[-2].reg`.
fn when_of(file: &Path) -> String {
    let s = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let parts: Vec<&str> = s.rsplit('-').collect();
    // from the end: [n,] hhmm, dd, mm, yyyy
    let at = usize::from(parts.first().is_some_and(|p| p.len() < 4));
    match parts.get(at..at + 4) {
        Some([hm, d, m, y]) if hm.len() == 4 && y.len() == 4 => format!("{y}-{m}-{d} {}:{}", &hm[..2], &hm[2..]),
        _ => String::new(),
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// the actions

/// Removes `path` and all under it, after the backup. The backup's file.
pub fn delete_key(r: &dyn Registry, b: &Backups, path: &str) -> Result<PathBuf, Refused> {
    if protected(path) {
        return Err(Refused::Protected);
    }
    if !r.exists(path) {
        return Err(Refused::Missing);
    }
    let s = sections(r, path, true).map_err(io_err)?;
    let file = b.keep(leaf(path), &s)?;
    r.delete_tree(path).map_err(io_err)?;
    Ok(file)
}

/// Removes a value (the default one too: the key then has none), after a backup of its key.
pub fn delete_value(r: &dyn Registry, b: &Backups, key: &str, name: &str) -> Result<PathBuf, Refused> {
    let vals = r.values(key).map_err(io_err)?;
    if !vals.iter().any(|v| v.name.eq_ignore_ascii_case(name)) {
        return Err(Refused::Missing);
    }
    let file = b.keep(leaf(key), &[(key.to_string(), vals)])?;
    r.delete_value(key, name).map_err(io_err)?;
    Ok(file)
}

/// The values of two copies compared by name, whatever order the registry lists them in.
fn same_values(a: &[Value], b: &[Value]) -> bool {
    let key = |v: &[Value]| {
        let mut v = v.to_vec();
        v.sort_by_key(|x| x.name.to_lowercase());
        v
    };
    key(a) == key(b)
}

/// Gives `path` the name `to_name`: backup, copy, check, delete. The new path and the backup.
pub fn rename_key(r: &dyn Registry, b: &Backups, path: &str, to_name: &str) -> Result<(String, PathBuf), Refused> {
    if protected(path) {
        return Err(Refused::Protected);
    }
    if !name_ok(to_name) {
        return Err(Refused::BadName);
    }
    let to = format!("{}\\{}", parent(path), to_name.trim());
    if r.exists(&to) {
        return Err(Refused::Exists); // a change of case only is refused too: the copy would be the original
    }
    let src = sections(r, path, true).map_err(io_err)?;
    let file = b.keep(leaf(path), &src)?;
    let moved = |p: &str| format!("{to}{}", &p[path.len()..]);
    for (p, vals) in &src {
        let q = moved(p);
        let new = r.create_key(&q).map_err(io_err)?;
        if !new && q == to {
            return Err(Refused::Exists); // it appeared in the meantime: nothing of ours is in it
        }
        for v in vals {
            r.set_value(&q, v).map_err(io_err)?;
        }
    }
    let copy = sections(r, &to, true).map_err(io_err)?;
    let same = copy.len() == src.len() && copy.iter().zip(&src).all(|((cp, cv), (sp, sv))| cp[to.len()..].eq_ignore_ascii_case(&sp[path.len()..]) && same_values(cv, sv));
    if !same {
        let _ = r.delete_tree(&to); // our own copy, made a moment ago
        return Err(Refused::Check);
    }
    r.delete_tree(path).map_err(io_err)?;
    Ok((to, file))
}

/// Gives a value another name: backup of the key, the value under the new name, a check, the old one removed.
pub fn rename_value(r: &dyn Registry, b: &Backups, key: &str, from: &str, to: &str) -> Result<PathBuf, Refused> {
    if from.is_empty() {
        return Err(Refused::DefaultName);
    }
    if !name_ok(to) {
        return Err(Refused::BadName);
    }
    let vals = r.values(key).map_err(io_err)?;
    let v = vals.iter().find(|v| v.name == from).ok_or(Refused::Missing)?.clone();
    if vals.iter().any(|v| v.name.eq_ignore_ascii_case(to)) {
        return Err(Refused::Exists);
    }
    let file = b.keep(leaf(key), &[(key.to_string(), vals)])?;
    let new = Value { name: to.to_string(), ..v };
    r.set_value(key, &new).map_err(io_err)?;
    if !r.values(key).map_err(io_err)?.contains(&new) {
        let _ = r.delete_value(key, to);
        return Err(Refused::Check);
    }
    r.delete_value(key, from).map_err(io_err)?;
    Ok(file)
}

/// A new key under `parent`; its path.
pub fn create_key(r: &dyn Registry, parent: &str, name: &str) -> Result<String, Refused> {
    if !name_ok(name) {
        return Err(Refused::BadName);
    }
    let p = format!("{parent}\\{}", name.trim());
    if r.exists(&p) || !r.create_key(&p).map_err(io_err)? {
        return Err(Refused::Exists);
    }
    Ok(p)
}

/// A new value; one of that name already there is left as it is.
pub fn create_value(r: &dyn Registry, key: &str, v: &Value) -> Result<(), Refused> {
    if !name_ok(&v.name) {
        return Err(Refused::BadName);
    }
    if r.values(key).map_err(io_err)?.iter().any(|x| x.name.eq_ignore_ascii_case(&v.name)) {
        return Err(Refused::Exists);
    }
    r.set_value(key, v).map_err(io_err)
}

/// The value an editor changed (it is there: the editor was opened on it).
pub fn save_value(r: &dyn Registry, key: &str, v: &Value) -> Result<(), Refused> {
    r.set_value(key, v).map_err(io_err)
}

/// "New Key #1": the first of `base #n` not in `taken`.
pub fn unique(base: &str, taken: &[String]) -> String {
    (1..).map(|i| format!("{base} #{i}")).find(|n| !taken.iter().any(|t| t.eq_ignore_ascii_case(n))).expect("a free name")
}

/// Does what `ops` say, after checking all of them and backing up what they change. What was done, and the backup (None when the file
/// changes nothing that was there).
pub fn import(r: &dyn Registry, b: &Backups, ops: &[Op], label: &str) -> Result<(Summary, Option<PathBuf>), Refused> {
    if ops.iter().any(|o| matches!(o, Op::DeleteKey(p) if protected(p))) {
        return Err(Refused::Protected);
    }
    // what is there now of what the file touches: the keys it removes whole, the values of the others
    let mut seen: Vec<String> = Vec::new();
    let mut keep: Vec<Section> = Vec::new();
    for op in ops {
        let (p, deep) = match op {
            Op::DeleteKey(p) => (p, true),
            Op::Key(p) | Op::Set(p, _) | Op::DeleteValue(p, _) => (p, false),
        };
        if seen.contains(&p.to_lowercase()) || !r.exists(p) {
            continue;
        }
        seen.push(p.to_lowercase());
        keep.extend(sections(r, p, deep).map_err(io_err)?);
    }
    let file = if keep.is_empty() { None } else { Some(b.keep(label, &keep)?) };
    for op in ops {
        match op {
            Op::Key(p) => {
                r.create_key(p).map_err(io_err)?;
            }
            Op::Set(p, v) => {
                r.create_key(p).map_err(io_err)?;
                r.set_value(p, v).map_err(io_err)?;
            }
            Op::DeleteValue(p, n) => {
                if r.values(p).is_ok_and(|vs| vs.iter().any(|v| v.name.eq_ignore_ascii_case(n))) {
                    r.delete_value(p, n).map_err(io_err)?;
                }
            }
            Op::DeleteKey(p) => {
                if r.exists(p) {
                    r.delete_tree(p).map_err(io_err)?;
                }
            }
        }
    }
    Ok((regfile::summary(ops), file))
}

/// Reads a .reg file into its steps; the text of why not.
pub fn read_file(file: &Path) -> Result<Vec<Op>, String> {
    let b = std::fs::read(file).map_err(|e| e.to_string())?;
    regfile::parse(&regfile::decode(&b)).map_err(|e| format!("line {}: {}", e.line, e.why))
}

/// Writes `path` and all under it to `file`.
pub fn export(r: &dyn Registry, path: &str, file: &Path) -> Result<(), String> {
    let s = sections(r, path, true).map_err(|e| e.to_string())?;
    std::fs::write(file, regfile::export(&s)).map_err(|e| e.to_string())
}

/// Interactive export goes through the confirmed, guarded Save As target.
pub fn export_guarded(r: &dyn Registry, path: &str, file: &Path, target: winrust_common::guarded_save::SaveTarget) -> Result<(), String> {
    let s = sections(r, path, true).map_err(|e| e.to_string())?;
    target.write(file, &regfile::export(&s)).map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{REG_BINARY, REG_MULTI_SZ, multi_bytes};
    use crate::reg::Fake;

    const BAR: &str = "HKEY_CURRENT_USER\\Software\\WinRust\\Bar";

    struct T {
        f: Fake,
        b: Backups,
    }

    impl Drop for T {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.b.dir);
        }
    }

    fn setup(tag: &str) -> T {
        let f = Fake::new();
        f.put(BAR, vec![Value::dword("Opacity", 85), Value::new("Layout", REG_BINARY, vec![1, 0, 0x2c]), Value::new("Pinned", REG_MULTI_SZ, multi_bytes(&["a".into(), "".into()]))]);
        f.put(&format!("{BAR}\\Widgets"), vec![Value::sz("", "clock")]);
        f.put("HKEY_CURRENT_USER\\Software\\WinRust\\Island", vec![]);
        f.put("HKEY_LOCAL_MACHINE\\SOFTWARE\\WinRust", vec![Value::dword("Bar", 1)]);
        let dir = std::env::temp_dir().join(format!("rs-regedit-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        T { f, b: Backups::new(dir) }
    }

    #[test]
    fn guarded_export_refuses_late_and_changed_targets() {
        use winrust_common::guarded_save::SaveTarget;
        let t = setup("export-guarded");
        std::fs::create_dir_all(&t.b.dir).unwrap();
        let path = t.b.dir.join("export.reg");
        let target = SaveTarget::capture(&path).unwrap();
        std::fs::write(&path, b"late").unwrap();
        assert!(export_guarded(&t.f, BAR, &path, target).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"late");
        let target = SaveTarget::capture(&path).unwrap();
        std::fs::write(&path, b"changed").unwrap();
        assert!(export_guarded(&t.f, BAR, &path, target).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"changed");
        let target = SaveTarget::capture(&path).unwrap();
        export_guarded(&t.f, BAR, &path, target).unwrap();
        assert_eq!(regfile::parse(&regfile::decode(&std::fs::read(&path).unwrap())).unwrap(),
                   regfile::sections_ops(&sections(&t.f, BAR, true).unwrap()));
        let new = t.b.dir.join("new.reg");
        export_guarded(&t.f, BAR, &new, SaveTarget::capture(&new).unwrap()).unwrap();
        assert_eq!(std::fs::read(&new).unwrap(), std::fs::read(&path).unwrap());
    }

    #[test]
    fn roots_and_their_first_level_are_never_deleted_or_renamed() {
        let t = setup("prot");
        for p in ["HKEY_CURRENT_USER", "HKEY_LOCAL_MACHINE\\SOFTWARE", "HKEY_LOCAL_MACHINE\\SYSTEM", "HKEY_CURRENT_USER\\Software", "HKEY_CLASSES_ROOT\\.txt"] {
            assert!(protected(p), "{p}");
            assert_eq!(delete_key(&t.f, &t.b, p), Err(Refused::Protected));
            assert_eq!(rename_key(&t.f, &t.b, p, "x").unwrap_err(), Refused::Protected);
        }
        assert!(!protected("HKEY_CURRENT_USER\\Software\\WinRust"));
        let ops = [Op::Key("HKEY_CURRENT_USER\\Software\\New".into()), Op::DeleteKey("HKEY_CURRENT_USER\\Software".into())];
        assert_eq!(import(&t.f, &t.b, &ops, "x").unwrap_err(), Refused::Protected);
        assert!(t.f.log().is_empty(), "nothing of a refused import is written: {:?}", t.f.log());
        assert!(!t.b.dir.exists(), "and no backup is made");
    }

    #[test]
    fn a_delete_comes_after_its_backup_and_the_backup_restores_it() {
        let t = setup("del");
        let file = delete_key(&t.f, &t.b, BAR).unwrap();
        assert_eq!(t.f.log(), vec![format!("delete_tree {BAR}")]);
        assert!(!t.f.exists(BAR));
        let text = regfile::decode(&std::fs::read(&file).unwrap());
        assert!(text.starts_with("Windows Registry Editor Version 5.00\r\n\r\n[HKEY_CURRENT_USER\\Software\\WinRust\\Bar]\r\n"));
        assert!(file.file_name().unwrap().to_string_lossy().starts_with("Bar-"));
        // the backups page lists it, and its restore is an import of it
        let list = t.b.list();
        assert_eq!((list.len(), list[0].key.as_str()), (1, BAR));
        import(&t.f, &t.b, &read_file(&file).unwrap(), "restore").unwrap();
        assert_eq!(t.f.values(&format!("{BAR}\\Widgets")).unwrap(), vec![Value::sz("", "clock")]);
        assert_eq!(t.f.values(BAR).unwrap()[1], Value::new("Layout", REG_BINARY, vec![1, 0, 0x2c]));
    }

    #[test]
    fn no_backup_no_delete() {
        // the backup's folder cannot be made: a file stands in its place
        let mut t = setup("nobak");
        std::fs::write(&t.b.dir, b"x").unwrap();
        assert!(matches!(delete_key(&t.f, &t.b, BAR), Err(Refused::Backup(_))));
        assert!(matches!(delete_value(&t.f, &t.b, BAR, "Opacity"), Err(Refused::Backup(_))));
        assert!(matches!(rename_key(&t.f, &t.b, BAR, "Dock"), Err(Refused::Backup(_))));
        assert!(matches!(rename_value(&t.f, &t.b, BAR, "Opacity", "Alpha"), Err(Refused::Backup(_))));
        assert!(t.f.log().is_empty(), "{:?}", t.f.log());
        let _ = std::fs::remove_file(&t.b.dir);
        // written but not read back as it was
        t.b.spoil = true;
        assert!(matches!(delete_key(&t.f, &t.b, BAR), Err(Refused::Backup(_))));
        assert!(t.f.log().is_empty() && t.f.exists(BAR));
        assert!(t.b.list().is_empty(), "a spoilt copy is not left for a restore");
    }

    #[test]
    fn a_rename_copies_checks_and_only_then_deletes() {
        let t = setup("ren");
        let (to, _) = rename_key(&t.f, &t.b, BAR, "Dock").unwrap();
        assert_eq!(to, "HKEY_CURRENT_USER\\Software\\WinRust\\Dock");
        let log = t.f.log();
        assert_eq!(log.last().unwrap(), &format!("delete_tree {BAR}"));
        assert!(log[..log.len() - 1].iter().all(|l| !l.starts_with("delete")), "{log:?}");
        assert_eq!(t.f.values(&format!("{to}\\Widgets")).unwrap(), vec![Value::sz("", "clock")]);
        assert_eq!(t.f.values(&to).unwrap().len(), 3);
        assert_eq!(t.b.list().len(), 1);
    }

    #[test]
    fn a_copy_that_differs_leaves_the_original() {
        let t = setup("garble");
        t.f.garble();
        assert_eq!(rename_key(&t.f, &t.b, BAR, "Dock").unwrap_err(), Refused::Check);
        assert!(t.f.exists(BAR) && !t.f.exists("HKEY_CURRENT_USER\\Software\\WinRust\\Dock"));
        assert!(!t.f.log().contains(&format!("delete_tree {BAR}")));
        assert_eq!(rename_value(&t.f, &t.b, BAR, "Opacity", "Alpha").unwrap_err(), Refused::Check);
        assert!(t.f.values(BAR).unwrap().iter().any(|v| v.name == "Opacity"));
    }

    #[test]
    fn a_failed_copy_deletes_nothing() {
        let t = setup("copyfail");
        t.f.fail("set_value");
        assert!(rename_key(&t.f, &t.b, BAR, "Dock").is_err());
        assert!(t.f.exists(BAR) && !t.f.log().iter().any(|l| l.starts_with("delete")));
    }

    #[test]
    fn names_that_are_taken_are_never_overwritten() {
        let t = setup("taken");
        assert_eq!(rename_key(&t.f, &t.b, BAR, "island").unwrap_err(), Refused::Exists);
        assert_eq!(rename_key(&t.f, &t.b, BAR, "bar").unwrap_err(), Refused::Exists);
        assert_eq!(rename_key(&t.f, &t.b, BAR, "a\\b").unwrap_err(), Refused::BadName);
        assert_eq!(create_key(&t.f, "HKEY_CURRENT_USER\\Software\\WinRust", "ISLAND"), Err(Refused::Exists));
        assert_eq!(create_value(&t.f, BAR, &Value::dword("opacity", 0)), Err(Refused::Exists));
        assert_eq!(rename_value(&t.f, &t.b, BAR, "Opacity", "LAYOUT"), Err(Refused::Exists));
        assert_eq!(rename_value(&t.f, &t.b, BAR, "", "x"), Err(Refused::DefaultName));
        assert!(t.f.log().is_empty(), "{:?}", t.f.log());
        assert_eq!(t.f.values(BAR).unwrap()[0], Value::dword("Opacity", 85));
        assert_eq!(create_key(&t.f, "HKEY_CURRENT_USER\\Software\\WinRust", "New Key #1").unwrap(), "HKEY_CURRENT_USER\\Software\\WinRust\\New Key #1");
        create_value(&t.f, BAR, &Value::dword("New Value #1", 0)).unwrap();
        assert_eq!(unique("New Key", &["new key #1".into(), "New Key #3".into()]), "New Key #2");
    }

    #[test]
    fn a_value_rename_and_delete_keep_their_order() {
        let t = setup("val");
        rename_value(&t.f, &t.b, BAR, "Opacity", "Alpha").unwrap();
        assert_eq!(t.f.log(), vec![format!("set_value {BAR}|Alpha"), format!("delete_value {BAR}|Opacity")]);
        assert!(t.f.values(BAR).unwrap().contains(&Value::dword("Alpha", 85)));
        delete_value(&t.f, &t.b, BAR, "Alpha").unwrap();
        assert_eq!(delete_value(&t.f, &t.b, BAR, "Alpha"), Err(Refused::Missing));
        assert_eq!(t.b.list().len(), 2);
    }

    #[test]
    fn without_rights_hklm_is_refused_but_backed_up_nothing_changes() {
        let t = setup("rights");
        assert!(!t.f.writable("HKEY_LOCAL_MACHINE\\SOFTWARE\\WinRust") && t.f.writable(BAR));
        assert_eq!(create_value(&t.f, "HKEY_LOCAL_MACHINE\\SOFTWARE\\WinRust", &Value::dword("x", 1)), Err(Refused::Denied));
        assert_eq!(delete_key(&t.f, &t.b, "HKEY_LOCAL_MACHINE\\SOFTWARE\\WinRust"), Err(Refused::Denied));
        assert!(t.f.exists("HKEY_LOCAL_MACHINE\\SOFTWARE\\WinRust"));
    }

    #[test]
    fn an_import_backs_up_what_it_changes_then_writes_in_order() {
        let t = setup("imp");
        let text = "Windows Registry Editor Version 5.00\r\n\r\n[HKEY_CURRENT_USER\\Software\\WinRust\\Bar]\r\n\"Opacity\"=dword:00000037\r\n\"Layout\"=-\r\n\r\n[HKEY_CURRENT_USER\\Software\\WinRust\\New]\r\n\"x\"=\"y\"\r\n\r\n[-HKEY_CURRENT_USER\\Software\\WinRust\\Island]\r\n";
        let ops = regfile::parse(text).unwrap();
        let (s, file) = import(&t.f, &t.b, &ops, "bar-settings").unwrap();
        assert_eq!((s.keys, s.values, s.removes), (2, 2, 2));
        assert_eq!(
            t.f.log(),
            vec![
                format!("create_key {BAR}"),
                format!("create_key {BAR}"),
                format!("set_value {BAR}|Opacity"),
                format!("delete_value {BAR}|Layout"),
                "create_key HKEY_CURRENT_USER\\Software\\WinRust\\New".into(),
                "create_key HKEY_CURRENT_USER\\Software\\WinRust\\New".into(),
                "set_value HKEY_CURRENT_USER\\Software\\WinRust\\New|x".into(),
                "delete_tree HKEY_CURRENT_USER\\Software\\WinRust\\Island".into(),
            ]
        );
        // the backup holds the old Bar (values only) and the Island removed; the new key was not there, so it is not in it
        let back = read_file(&file.unwrap()).unwrap();
        assert!(back.contains(&Op::Set(BAR.into(), Value::dword("Opacity", 85))));
        assert!(back.contains(&Op::Key("HKEY_CURRENT_USER\\Software\\WinRust\\Island".into())));
        assert!(!back.iter().any(|o| matches!(o, Op::Key(p) if p.ends_with("Widgets") || p.ends_with("New"))));
    }

    #[test]
    fn exact_bytes_survive_backup_and_restore() {
        let t = setup("bytes");
        let odd = vec![
            Value::new("odd", REG_BINARY, vec![1, 0, 3]),
            Value::new("nul", 1, b"a\0\0\0b\0\0\0".to_vec()),
            Value::new("half", 1, b"a\0b".to_vec()),
            Value::new("none", 0, vec![7, 0, 0]),
            Value::new("weird", 0x1234, vec![0xFF]),
            Value::new("m", REG_MULTI_SZ, vec![0x61, 0, 0]),
        ];
        let k = "HKEY_CURRENT_USER\\Software\\WinRust\\Odd";
        t.f.put(k, odd.clone());
        let file = delete_key(&t.f, &t.b, k).unwrap();
        import(&t.f, &t.b, &read_file(&file).unwrap(), "restore").unwrap();
        assert_eq!(t.f.values(k).unwrap(), odd);
    }

    #[test]
    fn only_the_newest_backups_are_kept_and_their_time_is_read() {
        let t = setup("prune");
        std::fs::create_dir_all(&t.b.dir).unwrap();
        for i in 0..KEEP + 3 {
            let p = t.b.dir.join(format!("Old{i}-2026-01-01-0000.reg"));
            std::fs::write(&p, "x").unwrap();
            let past = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000 + i as u64 * 60);
            std::fs::File::options().write(true).open(&p).unwrap().set_modified(past).unwrap();
        }
        t.b.keep("Bar", &[(BAR.into(), vec![])]).unwrap();
        let l = t.b.list();
        assert_eq!(l.len(), KEEP);
        assert_eq!(l[0].key, BAR);
        assert_eq!(when_of(Path::new("Bar-2026-12-15-1624.reg")), "2026-12-15 16:24");
        assert_eq!(when_of(Path::new("My-Key-2026-12-15-1624-3.reg")), "2026-12-15 16:24");
        assert_eq!(when_of(Path::new("odd.reg")), "");
    }
}
