//! What is done with files, by the file manager and the desktop: open (in our photo viewer or video player, or the file's app), run as
//! administrator, properties, a new folder or file, paste, and things inside a .zip taken out as real files first.

use super::*;

pub(crate) const WM_JOB: u32 = WM_APP + 5; // jobs.rs worker finished: wp = Box<jobs::JobDone>

/// Our own tools installed by the launcher (photoview, videoview, winrust-disk; the terminal is `winrust_common::terminal`): the exe in Program Files, None when not installed.
pub(crate) fn tool(name: &str) -> Option<PathBuf> {
    let pf = PathBuf::from(env::var_os("ProgramFiles")?);
    // the disk map: a copy installed under its old name (wiztree) stays in use until the next update moves it
    if name == winrust_common::disk::NAME {
        return winrust_common::disk::exe_in(&pf);
    }
    let p = pf.join(name).join(format!("{name}.exe"));
    p.is_file().then_some(p)
}

/// `\\server\share` of a path that starts with one (no `\\?\` or `\\.\` form), the part Windows connects to.
pub(crate) fn unc_share(p: &Path) -> Option<PathBuf> {
    use std::path::{Component, Prefix};
    match p.components().next()? {
        Component::Prefix(pf) => match pf.kind() {
            Prefix::UNC(server, share) if !share.is_empty() => Some(PathBuf::from(format!(r"\\{}\{}", server.to_string_lossy(), share.to_string_lossy()))),
            _ => None,
        },
        _ => None,
    }
}

/// Opens the share `\\server\share` that `p` is on, and Windows asks for the login when the share needs one (#23). Blocks while the
/// server answers and the box is open: call it on a thread of its own. True when `p` is a folder afterwards.
pub(crate) fn net_connect(h: HWND, p: &Path) -> bool {
    use windows_sys::Win32::NetworkManagement::WNet::{CONNECT_INTERACTIVE, CONNECT_TEMPORARY, NETRESOURCEW, RESOURCETYPE_DISK, WNetAddConnection3W};
    let Some(share) = unc_share(p) else { return false };
    let mut name = w(&share.to_string_lossy());
    // SAFETY: a zeroed NETRESOURCEW with only the type and the remote name set, which stays alive during the call.
    unsafe {
        let mut rn: NETRESOURCEW = std::mem::zeroed();
        rn.dwType = RESOURCETYPE_DISK;
        rn.lpRemoteName = name.as_mut_ptr();
        WNetAddConnection3W(h as _, &rn, ptr::null(), ptr::null(), CONNECT_INTERACTIVE | CONNECT_TEMPORARY);
    }
    p.is_dir()
}

/// Windows' own "Map Network Drive" dialog, owned by `h` (#23). Blocks until it is closed: call it on a thread of its own.
/// True when a drive was connected.
pub(crate) fn map_drive_dialog(h: HWND) -> bool {
    use windows_sys::Win32::NetworkManagement::WNet::{RESOURCETYPE_DISK, WNetConnectionDialog};
    // SAFETY: COM for this thread (the dialog is the shell's wizard), then a plain call with our own window as the owner.
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        WNetConnectionDialog(h as _, RESOURCETYPE_DISK) == 0
    }
}

/// Same list as photoview's EXTS.
pub(crate) fn is_pic(p: &std::path::Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| ["jpg", "jpeg", "jfif", "png", "bmp", "gif", "tif", "tiff", "webp", "heic", "avif"].contains(&e.to_ascii_lowercase().as_str()))
}

/// Same list as videoview's EXTS (the one the thumbnails use, `fm::look::is_video`; a test keeps the three in step).
pub(crate) fn is_vid(p: &std::path::Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| fm::look::is_video(&e.to_ascii_lowercase()))
}

/// Our own viewer for a file, by the name of its tool: the photo viewer for a picture, the video player for a video.
pub(crate) fn viewer_for(p: &std::path::Path) -> Option<&'static str> {
    if is_pic(p) { Some("photoview") } else if is_vid(p) { Some("videoview") } else { None }
}

