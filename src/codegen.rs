//! C code generation.
//!
//! Two modes:
//! - `Trusted`: the program has been fully verified, so arithmetic and array
//!   indexing are emitted as plain C and contracts are erased.
//! - `Checked`: arithmetic traps on overflow, indexing is bounds-checked, and
//!   contracts are checked at run time. Used by `--no-verify` builds and by the
//!   property-based test harness.
//!
//! Memory: arrays and strings are reference-counted, copy-on-write buffers,
//! which gives value semantics. Every local owns one reference and releases it
//! when its block ends or the function returns; parameters are borrowed; fresh
//! values used in borrowing positions live in statement temporaries that are
//! released after the statement. Compile the C with `-DKEI_TRACK_ALLOC` to
//! count live buffers at exit.

use crate::ast::*;
use crate::verify::tid;
use std::collections::HashMap;
use std::fmt::Write;

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Trusted,
    Checked,
}

pub struct Cg<'a> {
    prog: &'a Program,
    fns: HashMap<&'a str, &'a FnDecl>,
    types: HashMap<&'a str, &'a TypeAlias>,
    structs: HashMap<&'a str, &'a StructDecl>,
    enums: HashMap<&'a str, &'a EnumDecl>,
    variants: HashMap<&'a str, (&'a EnumDecl, usize)>,
    rc_cache: HashMap<&'a str, bool>,
    mode: Mode,
    out: String,
    vars: Vec<HashMap<String, TypeRef>>,
    tmp: usize,
    /// temporaries of the statement being emitted: fresh reference-counted
    /// values used in borrowing positions, released after the statement
    temps: Vec<(String, TypeRef)>,
    /// owned locals per block, released when the block ends or on `return`
    owned_frames: Vec<Vec<(String, TypeRef)>>,
    /// Nonzero while emitting code that cannot host statement temporaries
    /// (quantifier loops, single-expression helper functions)
    no_hoist: usize,
}

const RUNTIME: &str = r#"#include <stdint.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <setjmp.h>
#include <errno.h>
#include <dirent.h>
#include <sys/stat.h>
#include <limits.h>
#ifdef _WIN32
#include <process.h>
#else
#include <unistd.h>
#include <sys/wait.h>
#endif

typedef struct { int _unused; } kei_io;
static int kei_argc = 0;
static char **kei_argv = 0;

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

/* Reference-counted copy-on-write arrays (value semantics).
   Immortal static buffers (empty / 1-byte strings) start at rc = 2^60 so
   share/release/COW need no extra branch to handle them. */
typedef struct kei_arr { union { int64_t rc; struct kei_arr *next; }; int64_t len; int64_t cap; int64_t esz; _Alignas(16) unsigned char data[]; } kei_arr;
typedef struct { union { int64_t rc; kei_arr *next; }; int64_t len; int64_t cap; int64_t esz; _Alignas(16) unsigned char data[16]; } kei_static_str;
#define KEI_IMMORTAL_RC (INT64_C(1) << 60)
static kei_static_str kei_empty_str = { { KEI_IMMORTAL_RC }, 0, 0, 1, {0} };
#define K_B1(x) { { KEI_IMMORTAL_RC }, 1, 1, 1, {(unsigned char)(x)} }
#define K_B4(x) K_B1(x), K_B1((x)+1), K_B1((x)+2), K_B1((x)+3)
#define K_B16(x) K_B4(x), K_B4((x)+4), K_B4((x)+8), K_B4((x)+12)
#define K_B64(x) K_B16(x), K_B16((x)+16), K_B16((x)+32), K_B16((x)+48)
static kei_static_str kei_byte_strs[256] = { K_B64(0), K_B64(64), K_B64(128), K_B64(192) };

#ifdef KEI_TRACK_ALLOC
/* Debug aid: count live buffers and report them at exit (used by the test suite). */
static int64_t kei_live = 0;
static void kei_report_live(void) { fprintf(stderr, "kei-alloc: live=%lld\n", (long long)kei_live); }
static int kei_live_reg = 0;
#define KEI_ALLOCATED() do { if (!kei_live_reg) { kei_live_reg = 1; atexit(kei_report_live); } kei_live++; } while (0)
#define KEI_FREED() (kei_live--)
#else
#define KEI_ALLOCATED() ((void)0)
#define KEI_FREED() ((void)0)
#endif
#if defined(__GNUC__) || defined(__clang__)
#define KEI_NOINLINE __attribute__((noinline))
#else
#define KEI_NOINLINE
#endif
/* Small-buffer LIFO free lists for 32-, 64-, and 128-byte payloads. */
static kei_arr *kei_pool[3] = {0, 0, 0};
static int kei_pool_n[3] = {0, 0, 0};
static inline kei_arr *kei_pool_get(int cls, int64_t bytes) {
    kei_arr *a = kei_pool[cls];
    if (a) { kei_pool[cls] = a->next; kei_pool_n[cls]--; return a; }
    a = (kei_arr *)malloc(sizeof(kei_arr) + (size_t)bytes);
    if (!a) { fputs("kei: out of memory\n", stderr); exit(102); }
    return a;
}
static KEI_NOINLINE kei_arr *kei_arr_alloc(int64_t n, int64_t esz, int line) {
    if (n < 0) kei_fail("negative array length", line);
    if (n > (INT64_MAX / 2) / (esz ? esz : 1)) kei_fail("array too large", line);
    int64_t need = (n ? n : 1) * esz;
    kei_arr *a;
    int64_t cap = n;
    if (esz > 0 && need <= 128) {
        int cls = need <= 32 ? 0 : (need <= 64 ? 1 : 2);
        int64_t bytes = (int64_t)32 << cls;
        if (bytes % esz == 0) {
            a = kei_pool_get(cls, bytes);
            cap = bytes / esz;
            a->rc = 1; a->len = n; a->cap = cap; a->esz = esz;
            KEI_ALLOCATED();
            return a;
        }
    }
    a = (kei_arr *)malloc(sizeof(kei_arr) + (size_t)need);
    if (!a) { fputs("kei: out of memory\n", stderr); exit(102); }
    a->rc = 1; a->len = n; a->cap = cap; a->esz = esz;
    KEI_ALLOCATED();
    return a;
}
static inline kei_arr *kei_share(kei_arr *a) { a->rc++; return a; }
static KEI_NOINLINE kei_arr *kei_unique(kei_arr *a, void (*share_elem)(void *), int line) {
    if (a->rc == 1) return a;
    kei_arr *b = kei_arr_alloc(a->len, a->esz, line);
    memcpy(b->data, a->data, (size_t)(a->len * a->esz));
    a->rc--;
    if (share_elem) for (int64_t i = 0; i < b->len; i++) share_elem(b->data + i * b->esz);
    return b;
}
static KEI_NOINLINE void kei_release_slow(kei_arr *a, void (*release_elem)(void *)) {
    if (release_elem) for (int64_t i = 0; i < a->len; i++) release_elem(a->data + i * a->esz);
    KEI_FREED();
    int64_t bcap = a->cap * a->esz;
    if (bcap == 32 && kei_pool_n[0] < 64) { a->next = kei_pool[0]; kei_pool[0] = a; kei_pool_n[0]++; return; }
    if (bcap == 64 && kei_pool_n[1] < 64) { a->next = kei_pool[1]; kei_pool[1] = a; kei_pool_n[1]++; return; }
    if (bcap == 128 && kei_pool_n[2] < 64) { a->next = kei_pool[2]; kei_pool[2] = a; kei_pool_n[2]++; return; }
    free(a);
}
static inline void kei_release(kei_arr *a, void (*release_elem)(void *)) {
    if (!a || --a->rc > 0) return;
    kei_release_slow(a, release_elem);
}
/* Append one element (esz bytes at elem, already owned) to the array in *pa.
   In place when the buffer is unique, amortized O(1); copies when shared. */
static KEI_NOINLINE void kei_push(kei_arr **pa, const void *elem, void (*share_elem)(void *), int line) {
    kei_arr *a = *pa;
    if (a->rc > 1 || a->len == a->cap) {
        /* from the length, not the old capacity: copies of shared buffers must not keep doubling */
        int64_t cap = a->len < 4 ? 4 : a->len * 2;
        if (cap < a->len + 1) cap = a->len + 1;
        if (cap > (INT64_MAX / 4) / (a->esz ? a->esz : 1)) kei_fail("array too large", line);
        if (a->rc > 1) {
            kei_arr *b = (kei_arr *)malloc(sizeof(kei_arr) + (size_t)cap * (size_t)a->esz);
            if (!b) { fputs("kei: out of memory\n", stderr); exit(102); }
            memcpy(b, a, sizeof(kei_arr) + (size_t)(a->len * a->esz));
            b->rc = 1; b->cap = cap;
            KEI_ALLOCATED();
            a->rc--;
            if (share_elem) for (int64_t i = 0; i < b->len; i++) share_elem(b->data + i * b->esz);
            a = b;
        } else {
            kei_arr *b = (kei_arr *)realloc(a, sizeof(kei_arr) + (size_t)cap * (size_t)a->esz);
            if (!b) { fputs("kei: out of memory\n", stderr); exit(102); }
            a = b; a->cap = cap;
        }
    }
    memcpy(a->data + a->len * a->esz, elem, (size_t)a->esz);
    a->len++;
    *pa = a;
}
/* push(xs, v) as a value: a new array, xs unchanged. */
static kei_arr *kei_pushed(kei_arr *a, const void *elem, void (*share_elem)(void *), int line) {
    kei_arr *b = kei_share(a);
    kei_push(&b, elem, share_elem, line);
    return b;
}
static inline void *kei_at(kei_arr *a, int64_t i, int line) {
    if (i < 0 || i >= a->len) kei_fail("array index out of bounds", line);
    return a->data + i * a->esz;
}

/* Str: an immutable byte string, a kei_arr with 1-byte elements. */
static KEI_NOINLINE kei_arr *kei_str_lit_alloc(const char *s, int64_t n) {
    kei_arr *a;
    if (n <= 32) {
        a = kei_pool_get(0, 32);
        a->rc = 1; a->len = n; a->cap = 32; a->esz = 1;
        KEI_ALLOCATED();
    } else {
        a = kei_arr_alloc(n, 1, 0);
    }
    memcpy(a->data, s, (size_t)n);
    return a;
}
/* A string literal: allocated once, on first use, and never freed (its count
   starts high, so copy-on-write always copies it before a change). */
