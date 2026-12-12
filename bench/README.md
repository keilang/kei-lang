# Benchmarks

Small programs that exercise the generated code: array loops (`sieve`),
arrays of structs updated in place (`records`) and string building
(`strings`). Every one is fully verified, so its runtime checks are erased.
`ref/` holds the same programs written by hand in C, Go, Rust and Zig, as
references.

```bash
cargo build --release
bench/bench.py                    # Kei only
bench/bench.py --refs             # with the C / Go / Rust / Zig references
bench/bench.py --base OLD_KEI     # compare with another kei; exit 1 on regression
bench/bench.py --verify           # also time `kei verify compiler/...`
```

Each benchmark reports the median run time, the binary size and the build
time (`kei build`, which includes verification). All programs must print the
same result; a difference is reported as an error.

## Continuous benchmarks

The `Bench` workflow (`.github/workflows/bench.yml`) runs on every pull request
and every push to `main`. It builds `kei` at the base commit and at the new
commit, builds every benchmark with both, and runs the binaries interleaved on
the same runner, so the comparison does not depend on the speed of the
machine. The job fails when the new compiler is worse than the base by more
than:

| metric | threshold |
|---|---|
| run time | +20% and +10 ms |
| binary size | +5% |
| build time, `kei verify compiler/...` | +50% and +1 s |

The table is shown in the job summary and saved as the `bench` artifact.
The references are measured for comparison only and never fail the job.

## Results

On a 4-core x86-64 Linux container (median of 3 runs):

| bench | Kei | C | Go | Rust | Zig | Kei binary (bytes) |
|---|---|---|---|---|---|---|
| sieve | 0.76 s | 0.72 s | 0.79 s | 0.75 s | 0.71 s | 29744 |
| records | 0.023 s | — | 0.047 s | 0.023 s | 0.022 s | 32400 |
| strings | 0.022 s | — | 0.111 s | 0.067 s | 0.067 s | 32216 |

`kei verify compiler/...` takes 5.8 s on the same machine.
