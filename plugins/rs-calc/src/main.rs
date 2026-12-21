#![windows_subsystem = "windows"]
//! rs-calc [C:\Windows\System32\calc.exe ...]   The calculator of WinRust Refork, a window of `winrust-ui` in the Obsidian design. Windows starts it in place of
//! its own one (Image File Execution Options) and then puts that one's path first: it is not an argument of ours.
//!
//! rs-calc --render <png> [state=]<name> [light] [scale=1.5] [lang=ru] [hover=id] [focus=id] [click=id,..]   a state of the design as a picture (no window)
//! rs-calc --render-all <dir>              every state, dark and light, scale 1 and 1.5
//! rs-calc --bench [open|hover|rest]       what the window costs (windows off the screen)
//!
//! The states are `view::demo::STATES`; a name that is not one is an error, not a picture.
#[macro_use]
extern crate winrust_common;

mod expr;
mod func;
mod history;
mod keys;
mod locale;
mod model;
mod num;
mod prog;
mod shell;
mod store;
mod texts;
mod units;
mod view;

use winrust_ui::core::place_path;
use winrust_ui::window::{Options, quit, run};

use view::demo::{STATES, mode_of};

/// The arguments of a render made ready for `winrust_ui::render::cli`: a bare state name becomes `state=`, the stage is the state's window and
/// 40 DIPs round it. `Err` names an argument that is nothing.
fn prepare(args: &[String]) -> Result<Vec<String>, String> {
    let Some(at) = args.iter().position(|a| a == "--render") else { return Ok(args.to_vec()) };
    let rest = (at + 2).min(args.len());
    let mut out = args[..rest].to_vec();
    let mut state = "std";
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
    let (w, h) = view::stage(mode_of(state));
    out.extend([format!("state={state}"), size.0.unwrap_or(format!("w={w}")), size.1.unwrap_or(format!("h={h}"))]);
    Ok(out)
}

fn main() {
    winrust_common::crash::install("rs-calc"); // a panic leaves its message in %LOCALAPPDATA%\WinRust\crash.log before the abort
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--version") {
        println!("rs-calc {}", env!("CARGO_PKG_VERSION")); // the installer's smoke start: prints and ends, no window
        quit(0);
    }
    if args.iter().any(|a| matches!(a.as_str(), "--render" | "--render-all" | "--bench" | "--selftest")) {
        // the renders are English unless told otherwise, whatever the machine says: the design is
        winrust_common::use_lang(args.iter().find_map(|a| a.strip_prefix("lang=")).map_or(winrust_common::Lang::En, winrust_common::Lang::parse));
        let code = match prepare(&args) {
            Ok(a) => winrust_ui::render::cli(&a, view::demo::demo, &STATES).unwrap_or(2),
            Err(why) => {
                eprintln!("rs-calc: {why}");
                2
            }
        };
        quit(code as u32);
    }
    if shell::another_came_forward() {
        quit(0);
    }
    let app = view::View::live(winrust_common::local_file("rs-calc.txt"));
    let size = app.size();
    let code = run(Box::new(app), Options { class: shell::CLASS, size, icon: 1, place_file: place_path("rs-calc") });
    // no window could be made (no Direct2D device): the user still gets a calculator
    if code != 0 && shell::windows_calculator(shell::calc_args(&args)) {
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
        assert_eq!(prepare(&args("--render a.png prog light")).unwrap(), args("--render a.png light state=prog w=696 h=648"));
        assert_eq!(prepare(&args("--render a.png state=conv")).unwrap(), args("--render a.png state=conv w=440 h=648"));
        assert!(prepare(&args("--render a.png progg")).unwrap_err().contains("prog"));
        assert!(prepare(&args("--render a.png colour=red")).is_err());
        assert_eq!(prepare(&args("--bench rest")).unwrap(), args("--bench rest"));
        assert!(prepare(&args("--render")).is_ok());
    }
}