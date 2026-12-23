# The Kei language

Kei is a programming language whose compiler proves programs correct. You write a contract for each function (`requires`: what callers guarantee; `ensures`: what the function promises). The compiler sends the proof obligations to the Z3 SMT solver, generates property-based tests from the same contracts, and builds a static binary through C only when every function is proved. This is the complete language reference; `kei spec` prints it, followed by worked proof patterns. Every `kei` code block is a complete file that `kei verify` proves.

## How to work

1. Write the signature and the contract first, then the body. Add `example`s for the concrete cases a reader should check against the requirements, and describe a state machine as a `protocol` whose invariants `kei check-protocol` checks, and its implementation as an `actor` that `implements` it.
2. `kei check PATH --json`: syntax and types. Diagnostics may carry a `fix`; `kei fix PATH` applies the fixes that reduce the error count. A code that covers several kinds of error (`K0208`, `K0229`, `K0241`) also carries a stable `reason`, such as `channel_direction`; `kei explain CODE` lists them.
3. `kei verify PATH --strict --json`: proofs. A function that fails with a counterexample (`K0301`) or stays undecided (`K0302`) is run. `replay.status` is `reproduced` when the code really breaks the contract (fix the code), `not_reproduced` when it does not (the proof lacks a fact: strengthen a loop invariant, add an `assert`, or split the function), `fails_elsewhere` when it fails at another line first (fix that first), or `not_run` when it could not be run, as with a capability parameter (check it by hand). A failed `ensures` points at its false `&&` operand and names the `return`. For a function with loops, the first error may carry a `suggestion`: loop invariants shown to hold, with `proves: true` and a `fix` (edits inserting them) when they make the function verify. Make those edits (`kei fix` does not).
4. `kei verify PATH --spec-check --json`: the contract itself. `K0304` (contradictory `requires`) makes every proof vacuous; `K0305` (an `ensures` implied by the types) and `K0306` (a body mutation that still verifies) mean the contract is weak; `K0308` (an `ensures` no result can meet) means the function never returns, so code after its calls is proved vacuously; `K0309` flags an `example` whose assertions hold for any arguments.
5. `kei test PATH --strict`: property-based tests of the compiled program, generated from the contracts.
6. `kei build PATH --strict`: a binary without runtime checks, refused unless every function is proved.
7. `kei fmt PATH`: the one standard layout (CI runs `kei fmt --check .`).
8. Before handing work back: `kei cert PATH > new.json`, `kei cert --diff old.json new.json` against a certificate saved before editing, and `kei review --markdown` for the pull request.

Rules: never weaken a contract to make a proof pass (say the contract is wrong and stop); never use the escape hatches (`--no-verify`, `--allow-tested`, a raised `--timeout`, `extern fn`); always pass `--strict` (or set `KEI_STRICT=1`). When a proof is stuck, simplify the code: small functions with straight-line bodies prove best.

## Lexical structure

- Source files are UTF-8 text with the extension `.kei`. Comments run from `//` to the end of the line.
- Names are ASCII letters, digits and `_`, starting with a letter or `_`. Names never shadow: a function declares each one once, parameters included. `_` is no name but marks a local that is not needed, any number of times, and is never read: `let _ = f(x)`, `Node(_, v, _)`.
- Keywords: `fn let var if else while return requires ensures invariant decreases assert true false forall exists in type where property struct enum match spec is pub import extern inout opaque reveal lemma example protocol action actor implements refines capability`. The names `for`, `scope`, `spawn`, `await`, `cancel`, `channel`, `send`, `recv`, `select`, `after_millis`, `result`, `self` and `old` have meaning only in their positions.
- Integer literals are decimal (`42`, `1_000_000`); there are no hex, octal or binary literals. A literal outside the 64-bit range is `K0102`.
- `F64` literals have digits on both sides of the point and an optional exponent: `0.5`, `1.0e-9`; `1e5`, `.5` and `2.` are not literals. A literal that rounds to infinity is `K0102`.
- String literals use double quotes; character literals use single quotes and denote the byte value as an `Int` (`'a'` is 97). The only escapes are `\n \t \r \0 \\ \' \"`; any other escape is `K0101`.
- Statements end at the end of the line; there are no semicolons.

## Grammar

EBNF: `{ x }` repeats zero or more times, `[ x ]` is optional, `|` separates choices, and quoted text is literal. `name` is an identifier, `qname` is `name` or `alias.name` for an imported package, and `int`, `float`, `string` and `char` are literals. Statements end at line breaks. Where a list allows a trailing comma, the rule says `[","]`.

```text
file      = { import } { ["pub"] decl }
import    = "import" [name] string
decl      = ["spec" | "opaque" "spec" | "lemma"] "fn" sig block | "extern" "fn" sig
          | "property" sig block | "example" name block
          | "type" name "=" type "where" expr | "capability" name "=" qname { "+" qname }
          | "struct" name [tparams] [":" bounds] "{" [field { "," field } [","]] "}" ["where" expr]
          | "enum" name [tparams] [":" bounds] "{" [variant { "," variant } [","]] "}"
          | protocol | actor
sig       = name [tparams] "(" [param { "," param }] ")" ["->" type] { contract }
param     = ["inout"] name ":" type
contract  = ("requires" | "ensures" | "decreases") expr
tparams   = "<" name [":" bounds] { "," name [":" bounds] } ">"
bounds    = name { "+" name }
field     = name ":" type
variant   = name ["(" [type { "," type }] ")"]
type      = "[" type "]" | "fn" "(" [type { "," type }] ")" "->" type
          | qname ["<" type { "," type } ">"]

protocol  = "protocol" name "{" { state } { action | invariant } "}"
state     = "var" name ":" type "=" expr
action    = "action" name "(" [aparam { "," aparam }] ")" { "requires" expr } block
aparam    = name "in" sum ".." sum | name ":" type
invariant = "invariant" name ":" expr
actor     = "actor" name "implements" name "{" { state }
            { "refines" "{" finit { "," finit } [","] "}" | handler | invariant } "}"
handler   = "action" name "(" [field { "," field }] ")" block

block     = "{" { stmt } "}"
stmt      = ("let" | "var") name [":" type] "=" expr | place "=" expr
          | if | "while" expr { "invariant" expr | "decreases" (expr | "*") } block
          | "for" name "in" expr ".." expr { "invariant" expr } block
          | "match" expr "{" { pattern "=>" block [","] } "}"
          | "select" "{" { arm "=>" block [","] } "}" | "scope" name block
          | "return" [expr] | "break" | "continue" | "assert" expr | "reveal" qname | expr
if        = "if" expr block ["else" (block | if)]
place     = name { "." name | "[" expr "]" }
arm       = "after_millis" "(" expr "," expr ")" | stmt

expr      = or ["==>" expr]
or        = and { "||" and }
and       = cmp { "&&" cmp }
cmp       = sum [("==" | "!=" | "<" | "<=" | ">" | ">=") sum | "is" qname]
sum       = term { ("+" | "-") term }
term      = unary { ("*" | "/" | "%") unary }
unary     = ("-" | "!") unary | postfix
postfix   = primary { "[" expr "]" | "." name | "." name "(" args ")" | "?"
          | "with" "{" update { "," update } [","] "}" }
update    = (name | "[" expr "]") { "." name | "[" expr "]" } "=" expr
primary   = int | float | string | char | "true" | "false" | "(" expr ")"
          | "[" [expr { "," expr } [","]] "]" | qname ["(" args ")"]
          | qname "{" [finit { "," finit } [","]] "}"
          | ifexpr
          | "match" expr "{" { pattern "=>" expr [","] } "}"
          | ("forall" | "exists") name "in" sum ".." sum ":" expr
          | "fn" "(" [field { "," field }] ")" "->" type { "requires" expr }
            "{" "return" expr "}"
ifexpr    = "if" expr "{" expr "}" "else" ("{" expr "}" | ifexpr)
args      = [("&" name | expr) { "," ("&" name | expr) }]
finit     = name ":" expr
pattern   = "_" | "true" | "false" | qname ["(" [name { "," name }] ")"]
```

