<div align="center">

# Kei (契)

**AI writes the code, the machine proves it, humans read only the specification.**<br>
*A verifiable, single-binary systems language for the AI era.*

`status: prototype (v0.1)` · `compiler: Rust` · `prover: Z3` · `backend: C → zig cc` · `license: MIT OR Apache-2.0`

English · [日本語](README.md)

</div>

---

When AI writes most of the code, the bottleneck moves from *writing* code to *trusting* it.
Kei is a language designed to replace code review with **specification review**.

- Function contracts (`requires` / `ensures`) and loop invariants are **proved statically with an SMT solver**.
- The same contracts **generate property-based tests** that exercise the compiled binary.
- Fully proved code drops its runtime checks and compiles to a **static single binary with no GC and no VM**.

A reviewer reads function signatures, contracts, and the certificate entries that could not be proved. Nothing else.

## Kei in 30 seconds

```kei
fn midpoint(lo: Int, hi: Int) -> Int
    requires 0 <= lo && lo <= hi
    ensures  lo <= result && result <= hi
{
    return lo + (hi - lo) / 2
}
```

Write the classic `(lo + hi) / 2` and **the build fails**:

```console
$ kei verify examples/bugs.kei
examples/bugs.kei:16:16: error[K0301]: in `midpoint`: cannot prove integer overflow
  counterexample: lo = 1, hi = 9223372036854775807
  hint: add a `requires` bounding the inputs, or restructure the arithmetic (e.g. `lo + (hi - lo) / 2`)
```

Tests come from the contracts, without writing a single one:

```console
$ kei test examples/bugs.kei
examples/bugs.kei:20: error[K0401]: property-based test failed for `average`: division by zero
  minimal input: {"total":0,"count":0}
  reproduce: kei test examples/bugs.kei --seed 42
```

When everything is proved, you get a small static binary with runtime checks erased, for any target:

```console
$ kei build examples/verified.kei
built verified (25824 bytes, fully verified: runtime checks erased)
$ kei build examples/verified.kei --target aarch64-macos
```

## Features

| | |
|---|---|
| 🔒 **Proof by default** | Overflow, division by zero and bounds checks become proof obligations automatically, alongside refinement types, pre/postconditions, loop invariants and termination of loops and recursion |
| 🧪 **Two pillars: proofs and tests** | Proofs check the meaning of the source; property-based tests check the compiled binary. Inputs are boundary values, SMT-solved values and random values, shrunk to a minimal counterexample |
| 📜 **Verification certificate** | `kei cert` reports `proved+tested` / `proved` / `tested` / `failed` / `unverified` per function as JSON, so reviewers know exactly where to look |
| 🤖 **AI-first diagnostics** | Stable error codes, counterexamples (arguments and locals), and fix hints, all available as `--json` for agent repair loops |
| 🔌 **Capabilities** | Only functions that receive `Io` can perform I/O; side effects are visible in signatures |
| 🧱 **Data types** | Strings, arrays, structs, enums (algebraic data types), `match`, refinement types. Memory is freed by reference counting without a GC. Counterexamples are printed as Kei values such as `Account { id: 0, balance: 8855 }` |
| 📚 **Built-in package manager** | Go-modules style `kei.mod` / `kei.sum`, `kei get` / `kei mod tidy`, Minimal Version Selection, fetching straight from git. Unused imports are errors |
| 📦 **Single binary** | No GC, no VM. Cross-compiles to Linux / macOS / Windows / arm64 via `zig cc` |

## How it works

```mermaid
flowchart LR
    src[".kei"] --> parse["parse & type-check"]
    parse --> vcgen["verification conditions<br/>(symbolic execution)"]
    vcgen --> z3["Z3<br/>(SMT-LIB2)"]
    z3 -- "counterexample" --> diag["JSON diagnostics"]
    parse --> pbt["PBT generation<br/>(contracts → generators/oracles)"]
    z3 -- "seed inputs" --> pbt
    z3 -- "all unsat" --> cg["C generation<br/>(runtime checks erased)"]
    cg --> cc["zig cc / cc"] --> bin["static single binary"]
    pbt --> cert["certificate"]
    z3 --> cert
```

## Install and use

Requirements: Rust, Z3, a C compiler (Zig recommended), and git for fetching dependencies.

