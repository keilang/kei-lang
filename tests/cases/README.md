# Declarative test cases

Each `*.json` file here is a list of cases that `compiler/testrun` runs
(roadmap R6e4, [ADR 0072](../../docs/adr/0072-kei-driver.md)). A case runs
`kei` with arguments (`"args"`) or a short shell script (`"sh"`, with
the `kei` under test in `$KEI` and a temporary directory in `$T`) and
compares the exit status, standard output, standard error, and JSON output with
what it expects; the format is described at the top of
[`compiler/testrun/main.kei`](../../compiler/testrun/main.kei). Cases run
in parallel. A case that takes ten seconds or more says about how many, as in
`"seconds": 60`: it starts before the others, which then fill the other
workers beside it.

```bash
kei build compiler/testrun -o target/testrun
target/testrun                 # every case, with `kei` from PATH
target/testrun --shard 2/3 --timings  # second of three shards, per-case times on stderr
target/testrun --kei ./kei wc  # cases whose file or name contains "wc"
```

CI builds `target/kei` with `tools/bootstrap.sh` and runs every case on Linux,
in shards, and on macOS (`.github/workflows/macos.yml` says when). The cases
about one program are in one shard, since they need the same proofs and the
same C, and the shards take about as long as each other
([`compiler/testrun/plan.kei`](../../compiler/testrun/plan.kei)); filters apply
after that. `--list` prints the cases of a shard in the order they start.
Workers on each runner pull the next case as they finish.
Failures are printed in the order the cases started. Use separate
checkouts for simultaneous shards, since cases use files in `target/` and
some bind fixed ports on localhost.

## Where the Rust tests went

The Rust test files were moved here in roadmap R6e4 and deleted with the
Rust compiler in R6e6; this table records where each one went.

| Rust test | Cases |
|---|---|
| `tests/arrays.rs` (all tests) | `arrays.json` |
| `tests/assurance.rs` (all tests) | `assurance.json` |
| `tests/bench_ai.rs` (all tests) | `bench_ai.json` (the scorer is `bench/ai/score.py`, so these cases need Python) |
| `tests/caps.rs` (all tests) | `caps.json` |
| `tests/chan.rs` (all tests) | `chan.json` |
| `tests/closures.rs` (all tests) | `closures.json` |
| `tests/doc.rs` (all tests) | `doc.json` (one case per Kei by Example program) |
| `tests/docs.rs` (all tests) | `docs.json` (every `kei` code block in `docs/*.md` and the READMEs) |
| `tests/driver.rs` (all tests) | `driver.json` (rewrite `tests/golden/driver.txt` with `KEI_REGEN=1 target/testrun driver`) |
| `tests/example.rs` (all tests) | `example.json` |
| `tests/examples.rs` (all tests) | `examples.json` |
| `tests/exprs.rs` (all tests) | `exprs.json` |
| `tests/fix.rs` (all tests) | `fix.json` (one pair of cases per fixture in `tests/fix`) |
| `tests/fixed.rs` (all tests) | `fixed.json` |
| `tests/float.rs` (all tests) | `float.json` (`tests/float/ieee.kei` and `ieee.out` hold the IEEE 754 cases that the Rust test generated) |
| `tests/fmt.rs` (all tests) | `fmt.json` |
| `tests/generics.rs` (all tests) | `generics.json` |
| `tests/golden.rs` (all tests) | `golden.json` (rewrite `tests/golden/obligations.txt` with `KEI_REGEN=1 target/testrun golden`) |
| `tests/hash.rs` (all tests) | `hash.json` |
| `tests/infer.rs` (all tests) | `infer.json` (the loop invariants are removed and added back by `tests/infer/tool.kei`) |
| `tests/lean.rs` (all tests) | `lean.json` (the Lean cases need a Lean 4 toolchain in `KEI_LEAN` or `lake` on PATH, and are skipped without one unless `KEI_REQUIRE_LEAN` is set) |
| `tests/lsp.rs` (all tests) | `lsp.json` (a shell client talks to `kei lsp` through a FIFO) |
| `tests/maps.rs` (all tests) | `maps.json` |
| `tests/mcp.rs` (all tests) | `mcp.json` |
| `tests/modular.rs` (all tests) | `modular.json` |
| `tests/modules.rs` (all tests) | `modules.json` (a local git repository in `$T` serves the module) |
| `tests/net.rs` (all tests) | `net.json` (`tests/tcp`, proved, is a scripted TCP peer; the TLS cases need Go) |
| `tests/ord.rs` (all tests) | `ord.json` |
| `tests/protocol.rs` (all tests) | `protocol.json` |
| `tests/reasons.rs` (all tests) | `reasons.json` (one case per error file in `tests/chan`, `tests/scope` and `tests/ui`) |
| `tests/recursive.rs` (all tests) | `recursive.json` |
| `tests/replay.rs` (all tests) | `replay.json` |
| `tests/review.rs` (all tests) | `review.json` |
| `tests/scope.rs` (all tests) | `scope.json` |
| `tests/secret.rs` (all tests) | `secret.json` |
| `tests/selfhost.rs` (all tests) | `selfhost.json` (rewrite the seed and the generated packages with `KEI_REGEN=1 target/testrun selfhost`) |
| `tests/show.rs` (all tests) | `show.json` |
| `tests/sim.rs` (all tests) | `sim.json` |
| `tests/spec.rs` (all tests) | `spec.json` |
| `tests/spec_quality.rs` (all tests) | `spec_quality.json` |
| `tests/speceq.rs` (all tests) | `speceq.json` |
| `tests/speclock.rs` (all tests) | `speclock.json` (`tests/edit`, proved, makes the source changes) |
| `tests/stability.rs` (all tests) | `stability.json` |
| `tests/stdlib.rs` (all tests) | `stdlib.json` |
| `tests/sys.rs` (all tests) | `sys.json` (the inputs compared with Go come from `tests/stdref/gen`; the comparison needs Go) |
| `tests/threads.rs` (all tests) | `threads.json` (the C harnesses in `tests/threads`) |
| `tests/try.rs` (all tests) | `try.json` |
