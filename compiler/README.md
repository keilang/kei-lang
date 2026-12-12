# compiler/: Kei written in Kei

The path to a self-hosted compiler. Each piece is a Kei package that is
verified by the current (Rust) compiler and checked against the Rust
implementation by `cargo test` (`tests/selfhost.rs`).

| Package | Status | Checked against |
|---|---|---|
| `lex` | done: proved free of out-of-bounds accesses and overflow, every loop terminates | `kei tokens FILE` on every `.kei` file in the repository |
| `parse` | done: arena AST (nodes in one array, children by index), same desugaring as the Rust parser; proved free of out-of-bounds accesses and overflow, every loop and recursive call terminates | `kei ast FILE` on every `.kei` file plus syntax-error cases |
| `stdlib` | generated: the standard library sources embedded as strings | `std/` (`KEI_REGEN=1 cargo test --test selfhost` regenerates) |
| `load` | done: finds kei.mod, loads imported packages (module-local and std), qualifies names, links; same diagnostics for cycles, missing and unused imports. Proved like the others | `kei ast --linked PATH` on every package plus error cases |
| `gen` | next: the C backend, emitting the same C as `kei build --emit-c` | |
| `check` | later: name resolution and type checking over the arena AST | `kei check --json` |

```bash
kei verify compiler/lex
kei build compiler/keilex -o keilex && ./keilex examples/strings.kei
kei verify compiler/parse
kei build compiler/keiparse -o keiparse && ./keiparse examples/strings.kei   # same output as `kei ast`
kei build compiler/keiload -o keiload && ./keiload examples/wc                  # same output as `kei ast --linked`
```

The parser threads its state through `inout p: P` so the arena grows in
place (amortized O(1) per node). Recursive descent terminates because each
function decreases `(len(toks) - pos) * 16 + level`: a function only calls a
lower level unless it has consumed a token.

The SMT verifier and the C backend stay in Rust for now.
