//! Reads the canonical text form written by `astdump` back into an AST.
//!
//! This is how the Rust verifier and code generator receive programs from the
//! Kei front end in compiler/ (roadmap R1): the front end loads, checks and
//! lowers the program and prints it with `astdump::core`'s format; `core`
//! below turns it back into a `Program` and the loader's file table.

use crate::ast::*;
use crate::diag::Span;

#[derive(Debug, Clone, PartialEq)]
enum Sx {
    Atom(String),
    Str(String),
    List(Vec<Sx>),
}

fn tokenize(src: &str) -> Result<Vec<Sx>, String> {
    let b = src.as_bytes();
    let mut i = 0;
    let mut stack: Vec<Vec<Sx>> = vec![vec![]];
    while i < b.len() {
        match b[i] {
            b' ' | b'\n' | b'\t' | b'\r' => i += 1,
            b'(' if b.get(i + 1) == Some(&b')') => {
                // `()` is the unit type, an atom
                stack.last_mut().unwrap().push(Sx::Atom("()".into()));
                i += 2;
            }
            b'(' => {
                stack.push(vec![]);
                i += 1;
            }
            b')' => {
                let l = stack.pop().ok_or("unbalanced `)`")?;
                stack.last_mut().ok_or("unbalanced `)`")?.push(Sx::List(l));
                i += 1;
            }
            b'"' => {
                let mut bytes = vec![];
                i += 1;
                loop {
                    match b.get(i) {
                        None => return Err("unterminated string".into()),
                        Some(b'"') => {
                            i += 1;
                            break;
                        }
                        Some(b'\\') => match b.get(i + 1) {
                            Some(b'x') => {
                                let h = src.get(i + 2..i + 4).ok_or("bad \\x escape")?;
                                bytes.push(u8::from_str_radix(h, 16).map_err(|_| "bad \\x escape")?);
                                i += 4;
                            }
                            Some(&c) => {
                                bytes.push(c);
                                i += 2;
                            }
                            None => return Err("unterminated string".into()),
                        },
                        Some(&c) => {
                            bytes.push(c);
                            i += 1;
                        }
                    }
                }
                let s = String::from_utf8(bytes).map_err(|_| "string literal is not UTF-8")?;
                stack.last_mut().unwrap().push(Sx::Str(s));
            }
            _ => {
                let st = i;
                while i < b.len() && !matches!(b[i], b' ' | b'\n' | b'\t' | b'\r' | b'(' | b')') {
                    i += 1;
                }
                stack.last_mut().unwrap().push(Sx::Atom(src[st..i].to_string()));
            }
        }
    }
    if stack.len() != 1 {
        return Err("unbalanced `(`".into());
    }
    Ok(stack.pop().unwrap())
}

struct Rd {
    file: u16,
    /// `declassify(x)` calls read so far in the current function body
    declass: Vec<Span>,
}

type R<T> = Result<T, String>;

fn atom(x: &Sx) -> R<&str> {
    match x {
        Sx::Atom(a) => Ok(a),
        _ => Err(format!("expected an atom, found {x:?}")),
    }
}

fn items(x: &Sx) -> R<&[Sx]> {
    match x {
        Sx::List(l) => Ok(l),
        _ => Err(format!("expected a list, found {x:?}")),
    }
}

/// `(head ...)`: the head and the rest.
fn form(x: &Sx) -> R<(&str, &[Sx])> {
    let l = items(x)?;
    let (h, rest) = l.split_first().ok_or("empty list")?;
    Ok((atom(h)?, rest))
}

fn get(xs: &[Sx], i: usize) -> R<&Sx> {
    xs.get(i).ok_or_else(|| format!("missing element {i} in {xs:?}"))
}

