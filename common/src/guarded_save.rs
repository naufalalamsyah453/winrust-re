//! Guarded Save As for ordinary files. Used by WinRust's native pickers.
//! A new name never overwrites a late arrival. An existing target must match
//! the confirmed identity and stamp, and a flushed recovery copy precedes
//! the in-place write. No elevation or shell policy changes are performed.
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::os::windows::fs::MetadataExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle};
use crate::wide_os;

/// Maximum existing target size for the bounded recovery buffer.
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

/// Explicitly reviewed new directory on an ordinary local fixed drive.
/// Keep the parent chain locked against rename/reparse substitution while
/// creating the directory; never merge with or delete existing paths.
#[derive(Debug,Clone,PartialEq,Eq)]
pub struct FolderTarget{parent:PathBuf,canonical:PathBuf,stamp:ParentStamp,path:PathBuf}
fn safe_folder_leaf(name:&str)->bool{
    if name.is_empty()||name.encode_utf16().count()>180||name.ends_with(['.',' '])||name.chars().any(|c|
        c.is_control()||matches!(c,'\\'|'/'|':'|'*'|'?'|'"'|'<'|'>'|'|'|'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')){return false}
    let stem=name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    !matches!(stem.as_str(),"CON"|"PRN"|"AUX"|"NUL"|"CONIN$"|"CONOUT$"|"$RECYCLE")&&!name.eq_ignore_ascii_case("$Recycle.Bin")&&!name.eq_ignore_ascii_case("System Volume Information")
        &&!["COM","LPT"].iter().any(|p|stem.strip_prefix(*p).is_some_and(|s|matches!(s,"1"|"2"|"3"|"4"|"5"|"6"|"7"|"8"|"9"|"¹"|"²"|"³")))
}
fn parent_chain(path:&Path)->io::Result<Vec<File>>{
    use std::{path::{Component,Prefix},os::windows::fs::OpenOptionsExt};
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW,FILE_FLAG_BACKUP_SEMANTICS,FILE_FLAG_OPEN_REPARSE_POINT,FILE_READ_ATTRIBUTES,FILE_SHARE_READ,FILE_SHARE_WRITE};
    let Some(Component::Prefix(prefix))=path.components().next()else{return Err(io::Error::other("Choose a local fixed drive."))};
    let letter=match prefix.kind(){Prefix::Disk(letter)|Prefix::VerbatimDisk(letter)=>letter,_=>return Err(io::Error::other("Choose a local fixed drive."))};
    if !path.is_absolute()||!letter.is_ascii_alphabetic()||unsafe{GetDriveTypeW(crate::wide(&format!("{}:\\",letter as char)).as_ptr())}!=3
        ||!path.components().all(|c|match c{Component::Prefix(_)|Component::RootDir=>true,Component::Normal(n)=>n.to_str().is_some_and(safe_folder_leaf),_=>false}){
        return Err(io::Error::other("Choose a reviewable ordinary local fixed-drive folder."))
    }
    let mut locks=Vec::new();
    let chain=path.ancestors().filter(|p|p.is_absolute()).collect::<Vec<_>>();
    for dir in chain.into_iter().rev(){
        let f=OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES).share_mode(FILE_SHARE_READ|FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS|FILE_FLAG_OPEN_REPARSE_POINT).open(dir)?;
        let mut i:BY_HANDLE_FILE_INFORMATION=unsafe{std::mem::zeroed()};
        if unsafe{GetFileInformationByHandle(f.as_raw_handle().cast(),&mut i)}==0||i.dwFileAttributes&16==0||i.dwFileAttributes&0x400!=0{
            return Err(io::Error::other("Folder path contains a link or unverifiable directory."))
        }
        locks.push(f);
    }
    Ok(locks)
}
fn folder_free(path:&Path)->io::Result<()>{
    match std::fs::symlink_metadata(path){
        Err(e) if e.kind()==io::ErrorKind::NotFound=>Ok(()),
        Err(e)=>Err(e),
        Ok(_)=>Err(io::Error::other("A file or folder with this name already exists.")),
    }
}
impl FolderTarget{
    pub fn path(&self)->&Path{&self.path}
    pub fn capture(parent:&Path,name:&str)->io::Result<Self>{
        if !safe_folder_leaf(name){return Err(io::Error::other("Enter a safe folder name, not a path."))}
        let _locks=parent_chain(parent)?;
        let stamp=parent_stamp(parent)?;
        let canonical=std::fs::canonicalize(parent)?;
        if parent_stamp(&canonical)?!=stamp{return Err(io::Error::other("Destination folder identity changed."))}
        let path=parent.join(name);
        folder_free(&path)?;
        Ok(Self{parent:parent.to_owned(),canonical,stamp,path})
    }
    pub fn create(self)->io::Result<PathBuf>{
        let _locks=parent_chain(&self.parent)?;
        if parent_stamp(&self.parent)?!=self.stamp||std::fs::canonicalize(&self.parent)?!=self.canonical{
            return Err(io::Error::other("Destination folder changed after review. Nothing created."))
        }
        folder_free(&self.path)?;
        std::fs::create_dir(&self.path)?;
        let confirmed=(||->io::Result<()>{
            let _child_locks=parent_chain(&self.path)?;
            let child=parent_stamp(&self.path)?;
            if child.volume!=self.stamp.volume||child.index==self.stamp.index
                ||std::fs::canonicalize(&self.path)?!=self.canonical.join(self.path.file_name().ok_or_else(||io::Error::other("Missing folder name"))?)
                ||std::fs::read_dir(&self.path)?.next().is_some(){
                return Err(io::Error::other("The new directory identity or empty state could not be verified."))
            }
            Ok(())
        })();
        confirmed.map_err(|e|io::Error::other(format!("{e} Inspect {}; no automatic retry or deletion.",self.path.display())))?;
        Ok(self.path)
    }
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
    // provider reporting no stable identity. Refuse large existing targets
    // rather than allocate a potentially unbounded rollback buffer.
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
        let leaf = path.file_name().ok_or_else(|| io::Error::other("No filename"))?;
        if leaf.to_string_lossy().contains(':') {
            return Err(io::Error::other("Alternate data streams are not supported."));
        }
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
    /// New Internet-origin file only. Install a conservative Zone.Identifier
    /// on the flushed temporary sibling before exposing the final filename.
    /// Refuse volumes without alternate stream support. Never relabel or
    /// overwrite an existing file; the original browser download remains.
    pub fn write_new_internet(self,path:&Path,data:&[u8])->io::Result<Stamp>{
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT,FILE_FLAG_BACKUP_SEMANTICS,FILE_READ_ATTRIBUTES,FILE_SHARE_READ,FILE_SHARE_WRITE,MoveFileExW};
        let Self::New(expected)=self else{return Err(io::Error::other("Internet export requires a new filename."))};
        let parent=path.parent().ok_or_else(||io::Error::other("No destination folder."))?;
        let leaf=path.file_name().ok_or_else(||io::Error::other("No destination filename."))?;
        if parent_stamp(parent)?!=expected{return Err(io::Error::other("Destination folder changed."))}
        let canonical=std::fs::canonicalize(parent)?;
        // Hold each actual ancestor without delete sharing and reject links.
        // Rechecking the selected spelling also detects a changed alias.
        let mut locks=Vec::new();
        for p in canonical.ancestors(){
            if p.as_os_str().is_empty(){continue}
            let f=OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES).share_mode(FILE_SHARE_READ|FILE_SHARE_WRITE)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS|FILE_FLAG_OPEN_REPARSE_POINT).open(p)?;
            let m=f.metadata()?;
            if !m.is_dir()||m.file_attributes()&0x400!=0{return Err(io::Error::other("Destination contains a reparse point."))}
            locks.push(f);
        }
        if parent_stamp(parent)?!=expected||parent_stamp(&canonical)?!=expected{return Err(io::Error::other("Destination folder changed."))}
        let target=canonical.join(leaf);
        let tmp=temporary(&target,data)?;
        // The marker is written and read back *before* rename. Do not try
        // a simpler unmarked export if an alternate stream is unavailable.
        let mut stream=tmp.as_os_str().to_os_string();stream.push(":Zone.Identifier");
        let zone=PathBuf::from(stream);
        let marker=b"[ZoneTransfer]\r\nZoneId=3\r\n";
        let mark=(||->io::Result<()>{
            let mut f=OpenOptions::new().write(true).create_new(true).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(&zone)?;
            f.write_all(marker)?;f.sync_all()?;drop(f);
            if std::fs::read(&zone)?.as_slice()!=marker{return Err(io::Error::other("Internet marker verification failed."))}
            Ok(())
        })();
        if let Err(e)=mark{let _=std::fs::remove_file(&tmp);return Err(io::Error::other(format!("Cannot preserve the Internet security marker: {e}")))}
        if parent_stamp(parent).ok()!=Some(expected)||parent_stamp(&canonical).ok()!=Some(expected){
            return Err(io::Error::other(format!("Destination folder changed. Marked staged file retained: {}",tmp.display())))
        }
        if unsafe{MoveFileExW(wide_os(&tmp).as_ptr(),wide_os(&target).as_ptr(),0)}==0{
            let error=io::Error::last_os_error();let _=std::fs::remove_file(&tmp);return Err(error)
        }
        let mut final_zone=target.as_os_str().to_os_string();final_zone.push(":Zone.Identifier");
        if std::fs::read(PathBuf::from(final_zone)).ok().as_deref()!=Some(marker.as_slice()){return Err(io::Error::other("Export published but security marker readback failed. Inspect the file."))}
        Stamp::of(&target).ok_or_else(||io::Error::from(io::ErrorKind::NotFound))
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
                let tmp=temporary(&target,data)?;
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
                let backup=temporary(path,&old)?;
                if let Err(e)=write_existing(&mut f,&old,data){
                    return Err(io::Error::other(format!("Save failed: {e}. Recovery copy: {}",backup.display())))
                }
                drop(f); // Windows commits the last-write time when the writing handle closes.
                let _=std::fs::remove_file(&backup);
                Stamp::of(path).ok_or_else(||io::Error::from(io::ErrorKind::NotFound))
            }
        }
    }
}


