//! A document: its text, the file it came from, how it is written back, and every change to it. No window here.
use std::path::{Path, PathBuf};

use crate::buffer::Buffer;
use crate::editor::Editor;
use crate::encoding::{self, Enc, Eol, Format, Lost};
use crate::save::{self, OpenError, Stamp};
use crate::undo::{Edit, History, Kind};

/// An edit as others need to know it: where, how many units went, how many came.
pub type Change = (usize, usize, usize);

pub struct Doc {
    /// Its number in this process; a draft is called by it.
    pub id: u32,
    pub path: Option<PathBuf>,
    pub buf: Buffer,
    pub hist: History,
    pub ed: Editor,
    pub format: Format,
    /// What Enter writes.
    pub eol: Eol,
    /// See [`encoding::decode`].
    pub raw: Option<Enc>,
    pub stamp: Option<Stamp>,
    /// The state that is in the file, and how it is written there; None when no file has this text.
    saved: Option<(u64, Format)>,
    /// The user has said that what does not fit the encoding may be lost.
    pub lossy: bool,
    /// What was done since the window last looked.
    pub changes: Vec<Change>,
    /// The state and format that the draft on the disk has.
    pub drafted: Option<(u64, Format)>,
}

impl Doc {
    pub fn new(id: u32) -> Self {
        Self {
            id,
            path: None,
            buf: Buffer::default(),
            hist: History::default(),
            ed: Editor::default(),
            format: Format::new(Enc::Utf8),
            eol: Eol::Crlf,
            raw: None,
            stamp: None,
            saved: Some((0, Format::new(Enc::Utf8))),
            lossy: false,
            changes: Vec::new(),
            drafted: None,
        }
    }

    /// Reads a file; `force` is its encoding whatever it looks like.
    pub fn open(id: u32, path: &Path, force: Option<Enc>) -> Result<Self, OpenError> {
        let (bytes, stamp) = save::read(path)?;
        let mut d = Doc::new(id);
        d.read(&bytes, stamp, force)?;
        d.path = Some(path.to_owned());
        Ok(d)
    }
    fn read(&mut self, bytes: &[u8], stamp: Stamp, force: Option<Enc>) -> Result<(), OpenError> {
        let f = match force {
            Some(e) => Format { enc: e, mark: e != Enc::Utf16Le || bytes.starts_with(&[0xFF, 0xFE]) },
            None => encoding::detect(bytes).map_err(|_| OpenError::NotText)?,
        };
        let d = encoding::decode(bytes, f);
        self.eol = Eol::of(&d.text);
        (self.buf, self.format, self.raw, self.stamp) = (d.text, d.format, d.raw, Some(stamp));
        self.hist = History::default();
        self.saved = Some((self.hist.state(), f));
        Ok(())
    }
    /// Reads its file again; the caret stays as near as it can.
    pub fn reload(&mut self) -> Result<(), OpenError> {
        let path = self.path.clone().ok_or(OpenError::Missing)?;
        let (bytes, stamp) = save::read(&path)?;
        let old = self.buf.len();
        self.read(&bytes, stamp, None)?;
        self.ed = Editor::default();
        self.ed.jump(0, 0);
        self.changes.push((0, old, self.buf.len()));
        self.lossy = false;
        Ok(())
    }

    /// The name on the tab.
    pub fn name(&self) -> String {
        match self.path.as_ref().and_then(|p| p.file_name()) {
            Some(n) => n.to_string_lossy().into_owned(),
            None => t!("Без имени", "Untitled", ja: "無題", pt: "Sem título", zh: "无标题").to_owned(),
        }
    }
    fn now(&self) -> (u64, Format) {
        (self.hist.state(), self.format)
    }
    /// There is something to lose.
    pub fn dirty(&self) -> bool {
        if self.path.is_none() && self.buf.is_empty() {
            return false;
        }
        self.saved != Some(self.now())
    }
    /// An empty tab nobody has used: a file opens in its place.
    pub fn untouched(&self) -> bool {
        self.path.is_none() && self.buf.is_empty() && !self.hist.can_undo() && !self.hist.can_redo()
    }
    /// No file has this text any more.
    pub fn orphan(&mut self) {
        self.saved = None;
    }
    pub fn draft_due(&self) -> bool {
        self.dirty() && self.drafted != Some(self.now())
    }
    pub fn drafted_now(&mut self) {
        self.drafted = Some(self.now());
    }

