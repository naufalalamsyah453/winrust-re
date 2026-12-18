//! Bounded native discretionary ACL inspection and single-entry editing.
//! Never takes ownership, changes inheritance policy, or edits a directory ACL.
use super::{Rows, row, principal, wide_os};
use std::{fs::{File, OpenOptions}, os::windows::{fs::OpenOptionsExt, io::AsRawHandle}, path::Path};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::{ACL, DACL_SECURITY_INFORMATION, GROUP_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION,
        GetSecurityDescriptorControl, IsValidAcl,
        Authorization::{ConvertSecurityDescriptorToStringSecurityDescriptorW, GetSecurityInfo, SetSecurityInfo, SDDL_REVISION_1, SE_FILE_OBJECT}},
    Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDriveTypeW,
        GetFileInformationByHandle, GetFinalPathNameByHandleW, GetVolumeInformationByHandleW},
};

const READ_CONTROL: u32 = 0x0002_0000;
const WRITE_DAC: u32 = 0x0004_0000;
const INFO: u32 = OWNER_SECURITY_INFORMATION | GROUP_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;

// Specific file rights only. Preserve standard rights, generic rights, and all other bits.
pub(super) const RIGHTS: [(u32, &str); 8] = [
    (1, "Read data"), (2, "Write data"), (4, "Append data"), (8, "Read extended attrs"),
    (16, "Write extended attrs"), (32, "Execute"), (128, "Read attributes"), (256, "Write attributes"),
];
const EDIT_MASK: u32 = 0x1bf;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Identity { volume: u32, index: u64, created: u64, attributes: u32 }
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Ace { offset: usize, kind: u8, flags: u8, pub(super) mask: u32, pub(super) sid: String }
impl Ace {
    pub(super) fn editable(&self) -> bool {
        // Standard explicit allow only; no inheritance, conditional, generic, or object-specific ACEs.
        self.kind == 0 && self.flags == 0 && self.mask & 0xf000_0000 == 0 && !self.sid.is_empty()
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
    fn description(&self) -> String {
        let ty = match self.kind { 0 => "Allow".into(), 1 => "Deny".into(), n => format!("Type {n}") };
        let origin = if self.flags & 0x10 != 0 { "inherited" } else { "explicit" };
        format!("{ty} · {origin} · 0x{:08X} · flags 0x{:02X} · {}", self.mask, self.flags, self.sid)
    }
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
fn changed_acl(bytes: &[u8], index: usize, wanted: u32) -> Option<Vec<u8>> {
    let list = entries(bytes)?;
    let ace = list.get(index)?;
    if !ace.editable() || wanted == 0 || (wanted ^ ace.mask) & !EDIT_MASK != 0 { return None; }
    let mut copy = bytes.to_vec();
    copy[ace.offset+4..ace.offset+8].copy_from_slice(&wanted.to_le_bytes());
    Some(copy)
}

#[derive(Clone, Debug)]
pub(super) struct Snapshot {
    identity: Identity,
    control: u16,
    sddl: String,
    acl: Option<Vec<u8>>,
    pub(super) entries: Vec<Ace>,
}
impl Snapshot {
    fn same(&self, other: &Self) -> bool {
        self.identity == other.identity && self.control == other.control && self.sddl == other.sddl && same_acl(&self.acl,&other.acl)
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
            else { format!("{} entries · inheritance {}", self.entries.len(), if self.control & 0x1000 != 0 { "protected" } else { "not protected" }) };
        let mut rows = vec![row("Owner", owner), row("Primary group", group), row("DACL", status)];
        rows.extend(self.entries.iter().map(|a| row(&a.label(), a.description())));
        rows.push(row("Raw SDDL", self.sddl.clone()));
        rows
    }
    pub(super) fn editable_row(&self, row_index: usize) -> Option<usize> {
        let index = row_index.checked_sub(3)?;
        self.entries.get(index)?.editable().then_some(index)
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
fn snapshot(file: &File) -> Result<Snapshot, String> {
    let identity = identity(file)?;
    let mut sd = std::ptr::null_mut();
    let mut dacl: *mut ACL = std::ptr::null_mut();
    unsafe {
        let code = GetSecurityInfo(file.as_raw_handle(), SE_FILE_OBJECT, INFO,
            std::ptr::null_mut(), std::ptr::null_mut(), &mut dacl, std::ptr::null_mut(), &mut sd);
        let _sd = Local(sd.cast());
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
        Ok(Snapshot { identity, control, sddl, acl, entries })
    }
}
pub(super) fn inspect(path: &Path) -> Result<Snapshot, String> { snapshot(&open(path, false)?) }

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

pub(super) struct Edit { file: File, expected: Snapshot, index: usize, pub(super) wanted: u32 }
impl Edit {
    pub(super) fn begin(path: &Path, expected: &Snapshot, index: usize) -> Result<Self, String> {
        let ace = expected.entries.get(index).filter(|a| a.editable()).ok_or("This entry is not editable.")?;
        let file = open(path, true)?;
        let current = snapshot(&file)?;
        if !expected.same(&current) { return Err("Identity or permissions changed. Refresh Properties.".into()); }
        if !fixed_ntfs_file(&file, current.identity) { return Err("Only ordinary files on local fixed NTFS volumes are editable.".into()); }
        Ok(Self { file, expected: current, index, wanted: ace.mask })
    }
    pub(super) fn ace(&self) -> &Ace { &self.expected.entries[self.index] }
    pub(super) fn toggle(&mut self, bit: u32) { if RIGHTS.iter().any(|(b,_)| *b == bit) { self.wanted ^= bit; } }
    pub(super) fn save(&self) -> Result<(), String> {
        if self.wanted == self.ace().mask { return Ok(()); }
        let now = snapshot(&self.file)?;
        if !self.expected.same(&now) { return Err("Permissions changed during review. Cancel and refresh.".into()); }
        let original = now.acl.as_ref().ok_or("No DACL to edit.")?;
        let changed = changed_acl(original, self.index, self.wanted).ok_or("Invalid selection: keep at least one permission bit and preserve other rights.")?;
        // Windows ACLs require DWORD alignment. Copy the full ACL, altering only the selected mask.
        let mut aligned = vec![0u32; changed.len().div_ceil(4)];
        let dacl = aligned.as_mut_ptr().cast::<ACL>();
        unsafe {
            std::ptr::copy_nonoverlapping(changed.as_ptr(), dacl.cast::<u8>(), changed.len());
            if IsValidAcl(dacl) == 0 { return Err("Edited ACL was rejected by validation.".into()); }
            let code = SetSecurityInfo(self.file.as_raw_handle(), SE_FILE_OBJECT, DACL_SECURITY_INFORMATION,
                std::ptr::null_mut(), std::ptr::null_mut(), dacl, std::ptr::null_mut());
            if code != 0 { return Err(format!("Cannot save permissions (Windows error {code}).")); }
        }
        // No compare-and-swap API: recheck what the OS saved. Do not attempt blind rollback.
        let after = snapshot(&self.file).map_err(|e| format!("Write returned success, but verification failed: {e}. Refresh before any further edit."))?;
        let wanted_entries = entries(&changed).ok_or("Saved ACL verification unavailable.")?;
        if after.identity != now.identity || after.entries != wanted_entries
            || after.owner_group() != now.owner_group() || (after.control ^ now.control) & 0x1000 != 0 {
            return Err("Windows saved the ACL, but verification found a different result. Refresh and review; no automatic rollback.".into());
        }
        // Compare all used ACE bytes, including unknown entries (padding may be normalized by the OS).
        let actual = after.acl.as_ref().ok_or("Saved DACL is unavailable. Refresh before further edits.")?;
        let n = used_end(&changed).ok_or("Cannot verify saved DACL.")?;
        if used_end(actual) != Some(n) || actual.get(8..n) != changed.get(8..n) {
            return Err("Windows saved the ACL, but other entries differ. Refresh and review.".into());
        }
        Ok(())
    }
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
        assert_eq!(std::fs::read(&path).unwrap(),b"test only");
        std::fs::remove_dir_all(root).unwrap();
    }
}
