//! Sound per-function verification cache.
//!
//! Caches ONLY `Status::Proved` results (which have zero diagnostics). Failed
//! and unknown functions always run Z3 fresh so counterexamples, spans, and
//! diagnostics are never affected.
//!
//! Cache key: SHA-256 over the cache schema version, compiler version, exact
//! `z3 --version` output, per-obligation timeout, and the canonicalized
//! transitive closure of everything `verify_probe` inspects:
//! - the target function (kind, params, return type, requires, ensures,
//!   decreases, full body, recursion-group membership),
//! - every reachable callee's signature, contract, recursion status, and
//!   (for `spec` functions and non-recursive expression functions) its body,
//! - every reachable refinement type alias (base + predicate), struct, and enum.
//!
//! Top-level declaration names are canonicalized in deterministic discovery
//! order so that an imported function (e.g. `compiler/lex.lex`) shares the
//! exact same key whether verified inside its own package or as a dependency of
//! another package.
//!
//! Every cache entry stores a self-verifying SHA-256 checksum; corrupted,
//! truncated, or mismatched files are ignored and re-verified with Z3.

use crate::ast::*;
use crate::verify::{z3_path, ProgCtx};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};

const CACHE_SCHEMA: &str = "kei-verify-cache-v1";

fn z3_version_cache() -> &'static Mutex<HashMap<String, Option<String>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Exact `z3 --version` string for the configured solver, cached per process.
/// Returns `None` if Z3 cannot be executed (so the cache is never consulted
/// when the solver is missing).
pub(crate) fn z3_version() -> Option<String> {
    let path = z3_path();
    let mut map = z3_version_cache().lock().unwrap();
    if let Some(cached) = map.get(&path) {
        return cached.clone();
    }
    let ver = Command::new(&path).arg("--version").output().ok().and_then(|o| {
        if o.status.success() {
            let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if !s.is_empty() {
                return Some(s);
            }
        }
        None
    });
    map.insert(path, ver.clone());
    ver
}

/// SHA-256 of the running `kei` executable. The verifier, its SMT encoding and
/// its preludes are all part of the binary, so any rebuilt `kei` (even one with
/// the same version number, e.g. a development build that fixes the verifier)
/// gets a fresh cache. `None` (executable unreadable) disables the cache.
pub(crate) fn verifier_fingerprint() -> Option<&'static str> {
    static FP: OnceLock<Option<String>> = OnceLock::new();
    FP.get_or_init(|| {
        let exe = std::env::current_exe().ok()?;
        let bytes = std::fs::read(exe).ok()?;
        Some(Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect())
    })
    .as_deref()
}

/// Directory for verification cache entries, or `None` if caching is disabled.
pub(crate) fn cache_dir() -> Option<PathBuf> {
    verifier_fingerprint()?;
    if std::env::var("KEI_NO_CACHE").map(|v| !v.is_empty() && v != "0").unwrap_or(false) {
        return None;
    }
    if std::env::var("KEI_DUMP_SMT").is_ok() {
        return None;
    }
    Some(crate::modsys::kei_home().join("cache").join("verify"))
}

struct Hasher<'a> {
    ctx: &'a ProgCtx<'a>,
    h: Sha256,
    fn_ids: HashMap<&'a str, u32>,
    fn_queue: Vec<&'a str>,
    alias_ids: HashMap<&'a str, u32>,
    alias_queue: Vec<&'a str>,
    struct_ids: HashMap<&'a str, u32>,
    struct_queue: Vec<&'a str>,
    enum_ids: HashMap<&'a str, u32>,
    enum_queue: Vec<&'a str>,
    scopes: Vec<HashSet<&'a str>>,
}

impl<'a> Hasher<'a> {
    fn new(ctx: &'a ProgCtx<'a>) -> Self {
        Hasher {
            ctx,
            h: Sha256::new(),
            fn_ids: HashMap::new(),
            fn_queue: Vec::new(),
            alias_ids: HashMap::new(),
            alias_queue: Vec::new(),
            struct_ids: HashMap::new(),
            struct_queue: Vec::new(),
            enum_ids: HashMap::new(),
            enum_queue: Vec::new(),
            scopes: Vec::new(),
        }
    }

