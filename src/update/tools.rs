//! Running other programs without fuss.

use std::ffi::OsStr;
use std::io::{ErrorKind, Read};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread::sleep;
use std::time::{Duration, Instant};

/// A command with nothing to read, whose complaints go nowhere, and that never
/// flashes a console window.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    command.stdin(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(target_os = "linux")]
    leave_app_image(&mut command);
    command
}

/// An AppImage describes itself, and sometimes its own libraries, to everything it
/// starts. That would mislead other programs, the next version included.
#[cfg(target_os = "linux")]
fn leave_app_image(command: &mut Command) {
    let Some(mount) = std::env::var_os("APPDIR").filter(|v| !v.is_empty()) else { return };
    for name in ["APPIMAGE", "APPDIR", "ARGV0", "OWD"] {
        command.env_remove(name);
    }
    let libraries = std::env::var_os("LD_LIBRARY_PATH").unwrap_or_default();
    if libraries.to_string_lossy().contains(&*mount.to_string_lossy()) {
        command.env_remove("LD_LIBRARY_PATH");
    }
}

/// Run to the end and return what was printed, or `None` if it can't be started,
/// fails, or takes longer than `limit`.
pub fn output(command: &mut Command, limit: Duration) -> Option<String> {
    let end = Instant::now() + limit;
    let mut child = loop {
        match command.stdout(Stdio::piped()).spawn() {
            Ok(child) => break child,
            // A program we have just written can be busy for a moment: another thread
            // starting something at that instant holds our file open until it is done.
            Err(e) if e.kind() == ErrorKind::ExecutableFileBusy && Instant::now() < end => {
                sleep(Duration::from_millis(20));
            }
            Err(_) => return None,
        }
    };

    // Read on the side: a silent program must not be able to hold us up.
    let (send, printed) = mpsc::channel();
    let stdout = child.stdout.take()?;
    std::thread::spawn(move || {
        let mut text = Vec::new();
        let _ = stdout.take(1 << 20).read_to_end(&mut text);
        let _ = send.send(text);
    });
    let printed = printed.recv_timeout(limit);

    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return printed.ok().filter(|_| status.success()).map(|t| String::from_utf8_lossy(&t).into_owned());
            }
            Ok(None) if Instant::now() < end => sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// Run to the end; did it succeed?
#[cfg(target_os = "macos")]
pub fn succeeds(command: &mut Command, limit: Duration) -> bool {
    output(command, limit).is_some()
}
