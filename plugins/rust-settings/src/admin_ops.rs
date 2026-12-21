//! Queries and reviewed changes behind the Administration window. Every script
//! is fixed text. The selected object is passed in the WR_KEY environment
//! variable and matched exactly, never spliced into a command line.
use std::{io::Read, os::windows::process::CommandExt, path::PathBuf, process::{Command, Stdio},
    time::{Duration, Instant}};
use windows_sys::Win32::Security::Credentials::{CredDeleteW, CredEnumerateW, CredFree, CREDENTIALW};

/// Three shown columns and a hidden key (empty: nothing to open).
pub type Entry = [String; 4];
pub type Snapshot = Result<Vec<Entry>, String>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab { Services, Tasks, Resources, Performance, Computer, Firewall, Credentials }

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action { Start, Stop, Restart, Run, Enable, Disable, Delete }

impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Self::Start => "Start", Self::Stop => "Stop", Self::Restart => "Restart", Self::Run => "Run now",
            Self::Enable => "Enable", Self::Disable => "Disable", Self::Delete => "Delete",
        }
    }
}

impl Tab {
    pub const ALL: [Self; 7] = [Self::Services, Self::Tasks, Self::Resources, Self::Performance, Self::Computer, Self::Firewall, Self::Credentials];
    pub fn title(self) -> &'static str {
        match self {
            Self::Services => "Services", Self::Tasks => "Tasks", Self::Resources => "Resources",
            Self::Performance => "Performance", Self::Computer => "Computer", Self::Firewall => "Firewall",
            Self::Credentials => "Credentials",
        }
    }
    pub fn columns(self) -> [&'static str; 3] {
        match self {
            Self::Services => ["Service", "State", "Startup"],
            Self::Tasks => ["Scheduled task", "State", "Folder"],
            Self::Resources => ["Process (PID)", "CPU / RAM / I/O", "Disk / Network"],
            Self::Performance => ["Counter", "Value", "Unit"],
            Self::Computer => ["Tool or device", "Category", "Details"],
            Self::Firewall => ["Profile or rule", "Enabled", "Defaults or action"],
            Self::Credentials => ["Target", "Type", "User"],
        }
    }
    pub fn actions(self) -> &'static [Action] {
        match self {
            Self::Services => &[Action::Start, Action::Stop, Action::Restart],
            Self::Tasks => &[Action::Run, Action::Enable, Action::Disable],
            Self::Firewall => &[Action::Enable, Action::Disable],
            Self::Credentials => &[Action::Delete],
            _ => &[],
        }
    }
    /// Sampled natively and refreshed on a timer.
    pub fn live(self) -> bool { matches!(self, Self::Resources | Self::Performance) }
    /// Changes to these normally need an elevated window.
    pub fn needs_admin(self) -> bool { matches!(self, Self::Services | Self::Tasks | Self::Firewall) }
    /// The Windows console for what this window does not do.
    pub fn console(self) -> (&'static str, &'static [&'static str]) {
        match self {
            Self::Services => ("mmc.exe", &["services.msc"]),
            Self::Tasks => ("mmc.exe", &["taskschd.msc"]),
            Self::Resources => ("resmon.exe", &[]),
            Self::Performance => ("perfmon.exe", &[]),
            Self::Computer => ("mmc.exe", &["compmgmt.msc"]),
            Self::Firewall => ("mmc.exe", &["wf.msc"]),
            Self::Credentials => ("control.exe", &["/name", "Microsoft.CredentialManager"]),
        }
    }
    fn list_script(self) -> &'static str {
        match self {
            Self::Services => r#"Get-CimInstance Win32_Service | Sort-Object DisplayName | ForEach-Object { row $_.DisplayName $_.State $_.StartMode $_.Name }"#,
            Self::Tasks => r#"Get-ScheduledTask | Sort-Object TaskName | ForEach-Object { row $_.TaskName $_.State $_.TaskPath ($_.TaskPath+$_.TaskName) }"#,
            Self::Computer => r#"Get-CimInstance Win32_ComputerSystem | ForEach-Object { row $_.Model 'Computer' $_.Manufacturer '' }; Get-CimInstance Win32_OperatingSystem | ForEach-Object { row $_.Caption 'OS build' $_.BuildNumber '' }; Get-CimInstance Win32_LogicalDisk | Where-Object DriveType -eq 3 | ForEach-Object { row $_.DeviceID $_.FileSystem (([math]::Round($_.FreeSpace / 1GB,1)).ToString()+' GiB free') '' }"#,
            Self::Firewall => r#"Get-NetFirewallProfile -PolicyStore ActiveStore | ForEach-Object { row ($_.Name.ToString()+' profile') $_.Enabled ('In: '+$_.DefaultInboundAction+' / Out: '+$_.DefaultOutboundAction) ('profile:'+$_.Name) }; Get-NetFirewallRule -PolicyStore ActiveStore | Sort-Object DisplayName | ForEach-Object { row $_.DisplayName $_.Enabled ($_.Direction.ToString()+' / '+$_.Action) ('rule:'+$_.Name) }"#,
            _ => "",
        }
    }
    fn detail_script(self) -> &'static str {
        match self {
            Self::Services => r#"$s=one @(Get-CimInstance Win32_Service | Where-Object Name -eq $env:WR_KEY); row 'Name' $s.Name '' ''; row 'State' $s.State '' ''; row 'Startup' $s.StartMode '' ''; row 'Account' $s.StartName '' ''; row 'Process ID' $s.ProcessId '' ''; row 'Path' $s.PathName '' ''; row 'Description' $s.Description '' ''; $c=one @(Get-Service | Where-Object Name -eq $env:WR_KEY); row 'Depends on' (($c.ServicesDependedOn | ForEach-Object Name) -join ', ') '' ''; row 'Needed by' (($c.DependentServices | ForEach-Object Name) -join ', ') '' ''"#,
            Self::Tasks => r#"$t=one @(Get-ScheduledTask | Where-Object { ($_.TaskPath+$_.TaskName) -eq $env:WR_KEY }); $i=$t | Get-ScheduledTaskInfo; row 'Task' ($t.TaskPath+$t.TaskName) '' ''; row 'State' $t.State '' ''; row 'Author' $t.Author '' ''; row 'Run as' $t.Principal.UserId '' ''; row 'Run level' $t.Principal.RunLevel '' ''; row 'Last run' $i.LastRunTime '' ''; row 'Last result' ('0x{0:X}' -f $i.LastTaskResult) '' ''; row 'Next run' $i.NextRunTime '' ''; $t.Actions | ForEach-Object { row 'Action' (([string]$_.Execute+' '+[string]$_.Arguments).Trim()) '' '' }; $t.Triggers | ForEach-Object { row 'Trigger' (($_.CimClass.CimClassName -replace '^MSFT_Task','' -replace 'Trigger$','')+' '+$_.StartBoundary) '' '' }; row 'Description' $t.Description '' ''; if($t.Description -eq 'WinRust daily application v1' -and $t.Triggers.Count -eq 1){row 'Daily time' (([datetime]$t.Triggers[0].StartBoundary).ToString('HH:mm')) '' ''}"#,
            Self::Firewall => r#"$r=one @(Get-NetFirewallRule -PolicyStore ActiveStore | Where-Object Name -eq $env:WR_KEY); row 'Rule' $r.DisplayName '' ''; row 'Enabled' $r.Enabled '' ''; row 'Direction' $r.Direction '' ''; row 'Action' $r.Action '' ''; row 'Profiles' $r.Profile '' ''; row 'Source' $r.PolicyStoreSourceType '' ''; $p=$r | Get-NetFirewallPortFilter; row 'Protocol' $p.Protocol '' ''; row 'Local port' ($p.LocalPort -join ', ') '' ''; row 'Remote port' ($p.RemotePort -join ', ') '' ''; row 'Program' ($r | Get-NetFirewallApplicationFilter).Program '' ''; row 'Service' ($r | Get-NetFirewallServiceFilter).Service '' ''; $addr=$r | Get-NetFirewallAddressFilter; row 'Local addresses' ($addr.LocalAddress -join ', ') '' ''; row 'Remote addresses' ($addr.RemoteAddress -join ', ') '' ''; row 'Description' $r.Description '' ''"#,
            _ => "",
        }
    }
    /// The script of one change. Rules and tasks must match exactly one object.
    fn action_script(self, action: Action) -> Option<&'static str> {
        use Action as A;
        Some(match (self, action) {
            // Without -Force, Windows refuses to stop a service others depend on.
            (Self::Services, A::Start) => r#"$s=one @(Get-Service | Where-Object Name -eq $env:WR_KEY); Start-Service -InputObject $s"#,
            (Self::Services, A::Stop) => r#"$s=one @(Get-Service | Where-Object Name -eq $env:WR_KEY); Stop-Service -InputObject $s"#,
            (Self::Services, A::Restart) => r#"$s=one @(Get-Service | Where-Object Name -eq $env:WR_KEY); Restart-Service -InputObject $s"#,
            (Self::Tasks, A::Run) => r#"$t=one @(Get-ScheduledTask | Where-Object { ($_.TaskPath+$_.TaskName) -eq $env:WR_KEY }); Start-ScheduledTask -InputObject $t"#,
            (Self::Tasks, A::Enable) => r#"$t=one @(Get-ScheduledTask | Where-Object { ($_.TaskPath+$_.TaskName) -eq $env:WR_KEY }); $null=Enable-ScheduledTask -InputObject $t"#,
            (Self::Tasks, A::Disable) => r#"$t=one @(Get-ScheduledTask | Where-Object { ($_.TaskPath+$_.TaskName) -eq $env:WR_KEY }); $null=Disable-ScheduledTask -InputObject $t"#,
            (Self::Firewall, A::Enable) => r#"$r=one @(Get-NetFirewallRule | Where-Object Name -eq $env:WR_KEY); Enable-NetFirewallRule -InputObject $r"#,
            (Self::Firewall, A::Disable) => r#"$r=one @(Get-NetFirewallRule | Where-Object Name -eq $env:WR_KEY); Disable-NetFirewallRule -InputObject $r"#,
            _ => return None,
        })
    }
}

