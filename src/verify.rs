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
use std::collections::HashMap;
use std::io::Write;
use std::process::{Command, Stdio};

const MIN: &str = "(- 9223372036854775808)";
const MAX: &str = "9223372036854775807";

const PRELUDE: &str = "(define-fun tdiv ((a Int) (b Int)) Int (ite (>= a 0) (ite (> b 0) (div a b) (- (div a (- b)))) (ite (> b 0) (- (div (- a) b)) (div (- a) (- b)))))
(define-fun tmod ((a Int) (b Int)) Int (- a (* b (tdiv a b))))
";

#[derive(Debug, Clone)]
struct Vc {
    kind: String,
    span: Span,
    assume: Vec<String>,
    goal: String,
    /// user-visible variables in scope: (name, SMT term, type)
    vars: Vec<(String, String, TypeRef)>,
}

type Env = HashMap<String, (String, TypeRef)>;

#[derive(Clone)]
struct State {
    env: Env,
    assume: Vec<String>,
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
}

pub struct Outcome {
    pub reports: Vec<FnReport>,
    pub diags: Vec<Diag>,
}

pub fn z3_path() -> String {
    std::env::var("KEI_Z3").unwrap_or_else(|_| "z3".to_string())
}

/// Mangled name of a (base) value type, used for SMT sorts and C helpers.
pub fn tid(prog: &Program, t: &TypeRef) -> String {
    match prog.base(t) {
        TypeRef::Int => "int".into(),
        TypeRef::Bool => "bool".into(),
        TypeRef::Str => "str".into(),
        TypeRef::Named(n) => n,
        TypeRef::Array(e) => format!("arr_{}", tid(prog, &e)),
        _ => "unit".into(),
    }
}

fn sort(prog: &Program, t: &TypeRef) -> String {
    match prog.base(t) {
        TypeRef::Int => "Int".into(),
        TypeRef::Bool => "Bool".into(),
        TypeRef::Str => "Str".into(),
        TypeRef::Named(n) => format!("T_{n}"),
        TypeRef::Array(e) => format!("Arr_{}", tid(prog, &e)),
        _ => "Int".into(),
    }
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

/// `declare-datatypes` for every struct, enum, and array-of-T used by the program.
fn datatypes(prog: &Program) -> String {
    let mut names = Vec::new();
    let mut bodies = Vec::new();
    for s in &prog.structs {
        names.push(format!("(T_{} 0)", s.name));
        let fs: Vec<String> = s.fields.iter().map(|(f, t)| format!("({}__{} {})", s.name, f, sort(prog, t))).collect();
        bodies.push(format!("((mk_{} {}))", s.name, fs.join(" ")));
    }
    for e in &prog.enums {
        names.push(format!("(T_{} 0)", e.name));
        let vs: Vec<String> = e
            .variants
            .iter()
            .map(|v| {
                if v.fields.is_empty() {
                    format!("(V_{})", v.name)
                } else {
                    let fs: Vec<String> =
                        v.fields.iter().enumerate().map(|(i, t)| format!("(V_{}__{} {})", v.name, i, sort(prog, t))).collect();
                    format!("(V_{} {})", v.name, fs.join(" "))
                }
            })
            .collect();
        bodies.push(format!("({})", vs.join(" ")));
    }
    // Str: a byte string, modelled like an array of bytes
    names.push("(Str 0)".into());
    bodies.push("((mk_Str (dat_Str (Array Int Int)) (ln_Str Int)))".into());
    let mut elems: Vec<TypeRef> = vec![TypeRef::Int, TypeRef::Bool, TypeRef::Str];
    elems.extend(prog.structs.iter().map(|s| TypeRef::Named(s.name.clone())));
    elems.extend(prog.enums.iter().map(|e| TypeRef::Named(e.name.clone())));
    for et in elems {
        let a = format!("Arr_{}", tid(prog, &et));
        names.push(format!("({a} 0)"));
        bodies.push(format!("((mk_{a} (dat_{a} (Array Int {})) (ln_{a} Int)))", sort(prog, &et)));
    }
    format!("(declare-datatypes ({}) ({}))\n", names.join(" "), bodies.join(" "))
}

struct Gen<'a> {
    prog: &'a Program,
    fresh: usize,
    decls: Vec<(String, String)>,
    vcs: Vec<Vc>,
    cur_vars: Vec<(String, String, TypeRef)>,
    /// evaluating an `assert`: calls to functions are modular, not inlined
    in_assert: bool,
    /// recursion groups of the call graph
    groups: std::collections::HashMap<String, usize>,
    /// group and termination measure of the function being verified
    cur_measure: Option<(usize, String)>,
    /// new values of `&x` arguments, applied once the statement is evaluated
    pending: Vec<(String, String)>,
    /// long string literals, interned as constants: text -> name
    lits: std::collections::HashMap<String, String>,
    /// assertions defining the interned literals (stated once per script)
    defs: Vec<String>,
}

