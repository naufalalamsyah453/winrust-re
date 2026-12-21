<h1 align="center">
  <img src="assets/logo.svg" alt="WinRust Refork のロゴ" width="80" valign="middle"> WinRust Refork
</h1>

<p align="center">
  <img alt="Windows 10 / 11、x64" src="https://img.shields.io/badge/Windows-10%20%7C%2011%20x64-087f88?style=flat-square&logo=windows&logoColor=white&labelColor=071558">
  <img alt="Rust 2024 エディション" src="https://img.shields.io/badge/Rust-2024%20edition-087f88?style=flat-square&logo=rust&logoColor=white&labelColor=071558">
  <img alt="ライセンス: MIT または Apache-2.0" src="https://img.shields.io/badge/license-MIT%20%7C%20Apache--2.0-087f88?style=flat-square&labelColor=071558">
  <a href="https://github.com/naufalalamsyah453/winrust-refork/releases/latest"><img alt="最新リリース" src="https://img.shields.io/github/v/release/naufalalamsyah453/winrust-refork?style=flat-square&label=release&color=087f88&labelColor=071558"></a>
  <a href="https://github.com/naufalalamsyah453/winrust-refork/releases"><img alt="全リリースのダウンロード数" src="https://img.shields.io/github/downloads/naufalalamsyah453/winrust-refork/total?style=flat-square&color=087f88&labelColor=071558"></a>
  <a href="https://github.com/naufalalamsyah453/winrust-refork/stargazers"><img alt="GitHub のスター" src="https://img.shields.io/github/stars/naufalalamsyah453/winrust-refork?style=flat-square&color=087f88&labelColor=071558"></a>
</p>

<p align="center">
  <sub><a href="README.md">English</a> · <a href="README.ru.md">Русский</a> · 日本語 · <a href="README.pt-BR.md">Português (Brasil)</a> · <a href="README.zh.md">简体中文</a></sub>
</p>

<h2 align="center">Windows のデスクトップを、Rust で作り直す。</h2>

<p align="center">
  タスク バー、スタート、エクスプローラー、設定、タスク マネージャー、Windows Search を、GPU で描く小さなネイティブ プログラムとして作り直し、独自のターミナルも加えました。.NET も WebView も使いません。どのウィンドウも数十ミリ秒で開き、ライトでもダークでも同じデザインでそろい、インストーラーが変えたものはボタンひとつで元に戻ります。
</p>

<h3 align="center"><a href="https://github.com/naufalalamsyah453/winrust-refork/releases/latest"><ins>WinRust Refork をダウンロード</ins></a> &nbsp;·&nbsp; <a href="#インストール"><ins>インストール</ins></a> &nbsp;·&nbsp; <a href="#機能"><ins>ツアー →</ins></a></h3>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/hero-light.webp">
    <img src="docs/screenshots/hero.webp" width="960" alt="画面全体を覆う WinRust Refork のスタート。上に 3 つのデスクトップ、その下に検索欄、アプリのタブ、フォルダーを含むアプリのグリッド、最近使ったファイル、下端にバー">
  </picture>
</p>

<p align="center"><sub>このページの画像はすべて、プログラム自身がウィンドウを出さずにデモ データから描いたものです（<a href="scripts/readme-shots.py">scripts/readme-shots.py</a>）。GitHub のテーマに合わせて切り替わります。</sub></p>

