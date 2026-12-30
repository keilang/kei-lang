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

# cc ARG...: the C compiler for the target
cc() {
    if [ -n "${KEI_CC:-}" ]; then
        # shellcheck disable=SC2086
        $KEI_CC ${target:+-target "$target"} "$@"
    elif command -v zig > /dev/null; then
        if [ -n "$target" ]; then
            zig cc -target "$target" "$@"
        elif [ "$os" = Linux ]; then
            zig cc -target native-linux-musl -mcpu=baseline "$@"
        else
            zig cc -mcpu=baseline "$@"
        fi
    elif [ -n "$target" ]; then
        echo "bootstrap: a target needs zig" >&2
        exit 1
    elif [ "$os" = Linux ]; then
        command cc -static "$@"
    else
        command cc "$@"
    fi
}

# compile C OUT: the flags of `kei build` for keifront: OS threads for its
# tasks (KEI_NO_FIBERS: they block in calls to child processes and standard
# input), no unused sections. A C compiler takes a minute for the C of kei on
# one core, so it is compiled in four parts side by side (KEI_PARTS in
# runtime/core.c). They are always four, for kei must not depend on the
# machine that builds it. (An older seed does not come in parts: CI builds
# kei from the seed of the base branch with this script.)
compile() {
    # -s for the parts as well: zig would make debug information for them,
    # which takes a sixth of the time and is not in the kei that is linked
    set -- "$1" "$2" -O2 -s -DKEI_NO_FIBERS -std=gnu11 -fwrapv -ffp-contract=off -w -fno-asynchronous-unwind-tables -fno-unwind-tables
    [ -n "$darwin" ] || set -- "$@" -ffunction-sections -fdata-sections
    c=$1
    o=$2
    shift 2
    if [ -n "$darwin" ]; then unused=-Wl,-dead_strip; else unused=-Wl,--gc-sections; fi
    if ! grep -q '^#if KEI_CHUNK(' "$c"; then
        cc "$@" "$unused" -o "$o" "$c" -lm
        return
    fi
    pids=
    for part in 0 1 2 3; do
        cc "$@" -DKEI_PARTS=4 -DKEI_PART=$part -c -o "$o.$part.o" "$c" &
        pids="$pids $!"
    done
    failed=
    for pid in $pids; do
        wait "$pid" || failed=1
    done
    [ -z "$failed" ] || exit 1
    # `floor` and others are in a file of their own in the C library of
    # compilers other than zig
    cc -O2 -s "$unused" -o "$o" "$o.0.o" "$o.1.o" "$o.2.o" "$o.3.o" -lm
}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$(dirname "$out")"
cd "$root"
seed=compiler/seed/keifront.c
compile "$seed" "$work/kei"
if [ -z "$target" ] && ! "$work/kei" __seed --check; then
    echo "bootstrap: the seed is older than compiler/; building from the C of the current sources" >&2
    "$work/kei" __seed > "$work/current.c"
    compile "$work/current.c" "$work/kei"
fi
# macOS's linker keeps local symbols despite -s
if [ -n "$darwin" ] && [ -z "$target" ] && command -v strip > /dev/null; then
    strip "$work/kei" 2> /dev/null || true
fi
mv "$work/kei" "$out"
echo "built $out"
