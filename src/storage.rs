//! On-demand folder size scan. Runs only when asked, on its own thread.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Folder {
    /// Friendly label, e.g. "Downloads".
    pub label: &'static str,
    pub path: PathBuf,
    /// Bytes on disk.
    pub size: u64,
}

#[derive(Clone, Debug)]
pub enum ScanUpdate {
    /// One location finished.
    Folder(Folder),
    /// Everything finished.
    Done,
}

/// What must not be counted again.
#[derive(Default)]
struct Seen {
    /// Files already counted that have more than one name, as (device, inode).
    #[cfg(unix)]
    links: HashSet<(u64, u64)>,
    /// Folders inside another location that are reported on their own.
    apart: HashSet<PathBuf>,
}

impl Seen {
    fn new() -> Seen {
        Seen::default()
    }
}

/// Scan well-known locations on a background thread, reporting each as it finishes.
pub fn scan(report: impl Fn(ScanUpdate) + Send + 'static) {
    std::thread::spawn(move || {
        let mut seen = Seen::new();
        // Another name for the same folder, or none at all, is no use.
        let mut list = places::locations();
        list.retain(|(_, path)| fs::canonicalize(path).is_ok_and(|path| seen.apart.insert(path)));
        for (label, path) in list {
            if let Some(size) = measure(&path, &mut seen) {
                report(ScanUpdate::Folder(Folder { label, path, size }));
            }
        }
        report(ScanUpdate::Done);
    });
}

/// Bytes allocated on disk for the folder at `path` and everything inside it.
/// Returns 0 if it is missing, unreadable or not a real directory.
pub fn folder_size(path: &Path) -> u64 {
    measure(path, &mut Seen::new()).unwrap_or(0)
}

/// Walks `root` without following links or leaving its volume.
/// `None` means the root itself could not be read.
fn measure(root: &Path, seen: &mut Seen) -> Option<u64> {
    // For a link this describes the link itself, which is no directory.
    let meta = fs::symlink_metadata(root).ok()?;
    if !meta.is_dir() {
        return None;
    }
    let mut lister = lister::Lister::new(&meta);
    // Only directories still to be visited are held in memory.
    let mut pending: Vec<PathBuf> = Vec::new();
    let mut total = lister.list(&fs::canonicalize(root).ok()?, seen, &mut pending)?;
    while let Some(dir) = pending.pop() {
        if !seen.apart.contains(&dir) {
            total += lister.list(&dir, seen, &mut pending).unwrap_or(0);
        }
    }
    Some(total + lister::own_size(&meta))
}

#[cfg(unix)]
mod lister {
    use super::{PathBuf, Seen, fs};
    use std::fs::Metadata;
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;

    pub fn own_size(meta: &Metadata) -> u64 {
        meta.blocks() * 512
    }

    pub struct Lister {
        device: u64,
    }

    impl Lister {
        /// For a walk that starts at the directory described by `root`.
        pub fn new(root: &Metadata) -> Lister {
            Lister { device: root.dev() }
        }

        /// Adds up what is directly inside `dir`, and notes the directories.
        pub fn list(&mut self, dir: &Path, seen: &mut Seen, pending: &mut Vec<PathBuf>) -> Option<u64> {
            let mut total = 0;
            for entry in fs::read_dir(dir).ok()?.flatten() {
                // `DirEntry::metadata` describes a symlink itself, not its target.
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                if meta.dev() != self.device {
                    continue;
                }
                if meta.is_dir() {
                    pending.push(entry.path());
                } else if meta.nlink() > 1 && !seen.links.insert((meta.dev(), meta.ino())) {
                    continue;
                }
                total += own_size(&meta);
            }
            Some(total)
        }
    }
}

