use crate::ast::*;
use crate::diag::{Diag, Span};
use crate::lexer::{Tok, Token};

pub struct Parser {
    toks: Vec<Token>,
    pos: usize,
    /// package aliases introduced by `import`
    aliases: Vec<String>,
    /// statements generated while desugaring the current statement; they run before it
    pre: Vec<Stmt>,
    temps: usize,
}

type PResult<T> = Result<T, Diag>;

impl Parser {
    pub fn new(toks: Vec<Token>) -> Self {
        Parser { toks, pos: 0, aliases: Vec::new(), pre: Vec::new(), temps: 0 }
    }

    fn peek(&self) -> &Tok {
        &self.toks[self.pos].tok
    }
    fn peek_at(&self, n: usize) -> &Tok {
        let i = (self.pos + n).min(self.toks.len() - 1);
        &self.toks[i].tok
    }
    fn span(&self) -> Span {
        self.toks[self.pos].span
    }
    fn bump(&mut self) -> Token {
        let span = self.toks[self.pos].span;
        let tok = if self.pos < self.toks.len() - 1 {
            let t = std::mem::replace(&mut self.toks[self.pos].tok, Tok::Eof);
            self.pos += 1;
            t
        } else {
            Tok::Eof
        };
        Token { tok, span }
    }
    fn eat(&mut self, t: &Tok) -> bool {
        if self.peek() == t {
            self.bump();
            true
        } else {
            false
        }
    }
    fn expect(&mut self, t: Tok, what: &str) -> PResult<Token> {
        if *self.peek() == t {
            Ok(self.bump())
        } else {
            Err(Diag::error("K0110", self.span(), format!("expected {what}, found {}", describe(self.peek()))))
        }
    }
    /// A name that may be qualified by an imported package: `pkg.name`.
    fn qident(&mut self, what: &str) -> PResult<(String, Span)> {
        let (mut n, sp) = self.ident(what)?;
        if self.aliases.contains(&n) && *self.peek() == Tok::Dot && matches!(self.peek_at(1), Tok::Ident(_)) {
            self.bump();
            if let Tok::Ident(m) = self.bump().tok {
                n.push('.');
                n.push_str(&m);
            }
        }
        Ok((n, sp))
    }

    fn ident(&mut self, what: &str) -> PResult<(String, Span)> {
        let sp = self.span();
        if matches!(self.peek(), Tok::Ident(_)) {
            if let Tok::Ident(s) = self.bump().tok {
                return Ok((s, sp));
            }
        }
        Err(Diag::error("K0110", sp, format!("expected {what}, found {}", describe(self.peek()))))
    }

    pub fn program(&mut self) -> PResult<Program> {
        let mut p = Program::default();
        while *self.peek() == Tok::Import {
            let span = self.bump().span;
            let alias = if matches!(self.peek(), Tok::Ident(_)) {
                match self.bump().tok {
                    Tok::Ident(a) => Some(a),
                    _ => unreachable!(),
                }
            } else {
                None
            };
            let path = if matches!(self.peek(), Tok::Str(_)) {
                match self.bump().tok {
                    Tok::Str(s) => s,
                    _ => unreachable!(),
                }
            } else {
                return Err(Diag::error("K0110", self.span(), format!("expected an import path string, found {}", describe(self.peek()))));
            };
            let alias = alias.unwrap_or_else(|| path.rsplit('/').next().unwrap_or(&path).replace('-', "_"));
            self.aliases.push(alias.clone());
            p.imports.push(Import { path, alias, span });
        }
        loop {
            let public = self.eat(&Tok::Pub);
            let before = (p.fns.len(), p.types.len(), p.structs.len(), p.enums.len());
            match self.peek() {
                Tok::Eof if public => return Err(Diag::error("K0110", self.span(), "expected a declaration after `pub`")),
                Tok::Import => return Err(Diag::error("K0110", self.span(), "imports must come before all declarations")),
                Tok::Eof => break,
                Tok::Fn => p.fns.push(self.fn_decl(FnKind::Function)?),
                Tok::Property => p.fns.push(self.fn_decl(FnKind::Property)?),
                Tok::Spec => {
                    self.bump();
                    if *self.peek() != Tok::Fn {
                        return Err(Diag::error("K0110", self.span(), "expected `fn` after `spec`"));
                    }
                    p.fns.push(self.fn_decl(FnKind::Spec)?)
                }
                Tok::Extern => {
                    self.bump();
                    if *self.peek() != Tok::Fn {
                        return Err(Diag::error("K0110", self.span(), "expected `fn` after `extern`"));
                    }
                    p.fns.push(self.fn_decl(FnKind::Extern)?)
                }
                Tok::Type => p.types.push(self.type_alias()?),
                Tok::Struct => p.structs.push(self.struct_decl()?),
                Tok::Enum => p.enums.push(self.enum_decl()?),
                other => {
                    return Err(Diag::error(
                        "K0110",
                        self.span(),
                        format!("expected `fn`, `spec fn`, `property`, `type`, `struct` or `enum` at top level, found {}", describe(other)),
                    ))
                }
            }
            if public {
                if p.fns.len() > before.0 {
                    p.fns.last_mut().unwrap().public = true;
                }
                if p.types.len() > before.1 {
                    p.types.last_mut().unwrap().public = true;
                }
                if p.structs.len() > before.2 {
                    p.structs.last_mut().unwrap().public = true;
                }
                if p.enums.len() > before.3 {
                    p.enums.last_mut().unwrap().public = true;
                }
            }
        }
        Ok(p)
    }

