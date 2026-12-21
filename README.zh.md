<h1 align="center">
  <img src="assets/logo.svg" alt="WinRust Refork 标志" width="80" valign="middle"> WinRust Refork
</h1>

<p align="center">
  <img alt="Windows 10 和 11，x64" src="https://img.shields.io/badge/Windows-10%20%7C%2011%20x64-087f88?style=flat-square&logo=windows&logoColor=white&labelColor=071558">
  <img alt="用 Rust 2024 版编写" src="https://img.shields.io/badge/Rust-2024%20edition-087f88?style=flat-square&logo=rust&logoColor=white&labelColor=071558">
  <img alt="许可证：MIT 或 Apache-2.0" src="https://img.shields.io/badge/license-MIT%20%7C%20Apache--2.0-087f88?style=flat-square&labelColor=071558">
  <a href="https://github.com/naufalalamsyah453/winrust-refork/releases/latest"><img alt="最新版本" src="https://img.shields.io/github/v/release/naufalalamsyah453/winrust-refork?style=flat-square&label=release&color=087f88&labelColor=071558"></a>
  <a href="https://github.com/naufalalamsyah453/winrust-refork/releases"><img alt="所有版本的下载量" src="https://img.shields.io/github/downloads/naufalalamsyah453/winrust-refork/total?style=flat-square&color=087f88&labelColor=071558"></a>
  <a href="https://github.com/naufalalamsyah453/winrust-refork/stargazers"><img alt="GitHub 星标" src="https://img.shields.io/github/stars/naufalalamsyah453/winrust-refork?style=flat-square&color=087f88&labelColor=071558"></a>
</p>

<p align="center">
  <sub><a href="README.md">English</a> · <a href="README.ru.md">Русский</a> · <a href="README.ja.md">日本語</a> · <a href="README.pt-BR.md">Português (Brasil)</a> · 简体中文</sub>
</p>

<h2 align="center">用 Rust 重新打造你的 Windows 桌面。</h2>

<p align="center">
  任务栏、开始菜单、文件资源管理器、设置、任务管理器和 Windows 搜索，全部重做成由 GPU 绘制的小型原生程序，另外还有我们自己的终端。不用 .NET，也不用 WebView：每个窗口都在几十毫秒内打开，浅色深色都是同一套设计，安装程序改动的一切都能一键还原。
</p>

<h3 align="center"><a href="https://github.com/naufalalamsyah453/winrust-refork/releases/latest"><ins>下载 WinRust Refork</ins></a> &nbsp;·&nbsp; <a href="#安装"><ins>安装</ins></a> &nbsp;·&nbsp; <a href="#功能"><ins>浏览功能 →</ins></a></h3>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/hero-light.webp">
    <img src="docs/screenshots/hero.webp" width="960" alt="铺满屏幕的 WinRust Refork 开始菜单：顶部一排三个桌面，下面是搜索框、应用标签、带文件夹的应用网格、最近打开的文件，底部是任务栏">
  </picture>
</p>

<p align="center"><sub>本页所有图片都由程序自己在无窗口模式下用演示数据绘制（<a href="scripts/readme-shots.py">scripts/readme-shots.py</a>），并跟随你的 GitHub 主题切换。</sub></p>

