use crate::ast::*;
use crate::diag::{Diag, Span};
use crate::lexer::{Tok, Token};

pub struct Parser {
    toks: Vec<Token>,
    pos: usize,
}

type PResult<T> = Result<T, Diag>;

impl Parser {
    pub fn new(toks: Vec<Token>) -> Self {
        Parser { toks, pos: 0 }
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
        let t = self.toks[self.pos].clone();
        if self.pos < self.toks.len() - 1 {
            self.pos += 1;
        }
        t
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
            Err(Diag::error(
                "K0110",
                self.span(),
                format!("expected {what}, found {}", describe(self.peek())),
            ))
        }
    }
    fn ident(&mut self, what: &str) -> PResult<(String, Span)> {
        let sp = self.span();
        match self.peek().clone() {
            Tok::Ident(s) => {
                self.bump();
                Ok((s, sp))
            }
            other => Err(Diag::error("K0110", sp, format!("expected {what}, found {}", describe(&other)))),
        }
    }

    pub fn program(&mut self) -> PResult<Program> {
        let mut p = Program::default();
        loop {
            match self.peek() {
                Tok::Eof => break,
                Tok::Fn => p.fns.push(self.fn_decl(FnKind::Function)?),
                Tok::Property => p.fns.push(self.fn_decl(FnKind::Property)?),
                Tok::Type => p.types.push(self.type_alias()?),
                other => {
                    return Err(Diag::error(
                        "K0110",
                        self.span(),
                        format!("expected `fn`, `property` or `type` at top level, found {}", describe(other)),
                    ))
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
        Ok(TypeAlias { name, base, pred, span })
    }

    fn type_ref(&mut self) -> PResult<TypeRef> {
        let (n, _) = self.ident("type")?;
        Ok(match n.as_str() {
            "Int" => TypeRef::Int,
            "Bool" => TypeRef::Bool,
            "Io" => TypeRef::Io,
            "String" => TypeRef::Str,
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
                let (pname, psp) = self.ident("parameter name")?;
                self.expect(Tok::Colon, "`:`")?;
                let ty = self.type_ref()?;
                params.push(Param { name: pname, ty, span: psp });
                if !self.eat(&Tok::Comma) {
                    break;
                }
            }
        }
        self.expect(Tok::RParen, "`)`")?;
        let ret = if self.eat(&Tok::Arrow) { self.type_ref()? } else { TypeRef::Unit };
        let mut requires = Vec::new();
        let mut ensures = Vec::new();
        loop {
            if self.eat(&Tok::Requires) {
                requires.push(self.expr()?);
            } else if self.eat(&Tok::Ensures) {
                ensures.push(self.expr()?);
            } else {
                break;
            }
        }
        let body = self.block()?;
        Ok(FnDecl { name, kind, params, ret, requires, ensures, body, span })
    }

    fn block(&mut self) -> PResult<Vec<Stmt>> {
        self.expect(Tok::LBrace, "`{`")?;
        let mut stmts = Vec::new();
        while *self.peek() != Tok::RBrace {
            if *self.peek() == Tok::Eof {
                return Err(Diag::error("K0110", self.span(), "unexpected end of file, expected `}`"));
            }
            stmts.push(self.stmt()?);
        }
        self.bump();
        Ok(stmts)
    }

    fn stmt(&mut self) -> PResult<Stmt> {
        let span = self.span();
        let kind = match self.peek().clone() {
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
                        decreases = Some(self.expr()?);
                    } else {
                        break;
                    }
                }
                let body = self.block()?;
                StmtKind::While { cond, invariants, decreases, body }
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
            Tok::Ident(name) if *self.peek_at(1) == Tok::Assign => {
                self.bump();
                self.bump();
                let value = self.expr()?;
                StmtKind::Assign { name, value }
            }
            _ => StmtKind::Expr(self.expr()?),
        };
        Ok(Stmt { kind, span })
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
            _ => self.primary(),
        }
    }

    fn primary(&mut self) -> PResult<Expr> {
        let span = self.span();
        let kind = match self.peek().clone() {
            Tok::Int(v) => {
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
            Tok::Str(s) => {
                self.bump();
                ExprKind::Str(s)
            }
            Tok::LParen => {
                self.bump();
                let e = self.expr()?;
                self.expect(Tok::RParen, "`)`")?;
                return Ok(e);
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
            Tok::Ident(name) => {
                self.bump();
                if *self.peek() == Tok::LParen {
                    self.bump();
                    let mut args = Vec::new();
                    if *self.peek() != Tok::RParen {
                        loop {
                            args.push(self.expr()?);
                            if !self.eat(&Tok::Comma) {
                                break;
                            }
                        }
                    }
                    self.expect(Tok::RParen, "`)`")?;
                    ExprKind::Call(name, args)
                } else {
                    ExprKind::Var(name)
                }
            }
            other => {
                return Err(Diag::error("K0110", span, format!("expected an expression, found {}", describe(&other))))
            }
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

fn tok_text(t: &Tok) -> &'static str {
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
        Tok::LParen => "(",
        Tok::RParen => ")",
        Tok::LBrace => "{",
        Tok::RBrace => "}",
        Tok::Comma => ",",
        Tok::Colon => ":",
        Tok::Arrow => "->",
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
        _ => "?",
    }
}
