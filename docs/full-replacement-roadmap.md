# WinRust full replacement development — P0 release and acceptance

Current base: v0.8.35 / 9198de93601c72255486a4219e734366354b6d43 (PR #1 merged).
Original roadmap base: v0.8.34 / c9f7a8cb2f781a93512c105390d50af6fe7abf7c.
Development branch: `dev-full-roadmap`. **v0.8.35 — P0 Foundation Update** was
published on the repository owner's decision (19 Dec 2026) before P0 manual
acceptance was complete; that is a release decision, not an acceptance sign-off,
and every P0 checkbox below stays open. The unfinished and unaccepted P0 items
are carried into **v0.8.36** (list in the development archive, "v0.8.35 release decision and
carry-over to v0.8.36"). Do not merge to main or replace the signed latest
release again before planned P0 implementation, automated Windows CI and
limitation review pass. Owner decision (20 Dec 2026): the owner performs all
manual Windows/VM/device/network acceptance after v0.8.36 publication; manual
results are not release blockers and remain explicitly unverified. P1–P3 are planned follow-up
milestones. The signed updater version remains numeric; a descriptive release
title is separate from the version. A draft PR may run Windows tests; the
release job is restricted to main.

### P1 opening batch — external image picker and DirectX Diagnostics (21 Dec 2026)

This is a single development batch after the verified v0.8.36 release. The owner requests near-complete combined changes before one CI run rather than incremental pushes. This batch is not a claim of completion of the entire P1 roadmap; the external picker is P0 carry-over, and DirectX Diagnostics is an administration/diagnostic item pulled forward from later scope.

- **DirectX Diagnostics:** argument-free `dxdiag`/canonical `dxdiag.exe` via the WinRust launcher routes to `rust-settings --directx-diagnostics`; Settings installs a separate Start shortcut. No IFEO, Windows binary replacement, registry redirection or launch of `dxdiag.exe`. Read the DirectX SDK COM diagnostic provider on a dedicated worker with online WHQL checks disabled. System, display, sound, input, DirectX files, devices and DirectShow sections are paged and copyable. Bound depth, property count and text; mark partial/unavailable explicitly. Save all information through the shared themed local picker to a new TXT file; no overwrite. Advanced command-line exports, remote tests, WHQL online checks, and direct launches outside WinRust retain their original behaviour. Real provider/desktop acceptance remains pending.
- **Firefox:** opt-in [image picker preview](../integrations/firefox/README.md) uses a separate right-click **Save image as (WinRust)…** action, Firefox downloads, and an installed native messaging host (normal user only). It does not replace the built-in Firefox menu or arbitrary application dialogs. Strict token/path, ordinary-file, byte-limit and signature admission; new-file local save through the existing Rust picker, conservative Zone.Identifier applied and verified before final publication. Source download retained. A per-user registration script and unsigned developer add-on are provided; Mozilla signing and real Firefox/Windows acceptance remain pending, including ordinary downloads, cancel, format mismatch and filesystem refusals.
- Build/automated test status must be checked on the actual PR run. Keep the signed v0.8.36 production release separate until a later explicit release decision. No test bypasses or changes to signing.

### v0.8.36 — consolidated P0 release batch (20 Dec 2026)

The owner requests one final P0 commit and one release CI run, not a series of incremental pushes. The preceding development head `a5b5b62` passed [Windows CI 50645933685](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50645933685), including the build, workspace tests, rust-search tests and renderer/restore tests. The final versioned commit is submitted to the existing main release workflow; publishing remains conditional on that workflow's successful build and automated checks, with the signed numeric manifest/asset verification unchanged. Final CI and publication must be verified from the actual run, not inferred from this note.

- **File manager:** queue Cut for up to 32 reviewed ordinary same-volume files from multiple source parents; lock and recheck every reviewed parent and file before the first rename; no replacement or automatic rollback. Queue Recycle for up to 32 ordinary files from multiple reviewed parents, with exact full-path, fitted, paged confirmation and per-item revalidation; ambiguous control/direction marks cannot be approved. Permanent deletion, folder moves, cross-volume cuts and unsupported/over-limit queue cases retain their existing separate immediate paths.
- **Portable devices:** bounded transfer expands from 8 to 16 files per batch and from 8 to 16 directories per tree, root plus four subfolder levels. Existing 16 GiB per file / 32 GiB per batch limits, exact primary-byte readback and no-replace/stop-on-first-failure rules remain. Six additional extensions (7z, gz, docx, xlsx, pptx, webp) use generic files after narrow signature sanity checks; Office ZIP headers are not full document validation; a provider may refuse or transform data. Empty complete trees are supported.
- **System Configuration:** Manual ↔ Automatic and Disabled → Manual for the existing eligible ordinary unprotected non-Windows own-process services, through the exact SCM confirmation; no service start, stop or disable. An elevated boot menu page reviews the exact Windows Boot Manager GUID, default loader GUID and current timeout; allows selecting 5, 10, 15, 30 or 60 seconds with Cancel-first confirmation, fixed system BCDEdit arguments, immediate re-query and timeout-only readback. Unsupported/localized output, denied requests and ambiguous settings refuse; no default-entry, loader, Safe Mode, security policy or restart change; no automatic retry/rollback.
- **Usability and reliability:** the preceding verified P0 branch includes active-window hover fixes, shell popup shadow/outline and transition guards, folder context Paste, native file/folder pickers, System Properties/environment review, guarded recovery, SMB/share/USB review and advanced bounded ACL editing.
- **Explicit limitations:** P0 is a bounded functional release, not exhaustive Windows parity. Catalog-aware File History folder reconstruction is not implemented: direct-name File History file export is catalog-unverified and VSS folder export is a separate path. Never infer a coherent snapshot from unrelated backup file versions. Nonstandard/inheritable/recursive sensitive ACE and account/rights variants, unsupported device/provider/topology cases, and advanced boot configuration remain excluded or explicit Windows hand-offs. Do not label those as completed features. Manual desktop, install/upgrade/uninstall, hardware, mixed-DPI, accessibility, local/domain credentials and real backup testing remain unaccepted and are owned by the repository owner after publication. P1–P3 are not part of this batch.

## Handover checkpoint (19 Dec 2026)

Start with [Archived developer handover](development-history.md#developer-handover--resume-here-19-dec-2026).
Baseline development CI [50491691436](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50491691436)
passed; main [50492484001](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50492484001)
passed including the signing/publish step. PR #1 was merged; continue in a new
[draft PR #2](https://github.com/naufalalamsyah453/winrust-refork/pull/2) on dev-full-roadmap with v0.8.36 release hold; no manual gates are signed off.
Named-user Sharing selection passed Windows CI (50480744404, commit 5fb9992).
Guarded managed-share Read/Change edits passed Windows CI (50482138263, commit
0213bd9); real-client acceptance is still open.
Previous increment: paged waiting-copy list, real source/destination labels,
immutable ticket cancellation (including Skip next), and FIFO/stale-ticket/exhaustion
regression tests (commit `6e90e36`, CI run 50495395311: Windows CI passed, publish skipped).
Folder context menu Paste into folder (commit `a1b789c`) passed Windows CI
50496304675; desktop acceptance remains open.
Guarded deferred single-file clipboard CUT (20 Dec 2026, commit `7d1eb56`)
passed Windows CI [50545717212](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50545717212); publish skipped. Real-desktop acceptance stays open.
Deferred single-file Recycle review (commit `4cb14dc`) passed Windows CI
[50547656600](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50547656600);
publish skipped; real-desktop acceptance open.
Bounded multi-file deferred Cut (commit `78f93c4`), up to 16 ordinary
files in a single source folder on the same fixed local NTFS volume, no replacement.
All source handles and parent chains are locked before mutation; clipboard held
during bounded sequential moves, stop on uncertainty and retain clipboard on failure.
Windows CI [50551910059](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50551910059) passed; publish skipped. Manual acceptance remains open.
Shared shell-panel shadow/first-frame synchronization (commit `5de61fc`) passed
Windows CI [50553686978](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50553686978);
publish skipped, real-desktop acceptance remains open.
Bounded multi-file deferred Recycle review (commit `762c3fd`, 20 Dec 2026), 2–16
ordinary local NTFS files from the same parent. Fresh paged review, all sources
preflighted, exact per-item Shell intent/result proof, stop on failure or uncertainty.
Windows CI [50555380882](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50555380882) passed; publish skipped; real-desktop acceptance open.
Recovery Manager bounded batch copy-out (20 Dec 2026, commit `99e513a`),
2–16 filtered matches. Frozen reviewed sources and destination folder, exclusive
scheduler reservation, separate new numbered files and verified mapping list,
no overwrite or removal of retained backups. Stop between files; primary data
only. Windows CI [50556867157](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50556867157)
passed; publish skipped; real-desktop acceptance pending.
Individual reviewed-target guard (commit `3993fcc`): capture destination parent
identity for copy/restore/cleanup and ordinary comparison-file stamp for cleanup;
revalidate them under held directory/file handles before any mutation. Refuse
a replaced folder, replaced comparison file even if its bytes match, or changed
comparison stamp. Four regression tests; Windows CI [50558229524](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50558229524)
passed; publish skipped; desktop acceptance pending.
Recovery copy-out creation/modified timestamp preservation (commit `8b5ec28`).
Compare and flush primary bytes first; capture timestamps on locked source,
apply only to newly created output and check on the same handle after flushing.
Status explicitly separates verified bytes from matched or unverified timestamps;
batch mapping records each result. Windows CI
[50560147649](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50560147649)
passed; publish skipped; desktop acceptance pending.
Safe basic flags and source stream inspection (commit `df70dbc`). Preserve only
hidden/archive/not-indexed flags on the new output, verify after timestamp changes,
report exact basic match/unverified. Refuse encrypted source copy-out; retain
original restore path. Windows CI
[50561476593](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50561476593)
passed; publish skipped; desktop acceptance pending.
Latest increment: bounded named-stream recovery copy-out. Preserve up to 16
ordinary NTFS ADS (16 MiB total per file), lock all admitted source streams,
copy/flush/compare them before exporting primary bytes, re-lock and verify
the exact output stream table. Reject unsupported names/types, unavailable
catalogs and non-NTFS targets for ADS. Refuse rather than silently omit; partial
new output may remain, originals kept. Four new tests and extended existing
named-stream fixture; Windows CI passed (50562843443), publish skipped;
desktop acceptance remains pending. VideoView now uses the shared themed
picker for videos, folders and subtitles with explicit system fallback and
three new regression tests. Windows CI passed (50567938229), publish skipped;
VideoView desktop acceptance remains pending. System Configuration now has a
native read-only Overview and Services window, canonical msconfig routing,
Startup hand-off and explicit Windows fallback. Four tests; Windows CI passed
(50573592675), publish skipped; desktop acceptance pending. Settings wallpaper
now uses the shared filtered picker with explicit system fallback, preserving
existing wallpaper apply style. Four new tests; first CI (50575980254) built
but failed the unchanged Settings architecture guard (159 Settings tests passed).
Follow-up routes validation through Os, including the deterministic demo; tiles
wrap at narrow widths, have keyboard focus-only outlines and labels, and the
picker is included in light/dark render states. Added geometry and compact/default
rendered Escape tests. Follow-up CI (50577247118) failed before tests at the
stale fixed-size demo state array (91 actual states, 90 declared). Replace
with a slice, align test Rig dimensions with Gfx::paint i32 parameters,
and verify Escape restores focus and Enter reopens without applying changes.
Retry Windows CI [50577753796](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50577753796)
passed (162 Settings tests, including architecture guard, compact rendered
Escape/Enter and light/dark render sweep); publish skipped. Desktop acceptance
pending. System Configuration service-list usability follow-up: local status
filters All/Running/Stopped/Other combine with name search, reset page on
change, show matches vs enumerated services and explicitly mark partial scans.
Full row hints, Ctrl+F and first Escape clear search. No service/boot mutations.
Three regression tests; MSConfig filter Windows CI (50578986156) passed (165 Settings tests; all three
filter, shortcut and minimum-width tests passed); publish skipped. Desktop acceptance pending. System Properties
environment editor follow-up: reviewed scope, exact name, bounded old/new type
and value previews, Cancel-first dialog, Enter focuses Review save without
writing, explicit Apply/Delete only. Read exact bounded registry string data,
refuse unreadable/unsupported/malformed values or missing scope keys, and
recheck type and bytes immediately before mutation (not atomic CAS). Native
admin requirement retained. Ignore nonprimary clicks in properties and shared
review dialogs; support text drag selection. Four environment review tests and one rendered host regression passed Windows CI
[50580485255](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50580485255)
(169 Settings tests); publish skipped. Safe-removal follow-up freezes the drive-list
volume GUID/disk number, checks visible local disk identities and Windows disk
twice, rejects stale/missing stamps and unknown or same-device other drive letters.
Reserve the shared scheduler slot from request admission through worker exit,
including spawn failure, so Explorer transfers/recovery/eject cannot race.
Three new tests plus extended scheduler/route regressions; Windows CI passed
[50582123948](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50582123948),
publish skipped. Fixed USB follow-up: classify only a matching physical disk
with a complete USB bus descriptor and exclude the Windows disk. Freeze class
with GUID/disk number; enumerate volume GUIDs and disk extents twice before
eject, including letterless volumes. Require one selected extent and a
known Windows volume; refuse siblings, ambiguous or unavailable topology,
bounded-enumeration overflow and changed identity. Five new regression tests;
Windows CI passed [50584212019](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50584212019),
publish skipped. Multi-volume increment: enumerate the complete bounded GUID
catalog for both removable-media and fixed-USB targets. Capture all single-extent
members (up to eight), exact geometry, and complete mount paths (up to four
short ASCII paths each, including mounted folders and letterless volumes).
Require exact mount-to-GUID and visible drive mappings; refuse overlapping,
spanned, unknown or incomplete layouts. Additional volumes/aliases require
explicit paged WinRust review, showing full GUID, size and paths, no acceptance
on Enter, nonprimary click, cancellation or closing. Each page must be drawn
at adequate size before final approval is enabled. Hold the exclusive slot
throughout, re-enumerate the full plan and exact PnP identity after consent.
Five new focused tests and updated existing regressions. Initial Windows CI
[50585742418](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50585742418)
built all binaries but failed workspace test compilation (E0063: missing
`closed` in EjectReview test fixture); remaining tests and publish skipped.
Repair shares a single constructor between real and test dialogs, verifies
Cancel/Escape with independent fresh positive fixture, and invalidates layout
proof on each page transition (including navigation back to a previously
rendered page). One new regression; retry Windows CI [50607035133](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50607035133)
passed; publish skipped. MTP/PTP foundation: native WinRust sidebar action opens
a read-only Windows Portable Devices browser. Use IPortableDeviceManager and
one MTA session worker, explicit GENERIC_READ client info, opaque session IDs
and verified parent/child properties; enumerate supported storage and folder
objects, show files, paginate and distinguish empty, partial or failed listings.
No virtual filesystem paths, Shell delegation or mutations. Bounded 32 devices,
512 objects per scan, 32 folder levels. Worker channels keep UI responsive;
close never joins a provider-blocked worker or starts another while it is active.
Six pure tests and one Explorer route test; Windows CI passed
[50609015814](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50609015814),
publish skipped. Copy-out increment: one supported file with verified original
filename, persistent/session object and parent identity, content type and size
(up to 16 GiB). Choose ordinary local NTFS destination via native folder picker,
freeze exact target and partial-sibling paths plus folder identity. Explicit
Cancel-first review and fully fitted path display. Hold shared exclusive slot;
lock parent chain, create only a new .winrust-partial sibling, copy exact default
resource length and check EOF, flush, second independent device stream comparison
against local bytes, recheck source stamp, atomically arbitrate cancellation and
finalization, publish verified handle with no replacement and verify identity.
Copied/verified byte progress, cooperative cancel between provider calls;
partial sibling retained on interrupted/unconfirmed output. No source changes,
path rollback, metadata restoration or overwrite. Eight new tests plus
extended route regression; Windows CI passed
[50610862053](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50610862053).
Guarded WPD copy-in first increment: in an ordinary verified device folder, Copy in selects one ASCII-named .txt/.bin local fixed-NTFS file up to 16 GiB via single-file local picker. Refuse aliases, reparse/protected/multi-link/encrypted sources, additional or unverified data streams, stale source or parent identity. Cancel-first fitted review displays full local source, device trail, exact destination folder/name and size; no write access before approval. The dedicated worker opens a separate read/write session only for that review, holds the shared exclusive slot and locked source/parent, rechecks folder object/parent/persistent identity and a complete bounded sibling catalog with exact ASCII names and case-insensitive name/stem conflict checks both before creation and before commit. Create a new generic WPD object/stream only, copy exact primary bytes, revert the uncommitted stream on cancellation/failure; atomically arbitrate Cancel vs Commit, verify the returned new object ID, original filename, parent, content type, size and persistent identity, and read back all bytes including EOF against the locked local source. No Delete, overwrite/update API, or blind retry/rollback. Post-commit verification is noncancelable; uncertain provider results require inspection; a provider may fail or change concurrently, and WPD does not provide an atomic sibling-name reservation. Refresh the browser after each attempt. Five new focused regressions across source locking, catalog conflict and review/verification state; Windows CI passed [50613556054](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50613556054), publish skipped.
Copy-in format increment: shared single-file picker and local admission now accept 16 extensions (.txt/.bin/.pdf/.zip/.jpg/.jpeg/.png/.gif/.bmp/.tif/.tiff/.mp3/.wav/.flac/.mp4/.avi), still bounded to one ordinary 16 GiB local NTFS file and ASCII filenames, with the same source/destination identity, conflict, review, exclusive-slot and cancellation guards. Inspect up to 32 header bytes for supported PDF/ZIP/media signatures at review and on the locked source before execution; rewind before copying. This is a narrow signature sanity check, not full media decoding, file/codec validation or malware scanning. PDF/ZIP use generic data, while media uses explicit WPD image/audio/video content and corresponding format GUIDs (JPEG JFIF/Exif family). Show the reviewed format in the confirmation. In addition to exact committed object identity, content type, original name, size and byte/EOF readback, require the reported WPD media format before and after byte verification; only equivalent JPEG-family identifiers may be normalized. No transcoding or automatic generic fallback for refused media. A provider that refuses the format, cannot report properties or transforms data may leave an uncertain new object and requires inspection, not deletion/retry. Four new regressions covering picker admission, signatures, locked source rewind/mismatch and media GUID checks; Windows CI passed [50615135154](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50615135154), publish skipped.
Bounded WPD batch copy-out: Select files mode preserves exact selected indexes across pages of one current device folder; select 2–8 verifiable ASCII-named ordinary files, at most 16 GiB each/32 GiB total. Single-file Unicode copy-out remains available. Native local folder picker and Cancel-first paged review show each full device filename, exact final and partial path and size; every page must fit and be drawn before Copy all and verify can approve, and navigating pages invalidates the current layout proof. Freeze unique session/persistent IDs, same parent, same verified local destination folder identity, and case-insensitive final/temporary name collision checks. Preflight all source properties and all free destination names before creating any file, then repeat the per-file checks/locked destination stage and exact second-read byte/EOF verification with no-replace publication. Hold exclusive scheduler slot for the entire batch. Separate aggregate copied/verified bytes and count of independently confirmed published files; cancel during a file's transfer or stop after its current publication, then stop before later files. If any source changes, collision appears, provider disconnects, verification fails or cancellation occurs, keep earlier completed files, preserve possible partial sibling, report verified count and stop (no transaction, deletion, rollback or automatic retry). Refresh Explorer even after partial failure. Five new regressions across batch preflight, identity/name/size limits, aggregate publication/cancellation and paged selection/review state; Windows CI passed ([50616374325](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50616374325)), publish skipped. Bounded WPD batch copy-in: native local picker Ctrl-click selects one to eight supported files from one actual local NTFS folder, max 16 GiB each/32 GiB total; only the 16 existing admitted extensions, safe ASCII names and primary streams. Refuse duplicate local file identities, differing parents, filename/stem collisions, stale source/header/stream or destination names. Paged Cancel-first review fits exact source path, device trail, destination name, format/size and total; every page must be drawn, and page change clears the current proof. Lock every source and parent chain before the write session and verify all destination names against one complete catalog; hold one exclusive scheduler slot and one separate reviewed write session. Repeat per-file source/folder/name checks before create and commit, then verify new ID/persistent identity, content/type/format/size and exact readback bytes/EOF. Require all previously verified objects to remain listed with exact stamps before later create and commit; reject reused object or persistent IDs. Track aggregate copied/verified bytes and confirmed uploads; cancellation during commit/readback stops after the current file. On first failure/uncertain object keep earlier verified uploads, skip later items and report count; no automatic retry, delete, update or rollback. Refresh after attempt. Six focused regressions for picker limit, source preflight/locks, prior object identity, paged review and cancellation during commit/readback; Windows CI passed ([50618290123](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50618290123)), publish skipped. No device-side atomic batch or eventual-consistency guarantee. Bounded flat-folder copy-out increment: eligible ordinary device folder rows have a separate Copy contents action (not Open or file selection). Capture the exact folder object ID, parent, persistent ID and ASCII name in the listing; verify them again and enumerate all immediate children. Admit one to eight ordinary ASCII-named verifiable files, 16 GiB each/32 GiB total, no empty, nested, partial, unsupported, colliding or oversized catalog. Select an existing ordinary local NTFS destination folder; this copies all contents into it, does not implicitly create a new folder or preserve a recursive tree. Freeze the complete child manifest independent of enumeration order. Recheck folder identity and manifest after review preparation, at execution, before each file, and before each verified file's no-replacement publication; reject added, removed or changed children. Review the displayed device trail (exact verified leaf), each original filename, final and partial paths and total with Cancel-first paging and fit gates. Existing exclusive transfer slot, primary-data byte/EOF second-read verification, aggregate progress, stop and partial-sibling retention remain. Earlier confirmed files remain if later work stops; no automatic rollback or remote modification. The provider has no atomic snapshot; checks detect reported changes rather than guaranteeing immutability. Three new regressions cover complete admission, reordered/changed manifest and separate folder action. Windows CI passed ([50619875458](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50619875458)), publish skipped. Bounded flat-folder contents copy-in: inside an ordinary verified device folder, separate Contents in action opens a titled local-only folder picker. Select an existing non-root local fixed NTFS folder and enumerate every immediate child, one to eight supported ASCII filenames (16 admitted extensions; 16 GiB each/32 GiB total), with no empty, nested, unknown, linked, unsupported, oversized, colliding or partial listing. Reuse the existing primary-stream, exact identity, header and combined filename/stem validation. Freeze exact local parent identity and sorted whole filename list; recheck after review preparation, after all reviewed files and directory chains are locked (before opening write access), before creating and committing each device object, and after each verified commit/readback. Source locks deny changes to reviewed files and parent renames; additions are detected by re-enumeration, not prevented. Paged Cancel-first review displays whole local folder, each exact local path, device trail/new name, format, size and total. Upload all into the existing current device folder, with no implicit folder creation; each item uses the guarded new-object path, complete destination catalog, prior confirmed object stamps, readback byte/EOF and format/identity proof. On refusal/cancel, retain previously confirmed uploads and stop later ones, including if new local folder contents appear during commit/readback; never silently upload a subset, overwrite, delete, rollback or retry. Three new regressions for complete folder admission, stale manifest/parent while holding source locks, and separate picker/request routing; extended existing picker and stale revision tests. Windows CI passed ([50623328140](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50623328140)), publish skipped. Root-preserving flat-folder upload: separate New folder in action from Files in and Contents in; use the native local-only folder picker and require the exact canonical ASCII leaf, complete one-to-eight-file manifest and existing 16-extension/16 GiB each/32 GiB total limits. Preview every exact source and new folder/file path in the reviewed ordinary device parent; refuse merging or replacing. Require complete sibling names and unique verified session/persistent IDs, reject name/stem collisions in either direction, stale and partial catalogs. Lock all reviewed local files and verify manifest before write access; recheck source and parent before the WPD properties-only folder creation. Verify returned nonreused ID/persistent identity, exact name, parent, type, format and complete empty child catalog. Before each file create/commit and after verified readback, recheck parent listing, created-folder identity and exact confirmed child manifest. Separate folder creation progress phase does not count as a file; stop during the synchronous creation waits for verification and stops before uploading. Keep the created folder and earlier verified files on failure or cancellation; report uncertainty, never delete, merge, update, rollback or automatically retry. Conservative provider compatibility; no atomic provider snapshot or transaction. Four new regression tests and extended picker/revision/manifest tests; Windows CI passed ([50637126071](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50637126071)), publish skipped. Bounded tree-preserving copy-out: separate Copy folder action beside Copy contents on eligible ordinary device folders. Read-only full tree walk retains exact session/persistent identities and original ASCII leaves; reject duplicate IDs, partial/empty/unsupported folders, name/partial-path conflicts, more than eight directories or eight files, depth beyond three subfolder levels, >16 GiB/file or 32 GiB total. Parents precede children; each file review shows exact relative path, new final/partial local paths and total. No directory is created before paged Cancel-first review. Require new root absent on ordinary local fixed NTFS, lock and verify the existing parent, create new directories without replacement, verify exact canonical identities and keep directory-chain locks. Recheck the entire device tree before every directory and file, before verified no-replace file publication, and after each completed copy; require the local listing to contain only the newly created directories, independently confirmed final files and current exclusive partial when applicable. No atomic namespace guarantee; refuse known conflicts, unknown/changed paths and added/removed entries. Folder creation is a separate cancellable-between-calls phase, does not count as a file. Preserve completed directories/files and any uncertain partial on stop; no merge, overwrite, rollback, deletion or automatic retry. Six new regressions and extended row-action routing test; Windows CI passed ([50638902408](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50638902408)), publish skipped. Bounded tree-preserving upload: the New folder in flow still supports the reviewed flat-folder path; when a nested tree is selected, enumerate every ordinary local fixed NTFS directory and file, exact canonical ASCII directory/filename, unique folder/file identities and complete sorted child manifests. Refuse links, empty folders, unsupported signatures/extensions, sibling name/stem conflicts, repeated identities, more than eight folders or eight supported files, more than three subfolder levels, 16 GiB/file or 32 GiB total. Review each exact local file and relative device tree path under the new root, Cancel-first with every page fitted; every nonempty directory is represented by a reviewed file path. Lock every directory and source file before opening write access; verify the complete source namespace repeatedly. Create each new WPD properties-only folder parent-first with exact returned identity, parent, name, content/format and empty child catalog; stop between directory creation calls and count no directory as a file. Guard the whole created device tree using complete expected child-folder and independently verified file identities before each create/commit and after each readback; reject session/persistent identity reuse across parents or unexpected children, retain exact primary-byte/EOF verification. No merging or replacement. On failure, disconnect or cancellation report confirmed directory/file counts and stop before later work; retain created/uncertain objects and never delete or automatically retry. Provider and local namespace checks are not an atomic transaction. Five new regressions for source tree review, locks, depth/stems/duplicates, target manifest and cross-parent identity reuse; Windows CI passed ([50640537643](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50640537643)), publish skipped. At this checkpoint empty folders, broader limits/formats/provider/metadata support remained open; see subsequent empty-folder tree follow-up.
P0 shell bug follow-up: Owner video (20 Dec 2026): hovering an already active taskbar app produced a second, inset rounded background above the existing active backing. Fix: use the same fixed app backing for active, jump-list and inactive hover states, with priority active/jump-list 0.11, inactive hover 0.10, otherwise transparent; remove the separate animated hover-plate paint and motion channels. Active hover/press keeps its original geometry and opacity; inactive hover remains visible using that same geometry. Icon lift, scale, icon shadow, status indicators, attention flash and drag/drop behavior remain. Add state-transition coverage across Classic/Floating/Dock and Bottom/Left/Right and a DIB pixel regression sampling the active backing through hover entry/exit. Windows CI passed ([50621722809](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50621722809)), publish skipped; owner desktop acceptance after v0.8.36.
Combined P0 stabilization batch (20 Dec 2026; Windows CI passed [50643938863](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50643938863); build, workspace, rust-search and restore/renderer tests passed; publish skipped): native System Configuration service details query SCM with bounded exact strings and explicit startup-type editing for eligible ordinary own-process services (Manual ↔ Automatic only, no disabled/boot/system, Windows-directory executables, dependencies, triggers or protected services). Relaunch the native overview through Windows runas; cancel-first exact review, same-handle requery and readback, no start/stop, rollback or retry. Advanced boot and service operations remain explicit system hand-off. SMB Map uses a fitted Cancel-first review of exact drive/share/persistence, checks both visible and provider drive-letter availability, reserves the shared exclusive file-operation slot and verifies the resulting mapping. Disconnect rechecks the exact mapping, reserves the same slot and checks provider readback without force; neither path automatically undoes uncertain results. Provider strings must be bounded and valid Unicode. The shared picker adds an explicitly reviewed New folder action in Save and opt-in local destination modes (WPD destination enabled, copy-in source picker unchanged), with no mutation in Open/demo/preview. Capture the ordinary fixed-drive parent identity, hold non-reparse directory-chain locks during creation, refuse occupied names and verify the exact new directory; no replacement, merge, automatic deletion or retry. Escape/cancel before creation returns to the picker; successful creation navigates into it. Nine focused new regression tests (five SCM, one SMB, two guarded folder, one modal picker). Manual Windows, authentication, USB/WPD, UI/DPI and service acceptance remains the owner's post-v0.8.36 work. Full parity is not claimed: boot/advanced service editing, advanced permissions and catalog-aware File History folder recovery, wider transfer/recovery and WPD/provider/metadata limits, remaining application picker integrations and virtual namespace browsing stay open.

P0 empty-folder transfer and Open With picker follow-up (20 Dec 2026; Windows CI passed [50645933685](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50645933685)): tree-preserving WPD copy-out and new-folder upload now accept complete empty roots and empty nested leaves, including a tree with zero files, without treating directories as file transfers. Keep the existing eight-directory/eight-file/three-level and size, ordinary-name, identity, fixed-NTFS and provider completeness limits. Every reviewed tree directory has an exact source/destination page (including the root), separate from file pages; all pages must fit and be seen before Cancel-first approval. Fileless trees have a directory-only progress state, zero bytes and zero files, and still hold/recheck all directory manifests and identities after creation, including final source and destination checks. Refuse partial catalogs, occupied names, namespace changes and links; stop between provider calls and retain created paths/objects, no merge, overwrite, rollback, deletion or automatic retry. Flat Contents in/out remains nonempty-file-only because it does not preserve a directory tree. Open With Browse now uses the shared single-selection local native executable picker, replacing the separate synchronous directory scan. Escape/window close cancel the picker; underlying chooser input is isolated. Selected path must be an existing absolute .exe; invalid/multi-selection is refused and selecting an executable never launches it or edits associations. Open once remains an explicit independent action; manual full-path entry remains available. Five new regression tests and updated empty-catalog/unsupported-item tests. Broader WPD formats/provider/metadata coverage, catalog-aware File History folder recovery, advanced permissions/boot settings and broader transfer/recovery/remaining picker integration remain open.

Next: inspect the single follow-up CI run; retain explicit unsupported boundaries and open advanced-parity work.
Run one CI at a time; preserve the acceptance matrix below.

## P0 — file manager and window reliability
- [ ] Transitions: restore/minimize from taskbar, opening, tiling, resize:
  inspect real frames on Windows with custom and native renderer, no ghost/black
  frame, no dropped animation or abrupt geometry change.
  Owner report (20 Dec 2026): empty shadows/outlines are gone in WinRust app
  windows but remain in shell components (Start Menu, Quick Settings, etc.).
  Treat this as an open shell-popup regression, separate from the improved app
  window path. Shared host increment (20 Dec 2026): when a popup moves, scales
  or is clipped, paint its shadow/outer ring with the actual visible card
  geometry and matching transform and alpha, not the resting rectangle. Use
  full motion padding; reuse shadow texture for opacity-only/settled frames.
  Suppress native DWM borders/corners and show/hide transitions on the shell's
  own HWNDs only; keep the existing custom animations. Prepare and check all
  backing surfaces before showing any window, check commit on all frames, wait
  only on the composed reveal, use native cloak when supported, reveal body
  before auxiliaries, and hide auxiliaries before dropping the surfaces. Reset
  entry clock on reveal so the wait does not eat the animation. Failed frame or
  show closes the popup (reopen to retry); best-effort DWM attrs and separate
  layered HWNDs are not a guarantee of atomic presentation. Tests verify
  visible clip/moving/multi-card geometry, equal body/shadow alpha, 150% motion
  padding and stable resting cache. Windows CI passed 50553686978;
  actual Windows desktop frames remain pending.
  Preserve Start Power-menu persistence; verify all shared-host flyouts and any
  other separate popup hosts, both renderers, all modes and mixed DPI. No full
  P0 transition acceptance has been recorded.
- [ ] Start Menu Power dropdown: keep the launcher visible by drawing the
  flyout in the same Start panel, anchored to its footer button, in compact
  and fullscreen layouts. Toggle, Esc and clicks elsewhere inside Start
  dismiss only the flyout; only an actual action closes Start. Restart and
  shutdown retain the existing confirmation. Regression tests cover both
  layouts, bar sides, scaling, resize, search retention and deferred actions;
  verify on the real Windows desktop before release. Code audit 19 Dec 2026:
  the flyout, toggle, Esc, resize re-anchor, secondary-button refusal and
  deferred actions already exist with unit tests; a sweep test now clicks a
  grid of points across the panel in compact and fullscreen layouts and checks
  that, outside the flyout rows, a click only closes the flyout (Start stays
  open, no action or app launch, search and selection kept). The sweep test
  passed baseline Windows CI (run 50491691436); real-desktop behaviour is
  still unverified.
- [ ] File conflict UI: first increment handles Keep both, Skip and Cancel
  for writable filesystem paths. Native replacement now stages bounded batches
  (up to 64 ordinary local COPY files, including non-conflicting names), keeps
  old files in a uniquely named recovery folder, rechecks source/destination
  identities and stamps, and never overwrites on final rename/rollback. Native
  Replace (keep backups) for CUT/MOVE now supports batches of up to 64 ordinary
  files on one fixed volume. It reserves the recovery folder and flushes a
  readable plan before moving any original, checks source directories by
  identity, renames the source object (no copy/delete or fake byte throughput),
  and preserves old destinations. A failed installation attempts reverse-order
  recovery; competing changes, source name recreation or rollback vetoes
  leave files for manual review and do not clear the cut transaction. The
  recovery plan documents intended locations, not a crash-proof log. This is
  not an atomic batch or Explorer Undo entry. Native nested folder merge
  now covers Copy of a single existing folder into a matching folder on
  ordinary fixed disks, now with up to 50,000 files, 8,192 directories and depth 32 (also a 64 MiB estimated manifest-path budget).
  Its review lists relative paths and sizes, defaults to keeping each existing
  file, allows per-file or all choices, and copies new files and empty folders.
  Same-name files in different directories get separate numbered recovery slots
  mapped to full paths. Existing directories are preserved; rollback attempts
  to remove only verified newly created, still-empty directories. New folders
  use destination-inherited permissions; full directory metadata/ACL parity
  is not implemented. Native same-volume Cut/Move folder merge now uses
  the same bounded review and backup plan, renames original file objects
  without copying bytes, and keeps skipped files at the source. Before
  cleanup it verifies all installed file identities and the exact expected
  remainder of the source tree. Only after successful renames does it
  remove verified empty source directories in reverse tree order using a
  delete-capable, identity-checked handle (also used for newly-created
  destination-directory rollback); no recursive deletion. Skips, late
  arrivals, changed identities or cleanup errors report a partial/uncertain
  move and preserve the clipboard cut transaction. Directory cleanup is a
  separate phase, not rolled back after directories have been removed;
  the recovery map records original source directories. Multiple-root merges,
  oversized trees, type collisions and links still require explicit Windows
  review. The native cross-volume file
  replacement option specifically retains originals on the source volume:
  up to 64 ordinary files from one verified source directory, with at least
  one name conflict, on different fixed volumes. Stage all destination copies,
  compare primary-stream bytes and flush the staged copies, then write recovery
  maps to both volumes before any original names change. Install with old
  destinations backed up, then rename original source files into a unique
  recovery folder on their own volume; original files are not deleted and
  source space is not freed. The dialog explicitly states this tradeoff and
  offers Windows review for a normal move. If source rollback is vetoed or
  original identities cannot be confirmed, keep installed copies alongside
  recovery files instead of risking data loss. Other metadata and alternate
  streams are not independently verified, backups are not automatically
  purged, and the recovery maps are not atomic crash journals. The same
  retained-original protocol now applies to a bounded single-folder
  cross-volume Cut/Move merge (same expanded tree limits): nested
  conflict choices, new/empty directories, numbered recovery slots for
  duplicate leaf names, primary-stream comparison and two recovery maps.
  Verify the expected source remainder and all installed copies/backups,
  then remove only verified empty original directories. Skipped files
  stay in place and keep the cut transaction pending; a failed destination
  install or original retention attempts reverse rollback before cleanup.
  If a source restoration is uncertain, preserve installed copies and
  recovery files. The cleanup phase is nonrecursive and not rolled back
  after removing directories. Both dialogs make it explicit that source
  space is not freed; normal Windows review remains available. Real distinct
  volume testing is pending; automated file and folder protocol tests use
  isolated folders on the Windows runner's single volume. Protected/virtual and unsupported
  operations continue to use Windows confirmations.
  Scale increment: keep the 64-file standalone replacement/queue bounds,
  but use a distinct 50,000-file, 8,192-directory, depth-32 single-tree
  limit. Index the reviewed source/destination and created-directory
  identities; verify the active path's ancestor chain before each mutation
  and perform full linear checkpoints at phase boundaries. Replace nested
  source remainder scans with a path set. Recovery maps are buffered and
  written/flushed to disk without holding a second full map in memory.
  Conflict review includes case-insensitive path search, first/last paging,
  filtered Keep/Replace matches and global selection count; filtering never
  changes hidden choices. Active-path revalidation can allow unaffected
  branches to proceed until a phase checkpoint detects a late change
  elsewhere; recovery then preserves uncertain items. This is not atomic.
  CI covers a 1,024-file actual copy, 160-file cross-volume protocol on a
  single test volume and a synthetic 42,807-conflict search, not a timed
  50,000-file physical-volume benchmark.
  Test duplicate roots, a late arrival, same folder, cancel, and mixed-volume
  moves on Windows.
- [ ] Recovery Manager: available from the folder's More or background menu,
  in a recovery folder or its immediate parent. Enumerate actual previous/
  incoming files and retained-original slots on ordinary fixed disks, including
  interrupted staging with no plan. Bounded searchable inspection shows
  plan-derived original-path hints only; the plan is not a trusted manifest
  or proof of completion. Copy to an explicitly entered new full path outside
  recovery folders; hold non-reparse ancestor and source handles, recheck
  identities, create only a new file, flush and compare primary-stream bytes.
  Copy-out keeps the backup; incomplete copies may leave a partial new file.
  Restore original now moves one reviewed file object to an explicitly entered
  unused name on the same volume through its delete-access handle (no replace),
  preserving its file identity and named streams. Confirm both frozen paths
  before mutation. Cleanup separately confirms permanent removal of one
  inspected backup, requires an explicitly chosen independent outside file
  with equal primary bytes, refuses encryption/named streams/unknown stream
  enumeration, rechecks the root, slot folder and identity, and marks only the
  verified open handle for deletion. No deletion of the comparison file or
  entire recovery folder; no auto-purge. ACL/timestamps/EAs and other metadata
  are not compared before cleanup; warn that original metadata can be lost.
  Recheck stream tables immediately before deletion, not a guarantee against
  adversarial concurrent alternate-stream changes. Refuse protected, linked,
  changed and locked items. Explicit destructive confirmation is bounded to
  336 characters per path so full paths fit the review; longer paths can still
  use non-destructive copy-out. No auto-restore from untrusted plans, no global
  index, no full metadata copy-out or bulk cleanup. Batch copy-out accepts 2–16
  filtered entries (refuses truncated catalogs or paths too long for the review).
  The review pages show each exact selected backup, generated output name and
  existing destination folder. Lock and recheck all sources and the reviewed
  folder identity before creating anything; refuse occupied names, use atomic
  create-new for every output and the mapping list. The list records planned
  mappings, escaped untrusted hints, and a flushed VERIFIED line only after
  primary-data comparison. A failure stops further copies; a partially written
  new file/list may remain. Stop takes effect between files; display confirmed
  counts, never auto-delete a retained backup or output. All recovery workers
  reserve the scheduler atomically; queue admission rejects while reserved and
  recovery cannot start while a transfer is running. Regression tests cover
  duplicate leaf names, stale source, collision, partial result and stop. Windows CI
  passed (50556867157), publish skipped. Individual copy/restore/cleanup now capture
  the actual destination parent identity at review, not only the entered path.
  Cleanup also captures the ordinary, distinct comparison file's stamp (volume,
  index, size, last write and attributes). Recheck the reviewed parent under
  held directory locks and the comparison stamp on its actual read-locked
  handle, then retain existing byte/stream checks and same-handle mutation.
  Reject replaced folders, byte-identical replacement comparison files and
  changed stamps. Review shows the backup size; capture checks the new output
  name is free or the comparison file is distinct and same-sized. Metadata
  capture does not establish ACL, timestamps other than last write, EAs or
  alternate-stream equality. New regression tests cover target folder
  replacement for all three actions, replaced peer and changed peer; Windows CI
  passed (50558229524), publish skipped. Copy-out (individual and batch) now
  attempts creation and modification time preservation: read exact FILETIMEs from
  locked source before copy, compare the primary content and flush, check source
  times again and set the two timestamps only on the new output handle. Re-read
  both after flush, refuse special/unknown times; rounding/unavailable/failed
  metadata is reported separately from verified primary bytes. No metadata
  changes to the backup; last-access time is not preserved (reads can affect it).
  The report records per-file timestamp status, not full-fidelity metadata
  restoration. Tests check both exact times after closing/reopening the
  disposable NTFS output, unchanged source times and bytes, refusal on a
  read-only handle and invalid values, and batch mapping plus persisted output
  times; Windows CI passed (50560147649), publish skipped.
  Basic flag and stream inspection increment: preserve only hidden, archive
  and not-content-indexed bits on verified newly-created outputs. Use
  [FILE_BASIC_INFO](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_basic_info)
  with other time fields zero and NORMAL alone for clearing ordinary flags;
  refuse to modify output flags if unsupported bits would need rewriting.
  Check basic flag matches after setting timestamps; hidden outputs can remain
  hidden in a normal folder view. Inspect bounded 4 KiB
  [FILE_STREAM_INFO](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_stream_info)
  on the source handle before and after copy, validating offsets, lengths,
  alignment and the single size-matched primary entry. Report primary-only at
  inspection, additional streams omitted or unavailable; never copy an ADS by
  name or infer full metadata safety. Cleanup remains fail-closed for extra or
  unverified streams. Encrypted source copy-out is refused at review/worker
  (all batch sources checked before the output map); original-object same-volume
  restore remains available. No ACL, EA, access-time, named stream, compression
  or other storage-flag preservation. Tests cover basic flags on an actual NTFS
  fixture, named-stream reporting with original ADS retained, malformed table
  refusal, encrypted-stamp review refusal, and batch mapping results. Actual
  EFS, mixed volume behavior and non-NTFS timestamp/flag handling need real
  Windows acceptance; Windows CI passed (50561476593), publish skipped.
  Bounded named-data copy-out increment supersedes omission-only reporting:
  keep the 4 KiB aligned FileStreamInfo bound and require a complete valid
  table with one primary entry and unambiguous names. Up to 16 named streams
  and 16 MiB total per file, ASCII alphanumeric/dot/underscore/hyphen names
  (1–128 characters, no leading/trailing dot or case-insensitive duplicate),
  exact $DATA suffix; no arbitrary stream types or untrusted path components.
  Admit named streams only on fixed local NTFS source and destination, check
  source file identity and lock all named source handles against write/delete,
  re-enumerate before creating output. Batch preflights every file and holds
  its source streams before creating the mapping list. If a table is unavailable,
  allow primary data only when the filesystem explicitly reports no named-stream
  support; otherwise refuse and offer original restore/Windows review.
  New destination is created without replacement; verify empty primary and
  stream table first, then create each ADS with create-new, compare file
  volume/index, copy bounded expected bytes, flush and compare byte-for-byte.
  Write ADS before primary payload; a refusal here cannot export primary
  data without its detected streams. Close ADS writers, reopen read-locked,
  check identity and compare again; hold these locks through primary copying,
  basic metadata and exact final source/output table checks. Report verified
  count per file/list; unsupported/changed tables or failed ADS copy are not
  reported as verified. Source and target parent/primary handles stay held.
  Per-stream sharing does not make new-stream creation atomic against a
  concurrent actor; catalog checks reduce but cannot eliminate races.
  An uncertain failure can leave a new partial file, not a completed recovery.
  No deletion/overwrite, no ACL/EA/storage-attribute parity; cleanup still
  refuses any named or unknown stream. Tests cover multiple/empty/Zone.Identifier
  streams, strict admission/size bounds, locked/late source stream, non-NTFS
  admission refusal and competing output stream, batch preflight and mapping.
  Windows CI passed (50562843443), publish skipped; actual cross-volume ADS,
  unsupported filesystems and stream-sharing edge cases still need real Windows acceptance.
  Verify real UI rendering,
  actual separate-volume paths and Windows filesystem-specific behavior.
- [ ] Transfer progress parity: real bytes/time, pause/resume, safely queue
  jobs and reopen via status bar; distinguish system estimates from true speed.
  Serial queue now accepts up to 16 waiting local file COPY requests (at most
  64 ordinary files each), rechecks identities/stamps before execution, and
  exposes a clear-queue action. The progress popup now names the next waiting
  copy (and how many more follow) using the real job label, no estimated time,
  with a Skip next button that removes only that waiting copy (never the
  running job; Clear still removes all). Minimum popup height grew from 350 to
  380 px. Evidence: Windows CI passed for the label line (run 50483822984,
  `2b7adf1`: build success, publish skipped); the Scheduler label-order and
  skip-next logic pass a standalone Linux test. Skip next also passed Windows
  CI (run 50484809157, `22b5dc6`: build success, publish skipped); real popup
  rendering and click behaviour are still pending. Folder
  COPY requests on fixed local drives may now wait too (increment `queue-folders`,
  19 Dec 2026): a waiting folder keeps its identity (volume and file index, no
  reparse point), is refused if replaced or removed, and is never queued into
  itself or a subfolder; its contents are read when the copy runs, as with an
  immediate paste, and conflict prompts behave the same. Unit test added
  (`queued_folder_copy_guards_identity_not_contents`); Windows CI passed
  (run 50487636822, `5b34953`: build success, publish skipped). Other destructive/virtual jobs were
  immediate-only; narrowed Cut support is described below.
  v0.8.36 increment: open Queue (N) in the progress popup to review three
  waiting copies per page, in FIFO order, with first source path, additional
  source count and destination. Cancel removes the exact waiting ticket;
  Skip next also targets the displayed ticket, even if the queue advances.
  Tickets are never reused; a stale click on a started/cancelled job is a no-op.
  Clear waiting explicitly removes all jobs still waiting at click time, not
  the active transfer. Back/Esc returns to progress. Queue-page view follows
  the existing active popup lifetime; reopen via the status bar for a new job.
  Added scheduler unit tests for route order, middle-item cancellation,
  stale tickets, and exhaustion. Real popup rendering pending.
  Follow-up (19 Dec 2026): right-click on a single real filesystem folder →
  Paste into folder. The primary menu uses a WinRust-owned command rather than
  a generic shell Paste verb, including the shell timeout path; the explorer
  fallback menu also has the row. Both grey it out when no supported clipboard
  format is present; use the captured folder, not the selection at click time
  or its parent, and dispatch through the existing transfer/progress pipeline.
  File/multi-selection/Recycle Bin/archive destinations excluded; a vanished
  folder or directory replaced by a file is refused at transfer entry.
  Tests cover the normal/slow/failed shell menu, disabled clipboard, fallback
  routing after selection changes, and single-directory target eligibility.
  Windows CI passed (50496304675); real desktop clipboard copy/cut acceptance pending.
  Follow-up (20 Dec 2026): allow a waiting clipboard CUT only for exactly one
  ordinary writable/unlinked file on the same fixed local NTFS volume, to an
  initially free target. No folders, multi-file/cross-volume moves, aliases,
  reparse parents/leaves, non-NTFS, protected/unavailable targets or recovery
  folders; other cuts, drag moves and virtual operations remain immediate-only.
  Delete was originally excluded; see the narrow Recycle review below. Capture both parent directory identities and the full source
  file stamp; at execution hold both directory chains without delete sharing,
  compare identities, open the source with exclusive READ+DELETE and recheck
  its stamp and actual NTFS filesystem. Lock the clipboard only for the final
  atomic handle rename, verify its original sequence, and never replace/copy/
  delete by pathname or invoke shell/elevation fallback. Fail closed if any
  check fails, if cancelled, or if the target name arrives late. Verify the
  moved file identity and source absence; preserve the cut clipboard on failure
  or uncertain completion; ordinary success uses the existing generation-aware
  completion. Queue tickets display Copy or Move and can be cancelled while
  waiting without changing files or clipboard. Tests cover typed admission,
  stale clipboard, cancelled move, changed source data/identity, both replaced
  parents, collision before and during commit, and identity-preserving success.
  Tests simulate observed clipboard generations; real clipboard contention,
  closure/reopen, and actual desktop use still need acceptance. Windows CI passed
  (50545717212, `7d1eb56`; publish skipped).
  Multi-file deferred Cut increment (20 Dec 2026): admit 2–16 ordinary files
  from one source folder to a single other folder on the same fixed local NTFS
  volume. Require distinct target names/identities and no target conflicts at
  admission; capture every stamp and both shared parent identities. Hold parent
  chains and every exact source handle with exclusive READ+DELETE, reject stale,
  cancelled, unavailable or colliding requests before any rename. Recheck all
  targets and lock the original clipboard generation at finalization. Rename
  sequentially without replacement and verify each moved identity and source
  absence. Stop at the first failure/uncertain result, report verified count,
  retain the cut clipboard and ask the user to reselect remaining files; no
  rollback by pathname, no copying/deleting or escalation fallback. This bounded
  batch is not atomic and cannot be cancelled after finalization starts. Tests
  cover stale clipboard, cancellation, changed second file, duplicate/mixed
  targets and sources, parent replacement, late preflight collision, partial
  success with a late rename collision, and successful retry of remaining files.
  Windows CI passed (50551910059); real Windows acceptance pending. Folder, mixed-source, cross-volume,
  and over-limit cuts remain immediate-only.
  Deferred Recycle review increment (20 Dec 2026): a busy transfer can admit
  just one ordinary fixed-local NTFS file with a captured parent identity and file
  stamp, excluding protected/recovery paths, reparse points and unsupported files.
  At initial single-file scope, permanent Delete, folders, multi-selection and
  unsupported volume types did not queue; see bounded multi-selection increment below. Recycle ticket displays its route, supports waiting cancellation, and
  requires a fresh confirmation (Cancel/Esc/closed owner refuses) when active.
  Recheck parent and file identity after confirmation while holding the parent
  chain and a source handle that allows delete sharing but denies writes. Request
  recycle intent via IFileOperation; the pre-delete sink rejects any mismatching
  path, identity, or non-recycle flag and the post-delete sink requires success
  with a new recycle item. Verify original path absence before success. No
  application-level fallback to permanent delete; native Windows warning remains
  enabled and must be cancelled if offered. This is not an atomic handle rename:
  external rename races between the Shell callback and action cannot be fully
  excluded, and the post-delete check cannot undo a Shell action. Windows CI
  passed (50547656600); real Recycle Bin availability/disabled/full behavior
  and desktop acceptance remain pending. Unit tests exercise scheduler admission, confirmation refusal,
  changed identities and callback intent/completion proof without deleting files.
  Bounded multi-file Recycle review increment (20 Dec 2026): 2–16 ordinary
  files, one fixed local NTFS parent, distinct file identities and names, no
  folders/mixed parents/aliases/reparse points/unsupported volume types/protected
  paths. Reuse one waiting ticket (first file + additional count) and the
  progress-bar review HWND. Show parent, total size, paged names and per-file
  sizes. Enable Recycle all only after every page has been drawn; exact paths
  can be copied explicitly (this changes the clipboard generation and can
  invalidate an older queued Cut). Cancel/Esc/close or owner loss refuses the
  review. Before any mutation, recheck the entire selection, lock the shared
  parent chain and all source handles denying write sharing, then recheck all
  identities again. Each file gets a separate Shell operation, exact pre-delete
  identity/intent callback with live-owner check, and new-item post-delete proof
  plus source absence. Progress is measured by confirmed item count, not an
  individual Shell operation's weighted units. Cancel stops at callbacks or
  before the next item; stop at the first stale/failed/unconfirmed item, report
  verified count, do not attempt later files. No application-level permanent
  fallback or path-based rollback. Share-delete is necessary for the Shell and
  external rename races are not fully excluded; user must cancel any permanent
  deletion warning. Tests simulate reversible scratch renames (no real recycle
  or permanent-delete operation), false success, late changed source, partial
  success, cancellation, final success and page-visit confirmation gating.
  CI and real-desktop acceptance pending. Do not widen beyond this guarded scope
  or release before validating these limits.
- [ ] Properties: compact UI, permissions and metadata editing, previous
  versions and sharing with capability/permission checks. General now edits
  Hidden, file Read-only, Archive and System without changing the other flags.
  General/Details size counting now publishes observed file/folder counts,
  logical bytes and measured allocation bytes progressively (coalesced at
  about 10 updates/second, immediate final result). Totals are labelled
  so-far/partial/stopped, with skipped entries and unknown allocation
  reported separately; never invent a percentage or estimated total.
  Single-file logical size comes directly from metadata; its individual
  allocation query runs in the background. Stop/Recalculate cancels the
  active folder scan between filesystem operations; stale wakes cannot
  replace a newer scan. Folder totals are live traversal estimates, not
  an atomic snapshot; hard-linked paths may be counted more than once.
  Allocation is queried by attributes-only handles without following
  reparse leaves; inaccessible, changing and skipped items remain partial.
  Created, Modified and Accessed timestamps are individually editable in UTC
  with a handle identity and relevant timestamp checks; other timestamps are
  not explicitly changed and filesystem-managed access time may still update.
  Security now reads the descriptor on an identity-checked handle and shows
  explicit/inherited DACL entries, trustee SID, type, flags and mask, plus
  raw SDDL. Native ACL edit increment: for an existing standard explicit
  allow ACE on an ordinary local fixed NTFS file, review and toggle specific
  file rights (data, execute, attributes and EAs). WRITE_DAC is requested
  without auto-elevation; owner, group, generic/standard rights, other ACEs
  and ACL order remain intact. Hold the verified handle during review
  without delete sharing, re-read the descriptor before save and verify
  the result afterward. There is no atomic compare-and-swap for ACLs;
  competing permission edits remain a race and a verification mismatch is
  reported, not blindly rolled back. Explicit Allow creation supports exact
  canonical numeric SID input (up to 96 characters; manual entry does not
  verify account existence). It also supports exact Windows account/group
  name lookup via LookupAccountNameW, reverse LookupAccountSidW verification
  of the resolved user/group/alias/well-known group, and an explicit current
  process-token user SID shortcut (which can differ after elevation).
  Account lookup is user-initiated, bounded in input/returned buffer sizes,
  and runs on one background worker per Properties window; the local Windows
  security authority may consult connected domains. Cancel discards a late
  result, but cannot interrupt an in-flight OS lookup; no second lookup starts
  until the previous one finishes. No account enumeration, credentials,
  privilege change or writes during lookup. Review the canonical qualified
  name, type and full exact SID before choosing rights; stale file/DACL
  state and duplicate explicit Allows are still refused. Review the entire SID and choose
  specific allowed rights; reject duplicate explicit Allow SIDs, zero masks,
  unsupported ordering and nonstandard ACEs when adding. Insert after explicit
  Deny/Allow entries and before the inherited suffix without moving other ACEs.
  An empty (non-null) DACL may receive an explicit Allow; never transform a
  null/absent DACL. Remove one reviewed standard explicit Allow only after a
  distinct confirmation displaying its SID and mask; refuse removal of SYSTEM,
  Administrators, or the last nonzero Allow. Existing opaque entries remain
  byte-preserved during eligible edits/removal. No effective-access calculation
  or promise that a change cannot lock out a user. Inherited/complex Deny/conditional
  or object ACE mutation, inheritable/recursive directory ACL editing, complex inheritance re-enable and recursive inheritance changes,
  effective-access evaluation, bulk account browsing and remote file edits
  remain pending. Guarded Allow add/remove passed Windows CI (50437161540);
  initial Properties/System Properties clarity changes passed CI (50437513268).
  Account lookup passed Windows CI (50438587553); real desktop/domain acceptance remains pending.
  Ownership increment: change one ordinary local fixed NTFS file or folder owner to
  an explicitly resolved user/group SID or the current process-token SID.
  Show current/new full SID in a separate final confirmation, reject manual
  unresolved SIDs for ownership, unsupported/null ACLs and same owner; freeze
  the item identity and complete retrieved descriptor. Reuse the Previous
  Versions local NTFS path guard (ordinary drive-letter path, no volume root,
  no reparse ancestor or leaf); retain verified ancestor/selected-object handles
  without delete sharing and verify the owner handle identity independently.
  Open with READ_CONTROL, file attributes and WRITE_OWNER (not WRITE_DAC),
  backup semantics only on the directory owner handle, no delete sharing, no
  automatic elevation, bypass or privilege enablement. Submit only the owner
  field via SetSecurityInfo on that handle and rely on Windows authorization
  to refuse missing rights or ineligible owner SIDs. Verify exact owner SID,
  primary group SID, DACL bytes/order and retrieved control bits (except the
  owner-defaulted bit). A post-write divergence or read failure is uncertainty,
  never an automatic rollback. Owner assignment can affect effective access
  even when explicit DACL bytes remain unchanged; SACL and effective access
  are not evaluated. Folder owner reviews explicitly apply to the selected
  folder alone: send only OWNER_SECURITY_INFORMATION on its handle, never
  enumerate descendants or issue recursive ownership/DACL changes. File owner
  change passed Windows CI (50438986707). First folder owner CI (50439906494)
  failed during compilation (E0502); compute the folder flag before the
  mutable account input borrow. Replacement CI passed (50440327389). Tests include a nested folder with file/subfolder descriptor and
  content comparison, cancelled review, stale review, a redirected/reparse
  ancestor fixture when the runner permits links, and real owner mutation when
  the token allows a distinct eligible owner. A refused fixture reports the
  skip. No recursive owner replacement; inheritable directory ACL/inheritance
  mutations still require their own reviewed propagation strategy. Real standard/elevated
  account, folder, access-denied and cancellation desktop tests remain required.
  Inheritance increment: one ordinary local fixed NTFS file offers **Disable
  inheritance — keep rules** when its non-null DACL is unprotected, nonempty,
  with a nonzero Allow and supported standard Allow/Deny entries. Retain every
  SID, access mask, used ACE byte and original order, clearing only
  INHERITED_ACE on applicable inherited entries. Refuse generic, opaque,
  unusual inheritance flags or any conversion that would place an explicit
  Deny after an Allow or reorder rules. Review direct/inherited counts, state
  that parent changes no longer flow automatically, and disclose that
  re-enabling later adds eligible parent rules while preserving direct rules. Hold verified ordinary ancestor/selected
  handles, recheck the exact file and descriptor, request WRITE_DAC only for
  security mutation, set DACL plus PROTECTED_DACL_SECURITY_INFORMATION through
  the same handle, then verify protected state, full planned ACL bytes and
  owner/group/identity. Only DACL protection/automatic inheritance/defaulted
  control bits may normalize; report mismatches as uncertain, no blind rollback.
  No rule removal, effective-access computation, directory DACL change, parent
  mutation, privilege enablement or auto-elevation. Tests cover supported and
  refused conversions plus a disposable NTFS file inheriting a controlled
  parent DACL, cancel/stale review, parent/sibling descriptors and content.
  Disable-inheritance/keep-rules passed Windows CI (50441322769).
  Enable increment: a protected, ordinary single-link fixed NTFS file with
  standard canonical explicit DACL can review every effective inheritable
  parent ACE (up to 32) before enabling inheritance. Keep all direct ACEs
  including previously converted copies; append standard object-inheritable
  Allow/Deny ACEs in parent order, with effective file inheritance flags.
  Container-only rules do not flow to files. Refuse generic mapping, creator
  SID substitution, nonstandard/invalid ACEs, null/empty parent DACL,
  noncanonical explicit order, hard links and unknown identities. Parent
  folder identity and ACL are checked against held ancestor handles; both
  descriptors are rechecked before applying and the parent is checked again
  afterwards. Request unprotected DACL state with the reviewed ACL, verify
  all applicable ACE bytes, protection, owner/group and identity, and report
  uncertainty if Windows normalizes differently or another process changes the
  descriptor. There is no atomic parent/child security-descriptor transaction;
  no blind rollback, automatic elevation, or directory mutation is attempted.
  Paginated preview shows exact SID, Allow/Deny and mask before confirmation;
  future parent changes may affect access. Synthetic derivation tests and a
  disposable disable/enable round trip cover direct-rule retention, cancel,
  stale review, parent/sibling descriptors and file contents. Enable inheritance
  passed Windows CI (50442746248); real Windows GUI acceptance remains pending.
  Folder-only ACL increment: allow standard direct, non-inheritable Allow
  add/edit/remove on ordinary local fixed NTFS folders with canonical standard
  Allow/Deny ACLs and an effective nonzero Allow. Show folder-specific rights
  (List folder/Create files/Create folders/Traverse folder), exact SID/mask,
  and explicit "This folder only" scope. Preserve all other ACE bytes, order,
  existing propagation flags, primary group, owner and protection. Reject
  inherited/inheritable rule mutations, generic or opaque folder DACLs,
  unsupported order/flags, null/empty ACL, removing the final effective Allow,
  protected principal removal, volume roots and reparse ancestors.
  Hold verified selected and ancestor handles through review. At save acquire
  an exclusive directory-list handle with WRITE_DAC (not a metadata-only
  handle); if sharing or permissions prevent it, refuse without fallback.
  Microsoft's documented SetSecurityInfo exclusive-directory case prevents
  automatic descendant propagation; the exclusive handle is held only for
  save. Stop the local size scan before save; concurrent folder reads may still
  cause a temporary refusal. Verify exact reviewed folder identity, full ACL,
  owner/group and protection after mutation. No recursive edits, automatic
  elevation or blind rollback. Pure tests cover insertion/removal, refusal of
  inheritable/opaque/invalid rules and the last effective Allow. Disposable
  NTFS fixture tests cancel, busy-directory refusal, add/edit/remove,
  stale review, parent/sibling and existing nested descendants' descriptor
  and content comparisons, and no new ACE on subsequent children.
  Folder-only Windows CI passed (50444608085); real Windows desktop
  acceptance is still pending.
  Deny increment: on an ordinary, single-link local fixed NTFS file with a
  canonical standard non-null DACL and a nonzero Allow, use Deny… with exact
  Windows name lookup, full identity/SID review and ordinary user type
  (canonical local/domain account SID, RID >= 1000). Do not add/strengthen
  denial for the current process SID, owner, primary group, built-in/service,
  group or unresolved identities. Add standard direct Deny after existing
  explicit Denies but before explicit Allows/inherited ACEs; reuse one
  matching standard explicit Deny for the resolved user instead of duplicating
  it. Refuse multiple matching entries. Bounded file data/EA/attribute/execute
  rights only; no DELETE, WRITE_DAC, WRITE_OWNER, generic/advanced or inherited
  Deny mutation. Existing supported explicit Deny rows can reduce/remove
  reviewed denial, including group rows; increasing a mask requires the
  separate resolved-user flow. Both adding and removing a denial may change
  access; show exact SID, selected rights and old/new mask, then require a
  separate confirm screen. No effective-access claim, no elevated privilege,
  no directory mutation in this initial single-file increment. Hold verified selected/ancestor handles,
  recheck single-link identity and exact descriptor, use same-handle DACL
  write and verify full ACE bytes/order, owner/group/protection. Report
  uncertainty, never blindly roll back. Pure tests cover canonical insertion,
  duplicate/refused identities and masks, and byte-preserving edits/removal.
  Disposable NTFS descriptor fixture uses a synthetic non-current SID to
  exercise cancel/add/strengthen/reduce/remove and unchanged parent/sibling
  descriptors and contents; it does not establish real account access outcomes.
  Deny Windows CI passed (50445111150); real Windows user/group access
  acceptance remains pending.
  Folder-only Deny increment: extend the same verified-user add/strengthen
  and eligible direct-rule reduce/remove flows to ordinary local fixed NTFS
  folders with supported canonical standard DACLs and a nonzero effective
  Allow. Use folder-specific list/create/traverse/EA/attribute rights; insert
  after every explicit Deny (including propagating ones) before Allow and
  inherited entries; preserve existing inherited/inheritable rules, order,
  and bytes. The new rule is explicit and non-inheritable (flags = 0).
  Hold verified item and ancestor handles during review; stop the Properties
  size scan before save, open the same folder with exclusive directory-list
  access as in the folder Allow flow, revalidate and write through that
  handle only. Refuse a busy folder without falling back to shared mutation.
  Verify exact DACL, identity, owner/group and descriptor protection; no
  auto-elevation or blind rollback. The review and confirmation distinguish
  unchanged child ACLs from actual access through this folder, which may be
  affected by its Deny even without propagation. Pure tests cover insertion
  around explicit propagating and inherited ACEs, scope rejection, unsupported
  generic and ineffective Allow, and edit/remove preservation. Disposable
  nested NTFS tests cover cancel and busy-folder refusal, add/strengthen/
  reduce/remove, stale review, unchanged parent/sibling/existing descendant
  descriptors and contents, and no Deny inherited by future files or folders.
  This uses a synthetic non-current SID, not a real account access test.
  Folder-only Deny passed Windows CI (50462213174); real desktop/account
  acceptance is pending. Inheritable and recursive Deny, broader account/
  rights support remain out of scope.
  Folder disable-inheritance increment: extend the Keep & disable review to
  ordinary local fixed NTFS folders. Convert inherited ACEs into explicit
  rules in their existing order, clearing only the inherited bit; retain
  OI/CI/NP/IO propagation flags, exact SID/mask, and all other ACE bytes.
  Require a standard canonical DACL with a nonzero effective Allow; refuse
  creator/SELF substitutions, generic/opaque ACEs, bad flags, null/empty
  descriptors and any conversion that would put a Deny after an Allow.
  Show direct/inherited counts, explain this stops inheritance from the
  parent, not future inheritance by newly created children, and explicitly
  explained (at that stage) that folder re-enable was not yet available in WinRust. Lock
  verified selected/ancestor handles for review; stop the folder size scan
  before acquiring an exclusive directory-list handle for save. As documented
  by SetSecurityInfo, use that handle only to avoid rewriting existing
  descendants. Refuse busy folders without a shared/path mutation fallback.
  Verify identity, owner/group, protection flag and exact planned DACL after
  save; no elevation or blind rollback. Single-file conversion also refuses
  multiple hard links at review/save. Pure tests verify only the inherited
  marker changes and reject unsafe ordering, flags, generic/creator and
  ineffective Allow. Disposable nested NTFS fixture covers cancel, busy
  refusal, stale review, exact target conversion, untouched parent/sibling/
  existing descendants and contents, and equivalent inherited ACLs on new
  files/folders. Folder-only disable-inheritance passed Windows CI
  (50464497385); real desktop acceptance remains pending.
  Folder re-enable-inheritance increment: extend the paginated Enable review
  to an ordinary local fixed NTFS folder with a protected standard DACL and
  explicit concrete rules. Retain all direct ACE bytes (including previously
  converted copies); append eligible parent ACEs in reviewed order. Apply
  Microsoft's [ordinary container inheritance rules](https://learn.microsoft.com/en-us/windows/win32/secauthz/ace-inheritance-rules):
  CI creates an effective rule, preserving OI/CI unless NP stops inheritance;
  OI alone becomes inherit-only for files below unless NP prevents it.
  Refuse unsupported, generic, applicable creator/SELF, noncanonical, null/empty ACLs
  and more than 32 selected parent rules. Show exact SID, rights/mask, the
  folder/file/subfolder scope and flags of each new entry; review every page.
  Warn that existing child ACLs aren't rewritten by this save but future
  children and subsequent parent changes may inherit different permissions.
  Securely hold the selected folder and ancestor handles, snapshot/recheck
  the parent and folder, stop size counting, acquire exclusive directory-list
  access for SetSecurityInfo with DACL unprotection, and verify exact planned
  DACL, unprotection, owner/group and unchanged parent descriptor. Refuse a
  busy folder without shared mutation; no elevation or blind rollback.
  Pure tests cover the supported scope combinations, unchanged direct rules,
  excessive rules and unsupported flags, masks and principals. Disposable
  NTFS tests compare the reviewed inherited suffix against a Windows-created
  sibling, check cancel, busy refusal, changed parent and stale descriptor, ensure existing
  descendants/parent/sibling ACLs and contents remain unchanged, and verify
  retained inheritance scopes on new files/folders. Folder re-enable passed
  Windows CI (50465600889); real desktop acceptance is pending. Removing inherited rules instead of
  retaining them, broader ACE editing and recursive propagation remain separate flows.
  Scoped Allow increment: add seven explicit standard folder scopes (folder
  only; folder + files + subfolders; folder + files; folder + subfolders;
  files + subfolders only; files only; subfolders only). Set the corresponding
  OI/CI/IO flags according to Windows inheritance rules. Default to folder
  only if available; if the same SID already has that scope, require an
  explicit available scope choice rather than silently granting inheritance.
  Preserve separate rules with distinct scope, reject duplicate SID/scope,
  inherited/opaque/noncanonical rules and unsupported flags. Scope addition,
  modification and removal are bounded to data/EA/attribute/execute rights
  and concrete SIDs; do not grant administrative rights or change critical
  built-in SYSTEM/Administrators or creator/SELF scopes. Protect the last
  effective Allow from becoming inherit-only or being removed. Show friendly
  scope labels, exact SID, selected rights and before/after scope/mask;
  require a separate confirmation when an inheritable ACE is involved. The
  exclusive directory-list save modifies only the selected folder descriptor,
  preserves all unrelated ACEs and verifies identity, bytes, owner/group and
  protection. Existing descendants are explicitly not rewritten; new objects
  inherit from immediate parents, and later propagation may affect existing
  children. No recursion, elevation or shared/path mutation fallback. Pure
  tests cover all seven flags, exact byte preservation, duplicate and invalid
  scope refusal, administrative/critical principal and last-Allow protection.
  Disposable nested NTFS tests cover cancel, busy refusal, stale review,
  add/scope+mask edit/remove, unchanged existing descendants/parent/sibling
  ACLs and content, changed scope on newly created files and directories,
  and no inherited scoped rule on subsequent children after removal. Scoped
  Allow passed Windows CI (50466354025); real user/desktop acceptance remains
  pending.
  Scoped Deny increment: support the same seven explicit folder scopes for
  bounded data/EA/attribute/execute rights. Use exactly resolved ordinary
  local/domain Windows users for new/stronger Deny and any scope change;
  reject the current process user, owner, primary group and unsupported or
  ambiguous multiple explicit Deny entries. Reuse a single existing direct
  or supported scoped Deny for that verified SID rather than adding a
  separate overlapping Deny. Eligible existing rows allow only reduction
  or removal of the exact rule (including standard group rules), never scope
  change or a new denied right without account verification. Preserve the
  explicit Deny prefix before Allow/inherited rules and leave unrelated
  ACE bytes unchanged. Show scope, SID and old/new mask; confirm independently
  even for scope-only changes. Recheck the user's eligibility before saving
  a stronger denial or changed scope. Exclusive directory-list save prevents
  rewriting existing child ACLs; new children may inherit the new Deny and
  actual access through the folder may change. No elevation, recursive
  mutation or shared fallback; verify the exact descriptor and report uncertainty
  without blind rollback. Pure tests cover all seven flags, unsupported scope,
  protected principal/mask, duplicate explicit Deny, scope-only review,
  reduction/removal and order/byte preservation. Disposable NTFS nested tests
  cover cancel, busy refusal, stale review, add, verified scope-only change,
  strengthen, existing-row reduction/removal, unchanged old child/parent/
  sibling descriptors and content, and actual inherited ACE scope on new
  child files/folders. Synthetic SID tests do not establish real account
  access; Scoped Deny passed Windows CI (50467273394), with publish skipped.
  Real user/desktop acceptance remains pending.
  Existing-child propagation preview increment: from an unchanged saved
  standard explicit inheritable Allow or Deny rule, launch a cancellable
  read-only worker for a local ordinary NTFS tree. Compare proposed inherited
  flags and exact SID/kind/mask to existing ACLs; distinguish missing-rule
  candidates, matching inherited rules (not proof of provenance), conflicts,
  protected DACLs, unsupported/unavailable entries and out-of-scope files.
  Verify ordinary canonical paths, volume, identity and ACL snapshots; reject
  ambiguous root SID rules, reparse points, multiple hard links and unsafe
  ACL branches. Bound traversal to 256 entries and 24 directory levels and
  disclose partial coverage; never follow a blocked branch. Present three
  rows per page, summary, copyable report and cancel/close in the Properties
  style. Preview does not write or elevate; no claim of complete effective
  access or atomic snapshot. See [ACE inheritance rules](https://learn.microsoft.com/en-us/windows/win32/secauthz/ace-inheritance-rules)
  and [ACE inheritance protection](https://learn.microsoft.com/en-us/windows/win32/secauthz/ace-inheritance).
  New tests cover classification/scope, limited/cancelled/stale preview and
  unchanged old/new descendant ACLs on a disposable NTFS tree. Recursive
  Preview passed Windows CI (50468495772); real desktop acceptance pending.
  Recursive Allow Apply increment: retain exact identity/path/ACL snapshots
  from the completed preview. Offer Apply only where the full immediate-parent
  derived inherited ACE suffix, excluding the selected missing standard Allow,
  matches the existing inherited suffix byte for byte in the same order.
  Matching rows are not rewritten; ambiguous provenance, unsupported rule
  layouts, partial coverage and blocked paths remain read-only.
  Show exact SID, mask, scope and candidate count in separate confirmation;
  allow return to preview without writing. Run a fresh complete scan, compare
  every reviewed path and descriptor, open/retain WRITE_DAC handles for all
  candidates and ordinary no-delete attribute handles before the first write.
  Use exclusive directory-list handles for folder changes to suppress automatic
  descendant propagation ([SetSecurityInfo](https://learn.microsoft.com/en-us/windows/desktop/api/aclapi/nf-aclapi-setsecurityinfo)).
  Recheck root, ancestors, item, and link count; insert only the selected ACE
  at the derived inherited position. Verify exact resulting ACL, identity,
  owner/group/protection and unrelated bytes. Stop at the first discrepancy;
  no elevation, broad rewrite, blind rollback or atomicity claim. Report
  verified count, failed path, uncertain attempted write, and final tree
  recheck; cancellation stops between items and completed changes remain.
  Closing the dialog requests cancellation; keep it open for the result.
  Tests cover missing/matching suffix, differing order/mask/extra rules,
  Deny refusal, bounded/stale/cancelled and busy preflight, interrupted Apply
  and fresh retry on a disposable NTFS tree, unchanged unrelated ACEs,
  root/parent/sibling descriptors and file contents. Recursive Allow Apply
  passed Windows CI (50470205937), including workspace tests; publish skipped.
  Real desktop acceptance remains pending.
  Recursive Deny Apply increment: require a saved unambiguous inheritable
  standard Deny and exactly resolved ordinary Windows user. Reverse-resolve
  its numeric SID, resolve the qualified account name again and confirm
  matching SID/type; require Windows S4U authorization context with verified
  group SIDs. Refuse unresolved SID/group, protected built-in or domain
  administrator/operator groups (including deny-only membership), current
  process user, owner/primary group of root or any in-scope child, unsupported
  descriptor or incomplete review. Require exact parent-derived inherited
  suffix/order and no unrelated changes as in Allow. For each proposed write,
  create read-only owner/group/DACL descriptors, verify their exact ACL bytes,
  then use the current process identification token to compare all displayed
  rights before/after. Require unchanged results and ordinary READ_CONTROL
  and WRITE_DAC retention without privilege. For effective (not inherit-only)
  Deny ACEs use S4U context to require each selected bit is denied in the
  proposed descriptor; do not claim real user logon/path/policy access.
  Re-resolve the user and authorization context before apply and check again
  per item; no elevation/impersonation, privilege adjustment, broad rewrite
  or rollback. Display verified account, SID, scope, mask/count and explicit
  Deny warning/confirmation; share bounded preflight, progress, cancellation,
  per-item verification and partial/uncertain result reporting with Allow.
  Missing S4U, failed checks or prior Allow granting the proposed denied right
  keep Apply disabled. Tests cover exact Deny suffix, protected identity
  and group checks, temporary descriptor round-trip/current-token evaluation,
  owner/primary-group/current-user refusal, and unresolved synthetic SID
  preview with no writes on a disposable NTFS tree. No real alternate Windows
  account is created in CI; positive recursive Deny apply/access/recovery
  with distinct actual local and domain users requires manual acceptance
  before release. Recursive Deny Apply passed Windows CI (50470966588), including workspace tests; publish skipped. See [Authz context information](https://learn.microsoft.com/en-us/windows/win32/api/authz/ne-authz-authz_context_information_class)
  and [AccessCheck](https://learn.microsoft.com/en-us/windows/win32/api/securitybaseapi/nf-securitybaseapi-accesscheck).
  Selected standard rights increment: separate Basic and Advanced rights
  pages in the compact Properties editor. Allow exposes Delete, Read
  permissions, Synchronize and (folders only) Delete children. Deny exposes
  Delete and folder-only Delete children, with the same verified-user
  strengthening/scope checks and reduction/removal-only existing-row flow.
  Reject Delete children in file-inheritable scopes; require supported
  standard ACL and noncritical concrete principal for extra Allow rights.
  Preserve other rights and exact ACE bytes/order, refuse changes to
  WRITE_DAC/WRITE_OWNER and sensitive Deny READ_CONTROL/SYNCHRONIZE.
  Separate confirmation shows named rights differences plus old/new
  mask and scope. File Allow now uses verified path/ancestor locks and
  refuses hard links, with link-count recheck at save and verification.
  Tests cover inappropriate scope, protected principals, unrelated ACE
  preservation, Deny strengthening refusal, direct file Allow and scoped
  folder Allow/Deny saved masks, existing child preservation and future
  subfolder-only inheritance on NTFS. Windows CI passed (50472343281),
  including build and workspace tests; publish skipped. Real desktop/account
  acceptance remains required. References:
  [File access rights](https://learn.microsoft.com/en-us/windows/win32/fileio/file-access-rights-constants)
  and [ACE inheritance rules](https://learn.microsoft.com/en-us/windows/win32/secauthz/ace-inheritance-rules).
  Immediate-child inheritance increment: retain the seven ordinary scopes
  and add six NO_PROPAGATE variants for the selected folder plus immediate
  files/subfolders or immediate files/subfolders only, on a separate compact
  scope page. Changing pages never changes the selected rule; a scope choice
  still requires review and explicit confirmation. Existing-child ACLs are
  not rewritten during the folder-only save. New immediate children inherit
  effective entries with propagation flags cleared, so their children do
  not inherit this rule. Use the same concrete principal, canonical ACL,
  verified-user Deny and folder-only Delete children constraints.
  Existing-child preview and bounded Apply stop at immediate children for
  these scopes; grandchildren are outside the selected rule and are not
  enumerated. Strict inherited suffix/mask/order verification and separate
  authorization checks remain required. Tests cover all six flag combinations
  in pure derivation/edit tests and disposable NTFS Allow/Deny fixtures,
  exact initial descriptor retention, immediate candidate counts, bounded
  Allow Apply, synthetic-user recursive Deny refusal, and first-level-only
  inheritance with unchanged grandchild descriptors. Windows CI passed
  (50476822059), publish skipped; separate real local/domain user and desktop
  acceptance still required.
  See [ACE inheritance rules](https://learn.microsoft.com/en-us/windows/win32/secauthz/ace-inheritance-rules).
  Next: validate the selected rights, immediate-child scopes and both bounded
  Apply flows, evaluate remaining account/rights variants and unsupported
  ACE types; Sharing development proceeds in parallel with acceptance.
  Effective Access increment: on an ordinary local fixed NTFS file/folder,
  open the selected item's verified path with READ_CONTROL/FILE_READ_ATTRIBUTES
  only; hold ordinary ancestor and item handles, recheck exact identity and
  descriptor from the Properties snapshot. Evaluate the same retrieved
  owner/group/DACL using native [AccessCheck](https://learn.microsoft.com/en-us/windows/win32/api/securitybaseapi/nf-securitybaseapi-accesscheck)
  and a duplicate identification token from the current WinRust process,
  with file generic mapping and one specific access mask per result. Show
  exact evaluated user SID, 13 file or 14 folder rights with folder labels,
  Granted/Not granted and privilege-used status; distinguish API failure
  from denial, null/absent DACL from empty non-null DACL, refuse generic,
  advanced/callback/conditional/unsupported ACL entries. Native token context
  includes its real groups/restrictions; do not infer results from individual
  ACEs, impersonate, adjust privileges, read file contents or mutate security.
  Check runs on a background worker, with cancel discarding a late result
  and no raw pointer payload. Verify the descriptor has not changed while
  evaluating. Results are paginated and copyable; explicitly limit them to
  the retrieved descriptor and this exact process token, not a real file-open
  test or the signed-in user's alternate/elevated logon. Mandatory integrity,
  central policy, shares, parent traversal, encryption, locking and other
  real logon tokens remain outside the current-process check.
  Tests use the real token with in-memory null/empty/explicit Deny descriptors
  and a disposable NTFS file/folder with a direct denial and group grant,
  verify expected mask outcomes, stale descriptor rejection, unsupported
  ACE refusal, unchanged target/parent/sibling ACL/content and actual file
  read vs refused write-open for that controlled fixture. Current-process
  Effective Access passed Windows CI (50446022747); real desktop,
  elevated and restricted token acceptance remains pending.
  Named-user increment: choose current process or another exactly resolved
  local/domain Windows user, confirm name/type and exact SID via existing
  background account lookup. Require Windows [AuthzInitializeContextFromSid](https://learn.microsoft.com/en-us/windows/win32/api/authz/nf-authz-authzinitializecontextfromsid)
  with AUTHZ_REQUIRE_S4U_LOGON, not a SID-only context or partial group
  lookup. Refuse groups, unresolved/unsupported identities, unavailable S4U
  and effective SELF ACEs requiring an object-specific context. Verify the
  user SID in the returned authorization context. Use AuthzAccessCheck on
  the verified same owner/group/DACL, one specific right per request; distinguish
  per-result denial from any API or unavailable authorization error. Create
  the authorization context before acquiring ordinary selected/ancestor
  handles so a slow connected-domain lookup does not lock the path. Free the
  client context before its resource manager; no credentials, thread
  impersonation, account impersonation actions, privilege computation/elevation,
  central-policy evaluation, file data reads or ACL mutation. Results clearly
  read S4U user estimate, not that user's interactive/elevated/logged-on token;
  group/logon/device/privilege details may differ in another real session.
  Preserve current-process AccessCheck as a separate token-based option.
  Show the returned SID, paginated rights and copyable report with context
  limitations. Cancellation discards late background results; no fallback
  to the current process token. Tests build a context from the real token
  only as a test fixture for Authz check and user SID extraction, validate
  Deny/Allow/group rights and reject group principals. Exercise real S4U
  when available; explicitly verify/report unavailable S4U on restricted
  CI runners. Named-user Effective Access passed Windows CI (50447493859);
  real local/domain user/elevated-context comparison remains required; this
  is not a claim of actual file-open access.
  Sharing now queries active local SMB shares (level 502) on a
  background worker rather than inferring live state from registry entries.
  It exposes only exact same-folder matches on fixed local NTFS, checks
  folder identity and current token SID, reports unavailable Server service,
  denied access or incomplete enumeration, and does not infer absence from
  failed reads. The first management increment creates an explicitly
  confirmed ordinary named share with a non-null DACL granting read/execute
  only to the current process's Windows account SID (NTFS ACLs still apply);
  existing shares cannot be overwritten. Only an idle, exact-path share
  marked WinRust-managed with the same restrictive descriptor and account
  may be removed after explicit confirmation; refuse active connections and
  re-check the name, folder, descriptor and connection count immediately
  before removal. Local directory handles are checked and held during
  mutations; NetShareDel has no atomic compare/delete or connection veto so
  a competing connection or share change can still race the check. Both
  mutations verify the result; uncertain results are reported, not blindly
  rolled back. No firewall, service, NTFS or privilege/elevation changes.
  Other shares, parent/DFS/remote/cluster shares, roots, long-path folders,
  arbitrary account selection and arbitrary share ACL editing remain out
  of scope for the first increment. Real authenticated share create/remove
  tests are still required.
  Share permissions increment: inspect the returned SMB security descriptor
  without touching NTFS permissions; parse up to 128 ACEs, display standard
  Allow/Deny with exact mask, flags and SID, represent advanced entries as
  opaque, distinguish absent/NULL/empty/unavailable/oversized DACLs; provide
  paginated Details and copyable review. Do not infer effective network
  access. Default Read; explicitly select Change (0x001301bf, read/execute,
  write, DELETE, excluding WRITE_DAC, WRITE_OWNER and FILE_DELETE_CHILD).
  Separate confirmation displays share name, UNC, current SID, scope and
  deletion warning. A restrictive single explicit Allow is validated before
  NetShareAdd and re-read afterward; neither mode changes NTFS ACLs/firewall/
  service state. Distinct exact markers identify managed Read/Change shares;
  removal remains restricted to matching SID/marker/mask and zero connections
  with full ACE-byte snapshot comparison and verified folder/ancestor locks.
  Other/advanced ACLs are inspection-only. Descriptor tests evaluate both
  modes, no broad grant, marker mismatch, active connection refusal, empty,
  absent and NULL DACL and multiple-entry inspection. Windows CI passed
  (50478529201), including full build and test steps; publish skipped.
  Live SMB service, actual authenticated access/denial and competing-client
  acceptance remain required. Named-account increment (19 Dec 2026, Windows CI
  50480744404 passed; not acceptance): Create share has Choose account. An exact
  Windows user name (no raw SID, group or wildcard) is resolved on a background
  worker with LookupAccountNameW plus reverse SID verification; the canonical
  name, type and full SID are reviewed, and the name is resolved again on the
  worker immediately before NetShareAdd (any SID/name/type change is refused).
  Accepted: ordinary local/domain user SIDs (S-1-5-21 with RID 500 or 1000+) and
  Entra ID user SIDs (S-1-12-1); refused: groups, built-in/well-known principals
  (Everyone, Users, Authenticated Users, Administrators, SYSTEM...), Guest, domain
  groups and unresolved names. Default stays current-account Read, and the
  share ACL is still exactly one Allow ACE (Read or Change, never Full Control).
  The operator is distinguished from the grantee: a share granted to another
  user records `; creator <operator SID>` in its remark, and is managed/removable
  only by that creator while idle; current-account shares keep the original
  marker, so the managed-share guard is not widened. Unit tests cover the
  accepted/refused SID classes, creator binding and non-transferability; real
  named-user authenticated access/denial and domain/Entra accounts are still
  untested. Permission-change increment (19 Dec 2026, Windows CI 50482138263 passed): the
  share details page offers To Change / To Read only for an idle share whose
  marker, exact path, single Allow ACE (Read or Change, flags 0) and creator
  match this operator. Review shows old/new level and the grantee SID; apply
  rechecks the folder identity, operator SID, live share equality and zero
  connections, then uses NetShareSetInfo level 1004 (marker) and 1501 (DACL).
  These are two non-atomic calls: narrowing writes the DACL first, widening
  writes it last, so access is never widened before the marker changes. The
  result is re-read and verified; a partial or unverifiable state is reported
  and not rolled back (the share then shows as inspect-only). No Full Control,
  NTFS/firewall/service change or elevation. Tests cover idle/managed
  eligibility, marker/DACL mismatch and creator binding; real authenticated
  client access after a change and concurrent connections remain untested. See [SHARE_INFO_502](https://learn.microsoft.com/en-us/windows/win32/api/lmshare/ns-lmshare-share_info_502).
  Previous Versions now queries existing
  client-accessible local VSS snapshots through WMI Win32_ShadowCopy in
  a bounded background enumeration (no backup creation/mount/deletion or
  elevation). Match the live handle's volume GUID and ordinary relative
  path to the provider's verified snapshot ID and shadow-device spelling;
  reject reparse points along both paths and verify the snapshot handle's
  NT device. List only versions whose path and item type are accessible,
  sort valid provider timestamps in UTC, report missing paths and unreadable
  entries distinctly, and report provider access/timeout failures rather
  than claiming there are no backups. File export is an explicit Save copy
  to a user-reviewed NEW sibling name (ordinary unencrypted, online NTFS
  file, up to 2 GiB, no named streams). Recheck live identity, snapshot
  identity/provider and source stamp, hold parent directory handles,
  create a unique staging file with no replacement, flush and compare
  primary bytes, then publish via same-handle no-replace rename. No
  in-place restore or silent overwrite; a refused/incomplete publication
  retains the distinctly named staging file for review. Exports inherit
  destination permissions and do not restore metadata, ACLs or EAs.
  Eligible VSS directory versions now offer bounded Save copy to an unused
  sibling name; preserve folder names and empty directories, not original
  ACLs, metadata, EAs or hard-link topology. Preflight exact snapshot paths,
  ordinary file identities, directory/file stream checks, depth (16), entry
  count (1,024 descendants), path length and total primary bytes (2 GiB).
  Reject any unsupported or unreadable member before staging. Build an
  exclusive new staging directory, verify bytes and complete layout, recheck
  snapshot provider and manifests, and publish the verified root by the same
  handle with no replacement. Incomplete staging trees are distinctly named
  and never recursively purged by this operation. Child handles must be closed
  before directory rename; a concurrent same-user mutation can still race the
  final check, so a post-publication identity/layout mismatch reports uncertainty.
  Larger/unsupported items, non-client-accessible snapshots, in-place recovery,
  and remote/other backup providers remain pending; real VSS namespace,
  directory stream enumeration and folder rename acceptance are required. File History configuration is read independently on a
  separate background COM worker using IFhConfigMgr (current caller,
  read-only); unsupported providers report unavailable. Direct-copy discovery
  uses the current user's LocalAppData known folder and both local Config1/
  Config2.xml files (Windows XML parser, DTD and external resolution off,
  bounded depth/read). Require agreement on the user ID, computer, relative
  store, configured target drive and volume GUID, match the connected
  volume's GUID and both target-side XML copies. Only one exact mapped
  directory under FileHistory/user/computer/Data is inspected for the
  selected ordinary live NTFS file, never other datasets. Reject reparse
  points, remote paths, unavailable files and inconsistent configurations.
  Match the exact stem/extension and valid UTC timestamp, verify ordinary
  handles, sort by date and show actual sizes; limit to 16,384 entries,
  256 matches and eight seconds between I/O operations. Show incomplete/
  unreadable results explicitly. Configuration is posted before scanning;
  VSS rows and action mapping do not shift when History results arrive.
  Direct-name candidates remain catalog-unverified. For an eligible ordinary
  local NTFS backup file up to 2 GiB, Copy opens a source-labelled review
  with date/size, explicit new sibling name, and no-overwrite warning.
  Freeze the reviewed dataset, live item identity, directory identity,
  exact file path/name/date and source stamp. Only enable History row
  actions after the VSS row count settles; VSS and History inspections
  still run independently. Reload IFhConfigMgr and both local/target XML
  pairs, recheck drive GUID (distinct backup and live volumes), mapped
  directory, live item and exact file stamp, hold verified ancestor and
  source handles while copying. Use the shared VSS no-replace staging,
  flush, compare primary bytes, recheck stamp and stream table, and publish
  by the same handle; refuse named/unknown streams, encryption, offline
  items, changed/locked data or an existing destination. Original and
  backup are not written/deleted; interrupted/refused publication can leave
  a distinctly named staging file for review. Output inherits destination
  permissions, with no metadata, ACL or EA restoration. Non-NTFS or larger
  backups remain list-only; no service start, configuration/catalog mutation,
  network scan or elevation. Overflow ($OF), staging, renamed/deleted items,
  folders, other datasets and unsupported layouts are not inferred.
  Guarded File History file copy passed Windows CI (run 50434392530).
  Bounded VSS folder copy also passed Windows CI (run 50435802976); real VSS acceptance remains pending.
  Next: real authenticated Sharing acceptance (named account and Read/Change
  edits are on the branch), real VSS folder
  and configured File History acceptance, catalog-aware File History folder
  recovery, remaining supported ACL/Deny rights/account classes and advanced
  ACE types, real file/folder inheritance, ownership, current/named-user
  Effective Access and bounded existing-child Allow/Deny Apply acceptance.
- [ ] MTP/PTP browsing and transfer. Initial read-only WPD browser uses
  IPortableDeviceManager discovery, GENERIC_READ device sessions and bounded
  object/property enumeration (32 devices, 512 objects per listing, depth 32).
  A WinRust-owned Portable devices window supports selecting a device,
  storage/folder navigation, Back/Refresh/Devices and paged results. Never
  reinterpret object IDs as local paths; exact ID and parent are verified,
  unsupported types and incomplete/limited lists are explicit. All COM
  interfaces remain on one worker; closing the window does not block on a
  slow provider, and a pending worker prevents duplicate sessions. The browsing session does not write, rename or delete. Six pure model/worker tests and one
  Explorer route test; Windows CI passed (50609015814). Single-file WPD-to-local
  guarded copy-out now supports known generic/image/video/audio/document types
  with safe original names, persistent ID and size up to 16 GiB. Native folder
  picker and explicit full-path review; local fixed NTFS only, no reparse
  ancestors or overwrite. Verify source metadata before/after two resource reads,
  compare primary bytes and EOF, flush, then no-replace rename of held staging
  handle. A cancelled/failed/unpublished copy may leave .winrust-partial;
  late collision never replaces the existing target. Separate byte progress
  for copy and verification; cooperative cancellation, not a guarantee of
  interrupting a blocked driver or proving an atomic device-side snapshot. Eight new regressions plus route update;
  Windows CI passed (50610862053). Initial guarded copy-in is implemented for
  one ordinary local NTFS .txt/.bin file, ASCII filename up to 180 UTF-16 units,
  16 GiB, primary data only. Require fully reviewable source/parent identity,
  complete bounded sibling names, and the selected WPD folder's own/parent/
  persistent IDs. Open a separate write session only after explicit review;
  hold the source and exclusive slot, recheck before Create and Commit. Revert
  a failed/canceled uncommitted stream, return a new object ID after commit,
  confirm object properties and compare all bytes and EOF against the source.
  No update/delete or overwrite API. Uncertain commit/readback remains an
  explicit failure requiring inspection, not automatic retry; WPD provider
  concurrency and naming behavior are not transactional. Five focused tests;
  Windows CI passed (50613556054). The media/generic follow-up admits 16 file
  extensions, including JPEG/PNG/GIF/BMP/TIFF, MP3/WAV/FLAC, MP4/AVI, PDF/ZIP,
  TXT/BIN. The bounded local header check (32 bytes) runs at review and on the
  locked source; it only screens obvious signature mismatch, not full files,
  codecs or safety. Rewind to byte zero; retain the existing source/target and
  no-overwrite guards. Map media to explicit WPD image/audio/video format
  GUIDs and require the reported media format and same identity before and
  after readback (only JPEG-family Exif/JFIF aliases accepted). PDF and ZIP use
  generic data with no media format claim. No conversion/fallback; provider
  refused, transformed or unverified results are explicit failures. Four new
  regressions; Windows CI passed (50615135154). Batch copy-out follow-up:
  Select files and choose one local NTFS folder for 2–8 verified ordinary
  ASCII-named sources on the same device folder, 16 GiB each/32 GiB total.
  Review every exact source filename and final/temporary destination path
  on fitted pages; no approval until all pages have been drawn. Preflight all
  source IDs and destination identities/names (including partial-name
  conflicts), then check again for each exact stage. Hold one exclusive slot;
  serialize the same two-read byte verification and no-replace publication.
  Track aggregate copied/verified bytes and confirmed publication count.
  Cancellation during finalization can stop after that file; stop on first
  uncertain or failed item, retain earlier confirmed outputs and possible
  partial sibling, no atomic batch/rollback or device mutations. Five tests;
  CI passed ([50616374325](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50616374325)), publish skipped.
- Bounded WPD batch copy-in: native local picker Ctrl-click selects one to eight supported files from one actual local NTFS folder, max 16 GiB each/32 GiB total; only the 16 existing admitted extensions, safe ASCII names and primary streams. Refuse duplicate local file identities, differing parents, filename/stem collisions, stale source/header/stream or destination names. Paged Cancel-first review fits exact source path, device trail, destination name, format/size and total; every page must be drawn, and page change clears the current proof. Lock every source and parent chain before the write session and verify all destination names against one complete catalog; hold one exclusive scheduler slot and one separate reviewed write session. Repeat per-file source/folder/name checks before create and commit, then verify new ID/persistent identity, content/type/format/size and exact readback bytes/EOF. Require all previously verified objects to remain listed with exact stamps before later create and commit; reject reused object or persistent IDs. Track aggregate copied/verified bytes and confirmed uploads; cancellation during commit/readback stops after the current file. On first failure/uncertain object keep earlier verified uploads, skip later items and report count; no automatic retry, delete, update or rollback. Refresh after attempt. Six focused regressions for picker limit, source preflight/locks, prior object identity, paged review and cancellation during commit/readback; Windows CI passed ([50618290123](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50618290123)), publish skipped. No device-side atomic batch or eventual-consistency guarantee. Bounded flat-folder copy-out increment: eligible ordinary device folder rows have a separate Copy contents action (not Open or file selection). Capture the exact folder object ID, parent, persistent ID and ASCII name in the listing; verify them again and enumerate all immediate children. Admit one to eight ordinary ASCII-named verifiable files, 16 GiB each/32 GiB total, no empty, nested, partial, unsupported, colliding or oversized catalog. Select an existing ordinary local NTFS destination folder; this copies all contents into it, does not implicitly create a new folder or preserve a recursive tree. Freeze the complete child manifest independent of enumeration order. Recheck folder identity and manifest after review preparation, at execution, before each file, and before each verified file's no-replacement publication; reject added, removed or changed children. Review the displayed device trail (exact verified leaf), each original filename, final and partial paths and total with Cancel-first paging and fit gates. Existing exclusive transfer slot, primary-data byte/EOF second-read verification, aggregate progress, stop and partial-sibling retention remain. Earlier confirmed files remain if later work stops; no automatic rollback or remote modification. The provider has no atomic snapshot; checks detect reported changes rather than guaranteeing immutability. Three new regressions cover complete admission, reordered/changed manifest and separate folder action. Windows CI passed ([50619875458](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50619875458)), publish skipped. Bounded flat-folder contents copy-in: inside an ordinary verified device folder, separate Contents in action opens a titled local-only folder picker. Select an existing non-root local fixed NTFS folder and enumerate every immediate child, one to eight supported ASCII filenames (16 admitted extensions; 16 GiB each/32 GiB total), with no empty, nested, unknown, linked, unsupported, oversized, colliding or partial listing. Reuse the existing primary-stream, exact identity, header and combined filename/stem validation. Freeze exact local parent identity and sorted whole filename list; recheck after review preparation, after all reviewed files and directory chains are locked (before opening write access), before creating and committing each device object, and after each verified commit/readback. Source locks deny changes to reviewed files and parent renames; additions are detected by re-enumeration, not prevented. Paged Cancel-first review displays whole local folder, each exact local path, device trail/new name, format, size and total. Upload all into the existing current device folder, with no implicit folder creation; each item uses the guarded new-object path, complete destination catalog, prior confirmed object stamps, readback byte/EOF and format/identity proof. On refusal/cancel, retain previously confirmed uploads and stop later ones, including if new local folder contents appear during commit/readback; never silently upload a subset, overwrite, delete, rollback or retry. Three new regressions for complete folder admission, stale manifest/parent while holding source locks, and separate picker/request routing; extended existing picker and stale revision tests. Windows CI passed ([50623328140](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50623328140)), publish skipped. Root-preserving flat-folder upload: separate New folder in action from Files in and Contents in; use the native local-only folder picker and require the exact canonical ASCII leaf, complete one-to-eight-file manifest and existing 16-extension/16 GiB each/32 GiB total limits. Preview every exact source and new folder/file path in the reviewed ordinary device parent; refuse merging or replacing. Require complete sibling names and unique verified session/persistent IDs, reject name/stem collisions in either direction, stale and partial catalogs. Lock all reviewed local files and verify manifest before write access; recheck source and parent before the WPD properties-only folder creation. Verify returned nonreused ID/persistent identity, exact name, parent, type, format and complete empty child catalog. Before each file create/commit and after verified readback, recheck parent listing, created-folder identity and exact confirmed child manifest. Separate folder creation progress phase does not count as a file; stop during the synchronous creation waits for verification and stops before uploading. Keep the created folder and earlier verified files on failure or cancellation; report uncertainty, never delete, merge, update, rollback or automatically retry. Conservative provider compatibility; no atomic provider snapshot or transaction. Four new regression tests and extended picker/revision/manifest tests; Windows CI passed ([50637126071](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50637126071)), publish skipped. Bounded tree-preserving copy-out: separate Copy folder action beside Copy contents on eligible ordinary device folders. Read-only full tree walk retains exact session/persistent identities and original ASCII leaves; reject duplicate IDs, partial/empty/unsupported folders, name/partial-path conflicts, more than eight directories or eight files, depth beyond three subfolder levels, >16 GiB/file or 32 GiB total. Parents precede children; each file review shows exact relative path, new final/partial local paths and total. No directory is created before paged Cancel-first review. Require new root absent on ordinary local fixed NTFS, lock and verify the existing parent, create new directories without replacement, verify exact canonical identities and keep directory-chain locks. Recheck the entire device tree before every directory and file, before verified no-replace file publication, and after each completed copy; require the local listing to contain only the newly created directories, independently confirmed final files and current exclusive partial when applicable. No atomic namespace guarantee; refuse known conflicts, unknown/changed paths and added/removed entries. Folder creation is a separate cancellable-between-calls phase, does not count as a file. Preserve completed directories/files and any uncertain partial on stop; no merge, overwrite, rollback, deletion or automatic retry. Six new regressions and extended row-action routing test; Windows CI passed ([50638902408](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50638902408)), publish skipped. Bounded tree-preserving upload: the New folder in flow still supports the reviewed flat-folder path; when a nested tree is selected, enumerate every ordinary local fixed NTFS directory and file, exact canonical ASCII directory/filename, unique folder/file identities and complete sorted child manifests. Refuse links, empty folders, unsupported signatures/extensions, sibling name/stem conflicts, repeated identities, more than eight folders or eight supported files, more than three subfolder levels, 16 GiB/file or 32 GiB total. Review each exact local file and relative device tree path under the new root, Cancel-first with every page fitted; every nonempty directory is represented by a reviewed file path. Lock every directory and source file before opening write access; verify the complete source namespace repeatedly. Create each new WPD properties-only folder parent-first with exact returned identity, parent, name, content/format and empty child catalog; stop between directory creation calls and count no directory as a file. Guard the whole created device tree using complete expected child-folder and independently verified file identities before each create/commit and after each readback; reject session/persistent identity reuse across parents or unexpected children, retain exact primary-byte/EOF verification. No merging or replacement. On failure, disconnect or cancellation report confirmed directory/file counts and stop before later work; retain created/uncertain objects and never delete or automatically retry. Provider and local namespace checks are not an atomic transaction. Five new regressions for source tree review, locks, depth/stems/duplicates, target manifest and cross-parent identity reuse; Windows CI passed ([50640537643](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50640537643)), publish skipped. At this checkpoint empty folders, broader limits/formats/provider/metadata support remained open; see subsequent empty-folder tree follow-up.
  Physical-phone MTP/PTP acceptance belongs to the owner after v0.8.36.
- [ ] Network discovery/SMB: first increment replaces drive mapping with a
  WinRust dialog for explicit SMB shares using current Windows credentials;
  alternate credentials use the opt-in system wizard. Explicit Discover uses
  Windows network providers (connected, remembered and available disk shares),
  with bounded enumeration on a background thread. Mapped network roots also have an explicit Disconnect dialog, verifying the
  current mapping, refusing active jobs and using no forced disconnect. Forget
  saved mapping is opt-in. The combined stabilization batch adds exact Cancel-first mapping review, free-letter provider check, shared exclusive admission and post-operation readback. Real authenticated SMB and unavailable/busy provider
  tests remain outstanding; discovery may be incomplete.
- [ ] Safe removal: first increment uses Configuration Manager with an exact
  removable-disk match, refuses the Windows disk, multi-letter devices and
  active transfers, displays PnP rejection; never force removal or disable
  devices. Follow-up: capture removable volume GUID and disk number at drive-list
  enumeration, refuse a stale/unidentified selection, repeat system disk and
  visible drive-letter topology checks, reject unknown local disks and other
  visible volumes on the same disk. Exclusive shared admission slot prevents
  transfers/recovery/another eject while Windows processes removal; release on
  all worker exits and spawn failure. Three regressions plus strengthened scheduler/route
  tests; Windows CI passed (50582123948). Fixed USB single-volume increment uses
  the physical disk's verified USB bus descriptor, excludes the Windows disk,
  and includes the class in the reviewed stamp. Double-check volume GUID
  enumeration and bounded disk extents, including volumes without a drive letter;
  refuse unknown/incomplete enumeration, sibling volumes and spanned selected
  volumes. Five new tests; Windows CI passed (50584212019). Multi-volume review
  now covers both removal classes: up to eight non-overlapping single-extent
  volumes and four mount paths per volume (each at most 42 ASCII characters).
  Include GUID-only volumes and short mounted-folder paths. Freeze exact
  geometry, paths and PnP identity, require both the Windows and selected
  volume to be mapped, verify all visible drive letters and mount mappings.
  Additional volumes/aliases open a themed paged review, with full GUID, size
  and each path; confirm only after every page is rendered at supported size,
  then repeat the complete plan with the scheduler slot still held. Cancel,
  Escape, close and nonprimary clicks do not approve. Five new tests and
  updated prior regressions; initial CI 50585742418 built but failed test compilation.
  Constructor/test and page-layout invalidation follow-up; retry Windows CI
  passed (50607035133).
  Unmounted partitions not exposed
  as volumes, long/Unicode paths, multi-extent and complex layouts and USB
  bridges that do not report USB remain unsupported or conservatively refused;
  no elevation or forced removal. The checks are not atomic with PnP or
  external processes; PnP veto stays authoritative.
  Owner runs physical USB and veto/in-use tests after release.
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
  explicit CLI /e behavior is unchanged. VideoView now uses the shared picker
  for Browse Videos/Ctrl+O (filtered Ctrl-click multiselect), Ctrl+Shift+O
  (folder) and Add subtitles (single supported subtitle file). Invalid or
  missing paths are refused before changing the queue; one video still opens
  its neighbours, multiple files keep selection order, a folder opens its
  videos. The subtitle picker is tied to its current video and cancels when
  media opens/closes. The picker owns pointer and keyboard input; opening it
  from fullscreen or mini returns to normal. System fallback for folder mode
  picks a video and opens its parent. Three regression tests; Windows CI passed (50567938229), publish skipped;
  real desktop acceptance pending. Other applications and third-party dialogs
  still need coverage. Settings Personalization now uses shared single-select
  Choose wallpaper, starting near last user picture/current picture/Pictures
  folder. Escape and the window close first cancel the picker; the content
  beneath cannot receive picker input. Native and explicit System dialog
  selection share existing-file/type validation and the existing documented
  wallpaper API, retaining the user's style. Cancellation and failure are
  distinct; only a successful apply updates remembered wallpaper/bar. Demo
  uses a deterministic no-filesystem listing; four new regression tests and
  updated existing wallpaper tests. First CI failed the architecture boundary;
  follow-up keeps validation in the backend, wraps the wallpaper grid, adds
  keyboard focus and rendered compact/default-window cancellation coverage.
  Follow-up failed to compile the demo state list. Fix the list to a slice,
  match the graphics API's signed dimensions, and test keyboard reopening.
  Retry Windows CI passed (50577753796); publish skipped. Real-desktop acceptance pending.
  Native picker now explicitly reviews and creates a new ordinary local fixed-drive folder in Save and opt-in destination modes. Open With Browse uses the shared native single-selection executable picker with separate Open once confirmation. It does not browse virtual namespaces. Real visual/keyboard checks remain.

### Cross-cutting P0 usability gate

- [ ] Review WinRust dialogs for clear purpose, understandable labels, primary
  actions, read-only/unavailable status, administrator requirements and
  accessible keyboard navigation rather than raw registry terminology.
  Preserve shared WinRust theme, spacing, buttons, DPI scaling, native UAC and
  supported system fallback boundaries. No imitation of Windows dialog artwork.
  Initial increment: Properties uses a Permissions tab, readable file/folder
  ACE right summaries (not effective-access calculation), Direct/Inherited
  origin, clear Add permission review and advanced raw SDDL for diagnostics.
  System Properties (sysdm.cpl replacement) uses shorter navigation labels with
  explanatory section headings, explicit policy-blocked/unknown states,
  read-only remote status, contextual administrator requirements, current-user
  versus all-users environment variable scope, labelled name/value inputs and
  plain-language literal/expand reference selection. No privilege or backend
  behavior changes in this UI increment.
  Subsequent Permissions UI adds account-name/current-account selection and
  exact identity review, retaining manual SID entry for advanced use.
  System Configuration first increment: WinRust Settings has a distinct native
  Overview and Services window. WinRust's Run and shared program launcher route
  bare msconfig/msconfig.exe and canonical Windows System32/SysWOW64 executable
  paths with no arguments; unknown arguments and arbitrary same-named files are
  not redirected. Show current-session boot mode, clearly not next-boot BCD.
  Services is a read-only background SCM enumeration using enumeration rights
  only, capped at 4096 visible Win32 services/32 pages, with validated returned
  strings, case-insensitive search, status and registry startup type (unavailable
  distinguished), paging and explicit refresh. Startup opens WinRust Task
  Manager's Startup page; unsupported boot/service configuration editing uses
  the explicit Windows msconfig button, preserving native UAC. No boot, service
  or registry mutation in this window. Four focused tests; Windows CI passed (50573592675), publish skipped;
  real-desktop acceptance pending. Services usability follow-up adds status
  filters on the same read-only snapshot, intersection with name search, page
  reset, counts and partial-scan feedback, full row hints and Ctrl+F/first Escape
  clearing. Three tests cover filtering/paging, shortcuts and min-width geometry;
  Windows CI passed (50578986156), publish skipped; desktop acceptance pending. Next: small/default/mixed-DPI screenshots,
  keyboard/focus, denied scan and launch failure tests, other native control-panel replacements
  and safe parity. Follow-up adds exact native SCM detail and bounded Manual ↔ Automatic startup editing with explicit UAC relaunch and Cancel-first confirmation; advanced startup types, boot and service operations remain explicit hand-off. Do not mark this bounded increment as a full replacement.

## P1 — settings and desktop shell (after v0.8.36)
- Deferred by owner for 0.8.37 — third-party Windows notifications.
- [x] Emoji picker (colour emoji). Opens next to the caret of an active text field from a shortcut you choose (Ctrl+Alt+period at first; Change shortcut inside the picker) and, if on, when you click a text field. It never takes the focus, closes on a press outside or Esc, has no window buttons, and one click types the emoji into that field with Unicode input events. A password or read-only field, or a window that is no longer in front, gets nothing: the emoji is copied instead. GIF files are still copied for pasting. Fields are found by the caret (classic controls) or UI Automation (browsers and modern apps); apps that expose neither are not detected. Needs desktop checks in Chrome, Firefox, Edge, Office, Terminal, elevated apps (UIPI blocks typing there) and games.
- [x] Snap Assist and tiling settings, custom shortcuts. Implemented in the development branch. Windows CI and post-release desktop acceptance are tracked separately.
  - Bar settings → Windows → Arranging. Edge snapping defaults on. Snap Assist defaults off. Enable it to pick a second eligible window from the same monitor after a left/right drag. Escape or dismissal leaves the second window alone. Windows' own snapping settings remain independent.
  - Auto uses Windows tiling per monitor. Columns, Rows and Grid use the monitor work area and visible frame offsets. Fixed-size, hidden, hung, cloaked and minimized windows are excluded. Applications can enforce minimum sizes.
  - Tiling shortcut uses Ctrl + left Alt + a letter. Select the row and press A–Z (except T for Terminal), Delete to disable or Escape to cancel. W is the default. Avoid chords already in use by other applications.
  - After release, verify drag and dismissal, selecting a companion, changing or closing the source while the menu is open, mixed-DPI monitors, maximized windows, shortcut persistence, AltGr and reset.
- [x] Input switches for supported Precision Touchpads (Windows 11 24H2+), keyboard cues, animations and pointer visibility. Privacy shows signed-in and local accounts without changing permissions or credentials.
- [x] Expanded supported URL schemes and retained extension search, handler verification and Windows association protections.
- UAC is intentionally out of scope for UI replacement by user decision:
  keep the Windows-owned consent/credential prompt and secure-desktop policy.
  Registry Editor's explicit Run as administrator invokes native Windows
  runas directly; no additional WinRust preflight. Cancellation or launch
  failure leaves the original non-elevated window open. Retain the normal
  privilege boundary and test administrator/standard-user cases as a release
  regression check, not a migration feature.
- [x] Search local fixed/removable non-NTFS volumes under the caller identity, skip reparse points, bound traversal and discard results when media changes. The CLI allows longer scans than interactive clients.

## Post-0.8.37 P1 corrections

- [x] Route interactive DxDiag through the WinRust Settings component in Start, Run, launcher results, Rust Explorer and Task Manager. A bar-only install gets a one-shot Run window without registering Alt+Space. Explicit diagnostic export arguments remain with Windows. No machine-wide redirect for unrelated launchers.
- [x] Bar settings → Integration → WinRust file dialogs. Opt in to a companion picker for recognized standard Windows dialogs across applications. The original application validates and confirms the selected path. When the original Open dialog takes several files, the companion does too (up to 64, filled as quoted paths); otherwise, or when that cannot be read, it stays single-file. Turning it off stops new assistance. The existing broker supports applications that integrate directly.
- [x] Dialogs with unknown or localized titles are recognized from their folder view and file name box. Save keeps the proposed name, the selected file type filters the list, and the picker opens over the original dialog. The picker has Back, size and modified columns and sortable headings.
- [ ] Still not covered: elevated applications, custom non-Windows dialogs, network and virtual locations. The original dialog keeps the final confirmation.
- [ ] Desktop checks after release. Try Win+R with and without Search installed, run dxdiag from Start, request an export with /t, and compare with a same-named executable outside Windows. Confirm that DxDiag needs Settings. Try Firefox file upload, Save Image As, Chrome, Edge and a classic Win32 Open dialog. In Rust Explorer (List and Icons) and in a multiselect picker, drag a box over files, past the top and bottom edges, with Ctrl and Shift, and cancel with Escape; dragging a file by its name must still move it. Select several files in a multiple upload and confirm that all arrive; check that a single-file upload still allows only one. Test cancellation, switching tabs, closing the original window and turning assistance off. Custom dialogs, elevated targets, virtual locations and unsupported languages may keep the native workflow. No universal replacement claim.

## P2 — administration (v0.8.38)

Settings → About → Administration, or `rust-settings.exe --administration [tab 0–6]`. Lists are local queries on a worker with filter, paging, copy and F5. Click a row for its properties. A change needs an action button and then a second confirm button; the object is read again afterwards. Selected names reach PowerShell only through an environment variable and must match exactly one object. When not elevated, Services, Tasks and Firewall offer a relaunch through Windows UAC.

- [x] Services: properties and dependencies; start, stop, restart. No forced stop of a service others depend on. Stop/restart refused for a fixed list of critical services.
- [x] Task Scheduler: properties, actions, triggers, last and next run; run now, enable, disable.
- [x] Resource and Performance monitor: native two second sampling with pause; CPU, memory, per process I/O, physical network, counts and a two minute CPU/memory graph.
- [x] Computer Management: hub for Event Viewer, Device Manager, Disk Management, users and groups (installed WinRust tools open in place of the snap-ins) and drive summary.
- [x] Firewall: profiles and rule details; enable or disable one local rule.
- [x] Credential Manager: target, type and user of the current user's credentials; reviewed delete. Secrets are wiped from the returned buffer and never shown.
- [x] Services offers the bounded System Configuration startup change with elevation, explicit review, stale configuration checks and readback. Advanced settings remain in Windows.
- [x] Performance exports up to 1,800 recent aggregate samples from both live tabs to a new local CSV via the WinRust picker. No process names or persistent background recording. Unavailable network rates are blank.
- [x] Firewall profile switches for Domain, Private and Public. Review one local change as administrator, reject mismatched or stale state and verify local and effective settings. CI uses a simulated provider.
- [x] Create and edit disabled local TCP/UDP rules with up to 16 non-overlapping ports or ranges and one or more profiles. Select one executable with the WinRust picker or apply to any program. Limit traffic to an installed service by short name. Each side accepts Any, LocalSubnet or up to eight IPv4/IPv6 addresses or networks. Other Windows address keywords and address ranges stay in the Windows console. Review before saving, verify the local result and enable separately. The CI provider is simulated.
- [x] Create and edit disabled WinRust daily tasks for the signed-in account. One local .exe, local HH:mm, limited interactive token, no arguments. Check owner, action, trigger and previous values before editing. Use Windows for other schedules.
- [x] Create or edit current-user generic credentials. A replacement password is required for an edit. Target collisions and changed revisions are rejected. The secret stays out of command lines, display strings, logs and list copies. Domain and certificate changes stay in Windows.
- [x] Resources uses a real-time system trace in elevated sessions for disk read/write and TCP/UDP send/receive rates per process. Disk attribution uses issuing thread IDs stable across two samples. Missing threads, lost events and delayed delivery can affect estimates. Pausing or leaving Resources stops tracing.

Desktop acceptance is tracked separately from the CI completion criteria.

- [ ] Desktop checks: standard user and administrator, refused UAC, localized Windows, denied access, mixed DPI, keyboard, install and uninstall with Settings.

## P3 — ecosystem (after v0.8.36)

Status 22 Dec 2026: only the Font viewer below has started. The plugin API, theme engine, media backend, archive work and image editor are not begun and must not be described as partly done.
- [ ] Script/plugin API with capability isolation; shared theme engine.
- [ ] Optional media backend, expanded archive handling.
- [~] Font viewer: `rust-settings --fonts` (Settings → System, row "Font viewer") lists every installed family from GDI, filters by typing, pages, and sets a sample in the chosen family at several sizes, regular or bold, with Copy name. The gfx text path gained `Font::family` for it. Read-only: no font is installed or removed. Compiles and has unit tests (sorting, paging, family interning) that run in CI; not yet checked on a desktop (fonts without a Latin glyph set, very long family names, mixed DPI). Font *settings* (install, remove, default UI font) and the lightweight image editor are not started.

## Gates for v0.8.36 release (owner decision, 20 Dec 2026)
The consolidated final main workflow gates publishing on the automated build and tests. Do not claim unchecked advanced parity or manual acceptance.
- [ ] Finish planned P0 implementation groups and cross-cutting usability code; P1–P3 remain follow-up work.
- [ ] Windows CI builds and tests all crates, including automated default/fallback regressions; no publishing during development.
- [x] Review remaining limitations and keep all unverified manual items open (see consolidated release batch above).
- [ ] Confirm the main v0.8.36 workflow has successfully completed the build and signed publication; verify release tag and asset.

## Manual P0 regression matrix (not yet signed off)

The owner explicitly deferred manual Windows validation until after v0.8.36
publication. The tests below are not pre-release gates and are not considered passed.
- [ ] Manual clean Windows 10/11 VM install/upgrade/uninstall/rollback and reboot.
- [ ] Physical device/network/accessibility and desktop v0.8.34/v0.8.35 regression checks.
- [ ] Run the manual scenario matrix and record actual results.

Run on a disposable Windows 11 environment, with scratch files and throwaway
test shares. Do not use real personal data for conflict, move or delete tests.

| Scenario | Acceptance criteria |
| --- | --- |
| Opening, taskbar restore/minimize | Record at the highest practical frame rate; inspect initial, moving and final frames. No black rectangle, transparent border around the animation, duplicate window, stale snapshot, missing animation or size jump. Test every transition type, including disabled, both renderers and app launch from icon/desktop. |
| Shell popup empty shadow/outline | Open/close Start, Quick Settings, notification/calendar and other shell flyouts repeatedly, keyboard and mouse, in every transition mode and mixed DPI. Verify no empty border/shadow appears before first content or after disappearance; animations stay visible and smooth, Power dropdown does not dismiss Start. Owner reported app-window artifact fixed, shell popup artifact still present before this increment; shared-host fix awaits real desktop acceptance. Verify normal resting shadow, valid first frame, click-away and immediate/animated close as well. |
| Active app taskbar hover | With a foreground window, move pointer onto/off its taskbar icon repeatedly, press/release and move between active/inactive apps. Active backing must retain its original shape and opacity (no second inset rounded shape), inactive hover uses the same geometry only, icons still lift/scale and indicators remain accurate. Check Classic/Floating/Dock, bottom/left/right, jump-list, attention flash and drag/reorder, light/dark and mixed DPI. Automated motion/pixel coverage is not real desktop acceptance. |
| Native drag-resize and tiling | Test normal, maximized, left/right tile, repeated resize, mixed DPI and rapid restore. Content and shadow must agree each frame; no flashing old geometry. |
| Transfer progress | Copy a large test file, pause/resume, hide the popup, click the explorer status progress to reopen. Repeat for cut, recycle and permanent delete (scratch only). The same operation stays visible; no duplicate popup or fake throughput. |
| Replacement conflict | Copy and same-volume Cut a single file and mixed batch (conflicting and new names); choose Replace (keep backups), compare new destinations and preserved previous destinations byte-for-byte, verify source identity for Cut and item-only progress. Also test cancel during preparation, Keep both, Skip, duplicate names, same-file source, locked source, late destination, recreated source and replaced source directory. Verify reverse-order recovery without overwriting new arrivals and inspect the recovery plan. Cross-volume Cut offers a retained-original replacement option for the bounded one-directory file selection; unsupported folder merges continue with explicit system review. |
| Nested folder merge | Copy one existing folder with duplicate leaf names in different subfolders, new and empty folders, unrelated destination files and mixed per-file choices. Verify default Keep existing, Replace all, Keep all, paging, path search, filtered bulk actions that preserve hidden selections, Cancel, and separate backup slots with a recovery map. Reject late source changes, file/directory collisions and late destination directories. Force a failed finalization and verify original files and unrelated arrivals survive; retain nonempty new directories. |
| Same-volume nested folder Cut/Move | Repeat nested merge with Cut, verify original file identities and streams survive rename, previous destinations are backed up, and unique/new/empty folders move. A full move removes only verified empty source directories; a skipped conflict remains in source and the cut clipboard is retained. Test all-empty matching trees, cancellation, late source/destination arrivals, busy directory, replaced source directory, reverse rollback and recovery map. Verify partial/uncertain status rather than false success when cleanup is blocked. |
| Cross-volume file Cut/Move replacement | Use two actual fixed volumes and scratch files from one directory, with conflicting and nonconflicting names. Verify dialog explains source disk space is not freed; choose Move (keep both backups), compare primary stream bytes and retained source object identities, inspect both recovery maps and previous destination files. Test an equal-length corrupted staging file, cancelled verification, out-of-space, locked files, late source name or recovery slot, changed destination, source and destination rollback and clipboard retention on partial results. Verify normal Windows review remains available and multiple source directories do not offer the bounded file replacement. |
| Cross-volume nested folder Cut/Move merge | Use two actual fixed volumes; one matching folder with repeated leaf names across subfolders, mixed Replace/Skip choices, new and empty directories. Verify both recovery maps and original file identities, byte comparison, prior destinations and empty-directory cleanup. Full completion removes the old empty tree but source volume retains original files in recovery; a skip leaves its original source and retains clipboard. Test all-empty trees, cancelled verification, late destination, recreated nested source, late source directory contents, rollback and cleanup veto. Unsupported roots, type collisions, reparse points and over-limit trees use explicit Windows review. |
| Recovery Manager | From More in the parent or recovery folder, inspect previous/incoming and retained-original slots, search hints, copy plan/hint text, recover a file to an explicit unused path. Verify original and recovered bytes, creation/modified times and supported basic flags on NTFS, hidden output visibility, verified named-stream contents (including empty/Zone.Identifier), unsupported/unknown stream refusal, encrypted-source copy refusal, and explicit non-verified reporting on unsupported/rounding filesystems, refusal of an existing output, changed/replaced source and slot folder, links, missing/partial plan, virtual folders and a failed copy. Confirm/cancel exact reviewed paths; replace the reviewed destination folder or comparison file between review and action (including equal primary data) and verify rejection; restore one original on same volume and verify identity and named streams. Cleanup requires a distinct equal comparison copy outside recovery; test equal-length mismatch, locked source, missing copy, named streams on either file, and retained sibling/plan. No recursive or automated purge, metadata not compared. Batch: review 2–16 filtered entries, test changed folder/source, collision at preflight and during copy, mapping with verified count and Stop, all originals retained; try starting a transfer during recovery and vice versa. |
| Large folder merge | Use scratch trees around 1,024, 10,000 and 42,807 files including many subfolders, large files, duplicate leaf names, matching folders, and mixed conflicts. Record scan/staging/verification/finalization times and peak memory, search for paths, test filtered Keep/Replace and page navigation, and verify byte/item counts and recovery maps. Test changed siblings and ancestors, late arrivals, cancellation during staging, rollback and cap/path-budget refusal. No publishing until physical-volume and real desktop checks pass. |
| Folder context menu Paste | Copy an ordinary file/folder, right-click a different single folder and choose Paste into folder; repeat after Cut. Verify the destination (not its parent), progress-bar reopen, conflict choices and correct clipboard clearing. Test empty/text-only clipboard, multi-select, ordinary file, archive, Recycle Bin, and disappearing target; check both taskbar-owned and fallback menu. |
| Serial copy queue | While a large local copy runs, queue small test files via paste and drag. Confirm FIFO, one active job, status count, paged source/destination list, cancel a middle waiting entry, try a stale Skip next click while the queue advances, Back/Esc, and Clear waiting. Modify a waiting source or replace its destination directory: it must be skipped. Confirm only eligible 1–16-file clipboard Cut and 1–16-file Recycle review join the queue; permanent Delete and unsupported moves/deletes are refused while busy. |
| Guarded deferred Cut | During a large copy, cut one small disposable file and paste to another directory on the same NTFS disk; confirm Move label, FIFO, cancellation, identical file ID/contents and correct cut clipboard clearing. Repeat with new clipboard, busy clipboard, changed/replaced source, replaced source/target parent, target collision, origin window closed, folder/mixed-source or cross-volume selection, reparse point and non-NTFS destination; verify nothing is overwritten or moved on refusal. |
| Guarded deferred multi-file Cut | Queue 2–16 disposable regular files from the same local NTFS folder to another. Verify all stamps/target names before moves, valid file IDs and contents, per-item progress and generation-aware clipboard clearing. Repeat with second source changed/locked, duplicate names, stale clipboard, preflight and late target collisions, both parents replaced, cancelled ticket, closed window, folder/mixed parents/cross-volume/17+ selections. On late collision verify previous files are moved intact, failed and later files remain, destination is never overwritten, verified count is accurate and clipboard retained; reselect remaining files before retry. |
| Guarded deferred Recycle | With a large copy running, queue one disposable ordinary NTFS file for Recycle. Verify it remains untouched until a fresh review, then verify a real recoverable Recycle Bin entry and source absence. Repeat with Cancel, Esc, Skip, Clear, source changed/replaced, parent replaced, owner closed, unsupported folder/mixed-parent selection/reparse point, disabled/full Recycle Bin and non-NTFS/removable target; refuse stale items and cancel any native permanent-deletion warning. Confirm no application-level permanent-delete fallback and test progress-bar reopen of the review. |
| Guarded deferred multi-file Recycle | Queue 2–16 disposable ordinary regular files from one folder while copying. Review exact list (page through all names/sizes; Copy paths only on explicit click), verify progress-bar reopen, Cancel/Esc/close and no operation before fresh consent. Test changed/locked later source, replaced parent, duplicate/mixed-parent/folder/17+ selection, cancellation between items and native refusal, disabled/full Recycle Bin (cancel any permanent warning), owner closed, post-operation absence/verified count and recoverability. A failed or uncertain item must prevent later submissions; no unattended permanent-delete fallback. Use disposable files only and inspect both locations on failure. |
| Properties / System Properties usability | At 100%, 125%, 150% and 200% DPI, confirm labels, card/row values, permission review SID/mask, add/remove and Cancel are readable and reachable; copy retains the diagnostic rights mask and SID. Verify System Properties tabs, policy unknown vs blocked, read-only remote status, user/system environment scope, name/value fields, literal/expand settings, admin prompts and keyboard navigation. On disposable user/system environment variables verify review cancel, explicit Apply/Delete, keyboard Enter only focuses review, right click never confirms, absent/new and changed value/type refusal, malformed/unreadable values, scope label after UAC with a different account, and long-value previews; registry operations are not atomic CAS. Confirm no setting changes merely by viewing the pages. Verify msconfig and msconfig.exe via WinRust Run and Start (no redirect of arbitrary same-named executable or unknown arguments); direct --system-configuration; normal/Safe Mode label refers to the running session, not next boot. Services search, paging, refresh, access-denied/partial scan, no writes; Startup opens WinRust Task Manager Startup tab. Explicit Windows msconfig fallback shows native consent if needed, and cancellation leaves WinRust open. Verify keyboard/focus/layout in both themes and mixed DPI. |
| Properties | During a large nested folder scan, verify counts, logical and allocation totals update before completion; stop, recalculate, rename/refresh and close without stale results. Compare final totals with a scratch tree, verify empty folders are zero and unreadable/reparse paths report partial. A regular file's logical size must appear immediately. Rename a scratch file, change only selected attributes, edit Created, Modified and Accessed individually in UTC, verify the other explicitly unedited timestamps and file content remain unchanged (allow normal filesystem access-time updates). Refuse reparse-point or stale identity edits; verify invalid dates and access-denied feedback. On a disposable ordinary NTFS file, edit one explicit Allow ACE data right, verify the exact SID, other ACE bytes, owner/group and content stay unchanged; deny stale and unsupported writes. Add an explicit standard Allow for a disposable account SID; verify complete SID review, rights, insertion before inherited ACEs, no duplicate entry and exact preservation of other bytes. Cancel addition and removal; remove the reviewed entry and compare its former DACL. Resolve a localized local user/group and a qualified domain user; confirm exact identity/type/SID and current-process account, including an alternate account after elevation. Try ambiguous or nonexistent names, denied/unavailable domain, cancelled slow lookup and late result; the permissions of the target must remain unchanged until explicit rights review/save. Refuse invalid SID, duplicate explicit Allow, zero mask, noncanonical/unsupported ACL insertion, protected built-in or last Allow removal and changed review. Verify denied WRITE_DAC and cancel on the real desktop. Disable inheritance on a disposable ordinary file with standard inherited Allow entries, retain all masks/SIDs/order as direct rules and confirm the protection flag, owner/group, parent and sibling descriptors and bytes. Try cancel, stale review, multi-hard-link file, null/empty/advanced/noncanonical DACL and denied permission; refuse unsafe reorder or unsupported operation. On a disposable ordinary NTFS folder with ordinary inherited OI/CI rules, review Keep & disable; verify only the inheritance marker is cleared and protection is set, all propagation flags/masks/SIDs/order remain, existing child/parent/sibling descriptors and contents are untouched, and newly created child files and folders receive equivalent inherited ACLs. Try busy directory, cancelled/stale review, denied WRITE_DAC, creator/SELF/generic, reparse/root cases and a noncanonical conversion. Re-enable inheritance on a supported protected folder after reviewing all pages, including effective folder and descendant-only scope labels. Compare the exact inherited suffix to a normal folder created under the same parent, ensure the direct ACL is unchanged and protection removed, test CI/OI/NP/IO, busy and changed-parent refusal, confirm existing child ACLs and contents remain unchanged and new children inherit appropriate rules. Re-enable inheritance on a file after reviewing every page of eligible parent rules. Verify the direct rules remain (including any previously converted copies), inherited masks/SIDs/order match the reviewed plan, protection is removed, parent and sibling descriptors and content are unchanged; test container-only, inherit-only, no-propagate, generic, creator SID, opaque, multi-hard-link, excessive-rule and stale parent cases. Cancel before confirmation, try denied WRITE_DAC and changed parent/file descriptors; ensure unsupported or uncertain results are clearly reported and no blind rollback occurs. Change the owner of a disposable local NTFS file to an eligible resolved user/group or current process SID; compare exact owner, primary group, DACL bytes and content, cancel before save, refuse same owner, unknown/ineligible SID, stale review, denied WRITE_OWNER, volume root and reparse point/ancestor. Repeat owner change for an ordinary folder with nested descendants and verify every child owner/group/DACL and sample content stay unchanged; confirm cancellation and explicit folder-only scope. Verify refusal or uncertainty is clear and no elevation, privilege enablement or ACL reset is attempted. On a disposable ordinary NTFS folder with inheritable rules and existing unprotected nested descendants, add/edit/remove a direct non-inheritable Allow for a test account using This folder only; compare exact folder ACL, owner/group/protection and all existing child/sibling/parent descriptors and content. Create a new child and verify the new folder-only rule did not flow to it. Verify inherited and unsupported inheritable rows remain read-only, cancel, stale descriptor, denied WRITE_DAC, root/reparse/advanced ACL and busy folder refusal, and no fallback propagation when exclusive access cannot be acquired. On a disposable folder choose each supported explicit Allow scope; verify exact flags and SID, duplicate same-scope refusal, no automatic broader scope if folder-only already exists, and separate confirmation. Add, edit mask/scope and remove supported scoped Allow entries, comparing parent/sibling/old child descriptors and contents and new child inherited rules. Verify last effective Allow, critical/creator/SELF, inherited, unsupported flags and administrative-right changes are refused, and the review distinguishes future inheritance from recursive propagation to existing descendants. On a disposable ordinary NTFS file and a distinct eligible local/domain test user, add selected denied rights while a group Allow exists; compare DACL order, SID, mask, owner/group/protection and file content. Confirm cancellation at account, rights and final review; verify real access using the test user's token, strengthen via the verified-user flow, reduce via the existing row and remove after confirmation. Verify denying current user, owner, primary group, unresolved or built-in/group account, generic/advanced or inherited Deny, duplicate matching entries, stale review, file hard links, reparse points, unsupported directory ACLs and permission-denied cases are refused; confirm removal may increase access and no automatic rollback is performed. On an ordinary NTFS scratch folder use Deny with a verified separate test user, inspect folder-specific rights and This folder only scope; compare existing file/subfolder ACL bytes, owner/group and content before and after add, strengthen, reduce and remove; verify future child files/folders inherit no new Deny, a busy folder refuses save, and access through the parent path can still change. Verify inherited and unsupported inheritable Denies cannot be edited. On a disposable NTFS folder add a scoped Deny for a separately verified ordinary test account, review exact SID and seven scope options, compare the explicit Deny prefix and all unrelated ACEs, and verify only the verified-user flow can change scope or add denied rights. Confirm a scope-only change, strengthen, reduce and remove, test ambiguous duplicate explicit Deny, group-only/current/owner/primary-group/advanced/unsupported rules and busy/stale targets. Compare old descendants and new inherited ACE flags after each operation; confirm path access may change while existing child ACL bytes stay intact. From an unchanged saved scoped Allow or Deny, Preview children on a disposable NTFS tree; compare candidate/matching/out-of-scope/conflict/protected status to exact child ACLs, verify blocked branches (junctions/reparse/hard links, access-denied and advanced ACLs) are not traversed, verify depth/entry cap clearly reports partial coverage, copy report and paginate, cancel and close with no late results, compare all parent/root/child descriptors and content before and after. For a complete eligible Allow preview, review Apply, verify exact SID/scope/mask and candidate count, exercise Back/Cancel, add a new file or change ACL after review, and hold a busy subfolder; confirm refusal before any write. Apply on the scratch tree, check exact inherited order and unrelated bytes, unchanged owner/group/protection/root/siblings/content, no rewrite of matching or out-of-scope rows, cancel after one verified write, compare partial report to actual descriptors, refresh and retry; verify final tree recheck and partial failure/uncertainty. Incomplete/blocked or ambiguous-order previews must not expose Apply. For a saved Deny with a separate non-admin local/domain user, require exact reverse/qualified name verification and S4U; review account/SID/scope/mask/count and confirm explicitly. Test administrator/operator membership, current user, owner/primary group on root or child, unresolved/group SID, unavailable S4U, direct Allow precedence and any operator access difference; no writes on refusal. Compare real controlled opens with target/operator tokens and exact ACL order, including inherit-only container rules, cancellation, busy/stale descriptors, partial results, unchanged unrelated content and rights, and no privilege escalation or recovery rollback. Positive alternate-account tests require a real Windows desktop, not the synthetic CI SID. In Effective access, check a disposable NTFS file/folder with standard group Allow and specific user Deny under the actual normal WinRust process token; compare read/write and permission-management results to Windows access checks and controlled real opens. Repeat with an elevated/restricted token, verify exact current SID, folder labels, null/empty DACL distinction, cancelled/stale/unsupported/denied descriptor reads, no permissions or file contents changed and no false claim about other users or real openability. For Another Windows user, resolve a real local user and qualified domain user, confirm SID and S4U-derived group context, compare standard ACL rights with actual appropriate user token/controlled opens while noting differences between S4U and actual logon context; confirm disabled/unavailable domain, group-only principal, unresolved identity, SELF/advanced DACL, S4U-denied and cancelled check produce unavailable/cancelled, not Deny or current-user substitution. Query SMB with Server available/unavailable and with denied management rights; on a disposable folder create a unique current-account read-only share, confirm read works and remote writes are denied, duplicate name is refused, another account cannot use it, then remove after all connections close. Confirm file contents and NTFS ACL unchanged; do not run network mutations in CI. With a disposable file and an existing client-accessible VSS snapshot, verify same-volume/path matching, missing and inaccessible items, no false empty result on WMI error; save a separate version, compare all primary bytes, verify original and colliding target unchanged, and verify no snapshot mutation. Test a vanished snapshot and a denied destination. Without real VSS, exercise parser and same-handle copy publication on disposable files. |
| VSS folder Save copy | On a real client-accessible VSS snapshot of a scratch folder, restore to a new sibling and compare nested primary bytes, exact names and empty directories; original and provider remain unchanged. Test dotted folder names, empty folder, size/entry/depth cap, named directory/file streams, reparse/unavailable items, existing and late destination conflicts, provider disappearance and staging interruption. Check that partial/uncertain results are not reported as completion. Windows CI tests disposable local NTFS directory publication and refusal; a real VSS provider still requires acceptance. |
| File History direct candidates and Save copy | Use a disposable Windows user and configured local drive with at least two saved versions of a scratch file. Verify exact names, sizes, newest-first dates, unsupported folder/remote cases, disconnected or reused drive letter, mismatched config pairs/user ID, denied or locked files, reparse points and different stems/extensions. Backup and configuration remain unchanged; verify VSS actions stay mapped and no incomplete discovery is described as absence of backups. Include removable drive testing. On a distinct NTFS target, save a selected old copy to a new sibling and compare primary bytes. Verify original and backup stay unchanged; reject same/existing output names, modified/replaced candidate, changed mapped directory or config, named streams, locked files and an unplugged/reused drive. Non-NTFS and over-limit candidates remain list-only. Confirm source/date/size and catalog warning in the review; no in-place restoration. |
| SMB | Discover accessible shares and handle empty/incomplete provider results; map with existing credentials. Disconnect the specific drive with a test file open and verify refusal; retry after closing it. Verify saved profile removal only when selected. |
| USB and MTP | Physical removable device with a busy-file veto and successful removal; Windows/system drive refusal. Phone: enumerate device folders, copy out and in, cancellation/disconnect recovery. For batch copy-out select 2–8 ordinary files across pages in one folder, review each exact path, cancel from review, introduce final/partial-name conflict before and during execution, test disconnect/verification failure and stop after current publication; verify aggregate counts, confirmed earlier files, retained partial sibling and no later copies. For flat-folder contents copy-out choose an ordinary folder row (separate from Open), select existing local folder, review all pages and test empty/nested/unknown/oversized catalog refusal, added/removed/changed child before and during execution, name collision, disconnect and exact partial/completed output; no implicit folder creation or skipped children. For flat-folder contents copy-in use Contents in, choose an existing local folder, verify exact complete source paths and no subfolder creation, refuse nested/empty/unsupported/new or removed child and replaced parent, verify all source locks before write session and count of earlier verified uploads when a new child appears before create/commit or during readback. For bounded tree-preserving copy-out use Copy folder, choose a local parent and review every relative final/partial path. Verify nested structure, limits and refusals for empty/partial/duplicate entries, existing or newly occupied root, directory identity checks, extra children, stop during directory creation and retained directories/verified files/partial names. For bounded tree-preserving upload use New folder in with nested directories, verify exact relative review paths and parent-first creation, all local locks and complete tree rechecks, refusal of empty/deep/oversized/linked/conflicting or stale trees, cross-parent identity reuse and extra device children; stop during a folder creation and during readback, verify confirmed counts and retained objects. For root-preserving flat upload use New folder in, review exact folder/file paths, test sibling and stem conflicts, uncertain creation/name/identity/format, stop during creation (no files), extra children before and during transfer, and verify the retained new folder and earlier confirmed files. Nested and empty folders are refused. For batch copy-in Ctrl-click 2–8 supported local files in one folder, verify every review page, local source-lock and combined name/stem refusal, exact per-file readback and prior object identity; cancel during commit/readback and verify confirmed prior objects and no later upload. For copy-in use ordinary local TXT/BIN, JPEG/PNG, MP3/WAV, MP4, PDF and ZIP in a disposable device folder with complete short ASCII sibling names; test same-name/stem conflict, signature mismatch, changed local file/parent, extra stream, cancel before commit, busy/denied provider, unsupported/changed media GUID, failed commit/readback, returned identity and byte comparison, refresh, then inspect source and any uncertain device object. Do not retry blindly. No forced removal, no false success. |
| Native picker | Notepad Ctrl+O, multi-selection and Ctrl+Shift+S; navigate folders, change text/all-files filter, cancel using Escape or Close, and choose explicit system fallback. Verify a late file arrival is not overwritten, an existing target requires confirmation and a changed target is refused. Verify non-ASCII names, denied folder, close-tab/window Save As and small/high-DPI window layout. In PhotoView open a picture and a folder with several images, cancel without changing the current image, test an empty folder and fallback. In VideoView verify Browse Videos/Ctrl+O, supported file filter, Ctrl-click several videos in order, Ctrl+Shift+O folder selection, subtitle filter, Escape/window Close cancellation, system fallback (folder via a video), media change during open subtitle picker, normal/mini/fullscreen transitions and no transport keys reaching playback while browsing. In Settings Personalization verify Choose wallpaper starts near the last picture, supported filter, cancel/Escape/window Close without changes, single selection, missing/invalid file refusal, actual wallpaper and style preservation, explicit System dialog success/cancel/failure and native theme/DPI. |
| Registry picker / export | Open a scratch .reg using the native picker; preview before any registry changes and cancel. Export a throwaway HKCU key to a new file, select an existing export and cancel, then approve replacement. Verify a late arrival or modified file is refused and the exported contents parse; use explicit system fallback. |
| Administrator / UAC | From non-elevated Registry Editor invoke Run as administrator and deny the native Windows prompt; the original non-elevated window and registry remain unchanged. Approve via Windows and check the new process token. Repeat with standard-user credentials, existing administrator and differing policy, without changing policy or capturing credentials. No extra preflight or simulated consent UI. |
| Install/upgrade/rollback | Clean VM and previous v0.8.34 installation, install/upgrade, reboot and uninstall; verify settings, registration, startup, and restoration of any shell integrations. |

Passing CI alone is not manual visual or physical-device acceptance. Keep every
unverified gate unchecked and the draft PR/production release separate.

### P1 follow-up — explicit COM and external dialog compatibility

- [x] Implement SDK `IFileSaveDialog` / `IFileOpenDialog` objects for an isolated client; shared owned filter group model, options, local folder/name, shell-item and array results, overwrite review, explicit fallback on unsupported configuration.
- [x] Package the normal-user harness and map both helper executables to the Settings update target (previous CI exposed the missing Firefox host mapping).
- [x] Verify combined Windows CI, including previous P1 tests (passed at 02cbf8c, run 50782687270).
- [ ] Verify the standalone harness manually: Save/Open/Folder, cancel, no destination file created, overwrite review, filter and default-extension, Unicode, multiselect, local fallback comparison.
- [x] Opt-in broker with versioned stdin/stdout, Tk and Windows Forms owner modality, selection veto, filter groups, initial paths, cancellation, local filesystem results, adapter rollback and IDLE integration.
- [ ] After release, verify the IDLE Open and Save As paths, owner repaint and reactivation, cancellation, veto, extension switching, Unicode filenames and normal IDLE launch without the adapter.
- Separate compatibility work includes legacy Win32 interception, unsupported custom COM controls/events, shell namespaces and applications without opt-in support. Stock browser menus are unaffected.

See [compatibility instructions](../integrations/file-dialog/README.md) for supported calls, tests and rollback.
