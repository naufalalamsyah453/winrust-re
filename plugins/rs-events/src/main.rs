#![windows_subsystem = "windows"]
//! rs-events [/c:<log>] [/l:<file.evtx>] [/f:<xpath>]   The Event Viewer of WinRust Refork, a window of `winrust-ui`. It opens in place of
//! Windows' own (`eventvwr.exe` and `mmc eventvwr.msc` are sent here by the installer): see `cmdline` for what of their lines is read.
//!
//! rs-events --render <png> <state> [light] [scale=1.5] [lang=ru] [max]   a state of the design as a picture, on made-up events
//! rs-events --render-all <dir>                                         every state, dark and light, scale 1 and 1.5
//! rs-events --bench [open|hover|scroll|rest|memory|all]                what the window costs (made-up events, windows off the screen)
//! rs-events --bench logs                                               this PC's logs, read only: the time to the first rows of System
//!                                                                      and Application, to the list of all logs, and the memory of
//!                                                                      10 000 events
//! rs-events --selftest window | ...                                    the toolkit's self-tests on the made-up window
//!
//! The renders and the generic benchmark never read a log; `--bench logs` reads (never writes, never clears) this PC's logs.
#[macro_use]
extern crate winrust_common;

mod bench;
mod cmdline;
mod evt;
mod export;
mod jobs;
mod logs;
mod model;
mod publishers;
mod query;
mod store;
mod system;
mod time;
mod values;
mod view;
mod xml;

use winrust_ui::core::place_path;
use winrust_ui::window::{Options, quit, run};

use view::demo::STATES;

/// The stage of a render: the mockup's window of 1060 x 660 with 40 round it.
fn render_args(mut args: Vec<String>) -> Vec<String> {
    let Some(at) = args.iter().position(|a| a == "--render") else { return args };
    // a bare state name after the file is `state=<name>`
    for a in args.iter_mut().skip(at + 2) {
        if STATES.contains(&a.as_str()) {
            *a = format!("state={a}");
        }
    }
    for (k, v) in [("w", "1140"), ("h", "740")] {
        if !args.iter().any(|a| a.starts_with(&format!("{k}="))) {
            args.push(format!("{k}={v}"));
        }
    }
    args
}

fn main() {
    winrust_common::crash::install("rs-events");
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--version") {
        println!("rs-events {}", env!("CARGO_PKG_VERSION")); // the installer's smoke start: prints and ends, no window
        quit(0);
    }
    let tool = args.iter().any(|a| matches!(a.as_str(), "--render" | "--render-all" | "--bench" | "--selftest"));
    if tool {
        let lang = args.iter().find_map(|a| a.strip_prefix("lang=")).map_or(winrust_common::Lang::En, winrust_common::Lang::parse);
        winrust_common::use_lang(lang);
        if let Some(code) = bench::cli(&args) {
            quit(code);
        }
        let r = render_args(args.clone());
        if let Some(code) = winrust_ui::render::cli(&r, view::demo::demo, &STATES) {
            quit(code as u32);
        }
    }
    let start = cmdline::parse(&args);
    // no Direct2D here: Windows' own viewer, past the redirect that sent us its start
    if winrust_ui::gfx::Gfx::new(1.0).is_err() {
        let own: Vec<String> = args.iter().skip_while(|a| a.to_lowercase().ends_with(".exe") || a.to_lowercase().ends_with(".msc")).filter(|a| *a != cmdline::RELAUNCHED).cloned().collect();
        quit(u32::from(!system::start_windows_viewer(&own)));
    }
    // one viewer at a time: a second start hands its log to the first and ends
    if !start.relaunched && system::hand_over(start.log.as_ref(), start.filter.as_deref()) {
        quit(0);
    }
    let app = view::Viewer::live(start.log, start.filter);
    let code = run(Box::new(app), Options { class: system::CLASS, size: (1060.0, 660.0), icon: 1, place_file: place_path("rs-events") });
    quit(code as u32);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn a_render_gets_its_state_and_the_mockups_stage() {
        assert_eq!(render_args(a("--render x.png menu light")), a("--render x.png state=menu light w=1140 h=740"));
        assert_eq!(render_args(a("--render x.png state=xml w=900")), a("--render x.png state=xml w=900 h=740"));
        assert_eq!(render_args(a("--bench open")), a("--bench open"));
    }
}
