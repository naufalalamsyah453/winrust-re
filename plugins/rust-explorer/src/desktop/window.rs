//! The desktop's window (`--desktop`): its icon list (a list view over the wallpaper), the keys, the menus, renames and drags.

use super::*;

pub(crate) static LABEL_OLD: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0); // the rename box (only one exists at a time)

/// The desktop's list: the folder it shows and its rows.
pub(crate) struct State { pub(crate) list: HWND, pub(crate) dir: PathBuf, pub(crate) rows: Vec<Row> }
thread_local! {
    pub(crate) static ST: RefCell<State> = const { RefCell::new(State { list: 0 as _, dir: PathBuf::new(), rows: vec![] }) };
}

pub(crate) const WM_WALL: u32 = WM_APP + 8; // desktop: rs-shell made the new wallpaper BMP, paint it
pub(crate) const WM_DESKWATCH: u32 = WM_APP + 30; // desktop: the watcher saw a change in a folder it lists
pub(crate) const WM_BIN: u32 = WM_APP + 31; // desktop: the Recycle Bin's state (empty or full) was found

pub(crate) const MENU_ZIP: u32 = 0x9001;
pub(crate) const MENU_EXTRACT: u32 = 0x9002;
pub(crate) const MENU_PIN: u32 = 0x9003;
pub(crate) const MENU_RENAME: u32 = 0x9004;
pub(crate) const MENU_OPEN: u32 = 0x9005;
pub(crate) const MENU_RUNAS: u32 = 0x9006;
pub(crate) const MENU_COPY_PATH: u32 = 0x9007;
pub(crate) const MENU_PROPS: u32 = 0x9008;
pub(crate) const MENU_DELETE: u32 = 0x9009;

/// True while the window shows the inside of a .zip: read-only, its rows are no files on disk.
pub(crate) fn in_zip() -> bool { zipx::split_zip(&cur_dir()).is_some() }

/// Enter / double click on a row.
pub(crate) unsafe fn activate(h: HWND, p: PathBuf, is_dir: bool) {
    if recycle::is_bin(&p) { open_bin(); }
    else if is_dir && desk() { let _ = std::process::Command::new(env::current_exe().unwrap_or_default()).arg(p).spawn(); }
    else if is_dir || (look_zip(&p) && p.is_file()) { load(h, p) } // a zip opens like a folder; "Extract here" is in its menu
    else if DOUBLE_START.with_borrow_mut(|g| {
        // a second Enter or double click on the icon while the shell is still starting it starts nothing more
        let now = winrust_ui::anim::now_ms();
        let go = g.begin(&p, now);
        g.done(&p, now);
        go
    }) { open_file(h, p, 0) }
}

