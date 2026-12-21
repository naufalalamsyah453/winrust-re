#![windows_subsystem = "windows"]
//! rs-regedit ["C:\Windows\regedit.exe"] [file.reg | /s file.reg | /e file.reg [key]]   The Registry Editor of WinRust Refork, a window of
//! `winrust-ui` in the Obsidian design. Windows starts it in place of its own one (Image File Execution Options) and puts that one's
//! path first: it is not an argument of ours. What the switches do is in `cmdline.rs`.
//!
//! rs-regedit --render <png> [state=]<name> [light] [scale=1.5] [lang=ru]   a state of the design as a picture (made-up keys, no window)
//! rs-regedit --render-all <dir>     every state, dark and light, scale 1 and 1.5
//! rs-regedit --bench                what reading this machine's registry costs: READ ONLY; `--bench ui [..]` is the toolkit's own
//! rs-regedit --selftest [..]        the toolkit's checks of the window, on the made-up keys
#[macro_use]
extern crate winrust_common;

mod bench;
mod cmdline;
mod find;
mod live;
mod model;
mod ops;
mod reg;
mod regfile;
mod settings;
mod shell;
mod texts;
mod view;

use std::path::Path;
use std::sync::Arc;

use winrust_ui::core::place_path;
use winrust_ui::window::{Options, quit, run};

use cmdline::Start;
use live::Live;
use ops::Backups;
use view::demo::{STATES, demo, window_of};

const CLASS: &str = "WinRustRegistryEditor";

/// The arguments of a render made ready for `winrust_ui::render::cli`: a bare state name becomes `state=`, the stage is the state's
/// window and 40 DIPs round it. `Err` names an argument that is nothing.
fn prepare(args: &[String]) -> Result<Vec<String>, String> {
    let Some(at) = args.iter().position(|a| a == "--render") else { return Ok(args.to_vec()) };
    let rest = (at + 2).min(args.len());
    let mut out = args[..rest].to_vec();
    let mut state = "key";
    let mut size: (Option<String>, Option<String>) = (None, None); // a stage given by the caller (the installer's previews) wins
    for a in &args[rest..] {
        match a.split_once('=') {
            Some(("state", v)) => state = v,
            Some(("w", _)) => size.0 = Some(a.clone()),
            Some(("h", _)) => size.1 = Some(a.clone()),
            Some(("scale" | "lang" | "hover" | "focus" | "click", _)) => out.push(a.clone()),
            None if a == "light" => out.push(a.clone()),
            None => state = a,
            Some((k, _)) => return Err(format!("unknown argument {k}=")),
        }
    }
    if !STATES.contains(&state) {
        return Err(format!("unknown state `{state}`; the states are: {}", STATES.join(" ")));
    }
    let (w, h, max) = window_of(state);
    let (w, h) = if max { (w, h) } else { (w + 80.0, h + 80.0) };
    out.extend([format!("state={state}"), size.0.unwrap_or(format!("w={w}")), size.1.unwrap_or(format!("h={h}"))]);
    if max {
        out.push("max".into());
    }
    Ok(out)
}

/// The arguments that are ours alone: pictures, numbers, checks. The exit code, or None for an ordinary start.
fn service(args: &[String]) -> Option<i32> {
    let first = args.first()?.as_str();
    if !matches!(first, "--render" | "--render-all" | "--bench" | "--selftest") {
        return None;
    }
    // the renders are English unless told otherwise, whatever the machine says: the design is
    winrust_common::use_lang(args.iter().find_map(|a| a.strip_prefix("lang=")).map_or(winrust_common::Lang::En, winrust_common::Lang::parse));
    match (first, args.get(1).map(String::as_str)) {
        ("--bench", Some("ui")) => return winrust_ui::render::cli(&[vec!["--bench".to_string()], args[2..].to_vec()].concat(), demo, &STATES),
        ("--bench", _) => return Some(bench::run()),
        _ => {}
    }
    match prepare(args) {
        Ok(a) => winrust_ui::render::cli(&a, demo, &STATES),
        Err(why) => {
            eprintln!("rs-regedit: {why}");
            Some(2)
        }
    }
}

fn backups() -> Backups {
    Backups::new(winrust_common::local_file("regedit-backups"))
}

/// `/s file.reg`: the file is added with every rule of an import from the window (no protected key is deleted, what is changed is
/// saved to a backup first, nothing is written when the backup fails) and no question; regedit's own /s asks nothing either. The exit
/// code: 0 done, 1 the file cannot be read or is not a registry file, 2 refused or failed.
fn silent(file: &Path) -> u32 {
    let Ok(list) = ops::read_file(file) else { return 1 };
    match ops::import(&Live, &backups(), &list, "import") {
        Ok(_) => 0,
        Err(_) => 2,
    }
}

/// `/e file.reg key`: the key, with everything under it, into the file, as regedit writes it. Without a key regedit exports the
/// whole registry; we do not (a file of hundreds of megabytes nobody named): exit code 1.
fn export(file: &Path, key: Option<&str>) -> u32 {
    match key.and_then(model::normalize) {
        Some(k) if ops::export(&Live, &k, file).is_ok() => 0,
        _ => 1,
    }
}

fn main() {
    winrust_common::crash::install("rs-regedit"); // a panic leaves its message in %LOCALAPPDATA%\WinRust\crash.log before the abort
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--version") {
        println!("rs-regedit {}", env!("CARGO_PKG_VERSION")); // the installer's smoke start: prints and ends, no window
        quit(0);
    }
    if let Some(code) = service(&args) {
        quit(code as u32);
    }
    let (start, _ignored) = cmdline::parse(&args);
    let import = match start {
        Start::Silent(file) => quit(silent(&file)),
        Start::Export { file, key } => quit(export(&file, key.as_deref())),
        Start::Window { import } => import,
    };
    let mut app = view::View::new(view::Env { reg: Arc::new(Live), backups: backups().dir, settings: Some(winrust_common::local_file("rs-regedit.txt")), admin: shell::elevated() });
    if let Some(f) = import {
        app.ask_import(&f);
    }
    let code = run(Box::new(app), Options { class: CLASS, size: (1000.0, 640.0), icon: 1, place_file: place_path("rs-regedit") });
    // no window could be made (no Direct2D device): the user still gets a registry editor
    let tail: Vec<String> = if args.first().is_some_and(|a| cmdline::is_regedit(a)) { args[1..].to_vec() } else { args.clone() };
    if code != 0 && shell::windows_regedit(&tail) {
        quit(0);
    }
    quit(code as u32);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn a_render_gets_the_window_of_its_state() {
        assert_eq!(prepare(&args("--render a.png edit-hex light")).unwrap(), args("--render a.png light state=edit-hex w=1080 h=720"));
        assert_eq!(prepare(&args("--render a.png state=maximized")).unwrap(), args("--render a.png state=maximized w=1240 h=820 max"));
        assert!(prepare(&args("--render a.png keyy")).unwrap_err().contains("key"));
        assert!(prepare(&args("--render a.png colour=red")).is_err());
        assert_eq!(prepare(&args("--bench")).unwrap(), args("--bench"));
    }

    #[test]
    fn every_state_is_built_on_made_up_keys() {
        // a state runs on `Fake` and reads nothing of this machine
        for s in STATES {
            let _ = demo(s);
        }
    }
}
