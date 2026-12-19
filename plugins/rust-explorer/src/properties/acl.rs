//! Bounded native discretionary ACL inspection and single-entry add/edit/remove.
//! Owner, inheritance, direct folder edits and narrowly reviewed recursive Allow are permission-checked.
//! Recursive Deny is restricted to the verified ordinary-user flow; unsupported plans remain preview-only.
use super::{Rows, row, principal, wide_os};
use std::{fs::{File, OpenOptions}, os::windows::{fs::OpenOptionsExt, io::AsRawHandle}, path::{Path,PathBuf}};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::{ACL, DACL_SECURITY_INFORMATION, GROUP_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION,
        GetSecurityDescriptorControl, IsValidAcl,
        Authorization::{ConvertSecurityDescriptorToStringSecurityDescriptorW, GetSecurityInfo, SetSecurityInfo, SDDL_REVISION_1, SE_FILE_OBJECT}},
    Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDriveTypeW,
        GetFileInformationByHandle, GetFinalPathNameByHandleW, GetVolumeInformationByHandleW},
};

const READ_CONTROL: u32 = 0x0002_0000;
const WRITE_DAC: u32 = 0x0004_0000;
const WRITE_OWNER: u32 = 0x0008_0000;
const DACL_PROTECTED:u16=0x1000;
const DACL_PROTECTION_INFO:u32=0x8000_0000; // PROTECTED_DACL_SECURITY_INFORMATION
const DACL_UNPROTECTION_INFO:u32=0x2000_0000; // UNPROTECTED_DACL_SECURITY_INFORMATION
const INFO: u32 = OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;

// Basic file rights; additional selected standard rights are reviewed separately.
pub(super) const RIGHTS: [(u32, &str); 8] = [
    (1, "Read data"), (2, "Write data"), (4, "Append data"), (8, "Read extended attrs"),
    (16, "Write extended attrs"), (32, "Execute"), (128, "Read attributes"), (256, "Write attributes"),
];
const EDIT_MASK: u32 = 0x1bf;
const DELETE_RIGHT:u32=0x10000;
const DELETE_CHILD_RIGHT:u32=0x40;
const SYNCHRONIZE_RIGHT:u32=0x100000;
const EXTRA_ALLOW_MASK:u32=DELETE_RIGHT|READ_CONTROL|SYNCHRONIZE_RIGHT|DELETE_CHILD_RIGHT;
fn allow_mask(folder:bool)->u32{EDIT_MASK|DELETE_RIGHT|READ_CONTROL|SYNCHRONIZE_RIGHT|if folder{DELETE_CHILD_RIGHT}else{0}}
fn deny_mask(folder:bool)->u32{EDIT_MASK|DELETE_RIGHT|if folder{DELETE_CHILD_RIGHT}else{0}}
// FILE_DELETE_CHILD applies to directories, never to file-inheritable rules.
fn scope_compatible(mask:u32,folder:bool,flags:u8)->bool{mask&DELETE_CHILD_RIGHT==0||(folder&&flags&1==0)}
const ALLOW_EXTRA:[(u32,&str);4]=[(DELETE_RIGHT,"Delete"),(READ_CONTROL,"Read permissions"),(SYNCHRONIZE_RIGHT,"Synchronize"),(DELETE_CHILD_RIGHT,"Delete children")];
const DENY_EXTRA:[(u32,&str);2]=[(DELETE_RIGHT,"Delete"),(DELETE_CHILD_RIGHT,"Delete children")];
pub(super) const FOLDER_RIGHTS: [(u32,&str);8]=[
    (1,"List folder"),(2,"Create files"),(4,"Create folders"),(8,"Read extended attrs"),
    (16,"Write extended attrs"),(32,"Traverse folder"),(128,"Read attributes"),(256,"Write attributes"),
];
// Standard explicit folder scopes. Immediate-child choices set NO_PROPAGATE;
// they are never inherited ACEs themselves.
pub(super) const FOLDER_SCOPES:[(u8,&str);7]=[
    (0,"This folder only"),(3,"This folder, subfolders and files"),
    (2,"This folder and subfolders"),(1,"This folder and files"),
    (0x0b,"Subfolders and files only"),(0x0a,"Subfolders only"),(0x09,"Files only"),
];
pub(super) const IMMEDIATE_FOLDER_SCOPES:[(u8,&str);6]=[
    (7,"This folder + direct subfolders and files"),
    (6,"This folder + direct subfolders"),(5,"This folder + direct files"),
    (0x0f,"Direct subfolders and files only"),
    (0x0e,"Direct subfolders only"),(0x0d,"Direct files only"),
];
pub(super) fn folder_scope_options(immediate:bool)->&'static [(u8,&'static str)]{
    if immediate{&IMMEDIATE_FOLDER_SCOPES}else{&FOLDER_SCOPES}
}
fn folder_scope_label(flags:u8)->Option<&'static str>{
    FOLDER_SCOPES.iter().chain(IMMEDIATE_FOLDER_SCOPES.iter()).find(|(f,_)|*f==flags).map(|(_,name)|*name)
}
fn concrete_scope_sid(sid:&str)->bool{
    sid.len()<=96&&sid_bytes(sid).is_some()&&!sid.starts_with("S-1-3-")&&sid!="S-1-5-10"
}
fn critical_allow_sid(sid:&str)->bool{matches!(sid,"S-1-5-18"|"S-1-5-32-544")}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Identity { volume: u32, index: u64, created: u64, attributes: u32 }
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Ace { offset: usize, kind: u8, flags: u8, pub(super) mask: u32, pub(super) sid: String }
impl Ace {
    pub(super) fn editable(&self) -> bool {
        // Standard explicit allow only; no inheritance, conditional, generic, or object-specific ACEs.
        self.kind == 0 && self.flags == 0 && self.mask & 0xf000_0000 == 0 && !self.sid.is_empty() && self.sid.len()<=96
    }
    fn editable_folder_scope(&self)->bool{
        self.kind==0&&folder_scope_label(self.flags).is_some()&&self.mask!=0&&self.mask&!allow_mask(true)==0&&scope_compatible(self.mask,true,self.flags)&&
            concrete_scope_sid(&self.sid)&&!critical_allow_sid(&self.sid)
    }
    fn editable_deny(&self,folder:bool)->bool{
        self.kind==1&&self.flags==0&&self.mask!=0&&self.mask&!deny_mask(folder)==0&&sid_bytes(&self.sid).is_some()
    }
    fn editable_folder_deny(&self)->bool{
        self.kind==1&&folder_scope_label(self.flags).is_some()&&self.mask!=0&&self.mask&!deny_mask(true)==0&&scope_compatible(self.mask,true,self.flags)&&
            concrete_scope_sid(&self.sid)
    }
    pub(super) fn is_deny(&self)->bool{self.kind==1}
    pub(super) fn inheritance_caption(&self,folder:bool)->String{
        format!("{} · 0x{:08X} · {}",if self.kind==0{"Allow"}else{"Deny"},self.mask,rights_caption(self.mask,folder))
    }
    pub(super) fn folder_inheritance_scope(&self)->String{
        let scope=if self.flags&!0x1f==0{folder_scope_label(self.flags&!0x10).unwrap_or("Unsupported scope")}else{"Unsupported scope"};
        format!("{scope} · flags 0x{:02X}",self.flags)
    }
    fn label(&self) -> String {
        match self.sid.as_str() {
            "S-1-5-18" => "SYSTEM".into(),
            "S-1-5-32-544" => "Administrators".into(),
            "S-1-5-32-545" => "Users".into(),
            "S-1-1-0" => "Everyone".into(),
            "S-1-5-11" => "Authenticated users".into(),
            "" => format!("ACE type {}", self.kind),
            _ => self.sid.clone(),
        }
    }
    fn description(&self,folder:bool) -> String {
        let ty = match self.kind { 0 => "Allow".into(), 1 => "Deny".into(), n => format!("Advanced type {n}") };
        let origin = if self.flags & 0x10 != 0 { "Inherited" } else { "Direct" };
        let rights=if matches!(self.kind,0|1){rights_caption(self.mask,folder)}else{"Advanced rule".into()};
        let scope=if folder{folder_scope_label(self.flags).map(|v|format!("{v} · ")).unwrap_or_default()}else{String::new()};
        format!("{ty} · {origin} · {scope}{rights} · 0x{:08X} · flags 0x{:02X} · {}", self.mask, self.flags, self.sid)
    }
}

// Human-readable rights in this entry only, not a calculation of effective access.
fn rights_caption(mask:u32,folder:bool)->String{
    if mask==0{return "No rights".into()}
    if mask==0x001f01ff{return "Full control".into()}
    let mut labels=Vec::new();
    for (bits,name) in [
        (1,if folder{"List folder"}else{"Read data"}),
        (2,if folder{"Create files"}else{"Write data"}),
        (4,if folder{"Create folders"}else{"Append data"}),
        (32,if folder{"Traverse"}else{"Execute"}),
        (0x10000,"Delete"),(0x40000,"Change permissions"),(0x80000,"Change owner"),
        (8,"Read EAs"),(16,"Write EAs"),(128,"Read attributes"),(256,"Write attributes"),
        (0x20000,"Read permissions"),(0x100000,"Synchronize"),
        (0x80000000,"Generic read"),(0x40000000,"Generic write"),(0x20000000,"Generic execute"),(0x10000000,"Generic all"),
    ]{if mask&bits!=0{labels.push(name)}}
    if mask&64!=0{labels.push(if folder{"Delete children"}else{"Other right"})}
    if mask&!(0xf01f01ff)!=0{labels.push("Other rights")}
    labels.join(", ")
}
fn u16_at(bytes: &[u8], i: usize) -> Option<u16> { Some(u16::from_le_bytes(bytes.get(i..i+2)?.try_into().ok()?)) }
fn u32_at(bytes: &[u8], i: usize) -> Option<u32> { Some(u32::from_le_bytes(bytes.get(i..i+4)?.try_into().ok()?)) }
fn sid_text(s: &[u8]) -> Option<String> {
    if s.len() < 8 || s[0] != 1 || s[1] > 15 || s.len() != 8 + usize::from(s[1]) * 4 { return None; }
    let authority = s[2..8].iter().fold(0u64, |a, b| (a << 8) | u64::from(*b));
    let mut text = format!("S-1-{authority}");
    for i in 0..usize::from(s[1]) { text.push_str(&format!("-{}", u32_at(s, 8 + i * 4)?)); }
    Some(text)
}

// The parser never interprets an unsupported ACE as a standard allow entry.
// Keep unknown ACEs verbatim, including their original order.
fn entries(bytes: &[u8]) -> Option<Vec<Ace>> {
    if bytes.len() < 8 || usize::from(u16_at(bytes, 2)?) != bytes.len() { return None; }
    let count = usize::from(u16_at(bytes, 4)?);
    let mut offset = 8;
    let mut out = Vec::new();
    for _ in 0..count {
        let head = bytes.get(offset..offset+4)?;
        let n = usize::from(u16_at(head, 2)?);
        if n < 4 || n % 4 != 0 { return None; }
        let a = bytes.get(offset..offset+n)?;
        let (kind, flags) = (a[0], a[1]);
        let mask = u32_at(a, 4).unwrap_or(0);
        let sid = if kind == 0 || kind == 1 { sid_text(a.get(8..)?)? } else { String::new() };
        out.push(Ace { offset, kind, flags, mask, sid });
        offset += n;
    }
    Some(out)
}
// Ignore only unused tail capacity; retain the ACL revision, ACE count, and every used ACE byte.
fn used_end(bytes: &[u8]) -> Option<usize> {
    let list = entries(bytes)?;
    match list.last() { Some(e) => Some(e.offset + usize::from(u16_at(bytes, e.offset + 2)?)), None => Some(8) }
}
fn same_acl(a: &Option<Vec<u8>>, b: &Option<Vec<u8>>) -> bool {
    match (a,b) {
        (None,None) => true,
        (Some(a),Some(b)) => {
            let (Some(x),Some(y))=(used_end(a),used_end(b)) else {return false};
            a[0] == b[0] && a.get(4..6) == b.get(4..6) && a.get(8..x) == b.get(8..y)
        }
        _ => false,
    }
}
/// Identity resolved by Windows for an explicitly entered account/group name.
/// This is not an effective-access calculation; authorization still uses the
/// frozen, reviewed SID, never the mutable display name.
#[derive(Clone,Debug,PartialEq,Eq)]
pub(super) struct Account {
    pub(super) name:String,
    pub(super) kind:&'static str,
    pub(super) sid:String,
}
fn safe_account_text(s:&str)->bool{
    !s.chars().any(|c|c.is_control()||matches!(c,'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}
pub(super) fn valid_account_query(s:&str)->bool{
    if s.is_empty()||s.encode_utf16().count()>128||s!=s.trim()||!safe_account_text(s)||s.contains(['*','?','/','\0',':']){return false}
    let mut parts=s.split('\\');
    let first=parts.next().unwrap_or_default();
    if first.is_empty()||first!=first.trim(){return false}
    if let Some(second)=parts.next(){
        if second.is_empty()||second!=second.trim()||parts.next().is_some(){return false}
    }
    true
}
fn account_kind(usage:i32)->Option<&'static str>{
    // SID_NAME_USE: user, group, alias (local group), or well-known group.
    match usage{1=>Some("User"),2=>Some("Group"),4=>Some("Local group"),5=>Some("Built-in group"),_=>None}
}
fn account_text(buf:&[u16])->Option<String>{
    let end=buf.iter().position(|&c|c==0)?;
    let out=String::from_utf16(&buf[..end]).ok()?;
    safe_account_text(&out).then_some(out)
}
/// Explicit name lookup, on a background worker. The local Windows security
/// authority may consult a connected domain; no enumeration or credentials.
pub(super) fn resolve_account(query:&str)->Result<Account,String>{
    use windows_sys::Win32::Security::{GetLengthSid,IsValidSid,LookupAccountNameW,LookupAccountSidW};
    if !valid_account_query(query){return Err("Enter one exact Windows account or group name.".into())}
    let name=winrust_common::wide(query);
    // Max binary SID: 8-byte header + 15 DWORD subauthorities. DWORD-aligned.
    let mut data=[0u32;17];
    let mut sid_len=(data.len()*4)as u32;
    let mut domain=[0u16;512];let mut domain_len=domain.len()as u32;
    let mut usage=0;
    if unsafe{LookupAccountNameW(std::ptr::null(),name.as_ptr(),data.as_mut_ptr().cast(),&mut sid_len,domain.as_mut_ptr(),&mut domain_len,&mut usage)}==0{
        return Err(format!("Windows could not resolve that account: {}",std::io::Error::last_os_error()))
    }
    let kind=account_kind(usage).ok_or("This is not a supported user or group account.")?;
    if !(8..=68).contains(&sid_len)||unsafe{IsValidSid(data.as_mut_ptr().cast())}==0{return Err("Windows returned an invalid account SID.".into())}
    let n=unsafe{GetLengthSid(data.as_mut_ptr().cast())}as usize;
    if n<8||n>sid_len as usize||n>68{return Err("Invalid account SID length.".into())}
    let sid=sid_text(unsafe{std::slice::from_raw_parts(data.as_ptr().cast::<u8>(),n)}).ok_or("Unsupported SID encoding.")?;
    if sid_bytes(&sid).is_none(){return Err("This SID is too long or unsupported for the permission review.".into())}
    // Resolve the exact binary SID back to a canonical display identity.
    // Do not use the input string as a claimed account identity.
    let mut resolved=[0u16;512];let mut resolved_len=resolved.len()as u32;
    let mut resolved_domain=[0u16;512];let mut rd_len=resolved_domain.len()as u32;let mut reverse_usage=0;
    if unsafe{LookupAccountSidW(std::ptr::null(),data.as_mut_ptr().cast(),resolved.as_mut_ptr(),&mut resolved_len,resolved_domain.as_mut_ptr(),&mut rd_len,&mut reverse_usage)}==0{
        return Err(format!("Windows could not confirm the account SID: {}",std::io::Error::last_os_error()))
    }
    if account_kind(reverse_usage)!=Some(kind){return Err("Account type changed during lookup. Try again.".into())}
    let resolved=account_text(&resolved).filter(|s|!s.is_empty()).ok_or("Unsupported account name.")?;
    let found_domain=account_text(&domain).ok_or("Unsupported account domain.")?;
    let canonical_domain=account_text(&resolved_domain).ok_or("Unsupported account domain.")?;
    if !found_domain.eq_ignore_ascii_case(&canonical_domain){return Err("Account domain changed during lookup. Use an exact qualified name.".into())}
    let canonical=if canonical_domain.is_empty(){resolved}else{format!("{canonical_domain}\\{resolved}")};
    if canonical.encode_utf16().count()>96{return Err("Account name is too long for the review. Use its exact SID instead.".into())}
    Ok(Account{name:canonical,kind,sid})
}
// The process-token SID is exact even if its friendly name is not resolved.
pub(super) fn process_account()->Result<Account,String>{
    let sid=super::shares::current_sid()?;
    if sid_bytes(&sid).is_none(){return Err("Current process account SID is not supported.".into())}
    Ok(Account{name:"Current WinRust account".into(),kind:"Process token user",sid})
}

// Accept only unambiguous canonical numeric SID spelling (no aliases, account
// discovery, or assumption this SID currently resolves to an account).
fn sid_bytes(text: &str) -> Option<Vec<u8>> {
    if text.len() > 96 { return None; }
    let mut parts = text.strip_prefix("S-1-")?.split('-');
    let authority: u64 = parts.next()?.parse().ok()?;
    if authority > 0xffff_ffff_ffff { return None; }
    let subs: Vec<u32> = parts.map(str::parse).collect::<Result<_,_>>().ok()?;
    if subs.is_empty() || subs.len() > 15 { return None; }
    let mut out = vec![1,subs.len() as u8];
    out.extend_from_slice(&authority.to_be_bytes()[2..]);
    for n in subs { out.extend_from_slice(&n.to_le_bytes()); }
    (sid_text(&out).as_deref() == Some(text)).then_some(out)
}

// Only insert into a standard explicit Deny/Allow prefix followed by an
// inherited suffix. Never reorder existing ACEs (including the inherited
// suffix, whose ancestry/ordering cannot be inferred from these bytes).
fn insertion_offset(bytes: &[u8],folder:bool) -> Option<usize> {
    let list = entries(bytes)?;
    let mut allow = false;
    let mut inherited = false;
    let mut end = 8;
    for ace in &list {
        if !matches!(ace.kind,0|1) {return None}
        if folder{
            if ace.flags&!0x1f!=0||(ace.flags&0x0c!=0&&ace.flags&3==0)||ace.mask&0xf000_0000!=0{return None}
        }else if !matches!(ace.flags,0|0x10){return None}
        if ace.flags&0x10!=0 { inherited = true; continue; }
        if inherited || (allow && ace.kind == 1) { return None; }
        allow |= ace.kind == 0;
        end = ace.offset + usize::from(u16_at(bytes,ace.offset+2)?);
    }
    Some(end)
}
// Folder-only edits require a canonical standard DACL and at least one
// existing effective Allow. Inheritable and inherited ACEs are read-only.
fn folder_acl_supported(bytes:&[u8])->bool{
    insertion_offset(bytes,true).is_some()&&entries(bytes).is_some_and(|list|
        list.iter().any(|a|a.kind==0&&a.flags&8==0&&a.mask!=0))
}
// Keep every existing rule at its exact position, changing only INHERITED_ACE
// to explicit. If conversion would put an explicit deny after an allow or
// otherwise make an unsupported DACL, refuse rather than reorder permissions.
fn protect_keep_rules(bytes:&[u8])->Option<Vec<u8>>{
    protect_keep_rules_scoped(bytes,false)
}
fn protect_keep_rules_scoped(bytes:&[u8],folder:bool)->Option<Vec<u8>>{
    let list=entries(bytes)?;
    if list.is_empty()||!list.iter().any(|a|a.kind==0&&a.mask!=0&&(!folder||a.flags&8==0)){return None}
    if folder&&!folder_acl_supported(bytes){return None}
    let mut seen_allow=false;let mut seen_inherited=false;
    let mut out=bytes.to_vec();
    for ace in list{
        if !matches!(ace.kind,0|1)||ace.mask&0xf000_0000!=0{return None}
        if folder{
            // Limit this conversion to standard concrete principals and valid
            // propagation flags; creator/SELF substitution is not reviewed.
            if sid_bytes(&ace.sid).is_none()||ace.sid.starts_with("S-1-3-")||ace.sid=="S-1-5-10"{return None}
        }else if !matches!(ace.flags,0|0x10){return None}
        if seen_allow&&ace.kind==1{return None}
        if seen_inherited&&ace.flags&0x10==0{return None}
        seen_allow|=ace.kind==0;
        seen_inherited|=ace.flags&0x10!=0;
        // Keep OI/CI/NP/IO exactly as reviewed for directory rules. Converting
        // from inherited to direct does not mean making an ACE folder-only.
        out[ace.offset+1]=ace.flags&!0x10;
    }
    if folder&&!folder_acl_supported(&out){return None}
    Some(out)
}
// Only preview ordinary effective file inheritance; refuse generic mapping,
// creator SID substitution, unsupported ACEs, and noncanonical explicit rules.
fn direct_enable_candidate(bytes:&[u8],folder:bool)->bool{
    (if folder{protect_keep_rules_scoped(bytes,true)}else{protect_keep_rules(bytes)}).is_some()&&
        entries(bytes).is_some_and(|list|list.iter().all(|a|
            if folder{a.flags&0x10==0&&a.mask&!0x001f01ff==0}else{a.flags==0}))
}
// Translate the documented ordinary ACE inheritance table for a container.
// OI alone is inherit-only on a folder unless NP stops it; CI yields an
// effective ACE, whose OI/CI flags survive only without NP.
fn folder_child_flags(flags:u8)->Option<u8>{
    if flags&2!=0{
        Some(0x10|if flags&4!=0{0}else{flags&3})
    }else if flags&1!=0&&flags&4==0{
        Some(0x19)
    }else{None}
}
fn single_link(file:&File)->bool{
    let mut i:BY_HANDLE_FILE_INFORMATION=unsafe{std::mem::zeroed()};
    (unsafe{GetFileInformationByHandle(file.as_raw_handle(),&mut i)!=0})&&i.nNumberOfLinks==1
}
fn derive_enable_acl(child:&[u8],parent:&[u8],folder:bool)->Option<Vec<u8>>{
    if !direct_enable_candidate(child,folder){return None}
    if folder&&!folder_acl_supported(parent){return None}
    let list=entries(parent)?;
    if list.is_empty(){return None}
    let mut inherited=false;let mut allow=false;
    let mut appended=Vec::new();let mut count=0;
    for a in list{
        if !matches!(a.kind,0|1)||a.flags&!0x1f!=0||
            (a.flags&0x0c!=0&&a.flags&3==0){return None}
        if a.flags&0x10!=0{inherited=true;}
        else{
            if inherited||(allow&&a.kind==1){return None}
            allow|=a.kind==0;
        }
        let flags=if folder{folder_child_flags(a.flags)}else if a.flags&1!=0{Some(0x10)}else{None};
        let Some(flags)=flags else{continue};
        if a.mask&!0x001f01ff!=0||a.sid.starts_with("S-1-3-")||sid_bytes(&a.sid).is_none()||
            (folder&&a.sid=="S-1-5-10"){return None}
        count+=1;if count>32{return None}
        let n=usize::from(u16_at(parent,a.offset+2)?);
        let at=appended.len();
        appended.extend_from_slice(parent.get(a.offset..a.offset+n)?);
        // File ACEs are effective only; folder ACEs retain the reviewed
        // subset of propagation flags according to the parent rule.
        appended[at+1]=flags;
    }
    let end=used_end(child)?;
    let planned=rewrite_acl(child,end,end,&appended,count)?;
    if folder&&!folder_acl_supported(&planned){return None}
    Some(planned)
}
fn rewrite_acl(bytes: &[u8], start: usize, end: usize, replacement: &[u8], count_delta: i32) -> Option<Vec<u8>> {
    let used = used_end(bytes)?;
    if start < 8 || start > end || end > used || replacement.len()%4 != 0 { return None; }
    let mut copy = Vec::with_capacity(used+replacement.len());
    copy.extend_from_slice(bytes.get(..start)?);
    copy.extend_from_slice(replacement);
    copy.extend_from_slice(bytes.get(end..used)?);
    let size = u16::try_from(copy.len()).ok()?;
    let count = u16::try_from(i32::from(u16_at(bytes,4)?)+count_delta).ok()?;
    copy[2..4].copy_from_slice(&size.to_le_bytes());
    copy[4..6].copy_from_slice(&count.to_le_bytes());
    entries(&copy)?;
    Some(copy)
}
fn added_acl(bytes: &[u8], sid: &str, wanted: u32, folder:bool) -> Option<Vec<u8>> {
    added_acl_scoped(bytes,sid,wanted,folder,0)
}
fn added_acl_scoped(bytes:&[u8],sid:&str,wanted:u32,folder:bool,flags:u8)->Option<Vec<u8>>{
    if wanted==0||wanted&!allow_mask(folder)!=0||!scope_compatible(wanted,folder,flags){return None}
    if wanted&EXTRA_ALLOW_MASK!=0&&(!concrete_scope_sid(sid)||critical_allow_sid(sid)||!deny_acl_supported(bytes,folder)){return None}
    if flags!=0&&(!folder||folder_scope_label(flags).is_none()||!concrete_scope_sid(sid)||critical_allow_sid(sid)){return None}
    let sid_data = sid_bytes(sid)?;
    if folder&&!folder_acl_supported(bytes){return None}
    let at = insertion_offset(bytes,folder)?;
    if entries(bytes)?.iter().any(|a| a.kind==0 && a.flags==flags && a.sid==sid) { return None; }
    let size = u16::try_from(8+sid_data.len()).ok()?;
    let mut ace = vec![0,flags]; // ACCESS_ALLOWED_ACE, explicit with reviewed scope
    ace.extend_from_slice(&size.to_le_bytes());
    ace.extend_from_slice(&wanted.to_le_bytes());
    ace.extend_from_slice(&sid_data);
    rewrite_acl(bytes,at,at,&ace,1)
}
fn removed_acl(bytes: &[u8], index: usize, folder:bool) -> Option<Vec<u8>> {
    if folder&&!folder_acl_supported(bytes){return None}
    let list = entries(bytes)?;
    let ace = list.get(index)?;
    // Never remove the last Allow, inherited/opaque entries, or the two
    // built-in critical principals in this bounded increment.
    if !ace.editable() || matches!(ace.sid.as_str(),"S-1-5-18"|"S-1-5-32-544") ||
        !list.iter().enumerate().any(|(i,a)|i!=index && a.kind==0 && a.mask!=0 && (!folder||a.flags&8==0)) { return None; }
    rewrite_acl(bytes,ace.offset,ace.offset+usize::from(u16_at(bytes,ace.offset+2)?),&[], -1)
}
fn changed_acl(bytes: &[u8], index: usize, wanted: u32) -> Option<Vec<u8>> {
    changed_acl_for(bytes,index,wanted,false)
}
fn changed_acl_for(bytes:&[u8],index:usize,wanted:u32,folder:bool)->Option<Vec<u8>>{
    let list = entries(bytes)?;
    let ace = list.get(index)?;
    if !ace.editable() || wanted == 0 || (wanted ^ ace.mask) & !allow_mask(folder) != 0 { return None; }
    if (wanted^ace.mask)&EXTRA_ALLOW_MASK!=0&&(!concrete_scope_sid(&ace.sid)||critical_allow_sid(&ace.sid)||!deny_acl_supported(bytes,folder)||!scope_compatible(wanted,folder,0)){return None}
    let mut copy = bytes.to_vec();
    copy[ace.offset+4..ace.offset+8].copy_from_slice(&wanted.to_le_bytes());
    Some(copy)
}

// Only bounded explicit Allow rules may change scope; never alter inherited
// or create duplicate entries, or change special principals or administrative rights.
fn changed_folder_scope(bytes:&[u8],index:usize,wanted:u32,flags:u8)->Option<Vec<u8>>{
    if !folder_acl_supported(bytes){return None}
    let list=entries(bytes)?;let ace=list.get(index)?;
    if ace.flags==0&&flags==0{return changed_acl_for(bytes,index,wanted,true)}
    if !ace.editable_folder_scope()||folder_scope_label(flags).is_none()||wanted==0||wanted&!allow_mask(true)!=0||!scope_compatible(wanted,true,flags){return None}
    if (wanted|ace.mask)&EXTRA_ALLOW_MASK!=0&&!deny_acl_supported(bytes,true){return None}
    if list.iter().enumerate().any(|(i,a)|i!=index&&a.kind==0&&a.flags==flags&&a.sid==ace.sid){return None}
    let mut out=bytes.to_vec();out[ace.offset+1]=flags;
    out[ace.offset+4..ace.offset+8].copy_from_slice(&wanted.to_le_bytes());
    folder_acl_supported(&out).then_some(out)
}
fn removed_folder_scope(bytes:&[u8],index:usize)->Option<Vec<u8>>{
    if !folder_acl_supported(bytes){return None}
    let list=entries(bytes)?;let ace=list.get(index)?;
    if ace.flags==0{return removed_acl(bytes,index,true)}
    if !ace.editable_folder_scope(){return None}
    let out=rewrite_acl(bytes,ace.offset,ace.offset+usize::from(u16_at(bytes,ace.offset+2)?),&[],-1)?;
    folder_acl_supported(&out).then_some(out)
}

#[derive(Clone, Debug)]
pub(super) struct Snapshot {
    identity: Identity,
    control: u16,
    sddl: String,
    owner_sid: Option<String>,
    group_sid: Option<String>,
    acl: Option<Vec<u8>>,
    pub(super) entries: Vec<Ace>,
}
impl Snapshot {
    fn same(&self, other: &Self) -> bool {
        self.identity == other.identity && self.control == other.control && self.sddl == other.sddl && self.owner_sid == other.owner_sid && self.group_sid == other.group_sid && same_acl(&self.acl,&other.acl)
    }
    fn owner_group(&self) -> (String, String) {
        let owner = self.sddl.strip_prefix("O:").map(|v| v.split("G:").next().unwrap_or(v).split("D:").next().unwrap_or(v)).unwrap_or("");
        let group = self.sddl.split("G:").nth(1).map(|v| v.split("D:").next().unwrap_or(v)).unwrap_or("");
        (if owner.is_empty() { "Unavailable".into() } else { principal(owner) },
         if group.is_empty() { "Unavailable".into() } else { principal(group) })
    }
    pub(super) fn rows(&self) -> Rows {
        let (owner, group) = self.owner_group();
        let status = if self.acl.is_none() { "No DACL / null DACL (not editable)".to_owned() }
            else { format!("{} · {} rules", if self.control & DACL_PROTECTED != 0 { "Inheritance disabled" } else { "Inheritance allowed" },self.entries.len()) };
        let mut rows = vec![row("Owner", owner), row("Primary group", group), row("Access rules", status)];
        rows.extend(self.entries.iter().map(|a| row(&a.label(), a.description(self.identity.attributes&0x10!=0))));
        rows.push(row("Advanced SDDL", self.sddl.clone()));
        rows
    }
    pub(super) fn can_disable_inheritance(&self)->bool{
        self.control&DACL_PROTECTED==0 &&
            self.owner_sid.is_some()&&self.group_sid.is_some()&&
            self.acl.as_ref().and_then(|a|protect_keep_rules_scoped(a,self.identity.attributes&0x10!=0)).is_some()
    }
    pub(super) fn can_enable_inheritance(&self)->bool{
        self.control&DACL_PROTECTED!=0&&self.owner_sid.is_some()&&self.group_sid.is_some()&&
            self.acl.as_ref().is_some_and(|a|direct_enable_candidate(a,self.identity.attributes&0x10!=0))
    }
    pub(super) fn can_change_owner(&self) -> bool {
        self.acl.is_some() &&
            self.owner_sid.as_deref().and_then(sid_bytes).is_some() && self.group_sid.is_some()
    }
    pub(super) fn can_add(&self) -> bool {
        let folder=self.identity.attributes&0x10!=0;
        self.acl.as_ref().is_some_and(|a|if folder{folder_acl_supported(a)}else{insertion_offset(a,false).is_some()})
    }
    pub(super) fn can_add_deny(&self)->bool{
        self.owner_sid.is_some()&&self.group_sid.is_some()&&
            self.acl.as_ref().is_some_and(|a|deny_acl_supported(a,self.identity.attributes&0x10!=0))
    }
    pub(super) fn editable_row(&self, row_index: usize) -> Option<usize> {
        let index = row_index.checked_sub(3)?;
        if self.identity.attributes&0x10!=0&&!self.acl.as_ref().is_some_and(|a|folder_acl_supported(a)){return None}
        let ace=self.entries.get(index)?;
        (ace.editable()||(self.identity.attributes&0x10!=0&&ace.editable_folder_scope())||
            (self.can_add_deny()&&(ace.editable_deny(self.identity.attributes&0x10!=0)||
                (self.identity.attributes&0x10!=0&&ace.editable_folder_deny())))).then_some(index)
    }
}

struct Local(*mut std::ffi::c_void);
impl Drop for Local {
    fn drop(&mut self) { if !self.0.is_null() { unsafe { LocalFree(self.0); } } }
}
fn open(path: &Path, edit: bool) -> Result<File, String> {
    OpenOptions::new().access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES | if edit { WRITE_DAC } else { 0 })
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | if edit { 0 } else { FILE_SHARE_DELETE })
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path).map_err(|e| format!("Cannot open permissions: {e}"))
}
fn identity(file: &File) -> Result<Identity, String> {
    let mut i: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut i) } == 0 {
        return Err(format!("Cannot read file identity: {}", std::io::Error::last_os_error()));
    }
    let index = (u64::from(i.nFileIndexHigh) << 32) | u64::from(i.nFileIndexLow);
    if index == 0 || i.dwFileAttributes & 0x400 != 0 { return Err("Permissions unavailable for this identity or reparse point.".into()); }
    Ok(Identity { volume: i.dwVolumeSerialNumber, index,
        created: (u64::from(i.ftCreationTime.dwHighDateTime) << 32) | u64::from(i.ftCreationTime.dwLowDateTime),
        attributes: i.dwFileAttributes & (0x10 | 0x400) })
}
// Security descriptor pointers are owned by the GetSecurityInfo allocation
// and are copied while that allocation is still live.
fn descriptor_sid(sid:*mut std::ffi::c_void)->Option<String>{
    use windows_sys::Win32::Security::{GetLengthSid,IsValidSid};
    if sid.is_null()||unsafe{IsValidSid(sid)}==0{return None}
    let n=unsafe{GetLengthSid(sid)}as usize;
    if !(8..=68).contains(&n){return None}
    sid_text(unsafe{std::slice::from_raw_parts(sid.cast::<u8>(),n)})
}
fn read_security(file: &File) -> Result<(Snapshot,Local), String> {
    let identity = identity(file)?;
    let mut sd = std::ptr::null_mut();
    let mut dacl: *mut ACL = std::ptr::null_mut();
    let mut owner=std::ptr::null_mut();let mut group=std::ptr::null_mut();
    unsafe {
        let code = GetSecurityInfo(file.as_raw_handle(), SE_FILE_OBJECT, INFO,
            &mut owner, &mut group, &mut dacl, std::ptr::null_mut(), &mut sd);
        let sd_owner = Local(sd.cast());
        if code != 0 || sd.is_null() { return Err(format!("Cannot read security descriptor (Windows error {code}).")); }
        let mut control = 0u16;
        let mut revision = 0u32;
        if GetSecurityDescriptorControl(sd, &mut control, &mut revision) == 0 { return Err("Cannot read security descriptor flags.".into()); }
        let mut text = std::ptr::null_mut();
        let mut len = 0;
        let ok = ConvertSecurityDescriptorToStringSecurityDescriptorW(sd, SDDL_REVISION_1, INFO, &mut text, &mut len);
        let _text = Local(text.cast());
        if ok == 0 || text.is_null() || len == 0 || len > 1_048_576 { return Err("Cannot read SDDL.".into()); }
        let sddl = String::from_utf16_lossy(std::slice::from_raw_parts(text, len as usize)).trim_end_matches('\0').to_owned();
        let acl = if dacl.is_null() { None } else {
            if IsValidAcl(dacl) == 0 { return Err("Invalid ACL.".into()); }
            let size = usize::from((*dacl).AclSize);
            if size < 8 { return Err("Invalid ACL size.".into()); }
            Some(std::slice::from_raw_parts(dacl.cast::<u8>(), size).to_vec())
        };
        let entries = match &acl { Some(a) => entries(a).ok_or("Unsupported ACL encoding.")?, None => Vec::new() };
        Ok((Snapshot { identity, control, sddl, owner_sid:descriptor_sid(owner), group_sid:descriptor_sid(group), acl, entries },sd_owner))
    }
}
fn snapshot(file:&File)->Result<Snapshot,String>{read_security(file).map(|(snapshot,_)|snapshot)}
pub(super) fn inspect(path: &Path) -> Result<Snapshot, String> { snapshot(&open(path, false)?) }

