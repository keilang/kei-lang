//! Type checking and well-formedness rules.

use crate::ast::*;
use crate::diag::{Diag, Span};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Exec,
    /// Specification context; `result_ty` is Some inside `ensures`.
    Spec,
    /// `assert`: specification that may also call pure user functions.
    Assert,
}

struct Ck<'a> {
    prog: &'a Program,
    diags: Vec<Diag>,
    scopes: Vec<HashMap<String, (TypeRef, bool)>>,
    result_ty: Option<TypeRef>,
    self_ty: Option<TypeRef>,
}

pub fn check(prog: &Program) -> Vec<Diag> {
    let mut ck = Ck { prog, diags: Vec::new(), scopes: Vec::new(), result_ty: None, self_ty: None };
    ck.run();
    ck.diags
}

fn tname(t: &TypeRef) -> String {
    match t {
        TypeRef::Int => "Int".into(),
        TypeRef::Bool => "Bool".into(),
        TypeRef::Io => "Io".into(),
        TypeRef::Str => "String".into(),
        TypeRef::Unit => "()".into(),
        TypeRef::Named(n) => n.clone(),
    }
}

impl<'a> Ck<'a> {
    fn err(&mut self, code: &'static str, span: Span, msg: impl Into<String>) {
        self.diags.push(Diag::error(code, span, msg));
    }

    fn compatible(&self, want: &TypeRef, got: &TypeRef) -> bool {
        self.prog.base(want) == self.prog.base(got)
    }

    fn run(&mut self) {
        let mut seen: HashMap<String, Span> = HashMap::new();
        for t in &self.prog.types {
            if seen.insert(t.name.clone(), t.span).is_some() || matches!(t.name.as_str(), "Int" | "Bool" | "Io" | "String") {
                self.err("K0205", t.span, format!("duplicate type `{}`", t.name));
            }
            let base = self.prog.base(&t.base);
            if !matches!(base, TypeRef::Int | TypeRef::Bool) {
                self.err("K0202", t.span, "refinement types must refine Int or Bool");
            }
            self.self_ty = Some(base);
            self.scopes.push(HashMap::new());
            let pt = self.expr(&t.pred, Mode::Spec);
            self.scopes.pop();
            self.self_ty = None;
            if let Some(pt) = pt {
                if !self.compatible(&TypeRef::Bool, &pt) {
                    self.err("K0202", t.pred.span, "refinement predicate must be Bool");
                }
            }
        }
        let mut fseen: HashMap<String, Span> = HashMap::new();
        for f in &self.prog.fns {
            if fseen.insert(f.name.clone(), f.span).is_some() || f.name == "println" {
                self.err("K0205", f.span, format!("duplicate function `{}`", f.name));
            }
        }
        for f in &self.prog.fns {
            self.check_fn(f);
        }
    }

    fn check_type_exists(&mut self, t: &TypeRef, span: Span) {
        if let TypeRef::Named(n) = t {
            if self.prog.find_type(n).is_none() {
                self.err("K0201", span, format!("unknown type `{n}`"));
            }
        }
    }

