//! Guarded staging and no-replacement publication for WPD copy-out.
//! Only primary data is exported. An interrupted copy retains a clearly
//! marked partial sibling; it never attempts pathname deletion or rollback.
use super::{QueueDir,cut_ntfs,destination_free,replace_stamp,replace_stamp_handle,recovery};
use std::{fs::{File,OpenOptions},path::{Path,PathBuf},os::windows::fs::OpenOptionsExt};
use windows_sys::Win32::{Foundation::{GENERIC_READ,GENERIC_WRITE},Storage::FileSystem::{DELETE,FILE_FLAG_OPEN_REPARSE_POINT}};

fn reviewable_text(text:&str)->bool{
    !text.chars().any(|c|c.is_control()||matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}
pub(crate) fn valid_leaf(name:&str)->bool{
    name.encode_utf16().count()<=180&&recovery::safe_name(name)&&reviewable_text(name)
}
fn protected(path:&Path)->bool{
    path.components().any(|c|c.as_os_str().to_str().is_some_and(|s|s.eq_ignore_ascii_case("$Recycle.Bin")||s.eq_ignore_ascii_case("System Volume Information")))
}

#[derive(Debug)]
pub(crate) struct Target{
    pub(crate) final_path:PathBuf,
    pub(crate) partial_path:PathBuf,
    parent:QueueDir,
}
impl Target{
    pub(crate) fn review(folder:&Path,name:&str)->Result<Self,String>{
        if !folder.to_str().is_some_and(reviewable_text){return Err("Choose a folder with a fully reviewable path.".into())}
        if !valid_leaf(name){return Err("The provider's original filename cannot be safely exported.".into())}
        let final_path=folder.join(name);
        let partial_path=folder.join(format!("{name}.winrust-partial"));
        if protected(&final_path){return Err("Choose an ordinary folder outside system and recovery locations.".into())}
        let (locks,parent)=recovery::lock_external_parent(&final_path)?;
        if protected(&parent.canonical)||!locks.last().is_some_and(cut_ntfs){return Err("Only ordinary local NTFS destination folders are supported.".into())}
        if !destination_free(&final_path)||!destination_free(&partial_path){
            return Err("The final name or its .winrust-partial sibling already exists or is unavailable. Choose another folder.".into())
        }
        Ok(Self{final_path,partial_path,parent})
    }
    pub(crate) fn begin(&self)->Result<Stage,String>{
        let (locks,parent)=recovery::lock_external_parent(&self.final_path)?;
        if parent!=self.parent||protected(&parent.canonical)||!locks.last().is_some_and(cut_ntfs){
            return Err("The reviewed destination folder changed. Nothing was created.".into())
        }
        if !destination_free(&self.final_path)||!destination_free(&self.partial_path){
            return Err("A destination name is now occupied or unavailable. Nothing was created.".into())
        }
        let f=OpenOptions::new().read(true).write(true).access_mode(GENERIC_READ|GENERIC_WRITE|DELETE)
            .create_new(true).share_mode(0).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&self.partial_path).map_err(|e|format!("Could not create a new partial file: {e}"))?;
        let valid=replace_stamp_handle(&f).is_some_and(|stamp|stamp.volume==parent.volume&&stamp.size==0);
        if !valid{return Err(format!("New file identity could not be verified. Inspect {}. No automatic deletion was attempted.",self.partial_path.display()))}
        Ok(Stage{file:f,_locks:locks,volume:parent.volume,final_path:self.final_path.clone(),partial_path:self.partial_path.clone()})
    }
}

pub(crate) struct Stage{
    pub(crate) file:File,
    _locks:Vec<File>,
    volume:u32,
    final_path:PathBuf,
    partial_path:PathBuf,
}
impl Stage{
    pub(crate) fn publish(self,expected:u64)->Result<(),String>{
        let stamp=replace_stamp_handle(&self.file).filter(|s|s.volume==self.volume&&s.size==expected)
            .ok_or_else(||format!("Partial file identity or size changed. Inspect {}.",self.partial_path.display()))?;
        if !destination_free(&self.final_path){return Err(format!("Final name became occupied. Verified data retained at {}.",self.partial_path.display()))}
        recovery::rename_locked(&self.file,&self.final_path)
            .map_err(|e|format!("Final name refused: {e}. Inspect {}. No replacement or rollback was attempted.",self.partial_path.display()))?;
        // The held handle was renamed without replacement. Re-open only for
        // identity confirmation after releasing its exclusive share mode.
        let Stage{file,_locks,final_path,partial_path,..}=self;
        drop(file);
        let checked=replace_stamp(&final_path).is_some_and(|s|s.volume==stamp.volume&&s.index==stamp.index&&s.size==stamp.size&&s.write==stamp.write);
        if checked{Ok(())}else{Err(format!("Rename returned success, but final identity could not be confirmed. Inspect {} and {}. No rollback was attempted.",final_path.display(),partial_path.display()))}
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use std::{fs,io::Write,time::{SystemTime,UNIX_EPOCH}};
    struct Scratch(PathBuf);
    impl Scratch{
        fn new()->Self{
            let p=std::env::temp_dir().join(format!("winrust-wpd-export-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
            fs::create_dir(&p).unwrap();Self(p)
        }
    }
    impl Drop for Scratch{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}

    #[test]
    fn only_ordinary_leaf_names_are_allowed(){
        for bad in ["","..",".","C:photo.jpg","../photo.jpg",r"folder\photo.jpg","photo.jpg:stream","COM1.txt","LPT¹","foo.","foo ","a\u{202e}jpg"]{
            assert!(!valid_leaf(bad),"{bad:?}");
        }
        assert!(valid_leaf("photo 01.jpg"));
        assert!(valid_leaf("旅行.jpg"));
        assert!(!valid_leaf(&"x".repeat(181)));
    }

    #[test]
    fn late_destination_collision_never_replaces_an_existing_file(){
        let dir=Scratch::new();
        let plan=Target::review(&dir.0,"phone.bin").unwrap();
        let mut stage=plan.begin().unwrap();
        stage.file.write_all(b"new").unwrap();stage.file.sync_all().unwrap();
        fs::write(&plan.final_path,b"existing").unwrap();
        assert!(stage.publish(3).is_err());
        assert_eq!(fs::read(&plan.final_path).unwrap().as_slice(),b"existing");
        assert_eq!(fs::read(&plan.partial_path).unwrap().as_slice(),b"new");
    }

    #[test]
    fn reviewed_parent_replacement_refuses_creation(){
        let dir=Scratch::new();
        let parent=dir.0.join("chosen");fs::create_dir(&parent).unwrap();
        let plan=Target::review(&parent,"image.jpg").unwrap();
        fs::rename(&parent,dir.0.join("old")).unwrap();
        fs::create_dir(&parent).unwrap();
        assert!(plan.begin().is_err());
        assert!(!plan.final_path.exists()&&!plan.partial_path.exists());
    }

    #[test]
    fn confirmed_new_staging_file_is_published_without_its_partial_name(){
        let dir=Scratch::new();
        let plan=Target::review(&dir.0,"phone.bin").unwrap();
        let mut stage=plan.begin().unwrap();
        stage.file.write_all(b"hello").unwrap();stage.file.sync_all().unwrap();
        stage.publish(5).unwrap();
        assert_eq!(fs::read(&plan.final_path).unwrap().as_slice(),b"hello");
        assert!(!plan.partial_path.exists());
        assert!(Target::review(&dir.0,"phone.bin").is_err());
    }
}
