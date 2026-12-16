//! Specification quality (roadmap V3, ADR 0022): `kei verify --spec-check`.
//!
//! A proof is only as good as its contract. Three checks look for contracts
//! that prove less than they appear to:
//!
//! * vacuity: the `requires` (with the parameter types) admit no input, so
//!   every obligation of the body holds vacuously (`K0304`);
//! * trivial `ensures`: a clause follows from the `requires` alone, so it asks
//!   nothing of the body (`K0305`);
//! * mutation: small changes to the body (`<` to `<=`, `+ 1` to `- 1`,
//!   dropping an assignment, ...) that still verify are places where the
//!   contract does not pin the behaviour down (`K0306`).

use crate::ast::*;
use crate::diag::{Diag, Span};
use crate::verify::{self, Probe, Status};
use serde::Serialize;

/// At most this many mutants per function, spread over the body.
pub const MAX_MUTANTS: usize = 12;

/// One mutated copy of a function.
pub struct Mutant {
    pub f: FnDecl,
    /// The number of the mutation site in the body, as compiler/verify
    /// numbers them too.
    pub site: usize,
    /// What was changed, e.g. "changing `<` to `<=`".
    pub what: String,
    pub span: Span,
}

#[derive(Debug, Clone, Serialize)]
pub struct MutantReport {
    pub what: String,
    pub line: u32,
    pub col: u32,
    /// `killed` (a contract obligation fails), `rejected` (only a safety
    /// obligation such as bounds or overflow fails, which says nothing about
    /// the contract), `survived` (the mutant verifies) or `inconclusive`.
    pub result: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct FnSpecReport {
    pub name: String,
    /// The `requires` admit no input. `None` when the function has no
    /// `requires` or the solver could not decide.
    pub vacuous: Option<bool>,
    /// Indices of `ensures` clauses that follow from the `requires` alone.
    pub trivial_ensures: Vec<usize>,
    /// No result satisfies the `ensures` (with the `requires` and types):
    /// every caller learns `false`, so the code after a call is proved
    /// vacuously (ADR 0055).
    pub unsatisfiable: bool,
    pub mutants: Vec<MutantReport>,
    /// killed / (killed + survived); `None` when no mutant was decided.
    pub spec_strength: Option<f64>,
    #[serde(skip)]
    pub span: Span,
    #[serde(skip)]
    pub ensures_spans: Vec<Span>,
}

impl FnSpecReport {
    pub fn count(&self, result: &str) -> usize {
        self.mutants.iter().filter(|m| m.result == result).count()
    }
}

/// Functions the spec check looks at: the program's own functions with a
/// body (not `spec`, `extern` or `property`, and not imported packages').
/// `KEI_ONLY=a,b` narrows them as it does for `kei verify` (a development aid).
pub fn targets(prog: &Program) -> Vec<&FnDecl> {
    let only: Vec<String> = std::env::var("KEI_ONLY").map(|v| v.split(',').map(|x| x.to_string()).collect()).unwrap_or_default();
    prog.fns
        .iter()
        .filter(|f| f.kind == FnKind::Function && !f.name.contains('.') && !f.body.is_empty())
        .filter(|f| only.is_empty() || only.contains(&f.name))
        .collect()
}

/// Run the three checks on every target function; mutants only for the
/// functions in `proved`.
pub fn check(path: &str, prog: &Program, timeout_ms: u64, proved: &std::collections::HashSet<String>) -> (Vec<FnSpecReport>, bool) {
    let fns = targets(prog);
    // job kinds: 0 vacuity, 1 trivial(k), 2 mutant(m), 3 unsatisfiable
    let mut jobs: Vec<(FnDecl, Probe)> = Vec::new();
    let mut tags: Vec<(usize, u8, usize)> = Vec::new();
    let mut all_mutants: Vec<Vec<(String, Span)>> = Vec::new();
    // instances of one generic function share a body: mutate only the first
    let mut mutated_generics: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for (fi, f) in fns.iter().enumerate() {
        let first_instance = match f.name.split_once('<') {
            Some((base, _)) => mutated_generics.insert(base),
            None => true,
        };
        if !f.requires.is_empty() {
            jobs.push(((*f).clone(), Probe::Vacuity));
            tags.push((fi, 0, 0));
        }
        for k in 0..f.ensures.len() {
            jobs.push(((*f).clone(), Probe::Trivial(k)));
            tags.push((fi, 1, k));
        }
        if !f.ensures.is_empty() {
            jobs.push(((*f).clone(), Probe::Unsatisfiable));
            tags.push((fi, 3, 0));
        }
        let mut info = Vec::new();
        // a function without `ensures` promises nothing (every mutant would
        // survive), and one that is not proved would "kill" every mutant
        if !f.ensures.is_empty() && proved.contains(&f.name) && first_instance {
            for (m, mu) in mutants(f, MAX_MUTANTS).into_iter().enumerate() {
                info.push((mu.what, mu.span));
                jobs.push((mu.f, Probe::Mutant(mu.site)));
                tags.push((fi, 2, m));
            }
        }
        all_mutants.push(info);
    }
    let results = verify::run_probes_at(path, prog, &jobs, timeout_ms);
    let solver_missing = results.iter().any(|r| r.solver_error);
    let mut reports: Vec<FnSpecReport> = fns
        .iter()
        .map(|f| FnSpecReport {
            name: f.name.clone(),
            vacuous: None,
            trivial_ensures: Vec::new(),
            unsatisfiable: false,
            mutants: Vec::new(),
            spec_strength: None,
            span: f.span,
            ensures_spans: f.ensures.iter().map(|e| e.span).collect(),
        })
        .collect();
    for ((fi, kind, k), r) in tags.into_iter().zip(results) {
        let rep = &mut reports[fi];
        match kind {
            0 => {
                rep.vacuous = match r.status {
                    Status::Proved => Some(true),
                    Status::Failed => Some(false),
                    Status::Unknown => None,
                }
            }
            1 => {
                if r.status == Status::Proved {
                    rep.trivial_ensures.push(k)
                }
            }
            3 => rep.unsatisfiable = !r.solver_error && r.status == Status::Proved,
            _ => {
                let (what, span) = all_mutants[fi][k].clone();
                let result = if r.solver_error {
                    "inconclusive"
                } else if r.status == Status::Proved {
                    "survived"
                } else if r.refuted.iter().any(|kd| verify::contract_kind(kd)) {
                    "killed"
                } else if !r.refuted.is_empty() {
                    "rejected"
                } else {
                    "inconclusive"
                };
                rep.mutants.push(MutantReport { what, line: span.line, col: span.col, result });
            }
        }
    }
    for rep in &mut reports {
        // with contradictory `requires` everything else is vacuous too
        if rep.vacuous == Some(true) {
            rep.trivial_ensures.clear();
            rep.unsatisfiable = false;
            rep.mutants.clear();
        }
        let (k, s) = (rep.count("killed"), rep.count("survived"));
        if k + s > 0 {
            rep.spec_strength = Some(((k as f64 / (k + s) as f64) * 1000.0).round() / 1000.0);
        }
    }
    (reports, solver_missing)
}

/// Whether each function's contract decides what a caller can observe of
/// it (ADR 0053): its result and the final values of its `inout`
/// parameters. A function that takes a capability is never decided, since
/// the verifier does not model the outside world it acts on; one with no
/// `ensures` is decided only when it returns nothing to observe. Otherwise
/// the solver must prove that two results allowed by the contract are
/// equal; a timeout counts as not decided.
pub fn determined(path: &str, prog: &Program, timeout_ms: u64) -> std::collections::HashMap<String, bool> {
    let mut out = std::collections::HashMap::new();
    let mut jobs: Vec<(FnDecl, Probe)> = Vec::new();
    for f in targets(prog) {
        let observable = f.ret != TypeRef::Unit || f.params.iter().any(|p| p.inout && !p.ty.is_cap());
        if f.params.iter().any(|p| p.ty.is_cap()) {
            out.insert(f.name.clone(), false);
        } else if !observable {
            out.insert(f.name.clone(), true);
        } else if f.ensures.is_empty() {
            out.insert(f.name.clone(), false);
        } else {
            jobs.push((f.clone(), Probe::Determined));
        }
    }
    for ((f, _), r) in jobs.iter().zip(verify::run_probes_at(path, prog, &jobs, timeout_ms)) {
        out.insert(f.name.clone(), !r.solver_error && r.status == Status::Proved);
    }
    out
}

/// The functions of `fns` whose `ensures` no result can meet (ADR 0055):
/// for a trusted `extern`, a contract that would make every caller's later
/// code vacuous if the C implementation ever returned.
pub fn unsatisfiable(path: &str, prog: &Program, fns: &[&FnDecl], timeout_ms: u64) -> std::collections::HashSet<String> {
    let jobs: Vec<(FnDecl, Probe)> = fns.iter().filter(|f| !f.ensures.is_empty()).map(|f| ((*f).clone(), Probe::Unsatisfiable)).collect();
    let rs = verify::run_probes_at(path, prog, &jobs, timeout_ms);
    jobs.iter().zip(rs).filter(|(_, r)| !r.solver_error && r.status == Status::Proved).map(|((f, _), _)| f.name.clone()).collect()
}

/// Diagnostics for the reports: vacuous `requires` are errors, trivial
/// `ensures` and surviving mutants are warnings.
pub fn diags(reports: &[FnSpecReport]) -> Vec<Diag> {
    let mut out = Vec::new();
    for r in reports {
        if r.vacuous == Some(true) {
            out.push(
                Diag::error("K0304", r.span, format!("the `requires` of `{}` admit no input: every proof about it is vacuous", r.name))
                    .with_hint("the preconditions contradict each other or the parameter types; remove or fix the contradiction"),
            );
        }
        if r.unsatisfiable {
            let mut d = Diag::error(
                "K0308",
                r.span,
                format!("the `ensures` of `{}` can never be met: a call to it never returns, so the code after each call is proved vacuously", r.name),
            )
            .with_hint("a function that may return must promise something it can deliver; if it truly never returns, keep the code after its calls trivial, since nothing there is checked");
            d.severity = "warning";
            out.push(d);
        }
        for &k in &r.trivial_ensures {
            let mut d = Diag::error(
                "K0305",
                r.ensures_spans.get(k).copied().unwrap_or(r.span),
                format!("`ensures` #{} of `{}` follows from its `requires` and types alone: it asks nothing of the body", k + 1, r.name),
            )
            .with_hint("state what the result must be (relate `result` to the inputs), or drop the clause if it only restates the types");
            d.severity = "warning";
            out.push(d);
        }
        for m in r.mutants.iter().filter(|m| m.result == "survived") {
            let mut d = Diag::error(
                "K0306",
                Span { line: m.line, col: m.col, file: r.span.file },
                format!("in `{}`: the body still verifies after {}: the contract does not pin this down", r.name, m.what),
            )
            .with_hint("strengthen `ensures` so this change breaks the proof, or ignore it if the two versions behave the same");
            d.severity = "warning";
            out.push(d);
        }
    }
    out
}

/// Up to `cap` mutants of `f`, spread evenly over its mutation sites.
pub fn mutants(f: &FnDecl, cap: usize) -> Vec<Mutant> {
    let mut count = Mutator { target: usize::MAX, seen: 0, done: None };
    let mut body = f.body.clone();
    count.stmts(&mut body);
    let total = count.seen;
    let picks: Vec<usize> = if total <= cap { (0..total).collect() } else { (0..cap).map(|i| i * total / cap).collect() };
    let mut out = Vec::new();
    for t in picks {
        let mut m = Mutator { target: t, seen: 0, done: None };
        let mut body = f.body.clone();
        m.stmts(&mut body);
        if let Some((what, span)) = m.done {
            let mut g = f.clone();
            g.body = body;
            out.push(Mutant { f: g, site: t, what, span });
        }
    }
    out
}

/// Walks the executable parts of a body (not invariants, `decreases`,
/// `assert` or quantifiers, which are specification) and applies the
/// mutation numbered `target`.
struct Mutator {
    target: usize,
    seen: usize,
    done: Option<(String, Span)>,
}

fn op_text(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "+",
        BinOp::Sub => "-",
        BinOp::Mul => "*",
        BinOp::Div => "/",
        BinOp::Mod => "%",
        BinOp::Lt => "<",
        BinOp::Le => "<=",
        BinOp::Gt => ">",
        BinOp::Ge => ">=",
        BinOp::Eq => "==",
        BinOp::Ne => "!=",
        BinOp::And => "&&",
        BinOp::Or => "||",
        BinOp::Implies => "==>",
    }
}

