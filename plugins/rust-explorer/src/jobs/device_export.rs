//! Guarded WPD local source and destination handling (primary data only).
//! An interrupted copy-out retains a clearly marked partial sibling; it never
//! attempts pathname deletion or rollback. Copy-in locks the reviewed source.
use super::{QueueDir,cut_ntfs,destination_free,replace_stamp,replace_stamp_handle,recovery};
use std::{collections::HashSet,fs::{File,OpenOptions},io::{Read,Seek,SeekFrom},path::{Path,PathBuf},os::windows::fs::OpenOptionsExt};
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
    fn checked_parent(&self)->Result<(Vec<File>,QueueDir),String>{
        let (locks,parent)=recovery::lock_external_parent(&self.final_path)?;
        if parent!=self.parent||protected(&parent.canonical)||!locks.last().is_some_and(cut_ntfs){
            return Err("The reviewed destination folder changed. Nothing was created.".into())
        }
        if !destination_free(&self.final_path)||!destination_free(&self.partial_path){
            return Err("A destination name is now occupied or unavailable. Nothing was created.".into())
        }
        Ok((locks,parent))
    }
    pub(crate) fn preflight(&self)->Result<(),String>{self.checked_parent().map(|_|())}
    pub(crate) fn same_parent(&self,other:&Self)->bool{self.parent==other.parent}
    pub(crate) fn begin(&self)->Result<Stage,String>{
        let (locks,parent)=self.checked_parent()?;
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
    pub(crate) fn publish(self,expected:u64)->Result<PublishedFile,String>{
        let stamp=replace_stamp_handle(&self.file).filter(|s|s.volume==self.volume&&s.size==expected)
            .ok_or_else(||format!("Partial file identity or size changed. Inspect {}.",self.partial_path.display()))?;
        if !destination_free(&self.final_path){return Err(format!("Final name became occupied. Verified data retained at {}.",self.partial_path.display()))}
        recovery::rename_locked(&self.file,&self.final_path)
            .map_err(|e|format!("Final name refused: {e}. Inspect {}. No replacement or rollback was attempted.",self.partial_path.display()))?;
        // The held handle was renamed without replacement. Re-open only for
        // identity confirmation after releasing its exclusive share mode.
        let Stage{file,_locks,final_path,partial_path,..}=self;
        drop(file);
        let checked=replace_stamp(&final_path).filter(|s|s.volume==stamp.volume&&s.index==stamp.index&&s.size==stamp.size&&s.write==stamp.write);
        if let Some(stamp)=checked{Ok(PublishedFile{path:final_path,stamp})}else{Err(format!("Rename returned success, but final identity could not be confirmed. Inspect {} and {}. No rollback was attempted.",final_path.display(),partial_path.display()))}
    }
}


/// A file is only counted after its no-replace publication and identity check.
pub(crate) struct PublishedFile{path:PathBuf,stamp:super::ReplaceStamp}
impl PublishedFile{
    fn check(&self)->Result<(),String>{
        if replace_stamp(&self.path).as_ref()!=Some(&self.stamp){return Err(format!("A previously published file changed: {}",self.path.display()))}
        Ok(())
    }
}

/// Review a wholly new local root; no path under the proposed root is created
/// until confirmation. Relative directory paths are ordered parent-first.
#[derive(Debug)]
pub(crate) struct NewLocalTree{
    pub(crate) root:PathBuf,
    parent:QueueDir,
    directories:Vec<PathBuf>,
}
fn valid_relative(path:&Path)->bool{
    !path.as_os_str().is_empty()&&path.components().all(|c|match c{
        std::path::Component::Normal(n)=>n.to_str().is_some_and(|n|n.is_ascii()&&valid_leaf(n)),
        _=>false,
    })
}
impl NewLocalTree{
    pub(crate) fn review(parent:&Path,name:&str,directories:&[PathBuf],files:&[PathBuf])->Result<Self,String>{
        if !parent.to_str().is_some_and(reviewable_text)||!name.is_ascii()||!valid_leaf(name){
            return Err("Select a reviewable destination and an exact ASCII device folder name.".into())
        }
        let root=parent.join(name);
        if protected(&root){return Err("Choose an ordinary destination outside protected locations.".into())}
        let (locks,id)=recovery::lock_external_parent(&root)?;
        if protected(&id.canonical)||!locks.last().is_some_and(cut_ntfs)||!destination_free(&root){
            return Err("The new folder already exists, cannot be verified, or is not on local NTFS. No merge or replacement.".into())
        }
        if directories.is_empty()||!directories[0].as_os_str().is_empty()||directories.len()>MAX_TREE_DIRS
            ||files.len()>MAX_TRANSFER_BATCH{return Err("Unsupported tree size.".into())}
        let mut dirs=HashSet::new();
        let mut names=HashSet::new();
        dirs.insert(String::new());
        for rel in directories.iter().skip(1){
            if !valid_relative(rel)||!dirs.contains(&rel.parent().and_then(Path::to_str).unwrap_or("").to_ascii_lowercase()){
                return Err("Unsafe or out-of-order directory path.".into())
            }
            let leaf=rel.to_str().ok_or("Unreviewable directory path.")?.to_ascii_lowercase();
            if !dirs.insert(leaf.clone())||!names.insert(leaf)||protected(&root.join(rel)){
                return Err("Duplicate or protected directory path.".into())
            }
        }
        for rel in files{
            if !valid_relative(rel)||!dirs.contains(&rel.parent().and_then(Path::to_str).unwrap_or("").to_ascii_lowercase()){
                return Err("Unsafe relative file or missing parent.".into())
            }
            let key=rel.to_str().ok_or("Unreviewable file path.")?.to_ascii_lowercase();
            if !names.insert(key.clone())||!names.insert(format!("{key}.winrust-partial"))||protected(&root.join(rel)){
                return Err("File, directory or partial-name collision.".into())
            }
        }
        Ok(Self{root,parent:id,directories:directories.to_vec()})
    }

