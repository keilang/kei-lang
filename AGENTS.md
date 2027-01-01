# AGENTS.md — writing Kei as an AI agent

Kei proves your code correct with an SMT solver. You write the contract (what the function must do); the compiler proves the body meets it, and refuses to build if it cannot. This page is the short version of what you need. Run `kei spec` (MCP resource `kei://spec`) for the complete language reference written for models, with worked proof patterns; every example in it is proved. To change Kei itself (the kei-lang repository: the compiler, `std/` or these documents), also read `CONTRIBUTING.md` for the tests to run and the generated files to rebuild.

## The loop

1. If modifying existing code, save a baseline certificate first: `kei cert <path> > old.json`.
2. Write the function signature and contract first: `requires` (what callers must guarantee) and `ensures` (what the function promises; `result` refers to the return value). Add `example` declarations for the concrete cases a human will check against the requirements: `kei verify` proves that the contracts decide each one, and says whether a failing example contradicts the contracts or is merely not decided by them.
3. Write the function body.
4. Run `kei check <path> --json` and fix errors until there are no diagnostics. A diagnostic may carry a `fix` (edits that replace a range with text); `kei fix <path>` applies them one at a time and keeps only those that reduce errors. It repairs only the errors of this step, and only when the intent is clear (syntax from other languages, misspelled names, a missing `Io` argument or `decreases` clause).
5. Run `kei verify <path> --strict --json` (or set `KEI_STRICT=1`). A refuted obligation (`K0301`) carries a **counterexample** (concrete values of arguments and local variables), and `kei verify` runs the function on it and on generated inputs, as it does when the solver cannot decide an obligation (`K0302`): `replay.status` is `reproduced` when running the function actually breaks the contract (fix the code; `replay.input` gives a failing input), or `not_reproduced` when it does not (the code is likely right and the proof lacks a fact; strengthen the loop invariant instead of changing the code), or `fails_elsewhere` when the run fails at another line first (fix that failure, then verify again), or `not_run` when it cannot be run, as in a function that takes a capability (read the body on the counterexample yourself). For a function with loops, the first error may carry a `suggestion` of loop invariants that the prover has shown to hold; with `proves: true` it comes with a `fix` whose edits insert them (make these edits yourself: `kei fix` does not touch failed proofs). Add `--save-regressions` to keep confirmed failing inputs; `kei test` runs them first. Before relying on a hard proof, run `kei verify <path> --stability 5 --timeout 3000`, which proves it again with other solver seeds, other fact orders and a lower limit: a function that is proved in only some runs can fail after an unrelated change or with another version of Z3, so split it or add intermediate `assert`s. Then run `kei verify <path> --spec-check --json` to check the contract itself: contradictory `requires` (`K0304`) make every proof vacuous and must be fixed; an `ensures` that follows from `requires` and the types alone (`K0305`) or a body mutation that still verifies (`K0306`) means the contract does not pin the behavior down: strengthen the contract, or explain in the PR why the mutant behaves the same. An `ensures` that no result can meet (`K0308`) can only be proved by never returning, and the code after each call to it is then proved vacuously; fix it unless the function is meant never to return. An `example` whose assertions hold whatever arguments its calls pass (`K0309`) only restates the contracts: assert the exact outcome instead.
6. Run `kei test <path> --strict --json` to execute property-based tests generated from the contracts against the compiled binary. It also explores every `protocol` (state machine); `kei check-protocol <path> --json` does only that and takes `--depth N`. A broken invariant (`K0232`) comes with the shortest trace of actions; an action never taken (`K0233`) means nothing about it was checked; a guard that no invariant needs (`K0234`) suggests a missing invariant; invariants not proved by induction (`K0240`) are known only for the explored states, so strengthen them until every action keeps them. Each `actor A implements P` runs random action sequences on `P` and the actor side by side; a view (its `refines`) that parts from `P`, or a failing action, is `K0236` with the shrunk trace. `kei verify` proves the same property for every state.
7. Run `kei build <path> --strict` (succeeds only when every function is proved).
8. Run `kei fmt <path>` to format files in place into the single standard layout (only white space changes; tokens and comments stay intact; CI enforces `kei fmt --check .`).
9. Before handing work back, generate a new certificate and compare it with the baseline: `kei cert <path> > new.json` and `kei cert --diff old.json new.json`.
10. Run `kei review --markdown` and include its output in the pull request description. It lists what the reviewer needs to read (changed contracts and spec definitions, lowered assurance, escapes, unproved code) and marks proved implementation changes under unchanged contracts as machine-checked only where the contract decides the result. A changed body under a contract that allows other results (`behavior_open`), a changed helper reached from such a contract (`helper_open`), and a changed body that takes a capability (`io_changed`) are listed for a reader, since a proof cannot show that their behavior stayed the same. Explain every item under "Read these" in your own words; a contract that decides the result keeps the list short. Changes listed under "Needs a person's approval" (frozen specs, public contracts, externs, new capabilities, the verifier, runtime, seed, CI, or the code of `kei review` and the certificates) keep the `human-approval` status failing until the label `human-approved` is added. Follow the skill `.claude/skills/kei-review-summary`: summarize every item, citing its id (`[A1]`, `[R1]`), check the summary with `kei review --summary FILE --require-summary`, put it in the pull request description between `<!-- kei-summary -->` and `<!-- /kei-summary -->`, and show it to a person on a confirmation card. Add the label only when the person chooses to approve on that card or says so in their own words, never on your own judgment, and never merge while the status fails. When the repository has a `kei.review`, `kei review` also gives the review level: at `trust` no person's review is needed (end the merge commit message with `Human-Review: skipped (trust mode)`), and at `strict` the person reads the diff and adds the label themselves.

