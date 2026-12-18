//! The window as a user drives it, without a window: what closing, saving and other programs' changes do to a text. Files and drafts are in a
//! folder of the test, the clipboard is a variable.
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use winrust_ui::core::App;
use winrust_ui::frame::{Cx, Id, Mods, Req};

use super::{Cmd, Env, FIND, T_ASK, TEXT, View, WITH};
use crate::drafts::Drafts;
use crate::encoding::{Enc, Eol};
use crate::save::tests::Tmp;

struct Rig {
    v: View,
    focus: Option<Id>,
    /// The last dialog's title, the last toast, and whether the window closes.
    dialog: Option<String>,
    toast: Option<String>,
    closed: bool,
}

impl Rig {
    fn new(t: &Tmp) -> Rig {
        let drafts = Some(Arc::new(Mutex::new(Drafts::new(t.0.join("drafts")))));
        Rig { v: View::new(Env { drafts, settings: Some(t.0.join("set.txt")), clip: Some(String::new()), ..Env::default() }), focus: None, dialog: None, toast: None, closed: false }
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut View, &mut Cx) -> R) -> R {
        let mut cx = Cx { focus: self.focus, ..Cx::default() };
        let r = f(&mut self.v, &mut cx);
        for q in cx.reqs {
            match q {
                Req::Focus(i) => self.focus = Some(i),
                Req::Dialog { dialog, .. } => self.dialog = Some(dialog.title),
                Req::Toast { text, .. } => self.toast = Some(text),
                Req::Close => {
                    let ok = self.close();
                    self.closed = ok;
                }
                _ => {}
            }
        }
        r
    }
    fn cmd(&mut self, c: Cmd) {
        self.with(|v, cx| v.run(c, cx));
    }
    fn typed(&mut self, s: &str) {
        self.with(|v, cx| v.text(s, cx));
    }
    fn key(&mut self, vk: u32, ctrl: bool, shift: bool) -> bool {
        self.with(|v, cx| v.key(vk, Mods { ctrl, shift }, cx))
    }
    fn open(&mut self, files: &[PathBuf]) {
        self.with(|v, cx| v.open_all(files.to_vec(), cx));
    }
    fn answer(&mut self, n: usize) {
        assert!(self.dialog.take().is_some(), "there is a question");
        self.with(|v, cx| v.command(T_ASK, n, cx));
    }
    fn text(&self) -> String {
        let b = &self.v.docs[self.v.cur].buf;
        String::from_utf16(&b.read(0..b.len())).unwrap()
    }
    fn close(&mut self) -> bool {
        let f: fn(&mut View, &mut Cx) -> bool = |v, cx| v.close(cx);
        let ok = self.with(f);
        self.closed |= ok;
        self.closed
    }
}

fn files(t: &Tmp) -> [PathBuf; 2] {
    let f = ["a.txt", "b.txt"].map(|n| t.0.join(n));
    std::fs::write(&f[0], "one\r\n").unwrap();
    std::fs::write(&f[1], "two\n").unwrap();
    f
}

#[test]
fn closing_the_window_asks_about_every_tab_with_changes_and_cancel_keeps_them_all() {
    let t = Tmp::new("view-close");
    let f = files(&t);
    let mut r = Rig::new(&t);
    r.open(&f);
    assert_eq!(r.v.docs.len(), 2, "the empty tab gave its place up");
    r.typed("x");
    r.v.show(0);
    r.typed("y");
    assert!(!r.close() && r.dialog.is_some());
    assert!(!r.close(), "asked already");
    r.answer(0); // the first may go
    assert!(!r.closed && r.v.cur == 1);
    r.answer(1); // cancel
    assert!(!r.closed && r.v.docs.iter().all(crate::doc::Doc::dirty), "nothing is lost by a cancel");
    // again: the first is asked about again
    assert!(!r.close());
    assert_eq!(r.v.cur, 0);
    r.answer(2); // save
    r.answer(0);
    assert!(r.closed);
    assert_eq!(std::fs::read(&f[0]).unwrap(), b"yone\r\n");
    assert_eq!(std::fs::read(&f[1]).unwrap(), b"two\n");
}

