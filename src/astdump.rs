//! Canonical text form of a parsed (and desugared) program, for comparing
//! parsers (`kei ast FILE`). The self-hosted parser in compiler/parse prints
//! the same format.
//!
//! Declarations come grouped as the parser stores them: imports, types,
//! structs, enums, functions. Every node carries its position as `@line:col`.

use crate::ast::*;
use crate::diag::Span;
use crate::lexer::quote;

fn at(s: Span) -> String {
    format!("@{}:{}", s.line, s.col)
}

fn list(head: &str, items: Vec<String>) -> String {
    let mut o = format!("({head}");
    for i in items {
        o.push(' ');
        o.push_str(&i);
    }
    o.push(')');
    o
}

pub fn ty(t: &TypeRef) -> String {
    match t {
        TypeRef::Int => "Int".into(),
        TypeRef::F64 => "F64".into(),
        TypeRef::Bool => "Bool".into(),
        TypeRef::Io => "Io".into(),
        TypeRef::Cap(c) => c.clone(),
        TypeRef::Str => "Str".into(),
        TypeRef::Unit => "()".into(),
        TypeRef::Named(n) => n.clone(),
        TypeRef::Array(e) => format!("[{}]", ty(e)),
        TypeRef::Chan(end, e) => format!("{}<{}>", crate::ast::chan_head(*end), ty(e)),
    }
}

fn binop(op: BinOp) -> &'static str {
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

fn pat(p: &Pattern) -> String {
    match p {
        Pattern::Wildcard => "_".into(),
        Pattern::Variant { name, binds } => list(name, binds.clone()),
    }
}

pub fn expr(e: &Expr) -> String {
    let a = at(e.span);
    match &e.kind {
        ExprKind::Int(v) => format!("(int {v} {a})"),
        ExprKind::Float(v) => format!("(float {} {a})", quote(&float_lit(*v))),
        ExprKind::Bool(b) => format!("(bool {b} {a})"),
        ExprKind::Str(s) => format!("(str {} {a})", quote(s)),
        ExprKind::Var(n) => format!("(var {n} {a})"),
        ExprKind::Unary(UnOp::Neg, x) => format!("(neg {} {a})", expr(x)),
        ExprKind::Unary(UnOp::Not, x) => format!("(not {} {a})", expr(x)),
        ExprKind::Binary(op, x, y) => format!("(bin {} {} {} {a})", binop(*op), expr(x), expr(y)),
        ExprKind::Call(n, args) => {
            let mut v = vec![n.clone()];
            v.extend(args.iter().map(expr));
            v.push(a);
            list("call", v)
        }
        ExprKind::Quant(q, v, lo, hi, body) => {
            let k = if *q == Quant::Forall { "forall" } else { "exists" };
            format!("({k} {v} {} {} {} {a})", expr(lo), expr(hi), expr(body))
        }
        ExprKind::ArrayLit(xs) => {
            let mut v: Vec<String> = xs.iter().map(expr).collect();
            v.push(a);
            list("array", v)
        }
        ExprKind::Index(x, i) => format!("(index {} {} {a})", expr(x), expr(i)),
        ExprKind::Inout(n) => format!("(inout {n} {a})"),
        ExprKind::Field(x, f) => format!("(field {} {f} {a})", expr(x)),
        ExprKind::StructLit(n, fs) => {
            let mut v = vec![n.clone()];
            v.extend(fs.iter().map(|(f, x)| format!("({f} {})", expr(x))));
            v.push(a);
            list("lit", v)
        }
        ExprKind::Is(x, v) => format!("(is {} {v} {a})", expr(x)),
        ExprKind::Match(s, arms) => {
            let mut v = vec![expr(s)];
            v.extend(arms.iter().map(|(p, x)| format!("(arm {} {})", pat(p), expr(x))));
            v.push(a);
            list("match", v)
        }
        ExprKind::Spawn(sc, call) => format!("(spawn (var {sc} {a}) {} {a})", expr(call)),
        ExprKind::Await(t, None) => format!("(await (var {t} {a}) {a})"),
        ExprKind::Await(t, Some(opt)) => format!("(await (var {t} {a}) {opt} {a})"),
        ExprKind::Channel(sc, n) => format!("(channel (var {sc} {a}) {} {a})", expr(n)),
        ExprKind::Send(c, v) => format!("(send (var {c} {a}) {} {a})", expr(v)),
        ExprKind::Recv(c, opt) => format!("(recv (var {c} {a}) {opt} {a})"),
    }
}

