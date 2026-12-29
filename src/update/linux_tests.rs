use super::super::fetch::Limits;
use super::super::tests::{build_program, digest, folder};
use super::super::{Release, install_with};
use super::*;
use std::env::consts::ARCH;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use std::time::Instant;

/// An installed 0.2.0 in a folder of its own, and a download of 0.3.0.
fn install(kind: Kind, download: &Path, installed: &Path, cache: &Path) -> Result<(), String> {
    let bytes = fs::read(download).unwrap();
    let name = match kind {
        Kind::AppImage => format!("Headroom-0.3.0-linux-{ARCH}.AppImage"),
        _ => format!("headroom-0.3.0-linux-{ARCH}.tar.gz"),
    };
    let url = format!("https://github.com/chinmayraj28/headroom/releases/download/v0.3.0/{name}");
    let release = Release { version: "0.3.0".into(), url: url.clone(), sha256: digest(&bytes) };
    let site = move |asked: &str, _: Limits, to: &mut dyn Write| {
        assert_eq!(asked, url);
        to.write_all(&bytes).map_err(|e| e.to_string())
    };
    let installed = Installed { path: installed.into(), kind };
    ready(&installed)?;
    install_with(&site, "0.2.0", &installed, cache, &release, &["--background", "it's; $(here)"])
}

fn tarball(folder: &Path, program: &Path, inside: &str) -> PathBuf {
    let root = folder.join("tar");
    let to = root.join(inside);
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    fs::copy(program, &to).unwrap();
    fs::write(root.join("README"), "Read me").unwrap();
    let file = folder.join("download.tar.gz");
    let top = inside.split('/').next().unwrap();
    assert!(
        Command::new("tar")
            .arg("-czf")
            .arg(&file)
            .arg("-C")
            .arg(&root)
            .args(["README", top])
            .status()
            .unwrap()
            .success()
    );
    file
}

fn version_of(program: &Path) -> String {
    tools::output(tools::command(program).arg("--version"), Duration::from_secs(10)).unwrap()
}

/// Everything in a folder, to see that nothing is left behind.
fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> =
        fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    names
}

#[test]
fn tarball_from_download_to_swap() {
    for inside in ["headroom", "headroom-0.3.0-linux/bin/headroom"] {
        let folder = folder();
        let (home, cache) = (folder.path().join("home"), folder.path().join("cache"));
        fs::create_dir(&home).unwrap();
        let installed = home.join("headroom");
        fs::copy(build_program(folder.path(), "0.2.0"), &installed).unwrap();
        fs::set_permissions(&installed, fs::Permissions::from_mode(0o750)).unwrap();

        let download = tarball(folder.path(), &build_program(folder.path(), "0.3.0"), inside);
        install(Kind::LinuxProgram, &download, &installed, &cache).unwrap();
        assert_eq!(version_of(&installed), "headroom 0.3.0\n");
        assert_eq!(fs::metadata(&installed).unwrap().permissions().mode() & 0o777, 0o750);
        assert_eq!(names(&home), ["headroom"]);
        assert!(names(&cache).is_empty());
    }
}

/// Stands in for an AppImage: a program with the mark.
fn app_image(folder: &Path, version: &str) -> PathBuf {
    let program = build_program(folder, version);
    let mut bytes = fs::read(&program).unwrap();
    bytes[8..11].copy_from_slice(b"AI\x02");
    fs::write(&program, bytes).unwrap();
    program
}

#[test]
fn app_image_from_download_to_swap() {
    let folder = folder();
    let home = folder.path().join("home");
    fs::create_dir(&home).unwrap();
    let installed = home.join("Headroom-0.2.0.AppImage");
    fs::copy(app_image(folder.path(), "0.2.0"), &installed).unwrap();
    let download = app_image(folder.path(), "0.3.0");
    install(Kind::AppImage, &download, &installed, &folder.path().join("cache")).unwrap();
    assert_eq!(version_of(&installed), "headroom 0.3.0\n");
    assert_eq!(names(&home), ["Headroom-0.2.0.AppImage"]);
}

#[test]
fn bad_downloads_change_nothing() {
    let folder = folder();
    let home = folder.path().join("home");
    fs::create_dir(&home).unwrap();
    let installed = home.join("headroom");
    fs::copy(build_program(folder.path(), "0.2.0"), &installed).unwrap();

    let text = folder.path().join("text");
    fs::write(&text, "not a tarball").unwrap();
    let other_version = build_program(folder.path(), "0.2.9");
    let not_a_program = tarball(folder.path(), &text, "headroom");
    let attempts = [
        (Kind::LinuxProgram, text.clone()),
        (Kind::LinuxProgram, not_a_program),
        // No AppImage mark.
        (Kind::AppImage, other_version.clone()),
    ];
    for (kind, download) in attempts {
        assert!(install(kind, &download, &installed, &folder.path().join("cache")).is_err());
    }
    let wrong = tarball(folder.path(), &other_version, "headroom");
    let problem = install(Kind::LinuxProgram, &wrong, &installed, &folder.path().join("cache")).unwrap_err();
    assert!(problem.contains("version"), "{problem}");

    assert_eq!(version_of(&installed), "headroom 0.2.0\n");
    assert_eq!(names(&home), ["headroom"]);
    assert!(names(&folder.path().join("cache")).is_empty());
}

#[test]
fn new_version_starts_after_the_old_one_ends() {
    let folder = folder();
    let installed = folder.path().join("headroom");
    fs::copy(build_program(folder.path(), "0.2.0"), &installed).unwrap();
    let download = tarball(folder.path(), &build_program(folder.path(), "0.3.0"), "headroom");

    let mut running = Command::new("sleep").arg("1").spawn().unwrap();
    let here = Installed { path: installed.clone(), kind: Kind::LinuxProgram };
    let args = ["--background", "it's; $(here)"];
    replace_after(running.id(), &here, &download, "0.3.0", &args).unwrap();
    let started = installed.with_extension("args");
    assert!(!started.exists());
    running.wait().unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    while !started.exists() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(fs::read_to_string(started).unwrap(), args.join("\n"));
}

#[test]
fn packages_are_left_alone() {
    let at = |path: &str| ready(&Installed { path: path.into(), kind: Kind::LinuxProgram });
    assert!(at("/usr/bin/headroom").unwrap_err().contains("package"));
    assert!(at("/opt/headroom/headroom").unwrap_err().contains("package"));
    assert!(at("/proc/headroom").unwrap_err().contains("folder"));
}

#[test]
fn app_image_that_is_ours() {
    let own =
        |program: &str| own_app_image("/home/me/H.AppImage".into(), Path::new("/tmp/.mount_H"), Path::new(program));
    assert_eq!(own("/tmp/.mount_H/usr/bin/headroom"), Some("/home/me/H.AppImage".into()));
    // Started from a terminal that is an AppImage itself.
    assert_eq!(own("/home/me/bin/headroom"), None);
}

#[test]
fn finding_the_program() {
    assert_eq!(program_in("headroom\n"), Some("headroom"));
    assert_eq!(program_in("./\n./README\n./headroom\n"), Some("./headroom"));
    assert_eq!(program_in("headroom/\nheadroom/headroom\n"), Some("headroom/headroom"));
    assert_eq!(program_in("headroom/\n-x/headroom\nheadroom.png\n"), None);
}
