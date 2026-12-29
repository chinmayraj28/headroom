use super::fetch::Limits;
use super::release::{Kind, Version, file_name, newer};
use super::*;
use std::fs;
use std::io::Write;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

/// GitHub's answer for a release with every download there is, less the parts nobody reads.
const ANSWER: &str = include_str!("fixture.json");

/// A folder for one test.
pub fn folder() -> WorkDir {
    WorkDir::new(&std::env::temp_dir().join("headroom-tests")).unwrap()
}

/// Build a program that prints `version` when asked, and otherwise writes its arguments
/// to a file beside itself. What replaces a running app has to be a real program.
pub fn build_program(folder: &Path, version: &str) -> PathBuf {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let name = format!("program{}", COUNT.fetch_add(1, Ordering::Relaxed));
    let source = folder.join(format!("{name}.rs"));
    let code = r#"fn main() {
        let args: Vec<String> = std::env::args().skip(1).collect();
        if args == ["--version"] {
            println!("headroom VERSION");
        } else {
            let to = std::env::current_exe().unwrap().with_extension("args");
            std::fs::write(to.with_extension("part"), args.join("\n")).unwrap();
            std::fs::rename(to.with_extension("part"), to).unwrap();
        }
    }"#;
    fs::write(&source, code.replace("VERSION", version)).unwrap();
    let program = folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    // The compiler beside the cargo that runs this test.
    let rustc = std::env::var_os("CARGO").map(|c| PathBuf::from(c).with_file_name("rustc"));
    let mut rustc = Command::new(rustc.unwrap_or_else(|| "rustc".into()));
    assert!(rustc.arg("-o").args([&program, &source]).status().unwrap().success());
    program
}

pub fn digest(bytes: &[u8]) -> String {
    fetch::hex(&hmac_sha256::Hash::hash(bytes))
}

fn version(text: &str) -> Version {
    Version::parse(text).unwrap()
}

fn found(answer: &str, current: &str, kind: Kind, arch: &str) -> Option<Release> {
    newer(answer, version(current), kind, arch).unwrap()
}

#[test]
fn versions() {
    assert!(version("0.10.0") > version("0.9.9"));
    assert!(version("1.0.0") > version("0.99.99"));
    assert!(version("0.2.1") > version("0.2.0"));
    assert_eq!(version("0.2.0"), version("0.2.0"));
    for bad in
        ["", "1", "1.2", "1.2.3.4", "v1.2.3", "1.2.3-beta", "1.2.+3", "01.2.3", "1..3", " 1.2.3", "1.2.4294967296"]
    {
        assert_eq!(Version::parse(bad), None, "{bad}");
    }
    assert!(Version::parse(CURRENT).is_some());
}

#[test]
fn right_download_for_everyone() {
    let expected = [
        (Kind::MacApp, "aarch64", "Headroom-0.3.0.zip"),
        (Kind::MacApp, "x86_64", "Headroom-0.3.0.zip"),
        (Kind::WindowsExe, "x86_64", "Headroom-0.3.0-windows-x64.zip"),
        (Kind::WindowsExe, "aarch64", "Headroom-0.3.0-windows-arm64.zip"),
        (Kind::AppImage, "x86_64", "Headroom-0.3.0-linux-x86_64.AppImage"),
        (Kind::AppImage, "aarch64", "Headroom-0.3.0-linux-aarch64.AppImage"),
        (Kind::LinuxProgram, "x86_64", "headroom-0.3.0-linux-x86_64.tar.gz"),
        (Kind::LinuxProgram, "aarch64", "headroom-0.3.0-linux-aarch64.tar.gz"),
    ];
    for (kind, arch, name) in expected {
        let release = found(ANSWER, "0.2.0", kind, arch).unwrap();
        assert_eq!(release.version, "0.3.0");
        assert_eq!(release.url, format!("https://github.com/chinmayraj28/headroom/releases/download/v0.3.0/{name}"));
        assert_eq!(release.sha256.len(), 64);
        assert_eq!(file_name(&release, "0.2.0", kind, arch).as_deref(), Some(name));
    }
    assert_eq!(found(ANSWER, "0.2.0", Kind::LinuxProgram, "riscv64"), None);
}

