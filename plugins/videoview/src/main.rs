#![windows_subsystem = "windows"]
// What the later steps fill (the shell, the transport controls, the shelf, the timed text, the single instance) is empty or not yet called:
// its stubs are not dead, they are waiting. Taken out as the last of those steps lands.
#![allow(dead_code)]
//! videoview [file | folder] ...   The video player of WinRust REfork, a window of `winrust-ui` in the Obsidian design.
//!
//! videoview --render <png> [state=]<name> [light] [scale=1.5] [lang=ru] [w= h=] [max]   a state of the design as a picture (no window)
//! videoview --render-all <dir>                                every state, dark and light, scale 1 and 1.5
//! videoview --bench [open|hover|menu|scroll|resize|rest]      what the window costs (windows off the screen)
//! videoview --selftest window                                 the host, on windows off the screen
//! videoview --selftest engine <clip> [folder]                 the engine alone, on a window nobody sees
//! videoview --selftest probe <clip> [folder]                  the facts and the preview frames of a file
//! videoview --selftest play <clip> [folder]                   the whole window with the real engine: open, play, pause, seek, speed, the
//!                                                             end; pictures of the window and a report go to the folder (no window shown)
//!
//! The states are the mockup's "Preview states" (`view::demo::STATES`); a name that is not one is an error, not a picture.
//! No window, no engine and no file of the user is touched by a render.
#[macro_use]
extern crate winrust_common;

mod chapters;
mod engine;
mod keys;
mod look;
mod model;
mod probe;
mod queue;
mod seek;
mod shelf;
mod shell;
mod single;
mod smtc;
mod store;
mod subs;
#[cfg(test)]
mod texts;
mod time;
mod timedtext;
mod types;
mod view;

use winrust_ui::core::place_path;
use winrust_ui::window::{Options, quit, run};

use view::demo::STATES;

/// The video files the player opens (what the system has a decoder for may be more). The same list as the file manager's
/// (`rust-explorer/src/fm/look.rs`) and the installer's: keep them in step.
pub const EXTS: [&str; 7] = ["mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv"];

/// The stage a render is made on when `w=` and `h=` are not given (PLAN 5.2): the window of the plan's normal size, 1040 x 585, with the
/// stage's 40 DIPs round it; the mini player and the full screen have their own. `(w, h, max)`.
fn stage_for(state: &str) -> (&'static str, &'static str, bool) {
    match state {
        "mini" | "mini-playing" => ("480", "305", false),
        "fullscreen" => ("1240", "820", true),
        _ => ("1120", "665", false),
    }
}

/// The arguments of a render made ready for `winrust_ui::render::cli`: a bare state name (`--render a.png paused`) becomes `state=paused`,
/// the stage's size is filled in for the state, and a state that does not exist (or an argument nobody knows) is an `Err` with the reason,
/// since a typo must not produce a picture of the wrong thing. Anything that is not `--render` goes through as it is.
fn prepare(args: &[String]) -> Result<Vec<String>, String> {
    let Some(at) = args.iter().position(|a| a == "--render") else { return Ok(args.to_vec()) };
    let mut out = args[..=at].to_vec();
    // the picture's file is the argument right after the flag
    if let Some(file) = args.get(at + 1) {
        out.push(file.clone());
    }
    let mut state = String::new();
    for a in args.iter().skip(at + 2) {
        match a.split_once('=') {
            Some(("state", v)) => {
                state = v.to_string();
                out.push(a.clone());
            }
            Some(("w" | "h" | "scale" | "lang" | "hover" | "focus" | "click", _)) => out.push(a.clone()),
            Some((k, _)) => return Err(format!("unknown argument {k}=")),
            None if matches!(a.as_str(), "light" | "max") => out.push(a.clone()),
            None if STATES.contains(&a.as_str()) => {
                state = a.clone();
                out.push(format!("state={a}"));
            }
            None => return Err(format!("unknown state or argument `{a}`; the states are: {}", STATES.join(" "))),
        }
    }
    if !state.is_empty() && !STATES.contains(&state.as_str()) {
        return Err(format!("unknown state `{state}`; the states are: {}", STATES.join(" ")));
    }
    let (w, h, max) = stage_for(&state);
    for (k, v) in [("w", w), ("h", h)] {
        if !out.iter().any(|a| a.starts_with(&format!("{k}="))) {
            out.push(format!("{k}={v}"));
        }
    }
    if max && !out.iter().any(|a| a == "max") {
        out.push("max".into());
    }
    Ok(out)
}

/// `lang=ru` (or en, ja, pt, zh) among the arguments of a render: its language, for this process only (the renders are English otherwise,
/// whatever the machine says: the design is).
fn render_language(args: &[String]) {
    let asked = args.iter().any(|a| matches!(a.as_str(), "--render" | "--render-all" | "--bench" | "--selftest"));
    if !asked {
        return;
    }
    let lang = args.iter().find_map(|a| a.strip_prefix("lang=")).map_or(winrust_common::Lang::En, winrust_common::Lang::parse);
    winrust_common::use_lang(lang);
}