When using the MCP server (`kei mcp`), use the tools `kei_check`, `kei_verify`, `kei_test`, `kei_check_protocol`, `kei_cert`, `kei_build`, `kei_fmt`, `kei_fix`, `kei_review`, `kei_explain` and `kei_doc` (the contracts of a package, such as `std/strings`) instead. Every MCP tool runs in strict mode (`--strict`) with `--json` output, and paths must stay inside the server's startup directory.

## Rules that prevent accidents

- **Never weaken a contract to make a proof pass.** A contract is the specification someone reviewed. If you believe the contract is wrong, say so and stop; do not edit it silently.
- **Do not use escape hatches.** `--no-verify`, `--allow-tested`, raising `--timeout` above the default (10000 ms), and `extern fn` all lower the guarantee and are recorded in `kei cert`. `kei_build` in `kei mcp` does not expose them.
- **Always run in strict mode** (`KEI_STRICT=1`, or `--strict` on `check`, `verify`, `test`, `build` and `cert <path>`): it refuses `--no-verify`, `--allow-tested`, raised `--timeout` and protocol bounds below the defaults (`K0601`), and requires every `property` declaration to be proved (`K0602`).
- **Frozen contracts are not yours to change.** When a package has a `kei.spec` (or `NAME.spec` beside a file), `kei spec-lock` has frozen what it promises: public contracts (parameter names included), public spec fns and types, properties, examples, protocols, and every definition and type they use; every command stops with `K0604` if they differ. Change the implementation and the proof only. Never run `kei spec-lock`, and never edit or delete the `.spec` file: if the contract itself must change, stop and ask a human. You may add a `decreases` clause and private helpers.
- **Compare certificates before finishing:** capture `old.json` before editing, then run `kei cert <path> > new.json` and `kei cert --diff old.json new.json` afterward. A lowered assurance level, a removed public function, `property` or `example`, a new escape or a new trusted `extern` fails (`K0603`). So does removing any other function when something you added or rewrote is proved less than it was. Contract changes are listed for human review.
- **A nonlinear fact the solver cannot decide can be proved in Lean 4.** When a `K0302` diagnostic carries `lean`, `kei export-lean <path>` writes the obligation as a theorem; prove it in `Proofs.lean` (only `import KeiObligations`; no `sorry`, `axiom`, new syntax, attributes or `set_option`), and `kei verify` checks it with Lean (`KEI_LEAN`) and counts it as `proved(lean)`. Try splitting the proof with `assert`s and lemmas first: `proved(lean)` ranks below `proved`, and a Lean toolchain becomes part of the build.
- **If a counterexample looks impossible, strengthen the loop invariant.** About modified variables the prover knows only how far counters moved and what the loop `invariant`s state. Add the missing facts (prefix properties, how variables relate, what has been seen so far).
- **When a proof gets stuck, simplify the implementation** before adding more proof annotations. Straight-line code with small helper functions proves faster and more reliably than one large function.
- **Keep contracts closed and local:** each function's `ensures` should state what callers need solely in terms of its own arguments and `result`.

## Language in one screen

