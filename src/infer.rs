//! Candidate loop invariants (roadmap X6, ADR 0043).
//!
//! When `kei verify` cannot prove a function with loops, it looks for loop
//! invariants that would help, in the manner of Daikon and Houdini:
//!
//! 1. **Candidates** come from templates over the variables in scope at the
//!    loop: bounds between integers, lengths and the program's constants
//!    (`0 <= i`, `i <= len(xs)`, `s <= i * 1000`), facts about a prefix or
//!    suffix of an array (`forall k in 0..i: xs[k] <= best`), what the loop
//!    has written so far (`ys[i] = e` gives `forall k in 0..i: ys[k] == e`),
//!    and the `ensures` with the loop's bound replaced by its counter
//!    (`result == n * (n - 1) / 2` gives `s == i * (i - 1) / 2`).
//! 2. **Traces** from the property-based test harness, which prints the
//!    variables at every loop head, drop the candidates that some run
//!    contradicts.
//! 3. **Houdini**: the rest are added to the loops as invariants and the
//!    function is proved again; the candidates the prover refutes (on entry
//!    or after an iteration) are dropped, until all that are left hold.
//!    What is shown has been proved to hold, not only observed.
//! 4. When the survivors prove the function, the smallest set found that
//!    still does is shown, with a fix that inserts it. Otherwise they are
//!    shown only if they remove some of the failures.
//!
//! Nothing here changes a contract: an invariant only adds an obligation
//! that the prover checks.

use crate::ast::{BinOp, Expr, ExprKind, FnDecl, Pattern, Program, Quant, Stmt, StmtKind, TypeRef, UnOp};
use crate::diag::{Diag, Span};
use crate::fixes::{Edit, Fix};
use serde_json::{json, Value as J};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

/// Candidate invariants for one function.
pub struct Suggestion {
    /// (loop position, invariant text), in source order.
    pub invariants: Vec<(Span, String)>,
    /// With these invariants the function verifies.
    pub proves: bool,
    /// Failing obligations before and after adding them.
    pub failures: (usize, usize),
    /// Each loop's position and where its `decreases` measure starts.
    measures: Vec<(Span, Option<Span>)>,
}

/// One state at a loop head, from the test harness.
pub struct TraceState {
    pub func: String,
    pub line: u32,
    pub col: u32,
    pub vars: HashMap<String, V>,
}

/// A value in a trace.
#[derive(Debug, Clone, PartialEq)]
pub enum V {
    I(i128),
    B(bool),
    A(Vec<V>),
}

/// The loop-head states in the harness's output lines.
pub fn parse_traces(lines: &[J]) -> Vec<TraceState> {
    fn val(j: &J) -> Option<V> {
        match j {
            J::Number(n) => n.as_i64().map(|x| V::I(x as i128)),
            J::Bool(b) => Some(V::B(*b)),
            // strings are printed byte by byte (`\u00XX` above 127)
            J::String(s) => Some(V::A(s.chars().map(|c| V::I(c as u32 as i128)).collect())),
            J::Array(xs) => xs.iter().map(val).collect::<Option<Vec<_>>>().map(V::A),
            _ => None,
        }
    }
    lines
        .iter()
        .filter_map(|l| {
            let func = l["loop_trace"].as_str()?.to_string();
            let vars = l["vars"].as_object()?.iter().filter_map(|(k, v)| Some((k.clone(), val(v)?))).collect();
            Some(TraceState { func, line: l["line"].as_u64()? as u32, col: l["col"].as_u64()? as u32, vars })
        })
        .collect()
}

/// Whether the function has a loop.
pub fn has_loop(f: &FnDecl) -> bool {
    fn any(ss: &[Stmt]) -> bool {
        ss.iter().any(|s| match &s.kind {
            StmtKind::While { .. } => true,
            StmtKind::If { then_b, else_b, .. } => any(then_b) || any(else_b),
            StmtKind::Match { arms, .. } => arms.iter().any(|(_, b)| any(b)),
            StmtKind::Scope { body, .. } => any(body),
            _ => false,
        })
    }
    any(&f.body)
}

// ---------------------------------------------------------------- loops

/// A loop and what is in scope at its head.
struct Site {
    span: Span,
    /// variables in scope, with their types
    env: Vec<(String, TypeRef)>,
    /// variables the loop assigns
    modified: Vec<String>,
    cond: Expr,
    body: Vec<Stmt>,
    /// the statement after the loop in the same block
    after: Option<Stmt>,
    /// where the loop's `decreases` measure starts (invariants go before it)
    decreases: Option<Span>,
}

fn sites(prog: &Program, f: &FnDecl) -> Vec<Site> {
    let mut env: Vec<(String, TypeRef)> = f
        .params
        .iter()
        .filter(|p| !p.ty.is_cap() && !matches!(&p.ty, TypeRef::Named(n) if n.starts_with("fn<")))
        .map(|p| (p.name.clone(), p.ty.clone()))
        .collect();
    let mut out = Vec::new();
    walk(prog, &f.body, &mut env, &mut out);
    out
}

