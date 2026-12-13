//! Type checking and well-formedness rules.

use crate::ast::*;
use crate::diag::{Diag, Span};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Exec,
    /// Contracts, invariants, refinement predicates, spec fn bodies.
    Spec,
    /// `assert`: specification that may also call pure functions modularly.
    Assert,
}

struct Ck<'a> {
    prog: &'a Program,
    fns: HashMap<&'a str, &'a FnDecl>,
    types: HashMap<&'a str, &'a TypeAlias>,
    structs: HashMap<&'a str, &'a StructDecl>,
    enums: HashMap<&'a str, &'a EnumDecl>,
    variants: HashMap<&'a str, (&'a EnumDecl, usize)>,
    rec_groups: HashMap<String, usize>,
    diags: Vec<Diag>,
    scopes: Vec<HashMap<String, (TypeRef, bool)>>,
    result_ty: Option<TypeRef>,
    self_ty: Option<TypeRef>,
    /// `inout` parameters of the function being checked (for `old(p)`)
    inout_params: Vec<String>,
    /// the call being checked sits in a statement position where `&x` is allowed
    inout_ok: bool,
    in_ensures: bool,
    /// the function being checked takes `Io` (and may loop forever)
    io_fn: bool,
}

pub fn check(prog: &Program) -> Vec<Diag> {
    let fns = crate::ast::index_by_name(&prog.fns, |f| f.name.as_str());
    let types = crate::ast::index_by_name(&prog.types, |t| t.name.as_str());
    let structs = crate::ast::index_by_name(&prog.structs, |s| s.name.as_str());
    let enums = crate::ast::index_by_name(&prog.enums, |e| e.name.as_str());
    let variants = crate::ast::index_variants(&prog.enums);
    let rec_groups = crate::ast::recursion_groups(prog);
    let mut ck = Ck {
        prog,
        fns,
        types,
        structs,
        enums,
        variants,
        rec_groups,
        diags: Vec::new(),
        scopes: Vec::new(),
        result_ty: None,
        self_ty: None,
        inout_params: Vec::new(),
        inout_ok: false,
        in_ensures: false,
        io_fn: false,
    };
    ck.run();
    ck.diags
}

const BUILTIN_TYPES: [&str; 4] = ["Int", "Bool", "Io", "Str"];
const BUILTIN_FNS: [&str; 8] = ["println", "len", "array", "to_str", "from_byte", "substr", "push", "old"];

impl<'a> Ck<'a> {
    fn err(&mut self, code: &'static str, span: Span, msg: impl Into<String>) {
        let msg: String = msg.into();
        let mut d = Diag::error(code, span, msg.clone());
        // `alias.name` that the loader could not resolve: missing or not `pub`.
        if msg.starts_with("unknown") {
            if let Some(q) = msg.split('`').nth(1) {
                if let Some((pkg, member)) = q.split_once('.') {
                    if !pkg.contains('/') {
                        d = d.with_hint(format!(
                            "package `{pkg}` has no exported `{member}`; only `pub` declarations are visible to importers"
                        ));
                    }
                }
            }
        }
        self.diags.push(d);
    }

    fn base(&self, t: &TypeRef) -> TypeRef {
        match t {
            TypeRef::Named(n) => match self.types.get(n.as_str()) {
                Some(a) => self.base(&a.base),
                None => t.clone(),
            },
            TypeRef::Array(e) => TypeRef::Array(Box::new(self.base(e))),
            // stage0 treats the narrow capabilities as `Io` (ADR 0029): the
            // Kei type checker tells them apart
            TypeRef::Cap(_) => TypeRef::Io,
            other => other.clone(),
        }
    }

    fn compatible(&self, want: &TypeRef, got: &TypeRef) -> bool {
        if want == got && self.types.is_empty() {
            return true;
        }
        self.base(want) == self.base(got)
    }