fn temporary(target: &Path, data: &[u8]) -> io::Result<PathBuf> {
    let name: String = target.file_name().unwrap_or_default().to_string_lossy().chars().take(80).collect();
    // Reserve a unique sibling with CREATE_NEW, never open a competing file.
    for n in 0..256u32 {
        let tmp = target.with_file_name(format!("~{name}.{}-{n}.wr-save", std::process::id()));
        let mut f = match OpenOptions::new().write(true).create_new(true).open(&tmp) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            result => result?,
        };
        let done = f.write_all(data).and_then(|()| f.sync_all());
        drop(f);
        if let Err(e) = done {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
        return Ok(tmp);
    }
    Err(io::Error::other("Could not reserve a recovery file."))
}

fn write_existing(f: &mut File, old: &[u8], data: &[u8]) -> io::Result<()> {
    // Do not truncate before the data is ready and the recovery copy exists.
    let done = f.write_all(data).and_then(|()| f.set_len(data.len() as u64)).and_then(|()| f.sync_all());
    if let Err(e) = done {
        let rollback = f.rewind().and_then(|()| f.write_all(old)).and_then(|()| f.set_len(old.len() as u64)).and_then(|()| f.sync_all());
        if let Err(r) = rollback { return Err(io::Error::other(format!("Write failed ({e}); rollback failed ({r})."))); }
        return Err(e);
    }
    Ok(())
}


