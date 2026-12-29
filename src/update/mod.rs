//! Finding, checking and installing new versions from GitHub releases.
//!
//! Everything here blocks, so call it from a thread of its own.
//!
//! # What an update is trusted on
//!
//! HTTPS to GitHub, and the SHA-256 that GitHub itself publishes for each download.
//! There is no signing key of our own: the macOS app is only ad-hoc signed, and the
//! other builds are not signed at all. So this protects against a damaged download and
//! against someone tampering with the connection, but not against someone who can
//! publish releases in the repository, or against GitHub itself.
//!
//! # How it goes
//!
//! * [`fetch`]    downloads with the system's own curl or wget, which keeps TLS out of the app
//! * [`release`]  reads GitHub's answer and picks a download, if it is newer
//! * [`files`]    private folders, and moving things into place
//! * [`program`]  is this a program for this computer, and does it start?
//! * `macos`, `windows`, `linux`: unpack, verify, replace, start again
//!
//! The new version is prepared under a temporary name beside the running one. Nothing
//! that is in use changes until the very last step, which only renames.

mod fetch;
mod files;
mod program;
mod release;
#[cfg(unix)]
mod restart;
#[cfg(test)]
mod tests;
mod tools;

#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod system;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod system;
#[cfg(windows)]
#[path = "windows.rs"]
mod system;

use fetch::Fetch;
use files::WorkDir;
use release::{Kind, Version};
use std::env::consts::ARCH;
use std::path::{Path, PathBuf};

/// A version newer than this one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    /// "0.3.0"
    pub version: String,
    /// The download that suits this machine and this kind of installation.
    pub url: String,
    /// Lowercase hex SHA-256 of the download, as published by GitHub.
    pub sha256: String,
}

/// Where a person can get the app by hand.
pub const PAGE: &str = "https://github.com/chinmayraj28/headroom/releases/latest";

const LATEST: &str = "https://api.github.com/repos/chinmayraj28/headroom/releases/latest";
const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// What to tell the UI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Checking,
    /// This is the latest version.
    Current,
    Available {
        version: String,
    },
    Installing,
    /// A short sentence for the person.
    Failed(String),
}

/// The copy of the app that is running.
struct Installed {
    /// The `.app` folder on macOS, otherwise the program itself.
    path: PathBuf,
    kind: Kind,
}

/// Ask GitHub for the latest release. `None` means this is it.
pub fn check() -> Result<Option<Release>, String> {
    check_with(&fetch::get, CURRENT, system::kind())
}

fn check_with(fetch: &Fetch, current: &str, kind: Kind) -> Result<Option<Release>, String> {
    let mut answer = Vec::new();
    fetch(LATEST, fetch::ANSWER, &mut answer)?;
    let current = Version::parse(current).ok_or("This copy of Headroom doesn't know its own version.")?;
    release::newer(&String::from_utf8_lossy(&answer), current, kind, ARCH)
}

/// Download `release`, verify it, put it in place of the running app, and arrange
/// for it to start with `args` as soon as this process exits. The caller must then quit.
/// On failure the running app is left exactly as it was.
pub fn install(release: &Release, args: &[&str]) -> Result<(), String> {
    let installed = system::find()?;
    system::ready(&installed)?;
    install_with(&fetch::get, CURRENT, &installed, &files::cache(), release, args)
}

fn install_with(
    fetch: &Fetch,
    current: &str,
    installed: &Installed,
    cache: &Path,
    release: &Release,
    args: &[&str],
) -> Result<(), String> {
    let name = release::file_name(release, current, installed.kind, ARCH)
        .ok_or("That update isn't meant for this copy of Headroom.")?;
    let work = WorkDir::new(cache)?;
    let download = work.path().join(name);
    fetch::download(fetch, &release.url, &release.sha256, &download)?;
    system::replace(installed, &download, work.path(), &release.version, args)
}

/// Remove what an earlier update left behind. Call it first thing at every start.
///
/// On Windows this also waits for the version that was just replaced to finish, so it
/// has to come before anything that minds a second copy running.
pub fn clean_up() {
    #[cfg(windows)]
    system::wait_for_old();
    if let Ok(installed) = system::find() {
        if !files::in_progress(&files::cache()) {
            files::remove(&files::beside(&installed.path, files::NEW));
        }
        files::remove(&files::beside(&installed.path, files::OLD));
    }
    files::remove_abandoned(&files::cache());
}