#[test]
fn only_what_is_newer() {
    let mac = |answer: &str, current| found(answer, current, Kind::MacApp, "aarch64");
    assert!(mac(ANSWER, "0.2.9").is_some());
    assert_eq!(mac(ANSWER, "0.3.0"), None);
    assert_eq!(mac(ANSWER, "0.10.0"), None);
    assert_eq!(mac(&ANSWER.replace(r#""draft": false"#, r#""draft": true"#), "0.2.0"), None);
    assert_eq!(mac(&ANSWER.replace(r#""prerelease": false"#, r#""prerelease": true"#), "0.2.0"), None);
    assert_eq!(mac(&ANSWER.replace(r#""tag_name": "v0.3.0""#, r#""tag_name": "v0.3.0-rc1""#), "0.2.0"), None);
    assert_eq!(mac(&ANSWER.replace(r#""tag_name": "v0.3.0""#, r#""tag_name": "nightly""#), "0.2.0"), None);
}

#[test]
fn nothing_unexpected_is_accepted() {
    let mac = |answer: &str| found(answer, "0.2.0", Kind::MacApp, "aarch64");
    let home = "https://github.com/chinmayraj28/headroom/releases/download/v0.3.0/";
    for elsewhere in [
        "http://github.com/chinmayraj28/headroom/releases/download/v0.3.0/",
        "https://github.com/someone/headroom/releases/download/v0.3.0/",
        "https://github.com.example.org/chinmayraj28/headroom/releases/download/v0.3.0/",
        "https://github.com/chinmayraj28/headroom/releases/download/v0.2.0/",
        "https://github.com/chinmayraj28/headroom/releases/download/v0.3.0/../",
    ] {
        assert_eq!(mac(&ANSWER.replace(home, elsewhere)), None, "{elsewhere}");
    }
    let right = "1111111111111111111111111111111111111111111111111111111111111111";
    assert!(ANSWER.contains(right));
    for digest in ["", "1111", &right.replace('1', "g"), &right.replace('1', "A")] {
        assert_eq!(mac(&ANSWER.replace(right, digest)), None, "{digest}");
    }
    assert_eq!(mac(&ANSWER.replace(&format!(r#""sha256:{right}""#), "null")), None);
    assert_eq!(mac(&ANSWER.replace(r#""size": 1831986"#, r#""size": 99999999999"#)), None);
    assert_eq!(mac(&ANSWER.replace(r#""state": "uploaded""#, r#""state": "starter""#)), None);

    assert_eq!(mac("[]"), None);
    assert_eq!(mac(r#"{"message": "Not Found"}"#), None);
    assert!(newer("<html>", version("0.2.0"), Kind::MacApp, "aarch64").is_err());
}

#[test]
fn install_checks_the_release_again() {
    let good = found(ANSWER, "0.2.0", Kind::MacApp, "aarch64").unwrap();
    let name = |release: &Release, current| file_name(release, current, Kind::MacApp, "aarch64");
    assert!(name(&good, "0.2.0").is_some());
    assert!(name(&good, "0.3.0").is_none());
    assert!(name(&Release { version: "0.4.0".into(), ..good.clone() }, "0.2.0").is_none());
    assert!(name(&Release { url: "https://example.org/Headroom-0.3.0.zip".into(), ..good.clone() }, "0.2.0").is_none());
    assert!(name(&Release { sha256: "1234".into(), ..good }, "0.2.0").is_none());
}

#[test]
fn checking() {
    let github = |url: &str, _: Limits, to: &mut dyn Write| {
        assert_eq!(url, LATEST);
        to.write_all(ANSWER.as_bytes()).map_err(|e| e.to_string())
    };
    let release = check_with(&github, "0.2.0", Kind::AppImage).unwrap();
    assert_eq!(release.map(|r| r.version).as_deref(), Some("0.3.0"));
    assert_eq!(check_with(&github, "0.3.0", Kind::AppImage), Ok(None));
    let offline = |_: &str, _: Limits, _: &mut dyn Write| Err("Offline.".to_string());
    assert_eq!(check_with(&offline, "0.2.0", Kind::AppImage), Err("Offline.".into()));
}

#[test]
fn downloads_are_checked() {
    let folder = folder();
    let site = |_: &str, _: Limits, to: &mut dyn Write| to.write_all(b"abc").map_err(|e| e.to_string());
    let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    assert_eq!(digest(b"abc"), abc);
    let to = folder.path().join("good");
    fetch::download(&site, "", abc, &to).unwrap();
    assert_eq!(fs::read(&to).unwrap(), b"abc");
    // Never over something that exists.
    assert!(fetch::download(&site, "", abc, &to).is_err());
    let wrong = abc.replace('b', "c");
    assert!(fetch::download(&site, "", &wrong, &folder.path().join("bad")).unwrap_err().contains("damaged"));
}

#[test]
fn copying_stops_at_the_limit() {
    let mut to = Vec::new();
    fetch::copy(&mut &[7; 100][..], 100, &mut to).unwrap();
    assert_eq!(to, [7; 100]);
    assert!(fetch::copy(&mut &[7; 101][..], 100, &mut Vec::new()).is_err());
    assert!(fetch::get("http://github.com/", fetch::ANSWER, &mut Vec::new()).is_err());
}

#[test]
fn swapping_and_going_back() {
    let folder = folder();
    let at = |name| folder.path().join(name);
    let (app, new, old) = (at("app"), at("new"), at("old"));
    for (path, text) in [(&app, "one"), (&new, "two"), (&old, "zero")] {
        fs::create_dir(path).unwrap();
        fs::write(path.join("text"), text).unwrap();
    }
    let text = |path: &Path| fs::read_to_string(path.join("text")).unwrap();
    files::swap(&app, &new, &old).unwrap();
    assert_eq!((text(&app).as_str(), text(&old).as_str()), ("two", "one"));
    assert!(!new.exists());
    // There is no "new" any more, so this fails half way.
    files::swap(&app, &new, &old).unwrap_err();
    assert_eq!(text(&app), "two");
    assert!(!old.exists());
}

#[test]
fn names_beside() {
    let dot = if cfg!(windows) { "" } else { "." };
    let name = |path: &str| files::beside(Path::new(path), files::OLD).file_name().unwrap().to_owned();
    assert_eq!(name("/a/Headroom.exe"), *format!("{dot}Headroom.old.exe"));
    assert_eq!(name("/a/Headroom.app"), *format!("{dot}Headroom.old.app"));
    assert_eq!(name("/a/headroom"), *format!("{dot}headroom.old"));
}

#[test]
fn work_folders() {
    let cache = folder();
    let work = WorkDir::new(cache.path()).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(work.path()).unwrap().permissions().mode() & 0o777, 0o700);
    }
    let kept = work.path().to_owned();
    files::remove_abandoned(cache.path());
    assert!(kept.exists());
    assert!(files::in_progress(cache.path()));
    drop(work);
    assert!(!kept.exists());
    assert!(!files::in_progress(cache.path()));
}

#[test]
fn programs() {
    let mut elf = vec![0; 64];
    elf[..6].copy_from_slice(b"\x7fELF\x02\x01");
    elf[16] = 3;
    elf[18] = 0x3e;
    assert!(program::is_elf(&elf, "x86_64"));
    assert!(!program::is_elf(&elf, "aarch64"));
    assert!(!program::is_app_image(&elf, "x86_64"));
    elf[8..11].copy_from_slice(b"AI\x02");
    assert!(program::is_app_image(&elf, "x86_64"));
    assert!(!program::is_elf(&elf[..17], "x86_64"));

    let mut exe = vec![0; 0x100];
    exe[..2].copy_from_slice(b"MZ");
    exe[0x3c] = 0x80;
    exe[0x80..0x86].copy_from_slice(b"PE\0\0\x64\xaa");
    exe[0x96] = 0x22;
    assert!(program::is_exe(&exe, "aarch64"));
    assert!(!program::is_exe(&exe, "x86_64"));
    exe[0x97] = 0x20;
    assert!(!program::is_exe(&exe, "aarch64"), "a library");
    exe[0x3c..0x40].fill(0xff);
    assert!(!program::is_exe(&exe, "aarch64"));
    assert!(!program::is_exe(b"MZ", "aarch64"));
}

#[test]
fn new_version_has_to_start() {
    let folder = folder();
    let program = build_program(folder.path(), "0.3.0");
    program::starts(&program, "0.3.0").unwrap();
    assert!(program::starts(&program, "0.4.0").is_err());
    assert!(program::starts(&folder.path().join("missing"), "0.3.0").is_err());
}

/// Asks the real GitHub: `cargo test --lib live -- --ignored`.
#[test]
#[ignore = "needs a connection"]
fn live() {
    let release = check_with(&fetch::get, "0.0.1", Kind::MacApp).unwrap().expect("a release");
    println!("{release:?}");
    let folder = folder();
    let to = folder.path().join("download");
    fetch::download(&fetch::get, &release.url, &release.sha256, &to).unwrap();
    assert_eq!(check_with(&fetch::get, "999.0.0", Kind::MacApp), Ok(None));
    assert!(fetch::get("https://github.com/chinmayraj28/headroom/nothing", fetch::ANSWER, &mut Vec::new()).is_err());
}
