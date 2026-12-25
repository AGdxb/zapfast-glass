#!/bin/bash
# Builds this version and installs it on this Mac, in place of the ZapFast in
# /Applications. Your chats and settings are not part of the app and stay.
#
#   glass/install.sh            build what is checked out, and install it
#   glass/install.sh --update   first take in the newest ZapFast release
set -euo pipefail

cd "$(dirname "$0")/.."
installed="/Applications/ZapFast.app"

if [ "${1:-}" = "--update" ]; then
    glass/sync-upstream.sh
fi

glass/build.sh
version="$(glass/version.sh)"

echo "Installing"
osascript -e 'tell application id "me.paolino.fastsapp" to quit' >/dev/null 2>&1 || true
for _ in $(seq 1 15); do
    pgrep -f "ZapFast.app/Contents/MacOS/zapfast" >/dev/null || break
    sleep 1
done
if pgrep -f "ZapFast.app/Contents/MacOS/zapfast" >/dev/null; then
    echo "ZapFast is still running; quit it and try again" >&2
    exit 1
fi
rm -rf "$installed"
ditto dist/app/ZapFast.app "$installed"
open "$installed"
echo "Installed ZapFast $version"
