#!/bin/sh
# Builds kei from the seed, the C that keifront made of itself
# (compiler/seed/keifront.c), with nothing but a C compiler (roadmap R6e5,
# ADR 0072).
#
#     sh tools/bootstrap.sh [OUT [TARGET]]
#
# OUT defaults to target/kei. TARGET is a Zig target triple
# (x86_64-linux-musl, aarch64-macos, ...) and needs zig; without one the
# kei is for this machine. The C compiler is $KEI_CC, else zig (`zig cc`, a
# static musl binary on Linux), else cc. When the seed is older than the
# sources in compiler/, the kei built from it writes the C of the current
# sources and kei is built again from that (only without a TARGET).
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
out=${1:-$root/target/kei}
target=${2:-}
case "$out" in /*) ;; *) out="$PWD/$out" ;; esac

os=$(uname -s)
if [ -n "$target" ]; then
    case "$target" in *macos*|*darwin*) darwin=1 ;; *) darwin= ;; esac
else
    [ "$os" = Darwin ] && darwin=1 || darwin=
fi

# compile C OUT OPT...: the flags of `kei build` for keifront: OS threads for
# its tasks (KEI_NO_FIBERS: they block in calls to child processes and
# standard input), no unused sections
compile() {
    c=$1
    o=$2
    shift 2
    set -- "$@" -DKEI_NO_FIBERS -std=gnu11 -fwrapv -ffp-contract=off -w -fno-asynchronous-unwind-tables -fno-unwind-tables
    if [ -n "$darwin" ]; then
        set -- "$@" -Wl,-dead_strip
    else
        set -- "$@" -ffunction-sections -fdata-sections -Wl,--gc-sections
    fi
    if [ -n "${KEI_CC:-}" ]; then
        # shellcheck disable=SC2086
        $KEI_CC ${target:+-target "$target"} "$@" -o "$o" "$c"
    elif command -v zig > /dev/null; then
        if [ -n "$target" ]; then
            zig cc -target "$target" "$@" -o "$o" "$c"
        elif [ "$os" = Linux ]; then
            zig cc -target native-native-musl -mcpu=baseline "$@" -o "$o" "$c"
        else
            zig cc -mcpu=baseline "$@" -o "$o" "$c"
        fi
    elif [ -n "$target" ]; then
        echo "bootstrap: a target needs zig" >&2
        exit 1
    elif [ "$os" = Linux ]; then
        cc -static "$@" -o "$o" "$c"
    else
        cc "$@" -o "$o" "$c"
    fi
}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$(dirname "$out")"
cd "$root"
seed=compiler/seed/keifront.c
compile "$seed" "$work/kei" -O2 -s
if [ -z "$target" ] && ! "$work/kei" __seed --check; then
    echo "bootstrap: the seed is older than compiler/; building from the C of the current sources" >&2
    "$work/kei" __seed > "$work/current.c"
    compile "$work/current.c" "$work/kei" -O2 -s
fi
# macOS's linker keeps local symbols despite -s
if [ -n "$darwin" ] && [ -z "$target" ] && command -v strip > /dev/null; then
    strip "$work/kei" 2> /dev/null || true
fi
mv "$work/kei" "$out"
echo "built $out"
