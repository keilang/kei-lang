use crate::diag::Span;

#[derive(Debug, Clone, PartialEq)]
pub enum TypeRef {
    Int,
    Bool,
    Io,
    Str,
    Unit,
    /// A named refinement alias, e.g. `Port`.
    Named(String),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
    And,
    Or,
    Implies,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Quant {
    Forall,
    Exists,
}

#[derive(Debug, Clone)]
pub enum ExprKind {
    Int(i64),
    Bool(bool),
    Str(String),
    Var(String),
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
    /// forall i in lo..hi: body
    Quant(Quant, String, Box<Expr>, Box<Expr>, Box<Expr>),
}

#[derive(Debug, Clone)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum StmtKind {
    Let { name: String, mutable: bool, ty: Option<TypeRef>, init: Expr },
    Assign { name: String, value: Expr },
    If { cond: Expr, then_b: Vec<Stmt>, else_b: Vec<Stmt> },
    While { cond: Expr, invariants: Vec<Expr>, decreases: Option<Expr>, body: Vec<Stmt> },
    Return(Option<Expr>),
    Assert(Expr),
    Expr(Expr),
}

#[derive(Debug, Clone)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Param {
    pub name: String,
    pub ty: TypeRef,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FnKind {
    Function,
    Property,
}

#[derive(Debug, Clone)]
pub struct FnDecl {
    pub name: String,
    pub kind: FnKind,
    pub params: Vec<Param>,
    pub ret: TypeRef,
    pub requires: Vec<Expr>,
    pub ensures: Vec<Expr>,
    pub body: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct TypeAlias {
    pub name: String,
    pub base: TypeRef,
    /// Predicate over `self`.
    pub pred: Expr,
    pub span: Span,
}

#[derive(Debug, Clone, Default)]
pub struct Program {
    pub types: Vec<TypeAlias>,
    pub fns: Vec<FnDecl>,
}

impl Program {
    pub fn find_fn(&self, name: &str) -> Option<&FnDecl> {
        self.fns.iter().find(|f| f.name == name)
    }
    pub fn find_type(&self, name: &str) -> Option<&TypeAlias> {
        self.types.iter().find(|t| t.name == name)
    }
    /// Resolve a type to its base (non-alias) type.
    pub fn base(&self, t: &TypeRef) -> TypeRef {
        match t {
            TypeRef::Named(n) => match self.find_type(n) {
                Some(a) => self.base(&a.base),
                None => t.clone(),
            },
            other => other.clone(),
        }
    }
}
