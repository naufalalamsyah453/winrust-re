//! Automatic updates without a UAC prompt: a scheduled task runs `WinRust.exe autoupdate` as SYSTEM at boot and once a day.
//! It reads the latest release's signed manifest (manifest.rs), downloads only the exes whose hash differs from the
//! installed copy, checks each against the manifest and swaps it in. Nothing new is installed and no setting is changed:
//! only files that are already in Program Files get replaced.
//!
//! A running exe cannot be overwritten but can be renamed: the old one becomes `<name>.exe.old` (deleted on the next run)
//! and the new one is used from the program's next start (sign-in, reboot, or when rs-shell restarts it).
use crate::*;
use std::sync::atomic::{AtomicBool, Ordering};
mod manifest;
mod swap;
pub(crate) use manifest::{is_not_found, sha256_hex, ver}; // also the terminal's download (install/terminal.rs)
use manifest::{own_version, verify};
pub(crate) use swap::swap_all; // also the installer's update of the terminal, which must not end the open windows

/// The owner's ed25519 public key (`winrust-sign keygen`). The private half never enters the repository.
const KEY: &str = include_str!("../../update-key.pub");
pub(crate) const BASE: &str = "https://github.com/naufalalamsyah453/winrust-refork/releases";
const TASK: &str = "WinRust-update";
/// The "Installed apps" entry: WinRust can be removed from Windows Settings even when the downloaded exe is gone (#178).
const ARP: &str = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\WinRust";

fn home() -> PathBuf {
    program_files().join("WinRust")
}

fn self_exe() -> PathBuf {
    home().join("WinRust.exe")
}

/// Where a released file lives once installed (debloat.exe in two places). Names are the ones in payload.txt.
/// The file-picker shim (`plugins/dialog-shim`), installed next to the bar.
pub(crate) const SHIM_DLL: &str = "winrust_dialog_shim.dll";

pub(crate) fn targets(name: &str) -> Vec<PathBuf> {
    let pf = program_files();
    match name {
        "WinRust.exe" => vec![self_exe()],
        "rs.exe" => vec![prog_dir().join(name)],
        "rs-launcher.exe" => vec![prog_dir().join(name), bar_dir().join("winrust-run.exe")],
        "Task manager.exe" => vec![tm_dir().join("rtaskmgr-win32.exe")],
        "rs-du.exe" => vec![tm_dir().join(name)],
        "debloat.exe" => vec![tm_dir().join(name), db_dir().join(name)],
        "topbar.exe" | "reshell.exe" | SHIM_DLL => vec![bar_dir().join(name)],
        "rust-explorer.exe" => vec![rx_dir().join(name), files_dir().join(FILES_EXE)], // and the copy that is the app alone
        "rs-shell.exe" => vec![rx_dir().join(name)],
        "winrust-firefox-host.exe" | "winrust-dialog-compat.exe" => vec![pf.join("rust-settings").join(name)],
        "winrust-disk.exe" | "photoview.exe" | "videoview.exe" | "rust-settings.exe" | "rs-term.exe" | "purge.exe" => vec![pf.join(name.trim_end_matches(".exe")).join(name)],
        // the Windows tools and mmc's stand-in (install/standin.rs): each in a folder of its own name
        "rs-notepad.exe" | "rs-calc.exe" | "rs-events.exe" | "rs-devices.exe" | "rs-regedit.exe" | "rs-diskmgmt.exe" | "rs-mmc.exe" => vec![pf.join(name.trim_end_matches(".exe")).join(name)],
        _ => vec![],
    }
}

/// curl.exe ships with Windows 10 1803+ and Windows 11 (schannel TLS, the system's certificates).
/// shortcut: no proxy from the user's settings (the task runs as SYSTEM); switch to WinHTTP if someone needs one.
fn fetch(url: &str, dst: &Path) -> Result<(), String> {
    let curl = PathBuf::from(env::var("SystemRoot").unwrap_or(r"C:\Windows".into())).join(r"System32\curl.exe");
    run(&curl.to_string_lossy(), &["-fsSL", "--retry", "2", "--max-time", "600", "-o", &dst.to_string_lossy(), url])
}