    /// The bytes of the file, and what does not fit.
    pub fn bytes(&self) -> (Vec<u8>, Lost) {
        encoding::encode(&self.buf, self.format, self.raw)
    }
    /// Writes `bytes` to `path`, which is the document's file from then on.
    pub fn write(&mut self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        self.write_to(path, bytes, None)
    }
    pub fn write_to(&mut self, path: &Path, bytes: &[u8], target: Option<save::SaveTarget>) -> std::io::Result<()> {
        self.stamp = Some(match target {Some(target)=>target.write(path,bytes)?,None=>save::save(path,bytes)?});
        self.path = Some(path.to_owned());
        self.hist.seal();
        self.saved = Some(self.now());
        Ok(())
    }
    /// Another program wrote the file since this document read it.
    pub fn changed_outside(&self) -> bool {
        self.path.as_ref().is_some_and(|p| self.stamp.is_some() && Stamp::of(p) != self.stamp)
    }

    // -----------------------------------------------------------------------------------------------------------------
    // changes

    /// `old` units at `at` become `new`; the caret goes to `caret`.
    fn apply(&mut self, at: usize, old: usize, new: &[u16], kind: Kind, caret: usize, now: u64) {
        if old == 0 && new.is_empty() {
            return;
        }
        let before = (self.ed.caret, self.ed.anchor);
        let was = crate::buffer::Units::new(&self.buf.read(at..at + old));
        self.buf.replace(at..at + old, new);
        self.hist.push(Edit { at, old: was, new: crate::buffer::Units::new(new) }, kind, before, (caret, caret), now);
        self.ed.edited(at, old, new.len());
        self.ed.select(caret, caret);
        self.changes.push((at, old, new.len()));
    }
    /// Puts `t` in the place of the selection.
    pub fn insert(&mut self, t: &[u16], kind: Kind, now: u64) {
        let s = self.ed.selection();
        self.apply(s.start, s.len(), t, kind, s.start + t.len(), now);
    }
    pub fn typed(&mut self, s: &str, now: u64) {
        self.insert(&s.encode_utf16().collect::<Vec<_>>(), Kind::Type, now);
    }
    pub fn enter(&mut self, now: u64) {
        self.insert(self.eol.units(), Kind::Other, now);
    }
    /// Text from elsewhere takes this document's line ends.
    pub fn paste(&mut self, s: &str, now: u64) {
        let t = self.eol.apply(&s.encode_utf16().collect::<Vec<_>>());
        self.insert(&t, Kind::Other, now);
    }
    /// Backspace (`fwd`: Delete): the selection, or a character, or a word.
    pub fn erase(&mut self, fwd: bool, word: bool, now: u64) {
        let s = self.ed.selection();
        if !s.is_empty() {
            return self.apply(s.start, s.len(), &[], Kind::Other, s.start, now);
        }
        let p = self.ed.caret;
        let to = if word { self.ed.word(&self.buf, p, fwd) } else { self.ed.step(&self.buf, p, fwd) };
        let (a, z) = (p.min(to), p.max(to));
        let kind = if word { Kind::Other } else if fwd { Kind::Delete } else { Kind::Back };
        self.apply(a, z - a, &[], kind, a, now);
    }
    /// The selected text as the clipboard wants it: with Windows' line ends.
    pub fn copy(&self) -> Option<String> {
        let s = self.ed.selection();
        (!s.is_empty()).then(|| String::from_utf16_lossy(&Eol::Crlf.apply(&self.buf.read(s))))
    }

    pub fn undo(&mut self, redo: bool) -> bool {
        let done = if redo { self.hist.redo(&mut self.buf) } else { self.hist.undo(&mut self.buf) };
        let Some((e, sel)) = done else { return false };
        self.ed.edited(e.at, e.old.len(), e.new.len());
        self.ed.jump(sel.1, sel.0);
        self.changes.push((e.at, e.old.len(), e.new.len()));
        // a change of the line ends taken back: Enter writes what the lines have
        if self.buf.ends().total() > 0 {
            self.eol = Eol::of(&self.buf);
        }
        true
    }

    /// A replacement of the part `r` as one step (replace all).
    pub fn replace(&mut self, r: std::ops::Range<usize>, new: &[u16], caret: usize, now: u64) {
        self.apply(r.start, r.len(), new, Kind::Other, caret, now);
    }

