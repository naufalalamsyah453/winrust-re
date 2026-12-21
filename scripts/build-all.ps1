# Full build: every plugin into payload\, then the launcher with all of them embedded (one self-contained exe).
#   powershell -ExecutionPolicy Bypass -File scripts\build-all.ps1
# Close a running plugin-launcher.exe first.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
& "$PSScriptRoot\build-plugins.ps1"
Push-Location $root
try { cargo build --release -p plugin-launcher; if ($LASTEXITCODE) { throw 'launcher build failed' } } finally { Pop-Location }
if ($env:GITHUB_ACTIONS -eq "true") {
    # The optional client adapters are built and tested separately from the native payload.
    Push-Location "$root\integrations\file-dialog"
    try {
        dotnet build WinRustDialogs.csproj -c Release
        if ($LASTEXITCODE) { throw "WinForms client failed" }
        python -B -m unittest discover
        if ($LASTEXITCODE) { throw "Tk dialog adapter failed" }
    } finally { Pop-Location }
}
Write-Host "done: $root\target\release\plugin-launcher.exe"