// Effective Access is a read-only descriptor evaluation, not a simulation of
// opening a file through a path. The exact duplicated process token supplies
// its actual group membership, deny-only groups, restrictions and privileges.
// We intentionally do not evaluate advanced/callback/conditional ACEs or
// generic/unknown masks and do not claim to include mandatory labels, shares,
// parent traversal, encryption, central policy, or sharing/lock state.
pub(super) struct AccessRight {
    pub(super) label:&'static str,
    pub(super) mask:u32,
    pub(super) granted:bool,
    pub(super) privilege:bool,
}
impl AccessRight {
    pub(super) fn status(&self)->&'static str{
        if self.granted{if self.privilege{"Granted via privilege"}else{"Granted"}}else{"Not granted"}
    }
}
pub(super) struct AccessReport {
    pub(super) sid:String,
    pub(super) named_user:Option<String>,
    pub(super) rights:Vec<AccessRight>,
    pub(super) null_dacl:bool,
}
impl AccessReport{
    pub(super) fn pages(&self)->usize{self.rights.len().div_ceil(7).max(1)}
    pub(super) fn copy_text(&self)->String{
        let mut out=String::from("Effective access (descriptor only)\r\n");
        if let Some(name)=&self.named_user{
            out.push_str(&format!("Named user: {name}\r\nWindows S4U authorization context SID: {}\r\nEstimate, not the user's actual logon token. No interactive/elevated token or privilege evaluation.\r\n",self.sid));
        }else{
            out.push_str(&format!("Current WinRust process SID: {}\r\n",self.sid));
        }
        if self.null_dacl{out.push_str("Null/absent DACL: no discretionary restriction.\r\n");}
        for right in &self.rights{
            out.push_str(&format!("{} (0x{:08X}): {}\r\n",right.label,right.mask,right.status()));
        }
        out.push_str("Not an actual file-open test. Excludes mandatory integrity, central policy, shares, parent access, encryption and file locks. Results apply only to the indicated authorization context.");
        out
    }
}
fn effective_rights(folder:bool)->Vec<(u32,&'static str)>{
    let specific=if folder{&FOLDER_RIGHTS}else{&RIGHTS};
    let mut rights=specific.to_vec();
    if folder{rights.push((64,"Delete children"));}
    rights.extend([(0x10000,"Delete this item"),(READ_CONTROL,"Read permissions"),
        (WRITE_DAC,"Change permissions"),(WRITE_OWNER,"Change owner"),(0x100000,"Synchronize")]);
    rights
}
fn effective_supported(snapshot:&Snapshot)->bool{
    if snapshot.owner_sid.is_none()||snapshot.group_sid.is_none(){return false}
    let folder=snapshot.identity.attributes&0x10!=0;
    // A null/absent DACL is deliberately reported as such, never confused
    // with the empty (non-null) ACL; AccessCheck decides the result.
    snapshot.entries.iter().all(|a|matches!(a.kind,0|1)&&a.mask&!0x001f01ff==0&&
        if folder{a.flags&!0x1f==0&&(a.flags&0x0c==0||a.flags&3!=0)}
        else{matches!(a.flags,0|0x10)})
}
struct AccessToken(windows_sys::Win32::Foundation::HANDLE);
impl Drop for AccessToken{
    fn drop(&mut self){if !self.0.is_null(){unsafe{windows_sys::Win32::Foundation::CloseHandle(self.0);}}}
}
fn current_access_token()->Result<(AccessToken,String),String>{
    use windows_sys::Win32::{Security::{DuplicateToken,GetTokenInformation,SecurityIdentification,TokenUser,TOKEN_USER,TOKEN_QUERY,TOKEN_DUPLICATE},
        System::Threading::{OpenProcessToken,GetCurrentProcess}};
    let mut raw=std::ptr::null_mut();
    if unsafe{OpenProcessToken(GetCurrentProcess(),TOKEN_QUERY|TOKEN_DUPLICATE,&mut raw)}==0{
        return Err(format!("Cannot read WinRust process token: {}",std::io::Error::last_os_error()))
    }
    let primary=AccessToken(raw);let mut duplicate=std::ptr::null_mut();
    // Identification token only: never impersonate, adjust privileges, or
    // change the primary token.
    if unsafe{DuplicateToken(primary.0,SecurityIdentification,&mut duplicate)}==0{
        return Err(format!("Cannot duplicate token for access review: {}",std::io::Error::last_os_error()))
    }
    let token=AccessToken(duplicate);
    let mut len=0u32;
    unsafe{GetTokenInformation(token.0,TokenUser,std::ptr::null_mut(),0,&mut len);}
    if len==0||len>65536{return Err("Cannot read evaluated token SID.".into())}
    let mut data=vec![0usize;(len as usize).div_ceil(size_of::<usize>())];
    if unsafe{GetTokenInformation(token.0,TokenUser,data.as_mut_ptr().cast(),len,&mut len)}==0||
        (len as usize)<size_of::<TOKEN_USER>(){
        return Err("Cannot read evaluated token SID.".into())
    }
    let user=unsafe{&*data.as_ptr().cast::<TOKEN_USER>()};
    let sid=descriptor_sid(user.User.Sid).filter(|sid|sid.len()<=96)
        .ok_or("Evaluated token SID cannot be displayed safely.")?;
    Ok((token,sid))
}
fn check_access_bit(sd:&Local,token:&AccessToken,mask:u32)->Result<(bool,bool),String>{
    use windows_sys::Win32::{Security::{AccessCheck,GENERIC_MAPPING,PRIVILEGE_SET},
        Storage::FileSystem::{FILE_GENERIC_READ,FILE_GENERIC_WRITE,FILE_GENERIC_EXECUTE,FILE_ALL_ACCESS}};
    let mut mapping=GENERIC_MAPPING{GenericRead:FILE_GENERIC_READ,GenericWrite:FILE_GENERIC_WRITE,
        GenericExecute:FILE_GENERIC_EXECUTE,GenericAll:FILE_ALL_ACCESS};
    let mut capacity=512usize.max(size_of::<PRIVILEGE_SET>());
    for _ in 0..2{
        let mut storage=vec![0usize;capacity.div_ceil(size_of::<usize>())];
        let mut len=capacity as u32;let mut granted=0u32;let mut status=0;
        let ok=unsafe{AccessCheck(sd.0,token.0,mask,&mut mapping,storage.as_mut_ptr().cast(),
            &mut len,&mut granted,&mut status)};
        if ok!=0{
            if (status!=0&&granted&mask!=mask)||(status==0&&granted!=0){
                return Err("Windows returned an inconsistent access result.".into())
            }
            // PRIVILEGE_SET starts with a DWORD count. The aligned zeroed
            // buffer remains live; only the initialized count is inspected.
            let used=unsafe{*storage.as_ptr().cast::<u32>()}!=0;
            return Ok((status!=0,status!=0&&used))
        }
        let err=std::io::Error::last_os_error();
        if err.raw_os_error()==Some(122)&&(len as usize)>capacity&&len<=65536{
            capacity=len as usize;continue
        }
        return Err(format!("Windows could not evaluate right 0x{mask:08X}: {err}"))
    }
    Err("Windows privilege result exceeded the review buffer.".into())
}
// Named-user evaluation is deliberately an S4U-based estimate. Windows
// must obtain group information via S4U; never fall back to SID-only,
// guessed groups or a partial directory account lookup.
use windows_sys::Win32::Security::Authorization::{
    AUTHZ_RESOURCE_MANAGER_HANDLE,AUTHZ_CLIENT_CONTEXT_HANDLE,AUTHZ_RM_FLAG_NO_AUDIT,
    AUTHZ_RM_FLAG_NO_CENTRAL_ACCESS_POLICIES,AUTHZ_REQUIRE_S4U_LOGON,
    AUTHZ_ACCESS_REQUEST,AUTHZ_ACCESS_REPLY,AuthzContextInfoUserSid,
    AuthzInitializeResourceManager,AuthzInitializeContextFromSid,AuthzGetInformationFromContext,
    AuthzAccessCheck,AuthzFreeContext,AuthzFreeResourceManager,
};
struct AuthzManager(AUTHZ_RESOURCE_MANAGER_HANDLE);
impl Drop for AuthzManager{
    fn drop(&mut self){if !self.0.is_null(){unsafe{AuthzFreeResourceManager(self.0);}}}
}
impl AuthzManager{
    fn new()->Result<Self,String>{
        let mut handle=std::ptr::null_mut();
        let ok=unsafe{AuthzInitializeResourceManager(AUTHZ_RM_FLAG_NO_AUDIT|AUTHZ_RM_FLAG_NO_CENTRAL_ACCESS_POLICIES,
            None,None,None,std::ptr::null(),&mut handle)};
        if ok==0||handle.is_null(){return Err(format!("Windows authorization manager unavailable: {}",std::io::Error::last_os_error()))}
        Ok(Self(handle))
    }
}
struct AuthzClient(AUTHZ_CLIENT_CONTEXT_HANDLE);
impl Drop for AuthzClient{
    fn drop(&mut self){if !self.0.is_null(){unsafe{AuthzFreeContext(self.0);}}}
}
// Drop the context before its manager; both are created and used entirely
// inside the checking worker. The application never obtains a logon session
// token for impersonation or executes an operation as the named user.
struct NamedAccessContext{client:AuthzClient,_manager:AuthzManager}
pub(super) fn effective_account_candidate(account:&Account)->bool{
    account.kind=="User"&&sid_bytes(&account.sid).is_some()
}
impl NamedAccessContext{
    fn from_account(account:&Account)->Result<Self,String>{
        if !effective_account_candidate(account){return Err("Choose a resolved Windows user. A group alone does not identify a user's access context.".into())}
        let sid=sid_bytes(&account.sid).ok_or("Unsupported account SID.")?;
        let mut aligned=vec![0u32;sid.len().div_ceil(4)];
        unsafe{std::ptr::copy_nonoverlapping(sid.as_ptr(),aligned.as_mut_ptr().cast::<u8>(),sid.len());}
        let manager=AuthzManager::new()?;
        let mut handle=std::ptr::null_mut();
        let identifier=windows_sys::Win32::Foundation::LUID{LowPart:0,HighPart:0};
        let ok=unsafe{AuthzInitializeContextFromSid(AUTHZ_REQUIRE_S4U_LOGON,aligned.as_mut_ptr().cast(),manager.0,
            std::ptr::null(),identifier,std::ptr::null(),&mut handle)};
        if ok==0||handle.is_null(){
            return Err(format!("Windows could not obtain the user's S4U group context: {}. No estimated rights are available.",std::io::Error::last_os_error()))
        }
        let result=Self{client:AuthzClient(handle),_manager:manager};
        if result.sid()?!=account.sid{return Err("Windows authorization context has a different SID. No result shown.".into())}
        Ok(result)
    }
    fn sid(&self)->Result<String,String>{
        use windows_sys::Win32::Security::TOKEN_USER;
        let mut len=0u32;
        unsafe{AuthzGetInformationFromContext(self.client.0,AuthzContextInfoUserSid,0,&mut len,std::ptr::null_mut());}
        if len==0||len>65536||(len as usize)<size_of::<TOKEN_USER>(){return Err("Windows could not verify the evaluated user SID.".into())}
        let mut data=vec![0usize;(len as usize).div_ceil(size_of::<usize>())];
        if unsafe{AuthzGetInformationFromContext(self.client.0,AuthzContextInfoUserSid,len,&mut len,data.as_mut_ptr().cast())}==0||
            (len as usize)<size_of::<TOKEN_USER>(){return Err("Evaluated user SID unavailable.".into())}
        let user=unsafe{&*data.as_ptr().cast::<TOKEN_USER>()};
        descriptor_sid(user.User.Sid).filter(|sid|sid.len()<=96).ok_or("Unsupported evaluated user SID.".into())
    }
    fn check(&self,sd:&Local,mask:u32)->Result<(bool,bool),String>{
        // Only specific rights and supported standard ACEs reach this call.
        // Authz does not receive generic file masks or an object hierarchy.
        let request=AUTHZ_ACCESS_REQUEST{DesiredAccess:mask,..Default::default()};
        let mut granted=0u32;let mut sacl=0u32;let mut error=u32::MAX;
        let mut reply=AUTHZ_ACCESS_REPLY{ResultListLength:1,GrantedAccessMask:&mut granted,
            SaclEvaluationResults:&mut sacl,Error:&mut error};
        let ok=unsafe{AuthzAccessCheck(0,self.client.0,&request,std::ptr::null_mut(),sd.0,
            std::ptr::null(),0,&mut reply,std::ptr::null_mut())};
        if ok==0{return Err(format!("Windows could not evaluate right 0x{mask:08X}: {}",std::io::Error::last_os_error()))}
        // Authz's per-result error (not the API return) distinguishes denied
        // access from a failed evaluation. We ask one specific access bit.
        match error{
            0 if granted&mask==mask=>Ok((true,false)),
            5 if granted&mask==0=>Ok((false,false)),
            _=>Err(format!("Windows returned an unavailable authorization result for right 0x{mask:08X} (error {error}).")),
        }
    }
}
pub(super) fn effective_current(path:&Path,expected:&Snapshot)->Result<AccessReport,String>{
    let (token,sid)=current_access_token()?;
    evaluate_effective(path,expected,sid,None,|sd,mask|check_access_bit(sd,&token,mask))
}
pub(super) fn effective_named(path:&Path,expected:&Snapshot,account:&Account)->Result<AccessReport,String>{
    // May consult a domain. Complete context creation first, without holding
    // no-delete locks or file handles during account/group resolution.
    let context=NamedAccessContext::from_account(account)?;
    evaluate_effective(path,expected,account.sid.clone(),Some(account.name.clone()),|sd,mask|context.check(sd,mask))
}
fn evaluate_effective(path:&Path,expected:&Snapshot,sid:String,named_user:Option<String>,
    mut check:impl FnMut(&Local,u32)->Result<(bool,bool),String>)->Result<AccessReport,String>{
    let (target,live,_locks)=super::versions::target(path)?;
    if identity(&live)?!=expected.identity{return Err("Selected item changed. Refresh Properties.".into())}
    // No WRITE_DAC, WRITE_OWNER, data access or privilege enablement.
    let file=open(&target.path,false)?;
    let (now,sd)=read_security(&file)?;
    if !expected.same(&now)||identity(&live)?!=now.identity{return Err("Item permissions changed. Refresh Properties.".into())}
    if !effective_supported(&now){return Err("Advanced, generic or unsupported ACL rules cannot be evaluated safely in this view.".into())}
    if named_user.is_some()&&now.entries.iter().any(|a|a.sid=="S-1-5-10"&&a.flags&8==0){
        return Err("An effective SELF principal needs an object-specific authorization context; no named-user result is available.".into())
    }
    let mut rights=Vec::new();
    for (mask,label) in effective_rights(now.identity.attributes&0x10!=0){
        let (granted,privilege)=check(&sd,mask)?;
        rights.push(AccessRight{label,mask,granted,privilege});
    }
    // The snapshot evaluated was the same descriptor returned by GetSecurityInfo.
    // Refuse stale results if a concurrent ACL edit is observed.
    if !now.same(&snapshot(&file)?){return Err("Permissions changed during the check. Refresh Properties.".into())}
    Ok(AccessReport{sid,named_user,rights,null_dacl:now.acl.is_none()})
}

fn fixed_ntfs_file(file: &File, id: Identity) -> bool {
    if id.attributes & 0x10 != 0 { return false; }
    let mut path = vec![0u16; 32768];
    let n = unsafe { GetFinalPathNameByHandleW(file.as_raw_handle(), path.as_mut_ptr(), path.len() as u32, 0) } as usize;
    if n == 0 || n >= path.len() { return false; }
    let path = String::from_utf16_lossy(&path[..n]);
    let Some(dos) = path.strip_prefix(r"\\?\") else { return false; };
    let b = dos.as_bytes();
    if b.len() < 3 || !b[0].is_ascii_alphabetic() || &b[1..3] != b":\\" || dos[3..].contains(':') { return false; }
    let root = wide_os(Path::new(&dos[..3]));
    if unsafe { GetDriveTypeW(root.as_ptr()) } != 3 { return false; }
    let mut fs = [0u16; 32];
    let ok = unsafe { GetVolumeInformationByHandleW(file.as_raw_handle(), std::ptr::null_mut(), 0,
        std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), fs.as_mut_ptr(), fs.len() as u32) };
    ok != 0 && String::from_utf16_lossy(&fs).trim_end_matches('\0').eq_ignore_ascii_case("NTFS")
}

// Request only WRITE_OWNER, not WRITE_DAC; Windows checks the current token
// and the requested new SID. Never enable SeTakeOwnership/SeRestorePrivilege.
fn open_owner(path:&Path,folder:bool)->Result<File,String>{
    OpenOptions::new().access_mode(READ_CONTROL|FILE_READ_ATTRIBUTES|WRITE_OWNER)
        .share_mode(FILE_SHARE_READ|FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT|if folder{FILE_FLAG_BACKUP_SEMANTICS}else{0})
        .open(path).map_err(|e|format!("Cannot open item with change-owner permission: {e}"))
}
fn owner_set(file:&File,sid:&str)->Result<(),String>{
    let bytes=sid_bytes(sid).ok_or("Unsupported owner SID.")?;
    let mut aligned=[0u32;17];
    unsafe{
        std::ptr::copy_nonoverlapping(bytes.as_ptr(),aligned.as_mut_ptr().cast::<u8>(),bytes.len());
        let code=SetSecurityInfo(file.as_raw_handle(),SE_FILE_OBJECT,OWNER_SECURITY_INFORMATION,
            aligned.as_mut_ptr().cast(),std::ptr::null_mut(),std::ptr::null_mut(),std::ptr::null_mut());
        if code!=0{return Err(format!("Windows refused the owner change (error {code}). Required rights or eligible owner may be missing."))}
    }
    Ok(())
}
fn verified_owner_change(before:&Snapshot,after:&Snapshot,wanted:&str)->bool{
    // The owner-defaulted bit may be normalized when an owner is explicitly
    // assigned. Other retrieved security descriptor control bits must match.
    before.identity==after.identity && after.owner_sid.as_deref()==Some(wanted)
        && before.group_sid==after.group_sid && (before.control^after.control)&!0x1==0
        && same_acl(&before.acl,&after.acl)
}
pub(super) struct OwnerEdit{file:File,expected:Snapshot,pub(super) account:Account,_parent_locks:Vec<File>}
impl OwnerEdit{
    pub(super) fn begin(path:&Path,expected:&Snapshot,account:Account)->Result<Self,String>{
        if !expected.can_change_owner()||sid_bytes(&account.sid).is_none(){return Err("Owner editing is not supported for this item or identity.".into())}
        if expected.owner_sid.as_deref()==Some(account.sid.as_str()){return Err("This account already owns the selected item.".into())}
        // Shared verified-path guard rejects volume roots and reparse points
        // in every path component. Keep the ancestor and attribute handles
        // without delete sharing until the same-handle owner review finishes.
        let (target,live,mut parent_locks)=super::versions::target(path)?;
        if identity(&live)?!=expected.identity{return Err("Selected item changed. Refresh Properties.".into())}
        let folder=expected.identity.attributes&0x10!=0;
        let file=open_owner(&target.path,folder)?;
        let now=snapshot(&file)?;
        if identity(&live)?!=now.identity||!expected.same(&now){return Err("Item identity or permissions changed. Refresh Properties.".into())}
        parent_locks.push(live);
        Ok(Self{file,expected:now,account,_parent_locks:parent_locks})
    }
    pub(super) fn folder(&self)->bool{self.expected.identity.attributes&0x10!=0}
    pub(super) fn old_sid(&self)->&str{self.expected.owner_sid.as_deref().unwrap_or("")}
    pub(super) fn save(&self)->Result<(),String>{
        let now=snapshot(&self.file)?;
        if !self.expected.same(&now){return Err("Owner or permissions changed during review. Cancel and refresh.".into())}
        owner_set(&self.file,&self.account.sid)?;
        let after=snapshot(&self.file).map_err(|e|format!("Windows accepted the owner change, but verification failed: {e}. Refresh and review."))?;
        if !verified_owner_change(&now,&after,&self.account.sid){return Err("Windows accepted the owner change, but the retrieved descriptor differs from the review. Refresh; no automatic rollback.".into())}
        Ok(())
    }
}

// Single-file protection, retaining all reviewed rights and ACE order. Never
// set DACL protection on a directory: Windows can propagate DACL changes.
pub(super) struct InheritanceEdit{
    file:File, expected:Snapshot, planned:Vec<u8>, folder_path:Option<PathBuf>, _parent_locks:Vec<File>,
}
impl InheritanceEdit{
    pub(super) fn begin(path:&Path,expected:&Snapshot)->Result<Self,String>{
        if !expected.can_disable_inheritance(){return Err("This item's inheritance cannot be safely disabled here.".into())}
        let (target,live,mut parent_locks)=super::versions::target(path)?;
        if identity(&live)?!=expected.identity{return Err("Selected item changed. Refresh Properties.".into())}
        let file=open(&target.path,true)?;
        let now=snapshot(&file)?;
        let folder=now.identity.attributes&0x10!=0;
        if !expected.same(&now)||identity(&live)?!=now.identity||!now.can_disable_inheritance()||(!folder&&!single_link(&file)){
            return Err("Item permissions changed or the file has multiple hard links. Refresh Properties.".into())
        }
        let planned=now.acl.as_ref().and_then(|a|protect_keep_rules_scoped(a,folder)).ok_or("Unsupported permission ordering or ACE type.")?;
        parent_locks.push(live);
        Ok(Self{file,expected:now,planned,folder_path:folder.then_some(target.path),_parent_locks:parent_locks})
    }
    pub(super) fn folder(&self)->bool{self.folder_path.is_some()}
    pub(super) fn counts(&self)->(usize,usize){
        let inherited=self.expected.entries.iter().filter(|a|a.flags&0x10!=0).count();
        (self.expected.entries.len()-inherited,inherited)
    }
    pub(super) fn save(&self)->Result<(),String>{
        // Only the selected folder receives a protected DACL. The exclusive
        // directory-list handle prevents SetSecurityInfo from writing children.
        let exclusive=match &self.folder_path{Some(path)=>Some(open_folder_exclusive(path)?),None=>None};
        let file=exclusive.as_ref().unwrap_or(&self.file);
        let now=snapshot(file)?;
        if !self.expected.same(&now)||!now.can_disable_inheritance()||(!self.folder()&&!single_link(file)){
            return Err("Item or inheritance state changed. Cancel and refresh.".into())
        }
        let mut aligned=vec![0u32;self.planned.len().div_ceil(4)];
        let dacl=aligned.as_mut_ptr().cast::<ACL>();
        unsafe{
            std::ptr::copy_nonoverlapping(self.planned.as_ptr(),dacl.cast::<u8>(),self.planned.len());
            if IsValidAcl(dacl)==0{return Err("Converted access rules failed ACL validation.".into())}
            let code=SetSecurityInfo(file.as_raw_handle(),SE_FILE_OBJECT,DACL_SECURITY_INFORMATION|DACL_PROTECTION_INFO,
                std::ptr::null_mut(),std::ptr::null_mut(),dacl,std::ptr::null_mut());
            if code!=0{return Err(format!("Windows refused to disable inheritance (error {code})."))}
        }
        let after=snapshot(file).map_err(|e|format!("Windows accepted the change but verification failed: {e}. Refresh and review."))?;
        // DACL protection/auto-inherit/defaulted flags may be normalized by
        // Windows. Verify all other retrieved control bits and every ACE byte.
        const DACL_CONTROL_CHANGE:u16=DACL_PROTECTED|0x0400|0x0100|0x0008;
        if after.identity!=now.identity||after.owner_sid!=now.owner_sid||after.group_sid!=now.group_sid||
            after.control&DACL_PROTECTED==0||(after.control^now.control)&!DACL_CONTROL_CHANGE!=0||
            !same_acl(&after.acl,&Some(self.planned.clone()))||(!self.folder()&&!single_link(file)){
            return Err("Windows accepted the inheritance change, but verification found a different descriptor. Refresh and review; no automatic rollback.".into())
        }
        Ok(())
    }
}