thread_local! {
    /// The file the desktop started last: asking again within a moment does not start it twice.
    static DOUBLE_START: RefCell<crate::gate::Gate> = RefCell::new(crate::gate::Gate::default());
    /// How many menus of ours are open (their message loops run the window's timers and posts): the list is not rebuilt under one.
    static MENUS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// What a failed rename has to say, shown once the edit box is gone (see `WM_APP`).
    static RENAME_ERR: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Marks a menu of ours as open for as long as it lives.
struct MenuOpen;

impl MenuOpen {
    fn new() -> MenuOpen { MENUS.set(MENUS.get() + 1); MenuOpen }
}

impl Drop for MenuOpen {
    fn drop(&mut self) { MENUS.set(MENUS.get().saturating_sub(1)); }
}

/// A menu is open, ours or the bar's: the rows stay as they are until it is closed.
pub(crate) fn menu_open() -> bool { MENUS.get() > 0 || shellmenu::menu_open() }

/// Opens the name of the row that stands for `p` for editing: found again by its path, since the list may have been rebuilt since
/// the menu was made (the selection and the indexes are not what they were).
pub(crate) fn rename_row(p: &Path) {
    let same = |a: &Path, b: &Path| a == b || a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase();
    let (list, i) = ST.with_borrow(|st| (st.list, st.rows.iter().position(|r| same(&row_path(&st.dir, &r.name), p))));
    if let Some(i) = i {
        // SAFETY: the desktop's own list view.
        unsafe { SetFocus(list) };
        put(list, LVM_EDITLABELW, i, 0);
    }
}

/// The shell menu for the selection, with our "Compress to ZIP" / "Extract here" on top.
pub(crate) fn item_menu(h: HWND, dir: &Path, paths: &[PathBuf], key: bool) {
    let _open = MenuOpen::new();
    // the bin and files have nothing in common to ask the shell for together: the files' menu, or the bin's own when it is alone
    let files = without_bin(paths);
    let paths = if files.is_empty() { paths } else { &files[..] };
    let bin_only = files.is_empty();
    // the bar draws it (and runs nothing here until it is chosen from); from the keyboard it opens at the selected row
    if shellmenu::offer(h, dir, paths, if key { shellmenu::row_at(selected().0) } else { None }) { return; }
    if bin_only { return bin_menu(h); }
    // the bar is not there (or does not answer): a small menu of our own rows. Windows' own menu (7-Zip, Send to...) is not built here:
    // asking the shell for it on this thread can hang the whole desktop, and `shellmenu::offer` is where it is asked, on a worker.
    let mut extra: Vec<(u32, &str)> = vec![];
    let one = paths.len() == 1;
    if one { extra.push((MENU_OPEN, t!("Открыть", "Open", ja: "開く", pt: "Abrir", zh: "打开"))); }
    if one && paths[0].extension().is_some_and(|e| ["exe", "lnk", "bat", "cmd", "msi"].iter().any(|x| e.eq_ignore_ascii_case(x))) {
        extra.push((MENU_RUNAS, t!("Запуск от имени администратора", "Run as administrator", ja: "管理者として実行", pt: "Executar como administrador", zh: "以管理员身份运行")));
    }
    if paths.iter().all(|p| p.is_file() && jobs::is_archive(p)) {
        extra.push((MENU_EXTRACT, t!("Извлечь сюда", "Extract here", ja: "ここに展開", pt: "Extrair aqui", zh: "解压到此处")));
    }
    if !jobs::busy() { extra.push((MENU_ZIP, t!("Сжать в ZIP", "Compress to ZIP", ja: "ZIP に圧縮", pt: "Compactar em ZIP", zh: "压缩为 ZIP"))); }
    extra.push((MENU_COPY_PATH, t!("Копировать как путь", "Copy as path", ja: "パスのコピー", pt: "Copiar como caminho", zh: "复制文件地址")));
    // the shell menu has no Rename here (it needs the shell's own folder view to answer it): the same edit box as F2
    if one { extra.push((MENU_RENAME, t!("Переименовать", "Rename", ja: "名前の変更", pt: "Renomear", zh: "重命名"))); }
    if let [p] = paths && p.is_dir() { extra.push((MENU_PIN, if pins::pins().contains(p) { t!("Открепить от быстрого доступа", "Unpin from Quick access", ja: "クイック アクセスからピン留めを解除", pt: "Desafixar do Acesso rápido", zh: "从快速访问取消固定") } else { t!("Закрепить в быстром доступе", "Pin to Quick access", ja: "クイック アクセスにピン留め", pt: "Fixar no Acesso rápido", zh: "固定到快速访问") })); }
    if !in_zip() { extra.push((MENU_DELETE, t!("Удалить", "Delete", ja: "削除", pt: "Excluir", zh: "删除"))); }
    if one { extra.push((MENU_PROPS, t!("Свойства", "Properties", ja: "プロパティ", pt: "Propriedades", zh: "属性"))); }
    match sh::own_menu(h, &extra) {
        Some(MENU_OPEN) => unsafe { activate(h, paths[0].clone(), paths[0].is_dir()) },
        Some(MENU_RUNAS) => run_as(h, &paths[0]),
        Some(MENU_COPY_PATH) => shellmenu::copy_paths_text(h, paths),
        Some(MENU_PROPS) => properties(&paths[0]),
        Some(MENU_DELETE) => crate::transfer_popup::ask_delete(h as isize, paths.to_vec(), false),
        Some(MENU_PIN) => { if let Err(e) = pins::toggle_pin(&paths[0]) { warn(h, &e); } }
        Some(MENU_RENAME) => rename_row(&paths[0]),
        Some(MENU_ZIP) => {
            let base = if paths.len() == 1 { paths[0].file_stem().unwrap_or_default().to_string_lossy().into_owned() } else { dir.file_name().map_or("Archive".into(), |n| n.to_string_lossy().into_owned()) };
            let dest = jobs::free_name(dir, &format!("{base}.zip"), false);
            jobs::zip(h as isize, paths.to_vec(), dest);
        }
        Some(MENU_EXTRACT) => _ = jobs::extract(h as isize, paths.to_vec(), dir.to_path_buf()),
        None => {} // closed without a choice: the list and its selection stay as they are
        _ => reload(h),
    }
}

/// The system image-list index of the stock Recycle Bin icon, empty or full.
pub(crate) fn bin_icon(full: bool) -> i32 {
    use windows_sys::Win32::UI::Shell::{SHGSI_SYSICONINDEX, SHSTOCKICONINFO, SIID_RECYCLER, SIID_RECYCLERFULL, SHGetStockIconInfo};
    // SAFETY: a plain query into a struct of ours.
    unsafe {
        let mut si: SHSTOCKICONINFO = std::mem::zeroed();
        si.cbSize = size_of::<SHSTOCKICONINFO>() as u32;
        if SHGetStockIconInfo(if full { SIID_RECYCLERFULL } else { SIID_RECYCLER }, SHGSI_SYSICONINDEX, &mut si) < 0 { return -1; }
        si.iSysImageIndex
    }
}

/// The Recycle Bin's menu when the bar does not draw it: Open, and Empty (or that the bin is empty).
fn bin_menu(h: HWND) {
    const EMPTY: u32 = 0x900A;
    let mut extra: Vec<(u32, &str)> = vec![(MENU_OPEN, t!("Открыть", "Open", ja: "開く", pt: "Abrir", zh: "打开"))];
    // an empty bin says so, greyed
    extra.push(if recycle::state() == 2 { (EMPTY, t!("Очистить корзину", "Empty Recycle Bin", ja: "ごみ箱を空にする", pt: "Esvaziar Lixeira", zh: "清空回收站")) } else { (0, t!("Корзина пуста", "Recycle Bin is empty", ja: "ごみ箱は空です", pt: "A Lixeira está vazia", zh: "回收站为空")) });
    match sh::own_menu(h, &extra) {
        Some(MENU_OPEN) => open_bin(),
        Some(EMPTY) => { recycle::empty_with_ui(h); bin_changed(h); }
        _ => {}
    }
}

/// Opens the Recycle Bin in the file manager (a window of its own, like a folder opened on the desktop).
pub(crate) fn open_bin() {
    let _ = std::process::Command::new(env::current_exe().unwrap_or_default()).arg("--bin").spawn();
}

/// The files of a selection: the Recycle Bin's row is no file (it cannot be deleted, cut, copied or compressed).
pub(crate) fn without_bin(paths: &[PathBuf]) -> Vec<PathBuf> {
    paths.iter().filter(|p| !recycle::is_bin(p)).cloned().collect()
}

/// The path a row stands for: the folder's entry, or for the bin its shell address (which is no entry of the folder).
pub(crate) fn row_path(dir: &Path, name: &str) -> PathBuf {
    if name == recycle::NAME { PathBuf::from(name) } else { dir.join(name) }
}

thread_local! {
    static BIN_SHOWN: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
    static BIN_TICKS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Something may have changed what the bin holds (a drop on it, the Delete key, the timer): ask again; the icon follows the answer.
pub(crate) fn bin_changed(h: HWND) {
    let hw = h as isize;
    recycle::ask_state(move || unsafe { PostMessageW(hw as HWND, WM_BIN, 0, 0); });
}

/// The answer came: the bin's icon turns empty or full when its contents are not what it shows.
fn bin_known() {
    let now = recycle::state();
    if now == 0 || BIN_SHOWN.replace(now) == now { return; }
    let list = ST.with_borrow_mut(|st| { let i = st.rows.iter().position(|r| r.name == recycle::NAME); if let Some(i) = i { st.rows[i].icon = -1; } (st.list, i) });
    if let (list, Some(i)) = list { put(list, LVM_REDRAWITEMS, i, i as isize); }
}

/// Right click on empty space: the folder's own menu. On the desktop the bar draws the design's menu when it runs (`desktop::ask_bar`);
/// this one is the desktop's own, for when it does not.
#[allow(unsafe_op_in_unsafe_fn)]
pub(crate) unsafe fn bg_menu(h: HWND) {
    if desk() && desktop::ask_bar() { return; }
    let _open = MenuOpen::new();
    let m = CreatePopupMenu();
    menu::item(m, 1, "\u{E8F4}", t!("Новая папка", "New folder", ja: "新しいフォルダー", pt: "Nova pasta", zh: "新建文件夹"), false);
    menu::item(m, 2, "\u{E8A5}", t!("Новый текстовый файл", "New text file", ja: "新しいテキスト ドキュメント", pt: "Novo arquivo de texto", zh: "新建文本文件"), false);
    menu::item(m, 3, "\u{E77F}", t!("Вставить", "Paste", ja: "貼り付け", pt: "Colar", zh: "粘贴"), false);
    menu::sep(m);
    {
        menu::item(m, 8, "\u{E8D2}", t!("Упорядочить значки по имени", "Sort icons by name", ja: "名前順にアイコンを並べ替え", pt: "Classificar ícones por nome", zh: "按名称排列图标"), false);
        menu::item(m, 9, "\u{E787}", t!("Упорядочить значки по дате", "Sort icons by date", ja: "日付順にアイコンを並べ替え", pt: "Classificar ícones por data", zh: "按日期排列图标"), false);
        menu::item(m, 10, "\u{E9D9}", t!("Упорядочить значки по размеру", "Sort icons by size", ja: "サイズ順にアイコンを並べ替え", pt: "Classificar ícones por tamanho", zh: "按大小排列图标"), false);
        menu::item(m, 11, "\u{E80A}", t!("Выровнять значки", "Arrange icons", ja: "アイコンの整列", pt: "Alinhar ícones", zh: "排列图标"), false);
        let lbl = if view().size == deskmenu::IconSize::Small { t!("Крупные значки", "Large icons", ja: "大きいアイコン", pt: "Ícones grandes", zh: "大图标") } else { t!("Мелкие значки", "Small icons", ja: "小さいアイコン", pt: "Ícones pequenos", zh: "小图标") };
        menu::item(m, 12, "\u{E8A9}", lbl, false);
        let lbl = if icons_hidden() { t!("Показать значки рабочего стола", "Show desktop icons", ja: "デスクトップ アイコンを表示", pt: "Mostrar ícones da área de trabalho", zh: "显示桌面图标") } else { t!("Скрыть значки рабочего стола", "Hide desktop icons", ja: "デスクトップ アイコンを非表示", pt: "Ocultar ícones da área de trabalho", zh: "隐藏桌面图标") };
        menu::item(m, 7, "\u{E7B3}", lbl, false);
    }
    menu::sep(m);
    menu::item(m, 4, "\u{E72C}", t!("Обновить", "Refresh", ja: "最新の情報に更新", pt: "Atualizar", zh: "刷新"), false);
    let disk = tool("winrust-disk");
    if disk.is_some() { menu::item(m, 6, "\u{EDA2}", t!("Занятое место (WinRust Disk)", "Disk usage (WinRust Disk)", ja: "ディスク使用量 (WinRust Disk)", pt: "Uso do disco (WinRust Disk)", zh: "磁盘占用（WinRust Disk）"), false); }
    menu::item(m, 5, "\u{E946}", t!("Свойства", "Properties", ja: "プロパティ", pt: "Propriedades", zh: "属性"), false);
    let id = menu::track(h, m);
    let dir = cur_dir();
    if desk() && matches!(id, 1..=3) { desk::want_near_click(); } // new icons where the menu was opened
    match id {
        7 => return set_icons_hidden(!icons_hidden()), // the list is still filled: shown at once, no reload (as the bar's menu does)
        12 => { // the grid changes with the size: icons are laid out again
            set_view(view().toggled_small());
            apply_icon_size(ST.with_borrow(|st| st.list));
            let _ = fs::remove_file(desk::pos_file());
        }
        8..=11 => { // the saved cells are dropped: reload lays every icon out again, down the columns in sort order
            if id != 11 { let s = deskmenu::Sort::ALL[id as usize - 8]; set_view(View { sort: s, ..view() }); SORT_COL.store(sort_col(s), Relaxed); SORT_ASC.store(true, Relaxed); }
            let _ = fs::remove_file(desk::pos_file());
        }
        6 => { // WinRust Disk takes the drive letter and asks for admin rights itself
            let drive: String = dir.to_string_lossy().chars().take(2).collect();
            if let Some(exe) = disk { let _ = std::process::Command::new(exe).arg(drive).spawn(); }
        }
        1 => new_entry(&dir, t!("Новая папка", "New folder", ja: "新しいフォルダー", pt: "Nova pasta", zh: "新建文件夹"), true),
        2 => new_entry(&dir, t!("Новый текстовый документ.txt", "New text document.txt", ja: "新しいテキスト ドキュメント.txt", pt: "Novo documento de texto.txt", zh: "新建文本文档.txt"), false),
        3 => paste(h, &dir),
        5 => properties(&dir),
        _ => {}
    }
    if id != 0 { reload(h); }
}

pub fn cur_dir() -> PathBuf { ST.with_borrow(|st| st.dir.clone()) }

/// System image-list index. Extension-based (no disk access) except for files that carry their own icon.
pub(crate) fn icon_of(p: &Path, dir: bool) -> i32 {
    // the stock empty or full bin by what was last found; not known yet: empty
    if recycle::is_bin(p) { return bin_icon(recycle::state() == 2); }
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let own = !dir && matches!(ext.as_str(), "exe" | "lnk" | "ico" | "url" | "scr");
    let mut fi: SHFILEINFOW = unsafe { std::mem::zeroed() };
    let attr = if dir { 0x10 } else { 0x80 }; // DIRECTORY / NORMAL
    let flags = SHGFI_SYSICONINDEX | SHGFI_SMALLICON | if own { 0 } else { SHGFI_USEFILEATTRIBUTES };
    unsafe { SHGetFileInfoW(w(&p.to_string_lossy()).as_ptr(), attr, &mut fi, size_of::<SHFILEINFOW>() as u32, flags) };
    fi.iIcon
}

/// The text of a desktop row. Rows from the public desktop carry absolute paths: only the file name is shown, and shortcuts
/// lose their ".lnk" / ".url" like in Explorer. Other windows show the row as it is.
pub(crate) fn shown_name(name: &str, desktop: bool, is_dir: bool) -> String {
    if !desktop { return name.to_string(); }
    if name == recycle::NAME { return t!("Корзина", "Recycle Bin", ja: "ごみ箱", pt: "Lixeira", zh: "回收站").to_string(); }
    let file = std::path::Path::new(name).file_name().map_or_else(|| name.to_string(), |n| n.to_string_lossy().into_owned());
    if !is_dir && shortcut_ext(&file).is_some() { file[..file.len() - 4].to_string() } else { file }
}

/// The ".lnk" or ".url" a file name ends with (any case), which the desktop does not show. (Not by lowercasing the name: a character
/// whose lower case is a different length, like the Kelvin sign, would put the cut inside a character.)
fn shortcut_ext(file: &str) -> Option<&str> {
    let t = file.get(file.len().checked_sub(4).filter(|&n| n > 0)?..)?;
    (t.eq_ignore_ascii_case(".lnk") || t.eq_ignore_ascii_case(".url")).then_some(t)
}

/// The name a row has after its label was edited to `typed`: a shortcut's label has no ".lnk" / ".url" (`shown_name`), so exactly the
/// one that was hidden is put back on what is typed (without it the shortcut would be no shortcut; a folder has none to hide), and a
/// row of the public desktop (its name is a whole path) stays in its folder instead of moving to the user's.
pub(crate) fn renamed_row(row: &str, typed: &str, is_dir: bool) -> String {
    let p = std::path::Path::new(row);
    let file = p.file_name().map_or_else(|| row.to_string(), |n| n.to_string_lossy().into_owned());
    let mut name = typed.to_string();
    if let Some(ext) = shortcut_ext(&file).filter(|_| !is_dir) { name.push_str(ext); }
    match p.parent().filter(|d| !d.as_os_str().is_empty()) {
        Some(d) => d.join(name).to_string_lossy().into_owned(),
        None => name,
    }
}

/// Renames `from` to `to` without replacing anything: a name that is taken is an error (`fs::rename` takes the old file's place on
/// Windows, and renaming a.txt to an existing b.txt would lose b.txt). A change of letter case only is the same file: that one is
/// the rename of a name onto itself.
pub(crate) fn rename_keep(from: &Path, to: &Path) -> std::io::Result<()> {
    if from == to { return Ok(()); }
    if from.to_string_lossy().to_lowercase() == to.to_string_lossy().to_lowercase() { return fs::rename(from, to); }
    recycle::move_new(from, to)
}

/// What is said when a rename did not go through: the old name stays.
pub(crate) fn rename_failed(new: &str, e: &std::io::Error) -> String {
    let why = if e.kind() == std::io::ErrorKind::AlreadyExists { t!("Файл с таким именем уже есть.", "A file with that name already exists.", ja: "同じ名前のファイルが既にあります。", pt: "Já existe um arquivo com esse nome.", zh: "已存在同名文件。").to_string() } else { e.to_string() };
    format!("{} \"{new}\"\n{why}", t!("Не удалось переименовать в", "Could not rename to", ja: "名前を変更できませんでした:", pt: "Não foi possível renomear para", zh: "无法重命名为"))
}

/// Loads `dir` into the desktop's list. Unreadable dir (access denied, gone) leaves the view unchanged.
/// Never call with ST borrowed: the list sends GETDISPINFO back into the window proc.
pub(crate) fn load(_h: HWND, dir: PathBuf) {
    let Some(rows) = rows_of(&dir) else { return };
    let (list, n, before) = ST.with_borrow_mut(|st| {
        let before: std::collections::HashSet<String> = st.rows.iter().map(|r| r.name.to_lowercase()).collect();
        st.dir = dir.clone(); st.rows = rows;
        (st.list, st.rows.len(), before)
    });
    shellwin::navigated(&dir);
    put(list, LVM_DELETEALLITEMS, 0, 0);
    desk::fill(list, n, &before);
}

pub(crate) fn reload(h: HWND) {
    load(h, cur_dir());
    if desk() { bin_changed(h); } // what was deleted may be in the bin now
}

thread_local! {
    pub(crate) static DESK_WATCH: RefCell<Vec<watch::Watch>> = const { RefCell::new(Vec::new()) }; // the folders the desktop lists, watched
}

/// What the desktop's list shows, as far as a listing can tell: the order of the rows, what they are, their dates, the sizes of files.
pub(crate) fn same_rows(a: &[Row], b: &[Row]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.name == y.name && x.dir == y.dir && x.time == y.time && (x.dir || x.size == y.size))
}

/// The watcher saw a change in a folder of the desktop: it is listed again, unless the listing is the same (our own operation and its
/// echo are one reload). The icons stay on their saved cells and what was selected stays selected. While a label is being edited or an
/// icon dragged the listing waits (a timer asks again).
pub(crate) fn desk_changed(h: HWND) {
    let list = ST.with_borrow(|st| st.list);
    if list.is_null() { return; }
    // SAFETY: plain queries and a timer of our own windows.
    unsafe {
        if put(list, LVM_GETEDITCONTROL, 0, 0) != 0 || desk::dragging() || menu_open() {
            SetTimer(h, 9, 300, None);
            return;
        }
    }
    let Some(new) = rows_of(&cur_dir()) else { return };
    if ST.with_borrow(|st| same_rows(&st.rows, &new)) { return; }
    let (_, dir, picked) = selected();
    put(list, WM_SETREDRAW, 0, 0);
    reload(h);
    let rows: Vec<PathBuf> = ST.with_borrow(|st| st.rows.iter().map(|r| row_path(&dir, &r.name)).collect());
    for (i, _) in rows.iter().enumerate().filter(|(_, p)| picked.contains(p)) {
        // SAFETY: a state change of one item of our own list view.
        unsafe {
            let mut it: LVITEMW = std::mem::zeroed();
            it.stateMask = LVIS_SELECTED;
            it.state = LVIS_SELECTED;
            put(list, LVM_SETITEMSTATE, i, &it as *const _ as isize);
        }
    }
    // SAFETY: our own list view.
    unsafe {
        put(list, WM_SETREDRAW, 1, 0);
        InvalidateRect(list, ptr::null(), 1);
    }
}

/// (list, current dir, full paths of the selected rows)
pub(crate) fn selected() -> (HWND, PathBuf, Vec<PathBuf>) {
    ST.with_borrow(|st| {
        let (mut sel, mut i) = (vec![], -1isize);
        loop {
            i = put(st.list, LVM_GETNEXTITEM, i as usize, LVNI_SELECTED as isize);
            let Some(r) = usize::try_from(i).ok().and_then(|i| st.rows.get(i)) else { break };
            if !r.hdr { sel.push(row_path(&st.dir, &r.name)); }
        }
        (st.list, st.dir.clone(), sel)
    })
}

/// What a context menu was asked on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hit {
    /// The Menu key or Shift+F10: on the selection, if there is one.
    Key,
    /// A click on a row (and whether it is selected already).
    Row { i: usize, selected: bool },
    /// A click on empty space, or on a desktop that shows no icons.
    Blank,
}