    fn run(&mut self) {
        let prog = self.prog;
        // --- type namespace
        let mut seen: HashSet<String> = HashSet::new();
        let mut decls: Vec<(String, Span)> = Vec::new();
        decls.extend(prog.types.iter().map(|t| (t.name.clone(), t.span)));
        decls.extend(prog.structs.iter().map(|t| (t.name.clone(), t.span)));
        decls.extend(prog.enums.iter().map(|t| (t.name.clone(), t.span)));
        for (n, sp) in decls {
            if !seen.insert(n.clone()) || BUILTIN_TYPES.contains(&n.as_str()) {
                self.err("K0205", sp, format!("duplicate type `{n}`"));
            }
        }
        // --- aliases
        for t in &prog.types {
            let base = prog.base(&t.base);
            if !matches!(base, TypeRef::Int | TypeRef::Bool | TypeRef::Str) {
                self.err("K0202", t.span, "refinement types must refine Int, Bool, Str, or another refinement");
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
        // --- structs and enums
        let mut variants: HashSet<String> = HashSet::new();
        for s in &prog.structs {
            let mut fs = HashSet::new();
            for (f, ft) in &s.fields {
                if !fs.insert(f.clone()) {
                    self.err("K0205", s.span, format!("duplicate field `{f}` in `{}`", s.name));
                }
                self.check_value_type(ft, s.span);
            }
        }
        for e in &prog.enums {
            if e.variants.is_empty() {
                self.err("K0202", e.span, format!("enum `{}` needs at least one variant", e.name));
            }
            for v in &e.variants {
                if !variants.insert(v.name.clone()) || self.fns.contains_key(v.name.as_str()) || BUILTIN_FNS.contains(&v.name.as_str()) {
                    self.err("K0205", e.span, format!("variant name `{}` is already used (variant names are global)", v.name));
                }
                for ft in &v.fields {
                    self.check_value_type(ft, e.span);
                }
            }
        }
        self.check_recursive_types();
        // --- functions
        let mut fseen: HashSet<String> = HashSet::new();
        for f in &prog.fns {
            if !fseen.insert(f.name.clone()) || BUILTIN_FNS.contains(&f.name.as_str()) {
                self.err("K0205", f.span, format!("duplicate function `{}`", f.name));
            }
        }
        self.check_spec_recursion();
        for f in &prog.fns {
            self.check_fn(f);
        }
    }

    /// Types usable as data: fields, array elements, parameters.
    fn check_value_type(&mut self, t: &TypeRef, span: Span) {
        match t {
            TypeRef::Io | TypeRef::Cap(_) | TypeRef::Unit => {
                self.err("K0202", span, format!("`{}` cannot be stored in data", type_name(t)))
            }
            TypeRef::Named(n) => {
                if !self.types.contains_key(n.as_str()) && !self.structs.contains_key(n.as_str()) && !self.enums.contains_key(n.as_str()) {
                    self.err("K0201", span, format!("unknown type `{n}`"));
                }
            }
            TypeRef::Array(e) => {
                if matches!(**e, TypeRef::Array(_)) {
                    self.err("K0202", span, "nested arrays are not supported yet; wrap the inner array in a struct");
                }
                self.check_value_type(e, span);
            }
            _ => {}
        }
    }

    fn check_recursive_types(&mut self) {
        fn deps(t: &TypeRef, out: &mut Vec<String>) {
            match t {
                TypeRef::Named(n) => out.push(n.clone()),
                TypeRef::Array(e) => deps(e, out),
                _ => {}
            }
        }
        let prog = self.prog;
        let mut graph: HashMap<String, Vec<String>> = HashMap::new();
        let mut spans = HashMap::new();
        for s in &prog.structs {
            let mut d = Vec::new();
            for (_, ft) in &s.fields {
                deps(ft, &mut d);
            }
            graph.insert(s.name.clone(), d);
            spans.insert(s.name.clone(), s.span);
        }
        for e in &prog.enums {
            let mut d = Vec::new();
            for v in &e.variants {
                for ft in &v.fields {
                    deps(ft, &mut d);
                }
            }
            graph.insert(e.name.clone(), d);
            spans.insert(e.name.clone(), e.span);
        }
        // declaration order (structs, then enums), so diagnostics are deterministic
        let mut order: Vec<String> = Vec::new();
        for n in prog.structs.iter().map(|s| &s.name).chain(prog.enums.iter().map(|e| &e.name)) {
            if !order.contains(n) {
                order.push(n.clone());
            }
        }
        for start in &order {
            let mut stack = vec![start.clone()];
            let mut visited = HashSet::new();
            while let Some(n) = stack.pop() {
                for d in graph.get(&n).cloned().unwrap_or_default() {
                    if &d == start {
                        self.err(
                            "K0212",
                            spans[start.as_str()],
                            format!("type `{start}` is recursive; recursive types are not supported yet"),
                        );
                        stack.clear();
                        break;
                    }
                    if visited.insert(d.clone()) {
                        stack.push(d);
                    }
                }
            }
        }
    }

    fn check_spec_recursion(&mut self) {
        fn calls(e: &Expr, out: &mut Vec<String>) {
            match &e.kind {
                ExprKind::Call(n, args) => {
                    out.push(n.clone());
                    args.iter().for_each(|a| calls(a, out));
                }
                ExprKind::Unary(_, x) | ExprKind::Field(x, _) | ExprKind::Is(x, _) => calls(x, out),
                ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => {
                    calls(a, out);
                    calls(b, out)
                }
                ExprKind::Quant(_, _, a, b, c) => {
                    calls(a, out);
                    calls(b, out);
                    calls(c, out)
                }
                ExprKind::ArrayLit(xs) => xs.iter().for_each(|a| calls(a, out)),
                ExprKind::StructLit(_, fs) => fs.iter().for_each(|(_, a)| calls(a, out)),
                ExprKind::Match(s, arms) => {
                    calls(s, out);
                    arms.iter().for_each(|(_, a)| calls(a, out))
                }
                _ => {}
            }
        }
        let prog = self.prog;
        let mut graph: HashMap<String, Vec<String>> = HashMap::new();
        for f in &prog.fns {
            if let Some(e) = f.expr_body() {
                let mut c = Vec::new();
                calls(e, &mut c);
                graph.insert(f.name.clone(), c);
            }
        }
        for f in &prog.fns {
            if !graph.contains_key(&f.name) {
                continue;
            }
            let mut stack = vec![f.name.clone()];
            let mut visited = HashSet::new();
            while let Some(n) = stack.pop() {
                for d in graph.get(&n).cloned().unwrap_or_default() {
                    if d == f.name && f.kind == FnKind::Spec {
                        self.err(
                            "K0212",
                            f.span,
                            format!("spec fn `{}` is recursive; recursive specifications are not supported yet", f.name),
                        );
                        stack.clear();
                        break;
                    }
                    if graph.contains_key(&d) && visited.insert(d.clone()) {
                        stack.push(d);
                    }
                }
            }
        }
    }

    fn check_fn(&mut self, f: &FnDecl) {
        self.io_fn = f.params.iter().any(|p| p.ty.is_cap());
        let mut scope = HashMap::new();
        for p in &f.params {
            if p.ty.is_cap() {
                if !matches!(f.kind, FnKind::Function | FnKind::Extern) {
                    self.err("K0209", p.span, "properties and spec functions must be pure and cannot take capabilities");
                }
            } else {
                self.check_value_type(&p.ty, p.span);
            }
            if p.inout && (f.kind != FnKind::Function || p.ty.is_cap() || f.name == "main") {
                self.err("K0217", p.span, "only ordinary functions can take `inout` value parameters");
            }
            if scope.insert(p.name.clone(), (p.ty.clone(), p.inout)).is_some() {
                self.err("K0205", p.span, format!("duplicate parameter `{}`", p.name));
            }
        }
        if f.ret != TypeRef::Unit {
            self.check_value_type(&f.ret, f.span);
        }
        if f.name == "main" {
            let ok = f.kind == FnKind::Function
                && f.ret == TypeRef::Unit
                && (f.params.is_empty() || (f.params.len() == 1 && f.params[0].ty.is_cap()))
                && f.requires.is_empty();
            if !ok {
                self.err("K0211", f.span, "`main` must be `fn main()` or `fn main(io: Io)` without contracts");
            }
        }
        if f.kind == FnKind::Spec && (f.ret == TypeRef::Unit || f.expr_body().is_none() || !f.requires.is_empty() || !f.ensures.is_empty())
        {
            self.diags.push(
                Diag::error("K0213", f.span, format!("spec fn `{}` must have a return type and a body of the form `{{ return <expr> }}`, without contracts", f.name))
                    .with_hint("spec fns are definitions used inside contracts, e.g. `spec fn sorted(xs: [Int]) -> Bool { return forall i in 0..len(xs) - 1: xs[i] <= xs[i + 1] }`"),
            );
        }
        self.scopes = vec![scope];
        self.inout_params = f.params.iter().filter(|p| p.inout).map(|p| p.name.clone()).collect();
        for r in &f.requires {
            self.bool_expr(r, Mode::Spec);
        }
        if let Some(d) = &f.decreases {
            self.expect_ty(d, &TypeRef::Int, Mode::Spec);
        } else if f.kind == FnKind::Function && self.rec_groups.contains_key(&f.name) {
            self.diags.push(Diag::error("K0215", f.span, format!("recursive function `{}` needs a `decreases` clause", f.name)).with_hint(
                "add `decreases <Int expression>` after the contracts; it must be non-negative and smaller at every recursive call",
            ));
        }
        if f.ret != TypeRef::Unit {
            self.result_ty = Some(f.ret.clone());
        }
        self.in_ensures = true;
        for e in &f.ensures {
            self.bool_expr(e, Mode::Spec);
        }
        self.in_ensures = false;
        self.result_ty = None;
        self.scopes.push(HashMap::new());
        if f.kind == FnKind::Spec {
            if let Some(e) = f.expr_body() {
                if let Some(t) = self.expr(e, Mode::Spec) {
                    if !self.compatible(&f.ret, &t) {
                        self.err("K0202", e.span, format!("expected {}, found {}", type_name(&f.ret), type_name(&t)));
                    }
                }
            }
        } else if f.kind == FnKind::Extern {
            if !f.name.starts_with("std/") {
                self.diags.push(
                    Diag::error("K0216", f.span, format!("`extern fn {}` is only allowed in the standard library", f.name))
                        .with_hint("extern functions are implemented by the Kei runtime; write the function in Kei instead"),
                );
            }
        } else {
            self.block(&f.body, &f.ret);
            if f.ret != TypeRef::Unit && !definitely_returns(&f.body) {
                self.err("K0206", f.span, format!("function `{}` may reach its end without returning a value", f.name));
            }
        }
        self.scopes.clear();
        self.inout_params.clear();
    }

    /// Check an expression in statement position: a direct call may pass `&x`.
    fn stmt_call(&mut self, e: &Expr) -> Option<TypeRef> {
        self.inout_ok = matches!(e.kind, ExprKind::Call(..));
        let t = self.expr(e, Mode::Exec);
        self.inout_ok = false;
        t
    }

    fn lookup(&self, n: &str) -> Option<(TypeRef, bool)> {
        for s in self.scopes.iter().rev() {
            if let Some(v) = s.get(n) {
                return Some(v.clone());
            }
        }
        None
    }

    fn declare(&mut self, name: &str, t: TypeRef, mutable: bool, span: Span) {
        if self.lookup(name).is_some() {
            self.err("K0205", span, format!("`{name}` shadows an existing binding; choose a new name"));
        }
        self.scopes.last_mut().unwrap().insert(name.to_string(), (t, mutable));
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
                self.err("K0202", e.span, format!("expected Bool, found {}", type_name(&t)));
            }
        }
    }

