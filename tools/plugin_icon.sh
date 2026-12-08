#!/usr/bin/env bash
# Make the FM-1 Tether application's icon (macOS): draws it (tools/plugin_icon.swift) and packs
# every size into crates/fm1-plugin/wrap/FM-1-Tether.icns, which tools/build_plugin.sh puts in the app.
# The .icns is in the repository; run this only after changing the drawing.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
swift tools/plugin_icon.swift "$tmp/icon.png"
set=$tmp/FM-1-Tether.iconset
mkdir "$set"
for s in 16 32 128 256 512; do
  sips -z $s $s "$tmp/icon.png" --out "$set/icon_${s}x${s}.png" >/dev/null
  sips -z $((s * 2)) $((s * 2)) "$tmp/icon.png" --out "$set/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$set" -o crates/fm1-plugin/wrap/FM-1-Tether.icns
cp "$tmp/icon.png" "${1:-/dev/null}" 2>/dev/null || true
rm -rf "$tmp"
echo "wrote crates/fm1-plugin/wrap/FM-1-Tether.icns"