    fn tag(&mut self, t: u8) {
        self.h.update([t]);
    }

    fn u32(&mut self, v: u32) {
        self.h.update(v.to_le_bytes());
    }

    fn u64(&mut self, v: u64) {
        self.h.update(v.to_le_bytes());
    }

    fn i64(&mut self, v: i64) {
        self.h.update(v.to_le_bytes());
    }

    fn str(&mut self, s: &str) {
        self.u64(s.len() as u64);
        self.h.update(s.as_bytes());
    }

    fn is_bound(&self, name: &str) -> bool {
        self.scopes.iter().rev().any(|s| s.contains(name))
    }

    fn fn_id(&mut self, name: &'a str) -> u32 {
        if let Some(&id) = self.fn_ids.get(name) {
            return id;
        }
        let id = self.fn_queue.len() as u32;
        self.fn_ids.insert(name, id);
        self.fn_queue.push(name);
        id
    }

    fn alias_id(&mut self, name: &'a str) -> u32 {
        if let Some(&id) = self.alias_ids.get(name) {
            return id;
        }
        let id = self.alias_queue.len() as u32;
        self.alias_ids.insert(name, id);
        self.alias_queue.push(name);
        id
    }

    fn struct_id(&mut self, name: &'a str) -> u32 {
        if let Some(&id) = self.struct_ids.get(name) {
            return id;
        }
        let id = self.struct_queue.len() as u32;
        self.struct_ids.insert(name, id);
        self.struct_queue.push(name);
        id
    }

    fn enum_id(&mut self, name: &'a str) -> u32 {
        if let Some(&id) = self.enum_ids.get(name) {
            return id;
        }
        let id = self.enum_queue.len() as u32;
        self.enum_ids.insert(name, id);
        self.enum_queue.push(name);
        id
    }

    fn ty(&mut self, t: &'a TypeRef) {
        match t {
            TypeRef::Int => self.tag(1),
            TypeRef::F64 => self.tag(9),
            TypeRef::Bool => self.tag(2),
            TypeRef::Io => self.tag(3),
            TypeRef::Cap(c) => {
                self.tag(8);
                self.str(c);
            }
            TypeRef::Str => self.tag(4),
            TypeRef::Unit => self.tag(5),
            TypeRef::Array(e) => {
                self.tag(6);
                self.ty(e);
            }
            TypeRef::Chan(end, e) => {
                self.tag(11);
                self.tag(*end as u8);
                self.ty(e);
            }
            TypeRef::Named(n) => {
                if let Some(&a) = self.ctx.types.get(n.as_str()) {
                    self.tag(7);
                    let id = self.alias_id(a.name.as_str());
                    self.u32(id);
                } else if let Some(&s) = self.ctx.structs.get(n.as_str()) {
                    self.tag(8);
                    let id = self.struct_id(s.name.as_str());
                    self.u32(id);
                } else if let Some(&e) = self.ctx.enums.get(n.as_str()) {
                    self.tag(9);
                    let id = self.enum_id(e.name.as_str());
                    self.u32(id);
                } else {
                    self.tag(10);
                    self.str(n);
                }
            }
        }
    }

