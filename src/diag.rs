//! Diagnostics: every message has a stable code, a position, and optionally
//! a counterexample and a repair hint. Rendered as human text or JSON.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
pub struct Span {
    pub line: u32,
    pub col: u32,
    /// index into the loader's file table
    #[serde(skip)]
    pub file: u16,
}

#[derive(Debug, Clone, Serialize)]
pub struct Diag {
    pub code: &'static str,
    pub severity: &'static str,
    pub message: String,
    pub file: String,
    pub line: u32,
    pub col: u32,
    /// For a code that covers several kinds of error, the stable name of
    /// this one (one of `REASONS`, ADR 0058).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(skip)]
    pub file_id: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counterexample: Option<Vec<(String, String)>>,
    /// The function's arguments on entry for this counterexample (the
    /// counterexample itself may show values from inside a loop).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inputs: Option<Vec<(String, String)>>,
    /// Result of running the function on the counterexample (roadmap X2):
    /// `{"status": "reproduced" | "not_reproduced" | "not_run", ...}`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replay: Option<serde_json::Value>,
    /// A machine-applicable repair (roadmap D2): `kei fix` applies it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<crate::fixes::Fix>,
    /// The undecided obligation as a Lean 4 theorem (roadmap V6):
    /// `{"name": ..., "statement": ...}`; `kei export-lean` writes it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lean: Option<serde_json::Value>,
    /// Candidate loop invariants that the prover checked (roadmap X6).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestion: Option<serde_json::Value>,
    /// The same, as lines for the text rendering.
    #[serde(skip)]
    pub suggestion_text: Option<String>,
    /// The source line the diagnostic points at, for the text rendering.
    #[serde(skip)]
    pub source_line: Option<String>,
}

impl Diag {
    pub fn error(code: &'static str, span: Span, message: impl Into<String>) -> Diag {
        Diag {
            code,
            severity: "error",
            message: message.into(),
            file: String::new(),
            line: span.line,
            col: span.col,
            reason: None,
            hint: None,
            file_id: span.file,
            counterexample: None,
            inputs: None,
            replay: None,
            fix: None,
            lean: None,
            suggestion: None,
            suggestion_text: None,
            source_line: None,
        }
    }
    pub fn with_hint(mut self, h: impl Into<String>) -> Diag {
        self.hint = Some(h.into());
        self
    }
    pub fn render(&self) -> String {
        let mut s = if self.file.is_empty() && self.line == 0 {
            format!("{}[{}]: {}", self.severity, self.code, self.message)
        } else {
            format!("{}:{}:{}: {}[{}]: {}", self.file, self.line, self.col, self.severity, self.code, self.message)
        };
        if let Some(src) = &self.source_line {
            s.push_str(&excerpt(src, self.line, self.col));
        }
        if let Some(cex) = &self.counterexample {
            if !cex.is_empty() {
                let parts: Vec<String> = cex.iter().map(|(k, v)| format!("{k} = {v}")).collect();
                s.push_str(&format!("\n  counterexample: {}", parts.join(", ")));
            }
        }
        if let Some(r) = &self.replay {
            if let Some(note) = r["note"].as_str() {
                s.push_str(&format!("\n  {note}"));
            }
        }
        if let Some(h) = &self.hint {
            s.push_str(&format!("\n  hint: {h}"));
        }
        if let Some(n) = self.lean.as_ref().and_then(|l| l["name"].as_str()) {
            s.push_str(&format!("\n  lean: this obligation can be proved in Lean 4 instead; `kei export-lean` writes it as `{n}`"));
        }
        if let Some(t) = &self.suggestion_text {
            s.push_str(t);
        }
        if let Some(f) = &self.fix {
            if self.suggestion.is_some() {
                // `kei fix` repairs what fails to load; proofs stay a decision
                s.push_str(&format!("\n  fix: {} (the `fix` edits in --json output, or a quick fix in the editor)", f.description));
            } else {
                s.push_str(&format!("\n  fix: {} (`kei fix` applies it)", f.description));
            }
        }
        s
    }
}

/// The source line with its number and a `^~~~` under the word at `col`:
///
/// ```text
///    |
///  3 |     y = 3
///    |     ^
/// ```
fn excerpt(src: &str, line: u32, col: u32) -> String {
    if col == 0 {
        return String::new();
    }
    let num = line.to_string();
    let pad = " ".repeat(num.len());
    let cs: Vec<char> = src.chars().collect();
    let start = (col as usize - 1).min(cs.len());
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut end = start;
    while end < cs.len() && word(cs[end]) && word(cs[start]) {
        end += 1;
    }
    let width = (end - start).max(1);
    // keep tabs so the caret lines up under the source
    let lead: String = cs[..start].iter().map(|c| if *c == '\t' { '\t' } else { ' ' }).collect();
    format!("\n  {pad} |\n  {num} | {src}\n  {pad} | {lead}^{}", "~".repeat(width - 1))
}