impl Mutator {
    /// Count a site; true when it is the one to mutate.
    fn hit(&mut self) -> bool {
        let h = self.seen == self.target && self.done.is_none();
        self.seen += 1;
        h
    }

    fn stmts(&mut self, ss: &mut Vec<Stmt>) {
        let mut i = 0;
        while i < ss.len() {
            let droppable = matches!(ss[i].kind, StmtKind::Assign { .. } | StmtKind::AssignIndex { .. } | StmtKind::AssignField { .. });
            if droppable && self.hit() {
                let s = ss.remove(i);
                let name = match &s.kind {
                    StmtKind::Assign { name, .. } => name.clone(),
                    StmtKind::AssignIndex { name, .. } => format!("{name}[..]"),
                    StmtKind::AssignField { name, field, .. } => format!("{name}.{field}"),
                    _ => unreachable!(),
                };
                self.done = Some((format!("dropping the assignment to `{name}`"), s.span));
                continue;
            }
            self.stmt(&mut ss[i]);
            i += 1;
        }
    }

    fn stmt(&mut self, s: &mut Stmt) {
        match &mut s.kind {
            StmtKind::Let { init, .. } => self.expr(init),
            StmtKind::Assign { value, .. } | StmtKind::AssignField { value, .. } => self.expr(value),
            StmtKind::AssignIndex { index, value, .. } => {
                self.expr(index);
                self.expr(value)
            }
            StmtKind::If { cond, then_b, else_b } => {
                self.expr(cond);
                self.stmts(then_b);
                self.stmts(else_b)
            }
            StmtKind::While { cond, body, .. } => {
                self.expr(cond);
                self.stmts(body)
            }
            StmtKind::Match { scrut, arms } => {
                self.expr(scrut);
                for (_, b) in arms {
                    self.stmts(b)
                }
            }
            StmtKind::Return(Some(e)) | StmtKind::Expr(e) => self.expr(e),
            StmtKind::Scope { body, .. } => self.stmts(body),
            StmtKind::Select { arms, after } => {
                for (h, b) in arms {
                    self.stmt(h);
                    self.stmts(b)
                }
                if let Some(a) = after {
                    self.expr(&mut a.ms);
                    self.stmts(&mut a.body)
                }
            }
            StmtKind::Return(None) | StmtKind::Assert(_) | StmtKind::Cancel(_) | StmtKind::Reveal(_) => {}
        }
    }