impl Rd {
    /// `@line:col` or `@file:line:col` (which also sets the current file).
    fn span(&mut self, x: &Sx) -> R<Span> {
        let a = atom(x)?;
        let p: Vec<&str> = a.strip_prefix('@').ok_or_else(|| format!("expected a position, found `{a}`"))?.split(':').collect();
        let n = |s: &str| s.parse::<u32>().map_err(|_| format!("bad position `{a}`"));
        match p.as_slice() {
            [l, c] => Ok(Span { line: n(l)?, col: n(c)?, file: self.file }),
            [f, l, c] => {
                self.file = n(f)? as u16;
                Ok(Span { line: n(l)?, col: n(c)?, file: self.file })
            }
            _ => Err(format!("bad position `{a}`")),
        }
    }

    /// The span written last in a form.
    fn last_span(&mut self, xs: &[Sx]) -> R<Span> {
        self.span(xs.last().ok_or("missing position")?)
    }

    fn expr(&mut self, x: &Sx) -> R<Expr> {
        let (h, r) = form(x)?;
        let span = self.last_span(r)?;
        let body = &r[..r.len() - 1];
        let bx = |e: Expr| Box::new(e);
        let kind = match h {
            "int" => ExprKind::Int(atom(get(body, 0)?)?.parse().map_err(|_| "bad integer")?),
            "float" => match get(body, 0)? {
                Sx::Str(s) => ExprKind::Float(s.parse().map_err(|_| "bad floating-point literal")?),
                o => return Err(format!("expected a string, found {o:?}")),
            },
            "bool" => ExprKind::Bool(atom(get(body, 0)?)? == "true"),
            "str" => match get(body, 0)? {
                Sx::Str(s) => ExprKind::Str(s.clone()),
                o => return Err(format!("expected a string, found {o:?}")),
            },
            "var" => ExprKind::Var(atom(get(body, 0)?)?.into()),
            "neg" => ExprKind::Unary(UnOp::Neg, bx(self.expr(get(body, 0)?)?)),
            "not" => ExprKind::Unary(UnOp::Not, bx(self.expr(get(body, 0)?)?)),
            "bin" => {
                let op = match atom(get(body, 0)?)? {
                    "+" => BinOp::Add,
                    "-" => BinOp::Sub,
                    "*" => BinOp::Mul,
                    "/" => BinOp::Div,
                    "%" => BinOp::Mod,
                    "<" => BinOp::Lt,
                    "<=" => BinOp::Le,
                    ">" => BinOp::Gt,
                    ">=" => BinOp::Ge,
                    "==" => BinOp::Eq,
                    "!=" => BinOp::Ne,
                    "&&" => BinOp::And,
                    "||" => BinOp::Or,
                    "==>" => BinOp::Implies,
                    o => return Err(format!("unknown operator `{o}`")),
                };
                ExprKind::Binary(op, bx(self.expr(get(body, 1)?)?), bx(self.expr(get(body, 2)?)?))
            }
            "call" => {
                let name = atom(get(body, 0)?)?.to_string();
                let mut args = body[1..].iter().map(|a| self.expr(a)).collect::<R<Vec<_>>>()?;
                if name == "declassify" && args.len() == 1 {
                    // `Secret<T>` is erased: the value itself, noted for the certificate
                    self.declass.push(span);
                    return Ok(args.remove(0));
                }
                ExprKind::Call(name, args)
            }
            "forall" | "exists" => {
                let q = if h == "forall" { Quant::Forall } else { Quant::Exists };
                let v = atom(get(body, 0)?)?.to_string();
                ExprKind::Quant(q, v, bx(self.expr(get(body, 1)?)?), bx(self.expr(get(body, 2)?)?), bx(self.expr(get(body, 3)?)?))
            }
            "array" => ExprKind::ArrayLit(body.iter().map(|a| self.expr(a)).collect::<R<Vec<_>>>()?),
            "index" => ExprKind::Index(bx(self.expr(get(body, 0)?)?), bx(self.expr(get(body, 1)?)?)),
            "inout" => ExprKind::Inout(atom(get(body, 0)?)?.into()),
            "field" => ExprKind::Field(bx(self.expr(get(body, 0)?)?), atom(get(body, 1)?)?.into()),
            "lit" => {
                let name = atom(get(body, 0)?)?.to_string();
                let mut fs = vec![];
                for f in &body[1..] {
                    let l = items(f)?;
                    fs.push((atom(get(l, 0)?)?.to_string(), self.expr(get(l, 1)?)?));
                }
                ExprKind::StructLit(name, fs)
            }
            "is" => ExprKind::Is(bx(self.expr(get(body, 0)?)?), atom(get(body, 1)?)?.into()),
            "match" => {
                let s = self.expr(get(body, 0)?)?;
                let mut arms = vec![];
                for a in &body[1..] {
                    let (k, ar) = form(a)?;
                    if k != "arm" {
                        return Err(format!("expected `arm`, found `{k}`"));
                    }
                    arms.push((pattern(get(ar, 0)?)?, self.expr(get(ar, 1)?)?));
                }
                ExprKind::Match(bx(s), arms)
            }
            "spawn" => {
                let sc = self.var_name(get(body, 0)?)?;
                ExprKind::Spawn(sc, bx(self.expr(get(body, 1)?)?))
            }
            "await" => {
                let t = self.var_name(get(body, 0)?)?;
                let opt = match body.get(1) {
                    Some(o) => Some(atom(o)?.to_string()),
                    None => None,
                };
                ExprKind::Await(t, opt)
            }
            "channel" => {
                let sc = self.var_name(get(body, 0)?)?;
                ExprKind::Channel(sc, bx(self.expr(get(body, 1)?)?))
            }
            "send" => {
                let c = self.var_name(get(body, 0)?)?;
                ExprKind::Send(c, bx(self.expr(get(body, 1)?)?))
            }
            "recv" => {
                let c = self.var_name(get(body, 0)?)?;
                ExprKind::Recv(c, atom(get(body, 1)?)?.to_string())
            }
            o => return Err(format!("unknown expression `{o}`")),
        };
        Ok(Expr { kind, span })
    }

