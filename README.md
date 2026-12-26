<p align="center"><img src="assets/logo.svg" alt="WinRust REfork logo" width="112"></p>
<h1 align="center">WinRust REfork</h1>
<p align="center"><strong>A modular desktop shell for Windows 10 and 11, built in Rust.</strong></p>

<p align="center">
  <img alt="Windows 10 and 11, x64" src="https://img.shields.io/badge/Windows-10%20%7C%2011%20x64-087f88?style=flat-square&logo=windows&logoColor=white&labelColor=071558">
  <img alt="Written in Rust, 2024 edition" src="https://img.shields.io/badge/Rust-2024%20edition-087f88?style=flat-square&logo=rust&logoColor=white&labelColor=071558">
  <img alt="License: MIT or Apache-2.0" src="https://img.shields.io/badge/license-MIT%20%7C%20Apache--2.0-087f88?style=flat-square&labelColor=071558">
  <a href="https://github.com/naufalalamsyah453/winrust-refork/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/naufalalamsyah453/winrust-refork?style=flat-square&label=release&color=087f88&labelColor=071558"></a>
  <a href="https://github.com/naufalalamsyah453/winrust-refork/releases"><img alt="Downloads of every release" src="https://img.shields.io/github/downloads/naufalalamsyah453/winrust-refork/total?style=flat-square&color=087f88&labelColor=071558"></a>
  <a href="https://github.com/naufalalamsyah453/winrust-refork/stargazers"><img alt="GitHub stars" src="https://img.shields.io/github/stars/naufalalamsyah453/winrust-refork?style=flat-square&color=087f88&labelColor=071558"></a>
</p>

<p align="center">
  <sub>English · <a href="README.ru.md">Русский</a> · <a href="README.ja.md">日本語</a> · <a href="README.pt-BR.md">Português (Brasil)</a> · <a href="README.zh.md">简体中文</a></sub>
</p>

<p align="center">
  Choose which parts of the desktop to replace, from the taskbar and Start menu to Explorer, Search and Settings.
  Keep Windows Explorer as your shell or switch to Rust Explorer.
</p>

<p align="center">
  <a href="https://github.com/naufalalamsyah453/winrust-refork/releases/latest"><strong>Download WinRust REfork</strong></a>
  · <a href="#install">Install and remove</a>
  · <a href="#features">Features</a>
  · <a href="#development-status">Development</a>
  · <a href="#build">Build</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/hero-light.webp">
    <img src="docs/screenshots/hero.webp" width="960" alt="The WinRust REfork Start launcher covering the screen: three desktops in a row at the top, the search field, tabs of apps, a grid of apps with folders among them, the files opened last, and the bar along the bottom">
  </picture>
</p>

<p align="center"><sub>Every picture on this page is drawn by the programs themselves, headless, from their demo data (<a href="scripts/readme-shots.py">scripts/readme-shots.py</a>), and follows your GitHub theme.</sub></p>

