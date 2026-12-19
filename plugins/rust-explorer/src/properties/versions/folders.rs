//! Bounded VSS directory copy-out; never restore over an existing directory.
use super::*;
use std::{collections::HashSet, fs};
use windows_sys::Win32::{
    Foundation::INVALID_HANDLE_VALUE,
    Storage::FileSystem::{FindClose, FindFirstStreamW, FindStreamInfoStandard, WIN32_FIND_STREAM_DATA},
};

const MAX_ENTRIES: usize = 1024;
const MAX_DEPTH: usize = 16;
const MAX_RELATIVE: usize = 1024;

#[derive(Debug, PartialEq, Eq)]
struct Entry { rel: PathBuf, st: Stamp }

fn ordinary(st: &Stamp) -> Result<(), String> {
    if st.attrs & UNSUPPORTED_FILE != 0 {
        return Err("Encrypted, offline or recalled item in the folder.".into());
    }
    Ok(())
}

fn child_nt(root: &str, rel: &Path) -> Result<String, String> {
    let suffix = rel.to_str().ok_or("Unsupported child name.")?;
    if suffix.is_empty() { return Ok(root.to_owned()); }
    Ok(format!("{}\\{}", root.trim_end_matches('\\'), suffix))
}

fn exact(file: &File, expected: &str) -> Result<(), String> {
    if !final_path(file, 2)?.eq_ignore_ascii_case(expected) {
        return Err("Folder member resolved outside the reviewed path.".into());
    }
    Ok(())
}

// Ordinary directories have no $DATA stream. A named directory stream, or
// failure to enumerate streams, must not silently become an incomplete copy.
fn no_directory_streams(path: &Path) -> bool {
    let wide = crate::longpath::wide(path);
    let mut data: WIN32_FIND_STREAM_DATA = unsafe { std::mem::zeroed() };
    let handle = unsafe { FindFirstStreamW(wide.as_ptr(), FindStreamInfoStandard, (&mut data as *mut WIN32_FIND_STREAM_DATA).cast(), 0) };
    if handle == INVALID_HANDLE_VALUE {
        return io::Error::last_os_error().raw_os_error() == Some(38); // ERROR_HANDLE_EOF
    }
    unsafe { FindClose(handle); }
    false
}

fn open_member(path: &Path, expected: &str) -> Result<(File, Stamp), String> {
    let attr = open_attr(path).map_err(|e| format!("Cannot open folder member: {e}"))?;
    let st = stamp(&attr)?;
    exact(&attr, expected)?;
    ordinary(&st)?;
    if st.dir() {
        if !no_directory_streams(path) { return Err("Directory data streams or unavailable stream information.".into()); }
        return Ok((attr, st));
    }
    // File data handle disallows writers and deletion while inspected.
    let file = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(path).map_err(|e| format!("Cannot read folder member: {e}"))?;
    exact(&file, expected)?;
    if stamp(&file)? != st || !only_primary_stream(&file, st.bytes) {
        return Err("Changed file or unsupported data streams in folder.".into());
    }
    Ok((file, st))
}

fn scan(root: &Path, root_file: &File, nt: &str) -> Result<Vec<Entry>, String> {
    exact(root_file, nt)?;
    let st = stamp(root_file)?;
    ordinary(&st)?;
    if !st.dir() || !no_directory_streams(root) {
        return Err("Not an ordinary directory with verifiable streams.".into());
    }
    let mut entries = Vec::new();
    let mut bytes = 0u64;
    fn walk(root: &Path, nt: &str, rel: &Path, depth: usize, entries: &mut Vec<Entry>, bytes: &mut u64, start: Instant) -> Result<(), String> {
        if depth > MAX_DEPTH || start.elapsed() > Duration::from_secs(30) {
            return Err("Folder depth or inspection time limit exceeded.".into());
        }
        let mut names = HashSet::new();
        for child in fs::read_dir(root.join(rel)).map_err(|e| format!("Cannot enumerate folder: {e}"))? {
            if entries.len() >= MAX_ENTRIES || start.elapsed() > Duration::from_secs(30) {
                return Err("Folder entry or inspection time limit exceeded.".into());
            }
            let child = child.map_err(|e| format!("Cannot enumerate folder member: {e}"))?;
            let name = child.file_name();
            let name = name.to_str().filter(|n| valid_component(n)).ok_or("Unsupported folder member name.")?;
            if !names.insert(name.to_uppercase()) { return Err("Ambiguous case-variant folder names.".into()); }
            let child_rel = rel.join(name);
            if child_rel.to_str().ok_or("Unsupported folder member path.")?.encode_utf16().count() > MAX_RELATIVE {
                return Err("Folder member path limit exceeded.".into());
            }
            let (file, st) = open_member(&root.join(&child_rel), &child_nt(nt, &child_rel)?)?;
            let is_dir = st.dir();
            if !is_dir {
                *bytes = bytes.checked_add(st.bytes).ok_or("Folder byte count overflow.")?;
                if *bytes > MAX_EXPORT { return Err("Folder exceeds the 2 GiB copy limit.".into()); }
            }
            entries.push(Entry { rel: child_rel.clone(), st });
            if is_dir { walk(root, nt, &child_rel, depth + 1, entries, bytes, start)?; }
            drop(file); // keep each ancestor open through recursive enumeration
        }
        Ok(())
    }
    walk(root, nt, Path::new(""), 0, &mut entries, &mut bytes, Instant::now())?;
    if stamp(root_file)? != st { return Err("Folder changed during inspection.".into()); }
    entries.sort_by(|a,b| a.rel.cmp(&b.rel));
    Ok(entries)
}

