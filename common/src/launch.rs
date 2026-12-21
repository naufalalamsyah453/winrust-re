//! Starting things the way the shell does, without relying on Explorer being the shell.
//!
//! `explorer.exe <target>` is how WinRust hands most targets over: it starts paths, shortcuts, shell addresses and protocol
//! URIs (`ms-settings:`) with the desktop user's normal, unelevated token. A program is the exception — Explorer treats it
//! as a path to show, and when Explorer is not the shell (WinRust replaces it: see `rust-explorer`) the command only opens
//! a folder window and Windows never starts the program. That is why "Terminal" in the Win+X menu opened the file manager,
//! and why the installer's own "start it now" steps started nothing at all.
//!
//! [`program`] starts those the way Explorer would. From an elevated caller (the bar and the installer run as admin) the
//! program gets the session's own token, borrowed from sihost.exe (or Explorer), so it can still ask UAC for more and is
//! never started with the caller's admin rights; if that token cannot be had, nothing is started rather than something
//! elevated. Other callers use the restricted token of `runas /trustlevel:0x20000` and ShellExecuteW as the last resort.

use std::process::Command;

/// CreateProcessW flag: no console window for the helper.
const NO_WINDOW: u32 = 0x0800_0000;

/// The extensions Explorer, not being the shell, opens as a folder instead of starting the program.
const PROGRAM_EXTS: [&str; 7] = ["exe", "com", "scr", "bat", "cmd", "msc", "cpl"];

fn ext_of(target: &str) -> String {
    match target.trim().trim_matches('"').rsplit_once('.') {
        Some((_, ext)) => ext.trim().to_ascii_lowercase(),
        None => String::new(),
    }
}

/// True for the targets [`program`] has to start itself: `wt.exe`, `taskmgr.exe`, `devmgmt.msc`, `powercfg.cpl`, a `.bat`.
pub fn is_program(target: &str) -> bool {
    let t = target.trim().trim_matches('"');
    if t.is_empty() || is_uri(t) {
        return false;
    }
    directx_diagnostics_target(t, "") || system_configuration_target(t, "") || system_properties_tab(t, "").is_some() || PROGRAM_EXTS.contains(&ext_of(t).as_str())
}

/// A protocol URI or a shell address: the shell's, even when its host name ends in `.com` like an exe would.
fn is_uri(t: &str) -> bool {
    if t.contains("://") || t.starts_with("::") {
        return true;
    }
    match t.find(':') {
        Some(i) if (1..8).contains(&i) && !(i == 1 && (t[i + 1..].starts_with('\\') || t[i + 1..].starts_with('/'))) => {
            t[..i].chars().all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-' || c == '.')
        }
        _ => false,
    }
}

/// Starts a program with the desktop user's normal token, without a UAC prompt: true when something was started.
/// `runas` starts executables only (it cannot pass them arguments), so the console and control-panel files go through the
/// shell's own association, which is also where their elevation comes from.
/// WinRust owns System Properties. Match the canonical bare command and system
/// applet/shortcut names, not an arbitrary executable with that basename.
pub fn system_properties_tab(file: &str, args: &str) -> Option<&'static str> {
    let file = file.trim().trim_matches('"');
    let (name, inline) = file.split_once(',').unwrap_or((file, ""));
    let path = std::path::Path::new(name);
    if path.components().count() != 1 {
        let root = std::path::PathBuf::from(std::env::var_os("SystemRoot")?);
        let parent = path.parent()?;
        if ![root.join("System32"), root.join("SysWOW64")].iter().any(|p| p.as_os_str().eq_ignore_ascii_case(parent.as_os_str())) { return None; }
    }
    let name = path.file_name()?.to_str()?.to_ascii_lowercase();
    match name.as_str() {
        "sysdm.cpl" => Some(match format!("{inline} {args}").split(|c: char| c==','||c.is_whitespace()).filter(|v|!v.is_empty()).last() {
            Some("2") => "hardware", Some("3") => "advanced", Some("4") => "protection", Some("5") => "remote", _ => "computer",
        }),
        "systempropertiescomputername.exe" | "systempropertiescomputername" => Some("computer"),
        "systempropertieshardware.exe" | "systempropertieshardware" => Some("hardware"),
        "systempropertiesadvanced.exe" | "systempropertiesadvanced" | "systempropertiesperformance.exe" | "systempropertiesperformance" => Some("advanced"),
        "systempropertiesprotection.exe" | "systempropertiesprotection" => Some("protection"),
        "systempropertiesremote.exe" | "systempropertiesremote" => Some("remote"),
        _ => None,
    }
}
pub fn system_properties_command(file: &str, args: &str) -> Option<(std::path::PathBuf, &'static str)> {
    let tab = system_properties_tab(file,args)?;
    let exe = std::path::PathBuf::from(std::env::var_os("ProgramFiles")?).join(r"rust-settings\rust-settings.exe");
    exe.is_file().then_some((exe,tab))
}
/// Route only the bare msconfig alias or the actual Windows system-directory
/// executable. Arbitrary same-named programs and unknown arguments stay on
/// their original launch path.
pub fn system_configuration_target(file: &str, args: &str) -> bool {
    if !args.trim().is_empty() { return false; }
    let file = file.trim().trim_matches('"');
    let path = std::path::Path::new(file);
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else { return false };
    if name.eq_ignore_ascii_case("msconfig") || name.eq_ignore_ascii_case("msconfig.exe") {
        if file.eq_ignore_ascii_case(name) { return true; }
        if !name.eq_ignore_ascii_case("msconfig.exe") || !path.is_absolute() { return false; }
        let Some(root) = std::env::var_os("SystemRoot").map(std::path::PathBuf::from) else { return false };
        let Some(parent) = path.parent() else { return false };
        return [root.join("System32"), root.join("SysWOW64")].iter()
            .any(|p| p.as_os_str().eq_ignore_ascii_case(parent.as_os_str()));
    }
    false
}

