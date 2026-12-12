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
    /// `&x`: a variable passed to an `inout` parameter
    Inout(String),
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
    /// `inout`: the callee may change the caller's variable in place
    pub inout: bool,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FnKind {
    Function,
    Property,
    /// Ghost function usable only in specifications.
    Spec,
    /// Implemented by the runtime (standard library only). Its contract is
    /// trusted and appears in the certificate's trusted base.
    Extern,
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
    /// Termination measure of a recursive function.
    pub decreases: Option<Expr>,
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
            TypeRef::Array(_) | TypeRef::Str => true,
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
        TypeRef::Str => "Str".into(),
        TypeRef::Unit => "()".into(),
        TypeRef::Named(n) => n.clone(),
        TypeRef::Array(e) => format!("[{}]", type_name(e)),
    }
}

/// Functions that take part in recursion, mapped to the id of their strongly
/// connected component in the call graph (mutually recursive functions share
/// an id).
pub fn recursion_groups(prog: &Program) -> std::collections::HashMap<String, usize> {
    use std::collections::HashMap;
    let mut calls: HashMap<String, Vec<String>> = HashMap::new();
    for f in &prog.fns {
        let seen = std::cell::RefCell::new(Vec::new());
        let rec = |k: crate::names::Kind, n: &str| {
            if k == crate::names::Kind::Callee && prog.find_fn(n).is_some() {
                seen.borrow_mut().push(n.to_string());
            }
            n.to_string()
        };
        crate::names::map_stmts(&f.body, &rec);
        for e in f.requires.iter().chain(&f.ensures).chain(f.decreases.iter()) {
            crate::names::map_expr(e, &rec);
        }
        calls.insert(f.name.clone(), seen.into_inner());
    }
    // Tarjan's algorithm
    struct T<'a> {
        calls: &'a HashMap<String, Vec<String>>,
        index: HashMap<String, usize>,
        low: HashMap<String, usize>,
        stack: Vec<String>,
        on: std::collections::HashSet<String>,
        next: usize,
        out: HashMap<String, usize>,
        group: usize,
    }
    fn visit(t: &mut T, v: &str) {
        t.index.insert(v.to_string(), t.next);
        t.low.insert(v.to_string(), t.next);
        t.next += 1;
        t.stack.push(v.to_string());
        t.on.insert(v.to_string());
        let succ = t.calls.get(v).cloned().unwrap_or_default();
        for w in &succ {
            if !t.index.contains_key(w) {
                visit(t, w);
                let lw = t.low[w];
                let lv = t.low.get_mut(v).unwrap();
                *lv = (*lv).min(lw);
            } else if t.on.contains(w) {
                let iw = t.index[w];
                let lv = t.low.get_mut(v).unwrap();
                *lv = (*lv).min(iw);
            }
        }
        if t.low[v] == t.index[v] {
            let mut comp = Vec::new();
            loop {
                let w = t.stack.pop().unwrap();
                t.on.remove(&w);
                comp.push(w.clone());
                if w == v {
                    break;
                }
            }
            let self_loop = t.calls.get(v).map(|c| c.iter().any(|x| x == v)).unwrap_or(false);
            if comp.len() > 1 || self_loop {
                for w in comp {
                    t.out.insert(w, t.group);
                }
                t.group += 1;
            }
        }
    }
    let mut t = T {
        calls: &calls,
        index: HashMap::new(),
        low: HashMap::new(),
        stack: Vec::new(),
        on: Default::default(),
        next: 0,
        out: HashMap::new(),
        group: 0,
    };
    for f in &prog.fns {
        if !t.index.contains_key(&f.name) {
            visit(&mut t, &f.name);
        }
    }
    t.out
}

/// `decreases *` on a loop: the loop may run forever, so its termination is
/// not proved. The parser stores it as the variable `*`, which no identifier
/// can spell. Only allowed in functions that take `Io` (K0218): those are
/// never called from specifications, so partial correctness is sound.
pub fn is_diverging(d: &Expr) -> bool {
    matches!(&d.kind, ExprKind::Var(n) if n == "*")
}
