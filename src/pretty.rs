//! Kei-syntax printing of contracts, for `kei cert` and `kei review`.
//!
//! The output depends only on the syntax tree, not on source layout, so a
//! reformatted contract prints the same and only real changes show up in a
//! review. Parentheses are added only where precedence needs them.

use crate::ast::{BinOp, Expr, ExprKind, FnDecl, FnKind, Pattern, Quant, TypeRef, UnOp};

/// The type as written in Kei.
pub fn ty(t: &TypeRef) -> String {
    match t {
        TypeRef::Int => "Int".into(),
        TypeRef::F64 => "F64".into(),
        TypeRef::Bool => "Bool".into(),
        TypeRef::Io => "Io".into(),
        TypeRef::Cap(c) => c.clone(),
        TypeRef::Str => "Str".into(),
        TypeRef::Unit => "()".into(),
        TypeRef::Named(n) => short(n),
        TypeRef::Array(e) => format!("[{}]", ty(e)),
        TypeRef::Chan(end, e) => format!("{}<{}>", crate::ast::chan_head(*end), ty(e)),
    }
}

/// A string literal: `"`, `\\`, newline, return, tab and NUL as their
/// escapes, other ASCII control bytes as `\u{..}`, everything else as it is
/// (the same text as compiler/cli/pretty.kei writes).
fn str_lit(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            '\0' => o.push_str("\\0"),
            c if (c as u32) < 32 || c as u32 == 127 => o.push_str(&format!("\\u{{{:x}}}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// Drop the package path of a qualified name: `github.com/x/y/lex.lex` -> `lex.lex`.
fn short(n: &str) -> String {
    let mut out = String::new();
    // the name may contain type arguments, which may be qualified too
    let mut word = String::new();
    let flush = |w: &mut String, out: &mut String| {
        out.push_str(w.rsplit('/').next().unwrap_or(w));
        w.clear();
    };
    for c in n.chars() {
        if matches!(c, '<' | '>' | ',' | '[' | ']' | ' ') {
            flush(&mut word, &mut out);
            out.push(c);
        } else {
            word.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

/// The name a pattern binder had before the front end boxed it (`l__box0` -> `l`).
fn unbox(n: &str) -> &str {
    match n.rfind("__box") {
        Some(i) if i > 0 && n[i + 5..].bytes().all(|b| b.is_ascii_digit()) && n.len() > i + 5 => &n[..i],
        _ => n,
    }
}

fn prec(op: BinOp) -> u8 {
    match op {
        BinOp::Implies => 1,
        BinOp::Or => 2,
        BinOp::And => 3,
        BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => 4,
        BinOp::Add | BinOp::Sub => 5,
        BinOp::Mul | BinOp::Div | BinOp::Mod => 6,
    }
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

/// The expression as Kei source.
pub fn expr(e: &Expr) -> String {
    at(e, 0)
}

// `p` is the precedence the context needs: wrap in parentheses when the
// expression binds more loosely.
fn at(e: &Expr, p: u8) -> String {
    let (s, mine) = match &e.kind {
        ExprKind::Int(v) => (v.to_string(), 9),
        ExprKind::Float(v) => (crate::ast::float_lit(*v), 9),
        ExprKind::Bool(b) => (b.to_string(), 9),
        ExprKind::Str(s) => (str_lit(s), 9),
        ExprKind::Var(n) => (short(unbox(n)), 9),
        ExprKind::Unary(UnOp::Neg, x) => (format!("-{}", at(x, 8)), 8),
        ExprKind::Unary(UnOp::Not, x) => (format!("!{}", at(x, 8)), 8),
        ExprKind::Binary(op, x, y) => {
            let q = prec(*op);
            // left-associative, except `==>` which is right-associative;
            // comparisons do not chain, so both sides need a tighter operand
            let (l, r) = match op {
                BinOp::Implies => (q + 1, q),
                _ if q == 4 => (q + 1, q + 1),
                _ => (q, q + 1),
            };
            (format!("{} {} {}", at(x, l), op_text(*op), at(y, r)), q)
        }
        // a generated comparison (ADR 0013, 0052) prints as written; `a > b`
        // arrives as `__lt<T>(b, a)` and prints as `b < a`
        ExprKind::Call(n, args) if args.len() == 2 && crate::comparison_op(n).is_some() => {
            let op = crate::comparison_op(n).unwrap_or("==");
            (format!("{} {op} {}", at(&args[0], 5), at(&args[1], 5)), 4)
        }
        ExprKind::Call(n, args) if crate::is_hash_helper(n) => (format!("hash_of({})", list(args)), 9),
        ExprKind::Call(n, args) if crate::is_show_helper(n) => (format!("to_str({})", list(args)), 9),
        ExprKind::Call(n, args) => (format!("{}({})", short(n), list(args)), 9),
        ExprKind::Quant(q, v, lo, hi, body) => {
            let k = if *q == Quant::Forall { "forall" } else { "exists" };
            (format!("{k} {v} in {}..{}: {}", at(lo, 5), at(hi, 5), at(body, 0)), 0)
        }
        ExprKind::ArrayLit(xs) => (format!("[{}]", list(xs)), 9),
        // a recursive payload read through its box (ADR 0010) prints as written
        ExprKind::Index(x, i) if matches!((&x.kind, &i.kind), (ExprKind::Var(n), ExprKind::Int(0)) if unbox(n) != n) => (at(x, 9), 9),
        ExprKind::Index(x, i) => (format!("{}[{}]", at(x, 9), expr(i)), 9),
        ExprKind::Inout(n) => (format!("&{n}"), 9),
        ExprKind::Field(x, f) => (format!("{}.{f}", at(x, 9)), 9),
        ExprKind::StructLit(n, fs) => {
            let fs: Vec<String> = fs.iter().map(|(f, x)| format!("{f}: {}", expr(x))).collect();
            (format!("{} {{ {} }}", short(n), fs.join(", ")), 9)
        }
        ExprKind::Is(x, v) => (format!("{} is {}", at(x, 5), short(v)), 4),
        // `if c { a } else { b }` is kept as a match on Bool
        ExprKind::Spawn(sc, call) => match &call.kind {
            ExprKind::Call(f, args) => {
                let mut v = vec![short(f)];
                v.extend(args.iter().map(expr));
                (format!("{}.spawn({})", short(sc), v.join(", ")), 9)
            }
            _ => (format!("{}.spawn({})", short(sc), expr(call)), 9),
        },
        ExprKind::Await(t, _) => (format!("{}.await", short(t)), 9),
        ExprKind::Channel(sc, n) => (format!("{}.channel({})", short(sc), expr(n)), 9),
        ExprKind::Send(c, v) => (format!("{}.send({})", short(c), expr(v)), 9),
        ExprKind::Recv(c, _) => (format!("{}.recv()", short(c)), 9),
        ExprKind::Match(s, arms)
            if arms.len() == 2
                && matches!(&arms[0].0, Pattern::Variant { name, .. } if name == "true")
                && matches!(&arms[1].0, Pattern::Variant { name, .. } if name == "false") =>
        {
            (format!("if {} {{ {} }} else {{ {} }}", expr(s), expr(&arms[0].1), expr(&arms[1].1)), 9)
        }
        ExprKind::Match(s, arms) => {
            let arms: Vec<String> = arms
                .iter()
                .map(|(pat, x)| {
                    let pat = match pat {
                        Pattern::Wildcard => "_".to_string(),
                        Pattern::Variant { name, binds } if binds.is_empty() => short(name),
                        Pattern::Variant { name, binds } => {
                            format!("{}({})", short(name), binds.iter().map(|b| unbox(b)).collect::<Vec<_>>().join(", "))
                        }
                    };
                    format!("{pat} => {}", expr(x))
                })
                .collect();
            (format!("match {} {{ {} }}", expr(s), arms.join(", ")), 9)
        }
    };
    if mine < p {
        format!("({s})")
    } else {
        s
    }
}

fn list(xs: &[Expr]) -> String {
    xs.iter().map(expr).collect::<Vec<_>>().join(", ")
}

/// What callers rely on, one clause per line: the signature, then
/// `requires`, `ensures` and `decreases`.
pub fn contract(f: &FnDecl) -> Vec<String> {
    let kind = match f.kind {
        FnKind::Spec if f.opaque => "opaque spec fn",
        FnKind::Spec => "spec fn",
        FnKind::Lemma => "lemma fn",
        FnKind::Example => "example",
        FnKind::Property => "property",
        FnKind::Extern => "extern fn",
        FnKind::Function => "fn",
    };
    let params: Vec<String> =
        f.params.iter().map(|p| format!("{}{}: {}", if p.inout { "inout " } else { "" }, p.name, ty(&p.ty))).collect();
    let mut sig = format!("{}{kind} {}({})", if f.public { "pub " } else { "" }, short(&f.name), params.join(", "));
    if f.kind == FnKind::Example {
        sig = format!("example {}", short(&f.name));
    }
    if f.ret != TypeRef::Unit {
        sig.push_str(&format!(" -> {}", ty(&f.ret)));
    }
    let mut out = vec![sig];
    out.extend(f.requires.iter().map(|e| format!("    requires {}", expr(e))));
    out.extend(f.ensures.iter().map(|e| format!("    ensures {}", expr(e))));
    if let Some(d) = &f.decreases {
        out.push(format!("    decreases {}", expr(d)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diag::Span;

    fn e(kind: ExprKind) -> Expr {
        Expr { kind, span: Span::default() }
    }
    fn b(op: BinOp, x: Expr, y: Expr) -> Expr {
        e(ExprKind::Binary(op, Box::new(x), Box::new(y)))
    }
    fn v(n: &str) -> Expr {
        e(ExprKind::Var(n.into()))
    }

    #[test]
    fn parentheses_only_where_needed() {
        let sum = b(BinOp::Add, v("a"), v("b"));
        assert_eq!(expr(&b(BinOp::Mul, sum.clone(), v("c"))), "(a + b) * c");
        assert_eq!(expr(&b(BinOp::Add, v("c"), b(BinOp::Mul, v("a"), v("b")))), "c + a * b");
        assert_eq!(expr(&b(BinOp::Sub, v("a"), sum.clone())), "a - (a + b)");
        assert_eq!(expr(&b(BinOp::Sub, sum, v("c"))), "a + b - c");
        let lt = b(BinOp::Lt, v("i"), v("n"));
        assert_eq!(expr(&b(BinOp::And, lt.clone(), lt.clone())), "i < n && i < n");
        assert_eq!(expr(&b(BinOp::Implies, b(BinOp::Implies, v("p"), v("q")), v("r"))), "(p ==> q) ==> r");
        assert_eq!(expr(&b(BinOp::Implies, v("p"), b(BinOp::Implies, v("q"), v("r")))), "p ==> q ==> r");
        assert_eq!(expr(&e(ExprKind::Unary(UnOp::Not, Box::new(lt)))), "!(i < n)");
        assert_eq!(short("github.com/a/b/lex.Tok"), "lex.Tok");
        assert_eq!(short("Option<github.com/a/b/lex.Tok>"), "Option<lex.Tok>");
    }
}