    fn expect_ty(&mut self, e: &Expr, want: &TypeRef, mode: Mode) {
        if let Some(t) = self.expr(e, mode) {
            if !self.compatible(want, &t) {
                self.err("K0202", e.span, format!("expected {}, found {}", type_name(want), type_name(&t)));
            }
        }
    }

    /// Validate a pattern against an enum; returns binding names and types.
    fn pattern(&mut self, enum_name: &str, pat: &Pattern, span: Span) -> Vec<(String, TypeRef)> {
        match pat {
            Pattern::Wildcard => Vec::new(),
            Pattern::Variant { name, binds } => {
                let e = self.enums[enum_name];
                match e.variants.iter().find(|v| &v.name == name) {
                    None => {
                        self.err("K0201", span, format!("`{name}` is not a variant of `{enum_name}`"));
                        Vec::new()
                    }
                    Some(v) => {
                        if v.fields.len() != binds.len() {
                            self.err(
                                "K0204",
                                span,
                                format!("variant `{name}` has {} fields, pattern binds {}", v.fields.len(), binds.len()),
                            );
                        }
                        binds.iter().cloned().zip(v.fields.iter().cloned()).collect()
                    }
                }
            }
        }
    }

    fn check_exhaustive(&mut self, enum_name: &str, pats: &[&Pattern], span: Span) {
        let e = self.enums[enum_name];
        let mut covered = HashSet::new();
        let mut wildcard = false;
        for p in pats {
            match p {
                Pattern::Wildcard => wildcard = true,
                Pattern::Variant { name, .. } => {
                    if !covered.insert(name.clone()) {
                        self.err("K0214", span, format!("variant `{name}` is matched more than once"));
                    }
                }
            }
        }
        if !wildcard {
            let missing: Vec<String> = e.variants.iter().filter(|v| !covered.contains(&v.name)).map(|v| v.name.clone()).collect();
            if !missing.is_empty() {
                self.diags.push(
                    Diag::error("K0214", span, format!("non-exhaustive match: missing {}", missing.join(", ")))
                        .with_hint("add an arm for each missing variant, or `_ => ...`"),
                );
            }
        }
    }

