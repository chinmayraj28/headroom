//! Where readings come from, and what can be done to a process.

use crate::model::Snapshot;
use std::path::Path;

#[cfg(target_os = "macos")]
pub mod macos;

pub mod demo;

/// How much work a reading should do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Detail {
    /// Memory only: enough for the menu bar while the window is closed.
    /// Everything else in the snapshot may be left at its default.
    Glance,
    /// Everything, including the process list.
    Full,
}

pub trait Source: Send {
    /// Take one reading. Rates are averaged since the previous call.
    /// Must never panic; anything unavailable is left at its default.
    fn sample(&mut self, detail: Detail) -> Snapshot;
}

/// Straight-alpha RGBA, `size * size * 4` bytes.
#[derive(Clone)]
pub struct Icon {
    pub size: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// Ask nicely; the app may still offer to save.
    Quit,
    /// End immediately, unsaved work is lost.
    Force,
}

/// The live source for this machine (demo data anywhere but macOS).
pub fn source() -> Box<dyn Source> {
    #[cfg(target_os = "macos")]
    return Box::new(macos::MacSource::new());
    #[cfg(not(target_os = "macos"))]
    return Box::new(demo::DemoSource::new());
}

/// Stop every listed process. Returns a short human-readable reason on failure.
/// Main thread only.
pub fn stop(pids: &[i32], how: Stop) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    return macos::stop(pids, how);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (pids, how);
        Ok(())
    }
}

/// The Finder icon for a bundle path, `size` pixels square. Main thread only.
pub fn icon(bundle: &str, size: u32) -> Option<Icon> {
    #[cfg(target_os = "macos")]
    return macos::icon(bundle, size);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (bundle, size);
        None
    }
}

/// Show a file or folder in Finder.
pub fn reveal(path: &Path) {
    #[cfg(target_os = "macos")]
    macos::reveal(path);
    #[cfg(not(target_os = "macos"))]
    let _ = path;
}

/// Put text on the clipboard.
pub fn copy(text: &str) {
    #[cfg(target_os = "macos")]
    macos::copy(text);
    #[cfg(not(target_os = "macos"))]
    let _ = text;
}
