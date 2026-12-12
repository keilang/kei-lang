# compiler/: Kei written in Kei

The path to a self-hosted compiler. Each piece is a Kei package that is
verified by the current (Rust) compiler and checked against the Rust
implementation by `cargo test` (`tests/selfhost.rs`).

| Package | Status | Checked against |
|---|---|---|
| `lex` | done: proved free of out-of-bounds accesses and overflow, every loop terminates | `kei tokens FILE` on every `.kei` file in the repository |
| `parse` | next: an arena-based AST (nodes in an array, children by index) | `kei ast FILE` (planned) |

```bash
kei verify compiler/lex
kei build compiler/keilex -o keilex && ./keilex examples/strings.kei
```

The SMT verifier and the C backend stay in Rust for now.