impl<'a> Gen<'a> {
    fn new(prog: &'a Program) -> Self {
        Gen {
            prog,
            fresh: 0,
            decls: Vec::new(),
            vcs: Vec::new(),
            cur_vars: Vec::new(),
            in_assert: false,
            lits: std::collections::HashMap::new(),
            defs: Vec::new(),
            groups: crate::ast::recursion_groups(prog),
            cur_measure: None,
            pending: Vec::new(),
        }
    }

    fn fresh_const(&mut self, base: &str, ty: &TypeRef) -> String {
        self.fresh += 1;
        let n = format!("{base}@{}", self.fresh);
        let s = sort(self.prog, ty);
        self.decls.push((n.clone(), s));
        n
    }

    fn vc(&mut self, kind: impl Into<String>, span: Span, assume: &[String], goal: String) {
        let vars = self.cur_vars.clone();
        self.vcs.push(Vc { kind: kind.into(), span, assume: assume.to_vec(), goal, vars });
    }

    fn arr_name(&self, elem: &TypeRef) -> String {
        format!("Arr_{}", tid(self.prog, elem))
    }

    fn default_of(&mut self, t: &TypeRef) -> String {
        match self.prog.base(t) {
            TypeRef::Int => "0".into(),
            TypeRef::Bool => "false".into(),
            TypeRef::Str => "(mk_Str ((as const (Array Int Int)) 0) 0)".into(),
            _ => self.fresh_const("default", t),
        }
    }

    /// Predicates implied by a type for term `t`.
    fn type_facts(&mut self, ty: &TypeRef, t: &str) -> Vec<String> {
        let mut out = Vec::new();
        match ty {
            TypeRef::Int => out.push(in_range(t)),
            TypeRef::Str => {
                out.push(format!("(<= 0 (ln_Str {t}))"));
                out.push(format!("(<= (ln_Str {t}) {MAX})"));
                self.fresh += 1;
                let k = format!("k@{}", self.fresh);
                out.push(format!("(forall (({k} Int)) (and (<= 0 (select (dat_Str {t}) {k})) (<= (select (dat_Str {t}) {k}) 255)))"));
            }
            TypeRef::Array(e) => {
                let a = self.arr_name(e);
                out.push(format!("(<= 0 (ln_{a} {t}))"));
                out.push(format!("(<= (ln_{a} {t}) {MAX})"));
                self.fresh += 1;
                let k = format!("k@{}", self.fresh);
                let inner = self.type_facts(e, &format!("(select (dat_{a} {t}) {k})"));
                if !inner.is_empty() {
                    out.push(format!("(forall (({k} Int)) (and {}))", inner.join(" ")));
                }
            }
            TypeRef::Named(n) => {
                if let Some(alias) = self.prog.find_type(n).cloned() {
                    out.extend(self.type_facts(&alias.base, t));
                    let mut env = Env::new();
                    env.insert("self".to_string(), (t.to_string(), alias.base.clone()));
                    let mut scratch = Vec::new();
                    out.push(self.eval(&alias.pred, &env, &mut scratch, true).0);
                } else if let Some(s) = self.prog.find_struct(n).cloned() {
                    for (f, ft) in &s.fields {
                        let sel = format!("({}__{} {t})", s.name, f);
                        out.extend(self.type_facts(ft, &sel));
                    }
                } else if let Some(en) = self.prog.find_enum(n).cloned() {
                    for v in &en.variants {
                        let mut inner = Vec::new();
                        for (i, ft) in v.fields.iter().enumerate() {
                            inner.extend(self.type_facts(ft, &format!("(V_{}__{} {t})", v.name, i)));
                        }
                        if !inner.is_empty() {
                            out.push(format!("(=> ((_ is V_{}) {t}) (and {}))", v.name, inner.join(" ")));
                        }
                    }
                }
            }
            _ => {}
        }
        out
    }

    /// Obligations that a value of type `got` satisfies the refinements of `want`.
    fn check_refinement(&mut self, want: &TypeRef, term: &str, what: String, span: Span, assume: &[String]) {
        if refines(self.prog, want) {
            let facts = self.type_facts(want, term);
            for g in facts {
                self.vc(what.clone(), span, assume, g);
            }
        }
    }

