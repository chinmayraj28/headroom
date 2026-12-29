#!/bin/bash
# Builds Headroom for this machine's processor and packages it three ways.
#
#   scripts/package-linux.sh
#
# Produces, in dist/:
#   headroom-V-linux-ARCH.tar.gz     the program, its licence and menu files
#   headroom_V_DEBARCH.deb           for Debian, Ubuntu and their relatives
#   Headroom-V-linux-ARCH.AppImage   one file that runs on most distributions
#
# Needs Rust, dpkg-deb, objdump and curl. Build on the oldest system you mean to
# support: the program will not run with an older C library than it was built on.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 022

# Pinned, so a changed download is noticed rather than run.
appimagetool_version=1.9.1
runtime_version=20251108
case "$(uname -m)" in
    x86_64)
        arch=x86_64
        debarch=amd64
        appimagetool_sha256=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
        runtime_sha256=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
        ;;
    aarch64 | arm64)
        arch=aarch64
        debarch=arm64
        appimagetool_sha256=f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158
        runtime_sha256=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444
        ;;
    *)
        echo "unsupported processor: $(uname -m)" >&2
        exit 1
        ;;
esac

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
target_dir=${CARGO_TARGET_DIR:-target}
id=io.github.chinmayraj28.headroom

cargo build --release --locked --bin headroom
binary=$target_dir/release/headroom

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p dist

# share DIRECTORY: the menu entry, icons and description, under DIRECTORY/share.
share() {
    install -Dm644 packaging/linux/headroom.desktop "$1/share/applications/headroom.desktop"
    install -Dm644 "packaging/linux/$id.metainfo.xml" "$1/share/metainfo/$id.metainfo.xml"
    local icon
    for icon in packaging/linux/icons/hicolor/*/apps/*; do
        install -Dm644 "$icon" "$1/share/icons/${icon#packaging/linux/icons/}"
    done
}

# fetch URL SHA256 FILE: download once, and refuse anything unexpected.
fetch() {
    if ! echo "$2  $3" | sha256sum --check --status 2>/dev/null; then
        mkdir -p "$(dirname "$3")"
        curl --fail --silent --show-error --location --retry 3 --output "$3" "$1"
        if ! echo "$2  $3" | sha256sum --check --status; then
            echo "wrong checksum for $1" >&2
            rm -f "$3"
            exit 1
        fi
    fi
}

# --- tar.gz ---
tarball=dist/headroom-$version-linux-$arch.tar.gz
install -Dm755 "$binary" "$work/tar/headroom"
install -Dm644 LICENSE "$work/tar/LICENSE"
share "$work/tar"
tar --create --gzip --owner=0 --group=0 --numeric-owner --file "$tarball" --directory "$work/tar" \
    headroom LICENSE share

# --- deb ---
# The oldest C library that has every function the program asks for.
glibc=$(objdump -T "$binary" | grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -V | tail -n 1)
depends="libc6 (>= $glibc), libgcc-s1"
# Window system libraries are loaded while running, so ldd does not list them.
# Their names are in the program; depend on the ones it mentions.
for library in \
    libX11.so.6:libx11-6 \
    libX11-xcb.so.1:libx11-xcb1 \
    libxcb.so.1:libxcb1 \
    libXcursor.so.1:libxcursor1 \
    libXi.so.6:libxi6 \
    libXrandr.so.2:libxrandr2 \
    libxkbcommon.so.0:libxkbcommon0 \
    libxkbcommon-x11.so.0:libxkbcommon-x11-0 \
    libwayland-client.so.0:libwayland-client0 \
    libwayland-cursor.so.0:libwayland-cursor0; do
    soname=${library%%:*}
    if grep --quiet --text --fixed-strings "${soname%.so.*}.so" "$binary"; then
        depends+=", ${library#*:}"
    fi
done
# Anything linked the ordinary way, beyond the C library itself.
for soname in $(objdump -p "$binary" | awk '$1 == "NEEDED" { print $2 }'); do
    case "$soname" in
        libc.so.* | libm.so.* | libdl.so.* | libpthread.so.* | librt.so.* | libgcc_s.so.* | ld-linux*) continue ;;
    esac
    path=$(ldd "$binary" | awk -v name="$soname" '$1 == name { print $3 }')
    package=$(dpkg-query --search "*/$soname" 2>/dev/null | head -n 1 | cut -d: -f1) || true
    if [ -z "$package" ]; then
        echo "no package known for $soname ($path)" >&2
        exit 1
    fi
    case ", $depends," in
        *", $package,"*) ;;
        *) depends+=", $package" ;;
    esac
done

root=$work/deb
install -Dm755 "$binary" "$root/usr/bin/headroom"
install -Dm644 LICENSE "$root/usr/share/doc/headroom/copyright"
share "$root/usr"
mkdir -p "$root/DEBIAN"
# Used when present: curl or wget for updates, dbus-send for dark mode, rsvg-convert for
# app icons, xdg-open for folders.
cat > "$root/DEBIAN/control" <<CONTROL
Package: headroom
Version: $version
Section: utils
Priority: optional
Architecture: $debarch
Depends: $depends
Recommends: curl | wget, ca-certificates, dbus-bin | dbus, librsvg2-bin, xdg-utils
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Maintainer: Headroom <https://github.com/chinmayraj28/headroom/issues>
Homepage: https://github.com/chinmayraj28/headroom
Description: See how much room your computer has left
 A tiny memory, processor and storage monitor that shows which apps are using
 the most and lets you quit them.
CONTROL
deb=dist/headroom_${version}_$debarch.deb
dpkg-deb --root-owner-group -Zxz --build "$root" "$deb" >/dev/null

# --- AppImage ---
# No libraries are bundled: the window system ones it loads while running, such as
# libxkbcommon-x11, have to match the desktop, so they come from the host.
tools=$target_dir/appimage-tools
tool=$tools/appimagetool-$appimagetool_version-$arch.AppImage
runtime=$tools/runtime-$runtime_version-$arch
fetch "https://github.com/AppImage/appimagetool/releases/download/$appimagetool_version/appimagetool-$arch.AppImage" \
    "$appimagetool_sha256" "$tool"
# Given explicitly, or appimagetool downloads whatever runtime is newest.
fetch "https://github.com/AppImage/type2-runtime/releases/download/$runtime_version/runtime-$arch" \
    "$runtime_sha256" "$runtime"
chmod +x "$tool"

appdir=$work/Headroom.AppDir
install -Dm755 "$binary" "$appdir/usr/bin/headroom"
install -Dm644 LICENSE "$appdir/usr/share/doc/headroom/copyright"
share "$appdir/usr"
ln -s usr/bin/headroom "$appdir/AppRun"
cp packaging/linux/headroom.desktop "$appdir/"
cp packaging/linux/icons/hicolor/256x256/apps/headroom.png "$appdir/"
ln -s headroom.png "$appdir/.DirIcon"

appimage=dist/Headroom-$version-linux-$arch.AppImage
rm -f "$appimage"
# Extract-and-run: build machines often lack FUSE.
ARCH=$arch APPIMAGE_EXTRACT_AND_RUN=1 "$tool" --no-appstream --runtime-file "$runtime" "$appdir" "$appimage" >&2
chmod +x "$appimage"

printf '%s\n' "$tarball" "$deb" "$appimage"
