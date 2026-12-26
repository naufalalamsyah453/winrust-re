# Melanjutkan WinRust REfork

Catatan serah terima 22 Desember 2026. Periksa kondisi GitHub terbaru sebelum mengubah kode. Jika ada perbedaan dengan catatan ini, gunakan riwayat commit, hasil CI, dan arahan terbaru pemilik sebagai acuan.

## Prompt siap salin ke akun lain

```text
Lanjutkan pengembangan https://github.com/naufalalamsyah453/winrust-refork dalam bahasa Indonesia.

MULAI
- Branch kerja: fix/winrust-dialog-routing (PR #4, draft). Jika PR #4 sudah digabung, pakai main terbaru. Jangan mulai dari tag rilis.
- Baca README.md, docs/HANDOFF.md dan docs/full-replacement-roadmap.md dari branch itu. Jika berbeda, bagian teratas HANDOFF.md, riwayat commit dan CI yang berlaku.
- Periksa HEAD remote, status PR, dan CI sebelum mengubah apa pun.

SUDAH ADA DI PR #4
- Perbaikan rute DxDiag, bantuan file dialog standar, Administration (monitor real-time dan aksi yang ditinjau).
- Multiselect di picker pendamping bila dialog asal mengizinkan.
- Rubber band di Rust Explorer (List dan Icons) dan di picker multiselect.
- Administration → Services → Startup type memakai pemeriksaan System Configuration dan memerlukan administrator. Hanya Manual ↔ Automatic dan Disabled → Manual untuk layanan yang memenuhi syarat. Status berjalan tidak diubah.
- Administration → Performance → Save CSV menyimpan hingga 1.800 sampel agregat terbaru dari Resources dan Performance selama jendela terbuka. Gunakan nama file baru. Periksa CI pada HEAD terbaru.
- Administration → Firewall menampilkan profil Domain, Private dan Public. Perubahan memerlukan administrator dan konfirmasi. Jika status lokal dan efektif berbeda, gunakan konsol Windows. Tes CI menyimulasikan penyedia firewall.
- Firewall → New port rule / Edit port rule untuk aturan lokal nonaktif dengan hingga 16 port atau rentang TCP/UDP, pilihan beberapa profil dan satu program .exe melalui picker WinRust atau semua program. Alamat lokal dan remote mendukung hingga delapan IPv4/IPv6 atau subnet per sisi, LocalSubnet, atau Any. Isi layanan dengan nama pendek terpasang atau Any. Tinjau sebelum menyimpan. Aktivasi terpisah. Aturan kompleks tetap lewat konsol Windows.

- v0.8.47: multiselect memakai polling UI Automation (view file dialog belum ada saat diambil alih); dialog asli tidak ditampilkan lagi sebelum diisi dan ditutup. Kedip sebelum event show tidak bisa dihilangkan dari sisi bar. Tes desktop belum dijalankan.
- v0.8.46: tombol picker file WinRust memakai ikon seperti File Manager (tooltip memuat nama), dan panel What's new di Bar settings → Updates diperbarui ke perubahan terbaru. Tes desktop belum dijalankan.
- v0.8.38 melengkapi P2 dengan editor tugas harian WinRust nonaktif, editor kredensial generik pengguna saat ini, serta laju disk dan jaringan per proses di Resources dengan hak administrator. Lihat README untuk batas fitur. Cek rilis dan CI main sebelum menyebutnya terbit.
- v0.8.46: tombol picker WinRust memakai ikon seperti File Manager (Back, Home, Up, Go, Grid/List, New folder, panah halaman) dengan tooltip. Perubahan ada di `ui/src/widgets/picker.rs`; tes desktop belum dijalankan.

Tes dialog CI memakai proses terpisah untuk Open, Save dan pemilihan tunggal/jamak. Batas per skenario 60 detik. Perbaikan tes multiselect lolos pada 18b0521. Periksa hasil CI HEAD sebelum menghitung progres.

KERJAKAN BERIKUTNYA (urut)
1. Setelah v0.8.38 terbit, mulai P3 dari main. Periksa CI dan tag sebelum memilih versi berikutnya.
2. Sisa P1: aplikasi elevated, dialog non-Windows, lokasi jaringan dan virtual.
3. Rincian P3: plugin API dan theme engine; media dan arsip; font viewer dan editor gambar ringan.
Untuk aksi yang mengubah sistem: tampilkan target dan dampak, minta konfirmasi, baca ulang hasilnya, jangan simpan atau catat rahasia, dan pertahankan jalan ke konsol Windows.

ATURAN
- Tes langsung di Windows diabaikan. Syarat selesai: build dan unit test CI Windows lolos. Tulis unit test untuk fitur baru. Jangan mencentang tes desktop yang tidak dijalankan.
- Selesaikan satu paket perubahan lengkap, perbarui dokumen, lalu commit dan push sekali ke branch kerja. Hemat GitHub Actions. Validasi lokal dahulu, beri jeda panjang saat memantau CI, jangan rerun berulang. Periksa log kegagalan sebelum memperbaiki. Commit khusus dokumen boleh [skip ci].
- Commit atas nama pemilik repo, tanpa asisten AI sebagai author, contributor atau co-author di commit dan PR.
- Jangan merge ke main, mengubah versi, menerbitkan rilis, atau force push tanpa instruksi baru.
- Setiap informasi yang kamu sampaikan harus punya link sumber yang valid dan bisa dibuka. Jika tidak ada link valid, lewati informasinya.
- Laporkan bukti CI, keterbatasan, dan pekerjaan tersisa. Tunda notifikasi pihak ketiga.

CEK KOMPILASI DI LINUX (opsional, bukan pengganti CI)
- Cargo.toml meminta Rust 1.100. Jika static.rust-lang.org diblokir, pasang paket apt rust-src yang cocok dengan rustc lokal (mis. rust-1.97-src) dan salin folder library ke /tmp/rustlib.
- Paket Debian membuang dependensi windows-link. Tambahkan di /tmp/rustlib/std/Cargo.toml:
  [target.'cfg(windows)'.dependencies.windows-link]
  path = "../windows_link"
- Jalankan:
  __CARGO_TESTS_ONLY_SRC_ROOT=/tmp/rustlib RUSTC_BOOTSTRAP=1 cargo check --workspace --exclude plugin-launcher --all-targets --target x86_64-pc-windows-msvc -Zbuild-std -Zbuild-std-features=panic-unwind --ignore-rust-version
```

