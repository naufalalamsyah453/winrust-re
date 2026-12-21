//! System Configuration in the WinRust theme. Read-only service enumeration
//! and exact SCM configuration review; the first bounded native edit changes
//! only ordinary service startup type or the reviewed boot menu timeout.
//! No service starts/stops, disabling or boot entry/security policy mutation.
use std::{
    path::{Path, PathBuf, Component, Prefix},
    ptr::null,
    sync::mpsc::{self, Receiver, TryRecvError},
};
use winrust_common::{reg, wide};
use winrust_ui::{
    anim::now_ms,
    core::App,
    frame::{Button, Cx, Frame, Id, Mods},
    gfx::{Align, Canvas, Font, Rect},
    widgets::{button::{button, Kind}, caption, field, field_model::{Ev, TextField}, look},
    window::{Options, quit, run as run_window},
};
use windows_sys::Win32::{
    Foundation::{ERROR_MORE_DATA, GetLastError},
    System::Services::*,
    UI::WindowsAndMessaging::{GetSystemMetrics, SM_CLEANBOOT, SW_SHOWNORMAL},
};

const OVERVIEW: Id = 10;
const SERVICES: Id = 11;
const REFRESH: Id = 12;
const WINDOWS: Id = 13;
const STARTUP: Id = 14;
const CLOSE: Id = 15;
const SEARCH: Id = 20;
const PREV: Id = 22;
const NEXT: Id = 23;
const FILTER_FIRST: Id = 30;
const SERVICE_ROW_FIRST: Id = 100;
const DETAIL_BACK: Id = 200;
const DETAIL_REVIEW: Id = 201;
const DETAIL_ADMIN: Id = 202;
const REVIEW_CANCEL: Id = 203;
const REVIEW_APPLY: Id = 204;
const DETAIL_HINT_FIRST: Id = 220;
const BOOT_MENU: Id = 240;
const BOOT_BACK: Id = 241;
const BOOT_ADMIN: Id = 242;
const BOOT_REFRESH: Id = 243;
const BOOT_REVIEW: Id = 244;
const BOOT_CANCEL: Id = 245;
const BOOT_APPLY: Id = 246;
const BOOT_CHOICE: Id = 250;
const BOOT_CHOICES: [u32;5] = [5,10,15,30,60];
const PAGE: usize = 5;
const MAX_SERVICES: usize = 4096;
const MAX_PASSES: usize = 32;
const BUFFER_BYTES: usize = 256 * 1024;

fn boot_label(value: i32) -> &'static str {
    match value {
        0 => "Normal boot",
        1 => "Safe Mode",
        2 => "Safe Mode with networking",
        _ => "Unknown boot mode",
    }
}

fn current_boot() -> &'static str {
    boot_label(unsafe { GetSystemMetrics(SM_CLEANBOOT) })
}

fn state_label(state: u32) -> &'static str {
    match state {
        SERVICE_STOPPED => "Stopped",
        SERVICE_START_PENDING => "Starting",
        SERVICE_STOP_PENDING => "Stopping",
        SERVICE_RUNNING => "Running",
        SERVICE_CONTINUE_PENDING => "Resuming",
        SERVICE_PAUSE_PENDING => "Pausing",
        SERVICE_PAUSED => "Paused",
        _ => "Unknown",
    }
}

fn start_label(start: Option<u32>, delayed: Option<u32>) -> &'static str {
    match start {
        Some(0) => "Boot",
        Some(1) => "System",
        Some(2) if delayed == Some(1) => "Auto (delayed)",
        Some(2) => "Automatic",
        Some(3) => "Manual",
        Some(4) => "Disabled",
        _ => "Unavailable",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Service {
    name: String,
    display: String,
    state: &'static str,
    start: &'static str,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum StatusFilter {
    #[default]
    All,
    Running,
    Stopped,
    Other,
}

impl StatusFilter {
    const OPTIONS: [Self; 4] = [Self::All, Self::Running, Self::Stopped, Self::Other];

    fn label(self) -> &'static str {
        match self { Self::All => "All", Self::Running => "Running", Self::Stopped => "Stopped", Self::Other => "Other" }
    }

    fn hint(self) -> &'static str {
        match self {
            Self::All => "All service statuses",
            Self::Running => "Services currently running",
            Self::Stopped => "Services currently stopped",
            Self::Other => "Paused, starting, stopping, resuming, pausing or unknown status",
        }
    }

    fn matches(self, row: &Service) -> bool {
        match self {
            Self::All => true,
            Self::Running => row.state == "Running",
            Self::Stopped => row.state == "Stopped",
            Self::Other => !matches!(row.state, "Running" | "Stopped"),
        }
    }

    fn for_id(id: Id) -> Option<Self> {
        let index = id.checked_sub(FILTER_FIRST)?;
        Self::OPTIONS.get(usize::try_from(index).ok()?).copied()
    }
}

/// Shared geometry keeps the search and the four status controls on one row
/// at the supported minimum width, with the same right margin as the list.
fn service_controls(w: f32) -> (Rect, [Rect; 4]) {
    let filter_start = w - 354.0;
    (Rect::new(24.0, 156.0, filter_start - 36.0, 34.0),
        std::array::from_fn(|i| Rect::new(filter_start + i as f32 * 84.0, 156.0, 78.0, 34.0)))
}

#[derive(Default)]
struct Snapshot {
    rows: Vec<Service>,
    limited: bool,
}

/// Validate the embedded SCM string pointers against the initialized buffer.
fn buffer_text(buf: &[usize], p: *const u16) -> Option<String> {
    let base = buf.as_ptr() as usize;
    let len = std::mem::size_of_val(buf);
    let offset = (p as usize).checked_sub(base)?;
    if offset >= len || offset % std::mem::align_of::<u16>() != 0 {
        return None;
    }
    // SAFETY: initialized, aligned buffer; use its own pointer provenance.
    let words = unsafe {
        std::slice::from_raw_parts(buf.as_ptr().cast::<u8>().add(offset).cast::<u16>(), (len - offset) / 2)
    };
    let end = words.iter().position(|&w| w == 0)?;
    let text=String::from_utf16(&words[..end]).ok()?;
    reviewable(&text).then_some(text)
}