    pub(crate) fn begin(&self,mut before:impl FnMut()->Result<(),String>,mut after:impl FnMut()->Result<(),String>)->Result<LocalTree,String>{
        let (locks,id)=recovery::lock_external_parent(&self.root)?;
        if id!=self.parent||!locks.last().is_some_and(cut_ntfs)||!destination_free(&self.root){
            return Err("The reviewed local parent changed or new folder name is occupied. Nothing created.".into())
        }
        let mut tree=LocalTree{_parent_locks:locks,dirs:Vec::new()};
        let result=(||->Result<(),String>{
            for relative in &self.directories{
                let path=if relative.as_os_str().is_empty(){self.root.clone()}else{self.root.join(relative)};
                let parent=path.parent().ok_or("Missing directory parent.")?;
                let expected=if relative.as_os_str().is_empty(){&self.parent}else{
                    &tree.dirs.iter().find(|dir|dir.path.as_path()==parent).ok_or("Missing created parent.")?.id
                };
                let (parent_locks,actual)=recovery::lock_external_parent(&path)?;
                if &actual!=expected||!parent_locks.last().is_some_and(cut_ntfs)||!destination_free(&path){
                    return Err("A reviewed directory parent changed or the proposed name is occupied.".into())
                }
                tree.check(&[],None)?;
                before()?;
                // Atomic no-replace creation. A failed/uncertain call is never
                // retried or followed by pathname deletion.
                std::fs::create_dir(&path).map_err(|e|format!("Cannot create new directory {}: {e}",path.display()))?;
                let (dir_locks,dir_id)=recovery::lock_external_parent(&path.join("winrust-folder-review.bin"))?;
                let expected_path=expected.canonical.join(path.file_name().ok_or("Missing directory name.")?);
                if dir_id.canonical!=expected_path||dir_id.volume!=expected.volume||dir_id.index==expected.index
                    ||tree.dirs.iter().any(|dir|dir.id.volume==dir_id.volume&&dir.id.index==dir_id.index)
                    ||!dir_locks.last().is_some_and(cut_ntfs){
                    return Err("The created directory identity could not be confirmed.".into())
                }
                tree.dirs.push(LocalDirectory{path,id:dir_id,_locks:dir_locks});
                // The completed namespace must contain only the folders just
                // created; no extraneous files are accepted.
                tree.check(&[],None)?;
                after()?;
            }
            Ok(())
        })();
        result.map_err(|e|format!("{e} No files copied. Inspect {} for any newly created directories; no rollback or deletion.",self.root.display()))?;
        Ok(tree)
    }
}
pub(crate) const MAX_TREE_DIRS:usize=16;
pub(crate) const MAX_TREE_DEPTH:usize=4; // root plus four subfolder levels
struct LocalDirectory{path:PathBuf,id:QueueDir,_locks:Vec<File>}
pub(crate) struct LocalTree{_parent_locks:Vec<File>,dirs:Vec<LocalDirectory>}
impl LocalTree{
    pub(crate) fn target(&self,path:&Path)->Result<Target,String>{
        let parent=path.parent().ok_or("Missing local file parent.")?;
        let dir=self.dirs.iter().find(|dir|dir.path.as_path()==parent).ok_or("File is outside the created tree.")?;
        let target=Target::review(parent,path.file_name().and_then(|n|n.to_str()).ok_or("Invalid filename.")?)?;
        if target.parent!=dir.id{return Err("Created directory identity changed.".into())}
        Ok(target)
    }
    pub(crate) fn check(&self,confirmed:&[PublishedFile],partial:Option<&Path>)->Result<(),String>{
        for file in confirmed{file.check()?;}
        for dir in &self.dirs{
            let (_locks,id)=recovery::lock_external_parent(&dir.path.join("winrust-folder-review.bin"))?;
            if id!=dir.id{return Err("A created local directory changed.".into())}
            let mut expected:HashSet<PathBuf>=self.dirs.iter().filter(|d|d.path.parent()==Some(dir.path.as_path())).map(|d|d.path.clone()).collect();
            expected.extend(confirmed.iter().filter(|f|f.path.parent()==Some(dir.path.as_path())).map(|f|f.path.clone()));
            if let Some(partial)=partial.filter(|p|p.parent()==Some(dir.path.as_path())){expected.insert(partial.to_owned());}
            for entry in std::fs::read_dir(&dir.path).map_err(|e|format!("Cannot list created directory: {e}"))?{
                let path=entry.map_err(|e|format!("Incomplete new directory listing: {e}"))?.path();
                if !expected.remove(&path){return Err(format!("Unexpected entry in created directory: {}",path.display()))}
            }
            if !expected.is_empty(){return Err("A created directory or published file is missing.".into())}
        }
        Ok(())
    }
}

const MAX_IMPORT_DATA:u64=16*1024*1024*1024;
pub(crate) const MAX_TRANSFER_BATCH:usize=16;
pub(crate) const MAX_BATCH_BYTES:u64=32*1024*1024*1024;

/// Keep the picker and this admission list aligned. Only a single ordinary
/// file is admitted, never ADS, encrypted input, reparse points or aliases.
pub(crate) const IMPORT_EXTENSIONS:&[&str]=&[
    "txt","bin","pdf","zip","7z","gz","docx","xlsx","pptx","webp","jpg","jpeg","png","gif","bmp","tif","tiff","mp3","wav","flac","mp4","avi",
];

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum ImportFormat{Text,Binary,Pdf,Zip,SevenZip,Gzip,OfficeZip,Webp,Jpeg,Jfif,Png,Gif,Bmp,Tiff,Mp3,Wav,Flac,Mp4,Avi}

impl ImportFormat{
    fn from_name(name:&str)->Option<Self>{
        if !valid_leaf(name)||!name.is_ascii(){return None}
        let ext=Path::new(name).extension()?.to_str()?.to_ascii_lowercase();
        Some(match ext.as_str(){
            "txt"=>Self::Text,"bin"=>Self::Binary,"pdf"=>Self::Pdf,"zip"=>Self::Zip,
            "7z"=>Self::SevenZip,"gz"=>Self::Gzip,"docx"|"xlsx"|"pptx"=>Self::OfficeZip,"webp"=>Self::Webp,
            "jpg"|"jpeg"=>Self::Jpeg,"png"=>Self::Png,"gif"=>Self::Gif,"bmp"=>Self::Bmp,"tif"|"tiff"=>Self::Tiff,
            "mp3"=>Self::Mp3,"wav"=>Self::Wav,"flac"=>Self::Flac,"mp4"=>Self::Mp4,"avi"=>Self::Avi,_=>return None,
        })
    }

