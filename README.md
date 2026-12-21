<h1 align="center">
  <img src="assets/logo.svg" alt="WinRust RE logo" width="64" valign="middle"> WinRust RE
</h1>

<p align="center">
  <img alt="Windows 10 and 11, x64" src="https://img.shields.io/badge/Windows-10%20%7C%2011%20x64-14b8a6?style=flat-square&logo=windows&logoColor=white&labelColor=0f172a">
  <img alt="Written in Rust, 2024 edition" src="https://img.shields.io/badge/Rust-2024%20edition-14b8a6?style=flat-square&logo=rust&logoColor=white&labelColor=0f172a">
  <img alt="License: MIT or Apache-2.0" src="https://img.shields.io/badge/license-MIT%20%7C%20Apache--2.0-14b8a6?style=flat-square&labelColor=0f172a">
  <a href="https://github.com/naufalalamsyah453/winrust-re/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/naufalalamsyah453/winrust-re?style=flat-square&label=release&color=14b8a6&labelColor=0f172a"></a>
  <a href="https://github.com/naufalalamsyah453/winrust-re/releases"><img alt="Downloads of every release" src="https://img.shields.io/github/downloads/naufalalamsyah453/winrust-re/total?style=flat-square&color=14b8a6&labelColor=0f172a"></a>
  <a href="https://github.com/naufalalamsyah453/winrust-re/stargazers"><img alt="GitHub stars" src="https://img.shields.io/github/stars/naufalalamsyah453/winrust-re?style=flat-square&color=14b8a6&labelColor=0f172a"></a>
</p>

<p align="center">
  <sub>English · <a href="README.ru.md">Русский</a> · <a href="README.ja.md">日本語</a> · <a href="README.pt-BR.md">Português (Brasil)</a> · <a href="README.zh.md">简体中文</a></sub>
</p>

<h2 align="center">Your Windows desktop, rebuilt in Rust.</h2>

<p align="center">
  The taskbar, Start, File Explorer, Settings, Task Manager and Windows Search, redone as small native programs drawn on the GPU, plus a terminal of our own. No .NET, no WebView: every window opens in tens of milliseconds, all of them share one design in light or dark, and whatever the installer changes comes back with one button.
</p>

<h3 align="center"><a href="https://github.com/naufalalamsyah453/winrust-re/releases/latest"><ins>Download WinRust RE</ins></a> &nbsp;·&nbsp; <a href="#install"><ins>Install</ins></a> &nbsp;·&nbsp; <a href="#features"><ins>Take the tour →</ins></a></h3>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/hero-light.webp">
    <img src="docs/screenshots/hero.webp" width="960" alt="The WinRust RE Start launcher covering the screen: three desktops in a row at the top, the search field, tabs of apps, a grid of apps with folders among them, the files opened last, and the bar along the bottom">
  </picture>
</p>

<p align="center"><sub>Every picture on this page is drawn by the programs themselves, headless, from their demo data (<a href="scripts/readme-shots.py">scripts/readme-shots.py</a>), and follows your GitHub theme.</sub></p>

