use super::super::tests::{build_program, folder};
use super::*;
use std::fs;
use std::path::PathBuf;

fn run(command: &mut std::process::Command) {
    assert!(command.status().unwrap().success(), "{command:?}");
}

/// Headroom.app in `folder`, signed ad hoc like the real one.
fn build_app(folder: &Path, version: &str, id: &str) -> PathBuf {
    let app = folder.join(APP);
    fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
    fs::copy(build_program(folder, version), app.join("Contents/MacOS/Headroom")).unwrap();
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
    <key>CFBundleExecutable</key><string>Headroom</string>
    <key>CFBundleIdentifier</key><string>{id}</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>{version}</string>
</dict></plist>"#
    );
    fs::write(app.join("Contents/Info.plist"), plist).unwrap();
    run(tools::command("/usr/bin/codesign").args(["--force", "--sign", "-"]).arg(&app));
    app
}

fn zip(app: &Path, to: &Path) {
    run(tools::command("/usr/bin/ditto").args(["-c", "-k", "--keepParent"]).arg(app).arg(to));
}

/// A folder in `parent` for one of the apps.
fn within(parent: &Path, name: &str) -> PathBuf {
    let folder = parent.join(name);
    fs::create_dir(&folder).unwrap();
    folder
}

#[test]
fn unpack_verify_and_swap() {
    let folder = folder();
    let installed = build_app(&within(folder.path(), "home"), "0.2.0", ID);
    let download = folder.path().join("download.zip");
    zip(&build_app(&within(folder.path(), "new"), "0.3.0", ID), &download);

    let staged = Staged::beside(&installed);
    prepare(&download, &within(folder.path(), "work"), staged.path(), "0.3.0").unwrap();
    let old = files::beside(&installed, files::OLD);
    files::swap(&installed, staged.path(), &old).unwrap();
    verify(&installed, "0.3.0").unwrap();
    verify(&old, "0.2.0").unwrap();
    assert!(!staged.path().exists());
}

#[test]
fn wrong_apps_are_refused() {
    let folder = folder();
    let staged = Staged::beside(&folder.path().join("home.app"));
    let attempt = |name: &str, app: &Path, version: &str| {
        let work = within(folder.path(), &format!("work-{name}"));
        let download = work.join("download.zip");
        zip(app, &download);
        files::remove(staged.path());
        prepare(&download, &work, staged.path(), version)
    };

    let good = build_app(&within(folder.path(), "good"), "0.3.0", ID);
    attempt("good", &good, "0.3.0").unwrap();
    attempt("version", &good, "0.4.0").unwrap_err();
    let stranger = build_app(&within(folder.path(), "stranger"), "0.3.0", "org.example.other");
    attempt("stranger", &stranger, "0.3.0").unwrap_err();

    // Changed after it was signed.
    fs::write(good.join("Contents/Info.plist"), fs::read_to_string(good.join("Contents/Info.plist")).unwrap() + "\n")
        .unwrap();
    attempt("changed", &good, "0.3.0").unwrap_err();
    let renamed = folder.path().join("good/Other.app");
    fs::rename(&good, &renamed).unwrap();
    attempt("renamed", &renamed, "0.3.0").unwrap_err();
}

#[test]
fn places_that_cannot_be_updated() {
    let at = |path: &str| ready(&Installed { path: path.into(), kind: Kind::MacApp });
    assert_eq!(at("/private/var/folders/x/T/AppTranslocation/1234/d/Headroom.app"), Err(MOVE_ME.into()));
    assert_eq!(at("/Volumes/Headroom that is not there/Headroom.app"), Err(MOVE_ME.into()));
    assert!(at("/System/Headroom.app").is_err());
}

#[test]
fn entries() {
    assert!(only_the_app("Headroom.app/\nHeadroom.app/Contents/\nHeadroom.app/Contents/Info.plist\n"));
    assert!(only_the_app("Headroom.app/\n__MACOSX/\n__MACOSX/._Headroom.app\n__MACOSX/Headroom.app/._Contents\n"));
    for bad in ["", "Other.app/", "/Headroom.app/", "Headroom.app/../x", "../Headroom.app/", "__MACOSX/../x"] {
        assert!(!only_the_app(bad), "{bad}");
    }
}
