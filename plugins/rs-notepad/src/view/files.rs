//! Opening, saving and closing, with the questions on the way, the drafts and printing. Nothing here throws a text away without an answer.
use std::path::{Path, PathBuf};
use std::sync::Arc;

use winrust_ui::frame::Cx;
use winrust_ui::widgets::overlay::Dialog;

use super::{After, Ask, M_PRINTED, T_RESTORE, View, PickerFlow, PickPurpose, PickChoice, PickMode, Picker, SaveTarget, TEXT};
use crate::doc::Doc;
use crate::drafts::Draft;
use crate::encoding::{Enc, Format, Lost};
use crate::save::{LIMIT, OpenError, Stamp};

/// Toasts stand this far from the bottom: over the status bar.
pub const TOAST: f32 = 44.0;

/// `C:\…\explorer.exe` for a path of more than two parts.
pub fn short(p: &Path) -> String {
    let s = p.to_string_lossy();
    let parts: Vec<&str> = s.split('\\').collect();
    if s.starts_with("\\\\") || parts.len() < 4 { s.into_owned() } else { format!("{}\\…\\{}", parts[0], parts[parts.len() - 1]) }
}

fn same(a: &Path, b: &Path) -> bool {
    a.as_os_str().to_string_lossy().to_lowercase() == b.as_os_str().to_string_lossy().to_lowercase()
}

/// Russian's three forms of a counted word.
pub fn ru(n: usize, one: &'static str, few: &'static str, many: &'static str) -> &'static str {
    match (n % 10, n % 100) {
        (_, 11..=14) => many,
        (1, _) => one,
        (2..=4, _) => few,
        _ => many,
    }
}

/// Windows' words for an error, without Rust's "(os error 5)".
fn why(e: &std::io::Error) -> String {
    let s = e.to_string();
    s.split(" (os error").next().unwrap_or_default().to_owned()
}

fn cancel() -> &'static str {
    t!("Отмена", "Cancel", ja: "キャンセル", pt: "Cancelar", zh: "取消")
}

/// A dialog of this window: the buttons from the left, the last one does it. `apart`: the first stands alone; the one after it is Cancel.
fn dialog(title: String, text: String, buttons: &[&str], apart: bool) -> Dialog {
    let mut d = Dialog::new(title, text, buttons);
    (d.width, d.apart, d.cancel) = (420.0, apart, usize::from(apart));
    d
}

impl View {
    fn at(&self, id: u32) -> Option<usize> {
        self.docs.iter().position(|d| d.id == id)
    }

    // -----------------------------------------------------------------------------------------------------------------
    // opening

    /// The window is on the screen: the files of the command line, then what an earlier one left.
    pub(super) fn begin(&mut self, cx: &mut Cx) {
        let files = std::mem::take(&mut self.env.files);
        let plain = files.is_empty();
        for p in files {
            self.open_start(p, cx);
        }
        let waiting = self.env.drafts.as_ref().and_then(|d| d.lock().ok()).is_some_and(|d| d.waiting());
        if waiting && plain {
            self.restore();
        } else if waiting {
            // started for a file: the old texts are offered, they do not push in
            let text = t!("Есть несохранённый текст с прошлого раза", "There is unsaved text from last time", ja: "前回の未保存のテキストがあります", pt: "Há texto não salvo da última vez", zh: "有上次未保存的文本");
            cx.toast_action(text, t!("Вернуть", "Restore", ja: "復元", pt: "Restaurar", zh: "恢复"), T_RESTORE, TOAST);
        }
    }
    /// A path of the command line: one that has no file may be a `.txt` named without its extension, or a file to be made.
    fn open_start(&mut self, p: PathBuf, cx: &mut Cx) {
        let p = std::path::absolute(&p).unwrap_or(p);
        if p.exists() {
            return self.open_all(vec![p], cx);
        }
        if p.extension().is_none() {
            let txt = p.with_extension("txt");
            if txt.exists() {
                return self.open_all(vec![txt], cx);
            }
        }
        let name = p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned();
        let d = dialog(
            tf!("Файла «{name}» нет", "“{name}” doesn’t exist", ja: "「{name}」は存在しません", pt: "“{name}” não existe", zh: "“{name}”不存在"),
            t!("Создать его?", "Create it?", ja: "作成しますか？", pt: "Criar o arquivo?", zh: "要创建它吗？").to_owned(),
            &[cancel(), t!("Создать", "Create", ja: "作成", pt: "Criar", zh: "创建")],
            false,
        );
        self.put(Ask::Create { path: p }, d, cx);
    }