/// Stopping these takes the session, sign-in, networking protection or logging down.
const CRITICAL: [&str; 16] = ["rpcss", "rpceptmapper", "dcomlaunch", "lsm", "samss", "plugplay", "power", "profsvc", "gpsvc",
    "eventlog", "schedule", "brokerinfrastructure", "systemeventsbroker", "bfe", "mpssvc", "windefend"];
pub fn critical(name: &str) -> bool {
    CRITICAL.iter().any(|s| name.eq_ignore_ascii_case(s))
}
/// Why this change is not offered here.
pub fn refusal(tab: Tab, action: Action, key: &str) -> Option<&'static str> {
    (tab == Tab::Services && matches!(action, Action::Stop | Action::Restart)
        && critical(key))
        .then_some("Windows needs this service. Use the Windows console if you must change it.")
}

pub fn system() -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join("System32")
}

fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control() && !matches!(*c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')).take(600).collect()
}

pub fn parse(data: &[u8]) -> Snapshot {
    let text = std::str::from_utf8(data).map_err(|_| "Unexpected response encoding.")?;
    let mut entries = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        let [a, b, c, key] = parts[..] else { continue };
        entries.push([clean(a), clean(b), clean(c), key.to_owned()]);
        if entries.len() >= 4096 { break }
    }
    if entries.is_empty() && !text.trim().is_empty() { return Err("Unrecognized response from Windows.".into()) }
    Ok(entries)
}

