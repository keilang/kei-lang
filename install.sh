#!/bin/sh
# Install kei, with the Z3 solver and the Zig C compiler it uses:
#
#   curl -fsSL https://raw.githubusercontent.com/keilang/kei-lang/main/install.sh | sh
#
# It downloads the release archive for this system from GitHub, checks its
# SHA-256, unpacks it into $KEI_INSTALL (default ~/.kei/install) and links
# the kei command into $KEI_BIN (default ~/.local/bin). Nothing else on the
# system changes, and running it again replaces the installation.
#
#   KEI_VERSION   a release tag such as v0.2.0 (default: the newest release)
#   KEI_ARCHIVE   install this archive instead of downloading one (its
#                 .sha256 file must sit beside it)
#
# Linux (x86_64, arm64; glibc) and macOS (arm64, x86_64) are supported.
set -eu

repo="keilang/kei-lang"
install_dir="${KEI_INSTALL:-$HOME/.kei/install}"
bin_dir="${KEI_BIN:-$HOME/.local/bin}"

say() { printf 'kei install: %s\n' "$*" >&2; }
fail() { say "$*"; exit 1; }

fetch() { # URL FILE
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL --proto '=https' --tlsv1.2 -o "$2" "$1"
    elif command -v wget >/dev/null 2>&1; then
        wget -q --https-only -O "$2" "$1"
    else
        fail "needs curl or wget to download"
    fi
}

sha256() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d' ' -f1
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | cut -d' ' -f1
    else
        fail "needs sha256sum or shasum to check the download"
    fi
}

case "$(uname -s)" in
    Linux) os=unknown-linux-musl ;;
    Darwin) os=apple-darwin ;;
    *) fail "unsupported system $(uname -s): build from source (sh tools/bootstrap.sh)" ;;
esac
case "$(uname -m)" in
    x86_64 | amd64) arch=x86_64 ;;
    aarch64 | arm64) arch=aarch64 ;;
    *) fail "unsupported processor $(uname -m): build from source (sh tools/bootstrap.sh)" ;;
esac
target="$arch-$os"

# the download goes to $TMPDIR (or /tmp); the archive is unpacked beside the
# installation, which also needs the room for it and makes the final move a
# rename (a small tmpfs cannot hold the unpacked Zig)
tmp="$(mktemp -d "${TMPDIR:-/tmp}/kei-install.XXXXXX")"
mkdir -p "$(dirname "$install_dir")" "$bin_dir"
stage="$(mktemp -d "$(dirname "$install_dir")/.kei-install.XXXXXX")"
trap 'rm -rf "$tmp" "$stage"' EXIT

if [ -n "${KEI_ARCHIVE:-}" ]; then
    archive="$KEI_ARCHIVE"
    [ -f "$archive.sha256" ] || fail "no $archive.sha256 beside the archive"
    cp "$archive.sha256" "$tmp/archive.sha256"
else
    version="${KEI_VERSION:-}"
    if [ -z "$version" ]; then
        # The newest release (pre-releases included), from the releases
        # feed of github.com (not limited like the API), else from the API.
        if fetch "https://github.com/$repo/releases.atom" "$tmp/releases.atom" 2>/dev/null; then
            version="$(sed -n 's|.*/releases/tag/\([^"<]*\)".*|\1|p' "$tmp/releases.atom" | head -n 1)"
        fi
        if [ -z "$version" ] && fetch "https://api.github.com/repos/$repo/releases?per_page=1" "$tmp/releases.json" 2>/dev/null; then
            version="$(sed -n 's/.*"tag_name": *"\([^"]*\)".*/\1/p' "$tmp/releases.json" | head -n 1)"
        fi
        [ -n "$version" ] || fail "cannot find the newest release of $repo (GitHub may be limiting requests from this network); name the version instead, such as: KEI_VERSION=vX.Y.Z sh install.sh (the versions are at https://github.com/$repo/releases)"
    fi
    name="kei-$version-$target.tar.gz"
    say "downloading $name"
    fetch "https://github.com/$repo/releases/download/$version/$name" "$tmp/$name"
    fetch "https://github.com/$repo/releases/download/$version/$name.sha256" "$tmp/archive.sha256"
    archive="$tmp/$name"
fi

want="$(cut -d' ' -f1 "$tmp/archive.sha256")"
got="$(sha256 "$archive")"
[ "$want" = "$got" ] || fail "SHA-256 mismatch for $(basename "$archive"): expected $want, got $got"

# --no-same-owner: as root, tar would otherwise give the files the owner
# recorded in the archive, which fails in some containers
tar --no-same-owner -xzf "$archive" -C "$stage"
top="$(ls "$stage")"
[ -x "$stage/$top/bin/kei" ] || fail "the archive has no bin/kei"
case "$top" in
    *"-$target") ;;
    *) fail "the archive $top is not for this system ($target)" ;;
esac

rm -rf "$install_dir.new"
mv "$stage/$top" "$install_dir.new"
rm -rf "$install_dir"
mv "$install_dir.new" "$install_dir"
ln -sf "$install_dir/bin/kei" "$bin_dir/kei"

say "installed $("$install_dir/bin/kei" --version) in $install_dir"

# zig builds its C library the first time it compiles for a target, which
# takes from seconds to minutes: do it now rather than in the first `kei
# verify` or `kei build` (KEI_NO_WARM=1 skips it)
if [ -z "${KEI_NO_WARM:-}" ]; then
    say "preparing the C library for this system (only once; this can take a minute or two)"
    printf 'fn half(x: Int) -> Int\n    requires x >= 0\n{\n    return x / 2\n}\n\nfn main() {\n}\n' > "$tmp/warm.kei"
    "$install_dir/bin/kei" build "$tmp/warm.kei" -o "$tmp/warm" >/dev/null 2>&1 || true
    "$install_dir/bin/kei" test "$tmp/warm.kei" >/dev/null 2>&1 || true
fi
case ":$PATH:" in
    *":$bin_dir:"*) say "run: kei new hello && cd hello && kei run" ;;
    *) say "add $bin_dir to your PATH, for example: export PATH=\"$bin_dir:\$PATH\"" ;;
esac