static kei_arr *kei_str_pin(const char *s, int64_t n) {
    kei_arr *a = (kei_arr *)malloc(sizeof(kei_arr) + (size_t)(n ? n : 1));
    if (!a) { fputs("kei: out of memory\n", stderr); exit(102); }
    a->rc = INT64_MAX / 4; a->len = n; a->cap = n; a->esz = 1;
    memcpy(a->data, s, (size_t)n);
    return a;
}
#define KEI_LIT(s, n) ({ static kei_arr *k_lit_; if (!k_lit_) k_lit_ = kei_str_pin(s, n); k_lit_; })
static inline kei_arr *kei_str_lit(const char *s, int64_t n) {
    if (n == 0) return (kei_arr *)&kei_empty_str;
    if (n == 1) return (kei_arr *)&kei_byte_strs[(unsigned char)s[0]];
    return kei_str_lit_alloc(s, n);
}
static KEI_NOINLINE kei_arr *kei_str_cat(kei_arr *a, kei_arr *b, int line) {
    if (a->len == 0) return kei_share(b);
    if (b->len == 0) return kei_share(a);
    if (a->len > INT64_MAX / 4 - b->len) kei_fail("string length overflow", line);
    kei_arr *r = kei_arr_alloc(a->len + b->len, 1, line);
    memcpy(r->data, a->data, (size_t)a->len);
    memcpy(r->data + a->len, b->data, (size_t)b->len);
    return r;
}
/* s = s + t, in place when s is unique (amortized O(len t)). */
static KEI_NOINLINE void kei_str_append(kei_arr **ps, kei_arr *t, int line) {
    if (t->len == 0) return;
    kei_arr *a = *ps;
    if (a->len == 0) {
        *ps = kei_share(t);
        kei_release(a, 0);
        return;
    }
    if (t == a) { /* s = s + s */
        kei_arr *r = kei_str_cat(a, a, line);
        kei_release(a, 0);
        *ps = r;
        return;
    }
    if (a->len > INT64_MAX / 4 - t->len) kei_fail("string length overflow", line);
    int64_t need = a->len + t->len;
    if (a->rc > 1 || need > a->cap) {
        int64_t cap = a->len * 2 > need ? a->len * 2 : need;
        if (cap < 32) cap = 32;
        if (a->rc > 1) {
            kei_arr *b = kei_arr_alloc(cap, 1, line);
            memcpy(b->data, a->data, (size_t)a->len); b->len = a->len;
            a->rc--;
            a = b;
        } else {
            kei_arr *b = (kei_arr *)realloc(a, sizeof(kei_arr) + (size_t)cap);
            if (!b) { fputs("kei: out of memory\n", stderr); exit(102); }
            a = b; a->cap = cap;
        }
    }
    memcpy(a->data + a->len, t->data, (size_t)t->len);
    a->len = need;
    *ps = a;
}
static kei_arr *kei_str_sub(kei_arr *s, int64_t lo, int64_t hi, int line) {
    if (lo < 0 || lo > hi || hi > s->len) kei_fail("substring out of bounds", line);
    if (lo == hi) return (kei_arr *)&kei_empty_str;
    if (lo == 0 && hi == s->len) return kei_share(s);
    return kei_str_lit((const char *)s->data + lo, hi - lo);
}
static bool kei_str_eq(kei_arr *a, kei_arr *b) {
    if (a == b) return true;
    return a->len == b->len && memcmp(a->data, b->data, (size_t)a->len) == 0;
}
static kei_arr *kei_str_of_int(int64_t v) {
    char buf[24];
    char *e = buf + sizeof buf, *p = e;
    uint64_t u = v < 0 ? 0 - (uint64_t)v : (uint64_t)v;
    do { *--p = (char)('0' + u % 10); u /= 10; } while (u);
    if (v < 0) *--p = '-';
    return kei_str_lit(p, (int64_t)(e - p));
}
static kei_arr *kei_str_byte(int64_t b, int line) {
    if (b < 0 || b > 255) kei_fail("byte out of range", line);
    return (kei_arr *)&kei_byte_strs[(unsigned char)b];
}
static inline int64_t kei_str_at(kei_arr *s, int64_t i, int line) {
    if (i < 0 || i >= s->len) kei_fail("string index out of bounds", line);
    return s->data[i];
}
static char *kei_cstr(kei_arr *s) {
    char *p = (char *)malloc((size_t)s->len + 1);
    if (!p) { fputs("kei: out of memory\n", stderr); exit(102); }
    memcpy(p, s->data, (size_t)s->len); p[s->len] = 0;
    return p;
}
static kei_arr *kei_read_all(FILE *fp) {
    size_t cap = 4096, n = 0; unsigned char *buf = (unsigned char *)malloc(cap);
    if (!buf) return 0;
    for (;;) {
        if (n == cap) { cap *= 2; unsigned char *nb = (unsigned char *)realloc(buf, cap); if (!nb) { free(buf); return 0; } buf = nb; }
        size_t r = fread(buf + n, 1, cap - n, fp);
        n += r;
        if (r == 0) break;
    }
    if (ferror(fp)) { free(buf); return 0; }
    kei_arr *a = kei_str_lit((const char *)buf, (int64_t)n);
    free(buf);
    return a;
}
static int kei_cmp_names(const void *a, const void *b) {
    kei_arr *x = *(kei_arr *const *)a, *y = *(kei_arr *const *)b;
    int64_t n = x->len < y->len ? x->len : y->len;
    int c = memcmp(x->data, y->data, (size_t)n);
    return c ? c : (x->len > y->len) - (x->len < y->len);
}
/* Directory entries sorted by name; directories get a trailing '/'. NULL on error. */
static kei_arr *kei_list_dir(kei_arr *path) {
    char *p = kei_cstr(path);
    DIR *d = opendir(p);
    if (!d) { free(p); return 0; }
    kei_arr *a = kei_arr_alloc(0, sizeof(kei_arr *), 0);
    struct dirent *e;
    while ((e = readdir(d))) {
        if (!strcmp(e->d_name, ".") || !strcmp(e->d_name, "..")) continue;
        size_t pl = strlen(p), nl = strlen(e->d_name);
        char *full = (char *)malloc(pl + nl + 2);
        if (!full) { fputs("kei: out of memory\n", stderr); exit(102); }
        memcpy(full, p, pl); full[pl] = '/'; memcpy(full + pl + 1, e->d_name, nl + 1);
        struct stat st;
        int dir = stat(full, &st) == 0 && S_ISDIR(st.st_mode);
        free(full);
        kei_arr *s = kei_arr_alloc((int64_t)nl + dir, 1, 0);
        memcpy(s->data, e->d_name, nl);
        if (dir) s->data[nl] = '/';
        kei_push(&a, &s, 0, 0);
    }
    closedir(d);
    free(p);
    qsort(a->data, (size_t)a->len, sizeof(kei_arr *), kei_cmp_names);
    return a;
}
static kei_arr *kei_real_path(kei_arr *path) {
    char *p = kei_cstr(path);
    char buf[PATH_MAX];
#ifdef _WIN32
    struct stat st;
    char *r = _fullpath(buf, p, PATH_MAX);
    if (r && stat(buf, &st) != 0) r = NULL;
#else
    char *r = realpath(p, buf);
#endif
    free(p);
    if (!r) return kei_str_lit("", 0);
    return kei_str_lit(buf, (int64_t)strlen(buf));
}
static int64_t kei_run(kei_arr *argv) {
    int64_t n = argv->len;
    char **a = malloc((size_t)(n + 1) * sizeof(char *));
    for (int64_t i = 0; i < n; i++) a[i] = kei_cstr(((kei_arr **)argv->data)[i]);
    a[n] = NULL;
    fflush(stdout);
    fflush(stderr);
    int64_t r = -1;
    if (n > 0) {
#ifdef _WIN32
        r = _spawnvp(_P_WAIT, a[0], (const char *const *)a);
#else
        pid_t pid = fork();
        if (pid == 0) {
            execvp(a[0], a);
            _exit(127);
        }
        int st;
        if (pid > 0 && waitpid(pid, &st, 0) == pid && WIFEXITED(st)) r = WEXITSTATUS(st);
#endif
    }
    for (int64_t i = 0; i < n; i++) free(a[i]);
    free(a);
    return r;
}
static kei_arr *kei_getenv(kei_arr *name) {
    char *p = kei_cstr(name);
    const char *e = getenv(p);
    free(p);
    if (!e) return kei_str_lit("", 0);
    return kei_str_lit(e, (int64_t)strlen(e));
}
static void kse_str(void *p) { kei_share(*(kei_arr **)p); }
static void kre_str(void *p) { kei_release(*(kei_arr **)p, 0); }
static void kei_println_s(kei_arr *s) { fwrite(s->data, 1, (size_t)s->len, stdout); putchar('\n'); }

static void kei_println_int(int64_t v) { printf("%lld\n", (long long)v); }
static void kei_println_bool(bool v) { puts(v ? "true" : "false"); }
static void kei_println_arr_int(kei_arr *a) {
    putchar('[');
    for (int64_t i = 0; i < a->len; i++) printf(i ? ", %lld" : "%lld", (long long)((int64_t *)a->data)[i]);
    puts("]");
}
static void kei_println_arr_bool(kei_arr *a) {
    putchar('[');
    for (int64_t i = 0; i < a->len; i++) printf("%s%s", i ? ", " : "", ((bool *)a->data)[i] ? "true" : "false");
    puts("]");
}
"#;