    pub(crate) fn label(self)->&'static str{
        match self{
            Self::Text=>"Text",Self::Binary=>"Binary",Self::Pdf=>"PDF (generic file)",Self::Zip=>"ZIP (generic file)",
            Self::SevenZip=>"7z (generic file)",Self::Gzip=>"gzip (generic file)",Self::OfficeZip=>"Office ZIP container (generic file)",Self::Webp=>"WebP (generic file)",
            Self::Jpeg|Self::Jfif=>"JPEG",Self::Png=>"PNG",Self::Gif=>"GIF",Self::Bmp=>"BMP",Self::Tiff=>"TIFF",
            Self::Mp3=>"MP3",Self::Wav=>"WAV",Self::Flac=>"FLAC",Self::Mp4=>"MP4",Self::Avi=>"AVI",
        }
    }

    /// A bounded signature sanity check, not media decoding, full format
    /// validation or a security scan. Refuse obvious extension/header mismatches.
    fn checked(self,h:&[u8])->Option<Self>{
        let at=|i:usize,b:&[u8]|h.get(i..i+b.len())==Some(b);
        match self{
            Self::Text|Self::Binary=>Some(self),
            Self::Pdf if h.starts_with(b"%PDF-")=>Some(self),
            Self::Zip if h.starts_with(b"PK\x03\x04")||h.starts_with(b"PK\x05\x06")=>Some(self),
            Self::OfficeZip if h.starts_with(b"PK\x03\x04")=>Some(self),
            Self::SevenZip if h.starts_with(b"7z\xbc\xaf\x27\x1c")=>Some(self),
            Self::Gzip if h.starts_with(b"\x1f\x8b\x08")=>Some(self),
            Self::Webp if h.starts_with(b"RIFF")&&at(8,b"WEBP")=>Some(self),
            Self::Jpeg if h.starts_with(&[0xff,0xd8,0xff])=>{
                if at(3,&[0xe0])&&at(6,b"JFIF\0"){Some(Self::Jfif)}else{Some(Self::Jpeg)}
            }
            Self::Png if h.starts_with(b"\x89PNG\r\n\x1a\n")=>Some(self),
            Self::Gif if h.starts_with(b"GIF87a")||h.starts_with(b"GIF89a")=>Some(self),
            Self::Bmp if h.starts_with(b"BM")=>Some(self),
            Self::Tiff if h.starts_with(b"II*\0")||h.starts_with(b"MM\0*")=>Some(self),
            Self::Mp3 if h.starts_with(b"ID3")||h.get(..4).is_some_and(|b|
                b[0]==0xff&&(b[1]&0xe0)==0xe0&&(b[1]&0x18)!=0x08&&(b[1]&0x06)==0x02
                &&(b[2]&0xf0)!=0xf0&&(b[2]&0x0c)!=0x0c)=>Some(self),
            Self::Wav if (h.starts_with(b"RIFF")||h.starts_with(b"RF64"))&&at(8,b"WAVE")=>Some(self),
            Self::Flac if h.starts_with(b"fLaC")=>Some(self),
            Self::Mp4 if h.len()>=16&&h.get(..4).is_some_and(|b|u32::from_be_bytes([b[0],b[1],b[2],b[3]])>=16)
                &&at(4,b"ftyp")&&h.get(8..12).is_some_and(|b|
                    [b"isom",b"iso2",b"iso4",b"iso5",b"iso6",b"mp41",b"mp42",b"avc1",b"M4V ",b"MSNV",b"dash"].iter().any(|brand|b==&brand[..]))=>Some(self),
            Self::Avi if h.starts_with(b"RIFF")&&at(8,b"AVI ")=>Some(self),
            _=>None,
        }
    }
}
pub(crate) fn valid_import_name(name:&str)->bool{ImportFormat::from_name(name).is_some()}

fn inspect_format(file:&mut File,name:&str)->Result<ImportFormat,String>{
    let format=ImportFormat::from_name(name).ok_or("Unsupported filename or extension.")?;
    // Only a constant-size buffer is read, and the actual transfer starts
    // from byte zero even for signature-checked files.
    let mut header=Vec::with_capacity(32);
    (&mut *file).take(32).read_to_end(&mut header).map_err(|e|format!("Cannot inspect source header: {e}"))?;
    file.seek(SeekFrom::Start(0)).map_err(|e|format!("Cannot rewind source: {e}"))?;
    format.checked(&header).ok_or_else(||format!("The file header does not match the supported {} signature. Nothing uploaded.",format.label()))
}

#[derive(Debug)]
pub(crate) struct ImportSource{
    pub(crate) path:PathBuf,
    pub(crate) name:String,
    pub(crate) size:u64,
    pub(crate) format:ImportFormat,
    parent:QueueDir,
    stamp:super::ReplaceStamp,
}

pub(crate) struct LockedImport{
    pub(crate) file:File,
    _locks:Vec<File>,
}
impl LockedImport{
    pub(crate) fn check(&self,source:&ImportSource)->Result<(),String>{
        if replace_stamp_handle(&self.file).as_ref()!=Some(&source.stamp)||!recovery::only_primary_stream(&self.file,source.size){
            return Err("The reviewed local source or its stream catalog changed.".into())
        }
        Ok(())
    }
}
impl ImportSource{
    /// The first bounded batch must come from one actual ordinary parent.
    /// Refuse duplicate file identities and name/stem collisions before
    /// requesting a write session, including names a WPD provider might
    /// expose without extensions.
    pub(crate) fn validate_batch(sources:&[Self])->Result<u64,String>{
        let first=sources.first().ok_or("No files selected.")?;
        if sources.len()>MAX_TRANSFER_BATCH{return Err("Select at most sixteen files.".into())}
        let mut identities=HashSet::new();let mut names=HashSet::new();
        let mut total=0u64;
        for source in sources{
            if source.parent!=first.parent||source.size!=source.stamp.size||source.size>MAX_IMPORT_DATA
                ||!identities.insert((source.stamp.volume,source.stamp.index))||!valid_import_name(&source.name){
                return Err("Select distinct ordinary files in one local folder.".into())
            }
            if sources.len()>1{
                let name=source.name.to_ascii_lowercase();
                let stem=Path::new(&name).file_stem().and_then(|s|s.to_str()).filter(|s|valid_leaf(s))
                    .ok_or("A selected name has an ambiguous stem. Upload that file individually.")?.to_owned();
                if !names.insert(name)||!names.insert(stem){
                    return Err("Selected device filenames or stems conflict. Choose different files.".into())
                }
            }
            total=total.checked_add(source.size).ok_or("Batch size overflow.")?;
            if total>MAX_BATCH_BYTES{return Err("Select at most 32 GiB per batch.".into())}
        }
        Ok(total)
    }

    /// All reviewed files and their actual directory chains stay locked
    /// through the sequential batch. No device write is attempted until
    /// the complete lock set, including every reviewed header, succeeds.
    pub(crate) fn lock_batch(sources:&[Self],mut checkpoint:impl FnMut()->Result<(),String>)->Result<Vec<LockedImport>,String>{
        Self::validate_batch(sources)?;
        let mut locked=Vec::with_capacity(sources.len());
        for source in sources{
            checkpoint()?;
            locked.push(source.begin().map_err(|e|format!("{}: {e}",source.path.display()))?);
        }
        checkpoint()?;
        Ok(locked)
    }