// Keep SCM ownership on the worker and close every acquired handle.
struct Handle(SC_HANDLE);
impl Drop for Handle {
    fn drop(&mut self) { unsafe { CloseServiceHandle(self.0); } }
}
fn last_scm_error(operation: &str) -> String {
    format!("{operation} (Windows error {}).", unsafe { GetLastError() })
}
fn open_service(name:&str, access:u32)->Result<(Handle,Handle),String>{
    if !reviewable(name)||name.is_empty()||name.contains(['\\','/','\0']){
        return Err("Invalid exact service name.".into())
    }
    let scm=unsafe{OpenSCManagerW(null(),null(),SC_MANAGER_CONNECT)};
    if scm.is_null(){return Err(last_scm_error("Cannot connect to Service Control Manager"))}
    let scm=Handle(scm);
    let service=unsafe{OpenServiceW(scm.0,wide(name).as_ptr(),access)};
    if service.is_null(){return Err(last_scm_error("Cannot open selected service"))}
    Ok((scm,Handle(service)))
}
fn reviewable(value:&str)->bool{
    !value.chars().any(|c|c.is_control()||matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}
fn buffer_words(buf:&[usize],p:*const u16)->Option<&[u16]>{
    let offset=(p as usize).checked_sub(buf.as_ptr() as usize)?;
    let length=std::mem::size_of_val(buf);
    if offset>=length||offset%std::mem::align_of::<u16>()!=0{return None}
    // SAFETY: the bounds and alignment refer to the initialized owned buffer.
    Some(unsafe{std::slice::from_raw_parts(buf.as_ptr().cast::<u8>().add(offset).cast::<u16>(),(length-offset)/2)})
}
fn strict_string(buf:&[usize],p:*const u16,optional:bool)->Option<String>{
    if p.is_null(){return optional.then(String::new)}
    let words=buffer_words(buf,p)?;
    let end=words.iter().position(|&w|w==0)?;
    let text=String::from_utf16(&words[..end]).ok()?;
    reviewable(&text).then_some(text)
}
fn strict_multi(buf:&[usize],p:*const u16)->Option<Vec<String>>{
    if p.is_null(){return Some(Vec::new())}
    let mut words=buffer_words(buf,p)?;
    let mut values=Vec::new();
    // A MULTI_SZ terminates with an empty string following the prior
    // item's terminator (the empty-list case is an empty string).
    loop{
        let end=words.iter().position(|&w|w==0)?;
        if end==0{return Some(values)}
        let text=String::from_utf16(&words[..end]).ok()?;
        if !reviewable(&text)||values.len()>=128{return None}
        values.push(text);
        words=words.get(end+1..)?;
    }
}

#[derive(Clone,Debug,PartialEq,Eq)]
struct ServiceStamp{
    name:String, display:String, service_type:u32, start:u32, error_control:u32,
    binary:String, group:String, tag:u32, dependencies:Vec<String>, account:String,
    delayed:Option<u32>, launch_protected:Option<u32>, triggers:Option<u32>,
}
#[derive(Clone,Debug,PartialEq,Eq)]
struct ServiceDetail{stamp:ServiceStamp,state:u32}
#[derive(Clone,Debug,PartialEq,Eq)]
struct ServiceEdit{before:ServiceDetail,after:u32,exe:PathBuf}

fn config_u32(handle:&Handle,level:u32)->Option<u32>{
    let mut data=0u32;
    let mut needed=0u32;
    let ok=unsafe{QueryServiceConfig2W(handle.0,level,(&mut data as *mut u32).cast(),4,&mut needed)};
    (ok!=0&&needed<=4).then_some(data)
}
fn trigger_count(handle:&Handle)->Option<u32>{
    // Only inspect the fixed header, not provider-owned nested trigger
    // pointers. Unknown or nonempty trigger catalogs remain read-only.
    const TRIGGER_BYTES:usize=8192;
    let mut buf=vec![0usize;TRIGGER_BYTES/std::mem::size_of::<usize>()];
    let mut needed=0u32;
    let ok=unsafe{QueryServiceConfig2W(handle.0,SERVICE_CONFIG_TRIGGER_INFO,buf.as_mut_ptr().cast(),TRIGGER_BYTES as u32,&mut needed)};
    if ok==0||needed as usize>TRIGGER_BYTES{return None}
    Some(unsafe{(&*buf.as_ptr().cast::<SERVICE_TRIGGER_INFO>()).cTriggers})
}
fn read_detail(handle:&Handle,name:&str)->Result<ServiceDetail,String>{
    // QueryServiceConfigW documents an 8 KiB maximum. All pointers are
    // interpreted within this aligned, initialized buffer, never dereferenced
    // as provider-controlled arbitrary pointers.
    const CONFIG_BYTES:usize=8192;
    let mut buf=vec![0usize;CONFIG_BYTES/std::mem::size_of::<usize>()];
    let mut needed=0u32;
    if unsafe{QueryServiceConfigW(handle.0,buf.as_mut_ptr().cast(),CONFIG_BYTES as u32,&mut needed)}==0{
        return Err(last_scm_error("Cannot query service configuration"))
    }
    if needed as usize>CONFIG_BYTES{return Err("Invalid service configuration size.".into())}
    let q=unsafe{&*buf.as_ptr().cast::<QUERY_SERVICE_CONFIGW>()};
    let display=strict_string(&buf,q.lpDisplayName,false).filter(|s|!s.is_empty()).ok_or("Invalid exact service display name.")?;
    let binary=strict_string(&buf,q.lpBinaryPathName,false).filter(|s|!s.is_empty()).ok_or("Invalid service executable path.")?;
    let group=strict_string(&buf,q.lpLoadOrderGroup,true).ok_or("Invalid service load group.")?;
    let dependencies=strict_multi(&buf,q.lpDependencies).ok_or("Invalid service dependency list.")?;
    let account=strict_string(&buf,q.lpServiceStartName,false).filter(|s|!s.is_empty()).ok_or("Invalid service account.")?;
    let delayed=config_u32(handle,SERVICE_CONFIG_DELAYED_AUTO_START_INFO).filter(|n|*n<=1);
    let launch_protected=config_u32(handle,SERVICE_CONFIG_LAUNCH_PROTECTED);
    let triggers=trigger_count(handle);
    let mut status:SERVICE_STATUS_PROCESS=unsafe{std::mem::zeroed()};
    let mut bytes=0;
    if unsafe{QueryServiceStatusEx(handle.0,SC_STATUS_PROCESS_INFO,(&mut status as *mut SERVICE_STATUS_PROCESS).cast(),std::mem::size_of_val(&status) as u32,&mut bytes)}==0{
        return Err(last_scm_error("Cannot query current service status"))
    }
    if status.dwServiceType!=q.dwServiceType{return Err("Service type changed during query. Refresh again.".into())}
    Ok(ServiceDetail{stamp:ServiceStamp{name:name.to_owned(),display,service_type:q.dwServiceType,start:q.dwStartType,error_control:q.dwErrorControl,binary,group,tag:q.dwTagId,dependencies,account,delayed,launch_protected,triggers},state:status.dwCurrentState})
}
fn query_selected(row:&Service)->Result<ServiceDetail,String>{
    let (_scm,handle)=open_service(&row.name,SERVICE_QUERY_CONFIG|SERVICE_QUERY_STATUS)?;
    let detail=read_detail(&handle,&row.name)?;
    // The overview is only a snapshot; require a fresh scan if the named
    // service's visible configuration has changed since the user selected it.
    if detail.stamp.display!=row.display||start_label(Some(detail.stamp.start),detail.stamp.delayed)!=row.start{
        return Err("The service name or startup type changed since the scan. Refresh and select it again.".into())
    }
    Ok(detail)
}
fn exact_executable(binary:&str)->Option<PathBuf>{
    // A deliberately narrow first increment: no command-line arguments,
    // environment expansion, relative or UNC paths, path aliases or scripts.
    let text=if let Some(quoted)=binary.strip_prefix('"'){quoted.strip_suffix('"')?}
        else{if binary.chars().any(char::is_whitespace){return None}binary};
    if text.trim()!=text||text.contains(['"','%','\0'])||!reviewable(text){return None}
    let path=PathBuf::from(text);
    if !matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)|Prefix::VerbatimDisk(_)))
        ||!path.is_absolute()||path.components().any(|c|matches!(c,Component::ParentDir|Component::CurDir))||!path.extension().and_then(|s|s.to_str()).is_some_and(|s|s.eq_ignore_ascii_case("exe")){
        return None
    }
    Some(path)
}
fn fixed_path(path:&Path)->bool{
    let Some(Component::Prefix(prefix))=path.components().next()else{return false};
    let letter=match prefix.kind(){Prefix::Disk(letter)|Prefix::VerbatimDisk(letter)=>letter,_=>return false};
    if !letter.is_ascii_alphabetic(){return false}
    let root=wide(&format!("{}:\\",letter as char));
    unsafe{windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(root.as_ptr())==3}
}
fn outside_windows_exe(binary:&str)->Result<PathBuf,String>{
    use windows_sys::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
    let path=exact_executable(binary).ok_or("Only an exact local executable path without arguments is supported.")?;
    if !fixed_path(&path){return Err("Only local fixed-drive service executable paths are supported.".into())}
    let mut buf=[0u16;1024];
    let n=unsafe{GetSystemWindowsDirectoryW(buf.as_mut_ptr(),buf.len() as u32)} as usize;
    if n==0||n>=buf.len(){return Err("Cannot verify the Windows directory.".into())}
    let root=std::fs::canonicalize(PathBuf::from(String::from_utf16(&buf[..n]).map_err(|_|"Invalid Windows directory.")?))
        .map_err(|_|"Cannot resolve the Windows directory.")?;
    let exe=std::fs::canonicalize(&path).map_err(|_|"Cannot resolve the service executable.")?;
    if !exe.is_file()||!fixed_path(&exe){
        return Err("Only ordinary local service executables are supported.".into())
    }
    // Windows path comparisons are conservatively case-insensitive here.
    let root=root.to_str().ok_or("Unreviewable Windows directory.")?.to_lowercase();
    if exe.ancestors().any(|p|p.to_str().is_none_or(|s|s.to_lowercase()==root)){
        return Err("Windows directory services are not editable in this increment.".into())
    }
    Ok(exe)
}
fn next_start(detail:&ServiceDetail)->Result<u32,String>{
    let s=&detail.stamp;
    if s.service_type!=SERVICE_WIN32_OWN_PROCESS||!matches!(s.error_control,SERVICE_ERROR_IGNORE|SERVICE_ERROR_NORMAL)
        ||!s.group.is_empty()||s.tag!=0||!s.dependencies.is_empty()||s.delayed!=Some(0)||s.launch_protected!=Some(0)||s.triggers!=Some(0){
        return Err("Only ordinary unprotected own-process services without configured dependencies, triggers, delayed start or critical error handling are editable.".into())
    }
    if !matches!(detail.state,SERVICE_STOPPED|SERVICE_RUNNING){return Err("Wait for the service to finish its current state transition.".into())}
    match s.start{
        SERVICE_DEMAND_START=>Ok(SERVICE_AUTO_START),
        SERVICE_AUTO_START|SERVICE_DISABLED=>Ok(SERVICE_DEMAND_START),
        _=>Err("Boot, system and unknown startup types are not editable.".into())
    }
}
fn build_edit(detail:&ServiceDetail)->Result<ServiceEdit,String>{
    let after=next_start(detail)?;
    let exe=outside_windows_exe(&detail.stamp.binary)?;
    Ok(ServiceEdit{before:detail.clone(),after,exe})
}
/// Share the same preflight, stale-state guard and SCM readback with Administration.
pub(crate) struct StartupReview(ServiceEdit);

pub(crate) fn review_startup(name: &str, display: &str) -> Result<StartupReview, String> {
    if name.is_empty() || !reviewable(name) { return Err("Invalid service name.".into()) }
    let (_scm, handle) = open_service(name, SERVICE_QUERY_CONFIG | SERVICE_QUERY_STATUS)?;
    let current = read_detail(&handle, name)?;
    if current.stamp.display != display {
        return Err("The service changed. Refresh the list before editing.".into())
    }
    build_edit(&current).map(StartupReview)
}

