//! What the clicks do to the launcher's model: running an app, folders opened, made and merged, tabs started, renamed and
//! deleted (with undo), an app dropped somewhere, and the menus of chips, apps and folders.
use super::*;

impl StartPanel {
    // ---- what the clicks do ----

    pub(super) fn launch(&self, app: App, cx: &mut Cx) {
        if self.fixed {
            return cx.close();
        }
        cx.close_then(move || apps::launch(&app));
    }

    /// A click (or Enter) on a cell: the app starts (in the picker: its tick turns), a folder opens.
    pub(super) fn activate(&mut self, i: usize, cx: &mut Cx) {
        match self.cells.get(i).cloned() {
            Some(Cell::App(app)) => match self.picking {
                Some(t) => {
                    self.tabs.toggle_app(t, &key_of(&app));
                }
                None => self.launch(app, cx),
            },
            Some(Cell::Folder { slot, .. }) => self.open_folder(slot, false),
            None => {}
        }
    }

    pub(super) fn open_folder(&mut self, slot: usize, rename: bool) {
        let Some((_, name, _)) = self.folder_cell(slot) else { return };
        let name = name.to_string();
        if self.folder != Some(slot) { self.folder_scroll = 0.0; }
        (self.folder, self.folder_was, self.menu) = (Some(slot), Some(slot), None);
        if rename {
            (self.edit, self.all) = (Edit::Folder { name }, true);
        }
    }

    pub(super) fn close_folder(&mut self) {
        if matches!(self.edit, Edit::Folder { .. }) {
            self.commit();
        }
        self.folder = None;
    }

