//! What this system calls things, so the interface sounds at home on it.

/// "macOS", "Windows" or "Linux".
pub const SYSTEM: &str = if cfg!(target_os = "macos") {
    "macOS"
} else if cfg!(windows) {
    "Windows"
} else {
    "Linux"
};

/// The strip the icon lives in.
pub const TRAY: &str = if cfg!(target_os = "macos") { "menu bar" } else { "tray" };

/// Label for showing an app's file, where that is useful.
pub const REVEAL: Option<&str> = if cfg!(target_os = "macos") {
    Some("Show in Finder")
} else if cfg!(windows) {
    Some("Show in File Explorer")
} else {
    None
};

/// Points kept clear at the top left: macOS puts the window's buttons over the
/// picture, other systems have a title bar of their own.
pub const TITLE_INSET: f32 = if cfg!(target_os = "macos") { 82.0 } else { 16.0 };
