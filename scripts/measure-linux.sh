#!/bin/bash
# Runs a Headroom binary for a few seconds and prints the memory it holds, as
# Markdown. Fails if it does not stay running. Needs a display; on a machine
# without one:
#
#   xvfb-run -a scripts/measure-linux.sh [binary]   (default: target/release/headroom)
set -euo pipefail
cd "$(dirname "$0")/.."

binary=${1:-${CARGO_TARGET_DIR:-target}/release/headroom}
pid=
trap '[ -z "$pid" ] || kill "$pid" 2>/dev/null || true' EXIT

"$binary" >&2 &
pid=$!
sleep 10
if ! kill -0 "$pid" 2>/dev/null; then
    status=0
    wait "$pid" || status=$?
    pid=
    echo "$binary stopped on its own with status $status" >&2
    exit 1
fi

# megabytes FILE FIELD: one figure from /proc, in MB.
megabytes() {
    awk -v field="$2:" '$1 == field { printf "%.1f MB", $2 / 1024 }' "/proc/$pid/$1"
}

echo "| Live data, window open | Memory |"
echo "| --- | --- |"
echo "| Resident size | $(megabytes status VmRSS) |"
echo "| Proportional share (PSS) | $(megabytes smaps_rollup Pss) |"
echo "| Private | $(megabytes status RssAnon) |"
