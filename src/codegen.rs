//! C code generation.
//!
//! Two modes:
//! - `Trusted`: the program has been fully verified, so arithmetic is emitted
//!   as plain C operators and contracts are erased.
//! - `Checked`: arithmetic traps on overflow and contracts are checked at run
//!   time. Used by `--no-verify` builds and by the property-based test harness.

use crate::ast::*;
use std::collections::HashMap;
use std::fmt::Write;

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Trusted,
    Checked,
}

pub struct Cg<'a> {
    prog: &'a Program,
    mode: Mode,
    out: String,
    vars: Vec<HashMap<String, TypeRef>>,
    tmp: usize,
}

const RUNTIME: &str = r#"#include <stdint.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <setjmp.h>

typedef struct { int _unused; } kei_io;

static jmp_buf kei_jb;
static int kei_testing = 0;
static const char *kei_fail_msg = 0;
static int kei_fail_line = 0;

static void kei_fail(const char *msg, int line) {
    if (kei_testing) { kei_fail_msg = msg; kei_fail_line = line; longjmp(kei_jb, 1); }
    fprintf(stderr, "kei: runtime check failed at line %d: %s\n", line, msg);
    exit(101);
}

static inline int64_t k_add(int64_t a, int64_t b, int line) { int64_t r; if (__builtin_add_overflow(a, b, &r)) kei_fail("integer overflow", line); return r; }
static inline int64_t k_sub(int64_t a, int64_t b, int line) { int64_t r; if (__builtin_sub_overflow(a, b, &r)) kei_fail("integer overflow", line); return r; }
static inline int64_t k_mul(int64_t a, int64_t b, int line) { int64_t r; if (__builtin_mul_overflow(a, b, &r)) kei_fail("integer overflow", line); return r; }
static inline int64_t k_neg(int64_t a, int line) { if (a == INT64_MIN) kei_fail("integer overflow", line); return -a; }
static inline int64_t k_div(int64_t a, int64_t b, int line) { if (b == 0) kei_fail("division by zero", line); if (a == INT64_MIN && b == -1) kei_fail("integer overflow", line); return a / b; }
static inline int64_t k_mod(int64_t a, int64_t b, int line) { if (b == 0) kei_fail("division by zero", line); if (a == INT64_MIN && b == -1) kei_fail("integer overflow", line); return a % b; }

static void kei_println_int(int64_t v) { printf("%lld\n", (long long)v); }
static void kei_println_bool(bool v) { puts(v ? "true" : "false"); }
static void kei_println_str(const char *s) { puts(s); }
"#;

fn cty(prog: &Program, t: &TypeRef) -> &'static str {
    match prog.base(t) {
        TypeRef::Int => "int64_t",
        TypeRef::Bool => "bool",
        TypeRef::Io => "kei_io",
        TypeRef::Str => "const char *",
        TypeRef::Unit => "void",
        TypeRef::Named(_) => "int64_t",
    }
}