pub(crate) fn powershell(body: &str, key: &str) -> Result<Vec<u8>, String> {
    let script = r#"$ErrorActionPreference='Stop'; $ProgressPreference='SilentlyContinue'; [Console]::OutputEncoding=[Text.UTF8Encoding]::new($false); function row($a,$b,$c,$k){[Console]::WriteLine((@($a,$b,$c,$k) | ForEach-Object {([string]$_) -replace '[\x00-\x1f]',' '}) -join [char]9)}; function one($all){if($all.Count -ne 1){throw 'not exactly one match'}; $all[0]}; "#;
    let root = system();
    let mut child = Command::new(root.join(r"WindowsPowerShell\v1.0\powershell.exe"))
        .current_dir(&root).env("PSModulePath", root.join(r"WindowsPowerShell\v1.0\Modules")).env("WR_KEY", key)
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
        .arg(format!("{script}{body}")).creation_flags(0x08000000)
        .stdin(Stdio::null()).stderr(Stdio::null()).stdout(Stdio::piped())
        .spawn().map_err(|_| "Windows PowerShell is unavailable.")?;
    let stdout = child.stdout.take().ok_or("No response pipe.")?;
    let output = std::thread::spawn(move || {
        let mut buf = Vec::new();
        stdout.take(4 * 1024 * 1024 + 1).read_to_end(&mut buf).map(|_| buf)
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return Err("Windows refused the request or the provider is unavailable.".into()),
            Ok(None) if start.elapsed() < Duration::from_secs(45) => std::thread::sleep(Duration::from_millis(80)),
            _ => { let _ = child.kill(); let _ = child.wait(); return Err("Windows did not answer in time. Refresh to check the result.".into()) }
        }
    }
    let buf = output.join().map_err(|_| "Reader stopped.")?.map_err(|_| "Could not read response.")?;
    if buf.len() > 4 * 1024 * 1024 { return Err("Response exceeded 4 MiB.".into()) }
    Ok(buf)
}

