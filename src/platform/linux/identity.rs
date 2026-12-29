//! Who a process is: its name, its owner and the app it belongs to.

use super::desktop::{App, Apps, file_name, runs_others};
use super::reader::Reader;
use std::fs;
use std::sync::Arc;

/// Processes that take the session down, or come straight back, when stopped.
const ESSENTIAL: &[&str] = &[
    "(sd-pam)",
    "Hyprland",
    "X",
    "Xorg",
    "Xwayland",
    "at-spi-bus-launcher",
    "at-spi2-registryd",
    "awesome",
    "bspwm",
    "budgie-panel",
    "budgie-wm",
    "cinnamon",
    "dbus-broker",
    "dbus-broker-launch",
    "dbus-daemon",
    "dconf-service",
    "dwm",
    "fcitx5",
    "fluxbox",
    "gala",
    "gnome-keyring-daemon",
    "gnome-shell",
    "gvfsd",
    "hyprland",
    "i3",
    "ibus-daemon",
    "icewm",
    "init",
    "kded5",
    "kded6",
    "ksmserver",
    "labwc",
    "login",
    "lxsession",
    "marco",
    "metacity",
    "muffin",
    "mutter",
    "niri",
    "openbox",
    "pipewire",
    "pipewire-pulse",
    "plasma_session",
    "plasmashell",
    "polkitd",
    "pulseaudio",
    "qtile",
    "river",
    "sshd",
    "sshd-session",
    "sway",
    "systemd",
    "wayfire",
    "weston",
    "wireplumber",
    "xdg-document-portal",
    "xdg-permission-store",
    "xfce4-panel",
    "xfce4-session",
    "xfdesktop",
    "xfsettingsd",
    "xfwm4",
    "xmonad",
];

/// The same, for whole families of them.
const ESSENTIAL_PREFIXES: &[&str] = &[
    "cinnamon-session",
    "cosmic-comp",
    "cosmic-session",
    "gdm",
    "gnome-session",
    "gsd-",
    "kwin_",
    "lightdm",
    "lxqt-session",
    "mate-session",
    "mutter-",
    "polkit-",
    "sddm",
    "startplasma-",
    "systemd-",
    "xdg-desktop-portal",
];

/// Programs that set the stage for an app and then wait for it to finish.
const WRAPPERS: &[&str] = &[
    "bash",
    "bwrap",
    "dash",
    "env",
    "firejail",
    "fish",
    "flatpak",
    "gamemoderun",
    "oosplash",
    "p11-kit",
    "p11-kit-server",
    "sh",
    "snap-confine",
    "systemd-run",
    "xdg-dbus-proxy",
    "zsh",
];

/// What part a process plays in its app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Program,
    Wrapper,
    Helper,
}

/// Facts that hold for as long as a process runs the same program.
pub struct Identity {
    pub name: Arc<str>,
    pub app: Option<Arc<App>>,
    pub role: Role,
    pub uid: libc::uid_t,
    pub essential: bool,
    /// Whether it was started from a terminal, and is still attached to it.
    pub in_terminal: bool,
}

/// What there is to go by.
#[derive(Clone, Copy, Default)]
pub struct Facts<'a> {
    /// The kernel's own name for a process, at most 15 bytes.
    pub comm: &'a [u8],
    /// Path of the program. Only our own user's can be read.
    pub exe: Option<&'a str>,
    /// The command line, with a zero after each argument.
    pub args: &'a [u8],
    pub cgroup: &'a str,
    pub in_terminal: bool,
}

/// Get to know a process. `None` if it has exited.
pub fn identify(reader: &mut Reader, apps: &mut Apps, pid: i32, comm: &[u8], in_terminal: bool) -> Option<Identity> {
    let status = reader.bytes(format_args!("/proc/{pid}/status"))?;
    let uid = status.split(|&b| b == b'\n').find_map(|line| line.strip_prefix(b"Uid:"))?;
    let uid = str::from_utf8(uid).ok()?.split_ascii_whitespace().next()?.parse().ok()?;
    let args = reader.bytes(format_args!("/proc/{pid}/cmdline")).unwrap_or_default().to_vec();
    let exe = fs::read_link(format!("/proc/{pid}/exe")).ok().and_then(|path| path.into_os_string().into_string().ok());
    let cgroup = reader.text(format_args!("/proc/{pid}/cgroup")).unwrap_or_default();
    let facts = Facts { comm, exe: exe.as_deref(), args: &args, cgroup, in_terminal };
    Some(facts.identify(apps, uid))
}