impl StartupReview {
    pub(crate) fn summary(&self) -> String {
        let s = &self.0.before.stamp;
        format!("{}: {} → {}. Running state stays unchanged.", s.name,
            start_label(Some(s.start), s.delayed), start_label(Some(self.0.after), Some(0)))
    }
    pub(crate) fn apply(self) -> Result<(), String> {
        apply_edit(&self.0).map(|_| ())
    }
}
fn changed_stamp(before:&ServiceStamp,after:u32)->ServiceStamp{
    let mut expected=before.clone();
    expected.start=after;
    expected
}
fn apply_edit(edit:&ServiceEdit)->Result<ServiceDetail,String>{
    // Explicit elevation is requested by the UI; no registry writing, service
    // stop/start, executable/account change, or automatic elevated mutation.
    if !winrust_common::proc::elevated(){return Err("Administrator rights are required.".into())}
    let (_scm,handle)=open_service(&edit.before.stamp.name,SERVICE_QUERY_CONFIG|SERVICE_QUERY_STATUS|SERVICE_CHANGE_CONFIG)?;
    let current=read_detail(&handle,&edit.before.stamp.name)?;
    if current!=edit.before||build_edit(&current)?!=*edit{return Err("The reviewed service configuration or status changed. Nothing modified.".into())}
    // SCM provides no atomic compare-and-swap on configuration. Preserve all
    // other fields using SERVICE_NO_CHANGE and null optional pointers.
    let ok=unsafe{ChangeServiceConfigW(handle.0,SERVICE_NO_CHANGE,edit.after,SERVICE_NO_CHANGE,
        null(),null(),std::ptr::null_mut(),null(),null(),null(),null())};
    if ok==0{return Err(last_scm_error("Startup change was refused"))}
    let actual=read_detail(&handle,&edit.before.stamp.name).map_err(|e|format!("The change was requested, but readback failed. Refresh and inspect the service; no automatic retry. {e}"))?;
    if actual.stamp!=changed_stamp(&edit.before.stamp,edit.after){
        return Err("Windows returned success but the queried service configuration does not match the reviewed change. Refresh and inspect; no rollback or retry.".into())
    }
    Ok(actual)
}
fn open_admin(hwnd:isize)->bool{
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    let Ok(exe)=std::env::current_exe()else{return false};
    let Some(exe)=exe.to_str()else{return false};
    // Relaunch only the overview. No service name, operation or other
    // mutation is passed through the elevation request.
    unsafe{ShellExecuteW(hwnd as _,wide("runas").as_ptr(),wide(exe).as_ptr(),wide("--system-configuration").as_ptr(),null(),SW_SHOWNORMAL) as isize>32}
}

// BCDEdit exposes a supported timeout operation. Never construct a command
// line from user text or modify a loader, default entry, security, or boot mode.
#[derive(Clone,Debug,PartialEq,Eq)]
struct BootMenu { timeout:u32, default_id:String, other_lines:Vec<String> }
const BOOT_MANAGER:&str="{9dea862c-5cdd-4e70-acc1-f32b344d4795}";
fn guid_text(value:&str)->bool{
    let b=value.as_bytes();
    b.len()==38&&b[0]==b'{'&&b[37]==b'}'&&b[1..37].iter().enumerate().all(|(i,v)|
        if matches!(i,8|13|18|23){*v==b'-'}else{v.is_ascii_hexdigit()})
}
fn parse_boot_menu(output:&[u8])->Result<BootMenu,String>{
    if output.len()>65536{return Err("Boot manager output is too large.".into())}
    // Unknown/localized output is not guessed. English field names and exact
    // identifiers are necessary for a verified timeout-only edit.
    let text=std::str::from_utf8(output).map_err(|_|"Unrecognized boot manager output.")?;
    if !text.is_ascii()||text.chars().any(|c|c.is_control()&&!matches!(c,'\r'|'\n'|'\t')){
        return Err("Boot manager output is not a supported review format.".into())
    }
    let mut identifier=None;let mut default_id=None;let mut timeout=None;let mut other_lines=Vec::new();
    for line in text.lines().map(str::trim).filter(|s|!s.is_empty()){
        let (key,value)=line.split_once(char::is_whitespace).map(|(a,b)|(a,b.trim())).unwrap_or((line,""));
        match key{
            "identifier"=>{if identifier.replace(value).is_some(){return Err("Ambiguous boot manager identifier.".into())}},
            "default"=>{if default_id.replace(value.to_ascii_lowercase()).is_some(){return Err("Ambiguous default boot entry.".into())}},
            "timeout"=>{
                let value=value.parse::<u32>().ok().filter(|v|*v<=9999).ok_or("Unrecognized boot menu timeout.")?;
                if timeout.replace(value).is_some(){return Err("Ambiguous boot menu timeout.".into())}
                continue
            },
            _=>{}
        }
        other_lines.push(line.to_owned());
    }
    if !identifier.is_some_and(|id|id.eq_ignore_ascii_case(BOOT_MANAGER)){
        return Err("The Windows boot manager identity could not be verified.".into())
    }
    let default_id=default_id.filter(|id|guid_text(id)).ok_or("The default boot entry could not be verified.")?;
    Ok(BootMenu{timeout:timeout.ok_or("The boot menu timeout is unavailable.")?,default_id,other_lines})
}
fn bcdedit(args:&[&str])->Result<Vec<u8>,String>{
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
    if !winrust_common::proc::elevated(){return Err("Administrator rights are required.".into())}
    let mut buf=[0u16;1024];
    let n=unsafe{GetSystemWindowsDirectoryW(buf.as_mut_ptr(),buf.len() as u32)} as usize;
    if n==0||n>=buf.len(){return Err("Cannot verify the Windows directory.".into())}
    let root=PathBuf::from(String::from_utf16(&buf[..n]).map_err(|_|"Invalid Windows directory.")?);
    let exe=root.join("System32").join("bcdedit.exe");
    let out=std::process::Command::new(exe).args(args).creation_flags(0x08000000).output()
        .map_err(|e|format!("Could not run Windows boot configuration: {e}"))?;
    if !out.status.success(){return Err("Windows refused the boot configuration request. Inspect the system configuration; no retry.".into())}
    Ok(out.stdout)
}
fn query_boot_menu()->Result<BootMenu,String>{parse_boot_menu(&bcdedit(&["/enum","{bootmgr}","/v"])? )}
fn boot_edit_matches(before:&BootMenu,after:&BootMenu,target:u32)->bool{
    BOOT_CHOICES.contains(&target)&&before.timeout!=target&&after.timeout==target&&before.default_id==after.default_id&&before.other_lines==after.other_lines
}
fn apply_boot_menu(before:&BootMenu,target:u32)->Result<BootMenu,String>{
    if !BOOT_CHOICES.contains(&target)||before.timeout==target{return Err("No supported timeout change is selected.".into())}
    if query_boot_menu()?!=*before{return Err("Boot manager settings changed. Nothing modified; review again.".into())}
    let value=target.to_string();
    bcdedit(&["/timeout",&value])?;
    let after=query_boot_menu().map_err(|e|format!("Timeout requested but readback failed. Inspect Windows configuration; no retry. {e}"))?;
    if !boot_edit_matches(before,&after,target){return Err("Boot manager readback differs. Inspect Windows configuration; no rollback or retry.".into())}
    Ok(after)
}

fn scan_services() -> Result<Snapshot, String> {
    // SAFETY: local SCM, read-only enumeration rights. Close on every exit.
    let scm = unsafe { OpenSCManagerW(null(), null(), SC_MANAGER_ENUMERATE_SERVICE) };
    if scm.is_null() {
        return Err(format!("Cannot open Service Control Manager (Windows error {}).", unsafe { GetLastError() }));
    }
    let scm = Handle(scm);
    let mut result = Snapshot::default();
    let mut resume = 0u32;
    let mut known = std::collections::HashSet::new();
    let mut buf = vec![0usize; BUFFER_BYTES / std::mem::size_of::<usize>()];
    for _ in 0..MAX_PASSES {
        buf.fill(0);
        let before = resume;
        let (mut needed, mut count) = (0u32, 0u32);
        // SAFETY: aligned initialized buffer, exact size and valid out-pointers.
        // ERROR_MORE_DATA can still return valid rows and a resume handle.
        let ok = unsafe {
            EnumServicesStatusExW(scm.0, SC_ENUM_PROCESS_INFO, SERVICE_WIN32_OWN_PROCESS | SERVICE_WIN32_SHARE_PROCESS, SERVICE_STATE_ALL,
                buf.as_mut_ptr().cast(), BUFFER_BYTES as u32, &mut needed, &mut count, &mut resume, null())
        };
        let error = if ok == 0 { unsafe { GetLastError() } } else { 0 };
        if ok == 0 && error != ERROR_MORE_DATA {
            return Err(format!("Service enumeration failed (Windows error {error})."));
        }
        if count as usize > BUFFER_BYTES / std::mem::size_of::<ENUM_SERVICE_STATUS_PROCESSW>() {
            return Err("Invalid service enumeration result.".into());
        }
        // SAFETY: count checked against allocation; Windows initialized these
        // records. Embedded UTF-16 pointers are separately bounds-checked.
        let entries = unsafe {
            std::slice::from_raw_parts(buf.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>(), count as usize)
        };
        for entry in entries {
            let name = buffer_text(&buf, entry.lpServiceName).ok_or("Invalid service name in enumeration.")?;
            let display = buffer_text(&buf, entry.lpDisplayName).ok_or("Invalid display name in enumeration.")?;
            if name.is_empty() || name.contains(['\\', '/', '\0']) {
                return Err("Invalid service identity.".into());
            }
            if !known.insert(name.to_lowercase()) { continue; }
            if result.rows.len() == MAX_SERVICES {
                result.limited = true;
                break;
            }
            let key = format!(r"HKLM\SYSTEM\CurrentControlSet\Services\{name}");
            result.rows.push(Service {
                name, display,
                state: state_label(entry.ServiceStatusProcess.dwCurrentState),
                start: start_label(reg::get_dword(&key, "Start"), reg::get_dword(&key, "DelayedAutoStart")),
            });
        }
        if ok != 0 || result.limited {
            result.rows.sort_by_cached_key(|s| (s.display.to_lowercase(), s.name.to_lowercase()));
            return Ok(result);
        }
        if count == 0 || resume == 0 || resume == before {
            return Err("Service enumeration made no progress. Try refreshing.".into());
        }
    }
    result.limited = true;
    result.rows.sort_by_cached_key(|s| (s.display.to_lowercase(), s.name.to_lowercase()));
    Ok(result)
}

fn matches_query(row: &Service, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    row.name.to_lowercase().contains(&query) || row.display.to_lowercase().contains(&query)
}