/// A run of the updater told to the settings panel (`winrust_common::update_progress`): the phase, the file in hand and how far the
/// whole update is.
#[allow(clippy::too_many_arguments)] // one record of the file: every field of it
fn report(phase: &str, index: usize, total: usize, name: &str, got: u64, size: u64, pct: f32, msg: &str) {
    use winrust_common::update_progress::{Progress, now, write};
    write(&home(), &Progress { at: now(), phase: phase.into(), index, total, name: name.into(), got, size, pct, msg: msg.into() });
}

/// Something was swapped in during this run (the end of it says "updated" and not "up to date").
static SWAPPED: AtomicBool = AtomicBool::new(false);
/// The version of the release this run looked at.
static SEEN: Mutex<String> = Mutex::new(String::new());

/// The size of a release file, asked of the server before it is downloaded (the download then has a length to be a bar of).
fn remote_size(url: &str) -> u64 {
    let curl = PathBuf::from(env::var("SystemRoot").unwrap_or(r"C:\Windows".into())).join(r"System32\curl.exe");
    let Ok(out) = std::process::Command::new(curl).args(["-sIL", "--max-time", "20", url]).creation_flags(0x0800_0000).output() else { return 0 };
    content_length(&String::from_utf8_lossy(&out.stdout))
}

/// The last `Content-Length` of the headers of a request that was redirected (GitHub sends a download to its storage).
fn content_length(headers: &str) -> u64 {
    headers.lines().filter_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.trim().parse().ok())).last().unwrap_or(0)
}

/// [`fetch`] that says how many bytes are in (the size of the file being written) while curl works.
fn fetch_counting(url: &str, dst: &Path, mut got: impl FnMut(u64)) -> Result<(), String> {
    let curl = PathBuf::from(env::var("SystemRoot").unwrap_or(r"C:\Windows".into())).join(r"System32\curl.exe");
    let mut child = std::process::Command::new(curl)
        .args(["-fsSL", "--retry", "2", "--max-time", "600", "-o", &dst.to_string_lossy(), url])
        .creation_flags(0x0800_0000)
        .spawn()
        .map_err(|e| e.to_string())?;
    loop {
        match child.try_wait() {
            Ok(Some(st)) => return if st.success() { Ok(()) } else { Err(format!("curl: {st}")) },
            Ok(None) => {
                got(fs::metadata(dst).map_or(0, |m| m.len()));
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// Leftovers of earlier swaps whose program has exited since.
fn sweep() {
    for t in PAYLOAD.iter().map(|(n, _)| *n).chain(["WinRust.exe"]).flat_map(targets) {
        if swap::restore_missing(&t) {
            log(&format!("autoupdate: {} was missing after an interrupted update, the previous copy is back", t.display()));
        }
        if let Err(e) = swap::sweep_target(&t) {
            log(&format!("autoupdate: {e}"));
        }
    }
}

/// The installed copies of `name` whose bytes differ from `sha`, and the ones that are there but cannot be read: those must not
/// count as "up to date" (the version would be recorded over a file nobody looked at). A missing copy is not installed.
fn stale_targets(name: &str, sha: &str) -> (Vec<PathBuf>, Vec<String>) {
    let (mut stale, mut unreadable) = (vec![], vec![]);
    for t in targets(name) {
        match fs::read(&t) {
            Ok(b) if sha256_hex(&b) != sha => stale.push(t),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => unreadable.push(format!("{}: {e}", t.display())),
        }
    }
    (stale, unreadable)
}

/// A machine-wide named mutex held while an update runs.
struct OneAtATime(windows_sys::Win32::Foundation::HANDLE);

impl OneAtATime {
    /// None when another update holds it.
    fn take() -> Option<Self> {
        use windows_sys::Win32::{Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError}, System::Threading::CreateMutexW};
        let name: Vec<u16> = r"Global\WinRust-autoupdate".encode_utf16().chain([0]).collect();
        // SAFETY: a plain named mutex; the handle is closed on drop, or here when it is not ours.
        unsafe {
            let h = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
            if h.is_null() {
                return None;
            }
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(h);
                return None;
            }
            Some(Self(h))
        }
    }
}

impl Drop for OneAtATime {
    fn drop(&mut self) {
        // SAFETY: closed once; the mutex goes away with its last handle.
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0) };
    }
}

