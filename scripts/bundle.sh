#!/bin/bash
# Builds dist/Headroom.app and a zip of it.
#
#   scripts/bundle.sh [--universal] [--dmg]
#
#   --universal  Apple silicon and Intel in one binary. Needs both targets:
#                rustup target add aarch64-apple-darwin x86_64-apple-darwin
#   --dmg        Also make a disk image. Needs Python 3 and a connection, for dmgbuild.
set -euo pipefail
cd "$(dirname "$0")/.."

universal=false
dmg=false
for arg in "$@"; do
    case "$arg" in
        --universal) universal=true ;;
        --dmg) dmg=true ;;
        *) sed -n '2,9s/^# \{0,1\}//p' "$0" >&2; exit 2 ;;
    esac
done

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
target_dir=${CARGO_TARGET_DIR:-target}
app=dist/Headroom.app
export MACOSX_DEPLOYMENT_TARGET=12.0

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

if $universal; then
    binaries=()
    for target in aarch64-apple-darwin x86_64-apple-darwin; do
        cargo build --release --locked --bin headroom --target "$target"
        binaries+=("$target_dir/$target/release/headroom")
    done
    lipo -create "${binaries[@]}" -output "$app/Contents/MacOS/Headroom"
else
    cargo build --release --locked --bin headroom
    cp "$target_dir/release/headroom" "$app/Contents/MacOS/Headroom"
fi
cp assets/AppIcon.icns "$app/Contents/Resources/"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key><string>en</string>
    <key>CFBundleDisplayName</key><string>Headroom</string>
    <key>CFBundleExecutable</key><string>Headroom</string>
    <key>CFBundleGetInfoString</key><string>See how much room your Mac has left. A tiny RAM, CPU and storage monitor for macOS with a menu bar mini view, live graphs and one-click quit. Written in Rust.</string>
    <key>CFBundleIconFile</key><string>AppIcon</string>
    <key>CFBundleIdentifier</key><string>app.headroom.mac</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
    <key>CFBundleName</key><string>Headroom</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.utilities</string>
    <key>LSMinimumSystemVersion</key><string>12.0</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSHumanReadableCopyright</key><string>Open source under the MIT License</string>
    <key>NSPrincipalClass</key><string>NSApplication</string>
    <key>NSDesktopFolderUsageDescription</key><string>Headroom adds up how much space this folder takes.</string>
    <key>NSDocumentsFolderUsageDescription</key><string>Headroom adds up how much space this folder takes.</string>
    <key>NSDownloadsFolderUsageDescription</key><string>Headroom adds up how much space this folder takes.</string>
</dict>
</plist>
PLIST
plutil -lint -s "$app/Contents/Info.plist"

# Ad-hoc: enough to run, not enough for Gatekeeper to trust a download.
codesign --force --sign - "$app"
codesign --verify --strict "$app"

zip="dist/Headroom-$version.zip"
rm -f "$zip"
ditto -c -k --keepParent "$app" "$zip"
echo "$app"
echo "$zip"

if $dmg; then
    image="dist/Headroom-$version.dmg"
    # dmgbuild lays the window out without having to drive Finder.
    tools=$(mktemp -d)
    trap 'rm -rf "$tools"' EXIT
    python3 -m venv "$tools"
    "$tools/bin/pip" install --quiet dmgbuild==2.0.0
    rm -f "$image"
    "$tools/bin/dmgbuild" -s scripts/dmg.py -D app="$app" Headroom "$image" >/dev/null
    echo "$image"
fi