fn start_startup() -> bool {
    let Some(exe) = std::env::var_os("ProgramFiles").map(PathBuf::from)
        .map(|path| path.join(r"rtaskmgr\rtaskmgr-win32.exe")) else { return false };
    exe.is_file() && winrust_common::proc::spawn_as_user(&exe, &["--startup".into()]).is_ok()
}

fn open_windows(hwnd: isize) -> bool {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    // Ask Windows for its system directory rather than trusting a process
    // environment variable for the executable of an explicit fallback.
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    let mut buffer = [0u16; 1024];
    let n = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    if n == 0 || n >= buffer.len() { return false; }
    let Ok(root) = String::from_utf16(&buffer[..n]) else { return false };
    let exe = PathBuf::from(root).join("msconfig.exe");
    if !exe.is_file() { return false; }
    // Explicit user action, exact executable, Windows still owns any UAC.
    unsafe {
        ShellExecuteW(hwnd as _, wide("open").as_ptr(), wide(&exe.to_string_lossy()).as_ptr(),
            null(), null(), SW_SHOWNORMAL) as isize > 32
    }
}

struct LoadedDetail{detail:ServiceDetail,edit:Result<ServiceEdit,String>}
impl LoadedDetail{
    fn new(detail:ServiceDetail)->Self{let edit=build_edit(&detail);Self{detail,edit}}
}
struct Config {
    services: bool,
    admin:bool,
    detail:Option<LoadedDetail>,
    detail_pending:Option<Receiver<Result<LoadedDetail,String>>>,
    review:Option<ServiceEdit>,
    review_fitted:bool,
    apply_pending:Option<Receiver<Result<ServiceDetail,String>>>,
    notice:String,
    boot: &'static str,
    boot_open:bool,
    boot_data:Option<BootMenu>,
    boot_target:Option<u32>,
    boot_review:bool,
    boot_fitted:bool,
    boot_writing:bool,
    boot_pending:Option<Receiver<Result<BootMenu,String>>>,
    boot_notice:String,
    snapshot: Option<Snapshot>,
    pending: Option<Receiver<Result<Snapshot, String>>>,
    error: String,
    search: TextField,
    filter: StatusFilter,
    page: usize,
}

impl Config {
    fn new() -> Self { let mut config=Self::with_boot(current_boot());config.admin=winrust_common::proc::elevated();config }

    fn with_boot(boot: &'static str) -> Self {
        Self { services: false, admin:false,detail:None,detail_pending:None,review:None,review_fitted:false,apply_pending:None,notice:String::new(),boot,boot_open:false,boot_data:None,boot_target:None,boot_review:false,boot_fitted:false,boot_writing:false,boot_pending:None,boot_notice:String::new(), snapshot: None, pending: None,
            error: String::new(), search: TextField::default(), filter: StatusFilter::All, page: 0 }
    }

    fn scan(&mut self, cx: &mut Cx) {
        if self.pending.is_some()||self.detail_pending.is_some()||self.apply_pending.is_some() { return; }
        self.snapshot = None;
        self.error.clear();
        self.page = 0;
        let (tx, rx) = mpsc::channel();
        match std::thread::Builder::new().name("winrust-scm-read".into()).spawn(move || {
            let _ = tx.send(scan_services());
        }) {
            Ok(_) => { self.pending = Some(rx); cx.wake_in(75); }
            Err(e) => self.error = format!("Could not start service scan: {e}"),
        }
    }

    fn filtered(&self) -> Vec<&Service> {
        self.snapshot.as_ref().map(|s| s.rows.iter().filter(|r| self.filter.matches(r) && matches_query(r, &self.search.text)).collect()).unwrap_or_default()
    }