> [!WARNING]
> WinRust REfork turns off Windows Search, hides the taskbar and can take Explorer's place as the shell. The exe is not code-signed, so SmartScreen will warn you. A restore point is made before install if System Protection is on, and every change is undone on uninstall, but try it on a spare machine or a VM first.
>
> **Download only from [GitHub Releases](https://github.com/naufalalamsyah453/winrust-refork/releases).** WinRust REfork has no website: `winrust.com` is not ours.

## Development status

**Continuing development?** Read the [handoff and copy-ready prompt in Indonesian](docs/HANDOFF.md) before editing. Check [PR #4](https://github.com/naufalalamsyah453/winrust-refork/pull/4) and start from main after it lands.

| Milestone | Scope as of 22 December 2026 |
| --- | --- |
| [v0.8.37](https://github.com/naufalalamsyah453/winrust-refork/releases/tag/v0.8.37) | Published from [PR #3](https://github.com/naufalalamsyah453/winrust-refork/pull/3). P0 baseline and the P1 features below. |
| [v0.8.38](https://github.com/naufalalamsyah453/winrust-refork/releases/tag/v0.8.38) | Administration, interactive DxDiag routing, standard file dialog assistance and multiselect. |
| [v0.8.39](https://github.com/naufalalamsyah453/winrust-refork/releases/tag/v0.8.39) – [v0.8.43](https://github.com/naufalalamsyah453/winrust-refork/releases/tag/v0.8.43) | DxDiag COM fix, emoji picker at the caret with colour emoji and a custom shortcut (1,898 emoji from 0.8.43), Font viewer, screenshot and file picker fixes. |
| [v0.8.44](https://github.com/naufalalamsyah453/winrust-refork/releases/tag/v0.8.44) | Update progress bar in Bar settings → Updates. |
| v0.8.45 | The original file dialog is hidden on its show event, so it blinks far less before the WinRust picker. |
| v0.8.46 | The WinRust file picker uses icon buttons like the file manager (back, home, up, go, grid or list view, new folder, page arrows); each has a tooltip. |
| v0.8.47 | Several files can be picked again: the picker waits for the dialog's file view before deciding. After a choice the original dialog stays out of sight until it closes (it only returns when it asks something, such as replacing a file). |
| v0.8.48 | Settings → About has a row that opens Windows Security's own exclusions page, so you can add one yourself. WinRust never adds, reads or changes an exclusion itself. |
| v0.8.49 | Fixed that row: the click did nothing (its link scheme was not allow-listed). Reworded it around WinRust specifically, and it now names the exact folder to add. |
| v0.8.62 | Phones and cameras (MTP/PTP) are listed in the sidebar like drives and open straight inside; a short version of the desktop right-click menu (bar settings → "Desktop right-click menu"). |
| v0.8.61 | Removable drives open straight in WinRust Explorer (AutoPlay action of the signed-in user); the built-in video wallpaper is removed. |
| v0.8.60 | Installer back to its old size (the emoji font was copied into every program since v0.8.43; now only the top bar carries it). Video wallpaper: trim and preview window, errors shown and logged. "Open in folder" also covers the `explore` verb. |
| v0.8.59 | "Open with" window redone: a short list of apps (name and path), Browse…, Enter / double click to open, and a switch "Always use this app for .ext files" (kept in WinRust only; Windows' file associations are not touched). |
| v0.8.58 | Built-in video wallpaper (Settings → Personalization): a short loop decoded by the graphics card, 15 / 24 / 30 pictures a second, paused when a full-screen program or maximized window covers the desktop, the PC is locked or Battery Saver is on. |
| v0.8.57 | The Updates card in Settings draws the WinRust REfork logo of the README (navy tile, teal panes, pale R) instead of the old blue squares with an R. |
| v0.8.56 | File manager: dragging a column edge in a narrow window now resizes the column left of the edge instead of its neighbour. |
| v0.8.50 | **Experimental, off by default:** a Settings switch ("WinRust file picker instead of the built-in one") that makes the WinRust picker answer the Open and Save dialogs of other applications through a per-user COM override (UAC prompt; nothing in Windows Security is touched). Not yet tried on a real desktop: if applications cannot open a file dialog after turning it on, turn the switch off in Settings. |
| v0.8.51 | Fixed the switch above: it pointed the registry override at `%ProgramFiles%\WinRust\topbar.exe`, which does not exist — the bar installs at `%ProgramFiles%\topbar\topbar.exe`. The override now points at the right file, so the running bar's COM server actually matches it. |
| v0.8.52 | Removed the "Exclude the WinRust folder" row from About (opened Windows Security's exclusions page). |
| v0.8.53 | **Experimental:** the file-picker switch now also registers a small in-process DLL (`winrust_dialog_shim.dll`, next to the bar) so applications that ask for the dialog in-process — not only through a separate process — get the WinRust picker. It hands the request to the running bar and falls back to Windows' own dialog whenever it cannot. Removing WinRust now also removes the switch's registry entries. Not yet tried on a real desktop. |
| v0.8.55 | Start menu animation option (Zoom / Slide up from the bottom and back down). Minimize / restore animation now draws the window itself (`PrintWindow`), so windows lying on top of it no longer get frozen into the shrinking picture. |
| v0.8.54 | The version the bar's panel and Settings show is now the newer of the updater's `version.txt` and the build itself: installing a release by hand no longer leaves the old number on screen. |
| Next | Desktop checks of the COM file picker (events, customization), P3 and wider picker compatibility. Third-party notifications remain deferred. |

### Changes in v0.8.62

- **Portable devices in the list.** A connected phone or camera now appears in the file manager's sidebar under the drives, with its name; a click opens the device browser already inside it. The old "Portable devices…" row is gone. Devices still have no drive letter, so they are not folders of This PC's list or of the address bar.
- **Short desktop menu.** The bar's settings have "Desktop right-click menu: Full / Simple". Simple is one list of about 230 x 300 px (New folder, New text file, Paste, Refresh, Display settings, Personalize, Properties, Open terminal here) instead of the 300 x 600 box.

### Changes in v0.8.61

- **Removable drives.** WinRust registers its own AutoPlay action for the signed-in user ("Open folder in WinRust Explorer") and chooses it for the events of a drive that was just plugged in, so a USB drive or card opens in WinRust Explorer at once, with no AutoPlay pop-up and no Windows Explorer window. What was chosen before is kept and put back on uninstall. `update all` applies it to an existing install. Phones and cameras that use MTP/PTP are not covered.
- **Video wallpaper removed.** The built-in video wallpaper, its trimmer and its Settings group are gone (v0.8.58–v0.8.60). Wallpaper pictures and the detection of third-party live-wallpaper programs are unchanged; the old `video-wallpaper.txt` and `.log` in `%LOCALAPPDATA%\WinRust` are no longer used and can be deleted.

### Changes in v0.8.60

- **Installer size.** `WinRust.exe` grew from about 30 MB to about 107 MB at v0.8.43: the 4.4 MB colour emoji font was embedded in the shared UI crate, so each of the ~16 programs that use it carried its own copy, and the installer carries all of them. The font now lives in the top bar only (`plugins/topbar/fonts`); other programs use the system "Segoe UI Emoji" font for emoji.
- **Video wallpaper.** New "Trim and preview" window (opens after choosing a file, or from Settings): a picture, a timeline with start and end handles, Preview/Pause, Whole video, Save. Only the chosen part loops. A video that cannot be decoded now says why in that window and in `%LOCALAPPDATA%\WinRust\video-wallpaper.log`.
- **Open in folder.** The folder handler now also covers the `explore` verb of Directory, Folder and Drive, and `update` rewrites the verbs when the folder handler is WinRust's. Programs that start `explorer.exe /select,…` themselves still reach Windows Explorer.

### Changes in v0.8.59

- **Open with / Choose another app**: no more path field and paging. One list of apps (name, with its path under it; wheel and arrow keys scroll), the one used before is selected first, double click or Enter opens. **Browse…** adds a program that is not on the list.
- **Always use this app for .ext files**: a switch under the list. It is WinRust's own choice (`%LOCALAPPDATA%\WinRust\open-with.txt`) and is used when a file is opened from the file manager or the desktop. Windows' file associations are not changed (they are guarded by Windows and a shell program should not rewrite them). Opening with the switch off clears an earlier choice for that kind of file.

### Changes in v0.8.58

  - Decoding runs on the graphics card's decoder when there is one (Media Foundation with a Direct3D 11 device); a PC without a usable decoder falls back to software decoding by itself.
  - It costs nothing while nobody can see it: it pauses for a full-screen program, a maximized window in front, the lock screen and Battery Saver, and while a live wallpaper of another program (Lively, Wallpaper Engine) is showing.
  - The reading thread runs below normal priority and only the chosen number of pictures a second reaches the desktop. A short, small loop (1080p, a few seconds) is the lightest choice.

### Changes in v0.8.57

- **Logo in Settings**: the Updates card's logo tile now draws `assets/logo.svg` (the same logo as the README and the exe icon). It was still the old drawn mark.

### Changes in v0.8.56

- **File manager column resize**: in a narrow (windowed) Explorer the Name column sits at its minimum, so dragging an edge to its right changed the neighbouring column while the edge stood still. Now the edge resizes the column on its left; a column already past its limit can still be made narrower.

### Changes in v0.8.55

- **Start menu animation** (Settings → Animations → "Start menu animation"): *Zoom* (default, unchanged) or *Slide up*: the menu rises from the bottom edge on open and sinks back on close. Respects the interface-animation setting (Off = no motion).
- **Minimize / restore animation**: the window's picture is now taken with `PrintWindow` from the window itself, falling back to the previous screen grab only if that gives an empty picture. Other windows on top of it are no longer part of the shrinking image.

### Changes in v0.8.54

The "Updates" row (bar panel) and About showed the version in `%ProgramFiles%\WinRust\version.txt`, which only the auto-updater writes. A release installed by hand put the new programs in and left the file behind, so the old number stayed on screen. The panels now show the newer of the file and their own build's release (`winrust_common::version::shown`, tested).

### Changes in v0.8.53

**File picker: in-process applications.** `FileOpenDialog` / `FileSaveDialog` asked with `CLSCTX_INPROC_SERVER` never look at a `LocalServer32` entry, so those applications kept Windows' own dialog (the blink). The switch now also writes a per-user `InprocServer32` pointing at `winrust_dialog_shim.dll` (installed next to `topbar.exe`; an install from before it gets the file on the next update). The DLL never panics and never unloads; it asks the running bar for the dialog and, when the bar is not running or refuses, hands the request to `shell32.dll`'s own class factory. 32-bit applications are not covered. Uninstalling the bar removes the switch's registry entries, so no Open/Save dialog is left pointing at a missing file. The switch still asks for UAC and changes nothing in Windows Security.

### Changes in v0.8.52

Removed the About row added in 0.8.48 ("Exclude the WinRust folder"), and the `Cmd::DefenderExclusions`/`winrust_folder()` plumbing behind it. The file-picker toggle (0.8.50/0.8.51) is unrelated and stays.

### Changes in v0.8.51

**Fix: the file-picker switch pointed at the wrong `topbar.exe`.** The 0.8.50 switch wrote its registry override as `%ProgramFiles%\WinRust\topbar.exe`, a path that is never used — the installer puts the bar at `%ProgramFiles%\topbar\topbar.exe` (`bar_dir()`). The override and the running bar's own path could therefore never match, so the bar's COM server never registered and dialogs stayed native, with no error shown. Fixed to use the real path.

### Changes in v0.8.49

**Fix: the exclusions row did nothing.** The row added in 0.8.48 opened a Windows Security page, but its link used a URI scheme `open_link` did not allow, so the click was silently ignored. Fixed, and the row now reads "Exclude the WinRust folder" with the exact `%ProgramFiles%\WinRust` path in its subtitle, so it is clear this is about WinRust and not a generic settings shortcut.

### Changes in v0.8.48

**Windows Security exclusions, manually.** Settings → About has a new row, "Windows Security exclusions", that opens Windows' own page for adding one (`windowsdefender://threatsettings`). You choose and add the folder yourself in Windows' own UI. WinRust does not add, read or change an exclusion on its own, and has no automatic or one-click way to do so. Not yet checked on a desktop that this URI opens the right page on every supported Windows version.

### Changes in v0.8.44

**Update progress.** Bar settings → Updates shows the running update: the phase (check, download, install), the file in hand out of the total, and a progress bar with the percent. The background updater writes its phase to a small file next to `WinRust.exe`; the panel only reads it. The update itself is unchanged: signed manifest, hash check, then swap. Not yet checked on a real desktop against a real release.

### Changes in v0.8.38

Open **Settings → About → Administration**. Review each change and confirm it explicitly. The Windows console remains available for unsupported settings.

| View | What you can do |
| --- | --- |
| Tasks | Pick an executable and local time for a daily task. WinRust tasks run as the signed-in user, start disabled and can be edited while disabled. Enable them separately. |
| Credentials | Add a generic credential to the current account or replace its username and password. Existing passwords stay hidden. Use Windows for domain and certificate edits. |
| Resources and Performance | Run Resources as administrator for per-process disk and TCP/UDP rates. Short-lived threads can be missed. A dash means unavailable. Export up to 1,800 aggregate samples to a new CSV. |
| Services and Firewall | Review eligible service startup changes, toggle firewall profiles and create or edit disabled local port rules with program, service and IP filters. |

**File dialogs.** On by default for recognized standard dialogs; switch it off in Bar settings → Integration → WinRust file dialogs. Users confirm the selection in the requesting application. Custom and elevated dialogs may stay native. Drag-select multiple items in Explorer and compatible pickers.

**DxDiag.** Install Settings and use WinRust Start, Run, search, Explorer or Task Manager for interactive diagnostics. Save the report with the WinRust picker. Explicit Windows diagnostic export switches and launches outside WinRust still use Windows.

### Features in v0.8.37

| Feature | Where to find it |
| --- | --- |
| Custom Start icon | Bar settings → Bar layout → Buttons on the bar → Start button icon. Preview a PNG, ICO, JPG or BMP and apply it or restore the default. |
| Snap Assist | Bar settings → Windows → Arranging. Enable suggestions for the other half of the screen after a side snap. |
| Window tiling | Choose Auto, Columns, Rows or Grid. Each display arranges its own windows. Change the default Ctrl+Alt+W shortcut in Arranging. |
| Compact file dialogs | Open, Save As and folder pickers share Explorer’s icons, pinned locations and drive list. [Application integration](integrations/file-dialog/README.md) is on by default and can be switched off. |
| Emoji and GIFs | A colour emoji popup opens at the caret when you click a text field (Bar settings can turn this off) or press the shortcut (Ctrl+Alt+period by default, changeable in Bar settings → Shortcuts), only while a text field of another app has the focus. Clicking an emoji types it into the field; clicking outside closes the popup. Password and read-only fields, and elevated apps, are skipped; if typing is not possible the emoji goes to the clipboard. GIFs still copy for pasting with Ctrl+V. |
| Input | Settings → Keyboard & mouse offers accessibility controls and Precision Touchpad gestures on supported Windows 11 24H2+ devices. |
| Accounts | Settings → Privacy shows the signed-in identity and local accounts, read-only. |
| Default apps | Search for an extension or a protocol such as tel, sms, ftp, magnet or webcal. Windows association protections still apply. |
| File search | The bar, launcher, Explorer and rs support bounded scans of local non-NTFS drives. Removable drives are not indexed permanently. |
| Diagnostics | Launch DirectX Diagnostics to inspect and export a local report. |
| Firefox image export | The [optional Firefox integration](integrations/firefox/README.md) adds a separate Save image as (WinRust) command. |

See the [full roadmap and manual test matrix](docs/full-replacement-roadmap.md) for limitations, including recovery and device transfers. The [development archive](docs/development-history.md) preserves earlier handovers and build results.

## Features

<table>
<tr>
<td width="50%" valign="middle">

### Start, the whole screen

Press Win and Start fills the screen: your desktops along the top, a search for apps, files and settings, and tabs of apps you make yourself. Drop one app on another for a folder.

[Source →](plugins/topbar/src/ui/start_panel.rs)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/start-light.webp"><img src="docs/screenshots/start.webp" width="100%" alt="The Start launcher while you choose the apps of a tab called Craft: a grid of app tiles, eight of them ticked, the search field above and a Done button"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### A bar your way

Pick Classic, Floating or Dock, on the bottom, left or right edge of every monitor, and drag pins into order. Over a fullscreen video, rest the pointer at the edge and it slides out.

[Source →](plugins/topbar)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/bar-light.webp"><img src="docs/screenshots/bar.webp" width="100%" alt="The bar's settings panel open above the floating bar: the Classic, Floating and Dock shapes, five accent colours, Light, Dark or Auto, and rows for the language, the bar's position and tiling the windows"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Quick settings

Wi-Fi, Bluetooth, night light, sound, what is playing and the battery are one click away on the bar. Drag a tile to where you want it; the panel remembers the order.

[Source →](plugins/topbar/src/ui/quick_popup.rs)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/quick-light.webp"><img src="docs/screenshots/quick.webp" width="100%" alt="Quick settings above the right end of the bar, with the Dark style tile lifted and carried towards the second slot while the other tiles dim"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### A terminal in blocks

Each command comes back as a block with its folder, branch, exit status and a "Did you mean" fix. Split the window into panes, find in output, and reach every action from the palette (Ctrl+Shift+P).

[Source →](plugins/rust-term)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/terminal-light.webp"><img src="docs/screenshots/terminal.webp" width="100%" alt="The Terminal split into two panes: on the left, blocks for git status, a cargo build with one warning and a failed command with a Did you mean cargo test suggestion; on the right, htop running in a pane of its own"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### File manager

Browse in tabs with a preview pane, open a .zip like a folder, and copy thousands of small files about seven times faster than Explorer's engine. It can draw your desktop too.

[Numbers →](#numbers)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/explorer-light.webp"><img src="docs/screenshots/explorer.webp" width="100%" alt="The file manager in the Pictures folder, with drives and their free space on the left and a preview of the selected photo on the right"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Settings

Change resolution, scale and HDR, switch sound devices, join Wi-Fi and pair Bluetooth, comparing the code before anything connects. A display change goes back after 15 seconds unless you keep it.

[Source →](plugins/rust-settings)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/settings-light.webp"><img src="docs/screenshots/settings.webp" width="100%" alt="The Bluetooth page of Settings asking whether a phone shows the same six-digit code before pairing, with Cancel and Codes match buttons"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Task Manager

See processes grouped by app with CPU, memory, disk, network and GPU, end a whole tree, and find which startup app slowed your boot, and by how much. Ctrl+Shift+Esc opens it.

[Source →](plugins/rtaskmgr-win32)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/taskmgr-light.webp"><img src="docs/screenshots/taskmgr.webp" width="100%" alt="Task Manager's Processes page: apps grouped with their CPU, memory, disk, network and GPU use, and a warning about an unsigned process above the list"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Speed

Switch to Game or Work and the background services you don't need stop, then start again when you switch back. Every tweak is opt-in, and uninstalling undoes it.

[What it changes →](#what-it-changes-in-windows)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/taskmgr-speed-light.webp"><img src="docs/screenshots/taskmgr-speed.webp" width="100%" alt="The Speed page of Task Manager: the Normal, Game and Work profiles, the memory bar with a Clear cache button, and a list of tweaks, each with its own switch"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Screenshots and recording

Press Win+Shift+S to snip a region, a window or the whole screen, or Win+Shift+R to record it as MP4, your microphone included if you like. The picker never shows up in the recording.

[Source →](plugins/topbar/src/snip.rs)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/capture-light.webp"><img src="docs/screenshots/capture.webp" width="100%" alt="The screenshot picker over a dimmed desktop: a selected region with its size, the Region, Window and Full screen choices at the top, and Copy and Done next to the selection"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### WinRust Disk

See what fills a drive as a map of rectangles, read straight from the NTFS master file table in seconds, then delete what you don't need. System folders are refused.

[Source →](plugins/winrust-disk)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/disk-light.webp"><img src="docs/screenshots/disk.webp" width="100%" alt="WinRust Disk showing drive C as a treemap of folders in colour by kind, with the drive's totals and biggest folders in a column on the right"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Photo viewer

Open a picture in about 47 milliseconds: it decodes while the window is still being made. Step through the film strip, read the details, set it as your wallpaper.

[Source →](plugins/photoview)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/photos-light.webp"><img src="docs/screenshots/photos.webp" width="100%" alt="The photo viewer with a glowing abstract wallpaper, a film strip under it and the picture's size, colours and a Set as wallpaper button on the right"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Video player

A small player on Windows' own codecs: previews as you seek, subtitles, speed, the folder as a queue, a mini player. HEVC and AV1 need the Store extensions; an optional mpv engine is planned.

[Source →](plugins/videoview)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/video-light.webp"><img src="docs/screenshots/video.webp" width="100%" alt="The video player paused on an aurora with a subtitle, the seek bar in chapters and the buttons under it, and the folder's queue of five videos on the right"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### An installer that undoes

Switch on the programs you want, with a live preview of each, in one of five languages. Remove all puts Windows back as it was, every saved value restored.

[Install →](#install)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/installer-light.webp"><img src="docs/screenshots/installer.webp" width="100%" alt="The installer: a list of programs with switches on the left, a preview of the file manager on the right, and Remove all, Update and Install buttons at the bottom"></picture>
</td>
</tr>
</table>

**Also in the box:**

- **Search in milliseconds**: Alt+Space searches every NTFS drive from its master file table, kept current through the change journal.
- **Notifications and the calendar**: a notification centre above the calendar for WinRust's own notices and the tray icons' balloons, with Do not disturb.
- **Windows at hand**: Task view with every window as a live picture, Alt+Tab, jump lists and previews on the bar's buttons, Win+X, Win+1..9, and Win+V clipboard history when Explorer is not the shell.
- **Keys of our own**: Ctrl+Alt+T opens the Terminal (so does "Open in Terminal" in the file manager), Ctrl+Alt+W tiles the open windows.
- **Your look**: Light, Dark or Auto, five accents or any colour, the bar's opacity and size, auto-hide, templates that save a whole look, animations full, reduced or off, and five languages switched live.
- **Signed updates**: a scheduled task checks this repository's releases, verifies an ed25519-signed manifest and every file's SHA-256, and never installs an older build.
- **A shell without Explorer**: rs-shell keeps the session (desktop, autostart, sign-in) and reshell keeps Win+D, Win+E and Win+I working and brings the taskbar back if the bar ever dies.
- **Clean-up tools**: rs-du clears caches into a 30-day quarantine; on the command line, debloat turns off telemetry, Copilot, Recall and ads (reversible) and purge removes the bundled Store apps (irreversible, it lists first).
- **Coming next**: virtual desktops of our own.

---

## Install

1. Download `WinRust.exe` from the [latest release](https://github.com/naufalalamsyah453/winrust-refork/releases/latest) (Windows 10 or 11, x64), or [build it](#build).
2. Verify the download source before running the installer as administrator. Windows SmartScreen may warn because the executable lacks an Authenticode signature.
3. The window opens with the recommended programs switched on: the bar, search, Task Manager, Settings, the Terminal, WinRust Disk, the photo viewer and the video player, with Explorer left in place. Switch on rust-explorer to make it the shell, switch off what you don't want, and press **Install**. Components go in the right order; one that fails does not stop the others, and the last page lists each with its result.

If UAC asks for another administrator's password, your own settings still go to the user who is signed in; if the installer cannot tell who that is, it stops before changing anything.

**Updates.** This fork uses its own Ed25519 signing key and versioned releases. Install the fork's new installer once to migrate from the upstream update channel. The `latest` tag is a download alias; the signed manifest uses numeric versions. A `WinRust-update` scheduled task checks for a new release at boot and once a day. A running program switches to the new version the next time it starts. To turn it off, run `plugin-launcher autoupdate off` (`on` brings it back; the choice is kept in `HKLM\...\Uninstall\WinRust\AutoUpdate` and survives a re-install); to update by hand, run a newer `WinRust.exe` and press **Update**. Log: `%ProgramData%\plugin-launcher\install.log`.

**Remove.** **Remove all** in the installer, or **Settings → Apps → Installed apps → WinRust → Uninstall**, brings back Windows Search, the taskbar, Explorer and the services. One component: `plugin-launcher uninstall <name>`. Left without a taskbar or a desktop? Ctrl+Alt+Del → Task Manager → Run new task → `explorer.exe`, then run the installer and press Remove all.

### What it changes in Windows

| Component | Changes |
|---|---|
| rust-search | Turns off the Windows Search service, blocks SearchHost.exe, hides the taskbar's search box |
| rtaskmgr | `taskmgr.exe` is redirected to it (the system file is untouched); installs rs-du; the Speed page's switches are opt-in and undone on uninstall |
| topbar | Hides the stock taskbar; installs reshell, rs-du and an optional PowerShell profile block (`zoxide`, `rg`, `eza`, `bat`, idle if missing) |
| rust-explorer | Folders open in it; Explorer stops being the shell (and comes back if the bar fails); on fresh installs adjusts InventorySvc, DoSvc and the svchost split threshold when their values can be backed up. Requires topbar |
| Settings, Terminal, Disk, Photo viewer, Video player | Nothing but their files and a Start shortcut, and for the viewer and the player an "Open with" entry |
| debloat (command line) | Services and policies; old values saved and restored on uninstall |
| purge (command line) | **Irreversible.** Removes the bundled apps for all users and from the image; `purge.exe` alone only lists |

Original values live under `HKLM\SOFTWARE\plugin-launcher\<component>`; system files are bypassed, never deleted.

---

## How it's built

1. **One drawing layer for every program.** `ui/` (`winrust-ui`) is ours: Direct2D and DirectWrite, DirectComposition for the bar and its panels, a window frame with Snap layouts, and widgets whose logic is tested without a window.
2. **Pictures you can test.** Every window draws itself into a PNG with no window (`--render`), goes through all its states in both themes (`--render-all`), checks itself against the live path (`--selftest`) and times its frames (`--bench`).
3. **A shell without Explorer.** With rust-explorer as the shell, `rs-shell` keeps the session. Windows pages that only open under Explorer get it lent for as long as they are open, with your normal rights.
4. **Normal rights for what you start.** The bar may run elevated; what it starts gets the session's own token, so your apps never inherit administrator rights.
5. **Events, not polling.** The bar follows window events instead of listing windows on a timer, folders are watched, and nothing is drawn while nothing changes.
6. **Everything can be undone.** Each original value is saved before it is changed and put back on uninstall; if the bar dies, reshell brings the taskbar back.

```mermaid
flowchart LR
  installer["WinRust.exe<br/>installer · updater · undo"]
  subgraph shell["The shell"]
    bar["topbar<br/>bar · Start · panels"]
    rsshell["rs-shell<br/>session keeper"]
    reshell["reshell<br/>hotkeys · watchdog"]
    explorer["rust-explorer<br/>file manager · desktop"]
  end
  subgraph apps["Apps"]
    term["rs-term<br/>Terminal"]
    settings["rust-settings"]
    taskmgr["rtaskmgr"]
    search["rust-search"]
    disk["WinRust Disk"]
    photos["Photo viewer"]
    video["Video player"]
  end
  ui[("winrust-ui<br/>Direct2D · DirectComposition · widgets")]
  installer -- "installs, saves the originals" --> shell
  installer --> apps
  reshell -- "brings the taskbar back" --> bar
  rsshell -- "keeps the desktop, lends Explorer" --> explorer
  shell --> ui
  apps --> ui
```

## Numbers

One machine (Windows 11, Ryzen laptop, NTFS SSD); orders of magnitude, not lab results.

| What | Windows | WinRust REfork | |
|---|---|---|---|
| Find a file anywhere on C: (rust-search vs `dir /s` over one folder) | 8,340 ms | 45 ms | **185× faster** |
| Copy 5,000 small files, ~160 MB (own copier vs IFileOperation) | 16.3 s | 2.3 s | **7× faster** |
| Pack the same files into a ZIP (vs `Compress-Archive`) | 48.4 s | 0.75 s | **64× faster** |
| Copy one 1 GB file | 0.58 s | 0.60 s | the same |
| File manager exe | 3,280 KB (explorer.exe) | 1,870 KB | 43% smaller |
| Task Manager exe | 5,791 KB (Taskmgr.exe) | 1,718 KB | 70% smaller |

The search reads a ready-made MFT index (about 50 MB of memory) while `dir` walks the disk. The copier and ZIP figures come from `cargo test -p rust-explorer --release bench -- --ignored`.

---

### File dialogs for other applications

The [WinRust broker, Tkinter and WinForms adapters](integrations/file-dialog/README.md) support Open, multiple selection, Save As and folder selection. Run IDLE through the adapter to try it. Applications must opt in. Stock browser dialogs remain unchanged. Firefox users can enable the separate image export command.


## For developers

```
src/          the installer (plugin-launcher.exe, shipped as WinRust.exe): PLUGINS table, install/, update/, ui/
common/       winrust-common: languages (t!/tf!), styles and palettes, registry, processes, MFT reader
ui/           winrust-ui: window host, Direct2D/DirectComposition renderer, widgets, --render/--selftest/--bench
plugins/      one crate per program: topbar, rust-explorer, rs-shell, rust-settings, rtaskmgr-win32, winrust-disk, photoview,
              videoview, rust-term, rust-search (own workspace), rs-du, debloat, purge
ReShell/      reshell: desktop hotkeys and the bar's watchdog
scripts/      build, update one plugin, release, the README pictures
```

The [project logo](assets/logo.svg) is the source for the installer icon and title bar. After editing the SVG, run `node scripts/build-brand.cjs` with Inkscape on PATH to regenerate both assets.

### Build

Windows x64, Rust 1.100+ with the MSVC toolchain.

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-all.ps1   # plugins -> payload\ -> target\release\plugin-launcher.exe
cargo test --workspace --release                                   # and: cd plugins\rust-search; cargo test --release
```

`build-plugins.ps1` builds the plugins only, `update-plugin.ps1 <plugin>` rebuilds and reinstalls one, `user-mode.ps1` runs the shell parts on top of Explorer without admin, `readme-shots.py` draws this page's pictures.

### See a window without running it

```powershell
target\release\topbar.exe --render-panel out.png start state=picker scale=1.5
target\release\rs-term.exe --render out.png state=blocks light
target\release\rtaskmgr-win32.exe --render-all shots\        # every state, dark and light, 1x and 1.5x
```

### Command line (administrator)

```
plugin-launcher list
plugin-launcher install <plugin>... --yes     (or `all`; without --yes it only prints the warnings)
plugin-launcher install <plugin>... --dry-run --json   (the JSON of what install would do, in order; changes nothing; both flags required)
plugin-launcher uninstall <plugin>
plugin-launcher rollback --yes                (remove everything)
plugin-launcher autoupdate                    (one update check now)
plugin-launcher autoupdate on|off            (the auto-update switch)
```

Adding a plugin: a crate in `plugins/`, a line in `payload.txt`, an install/uninstall pair in `src/install/` that saves the originals first, an entry in `PLUGINS`.

---

## Credits

WinRust REfork builds on [WinRust RE by limeflash](https://github.com/limeflash/winrust-re) and [WinRust by Lemxy](https://github.com/Lemxy/WinRust). The installer's foundations, rust-search, the file copier and much of the system work come from that project and its [contributors](CONTRIBUTORS.md). Bugs and ideas for WinRust REfork go to [our issues](https://github.com/naufalalamsyah453/winrust-refork/issues).

## License

Either of [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