    fn check_fn(&mut self, f: &FnDecl) {
        let mut scope = HashMap::new();
        for p in &f.params {
            self.check_type_exists(&p.ty, p.span);
            if p.ty == TypeRef::Str {
                self.err("K0202", p.span, "String parameters are not supported yet (only literals for println)");
            }
            if f.kind == FnKind::Property && p.ty == TypeRef::Io {
                self.err("K0209", p.span, "properties must be pure and cannot take capabilities");
            }
            if scope.insert(p.name.clone(), (p.ty.clone(), false)).is_some() {
                self.err("K0205", p.span, format!("duplicate parameter `{}`", p.name));
            }
        }
        self.check_type_exists(&f.ret, f.span);
        if matches!(f.ret, TypeRef::Io | TypeRef::Str) {
            self.err("K0209", f.span, "functions cannot return Io or String");
        }
        if f.name == "main" {
            let ok = f.ret == TypeRef::Unit
                && (f.params.is_empty() || (f.params.len() == 1 && f.params[0].ty == TypeRef::Io))
                && f.requires.is_empty();
            if !ok {
                self.err("K0211", f.span, "`main` must be `fn main()` or `fn main(io: Io)` without contracts");
            }
        }
        self.scopes = vec![scope];
        for r in &f.requires {
            self.bool_expr(r, Mode::Spec);
        }
        if f.ret != TypeRef::Unit {
            self.result_ty = Some(f.ret.clone());
        }
        for e in &f.ensures {
            self.bool_expr(e, Mode::Spec);
        }
        self.result_ty = None;
        self.scopes.push(HashMap::new());
        self.block(&f.body, &f.ret);
        self.scopes.clear();
        if f.ret != TypeRef::Unit && !definitely_returns(&f.body) {
            self.err("K0206", f.span, format!("function `{}` may reach its end without returning a value", f.name));
        }
    }

    fn lookup(&self, n: &str) -> Option<(TypeRef, bool)> {
        for s in self.scopes.iter().rev() {
            if let Some(v) = s.get(n) {
                return Some(v.clone());
            }
        }
        None
    }

    fn block(&mut self, stmts: &[Stmt], ret: &TypeRef) {
        self.scopes.push(HashMap::new());
        for s in stmts {
            self.stmt(s, ret);
        }
        self.scopes.pop();
    }

    fn bool_expr(&mut self, e: &Expr, mode: Mode) {
        if let Some(t) = self.expr(e, mode) {
            if !self.compatible(&TypeRef::Bool, &t) {
                self.err("K0202", e.span, format!("expected Bool, found {}", tname(&t)));
            }
        }
    }

    fn stmt(&mut self, s: &Stmt, ret: &TypeRef) {
        match &s.kind {
            StmtKind::Let { name, mutable, ty, init } => {
                let it = self.expr(init, Mode::Exec);
                if let Some(t) = ty {
                    self.check_type_exists(t, s.span);
                }
                if let Some(it) = &it {
                    if *it == TypeRef::Io || *it == TypeRef::Str || *it == TypeRef::Unit {
                        self.err("K0209", s.span, format!("cannot bind a value of type {} to a variable", tname(it)));
                    }
                    if let Some(t) = ty {
                        if !self.compatible(t, it) {
                            self.err("K0202", init.span, format!("expected {}, found {}", tname(t), tname(it)));
                        }
                    }
                }
                let t = ty.clone().or(it).unwrap_or(TypeRef::Int);
                if self.lookup(name).is_some() {
                    self.err("K0205", s.span, format!("`{name}` shadows an existing binding; choose a new name"));
                }
                self.scopes.last_mut().unwrap().insert(name.clone(), (t, *mutable));
            }
            StmtKind::Assign { name, value } => {
                let vt = self.expr(value, Mode::Exec);
                match self.lookup(name) {
                    None => self.err("K0201", s.span, format!("unknown variable `{name}`")),
                    Some((t, m)) => {
                        if !m {
                            self.diags.push(
                                Diag::error("K0203", s.span, format!("cannot assign to immutable `{name}`"))
                                    .with_hint(format!("declare it with `var {name} = ...`")),
                            );
                        }
                        if let Some(vt) = vt {
                            if !self.compatible(&t, &vt) {
                                self.err("K0202", value.span, format!("expected {}, found {}", tname(&t), tname(&vt)));
                            }
                        }
                    }
                }
            }
            StmtKind::If { cond, then_b, else_b } => {
                self.bool_expr(cond, Mode::Exec);
                self.block(then_b, ret);
                self.block(else_b, ret);
            }
            StmtKind::While { cond, invariants, decreases, body } => {
                self.bool_expr(cond, Mode::Exec);
                for i in invariants {
                    self.bool_expr(i, Mode::Spec);
                }
                match decreases {
                    None => self.diags.push(
                        Diag::error("K0210", s.span, "`while` loop needs a `decreases` clause")
                            .with_hint("add e.g. `decreases n - i` that is >= 0 and shrinks every iteration"),
                    ),
                    Some(d) => {
                        if let Some(t) = self.expr(d, Mode::Spec) {
                            if !self.compatible(&TypeRef::Int, &t) {
                                self.err("K0202", d.span, "`decreases` must be an Int expression");
                            }
                        }
                    }
                }
                self.block(body, ret);
            }
            StmtKind::Return(v) => match (v, ret) {
                (None, TypeRef::Unit) => {}
                (None, _) => self.err("K0202", s.span, format!("expected a return value of type {}", tname(ret))),
                (Some(e), TypeRef::Unit) => {
                    self.expr(e, Mode::Exec);
                    self.err("K0202", s.span, "function has no return type but returns a value");
                }
                (Some(e), _) => {
                    if let Some(t) = self.expr(e, Mode::Exec) {
                        if !self.compatible(ret, &t) {
                            self.err("K0202", e.span, format!("expected {}, found {}", tname(ret), tname(&t)));
                        }
                    }
                }
            },
            StmtKind::Assert(e) => self.bool_expr(e, Mode::Assert),
            StmtKind::Expr(e) => {
                if !matches!(e.kind, ExprKind::Call(..)) {
                    self.err("K0202", e.span, "only calls can be used as statements");
                }
                self.expr(e, Mode::Exec);
            }
        }
    }

