# compiler/: Kei written in Kei

The path to a self-hosted compiler. Each piece is a Kei package that is
verified, and `tests/cases/selfhost.json` checks that it builds fully
verified and reads every Kei file of the repository.

| Package | Status | Checked against |
|---|---|---|
| `lex` | done: proved free of out-of-bounds accesses and overflow, every loop terminates, and a successful lex is `well_formed`: token positions never go backwards and exactly the last token is Eof | `kei tokens FILE` on every `.kei` file in the repository |
| `parse` | done: arena AST (nodes in one array, children by index), same desugaring as the Rust parser; proved free of out-of-bounds accesses and overflow, every loop and recursive call terminates, and a successful parse is a well-formed tree (`tree`: every child of node i is an earlier node, so walks always terminate) | `kei ast FILE` on every `.kei` file plus syntax-error cases |
| `stdlib` | generated: the standard library sources embedded as strings | `std/` (`kei __regen` regenerates) |
| `load` | done: finds kei.mod, loads imported packages (module-local and std), qualifies names, links; same diagnostics for cycles, missing and unused imports. Proved like the others | `kei ast --linked PATH` on every package plus error cases |
| `genrt` | generated: the C runtime from `runtime/*.c` embedded as strings | `runtime/` (regenerated like `stdlib`) |
| `gen` | done: the C backend (checked and trusted modes), byte-identical C. Proved like the others, plus `c_ident` only produces bytes valid in C identifiers. Compiles itself to a fixed point | `kei build --emit-c [--no-verify]` on every program in the repository |
| `check` | done: name resolution and type checking over the arena AST, with the same diagnostics (code, position, message, hint) in the same order. Proved like the others | `kei check PATH` on every package and file plus an error corpus (`tests/check`, `tests/ui`) |
| `keic` | done: the compiler driver: load → check → gen → C compiler. Built by the Rust compiler, it rebuilds itself, and stage 1 and stage 2 are byte-identical (C and binary) | `kei build --emit-c`, and the programs it builds behave like Rust-built ones |
| `mono` | done: generic type-string helpers and monomorphization — each used instance becomes its own declaration named after the instance (`Option<Int>`, `id<Int>`) ([ADR 0007](../docs/adr/0007-generics-by-monomorphization.md)); recursive enum payloads are boxed into length-1 arrays ([ADR 0010](../docs/adr/0010-recursive-types-by-boxing.md)) | `tests/cases/generics.json` and `tests/cases/recursive.json` check, verify, test and run generic and recursive programs through `kei`; `tests/cases/selfhost.json` builds them with `keic` |
| `fmt` | done: `kei fmt` — lays out tokens (comments included), changing only white space; refuses to write if re-reading the result does not yield the same tokens ([ADR 0009](../docs/adr/0009-kei-fmt-token-layout.md)). Proved like the others; run by `keifront --fmt` | `tests/cases/fmt.json`: checks that the whole repository is already formatted and that every file's layout is restored from a copy with its indentation stripped |
| `doc` | done: `kei doc`, API pages in Markdown or HTML, each declaration as written with the comment above it ([ADR 0049](../docs/adr/0049-kei-doc.md)). Proved like the others; run by `keifront --doc` | `tests/doc.rs`: every `pub` declaration of std and every contract line appears; `docs/api` is up to date |
| `verify` | the default SMT verifier used by `kei verify` (roadmap R2, [ADR 0068](../docs/adr/0068-kei-verifier-by-default.md)). Generates the same declarations, facts and obligations as `src/verify.rs` for every function (`Int`, `Bool`, `Str`, `F64`, fixed-width integers, arrays, structs, enums, recursive types and their refinements; statements, `match`, quantifiers, calls and termination; recursive and `opaque` `spec fn`s; `Hash`/`Show` builtins; scopes, tasks, channels and `select`; actors refining their protocol) ([ADR 0066](../docs/adr/0066-verifier-port-by-identical-obligations.md)). It also simplifies each goal and prunes its facts, builds the same Z3 scripts (fast-pass chunks and exact-pass queries) and runs Z3 itself through `std/os.run_io` to reach the same verdicts (each pass batches scripts for several functions into one Z3 process, and `kei` runs one such prover per core), with the same diagnostics as `kei verify` (`K0301` with a counterexample showing values of variables in scope, read from the model and written as Kei values; `K0302` with the solver's answer; each with its file, position and hint); undecided obligations come with their Lean 4 statements. Through `keifront --serve`, it also handles the proofs for spec checks (`--spec-check`), stability runs (`--stability`) and loop invariant candidates; only the verification cache remains in Rust. Proved like the others; run by `keifront --vcs`, `--smt`, `--prove Z3 [--timeout MS] [--only FILE]` and `--serve` | compared with `src/verify.rs` on every program in `examples/`, `std/` and `tests/` until the comparison was frozen (roadmap R6e3); now `tests/golden.rs` compares the obligations of the examples against the recorded list and checks that the unsound programs in `tests/sound*` never verify |
| `keifront` | done: default front end of the `kei` command ([ADR 0001](../docs/adr/0001-kei-compiler-is-primary.md)) — load (using the build list passed by `kei`) → check → mono → emit the program in `kei core` format, read back by the Rust verifier and code generator (`src/astparse.rs`). Embedded in `kei` and built into `$KEI_HOME/front/` on first use | the full test suite runs through it; `kei core --compare` checks `keiload --core` against the Rust loader on every package |

`keilex`, `keiparse`, `keiload`, and `keigen` are thin CLI wrapper packages around `lex`, `parse`, `load`, and `gen` for running and comparing each stage standalone.

```bash
kei verify compiler/lex
kei build compiler/keilex -o keilex && ./keilex examples/strings.kei
kei verify compiler/parse
kei build compiler/keiparse -o keiparse && ./keiparse examples/strings.kei   # same output as `kei ast`
kei build compiler/keiload -o keiload && ./keiload examples/wc                  # same output as `kei ast --linked`
kei build compiler/keigen -o keigen && ./keigen examples/wc > wc.c               # same C as `kei build --no-verify --emit-c`
kei build compiler/keicheck -o keicheck && ./keicheck tests/check/stmts.kei     # same diagnostics as `kei check`

# bootstrap: the Kei compiler builds itself
kei build compiler/keic -o keic0
./keic0 --trusted -o keic1 compiler/keic
./keic1 --trusted -o keic2 compiler/keic   # keic1 and keic2 are identical
./keic2 -o hello examples/hello.kei && ./hello
```

The parser threads its state through `inout p: P` so the arena grows in
place (amortized O(1) per node). Recursive descent terminates because each
function decreases `(len(toks) - pos) * 16 + level`: a function only calls a
lower level unless it has consumed a token.

The checker walks expressions and statements with explicit fuel (the node
count of the unit), so termination is proved without relying on the tree
shape; the measures are documented in `compiler/check/check.kei`.

keic type-checks but does not verify (`kei verify` does, using `compiler/verify`), so
`--trusted` is only sound for programs proved by `kei verify` (keic itself is).

Environment variables used here:
- `KEI_CC`: C compiler command for `keic` (split on whitespace; otherwise `keic` tries `cc -static`, then `cc`).
- `KEI_REGEN=1`: regenerate the seed (`compiler/seed/keifront.c`) and the generated packages during `target/testrun selfhost`. `kei __regen` (run at the repository root) regenerates `compiler/stdlib`, `compiler/specdoc` and `compiler/genrt` alone; `kei __regen --check` only reports packages that are out of date.
- `KEI_TRACE=1` / `KEI_DUMP_SMT=1`: print per-function proof times or generated SMT-LIB2 scripts when running `kei verify`.