pub(super) struct EnableInheritanceEdit{
    file:File,expected:Snapshot,parent:File,parent_expected:Snapshot,
    planned:Vec<u8>,rules:Vec<Ace>,folder_path:Option<PathBuf>,_parent_locks:Vec<File>,pub(super) page:usize,
}
impl EnableInheritanceEdit{
    pub(super) fn begin(path:&Path,expected:&Snapshot)->Result<Self,String>{
        if !expected.can_enable_inheritance(){return Err("This item's inheritance cannot be safely enabled here.".into())}
        let (target,live,mut parent_locks)=super::versions::target(path)?;
        if identity(&live)?!=expected.identity{return Err("Selected item changed. Refresh Properties.".into())}
        let file=open(&target.path,true)?;
        let now=snapshot(&file)?;
        let folder=now.identity.attributes&0x10!=0;
        if !folder&&!single_link(&file){return Err("Files with multiple hard links or an unknown link count are unsupported.".into())}
        if !expected.same(&now)||identity(&live)?!=now.identity||!now.can_enable_inheritance(){
            return Err("Item identity or permissions changed. Refresh Properties.".into())
        }
        let parent_path=target.path.parent().ok_or("Cannot resolve parent folder.")?;
        let parent=open(parent_path,false)?;
        let parent_expected=snapshot(&parent)?;
        let locked=parent_locks.last().ok_or("Parent folder is not locked.")?;
        if parent_expected.identity!=identity(locked)?||parent_expected.identity.attributes&0x10==0||
            parent_expected.identity.volume!=now.identity.volume{
            return Err("Parent folder identity changed. Refresh Properties.".into())
        }
        let child_acl=now.acl.as_ref().ok_or("Item DACL unavailable.")?;
        let parent_acl=parent_expected.acl.as_ref().ok_or("Parent DACL unavailable.")?;
        let planned=derive_enable_acl(child_acl,parent_acl,folder)
            .ok_or("Parent or selected item contains unsupported access rules; inheritance was not changed.")?;
        let rules=entries(&planned).ok_or("Invalid reviewed ACL.")?
            .into_iter().skip(now.entries.len()).collect();
        parent_locks.push(live);
        Ok(Self{file,expected:now,parent,parent_expected,planned,rules,folder_path:folder.then_some(target.path),_parent_locks:parent_locks,page:0})
    }
    pub(super) fn counts(&self)->(usize,usize){(self.expected.entries.len(),self.rules.len())}
    pub(super) fn rules(&self)->&[Ace]{&self.rules}
    pub(super) fn folder(&self)->bool{self.folder_path.is_some()}
    pub(super) fn page_size(&self)->usize{if self.folder(){2}else{3}}
    pub(super) fn pages(&self)->usize{self.rules.len().div_ceil(self.page_size()).max(1)}
    pub(super) fn save(&self)->Result<(),String>{
        // Prevent propagation to existing descendants during this save.
        // The reviewed target and ancestor handles remain held.
        let exclusive=match &self.folder_path{Some(path)=>Some(open_folder_exclusive(path)?),None=>None};
        let file=exclusive.as_ref().unwrap_or(&self.file);
        let now=snapshot(file)?;
        if !self.expected.same(&now)||!now.can_enable_inheritance()||(!self.folder()&&!single_link(file))||
            !self.parent_expected.same(&snapshot(&self.parent)?){
            return Err("Item or parent permissions changed. Cancel and refresh.".into())
        }
        let mut aligned=vec![0u32;self.planned.len().div_ceil(4)];
        let dacl=aligned.as_mut_ptr().cast::<ACL>();
        unsafe{
            std::ptr::copy_nonoverlapping(self.planned.as_ptr(),dacl.cast::<u8>(),self.planned.len());
            if IsValidAcl(dacl)==0{return Err("Reviewed access rules failed ACL validation.".into())}
            let code=SetSecurityInfo(file.as_raw_handle(),SE_FILE_OBJECT,DACL_SECURITY_INFORMATION|DACL_UNPROTECTION_INFO,
                std::ptr::null_mut(),std::ptr::null_mut(),dacl,std::ptr::null_mut());
            if code!=0{return Err(format!("Windows refused to enable inheritance (error {code})."))}
        }
        let after=snapshot(file).map_err(|e|format!("Windows accepted the change but verification failed: {e}. Refresh and review."))?;
        let parent_after=snapshot(&self.parent).map_err(|e|format!("Windows accepted the change but parent verification failed: {e}. Refresh and review."))?;
        const DACL_CONTROL_CHANGE:u16=DACL_PROTECTED|0x0400|0x0100|0x0008;
        if after.identity!=now.identity||after.owner_sid!=now.owner_sid||after.group_sid!=now.group_sid||
            after.control&DACL_PROTECTED!=0||(after.control^now.control)&!DACL_CONTROL_CHANGE!=0||
            !same_acl(&after.acl,&Some(self.planned.clone()))||!self.parent_expected.same(&parent_after)||(!self.folder()&&!single_link(file)){
            return Err("Windows accepted the inheritance change, but verification found different permissions. Refresh and review; no automatic rollback.".into())
        }
        Ok(())
    }
}

// Only standard explicit Deny for one ordinary file or folder, with data/attribute
// rights. No DELETE/WRITE_DAC/WRITE_OWNER deny, inherited ACE edits or propagation.
fn deny_acl_supported(bytes:&[u8],folder:bool)->bool{
    insertion_offset(bytes,folder).is_some()&&entries(bytes).is_some_and(|rules|
        rules.iter().all(|a|a.mask&0xf000_0000==0)&&rules.iter().any(|a|
            a.kind==0&&a.mask!=0&&(!folder||a.flags&8==0)))
}
fn ordinary_user_sid(sid:&str)->bool{
    if sid_bytes(sid).is_none(){return false}
    let Some(rest)=sid.strip_prefix("S-1-5-21-")else{return false};
    let parts:Vec<_>=rest.split('-').collect();
    parts.len()==4&&parts[3].parse::<u32>().is_ok_and(|rid|rid>=1000)
}
pub(super) fn deny_account_candidate(account:&Account)->bool{
    account.kind=="User"&&ordinary_user_sid(&account.sid)
}
fn can_strengthen_deny(snapshot:&Snapshot,sid:&str)->Result<(),String>{
    if !ordinary_user_sid(sid)||snapshot.owner_sid.as_deref()==Some(sid)||
        snapshot.group_sid.as_deref()==Some(sid)||process_account()?.sid==sid{
        return Err("New or stronger Deny rules require another ordinary user, not the owner, primary group or current WinRust account.".into())
    }
    Ok(())
}
fn added_deny_acl(bytes:&[u8],sid:&str,wanted:u32,folder:bool)->Option<Vec<u8>>{
    added_deny_acl_scoped(bytes,sid,wanted,folder,0)
}
fn added_deny_acl_scoped(bytes:&[u8],sid:&str,wanted:u32,folder:bool,flags:u8)->Option<Vec<u8>>{
    if !deny_acl_supported(bytes,folder)||wanted==0||wanted&!deny_mask(folder)!=0||!scope_compatible(wanted,folder,flags)||!ordinary_user_sid(sid){return None}
    if flags!=0&&(!folder||folder_scope_label(flags).is_none()||!concrete_scope_sid(sid)){return None}
    let list=entries(bytes)?;
    // Only one explicit Deny per verified SID; require review of an existing
    // rule rather than combining multiple different scopes behind the user's back.
    if list.iter().any(|a|a.kind==1&&a.flags&0x10==0&&a.sid==sid){return None}
    // Existing explicit denies retain their order; append at the end of
    // that prefix, before any explicit allows or inherited entries.
    let mut at=8;
    for a in list.iter().take_while(|a|a.kind==1&&a.flags&0x10==0){
        at=a.offset+usize::from(u16_at(bytes,a.offset+2)?);
    }
    let sid=sid_bytes(sid)?;
    let mut ace=vec![1,flags];
    ace.extend_from_slice(&u16::try_from(8+sid.len()).ok()?.to_le_bytes());
    ace.extend_from_slice(&wanted.to_le_bytes());ace.extend_from_slice(&sid);
    rewrite_acl(bytes,at,at,&ace,1)
}
fn changed_deny_acl(bytes:&[u8],index:usize,wanted:u32,can_strengthen:bool,folder:bool)->Option<Vec<u8>>{
    if !deny_acl_supported(bytes,folder)||wanted==0||wanted&!deny_mask(folder)!=0{return None}
    let list=entries(bytes)?;let ace=list.get(index)?;
    if !ace.editable_deny(folder)||(!can_strengthen&&wanted&!ace.mask!=0){return None}
    let mut out=bytes.to_vec();out[ace.offset+4..ace.offset+8].copy_from_slice(&wanted.to_le_bytes());Some(out)
}
fn removed_deny_acl(bytes:&[u8],index:usize,folder:bool)->Option<Vec<u8>>{
    if !deny_acl_supported(bytes,folder){return None}
    let list=entries(bytes)?;let ace=list.get(index)?;
    if !ace.editable_deny(folder){return None}
    rewrite_acl(bytes,ace.offset,ace.offset+usize::from(u16_at(bytes,ace.offset+2)?),&[],-1)
}
// A scoped rule can deny an ordinary user's selected data/attribute rights.
// Existing rows without a freshly verified user may only reduce/remove the
// exact existing Deny; changing scope needs the verified account flow.
fn changed_deny_scope(bytes:&[u8],index:usize,wanted:u32,can_strengthen:bool,flags:u8)->Option<Vec<u8>>{
    if !deny_acl_supported(bytes,true)||wanted==0||wanted&!deny_mask(true)!=0||!scope_compatible(wanted,true,flags)||folder_scope_label(flags).is_none(){return None}
    let list=entries(bytes)?;let ace=list.get(index)?;
    let stronger=wanted&!ace.mask!=0||flags!=ace.flags;
    if stronger&&(!can_strengthen||!ordinary_user_sid(&ace.sid)){return None}
    if ace.flags==0&&flags==0{return changed_deny_acl(bytes,index,wanted,can_strengthen,true)}
    if !ace.editable_folder_deny(){return None}
    if flags!=ace.flags&&list.iter().enumerate().any(|(i,a)|i!=index&&a.kind==1&&a.flags&0x10==0&&a.sid==ace.sid){return None}
    let mut out=bytes.to_vec();out[ace.offset+1]=flags;
    out[ace.offset+4..ace.offset+8].copy_from_slice(&wanted.to_le_bytes());
    deny_acl_supported(&out,true).then_some(out)
}
fn removed_deny_scope(bytes:&[u8],index:usize)->Option<Vec<u8>>{
    if !deny_acl_supported(bytes,true){return None}
    let list=entries(bytes)?;let ace=list.get(index)?;
    if ace.flags==0{return removed_deny_acl(bytes,index,true)}
    if !ace.editable_folder_deny(){return None}
    rewrite_acl(bytes,ace.offset,ace.offset+usize::from(u16_at(bytes,ace.offset+2)?),&[],-1)
}
pub(super) struct DenyEdit{
    file:File,expected:Snapshot,ace:Ace,operation:Operation,
    pub(super) wanted:u32,pub(super) advanced:bool,pub(super) scope_immediate:bool,can_strengthen:bool,folder_path:Option<PathBuf>,scope:u8,_parent_locks:Vec<File>,
}
impl DenyEdit{
    pub(super) fn preview_rule(&self)->Option<Ace>{
        (self.folder()&&matches!(self.operation,Operation::Modify(_))&&self.wanted==self.ace.mask&&self.scope==self.ace.flags&&propagation_rule(&self.ace)).then(||self.ace.clone())
    }
    fn review(path:&Path,expected:&Snapshot)->Result<(File,Snapshot,Option<PathBuf>,Vec<File>),String>{
        if !expected.can_add_deny(){return Err("Deny editing requires a supported ordinary file or folder ACL.".into())}
        let (target,live,mut locks)=super::versions::target(path)?;
        if identity(&live)?!=expected.identity{return Err("Selected item changed. Refresh Properties.".into())}
        let file=open(&target.path,true)?;
        let now=snapshot(&file)?;
        let folder=now.identity.attributes&0x10!=0;
        if !expected.same(&now)||identity(&live)?!=now.identity||!now.can_add_deny()||(!folder&&!single_link(&file)){
            return Err("Item permissions changed or the file has multiple hard links. Refresh Properties.".into())
        }
        locks.push(live);Ok((file,now,folder.then_some(target.path),locks))
    }
    pub(super) fn folder(&self)->bool{self.folder_path.is_some()}
    pub(super) fn rights(&self)->&'static [(u32,&'static str);8]{if self.folder(){&FOLDER_RIGHTS}else{&RIGHTS}}
    pub(super) fn extra_rights(&self)->&'static [(u32,&'static str)]{&DENY_EXTRA[..if self.folder(){2}else{1}]}
    pub(super) fn begin_for_account(path:&Path,expected:&Snapshot,account:&Account)->Result<Self,String>{
        if !deny_account_candidate(account){return Err("Choose an exact, resolved ordinary Windows user; groups and built-in accounts cannot receive new Deny rules here.".into())}
        let (file,current,folder_path,_parent_locks)=Self::review(path,expected)?;
        can_strengthen_deny(&current,&account.sid)?;
        let folder=folder_path.is_some();
        let matches:Vec<_>=current.entries.iter().enumerate().filter(|(_,a)|a.kind==1&&a.flags&0x10==0&&a.sid==account.sid).collect();
        let (ace,operation,wanted)=match matches.as_slice(){
            []=> (Ace{offset:0,kind:1,flags:0,mask:0,sid:account.sid.clone()},Operation::Add,0),
            [(index,ace)] if ace.editable_deny(folder)||(folder&&ace.editable_folder_deny())=>( (**ace).clone(),Operation::Modify(*index),ace.mask),
            _=>return Err("Multiple or unsupported explicit Deny entries for this account. No changes made.".into()),
        };
        let scope=ace.flags;
        Ok(Self{file,expected:current,ace,operation,wanted,advanced:false,scope_immediate:scope&4!=0,can_strengthen:true,folder_path,scope,_parent_locks})
    }
    pub(super) fn begin_existing(path:&Path,expected:&Snapshot,index:usize)->Result<Self,String>{
        let folder=expected.identity.attributes&0x10!=0;
        let ace=expected.entries.get(index).filter(|a|a.editable_deny(folder)||(folder&&a.editable_folder_deny())).ok_or("This Deny rule is not editable.")?.clone();
        let (file,current,folder_path,_parent_locks)=Self::review(path,expected)?;
        let wanted=ace.mask;
        let scope=ace.flags;
        Ok(Self{file,expected:current,ace,operation:Operation::Modify(index),wanted,advanced:false,scope_immediate:scope&4!=0,can_strengthen:false,folder_path,scope,_parent_locks})
    }
    pub(super) fn ace(&self)->&Ace{&self.ace}
    pub(super) fn adding(&self)->bool{self.operation==Operation::Add}
    pub(super) fn removing(&self)->bool{matches!(self.operation,Operation::Remove(_))}
    pub(super) fn can_remove(&self)->bool{matches!(self.operation,Operation::Modify(_))}
    pub(super) fn review_remove(&mut self){if let Operation::Modify(i)=self.operation{self.operation=Operation::Remove(i);self.wanted=0;}}
    pub(super) fn can_toggle(&self,bit:u32)->bool{
        !self.removing()&&self.rights().iter().chain(self.extra_rights()).any(|(b,_)|*b==bit)&&(self.can_strengthen||self.ace.mask&bit!=0)&&scope_compatible(self.wanted^bit,self.folder(),self.scope)
    }
    pub(super) fn toggle(&mut self,bit:u32){if self.can_toggle(bit){self.wanted^=bit}}
    pub(super) fn scope_label(&self)->&'static str{folder_scope_label(self.scope).unwrap_or("Unsupported scope")}
    pub(super) fn original_scope_label(&self)->&'static str{folder_scope_label(self.ace.flags).unwrap_or("Unsupported scope")}
    pub(super) fn selected_scope(&self)->u8{self.scope}
    pub(super) fn can_choose_scope(&self)->bool{self.folder()&&self.can_strengthen&&!self.removing()}
    pub(super) fn scope_available(&self,flags:u8)->bool{
        if !self.can_choose_scope(){return false}
        let Some(bytes)=self.expected.acl.as_ref()else{return false};
        match self.operation{
            Operation::Add=>added_deny_acl_scoped(bytes,&self.ace.sid,self.wanted.max(1),true,flags).is_some(),
            Operation::Modify(i)=>changed_deny_scope(bytes,i,if self.wanted==0{self.ace.mask}else{self.wanted},true,flags).is_some(),
            _=>false,
        }
    }
    pub(super) fn choose_scope(&mut self,flags:u8){if self.scope_available(flags){self.scope=flags;self.scope_immediate=flags&4!=0;}}
    fn planned(&self,bytes:&[u8])->Option<Vec<u8>>{
        match self.operation{
            Operation::Add if self.can_strengthen&&self.scope==0=>added_deny_acl(bytes,&self.ace.sid,self.wanted,self.folder()),
            Operation::Add if self.can_strengthen=>added_deny_acl_scoped(bytes,&self.ace.sid,self.wanted,self.folder(),self.scope),
            Operation::Modify(i) if self.folder()=>changed_deny_scope(bytes,i,self.wanted,self.can_strengthen,self.scope),
            Operation::Modify(i)=>changed_deny_acl(bytes,i,self.wanted,self.can_strengthen,false),
            Operation::Remove(i) if self.folder()=>removed_deny_scope(bytes,i),
            Operation::Remove(i)=>removed_deny_acl(bytes,i,false),
            _=>None,
        }
    }
    pub(super) fn can_review(&self)->bool{
        (self.removing()||self.wanted!=0&&(self.wanted!=self.ace.mask||self.scope!=self.ace.flags))&&
            self.expected.acl.as_ref().is_some_and(|a|self.planned(a).is_some())
    }
    pub(super) fn can_strengthen(&self)->bool{self.can_strengthen}
    pub(super) fn save(&self)->Result<(),String>{
        if !self.can_review(){return Err("No Deny change to confirm.".into())}
        // Match folder Allow: hold the exclusive directory-list handle only
        // while saving, so SetSecurityInfo does not propagate to descendants.
        let exclusive=match &self.folder_path{Some(path)=>Some(open_folder_exclusive(path)?),None=>None};
        let file=exclusive.as_ref().unwrap_or(&self.file);
        let now=snapshot(file)?;
        if !self.expected.same(&now)||!now.can_add_deny()||(!self.folder()&&!single_link(file)){
            return Err("Item or permissions changed during review. Cancel and refresh.".into())
        }
        if !self.removing()&&self.can_strengthen&&(self.wanted&!self.ace.mask!=0||self.scope!=self.ace.flags){
            can_strengthen_deny(&now,&self.ace.sid)?
        }
        let original=now.acl.as_ref().ok_or("DACL unavailable.")?;
        let changed=self.planned(original).ok_or("Unsupported Deny change. No permissions saved.")?;
        let mut aligned=vec![0u32;changed.len().div_ceil(4)];
        let dacl=aligned.as_mut_ptr().cast::<ACL>();
        unsafe{
            std::ptr::copy_nonoverlapping(changed.as_ptr(),dacl.cast::<u8>(),changed.len());
            if IsValidAcl(dacl)==0{return Err("Reviewed Deny ACL failed validation.".into())}
            let code=SetSecurityInfo(file.as_raw_handle(),SE_FILE_OBJECT,DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(),std::ptr::null_mut(),dacl,std::ptr::null_mut());
            if code!=0{return Err(format!("Windows refused the Deny change (error {code})."))}
        }
        let after=snapshot(file).map_err(|e|format!("Windows accepted the change but verification failed: {e}. Refresh and review."))?;
        if after.identity!=now.identity||after.owner_sid!=now.owner_sid||after.group_sid!=now.group_sid||
            (after.control^now.control)&!(0x0400|0x0100|0x0008)!=0||
            !same_acl(&after.acl,&Some(changed))||(!self.folder()&&!single_link(file)){
            return Err("Windows accepted the change but the verified descriptor differs. Refresh and review; no automatic rollback.".into())
        }
        Ok(())
    }
}

#[derive(Clone,Copy,PartialEq,Eq)]
enum Operation { Modify(usize), Add, Remove(usize) }
pub(super) struct Edit {
    file:File, expected:Snapshot, ace:Ace, operation:Operation,pub(super) wanted:u32,pub(super) advanced:bool,pub(super) scope_immediate:bool,
    folder_path:Option<PathBuf>,scope:Option<u8>,_parent_locks:Vec<File>,
}
// SetSecurityInfo can normally propagate ACLs to existing descendants, even
// when the specific edited ACE is non-inheritable. Microsoft documents that
// an exclusively opened directory prevents this propagation. Request actual
// directory-list access as well as WRITE_DAC so share_mode(0) is enforced;
// a metadata-only handle is not sufficient to claim exclusive directory access.
// Do not fall back to a shared or path-based mutation if this open fails.
fn open_folder_exclusive(path:&Path)->Result<File,String>{
    OpenOptions::new().access_mode(READ_CONTROL|WRITE_DAC|FILE_READ_ATTRIBUTES|FILE_LIST_DIRECTORY)
        .share_mode(0).custom_flags(FILE_FLAG_BACKUP_SEMANTICS|FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path).map_err(|e|format!("Cannot lock this folder for a folder-only change. Close other folder views or stop its scan, then retry: {e}"))
}
impl Edit {
    pub(super) fn preview_rule(&self)->Option<Ace>{
        (self.folder()&&self.unchanged()&&propagation_rule(&self.ace)).then(||self.ace.clone())
    }
    fn review(path:&Path,expected:&Snapshot)->Result<(File,Snapshot,Option<PathBuf>,Vec<File>),String>{
        if expected.identity.attributes&0x10!=0{
            if !expected.acl.as_ref().is_some_and(|a|folder_acl_supported(a)){
                return Err("This folder has unsupported or unusual access rules.".into())
            }
            let (target,live,mut locks)=super::versions::target(path)?;
            if identity(&live)?!=expected.identity{return Err("Selected folder changed. Refresh Properties.".into())}
            let file=open(&target.path,true)?;
            let current=snapshot(&file)?;
            if !expected.same(&current)||identity(&live)?!=current.identity{
                return Err("Folder identity or permissions changed. Refresh Properties.".into())
            }
            locks.push(live);
            return Ok((file,current,Some(target.path),locks))
        }
        let (target,live,mut locks)=super::versions::target(path)?;
        if identity(&live)?!=expected.identity{return Err("Selected file changed. Refresh Properties.".into())}
        let file=open(&target.path,true)?;
        let current=snapshot(&file)?;
        if !expected.same(&current)||identity(&live)?!=current.identity||!single_link(&file){return Err("Identity, permissions or link count changed. Refresh Properties.".into())}
        if !fixed_ntfs_file(&file,current.identity){return Err("Only ordinary files on local fixed NTFS volumes are editable.".into())}
        locks.push(live);Ok((file,current,None,locks))
    }
    pub(super) fn folder(&self)->bool{self.folder_path.is_some()}
    pub(super) fn rights(&self)->&'static [(u32,&'static str);8]{if self.folder(){&FOLDER_RIGHTS}else{&RIGHTS}}
    pub(super) fn extra_rights(&self)->&'static [(u32,&'static str)]{&ALLOW_EXTRA[..if self.folder(){4}else{3}]}
    pub(super) fn begin(path: &Path, expected: &Snapshot, index: usize) -> Result<Self, String> {
        let folder=expected.identity.attributes&0x10!=0;
        let ace=expected.entries.get(index).filter(|a|a.editable()||(folder&&a.editable_folder_scope())).ok_or("This entry is not editable.")?.clone();
        let (file,current,folder_path,_parent_locks)=Self::review(path,expected)?;
        let wanted=ace.mask;
        let scope=Some(ace.flags);
        Ok(Self { file, expected: current, ace, operation: Operation::Modify(index), wanted,advanced:false,scope_immediate:scope.is_some_and(|f|f&4!=0),folder_path,scope,_parent_locks })
    }
    pub(super) fn begin_add(path: &Path, expected: &Snapshot, sid: &str) -> Result<Self,String> {
        if sid_bytes(sid).is_none() { return Err("Enter a canonical numeric account SID (S-1-...).".into()); }
        let (file,current,folder_path,_parent_locks)=Self::review(path,expected)?;
        let bytes=current.acl.as_ref().ok_or("Null or absent DACL cannot be edited.")?;
        let folder=folder_path.is_some();
        let scope=added_acl(bytes,sid,1,folder).map(|_|0);
        if scope.is_none()&&(!folder||!FOLDER_SCOPES.iter().chain(IMMEDIATE_FOLDER_SCOPES.iter()).any(|(flags,_)|added_acl_scoped(bytes,sid,1,true,*flags).is_some())){
            return Err("Duplicate explicit Allow SID/scope, unsupported ACE ordering or ACL limit.".into())
        }
        let ace=Ace{offset:0,kind:0,flags:0,mask:0,sid:sid.to_owned()};
        Ok(Self{file,expected:current,ace,operation:Operation::Add,wanted:0,advanced:false,scope_immediate:false,folder_path,scope,_parent_locks})
    }
    pub(super) fn ace(&self) -> &Ace { &self.ace }
    pub(super) fn adding(&self) -> bool { self.operation==Operation::Add }
    pub(super) fn removing(&self) -> bool { matches!(self.operation,Operation::Remove(_)) }
    pub(super) fn unchanged(&self) -> bool { matches!(self.operation,Operation::Modify(_))&&self.wanted==self.ace.mask&&self.scope==Some(self.ace.flags) }
    pub(super) fn scope_label(&self)->&'static str{self.scope.and_then(folder_scope_label).unwrap_or("Choose a scope")}
    pub(super) fn original_scope_label(&self)->&'static str{folder_scope_label(self.ace.flags).unwrap_or("Unsupported scope")}
    pub(super) fn selected_scope(&self)->Option<u8>{self.scope}
    pub(super) fn can_choose_scope(&self)->bool{
        self.folder()&&!self.removing()&&(self.adding()||self.ace.editable_folder_scope())
    }
    pub(super) fn scope_available(&self,flags:u8)->bool{
        if !self.can_choose_scope(){return false}
        let Some(bytes)=self.expected.acl.as_ref()else{return false};
        match self.operation{
            Operation::Add=>added_acl_scoped(bytes,&self.ace.sid,self.wanted.max(1),true,flags).is_some(),
            Operation::Modify(i)=>changed_folder_scope(bytes,i,if self.wanted==0{self.ace.mask}else{self.wanted},flags).is_some(),
            _=>false,
        }
    }
    pub(super) fn choose_scope(&mut self,flags:u8){if self.scope_available(flags){self.scope=Some(flags);self.scope_immediate=flags&4!=0;}}
    pub(super) fn needs_scope_confirm(&self)->bool{
        self.folder()&&(self.ace.flags!=0||self.scope.is_some_and(|f|f!=0))
    }
    pub(super) fn needs_confirmation(&self)->bool{
        self.needs_scope_confirm()||((self.ace.mask^if self.removing(){0}else{self.wanted})&EXTRA_ALLOW_MASK!=0)
    }
    fn planned(&self,bytes:&[u8])->Option<Vec<u8>>{
        match self.operation{
            Operation::Modify(i) if self.folder()=>changed_folder_scope(bytes,i,self.wanted,self.scope?),
            Operation::Modify(i)=>changed_acl(bytes,i,self.wanted),
            Operation::Add if self.scope==Some(0)=>added_acl(bytes,&self.ace.sid,self.wanted,self.folder()),
            Operation::Add=>added_acl_scoped(bytes,&self.ace.sid,self.wanted,self.folder(),self.scope?),
            Operation::Remove(i) if self.folder()=>removed_folder_scope(bytes,i),
            Operation::Remove(i)=>removed_acl(bytes,i,false),
        }
    }
    pub(super) fn can_review(&self)->bool{self.unchanged()||self.expected.acl.as_ref().is_some_and(|a|self.planned(a).is_some())}
    pub(super) fn can_remove(&self) -> bool {
        let Operation::Modify(index)=self.operation else{return false};
        self.expected.acl.as_ref().and_then(|a|if self.folder(){removed_folder_scope(a,index)}else{removed_acl(a,index,false)}).is_some()
    }
    pub(super) fn review_remove(&mut self) {
        if self.can_remove() { if let Operation::Modify(index)=self.operation { self.operation=Operation::Remove(index); } }
    }
    pub(super) fn can_toggle(&self,bit:u32)->bool{
        if self.removing(){return false}
        if RIGHTS.iter().any(|(b,_)|*b==bit){return true}
        self.extra_rights().iter().any(|(b,_)|*b==bit)&&concrete_scope_sid(&self.ace.sid)&&!critical_allow_sid(&self.ace.sid)&&
            self.expected.acl.as_ref().is_some_and(|a|deny_acl_supported(a,self.folder()))&&
            scope_compatible(self.wanted^bit,self.folder(),self.scope.unwrap_or(0))
    }
    pub(super) fn toggle(&mut self, bit: u32) {
        if self.can_toggle(bit){self.wanted^=bit;}
    }
    pub(super) fn save(&self) -> Result<(), String> {
        if self.unchanged() { return Ok(()); }
        // Hold the exclusive handle only during save to avoid blocking folder
        // use while the user reviews. Keep the original no-delete handle and
        // locked ancestors until this operation returns.
        let exclusive=match &self.folder_path{Some(path)=>Some(open_folder_exclusive(path)?),None=>None};
        let file=exclusive.as_ref().unwrap_or(&self.file);
        let now=snapshot(file)?;
        if !self.expected.same(&now)||(!self.folder()&&!single_link(file)) { return Err("Permissions or link count changed during review. Cancel and refresh.".into()); }
        if self.folder()&&!now.acl.as_ref().is_some_and(|a|folder_acl_supported(a)){
            return Err("Folder access rules are no longer supported.".into())
        }
        let original = now.acl.as_ref().ok_or("No DACL to edit.")?;
        let changed=self.planned(original).ok_or("Invalid or unsupported ACL change. Review the scope and select at least one right.")?;
        // Windows ACLs require DWORD alignment. Copy the reviewed ACL.
        let mut aligned = vec![0u32; changed.len().div_ceil(4)];
        let dacl = aligned.as_mut_ptr().cast::<ACL>();
        unsafe {
            std::ptr::copy_nonoverlapping(changed.as_ptr(), dacl.cast::<u8>(), changed.len());
            if IsValidAcl(dacl) == 0 { return Err("Edited ACL was rejected by validation.".into()); }
            let code = SetSecurityInfo(file.as_raw_handle(), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(), std::ptr::null_mut(), dacl, std::ptr::null_mut());
            if code != 0 { return Err(format!("Cannot save permissions (Windows error {code}).")); }
        }
        // No compare-and-swap API: recheck what the OS saved. Do not attempt blind rollback.
        let after = snapshot(file).map_err(|e| format!("Write returned success, but verification failed: {e}. Refresh before any further edit."))?;
        let wanted_entries = entries(&changed).ok_or("Saved ACL verification unavailable.")?;
        if after.identity != now.identity || after.entries != wanted_entries
            || after.owner_sid != now.owner_sid || after.group_sid != now.group_sid || (after.control ^ now.control) & 0x1000 != 0 {
            return Err("Windows saved the ACL, but verification found a different result. Refresh and review; no automatic rollback.".into());
        }
        if self.folder()&&(after.control^now.control)&!(0x0400|0x0100|0x0008)!=0{
            return Err("Folder descriptor flags differ from the review. Refresh and review; no automatic rollback.".into())
        }
        // Verify all used ACE bytes, including opaque entries and order.
        if !same_acl(&after.acl,&Some(changed))||(!self.folder()&&!single_link(file)) {
            return Err("Windows saved the ACL, but entries or link count differ. Refresh and review.".into());
        }
        Ok(())
    }
}