    fn scrut_enum(&mut self, scrut: &Expr, mode: Mode) -> Option<String> {
        let t = self.expr(scrut, mode)?;
        match self.base(&t) {
            TypeRef::Named(n) if self.enums.contains_key(n.as_str()) => Some(n),
            other => {
                self.err("K0202", scrut.span, format!("can only match on an enum or Bool, found {}", type_name(&other)));
                None
            }
        }
    }

    fn stmt(&mut self, s: &Stmt, ret: &TypeRef) {
        match &s.kind {
            StmtKind::Let { name, mutable, ty, init } => {
                let it = self.stmt_call(init);
                if let Some(t) = ty {
                    self.check_value_type(t, s.span);
                }
                if let Some(it) = &it {
                    if matches!(it, TypeRef::Io | TypeRef::Cap(_) | TypeRef::Unit) {
                        self.err("K0209", s.span, format!("cannot bind a value of type {} to a variable", type_name(it)));
                    }
                    if let Some(t) = ty {
                        if !self.compatible(t, it) {
                            self.err("K0202", init.span, format!("expected {}, found {}", type_name(t), type_name(it)));
                        }
                    }
                }
                let t = ty.clone().or(it).unwrap_or(TypeRef::Int);
                self.declare(name, t, *mutable, s.span);
            }
            StmtKind::Assign { name, value } => {
                if let ExprKind::Call(_, args) = &value.kind {
                    if args.iter().any(|a| matches!(&a.kind, ExprKind::Inout(n) if n == name)) {
                        self.err("K0217", value.span, format!("`{name}` is both passed as `&{name}` and assigned the result"));
                    }
                }
                let vt = self.stmt_call(value);
                if let Some(t) = self.assignable(name, s.span) {
                    if let Some(vt) = vt {
                        if !self.compatible(&t, &vt) {
                            self.err("K0202", value.span, format!("expected {}, found {}", type_name(&t), type_name(&vt)));
                        }
                    }
                }
            }
            StmtKind::AssignIndex { name, index, value } => {
                self.expect_ty(index, &TypeRef::Int, Mode::Exec);
                if let Some(t) = self.assignable(name, s.span) {
                    match self.base(&t) {
                        TypeRef::Array(elem) => self.expect_ty(value, &elem, Mode::Exec),
                        other => self.err("K0202", s.span, format!("`{name}` is {}, not an array", type_name(&other))),
                    }
                }
            }
            StmtKind::AssignField { name, field, value } => {
                if let Some(t) = self.assignable(name, s.span) {
                    match self.field_type(&t, field, s.span) {
                        Some(ft) => self.expect_ty(value, &ft, Mode::Exec),
                        None => {
                            self.expr(value, Mode::Exec);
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
                    Some(d) if is_diverging(d) => {
                        if !self.io_fn {
                            self.diags.push(
                                Diag::error("K0218", d.span, "`decreases *` is only allowed in functions that take a capability (`Io`, `Net`, ...)")
                                    .with_hint("give the loop a measure that shrinks every iteration, or move it into a function that takes a capability"),
                            );
                        }
                    }
                    Some(d) => self.expect_ty(d, &TypeRef::Int, Mode::Spec),
                }
                self.block(body, ret);
            }
            StmtKind::Match { scrut, arms } => {
                if let Some(en) = self.scrut_enum(scrut, Mode::Exec) {
                    let pats: Vec<&Pattern> = arms.iter().map(|a| &a.0).collect();
                    self.check_exhaustive(&en, &pats, s.span);
                    for (pat, body) in arms {
                        let binds = self.pattern(&en, pat, s.span);
                        self.scopes.push(HashMap::new());
                        for (b, t) in binds {
                            self.declare(&b, t, false, s.span);
                        }
                        self.block(body, ret);
                        self.scopes.pop();
                    }
                }
            }
            StmtKind::Return(v) => match (v, ret) {
                (None, TypeRef::Unit) => {}
                (None, _) => self.err("K0202", s.span, format!("expected a return value of type {}", type_name(ret))),
                (Some(e), TypeRef::Unit) => {
                    self.expr(e, Mode::Exec);
                    self.err("K0202", s.span, "function has no return type but returns a value");
                }
                (Some(e), _) => self.expect_ty(e, ret, Mode::Exec),
            },
            StmtKind::Assert(e) => self.bool_expr(e, Mode::Assert),
            StmtKind::Expr(e) => {
                if !matches!(e.kind, ExprKind::Call(..)) {
                    self.err("K0202", e.span, "only calls can be used as statements");
                }
                self.stmt_call(e);
            }
            // the frozen stage0 parser never produces these (ADR 0001)
            StmtKind::Scope { .. } | StmtKind::Cancel(_) => self.err("K0201", s.span, "`scope` needs the Kei front end"),
            StmtKind::Select { .. } => self.err("K0201", s.span, "`select` needs the Kei front end"),
            StmtKind::Reveal(_) => self.err("K0201", s.span, "`reveal` needs the Kei front end"),
        }
    }

    fn assignable(&mut self, name: &str, span: Span) -> Option<TypeRef> {
        match self.lookup(name) {
            None => {
                self.err("K0201", span, format!("unknown variable `{name}`"));
                None
            }
            Some((t, m)) => {
                if !m {
                    self.diags.push(
                        Diag::error("K0203", span, format!("cannot assign to immutable `{name}`"))
                            .with_hint(format!("declare it with `var {name} = ...`")),
                    );
                }
                Some(t)
            }
        }
    }

    fn field_type(&mut self, t: &TypeRef, field: &str, span: Span) -> Option<TypeRef> {
        match self.base(t) {
            TypeRef::Named(n) => match self.structs.get(n.as_str()) {
                Some(s) => match s.fields.iter().find(|(f, _)| f == field) {
                    Some((_, ft)) => Some(ft.clone()),
                    None => {
                        self.err("K0201", span, format!("struct `{n}` has no field `{field}`"));
                        None
                    }
                },
                None => {
                    self.err("K0202", span, format!("`{n}` is not a struct"));
                    None
                }
            },
            other => {
                self.err("K0202", span, format!("cannot access field `{field}` of {}", type_name(&other)));
                None
            }
        }
    }

    fn expr(&mut self, e: &Expr, mode: Mode) -> Option<TypeRef> {
        match &e.kind {
            ExprKind::Spawn(..) | ExprKind::Await(..) | ExprKind::Channel(..) | ExprKind::Send(..) | ExprKind::Recv(..) => {
                self.err("K0201", e.span, "tasks and channels need the Kei front end");
                None
            }
            ExprKind::Int(_) => Some(TypeRef::Int),
            ExprKind::Float(_) => {
                self.err("K0201", e.span, "F64 needs the Kei front end");
                None
            }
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
                        if t.is_cap() && mode != Mode::Exec {
                            self.err("K0209", e.span, "capabilities cannot appear in specifications");
                        }
                        Some(t)
                    }
                    None => {
                        if self.variants.contains_key(n.as_str()) {
                            // nullary constructor written without parentheses
                            return self.expr(&Expr { kind: ExprKind::Call(n.clone(), vec![]), span: e.span }, mode);
                        }
                        self.err("K0201", e.span, format!("unknown variable `{n}`"));
                        None
                    }
                }
            }
            ExprKind::Unary(op, x) => {
                let want = if *op == UnOp::Neg { TypeRef::Int } else { TypeRef::Bool };
                self.expect_ty(x, &want, mode);
                Some(want)
            }
            ExprKind::Binary(op, a, b) => {
                if *op == BinOp::Implies && mode == Mode::Exec {
                    self.err("K0207", e.span, "`==>` is only allowed in specifications");
                }
                let ta = self.expr(a, mode);
                let tb = self.expr(b, mode);
                // `+` on strings is concatenation
                if *op == BinOp::Add {
                    if let (Some(x), Some(y)) = (&ta, &tb) {
                        if self.base(x) == TypeRef::Str || self.base(y) == TypeRef::Str {
                            for (t, sub) in [(x, a), (y, b)] {
                                if self.base(t) != TypeRef::Str {
                                    self.diags.push(
                                        Diag::error("K0202", sub.span, format!("cannot concatenate Str with {}", type_name(t)))
                                            .with_hint("convert numbers with `to_str(n)`"),
                                    );
                                }
                            }
                            return Some(TypeRef::Str);
                        }
                    }
                }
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
                                self.err("K0202", x.span, format!("expected {}, found {}", type_name(&w), type_name(t)));
                            }
                        }
                    }
                    None => {
                        if !self.compatible(&ta, &tb) || !matches!(self.base(&ta), TypeRef::Int | TypeRef::Bool | TypeRef::Str) {
                            self.diags.push(
                                Diag::error("K0202", e.span, format!("cannot compare {} with {}", type_name(&ta), type_name(&tb)))
                                    .with_hint(
                                        "`==` works on Int, Bool and Str; compare arrays element-wise with `forall`, enums with `is`",
                                    ),
                            );
                        }
                    }
                }
                Some(out)
            }
            ExprKind::Quant(_, v, lo, hi, body) => {
                if mode == Mode::Exec {
                    self.err("K0207", e.span, "quantifiers are only allowed in specifications");
                }
                self.expect_ty(lo, &TypeRef::Int, mode);
                self.expect_ty(hi, &TypeRef::Int, mode);
                let mut sc = HashMap::new();
                sc.insert(v.clone(), (TypeRef::Int, false));
                self.scopes.push(sc);
                self.bool_expr(body, mode);
                self.scopes.pop();
                Some(TypeRef::Bool)
            }
            ExprKind::ArrayLit(elems) => {
                if elems.is_empty() {
                    self.diags.push(
                        Diag::error("K0202", e.span, "empty array literal has no element type")
                            .with_hint("write the type where it is used, e.g. `var xs: [Int] = []`, or use `array(0, 0)`"),
                    );
                    return None;
                }
                let t0 = self.expr(&elems[0], mode)?;
                for x in &elems[1..] {
                    self.expect_ty(x, &t0, mode);
                }
                let t = TypeRef::Array(Box::new(t0.clone()));
                self.check_value_type(&t, e.span);
                Some(t)
            }
            ExprKind::Index(a, i) => {
                let ta = self.expr(a, mode);
                self.expect_ty(i, &TypeRef::Int, mode);
                match ta.map(|t| self.base(&t)) {
                    Some(TypeRef::Array(elem)) => Some(*elem),
                    Some(TypeRef::Str) => Some(TypeRef::Int), // the byte at i
                    Some(other) => {
                        self.err("K0202", a.span, format!("cannot index into {}", type_name(&other)));
                        None
                    }
                    None => None,
                }
            }
            ExprKind::Field(x, f) => {
                let t = self.expr(x, mode)?;
                self.field_type(&t, f, e.span)
            }
            ExprKind::StructLit(name, fields) => {
                let s = match self.structs.get(name.as_str()) {
                    Some(&s) => s,
                    None => {
                        self.err("K0201", e.span, format!("unknown struct `{name}`"));
                        return None;
                    }
                };
                let mut given: HashSet<&str> = HashSet::with_capacity(fields.len());
                for (f, v) in fields {
                    match s.fields.iter().find(|(n, _)| n == f) {
                        Some((_, ft)) => self.expect_ty(v, ft, mode),
                        None => self.err("K0201", v.span, format!("struct `{name}` has no field `{f}`")),
                    }
                    if !given.insert(f.as_str()) {
                        self.err("K0205", v.span, format!("field `{f}` given twice"));
                    }
                }
                for (f, _) in &s.fields {
                    if !given.contains(f.as_str()) {
                        self.err("K0204", e.span, format!("missing field `{f}` in `{name}` literal"));
                    }
                }
                Some(TypeRef::Named(name.clone()))
            }
            ExprKind::Is(x, v) => {
                if let Some(en) = self.scrut_enum(x, mode) {
                    let ok = self.enums[en.as_str()].variants.iter().any(|vv| &vv.name == v);
                    if !ok {
                        self.err("K0201", e.span, format!("`{v}` is not a variant of `{en}`"));
                    }
                }
                Some(TypeRef::Bool)
            }
            ExprKind::Match(scrut, arms) => {
                let en = self.scrut_enum(scrut, mode)?;
                let pats: Vec<&Pattern> = arms.iter().map(|a| &a.0).collect();
                self.check_exhaustive(&en, &pats, e.span);
                let mut out: Option<TypeRef> = None;
                for (pat, body) in arms {
                    let binds = self.pattern(&en, pat, e.span);
                    self.scopes.push(HashMap::new());
                    for (b, t) in binds {
                        self.declare(&b, t, false, e.span);
                    }
                    let t = self.expr(body, mode);
                    self.scopes.pop();
                    if let Some(t) = t {
                        match &out {
                            None => out = Some(t),
                            Some(o) => {
                                if !self.compatible(o, &t) {
                                    self.err(
                                        "K0202",
                                        body.span,
                                        format!("match arms have different types: {} and {}", type_name(o), type_name(&t)),
                                    );
                                }
                            }
                        }
                    }
                }
                out
            }
            ExprKind::Call(name, args) => self.call(e, name, args, mode),
            ExprKind::Inout(n) => {
                self.err("K0217", e.span, format!("`&{n}` can only be passed to an `inout` parameter"));
                None
            }
        }
    }

    fn call(&mut self, e: &Expr, name: &str, args: &[Expr], mode: Mode) -> Option<TypeRef> {
        // `&x` is only valid as a direct argument of a call in statement position
        let inout_ok = std::mem::replace(&mut self.inout_ok, false);
        match name {
            "old" => {
                let p = match args {
                    [Expr { kind: ExprKind::Var(p), .. }] if self.inout_params.contains(p) => p.clone(),
                    _ => {
                        self.err("K0217", e.span, "`old(p)` takes the name of an `inout` parameter");
                        return None;
                    }
                };
                if !self.in_ensures {
                    self.err("K0207", e.span, "`old(p)` can only be used in `ensures`");
                }
                return self.lookup(&p).map(|x| x.0);
            }
            "println" => {
                if mode != Mode::Exec {
                    self.err("K0208", e.span, "`println` cannot be used in specifications");
                    return None;
                }
                if args.len() != 2 {
                    self.err("K0204", e.span, "println expects 2 arguments: (io, value)");
                    return Some(TypeRef::Unit);
                }
                if let Some(t) = self.expr(&args[0], mode) {
                    if !t.is_cap() {
                        self.diags.push(
                            Diag::error("K0209", args[0].span, "println needs the `Io` capability as its first argument")
                                .with_hint("take `io: Io` as a parameter and pass it down from `main`"),
                        );
                    }
                }
                if let Some(t) = self.expr(&args[1], mode) {
                    let b = self.base(&t);
                    let ok = matches!(b, TypeRef::Int | TypeRef::Bool | TypeRef::Str)
                        || b == TypeRef::Array(Box::new(TypeRef::Int))
                        || b == TypeRef::Array(Box::new(TypeRef::Bool));
                    if !ok {
                        self.err("K0202", args[1].span, format!("cannot print a value of type {}", type_name(&t)));
                    }
                }
                return Some(TypeRef::Unit);
            }
            "len" => {
                if args.len() != 1 {
                    self.err("K0204", e.span, "len expects 1 argument");
                    return Some(TypeRef::Int);
                }
                if let Some(t) = self.expr(&args[0], mode) {
                    if !matches!(self.base(&t), TypeRef::Array(_) | TypeRef::Str) {
                        self.err("K0202", args[0].span, format!("len expects an array or a Str, found {}", type_name(&t)));
                    }
                }
                return Some(TypeRef::Int);
            }
            "push" => {
                if args.len() != 2 {
                    self.err("K0204", e.span, "push expects 2 arguments: (array, element)");
                    return None;
                }
                let at = self.expr(&args[0], mode)?;
                match self.base(&at) {
                    TypeRef::Array(elem) => {
                        self.expect_ty(&args[1], &elem, mode);
                        return Some(at);
                    }
                    other => {
                        self.err("K0202", args[0].span, format!("push expects an array, found {}", type_name(&other)));
                        return None;
                    }
                }
            }
            "to_str" | "from_byte" | "substr" => {
                let params: &[TypeRef] = match name {
                    "substr" => &[TypeRef::Str, TypeRef::Int, TypeRef::Int],
                    _ => &[TypeRef::Int],
                };
                if args.len() != params.len() {
                    self.err("K0204", e.span, format!("`{name}` expects {} argument(s)", params.len()));
                    return Some(TypeRef::Str);
                }
                for (a, p) in args.iter().zip(params) {
                    self.expect_ty(a, p, mode);
                }
                return Some(TypeRef::Str);
            }
            "array" => {
                if args.len() != 2 {
                    self.err("K0204", e.span, "array expects 2 arguments: (length, initial value)");
                    return None;
                }
                self.expect_ty(&args[0], &TypeRef::Int, mode);
                let t = self.expr(&args[1], mode)?;
                let at = TypeRef::Array(Box::new(t));
                self.check_value_type(&at, e.span);
                return Some(at);
            }
            _ => {}
        }
        if let Some(&(en, vi)) = self.variants.get(name) {
            let v = &en.variants[vi];
            let ename = en.name.clone();
            if v.fields.len() != args.len() {
                self.err("K0204", e.span, format!("`{name}` expects {} arguments, got {}", v.fields.len(), args.len()));
            }
            for (ft, a) in v.fields.iter().zip(args) {
                self.expect_ty(a, ft, mode);
            }
            return Some(TypeRef::Named(ename));
        }
        let f = match self.fns.get(name) {
            Some(&f) => f,
            None => {
                self.err("K0201", e.span, format!("unknown function `{name}`"));
                return None;
            }
        };
        if f.kind == FnKind::Property || f.name == "main" {
            self.err("K0202", e.span, format!("`{name}` cannot be called"));
        }
        let pure = !f.params.iter().any(|p| p.ty.is_cap());
        match mode {
            Mode::Exec => {
                if f.kind == FnKind::Spec {
                    self.err("K0208", e.span, format!("spec fn `{name}` can only be used in specifications"));
                }
            }
            Mode::Spec => {
                if (f.kind == FnKind::Extern && !pure) || (f.kind == FnKind::Function && (f.expr_body().is_none() || !pure)) {
                    self.diags.push(
                        Diag::error("K0208", e.span, format!("`{name}` cannot be used in a specification"))
                            .with_hint("only `spec fn`s and pure functions whose body is `{ return <expr> }` can appear in contracts"),
                    );
                }
            }
            Mode::Assert => {
                if !pure {
                    self.err("K0209", e.span, "assertions may only call pure functions");
                }
            }
        }
        if f.params.len() != args.len() {
            self.err("K0204", e.span, format!("`{name}` expects {} arguments, got {}", f.params.len(), args.len()));
        }
        let has_inout = f.params.iter().any(|p| p.inout);
        if has_inout && mode != Mode::Exec {
            self.err("K0208", e.span, format!("`{name}` changes its `inout` arguments and cannot be used in a specification"));
        }
        for (i, (p, a)) in f.params.iter().zip(args).enumerate() {
            if let ExprKind::Inout(n) = &a.kind {
                if !p.inout {
                    self.err("K0217", a.span, format!("parameter `{}` of `{name}` is not `inout`; pass `{n}` without `&`", p.name));
                    continue;
                }
                if !inout_ok {
                    self.diags.push(
                        Diag::error("K0217", a.span, format!("a call that passes `&{n}` must be a statement of its own"))
                            .with_hint(format!("write `{name}(&{n}, ...)` or `let r = {name}(&{n}, ...)` on its own line")),
                    );
                }
                match self.lookup(n) {
                    None => self.err("K0201", a.span, format!("unknown variable `{n}`")),
                    Some((t, m)) => {
                        if !m {
                            self.diags.push(
                                Diag::error("K0203", a.span, format!("cannot pass immutable `{n}` as `&{n}`"))
                                    .with_hint(format!("declare it with `var {n} = ...`")),
                            );
                        }
                        if t != p.ty {
                            self.err(
                                "K0202",
                                a.span,
                                format!("argument `{}`: expected {}, found {}", p.name, type_name(&p.ty), type_name(&t)),
                            );
                        }
                    }
                }
                // no other argument may observe the variable while it is being changed
                for (j, b) in args.iter().enumerate() {
                    if j != i && mentions(b, n) {
                        self.err(
                            "K0217",
                            b.span,
                            format!("`{n}` is passed as `&{n}` and cannot appear in another argument of the same call"),
                        );
                    }
                }
                continue;
            }
            if p.inout {
                self.diags.push(
                    Diag::error("K0217", a.span, format!("parameter `{}` of `{name}` is `inout`", p.name))
                        .with_hint("pass a mutable variable as `&name`"),
                );
            }
            if let Some(t) = self.expr(a, mode) {
                if !self.compatible(&p.ty, &t) {
                    self.err("K0202", a.span, format!("argument `{}`: expected {}, found {}", p.name, type_name(&p.ty), type_name(&t)));
                }
            }
        }
        Some(f.ret.clone())
    }
}