fn c_str(s: &str) -> String {
    let mut o = String::from("\"");
    for ch in s.chars() {
        match ch {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\t' => o.push_str("\\t"),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

impl<'a> Cg<'a> {
    pub fn new(prog: &'a Program, mode: Mode) -> Self {
        Cg { prog, mode, out: String::new(), vars: Vec::new(), tmp: 0 }
    }

    fn lookup(&self, n: &str) -> TypeRef {
        for s in self.vars.iter().rev() {
            if let Some(t) = s.get(n) {
                return t.clone();
            }
        }
        TypeRef::Int
    }

    fn ty_of(&self, e: &Expr) -> TypeRef {
        match &e.kind {
            ExprKind::Int(_) => TypeRef::Int,
            ExprKind::Bool(_) => TypeRef::Bool,
            ExprKind::Str(_) => TypeRef::Str,
            ExprKind::Var(n) => self.prog.base(&self.lookup(n)),
            ExprKind::Unary(UnOp::Neg, _) => TypeRef::Int,
            ExprKind::Unary(UnOp::Not, _) => TypeRef::Bool,
            ExprKind::Binary(op, ..) => match op {
                BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod => TypeRef::Int,
                _ => TypeRef::Bool,
            },
            ExprKind::Quant(..) => TypeRef::Bool,
            ExprKind::Call(n, _) => self.prog.find_fn(n).map(|f| self.prog.base(&f.ret)).unwrap_or(TypeRef::Unit),
        }
    }

    /// `spec`: specification expression (wrapping arithmetic, no traps).
    fn expr(&mut self, e: &Expr, spec: bool) -> String {
        let line = e.span.line;
        match &e.kind {
            ExprKind::Int(v) => {
                if *v == i64::MIN {
                    "INT64_MIN".into()
                } else {
                    format!("INT64_C({v})")
                }
            }
            ExprKind::Bool(b) => b.to_string(),
            ExprKind::Str(s) => c_str(s),
            ExprKind::Var(n) => match n.as_str() {
                "result" => "k_result".into(),
                "self" => "k_self".into(),
                _ => format!("v_{n}"),
            },
            ExprKind::Unary(UnOp::Not, x) => format!("(!{})", self.expr(x, spec)),
            ExprKind::Unary(UnOp::Neg, x) => {
                let a = self.expr(x, spec);
                if spec || self.mode == Mode::Trusted {
                    format!("(-{a})")
                } else {
                    format!("k_neg({a}, {line})")
                }
            }
            ExprKind::Binary(op, a, b) => {
                let ta = self.expr(a, spec);
                let tb = self.expr(b, spec);
                let checked = !spec && self.mode == Mode::Checked;
                match op {
                    BinOp::Add if checked => format!("k_add({ta}, {tb}, {line})"),
                    BinOp::Sub if checked => format!("k_sub({ta}, {tb}, {line})"),
                    BinOp::Mul if checked => format!("k_mul({ta}, {tb}, {line})"),
                    BinOp::Div if checked => format!("k_div({ta}, {tb}, {line})"),
                    BinOp::Mod if checked => format!("k_mod({ta}, {tb}, {line})"),
                    BinOp::Add => format!("({ta} + {tb})"),
                    BinOp::Sub => format!("({ta} - {tb})"),
                    BinOp::Mul => format!("({ta} * {tb})"),
                    BinOp::Div => format!("({ta} / {tb})"),
                    BinOp::Mod => format!("({ta} % {tb})"),
                    BinOp::Lt => format!("({ta} < {tb})"),
                    BinOp::Le => format!("({ta} <= {tb})"),
                    BinOp::Gt => format!("({ta} > {tb})"),
                    BinOp::Ge => format!("({ta} >= {tb})"),
                    BinOp::Eq => format!("({ta} == {tb})"),
                    BinOp::Ne => format!("({ta} != {tb})"),
                    BinOp::And => format!("({ta} && {tb})"),
                    BinOp::Or => format!("({ta} || {tb})"),
                    BinOp::Implies => format!("(!{ta} || {tb})"),
                }
            }
            ExprKind::Quant(q, v, lo, hi, body) => {
                self.tmp += 1;
                let ok = format!("k_q{}", self.tmp);
                let tlo = self.expr(lo, true);
                let thi = self.expr(hi, true);
                let mut sc = HashMap::new();
                sc.insert(v.clone(), TypeRef::Int);
                self.vars.push(sc);
                let tb = self.expr(body, true);
                self.vars.pop();
                match q {
                    Quant::Forall => format!(
                        "({{ bool {ok} = true; for (int64_t v_{v} = {tlo}; {ok} && v_{v} < {thi}; v_{v}++) {{ if (!{tb}) {ok} = false; }} {ok}; }})"
                    ),
                    Quant::Exists => format!(
                        "({{ bool {ok} = false; for (int64_t v_{v} = {tlo}; !{ok} && v_{v} < {thi}; v_{v}++) {{ if ({tb}) {ok} = true; }} {ok}; }})"
                    ),
                }
            }
            ExprKind::Call(name, args) => {
                if name == "println" {
                    let t = self.ty_of(&args[1]);
                    let v = self.expr(&args[1], spec);
                    let f = match t {
                        TypeRef::Bool => "kei_println_bool",
                        TypeRef::Str => "kei_println_str",
                        _ => "kei_println_int",
                    };
                    return format!("{f}({v})");
                }
                let a: Vec<String> = args.iter().map(|x| self.expr(x, spec)).collect();
                format!("k_{name}({})", a.join(", "))
            }
        }
    }

    fn line(&mut self, indent: usize, s: &str) {
        for _ in 0..indent {
            self.out.push_str("    ");
        }
        self.out.push_str(s);
        self.out.push('\n');
    }

    fn check(&mut self, indent: usize, cond: &str, what: &str, line: u32) {
        let s = format!("if (!({cond})) kei_fail({}, {line});", c_str(what));
        self.line(indent, &s);
    }

    fn type_checks(&mut self, indent: usize, ty: &TypeRef, val: &str, what: &str, line: u32) {
        if self.mode != Mode::Checked {
            return;
        }
        if let TypeRef::Named(n) = ty {
            let s = format!("kt_{n}({val})");
            self.check(indent, &s, what, line);
        }
    }

    fn stmts(&mut self, f: &FnDecl, stmts: &[Stmt], indent: usize) {
        self.vars.push(HashMap::new());
        for s in stmts {
            self.stmt(f, s, indent);
        }
        self.vars.pop();
    }

    fn stmt(&mut self, f: &FnDecl, s: &Stmt, ind: usize) {
        let line = s.span.line;
        match &s.kind {
            StmtKind::Let { name, ty, init, .. } => {
                let t = ty.clone().unwrap_or_else(|| self.ty_of(init));
                let v = self.expr(init, false);
                let decl = format!("{} v_{name} = {v};", cty(self.prog, &t));
                self.line(ind, &decl);
                self.type_checks(ind, &t, &format!("v_{name}"), &format!("`{name}` satisfies its type"), line);
                self.vars.last_mut().unwrap().insert(name.clone(), t);
            }
            StmtKind::Assign { name, value } => {
                let v = self.expr(value, false);
                self.line(ind, &format!("v_{name} = {v};"));
                let t = self.lookup(name);
                self.type_checks(ind, &t, &format!("v_{name}"), &format!("`{name}` satisfies its type"), line);
            }
            StmtKind::If { cond, then_b, else_b } => {
                let c = self.expr(cond, false);
                self.line(ind, &format!("if ({c}) {{"));
                self.stmts(f, then_b, ind + 1);
                if else_b.is_empty() {
                    self.line(ind, "}");
                } else {
                    self.line(ind, "} else {");
                    self.stmts(f, else_b, ind + 1);
                    self.line(ind, "}");
                }
            }
            StmtKind::While { cond, invariants, body, .. } => {
                self.line(ind, "for (;;) {");
                if self.mode == Mode::Checked {
                    for inv in invariants {
                        let c = self.expr(inv, true);
                        self.check(ind + 1, &c, "loop invariant", inv.span.line);
                    }
                }
                let c = self.expr(cond, false);
                self.line(ind + 1, &format!("if (!({c})) break;"));
                self.stmts(f, body, ind + 1);
                self.line(ind, "}");
            }
            StmtKind::Return(v) => match v {
                None => self.line(ind, "return;"),
                Some(e) => {
                    let x = self.expr(e, false);
                    self.line(ind, &format!("return {x};"));
                }
            },
            StmtKind::Assert(e) => {
                if self.mode == Mode::Checked {
                    let c = self.expr(e, true);
                    self.check(ind, &c, "assertion", e.span.line);
                }
            }
            StmtKind::Expr(e) => {
                let x = self.expr(e, false);
                self.line(ind, &format!("(void)({x});"));
            }
        }
    }

    fn params_c(&self, f: &FnDecl) -> String {
        if f.params.is_empty() {
            return "void".into();
        }
        f.params.iter().map(|p| format!("{} v_{}", cty(self.prog, &p.ty), p.name)).collect::<Vec<_>>().join(", ")
    }

    fn args_c(f: &FnDecl) -> String {
        f.params.iter().map(|p| format!("v_{}", p.name)).collect::<Vec<_>>().join(", ")
    }

    fn include_fn(&self, f: &FnDecl) -> bool {
        f.kind == FnKind::Function || self.mode == Mode::Checked
    }

    /// Emit the program (without a C `main`).
    pub fn program(&mut self) {
        self.out.push_str(RUNTIME);
        self.out.push('\n');
        // refinement predicates
        for t in &self.prog.types {
            let base = cty(self.prog, &t.base);
            let mut sc = HashMap::new();
            sc.insert("self".to_string(), t.base.clone());
            self.vars.push(sc);
            let p = self.expr(&t.pred, true);
            self.vars.pop();
            let parent = match &t.base {
                TypeRef::Named(n) => format!("kt_{n}(k_self) && "),
                _ => String::new(),
            };
            let s = format!("static bool kt_{}({base} k_self) {{ return {parent}{p}; }}\n", t.name);
            self.out.push_str(&s);
        }
        // prototypes
        let fns: Vec<FnDecl> = self.prog.fns.iter().filter(|f| self.include_fn(f)).cloned().collect();
        for f in &fns {
            let s = format!("static {} k_{}({});\n", cty(self.prog, &f.ret), f.name, self.params_c(f));
            self.out.push_str(&s);
        }
        self.out.push('\n');
        for f in &fns {
            self.function(f);
        }
    }

    fn function(&mut self, f: &FnDecl) {
        let ret = cty(self.prog, &f.ret);
        let params = self.params_c(f);
        let mut sc = HashMap::new();
        for p in &f.params {
            sc.insert(p.name.clone(), p.ty.clone());
        }
        if self.mode == Mode::Checked && f.name != "main" {
            // precondition predicate (used by the test harness to discard inputs)
            self.vars.push(sc.clone());
            let mut conds: Vec<String> = Vec::new();
            for p in &f.params {
                if let TypeRef::Named(n) = &p.ty {
                    conds.push(format!("kt_{n}(v_{})", p.name));
                }
            }
            for r in &f.requires {
                conds.push(self.expr(r, true));
            }
            self.vars.pop();
            let body = if conds.is_empty() { "true".to_string() } else { conds.join(" && ") };
            let s = format!("static bool k_{}__pre({params}) {{ return {body}; }}\n", f.name);
            self.out.push_str(&s);
            // body
            let s = format!("static {ret} k_{}__body({params}) {{\n", f.name);
            self.out.push_str(&s);
            self.vars.push(sc.clone());
            self.stmts(f, &f.body, 1);
            self.vars.pop();
            self.out.push_str("}\n");
            // wrapper with contract checks
            let s = format!("static {ret} k_{}({params}) {{\n", f.name);
            self.out.push_str(&s);
            let pre = format!("k_{}__pre({})", f.name, Self::args_c(f));
            self.check(1, &pre, &format!("precondition of `{}`", f.name), f.span.line);
            let call = format!("k_{}__body({})", f.name, Self::args_c(f));
            self.vars.push(sc);
            if f.ret == TypeRef::Unit {
                self.line(1, &format!("{call};"));
            } else {
                self.line(1, &format!("{ret} k_result = {call};"));
                self.type_checks(1, &f.ret, "k_result", "return value satisfies its type", f.span.line);
            }
            for en in &f.ensures {
                let c = self.expr(en, true);
                self.check(1, &c, &format!("postcondition of `{}`", f.name), en.span.line);
            }
            self.vars.pop();
            if f.ret != TypeRef::Unit {
                self.line(1, "return k_result;");
            }
            self.out.push_str("}\n\n");
        } else {
            let s = format!("static {ret} k_{}({params}) {{\n", f.name);
            self.out.push_str(&s);
            self.vars.push(sc);
            self.stmts(f, &f.body, 1);
            self.vars.pop();
            self.out.push_str("}\n\n");
        }
    }

    pub fn c_main(&mut self) {
        let has_io = self.prog.find_fn("main").map(|m| !m.params.is_empty()).unwrap_or(false);
        let call = if has_io { "kei_io io = {0}; k_main(io);" } else { "k_main();" };
        let s = format!("int main(void) {{ {call} return 0; }}\n");
        self.out.push_str(&s);
    }

    pub fn finish(self) -> String {
        self.out
    }
}

/// Functions eligible for property-based testing: pure (no capabilities),
/// with only Int/Bool parameters.
pub fn testable(prog: &Program) -> Vec<&FnDecl> {
    prog.fns
        .iter()
        .filter(|f| f.name != "main")
        .filter(|f| f.params.iter().all(|p| matches!(prog.base(&p.ty), TypeRef::Int | TypeRef::Bool)))
        .collect()
}

/// Generate a test-harness `main` that runs property-based tests.
pub fn harness(prog: &Program, seeds: &HashMap<String, Vec<Vec<i64>>>, iterations: u64, seed: u64) -> String {
    let mut o = String::new();
    o.push_str(
        r#"
static uint64_t kr_state;
static uint64_t kr_next(void) { uint64_t x = kr_state; x ^= x << 13; x ^= x >> 7; x ^= x << 17; kr_state = x; return x; }
static const int64_t kr_edges[] = { 0, 1, -1, 2, -2, INT64_MAX, INT64_MIN, INT64_MAX - 1, INT64_MIN + 1, 255, 256, 65535, 65536, 2147483647, -2147483648LL };
static int64_t kr_int(void) {
    uint64_t c = kr_next() % 10;
    if (c < 3) return (int64_t)(kr_next() % 21) - 10;
    if (c < 6) return (int64_t)(kr_next() % 2001) - 1000;
    if (c < 8) return (int64_t)kr_next();
    return kr_edges[kr_next() % (sizeof(kr_edges) / sizeof(kr_edges[0]))];
}
static void kr_print_input(const int64_t *a, int n, const int *isbool) {
    printf("[");
    for (int i = 0; i < n; i++) { if (i) printf(","); if (isbool[i]) printf(a[i] ? "true" : "false"); else printf("%lld", (long long)a[i]); }
    printf("]");
}
static void kr_json_str(const char *s) { putchar('"'); for (; s && *s; s++) { if (*s == '"' || *s == '\\') putchar('\\'); putchar(*s); } putchar('"'); }
"#,
    );
    let fns = testable(prog);
    for f in &fns {
        let n = f.params.len();
        let call_args: Vec<String> = f
            .params
            .iter()
            .enumerate()
            .map(|(i, p)| if prog.base(&p.ty) == TypeRef::Bool { format!("(a[{i}] != 0)") } else { format!("a[{i}]") })
            .collect();
        let call_args = call_args.join(", ");
        let isbool: Vec<String> = f.params.iter().map(|p| if prog.base(&p.ty) == TypeRef::Bool { "1".into() } else { "0".into() }).collect();
        let isbool = if isbool.is_empty() { "0".to_string() } else { isbool.join(", ") };
        let seed_rows = seeds.get(&f.name).cloned().unwrap_or_default();
        let _ = write!(
            o,
            "static int kt_run_{name}(const int64_t *a) {{\n    (void)a;\n    if (!k_{name}__pre({call_args})) return 2;\n    kei_testing = 1;\n    if (setjmp(kei_jb)) {{ kei_testing = 0; return 1; }}\n    (void)k_{name}({call_args});\n    kei_testing = 0;\n    return 0;\n}}\n",
            name = f.name
        );
        let _ = write!(o, "static const int kt_isbool_{}[] = {{ {isbool} }};\n", f.name);
        let rows: Vec<String> = seed_rows
            .iter()
            .filter(|r| r.len() == n)
            .map(|r| {
                let vals: Vec<String> = r.iter().map(|v| if *v == i64::MIN { "INT64_MIN".to_string() } else { format!("INT64_C({v})") }).collect();
                format!("{{ {} }}", if vals.is_empty() { "0".to_string() } else { vals.join(", ") })
            })
            .collect();
        let width = n.max(1);
        let _ = write!(
            o,
            "static const int64_t kt_seeds_{}[][{width}] = {{ {} }};\nstatic const int kt_nseeds_{} = {};\n",
            f.name,
            if rows.is_empty() { format!("{{ {} }}", vec!["0"; width].join(", ")) } else { rows.join(", ") },
            f.name,
            rows.len()
        );
    }
    let _ = write!(
        o,
        "int main(void) {{\n    const uint64_t iterations = {iterations}ULL;\n    int failures = 0;\n"
    );
    for f in &fns {
        let n = f.params.len();
        let width = n.max(1);
        let isb = format!("kt_isbool_{}", f.name);
        let _ = write!(
            o,
            r#"    {{
        kr_state = {seed}ULL ^ 0x9E3779B97F4A7C15ULL;
        uint64_t tests = 0, discarded = 0; int failed = 0; int64_t a[{width}] = {{0}};
        for (uint64_t it = 0; tests < iterations && discarded < iterations * 20; it++) {{
            if (it < (uint64_t)kt_nseeds_{name}) {{ for (int i = 0; i < {n}; i++) a[i] = kt_seeds_{name}[it][i]; }}
            else {{ for (int i = 0; i < {n}; i++) a[i] = {isb}[i] ? (int64_t)(kr_next() & 1) : kr_int(); }}
            int r = kt_run_{name}(a);
            if (r == 2) {{ discarded++; continue; }}
            tests++;
            if (r == 1) {{
                const char *msg = kei_fail_msg; int line = kei_fail_line;
                /* shrink towards zero */
                for (int round = 0; round < 200; round++) {{
                    int changed = 0;
                    for (int i = 0; i < {n}; i++) {{
                        int64_t cands[3] = {{ 0, a[i] / 2, a[i] > 0 ? a[i] - 1 : a[i] + 1 }};
                        for (int c = 0; c < 3; c++) {{
                            if (cands[c] == a[i] || (a[i] < 0 ? cands[c] < a[i] : cands[c] > a[i])) continue;
                            int64_t old = a[i]; a[i] = cands[c];
                            if (kt_run_{name}(a) == 1) {{ changed = 1; msg = kei_fail_msg; line = kei_fail_line; break; }}
                            a[i] = old;
                        }}
                    }}
                    if (!changed) break;
                }}
                printf("{{\"fn\":\"{name}\",\"status\":\"fail\",\"tests\":%llu,\"discarded\":%llu,\"line\":%d,\"message\":", (unsigned long long)tests, (unsigned long long)discarded, line);
                kr_json_str(msg); printf(",\"input\":"); kr_print_input(a, {n}, {isb}); printf("}}\n");
                failed = 1; failures++; break;
            }}
        }}
        if (!failed) {{
            const char *st = tests < iterations ? "gave_up" : "pass";
            printf("{{\"fn\":\"{name}\",\"status\":\"%s\",\"tests\":%llu,\"discarded\":%llu}}\n", st, (unsigned long long)tests, (unsigned long long)discarded);
        }}
    }}
"#,
            name = f.name,
        );
    }
    o.push_str("    return failures ? 1 : 0;\n}\n");
    o
}