fn opt(e: &Option<Expr>) -> String {
    e.as_ref().map(expr).unwrap_or_else(|| "_".into())
}

fn block(stmts: &[Stmt], ind: usize, o: &mut String) {
    for s in stmts {
        stmt(s, ind, o);
    }
}

fn stmt(s: &Stmt, ind: usize, o: &mut String) {
    let pad = "  ".repeat(ind);
    let a = at(s.span);
    let line = match &s.kind {
        StmtKind::Let { name, mutable, ty: t, init } => {
            let k = if *mutable { "var" } else { "let" };
            let t = t.as_ref().map(ty).unwrap_or_else(|| "_".into());
            format!("({k} {name} {t} {} {a})", expr(init))
        }
        StmtKind::Assign { name, value } => format!("(assign {name} {} {a})", expr(value)),
        StmtKind::AssignIndex { name, index, value } => format!("(assign-index {name} {} {} {a})", expr(index), expr(value)),
        StmtKind::AssignField { name, field, value } => format!("(assign-field {name} {field} {} {a})", expr(value)),
        StmtKind::Return(v) => format!("(return {} {a})", opt(v)),
        StmtKind::Assert(e) => format!("(assert {} {a})", expr(e)),
        StmtKind::Expr(e) => format!("(expr {} {a})", expr(e)),
        StmtKind::Cancel(sc) => format!("(cancel (var {sc} {a}) {a})"),
        StmtKind::Reveal(n) => format!("(reveal {n} {a})"),
        StmtKind::Scope { name, body } => {
            o.push_str(&format!("{pad}(scope {name} {a}\n"));
            block(body, ind + 1, o);
            o.push_str(&format!("{pad})\n"));
            return;
        }
        StmtKind::If { cond, then_b, else_b } => {
            o.push_str(&format!("{pad}(if {} {a}\n", expr(cond)));
            block(then_b, ind + 1, o);
            o.push_str(&format!("{pad}else\n"));
            block(else_b, ind + 1, o);
            o.push_str(&format!("{pad})\n"));
            return;
        }
        StmtKind::While { cond, invariants, decreases, body } => {
            let inv = list("inv", invariants.iter().map(expr).collect());
            o.push_str(&format!("{pad}(while {} {inv} {} {a}\n", expr(cond), opt(decreases)));
            block(body, ind + 1, o);
            o.push_str(&format!("{pad})\n"));
            return;
        }
        StmtKind::Select { arms, after } => {
            o.push_str(&format!("{pad}(select {a}\n"));
            for (h, body) in arms {
                o.push_str(&format!("{pad}  (sarm\n"));
                stmt(h, ind + 2, o);
                block(body, ind + 2, o);
                o.push_str(&format!("{pad}  )\n"));
            }
            if let Some(af) = after {
                o.push_str(&format!("{pad}  (after {} {}\n", expr(&af.clock), expr(&af.ms)));
                block(&af.body, ind + 2, o);
                o.push_str(&format!("{pad}  )\n"));
            }
            o.push_str(&format!("{pad})\n"));
            return;
        }
        StmtKind::Match { scrut, arms } => {
            o.push_str(&format!("{pad}(match {} {a}\n", expr(scrut)));
            for (p, body) in arms {
                o.push_str(&format!("{pad}  (arm {}\n", pat(p)));
                block(body, ind + 2, o);
                o.push_str(&format!("{pad}  )\n"));
            }
            o.push_str(&format!("{pad})\n"));
            return;
        }
    };
    o.push_str(&pad);
    o.push_str(&line);
    o.push('\n');
}

