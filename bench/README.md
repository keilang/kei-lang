# Benchmarks

These small programs exercise the generated code: array loops (`sieve`),
in-place updates on arrays of structs (`records`) and string building
(`strings`). Each benchmark is fully verified, so runtime checks are erased.
`ref/` contains hand-written C, Go, Rust and Zig equivalents for reference.

```bash
sh tools/bootstrap.sh             # target/kei
bench/bench.py                    # Kei only
bench/bench.py --refs             # with the C / Go / Rust / Zig references
bench/bench.py --base OLD_KEI     # compare with another kei; exit 1 on regression
bench/bench.py --verify           # also time `kei verify compiler/...`
```

Benchmarks are built with `KEI_CPU=native` (unless `KEI_CPU` is already set), so
they measure the generated code rather than the portable CPU level that
`kei build` targets by default ([ADR 0012](../docs/adr/0012-portable-cpu-by-default.md)).

Each benchmark reports median run time, binary size and build time
(`kei build`, which includes verification). Every implementation of a
benchmark must print the same output; any mismatch is reported as an error.

## Continuous benchmarks

The `Bench` workflow (`.github/workflows/bench.yml`) runs on every pull request
and every push to `main`. It builds `kei` at the base commit and at the new
commit, builds every benchmark with both, and runs the binaries interleaved on
the same runner so the comparison does not depend on runner speed. If the base
compiler cannot build a newly added benchmark (or verify `compiler/...`), base
comparison is skipped for that item rather than failing the job. All compared
timings are measured with `KEI_NO_CACHE=1`, so the verification and C caches
cannot hide a slower verifier or compiler; the warm-cache `kei verify` time is
reported separately for reference only. The job fails when the new compiler
regresses against the base by more than:

| metric | threshold |
|---|---|
| run time | +20% and +10 ms |
| binary size | +5% |
| build time, `kei verify compiler/...` | +50% and +1 s |

The Markdown table is shown in the job summary, and the JSON results are
uploaded as the `bench` artifact. Reference timings are measured for
comparison only and never fail the job (output mismatches still fail).

## Results

On a 4-core x86-64 Linux container (median of 3 runs):

| bench | Kei | C | Go | Rust | Zig | Kei binary (bytes) |
|---|---|---|---|---|---|---|
| sieve | 0.77 s | 0.76 s | 0.82 s | 0.76 s | 0.79 s | 8824 |
| records | 0.22 s | — | 0.33 s | 0.21 s | 0.21 s | 11776 |
| strings | 0.22 s | — | 1.39 s | 0.68 s | 0.77 s | 11440 |

On the same machine, `kei verify compiler/...` takes 24 s without the
verification cache, and 0.6 s when nothing has changed since the last run.
