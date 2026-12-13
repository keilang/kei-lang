//! The protocol explorer (roadmap V7, ADR 0039): C code, appended to a
//! program compiled in checked mode, that walks the states of each
//! `protocol` breadth first from the initial state, up to a depth.
//!
//! Every reachable state is checked against the invariants, and every
//! action runs with its contracts checked, so a violated invariant and a
//! failing action are both found, with the shortest trace that leads to
//! them (breadth first). States are told apart by a byte encoding of their
//! value (`kh_*`). The explorer also counts how often each action was
//! taken (an action that is never taken was never checked), and can run a
//! mutant of the protocol in which one action ignores its guards: if no
//! invariant notices, the invariants do not depend on that guard.
//!
//! The binary takes `PROTOCOL DEPTH MUTANT MAX_STATES` (MUTANT is an action
//! index, or -1) and prints one JSON line.

use crate::ast::*;
use crate::codegen::cty;
use crate::verify::tid;
use std::fmt::Write;

/// Byte encodings of every value type: two values of a type are equal
/// exactly when their encodings are.
fn encoders(prog: &Program) -> String {
    let mut o = String::from(
        r#"
typedef struct { unsigned char *b; size_t n, cap; } kx_buf;
static void kx_put(kx_buf *o, const void *p, size_t n) {
    if (o->n + n > o->cap) { size_t c = o->cap ? o->cap * 2 : 256; while (c < o->n + n) c *= 2; o->b = (unsigned char *)realloc(o->b, c); o->cap = c; }
    if (n) memcpy(o->b + o->n, p, n);
    o->n += n;
}
static void kh_int(kx_buf *o, int64_t v) { kx_put(o, &v, sizeof v); }
static void kh_bool(kx_buf *o, bool v) { unsigned char c = v ? 1 : 0; kx_put(o, &c, 1); }
static void kh_f64(kx_buf *o, double v) { kx_put(o, &v, sizeof v); }
static void kh_str(kx_buf *o, kei_arr *s) { kh_int(o, s->len); kx_put(o, s->data, (size_t)s->len); }
"#,
    );
    let named: Vec<String> = prog.structs.iter().map(|s| s.name.clone()).chain(prog.enums.iter().map(|e| e.name.clone())).collect();
    let mut elems: Vec<TypeRef> = vec![TypeRef::Int, TypeRef::Bool, TypeRef::Str, TypeRef::F64];
    elems.extend(named.iter().map(|n| TypeRef::Named(n.clone())));
    for n in &named {
        let _ = writeln!(o, "static void kh_{n}(kx_buf *o, k_{n} v);");
    }
    for e in &elems {
        let _ = writeln!(o, "static void kh_arr_{}(kx_buf *o, kei_arr *a);", tid(prog, e));
    }
    for s in &prog.structs {
        let mut b = format!("static void kh_{}(kx_buf *o, k_{} v) {{ ", s.name, s.name);
        for (f, ft) in &s.fields {
            let _ = write!(b, "kh_{}(o, v.{f}); ", tid(prog, ft));
        }
        b.push_str("}\n");
        o.push_str(&b);
    }
    for e in &prog.enums {
        let mut b = format!("static void kh_{}(kx_buf *o, k_{} v) {{ kh_int(o, v.tag); switch (v.tag) {{ ", e.name, e.name);
        for (vi, v) in e.variants.iter().enumerate() {
            let _ = write!(b, "case {vi}: ");
            for (i, ft) in v.fields.iter().enumerate() {
                let _ = write!(b, "kh_{}(o, v.{}__{i}); ", tid(prog, ft), v.name);
            }
            b.push_str("break; ");
        }
        b.push_str("} }\n");
        o.push_str(&b);
    }
    for e in &elems {
        let (eid, ect) = (tid(prog, e), cty(prog, e));
        let _ = writeln!(
            o,
            "static void kh_arr_{eid}(kx_buf *o, kei_arr *a) {{ kh_int(o, a->len); for (int64_t i = 0; i < a->len; i++) kh_{eid}(o, (({ect} *)a->data)[i]); }}"
        );
    }
    o
}

