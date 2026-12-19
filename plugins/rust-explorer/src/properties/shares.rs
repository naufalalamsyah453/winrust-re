//! Live local SMB share inspection and narrowly scoped, explicit WinRust share management.
//! No firewall/service/NTFS changes, alternate credentials, elevation or remote-server writes.
use super::{Rows, row, wide_os};
use std::{fs::{File, OpenOptions}, os::windows::{fs::OpenOptionsExt, io::AsRawHandle}, path::Path};
use windows_sys::Win32::{
    Foundation::{CloseHandle, LocalFree, HANDLE},
    NetworkManagement::NetManagement::{NetApiBufferFree, NetApiBufferSize},
    Security::{GetAce, GetSecurityDescriptorDacl, GetTokenInformation, IsValidAcl, IsValidSecurityDescriptor, ACE_HEADER, ACL, TOKEN_QUERY, TOKEN_USER, TokenUser,
        Authorization::{ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1}},
    Storage::FileSystem::{NetShareAdd, NetShareDel, NetShareEnum, NetShareGetInfo, NetShareSetInfo, SHARE_INFO_502, SHARE_INFO_1004, SHARE_INFO_1501, BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDriveTypeW,
        GetFileInformationByHandle, GetFinalPathNameByHandleW, GetVolumeInformationByHandleW},
    System::Threading::{GetCurrentProcess, OpenProcessToken},
};
const MARKER: &str = "WinRust managed read-only share";
const CHANGE_MARKER:&str="WinRust managed change share";
const READ_EXECUTE:u32=0x0012_00a9;
const CHANGE:u32=0x0013_01bf; // read/execute, write, DELETE; no WRITE_DAC/WRITE_OWNER.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super) enum Access{Read,Change}
impl Access{
    fn mask(self)->u32{match self{Self::Read=>READ_EXECUTE,Self::Change=>CHANGE}}
    fn marker(self)->&'static str{match self{Self::Read=>MARKER,Self::Change=>CHANGE_MARKER}}
    pub(super) fn label(self)->&'static str{match self{Self::Read=>"Read",Self::Change=>"Change"}}
    pub(super) fn description(self)->&'static str{match self{Self::Read=>"Read and execute",Self::Change=>"Read, create, modify and delete"}}
    // The remark binds a managed share to the operator who created it. A share
    // granted to the operator keeps the original marker; one granted to another
    // reviewed user also records the creator, so only that creator can remove it.
    fn remark(self,grantee:&str,operator:&str)->String{
        if grantee==operator{self.marker().into()}else{format!("{}; creator {operator}",self.marker())}
    }
}
/// A named grantee is accepted only as an ordinary local/domain/Entra user, never a
/// group, built-in, well-known or guest principal (Everyone, Users, Authenticated Users...).
pub(super) fn grantee_sid_allowed(sid:&str)->bool{
    let Some(tail)=sid.strip_prefix("S-1-")else{return false};
    let parts:Vec<&str>=tail.split('-').collect();
    if parts.iter().any(|p|p.is_empty()||!p.bytes().all(|b|b.is_ascii_digit())){return false}
    let rid=parts.last().and_then(|p|p.parse::<u32>().ok());
    match parts.as_slice(){
        ["5","21",_,_,_,_]=>matches!(rid,Some(r) if r>=1000||r==500),
        ["12","1",_,_,_,_]=>rid.is_some(),
        _=>false,
    }
}
/// The operator's own account (the default) needs no extra check.
pub(super) fn check_grantee(account:&super::acl::Account,operator:&str)->Result<(),String>{
    if account.sid==operator{return Ok(())}
    if account.kind!="User"{return Err("Choose a Windows user account. Groups and built-in principals are not accepted.".into())}
    if !grantee_sid_allowed(&account.sid){return Err("This account class is not accepted for a share (broad, built-in, guest or unsupported principal).".into())}
    Ok(())
}
// Resolve the reviewed name again immediately before the write; refuse any change.
fn revalidate_grantee(account:&super::acl::Account,operator:&str)->Result<(),String>{
    check_grantee(account,operator)?;
    if account.sid==operator{return Ok(())}
    let again=super::acl::resolve_account(&account.name)?;
    if again.sid!=account.sid||again.name!=account.name||again.kind!=account.kind{
        return Err("The account no longer resolves to the reviewed identity. Review it again.".into());
    }
    Ok(())
}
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
fn share_sddl(sid: &str,access:Access) -> Option<String> {
    let tail = sid.strip_prefix("S-1-")?;
    let parts: Vec<_> = tail.split('-').collect();
    if parts.len() < 2 || parts.len() > 16 || parts.iter().any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit())) { return None; }
    Some(format!("D:P(A;;0x{:08x};;;{sid})",access.mask()))
}
fn descriptor(sid: &str,access:Access) -> Result<Local, String> {
    let sddl = share_sddl(sid,access).ok_or("Unsupported account SID.")?;
    let sddl = winrust_common::wide(&sddl);
    let mut sd = std::ptr::null_mut();
    if unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), SDDL_REVISION_1, &mut sd, std::ptr::null_mut()) } == 0 || sd.is_null() {
        return Err("Cannot build a restrictive share descriptor.".into());
    }
    Ok(Local(sd.cast()))
}
// A share DACL is separate from the underlying NTFS DACL. The exact raw
// ACE payload is retained for stale-review comparison; advanced ACEs are
// shown as opaque, never decoded as standard Allow/Deny or edited.
#[derive(Clone,Debug,PartialEq,Eq)]
pub(super) struct Rule{
    kind:u8,flags:u8,mask:Option<u32>,pub(super) sid:Option<String>,raw:Vec<u8>,
}
impl Rule{
    pub(super) fn caption(&self)->String{
        let kind=match self.kind{0=>"Allow".into(),1=>"Deny".into(),n=>format!("Advanced type {n}")};
        let rights=match self.mask{
            Some(READ_EXECUTE)=>"Read".into(),Some(CHANGE)=>"Change".into(),
            Some(0x001f01ff)=>"Full control".into(),Some(m)=>format!("Custom 0x{m:08X}"),None=>"Unsupported ACE".into(),
        };
        format!("{kind} · {rights} · flags 0x{:02X}",self.flags)
    }
    pub(super) fn mask_label(&self)->String{self.mask.map_or_else(||"Mask unavailable".into(),|v|format!("Mask 0x{v:08X}"))}
}
#[derive(Clone,Debug,PartialEq,Eq)]
enum ShareAcl{Unavailable,Absent,Null,Rules(Vec<Rule>),Limit}
impl ShareAcl{
    fn read(sd:*mut std::ffi::c_void)->Self{
        if sd.is_null()||unsafe{IsValidSecurityDescriptor(sd)}==0{return Self::Unavailable}
        let(mut present,mut defaulted)=(0,0);let mut dacl:*mut ACL=std::ptr::null_mut();
        unsafe{
            if GetSecurityDescriptorDacl(sd,&mut present,&mut dacl,&mut defaulted)==0{return Self::Unavailable}
            if present==0{return Self::Absent}
            if dacl.is_null(){return Self::Null}
            if IsValidAcl(dacl)==0{return Self::Unavailable}
            if (*dacl).AceCount>128{return Self::Limit}
            let mut rules=Vec::new();
            for index in 0..u32::from((*dacl).AceCount){
                let mut ace=std::ptr::null_mut();
                if GetAce(dacl,index,&mut ace)==0||ace.is_null(){return Self::Unavailable}
                let h=&*ace.cast::<ACE_HEADER>();
                let size=usize::from(h.AceSize);
                if size<4{return Self::Unavailable}
                let raw=std::slice::from_raw_parts(ace.cast::<u8>(),size).to_vec();
                let(kind,flags)=(h.AceType,h.AceFlags);
                let(mut mask,mut sid)=(None,None);
                if matches!(kind,0|1){
                    // Standard ACE = header, mask, exact SID. Validate the
                    // subauthority count and complete length before passing
                    // its aligned native pointer to the SID conversion API.
                    if size<16||raw[8]!=1||raw[9]>15||size!=16+4*usize::from(raw[9]){return Self::Unavailable}
                    mask=Some(u32::from_le_bytes(raw[4..8].try_into().unwrap()));
                    sid=sid_string(ace.cast::<u8>().add(8).cast());
                    if sid.is_none(){return Self::Unavailable}
                }
                rules.push(Rule{kind,flags,mask,sid,raw});
            }
            Self::Rules(rules)
        }
    }
    fn single_rule(&self)->Option<(Access,&str)>{
        let Self::Rules(rules)=self else{return None};
        let [rule]=rules.as_slice()else{return None};
        if rule.kind!=0||rule.flags!=0{return None}
        let access=match rule.mask{Some(READ_EXECUTE)=>Access::Read,Some(CHANGE)=>Access::Change,_=>return None};
        Some((access,rule.sid.as_deref()?))
    }
    fn single_access(&self,sid:&str)->Option<Access>{
        self.single_rule().filter(|(_,s)|*s==sid).map(|(a,_)|a)
    }
    fn note(&self)->String{match self{
        Self::Unavailable=>"Share permissions unavailable; do not infer access.".into(),
        Self::Absent=>"No DACL present in the returned descriptor.".into(),
        Self::Null=>"NULL DACL: share layer does not restrict access.".into(),
        Self::Rules(r) if r.is_empty()=>"Empty DACL: no Allow entries.".into(),
        Self::Rules(r)=>format!("{} permission entries · share layer only",r.len()),
        Self::Limit=>"Permission list exceeds the 128-entry review limit.".into(),
    }}
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Share {
    pub(super) name: String,
    path: String,
    comment: String,
    kind: u32,
    pub(super) connections: u32,
    acl:ShareAcl,
}
impl Share {
    // `operator` is the account running WinRust. The grantee is read from the
    // single Allow entry; the remark must match what this operator would have written.
    pub(super) fn managed_access(&self,target:&Target,operator:&str)->Option<Access>{
        if self.kind!=0||!valid_name(&self.name)||!path_equal(&self.path,&target.path){return None}
        let (access,grantee)=self.acl.single_rule()?;
        (self.comment==access.remark(grantee,operator)).then_some(access)
    }    pub(super) fn removable(&self,target:&Target,sid:&str)->bool{self.managed_access(target,sid).is_some()&&self.connections==0}
    /// Current access when this is an idle WinRust-managed share this operator may re-permission.
    pub(super) fn editable(&self,target:&Target,sid:&str)->Option<Access>{
        if self.connections!=0{return None}
        self.managed_access(target,sid)
    }
    /// The single reviewed Allow principal, for review screens.
    pub(super) fn grantee_sid(&self)->Option<&str>{self.acl.single_rule().map(|(_,s)|s)}
    pub(super) fn rules(&self)->&[Rule]{if let ShareAcl::Rules(r)=&self.acl{r}else{&[]}}
    pub(super) fn acl_note(&self)->String{self.acl.note()}
    pub(super) fn pages(&self)->usize{self.rules().len().div_ceil(2).max(1)}
    pub(super) fn copy_text(&self)->String{
        let mut out=format!("{}\r\nFolder: {}\r\nConnections: {}\r\n{}\r\nShare layer only; NTFS and logon context also apply.\r\n",unc(&self.name),self.path,self.connections,self.acl_note());
        for (i,rule) in self.rules().iter().enumerate(){
            out.push_str(&format!("{}: {} · {} · {}\r\n",i+1,rule.caption(),rule.mask_label(),rule.sid.as_deref().unwrap_or("Advanced / unavailable principal")));
        }
        out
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
            unc(&s.name),s.connections,if let Some(access)=s.managed_access(&self.target,&self.sid){format!("WinRust {}",access.label())}else{"Other / inspect only".into()}))));
        rows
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
        acl:ShareAcl::read(s.shi502_security_descriptor) })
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
    let (_verified,_live,_locks)=super::versions::target(path)?;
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
fn verify_target(path:&Path,expected:&Inspection)->Result<(Vec<File>,Target),String>{
    let (verified,live,mut locks)=super::versions::target(path)?;
    let (file,target)=directory(path,true)?;
    if verified.path.as_path()!=Path::new(&target.path)||!same_target(&target,&expected.target)||current_sid()?!=expected.sid {
        return Err("Folder identity or Windows account changed. Refresh and review again.".into());
    }
    locks.push(live);locks.push(file);
    Ok((locks,target))
}
/// `grantee` is the reviewed named account; `None` keeps the current-account default.
pub(super) fn create(path:&Path,expected:&Inspection,name:&str,access:Access,grantee:Option<&super::acl::Account>)->Result<String,String>{
    if !valid_name(name){return Err("Use 1–64 letters, digits, underscore or hyphen.".into());}
    let (_file,target)=verify_target(path,expected)?;
    let grantee_sid=match grantee{
        Some(account)=>{revalidate_grantee(account,&expected.sid)?;account.sid.clone()}
        None=>expected.sid.clone(),
    };
    if get(name)?.is_some(){return Err("A share with that name already exists. Nothing was replaced.".into());}
    let sd=descriptor(&grantee_sid,access)?;
    // Verify the restrictive descriptor before it reaches the API. No NULL DACL.
    if ShareAcl::read(sd.0).single_access(&grantee_sid)!=Some(access){return Err("Cannot verify the reviewed share descriptor.".into());}
    let mut netname=winrust_common::wide(name);
    let mut comment=winrust_common::wide(&access.remark(&grantee_sid,&expected.sid));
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
        Ok(Some(s)) if s.name.eq_ignore_ascii_case(name) && s.managed_access(&target,&expected.sid)==Some(access) && s.acl.single_access(&grantee_sid)==Some(access) && share_target(&s.path,&target).is_ok()=>Ok(format!("Share created: {}",unc(name))),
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

fn set_remark(name:&str,remark:&str)->Result<(),String>{
    let mut name=winrust_common::wide(name);
    let mut remark=winrust_common::wide(remark);
    let info=SHARE_INFO_1004{shi1004_remark:remark.as_mut_ptr(),shi1004_reserved:0};
    let mut parm=0;
    let code=unsafe{NetShareSetInfo(std::ptr::null_mut(),name.as_mut_ptr(),1004,(&info as *const SHARE_INFO_1004).cast(),&mut parm)};
    if code!=0{return Err(format!("{} Parameter: {parm}.",err("Could not update the share marker",code)))}
    Ok(())
}
fn set_security(name:&str,sd:*mut std::ffi::c_void)->Result<(),String>{
    let mut name=winrust_common::wide(name);
    let info=SHARE_INFO_1501{shi1501_reserved:0,shi1501_security_descriptor:sd};
    let mut parm=0;
    let code=unsafe{NetShareSetInfo(std::ptr::null_mut(),name.as_mut_ptr(),1501,(&info as *const SHARE_INFO_1501).cast(),&mut parm)};
    if code!=0{return Err(format!("{} Parameter: {parm}.",err("Could not update share permissions",code)))}
    Ok(())
}
/// Explicit Read <-> Change edit of one idle, verified WinRust-managed share. The grantee is
/// kept; the share DACL is replaced by exactly one Allow ACE; NTFS, firewall and service state
/// are untouched. Windows has no atomic compare/set, so the check is best-effort and the result
/// is verified afterwards. The SMB layer takes the marker and the DACL as two separate calls: a
/// narrowing change writes the DACL first, a widening change writes it last, so access is never
/// widened before the marker is updated. A failure between the calls is reported, not rolled back.
pub(super) fn change_access(path:&Path,expected:&Inspection,share:&Share,new:Access)->Result<String,String>{
    let (_file,target)=verify_target(path,expected)?;
    let old=share.editable(&target,&expected.sid).ok_or("This share is not eligible for a WinRust permission change.")?;
    if old==new{return Err("The share already has that permission.".into());}
    let grantee=share.grantee_sid().ok_or("The share has no single reviewed account.")?.to_owned();
    if grantee!=expected.sid&&!grantee_sid_allowed(&grantee){return Err("The share's account is not an accepted user account.".into());}
    let live=get(&share.name)?.ok_or("The share no longer exists. Refresh.")?;
    if &live!=share||live.editable(&target,&expected.sid)!=Some(old){
        return Err("Share identity, permissions, marker or connection count changed. Refresh and review.".into());
    }
    let _share_folder=share_target(&live.path,&target)?;
    let sd=descriptor(&grantee,new)?;
    if ShareAcl::read(sd.0).single_access(&grantee)!=Some(new){return Err("Cannot verify the reviewed share descriptor.".into());}
    let remark=new.remark(&grantee,&expected.sid);
    if new==Access::Read{set_security(&share.name,sd.0)?;set_remark(&share.name,&remark)?;}
    else{set_remark(&share.name,&remark)?;set_security(&share.name,sd.0)?;}
    match get(&share.name){
        Ok(Some(s)) if s.name.eq_ignore_ascii_case(&share.name)&&s.managed_access(&target,&expected.sid)==Some(new)&&s.acl.single_access(&grantee)==Some(new)=>
            Ok(format!("Share permission is now {}: {}",new.label(),unc(&share.name))),
        _=>Err("Windows accepted the change, but the final state could not be verified. Refresh and review the share before using it; nothing was rolled back.".into()),
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    fn target()->Target{Target{path:r"C:\Test folder".into(),volume:1,index:2,created:3}}
    fn share()->Share{
        let sd=descriptor("S-1-5-21-1-2-3-1001",Access::Read).unwrap();
        Share{name:"Test_1".into(),path:r"c:\Test folder".into(),comment:MARKER.into(),kind:0,connections:0,acl:ShareAcl::read(sd.0)}
    }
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
        let target=target();let share=share();let sid="S-1-5-21-1-2-3-1001";
        assert!(share.removable(&target,sid));
        let mut changed=share.clone();changed.connections=1;assert!(!changed.removable(&target,sid));
        changed=share.clone();changed.comment="Other".into();assert!(!changed.removable(&target,sid));
        changed=share.clone();changed.kind=0x8000_0000;assert!(!changed.removable(&target,sid));
        changed=share.clone();changed.path.push_str(r"\child");assert!(!changed.removable(&target,sid));
        changed=share.clone();changed.acl=ShareAcl::Unavailable;assert!(!changed.removable(&target,sid));
        assert!(!share.removable(&target,"S-1-5-18"));
    }
    #[test]fn share_acl_inspection_separates_empty_missing_and_multiple_rules(){
        fn parse(text:&str)->ShareAcl{
            let text=winrust_common::wide(text);
            let mut sd=std::ptr::null_mut();
            assert_ne!(unsafe{ConvertStringSecurityDescriptorToSecurityDescriptorW(text.as_ptr(),SDDL_REVISION_1,&mut sd,std::ptr::null_mut())},0);
            let sd=Local(sd.cast());ShareAcl::read(sd.0)
        }
        assert!(matches!(parse("O:SY"),ShareAcl::Absent));
        assert!(matches!(parse("D:"),ShareAcl::Rules(r) if r.is_empty()));
        assert!(matches!(parse("D:NO_ACCESS_CONTROL"),ShareAcl::Null));
        let acl=parse("D:(D;;0x00130000;;;WD)(A;;0x001f01ff;;;SY)");
        assert_eq!(acl.single_access("S-1-5-18"),None);
        let ShareAcl::Rules(rules)=acl else{panic!("Expected rules")};
        assert_eq!(rules.len(),2);assert_eq!((rules[0].kind,rules[0].mask,rules[0].sid.as_deref()),(1,Some(0x00130000),Some("S-1-1-0")));
        assert_eq!((rules[1].kind,rules[1].mask,rules[1].sid.as_deref()),(0,Some(0x001f01ff),Some("S-1-5-18")));
        let mut candidate=share();candidate.acl=ShareAcl::Rules(rules);
        assert!(!candidate.removable(&target(),"S-1-5-18"));
        assert!(candidate.copy_text().contains("S-1-1-0"));
    }
    fn account(kind:&'static str,sid:&str)->super::super::acl::Account{
        super::super::acl::Account{name:r"PC\user".into(),kind,sid:sid.into()}
    }
    #[test]fn named_grantee_is_an_ordinary_user_never_a_broad_principal(){
        for ok in ["S-1-5-21-1-2-3-1001","S-1-5-21-1-2-3-500","S-1-12-1-1-2-3-4"]{assert!(grantee_sid_allowed(ok),"{ok}");}
        for bad in ["S-1-1-0","S-1-5-11","S-1-5-32-545","S-1-5-32-544","S-1-5-7","S-1-5-2","S-1-5-4","S-1-5-18",
            "S-1-5-21-1-2-3-501","S-1-5-21-1-2-3-513","S-1-5-21-1-2-3-514","S-1-5-21-1-2-3-515","S-1-5-21-1-2-3-999",
            "S-1-5-21-1-2-3","S-1-5-21-1-2-3-1001-5","S-1-5-21-1-2-3-","S-1-5-21)(A;;FA;;;WD","S-1-5-21-1-2-3-4294967296",""]{
            assert!(!grantee_sid_allowed(bad),"{bad}");
        }
        let operator="S-1-5-21-1-2-3-1001";
        assert!(check_grantee(&account("User","S-1-5-21-1-2-3-1002"),operator).is_ok());
        assert!(check_grantee(&account("Process token user",operator),operator).is_ok());
        assert!(check_grantee(&account("Group","S-1-5-21-1-2-3-1500"),operator).is_err());
        assert!(check_grantee(&account("Built-in group","S-1-1-0"),operator).is_err());
        assert!(check_grantee(&account("User","S-1-1-0"),operator).is_err());
    }
    #[test]fn named_grantee_share_is_bound_to_its_creator(){
        let (operator,other)=("S-1-5-21-1-2-3-1001","S-1-5-21-1-2-3-1002");
        let target=target();
        for access in [Access::Read,Access::Change]{
            let mut candidate=share();
            candidate.acl=ShareAcl::read(descriptor(other,access).unwrap().0);
            // A different grantee with the legacy current-account marker is not managed.
            candidate.comment=access.marker().into();
            assert_eq!(candidate.managed_access(&target,operator),None);
            candidate.comment=access.remark(other,operator);
            assert_eq!(candidate.managed_access(&target,operator),Some(access));
            assert!(candidate.removable(&target,operator));
            // Another operator can neither identify nor remove the creator's named-user share.
            assert_eq!(candidate.managed_access(&target,"S-1-5-21-1-2-3-1003"),None);
            // The grantee itself, as operator, cannot remove a share it did not create.
            assert_eq!(candidate.managed_access(&target,other),None);
            // Current-account shares keep the original marker.
            assert_eq!(access.remark(operator,operator),access.marker());
            assert!(access.remark(other,operator).len()<256);
        }
    }
    #[test]fn only_idle_managed_shares_are_editable_and_the_marker_follows_access(){
        let (operator,other)=("S-1-5-21-1-2-3-1001","S-1-5-21-1-2-3-1002");
        let target=target();
        let mut s=share();
        assert_eq!(s.editable(&target,operator),Some(Access::Read));
        assert_eq!(s.grantee_sid(),Some(operator));
        s.connections=1;assert_eq!(s.editable(&target,operator),None);
        // Read and Change markers differ, so a mixed DACL/marker state is not managed.
        let mut mixed=share();mixed.comment=Access::Change.marker().into();
        assert_eq!(mixed.editable(&target,operator),None);
        // After a completed Read -> Change edit for a named user the share is managed again.
        let mut named=share();
        named.acl=ShareAcl::read(descriptor(other,Access::Change).unwrap().0);
        named.comment=Access::Change.remark(other,operator);
        assert_eq!(named.editable(&target,operator),Some(Access::Change));
        assert_eq!(named.grantee_sid(),Some(other));
        // Foreign, advanced or multi-entry ACLs are never editable.
        let mut foreign=share();foreign.acl=ShareAcl::Unavailable;
        assert_eq!(foreign.editable(&target,operator),None);assert_eq!(foreign.grantee_sid(),None);
        assert_eq!(share().editable(&target,"S-1-5-21-1-2-3-1003"),None);
    }
    #[test]fn descriptors_have_exactly_one_reviewed_ace_without_broad_grant(){
        let sid="S-1-5-21-1-2-3-1001";
        assert!(share_sddl("S-1-5-21)(A;;FA;;;WD",Access::Read).is_none());
        for access in [Access::Read,Access::Change]{
            let sd=descriptor(sid,access).unwrap();let acl=ShareAcl::read(sd.0);
            assert_eq!(acl.single_access(sid),Some(access));
            assert_eq!(acl.single_access("S-1-1-0"),None);
            let mut candidate=share();candidate.acl=acl;
            assert_eq!(candidate.managed_access(&target(),sid),(access==Access::Read).then_some(access));
            candidate.comment=access.marker().into();
            assert!(candidate.removable(&target(),sid));
            candidate.connections=1;assert!(!candidate.removable(&target(),sid));
        }
        assert!(matches!(ShareAcl::read(std::ptr::null_mut()),ShareAcl::Unavailable));
        assert_eq!(READ_EXECUTE&0x000d_0116,0);
        assert_eq!(CHANGE&0x000c_0040,0); // no management rights or delete children
        assert_eq!(CHANGE&0x0001_0116,0x0001_0116);
    }
}