```kei
import "std/json"
import "std/math"                    // packages: a directory of .kei files; `pub` exports

type Port = Int where 1 <= self && self <= 65535   // refinement type

struct Account { id: Int, balance: Int }           // value types: copies never alias
struct Span { lo: Int, hi: Int } where self.lo <= self.hi   // holds of every Span; proved where one is made, passed, returned or stored
struct Config: Json { port: Port, note: Option<Str> }       // `let c: Config = json.decode(text)?` reads one, `json.encode(c)` writes it
enum Tx { Deposit(Int), Withdraw(Int), Freeze }
struct Pair<A, B> { a: A, b: B }                   // generics; type arguments are inferred
// Option<T> (Some/None) and Result<T, E> (Ok/Err) need no import;
// `let v = f()?` returns Err/None early from the function

spec fn sorted(xs: [Int]) -> Bool {                // only usable inside contracts
    return forall i in 0..len(xs): forall j in i..len(xs): xs[i] <= xs[j]
}

fn max_of(xs: [Int]) -> Int
    requires len(xs) > 0
    ensures forall i in 0..len(xs): xs[i] <= result
    ensures exists i in 0..len(xs): xs[i] == result
{
    var best = xs[0]
    for i in 1..len(xs)
        invariant forall j in 0..i: xs[j] <= best   // what the loop has established so far
        invariant exists j in 0..i: xs[j] == best
    {
        best = math.max(best, xs[i])
    }
    return best
}

fn main(io: Io) {                                   // I/O needs the Io capability, which only main receives
    println(io, max_of([4, 8, 2]))
}
```

Loops: go through a range with `for i in lo..hi`, and through an array with `for x in xs` or, where an invariant needs the index, `for i, x in xs`. Every other loop is a `while`. The prover knows the range of `i`, how far counters (`n = n + 1`) and the lengths of arrays have moved, and that `while i < n` ends: write an `invariant` only for the rest, and `decreases` only if the condition compares no `Int`s. `break` and `continue` work in both: the invariants must hold at a `continue`, but not at a `break`.

Things the prover always checks automatically: integer overflow (64-bit `Int`), finite `F64` results, division by zero, array and string bounds, `match` exhaustiveness, refinement types, callee `requires`, and termination (`decreases`) of loops and recursion.

Recursion over data: recursive enums (`enum Tree { Leaf, Node(Tree, Int, Tree) }`) and recursive `spec fn`s are supported. Annotate a recursive function with `decreases t` on the value and recurse only on subvalues extracted by `match`. Prove inductive properties with a lemma—a function with the same `decreases` whose `ensures` states the property—and call it where the property is needed (see `tests/recursive/bst.kei`).

Lemmas and hidden definitions: a `lemma fn` takes data, returns nothing, and speaks of mathematics: an `Int` is any integer, and nothing overflows. Call it as a statement (`sum_formula(n)`) and its `ensures` holds from then on. Lemmas can call `spec fn`s, need `decreases` to recurse (that is induction), and are erased from the compiled program. An `opaque spec fn` hides its body from the prover: callers that only pass the property on prove faster, and a function that needs the definition writes `reveal name` before the point where it is needed. When a proof fails because of a hidden definition, the hint says which `reveal` to add (see `tests/modular/ok.kei`).

Conditionals, empty arrays and equality: `if c { a } else { b }` (the `else` is required) and `match b { true => ..., false => ... }` work everywhere, including `spec fn` bodies. `[]` takes its type from where it is used (`var xs: [Int] = []`). In contracts, `==` and `!=` compare any two values of the same type structurally; in code they work on types with `Eq` (`Int`, `F64`, `Bool`, `Str`, `U64`, and arrays, structs and enums whose parts all have it).

Constraints: a type parameter that is compared needs `T: Eq` (`==`) or `T: Ord` (`<` and `==`), as in `fn larger<T: Ord>(a: T, b: T) -> T`. No code implements them: base types have both, and a struct or enum is ordered only when it declares `struct Version: Ord { .. }` (by its fields in declaration order). `std/arrays.sort` proves `sorted(result)` and `is_permutation(result, xs)`; for another order use `sort_by_key(xs, fn(p: Person) -> Int { return p.age })`.

