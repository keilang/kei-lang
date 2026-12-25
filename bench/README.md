# Benchmarks

These fourteen small programs exercise the generated code and the standard
library: integers (`sieve`, `collatz`), arrays (`msort`), structs and recursive
data (`records`, `trees`), strings (`strings`), hash maps (`maps`, `hashmap`),
JSON (`json`), HTTP (`http`) and values that are shared and updated (`undo`,
`graph`, `versions`, `nested`). Each benchmark is fully verified, so runtime
checks are erased. `ref/` holds hand-written equivalents: Go for every
benchmark, C for those that need no library beyond libc, and Rust and Zig for
some. Every version does the same work and prints the same output.

```bash
sh tools/bootstrap.sh             # target/kei
bench/bench.py                    # Kei only
bench/bench.py --refs             # with the C / Go / Rust / Zig references
bench/bench.py --base OLD_KEI     # compare with another kei; exit 1 on regression
bench/bench.py --base OLD_KEI --pr   # the same, measuring only what can differ
bench/bench.py --verify           # also time `kei verify compiler/...`
bench/bench.py --refs --readme bench/README.md   # rewrite the results table below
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
cannot hide a slower verifier or compiler.

On PRs, the job measures only what can differ (`--pr`):

- A benchmark that both compilers build to the same bytes runs once, for its
  output. If the two `kei` are the same bytes, no timing is compared.
- Each compiler builds each benchmark once. If the new build is more than 25%
  slower, two more pairs follow in alternating order, and the medians decide.
  A single sample cannot fail the timing check.
- The references are built only if the PR changes `bench/`. Otherwise the
  output must match that of the base's program, which the run on `main` has
  compared with the references.

A separate runner times one cold `kei verify compiler/...` per compiler
(`--pr-verify --base OLD_KEI`), in parallel with the program benchmarks, and
measures two more pairs by the same rule. On pushes to `main` and with
`--verify`, comparisons always use three pairs and also report, for
information, the time with a filled cache: of `compiler/...`, and of each
package of the compiler when nothing has changed and when one function is new.
The last two are the second table of the results below.

The job fails when the new compiler regresses against the base by more than:

| metric | threshold |
|---|---|
| run time | +20% and +10 ms |
| binary size | +5% |
| build time, `kei verify compiler/...` | +50% and +1 s |

A smaller slowdown in run time (+10% and +5 ms) triggers a warning: it is
listed in the job summary and shown as an annotation on the pull request, but
the job still passes.

On a push to `main`, the workflow also rewrites the results table below and
the run-time chart on the project page (`site/`, `--site`) with that run's
numbers and with how many shared buffers each benchmark copied, commits the
update and republishes the page, so both always reflect the latest `main`.
Every benchmark is shown on the page, including those where Kei is slower than
a reference. The runner is a shared machine, so compare numbers within one
table rather than across commits.

The Markdown table is shown in the job summary, and the JSON results are
uploaded as the artifact `bench-refresh` (on a pull request, `bench-programs`
and `bench-verify`, one for each runner). Reference timings are measured for
comparison only and never fail the job (output mismatches still fail).

## Counting reference-count operations

Run time on a shared machine is noisy. To see why a benchmark got faster or
slower, build it with the runtime's counters turned on:

```sh
KEI_CC="cc -DKEI_RC_STATS" kei build bench/trees.kei -o /tmp/trees
/tmp/trees > /dev/null
# kei-rc: inc=0 dec=... alloc=... copy=0
```

At exit, the program writes to standard error how many reference-count
increments and decrements it made, how many arrays and strings it allocated,
and how many shared buffers it had to copy before writing. These numbers do
not depend on the machine, so they compare well across commits ([ADR 0077](../docs/adr/0077-ownership-moves-and-borrows.md)).

## Results

<!-- bench:results:begin -->
| bench | what it measures | Kei | C | Go | Rust | Zig | Kei copies | Kei binary (bytes) |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| sieve | array loops (sieve of Eratosthenes) | 0.23 s | 0.18 s | 0.21 s | 0.17 s | 0.16 s | 0 | 9264 |
| records | in-place updates on an array of structs | 0.16 s | 0.20 s | 0.20 s | 0.13 s | 0.12 s | 0 | 12128 |
| strings | string building and scanning | 0.20 s | 0.88 s | 0.49 s | 0.49 s | 0.41 s | 0 | 11920 |
| maps | hash maps with string and integer keys | 0.29 s | — | 0.29 s | — | — | 0 | 24896 |
| hashmap | generic hash map with struct keys | 0.24 s | — | 0.30 s | — | — | 0 | 24112 |
| trees | allocating and walking recursive trees | 0.04 s | 0.12 s | 0.11 s | — | — | 0 | 8272 |
| msort | merge sort of a million integers | 0.39 s | 0.38 s | 0.39 s | — | — | 0 | 10096 |
| collatz | integer arithmetic (Collatz chains) | 0.45 s | 0.45 s | 0.56 s | — | — | 0 | 5344 |
| json | parsing and encoding JSON (std/json) | 0.33 s | — | 0.43 s | — | — | 1 | 38952 |
| http | parsing requests and writing responses (std/http) | 0.16 s | — | 0.61 s | — | — | 0 | 40008 |
| undo | editing a document while keeping its last 100 versions | 0.53 s | — | 1.14 s | — | — | 150,000 | 11704 |
| graph | searches that share one graph (breadth-first) | 0.08 s | — | 0.10 s | — | — | 0 | 13232 |
| versions | a search tree that keeps every version | 0.07 s | — | 0.08 s | — | — | 0 | 12352 |
| nested | updating one number deep inside nested structs | 0.01 s | — | 0.01 s | — | — | 49 | 12464 |

Run time, median of 7 interleaved runs on a GitHub Actions `ubuntu-latest` runner, at commit `dad09c4ac426`. A dash means there is no reference in that language. "Kei copies" counts the shared arrays and strings that were copied before a write.

The time of `kei verify` on each package of the compiler, with the proofs of the last run in the cache (median of 3 runs on the same machine):

| package | nothing changed | one function added |
|---|---:|---:|
| compiler/check | 0.13 s | 0.15 s |
| compiler/cli | 0.61 s | 0.62 s |
| compiler/decls | 0.03 s | 0.03 s |
| compiler/derive | 0.06 s | 0.06 s |
| compiler/doc | 0.06 s | 0.06 s |
| compiler/fmt | 0.06 s | 0.06 s |
| compiler/gen | 0.35 s | 0.34 s |
| compiler/genrt | 0.04 s | 0.04 s |
| compiler/index | 0.03 s | 0.03 s |
| compiler/keic | 0.36 s | 0.35 s |
| compiler/keicheck | 0.13 s | 0.14 s |
| compiler/keifront | 0.64 s | 0.64 s |
| compiler/keigen | 0.33 s | 0.34 s |
| compiler/keilex | 0.03 s | 0.03 s |
| compiler/keiload | 0.07 s | 0.07 s |
| compiler/keiparse | 0.05 s | 0.05 s |
| compiler/lex | 0.03 s | 0.03 s |
| compiler/load | 0.07 s | 0.07 s |
| compiler/migrate | 0.03 s | 0.03 s |
| compiler/mono | 0.10 s | 0.10 s |
| compiler/parse | 0.05 s | 0.05 s |
| compiler/specdoc | 0.03 s | 0.03 s |
| compiler/stdlib | 0.03 s | 0.03 s |
| compiler/testrun | 0.05 s | 0.05 s |
| compiler/verify | 0.25 s | 0.25 s |
<!-- bench:results:end -->
