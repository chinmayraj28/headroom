//! The installed apps, going by their `.desktop` files.

use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

/// An app that is shown in the menu.
#[derive(Debug, PartialEq, Eq)]
pub struct App {
    pub name: Arc<str>,
    /// Path of its `.desktop` file.
    pub bundle: Arc<str>,
    /// For terminals and file managers, the name of their program. What they
    /// start stands on its own.
    pub opens_others: Option<Box<str>>,
}

/// The parts of a `.desktop` file that matter here.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Entry<'a> {
    pub name: &'a str,
    pub exec: &'a str,
    pub icon: &'a str,
    categories: &'a str,
    /// Not in the menu, or runs in a terminal.
    hidden: bool,
}

impl<'a> Entry<'a> {
    pub fn parse(text: &'a str) -> Entry<'a> {
        let mut entry = Entry::default();
        let lines = text.lines().map(str::trim).skip_while(|&line| line != "[Desktop Entry]").skip(1);
        for (key, value) in lines.take_while(|line| !line.starts_with('[')).filter_map(|line| line.split_once('=')) {
            let value = value.trim_start();
            match key.trim_end() {
                "Name" => entry.name = value,
                "Exec" => entry.exec = value,
                "Icon" => entry.icon = value,
                "Categories" => entry.categories = value,
                "Hidden" | "NoDisplay" | "Terminal" => entry.hidden |= value == "true",
                "Type" => entry.hidden |= value != "Application",
                _ => {}
            }
        }
        entry
    }

    fn opens_others(&self) -> bool {
        self.categories.split(';').any(|category| category == "TerminalEmulator" || category == "FileManager")
    }
}

/// The program that an `Exec` line starts, and how many arguments it is given.
/// `None` if that program could go on to run just about anything.
fn parse_exec(exec: &str) -> Option<(String, usize)> {
    let mut words = split_words(exec).into_iter();
    let program = words.find(|word| file_name(word) != "env" && !word.contains('='))?;
    if runs_others(file_name(&program)) {
        return None;
    }
    // Those with a percent sign stand for the files to open.
    Some((program, words.filter(|word| !word.starts_with('%')).count()))
}

fn split_words(line: &str) -> Vec<String> {
    let (mut words, mut word, mut quoted) = (Vec::new(), None::<String>, false);
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                word.get_or_insert_default();
            }
            ' ' | '\t' if !quoted => words.extend(word.take()),
            '\\' => word.get_or_insert_default().extend(chars.next()),
            _ => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    words
}

/// Whether knowing that this program runs says nothing about which app it is.
pub fn runs_others(program: &str) -> bool {
    const PROGRAMS: &[&str] = &[
        "bash",
        "bwrap",
        "cautious-launcher",
        "dash",
        "dbus-launch",
        "dbus-send",
        "electron",
        "flatpak",
        "gapplication",
        "gjs",
        "gjs-console",
        "gtk-launch",
        "java",
        "kcmshell",
        "mono",
        "node",
        "perl",
        "pkexec",
        "python",
        "ruby",
        "sh",
        "snap",
        "systemd-run",
        "wine",
        "wine-preloader",
        "wine64-preloader",
        "xdg-open",
    ];
    // As in "python3.12".
    let program = program.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    PROGRAMS.contains(&program)
}

pub fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The folder that holds a program and everything that comes with it, if it has
/// one to itself: `/opt/idea` for `/opt/idea/bin/idea`, but nothing for
/// `/usr/bin/vlc`.
fn own_folder(program: &Path) -> Option<&Path> {
    const SHARED: &[&str] =
        &["", "bin", "games", "home", "lib", "lib64", "libexec", "local", "opt", "root", "sbin", "usr"];
    let mut folder = program.parent()?;
    if folder.file_name()? == "bin" {
        folder = folder.parent()?;
    }
    let name = folder.file_name()?.to_str()?;
    // Home folders, and hidden ones such as `~/.local` and `~/.cargo`.
    let is_shared = SHARED.contains(&name) || name.starts_with('.') || folder.parent()? == Path::new("/home");
    // Libraries for several architectures are in folders like `x86_64-linux-gnu`.
    (!is_shared && !name.ends_with("-linux-gnu")).then_some(folder)
}

