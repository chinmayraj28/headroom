#!/bin/bash
set -x
swiftc -o drive check/drive.swift || exit 1
n=0; snap() { n=$((n+1)); sleep 1; screencapture -x "out/$(printf %02d $n)-$1.png"; echo "== $1"; ./drive list $pid | grep -E "layer|front"; }
# Pretend to be older than the newest release, and live where people keep apps.
sed -i '' 's/^version = "0.2.0"/version = "0.1.0"/' Cargo.toml; sed -i '' '/^name = "headroom"$/{n;s/0.2.0/0.1.0/;}' Cargo.lock
scripts/bundle.sh 2>&1 | tail -3
rm -rf /Applications/Headroom.app; cp -R dist/Headroom.app /Applications/; defaults read /Applications/Headroom.app/Contents/Info CFBundleShortVersionString
open /Applications/Headroom.app; sleep 6; pid=$(pgrep -x Headroom); snap open
./drive item; sleep 2; ./drive hover $pid 101 100 210; ./drive hover $pid 101 120 214; snap mini; ./drive key 53; sleep 1
sleep 14; snap update-offered
./drive at $pid 0 -169 16; sleep 1; snap settings
./drive at $pid 0 -65 451; sleep 1; snap clicked-update
sleep 15; pid=$(pgrep -x Headroom); snap after-update
defaults read /Applications/Headroom.app/Contents/Info CFBundleShortVersionString; pgrep -lx Headroom; ls -la /Applications | grep -i headroom; ls -la ~/Library/Caches/Headroom; xattr -l /Applications/Headroom.app
pkill -x Headroom
