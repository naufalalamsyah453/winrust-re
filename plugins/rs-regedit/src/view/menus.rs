//! The menus: what each one holds, and what a row of one does.
use super::*;

impl View {

    pub(super) fn new_rows(first: usize) -> Vec<MenuItem> {
        let mut v = vec![MenuItem::new(texts::new()).disabled(true)];
        v.extend(texts::new_items().iter().enumerate().map(|(i, t)| MenuItem::new(*t).value(first + i)));
        v
    }

    pub(super) fn menu_items(&self, tag: u32) -> Vec<MenuItem> {
        let has_val = self.on_vals && self.sel.is_some();
        let modify = MenuItem::new(texts::modify()).kbd("Enter").value(C_MODIFY).disabled(!has_val);
        let rename = MenuItem::new(texts::rename()).kbd("F2").value(C_RENAME);
        let delete = MenuItem::new(texts::delete()).kbd("Del").value(C_DELETE).danger();
        let perms = MenuItem::new(texts::permissions()).value(C_PERMS);
        let copy = MenuItem::new(texts::copy_path()).value(C_COPY_PATH);
        let export = MenuItem::new(texts::export()).value(C_EXPORT);
        let fav = self.is_fav();
        match tag {
            MENU_FILE => {
                let mut v = Vec::new();
                if !self.admin {
                    v.extend([MenuItem::new(texts::admin()).value(C_ADMIN), MenuItem::sep()]);
                }
                v.extend([MenuItem::new(texts::refresh()).kbd("F5").value(C_REFRESH), MenuItem::sep(), MenuItem::new(texts::import()).value(C_IMPORT), export, MenuItem::sep(), MenuItem::new(texts::backups_menu()).value(C_BAKS)]);
                v
            }
            MENU_EDIT => {
                let mut v = vec![modify, rename, delete, MenuItem::sep(), perms, copy, MenuItem::sep()];
                v.extend(Self::new_rows(C_NEW));
                v
            }
            MENU_FAV => {
                let mut v = vec![MenuItem::new(texts::fav_this(fav)).value(C_FAV), MenuItem::sep()];
                if self.favs.is_empty() {
                    v.push(MenuItem::new(texts::nothing_yet()).disabled(true));
                }
                v.extend(self.favs.iter().enumerate().map(|(i, p)| MenuItem::new(model::short(p)).value(C_FAV_GO + i)));
                v
            }
            MENU_KEY => vec![MenuItem::new(texts::new_key_menu()).value(C_NEW), rename, delete, MenuItem::sep(), copy, export, perms, MenuItem::new(texts::fav_short(fav)).value(C_FAV)],
            MENU_VAL => vec![modify, rename, delete, MenuItem::sep(), MenuItem::new(texts::copy_name()).value(C_COPY_NAME), MenuItem::new(texts::copy_data()).value(C_COPY_DATA)],
            _ => Self::new_rows(C_NEW),
        }
    }

    pub(super) fn open_menu(&self, tag: u32, at: Rect, cx: &mut Cx) {
        cx.menu(tag, self.menu_items(tag), at);
    }

    pub(super) fn run(&mut self, c: usize, cx: &mut Cx) {
        match c {
            C_ADMIN => self.elevate(cx),
            C_REFRESH => {
                self.refresh();
                toast(cx, texts::refreshed());
            }
            C_IMPORT => self.open_import(cx),
            C_EXPORT => self.export(cx),
            C_BAKS => self.dlg = Some(Dlg::Backups),
            C_MODIFY => {
                if let Some(n) = self.sel.clone() {
                    self.edit(&n, cx);
                }
            }
            C_RENAME => self.ask_rename(cx),
            C_DELETE => self.ask_delete(cx),
            C_PERMS => self.dlg = Some(Dlg::Perms(self.reg.access(&self.key))),
            C_COPY_PATH => {
                cx.set_clipboard_text(self.key.clone());
                toast(cx, texts::path_copied());
            }
            C_FAV => self.toggle_fav(cx),
            C_COPY_NAME => {
                if let Some(v) = self.sel_value() {
                    cx.set_clipboard_text(v.name.clone());
                    toast(cx, texts::name_copied());
                }
            }
            C_COPY_DATA => {
                if let Some(v) = self.sel_value() {
                    cx.set_clipboard_text(model::data_text(v).unwrap_or_default());
                    toast(cx, texts::data_copied());
                }
            }
            c if (C_NEW..C_NEW + 7).contains(&c) => self.ask_new(c - C_NEW, cx),
            c if c >= C_FAV_GO => {
                if let Some(p) = self.favs.get(c - C_FAV_GO).cloned() {
                    if self.reg.exists(&p) { self.go(&p, None) } else { toast(cx, texts::no_such_key()) }
                }
            }
            _ => {}
        }
    }

    /// The text field an item is, if it is one.
    pub(super) fn field_mut(&mut self, id: Id) -> Option<&mut TextField> {
        match id {
            ID_ADDR => Some(&mut self.addr),
            ID_FIND_FIELD => self.find.as_mut().map(|f| &mut f.tf),
            _ => self.dlg.as_mut().and_then(|d| d.field_mut(id)),
        }
    }
}
