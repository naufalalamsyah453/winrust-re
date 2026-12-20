//! What the demo (`--render`, the tests) does to a window to bring it to a state of the design.

use super::*;

impl Settings {
    /// Reads the page again (a state has changed what the source says).
    pub fn reread(&mut self) {
        self.read_page();
    }

    /// The "Restart now?" dialog, as the design's preview state opens it.
    pub fn demo_restart_dialog(&mut self) {
        self.rd = Some(os().restart_apps());
    }

    /// The "Keep these display settings?" dialog, as the mockup's preview state opens it.
    pub fn demo_confirm(&mut self) {
        self.confirm = Some(Confirm { left: CONFIRM_SECS, what: tf!("Разрешение: {}", "Resolution: {}", "1920 \u{d7} 1200"), since: anim::now_ms() });
    }

    /// Native wallpaper picker with the demo OS's in-memory picture listing.
    pub(crate) fn demo_wallpaper_picker(&mut self) {
        self.begin_wallpaper_picker(&mut Cx::default());
    }

    /// A line unfolded, with an error under its fields.
    pub fn demo_open(&mut self, key: &str, err: Option<&str>) {
        self.open = Some(key.to_string());
        self.reveal = Some(key.to_string());
        self.fail(key, err.unwrap_or_default());
    }

    /// The Apps page's own search box holds `q`.
    pub fn demo_app_search(&mut self, q: &str) {
        self.aq.set_text(q);
        crate::set_app_query(q);
        more::set_ext_query(q);
    }

    /// The search box holds `q`.
    pub fn demo_search(&mut self, q: &str) {
        self.q.set_text(q);
        self.run_search();
    }

    /// Where the line `pred` picks is (its flat number).
    pub fn flat_of(&self, pred: impl Fn(&Line) -> bool) -> Option<usize> {
        let mut flat = 0;
        for g in &self.pg.groups {
            for l in &g.rows {
                if pred(l) {
                    return Some(flat);
                }
                flat += 1;
            }
        }
        None
    }
}
