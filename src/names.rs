//! Renaming of global names (functions, types, variants) throughout a program.
//! Used by the package loader to qualify names, and by the C backend to make
//! qualified names into C identifiers.

use crate::ast::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// function name (declaration or call)
    Fn,
    /// type name (alias, struct, enum)
    Type,
    /// enum variant (declaration, constructor, pattern, `is`)
    Variant,
    /// call target that may be a function or a variant constructor
    Callee,
    /// bare identifier that may be a nullary variant
    Var,
}

pub fn map_program(p: &Program, f: &dyn Fn(Kind, &str) -> String) -> Program {
    let ty = |t: &TypeRef| map_type(t, f);
    Program {
        imports: p.imports.clone(),
        types: p
            .types
            .iter()
            .map(|t| TypeAlias {
                public: t.public,
                name: f(Kind::Type, &t.name),
                base: ty(&t.base),
                pred: map_expr(&t.pred, f),
                span: t.span,
            })
            .collect(),
        structs: p
            .structs
            .iter()
            .map(|s| StructDecl {
                public: s.public,
                name: f(Kind::Type, &s.name),
                fields: s.fields.iter().map(|(n, t)| (n.clone(), ty(t))).collect(),
                span: s.span,
            })
            .collect(),
        enums: p
            .enums
            .iter()
            .map(|e| EnumDecl {
                public: e.public,
                name: f(Kind::Type, &e.name),
                variants: e
                    .variants
                    .iter()
                    .map(|v| Variant { name: f(Kind::Variant, &v.name), fields: v.fields.iter().map(ty).collect() })
                    .collect(),
                span: e.span,
            })
            .collect(),
        fns: p
            .fns
            .iter()
            .map(|d| FnDecl {
                public: d.public,
                name: f(Kind::Fn, &d.name),
                kind: d.kind,
                params: d.params.iter().map(|x| Param { name: x.name.clone(), ty: ty(&x.ty), inout: x.inout, span: x.span }).collect(),
                ret: ty(&d.ret),
                requires: d.requires.iter().map(|e| map_expr(e, f)).collect(),
                ensures: d.ensures.iter().map(|e| map_expr(e, f)).collect(),
                decreases: d.decreases.as_ref().map(|e| map_expr(e, f)),
                body: map_stmts(&d.body, f),
                span: d.span,
                opaque: d.opaque,
                declassifies: d.declassifies.clone(),
            })
            .collect(),
        protocols: p
            .protocols
            .iter()
            .map(|pr| Protocol {
                name: pr.name.clone(),
                state: f(Kind::Type, &pr.state),
                init: f(Kind::Fn, &pr.init),
                actions: pr
                    .actions
                    .iter()
                    .map(|a| ProtoAction {
                        label: a.label.clone(),
                        func: f(Kind::Fn, &a.func),
                        params: a
                            .params
                            .iter()
                            .map(|q| ProtoParam {
                                name: q.name.clone(),
                                range: q.range.as_ref().map(|(lo, hi)| (f(Kind::Fn, lo), f(Kind::Fn, hi))),
                            })
                            .collect(),
                    })
                    .collect(),
                invariants: pr.invariants.iter().map(|i| ProtoInvariant { label: i.label.clone(), func: f(Kind::Fn, &i.func) }).collect(),
                span: pr.span,
            })
            .collect(),
        actors: p
            .actors
            .iter()
            .map(|a| Actor {
                name: a.name.clone(),
                protocol: a.protocol.clone(),
                state: f(Kind::Type, &a.state),
                init: f(Kind::Fn, &a.init),
                view: f(Kind::Fn, &a.view),
                actions: a.actions.iter().map(|x| ActorAction { label: x.label.clone(), func: f(Kind::Fn, &x.func) }).collect(),
                invariants: a.invariants.iter().map(|i| ProtoInvariant { label: i.label.clone(), func: f(Kind::Fn, &i.func) }).collect(),
                span: a.span,
            })
            .collect(),
    }
}

pub fn map_type(t: &TypeRef, f: &dyn Fn(Kind, &str) -> String) -> TypeRef {
    match t {
        TypeRef::Named(n) => TypeRef::Named(f(Kind::Type, n)),
        TypeRef::Array(e) => TypeRef::Array(Box::new(map_type(e, f))),
        TypeRef::Chan(end, e) => TypeRef::Chan(*end, Box::new(map_type(e, f))),
        other => other.clone(),
    }
}