fn walk(prog: &Program, stmts: &[Stmt], env: &mut Vec<(String, TypeRef)>, out: &mut Vec<Site>) {
    let mark = env.len();
    for (k, s) in stmts.iter().enumerate() {
        match &s.kind {
            StmtKind::Let { name, ty, init, .. } => {
                if let Some(t) = ty.clone().or_else(|| type_of(prog, init, env)) {
                    env.push((name.clone(), t));
                }
            }
            StmtKind::If { then_b, else_b, .. } => {
                walk(prog, then_b, env, out);
                walk(prog, else_b, env, out);
            }
            StmtKind::While { cond, body, decreases, .. } => {
                let mut modified = Vec::new();
                assigned(body, &mut modified);
                out.push(Site {
                    span: s.span,
                    env: env.clone(),
                    modified,
                    cond: cond.clone(),
                    body: body.clone(),
                    after: stmts.get(k + 1).cloned(),
                    decreases: decreases.as_ref().map(start_of),
                });
                walk(prog, body, env, out);
            }
            StmtKind::Match { scrut, arms } => {
                let en = match type_of(prog, scrut, env).map(|t| prog.base(&t)) {
                    Some(TypeRef::Named(n)) => prog.find_enum(&n),
                    _ => None,
                };
                for (pat, b) in arms {
                    let m = env.len();
                    if let (Pattern::Variant { name, binds }, Some(en)) = (pat, en) {
                        let short = name.rsplit('.').next().unwrap_or(name);
                        if let Some(v) = en.variants.iter().find(|v| v.name == *name || v.name.rsplit('.').next() == Some(short)) {
                            for (b, t) in binds.iter().zip(&v.fields) {
                                env.push((b.clone(), t.clone()));
                            }
                        }
                    }
                    walk(prog, b, env, out);
                    env.truncate(m);
                }
            }
            StmtKind::Scope { body, .. } => walk(prog, body, env, out),
            _ => {}
        }
    }
    env.truncate(mark);
}

/// Where an expression starts: a binary operator's span is the operator,
/// so take the first position of all its parts.
fn start_of(e: &Expr) -> Span {
    let mut best = e.span;
    let mut see = |x: &Expr| {
        let s = start_of(x);
        if (s.line, s.col) < (best.line, best.col) {
            best = s;
        }
    };
    match &e.kind {
        ExprKind::Unary(_, x) | ExprKind::Field(x, _) | ExprKind::Is(x, _) => see(x),
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => {
            see(a);
            see(b);
        }
        ExprKind::Call(_, xs) | ExprKind::ArrayLit(xs) => xs.iter().for_each(&mut see),
        ExprKind::Quant(_, _, lo, hi, b) => {
            see(lo);
            see(hi);
            see(b);
        }
        _ => {}
    }
    best
}

fn assigned(stmts: &[Stmt], out: &mut Vec<String>) {
    for s in stmts {
        match &s.kind {
            StmtKind::Assign { name, value } => {
                if !out.contains(name) {
                    out.push(name.clone());
                }
                inout_args(value, out);
            }
            StmtKind::AssignIndex { name, .. } | StmtKind::AssignField { name, .. } => {
                if !out.contains(name) {
                    out.push(name.clone());
                }
            }
            StmtKind::Let { init: e, .. } | StmtKind::Expr(e) => inout_args(e, out),
            StmtKind::If { then_b, else_b, .. } => {
                assigned(then_b, out);
                assigned(else_b, out);
            }
            StmtKind::While { body, .. } | StmtKind::Scope { body, .. } => assigned(body, out),
            StmtKind::Match { arms, .. } => arms.iter().for_each(|(_, b)| assigned(b, out)),
            _ => {}
        }
    }
}

fn inout_args(e: &Expr, out: &mut Vec<String>) {
    if let ExprKind::Call(_, args) = &e.kind {
        for a in args {
            if let ExprKind::Inout(n) = &a.kind {
                if !out.contains(n) {
                    out.push(n.clone());
                }
            }
        }
    }
}

/// The type of an expression, where it is easy to tell.
fn type_of(prog: &Program, e: &Expr, env: &[(String, TypeRef)]) -> Option<TypeRef> {
    Some(match &e.kind {
        ExprKind::Int(_) => TypeRef::Int,
        ExprKind::Float(_) => TypeRef::F64,
        ExprKind::Bool(_) => TypeRef::Bool,
        ExprKind::Str(_) => TypeRef::Str,
        ExprKind::Var(n) => env.iter().rev().find(|(k, _)| k == n).map(|(_, t)| t.clone())?,
        ExprKind::Unary(UnOp::Not, _) | ExprKind::Is(..) | ExprKind::Quant(..) => TypeRef::Bool,
        ExprKind::Unary(UnOp::Neg, x) => prog.base(&type_of(prog, x, env)?),
        ExprKind::Binary(op, x, _) => match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod => prog.base(&type_of(prog, x, env)?),
            _ => TypeRef::Bool,
        },
        ExprKind::Call(n, _) if n == "len" => TypeRef::Int,
        ExprKind::Call(n, _) if n == "to_str" || n == "substr" => TypeRef::Str,
        ExprKind::Call(n, xs) if n == "push" && xs.len() == 2 => type_of(prog, &xs[0], env)?,
        ExprKind::Call(n, xs) if n == "array" && xs.len() == 2 => TypeRef::Array(Box::new(type_of(prog, &xs[1], env)?)),
        ExprKind::Call(n, _) => match prog.find_fn(n) {
            Some(f) => f.ret.clone(),
            None => TypeRef::Named(prog.find_variant(n)?.0.name.clone()),
        },
        ExprKind::Index(a, _) => match prog.base(&type_of(prog, a, env)?) {
            TypeRef::Str => TypeRef::Int,
            TypeRef::Array(t) => *t,
            _ => return None,
        },
        ExprKind::Field(x, fld) => match prog.base(&type_of(prog, x, env)?) {
            TypeRef::Named(s) => prog.find_struct(&s)?.fields.iter().find(|(n, _)| n == fld)?.1.clone(),
            _ => return None,
        },
        ExprKind::StructLit(n, _) => TypeRef::Named(n.clone()),
        ExprKind::ArrayLit(xs) => TypeRef::Array(Box::new(type_of(prog, xs.first()?, env)?)),
        _ => return None,
    })
}

