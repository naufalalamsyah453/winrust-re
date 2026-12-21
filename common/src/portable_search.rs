//! Direct, read-only search on local non-NTFS volumes. Runs in the caller's
//! account, never as a new SYSTEM task. No persistent paths on removable media.
use std::{collections::VecDeque, fs, os::windows::fs::MetadataExt, path::Path, time::{Duration,Instant}};
use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW,GetVolumeInformationW,FILE_ATTRIBUTE_REPARSE_POINT};

fn eligible(kind:u32,fs:&str) -> bool {
    matches!(kind,2|3) && !fs.is_empty() && !fs.eq_ignore_ascii_case("NTFS")
}

fn volume(letter:char) -> Option<u32> {
    if !letter.is_ascii_alphabetic() { return None; }
    let root = crate::wide(&format!(r"{letter}:\"));
    let mut name = [0u16;64];
    let mut serial = 0;
    // Query only fixed and removable drives. Do not probe network shares or optical drives.
    unsafe {
        let kind = GetDriveTypeW(root.as_ptr());
        if !matches!(kind,2|3) { return None; }
        let nil: *mut u16 = std::ptr::null_mut();
        if GetVolumeInformationW(root.as_ptr(),nil,0,&mut serial,nil.cast(),nil.cast(),name.as_mut_ptr(),64)==0 { return None; }
        eligible(kind,&crate::from_wide(&name)).then_some(serial)
    }
}

#[derive(Default)]
pub struct Matches {
    pub paths: Vec<String>,
    pub partial: bool,
}

fn walk(root:&Path,q:&str,deadline:Instant,limit:usize,stop:impl Fn()->bool) -> Matches {
    let mut hits = Matches::default();
    let terms:Vec<_> = q.split_whitespace().map(str::to_lowercase).collect();
    if terms.is_empty() || limit==0 { return hits; }
    let mut queue = VecDeque::from([root.to_owned()]);
    let mut seen = 0usize;
    'scan: while let Some(dir) = queue.pop_front() {
        if Instant::now()>=deadline || stop() { hits.partial=true; break; }
        let Ok(meta)=fs::symlink_metadata(&dir) else { hits.partial=true; continue };
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 { continue; }
        let Ok(entries)=fs::read_dir(&dir) else { hits.partial=true; continue };
        for entry in entries {
            seen+=1;
            if seen>500_000 || Instant::now()>=deadline || (seen%128==0 && stop()) {
                hits.partial=true; break 'scan;
            }
            let Ok(entry)=entry else { hits.partial=true; continue };
            let Ok(meta)=entry.metadata() else { hits.partial=true; continue };
            if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 { continue; }
            let path=entry.path();
            if meta.is_dir() {
                if queue.len()<16384 { queue.push_back(path.clone()); } else { hits.partial=true; }
            }
            let name=entry.file_name().to_string_lossy().to_lowercase();
            if terms.iter().all(|t| name.contains(t)) {
                if let Some(s)=path.to_str().filter(|s| !s.contains(['\r','\n'])) {
                    hits.paths.push(s.to_owned());
                } else { hits.partial=true; }
                if hits.paths.len()>=limit { hits.partial=true; break 'scan; }
            }
        }
    }
    crate::search::sort_paths(&mut hits.paths,q);
    hits
}

pub fn search(letter:char,q:&str,budget:Duration,stop:impl Fn()->bool) -> Option<Matches> {
    if q.trim().is_empty() || stop() { return None; }
    let serial=volume(letter)?;
    let root=format!(r"{letter}:\");
    let hits=walk(Path::new(&root),q,Instant::now()+budget,512,stop);
    if volume(letter)!=Some(serial) { return Some(Matches { partial:true,..Default::default() }); }
    Some(hits)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_local_non_ntfs() {
        for fs in ["FAT","exFAT","FAT32","ReFS"] { assert!(eligible(2,fs)&&eligible(3,fs)); }
        assert!(!eligible(4,"exFAT")&&!eligible(3,"ntfs")&&!eligible(2,""));
    }
    #[test]
    fn terms_unicode_cancellation_and_bounds() {
        let path=std::env::temp_dir().join(format!("refork-walk-{}",std::process::id()));
        fs::create_dir(&path).unwrap();
        let nested=path.join("nested");
        fs::create_dir(&nested).unwrap();
        let file=nested.join("RÉSUMÉ FINAL.txt");
        fs::write(&file,[]).unwrap();
        let end=Instant::now()+Duration::from_secs(5);
        let hit=walk(&path,"final résumé",end,4,||false);
        assert_eq!(hit.paths,vec![file.display().to_string()]);
        assert!(!hit.partial);
        assert!(walk(&path,"final",end,1,||false).partial);
        assert!(walk(&path,"final",end,4,||true).partial);
        fs::remove_file(file).unwrap();
        fs::remove_dir(nested).unwrap();
        fs::remove_dir(path).unwrap();
    }
}