/// Only normal, argument-free diagnostics. Command-line export or custom
/// binaries retain their original Windows/application route.
pub fn directx_diagnostics_target(file:&str,args:&str)->bool{
    if !args.trim().is_empty(){return false}
    let file=file.trim().trim_matches('"');
    let path=std::path::Path::new(file);
    let Some(name)=path.file_name().and_then(|n|n.to_str())else{return false};
    if !name.eq_ignore_ascii_case("dxdiag")&&!name.eq_ignore_ascii_case("dxdiag.exe"){return false}
    if file.eq_ignore_ascii_case(name){return true}
    if !path.is_absolute()||!name.eq_ignore_ascii_case("dxdiag.exe"){return false}
    let Some(root)=std::env::var_os("SystemRoot").map(std::path::PathBuf::from)else{return false};
    let Some(parent)=path.parent()else{return false};
    [root.join("System32"),root.join("SysWOW64")].iter().any(|p|p.as_os_str().eq_ignore_ascii_case(parent.as_os_str()))
}

/// The installed native control-panel tools that WinRust can explicitly route.
pub fn settings_tool_command(file: &str, args: &str) -> Option<(std::path::PathBuf, Vec<String>)> {
    if let Some((exe, tab)) = system_properties_command(file, args) {
        return Some((exe, vec!["--system-properties".into(), tab.into()]));
    }
    let mode=if system_configuration_target(file,args){"--system-configuration"}
        else if directx_diagnostics_target(file,args){"--directx-diagnostics"}else{return None};
    let exe = std::path::PathBuf::from(std::env::var_os("ProgramFiles")?).join(r"rust-settings\rust-settings.exe");
    exe.is_file().then_some((exe,vec![mode.into()]))
}

pub fn control_panel_command(file: &str, args: &str) -> Option<(String, String)> {
    use std::path::{Path, PathBuf};
    if !Path::new(file).extension()?.eq_ignore_ascii_case("cpl") || file.contains(['"', '\0']) { return None; }
    let root = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()));
    let system = root.join("System32");
    let control = system.join("control.exe");
    let p = PathBuf::from(file);
    let applet = if p.is_absolute() && p.is_file() { p }
        else if p.components().count() == 1 && system.join(&p).is_file() { system.join(&p) }
        else if p.is_file() { std::env::current_dir().ok()?.join(p) }
        else { return None; };
    if !control.is_file() { return None; }
    Some((control.to_string_lossy().into_owned(), format!("\"{}\" {}", applet.display(), args)))
}

