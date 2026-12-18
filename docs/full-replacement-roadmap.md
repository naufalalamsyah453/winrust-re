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
  for writable filesystem paths. Native replacement now stages bounded batches
  (up to 64 ordinary local COPY files, including non-conflicting names), keeps
  old files in a uniquely named recovery folder, rechecks source/destination
  identities and stamps, and never overwrites on final rename/rollback. A failed
  installation attempts reverse-order recovery; competing changes or rollback
  vetoes leave recovery files for manual review. Folder merges and cut
  replacement still require native recovery and nested conflict review; protected/virtual operations continue
  to use Windows confirmations. A same-volume resolved rename has no Explorer
  undo entry. Test duplicate roots, a late arrival, same folder, cancel, and
  mixed-volume moves on Windows.
- [ ] Transfer progress parity: real bytes/time, pause/resume, safely queue
  jobs and reopen via status bar; distinguish system estimates from true speed.
  Serial queue now accepts up to 16 waiting local file COPY requests (at most
  64 ordinary files each), rechecks identities/stamps before execution, and
  exposes a clear-queue action. Directory
  copies, cuts, deletes, and other destructive/virtual jobs remain immediate-only.
- [ ] Properties: compact UI, permissions and metadata editing, previous
  versions and sharing with capability/permission checks. General now edits
  Hidden, file Read-only, Archive and System without changing the other flags;
  Created, Modified and Accessed timestamps are individually editable in UTC
  with a handle identity and relevant timestamp checks; other timestamps are
  not explicitly changed and filesystem-managed access time may still update.
  ACL editing, snapshot enumeration and share management are not complete.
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
- [ ] Open/save/select-folder dialog integrations for supported applications.
  Shared themed filesystem picker (Open, Save, Folder modes) is introduced;
  Notepad Open and Save As now use it in their own window with bounded directory
  scans, Ctrl multi-select, text/all-files filter and explicit System dialog
  fallback. Save As confirms existing targets, rechecks file identity, and
  holds the file without write/delete sharing while making a recovery copy;
  new names recheck destination folder identity and install without replacement. Existing targets use guarded
  in-place writing (not atomic replacement); reparse, multi-link and >50 MiB
  targets need the explicit system fallback. PhotoView uses shared Open picture
  and Select Folder modes (Ctrl+O and Ctrl+Shift+O), with supported image type
  filters and a single selected image. Its explicit system fallback opens an
  image rather than returning a bare directory (equivalent viewer navigation).
  Registry Editor now opens and exports .reg files through the shared picker,
  with an explicit system fallback, unchanged import review/backup rules and
  an export confirmation tied to the selected target identity. Notepad and
  Registry Editor share the guarded save implementation. A late arrival or
  modified target is refused; unsupported existing files (reparse, multi-link,
  >50 MiB) must use a new file name for interactive registry export. The
  explicit CLI /e behavior is unchanged. Other applications and third-party
  dialogs still need coverage. Native picker
  does not yet create folders or browse virtual namespaces. Real visual/keyboard
  checks remain.

## P1 — settings and desktop shell
- [ ] Third-party Windows notifications (supported identity/permission path).
- [ ] Emoji/GIF input picker, hotkey.
- [ ] Snap Assist and tiling settings, custom shortcuts.
- [ ] Touchpad/gestures, accounts, accessibility.
- [ ] Default-app coverage within Windows' association protections.
- [ ] Administrator requests / UAC integration: preserve the Windows-owned
  consent/credential prompt and existing secure-desktop policy, including
  cancellation and standard-user credentials. Never emulate the consent UI,
  collect credentials, intercept approval, alter UAC policy, or bypass
  elevation. First increment: Registry Editor presents a themed preflight
  explaining the actual Windows prompt, defaults to Cancel, and invokes
  Windows runas only when the user proceeds; cancellation or launch failure
  leaves the original non-elevated window open. Audit other WinRust launch
  surfaces and test administrator/standard-user cases on Windows.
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

## Manual P0 regression matrix (not yet signed off)

Run on a disposable Windows 11 environment, with scratch files and throwaway
test shares. Do not use real personal data for conflict, move or delete tests.

| Scenario | Acceptance criteria |
| --- | --- |
| Opening, taskbar restore/minimize | Record at the highest practical frame rate; inspect initial, moving and final frames. No black rectangle, transparent border around the animation, duplicate window, stale snapshot, missing animation or size jump. Test every transition type, including disabled, both renderers and app launch from icon/desktop. |
| Native drag-resize and tiling | Test normal, maximized, left/right tile, repeated resize, mixed DPI and rapid restore. Content and shadow must agree each frame; no flashing old geometry. |
| Transfer progress | Copy a large test file, pause/resume, hide the popup, click the explorer status progress to reopen. Repeat for cut, recycle and permanent delete (scratch only). The same operation stays visible; no duplicate popup or fake throughput. |
| Replacement conflict | Copy a single file and a mixed batch (conflicting and new names); choose Replace (keep backups), compare the new destinations and preserved backups byte-for-byte. Also test cancel during staging, Keep both, Skip, duplicate names, same-file source, late arrival, and partial installation failure/rollback. |
| Serial copy queue | While a large local copy runs, queue small test files via paste and drag. Confirm FIFO, one active job, status count and clear-queue. Modify a waiting source or replace its destination directory: it must be skipped. Confirm cut/delete are not silently queued. |
| Properties | Rename a scratch file, change only selected attributes, edit Created, Modified and Accessed individually in UTC, verify the other explicitly unedited timestamps and file content remain unchanged (allow normal filesystem access-time updates). Refuse reparse-point or stale identity edits; verify invalid dates and access-denied feedback. |
| SMB | Discover accessible shares and handle empty/incomplete provider results; map with existing credentials. Disconnect the specific drive with a test file open and verify refusal; retry after closing it. Verify saved profile removal only when selected. |
| USB and MTP | Physical removable device with a busy-file veto and successful removal; Windows/system drive refusal. Phone: enumerate device folders, copy out and in, cancellation/disconnect recovery. No forced removal, no false success. |
| Native picker | Notepad Ctrl+O, multi-selection and Ctrl+Shift+S; navigate folders, change text/all-files filter, cancel using Escape or Close, and choose explicit system fallback. Verify a late file arrival is not overwritten, an existing target requires confirmation and a changed target is refused. Verify non-ASCII names, denied folder, close-tab/window Save As and small/high-DPI window layout. In PhotoView open a picture and a folder with several images, cancel without changing the current image, test an empty folder and fallback. |
| Registry picker / export | Open a scratch .reg using the native picker; preview before any registry changes and cancel. Export a throwaway HKCU key to a new file, select an existing export and cancel, then approve replacement. Verify a late arrival or modified file is refused and the exported contents parse; use explicit system fallback. |
| Administrator / UAC | From non-elevated Registry Editor cancel WinRust's preflight, then proceed and deny the real Windows prompt. Both leave the original non-elevated window and registry unchanged. Approve via Windows and check the new process token. Repeat with standard-user credentials, existing administrator and differing policy, without changing policy or capturing credentials. No simulated UAC on the normal desktop. |
| Install/upgrade/rollback | Clean VM and previous v0.8.34 installation, install/upgrade, reboot and uninstall; verify settings, registration, startup, and restoration of any shell integrations. |

Passing CI alone is not manual visual or physical-device acceptance. Keep every
unverified gate unchecked and the draft PR/production release separate.
