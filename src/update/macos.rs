//! Replacing Headroom.app.

use super::files::{self, Staged};
use super::release::Kind;
use super::{Installed, program, restart, tools};
use std::ffi::OsStr;
use std::path::Path;
use std::time::Duration;

const APP: &str = "Headroom.app";
const ID: &str = "app.headroom.mac";
const TOOL_LIMIT: Duration = Duration::from_secs(120);

const DAMAGED: &str = "The download isn't what it should be, so it wasn't used.";
const FAILED: &str = "Couldn't replace this copy of Headroom, so nothing was changed.";
const MOVE_ME: &str = "Move Headroom to your Applications folder first, then open it and update.";

pub fn kind() -> Kind {
    Kind::MacApp
}

pub fn find() -> Result<Installed, String> {
    let program = std::env::current_exe().map_err(|_| "Couldn't find where Headroom is installed.")?;
    // Headroom.app/Contents/MacOS/Headroom
    let app = program.ancestors().nth(3).filter(|p| p.extension() == Some(OsStr::new("app")));
    let app = app.ok_or("This copy of Headroom can't update itself. Get the app from the releases page.")?;
    Ok(Installed { path: app.into(), kind: Kind::MacApp })
}

/// Is this ours to replace?
pub fn ready(installed: &Installed) -> Result<(), String> {
    // macOS runs an app that hasn't been moved since it was downloaded from a read-only
    // copy at a made-up place. A disk image can't be changed either.
    let made_up = installed.path.components().any(|c| c.as_os_str() == "AppTranslocation");
    if made_up || installed.path.starts_with("/Volumes") && !can_replace(&installed.path) {
        return Err(MOVE_ME.into());
    }
    if !can_replace(&installed.path) {
        return Err("Headroom can't change the folder it is in. Get the new version from the releases page.".into());
    }
    Ok(())
}

fn can_replace(app: &Path) -> bool {
    app.parent().is_some_and(files::can_write)
}

pub fn replace(
    installed: &Installed,
    download: &Path,
    work: &Path,
    version: &str,
    args: &[&str],
) -> Result<(), String> {
    let path = &installed.path;
    let staged = Staged::beside(path);
    prepare(download, work, staged.path(), version)?;

    let mut command = vec![OsStr::new("/usr/bin/open"), OsStr::new("-n"), path.as_os_str(), OsStr::new("--args")];
    command.extend(args.iter().map(OsStr::new));
    let shell = restart::after(std::process::id(), &command)?;
    // The next start removes the old one, which is still running for now.
    if files::swap(path, staged.path(), &files::beside(path, files::OLD)).is_err() {
        restart::cancel(shell);
        return Err(FAILED.into());
    }
    Ok(())
}

/// Unpack the download, copy the app in it to `to`, and make sure of it there.
fn prepare(download: &Path, work: &Path, to: &Path, version: &str) -> Result<(), String> {
    let list = tools::output(tools::command("/usr/bin/zipinfo").arg("-1").arg(download), TOOL_LIMIT);
    if !list.is_some_and(|l| only_the_app(&l)) {
        return Err(DAMAGED.into());
    }
    let unpacked = work.join("unpacked");
    let ditto = || tools::command("/usr/bin/ditto");
    if !tools::succeeds(ditto().args(["-x", "-k"]).arg(download).arg(&unpacked), TOOL_LIMIT) {
        return Err("Couldn't unpack the download. Check that there is enough free space.".into());
    }
    // The download may be on another disk, and only a rename within a folder is certain.
    if !tools::succeeds(ditto().arg(unpacked.join(APP)).arg(to), TOOL_LIMIT) {
        return Err(FAILED.into());
    }
    verify(to, version)
}

/// Everything in the zip has to be inside Headroom.app.
fn only_the_app(list: &str) -> bool {
    let inside = |name: &str| {
        let mut parts = name.split('/');
        // ditto keeps extended attributes in a folder of this name.
        let first = parts.next();
        let first = if first == Some("__MACOSX") { parts.next().map(|p| p.trim_start_matches("._")) } else { first };
        matches!(first, Some(APP | "")) && !name.starts_with('/') && !name.split('/').any(|p| p == "..")
    };
    !list.is_empty() && list.lines().all(inside)
}

fn verify(app: &Path, version: &str) -> Result<(), String> {
    let mut codesign = tools::command("/usr/bin/codesign");
    if !tools::succeeds(codesign.args(["--verify", "--strict", "--deep"]).arg(app), TOOL_LIMIT) {
        return Err(DAMAGED.into());
    }
    let plist = app.join("Contents/Info.plist");
    let says = |key: &str, value: &str| {
        let mut buddy = tools::command("/usr/libexec/PlistBuddy");
        buddy.arg("-c").arg(format!("Print :{key}")).arg(&plist);
        tools::output(&mut buddy, TOOL_LIMIT).is_some_and(|printed| printed.trim() == value)
    };
    if !says("CFBundleIdentifier", ID) || !says("CFBundleShortVersionString", version) {
        return Err(DAMAGED.into());
    }
    program::starts(&app.join("Contents/MacOS/Headroom"), version)
}

#[cfg(test)]
#[path = "macos_tests.rs"]
mod tests;
