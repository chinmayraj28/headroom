//! The Headroom app: a small window, a menu bar or tray item, and a sampler thread.

// Release builds on Windows should not open a console window.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod probe;
mod shell;

use headroom::settings::{Look, Settings};
use headroom::words;
use std::process::ExitCode;

const USAGE: &str = "\
Usage: headroom [options]

  --background   Start in the TRAY without opening the window
  --demo         Show made-up data; saved settings are left alone
    --look NAME  Open on this look: signal, dial or map
    --advanced   Open on the Advanced view
    --mini       Open the mini view instead of the window, and keep it open
  --probe        Take one reading, print it, and exit
  --version      Print the version and exit
  --help         Print this and exit";

/// What the app starts with.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Show {
    Window,
    Mini,
    /// Just the item in the menu bar or tray.
    Nothing,
}

/// What the command line asks for.
#[derive(Debug, PartialEq)]
enum Task {
    /// Open the app, with made-up data and the given settings if there are any.
    Run {
        demo: Option<Settings>,
        show: Show,
    },
    Probe,
    Version,
    Help,
}

fn parse(args: impl IntoIterator<Item = String>) -> Result<Task, String> {
    let mut demo = false;
    let mut look = None;
    let mut advanced = false;
    let mut mini = false;
    let mut background = false;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--demo" => demo = true,
            "--look" => {
                look = Some(match args.next().as_deref() {
                    Some("signal") => Look::Signal,
                    Some("dial") => Look::Dial,
                    Some("map") => Look::Map,
                    _ => return Err("--look needs one of signal, dial or map".into()),
                });
            }
            "--advanced" => advanced = true,
            "--mini" => mini = true,
            "--background" => background = true,
            "--probe" => return Ok(Task::Probe),
            "--version" | "-V" => return Ok(Task::Version),
            "--help" | "-h" => return Ok(Task::Help),
            other if other.starts_with("--") => return Err(format!("unknown option {other}")),
            // Launch Services and Xcode add arguments of their own ("-psn_…", "-NS…").
            _ => {}
        }
    }
    if !demo && (look.is_some() || advanced || mini) {
        return Err("--look, --advanced and --mini only work with --demo".into());
    }
    let show = match (mini, background) {
        (false, false) => Show::Window,
        (true, false) => Show::Mini,
        (false, true) => Show::Nothing,
        (true, true) => return Err("--mini and --background do not go together".into()),
    };
    let demo = demo.then(|| Settings { look: look.unwrap_or_default(), advanced, ..Settings::default() });
    Ok(Task::Run { demo, show })
}

fn usage() -> String {
    USAGE.replace("TRAY", words::TRAY)
}

fn main() -> ExitCode {
    let task = parse(std::env::args().skip(1));
    if let Ok(Task::Run { demo, show }) = task {
        return match shell::run(demo, show) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("headroom: {e}");
                ExitCode::FAILURE
            }
        };
    }
    shell::use_console();
    match task {
        Ok(Task::Probe) => print!("{}", probe::run()),
        Ok(Task::Version) => println!("headroom {}", env!("CARGO_PKG_VERSION")),
        Ok(_) => println!("{}", usage()),
        Err(problem) => {
            eprintln!("headroom: {problem}\n\n{}", usage());
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(line: &str) -> Result<Task, String> {
        parse(line.split_whitespace().map(String::from))
    }

    #[test]
    fn command_line() {
        let plain = Task::Run { demo: None, show: Show::Window };
        assert_eq!(parsed("").as_ref(), Ok(&plain));
        assert_eq!(parsed("-psn_0_12345").as_ref(), Ok(&plain));
        assert_eq!(parsed("--background"), Ok(Task::Run { demo: None, show: Show::Nothing }));
        assert_eq!(parsed("--probe"), Ok(Task::Probe));
        assert_eq!(
            parsed("--demo --look map --advanced"),
            Ok(Task::Run {
                demo: Some(Settings { look: Look::Map, advanced: true, ..Settings::default() }),
                show: Show::Window,
            })
        );
        assert_eq!(parsed("--demo --mini"), Ok(Task::Run { demo: Some(Settings::default()), show: Show::Mini }));
        assert!(parsed("--mini").is_err());
        assert!(parsed("--demo --mini --background").is_err());
        assert!(parsed("--look map").is_err());
        assert!(parsed("--demo --look neon").is_err());
        assert!(parsed("--nope").is_err());
    }
}