#[test]
fn closing_a_tab_asks_and_the_last_one_leaves_an_empty_tab() {
    let t = Tmp::new("view-tab");
    let f = files(&t);
    let mut r = Rig::new(&t);
    r.open(&f[..1]);
    r.cmd(Cmd::CloseTab);
    assert!(r.dialog.is_none() && r.v.docs.len() == 1 && r.v.doc().untouched());
    r.typed("text");
    assert!(r.v.title().starts_with('●'));
    r.cmd(Cmd::CloseTab);
    r.answer(1);
    assert_eq!(r.text(), "text");
    r.cmd(Cmd::CloseTab);
    r.answer(0);
    assert!(r.v.doc().untouched());
    assert!(r.close());
}

#[test]
fn a_save_that_fails_says_why_and_the_tab_stays_unsaved() {
    let t = Tmp::new("view-fail");
    let f = files(&t);
    let mut r = Rig::new(&t);
    r.open(&f[..1]);
    r.typed("x");
    let mut p = std::fs::metadata(&f[0]).unwrap().permissions();
    p.set_readonly(true);
    std::fs::set_permissions(&f[0], p.clone()).unwrap();
    assert!(!r.close());
    r.answer(2);
    assert!(r.dialog.is_some() && !r.closed, "the reason is on the screen and the window stays");
    r.answer(0);
    assert!(!r.closed && r.v.doc().dirty());
    assert_eq!(std::fs::read(&f[0]).unwrap(), b"one\r\n");
    #[allow(clippy::permissions_set_readonly_false)]
    p.set_readonly(false);
    std::fs::set_permissions(&f[0], p).unwrap();
}

#[test]
fn a_file_changed_by_another_program_is_asked_about_and_never_written_over_unasked() {
    let t = Tmp::new("view-changed");
    let f = files(&t);
    let mut r = Rig::new(&t);
    r.open(&f[..1]);
    r.with(|v, cx| v.activate(true, cx));
    assert!(r.dialog.is_none());
    std::fs::write(&f[0], "from elsewhere").unwrap();
    r.with(|v, cx| v.activate(true, cx));
    r.answer(1);
    assert_eq!((r.text().as_str(), r.v.doc().dirty()), ("from elsewhere", false));
    // changed again while there are changes here: the save asks first
    r.typed("mine ");
    std::fs::write(&f[0], "and again").unwrap();
    r.cmd(Cmd::Save);
    r.answer(0);
    assert_eq!(std::fs::read(&f[0]).unwrap(), b"and again");
    r.with(|v, cx| v.activate(true, cx));
    r.answer(0); // keep mine
    r.with(|v, cx| v.activate(true, cx));
    assert!(r.dialog.is_none() && r.v.doc().dirty(), "said once");
    r.cmd(Cmd::Save);
    assert_eq!(std::fs::read(&f[0]).unwrap(), b"mine from elsewhere");
    // and one that is gone
    std::fs::remove_file(&f[0]).unwrap();
    r.with(|v, cx| v.activate(true, cx));
    r.answer(1);
    assert!(r.v.doc().dirty());
    r.cmd(Cmd::Save);
    assert_eq!(std::fs::read(&f[0]).unwrap(), b"mine from elsewhere");
}

#[test]
fn what_does_not_fit_ansi_is_asked_about() {
    let t = Tmp::new("view-ansi");
    let f = files(&t);
    let mut r = Rig::new(&t);
    r.open(&f[..1]);
    r.typed("→→");
    r.cmd(Cmd::Enc(Enc::Ansi));
    r.cmd(Cmd::Save);
    r.answer(1);
    assert_eq!(std::fs::read(&f[0]).unwrap(), b"one\r\n", "cancel writes nothing");
    r.cmd(Cmd::Save);
    r.answer(0);
    assert_eq!(std::fs::read(&f[0]).unwrap(), b"??one\r\n");
    r.typed("!");
    r.cmd(Cmd::Enc(Enc::Utf8));
    r.cmd(Cmd::Enc(Enc::Ansi));
    r.cmd(Cmd::Save);
    r.answer(2);
    assert_eq!(std::fs::read_to_string(&f[0]).unwrap(), "→→!one\r\n");
    assert_eq!((r.v.doc().format.enc, r.v.doc().dirty()), (Enc::Utf8, false));
}