    fn pattern(&mut self, pat: &'a Pattern) -> Vec<&'a str> {
        match pat {
            Pattern::Wildcard => {
                self.tag(1);
                Vec::new()
            }
            Pattern::Variant { name, binds } => {
                self.tag(2);
                if let Some(&(ed, vi)) = self.ctx.variants.get(name.as_str()) {
                    self.tag(1);
                    let eid = self.enum_id(ed.name.as_str());
                    self.u32(eid);
                    self.u32(vi as u32);
                } else {
                    self.tag(0);
                    self.str(name);
                }
                self.u32(binds.len() as u32);
                for b in binds {
                    self.str(b);
                }
                binds.iter().map(|b| b.as_str()).collect()
            }
        }
    }

    fn expr(&mut self, e: &'a Expr) {
        match &e.kind {
            ExprKind::Int(v) => {
                self.tag(1);
                self.i64(*v);
            }
            ExprKind::Float(v) => {
                self.tag(30);
                self.i64(v.to_bits() as i64);
            }
            ExprKind::Bool(b) => {
                self.tag(2);
                self.tag(*b as u8);
            }
            ExprKind::Str(s) => {
                self.tag(3);
                self.str(s);
            }
            ExprKind::Var(n) => {
                if n != "result" && n != "self" && !self.is_bound(n) {
                    if let Some(&(ed, vi)) = self.ctx.variants.get(n.as_str()) {
                        self.tag(4);
                        let eid = self.enum_id(ed.name.as_str());
                        self.u32(eid);
                        self.u32(vi as u32);
                        return;
                    }
                }
                self.tag(5);
                self.str(n);
            }
            ExprKind::Unary(op, x) => {
                self.tag(6);
                self.tag(match op {
                    UnOp::Neg => 1,
                    UnOp::Not => 2,
                });
                self.expr(x);
            }
            ExprKind::Binary(op, a, b) => {
                self.tag(7);
                self.tag(match op {
                    BinOp::Add => 1,
                    BinOp::Sub => 2,
                    BinOp::Mul => 3,
                    BinOp::Div => 4,
                    BinOp::Mod => 5,
                    BinOp::Lt => 6,
                    BinOp::Le => 7,
                    BinOp::Gt => 8,
                    BinOp::Ge => 9,
                    BinOp::Eq => 10,
                    BinOp::Ne => 11,
                    BinOp::And => 12,
                    BinOp::Or => 13,
                    BinOp::Implies => 14,
                });
                self.expr(a);
                self.expr(b);
            }
            ExprKind::Call(name, args) => {
                if let Some(&(ed, vi)) = self.ctx.variants.get(name.as_str()) {
                    self.tag(8);
                    let eid = self.enum_id(ed.name.as_str());
                    self.u32(eid);
                    self.u32(vi as u32);
                } else if let Some(&fd) = self.ctx.fns.get(name.as_str()) {
                    self.tag(9);
                    let fid = self.fn_id(fd.name.as_str());
                    self.u32(fid);
                } else {
                    self.tag(10);
                    self.str(name);
                }
                self.u32(args.len() as u32);
                for a in args {
                    self.expr(a);
                }
            }
            ExprKind::Quant(q, v, lo, hi, body) => {
                self.tag(11);
                self.tag(match q {
                    Quant::Forall => 1,
                    Quant::Exists => 2,
                });
                self.str(v);
                self.expr(lo);
                self.expr(hi);
                let mut sc = HashSet::new();
                sc.insert(v.as_str());
                self.scopes.push(sc);
                self.expr(body);
                self.scopes.pop();
            }
            ExprKind::ArrayLit(es) => {
                self.tag(12);
                self.u32(es.len() as u32);
                for x in es {
                    self.expr(x);
                }
            }
            ExprKind::Index(a, i) => {
                self.tag(13);
                self.expr(a);
                self.expr(i);
            }
            ExprKind::Inout(n) => {
                self.tag(14);
                self.str(n);
            }
            ExprKind::Field(b, f) => {
                self.tag(15);
                self.expr(b);
                self.str(f);
            }
            ExprKind::StructLit(sname, fields) => {
                self.tag(16);
                if let Some(&sd) = self.ctx.structs.get(sname.as_str()) {
                    self.tag(1);
                    let sid = self.struct_id(sd.name.as_str());
                    self.u32(sid);
                } else {
                    self.tag(0);
                    self.str(sname);
                }
                self.u32(fields.len() as u32);
                for (fname, val) in fields {
                    self.str(fname);
                    self.expr(val);
                }
            }
            ExprKind::Is(x, vname) => {
                self.tag(17);
                self.expr(x);
                if let Some(&(ed, vi)) = self.ctx.variants.get(vname.as_str()) {
                    self.tag(1);
                    let eid = self.enum_id(ed.name.as_str());
                    self.u32(eid);
                    self.u32(vi as u32);
                } else {
                    self.tag(0);
                    self.str(vname);
                }
            }
            ExprKind::Match(scrut, arms) => {
                self.tag(18);
                self.expr(scrut);
                self.u32(arms.len() as u32);
                for (pat, body) in arms {
                    let binds = self.pattern(pat);
                    let mut sc = HashSet::new();
                    for b in binds {
                        sc.insert(b);
                    }
                    self.scopes.push(sc);
                    self.expr(body);
                    self.scopes.pop();
                }
            }
            ExprKind::Spawn(sc, call) => {
                self.tag(19);
                self.str(sc);
                self.expr(call);
            }
            ExprKind::Await(t, opt) => {
                self.tag(20);
                self.str(t);
                match opt {
                    Some(o) => {
                        self.tag(1);
                        let eid = self.enum_id(o.as_str());
                        self.u32(eid);
                    }
                    None => self.tag(0),
                }
            }
            ExprKind::Channel(sc, n) => {
                self.tag(21);
                self.str(sc);
                self.expr(n);
            }
            ExprKind::Send(c, v) => {
                self.tag(22);
                self.str(c);
                self.expr(v);
            }
            ExprKind::Recv(c, o) => {
                self.tag(23);
                self.str(c);
                let eid = self.enum_id(o.as_str());
                self.u32(eid);
            }
        }
    }

    fn stmts(&mut self, ss: &'a [Stmt]) {
        self.scopes.push(HashSet::new());
        self.u32(ss.len() as u32);
        for s in ss {
            self.stmt(s);
        }
        self.scopes.pop();
    }

    fn stmt(&mut self, s: &'a Stmt) {
        match &s.kind {
            StmtKind::Let { name, mutable, ty, init } => {
                self.tag(1);
                self.str(name);
                self.tag(*mutable as u8);
                match ty {
                    Some(t) => {
                        self.tag(1);
                        self.ty(t);
                    }
                    None => self.tag(0),
                }
                self.expr(init);
                if let Some(sc) = self.scopes.last_mut() {
                    sc.insert(name.as_str());
                }
            }
            StmtKind::Assign { name, value } => {
                self.tag(2);
                self.str(name);
                self.expr(value);
            }
            StmtKind::AssignIndex { name, index, value } => {
                self.tag(3);
                self.str(name);
                self.expr(index);
                self.expr(value);
            }
            StmtKind::AssignField { name, field, value } => {
                self.tag(4);
                self.str(name);
                self.str(field);
                self.expr(value);
            }
            StmtKind::If { cond, then_b, else_b } => {
                self.tag(5);
                self.expr(cond);
                self.stmts(then_b);
                self.stmts(else_b);
            }
            StmtKind::While { cond, invariants, decreases, body } => {
                self.tag(6);
                self.expr(cond);
                self.u32(invariants.len() as u32);
                for inv in invariants {
                    self.expr(inv);
                }
                match decreases {
                    Some(d) => {
                        self.tag(1);
                        self.expr(d);
                    }
                    None => self.tag(0),
                }
                self.stmts(body);
            }
            StmtKind::Match { scrut, arms } => {
                self.tag(7);
                self.expr(scrut);
                self.u32(arms.len() as u32);
                for (pat, body) in arms {
                    let binds = self.pattern(pat);
                    let mut sc = HashSet::new();
                    for b in binds {
                        sc.insert(b);
                    }
                    self.scopes.push(sc);
                    self.stmts(body);
                    self.scopes.pop();
                }
            }
            StmtKind::Return(v) => {
                self.tag(8);
                match v {
                    Some(e) => {
                        self.tag(1);
                        self.expr(e);
                    }
                    None => self.tag(0),
                }
            }
            StmtKind::Assert(e) => {
                self.tag(9);
                self.expr(e);
            }
            StmtKind::Scope { name, body } => {
                self.tag(11);
                self.str(name);
                self.stmts(body);
            }
            StmtKind::Cancel(sc) => {
                self.tag(12);
                self.str(sc);
            }
            StmtKind::Select { arms, after } => {
                self.tag(14);
                self.u32(arms.len() as u32);
                for (h, body) in arms {
                    self.scopes.push(HashSet::new());
                    self.stmt(h);
                    self.stmts(body);
                    self.scopes.pop();
                }
                match after {
                    Some(a) => {
                        self.tag(1);
                        self.expr(&a.clock);
                        self.expr(&a.ms);
                        self.stmts(&a.body);
                    }
                    None => self.tag(0),
                }
            }
            StmtKind::Reveal(n) => {
                self.tag(13);
                self.str(n);
            }
            StmtKind::Expr(e) => {
                self.tag(10);
                self.expr(e);
            }
        }
    }

    fn fn_decl(&mut self, f: &'a FnDecl, is_target: bool, target_group: Option<usize>) {
        self.tag(0xF0);
        self.tag(is_target as u8);
        self.tag(match f.kind {
            FnKind::Function => 1,
            FnKind::Property => 2,
            FnKind::Spec => 3 + 4 * f.opaque as u8,
            FnKind::Extern => 4,
            FnKind::Lemma => 5,
            FnKind::Example => 6,
        });
        let is_rec = self.ctx.groups.contains_key(&f.name);
        let same_grp = target_group.is_some() && self.ctx.groups.get(&f.name).copied() == target_group;
        self.tag(is_rec as u8);
        self.tag(same_grp as u8);
        self.u32(f.params.len() as u32);
        let mut pscope = HashSet::new();
        for p in &f.params {
            self.str(&p.name);
            self.ty(&p.ty);
            self.tag(p.inout as u8);
            pscope.insert(p.name.as_str());
        }
        self.ty(&f.ret);
        self.scopes.push(pscope);
        self.u32(f.requires.len() as u32);
        for r in &f.requires {
            self.expr(r);
        }
        self.u32(f.ensures.len() as u32);
        for en in &f.ensures {
            self.expr(en);
        }
        match &f.decreases {
            Some(d) => {
                self.tag(1);
                self.expr(d);
            }
            None => self.tag(0),
        }
        if is_target {
            self.tag(2);
            self.stmts(&f.body);
            // an actor's action is also checked against the body of the
            // protocol action it implements (roadmap V8)
            if let Some(step) = self.ctx.steps.get(f.name.as_str()) {
                let act = step.action;
                self.tag(3);
                self.str(step.view);
                self.u32(act.params.len() as u32);
                let mut ascope = HashSet::new();
                for p in &act.params {
                    self.str(&p.name);
                    self.ty(&p.ty);
                    ascope.insert(p.name.as_str());
                }
                self.scopes.push(ascope);
                self.stmts(&act.body);
                self.scopes.pop();
            }
        } else if f.kind == FnKind::Spec || (!is_rec && f.expr_body().is_some()) {
            // `verify.rs` unfolds `spec` bodies and non-recursive single-return expression bodies.
            self.tag(1);
            if let Some(eb) = f.expr_body() {
                self.expr(eb);
            } else {
                self.stmts(&f.body);
            }
        } else {
            self.tag(0);
        }
        self.scopes.pop();
    }

    fn finish(mut self, target: &'a FnDecl, salt: (&str, &str), z3_ver: &str, timeout_ms: u64) -> String {
        self.str(CACHE_SCHEMA);
        self.str(salt.0);
        self.str(salt.1);
        self.str(z3_ver);
        self.u64(timeout_ms);
        let target_group = self.ctx.groups.get(&target.name).copied();
        self.fn_id(target.name.as_str());

        let (mut fi, mut ai, mut si, mut ei) = (0usize, 0usize, 0usize, 0usize);
        while fi < self.fn_queue.len() || ai < self.alias_queue.len() || si < self.struct_queue.len() || ei < self.enum_queue.len() {
            while fi < self.fn_queue.len() {
                let name = self.fn_queue[fi];
                let is_target = fi == 0;
                fi += 1;
                if let Some(&f) = self.ctx.fns.get(name) {
                    self.fn_decl(f, is_target, target_group);
                }
            }
            while ai < self.alias_queue.len() {
                let name = self.alias_queue[ai];
                ai += 1;
                if let Some(&a) = self.ctx.types.get(name) {
                    self.tag(0xA0);
                    self.ty(&a.base);
                    let mut sc = HashSet::new();
                    sc.insert("self");
                    self.scopes.push(sc);
                    self.expr(&a.pred);
                    self.scopes.pop();
                }
            }
            while si < self.struct_queue.len() {
                let name = self.struct_queue[si];
                si += 1;
                if let Some(&s) = self.ctx.structs.get(name) {
                    self.tag(0xB0);
                    self.u32(s.fields.len() as u32);
                    for (fname, fty) in &s.fields {
                        self.str(fname);
                        self.ty(fty);
                    }
                }
            }
            while ei < self.enum_queue.len() {
                let name = self.enum_queue[ei];
                ei += 1;
                if let Some(&e) = self.ctx.enums.get(name) {
                    self.tag(0xC0);
                    self.u32(e.variants.len() as u32);
                    for v in &e.variants {
                        self.u32(v.fields.len() as u32);
                        for fty in &v.fields {
                            self.ty(fty);
                        }
                    }
                }
            }
        }
        let digest = self.h.finalize();
        let mut hex = String::with_capacity(64);
        for b in digest {
            use std::fmt::Write;
            let _ = write!(hex, "{b:02x}");
        }
        hex
    }
}

/// Compute the 64-char hex SHA-256 verification cache key for `target`.
pub(crate) fn fn_cache_key(ctx: &ProgCtx<'_>, target: &FnDecl, z3_ver: &str, timeout_ms: u64) -> String {
    let salt = (env!("CARGO_PKG_VERSION"), verifier_fingerprint().unwrap_or(""));
    Hasher::new(ctx).finish(target, salt, z3_ver, timeout_ms)
}

/// The keys of every function of a program with a fixed version,
/// fingerprint, solver and time limit, one `NAME KEY` line each: what
/// `kei __cache-keys` compares with compiler/cli/vkey.kei.
pub fn keys_text(prog: &Program) -> String {
    let ctx = ProgCtx::new(prog);
    let mut o = String::new();
    for f in &prog.fns {
        let k = Hasher::new(&ctx).finish(f, ("V", "F"), "Z", 10000);
        o.push_str(&format!("{} {k}\n", f.name));
    }
    o
}

fn entry_path(dir: &Path, key: &str) -> PathBuf {
    let shard = &key[..2.min(key.len())];
    dir.join(shard).join(format!("{key}.v1"))
}

fn entry_checksum(key: &str, kind: &str, obligations: usize) -> String {
    let mut h = Sha256::new();
    h.update(CACHE_SCHEMA.as_bytes());
    h.update(b"\n");
    h.update(key.as_bytes());
    h.update(b"\n");
    h.update(kind.as_bytes());
    h.update(b"\n");
    h.update(obligations.to_string().as_bytes());
    h.update(b"\n");
    let digest = h.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(hex, "{b:02x}");
    }
    hex
}

