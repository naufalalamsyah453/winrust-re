//! Files on the disk: reading one within the limit, what tells that it changed, and writing one so that a failure at any point leaves the
//! old text whole.
//!
//! A save writes a temporary file beside the target, flushes it, and has Windows put it in the target's place (`ReplaceFileW`), which keeps
//! the target's attributes, permissions, creation time and alternate streams. Where that cannot be done (no right to make files in the
//! folder, a file with several names, a file system without it) the target is written over in place, with its old bytes at hand to put
//! back.
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::os::windows::fs::MetadataExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};

use windows_sys::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle, ReplaceFileW};
use winrust_common::wide_os;

/// Files up to this size are opened.
pub const LIMIT: u64 = 50 << 20;

/// What a file looked like when it was read or written; another one means another program changed it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub size: u64,
    /// The last write, in Windows' units of 100 ns.
    pub time: u64,
}

impl Stamp {
    pub fn of(p: &Path) -> Option<Stamp> {
        std::fs::metadata(p).ok().filter(|m| m.is_file()).map(|m| Stamp { size: m.file_size(), time: m.last_write_time() })
    }
}

#[derive(Debug)]
pub enum OpenError {
    /// Its size in bytes.
    TooLarge(u64),
    NotText,
    Missing,
    Io(io::Error),
}

/// The bytes of a file and its stamp.
pub fn read(p: &Path) -> Result<(Vec<u8>, Stamp), OpenError> {
    let io = |e: io::Error| if matches!(e.kind(), io::ErrorKind::NotFound) { OpenError::Missing } else { OpenError::Io(e) };
    let stamp = match std::fs::metadata(p).map_err(io)? {
        m if m.is_dir() => return Err(OpenError::NotText),
        m => Stamp { size: m.file_size(), time: m.last_write_time() },
    };
    if stamp.size > LIMIT {
        return Err(OpenError::TooLarge(stamp.size));
    }
    let mut v = Vec::with_capacity(stamp.size as usize + 1);
    // one that grows while it is read is cut off a byte past the limit
    File::open(p).map_err(io)?.take(LIMIT + 1).read_to_end(&mut v).map_err(io)?;
    if v.len() as u64 > LIMIT {
        return Err(OpenError::TooLarge(v.len() as u64));
    }
    Ok((v, stamp))
}

/// The explicit state seen by the native Save As picker. A new file must
/// not clobber a later arrival; an existing file must keep its identity and
/// write stamp through confirmation and any encoding question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveTarget { New(ParentStamp), Existing(TargetStamp) }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParentStamp { volume:u32, index:u64, created:u64 }
fn parent_stamp(path:&Path)->io::Result<ParentStamp>{
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS,FILE_FLAG_OPEN_REPARSE_POINT,FILE_READ_ATTRIBUTES};
    let file=OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES).custom_flags(FILE_FLAG_BACKUP_SEMANTICS|FILE_FLAG_OPEN_REPARSE_POINT).open(path)?;
    let mut i:BY_HANDLE_FILE_INFORMATION=unsafe{std::mem::zeroed()};
    if unsafe{GetFileInformationByHandle(file.as_raw_handle().cast(),&mut i)}==0{return Err(io::Error::last_os_error())}
    let index=(u64::from(i.nFileIndexHigh)<<32)|u64::from(i.nFileIndexLow);
    if index==0||i.dwFileAttributes&16==0||i.dwFileAttributes&0x400!=0{return Err(io::Error::other("Choose an ordinary destination folder."))}
    Ok(ParentStamp{volume:i.dwVolumeSerialNumber,index,created:(u64::from(i.ftCreationTime.dwHighDateTime)<<32)|u64::from(i.ftCreationTime.dwLowDateTime)})
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TargetStamp { volume: u32, index: u64, size: u64, write: u64, created: u64 }