#[test]
fn unsaved_tabs_come_back_after_the_session_ended_and_not_after_they_were_closed() {
    let t = Tmp::new("view-drafts");
    let f = files(&t);
    let mut r = Rig::new(&t);
    r.open(&f[..1]);
    r.typed("half a ");
    r.cmd(Cmd::New);
    r.typed("заметка \u{1F600}");
    assert!(r.with(|v, cx| v.end_session(cx)), "the session may end");
    assert_eq!(std::fs::read(&f[0]).unwrap(), b"one\r\n", "the file is not touched");
    drop(r);

    let mut r = Rig::new(&t);
    r.with(|v, cx| v.begin(cx));
    assert_eq!(r.v.docs.len(), 2);
    assert_eq!(r.text(), "заметка \u{1F600}");
    r.v.show(0);
    assert_eq!((r.text().as_str(), r.v.doc().dirty(), r.v.doc().path.clone()), ("half a one\r\n", true, Some(f[0].clone())));
    // saved and thrown away: nothing is left to come back
    r.cmd(Cmd::Save);
    assert!(!r.close());
    r.answer(0);
    assert!(r.closed);
    drop(r);
    let mut r = Rig::new(&t);
    r.with(|v, cx| v.begin(cx));
    assert!(r.v.docs.len() == 1 && r.v.doc().untouched());
}

#[test]
fn a_start_with_a_file_offers_the_old_texts_instead_of_pushing_them_in() {
    let t = Tmp::new("view-offer");
    let f = files(&t);
    let mut r = Rig::new(&t);
    r.typed("kept");
    r.with(|v, cx| v.end_session(cx));
    drop(r);
    let mut r = Rig::new(&t);
    r.v.env.files = vec![f[0].clone()];
    r.with(|v, cx| v.begin(cx));
    assert_eq!(r.v.docs.len(), 1);
    assert!(r.toast.is_some());
    r.with(|v, cx| v.command(super::T_RESTORE, 0, cx));
    assert_eq!(r.text(), "kept");
}

#[test]
fn a_path_without_a_file_asks_to_make_it() {
    let t = Tmp::new("view-create");
    files(&t);
    let mut r = Rig::new(&t);
    r.v.env.files = vec![t.0.join("a")];
    r.with(|v, cx| v.begin(cx));
    assert!(r.dialog.is_none() && r.v.doc().name() == "a.txt", "a name without its extension");
    r.v.env.files = vec![t.0.join("new.md")];
    r.with(|v, cx| v.begin(cx));
    r.answer(0);
    assert!(!t.0.join("new.md").exists());
    r.v.env.files = vec![t.0.join("new.md")];
    r.with(|v, cx| v.begin(cx));
    r.answer(1);
    assert!(t.0.join("new.md").exists() && r.v.doc().name() == "new.md");
}

#[test]
fn files_that_are_no_text_or_open_already_cost_nothing() {
    let t = Tmp::new("view-refuse");
    let f = files(&t);
    let exe = t.0.join("a.exe");
    std::fs::write(&exe, b"MZ\0\0").unwrap();
    let mut r = Rig::new(&t);
    r.open(&f);
    r.open(&[exe]);
    assert!(r.toast.take().is_some_and(|s| s.contains("a.exe")));
    r.open(&[PathBuf::from(f[0].to_string_lossy().to_uppercase())]);
    assert_eq!((r.v.docs.len(), r.v.cur), (2, 0), "the same file by another spelling");
}

#[test]
fn find_and_replace_from_the_keyboard() {
    let t = Tmp::new("view-find");
    let mut r = Rig::new(&t);
    r.typed("bar Bar rebar");
    r.key(0x24, true, false);
    r.key(u32::from(b'H'), true, false);
    assert_eq!(r.focus, Some(FIND));
    r.typed("bar");
    assert_eq!((r.v.find.hits.len(), r.v.hit()), (3, Some(0)));
    r.key(0x0D, false, false);
    assert_eq!(r.v.hit(), Some(1));
    r.key(0x72, false, true);
    r.key(0x72, false, true);
    assert_eq!(r.v.hit(), Some(2), "round at the start");
    r.focus = Some(WITH);
    r.typed("panel");
    r.key(0x0D, false, false);
    assert_eq!(r.text(), "bar Bar repanel");
    assert_eq!(r.v.hit(), Some(0));
    r.with(|v, cx| v.panel_click(super::ALL, cx));
    assert_eq!(r.text(), "panel panel repanel");
    assert!(r.toast.is_some());
    r.with(|v, cx| v.command(super::T_UNDO, 0, cx));
    assert_eq!(r.text(), "bar Bar repanel", "all of them in one step");
    assert_eq!(r.v.find.hits.len(), 2, "the marks follow the undo");
    r.key(0x1B, false, false);
    assert!(!r.v.find.open && r.focus == Some(TEXT));
    // typing goes on in the text
    r.key(0x23, true, false);
    r.typed("!");
    assert_eq!(r.text(), "bar Bar repanel!");
}