pub fn program(target: &str) -> bool {
    use std::os::windows::process::CommandExt;
    let target = target.trim().trim_matches('"');
    if target.is_empty() {
        return false;
    }
    if let Some((exe,args)) = settings_tool_command(target, "") {
        return crate::proc::spawn_as_user(&exe, &args).is_ok();
    }
    if let Some((control, args)) = control_panel_command(target, "") {
        return if elevated() { as_session_user(&format!("\"{control}\" {args}")).is_some() }
            else { Command::new(control).raw_arg(args).spawn().is_ok() };
    }
    let exe_like = matches!(ext_of(target).as_str(), "exe" | "com" | "scr");
    if elevated() {
        // ShellExecuteW and CreateProcess would hand the program this process's admin token (a .bat or .msc from the Start menu
        // would run as administrator): only a token borrowed from the session, or runas's restricted one, is acceptable
        if target.contains('"') {
            return false;
        }
        let cmd = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join(r"System32\cmd.exe");
        let line = if exe_like { format!("\"{target}\"") } else { format!("\"{}\" /c start \"\" \"{target}\"", cmd.display()) };
        return as_session_user(&line).is_some() || (exe_like && Command::new("runas").args(["/trustlevel:0x20000", target]).creation_flags(NO_WINDOW).spawn().is_ok());
    }
    if exe_like && Command::new("runas").args(["/trustlevel:0x20000", target]).creation_flags(NO_WINDOW).spawn().is_ok() {
        return true;
    }
    shell_execute(target)
}

/// [`as_session_user`] for the rest of the crate: a command line started with the session's normal token from an elevated caller
/// (false when nothing was started, as when the caller is not elevated).
pub fn start_as_session_user(cmdline: &str) -> bool {
    as_session_user(cmdline).is_some()
}

/// The same, with the process to wait for and to ask for its exit code (the Task Manager's "Run new task"); None when nothing was started.
pub fn session_process(cmdline: &str) -> Option<crate::proc::Started> {
    as_session_user(cmdline)
}

/// This process really has admin rights: the Administrators group is on. The "basic user" token says it is elevated too (High
/// integrity), but there the group is deny-only and what it starts is not elevated.
fn elevated() -> bool {
    // SAFETY: no arguments.
    unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 }
}

/// Starts `cmdline` with the token of this session's shell host (sihost.exe, always there and never elevated; Explorer when it is
/// missing): the token a program started from the desktop gets. Needs an elevated caller (CreateProcessWithTokenW wants
/// SeImpersonatePrivilege). None when nothing was started.
fn as_session_user(cmdline: &str) -> Option<crate::proc::Started> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HANDLE},
        Security::{DuplicateTokenEx, SecurityImpersonation, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_QUERY, TokenPrimary},
        System::{
            Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
            RemoteDesktop::ProcessIdToSessionId,
            Threading::{CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, CreateProcessWithTokenW, OpenProcess, OpenProcessToken, PROCESS_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, STARTUPINFOW},
        },
    };
    const MAXIMUM_ALLOWED: u32 = 0x0200_0000;
    use crate::wide;
    // SAFETY: plain Win32 calls; every handle opened here is closed, the buffers outlive the calls that use them.
    unsafe {
        let mut mine = 0u32;
        ProcessIdToSessionId(std::process::id(), &mut mine);
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_null() || snap as isize == -1 {
            return None;
        }
        let mut pe: PROCESSENTRY32W = std::mem::zeroed();
        pe.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut donors: Vec<(u8, u32)> = vec![]; // (rank, pid): sihost first; only this session's, another one is another user's
        let mut more = Process32FirstW(snap, &mut pe) != 0;
        while more {
            let len = pe.szExeFile.iter().position(|&c| c == 0).unwrap_or(pe.szExeFile.len());
            let rank = match String::from_utf16_lossy(&pe.szExeFile[..len]).to_lowercase().as_str() {
                "sihost.exe" => Some(0),
                "explorer.exe" => Some(1),
                _ => None,
            };
            let mut s = u32::MAX;
            if let Some(r) = rank
                && ProcessIdToSessionId(pe.th32ProcessID, &mut s) != 0
                && s == mine
            {
                donors.push((r, pe.th32ProcessID));
            }
            more = Process32NextW(snap, &mut pe) != 0;
        }
        CloseHandle(snap);
        donors.sort();
        let dir = std::env::var("USERPROFILE").map(|d| wide(&d)).unwrap_or_else(|_| vec![0]);
        for (_, pid) in donors {
            let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if p.is_null() {
                continue;
            }
            let (mut tok, mut prim): (HANDLE, HANDLE) = (std::ptr::null_mut(), std::ptr::null_mut());
            let got = OpenProcessToken(p, TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY, &mut tok) != 0;
            CloseHandle(p);
            if !got {
                continue;
            }
            let dup = DuplicateTokenEx(tok, MAXIMUM_ALLOWED, std::ptr::null(), SecurityImpersonation, TokenPrimary, &mut prim) != 0;
            CloseHandle(tok);
            if !dup {
                continue;
            }
            let mut si: STARTUPINFOW = std::mem::zeroed();
            si.cb = size_of::<STARTUPINFOW>() as u32;
            let mut pi: PROCESS_INFORMATION = std::mem::zeroed();
            let mut cmd = wide(cmdline);
            // the helper cmd.exe of a `start` line must not flash a console; a program with a console of its own makes one
            let flags = CREATE_UNICODE_ENVIRONMENT | if cmdline.contains("/c start") { CREATE_NO_WINDOW } else { 0 };
            let ok = CreateProcessWithTokenW(prim, 0, std::ptr::null(), cmd.as_mut_ptr(), flags, std::ptr::null(), dir.as_ptr(), &si, &mut pi) != 0;
            CloseHandle(prim);
            if ok {
                CloseHandle(pi.hThread);
                return Some(crate::proc::Started::own(pi.hProcess));
            }
        }
        None
    }
}