## Arsip perkembangan PR #4 (21 Desember 2026, setelah 7638c0d)

Bagian ini menggantikan catatan di bawah bila berbeda.

- Arahan pemilik (21 Desember 2026): tes langsung di Windows diabaikan; syarat selesai adalah build dan unit test di CI Windows lolos. Item tes desktop tetap tidak dicentang karena belum dijalankan, tetapi tidak menghambat.

- Rubber band (seret kotak untuk memilih) di Rust Explorer mode List dan Icons, serta di picker bersama saat multiselect diizinkan. Ctrl membalik pilihan, Shift menambah, Esc membatalkan. Di mode List, seret dari sebelah kanan kolom nama pada file yang belum dipilih menggambar kotak; seret dari nama tetap memindahkan file. Picker hanya memilih file pada halaman yang tampil. Belum diuji di desktop.

- Multiselect: bila dialog Open asal mengizinkan beberapa file (dibaca lewat UI Automation pada tampilan file), picker pendamping juga mengizinkan Ctrl-click sampai 64 file dan mengisi path berkutip ke kotak nama file. Jika tidak terbaca, tetap satu file. Tes CI memakai dialog Windows asli; aplikasi nyata (Firefox, Chrome, Edge, Office) belum diuji di desktop.

- File picker: dialog dikenali dari strukturnya (judul apa pun atau bahasa apa pun), nama awal dan filter mengikuti dialog asal, picker muncul di atas dialog asal, ada Back, kolom ukuran dan tanggal, serta urutan. Konfirmasi akhir tetap di aplikasi asal. Belum: aplikasi elevated, dialog non-Windows.
- Administration: monitor real-time, detail dan aksi Services, Task Scheduler, Firewall, Credential Manager (tanpa membaca kata sandi) dan hub Computer Management. Rinciannya di roadmap bagian P2.
- P3 belum dikerjakan.
- Cek cepat di Linux tanpa Actions: `cargo check --workspace --exclude plugin-launcher --all-targets` untuk `x86_64-pc-windows-msvc` dengan `-Zbuild-std`. Test tetap harus di CI Windows.
- Arahan pemilik: jangan memasukkan asisten AI sebagai contributor atau co-author di commit dan PR.

## P3 awal (22 Desember 2026)

Font viewer (`rust-settings/src/fonts.rs`, `--fonts`) dan `Font::family` di gfx. Sisa P3 belum dimulai. Emoji picker dikerjakan di PR #6 (`feat/emoji-p3`), bukan di sini.

## Update progress bar (23 Desember 2026, v0.8.44)

Updater (jalan sebagai SYSTEM) menulis fase, file, dan byte ke `update-progress.txt` (`common/src/update_progress.rs`); Bar settings → Updates membacanya dan menampilkan fase, progress bar, dan persen. Alur update tidak berubah (manifest bertanda tangan, hash, swap). Belum diuji dengan rilis nyata di desktop: unduhan lambat, update gagal di tengah, dan beberapa pengguna sekaligus perlu dilihat.

## File picker tanpa blink (23 Desember 2026)

Penyebab blink: dialog asli baru diambil alih oleh timer 100 ms (`file_assist::tick`), jadi sempat tampil beberapa frame. Kini hook WinEvent yang sudah ada (`refresh::win_event`, EVENT_OBJECT_SHOW) memanggil `file_assist::shown` seketika: dialog `#32770` milik proses lain dibuat transparan (layered, alpha 0) sebelum dianalisis, lalu dipindah keluar layar bila dialog file, atau dikembalikan opak bila bukan. Timer tetap sebagai cadangan. Batas: dari luar proses tidak mungkin menjamin nol frame; satu frame DWM yang sudah tergambar sebelum hook jalan masih mungkin. Belum diuji di desktop (aplikasi elevated tidak bisa dibuat transparan oleh UIPI).

## Tautan exclusion Windows Security (23 Desember 2026, diperbaiki)

Baris di About (`page_rows.rs`, Cmd::DefenderExclusions) membuka `windowsdefender://threatsettings`. Bug ditemukan: `sysx::open_link` punya allowlist skema (hanya `ms-settings:`, `https://support.microsoft.com/`, `shell:::{`), jadi klik tidak melakukan apa-apa — ditambahkan `windowsdefender:` ke allowlist. Label dan subjudul juga diperjelas supaya terkait WinRust secara langsung ("Exclude the WinRust folder"), bukan tautan generik, dan subjudul kini menampilkan path folder (`sysx::winrust_folder()`, `%ProgramFiles%\WinRust`) yang perlu ditambahkan pengguna sendiri. Tidak ada exclusion yang ditambahkan, diubah, atau dihapus oleh kode WinRust. Belum dicoba di desktop; perlu dicek `windowsdefender://threatsettings` benar-benar membuka halaman exclusions pada versi Windows yang didukung.

## Titik awal yang sudah diverifikasi

