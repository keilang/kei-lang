#!/bin/sh
# Install a release archive with install.sh into the current $HOME and use
# it as a new user would (roadmap D5). CI runs this in a bare container
# (Linux) or with a bare PATH (macOS), so the solver and the C compiler can
# come only from the archive.
#
#   sh tools/try-install.sh ARCHIVE REPO_DIR
set -eu
archive="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
repo="$(cd "$2" && pwd)"
work="$(mktemp -d)"
cp "$repo/examples/hello.kei" "$repo/examples/verified.kei" "$work/"
cd "$work"
# KEI_BIN stays set, as in a shell that exports it: kei must not take the
# directory for a program and miss the tools of the archive.
KEI_BIN="$HOME/bin"
export KEI_BIN
KEI_ARCHIVE="$archive" sh "$repo/install.sh"
PATH="$KEI_BIN:$PATH"
export PATH
out="$(kei run hello.kei)"
if [ "$out" != "hello, kei" ]; then
    echo "try-install: kei run printed: $out" >&2
    exit 1
fi
kei verify verified.kei
echo "try-install: ok"