impl Facts<'_> {
    pub fn identify(&self, apps: &mut Apps, uid: libc::uid_t) -> Identity {
        let name = self.name();
        let essential = is_essential(&name);
        let app = if essential { None } else { self.app(apps, &name) };
        let helper = self.helper_kind();
        let role = match helper {
            Some(_) => Role::Helper,
            None if WRAPPERS.contains(&&*name) => Role::Wrapper,
            None => Role::Program,
        };
        let name = match helper {
            // The same names that these have on a Mac.
            Some(kind) => {
                let owner = app.as_ref().map_or(&*name, |app| &app.name);
                match kind {
                    "renderer" => format!("{owner} Helper (Renderer)"),
                    "gpu-process" => format!("{owner} Helper (GPU)"),
                    _ => format!("{owner} Helper"),
                }
                .into()
            }
            None => name.into(),
        };
        Identity { name, app, role, uid, essential, in_terminal: self.in_terminal }
    }

    fn args(&self) -> impl Iterator<Item = &str> {
        self.args.split(|&b| b == 0).map_while(|arg| str::from_utf8(arg).ok())
    }

    /// Path of the program, or failing that, what it was called with.
    fn program(&self) -> Option<&str> {
        let exe = self.exe.map(|exe| exe.strip_suffix(" (deleted)").unwrap_or(exe));
        // Chromium's helpers overwrite their arguments with a single long one.
        exe.or_else(|| self.args().next().map(|arg| arg.split(" -").next().unwrap_or(arg))).filter(|p| !p.is_empty())
    }

    fn name(&self) -> String {
        /// The kernel cuts off anything longer.
        const KEPT: usize = 15;
        let program = self.program();
        let mut name = String::from_utf8_lossy(self.comm).into_owned();
        if name == "MainThread" || name.is_empty() {
            // Threads can have names of their own, and some runtimes give the first one this.
            name = program.map_or(name, |program| file_name(program).to_owned());
        } else if self.comm.len() == KEPT {
            // A script goes by its own name, but is an argument to its interpreter.
            let arguments = self.args().take(2).map(|arg| arg.split(" -").next().unwrap_or(arg));
            let full = program.into_iter().chain(arguments).map(file_name);
            let known = ["Isolated Web Content", "Privileged Content"];
            if let Some(full) = full.chain(known).find(|full| full.as_bytes().starts_with(self.comm)) {
                name = full.to_owned();
            }
        }
        // NixOS keeps the real program next to a script that prepares things for it.
        if let Some(inner) = name.strip_prefix('.').and_then(|name| name.strip_suffix("-wrapped")) {
            return inner.to_owned();
        }
        // Tools that update themselves like to install as `tool/versions/1.2.3`.
        if !name.contains(char::is_alphabetic) {
            let mut folders = program.unwrap_or_default().rsplit('/').skip(1);
            let is_name = |part: &&str| part.contains(char::is_alphabetic) && *part != "versions" && *part != "bin";
            return folders.find(is_name).map_or(name, str::to_owned);
        }
        name
    }

    /// The app that this process is part of, on the evidence of the process alone.
    fn app(&self, apps: &mut Apps, name: &str) -> Option<Arc<App>> {
        let mut units = units(self.cgroup);
        // The path of a program in a sandbox means nothing on the outside.
        if let Some(id) = units.clone().find_map(sandbox_id) {
            return apps.by_id(&id).cloned();
        }
        // Next comes the program. An app that was opened from another one, by
        // following a link for instance, often stays in the unit of the latter.
        let program = self.program();
        if let Some(app) = program.filter(|path| path.starts_with('/')).and_then(|path| apps.by_path(path)) {
            return Some(app);
        }
        if program.is_none_or(|program| runs_others(file_name(program))) {
            let script = self.args().nth(1).filter(|arg| arg.starts_with('/'));
            if let Some(app) = script.and_then(|path| apps.by_path(path)) {
                return Some(app);
            }
        }
        if let Some(app) = apps.by_program(name) {
            return Some(app.clone());
        }
        // Commands typed in a terminal are not part of it, nor is the shell. The
        // same goes for the terminals that are built into editors.
        if self.in_terminal {
            return None;
        }
        let app = units.find_map(|unit| app_ids(unit).find_map(|id| apps.by_id(&id)))?;
        app.opens_others.as_ref().is_none_or(|program| name.starts_with(&**program)).then(|| app.clone())
    }

    /// What a Chromium process that isn't the main one is for.
    fn helper_kind(&self) -> Option<&str> {
        const FLAG: &[u8] = b"--type=";
        const KINDS: &[&str] = &["broker", "gpu-process", "ppapi", "renderer", "utility", "zygote"];
        let at = self.args.windows(FLAG.len()).position(|window| window == FLAG)?;
        let kind = self.args[at + FLAG.len()..].split(|&b| b == 0 || b == b' ').next()?;
        str::from_utf8(kind).ok().filter(|kind| KINDS.contains(kind))
    }
}