A struct literal's type name starts with an uppercase letter, and a `return` without a value ends its block. Dot calls are `spawn`, `cancel` and `channel` on a scope, and `send` and `recv` on a channel end; `t.await` is the result of a task. A `select` arm is `after_millis`, or a `send` or `recv` that may be bound with `let`. An `actor` has exactly one `refines`.

## Programs, packages and modules

- All `.kei` files of one directory form a package. A single file passed on the command line is a package on its own.
- A file starts with its `import` lines, then declarations. Only declarations marked `pub` are visible to other packages, and they are named `alias.name` there (also for struct literals, `geom.Point { x: 1, y: 2 }`, enum variants, `shapes.Circle(3)`, and patterns, `x509.RsaKey(n, e)`).
- The alias defaults to the last element of the import path. An unused import is `K0223`, an import cycle `K0221`.
- A program's main package has `fn main()` or `fn main(io: Io)` without contracts (`K0211`).
- A module is a directory tree with a `kei.mod` at its root. Its module path is both its name and where `kei get` fetches it with git. Versions are exact (`require github.com/alice/vec v1.4.2`), resolved by minimal version selection, and checked against `kei.sum` (SHA-256). `kei build`, `kei verify` and the other commands never use the network; `kei get`, `kei mod tidy` and `kei mod download` do.

```kei
import "std/math"
import arr "std/arrays"

pub fn first_or_zero(xs: [Int]) -> Int {
    if arr.contains(xs, 0) || len(xs) == 0 {
        return 0
    }
    return math.max(xs[0], 0)
}
```

```text
module example.com/app

kei 0.1

require (
	github.com/alice/vec v1.4.2
)

replace github.com/alice/vec => ../vec
```

## Types

| Type | Meaning |
|---|---|
| `Int` | 64-bit signed integer. Overflow of `+ - *` and unary `-` in code is a proof obligation; specifications use unbounded mathematical integers. |
| `Bool` | `true`, `false` |
| `Str` | Immutable byte string. `len(s)` is its length in bytes, `s[i]` the byte at `i` as an `Int`. |
| `F64` | Finite IEEE 754 binary64 value (no `NaN`, no infinities). |
| `[T]` | Array with value semantics (reference counted, copied on write). Element types: `Int`, `Bool`, `Str`, `F64`, structs, enums and refinements of them. `[[T]]` is not supported directly; wrap the inner array in a struct. |
| `struct S { f: T, ... }` | Struct, a value type. `struct Span { lo: Int, hi: Int } where self.lo <= self.hi`: the condition holds of every `Span`. |
| `enum E { A(T, ...), B }` | Enum (algebraic data type). |
| `type T = B where P` | Refinement type: a base type (`Int`, `Bool`, `Str`, `F64`, `U64` or another refinement) restricted by a predicate over `self`. Storing a value into it is a proof obligation. |
| `Byte`, `U16`, `U32`, `I32` | Fixed-width integers: refinements of `Int` from the prelude. |
| `U64` | 64-bit unsigned integer stored as a bit pattern, never an `Int`. |
| `Option<T>`, `Result<T, E>` | From `std/core`, available without import: `Some(x)`, `None`, `Ok(x)`, `Err(e)`. |
| `fn(A, B) -> R` | Function type, only for parameters. |
| `Io`, `Fs`, `Net`, `Clock`, `Rand`, `Env`, `Proc`, `Console` | Capabilities, only as parameters (and named sets of them, `capability T = Net + Clock`). |
| `Chan<T>`, `Send<T>`, `Recv<T>` | Channel and its ends, inside a `scope`. |
| `Secret<T>` | A secret `Int`, `Bool` or `Str` (or a refinement of one): code cannot branch on it, index with it, compare or print it (see Secrets). |

There are no implicit conversions: `Int`, `F64` and `U64` never mix (`K0202`).

A struct's `where` is proved where a value is made, passed, returned or stored. After `x.f = v` it may fail until `x` is next used whole, a loop round ends or, for `inout`, the function returns, so fields can change in turn, and no `invariant` repeats it. A `spec fn` does not assume it of its arguments.

Use a refinement type for a range every value keeps; reject values that may arrive out of range (input, a growing sum) with an `if`, before the overflow.

```kei
type Port = Int where 1 <= self && self <= 65535
type Name = Str where 0 < len(self) && len(self) <= 64

type Amount = Int where 0 < self && self <= 1000000000000

struct Account { id: Int, owner: Name, balance: Int }
enum Tx { Deposit(Amount), Withdraw(Amount), Freeze }

fn port_of(n: Int) -> Port
    requires 1024 <= n && n <= 49151
{
    return n
}

fn amount(t: Tx) -> Int {
    return match t {
        Deposit(x) => x,
        Withdraw(x) => -x,
        Freeze => 0,
    }
}
```

### Structs and enums

- A struct literal names every field: `Account { id: 1, owner: "kuni", balance: 0 }`. Fields are read and assigned with `a.balance`.
- A variant without fields is written by its name (`Freeze`); a variant with fields is called like a function (`Deposit(5)`).
- `match` must cover every variant exactly once, or end with `_` (`K0214`). Patterns are a variant name with names for its fields (`Deposit(x)`), `_`, or `true`/`false` for a `Bool`; patterns do not nest, so match again on an inner value.
- `e is Freeze` tests the variant without taking it apart.

### Recursive types

Recursion must go through an enum variant. A type with no finite value (`struct Dir { kids: [Dir] }`, `enum Loop { More(Loop) }`) is `K0212`; an empty array does not end the recursion, so end it with `Option` or a variant that does not recurse. Values stay value types.

```kei
enum Tree { Leaf, Node(Tree, Int, Tree) }
struct Item { v: Int, next: Option<Item> }
enum List<T> { Nil, Cons(T, List<T>) }

spec fn has(t: Tree, x: Int) -> Bool
    decreases t
{
    return match t {
        Leaf => false,
        Node(l, v, r) => v == x || has(l, x) || has(r, x),
    }
}

fn contains(t: Tree, x: Int) -> Bool
    ensures result == has(t, x)
    decreases t
{
    return match t {
        Leaf => false,
        Node(l, v, r) => v == x || contains(l, x) || contains(r, x),
    }
}
```

In a specification, `a == b` gives `f(a) == f(b)` if the type holds only `Int`, `Bool`, structs and enums. With strings, arrays or floats in it, that takes a `lemma fn` that recurses on the parts of both.

### Generics

`fn`, `struct` and `enum` take type parameters written after the name. Type arguments are never written in expressions: they are inferred from the arguments and from the expected type (the annotation of a `let`, a parameter, a return value, a field or an assignment target), otherwise `K0219`. A value of a type parameter can be passed, stored and taken out of a `match`; comparing it needs a constraint (see Constraints), and arithmetic on it is not available. The compiler copies each generic declaration for every type argument it is used with and proves each copy; a generic function that is never used is not verified.

```kei
struct Pair<A, B> { a: A, b: B }

fn first_or<T>(xs: [T], d: T) -> T {
    if len(xs) > 0 {
        return xs[0]
    }
    return d
}

fn main(io: Io) {
    let p = Pair { a: 1, b: "x" }
    let e: Option<Str> = None
    println(io, first_or([3, 4], p.a))
    println(io, e is None)
}
```

### Constraints

`Eq` (`==` and `!=` in code), `Ord` (`<`, `<=`, `>`, `>=`, and `Eq`), `Hash` (`hash_of(x)`, and `Eq`) and `Show` (`to_str(x)`) are the only constraints, and types have them by their structure; no code implements them. A type parameter states what it needs: `fn larger<T: Ord>(a: T, b: T) -> T`, `<K: Hash, V>`. Without a constraint, comparing values of a type parameter is `K0237`; a type argument that lacks a constraint its parameter asks for is `K0238`.

