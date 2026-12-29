//! On-demand folder size scan. Runs only when asked, on its own thread.

use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::MetadataExt;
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

/// Files already counted that have more than one name, as (device, inode).
type Seen = HashSet<(u64, u64)>;

/// Scan well-known locations on a background thread, reporting each as it finishes.
pub fn scan(report: impl Fn(ScanUpdate) + Send + 'static) {
    std::thread::spawn(move || {
        let mut seen = Seen::new();
        for (label, path) in locations() {
            if let Some(size) = measure(&path, &mut seen) {
                report(ScanUpdate::Folder(Folder { label, path, size }));
            }
        }
        report(ScanUpdate::Done);
    });
}

fn locations() -> Vec<(&'static str, PathBuf)> {
    let mut list = vec![("Applications", PathBuf::from("/Applications"))];
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if let Some(home) = home.filter(|h| h.is_absolute()) {
        list.extend(HOME_FOLDERS.iter().map(|&(label, rel)| (label, home.join(rel))));
    }
    list
}

/// Bytes allocated on disk for the folder at `path` and everything inside it.
/// Returns 0 if it is missing, unreadable or not a real directory.
pub fn folder_size(path: &Path) -> u64 {
    measure(path, &mut Seen::new()).unwrap_or(0)
}

/// Walks `root` without following symlinks or leaving its volume.
/// `None` means the root itself could not be read.
fn measure(root: &Path, seen: &mut Seen) -> Option<u64> {
    let meta = fs::symlink_metadata(root).ok()?;
    if !meta.is_dir() {
        return None;
    }
    let device = meta.dev();
    let mut total = meta.blocks() * 512;
    let mut entries = fs::read_dir(root).ok()?;
    // Only directories still to be visited are held in memory.
    let mut pending: Vec<PathBuf> = Vec::new();

    loop {
        for entry in entries.flatten() {
            // `DirEntry::metadata` describes a symlink itself, not its target.
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.dev() != device {
                continue;
            }
            if meta.is_dir() {
                pending.push(entry.path());
            } else if meta.nlink() > 1 && !seen.insert((meta.dev(), meta.ino())) {
                continue;
            }
            total += meta.blocks() * 512;
        }
        entries = loop {
            let Some(dir) = pending.pop() else {
                return Some(total);
            };
            if let Ok(entries) = fs::read_dir(dir) {
                break entries;
            }
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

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
        fs::File::open(path).and_then(|f| f.sync_all()).expect("sync file");
        allocated(path)
    }

    fn allocated(path: &Path) -> u64 {
        fs::symlink_metadata(path).expect("stat").blocks() * 512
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

    #[test]
    fn does_not_follow_symlinks() {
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
}