impl Identity {
    /// Whether a process that `self` started, and that has no app of its own,
    /// can be counted as part of the same app.
    pub fn adopts(&self, child: &Identity) -> bool {
        let is_app = self.app.as_ref().is_some_and(|app| app.opens_others.is_none());
        is_app && child.app.is_none() && !child.essential && !child.in_terminal && child.uid == self.uid
    }
}

fn is_essential(name: &str) -> bool {
    ESSENTIAL.contains(&name) || ESSENTIAL_PREFIXES.iter().any(|prefix| name.starts_with(prefix))
}

/// The systemd units a process is in, innermost first.
fn units(cgroup: &str) -> impl Iterator<Item = &str> + Clone {
    // `0::/path` is the unified hierarchy. Older systems have systemd's own.
    let path = |start: &str| cgroup.lines().find_map(|line| line.split_once(start)).map_or("", |(_, path)| path);
    let unified = path("0::/");
    let path = if unified.is_empty() { path(":name=systemd:/") } else { unified };
    path.rsplit('/')
}

/// The desktop id of a sandboxed app: `app-flatpak-org.gimp.GIMP-4711.scope` or
/// `snap.firefox.firefox-0a1b….scope`.
fn sandbox_id(unit: &str) -> Option<String> {
    let unit = unit.strip_suffix(".scope")?;
    if let Some(unit) = unit.strip_prefix("app-flatpak-") {
        return Some(unescape(unit.rsplit_once('-')?.0));
    }
    let (snap, rest) = unit.strip_prefix("snap.")?.split_once('.')?;
    // The rest is the name of the app, a dash or a dot, and a UUID.
    let app = rest.len().checked_sub(37).and_then(|end| rest.get(..end)).unwrap_or(rest);
    Some(format!("{snap}_{app}"))
}

/// The desktop ids that the name of a unit could contain. Desktops name them
/// `app[-<launcher>]-<id>-<random>.scope`, `app[-<launcher>]-<id>@<random>.service`
/// or `app-<id>.slice`. Services started over D-Bus are `dbus-:1.2-<id>@0.service`.
fn app_ids(unit: &str) -> impl Iterator<Item = String> {
    let id = if let Some(unit) = unit.strip_suffix(".scope") {
        unit.strip_prefix("app-").and_then(|unit| unit.rsplit_once('-')).map(|(id, _)| id)
    } else if let Some(unit) = unit.strip_suffix(".service") {
        let unit = unit.split('@').next().unwrap_or(unit);
        unit.strip_prefix("app-").or_else(|| Some(unit.strip_prefix("dbus-:")?.split_once('-')?.1))
    } else {
        unit.strip_suffix(".slice").and_then(|unit| unit.strip_prefix("app-"))
    };
    // Dashes in the id itself should be escaped, but not every launcher does.
    let mut rest = id;
    std::iter::from_fn(move || {
        let id = rest?;
        rest = id.split_once('-').map(|(_, rest)| rest);
        Some(unescape(id))
    })
}