#[cfg(test)]
mod folder_tests {
    use super::*;
    #[test]
    fn internet_export_marks_new_target_and_refuses_late_arrivals(){
        let dir=std::env::temp_dir().join(format!("wr-internet-export-{}",std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file=dir.join("image.png");
        let target=SaveTarget::capture(&file).unwrap();
        target.write_new_internet(&file,b"image-data").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(),b"image-data");
        assert_eq!(std::fs::read(dir.join("image.png:Zone.Identifier")).unwrap(),b"[ZoneTransfer]\r\nZoneId=3\r\n");
        assert!(SaveTarget::capture(&file).unwrap().write_new_internet(&file,b"replace").is_err());
        let late=dir.join("late.png");let target=SaveTarget::capture(&late).unwrap();
        std::fs::write(&late,b"late").unwrap();
        assert!(target.write_new_internet(&late,b"replace").is_err());
        assert_eq!(std::fs::read(&late).unwrap(),b"late");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn folder_leaf_rejects_aliases_paths_and_hidden_direction_changes(){
        for name in ["","..",".","CON.txt","LPT¹","COM9.foo","bad.","bad ","a:b","a/b",r"a\b","$Recycle.Bin","System Volume Information","a\u{202e}b","a\0b"]{
            assert!(!safe_folder_leaf(name),"{name:?}");
        }
        for name in ["New folder","Folder 2","Proyek café","写真"]{assert!(safe_folder_leaf(name),"{name}");}
    }
    #[test]
    fn folder_review_does_not_create_and_never_replaces_a_late_arrival(){
        let dir=std::env::temp_dir().join(format!("wr-folder-review-{}",std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let review=FolderTarget::capture(&dir,"fresh").unwrap();
        assert!(!review.path().exists());
        drop(review);
        assert!(!dir.join("fresh").exists());
        let review=FolderTarget::capture(&dir,"fresh").unwrap();
        std::fs::write(dir.join("fresh"),b"late").unwrap();
        assert!(review.create().is_err());
        assert_eq!(std::fs::read(dir.join("fresh")).unwrap(),b"late");
        let review=FolderTarget::capture(&dir,"created").unwrap();
        assert_eq!(review.create().unwrap(),dir.join("created"));
        assert!(dir.join("created").is_dir());
        assert!(FolderTarget::capture(&dir,"created").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
