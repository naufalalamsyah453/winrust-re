#![windows_subsystem = "windows"]
//! rs-diskmgmt   Disk Management of WinRust REfork, a window of `winrust-ui`. It opens in place of Windows' own: the installer sends
//! `mmc.exe diskmgmt.msc` here, and those two arguments are dropped (`cmdline`).
//!
//! rs-diskmgmt --render <png> <state> [light] [scale=1.5] [lang=ru] [max]   a state of the design as a picture, on made-up disks
//! rs-diskmgmt --render-all <dir>                                         every state, dark and light, scale 1 and 1.5
//! rs-diskmgmt --bench [open|hover|rest|memory|all]                       what the window costs, on made-up disks
//! rs-diskmgmt --bench layout [report]                                    this PC's disks, read only: time to the full layout, memory
//! rs-diskmgmt --selftest window | ...                                    the toolkit's self-tests on the made-up window
//!
//! No render, test, self-test or benchmark changes a disk, a partition, a volume, a label or a letter: the only code that does is
//! `real::Real`, reached from `ops::run` after the user confirmed a dialog.
#[macro_use]
extern crate winrust_common;

mod bench;
mod cmdline;
mod jobs;
mod layout;
mod ops;
mod real;
mod reader;
mod rules;
mod size;
mod store;
mod system;
mod texts;
mod view;
mod wmi;

use winrust_ui::core::place_path;
use winrust_ui::window::{Options, quit, run};

use view::demo::STATES;

/// The stage of a render: the mockup's window of 1040 x 660 with 40 round it.
fn render_args(mut args: Vec<String>) -> Vec<String> {
    let Some(at) = args.iter().position(|a| a == "--render") else { return args };
    for a in args.iter_mut().skip(at + 2) {
        if STATES.contains(&a.as_str()) {
            *a = format!("state={a}");
        }
    }
    for (k, v) in [("w", "1120"), ("h", "740")] {
        if !args.iter().any(|a| a.starts_with(&format!("{k}="))) {
            args.push(format!("{k}={v}"));
        }
    }
    args
}

fn main() {
    winrust_common::crash::install("rs-diskmgmt");
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--version") {
        println!("rs-diskmgmt {}", env!("CARGO_PKG_VERSION")); // the installer's smoke start: prints and ends, no window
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
    // no Direct2D here: Windows' own Disk Management, past the redirect that sent us its start
    if winrust_ui::gfx::Gfx::new(1.0).is_err() {
        quit(u32::from(!system::start_windows_disk_management()));
    }
    // one window at a time: a second start brings the first forward
    if !start.relaunched && system::bring_forward() {
        quit(0);
    }
    let code = run(Box::new(view::View::live()), Options { class: system::CLASS, size: (1040.0, 660.0), icon: 1, place_file: place_path("rs-diskmgmt") });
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
        assert_eq!(render_args(a("--render x.png resize light")), a("--render x.png state=resize light w=1120 h=740"));
        assert_eq!(render_args(a("--render x.png state=data w=900")), a("--render x.png state=data w=900 h=740"));
        assert_eq!(render_args(a("--bench layout")), a("--bench layout"));
    }
}