- `Int`, `F64`, `Bool` (`false < true`), `Str` (bytewise, which for UTF-8 is code point order), `U64` (unsigned) and their refinements have `Eq` and `Ord`. All but `F64` have `Hash` (equal floats can differ in their bits).
- A struct or enum has `Eq` (and `Hash`) when every field and payload has it; neither is declared. It has `Ord` only when it declares it, `struct Version: Ord { .. }`: values are ordered by the fields in declaration order, an enum's by its variants in declaration order and then their payloads. Every part must be ordered (`K0239`). A generic type that declares `Ord` has it for the instances whose type arguments have it.
- `Option<T>` declares `Ord`: `None` comes first, then `Some` values by their contents.
- Like `Ord`, `Show` is declared (`struct Point: Show { .. }`), so a type that holds a secret never prints by accident; base types and their refinements have it undeclared. Every part must have `Show` (`K0239`). `Option` and `Result` declare it.
- `to_str(x)` writes the value as a Kei literal: `Point { x: 1, y: 2 }`, `Some("a")`, `None`, `1.5`; strings are quoted and escaped. It runs in code only; in a specification it takes an `Int`, and proofs know only that the result is a string.
- `hash_of(x)` is an `Int` in `0..2^31`, the same for equal values. Nothing else about it is specified, so no proof can depend on its value.
- Arrays, function values and recursive types have none of them in code.
- Each type has one order. For another order, sort by a key: `arrays.sort_by_key(people, fn(p: Person) -> Int { return p.age })`; for several keys, use a key struct that declares `Ord`.

```kei
import "std/arrays"

struct Version: Ord { major: Int, minor: Int }

fn larger<T: Ord>(a: T, b: T) -> T
    ensures a <= result && b <= result
{
    if a < b {
        return b
    }
    return a
}

fn main(io: Io) {
    let v = larger(Version { major: 1, minor: 2 }, Version { major: 1, minor: 10 })
    println(io, v.minor)
    println(io, arrays.sort(["pear", "fig"])[0])
}
```

`arrays.sort(xs)` proves `sorted(result)` and `is_permutation(result, xs)` (each element occurs as often as in `xs`; `is_permutation` is opaque, so `reveal is_permutation` where its definition is needed).

### Strings

`s + t` concatenates, `len(s)` counts bytes, `s[i]` reads a byte (`0 <= i < len(s)` is an obligation), `substr(s, lo, hi)` is the bytes in `[lo, hi)` (`0 <= lo <= hi <= len(s)` is an obligation), `to_str(n)` formats an `Int` (or any value with `Show`, see Constraints), `from_byte(b)` makes a one-byte string (`0 <= b <= 255` is an obligation). `==` compares contents. Text is bytes: UTF-8 handling is in `std/encoding` and `std/strings`.

### Arrays

`[3, 1, 4]` is a literal; `[]` takes its type from where it is used (`var xs: [Int] = []`). `array(n, v)` has `n` copies of `v` (`n >= 0` is an obligation). `xs[i]` and `xs[i] = v` need `0 <= i < len(xs)`. `push(xs, v)` returns the array with `v` appended; `xs = push(xs, v)` appends in place in amortized O(1). Assigning an array copies it (lazily).

### Fixed-width integers

`Byte` (`0 <= self < 256`), `U16`, `U32` and `I32` are refinements of `Int`. Widening is free; narrowing is a proof obligation. `+ - *` on them yield `Int`, so storing the result back into a narrow type is an obligation: values never wrap or truncate silently. Wrapping and bit operations are functions:

| Function | Meaning |
|---|---|
| `wrap_byte(x)`, `wrap_u16(x)`, `wrap_u32(x)`, `wrap_i32(x)` | reduce any `Int` into the type's range |
| `wrapping_add(a, b)`, `wrapping_sub(a, b)`, `wrapping_mul(a, b)` | two values of the same fixed-width type (also `I32`, `U64`), wrapped |
| `bit_and`, `bit_or`, `bit_xor`, `bit_not` | on `Byte`, `U16`, `U32`, `U64`; both operands of the same type |
| `shl(x, n)`, `shr(x, n)`, `rotl(x, n)`, `rotr(x, n)` | unsigned types only; `0 <= n < width` is an obligation |
| `u64_from(n)`, `u64_to_int(x)` | `Int` to `U64` (`0 <= n`) and back (`x < 2^63`) |
| `u64_of(hi, lo)`, `u64_hi(x)`, `u64_lo(x)` | build or split a `U64` from two `U32` halves |
| `<`, `<=`, `>`, `>=`, `==`, `!=` | compare two `U64` values as unsigned (`u64_lt` and `u64_le` are gone; `kei fix` rewrites them) |

```kei
fn big0(x: U32) -> U32 {
    return bit_xor(bit_xor(rotr(x, 2), rotr(x, 13)), rotr(x, 22))
}

fn add_k(x: U64) -> U64 {
    return wrapping_add(x, u64_of(1116352408, 3609767458))
}
```

### Floating point

`+ - * /` round to nearest, and each result being finite is a proof obligation, so division by zero and overflow are caught. `==` is IEEE equality (`-0.0 == 0.0`) and, because there is no `NaN`, an equivalence relation. There is no `%`. Functions: `f64_from(n)` (nearest `F64`), `f64_to_int(x)` (truncates; the result fitting in `Int` is an obligation), `f64_floor`, `f64_ceil`, `f64_abs`, `f64_sqrt` (`0.0 <= x` is an obligation). `println` prints the shortest digits that read back to the same value. Nonlinear facts are often `unknown` to the solver; test them with `kei test` or split them with `assert`s.

```kei
type Unit = F64 where 0.0 <= self && self <= 1.0

fn lerp(a: F64, b: F64, t: Unit) -> F64
    requires -1.0e300 <= a && a <= 1.0e300 && -1.0e300 <= b && b <= 1.0e300
    ensures t == 0.0 ==> result == a
{
    return a + (b - a) * t
}
```

### Option, Result and `?`

`e?` gives the value inside `Ok`/`Some`, and otherwise returns the `Err`/`None` from the current function, which must return a `Result` with the same error type or an `Option` (`K0225`). `?` is allowed only as the whole value of a `let`, an assignment or a `return`, or on a call statement. `std/core` also has `unwrap_or`, `ok_or`, `ok` and `some_or` (these need `import "std/core"`).

```kei
fn digit(c: Int) -> Result<Int, Str>
    requires 0 <= c && c < 256
    ensures match result { Ok(v) => 0 <= v && v <= 9, Err(m) => true }
{
    if '0' <= c && c <= '9' {
        return Ok(c - '0')
    }
    return Err("not a digit: " + from_byte(c))
}

fn two(s: Str) -> Result<Int, Str>
    requires len(s) == 2
{
    let a = digit(s[0])?
    let b = digit(s[1])?
    return Ok(a * 10 + b)
}
```

### Capabilities

A function that touches the outside world receives a capability parameter: `Fs` (files), `Net` (sockets), `Clock` (time), `Rand` (OS randomness), `Env` (arguments and environment), `Proc` (exit, external programs, worker processes) or `Console` (standard input, output and error, `println`). `main(io: Io)` receives the root capability `Io`, which can be passed for any of them. A narrow capability cannot be widened or passed for another one, and capabilities cannot be created, stored, returned or captured (`K0209`).

`capability Transport = Net + Clock` names a set of capabilities; members are narrow capabilities or other sets (`pub` exports the name). A capability can be passed for any parameter whose members it holds: `Io` for anything, a set for one of its members or a smaller set. `Io` cannot be a member, and unknown members and cycles are rejected (`K0209`). `kei cert` lists a set by its members.

```kei
capability Clocked = Clock + Console

fn log(c: Clocked, msg: Str) {
    println(c, msg)
}

fn main(io: Io) {
    log(io, "started")
}
```

A function without capability parameters is pure. Take the narrowest capability: `kei cert` lists each function's capabilities and `kei review` flags functions that gain one.

```kei
import "std/os"

fn greet(con: Console, name: Str) {
    os.print(con, "hello, " + name + "\n")
}

fn main(io: Io) {
    let args = os.args(io)
    if len(args) > 0 {
        greet(io, args[0])
    }
}
```

### Secrets

A key or anything else whose value must not show in what the program does has the type `Secret<T>`, where `T` is `Int`, `Bool`, `Str` or a refinement of one (`Secret<Byte>`). Keep the secret parts of a struct or an array in `Secret` fields or elements. In code, a secret may be added, subtracted, multiplied and negated, used in the fixed-width bit operations and wrapping arithmetic (not as the amount of a shift or rotation), concatenated, cut with `substr` and indexed at public positions; the result is secret. `len` of a secret string is public. A secret cannot decide `if`, `while`, `match`, `&&` or `||`, be an index or a `substr` bound, be compared or divided, or go where a public value is expected: a parameter, field, result or variable that is not `Secret`, `println` or `to_str` (`K0241`). A `Secret` has no `Show`, so a struct that holds one cannot declare `Show`. A public value goes where a secret is expected without a conversion.