#[test]
fn the_clipboard_the_line_ends_and_go_to_line() {
    let t = Tmp::new("view-clip");
    let f = files(&t);
    let mut r = Rig::new(&t);
    r.open(&f[1..]);
    r.cmd(Cmd::SelectAll);
    r.cmd(Cmd::Copy);
    assert_eq!(r.v.env.clip.as_deref(), Some("two\r\n"));
    r.key(0x23, true, false);
    r.key(u32::from(b'V'), true, false);
    r.key(u32::from(b'V'), true, false);
    assert_eq!(r.text(), "two\ntwo\ntwo\n");
    r.cmd(Cmd::Eol(Eol::Crlf));
    assert_eq!(r.text(), "two\r\ntwo\r\ntwo\r\n");
    r.cmd(Cmd::GoTo);
    r.typed("a9");
    assert_eq!(r.v.find.line.text, "9", "digits only");
    r.key(0x0D, false, false);
    assert!(r.v.find.open && r.v.line_error().is_some(), "there is no line 9");
    r.key(0x08, false, false);
    r.typed("2");
    r.key(0x0D, false, false);
    assert!(!r.v.find.open);
    assert_eq!(r.v.doc().ed.caret, 5);
    // the settings are kept in the test's own file
    r.cmd(Cmd::ZoomIn);
    r.cmd(Cmd::Wrap);
    let s = crate::store::Settings::load(&t.0.join("set.txt"));
    assert_eq!((s.zoom, s.wrap), (110, false));
}

#[test]
fn native_save_as_cancel_keeps_the_document_and_existing_file(){
    use super::{After,PickPurpose,PickChoice};
    let t=Tmp::new("native-save-cancel");
    let target=t.0.join("target.txt");
    std::fs::write(&target,b"existing").unwrap();
    let mut r=Rig::new(&t);
    r.typed("new contents");
    let id=r.v.doc().id;
    r.with(|v,cx|v.begin_picker(PickPurpose::Save{id,after:After::Stay,name:target.clone()},cx));
    assert!(r.v.picker.is_some());
    r.with(|v,cx|v.finish_picker(PickChoice::Cancel,cx));
    assert!(r.v.picker.is_none());
    assert!(r.v.doc().dirty());
    assert_eq!(std::fs::read(&target).unwrap(),b"existing");
    r.with(|v,cx|v.begin_picker(PickPurpose::Save{id,after:After::Stay,name:target.clone()},cx));
    r.with(|v,cx|v.finish_picker(PickChoice::Save(target.clone()),cx));
    assert!(r.dialog.is_some());
    r.answer(0);
    assert!(r.v.doc().dirty());
    assert_eq!(std::fs::read(&target).unwrap(),b"existing");
}

#[test]
fn native_save_as_confirmed_target_is_rechecked_before_writing(){
    use super::{After,PickPurpose,PickChoice};
    let t=Tmp::new("native-save-changed");
    let target=t.0.join("target.txt");
    std::fs::write(&target,b"old").unwrap();
    let mut r=Rig::new(&t);
    r.typed("new text");
    let id=r.v.doc().id;
    r.with(|v,cx|v.begin_picker(PickPurpose::Save{id,after:After::Stay,name:target.clone()},cx));
    r.with(|v,cx|v.finish_picker(PickChoice::Save(target.clone()),cx));
    std::fs::write(&target,b"external change").unwrap();
    r.answer(1);
    assert_eq!(std::fs::read(&target).unwrap(),b"external change");
    assert!(r.v.doc().dirty());
    assert!(r.dialog.is_some()); // failure/retry, not a false success
    r.answer(0);
}