fn public(p: bool) -> &'static str {
    if p {
        "pub"
    } else {
        "-"
    }
}

/// A function body in the dump format (with source positions).
pub fn body(stmts: &[Stmt]) -> String {
    let mut o = String::new();
    block(stmts, 0, &mut o);
    o
}

pub fn program(p: &Program) -> String {
    let mut o = String::new();
    for i in &p.imports {
        o.push_str(&format!("(import {} {} {})\n", quote(&i.path), i.alias, at(i.span)));
    }
    for t in &p.types {
        o.push_str(&type_decl(t));
    }
    for s in &p.structs {
        o.push_str(&struct_decl(s));
    }
    for e in &p.enums {
        o.push_str(&enum_decl(e));
    }
    for f in &p.fns {
        fn_decl(f, &mut o);
    }
    o
}

/// The linked program with its file table, read back by `astparse::core`:
/// the interface between the Kei front end (compiler/) and the Rust verifier.
/// `(in N)` says that the declarations after it come from file N.
pub fn core(p: &Program, files: &[String]) -> String {
    let mut o = String::from("(core 1)\n");
    for (i, f) in files.iter().enumerate() {
        o.push_str(&format!("(file {i} {})\n", quote(f)));
    }
    let mut cur = None;
    let mut mark = |o: &mut String, s: Span| {
        if cur != Some(s.file) {
            cur = Some(s.file);
            o.push_str(&format!("(in {})\n", s.file));
        }
    };
    for i in &p.imports {
        mark(&mut o, i.span);
        o.push_str(&format!("(import {} {} {})\n", quote(&i.path), i.alias, at(i.span)));
    }
    for t in &p.types {
        mark(&mut o, t.span);
        o.push_str(&type_decl(t));
    }
    for s in &p.structs {
        mark(&mut o, s.span);
        o.push_str(&struct_decl(s));
    }
    for e in &p.enums {
        mark(&mut o, e.span);
        o.push_str(&enum_decl(e));
    }
    for f in &p.fns {
        mark(&mut o, f.span);
        fn_decl(f, &mut o);
    }
    o
}

fn type_decl(t: &TypeAlias) -> String {
    format!("(type {} {} {} {} {})\n", public(t.public), t.name, ty(&t.base), expr(&t.pred), at(t.span))
}

fn struct_decl(s: &StructDecl) -> String {
    let fs = list("fields", s.fields.iter().map(|(f, t)| format!("({f} {})", ty(t))).collect());
    format!("(struct {} {} {fs} {})\n", public(s.public), s.name, at(s.span))
}

fn enum_decl(e: &EnumDecl) -> String {
    let vs = list("variants", e.variants.iter().map(|v| list(&v.name, v.fields.iter().map(ty).collect())).collect());
    format!("(enum {} {} {vs} {})\n", public(e.public), e.name, at(e.span))
}

fn fn_decl(f: &FnDecl, o: &mut String) {
    let kind = match f.kind {
        FnKind::Function => "function",
        FnKind::Property => "property",
        FnKind::Spec if f.opaque => "opaque",
        FnKind::Spec => "spec",
        FnKind::Extern => "extern",
        FnKind::Lemma => "lemma",
        FnKind::Example => "example",
    };
    let ps = list(
        "params",
        f.params.iter().map(|x| format!("({} {}{} {})", x.name, ty(&x.ty), if x.inout { " inout" } else { "" }, at(x.span))).collect(),
    );
    let req = list("requires", f.requires.iter().map(expr).collect());
    let ens = list("ensures", f.ensures.iter().map(expr).collect());
    o.push_str(&format!(
        "(fn {} {kind} {} {ps} {} {req} {ens} {} {}\n",
        public(f.public),
        f.name,
        ty(&f.ret),
        opt(&f.decreases),
        at(f.span)
    ));
    block(&f.body, 1, o);
    o.push_str(")\n");
}