/// Finds the app that a program or a systemd unit belongs to.
#[derive(Default)]
pub struct Apps {
    by_id: HashMap<Box<str>, Arc<App>>,
    by_program: HashMap<Box<str>, Arc<App>>,
    /// Folders that turn out to be shared by different programs have no app.
    by_folder: HashMap<Box<str>, Option<Arc<App>>>,
    /// When each folder that was searched last changed.
    stamps: Vec<Option<SystemTime>>,
    checked_at: Option<Instant>,
}

/// An app on its way into the index.
struct Found {
    id: String,
    app: Arc<App>,
    program: Option<(String, usize)>,
}

impl Apps {
    const INTERVAL: Duration = Duration::from_secs(60);

    /// Look for apps the first time, and again when some were added or removed.
    pub fn refresh(&mut self) {
        if self.checked_at.is_some_and(|at| at.elapsed() < Self::INTERVAL) {
            return;
        }
        self.checked_at = Some(Instant::now());
        let folders: Vec<PathBuf> = data_folders().into_iter().map(|folder| folder.join("applications")).collect();
        let modified = |folder: &PathBuf| fs::metadata(folder).ok()?.modified().ok();
        let stamps: Vec<_> = folders.iter().map(modified).collect();
        if stamps == self.stamps {
            return;
        }
        let mut search = Search::default();
        for folder in &folders {
            search.folder(folder, "", 0);
        }
        *self = Apps { stamps, checked_at: self.checked_at, ..Apps::index(search.found, find_program) };
    }

    /// `locate` turns the name or path of a program into that of the file which
    /// is run in the end.
    fn index(mut found: Vec<Found>, locate: impl Fn(&str) -> Option<PathBuf>) -> Apps {
        // Several entries can start the same program: a web app made with a
        // browser, say. The one that needs the fewest arguments is the program
        // itself, and goes first.
        found.sort_by(|a, b| {
            let rank = |f: &Found| (f.program.as_ref().map_or(0, |(_, arguments)| *arguments), f.id.len());
            rank(a).cmp(&rank(b)).then_with(|| a.id.cmp(&b.id))
        });
        let mut apps = Apps::default();
        for Found { id, app, program } in found {
            if let Some((program, _)) = program {
                apps.by_program.entry(file_name(&program).into()).or_insert_with(|| app.clone());
                if let Some(path) = locate(&program) {
                    apps.add_path(&path, &app);
                }
            }
            apps.by_id.insert(id.into(), app);
        }
        apps
    }

    fn add_path(&mut self, path: &Path, app: &Arc<App>) {
        let Some(file) = path.file_name().and_then(|name| name.to_str()).filter(|name| !runs_others(name)) else {
            return;
        };
        let owner = self.by_program.entry(file.into()).or_insert_with(|| app.clone()).clone();
        if let Some(folder) = own_folder(path).and_then(Path::to_str) {
            let entry = self.by_folder.entry(folder.into()).or_insert_with(|| Some(owner.clone()));
            if entry.as_ref().is_some_and(|other| other.bundle != owner.bundle) {
                *entry = None;
            }
        }
    }

    pub fn by_id(&self, id: &str) -> Option<&Arc<App>> {
        self.by_id.get(id)
    }