/// Windows can tell how much space files take up while listing them. The
/// standard library leaves that out, and asking for each file is far slower.
///
/// Files with several names are counted once for each, because the list does not
/// say so. They are rare outside the Windows folder, which is not scanned.
#[cfg(windows)]
mod lister {
    use super::{PathBuf, Seen};
    use std::ffi::OsString;
    use std::fs::{Metadata, OpenOptions};
    use std::mem::offset_of;
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_FULL_DIR_INFO, FILE_LIST_DIRECTORY, FileFullDirectoryInfo,
        GetFileInformationByHandleEx, SYNCHRONIZE,
    };

    /// Set in the tags of links and of folders that lead to other volumes, but
    /// not in those of files that OneDrive keeps online.
    const LEADS_ELSEWHERE: u32 = 0x2000_0000;
    const NAME_AT: usize = offset_of!(FILE_FULL_DIR_INFO, FileName);

    /// Directories are part of the file table here, and take up next to nothing.
    pub fn own_size(_: &Metadata) -> u64 {
        0
    }

    pub struct Lister {
        /// Whole words, because the records are aligned to them.
        buffer: Vec<u64>,
    }

    impl Lister {
        pub fn new(_: &Metadata) -> Lister {
            Lister { buffer: vec![0; 8 * 1024] }
        }

        /// Adds up what is directly inside `dir`, and notes the directories.
        pub fn list(&mut self, dir: &Path, _: &mut Seen, pending: &mut Vec<PathBuf>) -> Option<u64> {
            let folder = OpenOptions::new()
                .access_mode(FILE_LIST_DIRECTORY | SYNCHRONIZE)
                // Take folders as they are on disk, so that OneDrive does not go
                // and fetch what is missing.
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
                .open(dir)
                .ok()?;
            let size = (self.buffer.len() * 8) as u32;
            let mut total = 0;
            loop {
                // SAFETY: a live handle, and `size` is the size of the buffer.
                let more = unsafe {
                    let to = self.buffer.as_mut_ptr().cast();
                    GetFileInformationByHandleEx(folder.as_raw_handle(), FileFullDirectoryInfo, to, size)
                };
                if more == 0 {
                    return Some(total);
                }
                total += add_up(bytemuck::cast_slice(&self.buffer), dir, pending);
            }
        }
    }

    fn add_up(records: &[u8], dir: &Path, pending: &mut Vec<PathBuf>) -> u64 {
        let mut total = 0;
        let mut rest = records;
        while let Some(record) = rest.get(..size_of::<FILE_FULL_DIR_INFO>()) {
            // SAFETY: just checked to be large enough, and any bits are valid.
            let info = unsafe { record.as_ptr().cast::<FILE_FULL_DIR_INFO>().read_unaligned() };
            let is = |attribute| info.FileAttributes & attribute != 0;
            // For links this field holds the tag.
            let leads_elsewhere = is(FILE_ATTRIBUTE_REPARSE_POINT) && info.EaSize & LEADS_ELSEWHERE != 0;
            if !is(FILE_ATTRIBUTE_DIRECTORY) {
                total += info.AllocationSize.max(0) as u64;
            } else if !leads_elsewhere && let Some(name) = rest.get(NAME_AT..NAME_AT + info.FileNameLength as usize) {
                let name: Vec<u16> = name.as_chunks::<2>().0.iter().map(|&unit| u16::from_le_bytes(unit)).collect();
                let name = OsString::from_wide(&name);
                if name != "." && name != ".." {
                    pending.push(dir.join(name));
                }
            }
            match info.NextEntryOffset as usize {
                0 => break,
                next => rest = rest.get(next..).unwrap_or(&[]),
            }
        }
        total
    }
}

#[cfg(target_os = "macos")]
mod places {
    use super::PathBuf;

    /// Locations under the home directory, as (label, relative path).
    const HOME_FOLDERS: &[(&str, &str)] = &[
        ("Downloads", "Downloads"),
        ("Documents", "Documents"),
        ("Desktop", "Desktop"),
        ("Movies", "Movies"),
        ("Music", "Music"),
        ("Pictures", "Pictures"),
        ("Developer", "Library/Developer"),
        ("App data", "Library/Application Support"),
        ("Caches", "Library/Caches"),
        ("Trash", ".Trash"),
    ];