/// Explanations for `kei explain <code>`.
/// The `reason` values of the codes that cover several kinds of error
/// (ADR 0058): (code, reason, meaning). The names are stable: tools may
/// match on them. The Kei front end (compiler/check) sets them.
pub const REASONS: &[(&str, &str, &str)] = &[
    ("K0208", "spec_only_in_code", "a specification-only construct (`spec fn`, `pre`) used in code"),
    ("K0208", "impure_in_spec", "a function or `println` that is not pure, or changes its `inout` arguments, used in a specification"),
    ("K0208", "lemma_call", "a lemma called inside an expression instead of as a statement"),
    ("K0229", "binding", "a scope, task or channel bound the wrong way (`var` instead of `let`, a spawn or `channel` not in a `let` of its own, `cancel()` not a statement)"),
    ("K0229", "used_as_value", "a scope, task or channel stored, returned, passed or used other than as intended"),
    ("K0229", "in_specification", "a scope, task or channel used in a specification"),
    ("K0229", "in_function_literal", "a function literal that makes or uses a channel or awaits a task"),
    ("K0229", "needs_scope", "`spawn`, `channel` or `cancel` without a scope"),
    ("K0229", "needs_channel", "`send` or `recv` on something that is not a channel end"),
    ("K0229", "not_a_task", "`await` on something that is not a task"),
    ("K0229", "task_function", "the function given to `spawn` cannot run as that kind of task"),
    ("K0229", "channel_direction", "sending on a `Recv` end, receiving on a `Send` end, or sending outside a task"),
    ("K0229", "channel_lifetime", "a channel passed to a task that may outlive it"),
    ("K0229", "select_arm", "a malformed `select`"),
    ("K0241", "branch", "a secret value decides an `if`, `while`, `match`, `&&` or `||`"),
    ("K0241", "index", "a secret value used as an array index or a position in a string"),
    ("K0241", "compare", "a secret value compared with `==`, `!=`, `<`, `<=`, `>` or `>=`"),
    ("K0241", "divide", "a secret value divided (`/` or `%`)"),
    ("K0241", "shift", "a secret value used as the amount of a shift or rotation"),
    ("K0241", "public_place", "a secret value passed, stored, returned or printed where a public value is expected"),
    ("K0241", "secret_type", "`Secret<T>` with a T other than Int, Bool, Str or a refinement of one"),
    ("K0241", "not_secret", "`declassify` of a value that is not secret"),
];

/// The reasons of a code, for `kei explain`.
pub fn reasons(code: &str) -> Vec<(&'static str, &'static str)> {
    REASONS.iter().filter(|(c, _, _)| *c == code).map(|(_, r, m)| (*r, *m)).collect()
}