// A bounded audit, not a write plan: a matching ACE does not establish its
// provenance, and a candidate does not imply WRITE_DAC or effective access.
const PROPAGATION_LIMIT:usize=256;
const PROPAGATION_DEPTH:usize=24;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super) enum PropagationStatus{Candidate,Matching,Conflict,Protected,Unsupported,Unavailable,OutOfScope,Limit}
impl PropagationStatus{
    pub(super) fn label(self)->&'static str{match self{
        Self::Candidate=>"Candidate · rule missing",Self::Matching=>"Matching inherited rule",
        Self::Conflict=>"Blocked · conflicting SID",Self::Protected=>"Blocked · protected DACL",
        Self::Unsupported=>"Blocked · unsupported ACL",Self::Unavailable=>"Blocked · unavailable or changed",
        Self::OutOfScope=>"Outside selected scope",Self::Limit=>"Blocked · scan limit",
    }}
    fn traversable(self)->bool{matches!(self,Self::Candidate|Self::Matching)}
}
struct PropagationReview{path:PathBuf,expected:Snapshot}
pub(super) struct PropagationRow{pub(super) path:String,pub(super) status:PropagationStatus,pub(super) flags:Option<u8>,review:Option<PropagationReview>}
pub(super) struct PropagationReport{
    pub(super) rule:Ace,pub(super) rows:Vec<PropagationRow>,pub(super) partial:bool,
    root:PathBuf,expected:Snapshot,plan:Result<Vec<Option<Vec<u8>>>,String>,
    pub(super) deny_account:Option<Account>,deny_error:Option<String>,
}
impl PropagationReport{
    pub(super) fn pages(&self)->usize{self.rows.len().div_ceil(3).max(1)}
    pub(super) fn scope(&self)->&'static str{folder_scope_label(self.rule.flags).unwrap_or("Unsupported")}
    pub(super) fn apply_count(&self)->usize{self.plan.as_ref().map_or(0,|p|p.iter().filter(|v|v.is_some()).count())}
    pub(super) fn apply_note(&self)->&str{match &self.plan{Ok(_) if self.rule.kind==1=>"Verified user Deny plan. Confirm before writing.",Ok(_)=>"Eligible Allow plan. Confirm before writing.",Err(e)=>e}}
    pub(super) fn summary(&self)->String{
        let count=|s|self.rows.iter().filter(|r|r.status==s).count();
        let candidate=count(PropagationStatus::Candidate);let matching=count(PropagationStatus::Matching);
        let outside=count(PropagationStatus::OutOfScope);
        format!("{} candidates · {} matching · {} blocked · {} outside",candidate,matching,self.rows.len()-candidate-matching-outside,outside)
    }
    pub(super) fn copy_text(&self)->String{
        let mut text=format!("Read-only existing-children preview\r\n{} SID {} · mask 0x{:08X} · {}\r\n{}\r\n{}\r\nNo ACLs changed. Matches do not prove provenance. Candidates require revalidation.\r\n",
            if self.rule.kind==0{"Allow"}else{"Deny"},self.rule.sid,self.rule.mask,self.scope(),self.summary(),
            if self.partial{"Partial coverage: blocked branches or scan limit."}else{"No blocked branches or scan limit encountered."});
        if let Some(account)=&self.deny_account{text.push_str(&format!("Verified Deny account: {} · {}\r\n",account.name,account.sid));}
        text.push_str(&format!("Apply review: {}\r\n",self.apply_note()));
        for row in &self.rows{
            text.push_str(&format!("{} | {} | {}\r\n",row.path,row.status.label(),row.flags.map_or_else(||"—".into(),|f|format!("Flags 0x{f:02X}"))));
        }
        text
    }
}
fn propagation_rule(ace:&Ace)->bool{
    ace.flags&3!=0&&(ace.editable_folder_scope()||ace.editable_folder_deny())
}
fn propagation_flags(parent:u8,folder:bool)->Option<u8>{
    if folder{folder_child_flags(parent)}else if parent&1!=0{Some(0x10)}else{None}
}
fn propagation_status(control:u16,bytes:Option<&[u8]>,rule:&Ace,flags:u8,folder:bool)->PropagationStatus{
    use PropagationStatus::*;
    if control&DACL_PROTECTED!=0{return Protected}
    let Some(bytes)=bytes.filter(|a|deny_acl_supported(a,folder))else{return Unsupported};
    let Some(list)=entries(bytes)else{return Unsupported};
    let mut same=list.iter().filter(|a|a.sid==rule.sid);
    match same.next(){
        None=>Candidate,
        Some(a) if a.kind==rule.kind&&a.flags==flags&&a.mask==rule.mask&&same.next().is_none()=>Matching,
        _=>Conflict,
    }
}
fn propagation_cancelled(cancel:&std::sync::atomic::AtomicBool)->Result<(),String>{
    if cancel.load(std::sync::atomic::Ordering::Relaxed){Err("Operation cancelled.".into())}else{Ok(())}
}
// The parent handles remain live during enumeration. Every opened child must
// resolve to the exact enumerated path on the same volume. Do not follow
// reparse points, aliases, hard-linked files or unsupported ACL branches.
fn propagation_scan_dir(root:&super::versions::Target,dir:&Path,parent_flags:u8,depth:usize,limit:usize,
    report:&mut PropagationReport,cancel:&std::sync::atomic::AtomicBool)->Result<(),String>{
    use PropagationStatus::*;
    propagation_cancelled(cancel)?;
    let items=std::fs::read_dir(dir).map_err(|e|format!("Cannot list folder: {e}"))?;
    for item in items{
        propagation_cancelled(cancel)?;
        if report.rows.len()>=limit{report.partial=true;break}
        let item=match item{Ok(item)=>item,Err(_)=>{
            report.partial=true;
            report.rows.push(PropagationRow{path:format!("{} (unavailable entry)",dir.display()),status:Unavailable,flags:None,review:None});
            continue
        }};
        let path=item.path();
        let relative=path.strip_prefix(&root.path).unwrap_or(&path).to_string_lossy().into_owned();
        let index=report.rows.len();
        report.rows.push(PropagationRow{path:relative,status:Unavailable,flags:None,review:None});
        let result=(||->Result<(),String>{
            let (target,live,_locks)=super::versions::target(&path)?;
            if target.path!=path||target.volume!=root.volume||!target.parts.starts_with(&root.parts){
                return Err("Child path or volume changed.".into())
            }
            let id=identity(&live)?;
            let folder=id.attributes&0x10!=0;
            if !folder&&!single_link(&live){return Err("Multiple hard links.".into())}
            let file=open(&target.path,false)?;
            let before=snapshot(&file)?;
            if before.identity!=id{return Err("Child identity changed.".into())}
            let Some(flags)=propagation_flags(parent_flags,folder)else{
                report.rows[index].status=OutOfScope;
                report.rows[index].review=Some(PropagationReview{path:target.path,expected:before});
                return Ok(())
            };
            report.rows[index].flags=Some(flags);
            let status=propagation_status(before.control,before.acl.as_deref(),&report.rule,flags,folder);
            report.rows[index].status=status;
            // NP-derived ACEs have no OI/CI flags: deeper descendants are outside
            // the selected rule and must not be enumerated or included in Apply.
            if folder&&flags&3!=0&&status.traversable(){
                if depth>=PROPAGATION_DEPTH{
                    report.rows[index].status=Limit;
                }else{
                    propagation_scan_dir(root,&target.path,flags,depth+1,limit,report,cancel)?;
                }
            }
            if !before.same(&snapshot(&file)?){return Err("Child ACL changed during preview.".into())}
            report.rows[index].review=Some(PropagationReview{path:target.path,expected:before});
            Ok(())
        })();
        propagation_cancelled(cancel)?;
        if result.is_err(){report.rows[index].status=Unavailable;}
        if !report.rows[index].status.traversable()&&report.rows[index].status!=OutOfScope{report.partial=true;}
        // If a previously scanned ancestor became stale, its descendants are
        // not valid candidates either. Keep the rows for the scan budget.
        if result.is_err(){for row in &mut report.rows[index+1..]{row.status=Unavailable;}}
    }
    Ok(())
}
pub(super) fn preview_propagation(path:&Path,expected:&Snapshot,rule:&Ace,
    cancel:&std::sync::atomic::AtomicBool)->Result<PropagationReport,String>{
    preview_propagation_limited(path,expected,rule,cancel,PROPAGATION_LIMIT)
}
fn preview_propagation_limited(path:&Path,expected:&Snapshot,rule:&Ace,
    cancel:&std::sync::atomic::AtomicBool,limit:usize)->Result<PropagationReport,String>{
    propagation_cancelled(cancel)?;
    if expected.identity.attributes&0x10==0||!propagation_rule(rule)||
        !expected.entries.contains(rule)||expected.entries.iter().filter(|a|a.sid==rule.sid).count()!=1||
        !expected.acl.as_ref().is_some_and(|a|deny_acl_supported(a,true)){
        return Err("Select one saved, unambiguous, supported inheritable Allow or Deny rule.".into())
    }
    // Account/S4U resolution may contact the domain; do it before locking
    // the directory. An unavailable identity still permits read-only preview.
    let deny_guard=(rule.kind==1).then(||RecursiveDenyGuard::new(rule,expected));
    propagation_cancelled(cancel)?;
    let (root,live,_locks)=super::versions::target(path)?;
    let file=open(&root.path,false)?;
    if identity(&live)?!=expected.identity||!expected.same(&snapshot(&file)?){
        return Err("Folder identity or ACL changed. Refresh Properties.".into())
    }
    let (deny_account,deny_error)=match &deny_guard{
        Some(Ok(guard))=>(Some(guard.account.clone()),None),
        Some(Err(error))=>(None,Some(error.clone())),
        None=>(None,None),
    };
    let mut report=PropagationReport{rule:rule.clone(),rows:Vec::new(),partial:false,root:root.path.clone(),expected:expected.clone(),plan:Err("Preview not complete.".into()),deny_account,deny_error};
    propagation_scan_dir(&root,&root.path,rule.flags,1,limit.min(PROPAGATION_LIMIT),&mut report,cancel)?;
    propagation_cancelled(cancel)?;
    if !expected.same(&snapshot(&file)?){return Err("Folder ACL changed during preview. Refresh Properties.".into())}
    report.plan=match propagation_plan(&report){
        Ok(plans)=>match deny_guard{
            Some(Ok(guard))=>guard.check_plan(&report,&plans,cancel).map(|_|plans),
            Some(Err(error))=>Err(error),
            None=>Ok(plans),
        },
        Err(error)=>Err(error),
    };
    propagation_cancelled(cancel)?;
    Ok(report)
}



// Stronger recursive Deny requires a freshly reverse-resolved ordinary
// user, not a group or merely a syntactically valid SID. Refuse ambiguous
// or unavailable S4U group information rather than guessing membership.
fn recursive_deny_account(sid:&str)->Result<Account,String>{
    use windows_sys::Win32::Security::LookupAccountSidW;
    if !ordinary_user_sid(sid){return Err("Recursive Deny requires an ordinary Windows user.".into())}
    let bytes=sid_bytes(sid).ok_or("Invalid user SID.")?;
    let mut aligned=vec![0u32;bytes.len().div_ceil(4)];
    unsafe{std::ptr::copy_nonoverlapping(bytes.as_ptr(),aligned.as_mut_ptr().cast::<u8>(),bytes.len());}
    let mut name=[0u16;512];let mut name_len=name.len()as u32;
    let mut domain=[0u16;512];let mut domain_len=domain.len()as u32;let mut usage=0;
    if unsafe{LookupAccountSidW(std::ptr::null(),aligned.as_mut_ptr().cast(),name.as_mut_ptr(),&mut name_len,domain.as_mut_ptr(),&mut domain_len,&mut usage)}==0||
        account_kind(usage)!=Some("User"){
        return Err("Recursive Deny requires an exactly resolved ordinary user, not an unknown SID or group.".into())
    }
    let name=account_text(&name).filter(|n|!n.is_empty()).ok_or("Unsupported user name.")?;
    let domain=account_text(&domain).filter(|d|!d.is_empty()).ok_or("User domain unavailable.")?;
    let account=resolve_account(&format!("{domain}\\{name}"))?;
    if account.sid!=sid||!deny_account_candidate(&account){return Err("User SID/type changed during verification.".into())}
    Ok(account)
}
fn protected_deny_group(sid:&str)->bool{
    // Include deny-only memberships: an administrative account with a
    // filtered token must not be treated as a confirmed ordinary user.
    if matches!(sid,"S-1-5-114"|"S-1-5-32-544"|"S-1-5-32-548"|"S-1-5-32-549"|"S-1-5-32-550"|"S-1-5-32-551"|"S-1-5-32-552"|"S-1-5-32-578"){return true}
    if let Some(rest)=sid.strip_prefix("S-1-5-21-"){
        let parts:Vec<_>=rest.split('-').collect();
        if parts.len()==4{return matches!(parts[3],"498"|"512"|"516"|"518"|"519"|"520"|"521"|"526"|"527")}
    }
    false
}
fn deny_group_check(context:&NamedAccessContext)->Result<(),String>{
    use windows_sys::Win32::Security::{TOKEN_GROUPS,SID_AND_ATTRIBUTES};
    use windows_sys::Win32::Security::Authorization::AuthzContextInfoGroupsSids;
    let mut len=0u32;
    unsafe{AuthzGetInformationFromContext(context.client.0,AuthzContextInfoGroupsSids,0,&mut len,std::ptr::null_mut());}
    let start=std::mem::offset_of!(TOKEN_GROUPS,Groups);
    if (len as usize)<start||len>1_048_576{return Err("User group information unavailable or too large.".into())}
    let mut data=vec![0usize;(len as usize).div_ceil(size_of::<usize>())];
    let capacity=len;
    if unsafe{AuthzGetInformationFromContext(context.client.0,AuthzContextInfoGroupsSids,capacity,&mut len,data.as_mut_ptr().cast())}==0||
        len>capacity||(len as usize)<start{return Err("Cannot verify the user's group membership.".into())}
    let n=unsafe{*data.as_ptr().cast::<u32>()}as usize;
    let end=start.checked_add(n.checked_mul(size_of::<SID_AND_ATTRIBUTES>()).ok_or("Invalid group count.")?).ok_or("Invalid group buffer.")?;
    if end>len as usize{return Err("Invalid group buffer.".into())}
    let base=data.as_ptr() as usize;
    let limit=base+len as usize;
    let groups=unsafe{std::slice::from_raw_parts(data.as_ptr().cast::<u8>().add(start).cast::<SID_AND_ATTRIBUTES>(),n)};
    for group in groups{
        let ptr=group.Sid as usize;
        if ptr<base||ptr.checked_add(8).is_none_or(|end|end>limit){return Err("User group SID outside the reviewed buffer.".into())}
        let count=unsafe{*group.Sid.cast::<u8>().add(1)}as usize;
        if count>15||ptr.checked_add(8+4*count).is_none_or(|end|end>limit){return Err("Invalid user group SID.".into())}
        let sid=descriptor_sid(group.Sid).ok_or("Unsupported user group SID.")?;
        if protected_deny_group(&sid){return Err("Recursive Deny is unavailable for administrator/operator group members.".into())}
    }
    Ok(())
}
fn recursive_deny_eligible(snapshot:&Snapshot,sid:&str,operator:&str)->bool{
    ordinary_user_sid(sid)&&sid!=operator&&snapshot.owner_sid.as_deref().is_some_and(|owner|owner!=sid)&&
        snapshot.group_sid.as_deref().is_some_and(|group|group!=sid)&&effective_supported(snapshot)&&
        snapshot.entries.iter().all(|a|concrete_scope_sid(&a.sid))
}
// Construct a temporary owner/group/DACL descriptor solely for AccessCheck.
// Every SID and ACE is standard; round-trip exact ACL bytes/order before use.
// This does not set an object's security descriptor or enable privileges.
fn propagation_access_descriptor(snapshot:&Snapshot,bytes:&[u8])->Result<Local,String>{
    use windows_sys::Win32::Security::{GetSecurityDescriptorDacl,GetSecurityDescriptorOwner,GetSecurityDescriptorGroup,
        Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW};
    let owner=snapshot.owner_sid.as_ref().filter(|s|sid_bytes(s).is_some()).ok_or("Owner SID unavailable.")?;
    let group=snapshot.group_sid.as_ref().filter(|s|sid_bytes(s).is_some()).ok_or("Primary group SID unavailable.")?;
    let mut sddl=format!("O:{owner}G:{group}D:");
    if snapshot.control&DACL_PROTECTED!=0{sddl.push('P');}
    let list=entries(bytes).ok_or("Invalid reviewed ACL.")?;
    for ace in list{
        if !matches!(ace.kind,0|1)||ace.flags&!0x1f!=0||ace.mask&!0x001f01ff!=0||!concrete_scope_sid(&ace.sid){
            return Err("Unsupported access rule in Deny preflight.".into())
        }
        let mut flags=String::new();
        for (bit,flag) in [(1,"OI"),(2,"CI"),(4,"NP"),(8,"IO"),(16,"ID")]{if ace.flags&bit!=0{flags.push_str(flag)}}
        sddl.push_str(&format!("({};{};0x{:08X};;;{})",if ace.kind==0{"A"}else{"D"},flags,ace.mask,ace.sid));
    }
    let wide=winrust_common::wide(&sddl);let mut sd=std::ptr::null_mut();
    if unsafe{ConvertStringSecurityDescriptorToSecurityDescriptorW(wide.as_ptr(),SDDL_REVISION_1,&mut sd,std::ptr::null_mut())}==0||sd.is_null(){
        return Err("Windows could not build the read-only access-check descriptor.".into())
    }
    let local=Local(sd.cast());
    let mut observed_owner=std::ptr::null_mut();let mut observed_group=std::ptr::null_mut();let mut observed_acl=std::ptr::null_mut();
    let(mut present,mut defaulted)=(0,0);
    unsafe{
        if GetSecurityDescriptorOwner(sd,&mut observed_owner,&mut defaulted)==0||
            GetSecurityDescriptorGroup(sd,&mut observed_group,&mut defaulted)==0||
            GetSecurityDescriptorDacl(sd,&mut present,&mut observed_acl,&mut defaulted)==0||
            present==0||observed_acl.is_null()||IsValidAcl(observed_acl)==0||
            descriptor_sid(observed_owner).as_deref()!=Some(owner.as_str())||descriptor_sid(observed_group).as_deref()!=Some(group.as_str()){
            return Err("Read-only access-check descriptor has different owner, group or DACL.".into())
        }
        let observed=std::slice::from_raw_parts(observed_acl.cast::<u8>(),(*observed_acl).AclSize as usize).to_vec();
        if !same_acl(&Some(observed),&Some(bytes.to_vec())){return Err("Access-check descriptor did not preserve the reviewed ACL.".into())}
    }
    Ok(local)
}
struct RecursiveDenyGuard{account:Account,named:NamedAccessContext,operator:String}
impl RecursiveDenyGuard{
    fn new(rule:&Ace,root:&Snapshot)->Result<Self,String>{
        if rule.kind!=1||!rule.editable_folder_deny(){return Err("Unsupported Deny rule.".into())}
        let (_token,operator)=current_access_token()?;
        if !recursive_deny_eligible(root,&rule.sid,&operator){return Err("Recursive Deny blocked for the operator, owner, primary group or unsupported ACL.".into())}
        let account=recursive_deny_account(&rule.sid)?;
        let named=NamedAccessContext::from_account(&account)?;
        deny_group_check(&named)?;
        Ok(Self{account,named,operator})
    }
    fn check_item(&self,snapshot:&Snapshot,planned:Option<&[u8]>,rule:&Ace,flags:u8)->Result<(),String>{
        if !recursive_deny_eligible(snapshot,&rule.sid,&self.operator){
            return Err("Selected user is an ineligible owner/group/operator or ACL is unsupported.".into())
        }
        let Some(planned)=planned else{return Ok(())};
        let (token,operator)=current_access_token()?;
        if operator!=self.operator{return Err("WinRust process account changed during Deny review.".into())}
        let old=propagation_access_descriptor(snapshot,snapshot.acl.as_deref().ok_or("No DACL.")?)?;
        let new=propagation_access_descriptor(snapshot,planned)?;
        // No actual impersonation: current-token evaluation must retain all
        // tested rights, including ordinary READ_CONTROL and WRITE_DAC.
        for (mask,label) in effective_rights(snapshot.identity.attributes&0x10!=0){
            let before=check_access_bit(&old,&token,mask)?;
            let after=check_access_bit(&new,&token,mask)?;
            if before!=after||matches!(mask,READ_CONTROL|WRITE_DAC)&&after!=(true,false){
                return Err(format!("Recursive Deny could change operator access ({label})."))
            }
        }
        // Inherit-only entries must not be treated as effective denials on
        // containers. For effective entries require the selected bits to be
        // denied in the S4U estimate; this is not a real logon-token guarantee.
        if flags&8==0{
            for (mask,_) in effective_rights(snapshot.identity.attributes&0x10!=0){
                if rule.mask&mask!=0&&self.named.check(&new,mask)?.0{
                    return Err("A preceding rule still grants a selected denied right in the S4U estimate.".into())
                }
            }
        }
        Ok(())
    }
    fn check_plan(&self,report:&PropagationReport,plans:&[Option<Vec<u8>>],cancel:&std::sync::atomic::AtomicBool)->Result<(),String>{
        for (row,plan) in report.rows.iter().zip(plans){
            propagation_cancelled(cancel)?;
            if row.status==PropagationStatus::OutOfScope{continue}
            let review=row.review.as_ref().ok_or("Missing reviewed child.")?;
            let flags=row.flags.ok_or("Missing inherited flags.")?;
            self.check_item(&review.expected,plan.as_deref(),&report.rule,flags)
                .map_err(|e|format!("Deny blocked at {}: {e}",row.path))?;
        }
        Ok(())
    }
}