// ----------------------------------------------------------- candidates

fn mk(kind: ExprKind) -> Expr {
    Expr { kind, span: Span::default() }
}
fn var(n: &str) -> Expr {
    mk(ExprKind::Var(n.to_string()))
}
fn int(v: i64) -> Expr {
    mk(ExprKind::Int(v))
}
fn bin(op: BinOp, a: Expr, b: Expr) -> Expr {
    mk(ExprKind::Binary(op, Box::new(a), Box::new(b)))
}
fn len(a: &str) -> Expr {
    mk(ExprKind::Call("len".into(), vec![var(a)]))
}

/// The variables an expression reads (free or bound alike).
fn names_in(e: &Expr, out: &mut HashSet<String>) {
    match &e.kind {
        ExprKind::Var(n) | ExprKind::Inout(n) => {
            out.insert(n.clone());
        }
        ExprKind::Unary(_, x) | ExprKind::Field(x, _) | ExprKind::Is(x, _) => names_in(x, out),
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => {
            names_in(a, out);
            names_in(b, out);
        }
        ExprKind::Call(_, xs) | ExprKind::ArrayLit(xs) => xs.iter().for_each(|x| names_in(x, out)),
        ExprKind::Quant(_, v, lo, hi, b) => {
            out.insert(v.clone());
            names_in(lo, out);
            names_in(hi, out);
            names_in(b, out);
        }
        ExprKind::StructLit(_, fs) => fs.iter().for_each(|(_, x)| names_in(x, out)),
        ExprKind::Match(s, arms) => {
            names_in(s, out);
            for (p, x) in arms {
                if let Pattern::Variant { binds, .. } = p {
                    out.extend(binds.iter().cloned());
                }
                names_in(x, out);
            }
        }
        _ => {}
    }
}

/// Replace every subexpression equal to `from` (compared as printed) by `to`.
fn replace(e: &Expr, from: &str, to: &Expr) -> Expr {
    if crate::pretty::expr(e) == from {
        return to.clone();
    }
    let r = |x: &Expr| Box::new(replace(x, from, to));
    let kind = match &e.kind {
        ExprKind::Unary(op, x) => ExprKind::Unary(*op, r(x)),
        ExprKind::Binary(op, a, b) => ExprKind::Binary(*op, r(a), r(b)),
        ExprKind::Call(n, xs) => ExprKind::Call(n.clone(), xs.iter().map(|x| replace(x, from, to)).collect()),
        ExprKind::Quant(q, v, lo, hi, b) => ExprKind::Quant(*q, v.clone(), r(lo), r(hi), r(b)),
        ExprKind::Index(a, i) => ExprKind::Index(r(a), r(i)),
        ExprKind::Field(x, f) => ExprKind::Field(r(x), f.clone()),
        ExprKind::Is(x, v) => ExprKind::Is(r(x), v.clone()),
        ExprKind::ArrayLit(xs) => ExprKind::ArrayLit(xs.iter().map(|x| replace(x, from, to)).collect()),
        ExprKind::Match(s, arms) => ExprKind::Match(r(s), arms.iter().map(|(p, x)| (p.clone(), replace(x, from, to))).collect()),
        k => k.clone(),
    };
    Expr { kind, span: e.span }
}

/// Rename the variables bound by quantifiers in `e` to names not in `taken`.
fn rename_bound(e: &Expr, taken: &mut HashSet<String>) -> Expr {
    let kind = match &e.kind {
        ExprKind::Quant(q, v, lo, hi, b) => {
            let fresh = fresh_name(taken);
            taken.insert(fresh.clone());
            let b = replace(&rename_bound(b, taken), v, &var(&fresh));
            ExprKind::Quant(*q, fresh, Box::new(rename_bound(lo, taken)), Box::new(rename_bound(hi, taken)), Box::new(b))
        }
        ExprKind::Unary(op, x) => ExprKind::Unary(*op, Box::new(rename_bound(x, taken))),
        ExprKind::Binary(op, a, b) => ExprKind::Binary(*op, Box::new(rename_bound(a, taken)), Box::new(rename_bound(b, taken))),
        k => k.clone(),
    };
    Expr { kind, span: e.span }
}

fn fresh_name(taken: &HashSet<String>) -> String {
    for n in ["k", "j", "m", "p", "q"] {
        if !taken.contains(n) {
            return n.to_string();
        }
    }
    (0..).map(|i| format!("k{i}")).find(|n| !taken.contains(n)).unwrap()
}

/// Split a conjunction into its parts.
fn conjuncts(e: &Expr, out: &mut Vec<Expr>) {
    match &e.kind {
        ExprKind::Binary(BinOp::And, a, b) => {
            conjuncts(a, out);
            conjuncts(b, out);
        }
        _ => out.push(e.clone()),
    }
}