/// What the menu is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MenuFor {
    Background,
    /// The selected rows: a click on one of them keeps all of them, the Menu key opens it at the row.
    Selection,
    /// A click on a row that is not selected: it becomes the selection first.
    Row(usize),
}

/// The click decides, not what was left selected before: empty space is the folder's menu, a row is the menu of that row.
pub(crate) fn menu_for(hit: Hit, any_selected: bool) -> MenuFor {
    match hit {
        Hit::Key if any_selected => MenuFor::Selection,
        Hit::Row { selected: true, .. } if any_selected => MenuFor::Selection,
        Hit::Row { i, .. } => MenuFor::Row(i),
        Hit::Key | Hit::Blank => MenuFor::Background,
    }
}

/// What is at `pt` (client coordinates of the list): a row only over its icon or its name, not the empty part of its cell.
pub(crate) fn hit_at(list: HWND, pt: POINT) -> Hit {
    // SAFETY: plain queries to the desktop's own list view; `ht` outlives the call.
    unsafe {
        if icons_hidden() || IsWindowVisible(list) == 0 { return Hit::Blank; }
        let mut ht: LVHITTESTINFO = std::mem::zeroed();
        ht.pt = pt;
        let i = put(list, LVM_HITTEST, 0, &mut ht as *mut _ as isize);
        let on_row = ht.flags & (LVHT_ONITEMICON | LVHT_ONITEMLABEL | LVHT_ONITEMSTATEICON) != 0;
        match usize::try_from(i) {
            Ok(i) if on_row && ST.with_borrow(|st| st.rows.get(i).is_some_and(|r| !r.hdr)) => {
                Hit::Row { i, selected: put(list, LVM_GETITEMSTATE, i, LVIS_SELECTED as isize) & LVIS_SELECTED as isize != 0 }
            }
            _ => Hit::Blank,
        }
    }
}