/// Consoles of the Computer view. With the WinRust tools installed, Windows
/// opens them in place of the mmc snap-ins by itself.
const HUB: [(&str, &str, &str); 7] = [
    ("Event Viewer", "Logs", "msc:eventvwr.msc"),
    ("Device Manager", "Hardware", "msc:devmgmt.msc"),
    ("Disk Management", "Storage", "msc:diskmgmt.msc"),
    ("Services", "This window", "tab:0"),
    ("Task Scheduler", "This window", "tab:1"),
    ("Firewall", "This window", "tab:5"),
    ("Local users and groups", "Windows console", "msc:lusrmgr.msc"),
];

fn credential_kind(kind: u32) -> &'static str {
    match kind { 1 => "Generic", 2 => "Windows (domain)", 3 => "Certificate", 4 => "Visible password", _ => "Other" }
}

unsafe fn text(p: *const u16) -> String {
    if p.is_null() { return String::new() }
    let mut n = 0;
    unsafe {
        while n < 32768 && *p.add(n) != 0 { n += 1 }
        String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
    }
}

/// Names only. The secrets Windows hands over are wiped before anything else.
pub(crate) fn revision(c:&CREDENTIALW)->String {
    format!("{:08x}{:08x}",c.LastWritten.dwHighDateTime,c.LastWritten.dwLowDateTime)
}
pub(crate) unsafe fn wipe_blob(c:&mut CREDENTIALW) {
    if !c.CredentialBlob.is_null() {
        for i in 0..c.CredentialBlobSize as usize { unsafe { std::ptr::write_volatile(c.CredentialBlob.add(i),0); } }
    }
}
fn credentials_with_revision() -> Result<Vec<(Entry,String)>,String> {
    unsafe {
        let mut count = 0u32;
        let mut list: *mut *mut CREDENTIALW = std::ptr::null_mut();
        if CredEnumerateW(std::ptr::null(), 0, &mut count, &mut list) == 0 {
            let error = windows_sys::Win32::Foundation::GetLastError();
            return if error == windows_sys::Win32::Foundation::ERROR_NOT_FOUND { Ok(vec![]) }
                else { Err(format!("Windows could not list credentials (error {error}).")) };
        }
        let mut entries = Vec::new();
        for &item in std::slice::from_raw_parts(list, count as usize) {
            let c = &mut *item;
            wipe_blob(c);
            let target = text(c.TargetName);
            let key = format!("{}|{target}", c.Type);
            entries.push(([clean(&target), credential_kind(c.Type).into(), clean(&text(c.UserName)), key],revision(c)));
        }
        CredFree(list.cast());
        entries.sort_by_cached_key(|(e,_)| e[0].to_lowercase());
        Ok(entries)
    }
}

