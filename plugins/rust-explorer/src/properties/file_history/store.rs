//! Read-only direct File History data-store candidates; not catalog results.
use super::super::versions;
use std::{fs::{File,OpenOptions},io::Read,os::windows::fs::OpenOptionsExt,path::{Path,PathBuf},time::{Duration,Instant}};
use windows::{Data::Xml::Dom::{XmlDocument,XmlLoadSettings},core::HSTRING,Win32::{
    System::{Com::CoTaskMemFree,WinRT::{RoInitialize,RoUninitialize,RO_INIT_MULTITHREADED}},
    UI::Shell::{SHGetKnownFolderPath,FOLDERID_LocalAppData,KF_FLAG_DONT_VERIFY},
}};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS,FILE_FLAG_OPEN_REPARSE_POINT,FILE_READ_ATTRIBUTES,FILE_SHARE_READ,GetDriveTypeW};
const XML_MAX:usize=1024*1024;
const ENTRY_MAX:usize=16_384;
const MATCH_MAX:usize=256;
const SCAN_LIMIT:Duration=Duration::from_secs(8);
const UNSUPPORTED:u32=0x4000|0x1000|0x0040_0000;
struct Runtime;
impl Runtime{
    fn init()->Result<Self,String>{unsafe{RoInitialize(RO_INIT_MULTITHREADED)}.map_err(|e|format!("XML runtime unavailable: {}",e.code()))?;Ok(Self)}
}
impl Drop for Runtime{fn drop(&mut self){unsafe{RoUninitialize()}}}

