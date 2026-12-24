#!/bin/bash
# Makes the disk image the app's updater installs from.
#
#   glass/disk-image.sh <folder> <image.dmg>
#
# hdiutil can do it in one go, and does on most machines. On GitHub's it kept
# failing once the app had grown: the image has to be closed before it is
# packed, and whatever reads a new app there still has it open. So when that
# does not work, the folder is copied into an empty image, which is closed as
# patiently as it takes, and packed afterwards. (`hdiutil makehybrid` needs no
# closing, but the app on such an image fails the strict signature check, and
# every updater would turn it down.)
set -euo pipefail

folder="$1"
image="$2"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

free_megabytes() { df -m . | awk 'NR == 2 { print $4 }'; }

for attempt in 1 2 3; do
    if hdiutil create -volname "ZapFast" -srcfolder "$folder" -ov -format UDZO "$image" >"$work/log" 2>&1; then
        exit 0
    fi
    echo "hdiutil, attempt $attempt: $(grep -v deprecated "$work/log" | tail -1) ($(free_megabytes) MB free)" >&2
    sleep $((attempt * 3))
done

# A build machine's disk is small. What the release was compiled from is not
# needed any more once the app is put together.
if [ -n "${CI:-}" ] && [ "$(free_megabytes)" -lt 3000 ]; then
    echo "Making room: deleting what the release was compiled from" >&2
    rm -rf target/release/deps target/release/build
fi

echo "Copying into an empty image instead" >&2
size=$(($(du -sm "$folder" | cut -f1) + 40))
volume="$work/volume"
mkdir "$volume"
hdiutil create -size "${size}m" -fs HFS+ -volname "ZapFast" -type UDIF "$work/open.dmg" >/dev/null
hdiutil attach -nobrowse -noautoopen -mountpoint "$volume" "$work/open.dmg" >/dev/null
ditto "$folder" "$volume"
sync
closed=false
for wait in 2 4 8 15 30 60; do
    if hdiutil detach "$volume" >"$work/log" 2>&1; then
        closed=true
        break
    fi
    echo "Still open: $(grep -v deprecated "$work/log" | tail -1)" >&2
    sleep "$wait"
done
# Everything is written; whoever still reads it has had two minutes.
$closed || hdiutil detach -force "$volume" >/dev/null
hdiutil convert "$work/open.dmg" -format UDZO -ov -o "$image" >/dev/null

# What the updater will check too.
mkdir "$work/check"
hdiutil attach -nobrowse -readonly -mountpoint "$work/check" "$image" >/dev/null
checked=0
codesign --verify --deep --strict "$work/check"/*.app || checked=$?
hdiutil detach "$work/check" >/dev/null || hdiutil detach -force "$work/check" >/dev/null
exit "$checked"