    fn selected_row(&self,id:Id)->Option<Service>{
        let offset=usize::try_from(id.checked_sub(SERVICE_ROW_FIRST)?).ok()?;
        if offset>=PAGE||!self.services||self.pending.is_some()||self.detail_pending.is_some()||self.apply_pending.is_some(){return None}
        let rows=self.filtered();
        let page=self.page.min(rows.len().div_ceil(PAGE).max(1)-1);
        rows.get(page*PAGE+offset).map(|row|(**row).clone())
    }
    fn load_detail(&mut self,row:Service,cx:&mut Cx){
        if self.detail_pending.is_some()||self.apply_pending.is_some(){return}
        self.notice.clear();self.detail=None;self.review=None;self.review_fitted=false;
        let (tx,rx)=mpsc::channel();
        match std::thread::Builder::new().name("winrust-scm-detail".into()).spawn(move||{
            let result=query_selected(&row).map(LoadedDetail::new);
            let _=tx.send(result);
        }){
            Ok(_)=>{self.detail_pending=Some(rx);cx.wake_in(75);}
            Err(e)=>self.notice=format!("Could not start service detail query: {e}"),
        }
    }
    fn start_review(&mut self,cx:&mut Cx){
        if !self.admin||self.apply_pending.is_some(){return}
        if let Some(Ok(edit))=self.detail.as_ref().map(|d|&d.edit){
            self.review=Some(edit.clone());self.review_fitted=false;cx.focus(REVIEW_CANCEL);
        }
    }
    fn cancel_review(&mut self,cx:&mut Cx){
        self.review=None;self.review_fitted=false;cx.focus(DETAIL_REVIEW);cx.invalidate();
    }
    fn confirm_review(&mut self,cx:&mut Cx){
        if !self.admin||!self.review_fitted||self.apply_pending.is_some(){return}
        let Some(edit)=self.review.take()else{return};
        // Even an internally injected/stale click cannot apply an operation
        // which is no longer the loaded, exact reviewed proposal.
        if self.detail.as_ref().and_then(|d|d.edit.as_ref().ok())!=Some(&edit){self.notice="The service review expired. Select the service again.".into();self.detail=None;self.review_fitted=false;return}
        self.review_fitted=false;
        let (tx,rx)=mpsc::channel();
        match std::thread::Builder::new().name("winrust-scm-change".into()).spawn(move||{
            let _=tx.send(apply_edit(&edit));
        }){
            Ok(_)=>{self.apply_pending=Some(rx);cx.wake_in(75);}
            Err(e)=>{self.notice=format!("Could not start the startup change: {e}");self.detail=None;self.scan(cx);}
        }
    }
    fn detail_page(&self,c:&mut Canvas<'_>,f:&mut Frame<'_>,w:f32,h:f32){
        let Some(loaded)=&self.detail else{return};
        let detail=&loaded.detail;
        let stamp=&detail.stamp;
        c.text_fit(&stamp.display,Rect::new(24.0,55.0,w-48.0,32.0),Font::new(21.0,600),look::T1,Align::Start);
        let summary=format!("{} · {}",stamp.name,state_label(detail.state));
        let summary_rect=Rect::new(24.0,87.0,w-48.0,26.0);
        f.item(DETAIL_HINT_FIRST,summary_rect);f.tip(summary.clone());
        c.text_fit(&summary,summary_rect,look::BODY,look::T2,Align::Start);
        c.fill(Rect::new(20.0,125.0,w-40.0,270.0),12.0,look::CARD);
        let dependencies=if stamp.dependencies.is_empty(){"None".into()}else{stamp.dependencies.join(", ")};
        let group=if stamp.group.is_empty(){"None"}else{&stamp.group};
        let protection=match stamp.launch_protected{Some(0)=>"Not launch-protected",Some(_)=>"Launch-protected",None=>"Protection unavailable"};
        let triggers=stamp.triggers.map(|n|format!("{n} trigger(s)")).unwrap_or_else(||"Triggers unavailable".into());
        let fields=[("Startup type",start_label(Some(stamp.start),stamp.delayed).to_owned()),("Service executable",stamp.binary.clone()),
            ("Service account",stamp.account.clone()),("Dependencies",dependencies),("Load-order group",group.to_owned()),("Protection / triggers",format!("{protection} · {triggers}"))];
        for(i,(label,value))in fields.iter().enumerate(){
            let y=133.0+i as f32*42.0;
            let area=Rect::new(32.0,y,w-64.0,38.0);
            f.item(DETAIL_HINT_FIRST+1+i as Id,area);f.tip(format!("{label}: {value}"));
            c.text_fit(label,Rect::new(36.0,y,144.0,38.0),look::BODY,look::T2,Align::Start);
            c.text_fit(value,Rect::new(188.0,y,w-224.0,38.0),look::BODY,look::T1,Align::Start);
        }
        match &loaded.edit{
            Ok(edit)=>{
                c.text_fit(&format!("Available change: {} to {}",start_label(Some(stamp.start),stamp.delayed),start_label(Some(edit.after),Some(0))),Rect::new(24.0,407.0,w-48.0,26.0),look::BODY,look::T1,Align::Start);
                c.text_fit(if self.admin{"Changes startup behavior only; does not start or stop the service."}else{"Administrator rights required. Reopen and review the service after consent."},Rect::new(24.0,437.0,w-48.0,24.0),look::BODY,look::T2,Align::Start);
                if self.admin{button(c,f,DETAIL_REVIEW,Rect::new(w-208.0,h-48.0,184.0,32.0),"Review startup change",Kind::Accent);}
                else{button(c,f,DETAIL_ADMIN,Rect::new(w-180.0,h-48.0,156.0,32.0),"Run as admin",Kind::Quiet);}
            }
            Err(reason)=>{
                let area=Rect::new(24.0,407.0,w-48.0,48.0);
                f.item(DETAIL_HINT_FIRST+8,area);f.tip(reason.clone());
                c.text_fit(reason,area,look::BODY,look::T2,Align::Start);
            }
        }
        button(c,f,DETAIL_BACK,Rect::new(24.0,h-48.0,112.0,32.0),"Back",Kind::Quiet);
    }
    fn review_page(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>,w:f32,h:f32){
        let Some(edit)=&self.review else{return};
        let stamp=&edit.before.stamp;
        c.text_fit("Review service startup change",Rect::new(24.0,55.0,w-48.0,34.0),Font::new(21.0,600),look::T1,Align::Start);
        let startup=format!("{}  →  {}",start_label(Some(stamp.start),stamp.delayed),start_label(Some(edit.after),Some(0)));
        let resolved=edit.exe.display().to_string();
        let fields=[("Exact service name",stamp.name.as_str()),("Display name",stamp.display.as_str()),("Current state",state_label(edit.before.state)),("Startup setting",startup.as_str()),("Configured executable",stamp.binary.as_str()),("Resolved executable",resolved.as_str()),("Service account",stamp.account.as_str())];
        let value_font=Font::new(13.0,400);
        let warning="Service startup may change on a later boot or start. The current process is not stopped.";
        let check="Rechecks the reviewed service configuration immediately before saving.";
        self.review_fitted=self.admin&&w>=700.0&&h>=562.0&&fields.iter().all(|(_,value)|c.measure(value,value_font)<=w-224.0)&&c.measure(warning,look::BODY)<=w-48.0&&c.measure(check,look::BODY)<=w-48.0;
        c.fill(Rect::new(20.0,103.0,w-40.0,315.0),12.0,look::CARD);
        for(i,(label,value))in fields.iter().enumerate(){
            let y=113.0+i as f32*42.0;
            c.text_fit(label,Rect::new(36.0,y,144.0,38.0),look::BODY,look::T2,Align::Start);
            c.text_fit(value,Rect::new(188.0,y,w-224.0,38.0),value_font,look::T1,Align::Start);
        }
        c.text_fit(warning,Rect::new(24.0,430.0,w-48.0,24.0),look::BODY,look::T2,Align::Start);
        c.text_fit(if self.review_fitted{check}else{"Review does not fit or access is unavailable. Enlarge the window or cancel."},Rect::new(24.0,458.0,w-48.0,24.0),look::BODY,look::T2,Align::Start);
        button(c,f,REVIEW_CANCEL,Rect::new(24.0,h-48.0,112.0,32.0),"Cancel",Kind::Quiet);
        if self.review_fitted{button(c,f,REVIEW_APPLY,Rect::new(w-194.0,h-48.0,170.0,32.0),"Apply startup change",Kind::Accent);}
    }
    fn boot_query(&mut self,cx:&mut Cx){
        if !self.admin||self.boot_pending.is_some(){return}
        self.boot_data=None;self.boot_target=None;self.boot_review=false;self.boot_fitted=false;self.boot_notice.clear();
        let (tx,rx)=mpsc::channel();
        match std::thread::Builder::new().name("winrust-bcd-read".into()).spawn(move||{let _=tx.send(query_boot_menu());}){
            Ok(_)=>{self.boot_pending=Some(rx);cx.wake_in(75);}
            Err(e)=>self.boot_notice=format!("Could not read boot manager: {e}"),
        }
    }
    fn boot_apply(&mut self,cx:&mut Cx){
        if !self.admin||!self.boot_open||!self.boot_review||!self.boot_fitted||self.boot_pending.is_some(){return}
        let (Some(data),Some(target))=(self.boot_data.clone(),self.boot_target)else{return};
        if !BOOT_CHOICES.contains(&target)||target==data.timeout{return}
        self.boot_review=false;self.boot_fitted=false;self.boot_data=None;self.boot_target=None;
        let (tx,rx)=mpsc::channel();
        match std::thread::Builder::new().name("winrust-bcd-timeout".into()).spawn(move||{let _=tx.send(apply_boot_menu(&data,target));}){
            Ok(_)=>{self.boot_writing=true;self.boot_pending=Some(rx);cx.wake_in(75);}
            Err(e)=>self.boot_notice=format!("Could not request timeout change: {e}"),
        }
    }
    fn boot_page(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>,w:f32,h:f32){
        self.boot_fitted=false;
        c.text_fit(if self.boot_review{"Review boot menu timeout"}else{"Boot menu timeout"},Rect::new(24.0,55.0,w-48.0,34.0),Font::new(21.0,600),look::T1,Align::Start);
        if self.boot_pending.is_some(){
            c.text_fit(if self.boot_writing{"Saving and verifying the timeout…"}else{"Reading Windows boot manager…"},Rect::new(24.0,115.0,w-48.0,32.0),look::BODY,look::T1,Align::Start);
            return
        }
        if !self.admin{
            c.text_fit("Administrator consent is required to inspect boot configuration.",Rect::new(24.0,115.0,w-48.0,32.0),look::BODY,look::T2,Align::Start);
            button(c,f,BOOT_ADMIN,Rect::new(24.0,160.0,150.0,32.0),"Run as admin",Kind::Quiet);
        }else if let Some(data)=&self.boot_data{
            let timeout=format!("{} seconds",data.timeout);
            let manager=BOOT_MANAGER;let default=data.default_id.as_str();
            c.fill(Rect::new(20.0,105.0,w-40.0,145.0),12.0,look::CARD);
            for (i,(label,value)) in [("Boot manager",manager),("Default entry",default),("Current timeout",timeout.as_str())].into_iter().enumerate(){
                let y=115.0+i as f32*42.0;
                c.text_fit(label,Rect::new(36.0,y,144.0,38.0),look::BODY,look::T2,Align::Start);
                c.text_fit(value,Rect::new(188.0,y,w-224.0,38.0),look::BODY,look::T1,Align::Start);
            }
            if self.boot_review{
                let new_value=format!("{} seconds",self.boot_target.unwrap_or(0));
                c.text_fit(&format!("Change timeout to {new_value}"),Rect::new(24.0,270.0,w-48.0,32.0),Font::new(18.0,600),look::T1,Align::Start);
                let warning="Changes boot menu wait time only. No restart or boot entry change.";
                c.text_fit(warning,Rect::new(24.0,310.0,w-48.0,28.0),look::BODY,look::T2,Align::Start);
                c.text_fit("Cancel if you do not intend to change the Windows boot setting.",Rect::new(24.0,342.0,w-48.0,28.0),look::BODY,look::T2,Align::Start);
                self.boot_fitted=w>=700.0&&h>=562.0&&[manager,default,&timeout].iter().all(|s|c.measure(s,look::BODY)<=w-224.0)&&c.measure(warning,look::BODY)<=w-48.0;
                button(c,f,BOOT_CANCEL,Rect::new(24.0,h-48.0,112.0,32.0),"Cancel",Kind::Quiet);
                if self.boot_fitted{button(c,f,BOOT_APPLY,Rect::new(w-184.0,h-48.0,160.0,32.0),"Apply timeout",Kind::Accent);}
                return
            }
            c.text_fit("Choose the next boot menu wait time",Rect::new(24.0,270.0,w-48.0,30.0),look::BODY,look::T1,Align::Start);
            for (i,value) in BOOT_CHOICES.into_iter().enumerate(){
                button(c,f,BOOT_CHOICE+i as Id,Rect::new(24.0+i as f32*112.0,308.0,104.0,34.0),&format!("{value} s"),if self.boot_target==Some(value){Kind::Accent}else{Kind::Quiet});
            }
            if self.boot_target.is_some_and(|target|target!=data.timeout){
                button(c,f,BOOT_REVIEW,Rect::new(w-192.0,h-48.0,168.0,32.0),"Review timeout",Kind::Accent);
            }
        }
        if !self.boot_notice.is_empty(){let area=Rect::new(24.0,360.0,w-48.0,48.0);f.item(DETAIL_HINT_FIRST,area);f.tip(self.boot_notice.clone());c.text_fit(&self.boot_notice,area,look::BODY,look::T2,Align::Start);}
        c.text_fit("Other boot settings stay in Windows System Configuration.",Rect::new(24.0,418.0,w-48.0,28.0),look::BODY,look::T2,Align::Start);
        button(c,f,WINDOWS,Rect::new(24.0,450.0,194.0,32.0),"Open Windows msconfig",Kind::Quiet);
        button(c,f,BOOT_BACK,Rect::new(24.0,h-48.0,112.0,32.0),"Back",Kind::Quiet);
        if self.admin{button(c,f,BOOT_REFRESH,Rect::new(144.0,h-48.0,112.0,32.0),"Refresh",Kind::Quiet);}
    }
    fn overview(&self, c: &mut Canvas<'_>, f: &mut Frame<'_>, w: f32) {
        c.text_fit("Startup and troubleshooting", Rect::new(24.0, 90.0, w-48.0, 30.0), Font::new(23.0, 600), look::T1, Align::Start);
        c.text_fit("Review the current session before making changes.", Rect::new(24.0, 124.0, w-48.0, 24.0), look::BODY, look::T2, Align::Start);
        c.fill(Rect::new(20.0, 164.0, w-40.0, 96.0), 12.0, look::CARD);
        c.text_fit("Current boot mode", Rect::new(36.0, 174.0, w-72.0, 22.0), look::BODY, look::T2, Align::Start);
        c.text_fit(self.boot, Rect::new(36.0, 199.0, w-72.0, 30.0), Font::new(21.0, 600), look::T1, Align::Start);
        c.text_fit("Read-only • Not a prediction of the next boot.", Rect::new(36.0, 231.0, w-72.0, 20.0), look::BODY, look::T2, Align::Start);
        c.fill(Rect::new(20.0, 272.0, w-40.0, 82.0), 12.0, look::CARD);
        c.text_fit("Startup apps", Rect::new(36.0, 283.0, w-284.0, 24.0), Font::new(15.0, 600), look::T1, Align::Start);
        c.text_fit("Manage apps that start with Windows.", Rect::new(36.0, 310.0, w-284.0, 22.0), look::BODY, look::T2, Align::Start);
        button(c, f, STARTUP, Rect::new(w-230.0, 296.0, 194.0, 34.0), "WinRust Task Manager", Kind::Accent);
        c.fill(Rect::new(20.0, 366.0, w-40.0, 96.0), 12.0, look::CARD);
        c.text_fit("Boot and advanced settings", Rect::new(36.0, 377.0, w-284.0, 24.0), Font::new(15.0, 600), look::T1, Align::Start);
        c.text_fit("Review boot menu timeout; other options in Windows.", Rect::new(36.0, 403.0, w-284.0, 21.0), look::BODY, look::T2, Align::Start);
        c.text_fit("Administrator consent required for boot settings.", Rect::new(36.0, 425.0, w-284.0, 21.0), look::BODY, look::T2, Align::Start);
        button(c, f, BOOT_MENU, Rect::new(w-230.0, 395.0, 194.0, 34.0), "Boot settings", Kind::Quiet);
    }