fn map_pat(p: &Pattern, f: &dyn Fn(Kind, &str) -> String) -> Pattern {
    match p {
        Pattern::Wildcard => Pattern::Wildcard,
        Pattern::Variant { name, binds } => Pattern::Variant { name: f(Kind::Variant, name), binds: binds.clone() },
    }
}

pub fn map_expr(e: &Expr, f: &dyn Fn(Kind, &str) -> String) -> Expr {
    let b = |x: &Expr| Box::new(map_expr(x, f));
    let kind = match &e.kind {
        ExprKind::Var(n) => ExprKind::Var(f(Kind::Var, n)),
        ExprKind::Unary(op, x) => ExprKind::Unary(*op, b(x)),
        ExprKind::Binary(op, x, y) => ExprKind::Binary(*op, b(x), b(y)),
        ExprKind::Call(n, args) => ExprKind::Call(f(Kind::Callee, n), args.iter().map(|a| map_expr(a, f)).collect()),
        ExprKind::Quant(q, v, lo, hi, body) => ExprKind::Quant(*q, v.clone(), b(lo), b(hi), b(body)),
        ExprKind::ArrayLit(xs) => ExprKind::ArrayLit(xs.iter().map(|a| map_expr(a, f)).collect()),
        ExprKind::Index(x, i) => ExprKind::Index(b(x), b(i)),
        ExprKind::Field(x, n) => ExprKind::Field(b(x), n.clone()),
        ExprKind::StructLit(n, fs) => ExprKind::StructLit(f(Kind::Type, n), fs.iter().map(|(k, v)| (k.clone(), map_expr(v, f))).collect()),
        ExprKind::Is(x, v) => ExprKind::Is(b(x), f(Kind::Variant, v)),
        ExprKind::Inout(n) => ExprKind::Inout(f(Kind::Var, n)),
        ExprKind::Match(s, arms) => ExprKind::Match(b(s), arms.iter().map(|(p, x)| (map_pat(p, f), map_expr(x, f))).collect()),
        ExprKind::Spawn(sc, call) => ExprKind::Spawn(f(Kind::Var, sc), b(call)),
        ExprKind::Await(t, opt) => ExprKind::Await(f(Kind::Var, t), opt.as_ref().map(|o| f(Kind::Type, o))),
        ExprKind::Channel(sc, n) => ExprKind::Channel(f(Kind::Var, sc), b(n)),
        ExprKind::Send(c, v) => ExprKind::Send(f(Kind::Var, c), b(v)),
        ExprKind::Recv(c, opt) => ExprKind::Recv(f(Kind::Var, c), f(Kind::Type, opt)),
        other => other.clone(),
    };
    Expr { kind, span: e.span }
}