`declassify(x)` returns the value of a secret on purpose: a tag check's outcome, a public key computed with a secret, a message the caller asked to decrypt. `kei cert` lists the lines of each function that does (`declassifies`), and `kei review` asks a person to read them. Specifications see the values themselves. Compare secret strings with `crypto.equal`, which takes the same time for every input. Its answer is a `Secret<Bool>` as well, so a tag check reads `declassify(crypto.equal(a, b))`. The type name `Secret` cannot be declared.

```kei
fn mask(k: Secret<Str>, c: Byte) -> Secret<Str>
    ensures len(result) == len(k)
{
    var o: Secret<Str> = ""
    for i in 0..len(k)
        invariant len(o) == i
    {
        let b: Secret<Byte> = k[i]
        o = o + from_byte(bit_xor(b, c))
    }
    return o
}
```

The check covers the Kei source: what the C compiler and the processor make of it, and leaks other than timing, are outside it.

## Expressions

- Precedence from lowest: `==>` (right associative, specifications only), `||`, `&&`, comparisons `== != < <= > >=` (they do not chain: `a < b < c` is an error), `+ -`, `* / %`, unary `- !`, then calls, indexing `a[i]`, fields `a.f`, `?` and `with`.
- `/` and `%` truncate toward zero, as in C; a zero divisor and `MIN / -1` are obligations.
- `&&`, `||` and `==>` short-circuit, so `i < len(xs) && xs[i] > 0` is safe.
- `if c { a } else { b }` is an expression (the `else` is required; `else if` chains), and `match` is an expression whose arms are `Pattern => expression,`.
- In code, `==` and `!=` work on types with `Eq`, and `<` `<=` `>` `>=` on `Int`, `F64` and types with `Ord` (see Constraints). In specifications `==` and `!=` compare any two values of the same type structurally (fields, elements, variants).
- `old(p)` (in `ensures`) is the entry value of an `inout` parameter `p`.
- `b with { accounts[i].balance = v, fees = [] }` is b with each place replaced in turn (b is unchanged); indexes are obligations as in `a[i]`. `ensures result == b with { ... }` says what changes and that nothing else does. To change a variable, assign to it.

## Statements

`let x = e` (immutable), `var x = e` (mutable; both may have a type, `let x: T = e`), `x = e`, `x[i] = e`, `x.f = e`, nested targets such as `x.items[i].balance = e`, `if`/`else if`/`else`, `match e { P => { ... } }`, `while`, `for`, `break`, `continue`, `return e`, `assert e`, a call statement, `scope`, `reveal`. A function with a return type must `return` on every path (`K0206`). Assigning to a `let` binding is `K0203`.

### Loops

Every `while` has zero or more `invariant` clauses and one `decreases` clause (`K0210`). The prover checks that each invariant holds on entry and is preserved by the body, and that `decreases` is non-negative and smaller after each iteration. After the loop it knows only the negated condition and the invariants about the variables the loop modifies, so the invariants must say everything that the rest of the function needs.

`for i in lo..hi` runs its block for `i` from `lo` up to `hi - 1`, reading the bounds once. It is a `while` that already has `lo <= i <= hi` (for a non-empty range) and its `decreases`; write the other invariants. `i` cannot be assigned (`K0203`).

`break` ends the innermost loop, `continue` its current iteration; both end their block. A `break` need not keep the invariants: after the loop, either the condition was false or the code up to a `break` ran from a state that satisfied them. A `continue` must keep them and shrink `decreases`; in a `for` it first steps `i`.