    fn open(path:&Path)->Result<(File,Vec<File>,QueueDir,super::ReplaceStamp),String>{
        if !path.to_str().is_some_and(reviewable_text)||protected(path){
            return Err("Choose an ordinary local file with a fully reviewable path.".into())
        }
        let (locks,parent)=recovery::lock_external_parent(path)?;
        if protected(&parent.canonical)||!locks.last().is_some_and(cut_ntfs){
            return Err("Only ordinary local NTFS files are supported.".into())
        }
        let canonical=std::fs::canonicalize(path).map_err(|e|format!("Cannot resolve the source: {e}"))?;
        if canonical.file_name()!=path.file_name(){
            return Err("Choose the file by its exact original name, not an alias.".into())
        }
        let file=OpenOptions::new().read(true).access_mode(GENERIC_READ).share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(path).map_err(|e|format!("Cannot lock source: {e}"))?;
        let stamp=replace_stamp_handle(&file).filter(|s|s.volume==parent.volume&&s.size<=MAX_IMPORT_DATA&&s.attributes&0x4000==0)
            .ok_or("Source is not an ordinary, unencrypted file up to 16 GiB.")?;
        if !cut_ntfs(&file)||!recovery::only_primary_stream(&file,stamp.size){
            return Err("Source NTFS data streams cannot be verified as primary-only. Nothing uploaded.".into())
        }
        Ok((file,locks,parent,stamp))
    }
    pub(crate) fn review(path:&Path)->Result<Self,String>{
        let name=path.file_name().and_then(|n|n.to_str()).filter(|n|valid_import_name(n))
            .ok_or("Choose a supported local text, binary, document, archive or media file with an ASCII filename.")?.to_owned();
        let (mut file,_locks,parent,stamp)=Self::open(path)?;
        let format=inspect_format(&mut file,&name)?;
        Ok(Self{path:path.to_owned(),name,size:stamp.size,format,parent,stamp})
    }
    pub(crate) fn begin(&self)->Result<LockedImport,String>{
        let (mut file,locks,parent,stamp)=Self::open(&self.path)?;
        if parent!=self.parent||stamp!=self.stamp||inspect_format(&mut file,&self.name)?!=self.format{
            return Err("The reviewed local source changed. Nothing uploaded.".into())
        }
        Ok(LockedImport{file,_locks:locks})
    }
}

/// The exact *whole* immediate contents of a reviewed local folder. The
/// directory chain and every selected file are held by the existing batch
/// locks at execution; new entries can still appear, so re-enumerate the
/// entire bounded namespace before creating/committing each device object.
#[derive(Debug)]
pub(crate) struct ImportFolder{
    pub(crate) path:PathBuf,
    parent:QueueDir,
    names:Vec<String>,
}
impl ImportFolder{
    fn lock_dir(path:&Path)->Result<(Vec<File>,QueueDir),String>{
        if path.file_name().is_none()||!path.to_str().is_some_and(reviewable_text)||protected(path){
            return Err("Select an ordinary local source folder with a reviewable path, not a drive root.".into())
        }
        // This probe is only a path for the shared directory-chain guard;
        // no file at this name is opened, created or removed.
        let (locks,parent)=recovery::lock_external_parent(&path.join("winrust-folder-review.bin"))?;
        if protected(&parent.canonical)||!locks.last().is_some_and(cut_ntfs){
            return Err("Only ordinary local NTFS source folders are supported.".into())
        }
        Ok((locks,parent))
    }

    fn names(path:&Path)->Result<Vec<String>,String>{
        let entries=std::fs::read_dir(path).map_err(|e|format!("Cannot list the whole source folder: {e}"))?;
        let mut names=Vec::new();
        for entry in entries{
            let entry=entry.map_err(|e|format!("Incomplete source folder listing: {e}"))?;
            if names.len()>=MAX_TRANSFER_BATCH{return Err("Folder contents copy-in supports at most sixteen files.".into())}
            let name=entry.file_name().into_string().map_err(|_|"A source filename is not fully reviewable.")?;
            if !valid_import_name(&name)||!entry.file_type().map_err(|e|format!("Cannot inspect folder entry: {e}"))?.is_file(){
                return Err("Folder contains a subfolder, link or unsupported filename. Nothing uploaded; choose files individually.".into())
            }
            names.push(name);
        }
        if names.is_empty(){return Err("Folder contents copy-in requires at least one supported file.".into())}
        names.sort();
        Ok(names)
    }

    pub(crate) fn review(path:&Path)->Result<(Self,Vec<ImportSource>),String>{
        let (_locks,parent)=Self::lock_dir(path)?;
        let names=Self::names(path)?;
        let items=names.iter().map(|name|ImportSource::review(&path.join(name))).collect::<Result<Vec<_>,_>>()?;
        ImportSource::validate_batch(&items)?;
        if items.iter().any(|item|item.parent!=parent)||Self::names(path)?!=names{
            return Err("The source folder or its contents changed during review.".into())
        }
        Ok((Self{path:path.to_owned(),parent,names},items))
    }

    pub(crate) fn preserved_name(&self)->Result<String,String>{
        let name=self.path.file_name().and_then(|n|n.to_str()).filter(|n|n.is_ascii()&&valid_leaf(n)&&self.parent.canonical.file_name().and_then(|n|n.to_str())==Some(*n));
        name.map(str::to_owned).ok_or_else(||"Preserving the folder requires an exact ordinary ASCII folder name.".into())
    }

    pub(crate) fn check(&self)->Result<(),String>{
        let (_locks,parent)=Self::lock_dir(&self.path)?;
        if parent!=self.parent||Self::names(&self.path)?!=self.names{
            return Err("The reviewed local folder or its complete file list changed. Review the folder again.".into())
        }
        Ok(())
    }
}

