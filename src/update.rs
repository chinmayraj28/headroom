//! Finding, checking and installing new versions from GitHub releases.
//!
//! Everything here blocks, so call it from a thread of its own.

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

/// Ask GitHub for the latest release. `None` means this is it.
pub fn check() -> Result<Option<Release>, String> {
    Ok(None)
}

/// Download `release`, verify it, put it in place of the running app, and arrange
/// for it to start with `args` as soon as this process exits. The caller must then quit.
/// On failure the running app is left exactly as it was.
pub fn install(release: &Release, args: &[&str]) -> Result<(), String> {
    let _ = (release, args);
    Err("Not available yet.".into())
}
