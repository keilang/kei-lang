# compiler/: Kei written in Kei

The path to a self-hosted compiler. Each piece is a Kei package that is
verified by the current (Rust) compiler and checked against the Rust
implementation by `cargo test` (`tests/selfhost.rs`).

| Package | Status | Checked against |
|---|---|---|
| `lex` | done: proved free of out-of-bounds accesses and overflow, every loop terminates | `kei tokens FILE` on every `.kei` file in the repository |
| `parse` | done: arena AST (nodes in one array, children by index), same desugaring as the Rust parser; proved free of out-of-bounds accesses and overflow, every loop and recursive call terminates | `kei ast FILE` on every `.kei` file plus syntax-error cases |
| `check` | next: name resolution and type checking over the arena AST | `kei check --json` |

```bash
kei verify compiler/lex
kei build compiler/keilex -o keilex && ./keilex examples/strings.kei
kei verify compiler/parse
kei build compiler/keiparse -o keiparse && ./keiparse examples/strings.kei   # same output as `kei ast`
```

The parser threads its state through `inout p: P` so the arena grows in
place (amortized O(1) per node). Recursive descent terminates because each
function decreases `(len(toks) - pos) * 16 + level`: a function only calls a
lower level unless it has consumed a token.

The SMT verifier and the C backend stay in Rust for now.