- [Rilis v0.8.37](https://github.com/naufalalamsyah453/winrust-refork/releases/tag/v0.8.37) dan tag latest saat serah terima menunjuk [1a326f3](https://github.com/naufalalamsyah453/winrust-refork/commit/1a326f363901141509a57f6d2241bfedf3a9eeba). [Workflow publikasi](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50737209669) memverifikasi tanda tangan manifest pembaruan. EXE tidak memiliki tanda tangan Authenticode.
- [PR #4](https://github.com/naufalalamsyah453/winrust-refork/pull/4) masih draft saat ditulis. Commit kode [7638c0d](https://github.com/naufalalamsyah453/winrust-refork/commit/7638c0d6d602dc767ad9e7abbd331c3ecc081f62) sudah di-push. [CI Windows](https://github.com/naufalalamsyah453/winrust-refork/actions/runs/50748812025) lulus untuk build, workspace, Firefox, rust-search, pemulihan taskbar dan renderer. Publikasi dilewati. Perubahan di PR ini belum ada di v0.8.37.
- Estimasi sebelumnya dari asisten adalah P0 100%, P1 95%, P2 40%, P3 0%. Ini perkiraan cakupan implementasi tanpa tes visual dan notifikasi pihak ketiga. Jangan gunakan angka ini sebagai bukti kompatibilitas atau hasil pengujian. Catat progres baru berdasarkan fungsi yang berhasil diverifikasi.
- [Roadmap lengkap dan matriks regresi](full-replacement-roadmap.md) juga memuat catatan historis. Untuk prioritas saat ini lihat bagian Post-0.8.37, P2 dan P3.

## Urutan kerja

### 1. P1 · Periksa dua laporan pengguna pada v0.8.37

**DxDiag masih memakai Windows.** PR #4 memperbaiki jalur peluncuran dan memasang helper Run sekali pakai untuk taskbar tanpa Search. Pastikan Settings terpasang. Bandingkan `dxdiag`, `dxdiag.exe`, path System32 dan pintasan WinRust DirectX Diagnostics. Uji instalasi baru serta upgrade dengan Search aktif dan nonaktif. Pertahankan ekspor Windows dengan argumen `/t` dan `/x`, executable lain bernama sama, serta UAC milik Windows. Perintah langsung dari terminal pihak ketiga belum dialihkan secara global.

- [Rute bersama](../common/src/launch.rs), [Run](../plugins/topbar/src/run.rs), [Start dan pencarian](../plugins/topbar/src/ui/search_panel.rs), [launcher](../plugins/rust-search/src/bin/rs-launcher.rs), [Task Manager](../plugins/rtaskmgr-win32/src/run.rs), [Explorer](../plugins/rust-explorer/src/files.rs), [DxDiag](../plugins/rust-settings/src/directx_diagnostics.rs).
- [Instalasi taskbar](../src/install/topbar.rs) dan [migrasi helper](../src/update/mod.rs). Cek juga rollback dan uninstall.

**File picker masih native di Firefox.** Targetnya seluas mungkin lintas aplikasi. Ikuti warna, sidebar, posisi drive, lokasi pin, filter, ikon, dan ukuran ringkas Rust Explorer. Ada tiga jalur berbeda.

| Jalur | Kondisi |
| --- | --- |
| [Picker internal](../ui/src/widgets/picker.rs) | Aplikasi WinRust menggunakan komponen bersama. Beberapa jalur tetap menyediakan pilihan System dialog. Periksa tiap pemanggil. |
| [Broker dan adapter](../integrations/file-dialog/README.md) | Aplikasi yang mengintegrasikan Tkinter atau WinForms bisa meminta dialog WinRust secara langsung. [Ekstensi Firefox](../integrations/firefox/README.md) hanya menambah perintah ekspor gambar terpisah. |
| [Bantuan lintas aplikasi PR #4](../plugins/topbar/src/file_assist.rs) | Aktifkan Bar Settings → Integration → WinRust file dialogs. Default hidup mulai rilis berikutnya (nilai registry kosong berarti hidup; matikan di Bar Settings). Dialog standar tertentu dengan judul Inggris atau Indonesia dikenali melalui jendela dan kolom nama file. [Picker pendamping](../ui/src/widgets/browse.rs) mengisi satu path lokal. Konfirmasi akhir tetap di aplikasi asal. |

Uji unggah, Ctrl+O, Ctrl+S, Save Image As, folder unduhan, impor/ekspor bookmark, nama Unicode, filter, multiselect, pembatalan, dan dialog asal yang ditutup saat picker aktif. Catat aplikasi, versi, aksi, bahasa, apakah dialog dikenali, hasil pilihan, dan siapa yang mengonfirmasi. Prioritaskan kesenjangan pada filter dan nama awal, dialog khusus, serta dukungan bahasa. Jangan kirim pilihan otomatis, menimpa file tanpa persetujuan, menonaktifkan proteksi browser, atau mengganti kelas COM global. Tes judul dialog yang sudah lulus belum membuktikan kompatibilitas aplikasi nyata.

### 2. P2 · Administrasi

[Administration](../plugins/rust-settings/src/administration.rs) dibuka dari Settings → About → Administration atau `rust-settings.exe --administration`. Enam tab menjalankan kueri PowerShell lokal tetap pada worker. Data berupa snapshot dengan Refresh/F5, filter, halaman dan salin. Tab Credentials meneruskan pengguna ke Windows tanpa membaca kredensial. Tombol Open in Windows membuka konsol terkait.

1. Tambahkan pembaruan berkala Resources dan Performance dengan jeda, pembatalan saat pindah tab atau tutup, serta batas penggunaan CPU. Pertahankan filter dan posisi halaman. Tes proses keluar dan data yang terlambat.
2. Detail layanan, status, startup dan dependensi. Untuk aksi perubahan gunakan izin Windows, tinjauan target dan dampak, konfirmasi, serta verifikasi ulang. Uji penolakan akses dan layanan uji nonkritis di VM. Hindari perubahan otomatis saat halaman dibuka.
3. Lanjutkan Task Scheduler, Computer Management dan Firewall secara bertahap. Pertahankan konsol Windows untuk operasi yang belum didukung. Jangan menyimpan atau mencatat rahasia. Uji hak pengguna biasa, kegagalan provider, pemasangan, pembaruan dan uninstall.
4. Pertahankan pemisahan UI dan backend [Os](../plugins/rust-settings/src/os.rs) serta data demo selama tes. P3 mencakup API plugin, tema, media, arsip, font dan editor gambar ringan.

## Verifikasi dan pengiriman

Untuk checkout yang sudah tersedia, periksa dahulu tanpa menghapus pekerjaan lokal.

```powershell
git status --short --branch
git fetch origin
git log -5 --oneline --decorate
git ls-remote origin refs/heads/main refs/heads/fix/winrust-dialog-routing refs/tags/latest
```

Gunakan Windows x64 dengan toolchain Rust sesuai [Cargo.toml](../Cargo.toml), MSVC, Windows SDK, Node.js, Python dengan Tk dan IDLE, serta .NET SDK untuk adapter. Ikuti [workflow build](../.github/workflows/build.yml). Dari root repo, hentikan proses jika salah satu perintah gagal.

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-all.ps1
cargo test --workspace
cargo test --manifest-path plugins/rust-search/Cargo.toml
node integrations/firefox/background.test.cjs
python -B -m unittest discover -s integrations/file-dialog
dotnet build integrations/file-dialog/WinRustDialogs.csproj -c Release
git diff --check
```

Tes Python untuk broker Windows membutuhkan binary release dari langkah build. Pada Linux tes tersebut dilewati. Gunakan CI Windows untuk validasi akhir. Hindari push terpisah per fitur atau menjalankan banyak workflow bersamaan. Periksa HEAD remote sebelum push, pertahankan perubahan pemilik dan hindari force push. Push ke main dapat langsung memublikasikan rilis. Jangan menyalin token, kunci, atau data akun lama.

## Screenshot README

Pemilik akan mengirim ZIP hasil `WinRust-README.cmd`. Saat tersedia, periksa `summary.txt`, `manifest.csv`, frame gagal dan versi instalasi. Ada 28 target lama dalam 14 pasangan gelap/terang, ditambah hingga 20 frame tambahan. [Skrip komposisi](../scripts/readme-shots.py) memberi acuan pemotongan, bayangan, dan WebP. Jangan mengganti gambar dengan frame kosong atau menyatakan fitur PR #4 sudah terlihat di gambar v0.8.37. Preview installer membutuhkan build khusus `cargo build --release -p plugin-launcher --example installer-ui`.

## Toggle CLSID file picker WinRust (24 Desember 2026, tahap 2: dialog Open dan Save; dirilis sebagai v0.8.50, eksperimental)

Dirilis atas instruksi eksplisit pemilik repo meski belum diuji di desktop. Toggle mati secara bawaan; hanya pengguna yang menyalakannya terdampak. Catatan di bawah tetap berlaku, termasuk risiko `InprocServer32` bawaan Windows.

Baru dibangun: baris switch di About (`Flag::FilePicker`, `page_rows.rs`) yang menulis/menghapus `HKCU\Software\Classes\CLSID\{DC1C5A9C-E88A-4dde-A5A1-60F82A20AEF7}\LocalServer32` (CLSID `FileOpenDialog`) lewat `plugins/rust-settings/src/picker_override.rs` (modul murni, teruji lewat fake registry, pola sama dengan `dword_snapshot.rs`). Penulisan sebenarnya jalan lewat `sysx::apply_file_picker_override`, dipanggil dari proses yang di-relaunch elevated (`main.rs`, `--file-picker-install` / `--file-picker-uninstall`) — Windows menampilkan UAC miliknya sendiri sebagai satu-satunya persetujuan; **tidak ada exclusion atau perubahan Windows Security/Defender di jalur ini sama sekali**.

**COM server (Open dan Save) sudah ada, belum dicoba di Windows nyata.** `plugins/topbar/src/file_dialog_server.rs` mendaftarkan class object `FileOpenDialog` dan `FileSaveDialog`, masing-masing hanya selama override registrinya aktif (`CoRegisterClassObject`, `REGCLS_MULTIPLEUSE`, `CLSCTX_LOCAL_SERVER`) di thread MTA tersendiri. Thread itu dimulai dari `main.rs` tepat setelah `CoInitializeEx` bar, dan hanya mendaftar selama nilai default `LocalServer32` sama persis dengan `"<topbar.exe>" --file-dialog-server`. Setelah toggle dimatikan, class object dicabut dalam sekitar satu detik. Jika bar tidak berjalan, COM menjalankan `topbar.exe --file-dialog-server` (ditangani sebelum guard single-instance); proses itu keluar sendiri 60 detik setelah dialog terakhir atau begitu override hilang. `Show()` membuka picker lewat `browse::assist` di thread sendiri, lalu mengubah pilihan menjadi `IShellItem` asli (`SHCreateItemFromParsingName`) di dalam `IShellItemArray` buatan sendiri (`GetCount`, `GetItemAt`, `EnumItems`, `GetAttributes`). Batal mengembalikan `ERROR_CANCELLED`. `SetFolder`/`SetDefaultFolder` dihormati lewat `Assist.start`. Jenis file dari `SetFileTypes` menjadi filter picker.

Save: `IFileSaveDialog` memakai `Mode::Save`; nama dari `SetFileName` (hanya nama file) menjadi usulan, ekstensi dari `SetDefaultExtension` ditambahkan bila nama tanpa ekstensi, dan bila opsi `FOS_OVERWRITEPROMPT` aktif (bawaan) dan file sudah ada, server menampilkan kotak "already exists / replace it?" (`MessageBoxW`, bawaan tombol No); jawaban No kembali ke picker dengan nama itu. `SetProperties`/`ApplyProperties` diterima dan diabaikan, `GetProperties` mengembalikan `E_NOTIMPL`. Registri: kedua CLSID ditulis dan dihapus bersama (`picker_override::install_all`/`uninstall_all`; setengah terpasang tidak dihitung ON, penulisan yang gagal di tengah dibatalkan). Saat dimatikan, key `HKCU\\...\\CLSID\\{...}` induknya ikut dihapus hanya bila kosong, supaya key kosong tidak terus menutupi pendaftaran sistem. Pengguna yang menyalakan toggle di versi tahap 1 (hanya Open) akan melihat toggle OFF sampai dinyalakan ulang.

Belum ada (tahap berikutnya atau batasan yang disengaja): event `IFileDialogEvents` (diterima, tidak dipanggil), `IFileDialogCustomize`, `IFileDialog2`, dan tombol "System dialog" di picker (dihitung Cancel karena tidak ada dialog asli di belakang server). Dengan toggle ON tanpa server yang hidup (misalnya `topbar.exe` dihapus), aktivasi `FileOpenDialog` oleh aplikasi akan gagal; jangan menandai PR #24 siap review sebelum server ini diuji di desktop.

Risiko desain yang belum terbukti: registri hanya menaruh `LocalServer32` di HKCU, sedangkan HKLM punya `InprocServer32` bawaan Windows. Sumber yang saya temukan menyatakan HKCU menang atas HKLM untuk CLSID yang sama, tetapi tidak ada yang menjelaskan apa yang terjadi bila HKCU hanya punya `LocalServer32` dan aplikasi meminta `CLSCTX_INPROC_SERVER`/`CLSCTX_ALL`. Jika aplikasi tetap memakai `InprocServer32` bawaan, server ini tidak pernah dipanggil. Uji: dari aplikasi nyata (Firefox, Notepad) cek apakah picker WinRust muncul; periksa `reg query HKCR\CLSID\{DC1C5A9C-E88A-4dde-A5A1-60F82A20AEF7} /s`.

Catatan: `plugins/rust-settings/src/dialog_compat.rs` + `bin/winrust-dialog-compat.rs` (v0.8.37, sesi lain) adalah mekanisme berbeda — broker opt-in yang dipanggil eksplisit, bukan override CLSID sistem — dan secara eksplisit menyatakan "never a registered global COM server". Tidak tumpang tindih dengan fitur ini, tidak bisa dipakai menggantikannya.

Belum dicoba di desktop (tidak ada Windows nyata di sandbox). `cargo check` untuk `topbar` dan `winrust-ui` (target Windows, -Zbuild-std) bersih; test COM murni (state dialog, array hasil, class factory) berjalan di CI Windows, aktivasi COM sebenarnya tidak diuji.

## Fix: path topbar.exe salah di toggle file picker (24 Desember 2026)

Bug ditemukan lewat laporan user: toggle "WinRust file picker instead of the built-in one" (v0.8.50) menulis regedit dengan benar (UAC muncul, LocalServer32 ter-set), tapi dialog tetap native. Root cause: `plugins/rust-settings/src/sysx.rs::topbar_exe()` menghitung path sebagai `%ProgramFiles%\WinRust\topbar.exe` — path itu tidak pernah dipakai installer. `src/install/topbar.rs::bar_dir()` menaruh bar di `%ProgramFiles%\topbar\topbar.exe` (folder sendiri, bukan di bawah `WinRust\`). Akibatnya string yang ditulis ke registry tidak pernah cocok dengan `std::env::current_exe()` milik `topbar.exe` yang sedang jalan (dicek di `plugins/topbar/src/file_dialog_server.rs::override_is_on`), jadi `CoRegisterClassObject` tidak pernah dipanggil — tidak ada error, cuma diam-diam tidak aktif.

Diperbaiki: `topbar_exe()` sekarang pakai `%ProgramFiles%\topbar\topbar.exe`. Belum dicoba ulang di desktop user setelah fix (perlu reinstall registry key: toggle off lalu on lagi, supaya LocalServer32 ditulis ulang dengan path yang benar).

## Hapus baris "Exclude the WinRust folder" di About (24 Desember 2026)

Diminta user: baris exclusions link (v0.8.48, diperbaiki v0.8.49) dihapus dari About. Dihapus beserta `Cmd::DefenderExclusions`, handler `open_link("windowsdefender://threatsettings")`, dan `winrust_folder()` (trait `Os`, impl `Live`/`Demo`, `sysx.rs`) karena sudah tidak dipakai di mana pun. Toggle file picker WinRust (0.8.50/0.8.51) tidak terpengaruh, tetap ada.

## File picker: shim InprocServer32 (24 Desember 2026)

Laporan user: toggle ON, dialog bawaan Windows masih "blink". Penyebab (dari kode, belum diukur di desktop): server COM bar didaftarkan hanya sebagai `CLSCTX_LOCAL_SERVER`; aplikasi yang memanggil `CoCreateInstance(FileOpenDialog, CLSCTX_INPROC_SERVER)` tidak pernah membaca `LocalServer32`, dan `GetOpenFileName` lama tidak lewat CLSID sama sekali.

Ditambahkan: crate `plugins/dialog-shim` (cdylib `winrust_dialog_shim.dll`, `DllGetClassObject`/`DllCanUnloadNow`). Urutan di `CreateInstance`: (1) bar yang sedang jalan lewat `CoGetClassObject(LOCAL_SERVER)` — hanya bila proses `topbar.exe` ada (menghindari COM meluncurkan bar dan menggantung dialog), dilewati bila DLL dimuat di dalam bar sendiri; (2) `DllGetClassObject` milik `shell32.dll` sistem. Tidak ada panic (profil release = abort), tidak pernah unload.

`picker_override.rs` menulis `InprocServer32` (+ `ThreadingModel=Both`) bila DLL ada di folder bar; tanpa DLL hanya `LocalServer32` (perilaku 0.8.51). Instalasi lama dapat DLL saat `update` (khusus: ditulis baru bila bar ada dan DLL belum ada), dan `bar_install` memindahkan DLL lama ke `.dll.old` sebelum menyalin (DLL yang sedang dimuat aplikasi bisa di-rename, tidak bisa ditimpa). `bar_uninstall` memanggil `picker_override_remove`: menghapus entri HKCU yang menunjuk ke topbar.exe, supaya dialog tidak rusak bila bar dihapus (sebelumnya `LocalServer32` bisa tertinggal).

Batas / belum diverifikasi di Windows asli: aplikasi 32-bit (butuh DLL 32-bit + `WOW6432Node`), `GetOpenFileName` murni, marshaling `IFileDialog` antar proses (proxy/stub sistem), bar yang jalan elevated (task Highest) vs klien non-elevated (registrasi class object bisa terpisah per elevasi — kalau ya, langkah (1) gagal dan jatuh ke dialog sistem, tanpa error), dan HKCU milik admin lain bila UAC dijawab dengan akun admin berbeda. Soal "UAC tidak muncul": kode memanggil `runas`; Windows melewati prompt bila UAC "Never notify" atau Settings sudah elevated — belum terkonfirmasi di mesin user.

## Label versi basi di panel (24 Desember 2026)

Laporan user: setelah mengunduh dan memasang 0.8.53 dengan tangan, baris "Updates" tetap "v0.8.50". Penyebab: `topbar/src/settings.rs::version()` dan `rust-settings/src/sysx.rs::winrust_version()` memilih `%ProgramFiles%\WinRust\version.txt` bila ada, dan file itu hanya ditulis updater otomatis (`update::check`); pemasangan manual tidak menyentuhnya. Diperbaiki: `winrust_common::version::shown(file, release)` mengambil yang lebih baru (dibandingkan sebagai angka). Binary yang terpasang tidak terpengaruh; ini hanya teks. Label baru benar mulai 0.8.54 (binary 0.8.53 masih memakai logika lama).

## Animasi Start menu + perbaikan minimize (25 Desember 2026)

Laporan user: animasi minimize/restore dari taskbar membekukan isi yang menimpa jendela (jendela lain di atasnya ikut mengecil). Penyebab (dari kode): `window_motion.rs::capture` mengambil tangkapan layar, jadi semua yang menutupi jendela ikut terpotret. Perbaikan: `print_window()` memakai `PrintWindow` (PW_RENDERFULLCONTENT; PW_CLIENTONLY untuk jendela klien-gambar-sendiri milik bar), dengan probe hang 100 ms lewat `SendMessageTimeoutW`; hasil kosong/hitam jatuh ke tangkapan lama lalu DXGI. Belum dicoba di desktop: aplikasi GPU/UWP tertentu bisa tetap mengembalikan gambar hitam (lalu jatuh ke jalur lama, yaitu perilaku lama).

Start menu: `StartMotion {Zoom, Slide}` di `common/src/style.rs` (`start-motion.txt`, default Zoom, ikut `reset_all`), baris Seg "Start menu animation" di Settings (id 1080). Slide: panel naik dari tepi bawah (340 ms) dan turun saat tutup (240 ms) dengan opasitas penuh; veil yang memudar. Rumus offset diuji di `slide_tests`. Belum dicoba di desktop (jarak, kesan gerak, tabrakan dengan panel lain).

Live wallpaper bawaan (decode Media Foundation, 15/24/30 fps, jeda saat tertutup/terkunci/hemat baterai) BELUM dikerjakan di rilis ini: butuh sesi sendiri dan tidak bisa diuji di sandbox Linux.

## Resize kolom Explorer di jendela sempit (25 Desember 2026)

Laporan user: Explorer dalam mode jendela, menyeret tepi header (Name dst.) malah mengubah lebar kolom lain. Penyebab (dari kode, belum diukur di desktop): `Columns::resize_edge` mengubah kolom di KANAN tepi bila tepi berada di kanan kolom flex (Name); di jendela sempit Name tertahan di minimum, sehingga tepi tidak ikut pointer dan hanya kolom tetangga menyusut. Selain itu `Columns::room` tidak pernah diisi di Explorer. Perbaikan: `draw.rs` mengisi `cols.room = head.w - 28`; `flex_pinned()` (flex di minimum) membuat `resize_edge` mengubah kolom di kiri tepi; `resize` tidak lagi memaksa kolom yang sudah melewati batas menjadi lebih lebar (batas hanya menahan pertumbuhan). Tes `edges_in_a_narrow_table_resize_the_column_left_of_them`. Belum dicoba di desktop; kalau yang dimaksud user kasus lain (mis. jendela lebar), perilaku tepi di kanan Name tetap "tetangga menyusut" karena Name flex.

## Logo di kartu Updates (25 Desember 2026)

Laporan user: logo di Settings -> Updates masih logo lama (kotak biru + R), beda dengan README. Penyebab: `app.ico` sudah logo baru (21 Desember), tetapi `settings_panel/paint.rs::draw_hero` menggambar logo lama dengan `c.fill`/`c.icon` buatan sendiri. Sekarang memakai tiga path `assets/logo.svg` yang diskalakan dari 1254 ke 24 satuan (`LOGO_PANE_TOP/BOTTOM`, `LOGO_R`, dibuat dengan skrip sekali pakai, bukan di repo) lewat `Canvas::glyph`, di atas gradien navy `#010856` -> `#011fdb`. Belum dicoba di desktop: gradien tile adalah vertikal (SVG-nya diagonal), dan ukuran/posisi glyph dihitung dari viewBox, bukan dilihat; kalau terlihat bergeser, atur `size` di `draw_hero`.

## Video wallpaper bawaan (25 Desember 2026)

Permintaan user: live wallpaper ringan; prioritas (1) decode hardware lewat Media Foundation, (3) jeda saat tidak terlihat; pilihan fps 15/24/30 dan toggle di Settings.

Isi: `common/src/videowall.rs` (berkas `%LOCALAPPDATA%\WinRust\video-wallpaper.txt` berisi `on`, `fps`, `path`; `Setting`, `Fps`, `Env`, `should_play` diuji; pesan terdaftar `WinRustVideoWallpaper` ke jendela desktop). `plugins/rust-explorer/src/desktop/video.rs`: thread pembaca `IMFSourceReader` (prioritas di bawah normal) dengan D3D11 device manager + `MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS` + `ENABLE_ADVANCED_VIDEO_PROCESSING`, keluaran RGB32; bila gagal dibuka atau tidak ada gambar pertama, dibuka lagi tanpa hardware. Jam dari time stamp sampel, hanya `fps` gambar per detik yang diteruskan, loop lewat `SetCurrentPosition(0)` di akhir file. Gambar (BGRA top-down) dikirim lewat `WM_APP+40`; `desktop.rs::video_frame` menggambarnya ke bitmap seluruh layar virtual per monitor (`wall::draw_frame`, mode "fill") lalu `RedrawWindow` seperti wallpaper biasa. `video::env` (timer 1 detik): `SHQueryUserNotificationState` (layar penuh), jendela depan di-maximize, `OpenInputDesktop` gagal (terkunci), `GetSystemPowerStatus.SystemStatusFlag` (Battery Saver), dan `desk::live()` (live wallpaper pihak ketiga). `reload_wall` tidak menimpa gambar selama video jalan. Settings: grup "Video wallpaper" di Personalization (toggle `Flag::VideoWall`, baris file `Cmd::VideoFile` memakai `GetOpenFileNameW`, fps `Opt::VideoFps`).

BELUM dicoba di Windows asli (sandbox Linux, hanya `cargo check`). Yang paling mungkin bermasalah: (a) `IMFSourceReader` dengan D3D manager + RGB32 mengembalikan buffer DXGI yang `Lock2D`-nya lambat atau gagal (fallback software hanya terjadi bila tidak ada gambar pertama); (b) video yang tersimpan bottom-up (tanda stride negatif) terbalik; (c) beban CPU: tiap gambar memicu `RedrawWindow` dengan ALLCHILDREN, jadi daftar ikon ikut digambar ulang; (d) beberapa monitor: "covered" memeriksa jendela depan di monitor mana pun; (e) tidak ada suara (stream audio tidak dipilih) dan tidak ada preview di Settings; (f) video di folder jaringan/OneDrive yang belum diunduh tidak dibuka. Rekomendasi uji: klip 1080p H.264 pendek, lihat Task Manager (CPU/GPU decode) dengan 15 vs 30 fps.

## Jendela "Open with" dan "selalu pakai" (25 Desember 2026)

Permintaan user: tampilan "open in another app" lebih bagus dan tidak ribet, plus centang "always use this app". `plugins/rust-explorer/src/filedialogs.rs` ditulis ulang: daftar aplikasi satu halaman (nama dari nama file, path kecil di bawahnya, roda mouse/panah/Enter/klik dua kali), tombol Browse… menambah dan memilih program (tidak langsung menjalankan), saklar "Always use this app for .ext files". Kolom path ketik dan tombol Previous/Next dihapus.

Sengaja TIDAK mengubah asosiasi file Windows (hash `UserChoice` dilindungi Windows; menulisnya dari program shell adalah hal yang tidak mau dilakukan). Pilihan disimpan di `common/src/openwith.rs` (`%LOCALAPPDATA%\WinRust\open-with.txt`, baris `ext=path`) dan dipakai `files.rs::open_file` (file manager dan desktop WinRust) sebelum jalur shell; hanya exe lokal yang ada (bukan UNC) yang dipakai, dijalankan dengan token pengguna biasa (`spawn_as_user`). Saklar mati saat membuka = pilihan lama untuk ekstensi itu dihapus. Belum dicoba di desktop: tata letak (tinggi baris 48, jendela 550x560), perilaku roda/panah, dan klik dua kali (`App::double`). Aplikasi lain (mis. dialog Buka bawaan Windows, Explorer asli) tidak membaca daftar ini.

## Ukuran installer, folder verb, trimmer video wallpaper (26 Desember 2026)

Ukuran installer: `WinRust.exe` ~30 MB sampai v0.8.42, ~107 MB mulai v0.8.43 (commit "Emoji picker…"). Penyebab (dari riwayat git dan kode, ukuran baru belum diukur karena sandbox tidak bisa build rilis): `ui/fonts/NotoColorEmoji.ttf` (4,4 MB) di-`include_bytes!` di crate `winrust-ui`, jadi tiap exe yang memakai `ui` (sekitar 16) membawa salinannya, dan installer menanam semua exe tanpa kompresi. Perbaikan: font pindah ke `plugins/topbar/fonts/`, `winrust_ui::gfx::set_emoji_font()` dipanggil dari `topbar::main`; program lain jatuh ke "Segoe UI Emoji". Perkiraan ukuran ~35 MB; cek aset `WinRust.exe` di rilis. Ide lanjutan bila masih besar: kompres payload.

Open in folder: `src/install/explorer.rs` kini menulis verb `explore` (Directory/Folder/Drive) selain `open`, lewat `rx_folder_verbs`; `rx_folder_verbs_update` dipanggil dari `src/update/mod.rs` agar `update all` memasang verb baru bila handler folder sudah milik WinRust. Batas yang tetap: aplikasi yang menjalankan `explorer.exe /select,...` sendiri masih membuka Explorer Windows (tidak ada IFEO pada explorer.exe: terlalu berisiko, shell asli akan berputar). `SHOpenFolderAndSelectItems` hanya ditangani untuk folder umum (`shellwin.rs`).

Video wallpaper: `Setting` punya `start_ms`/`end_ms` (0 = sampai akhir); `video.rs` mencari ke start dan mengulang saat waktu sampel mencapai end; `Source::open` mengembalikan `Result<_, String>` dengan langkah yang gagal, dicatat ke `video-wallpaper.log` (`videowall::log`). Jendela baru `plugins/rust-explorer/src/videotrim.rs` (`rust-explorer.exe --wallpaper-video`): gambar, timeline dengan handle start/end, Preview/Pause, Whole video, Save; error decode tampil di jendela. Settings: baris "Trim and preview" (`Cmd::VideoTrim`) dan jendela otomatis terbuka setelah memilih video.

BELUM dicoba di desktop (sandbox Linux, hanya `cargo check`). Yang perlu dilihat: apakah video terpilih tampil di preview atau error apa yang muncul (log berisi langkah dan HRESULT), kecepatan scrub di timeline (seek software), serta apakah gambar tidak terbalik.

## AutoPlay untuk drive removable, video wallpaper dihapus (26 Desember 2026)

Permintaan user: drive removable apa pun langsung terbuka di WinRust Explorer, tidak lewat pop-up AutoPlay / jendela Explorer bawaan; fitur live wallpaper dihapus.

AutoPlay: `src/install/explorer.rs::rx_autoplay` menulis (HKCU, hanya user yang masuk) handler `WinRustOpenFolder` di `...\Explorer\AutoplayHandlers\Handlers` (`InvokeProgID=WinRust.AutoplayFolder`, verb `open` menjalankan `rust-explorer.exe "%1"`), mendaftarkannya di `EventHandlers\<event>` dan memilihnya di `UserChosenExecuteHandlers\<event>` untuk `AUTOPLAY_EVENTS` (Mixed/Unknown content, musik, video, gambar, storage). Pilihan lama disimpan sekali di `HKCU\Software\WinRust\AutoplayBackup` dan dikembalikan saat uninstall (`rx_autoplay_remove`). Dipanggil dari `rx_install` dan dari hook update (`rx_folder_verbs_update`). Tidak menyentuh Defender atau asosiasi file.

BELUM dicoba di Windows asli, dan nama event AutoPlay ditulis dari ingatan format registri Windows (nama yang tidak dikenal tidak berbahaya, hanya tidak berefek). Kalau pop-up AutoPlay masih muncul untuk jenis drive tertentu, lihat nama event di `HKLM\...\AutoplayHandlers\EventHandlers` dan tambahkan ke `AUTOPLAY_EVENTS`. Perangkat MTP/PTP (ponsel, kamera) tidak ditangani. Drive yang punya `autorun.inf` memakai event lain.

Video wallpaper: `common/src/videowall.rs`, `rust-explorer/src/desktop/video.rs`, `videotrim.rs`, `wall::draw_frame`, pesan dan timer di desktop, grup "Video wallpaper" di Settings (`Flag::VideoWall`, `Opt::VideoFps`, `Cmd::VideoFile/VideoTrim`) dihapus; fitur Media Foundation/Direct3D di `plugins/rust-explorer/Cargo.toml` dikembalikan seperti sebelum v0.8.58. Deteksi program live wallpaper pihak ketiga (`desk::live`, timer 7) tetap ada.

## HP/MTP di sidebar dan menu desktop simple (26 Desember 2026)

Permintaan user: perangkat removable termasuk HP (MTP) langsung masuk daftar, bukan lewat "Portable devices…"; menu klik-kanan desktop punya versi simple, tidak setinggi 600 px.

Sidebar: `Places.devices` (nama) diisi `portable_devices::names()` (memakai `discover()` dengan apartemen COM sendiri; kosong bila gagal). `fm/draw.rs` menggambar satu baris per perangkat (`ID_DEVICE` 600..616, `MAX_DEVICES` 16) di bawah drive; klik kiri mengirim `Do::PortableDevice(near, name)`; `portable_devices::show(owner, near, open_device)` membuka jendela WPD lalu otomatis masuk ke perangkat bernama itu (`DeviceDialog.open_device`, dicocokkan dengan nama baris). Baris lama `ID_PORTABLE` dihapus. Dicocokkan lewat nama: dua perangkat dengan nama sama membuka yang pertama. Daftar dimuat ulang saat `WM_DEVICECHANGE` (0x0007).

Menu desktop: `common/src/style.rs::DeskMenu {Full, Simple}` (`desk-menu.txt`, ikut `reset_all`), baris Seg "Desktop right-click menu" di panel pengaturan bar (`DESK_MENU = 1090`), `plugins/topbar/src/ui/desk_menu_simple.rs` (`SimpleDeskPanel`, 232 px lebar), dipilih di `menus.rs::desk_menu`.

BELUM dicoba di desktop (sandbox hanya `cargo check`). Yang perlu dilihat: apakah HP muncul di sidebar saat mode "File transfer" aktif dan hilang saat dicabut; apakah jendela langsung masuk ke HP (HP harus tidak terkunci); posisi/animasi menu simple. Daftar "This PC" (isi folder) belum menampilkan perangkat.
