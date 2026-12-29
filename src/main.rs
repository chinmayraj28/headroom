//! The Headroom app: a small window, a menu bar item, and a sampler thread.

mod probe;
#[cfg(any(target_os = "macos", test))]
mod shell;

use headroom::settings::{Look, Settings};
use std::process::ExitCode;

const USAGE: &str = "\
Usage: headroom [options]

  --demo         Show made-up data; saved settings are left alone
    --look NAME  Open on this look: signal, dial or map
    --advanced   Open on the Advanced view
  --probe        Take one reading, print it, and exit
  --version      Print the version and exit
  --help         Print this and exit";

/// What the command line asks for.
#[derive(Debug, PartialEq)]
enum Task {
    /// Open the app, with made-up data and these settings if any are given.
    Run(Option<Settings>),
    Probe,
    Version,
    Help,
}

fn parse(args: impl IntoIterator<Item = String>) -> Result<Task, String> {
    let mut demo = false;
    let mut look = None;
    let mut advanced = false;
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
            "--probe" => return Ok(Task::Probe),
            "--version" | "-V" => return Ok(Task::Version),
            "--help" | "-h" => return Ok(Task::Help),
            other if other.starts_with("--") => return Err(format!("unknown option {other}")),
            // Launch Services and Xcode add arguments of their own ("-psn_…", "-NS…").
            _ => {}
        }
    }
    if !demo && (look.is_some() || advanced) {
        return Err("--look and --advanced only work with --demo".into());
    }
    Ok(Task::Run(demo.then(|| Settings { look: look.unwrap_or_default(), advanced, ..Settings::default() })))
}

fn main() -> ExitCode {
    match parse(std::env::args().skip(1)) {
        Ok(Task::Run(demo)) => return run(demo),
        Ok(Task::Probe) => print!("{}", probe::run()),
        Ok(Task::Version) => println!("headroom {}", env!("CARGO_PKG_VERSION")),
        Ok(Task::Help) => println!("{USAGE}"),
        Err(problem) => {
            eprintln!("headroom: {problem}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}

#[cfg(target_os = "macos")]
fn run(demo: Option<Settings>) -> ExitCode {
    match shell::run(demo) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("headroom: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn run(_demo: Option<Settings>) -> ExitCode {
    eprintln!("headroom: the window only runs on macOS; try --probe");
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(line: &str) -> Result<Task, String> {
        parse(line.split_whitespace().map(String::from))
    }

    #[test]
    fn command_line() {
        assert_eq!(parsed(""), Ok(Task::Run(None)));
        assert_eq!(parsed("-psn_0_12345"), Ok(Task::Run(None)));
        assert_eq!(parsed("--probe"), Ok(Task::Probe));
        assert_eq!(
            parsed("--demo --look map --advanced"),
            Ok(Task::Run(Some(Settings { look: Look::Map, advanced: true, ..Settings::default() })))
        );
        assert!(parsed("--look map").is_err());
        assert!(parsed("--demo --look neon").is_err());
        assert!(parsed("--nope").is_err());
    }
}
