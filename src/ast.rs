use crate::diag::Span;

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TypeRef {
    Int,
    Bool,
    Io,
    Str,
    Unit,
    /// A refinement alias, struct, or enum.
    Named(String),
    /// Value-semantics array `[T]`.
    Array(Box<TypeRef>),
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
pub enum Pattern {
    /// `Variant(a, b)` or `Variant`
    Variant { name: String, binds: Vec<String> },
    /// `_`
    Wildcard,
}

#[derive(Debug, Clone)]
pub enum ExprKind {
    Int(i64),
    Bool(bool),
    Str(String),
    Var(String),
    Unary(UnOp, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    /// Function call, enum constructor, or builtin (`len`, `array`, `println`).
    Call(String, Vec<Expr>),
    /// forall i in lo..hi: body
    Quant(Quant, String, Box<Expr>, Box<Expr>, Box<Expr>),
    ArrayLit(Vec<Expr>),
    Index(Box<Expr>, Box<Expr>),
    Field(Box<Expr>, String),
    StructLit(String, Vec<(String, Expr)>),
    /// `e is Variant`
    Is(Box<Expr>, String),
    Match(Box<Expr>, Vec<(Pattern, Expr)>),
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
    AssignIndex { name: String, index: Expr, value: Expr },
    AssignField { name: String, field: String, value: Expr },
    If { cond: Expr, then_b: Vec<Stmt>, else_b: Vec<Stmt> },
    While { cond: Expr, invariants: Vec<Expr>, decreases: Option<Expr>, body: Vec<Stmt> },
    Match { scrut: Expr, arms: Vec<(Pattern, Vec<Stmt>)> },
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
    /// Ghost function usable only in specifications.
    Spec,
}

#[derive(Debug, Clone)]
pub struct FnDecl {
    pub public: bool,
    pub name: String,
    pub kind: FnKind,
    pub params: Vec<Param>,
    pub ret: TypeRef,
    pub requires: Vec<Expr>,
    pub ensures: Vec<Expr>,
    pub body: Vec<Stmt>,
    pub span: Span,
}

impl FnDecl {
    /// Body of the form `{ return e }`: may be inlined into specifications.
    pub fn expr_body(&self) -> Option<&Expr> {
        match self.body.as_slice() {
            [Stmt { kind: StmtKind::Return(Some(e)), .. }] => Some(e),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TypeAlias {
    pub public: bool,
    pub name: String,
    pub base: TypeRef,
    /// Predicate over `self`.
    pub pred: Expr,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct StructDecl {
    pub public: bool,
    pub name: String,
    pub fields: Vec<(String, TypeRef)>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Variant {
    pub name: String,
    pub fields: Vec<TypeRef>,
}

#[derive(Debug, Clone)]
pub struct EnumDecl {
    pub public: bool,
    pub name: String,
    pub variants: Vec<Variant>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Import {
    pub path: String,
    /// local name used to qualify references (`alias.name`)
    pub alias: String,
    pub span: Span,
}

#[derive(Debug, Clone, Default)]
pub struct Program {
    pub imports: Vec<Import>,
    pub types: Vec<TypeAlias>,
    pub structs: Vec<StructDecl>,
    pub enums: Vec<EnumDecl>,
    pub fns: Vec<FnDecl>,
}

impl Program {
    pub fn find_fn(&self, name: &str) -> Option<&FnDecl> {
        self.fns.iter().find(|f| f.name == name)
    }
    pub fn find_type(&self, name: &str) -> Option<&TypeAlias> {
        self.types.iter().find(|t| t.name == name)
    }
    pub fn find_struct(&self, name: &str) -> Option<&StructDecl> {
        self.structs.iter().find(|t| t.name == name)
    }
    pub fn find_enum(&self, name: &str) -> Option<&EnumDecl> {
        self.enums.iter().find(|t| t.name == name)
    }
    /// The enum and variant that a constructor name refers to.
    pub fn find_variant(&self, name: &str) -> Option<(&EnumDecl, usize)> {
        for e in &self.enums {
            if let Some(i) = e.variants.iter().position(|v| v.name == name) {
                return Some((e, i));
            }
        }
        None
    }
    /// Resolve refinement aliases to their underlying type (structurally).
    pub fn base(&self, t: &TypeRef) -> TypeRef {
        match t {
            TypeRef::Named(n) => match self.find_type(n) {
                Some(a) => self.base(&a.base),
                None => t.clone(),
            },
            TypeRef::Array(e) => TypeRef::Array(Box::new(self.base(e))),
            other => other.clone(),
        }
    }
    /// Does a value of this type (transitively) contain a reference-counted array?
    pub fn has_rc(&self, t: &TypeRef) -> bool {
        match self.base(t) {
            TypeRef::Array(_) => true,
            TypeRef::Named(n) => {
                if let Some(s) = self.find_struct(&n) {
                    s.fields.iter().any(|(_, ft)| self.has_rc(ft))
                } else if let Some(e) = self.find_enum(&n) {
                    e.variants.iter().any(|v| v.fields.iter().any(|ft| self.has_rc(ft)))
                } else {
                    false
                }
            }
            _ => false,
        }
    }
}

pub fn type_name(t: &TypeRef) -> String {
    match t {
        TypeRef::Int => "Int".into(),
        TypeRef::Bool => "Bool".into(),
        TypeRef::Io => "Io".into(),
        TypeRef::Str => "String".into(),
        TypeRef::Unit => "()".into(),
        TypeRef::Named(n) => n.clone(),
        TypeRef::Array(e) => format!("[{}]", type_name(e)),
    }
}
