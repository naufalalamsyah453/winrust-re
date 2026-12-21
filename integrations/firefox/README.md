# WinRust Image Picker for Firefox — opt-in preview

This extension adds **Save image as (WinRust)…** to an image's Firefox context menu. It does not replace or conceal Firefox's built-in Save Image As, global COM classes, DLLs, file dialogs, or other third-party applications. Firefox handles the HTTP(S) download with its usual checks; the WinRust host shows the existing Rust picker and exports the captured image only after an explicit local target selection.

## Test on Windows

1. Install/update the WinRust **Settings** component from a build containing `winrust-firefox-host.exe`.
2. Download the contents of this directory (including `manifest.json`, `background.js`, and `Register-FirefoxPicker.ps1`). Review the registration script. In a normal, non-administrator PowerShell window, run `.\Register-FirefoxPicker.ps1` under your usual script policy. This creates one per-user Firefox native messaging registration allowlisting this add-on ID; no global registry or Firefox security settings change.
3. In Firefox, open `about:debugging#/runtime/this-firefox`, choose **Load Temporary Add-on**, then select `manifest.json`. This is an unsigned developer preview, removed when Firefox restarts. A persistent install on ordinary Firefox requires Mozilla add-on signing; WinRust's signed installer is not an XPI signature. Do not disable Firefox's signing/security checks.
4. Use Firefox's default Windows Downloads location; right-click an ordinary web image → **Save image as (WinRust)…**. Firefox first downloads into `Downloads\WinRust image staging\<unique-id>\image.bin`. The native picker proposes an extension based on the actual image signature, not the URL. Choose a **new** file in an ordinary local folder supporting NTFS alternate streams; existing files are refused. Verify file bytes, extension and Internet zone marker. Use Cancel, then confirm no destination was created.
5. Remove the temporary add-on and run the same registration script with `-Unregister` to opt out. Uninstalling Settings removes the helper; unregister the per-user browser entry separately. No browser download or staging file is automatically removed; review and manually remove staging files you no longer need.

## Bounds and security

- HTTP(S) only; private browsing, data/blob URLs, SVG and unknown image signatures are not supported. Firefox container tabs are refused (default cookie store only). The cookies permission is used to identify/pass this store, not to read cookies; no website host permissions are requested.
- PNG, JPEG, GIF, WebP, BMP, TIFF and basic AVIF signatures; maximum exported image size 32 MiB. The signature check is not full decoding or a malware scan.
- Only normal, completed downloads from Firefox are admitted; stage must have the exact generated token path under Windows' known Downloads folder, ordinary locked directories, ordinary single-link file and matching size. No arbitrary source path, commands, URL execution, write delegation to an elevated process, or overwriting existing targets.
- The exported file receives a conservative Internet security marker (ZoneId=3) **before publication**; a destination that cannot store it is refused. The original Firefox staging download, including its actual security metadata, remains untouched. The staging copy also remains on cancellation or failure.
- One export at a time; the browser's built-in workflow remains available independently.

Regression tests: `node integrations/firefox/background.test.cjs` and the Windows workspace tests. Real Firefox/Windows desktop, provider, signing/distribution and custom-browser-folder acceptance remain open.