/// A right click or the Menu key: the menu of what is under the pointer (see `menu_for`). A menu that is closed again leaves the
/// selection as it was.
pub(crate) fn context_menu(h: HWND, hit: Hit) {
    let (list, dir, paths) = selected();
    // SAFETY: the desktop's own window and list view; `it` outlives the messages.
    unsafe {
        match menu_for(hit, !paths.is_empty()) {
            MenuFor::Background => bg_menu(h),
            MenuFor::Selection => item_menu(h, &dir, &paths, hit == Hit::Key),
            MenuFor::Row(i) => {
                let mut it: LVITEMW = std::mem::zeroed();
                it.stateMask = LVIS_SELECTED | LVIS_FOCUSED;
                put(list, LVM_SETITEMSTATE, usize::MAX, &it as *const _ as isize); // all rows: not selected
                it.state = LVIS_SELECTED | LVIS_FOCUSED;
                put(list, LVM_SETITEMSTATE, i, &it as *const _ as isize);
                let (_, dir, paths) = selected();
                if paths.is_empty() { bg_menu(h) } else { item_menu(h, &dir, &paths, false) }
            }
        }
    }
}

/// Ctrl+Backspace in an edit box (it arrives as WM_CHAR 0x7F): deletes back to the start of the previous word.
pub(crate) unsafe fn delete_word(h: HWND) {
    unsafe {
        let (mut a, mut b) = (0u32, 0u32);
        SendMessageW(h, EM_GETSEL, &mut a as *mut u32 as usize, &mut b as *mut u32 as isize);
        if a == b {
            let n = GetWindowTextLengthW(h) as usize;
            let mut buf = vec![0u16; n + 1];
            GetWindowTextW(h, buf.as_mut_ptr(), n as i32 + 1);
            let mut i = a as usize;
            while i > 0 && buf[i - 1] == b' ' as u16 { i -= 1; }
            while i > 0 && buf[i - 1] != b' ' as u16 { i -= 1; }
            SendMessageW(h, EM_SETSEL, i, a as isize);
        }
        SendMessageW(h, EM_REPLACESEL, 1, w("").as_ptr() as isize);
    }
}

