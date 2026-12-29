//! Downloading, with the curl or wget that the system already has.

use super::tools;
use hmac_sha256::Hash;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The most to accept, and how long to wait for it.
#[derive(Clone, Copy)]
pub struct Limits {
    pub bytes: u64,
    pub seconds: u32,
}

/// For GitHub's description of a release.
pub const ANSWER: Limits = Limits { bytes: 2 << 20, seconds: 30 };
/// For the app itself.
pub const DOWNLOAD: Limits = Limits { bytes: 64 << 20, seconds: 900 };

/// Writes what is at an address to somewhere. Tests bring their own.
pub type Fetch<'a> = dyn Fn(&str, Limits, &mut dyn Write) -> Result<(), String> + 'a;

const OFFLINE: &str = "Couldn't reach GitHub. Check your internet connection and try again.";
const REFUSED: &str = "GitHub couldn't answer just now. Try again later.";
const TOO_BIG: &str = "The download is bigger than it should be, so it was stopped.";
const NOT_SAVED: &str = "Couldn't save the download. Check that there is enough free space.";

pub fn get(url: &str, limits: Limits, to: &mut dyn Write) -> Result<(), String> {
    let (mut command, refused) = downloader(url, limits)?;
    let mut child = command.stdout(Stdio::piped()).spawn().map_err(|_| OFFLINE)?;
    let copied = match child.stdout.take() {
        Some(mut from) => copy(&mut from, limits.bytes, to),
        None => Err(OFFLINE.into()),
    };
    if copied.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|_| OFFLINE)?;
    copied?;
    match status.code() {
        Some(0) => Ok(()),
        Some(code) if code == refused => Err(REFUSED.into()),
        _ => Err(OFFLINE.into()),
    }
}

/// Copy everything, unless it is more than `most`.
pub fn copy(from: &mut dyn Read, most: u64, to: &mut dyn Write) -> Result<(), String> {
    let mut chunk = [0; 16 * 1024];
    let mut left = most;
    loop {
        let n = match from.read(&mut chunk) {
            Ok(0) => return Ok(()),
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return Err("The download was cut short. Try again.".into()),
        };
        left = left.checked_sub(n as u64).ok_or(TOO_BIG)?;
        to.write_all(&chunk[..n]).map_err(|_| NOT_SAVED)?;
    }
}

/// The command that prints what is at `url`, and its exit code for an HTTP error.
fn downloader(url: &str, limits: Limits) -> Result<(Command, i32), String> {
    if !url.starts_with("https://") {
        return Err("That download isn't from a safe address.".into());
    }
    if let Some(curl) = find("curl") {
        let mut command = tools::command(curl);
        // -q has to come first. It ignores the user's curlrc.
        command.args(["-q", "--silent", "--fail", "--location", "--max-redirs", "5"]);
        command.args(["--proto", "=https", "--proto-redir", "=https", "--tlsv1.2"]);
        command.args(["--user-agent", "Headroom", "--connect-timeout", "15"]);
        // Give up on a connection that has all but stopped.
        command.args(["--speed-limit", "500", "--speed-time", "30"]);
        command.args(["--max-time", &limits.seconds.to_string()]);
        command.args(["--max-filesize", &limits.bytes.to_string()]);
        command.args(["--url", url]);
        return Ok((command, 22));
    }
    if let Some(wget) = find("wget") {
        let mut command = tools::command(wget);
        // wget has no way to insist on HTTPS after a redirect. The API doesn't need one,
        // and what comes from there tells us the digest that a download must have.
        let redirects = if url == super::LATEST { "0" } else { "5" };
        command.args(["--no-config", "--quiet", "--output-document=-", "--user-agent=Headroom"]);
        command.args(["--tries=1", "--timeout=20", "--max-redirect", redirects, url]);
        return Ok((command, 8));
    }
    Err("Updating needs curl, which isn't installed on this computer.".into())
}

/// Look only where the system keeps its own programs, never along PATH.
fn find(name: &str) -> Option<PathBuf> {
    if cfg!(windows) {
        return Some(system32(&format!("{name}.exe"))).filter(|p| p.is_file());
    }
    let folders: &[&str] = if cfg!(target_os = "macos") {
        &["/usr/bin"]
    } else {
        &["/usr/bin", "/bin", "/usr/local/bin", "/run/current-system/sw/bin"]
    };
    folders.iter().map(|dir| Path::new(dir).join(name)).find(|p| p.is_file())
}

/// A program that comes with Windows.
pub fn system32(name: &str) -> PathBuf {
    let windows = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    windows.join("System32").join(name)
}

/// Download to a new file, and insist on its SHA-256.
pub fn download(fetch: &Fetch, url: &str, sha256: &str, to: &Path) -> Result<(), String> {
    let mut file = Hashed { file: File::create_new(to).map_err(|_| NOT_SAVED)?, hash: Hash::new() };
    fetch(url, DOWNLOAD, &mut file)?;
    if hex(&file.hash.finalize()) != sha256 {
        return Err("The download was damaged on the way, so it wasn't used. Try again.".into());
    }
    Ok(())
}

/// A file that keeps a running digest of what is written to it.
struct Hashed {
    file: File,
    hash: Hash,
}

impl Write for Hashed {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let n = self.file.write(bytes)?;
        self.hash.update(&bytes[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