/// Does the expression read variable `n`?
fn mentions(e: &Expr, n: &str) -> bool {
    match &e.kind {
        ExprKind::Var(v) | ExprKind::Inout(v) => v == n,
        ExprKind::Unary(_, x) | ExprKind::Field(x, _) | ExprKind::Is(x, _) => mentions(x, n),
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => mentions(a, n) || mentions(b, n),
        ExprKind::Quant(_, _, a, b, c) => mentions(a, n) || mentions(b, n) || mentions(c, n),
        ExprKind::ArrayLit(xs) | ExprKind::Call(_, xs) => xs.iter().any(|x| mentions(x, n)),
        ExprKind::StructLit(_, fs) => fs.iter().any(|(_, x)| mentions(x, n)),
        ExprKind::Match(s, arms) => mentions(s, n) || arms.iter().any(|(_, x)| mentions(x, n)),
        _ => false,
    }
}

pub fn definitely_returns(stmts: &[Stmt]) -> bool {
    match stmts.last() {
        Some(Stmt { kind: StmtKind::Return(_), .. }) => true,
        Some(Stmt { kind: StmtKind::If { then_b, else_b, .. }, .. }) => definitely_returns(then_b) && definitely_returns(else_b),
        Some(Stmt { kind: StmtKind::Match { arms, .. }, .. }) => !arms.is_empty() && arms.iter().all(|(_, b)| definitely_returns(b)),
        _ => false,
    }
}
