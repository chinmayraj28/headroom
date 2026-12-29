//! Replacing an AppImage, or a program unpacked from the tarball.

use super::files::{self, Staged};
use super::release::Kind;
use super::{Installed, fetch, program, restart, tools};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

const FAILED: &str = "Couldn't replace this copy of Headroom, so nothing was changed.";
const DAMAGED: &str = "The download isn't what it should be, so it wasn't used.";
/// Far more than the program needs, and little enough not to fill a disk.
const PROGRAM_LIMIT: u64 = 256 << 20;

pub fn kind() -> Kind {
    if app_image().is_some() { Kind::AppImage } else { Kind::LinuxProgram }
}

pub fn find() -> Result<Installed, String> {
    let path = app_image().or_else(|| std::env::current_exe().ok());
    let path = path.and_then(|p| p.canonicalize().ok()).ok_or("Couldn't find where Headroom is installed.")?;
    Ok(Installed { path, kind: kind() })
}

/// The AppImage file, if that is what we are running from.
fn app_image() -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    own_app_image(var("APPIMAGE")?, &var("APPDIR")?, &std::env::current_exe().ok()?)
}

/// The variables may come from another AppImage that started us. Ours has us inside.
fn own_app_image(file: PathBuf, mount: &Path, program: &Path) -> Option<PathBuf> {
    let mount = mount.canonicalize().unwrap_or_else(|_| mount.into());
    program.starts_with(mount).then_some(file)
}

/// Is this ours to replace?
pub fn ready(installed: &Installed) -> Result<(), String> {
    const SYSTEM: [&str; 9] = ["/usr", "/opt", "/bin", "/sbin", "/lib", "/nix", "/gnu", "/snap", "/app"];
    if SYSTEM.iter().any(|dir| installed.path.starts_with(dir)) {
        return Err("Headroom was installed as a package. Get the new package from the releases page.".into());
    }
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
    replace_after(std::process::id(), installed, download, version, args)
}

fn replace_after(pid: u32, installed: &Installed, download: &Path, version: &str, args: &[&str]) -> Result<(), String> {
    let path = &installed.path;
    let staged = Staged::beside(path);
    {
        let mut file = File::create_new(staged.path()).map_err(|_| FAILED)?;
        match installed.kind {
            Kind::AppImage => {
                fetch::copy(&mut File::open(download).map_err(|_| FAILED)?, PROGRAM_LIMIT, &mut file)?;
            }
            _ => unpack(download, &mut file)?,
        }
        let mode = fs::metadata(path).map_err(|_| FAILED)?.permissions();
        file.set_permissions(mode).and_then(|()| file.sync_all()).map_err(|_| FAILED)?;
    }

    let head = program::head(staged.path());
    let right = match installed.kind {
        Kind::AppImage => program::is_app_image(&head, std::env::consts::ARCH),
        _ => program::is_elf(&head, std::env::consts::ARCH),
    };
    if !right {
        return Err(DAMAGED.into());
    }
    program::starts(staged.path(), version)?;

    let mut command = vec![path.as_os_str()];
    command.extend(args.iter().map(std::ffi::OsStr::new));
    let shell = restart::after(pid, &command)?;
    // Takes the place of the old one in a single step.
    if files::rename(staged.path(), path).is_err() {
        restart::cancel(shell);
        return Err(FAILED.into());
    }
    Ok(())
}

/// Write the program in a tarball to `to`. tar only prints it, so whatever else the
/// tarball holds never reaches the disk.
fn unpack(tarball: &Path, to: &mut dyn Write) -> Result<(), String> {
    let tar =
        ["/usr/bin/tar", "/bin/tar", "/run/current-system/sw/bin/tar"].into_iter().find(|p| Path::new(p).exists());
    let tar = tar.ok_or("Updating needs tar, which isn't installed on this computer.")?;
    let list = tools::output(tools::command(tar).arg("-tf").arg(tarball), Duration::from_secs(60)).ok_or(DAMAGED)?;
    let member = program_in(&list).ok_or(DAMAGED)?;

    let mut command = tools::command(tar);
    command.arg("-xOf").arg(tarball).arg(member).stdout(Stdio::piped());
    let mut child = command.spawn().map_err(|_| FAILED)?;
    let copied = match child.stdout.as_mut() {
        Some(from) => fetch::copy(from as &mut dyn Read, PROGRAM_LIMIT, to),
        None => Err(FAILED.into()),
    };
    if copied.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|_| FAILED)?;
    copied?;
    if status.success() { Ok(()) } else { Err(DAMAGED.into()) }
}

/// The entry called "headroom", at the top or inside a folder.
fn program_in(list: &str) -> Option<&str> {
    list.lines().find(|name| name.rsplit('/').next() == Some("headroom") && !name.starts_with('-'))
}

#[cfg(test)]
#[path = "linux_tests.rs"]
mod tests;