pub fn explain(code: &str) -> Option<&'static str> {
    Some(match code {
        "K0101" => "Unexpected character in source.",
        "K0102" => "Integer literal does not fit in a 64-bit signed integer.",
        "K0103" => "Unterminated string literal.",
        "K0110" => "Syntax error: the parser expected a different token here.",
        "K0120" => "`kei fmt` could not format the file: it could not be read or written, or (an internal error) the new layout would have changed its tokens. The file is left as it is.",
        "K0201" => "Unknown name: the variable, function or type is not defined.",
        "K0202" => "Type mismatch.",
        "K0203" => "Assignment to an immutable binding. Declare it with `var` to allow mutation.",
        "K0204" => "Wrong number of arguments in a call.",
        "K0205" => "Duplicate definition.",
        "K0206" => "Not all paths return a value. Every path of a function with a return type must end in `return`.",
        "K0207" => "Specification-only construct (forall/exists/==>/result) used in executable code.",
        "K0208" => "Only `spec fn`s and pure expression functions (`{ return <expr> }`) may be called inside specifications, `spec fn`s only there, and a `lemma fn` only as a statement of its own.",
        "K0209" => "Capability misuse: capability values (`Io` and the narrower `Fs`, `Net`, `Clock`, `Rand`, `Env`, `Proc`, `Console`) can only be received as parameters and passed on; they cannot be created or stored. `capability Name = Net + Clock` names a set of them. A capability can be passed only where it holds every member the parameter needs: `Io` holds all, a set holds its members; never the other way round. A set member must be a narrow capability or another declared set, not `Io`, and sets cannot be defined in terms of themselves (ADR 0029, 0057).",
        "K0210" => "`while` loops must declare `decreases` so termination can be proved.",
        "K0211" => "Invalid or missing `main`. The main package needs `fn main()` or `fn main(io: Io)`.",
        "K0212" => "A type with no finite value: every way to build it needs another value of a type that contains it. Make the recursion go through an enum variant that does not recurse, such as `Option` (an empty array does not end the recursion).",
        "K0213" => "Malformed `spec fn` or `lemma fn`: a spec fn must have a return type and a body `{ return <expr> }`, and no contracts; a lemma fn takes data only (no capabilities, no `inout`) and returns nothing.",
        "K0214" => "Invalid `match`: every variant must be covered exactly once (or use `_`).",
        "K0215" => "Recursive function or `spec fn` without `decreases`. Add a termination measure: an Int expression over the parameters that is non-negative and strictly smaller at every recursive call, or a value of a recursive type whose parts are passed to every recursive call.",
        "K0216" => "`extern fn` outside the standard library. Extern functions are implemented by the runtime and only std packages may declare them.",
        "K0217" => "Invalid `inout` use. Pass a mutable variable as `&x` to an `inout` parameter, in a call that is a statement of its own (`f(&x)`, `let r = f(&x)`), and do not mention `x` in the call's other arguments. `old(p)` names the entry value of an `inout` parameter and is only allowed in `ensures`.",
        "K0218" => "`decreases *` outside a function that takes a capability (`Io`, `Net`, `Proc`, ...; ADR 0029). A loop that may run forever (a server's accept loop) is only allowed where effects are visible; pure functions and specifications must terminate.",
        "K0219" => "Generic declaration misuse: the type arguments of a call or constructor could not be inferred (give the expected type, e.g. `let x: Option<Int> = None`), a generic type is used without type arguments or with the wrong number, or a `property`, `extern fn` or `main` is declared generic.",
        "K0220" => "Too many generic instances. A generic function probably calls itself with a growing type argument (`f<T>` calling `f<[T]>`), which would need infinitely many instances.",
        "K0221" => "Import cycle. Packages must form a directed acyclic graph; move shared declarations into a third package.",
        "K0222" => "Package not found. Check the import path; for a dependency run `kei get <module>` or `kei mod tidy`.",
        "K0223" => "Unused import. Remove it; every dependency of a package must be used.",
        "K0226" => "`==` in a specification on a type whose equality recurses through an array (an enum holding an array of itself). Its termination cannot be shown yet; compare the parts you need with a recursive spec fn of your own.",
        "K0227" => "Misused function value. A function type `fn(A) -> R` can only be the type of a parameter of an ordinary function or spec fn; a function literal `fn(x: A) -> R { return e }` or a function's name can only be passed as an argument for such a parameter, and a parameter of function type can only be called or passed on. Function literals are pure: they cannot use `Io` or another function value. Generic functions and functions with `inout` parameters cannot be passed; wrap the call in a function literal.",
        "K0229" => "Misused scope, task or channel: inside `scope s { ... }`, `let t = s.spawn(f, x)` starts a task whose `f` returns a value, and the statement `s.spawn(f, x)` starts a task without a handle whose `f` returns nothing; `f` must name a function without `inout` parameters (it may take capabilities the spawner holds), and a channel given to a task without a handle must be made directly in the scope's body or outside it; a task can only be awaited (`t.await`) and a scope only used as `s.spawn(...)` or `s.cancel()`: neither can be stored, returned, passed or captured, so no task outlives its scope. Tasks and scopes cannot appear in specifications.",
        "K0228" => "Recursion through a function value: a function passed as a value ends up calling itself through the function it was passed to. Its termination cannot be checked (`decreases` belongs to direct recursion); write the recursion in a named function with `decreases`.",
        "K0225" => "Invalid `?`. `e?` takes the value out of `Ok`/`Some` and otherwise returns the `Err`/`None` from the function, so the function must return `Result<_, E>` with the same error type (or `Option<_>`). It is only allowed as the whole value of a `let`, an assignment, a `return` or a call statement; bind the value first (`let v = f()?`) to use it in a larger expression.",
        "K0224" => "Module error: kei.mod is invalid, a dependency could not be resolved, or a checksum in kei.sum does not match.",
        "K0230" => "Malformed `example`: an example must call at least one function and `assert` at least one fact about the outcome, so that it states a concrete case of a contract. Examples cannot be called.",
        "K0231" => "Malformed `protocol`: a protocol needs at least one `action`, and every action parameter must be `x in lo..hi` (an Int range) or have a type whose values can be tried one by one: `Bool`, or an enum whose variants have no fields.",
        "K0232" => "Protocol violation (`kei check-protocol`, `kei test`): exploring the protocol's states breadth first reached a state where an invariant is false, or an action whose contract fails (an index out of range, an overflow, a broken `requires` of a function it calls), or the initial state cannot be built. The diagnostic shows the shortest trace of actions from the initial state. Fix the protocol, or the invariant if it asks for more than you mean.",
        "K0233" => "Action never taken (`kei check-protocol`): within the explored depth, no reachable state enables the action, so nothing about it was checked and the protocol's success says nothing about it. Fix its guards, or raise `--depth` if it needs a longer run to become enabled. For an actor, an action that never ran in the random sequences was not tested: raise `--steps` or `--sequences`, or check the protocol's guards.",
        "K0240" => "Protocol invariants not proved by induction (`kei check-protocol`, warning): the prover could not show that the initial state satisfies every invariant and that each action, run from a state that satisfies them and its guards, keeps them. The explorer found no violation, but unless it reached every state, that holds only for traces up to the explored depth, and the proofs of the actions and of actors that implement the protocol assume the invariants. Strengthen the invariants (state what every reachable state satisfies, such as the sizes of arrays and how the variables relate) until each step keeps them; the certificate then records `assurance: proved`.",
        "K0241" => "A secret value used where its value would show in what the program does (roadmap S6, ADR 0064). A `Secret<T>` (T is Int, Bool or Str, or a refinement of one) may be added, subtracted, multiplied, negated, concatenated, cut with `substr` and indexed at public positions, and `len` of it is public; it cannot decide a branch (`if`, `while`, `match`, `&&`, `||`), be an index, be compared or divided, or go where a public value is expected (a parameter, field or result that is not `Secret`, `println`). A public value goes where a secret is expected without a conversion. Compare secret strings with `crypto.equal`, which takes the same time for every input; its answer is a `Secret<Bool>` too, so a MAC check reads `declassify(crypto.equal(a, b))`. When a value is public by design (a MAC check's outcome, a decrypted message the caller asked for), write `declassify(x)`: the certificate lists each function that does (`declassifies`), and `kei review` asks a person to read it. In specifications a `Secret<T>` is just a T.",
        "K0308" => "An `ensures` no result can meet (spec check, warning): with the `requires` and the types, the `ensures` of the function contradict each other, so it can only be proved by never returning (a loop with `decreases *`). Every caller then learns `false` after the call: the code that follows is unreachable and each of its obligations holds vacuously. A function that may return must promise something it can deliver. A trusted `extern` with such a contract is reported as failed evidence in `kei cert`.",
        "K0234" => "Guards no invariant needs (`kei check-protocol`, warning): a mutant of the protocol in which the action ignores its guards still satisfies every invariant within the explored depth. Either an invariant is missing (state the property the guards protect), or the guards are not needed. Some guards protect properties about histories that a state invariant cannot express.",
        "K0235" => "An actor that does not fit its protocol: `actor A implements P` must name a protocol of the same package and have at least one action, and each of its actions must be named after an action of P and take the same parameters with the same types in the same order (an `Int` for `x in lo..hi`; a refinement type would be assumed by the action and never checked). Only these errors are reported until they are fixed, because the generated functions would fail in less helpful ways.",
        "K0236" => "An actor parts from its protocol (`kei check-protocol`, `kei test`, `kei cert`): a random sequence of actions that the protocol allows, run on the protocol and on the actor side by side, ends with the actor's view (its `refines`) different from the protocol's state, with a failing action, or with a view that cannot be computed (an index out of range or an overflow in `refines`). The trace is shrunk to the fewest actions found and its last line shows the state variables that differ; the seed reproduces it. `kei verify` proves the same property for every state and usually points at the same action.",
        "K0237" => "A comparison on a value of a type parameter that lacks the constraint it needs: `<`, `<=`, `>`, `>=` need `T: Ord`, and `==`, `!=` in code need `T: Eq` (or `Ord`). Declare the constraint where the type parameter is introduced, e.g. `fn larger<T: Ord>(a: T, b: T) -> T`. `hash_of(x)` needs `T: Hash` and `to_str(x)` needs `T: Show`. Contracts compare every type with structural `==` and need no constraint for it (ADR 0052, 0062, 0063).",
        "K0238" => "A type lacks a constraint that is needed: a comparison in code on a type without `Eq` (a struct holding an array, say), an order on a type without `Ord`, or a call whose inferred type argument lacks a constraint of the type parameter (`arrays.sort` of a struct that does not declare `Ord`). A struct or enum has `Eq` when all its parts do, and `Ord` when it declares `struct V: Ord { .. }` (ordered by its fields in declaration order). It has `Hash` when all its parts do (`F64` does not), and `Show` when it declares `struct V: Show { .. }`, for `to_str`. Arrays, function values and recursive types have none of them in code; sort them by a key with `arrays.sort_by_key`.",
        "K0239" => "A malformed constraint: a name other than `Eq`, `Ord`, `Hash` and `Show`; `: Eq` or `: Hash` on a declaration (every type whose parts have them has them, so they are not declared); a constraint declared twice; `Ord` or `Show` declared on a struct or enum one of whose parts lacks it (an array, a type that does not declare it) or that is recursive; or a constraint on a struct's or enum's own type parameters (declare `enum E<T>: Ord` instead, which orders the instances whose type arguments are ordered).",
        "K0301" => "Verification failed: the SMT solver found a counterexample to a proof obligation.",
        "K0302" => "Verification inconclusive: the SMT solver timed out or returned unknown. Strengthen invariants or split the function.",
        "K0303" => "SMT solver not found. Install z3 or set KEI_Z3.",
        "K0304" => "Contradictory `requires` (`kei verify --spec-check`): no input satisfies the preconditions together with the parameter types, so every proof about the function holds vacuously and says nothing. Remove or fix the contradiction.",
        "K0305" => "Trivial `ensures` (`kei verify --spec-check`, warning): the clause follows from the `requires` and the types alone, so it asks nothing of the body. Relate `result` (or the final values of `inout` parameters) to the inputs, or drop a clause that only restates a type.",
        "K0306" => "Surviving mutant (`kei verify --spec-check`, warning): after a small change to the body (such as `<` to `<=`, `1` to `2`, or dropping an assignment) the function still verifies, so the contract does not decide that detail. Strengthen `ensures` until the change breaks the proof, or ignore it when both versions really behave the same (an equivalent mutant).",
        "K0307" => "Lean proofs not accepted (`kei export-lean`, roadmap V6): the package has a `lean/Proofs.lean` (`lean-NAME/` beside a file) with theorems for undecided obligations, and either the project could not be checked (Lean not found: set KEI_LEAN to a Lean 4 toolchain directory or put `lake` on the PATH; `lake build` failed, often because a theorem proves a statement Kei no longer asks for, which `kei export-lean` lists; the kernel rejected a declaration; or Proofs.lean imports something other than KeiObligations or uses new syntax, metaprograms, `axiom`, attributes, `set_option`, string literals or foreign code), or one theorem was not accepted (it does not prove the statement Kei makes now, or it depends on `sorry` or an axiom beyond propext, Classical.choice and Quot.sound). The obligations stay undecided (`K0302`).",
        "K0401" => "Property-based test failed: a generated input violated the contract of the compiled program.",
        "K0402" => "Simulation failed (`kei test --simulate`, roadmap C4): with the seed shown, the package's `main`, run on the deterministic scheduler (one thread, tasks interleaved by a seeded generator, a virtual clock, an in-memory network), did not exit with status 0: a runtime check failed, the tasks deadlocked, the run did not finish, or the program exited with an error. The same seed replays the same interleaving: run the `reproduce` command, add output, and fix the race.",
        "K0501" => "C compiler failed.",
        "K0601" => "Escape hatch refused by --strict (or KEI_STRICT=1): --no-verify, --allow-tested and a solver timeout above the default lower the guarantee, so strict mode does not accept them. Prove the code instead, or drop --strict where weaker evidence is acceptable.",
        "K0602" => "Unproven property under --strict: a `property` that is only tested is accepted normally, but strict mode requires every property to be proved. Strengthen the contracts of the functions it calls, or turn the property into a test elsewhere.",
        "K0604" => "Frozen contract changed (`kei spec-lock`): the package has a `kei.spec` record (`NAME.spec` for a single file), and something it froze differs: a public function's signature (parameter names included), `requires`, `ensures` or single-`return` body, a public spec fn or type, a `property` or `example`, a protocol, or a definition or type any of these use; or a frozen item disappeared, or a new one appeared. A record that cannot be read, and one file of a frozen package checked on its own, are errors too. Every command that loads the package stops. Change the implementation or the proof instead; if the contract itself must change, a human reviews the change and runs `kei spec-lock` again. A `decreases` clause and private helpers are not frozen.",
        "K0603" => "Assurance lowered (`kei cert --diff`): a function's level dropped (for example proved -> tested), a function disappeared, or a new escape (unproven property, `decreases *`, raised timeout) or trusted extern appeared. Such a change needs human review.",
        _ => return None,
    })
}
