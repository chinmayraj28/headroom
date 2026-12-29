//! What the user has chosen, kept in one small text file.

use std::path::PathBuf;

/// The three faces of the app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Look {
    /// The window takes on the colour of its health.
    #[default]
    Signal,
    /// A big dial and a board of graphs.
    Dial,
    /// Every app is a tile as large as the memory it holds.
    Map,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub look: Look,
    pub mode: Mode,
    /// Time between readings.
    pub interval_ms: u32,
    /// Show "78%" beside the menu bar icon.
    pub menu_bar_percent: bool,
    /// Look for new versions once a day.
    pub check_updates: bool,
    /// Open on the Advanced view.
    pub advanced: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            look: Look::default(),
            mode: Mode::default(),
            interval_ms: 1000,
            menu_bar_percent: true,
            check_updates: true,
            advanced: false,
        }
    }
}

/// Where this system expects an app to keep its settings.
fn folder() -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(windows) {
        Some(var("APPDATA")?.join("Headroom"))
    } else if cfg!(target_os = "macos") {
        Some(var("HOME")?.join("Library/Application Support/Headroom"))
    } else {
        Some(var("XDG_CONFIG_HOME").or_else(|| Some(var("HOME")?.join(".config")))?.join("headroom"))
    }
}

pub const INTERVALS: [u32; 4] = [500, 1000, 2000, 5000];

impl Settings {
    fn file() -> Option<PathBuf> {
        Some(folder()?.join("settings.txt"))
    }

    /// Saved settings, or the defaults for anything missing or unreadable.
    pub fn load() -> Settings {
        let text = Self::file().and_then(|f| std::fs::read_to_string(f).ok());
        Self::parse(text.as_deref().unwrap_or(""))
    }

    pub fn save(&self) -> std::io::Result<()> {
        let Some(file) = Self::file() else { return Ok(()) };
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(file, self.to_text())
    }

    fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            match (key.trim(), value.trim()) {
                ("look", "signal") => s.look = Look::Signal,
                ("look", "dial") => s.look = Look::Dial,
                ("look", "map") => s.look = Look::Map,
                ("mode", "system") => s.mode = Mode::System,
                ("mode", "light") => s.mode = Mode::Light,
                ("mode", "dark") => s.mode = Mode::Dark,
                ("interval_ms", v) => {
                    if let Some(ms) = v.parse().ok().filter(|ms| INTERVALS.contains(ms)) {
                        s.interval_ms = ms;
                    }
                }
                ("menu_bar_percent", v) => s.menu_bar_percent = v != "false",
                ("check_updates", v) => s.check_updates = v != "false",
                ("advanced", v) => s.advanced = v == "true",
                _ => {}
            }
        }
        s
    }

    fn to_text(&self) -> String {
        let look = match self.look {
            Look::Signal => "signal",
            Look::Dial => "dial",
            Look::Map => "map",
        };
        let mode = match self.mode {
            Mode::System => "system",
            Mode::Light => "light",
            Mode::Dark => "dark",
        };
        format!(
            "look={look}\nmode={mode}\ninterval_ms={}\nmenu_bar_percent={}\ncheck_updates={}\nadvanced={}\n",
            self.interval_ms, self.menu_bar_percent, self.check_updates, self.advanced
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn survives_a_round_trip() {
        let s = Settings {
            look: Look::Map,
            mode: Mode::Light,
            interval_ms: 5000,
            menu_bar_percent: false,
            check_updates: false,
            advanced: true,
        };
        assert_eq!(Settings::parse(&s.to_text()), s);
    }

    #[test]
    fn nonsense_falls_back_to_defaults() {
        assert_eq!(Settings::parse("look=neon\ninterval_ms=7\n???\nmode"), Settings::default());
    }
}