fn target_stamp(file: &File) -> io::Result<TargetStamp> {
    let mut i: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    if unsafe { GetFileInformationByHandle(file.as_raw_handle().cast(), &mut i) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let index = (u64::from(i.nFileIndexHigh)<<32)|u64::from(i.nFileIndexLow);
    // Do not write through a reparse point, special object or sparse
    // provider reporting no stable identity. Large targets use the system
    // fallback rather than a potentially unbounded rollback buffer.
    let size=(u64::from(i.nFileSizeHigh)<<32)|u64::from(i.nFileSizeLow);
    if index==0 || i.nNumberOfLinks!=1 || i.dwFileAttributes&(16|0x400|0x1000)!=0 || size>LIMIT {
        return Err(io::Error::other("Target is not a supported ordinary file (maximum 50 MiB)."));
    }
    Ok(TargetStamp { volume:i.dwVolumeSerialNumber,index,size,
        write:(u64::from(i.ftLastWriteTime.dwHighDateTime)<<32)|u64::from(i.ftLastWriteTime.dwLowDateTime),
        created:(u64::from(i.ftCreationTime.dwHighDateTime)<<32)|u64::from(i.ftCreationTime.dwLowDateTime) })
}
impl SaveTarget {
    pub fn capture(path:&Path)->io::Result<Self>{
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT,FILE_READ_ATTRIBUTES};
        match std::fs::symlink_metadata(path) {
            Err(e) if e.kind()==io::ErrorKind::NotFound => Ok(Self::New(parent_stamp(path.parent().ok_or_else(||io::Error::other("No parent folder"))?)?)),
            Err(e)=>Err(e),
            Ok(m) if m.is_file() && m.file_attributes()&(0x400|0x1000)==0 => {
                let file=OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES)
                    .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(path)?;
                Ok(Self::Existing(target_stamp(&file)?))
            }
            Ok(_)=>Err(io::Error::other("Select an ordinary file, not a folder or link.")),
        }
    }
    pub fn write(self,path:&Path,data:&[u8])->io::Result<Stamp>{
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT,FILE_SHARE_READ,MoveFileExW};
        match self {
            Self::New(expected) => {
                // A flushed temporary sibling is installed with no replacement
                // or cross-volume fallback. A late arrival survives intact.
                let parent=path.parent().ok_or_else(||io::Error::other("No parent folder"))?;
                let leaf=path.file_name().ok_or_else(||io::Error::other("No filename"))?;
                if parent_stamp(parent)?!=expected{return Err(io::Error::other("Destination folder changed after selection."))}
                let canonical=std::fs::canonicalize(parent)?;
                if parent_stamp(&canonical)?!=expected{return Err(io::Error::other("Destination folder changed after selection."))}
                let target=canonical.join(leaf);
                let tmp=temporary(&target,data,Fail::Never)?;
                if parent_stamp(parent).ok()!=Some(expected)||parent_stamp(&canonical).ok()!=Some(expected){
                    return Err(io::Error::other(format!("Destination folder changed. Staged file retained: {}",tmp.display())))
                }
                if unsafe{MoveFileExW(wide_os(&tmp).as_ptr(),wide_os(&target).as_ptr(),0)}==0{
                    let e=io::Error::last_os_error();let _=std::fs::remove_file(&tmp);return Err(e)
                }
                Stamp::of(&target).ok_or_else(||io::Error::from(io::ErrorKind::NotFound))
            }
            Self::Existing(expected)=>{
                // Keep the confirmed object open without write/delete sharing.
                // This is an in-place write with rollback, not a path-based
                // replacement that could overwrite a newly substituted file.
                let mut f=OpenOptions::new().read(true).write(true).share_mode(FILE_SHARE_READ)
                    .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(path)?;
                if target_stamp(&f)?!=expected{
                    return Err(io::Error::other("Save target changed after selection. Choose Save As again."));
                }
                let mut old=Vec::new();
                (&mut f).take(LIMIT+1).read_to_end(&mut old)?;
                if old.len() as u64!=expected.size || target_stamp(&f)?!=expected{
                    return Err(io::Error::other("Save target changed while preparing backup."));
                }
                f.rewind()?;
                // Keep a flushed recovery copy until the guarded write succeeds.
                // Refuse replacement instead of risking data if the backup cannot
                // be created; on an error report the retained recovery path.
                let backup=temporary(path,&old,Fail::Never)?;
                if let Err(e)=write_existing(&mut f,&old,data,false){
                    return Err(io::Error::other(format!("Save failed: {e}. Recovery copy: {}",backup.display())))
                }
                drop(f); // Windows commits the last-write time when the writing handle closes.
                let _=std::fs::remove_file(&backup);
                Stamp::of(path).ok_or_else(||io::Error::from(io::ErrorKind::NotFound))
            }
        }
    }
}