    /// The name in a `(var NAME @L:C)` form (the scope and task operands).
    fn var_name(&mut self, x: &Sx) -> R<String> {
        match self.expr(x)?.kind {
            ExprKind::Var(n) => Ok(n),
            _ => Err("expected a variable".into()),
        }
    }

    fn opt(&mut self, x: &Sx) -> R<Option<Expr>> {
        if *x == Sx::Atom("_".into()) {
            Ok(None)
        } else {
            self.expr(x).map(Some)
        }
    }

    /// Statements from a run of forms; `if` uses the atom `else` between its
    /// branches.
    fn block(&mut self, xs: &[Sx]) -> R<Vec<Stmt>> {
        xs.iter().map(|x| self.stmt(x)).collect()
    }

    fn stmt(&mut self, x: &Sx) -> R<Stmt> {
        let (h, r) = form(x)?;
        let kind = match h {
            "let" | "var" => {
                let span = self.span(get(r, 3)?)?;
                let t = get(r, 1)?;
                let ty = if *t == Sx::Atom("_".into()) { None } else { Some(ty(t)?) };
                let k = StmtKind::Let { name: atom(get(r, 0)?)?.into(), mutable: h == "var", ty, init: self.expr(get(r, 2)?)? };
                return Ok(Stmt { kind: k, span });
            }
            "assign" => {
                let span = self.span(get(r, 2)?)?;
                return Ok(Stmt { kind: StmtKind::Assign { name: atom(get(r, 0)?)?.into(), value: self.expr(get(r, 1)?)? }, span });
            }
            "assign-index" => {
                let span = self.span(get(r, 3)?)?;
                let k =
                    StmtKind::AssignIndex { name: atom(get(r, 0)?)?.into(), index: self.expr(get(r, 1)?)?, value: self.expr(get(r, 2)?)? };
                return Ok(Stmt { kind: k, span });
            }
            "assign-field" => {
                let span = self.span(get(r, 3)?)?;
                let k = StmtKind::AssignField {
                    name: atom(get(r, 0)?)?.into(),
                    field: atom(get(r, 1)?)?.into(),
                    value: self.expr(get(r, 2)?)?,
                };
                return Ok(Stmt { kind: k, span });
            }
            "return" => StmtKind::Return(self.opt(get(r, 0)?)?),
            "assert" => StmtKind::Assert(self.expr(get(r, 0)?)?),
            "reveal" => StmtKind::Reveal(atom(get(r, 0)?)?.into()),
            "expr" => StmtKind::Expr(self.expr(get(r, 0)?)?),
            "cancel" => StmtKind::Cancel(self.var_name(get(r, 0)?)?),
            "scope" => {
                let span = self.span(get(r, 1)?)?;
                let body = self.block(&r[2..])?;
                return Ok(Stmt { kind: StmtKind::Scope { name: atom(get(r, 0)?)?.into(), body }, span });
            }
            "if" => {
                let span = self.span(get(r, 1)?)?;
                let cond = self.expr(get(r, 0)?)?;
                let rest = &r[2..];
                let e = rest.iter().position(|x| *x == Sx::Atom("else".into())).ok_or("`if` without `else`")?;
                let then_b = self.block(&rest[..e])?;
                let else_b = self.block(&rest[e + 1..])?;
                return Ok(Stmt { kind: StmtKind::If { cond, then_b, else_b }, span });
            }
            "while" => {
                let span = self.span(get(r, 3)?)?;
                let cond = self.expr(get(r, 0)?)?;
                let (ih, inv) = form(get(r, 1)?)?;
                if ih != "inv" {
                    return Err(format!("expected `inv`, found `{ih}`"));
                }
                let invariants = inv.iter().map(|x| self.expr(x)).collect::<R<Vec<_>>>()?;
                let decreases = self.opt(get(r, 2)?)?;
                let body = self.block(&r[4..])?;
                return Ok(Stmt { kind: StmtKind::While { cond, invariants, decreases, body }, span });
            }
            "select" => {
                let span = self.span(get(r, 0)?)?;
                let mut arms = vec![];
                let mut after = None;
                for a in &r[1..] {
                    let (k, ar) = form(a)?;
                    match k {
                        "sarm" => arms.push((self.stmt(get(ar, 0)?)?, self.block(&ar[1..])?)),
                        "after" if after.is_none() => {
                            let clock = self.expr(get(ar, 0)?)?;
                            let ms = self.expr(get(ar, 1)?)?;
                            after = Some(After { clock, ms, body: self.block(&ar[2..])? });
                        }
                        _ => return Err(format!("expected `sarm` or `after`, found `{k}`")),
                    }
                }
                return Ok(Stmt { kind: StmtKind::Select { arms, after }, span });
            }
            "match" => {
                let span = self.span(get(r, 1)?)?;
                let scrut = self.expr(get(r, 0)?)?;
                let mut arms = vec![];
                for a in &r[2..] {
                    let (k, ar) = form(a)?;
                    if k != "arm" {
                        return Err(format!("expected `arm`, found `{k}`"));
                    }
                    arms.push((pattern(get(ar, 0)?)?, self.block(&ar[1..])?));
                }
                return Ok(Stmt { kind: StmtKind::Match { scrut, arms }, span });
            }
            o => return Err(format!("unknown statement `{o}`")),
        };
        let span = self.last_span(r)?;
        Ok(Stmt { kind, span })
    }
}