/// `autoupdate`: one check. Each file is on its own: a failed download leaves the others updated and itself as it was.
pub(crate) fn autoupdate() -> Result<String, String> {
    // the one switch (`autoupdate off`): while it is off nothing runs, whoever started it (the task, a manual run, the respawn below)
    if !autoupdate_enabled() {
        report("off", 0, 0, "", 0, 0, 0.0, "");
        return Ok(t!("автообновление отключено", "autoupdate: disabled", ja: "自動更新: 無効", pt: "autoupdate: desativado", zh: "自动更新：已禁用").into());
    }
    // One at a time: the daily task, a manual run and the respawn below would delete each other's download folder and interleave
    // the renames of a swap (the failure that leaves an exe missing).
    let Some(one) = OneAtATime::take() else { return Ok("another update is already running".into()) };
    sweep();
    standin_repair();
    let work = home().join("update"); // under Program Files: a normal user cannot swap a file between check and copy
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    SWAPPED.store(false, Ordering::Relaxed);
    report("check", 0, 0, "", 0, 0, 2.0, "");
    let r = check(&work);
    let own = from_self(&work);
    {
        let seen = SEEN.lock().unwrap().clone();
        match r.as_ref().err().or(own.as_ref().err()) {
            Some(e) => report("error", 0, 0, "", 0, 0, 100.0, e),
            None if SWAPPED.load(Ordering::Relaxed) => report("done", 0, 0, "", 0, 0, 100.0, &seen),
            None => report("uptodate", 0, 0, "", 0, 0, 100.0, &seen),
        }
    }
    let _ = fs::remove_dir_all(&work);
    let term = term_refresh(); // its own release, in its own repository (install/terminal.rs)
    for r in [&r, &own, &term] {
        match r {
            Ok(m) if m.is_empty() => {}
            Ok(m) => log(&format!("autoupdate: {m}")),
            Err(e) => log(&tf!("autoupdate: ОШИБКА {e}", "autoupdate: ERROR {e}", ja: "自動更新: エラー {e}", pt: "autoupdate: ERRO {e}", zh: "autoupdate: 错误 {e}")),
        }
    }
    // the bar (and its hotkeys) still run the exe a swap moved aside (`.old`, kept while it runs): each is started again from the
    // new one through its own logon task (the user's session and run level); before, a new bar came only with the next sign-in
    for name in ["topbar", "reshell"] {
        let moved = fs::read_dir(bar_dir()).into_iter().flatten().flatten().any(|e| e.file_name().to_string_lossy().to_lowercase().starts_with(&format!("{name}.exe.old")));
        if moved && run("taskkill", &["/f", "/im", &format!("{name}.exe")]).is_ok() {
            let _ = run("schtasks", &["/run", "/tn", name]);
            log(&format!("autoupdate: {name} was restarted on its new exe"));
        }
    }
    drop(one); // the respawned copy below takes it
    // a new WinRust.exe was swapped in: it brings its plugins now (from_self), not at the next daily run
    if r.as_ref().is_ok_and(|m| m.contains("WinRust.exe")) {
        let _ = std::process::Command::new(self_exe()).arg("autoupdate").spawn();
    }
    r.and(own)
}

// swap_all expects every target to have a previous version. Publish the first
// copy separately, only for an existing taskbar. Never overwrite a racing file.
fn add_run_helper(dir: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let dst = dir.join("winrust-run.exe");
    if !dir.join("topbar.exe").is_file() || dst.try_exists()? { return Ok(()); }
    let tmp = dir.join(format!("winrust-run-{}.tmp", std::process::id()));
    let mut f = fs::File::create_new(&tmp)?;
    let result = f.write_all(bytes).and_then(|_| f.sync_all());
    drop(f);
    let result = result.and_then(|_| fs::hard_link(&tmp, &dst));
    let _ = fs::remove_file(tmp);
    result
}