/// Rename box subclass: only Ctrl+Backspace is ours.
pub(crate) unsafe extern "system" fn label_proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if m == WM_CHAR && wp == 0x7F { delete_word(h); return 0; }
        CallWindowProcW(std::mem::transmute::<isize, WNDPROC>(LABEL_OLD.load(std::sync::atomic::Ordering::Relaxed)), h, m, wp, lp)
    }
}

/// The desktop's window (`--desktop`). The file manager window is `fm`, on winrust-ui.
pub(crate) unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if m == winrust_common::style::msg() {
            // the topbar switched the WinRust style: take it now (the desktop's list keeps its see-through colours)
            winrust_common::style::reload();
            InvalidateRect(h, ptr::null(), 1);
            return 0;
        }
        if m == winrust_common::videowall::msg() {
            video_reload(h); // Settings turned the video wallpaper on or off, or changed its file or rate
            return 0;
        }
        if m == winrust_common::deskwall::msg() {
            // the bar went to one of its own desktops (or changed one's picture): draw what it named, or the main background
            use windows_sys::Win32::Graphics::Gdi::{RDW_ALLCHILDREN, RDW_ERASE, RDW_INVALIDATE, RedrawWindow};
            reload_wall();
            RedrawWindow(h, ptr::null(), ptr::null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
            return 0;
        }
        if m == winrust_common::filemenu::act_msg() { // what the bar's menu for files chose
            shellmenu::act(h, wp, lp);
            return 0;
        }
        if m == deskmenu::cmd_msg() { // what the bar's desktop menu chose
            if let Some(c) = Cmd::decode(wp, lp) { desktop::command(h, c); }
            return 0;
        }
        match m {
            WM_CREATE => {
                gdi::set_dpi(windows_sys::Win32::UI::HiDpi::GetDpiForWindow(h)); // the window's own, not the system's
                let inst = GetModuleHandleW(ptr::null());
                // the bar may run elevated, we do not: what its menu for files chose must not be dropped (UIPI)
                ChangeWindowMessageFilterEx(h, winrust_common::filemenu::act_msg(), MSGFLT_ALLOW, ptr::null_mut());
                ChangeWindowMessageFilterEx(h, winrust_common::deskwall::msg(), MSGFLT_ALLOW, ptr::null_mut()); // the bar's desktops' pictures
                ChangeWindowMessageFilterEx(h, winrust_common::videowall::msg(), MSGFLT_ALLOW, ptr::null_mut()); // Settings' video wallpaper
                let list = CreateWindowExW(0, w("SysListView32").as_ptr(), ptr::null(), WS_CHILD | WS_VISIBLE | LVS_ICON | LVS_EDITLABELS | LVS_SHOWSELALWAYS | LVS_SHAREIMAGELISTS | LVS_NOSCROLL, 0, 0, 0, 0, h, 0 as _, inst, ptr::null());
                put(list, LVM_SETEXTENDEDLISTVIEWSTYLE, 0, (LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER) as isize);
                let mut fi: SHFILEINFOW = std::mem::zeroed();
                let il = SHGetFileInfoW(w("C:\\").as_ptr(), 0, &mut fi, size_of::<SHFILEINFOW>() as u32, SHGFI_SYSICONINDEX | SHGFI_SMALLICON);
                put(list, LVM_SETIMAGELIST, LVSIL_SMALL as usize, il as isize);
                desktop::setup_list(h, list, inst, &mut fi);
                ST.with_borrow_mut(|st| st.list = list);
                let _ = droptarget::register_drop(list as _, h as isize);
                if icons_hidden() { ShowWindow(list, SW_HIDE); }
                // live wallpaper: the list is see-through (colour key), so over empty desktop OLE finds the wallpaper window under it,
                // and walks up from there to the desktop window: it must accept the drop too
                let _ = droptarget::register_drop(h as _, h as isize);
                load(h, desktop::desktop_dirs().into_iter().next().unwrap_or_default());
                bin_changed(h); // the bin's icon is empty or full from the start
                // the folders the desktop lists (the user's and the public one) are watched
                DESK_WATCH.set(desktop::desktop_dirs().iter().filter_map(|d| {
                    let hw = h as isize;
                    watch::Watch::start(d, move |_| { PostMessageW(hw as HWND, WM_DESKWATCH, 0, 0); })
                }).collect());
                0
            }
            // the display scale changed (#384): the icon spacing and the labels' font follow. Not the suggested rectangle: the desktop
            // covers the whole virtual screen, whatever the monitors' scales.
            WM_DPICHANGED => {
                let dpi = (wp & 0xFFFF) as u32;
                if dpi == 0 || gdi::sc(96) == dpi as i32 { return 0; }
                gdi::set_dpi(dpi);
                let list = ST.with_borrow(|st| st.list);
                apply_icon_size(list);
                set_label_font(list);
                place_desk_list(list);
                InvalidateRect(list, ptr::null(), 1);
                0
            }
            // the bar came, went or changed size (it sets the work area), or the screen changed: the icon list follows
            WM_SETTINGCHANGE | WM_DISPLAYCHANGE => {
                if m == WM_DISPLAYCHANGE {
                    reload_wall(); // monitors came, went or changed resolution: each one gets its picture again
                    let (vx, vy, vw, vh) = virt();
                    SetWindowPos(h, HWND_BOTTOM, vx, vy, vw, vh, SWP_NOACTIVATE); // WM_SIZE sizes the list
                    desk::relayout(ST.with_borrow(|st| st.list)); // icons of a monitor that went (or moved) snap to the cells of the others
                    InvalidateRect(h, ptr::null(), 1);
                } else if wp == SPI_SETWORKAREA as usize {
                    desk::relayout(ST.with_borrow(|st| st.list)); // a bar strip came or went on some monitor: the icons go with their area
                } else if wp == SPI_SETDESKWALLPAPER as usize {
                    wallpaper_changed(h); // Settings or the Photo viewer set a new picture
                }
                0
            }
            WM_WALL => {
                use windows_sys::Win32::Graphics::Gdi::{RDW_ALLCHILDREN, RDW_ERASE, RDW_INVALIDATE, RedrawWindow};
                reload_wall();
                RedrawWindow(h, ptr::null(), ptr::null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
                0
            }
            WM_SIZE => {
                let list = ST.with_borrow(|st| st.list);
                let (cw, ch) = ((lp & 0xFFFF) as i32, ((lp >> 16) & 0xFFFF) as i32);
                place_desk_list(list);
                desk::size_workerw(cw, ch);
                0
            }
            WM_ERASEBKGND if desk::erase(wp as _, h) => 1,
            WM_WINDOWPOSCHANGING => { // the desktop never rises above other windows
                let wp = &mut *(lp as *mut WINDOWPOS);
                wp.hwndInsertAfter = HWND_BOTTOM;
                wp.flags |= SWP_NOACTIVATE;
                0
            }
            WM_DRAWITEM | WM_MEASUREITEM if menu::message(h, m, lp) => 1,
            WM_NOTIFY => {
                let nm = &*(lp as *const NMHDR);
                let list = ST.with_borrow(|st| st.list);
                match nm.code {
                    LVN_GETDISPINFOW => {
                        let it = &mut (*(lp as *mut NMLVDISPINFOW)).item;
                        // a request that arrives while ST is borrowed is skipped; the list repaints later
                        ST.with(|c| {
                            let Ok(mut st) = c.try_borrow_mut() else { return };
                            let State { dir, rows, .. } = &mut *st;
                            let Some(i) = usize::try_from(it.iItem).ok() else { return };
                            let Some(r) = rows.get_mut(i) else { return };
                            if it.mask & LVIF_TEXT != 0 && it.cchTextMax > 0 {
                                let s = if r.hdr { if it.iSubItem == 0 { r.name[1..].to_string() } else { String::new() } } else { match it.iSubItem { 0 => shown_name(&r.name, true, r.dir), 1 => date_text(r.time), 2 => type_text(&r.name, r.dir), _ if r.dir && r.size == 0 => String::new(), _ => size_text(r.size) } };
                                let u: Vec<u16> = s.encode_utf16().take(it.cchTextMax as usize - 1).collect();
                                ptr::copy_nonoverlapping(u.as_ptr(), it.pszText, u.len());
                                *it.pszText.add(u.len()) = 0;
                            }
                            if r.hdr { if it.mask & LVIF_IMAGE != 0 { it.iImage = I_IMAGENONE; } return; }
                            if it.mask & LVIF_IMAGE != 0 {
                                if r.icon < 0 { r.icon = icon_of(&dir.join(&r.name), r.dir); }
                                it.iImage = icons::desk_icon(r.icon);
                            }
                        });
                    }
                    LVN_ITEMACTIVATE => {
                        let i = (*(lp as *const NMITEMACTIVATE)).iItem;
                        let hit = ST.with_borrow(|st| usize::try_from(i).ok().and_then(|i| st.rows.get(i)).filter(|r| !r.hdr).map(|r| (row_path(&st.dir, &r.name), r.dir)));
                        if let Some((p, is_dir)) = hit { activate(h, p, is_dir); }
                    }
                    NM_RCLICK if nm.hwndFrom == list => {
                        context_menu(h, hit_at(list, (*(lp as *const NMITEMACTIVATE)).ptAction));
                        return 1; // handled: else the list sends WM_CONTEXTMENU as well and the menu comes up twice (#262)
                    }
                    LVN_BEGINDRAG => {
                        let (_, _, picked) = selected();
                        // the icons move with the pointer whatever they are; the Recycle Bin alone is dragged as itself (the shell's own
                        // data object for it), with others it only follows: what is dragged out of the desktop are the files
                        let files = without_bin(&picked);
                        let paths = if files.is_empty() { picked } else { files };
                        let paths = match real_paths(&paths) { Ok(p) => p, Err(e) => { warn(h, &e); return 0; } }; // out of a zip: real files first
                        if !paths.is_empty() {
                            let p = (*(lp as *const NMLISTVIEW)).ptAction;
                            desk::drag_start((p.x, p.y));
                            // the icon of the row that was grabbed, translucent next to the pointer, with the number of items
                            let ghost = {
                                let i = (*(lp as *const NMLISTVIEW)).iItem;
                                let sys = ST.with_borrow_mut(|st| {
                                    let dir = st.dir.clone();
                                    let r = st.rows.get_mut(usize::try_from(i).ok()?)?;
                                    if r.icon < 0 { r.icon = icon_of(&dir.join(&r.name), r.dir); }
                                    Some(r.icon)
                                });
                                sys.filter(|&s| s >= 0).map(|s| icons::drag_picture(s, paths.len())).filter(|g| !g.0.is_null())
                                    .map(|(b, gw, gh)| sh::Ghost { bitmap: windows::Win32::Graphics::Gdi::HBITMAP(b), w: gw, h: gh })
                            };
                            let _ = sh::drag_with(h, &paths, ghost);
                            // dropped on the desktop itself: the icons were moved (or went into a folder icon), no reload needed
                            let handled = desk::drag_end(h, list);
                            if !handled { reload(h); }
                        }
                    }
                    LVN_KEYDOWN => {
                        let vk = (*(lp as *const NMLVKEYDOWN)).wVKey as u32;
                        let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
                        let (list, dir, paths) = selected();
                        match vk {
                            0x1B if jobs::busy() => { jobs::cancel(); return 0; } // Esc stops packing / unpacking
                            0x2E if !without_bin(&paths).is_empty() => crate::transfer_popup::ask_delete(h as isize, without_bin(&paths), GetKeyState(VK_SHIFT as i32) < 0),
                            0x71 => {
                                let i = put(list, LVM_GETNEXTITEM, usize::MAX, LVNI_SELECTED as isize);
                                if i >= 0 { put(list, LVM_EDITLABELW, i as usize, 0); }
                            }
                            0x43 | 0x58 if ctrl && !without_bin(&paths).is_empty() => {
                                match real_paths(&without_bin(&paths)) { Ok(p) => { if let Err(e) = sh::clip_set(h, &p, vk == 0x58) { warn(h, &format!("Clipboard: {e}")); } } Err(e) => warn(h, &e) }
                                return 0;
                            }
                            0x41 if ctrl => { // Ctrl+A: select all (state mask LVIS_SELECTED, item -1 = every row)
                                let mut it: LVITEMW = std::mem::zeroed();
                                it.stateMask = LVIS_SELECTED;
                                it.state = LVIS_SELECTED;
                                put(list, LVM_SETITEMSTATE, usize::MAX, &it as *const _ as isize);
                                return 0;
                            }
                            0x56 if ctrl => paste(h, &dir),
                            0x4E if ctrl => { new_entry(&dir, t!("Новая папка", "New folder", ja: "新しいフォルダー", pt: "Nova pasta", zh: "新建文件夹"), true); }
                            0x48 if ctrl => { SHOW_HIDDEN.fetch_xor(true, Relaxed); } // Ctrl+H: hidden files
                            0x74 => {} // F5: just the reload below
                            _ => return 0,
                        }
                        reload(h);
                    }
                    LVN_BEGINLABELEDITW => {
                        let hdr = ST.with_borrow(|st| usize::try_from((*(lp as *const NMLVDISPINFOW)).item.iItem).ok().and_then(|i| st.rows.get(i)).is_some_and(|r| r.hdr || r.name == recycle::NAME));
                        if hdr { return 1; } // a heading cannot be renamed, nor can the Recycle Bin
                        let e = SendMessageW(ST.with_borrow(|st| st.list), LVM_GETEDITCONTROL, 0, 0) as HWND;
                        if e != 0 as HWND { LABEL_OLD.store(SetWindowLongPtrW(e, GWLP_WNDPROC, label_proc as *const () as isize), std::sync::atomic::Ordering::Relaxed); }
                    }
                    LVN_ENDLABELEDITW => {
                        let it = &(*(lp as *const NMLVDISPINFOW)).item;
                        if !it.pszText.is_null() {
                            let new = wstr(it.pszText);
                            // reject separators so a rename can never move the item
                            if !new.is_empty() && !new.contains(['\\', '/', ':']) {
                                let job = ST.with_borrow(|st| usize::try_from(it.iItem).ok().and_then(|i| st.rows.get(i)).map(|r| (st.dir.join(&r.name), st.dir.join(renamed_row(&r.name, &new, r.dir)), r.name.clone(), renamed_row(&r.name, &new, r.dir))));
                                if let Some((from, to, old, to_row)) = job {
                                    match rename_keep(&from, &to) {
                                        Ok(()) => desk::renamed(&old, &to_row), // the icon keeps its place under the new name
                                        // told once the edit box is gone: the old name stays
                                        Err(e) => RENAME_ERR.set(Some(rename_failed(&new, &e))),
                                    }
                                }
                                PostMessageW(h, WM_APP, 0, 0); // reload after the edit control is gone
                            }
                        }
                    }
                    _ => {}
                }
                0
            }
            WM_SETFOCUS => { SetFocus(ST.with_borrow(|st| st.list)); 0 }
            WM_APP => {
                reload(h);
                if let Some(e) = RENAME_ERR.take() { warn(h, &e); }
                0
            }
            WM_JOB => {
                let err = crate::finish_job(*Box::from_raw(wp as *mut crate::jobs::JobDone));
                reload(h);
                if let Some(e) = err { crate::transfer_popup::job_error(e); }
                0
            }
            // NM_RCLICK returns 1, so this only sees what it missed: the Menu key and Shift+F10 on the list (at the selected row,
            // lp is -1), the desktop itself, hidden icons, another monitor (#125, #359). A click is hit-tested like NM_RCLICK's.
            WM_CONTEXTMENU => {
                let list = ST.with_borrow(|st| st.list);
                let hit = if wp as HWND != list || icons_hidden() { Hit::Blank }
                    else if lp as u32 == u32::MAX { Hit::Key }
                    else {
                        let mut at = POINT { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 };
                        windows_sys::Win32::Graphics::Gdi::ScreenToClient(list, &mut at);
                        hit_at(list, at)
                    };
                context_menu(h, hit);
                0
            }
            desk::SPAWN_WORKERW => { desk::spawn_workerw(h); 0 }
            WM_TIMER if wp == shellmenu::TIMER => { shellmenu::tick(h); 0 }
            WM_DESKWATCH => { desk_changed(h); 0 }
            WM_TIMER if wp == 9 => { KillTimer(h, 9); desk_changed(h); 0 }
            WM_TIMER if wp == 7 => {
                desk::check_live(ST.with_borrow(|st| st.list));
                // emptied or filled by someone else: the icon follows (counting a big bin is slow: not at every tick)
                let tick = BIN_TICKS.replace(BIN_TICKS.get() + 1);
                if tick.is_multiple_of(3) { bin_changed(h); }
                // and the folders are looked at every half minute even when the watcher said nothing (a watcher that lost its folder, a
                // sync client that rewrote it, a public Desktop that was not there at the start): the desktop shows what is in them
                if tick.is_multiple_of(15) { desk_changed(h); }
                0
            }
            WM_VIDEO_FRAME => { video_frame(h); 0 }
            WM_TIMER if wp == TIMER_VIDEO => { video_tick(h); 0 }
            WM_BIN => { bin_known(); 0 }
            // Alt+F4 on the desktop or its icon list (Windows passes it up to us) ends up here. Like Explorer's desktop it
            // offers to shut down; DefWindowProcW would destroy the desktop, wallpaper and icons included (#189)
            WM_CLOSE => { power::ask(); 0 }
            WM_DESTROY => { VIDEO.with_borrow_mut(|v| *v = None); DESK_WATCH.set(Vec::new()); desktop::stop_resident(); PostQuitMessage(0); 0 }
            _ => DefWindowProcW(h, m, wp, lp),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_rows_show_file_names_without_shortcut_extensions() {
        assert_eq!(shown_name(r"C:\Users\Public\Desktop\Steam.lnk", true, false), "Steam");
        assert_eq!(shown_name("Notes.txt", true, false), "Notes.txt");
        assert_eq!(shown_name(r"C:\x\Game.URL", true, false), "Game");
        assert_eq!(shown_name(r"C:\x\Steam.lnk", false, false), r"C:\x\Steam.lnk");
        // the Recycle Bin's row is called by its shell address and shown by its name, whichever window asks for it
        assert_eq!(shown_name(recycle::NAME, true, false), "Корзина");
    }

    #[test]
    fn a_shortcut_keeps_its_extension_when_its_label_is_edited_and_a_public_one_stays_in_its_folder() {
        assert_eq!(renamed_row("Steam.lnk", "Games", false), "Games.lnk");
        assert_eq!(renamed_row("Steam.LNK", "Games", false), "Games.LNK");
        assert_eq!(renamed_row("Game.url", "Game 2", false), "Game 2.url");
        assert_eq!(renamed_row("Steam.lnk", "Games.lnk", false), "Games.lnk.lnk", "what was hidden is put back, whatever is typed");
        assert_eq!(renamed_row("a.lnk.lnk", "b", false), "b.lnk", "one extension was hidden: one comes back");
        assert_eq!(renamed_row("notes.txt", "todo.md", false), "todo.md");
        assert_eq!(renamed_row("folder", "other", false), "other");
        // a folder is no shortcut, whatever it is called
        assert_eq!(shown_name("x.url", true, true), "x.url");
        assert_eq!(renamed_row("x.url", "y", true), "y");
        assert_eq!(renamed_row(r"C:\Users\Public\Desktop\Steam.lnk", "Games", false), r"C:\Users\Public\Desktop\Games.lnk");
        assert_eq!(renamed_row(r"C:\Users\Public\Desktop\a.txt", "b.txt", false), r"C:\Users\Public\Desktop\b.txt");
    }

    #[test]
    fn a_rename_never_replaces_a_file_and_says_so() {
        let d = std::env::temp_dir().join(format!("rx-rename-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (a, b) = (d.join("a.txt"), d.join("b.txt"));
        std::fs::write(&a, "a").unwrap();
        std::fs::write(&b, "b").unwrap();
        let e = rename_keep(&a, &b).unwrap_err();
        assert_eq!((std::fs::read_to_string(&a).unwrap(), std::fs::read_to_string(&b).unwrap()), ("a".into(), "b".into()), "a file was lost");
        assert!(rename_failed("b.txt", &e).contains("b.txt"));
        // a free name, the same name, and a change of letter case (the same file)
        rename_keep(&a, &d.join("c.txt")).unwrap();
        assert!(!a.exists() && d.join("c.txt").exists());
        rename_keep(&b, &b).unwrap();
        rename_keep(&b, &d.join("B.txt")).unwrap();
        assert!(std::fs::read_dir(&d).unwrap().flatten().any(|e| e.file_name() == "B.txt"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_name_whose_lower_case_is_longer_than_it_is_never_cut_inside_a_character() {
        // the Kelvin sign (3 bytes) is a "k" once lowered: the name "ends with .lnk" only to the eye of a lowering check
        let odd = "a.ln\u{212a}";
        assert_eq!(shown_name(odd, true, false), odd);
        assert_eq!(shown_name("\u{130}.lnk", true, false), "\u{130}", "a capital dotted I before it: 2 bytes, and 3 once lowered");
        assert_eq!(shown_name(".lnk", true, false), ".lnk", "nothing left to show: the name stays");
        assert_eq!(shown_name("x.LnK", true, false), "x");
    }

    #[test]
    fn the_recycle_bin_row_is_its_address_and_not_a_file_to_delete_cut_copy_or_compress() {
        let dir = Path::new(r"C:\Users\x\Desktop");
        assert_eq!(row_path(dir, recycle::NAME), PathBuf::from(recycle::NAME), "no folder in front of it");
        assert_eq!(row_path(dir, "a.txt"), dir.join("a.txt"));
        let picked = vec![row_path(dir, "a.txt"), row_path(dir, recycle::NAME), row_path(dir, "b.txt")];
        assert_eq!(without_bin(&picked), [dir.join("a.txt"), dir.join("b.txt")]);
        assert!(without_bin(&[PathBuf::from(recycle::NAME)]).is_empty(), "the bin alone: nothing for Delete to take");
    }

    #[test]
    fn a_right_click_opens_the_menu_of_what_is_under_the_pointer_not_of_a_leftover_selection() {
        let row = |i, selected| Hit::Row { i, selected };
        // empty space with something still selected: the folder's menu
        assert_eq!(menu_for(Hit::Blank, true), MenuFor::Background);
        assert_eq!(menu_for(Hit::Blank, false), MenuFor::Background);
        // a selected row keeps the selection (several rows stay several), an unselected one becomes the selection first
        assert_eq!(menu_for(row(2, true), true), MenuFor::Selection);
        assert_eq!(menu_for(row(5, false), true), MenuFor::Row(5));
        assert_eq!(menu_for(row(5, false), false), MenuFor::Row(5));
        assert_eq!(menu_for(row(2, true), false), MenuFor::Row(2), "a selected row that gives no path (a heading) is picked again");
        // the Menu key and Shift+F10: the selection, and the folder's menu when there is none
        assert_eq!(menu_for(Hit::Key, true), MenuFor::Selection);
        assert_eq!(menu_for(Hit::Key, false), MenuFor::Background);
    }

    #[test]
    fn the_bin_has_one_icon_empty_and_another_full() {
        let _turn = icons::SHELL_ICONS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (empty, full) = (bin_icon(false), bin_icon(true));
        assert!(empty >= 0 && full >= 0, "the system has both stock icons: {empty} {full}");
        assert_ne!(empty, full, "the icon turns when the bin fills");
        assert_eq!(icon_of(Path::new(recycle::NAME), false), empty, "a bin whose state is not known yet is shown empty");
    }
}
