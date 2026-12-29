//! Private folders, and moving things into place.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Where this system keeps files that can be made again.
pub fn cache() -> PathBuf {
    let var = |name| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let folder = if cfg!(windows) {
        var("LOCALAPPDATA").map(|p| p.join("Headroom"))
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|p| p.join("Library/Caches/app.headroom.mac"))
    } else {
        var("XDG_CACHE_HOME").or_else(|| Some(var("HOME")?.join(".cache"))).map(|p| p.join("headroom"))
    };
    folder.unwrap_or_else(std::env::temp_dir)
}

const PREFIX: &str = "update-";

/// A new folder that only this user can look into, gone again when dropped.
pub struct WorkDir(PathBuf);

impl WorkDir {
    pub fn new(cache: &Path) -> Result<WorkDir, String> {
        let make = || {
            fs::create_dir_all(cache)?;
            let time = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
            let path = cache.join(format!("{PREFIX}{}-{}", std::process::id(), time.as_nanos()));
            // Fails if there is something by that name already.
            private(&mut fs::DirBuilder::new()).create(&path)?;
            io::Result::Ok(WorkDir(path))
        };
        make().map_err(|_| "Couldn't make a folder for the download. Check that there is enough free space.".into())
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        remove(&self.0);
    }
}

#[cfg(unix)]
fn private(builder: &mut fs::DirBuilder) -> &mut fs::DirBuilder {
    std::os::unix::fs::DirBuilderExt::mode(builder, 0o700)
}

/// A user's own folders on Windows are private already, and so is what is made in them.
#[cfg(windows)]
fn private(builder: &mut fs::DirBuilder) -> &mut fs::DirBuilder {
    builder
}

/// Work folders in the cache, with the time since anything was last put in each.
fn work_folders(cache: &Path) -> impl Iterator<Item = (PathBuf, Duration)> {
    let entries = fs::read_dir(cache).into_iter().flatten().flatten();
    entries.filter(|e| e.file_name().to_string_lossy().starts_with(PREFIX)).map(|e| {
        let changed = e.metadata().and_then(|m| m.modified()).ok();
        (e.path(), changed.and_then(|t| t.elapsed().ok()).unwrap_or_default())
    })
}

/// Is another copy of the app installing an update right now, as far as one can tell?
pub fn in_progress(cache: &Path) -> bool {
    work_folders(cache).any(|(_, age)| age < Duration::from_secs(15 * 60))
}

/// Remove work folders from updates that were cut off, by a power cut for instance.
pub fn remove_abandoned(cache: &Path) {
    // A recent one may belong to another copy of the app.
    work_folders(cache).filter(|(_, age)| *age > Duration::from_secs(24 * 3600)).for_each(|(path, _)| remove(&path));
}

/// Remove a file or a whole folder. Links are removed, not followed.
pub fn remove(path: &Path) {
    let _ = match fs::symlink_metadata(path) {
        Ok(found) if found.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(_) => Ok(()),
    };
}

/// Can things in this folder be added and renamed?
pub fn can_write(folder: &Path) -> bool {
    let probe = folder.join(format!(".headroom-{}", std::process::id()));
    let made = fs::File::create_new(&probe).is_ok();
    if made {
        remove(&probe);
    }
    made
}

/// Marks the new version while it is being prepared.
pub const NEW: &str = "new";
/// Marks the version that was replaced.
pub const OLD: &str = "old";

/// "Headroom.exe" becomes "Headroom.old.exe" in the same folder, so that moving one to
/// the other is only a rename. Hidden where a leading dot does that.
pub fn beside(path: &Path, mark: &str) -> PathBuf {
    let mut name = OsString::from(if cfg!(windows) { "" } else { "." });
    name.push(path.file_stem().unwrap_or_default());
    name.push(".");
    name.push(mark);
    if let Some(extension) = path.extension() {
        name.push(".");
        name.push(extension);
    }
    path.with_file_name(name)
}

/// The new version under its temporary name, removed again unless it is moved into place.
pub struct Staged(PathBuf);

impl Staged {
    /// Nothing exists there yet after this.
    pub fn beside(path: &Path) -> Staged {
        let staged = beside(path, NEW);
        remove(&staged);
        Staged(staged)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        remove(&self.0);
    }
}

/// Rename. On Windows, a virus scanner can hold on to a new program for a moment.
pub fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let mut tries = if cfg!(windows) { 20 } else { 1 };
    loop {
        tries -= 1;
        match fs::rename(from, to) {
            Err(_) if tries > 0 => std::thread::sleep(Duration::from_millis(100)),
            result => return result,
        }
    }
}

/// Put `new` where `path` is, keeping what was there as `old`. If that can't be done,
/// `path` is as it was.
#[cfg(any(not(target_os = "linux"), test))]
pub fn swap(path: &Path, new: &Path, old: &Path) -> io::Result<()> {
    remove(old);
    rename(path, old)?;
    rename(new, path).inspect_err(|_| {
        let _ = rename(old, path);
    })
}
