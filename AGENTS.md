# AGENTS.md — writing Kei as an AI agent

Kei proves your code correct with an SMT solver. You write the contract (what the function must do); the compiler proves the body meets it, and refuses to build if it cannot. This page is the short version of what you need. The full reference is `docs/03-language.md` (MCP resource `kei://docs/language`).

## The loop

1. Write the signature and the contract first: `requires` (what callers must guarantee) and `ensures` (what you promise; `result` is the return value).
2. Write the body.
3. `kei check <path> --json` until there are no diagnostics.
4. `kei verify <path> --json`. Every failed obligation carries a **counterexample**: concrete values of the arguments and locals. Read it, find the input that breaks the code, and fix the code (or add a missing loop invariant).
5. `kei test <path> --json` runs property-based tests generated from the same contracts against the compiled binary.
6. `kei build <path>` only succeeds when every function is proved.

With the MCP server (`kei mcp`), these are the tools `kei_check`, `kei_verify`, `kei_test`, `kei_cert`, `kei_build` and `kei_explain`.

## Rules that prevent accidents

- **Never weaken a contract to make a proof pass.** A contract is the specification someone reviewed. If you believe the contract is wrong, say so and stop; do not edit it silently.
- **Do not reach for escape hatches.** `--no-verify`, `--allow-tested`, longer `--timeout`, and `extern fn` all lower the guarantee and show up in `kei cert`. The MCP build tool does not offer them.
- Run everything with `--strict` (or `KEI_STRICT=1`): it refuses the escape hatches above and also requires `property` declarations to be proved.
- Before handing work back, compare certificates: `kei cert <path> > new.json` and `kei cert --diff old.json new.json`. A lowered level, a removed function or a new escape fails; a changed contract is listed so a human can review it.
- If a proof fails and the counterexample looks impossible, the loop invariant is usually too weak: the prover only knows what the invariant says about the variables after each iteration. Add what is true (bounds, what has been seen so far).
- When a proof gets stuck, **simplify the implementation** before adding proof text. Straight-line code with small helper functions proves faster and more reliably than one large function.
- Keep contracts closed and local: each function's `ensures` should say what callers need, in terms of its own arguments and result.

## Language in one screen

```kei
import "std/math"                    // packages: a directory of .kei files; `pub` exports

type Port = Int where 1 <= self && self <= 65535   // refinement type

struct Account { id: Int, balance: Int }           // value types: copies never alias
enum Tx { Deposit(Int), Withdraw(Int), Freeze }

spec fn sorted(xs: [Int]) -> Bool {                // only usable inside contracts
    return forall i in 0..len(xs): forall j in i..len(xs): xs[i] <= xs[j]
}

fn max_of(xs: [Int]) -> Int
    requires len(xs) > 0
    ensures forall i in 0..len(xs): xs[i] <= result
    ensures exists i in 0..len(xs): xs[i] == result
{
    var best = xs[0]
    var i = 1
    while i < len(xs)
        invariant 1 <= i && i <= len(xs)
        invariant forall j in 0..i: xs[j] <= best
        invariant exists j in 0..i: xs[j] == best
        decreases len(xs) - i                       // every loop needs a termination measure
    {
        if xs[i] > best { best = xs[i] }
        i = i + 1
    }
    return best
}

fn main(io: Io) {                                   // I/O needs the Io capability, which only main receives
    println(io, max_of([4, 8, 2]))
}
```

Things the prover always checks, without you asking: integer overflow (64-bit `Int`), division by zero, array and string bounds, `match` exhaustiveness, refinement types, callee `requires`, termination (`decreases`) of loops and recursion.

Things that do not exist, on purpose: null, exceptions, implicit conversions, overloading, macros, global mutable state, shadowing. There is one way to write each thing.

## Reading diagnostics

Every diagnostic has a stable code. `kei explain K0301` (or the `kei_explain` tool) explains it. Ranges: `K01xx` syntax, `K02xx` names/types/capabilities/imports, `K03xx` proofs (`K0301` counterexample found, `K0302` solver timeout), `K04xx` property tests, `K05xx` C compilation.
