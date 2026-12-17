//! Verification-condition generation by symbolic execution, discharged with an
//! SMT solver (Z3 by default) through SMT-LIB2 text.
//!
//! Semantics: `Int` is a 64-bit signed integer. Every executable arithmetic
//! operation carries an obligation that its mathematical result fits in 64 bits,
//! so the generated C code can never overflow. Specification arithmetic
//! (contracts, invariants, asserts) is mathematical (unbounded).
//!
//! Arrays, structs and enums are SMT algebraic datatypes; arrays are a pair of
//! an SMT array and a length. Because Kei values have value semantics (no
//! aliasing), no heap model is needed.

use crate::ast::*;
use crate::diag::{Diag, Span};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as FmtWrite;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::rc::Rc;

const MIN: &str = "(- 9223372036854775808)";
const MAX: &str = "9223372036854775807";

const PRELUDE: &str = "(define-fun tdiv ((a Int) (b Int)) Int (ite (>= a 0) (ite (> b 0) (div a b) (- (div a (- b)))) (ite (> b 0) (- (div (- a) b)) (div (- a) (- b)))))
(define-fun tmod ((a Int) (b Int)) Int (- a (* b (tdiv a b))))
";

/// String operations over the `Str` datatype.
const STR_PRELUDE: &str = "(define-fun str_eq ((a Str) (b Str)) Bool (and (= (ln_Str a) (ln_Str b)) (forall ((i Int)) (=> (and (<= 0 i) (< i (ln_Str a))) (= (select (dat_Str a) i) (select (dat_Str b) i))))))
(define-fun str_cat ((a Str) (b Str)) Str (mk_Str (lambda ((i Int)) (ite (< i (ln_Str a)) (select (dat_Str a) i) (select (dat_Str b) (- i (ln_Str a))))) (+ (ln_Str a) (ln_Str b))))
(define-fun str_sub ((s Str) (lo Int) (hi Int)) Str (mk_Str (lambda ((i Int)) (select (dat_Str s) (+ i lo))) (- hi lo)))
(declare-fun str_of_int (Int) Str)
(define-fun str_canon ((s Str)) Str (mk_Str (lambda ((i Int)) (ite (and (<= 0 i) (< i (ln_Str s))) (select (dat_Str s) i) 0)) (ln_Str s)))
";

/// The string operations for the first, proof-only pass: the same
/// definitions, except that `str_canon` is a function whose defining
/// equation is instantiated for each application rather than expanded
/// everywhere. Expanded, its lambda can keep Z3 from settling a fact that
/// follows by congruence alone (equal elements counted alike in a recursive
/// spec over an array of strings); a pass that must produce a model keeps
/// the expanded form, which needs no quantifier.
const STR_PRELUDE_PROOF: &str = "(define-fun str_eq ((a Str) (b Str)) Bool (and (= (ln_Str a) (ln_Str b)) (forall ((i Int)) (=> (and (<= 0 i) (< i (ln_Str a))) (= (select (dat_Str a) i) (select (dat_Str b) i))))))
(define-fun str_cat ((a Str) (b Str)) Str (mk_Str (lambda ((i Int)) (ite (< i (ln_Str a)) (select (dat_Str a) i) (select (dat_Str b) (- i (ln_Str a))))) (+ (ln_Str a) (ln_Str b))))
(define-fun str_sub ((s Str) (lo Int) (hi Int)) Str (mk_Str (lambda ((i Int)) (select (dat_Str s) (+ i lo))) (- hi lo)))
(declare-fun str_of_int (Int) Str)
(declare-fun str_canon (Str) Str)
(assert (forall ((s Str)) (! (= (str_canon s) (mk_Str (lambda ((i Int)) (ite (and (<= 0 i) (< i (ln_Str s))) (select (dat_Str s) i) 0)) (ln_Str s))) :pattern ((str_canon s)))))
";

/// The builtin hash of a base type (L7b) and the sort of its argument.
pub(crate) fn prim_hash(name: &str) -> Option<&'static str> {
    match name {
        "__hash_int" => Some("Int"),
        "__hash_str" => Some("Str"),
        "__hash_bool" => Some("Bool"),
        _ => None,
    }
}

/// The builtin that shows a base type other than Int (L7b), which `to_str`
/// of that type becomes, and the sort of its argument (`U64` is an Int).
pub(crate) fn show_builtin(name: &str) -> Option<&'static str> {
    match name {
        "__show_str" => Some("Str"),
        "__show_bool" => Some("Bool"),
        "__show_f64" => Some("Float64"),
        "__show_u64" => Some("Int"),
        _ => None,
    }
}

/// The bytewise order of strings (L7, ADR 0052). `str_fd a b` is the first
/// position where a and b differ, or the length of the shorter one: the
/// two axioms describe a value that always exists and is unique, so they
/// add nothing false, and they make the order a formula without recursion,
/// whose transitivity and totality the solver finds by instantiation.
const STR_ORDER: &str = "(declare-fun str_fd (Str Str) Int)
(assert (forall ((a Str) (b Str)) (! (let ((k (str_fd a b))) (and (<= 0 k) (<= k (ln_Str a)) (<= k (ln_Str b)) (or (= k (ln_Str a)) (= k (ln_Str b)) (not (= (select (dat_Str a) k) (select (dat_Str b) k)))))) :pattern ((str_fd a b)))))
(assert (forall ((a Str) (b Str) (i Int)) (! (=> (and (<= 0 i) (< i (str_fd a b))) (= (select (dat_Str a) i) (select (dat_Str b) i))) :pattern ((str_fd a b) (select (dat_Str a) i)) :pattern ((str_fd a b) (select (dat_Str b) i)))))
(define-fun str_le ((a Str) (b Str)) Bool (let ((k (str_fd a b))) (or (= k (ln_Str a)) (and (< k (ln_Str b)) (< (select (dat_Str a) k) (select (dat_Str b) k))))))
";

type FactId = u32;
type VarSnapshot = Rc<Vec<(String, String, TypeRef)>>;

struct Fact {
    text: String,
    /// Constant IDs (`name@ID`) referenced free in `text`.
    syms: Vec<u32>,
    /// If `text` is a fresh binding definition `(= x@ID rhs)` created when `x@ID`
    /// was introduced, COI only follows it backwards from `ID` unless `ID` is
    /// constrained by a non-type-fact assertion (e.g. a branch guard).
    def_lhs: Option<u32>,
    /// True for type-invariant / length-bound facts (as opposed to program
    /// guards, contracts, or assertions).
    is_type_fact: bool,
    /// True for built-in field/length bounds (`0 <= ln_*(x) <= MAX`, `MIN <= x.f <= MAX`)
    /// that only bound selectors already referenced by non-type facts; checked in
    /// the post-fixpoint pass so unread struct fields do not pollute `needed_sels`.
    is_sel_bound: bool,
    /// True ONLY for universally inhabited built-in range facts (Int range, F64
    /// finite, Str/Array length bounds, Str byte range, and element quantifiers
    /// whose element type contains no refinement/recursive type). Alias predicates,
    /// recursive `wf_T`, and enum variant facts leave this false so `try_merge_if`
    /// always guards them under the branch condition.
    is_builtin_range: bool,
    /// For quantified element invariants from `push_type_facts` (and `str_cat`
    /// definitions), the selector tokens that must ALL be needed before COI
    /// keeps this fact in the fast pass.
    forall_sels: Vec<String>,
    /// True for non-type quantified facts referencing at least one `dat_*` selector;
    /// COI only keeps them when at least one of their `dat_*` selectors is needed.
    gated_forall: bool,
    /// Selector tokens (`dat_*`, `ln_*`, `Struct__field`) referenced in `text`.
    sels: Vec<String>,
    /// Constant IDs appearing inside `(dat_* ...)` or `(str_* ...)` subexpressions.
    dat_syms: Vec<u32>,
    /// Byte spans `(a_s, a_e, b_s, b_e)` if `text` is a top-level `(=> A B)`.
    imp: Option<(u32, u32, u32, u32)>,
}

#[derive(Debug, Clone)]
struct Vc {
    kind: String,
    span: Span,
    assume: Vec<FactId>,
    goal: String,
    /// user-visible variables in scope: (name, SMT term, type)
    vars: VarSnapshot,
}

type Env = HashMap<String, (String, TypeRef)>;

#[derive(Clone)]
struct State {
    env: Env,
    assume: Vec<FactId>,
    returned: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Proved,
    Failed,
    Unknown,
}

#[derive(Debug, Clone, Serialize)]
pub struct FnReport {
    pub name: String,
    pub kind: &'static str,
    pub status: Status,
    pub obligations: usize,
    pub proved: usize,
    /// obligations proved in Lean 4 rather than by the SMT solver (roadmap V6)
    #[serde(skip_serializing_if = "is_zero")]
    pub lean: usize,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

pub struct Outcome {
    pub reports: Vec<FnReport>,
    pub diags: Vec<Diag>,
}

/// The solver: `$KEI_Z3`, the one bundled with a release, or `z3` on the PATH.
pub fn z3_path() -> String {
    if let Ok(p) = std::env::var("KEI_Z3") {
        return p;
    }
    crate::bundled("z3").map(|p| p.display().to_string()).unwrap_or_else(|| "z3".to_string())
}

/// Mangled name of a (base) value type, used for SMT sorts and C helpers.
pub fn tid(prog: &Program, t: &TypeRef) -> String {
    match prog.base(t) {
        TypeRef::Int => "int".into(),
        TypeRef::F64 => "f64".into(),
        TypeRef::Bool => "bool".into(),
        TypeRef::Str => "str".into(),
        TypeRef::Named(n) => n,
        TypeRef::Array(e) => format!("arr_{}", tid(prog, &e)),
        _ => "unit".into(),
    }
}

fn sum(k: i64, parts: Vec<String>) -> String {
    if parts.is_empty() {
        k.to_string()
    } else {
        format!("(+ {k} {})", parts.join(" "))
    }
}

fn wf_name(n: &str) -> String {
    format!("|wf_{n}|")
}

fn ks_name(n: &str) -> String {
    format!("|ks_{n}|")
}

fn sf_name(n: &str) -> String {
    format!("|sf_{n}|")
}

/// A fixed-width integer builtin (ADR 0017): the operation and the type,
/// e.g. `wrap_u32` → ("wrap", "U32"), `rotr<U32>` → ("rotr", "U32").
pub fn fixed_builtin(name: &str) -> Option<(&str, &str)> {
    match name {
        "wrap_byte" => return Some(("wrap", "Byte")),
        "wrap_u16" => return Some(("wrap", "U16")),
        "wrap_u32" => return Some(("wrap", "U32")),
        "wrap_i32" => return Some(("wrap", "I32")),
        _ => {}
    }
    let (op, rest) = name.split_once('<')?;
    let kind = rest.strip_suffix('>')?;
    let ops = ["wrapping_add", "wrapping_sub", "wrapping_mul", "bit_and", "bit_or", "bit_xor", "bit_not", "shl", "shr", "rotl", "rotr"];
    if ops.contains(&op) && ["Byte", "U16", "U32", "I32", "U64"].contains(&kind) {
        return Some((op, kind));
    }
    None
}

/// The F64 builtins (ADR 0033).
pub fn is_f64_builtin(name: &str) -> bool {
    matches!(name, "f64_from" | "f64_to_int" | "f64_floor" | "f64_ceil" | "f64_sqrt" | "f64_abs")
}

/// The U64 builtins that are not type-indexed (ADR 0030).
pub fn is_u64_builtin(name: &str) -> bool {
    matches!(name, "u64_from" | "u64_to_int" | "u64_of" | "u64_hi" | "u64_lo" | "u64_lt" | "u64_le")
}

const TWO63: &str = "9223372036854775808";
const TWO64: &str = "18446744073709551616";

/// An F64 is finite: never NaN or an infinity (ADR 0033).
fn finite(t: &str) -> String {
    format!("(not (or (fp.isNaN {t}) (fp.isInfinite {t})))")
}

/// The exact SMT term of a finite F64, from its bits.
fn fp_lit(v: f64) -> String {
    let b = v.to_bits();
    format!("(fp #b{} #b{:011b} #b{:052b})", b >> 63, (b >> 52) & 0x7ff, b & ((1u64 << 52) - 1))
}

fn in_range(t: &str) -> String {
    format!("(and (<= {MIN} {t}) (<= {t} {MAX}))")
}

fn int_lit(v: i64) -> String {
    if v < 0 {
        format!("(- {})", (v as i128).abs())
    } else {
        v.to_string()
    }
}

/// Precomputed read-only index over `Program`, shared across all verification workers.
pub(crate) struct ProgCtx<'a> {
    pub(crate) prog: &'a Program,
    pub(crate) fns: HashMap<&'a str, &'a FnDecl>,
    pub(crate) types: HashMap<&'a str, &'a TypeAlias>,
    pub(crate) structs: HashMap<&'a str, &'a StructDecl>,
    pub(crate) enums: HashMap<&'a str, &'a EnumDecl>,
    pub(crate) variants: HashMap<&'a str, (&'a EnumDecl, usize)>,
    pub(crate) groups: HashMap<String, usize>,
    refines_cache: HashMap<&'a str, bool>,
    datatypes_full: std::sync::OnceLock<String>,
    /// named types that contain themselves (roadmap L3): their type facts are
    /// the recursive predicate `wf_T`, and `decreases` on them uses `ks_T`
    rec_types: Vec<String>,
    /// recursive `spec fn`s: defined with `define-funs-rec`
    rec_specs: HashSet<String>,
    /// Short SMT names for module-qualified / generic struct and enum types,
    /// avoiding repeating 45-character module paths on every selector/sort.
    smt_names: HashMap<&'a str, String>,
    rev_smt_names: HashMap<String, &'a str>,
    /// the actions of actors (roadmap V8): each must do to its view what
    /// the protocol's action does to the protocol's state
    pub(crate) steps: HashMap<&'a str, Step<'a>>,
}

/// An action `A@a` of an actor, and the protocol action `P@a` that it
/// implements.
pub(crate) struct Step<'a> {
    pub(crate) action: &'a FnDecl,
    pub(crate) view: &'a str,
    label: &'a str,
    protocol: &'a str,
}

impl<'a> ProgCtx<'a> {
    pub(crate) fn new(prog: &'a Program) -> Self {
        let fns = crate::ast::index_by_name(&prog.fns, |f| f.name.as_str());
        let types = crate::ast::index_by_name(&prog.types, |t| t.name.as_str());
        let structs = crate::ast::index_by_name(&prog.structs, |s| s.name.as_str());
        let enums = crate::ast::index_by_name(&prog.enums, |e| e.name.as_str());
        let variants = crate::ast::index_variants(&prog.enums);
        let groups = crate::ast::recursion_groups(prog);
        let rec_types = recursive_types(prog);
        let rec_specs =
            prog.fns.iter().filter(|f| f.kind == FnKind::Spec && groups.contains_key(&f.name)).map(|f| f.name.clone()).collect();
        let mut steps = HashMap::new();
        for a in &prog.actors {
            let Some(pr) = prog.protocol_of(a) else { continue };
            for h in &a.actions {
                if let Some(pa) = pr.actions.iter().find(|x| x.label == h.label) {
                    if let Some(&action) = fns.get(pa.func.as_str()) {
                        steps.insert(
                            h.func.as_str(),
                            Step { action, view: a.view.as_str(), label: h.label.as_str(), protocol: pr.name.as_str() },
                        );
                    }
                }
            }
        }
        let mut used_smt: HashSet<String> = ["int", "bool", "str", "f64", "unit", "Str"].iter().map(|s| s.to_string()).collect();
        for s in &prog.structs {
            if !s.name.contains('/') && !s.name.contains('.') && !s.name.contains('<') {
                used_smt.insert(s.name.clone());
            }
        }
        for e in &prog.enums {
            if !e.name.contains('/') && !e.name.contains('.') && !e.name.contains('<') {
                used_smt.insert(e.name.clone());
            }
        }
        let mut smt_names: HashMap<&'a str, String> = HashMap::new();
        let mut rev_smt_names: HashMap<String, &'a str> = HashMap::new();
        let mut next_tid = 0usize;
        for name in prog.structs.iter().map(|s| s.name.as_str()).chain(prog.enums.iter().map(|e| e.name.as_str())) {
            if name.contains('/') || name.contains('.') || name.contains('<') {
                let short = loop {
                    let cand = format!("t{next_tid}");
                    next_tid += 1;
                    if used_smt.insert(cand.clone()) {
                        break cand;
                    }
                };
                rev_smt_names.insert(short.clone(), name);
                smt_names.insert(name, short);
            }
        }
        let mut ctx = ProgCtx {
            steps,
            prog,
            fns,
            types,
            structs,
            enums,
            variants,
            groups,
            refines_cache: HashMap::new(),
            datatypes_full: std::sync::OnceLock::new(),
            rec_types,
            rec_specs,
            smt_names,
            rev_smt_names,
        };
        let mut rc = HashMap::new();
        for t in &prog.types {
            rc.insert(t.name.as_str(), true);
        }
        for s in &prog.structs {
            rc.insert(s.name.as_str(), ctx.compute_refines(&TypeRef::Named(s.name.clone())));
        }
        for e in &prog.enums {
            rc.insert(e.name.as_str(), ctx.compute_refines(&TypeRef::Named(e.name.clone())));
        }
        ctx.refines_cache = rc;
        ctx
    }

    fn smt_type<'b>(&'b self, n: &'b str) -> &'b str {
        self.smt_names.get(n).map(String::as_str).unwrap_or(n)
    }

    fn kei_type<'b>(&'b self, smt: &'b str) -> &'b str {
        self.rev_smt_names.get(smt).copied().unwrap_or(smt)
    }

    fn datatypes_full(&self) -> &str {
        self.datatypes_full.get_or_init(|| self.datatypes_all())
    }

    fn datatypes_all(&self) -> String {
        let mut names = Vec::new();
        let mut bodies = Vec::new();
        for s in &self.prog.structs {
            let sn = self.smt_type(&s.name);
            names.push(format!("(T_{sn} 0)"));
            let fs: Vec<String> = s.fields.iter().map(|(f, t)| format!("({sn}__{f} {})", self.sort(t))).collect();
            bodies.push(format!("((mk_{sn} {}))", fs.join(" ")));
        }
        for e in &self.prog.enums {
            let en = self.smt_type(&e.name);
            names.push(format!("(T_{en} 0)"));
            let vs: Vec<String> = e
                .variants
                .iter()
                .map(|v| {
                    if v.fields.is_empty() {
                        format!("(V_{})", v.name)
                    } else {
                        let fs: Vec<String> =
                            v.fields.iter().enumerate().map(|(i, t)| format!("(V_{}__{} {})", v.name, i, self.sort(t))).collect();
                        format!("(V_{} {})", v.name, fs.join(" "))
                    }
                })
                .collect();
            bodies.push(format!("({})", vs.join(" ")));
        }
        // Str: a byte string, modelled like an array of bytes
        names.push("(Str 0)".into());
        bodies.push("((mk_Str (dat_Str (Array Int Int)) (ln_Str Int)))".into());
        let mut elems: Vec<TypeRef> = vec![TypeRef::Int, TypeRef::Bool, TypeRef::Str, TypeRef::F64];
        elems.extend(self.prog.structs.iter().map(|s| TypeRef::Named(s.name.clone())));
        elems.extend(self.prog.enums.iter().map(|e| TypeRef::Named(e.name.clone())));
        for et in elems {
            let a = format!("Arr_{}", self.tid(&et));
            names.push(format!("({a} 0)"));
            bodies.push(format!("((mk_{a} (dat_{a} (Array Int {})) (ln_{a} Int)))", self.sort(&et)));
        }
        format!("(declare-datatypes ({}) ({}))\n", names.join(" "), bodies.join(" "))
    }

    fn base(&self, t: &TypeRef) -> TypeRef {
        match t {
            TypeRef::Named(n) => match self.types.get(n.as_str()) {
                Some(a) => self.base(&a.base),
                None => t.clone(),
            },
            TypeRef::Array(e) => TypeRef::Array(Box::new(self.base(e))),
            other => other.clone(),
        }
    }

    /// The array type that t is or refines, element type unchanged.
    fn top_array(&self, t: &TypeRef) -> TypeRef {
        match t {
            TypeRef::Named(n) => match self.types.get(n.as_str()) {
                Some(a) => self.top_array(&a.base),
                None => t.clone(),
            },
            other => other.clone(),
        }
    }

    fn tid(&self, t: &TypeRef) -> String {
        match self.base(t) {
            TypeRef::Int => "int".into(),
            TypeRef::F64 => "f64".into(),
            TypeRef::Bool => "bool".into(),
            TypeRef::Str => "str".into(),
            TypeRef::Named(n) => self.smt_type(&n).to_string(),
            TypeRef::Array(e) => format!("arr_{}", self.tid(&e)),
            _ => "unit".into(),
        }
    }

    fn sort(&self, t: &TypeRef) -> String {
        match self.base(t) {
            TypeRef::Int => "Int".into(),
            TypeRef::F64 => "Float64".into(),
            TypeRef::Bool => "Bool".into(),
            TypeRef::Str => "Str".into(),
            TypeRef::Named(n) => format!("T_{}", self.smt_type(&n)),
            TypeRef::Array(e) => format!("Arr_{}", self.tid(&e)),
            _ => "Int".into(),
        }
    }

    fn is_rec(&self, n: &str) -> bool {
        self.rec_types.iter().any(|r| r == n)
    }

    fn compute_refines(&self, t: &TypeRef) -> bool {
        match t {
            TypeRef::Named(n) => {
                if self.types.contains_key(n.as_str()) || self.is_rec(n) {
                    true
                } else if let Some(s) = self.structs.get(n.as_str()) {
                    s.fields.iter().any(|(_, ft)| self.compute_refines(ft))
                } else if let Some(e) = self.enums.get(n.as_str()) {
                    e.variants.iter().any(|v| v.fields.iter().any(|ft| self.compute_refines(ft)))
                } else {
                    false
                }
            }
            TypeRef::Array(e) => self.compute_refines(e),
            _ => false,
        }
    }

    fn refines(&self, t: &TypeRef) -> bool {
        match t {
            TypeRef::Named(n) => self.refines_cache.get(n.as_str()).copied().unwrap_or(false),
            TypeRef::Array(e) => self.refines(e),
            _ => false,
        }
    }

    /// Emit `(declare-datatypes ...)` containing only the types needed for the
    /// given set of sorts and referenced SMT tokens.
    fn datatypes_subset(&self, used_types: &HashSet<TypeRef>, texts: &[&str], need_str_prelude: bool) -> String {
        let mut need_str = need_str_prelude;
        let mut need_structs: HashSet<&'a str> = HashSet::new();
        let mut need_enums: HashSet<&'a str> = HashSet::new();
        let mut need_arrs: HashSet<TypeRef> = HashSet::new();

        fn mark_type<'a>(
            ctx: &ProgCtx<'a>,
            t: &TypeRef,
            need_str: &mut bool,
            need_structs: &mut HashSet<&'a str>,
            need_enums: &mut HashSet<&'a str>,
            need_arrs: &mut HashSet<TypeRef>,
        ) {
            match ctx.base(t) {
                TypeRef::Str => *need_str = true,
                TypeRef::Named(n) => {
                    if let Some(&s) = ctx.structs.get(n.as_str()) {
                        if need_structs.insert(s.name.as_str()) {
                            for (_, ft) in &s.fields {
                                mark_type(ctx, ft, need_str, need_structs, need_enums, need_arrs);
                            }
                        }
                    } else if let Some(&e) = ctx.enums.get(n.as_str()) {
                        if need_enums.insert(e.name.as_str()) {
                            for v in &e.variants {
                                for ft in &v.fields {
                                    mark_type(ctx, ft, need_str, need_structs, need_enums, need_arrs);
                                }
                            }
                        }
                    }
                }
                TypeRef::Array(e) => {
                    let eb = ctx.base(&e);
                    if need_arrs.insert(eb.clone()) {
                        mark_type(ctx, &eb, need_str, need_structs, need_enums, need_arrs);
                    }
                }
                _ => {}
            }
        }

        for t in used_types {
            mark_type(self, t, &mut need_str, &mut need_structs, &mut need_enums, &mut need_arrs);
        }

        // Also scan SMT text tokens for any constructor/selector/sort mentioned
        // without a corresponding declared constant (e.g., enum literals, string literals).
        for text in texts {
            for tok in smt_tokens(text) {
                if tok == "Str" || tok == "mk_Str" || tok == "dat_Str" || tok == "ln_Str" {
                    need_str = true;
                } else if let Some(rest) = tok
                    .strip_prefix("Arr_")
                    .or_else(|| tok.strip_prefix("mk_Arr_"))
                    .or_else(|| tok.strip_prefix("dat_Arr_"))
                    .or_else(|| tok.strip_prefix("ln_Arr_"))
                {
                    let et = match rest {
                        "int" => Some(TypeRef::Int),
                        "bool" => Some(TypeRef::Bool),
                        "str" => Some(TypeRef::Str),
                        "f64" => Some(TypeRef::F64),
                        other => {
                            let orig = self.kei_type(other);
                            if self.structs.contains_key(orig) || self.enums.contains_key(orig) {
                                Some(TypeRef::Named(orig.to_string()))
                            } else {
                                None
                            }
                        }
                    };
                    if let Some(et) = et {
                        mark_type(self, &TypeRef::Array(Box::new(et)), &mut need_str, &mut need_structs, &mut need_enums, &mut need_arrs);
                    }
                } else if let Some(rest) = tok.strip_prefix("V_") {
                    let vname = rest.split("__").next().unwrap_or(rest);
                    if let Some(&(e, _)) = self.variants.get(vname) {
                        mark_type(self, &TypeRef::Named(e.name.clone()), &mut need_str, &mut need_structs, &mut need_enums, &mut need_arrs);
                    }
                } else if let Some(rest) = tok.strip_prefix("mk_").or_else(|| tok.strip_prefix("T_")) {
                    let orig = self.kei_type(rest);
                    if self.structs.contains_key(orig) || self.enums.contains_key(orig) {
                        mark_type(
                            self,
                            &TypeRef::Named(orig.to_string()),
                            &mut need_str,
                            &mut need_structs,
                            &mut need_enums,
                            &mut need_arrs,
                        );
                    }
                } else if let Some((sname, _)) = tok.split_once("__") {
                    let orig = self.kei_type(sname);
                    if self.structs.contains_key(orig) {
                        mark_type(
                            self,
                            &TypeRef::Named(orig.to_string()),
                            &mut need_str,
                            &mut need_structs,
                            &mut need_enums,
                            &mut need_arrs,
                        );
                    }
                }
            }
        }

        if !need_str && need_structs.is_empty() && need_enums.is_empty() && need_arrs.is_empty() {
            return String::new();
        }

        let mut names = Vec::new();
        let mut bodies = Vec::new();
        for s in &self.prog.structs {
            if !need_structs.contains(s.name.as_str()) {
                continue;
            }
            let sn = self.smt_type(&s.name);
            names.push(format!("(T_{sn} 0)"));
            let fs: Vec<String> = s.fields.iter().map(|(f, t)| format!("({sn}__{f} {})", self.sort(t))).collect();
            bodies.push(format!("((mk_{sn} {}))", fs.join(" ")));
        }
        for e in &self.prog.enums {
            if !need_enums.contains(e.name.as_str()) {
                continue;
            }
            let en = self.smt_type(&e.name);
            names.push(format!("(T_{en} 0)"));
            let vs: Vec<String> = e
                .variants
                .iter()
                .map(|v| {
                    if v.fields.is_empty() {
                        format!("(V_{})", v.name)
                    } else {
                        let fs: Vec<String> =
                            v.fields.iter().enumerate().map(|(i, t)| format!("(V_{}__{} {})", v.name, i, self.sort(t))).collect();
                        format!("(V_{} {})", v.name, fs.join(" "))
                    }
                })
                .collect();
            bodies.push(format!("({})", vs.join(" ")));
        }
        if need_str {
            names.push("(Str 0)".into());
            bodies.push("((mk_Str (dat_Str (Array Int Int)) (ln_Str Int)))".into());
        }
        let mut elems: Vec<TypeRef> = vec![TypeRef::Int, TypeRef::Bool, TypeRef::Str, TypeRef::F64];
        elems.extend(self.prog.structs.iter().map(|s| TypeRef::Named(s.name.clone())));
        elems.extend(self.prog.enums.iter().map(|e| TypeRef::Named(e.name.clone())));
        for et in elems {
            if !need_arrs.contains(&et) {
                continue;
            }
            let a = format!("Arr_{}", self.tid(&et));
            names.push(format!("({a} 0)"));
            bodies.push(format!("((mk_{a} (dat_{a} (Array Int {})) (ln_{a} Int)))", self.sort(&et)));
        }
        format!("(declare-datatypes ({}) ({}))\n", names.join(" "), bodies.join(" "))
    }
}

/// The struct and enum names that contain themselves through fields,
/// payloads, aliases or arrays (roadmap L3).
fn recursive_types(prog: &Program) -> Vec<String> {
    fn names(t: &TypeRef, out: &mut Vec<String>) {
        match t {
            TypeRef::Named(n) => out.push(n.clone()),
            TypeRef::Array(e) => names(e, out),
            _ => {}
        }
    }
    let mut edges: HashMap<String, Vec<String>> = HashMap::new();
    for s in &prog.structs {
        let mut v = vec![];
        for (_, t) in &s.fields {
            names(t, &mut v);
        }
        edges.insert(s.name.clone(), v);
    }
    for e in &prog.enums {
        let mut v = vec![];
        for var in &e.variants {
            for t in &var.fields {
                names(t, &mut v);
            }
        }
        edges.insert(e.name.clone(), v);
    }
    for a in &prog.types {
        let mut v = vec![];
        names(&a.base, &mut v);
        edges.insert(a.name.clone(), v);
    }
    let mut out = vec![];
    for n in prog.structs.iter().map(|s| &s.name).chain(prog.enums.iter().map(|e| &e.name)) {
        let mut seen: HashSet<&str> = HashSet::new();
        let mut stack: Vec<&str> = edges.get(n).map(|v| v.iter().map(|x| x.as_str()).collect()).unwrap_or_default();
        let mut found = false;
        while let Some(x) = stack.pop() {
            if x == n {
                found = true;
                break;
            }
            if seen.insert(x) {
                if let Some(v) = edges.get(x) {
                    stack.extend(v.iter().map(|y| y.as_str()));
                }
            }
        }
        if found {
            out.push(n.clone());
        }
    }
    out
}

/// `declare-datatypes` for every struct, enum, and array-of-T used by the program.
/// Iterate whitespace/paren-delimited SMT-LIB2 tokens (fast zero-alloc iterator).
fn smt_tokens(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| c.is_ascii_whitespace() || c == '(' || c == ')').filter(|t| !t.is_empty())
}

/// Split a top-level SMT conjunction `(and A B ...)` into its atomic conjuncts.
fn split_top_and<'a>(s: &'a str, out: &mut Vec<&'a str>) {
    let s = s.trim();
    if let Some(rest) = s.strip_prefix("(and ").and_then(|r| r.strip_suffix(')')) {
        let b = rest.as_bytes();
        let n = b.len();
        let mut i = 0usize;
        let mut parts = Vec::new();
        while i < n {
            while i < n && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= n {
                break;
            }
            let start = i;
            if b[i] == b'(' {
                let mut d = 0usize;
                while i < n {
                    if b[i] == b'(' {
                        d += 1;
                    } else if b[i] == b')' {
                        d -= 1;
                        if d == 0 {
                            i += 1;
                            break;
                        }
                    }
                    i += 1;
                }
                if d != 0 {
                    out.push(s);
                    return;
                }
            } else {
                while i < n && !b[i].is_ascii_whitespace() && b[i] != b'(' && b[i] != b')' {
                    i += 1;
                }
            }
            parts.push(&rest[start..i]);
        }
        if !parts.is_empty() {
            for p in parts {
                split_top_and(p, out);
            }
            return;
        }
    }
    out.push(s);
}

/// If `s` is a top-level implication `(=> A B)`, return the byte spans of `A` and `B`.
fn parse_top_implies(s: &str) -> Option<(u32, u32, u32, u32)> {
    let b = s.as_bytes();
    if !s.starts_with("(=> ") || b.last() != Some(&b')') {
        return None;
    }
    let end = b.len() - 1;
    let scan = |mut i: usize| -> Option<(usize, usize)> {
        while i < end && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= end {
            return None;
        }
        let start = i;
        if b[i] == b'(' {
            let mut d = 0usize;
            while i < end {
                if b[i] == b'(' {
                    d += 1;
                } else if b[i] == b')' {
                    d -= 1;
                    if d == 0 {
                        i += 1;
                        return Some((start, i));
                    }
                }
                i += 1;
            }
            None
        } else {
            while i < end && !b[i].is_ascii_whitespace() && b[i] != b'(' && b[i] != b')' {
                i += 1;
            }
            Some((start, i))
        }
    };
    let (a_s, a_e) = scan(4)?;
    let (b_s, b_e) = scan(a_e)?;
    let mut rest = b_e;
    while rest < end && b[rest].is_ascii_whitespace() {
        rest += 1;
    }
    if rest != end {
        return None;
    }
    Some((a_s as u32, a_e as u32, b_s as u32, b_e as u32))
}