    fn service_page(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>, w: f32) {
        c.text_fit("Services", Rect::new(24.0, 90.0, w-48.0, 30.0), Font::new(23.0, 600), look::T1, Align::Start);
        c.text_fit("Select a service to review its configuration or supported startup change.", Rect::new(24.0, 124.0, w-48.0, 24.0), look::BODY, look::T2, Align::Start);
        let (search, filters) = service_controls(w);
        field::field(c, f, SEARCH, search, &mut self.search, "Search display or service name");
        for (i, filter) in StatusFilter::OPTIONS.into_iter().enumerate() {
            button(c, f, FILTER_FIRST + i as Id, filters[i], filter.label(),
                if self.filter == filter { Kind::Accent } else { Kind::Quiet });
            f.tip(filter.hint());
        }
        c.fill(Rect::new(20.0, 202.0, w-40.0, 254.0), 12.0, look::CARD);
        let name_w = w - 300.0;
        c.text_fit("Service", Rect::new(32.0, 207.0, name_w-8.0, 25.0), look::BODY, look::T2, Align::Start);
        c.text_fit("Status", Rect::new(w-258.0, 207.0, 96.0, 25.0), look::BODY, look::T2, Align::Start);
        c.text_fit("Startup", Rect::new(w-152.0, 207.0, 112.0, 25.0), look::BODY, look::T2, Align::Start);
        let rows = self.filtered();
        let pages = rows.len().div_ceil(PAGE).max(1);
        let page = self.page.min(pages-1);
        for (i, row) in rows.iter().skip(page*PAGE).take(PAGE).enumerate() {
            let y = 236.0 + i as f32*42.0;
            let area=Rect::new(24.0,y,w-48.0,40.0);
            let hot=f.focusable(SERVICE_ROW_FIRST+i as Id,area);f.hand();
            if hot.hover>0.0{c.fill(area,6.0,look::T1.alpha(0.055*hot.hover));}
            if hot.focus{c.ring(area,6.0,2.0,look::focus_ring());}
            f.tip(format!("{} ({}) • Status: {} • Startup: {}", row.display, row.name, row.state, row.start));
            c.text_fit(&row.display, Rect::new(32.0, y, name_w-8.0, 21.0), Font::new(13.0, 600), look::T1, Align::Start);
            c.text_fit(&row.name, Rect::new(32.0, y+21.0, name_w-8.0, 18.0), Font::new(12.0, 400), look::T2, Align::Start);
            c.text_fit(row.state, Rect::new(w-258.0, y, 96.0, 38.0), look::BODY, look::T1, Align::Start);
            c.text_fit(row.start, Rect::new(w-152.0, y, 112.0, 38.0), look::BODY, look::T1, Align::Start);
        }
        if rows.is_empty() {
            let text = if self.pending.is_some() { "Reading local services..." } else if !self.error.is_empty() {
                &self.error
            } else if self.snapshot.as_ref().is_some_and(|s| s.rows.is_empty()) {
                "No services were returned for this account."
            } else if self.snapshot.is_some() { "No matches. Try another status or search term." } else { "Refresh to read services." };
            c.text_fit(text, Rect::new(36.0, 255.0, w-72.0, 40.0), look::BODY, look::T2, Align::Center);
        }
        let count = if self.pending.is_some() { "Scanning…".into() } else if let Some(s) = &self.snapshot {
            if s.limited { format!("{} of {} found • scan limit", rows.len(), s.rows.len()) }
            else { format!("{} of {} services", rows.len(), s.rows.len()) }
        } else { "No snapshot".into() };
        c.text_fit(&count, Rect::new(24.0, 462.0, w-300.0, 30.0), look::BODY, look::T2, Align::Start);
        if !rows.is_empty() {
            if page > 0 { button(c, f, PREV, Rect::new(w-250.0, 462.0, 74.0, 30.0), "Previous", Kind::Quiet); }
            c.text_fit(&format!("{} / {}", page+1, pages), Rect::new(w-170.0, 462.0, 64.0, 30.0), look::BODY, look::T2, Align::Center);
            if page+1 < pages { button(c, f, NEXT, Rect::new(w-100.0, 462.0, 76.0, 30.0), "Next", Kind::Quiet); }
        }
    }
}

impl App for Config {
    fn title(&self) -> String { "System Configuration".into() }
    fn min_size(&self) -> (f32, f32) { (700.0, 562.0) }
    fn caption_height(&self) -> f32 { 38.0 }
    fn draw(&mut self, c: &mut Canvas<'_>, f: &mut Frame<'_>) {
        let (w, h) = f.size;
        c.fill(Rect::new(0.0, 0.0, w, h), 0.0, look::WELL);
        let title = Rect::new(0.0, 0.0, w, 38.0);
        c.fill(title, 0.0, look::MENU_SOLID);
        let right = caption::window_buttons(c, f, title);
        c.text_fit("System Configuration", Rect::new(16.0, 0.0, (right-28.0).max(1.0), 38.0), look::BODY, look::T1, Align::Start);
        if self.boot_open{self.boot_page(c,f,w,h);return}
        if self.apply_pending.is_some()||self.detail_pending.is_some(){
            c.text_fit(if self.apply_pending.is_some(){"Applying and verifying the reviewed startup change…"}else{"Reading exact service configuration…"},Rect::new(24.0,90.0,w-48.0,44.0),Font::new(20.0,600),look::T1,Align::Start);
            return
        }
        if self.review.is_some(){self.review_page(c,f,w,h);return}
        if self.detail.is_some(){self.detail_page(c,f,w,h);return}
        button(c, f, OVERVIEW, Rect::new(24.0, 48.0, 118.0, 32.0), "Overview", if self.services { Kind::Quiet } else { Kind::Accent });
        button(c, f, SERVICES, Rect::new(150.0, 48.0, 118.0, 32.0), "Services", if self.services { Kind::Accent } else { Kind::Quiet });
        if self.services { self.service_page(c, f, w); } else { self.overview(c, f, w); }
        if self.pending.is_none() {
            button(c, f, REFRESH, Rect::new(24.0, h-48.0, 96.0, 32.0), "Refresh", Kind::Quiet);
        }
        if !self.notice.is_empty(){let area=Rect::new(136.0,h-48.0,w-280.0,32.0);f.item(DETAIL_HINT_FIRST,area);f.tip(self.notice.clone());c.text_fit(&self.notice,area,look::BODY,look::T2,Align::Start);}
        button(c, f, CLOSE, Rect::new(w-120.0, h-48.0, 96.0, 32.0), "Close", Kind::Quiet);
    }

    fn click(&mut self, id: Id, b: Button, _x: f32, _y: f32, cx: &mut Cx) {
        if b != Button::Left { return; }
        if self.boot_open{
            if self.boot_pending.is_some(){return}
            if self.boot_review{match id{BOOT_CANCEL=>{self.boot_review=false;self.boot_fitted=false;cx.focus(BOOT_REVIEW);},BOOT_APPLY=>self.boot_apply(cx),_=>{}}}
            else{match id{
                BOOT_BACK=>{self.boot_open=false;cx.focus(BOOT_MENU);},BOOT_REFRESH=>self.boot_query(cx),
                BOOT_ADMIN if !self.admin=>{if !open_admin(cx.hwnd()){cx.toast("Administrator request was cancelled or could not start.",None);}},
                WINDOWS=>{if !open_windows(cx.hwnd()){cx.toast("Windows System Configuration could not start or was cancelled.",None);}},
                BOOT_REVIEW if self.admin&&self.boot_data.as_ref().is_some_and(|d|self.boot_target.is_some_and(|v|v!=d.timeout))=>{self.boot_review=true;self.boot_fitted=false;cx.focus(BOOT_CANCEL);},
                id if self.admin&&self.boot_data.is_some()&&id>=BOOT_CHOICE&&id<BOOT_CHOICE+BOOT_CHOICES.len() as Id=>{self.boot_target=Some(BOOT_CHOICES[(id-BOOT_CHOICE)as usize]);},_=>{}
            }}
            cx.invalidate();return
        }
        if self.apply_pending.is_some()||self.detail_pending.is_some(){return}
        if self.review.is_some(){
            match id{REVIEW_CANCEL=>self.cancel_review(cx),REVIEW_APPLY=>self.confirm_review(cx),_=>{}}
            cx.invalidate();return
        }
        if self.detail.is_some(){
            match id{
                DETAIL_BACK=>{self.detail=None;cx.focus(SEARCH);}
                DETAIL_REVIEW=>self.start_review(cx),
                DETAIL_ADMIN if !self.admin&&self.detail.as_ref().is_some_and(|d|d.edit.is_ok())=>{
                    if !open_admin(cx.hwnd()){cx.toast("Administrator request was cancelled or could not start.",None);}
                }
                _=>{}
            }
            cx.invalidate();return
        }
        if let Some(row)=self.selected_row(id){self.load_detail(row,cx);cx.invalidate();return}
        match id {
            OVERVIEW => self.services = false,
            SERVICES => {
                self.services = true;
                if self.snapshot.is_none() && self.pending.is_none() { self.scan(cx); }
            }
            REFRESH => {
                self.boot = current_boot();
                if self.services { self.scan(cx); }
            }
            BOOT_MENU if !self.services && self.pending.is_none()=>{self.boot_open=true;self.boot_query(cx);cx.focus(BOOT_BACK);}
            STARTUP if !self.services => {
                if !start_startup() { cx.toast("WinRust Task Manager is not installed or could not start.", None); }
            }
            WINDOWS if !self.services => {
                if !open_windows(cx.hwnd()) { cx.toast("Windows System Configuration could not start or was cancelled.", None); }
            }
            id if self.services && StatusFilter::for_id(id).is_some() => {
                self.filter = StatusFilter::for_id(id).unwrap_or_default();
                self.page = 0;
            }
            PREV if self.services => self.page = self.page.saturating_sub(1),
            NEXT if self.services => self.page = (self.page+1).min(self.filtered().len().div_ceil(PAGE).max(1)-1),
            id if self.services && id == SEARCH+1 => { self.search.set_text(""); self.page=0; }
            CLOSE => cx.close_window(),
            _ => {}
        }
        cx.invalidate();
    }

