#!/bin/bash
# Takes the newest ZapFast release into this build, keeping its own look.
#
#   glass/sync-upstream.sh                      the newest release of crmne/zapfast
#   glass/sync-upstream.sh v0.22.0              that release
#   glass/sync-upstream.sh --by-hand [v0.22.0]  when the two do not merge: leave
#                                               the conflicts in the files to fix
#
# Everything ZapFast changed between the release this build stands on and the
# new one is merged into the tree in one commit, three ways, so this build's
# own changes stay wherever the two do not touch the same lines. ZapFast's
# .github folder (its workflows, issue forms and so on) is left out: this
# repository's .github is its own, and a workflow may not push changes to
# workflow files anyway.
#
# Exit status: 0 when the new release is in (or there was none to take), 2
# when both changed the same lines somewhere and a person has to decide. Then
# nothing is changed and the files in question are listed, unless --by-hand
# asked for the conflicts to be written into them.
set -euo pipefail

cd "$(dirname "$0")/.."
upstream_url="https://github.com/crmne/zapfast.git"

by_hand=false
if [ "${1:-}" = "--by-hand" ]; then
    by_hand=true
    shift
fi

if [ -n "$(git status --porcelain --untracked-files=no)" ]; then
    echo "There are changes that are not committed; commit or stash them first." >&2
    exit 1
fi

# ZapFast's release tags, kept apart from this build's own v* tags.
git fetch --quiet --no-tags --force "$upstream_url" 'refs/tags/v*:refs/upstream/tags/v*'

base="v$(glass/version.sh --upstream)"
new="${1:-$(git for-each-ref --format='%(refname:lstrip=3)' 'refs/upstream/tags/v*' \
    | grep -E '^v[0-9]+\.[0-9]+\.[0-9]+$' | sort -V | tail -1)}"

if ! git rev-parse -q --verify "refs/upstream/tags/$new^{commit}" >/dev/null; then
    echo "ZapFast has no release $new." >&2
    exit 1
fi
if ! git rev-parse -q --verify "refs/upstream/tags/$base^{commit}" >/dev/null; then
    echo "The release this build stands on, $base, is not among ZapFast's releases." >&2
    exit 1
fi
if [ "$(printf '%s\n%s\n' "$base" "$new" | sort -V | tail -1)" = "$base" ]; then
    echo "Already on ZapFast ${base#v}; the newest release is ${new#v}."
    exit 0
fi

# A release's tree without ZapFast's own .github folder, as a commit.
scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT
plain() {
    GIT_INDEX_FILE="$scratch/index" git read-tree "refs/upstream/tags/$1^{tree}"
    GIT_INDEX_FILE="$scratch/index" git rm -r -q -f --cached --ignore-unmatch .github
    git commit-tree "$(GIT_INDEX_FILE="$scratch/index" git write-tree)" -m "ZapFast ${1#v}"
}
from="$(plain "$base")"
to="$(plain "$new")"
message="ZapFast ${new#v}

Everything ZapFast changed from ${base#v} to ${new#v}, merged into this
build: https://github.com/crmne/zapfast/releases/tag/$new"

echo "Taking in ZapFast ${new#v} (from ${base#v})"
if ! merged="$(git merge-tree --write-tree --name-only --merge-base="$from" HEAD "$to")"; then
    echo
    echo "ZapFast ${new#v} and this build changed the same lines in:"
    echo "$merged" | sed -n '2,/^$/p' | sed '/^$/d; s/^/  /'
    echo
    if ! $by_hand; then
        echo "Nothing was changed. To merge it by hand, see glass/MAINTAINING.md."
        exit 2
    fi
    git merge-recursive "$from" -- HEAD "$to" >/dev/null || true
    echo 1 > glass/REV
    printf '%s\n' "$message" > "$scratch/message"
    cp "$scratch/message" .git/GLASS_MERGE_MSG
    echo "The conflicts are marked in those files (<<<<<<< ======= >>>>>>>)."
    echo "Fix each one so that it keeps both ZapFast's change and this build's, then:"
    echo
    echo "  cargo test --locked --features demo --lib"
    echo "  git add -A && git commit -F .git/GLASS_MERGE_MSG"
    exit 2
fi
tree="$(echo "$merged" | head -1)"

git merge -q --ff-only "$(git commit-tree "$tree" -p HEAD -m "$message")"

# A new release starts this build's own count again.
echo 1 > glass/REV
if ! git diff --quiet -- glass/REV; then
    git commit -q -m "Glass build 1 on ZapFast ${new#v}" -- glass/REV
fi
echo "Now on ZapFast ${new#v}: version $(glass/version.sh)"
