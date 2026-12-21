<h1 align="center">
  <img src="assets/logo.svg" alt="Логотип WinRust REfork" width="80" valign="middle"> WinRust REfork
</h1>

<p align="center">
  <img alt="Windows 10 и 11, x64" src="https://img.shields.io/badge/Windows-10%20%7C%2011%20x64-087f88?style=flat-square&logo=windows&logoColor=white&labelColor=071558">
  <img alt="Написано на Rust, редакция 2024" src="https://img.shields.io/badge/Rust-2024%20edition-087f88?style=flat-square&logo=rust&logoColor=white&labelColor=071558">
  <img alt="Лицензия MIT или Apache-2.0" src="https://img.shields.io/badge/license-MIT%20%7C%20Apache--2.0-087f88?style=flat-square&labelColor=071558">
  <a href="https://github.com/naufalalamsyah453/winrust-refork/releases/latest"><img alt="Последний релиз" src="https://img.shields.io/github/v/release/naufalalamsyah453/winrust-refork?style=flat-square&label=release&color=087f88&labelColor=071558"></a>
  <a href="https://github.com/naufalalamsyah453/winrust-refork/releases"><img alt="Скачивания всех релизов" src="https://img.shields.io/github/downloads/naufalalamsyah453/winrust-refork/total?style=flat-square&color=087f88&labelColor=071558"></a>
  <a href="https://github.com/naufalalamsyah453/winrust-refork/stargazers"><img alt="Звёзды на GitHub" src="https://img.shields.io/github/stars/naufalalamsyah453/winrust-refork?style=flat-square&color=087f88&labelColor=071558"></a>
</p>

<p align="center">
  <sub><a href="README.md">English</a> · Русский · <a href="README.ja.md">日本語</a> · <a href="README.pt-BR.md">Português (Brasil)</a> · <a href="README.zh.md">简体中文</a></sub>
</p>

<h2 align="center">Рабочий стол Windows, заново собранный на Rust.</h2>

<p align="center">
  Панель задач, «Пуск», Проводник, Параметры, Диспетчер задач и поиск Windows — заново, в виде маленьких нативных программ, которые рисует видеокарта, и в придачу свой терминал. Никакого .NET и WebView: любое окно открывается за десятки миллисекунд, у всех один дизайн, светлый или тёмный, а всё, что изменил установщик, возвращается одной кнопкой.
</p>

<h3 align="center"><a href="https://github.com/naufalalamsyah453/winrust-refork/releases/latest"><ins>Скачать WinRust REfork</ins></a> &nbsp;·&nbsp; <a href="#установка"><ins>Установка</ins></a> &nbsp;·&nbsp; <a href="#возможности"><ins>Обзор →</ins></a></h3>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/hero-light.webp">
    <img src="docs/screenshots/hero.webp" width="960" alt="«Пуск» WinRust REfork на весь экран: сверху три рабочих стола, под ними поле поиска, вкладки приложений, сетка приложений с папками, недавние файлы и панель внизу">
  </picture>
</p>

<p align="center"><sub>Все картинки на этой странице нарисованы самими программами, без окна, по их демо-данным (<a href="scripts/readme-shots.py">scripts/readme-shots.py</a>), и подстраиваются под тему GitHub.</sub></p>

