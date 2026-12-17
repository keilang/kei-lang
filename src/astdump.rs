//! Text form of types, expressions and statements in the kei core format
//! that compiler/ writes and `astparse` reads back: contract texts for
//! certificates and the dumps of `kei __vcs`. Every node carries its
//! position as `@line:col`.

use crate::ast::*;
use crate::diag::Span;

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

/// A function body in the dump format (with source positions).
pub fn body(stmts: &[Stmt]) -> String {
    let mut o = String::new();
    block(stmts, 0, &mut o);
    o
}

/// A string literal with `"` and `\` escaped and other non-printable bytes as `\xNN`.
pub fn quote(s: &str) -> String {
    let mut e = String::from("\"");
    for b in s.bytes() {
        match b {
            b'"' | b'\\' => {
                e.push('\\');
                e.push(b as char)
            }
            32..=126 => e.push(b as char),
            _ => e.push_str(&format!("\\x{b:02x}")),
        }
    }
    e.push('"');
    e
}
