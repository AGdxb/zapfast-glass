# Maintaining ZapFast Glass

This build is ZapFast plus a set of changes of its own. In the code each of them is marked with a comment that starts `Custom:`, so `grep -rn "Custom:" src` lists them all. This folder holds everything that keeps the build going.

| File | What it is |
| --- | --- |
| `REV` | The number of this build on top of the current ZapFast release, from 1. |
| `REPOSITORY` | `owner/name` of this repository on GitHub. The app's updater looks for releases there. |
| `update-public-key.hex` | The public half of the key that signs releases. Every copy of the app carries it. |
| `version.sh` | Prints the version: ZapFast `0.21.3`, build `1` is `0.21.301`. |
| `sync-upstream.sh` | Merges the newest ZapFast release into this build. |
| `build.sh` | Builds, bundles and signs a release into `dist/`. |
| `disk-image.sh` | Packs the app into the disk image the updater installs. |
| `publish.sh` | Tests, builds and publishes a release from this Mac. |
| `install.sh` | Builds and installs on this Mac. |

`Cargo.toml` always keeps ZapFast's own version, so a new release never conflicts over it. `build.sh` writes this build's version in for the length of the build and takes it out again. WhatsApp is still told ZapFast's version, as the original app tells it.

## What happens by itself

`.github/workflows/glass.yml` runs four times a day, on every push to `main`, and when started by hand from the Actions tab:

1. `sync-upstream.sh` looks for a ZapFast release newer than the one this build stands on. If there is one it merges it and sets `REV` back to 1.
2. If the resulting version has no release in this repository yet, it runs the tests, runs `build.sh`, pushes the merge to `main`, publishes the release, and then checks, with the app's own updater code, that an older copy would accept it.
3. Every copy of the app finds the release the next time it looks for updates.

If nothing is new, it stops after step 1, in under a minute.

To see that the whole thing still works without publishing anything: Actions > Glass build > Run workflow, with **Rehearse** ticked. It builds and signs as it would for a release and leaves the result as an artifact of the run.

GitHub switches scheduled workflows off in a repository that has seen no activity for 60 days, and sends an email when it does. Switch it back on in the Actions tab.

## Releasing a change of your own

Make the change, raise the number in `glass/REV` by one, commit both, and run `glass/publish.sh`. It tests, builds, signs and publishes from this Mac in a few minutes, and pushes `main`.

Pushing to `main` without it works too: the workflow then does the same on GitHub's machine, which takes the better part of an hour. Without a higher `REV` either publishes nothing, because that version already exists.

The speech engine behind **Transcribe** is C++ built with CMake: `brew install cmake` once. GitHub's Macs have it.

Before pushing:

```sh
cargo fmt --all
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked --features demo --lib
```

Most of ZapFast's tests run in its stock dark theme. This build's look lives in the Messages theme, so test what you change there.

To try it on this Mac first: `glass/install.sh`. The app it replaces is kept at `~/development/zapfast-previous.app`.

## When a ZapFast release does not merge

The workflow publishes nothing, opens an issue that names the files where ZapFast and this build changed the same lines, and fails once, which sends one email. While that issue is open its later runs pass with a warning, so close the issue only after the merge is pushed. To merge by hand:

```sh
git pull
glass/sync-upstream.sh --by-hand
```

That writes the conflicts into those files. In each one keep ZapFast's change and re-apply this build's on top of it; the `Custom:` comments say what each change is for. Then run the two commands it printed, and push:

```sh
cargo test --locked --features demo --lib
git add -A && git commit -F .git/GLASS_MERGE_MSG
git push
```

The push starts the workflow, which builds and publishes the new version.

Claude Code does this well: open this folder in it and ask it to take in the new ZapFast release and keep the glass look.

## The signing key

The app installs an update only if the release's `checksums.txt` was signed with the private half of `update-public-key.hex`. That key exists in two places:

- on the Mac it was made on, at `~/.config/zapfast-glass/update-signing-key.pem`;
- in this repository's Actions secrets, as `GLASS_SIGNING_KEY`.

It is not in the repository, and must never be. Keep a copy of the file somewhere safe. Anyone who has it and can publish releases here can put an update on every copy of the app.

If it is lost, copies already installed can no longer update themselves: make a new key, put its public half here, and have everyone install the next version by hand once.

```sh
openssl=/opt/homebrew/opt/openssl@3/bin/openssl
$openssl genpkey -algorithm ed25519 -out ~/.config/zapfast-glass/update-signing-key.pem
$openssl pkey -in ~/.config/zapfast-glass/update-signing-key.pem -pubout -outform DER \
    | tail -c 32 | xxd -p -c 64 > glass/update-public-key.hex
gh secret set GLASS_SIGNING_KEY < ~/.config/zapfast-glass/update-signing-key.pem
```

## Your own copy of this repository

Fork it, put your `owner/name` in `glass/REPOSITORY`, make your own key as above, raise `REV`, and push. Your copies then update from your repository only.

## Building without any of this

```sh
cargo build --locked --release
packaging/macos/bundle.sh target/release/zapfast ZapFast.app "$(glass/version.sh --upstream)"
```
