//! Live local SMB share inspection and narrowly scoped, explicit WinRust share management.
//! No firewall/service/NTFS changes, alternate credentials, elevation or remote-server writes.
use super::{Rows, row, wide_os};
use std::{fs::{File, OpenOptions}, os::windows::{fs::OpenOptionsExt, io::AsRawHandle}, path::Path};
use windows_sys::Win32::{
    Foundation::{CloseHandle, LocalFree, HANDLE},
    NetworkManagement::NetManagement::{NetApiBufferFree, NetApiBufferSize},
    Security::{GetAce, GetSecurityDescriptorDacl, GetTokenInformation, IsValidAcl, IsValidSecurityDescriptor, ACE_HEADER, ACCESS_ALLOWED_ACE, ACL, TOKEN_QUERY, TOKEN_USER, TokenUser,
        Authorization::{ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1}},
    Storage::FileSystem::{NetShareAdd, NetShareDel, NetShareEnum, NetShareGetInfo, SHARE_INFO_502, BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDriveTypeW,
        GetFileInformationByHandle, GetFinalPathNameByHandleW, GetVolumeInformationByHandleW},
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};
const MARKER: &str = "WinRust managed read-only share";
const READ_EXECUTE: u32 = 0x0012_00a9;
const NOT_FOUND: u32 = 2310; // NERR_NetNameNotFound
const MORE_DATA: u32 = 234;
const MAX_SHARES: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Target {
    pub(super) path: String,
    volume: u32,
    index: u64,
    created: u64,
}
fn directory(path: &Path, hold: bool) -> Result<(File, Target), String> {
    let file = OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | if hold { 0 } else { FILE_SHARE_DELETE })
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path).map_err(|e| format!("Cannot open folder: {e}"))?;
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(format!("Cannot verify folder identity: {}", std::io::Error::last_os_error()));
    }
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    if index == 0 || info.dwFileAttributes & 0x10 == 0 || info.dwFileAttributes & 0x400 != 0 {
        return Err("Only ordinary folders with a verified identity are supported.".into());
    }
    let mut path = vec![0u16; 32768];
    let n = unsafe { GetFinalPathNameByHandleW(file.as_raw_handle(), path.as_mut_ptr(), path.len() as u32, 0) } as usize;
    if n == 0 || n >= path.len() { return Err("Cannot resolve the folder's local path.".into()); }
    let path = String::from_utf16(&path[..n]).map_err(|_| "Unsupported folder name encoding.")?;
    let dos = path.strip_prefix(r"\\?\").ok_or("Only local drive-letter folders are supported.")?;
    let b = dos.as_bytes();
    if b.len() <= 3 || !b[0].is_ascii_alphabetic() || &b[1..3] != b":\\" || dos[3..].contains(':') || dos.encode_utf16().count() >= 260 {
        return Err("Drive roots, remote paths, streams and long paths are not managed.".into());
    }
    let root = wide_os(Path::new(&dos[..3]));
    if unsafe { GetDriveTypeW(root.as_ptr()) } != 3 { return Err("Only local fixed drives are supported.".into()); }
    let mut fs = [0u16; 32];
    let ok = unsafe { GetVolumeInformationByHandleW(file.as_raw_handle(), std::ptr::null_mut(), 0, std::ptr::null_mut(),
        std::ptr::null_mut(), std::ptr::null_mut(), fs.as_mut_ptr(), fs.len() as u32) };
    if ok == 0 || !String::from_utf16_lossy(&fs).trim_end_matches('\0').eq_ignore_ascii_case("NTFS") {
        return Err("Only local fixed NTFS folders are supported.".into());
    }
    Ok((file, Target { path: dos.to_owned(), volume: info.dwVolumeSerialNumber, index,
        created: (u64::from(info.ftCreationTime.dwHighDateTime) << 32) | u64::from(info.ftCreationTime.dwLowDateTime) }))
}
fn path_equal(a: &str, b: &str) -> bool {
    a.trim_end_matches('\\').eq_ignore_ascii_case(b.trim_end_matches('\\'))
}
fn same_target(a:&Target,b:&Target)->bool{
    path_equal(&a.path,&b.path)&&a.volume==b.volume&&a.index==b.index&&a.created==b.created
}
fn share_target(path:&str,target:&Target)->Result<File,String>{
    // Case-insensitive spelling alone is insufficient in a case-sensitive NTFS directory.
    let (file,actual)=directory(Path::new(path),true)?;
    if !same_target(&actual,target){return Err("Share path resolves to a different folder identity.".into());}
    Ok(file)
}
pub(super) fn valid_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}
pub(super) fn suggestion(s: &str) -> String {
    let name: String = s.chars().map(|c| if c.is_ascii_alphanumeric() || c=='-' || c=='_' { c } else { '_' }).take(64).collect();
    if name.is_empty() { "Share".into() } else { name }
}
pub(super) fn unc(name: &str) -> String {
    let computer = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "localhost".into());
    format!(r"\\{computer}\{name}")
}

