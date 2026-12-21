# Explicit, per-user registration. Run as the normal Firefox user, not admin.
param([switch]$Unregister)
$ErrorActionPreference = 'Stop'
$principal = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
if ($principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'Run this script from a non-elevated PowerShell window.'
}
$hostName = 'winrust.firefox_picker'
$hostExe = Join-Path $env:ProgramFiles 'rust-settings\winrust-firefox-host.exe'
$dir = Join-Path $env:LOCALAPPDATA 'WinRust\FirefoxPicker'
$manifest = Join-Path $dir 'native-host.json'
$keyPath = 'Software\Mozilla\NativeMessagingHosts\' + $hostName
$root = [Microsoft.Win32.Registry]::CurrentUser
$old = $root.OpenSubKey($keyPath)
try {
    if ($old -and ($old.GetValue('') -ne $manifest -or $old.SubKeyCount -ne 0 -or $old.ValueCount -ne 1)) {
        throw 'An unrelated native host registration already exists; nothing changed.'
    }
} finally {
    if ($old) { $old.Dispose() }
}
if ($Unregister) {
    if ($old) { $root.DeleteSubKey($keyPath, $false) }
    if (Test-Path -LiteralPath $manifest -PathType Leaf) {
        $existing = Get-Content -LiteralPath $manifest -Raw | ConvertFrom-Json
        if ($existing.name -eq $hostName -and $existing.path -eq $hostExe -and
            @($existing.allowed_extensions).Count -eq 1 -and $existing.allowed_extensions[0] -eq 'firefox-picker@winrust-re.local') {
            Remove-Item -LiteralPath $manifest
        }
    }
    Write-Host 'WinRust Firefox native host registration removed. Browser downloads have not been touched.'
    exit
}
if (!(Test-Path -LiteralPath $hostExe -PathType Leaf)) {
    throw 'Install the WinRust Settings component containing winrust-firefox-host.exe first.'
}
New-Item -ItemType Directory -Path $dir -Force | Out-Null
if (Test-Path -LiteralPath $manifest) {
    $existing = Get-Content -LiteralPath $manifest -Raw | ConvertFrom-Json
    if ($existing.name -ne $hostName -or $existing.path -ne $hostExe -or
        @($existing.allowed_extensions).Count -ne 1 -or $existing.allowed_extensions[0] -ne 'firefox-picker@winrust-re.local') {
        throw 'Unrelated native manifest exists; nothing changed.'
    }
}
$entry = @{
    name = $hostName
    description = 'WinRust native image picker'
    path = $hostExe
    type = 'stdio'
    allowed_extensions = @('firefox-picker@winrust-re.local')
}
[IO.File]::WriteAllText($manifest, ($entry | ConvertTo-Json -Compress), [Text.UTF8Encoding]::new($false))
$key = $root.CreateSubKey($keyPath)
try { $key.SetValue('', $manifest, [Microsoft.Win32.RegistryValueKind]::String) }
finally { $key.Dispose() }
Write-Host 'WinRust Firefox native host registered for this user. Install the opt-in Firefox add-on next.'