    /// The app that comes with the program at `path`.
    pub fn by_path(&mut self, path: &str) -> Option<Arc<App>> {
        // `/proc` has the path without any links in it, as do we.
        let mut folders = path.rmatch_indices('/').map(|(end, _)| &path[..end]);
        if let Some(known) = folders.find_map(|folder| self.by_folder.get(folder)) {
            return known.as_ref().or_else(|| self.by_program(file_name(path))).cloned();
        }
        // The command is often a script that starts a program of the same name
        // from a folder that we could not know about until now.
        let app = self.by_program(file_name(path))?.clone();
        if let Some(folder) = own_folder(Path::new(path)).and_then(Path::to_str) {
            self.by_folder.insert(folder.into(), Some(app.clone()));
        }
        Some(app)
    }

    pub fn by_program(&self, name: &str) -> Option<&Arc<App>> {
        if runs_others(name) { None } else { self.by_program.get(name) }
    }

    #[cfg(test)]
    pub fn from_entries(entries: &[(&str, &str)], locate: impl Fn(&str) -> Option<PathBuf>) -> Apps {
        let mut search = Search::default();
        for (path, text) in entries {
            search.entry(Path::new(path), file_name(path).strip_suffix(".desktop").unwrap(), text);
        }
        Apps::index(search.found, locate)
    }
}

#[derive(Default)]
struct Search {
    /// Earlier folders take precedence, even if all they do is hide an app.
    ids: HashSet<String>,
    found: Vec<Found>,
}

impl Search {
    fn folder(&mut self, folder: &Path, prefix: &str, depth: u32) {
        for file in fs::read_dir(folder).into_iter().flatten().flatten() {
            let (name, path) = (file.file_name(), file.path());
            let Some(name) = name.to_str() else {
                continue;
            };
            if let Some(name) = name.strip_suffix(".desktop") {
                if let Ok(text) = fs::read(&path) {
                    self.entry(&path, &format!("{prefix}{name}"), &String::from_utf8_lossy(&text));
                }
            } else if depth < 2 && file.file_type().is_ok_and(|kind| kind.is_dir()) {
                // `kde/konsole.desktop` has the id `kde-konsole`.
                self.folder(&path, &format!("{prefix}{name}-"), depth + 1);
            }
        }
    }

    fn entry(&mut self, path: &Path, id: &str, text: &str) {
        if !self.ids.insert(id.to_owned()) {
            return;
        }
        let entry = Entry::parse(text);
        let Some(path) = path.to_str() else {
            return;
        };
        if entry.hidden || entry.name.is_empty() {
            return;
        }
        let program = parse_exec(entry.exec);
        let opens_others = entry.opens_others().then(|| program.as_ref().map_or("", |(path, _)| file_name(path)));
        let app = App { name: entry.name.into(), bundle: path.into(), opens_others: opens_others.map(Into::into) };
        self.found.push(Found { id: id.to_owned(), app: Arc::new(app), program });
    }
}

/// Where apps and icons are installed, most important first.
pub fn data_folders() -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = Vec::new();
    let mut add = |folder: PathBuf| {
        if folder.is_absolute() && !folders.contains(&folder) {
            folders.push(folder);
        }
    };
    let home = env::var_os("HOME").map(PathBuf::from);
    let own = env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| Some(home?.join(".local/share")));
    if let Some(own) = own {
        add(own.clone());
        add(own.join("flatpak/exports/share"));
    }
    env::split_paths(&env::var_os("XDG_DATA_DIRS").unwrap_or_default()).for_each(&mut add);
    // The variable is often missing one of these.
    ["/usr/local/share", "/usr/share", "/var/lib/flatpak/exports/share", "/var/lib/snapd/desktop"]
        .into_iter()
        .map(PathBuf::from)
        .for_each(&mut add);
    folders
}