pub fn cty(prog: &Program, t: &TypeRef) -> String {
    match prog.base(t) {
        TypeRef::Int => "int64_t".into(),
        TypeRef::Bool => "bool".into(),
        TypeRef::Io => "kei_io".into(),
        TypeRef::Str => "kei_arr *".into(),
        TypeRef::Unit => "void".into(),
        TypeRef::Named(n) => format!("k_{n}"),
        TypeRef::Array(_) => "kei_arr *".into(),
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

fn is_place(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Var(_) | ExprKind::Field(..) | ExprKind::Index(..) => true,
        // `old(p)` names the saved entry value of an `inout` parameter
        ExprKind::Call(n, _) => n == "old",
        _ => false,
    }
}

/// Struct and enum declarations in dependency order (by-value fields first).
fn ordered_types(prog: &Program) -> Vec<String> {
    fn deps(prog: &Program, t: &TypeRef, out: &mut Vec<String>) {
        if let TypeRef::Named(n) = prog.base(t) {
            if prog.find_struct(&n).is_some() || prog.find_enum(&n).is_some() {
                out.push(n);
            }
        }
    }
    let mut names: Vec<String> = prog.structs.iter().map(|s| s.name.clone()).collect();
    names.extend(prog.enums.iter().map(|e| e.name.clone()));
    let mut done: Vec<String> = Vec::new();
    while done.len() < names.len() {
        let before = done.len();
        for n in &names {
            if done.contains(n) {
                continue;
            }
            let mut d = Vec::new();
            if let Some(s) = prog.find_struct(n) {
                s.fields.iter().for_each(|(_, t)| deps(prog, t, &mut d));
            }
            if let Some(e) = prog.find_enum(n) {
                e.variants.iter().for_each(|v| v.fields.iter().for_each(|t| deps(prog, t, &mut d)));
            }
            if d.iter().all(|x| done.contains(x)) {
                done.push(n.clone());
            }
        }
        if done.len() == before {
            break; // recursive types are rejected by the type checker
        }
    }
    done
}

impl<'a> Cg<'a> {
    pub fn new(prog: &'a Program, mode: Mode) -> Self {
        let fns = prog.fns.iter().map(|f| (f.name.as_str(), f)).collect();
        let types = prog.types.iter().map(|t| (t.name.as_str(), t)).collect();
        let structs = prog.structs.iter().map(|s| (s.name.as_str(), s)).collect();
        let enums = prog.enums.iter().map(|e| (e.name.as_str(), e)).collect();
        let mut variants = HashMap::new();
        for e in &prog.enums {
            for (i, v) in e.variants.iter().enumerate() {
                variants.insert(v.name.as_str(), (e, i));
            }
        }
        let mut rc_cache = HashMap::new();
        for s in &prog.structs {
            rc_cache.insert(s.name.as_str(), prog.has_rc(&TypeRef::Named(s.name.clone())));
        }
        for e in &prog.enums {
            rc_cache.insert(e.name.as_str(), prog.has_rc(&TypeRef::Named(e.name.clone())));
        }
        Cg {
            prog,
            fns,
            types,
            structs,
            enums,
            variants,
            rc_cache,
            mode,
            out: String::with_capacity(RUNTIME.len() + prog.fns.len() * 1024),
            vars: Vec::new(),
            tmp: 0,
            temps: Vec::new(),
            owned_frames: Vec::new(),
            no_hoist: 0,
        }
    }

    fn base(&self, t: &TypeRef) -> TypeRef {
        match t {
            TypeRef::Named(n) => match self.types.get(n.as_str()) {
                Some(a) => self.base(&a.base),
                None => t.clone(),
            },
            TypeRef::Array(e) => TypeRef::Array(Box::new(self.base(e))),
            other => other.clone(),
        }
    }

    fn has_rc(&self, t: &TypeRef) -> bool {
        match self.base(t) {
            TypeRef::Array(_) | TypeRef::Str => true,
            TypeRef::Named(n) => self.rc_cache.get(n.as_str()).copied().unwrap_or(false),
            _ => false,
        }
    }

    fn tid(&self, t: &TypeRef) -> String {
        match self.base(t) {
            TypeRef::Int => "int".into(),
            TypeRef::Bool => "bool".into(),
            TypeRef::Str => "str".into(),
            TypeRef::Named(n) => n,
            TypeRef::Array(e) => format!("arr_{}", self.tid(&e)),
            _ => "unit".into(),
        }
    }

    fn cty(&self, t: &TypeRef) -> String {
        match self.base(t) {
            TypeRef::Int => "int64_t".into(),
            TypeRef::Bool => "bool".into(),
            TypeRef::Io => "kei_io".into(),
            TypeRef::Str => "kei_arr *".into(),
            TypeRef::Unit => "void".into(),
            TypeRef::Named(n) => format!("k_{n}"),
            TypeRef::Array(_) => "kei_arr *".into(),
        }
    }

    fn lookup(&self, n: &str) -> TypeRef {
        for s in self.vars.iter().rev() {
            if let Some(t) = s.get(n) {
                return t.clone();
            }
        }
        TypeRef::Int
    }

    fn fresh(&mut self, p: &str) -> String {
        self.tmp += 1;
        format!("{p}{}", self.tmp)
    }

    /// Wrap a value that is being copied into a new home so that shared arrays
    /// are reference counted.
    fn share(&self, code: String, ty: &TypeRef) -> String {
        if !self.has_rc(ty) {
            return code;
        }
        match self.base(ty) {
            TypeRef::Array(_) | TypeRef::Str => format!("kei_share({code})"),
            TypeRef::Named(n) => format!("ks_{n}({code})"),
            _ => code,
        }
    }

    /// C statement that drops one reference held by `code`, if the type holds any.
    fn release(&self, code: &str, ty: &TypeRef) -> Option<String> {
        if !self.has_rc(ty) {
            return None;
        }
        Some(match self.base(ty) {
            TypeRef::Str => format!("kei_release({code}, 0);"),
            TypeRef::Array(e) => {
                let re = if self.has_rc(&e) { format!("kre_{}", self.tid(&e)) } else { "0".into() };
                format!("kei_release({code}, {re});")
            }
            TypeRef::Named(n) => format!("kr_{n}({code});"),
            _ => return None,
        })
    }

    /// Expression in a borrowing position (operand, argument, scrutinee). A
    /// fresh reference-counted value is parked in a statement temporary so
    /// that it is released once the statement is done.
    fn borrow(&mut self, e: &Expr, spec: bool) -> (String, TypeRef) {
        let (c, t) = self.expr(e, spec);
        if self.no_hoist > 0 || is_place(e) || !self.has_rc(&t) || matches!(e.kind, ExprKind::Var(_) | ExprKind::Inout(_)) {
            return (c, t);
        }
        let name = self.fresh("k_t");
        self.temps.push((name.clone(), t.clone()));
        (format!("({name} = {c})"), t)
    }

    /// Emit a line, with the declarations of its temporaries before it and
    /// their releases after it.
    fn emit(&mut self, indent: usize, s: &str) {
        let temps = std::mem::take(&mut self.temps);
        for (n, t) in &temps {
            let d = format!("{} {n} = {{0}};", self.cty(t));
            self.line(indent, &d);
        }
        self.line(indent, s);
        for (n, t) in &temps {
            if let Some(r) = self.release(n, t) {
                self.line(indent, &r);
            }
        }
    }

    /// Declare the temporaries collected so far (for statements whose
    /// temporaries must be released before control flow continues).
    fn declare_temps(&mut self, indent: usize) -> Vec<(String, TypeRef)> {
        let temps = std::mem::take(&mut self.temps);
        for (n, t) in &temps {
            let d = format!("{} {n} = {{0}};", self.cty(t));
            self.line(indent, &d);
        }
        temps
    }

    fn release_list(&mut self, indent: usize, vars: &[(String, TypeRef)]) {
        for (n, t) in vars {
            if let Some(r) = self.release(n, t) {
                self.line(indent, &r);
            }
        }
    }

    fn own_local(&mut self, name: &str, ty: &TypeRef) {
        if self.has_rc(ty) {
            if let Some(f) = self.owned_frames.last_mut() {
                f.push((format!("v_{name}"), ty.clone()));
            }
        }
    }

    /// Expression in a copy context (binding, storing, returning).
    fn owned(&mut self, e: &Expr, spec: bool) -> (String, TypeRef) {
        let (c, t) = self.expr(e, spec);
        if is_place(e) {
            (self.share(c, &t), t)
        } else {
            (c, t)
        }
    }

    fn elem_ptr(&self, arr: &str, idx: &str, elem: &TypeRef, line: u32, checked: bool) -> String {
        let ct = self.cty(elem);
        if checked {
            format!("(*({ct} *)kei_at({arr}, {idx}, {line}))")
        } else {
            format!("((({ct} *)({arr})->data)[{idx}])")
        }
    }

    /// `spec`: specification expression (wrapping arithmetic, no traps).
    fn expr(&mut self, e: &Expr, spec: bool) -> (String, TypeRef) {
        let line = e.span.line;
        match &e.kind {
            ExprKind::Int(v) => (if *v == i64::MIN { "INT64_MIN".into() } else { format!("INT64_C({v})") }, TypeRef::Int),
            ExprKind::Bool(b) => (b.to_string(), TypeRef::Bool),
            ExprKind::Str(s) => (format!("KEI_LIT({}, {})", c_str(s), s.len()), TypeRef::Str),
            ExprKind::Var(n) => match n.as_str() {
                "result" => ("k_result".into(), self.lookup("result")),
                "self" => ("k_self".into(), self.lookup("self")),
                _ => {
                    if self.vars.iter().all(|s| !s.contains_key(n)) && self.variants.contains_key(n.as_str()) {
                        return self.expr(&Expr { kind: ExprKind::Call(n.clone(), vec![]), span: e.span }, spec);
                    }
                    (format!("v_{n}"), self.lookup(n))
                }
            },
            ExprKind::Unary(UnOp::Not, x) => (format!("(!{})", self.borrow(x, spec).0), TypeRef::Bool),
            ExprKind::Unary(UnOp::Neg, x) => {
                let a = self.borrow(x, spec).0;
                let c = if spec || self.mode == Mode::Trusted { format!("(-{a})") } else { format!("k_neg({a}, {line})") };
                (c, TypeRef::Int)
            }
            ExprKind::Binary(op, a, b) => {
                let (ta, tya) = self.borrow(a, spec);
                let tb = self.borrow(b, spec).0;
                if self.base(&tya) == TypeRef::Str {
                    match op {
                        BinOp::Add => return (format!("kei_str_cat({ta}, {tb}, {line})"), TypeRef::Str),
                        BinOp::Eq => return (format!("kei_str_eq({ta}, {tb})"), TypeRef::Bool),
                        BinOp::Ne => return (format!("(!kei_str_eq({ta}, {tb}))"), TypeRef::Bool),
                        _ => {}
                    }
                }
                let checked = !spec && self.mode == Mode::Checked;
                let c = match op {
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
                };
                let t = match op {
                    BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod => TypeRef::Int,
                    _ => TypeRef::Bool,
                };
                (c, t)
            }
            ExprKind::Quant(q, v, lo, hi, body) => {
                let ok = self.fresh("k_q");
                let tlo = self.expr(lo, true).0;
                let thi = self.expr(hi, true).0;
                let mut sc = HashMap::new();
                sc.insert(v.clone(), TypeRef::Int);
                self.vars.push(sc);
                self.no_hoist += 1;
                let tb = self.expr(body, true).0;
                self.no_hoist -= 1;
                self.vars.pop();
                let c = match q {
                    Quant::Forall => format!(
                        "({{ bool {ok} = true; for (int64_t v_{v} = {tlo}; {ok} && v_{v} < {thi}; v_{v}++) {{ if (!{tb}) {ok} = false; }} {ok}; }})"
                    ),
                    Quant::Exists => format!(
                        "({{ bool {ok} = false; for (int64_t v_{v} = {tlo}; !{ok} && v_{v} < {thi}; v_{v}++) {{ if ({tb}) {ok} = true; }} {ok}; }})"
                    ),
                };
                (c, TypeRef::Bool)
            }
            ExprKind::ArrayLit(elems) => {
                let t = self.fresh("k_a");
                let mut parts = Vec::new();
                let mut et = TypeRef::Int;
                for x in elems {
                    let (c, ty) = self.owned(x, spec);
                    et = ty;
                    parts.push(c);
                }
                let ct = self.cty(&et);
                let mut s = format!("({{ kei_arr *{t} = kei_arr_alloc({}, sizeof({ct}), {line}); ", parts.len());
                for (i, p) in parts.iter().enumerate() {
                    let _ = write!(s, "(({ct} *){t}->data)[{i}] = {p}; ");
                }
                let _ = write!(s, "{t}; }})");
                (s, TypeRef::Array(Box::new(et)))
            }
            ExprKind::Index(a, i) => {
                let (ta, ty) = self.borrow(a, spec);
                let ti = self.borrow(i, spec).0;
                if self.base(&ty) == TypeRef::Str {
                    let c = if self.mode == Mode::Checked {
                        format!("kei_str_at({ta}, {ti}, {line})")
                    } else {
                        format!("((int64_t)({ta})->data[{ti}])")
                    };
                    return (c, TypeRef::Int);
                }
                let elem = match self.base(&ty) {
                    TypeRef::Array(e) => *e,
                    _ => TypeRef::Int,
                };
                let checked = self.mode == Mode::Checked;
                (self.elem_ptr(&ta, &ti, &elem, line, checked), elem)
            }
            ExprKind::Field(x, f) => {
                let (tx, ty) = self.borrow(x, spec);
                let fty = match self.base(&ty) {
                    TypeRef::Named(n) => {
                        self.structs.get(n.as_str()).and_then(|s| s.fields.iter().find(|(k, _)| k == f).map(|x| x.1.clone()))
                    }
                    _ => None,
                }
                .unwrap_or(TypeRef::Int);
                (format!("({tx}).{f}"), fty)
            }
            ExprKind::StructLit(name, fields) => {
                let s = self.structs[name.as_str()];
                let mut parts = Vec::with_capacity(s.fields.len());
                for (f, _) in &s.fields {
                    let x = &fields.iter().find(|(n, _)| n == f).unwrap().1;
                    let (c, _) = self.owned(x, spec);
                    parts.push(format!(".{f} = {c}"));
                }
                if parts.is_empty() {
                    parts.push("._dummy = 0".into());
                }
                (format!("((k_{name}){{ {} }})", parts.join(", ")), TypeRef::Named(name.clone()))
            }
            ExprKind::Is(x, v) => {
                let (tx, _) = self.borrow(x, spec);
                let (_, vi) = self.variants[v.as_str()];
                (format!("(({tx}).tag == {vi})"), TypeRef::Bool)
            }
            ExprKind::Match(scrut, arms) => {
                let (ts, ty) = self.borrow(scrut, spec);
                let en = match self.base(&ty) {
                    TypeRef::Named(n) => self.enums[n.as_str()],
                    _ => unreachable!(),
                };
                let m = self.fresh("k_m");
                let r = self.fresh("k_r");
                let mut branches = Vec::new();
                let mut out_ty = TypeRef::Int;
                for (pat, body) in arms {
                    let (cond, binds) = self.pattern(en, pat, &m);
                    let mut sc = HashMap::new();
                    for (b, t, _) in &binds {
                        sc.insert(b.clone(), t.clone());
                    }
                    self.vars.push(sc);
                    let (c, t) = self.owned(body, spec);
                    self.vars.pop();
                    out_ty = t;
                    let decls: String = binds.iter().map(|(b, t, src)| format!("{} v_{b} = {src}; ", self.cty(t))).collect();
                    branches.push((cond, format!("{{ {decls}{r} = {c}; }}")));
                }
                let mut s = format!("({{ {} {m} = {ts}; {} {r}; ", self.cty(&ty), self.cty(&out_ty));
                for (i, (cond, b)) in branches.iter().enumerate() {
                    if i == 0 {
                        let _ = write!(s, "if ({cond}) {b} ");
                    } else if i == branches.len() - 1 {
                        let _ = write!(s, "else {b} ");
                    } else {
                        let _ = write!(s, "else if ({cond}) {b} ");
                    }
                }
                let _ = write!(s, "{r}; }})");
                (s, out_ty)
            }
            ExprKind::Call(name, args) => self.call(e, name, args, spec),
            ExprKind::Inout(n) => (format!("(&v_{n})"), self.lookup(n)),
        }
    }

    /// Condition and bindings (name, type, C source) for a pattern over `m`.
    fn pattern(&self, en: &EnumDecl, pat: &Pattern, m: &str) -> (String, Vec<(String, TypeRef, String)>) {
        match pat {
            Pattern::Wildcard => ("1".into(), Vec::new()),
            Pattern::Variant { name, binds } => {
                let vi = en.variants.iter().position(|v| &v.name == name).unwrap();
                let v = &en.variants[vi];
                let bs =
                    binds.iter().zip(&v.fields).enumerate().map(|(i, (b, t))| (b.clone(), t.clone(), format!("{m}.{name}__{i}"))).collect();
                (format!("{m}.tag == {vi}"), bs)
            }
        }
    }

    fn call(&mut self, e: &Expr, name: &str, args: &[Expr], spec: bool) -> (String, TypeRef) {
        let line = e.span.line;
        match name {
            // only compiled in checked-mode postconditions
            "old" => {
                let (_, t) = self.expr(&args[0], spec);
                if let ExprKind::Var(p) = &args[0].kind {
                    return (format!("k_old_{p}"), t);
                }
            }
            "println" => {
                if let ExprKind::Str(s) = &args[1].kind {
                    return (format!("puts({})", c_str(s)), TypeRef::Unit);
                }
                let (v, t) = self.borrow(&args[1], spec);
                let f = match self.base(&t) {
                    TypeRef::Bool => "kei_println_bool",
                    TypeRef::Str => "kei_println_s",
                    TypeRef::Array(e) if *e == TypeRef::Bool => "kei_println_arr_bool",
                    TypeRef::Array(_) => "kei_println_arr_int",
                    _ => "kei_println_int",
                };
                return (format!("{f}({v})"), TypeRef::Unit);
            }
            "push" => {
                let (a, at) = self.borrow(&args[0], spec);
                let (v, et) = self.owned(&args[1], spec);
                let tv = self.fresh("k_v");
                let se = if self.has_rc(&et) { format!("kse_{}", self.tid(&et)) } else { "0".into() };
                let c = format!("({{ {} {tv} = {v}; kei_pushed({a}, &{tv}, {se}, {line}); }})", self.cty(&et));
                return (c, at);
            }
            "to_str" => {
                let (n, _) = self.borrow(&args[0], spec);
                return (format!("kei_str_of_int({n})"), TypeRef::Str);
            }
            "from_byte" => {
                let (b, _) = self.borrow(&args[0], spec);
                return (format!("kei_str_byte({b}, {line})"), TypeRef::Str);
            }
            "substr" => {
                let (st, _) = self.borrow(&args[0], spec);
                let (lo, _) = self.borrow(&args[1], spec);
                let (hi, _) = self.borrow(&args[2], spec);
                return (format!("kei_str_sub({st}, {lo}, {hi}, {line})"), TypeRef::Str);
            }
            "len" => {
                let (a, _) = self.borrow(&args[0], spec);
                return (format!("(({a})->len)"), TypeRef::Int);
            }
            "array" => {
                let (n, _) = self.borrow(&args[0], spec);
                let (v, et) = self.owned(&args[1], spec);
                let ct = self.cty(&et);
                let (t, nn, vv, i) = (self.fresh("k_a"), self.fresh("k_n"), self.fresh("k_v"), self.fresh("k_i"));
                let shared = self.share(vv.clone(), &et);
                // with no elements the initial value is never stored: drop it
                let drop = match self.release(&vv, &et) {
                    Some(r) => format!("if ({nn} == 0) {{ {r} }} "),
                    None => String::new(),
                };
                let s = format!(
                    "({{ int64_t {nn} = {n}; {ct} {vv} = {v}; kei_arr *{t} = kei_arr_alloc({nn}, sizeof({ct}), {line}); for (int64_t {i} = 0; {i} < {nn}; {i}++) (({ct} *){t}->data)[{i}] = {i} ? {shared} : {vv}; {drop}{t}; }})"
                );
                return (s, TypeRef::Array(Box::new(et)));
            }
            _ => {}
        }
        if let Some(&(en, vi)) = self.variants.get(name) {
            let ename = en.name.clone();
            let mut parts = vec![format!(".tag = {vi}")];
            for (i, a) in args.iter().enumerate() {
                let (c, _) = self.owned(a, spec);
                parts.push(format!(".{name}__{i} = {c}"));
            }
            return (format!("((k_{ename}){{ {} }})", parts.join(", ")), TypeRef::Named(ename));
        }
        let ret = self.fns.get(name).map(|f| f.ret.clone()).unwrap_or(TypeRef::Unit);
        let a: Vec<String> = args.iter().map(|x| self.borrow(x, spec).0).collect();
        (format!("k_{name}({})", a.join(", ")), ret)
    }

    /// `name = push(name, v)` or `name = name + t` (strings): an in-place append.
    fn append_target(&self, name: &str, value: &Expr) -> Option<(&'static str, Vec<Expr>)> {
        let is_self = |e: &Expr| matches!(&e.kind, ExprKind::Var(n) if n == name);
        match &value.kind {
            ExprKind::Call(f, args) if f == "push" && args.len() == 2 && is_self(&args[0]) => Some(("push", vec![args[1].clone()])),
            _ if self.base(&self.lookup(name)) == TypeRef::Str => Some(("append", append_chain(value, &is_self, name, None)?)),
            _ => None,
        }
    }

    /// `name.field = push(name.field, v)` or `name.field = name.field + t`.
    fn field_append(&self, name: &str, field: &str, value: &Expr) -> Option<(&'static str, Vec<Expr>, TypeRef)> {
        let is_self = |e: &Expr| match &e.kind {
            ExprKind::Field(b, f) => f == field && matches!(&b.kind, ExprKind::Var(n) if n == name),
            _ => false,
        };
        let ft = match self.base(&self.lookup(name)) {
            TypeRef::Named(sn) => self.structs.get(sn.as_str())?.fields.iter().find(|(k, _)| k == field)?.1.clone(),
            _ => return None,
        };
        match &value.kind {
            ExprKind::Call(f, args) if f == "push" && args.len() == 2 && is_self(&args[0]) => Some(("push", vec![args[1].clone()], ft)),
            _ if self.base(&ft) == TypeRef::Str => Some(("append", append_chain(value, &is_self, name, Some(field))?, ft)),
            _ => None,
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
        self.emit(indent, &s);
    }

    fn refinement_check(&self, ty: &TypeRef) -> Option<String> {
        if let TypeRef::Named(n) = ty {
            if self.types.contains_key(n.as_str()) {
                return Some(format!("kt_{n}"));
            }
        }
        None
    }

    fn type_checks(&mut self, indent: usize, ty: &TypeRef, val: &str, what: &str, line: u32) {
        if self.mode != Mode::Checked {
            return;
        }
        if let Some(f) = self.refinement_check(ty) {
            let s = format!("{f}({val})");
            self.check(indent, &s, what, line);
        }
    }

    fn stmts(&mut self, f: &FnDecl, stmts: &[Stmt], indent: usize) {
        self.vars.push(HashMap::new());
        self.owned_frames.push(Vec::new());
        for s in stmts {
            self.stmt(f, s, indent);
        }
        let frame = self.owned_frames.pop().unwrap();
        let returns = matches!(stmts.last(), Some(Stmt { kind: StmtKind::Return(_), .. }));
        if !returns {
            self.release_list(indent, &frame);
        }
        self.vars.pop();
    }

    fn stmt(&mut self, f: &FnDecl, s: &Stmt, ind: usize) {
        let line = s.span.line;
        match &s.kind {
            StmtKind::Let { name, ty, init, .. } => {
                let (v, ity) = self.owned(init, false);
                let t = ty.clone().unwrap_or(ity);
                let decl = format!("{} v_{name} = {v};", self.cty(&t));
                self.emit(ind, &decl);
                self.type_checks(ind, &t, &format!("v_{name}"), &format!("`{name}` satisfies its type"), line);
                self.vars.last_mut().unwrap().insert(name.clone(), t.clone());
                self.own_local(name, &t);
            }
            StmtKind::Assign { name, value } if self.append_target(name, value).is_some() => {
                // `xs = push(xs, v)` and `s = s + t` update the buffer in place
                let (kind, args) = self.append_target(name, value).unwrap();
                let arg = args[0].clone();
                let t = self.lookup(name);
                if kind == "push" {
                    let elem = match self.base(&t) {
                        TypeRef::Array(e) => *e,
                        _ => TypeRef::Int,
                    };
                    let (v, _) = self.owned(&arg, false);
                    let tv = self.fresh("k_v");
                    let se = if self.has_rc(&elem) { format!("kse_{}", self.tid(&elem)) } else { "0".into() };
                    let chk = match self.refinement_check(&elem) {
                        Some(f) if self.mode == Mode::Checked => {
                            format!("if (!{f}({tv})) kei_fail(\"pushed element satisfies its type\", {line}); ")
                        }
                        _ => String::new(),
                    };
                    let s = format!("{{ {} {tv} = {v}; {chk}kei_push(&v_{name}, &{tv}, {se}, {line}); }}", self.cty(&elem));
                    self.emit(ind, &s);
                } else {
                    // `s = s + a + b` appends a, then b: no copy of s
                    for arg in &args {
                        let (v, _) = self.borrow(arg, false);
                        self.emit(ind, &format!("kei_str_append(&v_{name}, {v}, {line});"));
                    }
                    self.type_checks(ind, &t, &format!("v_{name}"), &format!("`{name}` satisfies its type"), line);
                }
            }
            StmtKind::Assign { name, value } => {
                let (v, _) = self.owned(value, false);
                let t = self.lookup(name);
                match self.release(&format!("v_{name}"), &t) {
                    Some(r) => {
                        let tv = self.fresh("k_v");
                        let s = format!("{{ {} {tv} = {v}; {r} v_{name} = {tv}; }}", self.cty(&t));
                        self.emit(ind, &s);
                    }
                    None => self.emit(ind, &format!("v_{name} = {v};")),
                }
                self.type_checks(ind, &t, &format!("v_{name}"), &format!("`{name}` satisfies its type"), line);
            }
            StmtKind::AssignIndex { name, index, value } => {
                let (i, _) = self.borrow(index, false);
                let (v, _) = self.owned(value, false);
                let ty = self.lookup(name);
                let elem = match self.base(&ty) {
                    TypeRef::Array(e) => *e,
                    _ => TypeRef::Int,
                };
                let ct = self.cty(&elem);
                let (ti, tv) = (self.fresh("k_i"), self.fresh("k_v"));
                let temps = self.declare_temps(ind);
                self.line(ind, &format!("{{ int64_t {ti} = {i}; {ct} {tv} = {v};"));
                self.release_list(ind + 1, &temps);
                self.type_checks(ind + 1, &elem, &tv, &format!("element of `{name}` satisfies its type"), line);
                let se = if self.has_rc(&elem) { format!("kse_{}", self.tid(&elem)) } else { "0".into() };
                self.line(ind + 1, &format!("v_{name} = kei_unique(v_{name}, {se}, {line});"));
                let place = self.elem_ptr(&format!("v_{name}"), &ti, &elem, line, self.mode == Mode::Checked);
                if let Some(r) = self.release(&place, &elem) {
                    self.line(ind + 1, &r);
                }
                self.line(ind + 1, &format!("{place} = {tv}; }}"));
            }
            StmtKind::AssignField { name, field, value } if self.field_append(name, field, value).is_some() => {
                // `p.xs = push(p.xs, v)` and `p.s = p.s + t` update the field's buffer in place
                let (kind, args, ft) = self.field_append(name, field, value).unwrap();
                let arg = args[0].clone();
                let place = format!("v_{name}.{field}");
                if kind == "push" {
                    let elem = match self.base(&ft) {
                        TypeRef::Array(e) => *e,
                        _ => TypeRef::Int,
                    };
                    let (v, _) = self.owned(&arg, false);
                    let tv = self.fresh("k_v");
                    let se = if self.has_rc(&elem) { format!("kse_{}", self.tid(&elem)) } else { "0".into() };
                    let chk = match self.refinement_check(&elem) {
                        Some(f) if self.mode == Mode::Checked => {
                            format!("if (!{f}({tv})) kei_fail(\"pushed element satisfies its type\", {line}); ")
                        }
                        _ => String::new(),
                    };
                    let s = format!("{{ {} {tv} = {v}; {chk}kei_push(&{place}, &{tv}, {se}, {line}); }}", self.cty(&elem));
                    self.emit(ind, &s);
                } else {
                    for arg in &args {
                        let (v, _) = self.borrow(arg, false);
                        self.emit(ind, &format!("kei_str_append(&{place}, {v}, {line});"));
                    }
                }
                self.type_checks(ind, &ft, &place, &format!("field `{field}` satisfies its type"), line);
            }
            StmtKind::AssignField { name, field, value } => {
                let (v, _) = self.owned(value, false);
                let ty = self.lookup(name);
                let ft = match self.base(&ty) {
                    TypeRef::Named(sn) => {
                        self.prog.find_struct(&sn).and_then(|s| s.fields.iter().find(|(k, _)| k == field)).map(|x| x.1.clone())
                    }
                    _ => None,
                }
                .unwrap_or(TypeRef::Int);
                match self.release(&format!("v_{name}.{field}"), &ft) {
                    Some(r) => {
                        let tv = self.fresh("k_v");
                        let s = format!("{{ {} {tv} = {v}; {r} v_{name}.{field} = {tv}; }}", self.cty(&ft));
                        self.emit(ind, &s);
                    }
                    None => self.emit(ind, &format!("v_{name}.{field} = {v};")),
                }
                self.type_checks(ind, &ft, &format!("v_{name}.{field}"), &format!("field `{field}` satisfies its type"), line);
            }
            StmtKind::If { cond, then_b, else_b } => {
                let (c, _) = self.borrow(cond, false);
                let k = self.fresh("k_c");
                self.line(ind, "{");
                let temps = self.declare_temps(ind + 1);
                self.line(ind + 1, &format!("bool {k} = {c};"));
                self.release_list(ind + 1, &temps);
                self.line(ind + 1, &format!("if ({k}) {{"));
                self.stmts(f, then_b, ind + 2);
                if else_b.is_empty() {
                    self.line(ind + 1, "}");
                } else {
                    self.line(ind + 1, "} else {");
                    self.stmts(f, else_b, ind + 2);
                    self.line(ind + 1, "}");
                }
                self.line(ind, "}");
            }
            StmtKind::Match { scrut, arms } => {
                let (ts, ty) = self.expr(scrut, false);
                let en = match self.base(&ty) {
                    TypeRef::Named(n) => self.enums[n.as_str()],
                    _ => unreachable!(),
                };
                let m = self.fresh("k_m");
                let temps = self.declare_temps(ind);
                self.line(ind, &format!("{{ {} {m} = {ts};", self.cty(&ty)));
                self.release_list(ind + 1, &temps);
                // a fresh scrutinee is owned by the match and released after it
                let owns_scrutinee = !is_place(scrut) && self.has_rc(&ty);
                let n = arms.len();
                for (i, (pat, body)) in arms.iter().enumerate() {
                    let (cond, binds) = self.pattern(en, pat, &m);
                    let head = if i == 0 {
                        format!("if ({cond}) {{")
                    } else if i == n - 1 {
                        "} else {".to_string()
                    } else {
                        format!("}} else if ({cond}) {{")
                    };
                    self.line(ind + 1, &head);
                    let mut sc = HashMap::new();
                    let mut frame = Vec::new();
                    for (b, t, src) in &binds {
                        let shared = self.share(src.clone(), t);
                        let d = format!("{} v_{b} = {shared};", self.cty(t));
                        self.line(ind + 2, &d);
                        sc.insert(b.clone(), t.clone());
                        if self.has_rc(t) {
                            frame.push((format!("v_{b}"), t.clone()));
                        }
                    }
                    self.vars.push(sc);
                    self.owned_frames.push(frame);
                    self.stmts(f, body, ind + 2);
                    let frame = self.owned_frames.pop().unwrap();
                    if !matches!(body.last(), Some(Stmt { kind: StmtKind::Return(_), .. })) {
                        self.release_list(ind + 2, &frame);
                    }
                    self.vars.pop();
                }
                self.line(ind + 1, "}");
                if owns_scrutinee {
                    if let Some(r) = self.release(&m, &ty) {
                        self.line(ind + 1, &r);
                    }
                }
                self.line(ind, "}");
            }
            StmtKind::While { cond, invariants, body, .. } => {
                self.line(ind, "for (;;) {");
                if self.mode == Mode::Checked {
                    for inv in invariants {
                        let c = self.expr(inv, true).0;
                        self.check(ind + 1, &c, "loop invariant", inv.span.line);
                    }
                }
                let (c, _) = self.borrow(cond, false);
                let k = self.fresh("k_c");
                let temps = self.declare_temps(ind + 1);
                self.line(ind + 1, &format!("bool {k} = {c};"));
                self.release_list(ind + 1, &temps);
                self.line(ind + 1, &format!("if (!{k}) break;"));
                self.stmts(f, body, ind + 1);
                self.line(ind, "}");
            }
            StmtKind::Return(v) => {
                let all: Vec<(String, TypeRef)> = self.owned_frames.iter().flatten().cloned().collect();
                match v {
                    None => {
                        self.release_list(ind, &all);
                        self.inout_writeback(f, ind);
                        self.line(ind, "return;");
                    }
                    Some(e) => {
                        let (x, t) = self.owned(e, false);
                        let r = self.fresh("k_ret");
                        let decl = format!("{} {r} = {x};", self.cty(&t));
                        self.emit(ind, &decl);
                        self.release_list(ind, &all);
                        self.inout_writeback(f, ind);
                        self.line(ind, &format!("return {r};"));
                    }
                }
            }
            StmtKind::Assert(e) => {
                if self.mode == Mode::Checked {
                    let c = self.expr(e, true).0;
                    self.check(ind, &c, "assertion", e.span.line);
                }
            }
            StmtKind::Expr(e) => {
                let (x, _) = self.borrow(e, false);
                self.emit(ind, &format!("(void)({x});"));
            }
        }
    }

    fn params_c(&self, f: &FnDecl) -> String {
        if f.params.is_empty() {
            return "void".into();
        }
        f.params
            .iter()
            .map(|p| if p.inout { format!("{} *pp_{}", self.cty(&p.ty), p.name) } else { format!("{} v_{}", self.cty(&p.ty), p.name) })
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn args_c(f: &FnDecl) -> String {
        f.params.iter().map(|p| if p.inout { format!("pp_{}", p.name) } else { format!("v_{}", p.name) }).collect::<Vec<_>>().join(", ")
    }

    /// Precondition arguments: `inout` parameters are read through their pointer.
    fn pre_args_c(f: &FnDecl) -> String {
        f.params.iter().map(|p| if p.inout { format!("*pp_{}", p.name) } else { format!("v_{}", p.name) }).collect::<Vec<_>>().join(", ")
    }

    /// `inout` parameters are worked on in a local and written back on exit.
    fn inout_entry(&mut self, f: &FnDecl) {
        for p in f.params.iter().filter(|p| p.inout) {
            let s = format!("{} v_{n} = *pp_{n};", self.cty(&p.ty), n = p.name);
            self.line(1, &s);
        }
    }

    fn inout_writeback(&mut self, f: &FnDecl, indent: usize) {
        for p in f.params.iter().filter(|p| p.inout) {
            self.line(indent, &format!("*pp_{n} = v_{n};", n = p.name));
        }
    }

    /// Value-parameter list of the checked-mode precondition function.
    fn pre_params_c(&self, f: &FnDecl) -> String {
        if f.params.is_empty() {
            return "void".into();
        }
        f.params.iter().map(|p| format!("{} v_{}", self.cty(&p.ty), p.name)).collect::<Vec<_>>().join(", ")
    }

    fn include_fn(&self, f: &FnDecl) -> bool {
        f.kind == FnKind::Function || (self.mode == Mode::Checked && f.kind != FnKind::Extern)
    }

    fn type_decls(&mut self) {
        let ordered = ordered_types(self.prog);
        for n in &ordered {
            let mut s = String::from("typedef struct {");
            if let Some(&sd) = self.structs.get(n.as_str()) {
                for (f, t) in &sd.fields {
                    let _ = write!(s, " {} {f};", self.cty(t));
                }
                if sd.fields.is_empty() {
                    s.push_str(" char _dummy;");
                }
            } else if let Some(&ed) = self.enums.get(n.as_str()) {
                s.push_str(" int tag;");
                for v in &ed.variants {
                    for (i, t) in v.fields.iter().enumerate() {
                        let _ = write!(s, " {} {}__{i};", self.cty(t), v.name);
                    }
                }
            }
            let _ = writeln!(s, " }} k_{n};");
            self.out.push_str(&s);
        }
        // share/release helpers for types that contain arrays or strings
        for n in &ordered {
            if self.rc_cache.get(n.as_str()).copied().unwrap_or(false) {
                let _ = writeln!(
                    self.out,
                    "static k_{n} ks_{n}(k_{n} v); static void kse_{n}(void *p); static void kr_{n}(k_{n} v); static void kre_{n}(void *p);"
                );
            }
        }
        for n in &ordered {
            if !self.rc_cache.get(n.as_str()).copied().unwrap_or(false) {
                continue;
            }
            let mut s = format!("static k_{n} ks_{n}(k_{n} v) {{ ");
            if let Some(&sd) = self.structs.get(n.as_str()) {
                for (f, ft) in &sd.fields {
                    if self.has_rc(ft) {
                        let _ = write!(s, "v.{f} = {}; ", self.share(format!("v.{f}"), ft));
                    }
                }
            } else if let Some(&ed) = self.enums.get(n.as_str()) {
                for (vi, v) in ed.variants.iter().enumerate() {
                    for (i, ft) in v.fields.iter().enumerate() {
                        if self.has_rc(ft) {
                            let fld = format!("v.{}__{i}", v.name);
                            let _ = write!(s, "if (v.tag == {vi}) {fld} = {}; ", self.share(fld.clone(), ft));
                        }
                    }
                }
            }
            s.push_str("return v; }\n");
            let _ = writeln!(s, "static void kse_{n}(void *p) {{ *(k_{n} *)p = ks_{n}(*(k_{n} *)p); }}");
            // release helpers
            let _ = write!(s, "static void kr_{n}(k_{n} v) {{ ");
            if let Some(&sd) = self.structs.get(n.as_str()) {
                for (f, ft) in &sd.fields {
                    if let Some(r) = self.release(&format!("v.{f}"), ft) {
                        let _ = write!(s, "{r} ");
                    }
                }
            } else if let Some(&ed) = self.enums.get(n.as_str()) {
                for (vi, v) in ed.variants.iter().enumerate() {
                    for (i, ft) in v.fields.iter().enumerate() {
                        if let Some(r) = self.release(&format!("v.{}__{i}", v.name), ft) {
                            let _ = write!(s, "if (v.tag == {vi}) {{ {r} }} ");
                        }
                    }
                }
            }
            s.push_str("}\n");
            let _ = writeln!(s, "static void kre_{n}(void *p) {{ kr_{n}(*(k_{n} *)p); }}");
            self.out.push_str(&s);
        }
    }

    /// Emit the program (without a C `main`).
    pub fn program(&mut self) {
        self.out.push_str(RUNTIME);
        self.out.push('\n');
        self.type_decls();
        // refinement predicates
        for t in &self.prog.types {
            let base = self.cty(&t.base);
            let mut sc = HashMap::new();
            sc.insert("self".to_string(), t.base.clone());
            self.vars.push(sc);
            self.no_hoist += 1;
            let p = self.expr(&t.pred, true).0;
            self.no_hoist -= 1;
            self.vars.pop();
            let parent = match &t.base {
                TypeRef::Named(n) => format!("kt_{n}(k_self) && "),
                _ => String::new(),
            };
            let _ = writeln!(self.out, "static bool kt_{}({base} k_self) {{ return {parent}{p}; }}", t.name);
        }
        for f in &self.prog.fns {
            if f.kind == FnKind::Extern {
                let s = self.extern_impl(f);
                self.out.push_str(&s);
            }
        }
        for f in &self.prog.fns {
            if self.include_fn(f) {
                let _ = writeln!(self.out, "static {} k_{}({});", self.cty(&f.ret), f.name, self.params_c(f));
            }
        }
        self.out.push('\n');
        for f in &self.prog.fns {
            if self.include_fn(f) {
                self.function(f);
            }
        }
    }

    fn function(&mut self, f: &FnDecl) {
        let ret = self.cty(&f.ret);
        let params = self.params_c(f);
        let mut sc = HashMap::new();
        for p in &f.params {
            sc.insert(p.name.clone(), p.ty.clone());
        }
        if f.kind == FnKind::Spec {
            let s = format!("static {ret} k_{}({params}) {{\n", f.name);
            self.out.push_str(&s);
            self.vars.push(sc);
            self.no_hoist += 1;
            let (c, _) = self.expr(f.expr_body().unwrap(), true);
            self.no_hoist -= 1;
            self.vars.pop();
            self.line(1, &format!("return {c};"));
            self.out.push_str("}\n\n");
            return;
        }
        if self.mode == Mode::Checked && f.name != "main" {
            self.vars.push(sc.clone());
            let mut conds: Vec<String> = Vec::new();
            for p in &f.params {
                if let Some(chk) = self.refinement_check(&p.ty) {
                    conds.push(format!("{chk}(v_{})", p.name));
                }
            }
            self.no_hoist += 1;
            for r in &f.requires {
                conds.push(self.expr(r, true).0);
            }
            self.no_hoist -= 1;
            self.vars.pop();
            let body = if conds.is_empty() { "true".to_string() } else { conds.join(" && ") };
            let s = format!("static bool k_{}__pre({}) {{ return {body}; }}\n", f.name, self.pre_params_c(f));
            self.out.push_str(&s);
            let s = format!("static {ret} k_{}__body({params}) {{\n", f.name);
            self.out.push_str(&s);
            self.inout_entry(f);
            self.vars.push(sc.clone());
            self.stmts(f, &f.body, 1);
            self.vars.pop();
            self.inout_writeback(f, 1);
            self.out.push_str("}\n");
            let s = format!("static {ret} k_{}({params}) {{\n", f.name);
            self.out.push_str(&s);
            let pre = format!("k_{}__pre({})", f.name, Self::pre_args_c(f));
            self.check(1, &pre, &format!("precondition of `{}`", f.name), f.span.line);
            let mut olds = Vec::new();
            for p in f.params.iter().filter(|p| p.inout) {
                let o = format!("k_old_{}", p.name);
                let d = format!("{} {o} = {};", self.cty(&p.ty), self.share(format!("*pp_{}", p.name), &p.ty));
                self.line(1, &d);
                olds.push((o, p.ty.clone()));
            }
            let call = format!("k_{}__body({})", f.name, Self::args_c(f));
            let mut sc2 = sc;
            sc2.insert("result".into(), f.ret.clone());
            self.vars.push(sc2);
            if f.ret == TypeRef::Unit {
                self.line(1, &format!("{call};"));
            } else {
                self.line(1, &format!("{ret} k_result = {call};"));
                self.type_checks(1, &f.ret, "k_result", "return value satisfies its type", f.span.line);
            }
            for p in f.params.iter().filter(|p| p.inout) {
                let s = format!("{} v_{n} = *pp_{n}; (void)v_{n};", self.cty(&p.ty), n = p.name);
                self.line(1, &s);
            }
            for en in &f.ensures {
                let c = self.expr(en, true).0;
                self.check(1, &c, &format!("postcondition of `{}`", f.name), en.span.line);
            }
            self.release_list(1, &olds);
            self.vars.pop();
            if f.ret != TypeRef::Unit {
                self.line(1, "return k_result;");
            }
            self.out.push_str("}\n\n");
        } else {
            let s = format!("static {ret} k_{}({params}) {{\n", f.name);
            self.out.push_str(&s);
            self.inout_entry(f);
            self.vars.push(sc);
            self.stmts(f, &f.body, 1);
            self.vars.pop();
            self.inout_writeback(f, 1);
            self.out.push_str("}\n\n");
        }
    }

    /// C implementation of a standard-library `extern fn`.
    fn extern_impl(&self, f: &FnDecl) -> String {
        let short = f.name.rsplit("_x2e_").next().unwrap_or(&f.name);
        let pkg = f.name.strip_suffix(short).unwrap_or("");
        let head = format!("static {} k_{}({})", self.cty(&f.ret), f.name, self.params_c(f));
        let body = match short {
            "read_file" => {
                let rt = self.cty(&f.ret);
                let (ok, err) = (format!("{pkg}Content"), format!("{pkg}ReadError"));
                format!(
                    "{{ char *p = kei_cstr(v_path); FILE *fp = fopen(p, \"rb\"); free(p);\n\
                     if (!fp) return ({rt}){{ .tag = 1, .{err}__0 = kei_str_lit(strerror(errno), (int64_t)strlen(strerror(errno))) }};\n\
                     kei_arr *a = kei_read_all(fp); fclose(fp);\n\
                     if (!a) return ({rt}){{ .tag = 1, .{err}__0 = kei_str_lit(\"read error\", 10) }};\n\
                     return ({rt}){{ .tag = 0, .{ok}__0 = a }}; }}"
                )
            }
            "write_file" => "{ char *p = kei_cstr(v_path); FILE *fp = fopen(p, \"wb\"); free(p); if (!fp) return false;\n\
                 bool ok = fwrite(v_data->data, 1, (size_t)v_data->len, fp) == (size_t)v_data->len; return fclose(fp) == 0 && ok; }"
                .into(),
            "read_stdin" => "{ kei_arr *a = kei_read_all(stdin); return a ? a : kei_str_lit(\"\", 0); }".into(),
            "print" => "{ fwrite(v_s->data, 1, (size_t)v_s->len, stdout); }".into(),
            "eprint" => "{ fflush(stdout); fwrite(v_s->data, 1, (size_t)v_s->len, stderr); }".into(),
            "args" => "{ int n = kei_argc > 1 ? kei_argc - 1 : 0; kei_arr *a = kei_arr_alloc(n, sizeof(kei_arr *), 0);\n\
                 for (int i = 0; i < n; i++) ((kei_arr **)a->data)[i] = kei_str_lit(kei_argv[i + 1], (int64_t)strlen(kei_argv[i + 1]));\n\
                 return a; }"
                .into(),
            "exit" => "{ fflush(stdout); exit((int)v_code); }".into(),
            "list_dir" => {
                let rt = self.cty(&f.ret);
                let (ok, err) = (format!("{pkg}Entries"), format!("{pkg}DirError"));
                format!(
                    "{{ kei_arr *a = kei_list_dir(v_path);\n\
                     if (!a) return ({rt}){{ .tag = 1, .{err}__0 = kei_str_lit(strerror(errno), (int64_t)strlen(strerror(errno))) }};\n\
                     return ({rt}){{ .tag = 0, .{ok}__0 = a }}; }}"
                )
            }
            "real_path" => "{ return kei_real_path(v_path); }".into(),
            "run" => "{ return kei_run(v_argv); }".into(),
            "env" => "{ return kei_getenv(v_name); }".into(),
            other => format!("{{ fprintf(stderr, \"kei: extern `{other}` has no runtime implementation\\n\"); exit(103); }}"),
        };
        format!("{head} {{ (void)v_io; {body} }}\n")
    }

    pub fn c_main(&mut self) {
        let has_io = self.prog.find_fn("main").map(|m| !m.params.is_empty()).unwrap_or(false);
        let call = if has_io { "kei_io io = {0}; k_main(io);" } else { "k_main();" };
        let s = format!("int main(int argc, char **argv) {{ kei_argc = argc; kei_argv = argv; {call} return 0; }}\n");
        self.out.push_str(&s);
    }

    pub fn finish(self) -> String {
        self.out
    }
}

/// Functions eligible for property-based testing: no capabilities.
pub fn testable(prog: &Program) -> Vec<&FnDecl> {
    prog.fns
        .iter()
        .filter(|f| f.name != "main" && !matches!(f.kind, FnKind::Spec | FnKind::Extern))
        // Imported packages are tested in their own module, not by importers.
        .filter(|f| !f.name.contains('.') && !f.name.contains("_x2e_"))
        .filter(|f| f.params.iter().all(|p| p.ty != TypeRef::Io && !p.inout))
        .collect()
}

/// Generators, printers and shrinkers for every value type.
fn harness_types(prog: &Program) -> String {
    let mut types: Vec<TypeRef> = vec![TypeRef::Int, TypeRef::Bool, TypeRef::Str];
    types.extend(prog.types.iter().map(|t| TypeRef::Named(t.name.clone())));
    for n in ordered_types(prog) {
        types.push(TypeRef::Named(n));
    }
    let mut elems = types.clone();
    elems.retain(|t| !matches!(t, TypeRef::Named(n) if prog.find_type(n).is_some()));
    let mut o = String::new();
    // forward declarations
    let mut all = types.clone();
    all.extend(elems.iter().map(|e| TypeRef::Array(Box::new(e.clone()))));
    for t in &all {
        let id = tid(prog, t);
        let ct = cty(prog, t);
        let _ = writeln!(o, "static {ct} kg_{id}_{}(void);", alias_suffix(prog, t));
        let _ = writeln!(o, "static void kp_{id}_{}({ct} v);", alias_suffix(prog, t));
        let _ = writeln!(o, "static int ks_{id}_{}({ct} v, int k, {ct} *out);", alias_suffix(prog, t));
    }
    // Int / Bool
    o.push_str(
        r#"
static int64_t kg_int_(void) { return kr_int(); }
static bool kg_bool_(void) { return (kr_next() & 1) != 0; }
static void kp_int_(int64_t v) { printf("%lld", (long long)v); }
static void kp_bool_(bool v) { printf(v ? "true" : "false"); }
static int ks_int_(int64_t v, int k, int64_t *out) {
    int64_t c[3] = { 0, v / 2, v > 0 ? v - 1 : v + 1 }; int n = 0;
    for (int i = 0; i < 3; i++) {
        if (c[i] == v) continue;
        if (v < 0 ? c[i] < v : c[i] > v) continue;
        if (n++ == k) { *out = c[i]; return 1; }
    }
    return 0;
}
static int ks_bool_(bool v, int k, bool *out) { if (v && k == 0) { *out = false; return 1; } return 0; }
static kei_arr *kg_str_(void) {
    static const char pool[] = "aZ0 _-+*/=<>(){}[]\"\\\n\tx9";
    uint64_t c = kr_next() % 10; int64_t n = c == 0 ? 0 : (int64_t)(kr_next() % (c < 8 ? 6 : 24));
    kei_arr *a = kei_arr_alloc(n, 1, 0);
    for (int64_t i = 0; i < n; i++) a->data[i] = (kr_next() % 8 == 0) ? (unsigned char)(kr_next() % 256) : (unsigned char)pool[kr_next() % (sizeof pool - 1)];
    return a;
}
static void kp_str_(kei_arr *s) {
    putchar('"');
    for (int64_t i = 0; i < s->len; i++) {
        unsigned char c = s->data[i];
        if (c == '"' || c == '\\') printf("\\%c", c);
        else if (c >= 32 && c < 127) putchar(c);
        else printf("\\u%04x", c);
    }
    putchar('"');
}
static int ks_str_(kei_arr *s, int k, kei_arr **out) {
    if (k < s->len) { /* drop byte k */
        kei_arr *b = kei_arr_alloc(s->len - 1, 1, 0);
        memcpy(b->data, s->data, (size_t)k); memcpy(b->data + k, s->data + k + 1, (size_t)(s->len - k - 1));
        *out = b; return 1;
    }
    k -= (int)s->len;
    for (int64_t i = 0; i < s->len; i++) { /* simplify one byte to 'a' */
        if (s->data[i] == 'a') continue;
        if (k-- == 0) { kei_arr *b = kei_str_lit((const char *)s->data, s->len); b->data[i] = 'a'; *out = b; return 1; }
    }
    return 0;
}
"#,
    );
    // aliases: rejection sampling over the base generator
    for t in &prog.types {
        let base = prog.base(&t.base);
        let bid = tid(prog, &base);
        let ct = cty(prog, &base);
        let n = &t.name;
        let _ = write!(
            o,
            "static {ct} kg_{bid}_{n}(void) {{ for (int i = 0; i < 1000; i++) {{ {ct} x = kg_{bid}_(); if (kt_{n}(x)) return x; }} return kg_{bid}_(); }}\n\
             static void kp_{bid}_{n}({ct} v) {{ kp_{bid}_(v); }}\n\
             static int ks_{bid}_{n}({ct} v, int k, {ct} *out) {{ return ks_{bid}_(v, k, out); }}\n"
        );
    }
    // structs and enums
    for n in ordered_types(prog) {
        let ct = format!("k_{n}");
        if let Some(sd) = prog.find_struct(&n) {
            let mut g = format!("static {ct} kg_{n}_(void) {{ {ct} v; memset(&v, 0, sizeof v); ");
            let mut p = format!("static void kp_{n}_({ct} v) {{ printf(\"{{\"); ");
            for (i, (f, ft)) in sd.fields.iter().enumerate() {
                let _ = write!(g, "v.{f} = kg_{}_{}(); ", tid(prog, ft), alias_suffix(prog, ft));
                let _ = write!(
                    p,
                    "printf(\"{}\\\"{f}\\\":\"); kp_{}_{}(v.{f}); ",
                    if i > 0 { "," } else { "" },
                    tid(prog, ft),
                    alias_suffix(prog, ft)
                );
            }
            g.push_str("return v; }\n");
            p.push_str("printf(\"}\"); }\n");
            o.push_str(&g);
            o.push_str(&p);
        } else if let Some(ed) = prog.find_enum(&n) {
            let mut g =
                format!("static {ct} kg_{n}_(void) {{ {ct} v; memset(&v, 0, sizeof v); switch (kr_next() % {}) {{ ", ed.variants.len());
            let mut p = format!("static void kp_{n}_({ct} v) {{ switch (v.tag) {{ ");
            for (vi, v) in ed.variants.iter().enumerate() {
                let _ = write!(g, "case {vi}: v.tag = {vi}; ");
                if v.fields.is_empty() {
                    let _ = write!(p, "case {vi}: printf(\"\\\"{}\\\"\"); break; ", v.name);
                } else {
                    let _ = write!(p, "case {vi}: printf(\"{{\\\"{}\\\":[\"); ", v.name);
                    for (i, ft) in v.fields.iter().enumerate() {
                        let _ = write!(g, "v.{}__{i} = kg_{}_{}(); ", v.name, tid(prog, ft), alias_suffix(prog, ft));
                        let _ = write!(
                            p,
                            "{}kp_{}_{}(v.{}__{i}); ",
                            if i > 0 { "printf(\",\"); " } else { "" },
                            tid(prog, ft),
                            alias_suffix(prog, ft),
                            v.name
                        );
                    }
                    p.push_str("printf(\"]}\"); break; ");
                }
                g.push_str("break; ");
            }
            g.push_str("} return v; }\n");
            p.push_str("} }\n");
            o.push_str(&g);
            o.push_str(&p);
        }
        let _ = writeln!(o, "static int ks_{n}_({ct} v, int k, {ct} *out) {{ (void)v; (void)k; (void)out; return 0; }}");
    }
    // arrays of every element type
    for et in &elems {
        let eid = tid(prog, et);
        let ect = cty(prog, et);
        let id = format!("arr_{eid}");
        let elem_shrink = matches!(et, TypeRef::Int | TypeRef::Bool);
        let _ = write!(
            o,
            r#"static kei_arr *kg_{id}_(void) {{
    uint64_t c = kr_next() % 10; int64_t n = c == 0 ? 0 : (c < 8 ? (int64_t)(kr_next() % 6) : (int64_t)(kr_next() % 24));
    kei_arr *a = kei_arr_alloc(n, sizeof({ect}), 0);
    for (int64_t i = 0; i < n; i++) (({ect} *)a->data)[i] = kg_{eid}_();
    return a;
}}
static void kp_{id}_(kei_arr *a) {{ printf("["); for (int64_t i = 0; i < a->len; i++) {{ if (i) printf(","); kp_{eid}_((({ect} *)a->data)[i]); }} printf("]"); }}
static int ks_{id}_(kei_arr *a, int k, kei_arr **out) {{
    if (k < a->len) {{
        kei_arr *b = kei_arr_alloc(a->len - 1, sizeof({ect}), 0);
        for (int64_t i = 0, j = 0; i < a->len; i++) if (i != k) (({ect} *)b->data)[j++] = (({ect} *)a->data)[i];
        *out = b; return 1;
    }}
    k -= (int)a->len;
    if (!{elem_shrink}) return 0;
    for (int64_t i = 0; i < a->len; i++) {{
        for (int s = 0; s < 3; s++) {{
            {ect} c;
            if (!ks_{eid}_((({ect} *)a->data)[i], s, &c)) break;
            if (k-- == 0) {{
                kei_arr *b = kei_arr_alloc(a->len, sizeof({ect}), 0);
                memcpy(b->data, a->data, (size_t)(a->len * (int64_t)sizeof({ect})));
                (({ect} *)b->data)[i] = c; *out = b; return 1;
            }}
        }}
    }}
    return 0;
}}
"#,
            elem_shrink = if elem_shrink { 1 } else { 0 }
        );
    }
    o
}

/// Generators are keyed by base type id plus the alias name (empty if none).
fn alias_suffix(prog: &Program, t: &TypeRef) -> String {
    match t {
        TypeRef::Named(n) if prog.find_type(n).is_some() => n.clone(),
        _ => String::new(),
    }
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
static void kr_json_str(const char *s) { putchar('"'); for (; s && *s; s++) { if (*s == '"' || *s == '\\') putchar('\\'); putchar(*s); } putchar('"'); }
"#,
    );
    o.push_str(&harness_types(prog));
    let fns = testable(prog);
    for f in &fns {
        let name = &f.name;
        let fields: String = if f.params.is_empty() {
            " char _d;".into()
        } else {
            f.params.iter().map(|p| format!(" {} {};", cty(prog, &p.ty), p.name)).collect()
        };
        let _ = writeln!(o, "typedef struct {{{fields} }} ka_{name};");
        let args: Vec<String> = f.params.iter().map(|p| format!("a->{}", p.name)).collect();
        let args = args.join(", ");
        let gen: String =
            f.params.iter().map(|p| format!("a.{} = kg_{}_{}(); ", p.name, tid(prog, &p.ty), alias_suffix(prog, &p.ty))).collect();
        let print: String = f
            .params
            .iter()
            .enumerate()
            .map(|(i, p)| {
                format!(
                    "{}printf(\"\\\"{}\\\":\"); kp_{}_{}(a->{}); ",
                    if i > 0 { "printf(\",\"); " } else { "" },
                    p.name,
                    tid(prog, &p.ty),
                    alias_suffix(prog, &p.ty),
                    p.name
                )
            })
            .collect();
        let shrink: String = f
            .params
            .iter()
            .map(|p| {
                format!(
                    "    for (int k = 0; k < 4096; k++) {{ ka_{name} c = *a; if (!ks_{}_{}(a->{p}, k, &c.{p})) break; if (krun_{name}(&c) == 1) {{ *a = c; return 1; }} }}\n",
                    tid(prog, &p.ty),
                    alias_suffix(prog, &p.ty),
                    p = p.name
                )
            })
            .collect();
        let _ = write!(
            o,
            r#"static ka_{name} kgen_{name}(void) {{ ka_{name} a; memset(&a, 0, sizeof a); {gen}return a; }}
static int krun_{name}(const ka_{name} *a) {{
    (void)a;
    if (!k_{name}__pre({args})) return 2;
    kei_testing = 1;
    if (setjmp(kei_jb)) {{ kei_testing = 0; return 1; }}
    (void)k_{name}({args});
    kei_testing = 0;
    return 0;
}}
static void kprint_{name}(const ka_{name} *a) {{ (void)a; printf("{{"); {print}printf("}}"); }}
static int kshrink_{name}(ka_{name} *a) {{
{shrink}    return 0;
}}
"#
        );
        // SMT seeds (scalar-only functions)
        let rows: Vec<String> = seeds
            .get(name)
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter(|r| r.len() == f.params.len())
            .map(|r| {
                let parts: Vec<String> = f
                    .params
                    .iter()
                    .zip(r)
                    .map(|(p, v)| {
                        let lit = if *v == i64::MIN { "INT64_MIN".to_string() } else { format!("INT64_C({v})") };
                        if prog.base(&p.ty) == TypeRef::Bool {
                            format!(".{} = ({lit} != 0)", p.name)
                        } else {
                            format!(".{} = {lit}", p.name)
                        }
                    })
                    .collect();
                format!("{{ {} }}", parts.join(", "))
            })
            .collect();
        let nseeds = rows.len();
        let rows = if rows.is_empty() { "{ 0 }".to_string() } else { rows.join(", ") };
        let _ = writeln!(o, "static const ka_{name} kseeds_{name}[] = {{ {rows} }};\nstatic const int knseeds_{name} = {nseeds};");
    }
    let _ = write!(o, "int main(void) {{\n    const uint64_t iterations = {iterations}ULL;\n    int failures = 0;\n");
    for f in &fns {
        let name = &f.name;
        let _ = write!(
            o,
            r#"    {{
        kr_state = {seed}ULL ^ 0x9E3779B97F4A7C15ULL;
        uint64_t tests = 0, discarded = 0; int failed = 0;
        for (uint64_t it = 0; tests < iterations && discarded < iterations * 20; it++) {{
            ka_{name} a = it < (uint64_t)knseeds_{name} ? kseeds_{name}[it] : kgen_{name}();
            int r = krun_{name}(&a);
            if (r == 2) {{ discarded++; continue; }}
            tests++;
            if (r == 1) {{
                const char *msg = kei_fail_msg; int line = kei_fail_line;
                for (int step = 0; step < 2000 && kshrink_{name}(&a); step++) {{ }}
                krun_{name}(&a);
                if (kei_fail_msg) {{ msg = kei_fail_msg; line = kei_fail_line; }}
                printf("{{\"fn\":\"{name}\",\"status\":\"fail\",\"tests\":%llu,\"discarded\":%llu,\"line\":%d,\"message\":", (unsigned long long)tests, (unsigned long long)discarded, line);
                kr_json_str(msg); printf(",\"input\":"); kprint_{name}(&a); printf("}}\n");
                failed = 1; failures++; break;
            }}
        }}
        if (!failed) {{
            const char *st = tests >= iterations ? "pass" : (tests >= 100 || tests * 2 >= iterations) ? "weak" : "gave_up";
            printf("{{\"fn\":\"{name}\",\"status\":\"%s\",\"tests\":%llu,\"discarded\":%llu}}\n", st, (unsigned long long)tests, (unsigned long long)discarded);
        }}
    }}
"#
        );
    }
    o.push_str("    return failures ? 1 : 0;\n}\n");
    o
}