/// Where a test makes a save fail.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fail {
    #[default]
    Never,
    /// Half of the temporary file is written.
    HalfWritten,
    /// The temporary file cannot take the target's place.
    #[cfg_attr(not(test), allow(dead_code))]
    NoReplace,
    /// And neither can the target be written over: the disk is full half way.
    InPlace,
}

fn broken() -> io::Error {
    io::Error::from_raw_os_error(112) // ERROR_DISK_FULL
}

fn write_all(f: &mut File, data: &[u8], fail: bool) -> io::Result<()> {
    if fail {
        f.write_all(&data[..data.len() / 2])?;
        return Err(broken());
    }
    f.write_all(data)?;
    f.sync_all()
}

/// Writes `data` to `path`; the file's new stamp. On an error the file is as it was and nothing is left beside it.
pub fn save(path: &Path, data: &[u8]) -> io::Result<Stamp> {
    save_failing(path, data, Fail::Never)
}

pub fn save_failing(path: &Path, data: &[u8], fail: Fail) -> io::Result<Stamp> {
    // a link: the file it leads to is written, the link stays
    let target = match std::fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() => std::fs::canonicalize(path)?,
        _ => path.to_owned(),
    };
    match OpenOptions::new().write(true).open(&target) {
        Ok(f) => {
            let names = links(&f);
            drop(f);
            over(&target, data, names > 1, fail)?;
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let tmp = temporary(&target, data, fail)?;
            if let Err(e) = std::fs::rename(&tmp, &target) {
                let _ = std::fs::remove_file(&tmp);
                return Err(e);
            }
        }
        Err(e) => return Err(e),
    }
    Stamp::of(&target).ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
}

/// How many names the file has.
fn links(f: &File) -> u32 {
    // SAFETY: a query on an open file into a local.
    unsafe {
        let mut i: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
        if GetFileInformationByHandle(f.as_raw_handle().cast(), &mut i) != 0 { i.nNumberOfLinks } else { 1 }
    }
}

/// A name beside `target` that no file has.
fn beside(target: &Path, what: &str) -> PathBuf {
    let name = target.file_name().unwrap_or_default().to_string_lossy().into_owned();
    // an alternate stream's name has a colon, and the longest names leave no room for more
    let name: String = name.split(':').next().unwrap_or_default().chars().take(100).collect();
    (0..).map(|n| target.with_file_name(format!("~{name}.{}-{n}.{what}", std::process::id()))).find(|p| !p.exists()).expect("a free name")
}