/// How an action parameter takes its values: from a range, or one by one
/// (`n` values: a Bool or the variants of an enum without fields).
enum Dom<'a> {
    Range(&'a str, &'a str),
    Values(u64),
}

/// The explorer for every protocol of `prog`, and its `main`. `prog` is the
/// program after `c_program` (C identifiers); harness printers (`kp_*`)
/// must be defined before this code.
pub fn explorer(prog: &Program) -> Result<String, String> {
    let mut o = encoders(prog);
    o.push_str(
        r#"
static uint64_t kx_hash(const unsigned char *b, size_t n) { uint64_t h = 1469598103934665603ULL; for (size_t i = 0; i < n; i++) { h ^= b[i]; h *= 1099511628211ULL; } return h ? h : 1; }
"#,
    );
    let mut cases = String::new();
    for (pi, pr) in prog.protocols.iter().enumerate() {
        o.push_str(&one(prog, pi, pr)?);
        let _ = writeln!(cases, "        case {pi}: return kx{pi}_run(depth, mutant, limit);");
    }
    let _ = write!(
        o,
        r#"int main(int argc, char **argv) {{
    setvbuf(stdout, NULL, _IOLBF, 0);
    if (argc < 5) return 2;
    int which = atoi(argv[1]); int64_t depth = atoll(argv[2]); int mutant = atoi(argv[3]); int64_t limit = atoll(argv[4]);
    switch (which) {{
{cases}    }}
    return 2;
}}
"#
    );
    Ok(o)
}