> [!WARNING]
> WinRust Refork 会关闭 Windows 搜索、隐藏任务栏，还可以代替资源管理器成为外壳。exe 没有代码签名，所以 SmartScreen 会发出警告。如果已开启系统保护，安装前会创建还原点，卸载时会撤销所有改动，但请先在备用电脑或虚拟机上试用。
>
> **请只从 [GitHub Releases](https://github.com/naufalalamsyah453/winrust-refork/releases) 下载。** WinRust Refork 没有官方网站：`winrust.com` 与本项目无关。

## 功能

<table>
<tr>
<td width="50%" valign="middle">

### 全屏的开始菜单

按下 Win，开始菜单铺满屏幕：顶部是你的桌面，可以搜索应用、文件和设置，还有你自己整理的应用标签。把一个应用拖到另一个上，就成了文件夹。

[源码 →](plugins/topbar/src/ui/start_panel.rs)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/start-light.webp"><img src="docs/screenshots/start.webp" width="100%" alt="正在为名为 Craft 的标签挑选应用的开始菜单：一格格应用磁贴中勾选了八个，上方是搜索框和 Done 按钮"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### 随心的任务栏

选择 Classic、Floating 或 Dock，放在每台显示器的底部、左侧或右侧，拖动固定的按钮调整顺序。在全屏视频上，把指针停在边缘，任务栏就会滑出来。

[源码 →](plugins/topbar)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/bar-light.webp"><img src="docs/screenshots/bar.webp" width="100%" alt="浮动任务栏上方打开的任务栏设置面板：Classic、Floating、Dock 三种形状，五种强调色，浅色、深色或自动，以及语言、任务栏位置和平铺窗口等选项"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### 快速设置

Wi-Fi、蓝牙、夜间模式、声音、正在播放的媒体和电池，在任务栏上点一下就到。把磁贴拖到你想要的位置，面板会记住顺序。

[源码 →](plugins/topbar/src/ui/quick_popup.rs)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/quick-light.webp"><img src="docs/screenshots/quick.webp" width="100%" alt="任务栏右端上方的快速设置：Dark style 磁贴被拿起、拖向第二个位置，其余磁贴变暗"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### 以块呈现的终端

每条命令都以块的形式返回，附带文件夹、分支、退出码和 "Did you mean" 建议。把窗口拆分成多个窗格，在输出中查找，所有操作都能在命令面板（Ctrl+Shift+P）中找到。

[源码 →](plugins/rust-term)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/terminal-light.webp"><img src="docs/screenshots/terminal.webp" width="100%" alt="拆分为两个窗格的终端：左边是 git status、带一条警告的 cargo 构建和带 Did you mean cargo test 建议的失败命令等块，右边是在自己窗格中运行的 htop"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### 文件管理器

用标签页和预览窗格浏览，像打开文件夹一样打开 .zip，复制成千上万个小文件的速度约为资源管理器引擎的七倍。它还能绘制你的桌面。

[性能数据 →](#性能数据)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/explorer-light.webp"><img src="docs/screenshots/explorer.webp" width="100%" alt="打开图片文件夹的文件管理器，左侧是驱动器及其可用空间，右侧是所选照片的预览"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### 设置

调整分辨率、缩放和 HDR，切换声音设备，连接 Wi-Fi，配对蓝牙时先核对配对码再连接。显示设置的更改如果不确认，15 秒后会自动恢复。

[源码 →](plugins/rust-settings)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/settings-light.webp"><img src="docs/screenshots/settings.webp" width="100%" alt="设置中的蓝牙页面在配对前询问手机是否显示相同的六位数配对码，并有 Cancel 和 Codes match 按钮"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### 任务管理器

按应用分组查看进程的 CPU、内存、磁盘、网络和 GPU，一次结束整个进程树，还能找出哪个启动项拖慢了开机、拖慢了多久。按 Ctrl+Shift+Esc 打开。

[源码 →](plugins/rtaskmgr-win32)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/taskmgr-light.webp"><img src="docs/screenshots/taskmgr.webp" width="100%" alt="任务管理器的进程页面：按应用分组的 CPU、内存、磁盘、网络和 GPU 占用，列表上方有一条关于未签名进程的警告"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### 加速

切换到游戏或工作模式，用不到的后台服务就会停止，切换回来时再重新启动。每项调整都需要你主动开启，卸载时全部撤销。

[对 Windows 的更改 →](#对-windows-的更改)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/taskmgr-speed-light.webp"><img src="docs/screenshots/taskmgr-speed.webp" width="100%" alt="任务管理器的加速页面：Normal、Game、Work 三个模式，带 Clear cache 按钮的内存条，以及每项都有开关的调整列表"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### 截图与录屏

按 Win+Shift+S 截取区域、窗口或整个屏幕，按 Win+Shift+R 录制为 MP4，可以选择同时录下麦克风。选择框永远不会出现在录像里。

[源码 →](plugins/topbar/src/snip.rs)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/capture-light.webp"><img src="docs/screenshots/capture.webp" width="100%" alt="变暗桌面上的截图选择器：选中的区域及其尺寸，顶部有 Region、Window、Full screen 选项，选区旁有 Copy 和 Done"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### WinRust Disk

用矩形地图看清是什么占满了磁盘，几秒内直接从 NTFS 主文件表读取，然后删除不需要的东西。系统文件夹会被拒绝删除。

[源码 →](plugins/winrust-disk)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/disk-light.webp"><img src="docs/screenshots/disk.webp" width="100%" alt="WinRust Disk 把 C 盘显示为按类型着色的文件夹树状图，右侧一栏是总计和最大的文件夹"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### 照片查看器

大约 47 毫秒打开一张图片：窗口还在创建时图片就已开始解码。浏览缩略图条，查看详细信息，一键设为壁纸。

[源码 →](plugins/photoview)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/photos-light.webp"><img src="docs/screenshots/photos.webp" width="100%" alt="显示一张发光抽象壁纸的照片查看器，下方是缩略图条，右侧是尺寸、颜色和 Set as wallpaper 按钮"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### 视频播放器

基于 Windows 自带解码器的小巧播放器：拖动进度时的预览、字幕、倍速、以文件夹为播放队列、迷你播放器。HEVC 和 AV1 需要 Store 中的扩展；可选的 mpv 引擎在计划中。

[源码 →](plugins/videoview)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/video-light.webp"><img src="docs/screenshots/video.webp" width="100%" alt="暂停中的视频播放器：带字幕的极光画面，下方是按章节分段的进度条和按钮，右侧是文件夹中五个视频的播放队列"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### 可以撤销的安装程序

打开你想要的程序，每个都有实时预览，支持五种语言。Remove all 会让 Windows 恢复原样，所有保存的值都会还原。

[安装 →](#安装)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/installer-light.webp"><img src="docs/screenshots/installer.webp" width="100%" alt="安装程序：左侧是带开关的程序列表，右侧是文件管理器的预览，底部是 Remove all、Update 和 Install 按钮"></picture>
</td>
</tr>
</table>

**还包括：**

- **毫秒级搜索**：Alt+Space 直接从主文件表搜索所有 NTFS 驱动器，并通过更改日志保持最新。
- **通知与日历**：日历上方的通知中心，显示 WinRust 自己的通知和托盘图标的气泡提示，并有免打扰模式。
- **窗口触手可及**：任务视图把每个窗口显示为实时画面，Alt+Tab，任务栏按钮上的跳转列表和预览，Win+X，Win+1..9，资源管理器不是外壳时还有 Win+V 剪贴板历史。
- **我们自己的快捷键**：Ctrl+Alt+T 打开终端（文件管理器里的"在终端中打开"也一样），Ctrl+Alt+W 平铺打开的窗口。
- **你的外观**：浅色、深色或自动，五种强调色或任意颜色，任务栏的不透明度和大小，自动隐藏，保存整套外观的模板，动画完整、减弱或关闭，五种语言即时切换。
- **签名更新**：计划任务检查本仓库的发布版本，验证 ed25519 签名的清单和每个文件的 SHA-256，绝不安装更旧的版本。
- **不需要资源管理器的外壳**：rs-shell 维持会话（桌面、自启动、登录），reshell 让 Win+D、Win+E 和 Win+I 照常工作，并在任务栏崩溃时恢复系统任务栏。
- **清理工具**：rs-du 清理缓存并隔离 30 天；在命令行中，debloat 关闭遥测、Copilot、Recall 和广告（可撤销），purge 删除预装的 Store 应用（不可撤销，会先列出）。
- **即将推出**：我们自己的虚拟桌面，正在开发中。

---

## 安装

1. 从[最新版本](https://github.com/naufalalamsyah453/winrust-refork/releases/latest)下载 `WinRust.exe`（Windows 10 或 11，x64），或[自行构建](#构建)。
2. 以管理员身份运行。SmartScreen 会提示 exe 未签名：**更多信息 → 仍要运行**。
3. 窗口打开时已开启推荐的程序：任务栏、搜索、任务管理器、设置、终端、WinRust Disk、照片查看器和视频播放器，资源管理器保持不变。想让 rust-explorer 成为外壳就打开它，关掉不需要的，然后按 **Install**。组件按正确顺序安装；某个失败不会影响其他组件，最后一页列出每个组件的结果。

如果 UAC 要求输入其他管理员的密码，你的个人设置仍会写给当前登录的用户；如果安装程序无法确定是谁，它会在改动任何内容之前停止。

**更新。** 计划任务 `WinRust-update` 在开机时和每天一次检查新版本。正在运行的程序会在下次启动时切换到新版本。要关闭更新，禁用该任务；要手动更新，运行更新的 `WinRust.exe` 并按 **Update**。日志：`%ProgramData%\plugin-launcher\install.log`。

**卸载。** 在安装程序中按 **Remove all**，或在 **设置 → 应用 → 已安装的应用 → WinRust → 卸载**，即可恢复 Windows 搜索、任务栏、资源管理器和各项服务。卸载单个组件：`plugin-launcher uninstall <名称>`。没有任务栏也没有桌面了？按 Ctrl+Alt+Del → 任务管理器 → 运行新任务 → `explorer.exe`，然后运行安装程序并按 Remove all。

### 对 Windows 的更改

| 组件 | 更改 |
|---|---|
| rust-search | 关闭 Windows Search 服务，阻止 SearchHost.exe，隐藏任务栏的搜索框 |
| rtaskmgr | `taskmgr.exe` 被重定向到它（系统文件不变）；安装 rs-du；加速页面的开关需主动开启，卸载时撤销 |
| topbar | 隐藏系统任务栏；安装 reshell、rs-du 和可选的 PowerShell 配置文件片段（`zoxide`、`rg`、`eza`、`bat`，缺少时不起作用） |
| rust-explorer | 文件夹在它里面打开；资源管理器不再是外壳（任务栏出错时会恢复）；全新安装时，在能备份原值的前提下调整 InventorySvc、DoSvc 和 svchost 拆分阈值。需要 topbar |
| 设置、终端、Disk、照片查看器、视频播放器 | 只有自己的文件和一个开始菜单快捷方式，照片查看器和视频播放器各有一个"打开方式"条目 |
| debloat（命令行） | 服务和策略；旧值会保存，卸载时恢复 |
| purge（命令行） | **不可撤销。** 为所有用户并从系统映像中删除预装应用；单独运行 `purge.exe` 只会列出 |

原始值保存在 `HKLM\SOFTWARE\plugin-launcher\<组件>`；系统文件只会被绕过，从不删除。

---

## 架构设计

1. **所有程序共用一层绘制。** `ui/`（`winrust-ui`）是我们自己的：Direct2D 和 DirectWrite，任务栏及其面板用 DirectComposition，带贴靠布局的窗口边框，以及逻辑可以脱离窗口测试的控件。
2. **可测试的画面。** 每个窗口都能不开窗口就把自己画成 PNG（`--render`），在两种主题下走遍所有状态（`--render-all`），与真实绘制路径对照（`--selftest`），并测量帧时间（`--bench`）。
3. **不需要资源管理器的外壳。** rust-explorer 作为外壳时，由 `rs-shell` 维持会话。只能在资源管理器下打开的 Windows 页面，会在打开期间借用资源管理器，并使用你的普通权限。
4. **启动的程序使用普通权限。** 任务栏可以以提升权限运行，但它启动的程序拿到的是会话自己的令牌，你的应用永远不会继承管理员权限。
5. **事件驱动，而非轮询。** 任务栏跟踪窗口事件而不是定时枚举窗口，文件夹的变化通过通知获得，没有变化时什么也不绘制。
6. **一切都能撤销。** 每个原始值在修改前保存，卸载时恢复；任务栏崩溃时，reshell 会恢复系统任务栏。

```mermaid
flowchart LR
  installer["WinRust.exe<br/>安装 · 更新 · 撤销"]
  subgraph shell["外壳"]
    bar["topbar<br/>任务栏 · 开始 · 面板"]
    rsshell["rs-shell<br/>维持会话"]
    reshell["reshell<br/>快捷键 · 看门狗"]
    explorer["rust-explorer<br/>文件 · 桌面"]
  end
  subgraph apps["应用"]
    term["rs-term<br/>终端"]
    settings["rust-settings"]
    taskmgr["rtaskmgr"]
    search["rust-search"]
    disk["WinRust Disk"]
    photos["照片查看器"]
    video["视频播放器"]
  end
  ui[("winrust-ui<br/>Direct2D · DirectComposition · 控件")]
  installer -- "安装并保存原始值" --> shell
  installer --> apps
  reshell -- "恢复系统任务栏" --> bar
  rsshell -- "维持桌面，借用资源管理器" --> explorer
  shell --> ui
  apps --> ui
```

## 性能数据

一台机器（Windows 11，Ryzen 笔记本，NTFS SSD）；只代表数量级，不是实验室结果。

| 项目 | Windows | WinRust Refork | |
|---|---|---|---|
| 在整个 C: 中查找文件（rust-search 对比在一个文件夹上运行 `dir /s`） | 8,340 ms | 45 ms | **快 185 倍** |
| 复制 5,000 个小文件，约 160 MB（自研复制器对比 IFileOperation） | 16.3 s | 2.3 s | **快 7 倍** |
| 把同样的文件打包成 ZIP（对比 `Compress-Archive`） | 48.4 s | 0.75 s | **快 64 倍** |
| 复制一个 1 GB 的文件 | 0.58 s | 0.60 s | 相同 |
| 文件管理器 exe | 3,280 KB（explorer.exe） | 1,870 KB | 小 43% |
| 任务管理器 exe | 5,791 KB（Taskmgr.exe） | 1,718 KB | 小 70% |

搜索读取现成的 MFT 索引（约 50 MB 内存），而 `dir` 要遍历磁盘。复制和 ZIP 的数据来自 `cargo test -p rust-explorer --release bench -- --ignored`。

---

## 开发者指南

```
src/          安装程序（plugin-launcher.exe，发布为 WinRust.exe）：PLUGINS 表、install/、update/、ui/
common/       winrust-common：语言（t!/tf!）、样式与配色、注册表、进程、MFT 读取
ui/           winrust-ui：窗口宿主、Direct2D/DirectComposition 渲染器、控件、--render/--selftest/--bench
plugins/      每个程序一个 crate：topbar、rust-explorer、rs-shell、rust-settings、rtaskmgr-win32、winrust-disk、photoview、
              videoview、rust-term、rust-search（独立 workspace）、rs-du、debloat、purge
ReShell/      reshell：桌面快捷键和任务栏看门狗
scripts/      构建、更新单个插件、发布、README 图片
```

### 构建

Windows x64，带 MSVC 工具链的 Rust 1.100+。

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-all.ps1   # 插件 -> payload\ -> target\release\plugin-launcher.exe
cargo test --workspace --release                                   # 以及：cd plugins\rust-search; cargo test --release
```

`build-plugins.ps1` 只构建插件，`update-plugin.ps1 <插件>` 重新构建并重装一个插件，`user-mode.ps1` 无需管理员权限在资源管理器之上运行外壳组件，`readme-shots.py` 绘制本页图片。

### 不运行即可查看窗口

```powershell
target\release\topbar.exe --render-panel out.png start state=picker scale=1.5
target\release\rs-term.exe --render out.png state=blocks light
target\release\rtaskmgr-win32.exe --render-all shots\        # 所有状态，深色和浅色，1x 和 1.5x
```

### 命令行（管理员）

```
plugin-launcher list
plugin-launcher install <插件>... --yes     (或 `all`；不加 --yes 只打印警告)
plugin-launcher uninstall <插件>
plugin-launcher rollback --yes                (全部移除)
plugin-launcher autoupdate                    (立即检查一次更新)
```

添加插件：在 `plugins/` 中新建 crate，在 `payload.txt` 中加一行，在 `src/install/` 中写一对先保存原始值的 install/uninstall，并在 `PLUGINS` 中加一项。

---

## 致谢

WinRust Refork 是 [Lemxy 的 WinRust](https://github.com/Lemxy/WinRust) 的分支。安装程序的基础、rust-search、文件复制器以及大部分系统层面的工作来自该项目及其[贡献者](CONTRIBUTORS.md)。WinRust Refork 的问题和想法请提交到[我们的 issues](https://github.com/naufalalamsyah453/winrust-refork/issues)。

## 许可证

可任选 [MIT](LICENSE-MIT) 或 [Apache-2.0](LICENSE-APACHE)。
