//! Where readings come from, and what can be done to a process.
//!
//! Each system has a module with the same five things in it: a `NativeSource`,
//! and the functions `stop`, `icon`, `reveal` and `copy`, as described below.

use crate::model::Snapshot;
use std::path::Path;

pub mod demo;

#[cfg(target_os = "linux")]
#[path = "linux/mod.rs"]
mod native;
#[cfg(target_os = "macos")]
#[path = "macos/mod.rs"]
mod native;
#[cfg(windows)]
#[path = "windows/mod.rs"]
mod native;

/// How much work a reading should do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Detail {
    /// Memory only: enough for the menu bar or tray while the window is closed.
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

/// The live source for this machine.
pub fn source() -> Box<dyn Source> {
    Box::new(native::NativeSource::new())
}

/// Stop every listed process. Returns a short human-readable reason on failure.
/// Main thread only.
pub fn stop(pids: &[i32], how: Stop) -> Result<(), String> {
    native::stop(pids, how)
}

/// The app's icon, `size` pixels square, for a [`Process::bundle`](crate::model::Process::bundle).
/// Main thread only.
pub fn icon(bundle: &str, size: u32) -> Option<Icon> {
    native::icon(bundle, size)
}

/// Show a file or folder in the system's file manager.
pub fn reveal(path: &Path) {
    native::reveal(path);
}

/// Put text on the clipboard.
pub fn copy(text: &str) {
    native::copy(text);
}
