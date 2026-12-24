//! topbar: the bottom bar instead of the taskbar, plus reshell hotkeys and the PowerShell profile block.
use crate::*;

pub(crate) fn bar_dir() -> PathBuf {
    program_files().join("topbar")
}

pub(crate) const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

// topbar.cfg next to topbar.exe (the bar re-reads it every few seconds). Missing file = OneDrive hidden.
pub(crate) fn cfg_path() -> PathBuf {
    bar_dir().join("topbar.cfg")
}

pub(crate) fn od_hidden() -> bool {
    fs::read_to_string(cfg_path()).map_or(true, |c| !c.contains("hide_onedrive=0"))
}

pub(crate) fn set_od_hidden(v: bool) -> Result<(), String> {
    fs::create_dir_all(bar_dir()).and_then(|_| fs::write(cfg_path(), format!("hide_onedrive={}\n", v as u8))).map_err(|e| e.to_string())
}

// PowerShell profile block (profile.ps1 next to this file: zoxide, grep->rg, ll->eza, cat->bat) that lives exactly as long as topbar is installed.
// Written to Windows PowerShell 5.1 and, if installed, pwsh 7 (each has its own $PROFILE).
// The profile is the signed-in user's (session.rs), also when UAC was answered with another administrator.
pub(crate) fn ps_strip() -> String {
    format!(r"{} $t=[string]$(if(Test-Path $p){{Get-Content $p -Raw}}); $t=[regex]::Replace($t,'(?s)# >>> topbar >>>.*?# <<< topbar <<<\r?\n?','');", profile_path())
}
pub(crate) const PS_BLOCK: &str = include_str!("profile.ps1");
pub(crate) const SHELLS: [&str; 2] = ["powershell", "pwsh"];

pub(crate) fn profile_install() -> Result<(), String> {
    shells_run(&format!("{}$b=@'\n{PS_BLOCK}'@; New-Item -Force -ItemType Directory (Split-Path $p) | Out-Null; Set-Content $p ($t.TrimEnd() + [Environment]::NewLine + $b) -Encoding utf8", ps_strip()))
}

pub(crate) fn profile_uninstall() -> Result<(), String> {
    // delete the file if nothing but our block was in it
    shells_run(&format!("{} if($t.Trim()){{Set-Content $p $t -Encoding utf8}}elseif(Test-Path $p){{Remove-Item $p}}", ps_strip()))
}

/// Runs `script` in every shell. Only the first (always present) can fail the call: a missing pwsh is not an error.
pub(crate) fn shells_run(script: &str) -> Result<(), String> {
    let r = run(SHELLS[0], &["-NoProfile", "-Command", script]);
    let _ = run(SHELLS[1], &["-NoProfile", "-Command", script]);
    r
}

pub(crate) fn bar_install() -> Result<(), String> {
    with_payload(&["topbar.exe", "rs-du.exe", "reshell.exe", "rs-launcher.exe", crate::update::SHIM_DLL], |d| {
        let dst = bar_dir().join("topbar.exe");
        let _ = run("taskkill", &["/f", "/im", "topbar.exe"]);
        fs::create_dir_all(bar_dir()).map_err(|e| e.to_string())?;
        put(&d.join("rs-launcher.exe"), &bar_dir().join("winrust-run.exe"))?;
        put(&d.join("topbar.exe"), &dst)?;
        // the file-picker shim: applications that have it loaded keep it locked, so the old copy is moved aside first (a loaded DLL can
        // be renamed, not overwritten); a copy that still cannot be written is a warning, not a failed bar
        let shim = bar_dir().join(crate::update::SHIM_DLL);
        if shim.exists() {
            let old = shim.with_extension("dll.old");
            let _ = fs::remove_file(&old);
            let _ = fs::rename(&shim, &old);
        }
        soft(t!("файловый диалог WinRust не обновлён", "the WinRust file dialog shim was not written", ja: "WinRust のファイルダイアログ用 DLL を書き込めませんでした", pt: "a DLL do seletor de arquivos do WinRust não foi gravada", zh: "WinRust 文件对话框组件未写入"), put(&d.join(crate::update::SHIM_DLL), &shim));
        fs::create_dir_all(tm_dir()).map_err(|e| e.to_string())?;
        put(&d.join("rs-du.exe"), &tm_dir().join("rs-du.exe"))?; // topbar menu "Чистильщик диска"
        let rsh = bar_dir().join("reshell.exe"); // Win+1/2/3 desktop hotkeys, no args = hotkeys
        let _ = run("taskkill", &["/f", "/im", "reshell.exe"]);
        put(&d.join("reshell.exe"), &rsh)?;
        if logon_task("reshell", &rsh) {
            let _ = run("reg", &["delete", RUN_KEY, "/v", "reshell", "/f"]);
        } else {
            run("reg", &["add", RUN_KEY, "/v", "reshell", "/t", "REG_SZ", "/d", &format!("\"{}\"", rsh.display()), "/f"])?; // fallback
        }
        let _ = winrust_common::launch::program(&rsh.to_string_lossy());
        run(dst.to_str().unwrap(), &["--restore"])?; // clean state in case a killed instance left the taskbar hidden
        // The bar runs elevated (a task with the highest run level starts it at logon without a UAC prompt): that lets it close
        // elevated windows and click elevated apps' tray icons. It starts everything else through explorer, i.e. unelevated.
        // Fallback when the task cannot be made: the plain Run key and a normal-rights bar.
        let task = format!("{} Register-ScheduledTask -TaskName topbar -Force -Action (New-ScheduledTaskAction -Execute '{}') -Trigger (New-ScheduledTaskTrigger -AtLogOn -User $u) -Principal (New-ScheduledTaskPrincipal -UserId $u -LogonType Interactive -RunLevel Highest) -Settings (New-ScheduledTaskSettingsSet -Priority 4 -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero)) | Out-Null", task_user(), dst.display());
        if run("powershell", &["-NoProfile", "-Command", &task]).is_ok() && run("schtasks", &["/run", "/tn", "topbar"]).is_ok() {
            let _ = run("reg", &["delete", RUN_KEY, "/v", "topbar", "/f"]);
        } else {
            WARN.lock().unwrap().push(t!("задача topbar не создана: запуск через Run, без прав администратора", "topbar task was not created: it starts via Run, without administrator rights", ja: "topbar タスクを作成できませんでした: 管理者権限なしで Run 経由で起動します", pt: "a tarefa topbar não foi criada: ela inicia pelo Run, sem direitos de administrador", zh: "topbar 计划任务未创建：它将通过 Run 启动，没有管理员权限").into());
            run("reg", &["add", RUN_KEY, "/v", "topbar", "/t", "REG_SZ", "/d", &format!("\"{}\"", dst.display()), "/f"])?;
            let _ = winrust_common::launch::program(&dst.to_string_lossy()); // normal user token, like rs-launcher
        }
        soft(t!("профиль PowerShell не записан", "PowerShell profile was not written", ja: "PowerShell プロファイルを書き込めませんでした", pt: "o perfil do PowerShell não foi gravado", zh: "PowerShell 配置文件未写入"), profile_install()); // a shell nicety, must not fail the bar install
        Ok(())
    })
}