    /// Evaluate an expression to an SMT term and its type. In exec mode, safety
    /// obligations are recorded under `assume`, and facts about call results are
    /// appended to it.
    fn eval(&mut self, e: &Expr, env: &Env, assume: &mut Vec<String>, spec: bool) -> (String, TypeRef) {
        match &e.kind {
            ExprKind::Int(v) => (int_lit(*v), TypeRef::Int),
            ExprKind::Bool(b) => (b.to_string(), TypeRef::Bool),
            ExprKind::Str(text) => {
                let mut data = "(store ".repeat(text.len());
                data.push_str("((as const (Array Int Int)) 0)");
                for (i, b) in text.bytes().enumerate() {
                    data.push_str(&format!(" {i} {b})"));
                }
                let term = format!("(mk_Str {data} {})", text.len());
                if text.len() <= 32 {
                    return (term, TypeRef::Str);
                }
                // long literals are defined once instead of repeated in every assumption
                if let Some(n) = self.lits.get(text) {
                    return (n.clone(), TypeRef::Str);
                }
                let n = format!("strlit{}", self.lits.len());
                self.decls.push((n.clone(), "Str".into()));
                self.defs.push(format!("(assert (= {n} {term}))\n"));
                self.lits.insert(text.clone(), n.clone());
                (n, TypeRef::Str)
            }
            ExprKind::Var(n) => match env.get(n) {
                Some(x) => x.clone(),
                None => {
                    if self.prog.find_variant(n).is_some() {
                        return self.eval(&Expr { kind: ExprKind::Call(n.clone(), vec![]), span: e.span }, env, assume, spec);
                    }
                    ("0".into(), TypeRef::Int)
                }
            },
            ExprKind::Unary(UnOp::Not, x) => (format!("(not {})", self.eval(x, env, assume, spec).0), TypeRef::Bool),
            ExprKind::Unary(UnOp::Neg, x) => {
                let t = format!("(- {})", self.eval(x, env, assume, spec).0);
                if !spec {
                    self.vc("integer overflow in negation", e.span, assume, in_range(&t));
                }
                (t, TypeRef::Int)
            }
            ExprKind::Binary(op, a, b) => {
                let (ta, tya) = self.eval(a, env, assume, spec);
                if self.prog.base(&tya) == TypeRef::Str && matches!(op, BinOp::Add | BinOp::Eq | BinOp::Ne) {
                    let tb = self.eval(b, env, assume, spec).0;
                    return match op {
                        BinOp::Add => {
                            let t = format!("(str_cat {ta} {tb})");
                            // A result longer than memory cannot exist: the runtime aborts
                            // (out of memory) before that, so execution continues only
                            // when the length fits.
                            if !spec {
                                assume.push(format!("(<= (ln_Str {t}) {MAX})"));
                            }
                            (t, TypeRef::Str)
                        }
                        BinOp::Eq => (format!("(str_eq {ta} {tb})"), TypeRef::Bool),
                        _ => (format!("(not (str_eq {ta} {tb}))"), TypeRef::Bool),
                    };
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
                self.fresh += 1;
                let qv = format!("{v}@{}", self.fresh);
                let mut env2 = env.clone();
                env2.insert(v.clone(), (qv.clone(), TypeRef::Int));
                let mut scratch = Vec::new();
                let tb = self.eval(body, &env2, &mut scratch, true).0;
                // facts produced inside the body (e.g. from modular calls) are scoped to it
                let tb = if scratch.is_empty() { tb } else { format!("(and {} {tb})", scratch.join(" ")) };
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
                let d = self.default_of(&et);
                let mut data = format!("((as const (Array Int {})) {d})", sort(self.prog, &et));
                for (i, t) in terms.iter().enumerate() {
                    data = format!("(store {data} {i} {t})");
                }
                (format!("(mk_{a} {data} {})", terms.len()), TypeRef::Array(Box::new(et)))
            }
            ExprKind::Index(arr, idx) => {
                let (ta, ty) = self.eval(arr, env, assume, spec);
                let (ti, _) = self.eval(idx, env, assume, spec);
                if self.prog.base(&ty) == TypeRef::Str {
                    if !spec {
                        self.vc("string index in bounds", e.span, assume, format!("(and (<= 0 {ti}) (< {ti} (ln_Str {ta})))"));
                    }
                    return (format!("(select (dat_Str {ta}) {ti})"), TypeRef::Int);
                }
                let elem = match self.prog.base(&ty) {
                    TypeRef::Array(e) => *e,
                    _ => TypeRef::Int,
                };
                let a = self.arr_name(&elem);
                if !spec {
                    self.vc("array index in bounds", e.span, assume, format!("(and (<= 0 {ti}) (< {ti} (ln_{a} {ta})))"));
                }
                (format!("(select (dat_{a} {ta}) {ti})"), elem)
            }
            ExprKind::Field(x, f) => {
                let (tx, ty) = self.eval(x, env, assume, spec);
                let sname = match self.prog.base(&ty) {
                    TypeRef::Named(n) => n,
                    _ => String::new(),
                };
                let fty = self
                    .prog
                    .find_struct(&sname)
                    .and_then(|s| s.fields.iter().find(|(n, _)| n == f).map(|x| x.1.clone()))
                    .unwrap_or(TypeRef::Int);
                (format!("({sname}__{f} {tx})"), fty)
            }
            ExprKind::StructLit(name, fields) => {
                let s = self.prog.find_struct(name).cloned().unwrap();
                let mut vals = Vec::new();
                for (f, ft) in &s.fields {
                    let x = &fields.iter().find(|(n, _)| n == f).unwrap().1;
                    let (t, _) = self.eval(x, env, assume, spec);
                    if !spec {
                        self.check_refinement(ft, &t, format!("field `{f}` satisfies its type"), x.span, &assume.clone());
                    }
                    vals.push(t);
                }
                let t = if vals.is_empty() { format!("mk_{name}") } else { format!("(mk_{name} {})", vals.join(" ")) };
                (t, TypeRef::Named(name.clone()))
            }
            ExprKind::Is(x, v) => {
                let (tx, _) = self.eval(x, env, assume, spec);
                (format!("((_ is V_{v}) {tx})"), TypeRef::Bool)
            }
            ExprKind::Match(scrut, arms) => {
                let (ts, ty) = self.eval(scrut, env, assume, spec);
                let en = match self.prog.base(&ty) {
                    TypeRef::Named(n) => self.prog.find_enum(&n).cloned().unwrap(),
                    _ => unreachable!(),
                };
                let mut conds = Vec::new();
                let mut vals = Vec::new();
                let mut out_ty = TypeRef::Int;
                let mut prior: Vec<String> = Vec::new();
                for (pat, body) in arms {
                    let (cond, env2) = self.bind_pattern(&en, pat, &ts, env, &prior);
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
            // the value the callee starts from; the update is applied by the statement
            ExprKind::Inout(n) => env.get(n).cloned().unwrap_or(("0".into(), TypeRef::Int)),
        }
    }

    /// Evaluate under an extra guard; facts produced inside are kept as implications.
    fn guarded<T>(&mut self, g: &str, assume: &mut Vec<String>, f: impl FnOnce(&mut Self, &mut Vec<String>) -> T) -> T {
        let mut inner = assume.clone();
        inner.push(g.to_string());
        let base = inner.len();
        let r = f(self, &mut inner);
        for fact in inner.drain(base..) {
            assume.push(format!("(=> {g} {fact})"));
        }
        r
    }

    /// Condition under which `pat` matches `scrut`, and the environment with its bindings.
    fn bind_pattern(&mut self, en: &EnumDecl, pat: &Pattern, scrut: &str, env: &Env, prior: &[String]) -> (String, Env) {
        let mut env2 = env.clone();
        match pat {
            Pattern::Wildcard => {
                let c = if prior.is_empty() { "true".to_string() } else { format!("(not (or false {}))", prior.join(" ")) };
                (c, env2)
            }
            Pattern::Variant { name, binds } => {
                let v = en.variants.iter().find(|v| &v.name == name).unwrap();
                for (i, (b, ft)) in binds.iter().zip(&v.fields).enumerate() {
                    env2.insert(b.clone(), (format!("(V_{}__{} {scrut})", name, i), ft.clone()));
                }
                (format!("((_ is V_{name}) {scrut})"), env2)
            }
        }
    }

    fn call(&mut self, e: &Expr, name: &str, args: &[Expr], env: &Env, assume: &mut Vec<String>, spec: bool) -> (String, TypeRef) {
        let targs: Vec<(String, TypeRef)> = args.iter().map(|a| self.eval(a, env, assume, spec)).collect();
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
            "len" if self.prog.base(&targs[0].1) == TypeRef::Str => return (format!("(ln_Str {})", targs[0].0), TypeRef::Int),
            "push" => {
                let (xs, at) = &targs[0];
                let (v, _) = &targs[1];
                let elem = match self.prog.base(at) {
                    TypeRef::Array(e) => *e,
                    _ => TypeRef::Int,
                };
                if !spec {
                    self.check_refinement(&elem, v, "pushed element satisfies its type".into(), args[1].span, &assume.clone());
                }
                let a = self.arr_name(&elem);
                let t = format!("(mk_{a} (store (dat_{a} {xs}) (ln_{a} {xs}) {v}) (+ (ln_{a} {xs}) 1))");
                // longer than memory is impossible: the runtime aborts first
                if !spec {
                    assume.push(format!("(<= (ln_{a} {t}) {MAX})"));
                }
                return (t, at.clone());
            }
            "to_str" => {
                let t = format!("(str_of_int {})", targs[0].0);
                let facts = self.type_facts(&TypeRef::Str, &t);
                assume.extend(facts);
                assume.push(format!("(and (<= 1 (ln_Str {t})) (<= (ln_Str {t}) 20))"));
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
                let elem = match self.prog.base(&targs[0].1) {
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
                let t = format!("(mk_{a} ((as const (Array Int {})) {v}) {n})", sort(self.prog, et));
                return (t, TypeRef::Array(Box::new(et.clone())));
            }
            _ => {}
        }
        if let Some((en, vi)) = self.prog.find_variant(name) {
            let v = en.variants[vi].clone();
            let ename = en.name.clone();
            if !spec {
                for ((t, _), (ft, a)) in targs.iter().zip(v.fields.iter().zip(args)) {
                    self.check_refinement(ft, t, format!("argument of `{name}` satisfies its type"), a.span, &assume.clone());
                }
            }
            let t = if targs.is_empty() {
                format!("V_{name}")
            } else {
                format!("(V_{name} {})", targs.iter().map(|x| x.0.clone()).collect::<Vec<_>>().join(" "))
            };
            return (t, TypeRef::Named(ename));
        }
        let f = match self.prog.find_fn(name) {
            Some(f) => f.clone(),
            None => return ("0".into(), TypeRef::Int),
        };
        let mut cenv = Env::new();
        for (p, (t, _)) in f.params.iter().zip(&targs) {
            if p.ty != TypeRef::Io {
                cenv.insert(p.name.clone(), (t.clone(), p.ty.clone()));
            }
        }
        let recursive = self.groups.contains_key(name);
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
            for (p, (t, _)) in f.params.iter().zip(&targs) {
                if p.ty != TypeRef::Io {
                    self.check_refinement(
                        &p.ty,
                        t,
                        format!("argument `{}` of `{name}` satisfies its type", p.name),
                        e.span,
                        &assume.clone(),
                    );
                }
            }
            for r in &f.requires {
                let mut scratch = Vec::new();
                let g = self.eval(r, &cenv, &mut scratch, true).0;
                self.vc(format!("precondition of `{name}`"), e.span, assume, g);
            }
            // termination: the measure decreases at every call within the recursion group
            if let (Some((grp, m)), Some(d)) = (self.cur_measure.clone(), f.decreases.as_ref()) {
                if self.groups.get(name) == Some(&grp) {
                    let mut scratch = Vec::new();
                    let callee = self.eval(d, &cenv, &mut scratch, true).0;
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
        // `inout` arguments: the callee leaves an unknown value of the
        // parameter's type, described only by the postcondition.
        for (p, a) in f.params.iter().zip(args) {
            if let (true, ExprKind::Inout(x)) = (p.inout, &a.kind) {
                let entry = cenv.get(&p.name).cloned().unwrap();
                let c = self.fresh_const(x, &p.ty);
                let facts = self.type_facts(&p.ty, &c);
                assume.extend(facts);
                cenv.insert(old_key(&p.name), entry);
                cenv.insert(p.name.clone(), (c.clone(), p.ty.clone()));
                self.pending.push((x.clone(), c));
            }
        }
        let r = if f.ret == TypeRef::Unit {
            "0".to_string()
        } else {
            let r = self.fresh_const(&format!("{name}_result"), &f.ret);
            let facts = self.type_facts(&f.ret, &r);
            assume.extend(facts);
            cenv.insert("result".into(), (r.clone(), f.ret.clone()));
            r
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
                Some(p) => assume.push(format!("(=> {p} {fact})")),
                None => assume.push(fact),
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
            assume.push(format!("(= {r} {t})"));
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
        let c = self.fresh_const(name, ty);
        st.assume.push(format!("(= {c} {term})"));
        st.env.insert(name.to_string(), (c, ty.clone()));
    }

    fn check_ensures(&mut self, f: &FnDecl, st: &State, result: Option<String>, span: Span) {
        let mut env = st.env.clone();
        if let Some(r) = &result {
            env.insert("result".into(), (r.clone(), f.ret.clone()));
            self.check_refinement(&f.ret, r, "return value satisfies its type".into(), span, &st.assume);
        }
        for en in &f.ensures {
            let mut a = st.assume.clone();
            let g = self.eval(en, &env, &mut a, true).0;
            self.vc("postcondition", en.span, &a, g);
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

    fn snapshot(&mut self, st: &State, f: &FnDecl) {
        let mut v = Vec::new();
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
        self.cur_vars = v;
    }

    fn stmt(&mut self, f: &FnDecl, s: &Stmt, mut st: State) -> Vec<State> {
        self.snapshot(&st, f);
        match &s.kind {
            StmtKind::Let { name, ty, init, .. } => {
                let env = st.env.clone();
                let (t, ity) = self.eval(init, &env, &mut st.assume, false);
                self.apply_pending(&mut st);
                let ty = ty.clone().unwrap_or(ity);
                self.check_refinement(&ty, &t, format!("`{name}` satisfies its type"), s.span, &st.assume.clone());
                self.bind(&mut st, name, &ty, t);
                vec![st]
            }
            StmtKind::Assign { name, value } => {
                let env = st.env.clone();
                let (t, _) = self.eval(value, &env, &mut st.assume, false);
                self.apply_pending(&mut st);
                let ty = st.env.get(name).map(|x| x.1.clone()).unwrap_or(TypeRef::Int);
                self.check_refinement(&ty, &t, format!("`{name}` satisfies its type"), s.span, &st.assume.clone());
                self.bind(&mut st, name, &ty, t);
                vec![st]
            }
            StmtKind::AssignIndex { name, index, value } => {
                let env = st.env.clone();
                let (ti, _) = self.eval(index, &env, &mut st.assume, false);
                let (tv, _) = self.eval(value, &env, &mut st.assume, false);
                let (ta, ty) = st.env.get(name).cloned().unwrap();
                let elem = match self.prog.base(&ty) {
                    TypeRef::Array(e) => *e,
                    _ => TypeRef::Int,
                };
                let a = self.arr_name(&elem);
                self.vc("array index in bounds", s.span, &st.assume.clone(), format!("(and (<= 0 {ti}) (< {ti} (ln_{a} {ta})))"));
                self.check_refinement(&elem, &tv, format!("element of `{name}` satisfies its type"), s.span, &st.assume.clone());
                let nt = format!("(mk_{a} (store (dat_{a} {ta}) {ti} {tv}) (ln_{a} {ta}))");
                self.bind(&mut st, name, &ty, nt);
                vec![st]
            }
            StmtKind::AssignField { name, field, value } => {
                let env = st.env.clone();
                let (tv, _) = self.eval(value, &env, &mut st.assume, false);
                let (ts, ty) = st.env.get(name).cloned().unwrap();
                let sname = match self.prog.base(&ty) {
                    TypeRef::Named(n) => n,
                    _ => String::new(),
                };
                let sd = self.prog.find_struct(&sname).cloned().unwrap();
                let vals: Vec<String> =
                    sd.fields.iter().map(|(f, _)| if f == field { tv.clone() } else { format!("({sname}__{f} {ts})") }).collect();
                if let Some((_, ft)) = sd.fields.iter().find(|(f, _)| f == field) {
                    self.check_refinement(ft, &tv, format!("field `{field}` satisfies its type"), s.span, &st.assume.clone());
                }
                self.bind(&mut st, name, &ty, format!("(mk_{sname} {})", vals.join(" ")));
                vec![st]
            }
            StmtKind::If { cond, then_b, else_b } => {
                let env = st.env.clone();
                let (c, _) = self.eval(cond, &env, &mut st.assume, false);
                let mut ts = st.clone();
                ts.assume.push(c.clone());
                let mut es = st;
                es.assume.push(format!("(not {c})"));
                let mut out = self.exec(f, then_b, vec![ts]);
                out.extend(self.exec(f, else_b, vec![es]));
                out
            }
            StmtKind::Match { scrut, arms } => {
                let env = st.env.clone();
                let (ts, ty) = self.eval(scrut, &env, &mut st.assume, false);
                let en = match self.prog.base(&ty) {
                    TypeRef::Named(n) => self.prog.find_enum(&n).cloned().unwrap(),
                    _ => unreachable!(),
                };
                let mut out = Vec::new();
                let mut prior = Vec::new();
                for (pat, body) in arms {
                    let (cond, env2) = self.bind_pattern(&en, pat, &ts, &st.env, &prior);
                    let mut arm = st.clone();
                    arm.assume.push(cond.clone());
                    // bind pattern variables to constants for readable counterexamples
                    for (k, (t, bty)) in env2.iter() {
                        if !st.env.contains_key(k) {
                            self.bind(&mut arm, k, bty, t.clone());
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
                        let facts = self.type_facts(&ty, &c);
                        h.assume.extend(facts);
                        h.env.insert(v, (c, ty));
                    }
                }
                for inv in invariants {
                    let mut a = Vec::new();
                    let t = self.eval(inv, &h.env, &mut a, true).0;
                    h.assume.extend(a);
                    h.assume.push(t);
                }
                let env = h.env.clone();
                let (c, _) = self.eval(cond, &env, &mut h.assume, false);
                let mut b = h.clone();
                b.assume.push(c.clone());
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
                h.assume.push(format!("(not {c})"));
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
            StmtKind::Assert(e) => {
                let mut a = st.assume.clone();
                self.in_assert = true;
                let g = self.eval(e, &st.env, &mut a, true).0;
                self.in_assert = false;
                self.vc("assertion", e.span, &a, g.clone());
                st.assume = a;
                st.assume.push(g);
                vec![st]
            }
            StmtKind::Expr(e) => {
                let env = st.env.clone();
                self.eval(e, &env, &mut st.assume, false);
                self.apply_pending(&mut st);
                vec![st]
            }
        }
    }
}

/// Does checking a value against this type require more than its base sort?
fn refines(prog: &Program, t: &TypeRef) -> bool {
    match t {
        TypeRef::Named(n) => {
            if prog.find_type(n).is_some() {
                true
            } else if let Some(s) = prog.find_struct(n) {
                s.fields.iter().any(|(_, ft)| refines(prog, ft))
            } else if let Some(e) = prog.find_enum(n) {
                e.variants.iter().any(|v| v.fields.iter().any(|ft| refines(prog, ft)))
            } else {
                false
            }
        }
        TypeRef::Array(e) => refines(prog, e),
        _ => false,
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
            StmtKind::While { body, .. } => assigned_vars(body, out),
            StmtKind::Let { init: e, .. } | StmtKind::Expr(e) => inout_args(e, out),
            StmtKind::Match { arms, .. } => arms.iter().for_each(|(_, b)| assigned_vars(b, out)),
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
        if p.ty == TypeRef::Io {
            continue;
        }
        let c = g.fresh_const(&p.name, &p.ty);
        let facts = g.type_facts(&p.ty, &c);
        st.assume.extend(facts);
        st.env.insert(p.name.clone(), (c.clone(), p.ty.clone()));
        if p.inout {
            st.env.insert(old_key(&p.name), (c.clone(), p.ty.clone()));
        }
        params.push((p.name.clone(), c, p.ty.clone()));
    }
    for r in &f.requires {
        let mut a = Vec::new();
        let t = g.eval(r, &st.env, &mut a, true).0;
        st.assume.extend(a);
        st.assume.push(t);
    }
    (st, params)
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
    child.stdin.take().unwrap().write_all(script.as_bytes()).map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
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

fn show(x: &Sx) -> String {
    match x {
        Sx::A(a) => a.clone(),
        Sx::L(v) => format!("({})", v.iter().map(show).collect::<Vec<_>>().join(" ")),
    }
}

/// String operations over the `Str` datatype.
const STR_PRELUDE: &str = "(define-fun str_eq ((a Str) (b Str)) Bool (and (= (ln_Str a) (ln_Str b)) (forall ((i Int)) (=> (and (<= 0 i) (< i (ln_Str a))) (= (select (dat_Str a) i) (select (dat_Str b) i))))))
(define-fun str_cat ((a Str) (b Str)) Str (mk_Str (lambda ((i Int)) (ite (< i (ln_Str a)) (select (dat_Str a) i) (select (dat_Str b) (- i (ln_Str a))))) (+ (ln_Str a) (ln_Str b))))
(define-fun str_sub ((s Str) (lo Int) (hi Int)) Str (mk_Str (lambda ((i Int)) (select (dat_Str s) (+ i lo))) (- hi lo)))
(declare-fun str_of_int (Int) Str)
";

fn header(prog: &Program, timeout_ms: u64, decls: &[(String, String)]) -> String {
    let mut s = String::new();
    s.push_str("(set-option :produce-models true)\n");
    s.push_str(&format!("(set-option :timeout {timeout_ms})\n"));
    s.push_str(&datatypes(prog));
    s.push_str(PRELUDE);
    s.push_str(STR_PRELUDE);
    for (n, so) in decls {
        s.push_str(&format!("(declare-const {n} {so})\n"));
    }
    s
}

pub fn verify(prog: &Program, timeout_ms: u64) -> Outcome {
    // Functions are independent: prove them on all cores, report in order.
    // KEI_ONLY=a,b proves only the functions whose names end with one of these (a development aid)
    let only: Vec<String> = std::env::var("KEI_ONLY").map(|v| v.split(',').map(|x| x.to_string()).collect()).unwrap_or_default();
    let fns: Vec<&FnDecl> = prog
        .fns
        .iter()
        .filter(|f| !matches!(f.kind, FnKind::Spec | FnKind::Extern))
        .filter(|f| only.is_empty() || only.iter().any(|o| f.name == *o || f.name.ends_with(&format!(".{o}"))))
        .collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results: Vec<std::sync::Mutex<Option<OneResult>>> = fns.iter().map(|_| std::sync::Mutex::new(None)).collect();
    let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).min(fns.len().max(1));
    std::thread::scope(|sc| {
        for _ in 0..workers {
            sc.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if i >= fns.len() {
                    break;
                }
                let r = verify_one(prog, fns[i], timeout_ms);
                *results[i].lock().unwrap() = Some(r);
            });
        }
    });
    let mut reports = Vec::new();
    let mut diags = Vec::new();
    for r in results {
        match r.into_inner().unwrap().expect("every function was verified") {
            Ok((rep, ds)) => {
                reports.push(rep);
                diags.extend(ds);
            }
            Err(d) => {
                diags.push(d);
                return Outcome { reports, diags };
            }
        }
    }
    Outcome { reports, diags }
}

type OneResult = Result<(FnReport, Vec<Diag>), Diag>;

fn verify_one(prog: &Program, f: &FnDecl, timeout_ms: u64) -> OneResult {
    let mut diags = Vec::new();
    let trace = std::env::var("KEI_TRACE").is_ok();
    let t0 = std::time::Instant::now();
    let mut g = Gen::new(prog);
    let (st, params) = entry_state(&mut g, f);
    if let (Some(grp), Some(d)) = (g.groups.get(&f.name).copied(), f.decreases.as_ref()) {
        let mut scratch = Vec::new();
        let m = g.eval(d, &st.env, &mut scratch, true).0;
        g.cur_measure = Some((grp, m));
    }
    let ends = g.exec(f, &f.body, vec![st]);
    if f.ret == TypeRef::Unit {
        for end in ends.iter().filter(|s| !s.returned) {
            let end = end.clone();
            g.check_ensures(f, &end, None, f.span);
        }
    }
    let kind = if f.kind == FnKind::Property { "property" } else { "function" };
    if g.vcs.is_empty() {
        return Ok((FnReport { name: f.name.clone(), kind, status: Status::Proved, obligations: 0, proved: 0 }, Vec::new()));
    }
    let mut script = header(prog, timeout_ms, &g.decls);
    script.extend(g.defs.iter().map(|d| d.as_str()));
    for (i, vc) in g.vcs.iter().enumerate() {
        script.push_str("(push 1)\n");
        for a in &vc.assume {
            script.push_str(&format!("(assert {a})\n"));
        }
        script.push_str(&format!("(assert (not {}))\n", vc.goal));
        script.push_str(&format!("(echo \"@@VC {i}\")\n(check-sat)\n"));
        let shown = if vc.vars.is_empty() { &params } else { &vc.vars };
        if !shown.is_empty() {
            let terms: Vec<String> = shown.iter().map(|p| p.1.clone()).collect();
            script.push_str(&format!("(get-value ({}))\n", terms.join(" ")));
        }
        script.push_str("(pop 1)\n");
    }
    if std::env::var("KEI_DUMP_SMT").is_ok() {
        eprintln!(";; ---- {} ----\n{script}", f.name);
    }
    let t1 = std::time::Instant::now();
    let solved = run_solver(&script);
    if trace {
        eprintln!(
            "trace {}: {} obligations, {} KB, exec {:?}, solver {:?}",
            f.name,
            g.vcs.len(),
            script.len() / 1024,
            t1 - t0,
            t1.elapsed()
        );
    }
    let out = match solved {
        Ok(o) => o,
        Err(e) => {
            return Err(Diag::error("K0303", f.span, e).with_hint("install z3 (e.g. `pip install z3-solver`) or set KEI_Z3"));
        }
    };
    let mut results: Vec<(String, String)> = vec![(String::new(), String::new()); g.vcs.len()];
    let mut cur: Option<usize> = None;
    let mut first = false;
    for line in out.lines() {
        if let Some(rest) = line.strip_prefix("@@VC ") {
            cur = rest.trim().parse().ok();
            first = true;
            continue;
        }
        if let Some(i) = cur {
            if first {
                results[i].0 = line.trim().to_string();
                first = false;
            } else if !line.starts_with("(error") {
                results[i].1.push_str(line);
                results[i].1.push('\n');
            }
        }
    }
    let mut proved = 0;
    let mut status = Status::Proved;
    for (vc, (res, vals)) in g.vcs.iter().zip(&results) {
        let severity = if f.kind == FnKind::Property { "warning" } else { "error" };
        match res.as_str() {
            "unsat" => proved += 1,
            "sat" => {
                status = Status::Failed;
                let shown = if vc.vars.is_empty() { &params } else { &vc.vars };
                let values = parse_values(vals);
                let cex: Vec<(String, String)> = shown
                    .iter()
                    .enumerate()
                    .map(|(i, (user, _, ty))| (user.clone(), values.get(i).map(|v| render(prog, v, ty)).unwrap_or_else(|| "?".into())))
                    .collect();
                let mut d = Diag::error("K0301", vc.span, format!("in `{}`: cannot prove {}", f.name, vc.kind));
                d.counterexample = Some(cex);
                d.hint = Some(hint_for(&vc.kind));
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
                d.hint = Some("add an intermediate `assert`, strengthen a loop invariant, or split the function".into());
                d.severity = severity;
                diags.push(d);
            }
        }
    }
    Ok((FnReport { name: f.name.clone(), kind, status, obligations: g.vcs.len(), proved }, diags))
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
        "the body does not establish `ensures` for the counterexample inputs; fix the body or weaken the contract".into()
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
    let mut g = Gen::new(prog);
    let (st, params) = entry_state(&mut g, f);
    if params.is_empty() {
        return Vec::new();
    }
    let mut script = header(prog, 1500, &g.decls);
    script.extend(g.defs.iter().map(|d| d.as_str()));
    let pnames: Vec<String> = params.iter().map(|p| p.1.clone()).collect();
    for (i, tg) in targets.iter().enumerate() {
        script.push_str("(push 1)\n");
        for a in &st.assume {
            script.push_str(&format!("(assert {a})\n"));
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
            script.push_str(&format!("(minimize (+ 0 {}))\n", dist.join(" ")));
        }
        script.push_str(&format!("(echo \"@@S {i}\")\n(check-sat)\n(get-value ({}))\n(pop 1)\n", pnames.join(" ")));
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
