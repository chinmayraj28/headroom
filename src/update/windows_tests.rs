use super::super::tests::{build_program, folder};
use super::*;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

/// A zip with Headroom.exe in it, made by the tar that comes with Windows.
fn zip(folder: &Path, program: &Path) -> PathBuf {
    let inside = folder.join("zip");
    fs::create_dir_all(&inside).unwrap();
    fs::copy(program, inside.join("Headroom.exe")).unwrap();
    let file = folder.join("download.zip");
    let mut tar = tools::command(fetch::system32("tar.exe"));
    tar.args(["-a", "-cf"]).arg(&file).arg("-C").arg(&inside).arg("Headroom.exe");
    assert!(tar.status().unwrap().success());
    file
}

fn version_of(program: &Path) -> String {
    tools::output(tools::command(program).arg("--version"), Duration::from_secs(10)).unwrap().trim().into()
}

#[test]
fn unpack_swap_and_start() {
    let folder = folder();
    let home = folder.path().join("home");
    fs::create_dir(&home).unwrap();
    let path = home.join("Headroom.exe");
    fs::copy(build_program(folder.path(), "0.2.0"), &path).unwrap();
    let installed = Installed { path: path.clone(), kind: Kind::WindowsExe };
    ready(&installed).unwrap();

    let download = zip(folder.path(), &build_program(folder.path(), "0.3.0"));
    let args = ["--background", r#"a "quoted" \ word"#];
    replace(&installed, &download, folder.path(), "0.3.0", &args).unwrap();
    assert_eq!(version_of(&path), "headroom 0.3.0");
    assert_eq!(version_of(&files::beside(&path, files::OLD)), "headroom 0.2.0");
    assert!(!files::beside(&path, files::NEW).exists());

    let started = path.with_extension("args");
    let end = Instant::now() + Duration::from_secs(20);
    while !started.exists() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(fs::read_to_string(started).unwrap(), args.join("\n"));
}

#[test]
fn bad_downloads_change_nothing() {
    let folder = folder();
    let path = folder.path().join("Headroom.exe");
    fs::copy(build_program(folder.path(), "0.2.0"), &path).unwrap();
    let installed = Installed { path: path.clone(), kind: Kind::WindowsExe };
    let text = folder.path().join("text");
    fs::write(&text, "not a program").unwrap();
    let wrong = build_program(folder.path(), "0.2.9");
    for download in [text.clone(), zip(folder.path(), &text), zip(folder.path(), &wrong)] {
        assert!(replace(&installed, &download, folder.path(), "0.3.0", &[]).is_err());
        assert_eq!(version_of(&path), "headroom 0.2.0");
        assert!(!files::beside(&path, files::NEW).exists());
    }
}
