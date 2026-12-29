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

# Prints the number of the first ordinary window a process has on screen.
cat > "$work/window.swift" <<'SWIFT'
import CoreGraphics
let pid = Int(CommandLine.arguments[1])
let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
for w in windows where w["kCGWindowOwnerPID"] as? Int == pid && w["kCGWindowLayer"] as? Int == 0 {
    print(w["kCGWindowNumber"] as! Int)
    break
}
SWIFT
swiftc -o "$work/window" "$work/window.swift"

for look in signal dial map; do
    for view in simple advanced; do
        options=(--demo --look "$look")
        [ "$view" = simple ] || options+=(--advanced)
        "$app" "${options[@]}" &
        pid=$!
        # Long enough for the graphs to have something to show.
        sleep 8
        id=$("$work/window" "$pid")
        if [ -z "$id" ]; then
            echo "no window for $look, $view" >&2
            exit 1
        fi
        screencapture -x -o -l"$id" "$out/$look-$view.png"
        kill "$pid"
        wait "$pid" 2>/dev/null || true
        pid=
        echo "$out/$look-$view.png"
    done
done