#[derive(Clone,Debug,PartialEq,Eq)]
struct Config{user:String,computer:String,id:String,drive:u8,volume:String,store:String}
fn guid(s:&str)->Option<String>{
    let s=if s.starts_with('{'){s.strip_prefix('{')?.strip_suffix('}')?}else{s};
    let b=s.as_bytes();
    if b.len()!=36||!b.iter().enumerate().all(|(i,c)|if matches!(i,8|13|18|23){*c==b'-'}else{c.is_ascii_hexdigit()}){return None}
    Some(s.to_ascii_lowercase())
}
fn volume(s:&str)->Option<String>{
    let tail=s.trim_end_matches('\\').strip_prefix(r"\\?\Volume")?;
    if !tail.starts_with('{')||!tail.ends_with('}'){return None}
    Some(format!(r"\\?\Volume{{{}}}",guid(tail)?))
}
fn drive(s:&str)->Option<u8>{
    let b=s.as_bytes();
    if !(b.len()==2||b.len()==3&&b[2]==b'\\')||b[1]!=b':'||!b[0].is_ascii_alphabetic(){return None}
    Some(b[0].to_ascii_uppercase())
}
fn component(s:&str)->bool{!s.contains('\u{fffd}')&&versions::valid_component(s)}
fn valid_store(user:&str,pc:&str,s:&str)->bool{component(user)&&component(pc)&&s==format!("{user}\\{pc}\\Data")}
fn disk_root(d:u8)->PathBuf{PathBuf::from(format!("{}:\\",d as char))}
fn local_drive(d:u8)->bool{
    let w=winrust_common::wide(&format!("{}:\\",d as char));
    matches!(unsafe{GetDriveTypeW(w.as_ptr())},2|3)
}
fn local_path(p:&Path)->bool{
    let Some(s)=p.to_str()else{return false};
    let Some(root)=s.get(..3)else{return false};
    if !root.ends_with('\\'){return false}
    let Some(d)=drive(root)else{return false};
    let tail=&s[3..];
    (tail.is_empty()||tail.split('\\').all(component))&&local_drive(d)
}
fn same_dos(f:&File,p:&Path)->bool{
    let Ok(canonical)=versions::final_path(f,0)else{return false};
    let Some(actual)=canonical.strip_prefix(r"\\?\")else{return false};
    p.to_str().is_some_and(|s|actual.trim_end_matches('\\').eq_ignore_ascii_case(s.trim_end_matches('\\')))
}
/// Hold all ordinary directories and config files without write/delete sharing.
/// An unverified canonical path, followed link or inaccessible file is refused.
fn checked_open(p:&Path,dir:bool,read:bool)->Result<(File,versions::Stamp),String>{
    if !local_path(p){return Err("Ordinary local fixed/removable drive required.".into())}
    let mut opt=OpenOptions::new();
    if read{opt.read(true);}else{opt.access_mode(FILE_READ_ATTRIBUTES);}
    let f=opt.share_mode(FILE_SHARE_READ).custom_flags(FILE_FLAG_BACKUP_SEMANTICS|FILE_FLAG_OPEN_REPARSE_POINT).open(p)
        .map_err(|e|format!("Backup path unavailable: {e}"))?;
    let st=versions::stamp(&f)?;
    if st.dir()!=dir||st.attrs&UNSUPPORTED!=0||!same_dos(&f,p){return Err("Path type, attributes or canonical location cannot be verified.".into())}
    Ok((f,st))
}
fn directories(p:&Path)->Result<Vec<File>,String>{
    if !local_path(p){return Err("Ordinary local drive path required.".into())}
    let mut locks=Vec::new();
    let chain:Vec<_>=p.ancestors().filter(|p|p.is_absolute()).collect();
    for q in chain.into_iter().rev(){locks.push(checked_open(q,true,false)?.0);}
    Ok(locks)
}
fn known_config()->Result<PathBuf,String>{
    unsafe{
        let p=SHGetKnownFolderPath(&FOLDERID_LocalAppData,KF_FLAG_DONT_VERIFY,None)
            .map_err(|e|format!("Current user configuration folder unavailable: {}",e.code()))?;
        if p.is_null(){return Err("Current user configuration folder unavailable.".into())}
        let path=p.to_string();CoTaskMemFree(Some(p.0.cast()));
        Ok(PathBuf::from(path.map_err(|_|"Invalid configuration path.")?).join(r"Microsoft\Windows\FileHistory\Configuration"))
    }
}
fn decode_xml(bytes:&[u8])->Result<String,String>{
    if let Some(b)=bytes.strip_prefix(&[0xff,0xfe]).or_else(||bytes.strip_prefix(&[0xfe,0xff])){
        if b.len()%2!=0{return Err("Invalid XML encoding.".into())}
        let le=bytes.starts_with(&[0xff,0xfe]);
        let w:Vec<u16>=b.chunks_exact(2).map(|p|if le{u16::from_le_bytes([p[0],p[1]])}else{u16::from_be_bytes([p[0],p[1]])}).collect();
        return String::from_utf16(&w).map_err(|_|"Invalid XML encoding.".into())
    }
    String::from_utf8(bytes.strip_prefix(&[0xef,0xbb,0xbf]).unwrap_or(bytes).to_vec()).map_err(|_|"Invalid XML encoding.".into())
}
fn xml_field(doc:&XmlDocument,path:&str)->Result<String,String>{
    let nodes=doc.SelectNodes(&HSTRING::from(path)).map_err(|_|"Cannot query configuration field.")?;
    if nodes.Length().map_err(|_|"Cannot count configuration fields.")?!=1{return Err(format!("Missing or ambiguous configuration field: {path}"))}
    let node=nodes.Item(0).map_err(|_|"Cannot read configuration field.")?;
    if node.SelectNodes(&HSTRING::from("*")).map_err(|_|"Cannot validate configuration field.")?.Length().map_err(|_|"Cannot validate configuration field.")?!=0{return Err("Unexpected nested configuration field.".into())}
    let s=node.InnerText().map_err(|_|"Cannot read configuration field.")?.to_string();
    if s.is_empty()||s.contains('\u{fffd}')||s.chars().any(char::is_control){return Err("Invalid configuration value.".into())}
    Ok(s)
}
fn parse_config(xml:&str)->Result<Config,String>{
    let settings=XmlLoadSettings::new().map_err(|_|"Cannot initialize XML settings.")?;
    settings.SetProhibitDtd(true).map_err(|_|"Cannot prohibit DTDs.")?;
    settings.SetResolveExternals(false).map_err(|_|"Cannot disable external XML resolution.")?;
    settings.SetValidateOnParse(false).map_err(|_|"Cannot disable XML validation.")?;
    settings.SetMaxElementDepth(24).map_err(|_|"Cannot bound XML depth.")?;
    let doc=XmlDocument::new().map_err(|_|"Cannot create XML parser.")?;
    doc.LoadXmlWithSettings(&HSTRING::from(xml),&settings).map_err(|_|"Invalid or unsupported File History XML.")?;
    let field=|name:&str|xml_field(&doc,&format!("/DataProtectionUserConfig[@SchemaVersion='1']/{name}"));
    let user=field("UserName")?;let computer=field("PCName")?;
    let id=guid(&field("UserId")?).ok_or("Unsupported File History user ID.")?;
    let drive=drive(&field("Target/TargetUrl")?).ok_or("Local backup target required.")?;
    let volume=volume(&field("Target/TargetVolumePath")?).ok_or("Missing or unsupported backup volume identity.")?;
    let store=field("Target/TargetBackupStorePath")?;
    if !valid_store(&user,&computer,&store){return Err("Backup store does not match current user and computer configuration.".into())}
    if field("Target/TargetConfigPath1")?!=format!("{user}\\{computer}\\Configuration\\Config1.xml")
        ||field("Target/TargetConfigPath2")?!=format!("{user}\\{computer}\\Configuration\\Config2.xml"){return Err("Configuration-copy paths disagree with backup store.".into())}
    Ok(Config{user,computer,id,drive,volume,store})
}
fn read_config(p:&Path)->Result<(Config,File),String>{
    let(mut f,st)=checked_open(p,false,true)?;
    if st.bytes>XML_MAX as u64{return Err("File History config exceeds read limit.".into())}
    let mut bytes=Vec::with_capacity(st.bytes as usize);
    (&mut f).take((XML_MAX+1)as u64).read_to_end(&mut bytes).map_err(|_|"Cannot read File History configuration.")?;
    if bytes.len()!=st.bytes as usize||bytes.len()>XML_MAX||versions::stamp(&f)?!=st{return Err("File History configuration changed during read.".into())}
    Ok((parse_config(&decode_xml(&bytes)?)?,f))
}
fn pair(dir:&Path)->Result<(Config,Vec<File>),String>{
    let mut locks=directories(dir)?;
    let(a,f1)=read_config(&dir.join("Config1.xml"))?;
    let(b,f2)=read_config(&dir.join("Config2.xml"))?;
    if a!=b{return Err("The two File History configuration copies disagree.".into())}
    locks.extend([f1,f2]);Ok((a,locks))
}
fn same_dataset(a:&Config,b:&Config)->bool{
    a.id==b.id&&a.user==b.user&&a.computer==b.computer&&a.volume==b.volume&&a.store==b.store
}
fn candidate_date(original:&str,saved:&str)->Option<(u64,String)>{
    if !component(original)||!component(saved){return None}
    let orig=Path::new(original);let stem=orig.file_stem()?.to_str()?;
    let ext=orig.extension().map(|e|e.to_str()).unwrap_or(Some(""))?;
    let suffix=if ext.is_empty(){String::new()}else{format!(".{ext}")};
    let tail=saved.strip_prefix(stem)?.strip_suffix(suffix.as_str())?;
    let stamp=if let Some(s)=tail.strip_prefix(" ("){s.strip_suffix(')')?}else{tail.strip_prefix(" {")?.strip_suffix('}')?};
    let b=stamp.as_bytes();
    if b.len()!=23||&b[19..]!=b" UTC"||b[4]!=b'_'||b[7]!=b'_'||b[10]!=b' '||b[13]!=b'_'||b[16]!=b'_'
        ||b[..19].iter().enumerate().any(|(i,c)|!matches!(i,4|7|10|13|16)&&!c.is_ascii_digit()){return None}
    let d=stamp[..19].replace(['_',' '],"");
    versions::dmtf(&format!("{d}.000000+000"))
}
#[derive(Clone,Debug)]
pub(super) struct Candidate{pub(super) date:String,pub(super) path:PathBuf,pub(super) bytes:u64,ticks:u64,stamp:versions::Stamp}
#[derive(Clone,Debug)]
struct Context{live:versions::Target,config:Config,parent:PathBuf,directory:versions::Stamp,ntfs:bool}
#[derive(Debug)]
struct Dataset{context:Context,_locks:Vec<File>}
#[derive(Debug)]
pub(super) struct Listing{pub(super) candidates:Vec<Candidate>,pub(super) partial:bool,pub(super) unreadable:usize,context:Option<Context>}
impl Listing{
    pub(super) fn summary(&self)->String{
        format!("{} direct match(es){}{}; catalog unverified",self.candidates.len(),if self.partial{" · partial"}else{""},
            if self.unreadable>0{format!(" · {} unavailable",self.unreadable)}else{String::new()})
    }
    pub(super) fn can_copy(&self,i:usize)->bool{
        self.context.as_ref().is_some_and(|c|c.ntfs)&&self.candidates.get(i).is_some_and(|c|c.bytes<=versions::MAX_EXPORT)
    }
    pub(super) fn review(&self,i:usize)->Option<Review>{
        if !self.can_copy(i){return None}
        Some(Review{context:self.context.as_ref()?.clone(),candidate:self.candidates.get(i)?.clone()})
    }
}
// The UI freezes the exact selected candidate and dataset, not a row index.
// Only a new guarded copy is permitted, never an in-place restoration.
#[derive(Clone,Debug)]
pub(in crate::properties) struct Review{context:Context,candidate:Candidate}
impl Review{
    pub(in crate::properties) fn date(&self)->String{self.candidate.date.clone()}
    pub(in crate::properties) fn size(&self)->String{crate::properties::bytes(self.candidate.bytes)}
    pub(in crate::properties) fn target(&self)->&Path{&self.context.live.path}
    pub(in crate::properties) fn source(&self)->&Path{&self.candidate.path}
    pub(in crate::properties) fn suggested_name(&self)->String{
        let date=self.candidate.date[..19].replace(['-',':',' '],"");
        let path=self.target();
        let stem=path.file_stem().and_then(|s|s.to_str()).unwrap_or("File");
        let ext=path.extension().and_then(|s|s.to_str()).filter(|s|s.encode_utf16().count()<=24).map_or(String::new(),|s|format!(".{s}"));
        let name=format!("{stem}.history-{date}{ext}");
        if versions::valid_name(&name){name}else{format!("History-version-{date}")}
    }
}
fn scan_directory(dir:&Path,original:&str)->Result<Listing,String>{
    let _lock=directories(dir)?;
    let mut result=Listing{candidates:Vec::new(),partial:false,unreadable:0,context:None};
    let start=Instant::now();
    for(i,e)in std::fs::read_dir(dir).map_err(|e|format!("Mapped folder unavailable: {e}"))?.enumerate(){
        if i>=ENTRY_MAX||start.elapsed()>SCAN_LIMIT||result.candidates.len()>=MATCH_MAX{result.partial=true;break}
        let e=match e{Ok(e)=>e,Err(_)=>{result.unreadable+=1;result.partial=true;continue}};
        let name=e.file_name();let Some(name)=name.to_str()else{result.partial=true;continue};
        let Some((ticks,date))=candidate_date(original,name)else{continue};
        let path=dir.join(name);
        match checked_open(&path,false,false){
            Ok((_f,st))=>result.candidates.push(Candidate{date,path,bytes:st.bytes,ticks,stamp:st}),
            Err(_)=>{result.unreadable+=1;result.partial=true},
        }
    }
    result.candidates.sort_by(|a,b|b.ticks.cmp(&a.ticks).then(a.path.cmp(&b.path)));Ok(result)
}
fn dataset(path:&Path,configured_url:&str)->Result<Dataset,String>{
    let api_drive=drive(configured_url).ok_or("Only a configured local drive is supported.")?;
    if !local_drive(api_drive){return Err("Configured backup drive is not connected as a local fixed/removable drive.".into())}
    let _rt=Runtime::init()?;
    let(live,live_file,mut locks)=versions::target(path)?;
    if live.stamp.dir(){return Err("Directory versions require the File History catalog.".into())}
    let source_drive=live.path.to_str().and_then(|s|s.get(..3)).and_then(drive).ok_or("Cannot resolve source drive.")?;
    if source_drive==api_drive{return Err("Selected file is on the backup drive itself.".into())}
    let(local,local_locks)=pair(&known_config()?)?;
    if local.drive!=api_drive{return Err("File History API and local configuration disagree about the target.".into())}
    let root=disk_root(api_drive);
    let(root_lock,_)=checked_open(&root,true,false)?;
    if volume(&versions::final_path(&root_lock,1)?).as_deref()!=Some(local.volume.as_str()){return Err("Connected backup drive does not match configured volume identity.".into())}
    if volume(&live.volume).as_deref()==Some(local.volume.as_str()){return Err("Backup and selected file are on the same volume.".into())}
    let ntfs=versions::ntfs(&root_lock);
    let dataset=root.join("FileHistory").join(&local.user).join(&local.computer);
    let(backup,backup_locks)=pair(&dataset.join("Configuration"))?;
    if !same_dataset(&local,&backup){return Err("Backup configuration belongs to a different dataset.".into())}
    let mut parent=dataset.join("Data").join((source_drive as char).to_string());
    let(_,parents)=live.parts.split_last().ok_or("No ordinary file to look up.")?;
    for part in parents{parent.push(part);}
    let parent_locks=directories(&parent)?;
    let directory=versions::stamp(parent_locks.last().ok_or("Missing data directory handle.")?)?;
    locks.push(live_file);locks.extend(local_locks);locks.push(root_lock);locks.extend(backup_locks);locks.extend(parent_locks);
    Ok(Dataset{context:Context{live,config:local,parent,directory,ntfs},_locks:locks})
}
pub(super) fn inspect(path:&Path,configured_url:&str)->Result<Listing,String>{
    let locked=dataset(path,configured_url)?;
    let original=locked.context.live.parts.last().ok_or("No ordinary file to look up.")?;
    let mut listing=scan_directory(&locked.context.parent,original)?;
    listing.context=Some(locked.context.clone());Ok(listing)
}
fn same_context(a:&Context,b:&Context)->bool{
    a.ntfs&&b.ntfs&&versions::same_target(&a.live,&b.live)&&a.config==b.config&&a.parent==b.parent&&a.directory.same_object(&b.directory)
}
pub(super) fn export(path:&Path,configured_url:&str,review:&Review,name:&str)->Result<String,String>{
    if !versions::valid_name(name)||review.candidate.bytes>versions::MAX_EXPORT{return Err("Invalid new name or unsupported backup size.".into())}
    // Reopen the live item, both config pairs, volume and exact mapped
    // directory, holding all checked handles until publication finishes.
    let locked=dataset(path,configured_url)?;
    if !same_context(&review.context,&locked.context){return Err("Live item or backup dataset changed. Refresh Previous Versions.".into())}
    let live=&locked.context.live;
    let original=live.parts.last().ok_or("No ordinary file to look up.")?;
    if original.eq_ignore_ascii_case(name){return Err("Choose a different name; the original is never overwritten.".into())}
    let candidate=&review.candidate;
    let saved=candidate.path.file_name().and_then(|s|s.to_str()).ok_or("Invalid reviewed backup name.")?;
    if candidate.path.parent()!=Some(locked.context.parent.as_path())||candidate_date(original,saved).as_ref().is_none_or(|(ticks,date)|*ticks!=candidate.ticks||date!=&candidate.date){
        return Err("Reviewed backup no longer matches the selected file.".into())
    }
    let(mut source,st)=checked_open(&candidate.path,false,true)?;
    if st!=candidate.stamp{return Err("Reviewed backup file changed. Refresh Previous Versions.".into())}
    let destination=live.path.parent().ok_or("Missing output folder.")?.join(name);
    versions::verified_copy(&mut source,&st,&destination)
}
#[cfg(test)]
mod tests{
    use super::*;
    fn sample()->String{r#"<?xml version="1.0" encoding="UTF-8"?>
<DataProtectionUserConfig SchemaVersion="1">
<UserName>Tester &amp; QA</UserName><PCName>BOX</PCName><UserId>98f03193-0000-0000-0000-100000000000</UserId>
<Target><TargetUrl>E:</TargetUrl><TargetVolumePath>\\?\Volume{98f03193-0000-0000-0000-100000000000}</TargetVolumePath>
<TargetConfigPath1>Tester &amp; QA\BOX\Configuration\Config1.xml</TargetConfigPath1>
<TargetConfigPath2>Tester &amp; QA\BOX\Configuration\Config2.xml</TargetConfigPath2>
<TargetBackupStorePath>Tester &amp; QA\BOX\Data</TargetBackupStorePath></Target></DataProtectionUserConfig>"#.into()}
    #[test]fn xml_requires_unique_consistent_fields_and_no_dtd(){
        let _rt=Runtime::init().unwrap();let good=parse_config(&sample()).unwrap();
        assert_eq!(good.drive,b'E');assert_eq!(good.user,"Tester & QA");
        assert!(parse_config(&sample().replace(r"\BOX\Data",r"\..\Data")).is_err());
        assert!(parse_config(&sample().replace("</PCName>","</PCName><PCName>OTHER</PCName>")).is_err());
        assert!(parse_config(&sample().replace("E:</TargetUrl>",r"\\server\backup</TargetUrl>")).is_err());
        let xml=sample().replace("<DataProtectionUserConfig SchemaVersion",r#"<!DOCTYPE DataProtectionUserConfig [<!ENTITY foo "test">]><DataProtectionUserConfig SchemaVersion"#);
        assert!(parse_config(&xml).is_err());
        let mut other=good.clone();other.id="another".into();assert!(!same_dataset(&good,&other));
        other=good.clone();other.drive=b'F';assert!(same_dataset(&good,&other));
    }
    #[test]fn names_match_exact_file_and_valid_utc_timestamp(){
        assert_eq!(candidate_date("résumé.v2.docx","résumé.v2 (2024_02_29 12_45_10 UTC).docx").unwrap().1,"2024-02-29 12:45:10 UTC");
        assert!(candidate_date("report","report {2024_02_29 12_45_10 UTC}").is_some());
        for s in ["report (2023_02_29 12_45_10 UTC).txt","report (2024_02_29 25_45_10 UTC).txt",
            "report-other (2024_02_29 12_45_10 UTC).txt","report (2024_02_29 12_45_10 UTC).exe","report (2024_02_29 12_45_10 UTC}.txt",
            "report (2024_02_29 12_45_10 UTC).txt:stream"]{assert!(candidate_date("report.txt",s).is_none(),"{s}")}
    }
    #[test]fn paths_and_encodings_are_narrow(){
        for s in ["E:relative",r"\\server\share",r"\\?\E:\",r"E:\folder","E:/"]{assert!(drive(s).is_none(),"{s}")}
        assert_eq!(drive("e:\\"),Some(b'E'));assert!(!valid_store("tester","BOX",r"tester\..\Data"));
        let mut b=vec![0xff,0xfe];b.extend("é".encode_utf16().flat_map(u16::to_le_bytes));assert_eq!(decode_xml(&b).unwrap(),"é");
    }
    #[test]fn scan_lists_only_direct_exact_matches(){
        let root=std::env::temp_dir().join(format!("wr-fh-list-{}",std::process::id()));
        std::fs::create_dir_all(root.join("sub")).unwrap();
        for(n,b)in [("note (2024_02_29 12_45_10 UTC).txt",b"abc".as_slice()),("note (2023_01_01 00_00_00 UTC).txt",b"ab".as_slice()),
            ("other (2024_02_29 12_45_10 UTC).txt",b"no".as_slice()),(r"sub\note (2025_01_01 00_00_00 UTC).txt",b"no".as_slice())]{std::fs::write(root.join(n),b).unwrap();}
        let canonical=std::fs::canonicalize(&root).unwrap();
        let path=PathBuf::from(canonical.to_str().unwrap().strip_prefix(r"\\?\").unwrap());
        let list=scan_directory(&path,"note.txt").unwrap();
        assert_eq!(list.candidates.iter().map(|c|c.bytes).collect::<Vec<_>>(),vec![3,2]);assert!(!list.partial);
        assert!(!list.can_copy(0));assert!(list.review(0).is_none()); // no validated dataset context
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]fn review_requires_same_dataset_live_identity_and_directory(){
        let _rt=Runtime::init().unwrap();
        let root=std::env::temp_dir().join(format!("wr-fh-context-{}",std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let file=root.join("live.txt");std::fs::write(&file,b"live").unwrap();
        let canonical=std::fs::canonicalize(&file).unwrap();
        let path=PathBuf::from(canonical.to_str().unwrap().strip_prefix(r"\\?\").unwrap());
        let(live,f,locks)=versions::target(&path).unwrap();
        let parent=live.path.parent().unwrap().to_owned();
        let dirs=directories(&parent).unwrap();
        let directory=versions::stamp(dirs.last().unwrap()).unwrap();
        let context=Context{live,config:parse_config(&sample()).unwrap(),parent,directory,ntfs:true};
        assert!(same_context(&context,&context));
        let mut changed=context.clone();changed.config.id="other".into();assert!(!same_context(&context,&changed));
        changed=context.clone();changed.ntfs=false;assert!(!same_context(&context,&changed));
        changed=context.clone();changed.parent.push("new");assert!(!same_context(&context,&changed));
        drop(dirs);drop(locks);drop(f);std::fs::remove_dir_all(root).unwrap();
    }

}