/// A bounded, whole local tree. Preserve every ordinary directory and
/// file, never silently flatten, skip, merge or follow links.
#[derive(Debug,Clone,PartialEq,Eq)]
struct LocalChild{name:String,directory:bool}
#[derive(Debug)]
pub(crate) struct ImportTreeFolder{
    pub(crate) relative:PathBuf,
    path:PathBuf,
    id:QueueDir,
    children:Vec<LocalChild>,
}
#[derive(Debug)]
pub(crate) struct ImportTree{
    pub(crate) path:PathBuf,
    pub(crate) name:String,
    pub(crate) folders:Vec<ImportTreeFolder>,
    pub(crate) size:u64,
}
impl ImportTree{
    fn children(path:&Path)->Result<Vec<LocalChild>,String>{
        let mut children=Vec::new();
        let mut names=HashSet::new();
        for entry in std::fs::read_dir(path).map_err(|e|format!("Cannot list source tree directory: {e}"))?{
            let entry=entry.map_err(|e|format!("Incomplete source directory listing: {e}"))?;
            if children.len()>=MAX_TREE_DIRS+MAX_TRANSFER_BATCH{return Err("Source directory has too many entries.".into())}
            let name=entry.file_name().into_string().map_err(|_|"A source name cannot be reviewed.")?;
            if !name.is_ascii()||!valid_leaf(&name){return Err("Tree transfer requires exact ordinary ASCII names.".into())}
            let kind=entry.file_type().map_err(|e|format!("Cannot inspect source tree entry: {e}"))?;
            if kind.is_symlink()||!kind.is_dir()&&(!kind.is_file()||!valid_import_name(&name)){
                return Err("Source tree contains a link or unsupported item.".into())
            }
            // WPD providers may expose a shortened extensionless label.
            // Refuse conflicts between any sibling full name or stem.
            let key=name.to_ascii_lowercase();
            let stem=Path::new(&key).file_stem().and_then(|n|n.to_str()).filter(|n|valid_leaf(n)).ok_or("Ambiguous source filename stem.")?;
            if !names.insert(key.clone())||stem!=key.as_str()&&!names.insert(stem.to_owned()){
                return Err("Source tree has conflicting sibling names or stems.".into())
            }
            children.push(LocalChild{name,directory:kind.is_dir()});
        }
        children.sort_by(|a,b|a.name.cmp(&b.name));
        Ok(children)
    }
    pub(crate) fn review(path:&Path)->Result<(Self,Vec<ImportSource>),String>{
        let (_root_locks,root)=ImportFolder::lock_dir(path)?;
        let name=path.file_name().and_then(|n|n.to_str()).filter(|n|n.is_ascii()&&valid_leaf(n)&&root.canonical.file_name().and_then(|n|n.to_str())==Some(*n))
            .ok_or("Choose an exact ordinary ASCII folder name.")?.to_owned();
        let mut tree=Self{path:path.to_owned(),name,folders:Vec::new(),size:0};
        let mut items=Vec::new();
        let mut folder_ids=HashSet::new();
        let mut todo=vec![(path.to_owned(),PathBuf::new(),0usize)];
        while let Some((path,relative,depth))=todo.pop(){
            if tree.folders.len()>=MAX_TREE_DIRS||depth>MAX_TREE_DEPTH{return Err("Source tree exceeds sixteen folders or four subfolder levels.".into())}
            let (_locks,id)=ImportFolder::lock_dir(&path)?;
            let expected=if relative.as_os_str().is_empty(){root.canonical.clone()}else{root.canonical.join(&relative)};
            if id.canonical!=expected||id.volume!=root.volume||!folder_ids.insert((id.volume,id.index)){
                return Err("Source directory is aliased, repeated or changed.".into())
            }
            let children=Self::children(&path)?;
            for child in &children{
                let child_path=path.join(&child.name);
                if child.directory{
                    if depth>=MAX_TREE_DEPTH||tree.folders.len()+todo.len()+1>=MAX_TREE_DIRS{return Err("Source tree exceeds the directory or depth limit.".into())}
                    todo.push((child_path,relative.join(&child.name),depth+1));
                }else{
                    if items.len()>=MAX_TRANSFER_BATCH{return Err("Select a tree with at most sixteen files.".into())}
                    let item=ImportSource::review(&child_path)?;
                    if item.parent!=id{return Err("Source file parent changed during tree review.".into())}
                    items.push(item);
                }
            }
            tree.folders.push(ImportTreeFolder{relative,path,id,children});
        }
        tree.size=tree.validate_sources(&items)?;
        tree.check()?;
        Ok((tree,items))
    }
    fn validate_sources(&self,items:&[ImportSource])->Result<u64,String>{
        if items.len()>MAX_TRANSFER_BATCH{return Err("Tree upload supports at most sixteen files.".into())}
        let expected:HashSet<PathBuf>=self.folders.iter().flat_map(|dir|dir.children.iter().filter(|child|!child.directory).map(move |child|dir.path.join(&child.name))).collect();
        if expected.len()!=items.len(){return Err("The reviewed tree file count changed.".into())}
        let mut paths=HashSet::new();
        let mut ids=HashSet::new();
        let mut total=0u64;
        for item in items{
            if !expected.contains(&item.path)||!paths.insert(item.path.clone())||!ids.insert((item.stamp.volume,item.stamp.index))
                ||item.path.file_name().and_then(|n|n.to_str())!=Some(item.name.as_str())||!valid_import_name(&item.name)
                ||item.size!=item.stamp.size||item.size>MAX_IMPORT_DATA{
                return Err("Tree file is duplicated, unsupported or changed.".into())
            }
            let parent=self.folders.iter().find(|dir|item.path.parent()==Some(dir.path.as_path())).ok_or("Missing reviewed tree file parent.")?;
            if item.parent!=parent.id{return Err("Tree file parent identity changed.".into())}
            total=total.checked_add(item.size).filter(|n|*n<=MAX_BATCH_BYTES).ok_or("Source tree exceeds 32 GiB.")?;
        }
        Ok(total)
    }
    pub(crate) fn relative_file(&self,source:&ImportSource)->Result<PathBuf,String>{
        let relative=source.path.strip_prefix(&self.path).map_err(|_|"Reviewed source is outside the tree.")?;
        if !valid_relative(relative){return Err("Source tree relative path is unsafe.".into())}
        Ok(relative.to_owned())
    }
    pub(crate) fn check(&self)->Result<(),String>{
        for dir in &self.folders{
            let (_locks,id)=ImportFolder::lock_dir(&dir.path)?;
            if id!=dir.id||Self::children(&dir.path)?!=dir.children{
                return Err(format!("The reviewed source tree changed at {}. Review again.",dir.path.display()))
            }
        }
        Ok(())
    }
    pub(crate) fn lock_all(&self,items:&[ImportSource],mut checkpoint:impl FnMut()->Result<(),String>)->Result<(Vec<File>,Vec<LockedImport>),String>{
        if self.validate_sources(items)?!=self.size{return Err("Reviewed tree size changed.".into())}
        let mut dirs=Vec::new();
        for dir in &self.folders{
            checkpoint()?;
            let (locks,id)=ImportFolder::lock_dir(&dir.path)?;
            if id!=dir.id{return Err("Reviewed local tree directory changed.".into())}
            dirs.extend(locks);
        }
        let mut files=Vec::with_capacity(items.len());
        for source in items{
            checkpoint()?;
            files.push(source.begin().map_err(|e|format!("{}: {e}",source.path.display()))?);
        }
        self.check()?;
        checkpoint()?;
        Ok((dirs,files))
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
    fn local_tree_review_never_creates_and_refuses_colliding_or_missing_paths(){
        let dir=Scratch::new();
        let dirs=vec![PathBuf::new(),PathBuf::from("Nested")];
        let files=vec![PathBuf::from("top.bin"),PathBuf::from("Nested").join("child.bin")];
        let reviewed=NewLocalTree::review(&dir.0,"Album",&dirs,&files).unwrap();
        assert!(!reviewed.root.exists());
        assert!(NewLocalTree::review(&dir.0,"Album",&dirs,&[PathBuf::from("Other").join("file.bin")]).is_err());
        assert!(NewLocalTree::review(&dir.0,"Album",&dirs,&[PathBuf::from("NESTED")]).is_err());
        assert!(NewLocalTree::review(&dir.0,"Album",&[PathBuf::new(),PathBuf::from("top.bin.winrust-partial")],&[PathBuf::from("top.bin")]).is_err());
        fs::create_dir(&reviewed.root).unwrap();
        assert!(reviewed.begin(||Ok(()),||Ok(())).is_err());
        assert!(NewLocalTree::review(&dir.0,"Album",&dirs,&files).is_err());
    }

    #[test]
    fn local_tree_holds_exact_directories_and_counts_only_published_files(){
        let dir=Scratch::new();
        let dirs=vec![PathBuf::new(),PathBuf::from("Nested")];
        let relative=PathBuf::from("Nested").join("child.bin");
        let reviewed=NewLocalTree::review(&dir.0,"Album",&dirs,&[relative.clone()]).unwrap();
        let tree=reviewed.begin(||Ok(()),||Ok(())).unwrap();
        let path=reviewed.root.join(relative);
        let target=tree.target(&path).unwrap();
        tree.check(&[],None).unwrap();
        let mut stage=target.begin().unwrap();
        stage.file.write_all(b"data").unwrap();
        stage.file.sync_all().unwrap();
        tree.check(&[],Some(&target.partial_path)).unwrap();
        let published=stage.publish(4).unwrap();
        tree.check(&[published],None).unwrap();
        fs::write(reviewed.root.join("unexpected.txt"),b"extra").unwrap();
        assert!(tree.check(&[],None).is_err());
    }

    #[test]
    fn local_tree_cancellation_during_creation_retains_only_completed_directories(){
        let dir=Scratch::new();
        let dirs=vec![PathBuf::new(),PathBuf::from("Nested")];
        let reviewed=NewLocalTree::review(&dir.0,"Album",&dirs,&[PathBuf::from("Nested").join("child.bin")]).unwrap();
        assert!(reviewed.begin(||Ok(()),||Err("stop after directory".into())).is_err());
        assert!(reviewed.root.is_dir());
        assert!(!reviewed.root.join("Nested").exists());
        assert_eq!(fs::read_dir(&reviewed.root).unwrap().count(),0);
    }

    #[test]
    fn nested_upload_reviews_all_paths_and_locks_whole_source_tree(){
        let dir=Scratch::new();
        fs::create_dir(dir.0.join("Nested")).unwrap();
        fs::write(dir.0.join("top.txt"),b"abc").unwrap();
        fs::write(dir.0.join("Nested").join("child.bin"),b"defg").unwrap();
        let (tree,items)=ImportTree::review(&dir.0).unwrap();
        assert_eq!(tree.size,7);
        assert_eq!(tree.folders.len(),2);
        assert_eq!(items.len(),2);
        assert!(items.iter().any(|item|tree.relative_file(item).unwrap()==PathBuf::from("Nested").join("child.bin")));
        assert!(items.iter().any(|item|tree.relative_file(item).unwrap()==PathBuf::from("top.txt")));
        let (_dirs,locked)=tree.lock_all(&items,||Ok(())).unwrap();
        assert_eq!(locked.len(),2);
        assert!(fs::write(dir.0.join("Nested").join("child.bin"),b"changed").is_err());
        tree.check().unwrap();
        fs::write(dir.0.join("Nested").join("extra.txt"),b"new").unwrap();
        assert!(tree.check().is_err());
    }

    #[test]
    fn nested_upload_accepts_empty_but_refuses_unsupported_sibling_stems_and_hardlink_identity(){
        let dir=Scratch::new();
        let nested=dir.0.join("Nested");
        fs::create_dir(&nested).unwrap();
        fs::write(dir.0.join("top.txt"),b"one").unwrap();
        let (tree,items)=ImportTree::review(&dir.0).unwrap();
        assert_eq!(items.len(),1);assert_eq!(tree.folders.len(),2);
        fs::write(nested.join("child.exe"),b"unsupported").unwrap();
        assert!(ImportTree::review(&dir.0).is_err());
        fs::remove_file(nested.join("child.exe")).unwrap();
        fs::write(nested.join("child.bin"),b"two").unwrap();
        assert!(ImportTree::review(&dir.0).is_ok());
        fs::write(dir.0.join("Nested.txt"),b"collision").unwrap();
        assert!(ImportTree::review(&dir.0).is_err());
        fs::remove_file(dir.0.join("Nested.txt")).unwrap();
        fs::hard_link(dir.0.join("top.txt"),nested.join("alias.txt")).unwrap();
        assert!(ImportTree::review(&dir.0).is_err());
    }

    #[test]
    fn fileless_tree_reviews_and_creates_exact_empty_directories(){
        let dir=Scratch::new();
        let dirs=vec![PathBuf::new(),PathBuf::from("Nested"),PathBuf::from("Nested").join("Empty")];
        let plan=NewLocalTree::review(&dir.0,"Album",&dirs,&[]).unwrap();
        assert!(!plan.root.exists());
        let local=plan.begin(||Ok(()),||Ok(())).unwrap();
        local.check(&[],None).unwrap();
        assert!(plan.root.join("Nested").join("Empty").is_dir());
        assert_eq!(fs::read_dir(plan.root.join("Nested").join("Empty")).unwrap().count(),0);
        fs::write(plan.root.join("Nested").join("Empty").join("unexpected.txt"),b"late").unwrap();
        assert!(local.check(&[],None).is_err());
    }

    #[test]
    fn empty_local_tree_locks_every_reviewed_directory_and_rechecks_new_entries(){
        let dir=Scratch::new();
        let root=dir.0.join("OnlyFolders");
        fs::create_dir(&root).unwrap();
        let (single,items)=ImportTree::review(&root).unwrap();
        assert_eq!(single.folders.len(),1);assert_eq!(single.size,0);assert!(items.is_empty());
        fs::create_dir(root.join("Empty")).unwrap();
        assert!(single.check().is_err());
        let (tree,items)=ImportTree::review(&root).unwrap();
        assert!(items.is_empty());assert_eq!(tree.folders.len(),2);
        let (dirs,files)=tree.lock_all(&items,||Ok(())).unwrap();
        assert!(!dirs.is_empty()&&files.is_empty());tree.check().unwrap();
        fs::write(root.join("Empty").join("late.txt"),b"late").unwrap();
        assert!(tree.check().is_err());
    }

    #[test]
    fn nested_upload_refuses_excess_depth_and_stale_source_before_locking(){
        let dir=Scratch::new();
        fs::create_dir(dir.0.join("Nested")).unwrap();
        fs::write(dir.0.join("Nested").join("child.bin"),b"data").unwrap();
        let (tree,items)=ImportTree::review(&dir.0).unwrap();
        fs::write(dir.0.join("extra.txt"),b"new").unwrap();
        assert!(tree.lock_all(&items,||Ok(())).is_err());
        let mut path=dir.0.join("Nested");
        for i in 0..MAX_TREE_DEPTH{path=path.join(format!("deep{i}"));fs::create_dir(&path).unwrap();}
        fs::write(path.join("child.bin"),b"data").unwrap();
        assert!(ImportTree::review(&dir.0).is_err());
    }

    #[test]
    fn import_extension_picker_and_worker_admission_match(){
        for ext in IMPORT_EXTENSIONS{
            assert!(valid_import_name(&format!("File.{}",ext.to_ascii_uppercase())),"{ext}");
        }
        assert_eq!(IMPORT_EXTENSIONS.len(),22);
        assert!(ImportFormat::from_name("x.mp3.exe").is_none());
        assert!(ImportFormat::from_name("x.jpg:ads").is_none());
    }

    #[test]
    fn media_and_generic_signatures_are_narrow_and_deterministic(){
        for (name,header,expected) in [
            ("x.jpg",&b"\xff\xd8\xff\xe0\x00\x10JFIF\0"[..],ImportFormat::Jfif),
            ("x.jpeg",&b"\xff\xd8\xff\xe1\x00\x10Exif\0\0"[..],ImportFormat::Jpeg),
            ("x.png",&b"\x89PNG\r\n\x1a\n"[..],ImportFormat::Png),
            ("x.gif",&b"GIF89a"[..],ImportFormat::Gif),
            ("x.bmp",&b"BM"[..],ImportFormat::Bmp),
            ("x.tiff",&b"MM\0*"[..],ImportFormat::Tiff),
            ("x.mp3",&b"\xff\xfb\x90\x00"[..],ImportFormat::Mp3),
            ("x.wav",&b"RIFF\x00\x00\x00\x00WAVE"[..],ImportFormat::Wav),
            ("x.flac",&b"fLaC"[..],ImportFormat::Flac),
            ("x.mp4",&b"\0\0\0\x18ftypisom\0\0\0\0"[..],ImportFormat::Mp4),
            ("x.avi",&b"RIFF\0\0\0\0AVI "[..],ImportFormat::Avi),
            ("x.pdf",&b"%PDF-1.7"[..],ImportFormat::Pdf),
            ("x.zip",&b"PK\x05\x06"[..],ImportFormat::Zip),
            ("x.7z",&b"7z\xbc\xaf\x27\x1c"[..],ImportFormat::SevenZip),
            ("x.gz",&b"\x1f\x8b\x08"[..],ImportFormat::Gzip),
            ("x.docx",&b"PK\x03\x04"[..],ImportFormat::OfficeZip),
            ("x.xlsx",&b"PK\x03\x04"[..],ImportFormat::OfficeZip),
            ("x.pptx",&b"PK\x03\x04"[..],ImportFormat::OfficeZip),
            ("x.webp",&b"RIFF\0\0\0\0WEBP"[..],ImportFormat::Webp),
        ]{
            let format=ImportFormat::from_name(name).unwrap();
            assert_eq!(format.checked(header),Some(expected),"{name}");
            assert_eq!(format.checked(b"wrong"),None,"{name}");
            assert_eq!(format.checked(b""),None,"{name}");
        }
        assert_eq!(ImportFormat::Mp4.checked(b"\0\0\0\x18ftypheic\0\0\0\0"),None);
        assert_eq!(ImportFormat::Mp3.checked(b"\xff\xf1\x90\0"),None); // AAC, not MP3
        assert_eq!(ImportFormat::Binary.checked(b""),Some(ImportFormat::Binary));
        assert_eq!(ImportFormat::Text.checked(b"any bytes"),Some(ImportFormat::Text));
    }

    #[test]
    fn header_review_rewinds_locked_source_and_refuses_mismatched_extension(){
        let dir=Scratch::new();
        let path=dir.0.join("image.png");
        let fixture=b"\x89PNG\r\n\x1a\nsample data (signature fixture, not a decoded picture)";
        fs::write(&path,fixture).unwrap();
        let review=ImportSource::review(&path).unwrap();
        assert_eq!(review.format,ImportFormat::Png);
        let mut locked=review.begin().unwrap();
        let mut bytes=Vec::new();
        locked.file.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes.as_slice(),fixture);
        drop(locked);
        fs::write(&path,b"not a PNG").unwrap();
        assert!(ImportSource::review(&path).is_err());
        assert!(review.begin().is_err());
    }