    /// Opens files in tabs; one that is open comes to the front. What cannot be opened is said, and costs nothing else.
    pub(super) fn open_all(&mut self, files: Vec<PathBuf>, cx: &mut Cx) {
        for p in files {
            let p = std::path::absolute(&p).unwrap_or(p);
            if let Some(i) = self.docs.iter().position(|d| d.path.as_ref().is_some_and(|q| same(q, &p))) {
                self.show(i);
                continue;
            }
            match Doc::open(0, &p, self.env.force) {
                Ok(d) => {
                    self.add(d);
                }
                Err(e) => cx.toast_at(refused(&p, &e), None, TOAST),
            }
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // saving

    /// Saves tab `i` (`other`: under a name that is asked for), then goes on with `after`.
    pub(super) fn save(&mut self, i: usize, other: bool, after: After, cx: &mut Cx) {
        let d = &self.docs[i];
        if let Some(path)=d.path.as_ref().filter(|_|!other).cloned() {
            return self.write(i,path,after,false,None,cx);
        }
        if !self.env.live { return self.stop_closing(); }
        let name=d.path.clone().unwrap_or_else(||PathBuf::from(format!("{}.txt",d.name())));
        let id=d.id;
        self.begin_picker(PickPurpose::Save{id,after,name},cx);
    }

    pub(super) fn begin_picker(&mut self,purpose:PickPurpose,cx:&mut Cx) {
        if self.picker.is_some() || self.ask.is_some() { return; }
        self.pull=None;
        let picker=match &purpose {
            PickPurpose::Open{near} => Picker::new(PickMode::Open,near.as_deref(),None,cx),
            PickPurpose::Save{name,..} => Picker::new(PickMode::Save,Some(name),Some(name),cx),
        };
        self.picker=Some(PickerFlow{picker,purpose});
        self.arm(cx);cx.invalidate();
    }
    pub(super) fn finish_picker(&mut self,choice:PickChoice,cx:&mut Cx) {
        let Some(flow)=self.picker.take() else { return };
        cx.focus(TEXT);
        match (flow.purpose,choice) {
            (PickPurpose::Open{..},PickChoice::Open(paths))=>self.open_all(paths,cx),
            (PickPurpose::Open{near},PickChoice::System)=>{
                let files=crate::shell::open(self.hwnd,near.as_deref());self.open_all(files,cx);
            }
            (PickPurpose::Save{id,after,..},PickChoice::Save(path))=>{
                let Some(i)=self.at(id)else{self.stop_closing();return};
                match SaveTarget::capture(&path){
                    Ok(target @ SaveTarget::New(_))=>self.write(i,path,after,false,Some(target),cx),
                    Ok(target @ SaveTarget::Existing(_))=>{
                        let q=dialog("Replace this file?".into(),format!("{}\nThe current contents will be replaced.",path.display()),&[cancel(),"Replace"],false);
                        self.put(Ask::PickOverwrite{id,path,after,target},q,cx);
                    }
                    Err(e)=>{cx.toast_at(format!("Cannot save here: {e}"),None,TOAST);self.stop_closing();}
                }
            }
            (PickPurpose::Save{id,after,name},PickChoice::System)=>{
                if let (Some(i),Some(path))=(self.at(id),crate::shell::save(self.hwnd,&name)){
                    self.write(i,path,after,false,None,cx);
                }else{self.stop_closing();}
            }
            (PickPurpose::Save{..},_)=>self.stop_closing(),
            _=>{}
        }
        self.sync(cx);
    }

    /// `over`: the user knows that another program changed the file.
    fn write(&mut self, i: usize, path: PathBuf, after: After, over: bool, target: Option<SaveTarget>, cx: &mut Cx) {
        let d = &mut self.docs[i];
        let (id, name) = (d.id, d.name());
        let own = d.path.as_ref().is_some_and(|p| same(p, &path));
        // one that is gone is simply made again
        if own && !over && d.changed_outside() && path.exists() {
            let q = dialog(
                tf!("Файл «{name}» изменила другая программа", "“{name}” was changed by another program", ja: "「{name}」は別のプログラムによって変更されました", pt: "“{name}” foi alterado por outro programa", zh: "“{name}”已被其他程序更改"),
                t!("Если сохранить, её изменения пропадут.", "If you save, its changes are lost.", ja: "保存すると、その変更は失われます。", pt: "Se você salvar, as alterações dele serão perdidas.", zh: "如果保存，其更改将会丢失。").to_owned(),
                &[cancel(), t!("Сохранить", "Save", ja: "保存", pt: "Salvar", zh: "保存")],
                false,
            );
            return self.put(Ask::Over { id, path, after, target }, q, cx);
        }
        let (bytes, lost) = d.bytes();
        if lost.count > 0 && !d.lossy {
            let q = lossy(&lost, d.format.enc);
            return self.put(Ask::Lossy { id, path, after, target }, q, cx);
        }
        match d.write_to(&path, &bytes, target) {
            Ok(()) => {
                let name = d.name();
                self.forget_draft(id);
                let n = lost.count;
                let said = if n > 0 {
                    let k = ru(n, "знака", "знаков", "знаков");
                    let s = if n == 1 { "" } else { "s" };
                    tf!("Сохранено с потерей {n} {k}", "Saved, {n} character{s} were lost", ja: "保存しました。{n} 文字が失われました", pt: "Salvo, {n} caractere{s} perdido{s}", zh: "已保存，丢失了 {n} 个字符")
                } else {
                    tf!("Сохранено: {name}", "Saved {name}", ja: "保存しました: {name}", pt: "Salvo: {name}", zh: "已保存：{name}")
                };
                cx.toast_at(said, None, TOAST);
                self.goes_on(id, after, cx);
            }
            Err(e) => {
                let file = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                let q = dialog(
                    tf!("Не удалось сохранить «{file}»", "“{file}” wasn’t saved", ja: "「{file}」を保存できませんでした", pt: "“{file}” não foi salvo", zh: "未能保存“{file}”"),
                    why(&e),
                    &[cancel(), t!("Сохранить как…", "Save as…", ja: "名前を付けて保存…", pt: "Salvar como…", zh: "另存为…")],
                    false,
                );
                self.put(Ask::Failed { id, after }, q, cx);
            }
        }
    }
    /// The tab is saved, or its changes may go.
    fn goes_on(&mut self, id: u32, after: After, cx: &mut Cx) {
        match after {
            After::Stay => {}
            After::CloseTab => self.remove(id),
            After::CloseWindow => {
                if self.may_close(cx) {
                    cx.close_window();
                }
            }
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // closing

    pub(super) fn close_tab(&mut self, i: usize, cx: &mut Cx) {
        let Some(d) = self.docs.get(i) else { return };
        let id = d.id;
        if d.dirty() {
            self.show(i);
            self.ask_save(id, After::CloseTab, cx);
        } else {
            self.remove(id);
        }
    }
    fn ask_save(&mut self, id: u32, after: After, cx: &mut Cx) {
        let name = self.at(id).map_or_else(String::new, |i| self.docs[i].name());
        let q = dialog(
            tf!("Сохранить изменения в «{name}»?", "Save changes to “{name}”?", ja: "「{name}」への変更を保存しますか？", pt: "Salvar as alterações em “{name}”?", zh: "要保存对“{name}”的更改吗？"),
            t!("Если закрыть вкладку без сохранения, изменения пропадут.", "If you close the tab without saving, your changes are lost.", ja: "保存せずにタブを閉じると、変更は失われます。", pt: "Se você fechar a guia sem salvar, as alterações serão perdidas.", zh: "如果不保存就关闭标签页，更改将会丢失。").to_owned(),
            &[t!("Не сохранять", "Don’t save", ja: "保存しない", pt: "Não salvar", zh: "不保存"), cancel(), t!("Сохранить", "Save", ja: "保存", pt: "Salvar", zh: "保存")],
            true,
        );
        self.put(Ask::Save { id, after }, q, cx);
    }
    fn remove(&mut self, id: u32) {
        let Some(i) = self.at(id) else { return };
        self.forget_draft(id);
        self.docs.remove(i);
        if self.docs.is_empty() {
            self.add_empty();
            return;
        }
        if self.cur > i || self.cur == self.docs.len() {
            self.cur -= 1;
        }
        self.switched();
    }
    fn stop_closing(&mut self) {
        self.discard.clear();
    }
    /// Asks about the next tab with changes; true when none is left.
    pub(super) fn may_close(&mut self, cx: &mut Cx) -> bool {
        if let Some(i) = self.docs.iter().position(|d| d.dirty() && !self.discard.contains(&d.id)) {
            self.show(i);
            let id = self.docs[i].id;
            self.ask_save(id, After::CloseWindow, cx);
            cx.invalidate();
            return false;
        }
        self.leave = true;
        for i in 0..self.docs.len() {
            self.forget_draft(self.docs[i].id);
        }
        true
    }

    // -----------------------------------------------------------------------------------------------------------------
    // the files of other programs

    /// The window came to the front: files that others changed or removed are asked about, one at a time.
    pub(super) fn check_files(&mut self, cx: &mut Cx) {
        if self.ask.is_some() || self.picker.is_some() || self.leave {
            return;
        }
        let Some(i) = self.docs.iter().position(Doc::changed_outside) else { return };
        self.show(i);
        let d = &self.docs[i];
        let (id, name) = (d.id, d.name());
        if d.path.as_ref().is_some_and(|p| Stamp::of(p).is_some()) {
            let text = if d.dirty() {
                t!("Загрузить его заново? Ваши несохранённые изменения пропадут.", "Load it again? Your unsaved changes are lost.", ja: "再読み込みしますか？ 未保存の変更は失われます。", pt: "Carregar de novo? Suas alterações não salvas serão perdidas.", zh: "要重新加载吗？未保存的更改将会丢失。")
            } else {
                t!("Загрузить его заново?", "Load it again?", ja: "再読み込みしますか？", pt: "Carregar de novo?", zh: "要重新加载吗？")
            };
            let q = dialog(
                tf!("Файл «{name}» изменила другая программа", "“{name}” was changed by another program", ja: "「{name}」は別のプログラムによって変更されました", pt: "“{name}” foi alterado por outro programa", zh: "“{name}”已被其他程序更改"),
                text.to_owned(),
                &[t!("Оставить мой текст", "Keep my text", ja: "自分のテキストを保持", pt: "Manter meu texto", zh: "保留我的文本"), t!("Загрузить", "Load again", ja: "再読み込み", pt: "Carregar", zh: "重新加载")],
                false,
            );
            self.put(Ask::Changed { id }, q, cx);
        } else {
            let q = dialog(
                tf!("Файла «{name}» больше нет", "“{name}” is gone", ja: "「{name}」は見つかりません", pt: "“{name}” não existe mais", zh: "“{name}”已不存在"),
                t!("Его удалили или переместили. Оставить текст в этой вкладке?", "It was deleted or moved. Keep the text in this tab?", ja: "削除または移動されました。このタブにテキストを残しますか？", pt: "Ele foi excluído ou movido. Manter o texto nesta guia?", zh: "文件已被删除或移动。要在此标签页中保留文本吗？").to_owned(),
                &[t!("Закрыть вкладку", "Close tab", ja: "タブを閉じる", pt: "Fechar guia", zh: "关闭标签页"), t!("Оставить", "Keep", ja: "残す", pt: "Manter", zh: "保留")],
                false,
            );
            // Esc must not close the tab
            self.put(Ask::Gone { id }, Dialog { cancel: 1, ..q }, cx);
        }
        cx.invalidate();
    }

    /// A button of the question was pressed (or Esc, which is its Cancel).
    pub(super) fn answer(&mut self, choice: usize, cx: &mut Cx) {
        let Some(ask) = self.ask.take() else { return };
        match ask {
            Ask::Save { id, after } => match (choice, self.at(id)) {
                (0, Some(_)) if after == After::CloseTab => self.remove(id),
                (0, _) => {
                    self.discard.push(id);
                    self.goes_on(id, after, cx);
                }
                (2, Some(i)) => self.save(i, false, after, cx),
                _ => self.stop_closing(),
            },
            Ask::Lossy { id, path, after, target } => match (choice, self.at(id)) {
                (0, Some(i)) => {
                    self.docs[i].lossy = true;
                    self.write(i, path, after, true, target, cx);
                }
                (2, Some(i)) => {
                    self.docs[i].format = Format::new(Enc::Utf8);
                    self.write(i, path, after, true, target, cx);
                    if self.ask.is_none() {
                        cx.toast_at(t!("Сохранено в UTF-8", "Saved as UTF-8", ja: "UTF-8 で保存しました", pt: "Salvo em UTF-8", zh: "已保存为 UTF-8"), None, TOAST);
                    }
                }
                _ => self.stop_closing(),
            },
            Ask::Over { id, path, after, target } => match (choice, self.at(id)) {
                (1, Some(i)) => self.write(i, path, after, true, target, cx),
                _ => self.stop_closing(),
            },
            Ask::PickOverwrite { id, path, after, target } => match (choice,self.at(id)) {
                (1,Some(i))=>self.write(i,path,after,true,Some(target),cx),
                _=>self.stop_closing(),
            },
            Ask::Failed { id, after } => match (choice, self.at(id)) {
                (1, Some(i)) => self.save(i, true, after, cx),
                _ => self.stop_closing(),
            },
            Ask::Create { path } => {
                if choice == 1 {
                    match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                        Ok(_) => self.open_all(vec![path], cx),
                        Err(e) => cx.toast_at(refused(&path, &OpenError::Io(e)), None, TOAST),
                    }
                }
            }
            Ask::Changed { id } => {
                let Some(i) = self.at(id) else { return };
                let d = &mut self.docs[i];
                if choice == 1 {
                    if let Err(e) = d.reload() {
                        // it cannot be read now: the text that is here stays, unsaved
                        d.stamp = d.path.as_deref().and_then(Stamp::of);
                        d.orphan();
                        let p = d.path.clone().unwrap_or_default();
                        cx.toast_at(refused(&p, &e), None, TOAST);
                    } else {
                        self.forget_draft(id);
                        self.restyle();
                    }
                } else {
                    d.stamp = d.path.as_deref().and_then(Stamp::of);
                    d.orphan();
                }
                self.check_files(cx);
            }
            Ask::Gone { id } => {
                let Some(i) = self.at(id) else { return };
                if choice == 0 && !self.docs[i].dirty() {
                    self.remove(id);
                } else if choice == 0 {
                    // there were changes as well: those are asked about like any
                    self.docs[i].stamp = None;
                    return self.close_tab(i, cx);
                } else {
                    self.docs[i].stamp = None;
                    self.docs[i].orphan();
                }
                self.check_files(cx);
            }
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // drafts

    fn wait_for_drafts(&mut self) {
        if let Some(j) = self.draft_job.take() {
            let _ = j.join();
        }
    }
    fn forget_draft(&mut self, id: u32) {
        let Some(d) = self.env.drafts.clone() else { return };
        // one that is being written now must not come after
        self.wait_for_drafts();
        if let Ok(d) = d.lock() {
            d.forget(id);
        }
        if let Some(i) = self.at(id) {
            self.docs[i].drafted = None;
        }
    }
    /// Writes the drafts that are behind their tabs, on a thread of their own; `now`: and waits for them (the session ends).
    pub(super) fn write_drafts(&mut self, now: bool) {
        self.wait_for_drafts();
        let Some(drafts) = self.env.drafts.clone() else { return };
        let mut jobs = Vec::new();
        for d in self.docs.iter_mut().filter(|d| d.draft_due()) {
            d.drafted_now();
            jobs.push((d.id, Draft { path: d.path.clone(), text: d.buf.clone(), format: d.format, eol: d.eol, raw: d.raw, stamp: d.stamp, caret: d.ed.caret }));
        }
        // a tab whose changes were undone needs none
        let clean: Vec<u32> = self.docs.iter().filter(|d| !d.dirty() && d.drafted.is_some()).map(|d| d.id).collect();
        for id in clean {
            self.forget_draft(id);
        }
        if jobs.is_empty() {
            return;
        }
        let work = move || {
            if let Ok(mut d) = drafts.lock() {
                for (id, draft) in jobs {
                    let _ = d.keep(id, &draft);
                }
            }
        };
        if now {
            work();
        } else {
            self.draft_job = Some(std::thread::spawn(work));
        }
    }
    /// Brings back the tabs of a window that ended without closing them: unsaved, as they were.
    pub(super) fn restore(&mut self) {
        let Some(drafts) = self.env.drafts.clone() else { return };
        self.wait_for_drafts();
        let mut back = Vec::new();
        let mut next = self.next_id;
        if let Ok(mut d) = drafts.lock() {
            d.restore(|x| {
                back.push(x);
                next += 1;
                next - 1
            });
        }
        for x in back {
            let mut d = Doc::new(0);
            (d.path, d.buf, d.format, d.eol, d.raw, d.stamp) = (x.path, x.text, x.format, x.eol, x.raw, x.stamp);
            d.orphan();
            d.ed.jump(x.caret, x.caret);
            // `add` numbers them as they were numbered above
            self.add(d);
            let i = self.cur;
            self.docs[i].drafted_now();
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // printing

    pub(super) fn print(&mut self) {
        if !self.env.live {
            return;
        }
        let Some(p) = crate::print::Printer::ask(self.hwnd) else { return };
        let (name, text) = (self.doc().name(), self.doc().buf.clone());
        let (set, family, hwnd, said) = (self.set.clone(), self.family.clone(), self.hwnd, Arc::clone(&self.last_print));
        std::thread::spawn(move || {
            if let Err(code) = crate::print::print(&p, &name, &text, &set, &family, None) {
                if let Ok(mut s) = said.lock() {
                    *s = Some((name, code));
                }
                winrust_ui::window::post(hwnd, M_PRINTED, 0, 0);
            }
        });
    }
    pub(super) fn printed(&mut self, cx: &mut Cx) {
        let Some((name, code)) = self.last_print.lock().ok().and_then(|mut s| s.take()) else { return };
        // 1223: the user cancelled it in the printer's own dialog
        if code != 1223 {
            let e = why(&std::io::Error::from_raw_os_error(code as i32));
            cx.toast_at(tf!("Не удалось напечатать «{name}»: {e}", "“{name}” wasn’t printed: {e}", ja: "「{name}」を印刷できませんでした: {e}", pt: "“{name}” não foi impresso: {e}", zh: "未能打印“{name}”：{e}"), None, TOAST);
        }
    }
}

/// Why a file is not opened, for a toast.
pub fn refused(p: &Path, e: &OpenError) -> String {
    let path = short(p);
    let name = p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into_owned();
    match e {
        OpenError::NotText => tf!("{path} — не текстовый файл", "{path} isn’t a text file", ja: "{path} はテキスト ファイルではありません", pt: "{path} não é um arquivo de texto", zh: "{path} 不是文本文件"),
        OpenError::TooLarge(n) => {
            let (n, max) = (n.div_ceil(1 << 20), LIMIT >> 20);
            tf!("{name} занимает {n} МБ. Блокнот открывает файлы до {max} МБ", "{name} is {n} MB. Notepad opens files up to {max} MB", ja: "{name} は {n} MB です。メモ帳で開けるのは {max} MB までです", pt: "{name} tem {n} MB. O Bloco de Notas abre arquivos de até {max} MB", zh: "{name} 的大小为 {n} MB。记事本最多可打开 {max} MB 的文件")
        }
        OpenError::Missing => tf!("{path}: файла нет", "{path} doesn’t exist", ja: "{path} は存在しません", pt: "{path} não existe", zh: "{path} 不存在"),
        OpenError::Io(e) => {
            let e = why(e);
            tf!("Не удалось открыть «{name}»: {e}", "“{name}” can’t be opened: {e}", ja: "「{name}」を開けません: {e}", pt: "“{name}” não pode ser aberto: {e}", zh: "无法打开“{name}”：{e}")
        }
    }
}

/// The question about characters that the encoding does not have.
pub fn lossy(l: &Lost, enc: Enc) -> Dialog {
    let (c, n, e) = (&l.first, l.count - 1, enc.name());
    let title = tf!("Не все знаки помещаются в {e}", "Some characters don’t fit in {e}", ja: "{e} で表せない文字があります", pt: "Alguns caracteres não cabem em {e}", zh: "某些字符无法用 {e} 保存");
    let what = if n == 0 {
        tf!("Знак «{c}» не сохранится в этой кодировке.", "“{c}” can’t be saved in this encoding.", ja: "「{c}」はこのエンコードでは保存できません。", pt: "“{c}” não pode ser salvo nesta codificação.", zh: "“{c}”无法以此编码保存。")
    } else {
        let s = if n == 1 { "" } else { "s" };
        tf!("Знак «{c}» и ещё {n} не сохранятся в этой кодировке.", "“{c}” and {n} other character{s} can’t be saved in this encoding.", ja: "「{c}」とほか {n} 文字はこのエンコードでは保存できません。", pt: "“{c}” e mais {n} caractere{s} não podem ser salvos nesta codificação.", zh: "“{c}”和另外 {n} 个字符无法以此编码保存。")
    };
    if enc != Enc::Ansi {
        // bytes that meant nothing in the file's old encoding: there is no better one to offer, so it is this or nothing
        let keep = t!("Всё равно сохранить", "Save anyway", ja: "このまま保存", pt: "Salvar assim mesmo", zh: "仍然保存");
        let mut d = dialog(title, what, &[keep, cancel()], true);
        d.width = 420.0;
        return d;
    }
    let ask = t!("Сохранить файл в UTF-8?", "Save the file as UTF-8 instead?", ja: "代わりに UTF-8 で保存しますか？", pt: "Salvar o arquivo em UTF-8?", zh: "要改为以 UTF-8 保存文件吗？");
    dialog(
        title,
        format!("{what} {ask}"),
        &[t!("Оставить ANSI", "Keep ANSI", ja: "ANSI のまま", pt: "Manter ANSI", zh: "保留 ANSI"), cancel(), t!("Сохранить в UTF-8", "Save as UTF-8", ja: "UTF-8 で保存", pt: "Salvar em UTF-8", zh: "以 UTF-8 保存")],
        true,
    )
}