pub fn map_stmts(ss: &[Stmt], f: &dyn Fn(Kind, &str) -> String) -> Vec<Stmt> {
    ss.iter()
        .map(|s| {
            let kind = match &s.kind {
                StmtKind::Let { name, mutable, ty, init } => StmtKind::Let {
                    name: name.clone(),
                    mutable: *mutable,
                    ty: ty.as_ref().map(|t| map_type(t, f)),
                    init: map_expr(init, f),
                },
                StmtKind::Assign { name, value } => StmtKind::Assign { name: name.clone(), value: map_expr(value, f) },
                StmtKind::AssignIndex { name, index, value } => {
                    StmtKind::AssignIndex { name: name.clone(), index: map_expr(index, f), value: map_expr(value, f) }
                }
                StmtKind::AssignField { name, field, value } => {
                    StmtKind::AssignField { name: name.clone(), field: field.clone(), value: map_expr(value, f) }
                }
                StmtKind::If { cond, then_b, else_b } => {
                    StmtKind::If { cond: map_expr(cond, f), then_b: map_stmts(then_b, f), else_b: map_stmts(else_b, f) }
                }
                StmtKind::While { cond, invariants, decreases, body } => StmtKind::While {
                    cond: map_expr(cond, f),
                    invariants: invariants.iter().map(|e| map_expr(e, f)).collect(),
                    decreases: decreases.as_ref().map(|e| map_expr(e, f)),
                    body: map_stmts(body, f),
                },
                StmtKind::Match { scrut, arms } => StmtKind::Match {
                    scrut: map_expr(scrut, f),
                    arms: arms.iter().map(|(p, b)| (map_pat(p, f), map_stmts(b, f))).collect(),
                },
                StmtKind::Return(v) => StmtKind::Return(v.as_ref().map(|e| map_expr(e, f))),
                StmtKind::Assert(e) => StmtKind::Assert(map_expr(e, f)),
                StmtKind::Expr(e) => StmtKind::Expr(map_expr(e, f)),
                StmtKind::Scope { name, body } => StmtKind::Scope { name: f(Kind::Var, name), body: map_stmts(body, f) },
                StmtKind::Cancel(sc) => StmtKind::Cancel(f(Kind::Var, sc)),
                StmtKind::Select { arms, after } => StmtKind::Select {
                    arms: arms.iter().map(|(h, b)| (map_stmts(std::slice::from_ref(h), f).remove(0), map_stmts(b, f))).collect(),
                    after: after.as_ref().map(|a| After {
                        clock: map_expr(&a.clock, f),
                        ms: map_expr(&a.ms, f),
                        body: map_stmts(&a.body, f),
                    }),
                },
                StmtKind::Reveal(n) => StmtKind::Reveal(f(Kind::Fn, n)),
            };
            Stmt { kind, span: s.span }
        })
        .collect()
}

pub fn rename_program(p: &mut Program, f: &mut dyn FnMut(Kind, &mut String)) {
    for t in &mut p.types {
        f(Kind::Type, &mut t.name);
        rename_type(&mut t.base, f);
        rename_expr(&mut t.pred, f);
    }
    for s in &mut p.structs {
        f(Kind::Type, &mut s.name);
        for (_, t) in &mut s.fields {
            rename_type(t, f);
        }
    }
    for e in &mut p.enums {
        f(Kind::Type, &mut e.name);
        for v in &mut e.variants {
            f(Kind::Variant, &mut v.name);
            for t in &mut v.fields {
                rename_type(t, f);
            }
        }
    }
    for d in &mut p.fns {
        f(Kind::Fn, &mut d.name);
        for x in &mut d.params {
            rename_type(&mut x.ty, f);
        }
        rename_type(&mut d.ret, f);
        for e in &mut d.requires {
            rename_expr(e, f);
        }
        for e in &mut d.ensures {
            rename_expr(e, f);
        }
        if let Some(e) = &mut d.decreases {
            rename_expr(e, f);
        }
        rename_stmts(&mut d.body, f);
    }
}

fn rename_type(t: &mut TypeRef, f: &mut dyn FnMut(Kind, &mut String)) {
    match t {
        TypeRef::Named(n) => f(Kind::Type, n),
        TypeRef::Array(e) | TypeRef::Chan(_, e) => rename_type(e, f),
        _ => {}
    }
}

fn rename_pat(p: &mut Pattern, f: &mut dyn FnMut(Kind, &mut String)) {
    if let Pattern::Variant { name, .. } = p {
        f(Kind::Variant, name);
    }
}

fn rename_expr(e: &mut Expr, f: &mut dyn FnMut(Kind, &mut String)) {
    match &mut e.kind {
        ExprKind::Var(n) => f(Kind::Var, n),
        ExprKind::Unary(_, x) => rename_expr(x, f),
        ExprKind::Binary(_, x, y) => {
            rename_expr(x, f);
            rename_expr(y, f);
        }
        ExprKind::Call(n, args) => {
            f(Kind::Callee, n);
            for a in args {
                rename_expr(a, f);
            }
        }
        ExprKind::Quant(_, _, lo, hi, body) => {
            rename_expr(lo, f);
            rename_expr(hi, f);
            rename_expr(body, f);
        }
        ExprKind::ArrayLit(xs) => {
            for a in xs {
                rename_expr(a, f);
            }
        }
        ExprKind::Index(x, i) => {
            rename_expr(x, f);
            rename_expr(i, f);
        }
        ExprKind::Field(x, _) => rename_expr(x, f),
        ExprKind::StructLit(n, fs) => {
            f(Kind::Type, n);
            for (_, v) in fs {
                rename_expr(v, f);
            }
        }
        ExprKind::Is(x, v) => {
            rename_expr(x, f);
            f(Kind::Variant, v);
        }
        ExprKind::Inout(n) => f(Kind::Var, n),
        ExprKind::Match(s, arms) => {
            rename_expr(s, f);
            for (p, x) in arms {
                rename_pat(p, f);
                rename_expr(x, f);
            }
        }
        ExprKind::Spawn(sc, call) => {
            f(Kind::Var, sc);
            rename_expr(call, f);
        }
        ExprKind::Await(t, opt) => {
            f(Kind::Var, t);
            if let Some(o) = opt {
                f(Kind::Type, o);
            }
        }
        ExprKind::Channel(v, x) | ExprKind::Send(v, x) => {
            f(Kind::Var, v);
            rename_expr(x, f);
        }
        ExprKind::Recv(c, opt) => {
            f(Kind::Var, c);
            f(Kind::Type, opt);
        }
        ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::Str(_) => {}
    }
}