/// The integer literals of the function, 0 and 1 first.
fn constants(f: &FnDecl) -> Vec<i64> {
    fn lits(e: &Expr, out: &mut Vec<i64>) {
        match &e.kind {
            ExprKind::Int(v) => out.push(*v),
            ExprKind::Unary(UnOp::Neg, x) if matches!(x.kind, ExprKind::Int(_)) => {
                if let ExprKind::Int(v) = x.kind {
                    out.push(v.wrapping_neg());
                }
            }
            ExprKind::Unary(_, x) | ExprKind::Field(x, _) | ExprKind::Is(x, _) => lits(x, out),
            ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => {
                lits(a, out);
                lits(b, out);
            }
            ExprKind::Call(_, xs) | ExprKind::ArrayLit(xs) => xs.iter().for_each(|x| lits(x, out)),
            ExprKind::Quant(_, _, lo, hi, b) => {
                lits(lo, out);
                lits(hi, out);
                lits(b, out);
            }
            _ => {}
        }
    }
    // in the body, only the starting values of variables: other literals
    // there are mostly characters and offsets (`'<'`, `+ 1`)
    fn starts(ss: &[Stmt], out: &mut Vec<i64>) {
        for s in ss {
            match &s.kind {
                StmtKind::Let { init, .. } => {
                    if matches!(init.kind, ExprKind::Int(_))
                        || matches!(&init.kind, ExprKind::Unary(UnOp::Neg, x) if matches!(x.kind, ExprKind::Int(_)))
                    {
                        lits(init, out);
                    }
                }
                StmtKind::If { then_b, else_b, .. } => {
                    starts(then_b, out);
                    starts(else_b, out);
                }
                StmtKind::While { body, .. } | StmtKind::Scope { body, .. } => starts(body, out),
                StmtKind::Match { arms, .. } => arms.iter().for_each(|(_, b)| starts(b, out)),
                _ => {}
            }
        }
    }
    let mut all = vec![0, 1];
    f.requires.iter().chain(&f.ensures).for_each(|e| lits(e, &mut all));
    starts(&f.body, &mut all);
    let mut out: Vec<i64> = Vec::new();
    for c in all {
        if !out.contains(&c) && c.unsigned_abs() <= 1 << 62 {
            out.push(c);
        }
    }
    out.truncate(8);
    out
}

/// `traced`: some run reached the loop. Without states to filter them, the
/// many prefix and suffix templates would only slow the prover down.
fn candidates(prog: &Program, f: &FnDecl, site: &Site, traced: bool) -> Vec<Expr> {
    let modified: HashSet<&str> = site.modified.iter().map(String::as_str).collect();
    let is_int = |t: &TypeRef| prog.base(t) == TypeRef::Int;
    let elem_int = |t: &TypeRef| match prog.base(t) {
        TypeRef::Str => true,
        TypeRef::Array(e) => prog.base(&e) == TypeRef::Int,
        _ => false,
    };
    let ints: Vec<&str> = site.env.iter().filter(|(n, t)| written(n) && is_int(t)).map(|(n, _)| n.as_str()).collect();
    let seqs: Vec<&str> = site
        .env
        .iter()
        .filter(|(n, t)| written(n) && matches!(prog.base(t), TypeRef::Str | TypeRef::Array(_)))
        .map(|(n, _)| n.as_str())
        .collect();
    let consts = constants(f);
    // integer terms: (expression, mentions a variable the loop changes)
    let mut terms: Vec<(Expr, bool)> = Vec::new();
    for v in &ints {
        terms.push((var(v), modified.contains(v)));
    }
    for s in &seqs {
        terms.push((len(s), modified.contains(s)));
    }
    let nvars = terms.len();
    for c in &consts {
        terms.push((int(*c), false));
    }
    let mut out: Vec<Expr> = Vec::new();
    // bounds between terms
    for (i, (a, ma)) in terms.iter().enumerate() {
        for (j, (b, mb)) in terms.iter().enumerate() {
            if i != j && (*ma || *mb) && (i < nvars || j < nvars) {
                out.push(bin(BinOp::Le, a.clone(), b.clone()));
            }
        }
    }
    // a changing variable bounded by a multiple of another
    for (a, _) in terms[..nvars].iter().filter(|t| t.1) {
        for (b, _) in terms[..nvars].iter() {
            for c in consts.iter().filter(|c| **c > 1) {
                if crate::pretty::expr(a) != crate::pretty::expr(b) {
                    out.push(bin(BinOp::Le, a.clone(), bin(BinOp::Mul, b.clone(), int(*c))));
                }
            }
        }
    }
    let mut taken: HashSet<String> = site.env.iter().map(|(n, _)| n.clone()).collect();
    taken.insert("result".into());
    let k = fresh_name(&taken);
    let at = |s: &str| mk(ExprKind::Index(Box::new(var(s)), Box::new(var(&k))));
    let quant = |q: Quant, lo: Expr, hi: Expr, body: Expr| mk(ExprKind::Quant(q, k.clone(), Box::new(lo), Box::new(hi), Box::new(body)));
    // a prefix or suffix of a sequence compared with a value
    let ops = [BinOp::Lt, BinOp::Le, BinOp::Gt, BinOp::Ge, BinOp::Eq, BinOp::Ne];
    for s in seqs.iter().filter(|s| traced && site.env.iter().any(|(n, t)| n == *s && elem_int(t))) {
        for b in ints.iter().filter(|b| modified.contains(*b)) {
            let mut values: Vec<Expr> = ints.iter().filter(|x| *x != b).map(|x| var(x)).collect();
            values.push(int(0));
            for x in &values {
                for op in ops {
                    out.push(quant(Quant::Forall, int(0), var(b), bin(op, at(s), x.clone())));
                    out.push(quant(Quant::Forall, var(b), len(s), bin(op, at(s), x.clone())));
                }
                out.push(quant(Quant::Exists, int(0), var(b), bin(BinOp::Eq, at(s), x.clone())));
            }
        }
    }
    // what the loop has written so far: `a[i] = e` gives `forall k in 0..i: a[k] == e`
    let mut writes = Vec::new();
    index_writes(&site.body, &mut writes);
    for (a, i, e) in writes {
        if modified.contains(i.as_str()) {
            let e = replace(&e, &i, &var(&k));
            out.push(quant(Quant::Forall, int(0), var(&i), bin(BinOp::Eq, at(&a), e)));
        }
    }
    // the `ensures` with the loop's bound replaced by its counter
    let ret = match site.after.as_ref().map(|s| &s.kind) {
        Some(StmtKind::Return(Some(Expr { kind: ExprKind::Var(x), .. }))) => Some(x.clone()),
        _ => None,
    };
    let mut bounds: Vec<(String, Expr)> = Vec::new();
    let mut cs = Vec::new();
    conjuncts(&site.cond, &mut cs);
    for c in &cs {
        if let ExprKind::Binary(BinOp::Lt | BinOp::Le | BinOp::Ne | BinOp::Gt | BinOp::Ge, a, b) = &c.kind {
            for (x, other) in [(a, b), (b, a)] {
                if let ExprKind::Var(i) = &x.kind {
                    let mut n = HashSet::new();
                    names_in(other, &mut n);
                    if modified.contains(i.as_str()) && !n.iter().any(|v| modified.contains(v.as_str())) {
                        bounds.push((i.clone(), (**other).clone()));
                    }
                }
            }
        }
    }
    for en in &f.ensures {
        let mut parts = Vec::new();
        conjuncts(en, &mut parts);
        for p in parts {
            let mut n = HashSet::new();
            names_in(&p, &mut n);
            if matches!(p.kind, ExprKind::Match(..)) {
                continue;
            }
            // fresh binders avoid every name in scope and every binder of the clause
            let mut tk = taken.clone();
            bound_names(&p, &mut tk);
            let mut e = rename_bound(&p, &mut tk);
            if n.contains("result") {
                match &ret {
                    Some(x) => e = replace(&e, "result", &var(x)),
                    None => continue,
                }
            }
            for (i, other) in &bounds {
                out.push(replace(&e, &crate::pretty::expr(other), &var(i)));
            }
            out.push(e);
        }
    }
    // keep candidates that mention a variable the loop changes and name
    // nothing out of scope; drop duplicates
    let scope: HashSet<&str> = site.env.iter().map(|(n, _)| n.as_str()).filter(|n| written(n)).collect();
    let mut seen = HashSet::new();
    out.retain(|c| {
        let mut n = HashSet::new();
        names_in(c, &mut n);
        let mut bound = HashSet::new();
        bound_names(c, &mut bound);
        n.iter().any(|v| modified.contains(v.as_str()))
            && n.iter().all(|v| scope.contains(v.as_str()) || bound.contains(v))
            && calls_ok(c)
            && seen.insert(crate::pretty::expr(c))
            && reparses(c)
    });
    out
}