    #[test]
    fn batch_upload_rejects_ambiguous_names_duplicate_identity_and_foreign_parent(){
        let dir=Scratch::new();
        let a=dir.0.join("one.txt");fs::write(&a,b"a").unwrap();
        let b=dir.0.join("two.bin");fs::write(&b,b"bb").unwrap();
        let same=dir.0.join("one.bin");fs::write(&same,b"other").unwrap();
        let c=dir.0.join("third.bin");fs::write(&c,b"c").unwrap();
        let other=dir.0.join("other");fs::create_dir(&other).unwrap();
        let foreign=other.join("three.txt");fs::write(&foreign,b"c").unwrap();
        let review=|path:&Path|ImportSource::review(path).unwrap();
        assert_eq!(ImportSource::validate_batch(&[review(&a),review(&b)]).unwrap(),3);
        assert!(ImportSource::validate_batch(&[review(&a),review(&a)]).is_err());
        assert!(ImportSource::validate_batch(&[review(&a),review(&same)]).is_err());
        assert!(ImportSource::validate_batch(&[review(&a),review(&foreign)]).is_err());
        assert!(ImportSource::validate_batch(&[]).is_err());
        // Sparse-looking size fixtures are logical validation only; do not
        // create huge files on the test runner.
        let mut first=review(&a);first.size=MAX_IMPORT_DATA;first.stamp.size=MAX_IMPORT_DATA;
        let mut second=review(&b);second.size=MAX_IMPORT_DATA;second.stamp.size=MAX_IMPORT_DATA;
        let third=review(&c);
        assert!(ImportSource::validate_batch(&[first,second,third]).is_err());
    }