> [!WARNING]
> WinRust Refork は Windows Search を無効にし、タスク バーを隠し、エクスプローラーに代わってシェルになることもできます。exe はコード署名されていないため、SmartScreen の警告が出ます。システムの保護が有効なら、インストール前に復元ポイントが作られ、アンインストールですべての変更が元に戻りますが、まずは予備の PC か仮想マシンで試してください。
>
> **ダウンロードは [GitHub Releases](https://github.com/naufalalamsyah453/winrust-refork/releases) からのみ。** WinRust Refork に公式サイトはありません。`winrust.com` は当プロジェクトとは無関係です。

## 機能

<table>
<tr>
<td width="50%" valign="middle">

### 画面いっぱいのスタート

Win キーを押すとスタートが画面を覆います。上にはデスクトップ、アプリ・ファイル・設定の検索、自分で作るアプリのタブ。アプリを別のアプリに重ねればフォルダーになります。

[ソース →](plugins/topbar/src/ui/start_panel.rs)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/start-light.webp"><img src="docs/screenshots/start.webp" width="100%" alt="Craft というタブのアプリを選んでいるスタート。アプリのタイルのうち 8 つにチェック、上に検索欄と Done ボタン"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### 思いどおりのバー

Classic、Floating、Dock の形を選び、各モニターの下・左・右に置き、ピン留めボタンはドラッグで並べ替え。全画面の動画の上でも、端にポインターを置けばバーが出てきます。

[ソース →](plugins/topbar)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/bar-light.webp"><img src="docs/screenshots/bar.webp" width="100%" alt="フローティング バーの上に開いたバーの設定。Classic・Floating・Dock の形、5 つのアクセント色、ライト・ダーク・自動、言語、バーの位置、ウィンドウの並べ替えの行"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### クイック設定

Wi-Fi、Bluetooth、夜間モード、音量、再生中のメディア、バッテリーがバーからワンクリック。タイルをドラッグして好きな場所に置けば、その順番を覚えています。

[ソース →](plugins/topbar/src/ui/quick_popup.rs)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/quick-light.webp"><img src="docs/screenshots/quick.webp" width="100%" alt="バーの右端の上にあるクイック設定。Dark style のタイルが持ち上げられて 2 番目の位置へ運ばれ、ほかのタイルは暗くなっている"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### ブロックで答えるターミナル

コマンドはフォルダー、ブランチ、終了コード、「Did you mean」の提案付きのブロックで返ります。ウィンドウをペインに分割し、出力を検索し、どの操作もコマンド パレット（Ctrl+Shift+P）から。

[ソース →](plugins/rust-term)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/terminal-light.webp"><img src="docs/screenshots/terminal.webp" width="100%" alt="2 つのペインに分割したターミナル。左は git status、警告 1 件の cargo ビルド、Did you mean cargo test の提案が出た失敗コマンドのブロック、右は自分のペインで動く htop"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### ファイル マネージャー

タブとプレビュー ペインで閲覧し、.zip はフォルダーのように開けます。小さなファイル数千個のコピーはエクスプローラーのエンジンの約 7 倍の速さ。デスクトップの描画も担えます。

[数値 →](#数値)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/explorer-light.webp"><img src="docs/screenshots/explorer.webp" width="100%" alt="ピクチャ フォルダーを開いたファイル マネージャー。左にドライブと空き容量、右に選んだ写真のプレビュー"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### 設定

解像度、拡大率、HDR、サウンド デバイスの切り替え、Wi-Fi への接続、そして接続前にコードを照合する Bluetooth のペアリング。ディスプレイの変更は、確定しなければ 15 秒で元に戻ります。

[ソース →](plugins/rust-settings)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/settings-light.webp"><img src="docs/screenshots/settings.webp" width="100%" alt="設定の Bluetooth ページで、スマートフォンに同じ 6 桁のコードが出ているかを尋ねるダイアログと Cancel・Codes match ボタン"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### タスク マネージャー

アプリごとにまとめたプロセスと CPU・メモリ・ディスク・ネットワーク・GPU、ツリーごとの終了、そしてどのスタートアップ アプリが起動を何秒遅らせたか。Ctrl+Shift+Esc で開きます。

[ソース →](plugins/rtaskmgr-win32)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/taskmgr-light.webp"><img src="docs/screenshots/taskmgr.webp" width="100%" alt="タスク マネージャーのプロセス ページ。アプリごとの CPU・メモリ・ディスク・ネットワーク・GPU 使用量と、一覧の上に署名のないプロセスの警告"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### スピード

ゲームか仕事のプロファイルに切り替えると、不要なバックグラウンド サービスが止まり、戻せばまた起動します。どの調整もオプトインで、アンインストールで元に戻ります。

[Windows への変更点 →](#windows-への変更点)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/taskmgr-speed-light.webp"><img src="docs/screenshots/taskmgr-speed.webp" width="100%" alt="タスク マネージャーのスピード ページ。Normal・Game・Work のプロファイル、Clear cache ボタン付きのメモリ バー、それぞれにスイッチのある調整の一覧"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### スクリーンショットと録画

Win+Shift+S で領域・ウィンドウ・画面全体を切り取り、Win+Shift+R で MP4 に録画、マイクの音も入れられます。選択の枠が録画に写り込むことはありません。

[ソース →](plugins/topbar/src/snip.rs)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/capture-light.webp"><img src="docs/screenshots/capture.webp" width="100%" alt="暗くしたデスクトップの上のスクリーンショット選択。選んだ領域とそのサイズ、上に Region・Window・Full screen、選択の横に Copy と Done"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### WinRust Disk

ドライブを何が占めているかを四角形のマップで表示。NTFS のマスター ファイル テーブルから直接、数秒で読み取ります。不要なものは削除でき、システム フォルダーは拒否されます。

[ソース →](plugins/winrust-disk)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/disk-light.webp"><img src="docs/screenshots/disk.webp" width="100%" alt="ドライブ C を種類ごとに色分けしたフォルダーのツリーマップで表示する WinRust Disk。右に合計と大きなフォルダーの一覧"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### フォト ビューアー

画像は約 47 ミリ秒で開きます。ウィンドウを作っている間にデコードが進むからです。フィルム ストリップ、詳細、「壁紙に設定」も。

[ソース →](plugins/photoview)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/photos-light.webp"><img src="docs/screenshots/photos.webp" width="100%" alt="光る抽象的な壁紙を表示したフォト ビューアー。下にフィルム ストリップ、右にサイズ、色、Set as wallpaper ボタン"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### ビデオ プレーヤー

Windows 自身のコーデックで動く小さなプレーヤー: シーク時のプレビュー、字幕、再生速度、フォルダーからのキュー、ミニ プレーヤー。HEVC と AV1 には Store の拡張機能が必要です。オプションの mpv エンジンを予定しています。

[ソース →](plugins/videoview)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/video-light.webp"><img src="docs/screenshots/video.webp" width="100%" alt="一時停止中のビデオ プレーヤー。字幕付きのオーロラの映像、下にチャプター付きのシーク バーとボタン、右にフォルダーの 5 本の動画のキュー"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### 元に戻せるインストーラー

使いたいプログラムをオンにするだけ。それぞれのライブ プレビュー付きで、5 つの言語から選べます。Remove all で Windows は元どおり、保存した値もすべて戻ります。

[インストール →](#インストール)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/installer-light.webp"><img src="docs/screenshots/installer.webp" width="100%" alt="インストーラー。左にスイッチ付きのプログラム一覧、右にファイル マネージャーのプレビュー、下に Remove all・Update・Install ボタン"></picture>
</td>
</tr>
</table>

**ほかにも入っているもの:**

- **ミリ秒の検索**: Alt+Space で、すべての NTFS ドライブをマスター ファイル テーブルから検索。変更ジャーナルで常に最新です。
- **通知とカレンダー**: カレンダーの上に通知センター。WinRust 自身の通知とトレイ アイコンのバルーンを表示し、応答不可モードもあります。
- **ウィンドウを手元に**: すべてのウィンドウをライブ表示するタスク ビュー、Alt+Tab、バーのボタンのジャンプ リストとプレビュー、Win+X、Win+1..9、エクスプローラーがシェルでないときは Win+V のクリップボード履歴。
- **独自のショートカット**: Ctrl+Alt+T でターミナル（ファイル マネージャーの「ターミナルで開く」も同じ）、Ctrl+Alt+W で開いているウィンドウを並べます。
- **自分好みの見た目**: ライト・ダーク・自動、5 つのアクセントか任意の色、バーの不透明度とサイズ、自動的に隠す、見た目をまるごと保存するテンプレート、アニメーションはフル・控えめ・オフ、5 言語をその場で切り替え。
- **署名付きの更新**: スケジュール タスクがこのリポジトリのリリースを確認し、ed25519 で署名されたマニフェストと各ファイルの SHA-256 を検証し、古いビルドは決して入れません。
- **エクスプローラーなしのシェル**: rs-shell がセッション（デスクトップ、スタートアップ、サインイン）を保ち、reshell が Win+D・Win+E・Win+I を動かし、バーが落ちたらタスク バーを戻します。
- **掃除の道具**: rs-du はキャッシュを 30 日間の検疫付きで片づけます。コマンド ラインでは debloat がテレメトリ・Copilot・Recall・広告をオフに（元に戻せます）、purge が同梱の Store アプリを削除します（元に戻せません。まず一覧を表示）。
- **次に来るもの**: 独自の仮想デスクトップを開発中です。

---

## インストール

1. [最新リリース](https://github.com/naufalalamsyah453/winrust-refork/releases/latest)から `WinRust.exe` をダウンロード（Windows 10 または 11、x64）するか、[自分でビルド](#ビルド)します。
2. 管理者として実行します。署名のない exe なので SmartScreen が警告します: **詳細情報 → 実行**。
3. ウィンドウは推奨プログラムがオンの状態で開きます: バー、検索、タスク マネージャー、設定、ターミナル、WinRust Disk、フォト ビューアー、ビデオ プレーヤー。エクスプローラーはそのまま残ります。rust-explorer をシェルにしたいならオンに、要らないものはオフにして **Install** を押します。コンポーネントは正しい順に入り、1 つが失敗してもほかは止まらず、最後のページにそれぞれの結果が並びます。

UAC が別の管理者のパスワードを求めても、ユーザーごとの設定はサインイン中のユーザーに入ります。それが誰か判断できないときは、何も変えずに止まります。

**更新。** スケジュール タスク `WinRust-update` が起動時と 1 日 1 回新しいリリースを確認します。実行中のプログラムは次回の起動時に新しいバージョンに切り替わります。止めるにはタスクを無効に、手動で更新するには新しい `WinRust.exe` を実行して **Update** を押します。ログ: `%ProgramData%\plugin-launcher\install.log`。

**削除。** インストーラーの **Remove all**、または **設定 → アプリ → インストールされているアプリ → WinRust → アンインストール** で、Windows Search、タスク バー、エクスプローラー、サービスが戻ります。1 つだけなら `plugin-launcher uninstall <名前>`。タスク バーもデスクトップもなくなったら: Ctrl+Alt+Del → タスク マネージャー → 新しいタスクの実行 → `explorer.exe`、それからインストーラーを実行して Remove all を押します。

### Windows への変更点

| コンポーネント | 変更内容 |
|---|---|
| rust-search | Windows Search サービスを無効にし、SearchHost.exe をブロックし、タスク バーの検索ボックスを隠す |
| rtaskmgr | `taskmgr.exe` をこれにリダイレクト（システム ファイルはそのまま）。rs-du を入れる。スピード ページのスイッチはオプトインで、アンインストールで戻る |
| topbar | 標準のタスク バーを隠す。reshell、rs-du、任意の PowerShell プロファイル ブロック（`zoxide`、`rg`、`eza`、`bat`、なければ何もしない）を入れる |
| rust-explorer | フォルダーがこれで開く。エクスプローラーはシェルでなくなる（バーが失敗すれば戻る）。新規インストールでは、値をバックアップできる場合に InventorySvc、DoSvc と svchost の分割しきい値を調整。topbar が必要 |
| 設定、ターミナル、Disk、フォト ビューアー、ビデオ プレーヤー | 自分のファイルとスタートのショートカットだけ。ビューアーとプレーヤーは「プログラムから開く」にも登録 |
| debloat（コマンド ライン） | サービスとポリシー。元の値を保存し、アンインストールで戻す |
| purge（コマンド ライン） | **元に戻せません。** 同梱アプリを全ユーザーとイメージから削除。`purge.exe` だけなら一覧を表示するのみ |

元の値は `HKLM\SOFTWARE\plugin-launcher\<コンポーネント>` に保存されます。システム ファイルは迂回するだけで、削除はしません。

---

## 仕組み

1. **すべてのプログラムに共通の描画層。** `ui/`（`winrust-ui`）は自前です。Direct2D と DirectWrite、バーとパネルには DirectComposition、スナップ レイアウト対応の独自のウィンドウ枠、ウィンドウなしでテストできるロジックを持つウィジェット。
2. **テストできる画像。** どのウィンドウもウィンドウなしで PNG に描け（`--render`）、両テーマで全状態を回り（`--render-all`）、実際の描画経路と照合し（`--selftest`）、フレームを計測します（`--bench`）。
3. **エクスプローラーなしのシェル。** rust-explorer がシェルのときは `rs-shell` がセッションを保ちます。エクスプローラーの下でしか開かない Windows のページには、開いている間だけ通常の権限でエクスプローラーを貸し出します。
4. **起動するものは通常の権限で。** バーが昇格して動いていても、起動するものにはセッション自身のトークンを渡すので、アプリが管理者権限を受け継ぐことはありません。
5. **ポーリングではなくイベント。** バーはタイマーでウィンドウを数えるのではなくウィンドウのイベントを追い、フォルダーの変更は通知で受け取り、何も変わらなければ何も描きません。
6. **すべて元に戻せる。** 元の値は変更前に保存され、アンインストールで戻ります。バーが落ちれば reshell がタスク バーを戻します。

```mermaid
flowchart LR
  installer["WinRust.exe<br/>インストーラー · 更新 · 元に戻す"]
  subgraph shell["シェル"]
    bar["topbar<br/>バー · スタート · パネル"]
    rsshell["rs-shell<br/>セッション維持"]
    reshell["reshell<br/>ホットキー · 監視"]
    explorer["rust-explorer<br/>ファイル · デスクトップ"]
  end
  subgraph apps["アプリ"]
    term["rs-term<br/>ターミナル"]
    settings["rust-settings"]
    taskmgr["rtaskmgr"]
    search["rust-search"]
    disk["WinRust Disk"]
    photos["フォト ビューアー"]
    video["ビデオ プレーヤー"]
  end
  ui[("winrust-ui<br/>Direct2D · DirectComposition · ウィジェット")]
  installer -- "インストールし、元の値を保存" --> shell
  installer --> apps
  reshell -- "タスク バーを戻す" --> bar
  rsshell -- "デスクトップを保ち、エクスプローラーを貸す" --> explorer
  shell --> ui
  apps --> ui
```

## 数値

1 台のマシン（Windows 11、Ryzen ノート、NTFS の SSD）での計測です。桁の目安であり、厳密な実験値ではありません。

| 項目 | Windows | WinRust Refork | |
|---|---|---|---|
| C: 全体からファイルを探す（rust-search と、1 フォルダーへの `dir /s`） | 8,340 ms | 45 ms | **185 倍速い** |
| 小さなファイル 5,000 個、約 160 MB のコピー（独自のコピー機能と IFileOperation） | 16.3 秒 | 2.3 秒 | **7 倍速い** |
| 同じファイルを ZIP に圧縮（`Compress-Archive` と比較） | 48.4 秒 | 0.75 秒 | **64 倍速い** |
| 1 GB のファイル 1 個のコピー | 0.58 秒 | 0.60 秒 | 同じ |
| ファイル マネージャーの exe | 3,280 KB（explorer.exe） | 1,870 KB | 43% 小さい |
| タスク マネージャーの exe | 5,791 KB（Taskmgr.exe） | 1,718 KB | 70% 小さい |

検索は用意済みの MFT インデックス（メモリ約 50 MB）を読み、`dir` はディスクをたどります。コピーと ZIP の数値は `cargo test -p rust-explorer --release bench -- --ignored` によるものです。

---

## 開発者向け

```
src/          インストーラー（plugin-launcher.exe、リリースでは WinRust.exe）: PLUGINS 表、install/、update/、ui/
common/       winrust-common: 言語（t!/tf!）、スタイルとパレット、レジストリ、プロセス、MFT リーダー
ui/           winrust-ui: ウィンドウ ホスト、Direct2D/DirectComposition レンダラー、ウィジェット、--render/--selftest/--bench
plugins/      プログラムごとのクレート: topbar、rust-explorer、rs-shell、rust-settings、rtaskmgr-win32、winrust-disk、photoview、
              videoview、rust-term、rust-search（独自のワークスペース）、rs-du、debloat、purge
ReShell/      reshell: デスクトップのホットキーとバーの監視
scripts/      ビルド、プラグイン 1 つの更新、リリース、README の画像
```

### ビルド

Windows x64、MSVC ツールチェーンの Rust 1.100 以降。

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-all.ps1   # プラグイン -> payload\ -> target\release\plugin-launcher.exe
cargo test --workspace --release                                   # さらに: cd plugins\rust-search; cargo test --release
```

`build-plugins.ps1` はプラグインだけをビルドし、`update-plugin.ps1 <プラグイン>` は 1 つを再ビルドして入れ直し、`user-mode.ps1` は管理者なしでエクスプローラーの上にシェルの部品を動かし、`readme-shots.py` はこのページの画像を描きます。

### 実行せずにウィンドウを見る

```powershell
target\release\topbar.exe --render-panel out.png start state=picker scale=1.5
target\release\rs-term.exe --render out.png state=blocks light
target\release\rtaskmgr-win32.exe --render-all shots\        # 全状態、ダークとライト、1x と 1.5x
```

### コマンド ライン（管理者）

```
plugin-launcher list
plugin-launcher install <プラグイン>... --yes     (または `all`。--yes がなければ警告を表示するだけ)
plugin-launcher uninstall <プラグイン>
plugin-launcher rollback --yes                (すべて削除)
plugin-launcher autoupdate                    (今すぐ更新を 1 回確認)
```

プラグインの追加: `plugins/` にクレート、`payload.txt` に 1 行、元の値を先に保存する install/uninstall の組を `src/install/` に、そして `PLUGINS` に項目を 1 つ。

---

## クレジット

WinRust Refork は [Lemxy による WinRust](https://github.com/Lemxy/WinRust) のフォークです。インストーラーの土台、rust-search、ファイルのコピー機能、システム周りの作業の多くは、そのプロジェクトと[コントリビューター](CONTRIBUTORS.md)によるものです。WinRust Refork へのバグ報告やアイデアは[こちらの issues](https://github.com/naufalalamsyah453/winrust-refork/issues) へ。

## ライセンス

[MIT](LICENSE-MIT) または [Apache-2.0](LICENSE-APACHE) のいずれかを選べます。