struct Local(*mut std::ffi::c_void);
impl Drop for Local {
    fn drop(&mut self) { if !self.0.is_null() { unsafe { LocalFree(self.0); } } }
}
struct Token(HANDLE);
impl Drop for Token { fn drop(&mut self) { unsafe { CloseHandle(self.0); } } }
fn sid_string(sid: *mut std::ffi::c_void) -> Option<String> {
    if sid.is_null() { return None; }
    let mut text = std::ptr::null_mut();
    if unsafe { ConvertSidToStringSidW(sid, &mut text) } == 0 || text.is_null() { return None; }
    let _text = Local(text.cast());
    let mut n = 0;
    // The API returns a NUL-terminated SID string (maximum 15 subauthorities).
    while n < 192 && unsafe { *text.add(n) } != 0 { n += 1; }
    if n == 192 { return None; }
    String::from_utf16(unsafe { std::slice::from_raw_parts(text, n) }).ok()
}
pub(super) fn current_sid() -> Result<String, String> {
    let mut handle = std::ptr::null_mut();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut handle) } == 0 {
        return Err(format!("Cannot read current Windows account: {}", std::io::Error::last_os_error()));
    }
    let _token = Token(handle);
    let mut len = 0;
    unsafe { GetTokenInformation(handle, TokenUser, std::ptr::null_mut(), 0, &mut len); }
    if len == 0 || len > 65536 { return Err("Cannot read the current account SID.".into()); }
    let mut data = vec![0usize; (len as usize).div_ceil(size_of::<usize>())];
    if unsafe { GetTokenInformation(handle, TokenUser, data.as_mut_ptr().cast(), len, &mut len) } == 0
        || (len as usize) < size_of::<TOKEN_USER>() {
        return Err("Cannot read the current account SID.".into());
    }
    let user = unsafe { &*data.as_ptr().cast::<TOKEN_USER>() };
    sid_string(user.User.Sid).ok_or("Current account SID unavailable.".into())
}
// This deliberately accepts only numeric SIDs returned by Windows, never arbitrary SDDL.
fn share_sddl(sid: &str) -> Option<String> {
    let tail = sid.strip_prefix("S-1-")?;
    let parts: Vec<_> = tail.split('-').collect();
    if parts.len() < 2 || parts.len() > 16 || parts.iter().any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit())) { return None; }
    Some(format!("D:P(A;;0x{READ_EXECUTE:08x};;;{sid})"))
}
fn descriptor(sid: &str) -> Result<Local, String> {
    let sddl = share_sddl(sid).ok_or("Unsupported account SID.")?;
    let sddl = winrust_common::wide(&sddl);
    let mut sd = std::ptr::null_mut();
    if unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), SDDL_REVISION_1, &mut sd, std::ptr::null_mut()) } == 0 || sd.is_null() {
        return Err("Cannot build a restrictive share descriptor.".into());
    }
    Ok(Local(sd.cast()))
}
// Only a single explicit read/execute allow ACE for precisely one SID is managed.
// A null, empty, unknown or more permissive DACL never qualifies.
fn managed_sid(sd: *mut std::ffi::c_void) -> Option<String> {
    if sd.is_null() || unsafe { IsValidSecurityDescriptor(sd) } == 0 { return None; }
    let mut present = 0;
    let mut defaulted = 0;
    let mut dacl: *mut ACL = std::ptr::null_mut();
    unsafe {
        if GetSecurityDescriptorDacl(sd, &mut present, &mut dacl, &mut defaulted) == 0
            || present == 0 || dacl.is_null() || IsValidAcl(dacl) == 0 || (*dacl).AceCount != 1 { return None; }
        let mut ace = std::ptr::null_mut();
        if GetAce(dacl, 0, &mut ace) == 0 || ace.is_null() { return None; }
        let header = &*ace.cast::<ACE_HEADER>();
        if header.AceType != 0 || header.AceFlags != 0 || header.AceSize < 16 { return None; }
        let ace = &*ace.cast::<ACCESS_ALLOWED_ACE>();
        if ace.Mask != READ_EXECUTE { return None; }
        sid_string((&ace.SidStart as *const u32).cast_mut().cast())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Share {
    pub(super) name: String,
    path: String,
    comment: String,
    kind: u32,
    pub(super) connections: u32,
    readonly_sid: Option<String>,
}
impl Share {
    fn managed(&self, target: &Target, sid: &str) -> bool {
        self.kind == 0 && valid_name(&self.name) && self.comment == MARKER
            && path_equal(&self.path, &target.path) && self.readonly_sid.as_deref() == Some(sid)
    }
    pub(super) fn removable(&self, target: &Target, sid: &str) -> bool {
        self.managed(target, sid) && self.connections == 0
    }
}
#[derive(Clone, Debug)]
pub(super) struct Inspection {
    pub(super) target: Target,
    pub(super) sid: String,
    pub(super) shares: Vec<Share>,
}
impl Inspection {
    pub(super) fn rows(&self) -> Rows {
        let mut rows = vec![row("Folder",self.target.path.clone()), row("Active shares",self.shares.len().to_string())];
        rows.extend(self.shares.iter().map(|s| row(&s.name,format!("{} · {} connections · {}",
            unc(&s.name),s.connections,if s.managed(&self.target,&self.sid) {"WinRust read-only"}else{"Other / read-only view"}))));
        rows
    }
    pub(super) fn removable_row(&self, i: usize) -> Option<usize> {
        let index=i.checked_sub(2)?;
        self.shares.get(index)?.removable(&self.target,&self.sid).then_some(index)
    }
}

struct NetBuffer(*mut u8);
impl Drop for NetBuffer {
    fn drop(&mut self) { if !self.0.is_null() { unsafe { NetApiBufferFree(self.0.cast()); } } }
}
impl NetBuffer {
    fn size(&self) -> Result<usize,String> {
        if self.0.is_null() { return Ok(0); }
        let mut n = 0;
        let code=unsafe { NetApiBufferSize(self.0.cast(),&mut n) };
        if code != 0 || n > 16*1024*1024 { return Err(format!("Invalid SMB response buffer ({code}).")); }
        Ok(n as usize)
    }
    fn records(&self, n: usize) -> Result<&[SHARE_INFO_502],String> {
        if n == 0 { return Ok(&[]); }
        if self.0.is_null() || n > MAX_SHARES || n.checked_mul(size_of::<SHARE_INFO_502>()).is_none_or(|x| x > self.size().unwrap_or(0)) {
            return Err("Invalid SMB response records.".into());
        }
        Ok(unsafe { std::slice::from_raw_parts(self.0.cast(),n) })
    }
}
fn read_wide(p: *const u16) -> Option<String> {
    if p.is_null() { return Some(String::new()); }
    // NetAPI returns NUL-terminated strings for these fields.
    let mut n=0;
    while n<32768 && unsafe{*p.add(n)}!=0 {n+=1;}
    if n==32768 {return None;}
    String::from_utf16(unsafe { std::slice::from_raw_parts(p,n) }).ok()
}
fn read_share(s: &SHARE_INFO_502) -> Option<Share> {
    Some(Share { name:read_wide(s.shi502_netname)?, path:read_wide(s.shi502_path)?,
        comment:read_wide(s.shi502_remark)?, kind:s.shi502_type, connections:s.shi502_current_uses,
        readonly_sid:managed_sid(s.shi502_security_descriptor) })
}
fn err(op: &str, code: u32) -> String {
    if code == 5 { format!("{op}: access denied. Windows requires authorized share management; no elevation attempted.") }
    else { format!("{op}: Windows network error {code}.") }
}
fn enum_shares(target:&Target) -> Result<Vec<Share>,String> {
    let mut shares = Vec::new();
    let mut resume=0;
    let mut seen=0usize;
    for _ in 0..64 {
        let old=resume;
        let mut buf=std::ptr::null_mut();
        let (mut count,mut total)=(0,0);
        let code=unsafe { NetShareEnum(std::ptr::null_mut(),502,&mut buf,65536,&mut count,&mut total,&mut resume) };
        let buf=NetBuffer(buf);
        if code!=0 && code!=MORE_DATA {return Err(err("Could not enumerate active shares",code));}
        seen+=count as usize;
        if seen>MAX_SHARES {return Err("Share enumeration exceeded its safe limit.".into());}
        for s in buf.records(count as usize)? {
            if s.shi502_type & 0xff != 0 {continue;}
            let path=read_wide(s.shi502_path).ok_or("Cannot read SMB share path.")?;
            if path_equal(&path,&target.path) {
                // A share with the same spelling but a different identity is not this folder's share.
                let (_file,actual)=directory(Path::new(&path),false)?;
                if same_target(&actual,target){shares.push(read_share(s).ok_or("Cannot read matching share.")?);}
            }
        }
        if code==0 {
            shares.sort_by_key(|s|s.name.to_ascii_lowercase());
            return Ok(shares);
        }
        if count==0 || resume==old {return Err("Incomplete share enumeration.".into());}
    }
    Err("Share enumeration did not complete.".into())
}
pub(super) fn inspect(path:&Path)->Result<Inspection,String>{
    let (_file,target)=directory(path,false)?;
    let sid=current_sid()?;
    let shares=enum_shares(&target)?;
    Ok(Inspection { target,sid,shares })
}
fn get(name:&str)->Result<Option<Share>,String>{
    let mut name=winrust_common::wide(name);
    let mut buf=std::ptr::null_mut();
    let code=unsafe{NetShareGetInfo(std::ptr::null_mut(),name.as_mut_ptr(),502,&mut buf)};
    let buf=NetBuffer(buf);
    if code==NOT_FOUND{return Ok(None);}
    if code!=0{return Err(err("Could not verify share",code));}
    let share=read_share(&buf.records(1)?[0]).ok_or("Could not read share details.")?;
    Ok(Some(share))
}
fn verify_target(path:&Path,expected:&Inspection)->Result<(File,Target),String>{
    let (file,target)=directory(path,true)?;
    if !same_target(&target,&expected.target) || current_sid()?!=expected.sid {
        return Err("Folder identity or Windows account changed. Refresh and review again.".into());
    }
    Ok((file,target))
}
pub(super) fn create(path:&Path,expected:&Inspection,name:&str)->Result<String,String>{
    if !valid_name(name){return Err("Use 1–64 letters, digits, underscore or hyphen.".into());}
    let (_file,target)=verify_target(path,expected)?;
    if get(name)?.is_some(){return Err("A share with that name already exists. Nothing was replaced.".into());}
    let sd=descriptor(&expected.sid)?;
    // Verify the restrictive descriptor before it reaches the API. No NULL DACL.
    if managed_sid(sd.0).as_deref()!=Some(expected.sid.as_str()){return Err("Cannot verify the read-only share descriptor.".into());}
    let mut netname=winrust_common::wide(name);
    let mut comment=winrust_common::wide(MARKER);
    let mut folder=winrust_common::wide(&target.path);
    let mut info=SHARE_INFO_502{
        shi502_netname:netname.as_mut_ptr(),shi502_type:0,shi502_remark:comment.as_mut_ptr(),
        shi502_permissions:0,shi502_max_uses:u32::MAX,shi502_current_uses:0,shi502_path:folder.as_mut_ptr(),
        shi502_passwd:std::ptr::null_mut(),shi502_reserved:0,shi502_security_descriptor:sd.0,
    };
    let mut parm=0;
    let code=unsafe{NetShareAdd(std::ptr::null_mut(),502,(&mut info as *mut SHARE_INFO_502).cast(),&mut parm)};
    if code!=0{return Err(format!("{} Parameter: {parm}.",err("Could not create share",code)));}
    match get(name){
        Ok(Some(s)) if s.name.eq_ignore_ascii_case(name) && s.managed(&target,&expected.sid) && share_target(&s.path,&target).is_ok()=>Ok(format!("Share created: {}",unc(name))),
        _=>Err("Windows accepted creation, but the resulting share could not be verified. Review the SMB share before using it; no automatic deletion.".into()),
    }
}
pub(super) fn remove(path:&Path,expected:&Inspection,share:&Share)->Result<String,String>{
    let (_file,target)=verify_target(path,expected)?;
    if !share.removable(&target,&expected.sid){return Err("This share is not eligible for WinRust removal.".into());}
    let live=get(&share.name)?.ok_or("The share no longer exists. Refresh.")?;
    if &live!=share || !live.removable(&target,&expected.sid) {
        return Err("Share identity, permissions or connection count changed. Refresh and review.".into());
    }
    let _share_folder=share_target(&live.path,&target)?;
    // No atomic compare/delete in NetShareDel. The zero-connection check is best-effort.
    let mut name=winrust_common::wide(&share.name);
    let code=unsafe{NetShareDel(std::ptr::null_mut(),name.as_mut_ptr(),0)};
    if code!=0{return Err(err("Could not remove share",code));}
    match get(&share.name){
        Ok(None)=>Ok(format!("Share removed: {}",share.name)),
        _=>Err("Windows accepted removal, but the final state could not be verified. Refresh before another attempt.".into()),
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    fn target()->Target{Target{path:r"C:\Test folder".into(),volume:1,index:2,created:3}}
    fn share()->Share{Share{name:"Test_1".into(),path:r"c:\Test folder".into(),comment:MARKER.into(),kind:0,connections:0,readonly_sid:Some("S-1-5-21-1-2-3-1001".into())}}
    #[test]fn names_and_exact_scope(){
        for bad in ["","C$","ADMIN$","IPC$","hello/world","a\\b","a b","a:","..","é"]{assert!(!valid_name(bad),"{bad}");}
        assert!(valid_name("Project-2026_1"));
        assert!(!valid_name(&"a".repeat(65)));
        assert!(path_equal(r"C:\ABC\",r"c:\abc"));
        assert!(!path_equal(r"C:\ABC",r"C:\ABC\child"));
        assert!(!path_equal(r"C:\ABC",r"C:\ABCD"));
        let mut other=target();other.index+=1;
        assert!(!same_target(&target(),&other));
        assert_eq!(suggestion("A B?"),"A_B_");
    }
    #[test]fn removal_is_only_idle_verified_current_account_managed_share(){
        let target=target();let share=share();let sid=share.readonly_sid.as_deref().unwrap();
        assert!(share.removable(&target,sid));
        let mut changed=share.clone();changed.connections=1;assert!(!changed.removable(&target,sid));
        changed=share.clone();changed.comment="Other".into();assert!(!changed.removable(&target,sid));
        changed=share.clone();changed.kind=0x8000_0000;assert!(!changed.removable(&target,sid));
        changed=share.clone();changed.path.push_str(r"\child");assert!(!changed.removable(&target,sid));
        changed=share.clone();changed.readonly_sid=None;assert!(!changed.removable(&target,sid));
        assert!(!share.removable(&target,"S-1-5-18"));
    }
    #[test]fn descriptor_has_exactly_one_read_execute_ace_without_broad_grant(){
        let sid="S-1-5-21-1-2-3-1001";
        assert!(share_sddl("S-1-5-21)(A;;FA;;;WD").is_none());
        let sd=descriptor(sid).unwrap();
        assert_eq!(managed_sid(sd.0).as_deref(),Some(sid));
        assert!(managed_sid(std::ptr::null_mut()).is_none());
        assert_eq!(READ_EXECUTE&0x000d_0116,0); // no delete, WRITE_DAC, WRITE_OWNER or write-specific file rights
    }
}