`decreases *` declares a loop that may run forever (such as a server's accept loop). It is allowed only in a function that takes a capability (`K0218`), and `kei cert` records it.

## Functions and contracts

```kei
fn clamp(x: Int, lo: Int, hi: Int) -> Int
    requires lo <= hi
    ensures lo <= result && result <= hi
    ensures lo <= x && x <= hi ==> result == x
{
    if x < lo {
        return lo
    }
    if x > hi {
        return hi
    }
    return x
}
```

- `requires` clauses are obligations for every caller; `ensures` clauses are obligations for the body, with `result` naming the return value (so a parameter cannot). Several clauses of a kind are joined by `&&`.
- Specifications (`requires`, `ensures`, `invariant`, `assert`, `decreases` and `spec fn` bodies) may use `==>`, `forall i in lo..hi: P`, `exists i in lo..hi: P` (half-open ranges), `match`, `if`, `old`, `result` and structural `==`. Arithmetic in specifications is unbounded. Every index and `substr` range in `requires`, `ensures`, `invariant`, `assert` and a recursive `spec fn` body (for all its arguments) must be within its array or string; `&&`, `==>`, `||`, `if`, `match` and a quantifier's range guard it, as in code. A function called in a specification needs its `requires` and its parameter types, a `spec fn` that does not recurse is checked where it is applied, and a refinement predicate must read within bounds too. `ensures result[1] == 3` on `[3]` fails with `K0301` "specification reads within bounds".
- Specifications can call `spec fn`s and pure functions whose body is exactly `{ return <expr> }`, whose definition is unfolded. Calling other code functions from a specification is `K0208`.
- Calls in code are verified modularly: the caller proves the callee's `requires` and then knows only its `ensures` (plus the parameter and result types). Write each `ensures` in terms of the function's own parameters and `result`, so callers can use it.
- `assert e` is an obligation at that point and a fact after it; use it to give the solver an intermediate step. It may call any pure function; the function's `ensures` is known there if the arguments fit their types (`x + 1` may not fit 64 bits) and it makes no array or string longer (`push`, `Str` `+`). Call one that does in code and assert about its result.

### Recursion and termination

A recursive function (also mutually recursive, also `spec fn`) needs `decreases` (`K0215`). The measure is an `Int` that is non-negative and smaller at each recursive call, or a value of a recursive type whose parts are passed at each recursive call.

```kei
fn digit_sum(n: Int) -> Int
    requires 0 <= n
    ensures 0 <= result && result <= n
    decreases n
{
    if n < 10 {
        return n
    }
    return n % 10 + digit_sum(n / 10)
}
```

### inout parameters

An `inout` parameter is updated in place in the caller's variable. The caller passes `&x` for a `var` or its own `inout` parameter, in a call that is a statement of its own (`f(&x)`, `let r = f(&x)`, `y = f(&x)`), and does not mention `x` in the call's other arguments (`K0217`). In `ensures`, `p` is the final value and `old(p)` the entry value; after the call the caller knows only the types and the `ensures`, so state what stays unchanged too (`with` does both). Functions with `inout` parameters cannot be called in specifications and are not property-tested.

```kei
struct Counter { n: Int }

fn bump(inout c: Counter, by: Int)
    requires 0 <= by && by <= 100 && 0 <= c.n && c.n <= 1000000
    ensures c == old(c) with { n = old(c).n + by }
{
    c.n = c.n + by
}

fn main() {
    var c = Counter { n: 0 }
    bump(&c, 3)
    assert c.n == 3
}
```

Performance: `s = s + t` and `xs = push(xs, v)` append in place when the buffer is not shared. Nested assignments such as `x.items[i] = v` copy the inner array; in a hot loop take the array out (`var a = x.items; x.items = []; a[i] = v; x.items = a`).

### spec fn

A definition for specifications only, not in the compiled binary: a return type, a body `{ return <expr> }`, no contracts (`K0213`). A recursive `spec fn` needs `decreases`, and is defined for the arguments its parameters' types allow: `decreases` may rely on their `where`, but not on an `Int` fitting 64 bits. A result type with a `where` is proved of the definition and known at every use: a size or a count that returns `Nat` needs no lemma to say that it is not negative.

```kei
type Nat = Int where self >= 0

enum Tree { Leaf, Node(Tree, Int, Tree) }

spec fn size(t: Tree) -> Nat
    decreases t
{
    return match t { Leaf => 0, Node(l, v, r) => 1 + size(l) + size(r) }
}
```

### opaque spec fn and reveal

An `opaque spec fn` hides its body from the prover: each use is just a name, so functions that only pass the property along prove faster. A function that needs the definition writes `reveal name` (`reveal pkg.name` for another package) before the point that needs it; from there on, every use in that function gets the defining equation. An opaque function cannot be recursive (`K0215`), and `reveal` takes only opaque functions (`K0202`). When a proof fails because a definition is hidden, the diagnostic's hint names the `reveal` to add.

```kei
opaque spec fn strict(xs: [Int]) -> Bool {
    return forall i in 1..len(xs): xs[i - 1] < xs[i]
}

fn first_is_smallest(xs: [Int]) -> Int
    requires strict(xs) && len(xs) > 1
    ensures result < xs[1]
{
    reveal strict
    return xs[0]
}

fn pass_on(xs: [Int]) -> Int
    requires strict(xs) && len(xs) > 1
{
    return first_is_smallest(xs)
}
```

### lemma fn

A lemma is a proof written as a function: it takes data (no capabilities, no `inout`), returns nothing and starts no tasks (`K0213`). It is mathematics, not code: an `Int` is any integer and nothing overflows, but what it binds or passes on must satisfy the `where` of its type. Its body may call `spec fn`s, and other functions as an `assert` does. Calling it as a statement makes its `requires` an obligation and its `ensures` a fact from then on; it cannot be called inside an expression (`K0208`). Induction is recursion with `decreases`. Lemmas, their calls and `reveal` statements are erased before code generation; reports show the kind `lemma`.

```kei
spec fn sum_to(n: Int) -> Int
    decreases if n > 0 { n } else { 0 }
{
    return if n <= 0 { 0 } else { n + sum_to(n - 1) }
}

lemma fn sum_formula(n: Int)
    requires 0 <= n
    ensures 2 * sum_to(n) == n * (n + 1)
    decreases n
{
    if n > 0 {
        sum_formula(n - 1)
    }
}

fn triangle(n: Int) -> Int
    requires 0 <= n && n <= 1000
    ensures result == sum_to(n)
{
    sum_formula(n)
    return n * (n + 1) / 2
}
```

### property

A `property` states a fact with `assert`s over its parameters. It is proved by SMT and also run by `kei test`; without `--strict` an unproved property is accepted as `tested`, with `--strict` it is `K0602`.

```kei
fn abs(x: Int) -> Int
    requires x != -9223372036854775808
    ensures result >= 0
{
    return if x < 0 { -x } else { x }
}

property abs_idempotent(x: Int)
    requires x != -9223372036854775808
{
    assert abs(abs(x)) == abs(x)
}
```

### example

An `example` is a concrete case of the contracts, for people to read. It has a name and no parameters; its body sets up inputs, calls functions and `assert`s the outcome (it needs both a call and an `assert`, `K0230`). `kei verify` proves the `assert`s from the contracts of the called functions alone, as any caller would, so a proved example shows that the contracts decide that case. A failed example (`K0301`) either contradicts the contracts (no outcome they allow satisfies the assertion) or is not decided by them (the counterexample is another outcome they allow); running it then shows whether the code agrees with it. A function whose body is a single `return` counts its definition as part of its contract. `kei test` runs each example once, an unproved example blocks `kei build`, examples cannot be called, and `kei cert` records for each function the number of examples that call it.

```kei
fn fee(amount: Int) -> Int
    requires 0 <= amount && amount <= 1000000
    ensures result == amount / 100
{
    let f = amount / 100
    return f
}

example one_percent_of_500 {
    let f = fee(500)
    assert f == 5
}

example small_amounts_are_free {
    let f = fee(99)
    assert f == 0
}
```

### extern fn

`extern fn` declares a function implemented by the runtime. Only the standard library may declare one (`K0216`); its contract is trusted and listed in `kei cert` as `trusted_externs`.

## Function values

A parameter can have a function type `fn(A) -> R`. The argument is a named function (not generic, without `Io` or `inout`) or a lambda `fn(x: A) -> R requires P { return e }` whose parameter and result types are written out and whose body is a single `return`. A lambda copies the outer values it uses and is verified for every value its `requires` allows. Function values exist only as such arguments: not in `let`, fields, return values or arrays (`K0227`). Recursion through a function value is `K0228`. In specifications, `pre(f, x)` states that `f`'s `requires` holds for `x`. There are no function pointers at run time. `std/arrays` has `map`, `filter`, `fold`, `any` and `all`.

```kei
import "std/arrays"

fn apply(f: fn(Int) -> Int, x: Int) -> Int
    requires pre(f, x)
    ensures result == f(x)
{
    return f(x)
}

fn main(io: Io) {
    let k = 3
    let ys = arrays.map([1, 2, 3], fn(x: Int) -> Int requires 0 <= x && x <= 10 && 0 <= k && k <= 10 { return x * k })
    let odd = arrays.filter([1, 2, 3], fn(x: Int) -> Bool { return x % 2 == 1 })
    println(io, ys)
    println(io, odd)
}
```

## Structured concurrency

Inside `scope s { ... }`, `let t = s.spawn(f, x, ...)` runs `f(x, ...)` as a task and `t.await` gives its result; `f` must return a value. The statement `s.spawn(f, x)` starts a task without a handle; `f` must not return a value. Every task has finished when the block ends. A task function has no `inout` parameters; it may take capabilities (the spawner must hold them), and such tasks and tasks without a handle run as light tasks on a few OS threads, while pure tasks run on a thread pool. Arguments are moved into the task (or deeply copied if shared), so tasks never share state. The prover treats `s.spawn(f, x)` as the call `f(x)`; for a task without a handle it proves the `requires` at the spawn and assumes nothing after it. A channel given to a task without a handle must be made directly in the scope's body or outside it. Tasks and scopes cannot be stored, returned, passed, captured or used in specifications (`K0229`). `s.cancel()` stops tasks that have not started, and a task returning `Err` cancels the scope's unstarted tasks; in a scope where that can happen, `t.await` is an `Option<R>` (`None` for a task that never ran). What a function that awaits such a task returns depends on timing, so it and its callers cannot be used in a specification (`K0208`) or as a function value (`K0227`). `std/arrays.par_map(xs, f, grain)` is a parallel `map`.

```kei
fn sum(xs: [Int], lo: Int, hi: Int) -> Int
    requires 0 <= lo && lo <= hi && hi <= len(xs) && len(xs) <= 1000000
    requires forall i in 0..len(xs): 0 <= xs[i] && xs[i] <= 1000
    ensures 0 <= result && result <= (hi - lo) * 1000
{
    var t = 0
    for i in lo..hi
        invariant 0 <= t && t <= (i - lo) * 1000
    {
        t = t + xs[i]
    }
    return t
}

fn total(xs: [Int]) -> Int
    requires len(xs) <= 1000000
    requires forall i in 0..len(xs): 0 <= xs[i] && xs[i] <= 1000
{
    let mid = len(xs) / 2
    scope s {
        let a = s.spawn(sum, xs, 0, mid)
        let b = sum(xs, mid, len(xs))
        return a.await + b
    }
}
```

### Channels

`let ch: Chan<T> = s.channel(n)` makes a channel with capacity `n >= 1` inside a scope; only functions that take a capability can make one. Tasks receive its ends as `Send<T>` or `Recv<T>` parameters. `tx.send(v)` returns `false` (and drops `v`) when no receiver is left; `rx.recv()` returns `Some(v)`, or `None` once every sending task has returned and the buffer is empty. Only tasks send; there is no `close`. The prover checks that sent values satisfy `T` and knows only that received values do. Ends are capabilities (`K0209`, `K0229`). A cycle of waiting tasks stops the program with `kei: deadlock` and exit status 105.

```kei
type Small = Int where 0 <= self && self < 1000000

fn produce(tx: Send<Small>, from: Int, n: Int) -> Int
    requires 0 <= from && 0 <= n && from + n <= 1000000
{
    for i in 0..n {
        let ok = tx.send(from + i)
    }
    return n
}

fn drain(rx: Recv<Small>) -> Int {
    var sum = 0
    var go = true
    while go
        invariant 0 <= sum && sum < 1000000007
        decreases *
    {
        match rx.recv() {
            Some(x) => { sum = (sum + x) % 1000000007 }
            None => { go = false }
        }
    }
    return sum
}

fn main(io: Io) {
    scope s {
        let ch: Chan<Small> = s.channel(4)
        let a = s.spawn(produce, ch, 0, 1000)
        let t = s.spawn(drain, ch)
        println(io, t.await)
    }
}
```

`select { ... }` waits until one of its arms can proceed and runs it; when several can, one is chosen at random. Each arm is a receive, `let v = rx.recv() => { ... }` (`v` is an `Option<T>`), or a send, `tx.send(x) => { ... }` or `let ok = tx.send(x) => { ... }`; at least one is needed. One more arm, `after_millis(clock, ms) => { ... }`, runs if no other can proceed within `ms` milliseconds (`clock` is a `Clock` or `Io`; `ms >= 0` is an obligation). An arm's names exist only in it. Values to send are computed before waiting, so they cannot use channels or tasks (`K0229`). A `select` without a time limit takes part in deadlock detection.

```kei
fn merge(a: Recv<Int>, b: Recv<Int>, out: Send<Int>) -> Int {
    var open = true
    while open
        decreases *
    {
        select {
            let x = a.recv() => {
                match x {
                    Some(v) => { let ok = out.send(v) }
                    None => { open = false }
                }
            }
            let y = b.recv() => {
                match y {
                    Some(v) => { let ok = out.send(v) }
                    None => { open = false }
                }
            }
        }
    }
    return 0
}
```

### Simulation

`kei test PATH --simulate [-n N] [--seed S]` runs the package's `main` once per seed (default 1000) on a deterministic scheduler: every task is a fiber on one thread, and at every channel operation, `select`, spawn, await, socket call and clock read a seeded generator picks the task that runs next. Time is virtual: it stands still while a task can run and jumps to the next deadline when none can, or when every task that can run only polls and finds nothing (`select` with a zero limit, `recv` with no data, `accept` with no connection). A loop that only reads the clock until it moves never ends. `std/net` is an in-memory network (listeners are found by port; reads and writes move a random part of the data, so handle short writes), and `std/rand` and `std/crypto.random` are seeded. A run fails when its exit status is not 0: 101 for a failed runtime check, 105 for a deadlock, 106 for more than 1,000,000 scheduling steps (`KEI_SIM_STEPS`), or that of `os.exit`. The smallest failing seed is `K0402` with `reproduce: kei test PATH --simulate --seed S -n 1`; a seed always gives the same interleaving. Files, environment variables and `os.run` are not simulated. Write the check in `main` (`os.exit(io, 1)` on a wrong outcome).

## Protocols

A `protocol` describes a state machine: its state is the variables declared with `var` (each with a type and an initial value), its transitions are `action`s, and its `invariant`s must hold in every reachable state. `kei check-protocol PATH` (also run by `kei test` and `kei cert`) explores the states breadth first from the initial one, by default up to traces of 10 actions (`--depth N`). It reports:

- `K0232`: an invariant is false in a reachable state, an action's contract fails there (an index out of range, an overflow, a broken `requires` of a function it calls), or the initial state cannot be built; with the shortest trace of actions, each line showing the state variables the action changed;
- `K0233`: an action is never taken within the depth, so nothing about it was checked;
- `K0234` (warning): a mutant of the protocol in which one action ignores its guards still satisfies every invariant, so no invariant depends on those guards.

An action's parameters are `x in lo..hi` (an `Int` range whose bounds may use the state and earlier parameters) or have a type whose values can be tried one by one: `Bool`, or an enum without fields (`K0231` otherwise). Its `requires` are its guards: the action is taken only in states where they hold. In the body, the state variables are assigned like local variables. Each invariant has a name: `invariant name: expression`. An invariant is a specification, so `forall`, `==>` and structural `==` are allowed. A protocol needs at least one action (`K0231`).

The protocol becomes ordinary declarations, which `kei verify` proves like any other code: the struct `P` of the state variables, the function `P@init` that returns the initial state, a function `P@a` per action whose `inout` parameters are the state variables, and a `spec fn P@i` per invariant. An action is proved assuming its guards and every invariant, so state the sizes of arrays in an invariant (`len(clients) == 2`) and the action can index them. The exploration is bounded, so `kei check-protocol` also tries induction on the invariants: `P@init` establishes them, and every action, run from a state that satisfies them and its guards, keeps them. When each step is proved, they hold in every reachable state (`assurance: proved` in `--json`). Otherwise the assurance is `complete` (every state was explored) or `bounded` (the invariants are known to hold only up to the depth), and the warning `K0240` names the steps not proved. Strengthen the invariants until every step keeps them: state how the variables relate in every reachable state (as `examples/twophase.kei` does). `kei cert --diff` fails when a protocol's assurance drops, and exploring or testing less than the defaults (`--depth`, `--max-states`, `--sequences`, `--steps`) is an escape that `--strict` refuses.

### Actors

`actor A implements P { ... }` implements protocol `P` (declared in the same package) with a state of its own. It has `var` items as a protocol does, and exactly one `refines { x: expression, ... }`. That item gives, for each state of the actor, the state of `P` it stands for, called its view, with one entry for every state variable of `P`. Its `action`s are named after actions of `P` and take the same parameters (an `Int` for `x in lo..hi`), with no `requires`. Its `invariant`s are about its own state. An actor need not implement every action of `P`.

Two checks tie the actor to its protocol:

- `kei verify` proves each action. The action starts in a state that satisfies the actor's invariants, whose view satisfies `P`'s invariants, and in which `P`'s action may run (its ranges and guards hold). It must keep the actor's invariants and leave the view equal to what `P`'s action makes of the old view. `kei verify` also proves that the initial view is `P`'s initial state. A failure names the state variable of `P` that differs ("the view's `x` is what `P.a` makes it").
- `kei check-protocol` (also run by `kei test` and `kei cert`) generates random sequences of actions that `P` allows, runs each one on `P` and on the actor side by side, and compares the view with `P`'s state after each action. By default it runs 10000 sequences of up to 20 actions (`--sequences N`, `--steps N`, `--seed S`). A difference, a failing action or a view that cannot be computed (an index out of range in `refines`) is `K0236`; the sequence is shrunk, and its last line shows the variables that differ. An action of the actor that never ran is `K0233`.

`K0235` reports an actor that does not match its protocol: the parameter types must be the protocol's exactly (a narrower refinement type would be assumed and never checked), and an actor needs at least one action. The proof assumes `P`'s invariants, which hold in every reachable state only when `kei check-protocol` proves them by induction (otherwise only as far as it explored); the random sequences assume nothing. The actor also becomes ordinary declarations: the struct `A`, `A@init`, the `spec fn A@abs` of its view, and a function `A@a` per action whose `inout` parameters are the actor's state.

The example has a protocol and an actor that implements it.

```kei
enum Client { Idle, Waiting, Holding }

protocol Lock {
    var clients: [Client] = [Idle, Idle]
    var held: Bool = false

    action request(c in 0..2)
        requires clients[c] is Idle
    {
        clients[c] = Waiting
    }

    action acquire(c in 0..2)
        requires clients[c] is Waiting && !held
    {
        clients[c] = Holding
        held = true
    }

    action release(c in 0..2)
        requires clients[c] is Holding
    {
        clients[c] = Idle
        held = false
    }

    invariant two: len(clients) == 2
    invariant exclusive: !(clients[0] is Holding && clients[1] is Holding)
    invariant held_by_one: held == (clients[0] is Holding || clients[1] is Holding)
}

// An implementation that keeps the holder as a number.
actor Mutex implements Lock {
    var owner: Int = -1
    var waiting: [Bool] = [false, false]

    refines {
        clients: [client(owner, waiting, 0), client(owner, waiting, 1)],
        held: owner >= 0,
    }

    action request(c: Int) {
        waiting[c] = true
    }

    action acquire(c: Int) {
        waiting[c] = false
        owner = c
    }

    action release(c: Int) {
        owner = -1
    }

    invariant two: len(waiting) == 2
    invariant valid: -1 <= owner && owner < 2 && (owner >= 0 ==> !waiting[owner])
}

// the state of client c
spec fn client(owner: Int, waiting: [Bool], c: Int) -> Client {
    return if owner == c { Holding } else if waiting[c] { Waiting } else { Idle }
}
```

## Obligations the prover always checks

Integer overflow of `+ - *` and unary `-`; division and remainder by zero and `MIN / -1`; finite `F64` results; array, string and `substr` bounds; `array` lengths; `from_byte` range; refinement types on every store (parameters, results, `let`, assignments, fields, array elements, sent values); fixed-width shift amounts and narrowing conversions; callee `requires`; `ensures`; loop invariants on entry and preservation; `decreases` of loops and recursion; `assert`; `match` exhaustiveness (at check time).

## Built-in functions

| Name | Meaning |
|---|---|
| `println(con, x)` | print an `Int`, `Bool`, `Str`, `F64`, `[Int]` or `[Bool]` and a newline (`Console` or `Io`) |
| `len(x)` | length of an array, or of a `Str` in bytes |
| `array(n, v)` | `n` copies of `v` |
| `push(xs, v)` | `xs` with `v` appended |
| `to_str(x)`, `from_byte(b)`, `substr(s, lo, hi)` | string construction (`to_str` takes any type with `Show`) |
| `pre(f, x)` | `f`'s `requires` holds for `x` (in specifications) |
| `old`, `declassify`, and the fixed-width, `U64` and `F64` functions | see the sections above |

## Standard library

Bundled with the compiler; everything is proved except the OS calls (`std/os`, `std/net`, `std/fs`, `std/time`, `std/rand`) and the bundled verified C cryptography. `kei doc std/NAME` (MCP `kei_doc`) shows each function's contract.

| Package | Contents |
|---|---|
| `std/core` | `Option`, `Result` (prelude), `unwrap_or`, `ok_or`, `ok`, `some_or`; `Byte`, `U16`, `U32`, `I32`, `U64` (prelude) |
| `std/math` | `Nat`, `abs`, `min`, `max`, `clamp`, `checked_add` (`Option<Int>`, for sums of outside values), `gcd` |
| `std/arrays` | `sorted`, `sorted_by`, `is_permutation`, `occurrences` (spec), `sort`, `sort_by_key`, `contains_spec` (spec), `contains`, `index_of`, `fill`, `slice`, `concat`, `map`, `filter`, `fold`, `any`, `all`, `par_map`, `count_where`, `folded` (spec) |
| `std/strings` | `has_prefix`, `index` (`Option<Int>`), `contains`, `count`, `split`, `cut`, `join`, `trim_space`, `trim_prefix`, `fields`, `replace_all`, `to_lower`, `to_upper`, `equal_fold`, `repeat` |
| `std/strconv` | `parse_int` (strict, `Result<Int, ParseError>`), `format_int`, `parse_bool`, `quote`, `unquote` |
| `std/fmt` | `pad_left`, `pad_right`, `zero_pad`, `columns` (no format strings) |
| `std/hashmap` | the same functions as `std/strmap` with `Map<K, V>` and `Set<K>` for any key type with `Hash` |
| `std/strmap`, `std/intmap` | `Map<V>` with `Str`/`Int` keys: `new`, `put`, `get` (`Option<V>`), `contains`, `remove`, `size`, `key_at`, `value_at`; `Set`: `new_set`, `set_add`, `set_has`, `set_remove`, `set_size`, `set_at`. |
| `std/json` | `Json` (`Null`, `Bool`, `Num` keeping the number's text, `Text`, `Arr`, `Obj`), `parse` (rejects invalid UTF-8, duplicate keys, lone surrogates, deep nesting), `encode`, `get`, `at`, `size`, `as_str`, `as_bool`, `as_int`, `int`, `number`, `equal` |
| `std/encoding` | hex, base64 (padded), base64url (unpadded), `is_utf8`/`utf8_error`, percent encoding; decoders return `Result<Str, DecodeError>` and reject non-canonical input |
| `std/path` | `clean`, `join`, `join_all`, `split`, `base`, `dir`, `ext`, `is_abs`, `local` (`LocalPath` that cannot escape with `..`) |
| `std/fs` | `read`, `write`, `append`, `stat`, `is_file`, `is_dir`, `mkdir`, `mkdir_all`, `remove`, `rename`, `list`, `describe`; all take `Fs` and return `Result<_, fs.Error>` |
| `std/time` | `unix_seconds`, `unix_millis`, `monotonic_millis`, `sleep_millis` (`Clock`); `utc`, `unix_of`, `weekday`, `format`, `parse` (strict RFC 3339) |
| `std/rand` | `bytes`, `below`, `range`, `shuffle` (`Rand`, OS cryptographic randomness) |
| `std/os` | `read_file`, `write_file`, `read_stdin`, `print`, `eprint`, `args` (without the program name), `exit`, `list_dir`, `real_path`, `run`, `env` |
| `std/net` | non-blocking TCP (`listen`, `accept`, `recv`, `send`, `close`, `dial`), a poller (`watch`, `wait`), `workers`, `stopping` (clocks are in `std/time`) |
| `std/http` | HTTP/1.1 server (`serve`, `next`, `reply`, `with_tls` for HTTPS), parser, responses (`text`, `html`, `json`, `with_header`), `SafePath`, `static_file`, `query_get`, `route_match`, router (`route`, `match_route` returning `Matched`/`NoRoute`/`NotAllowed`), `security_headers`, `allow_origin`, `access_line`, client (`get`, `fetch`, `https://` with certificate verification) |
| `std/crypto` | SHA-2, SHA3-256, HMAC, HKDF, ChaCha20-Poly1305 (`seal`, `open`), X25519, Ed25519, ML-KEM-768/1024, ML-DSA-44/65/87 (`MlDsa`, `mldsa_sign`, `mldsa_verify`), certificate signature checks (P-256, RSA-PSS, RSA PKCS#1 v1.5), `rsa_pss_sign`, constant-time `equal`, `random` (`Rand`); keys, shared secrets, plaintexts and random bytes are `Secret<Str>` |
| `std/tls` | TLS 1.3 only, ChaCha20-Poly1305, X25519MLKEM768 preferred with X25519 fallback; client `dial` (certificate chain verified), `dial_pinned`, server `identity`, `accept`; the protocol is a pure state machine `Session` |
| `std/x509` | strict DER certificate parsing, PEM, private keys, `verify(chain, roots, host, now)` |

## Commands

| Command | Purpose |
|---|---|
| `kei check [path]` | syntax and types; diagnostics show the source line and may carry a `fix` |
| `kei fix [path] [--dry-run]` | apply fixes one at a time, keeping only those that reduce errors |
| `kei verify [path]` | prove; `--spec-check` checks the contracts, `--stability N` proves N times with different solver seeds, `--save-regressions` keeps reproduced counterexamples (run first by `kei test`), `--no-replay` skips running counterexamples, `--no-suggest` skips the loop invariant search |
| `kei test [path] [-n N] [--seed S] [--erased]` | property-based tests: saved regressions, solver-found inputs, small inputs in order (at most half the cases), then random inputs, shrunk on failure; inputs that fail `requires`, do not finish (2 s, 64 MiB of stack, 256 MiB for one value) or cannot be checked in 64 bits are counted apart; also explores each protocol and tests each actor. `--erased` compares each result with that of the code without run-time checks |
| `kei test [path] --simulate [-n N] [--seed S]` | run `main` once per seed on a deterministic scheduler (see Simulation) |
| `kei check-protocol [path] [--depth N] [--max-states N] [--sequences N] [--steps N]` | explore each `protocol` (see Protocols); run random action sequences on each `actor` beside its protocol |
| `kei build [path] [-o OUT] [--target T] [--cpu C]` | static binary; refused unless every function is proved (`--allow-tested` and `--no-verify` are escape hatches) |
| `kei run [path] [-- ARG...]` | build and run |
| `kei cert [path]` | JSON certificate: each function's level (`proved+tested`, `proved`, `proved(lean)+tested`, `proved(lean)`, `tested`, `failed`, `unverified`), contract, capabilities, escapes, and trusted externs with their evidence: `tested(n, seed)` when property-based tests checked the contract against the C implementation (externs that take no capability, or only `Rand` or `Clock`), `failed: ...` when they found a violation, otherwise `untested: reason` |
| `kei export-lean [path]` | write the obligations the solver could not decide (`K0302` over integers and booleans, such as nonlinear arithmetic) as Lean 4 theorems in `lean/` (`lean-NAME/` beside a file). Prove them in `Proofs.lean` (import `KeiObligations` only; no new syntax, metaprograms, `axiom`, attributes or `set_option`); with Lean (`KEI_LEAN` or `lake` on the PATH), `verify`, `build` and `cert` check each theorem against the current statement and count it as `proved(lean)`, below `proved`. Such a `K0302` carries `lean` (theorem name and statement) |
| `kei cert --diff OLD NEW` | `K0603` when assurance drops, a public function, `property` or `example` disappears (another function only when something new or rewritten is proved less), or an escape or trusted extern appears; lists contract changes for review |
| `kei spec-lock [path]` | freeze what the package promises in `kei.spec` (`NAME.spec` for a file): public functions (signature with parameter names, `requires`, `ensures`, and a single-`return` body), public spec fns and types, every `property` and `example`, protocols and actor views, and everything those name, transitively; while it exists, every command stops on a difference (`K0604`). `decreases`, private helpers and lemmas stay free. Only a human runs it, after reviewing the change; MCP does not offer it |
| `kei review [--base REF] [--markdown \| --json]` | what a human must read versus what the machine checked, against the merge base; a changed `kei.spec` is always listed. A proved body under an unchanged contract is machine-checked only when the contract decides the result (`determined` in `kei cert`); other bodies, those taking a capability, and helpers they reach are listed, with the first input (from the new `example`s, then random) where old and new bodies differ (`fee(amount = 500)`: 5 -> 10), or how many inputs agreed (not a proof) |
| `kei fmt [path] [--check]` | format in place (whitespace only) |
| `kei doc [path] [--html] [--private] [-o DIR]` | API pages: each declaration as written (a function up to its body, with its contract; types, spec fns and single-`return` functions in full) and the `//` comment above it; `std` for the standard library |
| `kei explain CODE` | explain a diagnostic code |
| `kei spec [--skill]` | this document and the proof patterns; `--skill` prints an agent skill file |
| `kei mcp` | MCP server for agents (`kei_check`, `kei_verify`, `kei_test`, `kei_check_protocol`, `kei_cert`, `kei_build`, `kei_fmt`, `kei_fix`, `kei_review`, `kei_explain`, `kei_doc`, all strict) |
| `kei lsp` | language server (diagnostics on open and save, hover, go to definition, quick fixes) |
| `kei new`, `kei mod init/tidy/download/verify/graph`, `kei get` | modules |

`path` is a `.kei` file or a package directory (default `.`); `dir/...` covers every package below `dir` for `check`, `verify`, `test` and `cert`. Every command but `kei doc` accepts `--json`. `--strict` (or `KEI_STRICT=1`) refuses the escape hatches (`K0601`) and requires every `property` to be proved (`K0602`).

## Diagnostic codes

| Code | Meaning |
|---|---|
| `K0101` | unexpected character or unknown escape |
| `K0102` | literal out of range (`Int`, or an `F64` that rounds to infinity) |
| `K0103` | unterminated string |
| `K0110` | syntax error |
| `K0120` | `kei fmt` could not format the file |
| `K0201` | unknown name, or a function removed from Kei (the message names its replacement) |
| `K0202` | type mismatch (also: `reveal` of a non-opaque function) |
| `K0203` | assignment to a `let` binding |
| `K0204` | wrong number of arguments |
| `K0205` | duplicate definition |
| `K0206` | a path without `return` |
| `K0207` | specification-only construct in code |
| `K0208` | a code function called in a specification (or one whose body is not `{ return <expr> }`), a spec fn called in code, or a lemma called inside an expression |
| `K0209` | capability misuse |
| `K0210` | `while` without `decreases` |
| `K0211` | invalid or missing `main` |
| `K0212` | a type without finite values |
| `K0213` | malformed `spec fn` or `lemma fn` |
| `K0214` | non-exhaustive or duplicate `match` arms |
| `K0215` | recursion without `decreases`, or a recursive opaque spec fn |
| `K0216` | `extern fn` outside the standard library |
| `K0217` | invalid `inout` use or aliasing |
| `K0218` | `decreases *` or a channel in a function without capabilities |
| `K0219` | generics misuse (type arguments not inferable) |
| `K0220` | too many generic instances |
| `K0221` | import cycle |
| `K0222` | package not found |
| `K0223` | unused import |
| `K0224` | `kei.mod` or `kei.sum` error, or a module for a newer language version |
| `K0225` | invalid `?` |
| `K0226` | structural `==` that recurses through an array |
| `K0227` | misused function value |
| `K0228` | recursion through a function value |
| `K0229` | misused scope, task or channel end |
| `K0230` | an `example` without a call or an `assert` |
| `K0231` | a protocol without an action, or an action parameter whose values cannot be tried one by one |
| `K0232` | a protocol reaches a state that breaks an invariant or makes an action fail (with the shortest trace) |
| `K0233` | a protocol action never taken within the explored depth, or an actor action never run |
| `K0234` | a guard that no protocol invariant needs (warning) |
| `K0235` | an actor that does not match its protocol (no such protocol, an unknown action, other parameters, no action) |
| `K0236` | an actor whose view parts from its protocol's state, or whose action fails, on a random action sequence |
| `K0237` | a comparison, `hash_of` or `to_str` on a type parameter without the constraint it needs (`T: Ord`, `T: Eq`, `T: Hash`, `T: Show`) |
| `K0238` | a comparison, `hash_of`, `to_str` or a type argument whose type lacks `Eq`, `Ord`, `Hash` or `Show` |
| `K0239` | a malformed constraint (unknown name, `Eq` or `Hash` declared, a part without an order or `Show`, a recursive type declared `Ord` or `Show`) |
| `K0240` | protocol invariants not proved by induction: known only for the explored states (warning) |
| `K0241` | a secret value decides a branch, an index, a comparison or a division, or goes where a public value is expected |
| `K0242` | an unused private function or type (warning) |
| `K0243` | `break` or `continue` outside of a loop |
| `K0244` | a struct's `where` about values that hold the struct |
| `K0301` | counterexample found |
| `K0302` | solver limit reached, or unknown |
| `K0303` | solver not found or failed |
| `K0304` | contradictory `requires` (spec check) |
| `K0305` | trivial `ensures` (spec check, warning) |
| `K0306` | surviving mutant (spec check, warning) |
| `K0308` | an `ensures` no result can meet (spec check, warning) |
| `K0309` | an `example` that restates the contracts (spec check, warning) |
| `K0307` | the Lean proofs of `kei export-lean` could not be checked, or a theorem was not accepted |
| `K0401` | property-based test failed |
| `K0402` | simulation failed (`kei test --simulate`): a seed whose run did not exit with status 0 |
| `K0501` | the C compiler or a generated test program failed |
| `K0601` | escape hatch refused by `--strict` |
| `K0602` | unproved `property` under `--strict` |
| `K0603` | assurance lowered in `kei cert --diff` |
| `K0604` | something frozen by `kei spec-lock` differs from `kei.spec` |

## Not in the language, on purpose

Null, exceptions, implicit conversions, overloading, macros, global mutable state, shadowing, semicolons, function pointers at run time, and format strings. There is one way to write each thing.

Not supported yet: nested arrays `[[T]]` (wrap in a struct), `==` on arrays in code, quantifier trigger annotations.

## Compatibility

From Kei 1.0, any program proved and built by Kei 1.x is accepted and proved, and behaves the same, under every later 1.y. The exceptions are fixes to verifier soundness bugs, security fixes, behavior the spec leaves open (`hash_of`, timing, scheduling) and solver updates, which can turn a proof `unknown`. New syntax uses words that are special only in their position, so no keywords are added. A removed form first gets a diagnostic naming its replacement, with a fix that `kei fix` applies. A removed function is a row in `compiler/migrate`: calling it reports `K0201` with the replacement, and `kei fix` rewrites the call and adds any needed import. The `kei X.Y` line in `kei.mod` names the language version the module is written for; `kei new` writes the current one; a newer version is refused (`K0224`).