/// A release may ship WinRust.exe alone (the plugins ride inside it). Once the auto-updater has put such a release in
/// (version.txt is this copy's own version), this copy replaces installed plugins that differ from the ones it carries,
/// once per version (plugins.txt). A plugin updated by hand afterwards (`update`, a dev build) is left alone.
fn from_self(work: &Path) -> Result<String, String> {
    let own = own_version();
    let read = |f: &str| fs::read_to_string(home().join(f)).map(|s| s.trim().to_string()).unwrap_or_default();
    let me = env::current_exe().ok().and_then(|p| p.canonicalize().ok());
    if read("version.txt") != own || read("plugins.txt") == own || me != self_exe().canonicalize().ok() {
        return Ok(String::new());
    }
    let (mut done, mut errs) = (vec![], vec![]);
    // The disk map was renamed (wiztree -> winrust-disk). The loop below replaces only files that are installed, and the new name
    // is not yet, so a copy under the old name would never be updated again and would be a dead end. It moves over here first:
    // the new exe is written, the shortcut points at it, then the old files go (retried on the next run when the old window is
    // still open: plugins.txt is not written while there are errors).
    if let Some((_, bytes)) = PAYLOAD.iter().find(|(n, _)| *n == winrust_common::disk::EXE) {
        let pf = program_files();
        match wz_adopt(&pf, bytes) {
            Ok(false) => {}
            Ok(true) => {
                let lnk = start_lnk("WinRust Disk");
                if lnk.is_file()
                    && let Err(e) = shortcut(&lnk, &winrust_common::disk::new_exe(&pf), "")
                {
                    log(&format!("autoupdate: the Start menu shortcut 'WinRust Disk' was not pointed at the new exe: {e}"));
                }
                winrust_common::disk::carry_place_here(); // nothing to carry as SYSTEM: the program does the same at its next start
                match wz_retire_old(&pf, 1) {
                    Ok(()) => done.push("wiztree.exe -> winrust-disk.exe"),
                    Err(e) => errs.push(e),
                }
            }
            Err(e) => errs.push(e),
        }
    }
    let waiting = PAYLOAD.iter().filter(|(name, bytes)| !stale_targets(name, &sha256_hex(bytes)).0.is_empty()).count();
    let mut at = 0;
    for (name, bytes) in PAYLOAD.iter() {
        if *name == "rs-launcher.exe" {
            if let Err(e) = add_run_helper(&bar_dir(), bytes) {
                errs.push(format!("WinRust Run: {e}"));
            }
        }
        let sha = sha256_hex(bytes);
        let (stale, unreadable) = stale_targets(name, &sha);
        errs.extend(unreadable);
        if stale.is_empty() {
            continue;
        }
        let tmp = work.join(name);
        at += 1;
        report("install", at, waiting, name, 0, 0, winrust_common::update_progress::percent("install", at, waiting, 0, 0, 0), &SEEN.lock().unwrap().clone());
        match fs::write(&tmp, bytes).map_err(|e| format!("{name}: {e}")).and_then(|_| swap_all(&tmp, &stale)) {
            Ok(()) => {
                SWAPPED.store(true, Ordering::Relaxed);
                done.push(*name)
            }
            Err(e) => errs.push(e),
        }
    }
    // an install from before the shim existed has the bar but not the shim: it gets the file once (a missing copy is otherwise "not
    // installed" and left alone), written fresh, nothing there to swap
    if let Some((_, bytes)) = PAYLOAD.iter().find(|(n, _)| *n == SHIM_DLL) {
        let dll = bar_dir().join(SHIM_DLL);
        if bar_dir().join("topbar.exe").is_file() && !dll.exists() {
            match fs::write(&dll, bytes) {
                Ok(()) => {
                    SWAPPED.store(true, Ordering::Relaxed);
                    done.push(SHIM_DLL);
                }
                Err(e) => errs.push(format!("{SHIM_DLL}: {e}")),
            }
        }
    }
    // folders go to rust-explorer for the verbs a newer version added (`explore`): written once more, nothing changes where they are there
    if let Err(e) = crate::install::explorer::rx_folder_verbs_update() {
        errs.push(format!("folder verbs: {e}"));
    }
    let msg = if done.is_empty() { String::new() } else { tf!("{own}: обновлено {}", "{own}: updated {}", ja: "{own}: {} を更新しました", pt: "{own}: atualizado {}", zh: "{own}：已更新 {}", done.join(", ")) };
    if errs.is_empty() {
        let _ = fs::write(home().join("plugins.txt"), own); // failed files are retried on the next run
        Ok(msg)
    } else { Err(format!("{msg}; {}", errs.join("; "))) }
}

/// A newer signed release than this one, found by the installer window (None until found, or when up to date).
pub(crate) static NEWER: Mutex<Option<String>> = Mutex::new(None);

/// This build's version (`v0.8.0`), not the installed one: see [`own_version`]. The updater itself still goes by version.txt
/// (`check`), so an old copy offered the newer release that is already installed reports it up to date.
pub(crate) fn current() -> &'static str {
    own_version()
}