    fn down(&mut self, id: Id, b: Button, x: f32, _: f32, cx: &mut Cx) {
        if self.detail.is_some()||self.detail_pending.is_some()||self.apply_pending.is_some(){return}
        if self.services && id == SEARCH && b == Button::Left { self.search.mouse_down(x, cx.mods.shift, now_ms()); cx.invalidate(); }
    }
    fn drag(&mut self, id: Id, x: f32, _: f32, cx: &mut Cx) {
        if self.detail.is_some()||self.detail_pending.is_some()||self.apply_pending.is_some(){return}
        if self.services && id == SEARCH { self.search.mouse_drag(x, now_ms()); cx.invalidate(); }
    }
    fn release(&mut self, id: Id, _: &mut Cx) {
        if id == SEARCH { self.search.mouse_up(); }
    }
    fn key(&mut self, vk: u32, mods: Mods, cx: &mut Cx) -> bool {
        if self.boot_open{
            if self.boot_pending.is_some(){return true}
            if vk==0x1b{if self.boot_review{self.boot_review=false;self.boot_fitted=false;cx.focus(BOOT_REVIEW);}else{self.boot_open=false;cx.focus(BOOT_MENU);}cx.invalidate();return true}
            if self.boot_review&&vk==0x0d{if cx.focus==Some(BOOT_APPLY){self.boot_apply(cx)}else if cx.focus==Some(BOOT_CANCEL){self.boot_review=false;self.boot_fitted=false;}cx.invalidate();return true}
            return false
        }
        if self.apply_pending.is_some()||self.detail_pending.is_some(){return true}
        if self.review.is_some(){
            if vk==0x1b{self.cancel_review(cx);return true}
            if vk==0x0d{if cx.focus==Some(REVIEW_APPLY){self.confirm_review(cx)}else if cx.focus==Some(REVIEW_CANCEL){self.cancel_review(cx)}cx.invalidate();return true}
            return false
        }
        if self.detail.is_some(){if vk==0x1b{self.detail=None;cx.focus(SEARCH);cx.invalidate();return true}return false}
        if self.services && vk == 0x46 && mods.ctrl {
            cx.focus(SEARCH);
            return true;
        }
        if vk == 0x1b {
            if self.services && cx.focus == Some(SEARCH) && !self.search.text.is_empty() {
                self.search.set_text("");
                self.page = 0;
            } else if self.services { self.services = false; } else { cx.close_window(); }
            cx.invalidate();
            return true;
        }
        if self.services && cx.focus == Some(SEARCH) {
            let event = field::key(&mut self.search, cx, vk, mods, now_ms());
            if event == Ev::Edited { self.page = 0; }
            cx.invalidate();
            return event.used();
        }
        false
    }
    fn text(&mut self, value: &str, cx: &mut Cx) {
        if self.detail.is_some()||self.detail_pending.is_some()||self.apply_pending.is_some(){return}
        if self.services && cx.focus == Some(SEARCH) {
            field::text(&mut self.search, value, now_ms());
            self.page = 0;
            cx.invalidate();
        }
    }
    fn close(&mut self,_:&mut Cx)->bool{self.apply_pending.is_none()&&!self.boot_writing}
    fn wake(&mut self, cx: &mut Cx) {
        if let Some(rx)=&self.boot_pending{
            match rx.try_recv(){
                Ok(result)=>{let writing=self.boot_writing;self.boot_pending=None;self.boot_writing=false;match result{Ok(data)=>{if writing{self.boot_notice=format!("Verified boot menu timeout: {} seconds.",data.timeout);cx.toast(self.boot_notice.clone(),None);}self.boot_data=Some(data);},Err(e)=>{self.boot_notice=e;self.boot_data=None;}}cx.focus(BOOT_BACK);cx.invalidate();},
                Err(TryRecvError::Disconnected)=>{self.boot_pending=None;self.boot_writing=false;self.boot_data=None;self.boot_notice="Boot configuration worker stopped. Inspect current settings; no retry.".into();cx.invalidate();},
                Err(TryRecvError::Empty)=>cx.wake_in(75),
            }
            return
        }
        if let Some(rx)=&self.detail_pending{
            match rx.try_recv(){
                Ok(result)=>{
                    self.detail_pending=None;
                    match result{Ok(detail)=>{self.detail=Some(detail);cx.focus(DETAIL_BACK);},Err(error)=>{self.notice=error;cx.toast(self.notice.clone(),None);}}
                    cx.invalidate();
                }
                Err(TryRecvError::Disconnected)=>{self.detail_pending=None;self.notice="Service detail query stopped. Refresh and try again.".into();cx.invalidate();}
                Err(TryRecvError::Empty)=>cx.wake_in(75),
            }
            return
        }
        if let Some(rx)=&self.apply_pending{
            match rx.try_recv(){
                Ok(result)=>{
                    self.apply_pending=None;self.detail=None;self.review=None;
                    self.notice=match result{
                        Ok(actual)=>format!("Verified {} startup: {}.",actual.stamp.name,start_label(Some(actual.stamp.start),actual.stamp.delayed)),
                        Err(e)=>e,
                    };
                    cx.toast(self.notice.clone(),None);self.scan(cx);cx.invalidate();
                }
                Err(TryRecvError::Disconnected)=>{
                    self.apply_pending=None;self.detail=None;self.review=None;
                    self.notice="Startup change worker stopped. Inspect the refreshed configuration; no retry.".into();
                    cx.toast(self.notice.clone(),None);self.scan(cx);cx.invalidate();
                }
                Err(TryRecvError::Empty)=>cx.wake_in(75),
            }
            return
        }
        let Some(rx) = &self.pending else { return };
        match rx.try_recv() {
            Ok(result) => {
                self.pending = None;
                match result {
                    Ok(snapshot) => self.snapshot = Some(snapshot),
                    Err(error) => self.error = error,
                }
                self.page = 0;
                cx.invalidate();
            }
            Err(TryRecvError::Disconnected) => {
                self.pending = None;
                self.error = "Service scan stopped. Try refreshing.".into();
                cx.invalidate();
            }
            Err(TryRecvError::Empty) => cx.wake_in(75),
        }
    }
}

