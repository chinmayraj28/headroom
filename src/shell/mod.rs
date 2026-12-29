//! Everything between the UI and macOS: the event loop, the window, the menu
//! bar item, and carrying out what the UI asks for.
//!
//! Only the window needs real memory, so closing it drops the window and its
//! pixels and leaves the menu bar item running.

// Elsewhere only the tests use these two, and not all of them.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

mod pixels;
mod sampler;

#[cfg(target_os = "macos")]
mod app;
#[cfg(target_os = "macos")]
mod appkit;
#[cfg(target_os = "macos")]
mod input;
#[cfg(target_os = "macos")]
mod menu;
#[cfg(target_os = "macos")]
mod window;

#[cfg(target_os = "macos")]
pub use app::run;