/// Extract free declared constant IDs (`name@ID`), selector tokens, and constant
/// IDs appearing inside `(dat_* ...)` / `(str_* ...)` subexpressions.
fn extract_syms_and_sels(text: &str, is_const: &[bool], collect_sels: bool) -> (Vec<u32>, Vec<String>, Vec<u32>) {
    let mut syms = Vec::new();
    let mut sels = Vec::new();
    let mut dat_syms = Vec::new();
    let b = text.as_bytes();
    let n = b.len();
    let mut i = 0usize;
    let mut depth = 0usize;
    let mut dat_depth: Option<usize> = None;
    let mut after_lparen = false;
    while i < n {
        let c = b[i];
        if c == b'(' {
            depth += 1;
            after_lparen = true;
            i += 1;
            continue;
        }
        if c == b')' {
            if let Some(dd) = dat_depth {
                if depth == dd {
                    dat_depth = None;
                }
            }
            depth = depth.saturating_sub(1);
            after_lparen = false;
            i += 1;
            continue;
        }
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let start = i;
        while i < n && !b[i].is_ascii_whitespace() && b[i] != b'(' && b[i] != b')' {
            i += 1;
        }
        let tok = &text[start..i];
        let is_head = after_lparen;
        after_lparen = false;
        if let Some(pos) = tok.rfind('@') {
            if let Ok(id) = tok[pos + 1..].parse::<u32>() {
                if is_const.get(id as usize).copied().unwrap_or(false) {
                    syms.push(id);
                    if collect_sels && dat_depth.is_some() {
                        dat_syms.push(id);
                    }
                }
            }
        }
        if collect_sels {
            if tok.starts_with("dat_") {
                sels.push(tok.to_string());
                if is_head && dat_depth.is_none() {
                    dat_depth = Some(depth);
                }
            } else if tok.starts_with("ln_") || tok.contains("__") {
                sels.push(tok.to_string());
            } else if matches!(tok, "str_eq" | "str_cat" | "str_sub" | "str_of_int" | "str_canon") {
                sels.push("dat_Str".to_string());
                sels.push("ln_Str".to_string());
                if is_head && dat_depth.is_none() {
                    dat_depth = Some(depth);
                }
            }
        }
    }
    syms.sort_unstable();
    syms.dedup();
    if collect_sels {
        sels.sort_unstable();
        sels.dedup();
        dat_syms.sort_unstable();
        dat_syms.dedup();
    }
    (syms, sels, dat_syms)
}

struct Gen<'a> {
    ctx: &'a ProgCtx<'a>,
    fresh: u32,
    /// Current quantifier nesting depth for canonical bound variable names (`q$0`, `k$0`, ...).
    qdepth: u32,
    /// `(const_id, name, sort, base_type)`
    decls: Vec<(u32, String, String, TypeRef)>,
    /// Parallel to `decls`: whether the declared pre-`base()` type contains any
    /// refinement alias or recursive type.
    decl_refines: Vec<bool>,
    /// `is_const[id] == true` iff `id` is a declared constant (not a bound quantifier var).
    is_const: Vec<bool>,
    /// Interned facts referenced by `FactId`.
    facts: Vec<Fact>,
    /// Deduplication table for plain (non-def, non-forall) interned facts:
    /// `(text, is_type_fact, is_builtin_range)`.
    fact_cache: HashMap<(String, bool, bool), FactId>,
    /// Deduplication table for quantified type-invariant facts (`push_forall_fact`):
    /// `(text, is_builtin_range)`.
    forall_cache: HashMap<(String, bool), FactId>,
    /// Long string literals hoisted to constants: `text -> (const_name, const_id)`.
    str_lits: HashMap<String, (String, u32)>,
    /// Global facts for hoisted string literals: `(const_id, len_fact_id, full_def_fact_id)`.
    str_lit_facts: Vec<(u32, FactId, FactId)>,
    vcs: Vec<Vc>,
    cur_vars: VarSnapshot,
    /// evaluating an `assert`: calls to functions are modular, not inlined
    in_assert: bool,
    /// group and termination measure of the function being verified
    cur_measure: Option<(usize, String)>,
    /// new values of `&x` arguments, applied once the statement is evaluated
    pending: Vec<(String, String)>,
    /// unfold one level of a recursive type's facts (building `wf_T`)
    unfold: bool,
    /// building a `wf_T` body: no quantifier over elements of recursive
    /// type (Z3's recursive functions do not mix with quantifiers); array
    /// reads state those facts instead
    wf_body: bool,
    /// `define-funs-rec` for recursive types and specs (empty if none)
    rec_defs: String,
    /// `rec_defs` for the proof-only first pass (see `prepare_rec`)
    rec_defs_proof: String,
    /// pure functions applied as SMT functions (`|fa_NAME|`): name -> declaration
    fapps: std::collections::BTreeMap<String, String>,
    /// what is known about a task's result once it is awaited (its
    /// postcondition): facts of the last `spawn`, then of each task by name
    spawn_facts: Vec<FactId>,
    task_facts: HashMap<String, Vec<FactId>>,
    /// opaque spec fns revealed so far (roadmap V5), by declaration name
    revealed: std::collections::HashSet<String>,
    /// applications of opaque spec fns not revealed yet: (declaration,
    /// application term, instance name, argument environment)
    opaque_apps: Vec<(String, String, String, Env)>,
    /// the definitions of revealed applications, given to every later
    /// obligation (each is a true equation, so this is always sound)
    reveal_facts: Vec<FactId>,
}

/// The kind a report names: a lemma's callers assume its `ensures`, so it
/// must be proved like a function (`property` alone may stay unproved).
fn report_kind(k: FnKind) -> &'static str {
    match k {
        FnKind::Property => "property",
        FnKind::Lemma => "lemma",
        FnKind::Example => "example",
        _ => "function",
    }
}

/// The declaration a generic instance (`ok<Int>`) belongs to.
fn decl_name(n: &str) -> &str {
    &n[..n.find('<').unwrap_or(n.len())]
}

impl<'a> Gen<'a> {
    fn new(ctx: &'a ProgCtx<'a>) -> Self {
        Gen {
            ctx,
            fresh: 0,
            qdepth: 0,
            decls: Vec::new(),
            decl_refines: Vec::new(),
            is_const: vec![false],
            facts: Vec::new(),
            fact_cache: HashMap::new(),
            forall_cache: HashMap::new(),
            str_lits: HashMap::new(),
            str_lit_facts: Vec::new(),
            vcs: Vec::new(),
            cur_vars: Rc::new(Vec::new()),
            in_assert: false,
            cur_measure: None,
            pending: Vec::new(),
            unfold: false,
            wf_body: false,
            rec_defs: String::new(),
            rec_defs_proof: String::new(),
            fapps: std::collections::BTreeMap::new(),
            spawn_facts: Vec::new(),
            task_facts: HashMap::new(),
            revealed: std::collections::HashSet::new(),
            opaque_apps: Vec::new(),
            reveal_facts: Vec::new(),
        }
    }

    /// What a specification needs to mean what it says: every index it
    /// reads is within its array or string. Past the length an
    /// element is whatever the array was built with, which the program never
    /// sees: `ensures result[1] == 3` on `[3]` would otherwise be proved.
    /// `substr` takes bounds within its string as in code, a function
    /// needs its preconditions, and a `spec fn` that does not recurse is
    /// checked here with its arguments (a recursive one, where it is
    /// defined). `&&`, `==>`,
    /// `||`, `if` and `match` guard what they guard, and a quantifier's
    /// range bounds its variable.
    fn spec_wf(&mut self, e: &Expr, env: &Env, assume: &mut Vec<FactId>) -> String {
        let mut guards = Vec::new();
        self.spec_wf_in(e, env, assume, &mut guards)
    }

    fn spec_wf_in(&mut self, e: &Expr, env: &Env, assume: &mut Vec<FactId>, guards: &mut Vec<String>) -> String {
        let mut parts: Vec<String> = Vec::new();
        match &e.kind {
            ExprKind::Index(arr, idx) => {
                parts.push(self.spec_wf_in(arr, env, assume, guards));
                parts.push(self.spec_wf_in(idx, env, assume, guards));
                let (ta, ty) = self.eval(arr, env, assume, true);
                let (ti, _) = self.eval(idx, env, assume, true);
                let ln = if self.ctx.base(&ty) == TypeRef::Str {
                    format!("(ln_Str {ta})")
                } else {
                    let elem = match self.ctx.top_array(&ty) {
                        TypeRef::Array(e) => *e,
                        _ => TypeRef::Int,
                    };
                    format!("(ln_{} {ta})", self.arr_name(&elem))
                };
                let check = format!("(and (<= 0 {ti}) (< {ti} {ln}))");
                if !guards.iter().any(|g| g == &check) {
                    parts.push(check);
                }
            }
            ExprKind::Binary(op, a, b) => {
                parts.push(self.spec_wf_in(a, env, assume, guards));
                let wb = self.spec_wf_in(b, env, assume, guards);
                if wb != "true" {
                    match op {
                        BinOp::And | BinOp::Implies => {
                            let ta = self.eval(a, env, assume, true).0;
                            parts.push(format!("(=> {ta} {wb})"));
                        }
                        BinOp::Or => {
                            let ta = self.eval(a, env, assume, true).0;
                            parts.push(format!("(or {ta} {wb})"));
                        }
                        _ => parts.push(wb),
                    }
                }
            }
            ExprKind::Unary(_, x) | ExprKind::Field(x, _) | ExprKind::Is(x, _) => parts.push(self.spec_wf_in(x, env, assume, guards)),
            ExprKind::Call(name, args) => {
                for a in args {
                    parts.push(self.spec_wf_in(a, env, assume, guards));
                }
                if name == "substr" && args.len() == 3 {
                    let t: Vec<String> = args.iter().map(|a| self.eval(a, env, assume, true).0).collect();
                    parts.push(format!("(and (<= 0 {}) (<= {} {}) (<= {} (ln_Str {})))", t[1], t[1], t[2], t[2], t[0]));
                } else if let Some(&f) = self.ctx.fns.get(name.as_str()) {
                    let targs: Vec<(String, TypeRef)> = args.iter().map(|a| self.eval(a, env, assume, true)).collect();
                    let mut cenv = Env::new();
                    for (p, (t, _)) in f.params.iter().zip(&targs) {
                        if !p.ty.is_cap() {
                            cenv.insert(p.name.clone(), (t.clone(), p.ty.clone()));
                        }
                    }
                    if f.kind == FnKind::Spec {
                        // A recursive spec is checked where it is defined, for
                        // all its arguments; any other is checked where it is
                        // applied, as its definition unfolds there.
                        if !self.ctx.groups.contains_key(name.as_str()) {
                            if let Some(body) = f.expr_body() {
                                parts.push(self.spec_wf_in(body, &cenv, assume, guards));
                            }
                        }
                    } else {
                        // a function's definition (or contract) means
                        // something only where its preconditions hold
                        for (p, (t, _)) in f.params.iter().zip(&targs) {
                            if !p.ty.is_cap() && self.ctx.refines(&p.ty) {
                                parts.extend(self.type_facts_strings(&p.ty, t));
                            }
                        }
                        for r in &f.requires {
                            parts.push(self.eval(r, &cenv, assume, true).0);
                        }
                    }
                }
            }
            ExprKind::ArrayLit(args) => {
                for a in args {
                    parts.push(self.spec_wf_in(a, env, assume, guards));
                }
            }
            ExprKind::StructLit(_, fields) => {
                for (_, a) in fields {
                    parts.push(self.spec_wf_in(a, env, assume, guards));
                }
            }
            ExprKind::Quant(_, v, lo, hi, body) => {
                parts.push(self.spec_wf_in(lo, env, assume, guards));
                parts.push(self.spec_wf_in(hi, env, assume, guards));
                let tlo = self.eval(lo, env, assume, true).0;
                let thi = self.eval(hi, env, assume, true).0;
                let qv = format!("q${}", self.qdepth);
                self.qdepth += 1;
                let mut env2 = env.clone();
                env2.insert(v.clone(), (qv.clone(), TypeRef::Int));
                let mut scratch = Vec::new();
                let range_guard = format!("(and (<= {tlo} {qv}) (< {qv} {thi}))");
                guards.push(range_guard.clone());
                let wb = self.spec_wf_in(body, &env2, &mut scratch, guards);
                guards.pop();
                self.qdepth -= 1;
                if wb != "true" {
                    let inner: Vec<&str> = scratch.iter().map(|&id| self.facts[id as usize].text.as_str()).collect();
                    let wb = if inner.is_empty() { wb } else { format!("(=> (and {}) {wb})", inner.join(" ")) };
                    parts.push(format!("(forall (({qv} Int)) (=> {range_guard} {wb}))"));
                }
            }
            ExprKind::Match(scrut, arms) => {
                parts.push(self.spec_wf_in(scrut, env, assume, guards));
                let (ts, ty) = self.eval(scrut, env, assume, true);
                let en = match self.ctx.base(&ty) {
                    TypeRef::Named(n) => self.ctx.enums.get(n.as_str()).copied(),
                    _ => None,
                };
                let mut prior: Vec<String> = Vec::new();
                for (pat, body) in arms {
                    let (cond, env2) = self.bind_pattern(en, pat, &ts, env, &prior);
                    let wb = self.guarded(&cond, assume, |me, inner| me.spec_wf_in(body, &env2, inner, guards));
                    if wb != "true" {
                        parts.push(format!("(=> {cond} {wb})"));
                    }
                    prior.push(cond);
                }
            }
            _ => {}
        }
        parts.retain(|p| p != "true");
        match parts.len() {
            0 => "true".into(),
            1 => parts.pop().unwrap_or_default(),
            _ => format!("(and {})", parts.join(" ")),
        }
    }

    /// The obligation that the specification `e` reads within bounds.
    fn spec_wf_vc(&mut self, e: &Expr, env: &Env, assume: &[FactId]) {
        let mut a = assume.to_vec();
        let w = self.spec_wf(e, env, &mut a);
        if w != "true" {
            self.vc("specification reads within bounds", e.span, &a, w);
        }
    }

    /// Declare the pure functions applied so far, ahead of the recursive
    /// definitions that may use them.
    fn declare_fapps(&mut self) {
        if self.fapps.is_empty() {
            return;
        }
        let decls: String = self.fapps.values().cloned().collect();
        self.rec_defs = format!("{decls}{}", self.rec_defs);
        self.rec_defs_proof = format!("{decls}{}", self.rec_defs_proof);
    }

    /// Definitions for recursive types and `spec fn`s (roadmap L3): `wf_T`
    /// (the type facts of a recursive type T, unfolded one level at a time),
    /// `ks_T` (the size of a T value, the measure of `decreases` on a T) and
    /// each recursive spec as an SMT function.
    fn prepare_rec(&mut self) {
        if self.ctx.rec_types.is_empty() && self.ctx.rec_specs.is_empty() {
            return;
        }
        let mut decls = vec![];
        let mut bodies = vec![];
        let mut axioms = String::new();
        let rec_types = self.ctx.rec_types.clone();
        for n in &rec_types {
            let ty = TypeRef::Named(n.clone());
            let so = self.ctx.sort(&ty);
            self.unfold = true;
            self.wf_body = true;
            let facts = self.type_facts_strings(&ty, "x$");
            self.unfold = false;
            self.wf_body = false;
            decls.push(format!("({} ((x$ {so})) Bool)", wf_name(n)));
            bodies.push(if facts.is_empty() { "true".to_string() } else { format!("(and true {})", facts.join(" ")) });
            decls.push(format!("({} ((x$ {so})) Int)", ks_name(n)));
            bodies.push(self.size_body(n, "x$"));
            let ks = ks_name(n);
            let _ = writeln!(axioms, "(assert (forall ((x$ {so})) (! (<= 0 ({ks} x$)) :pattern (({ks} x$)))))");
        }
        // For the proof-only pass, a recursive spec with a Bool parameter is a
        // function with its defining equation as an axiom, instantiated per
        // application: as a recursive definition, Z3 fails to settle even
        // facts that follow by congruence (a count over a [Bool] that two
        // quantified facts give, std/arrays.occurrences_swap_all<Bool>). The
        // equation is the definition, whose termination is proved, so both
        // passes describe the same function; the pass that must produce a
        // model keeps the recursive definition.
        let mut eq_decls = String::new();
        let mut eq_axioms = String::new();
        let mut proof_decls = vec![];
        let mut proof_bodies = vec![];
        let mut specs: Vec<&String> = self.ctx.rec_specs.iter().collect();
        specs.sort();
        for name in specs {
            let f = self.ctx.fns[name.as_str()];
            let mut env = Env::new();
            let mut ps = vec![];
            for (i, p) in f.params.iter().enumerate() {
                let v = format!("a${i}");
                ps.push(format!("({v} {})", self.ctx.sort(&p.ty)));
                env.insert(p.name.clone(), (v, p.ty.clone()));
            }
            let body = match f.expr_body() {
                Some(b) => {
                    let mut scratch = Vec::new();
                    self.eval(b, &env, &mut scratch, true).0
                }
                None => continue,
            };
            let sf = sf_name(name);
            // A generated structural equality is reflexive; Z3 cannot see
            // that through a recursive definition without induction.
            if ps.len() == 2 && (name.starts_with("__eq<") || name.starts_with("__ne<")) {
                let so = self.ctx.sort(&f.params[0].ty);
                let fact = if name.starts_with("__eq<") { format!("({sf} x$ x$)") } else { format!("(not ({sf} x$ x$))") };
                let _ = writeln!(axioms, "(assert (forall ((x$ {so})) (! {fact} :pattern (({sf} x$ x$)))))");
            }
            let decl = format!("({} ({}) {})", sf, ps.join(" "), self.ctx.sort(&f.ret));
            if f.params.iter().any(|p| self.ctx.base(&p.ty) == TypeRef::Bool) {
                let sorts: Vec<String> = f.params.iter().map(|p| self.ctx.sort(&p.ty)).collect();
                let vars: Vec<String> = (0..f.params.len()).map(|i| format!("a${i}")).collect();
                let app = format!("({sf} {})", vars.join(" "));
                let _ = writeln!(eq_decls, "(declare-fun {sf} ({}) {})", sorts.join(" "), self.ctx.sort(&f.ret));
                let _ = writeln!(eq_axioms, "(assert (forall ({}) (! (= {app} {body}) :pattern ({app}))))", ps.join(" "));
            } else {
                proof_decls.push(decl.clone());
                proof_bodies.push(body.clone());
            }
            decls.push(decl);
            bodies.push(body);
        }
        self.rec_defs = format!("(define-funs-rec ({}) ({}))\n{axioms}", decls.join(" "), bodies.join(" "));
        // the definitions of the recursive types come first in both lists
        let n_types = 2 * rec_types.len();
        let mut pd: Vec<String> = decls[..n_types].to_vec();
        let mut pb: Vec<String> = bodies[..n_types].to_vec();
        pd.extend(proof_decls);
        pb.extend(proof_bodies);
        let rec = if pd.is_empty() { String::new() } else { format!("(define-funs-rec ({}) ({}))\n", pd.join(" "), pb.join(" ")) };
        self.rec_defs_proof = format!("{eq_decls}{rec}{eq_axioms}{axioms}");
    }

    /// The size of a value of recursive type n: 1 per enum value, plus the
    /// sizes of the recursive values it holds directly or in a box.
    fn size_body(&self, n: &str, x: &str) -> String {
        let child = |ft: &TypeRef, sel: String| -> Option<String> {
            match ft {
                TypeRef::Named(m) if self.ctx.is_rec(m) => Some(format!("({} {sel})", ks_name(m))),
                TypeRef::Named(a) if a.contains("__box<") => match self.ctx.types.get(a.as_str()).map(|t| &t.base) {
                    Some(TypeRef::Array(e)) => match e.as_ref() {
                        TypeRef::Named(m) if self.ctx.is_rec(m) => {
                            Some(format!("({} (select (dat_{} {sel}) 0))", ks_name(m), self.arr_name(e)))
                        }
                        _ => None,
                    },
                    _ => None,
                },
                _ => None,
            }
        };
        if let Some(st) = self.ctx.structs.get(n) {
            let sn = self.ctx.smt_type(&st.name);
            let parts: Vec<String> = st.fields.iter().filter_map(|(f, ft)| child(ft, format!("({sn}__{} {x})", f))).collect();
            return sum(0, parts);
        }
        if let Some(en) = self.ctx.enums.get(n) {
            let mut out = "1".to_string();
            for v in en.variants.iter().rev() {
                let parts: Vec<String> =
                    v.fields.iter().enumerate().filter_map(|(i, ft)| child(ft, format!("(V_{}__{} {x})", v.name, i))).collect();
                out = format!("(ite ((_ is V_{}) {x}) {} {out})", v.name, sum(1, parts));
            }
            return out;
        }
        "0".into()
    }

    /// A `decreases` value as an Int: values of a recursive type by their size.
    fn measure(&self, t: String, ty: &TypeRef) -> String {
        match self.ctx.base(ty) {
            TypeRef::Named(n) if self.ctx.is_rec(&n) => format!("({} {t})", ks_name(&n)),
            TypeRef::Named(_) => "0".into(),
            _ => t,
        }
    }

    fn next_id(&mut self, declared: bool) -> u32 {
        self.fresh += 1;
        let id = self.fresh;
        if self.is_const.len() <= id as usize {
            self.is_const.resize(id as usize + 1, false);
        }
        self.is_const[id as usize] = declared;
        id
    }

    fn fresh_const_with_id(&mut self, base: &str, ty: &TypeRef) -> (String, u32) {
        let id = self.next_id(true);
        let short = if base.contains('/') || base.contains('.') { "r" } else { base };
        let n = format!("{short}@{id}");
        let s = self.ctx.sort(ty);
        self.decls.push((id, n.clone(), s, self.ctx.base(ty)));
        self.decl_refines.push(self.ctx.refines(ty));
        (n, id)
    }

    fn fresh_const(&mut self, base: &str, ty: &TypeRef) -> String {
        self.fresh_const_with_id(base, ty).0
    }

    fn intern_fact(&mut self, text: String, def_lhs: Option<u32>, is_type_fact: bool, forall_sels: Vec<String>) -> FactId {
        self.intern_fact_ex(text, def_lhs, is_type_fact, false, forall_sels)
    }

    fn intern_fact_ex(
        &mut self,
        text: String,
        def_lhs: Option<u32>,
        is_type_fact: bool,
        is_builtin_range: bool,
        forall_sels: Vec<String>,
    ) -> FactId {
        let cacheable = def_lhs.is_none() && forall_sels.is_empty();
        if cacheable {
            if let Some(&id) = self.fact_cache.get(&(text.clone(), is_type_fact, is_builtin_range)) {
                return id;
            }
        }
        let (syms, sels, dat_syms) = extract_syms_and_sels(&text, &self.is_const, forall_sels.is_empty());
        let gated_forall =
            !is_type_fact && forall_sels.is_empty() && text.contains("(forall ") && sels.iter().any(|s| s.starts_with("dat_"));
        let imp = if def_lhs.is_none() && forall_sels.is_empty() { parse_top_implies(&text) } else { None };
        let id = self.facts.len() as FactId;
        if cacheable {
            self.fact_cache.insert((text.clone(), is_type_fact, is_builtin_range), id);
        }
        self.facts.push(Fact {
            text,
            syms,
            def_lhs,
            is_type_fact,
            is_sel_bound: false,
            is_builtin_range,
            forall_sels,
            gated_forall,
            sels,
            dat_syms,
            imp,
        });
        id
    }

    fn push_sel_bound(&mut self, assume: &mut Vec<FactId>, text: String) {
        let mut parts = Vec::new();
        split_top_and(&text, &mut parts);
        let items: Vec<String> =
            if parts.len() == 1 && parts[0] == text.as_str() { vec![text] } else { parts.into_iter().map(|p| p.to_string()).collect() };
        for p in items {
            let id = self.intern_fact_ex(p, None, true, true, Vec::new());
            if !self.facts[id as usize].sels.is_empty() && self.facts[id as usize].imp.is_none() {
                self.facts[id as usize].is_sel_bound = true;
            }
            if assume.last() != Some(&id) {
                assume.push(id);
            }
        }
    }

    fn fact_in_assume(&self, assume: &[FactId], text: &str) -> bool {
        if is_trivial_atom(text) {
            return true;
        }
        for key in [(text.to_string(), false, false), (text.to_string(), true, false), (text.to_string(), true, true)] {
            if let Some(&id) = self.fact_cache.get(&key) {
                if assume.contains(&id) {
                    return true;
                }
            }
        }
        for br in [true, false] {
            if let Some(&id) = self.forall_cache.get(&(text.to_string(), br)) {
                if assume.contains(&id) {
                    return true;
                }
            }
        }
        false
    }

    fn push_fact(&mut self, assume: &mut Vec<FactId>, text: String) {
        let mut parts = Vec::new();
        split_top_and(&text, &mut parts);
        let items: Vec<String> =
            if parts.len() == 1 && parts[0] == text.as_str() { vec![text] } else { parts.into_iter().map(|p| p.to_string()).collect() };
        for p in items {
            // Exact Modus Ponens: when `(=> A B)` is asserted and every conjunct of `A`
            // is already in `assume`, `assume /\ (=> A B)` is logically equivalent to
            // `assume /\ B`. Reducing avoids quantified-implication chains like
            // `tree(p@2) ==> tree(p@6) ==> ...` that trigger thousands of SAT splits.
            if let Some((a_s, a_e, b_s, b_e)) = parse_top_implies(&p) {
                let a = &p[a_s as usize..a_e as usize];
                let mut a_parts = Vec::new();
                split_top_and(a, &mut a_parts);
                if a_parts.iter().all(|ap| self.fact_in_assume(assume, ap)) {
                    let b = p[b_s as usize..b_e as usize].to_string();
                    self.push_fact(assume, b);
                    continue;
                }
            }
            let id = self.intern_fact(p, None, false, Vec::new());
            if assume.last() != Some(&id) {
                assume.push(id);
            }
        }
    }

    fn push_type_fact(&mut self, assume: &mut Vec<FactId>, text: String) {
        let mut parts = Vec::new();
        split_top_and(&text, &mut parts);
        if parts.len() == 1 && parts[0] == text.as_str() {
            let id = self.intern_fact(text, None, true, Vec::new());
            if assume.last() != Some(&id) {
                assume.push(id);
            }
        } else {
            let owned: Vec<String> = parts.into_iter().map(|p| p.to_string()).collect();
            for p in owned {
                let id = self.intern_fact(p, None, true, Vec::new());
                if assume.last() != Some(&id) {
                    assume.push(id);
                }
            }
        }
    }

    fn push_def(&mut self, assume: &mut Vec<FactId>, lhs: u32, text: String) {
        let id = self.intern_fact(text, Some(lhs), false, Vec::new());
        assume.push(id);
    }

    fn push_forall_fact(&mut self, assume: &mut Vec<FactId>, text: String, is_builtin_range: bool) {
        if let Some(&id) = self.forall_cache.get(&(text.clone(), is_builtin_range)) {
            if assume.last() != Some(&id) {
                assume.push(id);
            }
            return;
        }
        let (syms, req_sels, dat_syms) = extract_syms_and_sels(&text, &self.is_const, true);
        let id = self.facts.len() as FactId;
        self.forall_cache.insert((text.clone(), is_builtin_range), id);
        self.facts.push(Fact {
            text,
            syms,
            def_lhs: None,
            is_type_fact: true,
            is_sel_bound: false,
            is_builtin_range,
            forall_sels: req_sels,
            gated_forall: false,
            sels: Vec::new(),
            dat_syms,
            imp: None,
        });
        assume.push(id);
    }

    fn vc(&mut self, kind: impl Into<String>, span: Span, assume: &[FactId], goal: String) {
        let mut assume = assume.to_vec();
        assume.extend_from_slice(&self.reveal_facts);
        self.vcs.push(Vc { kind: kind.into(), span, assume, goal, vars: Rc::clone(&self.cur_vars) });
    }

    /// A call of an opaque spec fn (roadmap V5) is the application of an
    /// uninterpreted function; its definition is known only once revealed.
    fn opaque_app(
        &mut self,
        name: &str,
        f: &FnDecl,
        targs: &[(String, TypeRef)],
        cenv: Env,
        assume: &mut Vec<FactId>,
    ) -> (String, TypeRef) {
        let op = format!("|op_{name}|");
        let sorts: Vec<String> = f.params.iter().map(|p| self.ctx.sort(&p.ty)).collect();
        let decl = format!("(declare-fun {op} ({}) {})\n", sorts.join(" "), self.ctx.sort(&f.ret));
        self.fapps.entry(op.clone()).or_insert(decl);
        let args: Vec<String> = f
            .params
            .iter()
            .zip(targs)
            .map(|(p, (x, _))| if self.ctx.base(&p.ty) == TypeRef::Str { format!("(str_canon {x})") } else { x.clone() })
            .collect();
        let app = if args.is_empty() { op } else { format!("({op} {})", args.join(" ")) };
        // No facts of the return type: a spec fn's body is mathematics and is
        // never checked against that type (an `Int` body may leave the 64-bit
        // range), so after `reveal` such a fact could contradict the
        // definition and make everything after it vacuous. An unfolded spec
        // fn gets none either.
        let entry = (decl_name(name).to_string(), app.clone(), name.to_string(), cenv);
        if self.revealed.contains(&entry.0) {
            self.reveal_app(&entry, assume);
        } else {
            self.opaque_apps.push(entry);
        }
        (app, f.ret.clone())
    }

    /// State the definition of one application of a revealed opaque spec fn.
    fn reveal_app(&mut self, (_, app, name, cenv): &(String, String, String, Env), assume: &mut Vec<FactId>) {
        let Some(body) = self.ctx.fns.get(name.as_str()).and_then(|f| f.expr_body()) else { return };
        let mut fs = Vec::new();
        let (t, _) = self.eval(body, cenv, &mut fs, true);
        self.push_fact(&mut fs, format!("(= {app} {t})"));
        self.reveal_facts.extend(fs.iter().copied());
        assume.extend(fs);
    }

    fn arr_name(&self, elem: &TypeRef) -> String {
        format!("Arr_{}", self.ctx.tid(elem))
    }

    fn default_of(&mut self, t: &TypeRef) -> String {
        match self.ctx.base(t) {
            TypeRef::Int => "0".into(),
            TypeRef::F64 => "(_ +zero 11 53)".into(),
            TypeRef::Bool => "false".into(),
            TypeRef::Str => "(mk_Str ((as const (Array Int Int)) 0) 0)".into(),
            _ => self.fresh_const("default", t),
        }
    }

