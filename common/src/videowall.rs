//! The built-in video wallpaper: what Settings and rust-explorer's desktop window share.
//!
//! Settings writes [`file`] (a few `key=value` lines: `on`, `fps`, `path`) and posts [`msg`] to the desktop window ([`notify`]); the
//! desktop window reads it again, starts or stops its player, and every second asks [`should_play`] whether the picture is worth
//! drawing at all: a video that nobody can see costs the battery for nothing, so it stops while a program covers the desktop,
//! the PC is locked or Battery Saver is on.
use std::path::{Path, PathBuf};

/// The registered message that tells the desktop window to read [`file`] again.
pub const MSG: &str = "WinRustVideoWallpaper";

/// The message's number in this session.
#[must_use]
pub fn msg() -> u32 {
    // SAFETY: a NUL-terminated name.
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::RegisterWindowMessageW(crate::wide(MSG).as_ptr()) }
}

/// `%LOCALAPPDATA%\WinRust\video-wallpaper.txt`.
#[must_use]
pub fn file() -> PathBuf {
    crate::local_file("video-wallpaper.txt")
}

/// How many pictures a second are drawn at most: the video is decoded at its own rate, but the desktop is repainted only this
/// often, which is what costs the CPU and the GPU.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Fps {
    F15,
    #[default]
    F24,
    F30,
}

impl Fps {
    pub const ALL: [Fps; 3] = [Fps::F15, Fps::F24, Fps::F30];

    #[must_use]
    pub fn value(self) -> u32 {
        match self {
            Fps::F15 => 15,
            Fps::F24 => 24,
            Fps::F30 => 30,
        }
    }
    /// 15, 24 or 30; anything else is the default.
    #[must_use]
    pub fn parse(s: &str) -> Fps {
        Fps::ALL.into_iter().find(|f| f.value().to_string() == s.trim()).unwrap_or_default()
    }
}

/// What the user chose.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Setting {
    pub on: bool,
    pub fps: Fps,
    pub path: Option<PathBuf>,
    /// The part of the video that loops, in milliseconds: from `start_ms` to `end_ms`; an `end_ms` of 0 is the end of the video.
    pub start_ms: u64,
    pub end_ms: u64,
}

impl Setting {
    /// Unknown lines and a missing file are the defaults (off, 24, no video).
    #[must_use]
    pub fn parse(text: &str) -> Setting {
        let mut s = Setting::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim();
            match k.trim() {
                "on" => s.on = v == "1",
                "fps" => s.fps = Fps::parse(v),
                "path" if !v.is_empty() => s.path = Some(PathBuf::from(v)),
                "start" => s.start_ms = v.parse().unwrap_or(0),
                "end" => s.end_ms = v.parse().unwrap_or(0),
                _ => {}
            }
        }
        s
    }

    #[must_use]
    pub fn text(&self) -> String {
        format!("on={}\r\nfps={}\r\npath={}\r\nstart={}\r\nend={}\r\n", u8::from(self.on), self.fps.value(), self.path.as_deref().map_or(String::new(), |p| p.display().to_string()), self.start_ms, self.end_ms)
    }

    /// What the player is to play now: the file, when the wallpaper is on and the file is there.
    #[must_use]
    pub fn video(&self) -> Option<&Path> {
        self.path.as_deref().filter(|p| self.on && p.is_file())
    }
}

/// A line in `%LOCALAPPDATA%\WinRust\video-wallpaper.log` (kept under 64 KB: the old half is dropped): why a video did not play.
pub fn log(line: &str) {
    let p = file().with_extension("log");
    let old = std::fs::read_to_string(&p).unwrap_or_default();
    let keep = if old.len() > 64 * 1024 { old.get(old.len() / 2..).unwrap_or("") } else { old.as_str() };
    let _ = std::fs::write(&p, format!("{keep}{line}\r\n"));
}

#[must_use]
pub fn read() -> Setting {
    std::fs::read_to_string(file()).map(|t| Setting::parse(&t)).unwrap_or_default()
}

/// Writes the setting (through a temporary file, so a reader never sees half of it) and tells the desktop window.
pub fn write(s: &Setting) -> bool {
    let p = file();
    let _ = std::fs::create_dir_all(p.parent().unwrap_or(&p));
    let tmp = p.with_extension("tmp");
    let ok = std::fs::write(&tmp, s.text()).is_ok() && std::fs::rename(&tmp, &p).is_ok();
    if ok {
        notify();
    }
    ok
}

/// Tells the desktop window to read [`file`] again.
pub fn notify() {
    let h = crate::deskwall::desktop_window();
    if !h.is_null() {
        // SAFETY: a posted message without pointers.
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(h, msg(), 0, 0) };
    }
}

/// What the machine is doing, as far as the wallpaper cares.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Env {
    /// A program in full screen (a game, a video, a presentation) is in front.
    pub fullscreen: bool,
    /// A maximized window of another program is in front: the desktop is not to be seen.
    pub covered: bool,
    /// The session is locked or at the sign-in screen.
    pub locked: bool,
    /// Windows' Battery Saver is on.
    pub battery_saver: bool,
    /// A live wallpaper of another program (Lively, Wallpaper Engine) is already showing.
    pub other_live: bool,
}

/// Whether the video is worth drawing now: only when somebody can see the desktop and nothing else already paints it.
#[must_use]
pub fn should_play(e: &Env) -> bool {
    !(e.fullscreen || e.covered || e.locked || e.battery_saver || e.other_live)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setting_round_trips_and_odd_input_is_the_default() {
        let s = Setting { on: true, fps: Fps::F30, path: Some(PathBuf::from(r"C:\Videos\loop.mp4")), start_ms: 1500, end_ms: 9000 };
        assert_eq!(Setting::parse(&s.text()), s);
        assert_eq!(Setting::parse(""), Setting::default());
        assert_eq!(Setting::parse("fps=60\r\nnonsense\r\non=yes"), Setting::default(), "60 is not an option, `yes` is not 1");
        assert_eq!((Setting::parse("start=2500\r\nend=oops").start_ms, Setting::parse("start=2500\r\nend=oops").end_ms), (2500, 0));
        assert_eq!(Setting::parse("path=C:\\a=b.mp4").path, Some(PathBuf::from("C:\\a=b.mp4")), "only the first = splits");
    }

    #[test]
    fn fps_options() {
        assert_eq!(Fps::ALL.map(Fps::value), [15, 24, 30]);
        assert_eq!(Fps::parse(" 15 "), Fps::F15);
        assert_eq!(Fps::default(), Fps::F24);
    }

    #[test]
    fn a_video_plays_only_when_on_and_there() {
        let mut s = Setting { on: true, path: Some(std::env::temp_dir().join("winrust-no-such-video.mp4")), ..Setting::default() };
        assert!(s.video().is_none(), "the file is not there");
        let f = std::env::temp_dir().join("winrust-videowall-test.mp4");
        std::fs::write(&f, [0u8; 4]).unwrap();
        s.path = Some(f.clone());
        assert!(s.video().is_some());
        s.on = false;
        assert!(s.video().is_none());
        let _ = std::fs::remove_file(f);
    }

    #[test]
    fn it_pauses_for_each_reason_alone() {
        assert!(should_play(&Env::default()));
        for e in [
            Env { fullscreen: true, ..Env::default() },
            Env { covered: true, ..Env::default() },
            Env { locked: true, ..Env::default() },
            Env { battery_saver: true, ..Env::default() },
            Env { other_live: true, ..Env::default() },
        ] {
            assert!(!should_play(&e), "{e:?}");
        }
    }
}
