#!/bin/bash
# Builds this version and installs it on this Mac, in place of the ZapFast Glass in
# /Applications. Your chats and settings are not part of the app and stay.
#
#   glass/install.sh            build what is checked out, and install it
#   glass/install.sh --update   first take in the newest ZapFast release
#
# The app it replaces is kept as ~/development/zapfast-glass-previous.app.
set -euo pipefail

cd "$(dirname "$0")/.."
installed="/Applications/ZapFast Glass.app"
previous="$HOME/development/zapfast-glass-previous.app"

if [ "${1:-}" = "--update" ]; then
    glass/sync-upstream.sh
fi

glass/build.sh
version="$(glass/version.sh)"

echo "Installing"
osascript -e 'tell application id "com.agdxb.zapfast-glass" to quit' >/dev/null 2>&1 || true
for _ in $(seq 1 15); do
    pgrep -f "$installed/Contents/MacOS/zapfast" >/dev/null || break
    sleep 1
done
if [ -d "$installed" ]; then
    mkdir -p "$(dirname "$previous")"
    rm -rf "$previous"
    mv "$installed" "$previous"
fi
ditto dist/app/ZapFast.app "$installed"
open "$installed"
echo "Installed ZapFast Glass $version. The app it replaced is at $previous"
