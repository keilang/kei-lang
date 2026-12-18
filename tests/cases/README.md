# Declarative test cases

Each `*.json` file here is a list of cases that `compiler/testrun` runs
(roadmap R6e4, [ADR 0072](../../docs/adr/0072-kei-driver.md)). A case runs
`kei` with some arguments (`"args"`) or a short shell script (`"sh"`, with
the `kei` under test in `$KEI` and a temporary directory in `$T`) and
compares the exit status, standard output and error, and JSON output with
what it expects; the format is described at the top of
[`compiler/testrun/main.kei`](../../compiler/testrun/main.kei).

```bash
kei build compiler/testrun -o target/testrun
target/testrun                 # every case, with `kei` from PATH
target/testrun --kei ./kei wc  # cases whose file or name contains "wc"
```

`cargo test --test cases` builds the runner and runs every case.

## Where the Rust tests went

| Rust test | Cases |
|---|---|
| `tests/examples.rs` (all 26 tests) | `examples.json` |