/// Asks GitHub for the latest signed manifest (only to compare versions, nothing is installed); remembers a newer one in `NEWER`.
pub(crate) fn look_for_update() -> Option<String> {
    let work = env::temp_dir().join(format!("winrust-vercheck-{}", std::process::id()));
    fs::create_dir_all(&work).ok()?;
    let r = (|| {
        let (mt, ms) = (work.join("manifest.txt"), work.join("manifest.sig"));
        fetch(&format!("{BASE}/latest/download/manifest.txt"), &mt).ok()?;
        fetch(&format!("{BASE}/latest/download/manifest.sig"), &ms).ok()?;
        let m = verify(&fs::read(&mt).ok()?, &fs::read_to_string(&ms).ok()?, KEY).ok()?;
        (ver(&m.version)? > ver(current())?).then_some(m.version)
    })();
    let _ = fs::remove_dir_all(&work);
    *NEWER.lock().unwrap() = r.clone();
    r
}

fn check(work: &Path) -> Result<String, String> {
    let (mt, ms) = (work.join("manifest.txt"), work.join("manifest.sig"));
    // a repository that has published no release yet (the fork before its first one) answers 404: nothing to do, not a failure
    for (url, dst) in [(format!("{BASE}/latest/download/manifest.txt"), &mt), (format!("{BASE}/latest/download/manifest.sig"), &ms)] {
        if let Err(e) = fetch(&url, dst) {
            return if is_not_found(&e) { Ok("no release published yet".into()) } else { Err(e) };
        }
    }
    let text = fs::read(&mt).map_err(|e| e.to_string())?;
    let sig = fs::read_to_string(&ms).map_err(|e| e.to_string())?;
    let m = verify(&text, &sig, KEY)?;
    // Only a newer release replaces anything: an older signed manifest is a rollback attack, an equal one would
    // overwrite a local build of the same version.
    let new_v = ver(&m.version).ok_or("manifest version is not like v1.2.3")?;
    let vfile = home().join("version.txt");
    let recorded = fs::read_to_string(&vfile).ok().and_then(|s| ver(s.trim()));
    // The running build counts too: before the first update there is no version.txt, and an older signed release must not
    // replace a newer fresh install.
    if let Some(floor) = recorded.clone().max(ver(own_version()))
        && new_v < floor
    {
        return Err(tf!("{}: релиз старше установленного, отказ", "{}: older than the installed release, refused", ja: "{}: インストール済みのリリースより古いため拒否しました", pt: "{}: mais antiga que a versão instalada, recusada", zh: "{}：比已安装的版本旧，已拒绝", m.version));
    }
    if recorded.as_ref() == Some(&new_v) && ver(own_version()).as_ref() == Some(&new_v) {
        return Ok(tf!("{}: всё актуально", "{}: up to date", ja: "{}: 最新です", pt: "{}: atualizado", zh: "{}：已是最新", m.version));
    }
    *SEEN.lock().unwrap() = m.version.clone();
    let (mut done, mut errs) = (vec![], vec![]);
    let mut todo = vec![];
    for (sha, name) in &m.files {
        let (stale, unreadable) = stale_targets(name, sha);
        errs.extend(unreadable);
        if !stale.is_empty() {
            todo.push((sha, name, stale)); // else: not installed, or already this version
        }
    }
    // everything is downloaded (and checked against the manifest) first, then everything is put in: two phases the panel shows
    let url = |name: &str| format!("{BASE}/download/{}/{}", m.version, name.replace(' ', ".")); // the signed numeric release, never the latest alias; GitHub turns spaces in asset names into dots
    let sizes: Vec<u64> = todo.iter().map(|(_, name, _)| remote_size(&url(name))).collect();
    let all: u64 = if sizes.iter().all(|&n| n > 0) { sizes.iter().sum() } else { 0 };
    let n = todo.len();
    let (mut ready, mut before) = (vec![], 0u64);
    for (k, (sha, name, stale)) in todo.into_iter().enumerate() {
        use winrust_common::update_progress::percent;
        report("download", k + 1, n, name, 0, sizes[k], percent("download", k + 1, n, before, 0, all), &m.version);
        let tmp = work.join(name);
        let got = fetch_counting(&url(name), &tmp, |b| report("download", k + 1, n, name, b, sizes[k], percent("download", k + 1, n, before, b, all), &m.version)).and_then(|_| {
            let b = fs::read(&tmp).map_err(|e| e.to_string())?;
            if sha256_hex(&b) == *sha { Ok(()) } else { Err(tf!("{name}: хеш не совпадает с манифестом", "{name}: hash does not match the manifest", ja: "{name}: ハッシュがマニフェストと一致しません", pt: "{name}: o hash não corresponde ao manifesto", zh: "{name}：哈希与清单不匹配")) }
        });
        before += sizes[k];
        match got {
            Ok(()) => ready.push((name, tmp, stale)),
            Err(e) => errs.push(e),
        }
    }
    let n = ready.len();
    for (k, (name, tmp, stale)) in ready.into_iter().enumerate() {
        report("install", k + 1, n, name, 0, 0, winrust_common::update_progress::percent("install", k + 1, n, 0, 0, 0), &m.version);
        match swap_all(&tmp, &stale) {
            Ok(()) => {
                SWAPPED.store(true, Ordering::Relaxed);
                done.push(name.as_str());
            }
            Err(e) => errs.push(e),
        }
    }
    let msg = if done.is_empty() { tf!("{}: всё актуально", "{}: up to date", ja: "{}: 最新です", pt: "{}: atualizado", zh: "{}：已是最新", m.version) } else { tf!("{}: обновлено {}", "{}: updated {}", ja: "{}: {} を更新しました", pt: "{}: atualizado {}", zh: "{}：已更新 {}", m.version, done.join(", ")) };
    if errs.is_empty() {
        let _ = fs::write(&vfile, &m.version); // failed files are retried: the version is recorded only when all went through
        Ok(msg)
    } else { Err(format!("{msg}; {}", errs.join("; "))) }
}