fn find_program(name: &str) -> Option<PathBuf> {
    if name.starts_with('/') {
        return fs::canonicalize(name).ok();
    }
    let path = env::var_os("PATH").unwrap_or_default();
    let usual = ["/usr/local/bin", "/usr/bin", "/bin", "/usr/games"].map(PathBuf::from);
    env::split_paths(&path).chain(usual).find_map(|folder| fs::canonicalize(folder.join(name)).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries() {
        let text = "# comment\n[Desktop Entry]\nType=Application\nName = Files\nName[nl]=Bestanden\nIcon=org.gnome.Nautilus\n\
                    Exec=nautilus --new-window %U\nCategories=GNOME;GTK;Utility;Core;FileManager;\n\
                    [Desktop Action new-window]\nName=New Window\nExec=other\n";
        let entry = Entry::parse(text);
        assert_eq!((entry.name, entry.exec), ("Files", "nautilus --new-window %U"));
        assert_eq!(entry.icon, "org.gnome.Nautilus");
        assert!(entry.opens_others() && !entry.hidden);
        assert!(Entry::parse("[Desktop Entry]\nName=htop\nExec=htop\nTerminal=true\n").hidden);
        assert_eq!(Entry::parse("Name=No heading\n"), Entry::default());
    }

    #[test]
    fn exec_lines() {
        let parse = parse_exec;
        assert_eq!(parse("firefox %u"), Some(("firefox".into(), 0)));
        assert_eq!(
            parse("env BAMF_DESKTOP_FILE_HINT=/x.desktop /snap/bin/firefox %u"),
            Some(("/snap/bin/firefox".into(), 0))
        );
        assert_eq!(parse(r#""/opt/My App/run" --flag "a b""#), Some(("/opt/My App/run".into(), 2)));
        assert_eq!(parse("/usr/bin/flatpak run --command=spotify com.spotify.Client"), None);
        assert_eq!(parse("python3.12 /usr/share/thing/main.py"), None);
        assert_eq!(parse(""), None);
    }

    #[test]
    fn folders_of_programs() {
        let folder = |path| own_folder(Path::new(path)).and_then(Path::to_str);
        assert_eq!(folder("/opt/google/chrome/google-chrome"), Some("/opt/google/chrome"));
        assert_eq!(folder("/home/me/apps/idea/bin/idea"), Some("/home/me/apps/idea"));
        for shared in [
            "/usr/bin/vlc",
            "/usr/local/bin/x",
            "/bin/x",
            "/home/me/.local/bin/x",
            "/home/me/bin/x",
            "/opt/x",
            "/usr/lib/x86_64-linux-gnu/x",
            "x",
        ] {
            assert_eq!(folder(shared), None, "{shared}");
        }
    }

    #[test]
    fn the_plainest_entry_wins() {
        let mut apps = Apps::from_entries(
            &[
                ("/a/writer.desktop", "[Desktop Entry]\nName=Writer\nExec=office --writer %U\n"),
                ("/a/startcenter.desktop", "[Desktop Entry]\nName=Office\nExec=office %U\n"),
                ("/b/writer.desktop", "[Desktop Entry]\nName=Shadowed\nExec=writer\n"),
            ],
            |_| Some("/usr/lib/office/program/soffice".into()),
        );
        let name = |app: Option<Arc<App>>| app.map(|app| app.name.to_string());
        assert_eq!(name(apps.by_path("/usr/lib/office/program/soffice.bin")).as_deref(), Some("Office"));
        assert_eq!(name(apps.by_path("/usr/bin/office")).as_deref(), Some("Office"));
        assert_eq!(name(apps.by_id("writer").cloned()).as_deref(), Some("Writer"));
        assert_eq!(name(apps.by_path("/usr/bin/writer")), None);
    }

    #[test]
    fn a_folder_with_several_apps_is_nobodys() {
        let mut apps = Apps::from_entries(
            &[
                ("/a/one.desktop", "[Desktop Entry]\nName=One\nExec=/srv/tools/one\n"),
                ("/a/two.desktop", "[Desktop Entry]\nName=Two\nExec=/srv/tools/two\n"),
            ],
            |path| Some(path.into()),
        );
        assert_eq!(&*apps.by_path("/srv/tools/two").unwrap().name, "Two");
        assert!(apps.by_path("/srv/tools/helper").is_none());
    }
}