    fn type_alias(&mut self) -> PResult<TypeAlias> {
        let span = self.expect(Tok::Type, "`type`")?.span;
        let (name, _) = self.ident("type name")?;
        self.expect(Tok::Assign, "`=`")?;
        let base = self.type_ref()?;
        self.expect(Tok::Where, "`where`")?;
        let pred = self.expr()?;
        Ok(TypeAlias { public: false, name, base, pred, span })
    }

    fn struct_decl(&mut self) -> PResult<StructDecl> {
        let span = self.expect(Tok::Struct, "`struct`")?.span;
        let (name, _) = self.ident("struct name")?;
        self.expect(Tok::LBrace, "`{`")?;
        let mut fields = Vec::new();
        while *self.peek() != Tok::RBrace {
            let (f, _) = self.ident("field name")?;
            self.expect(Tok::Colon, "`:`")?;
            let t = self.type_ref()?;
            fields.push((f, t));
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(Tok::RBrace, "`}`")?;
        Ok(StructDecl { public: false, name, fields, span })
    }

    fn enum_decl(&mut self) -> PResult<EnumDecl> {
        let span = self.expect(Tok::Enum, "`enum`")?.span;
        let (name, _) = self.ident("enum name")?;
        self.expect(Tok::LBrace, "`{`")?;
        let mut variants = Vec::new();
        while *self.peek() != Tok::RBrace {
            let (v, _) = self.ident("variant name")?;
            let mut fields = Vec::new();
            if self.eat(&Tok::LParen) {
                if *self.peek() != Tok::RParen {
                    loop {
                        fields.push(self.type_ref()?);
                        if !self.eat(&Tok::Comma) {
                            break;
                        }
                    }
                }
                self.expect(Tok::RParen, "`)`")?;
            }
            variants.push(Variant { name: v, fields });
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(Tok::RBrace, "`}`")?;
        Ok(EnumDecl { public: false, name, variants, span })
    }

    fn type_ref(&mut self) -> PResult<TypeRef> {
        if self.eat(&Tok::LBracket) {
            let inner = self.type_ref()?;
            self.expect(Tok::RBracket, "`]`")?;
            return Ok(TypeRef::Array(Box::new(inner)));
        }
        let (n, _) = self.qident("type")?;
        Ok(match n.as_str() {
            "Int" => TypeRef::Int,
            "Bool" => TypeRef::Bool,
            "Io" => TypeRef::Io,
            "Str" => TypeRef::Str,
            c if crate::ast::CAPS.contains(&c) => TypeRef::Cap(n),
            _ => TypeRef::Named(n),
        })
    }

    fn fn_decl(&mut self, kind: FnKind) -> PResult<FnDecl> {
        let span = self.bump().span; // fn | property
        let (name, _) = self.ident("function name")?;
        self.expect(Tok::LParen, "`(`")?;
        let mut params = Vec::new();
        if *self.peek() != Tok::RParen {
            loop {
                let inout = self.eat(&Tok::Inout);
                let (pname, psp) = self.ident("parameter name")?;
                self.expect(Tok::Colon, "`:`")?;
                let ty = self.type_ref()?;
                params.push(Param { name: pname, ty, inout, span: psp });
                if !self.eat(&Tok::Comma) {
                    break;
                }
            }
        }
        self.expect(Tok::RParen, "`)`")?;
        let ret = if self.eat(&Tok::Arrow) { self.type_ref()? } else { TypeRef::Unit };
        let mut requires = Vec::new();
        let mut ensures = Vec::new();
        let mut decreases = None;
        loop {
            if self.eat(&Tok::Requires) {
                requires.push(self.expr()?);
            } else if self.eat(&Tok::Ensures) {
                ensures.push(self.expr()?);
            } else if self.eat(&Tok::Decreases) {
                decreases = Some(self.expr()?);
            } else {
                break;
            }
        }
        let body = if kind == FnKind::Extern { Vec::new() } else { self.block()? };
        Ok(FnDecl { public: false, name, kind, params, ret, requires, ensures, decreases, body, span, opaque: false, declassifies: vec![] })
    }

    fn block(&mut self) -> PResult<Vec<Stmt>> {
        self.expect(Tok::LBrace, "`{`")?;
        let mut stmts = Vec::new();
        while *self.peek() != Tok::RBrace {
            if *self.peek() == Tok::Eof {
                return Err(Diag::error("K0110", self.span(), "unexpected end of file, expected `}`"));
            }
            let s = self.stmt()?;
            stmts.append(&mut self.pre);
            stmts.push(s);
        }
        self.bump();
        Ok(stmts)
    }

    fn pattern(&mut self) -> PResult<Pattern> {
        let (n, _) = self.qident("pattern")?;
        if n == "_" {
            return Ok(Pattern::Wildcard);
        }
        let mut binds = Vec::new();
        if self.eat(&Tok::LParen) {
            if *self.peek() != Tok::RParen {
                loop {
                    let (b, _) = self.ident("binding name")?;
                    binds.push(b);
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
            }
            self.expect(Tok::RParen, "`)`")?;
        }
        Ok(Pattern::Variant { name: n, binds })
    }

    fn stmt(&mut self) -> PResult<Stmt> {
        let span = self.span();
        let kind = match self.peek() {
            Tok::Let | Tok::Var => {
                let mutable = self.bump().tok == Tok::Var;
                let (name, _) = self.ident("variable name")?;
                let ty = if self.eat(&Tok::Colon) { Some(self.type_ref()?) } else { None };
                self.expect(Tok::Assign, "`=`")?;
                let init = self.expr()?;
                StmtKind::Let { name, mutable, ty, init }
            }
            Tok::If => self.if_stmt()?,
            Tok::While => {
                self.bump();
                let cond = self.expr()?;
                let mut invariants = Vec::new();
                let mut decreases = None;
                loop {
                    if self.eat(&Tok::Invariant) {
                        invariants.push(self.expr()?);
                    } else if self.eat(&Tok::Decreases) {
                        // `decreases *`: a loop that may run forever (see ast::is_diverging)
                        if self.peek() == &Tok::Star {
                            let span = self.bump().span;
                            decreases = Some(Expr { kind: ExprKind::Var("*".into()), span });
                        } else {
                            decreases = Some(self.expr()?);
                        }
                    } else {
                        break;
                    }
                }
                let body = self.block()?;
                StmtKind::While { cond, invariants, decreases, body }
            }
            Tok::Match => {
                self.bump();
                let scrut = self.expr()?;
                self.expect(Tok::LBrace, "`{`")?;
                let mut arms = Vec::new();
                while *self.peek() != Tok::RBrace {
                    let pat = self.pattern()?;
                    self.expect(Tok::FatArrow, "`=>`")?;
                    let body = self.block()?;
                    arms.push((pat, body));
                    self.eat(&Tok::Comma);
                }
                self.bump();
                StmtKind::Match { scrut, arms }
            }
            Tok::Return => {
                self.bump();
                if *self.peek() == Tok::RBrace {
                    StmtKind::Return(None)
                } else {
                    StmtKind::Return(Some(self.expr()?))
                }
            }
            Tok::Assert => {
                self.bump();
                StmtKind::Assert(self.expr()?)
            }
            Tok::Ident(_) if *self.peek_at(1) == Tok::Assign => {
                let name = match self.bump().tok {
                    Tok::Ident(s) => s,
                    _ => unreachable!(),
                };
                self.bump();
                let value = self.expr()?;
                StmtKind::Assign { name, value }
            }
            Tok::Ident(_)
                if *self.peek_at(1) == Tok::Dot && matches!(self.peek_at(2), Tok::Ident(_)) && *self.peek_at(3) == Tok::Assign =>
            {
                let name = match self.bump().tok {
                    Tok::Ident(s) => s,
                    _ => unreachable!(),
                };
                self.bump();
                let (field, _) = self.ident("field")?;
                self.bump();
                let value = self.expr()?;
                StmtKind::AssignField { name, field, value }
            }
            Tok::Ident(_) if *self.peek_at(1) == Tok::LBracket && self.index_assign_ahead() => {
                let name = match self.bump().tok {
                    Tok::Ident(s) => s,
                    _ => unreachable!(),
                };
                self.bump();
                let index = self.expr()?;
                self.expect(Tok::RBracket, "`]`")?;
                self.expect(Tok::Assign, "`=`")?;
                let value = self.expr()?;
                StmtKind::AssignIndex { name, index, value }
            }
            _ => {
                let e = self.expr()?;
                if *self.peek() == Tok::Assign {
                    self.bump();
                    let value = self.expr()?;
                    return self.assign_path(e, value, span);
                }
                StmtKind::Expr(e)
            }
        };
        Ok(Stmt { kind, span })
    }

    /// Desugar an assignment to a nested place such as `a.items[i] = v` or
    /// `xs[i].balance = v` into single-step assignments through temporaries:
    /// read the outer values, update the innermost one, write back outwards.
    fn assign_path(&mut self, target: Expr, value: Expr, span: Span) -> PResult<Stmt> {
        enum Step {
            Field(String),
            Index(Expr),
        }
        let mut steps = Vec::new();
        let mut cur = target;
        let root = loop {
            match cur.kind {
                ExprKind::Var(n) if !n.contains('.') => break n,
                ExprKind::Field(b, f) => {
                    steps.push(Step::Field(f));
                    cur = *b;
                }
                ExprKind::Index(b, i) => {
                    steps.push(Step::Index(*i));
                    cur = *b;
                }
                _ => return Err(Diag::error("K0110", cur.span, "the left side of `=` must be a variable, a field or an array element")),
            }
        };
        steps.reverse();
        let mk = |kind: StmtKind| Stmt { kind, span };
        if steps.is_empty() {
            // `(x) = v`
            return Ok(mk(StmtKind::Assign { name: root, value }));
        }
        let var = |n: &str| Expr { kind: ExprKind::Var(n.to_string()), span };
        // evaluate every index once, in order
        let mut fixed = Vec::new();
        for st in steps {
            match st {
                Step::Field(f) => fixed.push(Step::Field(f)),
                Step::Index(i) if matches!(i.kind, ExprKind::Int(_) | ExprKind::Var(_)) => fixed.push(Step::Index(i)),
                Step::Index(i) => {
                    self.temps += 1;
                    let t = format!("__idx{}", self.temps);
                    self.pre.push(mk(StmtKind::Let { name: t.clone(), mutable: false, ty: None, init: i }));
                    fixed.push(Step::Index(var(&t)));
                }
            }
        }
        // holders[k] names the value reached after k steps
        let mut holders = vec![root.clone()];
        for st in &fixed[..fixed.len() - 1] {
            self.temps += 1;
            let t = format!("__place{}", self.temps);
            let base = Box::new(var(holders.last().unwrap()));
            let init = match st {
                Step::Field(f) => Expr { kind: ExprKind::Field(base, f.clone()), span },
                Step::Index(i) => Expr { kind: ExprKind::Index(base, Box::new(i.clone())), span },
            };
            self.pre.push(mk(StmtKind::Let { name: t.clone(), mutable: true, ty: None, init }));
            holders.push(t);
        }
        let assign = |holder: &str, st: &Step, value: Expr| -> StmtKind {
            match st {
                Step::Field(f) => StmtKind::AssignField { name: holder.to_string(), field: f.clone(), value },
                Step::Index(i) => StmtKind::AssignIndex { name: holder.to_string(), index: i.clone(), value },
            }
        };
        // innermost write, then write back outwards; the last one is the statement itself
        let mut value = value;
        for k in (1..fixed.len()).rev() {
            let s = assign(&holders[k], &fixed[k], value);
            self.pre.push(mk(s));
            value = var(&holders[k]);
        }
        Ok(mk(assign(&holders[0], &fixed[0], value)))
    }

    /// Is the upcoming `name[ ... ]` followed by `=`?
    fn index_assign_ahead(&self) -> bool {
        let mut depth = 0i32;
        let mut i = self.pos + 1;
        while i < self.toks.len() {
            match self.toks[i].tok {
                Tok::LBracket => depth += 1,
                Tok::RBracket => {
                    depth -= 1;
                    if depth == 0 {
                        return matches!(self.toks.get(i + 1).map(|t| &t.tok), Some(Tok::Assign));
                    }
                }
                Tok::Eof | Tok::LBrace | Tok::RBrace => return false,
                _ => {}
            }
            i += 1;
        }
        false
    }

    fn if_stmt(&mut self) -> PResult<StmtKind> {
        self.expect(Tok::If, "`if`")?;
        let cond = self.expr()?;
        let then_b = self.block()?;
        let else_b = if self.eat(&Tok::Else) {
            if *self.peek() == Tok::If {
                let span = self.span();
                let k = self.if_stmt()?;
                vec![Stmt { kind: k, span }]
            } else {
                self.block()?
            }
        } else {
            Vec::new()
        };
        Ok(StmtKind::If { cond, then_b, else_b })
    }

    // ---- expressions (precedence climbing) ----
    pub fn expr(&mut self) -> PResult<Expr> {
        self.implies()
    }

    fn implies(&mut self) -> PResult<Expr> {
        let lhs = self.or()?;
        if *self.peek() == Tok::Implies {
            let span = self.bump().span;
            let rhs = self.implies()?; // right-assoc
            return Ok(Expr { kind: ExprKind::Binary(BinOp::Implies, Box::new(lhs), Box::new(rhs)), span });
        }
        Ok(lhs)
    }

    fn or(&mut self) -> PResult<Expr> {
        let mut lhs = self.and()?;
        while *self.peek() == Tok::OrOr {
            let span = self.bump().span;
            let rhs = self.and()?;
            lhs = Expr { kind: ExprKind::Binary(BinOp::Or, Box::new(lhs), Box::new(rhs)), span };
        }
        Ok(lhs)
    }

    fn and(&mut self) -> PResult<Expr> {
        let mut lhs = self.cmp()?;
        while *self.peek() == Tok::AndAnd {
            let span = self.bump().span;
            let rhs = self.cmp()?;
            lhs = Expr { kind: ExprKind::Binary(BinOp::And, Box::new(lhs), Box::new(rhs)), span };
        }
        Ok(lhs)
    }

    fn cmp(&mut self) -> PResult<Expr> {
        let lhs = self.add()?;
        if *self.peek() == Tok::Is {
            let span = self.bump().span;
            let (v, _) = self.qident("variant name")?;
            return Ok(Expr { kind: ExprKind::Is(Box::new(lhs), v), span });
        }
        let op = match self.peek() {
            Tok::Lt => BinOp::Lt,
            Tok::Le => BinOp::Le,
            Tok::Gt => BinOp::Gt,
            Tok::Ge => BinOp::Ge,
            Tok::EqEq => BinOp::Eq,
            Tok::NotEq => BinOp::Ne,
            _ => return Ok(lhs),
        };
        let span = self.bump().span;
        let rhs = self.add()?;
        if matches!(self.peek(), Tok::Lt | Tok::Le | Tok::Gt | Tok::Ge | Tok::EqEq | Tok::NotEq) {
            return Err(Diag::error("K0110", self.span(), "comparison operators cannot be chained; use `&&`")
                .with_hint("write `a <= b && b < c` instead of `a <= b < c`"));
        }
        Ok(Expr { kind: ExprKind::Binary(op, Box::new(lhs), Box::new(rhs)), span })
    }

    fn add(&mut self) -> PResult<Expr> {
        let mut lhs = self.mul()?;
        loop {
            let op = match self.peek() {
                Tok::Plus => BinOp::Add,
                Tok::Minus => BinOp::Sub,
                _ => break,
            };
            let span = self.bump().span;
            let rhs = self.mul()?;
            lhs = Expr { kind: ExprKind::Binary(op, Box::new(lhs), Box::new(rhs)), span };
        }
        Ok(lhs)
    }

    fn mul(&mut self) -> PResult<Expr> {
        let mut lhs = self.unary()?;
        loop {
            let op = match self.peek() {
                Tok::Star => BinOp::Mul,
                Tok::Slash => BinOp::Div,
                Tok::Percent => BinOp::Mod,
                _ => break,
            };
            let span = self.bump().span;
            let rhs = self.unary()?;
            lhs = Expr { kind: ExprKind::Binary(op, Box::new(lhs), Box::new(rhs)), span };
        }
        Ok(lhs)
    }

    fn unary(&mut self) -> PResult<Expr> {
        let span = self.span();
        match self.peek() {
            Tok::Minus => {
                self.bump();
                if let Tok::Int(v) = *self.peek() {
                    if v == i64::MIN {
                        self.bump();
                        return Ok(Expr { kind: ExprKind::Int(i64::MIN), span });
                    }
                }
                let e = self.unary()?;
                Ok(Expr { kind: ExprKind::Unary(UnOp::Neg, Box::new(e)), span })
            }
            Tok::Bang => {
                self.bump();
                let e = self.unary()?;
                Ok(Expr { kind: ExprKind::Unary(UnOp::Not, Box::new(e)), span })
            }
            _ => self.postfix(),
        }
    }

    fn postfix(&mut self) -> PResult<Expr> {
        let mut e = self.primary()?;
        loop {
            match self.peek() {
                Tok::LBracket => {
                    let span = self.bump().span;
                    let idx = self.expr()?;
                    self.expect(Tok::RBracket, "`]`")?;
                    e = Expr { kind: ExprKind::Index(Box::new(e), Box::new(idx)), span };
                }
                Tok::Dot => {
                    let span = self.bump().span;
                    let (f, _) = self.ident("field name")?;
                    e = Expr { kind: ExprKind::Field(Box::new(e), f), span };
                }
                _ => break,
            }
        }
        Ok(e)
    }

    fn primary(&mut self) -> PResult<Expr> {
        let span = self.span();
        let kind = match self.peek() {
            Tok::Int(v) => {
                let v = *v;
                self.bump();
                if v == i64::MIN {
                    return Err(Diag::error("K0102", span, "integer literal does not fit in Int (64-bit)"));
                }
                ExprKind::Int(v)
            }
            Tok::True => {
                self.bump();
                ExprKind::Bool(true)
            }
            Tok::False => {
                self.bump();
                ExprKind::Bool(false)
            }
            Tok::Str(_) => {
                let s = match self.bump().tok {
                    Tok::Str(s) => s,
                    _ => unreachable!(),
                };
                ExprKind::Str(s)
            }
            Tok::LParen => {
                self.bump();
                let e = self.expr()?;
                self.expect(Tok::RParen, "`)`")?;
                return Ok(e);
            }
            Tok::LBracket => {
                self.bump();
                let mut elems = Vec::new();
                if *self.peek() != Tok::RBracket {
                    loop {
                        elems.push(self.expr()?);
                        if !self.eat(&Tok::Comma) {
                            break;
                        }
                    }
                }
                self.expect(Tok::RBracket, "`]`")?;
                ExprKind::ArrayLit(elems)
            }
            Tok::Match => {
                self.bump();
                let scrut = self.expr()?;
                self.expect(Tok::LBrace, "`{`")?;
                let mut arms = Vec::new();
                while *self.peek() != Tok::RBrace {
                    let pat = self.pattern()?;
                    self.expect(Tok::FatArrow, "`=>`")?;
                    let body = self.expr()?;
                    arms.push((pat, body));
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                self.expect(Tok::RBrace, "`}`")?;
                ExprKind::Match(Box::new(scrut), arms)
            }
            Tok::Forall | Tok::Exists => {
                let q = if self.bump().tok == Tok::Forall { Quant::Forall } else { Quant::Exists };
                let (v, _) = self.ident("bound variable")?;
                self.expect(Tok::In, "`in`")?;
                let lo = self.add()?;
                self.expect(Tok::DotDot, "`..`")?;
                let hi = self.add()?;
                self.expect(Tok::Colon, "`:`")?;
                let body = self.expr()?;
                ExprKind::Quant(q, v, Box::new(lo), Box::new(hi), Box::new(body))
            }
            Tok::Ident(_) => {
                let (name, _) = self.qident("name")?;
                let starts_upper = name.rsplit('.').next().unwrap_or(&name).as_bytes().first().is_some_and(u8::is_ascii_uppercase);
                if *self.peek() == Tok::LParen {
                    self.bump();
                    let mut args = Vec::new();
                    if *self.peek() != Tok::RParen {
                        loop {
                            if *self.peek() == Tok::Amp {
                                let asp = self.bump().span;
                                let (v, _) = self.ident("variable name after `&`")?;
                                args.push(Expr { kind: ExprKind::Inout(v), span: asp });
                            } else {
                                args.push(self.expr()?);
                            }
                            if !self.eat(&Tok::Comma) {
                                break;
                            }
                        }
                    }
                    self.expect(Tok::RParen, "`)`")?;
                    ExprKind::Call(name, args)
                } else if *self.peek() == Tok::LBrace
                    && starts_upper
                    && (matches!(self.peek_at(1), Tok::RBrace)
                        || (matches!(self.peek_at(1), Tok::Ident(_)) && *self.peek_at(2) == Tok::Colon))
                {
                    self.bump();
                    let mut fields = Vec::new();
                    while *self.peek() != Tok::RBrace {
                        let (f, _) = self.ident("field name")?;
                        self.expect(Tok::Colon, "`:`")?;
                        let v = self.expr()?;
                        fields.push((f, v));
                        if !self.eat(&Tok::Comma) {
                            break;
                        }
                    }
                    self.expect(Tok::RBrace, "`}`")?;
                    ExprKind::StructLit(name, fields)
                } else {
                    ExprKind::Var(name)
                }
            }
            other => return Err(Diag::error("K0110", span, format!("expected an expression, found {}", describe(other)))),
        };
        Ok(Expr { kind, span })
    }
}

fn describe(t: &Tok) -> String {
    match t {
        Tok::Ident(s) => format!("identifier `{s}`"),
        Tok::Int(v) => format!("integer `{v}`"),
        Tok::Str(_) => "string literal".into(),
        Tok::Eof => "end of file".into(),
        other => format!("`{}`", tok_text(other)),
    }
}

pub fn tok_text(t: &Tok) -> &'static str {
    match t {
        Tok::Fn => "fn",
        Tok::Let => "let",
        Tok::Var => "var",
        Tok::If => "if",
        Tok::Else => "else",
        Tok::While => "while",
        Tok::Return => "return",
        Tok::Requires => "requires",
        Tok::Ensures => "ensures",
        Tok::Invariant => "invariant",
        Tok::Decreases => "decreases",
        Tok::Assert => "assert",
        Tok::True => "true",
        Tok::False => "false",
        Tok::Forall => "forall",
        Tok::Exists => "exists",
        Tok::In => "in",
        Tok::Type => "type",
        Tok::Where => "where",
        Tok::Property => "property",
        Tok::Struct => "struct",
        Tok::Enum => "enum",
        Tok::Match => "match",
        Tok::Spec => "spec",
        Tok::Extern => "extern",
        Tok::Inout => "inout",
        Tok::Amp => "&",
        Tok::Is => "is",
        Tok::Pub => "pub",
        Tok::Import => "import",
        Tok::LParen => "(",
        Tok::RParen => ")",
        Tok::LBrace => "{",
        Tok::RBrace => "}",
        Tok::LBracket => "[",
        Tok::RBracket => "]",
        Tok::Comma => ",",
        Tok::Colon => ":",
        Tok::Arrow => "->",
        Tok::FatArrow => "=>",
        Tok::Assign => "=",
        Tok::EqEq => "==",
        Tok::NotEq => "!=",
        Tok::Lt => "<",
        Tok::Le => "<=",
        Tok::Gt => ">",
        Tok::Ge => ">=",
        Tok::Plus => "+",
        Tok::Minus => "-",
        Tok::Star => "*",
        Tok::Slash => "/",
        Tok::Percent => "%",
        Tok::Bang => "!",
        Tok::AndAnd => "&&",
        Tok::OrOr => "||",
        Tok::Implies => "==>",
        Tok::DotDot => "..",
        Tok::Dot => ".",
        _ => "?",
    }
}