> [!WARNING]
> WinRust RE turns off Windows Search, hides the taskbar and can take Explorer's place as the shell. The exe is not code-signed, so SmartScreen will warn you. A restore point is made before install if System Protection is on, and every change is undone on uninstall, but try it on a spare machine or a VM first.
>
> **Download only from [GitHub Releases](https://github.com/naufalalamsyah453/winrust-re/releases).** WinRust RE has no website: `winrust.com` is not ours.

## Development roadmap and latest updates

> [!IMPORTANT]
> Development is on [`dev-full-roadmap`](https://github.com/naufalalamsyah453/winrust-re/tree/dev-full-roadmap) ([v0.8.35 PR #1 — merged](https://github.com/naufalalamsyah453/winrust-re/pull/1); v0.8.36 continues in [draft PR #2](https://github.com/naufalalamsyah453/winrust-re/pull/2)). v0.8.35 was published by the owner's decision with P0 acceptance incomplete (see [the v0.8.35 decision and carry-over](#v0835-release-decision-and-carry-over-to-v0836-19-dec-2026)). Implemented below means source on the development branch, not completed acceptance testing. **v0.8.36 — consolidated bounded P0 release. The final versioned commit uses one main CI run; the existing build/tests must pass before signed publication. On 20 Dec 2026 the owner moved all manual Windows/device/network acceptance to after v0.8.36 publication; it is not a pre-release blocker and must remain recorded as unverified.** P1–P3 are later development milestones and do not block v0.8.36. Keep the signed updater version numeric; the release title may describe the milestone. UAC consent/credential prompts remain native Windows.

### Snap Assist and tiling (development branch)

Open **Bar settings → Windows → Arranging**. Turn on **Snap Assist** to choose a second window after dragging the first to a side. Escape dismisses the list. **Tile the windows** arranges eligible windows separately on each display using Auto, Columns, Rows or Grid. To change **Ctrl+Alt+W**, select **Tiling shortcut** and press a letter other than T. Delete disables the shortcut. The shortcut uses left Alt so AltGr remains available.

### Custom Start button icon (development branch)

Open **Bar settings → Bar layout → Buttons on the bar → Start button icon**. Choose an image (PNG, ICO, JPG or BMP up to 8 MiB), review both sizes and select **Apply**. A transparent square PNG works well. The bar keeps a 96 × 96 copy per user, with aspect ratio preserved. Moving the original file does not affect the button. **Restore default → Apply** brings back the themed logo. Cancel discards the preview.

### P1 opening batch — external image picker and DirectX Diagnostics (21 Dec 2026)

This is a single development batch after the verified v0.8.36 release. The owner requests near-complete combined changes before one CI run rather than incremental pushes. This batch is not a claim of completion of the entire P1 roadmap; the external picker is P0 carry-over, and DirectX Diagnostics is an administration/diagnostic item pulled forward from later scope.

- **DirectX Diagnostics:** argument-free `dxdiag`/canonical `dxdiag.exe` via the WinRust launcher routes to `rust-settings --directx-diagnostics`; Settings installs a separate Start shortcut. No IFEO, Windows binary replacement, registry redirection or launch of `dxdiag.exe`. Read the DirectX SDK COM diagnostic provider on a dedicated worker with online WHQL checks disabled. System, display, sound, input, DirectX files, devices and DirectShow sections are paged and copyable. Bound depth, property count and text; mark partial/unavailable explicitly. Save all information through the shared themed local picker to a new TXT file; no overwrite. Advanced command-line exports, remote tests, WHQL online checks, and direct launches outside WinRust retain their original behaviour. Real provider/desktop acceptance remains pending.
- **Firefox:** opt-in [image picker preview](integrations/firefox/README.md) uses a separate right-click **Save image as (WinRust)…** action, Firefox downloads, and an installed native messaging host (normal user only). It does not replace the built-in Firefox menu or arbitrary application dialogs. Strict token/path, ordinary-file, byte-limit and signature admission; new-file local save through the existing Rust picker, conservative Zone.Identifier applied and verified before final publication. Source download retained. A per-user registration script and unsigned developer add-on are provided; Mozilla signing and real Firefox/Windows acceptance remain pending, including ordinary downloads, cancel, format mismatch and filesystem refusals.
- Build/automated test status must be checked on the actual PR run. Keep the signed v0.8.36 production release separate until a later explicit release decision. No test bypasses or changes to signing.

### v0.8.36 — consolidated P0 release batch (20 Dec 2026)

The owner requests one final P0 commit and one release CI run, not a series of incremental pushes. The preceding development head `a5b5b62` passed [Windows CI 50645933685](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50645933685), including the build, workspace tests, rust-search tests and renderer/restore tests. The final versioned commit is submitted to the existing main release workflow; publishing remains conditional on that workflow's successful build and automated checks, with the signed numeric manifest/asset verification unchanged. Final CI and publication must be verified from the actual run, not inferred from this note.

- **File manager:** queue Cut for up to 32 reviewed ordinary same-volume files from multiple source parents; lock and recheck every reviewed parent and file before the first rename; no replacement or automatic rollback. Queue Recycle for up to 32 ordinary files from multiple reviewed parents, with exact full-path, fitted, paged confirmation and per-item revalidation; ambiguous control/direction marks cannot be approved. Permanent deletion, folder moves, cross-volume cuts and unsupported/over-limit queue cases retain their existing separate immediate paths.
- **Portable devices:** bounded transfer expands from 8 to 16 files per batch and from 8 to 16 directories per tree, root plus four subfolder levels. Existing 16 GiB per file / 32 GiB per batch limits, exact primary-byte readback and no-replace/stop-on-first-failure rules remain. Six additional extensions (7z, gz, docx, xlsx, pptx, webp) use generic files after narrow signature sanity checks; Office ZIP headers are not full document validation; a provider may refuse or transform data. Empty complete trees are supported.
- **System Configuration:** Manual ↔ Automatic and Disabled → Manual for the existing eligible ordinary unprotected non-Windows own-process services, through the exact SCM confirmation; no service start, stop or disable. An elevated boot menu page reviews the exact Windows Boot Manager GUID, default loader GUID and current timeout; allows selecting 5, 10, 15, 30 or 60 seconds with Cancel-first confirmation, fixed system BCDEdit arguments, immediate re-query and timeout-only readback. Unsupported/localized output, denied requests and ambiguous settings refuse; no default-entry, loader, Safe Mode, security policy or restart change; no automatic retry/rollback.
- **Usability and reliability:** the preceding verified P0 branch includes active-window hover fixes, shell popup shadow/outline and transition guards, folder context Paste, native file/folder pickers, System Properties/environment review, guarded recovery, SMB/share/USB review and advanced bounded ACL editing.
- **Explicit limitations:** P0 is a bounded functional release, not exhaustive Windows parity. Catalog-aware File History folder reconstruction is not implemented: direct-name File History file export is catalog-unverified and VSS folder export is a separate path. Never infer a coherent snapshot from unrelated backup file versions. Nonstandard/inheritable/recursive sensitive ACE and account/rights variants, unsupported device/provider/topology cases, and advanced boot configuration remain excluded or explicit Windows hand-offs. Do not label those as completed features. Manual desktop, install/upgrade/uninstall, hardware, mixed-DPI, accessibility, local/domain credentials and real backup testing remain unaccepted and are owned by the repository owner after publication. P1–P3 are not part of this batch.

### Developer handover — resume here (19 Dec 2026)

This is the continuation checkpoint for WinRust RE, including when switching ChatGPT/Codex accounts. **For v0.8.36 and later, resume from the latest verified `main` release commit; the historic development checkpoint below describes how the P0 foundation was built.** The repository and roadmap are the source of truth; no previous chat transcript is required.

| Checkpoint | State |
|---|---|
| Repository | [`naufalalamsyah453/winrust-re`](https://github.com/naufalalamsyah453/winrust-re) |
| Working branch | [`dev-full-roadmap`](https://github.com/naufalalamsyah453/winrust-re/tree/dev-full-roadmap) |
| Integration | [PR #1](https://github.com/naufalalamsyah453/winrust-re/pull/1) merged into `main` at [`9198de9`](https://github.com/naufalalamsyah453/winrust-re/commit/9198de93601c72255486a4219e734366354b6d43) for v0.8.35. Continue v0.8.36 in [draft PR #2](https://github.com/naufalalamsyah453/winrust-re/pull/2), with release hold. |
| Last implementation checkpoint | P0: **Settings Personalization native wallpaper picker** (20 Dec 2026). Choose wallpaper uses the same in-window filtered single-selection picker as other WinRust apps, near the last picture/Pictures folder. It owns input while open; Escape/window close cancels without applying. Native and explicit System dialog paths share supported-extension/existing-file validation and the existing Windows wallpaper API, preserving display style; success, cancellation and failure are distinct. A deterministic in-memory demo picker avoids real directory reads. Four new regression tests and updated existing wallpaper tests. First CI ([50575980254](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50575980254)) built successfully but failed the Settings architecture guard (159 Settings tests passed). Follow-up: keep the guard unchanged, move extension validation behind Os (including the deterministic demo), wrap wallpaper tiles to fit narrow content, expose every tile to keyboard navigation with focus-only rings, and include the picker in the light/dark render sweep. Added geometry and rendered compact/default-window Escape regressions. Follow-up CI ([50577247118](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50577247118)) failed at compile because the demo state count was 91, not 90; tests were skipped. Build repair replaces the manually counted array with a slice, aligns Rig dimensions with the signed i32 graphics API, and extends the regression to verify focus restoration and keyboard reopening. Retry Windows CI ([50577753796](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50577753796)) passed (162 Settings tests, including architecture guard, compact renderer Escape/Enter and light/dark sweep); publish skipped. Real-desktop acceptance pending. System Configuration usability follow-up: Services now filters the existing read-only snapshot by All/Running/Stopped/Other, combines status with service/display name search, resets paging on change, shows matches vs enumerated count (partial scan explicitly marked), adds complete row hints and Ctrl+F/first Escape search clearing. No service or boot mutations. Three new regression tests; MSConfig filter Windows CI ([50578986156](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50578986156)) passed (165 Settings tests, including all three filter/keyboard/layout regressions); publish skipped. Desktop acceptance pending. System Properties environment editor follow-up: explicit themed Save/Delete review freezes scope, exact variable name and proposed action, reads existing bounded REG_SZ/REG_EXPAND_SZ bytes and distinguishes missing from unreadable values. Preview shows type and bounded old/new summaries, Cancel initially focused. Enter in a field only focuses Review save. Recheck exact type/data immediately before mutation; refuse changed, unsupported or unreadable values (registry read/write is not atomic CAS). Missing scope key is refused. No change on cancel; system changes still require native admin consent. Clarify account scope, support text dragging, ignore nonprimary buttons in this window and on shared dialogs. Four focused environment tests and one rendered host regression passed Windows CI ([50580485255](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50580485255), 169 Settings tests; publish skipped). P0 safe-removal guard follow-up: capture removable-media volume GUID and disk number when populating the drive list, require the exact selected stamp in the worker, repeat the system-disk and visible-volume checks, reject missing/unknown identities or another visible volume on the disk. A shared exclusive scheduler slot blocks transfer/recovery/eject admission for the entire request and releases on worker exit or spawn failure. No forced removal. Three new regressions and extended scheduler/route tests; Windows CI passed ([50582123948](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50582123948)); publish skipped. Fixed USB increment: fixed disks qualify only when the matching physical disk reports USB bus type and is not the Windows disk; freeze the removal class along with the volume GUID/disk number. Before eject and again before the final identity check, enumerate volume GUIDs (including volumes without drive letters) and verify bounded disk extents; require the selected GUID to have one extent on the selected disk, require the Windows GUID to be identified, refuse sibling volumes, incomplete/ambiguous/unknown topology and PnP veto. No elevation, force or parent device traversal. Five new pure/route regressions; Windows CI passed ([50584212019](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50584212019)); publish skipped. Multi-volume follow-up: both removable media and verified fixed USB now enumerate all GUID volumes and disk extent geometry. Admit at most eight non-overlapping single-extent volumes, at most four short ASCII mount paths per volume, including letterless and mounted-folder volumes. Validate exact mount-to-GUID mappings and every visible drive letter. Any additional member/alias opens a WinRust-themed paged review (GUID, extent size and complete paths); explicit primary-button approval only after every page fits and has been drawn; Cancel/Escape/window close never approve. Hold the exclusive scheduler slot throughout review; repeat the complete plan including exact PnP node/device ID, geometry and paths before calling PnP once. No force, elevation, or implicit approval. Five new focused regressions and updated extent/visible-topology tests. Initial Windows CI ([50585742418](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50585742418)) built all binaries successfully but failed the workspace test compile with E0063 (missing `closed` in the EjectReview test initializer); remaining tests and publish were skipped. Repair shares the actual dialog constructor with tests, uses independent fixtures for Cancel/Escape/success, and invalidates the page layout proof on every page transition so a queued click cannot approve an already-seen but not freshly rendered page. Added one focused regression; retry Windows CI ([50607035133](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50607035133)) passed, publish skipped. MTP/PTP first increment: Explorer sidebar Portable devices opens a WinRust-owned read-only WPD browser. Discover connected WPD devices, select by the reviewed opaque device ID, request GENERIC_READ, enumerate storage/folder/file objects with verified current ID and parent ID, browse Back/Refresh/Devices and page the bounded catalog. COM interfaces and object IDs remain on one dedicated session worker; no synthetic filesystem paths or Explorer delegation. UI remains responsive while providers answer; closure drops the channel and a still-running worker blocks duplicate connections. Explicitly distinguish empty, failed, unsupported and partial/limited listings; cap discovery at 32 devices, folder scans at 512 objects and depth at 32. Six pure worker/model regressions plus Explorer routing test; Windows CI passed ([50609015814](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50609015814)), publish skipped. WPD copy-out increment: one ordinary file with verified session/object/parent/persistent ID, original safe filename, known content type and size (up to 16 GiB). Pick an ordinary local NTFS folder with the shared WinRust picker (no Shell fallback for this restricted flow); freeze directory identity and exact final/partial paths in an explicit Cancel-first review. Hold shared ExclusiveSlot through worker execution; recheck source properties and lock the reviewed destination parent chain. Create only a new .winrust-partial sibling, copy the bounded default resource, check exact byte count and EOF, flush, independently re-read device resource and compare all local primary bytes, recheck source stamp, atomically arbitrate Cancel vs finalization, and publish the same verified handle with no replacement. A cancellation/disconnect/late conflict can retain the partial sibling; no cleanup by path or overwrite. Separate copied/verified byte progress and cancellation between provider calls; no guaranteed interrupt of a blocked provider call or atomic provider-side snapshot. Eight new regression tests across stream/model, local target and picker, plus updated Explorer routing coverage; Windows CI passed ([50610862053](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50610862053)). Guarded WPD copy-in first increment: in an ordinary verified device folder, Copy in selects one ASCII-named .txt/.bin local fixed-NTFS file up to 16 GiB via single-file local picker. Refuse aliases, reparse/protected/multi-link/encrypted sources, additional or unverified data streams, stale source or parent identity. Cancel-first fitted review displays full local source, device trail, exact destination folder/name and size; no write access before approval. The dedicated worker opens a separate read/write session only for that review, holds the shared exclusive slot and locked source/parent, rechecks folder object/parent/persistent identity and a complete bounded sibling catalog with exact ASCII names and case-insensitive name/stem conflict checks both before creation and before commit. Create a new generic WPD object/stream only, copy exact primary bytes, revert the uncommitted stream on cancellation/failure; atomically arbitrate Cancel vs Commit, verify the returned new object ID, original filename, parent, content type, size and persistent identity, and read back all bytes including EOF against the locked local source. No Delete, overwrite/update API, or blind retry/rollback. Post-commit verification is noncancelable; uncertain provider results require inspection; a provider may fail or change concurrently, and WPD does not provide an atomic sibling-name reservation. Refresh the browser after each attempt. Five new focused regressions across source locking, catalog conflict and review/verification state; Windows CI passed ([50613556054](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50613556054)), publish skipped. Copy-in format increment: shared single-file picker and local admission now accept 16 extensions (.txt/.bin/.pdf/.zip/.jpg/.jpeg/.png/.gif/.bmp/.tif/.tiff/.mp3/.wav/.flac/.mp4/.avi), still bounded to one ordinary 16 GiB local NTFS file and ASCII filenames, with the same source/destination identity, conflict, review, exclusive-slot and cancellation guards. Inspect up to 32 header bytes for supported PDF/ZIP/media signatures at review and on the locked source before execution; rewind before copying. This is a narrow signature sanity check, not full media decoding, file/codec validation or malware scanning. PDF/ZIP use generic data, while media uses explicit WPD image/audio/video content and corresponding format GUIDs (JPEG JFIF/Exif family). Show the reviewed format in the confirmation. In addition to exact committed object identity, content type, original name, size and byte/EOF readback, require the reported WPD media format before and after byte verification; only equivalent JPEG-family identifiers may be normalized. No transcoding or automatic generic fallback for refused media. A provider that refuses the format, cannot report properties or transforms data may leave an uncertain new object and requires inspection, not deletion/retry. Four new regressions covering picker admission, signatures, locked source rewind/mismatch and media GUID checks; Windows CI passed ([50615135154](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50615135154)), publish skipped. Bounded WPD batch copy-out: Select files mode preserves exact selected indexes across pages of one current device folder; select 2–8 verifiable ASCII-named ordinary files, at most 16 GiB each/32 GiB total. Single-file Unicode copy-out remains available. Native local folder picker and Cancel-first paged review show each full device filename, exact final and partial path and size; every page must fit and be drawn before Copy all and verify can approve, and navigating pages invalidates the current layout proof. Freeze unique session/persistent IDs, same parent, same verified local destination folder identity, and case-insensitive final/temporary name collision checks. Preflight all source properties and all free destination names before creating any file, then repeat the per-file checks/locked destination stage and exact second-read byte/EOF verification with no-replace publication. Hold exclusive scheduler slot for the entire batch. Separate aggregate copied/verified bytes and count of independently confirmed published files; cancel during a file's transfer or stop after its current publication, then stop before later files. If any source changes, collision appears, provider disconnects, verification fails or cancellation occurs, keep earlier completed files, preserve possible partial sibling, report verified count and stop (no transaction, deletion, rollback or automatic retry). Refresh Explorer even after partial failure. Five new regressions across batch preflight, identity/name/size limits, aggregate publication/cancellation and paged selection/review state; Windows CI passed ([50616374325](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50616374325)), publish skipped. Bounded WPD batch copy-in: native local picker Ctrl-click selects one to eight supported files from one actual local NTFS folder, max 16 GiB each/32 GiB total; only the 16 existing admitted extensions, safe ASCII names and primary streams. Refuse duplicate local file identities, differing parents, filename/stem collisions, stale source/header/stream or destination names. Paged Cancel-first review fits exact source path, device trail, destination name, format/size and total; every page must be drawn, and page change clears the current proof. Lock every source and parent chain before the write session and verify all destination names against one complete catalog; hold one exclusive scheduler slot and one separate reviewed write session. Repeat per-file source/folder/name checks before create and commit, then verify new ID/persistent identity, content/type/format/size and exact readback bytes/EOF. Require all previously verified objects to remain listed with exact stamps before later create and commit; reject reused object or persistent IDs. Track aggregate copied/verified bytes and confirmed uploads; cancellation during commit/readback stops after the current file. On first failure/uncertain object keep earlier verified uploads, skip later items and report count; no automatic retry, delete, update or rollback. Refresh after attempt. Six focused regressions for picker limit, source preflight/locks, prior object identity, paged review and cancellation during commit/readback; Windows CI passed ([50618290123](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50618290123)), publish skipped. No device-side atomic batch or eventual-consistency guarantee. Bounded flat-folder copy-out increment: eligible ordinary device folder rows have a separate Copy contents action (not Open or file selection). Capture the exact folder object ID, parent, persistent ID and ASCII name in the listing; verify them again and enumerate all immediate children. Admit one to eight ordinary ASCII-named verifiable files, 16 GiB each/32 GiB total, no empty, nested, partial, unsupported, colliding or oversized catalog. Select an existing ordinary local NTFS destination folder; this copies all contents into it, does not implicitly create a new folder or preserve a recursive tree. Freeze the complete child manifest independent of enumeration order. Recheck folder identity and manifest after review preparation, at execution, before each file, and before each verified file's no-replacement publication; reject added, removed or changed children. Review the displayed device trail (exact verified leaf), each original filename, final and partial paths and total with Cancel-first paging and fit gates. Existing exclusive transfer slot, primary-data byte/EOF second-read verification, aggregate progress, stop and partial-sibling retention remain. Earlier confirmed files remain if later work stops; no automatic rollback or remote modification. The provider has no atomic snapshot; checks detect reported changes rather than guaranteeing immutability. Three new regressions cover complete admission, reordered/changed manifest and separate folder action. Windows CI passed ([50619875458](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50619875458)), publish skipped. Bounded flat-folder contents copy-in: inside an ordinary verified device folder, separate Contents in action opens a titled local-only folder picker. Select an existing non-root local fixed NTFS folder and enumerate every immediate child, one to eight supported ASCII filenames (16 admitted extensions; 16 GiB each/32 GiB total), with no empty, nested, unknown, linked, unsupported, oversized, colliding or partial listing. Reuse the existing primary-stream, exact identity, header and combined filename/stem validation. Freeze exact local parent identity and sorted whole filename list; recheck after review preparation, after all reviewed files and directory chains are locked (before opening write access), before creating and committing each device object, and after each verified commit/readback. Source locks deny changes to reviewed files and parent renames; additions are detected by re-enumeration, not prevented. Paged Cancel-first review displays whole local folder, each exact local path, device trail/new name, format, size and total. Upload all into the existing current device folder, with no implicit folder creation; each item uses the guarded new-object path, complete destination catalog, prior confirmed object stamps, readback byte/EOF and format/identity proof. On refusal/cancel, retain previously confirmed uploads and stop later ones, including if new local folder contents appear during commit/readback; never silently upload a subset, overwrite, delete, rollback or retry. Three new regressions for complete folder admission, stale manifest/parent while holding source locks, and separate picker/request routing; extended existing picker and stale revision tests. Windows CI passed ([50623328140](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50623328140)), publish skipped. Root-preserving flat-folder upload: separate New folder in action from Files in and Contents in; use the native local-only folder picker and require the exact canonical ASCII leaf, complete one-to-eight-file manifest and existing 16-extension/16 GiB each/32 GiB total limits. Preview every exact source and new folder/file path in the reviewed ordinary device parent; refuse merging or replacing. Require complete sibling names and unique verified session/persistent IDs, reject name/stem collisions in either direction, stale and partial catalogs. Lock all reviewed local files and verify manifest before write access; recheck source and parent before the WPD properties-only folder creation. Verify returned nonreused ID/persistent identity, exact name, parent, type, format and complete empty child catalog. Before each file create/commit and after verified readback, recheck parent listing, created-folder identity and exact confirmed child manifest. Separate folder creation progress phase does not count as a file; stop during the synchronous creation waits for verification and stops before uploading. Keep the created folder and earlier verified files on failure or cancellation; report uncertainty, never delete, merge, update, rollback or automatically retry. Conservative provider compatibility; no atomic provider snapshot or transaction. Four new regression tests and extended picker/revision/manifest tests; Windows CI passed ([50637126071](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50637126071)), publish skipped. Bounded tree-preserving copy-out: separate Copy folder action beside Copy contents on eligible ordinary device folders. Read-only full tree walk retains exact session/persistent identities and original ASCII leaves; reject duplicate IDs, partial/empty/unsupported folders, name/partial-path conflicts, more than eight directories or eight files, depth beyond three subfolder levels, >16 GiB/file or 32 GiB total. Parents precede children; each file review shows exact relative path, new final/partial local paths and total. No directory is created before paged Cancel-first review. Require new root absent on ordinary local fixed NTFS, lock and verify the existing parent, create new directories without replacement, verify exact canonical identities and keep directory-chain locks. Recheck the entire device tree before every directory and file, before verified no-replace file publication, and after each completed copy; require the local listing to contain only the newly created directories, independently confirmed final files and current exclusive partial when applicable. No atomic namespace guarantee; refuse known conflicts, unknown/changed paths and added/removed entries. Folder creation is a separate cancellable-between-calls phase, does not count as a file. Preserve completed directories/files and any uncertain partial on stop; no merge, overwrite, rollback, deletion or automatic retry. Six new regressions and extended row-action routing test; Windows CI passed ([50638902408](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50638902408)), publish skipped. Bounded tree-preserving upload: the New folder in flow still supports the reviewed flat-folder path; when a nested tree is selected, enumerate every ordinary local fixed NTFS directory and file, exact canonical ASCII directory/filename, unique folder/file identities and complete sorted child manifests. Refuse links, empty folders, unsupported signatures/extensions, sibling name/stem conflicts, repeated identities, more than eight folders or eight supported files, more than three subfolder levels, 16 GiB/file or 32 GiB total. Review each exact local file and relative device tree path under the new root, Cancel-first with every page fitted; every nonempty directory is represented by a reviewed file path. Lock every directory and source file before opening write access; verify the complete source namespace repeatedly. Create each new WPD properties-only folder parent-first with exact returned identity, parent, name, content/format and empty child catalog; stop between directory creation calls and count no directory as a file. Guard the whole created device tree using complete expected child-folder and independently verified file identities before each create/commit and after each readback; reject session/persistent identity reuse across parents or unexpected children, retain exact primary-byte/EOF verification. No merging or replacement. On failure, disconnect or cancellation report confirmed directory/file counts and stop before later work; retain created/uncertain objects and never delete or automatically retry. Provider and local namespace checks are not an atomic transaction. Five new regressions for source tree review, locks, depth/stems/duplicates, target manifest and cross-parent identity reuse; Windows CI passed ([50640537643](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50640537643)), publish skipped. Empty folders, broader limits/formats/provider/metadata support remain open. Real device acceptance after v0.8.36. Owner video (20 Dec 2026): hovering an already active taskbar app produced a second, inset rounded background above the existing active backing. Fix: use the same fixed app backing for active, jump-list and inactive hover states, with priority active/jump-list 0.11, inactive hover 0.10, otherwise transparent; remove the separate animated hover-plate paint and motion channels. Active hover/press keeps its original geometry and opacity; inactive hover remains visible using that same geometry. Icon lift, scale, icon shadow, status indicators, attention flash and drag/drop behavior remain. Add state-transition coverage across Classic/Floating/Dock and Bottom/Left/Right and a DIB pixel regression sampling the active backing through hover entry/exit. Windows CI passed ([50621722809](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50621722809)), publish skipped; owner desktop acceptance after v0.8.36. More complex layouts, non-ASCII/long paths, unsupported or unverifiable volumes refuse safely; unmounted partitions not exposed as volumes are not verified. Manual device acceptance is post-release. |
| Last verified baseline CI | [WPD tree-preserving copy-out run 50638902408](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50638902408) passed (commit `d173e3a`); [WPD root-preserving flat-folder upload run 50637126071](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50637126071) passed (commit `260b362`); [WPD flat-folder copy-in run 50623328140](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50623328140) passed (commit `8908157`); [Active-window taskbar hover run 50621722809](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50621722809) passed (commit `78a0c77`); [WPD flat-folder copy-out run 50619875458](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50619875458) passed (commit `407775d`); [WPD batch copy-in run 50618290123](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50618290123) passed (commit `a0bec80`); [WPD batch copy-out run 50616374325](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50616374325) passed (commit `63c2bf2`); [WPD media copy-in run 50615135154](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50615135154) passed (commit `3979d00`); [WPD copy-in run 50613556054](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50613556054) passed (commit `f412fb6`); [WPD copy-out run 50610862053](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50610862053) passed (commit `c8f8c0f`); [Environment review run 50580485255](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50580485255) passed (commit `4b11d38`); publish skipped.  [MSConfig filter run 50578986156](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50578986156) passed (commit `e579743`); publish skipped. [Settings wallpaper picker repair run 50577753796](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50577753796) passed (commit `be88103`); publish skipped. [System Configuration run 50573592675](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50573592675) passed (commit `6d0ab68`); publish skipped. [VideoView picker run 50567938229](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50567938229) passed (commit `d0f4b01`); publish skipped. [Bounded ADS recovery copy-out run 50562843443](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50562843443) passed (commit `4296404`); publish skipped. [Recovery basic flags and stream inspection run 50561476593](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50561476593) passed (commit `df70dbc`); publish skipped. [Recovery timestamp run 50560147649](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50560147649) passed (commit `8b5ec28`); publish skipped. [Recovery reviewed-target identity run 50558229524](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50558229524) passed (commit `3993fcc`); publish skipped. [Batch Recovery Manager copy-out run 50556867157](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50556867157) passed (commit `99e513a`); publish skipped. [Multi-file Recycle review run 50555380882](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50555380882) passed (commit `762c3fd`); publish skipped. [Shell-popup synchronization run 50553686978](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50553686978) passed (commit `5de61fc`); publish skipped. [Multi-file Cut run 50551910059](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50551910059) passed (commit `78f93c4`); publish skipped. [Recycle review run 50547656600](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50547656600) passed (commit `4cb14dc`); publish skipped. [Guarded Cut run 50545717212](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50545717212) passed; publish skipped (commit `7d1eb56`). [Folder Paste run 50496304675](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50496304675) passed; publish skipped. [Queue increment run 50495395311](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50495395311) passed; publish skipped. [Development run 50491691436](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50491691436) passed. [Main release run 50492484001](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50492484001) passed including the signing/publish step for v0.8.35; asset not independently inspected. Keep to **one CI run at a time** (account-suspension risk): batch increments into one push and never push while a run is active. |
| Target | **v0.8.36** (carry-over of unfinished P0; v0.8.35 was released on the owner's decision). No merge, release, version bump or signed-latest replacement until planned P0 implementation, automated Windows CI and limitation review are complete; owner performs manual Windows acceptance after release. |
| Next coding task | Baseline fileless WPD tree transfer and native Open With Browse CI passed (50645933685); use the consolidated v0.8.36 note above for the final changes, release run verification and remaining limitations. Permanent Delete remains immediate-only. Manual Windows/device/network testing belongs to the owner's post-v0.8.36 matrix. |

P0 empty-folder transfer and Open With picker follow-up (20 Dec 2026; Windows CI passed [50645933685](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50645933685)): tree-preserving WPD copy-out and new-folder upload now accept complete empty roots and empty nested leaves, including a tree with zero files, without treating directories as file transfers. Keep the existing eight-directory/eight-file/three-level and size, ordinary-name, identity, fixed-NTFS and provider completeness limits. Every reviewed tree directory has an exact source/destination page (including the root), separate from file pages; all pages must fit and be seen before Cancel-first approval. Fileless trees have a directory-only progress state, zero bytes and zero files, and still hold/recheck all directory manifests and identities after creation, including final source and destination checks. Refuse partial catalogs, occupied names, namespace changes and links; stop between provider calls and retain created paths/objects, no merge, overwrite, rollback, deletion or automatic retry. Flat Contents in/out remains nonempty-file-only because it does not preserve a directory tree. Open With Browse now uses the shared single-selection local native executable picker, replacing the separate synchronous directory scan. Escape/window close cancel the picker; underlying chooser input is isolated. Selected path must be an existing absolute .exe; invalid/multi-selection is refused and selecting an executable never launches it or edits associations. Open once remains an explicit independent action; manual full-path entry remains available. Five new regression tests and updated empty-catalog/unsupported-item tests. Broader WPD formats/provider/metadata coverage, catalog-aware File History folder recovery, advanced permissions/boot settings and broader transfer/recovery/remaining picker integration remain open.

Combined P0 stabilization batch (20 Dec 2026; Windows CI passed [50643938863](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50643938863); build, workspace, rust-search and restore/renderer tests passed; publish skipped): native System Configuration service details query SCM with bounded exact strings and explicit startup-type editing for eligible ordinary own-process services (Manual ↔ Automatic only, no disabled/boot/system, Windows-directory executables, dependencies, triggers or protected services). Relaunch the native overview through Windows runas; cancel-first exact review, same-handle requery and readback, no start/stop, rollback or retry. Advanced boot and service operations remain explicit system hand-off. SMB Map uses a fitted Cancel-first review of exact drive/share/persistence, checks both visible and provider drive-letter availability, reserves the shared exclusive file-operation slot and verifies the resulting mapping. Disconnect rechecks the exact mapping, reserves the same slot and checks provider readback without force; neither path automatically undoes uncertain results. Provider strings must be bounded and valid Unicode. The shared picker adds an explicitly reviewed New folder action in Save and opt-in local destination modes (WPD destination enabled, copy-in source picker unchanged), with no mutation in Open/demo/preview. Capture the ordinary fixed-drive parent identity, hold non-reparse directory-chain locks during creation, refuse occupied names and verify the exact new directory; no replacement, merge, automatic deletion or retry. Escape/cancel before creation returns to the picker; successful creation navigates into it. Nine focused new regression tests (five SCM, one SMB, two guarded folder, one modal picker). Manual Windows, authentication, USB/WPD, UI/DPI and service acceptance remains the owner's post-v0.8.36 work. Full parity is not claimed: boot/advanced service editing, advanced permissions and catalog-aware File History folder recovery, wider transfer/recovery and WPD/provider/metadata limits, remaining application picker integrations and virtual namespace browsing stay open.
| Acceptance | Keep unverified manual checks open, but do not treat them as pre-release blockers: owner performs them after v0.8.36. CI success is not desktop, hardware or installation acceptance. |

### v0.8.35 release decision and carry-over to v0.8.36 (19 Dec 2026)

The repository owner decided to publish **v0.8.35 — P0 Foundation Update** from `main` before the P0 manual acceptance was complete: the owner runs the real-Windows tests, and automated unit tests run in GitHub Actions. This is a release decision, **not** an acceptance sign-off. Windows CI (build, workspace tests, rust-search tests, restore self-tests) passed on the development branch; none of the manual items below was recorded as passed, and every P0 checkbox in [the roadmap](docs/full-replacement-roadmap.md) stays open. Check the Releases page for the signed v0.8.35 asset itself.

**Carried into v0.8.36 (P0 not finished or not accepted):**

- *Code still missing:* wider Cut and Recycle queue coverage (one to 16 nonconflicting ordinary files from a single source folder on the same local NTFS volume can wait for Cut; one to 16 ordinary local NTFS files in one folder can wait for a fresh Recycle Bin review; other cuts and permanent Delete remain immediate-only) and wider conflict/recovery parity beyond the 64-file batches; broader safe-removal compatibility beyond the bounded multi-volume review (CI passed), wider MTP/PTP transfers/formats/provider compatibility (browser and single-file/bounded batch copy-out and copy-in (16 upload extensions) CI passed; flat-folder contents copy-out CI passed; flat-folder contents copy-in CI passed; root-preserving flat-folder upload CI passed; bounded nested copy-out CI passed; bounded nested upload CI passed (50640537643); empty-tree follow-up pending CI; wider coverage remains); remaining Properties/Security work (sensitive rights, other account classes and advanced ACE types, catalog-aware File History folder recovery); advanced System Configuration parity (bounded native Manual ↔ Automatic startup edit implemented; boot/disabled/advanced settings use explicit system fallback); picker integration for applications other than Notepad, PhotoView, VideoView, Registry Editor, Explorer Open With and Settings wallpaper; usability audit of the remaining dialogs and control-panel tools.
- *Code on the branch, real-Windows acceptance still needed:* window transitions (minimize, restore, open, tiling, resize, mixed DPI, no black or ghost frames); Start Power dropdown; transfer popup (reopen from the progress bar, pause/resume, serial queue including folder copy and guarded 1–16-file same-volume NTFS cut, deferred 1–16-file Recycle review, paged queue and exact-ticket cancellation, no invented speed); Properties size counting, ACLs, Effective Access and existing-child propagation; file conflicts, replace/merge and Recovery Manager, including separate-volume paths; shared picker in Notepad, PhotoView, VideoView, Registry Editor and Settings wallpaper; native System Configuration overview and service inventory.
- *Needs a device, network or VM:* MTP/PTP with a physical phone; SMB discovery and mapping with real credentials and unavailable providers; safe removal with real USB devices and in-use vetoes; Sharing with authenticated clients (current, named local, domain and Entra accounts, Read↔Change with concurrent clients); VSS and File History on real backups.
- *Release gate for v0.8.36 (owner decision, 20 Dec 2026):* complete planned P0 implementation, green build and automated regression tests, limitation review, then prepare numeric signed release and verify its asset. **Post-release owner acceptance:** full manual P0 matrix, clean Windows 10/11 VM install/upgrade/uninstall/rollback/reboot, v0.8.34/v0.8.35 desktop regressions, devices/network/accessibility. These manual tasks do not block publication.

P1–P3 stay later milestones. The rules below still apply to v0.8.36: no merge or release before its gates pass, one CI run at a time, native UAC, no AI assistant as author or co-author.

#### How to resume

1. Connect the new account's GitHub integration to the same repository with appropriate read/write permissions. If using a local checkout on a Windows development machine:
   ```sh
   git clone --branch dev-full-roadmap --single-branch https://github.com/naufalalamsyah453/winrust-re.git
   cd winrust-re
   git status
   git log -5 --oneline
   ```
   In an existing checkout, inspect local changes before fetching and switching branches; do not discard another contributor's work. Always re-read the actual branch head and draft PR checks.
2. Read [the full replacement roadmap](docs/full-replacement-roadmap.md), especially its P0 items, implementation boundaries, release gates and manual regression matrix. Keep every unverified item open. Use a task-by-task status rather than treating a percentage as completed acceptance.
3. Start from the next task below. Make a small, reviewable increment, add regression tests, update this README and the full roadmap with actual evidence, commit/push to `dev-full-roadmap` only and inspect the draft PR's CI. If CI fails, diagnose the failure and fix it before advancing. Avoid needless CI reruns.
4. Keep P0 as the priority. Do not start P1–P3 just to avoid difficult P0 implementation. Do not merge or invoke the release workflow on `main` until the revised pre-release gates pass: a successful build can automatically publish/replace the latest release.

#### Current state and next implementation

- **Sharing:** [`shares.rs`](plugins/rust-explorer/src/properties/shares.rs) and [`properties.rs`](plugins/rust-explorer/src/properties.rs). Existing code inspects local SMB share DACLs (standard Allow/Deny, mask, SID, paged/copyable details), creates a single-SID Read or Change share after review, and removes eligible zero-connection managed shares. **Named-account selection is implemented (19 Dec 2026, Windows CI passed, run 50482138263):** Create share → Choose account resolves one exact user name via `acl::resolve_account`, reviews name/type/full SID, re-resolves on the worker before `NetShareAdd`, and refuses groups, built-in/well-known/Guest principals and unresolved names. Default stays current-account Read; no Everyone, no Full Control. A share for another user carries `; creator <operator SID>` in its remark and is managed/removable only by that creator. **Read↔Change editing is implemented (19 Dec 2026, Windows CI passed, run 50482138263):** Share permissions → To Change / To Read reviews the old and new level and the single grantee SID, refuses active connections, stale state, non-managed shares and foreign creators, and rechecks identity and the live share before `NetShareSetInfo`. The marker and DACL are two SMB calls, so narrowing writes the DACL first and widening writes it last; the result is verified, and a failure between the calls is reported, not rolled back. It does not change NTFS permissions, firewall/service state or privileges. Real authenticated access/denial, domain/Entra accounts and concurrent-client tests are still pending.
- **Properties and Security:** [`properties.rs`](plugins/rust-explorer/src/properties.rs), [`properties/acl.rs`](plugins/rust-explorer/src/properties/acl.rs), [`properties/versions.rs`](plugins/rust-explorer/src/properties/versions.rs), and [`properties/file_history.rs`](plugins/rust-explorer/src/properties/file_history.rs). Progressive size counting, metadata, owner lookup/change, basic/advanced Allow and bounded Deny, 13 inheritance scopes, inheritance enable/disable, current-token and named-user Effective Access review, and guarded existing-child preview/Apply are implemented on the branch. Evaluate remaining sensitive rights/account/advanced ACE types without weakening safety constraints. VSS folder/file export and File History eligible direct-file Save copy exist; catalog-aware folder recovery and real backup-provider acceptance remain. Test actual local/domain accounts, S4U refusal, inherited ACLs, partial writes, ownership, accessibility and stale identity. See the roadmap for precise supported scopes and limits.
- **Then continue remaining P0 work:** finish usability review (Properties, System Properties/sysdm.cpl, MSConfig routing and native control-panel tools); transfer queue/progress, conflict/recovery parity; window opening/minimize/restore/tiling/resize and Start Power menu regressions; MTP/PTP, SMB discovery/mapping acceptance, safe-removal review coverage beyond current bounds, picker integrations. Keep the manual test matrix for the owner's post-release Windows acceptance; headless screenshots and CI do not sign it off.
- **Release:** finish planned P0 code, automated Windows builds/tests and limitation review. Then prepare numeric v0.8.36, merge and verify the signed release. The owner performs the complete manual matrix, physical devices/network, clean install/upgrade/uninstall/rollback/reboot and desktop regression checks after publication. P1–P3 are later milestones.

#### What to do next (priority order)

Sharing (named account, Read↔Change) is implemented and passed Windows CI, but is **not accepted**. Work through these P0 items in order; the historical increments used one CI run at a time; the owner requested one final consolidated release commit.

1. **Transfer queue/progress and conflict/recovery parity** (code work, can be CI-tested; *increments on the branch: the progress popup shows the next waiting copy and the count after it (Windows CI passed, run 50483822984), plus a Skip next button for one waiting copy (Windows CI passed, run 50484809157); neither has been seen on a real desktop; folder COPY can now also wait in the queue (Windows CI passed, run 50487636822); v0.8.36 increment: Queue (N) opens a paged list of waiting copies with first source, additional-source count and destination, exact-job Cancel, Back, and Clear waiting; Skip next now targets the displayed ticket, not the mutable queue head. Added scheduler regression tests; additional P0 fix: right-click a single real folder → Paste into folder, including when the shell menu is slow or the bar is absent; greyed out when clipboard has no files/items; routes to the same Rust transfer and progress popup without opening the folder. File/multiple/bin/archive targets excluded; Windows CI passed (50496304675). 20 Dec 2026: the initial guarded clipboard CUT increment admitted one ordinary file into a free name on the same fixed NTFS volume. Captures both parent identities and source stamp, locks parent chains and exact source at execution, checks/locks clipboard generation for the final handle rename without replacement, retains cut on failure, distinguishes Copy/Move in the queue. Cut unit tests and Windows CI passed (50545717212). Initial deferred Recycle review accepted one ordinary local NTFS file; rechecks identity after a new explicit confirmation, requests recycle-only intent through Windows Shell, refuses mismatched callbacks and requires post-delete recycle-item proof. Unsupported deletes and permanent Delete remain immediate-only. The Shell path-based operation is not atomic with identity checks; native permanent-delete warnings are retained, must be cancelled, and real behavior on disabled/full Recycle Bins needs testing. Recycle CI passed (50547656600), real-desktop acceptance still pending. Multi-file Cut increment: multiple ordinary files (up to 16, same source folder, same NTFS volume, distinct free target names) may wait in one Cut ticket. Capture all stamps, lock both folder chains and every exact source handle before mutation, recheck target availability and clipboard generation, then perform bounded sequential no-replacement handle renames. Stop on the first failure or uncertain result; report verified count, keep the clipboard on failure and ask the user to reselect remaining files. This is not an all-or-nothing transaction, and no pathname rollback is attempted. Windows CI passed (50551910059); real-desktop acceptance pending. Multi-file deferred Recycle review now accepts 2–16 ordinary fixed local NTFS files from the same parent in one ticket. Show names/sizes, parent and total, page through all selected items before enabling Recycle all; optional Copy paths writes the full paths to clipboard (this invalidates any older clipboard-generation Cut by design). Recheck all sources after consent, hold the parent chain and deny writes on all selected source handles, recheck every item before an individual Shell call and in its recycle-intent callback. Count only confirmed recycle results with verified source absence. Stop on cancellation, stale identity, refusal or unconfirmed result, report confirmed count and never attempt later items or fall back to permanent deletion. Share-delete is required by Shell, so not atomic; cancel any native permanent-deletion prompt. Windows CI passed (50555380882), real-desktop acceptance pending. Recovery Manager batch copy-out: filter 2–16 retained files, explicitly review exact sources and destination folder, create numbered files and a text mapping list with confirmed records, compare bytes, stop between files, refuse overwritten names and stale sources. All originals retained; only primary data copied, no bulk restore/cleanup. Shared scheduler reserves recovery against transfer admission; Windows CI passed (50556867157), publish skipped. Guarded individual review follow-up: copy/restore freeze the destination folder identity, cleanup also freezes the ordinary comparison file identity/stamp. Recheck against locked handles before any mutation; reject a replaced folder, even byte-identical replaced file, or changed comparison data. Four regression tests added; Windows CI passed (50558229524), publish skipped. Copy-out metadata follow-up: when primary-data copying and comparison succeed, attempt to copy creation/modified FILETIME values on the newly created handle without touching originals or access time. Flush and verify both time values on that handle; unsupported/rounded/failed metadata remains explicitly not verified (the primary bytes are still verified). Single-copy status and batch mapping report this distinction. No ACL, attributes, EA or alternate-stream copy in that increment. Two timestamp tests and batch assertions; Windows CI passed (50560147649), publish skipped. Basic-flag and stream inspection follow-up: attempt hidden/archive/not-indexed flags only on a newly created output; recheck after timestamp restoration, report matched or unverified. Do not rewrite unsupported output flags. Inspect source FILE_STREAM_INFO before/after copy with bounded validated entries; report primary-only at inspection, additional streams omitted or unavailable rather than full-fidelity copy. Refuse encrypted input in individual and batch copy-out; same-volume Restore original remains available. Four new regression tests and batch assertions; Windows CI passed (50561476593), publish skipped. Bounded named-data copy follow-up: inspect and validate the full bounded source table; lock every admitted named stream before creating any output, including all batch items. Up to 16 named streams and 16 MiB total per file, strict ASCII names with exact $DATA type, NTFS on both ends for named streams. Create new ADS on the verified new file, hold primary handles/parent locks, verify volume/index, flush and compare each named stream before writing the primary stream, close writers and re-lock/compare outputs. Verify exact catalogs before/after copy; unsupported/unavailable/ambiguous streams are refused rather than silently omitted (a provider explicitly reporting no named-stream support may export primary data). A failure can leave a partial new file, never delete originals. Report verified stream count separately from other metadata. No ACL, EAs or full storage metadata restoration; cleanup still primary-only. Four new tests, extended named-stream fixture with Zone.Identifier and empty stream; Windows CI passed (50562843443), publish skipped; desktop acceptance pending*): real bytes/time, pause/resume, safe queue and reopen from the Rust Explorer progress bar; extend native conflict handling beyond the current bounds; keep estimates distinct from measured speed. See the roadmap P0 “File conflict UI”, “Recovery Manager” and “Transfer progress parity”.
2. **Start menu Power dropdown and window transitions** (code plus real desktop; the Power flyout logic and its unit tests already exist, a click-anywhere dismissal sweep test passed baseline Windows CI (50491691436); desktop testing remains open): flyout inside the Start panel, Esc/click-away dismisses only the flyout; no black/ghost/duplicate frames on opening, minimize/restore, tiling and resize, including mixed DPI. Owner report (20 Dec 2026): WinRust app windows no longer show the blank shadow/outline, but shell popups (Start Menu, Quick Settings and others) still showed it. The development branch now aligns shared popup shadows with body scale, translation, clip and opacity, caches steady geometry, includes the motion room, suppresses native popup HWND frame/transition effects, checks first-frame paint/present/commit before showing, and hides windows before visual detachment. The first reveal waits for the compositor when available; subsequent animation frames do not wait. Tests cover geometry, opacity, clip/multi-card layout and mixed-scale padding. Windows CI passed (50553686978), actual desktop acceptance pending; a failed frame closes the popup, and separate HWNDs on the layered fallback are not an atomic presentation. Verify first-frame content and animated dismissal of all panels, not just app HWNDs. Headless screenshots are not acceptance. Owner video (20 Dec 2026): hovering an already active taskbar app produced a second, inset rounded background above the existing active backing. Fix: use the same fixed app backing for active, jump-list and inactive hover states, with priority active/jump-list 0.11, inactive hover 0.10, otherwise transparent; remove the separate animated hover-plate paint and motion channels. Active hover/press keeps its original geometry and opacity; inactive hover remains visible using that same geometry. Icon lift, scale, icon shadow, status indicators, attention flash and drag/drop behavior remain. Add state-transition coverage across Classic/Floating/Dock and Bottom/Left/Right and a DIB pixel regression sampling the active backing through hover entry/exit. Windows CI passed ([50621722809](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50621722809)), publish skipped; owner desktop acceptance after v0.8.36.
3. **Usability audit** (initial native System Configuration overview, service inventory and Startup hand-off implemented; status filters/search and bounded native service startup review implemented; boot/advanced editing remains open): Properties, System Properties (sysdm.cpl), MSConfig routing/coverage, native control-panel tools; plain language, compact WinRust style, accessibility.
4. **Properties/Security leftovers**: remaining sensitive rights, account classes and nonstandard scopes; existing-child propagation acceptance; catalog-aware File History folder recovery.
5. **Device/network implementation:** bounded multi-volume safe-removal CI passed; flat-folder contents copy-out and active-window hover CI passed; nested upload CI passed; combined SMB mapping/readback and native folder creation checks pending CI; wider device/provider coverage remains. After publication the owner tests physical MTP/PTP, USB and authenticated Sharing access/denial, named local/domain/Entra accounts and concurrent clients.
6. **Release gate**: planned P0 code complete, automated Windows CI and limitation review, then prepare numeric v0.8.36, merge and verify signed release. Manual Windows/VM/device/accessibility and desktop regression acceptance follows publication.

Rules for every increment: update README and the roadmap with real evidence; never claim manual or hardware tests that were not run; keep UAC native; **run at most one GitHub Actions run at a time** (the account is at risk of suspension), push only when no run is active and batch changes; do not add an AI assistant as commit author, co-author or contributor.

#### Do not lose the user's product requirements

- Window animations should visibly work in every selectable transition mode. During taskbar restore/minimize, opening an app, tiling and continuous resize, avoid black frames, transparent black outlines, duplicate/ghost frames, flicker and jumping geometry. Smooth interpolation should not create duplicate windows or double transitions. Validate real desktop rendering, including mixed DPI. Owner report 20 Dec 2026: the empty shadow and outline disappeared on WinRust applications, but were still visible on shell panels including Start Menu and Quick Settings. A shared-panel synchronization fix is on the development branch but not yet accepted on Windows; this is not a full transition acceptance sign-off.
- A Start menu Power dropdown must not close the Start menu simply by opening it; dismiss only the dropdown until an action is chosen.
- Copy/cut/delete progress popups should reopen from the progress bar at the bottom of Rust Explorer. Verify dismiss/reopen, live progress, cancel/pause where supported and completion. Do not substitute fake throughput or time estimates.
- Properties size/count placeholder must update progressively rather than sit at “Counting…” indefinitely; accurately label partial/unknown/stopped counts. Make technical settings and actions understandable and compact in the WinRust visual style (Properties, sysdm.cpl, MSConfig, etc.).
- Keep Windows-owned UAC consent/credential prompts native. Never bypass security, auto-elevate an ordinary edit, silently change ACLs or overwrite user files. Prefer explicit supported Windows fallback where functionality/permissions are unavailable. Preserve the branch's identity checks, scope restrictions, separate confirmations, no-force removal, exact post-write verification and partial/uncertain reporting.

#### Verification commands

On Windows, follow the same commands as [the CI workflow](.github/workflows/build.yml):

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-all.ps1
cargo test --workspace
Push-Location plugins/rust-search
cargo test
Pop-Location
```

The workflow additionally runs `--selftest restore-ab` / `--selftest restore-app` on the relevant release executables. Run targeted tests while developing and use draft PR CI for full Windows coverage. Check individual jobs, not just the run title; the publish job must be skipped on development PRs. See [For developers](#for-developers) for the build and headless renderer workflow. Do not install or change the real host's shell during automated development; use disposable test fixtures and a separate Windows VM for manual acceptance.

#### Copy/paste to a new AI assistant conversation (Claude, ChatGPT/Codex)

> Lanjutkan pengembangan WinRust RE di repository https://github.com/naufalalamsyah453/winrust-re, branch `dev-full-roadmap` (PR #1 sudah merged untuk v0.8.35; lanjut lewat draft PR #2 untuk v0.8.36). Mulai dengan membaca README bagian “Developer handover — resume here”, termasuk “What to do next”, dan docs/full-replacement-roadmap.md dari branch tersebut. Cek HEAD dan status CI terbaru dengan `gh run list` sebelum mengubah apa pun. Lanjutkan pekerjaan P0 secara bertahap sesuai urutan “What to do next”: satu increment kecil, tes regresi, update README dan roadmap dengan bukti nyata, lalu push ke `dev-full-roadmap` saja.
>
> Aturan wajib: (1) Jangan merge ke main, mengganti versi, atau merilis v0.8.36 sebelum implementasi P0, CI otomatis, dan review keterbatasan selesai. Sesuai arahan pemilik 20 Des 2026, pengujian Windows manual/VM/perangkat/jaringan dilakukan pemilik setelah rilis dan bukan penghalang rilis; jangan dianggap lulus otomatis. (2) Jalankan GitHub Actions paling banyak satu run pada satu waktu; jangan push atau memicu ulang saat ada run aktif, gabungkan perubahan, dan jangan memicu run hanya untuk dokumentasi bila bisa digabung. Akunku berisiko disuspend jika berlebihan. (3) Jangan menambahkan asisten AI sebagai author, co-author (`Co-Authored-By`) atau contributor di commit, PR, atau CONTRIBUTORS.md; gunakan identitas git `naufalalamsyah453 <naufalalamsyah453@gmail.com>`. (4) Pertahankan UAC native Windows; jangan bypass keamanan, auto-elevate, mengubah ACL diam-diam, atau menimpa file pengguna. (5) Jangan mengklaim tes manual, perangkat fisik, atau fitur selesai bila belum diverifikasi; CI hijau bukan akseptansi Windows nyata. (6) Gunakan gaya WinRust yang mudah dipahami. (7) Sandbox tidak bisa mengompilasi target Windows, jadi periksa nama field/API `windows-sys` di registry cargo sebelum push dan jika CI gagal, baca log gagalnya, perbaiki, lalu push satu kali.

---

### Latest updates

| Area | Implemented on the development branch | Remaining |
|---|---|---|
| Properties | Compact UI, attributes and UTC timestamps, progressive logical/allocation sizes and counts, ACL inspection and guarded explicit Allow add/edit/remove for ordinary local NTFS files and supported folder rules with thirteen selectable ordinary inheritance scopes (seven standard and six immediate-child-only) (folder ACL only at save); standard explicit file and scoped folder Deny add/strengthen or change scope for another verified ordinary user, reduce/remove eligible direct Deny entries after separate confirmation; exact Windows account/group name lookup and current-token selection with SID review; explicit file and nonrecursive folder owner change with verified path and same-handle verification; disable file and supported folder-only inheritance from its parent while retaining reviewed rules and propagation flags; re-enable standard file and supported folder-only inheritance with a paginated parent-rule and scope review, verified direct-rule retention; Basic/Advanced rights editor for selected additional standard Allow rights (Delete, Read permissions, Synchronize, folder-only Delete children) and Deny (Delete, folder-only Delete children), separate named rights confirmation, guarded existing-child Allow/Deny preview and bounded Apply; read-only Effective Access review for the current WinRust process token (native AccessCheck) or an exact resolved named user (Windows S4U-required Authz estimate) | Remaining sensitive rights/account classes and nonstandard scopes, existing-child propagation acceptance, real current/named-user Effective Access acceptance and unsupported-account/logon-context limitations, real permissions tests |
| UI usability | Plain-language permission rights, clearer System Properties tabs, policy states and environment variable scope | MSConfig route/coverage audit, other administrative dialogs, accessibility and real desktop checks |
| Sharing | Local SMB share inspection with paginated/copyable DACL details, restricted Read or Change share creation for the current account or an exactly resolved, reviewed and re-resolved named user (no groups/Everyone/Guest/Full Control; creator recorded so only that operator can remove it), guarded idle-share removal, guarded Read↔Change edit of eligible managed shares | Broader cases, real named-user/domain authenticated SMB tests, Read↔Change real-client acceptance |
| Previous Versions | Local VSS discovery, file copy and bounded folder copy to a new sibling; File History configuration, direct-file discovery and guarded Save copy for eligible local NTFS backups | Catalog-aware File History folder recovery, unsupported cases and real configured-backup acceptance |
| Transfer & recovery | Native conflict review, bounded copy/cut folder merge, retained-original recovery, status-bar reopen workflow and local file-copy queue | More queue cases, physical cross-volume and large-tree tests, recovery and rollback |
| Start & animation | Start Power dropdown kept within Start; transitions and resize tracked in P0 | Real desktop launcher persistence, every transition, tiling, mixed DPI, ghost/black-frame checks |
| File dialogs & devices | Shared picker in supported apps, SMB map/discover/disconnect, guarded removable/fixed USB multi-volume safe-removal review, read-only WPD device browser, guarded single-file and 2–8-file batch copy-out and copy-in (16 upload extensions), flat-folder contents copy-out and copy-in, new flat folder upload, bounded nested copy-out and upload | Remaining applications, wider MTP/PTP formats/limits and empty folders, real USB/network and unsupported paths |

**CI:** [Windows build and all automated test steps passed](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50413296624) for progressive size counting and File History configuration (publish skipped). [Direct-copy discovery build and workspace tests passed](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50433605886); [Guarded File History Save copy passed Windows CI](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50434392530); [Bounded VSS folder copy passed Windows CI](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50435802976); real snapshot acceptance remains pending. [Guarded ACL add/remove passed Windows CI](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50437161540), and [initial Properties/System Properties UI changes passed Windows CI](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50437513268). [Account-name lookup passed Windows CI](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50438587553), and [file owner change passed Windows CI](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50438986707). Nonrecursive folder ownership and stricter ancestor verification are implemented. [First folder-owner CI run](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50439906494) failed with an E0502 borrow; the fix and [replacement Windows CI](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50440327389) passed. [Single-file disable-inheritance/keep-rules passed Windows CI](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50441322769). [File re-enable inheritance passed Windows CI](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50442746248). Supported standard direct folder-only Allow add/edit/remove is implemented with an exclusive directory-list handle at save, explicit scope, and same-handle verification. [Folder-only permission CI passed](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50444608085). Bounded single-file Deny add/strengthen/reduce/remove is implemented with verified SID, explicit direct ordering, separate confirmation and same-handle verification. [Deny CI passed](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50445111150). [Current-process Effective Access CI passed](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50446022747). Named-user Effective Access is implemented as a Windows S4U-required authorization estimate; group-only, unavailable S4U and unsupported ACL contexts cannot produce a false access result. [Named-user Effective Access passed Windows CI](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50447493859). Standard folder-only Deny is implemented with folder-specific rights, a separate confirmation, an exclusive directory-list handle during save, no child ACE propagation and same-handle verification. [Folder Deny passed Windows CI](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50462213174). [Folder-only disable-inheritance/keep-rules passed Windows CI](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50464497385). Supported folder-only re-enable inheritance is implemented: keep explicit rules, preview standard parent ACEs with their scope, recheck parent and folder descriptors, and use an exclusive directory-list handle to avoid rewriting existing descendants at save. New child objects and subsequent parent changes may be affected by restored inheritance. [Folder re-enable passed Windows CI](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50465600889). Seven standard folder Allow inheritance scopes are implemented for bounded data/attribute rights; add/change/remove with separate confirmation for inheritable rules, exact SID/scope review, and no existing-child ACL rewrite during save. New children inherit according to their immediate parent. [Scoped Allow passed Windows CI](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50466354025). Scoped Deny now uses the same seven standard scopes; new/stronger rules and any scope change require the verified ordinary-user flow, while eligible existing rows permit reduction/removal only. Scope-only changes are reviewable and confirmation shows the old/new scope and mask. Existing descendants are not rewritten by this save. [Scoped Deny passed Windows CI](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50467273394) (publish skipped). Existing-child propagation preview is implemented for a saved supported inheritable Allow/Deny rule: cancellable read-only scan of at most 256 entries and 24 directory levels, candidate/matching/conflicting/protected/unavailable/out-of-scope results, paginated details and copyable report. No ACLs are changed by the preview; a match does not establish provenance and a candidate is not approval to write. Blocks ambiguous same-SID rules, reparse/alias paths, multiple hard links and unsupported ACL branches. [Recursive Preview passed Windows CI](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50468495772) (publish skipped). Bounded Recursive Allow Apply is implemented for complete supported previews only: exactly one missing Allow in the parent-derived inherited suffix, explicit confirmation, fresh tree/descriptor checks and WRITE_DAC preflight for every candidate, exclusive directory-list handles for folder writes, per-item verification, stop-safe progress and copyable partial/uncertain results. Unrelated ACE bytes and order must match; ambiguous or incomplete plans are refused. No elevation, atomicity or automatic rollback. [Recursive Allow Apply passed Windows CI](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50470205937) (publish skipped). Recursive Deny Apply now requires an exact reverse-resolved and round-tripped ordinary user SID and Windows S4U group context, with refusal of unknown/group/admin/operator identities, current WinRust account, owner and primary-group conflicts. Require complete exact-order plans, unchanged operator ACL access (including READ_CONTROL and WRITE_DAC without privilege) in descriptor checks, and S4U-estimated denial of each selected effective right; inherit-only ACEs are handled separately. Recheck authorization and descriptors before writes, use separate Deny confirmation and report partial/uncertain results. S4U is not the user's actual logon token. [Recursive Deny Windows CI passed](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50470966588) (publish skipped); real separate local/domain user acceptance remains pending. Selected standard rights expansion adds Basic/Advanced pages with a human-readable confirmation: Allow Delete, Read permissions, Synchronize and folder-only Delete children; Deny Delete and folder-only Delete children with existing verified-user restrictions. Delete children cannot use file-inheritable scope; management rights and additional sensitive Deny rights remain outside this editor. File Allow now also verifies the resolved path, locks ancestors and rejects multiple hard links. Added pure mask/scope tests and disposable NTFS file/folder fixtures; [selected standard rights passed Windows CI](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50472343281) (publish skipped). Immediate-child-only inheritance now exposes six NO_PROPAGATE scopes on a separate scope page for supported Allow/Deny entries, retaining exact scope review and existing safeguards. A saved rule only scans immediate children in its propagation preview; deeper descendants are not part of its Apply plan. Tests cover all six options, exact mask/order preservation, first-level-only preview and new child inheritance, guarded Allow Apply, and unresolved-user Deny refusal. [Immediate-child inheritance passed Windows CI](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50476822059) (publish skipped). Sharing now offers a default Read or explicitly selected Change permission for only the current Windows account, with a separate reviewed share name, UNC and SID confirmation. Change permits selected write/delete rights but no WRITE_DAC/WRITE_OWNER or FILE_DELETE_CHILD. Existing share DACLs can be inspected with paginated masks, Allow/Deny, SID and copyable details; null, absent, empty, inaccessible/oversized or opaque ACLs are distinguished without inferring effective access. Only exact current-account single-ACE WinRust Read/Change shares with matching markers and no active connections qualify for removal. Verified ancestor locks are retained during mutations. [Sharing Read/Change and DACL inspection passed Windows CI](https://github.com/naufalalamsyah453/winrust-re/actions/runs/50478529201) (all build/test steps; publish skipped). No authenticated client acceptance yet. Broader rights/account variants and real account/domain/ownership/inheritance/folder/Deny/Effective Access acceptance remain open. A folder Deny can affect access through its path even when child ACLs are unchanged. [Follow development Actions](https://github.com/naufalalamsyah453/winrust-re/actions?query=branch%3Adev-full-roadmap).

### What's next (in order)

**v0.8.36 release scope: the unfinished P0 items listed in the carry-over section above.** v0.8.35 is already decided; complete the following areas and the release gates before publishing v0.8.36:

- [ ] **P0 — Properties:** validate VSS folder and File History copy-out on real backups, evaluate catalog-aware File History folder recovery; validate file inheritance and folder-only disable/re-enable inheritance against real standard/advanced parent ACLs, validate standard direct file, folder-only and scoped folder Deny, complete broader Deny rights/account variants, validate current-token and named-user S4U Effective Access on real local/domain accounts and their actual logon tokens, validate folder-only direct and scoped Allow editing, validate existing-child propagation preview and bounded Recursive Allow Apply on disposable real NTFS trees (including cancellation, busy/refused and partial writes), validate guarded Recursive Deny Apply with real distinct ordinary local/domain users, administrator/operator and owner/primary-group refusal, S4U-unavailable and access-loss/partial-failure tests; validate the selected standard rights and immediate-child inheritance increments, evaluate remaining supported account/rights and advanced ACE types; validate Share Read/Change and DACL inspection, named-account share selection and managed permission changes; validate account lookup on local and domain accounts and file/folder owner changes. Verify progressive sizes, permission failures, VSS and File History.
- [ ] **P0 — UI usability:** clarify technical labels and actions, distinguish read-only/admin-required settings, make destructive reviews understandable, audit System Properties, MSConfig and other dialogs; retain WinRust visual tokens and native UAC.
- [ ] **P0 — File manager & reliability:** finish copy/cut/delete progress and queue parity, conflict and recovery edge cases, restore/minimize/open transitions, tiling/resize and Start power dropdown. Run real Windows regression tests.
- [ ] **P0 — Devices & dialogs:** MTP/PTP browsing and transfer (bounded WPD browser and single-file/batch copy-out and copy-in (16 upload extensions) CI passed; flat-folder contents copy-out CI passed; flat-folder contents copy-in CI passed; root-preserving flat-folder upload CI passed; bounded nested copy-out CI passed; bounded nested upload CI passed (50640537643); empty-tree follow-up CI passed (50645933685); consolidated batch expands limits and formats), SMB discovery/mapping, multi-volume safe removal (bounded review CI passed; manual acceptance pending), remaining open/save/folder-picker integrations.
- [ ] **v0.8.36 pre-release gates:** complete planned P0 implementation, automated Windows builds/tests and limitation review; then merge, publish and verify the signed asset. Manual Windows/VM/install/device/network/accessibility and desktop regression checks are a separate post-release owner checklist, not a blocker.

### Post-v0.8.36 roadmap

- [ ] **P1 — Settings & desktop shell:** third-party notifications, emoji/GIF picker, Snap Assist and tiling shortcuts, touchpad/gestures, accounts, accessibility, supported default-app management and non-NTFS search.
- [ ] **P2 — Administration:** Services, Task Scheduler, Resource/Performance Monitor, Computer Management, firewall and credential management; safe Settings and installer/uninstaller integration.
- [ ] **P3 — Ecosystem:** capability-isolated script/plugin API, shared themes, optional media backend, archive expansion, font tools and lightweight image editor.

VSS folder copy preflights ordinary directories and files (max 1,024 descendants, 16 directory levels, 2 GiB of primary data), verifies the staged layout and bytes including empty folders, and publishes to a new sibling without replacement. No ACL/metadata restoration or in-place rollback; refused copies may retain a distinctly named partial staging tree. Real snapshot/stream-provider acceptance remains pending.

File History direct candidates are **catalog-unverified**. Eligible ordinary local NTFS backup files up to 2 GiB can be saved to a new sibling name after revalidation and byte comparison; no overwrite, named-stream loss or in-place restore is allowed. Unsupported cases remain list-only. Missing, inaccessible or renamed/overflow cases do not establish that no backups exist. Windows UAC and security boundaries remain intact.

[Full roadmap, implementation boundaries and acceptance matrix →](docs/full-replacement-roadmap.md)

---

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

1. Download `WinRust.exe` from the [latest release](https://github.com/naufalalamsyah453/winrust-re/releases/latest) (Windows 10 or 11, x64), or [build it](#build).
2. Run it as administrator. SmartScreen warns about an unsigned exe: **More info → Run anyway**.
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

| What | Windows | WinRust RE | |
|---|---|---|---|
| Find a file anywhere on C: (rust-search vs `dir /s` over one folder) | 8,340 ms | 45 ms | **185× faster** |
| Copy 5,000 small files, ~160 MB (own copier vs IFileOperation) | 16.3 s | 2.3 s | **7× faster** |
| Pack the same files into a ZIP (vs `Compress-Archive`) | 48.4 s | 0.75 s | **64× faster** |
| Copy one 1 GB file | 0.58 s | 0.60 s | the same |
| File manager exe | 3,280 KB (explorer.exe) | 1,870 KB | 43% smaller |
| Task Manager exe | 5,791 KB (Taskmgr.exe) | 1,718 KB | 70% smaller |

The search reads a ready-made MFT index (about 50 MB of memory) while `dir` walks the disk. The copier and ZIP figures come from `cargo test -p rust-explorer --release bench -- --ignored`.

---

### P1 — file dialog COM compatibility (experimental)

A dedicated `winrust-dialog-compat.exe` prototype now implements SDK save/open dialog interfaces for a standalone explicit client, reusing WinRust's native picker for local paths. It returns ShellItem results without writing files and has an explicit native fallback. This is **not** a global replacement or a fix for Firefox's built-in menu yet. See [the compatibility test instructions](integrations/file-dialog/README.md). The previous Firefox preview remains opt-in and separate.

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

WinRust RE is a fork of [WinRust by Lemxy](https://github.com/Lemxy/WinRust). The installer's foundations, rust-search, the file copier and much of the system work come from that project and its [contributors](CONTRIBUTORS.md). Bugs and ideas for WinRust RE go to [our issues](https://github.com/naufalalamsyah453/winrust-re/issues).

## License

Either of [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
