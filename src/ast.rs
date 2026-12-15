use crate::diag::Span;

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TypeRef {
    Int,
    /// A finite IEEE 754 binary64 value (roadmap L5c, ADR 0033).
    F64,
    Bool,
    Io,
    /// A capability narrower than `Io` (`Fs`, `Net`, ...; ADR 0029). Like
    /// `Io` it has no run-time value.
    Cap(String),
    Str,
    Unit,
    /// A refinement alias, struct, or enum.
    Named(String),
    /// Value-semantics array `[T]`.
    Array(Box<TypeRef>),
    /// A channel of a scope, or one of its ends, carrying values of the
    /// type (roadmap C2, ADR 0034).
    Chan(ChanEnd, Box<TypeRef>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ChanEnd {
    /// `Chan<T>`: the channel itself, bound in the scope's body
    Both,
    /// `Send<T>`: a task parameter that sends
    Send,
    /// `Recv<T>`: a task parameter that receives
    Recv,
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
    /// A floating-point literal, rounded to the nearest F64.
    Float(f64),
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
    /// `s.spawn(f, x)` (roadmap C1): run the call `f(x)` as a task of the
    /// scope `s`. The verifier reads it as the call itself.
    Spawn(String, Box<Expr>),
    /// `t.await`: the result of the task `t`. When the task's scope can
    /// cancel it, the result is the named Option instance (`None` if the
    /// task never ran).
    Await(String, Option<String>),
    /// `s.channel(n)` (roadmap C2): a channel of the scope `s` that holds up
    /// to n values; only the value of a `let` with a `Chan<T>` type.
    Channel(String, Box<Expr>),
    /// `c.send(v)` on a `Send<T>` end: false when no one can receive it.
    Send(String, Box<Expr>),
    /// `c.recv()`: the named Option instance, None once the channel is
    /// closed and empty.
    Recv(String, String),
}

#[derive(Debug, Clone)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum StmtKind {
    Let {
        name: String,
        mutable: bool,
        ty: Option<TypeRef>,
        init: Expr,
    },
    Assign {
        name: String,
        value: Expr,
    },
    AssignIndex {
        name: String,
        index: Expr,
        value: Expr,
    },
    AssignField {
        name: String,
        field: String,
        value: Expr,
    },
    If {
        cond: Expr,
        then_b: Vec<Stmt>,
        else_b: Vec<Stmt>,
    },
    While {
        cond: Expr,
        invariants: Vec<Expr>,
        decreases: Option<Expr>,
        body: Vec<Stmt>,
    },
    Match {
        scrut: Expr,
        arms: Vec<(Pattern, Vec<Stmt>)>,
    },
    Return(Option<Expr>),
    Assert(Expr),
    /// `reveal f` (roadmap V5): from here on, the prover may unfold the
    /// opaque spec fn `f`.
    Reveal(String),
    Expr(Expr),
    /// `scope s { ... }` (roadmap C1): every task spawned on `s` has
    /// finished when the block ends.
    Scope {
        name: String,
        body: Vec<Stmt>,
    },
    /// `s.cancel()`: tasks of `s` that have not started never run.
    Cancel(String),
    /// `select { ... }` (roadmap C2): waits until one arm can go on and runs
    /// it. Each arm's head is a statement whose value is a `send` or `recv`
    /// (a `let` binds its result); `after` is the arm that runs once the
    /// time has passed.
    Select {
        arms: Vec<(Stmt, Vec<Stmt>)>,
        after: Option<After>,
    },
}

/// `after_millis(clock, ms) => { body }` in a `select`.
#[derive(Debug, Clone)]
pub struct After {
    pub clock: Expr,
    pub ms: Expr,
    pub body: Vec<Stmt>,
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
    /// A proof (roadmap V5): verified like a function, called as a statement
    /// for its `ensures`, and erased from the program.
    Lemma,
    /// An acceptance example (roadmap X7): a property without parameters
    /// whose `assert`s must follow from the contracts of what it calls.
    Example,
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
    /// `opaque spec fn` (roadmap V5): the prover sees the definition only
    /// after `reveal`.
    pub opaque: bool,
    /// Where the body makes a secret public with `declassify(x)` (roadmap
    /// S6, ADR 0064). The front end has erased `Secret<T>`, so `declassify`
    /// is the identity here; the certificate lists these for review.
    pub declassifies: Vec<Span>,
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
    pub protocols: Vec<Protocol>,
    pub actors: Vec<Actor>,
}

/// A `protocol` (roadmap V7, ADR 0039). The Kei front end turns it into
/// ordinary declarations and lists them here for the explorer
/// (`kei check-protocol`): the struct of the state variables, the function
/// that returns the initial state, the actions and the invariants.
#[derive(Debug, Clone)]
pub struct Protocol {
    pub name: String,
    pub state: String,
    pub init: String,
    pub actions: Vec<ProtoAction>,
    pub invariants: Vec<ProtoInvariant>,
    pub span: Span,
}

/// An action: the function `P@a`, whose parameters are the state variables
/// (inout) and then `params`. Its requires are, in order: one per range
/// parameter that keeps it in its range, one call per invariant of the
/// protocol (the action is proved assuming them), and its guards.
#[derive(Debug, Clone)]
pub struct ProtoAction {
    pub label: String,
    pub func: String,
    pub params: Vec<ProtoParam>,
}

/// An action parameter: a `Bool` or an enum without fields (every value is
/// tried), or an `Int` in `lo..hi`, whose bounds are spec fns over the
/// state and the earlier parameters.
#[derive(Debug, Clone)]
pub struct ProtoParam {
    pub name: String,
    pub range: Option<(String, String)>,
}

#[derive(Debug, Clone)]
pub struct ProtoInvariant {
    pub label: String,
    pub func: String,
}

/// An `actor P implements Q` (roadmap V8, ADR 0040). The Kei front end
/// turns it into ordinary declarations: the struct of its state, the
/// function that returns the initial state, `view` (the spec fn that maps
/// a state to a state of the protocol), the actions and the invariants.
/// Each action `A@a` takes the state (inout) and then the parameters of the
/// protocol's action `a`; the verifier proves that it changes the view as
/// the protocol's action changes the protocol's state.
#[derive(Debug, Clone)]
pub struct Actor {
    pub name: String,
    pub protocol: String,
    pub state: String,
    pub init: String,
    pub view: String,
    pub actions: Vec<ActorAction>,
    pub invariants: Vec<ProtoInvariant>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct ActorAction {
    pub label: String,
    pub func: String,
}

impl ProtoAction {
    /// The number of requires before the action's guards (see above).
    pub fn generated_requires(&self, invariants: usize) -> usize {
        self.params.iter().filter(|p| p.range.is_some()).count() + invariants
    }
}

impl Program {
    /// The protocol an actor implements: the one whose state is the type of
    /// the actor's view (names are qualified, unlike the protocol's name).
    pub fn protocol_of(&self, a: &Actor) -> Option<&Protocol> {
        let ret = &self.find_fn(&a.view)?.ret;
        self.protocols.iter().find(|p| matches!(ret, TypeRef::Named(n) if *n == p.state))
    }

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
    #[allow(dead_code)]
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

/// The capabilities narrower than `Io` (ADR 0029).
pub const CAPS: [&str; 7] = ["Fs", "Net", "Clock", "Rand", "Env", "Proc", "Console"];

/// Whether `s` spells a narrow capability or a set of them: the Kei front
/// end writes a named set (`capability Server = Net + Clock`) as its
/// members joined by `+`, e.g. "Net+Clock" (ADR 0057).
pub fn is_cap_name(s: &str) -> bool {
    !s.is_empty() && s.split('+').all(|m| CAPS.contains(&m))
}

/// The members of a narrow capability or set ("Net+Clock" → Net, Clock).
pub fn cap_members(s: &str) -> impl Iterator<Item = &str> {
    s.split('+')
}

impl TypeRef {
    /// `Io` or a narrower capability: a parameter without a run-time value.
    pub fn is_cap(&self) -> bool {
        matches!(self, TypeRef::Io | TypeRef::Cap(_))
    }

    /// A channel or one of its ends (roadmap C2). Its ends are capabilities
    /// too, but unlike `Io` they have a run-time value.
    pub fn is_chan(&self) -> bool {
        matches!(self, TypeRef::Chan(..))
    }
}

/// A Kei literal for a finite F64 that reads back as the same value: the
/// shortest round-trip digits, always with a fraction (`1.0`, `1.0e300`).
pub fn float_lit(v: f64) -> String {
    let s = format!("{v:?}");
    if s.contains('.') {
        return s;
    }
    match s.find('e') {
        Some(i) => format!("{}.0{}", &s[..i], &s[i..]),
        None => format!("{s}.0"),
    }
}

pub fn type_name(t: &TypeRef) -> String {
    match t {
        TypeRef::Int => "Int".into(),
        TypeRef::F64 => "F64".into(),
        TypeRef::Bool => "Bool".into(),
        TypeRef::Io => "Io".into(),
        TypeRef::Cap(c) => c.clone(),
        TypeRef::Str => "Str".into(),
        TypeRef::Unit => "()".into(),
        TypeRef::Named(n) => n.clone(),
        TypeRef::Array(e) => format!("[{}]", type_name(e)),
        TypeRef::Chan(end, e) => format!("{}<{}>", chan_head(*end), type_name(e)),
    }
}

pub fn chan_head(end: ChanEnd) -> &'static str {
    match end {
        ChanEnd::Both => "Chan",
        ChanEnd::Send => "Send",
        ChanEnd::Recv => "Recv",
    }
}

/// The functions each function calls directly (indices into `prog.fns`),
/// from its body and its contracts.
pub fn call_graph(prog: &Program) -> Vec<Vec<usize>> {
    use std::collections::HashMap;
    let n = prog.fns.len();
    let mut name_to_idx: HashMap<&str, usize> = HashMap::with_capacity(n);
    for (i, f) in prog.fns.iter().enumerate() {
        name_to_idx.insert(f.name.as_str(), i);
    }

    fn visit_expr(e: &Expr, name_to_idx: &HashMap<&str, usize>, out: &mut Vec<usize>) {
        match &e.kind {
            ExprKind::Call(name, args) => {
                if let Some(&idx) = name_to_idx.get(name.as_str()) {
                    out.push(idx);
                }
                for a in args {
                    visit_expr(a, name_to_idx, out);
                }
            }
            ExprKind::Unary(_, x)
            | ExprKind::Field(x, _)
            | ExprKind::Is(x, _)
            | ExprKind::Spawn(_, x)
            | ExprKind::Channel(_, x)
            | ExprKind::Send(_, x) => visit_expr(x, name_to_idx, out),
            ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => {
                visit_expr(a, name_to_idx, out);
                visit_expr(b, name_to_idx, out);
            }
            ExprKind::Quant(_, _, lo, hi, body) => {
                visit_expr(lo, name_to_idx, out);
                visit_expr(hi, name_to_idx, out);
                visit_expr(body, name_to_idx, out);
            }
            ExprKind::ArrayLit(xs) => {
                for a in xs {
                    visit_expr(a, name_to_idx, out);
                }
            }
            ExprKind::StructLit(_, fs) => {
                for (_, a) in fs {
                    visit_expr(a, name_to_idx, out);
                }
            }
            ExprKind::Match(s, arms) => {
                visit_expr(s, name_to_idx, out);
                for (_, a) in arms {
                    visit_expr(a, name_to_idx, out);
                }
            }
            ExprKind::Int(_)
            | ExprKind::Float(_)
            | ExprKind::Bool(_)
            | ExprKind::Str(_)
            | ExprKind::Var(_)
            | ExprKind::Inout(_)
            | ExprKind::Await(..)
            | ExprKind::Recv(..) => {}
        }
    }

    fn visit_stmts(ss: &[Stmt], name_to_idx: &HashMap<&str, usize>, out: &mut Vec<usize>) {
        for s in ss {
            match &s.kind {
                StmtKind::Let { init, .. } | StmtKind::Assign { value: init, .. } | StmtKind::AssignField { value: init, .. } => {
                    visit_expr(init, name_to_idx, out);
                }
                StmtKind::AssignIndex { index, value, .. } => {
                    visit_expr(index, name_to_idx, out);
                    visit_expr(value, name_to_idx, out);
                }
                StmtKind::If { cond, then_b, else_b } => {
                    visit_expr(cond, name_to_idx, out);
                    visit_stmts(then_b, name_to_idx, out);
                    visit_stmts(else_b, name_to_idx, out);
                }
                StmtKind::While { cond, invariants, decreases, body } => {
                    visit_expr(cond, name_to_idx, out);
                    for inv in invariants {
                        visit_expr(inv, name_to_idx, out);
                    }
                    if let Some(d) = decreases {
                        visit_expr(d, name_to_idx, out);
                    }
                    visit_stmts(body, name_to_idx, out);
                }
                StmtKind::Match { scrut, arms } => {
                    visit_expr(scrut, name_to_idx, out);
                    for (_, b) in arms {
                        visit_stmts(b, name_to_idx, out);
                    }
                }
                StmtKind::Return(Some(e)) | StmtKind::Assert(e) | StmtKind::Expr(e) => visit_expr(e, name_to_idx, out),
                StmtKind::Return(None) => {}
                StmtKind::Scope { body, .. } => visit_stmts(body, name_to_idx, out),
                StmtKind::Select { arms, after } => {
                    for (h, b) in arms {
                        visit_stmts(std::slice::from_ref(h), name_to_idx, out);
                        visit_stmts(b, name_to_idx, out);
                    }
                    if let Some(a) = after {
                        visit_expr(&a.ms, name_to_idx, out);
                        visit_stmts(&a.body, name_to_idx, out);
                    }
                }
                StmtKind::Cancel(_) | StmtKind::Reveal(_) => {}
            }
        }
    }

    let mut calls: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (i, f) in prog.fns.iter().enumerate() {
        visit_stmts(&f.body, &name_to_idx, &mut calls[i]);
        for e in f.requires.iter().chain(&f.ensures).chain(f.decreases.iter()) {
            visit_expr(e, &name_to_idx, &mut calls[i]);
        }
    }

    calls
}

/// Functions that take part in recursion, mapped to the id of their strongly
/// connected component in the call graph (mutually recursive functions share
/// an id).
pub fn recursion_groups(prog: &Program) -> std::collections::HashMap<String, usize> {
    use std::collections::HashMap;
    let n = prog.fns.len();
    let calls = call_graph(prog);

    // Tarjan's algorithm over 0..n
    struct T<'a> {
        calls: &'a [Vec<usize>],
        index: Vec<usize>,
        low: Vec<usize>,
        stack: Vec<usize>,
        on: Vec<bool>,
        next: usize,
        groups: Vec<Option<usize>>,
        group: usize,
    }
    fn visit(t: &mut T, v: usize) {
        t.index[v] = t.next;
        t.low[v] = t.next;
        t.next += 1;
        t.stack.push(v);
        t.on[v] = true;
        for &w in &t.calls[v] {
            if t.index[w] == usize::MAX {
                visit(t, w);
                t.low[v] = t.low[v].min(t.low[w]);
            } else if t.on[w] {
                t.low[v] = t.low[v].min(t.index[w]);
            }
        }
        if t.low[v] == t.index[v] {
            let mut comp = Vec::new();
            loop {
                let w = t.stack.pop().unwrap();
                t.on[w] = false;
                comp.push(w);
                if w == v {
                    break;
                }
            }
            let self_loop = t.calls[v].contains(&v);
            if comp.len() > 1 || self_loop {
                for w in comp {
                    t.groups[w] = Some(t.group);
                }
                t.group += 1;
            }
        }
    }
    let mut t = T {
        calls: &calls,
        index: vec![usize::MAX; n],
        low: vec![0; n],
        stack: Vec::new(),
        on: vec![false; n],
        next: 0,
        groups: vec![None; n],
        group: 0,
    };
    for i in 0..n {
        if t.index[i] == usize::MAX {
            visit(&mut t, i);
        }
    }
    let mut out = HashMap::new();
    for (i, g) in t.groups.into_iter().enumerate() {
        if let Some(gid) = g {
            out.insert(prog.fns[i].name.clone(), gid);
        }
    }
    out
}

/// Index items by name. A repeated name resolves to its first declaration, like
/// `Program::find_*` (duplicates are reported by the type checker).
pub fn index_by_name<'a, T>(items: &'a [T], name: impl Fn(&'a T) -> &'a str) -> std::collections::HashMap<&'a str, &'a T> {
    let mut m = std::collections::HashMap::new();
    for x in items {
        m.entry(name(x)).or_insert(x);
    }
    m
}

/// Constructor name -> (enum, variant index), first declaration wins.
pub fn index_variants(enums: &[EnumDecl]) -> std::collections::HashMap<&str, (&EnumDecl, usize)> {
    let mut m = std::collections::HashMap::new();
    for e in enums {
        for (i, v) in e.variants.iter().enumerate() {
            m.entry(v.name.as_str()).or_insert((e, i));
        }
    }
    m
}

/// `decreases *` on a loop: the loop may run forever, so its termination is
/// not proved. The parser stores it as the variable `*`, which no identifier
/// can spell. Only allowed in functions that take `Io` (K0218): those are
/// never called from specifications, so partial correctness is sound.
pub fn is_diverging(d: &Expr) -> bool {
    matches!(&d.kind, ExprKind::Var(n) if n == "*")
}

/// Calls `f` on each direct subexpression of `e`.
pub fn for_each_child(e: &Expr, f: &mut dyn FnMut(&Expr)) {
    use ExprKind as K;
    match &e.kind {
        K::Unary(_, x) | K::Field(x, _) | K::Is(x, _) | K::Spawn(_, x) | K::Channel(_, x) | K::Send(_, x) => f(x),
        K::Binary(_, x, y) | K::Index(x, y) => {
            f(x);
            f(y);
        }
        K::Call(_, xs) | K::ArrayLit(xs) => xs.iter().for_each(&mut *f),
        K::Quant(_, _, lo, hi, b) => {
            f(lo);
            f(hi);
            f(b);
        }
        K::StructLit(_, fs) => fs.iter().for_each(|(_, x)| f(x)),
        K::Match(s, arms) => {
            f(s);
            arms.iter().for_each(|(_, x)| f(x));
        }
        _ => {}
    }
}

/// Calls `f` on each expression at the top of the statements (and of the
/// statements nested in them); `f` descends into subexpressions itself.
pub fn for_each_expr(stmts: &[Stmt], f: &mut dyn FnMut(&Expr)) {
    for s in stmts {
        match &s.kind {
            StmtKind::Let { init, .. } => f(init),
            StmtKind::Assign { value, .. } | StmtKind::AssignField { value, .. } => f(value),
            StmtKind::AssignIndex { index, value, .. } => {
                f(index);
                f(value);
            }
            StmtKind::If { cond, then_b, else_b } => {
                f(cond);
                for_each_expr(then_b, f);
                for_each_expr(else_b, f);
            }
            StmtKind::While { cond, body, .. } => {
                f(cond);
                for_each_expr(body, f);
            }
            StmtKind::Match { scrut, arms } => {
                f(scrut);
                arms.iter().for_each(|(_, b)| for_each_expr(b, f));
            }
            StmtKind::Return(Some(e)) | StmtKind::Assert(e) | StmtKind::Expr(e) => f(e),
            StmtKind::Scope { body, .. } => for_each_expr(body, f),
            _ => {}
        }
    }
}
