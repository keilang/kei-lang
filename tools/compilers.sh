#!/bin/sh
# Builds kei from the seed with gcc, clang and zig cc, and has each of the
# three write the seed again: all have to write compiler/seed/keifront.c, byte
# for byte (roadmap R7, ADR 0128). A C compiler that changes what kei does, by
# mistake or on purpose, would have to change it in the same way as the two
# others. The seed must be that of the sources (the job seed of ci.yml).
#
#     sh tools/compilers.sh [CC...]
#
# CC is a C compiler with its first arguments, as in KEI_CC; the default is
# "gcc -static" clang "zig cc". They run one after the other, each in as many
# processes as tools/bootstrap.sh starts.
set -eu

cd "$(dirname "$0")/.."
[ $# -gt 0 ] || set -- "gcc -static" clang "zig cc"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
status=0
for cc; do
    KEI_CC=$cc sh tools/bootstrap.sh "$work/kei"
    "$work/kei" __seed > "$work/seed.c"
    if cmp "$work/seed.c" compiler/seed/keifront.c; then
        echo "$cc: the same seed ($($cc --version | head -n 1))"
    else
        echo "$cc: another seed" >&2
        status=1
    fi
done
exit $status
