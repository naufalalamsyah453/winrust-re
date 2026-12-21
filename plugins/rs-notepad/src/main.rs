#![windows_subsystem = "windows"]
//! rs-notepad [/A | /W] [file]       The notepad of WinRust REfork, a window of `winrust-ui` in the Obsidian design.
//! rs-notepad [/P | /PT] file [printer]   prints the file and ends
//! rs-notepad --wait file            a window of its own, for a program that waits until the file is closed (see `single`)
//!
//! Windows starts it in the place of its own Notepad as `rs-notepad.exe "C:\Windows\System32\notepad.exe" <arguments>` (see `cmdline`).
//!
//! rs-notepad --render <png> [state=]<name> [light] [scale=1.5] [lang=ru] [w= h=] [max]   a state of the design as a picture (no window)
//! rs-notepad --render-all <dir>     every state, dark and light, scale 1 and 1.5
//! rs-notepad --bench                what files of 1 MB and 50 MB cost (no window); `--bench ui [..]` is the toolkit's own
//! rs-notepad --selftest window      the host, on windows off the screen
//! rs-notepad --selftest print <pdf> pages through "Microsoft Print to PDF" into that file
#[macro_use]
extern crate winrust_common;

mod bench;
mod buffer;
mod cmdline;
mod doc;
mod drafts;
mod editor;
mod encoding;
mod find;
mod print;
mod save;
mod shell;
mod single;
mod store;
#[cfg(test)]
mod texts;
mod undo;
mod view;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use winrust_common::local_file;
use winrust_ui::core::place_path;
use winrust_ui::window::{Options, quit, run};

use cmdline::Start;
use view::demo::{STATES, demo};

/// The arguments of a render made ready for the toolkit's own: a bare state name becomes `state=`, the stage gets the mockup's size (a window of
/// 860 x 600, 40 round it), and a state that does not exist is an error, not a picture of something else.
fn prepare(args: &[String]) -> Result<Vec<String>, String> {
    let mut out = args.to_vec();
    if args.first().map(String::as_str) != Some("--render") {
        return Ok(out);
    }
    for a in out.iter_mut().skip(2) {
        if !a.contains('=') && !matches!(a.as_str(), "light" | "max") {
            *a = format!("state={a}");
        }
        if let Some(s) = a.strip_prefix("state=").filter(|s| !STATES.contains(s)) {
            return Err(format!("unknown state `{s}`; the states are: {}", STATES.join(" ")));
        }
    }
    for (k, v) in [("w=", "w=940"), ("h=", "h=680")] {
        if !out.iter().any(|a| a.starts_with(k)) {
            out.push(v.into());
        }
    }
    Ok(out)
}

/// The arguments that are ours alone: pictures, numbers, checks. The exit code, or None for an ordinary start.
fn service(args: &[String]) -> Option<i32> {
    let first = args.first()?.as_str();
    if !matches!(first, "--render" | "--render-all" | "--bench" | "--selftest") {
        return None;
    }
    winrust_common::use_lang(args.iter().find_map(|a| a.strip_prefix("lang=")).map_or(winrust_common::Lang::En, winrust_common::Lang::parse));
    match (first, args.get(1).map(String::as_str)) {
        ("--bench", Some("ui")) => return winrust_ui::render::cli(&[vec!["--bench".to_string()], args[2..].to_vec()].concat(), demo, &STATES),
        ("--bench", _) => return Some(bench::run()),
        ("--selftest", Some("print")) => return Some(args.get(2).map_or(2, |pdf| print_test(pdf))),
        _ => {}
    }
    match prepare(args) {
        Ok(a) => winrust_ui::render::cli(&a, demo, &STATES),
        Err(why) => {
            eprintln!("rs-notepad: {why}");
            Some(2)
        }
    }
}

fn print_test(pdf: &str) -> i32 {
    let Some(p) = print::Printer::named(Some("Microsoft Print to PDF")) else { return 2 };
    let s: String = (1..=90).map(|i| format!("{i}\tA line of the page, with a tab and a word that goes on: {}\r\n", "слово ".repeat(i % 30))).collect();
    let text = buffer::Buffer::from_units(&s.encode_utf16().collect::<Vec<_>>());
    match print::print(&p, "print test.txt", &text, &store::Settings::default(), "Consolas", Some(pdf)) {
        Ok(n) => {
            println!("{n} pages");
            0
        }
        Err(e) => {
            println!("error {e}");
            1
        }
    }
}

/// `/P` and `/PT`: no window. The exit code.
fn print_only(s: &Start) -> u32 {
    let set = store::Settings::load(&local_file("rs-notepad.txt"));
    let Some(p) = print::Printer::named(s.print.as_ref().and_then(|p| p.as_deref())) else { return 1 };
    let ok = s.files.iter().all(|f| doc::Doc::open(1, f.as_ref(), s.force).is_ok_and(|d| print::print(&p, &d.name(), &d.buf, &set, &set.face(), None).is_ok()));
    u32::from(!ok)
}

/// Our window could not be made (no Direct2D device): Windows' own Notepad does the work, started past the redirect that led here. We live as
/// long as it does, for the program that may be waiting for us.
fn fall_back(tail: &str) -> u32 {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{INFINITE, WaitForSingleObject};
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let exe = format!(r"{root}\System32\notepad.exe");
    match winrust_common::ifeo::spawn_past(&exe, &format!("\"{exe}\" {tail}")) {
        Ok(h) => {
            // SAFETY: the process handle is ours, closed once.
            unsafe {
                WaitForSingleObject(h, INFINITE);
                CloseHandle(h);
            }
            0
        }
        Err(_) => 1,
    }
}

fn main() {
    winrust_common::crash::install("rs-notepad"); // a panic leaves its message in %LOCALAPPDATA%\WinRust\crash.log before the abort
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    if args.first().is_some_and(|a| a == "--version") {
        println!("rs-notepad {}", env!("CARGO_PKG_VERSION")); // the installer's smoke start: prints and ends, no window
        quit(0);
    }
    if let Some(code) = service(&args) {
        quit(code as u32);
    }
    // SAFETY: the process's own command line, NUL-terminated and never freed.
    let line = unsafe {
        let p = windows_sys::Win32::System::Environment::GetCommandLineW();
        let n = (0..).take_while(|&i| *p.add(i) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
    };
    let s = cmdline::parse(&line);
    if s.print.is_some() {
        quit(print_only(&s));
    }
    let files: Vec<PathBuf> = s.files.iter().map(|f| std::path::absolute(f).unwrap_or_else(|_| f.into())).collect();
    let shared = !s.alone && single::hold();
    if !shared && !s.alone && !files.is_empty() && single::hand_over(&files) {
        quit(0);
    }
    let env = view::Env {
        drafts: Some(Arc::new(Mutex::new(drafts::Drafts::new(local_file("notepad-drafts"))))),
        settings: Some(local_file("rs-notepad.txt")),
        clip: None,
        files,
        force: s.force,
        live: true,
    };
    let class = if shared { single::SHARED } else { single::OWN };
    let code = run(Box::new(view::View::new(env)), Options { class, size: (860.0, 600.0), icon: 1, place_file: place_path("rs-notepad") });
    // 1 is what `run` says when there is no window; a window that closed says 0
    quit(if code == 1 { fall_back(&s.tail) } else { code as u32 });
}