pub(crate) fn properties(path: &Path) {
    // Filesystem properties must not rely on a running Explorer shell.
    if path.is_absolute() && !crate::recycle::is_bin(path) && !crate::zipx::split_zip(path).is_some_and(|(_, inner)| !inner.is_empty()) {
        return open_dialog("--file-properties", path);
    }
    native_properties(path);
}

pub(crate) fn choose_app(path: &Path) {
    if path.is_file() {
        open_dialog("--choose-app", path);
    }
}

fn open_dialog(mode: &str, path: &Path) {
    if let Err(e) = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).arg(mode).arg(path).spawn()) {
        warn(std::ptr::null_mut(), &format!("Could not open WinRust dialog: {e}"));
    }
}

/// Shell-only namespace items and explicitly requested advanced Windows properties.
pub(crate) fn native_properties(path: &Path) {
    let (f, v) = (w(&path.to_string_lossy()), w("properties"));
    let mut sei: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    sei.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    sei.fMask = 0x0C; // SEE_MASK_INVOKEIDLIST
    sei.lpVerb = v.as_ptr(); sei.lpFile = f.as_ptr(); sei.nShow = SW_SHOW;
    unsafe { ShellExecuteExW(&mut sei) };
}

/// New folder / new empty file with a free name ("New folder", "New folder (2)", ...).
pub(crate) fn new_entry(dir: &Path, base: &str, folder: bool) {
    let _ = new_entry_named(dir, base, folder);
}

/// [`new_entry`] that says what the new item is called.
pub(crate) fn new_entry_named(dir: &Path, base: &str, folder: bool) -> Option<String> {
    if zipx::split_zip(dir).is_some() { return None; }
    // the name is claimed by creating it (create_new / create_dir): a file another program made meanwhile is not truncated, the next name is tried
    let want = dir.join(base);
    let path = if folder { jobs::create_free_dir(&want).ok()? } else { jobs::create_free_file(&want).ok()?.1 };
    path.file_name().map(|n| n.to_string_lossy().into_owned())
}

/// All transfer paths share the Rust job and progress popup, including
/// protected folders that need the shell's permission/conflict handling.
pub(crate) fn paste(h: HWND, dir: &PathBuf) {
    if zipx::split_zip(dir).is_some() { return; }
    // A selected folder can disappear or become a file after its menu opens.
    // Never pass such a stale destination to the transfer scheduler.
    let unavailable = match std::fs::metadata(dir) {
        Ok(info) => !info.is_dir(),
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    };
    if unavailable {
        transfer_popup::job_error("The destination folder is no longer available.".into());
        return;
    }
    // The scheduler may accept a guarded local copy or one ordinary
    // same-volume clipboard move. Other cuts and virtual jobs cannot wait.
    let seq=sh::clipboard_sequence();
    let started=match sh::clip_get() {
        Some((paths,cut)) => {
            if sh::clipboard_sequence()!=seq { return; }
            jobs::transfer(h as isize,paths,dir.clone(),cut,cut.then_some(seq))
        }
        None if sh::can_paste() => jobs::transfer_virtual(h as isize,dir.clone(),seq),
        None => return,
    };
    if !started { transfer_popup::job_error("Another file operation is running. Only eligible local copies or single-file same-volume NTFS cuts can wait; the queue may be full.".into()); }
}

/// Whether a finished move empties the clipboard: it did not fail, and the clipboard still holds the cut that was moved (a new Ctrl+C
/// or Ctrl+X made while the job ran is not to be wiped).
pub(crate) fn clears_cut(pending: &[PathBuf], ok: bool, clip: Option<(Vec<PathBuf>, bool)>) -> bool {
    ok && !pending.is_empty() && clip.is_some_and(|(paths, cut)| cut && paths == pending)
}

/// Clear only the cut carried by this successful job's own completion.
pub(crate) fn finish_job(done: jobs::JobDone) -> Option<String> {
    let jobs::JobDone {error,cut}=done;
    if error.is_none() { if let Some((paths,seq))=cut { sh::clear_cut_if(seq,&paths); } }
    error
}

pub(crate) fn warn(h: HWND, text: &str) {
    unsafe { MessageBoxW(h, w(text).as_ptr(), w("WinRust Explorer").as_ptr(), MB_ICONWARNING) };
}

