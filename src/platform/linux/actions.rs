//! Things that change something: stopping processes, the file manager and the
//! clipboard.

use super::processes::ProcessMeter;
use super::reader::Reader;
use crate::model::Process;
use crate::platform::Stop;
use arboard::Clipboard;
use std::fmt::Write;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;

pub fn stop(pids: &[i32], how: Stop) -> Result<(), String> {
    if pids.contains(&(std::process::id() as i32)) {
        return Err("Headroom can't stop itself.".into());
    }
    if pids.iter().any(|&pid| pid <= 1) {
        return Err("Linux can't run without this process.".into());
    }
    match (how, pids) {
        (Stop::Quit, [_, _, ..]) => {
            let processes = ProcessMeter::new().sample(&mut Reader::new(), false);
            signal_all(&leaders(pids, &processes), libc::SIGTERM)
        }
        (Stop::Quit, _) => signal_all(pids, libc::SIGTERM),
        (Stop::Force, _) => {
            // An app usually has a lower pid than the helpers it started. Going
            // first keeps it from starting replacements.
            let mut pids = pids.to_vec();
            pids.sort_unstable();
            signal_all(&pids, libc::SIGKILL)
        }
    }
}

/// The processes to ask when all of `pids` should quit. Helpers are left alone
/// when their app is on the list: it brings them down itself, and pulling them
/// out from under it looks like a crash.
fn leaders(pids: &[i32], processes: &[Process]) -> Vec<i32> {
    let listed: Vec<&Process> = processes.iter().filter(|p| pids.contains(&p.pid)).collect();
    let is_app = |p: &Process| p.bundle.is_some() && p.name == p.app;
    let is_covered = |p: &Process| !is_app(p) && listed.iter().any(|app| is_app(app) && app.bundle == p.bundle);
    listed.iter().filter(|p| !is_covered(p)).map(|p| p.pid).collect()
}

/// Signals every process, even after a failure, and reports the first problem.
fn signal_all(pids: &[i32], signal: i32) -> Result<(), String> {
    let mut result = Ok(());
    for &pid in pids {
        // SAFETY: `stop` has ruled out the special meanings of zero and below.
        if unsafe { libc::kill(pid, signal) } == 0 {
            continue;
        }
        let error = io::Error::last_os_error();
        let problem = match error.raw_os_error() {
            Some(libc::ESRCH) => continue, // already gone
            Some(libc::EPERM) => {
                let name = Reader::new().text(format_args!("/proc/{pid}/comm")).map(|name| name.trim().to_owned());
                let name = name.unwrap_or_else(|| format!("Process {pid}"));
                format!("{name} belongs to the system or another user, so it can't be stopped here.")
            }
            _ => format!("Couldn't stop process {pid}: {error}"),
        };
        result = result.and(Err(problem));
    }
    result
}

/// Asks the file manager to select the file. Starting one can take a while, and
/// finished programs need to be waited for, so this happens on the side.
pub fn reveal(path: &Path) {
    let uri = file_uri(path);
    let folder = path.parent().unwrap_or(path).to_owned();
    // If there is no memory for a thread, there is none for a file manager.
    let _ = std::thread::Builder::new().stack_size(64 * 1024).spawn(move || {
        let _ = show_items(&uri) || run(Command::new("xdg-open").arg(&folder));
    });
}

/// Every major file manager answers to this name on the session bus.
fn show_items(uri: &str) -> bool {
    const NAME: &str = "org.freedesktop.FileManager1";
    const OBJECT: &str = "/org/freedesktop/FileManager1";
    const METHOD: &str = "org.freedesktop.FileManager1.ShowItems";
    let mut gdbus = Command::new("gdbus");
    gdbus.args(["call", "--session", "--timeout", "10", "--dest", NAME, "--object-path", OBJECT]);
    gdbus.args(["--method", METHOD, &format!("['{uri}']"), "''"]);
    let mut dbus_send = Command::new("dbus-send");
    dbus_send.args(["--session", "--print-reply", "--reply-timeout=10000", &format!("--dest={NAME}")]);
    dbus_send.args([OBJECT, METHOD, &format!("array:string:{uri}"), "string:"]);
    run(&mut gdbus) || run(&mut dbus_send)
}

fn run(command: &mut Command) -> bool {
    let command = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    command.status().is_ok_and(|status| status.success())
}

/// Everything out of the ordinary is escaped, quotes and commas included, so the
/// result can go into a command line without further ado.
fn file_uri(path: &Path) -> String {
    let mut uri = String::from("file://");
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) {
            uri.push(byte.into());
        } else {
            // Writing to a String cannot fail.
            let _ = write!(uri, "%{byte:02X}");
        }
    }
    uri
}

/// The clipboard only knows who has the text, and asks for it when it is pasted.
/// Keeping hold of this keeps the answers coming.
static CLIPBOARD: Mutex<Option<Clipboard>> = Mutex::new(None);

pub fn copy(text: &str) {
    let mut clipboard = CLIPBOARD.lock().unwrap_or_else(|broken| broken.into_inner());
    if clipboard.as_mut().is_some_and(|clipboard| clipboard.set_text(text).is_ok()) {
        return;
    }
    // The first time, or the connection was lost.
    *clipboard = Clipboard::new().ok();
    if let Some(clipboard) = &mut *clipboard {
        let _ = clipboard.set_text(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_app_itself_is_asked() {
        let process = |pid, name: &str, app: &str, bundle: Option<&str>| Process {
            pid,
            name: name.into(),
            app: app.into(),
            bundle: bundle.map(Into::into),
            cpu: 0.0,
            mem: 0,
            power_mw: None,
            can_quit: true,
        };
        let processes = [
            process(10, "Browser", "Browser", Some("/b.desktop")),
            process(11, "Browser Helper", "Browser", Some("/b.desktop")),
            process(12, "Editor Helper", "Editor", Some("/e.desktop")),
            process(13, "bash", "bash", None),
            process(14, "bash", "bash", None),
        ];
        assert_eq!(leaders(&[11, 10], &processes), [10]);
        assert_eq!(leaders(&[12, 11], &processes), [11, 12]);
        assert_eq!(leaders(&[13, 14, 99], &processes), [13, 14]);
    }

    #[test]
    fn uris() {
        assert_eq!(file_uri(Path::new("/home/me/It's 5,000.txt")), "file:///home/me/It%27s%205%2C000.txt");
        assert_eq!(file_uri(Path::new("/ü")), "file:///%C3%BC");
    }
}
