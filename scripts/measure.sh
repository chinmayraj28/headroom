#!/bin/bash
# Runs dist/Headroom.app on live data and prints what it costs, as Markdown:
# once with the window open, once with only the menu bar item.
#
#   scripts/measure.sh
set -euo pipefail
cd "$(dirname "$0")/.."

pid=
trap '[ -z "$pid" ] || kill "$pid" 2>/dev/null || true' EXIT

# CPU time used so far, in seconds.
cpu_time() {
    ps -o time= -p "$pid" | awk -F: '{ s = 0; for (i = 1; i <= NF; i++) s = s * 60 + $i; print s }'
}

# measure TITLE [OPTION...]
measure() {
    local title=$1 before after footprint resident
    shift
    dist/Headroom.app/Contents/MacOS/Headroom "$@" >&2 &
    pid=$!
    sleep 10
    before=$(cpu_time)
    sleep 20
    after=$(cpu_time)
    # Footprint is what Activity Monitor calls "Memory".
    footprint=$(footprint -p "$pid" 2>/dev/null | sed -n 's/.*Footprint: \([0-9.]* [KMG]B\).*/\1/p' | head -n 1) || true
    resident=$(ps -o rss= -p "$pid" | awk '{ printf "%.1f MB", $1 / 1024 }')
    kill "$pid"
    wait "$pid" 2>/dev/null || true
    pid=
    echo "$before $after" | awk -v row="| $title | ${footprint:-unknown} | $resident |" \
        '{ printf "%s %.1f%% of one core |\n", row, ($2 - $1) * 5 }'
}

echo "| Live data | Memory footprint | Resident size | CPU over 20 s |"
echo "| --- | --- | --- | --- |"
measure "Window open"
measure "Menu bar only" --background
