<div align="center">

# Kei (契)

**AI writes the code, the machine proves it, humans read only the specification.**<br>
*A verifiable, single-binary systems language for the AI era.*

`status: v1.0` · `compiler: Kei (self-hosted)` · `prover: Z3` · `backend: C → zig cc` · `license: MIT OR Apache-2.0`

English · [日本語](README.md) · [Website](https://keilang.github.io/kei-lang/en/)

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

Write the classic `(lo + hi) / 2` and **the build fails**. Each counterexample is executed to verify it, and only inputs that actually fail are marked as confirmed:

```console
$ kei verify examples/bugs.kei
examples/bugs.kei:16:16: error[K0301]: in `midpoint`: cannot prove integer overflow
     |
  16 |     return (lo + hi) / 2 // overflows for large lo, hi
     |                ^
  counterexample: lo = 1, hi = 9223372036854775807
  confirmed by running it: `midpoint(lo = 1, hi = 9223372036854775807)` fails at line 16: integer overflow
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
built verified (5936 bytes, fully verified: runtime checks erased)
$ kei build examples/verified.kei --target aarch64-macos
```

## Features

| | |
|---|---|
| 🔒 **Proof by default** | Overflow, division by zero and bounds checks become proof obligations automatically, alongside refinement types, pre/postconditions, loop invariants and termination of loops and recursion |
| 🧪 **Two pillars: proofs and tests** | Proofs check the meaning of the source; property-based tests check the compiled binary. Inputs are boundary values, SMT-solved values and random values, shrunk to a minimal counterexample |
| 📜 **Certificates and review** | `kei cert` reports `proved+tested` / `proved` / `proved(lean)` / `tested` / `failed` / `unverified` per function as JSON. `kei review` splits a PR's changes into what a human must read and what the machine has guaranteed |
| 🔁 **State machines checked** | Write a state machine as a `protocol` and `kei check-protocol` explores its reachable states, reporting a broken invariant with the shortest sequence of actions that leads to it, and tries to prove the invariants by induction. It also reports actions that are never taken and guards that no invariant needs. Each action is proved like any other function. An implementation written as an `actor ... implements` is proved to do what each protocol action does, and is run side by side with the protocol on random action sequences |
| 🔍 **Checking the spec itself** | A proof means little if the spec is weak. `--spec-check` reports contradictory preconditions, trivial postconditions and mutants that still verify; `--stability` finds proofs that depend on the solver's seed |
| 🤖 **AI-first diagnostics** | Stable error codes (with a `reason` naming the kind of error where a code covers several), the offending source line, counterexamples (arguments and locals) with replay results, and fix hints, all available as `--json`. Syntax from other languages and misspellings come with machine-readable fixes that `kei fix` applies. Agents can call everything through `kei mcp` |
| 🔌 **Capabilities** | Only functions that receive a capability can perform I/O. `Io` splits into `Fs`, `Net`, `Clock`, `Rand`, `Env`, `Proc` and `Console`, so a function that receives only `Console` cannot touch files or the network. Sets can be named, as in `capability Transport = Net + Clock`. Signatures show what a function can access, and `kei cert` lists each function's capabilities |
| 🧱 **Data types** | Strings, arrays, structs, enums (algebraic data types), recursive types, `match`, refinement types, generics, `Option`/`Result` with `?`, fixed-width integers, function values (lambdas), and structured concurrency (`scope`). Memory is freed by reference counting without a GC. Counterexamples are printed as Kei values such as `Account { id: 0, balance: 8855 }` |
| 📚 **Built-in package manager** | Go-modules style `kei.mod` / `kei.sum`, `kei get` / `kei mod tidy`, Minimal Version Selection, fetching straight from git. Unused imports are errors; private types and functions that nothing uses get a warning |
| 🌐 **Web and TLS** | `std/net` and `std/http` give you a server with a proved HTTP/1.1 parser, limits and timeouts, and prefork workers. TLS 1.3 (client and server, certificate chain validation, post-quantum hybrid key exchange) is also written in Kei and proved, enabling HTTPS |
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

Release archives include the Z3 solver and the Zig C compiler that `kei` uses. On Linux (x86_64, arm64; glibc) and macOS (arm64, x86_64), a single command installs everything; the only other requirement is git, for fetching dependencies:

```bash
curl -fsSL https://raw.githubusercontent.com/keilang/kei-lang/main/install.sh | sh
```

`install.sh` downloads the archive for your system from [Releases](https://github.com/keilang/kei-lang/releases), checks its SHA-256, unpacks it into `~/.kei/install` and links `~/.local/bin/kei` (change these with `KEI_INSTALL`, `KEI_BIN` and `KEI_VERSION`). Each release also carries a Homebrew formula, `kei.rb`. `kei` uses the Z3 and Zig beside it before any on the PATH (`KEI_Z3` and `KEI_CC` override them).

The first time Zig compiles for a target and CPU level, it builds the C library (musl on Linux) into its cache. `kei build` and `kei test` share it, and on Linux a kernel update does not make Zig build it again. On a 4-core Linux machine, the first `kei verify` in a new environment (running a counterexample included) took about 22 s, nearly all of it for this; later runs take 0.4 s. `install.sh` does this step at the end (`KEI_NO_WARM=1` skips it), and `kei` prints `note: zig is building the C library ...` on standard error whenever the step is needed.

In programs that use `std/crypto`, the cryptographic C libraries are also compiled only once and then reused. On a 4-core Linux machine, compiling the C of the TLS server `examples/webserver` takes about 5 s the first time and about 2 s afterwards ([ADR 0109](docs/adr/0109-c-libraries-apart.md), Japanese).

Release archives are reproducible: building the same tag twice produces the same bytes, and every release checks this. Each archive comes with an SBOM describing its contents (`kei-VERSION-TARGET.spdx.json`, SPDX 2.3) and attestations of its build provenance and SBOM, signed with Sigstore (roadmap R4, [ADR 0074](docs/adr/0074-reproducible-signed-releases.md), Japanese; since v0.4.0). With the GitHub CLI, you can check that a downloaded archive was built by this repository's release workflow:

```bash
gh attestation verify kei-VERSION-aarch64-apple-darwin.tar.gz --repo keilang/kei-lang
gh attestation verify kei-VERSION-aarch64-apple-darwin.tar.gz --repo keilang/kei-lang \
  --predicate-type https://spdx.dev/Document/v2.3   # the SBOM attestation
```

To build from source, you need Z3 and a C compiler (Zig recommended), but no Rust: `kei` is built from the seed (`compiler/seed/keifront.c`), the C that the Kei compiler generated from itself. That C is compiled in four parts side by side, which takes about 30 s on four cores ([ADR 0108](docs/adr/0108-programs-in-parts.md), Japanese).

```bash
pip install z3-solver ziglang      # z3 and zig (zig also works as `python -m ziglang`)
sh tools/bootstrap.sh              # builds target/kei from the seed (add target to PATH)

kei new hello && cd hello && kei run   # create and run a new module

kei verify examples/verified.kei   # prove
kei test   examples/verified.kei   # property-based tests generated from contracts
kei build  examples/verified.kei   # static binary, only if everything is proved
kei cert   examples/tested.kei     # verification certificate (JSON)
kei fmt                            # format source in the one style (--check only reports)
kei review --markdown              # show what a human needs to review against main
kei fix                            # apply the fixes suggested by diagnostics (--dry-run only lists them)
kei explain K0301                  # explain an error code
kei spec                           # the language reference for models, with proof patterns
kei doc std -o api                 # API pages of the standard library, contracts included, in api/ (--html for HTML)
kei export-lean lib                # write the obligations the solver could not decide to lib/lean/ as Lean 4 theorems
kei spec-lock lib                  # freeze the public contracts in lib/kei.spec (later differences are errors)
```

| Command | What it does |
|---|---|
| `kei check` | parse and type-check |
| `kei verify` | prove with SMT; on failure, show counterexamples and hints, and run each counterexample to check whether it actually fails. `--save-regressions` keeps confirmed inputs as regression tests, `--spec-check` checks the quality of the spec, and `--stability N` measures proof stability |
| `kei test` | property-based tests (`-n` cases, `--seed` to reproduce); `--erased` also compares with the code without run-time checks; `--simulate` runs `main` once per seed on a deterministic scheduler |
| `kei build` | refuses unproved code; targets a CPU level that runs on other machines by default (`--cpu native` tunes for the build machine); `--allow-tested` accepts PBT evidence (keeps runtime checks), `--no-verify` skips verification |
| `kei run` | build and run; what follows `--` are the program's arguments: `kei run app -- a.csv` |
| `kei cert` | per-function assurance level as JSON |
| `kei export-lean` | writes the obligations the solver could not decide as Lean 4 theorems; with Lean available (`KEI_LEAN`, or `lake` on the PATH), `verify`, `build` and `cert` check the proofs and count them as `proved(lean)` |
| `kei fix` | applies fixes attached to diagnostics (`let mut` → `var`, `x += 1`, misspelled names, missing `Io` arguments, and more); reverts any fix that leaves the error it was for; `--dry-run` only lists them |
| `kei fmt` | formats white space and indentation only (comments and line breaks are kept); `--check` only lists files that need formatting |
| `kei doc` | writes API pages for packages, in Markdown or HTML (`--html`): each declaration exactly as written, contract included, with the comment above it as its description. `std` documents the standard library, `--private` adds declarations without `pub`, and `-o DIR --check` checks that the pages in DIR are up to date |
| `kei review` | compares against the merge base with `main` and separates what needs human review (changed public contracts, types and definitions, lowered assurance, escapes) from machine-checked changes (proved implementation changes under unchanged contracts that decide the result; a changed body whose contract leaves the result open, or that takes a capability, goes to the human side; see [ADR 0053](docs/adr/0053-review-reads-what-contracts-leave-open.md), Japanese). What changed is read from the sources, one item for each declaration, so no change is left out ([ADR 0098](docs/adr/0098-review-reads-the-sources.md), Japanese). Where the contract leaves the result open, the old and new bodies are run on calls from the `example`s and on random inputs, and the first input where they differ is shown ([ADR 0065](docs/adr/0065-review-runs-old-and-new-bodies.md), Japanese); `--markdown` formats the output for a pull request |
| `kei new` / `kei mod init` | create a module |
| `kei get <module>[@version]` | add, upgrade or downgrade a dependency |
| `kei mod tidy` / `download` / `verify` / `graph` | tidy, download, verify checksums, print the graph |

`path` is a `.kei` file or a package directory. `check`, `verify`, `test` and `cert` take any number of them, and `./...` covers every package below. Every command supports `--json`.

## Using Kei from AI agents (MCP)

`kei mcp` runs an MCP server over stdio. Agents can call `kei_check`, `kei_verify`, `kei_test`, `kei_check_protocol`, `kei_cert`, `kei_build`, `kei_fmt`, `kei_fix`, `kei_review`, `kei_explain` and `kei_doc` as tools and receive the same structured output as `--json`, including counterexamples. To prevent accidents, paths are restricted to the server's startup directory and every tool runs in strict mode (`--strict`), so verification cannot be weakened. `kei_review` tells both the agent and the pull request reviewer which changes need human review. See [AGENTS.md](AGENTS.md) for the agent guide.

```bash
claude mcp add kei -- kei mcp       # Claude Code, run in the project directory
```

`kei spec` prints the complete language reference written for models (about 20k tokens) followed by worked proof patterns; over MCP it is the resource `kei://spec`. CI proves every code block in it, so a model that imitates the examples does not learn code that fails. `kei spec --skill` prints an agent skill (for example `mkdir -p .claude/skills/kei && kei spec --skill > .claude/skills/kei/SKILL.md`). The skill only tells the agent to read `kei spec`, so it stays correct when the compiler is updated ([ADR 0037](docs/adr/0037-kei-spec-for-models.md), Japanese).

[bench/ai](bench/ai) holds tasks that give a model only the contracts and ask for the implementation and its proof (fifty basic ones and thirty-two with longer proofs), with scripts that run a model on them and score its answers. Answers are scored from the `kei cert --strict` certificate, so an answer that weakens a contract or rewrites a definition a contract uses fails. Thirteen more tasks ask for a change to a file that works; there the scorer proves that the new file still promises what the old contracts did ([ADR 0146](docs/adr/0146-ai-benchmark-for-upkeep.md)). Five tasks ask for a whole program from a specification (a concurrent server, an asynchronous downloader, a crash-safe store, a ray tracer and exact decimal arithmetic for invoices); they are scored by running the program, and can be solved in Go or Rust as well ([ADR 0188](docs/adr/0188-ai-benchmark-for-whole-programs.md)). Claude Opus 5.5 and 5.6 both passed all fifty basic tasks, forty-nine of them on the first check ([results](bench/ai/results/README.md), [ADR 0041](docs/adr/0041-vericoding-benchmark.md) and [ADR 0119](docs/adr/0119-running-models-on-the-benchmark.md), Japanese).

When `kei verify` cannot prove a function with loops, it looks for the missing loop invariants and adds them to the diagnostic. It builds candidates from templates (bounds between variables, facts about a prefix of an array, and so on), drops those that contradict the loop-head states seen while testing, and has the prover check the rest. Only invariants proved to hold are shown, and when they make the function verify, a `fix` that inserts them comes along. With the loop invariants removed from ten functions in examples/, all ten get candidates that restore the proof ([ADR 0043](docs/adr/0043-invariant-candidates.md), Japanese).

When the solver cannot decide an obligation (`K0302`) that can be written over integers and booleans, such as a nonlinear arithmetic fact, `kei export-lean` writes it out as a Lean 4 theorem. Write the proof in `Proofs.lean` under `lean/` (`lean-NAME/` for a single file), and `kei verify`, `kei build` and `kei cert` check it with Lean and count it, at the level `proved(lean)`. The check runs in an isolated directory against the statement Kei makes now, replays the declarations through the kernel, and refuses `sorry`, new axioms and new syntax ([ADR 0044](docs/adr/0044-lean-export.md), Japanese).

The contract of an `extern fn` (cryptography and OS code written in C) is an assumption the verifier trusts. `kei test` and `kei cert` call every extern that changes nothing outside the process (no capability, or one that only reads randomness or the clock) with property-based tests and check that the C implementation keeps its contract. In the certificate, each entry of `trusted_externs` carries its evidence, such as `tested(1000, 42)`. Externs that work on files, connections and processes are not called on the machine that makes the certificate. Kei's own tests do random operations with them and compare the results with a model, and the certificate names the test: `tested(20000, 1) by tests/externs/files of kei` ([ADR 0151](docs/adr/0151-externs-of-the-os-are-tested-against-a-model.md), Japanese). When this was introduced, it found eight cryptographic externs whose C code required input lengths (keys, nonces and more) that their contracts did not state; the contracts now state them ([ADR 0046](docs/adr/0046-tested-externs.md), Japanese).

`kei spec-lock` freezes reviewed contracts in `kei.spec`: public contracts, public spec fns and types, properties, examples, protocols, and every definition and type they use. From then on, weakening a contract or rewriting a definition stops every command (`kei check`, `kei verify`, `kei build`, ...) with `K0604`, so an agent can change only implementations and proofs. Updating the record is a human's job, and the MCP server does not offer the command; `kei review` always lists a changed `kei.spec` under "Read these" ([ADR 0042](docs/adr/0042-frozen-contracts.md), Japanese).

## Editors (LSP)

`kei lsp` runs a language server over stdio. Opening or saving a file verifies its package and shows the same diagnostics as the command line, including counterexamples and whether running them reproduced the failure. Hovering over a function shows its contract and proof status, go to definition finds functions, types and local variables, and the fixes of `kei fix` are offered as quick fixes. Proofs are cached, so even in a large package such as `compiler/check` the diagnostics appear less than a second after saving. The VS Code extension is in [editors/vscode](editors/vscode) ([ADR 0035](docs/adr/0035-language-server.md), Japanese).

## Packages and imports

```kei fragment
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

```kei fragment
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

More examples are in [`examples/`](examples) (`search.kei` binary search, `ledger.kei` structs and enums, `bank.kei` nested updates, `recursion.kei` recursion and termination, `strings.kei` strings, `wc/` files and arguments, `du/` directory walking and dates, `modules/` package layout, `todo/` and `webserver/` web servers).
To learn Kei step by step, start with [Kei by Example](docs/by-example/README.md): 21 short programs whose proofs and output CI checks (the explanations are in the programs, in English). See the [language reference](docs/03-language.md) (Japanese) for details.

How to put a larger program together is shown by [`examples/shop`](examples/shop), which keeps the orders of a shop, and by [its guide](docs/09-domain-models.md) (Japanese): which part of Kei stands for a value object, an aggregate, its invariants and a repository.

## Standard library

The standard library ([`std/`](std)) is written in Kei too, and every function is proved except for the OS calls in `std/os`, `std/net`, `std/fs`, `std/time` and `std/rand`, and the bundled verified cryptographic code. `Option`, `Result` and the fixed-width integers need no import. The API of every package, with each function's contract, is in [docs/api](docs/api/README.md), generated by `kei doc std -o docs/api` ([ADR 0049](docs/adr/0049-kei-doc.md)).

- **Strings and numbers**: `std/strings` (`split`, `cut`, `trim_space`, `replace_all`, ...), `std/strconv` (strict `parse_int` and `parse_float` that return a `Result`, and `quote`, which always escapes control bytes to prevent log injection) and `std/fmt` (padding and column alignment). There are deliberately no format strings. `std/bigint` has integers of any size, proved equal to the same computation on mathematical integers. `std/decimal` has decimal numbers for money: sums and products are exact, and whoever rounds says to how many places and which way.
- **Fixed-width integers**: `Byte`, `U16`, `U32` and `I32` are `Int` values with a range, usable without an import. Nothing wraps or truncates silently: storing a value in a narrower type is a proof obligation. Wrapping is spelled out (`wrap_u32(x)`, `wrapping_add(a, b)`), and bit operations are functions such as `bit_xor`, `shl` and `rotr`, so operator precedence cannot be misread. A SHA-256 implementation written with `U32` is fully proved. `U64` is a 64-bit pattern that never mixes with `Int`; conversions are explicit (`u64_from`, `u64_to_int`), and a SHA-512 implementation written with `U64` is fully proved too.
- **Floating point**: `F64` holds finite IEEE 754 doubles; `NaN` and the infinities are not values. Every result is proved to be finite, so division by zero and overflow are found with a counterexample just like `Int` overflow, and `==` stays an equivalence relation. `F64` never mixes with `Int`; convert explicitly with `f64_from` and `f64_to_int` ([ADR 0033](docs/adr/0033-f64-finite-values.md)).
- **Arrays and function values**: pass a named function or a lambda (`fn(x: Int) -> Bool { return x > k }`) to `map`, `filter`, `fold`, `any` and `all` in `std/arrays`. The compiler specializes the callee for each function passed to it, so there are no function pointers at run time, and each instance is proved down to "every element of `map`'s result is the function applied to the corresponding input" ([ADR 0028](docs/adr/0028-function-values-by-defunctionalization.md), Japanese).
- **Sorting and comparison constraints**: write `Eq` or `Ord` on a type parameter, as in `fn larger<T: Ord>(a: T, b: T) -> T`, to compare its values with `==` or `<`. Arrays compare with `==` when their elements do ([ADR 0225](docs/adr/0225-arrays-compared-in-code.md), Japanese). No code implements a constraint: types have them by their structure, and a struct or enum declared `struct Version: Ord { .. }` is ordered by its fields in declaration order. `sort` and `sort_by_key` in `std/arrays` are proved, for each instance (`Int`, `Str`, `F64`, structs and so on), to return the elements in order and as a permutation of the input (every element occurs as often) ([ADR 0052](docs/adr/0052-built-in-constraints-eq-ord.md), Japanese). `Hash` also comes from a type's structure, and `hash_of(x)` gives the hash ([ADR 0062](docs/adr/0062-hash-and-generic-maps.md), Japanese). Only types declared `struct Point: Show { .. }` have `Show`, and `to_str(x)` writes them as Kei literals such as `Point { x: 1, y: 2 }`. A type without the declaration cannot become a string, so secrets do not end up in logs by accident ([ADR 0063](docs/adr/0063-show.md), Japanese).
- **Structured concurrency**: `scope s { let t = s.spawn(f, x) ... t.await }` runs pure functions in parallel on a thread pool. Tasks cannot escape their `scope` and always finish before the block exits. Arguments are moved into a task when it is spawned (and copied if they are shared), so tasks cannot race on shared data, and the verifier treats `s.spawn(f, x)` exactly like `f(x)`, so the same contracts as the sequential version are proved. In `scope s cancels { ... }`, `s.cancel()` or a task that returns `Err` cancels the tasks that have not started, and `await` returns an `Option` ([ADR 0182](docs/adr/0182-scopes-that-cancel.md), Japanese). `std/arrays.par_map(xs, f, grain)` runs about 3.6 times faster than `map` on 4 cores ([ADR 0031](docs/adr/0031-structured-concurrency.md), Japanese). Tasks may take capabilities such as `Net` and do I/O, and `s.spawn(serve, io, c)` written as a statement starts a task without a handle that the scope waits for at its end, which is how a server runs one task per connection ([ADR 0045](docs/adr/0045-tasks-with-capabilities.md), Japanese).
- **Channels**: `let ch: Chan<T> = s.channel(n)` connects the tasks of a scope with a channel that holds up to `n` values. Tasks take its ends as `Send<T>` and `Recv<T>` parameters, and only tasks send. The channel closes when every sending task has returned, so `recv()` then returns `None`, and `send` returns `false` once no receiver is left: there is no `close` to forget and no waiting forever for a partner that has gone. The verifier proves that every sent value satisfies `T`. `select` runs whichever of several sends and receives can go on first, and `after_millis(clock, ms)` puts a time limit on the wait. When tasks end up waiting for each other, the program stops with `kei: deadlock` instead of hanging ([ADR 0034](docs/adr/0034-channels.md), Japanese).
- **Shared values**: when the tasks of many connections use one state, such as a stock or a set of accounts, `let bank: Shared<Bank> = s.shared(v)` holds it and `bank.apply(transfer, from, to, amount)` runs a function on it. One function runs at a time, so no task sees half of a change. There is no lock to forget, and the function cannot wait for another task, so a `Shared<T>` alone never deadlocks. What must always hold (no balance is negative) goes into the `where` of the type, and is proved of every function that changes it ([ADR 0197](docs/adr/0197-shared-values-behind-a-lock.md)).
- **Deterministic simulation**: `kei test PATH --simulate -n 10000` runs `main` once per seed on a single-threaded scheduler. Whenever a task deals with another (a channel, `select`, a socket, the clock), the scheduler switches tasks in an order the seed decides. Time is virtual (hours of waiting pass at once, and measured durations are the same on every run), `std/net` becomes an in-memory network whose reads and writes split at random points, and a run that fails is reported with the smallest failing seed and the command that replays it, `kei test PATH --simulate --seed S -n 1`: the same seed gives the same interleaving ([ADR 0059](docs/adr/0059-deterministic-simulation.md), Japanese).
- **Maps and sets**: `Map<K, V>` and `Set<K>` in `std/hashmap` take keys of any type with `Hash` (strings, integers, structs, enums). `std/strmap` (string keys) and `std/intmap` (integer keys) have `Map<V>` and `Set` too. They keep insertion order, and `get` returns an `Option<V>`. The internal invariants (distinct keys, correct probing) and the contracts of `put`, `get` and `remove` are proved. On the word-frequency benchmark they run faster than Go's `map`.
- **JSON**: `parse` in `std/json` rejects invalid UTF-8, duplicate keys and excessive nesting with the offending offset, and `encode` output always parses back to the same value. Numbers keep their text, so nothing is rounded.
- **Cryptography**: `std/crypto` provides SHA-2, HMAC, HKDF, ChaCha20-Poly1305, X25519, Ed25519 and OS randomness. The primitives use bundled, formally verified HACL\* code; HMAC and HKDF are written in Kei and proved. A key or nonce of the wrong length is a proof failure, and a tampered ciphertext returns `None`, so unauthenticated plaintext is never handed out. Old algorithms such as MD5, SHA-1 and CBC are deliberately left out. For verifying certificates, it also provides ECDSA P-256, RSA-PSS and RSA PKCS#1 v1.5 signature verification (RSA keys under 2048 bits are rejected; PKCS#1 v1.5 padding is rebuilt in Kei and compared whole). These are for certificate chains only and are never used for TLS handshake signatures ([ADR 0019](docs/adr/0019-certificate-chain-signatures.md), Japanese). It also provides RSA-PSS signing (`rsa_pss_sign`) for TLS server handshakes. For post-quantum cryptography, it provides ML-KEM-768 and -1024 (FIPS 203: `mlkem768_keygen`, `mlkem768_encaps`, `mlkem768_decaps` and `mlkem1024_*`) and SHA3-256, using bundled, formally verified libcrux code compiled only into programs that use it ([ADR 0026](docs/adr/0026-hybrid-key-exchange.md), Japanese). The post-quantum signature ML-DSA (FIPS 204: `mldsa_keygen`, `mldsa_sign`, `mldsa_sign_random`, `mldsa_verify`; ML-DSA-44, -65 and -87) uses bundled mldsa-native code, proved free of undefined behavior with CBMC. ML-KEM and ML-DSA both match the NIST ACVP test vectors ([ADR 0061](docs/adr/0061-ml-dsa-and-ml-kem-1024.md), Japanese). Keys, shared secrets, plaintexts and random bytes have the secret type `Secret<Str>`: code that branches on a secret, indexes with it, compares it with `==` or prints it is rejected by the type checker (`K0241`). A value that may be public is marked with `declassify`, and `kei cert` and `kei review` put each such place in front of a person ([ADR 0064](docs/adr/0064-secret-values.md), Japanese).
- **Encodings**: `std/encoding` provides hex, base64, UTF-8 validation and percent-encoding. Decoders and validators reject non-canonical input and report the offset of the first invalid byte.
- **Paths, files, time and randomness**: `std/path` handles slash-separated paths without touching the OS. `clean` is proved to always return a clean path and to return a clean path unchanged, so cleaning twice gives the same result as cleaning once. For a path that comes from outside, `local` returns a `LocalPath` only if `..` cannot take it out of the directory. Every `std/fs` operation (`read`, `write`, `stat`, `mkdir_all`, `remove`, `rename`, `list` and more) returns a `Result`, and a failure is an `fs.Error` carrying the operation, the path and a kind such as `NotFound` or `NotEmpty`. Paths containing NUL are rejected before they reach the OS, and there is deliberately no recursive delete. `std/time` puts the unit in every name (`unix_seconds`, `monotonic_millis`, `sleep_millis`) and parses RFC 3339 strictly. `std/rand` uses only the OS's cryptographically secure generator and provides unbiased integers and shuffling ([ADR 0032](docs/adr/0032-path-fs-time-rand.md), Japanese).

Contract strength: every proved function of std and `compiler/...` is put through `kei verify --spec-check` each week, which measures the share of small body mutants that fail to prove (`spec_strength`). The distribution is below; [docs/spec-strength.md](docs/spec-strength.md) has each function's result and the surviving mutants. CI also checks that deliberately wrong implementations of std functions ([tests/wrong](tests/wrong)) all fail to prove ([ADR 0089](docs/adr/0089-tracking-contract-strength.md), Japanese).

<!-- spec-strength:begin -->
| package | functions | 1.0 | 0.75-0.99 | 0.5-0.74 | 0-0.49 | undecided | no mutants |
|---|---:|---:|---:|---:|---:|---:|---:|
| `std/arrays` | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| `std/cli` | 36 | 2 | 0 | 0 | 0 | 0 | 34 |
| `std/encoding` | 28 | 8 | 3 | 1 | 3 | 0 | 13 |
| `std/fmt` | 4 | 0 | 1 | 1 | 0 | 0 | 2 |
| `std/hashmap` | 5 | 4 | 0 | 0 | 0 | 0 | 1 |
| `std/http` | 156 | 8 | 4 | 6 | 46 | 0 | 92 |
| `std/intmap` | 30 | 6 | 2 | 1 | 7 | 3 | 11 |
| `std/json` | 73 | 2 | 1 | 1 | 12 | 0 | 57 |
| `std/log` | 25 | 0 | 0 | 0 | 1 | 0 | 24 |
| `std/math` | 13 | 2 | 1 | 3 | 4 | 0 | 3 |
| `std/path` | 18 | 7 | 3 | 1 | 1 | 0 | 6 |
| `std/strconv` | 22 | 2 | 1 | 3 | 3 | 0 | 13 |
| `std/strings` | 25 | 12 | 1 | 2 | 0 | 3 | 7 |
| `std/strmap` | 33 | 6 | 0 | 1 | 7 | 5 | 14 |
| `std/tls` | 113 | 5 | 3 | 3 | 46 | 1 | 55 |
| `std/x509` | 53 | 1 | 0 | 4 | 4 | 0 | 44 |
| `compiler/check` | 320 | 0 | 2 | 3 | 5 | 1 | 309 |
| `compiler/cli` | 1210 | 1 | 5 | 18 | 70 | 0 | 1116 |
| `compiler/decls` | 33 | 2 | 2 | 2 | 5 | 3 | 19 |
| `compiler/doc` | 50 | 0 | 1 | 0 | 1 | 0 | 48 |
| `compiler/fmt` | 22 | 0 | 0 | 1 | 6 | 0 | 15 |
| `compiler/gen` | 361 | 1 | 1 | 5 | 26 | 0 | 328 |
| `compiler/lex` | 19 | 1 | 0 | 1 | 8 | 0 | 9 |
| `compiler/load` | 65 | 0 | 1 | 3 | 4 | 0 | 57 |
| `compiler/migrate` | 18 | 0 | 0 | 1 | 0 | 0 | 17 |
| `compiler/mono` | 228 | 0 | 2 | 4 | 24 | 0 | 198 |
| `compiler/parse` | 159 | 8 | 1 | 23 | 65 | 0 | 62 |
| `compiler/verify` | 651 | 3 | 2 | 9 | 25 | 0 | 612 |
| `compiler/testrun` | 35 | 0 | 1 | 5 | 4 | 0 | 25 |
| all | 3805 | 81 | 38 | 102 | 377 | 16 | 3191 |
<!-- spec-strength:end -->

## Web server

`std/net` (non-blocking TCP, epoll/kqueue, worker processes) and `std/http` (HTTP/1.1) let you write a robust web server. The request parser and the server's state machine are written in Kei and every function is proved (all of std/http verifies in about 1.5 seconds). Your application is a pure function from request to response, so you can prove and property-test it like any other code.

```kei
import "std/http"

fn route(req: http.Request) -> http.Response {
    if req.path == "/health" {
        return http.json(200, "{\"ok\":true}")
    }
    return http.text(404, "not found\n")
}

fn main(io: Io) {
    var cfg = http.defaults("0.0.0.0", 8080)
    cfg.workers = 4                       // number of prefork workers
    var srv = http.serve(io, cfg)
    while http.running(srv)
        decreases *                       // a loop that need not terminate (only in functions that take a capability)
    {
        let ev = http.next(io, &srv)
        match ev {
            http.Incoming(t, req) => { http.reply(io, &srv, t, route(req)) },
            http.Idle => {},
        }
    }
}
```

- **Robustness**: limits on head and body size, header count and open connections; header-read, idle and write timeouts; keep-alive, chunked bodies, `Expect: 100-continue` and `HEAD`. Inputs that enable request smuggling, such as conflicting Content-Length and Transfer-Encoding, are rejected with 400.
- **Proved properties**: the parser terminates on every input; an accepted method is a token, headers contain only RFC 9110 characters, and the body is within the limit. Serialization never emits an invalid header (no CR/LF injection).
- **APIs that prevent accidents**: static files are served only through a `SafePath` (a refinement type for normalized paths), so directory traversal via `/../` or `%2e%2e` cannot be written. `query_get` returns `Found`, `Missing` or `Malformed`, and `route_match` (such as `/users/:id`) returns an `Option`, so exhaustive `match` prevents missing, malformed or unmatched input from slipping through. The router (`route`, `match_route`) returns the matched route's tag (an enum of the application), 404, or 405 with the methods for the Allow header, so exhaustiveness checking also catches a route left unhandled ([ADR 0056](docs/adr/0056-http-router.md), Japanese).
- **HTTP client**: `http.get(io, url)` and `http.fetch(io, method, url, headers, body, opts)`. Responses are parsed with the same proved parser as the server, enforcing size limits and an overall timeout; calls return a `Result`, with `Err(reason)` on failure. `https://` is supported too, validating the server's certificate against the operating system's root store by default (blocks the calling process).
- **Process model**: one event loop per process, with `workers` processes sharing the listen socket. A supervisor restarts crashed workers, and on SIGTERM workers finish in-flight requests before exiting.
- **One task per connection**: with `http.listen` instead of `http.serve`, each connection taken with `http.accept` gets its own task (`s.spawn(session, io, conn)`), which calls `http.receive` and `http.send` in blocking style. Limits, timeouts and HTTPS go through the same proved state machine, and once the connection is finished, `receive` closes it and returns `None` ([ADR 0047](docs/adr/0047-http-task-per-connection.md), Japanese). Tasks that do I/O run as light tasks on about one OS thread per CPU and, while waiting for a socket, are parked on epoll / kqueue, so at the same degree of parallelism it performs on par with the event loop ([ADR 0048](docs/adr/0048-light-tasks.md), Japanese). When one task computes for long, the others move to a thread that is free ([ADR 0224](docs/adr/0224-light-tasks-move-between-threads.md), Japanese). `examples/webserver` is written this way.
- **Performance**: in a local run (hey, 64 concurrent), one worker served about 96k req/s (Go net/http about 77k under the same conditions; both were client-bound).

There are two examples:

- [`examples/todo`](examples/todo): a JSON API (create, list, read, update, delete) with a small web page that uses it. It shows routing on `/api/todos/:id`, strict JSON input that reports unknown fields and wrong types with status 400, JSON output built with `json.encode`, static files and an access log. The API is a separate package without I/O, so every function is proved, and property tests check it further (every input gets a 2xx or 4xx with a valid JSON body, a created item can be read back, and so on). Run `kei build examples/todo -o todo && ./todo 8080` and open http://localhost:8080/.
- [`examples/webserver`](examples/webserver/main.kei): a minimal server with routing, a query parameter and static files (one task per connection).

See [docs/05-net.md](docs/05-net.md) (Japanese) for the design.

### TLS and HTTPS

TLS 1.3 is being written in Kei and proved; the key schedule, record protection and both the client and server handshakes are in `std/tls`. The cryptographic primitives come from `std/crypto` (bundled verified C).

- **Client**: `tls.dial(io, host, port, roots, timeout_ms)` connects only after validating the server's certificate chain (host name, validity and CA constraints) with `std/x509` ([ADR 0023](docs/adr/0023-x509-validation.md), Japanese), and accepts only Ed25519 and RSA-PSS (3072 bits or more) handshake signatures ([ADR 0019](docs/adr/0019-certificate-chain-signatures.md), Japanese). `tls.system_roots(io)` loads the operating system's root store. `tls.dial_pinned` trusts a pinned Ed25519 public key instead; there is no mode that skips verification ([ADR 0021](docs/adr/0021-tls-protocol-in-kei.md), Japanese). The HTTP client (`http.get`, `http.fetch`) uses this for `https://`.
- **Server**: `tls.identity(cert_pem, key_pem)` loads a certificate chain and private key, and `tls.accept(io, tcp, identity, timeout_ms)` runs the handshake, signing with Ed25519 or RSA-PSS (3072 bits or more) only ([ADR 0025](docs/adr/0025-tls-server.md), Japanese). The `std/http` server serves HTTPS on the same event loop when configured with `http.with_tls(cfg, identity)` (`examples/webserver` switches to HTTPS when passed certificate and key files).
- **Algorithms**: TLS is restricted to TLS 1.3 with AEAD cipher suites ([ADR 0006](docs/adr/0006-tls-and-crypto-policy.md), Japanese). The key exchange uses the post-quantum hybrid X25519MLKEM768 whenever the peer supports it, falling back to X25519 otherwise ([ADR 0026](docs/adr/0026-hybrid-key-exchange.md), Japanese). `tls.key_exchange(session)` reports which one was used.
- **Interoperability**: tested with Go's `crypto/tls` and OpenSSL on both the client and server sides.

## Self-hosting

[`compiler/`](compiler) holds a Kei compiler written in Kei: lexer, parser, package loader, type checker and C backend. Every function in it is proved by `kei verify`, and `kei` itself loads, type-checks and generates C with it. The compiler driver `keic` is built by `kei` and then rebuilds itself; stage 1 and stage 2 generate byte-identical C. `tests/cases/selfhost.json` checks that each piece reads every file in the repository and that `keic` reaches this fixed point.

```console
$ kei build compiler/keic -o keic0           # kei builds keic (fully verified)
$ ./keic0 --trusted -o keic1 compiler/keic   # keic builds itself
$ ./keic1 --trusted -o keic2 compiler/keic   # keic1.c and keic2.c are identical
$ ./keic2 -o hello examples/hello.kei && ./hello
```

`kei` is written entirely in Kei. `kei` itself is the Kei program `compiler/keifront`: `compiler/` runs every command, from reading arguments through loading, type checking, monomorphizing generics, generating verification conditions and proving them with Z3, the verification cache, C generation, the PBT harness and the protocol explorer, to `kei review`, `kei lsp` and `kei mcp` ([ADR 0001](docs/adr/0001-kei-compiler-is-primary.md), [ADR 0071](docs/adr/0071-cli-in-keifront.md), Japanese). New language features go into `compiler/`, and `compiler/` itself can use every language feature. Compiling the seed (`compiler/seed/keifront.c`) with a C compiler produces `kei` (`tools/bootstrap.sh`); the seed is the C that `keifront` generated from itself. The work moved over from the earlier Rust implementation step by step, each step confirmed to produce exactly the same obligations and Z3 scripts, the same C and the same output from every command, and the Rust code was then deleted (roadmap R6, [ADR 0070](docs/adr/0070-rust-removal-plan.md), [ADR 0072](docs/adr/0072-kei-driver.md), Japanese). The implementation is now checked by a record of the examples' obligations and of how arguments are read (`tests/golden`), the regression tests in `tests/cases`, unsound programs that must never verify, and fuzzing with random programs (`tests/fuzz`, roadmap R3, [ADR 0073](docs/adr/0073-compiler-fuzzing.md), Japanese).

## Current limitations

Kei 1.0 is the first version with a [promise of compatibility](docs/07-compatibility.md) (Japanese). We do not know yet of a production service that runs on it. Check these limitations before you use it.

- `Eq`, `Ord`, `Hash`, `Show` and `Json` are the only constraints: there are no user-defined ones.
- A task that does I/O uses one OS thread. For tens of thousands of connections at once, use the event loop of `http.serve`.
- The trusted base is the Kei compiler, Z3, the C compiler and a small C runtime (listed in `kei cert` as `trusted_base`). For programs that use `std/crypto`, the bundled HACL\* code (and libcrux when ML-KEM or SHA-3 is used, mldsa-native when ML-DSA is used) is also included.

See [known limitations in the language reference](docs/03-language.md#既知の制限) (Japanese) for details.

## Why a new language?

The survey is in [docs/01-research.md](docs/01-research.md) (Japanese). In short:

- AI agents close proofs far more often with SMT-based verification (Dafny ~82%) than with interactive provers (Lean ~27%). So SMT is the main engine and Lean is the escape hatch.
- Quint and TLA+ model checking is powerful, but the model and the implementation are separate artifacts. Kei aims to keep both in one source (M4).
- No existing language combines static contract proofs, single native binaries, capabilities, structured concurrency and AI-oriented diagnostics.

## Roadmap

The detailed plan (tracks, dependencies and completion criteria, in Japanese) is in [docs/06-roadmap.md](docs/06-roadmap.md). The compatibility promise from v1.0 on is in [docs/07-compatibility.md](docs/07-compatibility.md) (Japanese). How far Kei meets the conditions for v1.0 today is in [docs/08-v1-readiness.md](docs/08-v1-readiness.md) (Japanese).

- [x] **M0** parsing, type checking, C generation, static single binaries
- [x] **M1** SMT contract proofs, counterexample diagnostics, contract-derived PBT, certificates
- [x] **M2a** arrays, structs, enums, `match`, `spec fn`, recursion with termination proofs, PBT for compound types
- [x] **M2b** package management (`kei.mod` / `kei.sum` / MVS / git), `pub` and imports, standard library
- [x] **M2c** `Str`, `std/os` (files, args, exit codes), memory freed by reference counting
- [x] **M2d** `push` and `inout` parameters; a compiler written in Kei (lexer, parser, loader, C backend, every function proved) that builds itself ([compiler/](compiler))
- [x] **N1–N4** networking: `std/net` (TCP, epoll/kqueue, worker processes), `std/http` (a proved HTTP/1.1 parser and server with limits, timeouts and graceful shutdown), `decreases *` ([docs/05-net.md](docs/05-net.md), Japanese)
- [x] **M2e** the type checker ported to Kei, generics (monomorphized and verified per instance)
- [x] **L3** recursive types (`enum Tree { Leaf, Node(Tree, Int, Tree) }`) and recursive `spec fn`s, with termination proved by value size
- [x] **L4** hash maps and sets (`std/strmap`, `std/intmap`, proved down to the index invariants), structural `==` in specifications, `if` expressions, `[]` typed by its context
- [x] **L5, L5b** fixed-width integers (`Byte`, `U16`, `U32`, `I32`, `U64`) with explicit wrapping and bit operations (SHA-256 and SHA-512 proved)
- [x] **L5c** floating point `F64` (finite values only, with every result proved finite)
- [x] **L6** function values and lambdas (captured by value, specialized for each function passed), `map`, `filter` and `fold` in `std/arrays`
- [x] **S2** `std/path` (normalization proved idempotent), `std/fs`, `std/time`, `std/rand`
- [x] **C1** structured concurrency (`scope`, `spawn`, `await`, cancellation, a thread pool, `std/arrays.par_map`)
- [x] **C2** channels (`Chan`, `Send`, `Recv`, closing on their own, deadlock detection) and `select` with time limits
- [x] **V4** fine-grained capabilities (`Fs`, `Net`, `Clock`, `Rand`, `Env`, `Proc`, `Console`) and a per-function capability list in `kei cert`
- [x] **V1–V3, X2, X8** proof stability measurement, verification cache, spec quality checks, counterexample replay and regression tests, `kei review`
- [x] **V5** modular verification (`opaque spec fn` with `reveal` to hide definitions, ghost `lemma fn`)
- [x] **X3** `kei spec` (the language reference for models and proof patterns, every code block proved) and an agent skill
- [x] **X4** the AI benchmark `bench/ai` (fifty contract-only tasks, scored from certificates)
- [x] **X5** frozen contracts with `kei spec-lock` (contracts, definitions and types recorded in `kei.spec`; any difference stops every command)
- [x] **X6** loop invariant candidates (built from templates and test-run states, checked by the prover, shown with a `fix`)
- [x] **V6** Lean 4 export (`kei export-lean`; obligations proved in Lean count as `proved(lean)`)
- [x] **V9** tested extern contracts (the C implementation is called by property-based tests; `trusted_externs` in the certificate records `tested(n, seed)`)
- [x] **X7** acceptance examples with `example` (proved to follow from the contracts, telling a contradiction from an undecided case, and run by `kei test`)
- [x] **V7** `protocol` with bounded model checking (`kei check-protocol`, shortest counterexample traces, detection of actions never taken and of guards no invariant needs)
- [x] **V8** `actor implements` (a proof that an implementation refines its protocol, and stateful testing with random action sequences)
- [x] **D1, D2, D3** `kei fmt`, diagnostics with source lines and `kei fix`, `kei lsp` and a VS Code extension
- [x] **D4** `kei doc` (API pages with contracts; the standard library's are in [docs/api](docs/api/README.md)) and the tutorial [Kei by Example](docs/by-example/README.md), 21 programs
- [x] **D5** release archives with Z3 and Zig inside, `install.sh` (CI installs them on a bare Linux container and on macOS), a Homebrew formula
- [x] **L8** the language spec `kei spec` with its grammar (EBNF; CI checks that the reference fits in 30 pages), the compatibility promise ([docs/07-compatibility.md](docs/07-compatibility.md), Japanese), a table of removed functions (`compiler/migrate`) from which diagnostics and `kei fix` rewrites are generated, and the language version in `kei.mod`
- [x] **P1** ten benchmarks (numbers, strings, arrays, structs, recursive data, hash maps, JSON, HTTP) with C and Go versions, a CI warning on a 10% slowdown, and a [results table](bench/README.md#results) refreshed on every push to `main`
- [x] **P2** fewer reference count operations (borrowed `match` bindings, moves at last use, taking a field out and putting it back, static buffers for array literals with known elements), and a counter for them (`-DKEI_RC_STATS`)
- [x] **P3** small buffers reused from free lists whatever their element size (`trees` 24% faster; the geometric mean of the benchmarks with a C version is about 0.9 times C)
- [x] **P4** boxes of recursive types laid out as a reference count and the value alone (`trees` at about 1.4 times C)
- [x] **P5** four benchmarks that share values and update them (an editor with undo, graph searches, a tree that keeps its versions, nested structs), with the number of copies in the [results table](bench/README.md#results)
- [x] **P6** nested assignments (`c.teams[t].people[p].pay = v`) write in place when nothing on the way is shared (`nested` from 0.55 s to 0.01 s, as fast as Go)
- [x] **P7** faster trees: unchanged subtrees share their box, and nodes are smaller and packed together (`versions` at about 1.1 times Go, `trees` faster than C)
- [x] **X12** property-based tests that ran fewer cases than asked are not reported as passed, and do not count as evidence in `kei cert` or `--allow-tested`
- [x] **X13** changes to specs, public contracts, `extern`s, capabilities, the verifier, the runtime, the seed or CI fail a CI status until a person adds the label `human-approved`
- [x] **X16** review levels chosen in `kei.review`: trust (automatic when everything is proved and nothing is left for a person to read), normal (approve on a confirmation card), strict (approve after reading the diff)
- [x] **X15** an AI agent summarizes the `kei review` items, and a person approves on a confirmation card (`kei review --summary` checks that the summary cites every item)
- [x] **V20** an obligation that the solver leaves open is asked again in other ways, so that finding a proof depends less on luck (264 programs written by AIs are proved in a seventh of the time)
- [x] **V17** a row of `if`s or `match`es no longer multiplies the proof obligations (with seven `match`es of three arms, from 8,747 to 17)
- [x] **V22** that a value satisfies its type is to be proved only where a `where` says something of it (passing on a recursive value, such as JSON, no longer adds an obligation that always holds; `compiler/cli` has half as many)
- [x] **V18** the solver is given only the definitions and types that an obligation names (a wrong contract gets its counterexample within a second even when its package has trees and lists)
- [x] **V19** `==` on lists and trees is the equality of the prover (`b == a` and `size(a) == size(b)` follow from `a == b` without a lemma)
- [x] **V23** the result type of a `spec fn` is proved, and known wherever the function is used (the size or the height of a tree can be a `Nat`, and no lemma has to say that it is not negative)
- [x] **V21** a function that the solver cannot decide is run as well, to tell wrong code from a proof that lacks a fact (of 101 programs broken in one place, 100 now get an input that breaks the contract)
- [x] **V16** CI finds the packages to prove under `std/` and `compiler/` by itself and fails when any certificate is missing (exceptions are listed with a reason)
- [x] **V14** The update expression `b with { accounts[i].balance = v }` replaces parts of a value, in contracts and in code, so one `ensures` says what changes and that nothing else does
- [x] **V13** proofs stop at a Z3 resource limit instead of a time limit, so the same Z3 version gives the same verdict on every machine
- [x] **V15** contract strength (`--spec-check`) is measured weekly, and CI checks that deliberately wrong implementations fail to prove
- [x] **L10** `for i in lo..hi`: sugar for a `while` that needs no range invariant and no `decreases`
- [x] **S11** stronger contracts for `split`, `fields`, `cut` and `index` in `std/strings`; `std/math.checked_add` and the MCP tool `kei_doc`
- [x] **D14** no name breaks a program (a variable `result` or a field `int` builds, and the names that the compiler makes up never collide with yours)
- [x] **D15** `kei test` never fails a correct function over an input that it can say nothing about (its contract needs more than 64 bits, it breaks a `where`, or it does not end); it counts such inputs by reason and goes on
- [x] **D16** a `spec fn` can simply `return None` or `[]`, `_` can stand for any number of values that are not needed, and a counterexample writes enum values as a program does: `Some(3)`
- [x] **D17** `kei run app -- a.csv` gives the program its arguments, `kei verify` lists only the functions of the package itself, and a call such as `min(..)` of a standard function gets a fix that adds the `import`
- [x] **L11** `break` and `continue`; what holds after a loop is proved for the ways out by a `break` as well
- [x] **L12** `struct Span { lo: Int, hi: Int } where self.lo <= self.hi`: a type can state a condition on several fields. Loops that use the maps of the standard library no longer need the invariant `strmap.ok(m)`
- [x] **V24** averages, percentages, distances and other everyday `F64` arithmetic are proved to be finite within seconds, from the size of the values
- [x] **V25** a tree that holds its children in arrays, such as JSON or a syntax tree, can be walked by a recursion inside `for x in xs`: `decreases t` is all it takes to prove that it ends
- [x] **V26** every generic function of `std` is proved at least once in CI; a type parameter that is neither in a parameter nor in the result, which no call could decide, is an error where it is declared
- [x] **P9** `kei verify` on a package of the compiler that was verified before takes less than a second (2.0 s to 0.85 s for the largest, `compiler/cli`): values that are only read no longer touch their reference counts, and the cache keys are made from the program itself
- [x] **V27** the 49 externs that work on files, connections and processes are tested as well, by kei's own tests, which compare them with a model; the certificate names the test
- [x] **V28** `kei test` runs functions with `inout` parameters as well and shrinks an input that breaks their contract; `kei verify` runs their counterexamples
- [x] **V29** a `forall` in a contract may use functions, and structs that hold strings and arrays can be sorted, without the proof giving up
- [x] **S12** `strconv.parse_float` reads the nearest `F64` from text; it is written in Kei, without the C library
- [x] **L13** `struct Config: Json { name: Str, port: Port }`: a type can be read from JSON and written as JSON. What was read satisfies the `where` of its types, and an error says where it is: `db.pool: expected an integer, found a string`
- [x] **L14** `json.schema()` makes the JSON Schema of a type. Comments become descriptions and a `where` its limits, so the tools for an AI model need no schema written by hand
- [x] **S13** `std/cli`: write a struct for the arguments and `cli.parse` returns it. `--help` comes from the types and comments, and the value satisfies the `where` of its types
- [x] **S14** `std/log`: logs with named values (logfmt or JSON). Every event is proved to be one line whatever its values hold, and a `Secret` cannot be logged
- [x] **S15** `fs.next_line`: read a large file with the memory of one line. No file stays open between two lines, so none can be left open
- [x] **S16** `arrays.sort` sorts a million integers in about 0.1 s, and it is proved that the result is in order and holds the same elements
- [x] **S17** `for e in strmap.entries(m)` loops over a map, and the array can be sorted; with `strmap.get_or` and `math.saturating_add` a counting loop takes two lines
- [x] **L15** `for x in xs` and `for i, x in xs` go through an array. A call that changes a variable can stand where its value is needed: `match f(&x)? { .. }`
- [x] **L16** A loop that only counts needs no invariants and no `decreases`: the prover reads from its body how far a variable moves in a round, and from its condition where it stops
- [x] **L17** Arrays of arrays: `[[Int]]` needs no struct around the rows. `g[y][x] = v` changes one cell in place, and a refinement as in `[[Nat]]` holds at every level
- [x] **L18** a place inside a variable can be passed to an `inout` parameter, as in `count(&r.paths, p)`; it is changed where it is, and nothing is copied unless it is shared
- [x] **L19** `?` can stand inside an expression, as in `Ok(Point { x: read(a)?, y: read(b)? })`, and the other arguments can read the variable that a call changes, as in `put(&m, k, size(m))`
- [x] **L20** `match op { '+' | '-' => 1, _ => 0 }`: a `match` can name numbers, characters and strings, and naming a value twice is an error
- [x] **L21** a call that changes a variable can stand inside an expression too, as in `Ok(Neg(expr(&p)?))`; everything is computed, and proved, from left to right
- [x] **S18** the public functions of std, looked over before v1.0: `arrays.index_of` returns the first place as an `Option<Int>` for any element type with `==`, `tls.write` returns a `Result`, and `fs.read_at` never reads more than it was asked for
- [x] **V30** `old(p)`, the value a parameter had on entry, also stands in loop invariants, in `assert` and in the arguments of lemmas, so no copy is made only for a proof
- [x] **V31** no array or string is longer than 2^48, so `len(xs) + 1` and `2 * i + 1` are proved not to overflow without a condition
- [x] **L22** `Never`, the result type of a function that ends the program: nothing has to follow `os.exit(io, 1)`, and the prover knows that nothing does
- [x] **S19** `arrays.pop(&xs)` and `arrays.truncate(&xs, n)` take elements from the end of an array without copying the rest, so a plain array serves as a stack or a heap
- [x] **S20** `core.map_err` changes the error of a `Result` before `?`; `math.checked_mul_f64` and the like compute with floats of any size and return `None` when the result is too large
- [x] **V32** in a function that cannot be proved, only one obligation is searched for long: verifying a loop without its invariant went from 55 to 6 seconds in our example, and the missing `i < len(xs)` is now suggested
- [x] **L23** `opaque struct` keeps the fields of a struct to its package, in code and in proofs, so a package can change them without breaking the code or the proofs of others; the maps and connections of std are opaque
- [x] **C5** a `scope` that cancels tasks says so (`scope s cancels { ... }`), so adding a task that returns a `Result` no longer changes the types of the other `t.await`
- [x] **V33** functions with several statements can be passed to `arrays.map(xs, f)` or `core.map_err(r, f)` and proved: a call in the code has the value that a contract means by the same call
- [x] **D19** errors for easy mistakes say what to write (`f64_from(n)` for `to_f64(n)`, `fs.Dir` for `Dir`, the type at the `let` for `cli.parse<Args>(..)`)
- [x] **D20** errors met while using the released version say what to write (a missing `,` between `match` arms, `with { a: v }`, `io.fs`); a `capability` in use is no longer called unused
- [x] **S21** clearer names in std before v1.0: `core.ok_or` makes an `Option` a `Result`, `os.env` gives an `Option<Str>`, and files are only in `std/fs`; an old name is an error that says what to write
- [x] **D21** `kei test` ends soon on a contract with a `forall` over every integer, and says why it could not check it
- [x] **D22** errors about what other languages write (`let Some(x) = ..`, `if let`, `+` between arrays) say what to write; `checked_sub` and `checked_mul` in `std/math`
- [x] **D23** a pattern such as `Some(None)`, which names a field like a variant of its type, is an error (it matched every value)
- [x] **V34** an arm of a `match` after a `_` no longer lets a false contract be proved
- [x] **L24** patterns inside patterns (`Some(Ok(x))`, `Some(None)`); a missing arm is shown as a pattern
- [x] **L25** `return` and `?` in the branches of a `match` that gives a value (`let v = match r { Ok(v) => v, Err(_) => return 0 }`)
- [x] **S22** Integers of any size in `std/bigint` (arithmetic, powers, comparison and text, proved equal to the same computation on mathematical integers)
- [x] **S23** Decimal arithmetic in `std/decimal` (no digits lost, rounding always written out; [ADR 0190](docs/adr/0190-decimal-numbers.md))
- [x] **V36** A function that looks inside an `opaque struct` is always proved again when its body changes (a remembered proof could be reused)
- [x] **P11** A `let` that only proofs read is not in the program: `let before = xs` copies no array ([ADR 0192](docs/adr/0192-locals-that-only-proofs-read.md))
- [x] **L30** A function that an imported package passes as a value is always its own (one with the same name in the program was called instead)
- [x] **S24** A `BigInt` or `Decimal` of up to 18 digits is computed without an array
- [x] **L27** `const` names a value (`const MAX_BODY: Int = 8 * 1024`), for code and contracts alike ([ADR 0191](docs/adr/0191-constants.md))
- [x] **D24** The rules of a business in the shape of domain-driven design: the example [`examples/shop`](examples/shop) and [how it is made](docs/09-domain-models.md) (Japanese)
- [x] **L26** An `opaque struct` can have `==`, `to_str` and JSON, and a type can name the functions that do them (`Show(text)`)
- [x] **L28** A variant can be passed as a function (`core.map_err(r, Refused)`)
- [x] **L29** A function that takes capabilities or `inout` arguments can be passed to another (`load: fn(Fs, S, Id) -> ..`)
- [x] **V37** A lemma can take a function, and `std/arrays` has the sum of an array and its lemmas (`sum_of`, `sum_push`, `sum_set`)
- [x] **C6** Tasks share a value (`Shared<T>`, `apply`): no lock can be left held, and no two can deadlock
- [x] **S25** Checksums (`crc32` and `adler32` in `std/hash`) and numbers in a fixed number of bytes (`be_bytes`, `le_int`, ... in `std/encoding`), for file formats and protocols
- [x] **S26** Reading a file in pieces, cutting it off, and waiting until it is on the disk (`reader`, `truncate` and `sync` in `std/fs`)
- [x] **S27** Receiving an HTTP body in pieces, with typed reasons for a failure (`open` and `read` in `std/http`)
- [x] **S28** Putting an element into the middle of an array and taking one out (`insert` and `remove` in `std/arrays`)
- [x] **S29** Functions that never leave a directory, whatever name a client sends (`read_beneath` and others in `std/fs`), and files that stay open while they are read
- [x] **S30** Bodies that come and go in pieces in the HTTP server (`receive_part` and `send_part` in `std/http`)
- [x] **X22** Hidden tests with hostile input in the AI benchmark (`08-share`, and tests marked `@hostile`)
- [x] **D25** A test counts when only a loop invariant could not be judged, and `kei test --json` says why a function ran fewer cases and what to do
- [x] **L32** `?` and `f(&x)` to the right of `&&` and `||`, variants without their package in patterns, and `type Table = [U32]`
- [x] **V38** The prover knows that the fields a loop leaves alone keep their values, without an invariant
- [x] **V39** The ranges of `F64` results are computed from the numbers in types and contracts
- [x] **L33** An arm of a `match` statement can be one statement without braces (`None => return,`), and the result of `is` can be compared without parentheses
- [x] **V40** Proofs about recursive `spec fn`s need fewer lemmas: the definitions are opened only at the calls that the question names
- [x] **D26** An error about a name that a package, a struct or an enum lacks lists the names that it has, and one about a `spec fn` in code names the function that computes it
- [x] **L34** two places of one variable can be passed in the same call where they part at a field (`pay(&s.bank, &s.clients[i], 5)`)
- [x] **L35** `println(io, x)` prints any struct, enum, array or `Option` that has `Show`; an array has it when its elements do
- [x] **L36** `break` and `continue` can stand where a branch gives a value, as `return` can: `let line = match os.read_line(io) { os.Line(l) => l, os.EndOfInput => break }`
- [x] **L31** `?` in the branches of an `if` or a `match` in the middle of an expression (`return Ok(match a { Some(s) => Some(num(s)?), None => None })`)
- [x] **P12** Faster first builds: the solver is not asked again what was already shown, and only the functions of the cryptographic libraries that are used are compiled (50 s to 6.8 s for the ray tracer of the AI benchmark)
- [x] **P13** Faster channels: a task that is woken goes on in the thread that woke it, and threads that are free take over work (300,000 values, one at a time, took 11.4 s on 4 cores and now take 0.18 s; [ADR 0224](docs/adr/0224-light-tasks-move-between-threads.md), Japanese)
- [x] **L39** Arrays are compared with `==` in code too
- [x] **S32** The largest and smallest element, the reverse and a binary search of an array, and the values of a map
- [x] **V43** A condition that is not proved names the part that does not hold
- [x] **D27** Warnings for results that nothing uses (a bare `push(xs, 3)`, a `Result` nobody looks at) and for locals that nothing reads
- [x] **D28** An error about a form of another language (`Color.Red`, `range(3)`, `0..=n`, tuples, methods) says how Kei writes it
- [x] **D29** `kei build` and `kei run` give the warnings too, and `kei doc` shows a definition that contracts use even when an `opaque struct` has fields of the same names
- [x] **L40** Integers can be written `0xFF`, `0o644` and `0b1010`
- [x] **D30** `kei fix` turns what is written by habit (`out.push(x)`, `strings.trim(s)`, `Entry { key, value }`) into Kei that does the same
- [x] **L41** An arm of a `match` that stands on a line of its own needs no `,`
- [x] **V44** A change inside an element, as in `t[i][j] = e`, is known to leave the rest of the element as it was
- [x] **L42** A loop such as `while i < n || j < m` needs no `decreases`
- [x] **V45** Counting in an inner loop with a fixed range such as `0..3` needs no invariant for its bound
- [x] **R7** checks of what no proof covers: `kei test --erased` also runs each input in the code without run-time checks and compares the results, and CI has `kei` built with gcc, clang and zig write the same seed
- [x] **D13** three points left from a trial: `kei fix` also drops `main`'s result type and rewrites `con.println(x)`, a counterexample to a later `ensures` that breaks an earlier one when run says so, and `install.sh` points to `KEI_VERSION` when it cannot find the newest release
- [x] **D18** a forgotten `import` is named in the error and `kei fix` adds it; a call written as a method, `xs.len()`, becomes `len(xs)`
- [x] **D12** a function named like a built-in (`push` and the like) gets one error that says so
- [x] **D11** a warning (`K0242`) for private types and functions that nothing uses
- [x] **D10** the ledger example chains its calls; the spec gains an example with two `inout` parameters and a rule for choosing between a refinement type and an `if`
- [x] **D9** a run that fails at another line is no longer called a reproduction; a failed `ensures` names the false operand and the `return`; failures in loops and in recursive functions get hints that fit them
- [x] **D8** long strings and arrays in counterexamples show their first and last items; the first-run wait while Zig builds its C library is measured, announced, and done ahead by `install.sh`
- [x] **X11** property-based tests enumerate small inputs in order before random ones, and show inputs rejected by `requires` separately from the cases
- [ ] **S5, S6** (in progress) `std/crypto` (bundled HACL\*), `std/x509`, TLS 1.3 client and server, HTTPS, and the post-quantum hybrid key exchange X25519MLKEM768, ML-KEM-768 and -1024 (bundled libcrux), ML-DSA (bundled mldsa-native) and the secret type `Secret<T>` are done; AES-GCM and SLH-DSA wait for a portable verified C implementation
- [x] **C3** I/O inside tasks and one task per connection (light tasks, `examples/webserver`)
- [x] **C4** deterministic simulation (`kei test --simulate`, a virtual clock, an in-memory network)
- [x] **M4** Model checking for `protocol` state machines and conformance checking with `actor implements` (roadmap V7, V8, V11)
- [x] **M5** MCP server (`kei mcp`), export of proof obligations to Lean 4, and an AI benchmark for the "spec → AI implementation → verification" loop (`bench/ai`, roadmap X4)

## Development

Kei is developed mostly by AI (Claude). AI writes most of the code, proofs, tests and documentation; people review design decisions and the changes that touch what the proofs rest on. A pull request that changes the frozen spec, a public contract, an `extern`, a capability, the verifier, the runtime, the seed (unless CI rebuilds it from the seed of the base) or CI does not pass CI until a person adds the label `human-approved` ([ADR 0090](docs/adr/0090-changes-that-need-approval.md)). The person reads an AI-written summary of the `kei review` items on a confirmation card and approves there ([ADR 0093](docs/adr/0093-review-summary-card.md)). `kei.review` chooses how much a person sees, at one of three levels: a change that is fully proved and leaves nothing for a person to read passes without a person (trust), recorded with the label `human-review-skipped` and in the merge commit; an ordinary change is approved on the card (normal); and an important one is approved after reading the diff (strict) ([ADR 0094](docs/adr/0094-review-levels.md)).

We track the share of merged PRs eligible for `trust` each week. For reviews without a recorded level, we estimate eligibility from approval requirements and the presence of a “Read these” section. See the [per-PR breakdown](docs/trust-rate.md). Changes that something other than a proof settles are kept off the reading list: a package that `kei __regen` rebuilds from std, the documents or the runtime; a seed that CI rebuilds byte for byte from the approved seed of the base; and a new use of an `extern` of std that was approved before ([ADR 0097](docs/adr/0097-settled-without-a-reader.md)).

<!-- trust-rate:begin -->
| Merged PRs with a CI review | Trust eligible |
|---|---:|
| Recorded (review-level) | 2/107 (1.9%) |
| Estimated (no review-level) | 26/138 (18.8%) |

| Blocker (PRs, may overlap) | Recorded level | Estimated level |
|---|---:|---:|
| `contract_added` | 80 | 91 |
| `helper_open` | 84 | 43 |
| `uncovered_file` | 100 | 0 |
| `behavior_open` | 50 | 47 |
| `read_item` | 24 | 37 |
| `trusted_base` | 57 | 4 |
| `io_changed` | 34 | 25 |
| `unproved_obligation` | 53 | 1 |
| `contract_changed` | 34 | 17 |
| `extern` | 12 | 31 |
| `ci` | 27 | 2 |
| `capability_added` | 1 | 0 |
<!-- trust-rate:end -->

```bash
kei build compiler/testrun -o target/testrun && target/testrun   # every case in tests/cases/*.json (proofs, PBT, builds, error codes, self-hosting)
kei --smt examples/verified.kei                    # show the generated SMT scripts
KEI_TRACE=1 kei build examples/hello.kei           # show the time of each step of a build
KEI_NO_CACHE=1 kei verify compiler/...            # prove everything from scratch without the verification cache
kei verify std/strmap --stability 5 --timeout 3000 # prove 5 times with different seeds and fact orders; report unstable functions (of any number of packages; --shard 1/2 and 2/2 split the functions between two runs)
kei verify examples/bugs.kei --save-regressions    # run each counterexample and save confirmed failing inputs as regression tests
kei verify examples/search.kei --spec-check        # report contradictory requires, trivial ensures and mutants that still verify
kei build tests/fuzz -o target/fuzz && target/fuzz run --kei kei 1 1000 target/fuzz-run  # check the compiler and the verifier on 1,000 random programs (fuzzing)
```

```
std/                            bundled standard library (Kei; std/core, std/math, std/arrays, std/strings, std/strconv, std/bigint, std/decimal, std/hash, std/fmt, std/strmap, std/intmap, std/hashmap, std/json, std/cli, std/log, std/encoding, std/http, std/tls and std/x509 are proved; std/os, std/net and std/crypto include trusted externs)
compiler/                       the Kei compiler written in Kei (fully proved)
compiler/seed/keifront.c        the C that keifront generated from itself (tools/bootstrap.sh builds kei from it)
runtime/                        the C runtime for generated programs
tests/cases/                    declarative test cases (run by compiler/testrun)
tests/fuzz/                     compiler fuzzer (checks output and proofs on random proved programs)
tools/                          bootstrap and release archives (reproducible, with an SBOM)
```

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Issues and discussions are welcome in English or Japanese.

## License

Licensed under either of [MIT](LICENSE-MIT) or [Apache License 2.0](LICENSE-APACHE) at your option.