fn temporary(target: &Path, data: &[u8], fail: Fail) -> io::Result<PathBuf> {
    let tmp = beside(target, "tmp");
    let mut f = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
    let done = write_all(&mut f, data, fail == Fail::HalfWritten);
    drop(f);
    if let Err(e) = done {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(tmp)
}

/// Writes over a file that is there.
fn over(target: &Path, data: &[u8], several_names: bool, fail: Fail) -> io::Result<()> {
    if !several_names {
        match temporary(target, data, fail) {
            Ok(tmp) => {
                if replace(target, &tmp, fail) {
                    return Ok(());
                }
                let _ = std::fs::remove_file(&tmp);
            }
            // a folder where no file may be made: the file itself may still be written
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {}
            Err(e) => return Err(e),
        }
    }
    in_place(target, data, fail == Fail::InPlace)
}

/// Puts `tmp` in the place of `target`; false when it could not be done, and then `target` is as it was.
fn replace(target: &Path, tmp: &Path, fail: Fail) -> bool {
    if matches!(fail, Fail::NoReplace | Fail::InPlace) {
        return false;
    }
    let old = beside(target, "old");
    // SAFETY: NUL-terminated paths that live for the call.
    let ok = unsafe { ReplaceFileW(wide_os(target).as_ptr(), wide_os(tmp).as_ptr(), wide_os(&old).as_ptr(), 0, std::ptr::null(), std::ptr::null()) } != 0;
    if ok {
        let _ = std::fs::remove_file(&old);
        return true;
    }
    // it may have stopped half way, with the target moved to its backup name
    if !target.exists() && old.exists() {
        let _ = std::fs::rename(&old, target);
    }
    false
}

/// Writes the bytes of the file that is there. If that fails its old bytes are put back.
fn in_place(target: &Path, data: &[u8], fail: bool) -> io::Result<()> {
    let old = std::fs::read(target)?;
    let mut f = OpenOptions::new().write(true).open(target)?;
    write_existing(&mut f,&old,data,fail)
}

/// Writes to the already-open object; reports an incomplete rollback with
/// the original write failure instead of falsely claiming it succeeded.
fn write_existing(f:&mut File,old:&[u8],data:&[u8],fail:bool)->io::Result<()>{
    if data.len() > old.len() {
        f.set_len(data.len() as u64).inspect_err(|_| {
            let _ = f.set_len(old.len() as u64);
        })?;
    }
    let done = write_all(f, data, fail).and_then(|()| f.set_len(data.len() as u64)).and_then(|()| f.sync_all());
    if let Err(e) = done {
        let rollback=f.rewind().and_then(|()| f.write_all(old)).and_then(|()| f.set_len(old.len() as u64)).and_then(|()| f.sync_all());
        if let Err(r)=rollback{return Err(io::Error::other(format!("Write failed ({e}); rollback failed ({r}).")))}
        return Err(e);
    }
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A folder of a test, gone with it.
    pub struct Tmp(pub PathBuf);
    impl Tmp {
        pub fn new(name: &str) -> Self {
            let p = std::env::temp_dir().join(format!("rs-notepad-test-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            Tmp(p)
        }
        pub fn names(&self) -> Vec<String> {
            let mut v: Vec<String> = std::fs::read_dir(&self.0).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            v.sort();
            v
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn attributes(p: &Path, set: u32) {
        // SAFETY: a NUL-terminated path of a test's own file.
        unsafe { windows_sys::Win32::Storage::FileSystem::SetFileAttributesW(wide_os(p).as_ptr(), set) };
    }

    #[test]
    fn native_save_refuses_late_arrival_and_changed_target() {
        let t=Tmp::new("guarded-save");
        let path=t.0.join("a.txt");
        let new=SaveTarget::capture(&path).unwrap();
        assert!(matches!(new,SaveTarget::New(_)));
        std::fs::write(&path,b"late").unwrap();
        assert!(new.write(&path,b"new").is_err());
        assert_eq!(std::fs::read(&path).unwrap(),b"late");
        let original=SaveTarget::capture(&path).unwrap();
        std::fs::write(&path,b"changed").unwrap();
        assert!(original.write(&path,b"new").is_err());
        assert_eq!(std::fs::read(&path).unwrap(),b"changed");
        let expected=SaveTarget::capture(&path).unwrap();
        std::fs::rename(&path,t.0.join("old.txt")).unwrap();
        std::fs::write(&path,b"changed").unwrap();
        assert!(expected.write(&path,b"new").is_err());
        assert_eq!(std::fs::read(&path).unwrap(),b"changed");
        let target=SaveTarget::capture(&path).unwrap();
        target.write(&path,b"new").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(),b"new");
        let path=t.0.join("new.txt");
        SaveTarget::capture(&path).unwrap().write(&path,b"hello").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(),b"hello");
        let dir=t.0.join("destination");std::fs::create_dir(&dir).unwrap();
        let path=dir.join("new.txt");let target=SaveTarget::capture(&path).unwrap();
        std::fs::rename(&dir,t.0.join("old-destination")).unwrap();std::fs::create_dir(&dir).unwrap();
        assert!(target.write(&path,b"hello").is_err());assert!(!path.exists());
    }
    
    #[test]
    fn a_save_keeps_the_files_attributes_streams_and_creation_time() {
        let t = Tmp::new("keeps");
        let f = t.0.join("a file.txt");
        std::fs::write(&f, "old").unwrap();
        let stream = t.0.join("a file.txt:Zone.Identifier");
        std::fs::write(&stream, "[ZoneTransfer]").unwrap();
        attributes(&f, 0x2 | 0x20); // hidden, archive
        let born = std::fs::metadata(&f).unwrap().creation_time();
        let stamp = save(&f, b"new text").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"new text");
        assert_eq!(std::fs::read(&stream).unwrap(), b"[ZoneTransfer]");
        let m = std::fs::metadata(&f).unwrap();
        assert_eq!((m.file_attributes() & 0x2, m.creation_time()), (0x2, born));
        assert_eq!(Some(stamp), Stamp::of(&f));
        assert_eq!(t.names(), ["a file.txt"], "nothing is left beside it");
    }

    #[test]
    fn a_failure_at_any_point_leaves_the_old_text_and_nothing_else() {
        let t = Tmp::new("fails");
        let f = t.0.join("a.txt");
        for fail in [Fail::HalfWritten, Fail::InPlace] {
            for new in [&b"longer than what was there before"[..], b"x"] {
                std::fs::write(&f, "the old text").unwrap();
                assert_eq!(save_failing(&f, new, fail).unwrap_err().raw_os_error(), Some(112), "{fail:?}");
                assert_eq!(std::fs::read(&f).unwrap(), b"the old text", "{fail:?}");
                assert_eq!(t.names(), ["a.txt"], "{fail:?}");
            }
        }
        // a new file that fails is not there at all
        let n = t.0.join("new.txt");
        assert!(save_failing(&n, b"half", Fail::HalfWritten).is_err());
        assert_eq!(t.names(), ["a.txt"]);
    }

    #[test]
    fn where_it_cannot_be_replaced_it_is_written_over() {
        let t = Tmp::new("over");
        let (a, b) = (t.0.join("a.txt"), t.0.join("b.txt"));
        std::fs::write(&a, "a long old text").unwrap();
        save_failing(&a, b"short", Fail::NoReplace).unwrap();
        assert_eq!(std::fs::read(&a).unwrap(), b"short");
        // two names of one file stay two names of one file
        std::fs::hard_link(&a, &b).unwrap();
        save(&a, b"for both").unwrap();
        assert_eq!(std::fs::read(&b).unwrap(), b"for both");
        assert_eq!(t.names(), ["a.txt", "b.txt"]);
    }

    #[test]
    fn a_read_only_file_is_refused_and_kept() {
        let t = Tmp::new("readonly");
        let f = t.0.join("a.txt");
        std::fs::write(&f, "old").unwrap();
        attributes(&f, 0x1);
        assert_eq!(save(&f, b"new").unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(std::fs::read(&f).unwrap(), b"old");
        assert_eq!(t.names(), ["a.txt"]);
        attributes(&f, 0x80);
    }

    #[test]
    fn too_large_missing_and_a_folder_are_told_apart() {
        let t = Tmp::new("read");
        let big = t.0.join("big.log");
        File::create(&big).unwrap().set_len(LIMIT + 1).unwrap();
        assert!(matches!(read(&big), Err(OpenError::TooLarge(n)) if n == LIMIT + 1));
        assert!(matches!(read(&t.0.join("none.txt")), Err(OpenError::Missing)));
        assert!(matches!(read(&t.0), Err(OpenError::NotText)));
    }
}