/// The printed candidate reads back as the same expression, so the text
/// shown (and inserted by the fix) means what was proved.
fn reparses(e: &Expr) -> bool {
    let text = crate::pretty::expr(e);
    let Ok(toks) = crate::lexer::lex(&text, 0) else { return false };
    matches!(crate::parser::Parser::new(toks).expr(), Ok(x) if crate::pretty::expr(&x) == text)
}

/// A name the programmer wrote: not `_`, and not one the front end made
/// (`__idx0`, `x__box1`, `lambda_3_9`).
fn written(n: &str) -> bool {
    n.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && !n.contains("__")
        && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn bound_names(e: &Expr, out: &mut HashSet<String>) {
    match &e.kind {
        ExprKind::Quant(_, v, lo, hi, b) => {
            out.insert(v.clone());
            bound_names(lo, out);
            bound_names(hi, out);
            bound_names(b, out);
        }
        ExprKind::Unary(_, x) | ExprKind::Field(x, _) | ExprKind::Is(x, _) => bound_names(x, out),
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => {
            bound_names(a, out);
            bound_names(b, out);
        }
        ExprKind::Call(_, xs) | ExprKind::ArrayLit(xs) => xs.iter().for_each(|x| bound_names(x, out)),
        ExprKind::Match(s, arms) => {
            bound_names(s, out);
            for (p, x) in arms {
                if let Pattern::Variant { binds, .. } = p {
                    out.extend(binds.iter().cloned());
                }
                bound_names(x, out);
            }
        }
        _ => {}
    }
}

/// Calls whose names print as they are written: no package paths and no
/// generated names.
fn calls_ok(e: &Expr) -> bool {
    match &e.kind {
        // `old(p)` belongs to `ensures` only
        ExprKind::Call(n, xs) => n != "old" && !n.contains(['/', '@', '<']) && !n.contains("__") && xs.iter().all(calls_ok),
        ExprKind::Unary(_, x) | ExprKind::Field(x, _) | ExprKind::Is(x, _) => calls_ok(x),
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => calls_ok(a) && calls_ok(b),
        ExprKind::Quant(_, _, lo, hi, b) => calls_ok(lo) && calls_ok(hi) && calls_ok(b),
        ExprKind::ArrayLit(xs) => xs.iter().all(calls_ok),
        ExprKind::Var(n) => written(n),
        ExprKind::Int(_) | ExprKind::Bool(_) => true,
        _ => false,
    }
}

/// `a[i] = e` in the loop body (not in nested loops), with `i` a variable.
fn index_writes(stmts: &[Stmt], out: &mut Vec<(String, String, Expr)>) {
    for s in stmts {
        match &s.kind {
            StmtKind::AssignIndex { name, index: Expr { kind: ExprKind::Var(i), .. }, value } => {
                out.push((name.clone(), i.clone(), value.clone()));
            }
            StmtKind::If { then_b, else_b, .. } => {
                index_writes(then_b, out);
                index_writes(else_b, out);
            }
            _ => {}
        }
    }
}

// --------------------------------------------------------------- traces

fn eval(e: &Expr, env: &mut HashMap<String, V>) -> Option<V> {
    use V::*;
    let int = |v: Option<V>| match v {
        Some(I(x)) => Some(x),
        _ => None,
    };
    Some(match &e.kind {
        ExprKind::Int(v) => I(*v as i128),
        ExprKind::Bool(b) => B(*b),
        ExprKind::Var(n) => env.get(n)?.clone(),
        ExprKind::Unary(UnOp::Neg, x) => I(int(eval(x, env))?.checked_neg()?),
        ExprKind::Unary(UnOp::Not, x) => match eval(x, env)? {
            B(b) => B(!b),
            _ => return None,
        },
        ExprKind::Binary(op @ (BinOp::And | BinOp::Or | BinOp::Implies), a, b) => {
            let a = eval(a, env);
            let short = match (op, &a) {
                (BinOp::And, Some(B(false))) => Some(false),
                (BinOp::Or, Some(B(true))) => Some(true),
                (BinOp::Implies, Some(B(false))) => Some(true),
                _ => None,
            };
            if let Some(r) = short {
                return Some(B(r));
            }
            match (a?, eval(b, env)?) {
                (B(_), B(y)) => B(y),
                _ => return None,
            }
        }
        ExprKind::Binary(op, a, b) => {
            let (x, y) = (eval(a, env)?, eval(b, env)?);
            match (op, &x, &y) {
                (BinOp::Eq, _, _) => B(x == y),
                (BinOp::Ne, _, _) => B(x != y),
                (_, I(x), I(y)) => {
                    let (x, y) = (*x, *y);
                    match op {
                        BinOp::Add => I(x.checked_add(y)?),
                        BinOp::Sub => I(x.checked_sub(y)?),
                        BinOp::Mul => I(x.checked_mul(y)?),
                        // truncating, as in Kei
                        BinOp::Div if y != 0 => I(x / y),
                        BinOp::Mod if y != 0 => I(x % y),
                        BinOp::Lt => B(x < y),
                        BinOp::Le => B(x <= y),
                        BinOp::Gt => B(x > y),
                        BinOp::Ge => B(x >= y),
                        _ => return None,
                    }
                }
                _ => return None,
            }
        }
        // read arrays in place: copying one per element would be quadratic
        ExprKind::Call(n, xs) if n == "len" && xs.len() == 1 && matches!(xs[0].kind, ExprKind::Var(_)) => match (&xs[0].kind, env) {
            (ExprKind::Var(a), env) => match env.get(a)? {
                A(v) => I(v.len() as i128),
                _ => return None,
            },
            _ => return None,
        },
        ExprKind::Index(a, i) if matches!(a.kind, ExprKind::Var(_)) => {
            let i = int(eval(i, env))?;
            let ExprKind::Var(a) = &a.kind else { return None };
            match env.get(a)? {
                A(v) if 0 <= i && (i as usize) < v.len() => v[i as usize].clone(),
                _ => return None,
            }
        }
        ExprKind::Call(n, xs) if n == "len" && xs.len() == 1 => match eval(&xs[0], env)? {
            A(v) => I(v.len() as i128),
            _ => return None,
        },
        ExprKind::Index(a, i) => match (eval(a, env)?, int(eval(i, env))?) {
            (A(v), i) if 0 <= i && (i as usize) < v.len() => v[i as usize].clone(),
            _ => return None,
        },
        ExprKind::Quant(q, v, lo, hi, body) => {
            let (lo, hi) = (int(eval(lo, env))?, int(eval(hi, env))?);
            if hi - lo > 100_000 {
                return None;
            }
            let saved = env.remove(v);
            let mut unknown = false;
            let mut found = None;
            for k in lo..hi.max(lo) {
                env.insert(v.clone(), I(k));
                match eval(body, env) {
                    Some(B(b)) if b == (*q == Quant::Exists) => {
                        found = Some(b);
                        break;
                    }
                    Some(B(_)) => {}
                    _ => unknown = true,
                }
            }
            env.remove(v);
            if let Some(s) = saved {
                env.insert(v.clone(), s);
            }
            match found {
                Some(b) => B(b),
                None if unknown => return None,
                None => B(*q == Quant::Forall),
            }
        }
        _ => return None,
    })
}

/// The candidates that no state contradicts (an unknown value never does).
/// At most `MAX_STATES` states are read, spread over the run.
fn survivors(cands: Vec<Expr>, states: &[&TraceState]) -> Vec<Expr> {
    const MAX_STATES: usize = 1000;
    let step = states.len().div_ceil(MAX_STATES).max(1);
    let mut alive: Vec<Option<Expr>> = cands.into_iter().map(Some).collect();
    for s in states.iter().step_by(step) {
        let mut env = s.vars.clone();
        for c in alive.iter_mut() {
            if c.as_ref().is_some_and(|e| eval(e, &mut env) == Some(V::B(false))) {
                *c = None;
            }
        }
    }
    alive.into_iter().flatten().collect()
}

// -------------------------------------------------------------- Houdini

/// Candidates are told apart by their position: column `MARK + index`.
const MARK: u32 = 1_000_000;

fn mark(e: &Expr, span: Span) -> Expr {
    let m = |x: &Expr| Box::new(mark(x, span));
    let kind = match &e.kind {
        ExprKind::Unary(op, x) => ExprKind::Unary(*op, m(x)),
        ExprKind::Binary(op, a, b) => ExprKind::Binary(*op, m(a), m(b)),
        ExprKind::Call(n, xs) => ExprKind::Call(n.clone(), xs.iter().map(|x| mark(x, span)).collect()),
        ExprKind::Quant(q, v, lo, hi, b) => ExprKind::Quant(*q, v.clone(), m(lo), m(hi), m(b)),
        ExprKind::Index(a, i) => ExprKind::Index(m(a), m(i)),
        ExprKind::Field(x, f) => ExprKind::Field(m(x), f.clone()),
        ExprKind::Is(x, v) => ExprKind::Is(m(x), v.clone()),
        ExprKind::ArrayLit(xs) => ExprKind::ArrayLit(xs.iter().map(|x| mark(x, span)).collect()),
        k => k.clone(),
    };
    Expr { kind, span }
}

struct Cand {
    site: Span,
    expr: Expr,
    text: String,
}

/// The function with the chosen candidates added to their loops.
fn with_invariants(f: &FnDecl, cands: &[Cand], chosen: &[usize]) -> FnDecl {
    fn go(ss: &mut [Stmt], cands: &[Cand], chosen: &[usize]) {
        for s in ss.iter_mut() {
            let span = s.span;
            match &mut s.kind {
                StmtKind::While { invariants, body, .. } => {
                    for &i in chosen {
                        if cands[i].site == span {
                            let at = Span { line: span.line, col: MARK + i as u32, file: span.file };
                            invariants.push(mark(&cands[i].expr, at));
                        }
                    }
                    go(body, cands, chosen);
                }
                StmtKind::If { then_b, else_b, .. } => {
                    go(then_b, cands, chosen);
                    go(else_b, cands, chosen);
                }
                StmtKind::Match { arms, .. } => arms.iter_mut().for_each(|(_, b)| go(b, cands, chosen)),
                StmtKind::Scope { body, .. } => go(body, cands, chosen),
                _ => {}
            }
        }
    }
    let mut g = f.clone();
    go(&mut g.body, cands, chosen);
    g
}

/// Prove `f` with the chosen candidates: the candidates refuted, and the
/// number of other failing obligations. None if the solver could not run.
fn attempt(p: &mut crate::verify::Prover, f: &FnDecl, cands: &[Cand], chosen: &[usize], timeout: u64) -> Option<(Vec<usize>, usize)> {
    let g = with_invariants(f, cands, chosen);
    let (_, diags) = p.prove(&g, timeout).ok()?;
    let mut bad = Vec::new();
    let mut other = 0;
    for d in diags.iter().filter(|d| d.severity == "error") {
        if d.col >= MARK {
            let i = (d.col - MARK) as usize;
            if !bad.contains(&i) {
                bad.push(i);
            }
        } else {
            other += 1;
        }
    }
    Some((bad, other))
}

/// Candidate invariants for `f`, which failed with `failures` errors.
pub fn suggest(prog: &Program, f: &FnDecl, traces: &[TraceState], failures: usize, timeout: u64, deadline: Instant) -> Option<Suggestion> {
    let cname = crate::names::c_ident(&f.name);
    let mut cands: Vec<Cand> = Vec::new();
    let mut measures = Vec::new();
    for site in sites(prog, f) {
        measures.push((site.span, site.decreases));
        let states: Vec<&TraceState> =
            traces.iter().filter(|t| t.func == cname && t.line == site.span.line && t.col == site.span.col).collect();
        for c in survivors(candidates(prog, f, &site, !states.is_empty()), &states) {
            cands.push(Cand { site: site.span, text: crate::pretty::expr(&c), expr: c });
        }
    }
    if std::env::var("KEI_TRACE").is_ok() {
        let states = traces.iter().filter(|t| t.func == cname).count();
        eprintln!("trace infer {}: {} candidates left after {states} loop-head states", f.name, cands.len());
        for c in &cands {
            eprintln!("trace infer   {}", c.text);
        }
    }
    if cands.is_empty() {
        return None;
    }
    let mut p = crate::verify::Prover::new(prog);
    // first without quantifiers, which are slow to prove; then with all
    let simple: Vec<usize> = (0..cands.len()).filter(|&i| !quantified(&cands[i].expr)).collect();
    let (mut alive, mut other) = houdini(&mut p, f, &cands, simple, timeout, deadline)?;
    if other > 0 && cands.iter().any(|c| quantified(&c.expr)) {
        let mut all = alive.clone();
        all.extend((0..cands.len()).filter(|&i| quantified(&cands[i].expr)));
        (alive, other) = houdini(&mut p, f, &cands, all, timeout, deadline)?;
    }
    if alive.is_empty() {
        return None;
    }
    let proves = other == 0;
    if !proves && other >= failures {
        return None;
    }
    // keep a small set that reads well: try dropping each candidate, the
    // most complex first, so that simple bounds stay when they suffice. A
    // candidate goes only if the rest still hold together and leave no more
    // failures, so every set kept on the way has been proved as it is shown.
    let mut order = alive.clone();
    order.sort_by_key(|&i| std::cmp::Reverse(weight(&cands[i])));
    for c in order {
        if Instant::now() > deadline {
            break;
        }
        let rest: Vec<usize> = alive.iter().copied().filter(|&i| i != c).collect();
        if let Some((bad, o)) = attempt(&mut p, f, &cands, &rest, timeout) {
            if std::env::var("KEI_TRACE").is_ok() {
                eprintln!(
                    "trace infer   without `{}`: refuted {:?}, {o} other failures",
                    cands[c].text,
                    bad.iter().map(|&i| &cands[i].text).collect::<Vec<_>>()
                );
            }
            if bad.is_empty() && o <= other {
                alive = rest;
            }
        }
    }
    alive.sort_by_key(|&i| (cands[i].site.line, cands[i].site.col, weight(&cands[i]), i));
    let mut invariants: Vec<(Span, String)> = Vec::new();
    for &i in &alive {
        let c = &cands[i];
        // `a <= b` and `b <= a` read better as `a == b`
        if let ExprKind::Binary(BinOp::Le, a, b) = &c.expr.kind {
            let flip = format!("{} <= {}", crate::pretty::expr(b), crate::pretty::expr(a));
            if let Some(pos) = invariants.iter().position(|(s, t)| *s == c.site && *t == flip) {
                invariants[pos].1 = format!("{} == {}", crate::pretty::expr(b), crate::pretty::expr(a));
                continue;
            }
        }
        invariants.push((c.site, c.text.clone()));
    }
    Some(Suggestion { invariants, proves, failures: (failures, other), measures })
}

/// Drop refuted candidates until the rest hold together: the survivors,
/// and the number of other failing obligations with them.
fn houdini(
    p: &mut crate::verify::Prover,
    f: &FnDecl,
    cands: &[Cand],
    mut alive: Vec<usize>,
    timeout: u64,
    deadline: Instant,
) -> Option<(Vec<usize>, usize)> {
    loop {
        if Instant::now() > deadline {
            return None;
        }
        let (bad, other) = attempt(p, f, cands, &alive, timeout)?;
        if bad.is_empty() {
            return Some((alive, other));
        }
        alive.retain(|i| !bad.contains(i));
    }
}

fn quantified(e: &Expr) -> bool {
    matches!(e.kind, ExprKind::Quant(..))
}

fn weight(c: &Cand) -> usize {
    c.text.len() + if c.text.contains("forall") || c.text.contains("exists") { 100 } else { 0 }
}

// ------------------------------------------------------------ reporting

impl Suggestion {
    pub fn to_json(&self) -> J {
        json!({
            "invariants": self.invariants.iter().map(|(s, t)| json!({"loop_line": s.line, "loop_col": s.col, "text": t})).collect::<Vec<_>>(),
            "proves": self.proves,
            "failures_before": self.failures.0,
            "failures_after": self.failures.1,
        })
    }

    /// The edit that inserts the invariants into the loops of `src`, just
    /// before each loop's `decreases` clause (after any invariants it has).
    pub fn fix(&self, src: &str) -> Option<Fix> {
        let lines: Vec<Vec<char>> = src.lines().map(|l| l.chars().collect()).collect();
        let mut edits = Vec::new();
        let mut loops: Vec<Span> = self.invariants.iter().map(|(s, _)| *s).collect();
        loops.dedup();
        for at in loops {
            let measure = self.measures.iter().find(|(l, _)| *l == at)?.1?;
            let (line, col) = keyword_before(&lines, measure, "decreases")?;
            let head: String = lines[line - 1][..col - 1].iter().collect();
            let alone = head.trim().is_empty();
            let mut ins = String::new();
            for (_, t) in self.invariants.iter().filter(|(s, _)| *s == at) {
                if alone {
                    ins.push_str(&format!("invariant {t}\n{head}"));
                } else {
                    ins.push_str(&format!("invariant {t} "));
                }
            }
            edits.push(Edit { line: line as u32, col: col as u32, end_line: line as u32, end_col: col as u32, text: ins });
        }
        Some(Fix {
            description: format!(
                "add the loop invariant{} {}",
                if self.invariants.len() > 1 { "s" } else { "" },
                self.invariants.iter().map(|(_, t)| format!("`{t}`")).collect::<Vec<_>>().join(", ")
            ),
            edits,
        })
    }

    /// The lines added to the text rendering of the diagnostic.
    pub fn render(&self, fname: &str) -> String {
        let head = if self.proves {
            format!("suggested loop invariants (proved to hold; with them `{fname}` verifies):")
        } else {
            format!(
                "suggested loop invariants (proved to hold; with them {} of {} failing obligations remain):",
                self.failures.1, self.failures.0
            )
        };
        let mut s = format!("\n  {head}");
        for (sp, t) in &self.invariants {
            s.push_str(&format!("\n    line {}: invariant {t}", sp.line));
        }
        s
    }
}

/// (line, column) of `word` when it is the token right before `at`
/// (white space, possibly line breaks, in between).
fn keyword_before(lines: &[Vec<char>], at: Span, word: &str) -> Option<(usize, usize)> {
    let w: Vec<char> = word.chars().collect();
    let (mut line, mut col) = (at.line as usize, at.col as usize - 1);
    loop {
        let l = lines.get(line - 1)?;
        let mut end = col.min(l.len());
        while end > 0 && l[end - 1].is_whitespace() {
            end -= 1;
        }
        if end == 0 {
            if line == 1 {
                return None;
            }
            line -= 1;
            col = usize::MAX;
            continue;
        }
        let start = end.checked_sub(w.len())?;
        let boundary = start == 0 || !(l[start - 1].is_ascii_alphanumeric() || l[start - 1] == '_');
        return (l[start..end] == w[..] && boundary).then_some((line, start + 1));
    }
}

/// The functions that failed (errors from the prover) and have a loop.
pub fn targets(prog: &Program, diags: &[Diag]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for d in diags.iter().filter(|d| (d.code == "K0301" || d.code == "K0302") && d.severity == "error") {
        let Some(name) = d.message.strip_prefix("in `").and_then(|m| m.split_once('`')).map(|x| x.0) else { continue };
        // a generic instance or a generated function has no source of its own
        if name.contains(['<', '@']) || name.contains("lambda_") {
            continue;
        }
        if let Some(f) = prog.find_fn(name) {
            if has_loop(f) && !out.contains(&f.name) {
                out.push(f.name.clone());
            }
        }
    }
    out
}
