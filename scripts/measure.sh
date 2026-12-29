#!/bin/bash
# Runs dist/Headroom.app on live data and prints what it costs, as Markdown.
#
#   scripts/measure.sh
set -euo pipefail
cd "$(dirname "$0")/.."

dist/Headroom.app/Contents/MacOS/Headroom &
pid=$!
trap 'kill "$pid" 2>/dev/null || true' EXIT

# CPU time used so far, in seconds.
cpu_time() {
    ps -o time= -p "$pid" | awk -F: '{ s = 0; for (i = 1; i <= NF; i++) s = s * 60 + $i; print s }'
}

sleep 10
before=$(cpu_time)
sleep 20
after=$(cpu_time)

echo "| Window open, live data | |"
echo "| --- | --- |"
# Footprint is what Activity Monitor calls "Memory".
footprint=$(footprint -p "$pid" 2>/dev/null | sed -n 's/.*Footprint: \([0-9.]* [KMG]B\).*/\1/p' | head -n 1)
echo "| Memory footprint | ${footprint:-unknown} |"
echo "| Resident size | $(ps -o rss= -p "$pid" | awk '{ printf "%.1f MB", $1 / 1024 }') |"
echo "| CPU over 20 s | $(echo "$before $after" | awk '{ printf "%.1f%% of one core", ($2 - $1) * 5 }') |"