// Derive the complete expected inherited suffix from the reviewed immediate
// parent. Preserve all of the child's current direct and unrelated inherited
// ACE bytes. A candidate is writable only if exactly the selected standard
// rule is missing in this exact order. Do not infer or repair other origins.
fn propagation_child_plan(child:&[u8],parent:&[u8],rule:&Ace,flags:u8,folder:bool,status:PropagationStatus)->Option<Vec<u8>>{
    if !matches!(rule.kind,0|1)||!deny_acl_supported(child,folder)||!deny_acl_supported(parent,true){return None}
    let direct_end=insertion_offset(child,folder)?;
    let actual=child.get(direct_end..used_end(child)?)?;
    let mut inherited=Vec::new();
    let mut selected=None;
    for a in entries(parent)?{
        let Some(f)=propagation_flags(a.flags,folder)else{continue};
        if a.mask&!0x001f01ff!=0||!concrete_scope_sid(&a.sid){return None}
        let n=usize::from(u16_at(parent,a.offset+2)?);
        let start=inherited.len();
        inherited.extend_from_slice(parent.get(a.offset..a.offset+n)?);
        inherited[start+1]=f;
        if a.sid==rule.sid{
            if selected.is_some()||a.kind!=rule.kind||a.mask!=rule.mask||f!=flags{return None}
            selected=Some((start,n));
        }
    }
    let (start,n)=selected?;
    match status{
        PropagationStatus::Matching if actual==inherited.as_slice()=>Some(child.to_vec()),
        PropagationStatus::Candidate=>{
            if actual.len()+n!=inherited.len()||actual.get(..start)?!=inherited.get(..start)?||
                actual.get(start..)?!=inherited.get(start+n..)?{return None}
            let at=direct_end+start;
            let planned=rewrite_acl(child,at,at,inherited.get(start..start+n)?,1)?;
            deny_acl_supported(&planned,folder).then_some(planned)
        }
        _=>None,
    }
}
fn propagation_plan(report:&PropagationReport)->Result<Vec<Option<Vec<u8>>>,String>{
    if report.rule.kind==1&&report.deny_account.as_ref().is_none_or(|a|a.sid!=report.rule.sid||!deny_account_candidate(a)){
        return Err(report.deny_error.clone().unwrap_or_else(||"Recursive Deny user verification unavailable.".into()))
    }
    if report.partial{return Err("Apply blocked: preview coverage is incomplete.".into())}
    let mut parents=std::collections::BTreeMap::new();
    parents.insert(report.root.clone(),report.expected.acl.clone().ok_or("Root DACL unavailable.")?);
    let mut plans=Vec::with_capacity(report.rows.len());
    let mut count=0;
    for row in &report.rows{
        let review=row.review.as_ref().ok_or("A reviewed identity is unavailable.")?;
        if row.status==PropagationStatus::OutOfScope{plans.push(None);continue}
        let bytes=review.expected.acl.as_deref().ok_or("Child DACL unavailable.")?;
        let parent=parents.get(review.path.parent().ok_or("Missing parent.")?).ok_or("Parent was not reviewed.")?;
        let folder=review.expected.identity.attributes&0x10!=0;
        let flags=row.flags.ok_or("Missing inherited flags.")?;
        let planned=propagation_child_plan(bytes,parent,&report.rule,flags,folder,row.status)
            .ok_or_else(||format!("Apply blocked: inheritance order or other rules differ at {}.",row.path))?;
        if folder{parents.insert(review.path.clone(),planned.clone());}
        if row.status==PropagationStatus::Candidate{plans.push(Some(planned));count+=1;}
        else{plans.push(None);}
    }
    if count==0{return Err("No missing eligible rules to apply.".into())}
    Ok(plans)
}
struct PropagationHandle{review:PropagationReview,file:File,_live:File,planned:Option<Vec<u8>>,current:Snapshot}
pub(super) struct PropagationOutcome{
    pub(super) total:usize,pub(super) verified:Vec<String>,pub(super) failure:Option<String>,pub(super) uncertain:Option<String>,pub(super) deny:bool,
}
impl PropagationOutcome{
    pub(super) fn copy_text(&self)->String{
        let mut text=format!("Recursive {} apply\r\nVerified writes: {} / {}\r\n",if self.deny{"Deny"}else{"Allow"},self.verified.len(),self.total);
        if let Some(error)=&self.failure{text.push_str(&format!("Stopped: {error}\r\n"));}
        if let Some(path)=&self.uncertain{text.push_str(&format!("Write/result uncertain: {path}\r\n"));}
        for path in &self.verified{text.push_str(&format!("Verified at write: {path}\r\n"));}
        text.push_str("No automatic rollback. Refresh and review current permissions before retrying.\r\n");
        text
    }
}
fn propagation_same_rows(old:&PropagationReport,new:&PropagationReport)->bool{
    if old.partial||new.partial||old.root!=new.root||old.rows.len()!=new.rows.len()||!old.expected.same(&new.expected){return false}
    let fresh:std::collections::BTreeMap<_,_>=new.rows.iter().filter_map(|r|Some((r.review.as_ref()?.path.as_path(),r))).collect();
    old.rows.iter().all(|r|{
        let Some(review)=&r.review else{return false};
        fresh.get(review.path.as_path()).is_some_and(|other|{
            r.status==other.status&&r.flags==other.flags&&other.review.as_ref().is_some_and(|x|review.expected.same(&x.expected))
        })
    })
}
fn propagation_check_handle(h:&PropagationHandle)->Result<(),String>{
    if !h.current.same(&snapshot(&h.file)?)||
        (h.current.identity.attributes&0x10==0&&!single_link(&h.file)){
        return Err(format!("Reviewed identity or permissions changed: {}",h.review.path.display()))
    }
    Ok(())
}
fn propagation_write(h:&mut PropagationHandle,attempted:&mut bool)->Result<(),String>{
    let planned=h.planned.as_ref().ok_or("No reviewed write.")?;
    let mut aligned=vec![0u32;planned.len().div_ceil(4)];
    let dacl=aligned.as_mut_ptr().cast::<ACL>();
    unsafe{
        std::ptr::copy_nonoverlapping(planned.as_ptr(),dacl.cast::<u8>(),planned.len());
        if IsValidAcl(dacl)==0{return Err("Reviewed ACL failed Windows validation.".into())}
        *attempted=true;
        let code=SetSecurityInfo(h.file.as_raw_handle(),SE_FILE_OBJECT,DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),std::ptr::null_mut(),dacl,std::ptr::null_mut());
        if code!=0{return Err(format!("Windows could not save the reviewed ACL ({code})."))}
    }
    let after=snapshot(&h.file)?;
    if after.identity!=h.current.identity||after.owner_sid!=h.current.owner_sid||after.group_sid!=h.current.group_sid||
        (after.control^h.current.control)&!(0x0400|0x0100|0x0008)!=0||
        !same_acl(&after.acl,&Some(planned.clone()))||
        (after.identity.attributes&0x10==0&&!single_link(&h.file)){
        return Err("Windows returned a different descriptor or identity.".into())
    }
    h.current=after;
    Ok(())
}
// Writes are explicitly bounded to the reviewed handles. A second complete
// scan and authorization preflight happen before the first write. Directory
// writes use the same exclusively opened directory-list handle as direct
// folder editing to suppress Windows' automatic descendant propagation.
// There is no atomic NTFS tree/ACL transaction; stop on the first discrepancy.
pub(super) fn apply_propagation(report:&PropagationReport,cancel:&std::sync::atomic::AtomicBool,
    mut progress:impl FnMut(usize))->Result<PropagationOutcome,String>{
    propagation_cancelled(cancel)?;
    if report.apply_count()==0{return Err(report.apply_note().into())}
    let fresh=preview_propagation(&report.root,&report.expected,&report.rule,cancel)?;
    if !propagation_same_rows(report,&fresh)||fresh.apply_count()!=report.apply_count()||fresh.deny_account!=report.deny_account{
        return Err("Tree or ACL changed after preview. No writes attempted; preview again.".into())
    }
    let plans=fresh.plan.as_ref().map_err(|e|e.clone())?;
    let deny_guard=if fresh.rule.kind==1{
        let guard=RecursiveDenyGuard::new(&fresh.rule,&fresh.expected)?;
        if fresh.deny_account.as_ref()!=Some(&guard.account){return Err("Deny user identity changed after preview.".into())}
        guard.check_plan(&fresh,plans,cancel)?;
        Some(guard)
    }else{None};
    propagation_cancelled(cancel)?;
    let (root,root_live,_root_locks)=super::versions::target(&fresh.root)?;
    let root_file=open(&root.path,false)?;
    if root.path!=fresh.root||identity(&root_live)?!=fresh.expected.identity||!fresh.expected.same(&snapshot(&root_file)?){
        return Err("Root identity or ACL changed.".into())
    }
    let mut handles=Vec::with_capacity(fresh.rows.len());
    let mut indexes=std::collections::BTreeMap::<PathBuf,usize>::new();
    for (row,plan) in fresh.rows.iter().zip(plans){
        propagation_cancelled(cancel)?;
        let review=row.review.as_ref().ok_or("Missing reviewed path.")?;
        let (target,live,_locks)=super::versions::target(&review.path)?;
        if target.path!=review.path||target.volume!=root.volume||!target.parts.starts_with(&root.parts)||
            identity(&live)?!=review.expected.identity{return Err(format!("Identity changed: {}",row.path))}
        let folder=review.expected.identity.attributes&0x10!=0;
        if !folder&&!single_link(&live){return Err(format!("File has multiple hard links: {}",row.path))}
        let file=if plan.is_some()&&folder{open_folder_exclusive(&target.path)?}else{open(&target.path,plan.is_some())?};
        let current=snapshot(&file)?;
        if !review.expected.same(&current){return Err(format!("ACL changed: {}",row.path))}
        indexes.insert(review.path.clone(),handles.len());
        handles.push(PropagationHandle{review:PropagationReview{path:review.path.clone(),expected:review.expected.clone()},
            file,_live:live,planned:plan.clone(),current});
    }
    // Do not start writes until every candidate has been opened with WRITE_DAC
    // and every reviewed descriptor and identity has been checked again.
    for h in &handles{propagation_cancelled(cancel)?;propagation_check_handle(h)?;}
    if !fresh.expected.same(&snapshot(&root_file)?){return Err("Root ACL changed during preflight.".into())}
    propagation_cancelled(cancel)?;
    let mut outcome=PropagationOutcome{total:fresh.apply_count(),verified:Vec::new(),failure:None,uncertain:None,deny:fresh.rule.kind==1};
    for i in 0..handles.len(){
        if handles[i].planned.is_none(){continue}
        let mut attempted=false;
        let result=(||->Result<(),String>{
            propagation_cancelled(cancel)?;
            if !fresh.expected.same(&snapshot(&root_file)?){return Err("Root ACL changed.".into())}
            let mut parent=handles[i].review.path.parent();
            while let Some(path)=parent{
                if path==root.path.as_path(){break}
                let idx=*indexes.get(path).ok_or("Reviewed ancestor not found.")?;
                propagation_check_handle(&handles[idx])?;
                parent=path.parent();
            }
            propagation_check_handle(&handles[i])?;
            if let Some(guard)=&deny_guard{
                guard.check_item(&handles[i].current,handles[i].planned.as_deref(),&fresh.rule,fresh.rows[i].flags.ok_or("Missing reviewed Deny flags.")?)?;
                propagation_check_handle(&handles[i])?;
            }
            propagation_cancelled(cancel)?;
            propagation_write(&mut handles[i],&mut attempted)
        })();
        if let Err(error)=result{
            outcome.failure=Some(format!("{}: {error}",fresh.rows[i].path));
            if attempted{outcome.uncertain=Some(fresh.rows[i].path.clone());}
            break
        }
        outcome.verified.push(fresh.rows[i].path.clone());
        progress(outcome.verified.len());
    }
    if outcome.failure.is_none(){
        for h in &handles{
            if let Err(error)=propagation_check_handle(h){outcome.failure=Some(error);break}
        }
    }
    // Release exclusive directory-list handles before the final scan. New
    // entries can appear concurrently; never extend the write plan to them.
    let final_expected:std::collections::BTreeMap<_,_>=handles.iter().map(|h|(h.review.path.clone(),h.current.clone())).collect();
    drop(handles);drop(root_file);drop(root_live);drop(_root_locks);
    if outcome.failure.is_none(){
        let final_check=preview_propagation(&fresh.root,&fresh.expected,&fresh.rule,cancel);
        let verified=final_check.as_ref().is_ok_and(|r|!r.partial&&r.rows.len()==final_expected.len()&&r.rows.iter().all(|row|
            row.review.as_ref().is_some_and(|v|final_expected.get(&v.path).is_some_and(|s|s.same(&v.expected)))));
        if !verified{outcome.failure=Some("Writes verified individually, but final tree recheck changed or was unavailable.".into());}
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn acl_bytes() -> Vec<u8> {
        // two standard ACEs + opaque ACE. The second is inherited, the third stays opaque.
        let mut bytes = vec![2,0,0,0,3,0,0,0];
        for (kind, flags, mask) in [(0u8,0u8,0x0012_0089u32),(0,0x10,0x0012_0089)] {
            bytes.extend([kind,flags,20,0]); bytes.extend(mask.to_le_bytes());
            bytes.extend([1,1,0,0,0,0,0,5,18,0,0,0]);
        }
        bytes.extend([9,0,8,0,0x12,0x34,0x56,0x78]);
        let n = bytes.len() as u16; bytes[2..4].copy_from_slice(&n.to_le_bytes()); bytes
    }


    #[test] fn selected_standard_rights_are_scope_and_principal_bounded(){
        let mut bytes=vec![2,0,28,0,1,0,0,0,0,0,20,0];
        bytes.extend(0x001f01ffu32.to_le_bytes());bytes.extend([1,1,0,0,0,0,0,5,18,0,0,0]);
        let sid="S-1-5-21-100-200-300-1100";
        let standard=DELETE_RIGHT|READ_CONTROL|SYNCHRONIZE_RIGHT;
        let file=added_acl(&bytes,sid,standard,false).unwrap();
        assert_eq!(entries(&file).unwrap()[1].mask,standard);
        assert_eq!(&file[8..28],&bytes[8..28]);
        assert!(added_acl(&bytes,sid,DELETE_CHILD_RIGHT,false).is_none());
        assert!(changed_acl(&file,1,standard|DELETE_CHILD_RIGHT).is_none());
        assert!(changed_acl(&file,1,standard|WRITE_DAC).is_none());
        assert!(changed_acl(&bytes,0,0x001f01ff&!DELETE_RIGHT).is_none());
        assert!(added_acl(&bytes,"S-1-3-0",standard,false).is_none());
        assert!(added_acl(&bytes,"S-1-5-32-544",standard,false).is_none());
        let mask=standard|DELETE_CHILD_RIGHT;
        let folder=added_acl_scoped(&bytes,sid,mask,true,2).unwrap();
        for flags in [1,3,9,11]{assert!(added_acl_scoped(&bytes,sid,mask,true,flags).is_none());assert!(changed_folder_scope(&folder,1,mask,flags).is_none());}
        assert!(changed_folder_scope(&folder,1,mask,0x0a).is_some());
        let deny=added_deny_acl_scoped(&bytes,sid,DELETE_RIGHT|DELETE_CHILD_RIGHT,true,2).unwrap();
        assert_eq!(entries(&deny).unwrap()[0].mask,DELETE_RIGHT|DELETE_CHILD_RIGHT);
        assert_eq!(&deny[deny.len()-20..],&bytes[8..]);
        assert!(changed_deny_scope(&deny,0,DELETE_RIGHT|DELETE_CHILD_RIGHT, true,3).is_none());
        let reduced=changed_deny_scope(&deny,0,DELETE_RIGHT,false,2).unwrap();
        assert!(changed_deny_scope(&reduced,0,DELETE_RIGHT|DELETE_CHILD_RIGHT,false,2).is_none());
        assert_eq!(changed_deny_scope(&reduced,0,DELETE_RIGHT|DELETE_CHILD_RIGHT,true,2).unwrap(),deny);
        assert!(added_deny_acl(&bytes,sid,DELETE_CHILD_RIGHT,false).is_none());
        for bit in [READ_CONTROL,SYNCHRONIZE_RIGHT,WRITE_DAC,WRITE_OWNER]{
            assert!(added_deny_acl(&bytes,sid,bit,false).is_none());
            assert!(changed_deny_scope(&deny,0,DELETE_RIGHT|bit,true,2).is_none());
        }
    }
    #[test] fn immediate_child_scope_derivation_stops_after_one_level(){
        for (flags,_) in IMMEDIATE_FOLDER_SCOPES{
            assert!(folder_scope_label(flags).is_some());
            assert_eq!(propagation_flags(flags,true),(flags&2!=0).then_some(0x10));
            assert_eq!(propagation_flags(flags,false),(flags&1!=0).then_some(0x10));
            assert_eq!(propagation_flags(0x10,true),None);
            assert_eq!(propagation_flags(0x10,false),None);
        }
        for flags in [4,8,12,0x17,0x80]{assert!(folder_scope_label(flags).is_none());}
    }

    #[test] fn real_ntfs_immediate_children_scope_preview_and_inheritance(){
        use windows_sys::Win32::Security::{GetSecurityDescriptorDacl,Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW};
        let root=std::env::temp_dir().join(format!("wr-props-immediate-scope-{}",std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let Ok((_,attr,locks))=super::super::versions::target(&root)else{
            std::fs::remove_dir_all(root).unwrap();eprintln!("Immediate scope fixture requires ordinary fixed NTFS");return
        };
        drop(attr);drop(locks);
        let operator=process_account().unwrap();let parent=open(&root,true).unwrap();
        let text=winrust_common::wide(&format!("D:P(A;OICI;FA;;;{})(A;OICI;FA;;;SY)",operator.sid));
        unsafe{
            let mut sd=std::ptr::null_mut();
            assert_ne!(ConvertStringSecurityDescriptorToSecurityDescriptorW(text.as_ptr(),SDDL_REVISION_1,&mut sd,std::ptr::null_mut()),0);
            let _sd=Local(sd.cast());let(mut present,mut defaulted)=(0,0);let mut dacl=std::ptr::null_mut();
            assert_ne!(GetSecurityDescriptorDacl(sd,&mut present,&mut dacl,&mut defaulted),0);assert_ne!(present,0);
            assert_eq!(SetSecurityInfo(parent.as_raw_handle(),SE_FILE_OBJECT,DACL_SECURITY_INFORMATION|DACL_PROTECTION_INFO,
                std::ptr::null_mut(),std::ptr::null_mut(),dacl,std::ptr::null_mut()),0);
        }
        drop(parent);
        let account=Account{name:"Fixture SID".into(),kind:"User",sid:"S-1-5-21-100-200-300-1100".into()};
        let cancel=std::sync::atomic::AtomicBool::new(false);
        for kind in [0u8,1]{
            for (flags,_) in IMMEDIATE_FOLDER_SCOPES{
                let folder=root.join(format!("scope-{kind}-{flags}"));
                let sub=folder.join("existing-sub");let file=folder.join("existing.txt");let nested=sub.join("nested.txt");
                std::fs::create_dir_all(&sub).unwrap();std::fs::write(&file,b"file").unwrap();std::fs::write(&nested,b"nested").unwrap();
                let initial=inspect(&folder).unwrap();let sub_before=inspect(&sub).unwrap();
                let file_before=inspect(&file).unwrap();let nested_before=inspect(&nested).unwrap();
                if kind==0{
                    let mut edit=Edit::begin_add(&folder,&initial,&account.sid).unwrap();edit.choose_scope(flags);edit.toggle(128);
                    assert!(edit.needs_confirmation());assert!(edit.scope_immediate);edit.save().unwrap();
                }else{
                    let mut edit=DenyEdit::begin_for_account(&folder,&initial,&account).unwrap();edit.choose_scope(flags);edit.toggle(128);
                    assert!(edit.can_review());assert!(edit.scope_immediate);edit.save().unwrap();
                }
                let saved=inspect(&folder).unwrap();
                let rule=saved.entries.iter().find(|a|a.sid==account.sid).unwrap();
                assert_eq!((rule.kind,rule.flags,rule.mask),(kind,flags,128));
                assert!(sub_before.same(&inspect(&sub).unwrap()));
                assert!(file_before.same(&inspect(&file).unwrap()));
                assert!(nested_before.same(&inspect(&nested).unwrap()));
                let preview=preview_propagation(&folder,&saved,rule,&cancel).unwrap();
                assert!(!preview.partial);assert_eq!(preview.rows.len(),2);
                for (name,selected) in [("existing-sub",flags&2!=0),("existing.txt",flags&1!=0)]{
                    let row=preview.rows.iter().find(|r|Path::new(&r.path)==Path::new(name)).unwrap();
                    assert_eq!(row.status,if selected{PropagationStatus::Candidate}else{PropagationStatus::OutOfScope});
                    assert_eq!(row.flags,selected.then_some(0x10));
                }
                if kind==0{
                    let count=(flags&2!=0) as usize+(flags&1!=0) as usize;
                    assert_eq!(preview.apply_count(),count);
                    let outcome=apply_propagation(&preview,&cancel,|_|{}).unwrap();
                    assert_eq!(outcome.verified.len(),count);assert!(outcome.failure.is_none());assert!(outcome.uncertain.is_none());
                    assert!(nested_before.same(&inspect(&nested).unwrap()));
                }else{
                    assert_eq!(preview.apply_count(),0); // synthetic user: no recursive Deny authorization
                }
                let new_sub=folder.join("new-sub");let new_file=folder.join("new.txt");let new_nested=new_sub.join("new-nested.txt");
                std::fs::create_dir(&new_sub).unwrap();std::fs::write(&new_file,b"new").unwrap();std::fs::write(&new_nested,b"nested").unwrap();
                for (path,selected) in [(&new_sub,flags&2!=0),(&new_file,flags&1!=0),(&new_nested,false)]{
                    let observed=inspect(path).unwrap();
                    let found=observed.entries.iter().find(|a|a.sid==account.sid);
                    assert_eq!(found.is_some(),selected,"Unexpected scope for {kind} {flags}: {}",path.display());
                    if let Some(ace)=found{assert_eq!((ace.kind,ace.flags,ace.mask),(kind,0x10,128));}
                }
                assert!(nested_before.same(&inspect(&nested).unwrap()));
            }
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test] fn propagation_apply_requires_exact_inherited_suffix_and_order(){
        fn make(rules:&[(u8,u8,u32,u32)])->Vec<u8>{
            let mut b=vec![2,0,0,0,0,0,0,0];
            for &(kind,flags,mask,rid) in rules{
                b.extend([kind,flags,20,0]);b.extend(mask.to_le_bytes());
                b.extend([1,1,0,0,0,0,0,5]);b.extend(rid.to_le_bytes());
            }
            let n=b.len()as u16;b[2..4].copy_from_slice(&n.to_le_bytes());
            b[4..6].copy_from_slice(&(rules.len()as u16).to_le_bytes());b
        }
        let parent=make(&[(0,3,128,21),(0,0x13,129,20)]);
        let child=make(&[(0,0,1,23),(0,0x10,129,20)]);
        let expected=make(&[(0,0,1,23),(0,0x10,128,21),(0,0x10,129,20)]);
        let rule=entries(&parent).unwrap().remove(0);
        assert_eq!(propagation_child_plan(&child,&parent,&rule,0x10,false,PropagationStatus::Candidate),Some(expected.clone()));
        assert_eq!(propagation_child_plan(&expected,&parent,&rule,0x10,false,PropagationStatus::Matching),Some(expected));
        let wrong=make(&[(0,0,1,23),(0,0x10,1,20)]);
        assert!(propagation_child_plan(&wrong,&parent,&rule,0x10,false,PropagationStatus::Candidate).is_none());
        let extra=make(&[(0,0,1,23),(0,0x10,129,20),(0,0x10,1,22)]);
        assert!(propagation_child_plan(&extra,&parent,&rule,0x10,false,PropagationStatus::Candidate).is_none());
        let wrong_order=make(&[(0,0,1,23),(0,0x10,129,20),(0,0x10,128,21)]);
        assert!(propagation_child_plan(&wrong_order,&parent,&rule,0x10,false,PropagationStatus::Matching).is_none());
        let mut deny=rule.clone();deny.kind=1;
        assert!(propagation_child_plan(&child,&parent,&deny,0x10,false,PropagationStatus::Candidate).is_none());
        let deny_parent=make(&[(1,3,128,21),(0,0x13,129,20)]);
        let deny_expected=make(&[(0,0,1,23),(1,0x10,128,21),(0,0x10,129,20)]);
        assert_eq!(propagation_child_plan(&child,&deny_parent,&deny,0x10,false,PropagationStatus::Candidate),Some(deny_expected.clone()));
        assert_eq!(propagation_child_plan(&deny_expected,&deny_parent,&deny,0x10,false,PropagationStatus::Matching),Some(deny_expected));
        assert!(propagation_child_plan(&wrong,&deny_parent,&deny,0x10,false,PropagationStatus::Candidate).is_none());
    }


    #[test] fn recursive_deny_rejects_protected_identities_and_group_codes(){
        for sid in ["S-1-5-32-544","S-1-5-114","S-1-5-32-551","S-1-5-21-1-2-3-512","S-1-5-21-1-2-3-519"]{
            assert!(protected_deny_group(sid));
        }
        for sid in ["S-1-5-32-545","S-1-5-21-1-2-3-513","S-1-5-21-1-2-3-1100"]{assert!(!protected_deny_group(sid));}
        assert!(recursive_deny_account("S-1-5-32-544").is_err());
        assert!(recursive_deny_account("S-1-5-18").is_err());
    }
    #[test] fn real_ntfs_recursive_allow_apply_guards_and_reports_partial_writes(){
        use windows_sys::Win32::Security::{GetSecurityDescriptorDacl,Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW};
        let root=std::env::temp_dir().join(format!("wr-props-propagation-apply-{}",std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let Ok((_,attr,locks))=super::super::versions::target(&root)else{
            std::fs::remove_dir_all(root).unwrap();eprintln!("Recursive Allow fixture requires ordinary fixed NTFS");return
        };
        drop(attr);drop(locks);
        let account=process_account().unwrap();let parent=open(&root,true).unwrap();
        let sddl=winrust_common::wide(&format!("D:P(A;OICI;FA;;;{})(A;OICI;FA;;;SY)",account.sid));
        unsafe{
            let mut sd=std::ptr::null_mut();
            assert_ne!(ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(),SDDL_REVISION_1,&mut sd,std::ptr::null_mut()),0);
            let _sd=Local(sd.cast());let(mut present,mut defaulted)=(0,0);let mut dacl=std::ptr::null_mut();
            assert_ne!(GetSecurityDescriptorDacl(sd,&mut present,&mut dacl,&mut defaulted),0);assert_ne!(present,0);
            assert_eq!(SetSecurityInfo(parent.as_raw_handle(),SE_FILE_OBJECT,DACL_SECURITY_INFORMATION|DACL_PROTECTION_INFO,
                std::ptr::null_mut(),std::ptr::null_mut(),dacl,std::ptr::null_mut()),0);
        }
        drop(parent);
        let folder=root.join("folder");let sub=folder.join("sub");let sibling=root.join("sibling");
        let child=folder.join("child.txt");let nested=sub.join("nested.txt");
        std::fs::create_dir_all(&sub).unwrap();std::fs::create_dir(&sibling).unwrap();
        std::fs::write(&child,b"child").unwrap();std::fs::write(&nested,b"nested").unwrap();
        let root_before=inspect(&root).unwrap();let sibling_before=inspect(&sibling).unwrap();
        let initial=inspect(&folder).unwrap();
        let sid="S-1-5-21-100-200-300-1100";
        let mut add=Edit::begin_add(&folder,&initial,sid).unwrap();add.choose_scope(3);add.toggle(128);
        add.save().unwrap();drop(add);
        let expected=inspect(&folder).unwrap();
        let rule=expected.entries.iter().find(|a|a.sid==sid).unwrap().clone();
        // The temporary descriptor round-trips the actual ACL and returns
        // the same current-token access decisions without changing the file.
        let (observed,actual_sd)=read_security(&open(&folder,false).unwrap()).unwrap();
        let constructed=propagation_access_descriptor(&observed,observed.acl.as_deref().unwrap()).unwrap();
        let (token,operator)=current_access_token().unwrap();
        for (mask,_) in effective_rights(true){
            assert_eq!(check_access_bit(&actual_sd,&token,mask).unwrap(),check_access_bit(&constructed,&token,mask).unwrap());
        }
        assert!(!recursive_deny_eligible(&observed,&operator,&operator));
        let mut protected=observed.clone();protected.owner_sid=Some(sid.into());
        assert!(!recursive_deny_eligible(&protected,sid,&operator));
        protected.owner_sid=observed.owner_sid.clone();protected.group_sid=Some(sid.into());
        assert!(!recursive_deny_eligible(&protected,sid,&operator));
        assert!(recursive_deny_eligible(&observed,sid,&operator));
        let fresh_file=folder.join("already-inherited.txt");std::fs::write(&fresh_file,b"future").unwrap();
        let input_paths=[&sub,&child,&nested,&fresh_file];
        let before:Vec<_>=input_paths.iter().map(|p|inspect(p).unwrap()).collect();
        let verify_untouched=||{
            for (p,s) in input_paths.iter().zip(&before){assert!(s.same(&inspect(p).unwrap()),"Unexpected mutation: {}",p.display());}
        };
        let cancel=std::sync::atomic::AtomicBool::new(false);
        let preview=preview_propagation(&folder,&expected,&rule,&cancel).unwrap();
        assert_eq!(preview.apply_count(),3,"{}",preview.apply_note());verify_untouched();
        let limited=preview_propagation_limited(&folder,&expected,&rule,&cancel,1).unwrap();
        assert_eq!(limited.apply_count(),0);
        assert!(apply_propagation(&limited,&cancel,|_|panic!("Unexpected write")).is_err());verify_untouched();
        cancel.store(true,std::sync::atomic::Ordering::Relaxed);
        assert!(apply_propagation(&preview,&cancel,|_|panic!("Unexpected write")).is_err());verify_untouched();
        cancel.store(false,std::sync::atomic::Ordering::Relaxed);
        let added_path=folder.join("after-preview.txt");std::fs::write(&added_path,b"new").unwrap();
        assert!(apply_propagation(&preview,&cancel,|_|panic!("Unexpected write")).is_err());verify_untouched();
        std::fs::remove_file(&added_path).unwrap();
        // Busy directory must be detected before even a separately reviewed
        // file is changed.
        let busy=OpenOptions::new().access_mode(FILE_LIST_DIRECTORY).share_mode(FILE_SHARE_READ|FILE_SHARE_WRITE|FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(&sub).unwrap();
        assert!(apply_propagation(&preview,&cancel,|_|panic!("Unexpected write")).is_err());
        drop(busy);verify_untouched();
        let result=apply_propagation(&preview,&cancel,|n|{if n==1{cancel.store(true,std::sync::atomic::Ordering::Relaxed);}}).unwrap();
        assert_eq!(result.verified.len(),1,"{}",result.copy_text());assert!(result.failure.is_some());assert!(result.uncertain.is_none());
        assert!(expected.same(&inspect(&folder).unwrap()));
        cancel.store(false,std::sync::atomic::Ordering::Relaxed);
        let again=preview_propagation(&folder,&expected,&rule,&cancel).unwrap();assert_eq!(again.apply_count(),2,"{}",again.apply_note());
        let result=apply_propagation(&again,&cancel,|_|{}).unwrap();
        assert_eq!(result.verified.len(),2,"{}",result.copy_text());assert!(result.failure.is_none(),"{}",result.copy_text());
        let final_view=preview_propagation(&folder,&expected,&rule,&cancel).unwrap();
        assert!(!final_view.partial);assert_eq!(final_view.apply_count(),0);
        assert!(final_view.rows.iter().all(|row|row.status==PropagationStatus::Matching));
        for (p,old) in input_paths.iter().zip(&before){
            let now=inspect(p).unwrap();assert_eq!(now.owner_sid,old.owner_sid);assert_eq!(now.group_sid,old.group_sid);
            let unrelated:Vec<_>=now.entries.iter().filter(|a|a.sid!=sid).map(|a|(a.kind,a.flags,a.mask,a.sid.as_str())).collect();
            let old_unrelated:Vec<_>=old.entries.iter().filter(|a|a.sid!=sid).map(|a|(a.kind,a.flags,a.mask,a.sid.as_str())).collect();
            assert_eq!(unrelated,old_unrelated);
        }
        assert!(expected.same(&inspect(&folder).unwrap()));assert!(root_before.same(&inspect(&root).unwrap()));
        assert!(sibling_before.same(&inspect(&sibling).unwrap()));assert!(before[3].same(&inspect(&fresh_file).unwrap()));
        assert_eq!(std::fs::read(&child).unwrap(),b"child");assert_eq!(std::fs::read(&nested).unwrap(),b"nested");
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test] fn propagation_preview_classifies_rules_and_scopes(){
        use PropagationStatus::*;
        fn make(rules:&[(u8,u8,u32,u32)])->Vec<u8>{
            let mut b=vec![2,0,0,0,0,0,0,0];
            for &(kind,flags,mask,rid) in rules{
                b.extend([kind,flags,20,0]);b.extend(mask.to_le_bytes());
                b.extend([1,1,0,0,0,0,0,5]);b.extend(rid.to_le_bytes());
            }
            let n=b.len()as u16;b[2..4].copy_from_slice(&n.to_le_bytes());
            b[4..6].copy_from_slice(&(rules.len()as u16).to_le_bytes());b
        }
        for kind in [0,1]{
            let rule=Ace{offset:8,kind,flags:3,mask:128,sid:"S-1-5-21".into()};
            let candidate=make(&[(0,0,129,20)]);
            let matching=make(&[(0,0,129,20),(kind,0x10,128,21)]);
            let conflict=make(&[(0,0,129,20),(kind,0x10,1,21)]);
            let opposite=make(&[(0,0,129,20),(1-kind,0x10,128,21)]);
            let duplicate=make(&[(0,0,129,20),(kind,0x10,128,21),(kind,0x10,128,21)]);
            assert_eq!(propagation_status(0,Some(&candidate),&rule,0x10,false),Candidate);
            assert_eq!(propagation_status(0,Some(&matching),&rule,0x10,false),Matching);
            for bytes in [&conflict,&opposite,&duplicate]{
                assert_eq!(propagation_status(0,Some(bytes),&rule,0x10,false),Conflict);
            }
            assert_eq!(propagation_status(DACL_PROTECTED,Some(&matching),&rule,0x10,false),Protected);
            assert_eq!(propagation_status(0,None,&rule,0x10,false),Unsupported);
            assert_eq!(propagation_status(0,Some(&make(&[(0,0,0x8000_0000,20)])),&rule,0x10,false),Unsupported);
        }
        assert_eq!(propagation_flags(3,true),Some(0x13));
        assert_eq!(propagation_flags(3,false),Some(0x10));
        assert_eq!(propagation_flags(2,false),None);
        assert_eq!(propagation_flags(0x09,true),Some(0x19));
        assert_eq!(propagation_flags(0x19,false),Some(0x10));
        assert_eq!(propagation_flags(0x19,true),Some(0x19));
        assert_eq!(propagation_flags(0,false),None);
    }
    #[test] fn only_selected_mask_changes_and_other_aces_are_preserved() {
        let bytes = acl_bytes();
        let list = entries(&bytes).unwrap();
        assert_eq!(list[0].sid, "S-1-5-18");
        assert!(list[0].editable() && !list[1].editable() && !list[2].editable());
        let changed = changed_acl(&bytes,0,list[0].mask|2).unwrap();
        assert_eq!(&bytes[..12], &changed[..12]);
        assert_eq!(&bytes[16..], &changed[16..]);
        assert_eq!(entries(&changed).unwrap()[0].mask, list[0].mask|2);
        assert!(changed_acl(&bytes,0,list[0].mask|WRITE_DAC).is_none());
        assert!(changed_acl(&bytes,1,list[1].mask|2).is_none());
        assert!(changed_acl(&bytes,2,1).is_none());
    }
    #[test] fn malformed_or_generic_entries_are_not_edited() {
        let mut bytes = acl_bytes();
        bytes[10] = 3;
        assert!(entries(&bytes).is_none());
        let mut bytes = acl_bytes();
        bytes[12..16].copy_from_slice(&0x80000000u32.to_le_bytes());
        assert!(!entries(&bytes).unwrap()[0].editable());
        assert!(changed_acl(&bytes,0,0x80000001).is_none());
    }
    #[test] fn null_and_empty_acl_are_not_confused() {
        let empty = [2,0,8,0,0,0,0,0];
        assert!(entries(&empty).unwrap().is_empty());
        assert!(changed_acl(&empty,0,1).is_none());
    }

    #[test] fn account_lookup_accepts_exact_names_and_rejects_ambiguous_input() {
        for name in ["Naufal",r"DESKTOP\User",r"BUILTIN\Users","user@example.test",r"NT AUTHORITY\SYSTEM"] {
            assert!(valid_account_query(name),"{name}");
        }
        for bad in ["", " Alice", "a*", r"\\server\user",r"PC\a\b",r"PC\","a/b","a:b","x\u{202e}y","a\nb"] {
            assert!(!valid_account_query(bad),"{bad}");
        }
        assert!(account_kind(1).is_some());assert!(account_kind(4).is_some());
        assert!(account_kind(3).is_none());assert!(account_kind(6).is_none());assert!(account_kind(9).is_none());
    }

    #[test] fn windows_builtin_group_lookup_roundtrips_exact_sid() {
        use windows_sys::Win32::Security::LookupAccountSidW;
        // Avoid an English-only name: resolve the local, invariant Users
        // group's binary SID to this machine's localized account name.
        let expected="S-1-5-32-545";
        let bytes=sid_bytes(expected).unwrap();
        let mut data=[0u32;17];
        unsafe{std::ptr::copy_nonoverlapping(bytes.as_ptr(),data.as_mut_ptr().cast::<u8>(),bytes.len());}
        let mut name=[0u16;512];let mut domain=[0u16;512];
        let(mut name_len,mut domain_len,mut usage)=(name.len()as u32,domain.len()as u32,0);
        assert_ne!(unsafe{LookupAccountSidW(std::ptr::null(),data.as_mut_ptr().cast(),name.as_mut_ptr(),&mut name_len,domain.as_mut_ptr(),&mut domain_len,&mut usage)},0);
        let name=account_text(&name).unwrap();let domain=account_text(&domain).unwrap();
        let query=if domain.is_empty(){name}else{format!("{domain}\\{name}")};
        let resolved=resolve_account(&query).unwrap();
        assert_eq!(resolved.sid,expected);
        assert_eq!(resolved.name,query);
        assert!(matches!(resolved.kind,"Local group"|"Built-in group"));
        let current=process_account().unwrap();
        assert!(sid_bytes(&current.sid).is_some());
    }

    #[test] fn rights_captions_distinguish_folder_and_file_bits() {
        assert_eq!(rights_caption(0, false),"No rights");
        assert_eq!(rights_caption(0x001f01ff,false),"Full control");
        assert_eq!(rights_caption(1|2,false),"Read data, Write data");
        assert_eq!(rights_caption(1|2,true),"List folder, Create files");
        assert_eq!(rights_caption(0x80000,false),"Change owner");
    }
    #[test] fn explicit_allow_insert_and_remove_canonical_order() {
        // Explicit deny, explicit allow, inherited deny/allow; preserve every
        // prior ACE byte and place the newly granted explicit ACE before inheritance.
        let mut bytes=vec![2,0,0,0,4,0,0,0];
        for (kind,flags,rid) in [(1u8,0u8,20u32),(0,0,21),(1,0x10,22),(0,0x10,23)] {
            bytes.extend([kind,flags,20,0]);bytes.extend(1u32.to_le_bytes());
            bytes.extend([1,1,0,0,0,0,0,5]);bytes.extend(rid.to_le_bytes());
        }
        let n=bytes.len()as u16;bytes[2..4].copy_from_slice(&n.to_le_bytes());
        let new="S-1-5-21-100-200-300-400";
        let sid=sid_bytes(new).unwrap();
        assert_eq!(sid_text(&sid).as_deref(),Some(new));
        for bad in ["S-1-5","s-1-5-21","S-1-5-021","S-1-5-+21","S-1-5-4294967296","S-1-281474976710656-21","BA"] {assert!(sid_bytes(bad).is_none(),"{bad}");}
        let inserted=added_acl(&bytes,new,0x81,false).unwrap();
        let list=entries(&inserted).unwrap();
        assert_eq!(list.iter().map(|a|a.sid.as_str()).collect::<Vec<_>>(),["S-1-5-20","S-1-5-21",new,"S-1-5-22","S-1-5-23"]);
        assert_eq!(list[2].mask,0x81);
        assert_eq!(removed_acl(&inserted,2,false).unwrap(),bytes);
        assert!(added_acl(&inserted,new,1,false).is_none());
        assert!(added_acl(&bytes,new,0,false).is_none());
        assert!(added_acl(&bytes,new,WRITE_DAC,false).is_none());
        assert!(removed_acl(&bytes,0,false).is_none());
        assert!(removed_acl(&bytes,3,false).is_none());
        let mut disordered=bytes.clone();disordered[8]=0;disordered[28]=1;
        assert!(added_acl(&disordered,new,1,false).is_none());
        assert!(added_acl(&acl_bytes(),new,1,false).is_none());
        let empty=[2,0,8,0,0,0,0,0];
        let only=added_acl(&empty,new,1,false).unwrap();
        assert!(removed_acl(&only,0,false).is_none());
        let system=added_acl(&only,"S-1-5-18",1,false).unwrap();
        assert!(removed_acl(&system,1,false).is_none());
    }

    #[test] fn inheritance_conversion_keeps_every_rule_and_never_reorders(){
        let mut bytes=vec![2,0,0,0,3,0,0,0];
        for (kind,flags,rid) in [(1u8,0u8,20u32),(0,0,21),(0,0x10,22)]{
            bytes.extend([kind,flags,20,0]);bytes.extend(1u32.to_le_bytes());
            bytes.extend([1,1,0,0,0,0,0,5]);bytes.extend(rid.to_le_bytes());
        }
        let len=bytes.len()as u16;bytes[2..4].copy_from_slice(&len.to_le_bytes());
        let changed=protect_keep_rules(&bytes).unwrap();
        let mut exact=bytes.clone();exact[49]=0;assert_eq!(changed,exact);
        assert_eq!(entries(&changed).unwrap().iter().map(|a|a.flags).collect::<Vec<_>>(),[0,0,0]);
        let mut reordered=bytes.clone();reordered[48]=1;assert!(protect_keep_rules(&reordered).is_none());
        let mut advanced=bytes.clone();advanced[49]=0x11;assert!(protect_keep_rules(&advanced).is_none());
        let mut out_of_order=bytes.clone();out_of_order[29]=0x10;out_of_order[49]=0;assert!(protect_keep_rules(&out_of_order).is_none());
        let mut generic=bytes.clone();generic[52..56].copy_from_slice(&0x80000000u32.to_le_bytes());assert!(protect_keep_rules(&generic).is_none());
        assert!(protect_keep_rules(&acl_bytes()).is_none());
        assert!(protect_keep_rules(&[2,0,8,0,0,0,0,0]).is_none());
    }

    #[test] fn derive_file_inheritance_preserves_direct_rules_and_parent_order(){
        fn acl_of(rules:&[(u8,u8,u32,u32)])->Vec<u8>{
            let mut b=vec![2,0,0,0,0,0,0,0];
            for &(kind,flags,mask,rid) in rules{
                b.extend([kind,flags,20,0]);b.extend(mask.to_le_bytes());
                b.extend([1,1,0,0,0,0,0,5]);b.extend(rid.to_le_bytes());
            }
            let n=b.len()as u16;b[2..4].copy_from_slice(&n.to_le_bytes());
            b[4..6].copy_from_slice(&(rules.len()as u16).to_le_bytes());b
        }
        let child=acl_of(&[(0,0,1,20)]);
        let parent=acl_of(&[(1,1,2,21),(0,0x0d,4,22),(0,2,8,23),(0,0x13,16,24)]);
        let planned=derive_enable_acl(&child,&parent,false).unwrap();
        assert_eq!(&planned[8..28],&child[8..]);
        let rules=entries(&planned).unwrap();
        assert_eq!(rules.iter().map(|a|(a.kind,a.flags,a.mask,a.sid.as_str())).collect::<Vec<_>>(),
            [(0,0,1,"S-1-5-20"),(1,0x10,2,"S-1-5-21"),(0,0x10,4,"S-1-5-22"),(0,0x10,16,"S-1-5-24")]);
        assert!(derive_enable_acl(&child,&acl_of(&[(0,2,1,21)]),false).is_some_and(|a|same_acl(&Some(a),&Some(child.clone()))));
        for bad in [acl_of(&[(0,1,0x80000000,21)]),acl_of(&[(0,8,1,21)]),
            acl_of(&[(0,1,1,21),(1,1,2,22)]),acl_bytes()]{
            assert!(derive_enable_acl(&child,&bad,false).is_none());
        }
        let mut creator=acl_of(&[(0,1,1,0)]);creator[23]=3;
        assert!(derive_enable_acl(&child,&creator,false).is_none());
        assert!(derive_enable_acl(&acl_of(&[(0,0x10,1,20)]),&parent,false).is_none());
        assert!(derive_enable_acl(&child,&acl_of(&[(0,1,1,21);33]),false).is_none());
    }

    #[test] fn derive_folder_inheritance_keeps_direct_rules_and_reviewed_scopes(){
        fn acl_of(rules:&[(u8,u8,u32,u32)])->Vec<u8>{
            let mut b=vec![2,0,0,0,0,0,0,0];
            for &(kind,flags,mask,rid) in rules{
                b.extend([kind,flags,20,0]);b.extend(mask.to_le_bytes());
                b.extend([1,1,0,0,0,0,0,5]);b.extend(rid.to_le_bytes());
            }
            let n=b.len()as u16;b[2..4].copy_from_slice(&n.to_le_bytes());
            b[4..6].copy_from_slice(&(rules.len()as u16).to_le_bytes());b
        }
        let child=acl_of(&[(0,3,1,20),(0,0,2,21)]);
        let parent=acl_of(&[(1,1,1,22),(0,2,2,23),(0,3,4,24),(0,6,8,25),
            (0,5,16,26),(0,0x0b,32,27),(0,0,128,28),(0,0x17,256,29)]);
        let planned=derive_enable_acl(&child,&parent,true).unwrap();
        assert_eq!(&planned[8..48],&child[8..]);
        let list=entries(&planned).unwrap();
        assert_eq!(list.iter().map(|a|(a.kind,a.flags,a.mask,a.sid.as_str())).collect::<Vec<_>>(),[
            (0,3,1,"S-1-5-20"),(0,0,2,"S-1-5-21"),(1,0x19,1,"S-1-5-22"),
            (0,0x12,2,"S-1-5-23"),(0,0x13,4,"S-1-5-24"),(0,0x10,8,"S-1-5-25"),
            (0,0x13,32,"S-1-5-27"),(0,0x10,256,"S-1-5-29")]);
        assert!(derive_enable_acl(&child,&acl_of(&[(0,0,1,22)]),true).is_some_and(|a|same_acl(&Some(a),&Some(child.clone()))));
        for bad in [acl_of(&[(0,3,0x80000000,22)]),acl_of(&[(0,8,1,22)]),
            acl_of(&[(0,3,1,22),(1,3,2,23)]),acl_of(&[(0,3,1,22);33]),acl_bytes()]{
            assert!(derive_enable_acl(&child,&bad,true).is_none());
        }
        let mut creator=acl_of(&[(0,3,1,0)]);creator[23]=3;
        assert!(derive_enable_acl(&child,&creator,true).is_none());
        assert!(derive_enable_acl(&child,&acl_of(&[(0,3,1,10)]),true).is_none());
        assert!(derive_enable_acl(&acl_of(&[(0,0x13,1,20)]),&parent,true).is_none());
    }

    #[test] fn authorization_context_checks_exact_sid_and_individual_rights(){
        use windows_sys::Win32::Security::Authorization::{AuthzInitializeContextFromToken,
            ConvertStringSecurityDescriptorToSecurityDescriptorW};
        // This token-backed context is test-only; the named-user production
        // path must always require S4U, never substitute the current token.
        let (token,sid)=current_access_token().unwrap();
        let manager=AuthzManager::new().unwrap();let mut handle=std::ptr::null_mut();
        let identifier=windows_sys::Win32::Foundation::LUID{LowPart:0,HighPart:0};
        assert_ne!(unsafe{AuthzInitializeContextFromToken(0,token.0,manager.0,std::ptr::null(),identifier,
            std::ptr::null(),&mut handle)},0,"{}",std::io::Error::last_os_error());
        let context=NamedAccessContext{client:AuthzClient(handle),_manager:manager};
        assert_eq!(context.sid().unwrap(),sid);
        let descriptor=|s:&str|{
            let text=winrust_common::wide(s);let mut raw=std::ptr::null_mut();
            assert_ne!(unsafe{ConvertStringSecurityDescriptorToSecurityDescriptorW(text.as_ptr(),SDDL_REVISION_1,&mut raw,std::ptr::null_mut())},0);
            Local(raw.cast())
        };
        let desc=descriptor(&format!("O:{sid}G:SYD:(D;;0x2;;;{sid})(A;;0x3;;;{sid})"));
        assert_eq!(context.check(&desc,1).unwrap(),(true,false));
        assert_eq!(context.check(&desc,2).unwrap(),(false,false));
        let group_grant=descriptor(&format!("O:{sid}G:SYD:(A;;0x1;;;WD)"));
        assert_eq!(context.check(&group_grant,1).unwrap(),(true,false));
        assert_eq!(context.check(&group_grant,2).unwrap(),(false,false));
        let group=Account{name:"Group fixture".into(),kind:"Group",sid:sid.clone()};
        assert!(!effective_account_candidate(&group));
        assert!(NamedAccessContext::from_account(&group).is_err());
        let user=Account{name:"Current test user".into(),kind:"User",sid:sid.clone()};
        assert!(effective_account_candidate(&user));
        let report=AccessReport{sid:sid.clone(),named_user:Some(user.name.clone()),null_dacl:false,
            rights:vec![AccessRight{label:"Write data",mask:2,granted:false,privilege:false}]};
        let copied=report.copy_text();
        assert!(copied.contains("S4U authorization context SID"));assert!(copied.contains(&sid));
        assert!(copied.contains("not the user's actual logon token"));assert!(copied.contains("Not granted"));
        // Some local/domain CI environments prohibit S4U. Test the real
        // path when available; otherwise require its explicit unavailable
        // error rather than evaluating an incomplete or different context.
        match NamedAccessContext::from_account(&user){
            Ok(named)=>{
                assert_eq!(named.sid().unwrap(),sid);
                assert_eq!(named.check(&desc,1).unwrap(),(true,false));
                assert_eq!(named.check(&desc,2).unwrap(),(false,false));
            }
            Err(e)=>{
                assert!(e.contains("could not obtain the user's S4U group context"),"{e}");
                eprintln!("S4U not available on this test runner; named-user result correctly unavailable: {e}");
            }
        }
    }

    #[test] fn effective_access_uses_real_token_and_distinguishes_null_from_empty(){
        use windows_sys::Win32::Security::Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW;
        let (token,sid)=current_access_token().unwrap();
        assert_eq!(sid,process_account().unwrap().sid);
        let descriptor=|s:&str|{
            let text=winrust_common::wide(s);let mut raw=std::ptr::null_mut();
            assert_ne!(unsafe{ConvertStringSecurityDescriptorToSecurityDescriptorW(text.as_ptr(),SDDL_REVISION_1,&mut raw,std::ptr::null_mut())},0);
            Local(raw.cast())
        };
        let null=descriptor(&format!("O:{sid}G:SY"));
        let empty=descriptor(&format!("O:{sid}G:SYD:"));
        assert_eq!(check_access_bit(&null,&token,1).unwrap(),(true,false));
        assert_eq!(check_access_bit(&empty,&token,1).unwrap(),(false,false));
        let denied=descriptor(&format!("O:{sid}G:SYD:(D;;0x2;;;{sid})(A;;0x3;;;{sid})"));
        assert_eq!(check_access_bit(&denied,&token,1).unwrap(),(true,false));
        assert_eq!(check_access_bit(&denied,&token,2).unwrap(),(false,false));
        assert_eq!(effective_rights(false).len(),13);
        assert_eq!(effective_rights(true).len(),14);
        assert!(effective_rights(true).contains(&(64,"Delete children")));
        assert!(!effective_rights(false).iter().any(|(mask,_)|*mask==64));
    }

    #[test] fn real_ntfs_effective_access_is_read_only_for_file_and_folder(){
        use windows_sys::Win32::Security::{GetSecurityDescriptorDacl,Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW};
        let root=std::env::temp_dir().join(format!("wr-props-effective-{}",std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let Ok((_,attr,locks))=super::super::versions::target(&root)else{
            std::fs::remove_dir_all(root).unwrap();eprintln!("Effective access fixture requires ordinary fixed NTFS");return
        };
        drop(attr);drop(locks);
        let file=root.join("target.txt");let folder=root.join("folder");let sibling=root.join("sibling.txt");
        std::fs::write(&file,b"file data").unwrap();std::fs::write(&sibling,b"sibling data").unwrap();std::fs::create_dir(&folder).unwrap();
        let parent=inspect(&root).unwrap();let neighbor=inspect(&sibling).unwrap();
        let sid=process_account().unwrap().sid;
        for path in [&file,&folder]{
            let before=inspect(path).unwrap();
            let h=open(path,true).unwrap();
            // Scratch only: deny bit 2 directly, grant bit 1 via Everyone,
            // all other standard file rights directly to the current user.
            let text=winrust_common::wide(&format!("D:P(D;;0x00000002;;;{sid})(A;;0x001F01FE;;;{sid})(A;;0x00000001;;;WD)"));
            unsafe{
                let mut raw=std::ptr::null_mut();
                assert_ne!(ConvertStringSecurityDescriptorToSecurityDescriptorW(text.as_ptr(),SDDL_REVISION_1,&mut raw,std::ptr::null_mut()),0);
                let _sd=Local(raw.cast());let(mut present,mut defaulted)=(0,0);let mut dacl=std::ptr::null_mut();
                assert_ne!(GetSecurityDescriptorDacl(raw,&mut present,&mut dacl,&mut defaulted),0);assert_ne!(present,0);
                assert_eq!(SetSecurityInfo(h.as_raw_handle(),SE_FILE_OBJECT,DACL_SECURITY_INFORMATION|DACL_PROTECTION_INFO,
                    std::ptr::null_mut(),std::ptr::null_mut(),dacl,std::ptr::null_mut()),0);
            }
            drop(h);
            let expected=inspect(path).unwrap();assert!(!before.same(&expected));
            assert!(effective_current(path,&before).is_err());
            let result=effective_current(path,&expected).unwrap();
            assert_eq!(result.sid,sid);assert!(!result.null_dacl);
            let read=result.rights.iter().find(|r|r.mask==1).unwrap();
            let write=result.rights.iter().find(|r|r.mask==2).unwrap();
            assert!(read.granted);assert!(!write.granted);
            assert!(result.copy_text().contains("Not granted"));
            assert!(expected.same(&inspect(path).unwrap()));
            let mut opaque=expected.clone();
            opaque.entries[0].kind=9;assert!(!effective_supported(&opaque));
            let mut generic=expected.clone();generic.entries[0].mask=0x80000000;assert!(!effective_supported(&generic));
        }
        assert_eq!(std::fs::read(&file).unwrap(),b"file data");
        assert!(OpenOptions::new().access_mode(2).open(&file).is_err());
        assert!(parent.same(&inspect(&root).unwrap()));assert!(neighbor.same(&inspect(&sibling).unwrap()));
        assert_eq!(std::fs::read(&sibling).unwrap(),b"sibling data");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test] fn explicit_deny_preserves_order_and_limits_rights(){
        let mut bytes=vec![2,0,0,0,3,0,0,0];
        for (kind,flags,rid) in [(1u8,0u8,22u32),(0,0,23),(0,0x10,24)]{
            bytes.extend([kind,flags,20,0]);bytes.extend(1u32.to_le_bytes());
            bytes.extend([1,1,0,0,0,0,0,5]);bytes.extend(rid.to_le_bytes());
        }
        let n=bytes.len()as u16;bytes[2..4].copy_from_slice(&n.to_le_bytes());
        let sid="S-1-5-21-100-200-300-1100";
        assert!(ordinary_user_sid(sid));assert!(!ordinary_user_sid("S-1-5-21-100-200-300-500"));
        assert!(!ordinary_user_sid("S-1-5-32-545"));assert!(!ordinary_user_sid("S-1-1-0"));
        assert!(deny_account_candidate(&Account{name:"Test".into(),kind:"User",sid:sid.into()}));
        assert!(!deny_account_candidate(&Account{name:"Test".into(),kind:"Group",sid:sid.into()}));
        let added=added_deny_acl(&bytes,sid,3,false).unwrap();
        let list=entries(&added).unwrap();
        assert_eq!(list[1].sid,sid);assert_eq!(list[1].kind,1);assert_eq!(list[1].flags,0);
        assert_eq!(list[1].mask,3);assert_eq!(&added[8..28],&bytes[8..28]);
        assert_eq!(&added[list[2].offset..],&bytes[28..]);
        assert!(added_deny_acl(&added,sid,1,false).is_none());
        assert!(added_deny_acl(&bytes,"S-1-1-0",1,false).is_none());
        assert!(added_deny_acl(&bytes,sid,WRITE_DAC,false).is_none());
        assert!(added_deny_acl(&bytes,sid,0,false).is_none());
        assert!(added_deny_acl(&acl_bytes(),sid,1,false).is_none());
        assert!(changed_deny_acl(&added,1,7,false,false).is_none());
        let reduced=changed_deny_acl(&added,1,1,false,false).unwrap();
        assert_eq!(entries(&reduced).unwrap()[1].mask,1);
        let increased=changed_deny_acl(&reduced,1,3,true,false).unwrap();assert_eq!(added,increased);
        assert!(changed_deny_acl(&added,1,WRITE_OWNER,true,false).is_none());
        assert!(changed_deny_acl(&added,1,0,true,false).is_none());
        assert!(removed_deny_acl(&added,2,false).is_none());
        assert_eq!(removed_deny_acl(&added,1,false).unwrap(),bytes);
        let mut inherited=added.clone();inherited[list[1].offset+1]=0x10;
        assert!(removed_deny_acl(&inherited,1,false).is_none());
    }

    #[test] fn real_ntfs_explicit_deny_add_edit_reduce_remove(){
        use windows_sys::Win32::Security::{GetSecurityDescriptorDacl,Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW};
        let root=std::env::temp_dir().join(format!("wr-props-deny-{}",std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let Ok((_,attr,locks))=super::super::versions::target(&root)else{
            std::fs::remove_dir_all(root).unwrap();eprintln!("Deny fixture requires ordinary fixed NTFS");return
        };
        drop(attr);drop(locks);
        let file=root.join("target.txt");let sibling=root.join("sibling.txt");
        std::fs::write(&file,b"target").unwrap();std::fs::write(&sibling,b"sibling").unwrap();
        let current=process_account().unwrap();let target=open(&file,true).unwrap();
        let text=winrust_common::wide(&format!("D:P(A;;FA;;;{})(A;;FA;;;SY)",current.sid));
        unsafe{
            let mut sd=std::ptr::null_mut();
            assert_ne!(ConvertStringSecurityDescriptorToSecurityDescriptorW(text.as_ptr(),SDDL_REVISION_1,&mut sd,std::ptr::null_mut()),0);
            let _sd=Local(sd.cast());let(mut present,mut defaulted)=(0,0);let mut dacl=std::ptr::null_mut();
            assert_ne!(GetSecurityDescriptorDacl(sd,&mut present,&mut dacl,&mut defaulted),0);assert_ne!(present,0);
            assert_eq!(SetSecurityInfo(target.as_raw_handle(),SE_FILE_OBJECT,DACL_SECURITY_INFORMATION|DACL_PROTECTION_INFO,
                std::ptr::null_mut(),std::ptr::null_mut(),dacl,std::ptr::null_mut()),0);
        }
        drop(target);
        let initial=inspect(&file).unwrap();let parent=inspect(&root).unwrap();let neighbor=inspect(&sibling).unwrap();
        assert!(initial.can_add_deny());
        // Synthetic, non-current test SID only. This tests actual descriptor
        // writing, not authentication or real effective-access enforcement.
        let account=Account{name:"Fixture SID".into(),kind:"User",sid:"S-1-5-21-100-200-300-1100".into()};
        let cancelled=DenyEdit::begin_for_account(&file,&initial,&account).unwrap();drop(cancelled);
        assert!(initial.same(&inspect(&file).unwrap()));
        let mut add=DenyEdit::begin_for_account(&file,&initial,&account).unwrap();
        assert!(add.adding());assert!(!add.can_review());add.toggle(1);assert!(add.can_review());add.save().unwrap();drop(add);
        let after_add=inspect(&file).unwrap();
        let idx=after_add.entries.iter().position(|a|a.sid==account.sid&&a.kind==1).unwrap();
        assert_eq!(after_add.entries[idx].mask,1);
        assert!(same_acl(&after_add.acl,&added_deny_acl(initial.acl.as_ref().unwrap(),&account.sid,1,false)));
        assert!(DenyEdit::begin_for_account(&file,&initial,&account).is_err());
        let mut strengthen=DenyEdit::begin_for_account(&file,&after_add,&account).unwrap();
        assert!(!strengthen.adding());strengthen.toggle(2);strengthen.save().unwrap();drop(strengthen);
        let strengthened=inspect(&file).unwrap();assert_eq!(strengthened.entries[idx].mask,3);
        let mut reduce=DenyEdit::begin_existing(&file,&strengthened,idx).unwrap();
        assert!(!reduce.can_strengthen());assert!(!reduce.can_toggle(4));reduce.toggle(4);assert_eq!(reduce.wanted,3);
        reduce.toggle(2);reduce.save().unwrap();drop(reduce);
        let reduced=inspect(&file).unwrap();assert_eq!(reduced.entries[idx].mask,1);
        let mut remove=DenyEdit::begin_existing(&file,&reduced,idx).unwrap();
        remove.review_remove();assert!(remove.removing());remove.save().unwrap();drop(remove);
        let after=inspect(&file).unwrap();assert!(same_acl(&after.acl,&initial.acl));
        assert_eq!(after.owner_sid,initial.owner_sid);assert_eq!(after.group_sid,initial.group_sid);
        assert_eq!(after.control&DACL_PROTECTED,initial.control&DACL_PROTECTED);
        assert!(parent.same(&inspect(&root).unwrap()));assert!(neighbor.same(&inspect(&sibling).unwrap()));
        assert_eq!(std::fs::read(&file).unwrap(),b"target");assert_eq!(std::fs::read(&sibling).unwrap(),b"sibling");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test] fn folder_rules_keep_inherited_and_propagating_entries(){
        let mut bytes=vec![2,0,0,0,4,0,0,0];
        for (kind,flags,rid) in [(1u8,3u8,20u32),(0,3,21),(0,0,22),(0,0x13,23)]{
            bytes.extend([kind,flags,20,0]);bytes.extend(1u32.to_le_bytes());
            bytes.extend([1,1,0,0,0,0,0,5]);bytes.extend(rid.to_le_bytes());
        }
        let n=bytes.len()as u16;bytes[2..4].copy_from_slice(&n.to_le_bytes());
        assert!(folder_acl_supported(&bytes));assert!(insertion_offset(&bytes,false).is_none());
        let added=added_acl(&bytes,"S-1-5-24",0x81,true).unwrap();
        let list=entries(&added).unwrap();
        assert_eq!(list[3].sid,"S-1-5-24");assert_eq!(list[3].flags,0);
        assert_eq!(&added[8..68],&bytes[8..68]);assert_eq!(&added[88..],&bytes[68..]);
        assert!(changed_acl(&added,1,0x81).is_none());
        assert!(removed_acl(&added,1,true).is_none());
        assert!(removed_acl(&added,4,true).is_none());
        assert_eq!(removed_acl(&added,3,true).unwrap(),bytes);
        let mut invalid=bytes.clone();invalid[9]=8;assert!(!folder_acl_supported(&invalid));
        let mut reordered=bytes.clone();reordered[28]=1; // still explicit Deny
        reordered[48]=0;reordered[68]=1;reordered[69]=0; // later explicit Deny
        assert!(!folder_acl_supported(&reordered));
        let mut only=vec![2,0,48,0,2,0,0,0];only.extend_from_slice(&bytes[48..68]);
        only.extend_from_slice(&bytes[28..48]);only[29]=0x0b; // inherit-only Allow
        assert!(folder_acl_supported(&only));
        assert!(removed_acl(&only,0,true).is_none()); // would leave no effective Allow
    }

    #[test] fn scoped_folder_allow_preserves_other_bytes_and_rejects_unsafe_changes(){
        let mut bytes=vec![2,0,0,0,3,0,0,0];
        for (kind,flags,rid) in [(1u8,3u8,22u32),(0,0,23),(0,0x13,24)]{
            bytes.extend([kind,flags,20,0]);bytes.extend(1u32.to_le_bytes());
            bytes.extend([1,1,0,0,0,0,0,5]);bytes.extend(rid.to_le_bytes());
        }
        let n=bytes.len()as u16;bytes[2..4].copy_from_slice(&n.to_le_bytes());
        let sid="S-1-5-21-100-200-300-1100";
        for (flags,_) in FOLDER_SCOPES.into_iter().chain(IMMEDIATE_FOLDER_SCOPES){
            let added=added_acl_scoped(&bytes,sid,128,true,flags).unwrap();
            let list=entries(&added).unwrap();
            assert_eq!(list[2].flags,flags);assert_eq!(list[2].sid,sid);
            assert_eq!(&added[8..48],&bytes[8..48]);assert_eq!(&added[list[3].offset..],&bytes[48..]);
            assert!(added_acl_scoped(&added,sid,1,true,flags).is_none());
            let changed=changed_folder_scope(&added,2,129,0x09).unwrap();
            let c=entries(&changed).unwrap();assert_eq!(c[2].flags,0x09);assert_eq!(c[2].mask,129);
            assert_eq!(removed_folder_scope(&changed,2).unwrap(),bytes);
            assert!(changed_folder_scope(&added,3,128,0).is_none());
        }
        let direct=added_acl(&bytes,sid,128,true).unwrap();
        let scoped=added_acl_scoped(&direct,sid,128,true,3).unwrap();
        assert!(changed_folder_scope(&scoped,2,128,3).is_none()); // duplicate SID/scope
        assert!(added_acl_scoped(&bytes,sid,WRITE_DAC,true,3).is_none());
        assert!(added_acl_scoped(&bytes,sid,1,false,3).is_none());
        for flags in [4,8,0x13,0x80]{assert!(added_acl_scoped(&bytes,sid,1,true,flags).is_none());}
        for sid in ["S-1-3-0","S-1-5-10","S-1-5-18","S-1-5-32-544"]{
            assert!(added_acl_scoped(&bytes,sid,1,true,3).is_none());
        }
        let mut only=vec![2,0,28,0,1,0,0,0];only.extend_from_slice(&bytes[28..48]);
        assert!(changed_folder_scope(&only,0,1,0x0b).is_none()); // last effective Allow
        assert!(removed_folder_scope(&only,0).is_none());
    }

    #[test] fn folder_deny_preserves_explicit_deny_prefix_and_inheritance(){
        let mut bytes=vec![2,0,0,0,5,0,0,0];
        for (kind,flags,rid) in [(1u8,3u8,22u32),(1,0,23),(0,3,24),(1,0x13,25),(0,0x13,26)]{
            bytes.extend([kind,flags,20,0]);bytes.extend(1u32.to_le_bytes());
            bytes.extend([1,1,0,0,0,0,0,5]);bytes.extend(rid.to_le_bytes());
        }
        let n=bytes.len()as u16;bytes[2..4].copy_from_slice(&n.to_le_bytes());
        let sid="S-1-5-21-100-200-300-1100";
        assert!(deny_acl_supported(&bytes,true));assert!(!deny_acl_supported(&bytes,false));
        let added=added_deny_acl(&bytes,sid,3,true).unwrap();
        let list=entries(&added).unwrap();
        assert_eq!(list[2].sid,sid);assert_eq!(list[2].kind,1);assert_eq!(list[2].flags,0);
        assert_eq!(&added[8..48],&bytes[8..48]);
        assert_eq!(&added[list[3].offset..],&bytes[48..]);
        assert!(added_deny_acl(&added,sid,1,true).is_none());
        for i in [0,4]{
            assert!(changed_deny_acl(&added,i,3,true,true).is_none());
            assert!(removed_deny_acl(&added,i,true).is_none());
        }
        let reduced=changed_deny_acl(&added,2,1,false,true).unwrap();
        assert_eq!(entries(&reduced).unwrap()[2].mask,1);
        assert!(changed_deny_acl(&reduced,2,3,false,true).is_none());
        assert_eq!(changed_deny_acl(&reduced,2,3,true,true).unwrap(),added);
        assert_eq!(removed_deny_acl(&added,2,true).unwrap(),bytes);
        let mut generic=bytes.clone();generic[52..56].copy_from_slice(&0x8000_0000u32.to_le_bytes());
        assert!(!deny_acl_supported(&generic,true));
        let mut ineffective=bytes.clone();ineffective[49]=11;ineffective[89]=0x1b;
        assert!(!deny_acl_supported(&ineffective,true));
    }

    #[test] fn scoped_folder_deny_preserves_order_and_requires_verified_scope_change(){
        let mut bytes=vec![2,0,0,0,4,0,0,0];
        for (kind,flags,rid) in [(1u8,3u8,22u32),(0,3,23),(1,0x13,24),(0,0x13,25)]{
            bytes.extend([kind,flags,20,0]);bytes.extend(3u32.to_le_bytes());
            bytes.extend([1,1,0,0,0,0,0,5]);bytes.extend(rid.to_le_bytes());
        }
        let n=bytes.len()as u16;bytes[2..4].copy_from_slice(&n.to_le_bytes());
        let sid="S-1-5-21-100-200-300-1100";
        for (flags,_) in FOLDER_SCOPES.into_iter().chain(IMMEDIATE_FOLDER_SCOPES){
            let added=added_deny_acl_scoped(&bytes,sid,3,true,flags).unwrap();
            let list=entries(&added).unwrap();assert_eq!(list[1].sid,sid);assert_eq!(list[1].flags,flags);
            assert_eq!(&added[8..28],&bytes[8..28]);assert_eq!(&added[list[2].offset..],&bytes[28..]);
            assert!(added_deny_acl_scoped(&added,sid,1,true,if flags==0{3}else{0}).is_none());
            assert!(changed_deny_scope(&added,1,7,false,flags).is_none());
            let reduced=changed_deny_scope(&added,1,1,false,flags).unwrap();
            assert_eq!(entries(&reduced).unwrap()[1].mask,1);
            let new_scope=if flags==0x09{3}else{0x09};
            assert!(changed_deny_scope(&reduced,1,1,false,new_scope).is_none());
            let changed=changed_deny_scope(&reduced,1,3,true,new_scope).unwrap();
            let rules=entries(&changed).unwrap();assert_eq!(rules[1].flags,new_scope);assert_eq!(rules[1].mask,3);
            assert_eq!(removed_deny_scope(&changed,1).unwrap(),bytes);
            assert!(changed_deny_scope(&added,3,1,true,0).is_none());
            assert!(removed_deny_scope(&added,3).is_none());
        }
        // A pre-existing scoped Deny for a non-ordinary SID can be reduced
        // or removed, never strengthened or assigned a different scope.
        assert!(changed_deny_scope(&bytes,0,1,false,3).is_some());
        assert!(changed_deny_scope(&bytes,0,7,true,3).is_none());
        assert!(changed_deny_scope(&bytes,0,1,true,0x09).is_none());
        assert!(removed_deny_scope(&bytes,0).is_some());
        assert!(added_deny_acl_scoped(&bytes,sid,1,false,3).is_none());
        assert!(added_deny_acl_scoped(&bytes,sid,WRITE_DAC,true,3).is_none());
        assert!(added_deny_acl_scoped(&bytes,"S-1-1-0",1,true,3).is_none());
        for flags in [4,8,0x13,0x80]{assert!(added_deny_acl_scoped(&bytes,sid,1,true,flags).is_none());}
    }

    #[test] fn real_ntfs_folder_only_deny_edits_do_not_propagate(){
        use windows_sys::Win32::Security::{GetSecurityDescriptorDacl,Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW};
        let root=std::env::temp_dir().join(format!("wr-props-folder-deny-{}",std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let Ok((_,attr,locks))=super::super::versions::target(&root)else{
            std::fs::remove_dir_all(root).unwrap();eprintln!("Folder Deny fixture requires ordinary fixed NTFS");return
        };
        drop(attr);drop(locks);
        let account=process_account().unwrap();let parent=open(&root,true).unwrap();
        let text=winrust_common::wide(&format!("D:P(A;OICI;FA;;;{})(A;OICI;FA;;;SY)",account.sid));
        unsafe{
            let mut sd=std::ptr::null_mut();
            assert_ne!(ConvertStringSecurityDescriptorToSecurityDescriptorW(text.as_ptr(),SDDL_REVISION_1,&mut sd,std::ptr::null_mut()),0);
            let _sd=Local(sd.cast());let(mut present,mut defaulted)=(0,0);let mut dacl=std::ptr::null_mut();
            assert_ne!(GetSecurityDescriptorDacl(sd,&mut present,&mut dacl,&mut defaulted),0);assert_ne!(present,0);
            assert_eq!(SetSecurityInfo(parent.as_raw_handle(),SE_FILE_OBJECT,DACL_SECURITY_INFORMATION|DACL_PROTECTION_INFO,
                std::ptr::null_mut(),std::ptr::null_mut(),dacl,std::ptr::null_mut()),0);
        }
        drop(parent);
        let folder=root.join("folder");let sibling=root.join("sibling");
        let sub=folder.join("sub");let child=folder.join("child.txt");let nested=sub.join("nested.txt");
        std::fs::create_dir_all(&sub).unwrap();std::fs::create_dir_all(&sibling).unwrap();
        std::fs::write(&child,b"child content").unwrap();std::fs::write(&nested,b"nested content").unwrap();
        let unchanged_paths=[&root,&sibling,&sub,&child,&nested];
        let unchanged:Vec<_>=unchanged_paths.iter().map(|p|inspect(p).unwrap()).collect();
        let check_unchanged=||{
            for (path,before) in unchanged_paths.iter().zip(&unchanged){
                assert!(before.same(&inspect(path).unwrap()),"Unexpected descendant or parent change: {}",path.display());
            }
            assert_eq!(std::fs::read(&child).unwrap(),b"child content");assert_eq!(std::fs::read(&nested).unwrap(),b"nested content");
        };
        let initial=inspect(&folder).unwrap();
        assert!(initial.can_add_deny(),"Unexpected folder ACL: {}",initial.sddl);
        assert!(initial.entries.iter().any(|a|a.flags&3!=0));
        let account=Account{name:"Fixture SID".into(),kind:"User",sid:"S-1-5-21-100-200-300-1100".into()};
        let cancelled=DenyEdit::begin_for_account(&folder,&initial,&account).unwrap();
        assert!(cancelled.folder());assert_eq!(cancelled.rights(),&FOLDER_RIGHTS);drop(cancelled);
        assert!(initial.same(&inspect(&folder).unwrap()));check_unchanged();
        let mut add=DenyEdit::begin_for_account(&folder,&initial,&account).unwrap();
        assert!(add.adding());assert!(!add.can_review());add.toggle(2);assert!(add.can_review());
        // An open directory-listing handle must block the exclusive save.
        let busy=OpenOptions::new().access_mode(FILE_LIST_DIRECTORY)
            .share_mode(FILE_SHARE_READ|FILE_SHARE_WRITE|FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(&folder).unwrap();
        assert!(add.save().is_err());drop(busy);
        assert!(initial.same(&inspect(&folder).unwrap()));check_unchanged();
        add.save().unwrap();drop(add);check_unchanged();
        let added=inspect(&folder).unwrap();
        let index=added.entries.iter().position(|a|a.sid==account.sid&&a.kind==1).unwrap();
        assert_eq!(added.entries[index].flags,0);assert_eq!(added.entries[index].mask,2);
        assert!(same_acl(&added.acl,&added_deny_acl(initial.acl.as_ref().unwrap(),&account.sid,2,true)));
        assert!(DenyEdit::begin_for_account(&folder,&initial,&account).is_err());
        let future=folder.join("future.txt");std::fs::write(&future,b"future").unwrap();
        assert!(!inspect(&future).unwrap().entries.iter().any(|a|a.sid==account.sid));
        let future_sub=folder.join("future-sub");std::fs::create_dir(&future_sub).unwrap();
        assert!(!inspect(&future_sub).unwrap().entries.iter().any(|a|a.sid==account.sid));
        let before_future=inspect(&future).unwrap();let before_future_sub=inspect(&future_sub).unwrap();
        let mut strengthen=DenyEdit::begin_for_account(&folder,&added,&account).unwrap();
        assert!(!strengthen.adding());strengthen.toggle(1);strengthen.save().unwrap();drop(strengthen);check_unchanged();
        let strengthened=inspect(&folder).unwrap();assert_eq!(strengthened.entries[index].mask,3);
        let mut reduce=DenyEdit::begin_existing(&folder,&strengthened,index).unwrap();
        assert!(!reduce.can_strengthen());assert!(!reduce.can_toggle(4));reduce.toggle(1);reduce.save().unwrap();drop(reduce);check_unchanged();
        let reduced=inspect(&folder).unwrap();assert_eq!(reduced.entries[index].mask,2);
        let mut remove=DenyEdit::begin_existing(&folder,&reduced,index).unwrap();assert!(remove.can_remove());remove.review_remove();
        remove.save().unwrap();drop(remove);check_unchanged();
        let final_state=inspect(&folder).unwrap();assert!(same_acl(&initial.acl,&final_state.acl));
        assert_eq!(initial.owner_sid,final_state.owner_sid);assert_eq!(initial.group_sid,final_state.group_sid);
        assert_eq!(initial.control&DACL_PROTECTED,final_state.control&DACL_PROTECTED);
        assert!(before_future.same(&inspect(&future).unwrap()));assert!(before_future_sub.same(&inspect(&future_sub).unwrap()));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test] fn real_ntfs_scoped_folder_deny_changes_only_target_and_future_inheritance(){
        use windows_sys::Win32::Security::{GetSecurityDescriptorDacl,Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW};
        let root=std::env::temp_dir().join(format!("wr-props-folder-scoped-deny-{}",std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let Ok((_,attr,locks))=super::super::versions::target(&root)else{
            std::fs::remove_dir_all(root).unwrap();eprintln!("Scoped Deny fixture requires ordinary fixed NTFS");return
        };
        drop(attr);drop(locks);
        let account=process_account().unwrap();let parent=open(&root,true).unwrap();
        let text=winrust_common::wide(&format!("D:P(A;OICI;FA;;;{})(A;OICI;FA;;;SY)",account.sid));
        unsafe{
            let mut sd=std::ptr::null_mut();
            assert_ne!(ConvertStringSecurityDescriptorToSecurityDescriptorW(text.as_ptr(),SDDL_REVISION_1,&mut sd,std::ptr::null_mut()),0);
            let _sd=Local(sd.cast());let(mut present,mut defaulted)=(0,0);let mut dacl=std::ptr::null_mut();
            assert_ne!(GetSecurityDescriptorDacl(sd,&mut present,&mut dacl,&mut defaulted),0);assert_ne!(present,0);
            assert_eq!(SetSecurityInfo(parent.as_raw_handle(),SE_FILE_OBJECT,DACL_SECURITY_INFORMATION|DACL_PROTECTION_INFO,
                std::ptr::null_mut(),std::ptr::null_mut(),dacl,std::ptr::null_mut()),0);
        }
        drop(parent);
        let folder=root.join("folder");let sibling=root.join("sibling");
        let sub=folder.join("sub");let child=folder.join("child.txt");let nested=sub.join("nested.txt");
        std::fs::create_dir_all(&sub).unwrap();std::fs::create_dir_all(&sibling).unwrap();
        std::fs::write(&child,b"child content").unwrap();std::fs::write(&nested,b"nested content").unwrap();
        let unchanged_paths=[&root,&sibling,&sub,&child,&nested];
        let unchanged:Vec<_>=unchanged_paths.iter().map(|p|inspect(p).unwrap()).collect();
        let check_unchanged=||{
            for (path,before) in unchanged_paths.iter().zip(&unchanged){
                assert!(before.same(&inspect(path).unwrap()),"Unexpected descendant or parent change: {}",path.display());
            }
            assert_eq!(std::fs::read(&child).unwrap(),b"child content");assert_eq!(std::fs::read(&nested).unwrap(),b"nested content");
        };
        let initial=inspect(&folder).unwrap();assert!(initial.can_add_deny());
        let account=Account{name:"Fixture SID".into(),kind:"User",sid:"S-1-5-21-100-200-300-1100".into()};
        let mut cancelled=DenyEdit::begin_for_account(&folder,&initial,&account).unwrap();
        assert_eq!(cancelled.selected_scope(),0);cancelled.choose_scope(3);cancelled.toggle(2);
        assert!(cancelled.can_review());drop(cancelled);
        assert!(initial.same(&inspect(&folder).unwrap()));check_unchanged();
        let mut add=DenyEdit::begin_for_account(&folder,&initial,&account).unwrap();
        for (flags,_) in FOLDER_SCOPES.into_iter().chain(IMMEDIATE_FOLDER_SCOPES){assert!(add.scope_available(flags));}
        add.choose_scope(3);add.toggle(2);assert!(add.can_review());
        let busy=OpenOptions::new().access_mode(FILE_LIST_DIRECTORY)
            .share_mode(FILE_SHARE_READ|FILE_SHARE_WRITE|FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(&folder).unwrap();
        assert!(add.save().is_err());drop(busy);
        assert!(initial.same(&inspect(&folder).unwrap()));check_unchanged();
        add.save().unwrap();drop(add);check_unchanged();
        let added=inspect(&folder).unwrap();
        let index=added.entries.iter().position(|a|a.sid==account.sid&&a.kind==1).unwrap();
        assert_eq!(added.entries[index].flags,3);assert_eq!(added.entries[index].mask,2);
        assert!(same_acl(&added.acl,&added_deny_acl_scoped(initial.acl.as_ref().unwrap(),&account.sid,2,true,3)));
        assert!(DenyEdit::begin_for_account(&folder,&initial,&account).is_err());
        let first_file=folder.join("new-before.txt");let first_sub=folder.join("new-before-sub");
        std::fs::write(&first_file,b"before").unwrap();std::fs::create_dir(&first_sub).unwrap();
        let first_file_acl=inspect(&first_file).unwrap();let first_sub_acl=inspect(&first_sub).unwrap();
        assert!(first_file_acl.entries.iter().any(|a|a.sid==account.sid&&a.kind==1&&a.flags==0x10&&a.mask==2));
        assert!(first_sub_acl.entries.iter().any(|a|a.sid==account.sid&&a.kind==1&&a.flags==0x13&&a.mask==2));
        // A syntactically valid fixture SID is not sufficient for recursive
        // Deny. No alternate Windows account is created by this CI fixture.
        let cancel=std::sync::atomic::AtomicBool::new(false);
        let preview=preview_propagation(&folder,&added,&added.entries[index],&cancel).unwrap();
        assert!(!preview.partial);assert_eq!(preview.rows.len(),5);
        assert_eq!(preview.apply_count(),0);assert!(preview.deny_account.is_none());
        assert!(apply_propagation(&preview,&cancel,|_|panic!("Unresolved SID must not write")).is_err());
        check_unchanged();assert!(added.same(&inspect(&folder).unwrap()));
        assert!(first_file_acl.same(&inspect(&first_file).unwrap()));assert!(first_sub_acl.same(&inspect(&first_sub).unwrap()));
        let mut row=DenyEdit::begin_existing(&folder,&added,index).unwrap();
        assert!(!row.can_choose_scope());row.choose_scope(0x09);row.toggle(1);
        assert_eq!(row.selected_scope(),3);assert_eq!(row.wanted,2);assert!(!row.can_review());drop(row);
        let mut change=DenyEdit::begin_for_account(&folder,&added,&account).unwrap();
        assert!(!change.adding());assert!(change.can_choose_scope());change.choose_scope(0x09);
        assert!(change.can_review()); // scope-only change must be confirmable
        change.save().unwrap();drop(change);check_unchanged();
        let scoped=inspect(&folder).unwrap();assert_eq!(scoped.entries[index].flags,0x09);assert_eq!(scoped.entries[index].mask,2);
        let mut strengthen=DenyEdit::begin_for_account(&folder,&scoped,&account).unwrap();
        strengthen.toggle(1);strengthen.save().unwrap();drop(strengthen);
        let stronger=inspect(&folder).unwrap();assert_eq!(stronger.entries[index].mask,3);
        let mut reduce=DenyEdit::begin_existing(&folder,&stronger,index).unwrap();
        reduce.toggle(1);assert_eq!(reduce.selected_scope(),0x09);reduce.save().unwrap();drop(reduce);check_unchanged();
        let reduced=inspect(&folder).unwrap();assert_eq!(reduced.entries[index].mask,2);
        assert!(first_file_acl.same(&inspect(&first_file).unwrap()));assert!(first_sub_acl.same(&inspect(&first_sub).unwrap()));
        let later_file=folder.join("new-after.txt");let later_sub=folder.join("new-after-sub");
        std::fs::write(&later_file,b"after").unwrap();std::fs::create_dir(&later_sub).unwrap();
        let later_file_acl=inspect(&later_file).unwrap();let later_sub_acl=inspect(&later_sub).unwrap();
        assert!(later_file_acl.entries.iter().any(|a|a.sid==account.sid&&a.kind==1&&a.flags==0x10&&a.mask==2));
        assert!(later_sub_acl.entries.iter().any(|a|a.sid==account.sid&&a.kind==1&&a.flags==0x19&&a.mask==2));
        let mut remove=DenyEdit::begin_existing(&folder,&reduced,index).unwrap();
        assert!(remove.can_remove());remove.review_remove();assert!(remove.can_review());remove.save().unwrap();drop(remove);
        let after=inspect(&folder).unwrap();assert!(same_acl(&initial.acl,&after.acl));
        assert_eq!(initial.owner_sid,after.owner_sid);assert_eq!(initial.group_sid,after.group_sid);
        assert_eq!(initial.control&DACL_PROTECTED,after.control&DACL_PROTECTED);check_unchanged();
        assert!(first_file_acl.same(&inspect(&first_file).unwrap()));assert!(first_sub_acl.same(&inspect(&first_sub).unwrap()));
        assert!(later_file_acl.same(&inspect(&later_file).unwrap()));assert!(later_sub_acl.same(&inspect(&later_sub).unwrap()));
        let final_child=folder.join("new-final.txt");std::fs::write(&final_child,b"final").unwrap();
        let final_acl=inspect(&final_child).unwrap();
        assert!(!final_acl.entries.iter().any(|a|a.sid==account.sid));
        let mut extra=DenyEdit::begin_for_account(&folder,&after,&account).unwrap();extra.choose_scope(2);
        extra.toggle(DELETE_RIGHT);extra.toggle(DELETE_CHILD_RIGHT);
        assert!(!extra.scope_available(3));assert!(!extra.can_toggle(READ_CONTROL));assert!(!extra.can_toggle(SYNCHRONIZE_RIGHT));
        assert!(extra.can_review());extra.save().unwrap();drop(extra);check_unchanged();
        let saved=inspect(&folder).unwrap();
        assert!(same_acl(&saved.acl,&added_deny_acl_scoped(after.acl.as_ref().unwrap(),&account.sid,DELETE_RIGHT|DELETE_CHILD_RIGHT,true,2)));
        let new_sub=folder.join("extra-sub");let new_file=folder.join("extra-file.txt");
        std::fs::create_dir(&new_sub).unwrap();std::fs::write(&new_file,b"new").unwrap();
        assert!(inspect(&new_sub).unwrap().entries.iter().any(|a|a.sid==account.sid&&a.kind==1&&a.flags==0x12&&a.mask==(DELETE_RIGHT|DELETE_CHILD_RIGHT)));
        assert!(!inspect(&new_file).unwrap().entries.iter().any(|a|a.sid==account.sid));
        assert!(final_acl.same(&inspect(&final_child).unwrap()));
        let index=saved.entries.iter().position(|a|a.sid==account.sid&&a.kind==1).unwrap();
        let mut reduce=DenyEdit::begin_existing(&folder,&saved,index).unwrap();reduce.toggle(DELETE_CHILD_RIGHT);
        reduce.save().unwrap();drop(reduce);
        let reduced=inspect(&folder).unwrap();assert_eq!(reduced.entries[index].mask,DELETE_RIGHT);
        let row=DenyEdit::begin_existing(&folder,&reduced,index).unwrap();assert!(!row.can_toggle(DELETE_CHILD_RIGHT));drop(row);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test] fn folder_inheritance_conversion_keeps_propagation_flags_and_order(){
        let mut bytes=vec![2,0,0,0,4,0,0,0];
        for (kind,flags,rid) in [(1u8,0u8,22u32),(1,0x13,23),(0,0x13,24),(0,0x1b,25)]{
            bytes.extend([kind,flags,20,0]);bytes.extend(1u32.to_le_bytes());
            bytes.extend([1,1,0,0,0,0,0,5]);bytes.extend(rid.to_le_bytes());
        }
        let n=bytes.len()as u16;bytes[2..4].copy_from_slice(&n.to_le_bytes());
        assert!(protect_keep_rules(&bytes).is_none());
        let changed=protect_keep_rules_scoped(&bytes,true).unwrap();
        let mut expected=bytes.clone();expected[29]=3;expected[49]=3;expected[69]=0x0b;
        assert_eq!(changed,expected);
        assert!(folder_acl_supported(&changed));
        let mut reordered=bytes.clone();reordered[8]=0; // explicit Allow before inherited Deny
        assert!(protect_keep_rules_scoped(&reordered,true).is_none());
        let mut malformed=bytes.clone();malformed[29]=0x18; // inherit-only without OI/CI
        assert!(protect_keep_rules_scoped(&malformed,true).is_none());
        let mut generic=bytes.clone();generic[52..56].copy_from_slice(&0x8000_0000u32.to_le_bytes());
        assert!(protect_keep_rules_scoped(&generic,true).is_none());
        let mut creator=bytes.clone();creator[63]=3;creator[64..68].copy_from_slice(&0u32.to_le_bytes());
        assert!(protect_keep_rules_scoped(&creator,true).is_none());
        let mut ineffective=bytes.clone();ineffective[49]=0x1b; // no effective Allow left
        assert!(protect_keep_rules_scoped(&ineffective,true).is_none());
    }

    #[test] fn real_ntfs_folder_disable_inheritance_keeps_rules_and_children(){
        use windows_sys::Win32::Security::{GetSecurityDescriptorDacl,Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW};
        let root=std::env::temp_dir().join(format!("wr-props-folder-inherit-{}",std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let Ok((_,attr,locks))=super::super::versions::target(&root)else{
            std::fs::remove_dir_all(root).unwrap();eprintln!("Folder inheritance fixture requires ordinary fixed NTFS");return
        };
        drop(attr);drop(locks);
        let account=process_account().unwrap();let parent=open(&root,true).unwrap();
        let text=winrust_common::wide(&format!("D:P(A;OICI;FA;;;{})(A;OICI;FA;;;SY)",account.sid));
        unsafe{
            let mut sd=std::ptr::null_mut();
            assert_ne!(ConvertStringSecurityDescriptorToSecurityDescriptorW(text.as_ptr(),SDDL_REVISION_1,&mut sd,std::ptr::null_mut()),0);
            let _sd=Local(sd.cast());let(mut present,mut defaulted)=(0,0);let mut dacl=std::ptr::null_mut();
            assert_ne!(GetSecurityDescriptorDacl(sd,&mut present,&mut dacl,&mut defaulted),0);assert_ne!(present,0);
            assert_eq!(SetSecurityInfo(parent.as_raw_handle(),SE_FILE_OBJECT,DACL_SECURITY_INFORMATION|DACL_PROTECTION_INFO,
                std::ptr::null_mut(),std::ptr::null_mut(),dacl,std::ptr::null_mut()),0);
        }
        drop(parent);
        let folder=root.join("folder");let sibling=root.join("sibling");
        let sub=folder.join("sub");let child=folder.join("child.txt");let nested=sub.join("nested.txt");
        std::fs::create_dir_all(&sub).unwrap();std::fs::create_dir_all(&sibling).unwrap();
        std::fs::write(&child,b"child content").unwrap();std::fs::write(&nested,b"nested content").unwrap();
        let unchanged_paths=[&root,&sibling,&sub,&child,&nested];
        let unchanged:Vec<_>=unchanged_paths.iter().map(|p|inspect(p).unwrap()).collect();
        let check_unchanged=||{
            for (path,before) in unchanged_paths.iter().zip(&unchanged){
                assert!(before.same(&inspect(path).unwrap()),"Unexpected descendant or parent change: {}",path.display());
            }
            assert_eq!(std::fs::read(&child).unwrap(),b"child content");assert_eq!(std::fs::read(&nested).unwrap(),b"nested content");
        };
        let initial=inspect(&folder).unwrap();
        assert!(initial.can_disable_inheritance(),"Unexpected folder ACL: {}",initial.sddl);
        assert!(initial.entries.iter().any(|a|a.flags&0x13==0x13));
        let planned=protect_keep_rules_scoped(initial.acl.as_ref().unwrap(),true).unwrap();
        let old_child=inspect(&child).unwrap();let old_sub=inspect(&sub).unwrap();
        let cancelled=InheritanceEdit::begin(&folder,&initial).unwrap();
        assert!(cancelled.folder());assert!(cancelled.counts().1>0);drop(cancelled);
        assert!(initial.same(&inspect(&folder).unwrap()));check_unchanged();
        let edit=InheritanceEdit::begin(&folder,&initial).unwrap();
        let busy=OpenOptions::new().access_mode(FILE_LIST_DIRECTORY)
            .share_mode(FILE_SHARE_READ|FILE_SHARE_WRITE|FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(&folder).unwrap();
        assert!(edit.save().is_err());drop(busy);
        assert!(initial.same(&inspect(&folder).unwrap()));check_unchanged();
        edit.save().unwrap();drop(edit);check_unchanged();
        let after=inspect(&folder).unwrap();
        assert_ne!(after.control&DACL_PROTECTED,0);
        assert!(same_acl(&after.acl,&Some(planned)));
        assert_eq!(after.owner_sid,initial.owner_sid);assert_eq!(after.group_sid,initial.group_sid);
        assert!(!after.can_disable_inheritance());assert!(InheritanceEdit::begin(&folder,&initial).is_err());
        // Newly created descendants still inherit the preserved OI/CI rights,
        // despite this directory no longer inheriting from its own parent.
        let future=folder.join("future.txt");std::fs::write(&future,b"future").unwrap();
        let future_sub=folder.join("future-sub");std::fs::create_dir(&future_sub).unwrap();
        let future_acl=inspect(&future).unwrap();let future_sub_acl=inspect(&future_sub).unwrap();
        assert!(same_acl(&future_acl.acl,&old_child.acl));
        assert!(same_acl(&future_sub_acl.acl,&old_sub.acl));
        check_unchanged();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test] fn real_ntfs_folder_enable_inheritance_keeps_direct_rules_and_children(){
        use windows_sys::Win32::Security::{GetSecurityDescriptorDacl,Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW};
        let root=std::env::temp_dir().join(format!("wr-props-folder-enable-{}",std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let Ok((_,attr,locks))=super::super::versions::target(&root)else{
            std::fs::remove_dir_all(root).unwrap();eprintln!("Folder enable-inheritance fixture requires ordinary fixed NTFS");return
        };
        drop(attr);drop(locks);
        let account=process_account().unwrap();let parent=open(&root,true).unwrap();
        let text=winrust_common::wide(&format!("D:P(A;OICI;FA;;;{})(A;OICI;FA;;;SY)(A;OI;0x1;;;S-1-5-21-100-200-300-1101)(A;CI;0x2;;;S-1-5-21-100-200-300-1102)(A;CINP;0x4;;;S-1-5-21-100-200-300-1103)(A;OICIIO;0x80;;;S-1-5-21-100-200-300-1104)(A;OINP;0x100;;;S-1-5-21-100-200-300-1105)",account.sid));
        unsafe{
            let mut sd=std::ptr::null_mut();
            assert_ne!(ConvertStringSecurityDescriptorToSecurityDescriptorW(text.as_ptr(),SDDL_REVISION_1,&mut sd,std::ptr::null_mut()),0);
            let _sd=Local(sd.cast());let(mut present,mut defaulted)=(0,0);let mut dacl=std::ptr::null_mut();
            assert_ne!(GetSecurityDescriptorDacl(sd,&mut present,&mut dacl,&mut defaulted),0);assert_ne!(present,0);
            assert_eq!(SetSecurityInfo(parent.as_raw_handle(),SE_FILE_OBJECT,DACL_SECURITY_INFORMATION|DACL_PROTECTION_INFO,
                std::ptr::null_mut(),std::ptr::null_mut(),dacl,std::ptr::null_mut()),0);
        }
        drop(parent);
        let folder=root.join("folder");let sibling=root.join("sibling");
        std::fs::create_dir_all(&folder).unwrap();std::fs::create_dir_all(&sibling).unwrap();
        // A protected directory with only its own explicit ACEs; do this
        // before creating any descendants, on this disposable fixture only.
        let direct=open(&folder,true).unwrap();
        let text=winrust_common::wide(&format!("D:P(A;OICI;FA;;;{})(A;OICI;FA;;;SY)",account.sid));
        unsafe{
            let mut sd=std::ptr::null_mut();
            assert_ne!(ConvertStringSecurityDescriptorToSecurityDescriptorW(text.as_ptr(),SDDL_REVISION_1,&mut sd,std::ptr::null_mut()),0);
            let _sd=Local(sd.cast());let(mut present,mut defaulted)=(0,0);let mut dacl=std::ptr::null_mut();
            assert_ne!(GetSecurityDescriptorDacl(sd,&mut present,&mut dacl,&mut defaulted),0);assert_ne!(present,0);
            assert_eq!(SetSecurityInfo(direct.as_raw_handle(),SE_FILE_OBJECT,DACL_SECURITY_INFORMATION|DACL_PROTECTION_INFO,
                std::ptr::null_mut(),std::ptr::null_mut(),dacl,std::ptr::null_mut()),0);
        }
        drop(direct);
        let sub=folder.join("sub");let child=folder.join("child.txt");let nested=sub.join("nested.txt");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(&child,b"child content").unwrap();std::fs::write(&nested,b"nested content").unwrap();
        let paths=[&root,&sibling,&sub,&child,&nested];
        let unchanged:Vec<_>=paths.iter().map(|p|inspect(p).unwrap()).collect();
        let check_unchanged=||{
            for (path,before) in paths.iter().zip(&unchanged){
                assert!(before.same(&inspect(path).unwrap()),"Unexpected descendant or parent change: {}",path.display());
            }
            assert_eq!(std::fs::read(&child).unwrap(),b"child content");assert_eq!(std::fs::read(&nested).unwrap(),b"nested content");
        };
        let initial=inspect(&folder).unwrap();assert!(initial.can_enable_inheritance(),"{}",initial.sddl);
        let planned=derive_enable_acl(initial.acl.as_ref().unwrap(),unchanged[0].acl.as_ref().unwrap(),true).unwrap();
        // The OS-created sibling gives an independent reference for all
        // inherited rule flags, SID/mask and order.
        let reviewed=entries(&planned).unwrap();
        let view=|rules:&[Ace]|rules.iter().map(|a|(a.kind,a.flags,a.mask,a.sid.clone())).collect::<Vec<_>>();
        assert_eq!(view(&reviewed[initial.entries.len()..]),view(&unchanged[1].entries));
        let cancelled=EnableInheritanceEdit::begin(&folder,&initial).unwrap();
        assert!(cancelled.folder());assert!(cancelled.counts().1>0);assert!(cancelled.pages()>1);drop(cancelled);
        assert!(initial.same(&inspect(&folder).unwrap()));check_unchanged();
        // Mutate only a disposable parent's non-inheritable ACE while the
        // selected protected folder is under review; its save must refuse.
        let stale=EnableInheritanceEdit::begin(&folder,&initial).unwrap();
        let sid="S-1-5-21-100-200-300-1199";
        let mut parent_edit=Edit::begin_add(&root,&unchanged[0],sid).unwrap();
        parent_edit.toggle(128);parent_edit.save().unwrap();drop(parent_edit);
        assert!(stale.save().is_err());drop(stale);
        assert!(initial.same(&inspect(&folder).unwrap()));
        let changed_parent=inspect(&root).unwrap();
        let index=changed_parent.entries.iter().position(|a|a.sid==sid&&a.flags==0).unwrap();
        let mut restore_parent=Edit::begin(&root,&changed_parent,index).unwrap();
        restore_parent.review_remove();restore_parent.save().unwrap();drop(restore_parent);
        check_unchanged();
        let edit=EnableInheritanceEdit::begin(&folder,&initial).unwrap();
        let busy=OpenOptions::new().access_mode(FILE_LIST_DIRECTORY)
            .share_mode(FILE_SHARE_READ|FILE_SHARE_WRITE|FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(&folder).unwrap();
        assert!(edit.save().is_err());drop(busy);
        assert!(initial.same(&inspect(&folder).unwrap()));check_unchanged();
        edit.save().unwrap();drop(edit);check_unchanged();
        let after=inspect(&folder).unwrap();assert_eq!(after.control&DACL_PROTECTED,0);
        assert!(same_acl(&after.acl,&Some(planned)));
        assert_eq!(after.owner_sid,initial.owner_sid);assert_eq!(after.group_sid,initial.group_sid);
        assert!(!after.can_enable_inheritance());assert!(EnableInheritanceEdit::begin(&folder,&initial).is_err());
        // New children may inherit the newly enabled rules, while existing
        // descendants stay untouched for this nonrecursive save.
        let future=folder.join("future.txt");std::fs::write(&future,b"future").unwrap();
        let future_sub=folder.join("future-sub");std::fs::create_dir(&future_sub).unwrap();
        let future_acl=inspect(&future).unwrap();let future_sub_acl=inspect(&future_sub).unwrap();
        assert!(future_acl.entries.iter().any(|a|a.sid=="S-1-5-21-100-200-300-1101"&&a.flags&0x10!=0));
        assert!(future_sub_acl.entries.iter().any(|a|a.sid=="S-1-5-21-100-200-300-1102"&&a.flags&0x10!=0));
        assert!(!future_sub_acl.entries.iter().any(|a|a.sid=="S-1-5-21-100-200-300-1103"));
        check_unchanged();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test] fn real_ntfs_folder_only_allow_edits_do_not_propagate(){
        use windows_sys::Win32::Security::{GetSecurityDescriptorDacl,Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW};
        let root=std::env::temp_dir().join(format!("wr-props-folder-allow-{}",std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let Ok((_,attr,locks))=super::super::versions::target(&root)else{
            std::fs::remove_dir_all(root).unwrap();eprintln!("Folder ACL fixture requires ordinary fixed NTFS");return
        };
        drop(attr);drop(locks);
        let account=process_account().unwrap();let parent=open(&root,true).unwrap();
        let text=winrust_common::wide(&format!("D:P(A;OICI;FA;;;{})(A;OICI;FA;;;SY)",account.sid));
        unsafe{
            let mut sd=std::ptr::null_mut();
            assert_ne!(ConvertStringSecurityDescriptorToSecurityDescriptorW(text.as_ptr(),SDDL_REVISION_1,&mut sd,std::ptr::null_mut()),0);
            let _sd=Local(sd.cast());let(mut present,mut defaulted)=(0,0);let mut dacl=std::ptr::null_mut();
            assert_ne!(GetSecurityDescriptorDacl(sd,&mut present,&mut dacl,&mut defaulted),0);assert_ne!(present,0);
            assert_eq!(SetSecurityInfo(parent.as_raw_handle(),SE_FILE_OBJECT,DACL_SECURITY_INFORMATION|DACL_PROTECTION_INFO,
                std::ptr::null_mut(),std::ptr::null_mut(),dacl,std::ptr::null_mut()),0);
        }
        drop(parent);
        let folder=root.join("folder");let sibling=root.join("sibling");
        let sub=folder.join("sub");let child=folder.join("child.txt");let nested=sub.join("nested.txt");
        std::fs::create_dir_all(&sub).unwrap();std::fs::create_dir_all(&sibling).unwrap();
        std::fs::write(&child,b"child content").unwrap();std::fs::write(&nested,b"nested content").unwrap();
        let unchanged_paths=[&root,&sibling,&sub,&child,&nested];
        let unchanged:Vec<_>=unchanged_paths.iter().map(|p|inspect(p).unwrap()).collect();
        let check_unchanged=||{
            for (path,before) in unchanged_paths.iter().zip(&unchanged){
                assert!(before.same(&inspect(path).unwrap()),"Unexpected descendant or parent change: {}",path.display());
            }
            assert_eq!(std::fs::read(&child).unwrap(),b"child content");assert_eq!(std::fs::read(&nested).unwrap(),b"nested content");
        };
        let initial=inspect(&folder).unwrap();
        assert!(initial.can_add(),"Unexpected folder ACL: {}",initial.sddl);
        assert!(initial.entries.iter().any(|a|a.flags&3!=0));
        let sid="S-1-5-19"; // Local Service, read-attributes only on isolated scratch folder
        assert!(!initial.entries.iter().any(|a|a.sid==sid));
        let cancelled=Edit::begin_add(&folder,&initial,sid).unwrap();assert!(cancelled.folder());drop(cancelled);
        assert!(initial.same(&inspect(&folder).unwrap()));check_unchanged();
        let mut add=Edit::begin_add(&folder,&initial,sid).unwrap();add.toggle(128);
        // A directory-listing handle prevents the exclusive save. No shared
        // mutation fallback is permitted.
        let busy=OpenOptions::new().access_mode(FILE_LIST_DIRECTORY)
            .share_mode(FILE_SHARE_READ|FILE_SHARE_WRITE|FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(&folder).unwrap();
        assert!(add.save().is_err());drop(busy);
        assert!(initial.same(&inspect(&folder).unwrap()));
        add.save().unwrap();drop(add);check_unchanged();
        let added=inspect(&folder).unwrap();
        let index=added.entries.iter().position(|a|a.sid==sid&&a.flags==0).unwrap();
        assert_eq!(added.entries[index].mask,128);
        assert!(same_acl(&added.acl,&added_acl(initial.acl.as_ref().unwrap(),sid,128,true)));
        assert!(Edit::begin_add(&folder,&initial,sid).is_err());
        let future=folder.join("future.txt");std::fs::write(&future,b"future").unwrap();
        assert!(!inspect(&future).unwrap().entries.iter().any(|a|a.sid==sid));std::fs::remove_file(future).unwrap();
        let mut edit=Edit::begin(&folder,&added,index).unwrap();edit.toggle(1);edit.save().unwrap();drop(edit);check_unchanged();
        let edited=inspect(&folder).unwrap();assert_eq!(edited.entries[index].mask,129);
        let mut remove=Edit::begin(&folder,&edited,index).unwrap();assert!(remove.can_remove());remove.review_remove();remove.save().unwrap();drop(remove);
        let final_state=inspect(&folder).unwrap();assert!(same_acl(&initial.acl,&final_state.acl));
        assert_eq!(initial.owner_sid,final_state.owner_sid);assert_eq!(initial.group_sid,final_state.group_sid);
        assert_eq!(initial.control&DACL_PROTECTED,final_state.control&DACL_PROTECTED);check_unchanged();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test] fn real_ntfs_scoped_folder_allow_changes_only_target_and_new_children(){
        use windows_sys::Win32::Security::{GetSecurityDescriptorDacl,Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW};
        let root=std::env::temp_dir().join(format!("wr-props-folder-scoped-allow-{}",std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let Ok((_,attr,locks))=super::super::versions::target(&root)else{
            std::fs::remove_dir_all(root).unwrap();eprintln!("Scoped Allow fixture requires ordinary fixed NTFS");return
        };
        drop(attr);drop(locks);
        let account=process_account().unwrap();let parent=open(&root,true).unwrap();
        let text=winrust_common::wide(&format!("D:P(A;OICI;FA;;;{})(A;OICI;FA;;;SY)",account.sid));
        unsafe{
            let mut sd=std::ptr::null_mut();
            assert_ne!(ConvertStringSecurityDescriptorToSecurityDescriptorW(text.as_ptr(),SDDL_REVISION_1,&mut sd,std::ptr::null_mut()),0);
            let _sd=Local(sd.cast());let(mut present,mut defaulted)=(0,0);let mut dacl=std::ptr::null_mut();
            assert_ne!(GetSecurityDescriptorDacl(sd,&mut present,&mut dacl,&mut defaulted),0);assert_ne!(present,0);
            assert_eq!(SetSecurityInfo(parent.as_raw_handle(),SE_FILE_OBJECT,DACL_SECURITY_INFORMATION|DACL_PROTECTION_INFO,
                std::ptr::null_mut(),std::ptr::null_mut(),dacl,std::ptr::null_mut()),0);
        }
        drop(parent);
        let folder=root.join("folder");let sibling=root.join("sibling");
        let sub=folder.join("sub");let child=folder.join("child.txt");let nested=sub.join("nested.txt");
        std::fs::create_dir_all(&sub).unwrap();std::fs::create_dir_all(&sibling).unwrap();
        std::fs::write(&child,b"child content").unwrap();std::fs::write(&nested,b"nested content").unwrap();
        let unchanged_paths=[&root,&sibling,&sub,&child,&nested];
        let unchanged:Vec<_>=unchanged_paths.iter().map(|p|inspect(p).unwrap()).collect();
        let check_unchanged=||{
            for (path,before) in unchanged_paths.iter().zip(&unchanged){
                assert!(before.same(&inspect(path).unwrap()),"Unexpected descendant or parent change: {}",path.display());
            }
            assert_eq!(std::fs::read(&child).unwrap(),b"child content");assert_eq!(std::fs::read(&nested).unwrap(),b"nested content");
        };
        let initial=inspect(&folder).unwrap();assert!(initial.can_add());
        let sid="S-1-5-21-100-200-300-1100";
        let mut direct=Edit::begin_add(&folder,&initial,sid).unwrap();direct.toggle(128);
        direct.save().unwrap();drop(direct);
        let with_direct=inspect(&folder).unwrap();
        let mut next=Edit::begin_add(&folder,&with_direct,sid).unwrap();
        assert_eq!(next.selected_scope(),None);next.toggle(128);assert!(!next.can_review());
        assert!(!next.scope_available(0));assert!(next.scope_available(3));drop(next);
        let direct_index=with_direct.entries.iter().position(|a|a.sid==sid&&a.flags==0).unwrap();
        let mut cleanup=Edit::begin(&folder,&with_direct,direct_index).unwrap();
        cleanup.review_remove();cleanup.save().unwrap();drop(cleanup);
        let initial=inspect(&folder).unwrap();check_unchanged();
        let mut cancelled=Edit::begin_add(&folder,&initial,sid).unwrap();
        assert_eq!(cancelled.selected_scope(),Some(0));cancelled.choose_scope(3);cancelled.toggle(128);
        assert!(cancelled.needs_scope_confirm());assert!(cancelled.can_review());drop(cancelled);
        assert!(initial.same(&inspect(&folder).unwrap()));check_unchanged();
        let mut add=Edit::begin_add(&folder,&initial,sid).unwrap();
        for (flags,_) in FOLDER_SCOPES.into_iter().chain(IMMEDIATE_FOLDER_SCOPES){assert!(add.scope_available(flags));}
        add.choose_scope(3);add.toggle(128);
        let busy=OpenOptions::new().access_mode(FILE_LIST_DIRECTORY)
            .share_mode(FILE_SHARE_READ|FILE_SHARE_WRITE|FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(&folder).unwrap();
        assert!(add.save().is_err());drop(busy);assert!(initial.same(&inspect(&folder).unwrap()));
        add.save().unwrap();drop(add);check_unchanged();
        let added=inspect(&folder).unwrap();let index=added.entries.iter().position(|a|a.sid==sid&&a.flags==3).unwrap();
        assert!(same_acl(&added.acl,&added_acl_scoped(initial.acl.as_ref().unwrap(),sid,128,true,3)));
        assert!(Edit::begin_add(&folder,&initial,sid).is_err());
        let duplicate=Edit::begin_add(&folder,&added,sid).unwrap();
        assert!(!duplicate.scope_available(3));drop(duplicate);
        let before_file=folder.join("future-before.txt");let before_sub=folder.join("future-before-sub");
        std::fs::write(&before_file,b"future before").unwrap();std::fs::create_dir(&before_sub).unwrap();
        let before_file_acl=inspect(&before_file).unwrap();let before_sub_acl=inspect(&before_sub).unwrap();
        assert!(before_file_acl.entries.iter().any(|a|a.sid==sid&&a.flags==0x10&&a.mask==128));
        assert!(before_sub_acl.entries.iter().any(|a|a.sid==sid&&a.flags==0x13&&a.mask==128));
        // Read-only audit of the saved scoped Allow, including old and new descendants.
        let review=Edit::begin(&folder,&added,index).unwrap();
        let rule=review.preview_rule().unwrap();drop(review);
        let cancel=std::sync::atomic::AtomicBool::new(false);
        let report=preview_propagation(&folder,&added,&rule,&cancel).unwrap();
        assert!(!report.partial);
        assert_eq!(report.rows.len(),5);
        let status=|path:&Path|report.rows.iter().find(|row|Path::new(&row.path)==path).map(|row|row.status);
        for p in [&child,&sub,&nested]{
            assert_eq!(status(p.strip_prefix(&folder).unwrap()),Some(PropagationStatus::Candidate));
        }
        for p in [&before_file,&before_sub]{
            assert_eq!(status(p.strip_prefix(&folder).unwrap()),Some(PropagationStatus::Matching));
        }
        let limited=preview_propagation_limited(&folder,&added,&rule,&cancel,1).unwrap();
        assert!(limited.partial);assert_eq!(limited.rows.len(),1);
        assert!(preview_propagation(&folder,&initial,&rule,&cancel).is_err());
        cancel.store(true,std::sync::atomic::Ordering::Relaxed);
        assert!(preview_propagation(&folder,&added,&rule,&cancel).is_err());
        check_unchanged();
        assert!(added.same(&inspect(&folder).unwrap()));
        assert!(before_file_acl.same(&inspect(&before_file).unwrap()));
        assert!(before_sub_acl.same(&inspect(&before_sub).unwrap()));

        let mut change=Edit::begin(&folder,&added,index).unwrap();
        assert!(change.can_choose_scope());change.choose_scope(0x09);change.toggle(1);
        assert!(change.can_review());change.save().unwrap();drop(change);check_unchanged();
        let changed=inspect(&folder).unwrap();assert_eq!(changed.entries[index].flags,0x09);assert_eq!(changed.entries[index].mask,129);
        assert!(before_file_acl.same(&inspect(&before_file).unwrap()));assert!(before_sub_acl.same(&inspect(&before_sub).unwrap()));
        let later_file=folder.join("future-after.txt");let later_sub=folder.join("future-after-sub");
        std::fs::write(&later_file,b"future after").unwrap();std::fs::create_dir(&later_sub).unwrap();
        let later_file_acl=inspect(&later_file).unwrap();let later_sub_acl=inspect(&later_sub).unwrap();
        assert!(later_file_acl.entries.iter().any(|a|a.sid==sid&&a.flags==0x10&&a.mask==129));
        assert!(later_sub_acl.entries.iter().any(|a|a.sid==sid&&a.flags==0x19&&a.mask==129));
        let mut remove=Edit::begin(&folder,&changed,index).unwrap();assert!(remove.can_remove());remove.review_remove();
        assert!(remove.needs_scope_confirm());remove.save().unwrap();drop(remove);check_unchanged();
        let after=inspect(&folder).unwrap();assert!(same_acl(&after.acl,&initial.acl));
        assert_eq!(after.owner_sid,initial.owner_sid);assert_eq!(after.group_sid,initial.group_sid);
        assert_eq!(after.control&DACL_PROTECTED,initial.control&DACL_PROTECTED);
        assert!(before_file_acl.same(&inspect(&before_file).unwrap()));assert!(before_sub_acl.same(&inspect(&before_sub).unwrap()));
        assert!(later_file_acl.same(&inspect(&later_file).unwrap()));assert!(later_sub_acl.same(&inspect(&later_sub).unwrap()));
        let final_child=folder.join("future-final.txt");std::fs::write(&final_child,b"final").unwrap();
        let file_initial=inspect(&final_child).unwrap();
        assert!(!file_initial.entries.iter().any(|a|a.sid==sid));
        let mut file_edit=Edit::begin_add(&final_child,&file_initial,sid).unwrap();
        let standard=DELETE_RIGHT|READ_CONTROL|SYNCHRONIZE_RIGHT;
        for bit in [DELETE_RIGHT,READ_CONTROL,SYNCHRONIZE_RIGHT]{file_edit.toggle(bit);}
        assert!(!file_edit.can_toggle(DELETE_CHILD_RIGHT));assert!(file_edit.needs_confirmation());
        assert!(file_edit.can_review());file_edit.save().unwrap();drop(file_edit);
        let file_saved=inspect(&final_child).unwrap();
        assert!(same_acl(&file_saved.acl,&added_acl(file_initial.acl.as_ref().unwrap(),sid,standard,false)));
        let mut extra=Edit::begin_add(&folder,&after,sid).unwrap();extra.choose_scope(3);
        assert!(!extra.can_toggle(DELETE_CHILD_RIGHT));extra.choose_scope(2);
        for bit in [DELETE_RIGHT,DELETE_CHILD_RIGHT,READ_CONTROL,SYNCHRONIZE_RIGHT]{extra.toggle(bit);}
        assert!(!extra.scope_available(3));assert!(extra.needs_confirmation());extra.save().unwrap();drop(extra);check_unchanged();
        let extra_saved=inspect(&folder).unwrap();
        assert!(same_acl(&extra_saved.acl,&added_acl_scoped(after.acl.as_ref().unwrap(),sid,standard|DELETE_CHILD_RIGHT,true,2)));
        let extra_sub=folder.join("extra-sub");let extra_file=folder.join("extra-file.txt");
        std::fs::create_dir(&extra_sub).unwrap();std::fs::write(&extra_file,b"new").unwrap();
        assert!(inspect(&extra_sub).unwrap().entries.iter().any(|a|a.sid==sid&&a.flags==0x12&&a.mask==(standard|DELETE_CHILD_RIGHT)));
        assert!(!inspect(&extra_file).unwrap().entries.iter().any(|a|a.sid==sid));
        assert!(file_saved.same(&inspect(&final_child).unwrap()));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test] fn real_ntfs_disable_inheritance_preserves_rules_and_sibling(){
        use windows_sys::Win32::Security::{GetSecurityDescriptorDacl,Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW};
        let root=std::env::temp_dir().join(format!("wr-props-inherit-{}",std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let Ok((_,attr,locks))=super::super::versions::target(&root)else{
            std::fs::remove_dir_all(root).unwrap();eprintln!("Inheritance fixture requires ordinary fixed NTFS");return
        };
        drop(attr);drop(locks);
        // Give this empty disposable parent a standard inheritable DACL so
        // the child rule list is deterministic across Windows runner setups.
        let account=process_account().unwrap();
        let parent=open(&root,true).unwrap();
        let text=winrust_common::wide(&format!("D:P(A;OICI;FA;;;{})(A;OICI;FA;;;SY)",account.sid));
        unsafe{
            let mut sd=std::ptr::null_mut();
            assert_ne!(ConvertStringSecurityDescriptorToSecurityDescriptorW(text.as_ptr(),SDDL_REVISION_1,&mut sd,std::ptr::null_mut()),0);
            let _sd=Local(sd.cast());
            let(mut present,mut defaulted)=(0,0);let mut dacl=std::ptr::null_mut();
            assert_ne!(GetSecurityDescriptorDacl(sd,&mut present,&mut dacl,&mut defaulted),0);
            assert_ne!(present,0);
            assert_eq!(SetSecurityInfo(parent.as_raw_handle(),SE_FILE_OBJECT,DACL_SECURITY_INFORMATION|DACL_PROTECTION_INFO,
                std::ptr::null_mut(),std::ptr::null_mut(),dacl,std::ptr::null_mut()),0);
        }
        drop(parent);
        let file=root.join("target.txt");let sibling=root.join("sibling.txt");
        std::fs::write(&file,b"target data").unwrap();std::fs::write(&sibling,b"sibling data").unwrap();
        let parent_before=inspect(&root).unwrap();
        let before=inspect(&file).unwrap();let sibling_before=inspect(&sibling).unwrap();
        assert!(before.can_disable_inheritance(),"unexpected fixture SDDL: {}",before.sddl);
        assert!(before.entries.iter().any(|a|a.flags==0x10));
        assert!(!parent_before.can_disable_inheritance());
        // The same file identity may have multiple directory entries. Refuse
        // the inheritance mutation instead of affecting the other name.
        let alias=root.join("target-alias.txt");std::fs::hard_link(&file,&alias).unwrap();
        assert!(InheritanceEdit::begin(&file,&before).is_err());
        assert!(before.same(&inspect(&file).unwrap()));std::fs::remove_file(&alias).unwrap();
        let planned=protect_keep_rules(before.acl.as_ref().unwrap()).unwrap();
        // Cancel must not change a single byte of the descriptor.
        let cancelled=InheritanceEdit::begin(&file,&before).unwrap();assert!(cancelled.counts().1>0);drop(cancelled);
        assert!(before.same(&inspect(&file).unwrap()));
        let edit=InheritanceEdit::begin(&file,&before).unwrap();edit.save().unwrap();drop(edit);
        let after=inspect(&file).unwrap();
        assert_ne!(after.control&DACL_PROTECTED,0);
        assert!(same_acl(&after.acl,&Some(planned)));
        assert_eq!(after.owner_sid,before.owner_sid);assert_eq!(after.group_sid,before.group_sid);
        assert!(!after.can_disable_inheritance());assert!(InheritanceEdit::begin(&file,&before).is_err());
        assert!(after.can_enable_inheritance());
        let cancelled=EnableInheritanceEdit::begin(&file,&after).unwrap();
        assert!(cancelled.counts().1>0);drop(cancelled);
        assert!(after.same(&inspect(&file).unwrap()));
        let enable=EnableInheritanceEdit::begin(&file,&after).unwrap();
        let planned=enable.planned.clone();enable.save().unwrap();drop(enable);
        let enabled=inspect(&file).unwrap();
        assert_eq!(enabled.control&DACL_PROTECTED,0);
        assert!(same_acl(&enabled.acl,&Some(planned)));
        assert_eq!(enabled.owner_sid,after.owner_sid);assert_eq!(enabled.group_sid,after.group_sid);
        assert!(EnableInheritanceEdit::begin(&file,&after).is_err());
        assert!(parent_before.same(&inspect(&root).unwrap()));assert!(sibling_before.same(&inspect(&sibling).unwrap()));
        assert_eq!(std::fs::read(&file).unwrap(),b"target data");assert_eq!(std::fs::read(&sibling).unwrap(),b"sibling data");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test] fn owner_verification_rejects_changed_group_acl_or_identity() {
        let id=Identity{volume:1,index:2,created:3,attributes:0};
        let before=Snapshot{identity:id,control:0x1004,sddl:String::new(),
            owner_sid:Some("S-1-5-32-544".into()),group_sid:Some("S-1-5-32-545".into()),
            acl:Some(acl_bytes()),entries:Vec::new()};
        let wanted="S-1-5-21-1-2-3-4";
        let mut after=before.clone();after.owner_sid=Some(wanted.into());
        assert!(verified_owner_change(&before,&after,wanted));
        after.control^=1;assert!(verified_owner_change(&before,&after,wanted));
        after.control^=0x1000;assert!(!verified_owner_change(&before,&after,wanted));after.control^=0x1000;
        after.group_sid=Some("S-1-5-18".into());assert!(!verified_owner_change(&before,&after,wanted));after.group_sid=before.group_sid.clone();
        after.identity.index+=1;assert!(!verified_owner_change(&before,&after,wanted));after.identity=before.identity;
        after.acl.as_mut().unwrap()[12]^=2;assert!(!verified_owner_change(&before,&after,wanted));
    }

    #[test] fn disposable_ntfs_owner_review_and_change_when_token_allows() {
        let root=std::env::temp_dir().join(format!("wr-props-owner-{}",std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let path=root.join("owner.txt");
        std::fs::write(&path,b"owner fixture").unwrap();
        let current=process_account().unwrap();
        let initial=inspect(&path).unwrap();
        let attr=open(&path,false).unwrap();
        if !fixed_ntfs_file(&attr,initial.identity){
            drop(attr);std::fs::remove_dir_all(root).unwrap();
            eprintln!("Owner integration fixture requires fixed local NTFS");return
        }
        drop(attr);
        let old=initial.owner_sid.clone().unwrap();
        let same=Account{name:"Existing owner".into(),kind:"Test",sid:old.clone()};
        assert!(OwnerEdit::begin(&path,&initial,same).is_err());
        // Some runners create files owned by Administrators; others already
        // own them as the current token user. For the latter, try a different
        // eligible owner only on our scratch file, without enabling privileges.
        let mut before=initial.clone();
        if old==current.sid{
            let Ok(handle)=open_owner(&path,false)else{
                std::fs::remove_dir_all(root).unwrap();
                eprintln!("Runner does not grant WRITE_OWNER; mutation not exercised");return
            };
            let result=owner_set(&handle,"S-1-5-32-544");
            drop(handle);
            if result.is_err(){
                assert!(initial.same(&inspect(&path).unwrap()));
                std::fs::remove_dir_all(root).unwrap();
                eprintln!("Runner cannot assign Administrators as owner; mutation not exercised");return
            }
            before=inspect(&path).unwrap();
            assert!(verified_owner_change(&initial,&before,"S-1-5-32-544"));
        }
        assert_ne!(before.owner_sid.as_deref(),Some(current.sid.as_str()));
        let edit=OwnerEdit::begin(&path,&before,current.clone()).unwrap();
        edit.save().unwrap();drop(edit);
        let after=inspect(&path).unwrap();
        assert!(verified_owner_change(&before,&after,&current.sid));
        assert!(OwnerEdit::begin(&path,&before,current.clone()).is_err());
        assert_eq!(std::fs::read(&path).unwrap(),b"owner fixture");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test] fn folder_owner_review_and_nonrecursive_change_when_allowed() {
        let root=std::env::temp_dir().join(format!("wr-props-folder-owner-{}",std::process::id()));
        let folder=root.join("folder");let nested=folder.join("nested");let child=nested.join("file.txt");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(&child,b"child content must not change").unwrap();
        let current=process_account().unwrap();
        let initial=inspect(&folder).unwrap();
        let child_before=inspect(&child).unwrap();let nested_before=inspect(&nested).unwrap();
        let Ok((_,root_handle,locks))=super::super::versions::target(&folder)else{
            std::fs::remove_dir_all(root).unwrap();
            eprintln!("Folder owner fixture requires ordinary local fixed NTFS");return
        };
        drop(root_handle);drop(locks);
        assert!(initial.can_change_owner());
        let old=initial.owner_sid.clone().unwrap();
        let same=Account{name:"Existing owner".into(),kind:"Test",sid:old.clone()};
        assert!(OwnerEdit::begin(&folder,&initial,same).is_err());
        let mut before=initial.clone();
        if old==current.sid {
            let Ok(handle)=open_owner(&folder,true)else{
                std::fs::remove_dir_all(root).unwrap();eprintln!("Runner denies WRITE_OWNER for folder fixture");return
            };
            let result=owner_set(&handle,"S-1-5-32-544");drop(handle);
            if result.is_err(){
                assert!(initial.same(&inspect(&folder).unwrap()));
                assert!(child_before.same(&inspect(&child).unwrap()));
                assert!(nested_before.same(&inspect(&nested).unwrap()));
                std::fs::remove_dir_all(root).unwrap();
                eprintln!("Runner cannot assign alternate folder owner; mutation not exercised");return
            }
            before=inspect(&folder).unwrap();
            assert!(verified_owner_change(&initial,&before,"S-1-5-32-544"));
        }
        assert!(child_before.same(&inspect(&child).unwrap()));
        assert!(nested_before.same(&inspect(&nested).unwrap()));
        // A cancelled review opens and closes handles only.
        let cancelled=OwnerEdit::begin(&folder,&before,current.clone()).unwrap();
        assert!(cancelled.folder());drop(cancelled);
        assert!(before.same(&inspect(&folder).unwrap()));
        let edit=OwnerEdit::begin(&folder,&before,current.clone()).unwrap();
        edit.save().unwrap();drop(edit);
        let after=inspect(&folder).unwrap();
        assert!(verified_owner_change(&before,&after,&current.sid));
        assert!(child_before.same(&inspect(&child).unwrap()));
        assert!(nested_before.same(&inspect(&nested).unwrap()));
        assert_eq!(std::fs::read(&child).unwrap(),b"child content must not change");
        assert!(OwnerEdit::begin(&folder,&before,current).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test] fn owner_review_refuses_reparse_ancestor() {
        let root=std::env::temp_dir().join(format!("wr-props-owner-link-{}",std::process::id()));
        let actual=root.join("real");let link=root.join("link");let nested=actual.join("nested");
        std::fs::create_dir_all(&nested).unwrap();
        if std::os::windows::fs::symlink_dir(&actual,&link).is_err(){
            std::fs::remove_dir_all(root).unwrap();eprintln!("Runner cannot create directory link; reparse fixture skipped");return
        }
        let path=link.join("nested");
        let snapshot=inspect(&path).unwrap();
        let mut account=process_account().unwrap();
        if snapshot.owner_sid.as_deref()==Some(account.sid.as_str()){account.sid="S-1-5-32-544".into();}
        let problem=OwnerEdit::begin(&path,&snapshot,account).err().expect("must refuse redirected parent");
        assert!(problem.contains("Reparse")||problem.contains("parent"),"{problem}");
        assert!(snapshot.same(&inspect(&nested).unwrap()));
        std::fs::remove_dir(&link).unwrap();std::fs::remove_dir_all(root).unwrap();
    }

    #[test] fn real_ntfs_edit_verifies_one_mask_and_refuses_stale_review() {
        use windows_sys::Win32::Security::{GetSecurityDescriptorDacl, Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW};
        let root = std::env::temp_dir().join(format!("wr-props-acl-{}",std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("sample.txt");
        std::fs::write(&path,b"test only").unwrap();
        let f = open(&path,true).unwrap();
        let initial = snapshot(&f).unwrap();
        if !fixed_ntfs_file(&f,initial.identity) {
            drop(f);std::fs::remove_dir_all(&root).unwrap();
            eprintln!("ACL integration fixture requires a fixed NTFS volume");return;
        }
        // Only the disposable file: owner retains full access; a synthetic SID gets a basic Allow entry.
        let owner = initial.sddl.strip_prefix("O:").and_then(|v|v.split_once("G:").map(|s|s.0)).unwrap();
        let sid = "S-1-5-21-314159-271828-161803-4242";
        let text = winrust_common::wide(&format!("D:P(A;;FA;;;{owner})(A;;0x120089;;;{sid})"));
        unsafe {
            let mut sd = std::ptr::null_mut();
            assert_ne!(ConvertStringSecurityDescriptorToSecurityDescriptorW(text.as_ptr(),SDDL_REVISION_1,&mut sd,std::ptr::null_mut()),0);
            let _sd=Local(sd.cast());
            let (mut present,mut defaulted)=(0,0);
            let mut dacl=std::ptr::null_mut();
            assert_ne!(GetSecurityDescriptorDacl(sd,&mut present,&mut dacl,&mut defaulted),0);
            assert_ne!(present,0);
            assert_eq!(SetSecurityInfo(f.as_raw_handle(),SE_FILE_OBJECT,DACL_SECURITY_INFORMATION|0x8000_0000,
                std::ptr::null_mut(),std::ptr::null_mut(),dacl,std::ptr::null_mut()),0);
        }
        drop(f);
        let before=inspect(&path).unwrap();
        let i=before.entries.iter().position(|a|a.sid==sid).unwrap();
        let mut editor=Edit::begin(&path,&before,i).unwrap();
        editor.toggle(2);
        editor.save().unwrap();
        drop(editor);
        let after=inspect(&path).unwrap();
        let mut expected=before.entries.clone();expected[i].mask|=2;
        assert_eq!(after.entries,expected);
        assert_eq!(after.owner_group(),before.owner_group());
        assert!(Edit::begin(&path,&before,i).is_err());
        let another="S-1-5-21-314159-271828-161803-4243";
        assert!(Edit::begin_add(&path,&after,sid).is_err());
        let mut add=Edit::begin_add(&path,&after,another).unwrap();
        add.toggle(1);add.toggle(128);
        add.save().unwrap();drop(add);
        let added=inspect(&path).unwrap();
        let idx=added.entries.iter().position(|a|a.sid==another).unwrap();
        assert_eq!(added.entries[idx].mask,129);
        assert_eq!(added.owner_group(),after.owner_group());
        assert!(Edit::begin_add(&path,&after,another).is_err());
        let mut remove=Edit::begin(&path,&added,idx).unwrap();
        assert!(remove.can_remove());remove.review_remove();assert!(remove.removing());
        remove.save().unwrap();drop(remove);
        let final_acl=inspect(&path).unwrap();
        assert!(same_acl(&final_acl.acl,&after.acl));
        assert_eq!(final_acl.owner_group(),after.owner_group());
        assert_eq!(std::fs::read(&path).unwrap(),b"test only");
        std::fs::remove_dir_all(root).unwrap();
    }
}