/// The shell's own "open" association: the last resort, and the normal way for `.msc` / `.cpl` / `.bat`.
fn shell_execute(target: &str) -> bool {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{UI::Shell::ShellExecuteW, UI::WindowsAndMessaging::SW_SHOWNORMAL};
    use crate::wide;
    let (verb, file) = (wide("open"), wide(target));
    unsafe { ShellExecuteW(null_mut(), verb.as_ptr(), file.as_ptr(), null(), null(), SW_SHOWNORMAL) as isize > 32 }
}

#[cfg(test)]
mod tests {
    use super::is_program;

    #[test]
    fn programs_are_told_from_shell_targets() {
        for p in ["wt.exe", "taskmgr.exe", r"C:\Windows\System32\taskmgr.exe", "devmgmt.msc", "powercfg.cpl"] {
            assert!(is_program(p), "{p} is a program");
        }
        // these go through explorer.exe like before: it hands them to the shell without needing to be the shell
        for p in ["shell:MyComputerFolder", "ms-settings:", "https://example.com", r"C:\Users", "app.lnk", "regedit"] {
            assert!(!is_program(p), "{p} is not a program");
        }
    }
}

#[cfg(test)]
mod system_properties_tests {
    use super::*;
    #[test] fn aliases_resolve_without_windows_cpl() {
        assert_eq!(system_properties_tab("sysdm.cpl",""),Some("computer"));
        assert_eq!(system_properties_tab("SYSDM.CPL,,3",""),Some("advanced"));
        assert_eq!(system_properties_tab("sysdm.cpl",",,4"),Some("protection"));
        assert_eq!(system_properties_tab("SystemPropertiesRemote.exe",""),Some("remote"));
        assert_eq!(system_properties_tab(r"D:\untrusted\sysdm.cpl",""),None);
        assert_eq!(system_properties_tab("appwiz.cpl",""),None);
    }
}

#[cfg(test)]
mod system_configuration_tests {
    use super::*;
    #[test]
    fn only_canonical_dxdiag_routes(){
        assert!(directx_diagnostics_target("dxdiag",""));
        assert!(directx_diagnostics_target("\"DXDIAG.EXE\"",""));
        assert!(is_program("dxdiag"));
        assert!(!directx_diagnostics_target("dxdiag","/t report.txt"));
        assert!(!directx_diagnostics_target("dxdiag.exe","/x report.xml"));
        assert!(!directx_diagnostics_target("dxdiag.exe.lnk",""));
        assert!(directx_diagnostics_target("  DXDIAG  ","  "));
        assert!(!directx_diagnostics_target(r"D:\other\dxdiag.exe",""));
        assert!(!directx_diagnostics_target(r".\dxdiag.exe",""));
        if let Some(root)=std::env::var_os("SystemRoot"){
            let p=std::path::PathBuf::from(root).join(r"System32\dxdiag.exe");
            assert!(directx_diagnostics_target(&p.to_string_lossy(),""));
        }
    }
    #[test]
    fn only_canonical_msconfig_routes() {
        assert!(system_configuration_target("msconfig", ""));
        assert!(system_configuration_target("\"MSCONFIG.EXE\"", ""));
        assert!(!system_configuration_target("msconfig", "/unknown"));
        assert!(!system_configuration_target(r"D:\other\msconfig.exe", ""));
        assert!(!system_configuration_target(r".\msconfig.exe", ""));
        assert!(!system_configuration_target("msconfig.com", ""));
        assert!(!system_configuration_target("msconfig/", ""));
        assert!(is_program("msconfig"));
        if let Some(root) = std::env::var_os("SystemRoot") {
            let path = std::path::PathBuf::from(root).join(r"System32\msconfig.exe");
            assert!(system_configuration_target(&path.to_string_lossy(), ""));
        }
    }
}
