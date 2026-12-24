#!/bin/bash
# Publishes what is checked out, built on this Mac: no waiting for GitHub.
#
#   glass/publish.sh            test, build, sign, publish
#   glass/publish.sh --built    publish what glass/build.sh has just built
#
# Raise glass/REV and commit first. The release goes up before main does, so
# GitHub's own workflow, which starts with every push, finds the version
# published and stops within a minute. It stays for what this Mac cannot do
# while it sleeps: taking in new ZapFast releases by itself.
set -euo pipefail

cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:$PATH"

repository="$(tr -d '[:space:]' < glass/REPOSITORY)"
version="$(glass/version.sh)"
upstream="$(glass/version.sh --upstream)"
commit="$(git rev-parse HEAD)"
stop() {
    echo "$1" >&2
    exit 1
}

[ "$(git branch --show-current)" = main ] || stop "Publish from main."
[ -z "$(git status --porcelain)" ] || stop "There are changes that are not committed."
git fetch -q origin main
git merge-base --is-ancestor origin/main HEAD || stop "GitHub has commits this copy does not: git pull first."
if gh release view "v$version" -R "$repository" >/dev/null 2>&1; then
    stop "ZapFast $version is published already: raise glass/REV and commit."
fi

if [ "${1:-}" != "--built" ]; then
    CARGO_PROFILE_DEV_DEBUG=0 cargo test --locked --features demo --lib
    glass/build.sh
fi

# What goes up is this version, whole, signed, and of this commit or older
# only in what the app is not made of.
dmg="dist/zapfast-v$version-macos-arm64.dmg"
zip="dist/ZapFast-v$version-macos-arm64.zip"
for file in "$dmg" "$zip" dist/checksums.txt dist/checksums.txt.sig; do
    [ -s "$file" ] || stop "$file is missing: run without --built."
done
(cd dist && shasum -a 256 --check --quiet checksums.txt)
[ "$(dist/app/ZapFast.app/Contents/MacOS/zapfast --version)" = "zapfast $version" ] ||
    stop "dist/ holds another version: run without --built."
[ -z "$(find src assets build.rs Cargo.toml Cargo.lock -newer "$dmg" -type f -not -name Cargo.toml -not -name Cargo.lock | head -1)" ] ||
    stop "The source changed since dist/ was built: run without --built."

notes="$(mktemp)"
trap 'rm -f "$notes"' EXIT
cat > "$notes" <<NOTES
ZapFast $upstream with the glass look, build $(tr -d '[:space:]' < glass/REV).

**Already have it?** The app updates itself: it shows a notice when this version is ready, or look in Settings.

**New here?** Download \`ZapFast-v$version-macos-arm64.zip\` (Apple silicon Macs), unzip it, move ZapFast to Applications, then run this once in Terminal and open it:

\`\`\`sh
xattr -dr com.apple.quarantine /Applications/ZapFast.app
\`\`\`

What ZapFast $upstream itself brought: https://github.com/crmne/zapfast/releases/tag/v$upstream
NOTES

echo "Publishing ZapFast $version"
git push -q origin "$commit:refs/tags/v$version"
gh release create "v$version" -R "$repository" --verify-tag \
    --title "ZapFast $version" --notes-file "$notes" \
    "$dmg" "$zip" dist/checksums.txt dist/checksums.txt.sig
git push -q origin main
echo "Published. Every copy of the app finds it the next time it looks for updates."
