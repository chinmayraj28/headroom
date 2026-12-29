//! Starting the new version once this one has gone.

use super::tools;
use std::ffi::OsStr;
use std::os::unix::process::CommandExt;
use std::process::{Child, Stdio};

/// Waits for process $1 to end, for 30 seconds at most, then becomes the rest.
const WAIT: &str = r#"
pid=$1
shift
tries=0
while kill -0 "$pid" 2>/dev/null && [ "$tries" -lt 150 ]; do
    sleep 0.2
    tries=$((tries + 1))
done
exec "$@"
"#;

/// Leave a small shell behind that runs `command` after `pid` has ended.
pub fn after(pid: u32, command: &[&OsStr]) -> Result<Child, String> {
    let mut shell = tools::command("/bin/sh");
    shell.args(["-c", WAIT, "headroom-restart", &pid.to_string()]).args(command);
    shell.current_dir("/").stdout(Stdio::null());
    // SAFETY: only makes calls that are allowed between fork and exec.
    unsafe {
        shell.pre_exec(|| {
            // Outlive the terminal we may have been started from.
            libc::setsid();
            // An AppImage stays mounted for as long as anyone holds the file it passes on.
            for file in 3..1024 {
                libc::fcntl(file, libc::F_SETFD, libc::FD_CLOEXEC);
            }
            Ok(())
        });
    }
    shell.spawn().map_err(|_| "Couldn't get ready to restart, so nothing was changed.".into())
}

/// Never mind.
pub fn cancel(mut shell: Child) {
    let _ = shell.kill();
    let _ = shell.wait();
}
