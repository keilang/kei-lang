#!/bin/sh
# Build the benchmarks (fully verified) and time them; sieve.c is a hand-written C reference.
set -e
cd "$(dirname "$0")/.."
KEI=${KEI:-./target/release/kei}
out=$(mktemp -d)
cc -O2 -o "$out/sieve_c" bench/sieve.c
for b in sieve records strings; do
    "$KEI" build "bench/$b.kei" -o "$out/$b" >/dev/null
done
t() { s=$(date +%s.%N); "$@" >/dev/null; e=$(date +%s.%N); echo "$e - $s" | bc; }
printf '%-10s %8s\n' bench seconds
for b in sieve records strings; do printf '%-10s %8.3f\n' "$b" "$(t "$out/$b")"; done
printf '%-10s %8.3f\n' sieve.c "$(t "$out/sieve_c")"
rm -rf "$out"
