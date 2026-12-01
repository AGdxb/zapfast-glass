#!/bin/bash
# Builds this version for release, into dist/:
#
#   zapfast-v<version>-macos-arm64.dmg   what the app's own updater installs
#   ZapFast-v<version>-macos-arm64.zip   the same app, to download by hand
#   checksums.txt, checksums.txt.sig     what the updater checks them against
#
# The version (see glass/version.sh) is written into Cargo.toml and
# Cargo.lock for the build only, and taken out again afterwards.
#
# checksums.txt is signed with the Ed25519 key whose public half is
# glass/update-public-key.hex, which every copy of the app carries: the
# updater installs nothing that key did not sign. The key is read from
# $GLASS_SIGNING_KEY (the PEM text, as the GitHub workflow passes it) or
# from ~/.config/zapfast-glass/update-signing-key.pem. Without either the
# build is left unsigned, which is fine for installing it by hand.
set -euo pipefail

cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:$PATH"

version="$(glass/version.sh)"
upstream="$(glass/version.sh --upstream)"

if [ -n "$(git status --porcelain --untracked-files=no -- Cargo.toml Cargo.lock)" ]; then
    echo "Cargo.toml or Cargo.lock has changes that are not committed." >&2
    exit 1
fi

restore() { git checkout -q -- Cargo.toml Cargo.lock; }
trap restore EXIT
perl -0pi -e 's/^(version = ")\Q'"$upstream"'\E(")/${1}'"$version"'$2/m' Cargo.toml
perl -0pi -e 's/(name = "zapfast"\nversion = ")\Q'"$upstream"'\E(")/${1}'"$version"'$2/' Cargo.lock
grep -q "^version = \"$version\"" Cargo.toml
if ! grep -A1 '^name = "zapfast"$' Cargo.lock | grep -q "version = \"$version\""; then
    echo "Could not write the version into Cargo.lock." >&2
    exit 1
fi

echo "Building ZapFast $version (ZapFast $upstream, glass build $(tr -d '[:space:]' < glass/REV))"
# WhatsApp is still told the version of the ZapFast release underneath.
GLASS_UPSTREAM_VERSION="$upstream" cargo build --locked --release

rm -rf dist
mkdir -p dist/app dist/dmg
packaging/macos/bundle.sh target/release/zapfast dist/app/ZapFast.app "$version" >/dev/null
built="$(dist/app/ZapFast.app/Contents/MacOS/zapfast --version)"
if [ "$built" != "zapfast $version" ]; then
    echo "The app built says '$built', not 'zapfast $version'." >&2
    exit 1
fi

dmg="zapfast-v$version-macos-arm64.dmg"
zip="ZapFast-v$version-macos-arm64.zip"
ditto dist/app/ZapFast.app dist/dmg/ZapFast.app
ln -s /Applications dist/dmg/Applications
# hdiutil now and then finds the folder busy on a build machine; try again.
for attempt in 1 2 3 4; do
    if hdiutil create -quiet -volname "ZapFast" -srcfolder dist/dmg -ov -format UDZO "dist/$dmg"; then
        break
    fi
    if [ "$attempt" = 4 ]; then
        echo "Could not make the disk image." >&2
        exit 1
    fi
    sleep 5
done
ditto -c -k --sequesterRsrc --keepParent dist/app/ZapFast.app "dist/$zip"
rm -rf dist/dmg
(cd dist && shasum -a 256 "$dmg" "$zip" > checksums.txt)

# Sign the checksums, and prove the signature with the key the app carries.
openssl="$(brew --prefix openssl@3 2>/dev/null || true)/bin/openssl"
[ -x "$openssl" ] || openssl="$(command -v openssl)"
key="$(mktemp)"
trap 'rm -f "$key" "$key.pub"; restore' EXIT
if [ -n "${GLASS_SIGNING_KEY:-}" ]; then
    printf '%s\n' "$GLASS_SIGNING_KEY" > "$key"
elif [ -f "$HOME/.config/zapfast-glass/update-signing-key.pem" ]; then
    cat "$HOME/.config/zapfast-glass/update-signing-key.pem" > "$key"
fi
if [ -s "$key" ]; then
    "$openssl" pkey -in "$key" -pubout -out "$key.pub"
    carried="$(tr -d '[:space:]' < glass/update-public-key.hex)"
    ours="$("$openssl" pkey -pubin -in "$key.pub" -outform DER | tail -c 32 | xxd -p -c 64)"
    if [ "$carried" != "$ours" ]; then
        echo "The signing key is not the one the app carries (glass/update-public-key.hex)." >&2
        exit 1
    fi
    "$openssl" pkeyutl -sign -inkey "$key" -rawin -in dist/checksums.txt -out dist/checksums.txt.sig
    "$openssl" pkeyutl -verify -pubin -inkey "$key.pub" -rawin -in dist/checksums.txt \
        -sigfile dist/checksums.txt.sig >/dev/null
    [ "$(wc -c < dist/checksums.txt.sig | tr -d ' ')" = 64 ]
    echo "Signed dist/checksums.txt"
else
    echo "No signing key: dist/ is unsigned, and the app's updater will not install it."
fi

echo "Built dist/$dmg"