    pub(super) fn new_folder_name() -> &'static str {
        t!("Новая папка", "New folder", ja: "新しいフォルダー", pt: "Nova pasta", zh: "新建文件夹")
    }

    pub(super) fn start_tab(&mut self, with: Option<App>) {
        (self.edit, self.all, self.menu, self.folder) = (Edit::NewTab { name: String::new(), with }, false, None, None);
        self.lay_chips();
        // the field takes the "+" chip's place at the end of the row: a row that is scrolled shows it
        self.tabs_scroll = (self.chips_w - (self.lay.tabs_row().w - 16.0)).max(0.0);
    }

    /// Enter in a name's field, or a click beside it: the tab is made or renamed, the folder renamed.
    pub(super) fn commit(&mut self) {
        match std::mem::replace(&mut self.edit, Edit::None) {
            Edit::None => {}
            Edit::NewTab { name, with } => {
                if let Some(t) = self.tabs.add_tab(&name) {
                    let name = self.tabs.tabs[t].name.clone();
                    match with {
                        Some(app) => {
                            self.tabs.add_app(t, &key_of(&app));
                            self.pulse = Some((t, None));
                            self.say(tf!("Вкладка «{}» создана, в ней {}", "Tab “{}” created with {}", ja: "タブ「{}」を {} で作成しました", pt: "Aba “{}” criada com {}", zh: "已创建标签页“{}”，包含 {}", name, app.name), None);
                        }
                        // a tab made with "+" starts in the picker
                        None => self.picking = Some(t),
                    }
                    self.show_tab(Some(t));
                }
            }
            Edit::Rename { tab, name } => {
                self.tabs.rename_tab(tab, &name);
            }
            Edit::Folder { name } => {
                if let Some(slot) = self.folder.or(self.folder_was) {
                    self.tabs.rename_folder(self.place(), slot, &name, t!("Папка", "Folder", ja: "フォルダー", pt: "Pasta", zh: "文件夹"));
                    self.fill();
                }
            }
        }
        self.all = false;
        self.lay_chips();
    }

    /// An app dropped on a chip, on "+" or on another cell.
    pub(super) fn drop_on(&mut self, app: App, target: Drop) {
        let id = key_of(&app);
        match target {
            Drop::Tab(t) => {
                let Some(tab) = self.tabs.tabs.get(t).map(|t| t.name.clone()) else { return };
                let text = if self.tabs.add_app(t, &id) {
                    tf!("«{}» теперь во вкладке «{}»", "{} added to {}", ja: "{} を「{}」に追加しました", pt: "{} adicionado a {}", zh: "已将 {} 添加到“{}”", app.name, tab)
                } else {
                    tf!("{} уже есть во вкладке «{}»", "{} is already in {}", ja: "{} は既に「{}」にあります", pt: "{} já está em {}", zh: "{} 已在“{}”中", app.name, tab)
                };
                self.pulse = Some((t, None));
                self.say(text, None);
                self.fill();
            }
            Drop::NewTab => self.start_tab(Some(app)),
            Drop::Cell(i) => self.merge_into(i, app),
        }
    }

    /// The app joins the folder in cell `i`, or makes one with the app there (which opens to be named).
    pub(super) fn merge_into(&mut self, i: usize, app: App) {
        let (id, place) = (key_of(&app), self.place());
        match self.cells.get(i).cloned() {
            Some(Cell::App(target)) => {
                if let Some(slot) = self.tabs.merge(place, Onto::App(&key_of(&target)), &id, Self::new_folder_name()) {
                    self.fill();
                    self.open_folder(slot, true);
                }
            }
            Some(Cell::Folder { slot, name, .. }) if self.tabs.merge(place, Onto::Folder(slot), &id, "").is_some() => {
                self.say(tf!("{} теперь в папке «{}»", "{} moved to {}", ja: "{} を「{}」に移動しました", pt: "{} movido para {}", zh: "已将 {} 移到“{}”", app.name, name), None);
                self.fill();
            }
            _ => {}
        }
    }

    pub(super) fn power_menu_open(&self) -> bool {
        self.menu.as_ref().is_some_and(|m| matches!(&m.of, MenuOf::Power))
    }

    pub(super) fn open_menu(&mut self, of: MenuOf, at: (f32, f32)) {
        let rows = self.menu_of(&of);
        self.pending = None;
        self.menu = (!rows.is_empty()).then_some(Menu { of, at, rows, sub: None });
        self.keys.set(false);
    }

    /// Opens the submenu `s` of the open menu beside its row (the pointer on the row, a click or Enter on it).
    pub(super) fn open_sub(&mut self, s: SubOf) {
        let Some(of) = self.menu.as_ref().map(|m| m.of.clone()) else { return };
        let rows = self.sub_of(&of, s);
        if let Some(m) = &mut self.menu {
            m.sub = Some((s, rows));
        }
    }

    /// The pointer or the keys came to menu item `id`: its submenu opens, and the one beside another row closes.
    pub(super) fn hover_menu(&mut self, id: i32) {
        if id >= MENU_SUB {
            return;
        }
        let Some(m) = &self.menu else { return };
        match m.rows.get((id - MENU) as usize) {
            Some(MenuRow::Sub { of, .. }) => {
                let of = *of;
                if m.sub.as_ref().map(|s| s.0) != Some(of) {
                    self.open_sub(of);
                }
            }
            Some(_) => {
                if let Some(m) = &mut self.menu {
                    m.sub = None;
                }
            }
            None => {}
        }
    }

    /// The row an id of the menu (or of its submenu) stands for.
    pub(super) fn menu_row(&self, id: i32) -> Option<&MenuRow> {
        let m = self.menu.as_ref()?;
        if id >= MENU_SUB { m.sub.as_ref()?.1.get((id - MENU_SUB) as usize) } else { m.rows.get((id - MENU) as usize) }
    }

    /// The rows of a submenu of an app's menu, as the design has them.
    fn sub_of(&self, of: &MenuOf, s: SubOf) -> Vec<MenuRow> {
        let MenuOf::App(app, _) = of else { return Vec::new() };
        let item = |icon: &'static str, label: &str, act: Act| MenuRow::Item { icon, label: label.to_string(), act, danger: false, on: false, hint: "" };
        let mut v = Vec::new();
        match s {
            SubOf::Tabs => {
                for (t, tab) in self.tabs.tabs.iter().enumerate() {
                    v.push(MenuRow::Item { icon: G_TAG, label: tab.name.clone(), act: Act::ToggleTab(t, app.clone()), danger: false, on: self.tabs.has(t, &key_of(app)), hint: "" });
                }
                if !v.is_empty() {
                    v.push(MenuRow::Rule);
                }
                v.push(item(PLUS, t!("Новая вкладка с этим приложением", "New tab with this app", ja: "このアプリで新しいタブ", pt: "Nova aba com este app", zh: "用此应用新建标签页"), Act::NewTabWith(app.clone())));
            }
            SubOf::Folders => {
                for c in &self.cells {
                    if let Cell::Folder { slot, name, .. } = c {
                        v.push(item(G_FOLDER, name, Act::MoveToFolder(*slot, app.clone())));
                    }
                }
                if !v.is_empty() {
                    v.push(MenuRow::Rule);
                }
                v.push(item(G_NEW_FOLDER, t!("Новая папка с этим приложением", "New folder with this app", ja: "このアプリで新しいフォルダー", pt: "Nova pasta com este app", zh: "用此应用新建文件夹"), Act::NewFolderWith(app.clone())));
            }
        }
        v
    }

    /// "Pin to the bar" (or "Unpin from the bar" when the app is on it): the same words and glyph as the bar's own menu of a button.
    fn bar_row(&self, app: &App) -> MenuRow {
        let on = (self.bar_pinned)(app);
        MenuRow::Item { icon: if on { G_BAR_UNPIN } else { G_BAR_PIN }, label: crate::pins::pin_bar_label(on).to_string(), act: Act::BarPin(app.clone()), danger: false, on: false, hint: "" }
    }

    fn start_pin_row(&self, app: &App) -> MenuRow {
        let label = if apps::start_pinned(&key_of(app)) {
            t!("Убрать из Пуска", "Remove from Start", ja: "スタートから削除", pt: "Remover do Iniciar", zh: "从开始菜单移除")
        } else {
            t!("Добавить в Пуск", "Add to Start", ja: "スタートに追加", pt: "Adicionar ao Iniciar", zh: "添加到开始菜单")
        };
        MenuRow::Item { icon: G_PIN, label: label.to_string(), act: Act::Pin(app.clone()), danger: false, on: false, hint: "" }
    }

    /// The rows of a menu, as the design lists them (an app of the grid: Open, two submenus, Uninstall; an app the search found: the
    /// flat menu with as administrator, the file's place, the pin and the tabs).
    fn menu_of(&self, of: &MenuOf) -> Vec<MenuRow> {
        let item = |icon: &'static str, label: &str, act: Act| MenuRow::Item { icon, label: label.to_string(), act, danger: false, on: false, hint: "" };
        let uninstall = |app: &App, r: Removal| MenuRow::Item { icon: G_TRASH, label: t!("Удалить", "Uninstall", ja: "アンインストール", pt: "Desinstalar", zh: "卸载").to_string(), act: Act::Uninstall(app.clone(), r), danger: true, on: false, hint: "" };
        let rename = t!("Переименовать", "Rename", ja: "名前の変更", pt: "Renomear", zh: "重命名");
        let open = t!("Открыть", "Open", ja: "開く", pt: "Abrir", zh: "打开");
        match of {
            MenuOf::Power => vec![
                item(crate::menus::LOCK, t!("Блокировка", "Lock", ja: "ロック", pt: "Bloquear", zh: "锁定"), Act::Power(PowerAction::Lock)),
                item(crate::menus::MOON, t!("Сон", "Sleep", ja: "スリープ", pt: "Suspender", zh: "睡眠"), Act::Power(PowerAction::Sleep)),
                item(icons::RESTART, t!("Перезагрузка", "Restart", ja: "再起動", pt: "Reiniciar", zh: "重启"), Act::Power(PowerAction::Restart)),
                item(icons::POWER, t!("Завершение работы", "Shut down", ja: "シャットダウン", pt: "Desligar", zh: "关机"), Act::Power(PowerAction::Shutdown)),
            ],
            // an app of the grid: Open, its tabs and folders in submenus, and Uninstall (the design's menu)
            MenuOf::App(app, in_folder) => {
                let mut v = vec![item(G_OPEN, open, Act::Open(app.clone()))];
                let n = (0..self.tabs.tabs.len()).filter(|&t| self.tabs.has(t, &key_of(app))).count();
                v.push(MenuRow::Sub { icon: G_TAG, label: t!("Показывать во вкладках", "Show in tabs", ja: "タブに表示", pt: "Mostrar nas abas", zh: "显示在标签页中").to_string(), note: if n > 0 { n.to_string() } else { String::new() }, of: SubOf::Tabs });
                match in_folder {
                    Some(slot) => v.push(item(G_OUT, t!("Убрать из папки", "Remove from folder", ja: "フォルダーから出す", pt: "Remover da pasta", zh: "移出文件夹"), Act::RemoveFromFolder(*slot, app.clone()))),
                    None => v.push(MenuRow::Sub { icon: G_FOLDER, label: t!("Переместить в папку", "Move to folder", ja: "フォルダーに移動", pt: "Mover para a pasta", zh: "移到文件夹").to_string(), note: String::new(), of: SubOf::Folders }),
                }
                v.push(self.start_pin_row(app));
                v.push(self.bar_row(app));
                // a destructive row stands apart, in the danger colour (as "Delete tab" does)
                if let Some(r) = (self.removal)(app) {
                    v.push(MenuRow::Rule);
                    v.push(uninstall(app, r));
                }
                v
            }
            // an app the search found: what the old Start menu offered, then the tabs as rows, then Uninstall
            MenuOf::Hit(app) => {
                let mut v = vec![MenuRow::Item { icon: G_OPEN, label: open.to_string(), act: Act::Open(app.clone()), danger: false, on: false, hint: "\u{21b5}" }];
                // a game is started by Steam: no "as administrator" for it, but its folder can be shown
                if apps::is_file(app) {
                    v.push(item(G_SHIELD, t!("Запуск от имени администратора", "Run as administrator", ja: "管理者として実行", pt: "Executar como administrador", zh: "以管理员身份运行"), Act::Admin(app.clone())));
                }
                if apps::has_place(app) {
                    v.push(item(G_REVEAL, t!("Расположение файла", "Open file location", ja: "ファイルの場所を開く", pt: "Abrir local do arquivo", zh: "打开文件所在位置"), Act::Reveal(app.clone())));
                }
                v.push(self.start_pin_row(app));
                v.push(self.bar_row(app));
                if !self.tabs.tabs.is_empty() {
                    v.push(MenuRow::Rule);
                    v.push(MenuRow::Head(t!("Показывать во вкладках", "Show in tabs", ja: "タブに表示", pt: "Mostrar nas abas", zh: "显示在标签页中").to_string()));
                    v.extend(self.sub_of(&MenuOf::App(app.clone(), None), SubOf::Tabs).into_iter().take(self.tabs.tabs.len()));
                }
                if let Some(r) = (self.removal)(app) {
                    v.push(MenuRow::Rule);
                    v.push(uninstall(app, r));
                }
                v
            }
            MenuOf::Folder(slot) => vec![
                item(G_OPEN, open, Act::OpenFolder(*slot)),
                item(G_PEN, rename, Act::RenameFolder(*slot)),
                MenuRow::Rule,
                item(G_UNPACK, t!("Расформировать папку", "Unpack folder", ja: "フォルダーを解除", pt: "Desfazer pasta", zh: "解散文件夹"), Act::Unpack(*slot)),
            ],
            MenuOf::Tab(t) => {
                let mut v = vec![
                    item(G_PEN, rename, Act::RenameTab(*t)),
                    item(G_GRID, t!("Выбрать приложения", "Choose apps", ja: "アプリを選択", pt: "Escolher apps", zh: "选择应用"), Act::ChooseApps(*t)),
                ];
                if *t > 0 {
                    v.push(item(G_LEFT, t!("Сдвинуть влево", "Move left", ja: "左へ移動", pt: "Mover para a esquerda", zh: "左移"), Act::MoveTab(*t, -1)));
                }
                if t + 1 < self.tabs.tabs.len() {
                    v.push(item(G_RIGHT, t!("Сдвинуть вправо", "Move right", ja: "右へ移動", pt: "Mover para a direita", zh: "右移"), Act::MoveTab(*t, 1)));
                }
                v.push(MenuRow::Rule);
                v.push(MenuRow::Item { icon: G_TRASH, label: t!("Удалить вкладку", "Delete tab", ja: "タブを削除", pt: "Excluir aba", zh: "删除标签页").to_string(), act: Act::DeleteTab(*t), danger: true, on: false, hint: "" });
                v
            }
            MenuOf::Tabs => vec![item(PLUS, t!("Новая вкладка", "New tab", ja: "新しいタブ", pt: "Nova aba", zh: "新建标签页"), Act::NewTab)],
            MenuOf::Desk(i) => {
                let mut v = vec![item(G_PICTURE, super::taskview::choose_label(), Act::DeskWall(*i))];
                if self.desks.get(*i).is_some_and(|d| d.own_wall) {
                    v.push(item(G_MAIN_PICTURE, super::taskview::main_label(), Act::DeskMainWall(*i)));
                }
                v
            }
        }
    }

    pub(super) fn act(&mut self, act: Act, cx: &mut Cx) {
        let place = self.place();
        // a tick in "Show in tabs" leaves the menu open, to tick another
        let menu = self.menu.take();
        self.pending = None; // a choice of anything else cancels a lookup that is still out
        match act {
            // Neither tests nor the panel renderer may perform a real power action.
            Act::Power(_) if self.fixed => cx.close(),
            // Only selecting an action closes Start. Restart and Shutdown keep the existing confirmation.
            Act::Power(action) => cx.close_then(move || match action {
                PowerAction::Lock => apps::lock(),
                PowerAction::Sleep => apps::sleep(),
                // SAFETY: the callback runs on the bar's panel thread.
                PowerAction::Restart => unsafe { crate::power_click(crate::POW_R) },
                PowerAction::Shutdown => unsafe { crate::power_click(crate::POW_S) },
            }),
            Act::DeskWall(i) => {
                let on = self.on_desk.clone();
                cx.close_then(move || on(DeskPick::Wallpaper(i)));
            }
            Act::DeskMainWall(i) => {
                let on = self.on_desk.clone();
                cx.close_then(move || on(DeskPick::MainWallpaper(i)));
            }
            Act::Open(app) => self.launch(app, cx),
            Act::Admin(_) | Act::Reveal(_) | Act::Pin(_) if self.fixed => cx.close(),
            Act::Admin(app) => cx.close_then(move || apps::launch_admin(&app)),
            Act::Reveal(app) => cx.close_then(move || apps::reveal(&app)),
            Act::Uninstall(..) if self.fixed => cx.close(),
            // Steam's own window asks for the confirmation: nothing of ours in between
            Act::Uninstall(_, Removal::Steam(id)) => cx.close_then(move || crate::uninstall::steam_remove(id)),
            Act::Uninstall(app, Removal::Store(family)) => cx.close_then(move || {
                // SAFETY: on the bar's thread, which opens its panels.
                unsafe { crate::remove_confirm(app.name, family) }
            }),
            // a worker reads the registry and the disk; the launcher stays up until it answers (`tick`), then closes and does what the
            // answer says: the uninstaller, Settings, or the bar's card
            Act::Uninstall(app, Removal::Desktop(target)) => self.pending = Some((app.name.clone(), crate::uninstall::lookup(&app, &target))),
            Act::Pin(app) => {
                apps::start_toggle(&key_of(&app));
                self.update();
            }
            // the bar's own list, as its own menu changes it; the bar shows the change at once
            Act::BarPin(app) => {
                (self.bar_pin)(&app);
                self.update();
            }
            Act::ToggleTab(t, app) => {
                self.tabs.toggle_app(t, &key_of(&app));
                self.fill();
                if let Some(m) = menu {
                    let sub = m.sub.map(|s| s.0);
                    self.open_menu(m.of, m.at);
                    if let Some(s) = sub {
                        self.open_sub(s);
                    }
                }
            }
            Act::MoveToFolder(slot, app) => {
                if let Some(i) = self.folder_cell(slot).map(|f| f.0) {
                    self.merge_into(i, app);
                }
            }
            Act::NewFolderWith(app) => {
                if let Some(slot) = self.tabs.new_folder_with(place, &key_of(&app), Self::new_folder_name()) {
                    self.fill();
                    self.open_folder(slot, true);
                }
            }
            Act::NewTabWith(app) => self.start_tab(Some(app)),
            Act::RemoveFromFolder(slot, app) => {
                self.tabs.remove_from_folder(place, slot, &key_of(&app));
                self.fill();
            }
            Act::OpenFolder(slot) => self.open_folder(slot, false),
            Act::RenameFolder(slot) => self.open_folder(slot, true),
            Act::Unpack(slot) => {
                self.tabs.unpack(place, slot);
                self.folder = None;
                self.fill();
            }
            Act::RenameTab(t) => self.rename_tab(t),
            Act::ChooseApps(t) => {
                self.picking = Some(t);
                self.show_tab(Some(t));
            }
            Act::MoveTab(t, dir) => {
                if let Some(to) = self.tabs.move_tab(t, dir) {
                    // the tab that is shown stays the one that is shown
                    self.tab = self.tab.map(|cur| if cur == t { to } else if cur == to { t } else { cur });
                    self.lay_chips();
                }
            }
            Act::DeleteTab(t) => self.delete_tab(t),
            Act::NewTab => self.start_tab(None),
        }
    }

    pub(super) fn rename_tab(&mut self, t: usize) {
        let Some(name) = self.tabs.tabs.get(t).map(|t| t.name.clone()) else { return };
        (self.edit, self.all, self.menu) = (Edit::Rename { tab: t, name }, true, None);
        self.lay_chips();
    }

    pub(super) fn delete_tab(&mut self, t: usize) {
        let Some(gone) = self.tabs.delete_tab(t) else { return };
        let text = tf!("Вкладка «{}» удалена", "Tab “{}” deleted", ja: "タブ「{}」を削除しました", pt: "Aba “{}” excluída", zh: "已删除标签页“{}”", gone.name);
        self.say(text, Some((t, gone)));
        let shown = match self.tab {
            Some(cur) if cur == t => None,
            Some(cur) if cur > t => Some(cur - 1),
            cur => cur,
        };
        self.picking = None;
        self.show_tab(shown);
    }

    pub(super) fn undo(&mut self) {
        if let Some((at, tab)) = self.toast.take().and_then(|t| t.undo) {
            let at = self.tabs.restore_tab(at, tab);
            self.pulse = Some((at, None));
            self.show_tab(Some(at));
        }
    }
}
