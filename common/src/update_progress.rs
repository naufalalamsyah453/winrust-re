//! How far an update has got, told by the updater (which runs as SYSTEM, in the background) to the settings panel (which shows it).
//! One small text file next to `WinRust.exe` (readable by every user, writable by the updater only), replaced whole at each step:
//! `phase` is `check`, `download`, `install`, `done`, `uptodate`, `off` or `error`; `pct` is the share of the whole update, 0 to 100.
use std::path::{Path, PathBuf};

/// The name of the file in the program's folder.
pub const FILE: &str = "update-progress.txt";

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Progress {
    /// When it was written (milliseconds since the Unix epoch): a file from an earlier run is told by it.
    pub at: u64,
    pub phase: String,
    /// The file in hand (counted from 1) and the number of files of the phase.
    pub index: usize,
    pub total: usize,
    pub name: String,
    /// Bytes of the file in hand that are in, and its size (0 when not known).
    pub got: u64,
    pub size: u64,
    pub pct: f32,
    /// The version, or the error.
    pub msg: String,
}

impl Progress {
    /// Nothing more will be written for this run.
    #[must_use]
    pub fn finished(&self) -> bool {
        matches!(self.phase.as_str(), "done" | "uptodate" | "off" | "error")
    }

    #[must_use]
    pub fn encode(&self) -> String {
        let clean = |s: &str| s.replace(['\r', '\n'], " ");
        format!(
            "at={}\nphase={}\nindex={}\ntotal={}\nname={}\ngot={}\nsize={}\npct={:.1}\nmsg={}\n",
            self.at, self.phase, self.index, self.total, clean(&self.name), self.got, self.size, self.pct, clean(&self.msg)
        )
    }

    /// `None` for anything that is not a progress file.
    #[must_use]
    pub fn decode(text: &str) -> Option<Self> {
        let mut p = Self::default();
        let mut seen = false;
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            match k {
                "at" => p.at = v.parse().ok()?,
                "phase" => { p.phase = v.to_owned(); seen = true }
                "index" => p.index = v.parse().ok()?,
                "total" => p.total = v.parse().ok()?,
                "name" => p.name = v.to_owned(),
                "got" => p.got = v.parse().ok()?,
                "size" => p.size = v.parse().ok()?,
                "pct" => p.pct = v.parse::<f32>().ok()?.clamp(0.0, 100.0),
                "msg" => p.msg = v.to_owned(),
                _ => {}
            }
        }
        seen.then_some(p)
    }
}

/// Where the file is, for the program folder `dir`.
#[must_use]
pub fn path(dir: &Path) -> PathBuf {
    dir.join(FILE)
}

/// Writes `p` whole (a reader never sees half of it): to a neighbour, then renamed over.
pub fn write(dir: &Path, p: &Progress) {
    let (tmp, dst) = (dir.join(format!("{FILE}.tmp")), path(dir));
    if std::fs::write(&tmp, p.encode()).is_ok() && std::fs::rename(&tmp, &dst).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

#[must_use]
pub fn read(dir: &Path) -> Option<Progress> {
    Progress::decode(&std::fs::read_to_string(path(dir)).ok()?)
}

/// Milliseconds since the Unix epoch.
#[must_use]
pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// The share of the whole update (0 to 100) at a point of it: the check takes the first 5, the downloads up to 75 (by bytes when the
/// sizes are known, else by files), the installation the rest (by files).
#[must_use]
pub fn percent(phase: &str, index: usize, total: usize, done_bytes: u64, got: u64, all_bytes: u64) -> f32 {
    let share = |a: usize, n: usize| if n == 0 { 0.0 } else { a as f32 / n as f32 };
    match phase {
        "check" => 2.0,
        "download" if all_bytes > 0 => 5.0 + 70.0 * ((done_bytes + got).min(all_bytes) as f32 / all_bytes as f32),
        "download" => 5.0 + 70.0 * share(index.saturating_sub(1), total),
        "install" => 75.0 + 25.0 * share(index.saturating_sub(1), total),
        _ => 100.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_progress_file_reads_back_as_written_and_a_foreign_file_is_none() {
        let p = Progress { at: 1_700_000_000_123, phase: "download".into(), index: 2, total: 5, name: "topbar.exe".into(), got: 1_000_000, size: 4_000_000, pct: 33.3, msg: "v0.8.44".into() };
        assert_eq!(Progress::decode(&p.encode()), Some(p));
        assert_eq!(Progress::decode("hello"), None);
        assert_eq!(Progress::decode("phase=download\npct=oops\n"), None);
    }
    #[test]
    fn only_the_last_phases_are_final() {
        for (phase, end) in [("check", false), ("download", false), ("install", false), ("done", true), ("uptodate", true), ("off", true), ("error", true)] {
            assert_eq!(Progress { phase: phase.into(), ..Default::default() }.finished(), end, "{phase}");
        }
    }
    #[test]
    fn the_percent_runs_from_the_check_through_the_downloads_to_the_installation() {
        assert!((percent("check", 0, 0, 0, 0, 0) - 2.0).abs() < 1e-3);
        assert!((percent("download", 1, 2, 0, 0, 1000) - 5.0).abs() < 1e-3);
        assert!((percent("download", 2, 2, 600, 400, 1000) - 75.0).abs() < 1e-3, "all bytes in");
        assert!((percent("download", 2, 4, 0, 0, 0) - 22.5).abs() < 1e-3, "by files when the sizes are unknown");
        assert!((percent("install", 1, 2, 0, 0, 0) - 75.0).abs() < 1e-3);
        assert!((percent("install", 2, 2, 0, 0, 0) - 87.5).abs() < 1e-3);
        assert!((percent("done", 0, 0, 0, 0, 0) - 100.0).abs() < 1e-3);
    }
    #[test]
    fn the_file_is_replaced_whole_and_read_from_its_folder() {
        let dir = std::env::temp_dir().join(format!("winrust-progress-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(read(&dir), None);
        write(&dir, &Progress { phase: "install".into(), index: 1, total: 3, ..Default::default() });
        write(&dir, &Progress { phase: "done".into(), msg: "v1".into(), ..Default::default() });
        assert_eq!(read(&dir).map(|p| p.phase), Some("done".into()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
