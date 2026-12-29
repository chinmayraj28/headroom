//! Replacing Headroom.exe.

use super::files::{self, Staged};
use super::release::Kind;
use super::{Installed, fetch, program, tools};
use std::fs::File;
use std::io;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

const FAILED: &str = "Couldn't replace this copy of Headroom, so nothing was changed.";
const DAMAGED: &str = "The download isn't what it should be, so it wasn't used.";
/// Far more than the program needs, and little enough not to fill a disk.
const PROGRAM_LIMIT: u64 = 256 << 20;

/// Set for a version that was started by the one it replaced.
const RESTARTED: &str = "HEADROOM_RESTARTED";

pub fn kind() -> Kind {
    Kind::WindowsExe
}

pub fn find() -> Result<Installed, String> {
    let path = std::env::current_exe().map_err(|_| "Couldn't find where Headroom is installed.")?;
    Ok(Installed { path, kind: Kind::WindowsExe })
}

/// Is this ours to replace?
pub fn ready(installed: &Installed) -> Result<(), String> {
    if !installed.path.parent().is_some_and(files::can_write) {
        return Err("Headroom can't change the folder it is in. Get the new version from the releases page.".into());
    }
    Ok(())
}

pub fn replace(
    installed: &Installed,
    download: &Path,
    _work: &Path,
    version: &str,
    args: &[&str],
) -> Result<(), String> {
    let path = &installed.path;
    let staged = Staged::beside(path);
    unpack(download, staged.path())?;
    if !program::is_exe(&program::head(staged.path()), std::env::consts::ARCH) {
        return Err(DAMAGED.into());
    }
    program::starts(staged.path(), version)?;

    // A running program can't be overwritten or removed, but it can be renamed.
    // The next start removes it.
    let old = files::beside(path, files::OLD);
    files::swap(path, staged.path(), &old).map_err(|_| FAILED)?;
    start(path, args).map_err(|_| {
        let _ = files::rename(path, staged.path());
        let _ = files::rename(&old, path);
        FAILED.into()
    })
}

/// Take Headroom.exe out of the zip. tar only prints it, so whatever else the zip holds
/// never reaches the disk.
fn unpack(zip: &Path, to: &Path) -> Result<(), String> {
    let mut file = File::create_new(to).map_err(|_| FAILED)?;
    let mut tar = tools::command(fetch::system32("tar.exe"));
    tar.arg("-xOf").arg(zip).arg("Headroom.exe").stdout(Stdio::piped());
    let mut child = tar.spawn().map_err(|_| "Updating needs Windows 10 version 1803 or newer.")?;
    let copied = match child.stdout.as_mut() {
        Some(from) => fetch::copy(from, PROGRAM_LIMIT, &mut file),
        None => Err(FAILED.into()),
    };
    if copied.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|_| FAILED)?;
    copied?;
    file.sync_all().map_err(|_| FAILED)?;
    if status.success() { Ok(()) } else { Err(DAMAGED.into()) }
}

/// Start the new version now. It waits in [`wait_for_old`] until its input ends, and we
/// hold the other end of that for as long as we live. So there is no process number that
/// could come to mean another process, and no helper to go wrong.
fn start(program: &Path, args: &[&str]) -> io::Result<()> {
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    let mut command = Command::new(program);
    command.args(args).env(RESTARTED, "1");
    command.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
    command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    let mut child = command.spawn()?;
    std::mem::forget(child.stdin.take());
    Ok(())
}

/// Wait for the version that started us to end, for 30 seconds at most.
pub fn wait_for_old() {
    if std::env::var_os(RESTARTED).is_none() {
        return;
    }
    let (send, ended) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = io::copy(&mut io::stdin().lock(), &mut io::sink());
        let _ = send.send(());
    });
    let _ = ended.recv_timeout(Duration::from_secs(30));
    // Its file stays locked for a moment longer.
    if let Ok(installed) = find() {
        let old = files::beside(&installed.path, files::OLD);
        for _ in 0..20 {
            files::remove(&old);
            if !old.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

#[cfg(test)]
#[path = "windows_tests.rs"]
mod tests;
