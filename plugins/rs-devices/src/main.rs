#![windows_subsystem = "windows"]
//! rs-devices [C:\Windows\System32\mmc.exe C:\Windows\system32\devmgmt.msc [/s]]   The Device Manager of WinRust REfork, a window of
//! `winrust-ui` in the Obsidian design. rs-mmc, mmc.exe's stand-in, starts it for devmgmt.msc with mmc's own arguments, which it ignores.
//! rs-devices --version                  prints the version and ends (the installer's smoke start)
//!
//! rs-devices --render <png> [state=]<name> [light] [scale=1.5] [lang=ru] [hover=id] [focus=id] [click=id,..]   a state of the design
//! rs-devices --render-all <dir>          every state, dark and light, scale 1 and 1.5
//! rs-devices --bench [open|hover|rest]   what the window costs (windows off the screen)
//! rs-devices --bench tree                reads this machine's device tree, read only: time, count, memory (no names are printed)
//!
//! The states are `view::demo::STATES`; a name that is not one is an error, not a picture.
#[macro_use]
extern crate winrust_common;

mod guard;
mod model;
mod shell;
mod store;
mod sys;
mod texts;
mod view;

use winrust_ui::core::place_path;
use winrust_ui::window::{Options, quit, run};

use view::demo::STATES;

/// The arguments of a render made ready for `winrust_ui::render::cli`: a bare state name becomes `state=`, the stage is the window and
/// 40 DIPs round it (the maximized state fills the mockup's 1240 x 820). `Err` names an argument that is nothing.
fn prepare(args: &[String]) -> Result<Vec<String>, String> {
    let Some(at) = args.iter().position(|a| a == "--render") else { return Ok(args.to_vec()) };
    let rest = (at + 2).min(args.len());
    let mut out = args[..rest].to_vec();
    let mut state = "attention";
    for a in &args[rest..] {
        match a.split_once('=') {
            Some(("state", v)) => state = v,
            Some(("w" | "h", _)) => out.push(a.clone()), // a stage given by the caller (the installer's previews) wins
            Some(("scale" | "lang" | "hover" | "focus" | "click", _)) => out.push(a.clone()),
            None if a == "light" => out.push(a.clone()),
            None => state = a,
            Some((k, _)) => return Err(format!("unknown argument {k}=")),
        }
    }
    if !STATES.contains(&state) {
        return Err(format!("unknown state `{state}`; the states are: {}", STATES.join(" ")));
    }
    out.push(format!("state={state}"));
    if state == "maximized" {
        out.extend(["max".into(), "w=1240".into(), "h=820".into()]);
    } else if !out.iter().any(|a| a.starts_with("w=")) {
        out.extend([format!("w={}", view::SIZE.0 + 80.0), format!("h={}", view::SIZE.1 + 80.0)]);
    }
    Ok(out)
}

/// `--bench tree`: the whole tree read as the window reads it, timed, and what the process holds after it.
fn bench_tree() -> i32 {
    use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut times = Vec::new();
    let mut devs = Vec::new();
    for _ in 0..5 {
        let t = std::time::Instant::now();
        devs = sys::read_all();
        times.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    // SAFETY: an out-struct of ours with its size.
    let mem = unsafe {
        let mut m: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        m.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        GetProcessMemoryInfo(GetCurrentProcess(), &mut m, m.cb);
        m
    };
    let present = devs.iter().filter(|d| d.st != model::St::Gone).count();
    let bad = devs.iter().filter(|d| d.st.bad()).count();
    let classes = model::groups(&devs, &(0..devs.len()).collect::<Vec<_>>()).len();
    let on_path = devs.iter().filter(|d| d.system_disk).count();
    println!("tree: {} devices ({present} present, {bad} with a problem) in {classes} classes; {on_path} on the system drive's path", devs.len());
    println!("read: first {:.0} ms, then {}", times[0], times[1..].iter().map(|t| format!("{t:.0}")).collect::<Vec<_>>().join(" / "));
    println!("memory after it: working set {:.1} MB, peak {:.1} MB", mem.WorkingSetSize as f64 / 1048576.0, mem.PeakWorkingSetSize as f64 / 1048576.0);
    0
}

fn main() {
    winrust_common::crash::install("rs-devices"); // a panic leaves its message in %LOCALAPPDATA%\WinRust\crash.log before the abort
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--version") {
        println!("rs-devices {}", env!("CARGO_PKG_VERSION")); // the installer's smoke start: prints and ends, no window
        quit(0);
    }
    if args.iter().any(|a| a == "--bench") && args.iter().any(|a| a == "tree") {
        quit(bench_tree() as u32);
    }
    if args.iter().any(|a| matches!(a.as_str(), "--render" | "--render-all" | "--bench" | "--selftest")) {
        // the renders are English unless told otherwise, whatever the machine says: the design is
        winrust_common::use_lang(args.iter().find_map(|a| a.strip_prefix("lang=")).map_or(winrust_common::Lang::En, winrust_common::Lang::parse));
        let code = match prepare(&args) {
            Ok(a) => winrust_ui::render::cli(&a, view::demo::demo, &STATES).unwrap_or(2),
            Err(why) => {
                eprintln!("rs-devices: {why}");
                2
            }
        };
        quit(code as u32);
    }
    shell::wait_for_predecessor(&args);
    if shell::another_came_forward() {
        quit(0);
    }
    let app = view::View::live(winrust_common::local_file("rs-devices.txt"));
    let code = run(Box::new(app), Options { class: shell::CLASS, size: view::SIZE, icon: 1, place_file: place_path("rs-devices") });
    // no window could be made (no Direct2D device): the user still gets a Device Manager
    if code != 0 && shell::windows_device_manager() {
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
        assert_eq!(prepare(&args("--render a.png refusal light")).unwrap(), args("--render a.png light state=refusal w=1140 h=740"));
        assert_eq!(prepare(&args("--render a.png state=maximized scale=1.5")).unwrap(), args("--render a.png scale=1.5 state=maximized max w=1240 h=820"));
        assert!(prepare(&args("--render a.png refusall")).unwrap_err().contains("refusal"));
        assert!(prepare(&args("--render a.png colour=red")).is_err());
        assert_eq!(prepare(&args("--bench rest")).unwrap(), args("--bench rest"));
    }
}