fn one(prog: &Program, pi: usize, pr: &Protocol) -> Result<String, String> {
    let sd = prog.find_struct(&pr.state).ok_or_else(|| format!("protocol `{}`: no state struct", pr.name))?;
    let st = format!("k_{}", pr.state);
    let fields: Vec<&String> = sd.fields.iter().map(|(f, _)| f).collect();
    let state_ty = TypeRef::Named(pr.state.clone());
    let rc = prog.has_rc(&state_ty);
    let share = |x: &str| if rc { format!("ks_{}({x})", pr.state) } else { x.to_string() };
    let release = |x: &str| if rc { format!("kr_{}({x});", pr.state) } else { String::new() };
    let vals = |s: &str| fields.iter().map(|f| format!("{s}.{f}")).collect::<Vec<_>>();
    let ptrs = |s: &str| fields.iter().map(|f| format!("&{s}.{f}")).collect::<Vec<_>>();
    let maxp = pr.actions.iter().map(|a| a.params.len()).max().unwrap_or(0).max(1);
    let mut o = String::new();
    let p = format!("kx{pi}");
    let _ = write!(
        o,
        r#"
/* ---- protocol {name} */
typedef struct {{ {st} s; int64_t parent; int act; int64_t args[{maxp}]; int64_t depth; unsigned char *key; size_t keyn; uint64_t hash; }} {p}_node;
static {p}_node *{p}_nodes; static int64_t {p}_n, {p}_cap;
static int64_t *{p}_tab; static int64_t {p}_tabn;
static uint64_t {p}_counts[{nact}];
static void {p}_key({p}_node *x) {{ kx_buf b = {{0, 0, 0}}; kh_{state}(&b, x->s); x->key = b.b; x->keyn = b.n; x->hash = kx_hash(b.b, b.n); }}
/* the index of a state equal to x, or -1 */
static int64_t {p}_find(const {p}_node *x) {{
    if (!{p}_tabn) return -1;
    for (int64_t i = (int64_t)(x->hash & (uint64_t)({p}_tabn - 1));; i = (i + 1) & ({p}_tabn - 1)) {{
        int64_t k = {p}_tab[i];
        if (k < 0) return -1;
        const {p}_node *y = &{p}_nodes[k];
        if (y->hash == x->hash && y->keyn == x->keyn && memcmp(y->key, x->key, x->keyn) == 0) return k;
    }}
}}
static void {p}_place(int64_t k) {{
    for (int64_t i = (int64_t)({p}_nodes[k].hash & (uint64_t)({p}_tabn - 1));; i = (i + 1) & ({p}_tabn - 1))
        if ({p}_tab[i] < 0) {{ {p}_tab[i] = k; return; }}
}}
static int64_t {p}_add(const {p}_node *x) {{
    if ({p}_n == {p}_cap) {{ {p}_cap = {p}_cap ? {p}_cap * 2 : 1024; {p}_nodes = ({p}_node *)realloc({p}_nodes, (size_t){p}_cap * sizeof *{p}_nodes); }}
    {p}_nodes[{p}_n] = *x;
    if (({p}_n + 1) * 2 > {p}_tabn) {{
        {p}_tabn = {p}_tabn ? {p}_tabn * 2 : 2048;
        {p}_tab = (int64_t *)realloc({p}_tab, (size_t){p}_tabn * sizeof *{p}_tab);
        for (int64_t i = 0; i < {p}_tabn; i++) {p}_tab[i] = -1;
        for (int64_t k = 0; k < {p}_n; k++) {p}_place(k);
    }}
    {p}_place({p}_n);
    return {p}_n++;
}}
"#,
        name = pr.name,
        state = pr.state,
        nact = pr.actions.len().max(1),
    );
    // invariants: the index of the first that fails, or -1
    let mut inv = format!("static int {p}_inv(const {st} *s) {{\n    (void)s;\n");
    for (ii, i) in pr.invariants.iter().enumerate() {
        let _ = writeln!(
            inv,
            "    {{ kei_spec_ovf = 0; bool ok = k_{}({}); if (!ok || kei_spec_ovf) return {ii}; }}",
            i.func,
            vals("(*s)").join(", ")
        );
    }
    inv.push_str("    return -1;\n}\n");
    o.push_str(&inv);
    // printing: the arguments of an action, and the trace to a state
    let mut pargs = format!("static void {p}_print_args(int act, const int64_t *a) {{\n    (void)a;\n    switch (act) {{\n");
    let mut names = Vec::new();
    let mut doms: Vec<Vec<Dom>> = Vec::new();
    for (ai, a) in pr.actions.iter().enumerate() {
        let f = prog.find_fn(&a.func).ok_or_else(|| format!("protocol `{}`: no function for action `{}`", pr.name, a.label))?;
        let own = &f.params[fields.len()..];
        if own.len() != a.params.len() {
            return Err(format!("protocol `{}`: action `{}` has unexpected parameters", pr.name, a.label));
        }
        let mut ds = Vec::new();
        let _ = write!(pargs, "    case {ai}: ");
        for (k, (q, fp)) in a.params.iter().zip(own).enumerate() {
            let sep = if k > 0 { "printf(\",\"); " } else { "" };
            let base = prog.base(&fp.ty);
            let d = match (&q.range, &base) {
                (Some((lo, hi)), _) => {
                    let _ = write!(pargs, "{sep}printf(\"\\\"{}\\\":%lld\", (long long)a[{k}]); ", q.name);
                    Dom::Range(lo, hi)
                }
                (None, TypeRef::Bool) => {
                    let _ = write!(pargs, "{sep}printf(\"\\\"{}\\\":%s\", a[{k}] ? \"true\" : \"false\"); ", q.name);
                    Dom::Values(2)
                }
                (None, TypeRef::Named(n)) if prog.find_enum(n).is_some_and(|e| e.variants.iter().all(|v| v.fields.is_empty())) => {
                    let e = prog.find_enum(n).unwrap();
                    let _ = write!(
                        pargs,
                        "{sep}printf(\"\\\"{}\\\":\"); {{ k_{n} v; memset(&v, 0, sizeof v); v.tag = (int)a[{k}]; kp_{n}_(v); }} ",
                        q.name
                    );
                    Dom::Values(e.variants.len() as u64)
                }
                _ => return Err(format!("protocol `{}`: parameter `{}` of action `{}` cannot be enumerated", pr.name, q.name, a.label)),
            };
            ds.push(d);
        }
        pargs.push_str("break;\n");
        names.push(a.label.clone());
        doms.push(ds);
    }
    pargs.push_str("    }\n}\n");
    o.push_str(&pargs);
    let labels: Vec<String> = names.iter().map(|n| format!("\"{n}\"")).collect();
    let inv_labels: Vec<String> = pr.invariants.iter().map(|i| format!("\"{}\"", i.label)).collect();
    let _ = write!(
        o,
        r#"static const char *{p}_acts[] = {{ {acts} }};
static const char *{p}_invs[] = {{ {invs} }};
static void {p}_trace(int64_t k) {{
    int64_t n = 0; for (int64_t j = k; j >= 0; j = {p}_nodes[j].parent) n++;
    int64_t *path = (int64_t *)malloc((size_t)n * sizeof *path);
    for (int64_t j = k, i = n - 1; j >= 0; j = {p}_nodes[j].parent, i--) path[i] = j;
    printf("[");
    for (int64_t i = 0; i < n; i++) {{
        const {p}_node *x = &{p}_nodes[path[i]];
        if (i) printf(",");
        if (x->act < 0) printf("{{\"action\":\"init\",\"args\":{{}},\"state\":");
        else {{ printf("{{\"action\":\"%s\",\"args\":{{", {p}_acts[x->act]); {p}_print_args(x->act, x->args); printf("}},\"state\":"); }}
        kp_{state}_(x->s); printf("}}");
    }}
    printf("]");
    free(path);
}}
static void {p}_counts_json(void) {{
    printf("\"actions\":{{");
    for (int i = 0; i < {nact}; i++) printf("%s\"%s\":%llu", i ? "," : "", {p}_acts[i], (unsigned long long){p}_counts[i]);
    printf("}}");
}}
/* report a violation in the state k (already added) and stop */
static int {p}_violation(const char *kind, const char *name, const char *msg, int line, int64_t k, int64_t depth) {{
    printf("{{\"status\":\"violation\",\"kind\":\"%s\",\"name\":", kind); kr_json_str(name);
    printf(",\"message\":"); kr_json_str(msg ? msg : ""); printf(",\"line\":%d,\"depth\":%lld,\"states\":%lld,", line, (long long)depth, (long long){p}_n);
    {p}_counts_json(); printf(",\"trace\":"); {p}_trace(k); printf("}}\n");
    return 1;
}}
"#,
        acts = if labels.is_empty() { "\"\"".to_string() } else { labels.join(", ") },
        invs = if inv_labels.is_empty() { "\"\"".to_string() } else { inv_labels.join(", ") },
        state = pr.state,
        nact = pr.actions.len(),
    );
    // one function per action: try every argument from state `from`
    for (ai, a) in pr.actions.iter().enumerate() {
        let f = prog.find_fn(&a.func).unwrap();
        let own = &f.params[fields.len()..];
        let arg = |k: usize| -> String {
            match prog.base(&own[k].ty) {
                TypeRef::Bool => format!("(a[{k}] != 0)"),
                TypeRef::Named(n) if prog.find_enum(&n).is_some() => {
                    format!("({{ k_{n} v_; memset(&v_, 0, sizeof v_); v_.tag = (int)a[{k}]; v_; }})")
                }
                _ => format!("a[{k}]"),
            }
        };
        let args_all: Vec<String> = (0..own.len()).map(arg).collect();
        let pre_args: Vec<String> = vals("t").into_iter().chain(args_all.iter().cloned()).collect();
        let call_args: Vec<String> = ptrs("t").into_iter().chain(args_all.iter().cloned()).collect();
        let mut loops = String::new();
        let mut close = String::new();
        for (k, d) in doms[ai].iter().enumerate() {
            let prev: Vec<String> = vals("cur").into_iter().chain((0..k).map(arg)).collect();
            match d {
                Dom::Range(lo, hi) => {
                    let _ = writeln!(
                        loops,
                        "    {{ kei_spec_ovf = 0; int64_t lo{k} = k_{lo}({pa}); int64_t hi{k} = k_{hi}({pa}); if (kei_spec_ovf) return 0;\n    for (a[{k}] = lo{k}; a[{k}] < hi{k}; a[{k}]++) {{",
                        pa = prev.join(", ")
                    );
                }
                Dom::Values(n) => {
                    let _ = writeln!(loops, "    {{ for (a[{k}] = 0; a[{k}] < {n}; a[{k}]++) {{");
                }
            }
            close.push_str("    } }\n");
        }
        let _ = write!(
            o,
            r#"/* action {label}: every argument from state `from`; returns 1 after a violation */
static int {p}_act{ai}(int64_t from, int mutant, int64_t depth, int64_t limit, int *full) {{
    int64_t a[{maxp}] = {{0}};
    {st} cur = {p}_nodes[from].s;
{loops}    do {{
        {st} t = {share_cur};
        if (setjmp(kei_jb)) {{
            kei_testing = 0;
            {p}_node x; memset(&x, 0, sizeof x); x.s = t; x.parent = from; x.act = {ai}; memcpy(x.args, a, sizeof a); x.depth = depth;
            {p}_key(&x); int64_t k = {p}_add(&x); {p}_counts[{ai}]++;
            return {p}_violation("action", "{label}", kei_fail_msg, kei_fail_line, k, depth);
        }}
        if (mutant != {ai}) {{
            kei_spec_ovf = 0;
            if (!k_{func}__pre({pre}) || kei_spec_ovf) {{ {release_t} continue; }}
            kei_testing = 1; k_{func}({call}); kei_testing = 0;
        }} else {{
            kei_testing = 1; k_{func}__body({call}); kei_testing = 0;
        }}
        {p}_counts[{ai}]++;
        {p}_node x; memset(&x, 0, sizeof x); x.s = t; x.parent = from; x.act = {ai}; memcpy(x.args, a, sizeof a); x.depth = depth;
        {p}_key(&x);
        if ({p}_find(&x) >= 0) {{ free(x.key); {release_t} continue; }}
        if ({p}_n >= limit) {{ free(x.key); {release_t} *full = 1; continue; }}
        int64_t k = {p}_add(&x);
        int bad = {p}_inv(&{p}_nodes[k].s);
        if (bad >= 0) return {p}_violation("invariant", {p}_invs[bad], "", 0, k, depth);
    }} while (0);
{close}    return 0;
}}
"#,
            label = a.label,
            func = a.func,
            share_cur = share("cur"),
            pre = pre_args.join(", "),
            call = call_args.join(", "),
            release_t = release("t"),
        );
    }
    let mut steps = String::new();
    for ai in 0..pr.actions.len() {
        let _ = writeln!(steps, "            if ({p}_act{ai}(i, mutant, d + 1, limit, &full)) return 1;");
    }
    let _ = write!(
        o,
        r#"static int {p}_run(int64_t depth, int mutant, int64_t limit) {{
    int full = 0;
    {p}_node x; memset(&x, 0, sizeof x); x.parent = -1; x.act = -1;
    if (setjmp(kei_jb)) {{
        kei_testing = 0;
        printf("{{\"status\":\"violation\",\"kind\":\"init\",\"name\":\"init\",\"message\":"); kr_json_str(kei_fail_msg ? kei_fail_msg : "");
        printf(",\"line\":%d,\"depth\":0,\"states\":0,", kei_fail_line); {p}_counts_json(); printf(",\"trace\":[]}}\n");
        return 1;
    }}
    kei_testing = 1; x.s = k_{init}(); kei_testing = 0;
    {p}_key(&x);
    int64_t k0 = {p}_add(&x);
    int bad = {p}_inv(&{p}_nodes[k0].s);
    if (bad >= 0) return {p}_violation("invariant", {p}_invs[bad], "", 0, k0, 0);
    /* breadth first: the states of depth d are those added since `start` */
    int64_t start = 0, d = 0, frontier = 1;
    while (d < depth && frontier > 0) {{
        int64_t end = {p}_n;
        for (int64_t i = start; i < end; i++) {{
{steps}        }}
        start = end; frontier = {p}_n - end; d++;
    }}
    printf("{{\"status\":\"ok\",\"depth\":%lld,\"states\":%lld,\"complete\":%s,\"truncated\":%s,", (long long)d, (long long){p}_n, frontier == 0 && !full ? "true" : "false", full ? "true" : "false");
    {p}_counts_json(); printf("}}\n");
    return 0;
}}
"#,
        init = pr.init,
    );
    Ok(o)
}