> [!WARNING]
> WinRust REfork отключает поиск Windows, прячет панель задач и может заменить Проводник в роли оболочки. Exe не подписан, поэтому SmartScreen будет предупреждать. Перед установкой создаётся точка восстановления, если включена защита системы, а при удалении всё откатывается, но сначала попробуйте на запасном компьютере или в виртуальной машине.
>
> **Скачивайте только из [GitHub Releases](https://github.com/naufalalamsyah453/winrust-refork/releases).** Сайта у WinRust REfork нет: `winrust.com` не наш.

## Возможности

<table>
<tr>
<td width="50%" valign="middle">

### «Пуск» на весь экран

Нажмите Win — и «Пуск» займёт экран: сверху ваши рабочие столы, поиск по приложениям, файлам и параметрам, вкладки приложений, которые вы собираете сами. Бросьте одно приложение на другое — получится папка.

[Код →](plugins/topbar/src/ui/start_panel.rs)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/start-light.webp"><img src="docs/screenshots/start.webp" width="100%" alt="«Пуск», где выбираются приложения для вкладки Craft: сетка плиток, восемь из них отмечены, сверху поле поиска и кнопка Done"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Панель под себя

Классическая, плавающая или док; снизу, слева или справа, на каждом мониторе; закреплённые кнопки переставляются перетаскиванием. Над видео на весь экран задержите указатель у края — и панель выедет.

[Код →](plugins/topbar)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/bar-light.webp"><img src="docs/screenshots/bar.webp" width="100%" alt="Настройки панели над плавающей панелью: формы Classic, Floating и Dock, пять акцентных цветов, светлая, тёмная или авто тема, строки языка, положения панели и раскладки окон"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Быстрые настройки

Wi-Fi, Bluetooth, ночной свет, звук, то, что сейчас играет, и батарея — в одном клике на панели. Перетащите плитку туда, где ей удобнее, и панель запомнит порядок.

[Код →](plugins/topbar/src/ui/quick_popup.rs)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/quick-light.webp"><img src="docs/screenshots/quick.webp" width="100%" alt="Быстрые настройки над правым краем панели: плитку Dark style подняли и несут ко второму месту, остальные плитки притушены"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Терминал из блоков

Каждая команда возвращается блоком: папка, ветка, код выхода и подсказка «Did you mean». Делите окно на панели, ищите по выводу, а любое действие найдётся в палитре команд (Ctrl+Shift+P).

[Код →](plugins/rust-term)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/terminal-light.webp"><img src="docs/screenshots/terminal.webp" width="100%" alt="Терминал, разделённый на две панели: слева блоки git status, сборки cargo с одним предупреждением и неудачной команды с подсказкой Did you mean cargo test, справа htop в своей панели"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Файловый менеджер

Вкладки и панель предпросмотра, .zip открывается как папка, а тысячи мелких файлов копируются примерно в семь раз быстрее, чем движком Проводника. Умеет рисовать и рабочий стол.

[Цифры →](#цифры)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/explorer-light.webp"><img src="docs/screenshots/explorer.webp" width="100%" alt="Файловый менеджер в папке «Изображения»: слева диски со свободным местом, справа предпросмотр выбранной фотографии"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Параметры

Разрешение, масштаб и HDR, выбор звукового устройства, Wi-Fi и сопряжение Bluetooth, где код сверяется до подключения. Новый режим экрана сам откатится через 15 секунд, если вы его не подтвердите.

[Код →](plugins/rust-settings)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/settings-light.webp"><img src="docs/screenshots/settings.webp" width="100%" alt="Страница Bluetooth в Параметрах спрашивает, показывает ли телефон тот же шестизначный код, с кнопками Cancel и Codes match"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Диспетчер задач

Процессы, сгруппированные по приложениям, с ЦП, памятью, диском, сетью и GPU, завершение целого дерева и ответ на вопрос, какая программа автозапуска и насколько замедлила загрузку. Открывается по Ctrl+Shift+Esc.

[Код →](plugins/rtaskmgr-win32)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/taskmgr-light.webp"><img src="docs/screenshots/taskmgr.webp" width="100%" alt="Страница «Процессы» Диспетчера задач: приложения с их нагрузкой на ЦП, память, диск, сеть и GPU, над списком предупреждение о неподписанном процессе"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Скорость

Включите профиль «Игра» или «Работа» — лишние фоновые службы остановятся, а при возврате запустятся снова. Каждая настройка включается только вами и откатывается при удалении.

[Что меняется →](#что-меняется-в-windows)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/taskmgr-speed-light.webp"><img src="docs/screenshots/taskmgr-speed.webp" width="100%" alt="Страница «Скорость» Диспетчера задач: профили Normal, Game и Work, полоса памяти с кнопкой Clear cache и список настроек, у каждой свой переключатель"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Снимки и запись экрана

Win+Shift+S — снимок области, окна или всего экрана, Win+Shift+R — запись в MP4, при желании с микрофоном. Сама рамка выбора в запись никогда не попадает.

[Код →](plugins/topbar/src/snip.rs)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/capture-light.webp"><img src="docs/screenshots/capture.webp" width="100%" alt="Выбор области для снимка над притушенным рабочим столом: выделенная область с размером, сверху варианты Region, Window и Full screen, рядом кнопки Copy и Done"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### WinRust Disk

Увидьте, чем занят диск, на карте из прямоугольников: она читается прямо из главной таблицы NTFS за секунды. Ненужное можно удалить, системные папки программа не тронет.

[Код →](plugins/winrust-disk)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/disk-light.webp"><img src="docs/screenshots/disk.webp" width="100%" alt="WinRust Disk показывает диск C в виде карты папок, раскрашенных по типу, справа итоги диска и самые большие папки"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Просмотр фото

Картинка открывается примерно за 47 миллисекунд: она декодируется, пока окно ещё создаётся. Лента миниатюр, сведения о файле и «Сделать обоями».

[Код →](plugins/photoview)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/photos-light.webp"><img src="docs/screenshots/photos.webp" width="100%" alt="Просмотр фото с яркими абстрактными обоями, под ними лента миниатюр, справа размер, цвета и кнопка Set as wallpaper"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Видеоплеер

Небольшой плеер на кодеках самой Windows: превью при перемотке, субтитры, скорость, очередь из папки, мини-плеер. Для HEVC и AV1 нужны расширения из Store; необязательный движок mpv в планах.

[Код →](plugins/videoview)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/video-light.webp"><img src="docs/screenshots/video.webp" width="100%" alt="Видеоплеер на паузе: северное сияние с субтитром, под ним полоса перемотки по главам и кнопки, справа очередь из пяти видео папки"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Установщик с откатом

Включите нужные программы — у каждой живой предпросмотр, — на одном из пяти языков. «Удалить всё» возвращает Windows как было, со всеми сохранёнными значениями.

[Установка →](#установка)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/installer-light.webp"><img src="docs/screenshots/installer.webp" width="100%" alt="Установщик: слева список программ с переключателями, справа предпросмотр файлового менеджера, внизу кнопки Remove all, Update и Install"></picture>
</td>
</tr>
</table>

**Ещё в комплекте:**

- **Поиск за миллисекунды**: Alt+Space ищет по всем дискам NTFS прямо в главной таблице файлов, а журнал изменений держит индекс свежим.
- **Уведомления и календарь**: центр уведомлений над календарём для уведомлений самого WinRust и всплывающих сообщений значков в трее, с режимом «Не беспокоить».
- **Окна под рукой**: «Представление задач», где каждое окно — живая картинка, Alt+Tab, списки переходов и превью на кнопках панели, Win+X, Win+1..9 и журнал буфера обмена по Win+V, когда Проводник не оболочка.
- **Свои сочетания**: Ctrl+Alt+T открывает Терминал (как и «Открыть в Терминале» в файловом менеджере), Ctrl+Alt+W раскладывает открытые окна.
- **Свой вид**: светлая, тёмная или авто тема, пять акцентов или любой цвет, прозрачность и размер панели, автоскрытие, шаблоны, которые сохраняют весь вид, анимации полные, умеренные или выключенные, пять языков с переключением на лету.
- **Подписанные обновления**: задача планировщика проверяет релизы этого репозитория, сверяет манифест с подписью ed25519 и SHA-256 каждого файла и никогда не ставит сборку старее установленной.
- **Оболочка без Проводника**: rs-shell держит сеанс (рабочий стол, автозапуск, вход), а reshell сохраняет Win+D, Win+E и Win+I и возвращает панель задач, если панель вдруг упадёт.
- **Уборка**: rs-du чистит кэши с 30-дневным карантином; из командной строки debloat выключает телеметрию, Copilot, Recall и рекламу (обратимо), а purge удаляет встроенные приложения Store (необратимо, сначала показывает список).
- **Скоро**: собственные виртуальные рабочие столы.

---

## Установка

1. Скачайте `WinRust.exe` из [последнего релиза](https://github.com/naufalalamsyah453/winrust-refork/releases/latest) (Windows 10 или 11, x64) или [соберите сами](#сборка).
2. Запустите от имени администратора. SmartScreen предупредит о неподписанном exe: **Подробнее → Выполнить в любом случае**.
3. Окно откроется с уже включёнными рекомендуемыми программами: панель, поиск, Диспетчер задач, Параметры, Терминал, WinRust Disk, просмотр фото и видеоплеер; Проводник остаётся на месте. Включите rust-explorer, если хотите сделать его оболочкой, выключите лишнее и нажмите **Install**. Компоненты ставятся в правильном порядке; если один не встал, остальные всё равно ставятся, а последняя страница показывает результат по каждому.

Если UAC спросит пароль другого администратора, ваши настройки всё равно уйдут тому, кто вошёл в систему; если установщик не может понять, кто это, он останавливается, ничего не изменив.

**Обновления.** Задача планировщика `WinRust-update` проверяет новый релиз при загрузке и раз в день. Работающая программа переходит на новую версию при следующем запуске. Чтобы выключить, отключите задачу; чтобы обновить вручную, запустите более новый `WinRust.exe` и нажмите **Update**. Журнал: `%ProgramData%\plugin-launcher\install.log`.

**Удаление.** **«Удалить всё»** в установщике или **Параметры → Приложения → Установленные приложения → WinRust → Удалить** возвращают поиск Windows, панель задач, Проводник и службы. Один компонент: `plugin-launcher uninstall <имя>`. Остались без панели задач или рабочего стола? Ctrl+Alt+Del → Диспетчер задач → Запустить новую задачу → `explorer.exe`, затем запустите установщик и нажмите «Удалить всё».

### Что меняется в Windows

| Компонент | Изменения |
|---|---|
| rust-search | Отключает службу Windows Search, блокирует SearchHost.exe, прячет поле поиска на панели задач |
| rtaskmgr | `taskmgr.exe` перенаправляется на него (системный файл не трогается); ставит rs-du; переключатели страницы «Скорость» включаются только вручную и откатываются при удалении |
| topbar | Прячет стандартную панель задач; ставит reshell, rs-du и необязательный блок в профиль PowerShell (`zoxide`, `rg`, `eza`, `bat`; ничего не делает, если их нет) |
| rust-explorer | Папки открываются в нём; Проводник перестаёт быть оболочкой (и возвращается, если панель упала); при новой установке подстраивает InventorySvc, DoSvc и порог разделения svchost, если их значения удаётся сохранить. Требует topbar |
| Параметры, Терминал, Disk, просмотр фото, видеоплеер | Только свои файлы и ярлык в «Пуске», у просмотрщика и плеера ещё пункт в «Открыть с помощью» |
| debloat (командная строка) | Службы и политики; старые значения сохраняются и возвращаются при удалении |
| purge (командная строка) | **Необратимо.** Удаляет встроенные приложения у всех пользователей и из образа; `purge.exe` без ключей только показывает список |

Исходные значения хранятся в `HKLM\SOFTWARE\plugin-launcher\<компонент>`; системные файлы обходятся стороной и никогда не удаляются.

---

## Как это устроено

1. **Один слой рисования для всех программ.** `ui/` (`winrust-ui`) — наш: Direct2D и DirectWrite, DirectComposition для панели и её окон, своя рамка окна с макетами Snap и виджеты, логика которых проверяется без окна.
2. **Картинки, которые можно проверить.** Любое окно рисует себя в PNG без окна (`--render`), проходит все свои состояния в обеих темах (`--render-all`), сверяет себя с живым путём (`--selftest`) и замеряет кадры (`--bench`).
3. **Оболочка без Проводника.** Когда оболочка — rust-explorer, сеанс держит `rs-shell`. Страницам Windows, которые открываются только при Проводнике, его одалживают на время, с вашими обычными правами.
4. **Обычные права для запускаемого.** Панель может работать с повышенными правами, но всё, что она запускает, получает токен сеанса: ваши программы никогда не наследуют права администратора.
5. **События, а не опрос.** Панель следит за событиями окон, а не перебирает их по таймеру, об изменениях в папках узнаёт из уведомлений, и пока ничего не меняется, ничего не рисуется.
6. **Всё можно откатить.** Каждое исходное значение сохраняется до изменения и возвращается при удалении; если панель упадёт, reshell вернёт панель задач.

```mermaid
flowchart LR
  installer["WinRust.exe<br/>установщик · обновления · откат"]
  subgraph shell["Оболочка"]
    bar["topbar<br/>панель · Пуск · окна"]
    rsshell["rs-shell<br/>держит сеанс"]
    reshell["reshell<br/>горячие клавиши · сторож"]
    explorer["rust-explorer<br/>файлы · рабочий стол"]
  end
  subgraph apps["Приложения"]
    term["rs-term<br/>Терминал"]
    settings["rust-settings"]
    taskmgr["rtaskmgr"]
    search["rust-search"]
    disk["WinRust Disk"]
    photos["Просмотр фото"]
    video["Видеоплеер"]
  end
  ui[("winrust-ui<br/>Direct2D · DirectComposition · виджеты")]
  installer -- "ставит, сохраняет исходное" --> shell
  installer --> apps
  reshell -- "возвращает панель задач" --> bar
  rsshell -- "держит рабочий стол, одалживает Проводник" --> explorer
  shell --> ui
  apps --> ui
```

## Цифры

Один компьютер (Windows 11, ноутбук на Ryzen, NTFS на SSD); порядок величин, а не лабораторные замеры.

| Что | Windows | WinRust REfork | |
|---|---|---|---|
| Найти файл на всём C: (rust-search против `dir /s` по одной папке) | 8 340 мс | 45 мс | **в 185 раз быстрее** |
| Скопировать 5 000 мелких файлов, ~160 МБ (свой копировщик против IFileOperation) | 16,3 с | 2,3 с | **в 7 раз быстрее** |
| Упаковать те же файлы в ZIP (против `Compress-Archive`) | 48,4 с | 0,75 с | **в 64 раза быстрее** |
| Скопировать один файл на 1 ГБ | 0,58 с | 0,60 с | одинаково |
| Exe файлового менеджера | 3 280 КБ (explorer.exe) | 1 870 КБ | на 43% меньше |
| Exe Диспетчера задач | 5 791 КБ (Taskmgr.exe) | 1 718 КБ | на 70% меньше |

Поиск читает готовый индекс MFT (около 50 МБ памяти), а `dir` обходит диск. Цифры копирования и ZIP — из `cargo test -p rust-explorer --release bench -- --ignored`.

---

## Разработчикам

```
src/          установщик (plugin-launcher.exe, в релизе WinRust.exe): таблица PLUGINS, install/, update/, ui/
common/       winrust-common: языки (t!/tf!), стили и палитры, реестр, процессы, чтение MFT
ui/           winrust-ui: хост окна, рендерер Direct2D/DirectComposition, виджеты, --render/--selftest/--bench
plugins/      по крейту на программу: topbar, rust-explorer, rs-shell, rust-settings, rtaskmgr-win32, winrust-disk, photoview,
              videoview, rust-term, rust-search (свой workspace), rs-du, debloat, purge
ReShell/      reshell: горячие клавиши рабочего стола и сторож панели
scripts/      сборка, обновление одного плагина, релиз, картинки для README
```

### Сборка

Windows x64, Rust 1.100+ с тулчейном MSVC.

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-all.ps1   # плагины -> payload\ -> target\release\plugin-launcher.exe
cargo test --workspace --release                                   # и: cd plugins\rust-search; cargo test --release
```

`build-plugins.ps1` собирает только плагины, `update-plugin.ps1 <плагин>` пересобирает и переустанавливает один, `user-mode.ps1` запускает части оболочки поверх Проводника без прав администратора, `readme-shots.py` рисует картинки этой страницы.

### Посмотреть окно, не запуская его

```powershell
target\release\topbar.exe --render-panel out.png start state=picker scale=1.5
target\release\rs-term.exe --render out.png state=blocks light
target\release\rtaskmgr-win32.exe --render-all shots\        # все состояния, тёмные и светлые, 1x и 1.5x
```

### Командная строка (администратор)

```
plugin-launcher list
plugin-launcher install <плагин>... --yes     (или `all`; без --yes только выводит предупреждения)
plugin-launcher uninstall <плагин>
plugin-launcher rollback --yes                (удалить всё)
plugin-launcher autoupdate                    (одна проверка обновлений сейчас)
```

Новый плагин: крейт в `plugins/`, строка в `payload.txt`, пара install/uninstall в `src/install/`, которая сначала сохраняет исходные значения, и запись в `PLUGINS`.

---

## Благодарности

WinRust REfork — форк [WinRust от Lemxy](https://github.com/Lemxy/WinRust). Основа установщика, rust-search, копировщик файлов и большая часть системной работы пришли из этого проекта и от его [участников](CONTRIBUTORS.md). Ошибки и идеи для WinRust REfork — в [наши issues](https://github.com/naufalalamsyah453/winrust-refork/issues).

## Лицензия

На ваш выбор: [MIT](LICENSE-MIT) или [Apache-2.0](LICENSE-APACHE).