/// The operands `[a, b, ...]` of `target + a + b + ...` (left-nested `+`
/// whose leftmost operand is the target), or None. With two or more
/// operands, none may read the target (`name`, or `name.field`; other fields
/// of `name` are fine): they are appended one by one, so a later operand
/// would see the earlier appends.
fn append_chain(e: &Expr, is_self: &dyn Fn(&Expr) -> bool, name: &str, field: Option<&str>) -> Option<Vec<Expr>> {
    fn ops(e: &Expr, is_self: &dyn Fn(&Expr) -> bool) -> Option<Vec<Expr>> {
        match &e.kind {
            ExprKind::Binary(BinOp::Add, a, b) => {
                let mut v = if is_self(a) { Vec::new() } else { ops(a, is_self)? };
                v.push((**b).clone());
                Some(v)
            }
            _ => None,
        }
    }
    let v = ops(e, is_self)?;
    if v.len() > 1 && v.iter().any(|o| reads_target(o, name, field)) {
        return None;
    }
    Some(v)
}

/// Whether `e` reads variable `name` (or, with a field, `name.field` or `name`
/// as a whole; `name.other` does not count).
fn reads_target(e: &Expr, name: &str, field: Option<&str>) -> bool {
    let r = |x: &Expr| reads_target(x, name, field);
    match &e.kind {
        ExprKind::Field(b, f) if field.is_some() && matches!(&b.kind, ExprKind::Var(v) if v == name) => Some(f.as_str()) == field,
        ExprKind::Var(v) | ExprKind::Inout(v) => v == name,
        ExprKind::Unary(_, x) | ExprKind::Field(x, _) | ExprKind::Is(x, _) => r(x),
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => r(a) || r(b),
        ExprKind::Quant(_, _, a, b, c) => r(a) || r(b) || r(c),
        ExprKind::ArrayLit(xs) | ExprKind::Call(_, xs) => xs.iter().any(r),
        ExprKind::StructLit(_, fs) => fs.iter().any(|(_, x)| r(x)),
        ExprKind::Match(s, arms) => r(s) || arms.iter().any(|(_, x)| r(x)),
        _ => false,
    }
}