fn pattern(x: &Sx) -> R<Pattern> {
    match x {
        Sx::Atom(a) if a == "_" => Ok(Pattern::Wildcard),
        Sx::Atom(a) if a == "()" => Err("bad pattern".into()),
        Sx::Atom(a) => Ok(Pattern::Variant { name: a.clone(), binds: vec![] }),
        Sx::List(l) => {
            let (h, rest) = l.split_first().ok_or("empty pattern")?;
            Ok(Pattern::Variant { name: atom(h)?.into(), binds: rest.iter().map(|b| atom(b).map(String::from)).collect::<R<_>>()? })
        }
        o => Err(format!("bad pattern {o:?}")),
    }
}

fn ty(x: &Sx) -> R<TypeRef> {
    let a = atom(x)?;
    Ok(ty_str(a))
}

fn ty_str(a: &str) -> TypeRef {
    match a {
        "Int" => TypeRef::Int,
        "F64" => TypeRef::F64,
        "Bool" => TypeRef::Bool,
        "Io" => TypeRef::Io,
        "Str" => TypeRef::Str,
        "()" => TypeRef::Unit,
        c if crate::ast::is_cap_name(c) => TypeRef::Cap(c.into()),
        _ if a.ends_with('>') && (a.starts_with("Chan<") || a.starts_with("Send<") || a.starts_with("Recv<")) => {
            let end = match &a[..4] {
                "Chan" => crate::ast::ChanEnd::Both,
                "Send" => crate::ast::ChanEnd::Send,
                _ => crate::ast::ChanEnd::Recv,
            };
            TypeRef::Chan(end, Box::new(ty_str(&a[5..a.len() - 1])))
        }
        _ => match a.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            Some(inner) => TypeRef::Array(Box::new(ty_str(inner))),
            None => TypeRef::Named(a.into()),
        },
    }
}