pub fn run() {
    let code = run_window(Box::new(Config::new()), Options {
        class: "WinRustSystemConfiguration", size: (760.0, 580.0), icon: 1, place_file: None,
    });
    quit(code as u32);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boot_timeout_requires_unambiguous_boot_manager_and_exact_readback(){
        let fixture=|timeout|format!("Windows Boot Manager\r\n--------------------\r\nidentifier {BOOT_MANAGER}\r\ndefault {{12345678-1234-1234-1234-123456789abc}}\r\ntimeout {timeout}\r\n");
        let before=parse_boot_menu(fixture(30).as_bytes()).unwrap();
        let after=parse_boot_menu(fixture(10).as_bytes()).unwrap();
        assert!(boot_edit_matches(&before,&after,10));
        assert!(!boot_edit_matches(&before,&after,0));
        assert!(!boot_edit_matches(&before,&after,15));
        assert!(parse_boot_menu(fixture(30).replace(BOOT_MANAGER,"{unknown}").as_bytes()).is_err());
        assert!(parse_boot_menu(format!("{}timeout 10\n",fixture(30)).as_bytes()).is_err());
        assert!(parse_boot_menu(fixture(30).replace("timeout","unknown").as_bytes()).is_err());
        let changed=parse_boot_menu(fixture(10).replace("123456789abc","123456789abd").as_bytes()).unwrap();
        assert!(!boot_edit_matches(&before,&changed,10));
    }
    fn sample_detail()->ServiceDetail{
        ServiceDetail{stamp:ServiceStamp{
            name:"ExampleService".into(),display:"Example Service".into(),service_type:SERVICE_WIN32_OWN_PROCESS,
            start:SERVICE_DEMAND_START,error_control:SERVICE_ERROR_NORMAL,binary:r"C:\Example\service.exe".into(),
            group:String::new(),tag:0,dependencies:vec![],account:"LocalSystem".into(),delayed:Some(0),launch_protected:Some(0),triggers:Some(0),
        },state:SERVICE_STOPPED}
    }
    #[test]
    fn administration_review_identifies_service_and_change() {
        let edit = StartupReview(ServiceEdit {
            before: sample_detail(), after: SERVICE_AUTO_START, exe: PathBuf::new(),
        });
        assert!(edit.summary().contains("ExampleService: Manual → Automatic"));
    }

    #[test]
    fn native_startup_edit_admits_only_plain_manual_automatic_and_reenable(){
        let original=sample_detail();
        assert_eq!(next_start(&original).unwrap(),SERVICE_AUTO_START);
        let mut d=original.clone();d.stamp.start=SERVICE_AUTO_START;
        assert_eq!(next_start(&d).unwrap(),SERVICE_DEMAND_START);
        d.stamp.start=SERVICE_DISABLED;assert_eq!(next_start(&d).unwrap(),SERVICE_DEMAND_START);
        d.stamp.start=SERVICE_BOOT_START;assert!(next_start(&d).is_err());
        d=original.clone();d.stamp.delayed=Some(1);assert!(next_start(&d).is_err());
        d=original.clone();d.stamp.launch_protected=None;assert!(next_start(&d).is_err());
        d.stamp.launch_protected=Some(1);assert!(next_start(&d).is_err());
        d=original.clone();d.stamp.triggers=Some(1);assert!(next_start(&d).is_err());
        d=original.clone();d.stamp.dependencies.push("ExampleDependency".into());assert!(next_start(&d).is_err());
        d=original.clone();d.stamp.service_type=SERVICE_WIN32_SHARE_PROCESS;assert!(next_start(&d).is_err());
        d=original.clone();d.stamp.error_control=SERVICE_ERROR_CRITICAL;assert!(next_start(&d).is_err());
        d=original;d.state=SERVICE_START_PENDING;assert!(next_start(&d).is_err());
    }

    #[test]
    fn service_binary_path_requires_an_exact_local_executable_without_arguments(){
        assert!(exact_executable(r"C:\Example\service.exe").is_some());
        assert!(exact_executable(r#""C:\Program Files\Example\service.exe""#).is_some());
        assert!(exact_executable(r"C:\Program Files\Example\service.exe").is_none());
        assert!(exact_executable(r#""C:\Example\service.exe" --service"#).is_none());
        assert!(exact_executable(r"%SystemRoot%\service.exe").is_none());
        assert!(exact_executable(r"\\host\share\service.exe").is_none());
        assert!(exact_executable(r"service.exe").is_none());
    }

    #[test]
    fn service_stamp_readback_changes_only_the_start_type(){
        let before=sample_detail().stamp;
        let expected=changed_stamp(&before,SERVICE_AUTO_START);
        assert_eq!(expected.start,SERVICE_AUTO_START);
        let mut actual=before.clone();actual.start=SERVICE_AUTO_START;
        assert_eq!(expected,actual);
        actual.binary=r"C:\Other\service.exe".into();assert_ne!(expected,actual);
        actual=expected.clone();actual.account="OtherAccount".into();assert_ne!(expected,actual);
        actual=expected.clone();actual.dependencies.push("Extra".into());assert_ne!(expected,actual);
    }

    #[test]
    fn service_review_cancels_without_worker_and_cannot_apply_unfitted_or_unelevated(){
        let detail=sample_detail();
        let edit=ServiceEdit{before:detail.clone(),after:SERVICE_AUTO_START,exe:PathBuf::from(&detail.stamp.binary)};
        let mut config=Config::with_boot("Normal boot");
        config.services=true;
        config.detail=Some(LoadedDetail{detail,edit:Ok(edit)});
        let mut cx=Cx::default();
        config.start_review(&mut cx);assert!(config.review.is_none());
        config.admin=true;config.start_review(&mut cx);
        assert!(config.review.is_some()&&!config.review_fitted);
        assert!(cx.reqs.iter().any(|r|matches!(r,winrust_ui::frame::Req::Focus(id) if *id==REVIEW_CANCEL)));
        config.confirm_review(&mut cx);assert!(config.apply_pending.is_none());
        assert!(config.key(0x1b,Mods::default(),&mut cx));
        assert!(config.detail.is_some()&&config.review.is_none()&&config.apply_pending.is_none());
    }

    #[test]
    fn service_multisz_parser_requires_bounded_valid_utf16(){
        let mut buf=[0usize;8];
        let p=buf.as_mut_ptr().cast::<u16>();
        unsafe{p.write('A' as u16);p.add(1).write(0);p.add(2).write('B' as u16);p.add(3).write(0);p.add(4).write(0);}
        assert_eq!(strict_multi(&buf,p).unwrap(),vec!["A".to_owned(),"B".to_owned()]);
        assert!(strict_multi(&buf,p.wrapping_add(std::mem::size_of_val(&buf)/2)).is_none());
        unsafe{p.write(0xd800);}
        assert!(strict_multi(&buf,p).is_none());
    }

    #[test]
    fn boot_and_service_labels_are_explicit() {
        assert_eq!(boot_label(0), "Normal boot");
        assert_eq!(boot_label(2), "Safe Mode with networking");
        assert_eq!(boot_label(3), "Unknown boot mode");
        assert_eq!(state_label(SERVICE_STOP_PENDING), "Stopping");
        assert_eq!(state_label(SERVICE_PAUSED), "Paused");
        assert_eq!(state_label(100), "Unknown");
        assert_eq!(start_label(None, None), "Unavailable");
        assert_eq!(start_label(Some(2), Some(1)), "Auto (delayed)");
        assert_eq!(start_label(Some(4), None), "Disabled");
    }

    #[test]
    fn service_search_checks_name_and_display_case_insensitively() {
        let row = Service { name: "W32Time".into(), display: "Windows Time".into(), state: "Running", start: "Manual" };
        assert!(matches_query(&row, " w32 "));
        assert!(matches_query(&row, "WINDOWS TIME"));
        assert!(!matches_query(&row, "running"));
    }

    #[test]
    fn status_filter_and_search_intersect_without_touching_the_system() {
        let mut config = Config::with_boot("Normal boot");
        config.services = true;
        let states = ["Running", "Stopped", "Paused", "Starting", "Unknown", "Running"];
        config.snapshot = Some(Snapshot {
            rows: states.into_iter().enumerate().map(|(i, state)| Service {
                name: format!("service{i}"), display: format!("Example service {i}"),
                state, start: "Manual",
            }).collect(),
            limited: false,
        });
        let mut cx = Cx::default();
        config.click(NEXT, Button::Left, 0.0, 0.0, &mut cx);
        assert_eq!(config.page, 1);
        config.click(FILTER_FIRST + 1, Button::Left, 0.0, 0.0, &mut cx);
        assert_eq!(config.page, 0);
        assert_eq!(config.filtered().len(), 2);
        assert!(config.filtered().iter().all(|row| row.state == "Running"));
        config.search.set_text("service5");
        assert_eq!(config.filtered().len(), 1);
        config.click(FILTER_FIRST + 2, Button::Left, 0.0, 0.0, &mut cx);
        assert!(config.filtered().is_empty());
        config.click(SEARCH + 1, Button::Left, 0.0, 0.0, &mut cx);
        assert_eq!(config.filtered().len(), 1);
        config.click(FILTER_FIRST + 3, Button::Left, 0.0, 0.0, &mut cx);
        assert_eq!(config.filtered().iter().map(|row| row.state).collect::<Vec<_>>(), vec!["Paused", "Starting", "Unknown"]);
        config.click(FILTER_FIRST, Button::Left, 0.0, 0.0, &mut cx);
        assert_eq!(config.filtered().len(), 6);
        assert!(config.pending.is_none());
        assert_eq!(StatusFilter::for_id(FILTER_FIRST - 1), None);
        assert_eq!(StatusFilter::for_id(FILTER_FIRST + 4), None);
    }

    #[test]
    fn service_search_shortcut_and_escape_preserve_the_snapshot() {
        let mut config = Config::with_boot("Normal boot");
        config.services = true;
        config.filter = StatusFilter::Stopped;
        config.snapshot = Some(Snapshot::default());
        let mut cx = Cx::default();
        assert!(config.key(0x46, Mods { ctrl: true, shift: false }, &mut cx));
        assert!(cx.reqs.iter().any(|req| matches!(req, winrust_ui::frame::Req::Focus(id) if *id == SEARCH)));
        config.search.set_text("example");
        config.page = 2;
        let mut cx = Cx { focus: Some(SEARCH), ..Cx::default() };
        assert!(config.key(0x1b, Mods::default(), &mut cx));
        assert!(config.search.text.is_empty());
        assert_eq!(config.page, 0);
        assert_eq!(config.filter, StatusFilter::Stopped);
        assert!(config.services && config.snapshot.is_some() && config.pending.is_none());
        assert!(config.key(0x1b, Mods::default(), &mut cx));
        assert!(!config.services);
    }

    #[test]
    fn service_controls_fit_minimum_and_wide_windows() {
        for w in [700.0, 760.0, 1200.0] {
            let (search, filters) = service_controls(w);
            assert!(search.w >= 280.0);
            assert!(search.x + search.w + 10.0 <= filters[0].x);
            for pair in filters.windows(2) {
                assert!(pair[0].x + pair[0].w <= pair[1].x);
            }
            assert!(filters[3].x + filters[3].w <= w - 24.0);
        }
    }

    #[test]
    fn scm_strings_must_be_bounded_and_terminated() {
        let mut buf = [0usize; 4];
        let p = buf.as_mut_ptr().cast::<u16>();
        unsafe { p.write('A' as u16); p.add(1).write(0); }
        assert_eq!(buffer_text(&buf, p).as_deref(), Some("A"));
        assert_eq!(buffer_text(&buf, std::ptr::null()), None);
        assert_eq!(buffer_text(&buf, p.wrapping_add(std::mem::size_of_val(&buf)/2)), None);
        buf.fill(usize::MAX);
        assert_eq!(buffer_text(&buf, p), None);
    }
}