fn main() {
    winrust_common::crash::install("videoview"); // a panic leaves its message in %LOCALAPPDATA%\WinRust\crash.log before the abort
    let args: Vec<String> = std::env::args().skip(1).collect();
    render_language(&args);
    let args = match prepare(&args) {
        Ok(a) => a,
        Err(why) => {
            eprintln!("videoview: {why}");
            quit(2);
        }
    };
    // the engine's own self-test, which the generic ones of the ui crate know nothing of: it needs a clip
    if let Some(i) = args.iter().position(|a| a == "--selftest") {
        match args.get(i + 1).map(String::as_str) {
            Some("engine") => quit(engine::mf::selftest(&args[i + 2..]) as u32),
            Some("probe") => quit(probe::selftest(&args[i + 2..]) as u32),
            Some("play") => quit(view::selftest::run(&args[i + 2..]) as u32),
            _ => {}
        }
    }
    if let Some(code) = winrust_ui::render::cli(&args, view::demo::demo, &STATES) {
        quit(code as u32);
    }
    // one window at a time: a copy that finds another one running hands it the paths, and ends (PLAN 3.6)
    let files = single::absolute(files_of(&args));
    if !single::hold() && single::running().is_some_and(|window| single::hand_over(window, &files)) {
        quit(0);
    }
    let app = view::View::live(view::Paths::user(), files);
    let code = run(Box::new(app), Options { class: single::CLASS, size: (1040.0, 585.0), icon: 1, place_file: place_path("videoview") });
    quit(code as u32);
}

/// The files and folders of the command line: whatever is not a switch. Several are the queue, a folder stands for the videos in it
/// (`queue::Queue::open` decides); none opens an empty window.
fn files_of(args: &[String]) -> Vec<std::path::PathBuf> {
    args.iter().filter(|a| !a.is_empty() && !a.starts_with("--")).map(std::path::PathBuf::from).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn a_render_names_its_state_either_way_and_gets_the_planned_stage() {
        let bare = prepare(&args("--render a.png nothing-open light scale=1.5")).unwrap();
        assert_eq!(bare, args("--render a.png state=nothing-open light scale=1.5 w=1120 h=665"));
        assert_eq!(prepare(&args("--render a.png state=nothing-open light scale=1.5")).unwrap(), bare);
        // a size given stays; the missing one is filled; the mini player and the full screen have their own stages
        assert_eq!(prepare(&args("--render a.png paused w=900")).unwrap(), args("--render a.png state=paused w=900 h=665"));
        assert_eq!(prepare(&args("--render a.png mini")).unwrap(), args("--render a.png state=mini w=480 h=305"));
        assert_eq!(prepare(&args("--render a.png fullscreen")).unwrap(), args("--render a.png state=fullscreen w=1240 h=820 max"));
        // no state: the plain window
        assert_eq!(prepare(&args("--render a.png lang=ru")).unwrap(), args("--render a.png lang=ru w=1120 h=665"));
    }

    #[test]
    fn a_state_that_does_not_exist_is_an_error_not_a_picture() {
        for bad in ["--render a.png nothing-opn", "--render a.png state=nothing-opn", "--render a.png paused sideways", "--render a.png colour=red"] {
            assert!(prepare(&args(bad)).is_err(), "{bad}");
        }
        assert!(prepare(&args("--render a.png state=nothing-opn")).unwrap_err().contains("nothing-open"), "the error lists the states");
    }

    #[test]
    fn the_command_line_is_the_files_and_folders_and_not_the_switches() {
        assert_eq!(files_of(&args("a.mkv C:\\v\\b.mp4")), vec![std::path::PathBuf::from("a.mkv"), std::path::PathBuf::from("C:\\v\\b.mp4")]);
        // a name with spaces arrives as one argument; an empty one is nothing
        let spaced = vec!["C:\\my films\\a b.mkv".to_string(), String::new(), "--selftest".to_string(), "D:\\folder".to_string()];
        assert_eq!(files_of(&spaced), vec![std::path::PathBuf::from("C:\\my films\\a b.mkv"), std::path::PathBuf::from("D:\\folder")]);
        assert!(files_of(&[]).is_empty());
        // what the queue makes of several of them is the queue's own rule: the order given, a folder for its videos
        let dir = std::env::temp_dir().join(format!("videoview-cmdline-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for n in ["z.mkv", "a.mkv"] {
            std::fs::write(dir.join(n), b"").unwrap();
        }
        let cli = vec![dir.join("z.mkv").to_string_lossy().into_owned(), dir.to_string_lossy().into_owned()];
        let q = queue::Queue::open(&single::absolute(files_of(&cli)));
        let names: Vec<&str> = q.entries().iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["z.mkv", "a.mkv"], "the file named first, then the folder's videos in the file manager's order, none twice");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn everything_else_goes_through_untouched() {
        for a in ["--render-all out", "--bench open", "--selftest window", "movie.mkv", ""] {
            assert_eq!(prepare(&args(a)).unwrap(), args(a));
        }
    }
}