fn public(x: &Sx) -> R<bool> {
    Ok(atom(x)? == "pub")
}

/// Read a program written by `astdump::program` (no file table: every node is
/// in file 0) or `astdump::core`.
/// The `(note "...")` remarks of a core file, such as generic functions
/// that are not verified because nothing instantiates them.
pub fn notes(src: &str) -> Vec<String> {
    let Ok(top) = tokenize(src) else { return vec![] };
    top.iter()
        .filter_map(|x| match form(x) {
            Ok(("note", r)) => match r.first() {
                Some(Sx::Str(s)) => Some(s.clone()),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

pub fn core(src: &str) -> R<(Program, Vec<String>)> {
    let top = tokenize(src)?;
    let mut rd = Rd { file: 0, declass: vec![] };
    let mut p = Program::default();
    let mut files: Vec<String> = vec![];
    let mut i = 0;
    while i < top.len() {
        let x = &top[i];
        i += 1;
        let (h, r) = form(x)?;
        match h {
            "core" => {
                if atom(get(r, 0)?)? != "1" {
                    return Err("unsupported core format version".into());
                }
            }
            "in" => {
                rd.file = atom(get(r, 0)?)?.parse().map_err(|_| "bad file id")?;
            }
            // remarks for the user (see `notes`)
            "note" => {}
            "file" => {
                let id: usize = atom(get(r, 0)?)?.parse().map_err(|_| "bad file id")?;
                let path = match get(r, 1)? {
                    Sx::Str(s) => s.clone(),
                    o => return Err(format!("expected a file name, found {o:?}")),
                };
                if id != files.len() {
                    return Err("file ids must be consecutive from 0".into());
                }
                files.push(path);
            }
            "import" => {
                // Linked programs have their names qualified already; the
                // import lines are checked for shape and otherwise skipped.
                rd.span(get(r, 2)?)?;
                if !matches!(get(r, 0)?, Sx::Str(_)) {
                    return Err("expected an import path".into());
                }
                atom(get(r, 1)?)?;
            }
            "type" => {
                let span = rd.span(get(r, 4)?)?;
                p.types.push(TypeAlias {
                    public: public(get(r, 0)?)?,
                    name: atom(get(r, 1)?)?.into(),
                    base: ty(get(r, 2)?)?,
                    pred: rd.expr(get(r, 3)?)?,
                    span,
                });
            }
            "struct" => {
                let span = rd.span(get(r, 3)?)?;
                let (fh, fl) = form(get(r, 2)?)?;
                if fh != "fields" {
                    return Err(format!("expected `fields`, found `{fh}`"));
                }
                let fields = fl
                    .iter()
                    .map(|f| -> R<(String, TypeRef)> {
                        let l = items(f)?;
                        Ok((atom(get(l, 0)?)?.into(), ty(get(l, 1)?)?))
                    })
                    .collect::<R<_>>()?;
                p.structs.push(StructDecl { public: public(get(r, 0)?)?, name: atom(get(r, 1)?)?.into(), fields, span });
            }
            "enum" => {
                let span = rd.span(get(r, 3)?)?;
                let (vh, vl) = form(get(r, 2)?)?;
                if vh != "variants" {
                    return Err(format!("expected `variants`, found `{vh}`"));
                }
                let mut variants = vec![];
                for v in vl {
                    let l = items(v)?;
                    let (n, fs) = l.split_first().ok_or("empty variant")?;
                    variants.push(Variant { name: atom(n)?.into(), fields: fs.iter().map(ty).collect::<R<_>>()? });
                }
                p.enums.push(EnumDecl { public: public(get(r, 0)?)?, name: atom(get(r, 1)?)?.into(), variants, span });
            }
            "fn" => {
                // (fn pub kind name (params ...) ret (requires ...) (ensures ...) dec @pos BODY... )
                let span = rd.span(get(r, 8)?)?;
                let kind = match atom(get(r, 1)?)? {
                    "function" => FnKind::Function,
                    "property" => FnKind::Property,
                    "spec" | "opaque" => FnKind::Spec,
                    "extern" => FnKind::Extern,
                    "lemma" => FnKind::Lemma,
                    "example" => FnKind::Example,
                    o => return Err(format!("unknown function kind `{o}`")),
                };
                let (ph, pl) = form(get(r, 3)?)?;
                if ph != "params" {
                    return Err(format!("expected `params`, found `{ph}`"));
                }
                let mut params = vec![];
                for x in pl {
                    let l = items(x)?;
                    let inout = l.len() == 4;
                    params.push(Param {
                        name: atom(get(l, 0)?)?.into(),
                        ty: ty(get(l, 1)?)?,
                        inout,
                        span: rd.span(l.last().ok_or("empty parameter")?)?,
                    });
                }
                let (rh, rl) = form(get(r, 5)?)?;
                let (eh, el) = form(get(r, 6)?)?;
                if rh != "requires" || eh != "ensures" {
                    return Err("expected `requires` and `ensures`".into());
                }
                let requires = rl.iter().map(|x| rd.expr(x)).collect::<R<Vec<_>>>()?;
                let ensures = el.iter().map(|x| rd.expr(x)).collect::<R<Vec<_>>>()?;
                let decreases = rd.opt(get(r, 7)?)?;
                rd.declass.clear();
                let body = rd.block(&r[9..])?;
                let declassifies = std::mem::take(&mut rd.declass);
                p.fns.push(FnDecl {
                    public: public(get(r, 0)?)?,
                    name: atom(get(r, 2)?)?.into(),
                    kind,
                    params,
                    ret: ty(get(r, 4)?)?,
                    requires,
                    ensures,
                    decreases,
                    body,
                    span,
                    opaque: atom(get(r, 1)?)? == "opaque",
                    declassifies,
                });
            }
            "protocol" => {
                // (protocol NAME STATE INIT (action LABEL FN (x) (y LO HI) ...) ... (invariant LABEL FN) ... @pos)
                let span = rd.span(r.last().ok_or("empty protocol")?)?;
                let mut proto = Protocol {
                    name: atom(get(r, 0)?)?.into(),
                    state: atom(get(r, 1)?)?.into(),
                    init: atom(get(r, 2)?)?.into(),
                    actions: vec![],
                    invariants: vec![],
                    span,
                };
                for x in &r[3..r.len() - 1] {
                    let (h, l) = form(x)?;
                    match h {
                        "action" => {
                            let mut params = vec![];
                            for q in &l[2..] {
                                let ql = items(q)?;
                                let range = match ql.len() {
                                    1 => None,
                                    3 => Some((atom(get(ql, 1)?)?.to_string(), atom(get(ql, 2)?)?.to_string())),
                                    _ => return Err("bad protocol action parameter".into()),
                                };
                                params.push(ProtoParam { name: atom(get(ql, 0)?)?.into(), range });
                            }
                            proto.actions.push(ProtoAction { label: atom(get(l, 0)?)?.into(), func: atom(get(l, 1)?)?.into(), params });
                        }
                        "invariant" => {
                            proto.invariants.push(ProtoInvariant { label: atom(get(l, 0)?)?.into(), func: atom(get(l, 1)?)?.into() })
                        }
                        o => return Err(format!("unknown protocol item `{o}`")),
                    }
                }
                p.protocols.push(proto);
            }
            "actor" => {
                // (actor NAME PROTOCOL STATE INIT VIEW (action LABEL FN) ... (invariant LABEL FN) ... @pos)
                let span = rd.span(r.last().ok_or("empty actor")?)?;
                let mut actor = Actor {
                    name: atom(get(r, 0)?)?.into(),
                    protocol: atom(get(r, 1)?)?.into(),
                    state: atom(get(r, 2)?)?.into(),
                    init: atom(get(r, 3)?)?.into(),
                    view: atom(get(r, 4)?)?.into(),
                    actions: vec![],
                    invariants: vec![],
                    span,
                };
                for x in &r[5..r.len() - 1] {
                    let (h, l) = form(x)?;
                    let (label, func) = (atom(get(l, 0)?)?.to_string(), atom(get(l, 1)?)?.to_string());
                    match h {
                        "action" => actor.actions.push(ActorAction { label, func }),
                        "invariant" => actor.invariants.push(ProtoInvariant { label, func }),
                        o => return Err(format!("unknown actor item `{o}`")),
                    }
                }
                p.actors.push(actor);
            }
            o => return Err(format!("unknown declaration `{o}`")),
        }
    }
    Ok((p, files))
}

/// A diagnostic printed by the Kei front end:
/// `(diag CODE LINE COL "file" "message" "hint")`.
pub struct FrontDiag {
    pub code: String,
    pub line: u32,
    pub col: u32,
    pub file: String,
    pub msg: String,
    pub hint: String,
    /// The kind of error within the code ("" if the code says it; ADR 0058).
    pub reason: String,
}

pub fn diags(src: &str) -> R<Vec<FrontDiag>> {
    tokenize(src)?.iter().map(diag).collect()
}

fn diag(x: &Sx) -> R<FrontDiag> {
    let s = |x: &Sx| match x {
        Sx::Str(s) => Ok(s.clone()),
        o => Err(format!("expected a string, found {o:?}")),
    };
    let n = |x: &Sx| -> R<u32> { atom(x)?.parse().map_err(|_| "bad number".to_string()) };
    let (h, r) = form(x)?;
    if h != "diag" {
        return Err(format!("expected `diag`, found `{h}`"));
    }
    Ok(FrontDiag {
        code: atom(get(r, 0)?)?.into(),
        line: n(get(r, 1)?)?,
        col: n(get(r, 2)?)?,
        file: s(get(r, 3)?)?,
        msg: s(get(r, 4)?)?,
        hint: s(get(r, 5)?)?,
        reason: match r.get(6) {
            Some(x) => s(x)?,
            None => String::new(),
        },
    })
}

/// The report of `keifront --fmt`: the files whose layout changes
/// (`(changed "file")`) and the diagnostics.
pub fn fmt_report(src: &str) -> R<(Vec<String>, Vec<FrontDiag>)> {
    let mut changed = vec![];
    let mut ds = vec![];
    for x in tokenize(src)? {
        match form(&x)? {
            ("changed", [Sx::Str(s)]) => changed.push(s.clone()),
            ("diag", _) => ds.push(diag(&x)?),
            (h, _) => return Err(format!("unexpected `{h}` in the formatter's report")),
        }
    }
    Ok((changed, ds))
}