/// Look up a cached `Proved` entry. Returns `Some(obligations)` only if the
/// file is intact, matches `key` and `expected_kind`, and passes its SHA-256
/// integrity check; otherwise returns `None` so the caller re-verifies.
pub(crate) fn lookup(dir: &Path, key: &str, expected_kind: &str) -> Option<usize> {
    let text = std::fs::read_to_string(entry_path(dir, key)).ok()?;
    let mut lines = text.lines();
    let magic = lines.next()?;
    let stored_key = lines.next()?;
    let kind = lines.next()?;
    let obligations: usize = lines.next()?.parse().ok()?;
    let checksum = lines.next()?;
    if lines.next().is_some() {
        return None;
    }
    if magic != CACHE_SCHEMA || stored_key != key || kind != expected_kind {
        return None;
    }
    if checksum != entry_checksum(key, kind, obligations) {
        return None;
    }
    Some(obligations)
}

/// Persist a `Proved` entry atomically. I/O errors are silently ignored.
pub(crate) fn store(dir: &Path, key: &str, kind: &str, obligations: usize) {
    let path = entry_path(dir, key);
    let Some(parent) = path.parent() else { return };
    if std::fs::create_dir_all(parent).is_err() {
        return;
    }
    let checksum = entry_checksum(key, kind, obligations);
    let content = format!("{CACHE_SCHEMA}\n{key}\n{kind}\n{obligations}\n{checksum}\n");
    let tmp = parent.join(format!("{key}.{}.{:?}.tmp", std::process::id(), std::thread::current().id()));
    if std::fs::write(&tmp, content).is_ok() && std::fs::rename(&tmp, &path).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The program of `src`, read and checked by the Kei front end.
    fn parse_prog(src: &str) -> Program {
        let dir = std::env::temp_dir().join(format!("kei-vcache-{}-{:?}", std::process::id(), std::thread::current().id()));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let path = dir.join("t.kei");
        std::fs::write(&path, src).expect("write");
        let loaded = crate::front::load_checked(path.to_str().expect("path"));
        let _ = std::fs::remove_dir_all(&dir);
        match loaded {
            Ok(l) => l.0,
            Err((ds, _)) => panic!("{:?}", ds.iter().map(|d| &d.message).collect::<Vec<_>>()),
        }
    }

    fn key_of(src: &str, fn_name: &str, z3_ver: &str, timeout: u64) -> String {
        let prog = parse_prog(src);
        let ctx = ProgCtx::new(&prog);
        let f = prog.find_fn(fn_name).expect("fn");
        fn_cache_key(&ctx, f, z3_ver, timeout)
    }

    #[test]
    fn key_sensitive_to_body_contract_deps_timeout_and_z3() {
        let base = "
type Pos = Int where self > 0
fn helper(x: Pos) -> Int
    ensures result >= x
{
    var r = x
    return r
}
fn expr_fn(x: Int) -> Int { return x + 1 }
fn target(a: Pos) -> Int
    ensures result >= 0
{
    return helper(a) + expr_fn(0)
}
";
        let k0 = key_of(base, "target", "Z3 5.5.0", 10000);
        // Whitespace / comments / line numbers do not change the key.
        let reformatted = format!("\n\n// comment\n\n{base}");
        assert_eq!(k0, key_of(&reformatted, "target", "Z3 5.5.0", 10000));
        // Changing target body invalidates key.
        let body_changed = base.replace("expr_fn(0)", "expr_fn(1)");
        assert_ne!(k0, key_of(&body_changed, "target", "Z3 5.5.0", 10000));
        // Changing target contract invalidates key.
        let contract_changed = base.replace("ensures result >= 0", "ensures result > 0");
        assert_ne!(k0, key_of(&contract_changed, "target", "Z3 5.5.0", 10000));
        // Changing callee contract invalidates key.
        let callee_contract = base.replace("ensures result >= x", "ensures result > x");
        assert_ne!(k0, key_of(&callee_contract, "target", "Z3 5.5.0", 10000));
        // Changing non-recursive expression callee body invalidates key.
        let expr_body = base.replace("return x + 1", "return x + 2");
        assert_ne!(k0, key_of(&expr_body, "target", "Z3 5.5.0", 10000));
        // Changing refinement predicate invalidates key.
        let pred_changed = base.replace("self > 0", "self >= 0");
        assert_ne!(k0, key_of(&pred_changed, "target", "Z3 5.5.0", 10000));
        // Changing multi-stmt callee body WITHOUT changing its contract keeps key!
        let callee_body = base.replace("var r = x\n    return r", "var r = x + 0\n    return r");
        assert_eq!(k0, key_of(&callee_body, "target", "Z3 5.5.0", 10000));
        // Changing timeout or Z3 version invalidates key.
        assert_ne!(k0, key_of(base, "target", "Z3 5.5.0", 5000));
        assert_ne!(k0, key_of(base, "target", "Z3 5.5.1", 10000));
    }

    #[test]
    fn corrupted_cache_entry_is_rejected() {
        let dir = std::env::temp_dir().join(format!("kei-vcache-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let key = "a".repeat(64);
        store(&dir, &key, "function", 7);
        assert_eq!(lookup(&dir, &key, "function"), Some(7));
        // Wrong kind rejected.
        assert_eq!(lookup(&dir, &key, "property"), None);
        // Tampered obligations rejected (checksum mismatch).
        let p = entry_path(&dir, &key);
        let orig = std::fs::read_to_string(&p).unwrap();
        std::fs::write(&p, orig.replace("\n7\n", "\n8\n")).unwrap();
        assert_eq!(lookup(&dir, &key, "function"), None);
        // Truncated / garbage file rejected.
        std::fs::write(&p, "garbage").unwrap();
        assert_eq!(lookup(&dir, &key, "function"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