    /// Every line end becomes `e`, as one step.
    pub fn set_eol(&mut self, e: Eol, now: u64) {
        let ends = self.buf.ends();
        let have = match e {
            Eol::Crlf => ends.crlf,
            Eol::Lf => ends.lf,
            Eol::Cr => ends.cr,
        };
        self.eol = e;
        if have == ends.total() {
            return;
        }
        let line = self.buf.line_of(self.ed.caret);
        let col = self.ed.caret - self.buf.line_start(line);
        let new = e.apply(&self.buf.read(0..self.buf.len()));
        let len = self.buf.len();
        self.apply(0, len, &new, Kind::Other, 0, now);
        let at = self.buf.line_start(line) + col;
        self.ed.jump(at, at);
    }
    /// The lines do not all end alike.
    pub fn mixed(&self) -> bool {
        let e = self.buf.ends();
        [e.crlf, e.lf, e.cr].iter().filter(|&&n| n > 0).count() > 1
    }
    /// Chooses the encoding the file is written in.
    pub fn set_enc(&mut self, e: Enc) {
        if self.format.enc != e {
            // back to what the file is in: also without its mark if it has none
            self.format = self.saved.map(|s| s.1).filter(|f| f.enc == e).unwrap_or(Format::new(e));
            self.lossy = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save::tests::Tmp;

    fn text(d: &Doc) -> String {
        String::from_utf16(&d.buf.read(0..d.buf.len())).unwrap()
    }

    #[test]
    fn a_file_opened_and_saved_is_the_same_file_and_mixed_line_ends_stay() {
        let t = Tmp::new("doc-same");
        let p = t.0.join("a.txt");
        for bytes in [&b"one\r\ntwo\nthree\r"[..], b"\xFF\xFEa\0\n\0", b"caf\xE9\n", b""] {
            std::fs::write(&p, bytes).unwrap();
            let mut d = Doc::open(1, &p, None).ok().unwrap();
            assert!(!d.dirty());
            let (out, lost) = d.bytes();
            assert_eq!(lost.count, 0);
            d.write(&p, &out).unwrap();
            assert_eq!(std::fs::read(&p).unwrap(), bytes);
        }
        std::fs::write(&p, b"one\r\ntwo\nthree\n").unwrap();
        let mut d = Doc::open(1, &p, None).ok().unwrap();
        assert!(d.mixed() && d.eol == Eol::Lf);
        // an edit leaves the other lines' ends alone; Enter writes the file's own
        d.ed.select(3, 3);
        d.enter(0);
        assert_eq!(text(&d), "one\n\r\ntwo\nthree\n");
        d.undo(false);
        assert!(!d.dirty(), "undone: as it was saved");
        d.set_eol(Eol::Crlf, 0);
        assert!(d.dirty() && text(&d) == "one\r\ntwo\r\nthree\r\n");
        d.undo(false);
        assert_eq!((text(&d).as_str(), d.eol, d.dirty()), ("one\r\ntwo\nthree\n", Eol::Lf, false));
    }

    #[test]
    fn it_is_dirty_until_it_is_saved_and_again_when_the_save_is_undone() {
        let t = Tmp::new("doc-dirty");
        let p = t.0.join("a.txt");
        let mut d = Doc::new(1);
        assert!(!d.dirty() && d.untouched());
        d.typed("ab", 0);
        assert!(d.dirty() && !d.untouched());
        let (b, _) = d.bytes();
        d.write(&p, &b).unwrap();
        assert!(!d.dirty() && !d.changed_outside());
        d.typed("c", 10);
        assert!(d.dirty());
        d.undo(false);
        assert!(!d.dirty(), "the save ended the step: undo goes back to it");
        d.undo(false);
        assert!(d.dirty() && d.buf.is_empty(), "before the save: the file has another text");
        d.undo(true);
        d.set_enc(Enc::Utf16Le);
        assert!(d.dirty(), "another encoding is a change to the file");
        d.set_enc(Enc::Utf8);
        assert!(!d.dirty());
        // a save that fails keeps it dirty
        d.typed("d", 20);
        let (b, _) = d.bytes();
        assert!(d.write(&t.0.join("none").join("a.txt"), &b).is_err());
        assert!(d.dirty() && d.path.as_deref() == Some(p.as_path()));
        std::fs::write(&p, "another program's text").unwrap();
        assert!(d.changed_outside());
    }

    #[test]
    fn erasing_never_leaves_half_a_character() {
        let mut d = Doc::new(1);
        d.typed("a\u{1F468}\u{200D}\u{1F469}e\u{301}\u{1F600}", 0);
        d.enter(0);
        let mut seen = Vec::new();
        while !d.buf.is_empty() {
            d.erase(false, false, 0);
            seen.push(text(&d));
        }
        assert_eq!(seen, ["a\u{1F468}\u{200D}\u{1F469}e\u{301}\u{1F600}", "a\u{1F468}\u{200D}\u{1F469}e\u{301}", "a\u{1F468}\u{200D}\u{1F469}", "a", ""]);
        d.typed("one two", 5000);
        d.erase(false, true, 5000);
        assert_eq!(text(&d), "one ");
        d.ed.select(0, 0);
        d.erase(true, true, 5000);
        assert!(d.buf.is_empty());
    }

    #[test]
    fn text_from_the_clipboard_takes_the_documents_line_ends_and_goes_back_with_windows_ones() {
        let t = Tmp::new("doc-paste");
        let p = t.0.join("a.txt");
        std::fs::write(&p, b"x\ny\n").unwrap();
        let mut d = Doc::open(1, &p, None).ok().unwrap();
        d.paste("1\r\n2\r\n", 0);
        assert_eq!(text(&d), "1\n2\nx\ny\n");
        d.ed.select(0, 4);
        assert_eq!(d.copy().unwrap(), "1\r\n2\r\n");
    }
}