    fn expr(&mut self, e: &Expr, mode: Mode) -> Option<TypeRef> {
        match &e.kind {
            ExprKind::Int(_) => Some(TypeRef::Int),
            ExprKind::Bool(_) => Some(TypeRef::Bool),
            ExprKind::Str(_) => Some(TypeRef::Str),
            ExprKind::Var(n) => {
                if n == "result" && self.lookup(n).is_none() {
                    return match (&self.result_ty, mode) {
                        (Some(t), Mode::Spec) => Some(t.clone()),
                        _ => {
                            self.err("K0207", e.span, "`result` can only be used in `ensures`");
                            None
                        }
                    };
                }
                if n == "self" {
                    return match &self.self_ty {
                        Some(t) => Some(t.clone()),
                        None => {
                            self.err("K0201", e.span, "`self` is only valid in a refinement type predicate");
                            None
                        }
                    };
                }
                match self.lookup(n) {
                    Some((t, _)) => {
                        if t == TypeRef::Io && mode != Mode::Exec {
                            self.err("K0209", e.span, "capabilities cannot appear in specifications");
                        }
                        Some(t)
                    }
                    None => {
                        self.err("K0201", e.span, format!("unknown variable `{n}`"));
                        None
                    }
                }
            }
            ExprKind::Unary(op, x) => {
                let t = self.expr(x, mode)?;
                let want = if *op == UnOp::Neg { TypeRef::Int } else { TypeRef::Bool };
                if !self.compatible(&want, &t) {
                    self.err("K0202", x.span, format!("expected {}, found {}", tname(&want), tname(&t)));
                }
                Some(want)
            }
            ExprKind::Binary(op, a, b) => {
                if *op == BinOp::Implies && mode == Mode::Exec {
                    self.err("K0207", e.span, "`==>` is only allowed in specifications");
                }
                let ta = self.expr(a, mode);
                let tb = self.expr(b, mode);
                let (operand, out) = match op {
                    BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod => (Some(TypeRef::Int), TypeRef::Int),
                    BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => (Some(TypeRef::Int), TypeRef::Bool),
                    BinOp::And | BinOp::Or | BinOp::Implies => (Some(TypeRef::Bool), TypeRef::Bool),
                    BinOp::Eq | BinOp::Ne => (None, TypeRef::Bool),
                };
                let (ta, tb) = (ta?, tb?);
                match operand {
                    Some(w) => {
                        for (t, x) in [(&ta, a), (&tb, b)] {
                            if !self.compatible(&w, t) {
                                self.err("K0202", x.span, format!("expected {}, found {}", tname(&w), tname(t)));
                            }
                        }
                    }
                    None => {
                        if !self.compatible(&ta, &tb) || !matches!(self.prog.base(&ta), TypeRef::Int | TypeRef::Bool) {
                            self.err("K0202", e.span, format!("cannot compare {} with {}", tname(&ta), tname(&tb)));
                        }
                    }
                }
                Some(out)
            }
            ExprKind::Quant(_, v, lo, hi, body) => {
                if mode == Mode::Exec {
                    self.err("K0207", e.span, "quantifiers are only allowed in specifications");
                }
                for x in [lo, hi] {
                    if let Some(t) = self.expr(x, mode) {
                        if !self.compatible(&TypeRef::Int, &t) {
                            self.err("K0202", x.span, "quantifier bounds must be Int");
                        }
                    }
                }
                let mut sc = HashMap::new();
                sc.insert(v.clone(), (TypeRef::Int, false));
                self.scopes.push(sc);
                self.bool_expr(body, mode);
                self.scopes.pop();
                Some(TypeRef::Bool)
            }
            ExprKind::Call(name, args) => {
                if mode == Mode::Spec {
                    self.diags.push(
                        Diag::error("K0208", e.span, format!("call to `{name}` inside a specification"))
                            .with_hint("specifications may only use arithmetic, comparisons, logic and quantifiers for now"),
                    );
                    return None;
                }
                if mode == Mode::Assert && name == "println" {
                    self.err("K0208", e.span, "`println` cannot be used in an assertion");
                    return None;
                }
                if mode == Mode::Assert {
                    if let Some(f) = self.prog.find_fn(name) {
                        if f.params.iter().any(|p| p.ty == TypeRef::Io) {
                            self.err("K0209", e.span, "assertions may only call pure functions");
                        }
                    }
                }
                if name == "println" {
                    if args.len() != 2 {
                        self.err("K0204", e.span, "println expects 2 arguments: (io, value)");
                        return Some(TypeRef::Unit);
                    }
                    if let Some(t) = self.expr(&args[0], mode) {
                        if t != TypeRef::Io {
                            self.diags.push(
                                Diag::error("K0209", args[0].span, "println needs the `Io` capability as its first argument")
                                    .with_hint("take `io: Io` as a parameter and pass it down from `main`"),
                            );
                        }
                    }
                    if let Some(t) = self.expr(&args[1], mode) {
                        if !matches!(self.prog.base(&t), TypeRef::Int | TypeRef::Bool | TypeRef::Str) {
                            self.err("K0202", args[1].span, format!("cannot print a value of type {}", tname(&t)));
                        }
                    }
                    return Some(TypeRef::Unit);
                }
                let f = match self.prog.find_fn(name) {
                    Some(f) => f,
                    None => {
                        self.err("K0201", e.span, format!("unknown function `{name}`"));
                        return None;
                    }
                };
                if f.kind == FnKind::Property || f.name == "main" {
                    self.err("K0202", e.span, format!("`{name}` cannot be called"));
                }
                if f.params.len() != args.len() {
                    self.err("K0204", e.span, format!("`{name}` expects {} arguments, got {}", f.params.len(), args.len()));
                }
                let params = f.params.clone();
                let ret = f.ret.clone();
                for (p, a) in params.iter().zip(args) {
                    if let Some(t) = self.expr(a, mode) {
                        if !self.compatible(&p.ty, &t) {
                            self.err("K0202", a.span, format!("argument `{}`: expected {}, found {}", p.name, tname(&p.ty), tname(&t)));
                        }
                    }
                }
                Some(ret)
            }
        }
    }
}

pub fn definitely_returns(stmts: &[Stmt]) -> bool {
    match stmts.last() {
        Some(Stmt { kind: StmtKind::Return(_), .. }) => true,
        Some(Stmt { kind: StmtKind::If { then_b, else_b, .. }, .. }) => {
            definitely_returns(then_b) && definitely_returns(else_b)
        }
        _ => false,
    }
}