fn rename_stmts(ss: &mut [Stmt], f: &mut dyn FnMut(Kind, &mut String)) {
    for s in ss {
        match &mut s.kind {
            StmtKind::Let { ty, init, .. } => {
                if let Some(t) = ty {
                    rename_type(t, f);
                }
                rename_expr(init, f);
            }
            StmtKind::Assign { value, .. } | StmtKind::AssignField { value, .. } => rename_expr(value, f),
            StmtKind::AssignIndex { index, value, .. } => {
                rename_expr(index, f);
                rename_expr(value, f);
            }
            StmtKind::If { cond, then_b, else_b } => {
                rename_expr(cond, f);
                rename_stmts(then_b, f);
                rename_stmts(else_b, f);
            }
            StmtKind::While { cond, invariants, decreases, body } => {
                rename_expr(cond, f);
                for e in invariants {
                    rename_expr(e, f);
                }
                if let Some(e) = decreases {
                    rename_expr(e, f);
                }
                rename_stmts(body, f);
            }
            StmtKind::Match { scrut, arms } => {
                rename_expr(scrut, f);
                for (p, b) in arms {
                    rename_pat(p, f);
                    rename_stmts(b, f);
                }
            }
            StmtKind::Return(Some(e)) | StmtKind::Assert(e) | StmtKind::Expr(e) => rename_expr(e, f),
            StmtKind::Return(None) => {}
            StmtKind::Scope { name, body } => {
                f(Kind::Var, name);
                rename_stmts(body, f);
            }
            StmtKind::Cancel(sc) => f(Kind::Var, sc),
            StmtKind::Select { arms, after } => {
                for (h, b) in arms {
                    rename_stmts(std::slice::from_mut(h), f);
                    rename_stmts(b, f);
                }
                if let Some(a) = after {
                    rename_expr(&mut a.clock, f);
                    rename_expr(&mut a.ms, f);
                    rename_stmts(&mut a.body, f);
                }
            }
            StmtKind::Reveal(n) => f(Kind::Fn, n),
        }
    }
}

/// Turn a (possibly package-qualified) name into a C identifier fragment.
pub fn c_ident(s: &str) -> String {
    if s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return s.to_string();
    }
    use std::fmt::Write;
    let mut o = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            o.push(ch);
        } else {
            let _ = write!(o, "_x{:x}_", ch as u32);
        }
    }
    o
}

/// The Kei name of a C identifier made by `c_ident` (for messages that come
/// back from compiled code).
pub fn kei_ident(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("_x") {
        o.push_str(&rest[..i]);
        let tail = &rest[i + 2..];
        let decoded = tail.find('_').and_then(|j| u32::from_str_radix(&tail[..j], 16).ok().filter(|_| j > 0).map(|c| (c, j)));
        match decoded.and_then(|(c, j)| char::from_u32(c).map(|ch| (ch, j))) {
            Some((ch, j)) => {
                o.push(ch);
                rest = &tail[j + 1..];
            }
            None => {
                o.push_str("_x");
                rest = tail;
            }
        }
    }
    o.push_str(rest);
    o
}

/// In-place version of `c_ident`: no allocation when `s` is already a valid C identifier.
pub fn c_ident_in_place(s: &mut String) {
    if s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return;
    }
    *s = c_ident(s);
}
