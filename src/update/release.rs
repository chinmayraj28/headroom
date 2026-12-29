//! Reading GitHub's description of a release, and picking the right download.

use super::{Release, fetch};
use std::collections::HashMap;
use tinyjson::JsonValue;

/// Everything we install comes from under here.
const DOWNLOADS: &str = "https://github.com/chinmayraj28/headroom/releases/download/";

/// Three plain numbers. Anything else, such as "1.0.0-beta", is not for us.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u32; 3]);

impl Version {
    pub fn parse(text: &str) -> Option<Version> {
        let mut numbers = [0; 3];
        let mut parts = text.split('.');
        for number in &mut numbers {
            let part = parts.next()?;
            let plain = part.bytes().all(|b| b.is_ascii_digit()) && (part == "0" || !part.starts_with('0'));
            *number = part.parse().ok().filter(|_| plain)?;
        }
        parts.next().is_none().then_some(Version(numbers))
    }
}

/// How the app was installed, which decides what replaces it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)] // Each system uses only its own.
pub enum Kind {
    MacApp,
    /// Installed or unpacked by hand: either way it is a single exe.
    WindowsExe,
    AppImage,
    /// A bare program on Linux.
    LinuxProgram,
}

/// What the download is called, if there is one for this processor.
fn asset_name(version: &str, kind: Kind, arch: &str) -> Option<String> {
    let known = matches!(arch, "x86_64" | "aarch64");
    known.then(|| match kind {
        Kind::MacApp => format!("Headroom-{version}.zip"),
        Kind::WindowsExe => {
            format!("Headroom-{version}-windows-{}.zip", if arch == "aarch64" { "arm64" } else { "x64" })
        }
        Kind::AppImage => format!("Headroom-{version}-linux-{arch}.AppImage"),
        Kind::LinuxProgram => format!("headroom-{version}-linux-{arch}.tar.gz"),
    })
}

fn is_digest(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The release in GitHub's answer, if it is newer and has something for us.
pub fn newer(answer: &str, current: Version, kind: Kind, arch: &str) -> Result<Option<Release>, String> {
    let json: JsonValue = answer.parse().map_err(|_| "GitHub's answer didn't make sense. Try again later.")?;
    Ok(json.get().and_then(|release| pick(release, current, kind, arch)))
}

type Object = HashMap<String, JsonValue>;

fn text<'a>(object: &'a Object, key: &str) -> Option<&'a str> {
    object.get(key)?.get::<String>().map(String::as_str)
}

fn pick(release: &Object, current: Version, kind: Kind, arch: &str) -> Option<Release> {
    let is_false = |key| release.get(key).and_then(|v| v.get::<bool>()) == Some(&false);
    if !is_false("draft") || !is_false("prerelease") {
        return None;
    }
    let version = text(release, "tag_name")?.strip_prefix('v')?;
    if Version::parse(version)? <= current {
        return None;
    }

    let name = asset_name(version, kind, arch)?;
    let assets: &Vec<JsonValue> = release.get("assets")?.get()?;
    let asset: &Object =
        assets.iter().filter_map(|a| a.get::<Object>()).find(|a| text(a, "name") == Some(name.as_str()))?;
    let size = *asset.get("size")?.get::<f64>()?;
    let sensible = size > 0.0 && size <= fetch::DOWNLOAD.bytes as f64;
    if !sensible || text(asset, "state") != Some("uploaded") {
        return None;
    }
    let found = Release {
        version: version.into(),
        url: text(asset, "browser_download_url")?.into(),
        sha256: text(asset, "digest")?.strip_prefix("sha256:")?.into(),
    };
    (found.url == address(version, &name) && is_digest(&found.sha256)).then_some(found)
}

fn address(version: &str, name: &str) -> String {
    format!("{DOWNLOADS}v{version}/{name}")
}

/// The file name of `release`, if it is something `pick` could have returned.
pub fn file_name(release: &Release, current: &str, kind: Kind, arch: &str) -> Option<String> {
    let newer = Version::parse(&release.version)? > Version::parse(current)?;
    let name = asset_name(&release.version, kind, arch)?;
    (newer && release.url == address(&release.version, &name) && is_digest(&release.sha256)).then_some(name)
}
