#!/bin/bash
# Prints the version of this build.
#
# Cargo.toml keeps the version of the ZapFast release this build stands on,
# untouched, so taking in a new release never conflicts over it. glass/REV
# counts this build's own releases on top of that one, from 1. The two fold
# into one ordinary version number the app's updater can compare:
#
#   ZapFast 0.21.3, glass build 4  ->  0.21.304
#   ZapFast 0.22.0, glass build 1  ->  0.22.1
#
# It only ever grows: a new ZapFast release raises the number before the
# last two digits, and a new build of the same release raises those.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
upstream="$(git -C "$root" show HEAD:Cargo.toml | grep -m1 '^version = ' | cut -d'"' -f2)"
rev="$(tr -d '[:space:]' < "$root/glass/REV")"

if ! [[ "$upstream" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    echo "Cargo.toml's version, $upstream, is not a plain release" >&2
    exit 1
fi
if ! [[ "$rev" =~ ^[0-9]+$ ]] || [ "$rev" -lt 1 ] || [ "$rev" -gt 99 ]; then
    echo "glass/REV must be a number from 1 to 99, not '$rev'" >&2
    exit 1
fi

IFS=. read -r major minor patch <<< "$upstream"
if [ "${1:-}" = "--upstream" ]; then
    echo "$upstream"
else
    echo "$major.$minor.$((patch * 100 + rev))"
fi
