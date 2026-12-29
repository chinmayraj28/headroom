#!/bin/bash
# Photographs every look of dist/Headroom.app, with demo data.
#
#   scripts/screenshots.sh [folder]    (default: dist/screenshots)
#
# The terminal needs Screen Recording permission.
set -euo pipefail
cd "$(dirname "$0")/.."

out=${1:-dist/screenshots}
app=dist/Headroom.app/Contents/MacOS/Headroom
mkdir -p "$out"
work=$(mktemp -d)
pid=
trap '[ -z "$pid" ] || kill "$pid" 2>/dev/null || true; rm -rf "$work"' EXIT

# Prints the number of the first window a process has on screen at a given level.
cat > "$work/window.swift" <<'SWIFT'
import CoreGraphics
let pid = Int(CommandLine.arguments[1])
let level = Int(CommandLine.arguments[2])
let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
for w in windows where w["kCGWindowOwnerPID"] as? Int == pid && w["kCGWindowLayer"] as? Int == level {
    print(w["kCGWindowNumber"] as! Int)
    break
}
SWIFT
swiftc -o "$work/window" "$work/window.swift"

# shoot NAME LEVEL OPTION...
shoot() {
    local name=$1 level=$2 id
    shift 2
    "$app" --demo "$@" &
    pid=$!
    # Long enough for the graphs to have something to show.
    sleep 8
    id=$("$work/window" "$pid" "$level")
    if [ -z "$id" ]; then
        echo "no window for $name" >&2
        exit 1
    fi
    screencapture -x -o -l"$id" "$out/$name.png"
    kill "$pid"
    wait "$pid" 2>/dev/null || true
    pid=
    echo "$out/$name.png"
}

# Ordinary windows are at level 0; the mini view sits with the pop-up menus.
for look in signal dial map; do
    shoot "$look-simple" 0 --look "$look"
    shoot "$look-advanced" 0 --look "$look" --advanced
    shoot "$look-mini" 101 --look "$look" --mini
done
