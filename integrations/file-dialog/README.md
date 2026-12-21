# WinRust File Dialog Compatibility — isolated P1 prototype

This is an explicit opt-in Windows COM client prototype, not a system-wide file-dialog replacement. It supplies real SDK `IFileDialog`, `IFileSaveDialog` and `IFileOpenDialog` interface objects to its own standalone client. The WinRust picker is used for a bounded local filesystem request. The caller receives a real shell item (or item array); the adapter never writes, opens or truncates selected files.

## Exercise on Windows (normal user)

Install a build containing the Settings component or build the workspace. From a normal PowerShell window:

```powershell
& "$env:ProgramFiles\rust-settings\winrust-dialog-compat.exe" --save
& "$env:ProgramFiles\rust-settings\winrust-dialog-compat.exe" --open --multi
& "$env:ProgramFiles\rust-settings\winrust-dialog-compat.exe" --folder
& "$env:ProgramFiles\rust-settings\winrust-dialog-compat.exe" --save --system
```

The console prints the selected path(s) and, for save, the file-type index. No file is created, including a new name. Click the filter button to cycle caller-provided groups; the proposed extension changes with the selected group. Test a new name, existing ordinary file (review/confirm or go back), a Unicode name, Ctrl-click up to 64 existing files, cancel/close, and a local folder. Use a disposable scratch folder. `--system` is the explicit native Windows comparison. No registry modifications or elevation are needed. A client can choose the backend at construction; unsupported configuration setters return E_NOTIMPL, and the configuration helper reapplies pure setters to a fresh system dialog before any UI opens. Cancellation and runtime errors never trigger a second dialog.

## Boundaries and next gate

- Supports ordinary drive paths, bounded extension groups, a default extension and directory, single/multiple Open, Save, Folder, caller title, real ShellItem results and overwrite review (the caller owns the actual write). Save result for a new filename uses filesystem bind metadata; no placeholder is created. No new-folder creation inside this adapter.
- The prototype owns its own window and message loop. Foreign modal owner HWNDs, custom controls/events, custom labels/places, property stores, Shell namespace/UNC, unknown flags and legacy GetOpenFileName/GetSaveFileName are not implemented as native WinRust paths. Unsupported setters are not silently treated as successes.
- No existing Windows CLSID is registered, no DLL is injected, no security controls are bypassed and the stock Firefox/Chrome/Office dialogs are unchanged. The existing opt-in Firefox preview remains separate. An application explicitly integrating this adapter must use its own appropriate STA/UI lifecycle; a production broker, foreign-window modality, robust cancellation/events and comprehensive cross-application testing are required before considering a supported integration. The classic Win32 functions and WinUI/UWP pickers are separate work.
- Installer/updater remove/refresh the prototype with Settings; it is never launched automatically. Existing helper payloads are mapped to the same Settings folder.

CI exercises the actual SDK interface QI, setters/rejection, pure selection contracts, shell-item conversion for a non-existing save path and arrays, the opt-in fallback and owned picker filter model. Desktop UI acceptance remains manual.
