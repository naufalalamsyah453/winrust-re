# WinRust full replacement development — release hold

Base: v0.8.34 / c9f7a8cb2f781a93512c105390d50af6fe7abf7c.
Development branch: `dev-full-roadmap`. Do not merge to main or publish a
release while this programme is in progress. A draft PR may run Windows tests;
the release job is restricted to main. Do not bump the release version or
replace the signed latest release until all required acceptance gates pass.

## P0 — file manager and window reliability
- [ ] Transitions: restore/minimize from taskbar, opening, tiling, resize:
  inspect real frames on Windows with custom and native renderer, no ghost/black
  frame, no dropped animation or abrupt geometry change.
- [ ] File conflict UI: first increment handles Keep both, Skip and Cancel
  for writable filesystem paths. Native replacement now stages a single ordinary local COPY, keeps the old file
  in a uniquely named recovery folder, checks identity before replacement and
  never overwrites on final rename/rollback. Folder merges, multi-item and cut
  replacement still require native recovery and nested conflict review; protected/virtual operations continue
  to use Windows confirmations. A same-volume resolved rename has no Explorer
  undo entry. Test duplicate roots, a late arrival, same folder, cancel, and
  mixed-volume moves on Windows.
- [ ] Transfer progress parity: real bytes/time, pause/resume, safely queue
  jobs and reopen via status bar; distinguish system estimates from true speed.
- [ ] Properties: compact UI, permissions and metadata editing, previous
  versions and sharing with capability/permission checks. General now edits
  Hidden, file Read-only, Archive and System without changing the other flags;
  Last-modified timestamp is editable explicitly in UTC with a handle identity
  and last-write check. Creation/access times, ACL editing, snapshot enumeration
  and share management are not complete.
- [ ] MTP/PTP browsing and transfer (requires physical phone).
- [ ] Network discovery/SMB: first increment replaces drive mapping with a
  WinRust dialog for explicit SMB shares using current Windows credentials;
  alternate credentials use the opt-in system wizard. Explicit Discover uses
  Windows network providers (connected, remembered and available disk shares),
  with bounded enumeration on a background thread. Mapped network roots also have an explicit Disconnect dialog, verifying the
  current mapping, refusing active jobs and using no forced disconnect. Forget
  saved mapping is opt-in. Real authenticated SMB and unavailable/busy provider
  tests remain outstanding; discovery may be incomplete.
- [ ] Safe removal: first increment uses Configuration Manager with an exact
  removable-disk match, refuses the Windows disk, multi-letter devices and
  active transfers, displays PnP rejection; never force removal or disable
  devices. Fixed USB disks and multi-volume selection are still missing.
  Requires real USB device and veto/in-use tests.
- [ ] Open/save/select-folder dialog integrations for supported applications;
  third-party apps may retain their own dialog.

## P1 — settings and desktop shell
- [ ] Third-party Windows notifications (supported identity/permission path).
- [ ] Emoji/GIF input picker, hotkey.
- [ ] Snap Assist and tiling settings, custom shortcuts.
- [ ] Touchpad/gestures, accounts, accessibility.
- [ ] Default-app coverage within Windows' association protections.
- [ ] Search on non-NTFS volumes.

## P2 — administration
- [ ] Services, Task Scheduler, Resource/Performance Monitor.
- [ ] Computer Management, Firewall management, Credential Manager.
- [ ] Integrate tools into Settings and safe installer/uninstaller, keep
  system services, security and OS policies intact.

## P3 — ecosystem
- [ ] Script/plugin API with capability isolation; shared theme engine.
- [ ] Optional media backend, expanded archive handling.
- [ ] Font viewer/settings, lightweight image editor.

## Gates before release
- [ ] Windows CI builds and tests all crates, no publishing during development.
- [ ] Manual clean Windows 11 VM install/upgrade/uninstall/rollback and reboot.
- [ ] Real device/network and accessibility checks where required.
- [ ] Verify existing v0.8.34 features with no regression; test default/fallback.
- [ ] Review each checkbox and update known limitations accurately.
- [ ] Only then merge to main and allow signed release.
