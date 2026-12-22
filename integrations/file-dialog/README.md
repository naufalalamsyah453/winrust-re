# WinRust file dialogs for other applications

Install Settings with WinRust REfork 0.8.38. Run the client as a normal user. Each request runs in its own process. The application retains responsibility for opening or writing the selected path.

## Cross-application assistance (development branch)

Enable **Bar settings → Integration → WinRust file dialogs** to use the WinRust picker alongside recognized Windows dialogs. It is on by default in the next release; turn the switch off to keep only the Windows dialogs. The bar checks the foreground window for a standard dialog, an English or Indonesian Open, Save or folder title and a matching file-name field. A normal-user helper displays the receiving executable and lets you choose one local path. The helper checks the window, process, thread and field again before filling the path. Confirm in the original application. Cancel to keep using that dialog. No automatic submission, injection, file copying, system class overrides or clipboard transfers.

This is separate from the direct integrations below. Applications that draw their own controls, windows with different captions or identifiers and higher-integrity dialogs may be unsupported. The original application retains its filters, overwrite prompts and validation. Disable the switch to stop the companion.

## Python and Tkinter

Copy `winrust_dialog.py` and `winrust_tk.py` next to your application. For a real application example run `py winrust_tk.py` from this directory with Python 3.10+ and IDLE installed. Try File → Open and Save As. Launch IDLE normally to revert. This leaves Python, Windows and other applications unchanged.

```python
from tkinter import Tk, filedialog
from winrust_tk import enabled

root = Tk()
with enabled():
    paths = filedialog.askopenfilenames(parent=root, filetypes=[("Text", "*.txt")])
    destination = filedialog.asksaveasfilename(parent=root, defaultextension=".txt")
    folder = filedialog.askdirectory(parent=root, mustexist=True)
root.destroy()
```

The adapter disables the calling Tk window and continues to dispatch Tk events. Closing the picker returns the usual empty value. An optional `enabled(accept=callback)` receives a Selection before the path is returned. Returning false vetoes the selection. Leaving the context restores the original dialog methods, even on failure. Unsupported Tk options or a missing broker use Tk’s stock dialog before UI opens. A broker error is reported to the caller without a second prompt. To call directly use `winrust_dialog.choose` with an optional Tk parent. Tests run with `python -B -m unittest` here.

## Windows Forms

Include `WinRustDialogs.cs` in a .NET 6+ WinForms project. Call from an async form event handler. Pass a cancellation token to abort the request. The owner stays responsive, is disabled during selection and is restored on return or error. Closing it cancels the child. Bind your validation handler with the optional `accept` argument. For example:

```csharp
var result = await WinRust.Dialogs.ChooseAsync(this, "multiple", "Select documents",
    filter: "Text|*.txt;*.md|All files|*.*");
if (result != null) listBox1.Items.AddRange(result.Paths);
```

To roll back, restore the original OpenFileDialog or SaveFileDialog call. The client chooses the backend before showing UI. Applications requiring virtual folders, legacy hooks or custom native controls should keep their system dialog.

## Other clients

Start the installed `rust-settings/winrust-dialog-compat.exe --broker-v1` using its absolute path. Send a single UTF-8 request through stdin and close the pipe. Use LF after each field, no BOM, no control characters, at most 65536 bytes. Fields in order are mode (`open`, `multiple`, `save`, `folder`), title, absolute local directory or blank, suggested leaf or blank, save extension without dot or blank, one-based filter index (1 by default), then up to 16 pairs of label and pattern (e.g. `*.png;*.jpg`). Omit filters for folders. Read stdout through EOF. Exit zero returns `CANCEL` or `OK index count` followed by one absolute path per line. Reject a nonzero exit or malformed response. Do not invoke a shell with the selected paths. A client may cancel by terminating its own child. Restore the owner window in a finally block.

## SDK harness

## Exercise on Windows (normal user)

Install a build containing the Settings component or build the workspace. From a normal PowerShell window:

```powershell
& "$env:ProgramFiles\rust-settings\winrust-dialog-compat.exe" --save
& "$env:ProgramFiles\rust-settings\winrust-dialog-compat.exe" --open --multi
& "$env:ProgramFiles\rust-settings\winrust-dialog-compat.exe" --folder
& "$env:ProgramFiles\rust-settings\winrust-dialog-compat.exe" --save --system
```

The console prints the selected path(s) and, for save, the file-type index. No file is created, including a new name. Click the filter button to cycle caller-provided groups; the proposed extension changes with the selected group. Test a new name, existing ordinary file (review/confirm or go back), a Unicode name, Ctrl-click up to 64 existing files, cancel/close, and a local folder. Use a disposable scratch folder. `--system` is the explicit native Windows comparison. No registry modifications or elevation are needed. A client can choose the backend at construction; unsupported configuration setters return E_NOTIMPL, and the configuration helper reapplies pure setters to a fresh system dialog before any UI opens. Cancellation and runtime errors never trigger a second dialog.

## Scope

- Supports ordinary drive paths, bounded extension groups, a default extension and directory, single/multiple Open, Save, Folder, caller title, real ShellItem results and overwrite review (the caller owns the actual write). Save result for a new filename uses filesystem bind metadata; no placeholder is created. No new-folder creation inside this adapter.
- The isolated renderer owns its own window and message loop. Foreign modal owner HWNDs, custom controls/events, custom labels/places, property stores, Shell namespace/UNC, unknown flags and legacy GetOpenFileName/GetSaveFileName are not implemented as native WinRust paths. Unsupported setters are not silently treated as successes.
- No existing Windows CLSID is registered, no DLL is injected, no security controls are bypassed and the stock Firefox/Chrome/Office dialogs are unchanged. The existing opt-in Firefox preview remains separate. Application modality and selection veto are handled in the Tk adapter. Unsupported native COM customizations still require the system backend. The classic Win32 functions and WinUI/UWP pickers are separate work.
- Installer/updater remove/refresh the broker with Settings; it is never launched automatically. Existing helper payloads are mapped to the same Settings folder.

CI exercises the actual SDK interface QI, setters/rejection, pure selection contracts, shell-item conversion for a non-existing save path and arrays, the opt-in fallback and owned picker filter model. Desktop UI acceptance remains manual.
