//! Everything between the UI and the system: the event loop, the windows, the
//! item in the menu bar or tray, and carrying out what the UI asks for.
//!
//! Only the window needs real memory, so closing it drops the window and its
//! pixels and leaves the item running.
//!
//! What each system does its own way is in `os`, a module per system with the
//! same names in each: `Tray` for the item, `Anchor` for where the mini view hangs
//! from it, and a handful of functions. The rest is shared.

mod app;
mod gauge;
mod input;
mod pixels;
#[cfg(not(target_os = "macos"))]
mod placement;
mod sampler;
mod updates;
mod window;

#[cfg(target_os = "linux")]
#[path = "linux/mod.rs"]
mod os;
#[cfg(target_os = "macos")]
#[path = "mac/mod.rs"]
mod os;
#[cfg(windows)]
#[path = "windows/mod.rs"]
mod os;

pub use app::run;
pub use os::use_console;