/// (archive, archive paths) when every one of `paths` is something inside one and the same .zip.
pub(crate) fn zip_names(paths: &[PathBuf]) -> Option<(PathBuf, Vec<String>)> {
    let mut arc = None;
    let mut names = vec![];
    for p in paths {
        let (a, inner) = zipx::split_zip(p).filter(|(_, i)| !i.is_empty())?;
        if arc.get_or_insert_with(|| a.clone()) != &a { return None; }
        names.push(inner);
    }
    Some((arc?, names))
}

/// Things from an archive as real files in a temp folder: the clipboard, drag and "open with" need files on disk. One path per name.
/// Folders of earlier days are cleaned up here.
pub(crate) fn materialize(arc: &Path, names: &[String]) -> Result<Vec<PathBuf>, String> {
    static N: AtomicUsize = AtomicUsize::new(0);
    let root = env::temp_dir().join("WinRust-zip");
    for e in fs::read_dir(&root).into_iter().flatten().flatten() {
        if e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a > std::time::Duration::from_secs(86_400)) {
            let _ = fs::remove_dir_all(e.path());
        }
    }
    let out = root.join(format!("{}-{}", std::process::id(), N.fetch_add(1, Relaxed)));
    zipx::extract_some(arc, names, &out)?;
    Ok(names.iter().map(|n| out.join(n.rsplit('/').next().unwrap_or(n))).collect())
}

/// `paths` as files on disk: unchanged, or taken out of the archive they are in first.
pub(crate) fn real_paths(paths: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    match zip_names(paths) {
        Some((arc, names)) => materialize(&arc, &names),
        None => Ok(paths.to_vec()),
    }
}

/// A `.zip` by its name.
pub(crate) fn look_zip(p: &Path) -> bool { p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) }

/// A file: in the photo viewer when it is a picture, in the video player when it is a video, in its own app otherwise. A file inside a zip is taken out into the temp folder first.
/// `done` is the message the window gets (wp = `Box<(PathBuf, isize)>`: the file as asked for and the shell's answer, 33 and up is
/// success) once the start returned; 0 for none.
pub(crate) fn open_file(h: HWND, p: PathBuf, done: u32) {
    let asked = p.clone();
    let p = match zip_names(std::slice::from_ref(&p)) {
        Some((arc, names)) => match materialize(&arc, &names) {
            Ok(mut v) => v.remove(0),
            Err(e) => {
                told(h as isize, done, asked, 0);
                return warn(h, &e);
            }
        },
        None => p,
    };
    // an app the user chose in "Open with" > "Always use this app" (WinRust's own list; Windows' associations are not touched)
    if let Some(exe) = p.extension().and_then(|e| e.to_str()).and_then(winrust_common::openwith::get) {
        // the normal session token, even if the file manager runs elevated
        if winrust_common::proc::spawn_as_user(&exe, &[p.to_string_lossy().into_owned()]).is_ok() {
            told(h as isize, done, asked, 33);
            return;
        }
    }
    // not installed: the shell's own default, as for any other file
    if let Some(exe) = viewer_for(&p).and_then(tool) {
        let _ = std::process::Command::new(exe).arg(&p).spawn();
        told(h as isize, done, asked, 33);
    } else {
        let owner = h as isize;
        shell_call(h, None, &p, None, move |code| told(owner, done, asked, code));
    }
}

/// Tells the window (message `msg`, none when 0) that the start of `file` returned with the shell's answer `code`.
fn told(owner: isize, msg: u32, file: PathBuf, code: isize) {
    if msg != 0 {
        fm::live::post_boxed(owner, msg, (file, code));
    }
}

/// "Run as administrator".
pub(crate) fn run_as(h: HWND, p: &Path) { shell_call(h, Some("runas"), p, None, |_| {}) }