Fixed-width integers: `Byte`, `U16`, `U32` and `I32` are `Int` refinements from the prelude. Arithmetic (`+ - *`) yields `Int` and storing into a narrower type is a proof obligation; values never wrap or truncate silently. Wrap explicitly with `wrap_u32(x)` / `wrapping_add(a, b)`; bit operations are functions (`bit_and`, `bit_or`, `bit_xor`, `bit_not`, `shl`, `shr`, `rotl`, `rotr`) on `Byte`/`U16`/`U32` operands of the same type, with shift amounts proved to be `0 <= n < width` (see `tests/fixed/sha256.kei`). `U64` is a 64-bit pattern (values >= 2^63 are stored as negative `Int`s) and is never an `Int`: convert with `u64_from(n)` / `u64_to_int(x)` (both proof obligations), build constants with `u64_of(hi, lo)`, compare with `<`, `<=`, `==` (unsigned), print `u64_hi(x)`/`u64_lo(x)`, and compute only with the wrapping and bit functions (`a + b` on `U64` is a type error; see `tests/fixed/sha512.kei`).

Floating point: `F64` holds finite IEEE 754 doubles only (no `NaN`, no infinities). Literals need digits on both sides of the point (`2.0`, `0.5`, `1.0e-9`; not `1e5`, `.5` or `2.`). `+ - * /` round to nearest, and each result being finite is a proof obligation, so division by zero and overflow are caught like `Int` overflow; bound the inputs with `requires` or a refinement (`type Unit = F64 where 0.0 <= self && self <= 1.0`). `==` is IEEE equality (`-0.0 == 0.0`) and is an equivalence relation; `%` does not exist. `F64` never mixes with `Int`: convert with `f64_from(n)` and `f64_to_int(x)` (truncates; proof obligation that it fits), and use `f64_floor`, `f64_ceil`, `f64_abs`, `f64_sqrt` (argument proved `>= 0.0`). Nonlinear facts such as `a * b <= a` are often `unknown` to the solver; test them with `kei test` or split them with `assert`s (see `tests/float/ok.kei`).

Capabilities: `main(io: Io)` receives the root capability. Functions that touch the outside world take the narrowest capability they need: `Fs` (files), `Net` (sockets), `Clock`, `Rand`, `Env` (arguments, environment), `Proc` (exit, run, workers) or `Console` (stdin/stdout/stderr, `println`). `Io` can be passed for any of them; a narrow capability cannot be widened or swapped for another (`K0209`). Name a set with `capability Transport = Net + Clock`; a set can be passed for any of its members or a smaller set. Prefer narrow capabilities: `kei cert` lists each function's `capabilities`, and `kei review` flags functions that gain one.

Function values: a parameter can have a function type `fn(Int) -> Bool`; pass a named function or a lambda `fn(x: Int) -> Bool { return x > k }` (parameter and result types are required, the body is a single `return`, and outer variables are copied in). Function values exist only as arguments: no `let`, fields or return values (`K0227`), and no recursion through them (`K0228`). In contracts, `pre(f, x)` states that `f`'s `requires` holds for `x`. `std/arrays` has `map`, `filter`, `fold`, `any` and `all` (see `tests/closures/ok.kei`).

Maps and sets: `std/strmap` (`Str` keys) and `std/intmap` (`Int` keys) provide `Map<V>` (`new`, `put`, `get`, `contains`, `remove`, `size`, `key_at`, `value_at`) and `Set` (`new_set`, `set_add`, `set_has`, ...); `std/hashmap` provides `Map<K, V>` and `Set<K>` with the same functions for any key type with `Hash` (every base type but `F64`, and the structs and enums made of them). What keeps a map in order is the `where` of its type: write nothing about it in contracts or invariants (see `tests/maps/words.kei`).

Things that do not exist, on purpose: null, exceptions, implicit conversions, overloading, macros, global mutable state and shadowing. There is one way to write each thing.

## Reading diagnostics
Every diagnostic has a stable code. Run `kei explain <CODE>` (or call `kei_explain`), for example `kei explain K0301`. A code that covers several kinds of error (`K0208`, `K0229`, `K0241`) adds a stable `reason` in `--json` (such as `channel_direction`); `kei explain` lists them.

- `K01xx`: syntax
- `K02xx`: names, types, capabilities, imports
- `K03xx`: proofs (`K0301` counterexample found, `K0302` solver limit reached or unknown, `K0303` solver not found, `K0304` contradictory `requires`, `K0305` trivial `ensures`, `K0306` surviving mutant, `K0307` Lean proofs not checked or a theorem not accepted, `K0308` an `ensures` no result can meet, `K0309` an example that restates the contracts)
- `K04xx`: property-based tests
- `K05xx`: C compilation
- `K06xx`: assurance policy (`K0601` escape refused by `--strict`, `K0602` unproven `property` under `--strict`, `K0603` assurance lowered in `kei cert --diff`, `K0604` frozen contract changed)