    /// Raw predicate strings implied by a type (used inside nested quantifiers and refinement checks).
    fn type_facts_strings(&mut self, ty: &TypeRef, t: &str) -> Vec<String> {
        let mut out = Vec::new();
        match ty {
            TypeRef::Int => out.push(in_range(t)),
            TypeRef::F64 => out.push(finite(t)),
            TypeRef::Str => {
                out.push(format!("(and (<= 0 (ln_Str {t})) (<= (ln_Str {t}) {MAX}))"));
                if self.wf_body {
                    return out;
                }
                let k = format!("k${}", self.qdepth);
                self.qdepth += 1;
                out.push(format!("(forall (({k} Int)) (and (<= 0 (select (dat_Str {t}) {k})) (<= (select (dat_Str {t}) {k}) 255)))"));
                self.qdepth -= 1;
            }
            TypeRef::Array(e) => {
                let a = self.arr_name(e);
                out.push(format!("(and (<= 0 (ln_{a} {t})) (<= (ln_{a} {t}) {MAX}))"));
                if self.wf_body {
                    return out;
                }
                // The elements of an array of a recursive type (`[Json]` in
                // `enum Json { Arr([Json]), .. }`) carry no facts: `wf_T` of
                // the enclosing value cannot speak of them, so a payload
                // bound by `match` could never be shown to satisfy them.
                if let TypeRef::Named(n) = self.ctx.base(e) {
                    if self.ctx.is_rec(&n) {
                        return out;
                    }
                }
                let k = format!("k${}", self.qdepth);
                self.qdepth += 1;
                let inner = self.type_facts_strings(e, &format!("(select (dat_{a} {t}) {k})"));
                self.qdepth -= 1;
                // only the elements: an empty `[]` of a refinement type has
                // no element, whatever its filler value is
                for c in inner {
                    out.push(format!("(forall (({k} Int)) (=> (and (<= 0 {k}) (< {k} (ln_{a} {t}))) {c}))"));
                }
            }
            TypeRef::Named(n) if self.ctx.is_rec(n) && !self.unfold => out.push(format!("({} {t})", wf_name(n))),
            TypeRef::Named(n) => {
                self.unfold = false;
                // a box (roadmap L3): exactly one element
                if let (true, Some(TypeRef::Array(e))) = (n.contains("__box<"), self.ctx.types.get(n.as_str()).map(|a| &a.base)) {
                    let a = self.arr_name(e);
                    out.push(format!("(= (ln_{a} {t}) 1)"));
                    out.extend(self.type_facts_strings(e, &format!("(select (dat_{a} {t}) 0)")));
                    return out;
                }
                if let Some(&alias) = self.ctx.types.get(n.as_str()) {
                    out.extend(self.type_facts_strings(&alias.base, t));
                    let mut env = Env::new();
                    env.insert("self".to_string(), (t.to_string(), alias.base.clone()));
                    let mut scratch = Vec::new();
                    // a value of the type also needs the predicate to read
                    // within bounds: past the end it would say nothing
                    if !self.wf_body {
                        let w = self.spec_wf(&alias.pred, &env, &mut scratch);
                        if w != "true" {
                            out.push(w);
                        }
                    }
                    out.push(self.eval(&alias.pred, &env, &mut scratch, true).0);
                } else if let Some(&s) = self.ctx.structs.get(n.as_str()) {
                    let sn = self.ctx.smt_type(&s.name).to_string();
                    for (f, ft) in &s.fields {
                        let sel = format!("({sn}__{} {t})", f);
                        out.extend(self.type_facts_strings(ft, &sel));
                    }
                } else if let Some(&en) = self.ctx.enums.get(n.as_str()) {
                    for v in &en.variants {
                        for (i, ft) in v.fields.iter().enumerate() {
                            for c in self.type_facts_strings(ft, &format!("(V_{}__{} {t})", v.name, i)) {
                                out.push(format!("(=> ((_ is V_{}) {t}) {c})", v.name));
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        out
    }

    /// Push predicates implied by a type for term `t` directly into `assume`,
    /// tagging quantified array/string element invariants with their `dat_*` selector.
    fn push_type_facts(&mut self, assume: &mut Vec<FactId>, ty: &TypeRef, t: &str) {
        match ty {
            TypeRef::Int => self.push_sel_bound(assume, in_range(t)),
            TypeRef::F64 => self.push_sel_bound(assume, finite(t)),
            TypeRef::Str => {
                self.push_sel_bound(assume, format!("(<= 0 (ln_Str {t}))"));
                self.push_sel_bound(assume, format!("(<= (ln_Str {t}) {MAX})"));
                let k = format!("k${}", self.qdepth);
                self.qdepth += 1;
                self.push_forall_fact(
                    assume,
                    format!("(forall (({k} Int)) (and (<= 0 (select (dat_Str {t}) {k})) (<= (select (dat_Str {t}) {k}) 255)))"),
                    true,
                );
                self.qdepth -= 1;
            }
            TypeRef::Array(e) => {
                let a = self.arr_name(e);
                self.push_sel_bound(assume, format!("(<= 0 (ln_{a} {t}))"));
                self.push_sel_bound(assume, format!("(<= (ln_{a} {t}) {MAX})"));
                let k = format!("k${}", self.qdepth);
                self.qdepth += 1;
                let inner = self.type_facts_strings(e, &format!("(select (dat_{a} {t}) {k})"));
                self.qdepth -= 1;
                let builtin_elem = !self.ctx.refines(e);
                for c in inner {
                    self.push_forall_fact(
                        assume,
                        format!("(forall (({k} Int)) (=> (and (<= 0 {k}) (< {k} (ln_{a} {t}))) {c}))"),
                        builtin_elem,
                    );
                }
            }
            TypeRef::Named(n) if self.ctx.is_rec(n) => self.push_type_fact(assume, format!("({} {t})", wf_name(n))),
            TypeRef::Named(n) => {
                if let Some(&alias) = self.ctx.types.get(n.as_str()) {
                    self.push_type_facts(assume, &alias.base, t);
                    let mut env = Env::new();
                    env.insert("self".to_string(), (t.to_string(), alias.base.clone()));
                    let mut scratch = Vec::new();
                    let p = self.eval(&alias.pred, &env, &mut scratch, true).0;
                    self.push_type_fact(assume, p);
                } else if let Some(&s) = self.ctx.structs.get(n.as_str()) {
                    let sn = self.ctx.smt_type(&s.name).to_string();
                    for (f, ft) in &s.fields {
                        let sel = format!("({sn}__{} {t})", f);
                        self.push_type_facts(assume, ft, &sel);
                    }
                } else if let Some(&en) = self.ctx.enums.get(n.as_str()) {
                    for v in &en.variants {
                        let mut inner = Vec::new();
                        for (i, ft) in v.fields.iter().enumerate() {
                            inner.extend(self.type_facts_strings(ft, &format!("(V_{}__{} {t})", v.name, i)));
                        }
                        if !inner.is_empty() {
                            self.push_type_fact(assume, format!("(=> ((_ is V_{}) {t}) (and {}))", v.name, inner.join(" ")));
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// Obligations that a value satisfies the refinements of `want`.
    /// The facts about the result of the task `t`, now that it has finished.
    fn task_known(&mut self, t: &str, assume: &mut Vec<FactId>) {
        if let Some(fs) = self.task_facts.get(t) {
            for f in fs.clone() {
                if !assume.contains(&f) {
                    assume.push(f);
                }
            }
        }
    }

    fn check_refinement(&mut self, want: &TypeRef, term: &str, what: String, span: Span, assume: &[FactId]) {
        if self.ctx.refines(want) {
            let facts = self.type_facts_strings(want, term);
            for g in facts {
                self.vc(what.clone(), span, assume, g);
            }
        }
    }

    fn str_lit_term(&mut self, text: &str) -> String {
        // Short string literals are inlined directly (tiny and fast to simplify).
        // Longer string literals (e.g., embedded C runtime / stdlib) are hoisted
        // once per function so they are never duplicated across assertions.
        if text.len() <= 32 {
            let mut data = "((as const (Array Int Int)) 0)".to_string();
            for (i, b) in text.bytes().enumerate() {
                data = format!("(store {data} {i} {b})");
            }
            return format!("(mk_Str {data} {})", text.len());
        }
        if let Some((name, _)) = self.str_lits.get(text) {
            return name.clone();
        }
        let (c, cid) = self.fresh_const_with_id("slit", &TypeRef::Str);
        let len_fid = self.intern_fact(format!("(= (ln_Str {c}) {})", text.len()), None, true, Vec::new());
        let mut data = String::with_capacity(text.len() * 16 + 32);
        for _ in 0..text.len() {
            data.push_str("(store ");
        }
        data.push_str("((as const (Array Int Int)) 0)");
        for (i, b) in text.bytes().enumerate() {
            let _ = write!(data, " {i} {b})");
        }
        let full_fid = self.intern_fact(format!("(= {c} (mk_Str {data} {}))", text.len()), None, true, vec!["dat_Str".to_string()]);
        self.str_lits.insert(text.to_string(), (c.clone(), cid));
        self.str_lit_facts.push((cid, len_fid, full_fid));
        c
    }

    /// IEEE 754 arithmetic (round to nearest, ties to even) and comparison on
    /// F64 (ADR 0033). A result must be finite, as an Int result must fit.
    fn f64_bin(&mut self, op: BinOp, ta: &str, tb: &str, span: Span, assume: &mut Vec<FactId>, spec: bool) -> (String, TypeRef) {
        let arith = |f: &str| format!("({f} RNE {ta} {tb})");
        let t = match op {
            BinOp::Add => arith("fp.add"),
            BinOp::Sub => arith("fp.sub"),
            BinOp::Mul => arith("fp.mul"),
            BinOp::Div => arith("fp.div"),
            BinOp::Lt => return (format!("(fp.lt {ta} {tb})"), TypeRef::Bool),
            BinOp::Le => return (format!("(fp.leq {ta} {tb})"), TypeRef::Bool),
            BinOp::Gt => return (format!("(fp.gt {ta} {tb})"), TypeRef::Bool),
            BinOp::Ge => return (format!("(fp.geq {ta} {tb})"), TypeRef::Bool),
            BinOp::Eq => return (format!("(fp.eq {ta} {tb})"), TypeRef::Bool),
            _ => return (format!("(not (fp.eq {ta} {tb}))"), TypeRef::Bool),
        };
        if spec {
            return (t, TypeRef::F64);
        }
        self.vc("floating-point result is finite", span, assume, finite(&t));
        let (c, cid) = self.fresh_const_with_id("fl", &TypeRef::F64);
        self.push_def(assume, cid, format!("(= {c} {t})"));
        self.push_type_fact(assume, finite(&c));
        (c, TypeRef::F64)
    }

    /// The F64 builtins (ADR 0033): conversions to and from Int (rounding to
    /// nearest, and truncating toward zero), floor, ceiling, square root and
    /// absolute value, all exact in IEEE 754.
    fn f64_call(
        &mut self,
        op: &str,
        args: &[Expr],
        targs: &[(String, TypeRef)],
        assume: &mut Vec<FactId>,
        spec: bool,
    ) -> (String, TypeRef) {
        let x = targs[0].0.clone();
        if !spec {
            let snap = assume.clone();
            match op {
                "f64_to_int" => {
                    let r = format!("(fp.roundToIntegral RTZ {x})");
                    let (lo, hi) = (fp_lit(-9223372036854775808.0), fp_lit(9223372036854775808.0));
                    self.vc(
                        "`f64_to_int` of a value that fits in Int",
                        args[0].span,
                        &snap,
                        format!("(and (fp.leq {lo} {r}) (fp.lt {r} {hi}))"),
                    );
                }
                "f64_sqrt" => self.vc("`f64_sqrt` of a non-negative value", args[0].span, &snap, format!("(fp.leq {} {x})", fp_lit(0.0))),
                _ => {}
            }
        }
        let t = match op {
            "f64_from" => format!("((_ to_fp 11 53) RNE (to_real {x}))"),
            "f64_to_int" => return (format!("(to_int (fp.to_real (fp.roundToIntegral RTZ {x})))"), TypeRef::Int),
            "f64_floor" => format!("(fp.roundToIntegral RTN {x})"),
            "f64_ceil" => format!("(fp.roundToIntegral RTP {x})"),
            "f64_sqrt" => format!("(fp.sqrt RNE {x})"),
            _ => format!("(fp.abs {x})"),
        };
        if spec {
            return (t, TypeRef::F64);
        }
        let (c, cid) = self.fresh_const_with_id("fl", &TypeRef::F64);
        self.push_def(assume, cid, format!("(= {c} {t})"));
        self.push_type_fact(assume, finite(&c));
        (c, TypeRef::F64)
    }

    /// Evaluate an expression to an SMT term and its type. In exec mode, safety
    /// obligations are recorded under `assume`, and facts about call results are
    /// appended to it.
    fn eval(&mut self, e: &Expr, env: &Env, assume: &mut Vec<FactId>, spec: bool) -> (String, TypeRef) {
        match &e.kind {
            ExprKind::Int(v) => (int_lit(*v), TypeRef::Int),
            ExprKind::Float(v) => (fp_lit(*v), TypeRef::F64),
            ExprKind::Bool(b) => (b.to_string(), TypeRef::Bool),
            ExprKind::Str(text) => (self.str_lit_term(text), TypeRef::Str),
            ExprKind::Var(n) => match env.get(n) {
                Some(x) => x.clone(),
                None => {
                    if self.ctx.variants.contains_key(n.as_str()) {
                        return self.eval(&Expr { kind: ExprKind::Call(n.clone(), vec![]), span: e.span }, env, assume, spec);
                    }
                    ("0".into(), TypeRef::Int)
                }
            },
            ExprKind::Unary(UnOp::Not, x) => (format!("(not {})", self.eval(x, env, assume, spec).0), TypeRef::Bool),
            ExprKind::Unary(UnOp::Neg, x) => {
                let (tx, ty) = self.eval(x, env, assume, spec);
                if self.ctx.base(&ty) == TypeRef::F64 {
                    return (format!("(fp.neg {tx})"), TypeRef::F64);
                }
                let t = format!("(- {tx})");
                if !spec {
                    self.vc("integer overflow in negation", e.span, assume, in_range(&t));
                }
                (t, TypeRef::Int)
            }
            ExprKind::Binary(op, a, b) => {
                let (ta, tya) = self.eval(a, env, assume, spec);
                if self.ctx.base(&tya) == TypeRef::Str && matches!(op, BinOp::Add | BinOp::Eq | BinOp::Ne) {
                    let tb = self.eval(b, env, assume, spec).0;
                    return match op {
                        BinOp::Add => {
                            if !spec {
                                // Bind concatenated strings to a fresh constant to prevent
                                // quadratic nesting of `str_cat` lambdas across chains like `a + b + c + ...`.
                                // Keep the lambda definition gated on `dat_Str` during the fast pass while
                                // asserting the exact length identity directly so length-only queries stay
                                // in linear integer arithmetic; the fallback pass always asserts all facts.
                                let (c, cid) = self.fresh_const_with_id("scat", &TypeRef::Str);
                                let def_id =
                                    self.intern_fact(format!("(= {c} (str_cat {ta} {tb}))"), Some(cid), false, vec!["dat_Str".to_string()]);
                                assume.push(def_id);
                                self.push_def(assume, cid, format!("(= (ln_Str {c}) (+ (ln_Str {ta}) (ln_Str {tb})))"));
                                // A result longer than memory cannot exist: the runtime aborts
                                // (out of memory) before that, so execution continues only
                                // when the length fits.
                                self.push_type_fact(assume, format!("(<= (ln_Str {c}) {MAX})"));
                                (c, TypeRef::Str)
                            } else {
                                (format!("(str_cat {ta} {tb})"), TypeRef::Str)
                            }
                        }
                        // contents are equal exactly when the representatives
                        // (the bytes in range, zero elsewhere) are equal
                        BinOp::Eq => (format!("(= (str_canon {ta}) (str_canon {tb}))"), TypeRef::Bool),
                        _ => (format!("(not (= (str_canon {ta}) (str_canon {tb})))"), TypeRef::Bool),
                    };
                }
                if self.ctx.base(&tya) == TypeRef::F64 {
                    let tb = self.eval(b, env, assume, spec).0;
                    return self.f64_bin(*op, &ta, &tb, e.span, assume, spec);
                }
                let guard = match op {
                    BinOp::And | BinOp::Implies => Some(ta.clone()),
                    BinOp::Or => Some(format!("(not {ta})")),
                    _ => None,
                };
                let tb = match &guard {
                    Some(g) => self.guarded(g, assume, |me, inner| me.eval(b, env, inner, spec).0),
                    None => self.eval(b, env, assume, spec).0,
                };
                let t = match op {
                    BinOp::Add => format!("(+ {ta} {tb})"),
                    BinOp::Sub => format!("(- {ta} {tb})"),
                    BinOp::Mul => format!("(* {ta} {tb})"),
                    BinOp::Div | BinOp::Mod => {
                        if !spec {
                            self.vc("division by zero", e.span, assume, format!("(not (= {tb} 0))"));
                            self.vc("division overflow (MIN / -1)", e.span, assume, format!("(not (and (= {ta} {MIN}) (= {tb} (- 1))))"));
                        }
                        let f = if *op == BinOp::Div { "tdiv" } else { "tmod" };
                        format!("({f} {ta} {tb})")
                    }
                    BinOp::Lt => format!("(< {ta} {tb})"),
                    BinOp::Le => format!("(<= {ta} {tb})"),
                    BinOp::Gt => format!("(> {ta} {tb})"),
                    BinOp::Ge => format!("(>= {ta} {tb})"),
                    BinOp::Eq => format!("(= {ta} {tb})"),
                    BinOp::Ne => format!("(not (= {ta} {tb}))"),
                    BinOp::And => format!("(and {ta} {tb})"),
                    BinOp::Or => format!("(or {ta} {tb})"),
                    BinOp::Implies => format!("(=> {ta} {tb})"),
                };
                if !spec && matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul) {
                    self.vc("integer overflow", e.span, assume, in_range(&t));
                }
                let ty = match op {
                    BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod => TypeRef::Int,
                    _ => TypeRef::Bool,
                };
                (t, ty)
            }
            ExprKind::Quant(q, v, lo, hi, body) => {
                let tlo = self.eval(lo, env, assume, true).0;
                let thi = self.eval(hi, env, assume, true).0;
                let qv = format!("q${}", self.qdepth);
                self.qdepth += 1;
                let mut env2 = env.clone();
                env2.insert(v.clone(), (qv.clone(), TypeRef::Int));
                let mut scratch = Vec::new();
                let tb = self.eval(body, &env2, &mut scratch, true).0;
                self.qdepth -= 1;
                // facts produced inside the body (e.g. from modular calls) are scoped to it
                let tb = if scratch.is_empty() {
                    tb
                } else {
                    let parts: Vec<&str> = scratch.iter().map(|&id| self.facts[id as usize].text.as_str()).collect();
                    format!("(and {} {tb})", parts.join(" "))
                };
                let range = format!("(and (<= {tlo} {qv}) (< {qv} {thi}))");
                let t = match q {
                    Quant::Forall => format!("(forall (({qv} Int)) (=> {range} {tb}))"),
                    Quant::Exists => format!("(exists (({qv} Int)) (and {range} {tb}))"),
                };
                (t, TypeRef::Bool)
            }
            ExprKind::ArrayLit(elems) => {
                let mut terms = Vec::new();
                let mut et = TypeRef::Int;
                for x in elems {
                    let (t, ty) = self.eval(x, env, assume, spec);
                    et = ty;
                    terms.push(t);
                }
                let a = self.arr_name(&et);
                // Every index outside the literal holds its first element (any
                // filler would do: the type facts of `[T]` speak of the indices
                // below the length only, so `[]` of a refinement type needs no
                // value of it).
                let d = match terms.first() {
                    Some(t) => t.clone(),
                    None => self.default_of(&et),
                };
                let mut data = format!("((as const (Array Int {})) {d})", self.ctx.sort(&et));
                for (i, t) in terms.iter().enumerate() {
                    data = format!("(store {data} {i} {t})");
                }
                (format!("(mk_{a} {data} {})", terms.len()), TypeRef::Array(Box::new(et)))
            }
            ExprKind::Index(arr, idx) => {
                let (ta, ty) = self.eval(arr, env, assume, spec);
                let (ti, _) = self.eval(idx, env, assume, spec);
                if self.ctx.base(&ty) == TypeRef::Str {
                    if !spec {
                        self.vc("string index in bounds", e.span, assume, format!("(and (<= 0 {ti}) (< {ti} (ln_Str {ta})))"));
                    }
                    return (format!("(select (dat_Str {ta}) {ti})"), TypeRef::Int);
                }
                // the element type as written: `[U32]` has U32 elements
                let elem = match self.ctx.top_array(&ty) {
                    TypeRef::Array(e) => *e,
                    _ => TypeRef::Int,
                };
                let a = self.arr_name(&elem);
                if !spec {
                    self.vc("array index in bounds", e.span, assume, format!("(and (<= 0 {ti}) (< {ti} (ln_{a} {ta})))"));
                }
                let t = format!("(select (dat_{a} {ta}) {ti})");
                // an element of a recursive type: its facts are not under the
                // array's quantifier (see `wf_body`), so state them here
                // Only in code, where the read is in bounds and the array was
                // built by checked code; a specification may build arrays of
                // values that break the type (`[Leaf(0)][0]`).
                if let TypeRef::Named(n) = self.ctx.base(&elem) {
                    if self.ctx.is_rec(&n) && !spec {
                        self.push_type_fact(assume, format!("(=> (and (<= 0 {ti}) (< {ti} (ln_{a} {ta}))) ({} {t}))", wf_name(&n)));
                    }
                }
                (t, elem)
            }
            ExprKind::Field(x, f) => {
                let (tx, ty) = self.eval(x, env, assume, spec);
                let sname = match self.ctx.base(&ty) {
                    TypeRef::Named(n) => n,
                    _ => String::new(),
                };
                let fty = self
                    .ctx
                    .structs
                    .get(sname.as_str())
                    .and_then(|s| s.fields.iter().find(|(n, _)| n == f).map(|x| x.1.clone()))
                    .unwrap_or(TypeRef::Int);
                let sn = self.ctx.smt_type(&sname);
                (format!("({sn}__{f} {tx})"), fty)
            }
            ExprKind::StructLit(name, fields) => {
                let s = self.ctx.structs[name.as_str()];
                let mut vals = Vec::with_capacity(s.fields.len());
                for (f, ft) in &s.fields {
                    let x = &fields.iter().find(|(n, _)| n == f).unwrap().1;
                    let (t, _) = self.eval(x, env, assume, spec);
                    if !spec {
                        let a_snap = assume.clone();
                        self.check_refinement(ft, &t, format!("field `{f}` satisfies its type"), x.span, &a_snap);
                    }
                    vals.push(t);
                }
                let sn = self.ctx.smt_type(name);
                let t = if vals.is_empty() { format!("mk_{sn}") } else { format!("(mk_{sn} {})", vals.join(" ")) };
                (t, TypeRef::Named(name.clone()))
            }
            ExprKind::Is(x, v) => {
                let (tx, _) = self.eval(x, env, assume, spec);
                (format!("((_ is V_{v}) {tx})"), TypeRef::Bool)
            }
            ExprKind::Match(scrut, arms) => {
                let (ts, ty) = self.eval(scrut, env, assume, spec);
                let en = match self.ctx.base(&ty) {
                    TypeRef::Named(n) => Some(self.ctx.enums[n.as_str()]),
                    _ => None, // a match on Bool
                };
                let mut conds = Vec::new();
                let mut vals = Vec::new();
                let mut out_ty = TypeRef::Int;
                let mut prior: Vec<String> = Vec::new();
                for (pat, body) in arms {
                    let (cond, env2) = self.bind_pattern(en, pat, &ts, env, &prior);
                    let (v, t) = self.guarded(&cond, assume, |me, inner| me.eval(body, &env2, inner, spec));
                    out_ty = t;
                    prior.push(cond.clone());
                    conds.push(cond);
                    vals.push(v);
                }
                let mut t = vals.last().cloned().unwrap_or_else(|| "0".into());
                for i in (0..vals.len().saturating_sub(1)).rev() {
                    t = format!("(ite {} {} {t})", conds[i], vals[i]);
                }
                (t, out_ty)
            }
            ExprKind::Call(name, args) => self.call(e, name, args, env, assume, spec),
            // `s.spawn(f, x)` is the call `f(x)`, and `t.await` its value.
            // The call's obligations are checked at the spawn, but what it
            // ensures is known only at the await: a task with a channel end
            // may never return, and then nothing after its await runs
            ExprKind::Spawn(_, call) => {
                let mut facts = assume.clone();
                let r = self.eval(call, env, &mut facts, spec);
                self.spawn_facts = facts[assume.len()..].to_vec();
                r
            }
            ExprKind::Await(t, None) => {
                self.task_known(t, assume);
                env.get(t).cloned().unwrap_or(("0".into(), TypeRef::Int))
            }
            ExprKind::Await(t, Some(opt)) => {
                self.task_known(t, assume);
                // in a scope that can cancel, the task may not have run:
                // Some(its value) or None, either may happen
                // Some is the variant with a payload, None the one without
                let some_none: Vec<String> = self
                    .ctx
                    .enums
                    .get(opt.as_str())
                    .map(|en| {
                        let mut vs: Vec<&crate::ast::Variant> = en.variants.iter().collect();
                        vs.sort_by_key(|v| v.fields.is_empty());
                        vs.iter().map(|v| v.name.clone()).collect()
                    })
                    .unwrap_or_default();
                if some_none.len() != 2 {
                    return ("0".into(), TypeRef::Named(opt.clone()));
                }
                let var = Expr { kind: ExprKind::Var(t.clone()), span: e.span };
                let some = Expr { kind: ExprKind::Call(some_none[0].clone(), vec![var]), span: e.span };
                let none = Expr { kind: ExprKind::Var(some_none[1].clone()), span: e.span };
                let (st, ty) = self.eval(&some, env, assume, spec);
                let (nt, _) = self.eval(&none, env, assume, spec);
                let ran = self.fresh_const("ran", &TypeRef::Bool);
                (format!("(ite {ran} {st} {nt})"), ty)
            }
            // `s.channel(n)` (roadmap C2): the channel has no value that a
            // proof can use, and it holds at least one value
            // (the `let` that binds it gives the type)
            ExprKind::Channel(_, n) => {
                let (t, _) = self.eval(n, env, assume, spec);
                if !spec {
                    self.vc("channel capacity is at least 1", n.span, assume, format!("(>= {t} 1)"));
                }
                ("0".into(), TypeRef::Int)
            }
            // `c.send(v)`: the value must be a T; whether anyone received it
            // depends on the other tasks
            ExprKind::Send(c, v) => {
                let (t, _) = self.eval(v, env, assume, spec);
                if let Some((_, TypeRef::Chan(_, elem))) = env.get(c) {
                    if !spec {
                        let elem = (**elem).clone();
                        let a_snap = assume.clone();
                        self.check_refinement(&elem, &t, "sent value satisfies its type".into(), v.span, &a_snap);
                    }
                }
                (self.fresh_const("sent", &TypeRef::Bool), TypeRef::Bool)
            }
            // `c.recv()`: any value of the type (every send was checked), or
            // None
            ExprKind::Recv(_, opt) => {
                let ty = TypeRef::Named(opt.clone());
                let r = self.fresh_const("recv", &ty);
                self.push_type_facts(assume, &ty, &r);
                (r, ty)
            }
            // the value the callee starts from; the update is applied by the statement
            ExprKind::Inout(n) => env.get(n).cloned().unwrap_or(("0".into(), TypeRef::Int)),
        }
    }

    /// Evaluate under an extra guard; facts produced inside are kept as implications.
    fn guarded<T>(&mut self, g: &str, assume: &mut Vec<FactId>, f: impl FnOnce(&mut Self, &mut Vec<FactId>) -> T) -> T {
        let mut inner = assume.clone();
        self.push_fact(&mut inner, g.to_string());
        let base = inner.len();
        let r = f(self, &mut inner);
        for fid in inner.drain(base..) {
            let fact_text = self.facts[fid as usize].text.clone();
            let fa_sels = self.facts[fid as usize].forall_sels.clone();
            let is_tf = self.facts[fid as usize].is_type_fact;
            let imp = format!("(=> {g} {fact_text})");
            let id = self.intern_fact(imp, None, is_tf, fa_sels);
            assume.push(id);
        }
        r
    }

    /// Condition under which `pat` matches `scrut`, and the environment with its bindings.
    fn bind_pattern(&mut self, en: Option<&EnumDecl>, pat: &Pattern, scrut: &str, env: &Env, prior: &[String]) -> (String, Env) {
        let mut env2 = env.clone();
        match pat {
            Pattern::Wildcard => {
                let c = if prior.is_empty() { "true".to_string() } else { format!("(not (or false {}))", prior.join(" ")) };
                (c, env2)
            }
            Pattern::Variant { name, binds } => {
                let Some(en) = en else {
                    let c = if name == "true" { scrut.to_string() } else { format!("(not {scrut})") };
                    return (c, env2);
                };
                let v = en.variants.iter().find(|v| &v.name == name).unwrap();
                for (i, (b, ft)) in binds.iter().zip(&v.fields).enumerate() {
                    env2.insert(b.clone(), (format!("(V_{}__{} {scrut})", name, i), ft.clone()));
                }
                (format!("((_ is V_{name}) {scrut})"), env2)
            }
        }
    }

    /// A fixed-width integer builtin (ADR 0017): `wrap_*` and `op<Kind>`.
    /// Wrapping is `mod 2^w`; bit operations go through bit-vectors of the
    /// type's width, so their results are in range by construction.
    /// Fixed-width integer builtins (ADR 0017, 0030). A kind is a width and a
    /// storage: `Byte`, `U16` and `U32` hold their value, `I32` and `U64` hold
    /// their w-bit two's-complement pattern in an `Int`. Wrapping is `mod 2^w`
    /// into the stored range; bit operations go through w-bit bit-vectors.
    fn fixed_call(
        &mut self,
        op: &str,
        kind: &str,
        args: &[Expr],
        targs: &[(String, TypeRef)],
        assume: &mut Vec<FactId>,
        spec: bool,
    ) -> (String, TypeRef) {
        let (w, pattern): (u32, bool) = match kind {
            "Byte" => (8, false),
            "U16" => (16, false),
            "U32" => (32, false),
            "U64" => (64, true),
            _ => (32, true),
        };
        let m: u128 = 1 << w;
        let half = m / 2;
        let ty = TypeRef::Named(format!("std/core.{kind}"));
        let shift = matches!(op, "shl" | "shr" | "rotl" | "rotr");
        if !spec {
            let snap = assume.clone();
            // every Int is a U64 pattern, so U64 operands carry no obligation
            if op != "wrap" && kind != "U64" {
                let n = if shift { 1 } else { targs.len() };
                for (i, (t, _)) in targs.iter().enumerate().take(n) {
                    self.check_refinement(&ty, t, format!("operand of `{op}` fits in {kind}"), args[i].span, &snap);
                }
            }
            if shift {
                let n = &targs[1].0;
                self.vc(format!("shift amount in 0..{w}"), args[1].span, &snap, format!("(and (<= 0 {n}) (< {n} {w}))"));
            }
        }
        // into the stored range: the value itself, or the two's-complement pattern
        let wrap = |x: String| {
            if pattern {
                format!("(- (mod (+ {x} {half}) {m}) {half})")
            } else {
                format!("(mod {x} {m})")
            }
        };
        let a = targs[0].0.clone();
        let b = targs.get(1).map(|x| x.0.clone()).unwrap_or_default();
        // `int2bv` is already `mod 2^w`, so a stored pattern converts as it is
        let bv = |x: &str| format!("((_ int2bv {w}) {x})");
        let (ba, bb) = (bv(&a), bv(&b));
        let bits = |e: String| {
            let n = format!("(bv2nat {e})");
            if pattern {
                wrap(n)
            } else {
                n
            }
        };
        let t = match op {
            "wrap" => wrap(a),
            "wrapping_add" => wrap(format!("(+ {a} {b})")),
            "wrapping_sub" => wrap(format!("(- {a} {b})")),
            "wrapping_mul" => wrap(format!("(* {a} {b})")),
            "bit_and" => bits(format!("(bvand {ba} {bb})")),
            "bit_or" => bits(format!("(bvor {ba} {bb})")),
            "bit_xor" => bits(format!("(bvxor {ba} {bb})")),
            "bit_not" if pattern => format!("(- (- 1) {a})"),
            "bit_not" => format!("(- {} {a})", m - 1),
            "shl" => bits(format!("(bvshl {ba} {bb})")),
            "shr" => bits(format!("(bvlshr {ba} {bb})")),
            "rotl" => bits(format!("(bvor (bvshl {ba} {bb}) (bvlshr {ba} (bvsub (_ bv{w} {w}) {bb})))")),
            _ => bits(format!("(bvor (bvlshr {ba} {bb}) (bvshl {ba} (bvsub (_ bv{w} {w}) {bb})))")),
        };
        if spec {
            return (t, ty);
        }
        // name the result and state its range, so later obligations need
        // neither the bit-vector term nor reasoning about `mod`
        let (lo, hi) = if pattern { (format!("(- {half})"), half.to_string()) } else { ("0".to_string(), m.to_string()) };
        (self.named_result(t, &ty, &lo, &hi, assume), ty)
    }

    /// A fresh constant defined as `t`, with the range fact `lo <= c < hi`.
    fn named_result(&mut self, t: String, ty: &TypeRef, lo: &str, hi: &str, assume: &mut Vec<FactId>) -> String {
        let (c, cid) = self.fresh_const_with_id("fx", ty);
        self.push_def(assume, cid, format!("(= {c} {t})"));
        self.push_type_fact(assume, format!("(and (<= {lo} {c}) (< {c} {hi}))"));
        c
    }

    /// The conversions between `U64` and `Int`/`U32`, and the unsigned
    /// comparisons (ADR 0030). A U64 is its bit pattern; `unsigned` is its value.
    fn u64_conv(
        &mut self,
        op: &str,
        args: &[Expr],
        targs: &[(String, TypeRef)],
        assume: &mut Vec<FactId>,
        spec: bool,
    ) -> (String, TypeRef) {
        let u64t = TypeRef::Named("std/core.U64".into());
        let u32t = TypeRef::Named("std/core.U32".into());
        let a = targs[0].0.clone();
        let b = targs.get(1).map(|x| x.0.clone()).unwrap_or_default();
        if !spec {
            let snap = assume.clone();
            match op {
                "u64_from" => self.vc("`u64_from` of a non-negative Int", args[0].span, &snap, format!("(<= 0 {a})")),
                "u64_to_int" => self.vc("`u64_to_int` of a value below 2^63", args[0].span, &snap, format!("(<= 0 {a})")),
                "u64_of" => {
                    self.check_refinement(&u32t, &a, "high half fits in U32".into(), args[0].span, &snap);
                    self.check_refinement(&u32t, &b, "low half fits in U32".into(), args[1].span, &snap);
                }
                _ => {}
            }
        }
        let unsigned = |x: &str| format!("(mod {x} {TWO64})");
        match op {
            // the pattern of a non-negative Int below 2^63 is the Int itself
            "u64_from" => (a, u64t),
            "u64_to_int" => (a, TypeRef::Int),
            "u64_lt" => (format!("(< {} {})", unsigned(&a), unsigned(&b)), TypeRef::Bool),
            "u64_le" => (format!("(<= {} {})", unsigned(&a), unsigned(&b)), TypeRef::Bool),
            "u64_of" => {
                let t = format!("(- (mod (+ (* {a} 4294967296) {b} {TWO63}) {TWO64}) {TWO63})");
                if spec {
                    return (t, u64t);
                }
                (self.named_result(t, &u64t, &format!("(- {TWO63})"), TWO63, assume), u64t)
            }
            _ => {
                let t = if op == "u64_hi" { format!("(div {} 4294967296)", unsigned(&a)) } else { format!("(mod {a} 4294967296)") };
                if spec {
                    return (t, u32t);
                }
                (self.named_result(t, &u32t, "0", "4294967296", assume), u32t)
            }
        }
    }

    fn call(&mut self, e: &Expr, name: &str, args: &[Expr], env: &Env, assume: &mut Vec<FactId>, spec: bool) -> (String, TypeRef) {
        // `array(0, x)` (what `[]` becomes) holds no element: its filler is
        // never read in code, so it need not satisfy the element type
        let empty = name == "array" && args.len() == 2 && matches!(args[0].kind, ExprKind::Int(0));
        let targs: Vec<(String, TypeRef)> =
            args.iter().enumerate().map(|(i, a)| self.eval(a, env, assume, spec || (empty && i == 1))).collect();
        if let Some((op, kind)) = fixed_builtin(name) {
            return self.fixed_call(op, kind, args, &targs, assume, spec);
        }
        if is_u64_builtin(name) {
            return self.u64_conv(name, args, &targs, assume, spec);
        }
        if is_f64_builtin(name) {
            return self.f64_call(name, args, &targs, assume, spec);
        }
        if name == "__str_le" || name == "__str_lt" {
            // the bytewise order of strings, which `<=` and `<` on `Str`
            // become (L7, ADR 0052)
            self.fapps.entry("str_le".into()).or_insert_with(|| STR_ORDER.to_string());
            let a = format!("(str_canon {})", targs[0].0);
            let b = format!("(str_canon {})", targs[1].0);
            let t = if name == "__str_le" { format!("(str_le {a} {b})") } else { format!("(not (str_le {b} {a}))") };
            return (t, TypeRef::Bool);
        }
        if name == "__hash_mix" {
            // a hash of a struct or enum takes its parts through this, so
            // their combination is not specified either
            self.fapps.entry("hash_mix".into()).or_insert_with(|| {
                "(declare-fun hash_mix (Int Int) Int)\n(assert (forall ((a Int) (h Int)) (! (and (<= 0 (hash_mix a h)) (< (hash_mix a h) 2147483648)) :pattern ((hash_mix a h)))))\n".to_string()
            });
            return (format!("(hash_mix {} {})", targs[0].0, targs[1].0), TypeRef::Int);
        }
        if let Some(sort) = prim_hash(name) {
            // a hash of a base type (L7b): any function into 0..2^31, the
            // same for equal values (strings by their contents) and
            // nothing more, so no proof can depend on which one it is
            let f = name.trim_start_matches("__");
            self.fapps.entry(f.into()).or_insert_with(|| {
                format!("(declare-fun {f} ({sort}) Int)\n(assert (forall ((x {sort})) (! (and (<= 0 ({f} x)) (< ({f} x) 2147483648)) :pattern (({f} x)))))\n")
            });
            let x = if sort == "Str" { format!("(str_canon {})", targs[0].0) } else { targs[0].0.clone() };
            return (format!("({f} {x})"), TypeRef::Int);
        }
        if let Some(sort) = show_builtin(name) {
            // the text of a value (L7b): a string, and nothing more is
            // known of it, so no proof depends on how values are written
            let f = name.trim_start_matches("__");
            self.fapps.entry(f.into()).or_insert_with(|| format!("(declare-fun {f} ({sort}) Str)\n"));
            let x = if sort == "Str" { format!("(str_canon {})", targs[0].0) } else { targs[0].0.clone() };
            let t = format!("({f} {x})");
            self.push_type_facts(assume, &TypeRef::Str, &t);
            return (t, TypeRef::Str);
        }
        match name {
            "old" => {
                if let ExprKind::Var(p) = &args[0].kind {
                    if let Some(x) = env.get(&old_key(p)) {
                        return x.clone();
                    }
                }
                return targs[0].clone();
            }
            "println" => return ("0".into(), TypeRef::Unit),
            "len" if self.ctx.base(&targs[0].1) == TypeRef::Str => return (format!("(ln_Str {})", targs[0].0), TypeRef::Int),
            "push" => {
                let (xs, at) = &targs[0];
                let (v, _) = &targs[1];
                let elem = match self.ctx.base(at) {
                    TypeRef::Array(e) => *e,
                    _ => TypeRef::Int,
                };
                if !spec {
                    let a_snap = assume.clone();
                    self.check_refinement(&elem, v, "pushed element satisfies its type".into(), args[1].span, &a_snap);
                }
                let a = self.arr_name(&elem);
                let t = format!("(mk_{a} (store (dat_{a} {xs}) (ln_{a} {xs}) {v}) (+ (ln_{a} {xs}) 1))");
                if !spec {
                    let (c, cid) = self.fresh_const_with_id("psh", at);
                    self.push_def(assume, cid, format!("(= {c} {t})"));
                    // longer than memory is impossible: the runtime aborts first
                    self.push_type_fact(assume, format!("(<= (ln_{a} {c}) {MAX})"));
                    return (c, at.clone());
                }
                return (t, at.clone());
            }
            "to_str" => {
                let t = format!("(str_of_int {})", targs[0].0);
                self.push_type_facts(assume, &TypeRef::Str, &t);
                self.push_fact(assume, format!("(and (<= 1 (ln_Str {t})) (<= (ln_Str {t}) 20))"));
                return (t, TypeRef::Str);
            }
            "from_byte" => {
                let b = &targs[0].0;
                if !spec {
                    self.vc("byte in range 0..256", e.span, assume, format!("(and (<= 0 {b}) (<= {b} 255))"));
                }
                return (format!("(mk_Str (store ((as const (Array Int Int)) 0) 0 {b}) 1)"), TypeRef::Str);
            }
            "substr" => {
                let (st, lo, hi) = (&targs[0].0, &targs[1].0, &targs[2].0);
                if !spec {
                    self.vc("substring bounds", e.span, assume, format!("(and (<= 0 {lo}) (<= {lo} {hi}) (<= {hi} (ln_Str {st})))"));
                }
                return (format!("(str_sub {st} {lo} {hi})"), TypeRef::Str);
            }
            "len" => {
                let elem = match self.ctx.base(&targs[0].1) {
                    TypeRef::Array(e) => *e,
                    _ => TypeRef::Int,
                };
                let a = self.arr_name(&elem);
                return (format!("(ln_{a} {})", targs[0].0), TypeRef::Int);
            }
            "array" => {
                let (n, _) = &targs[0];
                let (v, et) = &targs[1];
                if !spec {
                    self.vc("array length is non-negative", e.span, assume, format!("(>= {n} 0)"));
                }
                let a = self.arr_name(et);
                let t = format!("(mk_{a} ((as const (Array Int {})) {v}) {n})", self.ctx.sort(et));
                return (t, TypeRef::Array(Box::new(et.clone())));
            }
            _ => {}
        }
        if let Some(&(en, vi)) = self.ctx.variants.get(name) {
            let v = &en.variants[vi];
            let ename = en.name.clone();
            if !spec {
                let a_snap = assume.clone();
                for ((t, _), (ft, a)) in targs.iter().zip(v.fields.iter().zip(args)) {
                    self.check_refinement(ft, t, format!("argument of `{name}` satisfies its type"), a.span, &a_snap);
                }
            }
            let t = if targs.is_empty() {
                format!("V_{name}")
            } else {
                format!("(V_{name} {})", targs.iter().map(|x| x.0.as_str()).collect::<Vec<_>>().join(" "))
            };
            return (t, TypeRef::Named(ename));
        }
        let f = match self.ctx.fns.get(name) {
            Some(&f) => f,
            None => return ("0".into(), TypeRef::Int),
        };
        let mut cenv = Env::new();
        for (p, (t, _)) in f.params.iter().zip(&targs) {
            if !p.ty.is_cap() {
                cenv.insert(p.name.clone(), (t.clone(), p.ty.clone()));
            }
        }
        let recursive = self.ctx.groups.contains_key(name);
        if f.kind == FnKind::Spec && f.opaque {
            return self.opaque_app(name, f, &targs, cenv, assume);
        }
        // Definitions are unfolded inside specifications.
        if spec && !recursive && (f.kind == FnKind::Spec || !self.in_assert) {
            if let Some(body) = f.expr_body() {
                let mut scratch = Vec::new();
                let (t, _) = self.eval(body, &cenv, &mut scratch, true);
                return (t, f.ret.clone());
            }
        }
        // Safety obligations belong to executable calls; inside specifications
        // calls are mathematical and their facts are only assumed.
        if !spec {
            let a_snap = assume.clone();
            for (p, (t, _)) in f.params.iter().zip(&targs) {
                if !p.ty.is_cap() {
                    self.check_refinement(&p.ty, t, format!("argument `{}` of `{name}` satisfies its type", p.name), e.span, &a_snap);
                }
            }
            for r in &f.requires {
                let mut scratch = Vec::new();
                let g = self.eval(r, &cenv, &mut scratch, true).0;
                self.vc(format!("precondition of `{name}`"), e.span, assume, g);
            }
            // termination: the measure decreases at every call within the recursion group
            if let (Some((grp, m)), Some(d)) = (self.cur_measure.clone(), f.decreases.as_ref()) {
                if self.ctx.groups.get(name) == Some(&grp) {
                    let mut scratch = Vec::new();
                    let (callee, mty) = self.eval(d, &cenv, &mut scratch, true);
                    let callee = self.measure(callee, &mty);
                    let mut a = assume.clone();
                    a.extend(scratch);
                    self.vc(
                        format!("termination: `decreases` of `{name}` gets smaller"),
                        e.span,
                        &a,
                        format!("(and (<= 0 {m}) (< {callee} {m}))"),
                    );
                }
            }
        }
        // a recursive spec is an SMT function (defined in `rec_defs`); while
        // verifying its group, each call must decrease the measure
        if f.kind == FnKind::Spec && self.ctx.rec_specs.contains(name) {
            if let (true, Some((grp, m)), Some(d)) = (spec, self.cur_measure.clone(), f.decreases.as_ref()) {
                if self.ctx.groups.get(name) == Some(&grp) {
                    let mut scratch = Vec::new();
                    let (callee, mty) = self.eval(d, &cenv, &mut scratch, true);
                    let callee = self.measure(callee, &mty);
                    let mut a = assume.clone();
                    a.extend(scratch);
                    self.vc(
                        format!("termination: `decreases` of `{name}` gets smaller"),
                        e.span,
                        &a,
                        format!("(and (<= 0 {m}) (< {callee} {m}))"),
                    );
                }
            }
            // A string argument is passed as the representative of its
            // contents (`str_canon`), so equal strings give equal results:
            // `==` on Str compares contents, not the SMT representation.
            // (A parameter of a recursive definition is already a
            // representative: callers pass one.)
            let args: Vec<String> = targs
                .iter()
                .map(|(x, t)| {
                    let param = x.starts_with("a$") && x[2..].chars().all(|c| c.is_ascii_digit());
                    if self.ctx.base(t) == TypeRef::Str && !param {
                        format!("(str_canon {x})")
                    } else {
                        x.clone()
                    }
                })
                .collect();
            let t = if args.is_empty() { sf_name(name) } else { format!("({} {})", sf_name(name), args.join(" ")) };
            return (t, f.ret.clone());
        }
        // `inout` arguments: the callee leaves an unknown value of the
        // parameter's type, described only by the postcondition.
        for (p, a) in f.params.iter().zip(args) {
            if let (true, ExprKind::Inout(x)) = (p.inout, &a.kind) {
                let entry = cenv.get(&p.name).cloned().unwrap();
                let c = self.fresh_const(x, &p.ty);
                self.push_type_facts(assume, &p.ty, &c);
                cenv.insert(old_key(&p.name), entry);
                cenv.insert(p.name.clone(), (c.clone(), p.ty.clone()));
                self.pending.push((x.clone(), c));
            }
        }
        // A function without `Io` and `inout` parameters is deterministic, so
        // every call with the same arguments has the same result: it is the
        // application of one SMT function. This lets a specification (even
        // under a quantifier) speak about the result of an executed call,
        // e.g. `out[j] == f(xs[j])` where `f` calls an ordinary function.
        //
        // Only specification calls use it: an executed call to an ordinary
        // function from a specification arises where an expression
        // function's definition is unfolded (a function literal's body).
        let pure_app = spec
            && f.kind == FnKind::Function
            && f.ret != TypeRef::Unit
            && !f.params.is_empty()
            && f.params.iter().all(|p| !p.ty.is_cap() && !p.ty.is_chan() && !p.inout && !matches!(p.ty, TypeRef::Unit));
        let app = if pure_app {
            let fa = format!("|fa_{name}|");
            let sorts: Vec<String> = f.params.iter().map(|p| self.ctx.sort(&p.ty)).collect();
            let decl = format!("(declare-fun {fa} ({}) {})\n", sorts.join(" "), self.ctx.sort(&f.ret));
            self.fapps.entry(fa.clone()).or_insert(decl);
            let args: Vec<String> = f
                .params
                .iter()
                .zip(&targs)
                .map(|(p, (x, _))| if self.ctx.base(&p.ty) == TypeRef::Str { format!("(str_canon {x})") } else { x.clone() })
                .collect();
            Some(format!("({fa} {})", args.join(" ")))
        } else {
            None
        };
        let (r, r_id) = if f.ret == TypeRef::Unit {
            ("0".to_string(), None)
        } else if let (true, Some(app)) = (spec, &app) {
            self.push_type_facts(assume, &f.ret, app);
            cenv.insert("result".into(), (app.clone(), f.ret.clone()));
            (app.clone(), None)
        } else {
            let (r, rid) = self.fresh_const_with_id(&format!("{name}_result"), &f.ret);
            self.push_type_facts(assume, &f.ret, &r);
            cenv.insert("result".into(), (r.clone(), f.ret.clone()));
            (r, Some(rid))
        };
        // In specifications the precondition was not checked, so the
        // postcondition is only assumed where the precondition holds.
        let pre = if spec && !f.requires.is_empty() {
            let mut scratch = Vec::new();
            let gs: Vec<String> = f.requires.iter().map(|r| self.eval(r, &cenv, &mut scratch, true).0).collect();
            assume.extend(scratch);
            Some(format!("(and true {})", gs.join(" ")))
        } else {
            None
        };
        for en in &f.ensures {
            let mut scratch = Vec::new();
            let fact = self.eval(en, &cenv, &mut scratch, true).0;
            assume.extend(scratch);
            match &pre {
                Some(p) => self.push_fact(assume, format!("(=> {p} {fact})")),
                None => self.push_fact(assume, fact),
            }
        }
        if f.ret == TypeRef::Unit {
            return (r, TypeRef::Unit);
        }
        // a call to an expression function also yields its definition
        if let Some(body) = f.expr_body().filter(|_| !recursive) {
            let mut scratch = Vec::new();
            let (t, _) = self.eval(body, &cenv, &mut scratch, true);
            assume.extend(scratch);
            if let Some(rid) = r_id {
                self.push_def(assume, rid, format!("(= {r} {t})"));
            } else {
                self.push_fact(assume, format!("(= {r} {t})"));
            }
        }
        (r, f.ret.clone())
    }

    fn apply_pending(&mut self, st: &mut State) {
        for (x, c) in std::mem::take(&mut self.pending) {
            if let Some(slot) = st.env.get_mut(&x) {
                slot.0 = c;
            }
        }
    }

    fn bind(&mut self, st: &mut State, name: &str, ty: &TypeRef, term: String) {
        let (c, cid) = self.fresh_const_with_id(name, ty);
        self.push_def(&mut st.assume, cid, format!("(= {c} {term})"));
        st.env.insert(name.to_string(), (c, ty.clone()));
    }

    fn check_ensures(&mut self, f: &FnDecl, st: &State, result: Option<String>, span: Span) {
        let mut env = st.env.clone();
        if let Some(r) = &result {
            env.insert("result".into(), (r.clone(), f.ret.clone()));
            self.check_refinement(&f.ret, r, "return value satisfies its type".into(), span, &st.assume);
        }
        for en in &f.ensures {
            self.spec_wf_vc(en, &env, &st.assume);
            let mut a = st.assume.clone();
            let g = self.eval(en, &env, &mut a, true).0;
            self.vc("postcondition", en.span, &a, g);
        }
        if let Some(step) = self.ctx.steps.get(f.name.as_str()) {
            self.refinement(f, st, step);
        }
    }

    /// Structural equality of two values of type t, as `==` in a
    /// specification: arrays by length and elements (not beyond the
    /// length), structs field by field, strings by their characters.
    fn value_eq(&mut self, a: &str, b: &str, t: &TypeRef, depth: usize) -> String {
        match self.ctx.base(t) {
            TypeRef::F64 => format!("(fp.eq {a} {b})"),
            TypeRef::Str => format!("(= (str_canon {a}) (str_canon {b}))"),
            TypeRef::Array(e) => {
                let an = self.arr_name(&e);
                let i = format!("i$eq{depth}");
                let inner = self.value_eq(&format!("(select (dat_{an} {a}) {i})"), &format!("(select (dat_{an} {b}) {i})"), &e, depth + 1);
                format!("(and (= (ln_{an} {a}) (ln_{an} {b})) (forall (({i} Int)) (=> (and (<= 0 {i}) (< {i} (ln_{an} {a}))) {inner})))")
            }
            TypeRef::Named(n) if self.ctx.structs.contains_key(n.as_str()) => {
                let st = self.ctx.structs[n.as_str()];
                let sn = self.ctx.smt_type(&st.name).to_string();
                let parts: Vec<String> = st
                    .fields
                    .iter()
                    .map(|(f, ft)| self.value_eq(&format!("({sn}__{f} {a})"), &format!("({sn}__{f} {b})"), ft, depth))
                    .collect();
                if parts.is_empty() {
                    "true".into()
                } else {
                    format!("(and {})", parts.join(" "))
                }
            }
            _ => format!("(= {a} {b})"),
        }
    }

    /// The obligation of an actor's action (roadmap V8, ADR 0040): run the
    /// protocol's action on the view of the entry state; the view of the
    /// end state `st` must be the state it leaves. The protocol's action is
    /// run as written (its body, not a contract), from the facts of this
    /// path, so each of its own paths gives one obligation per state
    /// variable.
    fn refinement(&mut self, f: &FnDecl, st: &State, step: &Step) {
        let act = step.action;
        let span = f.span;
        let ex = |kind: ExprKind| Expr { kind, span };
        let nvars = self.ctx.fns.get(step.view).map(|v| v.params.len()).unwrap_or(0);
        let vars: Vec<&Param> = f.params.iter().take(nvars).collect();
        let view_of = |old: bool| -> Expr {
            let args = vars
                .iter()
                .map(|p| {
                    let v = ex(ExprKind::Var(p.name.clone()));
                    if old {
                        ex(ExprKind::Call("old".into(), vec![v]))
                    } else {
                        v
                    }
                })
                .collect();
            ex(ExprKind::Call(step.view.to_string(), args))
        };
        let own: Vec<&Param> = f.params.iter().skip(nvars).collect();
        let pvars = act.params.len().saturating_sub(own.len());
        // the protocol's state variables start as the fields of the old view
        let mut a = st.assume.clone();
        let mut aenv = Env::new();
        for ap in act.params.iter().take(pvars) {
            let field = ex(ExprKind::Field(Box::new(view_of(true)), ap.name.clone()));
            let (t, _) = self.eval(&field, &st.env, &mut a, true);
            aenv.insert(ap.name.clone(), (t, ap.ty.clone()));
        }
        for (ap, p) in act.params.iter().skip(pvars).zip(&own) {
            let v = st.env.get(&old_key(&p.name)).or_else(|| st.env.get(&p.name)).cloned();
            if let Some(v) = v {
                aenv.insert(ap.name.clone(), v);
            }
        }
        let ends = self.exec(act, &act.body, vec![State { env: aenv, assume: a, returned: false }]);
        for end in ends {
            for ap in act.params.iter().take(pvars) {
                let Some(fin) = end.env.get(&ap.name).cloned() else { continue };
                let env = st.env.clone();
                let field = ex(ExprKind::Field(Box::new(view_of(false)), ap.name.clone()));
                let mut a = end.assume.clone();
                let (now, _) = self.eval(&field, &env, &mut a, true);
                let g = self.value_eq(&now, &fin.0, &ap.ty, 0);
                self.snapshot(st, f);
                self.vc(format!("the view's `{}` is what `{}.{}` makes it", ap.name, step.protocol, step.label), span, &a, g);
            }
        }
    }

    fn exec(&mut self, f: &FnDecl, stmts: &[Stmt], states: Vec<State>) -> Vec<State> {
        let mut states = states;
        for s in stmts {
            let mut next = Vec::new();
            for st in states {
                if st.returned {
                    next.push(st);
                    continue;
                }
                next.extend(self.stmt(f, s, st));
            }
            states = next;
        }
        states
    }

    /// Soundly merge the two live continuation states of an `if` when neither
    /// branch introduces quantified non-type facts or refinement/recursive decls.
    /// Avoids exponential path explosion across sequential `if` guards (e.g.
    /// `if bad { err(&c, ...); }` chains) while staying logically equivalent.
    #[allow(clippy::too_many_arguments)]
    fn try_merge_if(
        &mut self,
        c: &str,
        base_assume_len: usize,
        then_start: usize,
        else_start: usize,
        base_const_id: u32,
        base_decls_len: usize,
        base_env: &Env,
        then_out: &[State],
        else_out: &[State],
    ) -> Option<Vec<State>> {
        let mut live_t: Option<&State> = None;
        let mut live_e: Option<&State> = None;
        for s in then_out {
            if !s.returned {
                if live_t.is_some() {
                    return None;
                }
                live_t = Some(s);
            }
        }
        for s in else_out {
            if !s.returned {
                if live_e.is_some() {
                    return None;
                }
                live_e = Some(s);
            }
        }
        let (s1, s2) = (live_t?, live_e?);
        if s1.assume.len() < then_start || s2.assume.len() < else_start {
            return None;
        }
        // Conservative: skip if either branch declared constants whose pre-`base()`
        // type contains any refinement alias or recursive type.
        if self.decl_refines[base_decls_len..].iter().any(|&r| r) {
            return None;
        }
        let b1 = &s1.assume[then_start..];
        let b2 = &s2.assume[else_start..];
        let mut defined_ids: HashSet<u32> = HashSet::new();
        for &fid in b1.iter().chain(b2.iter()) {
            let fact = &self.facts[fid as usize];
            if let Some(lhs) = fact.def_lhs {
                if lhs < base_const_id {
                    return None;
                }
                defined_ids.insert(lhs);
            }
        }
        // Only universally inhabited built-in range facts on unconstrained fresh
        // constants may stay unguarded; alias predicates, recursive `wf_T`, enum
        // variant facts, and facts on defined constants are always guarded by `(=> c ...)`.
        // A range fact on an opaque application (`|op_f| x`) is not about a free constant:
        // `reveal` equates the application with the body for every later VC, so it stays guarded.
        let is_unguarded_fresh_type = |fact: &Fact| -> bool {
            fact.is_builtin_range
                && !fact.syms.is_empty()
                && !fact.text.contains("|op_")
                && fact.syms.iter().all(|id| *id >= base_const_id && !defined_ids.contains(id))
        };
        for &fid in b1.iter().chain(b2.iter()) {
            let fact = &self.facts[fid as usize];
            if fact.def_lhs.is_some() || is_unguarded_fresh_type(fact) {
                continue;
            }
            if fact.text.contains("(forall ") || fact.text.contains("(exists ") {
                return None;
            }
        }

        let mut sm = State { env: Env::new(), assume: s1.assume[..base_assume_len].to_vec(), returned: false };
        let guard_t = if c.len() > 24 || c.contains(' ') {
            let (cb, cb_id) = self.fresh_const_with_id("br", &TypeRef::Bool);
            self.push_def(&mut sm.assume, cb_id, format!("(= {cb} {c})"));
            cb
        } else {
            c.to_string()
        };
        let guard_e = format!("(not {guard_t})");

        for (branch, guard) in [(b1, &guard_t), (b2, &guard_e)] {
            for &fid in branch {
                let (keep_raw, text) = {
                    let fact = &self.facts[fid as usize];
                    if fact.def_lhs.is_some() || is_unguarded_fresh_type(fact) {
                        (true, String::new())
                    } else {
                        (false, fact.text.clone())
                    }
                };
                if keep_raw {
                    sm.assume.push(fid);
                } else {
                    self.push_fact(&mut sm.assume, format!("(=> {guard} {text})"));
                }
            }
        }

        let mut keys: Vec<&String> = base_env.keys().collect();
        keys.sort();
        for name in keys {
            let (_, ty) = &base_env[name];
            let t1 = s1.env.get(name).map(|x| x.0.as_str()).unwrap_or("");
            let t2 = s2.env.get(name).map(|x| x.0.as_str()).unwrap_or("");
            if t1 == t2 {
                sm.env.insert(name.clone(), (t1.to_string(), ty.clone()));
            } else {
                let (mvar, mid) = self.fresh_const_with_id(name, ty);
                self.push_def(&mut sm.assume, mid, format!("(= {mvar} (ite {guard_t} {t1} {t2}))"));
                sm.env.insert(name.clone(), (mvar, ty.clone()));
            }
        }

        let mut out: Vec<State> = then_out.iter().chain(else_out.iter()).filter(|s| s.returned).cloned().collect();
        out.push(sm);
        Some(out)
    }

    fn snapshot(&mut self, st: &State, f: &FnDecl) {
        let mut v = Vec::with_capacity(st.env.len());
        for p in &f.params {
            if let Some((c, t)) = st.env.get(&p.name) {
                v.push((p.name.clone(), c.clone(), t.clone()));
            }
        }
        let mut locals: Vec<(String, String, TypeRef)> = st
            .env
            .iter()
            .filter(|(k, _)| !f.params.iter().any(|p| &p.name == *k) && !k.starts_with('\''))
            .map(|(k, (c, t))| (k.clone(), c.clone(), t.clone()))
            .collect();
        locals.sort();
        v.extend(locals);
        self.cur_vars = Rc::new(v);
    }

    fn stmt(&mut self, f: &FnDecl, s: &Stmt, mut st: State) -> Vec<State> {
        self.snapshot(&st, f);
        match &s.kind {
            StmtKind::Let { name, ty, init, .. } => {
                let env = st.env.clone();
                let (t, ity) = self.eval(init, &env, &mut st.assume, false);
                let task = matches!(init.kind, ExprKind::Spawn(..));
                if task {
                    let fs = std::mem::take(&mut self.spawn_facts);
                    self.task_facts.insert(name.clone(), fs);
                }
                self.apply_pending(&mut st);
                let ty = ty.clone().unwrap_or(ity);
                if !task {
                    let a_snap = st.assume.clone();
                    self.check_refinement(&ty, &t, format!("`{name}` satisfies its type"), s.span, &a_snap);
                }
                self.bind(&mut st, name, &ty, t);
                vec![st]
            }
            StmtKind::Assign { name, value } => {
                let env = st.env.clone();
                let (t, _) = self.eval(value, &env, &mut st.assume, false);
                self.apply_pending(&mut st);
                let ty = st.env.get(name).map(|x| x.1.clone()).unwrap_or(TypeRef::Int);
                let a_snap = st.assume.clone();
                self.check_refinement(&ty, &t, format!("`{name}` satisfies its type"), s.span, &a_snap);
                self.bind(&mut st, name, &ty, t);
                vec![st]
            }
            StmtKind::AssignIndex { name, index, value } => {
                let env = st.env.clone();
                let (ti, _) = self.eval(index, &env, &mut st.assume, false);
                let (tv, _) = self.eval(value, &env, &mut st.assume, false);
                let (ta, ty) = st.env.get(name).cloned().unwrap();
                let elem = match self.ctx.base(&ty) {
                    TypeRef::Array(e) => *e,
                    _ => TypeRef::Int,
                };
                let a = self.arr_name(&elem);
                let a_snap = st.assume.clone();
                self.vc("array index in bounds", s.span, &a_snap, format!("(and (<= 0 {ti}) (< {ti} (ln_{a} {ta})))"));
                self.check_refinement(&elem, &tv, format!("element of `{name}` satisfies its type"), s.span, &a_snap);
                let nt = format!("(mk_{a} (store (dat_{a} {ta}) {ti} {tv}) (ln_{a} {ta}))");
                self.bind(&mut st, name, &ty, nt);
                vec![st]
            }
            StmtKind::AssignField { name, field, value } => {
                let env = st.env.clone();
                let (tv, _) = self.eval(value, &env, &mut st.assume, false);
                let (ts, ty) = st.env.get(name).cloned().unwrap();
                let sname = match self.ctx.base(&ty) {
                    TypeRef::Named(n) => n,
                    _ => String::new(),
                };
                let sd = self.ctx.structs[sname.as_str()];
                let sn = self.ctx.smt_type(&sname).to_string();
                let vals: Vec<String> =
                    sd.fields.iter().map(|(f, _)| if f == field { tv.clone() } else { format!("({sn}__{f} {ts})") }).collect();
                if let Some((_, ft)) = sd.fields.iter().find(|(f, _)| f == field) {
                    let a_snap = st.assume.clone();
                    self.check_refinement(ft, &tv, format!("field `{field}` satisfies its type"), s.span, &a_snap);
                }
                let (c, cid) = self.fresh_const_with_id(name, &ty);
                let text = format!("(= {c} (mk_{sn} {}))", vals.join(" "));
                // Only extract `sels` and `dat_syms` from the updated value `tv`, not
                // from the pass-through `(sname__f ts)` copies, so updating one field
                // does not pull in quantified element invariants of untouched fields.
                let (mut syms, sels, dat_syms) = extract_syms_and_sels(&tv, &self.is_const, true);
                let (ts_syms, _, _) = extract_syms_and_sels(&ts, &self.is_const, false);
                syms.push(cid);
                syms.extend(ts_syms);
                syms.sort_unstable();
                syms.dedup();
                let fid = self.facts.len() as FactId;
                self.facts.push(Fact {
                    text,
                    syms,
                    def_lhs: Some(cid),
                    is_type_fact: false,
                    is_sel_bound: false,
                    is_builtin_range: false,
                    forall_sels: Vec::new(),
                    gated_forall: false,
                    sels,
                    dat_syms,
                    imp: None,
                });
                st.assume.push(fid);
                st.env.insert(name.to_string(), (c, ty));
                vec![st]
            }
            StmtKind::If { cond, then_b, else_b } => {
                let env = st.env.clone();
                let (c, _) = self.eval(cond, &env, &mut st.assume, false);
                let base_assume_len = st.assume.len();
                let base_const_id = self.fresh + 1;
                let base_decls_len = self.decls.len();
                let base_env = st.env.clone();
                let mut ts = st.clone();
                self.push_fact(&mut ts.assume, c.clone());
                let then_start = ts.assume.len();
                let mut es = st;
                self.push_fact(&mut es.assume, format!("(not {c})"));
                let else_start = es.assume.len();
                let then_out = self.exec(f, then_b, vec![ts]);
                let else_out = self.exec(f, else_b, vec![es]);
                if let Some(merged) = self.try_merge_if(
                    &c,
                    base_assume_len,
                    then_start,
                    else_start,
                    base_const_id,
                    base_decls_len,
                    &base_env,
                    &then_out,
                    &else_out,
                ) {
                    return merged;
                }
                let mut out = then_out;
                out.extend(else_out);
                out
            }
            StmtKind::Match { scrut, arms } => {
                let env = st.env.clone();
                let (ts, ty) = self.eval(scrut, &env, &mut st.assume, false);
                let en = match self.ctx.base(&ty) {
                    TypeRef::Named(n) => Some(self.ctx.enums[n.as_str()]),
                    _ => None, // a match on Bool
                };
                let mut out = Vec::new();
                let mut prior = Vec::new();
                for (pat, body) in arms {
                    let (cond, env2) = self.bind_pattern(en, pat, &ts, &st.env, &prior);
                    let mut arm = st.clone();
                    self.push_fact(&mut arm.assume, cond.clone());
                    // bind pattern variables to constants for readable
                    // counterexamples; a name an earlier match left in scope
                    // is bound anew (the arm reads this match's value)
                    if let Pattern::Variant { binds, .. } = pat {
                        for k in binds {
                            if let Some((t, bty)) = env2.get(k) {
                                self.bind(&mut arm, k, bty, t.clone());
                            }
                        }
                    }
                    prior.push(cond);
                    out.extend(self.exec(f, body, vec![arm]));
                }
                out
            }
            StmtKind::While { cond, invariants, decreases, body } => {
                for inv in invariants {
                    let mut a = st.assume.clone();
                    let g = self.eval(inv, &st.env, &mut a, true).0;
                    self.vc("loop invariant on entry", inv.span, &a, g);
                }
                let mut modified = Vec::new();
                assigned_vars(body, &mut modified);
                let mut h = st.clone();
                for v in modified {
                    if let Some((_, ty)) = h.env.get(&v).cloned() {
                        let c = self.fresh_const(&v, &ty);
                        self.push_type_facts(&mut h.assume, &ty, &c);
                        h.env.insert(v, (c, ty));
                    }
                }
                for inv in invariants {
                    self.spec_wf_vc(inv, &h.env, &h.assume);
                    let mut a = Vec::new();
                    let t = self.eval(inv, &h.env, &mut a, true).0;
                    h.assume.extend(a);
                    self.push_fact(&mut h.assume, t);
                }
                let env = h.env.clone();
                let (c, _) = self.eval(cond, &env, &mut h.assume, false);
                let mut b = h.clone();
                self.push_fact(&mut b.assume, c.clone());
                let decreases = &decreases.as_ref().filter(|d| !is_diverging(d)).cloned();
                let d0 = decreases.as_ref().map(|d| {
                    let mut scratch = Vec::new();
                    let t = self.eval(d, &b.env, &mut scratch, true).0;
                    (t, d.span)
                });
                self.snapshot(&b, f);
                if let Some((t, sp)) = &d0 {
                    self.vc("loop measure (decreases) is non-negative", *sp, &b.assume, format!("(>= {t} 0)"));
                }
                let mut out = Vec::new();
                for end in self.exec(f, body, vec![b]) {
                    if end.returned {
                        out.push(end);
                        continue;
                    }
                    self.snapshot(&end, f);
                    for inv in invariants {
                        let mut a = end.assume.clone();
                        let g = self.eval(inv, &end.env, &mut a, true).0;
                        self.vc("loop invariant preserved", inv.span, &a, g);
                    }
                    if let (Some(d), Some((t0, _))) = (decreases, &d0) {
                        let mut scratch = Vec::new();
                        let t1 = self.eval(d, &end.env, &mut scratch, true).0;
                        self.vc("loop measure (decreases) strictly decreases", d.span, &end.assume, format!("(< {t1} {t0})"));
                    }
                }
                self.push_fact(&mut h.assume, format!("(not {c})"));
                out.push(h);
                out
            }
            StmtKind::Return(v) => {
                let r = v.as_ref().map(|e| {
                    let env = st.env.clone();
                    self.eval(e, &env, &mut st.assume, false).0
                });
                self.check_ensures(f, &st, r, s.span);
                st.returned = true;
                vec![st]
            }
            StmtKind::Reveal(n) => {
                let d = decl_name(n).to_string();
                self.revealed.insert(d.clone());
                let (now, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.opaque_apps).into_iter().partition(|a| a.0 == d);
                self.opaque_apps = later;
                for a in &now {
                    self.reveal_app(a, &mut st.assume);
                }
                vec![st]
            }
            StmtKind::Assert(e) => {
                self.spec_wf_vc(e, &st.env, &st.assume);
                let mut a = st.assume.clone();
                self.in_assert = true;
                let g = self.eval(e, &st.env, &mut a, true).0;
                self.in_assert = false;
                self.vc("assertion", e.span, &a, g.clone());
                st.assume = a;
                self.push_fact(&mut st.assume, g);
                vec![st]
            }
            StmtKind::Expr(e) => {
                let env = st.env.clone();
                self.eval(e, &env, &mut st.assume, false);
                // a task started without a handle: nothing is ever known of
                // what it ensures (roadmap C3)
                self.spawn_facts.clear();
                self.apply_pending(&mut st);
                vec![st]
            }
            // Tasks run pure functions on values moved to them, so running
            // them in parallel gives the results of running them in order
            // (ADR 0031): the block is verified as sequential code.
            StmtKind::Scope { body, .. } => self.exec(f, body, vec![st]),
            StmtKind::Cancel(_) => vec![st],
            // Any arm may be the one that runs. Values sent by an arm come
            // from pure code that uses no channel or task (only tasks send,
            // and compiler/check rejects the rest), so evaluating them in
            // the arm is the same as evaluating them all before waiting.
            StmtKind::Select { arms, after } => {
                if let Some(a) = after {
                    let env = st.env.clone();
                    let (ms, _) = self.eval(&a.ms, &env, &mut st.assume, false);
                    self.vc("waiting time is not negative", a.ms.span, &st.assume, format!("(>= {ms} 0)"));
                    self.apply_pending(&mut st);
                }
                let mut out = Vec::new();
                for (h, body) in arms {
                    let mut seq = vec![h.clone()];
                    seq.extend(body.iter().cloned());
                    out.extend(self.exec(f, &seq, vec![st.clone()]));
                }
                if let Some(a) = after {
                    out.extend(self.exec(f, &a.body, vec![st]));
                }
                out
            }
        }
    }
}

fn assigned_vars(stmts: &[Stmt], out: &mut Vec<String>) {
    for s in stmts {
        match &s.kind {
            StmtKind::Assign { name, value } => {
                if !out.contains(name) {
                    out.push(name.clone())
                }
                inout_args(value, out);
            }
            StmtKind::AssignIndex { name, .. } | StmtKind::AssignField { name, .. } => {
                if !out.contains(name) {
                    out.push(name.clone())
                }
            }
            StmtKind::If { then_b, else_b, .. } => {
                assigned_vars(then_b, out);
                assigned_vars(else_b, out);
            }
            StmtKind::While { body, .. } | StmtKind::Scope { body, .. } => assigned_vars(body, out),
            StmtKind::Let { init: e, .. } | StmtKind::Expr(e) => inout_args(e, out),
            StmtKind::Match { arms, .. } => arms.iter().for_each(|(_, b)| assigned_vars(b, out)),
            StmtKind::Select { arms, after } => {
                for (h, b) in arms {
                    assigned_vars(std::slice::from_ref(h), out);
                    assigned_vars(b, out);
                }
                if let Some(a) = after {
                    assigned_vars(&a.body, out);
                }
            }
            _ => {}
        }
    }
}

/// Variables a statement-level call changes through `&x`.
fn inout_args(e: &Expr, out: &mut Vec<String>) {
    if let ExprKind::Call(_, args) = &e.kind {
        for a in args {
            if let ExprKind::Inout(n) = &a.kind {
                if !out.contains(n) {
                    out.push(n.clone())
                }
            }
        }
    }
}

/// Environment key of the entry value of an `inout` parameter, for `old(p)`.
fn old_key(p: &str) -> String {
    format!("'old {p}")
}

/// Initial state for a function: parameters are fresh constants constrained by
/// their types and the preconditions.
fn entry_state(g: &mut Gen, f: &FnDecl) -> (State, Vec<(String, String, TypeRef)>) {
    let mut st = State { env: Env::new(), assume: Vec::new(), returned: false };
    let mut params = Vec::new();
    for p in &f.params {
        if p.ty.is_cap() {
            continue;
        }
        let c = g.fresh_const(&p.name, &p.ty);
        g.push_type_facts(&mut st.assume, &p.ty, &c);
        st.env.insert(p.name.clone(), (c.clone(), p.ty.clone()));
        if p.inout {
            st.env.insert(old_key(&p.name), (c.clone(), p.ty.clone()));
        }
        params.push((p.name.clone(), c, p.ty.clone()));
    }
    for r in &f.requires {
        g.spec_wf_vc(r, &st.env, &st.assume);
        let mut a = Vec::new();
        let t = g.eval(r, &st.env, &mut a, true).0;
        st.assume.extend(a);
        g.push_fact(&mut st.assume, t);
    }
    (st, params)
}

/// Persistent Z3 worker process owned by a single verification thread.
/// Uses `(reset)` between functions so no state leaks across proofs.
struct Z3Worker {
    child: Child,
    stdin: Option<BufWriter<ChildStdin>>,
    stdout: BufReader<ChildStdout>,
}

impl Z3Worker {
    fn spawn() -> Result<Self, String> {
        let mut child = Command::new(z3_path())
            .arg("-in")
            .arg("-smt2")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot run z3 ({}): {e}", z3_path()))?;
        let stdin = BufWriter::new(child.stdin.take().unwrap());
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Ok(Z3Worker { child, stdin: Some(stdin), stdout })
    }

    fn send_and_read_until(&mut self, script: &str, sentinel: &str) -> Result<String, String> {
        self.exchange(script, sentinel).map_err(|e| format!("{e}{}", self.crash_info()))
    }

    /// How z3 ended, for an error message: its exit status and the start of
    /// what it wrote to stderr (a crash would otherwise read only as "broken
    /// pipe" or "exited unexpectedly").
    fn crash_info(&mut self) -> String {
        drop(self.stdin.take());
        let status = match self.child.try_wait() {
            Ok(Some(st)) => st.to_string(),
            _ => {
                let _ = self.child.kill();
                self.child.wait().map(|st| st.to_string()).unwrap_or_default()
            }
        };
        let mut err = String::new();
        if let Some(mut e) = self.child.stderr.take() {
            let _ = std::io::Read::read_to_string(&mut e, &mut err);
        }
        let err: String = err.trim().chars().take(300).collect();
        format!(" (z3 {status}{}{err})", if err.is_empty() { "" } else { ": " })
    }

    fn exchange(&mut self, script: &str, sentinel: &str) -> Result<String, String> {
        let stdin = self.stdin.as_mut().ok_or_else(|| "z3 stdin closed".to_string())?;
        stdin.write_all(to_smt_symbols(script).as_bytes()).map_err(|e| e.to_string())?;
        stdin.write_all(b"(echo \"").map_err(|e| e.to_string())?;
        stdin.write_all(sentinel.as_bytes()).map_err(|e| e.to_string())?;
        stdin.write_all(b"\")\n").map_err(|e| e.to_string())?;
        stdin.flush().map_err(|e| e.to_string())?;

        let mut out = String::new();
        let mut line = String::new();
        loop {
            line.clear();
            let n = self.stdout.read_line(&mut line).map_err(|e| e.to_string())?;
            if n == 0 {
                return Err("z3 exited unexpectedly".to_string());
            }
            if line.trim().trim_matches('"') == sentinel {
                break;
            }
            out.push_str(&line);
        }
        Ok(from_smt_symbols(&out))
    }
}

/// Names of generic instances (`std/core.Option<[Int]>`,
/// `Result<Str,E>`) contain `[`, `]` and `,`, which SMT-LIB does not allow
/// in a simple symbol: z3 rejects the declaration and every obligation that
/// mentions the type fails. They are spelled `$L`, `$R` and `$C` on the way
/// to the solver and restored in its answers (elsewhere `$` is only
/// followed by digits, as in `k$0`).
fn to_smt_symbols(script: &str) -> std::borrow::Cow<'_, str> {
    if !script.contains(['[', ']', ',']) {
        return std::borrow::Cow::Borrowed(script);
    }
    std::borrow::Cow::Owned(script.replace('[', "$L").replace(']', "$R").replace(',', "$C"))
}

fn from_smt_symbols(out: &str) -> String {
    if !out.contains('$') {
        return out.to_string();
    }
    out.replace("$L", "[").replace("$R", "]").replace("$C", ",")
}

impl Drop for Z3Worker {
    fn drop(&mut self) {
        drop(self.stdin.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn z3_pool() -> &'static std::sync::Mutex<Vec<(String, Z3Worker)>> {
    static POOL: std::sync::OnceLock<std::sync::Mutex<Vec<(String, Z3Worker)>>> = std::sync::OnceLock::new();
    POOL.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

fn take_pooled_worker() -> Option<Z3Worker> {
    let want = z3_path();
    let mut pool = z3_pool().lock().ok()?;
    let pos = pool.iter().position(|(p, _)| *p == want)?;
    Some(pool.swap_remove(pos).1)
}

fn return_pooled_worker(w: Z3Worker) {
    let cap = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    let path = z3_path();
    if let Ok(mut pool) = z3_pool().lock() {
        if pool.len() < cap {
            pool.push((path, w));
        }
    }
}

pub fn shutdown_workers() {
    if let Ok(mut pool) = z3_pool().lock() {
        pool.clear();
    }
}

fn run_solver(script: &str) -> Result<String, String> {
    let mut child = Command::new(z3_path())
        .arg("-in")
        .arg("-smt2")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run z3 ({}): {e}", z3_path()))?;
    child.stdin.take().unwrap().write_all(to_smt_symbols(script).as_bytes()).map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    Ok(from_smt_symbols(&String::from_utf8_lossy(&out.stdout)))
}

#[derive(Debug, Clone)]
pub enum Sx {
    A(String),
    L(Vec<Sx>),
}

fn tokenize(s: &str) -> Vec<String> {
    let mut toks = Vec::new();
    let mut cur = String::new();
    let mut in_bar = false;
    for ch in s.chars() {
        if in_bar {
            cur.push(ch);
            if ch == '|' {
                in_bar = false;
            }
            continue;
        }
        match ch {
            '(' | ')' => {
                if !cur.is_empty() {
                    toks.push(std::mem::take(&mut cur));
                }
                toks.push(ch.to_string());
            }
            c if c.is_whitespace() => {
                if !cur.is_empty() {
                    toks.push(std::mem::take(&mut cur));
                }
            }
            '|' => {
                in_bar = true;
                cur.push(ch);
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        toks.push(cur);
    }
    toks
}

fn parse_sx(toks: &[String], i: &mut usize) -> Sx {
    if *i >= toks.len() {
        return Sx::A(String::new());
    }
    if toks[*i] == "(" {
        *i += 1;
        let mut v = Vec::new();
        while *i < toks.len() && toks[*i] != ")" {
            v.push(parse_sx(toks, i));
        }
        *i += 1;
        Sx::L(v)
    } else {
        let a = toks[*i].clone();
        *i += 1;
        Sx::A(a)
    }
}

/// One SMT term, or None if the text is not exactly one term.
pub fn parse_term(s: &str) -> Option<Sx> {
    let toks = tokenize(s);
    if toks.is_empty() || toks.iter().filter(|t| *t == "(").count() != toks.iter().filter(|t| *t == ")").count() {
        return None;
    }
    let mut i = 0;
    let x = parse_sx(&toks, &mut i);
    (i == toks.len()).then_some(x)
}

/// Parse the output of `(get-value (t1 t2 ...))` into the value s-expressions, in order.
fn parse_values(s: &str) -> Vec<Sx> {
    let toks = tokenize(s);
    if toks.is_empty() || toks[0] != "(" {
        return Vec::new();
    }
    let mut i = 0;
    match parse_sx(&toks, &mut i) {
        Sx::L(items) => items
            .into_iter()
            .filter_map(|it| match it {
                Sx::L(mut pair) if pair.len() == 2 => Some(pair.remove(1)),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Render an SMT model value as Kei source syntax.
fn render(prog: &Program, v: &Sx, ty: &TypeRef) -> String {
    fn int_of(x: &Sx) -> Option<i128> {
        match x {
            Sx::A(a) => a.parse().ok(),
            Sx::L(v) if v.len() == 2 => match (&v[0], &v[1]) {
                (Sx::A(m), Sx::A(n)) if m == "-" => n.parse::<i128>().ok().map(|n| -n),
                _ => None,
            },
            _ => None,
        }
    }
    // Resolve `(let ((a!1 ...)) body)` that z3 sometimes emits.
    fn subst(x: &Sx, binds: &HashMap<String, Sx>) -> Sx {
        match x {
            Sx::A(a) => binds.get(a).cloned().unwrap_or_else(|| x.clone()),
            Sx::L(v) => Sx::L(v.iter().map(|y| subst(y, binds)).collect()),
        }
    }
    fn unlet(x: &Sx) -> Sx {
        if let Sx::L(v) = x {
            if v.len() == 3 {
                if let (Sx::A(k), Sx::L(bs)) = (&v[0], &v[1]) {
                    if k == "let" {
                        let mut m = HashMap::new();
                        for b in bs {
                            if let Sx::L(p) = b {
                                if let (Some(Sx::A(n)), Some(val)) = (p.first(), p.get(1)) {
                                    let val = subst(&unlet(val), &m);
                                    m.insert(n.clone(), val);
                                }
                            }
                        }
                        return subst(&unlet(&v[2]), &m);
                    }
                }
            }
            return Sx::L(v.iter().map(unlet).collect());
        }
        x.clone()
    }
    let v = unlet(v);
    match prog.base(ty) {
        TypeRef::Int => int_of(&v).map(|n| n.to_string()).unwrap_or_else(|| show(&v)),
        TypeRef::F64 => f64_of(&v).map(crate::ast::float_lit).unwrap_or_else(|| show(&v)),
        TypeRef::Bool => show(&v),
        TypeRef::Str => {
            // (mk_Str <array> len): print as a string literal
            if let Sx::L(items) = &v {
                if items.len() == 3 {
                    let len = int_of(&items[2]).unwrap_or(0);
                    let as_arr = Sx::L(vec![Sx::A("mk_Arr_int".into()), items[1].clone(), items[2].clone()]);
                    if (0..=64).contains(&len) {
                        let shown = render(prog, &as_arr, &TypeRef::Array(Box::new(TypeRef::Int)));
                        let bytes: Vec<u8> = shown
                            .trim_matches(|c| c == '[' || c == ']')
                            .split(", ")
                            .filter_map(|x| x.parse::<i64>().ok())
                            .map(|b| b as u8)
                            .collect();
                        if bytes.len() as i128 == len {
                            let mut lit = String::from("\"");
                            for b in bytes {
                                match b {
                                    b'"' => lit.push_str("\\\""),
                                    b'\\' => lit.push_str("\\\\"),
                                    b'\n' => lit.push_str("\\n"),
                                    b'\t' => lit.push_str("\\t"),
                                    32..=126 => lit.push(b as char),
                                    _ => lit.push_str(&format!("\\x{b:02x}")),
                                }
                            }
                            lit.push('"');
                            return lit;
                        }
                    }
                    return format!("<string of length {len}>");
                }
            }
            show(&v)
        }
        TypeRef::Array(elem) => {
            // (mk_Arr_x <array> len)
            if let Sx::L(items) = &v {
                if items.len() == 3 {
                    let len = int_of(&items[2]).unwrap_or(0);
                    let mut vals: HashMap<i128, Sx> = HashMap::new();
                    let mut default: Option<Sx> = None;
                    let mut cur = items[1].clone();
                    loop {
                        match cur {
                            Sx::L(ref s) if s.len() == 4 && matches!(&s[0], Sx::A(a) if a == "store") => {
                                if let Some(k) = int_of(&s[2]) {
                                    vals.entry(k).or_insert_with(|| s[3].clone());
                                }
                                cur = s[1].clone();
                            }
                            Sx::L(ref s) if s.len() == 2 => {
                                default = Some(s[1].clone());
                                break;
                            }
                            _ => break,
                        }
                    }
                    if (0..=64).contains(&len) {
                        let parts: Vec<String> = (0..len)
                            .map(|i| vals.get(&i).or(default.as_ref()).map(|x| render(prog, x, &elem)).unwrap_or_else(|| "?".into()))
                            .collect();
                        return format!("[{}]", parts.join(", "));
                    }
                    return format!("<array of length {len}>");
                }
            }
            show(&v)
        }
        TypeRef::Named(n) => {
            if let Some(s) = prog.find_struct(&n) {
                if let Sx::L(items) = &v {
                    let parts: Vec<String> =
                        s.fields.iter().zip(items.iter().skip(1)).map(|((f, ft), x)| format!("{f}: {}", render(prog, x, ft))).collect();
                    return format!("{n} {{ {} }}", parts.join(", "));
                }
                return format!("{n} {{}}");
            }
            if let Some(e) = prog.find_enum(&n) {
                let (head, rest): (String, Vec<Sx>) = match &v {
                    Sx::A(a) => (a.clone(), vec![]),
                    Sx::L(items) => match items.first() {
                        Some(Sx::A(a)) => (a.clone(), items[1..].to_vec()),
                        _ => (show(&v), vec![]),
                    },
                };
                let vname = head.trim_start_matches("V_").to_string();
                if let Some(var) = e.variants.iter().find(|x| x.name == vname) {
                    if var.fields.is_empty() {
                        return vname;
                    }
                    let parts: Vec<String> = var.fields.iter().zip(&rest).map(|(ft, x)| render(prog, x, ft)).collect();
                    return format!("{vname}({})", parts.join(", "));
                }
            }
            show(&v)
        }
        _ => show(&v),
    }
}

/// A Float64 value from a model: `(fp #b0 #b... #x...)` or `(_ +zero 11 53)`.
fn f64_of(x: &Sx) -> Option<f64> {
    fn bits(a: &str) -> Option<(u64, u32)> {
        if let Some(b) = a.strip_prefix("#b") {
            return Some((u64::from_str_radix(b, 2).ok()?, b.len() as u32));
        }
        let h = a.strip_prefix("#x")?;
        Some((u64::from_str_radix(h, 16).ok()?, h.len() as u32 * 4))
    }
    let Sx::L(v) = x else { return None };
    let atoms: Vec<&str> = v.iter().filter_map(|y| if let Sx::A(a) = y { Some(a.as_str()) } else { None }).collect();
    match atoms.as_slice() {
        ["fp", s, e, m] => {
            let (s, _) = bits(s)?;
            let (e, ew) = bits(e)?;
            let (m, mw) = bits(m)?;
            if ew != 11 || mw != 52 {
                return None;
            }
            Some(f64::from_bits((s << 63) | (e << 52) | m))
        }
        ["_", "+zero", ..] => Some(0.0),
        ["_", "-zero", ..] => Some(-0.0),
        _ => None,
    }
}

fn show(x: &Sx) -> String {
    match x {
        Sx::A(a) => a.clone(),
        Sx::L(v) => format!("({})", v.iter().map(show).collect::<Vec<_>>().join(" ")),
    }
}

/// Rough AST size estimate used for Longest-Processing-Time scheduling so the
/// largest functions start first on worker threads.
/// The size of a function: its statements, counted once each, and its
/// contracts. It orders and splits the work of proving functions.
fn fn_size(f: &FnDecl) -> usize {
    fn stmts_n(ss: &[Stmt]) -> usize {
        let mut n = 0;
        for s in ss {
            n += 1;
            match &s.kind {
                StmtKind::If { then_b, else_b, .. } => n += stmts_n(then_b) + stmts_n(else_b),
                StmtKind::While { body, .. } => n += stmts_n(body),
                StmtKind::Match { arms, .. } => n += arms.iter().map(|(_, b)| stmts_n(b)).sum::<usize>(),
                StmtKind::Select { arms, after } => {
                    n += arms.iter().map(|(_, b)| stmts_n(b)).sum::<usize>();
                    n += after.as_ref().map_or(0, |a| stmts_n(&a.body));
                }
                _ => {}
            }
        }
        n
    }
    stmts_n(&f.body) + f.requires.len() + f.ensures.len()
}

/// The expected cost of proving a function: it grows faster than its size,
/// as a statement adds facts to the obligations of all that follow.
fn fn_cost(f: &FnDecl) -> usize {
    let n = fn_size(f) + 2;
    n * n.isqrt()
}

fn fn_weight(f: &FnDecl) -> usize {
    fn stmts_w(ss: &[Stmt]) -> usize {
        let mut w = 0;
        for s in ss {
            w += 1;
            match &s.kind {
                StmtKind::If { then_b, else_b, .. } => w += 2 * (stmts_w(then_b) + stmts_w(else_b) + 1),
                StmtKind::While { body, .. } => w += 2 * stmts_w(body) + 2,
                StmtKind::Match { arms, .. } => w += 2 * arms.iter().map(|(_, b)| stmts_w(b) + 1).sum::<usize>(),
                StmtKind::Select { arms, after } => {
                    w += 2 * arms.iter().map(|(_, b)| stmts_w(b) + 2).sum::<usize>();
                    w += after.as_ref().map_or(0, |a| 2 * stmts_w(&a.body) + 2);
                }
                _ => {}
            }
        }
        w
    }
    stmts_w(&f.body) + f.requires.len() + f.ensures.len()
}

fn is_trivial_atom(goal: &str) -> bool {
    if goal == "true" || goal == "(>= 0 0)" || goal == "(<= 0 0)" {
        return true;
    }
    // `(>= K 0)` for a non-negative integer literal K
    if let Some(rest) = goal.strip_prefix("(>= ").and_then(|s| s.strip_suffix(" 0)")) {
        if !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()) {
            return true;
        }
    }
    false
}

/// Discharge trivially valid conjuncts of `vc.goal` using syntactic membership
/// in `vc.assume` plus forward Modus Ponens over top-level `(=> A B)` facts.
/// Sound: only drops conjuncts `g_i` with `vc.assume |= g_i`, so proving the
/// remaining conjunction (or `None` when empty) implies `vc.assume |= vc.goal`.
fn simplify_goal(g: &Gen, vc: &Vc) -> Option<String> {
    let mut goal_parts = Vec::new();
    split_top_and(&vc.goal, &mut goal_parts);
    if goal_parts.iter().all(|p| is_trivial_atom(p)) {
        return None;
    }
    let mut known: HashSet<&str> = HashSet::with_capacity(64);
    let mut imps: Vec<(FactId, (u32, u32, u32, u32))> = Vec::new();
    for &fid in &vc.assume {
        let fact = &g.facts[fid as usize];
        if fact.is_type_fact && !fact.forall_sels.is_empty() {
            continue;
        }
        known.insert(fact.text.as_str());
        if let Some(sp) = fact.imp {
            imps.push((fid, sp));
        }
    }
    // Quick check before Modus Ponens if all conjuncts are already directly known.
    if !goal_parts.iter().all(|p| is_trivial_atom(p) || known.contains(p)) && !imps.is_empty() {
        let mut fired = vec![false; imps.len()];
        let mut changed = true;
        let mut lhs_parts = Vec::new();
        let mut rhs_parts = Vec::new();
        while changed {
            changed = false;
            for (idx, &(fid, (a_s, a_e, b_s, b_e))) in imps.iter().enumerate() {
                if fired[idx] {
                    continue;
                }
                let text = g.facts[fid as usize].text.as_str();
                let a = &text[a_s as usize..a_e as usize];
                let ok = if known.contains(a) || is_trivial_atom(a) {
                    true
                } else {
                    lhs_parts.clear();
                    split_top_and(a, &mut lhs_parts);
                    lhs_parts.iter().all(|p| is_trivial_atom(p) || known.contains(p))
                };
                if ok {
                    fired[idx] = true;
                    let b = &text[b_s as usize..b_e as usize];
                    if known.insert(b) {
                        changed = true;
                    }
                    rhs_parts.clear();
                    split_top_and(b, &mut rhs_parts);
                    for p in &rhs_parts {
                        if known.insert(*p) {
                            changed = true;
                        }
                    }
                }
            }
        }
    }
    let rem: Vec<&str> = goal_parts.into_iter().filter(|p| !is_trivial_atom(p) && !known.contains(p)).collect();
    if rem.is_empty() {
        None
    } else if rem.len() == 1 {
        Some(rem[0].to_string())
    } else {
        Some(format!("(and {})", rem.join(" ")))
    }
}

/// Cone-of-influence pruning for a single VC.
///
/// Soundness: every returned fact is either in `vc.assume` or is a logical
/// consequence of a hoisted string literal's definition, so `pruned` is a
/// subset of (or weaker than) the full assumptions. By monotonicity of first-order
/// logic, `UNSAT(pruned /\ !goal) => UNSAT(full /\ !goal)`.
/// Any VC that does not return `unsat` under `pruned` is re-checked with the
/// full unpruned assumptions.
fn prune_vc(g: &Gen, vc: &Vc, goal: &str) -> (Vec<FactId>, Vec<u32>) {
    let (goal_syms, goal_sels, goal_dat_syms) = extract_syms_and_sels(goal, &g.is_const, true);
    let mut needed: Vec<bool> = vec![false; g.is_const.len()];
    for &id in &goal_syms {
        needed[id as usize] = true;
    }
    let mut dat_needed: Vec<bool> = vec![false; g.is_const.len()];
    for &id in &goal_dat_syms {
        dat_needed[id as usize] = true;
    }
    let mut needed_sels: HashSet<&str> = HashSet::new();
    for s in &goal_sels {
        needed_sels.insert(s.as_str());
    }

    let n = vc.assume.len();
    let mut keep = vec![false; n];
    let mut dat_prop_done = vec![false; n];
    let mut str_lit_len_kept = vec![false; g.str_lit_facts.len()];
    let mut str_lit_full_kept = vec![false; g.str_lit_facts.len()];

    // A defined variable `lhs` is constrained if any non-type-fact assertion
    // (such as an `if` guard or contract) constrains `lhs` or anything derived
    // from `lhs`. Constrained definitions must be followed bidirectionally so
    // e.g. `let w = f(); if w != ""` propagates back to `f_result`.
    let mut constrained = vec![false; g.is_const.len()];
    for &fid in vc.assume.iter().rev() {
        let fact = &g.facts[fid as usize];
        if fact.def_lhs.is_none() && !fact.is_type_fact {
            for &id in &fact.syms {
                constrained[id as usize] = true;
            }
        } else if let Some(lhs) = fact.def_lhs {
            if constrained[lhs as usize] {
                for &id in &fact.syms {
                    constrained[id as usize] = true;
                }
            }
        }
    }

    let mut changed = true;
    while changed {
        changed = false;
        for (idx, &fid) in vc.assume.iter().enumerate() {
            let fact = &g.facts[fid as usize];
            if fact.is_type_fact && (!fact.forall_sels.is_empty() || fact.is_sel_bound) {
                // Quantified element type invariants and built-in field/length bounds
                // never add new needed symbols or selectors; checked in a single pass
                // after the fixpoint converges.
                continue;
            }
            if keep[idx] {
                // Propagate `dat_needed` backwards across kept value definitions (`(= x@ID rhs)`)
                // when `x@ID` later becomes `dat_needed`.
                if !dat_prop_done[idx] {
                    if let Some(lhs) = fact.def_lhs {
                        if dat_needed[lhs as usize] && !fact.text.starts_with("(= (ln_") {
                            dat_prop_done[idx] = true;
                            for &id in &fact.syms {
                                if !dat_needed[id as usize] {
                                    dat_needed[id as usize] = true;
                                    changed = true;
                                }
                            }
                        }
                    }
                }
                continue;
            }
            if !fact.forall_sels.is_empty() {
                // Non-type-fact definitions gated on selectors (e.g. `str_cat`).
                let var_needed = match fact.def_lhs {
                    Some(lhs) => needed[lhs as usize] || (constrained[lhs as usize] && fact.syms.iter().any(|&id| needed[id as usize])),
                    None => fact.syms.iter().any(|&id| needed[id as usize]),
                };
                if var_needed && fact.forall_sels.iter().all(|s| needed_sels.contains(s.as_str())) {
                    keep[idx] = true;
                    if fact.def_lhs.is_some() {
                        for &id in &fact.syms {
                            if !needed[id as usize] {
                                needed[id as usize] = true;
                                changed = true;
                            }
                        }
                    }
                }
            } else if fact.gated_forall {
                // Keep non-type quantified facts with `dat_*` selectors when at least one
                // of their `dat_*` selectors is needed and a `dat_*`-referenced symbol is
                // `dat_needed` (so length-only chains like `len(p1.nodes) <= len(p2.nodes)`
                // do not drag in quantified invariants of dead intermediate states).
                let dat_hit = fact.sels.iter().filter(|s| s.starts_with("dat_")).any(|s| needed_sels.contains(s.as_str()));
                let sym_hit = if fact.dat_syms.is_empty() {
                    fact.syms.is_empty() || fact.syms.iter().any(|&id| needed[id as usize])
                } else {
                    fact.dat_syms.iter().any(|&id| dat_needed[id as usize])
                };
                if dat_hit && sym_hit {
                    keep[idx] = true;
                    for &id in &fact.syms {
                        if !needed[id as usize] {
                            needed[id as usize] = true;
                            changed = true;
                        }
                    }
                    for &id in &fact.dat_syms {
                        if !dat_needed[id as usize] {
                            dat_needed[id as usize] = true;
                            changed = true;
                        }
                    }
                    for s in &fact.sels {
                        if needed_sels.insert(s.as_str()) {
                            changed = true;
                        }
                    }
                }
            } else if let Some(lhs) = fact.def_lhs {
                if needed[lhs as usize] || (constrained[lhs as usize] && fact.syms.iter().any(|&id| needed[id as usize])) {
                    keep[idx] = true;
                    for &id in &fact.syms {
                        if !needed[id as usize] {
                            needed[id as usize] = true;
                            changed = true;
                        }
                    }
                    for &id in &fact.dat_syms {
                        if !dat_needed[id as usize] {
                            dat_needed[id as usize] = true;
                            changed = true;
                        }
                    }
                    if dat_needed[lhs as usize] && !fact.text.starts_with("(= (ln_") {
                        dat_prop_done[idx] = true;
                        for &id in &fact.syms {
                            if !dat_needed[id as usize] {
                                dat_needed[id as usize] = true;
                                changed = true;
                            }
                        }
                    }
                    for s in &fact.sels {
                        if needed_sels.insert(s.as_str()) {
                            changed = true;
                        }
                    }
                }
            } else if fact.syms.is_empty() || fact.syms.iter().any(|&id| needed[id as usize]) {
                keep[idx] = true;
                for &id in &fact.syms {
                    if !needed[id as usize] {
                        needed[id as usize] = true;
                        changed = true;
                    }
                }
                for &id in &fact.dat_syms {
                    if !dat_needed[id as usize] {
                        dat_needed[id as usize] = true;
                        changed = true;
                    }
                }
                for s in &fact.sels {
                    if needed_sels.insert(s.as_str()) {
                        changed = true;
                    }
                }
            }
        }
        // Attach hoisted long string literal facts when their constant is referenced.
        for (i, &(cid, _, _)) in g.str_lit_facts.iter().enumerate() {
            if needed[cid as usize] {
                if !str_lit_len_kept[i] {
                    str_lit_len_kept[i] = true;
                    needed_sels.insert("ln_Str");
                }
                if !str_lit_full_kept[i] && dat_needed[cid as usize] {
                    str_lit_full_kept[i] = true;
                }
            }
        }
    }

    // Single pass for built-in field/length bounds and quantified element type
    // invariants after fixpoint convergence.
    for (idx, &fid) in vc.assume.iter().enumerate() {
        let fact = &g.facts[fid as usize];
        if fact.is_sel_bound {
            if fact.syms.iter().any(|&id| needed[id as usize])
                && fact.sels.iter().all(|s| {
                    needed_sels.contains(s.as_str())
                        || s.strip_prefix("ln_").is_some_and(|rest| needed_sels.contains(format!("dat_{rest}").as_str()))
                })
            {
                keep[idx] = true;
            }
        } else if fact.is_type_fact
            && !fact.forall_sels.is_empty()
            && fact.syms.iter().any(|&id| dat_needed[id as usize])
            && fact.forall_sels.iter().all(|s| needed_sels.contains(s.as_str()))
        {
            keep[idx] = true;
        }
    }

    let mut out = Vec::new();
    // Put hoisted string literal facts first so consecutive VCs share them at the bottom of the prefix stack.
    for (i, &(_, len_fid, full_fid)) in g.str_lit_facts.iter().enumerate() {
        if str_lit_full_kept[i] {
            out.push(full_fid);
        } else if str_lit_len_kept[i] {
            out.push(len_fid);
        }
    }
    for (idx, &fid) in vc.assume.iter().enumerate() {
        if keep[idx] {
            out.push(fid);
        }
    }
    // Deduplicate while preserving order.
    let mut seen: HashSet<FactId> = HashSet::with_capacity(out.len());
    out.retain(|fid| seen.insert(*fid));

    let mut used_ids: Vec<u32> = goal_syms;
    for &fid in &out {
        used_ids.extend_from_slice(&g.facts[fid as usize].syms);
    }
    used_ids.sort_unstable();
    used_ids.dedup();
    (out, used_ids)
}

/// Stability measurement (roadmap V1): a nonzero seed sets Z3's random seeds
/// and reorders each query's facts, so a run sees the same problems in a
/// different form. Set only by [`verify_perturbed`].
static PERTURB: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Solver time per function in a perturbed run.
static SOLVER_TIMES: std::sync::Mutex<Vec<(String, f64)>> = std::sync::Mutex::new(Vec::new());

fn perturb_seed() -> u64 {
    PERTURB.load(std::sync::atomic::Ordering::Relaxed)
}

fn perturb_options(seed: u64) -> String {
    if seed == 0 {
        return String::new();
    }
    let s = seed % 1_000_000_007;
    format!("(set-option :smt.random_seed {s})\n(set-option :sat.random_seed {s})\n")
}

/// A fixed pseudo-random key for reordering facts under a seed: `x + 1`
/// times a multiplier chosen by the seed, modulo the prime 2^31 - 1, which
/// orders the ids below 2^31 - 2 differently for each multiplier. Plain
/// integer arithmetic, so that compiler/verify computes the same keys.
fn mix(seed: u64, x: u64) -> u64 {
    if seed == 0 || x >= 2_147_483_646 {
        return x;
    }
    let m = 1 + (seed % 1_000_000_007) * 2_654_435_761 % 2_147_483_646;
    (x + 1) * m % 2_147_483_647
}

/// Verify without the cache under perturbation `seed` (nonzero), returning
/// the outcome and the solver time of each function in seconds.
/// With compiler/verify (ADR 0068), each function is a request of its own
/// to a `keifront --serve` process given the seed, and its time is that of
/// the request.
pub fn verify_perturbed(src: &Source, timeout_ms: u64, seed: u64) -> (Outcome, Vec<(String, f64)>) {
    PERTURB.store(seed, std::sync::atomic::Ordering::Relaxed);
    SOLVER_TIMES.lock().unwrap().clear();
    let out = if kei_verifier() {
        verify_kei(std::slice::from_ref(src), timeout_ms, false).remove(0)
    } else {
        verify_rust(src.prog, timeout_ms, false)
    };
    PERTURB.store(0, std::sync::atomic::Ordering::Relaxed);
    let times = std::mem::take(&mut *SOLVER_TIMES.lock().unwrap());
    (out, times)
}

/// A program to verify and where it came from: compiler/verify, which proves
/// it (ADR 0068), loads it again from `path`; `files` is the loader's file
/// table, which diagnostics point into.
#[derive(Clone, Copy)]
pub struct Source<'a> {
    pub path: &'a str,
    pub prog: &'a Program,
    pub files: &'a [String],
}

pub fn verify(src: &Source, timeout_ms: u64) -> Outcome {
    verify_with(src, timeout_ms, true)
}

/// Verify multiple packages in one unified LPT-scheduled work queue so all CPU
/// cores stay busy without per-package tail-latency barriers. Each package's
/// `Outcome` is returned in the exact input order; cache semantics (including
/// `KEI_NO_CACHE=1`) are identical to calling `verify` on each package.
pub fn verify_many(srcs: &[Source], timeout_ms: u64) -> Vec<Outcome> {
    if kei_verifier() {
        return verify_kei(srcs, timeout_ms, true);
    }
    if srcs.len() <= 1 {
        return srcs.iter().map(|s| verify_with(s, timeout_ms, true)).collect();
    }
    let progs: Vec<&Program> = srcs.iter().map(|s| s.prog).collect();
    let t_start = std::time::Instant::now();
    let trace = std::env::var("KEI_TRACE").is_ok();
    let only: Vec<String> = std::env::var("KEI_ONLY").map(|v| v.split(',').map(|x| x.to_string()).collect()).unwrap_or_default();
    let ctxs: Vec<ProgCtx> = progs.iter().map(|p| ProgCtx::new(p)).collect();
    let per_pkg_fns: Vec<Vec<&FnDecl>> = progs
        .iter()
        .zip(&ctxs)
        .map(|(prog, ctx)| {
            prog.fns
                .iter()
                .filter(|f| !matches!(f.kind, FnKind::Spec | FnKind::Extern) || ctx.rec_specs.contains(&f.name))
                .filter(|f| only.is_empty() || only.iter().any(|o| f.name == *o || f.name.ends_with(&format!(".{o}"))))
                .collect()
        })
        .collect();
    let total_fns: usize = per_pkg_fns.iter().map(Vec::len).sum();
    let cache_info = if total_fns == 0 { None } else { crate::vcache::cache_dir().zip(crate::vcache::z3_version()) };

    let results: Vec<Vec<std::sync::Mutex<Option<OneResult>>>> =
        per_pkg_fns.iter().map(|fns| fns.iter().map(|_| std::sync::Mutex::new(None)).collect()).collect();
    let mut todo: Vec<(usize, usize, Option<String>)> = Vec::with_capacity(total_fns);
    // When the verification cache is enabled, identical functions appearing across
    // multiple packages share one proof job (matching sequential cold-cache hits);
    // when `KEI_NO_CACHE=1`, `cache_info` is `None` and every job runs fresh in Z3.
    let mut key_waiters: HashMap<String, Vec<(usize, usize)>> = HashMap::new();
    let mut cache_hits = 0usize;
    for (pi, (ctx, fns)) in ctxs.iter().zip(&per_pkg_fns).enumerate() {
        for (fi, f) in fns.iter().enumerate() {
            let kind = report_kind(f.kind);
            if let Some((ref dir, ref z3_ver)) = cache_info {
                let key = crate::vcache::fn_cache_key(ctx, f, z3_ver, timeout_ms);
                if let Some(obligations) = crate::vcache::lookup(dir, &key, kind) {
                    cache_hits += 1;
                    *results[pi][fi].lock().unwrap() = Some(Ok((
                        FnReport { name: f.name.clone(), kind, status: Status::Proved, obligations, proved: obligations, lean: 0 },
                        Vec::new(),
                    )));
                    continue;
                }
                if let Some(waiters) = key_waiters.get_mut(&key) {
                    waiters.push((pi, fi));
                    continue;
                }
                key_waiters.insert(key.clone(), Vec::new());
                todo.push((pi, fi, Some(key)));
            } else {
                todo.push((pi, fi, None));
            }
        }
    }

    if !todo.is_empty() {
        todo.sort_by(|&(pa, fa, _), &(pb, fb, _)| {
            fn_weight(per_pkg_fns[pb][fb]).cmp(&fn_weight(per_pkg_fns[pa][fa])).then_with(|| pa.cmp(&pb)).then_with(|| fa.cmp(&fb))
        });
        let next = std::sync::atomic::AtomicUsize::new(0);
        let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).min(todo.len());
        let cache_dir = cache_info.as_ref().map(|(d, _)| d.as_path());
        std::thread::scope(|sc| {
            for _ in 0..workers {
                sc.spawn(|| {
                    let mut z3: Option<Z3Worker> = take_pooled_worker();
                    loop {
                        let pos = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if pos >= todo.len() {
                            break;
                        }
                        let (pi, fi, ref key) = todo[pos];
                        let r = verify_probe_retry(&ctxs[pi], per_pkg_fns[pi][fi], timeout_ms, &mut z3, Probe::None);
                        if let (Some(dir), Some(k), Ok((ref rep, ref ds))) = (cache_dir, key.as_deref(), &r) {
                            if rep.status == Status::Proved && ds.is_empty() {
                                crate::vcache::store(dir, k, rep.kind, rep.obligations);
                                if let Some(waiters) = key_waiters.get(k) {
                                    for &(wpi, wfi) in waiters {
                                        let wf = per_pkg_fns[wpi][wfi];
                                        *results[wpi][wfi].lock().unwrap() = Some(Ok((
                                            FnReport {
                                                name: wf.name.clone(),
                                                kind: report_kind(wf.kind),
                                                status: Status::Proved,
                                                obligations: rep.obligations,
                                                proved: rep.obligations,
                                                lean: 0,
                                            },
                                            Vec::new(),
                                        )));
                                    }
                                }
                            } else if let Some(waiters) = key_waiters.get(k) {
                                // Non-proved functions run fresh per package for exact spans/diags.
                                for &(wpi, wfi) in waiters {
                                    let wr = verify_probe_retry(&ctxs[wpi], per_pkg_fns[wpi][wfi], timeout_ms, &mut z3, Probe::None);
                                    *results[wpi][wfi].lock().unwrap() = Some(wr);
                                }
                            }
                        } else if let Some(k) = key.as_deref() {
                            if let Some(waiters) = key_waiters.get(k) {
                                for &(wpi, wfi) in waiters {
                                    let wr = verify_probe_retry(&ctxs[wpi], per_pkg_fns[wpi][wfi], timeout_ms, &mut z3, Probe::None);
                                    *results[wpi][wfi].lock().unwrap() = Some(wr);
                                }
                            }
                        }
                        *results[pi][fi].lock().unwrap() = Some(r);
                    }
                    if let Some(w) = z3 {
                        return_pooled_worker(w);
                    }
                });
            }
        });
    }
    if trace {
        eprintln!(
            "trace verify_many: {}/{} cached, {} solved across {} packages in {:?}",
            cache_hits,
            total_fns,
            todo.len(),
            progs.len(),
            t_start.elapsed()
        );
    }
    results
        .into_iter()
        .enumerate()
        .map(|(pi, pkg_res)| {
            let mut reports = Vec::new();
            let mut diags = Vec::new();
            let mut solver_error = false;
            for (fi, r) in pkg_res.into_iter().enumerate() {
                match r.into_inner().unwrap().expect("every function was verified") {
                    Ok((rep, ds)) => {
                        reports.push(rep);
                        diags.extend(ds);
                    }
                    Err(d) => {
                        let kind = report_kind(per_pkg_fns[pi][fi].kind);
                        reports.push(FnReport {
                            name: per_pkg_fns[pi][fi].name.clone(),
                            kind,
                            status: Status::Unknown,
                            obligations: 0,
                            proved: 0,
                            lean: 0,
                        });
                        if !solver_error {
                            diags.push(d);
                            solver_error = true;
                        }
                    }
                }
            }
            Outcome { reports, diags }
        })
        .collect()
}

/// Like [`verify`], but never reads or writes the verification cache: every
/// function is proved by Z3 in this run. `kei cert` uses this so a certificate
/// never rests on files outside the build.
pub fn verify_fresh(src: &Source, timeout_ms: u64) -> Outcome {
    verify_with(src, timeout_ms, false)
}

fn verify_with(src: &Source, timeout_ms: u64, use_cache: bool) -> Outcome {
    if !kei_verifier() {
        return verify_rust(src.prog, timeout_ms, use_cache);
    }
    verify_kei(&[*src], timeout_ms, use_cache).pop().expect("one outcome")
}

/// Verify packages with compiler/verify (ADR 0068). The functions the cache
/// has not proved are split, per package, into one list per core; one
/// keifront process proves each list, as many at once as there are cores,
/// heaviest lists first, all packages together.
fn verify_kei(srcs: &[Source], timeout_ms: u64, use_cache: bool) -> Vec<Outcome> {
    if !crate::front::rust_cli() {
        return verify_by_front(srcs, timeout_ms, use_cache);
    }
    let t_start = std::time::Instant::now();
    let trace = std::env::var("KEI_TRACE").is_ok();
    let ctxs: Vec<ProgCtx> = srcs.iter().map(|s| ProgCtx::new(s.prog)).collect();
    let fnss: Vec<Vec<&FnDecl>> = srcs.iter().zip(&ctxs).map(|(s, c)| fns_to_verify(c, s.prog)).collect();
    let total: usize = fnss.iter().map(Vec::len).sum();
    let cache_info = if total == 0 || !use_cache { None } else { crate::vcache::cache_dir().zip(crate::vcache::z3_version()) };
    let mut results: Vec<Vec<Option<OneResult>>> = fnss.iter().map(|fns| fns.iter().map(|_| None).collect()).collect();
    let mut keys: Vec<Vec<Option<String>>> = fnss.iter().map(|fns| fns.iter().map(|_| None).collect()).collect();
    let mut todo: Vec<Vec<usize>> = vec![Vec::new(); srcs.len()];
    for (pi, fns) in fnss.iter().enumerate() {
        for (i, f) in fns.iter().enumerate() {
            let kind = report_kind(f.kind);
            if let Some((ref dir, ref z3_ver)) = cache_info {
                let key = crate::vcache::fn_cache_key(&ctxs[pi], f, z3_ver, timeout_ms);
                if let Some(obligations) = crate::vcache::lookup(dir, &key, kind) {
                    results[pi][i] = Some(Ok((
                        FnReport { name: f.name.clone(), kind, status: Status::Proved, obligations, proved: obligations, lean: 0 },
                        Vec::new(),
                    )));
                    continue;
                }
                keys[pi][i] = Some(key);
            }
            todo[pi].push(i);
        }
    }
    let solving: usize = todo.iter().map(Vec::len).sum();
    // a function that several packages share (a dependency of each) is
    // proved once: functions with the same cache key (the function and all
    // it depends on) get the same verdict; only a clean proof is shared, a
    // failure is proved again where it is reported
    let z3_ver = if solving > 1 { crate::vcache::z3_version() } else { None };
    let mut first: HashMap<String, (usize, usize)> = HashMap::new();
    let mut dups: Vec<(usize, usize, usize, usize)> = Vec::new();
    if let Some(v) = &z3_ver {
        // the largest packages first, so that a shared function is proved
        // in the package that has most of them: fewer packages are loaded
        let mut order: Vec<usize> = (0..srcs.len()).collect();
        order.sort_by_key(|&pi| (std::cmp::Reverse(todo[pi].len()), pi));
        for pi in order {
            let is = &mut todo[pi];
            is.retain(|&i| {
                let key = keys[pi][i].clone().unwrap_or_else(|| crate::vcache::fn_cache_key(&ctxs[pi], fnss[pi][i], v, timeout_ms));
                match first.get(&key) {
                    Some(&(qi, j)) => {
                        dups.push((pi, i, qi, j));
                        false
                    }
                    None => {
                        first.insert(key, (pi, i));
                        true
                    }
                }
            });
        }
    }
    // a solver that cannot be started is reported by src/verify.rs
    if solving > 0 && Z3Worker::spawn().is_ok() {
        kei_round(srcs, &fnss, &todo, timeout_ms, &mut results);
        let mut again: Vec<Vec<usize>> = vec![Vec::new(); srcs.len()];
        for &(pi, i, qi, j) in &dups {
            match &results[qi][j] {
                Some(Ok((rep, ds))) if rep.status == Status::Proved && ds.is_empty() => {
                    let rep = FnReport { name: fnss[pi][i].name.clone(), ..rep.clone() };
                    results[pi][i] = Some(Ok((rep, Vec::new())));
                }
                _ => again[pi].push(i),
            }
        }
        if again.iter().any(|is| !is.is_empty()) {
            kei_round(srcs, &fnss, &again, timeout_ms, &mut results);
        }
    }
    // what compiler/verify did not answer, src/verify.rs proves
    let mut by_rust = 0;
    let mut z3: Option<Z3Worker> = None;
    for pi in 0..srcs.len() {
        for i in 0..fnss[pi].len() {
            if results[pi][i].is_none() {
                z3 = z3.or_else(take_pooled_worker);
                results[pi][i] = Some(verify_probe_retry(&ctxs[pi], fnss[pi][i], timeout_ms, &mut z3, Probe::None));
                by_rust += 1;
            }
        }
    }
    if let Some(w) = z3 {
        return_pooled_worker(w);
    }
    if let Some((dir, _)) = &cache_info {
        for (pi, rs) in results.iter().enumerate() {
            for (i, r) in rs.iter().enumerate() {
                if let (Some(k), Some(Ok((rep, ds)))) = (&keys[pi][i], r) {
                    if rep.status == Status::Proved && ds.is_empty() {
                        crate::vcache::store(dir, k, rep.kind, rep.obligations);
                    }
                }
            }
        }
    }
    if trace {
        eprintln!(
            "trace verify: {}/{total} cached, {} shared, {} by compiler/verify, {by_rust} by src/verify.rs, {} packages in {:?}",
            total - solving,
            dups.len(),
            solving.saturating_sub(dups.len() + by_rust),
            srcs.len(),
            t_start.elapsed()
        );
    }
    results
        .into_iter()
        .enumerate()
        .map(|(pi, rs)| outcome(&fnss[pi], rs.into_iter().map(|r| r.expect("every function was verified")).collect()))
        .collect()
}

/// Verify packages with `keifront --cli prove` (compiler/cli/prover.kei,
/// ADR 0071), which consults the cache, shares the proofs of functions
/// several packages have and runs the proofs on every core. A function it
/// gives no answer for (its solver died twice) is proved here.
fn verify_by_front(srcs: &[Source], timeout_ms: u64, use_cache: bool) -> Vec<Outcome> {
    let t_start = std::time::Instant::now();
    let ctxs: Vec<ProgCtx> = srcs.iter().map(|s| ProgCtx::new(s.prog)).collect();
    let fnss: Vec<Vec<&FnDecl>> = srcs.iter().zip(&ctxs).map(|(s, c)| fns_to_verify(c, s.prog)).collect();
    let total: usize = fnss.iter().map(Vec::len).sum();
    let mut got: Vec<HashMap<String, OneResult>> = srcs.iter().map(|_| HashMap::new()).collect();
    // a solver that cannot be started is reported below
    if total > 0 && Z3Worker::spawn().is_ok() {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let mut args: Vec<String> = vec!["prove".into(), "--timeout".into(), timeout_ms.to_string(), "--jobs".into(), cores.to_string()];
        if let Some(fp) = crate::vcache::verifier_fingerprint() {
            args.extend(["--salt".to_string(), env!("CARGO_PKG_VERSION").to_string(), fp.to_string()]);
        }
        if !use_cache {
            args.push("--fresh".into());
        }
        args.extend(srcs.iter().map(|s| s.path.to_string()));
        match crate::front::kei_cli_output(&args) {
            Ok(out) => {
                let mut pi = None;
                let mut section = String::new();
                let mut flush = |pi: Option<usize>, section: &mut String| {
                    if let Some(p) = pi.filter(|&p| p < srcs.len()) {
                        got[p] = read_verdicts(section, srcs[p].files, &fnss[p]);
                    }
                    section.clear();
                };
                for line in out.lines() {
                    if line.starts_with("(package ") {
                        flush(pi, &mut section);
                        pi = Some(pi.map_or(0, |p| p + 1));
                    } else {
                        section.push_str(line);
                        section.push('\n');
                    }
                }
                flush(pi, &mut section);
            }
            Err(e) => {
                if std::env::var("KEI_TRACE").is_ok() {
                    eprintln!("trace verify: keifront --cli prove failed: {e}");
                }
            }
        }
    }
    rust_rest(srcs, &ctxs, &fnss, got, timeout_ms, t_start)
}

/// The outcome of `src` from the verdicts of keifront (`kei __verify-rest`,
/// roadmap R6d4): a function without one is proved here.
pub fn verify_answered(src: &Source, verdicts: &str, timeout_ms: u64) -> Outcome {
    let t_start = std::time::Instant::now();
    let ctxs = vec![ProgCtx::new(src.prog)];
    let fnss = vec![fns_to_verify(&ctxs[0], src.prog)];
    let got = vec![read_verdicts(verdicts, src.files, &fnss[0])];
    rust_rest(std::slice::from_ref(src), &ctxs, &fnss, got, timeout_ms, t_start).pop().expect("one outcome")
}

/// The outcomes, from the results of compiler/verify `got`; what it did
/// not answer, src/verify.rs proves.
fn rust_rest(
    srcs: &[Source],
    ctxs: &[ProgCtx],
    fnss: &[Vec<&FnDecl>],
    mut got: Vec<HashMap<String, OneResult>>,
    timeout_ms: u64,
    t_start: std::time::Instant,
) -> Vec<Outcome> {
    let total: usize = fnss.iter().map(Vec::len).sum();
    let mut by_rust = 0;
    let mut z3: Option<Z3Worker> = None;
    let mut outs = Vec::new();
    for pi in 0..srcs.len() {
        let mut rs = Vec::new();
        for f in &fnss[pi] {
            match got[pi].remove(&f.name) {
                Some(r) => rs.push(r),
                None => {
                    z3 = z3.or_else(take_pooled_worker);
                    rs.push(verify_probe_retry(&ctxs[pi], f, timeout_ms, &mut z3, Probe::None));
                    by_rust += 1;
                }
            }
        }
        outs.push(outcome(&fnss[pi], rs));
    }
    if let Some(w) = z3 {
        return_pooled_worker(w);
    }
    if std::env::var("KEI_TRACE").is_ok() {
        eprintln!(
            "trace verify: {total} functions, {} by compiler/verify, {by_rust} by src/verify.rs, {} packages in {:?}",
            total - by_rust,
            srcs.len(),
            t_start.elapsed()
        );
    }
    outs
}

/// One round of compiler/verify on the functions `todo` of each package,
/// filling their results: per package, the lists are every n-th function,
/// which spreads the heavy ones (neighbours in a program tend to be alike);
/// the weight of a list orders the jobs.
fn kei_round(srcs: &[Source], fnss: &[Vec<&FnDecl>], todo: &[Vec<usize>], timeout_ms: u64, results: &mut [Vec<Option<OneResult>>]) {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    // per package, the functions in batches, largest first: a large one
    // alone, small ones together up to a share of the package's cost, so
    // that the batches keep every core busy to the end
    let mut jobs: Vec<(usize, Vec<usize>, usize)> = Vec::new();
    for (pi, idx) in todo.iter().enumerate() {
        let mut by_cost: Vec<(usize, usize)> = idx.iter().map(|&i| (fn_cost(fnss[pi][i]), i)).collect();
        by_cost.sort_by_key(|&(w, i)| (std::cmp::Reverse(w), i));
        let total: usize = by_cost.iter().map(|&(w, _)| w).sum();
        let cap = (total / (cores * 8)).max(1);
        // a perturbed run times each function: one to a request
        let most = if perturb_seed() != 0 { 1 } else { 16 };
        let mut batch: (Vec<usize>, usize) = (Vec::new(), 0);
        for (w, i) in by_cost {
            if !batch.0.is_empty() && (batch.1 + w > cap || batch.0.len() == most) {
                jobs.push((pi, std::mem::take(&mut batch.0), batch.1));
                batch.1 = 0;
            }
            batch.0.push(i);
            batch.1 += w;
        }
        if !batch.0.is_empty() {
            jobs.push((pi, batch.0, batch.1));
        }
    }
    // the packages one after another, heaviest first, so that a process
    // loads a package once and serves it to the end; within a package the
    // batches, heaviest first
    let mut pkg_cost = vec![0; srcs.len()];
    for j in &jobs {
        pkg_cost[j.0] += j.2;
    }
    jobs.sort_by_key(|j| (std::cmp::Reverse(pkg_cost[j.0]), j.0, std::cmp::Reverse(j.2)));
    let got = run_kei_jobs(srcs, fnss, &jobs, timeout_ms, cores);
    // a function whose solver gave no answer at all (z3 died) is proved
    // once more; if it dies again, src/verify.rs reports it (K0303, with
    // what z3 said), not as an obligation it could not decide
    let died = |got: &[HashMap<String, OneResult>]| -> Vec<Vec<usize>> {
        (0..srcs.len())
            .map(|pi| {
                todo[pi]
                    .iter()
                    .copied()
                    .filter(|&i| matches!(got[pi].get(&fnss[pi][i].name), Some(Ok((_, ds))) if ds.iter().any(|d| d.message.ends_with("(solver: no answer)"))))
                    .collect()
            })
            .collect()
    };
    let mut got = got;
    let again: Vec<(usize, Vec<usize>, usize)> =
        died(&got).into_iter().enumerate().filter(|(_, is)| !is.is_empty()).map(|(pi, is)| (pi, is, 0)).collect();
    if !again.is_empty() {
        for (pi, m) in run_kei_jobs(srcs, fnss, &again, timeout_ms, cores).into_iter().enumerate() {
            got[pi].extend(m);
        }
    }
    for (pi, is) in died(&got).into_iter().enumerate() {
        for i in is {
            got[pi].remove(&fnss[pi][i].name);
        }
    }
    for (pi, m) in got.iter_mut().enumerate() {
        for &i in &todo[pi] {
            results[pi][i] = m.remove(&fnss[pi][i].name);
        }
    }
}

/// The keifront processes a stability run has finished with: the package
/// path, the time limit, the process.
static IDLE_SERVERS: std::sync::Mutex<Vec<(String, u64, crate::front::FrontServer)>> = std::sync::Mutex::new(Vec::new());

/// A process a stability run left for the package at `path` with the same
/// time limit, perturbed now with `seed`.
fn idle_server(path: &str, timeout_ms: u64, seed: u64) -> Option<crate::front::FrontServer> {
    if seed == 0 {
        return None;
    }
    let mut idle = IDLE_SERVERS.lock().unwrap();
    let k = idle.iter().position(|(p, t, _)| p == path && *t == timeout_ms)?;
    let (_, _, mut s) = idle.swap_remove(k);
    drop(idle);
    s.set_seed(seed).ok()?;
    Some(s)
}

/// Run the jobs (package, functions, weight) in that order on `cores`
/// threads. Each thread keeps a keifront process for each package it has
/// worked on (`keifront --serve`), which loads the program once and keeps
/// its solver running; the results of each package by function name. A
/// job whose process fails gives no results, and the process is replaced.
fn run_kei_jobs(
    srcs: &[Source],
    fnss: &[Vec<&FnDecl>],
    jobs: &[(usize, Vec<usize>, usize)],
    timeout_ms: u64,
    cores: usize,
) -> Vec<HashMap<String, OneResult>> {
    let got: Vec<std::sync::Mutex<HashMap<String, OneResult>>> = srcs.iter().map(|_| std::sync::Mutex::new(HashMap::new())).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let trace = std::env::var("KEI_TRACE").is_ok();
    std::thread::scope(|sc| {
        for _ in 0..cores.min(jobs.len()) {
            sc.spawn(|| {
                let mut servers: HashMap<usize, crate::front::FrontServer> = HashMap::new();
                let seed = perturb_seed();
                loop {
                    let j = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some((pi, is, _)) = jobs.get(j) else { break };
                    let fs: Vec<&FnDecl> = is.iter().map(|&i| fnss[*pi][i]).collect();
                    let names: Vec<String> = fs.iter().map(|f| f.name.clone()).collect();
                    let server = match servers.entry(*pi) {
                        std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                        std::collections::hash_map::Entry::Vacant(e) => {
                            match idle_server(srcs[*pi].path, timeout_ms, seed)
                                .map_or_else(|| crate::front::FrontServer::start(srcs[*pi].path, timeout_ms, seed), Ok)
                            {
                                Ok(s) => e.insert(s),
                                Err(err) => {
                                    if trace {
                                        eprintln!("trace verify: compiler/verify failed on {}: {err}", srcs[*pi].path);
                                    }
                                    continue;
                                }
                            }
                        }
                    };
                    let t0 = std::time::Instant::now();
                    match server.prove(&names) {
                        Ok(out) => {
                            if seed != 0 {
                                let t = t0.elapsed().as_secs_f64();
                                SOLVER_TIMES.lock().unwrap().extend(names.iter().map(|n| (n.clone(), t)));
                            }
                            got[*pi].lock().unwrap().extend(read_verdicts(&out, srcs[*pi].files, &fs))
                        }
                        Err(err) => {
                            if trace {
                                eprintln!("trace verify: compiler/verify failed on {}: {err}", srcs[*pi].path);
                            }
                            servers.remove(pi);
                        }
                    }
                }
                // the runs of a stability measurement use the same
                // processes, which have loaded the program already
                if seed != 0 {
                    let mut idle = IDLE_SERVERS.lock().unwrap();
                    idle.extend(servers.into_iter().map(|(pi, s)| (srcs[pi].path.to_string(), timeout_ms, s)));
                }
            });
        }
    });
    got.into_iter().map(|m| m.into_inner().unwrap()).collect()
}

/// The functions `kei verify` proves: all but specification and extern
/// functions, except recursive `spec fn`s (their definitions must be
/// well-founded); with KEI_ONLY=a,b only the functions whose names end with
/// one of these (a development aid).
fn fns_to_verify<'a>(ctx: &ProgCtx, prog: &'a Program) -> Vec<&'a FnDecl> {
    let only: Vec<String> = std::env::var("KEI_ONLY").map(|v| v.split(',').map(|x| x.to_string()).collect()).unwrap_or_default();
    prog.fns
        .iter()
        .filter(|f| !matches!(f.kind, FnKind::Spec | FnKind::Extern) || ctx.rec_specs.contains(&f.name))
        .filter(|f| only.is_empty() || only.iter().any(|o| f.name == *o || f.name.ends_with(&format!(".{o}"))))
        .collect()
}

/// The outcome of the results of `fns`, in their order.
fn outcome(fns: &[&FnDecl], results: Vec<OneResult>) -> Outcome {
    let mut reports = Vec::new();
    let mut diags = Vec::new();
    let mut solver_error = false;
    for (i, r) in results.into_iter().enumerate() {
        match r {
            Ok((rep, ds)) => {
                reports.push(rep);
                diags.extend(ds);
            }
            Err(d) => {
                // The solver could not be run for this function: it is not proved.
                // Report it as unknown so nothing downstream mistakes it for proved
                // (for example `kei build` erasing runtime checks), and show the
                // solver error once.
                let kind = report_kind(fns[i].kind);
                reports.push(FnReport { name: fns[i].name.clone(), kind, status: Status::Unknown, obligations: 0, proved: 0, lean: 0 });
                if !solver_error {
                    diags.push(d);
                    solver_error = true;
                }
            }
        }
    }
    Outcome { reports, diags }
}

/// Whether `kei verify` proves with compiler/verify (roadmap R2e, ADR
/// 0068): always, except with `KEI_RUST_VERIFY=1`, or with `KEI_DUMP_SMT`,
/// which prints the scripts as src/verify.rs sends them (the same ones).
pub fn kei_verifier() -> bool {
    std::env::var("KEI_RUST_VERIFY").map_or(true, |v| v != "1") && std::env::var("KEI_DUMP_SMT").is_err()
}

/// The results in `out`, the verdicts and diagnostics of compiler/verify
/// (`kei __vcs --verdicts`), by function name; `files` is the file table
/// the diagnostics point into.
fn read_verdicts(out: &str, files: &[String], fns: &[&FnDecl]) -> HashMap<String, OneResult> {
    let decl: HashMap<&str, &FnDecl> = fns.iter().map(|f| (f.name.as_str(), *f)).collect();
    // longest first: a file whose path begins with another's
    let mut by_len: Vec<(usize, &String)> = files.iter().enumerate().collect();
    by_len.sort_by_key(|(_, f)| std::cmp::Reverse(f.len()));
    let mut res: HashMap<String, OneResult> = HashMap::new();
    let mut cur: Option<(FnReport, Vec<Diag>)> = None;
    let finish = |cur: &mut Option<(FnReport, Vec<Diag>)>, res: &mut HashMap<String, OneResult>| {
        if let Some((rep, ds)) = cur.take() {
            res.insert(rep.name.clone(), Ok((rep, ds)));
        }
    };
    for line in out.lines() {
        let Some(body) = line.strip_prefix('(').and_then(|l| l.strip_suffix(')')) else { continue };
        let (tag, rest) = body.split_once(' ').unwrap_or((body, ""));
        match tag {
            "verdict" => {
                finish(&mut cur, &mut res);
                // NAME KIND STATUS PROVED TOTAL: the name may hold spaces
                let parts: Vec<&str> = rest.rsplitn(5, ' ').collect();
                let [total, proved, status, _, name] = parts[..] else { continue };
                let Some(f) = decl.get(name) else { continue };
                let status = match status {
                    "proved" => Status::Proved,
                    "failed" => Status::Failed,
                    _ => Status::Unknown,
                };
                let (Ok(obligations), Ok(proved)) = (total.parse(), proved.parse()) else { continue };
                cur = Some((FnReport { name: name.to_string(), kind: report_kind(f.kind), status, obligations, proved, lean: 0 }, vec![]));
            }
            "diag" => {
                let Some((_, ds)) = cur.as_mut() else { continue };
                let mut it = rest.splitn(3, ' ');
                let (Some(code), Some(sev), Some(tail)) = (it.next(), it.next(), it.next()) else { continue };
                // FILE LINE:COL MESSAGE, FILE one of the loaded files
                let (file, tail) = by_len
                    .iter()
                    .find_map(|(id, f)| tail.strip_prefix(f.as_str()).and_then(|t| t.strip_prefix(' ')).map(|t| (*id, t)))
                    .unwrap_or((0, tail.strip_prefix(' ').unwrap_or(tail)));
                let (pos, msg) = tail.split_once(' ').unwrap_or((tail, ""));
                let (l, c) = pos.split_once(':').unwrap_or(("0", "0"));
                let span = Span { line: l.parse().unwrap_or(0), col: c.parse().unwrap_or(0), file: file as u16 };
                let code = match code {
                    "K0301" => "K0301",
                    _ => "K0302",
                };
                let mut d = Diag::error(code, span, msg);
                d.severity = if sev == "warning" { "warning" } else { "error" };
                if code == "K0301" {
                    d.counterexample = Some(vec![]);
                    d.inputs = Some(vec![]);
                }
                ds.push(d);
            }
            "hint" | "show" | "input" | "lean" => {
                let Some((rep, ds)) = cur.as_mut() else { continue };
                let Some(d) = ds.last_mut() else { continue };
                match tag {
                    "hint" => d.hint = Some(rest.to_string()),
                    "show" | "input" => {
                        let (u, v) = rest.split_once(' ').unwrap_or((rest, ""));
                        let to = if tag == "show" { &mut d.counterexample } else { &mut d.inputs };
                        to.get_or_insert_with(Vec::new).push((u.to_string(), v.to_string()));
                    }
                    _ => {
                        let st = rest.replace("\\n", "\n");
                        // in `NAME`: could not decide KIND (solver: ...)
                        let kind =
                            d.message.split_once(": could not decide ").and_then(|(_, k)| k.rsplit_once(" (solver: ")).map_or("", |x| x.0);
                        d.lean = Some(serde_json::json!({ "name": crate::lean::theorem_name(&rep.name, kind, &st), "statement": st }));
                    }
                }
            }
            _ => {}
        }
    }
    finish(&mut cur, &mut res);
    res
}

fn verify_rust(prog: &Program, timeout_ms: u64, use_cache: bool) -> Outcome {
    let t_start = std::time::Instant::now();
    let trace = std::env::var("KEI_TRACE").is_ok();
    let ctx = ProgCtx::new(prog);
    // Functions are independent: prove them on all cores, report in order.
    // KEI_ONLY=a,b proves only the functions whose names end with one of these (a development aid)
    let only: Vec<String> = std::env::var("KEI_ONLY").map(|v| v.split(',').map(|x| x.to_string()).collect()).unwrap_or_default();
    let fns: Vec<&FnDecl> = prog
        .fns
        .iter()
        .filter(|f| !matches!(f.kind, FnKind::Spec | FnKind::Extern) || ctx.rec_specs.contains(&f.name))
        .filter(|f| only.is_empty() || only.iter().any(|o| f.name == *o || f.name.ends_with(&format!(".{o}"))))
        .collect();

    // Consult the verification cache only when caching is enabled and Z3 is
    // actually runnable (so a missing solver still reports K0303).
    let cache_info = if fns.is_empty() || !use_cache { None } else { crate::vcache::cache_dir().zip(crate::vcache::z3_version()) };

    let results: Vec<std::sync::Mutex<Option<OneResult>>> = fns.iter().map(|_| std::sync::Mutex::new(None)).collect();
    let mut todo: Vec<(usize, Option<String>)> = Vec::with_capacity(fns.len());
    let mut cache_hits = 0usize;
    for (i, f) in fns.iter().enumerate() {
        let kind = report_kind(f.kind);
        if let Some((ref dir, ref z3_ver)) = cache_info {
            let key = crate::vcache::fn_cache_key(&ctx, f, z3_ver, timeout_ms);
            if let Some(obligations) = crate::vcache::lookup(dir, &key, kind) {
                cache_hits += 1;
                *results[i].lock().unwrap() = Some(Ok((
                    FnReport { name: f.name.clone(), kind, status: Status::Proved, obligations, proved: obligations, lean: 0 },
                    Vec::new(),
                )));
                continue;
            }
            todo.push((i, Some(key)));
        } else {
            todo.push((i, None));
        }
    }

    if !todo.is_empty() {
        // LPT order: schedule heaviest functions first to avoid tail latency on multicore.
        todo.sort_by(|&(a, _), &(b, _)| fn_weight(fns[b]).cmp(&fn_weight(fns[a])).then_with(|| a.cmp(&b)));

        let next = std::sync::atomic::AtomicUsize::new(0);
        let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).min(todo.len());
        let cache_dir = cache_info.as_ref().map(|(d, _)| d.as_path());
        std::thread::scope(|sc| {
            for _ in 0..workers {
                sc.spawn(|| {
                    let mut z3: Option<Z3Worker> = take_pooled_worker();
                    loop {
                        let pos = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        if pos >= todo.len() {
                            break;
                        }
                        let (i, ref key) = todo[pos];
                        let r = verify_probe_retry(&ctx, fns[i], timeout_ms, &mut z3, Probe::None);
                        if let (Some(dir), Some(k), Ok((ref rep, ref ds))) = (cache_dir, key.as_deref(), &r) {
                            if rep.status == Status::Proved && ds.is_empty() {
                                crate::vcache::store(dir, k, rep.kind, rep.obligations);
                            }
                        }
                        *results[i].lock().unwrap() = Some(r);
                    }
                    if let Some(w) = z3 {
                        return_pooled_worker(w);
                    }
                });
            }
        });
    }
    if trace {
        eprintln!("trace verify: {}/{} cached, {} solved in {:?}", cache_hits, fns.len(), todo.len(), t_start.elapsed());
    }
    let mut reports = Vec::new();
    let mut diags = Vec::new();
    let mut solver_error = false;
    for (i, r) in results.into_iter().enumerate() {
        match r.into_inner().unwrap().expect("every function was verified") {
            Ok((rep, ds)) => {
                reports.push(rep);
                diags.extend(ds);
            }
            Err(d) => {
                // The solver could not be run for this function: it is not proved.
                // Report it as unknown so nothing downstream mistakes it for proved
                // (for example `kei build` erasing runtime checks), and show the
                // solver error once.
                let kind = report_kind(fns[i].kind);
                reports.push(FnReport { name: fns[i].name.clone(), kind, status: Status::Unknown, obligations: 0, proved: 0, lean: 0 });
                if !solver_error {
                    diags.push(d);
                    solver_error = true;
                }
            }
        }
    }
    Outcome { reports, diags }
}

type OneResult = Result<(FnReport, Vec<Diag>), Diag>;

/// Proves one function at a time on one solver process, without the cache:
/// the candidate invariants of `kei verify` (roadmap X6) prove many
/// variants of the same function in a row. Made with [`Prover::at`], it
/// asks the package's `keifront --serve` process (compiler/verify, ADR
/// 0068) and proves here only what that process does not answer.
pub struct Prover<'a> {
    ctx: ProgCtx<'a>,
    z3: Option<Z3Worker>,
    kei: Option<KeiProver<'a>>,
}

struct KeiProver<'a> {
    path: &'a str,
    files: &'a [String],
    /// the process and the time limit it was started with
    server: Option<(u64, crate::front::FrontServer)>,
}

impl<'a> Prover<'a> {
    /// A prover for the package of `src`, which asks compiler/verify when
    /// it proves (`KEI_RUST_VERIFY` unset).
    pub fn at(src: &Source<'a>) -> Self {
        let kei = kei_verifier().then_some(KeiProver { path: src.path, files: src.files, server: None });
        Prover { ctx: ProgCtx::new(src.prog), z3: None, kei }
    }

    /// Prove `f` (which may differ from the program's function of the same
    /// name): its report and diagnostics, or the solver error.
    pub fn prove(&mut self, f: &FnDecl, timeout_ms: u64) -> Result<(FnReport, Vec<Diag>), Diag> {
        verify_probe_retry(&self.ctx, f, timeout_ms, &mut self.z3, Probe::None)
    }

    /// Prove `f` with loop invariants added: each with the span of its loop
    /// (a `while` of `f`'s body, or of its branches and nested loops). The
    /// failures of an invariant are reported at its own span, which tells
    /// the invariants apart.
    pub fn prove_with_invariants(&mut self, f: &FnDecl, invs: &[(Span, Expr)], timeout_ms: u64) -> Result<(FnReport, Vec<Diag>), Diag> {
        if let Some(r) = self.kei_prove(f, invs, timeout_ms) {
            return Ok(r);
        }
        if self.kei.is_some() && std::env::var("KEI_TRACE").is_ok() {
            eprintln!("trace infer: no verdict from compiler/verify on {}, proved by src/verify.rs", f.name);
        }
        self.prove(&with_loop_invariants(f, invs), timeout_ms)
    }

    /// The verdict of compiler/verify, or None when it gives none.
    fn kei_prove(&mut self, f: &FnDecl, invs: &[(Span, Expr)], timeout_ms: u64) -> Option<(FnReport, Vec<Diag>)> {
        let kei = self.kei.as_mut()?;
        let mut req = format!("?inv\t{}", f.name);
        for (site, e) in invs {
            let text = crate::pretty::expr(e);
            if text.contains(['\t', '\n']) {
                return None;
            }
            write!(req, "\t{}:{}\t{}:{}\t{text}", site.line, site.col, e.span.line, e.span.col).ok()?;
        }
        if kei.server.as_ref().is_none_or(|(t, _)| *t != timeout_ms) {
            kei.server = Some((timeout_ms, crate::front::FrontServer::start(kei.path, timeout_ms, 0).ok()?));
        }
        let (_, server) = kei.server.as_mut()?;
        let Ok(out) = server.ask(&req) else {
            kei.server = None;
            return None;
        };
        match read_verdicts(&out, kei.files, &[f]).remove(&f.name)? {
            Ok((rep, ds)) if !ds.iter().any(|d| d.message.ends_with("(solver: no answer)")) => Some((rep, ds)),
            _ => None,
        }
    }
}

/// `f` with the invariants added to their loops.
fn with_loop_invariants(f: &FnDecl, invs: &[(Span, Expr)]) -> FnDecl {
    fn go(ss: &mut [Stmt], invs: &[(Span, Expr)]) {
        for s in ss.iter_mut() {
            let span = s.span;
            match &mut s.kind {
                StmtKind::While { invariants, body, .. } => {
                    invariants.extend(invs.iter().filter(|(site, _)| *site == span).map(|(_, e)| e.clone()));
                    go(body, invs);
                }
                StmtKind::If { then_b, else_b, .. } => {
                    go(then_b, invs);
                    go(else_b, invs);
                }
                StmtKind::Match { arms, .. } => arms.iter_mut().for_each(|(_, b)| go(b, invs)),
                StmtKind::Scope { body, .. } => go(body, invs),
                _ => {}
            }
        }
    }
    let mut g = f.clone();
    go(&mut g.body, invs);
    g
}

/// Result of one [`run_probes`] job.
#[derive(Debug, Clone)]
pub struct ProbeResult {
    /// `Proved` when every obligation of the job was proved.
    pub status: Status,
    /// Kinds of the obligations the solver refuted with a counterexample.
    pub refuted: Vec<String>,
    /// z3 could not be run: nothing is known.
    pub solver_error: bool,
}

/// Prove each `(function, probe)` job on all cores, without the cache. The
/// function need not be one of `prog`'s: `kei verify --spec-check` passes
/// mutated copies of a body (same name and contract) to see whether the
/// contract notices the change.
pub fn run_probes(prog: &Program, jobs: &[(FnDecl, Probe)], timeout_ms: u64) -> Vec<ProbeResult> {
    let ctx = ProgCtx::new(prog);
    let results: Vec<std::sync::Mutex<Option<ProbeResult>>> = jobs.iter().map(|_| std::sync::Mutex::new(None)).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).min(jobs.len().max(1));
    std::thread::scope(|sc| {
        for _ in 0..workers {
            sc.spawn(|| {
                let mut z3: Option<Z3Worker> = None;
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if i >= jobs.len() {
                        break;
                    }
                    let (f, probe) = &jobs[i];
                    let r = match verify_probe_retry(&ctx, f, timeout_ms, &mut z3, *probe) {
                        Ok((rep, ds)) => ProbeResult {
                            status: rep.status,
                            refuted: ds
                                .iter()
                                .filter(|d| d.code == "K0301")
                                .filter_map(|d| d.message.split_once(": cannot prove ").map(|x| x.1.to_string()))
                                .collect(),
                            solver_error: false,
                        },
                        Err(d) => ProbeResult { status: Status::Unknown, refuted: Vec::new(), solver_error: d.code == "K0303" },
                    };
                    *results[i].lock().unwrap() = Some(r);
                }
            });
        }
    });
    results.into_iter().map(|r| r.into_inner().unwrap().expect("every probe ran")).collect()
}

/// [`run_probes`] for the package at `path`, with the probes proved by
/// compiler/verify (ADR 0068): one `keifront --serve` process for each core
/// takes them in small batches, and makes each mutant again from its site.
/// A probe it does not answer is proved here.
pub fn run_probes_at(path: &str, prog: &Program, jobs: &[(FnDecl, Probe)], timeout_ms: u64) -> Vec<ProbeResult> {
    let mut results: Vec<Option<ProbeResult>> = vec![None; jobs.len()];
    let asked: Vec<usize> = if kei_verifier() {
        (0..jobs.len()).filter(|&i| jobs[i].1.contract_only() || matches!(jobs[i].1, Probe::Mutant(_))).collect()
    } else {
        Vec::new()
    };
    if !asked.is_empty() {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()).max(1);
        // a mutant is a whole proof, so each goes alone and they go first;
        // the contract probes, a query or two each, go in small batches
        let (mutants, contract): (Vec<usize>, Vec<usize>) = asked.iter().partition(|&&i| matches!(jobs[i].1, Probe::Mutant(_)));
        let size = contract.len().div_ceil(cores * 4).clamp(1, 32);
        let batches: Vec<&[usize]> = mutants.chunks(1).chain(contract.chunks(size)).collect();
        let next = std::sync::atomic::AtomicUsize::new(0);
        let got: std::sync::Mutex<Vec<(usize, ProbeResult)>> = std::sync::Mutex::new(Vec::new());
        std::thread::scope(|sc| {
            for _ in 0..cores.min(batches.len()) {
                sc.spawn(|| {
                    let mut server: Option<crate::front::FrontServer> = None;
                    loop {
                        let b = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(batch) = batches.get(b) else { break };
                        if server.is_none() {
                            match crate::front::FrontServer::start(path, timeout_ms, 0) {
                                Ok(s) => server = Some(s),
                                Err(_) => break,
                            }
                        }
                        let items: Vec<String> = batch.iter().map(|&i| probe_item(&jobs[i].0, jobs[i].1)).collect();
                        let Some(Ok(out)) = server.as_mut().map(|s| s.probes(&items)) else {
                            server = None;
                            continue;
                        };
                        // `(probe STATUS)`, then `(refuted KIND)` for each
                        // obligation of a mutant with a counterexample
                        let mut answers: Vec<(&str, Vec<String>)> = Vec::new();
                        for l in out.lines() {
                            if let Some(a) = l.strip_prefix("(probe ").and_then(|a| a.strip_suffix(')')) {
                                answers.push((a, Vec::new()));
                            } else if let (Some(k), Some(last)) =
                                (l.strip_prefix("(refuted ").and_then(|k| k.strip_suffix(')')), answers.last_mut())
                            {
                                last.1.push(k.to_string());
                            }
                        }
                        let mut g = got.lock().unwrap();
                        for (&i, (a, refuted)) in batch.iter().zip(answers) {
                            let status = match a {
                                "proved" => Status::Proved,
                                "failed" => Status::Failed,
                                "unknown" => Status::Unknown,
                                _ => continue,
                            };
                            g.push((i, ProbeResult { status, refuted, solver_error: false }));
                        }
                    }
                });
            }
        });
        for (i, r) in got.into_inner().unwrap() {
            results[i] = Some(r);
        }
    }
    let rest: Vec<usize> = (0..jobs.len()).filter(|&i| results[i].is_none()).collect();
    if !rest.is_empty() {
        let sub: Vec<(FnDecl, Probe)> = rest.iter().map(|&i| jobs[i].clone()).collect();
        for (i, r) in rest.into_iter().zip(run_probes(prog, &sub, timeout_ms)) {
            results[i] = Some(r);
        }
    }
    results.into_iter().map(|r| r.expect("every probe ran")).collect()
}

/// A probe as compiler/verify is asked for it: `KIND:K:NAME`, where K is
/// the `ensures` clause or the mutation site.
fn probe_item(f: &FnDecl, probe: Probe) -> String {
    match probe {
        Probe::Vacuity => format!("vacuity:0:{}", f.name),
        Probe::Trivial(k) => format!("trivial:{k}:{}", f.name),
        Probe::Unsatisfiable => format!("unsatisfiable:0:{}", f.name),
        Probe::Mutant(site) => format!("mutant:{site}:{}", f.name),
        _ => format!("determined:0:{}", f.name),
    }
}

fn ensure_worker(worker: &mut Option<Z3Worker>) -> Result<&mut Z3Worker, String> {
    if worker.is_none() {
        *worker = Some(Z3Worker::spawn()?);
    }
    Ok(worker.as_mut().unwrap())
}

/// What [`verify_probe`] proves. `None` is the ordinary proof of the body;
/// the others are the specification-quality probes of `kei verify
/// --spec-check` (roadmap V3), which look only at the contract.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Probe {
    None,
    /// "the `requires` (with the parameter types) are contradictory":
    /// proved means no input satisfies them, so every obligation is vacuous.
    Vacuity,
    /// "`ensures[k]` follows from the `requires` alone": proved means the
    /// clause asks nothing of the body.
    Trivial(usize),
    /// "the contract decides the outcome": two runs on the same input
    /// whose results (and final `inout` values) both satisfy the
    /// `ensures` give equal results. Proved means any body the contract
    /// accepts behaves the same, so a change of body changes nothing a
    /// caller can observe (`kei review`, ADR 0053).
    Determined,
    /// "the `ensures` can never be met": with the `requires`, the types and
    /// any result, the `ensures` are contradictory. Proved means a caller
    /// learns `false` after every call: the code after it is unreachable and
    /// proved vacuously (ADR 0055).
    Unsatisfiable,
    /// The ordinary proof of a mutated body (the mutation at the given
    /// site, as `specq::mutants` numbers them): only whether it fails, and
    /// first whether a contract obligation fails, matters, so the solver
    /// stops at the first counterexample.
    Mutant(usize),
}

impl Probe {
    /// The probe looks at the contract only, not at the body.
    fn contract_only(self) -> bool {
        matches!(self, Probe::Vacuity | Probe::Trivial(_) | Probe::Determined | Probe::Unsatisfiable)
    }
}

/// Obligations that come from the contract (`ensures`, loop invariants,
/// `assert`, refinement types) rather than from safety checks.
pub fn contract_kind(kind: &str) -> bool {
    kind.contains("postcondition") || kind.contains("invariant") || kind.contains("assertion") || kind.contains("satisfies")
}

/// Wall-clock budget of one mutant: past it the mutant is inconclusive.
const MUTANT_DEADLINE: std::time::Duration = std::time::Duration::from_secs(20);

/// Run `verify_probe`, and once more with a fresh z3 process if z3 died
/// while answering. z3 occasionally crashes on CI runners; a crash says
/// nothing about the code, while a second crash is reported as K0303 with
/// z3's exit status and stderr. A solver that cannot be started is not
/// retried.
fn verify_probe_retry(ctx: &ProgCtx, f: &FnDecl, timeout_ms: u64, worker: &mut Option<Z3Worker>, probe: Probe) -> OneResult {
    let r = verify_probe(ctx, f, timeout_ms, worker, probe);
    match &r {
        Err(d) if d.code == "K0303" && !d.message.starts_with("cannot run z3") => {
            *worker = None;
            if std::env::var("KEI_TRACE").is_ok() {
                eprintln!("trace {}: z3 crashed ({}), retrying with a fresh process", f.name, d.message);
            }
            verify_probe(ctx, f, timeout_ms, worker, probe)
        }
        _ => r,
    }
}

/// The obligation of a contract probe, built from the entry state alone.
fn probe_vc(g: &mut Gen, f: &FnDecl, st: &State, probe: Probe) {
    match probe {
        Probe::None | Probe::Mutant(_) => {}
        Probe::Vacuity => g.vc("requires are contradictory", f.span, &st.assume, "false".into()),
        Probe::Trivial(k) => {
            let Some(en) = f.ensures.get(k) else { return };
            let mut env = st.env.clone();
            let mut a = st.assume.clone();
            // the body is unknown: `inout` parameters end with any value of
            // their type (`old(p)` stays the entry value) and so does `result`
            for p in f.params.iter().filter(|p| p.inout && !p.ty.is_cap()) {
                let c = g.fresh_const(&p.name, &p.ty);
                g.push_type_facts(&mut a, &p.ty, &c);
                env.insert(p.name.clone(), (c, p.ty.clone()));
            }
            if f.ret != TypeRef::Unit {
                let c = g.fresh_const("result", &f.ret);
                g.push_type_facts(&mut a, &f.ret, &c);
                env.insert("result".into(), (c, f.ret.clone()));
            }
            let goal = g.eval(en, &env, &mut a, true).0;
            g.vc("ensures follows from requires", en.span, &a, goal);
        }
        Probe::Determined => {
            // two unknown bodies: each run ends with its own `result` and
            // `inout` values (`old(p)` stays the shared entry value), and
            // both satisfy every `ensures`
            let mut a = st.assume.clone();
            let mut outs: Vec<(String, TypeRef)> = Vec::new();
            for p in f.params.iter().filter(|p| p.inout && !p.ty.is_cap()) {
                outs.push((p.name.clone(), p.ty.clone()));
            }
            if f.ret != TypeRef::Unit {
                outs.push(("result".into(), f.ret.clone()));
            }
            let mut ends: Vec<Vec<String>> = Vec::new();
            for _ in 0..2 {
                let mut env = st.env.clone();
                let mut cs = Vec::new();
                for (name, ty) in &outs {
                    let c = g.fresh_const(name, ty);
                    g.push_type_facts(&mut a, ty, &c);
                    env.insert(name.clone(), (c.clone(), ty.clone()));
                    cs.push(c);
                }
                for en in &f.ensures {
                    let fact = g.eval(en, &env, &mut a, true).0;
                    g.push_fact(&mut a, fact);
                }
                ends.push(cs);
            }
            let eqs: Vec<String> = outs.iter().enumerate().map(|(i, (_, ty))| g.value_eq(&ends[0][i], &ends[1][i], ty, 0)).collect();
            let goal = match eqs.len() {
                0 => "true".to_string(),
                1 => eqs[0].clone(),
                _ => format!("(and {})", eqs.join(" ")),
            };
            g.vc("the contract decides the result", f.span, &a, goal);
        }
        Probe::Unsatisfiable => {
            let mut env = st.env.clone();
            let mut a = st.assume.clone();
            for p in f.params.iter().filter(|p| p.inout && !p.ty.is_cap()) {
                let c = g.fresh_const(&p.name, &p.ty);
                g.push_type_facts(&mut a, &p.ty, &c);
                env.insert(p.name.clone(), (c, p.ty.clone()));
            }
            if f.ret != TypeRef::Unit {
                let c = g.fresh_const("result", &f.ret);
                g.push_type_facts(&mut a, &f.ret, &c);
                env.insert("result".into(), (c, f.ret.clone()));
            }
            for en in &f.ensures {
                let fact = g.eval(en, &env, &mut a, true).0;
                g.push_fact(&mut a, fact);
            }
            g.vc("ensures can never be met", f.span, &a, "false".into());
        }
    }
}

/// Symbolically executes one function and collects its obligations.
fn gen_vcs<'a>(ctx: &'a ProgCtx<'a>, f: &FnDecl, probe: Probe) -> (Gen<'a>, Vec<(String, String, TypeRef)>) {
    let mut g = Gen::new(ctx);
    g.prepare_rec();
    let (st, params) = entry_state(&mut g, f);
    if let (Some(grp), Some(d)) = (ctx.groups.get(&f.name).copied(), f.decreases.as_ref()) {
        let mut scratch = Vec::new();
        let (m, mty) = g.eval(d, &st.env, &mut scratch, true);
        g.cur_measure = Some((grp, g.measure(m, &mty)));
    }
    // a recursive spec is only checked to terminate: its body is mathematics
    // (no overflow or bounds obligations), but the definition must be well founded
    let ends = if probe.contract_only() {
        probe_vc(&mut g, f, &st, probe);
        vec![]
    } else if f.kind == FnKind::Spec {
        if let Some(b) = f.expr_body() {
            g.spec_wf_vc(b, &st.env, &st.assume);
            let mut a = st.assume.clone();
            g.eval(b, &st.env, &mut a, true);
        }
        vec![]
    } else {
        g.exec(f, &f.body, vec![st])
    };
    if f.ret == TypeRef::Unit && !probe.contract_only() {
        for end in ends.iter().filter(|s| !s.returned) {
            let end = end.clone();
            g.check_ensures(f, &end, None, f.span);
        }
    }
    g.declare_fapps();
    (g, params)
}

/// The symbolic execution of every function, then what simplifying the goal
/// and pruning the facts leave of each obligation (`(pvc)` when nothing),
/// before solving: `kei __vcs` (roadmap R2), which the Kei port of the
/// verifier (compiler/verify) must reproduce exactly.
pub fn dump_vcs(prog: &Program) -> String {
    let ctx = ProgCtx::new(prog);
    let mut o = String::new();
    for f in prog.fns.iter().filter(|f| !matches!(f.kind, FnKind::Spec | FnKind::Extern) || ctx.rec_specs.contains(&f.name)) {
        let _ = writeln!(o, "(fn {})", f.name);
        dump_gen(&ctx, f, Probe::None, &mut o);
    }
    o
}

/// The obligations of the contract probes of `kei verify --spec-check`
/// (vacuity, trivial `ensures`, unsatisfiable `ensures`, and whether the
/// contract decides the result) for each function the check looks at, in
/// the format of [`dump_vcs`] under a `(probe NAME KIND)` line: `kei __vcs
/// --probes`, which compiler/verify must reproduce exactly.
pub fn dump_probes(prog: &Program) -> String {
    let ctx = ProgCtx::new(prog);
    let mut o = String::new();
    for f in prog.fns.iter().filter(|f| f.kind == FnKind::Function && !f.name.contains('.') && !f.body.is_empty()) {
        let mut probes = Vec::new();
        if !f.requires.is_empty() {
            probes.push(Probe::Vacuity);
        }
        probes.extend((0..f.ensures.len()).map(Probe::Trivial));
        if !f.ensures.is_empty() {
            probes.push(Probe::Unsatisfiable);
            if !f.params.iter().any(|p| p.ty.is_cap()) && (f.ret != TypeRef::Unit || f.params.iter().any(|p| p.inout)) {
                probes.push(Probe::Determined);
            }
        }
        for p in probes {
            let kind = match p {
                Probe::Vacuity => "vacuity".to_string(),
                Probe::Trivial(k) => format!("trivial {k}"),
                Probe::Unsatisfiable => "unsatisfiable".to_string(),
                _ => "determined".to_string(),
            };
            let _ = writeln!(o, "(probe {} {kind})", f.name);
            dump_gen(&ctx, f, p, &mut o);
        }
    }
    o
}

/// The obligations of the mutants `kei verify --spec-check` makes of each
/// function with `ensures` (of a generic function, only of its first
/// instance), each under a `(mutant NAME SITE L:C WHAT)` line: `kei __vcs
/// --mutants`, which compiler/verify must reproduce exactly.
pub fn dump_mutants(prog: &Program) -> String {
    let ctx = ProgCtx::new(prog);
    let mut o = String::new();
    let mut bases = std::collections::HashSet::new();
    for f in prog.fns.iter().filter(|f| f.kind == FnKind::Function && !f.name.contains('.') && !f.body.is_empty() && !f.ensures.is_empty())
    {
        if let Some((base, _)) = f.name.split_once('<') {
            if !bases.insert(base) {
                continue;
            }
        }
        for m in crate::specq::mutants(f, crate::specq::MAX_MUTANTS) {
            let _ = writeln!(o, "(mutant {} {} {}:{} {})", f.name, m.site, m.span.line, m.span.col, m.what);
            dump_gen(&ctx, &m.f, Probe::Mutant(m.site), &mut o);
        }
    }
    o
}

/// The declarations, facts and obligations of `f` under `probe`, for
/// [`dump_vcs`] and [`dump_probes`].
fn dump_gen(ctx: &ProgCtx, f: &FnDecl, probe: Probe, o: &mut String) {
    let (g, params) = gen_vcs(ctx, f, probe);
    for (id, name, so, _) in &g.decls {
        let _ = writeln!(o, "(decl {id} {name} {so})");
    }
    for (i, x) in g.facts.iter().enumerate() {
        let mut flags = String::new();
        if let Some(l) = x.def_lhs {
            let _ = write!(flags, "d{l}");
        }
        if x.is_type_fact {
            flags.push('t');
        }
        if x.is_builtin_range {
            flags.push('b');
        }
        if x.is_sel_bound {
            flags.push('s');
        }
        for sel in &x.forall_sels {
            let _ = write!(flags, ":{sel}");
        }
        if flags.is_empty() {
            flags.push('-');
        }
        let _ = writeln!(o, "(fact {i} {flags} {})", x.text);
    }
    for d in g.fapps.values() {
        let _ = writeln!(o, "(fapp {})", d.trim_end());
    }
    if !g.rec_defs.is_empty() {
        let _ = writeln!(o, "(recdefs {})", g.rec_defs.replace('\n', " "));
    }
    for vc in &g.vcs {
        let ids: Vec<String> = vc.assume.iter().map(|a| a.to_string()).collect();
        let _ = writeln!(o, "(vc \"{}\" {}:{} ({}) {})", vc.kind, vc.span.line, vc.span.col, ids.join(" "), vc.goal);
    }
    // what is left to prove after the goal is simplified and the facts pruned
    for vc in &g.vcs {
        match simplify_goal(&g, vc) {
            None => o.push_str("(pvc)\n"),
            Some(goal) => {
                let (facts, used) = prune_vc(&g, vc, &goal);
                let facts: Vec<String> = facts.iter().map(|a| a.to_string()).collect();
                let used: Vec<String> = used.iter().map(|a| a.to_string()).collect();
                let _ = writeln!(o, "(pvc ({}) ({}) {goal})", facts.join(" "), used.join(" "));
            }
        }
    }
    // the variables a counterexample of each obligation shows
    let vars = |vs: &[(String, String, TypeRef)]| -> String {
        vs.iter().map(|(u, c, t)| format!(" ({u} {c} {})", crate::ast::type_name(t))).collect()
    };
    for vc in &g.vcs {
        let _ = writeln!(o, "(vars{})", vars(&vc.vars));
    }
    let _ = writeln!(o, "(params{})", vars(&params));
}

/// MBQI and array extensionality, on or off. Every script sets both: z3
/// keeps them across `(reset)`, so a script that left them to the previous
/// one would get whatever the solver process ran before (an obligation
/// proved after one function and not after another). The fast pass turns
/// them off when string lambdas (`str_canon`, `str_cat`, `str_sub`)
/// occur, which avoids multi-second loops on unprovable obligations (any
/// that needs them falls through to the exact pass).
fn solver_options(on: bool) -> &'static str {
    if on {
        "(set-option :smt.mbqi true)\n(set-option :smt.array.extensional true)\n"
    } else {
        "(set-option :smt.mbqi false)\n(set-option :smt.array.extensional false)\n"
    }
}

/// The exact pass's header: every datatype, both preludes, the recursive
/// definitions and every constant, with models on.
fn exact_header(ctx: &ProgCtx, g: &Gen, timeout_ms: u64) -> String {
    let mut h = String::new();
    h.push_str("(reset)\n");
    h.push_str("(set-option :produce-models true)\n");
    h.push_str(&perturb_options(perturb_seed()));
    let _ = writeln!(h, "(set-option :timeout {timeout_ms})");
    // MBQI finds counterexamples; array extensionality is left off, which
    // only weakens the theory (an `unsat` stays sound) and keeps queries
    // that compare arrays built from lambdas from timing out
    h.push_str("(set-option :smt.mbqi true)\n(set-option :smt.array.extensional false)\n");
    h.push_str(ctx.datatypes_full());
    h.push_str(PRELUDE);
    h.push_str(STR_PRELUDE);
    h.push_str(&g.rec_defs);
    for (_, name, so, _) in &g.decls {
        let _ = writeln!(h, "(declare-const {name} {so})");
    }
    h
}

/// The exact pass's assertions for an obligation: the full definitions of
/// the long string literals it mentions, then all its facts.
fn exact_assumptions(g: &Gen, vc: &Vc) -> String {
    let mut out = String::new();
    if !g.str_lit_facts.is_empty() {
        let mut used_cids: HashSet<u32> = HashSet::new();
        for &fid in &vc.assume {
            used_cids.extend(g.facts[fid as usize].syms.iter().copied());
        }
        let (gsyms, _, _) = extract_syms_and_sels(&vc.goal, &g.is_const, false);
        used_cids.extend(gsyms);
        for &(cid, _, full_fid) in &g.str_lit_facts {
            if used_cids.contains(&cid) {
                out.push_str("(assert ");
                out.push_str(&g.facts[full_fid as usize].text);
                out.push_str(")\n");
            }
        }
    }
    for &fid in &vc.assume {
        out.push_str("(assert ");
        out.push_str(&g.facts[fid as usize].text);
        out.push_str(")\n");
    }
    out
}

/// What is left for the fast pass: the obligations whose simplified goal
/// is trivial, the others with their pruned facts (each distinct one once),
/// the obligation each duplicate repeats, and the constants they use.
struct Pruning {
    trivial: Vec<bool>,
    pruned: Vec<(usize, Vec<FactId>, String)>,
    dup_of: Vec<Option<usize>>,
    used: HashSet<u32>,
}

impl Pruning {
    fn none(n: usize) -> Pruning {
        Pruning { trivial: vec![false; n], pruned: Vec::new(), dup_of: vec![None; n], used: HashSet::new() }
    }
}

fn pruning(g: &Gen) -> Pruning {
    let mut p = Pruning::none(g.vcs.len());
    let mut dedup_map: HashMap<(Vec<FactId>, String), usize> = HashMap::new();
    for (i, vc) in g.vcs.iter().enumerate() {
        let Some(goal) = simplify_goal(g, vc) else {
            p.trivial[i] = true;
            continue;
        };
        let (pruned, used_ids) = prune_vc(g, vc, &goal);
        if let Some(&orig) = dedup_map.get(&(pruned.clone(), goal.clone())) {
            p.dup_of[i] = Some(orig);
            continue;
        }
        p.used.extend(used_ids);
        dedup_map.insert((pruned.clone(), goal.clone()), i);
        p.pruned.push((i, pruned, goal));
    }
    p
}

/// The fast pass's scripts for the pruned obligations, in the chunks they
/// are sent in: a minimal header (the datatypes and preludes the facts
/// use), then the obligations in a trie of `(push 1)`/`(pop 1)` scopes so
/// facts they share are asserted once. Each obligation answers after an
/// `(echo "@@VC i")`.
fn fast_chunks(
    ctx: &ProgCtx,
    g: &Gen,
    pruned_vcs: &mut [(usize, Vec<FactId>, String)],
    all_used_ids: &HashSet<u32>,
    timeout_ms: u64,
    limit: usize,
) -> Vec<String> {
    let mut used_types: HashSet<TypeRef> = HashSet::new();
    let mut decl_buf = String::new();
    for (id, name, so, ty) in &g.decls {
        if all_used_ids.contains(id) {
            used_types.insert(ty.clone());
            let _ = writeln!(decl_buf, "(declare-const {name} {so})");
        }
    }
    let mut need_prelude = false;
    let mut need_str_prelude = false;
    let mut scan_texts: Vec<&str> = Vec::new();
    let mut seen_facts: HashSet<FactId> = HashSet::new();
    let str_ops = |t: &str| {
        t.contains("str_eq") || t.contains("str_canon") || t.contains("str_cat") || t.contains("str_sub") || t.contains("str_of_int")
    };
    for (_, facts, goal) in pruned_vcs.iter() {
        let goal = goal.as_str();
        scan_texts.push(goal);
        if goal.contains("tdiv") || goal.contains("tmod") {
            need_prelude = true;
        }
        if str_ops(goal) {
            need_str_prelude = true;
        }
        for &fid in facts {
            if seen_facts.insert(fid) {
                let t = g.facts[fid as usize].text.as_str();
                scan_texts.push(t);
                if t.contains("tdiv") || t.contains("tmod") {
                    need_prelude = true;
                }
                if str_ops(t) {
                    need_str_prelude = true;
                }
            }
        }
    }

    let mut hdr = String::new();
    hdr.push_str("(reset)\n");
    hdr.push_str("(set-option :produce-models false)\n");
    hdr.push_str(&perturb_options(perturb_seed()));
    let fast_timeout = timeout_ms.min(2000);
    let _ = writeln!(hdr, "(set-option :timeout {fast_timeout})");
    let has_str_ops = need_str_prelude;
    hdr.push_str(solver_options(!has_str_ops));
    if g.rec_defs.is_empty() {
        hdr.push_str(&ctx.datatypes_subset(&used_types, &scan_texts, need_str_prelude));
    } else {
        hdr.push_str(ctx.datatypes_full());
        need_prelude = true;
        need_str_prelude = true;
    }
    if need_prelude {
        hdr.push_str(PRELUDE);
    }
    if need_str_prelude {
        hdr.push_str(STR_PRELUDE_PROOF);
    }
    hdr.push_str(&g.rec_defs_proof);
    hdr.push_str(&decl_buf);

    let mut chunks = Vec::new();
    let mut chunk = hdr;
    if pruned_vcs.len() == 1 {
        // a single obligation: no `(push 1)`/`(pop 1)`, so Z3 uses its full
        // non-incremental solver
        let (i, ref facts, ref goal) = pruned_vcs[0];
        let mut facts = facts.clone();
        let seed = perturb_seed();
        if seed != 0 {
            facts.sort_unstable_by_key(|&a| mix(seed, a as u64));
        }
        for &fid in &facts {
            chunk.push_str("(assert ");
            chunk.push_str(&g.facts[fid as usize].text);
            chunk.push_str(")\n");
        }
        chunk.push_str("(assert (not ");
        chunk.push_str(goal);
        chunk.push_str("))\n");
        let _ = writeln!(chunk, "(echo \"@@VC {i}\")\n(check-sat)");
        chunks.push(chunk);
        return chunks;
    }
    // Order each obligation's facts by descending frequency across
    // obligations so shared assumptions float to the root of the trie and
    // are asserted once instead of once per branch.
    let mut freq: Vec<u32> = vec![0; g.facts.len()];
    for (_, facts, _) in pruned_vcs.iter() {
        for &fid in facts {
            freq[fid as usize] += 1;
        }
    }
    for (_, facts, _) in pruned_vcs.iter_mut() {
        let seed = perturb_seed();
        facts.sort_unstable_by(|&a, &b| {
            let tie = if seed == 0 { a.cmp(&b) } else { mix(seed, a as u64).cmp(&mix(seed, b as u64)) };
            freq[b as usize].cmp(&freq[a as usize]).then(tie)
        });
    }
    pruned_vcs.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));

    struct Trie<'g> {
        g: &'g Gen<'g>,
        chunk: String,
        in_chunk: usize,
        limit: usize,
        chunks: Vec<String>,
    }
    fn emit(t: &mut Trie, slice: &[(usize, Vec<FactId>, String)], depth: usize, is_root: bool) {
        if slice.is_empty() {
            return;
        }
        let first = &slice[0].1;
        let last = &slice[slice.len() - 1].1;
        let mut common = depth;
        while common < first.len() && common < last.len() && first[common] == last[common] {
            common += 1;
        }
        let pushed = !is_root && common > depth;
        if pushed {
            t.chunk.push_str("(push 1)\n");
        }
        for &fid in &first[depth..common] {
            t.chunk.push_str("(assert ");
            t.chunk.push_str(&t.g.facts[fid as usize].text);
            t.chunk.push_str(")\n");
        }
        let mut pos = 0usize;
        while pos < slice.len() && slice[pos].1.len() == common {
            let i = slice[pos].0;
            t.chunk.push_str("(push 1)\n(assert (not ");
            t.chunk.push_str(&slice[pos].2);
            t.chunk.push_str("))\n");
            let _ = writeln!(t.chunk, "(echo \"@@VC {i}\")\n(check-sat)\n(pop 1)");
            t.in_chunk += 1;
            if t.in_chunk >= t.limit {
                t.chunks.push(std::mem::take(&mut t.chunk));
                t.in_chunk = 0;
            }
            pos += 1;
        }
        while pos < slice.len() {
            let key = slice[pos].1[common];
            let mut end = pos + 1;
            while end < slice.len() && slice[end].1[common] == key {
                end += 1;
            }
            emit(t, &slice[pos..end], common, false);
            pos = end;
        }
        if pushed {
            t.chunk.push_str("(pop 1)\n");
        }
    }
    let mut t = Trie { g, chunk, in_chunk: 0, limit, chunks };
    emit(&mut t, pruned_vcs, 0, true);
    // the scopes left open after the last obligation need not be closed:
    // the next pass starts with `(reset)`
    if t.in_chunk > 0 {
        t.chunks.push(t.chunk);
    }
    t.chunks
}

/// The verdict on each function, with a 10-second timeout, and its
/// diagnostics, as `kei verify` reports them (without the cache): `(verdict
/// NAME KIND STATUS PROVED TOTAL)`, then for each diagnostic `(diag CODE
/// SEVERITY FILE LINE:COL MESSAGE)`, `(hint TEXT)`, the Lean statement of
/// an undecided obligation that has one (`(lean STATEMENT)`, newlines
/// written as `\n`), the values a counterexample shows (`(show NAME
/// VALUE)`) and the inputs that replay it (`(input NAME VALUE)`); `(verdict
/// NAME error)` when the solver could not be run. FILE is the path of the file, from `files`. `kei __vcs
/// --verdicts` (roadmap R2e), which compiler/verify must reach by driving
/// Z3 itself.
pub fn dump_verdicts(prog: &Program, files: &[String]) -> String {
    let ctx = ProgCtx::new(prog);
    let mut worker = None;
    let mut o = String::new();
    for f in prog.fns.iter().filter(|f| !matches!(f.kind, FnKind::Spec | FnKind::Extern) || ctx.rec_specs.contains(&f.name)) {
        match verify_probe_retry(&ctx, f, 10_000, &mut worker, Probe::None) {
            Ok((r, diags)) => {
                let st = match r.status {
                    Status::Proved => "proved",
                    Status::Failed => "failed",
                    Status::Unknown => "unknown",
                };
                let _ = writeln!(o, "(verdict {} {} {st} {} {})", f.name, r.kind, r.proved, r.obligations);
                for d in &diags {
                    let file = files.get(d.file_id as usize).map(|s| s.as_str()).unwrap_or("");
                    let _ = writeln!(o, "(diag {} {} {file} {}:{} {})", d.code, d.severity, d.line, d.col, d.message);
                    if let Some(h) = &d.hint {
                        let _ = writeln!(o, "(hint {h})");
                    }
                    if let Some(st) = d.lean.as_ref().and_then(|l| l["statement"].as_str()) {
                        let _ = writeln!(o, "(lean {})", st.replace('\n', "\\n"));
                    }
                    for (u, v) in d.counterexample.iter().flatten() {
                        let _ = writeln!(o, "(show {u} {v})");
                    }
                    for (u, v) in d.inputs.iter().flatten() {
                        let _ = writeln!(o, "(input {u} {v})");
                    }
                }
            }
            Err(_) => {
                let _ = writeln!(o, "(verdict {} error)", f.name);
            }
        }
    }
    o
}

/// The scripts the solver would be sent for each function, with a fixed
/// 10-second timeout and no perturbation: the fast pass's chunks
/// (`;; chunk`), then the exact pass's header (`;; exact`) and the query of
/// every obligation (`;; vc I`), as if each fell through to it. `kei __vcs
/// --smt` (roadmap R2e), which compiler/verify must reproduce exactly.
pub fn dump_smt(prog: &Program, seed: u64) -> String {
    PERTURB.store(seed, std::sync::atomic::Ordering::Relaxed);
    let ctx = ProgCtx::new(prog);
    let mut o = String::new();
    for f in prog.fns.iter().filter(|f| !matches!(f.kind, FnKind::Spec | FnKind::Extern) || ctx.rec_specs.contains(&f.name)) {
        let (g, _) = gen_vcs(&ctx, f, Probe::None);
        let _ = writeln!(o, ";; fn {}", f.name);
        if g.vcs.is_empty() {
            continue;
        }
        let mut p = pruning(&g);
        if !p.pruned.is_empty() {
            for chunk in fast_chunks(&ctx, &g, &mut p.pruned, &p.used, 10_000, 64) {
                o.push_str(";; chunk\n");
                o.push_str(&chunk);
            }
        }
        o.push_str(";; exact\n");
        o.push_str(&exact_header(&ctx, &g, 10_000));
        for (i, vc) in g.vcs.iter().enumerate() {
            let _ = writeln!(o, ";; vc {i}");
            o.push_str(&exact_assumptions(&g, vc));
            let _ = writeln!(o, "(assert (not {}))\n(check-sat)", vc.goal);
        }
    }
    o
}

fn verify_probe(ctx: &ProgCtx, f: &FnDecl, timeout_ms: u64, worker: &mut Option<Z3Worker>, probe: Probe) -> OneResult {
    let mut diags = Vec::new();
    let trace = std::env::var("KEI_TRACE").is_ok();
    let dump_smt = std::env::var("KEI_DUMP_SMT").is_ok();
    let t0 = std::time::Instant::now();
    let (g, params) = gen_vcs(ctx, f, probe);
    let kind = report_kind(f.kind);
    if g.vcs.is_empty() {
        return Ok((FnReport { name: f.name.clone(), kind, status: Status::Proved, obligations: 0, proved: 0, lean: 0 }, Vec::new()));
    }

    let n_vcs = g.vcs.len();
    let mut vc_status: Vec<Option<String>> = vec![None; n_vcs]; // Some("unsat") if proved
    let mut vc_vals: Vec<String> = vec![String::new(); n_vcs];
    // an example's assertion that no result allowed by the contracts satisfies
    let mut vc_contradicts: Vec<bool> = vec![false; n_vcs];

    // Step 1: trivial syntactic discharge + Modus Ponens goal reduction + COI pruning + dedup.
    // A probe goes straight to the exact pass: its goal (`false` for
    // vacuity) names no symbols, so pruning would drop every fact.
    let Pruning { trivial, pruned: pruned_vcs, dup_of, used: all_used_ids } =
        if probe.contract_only() { Pruning::none(n_vcs) } else { pruning(&g) };
    for (i, t) in trivial.iter().enumerate() {
        if *t {
            vc_status[i] = Some("unsat".to_string());
        }
    }

    let t1 = std::time::Instant::now();
    let mut total_script_bytes = 0usize;

    // A mutant proves its contract obligations first: a counterexample
    // there decides it, and the rest need not be solved.
    let mutant = matches!(probe, Probe::Mutant(_));
    let phases: Vec<Vec<(usize, Vec<FactId>, String)>> = if mutant {
        let (c, r): (Vec<_>, Vec<_>) = pruned_vcs.into_iter().partition(|v| contract_kind(&g.vcs[v.0].kind));
        vec![c, r]
    } else {
        vec![pruned_vcs]
    };
    for mut pruned_vcs in phases {
        if mutant && vc_status.iter().any(|r| r.as_deref() == Some("sat")) {
            break;
        }
        // Step 2: Fast pass with COI-pruned incremental push/pop and minimal header.
        if !pruned_vcs.is_empty() {
            // a mutant flushes often so its deadline is checked often
            let limit = if mutant { 8 } else { 64 };
            for (batch_idx, chunk) in fast_chunks(ctx, &g, &mut pruned_vcs, &all_used_ids, timeout_ms, limit).into_iter().enumerate() {
                if mutant && t0.elapsed() > MUTANT_DEADLINE {
                    return Err(Diag::error("K0302", f.span, "mutant ran out of time".to_string()));
                }
                total_script_bytes += chunk.len();
                if dump_smt {
                    eprintln!(";; ---- {} (fast batch {batch_idx}) ----\n{chunk}", f.name);
                }
                let sentinel = format!("@@DONE_{batch_idx}");
                let w = ensure_worker(worker)
                    .map_err(|e| Diag::error("K0303", f.span, e).with_hint("install z3 (e.g. `pip install z3-solver`) or set KEI_Z3"))?;
                let out = match w.send_and_read_until(&chunk, &sentinel) {
                    Ok(o) => o,
                    Err(e) => {
                        *worker = None;
                        return Err(Diag::error("K0303", f.span, e).with_hint("install z3 (e.g. `pip install z3-solver`) or set KEI_Z3"));
                    }
                };
                let mut cur: Option<usize> = None;
                for line in out.lines() {
                    if let Some(rest) = line.strip_prefix("@@VC ") {
                        cur = rest.trim().parse().ok();
                        continue;
                    }
                    if let Some(idx) = cur.take() {
                        vc_status[idx] = Some(line.trim().to_string());
                    }
                }
            }
        }
    }

    // Propagate `unsat` results to deduplicated VCs.
    for i in 0..n_vcs {
        if let Some(orig) = dup_of[i] {
            if vc_status[orig].as_deref() == Some("unsat") {
                vc_status[i] = Some("unsat".to_string());
            }
        }
    }

    // Step 3: Exact fallback pass for any VC not proved `unsat` in the fast pass.
    // Each fallback VC runs as an independent top-level query (`(reset)` + full
    // header + all assumptions + `(check-sat)`, with NO `push`/`pop`) so Z3 runs
    // its full non-incremental preprocessing and tactic pipeline and produces
    // complete counterexamples for failing VCs.
    let mut need_fallback: Vec<usize> = (0..n_vcs).filter(|&i| vc_status[i].as_deref() != Some("unsat")).collect();
    if mutant {
        // the fast pass already tells killed (a counterexample) from survived;
        // an undecided mutant stays undecided rather than costing the full timeout
        need_fallback.clear();
    }
    if !need_fallback.is_empty() {
        let base_hdr = exact_header(ctx, &g, timeout_ms);

        for &i in &need_fallback {
            let vc = &g.vcs[i];
            let assumed = exact_assumptions(&g, vc);
            // Z3's non-incremental and incremental solvers each give up (`unknown`) on
            // queries the other decides, so an undecided query is asked once more inside
            // `(push 1)`, which selects the incremental solver — unless the first call
            // already reported array-lambda incompleteness (`incomplete (theory array)`),
            // where the incremental solver cannot produce a model either.
            let mut res = String::new();
            // a contract probe asks once: undecided is an answer there
            let modes: &[bool] = if probe == Probe::None { &[false, true] } else { &[false] };
            for &scoped in modes {
                let mut q = String::with_capacity(base_hdr.len() + assumed.len() + vc.goal.len() + 64);
                q.push_str(&base_hdr);
                if scoped {
                    q.push_str("(push 1)\n");
                }
                q.push_str(&assumed);
                q.push_str("(assert (not ");
                q.push_str(&vc.goal);
                q.push_str("))\n(check-sat)\n");
                total_script_bytes += q.len();
                if dump_smt {
                    eprintln!(";; ---- {} (fallback VC {i}{}) ----\n{q}", f.name, if scoped { ", scoped" } else { "" });
                }
                let w = ensure_worker(worker)
                    .map_err(|e| Diag::error("K0303", f.span, e).with_hint("install z3 (e.g. `pip install z3-solver`) or set KEI_Z3"))?;
                let out = match w.send_and_read_until(&q, "@@FB_SAT") {
                    Ok(o) => o,
                    Err(e) => {
                        *worker = None;
                        return Err(Diag::error("K0303", f.span, e).with_hint("install z3 (e.g. `pip install z3-solver`) or set KEI_Z3"));
                    }
                };
                res = out.lines().find(|l| !l.trim().is_empty() && !l.starts_with("(error")).unwrap_or("").trim().to_string();
                if res == "sat" || res == "unsat" {
                    break;
                }
                if !scoped && modes.len() > 1 && res == "unknown" {
                    if let Ok(reason) = w.send_and_read_until("(get-info :reason-unknown)\n", "@@FB_WHY") {
                        if reason.contains("incomplete (theory array)") {
                            break;
                        }
                    }
                }
            }
            let w = ensure_worker(worker)
                .map_err(|e| Diag::error("K0303", f.span, e).with_hint("install z3 (e.g. `pip install z3-solver`) or set KEI_Z3"))?;
            if res == "sat" {
                let shown: &[(String, String, TypeRef)] = if vc.vars.is_empty() { &params } else { &vc.vars };
                if !shown.is_empty() || !params.is_empty() {
                    // the entry values of the arguments follow, for replaying the counterexample
                    let mut terms: Vec<&str> = shown.iter().map(|p| p.1.as_str()).collect();
                    if !vc.vars.is_empty() {
                        terms.extend(params.iter().map(|p| p.1.as_str()));
                    }
                    let gv = format!("(get-value ({}))\n", terms.join(" "));
                    let vals = match w.send_and_read_until(&gv, "@@FB_VAL") {
                        Ok(o) => o,
                        Err(e) => {
                            *worker = None;
                            return Err(
                                Diag::error("K0303", f.span, e).with_hint("install z3 (e.g. `pip install z3-solver`) or set KEI_Z3")
                            );
                        }
                    };
                    for line in vals.lines() {
                        if !line.starts_with("(error") {
                            vc_vals[i].push_str(line);
                            vc_vals[i].push('\n');
                        }
                    }
                }
                if f.kind == FnKind::Example && vc.kind == "assertion" {
                    // the contracts allow another outcome; do they allow this one at all?
                    let mut q = base_hdr.clone();
                    q.push_str(&assumed);
                    q.push_str("(assert ");
                    q.push_str(&vc.goal);
                    q.push_str(")\n(check-sat)\n");
                    let w = ensure_worker(worker).map_err(|e| {
                        Diag::error("K0303", f.span, e).with_hint("install z3 (e.g. `pip install z3-solver`) or set KEI_Z3")
                    })?;
                    if let Ok(out) = w.send_and_read_until(&q, "@@FB_SAT") {
                        vc_contradicts[i] = out.lines().any(|l| l.trim() == "unsat");
                    } else {
                        *worker = None;
                    }
                }
            }
            vc_status[i] = Some(res);
        }
    }

    if perturb_seed() != 0 {
        SOLVER_TIMES.lock().unwrap().push((f.name.clone(), t1.elapsed().as_secs_f64()));
    }
    if trace {
        eprintln!(
            "trace {}: {} obligations, {} KB, exec {:?}, solver {:?}",
            f.name,
            g.vcs.len(),
            total_script_bytes / 1024,
            t1 - t0,
            t1.elapsed()
        );
    }

    let mut proved = 0;
    let mut status = Status::Proved;
    for (i, vc) in g.vcs.iter().enumerate() {
        let res = vc_status[i].as_deref().unwrap_or("");
        let vals = &vc_vals[i];
        let severity = if f.kind == FnKind::Property { "warning" } else { "error" };
        match res {
            "unsat" => proved += 1,
            "sat" => {
                status = Status::Failed;
                let shown: &[(String, String, TypeRef)] = if vc.vars.is_empty() { &params } else { &vc.vars };
                let values = parse_values(vals);
                let cex: Vec<(String, String)> = shown
                    .iter()
                    .enumerate()
                    .map(|(j, (user, _, ty))| (user.clone(), values.get(j).map(|v| render(ctx.prog, v, ty)).unwrap_or_else(|| "?".into())))
                    .collect();
                let mut d = Diag::error("K0301", vc.span, format!("in `{}`: cannot prove {}", f.name, vc.kind));
                let example = f.kind == FnKind::Example && vc.kind == "assertion";
                if example {
                    d.message = if vc_contradicts[i] {
                        format!("in `{}`: the example contradicts the contracts: no outcome they allow satisfies this assertion", f.name)
                    } else {
                        format!("in `{}`: the contracts do not decide this example's assertion; the counterexample is another outcome they allow", f.name)
                    };
                }
                d.counterexample = Some(cex.clone());
                d.inputs = Some(if vc.vars.is_empty() {
                    cex
                } else {
                    params
                        .iter()
                        .enumerate()
                        .map(|(j, (user, _, ty))| {
                            (user.clone(), values.get(shown.len() + j).map(|v| render(ctx.prog, v, ty)).unwrap_or_else(|| "?".into()))
                        })
                        .collect()
                });
                d.hint = Some(opaque_hint(&opaque_context(&g, vc), &g.revealed).unwrap_or_else(|| {
                    if !example {
                        hint_for(&vc.kind)
                    } else if vc_contradicts[i] {
                        "either the example or a contract is wrong: decide which behavior is wanted before changing either".into()
                    } else {
                        "strengthen the `ensures` of the functions the example calls until they decide this outcome, or correct the example"
                            .into()
                    }
                }));
                d.severity = severity;
                diags.push(d);
            }
            _ => {
                if status == Status::Proved {
                    status = Status::Unknown;
                }
                let mut d = Diag::error(
                    "K0302",
                    vc.span,
                    format!("in `{}`: could not decide {} (solver: {})", f.name, vc.kind, if res.is_empty() { "no answer" } else { res }),
                );
                d.hint = Some(
                    opaque_hint(&opaque_context(&g, vc), &g.revealed)
                        .unwrap_or_else(|| "add an intermediate `assert`, strengthen a loop invariant, or split the function".into()),
                );
                // the obligation as a Lean 4 theorem, when it translates exactly (roadmap V6)
                let consts: Vec<(String, String)> = g.decls.iter().map(|(_, n, s, _)| (n.clone(), s.clone())).collect();
                let facts: Vec<&str> = vc.assume.iter().map(|&id| g.facts[id as usize].text.as_str()).collect();
                if let Some(st) = crate::lean::statement(&consts, &facts, &vc.goal) {
                    d.lean = Some(serde_json::json!({ "name": crate::lean::theorem_name(&f.name, &vc.kind, &st), "statement": st }));
                }
                d.severity = severity;
                diags.push(d);
            }
        }
    }
    Ok((FnReport { name: f.name.clone(), kind, status, obligations: g.vcs.len(), proved, lean: 0 }, diags))
}

/// The goal of an obligation, then its assumptions: where an unrevealed
/// opaque spec fn may hide what the proof needs.
fn opaque_context(g: &Gen, vc: &Vc) -> String {
    let mut s = vc.goal.clone();
    for &id in &vc.assume {
        if let Some(f) = g.facts.get(id as usize) {
            s.push_str(&f.text);
        }
    }
    s
}

/// A goal that speaks of an opaque spec fn that was not revealed may need
/// its definition (roadmap V5).
fn opaque_hint(goal: &str, revealed: &std::collections::HashSet<String>) -> Option<String> {
    let mut hidden: Vec<&str> = vec![];
    for part in goal.split("|op_").skip(1) {
        let name = decl_name(&part[..part.find('|')?]);
        if !revealed.contains(name) && !hidden.contains(&name) {
            hidden.push(name);
        }
    }
    let shown: Vec<String> = hidden.iter().map(|n| format!("`{}`", n.rsplit('/').next().unwrap_or(n))).collect();
    let first = hidden.first()?;
    let short = first.rsplit('/').next().unwrap_or(first);
    Some(format!(
        "the definition of the opaque spec fn {} is hidden here; if the proof needs it, add `reveal {short}` before this point",
        shown.join(", ")
    ))
}

fn hint_for(kind: &str) -> String {
    if kind.contains("overflow") {
        "add a `requires` bounding the inputs, or restructure the arithmetic (e.g. `lo + (hi - lo) / 2`)".into()
    } else if kind.contains("division") {
        "add `requires d != 0` (and exclude MIN / -1) or check the divisor before dividing".into()
    } else if kind.contains("index") {
        "prove `0 <= i && i < len(a)` first: add a `requires`, a loop invariant, or an `if` guard".into()
    } else if kind.contains("invariant") {
        "the loop invariant is too weak or wrong; it must hold before the loop and after every iteration".into()
    } else if kind.starts_with("termination: `decreases` of") {
        "the function's `decreases` measure must be >= 0 on entry and strictly smaller at each recursive call".into()
    } else if kind.contains("decreases") {
        "choose a measure that is >= 0 inside the loop and shrinks every iteration".into()
    } else if kind.contains("precondition") {
        "the caller must establish the callee's `requires`; add a check or a `requires` to the caller".into()
    } else if kind.contains("postcondition") {
        "the body does not establish `ensures` for the counterexample inputs: fix the body (a long body proves more easily split into small helper functions with their own contracts); change the contract only if it is wrong".into()
    } else if kind.contains("satisfies") {
        "the value may violate the refinement type; add a check or strengthen the precondition".into()
    } else {
        "inspect the counterexample".into()
    }
}

/// Ask the solver for inputs that satisfy a function's precondition and lie as
/// close as possible to the given targets. Used to seed property-based tests.
/// Only for functions whose parameters are all Int/Bool.
pub fn smt_seeds(prog: &Program, f: &FnDecl, targets: &[Vec<i64>]) -> Vec<Vec<i64>> {
    if !f.params.iter().all(|p| matches!(prog.base(&p.ty), TypeRef::Int | TypeRef::Bool)) {
        return Vec::new();
    }
    let ctx = ProgCtx::new(prog);
    let mut g = Gen::new(&ctx);
    let (st, params) = entry_state(&mut g, f);
    if params.is_empty() {
        return Vec::new();
    }
    let mut script = String::new();
    script.push_str("(set-option :produce-models true)\n");
    script.push_str("(set-option :timeout 1500)\n");
    script.push_str(ctx.datatypes_full());
    script.push_str(PRELUDE);
    script.push_str(STR_PRELUDE);
    g.prepare_rec();
    g.declare_fapps();
    script.push_str(&g.rec_defs);
    for (_, n, so, _) in &g.decls {
        let _ = writeln!(script, "(declare-const {n} {so})");
    }
    for &(_, _, full_fid) in &g.str_lit_facts {
        script.push_str("(assert ");
        script.push_str(&g.facts[full_fid as usize].text);
        script.push_str(")\n");
    }
    let pnames: Vec<String> = params.iter().map(|p| p.1.clone()).collect();
    for (i, tg) in targets.iter().enumerate() {
        script.push_str("(push 1)\n");
        for &fid in &st.assume {
            script.push_str("(assert ");
            script.push_str(&g.facts[fid as usize].text);
            script.push_str(")\n");
        }
        let mut dist = Vec::new();
        for (p, t) in params.iter().zip(tg) {
            if prog.base(&p.2) == TypeRef::Int {
                let tl = int_lit(*t);
                let c = &p.1;
                dist.push(format!("(ite (>= {c} {tl}) (- {c} {tl}) (- {tl} {c}))"));
            }
        }
        if !dist.is_empty() {
            let _ = writeln!(script, "(minimize (+ 0 {}))", dist.join(" "));
        }
        let _ = writeln!(script, "(echo \"@@S {i}\")\n(check-sat)\n(get-value ({}))\n(pop 1)", pnames.join(" "));
    }
    let out = match run_solver(&script) {
        Ok(o) => o,
        Err(_) => return Vec::new(),
    };
    let mut seeds = Vec::new();
    for chunk in out.split("@@S ").skip(1) {
        let mut lines = chunk.lines();
        lines.next();
        let res = lines.next().unwrap_or("").trim();
        if res != "sat" {
            continue;
        }
        let rest: String = lines.filter(|l| !l.starts_with("(error")).collect::<Vec<_>>().join("\n");
        let vals = parse_values(&rest);
        let mut row = Vec::new();
        let mut ok = vals.len() == params.len();
        for (v, p) in vals.iter().zip(&params) {
            let s = render(prog, v, &p.2);
            if prog.base(&p.2) == TypeRef::Bool {
                row.push(if s == "true" { 1 } else { 0 });
            } else {
                match s.parse::<i64>() {
                    Ok(x) => row.push(x),
                    Err(_) => ok = false,
                }
            }
        }
        if ok && !seeds.contains(&row) {
            seeds.push(row);
        }
    }
    seeds
}