fn stage_directory(parent: &Path) -> Result<(PathBuf, File), String> {
    let guid = unsafe { windows::Win32::System::Com::CoCreateGuid() }.map_err(|e| format!("Cannot reserve unique folder: {e}"))?;
    let path = parent.join(format!(".winrust-previous-folder-{guid:?}.partial"));
    fs::create_dir(&path).map_err(|e| format!("Cannot create staging folder: {e}"))?;
    let handle = OpenOptions::new().access_mode(DELETE | FILE_READ_ATTRIBUTES).share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).open(&path)
        .map_err(|e| format!("Cannot open staging folder {}: {e}", path.display()))?;
    if !stamp(&handle)?.dir() { return Err("Staging object is not an ordinary directory.".into()); }
    Ok((path, handle))
}

fn same_layout(src: &[Entry], output: &[Entry]) -> bool {
    src.len() == output.len() && src.iter().zip(output).all(|(a,b)|
        a.rel == b.rel && a.st.dir() == b.st.dir() && (a.st.dir() || a.st.bytes == b.st.bytes))
}

fn copy_tree(source: &Path, root_file: &File, original: &Stamp, nt: &str, dest: &Path, provider_check: impl FnOnce() -> Result<(), String>) -> Result<String, String> {
    if stamp(root_file)? != *original {
        return Err("Snapshot folder changed; refresh Previous Versions.".into());
    }
    let manifest = scan(source, root_file, nt)?;
    let parent = dest.parent().ok_or("Missing output folder.")?;
    let parent_handle = open_attr(parent).map_err(|e| format!("Cannot open output parent: {e}"))?;
    let parent_nt = final_path(&parent_handle, 2)?;
    if !stamp(&parent_handle)?.dir() { return Err("Output parent is not an ordinary directory.".into()); }
    if fs::symlink_metadata(dest).is_ok() { return Err("Output name already exists; choose another name.".into()); }
    let (partial, output_root) = stage_directory(parent)?;
    let result = (|| -> Result<Vec<Entry>, String> {
        let stage_name = partial.file_name().ok_or("Invalid staging name.")?;
        let stage_nt = child_nt(&parent_nt, Path::new(stage_name))?;
        exact(&output_root, &stage_nt)?;
        let mut directory_locks = Vec::new();
        for entry in &manifest {
            let from = source.join(&entry.rel);
            let to = partial.join(&entry.rel);
            let (mut reader, st) = open_member(&from, &child_nt(nt, &entry.rel)?)?;
            if st != entry.st { return Err("Source member changed.".into()); }
            let expected = child_nt(&stage_nt, &entry.rel)?;
            if st.dir() {
                fs::create_dir(&to).map_err(|e| format!("Cannot create child folder: {e}"))?;
                let lock = OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES).share_mode(FILE_SHARE_READ)
                    .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).open(&to).map_err(|e| e.to_string())?;
                exact(&lock, &expected)?;
                let out_st = stamp(&lock)?;
                if !out_st.dir() { return Err("Unexpected output member type.".into()); }
                directory_locks.push(lock);
            } else {
                let mut writer = OpenOptions::new().read(true).write(true).create_new(true).share_mode(FILE_SHARE_READ)
                    .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT).open(&to).map_err(|e| format!("Cannot create child file: {e}"))?;
                exact(&writer, &expected)?;
                if io::copy(&mut (&mut reader).take(st.bytes + 1), &mut writer).map_err(|e| e.to_string())? != st.bytes {
                    return Err("Source member did not match reviewed size.".into());
                }
                writer.sync_all().map_err(|e| e.to_string())?;
                compare(&mut reader, &mut writer, st.bytes).map_err(|e| format!("Byte verification failed: {e}"))?;
                if stamp(&reader)? != st || !only_primary_stream(&reader, st.bytes) || !only_primary_stream(&writer, st.bytes) {
                    return Err("Source or destination data streams changed.".into());
                }
            }
        }
        // Re-enumerate both trees, including empty directories; reject extra,
        // missing, renamed, unsupported or changed entries.
        let output = scan(&partial, &output_root, &stage_nt)?;
        if !same_layout(&manifest, &output) || scan(source, root_file, nt)? != manifest || stamp(root_file)? != *original {
            return Err("Folder contents changed or staged layout could not be verified.".into());
        }
        provider_check()?;
        let mut verified_files = Vec::new();
        for (a,b) in manifest.iter().zip(&output) {
            if a.st.dir() { continue; }
            let (mut left, ls) = open_member(&source.join(&a.rel), &child_nt(nt, &a.rel)?)?;
            let (mut right, rs) = open_member(&partial.join(&b.rel), &child_nt(&stage_nt, &b.rel)?)?;
            if ls != a.st || rs != b.st { return Err("Member changed before publication.".into()); }
            compare(&mut left, &mut right, a.st.bytes).map_err(|e| format!("Final byte verification failed: {e}"))?;
            verified_files.push(right);
        }
        // Directory children cannot be renamed with non-delete-sharing handles.
        // Check the stage again, then relinquish child locks immediately before
        // the single no-replace root rename. Never delete an uncertain staging tree.
        if scan(&partial, &output_root, &stage_nt)? != output { return Err("Staging tree changed.".into()); }
        drop(verified_files);
        drop(directory_locks);
        publish(&output_root, dest).map_err(|e| format!("Cannot publish folder without replacing an existing item: {e}"))?;
        Ok(output)
    })();
    let output = result.map_err(|e| format!("Folder copy not published: {e}. Partial folder retained at {}. Original not overwritten.", partial.display()))?;
    let published = stamp(&output_root).map_err(|e| format!("Folder published; verification uncertain: {e}. Review {}", dest.display()))?;
    drop(output_root);
    let verify = (|| -> Result<(), String> {
        let handle = open_attr(dest).map_err(|e| e.to_string())?;
        if !stamp(&handle)?.same_object(&published) { return Err("Output folder identity mismatch.".into()); }
        let expected = child_nt(&parent_nt, Path::new(dest.file_name().ok_or("Invalid output name.")?))?;
        if scan(dest, &handle, &expected)? != output { return Err("Output tree changed.".into()); }
        Ok(())
    })();
    verify.map_err(|e| format!("Folder published; verification uncertain: {e}. Review {}", dest.display()))?;
    Ok(format!("Verified folder copy saved: {} ({} entries)", dest.display(), manifest.len()))
}