/// After install / uninstall: the task and the installer copy exist exactly while at least one plugin is installed.
pub(crate) fn updater_sync() {
    standin_repair(); // a Debugger of ours whose exe is gone would leave Windows without that program
    if PLUGINS.iter().any(|p| (p.installed)()) {
        soft(t!("автообновление не включено", "automatic updates were not enabled", ja: "自動更新は有効になりませんでした", pt: "as atualizações automáticas não foram ativadas", zh: "未启用自动更新"), enable());
    } else {
        let _ = run("schtasks", &["/delete", "/tn", TASK, "/f"]);
        let _ = run("reg", &["delete", ARP, "/f"]);
        let _ = fs::remove_dir_all(home()); // fails harmlessly if this very copy is running
    }
}

/// Whether automatic updates are on: `HKLM\...\Uninstall\WinRust\AutoUpdate` (DWORD), the only place the choice is kept. Missing = on, so a
/// machine that never chose keeps updating. The task's own Enabled state follows this flag, never the other way round (#353).
pub(crate) fn autoupdate_enabled() -> bool {
    out("reg", &["query", ARP, "/v", "AutoUpdate"]).map_or(true, |s| flag_is_on(&s))
}

/// The `reg query` output of the AutoUpdate value: off only when it says 0.
fn flag_is_on(reg_query: &str) -> bool {
    i18n::reg::value(reg_query).is_none_or(|(_, d)| d != "0x0" && d != "0")
}

/// `autoupdate on|off`: keeps the choice in the flag and sets the scheduled task to match.
pub(crate) fn set_autoupdate(on: bool) -> Result<String, String> {
    run("reg", &["add", ARP, "/v", "AutoUpdate", "/t", "REG_DWORD", "/d", if on { "1" } else { "0" }, "/f"])?;
    if on {
        enable()?; // registers the task again (and finds the flag on)
    } else {
        let _ = run("schtasks", &["/change", "/tn", TASK, "/disable"]); // no task (nothing installed) is not an error: the flag is what counts
    }
    let msg = if on { t!("автообновление включено", "automatic updates enabled", ja: "自動更新を有効にしました", pt: "atualizações automáticas ativadas", zh: "已启用自动更新") } else { t!("автообновление отключено", "automatic updates disabled", ja: "自動更新を無効にしました", pt: "atualizações automáticas desativadas", zh: "已禁用自动更新") };
    log(&format!("autoupdate: {msg}"));
    Ok(msg.into())
}