Prebuilt `kei` binaries are on the [Releases](https://github.com/kunihiko-t/kei-lang/releases) page (Linux x86_64/arm64, macOS arm64/x86_64). From source:

```bash
pip install z3-solver ziglang      # z3 and zig (zig also works as `python -m ziglang`)
cargo install --path .             # or: cargo build --release

kei new hello && cd hello && kei run   # create and run a new module

kei verify examples/verified.kei   # prove
kei test   examples/verified.kei   # property-based tests generated from contracts
kei build  examples/verified.kei   # static binary, only if everything is proved
kei cert   examples/tested.kei     # verification certificate (JSON)
kei explain K0301                  # explain an error code
```

| Command | What it does |
|---|---|
| `kei check` | parse and type-check |
| `kei verify` | prove with SMT; counterexamples and hints on failure |
| `kei test` | property-based tests (`-n` cases, `--seed` to reproduce) |
| `kei build` | refuses unproved code; `--allow-tested` accepts PBT evidence (keeps runtime checks), `--no-verify` skips verification |
| `kei run` | build and run |
| `kei cert` | per-function assurance level as JSON |
| `kei new` / `kei mod init` | create a module |
| `kei get <module>[@version]` | add, upgrade or downgrade a dependency |
| `kei mod tidy` / `download` / `verify` / `graph` | tidy, download, verify checksums, print the graph |

`path` is a `.kei` file or a package directory; `./...` covers every package below. Every command supports `--json`.

## Packages and imports

```kei
import "std/arrays"                        // standard library (bundled)
import "example.com/shapes/geom"           // a package in the same module
import m "github.com/alice/mathx"          // an external module, fetched with git

fn main(io: Io) {
    let p = geom.Point { x: 1, y: 2 }
    let q = geom.Point { x: 4, y: -2 }
    println(io, arrays.fill(3, m.triple(geom.manhattan(p, q))))
}
```

```console
$ kei get github.com/alice/mathx     # record the latest semver tag in kei.mod, pin its SHA-256 in kei.sum
$ kei mod tidy                       # add missing and drop unused requirements from the imports
$ kei run
```

Only `pub` declarations are exported, and the contracts of dependencies are proved too. Builds never touch the network, and a dependency whose content does not match `kei.sum` is refused.
See [Packages and modules](docs/04-packages.md) (Japanese).

## A taste of the language

```kei
spec fn sorted(xs: [Int]) -> Bool {
    return forall i in 0..len(xs): forall j in i..len(xs): xs[i] <= xs[j]
}

enum Found { At(Int), Missing }

fn binary_search(xs: [Int], key: Int) -> Found
    requires sorted(xs)
    ensures match result {
        At(i) => 0 <= i && i < len(xs) && xs[i] == key,
        Missing => forall i in 0..len(xs): xs[i] != key,
    }
{
    var lo = 0
    var hi = len(xs)
    while lo < hi
        invariant 0 <= lo && lo <= hi && hi <= len(xs)
        invariant forall i in 0..lo: xs[i] < key
        invariant forall i in hi..len(xs): xs[i] > key
        decreases hi - lo
    {
        let mid = lo + (hi - lo) / 2
        if xs[mid] == key {
            return At(mid)
        } else if xs[mid] < key {
            lo = mid + 1
        } else {
            hi = mid
        }
    }
    return Missing
}
```

```kei
type Percent = Int where 0 <= self && self <= 100

fn triangle(n: Int) -> Int
    requires 0 <= n && n <= 1000000
    ensures  result == n * (n - 1) / 2
{
    var i = 0
    var s = 0
    while i < n
        invariant 0 <= i && i <= n
        invariant s == i * (i - 1) / 2
        decreases n - i
    {
        s = s + i
        i = i + 1
    }
    return s
}

property abs_idempotent(x: Int)
    requires x != -9223372036854775808
{
    assert abs(abs(x)) == abs(x)
}

fn main(io: Io) {
    println(io, triangle(100))
}
```

More examples are in [`examples/`](examples) (`search.kei` binary search, `ledger.kei` structs and enums, `bank.kei` nested updates, `recursion.kei` recursion and termination, `modules/` package layout).
See the [language reference](docs/03-language.md) (Japanese) for details.

## Self-hosting

[`compiler/`](compiler) holds a Kei compiler written in Kei: lexer, parser, package loader, type checker and C backend. Every function in it is proved by `kei verify`, and `cargo test` checks that each piece produces exactly the same output as the Rust implementation. The compiler driver `keic` is built by the Rust compiler and then rebuilds itself; stage 1 and stage 2 generate byte-identical C.

```console
$ kei build compiler/keic -o keic0           # Rust compiler builds keic (fully verified)
$ ./keic0 --trusted -o keic1 compiler/keic   # keic builds itself
$ ./keic1 --trusted -o keic2 compiler/keic   # keic1.c and keic2.c are identical
$ ./keic2 -o hello examples/hello.kei && ./hello
```

The Kei type checker reports the same diagnostics (code, position, message, hint) in the same order as the Rust one. SMT verification (the Z3 bridge) stays in the Rust compiler.

## Current limitations

Kei 0.1 is a **research prototype**, not ready for production.

- No generics, maps, directly nested arrays (`[[T]]`) or recursive types yet.
- Concurrency, effect rows and `protocol` are on the roadmap.
- The trusted base is the Kei compiler, Z3, the C compiler and a small C runtime (listed in `kei cert` as `trusted_base`).

See [known limitations in the language reference](docs/03-language.md#既知の制限v01) (Japanese) for details.

## Why a new language?

The survey is in [docs/01-research.md](docs/01-research.md) (Japanese). In short:

- AI agents close proofs far more often with SMT-based verification (Dafny ~82%) than with interactive provers (Lean ~27%). So SMT is the main engine and Lean is the escape hatch.
- Quint and TLA+ model checking is powerful, but the model and the implementation are separate artifacts. Kei aims to keep both in one source (M4).
- No existing language combines static contract proofs, single native binaries, capabilities, structured concurrency and AI-oriented diagnostics.

## Roadmap

- [x] **M0** parsing, type checking, C generation, static single binaries
- [x] **M1** SMT contract proofs, counterexample diagnostics, contract-derived PBT, certificates
- [x] **M2a** arrays, structs, enums, `match`, `spec fn`, recursion with termination proofs, PBT for compound types
- [x] **M2b** package management (`kei.mod` / `kei.sum` / MVS / git), `pub` and imports, standard library
- [x] **M2c** `Str`, `std/os` (files, args, exit codes), memory freed by reference counting
- [x] **M2d** `push` and `inout` parameters; a compiler written in Kei (lexer, parser, loader, C backend, every function proved) that builds itself ([compiler/](compiler))
- [x] **N1–N4** networking: `std/net` (TCP, epoll/kqueue, worker processes), `std/http` (a proved HTTP/1.1 parser and server with limits, timeouts and graceful shutdown), `decreases *` ([docs/05-net.md](docs/05-net.md), Japanese)
- [ ] **M2e** the type checker ported to Kei, generics
- [ ] **M3** structured concurrency (scoped tasks, channels, cancellation)
- [ ] **M4** `protocol` state machines with model checking, `actor implements` conformance
- [ ] **M5** MCP server, Lean 4 export of proof obligations, a "spec → AI implementation → verification" demo

## Development

```bash
cargo test --release      # proofs, PBT, builds, error codes, and the self-hosted compiler against the Rust one
KEI_DUMP_SMT=1 kei verify examples/verified.kei   # show the generated SMT scripts
KEI_TRACE=1 kei verify compiler/gen               # proof time per function
```

```
src/
  lexer.rs  parser.rs  ast.rs   front end
  astdump.rs                    AST dump (for comparing with the self-hosted compiler)
  loader.rs  modsys.rs          packages and imports, kei.mod / kei.sum / MVS / git fetching
  names.rs                      qualified names and C identifiers
  typeck.rs                     type checking and capability rules
  verify.rs                     verification conditions, Z3, seeds for PBT
  codegen.rs                    C generation and the PBT harness
  diag.rs                       diagnostics and error codes
  main.rs                       CLI
std/                            bundled standard library (Kei; std/math and std/arrays are proved, std/os is trusted extern)
compiler/                       the Kei compiler written in Kei (fully proved)
```

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Issues and discussions are welcome in English or Japanese.

## License

Licensed under either of [MIT](LICENSE-MIT) or [Apache License 2.0](LICENSE-APACHE) at your option.