pub(super) fn export(target: &Target, shadow: &Shadow, root: &File, st: &Stamp, dest: &Path) -> Result<String, String> {
    let mut path = PathBuf::from(format!("{}\\", shadow.device));
    for part in &target.parts { path.push(part); }
    let nt = format!("{}\\{}", shadow.device.strip_prefix(r"\\?\GLOBALROOT").ok_or("Invalid snapshot device.")?, target.parts.join("\\"));
    copy_tree(&path, root, st, &nt, dest, || {
        let check = query(&target.volume)?;
        if !check.shadows.iter().any(|s| matching_shadow(s, shadow)) { return Err("Snapshot disappeared or changed before publication.".into()); }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_folder_copy_preserves_layout_bytes_and_existing_items() {
        let dir = std::env::temp_dir().join(format!("wr-prev-tree-{}", std::process::id()));
        let src = dir.join("source");
        fs::create_dir_all(src.join("nested").join("empty")).unwrap();
        fs::write(src.join("nested").join("file.txt"), b"snapshot test bytes").unwrap();
        let root = open_attr(&src).unwrap();
        let st = stamp(&root).unwrap();
        let nt = final_path(&root, 2).unwrap();
        let dst = dir.join("copy");
        copy_tree(&src, &root, &st, &nt, &dst, || Ok(())).unwrap();
        assert_eq!(fs::read(dst.join("nested").join("file.txt")).unwrap(), b"snapshot test bytes");
        assert!(dst.join("nested").join("empty").is_dir());
        assert!(copy_tree(&src, &root, &st, &nt, &dst, || Ok(())).is_err());
        let conflict = dir.join("late");
        assert!(copy_tree(&src, &root, &st, &nt, &conflict, || {
            fs::write(&conflict, b"existing late conflict").map_err(|e| e.to_string())
        }).is_err());
        assert_eq!(fs::read(&conflict).unwrap(), b"existing late conflict");
        assert_eq!(fs::read(src.join("nested").join("file.txt")).unwrap(), b"snapshot test bytes");
        drop(root);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn folder_with_named_data_stream_is_not_exported() {
        let dir = std::env::temp_dir().join(format!("wr-prev-tree-ads-{}", std::process::id()));
        let src = dir.join("source");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("file.txt"), b"main").unwrap();
        fs::write(src.join("file.txt:extra"), b"named").unwrap();
        let root = open_attr(&src).unwrap();
        let dst = dir.join("copy");
        assert!(copy_tree(&src, &root, &stamp(&root).unwrap(), &final_path(&root, 2).unwrap(), &dst, || Ok(())).is_err());
        assert!(!dst.exists());
        drop(root);
        fs::remove_dir_all(dir).unwrap();
    }
}