fn delete_credential(key: &str) -> Result<(), String> {
    let (kind, target) = key.split_once('|').ok_or("Unknown credential.")?;
    let kind: u32 = kind.parse().map_err(|_| "Unknown credential.")?;
    if unsafe { CredDeleteW(winrust_common::wide(target).as_ptr(), kind, 0) } == 0 {
        return Err("Windows refused to delete this credential.".into());
    }
    Ok(())
}

pub fn list(tab: Tab) -> Snapshot {
    match tab {
        Tab::Credentials => Ok(credentials_with_revision()?.into_iter().map(|(e,_)|e).collect()),
        Tab::Resources | Tab::Performance => Ok(vec![]),
        _ => {
            let mut rows = parse(&powershell(tab.list_script(), "")?)?;
            if tab == Tab::Computer {
                rows.splice(0..0, HUB.map(|(a, b, k)| [a.into(), b.into(), "Open".into(), k.into()]));
            }
            Ok(rows)
        }
    }
}

// Rule names are arbitrary. Tag both kinds before the list crosses the process boundary.
pub fn profile(key: &str) -> Option<&str> {
    key.strip_prefix("profile:").filter(|p| matches!(*p, "Domain" | "Private" | "Public"))
}

fn rule(key: &str) -> Result<&str, String> {
    key.strip_prefix("rule:").filter(|v| !v.is_empty()).ok_or_else(|| "Invalid firewall rule.".into())
}

const PROFILE_READ: &str = r#"
$localProfile = one @(Get-NetFirewallProfile -Name $env:WR_KEY -PolicyStore PersistentStore)
$effective = one @(Get-NetFirewallProfile -Name $env:WR_KEY -PolicyStore ActiveStore)
if ($localProfile.Name -ne $env:WR_KEY -or $effective.Name -ne $env:WR_KEY) { throw 'Unexpected profile' }
"#;

const PROFILE_ROWS: &str = r#"
row 'Profile' $effective.Name '' ''
row 'Effective' $effective.Enabled '' ''
row 'Local' $localProfile.Enabled '' ''
row 'Inbound' $effective.DefaultInboundAction '' ''
row 'Outbound' $effective.DefaultOutboundAction '' ''
row 'Local rules' $effective.AllowLocalFirewallRules '' ''
row 'Log blocked' $effective.LogBlocked '' ''
row 'Log allowed' $effective.LogAllowed '' ''
"#;

pub fn available(tab: Tab, key: &str, rows: &[Entry], elevated: bool) -> &'static [Action] {
    if tab != Tab::Firewall { return tab.actions() }
    let Some(name) = profile(key) else {
        return if rule(key).is_ok() { tab.actions() } else { &[] }
    };
    if !elevated { return &[] }
    let value = |label: &str| rows.iter().find(|r| r[0] == label).map(|r| r[1].as_str());
    if value("Profile") != Some(name) { return &[] }
    match (value("Effective"), value("Local")) {
        (Some("True"), Some("True")) => &[Action::Disable],
        (Some("False"), Some("False")) => &[Action::Enable],
        _ => &[],
    }
}