    pub fn locations() -> Vec<(&'static str, PathBuf)> {
        let mut list = vec![("Applications", PathBuf::from("/Applications"))];
        let home = std::env::var_os("HOME").map(PathBuf::from);
        if let Some(home) = home.filter(|h| h.is_absolute()) {
            list.extend(HOME_FOLDERS.iter().map(|&(label, rel)| (label, home.join(rel))));
        }
        list
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod places {
    use super::{Path, PathBuf, fs};

    /// Folders that people can move or rename, as (label, variable, usual name).
    const USER_FOLDERS: &[(&str, &str, &str)] = &[
        ("Downloads", "XDG_DOWNLOAD_DIR", "Downloads"),
        ("Documents", "XDG_DOCUMENTS_DIR", "Documents"),
        ("Desktop", "XDG_DESKTOP_DIR", "Desktop"),
        ("Videos", "XDG_VIDEOS_DIR", "Videos"),
        ("Music", "XDG_MUSIC_DIR", "Music"),
        ("Pictures", "XDG_PICTURES_DIR", "Pictures"),
    ];
    /// The same for what programs keep. These come from the environment.
    const APP_FOLDERS: &[(&str, &str, &str)] = &[
        ("App data", "XDG_DATA_HOME", ".local/share"),
        ("App settings", "XDG_CONFIG_HOME", ".config"),
        ("Caches", "XDG_CACHE_HOME", ".cache"),
    ];

    pub fn locations() -> Vec<(&'static str, PathBuf)> {
        let mut list: Vec<_> = [("Programs", "/usr"), ("Add-on programs", "/opt"), ("System data", "/var")]
            .map(|(label, path)| (label, PathBuf::from(path)))
            .into();
        let variable = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
        let Some(home) = variable("HOME") else {
            return list;
        };
        let or_usual = |path: Option<PathBuf>, usual| path.unwrap_or_else(|| home.join(usual));
        let config = or_usual(variable("XDG_CONFIG_HOME"), ".config");
        let choices = fs::read_to_string(config.join("user-dirs.dirs")).unwrap_or_default();
        list.extend(
            USER_FOLDERS.iter().map(|&(label, name, usual)| (label, or_usual(chosen(&choices, name, &home), usual))),
        );
        list.extend(APP_FOLDERS.iter().map(|&(label, name, usual)| (label, or_usual(variable(name), usual))));
        let trash = or_usual(variable("XDG_DATA_HOME"), ".local/share").join("Trash");
        list.extend([("Snap apps", home.join("snap")), ("Flatpak apps", home.join(".var/app")), ("Trash", trash)]);
        // A folder that is switched off points at the home directory itself.
        list.retain(|(_, path)| *path != home);
        list
    }

    /// Reads a line like `XDG_MUSIC_DIR="$HOME/Music"`.
    pub fn chosen(choices: &str, name: &str, home: &Path) -> Option<PathBuf> {
        let value = choices.lines().find_map(|line| line.trim().strip_prefix(name)?.strip_prefix('='))?;
        let value = value.trim().trim_matches('"');
        match value.strip_prefix("$HOME") {
            Some(rest) => Some(home.join(rest.trim_matches('/'))),
            None => Some(PathBuf::from(value)).filter(|path| path.is_absolute()),
        }
    }
}

#[cfg(windows)]
mod places {
    use super::PathBuf;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::ptr;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{
        FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_LocalAppData, FOLDERID_Music,
        FOLDERID_Pictures, FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86, FOLDERID_RoamingAppData, FOLDERID_Videos,
        SHGetKnownFolderPath,
    };
    use windows_sys::core::GUID;

    pub fn locations() -> Vec<(&'static str, PathBuf)> {
        // Asking is the only way: OneDrive likes to move some of these.
        let known = [
            ("Program Files", FOLDERID_ProgramFiles),
            ("Program Files (x86)", FOLDERID_ProgramFilesX86),
            ("Downloads", FOLDERID_Downloads),
            ("Documents", FOLDERID_Documents),
            ("Desktop", FOLDERID_Desktop),
            ("Videos", FOLDERID_Videos),
            ("Music", FOLDERID_Music),
            ("Pictures", FOLDERID_Pictures),
            ("App data", FOLDERID_LocalAppData),
            ("Roaming app data", FOLDERID_RoamingAppData),
        ];
        let mut list: Vec<_> = known.iter().filter_map(|(label, id)| Some((*label, known_folder(id)?))).collect();
        list.push(("Temporary files", std::env::temp_dir()));
        list
    }

    fn known_folder(id: &GUID) -> Option<PathBuf> {
        let mut path = ptr::null_mut();
        // SAFETY: on success `path` is a string that ends with a zero. It is ours
        // to free either way.
        unsafe {
            let status = SHGetKnownFolderPath(id, 0, ptr::null_mut(), &mut path);
            let found = (status >= 0 && !path.is_null()).then(|| {
                let len = (0..).take_while(|&i| *path.add(i) != 0).count();
                PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(path, len)))
            });
            CoTaskMemFree(path.cast());
            found
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scratch directory that is removed when dropped.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("headroom-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("create temp dir");
            TempDir(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Writes incompressible-looking data and returns the bytes it occupies.
    fn write(path: &Path, len: usize) -> u64 {
        let mut state = 0x2545_f491_u32;
        let data: Vec<u8> = (0..len)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                state as u8
            })
            .collect();
        fs::write(path, data).expect("write file");
        fs::File::options().write(true).open(path).and_then(|f| f.sync_all()).expect("sync file");
        allocated(path)
    }

    #[cfg(unix)]
    fn allocated(path: &Path) -> u64 {
        lister::own_size(&fs::symlink_metadata(path).expect("stat"))
    }

    /// As told by a different API.
    #[cfg(windows)]
    fn allocated(path: &Path) -> u64 {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_STANDARD_INFO, FileStandardInfo, GetFileInformationByHandleEx,
        };
        if path.is_dir() {
            return 0;
        }
        let file = fs::File::open(path).expect("open file");
        let mut info = FILE_STANDARD_INFO::default();
        let size = size_of::<FILE_STANDARD_INFO>() as u32;
        // SAFETY: a live handle, and the size is that of the struct.
        let ok = unsafe {
            GetFileInformationByHandleEx(file.as_raw_handle(), FileStandardInfo, (&raw mut info).cast(), size)
        };
        assert!(ok != 0);
        info.AllocationSize as u64
    }

    #[test]
    fn adds_up_nested_files() {
        let tmp = TempDir::new("nested");
        let deep = tmp.0.join("a/b/c");
        fs::create_dir_all(&deep).expect("create dirs");
        let files = write(&tmp.0.join("top"), 10_000) + write(&deep.join("low"), 200_000);
        let dirs: u64 =
            [tmp.0.clone(), tmp.0.join("a"), tmp.0.join("a/b"), deep.clone()].iter().map(|d| allocated(d)).sum();
        assert!(files >= 210_000);
        assert_eq!(folder_size(&tmp.0), files + dirs);
    }

    #[cfg(unix)]
    #[test]
    fn does_not_follow_symlinks() {
        use std::os::unix::fs::symlink;
        let tmp = TempDir::new("symlink");
        let outside = TempDir::new("symlink-target");
        write(&outside.0.join("big"), 500_000);
        let link = tmp.0.join("out");
        let loop_link = tmp.0.join("loop");
        symlink(&outside.0, &link).expect("symlink");
        symlink(&tmp.0, &loop_link).expect("symlink");
        let expected = allocated(&tmp.0) + allocated(&link) + allocated(&loop_link);
        assert_eq!(folder_size(&tmp.0), expected);
        // A root that is itself a symlink is skipped.
        assert_eq!(folder_size(&link), 0);
    }

    /// Junctions, because making a symlink takes an administrator.
    #[cfg(windows)]
    #[test]
    fn does_not_follow_junctions() {
        let tmp = TempDir::new("junction");
        let outside = TempDir::new("junction-target");
        write(&outside.0.join("big"), 500_000);
        let link = tmp.0.join("out");
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(&outside.0).output();
        assert!(made.expect("run cmd").status.success());
        assert!(link.join("big").exists());
        assert_eq!(folder_size(&tmp.0), 0);
        assert_eq!(folder_size(&link), 0);
    }

    #[cfg(unix)]
    #[test]
    fn counts_hard_links_once() {
        let tmp = TempDir::new("hardlink");
        let original = tmp.0.join("one");
        let file = write(&original, 300_000);
        fs::hard_link(&original, tmp.0.join("two")).expect("hard link");
        assert_eq!(folder_size(&tmp.0), allocated(&tmp.0) + file);
    }

    #[test]
    fn missing_folder_is_skipped() {
        let tmp = TempDir::new("missing");
        let gone = tmp.0.join("nope");
        assert_eq!(measure(&gone, &mut Seen::new()), None);
        assert_eq!(folder_size(&gone), 0);
    }

    #[test]
    fn locations_inside_others_are_counted_once() {
        let tmp = TempDir::new("apart");
        let inner = tmp.0.join("cache/temp");
        fs::create_dir_all(&inner).expect("create dirs");
        let outer_file = write(&tmp.0.join("cache/one"), 50_000);
        write(&inner.join("two"), 90_000);
        let mut seen = Seen::new();
        seen.apart.insert(fs::canonicalize(&inner).expect("canonicalize"));
        let dirs = allocated(&tmp.0) + allocated(&tmp.0.join("cache")) + allocated(&inner);
        assert_eq!(measure(&tmp.0, &mut seen), Some(outer_file + dirs));
        assert!(measure(&inner, &mut seen).is_some_and(|size| size >= 90_000));
    }

    #[test]
    fn there_are_places_to_look() {
        let list = places::locations();
        assert!(list.iter().all(|(label, path)| !label.is_empty() && path.is_absolute()), "{list:?}");
        assert!(list.iter().any(|(_, path)| path.is_dir()), "{list:?}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn reads_where_user_folders_are() {
        let choices =
            "# comment\nXDG_MUSIC_DIR=\"$HOME/Musik\"\nXDG_VIDEOS_DIR=\"/data/v\"\nXDG_DESKTOP_DIR=\"$HOME/\"";
        let chosen = |name| places::chosen(choices, name, Path::new("/home/me"));
        assert_eq!(chosen("XDG_MUSIC_DIR"), Some("/home/me/Musik".into()));
        assert_eq!(chosen("XDG_VIDEOS_DIR"), Some("/data/v".into()));
        assert_eq!(chosen("XDG_DESKTOP_DIR"), Some("/home/me".into()));
        assert_eq!(chosen("XDG_PICTURES_DIR"), None);
    }
}