fn enable() -> Result<(), String> {
    let me = env::current_exe().map_err(|e| e.to_string())?;
    fs::create_dir_all(home()).map_err(|e| e.to_string())?;
    let same = me.canonicalize().ok().zip(self_exe().canonicalize().ok()).is_some_and(|(a, b)| a == b);
    if !same {
        put(&me, &self_exe())?;
    }
    let exe = self_exe().display().to_string();
    let uninstall = format!("\"{exe}\" rollback --yes");
    let vals = [("DisplayName", "REG_SZ", "WinRust"), ("DisplayVersion", "REG_SZ", env!("CARGO_PKG_VERSION")), ("Publisher", "REG_SZ", "Lemxy"), ("DisplayIcon", "REG_SZ", &exe), ("UninstallString", "REG_SZ", &uninstall), ("NoModify", "REG_DWORD", "1"), ("NoRepair", "REG_DWORD", "1")];
    for (name, kind, data) in vals {
        soft(t!("нет записи в «Установленных приложениях»", "no entry in Installed apps", ja: "インストール済みアプリに登録されませんでした", pt: "sem entrada em Aplicativos instalados", zh: "未添加到“已安装的应用”"), run("reg", &["add", ARP, "/v", name, "/t", kind, "/d", data, "/f"]));
    }
    // switched off by the user: the Register-ScheduledTask below would make a new, enabled task of it (a re-install, an update of the installer)
    if !autoupdate_enabled() {
        let _ = run("schtasks", &["/change", "/tn", TASK, "/disable"]);
        return Ok(());
    }
    // SYSTEM: writes Program Files without asking. At boot (after 5 min: the network is up) and daily at a random time.
    let task = format!(
        "$a=New-ScheduledTaskAction -Execute '{}' -Argument autoupdate; \
         $t=@((New-ScheduledTaskTrigger -AtStartup), (New-ScheduledTaskTrigger -Daily -At 12:00 -RandomDelay (New-TimeSpan -Hours 4))); $t[0].Delay='PT5M'; \
         Register-ScheduledTask -TaskName {TASK} -Force -Action $a -Trigger $t -Principal (New-ScheduledTaskPrincipal -UserId 'S-1-5-18' -LogonType ServiceAccount -RunLevel Highest) \
         -Settings (New-ScheduledTaskSettingsSet -StartWhenAvailable -RunOnlyIfNetworkAvailable -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit (New-TimeSpan -Minutes 30)) | Out-Null",
        self_exe().display()
    );
    run("powershell", &["-NoProfile", "-Command", &task])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_helper_only_migrates_installed_taskbars() {
        let dir = std::env::temp_dir().join(format!("wr-run-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let helper = dir.join("winrust-run.exe");
        add_run_helper(&dir, b"first").unwrap();
        assert!(!helper.exists());
        fs::write(dir.join("topbar.exe"), b"bar").unwrap();
        add_run_helper(&dir, b"first").unwrap();
        add_run_helper(&dir, b"second").unwrap();
        assert_eq!(fs::read(helper).unwrap(), b"first");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn update_channel_is_the_fork() {
        assert_eq!(BASE, "https://github.com/naufalalamsyah453/winrust-refork/releases");
        assert_eq!(KEY.trim().len(), 64);
    }

    #[test]
    fn every_released_file_has_a_place_to_be_updated_in() {
        for (name, _) in PAYLOAD {
            assert!(!targets(name).is_empty(), "{name} is in payload.txt but the updater would never replace an installed copy");
        }
    }

    #[test]
    fn the_size_of_a_download_is_the_last_content_length_after_the_redirects() {
        let headers = "HTTP/2 302\r\ncontent-length: 0\r\nlocation: https://objects.example/x\r\n\r\nHTTP/2 200\r\nContent-Length: 4721664\r\n\r\n";
        assert_eq!(content_length(headers), 4_721_664);
        assert_eq!(content_length("HTTP/2 404\r\n"), 0);
    }

    #[test]
    fn the_auto_update_flag_is_off_only_when_it_says_zero() {
        assert!(!flag_is_on("\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\X\r\n    AutoUpdate    REG_DWORD    0x0\r\n\r\n"));
        assert!(flag_is_on("\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\X\r\n    AutoUpdate    REG_DWORD    0x1\r\n\r\n"));
        assert!(flag_is_on("\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\X\r\n    DisplayName    REG_SZ    WinRust\r\n"), "no value: on");
        assert!(flag_is_on(""), "nothing read: on");
    }

    #[test]
    fn the_video_player_is_updated_where_the_installer_puts_it() {
        assert_eq!(targets("videoview.exe"), [vv_dir().join("videoview.exe")]);
    }
}