/// What the installed bar is asked when it is removed (uninstall, "Remove all", rollback): the taskbar back and every hidden window
/// of its desktops shown.
const UNINSTALL_RESTORE: [&str; 2] = ["--restore", "--show-hidden"];

/// The two system file dialogs the Settings switch can point at the bar (the same CLSIDs as `picker_override.rs` of rust-settings).
const PICKER_CLSIDS: [&str; 2] = ["{DC1C5A9C-E88A-4dde-A5A1-60F82A20AEF7}", "{C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}"];

/// Takes the file-picker override back for the signed-in user: with the bar and its shim gone, an entry left in HKCU would make every
/// application's Open and Save dialog fail. Only entries that point at the bar are touched; a CLSID key is removed when nothing else
/// is under it.
pub(crate) fn picker_override_remove() {
    for clsid in PICKER_CLSIDS {
        let base = format!(r"HKCU\Software\Classes\CLSID\{clsid}");
        let ours = out("reg", &["query", &format!(r"{base}\LocalServer32"), "/ve"]).is_ok_and(|q| q.to_lowercase().contains("topbar.exe"));
        if !ours {
            continue;
        }
        for sub in ["LocalServer32", "InprocServer32"] {
            let _ = run("reg", &["delete", &format!(r"{base}\{sub}"), "/f"]);
        }
        let prefix = format!(r"{}\", base.to_lowercase());
        if out("reg", &["query", &base]).is_ok_and(|q| !q.lines().any(|l| l.trim().to_lowercase().starts_with(&prefix))) {
            let _ = run("reg", &["delete", &base, "/f"]);
        }
    }
}

pub(crate) fn bar_uninstall() -> Result<(), String> {
    picker_override_remove();
    let _ = run("reg", &["delete", RUN_KEY, "/v", "topbar", "/f"]);
    let _ = run("schtasks", &["/delete", "/tn", "topbar", "/f"]);
    let _ = run("reg", &["delete", RUN_KEY, "/v", "reshell", "/f"]);
    let _ = run("schtasks", &["/delete", "/tn", "reshell", "/f"]);
    let _ = run("taskkill", &["/f", "/im", "reshell.exe"]);
    let _ = run("taskkill", &["/f", "/im", "topbar.exe"]);
    let _ = profile_uninstall();
    let bar = bar_dir().join("topbar.exe");
    // a killed bar cannot restore the taskbar itself; the bar goes for good, so the windows it hid for its own desktops are shown
    // too (the update above runs a plain --restore: the new bar takes them back onto their desktops)
    let r = if bar.is_file() { run(bar.to_str().unwrap(), &UNINSTALL_RESTORE) } else { Ok(()) };
    let r = r.and_then(|()| winrust_common::proc::repair_shell_explorer().map_err(|e| e.to_string()));
    // topbar.exe is the only thing that can show the taskbar again, and its presence is what marks the plugin installed: a failed
    // restore keeps it, so the uninstall can be repeated instead of leaving the taskbar hidden with nothing to undo it
    if r.is_ok() {
        let _ = fs::remove_dir_all(bar_dir());
    }
    cleaner_release(tm_dir().join("rtaskmgr-win32.exe").is_file());
    r
}