/// Undo systemd's escaping, which turns `-` into `\x2d`.
fn unescape(text: &str) -> String {
    let mut parts = text.split("\\x");
    let mut bytes = parts.next().unwrap_or_default().as_bytes().to_vec();
    for part in parts {
        match part.get(..2).and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
            Some(byte) => {
                bytes.push(byte);
                bytes.extend_from_slice(&part.as_bytes()[2..]);
            }
            None => {
                bytes.extend_from_slice(b"\\x");
                bytes.extend_from_slice(part.as_bytes());
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const USER: &str = "0::/user.slice/user-1000.slice/user@1000.service/app.slice/";

    fn apps() -> Apps {
        Apps::from_entries(
            &[
                (
                    "/a/google-chrome.desktop",
                    "[Desktop Entry]\nName=Google Chrome\nExec=/usr/bin/google-chrome-stable %U\n",
                ),
                (
                    "/a/chrome-abc-Default.desktop",
                    "[Desktop Entry]\nName=Web App\nExec=/opt/google/chrome/google-chrome --app-id=abc\n",
                ),
                ("/a/firefox.desktop", "[Desktop Entry]\nName=Firefox\nExec=firefox %u\n"),
                ("/a/firefox_firefox.desktop", "[Desktop Entry]\nName=Firefox Snap\nExec=/snap/bin/firefox %u\n"),
                (
                    "/a/com.spotify.Client.desktop",
                    "[Desktop Entry]\nName=Spotify\nExec=/usr/bin/flatpak run com.spotify.Client\n",
                ),
                ("/a/code.desktop", "[Desktop Entry]\nName=Visual Studio Code\nExec=/usr/share/code/code %F\n"),
                (
                    "/a/org.gnome.Terminal.desktop",
                    "[Desktop Entry]\nName=Terminal\nExec=gnome-terminal\nCategories=System;TerminalEmulator;\n",
                ),
                ("/a/org.gnome.Calendar.desktop", "[Desktop Entry]\nName=Calendar\nExec=gnome-calendar %U\n"),
                ("/a/org.gnome.tweaks.desktop", "[Desktop Entry]\nName=Tweaks\nExec=gnome-tweaks\n"),
            ],
            |program| match program {
                "/usr/bin/google-chrome-stable" => Some("/opt/google/chrome/google-chrome".into()),
                "/snap/bin/firefox" => Some("/usr/bin/snap".into()),
                _ if program.starts_with('/') => Some(program.into()),
                _ => Some(format!("/usr/bin/{program}").into()),
            },
        )
    }

    fn identify(comm: &str, exe: &str, args: &str, cgroup: &str) -> (String, Option<String>) {
        let cgroup = format!("{USER}{cgroup}\n");
        let exe = (!exe.is_empty()).then_some(exe);
        let facts = Facts { comm: comm.as_bytes(), exe, args: args.as_bytes(), cgroup: &cgroup, in_terminal: false };
        let identity = facts.identify(&mut apps(), 1000);
        (identity.name.to_string(), identity.app.map(|app| app.name.to_string()))
    }

    fn found(name: &str, app: &str) -> (String, Option<String>) {
        (name.into(), (!app.is_empty()).then(|| app.into()))
    }

    #[test]
    fn a_gnome_session() {
        let chrome = "/opt/google/chrome/chrome";
        let scope = "app-gnome-google\\x2dchrome-4242.scope";
        assert_eq!(identify("chrome", chrome, chrome, scope), found("chrome", "Google Chrome"));
        // Sandboxed: the path can't be read, and the arguments are run together.
        let renderer = "/opt/google/chrome/chrome --type=renderer --crashpad-handler-pid=4250 --lang=en-US";
        assert_eq!(identify("chrome", "", renderer, scope), found("Google Chrome Helper (Renderer)", "Google Chrome"));
        assert_eq!(
            identify("chrome_crashpad", "/opt/google/chrome/chrome_crashpad_handler", "", "session-2.scope"),
            found("chrome_crashpad_handler", "Google Chrome")
        );
        // A link opened from another app.
        let ff = "/usr/lib/firefox/firefox";
        assert_eq!(identify("firefox", ff, ff, scope), found("firefox", "Firefox"));
        assert_eq!(identify("Isolated Web Co", ff, ff, "x.scope"), found("Isolated Web Content", "Firefox"));
        assert_eq!(
            identify("rust-analyzer", "/home/me/.cargo/bin/rust-analyzer", "", "app-gnome-code-77.scope"),
            found("rust-analyzer", "Visual Studio Code")
        );
        assert_eq!(
            identify(
                "gnome-calendar-",
                "/usr/libexec/gnome-calendar-server",
                "",
                "dbus-:1.2-org.gnome.Calendar@0.service"
            ),
            found("gnome-calendar-server", "Calendar")
        );
        assert_eq!(
            identify("gnome-tweaks", "/usr/bin/python3.12", "/usr/bin/python3\0/usr/bin/gnome-tweaks\0", "x.scope"),
            found("gnome-tweaks", "Tweaks")
        );
        assert_eq!(identify("gnome-shell", "/usr/bin/gnome-shell", "", "org.gnome.Shell@wayland.service").1, None);
    }

    #[test]
    fn sandboxes() {
        assert_eq!(
            identify("spotify", "/app/extra/share/spotify/spotify", "", "app-flatpak-com.spotify.Client-991.scope"),
            found("spotify", "Spotify")
        );
        assert_eq!(
            identify(
                "firefox",
                "/snap/firefox/4173/usr/lib/firefox/firefox",
                "",
                "snap.firefox.firefox-3e8b7f0c-52a1-4b7e-9d3c-0f2a6c1d8e90.scope"
            ),
            found("firefox", "Firefox Snap")
        );
    }

    #[test]
    fn terminals_keep_to_themselves() {
        let slice = "app-org.gnome.Terminal.slice";
        assert_eq!(
            identify(
                "gnome-terminal-",
                "/usr/libexec/gnome-terminal-server",
                "",
                &format!("{slice}/gnome-terminal-server.service")
            ),
            found("gnome-terminal-server", "Terminal")
        );
        let tab = format!("{slice}/vte-spawn-3e8b7f0c-52a1-4b7e-9d3c-0f2a6c1d8e90.scope");
        assert_eq!(identify("node", "/usr/bin/node", "node\0server.js\0", &tab), found("node", ""));

        let cgroup = format!("{USER}app-gnome-code-77.scope\n");
        let shell = Facts { comm: b"bash", exe: Some("/usr/bin/bash"), cgroup: &cgroup, in_terminal: true, args: b"" };
        assert!(shell.identify(&mut apps(), 1000).app.is_none());
    }

    #[test]
    fn units_of_kde_and_older_systems() {
        assert_eq!(app_ids("app-org.kde.kate-0a1b2c.scope").last().as_deref(), Some("org.kde.kate"));
        assert_eq!(app_ids("app-firefox@0a1b2c.service").last().as_deref(), Some("firefox"));
        assert_eq!(app_ids("app-gnome-google-chrome-12.scope").nth(1).as_deref(), Some("google-chrome"));
        assert_eq!(app_ids("session-2.scope").next(), None);
        let v1 = "9:memory:/x\n1:name=systemd:/user.slice/session-2.scope\n0::/\n";
        assert_eq!(units(v1).next(), Some("session-2.scope"));
        assert_eq!(unescape("a\\x2db\\x"), "a-b\\x");
    }

    #[test]
    fn names() {
        let name = |comm: &str, exe: &str, args: &str| {
            Facts { comm: comm.as_bytes(), exe: Some(exe), args: args.as_bytes(), ..Facts::default() }.name()
        };
        assert_eq!(name("node", "/usr/bin/node", ""), "node");
        assert_eq!(name("MainThread", "/usr/bin/node", ""), "node");
        assert_eq!(
            name("gvfs-udisks2-vo", "/usr/libexec/gvfs-udisks2-volume-monitor", ""),
            "gvfs-udisks2-volume-monitor"
        );
        assert_eq!(
            name("unattended-upgr", "/usr/bin/python3.12", "python3\0/usr/bin/unattended-upgrade-shutdown\0"),
            "unattended-upgrade-shutdown"
        );
        assert_eq!(name("a-name-of-its-o", "/usr/bin/foo (deleted)", ""), "a-name-of-its-o");
        assert_eq!(name(".firefox-wrappe", "/nix/store/x-firefox/bin/.firefox-wrapped", ""), "firefox");
        assert_eq!(name("2.1.3", "/home/me/.local/share/tool/versions/2.1.3", ""), "tool");
        assert_eq!(name("7", "/7", ""), "7");
    }

    #[test]
    fn essentials() {
        for name in ["systemd", "gnome-shell", "kwin_wayland", "xdg-desktop-portal-gtk", "gsd-power", "Xwayland"] {
            assert!(is_essential(name), "{name}");
        }
        assert!(!is_essential("firefox") && !is_essential("gnome-text-editor"));
    }
}