    fn expr(&mut self, e: &mut Expr) {
        let span = e.span;
        match &mut e.kind {
            ExprKind::Int(k) => {
                if let Some(k1) = k.checked_add(1) {
                    if self.hit() {
                        self.done = Some((format!("changing `{k}` to `{k1}`"), span));
                        *k = k1;
                    }
                }
            }
            ExprKind::Bool(b) => {
                if self.hit() {
                    self.done = Some((format!("changing `{b}` to `{}`", !*b), span));
                    *b = !*b;
                }
            }
            ExprKind::Unary(op, x) => {
                if *op == UnOp::Not && self.hit() {
                    self.done = Some(("dropping a `!`".into(), span));
                    let inner = (**x).clone();
                    *e = inner;
                    return;
                }
                self.expr(x)
            }
            ExprKind::Binary(op, l, r) => {
                let swap = match op {
                    BinOp::Lt => Some(BinOp::Le),
                    BinOp::Le => Some(BinOp::Lt),
                    BinOp::Gt => Some(BinOp::Ge),
                    BinOp::Ge => Some(BinOp::Gt),
                    BinOp::Eq => Some(BinOp::Ne),
                    BinOp::Ne => Some(BinOp::Eq),
                    BinOp::And => Some(BinOp::Or),
                    BinOp::Or => Some(BinOp::And),
                    // only next to an integer literal: `+` also joins strings
                    BinOp::Add if is_int(l) || is_int(r) => Some(BinOp::Sub),
                    BinOp::Sub if is_int(l) || is_int(r) => Some(BinOp::Add),
                    _ => None,
                };
                if let Some(to) = swap {
                    if self.hit() {
                        self.done = Some((format!("changing `{}` to `{}`", op_text(*op), op_text(to)), span));
                        *op = to;
                        return;
                    }
                }
                self.expr(l);
                self.expr(r)
            }
            ExprKind::Call(_, args) | ExprKind::ArrayLit(args) => {
                for a in args {
                    self.expr(a)
                }
            }
            ExprKind::Index(a, i) => {
                self.expr(a);
                self.expr(i)
            }
            ExprKind::Field(x, _) | ExprKind::Is(x, _) | ExprKind::Spawn(_, x) | ExprKind::Channel(_, x) | ExprKind::Send(_, x) => {
                self.expr(x)
            }
            ExprKind::StructLit(_, fs) => {
                for (_, v) in fs {
                    self.expr(v)
                }
            }
            ExprKind::Match(x, arms) => {
                self.expr(x);
                for (_, v) in arms {
                    self.expr(v)
                }
            }
            ExprKind::Float(_)
            | ExprKind::Str(_)
            | ExprKind::Var(_)
            | ExprKind::Inout(_)
            | ExprKind::Quant(..)
            | ExprKind::Await(..)
            | ExprKind::Recv(..) => {}
        }
    }
}

fn is_int(e: &Expr) -> bool {
    matches!(e.kind, ExprKind::Int(_))
}