/// Starts a file through the shell on a thread of its own, the way Explorer does. Before an exe that came from the internet
/// runs, the shell checks its signature, which reads the whole file (seconds for a 1.5 GB installer), and then asks in its
/// security warning; on the window's thread the window froze until the warning came up. The warning and the UAC prompt are
/// still owned by the window. Like Explorer, the exe starts in its own folder (games look for files next to it).
/// It has to be ShellExecuteW: ShellExecuteExW, with or without SEE_MASK_NOASYNC and on any thread, cancels a file that came
/// from the internet (ERROR_CANCELLED) without showing the warning at all (measured on 10.0.28000), so nothing started.
/// `done` gets the shell's answer (`ShellExecuteW`'s: 33 and up started it, the rest is an `SE_ERR_*` or a Windows error) on that thread.
pub(crate) fn shell_call(h: HWND, verb: Option<&str>, p: &Path, args: Option<&str>, done: impl FnOnce(isize) + Send + 'static) {
    let routed = if matches!(verb, None | Some("open") | Some("runas")) {
        winrust_common::launch::settings_tool_command(&p.to_string_lossy(), args.unwrap_or(""))
            .map(|(exe, opts)| (exe, opts.join(" ")))
    } else { None };
    let (p, args) = match &routed {
        Some((exe, opts)) => (exe.as_path(), Some(opts.as_str())),
        None => (p, args),
    };
    let (verb, file, dir, args) = (verb.map(w), w(&p.to_string_lossy()), p.parent().map(|d| w(&d.to_string_lossy())), args.map(w));
    let owner = h as isize;
    std::thread::spawn(move || {
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize};
        // SAFETY: the shell wants a single-threaded apartment for its verbs and handlers; the strings live until the call returns,
        // which is after the warning has been answered.
        unsafe {
            let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok();
            let verb = verb.as_ref().map_or(ptr::null(), |v| v.as_ptr());
            let dir = dir.as_ref().map_or(ptr::null(), |d| d.as_ptr());
            let args = args.as_ref().map_or(ptr::null(), |a| a.as_ptr());
            let code = ShellExecuteW(owner as HWND, verb, file.as_ptr(), args, dir, SW_SHOWNORMAL) as isize;
            if com { CoUninitialize() }
            done(code);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_empties_the_clipboard_only_when_the_move_arrived_and_the_clipboard_is_still_that_cut() {
        let p = |s: &str| PathBuf::from(s);
        let cut = Some((vec![p(r"C:\a"), p(r"C:\b")], true));
        let pending = [p(r"C:\a"), p(r"C:\b")];
        assert!(super::clears_cut(&pending, true, cut.clone()));
        assert!(!super::clears_cut(&pending, false, cut.clone()), "a failed or cancelled move keeps the cut");
        assert!(!super::clears_cut(&[], true, cut), "not a cut of ours");
        assert!(!super::clears_cut(&pending, true, Some((vec![p(r"C:\a"), p(r"C:\b")], false))), "it was copied again meanwhile");
        assert!(!super::clears_cut(&pending, true, Some((vec![p(r"C:\z")], true))), "something else was cut meanwhile");
        assert!(!super::clears_cut(&pending, true, None));
    }

    #[test]
    fn a_picture_opens_in_the_photo_viewer_a_video_in_the_player_and_the_rest_in_their_own_app() {
        let v = |s: &str| viewer_for(Path::new(s));
        assert_eq!(v(r"C:\p\a.JPG"), Some("photoview"));
        assert_eq!(v(r"C:\p\a.heic"), Some("photoview"));
        for ext in ["mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "MP4", "Mkv"] {
            assert_eq!(v(&format!(r"C:\v\clip.{ext}")), Some("videoview"), "{ext}");
        }
        for other in [r"C:\v\clip", r"C:\v\clip.mp3", r"C:\v\clip.mp4.txt", r"C:\v\mp4", r"C:\v\notes.txt", r"C:\v\a.exe", r"C:\v\a.zip", ""] {
            assert_eq!(v(other), None, "{other}");
        }
    }

    /// The player's list (`videoview/src/main.rs`) is the one the file manager opens by: a format added there opens in it from here too.
    #[test]
    fn the_players_extensions_are_the_ones_the_file_manager_sends_to_it() {
        let main = include_str!("../../videoview/src/main.rs");
        let list = main.lines().find(|l| l.contains("pub const EXTS")).and_then(|l| l.split_once('=')).expect("videoview's EXTS");
        let exts: Vec<&str> = list.1.trim().trim_start_matches('[').trim_end_matches(';').trim_end_matches(']').split(',').map(|e| e.trim().trim_matches('"')).collect();
        assert!(exts.len() >= 7 && exts.contains(&"mp4"), "{exts:?}");
        for e in &exts {
            assert!(is_vid(Path::new(&format!("x.{e}"))), "the player opens .{e} and the file manager does not send it");
        }
        // and nothing else is sent: every extension the file manager calls a video is one of the player's
        for e in ["mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "3gp", "ts", "mpg", "flv", "mp3"] {
            assert_eq!(is_vid(Path::new(&format!("x.{e}"))), exts.contains(&e), ".{e}");
        }
    }

    #[test]
    fn the_share_to_log_in_to_is_the_server_and_share_of_a_unc_path_and_nothing_else() {
        let p = |s: &str| unc_share(Path::new(s));
        assert_eq!(p(r"\\nas\media"), Some(PathBuf::from(r"\\nas\media")));
        assert_eq!(p(r"\\nas\media\films\2020"), Some(PathBuf::from(r"\\nas\media")), "a folder in it: the share is what is connected");
        assert_eq!(p(r"\\NAS\Media\"), Some(PathBuf::from(r"\\NAS\Media")));
        for other in [r"C:\Users", r"D:", r"\\?\C:\Users", r"\\.\COM1", r"\\nas", "", "media", r"/nas/media"] {
            assert_eq!(p(other), None, "{other}");
        }
    }

    #[test]
    fn a_new_file_never_truncates_a_name_that_is_taken() {
        let d = std::env::temp_dir().join(format!("rx-newentry-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("New.txt"), "theirs").unwrap();
        // the name was free when it was looked at, and another program made the file before ours: create_new does not truncate it
        let (_, got) = jobs::create_free_file(&d.join("New.txt")).unwrap();
        assert_eq!(got, d.join("New (2).txt"));
        assert_eq!(fs::read_to_string(d.join("New.txt")).unwrap(), "theirs");
        assert_eq!(new_entry_named(&d, "New.txt", false).as_deref(), Some("New (3).txt"));
        assert_eq!(new_entry_named(&d, "Dir", true).as_deref(), Some("Dir"));
        assert_eq!(new_entry_named(&d, "Dir", true).as_deref(), Some("Dir (2)"));
        assert_eq!(fs::read_to_string(d.join("New.txt")).unwrap(), "theirs");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_zip_opens_like_a_folder_and_gives_real_files() {
        let d = std::env::temp_dir().join(format!("rx-zipview-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("f.txt"), "hello").unwrap();
        let z = d.join("a.zip");
        let mut w = zipx::Writer::new(fs::File::create(&z).unwrap());
        w.add_prepared(zipx::prepare("inner/f.txt".into(), &d.join("f.txt")).unwrap()).unwrap();
        w.add_prepared(zipx::prepare("top.txt".into(), &d.join("f.txt")).unwrap()).unwrap();
        w.finish().unwrap();
        let names = |dir: &PathBuf| rows_of(dir).unwrap().into_iter().map(|r| format!("{}{}", r.name, if r.dir { "/" } else { "" })).collect::<Vec<_>>();
        assert_eq!(names(&z), ["inner/", "top.txt"]); // folders first
        assert_eq!(names(&z.join("inner")), ["f.txt"]);
        assert!(rows_of(&d.join("nothing.zip")).is_none());
        let paths = [z.join("inner").join("f.txt"), z.join("top.txt")];
        let real = real_paths(&paths).unwrap();
        assert!(real.iter().all(|p| p.is_file() && fs::read_to_string(p).unwrap() == "hello"), "{real:?}");
        assert_eq!(real_paths(&[d.join("f.txt")]).unwrap(), [d.join("f.txt")], "ordinary files stay as they are");
        assert!(zip_names(&[z.join("top.txt"), d.join("f.txt")]).is_none(), "mixed selections are not archive selections");
        let _ = fs::remove_dir_all(&d);
        let _ = fs::remove_dir_all(real[0].parent().unwrap());
    }
}