    #[test]
    fn batch_upload_locks_all_sources_and_drops_earlier_locks_on_refusal(){
        let dir=Scratch::new();
        let a=dir.0.join("a.txt");let b=dir.0.join("b.bin");
        fs::write(&a,b"first").unwrap();fs::write(&b,b"second").unwrap();
        let reviews=[ImportSource::review(&a).unwrap(),ImportSource::review(&b).unwrap()];
        let held=ImportSource::lock_batch(&reviews,||Ok(())).unwrap();
        assert_eq!(held.len(),2);
        assert!(fs::write(&a,b"external").is_err());
        assert!(fs::write(&b,b"external").is_err());
        drop(held);
        fs::write(&b,b"changed length").unwrap();
        assert!(ImportSource::lock_batch(&reviews,||Ok(())).is_err());
        assert_eq!(fs::read(&a).unwrap().as_slice(),b"first");
        // A failed second lock releases the first, rather than leaving the
        // application or user's files locked.
        fs::write(&a,b"available again").unwrap();
        let fresh=[ImportSource::review(&a).unwrap(),ImportSource::review(&b).unwrap()];
        let mut calls=0;
        assert!(ImportSource::lock_batch(&fresh,||{calls+=1;if calls==2{Err("canceled".into())}else{Ok(())}}).is_err());
        assert!(fs::write(&a,b"not locked").is_ok());
    }

