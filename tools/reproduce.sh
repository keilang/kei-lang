#!/bin/sh
# Builds the release archive a second time and checks it is the same, byte
# for byte (roadmap R4, ADR 0074).
#
#     sh tools/reproduce.sh TARGET VERSION DIST
#
# DIST holds kei-VERSION-TARGET.tar.gz and .spdx.json from a first build
# (tools/bootstrap.sh, then tools/package.py). The second build starts from a
# fresh checkout of the same commit in another folder, with another umask and
# another TMPDIR, and builds kei from the seed and packages it again. Downloads
# come from KEI_PACKAGE_CACHE when the first build kept them there.
set -eu

[ $# -eq 3 ] || { echo "usage: reproduce.sh TARGET VERSION DIST" >&2; exit 2; }
target=$1
version=$2
dist=$(cd "$3" && pwd)
root=$(cd "$(dirname "$0")/.." && pwd)
name="kei-$version-$target"

work=$(mktemp -d)
cleanup() {
    git -C "$root" worktree remove --force "$work/src" 2> /dev/null || true
    rm -rf "$work"
}
trap cleanup EXIT
git -C "$root" worktree add --quiet --detach "$work/src" HEAD
mkdir "$work/tmp"

SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH:-$(git -C "$root" log -1 --format=%ct)}
export SOURCE_DATE_EPOCH
(
    cd "$work/src"
    umask 077
    export TMPDIR="$work/tmp"
    sh tools/bootstrap.sh "$work/kei"
    python3 tools/package.py "$target" "$version" "$work/kei" "$work/dist"
)

status=0
for f in "$name.tar.gz" "$name.spdx.json"; do
    if cmp -s "$dist/$f" "$work/dist/$f"; then
        echo "reproduce: $f is the same"
    else
        echo "reproduce: $f differs between the two builds" >&2
        status=1
    fi
done
if [ $status -ne 0 ]; then
    mkdir -p "$dist/second"
    cp "$work/dist/$name.tar.gz" "$work/dist/$name.spdx.json" "$dist/second/"
    echo "reproduce: the second build is in $dist/second" >&2
fi
exit $status
