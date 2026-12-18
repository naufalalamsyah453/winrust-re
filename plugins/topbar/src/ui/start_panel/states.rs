//! The design's states of the launcher by name, for the previews and the tests.
use super::*;

impl StartPanel {
    // ---- the states of the previews ----

    /// Puts the launcher in one of the design's states by name, for `--render-panel start state=<name>` (the data is the
    /// renderer's: this only moves the view). An unknown name leaves it as it opened.
    #[must_use]
    pub fn in_state(mut self, state: &str) -> Self {
        let app = |p: &Self, name: &str| p.base.iter().find(|a| a.name == name).cloned();
        let tab = |p: &Self, name: &str| p.tabs.tabs.iter().position(|t| t.name == name);
        let cell = |p: &Self, name: &str| {
            p.cells.iter().position(|c| match c {
                Cell::App(a) => a.name == name,
                Cell::Folder { name: n, .. } => n == name,
            })
        };
        let middle = |p: &Self, i: usize| {
            let r = p.lay.cell(i, p.page as f32);
            (r.cx(), r.y + 45.0)
        };
        match state {
            "tab" => self.show_tab(tab(&self, "Work")),
            "picker" => {
                self.picking = tab(&self, "Craft");
                let t = self.picking;
                self.show_tab(t);
            }
            "empty" => self.show_tab(tab(&self, "Games")),
            "newtab" => {
                self.start_tab(None);
                self.edit = Edit::NewTab { name: "Games".into(), with: None };
                self.lay_chips();
            }
            "rename" => {
                if let Some(t) = tab(&self, "Craft") {
                    self.rename_tab(t);
                    (self.edit, self.all) = (Edit::Rename { tab: t, name: "Design".into() }, false);
                    self.lay_chips();
                }
            }
            "drag-tab" | "drag-app" => {
                if let (Some(i), Some(app)) = (cell(&self, "Paint"), app(&self, "Paint")) {
                    let (over, at) = if state == "drag-tab" {
                        let t = tab(&self, "Work").unwrap_or(0);
                        (Drop::Tab(t), self.chip(t + 1).map_or((0.0, 0.0), |r| (r.cx() + 14.0, r.cy() + 26.0)))
                    } else {
                        let to = cell(&self, "Photos").unwrap_or(0);
                        let m = middle(&self, to);
                        (Drop::Cell(to), (m.0 + 22.0, m.1 + 16.0))
                    };
                    self.drag = Some(Drag { cell: i, app, from: Some(middle(&self, i)), at, live: true, over: Some(over) });
                }
            }
            "folder" => {
                if let Some(Cell::Folder { slot, .. }) = cell(&self, "Craft").map(|i| self.cells[i].clone()) {
                    self.open_folder(slot, false);
                }
            }
            "folder-new" => {
                if let (Some(to), Some(app)) = (cell(&self, "Photos"), app(&self, "Paint")) {
                    self.merge_into(to, app);
                }
            }
            "menu-power" => self.open_menu(MenuOf::Power, (0.0, 0.0)),
            "menu-power-compact" => {
                self.compact = true;
                self.compact_all = false;
                self.pinned_home = true;
                self.open_menu(MenuOf::Power, (0.0, 0.0));
            }
            "menu-app" | "menu-app-pinned" | "menu-uninstall" | "menu-app-tabs" | "menu-app-folders" => {
                // the made-up bar has Paint on it for the "pinned" picture: its row reads "Unpin from the bar"
                if state == "menu-app-pinned" {
                    self.bar_pinned = |a| a.name == "Paint";
                }
                if state != "menu-app" && state != "menu-app-pinned" {
                    // the made-up apps have no machine to ask: this one is taken for a desktop app that may be removed
                    self.removal = |_| Some(Removal::Desktop(String::new()));
                }
                if let (Some(i), Some(app)) = (cell(&self, "Paint"), app(&self, "Paint")) {
                    let m = middle(&self, i);
                    self.open_menu(MenuOf::App(app, None), (m.0 + 16.0, m.1 + 12.0));
                    match state {
                        "menu-app-tabs" => self.open_sub(SubOf::Tabs),
                        "menu-app-folders" => self.open_sub(SubOf::Folders),
                        _ => {}
                    }
                }
            }
            // the menu of an app the search found (the first hit of "paint")
            "menu-hit" | "menu-hit-pinned" => {
                if state == "menu-hit-pinned" {
                    self.bar_pinned = |a| a.name == "Paint";
                }
                self.removal = |_| Some(Removal::Desktop(String::new()));
                self.focus = true;
                self.set_query("paint".to_string());
                if let Some(r) = self.spots.first().copied() {
                    self.hit_menu(0, (r.x + 150.0, self.list_view().y + r.cy() + 10.0)); // on the top hit's card
                }
            }
            // a Steam game: its menu in the grid (Open, tabs, folders, the bar, Uninstall that is Steam's own), and on the search's card
            "menu-game" | "menu-hit-game" => {
                self.removal = |a| apps::steam_id(&a.path).map(Removal::Steam);
                if state == "menu-game" {
                    if let (Some(i), Some(app)) = (cell(&self, "Ember Grove"), app(&self, "Ember Grove")) {
                        let m = middle(&self, i);
                        self.open_menu(MenuOf::App(app, None), (m.0 + 16.0, m.1 + 12.0));
                    }
                } else {
                    self.focus = true;
                    self.set_query("ember".to_string());
                    if let Some(r) = self.spots.first().copied() {
                        self.hit_menu(0, (r.x + 150.0, self.list_view().y + r.cy() + 10.0));
                    }
                }
            }
            "menu-folder" => {
                if let Some((i, Cell::Folder { slot, .. })) = cell(&self, "Craft").map(|i| (i, self.cells[i].clone())) {
                    let m = middle(&self, i);
                    self.open_menu(MenuOf::Folder(slot), (m.0 + 16.0, m.1 + 12.0));
                }
            }
            "menu-tab" => {
                if let Some(t) = tab(&self, "Developer") {
                    let at = self.chip(t + 1).map_or((0.0, 0.0), |r| (r.cx(), r.cy() + 8.0));
                    self.open_menu(MenuOf::Tab(t), at);
                }
            }
            "recent" | "recent-img" => {
                self.recent_view = true;
                self.recent_filter = if state == "recent" { 0 } else { 2 };
            }
            "kb" => {
                self.keys.set(true);
            }
            "toast" => {
                if let Some(t) = tab(&self, "Games").or(Some(0)).filter(|&t| t < self.tabs.tabs.len()) {
                    self.delete_tab(t);
                }
                if let Some(t) = &mut self.toast {
                    t.still = true;
                }
            }
            _ => {}
        }
        self
    }

    /// The search kept to one kind by name (`apps`, `files`, `settings`, `actions`), for `--render-panel start q=.. scope=<name>`;
    /// `sel=<n>` has the keys on item `n` of the list.
    #[must_use]
    pub fn scoped(mut self, scope: &str, sel: usize) -> Self {
        let kind = ["apps", "files", "settings", "actions"].iter().position(|s| *s == scope).map(|i| query::Kind::ALL[i]);
        if kind.is_some() {
            self.set_scope(kind);
        }
        self.sel = sel.min(self.found.flat.len().saturating_sub(1));
        self
    }

    /// The launcher with `q` typed into its field (the previews).
    #[must_use]
    pub fn typed(mut self, q: &str) -> Self {
        if !q.is_empty() {
            self.focus = true;
            self.set_query(q.to_string());
        }
        self
    }
}