    #[test]
    fn flat_upload_reviews_every_child_and_refuses_unsupported_or_nested_entries(){
        let dir=Scratch::new();
        assert!(ImportFolder::review(&dir.0).is_err());
        fs::write(dir.0.join("b.bin"),b"bb").unwrap();
        fs::write(dir.0.join("a.txt"),b"a").unwrap();
        let (folder,items)=ImportFolder::review(&dir.0).unwrap();
        assert_eq!(folder.names,vec!["a.txt".to_owned(),"b.bin".to_owned()]);
        assert_eq!(folder.preserved_name().unwrap(),dir.0.file_name().unwrap().to_str().unwrap());
        assert_eq!(ImportSource::validate_batch(&items).unwrap(),3);
        folder.check().unwrap();
        let nested=dir.0.join("nested.txt");fs::create_dir(&nested).unwrap();
        assert!(ImportFolder::review(&dir.0).is_err());
        fs::remove_dir(&nested).unwrap();
        let unsupported=dir.0.join("hidden.exe");fs::write(&unsupported,b"data").unwrap();
        assert!(ImportFolder::review(&dir.0).is_err());
        fs::remove_file(&unsupported).unwrap();
        let conflict=dir.0.join("a.bin");fs::write(&conflict,b"data").unwrap();
        assert!(ImportFolder::review(&dir.0).is_err());
        fs::remove_file(&conflict).unwrap();
        let bad_header=dir.0.join("wrong.jpg");fs::write(&bad_header,b"not jpeg").unwrap();
        assert!(ImportFolder::review(&dir.0).is_err());
        fs::remove_file(&bad_header).unwrap();
        for i in 0..MAX_TRANSFER_BATCH-2{fs::write(dir.0.join(format!("extra{i}.txt")),b"extra").unwrap();}
        assert_eq!(ImportFolder::review(&dir.0).unwrap().1.len(),MAX_TRANSFER_BATCH);
        fs::write(dir.0.join("excess.txt"),b"extra").unwrap();
        assert!(ImportFolder::review(&dir.0).is_err());
    }

    #[test]
    fn flat_upload_rechecks_exact_manifest_while_all_files_are_locked(){
        let dir=Scratch::new();
        let selected=dir.0.join("chosen");fs::create_dir(&selected).unwrap();
        let a=selected.join("a.txt");let b=selected.join("b.bin");
        fs::write(&a,b"a").unwrap();fs::write(&b,b"bb").unwrap();
        let (folder,items)=ImportFolder::review(&selected).unwrap();
        let locked=ImportSource::lock_batch(&items,||Ok(())).unwrap();
        folder.check().unwrap();
        assert!(fs::write(&a,b"changed").is_err());
        let extra=selected.join("extra.txt");fs::write(&extra,b"new").unwrap();
        assert!(folder.check().is_err());
        fs::remove_file(&extra).unwrap();folder.check().unwrap();
        drop(locked);
        fs::rename(&b,dir.0.join("retained.bin")).unwrap();
        assert!(folder.check().is_err());
        fs::write(&b,b"bb").unwrap();
        // Same name and data do not substitute for a different file identity.
        assert!(ImportSource::lock_batch(&items,||Ok(())).is_err());
        fs::rename(&selected,dir.0.join("old")).unwrap();
        fs::create_dir(&selected).unwrap();
        fs::write(&a,b"a").unwrap();fs::write(&b,b"bb").unwrap();
        assert!(folder.check().is_err());
    }

    #[test]
    fn upload_review_refuses_unsupported_names_and_stale_source(){
        assert!(valid_import_name("notes.TXT"));
        assert!(valid_import_name("data.bin"));
        for bad in ["a.exe","a.unknown","旅行.txt","a.txt:stream","CON.txt","a\\b.txt"]{assert!(!valid_import_name(bad));}
        let dir=Scratch::new();
        let path=dir.0.join("data.bin");fs::write(&path,b"old").unwrap();
        let source=ImportSource::review(&path).unwrap();
        assert_eq!(source.size,3);
        assert!(source.begin().is_ok());
        fs::write(&path,b"changed").unwrap();
        assert!(source.begin().is_err());
        assert_eq!(fs::read(&path).unwrap().as_slice(),b"changed");
    }

    #[test]
    fn upload_review_refuses_replaced_parent_and_additional_stream(){
        let dir=Scratch::new();
        let parent=dir.0.join("chosen");fs::create_dir(&parent).unwrap();
        let path=parent.join("data.txt");fs::write(&path,b"source").unwrap();
        let source=ImportSource::review(&path).unwrap();
        fs::rename(&parent,dir.0.join("old")).unwrap();fs::create_dir(&parent).unwrap();
        fs::write(&path,b"source").unwrap();
        assert!(source.begin().is_err());
        let stream=parent.join("data.txt:Other");fs::write(&stream,b"extra").unwrap();
        assert!(ImportSource::review(&path).is_err());
        assert_eq!(fs::read(&path).unwrap().as_slice(),b"source");
    }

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
    fn batch_destination_preflight_does_not_create_or_replace_anything(){
        let dir=Scratch::new();
        let first=Target::review(&dir.0,"one.bin").unwrap();
        let second=Target::review(&dir.0,"two.bin").unwrap();
        assert!(first.same_parent(&second));
        first.preflight().unwrap();second.preflight().unwrap();
        assert!(!first.final_path.exists()&&!first.partial_path.exists());
        assert!(!second.final_path.exists()&&!second.partial_path.exists());
        fs::write(&second.partial_path,b"existing").unwrap();
        assert!(second.preflight().is_err());
        assert!(!first.final_path.exists()&&!first.partial_path.exists());
        assert_eq!(fs::read(&second.partial_path).unwrap().as_slice(),b"existing");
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
