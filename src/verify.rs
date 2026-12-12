//! Verification-condition generation by symbolic execution, discharged with an
//! SMT solver (Z3 by default) through SMT-LIB2 text.
//!
//! Semantics: `Int` is a 64-bit signed integer. Every executable arithmetic
//! operation carries an obligation that its mathematical result fits in 64 bits,
//! so the generated C code can never overflow. Specification arithmetic
//! (contracts, invariants, asserts) is mathematical (unbounded).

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
    /// user-visible variables in scope: (name, SMT constant)
    vars: Vec<(String, String)>,
}

#[derive(Clone)]
struct State {
    env: HashMap<String, (String, TypeRef)>,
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

struct Gen<'a> {
    prog: &'a Program,
    fresh: usize,
    decls: Vec<(String, &'static str)>,
    vcs: Vec<Vc>,
    cur_vars: Vec<(String, String)>,
}

fn sort_of(prog: &Program, t: &TypeRef) -> &'static str {
    match prog.base(t) {
        TypeRef::Bool => "Bool",
        _ => "Int",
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

impl<'a> Gen<'a> {
    fn fresh_const(&mut self, base: &str, sort: &'static str) -> String {
        self.fresh += 1;
        let n = format!("{base}@{}", self.fresh);
        self.decls.push((n.clone(), sort));
        n
    }

    fn vc(&mut self, kind: impl Into<String>, span: Span, assume: &[String], goal: String) {
        let vars = self.cur_vars.clone();
        self.vcs.push(Vc { kind: kind.into(), span, assume: assume.to_vec(), goal, vars });
    }

    /// Predicates implied by a (possibly refined) type for term `t`.
    fn type_facts(&mut self, ty: &TypeRef, t: &str) -> Vec<String> {
        let mut out = Vec::new();
        match ty {
            TypeRef::Int => out.push(in_range(t)),
            TypeRef::Named(n) => {
                if let Some(alias) = self.prog.find_type(n).cloned() {
                    out.extend(self.type_facts(&alias.base, t));
                    let mut env = HashMap::new();
                    env.insert("self".to_string(), (t.to_string(), alias.base.clone()));
                    let mut scratch = Vec::new();
                    out.push(self.eval(&alias.pred, &env, &mut scratch, true));
                }
            }
            _ => {}
        }
        out
    }

    /// Evaluate an expression to an SMT term. In exec mode, safety obligations
    /// are recorded under `assume`, and facts about call results are appended to it.
    fn eval(&mut self, e: &Expr, env: &HashMap<String, (String, TypeRef)>, assume: &mut Vec<String>, spec: bool) -> String {
        match &e.kind {
            ExprKind::Int(v) => int_lit(*v),
            ExprKind::Bool(b) => b.to_string(),
            ExprKind::Str(_) => "0".into(),
            ExprKind::Var(n) => env.get(n).map(|x| x.0.clone()).unwrap_or_else(|| "0".into()),
            ExprKind::Unary(UnOp::Not, x) => format!("(not {})", self.eval(x, env, assume, spec)),
            ExprKind::Unary(UnOp::Neg, x) => {
                let t = format!("(- {})", self.eval(x, env, assume, spec));
                if !spec {
                    self.vc("integer overflow in negation", e.span, assume, in_range(&t));
                }
                t
            }
            ExprKind::Binary(op, a, b) => {
                let ta = self.eval(a, env, assume, spec);
                // short-circuit operators: rhs is evaluated under the lhs condition
                let guard = match op {
                    BinOp::And | BinOp::Implies => Some(ta.clone()),
                    BinOp::Or => Some(format!("(not {ta})")),
                    _ => None,
                };
                let tb = match &guard {
                    Some(g) => {
                        let mut inner = assume.clone();
                        inner.push(g.clone());
                        let base = inner.len();
                        let t = self.eval(b, env, &mut inner, spec);
                        for f in inner.drain(base..) {
                            assume.push(format!("(=> {g} {f})"));
                        }
                        t
                    }
                    None => self.eval(b, env, assume, spec),
                };
                let t = match op {
                    BinOp::Add => format!("(+ {ta} {tb})"),
                    BinOp::Sub => format!("(- {ta} {tb})"),
                    BinOp::Mul => format!("(* {ta} {tb})"),
                    BinOp::Div | BinOp::Mod => {
                        if !spec {
                            self.vc("division by zero", e.span, assume, format!("(not (= {tb} 0))"));
                            self.vc(
                                "division overflow (MIN / -1)",
                                e.span,
                                assume,
                                format!("(not (and (= {ta} {MIN}) (= {tb} (- 1))))"),
                            );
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
                t
            }
            ExprKind::Quant(q, v, lo, hi, body) => {
                let tlo = self.eval(lo, env, assume, true);
                let thi = self.eval(hi, env, assume, true);
                self.fresh += 1;
                let qv = format!("{v}@{}", self.fresh);
                let mut env2 = env.clone();
                env2.insert(v.clone(), (qv.clone(), TypeRef::Int));
                let mut scratch = Vec::new();
                let tb = self.eval(body, &env2, &mut scratch, true);
                let range = format!("(and (<= {tlo} {qv}) (< {qv} {thi}))");
                match q {
                    Quant::Forall => format!("(forall (({qv} Int)) (=> {range} {tb}))"),
                    Quant::Exists => format!("(exists (({qv} Int)) (and {range} {tb}))"),
                }
            }
            ExprKind::Call(name, args) => {
                let targs: Vec<String> = args.iter().map(|a| self.eval(a, env, assume, spec)).collect();
                if name == "println" {
                    return "0".into();
                }
                let f = match self.prog.find_fn(name) {
                    Some(f) => f.clone(),
                    None => return "0".into(),
                };
                let mut cenv = HashMap::new();
                for (p, t) in f.params.iter().zip(&targs) {
                    if p.ty == TypeRef::Io {
                        continue;
                    }
                    cenv.insert(p.name.clone(), (t.clone(), p.ty.clone()));
                    if let TypeRef::Named(_) = p.ty {
                        let facts = self.type_facts(&p.ty, t);
                        for g in facts {
                            self.vc(format!("argument `{}` of `{name}` satisfies its type `{:?}`", p.name, p.ty), e.span, assume, g);
                        }
                    }
                }
                for r in &f.requires {
                    let mut scratch = Vec::new();
                    let g = self.eval(r, &cenv, &mut scratch, true);
                    self.vc(format!("precondition of `{name}`"), e.span, assume, g);
                }
                if f.ret == TypeRef::Unit {
                    return "0".into();
                }
                let sort = sort_of(self.prog, &f.ret);
                let r = self.fresh_const(&format!("{name}_result"), sort);
                let facts = self.type_facts(&f.ret, &r);
                assume.extend(facts);
                cenv.insert("result".into(), (r.clone(), f.ret.clone()));
                for en in &f.ensures {
                    let mut scratch = Vec::new();
                    let fact = self.eval(en, &cenv, &mut scratch, true);
                    assume.push(fact);
                }
                r
            }
        }
    }

    fn bind(&mut self, st: &mut State, name: &str, ty: &TypeRef, term: String) {
        let c = self.fresh_const(name, sort_of(self.prog, ty));
        st.assume.push(format!("(= {c} {term})"));
        st.env.insert(name.to_string(), (c, ty.clone()));
    }

    fn check_ensures(&mut self, f: &FnDecl, st: &State, result: Option<String>, span: Span) {
        let mut env = st.env.clone();
        if let Some(r) = &result {
            env.insert("result".into(), (r.clone(), f.ret.clone()));
            if let TypeRef::Named(_) = f.ret {
                let facts = self.type_facts(&f.ret, r);
                for g in facts {
                    self.vc(format!("return value satisfies type `{:?}`", f.ret), span, &st.assume, g);
                }
            }
        }
        for en in &f.ensures {
            let mut scratch = Vec::new();
            let g = self.eval(en, &env, &mut scratch, true);
            self.vc("postcondition", en.span, &st.assume, g);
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
        let mut v: Vec<(String, String)> = Vec::new();
        // parameters first, in declaration order, then locals sorted by name
        for p in &f.params {
            if let Some((c, _)) = st.env.get(&p.name) {
                v.push((p.name.clone(), c.clone()));
            }
        }
        let mut locals: Vec<(String, String)> = st
            .env
            .iter()
            .filter(|(k, _)| !f.params.iter().any(|p| &p.name == *k))
            .map(|(k, (c, _))| (k.clone(), c.clone()))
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
                let t = self.eval(init, &env, &mut st.assume, false);
                let ty = ty.clone().unwrap_or_else(|| self.infer(init, &st));
                if let TypeRef::Named(_) = ty {
                    let facts = self.type_facts(&ty, &t);
                    for g in facts {
                        self.vc(format!("`{name}` satisfies its type"), s.span, &st.assume, g);
                    }
                }
                self.bind(&mut st, name, &ty, t);
                vec![st]
            }
            StmtKind::Assign { name, value } => {
                let env = st.env.clone();
                let t = self.eval(value, &env, &mut st.assume, false);
                let ty = st.env.get(name).map(|x| x.1.clone()).unwrap_or(TypeRef::Int);
                if let TypeRef::Named(_) = ty {
                    let facts = self.type_facts(&ty, &t);
                    for g in facts {
                        self.vc(format!("`{name}` satisfies its type"), s.span, &st.assume, g);
                    }
                }
                self.bind(&mut st, name, &ty, t);
                vec![st]
            }
            StmtKind::If { cond, then_b, else_b } => {
                let env = st.env.clone();
                let c = self.eval(cond, &env, &mut st.assume, false);
                let mut ts = st.clone();
                ts.assume.push(c.clone());
                let mut es = st;
                es.assume.push(format!("(not {c})"));
                let mut out = self.exec(f, then_b, vec![ts]);
                out.extend(self.exec(f, else_b, vec![es]));
                out
            }
            StmtKind::While { cond, invariants, decreases, body } => {
                // 1. invariants hold on entry
                for inv in invariants {
                    let mut scratch = Vec::new();
                    let g = self.eval(inv, &st.env, &mut scratch, true);
                    self.vc("loop invariant on entry", inv.span, &st.assume, g);
                }
                // 2. havoc modified variables
                let mut modified = Vec::new();
                assigned_vars(body, &mut modified);
                let mut h = st.clone();
                for v in modified {
                    if let Some((_, ty)) = h.env.get(&v).cloned() {
                        let c = self.fresh_const(&v, sort_of(self.prog, &ty));
                        let facts = self.type_facts(&ty, &c);
                        h.assume.extend(facts);
                        h.env.insert(v, (c, ty));
                    }
                }
                for inv in invariants {
                    let mut scratch = Vec::new();
                    let t = self.eval(inv, &h.env, &mut scratch, true);
                    h.assume.push(t);
                }
                let env = h.env.clone();
                let c = self.eval(cond, &env, &mut h.assume, false);
                // 3. arbitrary iteration preserves invariants and decreases the measure
                let mut b = h.clone();
                b.assume.push(c.clone());
                let d0 = decreases.as_ref().map(|d| {
                    let mut scratch = Vec::new();
                    let t = self.eval(d, &b.env, &mut scratch, true);
                    (t, d.span)
                });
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
                        let mut scratch = Vec::new();
                        let g = self.eval(inv, &end.env, &mut scratch, true);
                        self.vc("loop invariant preserved", inv.span, &end.assume, g);
                    }
                    if let (Some(d), Some((t0, _))) = (decreases, &d0) {
                        let mut scratch = Vec::new();
                        let t1 = self.eval(d, &end.env, &mut scratch, true);
                        self.vc("loop measure (decreases) strictly decreases", d.span, &end.assume, format!("(< {t1} {t0})"));
                    }
                }
                // 4. exit
                h.assume.push(format!("(not {c})"));
                out.push(h);
                out
            }
            StmtKind::Return(v) => {
                let r = v.as_ref().map(|e| {
                    let env = st.env.clone();
                    self.eval(e, &env, &mut st.assume, false)
                });
                self.check_ensures(f, &st, r, s.span);
                st.returned = true;
                vec![st]
            }
            StmtKind::Assert(e) => {
                let mut a = st.assume.clone();
                let g = self.eval(e, &st.env, &mut a, true);
                self.vc("assertion", e.span, &a, g.clone());
                st.assume = a;
                st.assume.push(g);
                vec![st]
            }
            StmtKind::Expr(e) => {
                let env = st.env.clone();
                self.eval(e, &env, &mut st.assume, false);
                vec![st]
            }
        }
    }

    fn infer(&self, e: &Expr, st: &State) -> TypeRef {
        match &e.kind {
            ExprKind::Var(n) => st.env.get(n).map(|x| self.prog.base(&x.1)).unwrap_or(TypeRef::Int),
            ExprKind::Bool(_) | ExprKind::Unary(UnOp::Not, _) | ExprKind::Quant(..) => TypeRef::Bool,
            ExprKind::Binary(op, ..) => match op {
                BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod => TypeRef::Int,
                _ => TypeRef::Bool,
            },
            ExprKind::Call(n, _) => self.prog.find_fn(n).map(|f| self.prog.base(&f.ret)).unwrap_or(TypeRef::Int),
            _ => TypeRef::Int,
        }
    }
}

fn assigned_vars(stmts: &[Stmt], out: &mut Vec<String>) {
    for s in stmts {
        match &s.kind {
            StmtKind::Assign { name, .. } => {
                if !out.contains(name) {
                    out.push(name.clone())
                }
            }
            StmtKind::If { then_b, else_b, .. } => {
                assigned_vars(then_b, out);
                assigned_vars(else_b, out);
            }
            StmtKind::While { body, .. } => assigned_vars(body, out),
            _ => {}
        }
    }
}

/// Initial state for a function: parameters are fresh constants constrained by
/// their types and the preconditions.
fn entry_state(g: &mut Gen, f: &FnDecl) -> (State, Vec<(String, String)>) {
    let mut st = State { env: HashMap::new(), assume: Vec::new(), returned: false };
    let mut params = Vec::new();
    for p in &f.params {
        if p.ty == TypeRef::Io {
            continue;
        }
        let c = g.fresh_const(&p.name, sort_of(g.prog, &p.ty));
        let facts = g.type_facts(&p.ty, &c);
        st.assume.extend(facts);
        st.env.insert(p.name.clone(), (c.clone(), p.ty.clone()));
        params.push((p.name.clone(), c));
    }
    for r in &f.requires {
        let mut scratch = Vec::new();
        let t = g.eval(r, &st.env, &mut scratch, true);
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

/// Parse `((x 5) (y (- 3)))` into pairs.
pub fn parse_values(s: &str) -> Vec<(String, String)> {
    #[derive(Debug)]
    enum Sx {
        A(String),
        L(Vec<Sx>),
    }
    fn parse(toks: &[String], i: &mut usize) -> Sx {
        if toks[*i] == "(" {
            *i += 1;
            let mut v = Vec::new();
            while *i < toks.len() && toks[*i] != ")" {
                v.push(parse(toks, i));
            }
            *i += 1;
            Sx::L(v)
        } else {
            let a = toks[*i].clone();
            *i += 1;
            Sx::A(a)
        }
    }
    fn show(x: &Sx) -> String {
        match x {
            Sx::A(a) => a.clone(),
            Sx::L(v) => {
                if v.len() == 2 {
                    if let (Sx::A(op), rest) = (&v[0], &v[1]) {
                        if op == "-" {
                            return format!("-{}", show(rest));
                        }
                    }
                }
                format!("({})", v.iter().map(show).collect::<Vec<_>>().join(" "))
            }
        }
    }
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
    if toks.is_empty() || toks[0] != "(" {
        return Vec::new();
    }
    let mut i = 0;
    let mut out = Vec::new();
    if let Sx::L(items) = parse(&toks, &mut i) {
        for it in items {
            if let Sx::L(pair) = it {
                if pair.len() == 2 {
                    let name = show(&pair[0]).trim_matches('|').to_string();
                    out.push((name, show(&pair[1])));
                }
            }
        }
    }
    out
}

pub fn verify(prog: &Program, timeout_ms: u64) -> Outcome {
    let mut reports = Vec::new();
    let mut diags = Vec::new();
    for f in &prog.fns {
        let mut g = Gen { prog, fresh: 0, decls: Vec::new(), vcs: Vec::new(), cur_vars: Vec::new() };
        let (st, params) = entry_state(&mut g, f);
        let ends = g.exec(f, &f.body, vec![st]);
        if f.ret == TypeRef::Unit {
            for end in ends.iter().filter(|s| !s.returned) {
                let end = end.clone();
                g.check_ensures(f, &end, None, f.span);
            }
        }
        let kind = if f.kind == FnKind::Property { "property" } else { "function" };
        if g.vcs.is_empty() {
            reports.push(FnReport { name: f.name.clone(), kind, status: Status::Proved, obligations: 0, proved: 0 });
            continue;
        }
        let mut script = String::new();
        script.push_str("(set-option :produce-models true)\n");
        script.push_str(&format!("(set-option :timeout {timeout_ms})\n"));
        script.push_str(PRELUDE);
        // Declarations use plain symbols (with @) — legal in SMT-LIB.
        for (n, s) in &g.decls {
            script.push_str(&format!("(declare-const {n} {s})\n"));
        }
        for (i, vc) in g.vcs.iter().enumerate() {
            let pnames: Vec<String> = if vc.vars.is_empty() { params.iter().map(|p| p.1.clone()).collect() } else { vc.vars.iter().map(|p| p.1.clone()).collect() };
            script.push_str("(push 1)\n");
            for a in &vc.assume {
                script.push_str(&format!("(assert {})\n", a));
            }
            script.push_str(&format!("(assert (not {}))\n", vc.goal));
            script.push_str(&format!("(echo \"@@VC {i}\")\n(check-sat)\n"));
            if !pnames.is_empty() {
                script.push_str(&format!("(get-value ({}))\n", pnames.join(" ")));
            }
            script.push_str("(pop 1)\n");
        }
        if std::env::var("KEI_DUMP_SMT").is_ok() {
            eprintln!(";; ---- {} ----\n{script}", f.name);
        }
        let out = match run_solver(&script) {
            Ok(o) => o,
            Err(e) => {
                diags.push(Diag::error("K0303", f.span, e).with_hint("install z3 (e.g. `pip install z3-solver`) or set KEI_Z3"));
                return Outcome { reports, diags };
            }
        };
        // split output by markers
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
            match res.as_str() {
                "unsat" => proved += 1,
                "sat" => {
                    status = Status::Failed;
                    let raw = parse_values(vals);
                    let shown = if vc.vars.is_empty() { params.clone() } else { vc.vars.clone() };
                    let cex: Vec<(String, String)> = shown
                        .iter()
                        .map(|(user, c)| {
                            let v = raw.iter().find(|(n, _)| n == c).map(|x| x.1.clone()).unwrap_or_else(|| "?".into());
                            (user.clone(), v)
                        })
                        .collect();
                    let mut d = Diag::error("K0301", vc.span, format!("in `{}`: cannot prove {}", f.name, vc.kind));
                    d.counterexample = Some(cex);
                    d.hint = Some(hint_for(&vc.kind));
                    if f.kind == FnKind::Property {
                        d.severity = "warning";
                    }
                    diags.push(d);
                }
                _ => {
                    if status == Status::Proved {
                        status = Status::Unknown;
                    }
                    let mut d = Diag::error("K0302", vc.span, format!("in `{}`: could not decide {} (solver: {})", f.name, vc.kind, if res.is_empty() { "no answer" } else { res }));
                    d.hint = Some("add an intermediate `assert`, strengthen a loop invariant, or split the function".into());
                    if f.kind == FnKind::Property {
                        d.severity = "warning";
                    }
                    diags.push(d);
                }
            }
        }
        reports.push(FnReport { name: f.name.clone(), kind, status, obligations: g.vcs.len(), proved });
    }
    Outcome { reports, diags }
}

fn hint_for(kind: &str) -> String {
    if kind.contains("overflow") {
        "add a `requires` bounding the inputs, or restructure the arithmetic (e.g. `lo + (hi - lo) / 2`)".into()
    } else if kind.contains("division") {
        "add `requires d != 0` (and exclude MIN / -1) or check the divisor before dividing".into()
    } else if kind.contains("invariant") {
        "the loop invariant is too weak or wrong; it must hold before the loop and after every iteration".into()
    } else if kind.contains("decreases") {
        "choose a measure that is >= 0 inside the loop and shrinks every iteration".into()
    } else if kind.contains("precondition") {
        "the caller must establish the callee's `requires`; add a check or a `requires` to the caller".into()
    } else if kind.contains("postcondition") {
        "the body does not establish `ensures` for the counterexample inputs; fix the body or weaken the contract".into()
    } else {
        "inspect the counterexample".into()
    }
}

/// Ask the solver for inputs that satisfy a function's precondition and lie as
/// close as possible to the given targets. Used to seed property-based tests.
pub fn smt_seeds(prog: &Program, f: &FnDecl, targets: &[Vec<i64>]) -> Vec<Vec<i64>> {
    let mut g = Gen { prog, fresh: 0, decls: Vec::new(), vcs: Vec::new(), cur_vars: Vec::new() };
    let (st, params) = entry_state(&mut g, f);
    if params.is_empty() {
        return Vec::new();
    }
    let types: Vec<TypeRef> = f.params.iter().filter(|p| p.ty != TypeRef::Io).map(|p| prog.base(&p.ty)).collect();
    let mut script = String::from("(set-option :produce-models true)\n(set-option :timeout 1500)\n");
    script.push_str(PRELUDE);
    for (n, s) in &g.decls {
        script.push_str(&format!("(declare-const {n} {s})\n"));
    }
    let pnames: Vec<String> = params.iter().map(|p| p.1.clone()).collect();
    for (i, tg) in targets.iter().enumerate() {
        script.push_str("(push 1)\n");
        for a in &st.assume {
            script.push_str(&format!("(assert {a})\n"));
        }
        let mut dist = Vec::new();
        for ((c, ty), t) in pnames.iter().zip(&types).zip(tg) {
            if *ty == TypeRef::Int {
                let tl = int_lit(*t);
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
        lines.next(); // index
        let res = lines.next().unwrap_or("").trim();
        if res != "sat" {
            continue;
        }
        let rest: String = lines.filter(|l| !l.starts_with("(error")).collect::<Vec<_>>().join("\n");
        let vals = parse_values(&rest);
        let mut row = Vec::new();
        let mut ok = true;
        for (c, ty) in pnames.iter().zip(&types) {
            match vals.iter().find(|(n, _)| n == c) {
                Some((_, v)) => {
                    if *ty == TypeRef::Bool {
                        row.push(if v == "true" { 1 } else { 0 });
                    } else {
                        match v.parse::<i64>() {
                            Ok(x) => row.push(x),
                            Err(_) => ok = false,
                        }
                    }
                }
                None => ok = false,
            }
        }
        if ok && !seeds.contains(&row) {
            seeds.push(row);
        }
    }
    seeds
}