fn profile_change(action: Action) -> Result<String, String> {
    let (before, after) = match action {
        Action::Enable => ("False", "True"),
        Action::Disable => ("True", "False"),
        _ => return Err("Only Enable or Disable is available.".into()),
    };
    Ok(format!(r#"{PROFILE_READ}
if ([string]$localProfile.Enabled -ne '{before}' -or [string]$effective.Enabled -ne '{before}') {{
    throw 'State changed or policy differs'
}}
Set-NetFirewallProfile -Name $env:WR_KEY -PolicyStore PersistentStore -Enabled {after} -Confirm:$false
{PROFILE_READ}
{PROFILE_ROWS}"#))
}

fn apply_profile(name: &str, action: Action) -> Result<(), String> {
    if !winrust_common::proc::elevated() { return Err("Administrator rights are required.".into()) }
    let rows = parse(&powershell(&profile_change(action)?, name)?)
        .map_err(|_| "Could not verify the change. Check the current profile and Windows policy.")?;
    let expected = if action == Action::Enable { Action::Disable } else { Action::Enable };
    if available(Tab::Firewall, &format!("profile:{name}"), &rows, true) != [expected] {
        return Err("Local or effective state differs from the request. Check Windows policy.".into())
    }
    Ok(())
}

/// Properties of one object, as (name, value) rows.
pub fn detail(tab: Tab, key: &str) -> Snapshot {
    if tab == Tab::Credentials {
        return credentials_with_revision()?.into_iter().find(|(e,_)| e[3] == key).map(|([target, kind, user, _],rev)| {
            [("Target", target), ("Type", kind), ("User", user), ("Password", "Hidden".into()), ("Revision",rev)]
                .map(|(a, b)| [a.into(), b, String::new(), String::new()]).to_vec()
        }).ok_or_else(|| "This credential no longer exists.".into());
    }
    if tab == Tab::Firewall {
        if let Some(name) = profile(key) {
            return parse(&powershell(&format!("{PROFILE_READ}{PROFILE_ROWS}"), name)?)
        }
        return parse(&powershell(tab.detail_script(), rule(key)?)?)
    }
    parse(&powershell(tab.detail_script(), key)?)
}

/// Make one reviewed change. The caller has confirmed it with the user.
pub fn apply(tab: Tab, action: Action, key: &str) -> Result<(), String> {
    if key.is_empty() { return Err("Nothing is selected.".into()) }
    if let Some(why) = refusal(tab, action, key) { return Err(why.into()) }
    if tab == Tab::Credentials && action == Action::Delete { return delete_credential(key) }
    let key = if tab == Tab::Firewall {
        if let Some(name) = profile(key) { return apply_profile(name, action) }
        rule(key)?
    } else { key };
    let script = tab.action_script(action).ok_or("This change is not available.")?;
    powershell(script, key).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_offered_action_has_a_script_and_keys_stay_out_of_it() {
        for tab in Tab::ALL {
            for &a in tab.actions() {
                if tab == Tab::Credentials { continue }
                let script = tab.action_script(a).expect("script");
                assert!(script.contains("$env:WR_KEY") && script.contains("one @("), "{tab:?} {a:?}");
                assert!(!tab.detail_script().is_empty());
            }
        }
        assert!(Tab::Resources.actions().is_empty() && Tab::Performance.actions().is_empty());
    }
    #[test]
    fn firewall_targets_are_disjoint_and_exact() {
        assert_eq!(rule("rule:profile:Public").unwrap(), "profile:Public");
        for bad in ["rule:profile:Public", "profile:*", "profile:All", "profile:Public,Private", "Public"] {
            assert!(profile(bad).is_none());
        }
        assert!(rule("profile:Public").is_err());
        assert!(profile_change(Action::Delete).is_err());
        for name in ["Public", "Private", "Domain"] {
            let key = format!("profile:{name}");
            let mut rows = parse(format!("Profile\t{name}\t\t\nEffective\tTrue\t\t\nLocal\tTrue\t\t").as_bytes()).unwrap();
            assert!(available(Tab::Firewall, &key, &rows, false).is_empty());
            assert_eq!(available(Tab::Firewall, &key, &rows, true), &[Action::Disable]);
            rows[1][1] = "False".into();
            assert!(available(Tab::Firewall, &key, &rows, true).is_empty());
            rows[2][1] = "False".into();
            assert_eq!(available(Tab::Firewall, &key, &rows, true), &[Action::Enable]);
        }
    }

    #[test]
    fn profile_provider_is_simulated_and_stale_changes_are_rejected() {
        if std::env::var_os("GITHUB_ACTIONS").is_none() { return }
        // Shadow both cmdlets. Never touch the runner's real network settings.
        let mock = r#"
$script:state = 'True'
function Get-NetFirewallProfile($Name,$PolicyStore) {
    [pscustomobject]@{Name=$Name;Enabled=$script:state}
}
function Set-NetFirewallProfile($Name,$PolicyStore,$Enabled,$Confirm) {
    if ($Name -ne 'Private' -or $PolicyStore -ne 'PersistentStore') { throw 'wrong target' }
    $script:state = $Enabled
}
"#;
        let off = profile_change(Action::Disable).unwrap();
        let rows = parse(&powershell(&format!("{mock}{off}"), "Private").unwrap()).unwrap();
        assert_eq!(available(Tab::Firewall, "profile:Private", &rows, true), &[Action::Enable]);
        let on = profile_change(Action::Enable).unwrap();
        assert!(powershell(&format!("{mock}{on}"), "Private").is_err());
    }

    #[test]
    fn critical_services_cannot_be_stopped() {
        assert!(refusal(Tab::Services, Action::Stop, "RpcSs").is_some());
        assert!(refusal(Tab::Services, Action::Restart, "mpssvc").is_some());
        assert!(refusal(Tab::Services, Action::Start, "RpcSs").is_none());
        assert!(refusal(Tab::Services, Action::Stop, "Spooler").is_none());
        assert!(apply(Tab::Services, Action::Stop, "RpcSs").is_err());
        assert!(apply(Tab::Services, Action::Stop, "").is_err());
    }
    #[test]
    fn rows_need_four_columns() {
        let rows = parse("\u{feff}a\tb\tc\tkey\r\nbad\r\n1\t2\t3\t\r\n".as_bytes()).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0][3], "key");
        assert!(parse(b"bad").is_err());
    }
    #[test]
    fn exact_match_reaches_powershell_unharmed() {
        if std::env::var_os("GITHUB_ACTIONS").is_none() { return }
        // A hostile name is data: it matches nothing and runs nothing.
        assert!(detail(Tab::Services, "x'; Stop-Service Spooler; '*").is_err());
        let rows = detail(Tab::Services, "EventLog").expect("read-only service detail");
        assert!(rows.iter().any(|r| r[0] == "Name" && r[1].eq_ignore_ascii_case("EventLog")));
    }
    #[test]
    fn credential_round_trip_lists_names_and_deletes() {
        if std::env::var_os("GITHUB_ACTIONS").is_none() { return }
        use windows_sys::Win32::Security::Credentials::{CredWriteW, CRED_PERSIST_SESSION, CRED_TYPE_GENERIC};
        let target = format!("WinRust-test-{}", std::process::id());
        let mut name = winrust_common::wide(&target);
        let mut secret = *b"not-shown";
        let mut c: CREDENTIALW = unsafe { std::mem::zeroed() };
        c.Type = CRED_TYPE_GENERIC;
        c.TargetName = name.as_mut_ptr();
        c.CredentialBlob = secret.as_mut_ptr();
        c.CredentialBlobSize = secret.len() as u32;
        c.Persist = CRED_PERSIST_SESSION;
        assert_ne!(unsafe { CredWriteW(&c, 0) }, 0);
        let key = format!("{CRED_TYPE_GENERIC}|{target}");
        let rows = detail(Tab::Credentials, &key).expect("listed");
        assert!(rows.iter().all(|r| !r[1].contains("not-shown")));
        apply(Tab::Credentials, Action::Delete, &key).unwrap();
        assert!(detail(Tab::Credentials, &key).is_err());
    }
}
