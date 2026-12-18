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
use crate::diag::Span;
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
    owned_frames: Vec<Vec<Owned>>,
    /// the scope whose body `stmts` emits next, when it starts tasks
    /// without a handle
    scope_body: Option<String>,
    /// where the scope body passes a channel to its last task: after the
    /// statement at this address, or at the start of the block at it
    spawned_after: HashMap<usize, Vec<String>>,
    spawned_start: HashMap<usize, Vec<String>>,
    /// tasks bound in the function being emitted: variable -> (spawned
    /// function, its result type)
    tasks: HashMap<String, (String, TypeRef)>,
    /// Nonzero while emitting code that cannot host statement temporaries
    /// (quantifier loops, single-expression helper functions)
    no_hoist: usize,
    /// compiling a precondition: arithmetic that overflows `int64_t` makes it false
    in_pre: bool,
    /// Array variables hoisted to unique (`rc == 1`) for an enclosing `while` loop
    unique_vars: Vec<String>,
    /// `x.f[i] = v` written as `var __placeN = x.f; __placeN[i] = v; x.f = __placeN`
    /// (see parser `assign_target`): `__placeN` takes over the reference `x.f`
    /// holds until it is written back, so the element is set in place
    /// instead of in a copy of the array. Each entry is (place, x, f).
    taken_places: Vec<(String, String, String)>,
    /// When true (executable builds with `main`), emit only functions reachable
    /// from `main` (and refinement predicates in Checked mode).
    prune_dead: bool,
    /// a build for `kei test --simulate` (roadmap C4): every task, main
    /// included, runs on the deterministic scheduler of runtime/threads.c
    simulate: bool,
    /// helpers for channels (roadmap C2), made as channels are emitted and
    /// placed before the function bodies (at `chan_at`)
    chan_out: String,
    /// functions whose loops print the variables at every loop head while
    /// testing (the property-based test harness of `kei verify`, which
    /// infers candidate invariants from them: roadmap X6)
    pub trace: Vec<String>,
    chan_at: usize,
    chan_done: std::collections::HashSet<String>,
}

const RUNTIME: &str = r#"#if defined(__linux__) && !defined(_GNU_SOURCE)
#define _GNU_SOURCE /* accept4 */
#endif
#include <stdint.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <setjmp.h>

typedef struct { int _unused; } kei_io;
static int kei_argc = 0;
static char **kei_argv = 0;

static jmp_buf kei_jb;
static int kei_testing = 0;
static const char *kei_fail_msg = 0;
static int kei_fail_line = 0;

#if defined(__GNUC__) || defined(__clang__)
#define KEI_NOINLINE __attribute__((noinline))
#define KEI_LIKELY(x) __builtin_expect(!!(x), 1)
#define KEI_UNLIKELY(x) __builtin_expect(!!(x), 0)
#else
#define KEI_NOINLINE
#define KEI_LIKELY(x) (x)
#define KEI_UNLIKELY(x) (x)
#endif

static void kei_write_i64(FILE *fp, int64_t v) {
    char b[24]; char *e = b + sizeof b, *p = e;
    uint64_t u = v < 0 ? 0 - (uint64_t)v : (uint64_t)v;
    do { *--p = (char)('0' + u % 10); u /= 10; } while (u);
    if (v < 0) *--p = '-';
    fwrite(p, 1, (size_t)(e - p), fp);
}

static KEI_NOINLINE _Noreturn void kei_fail(const char *msg, int line) {
    if (kei_testing) { kei_fail_msg = msg; kei_fail_line = line; longjmp(kei_jb, 1); }
    fputs("kei: runtime check failed at line ", stderr);
    kei_write_i64(stderr, (int64_t)line);
    fputs(": ", stderr);
    fputs(msg, stderr);
    fputc('\n', stderr);
    exit(101);
}

static inline int64_t kei_ck_add(int64_t a, int64_t b, int line) { int64_t r; if (__builtin_add_overflow(a, b, &r)) kei_fail("integer overflow", line); return r; }
static inline int64_t kei_ck_sub(int64_t a, int64_t b, int line) { int64_t r; if (__builtin_sub_overflow(a, b, &r)) kei_fail("integer overflow", line); return r; }
static inline int64_t kei_ck_mul(int64_t a, int64_t b, int line) { int64_t r; if (__builtin_mul_overflow(a, b, &r)) kei_fail("integer overflow", line); return r; }
/* per-thread state when tasks run on several threads (`scope`) */
#ifdef KEI_THREADS
#define KEI_TLS _Thread_local
#else
#define KEI_TLS
#endif
static KEI_TLS int kei_spec_ovf;
static inline int64_t kei_sp_add(int64_t a, int64_t b) { int64_t r; if (__builtin_add_overflow(a, b, &r)) { kei_spec_ovf = 1; return 0; } return r; }
static inline int64_t kei_sp_sub(int64_t a, int64_t b) { int64_t r; if (__builtin_sub_overflow(a, b, &r)) { kei_spec_ovf = 1; return 0; } return r; }
static inline int64_t kei_sp_mul(int64_t a, int64_t b) { int64_t r; if (__builtin_mul_overflow(a, b, &r)) { kei_spec_ovf = 1; return 0; } return r; }
static inline double kei_ck_f(double v, int line) { if (!__builtin_isfinite(v)) kei_fail("floating-point result is not finite", line); return v; }
static inline double kei_sp_f(double v) { if (!__builtin_isfinite(v)) { kei_spec_ovf = 1; return 0; } return v; }
static inline int64_t kei_f64_to_int(double v, int line) { if (!(v > -9223372036854775809.0 && v < 9223372036854775808.0)) kei_fail("F64 value does not fit in Int", line); return (int64_t)v; }
static inline double kei_f64_sqrt(double v, int line) { if (!(v >= 0)) kei_fail("square root of a negative value", line); return __builtin_sqrt(v); }
static inline int64_t kei_wrap_u(int64_t x, int w) { return (int64_t)((uint64_t)x & ((UINT64_C(1) << w) - 1)); }
static inline int64_t kei_wrap_i32(int64_t x) { return (int64_t)(((uint64_t)x + UINT64_C(0x80000000)) & UINT64_C(0xffffffff)) - INT64_C(0x80000000); }
static inline int64_t kei_rotl(int64_t a, int64_t n, int w) { uint64_t x = (uint64_t)a, m = w == 64 ? UINT64_MAX : (UINT64_C(1) << w) - 1; return (int64_t)(((x << n) | (x >> ((w - n) & (w - 1)))) & m); }
static inline int64_t kei_fx_arg(int64_t v, int64_t lo, int64_t hi, int line) { if (v < lo || v > hi) kei_fail("value out of range for its fixed-width type", line); return v; }
static inline int64_t kei_fx_shamt(int64_t n, int w, int line) { if (n < 0 || n >= w) kei_fail("shift amount out of range", line); return n; }
static inline int64_t kei_ck_neg(int64_t a, int line) { if (a == INT64_MIN) kei_fail("integer overflow", line); return -a; }
static inline int64_t kei_ck_div(int64_t a, int64_t b, int line) { if (b == 0) kei_fail("division by zero", line); if (a == INT64_MIN && b == -1) kei_fail("integer overflow", line); return a / b; }
static inline int64_t kei_ck_mod(int64_t a, int64_t b, int line) { if (b == 0) kei_fail("division by zero", line); if (a == INT64_MIN && b == -1) kei_fail("integer overflow", line); return a % b; }

/* Reference-counted copy-on-write arrays (value semantics).
   Immortal static buffers (empty / 1-byte strings) start at rc = 2^60 so
   share/release/COW need no extra branch to handle them. */
typedef struct kei_arr { union { int64_t rc; struct kei_arr *next; }; int64_t len; int64_t cap; int64_t esz; _Alignas(16) unsigned char data[]; } kei_arr;
typedef struct { union { int64_t rc; kei_arr *next; }; int64_t len; int64_t cap; int64_t esz; _Alignas(16) unsigned char data[16]; } kei_static_str;
#define KEI_IMMORTAL_RC (INT64_C(1) << 60)
static kei_static_str kei_empty_str = { { KEI_IMMORTAL_RC }, 0, 0, 1, {0} };
#define KEI_EMPTY_ARR(esz_) ({ static kei_static_str kei_ea_ = { { KEI_IMMORTAL_RC }, 0, 0, (int64_t)(esz_), {0} }; (kei_arr *)&kei_ea_; })
/* Programs that run tasks on several threads (`scope`) are built with
   KEI_THREADS. Tasks never share a buffer (values are moved or deep-copied
   at spawn and await), so reference counts stay non-atomic; only immortal
   buffers are reachable from several threads, and with KEI_THREADS their
   count is never written. The free lists become per-thread. Programs
   without tasks compile exactly as before. */
#ifdef KEI_THREADS
#define KEI_RC_INC(a) do { if (KEI_LIKELY((a)->rc < KEI_IMMORTAL_RC)) (a)->rc++; } while (0)
#define KEI_RC_DEC(a) do { if (KEI_LIKELY((a)->rc < KEI_IMMORTAL_RC)) (a)->rc--; } while (0)
#define KEI_RC_DROPS(a) ((a)->rc < KEI_IMMORTAL_RC && --(a)->rc <= 0)
#else
#define KEI_RC_INC(a) ((a)->rc++)
#define KEI_RC_DEC(a) ((a)->rc--)
#define KEI_RC_DROPS(a) (--(a)->rc <= 0)
#endif

#ifdef KEI_TRACK_ALLOC
/* Debug aid: count live buffers and report them at exit (used by the test suite). */
static int64_t kei_live = 0;
static void kei_report_live(void) { fputs("kei-alloc: live=", stderr); kei_write_i64(stderr, kei_live); fputc('\n', stderr); }
static int kei_live_reg = 0;
#ifdef KEI_THREADS
#define KEI_ALLOCATED() do { if (!__atomic_exchange_n(&kei_live_reg, 1, __ATOMIC_RELAXED)) atexit(kei_report_live); __atomic_add_fetch(&kei_live, 1, __ATOMIC_RELAXED); } while (0)
#define KEI_FREED() (__atomic_sub_fetch(&kei_live, 1, __ATOMIC_RELAXED))
#else
#define KEI_ALLOCATED() do { if (!kei_live_reg) { kei_live_reg = 1; atexit(kei_report_live); } kei_live++; } while (0)
#define KEI_FREED() (kei_live--)
#endif
#else
#define KEI_ALLOCATED() ((void)0)
#define KEI_FREED() ((void)0)
#endif
static _Alignas(16) unsigned char kei_byte_strs[256][sizeof(kei_static_str)];
static KEI_NOINLINE kei_arr *kei_byte_str_init(unsigned char b) {
    kei_arr *a = (kei_arr *)kei_byte_strs[b];
    a->rc = KEI_IMMORTAL_RC; a->len = 1; a->cap = 1; a->esz = 1; a->data[0] = b;
    return a;
}
static inline kei_arr *kei_byte_str(unsigned char b) {
    kei_arr *a = (kei_arr *)kei_byte_strs[b];
    if (KEI_UNLIKELY(!a->len)) return kei_byte_str_init(b);
    return a;
}
/* Power-of-2 LIFO free lists for 32..4096-byte payloads (8 size classes). */
#define KEI_POOL_CLASSES 8
static KEI_TLS kei_arr *kei_pool[KEI_POOL_CLASSES] = {0};
static KEI_TLS int kei_pool_n[KEI_POOL_CLASSES] = {0};
static inline int kei_pool_cls(int64_t need) {
    if (need <= 32) return 0;
#if defined(__GNUC__) || defined(__clang__)
    return 64 - __builtin_clzll((unsigned long long)(need - 1)) - 5;
#else
    int cls = 0;
    int64_t b = 32;
    while (b < need) { b <<= 1; cls++; }
    return cls;
#endif
}
static inline kei_arr *kei_pool_get(int cls, int64_t bytes) {
    kei_arr *a = kei_pool[cls];
    if (KEI_LIKELY(a != 0)) { kei_pool[cls] = a->next; kei_pool_n[cls]--; return a; }
    a = (kei_arr *)malloc(sizeof(kei_arr) + (size_t)bytes);
    if (!a) { fputs("kei: out of memory\n", stderr); exit(102); }
    return a;
}
static inline void kei_pool_put(kei_arr *a) {
    int64_t bcap = a->cap * a->esz;
    if (bcap >= 32 && bcap <= 4096 && (bcap & (bcap - 1)) == 0) {
#if defined(__GNUC__) || defined(__clang__)
        int cls = __builtin_ctzll((unsigned long long)bcap) - 5;
#else
        int cls = kei_pool_cls(bcap);
#endif
        int lim = cls < 5 ? 64 : 16;
        if (kei_pool_n[cls] < lim) {
            a->next = kei_pool[cls];
            kei_pool[cls] = a;
            kei_pool_n[cls]++;
            return;
        }
    }
    free(a);
}
static KEI_NOINLINE kei_arr *kei_arr_alloc(int64_t n, int64_t esz, int line) {
    if (n < 0) kei_fail("negative array length", line);
    if (n > (INT64_MAX / 2) / (esz ? esz : 1)) kei_fail("array too large", line);
    int64_t need = (n ? n : 1) * esz;
    kei_arr *a;
    int64_t cap = n;
    if (esz > 0 && need <= 4096) {
        int cls = kei_pool_cls(need);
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
static inline kei_arr *kei_share(kei_arr *a) { KEI_RC_INC(a); return a; }
static KEI_NOINLINE kei_arr *kei_unique_slow(kei_arr *a, void (*share_elem)(void *), int line) {
    kei_arr *b = kei_arr_alloc(a->len, a->esz, line);
    memcpy(b->data, a->data, (size_t)(a->len * a->esz));
    KEI_RC_DEC(a);
    if (share_elem) for (int64_t i = 0; i < b->len; i++) share_elem(b->data + i * b->esz);
    return b;
}
static inline kei_arr *kei_unique(kei_arr *a, void (*share_elem)(void *), int line) {
    if (KEI_LIKELY(a->rc == 1)) return a;
    return kei_unique_slow(a, share_elem, line);
}
static KEI_NOINLINE void kei_release_slow(kei_arr *a, void (*release_elem)(void *)) {
    if (release_elem) for (int64_t i = 0; i < a->len; i++) release_elem(a->data + i * a->esz);
    KEI_FREED();
    kei_pool_put(a);
}
static inline void kei_release(kei_arr *a, void (*release_elem)(void *)) {
    if (!a || !KEI_RC_DROPS(a)) return;
    kei_release_slow(a, release_elem);
}
/* Append one element (esz bytes at elem, already owned) to the array in *pa.
   In place when the buffer is unique, amortized O(1); copies when shared. */
static KEI_NOINLINE void kei_push_slow(kei_arr **pa, const void *elem, void (*share_elem)(void *), int line) {
    kei_arr *a = *pa;
    /* from the length, not the old capacity: copies of shared buffers must not keep doubling */
    int64_t cap = a->len < 4 ? 4 : a->len * 2;
    if (cap < a->len + 1) cap = a->len + 1;
    if (cap > (INT64_MAX / 4) / (a->esz ? a->esz : 1)) kei_fail("array too large", line);
    int64_t bytes = cap * a->esz;
    if (a->rc > 1) {
        kei_arr *b = kei_arr_alloc(cap, a->esz, line);
        b->len = a->len;
        if (a->len > 0) memcpy(b->data, a->data, (size_t)(a->len * a->esz));
        KEI_RC_DEC(a);
        if (share_elem) for (int64_t i = 0; i < b->len; i++) share_elem(b->data + i * b->esz);
        a = b;
    } else if (a->esz > 0 && bytes <= 4096) {
        int cls = kei_pool_cls(bytes);
        int64_t pbytes = (int64_t)32 << cls;
        if (pbytes % a->esz == 0) {
            kei_arr *b = kei_pool_get(cls, pbytes);
            b->rc = 1; b->len = a->len; b->cap = pbytes / a->esz; b->esz = a->esz;
            if (a->len > 0) memcpy(b->data, a->data, (size_t)(a->len * a->esz));
            kei_pool_put(a);
            a = b;
        } else {
            kei_arr *b = (kei_arr *)realloc(a, sizeof(kei_arr) + (size_t)bytes);
            if (!b) { fputs("kei: out of memory\n", stderr); exit(102); }
            a = b; a->cap = cap;
        }
    } else {
        kei_arr *b = (kei_arr *)realloc(a, sizeof(kei_arr) + (size_t)bytes);
        if (!b) { fputs("kei: out of memory\n", stderr); exit(102); }
        a = b; a->cap = cap;
    }
    memcpy(a->data + a->len * a->esz, elem, (size_t)a->esz);
    a->len++;
    *pa = a;
}
static inline void kei_push(kei_arr **pa, const void *elem, void (*share_elem)(void *), int line) {
    kei_arr *a = *pa;
    if (KEI_LIKELY(a->rc == 1 && a->len < a->cap)) {
        memcpy(a->data + a->len * a->esz, elem, (size_t)a->esz);
        a->len++;
        return;
    }
    kei_push_slow(pa, elem, share_elem, line);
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
/* kei_at for array reads inside contracts (quantifier loops). Kept out of
   line: zig cc's LLVM (indvars) miscompiles some quantifier loops once
   kei_at is inlined into them, so that a bound such as `j < i` stops
   holding and a correct program fails with "array index out of bounds". */
static KEI_NOINLINE void *kei_at_spec(kei_arr *a, int64_t i, int line) {
    return kei_at(a, i, line);
}

/* Str: an immutable byte string, a kei_arr with 1-byte elements. */
static KEI_NOINLINE kei_arr *kei_str_lit_alloc(const char *s, int64_t n) {
    kei_arr *a;
    if (n <= 4096) {
        int cls = kei_pool_cls(n);
        int64_t bytes = (int64_t)32 << cls;
        a = kei_pool_get(cls, bytes);
        a->rc = 1; a->len = n; a->cap = bytes; a->esz = 1;
        KEI_ALLOCATED();
    } else {
        a = kei_arr_alloc(n, 1, 0);
    }
    memcpy(a->data, s, (size_t)n);
    return a;
}
/* A string literal: immortal static buffer (no heap allocation or init branch). */
#define KEI_LIT(s, n) ((n) == 0 ? (kei_arr *)&kei_empty_str : (n) == 1 ? kei_byte_str((unsigned char)(s)[0]) : ({ static struct { union { int64_t rc; kei_arr *next; }; int64_t len; int64_t cap; int64_t esz; _Alignas(16) unsigned char data[(n) + 1]; } k_lit_ = { { KEI_IMMORTAL_RC }, (n), (n), 1, s }; (kei_arr *)&k_lit_; }))
static inline kei_arr *kei_str_lit(const char *s, int64_t n) {
    if (n == 0) return (kei_arr *)&kei_empty_str;
    if (n == 1) return kei_byte_str((unsigned char)s[0]);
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
/* Ensure *ps is unique with room for at least `add` more bytes. */
static KEI_NOINLINE kei_arr *kei_str_ensure(kei_arr **ps, int64_t add, int line) {
    kei_arr *a = *ps;
    if (a->len > INT64_MAX / 4 - add) kei_fail("string length overflow", line);
    int64_t need = a->len + add;
    int64_t cap = a->len * 2 > need ? a->len * 2 : need;
    if (cap < 32) cap = 32;
    if (a->rc > 1) {
        kei_arr *b = kei_arr_alloc(cap, 1, line);
        if (a->len > 0) memcpy(b->data, a->data, (size_t)a->len);
        b->len = a->len;
        KEI_RC_DEC(a);
        a = b;
    } else if (cap <= 4096) {
        int cls = kei_pool_cls(cap);
        int64_t pbytes = (int64_t)32 << cls;
        kei_arr *b = kei_pool_get(cls, pbytes);
        b->rc = 1; b->len = a->len; b->cap = pbytes; b->esz = 1;
        if (a->len > 0) memcpy(b->data, a->data, (size_t)a->len);
        kei_pool_put(a);
        a = b;
    } else {
        kei_arr *b = (kei_arr *)realloc(a, sizeof(kei_arr) + (size_t)cap);
        if (!b) { fputs("kei: out of memory\n", stderr); exit(102); }
        a = b; a->cap = cap;
    }
    *ps = a;
    return a;
}
/* s = s + t, in place when s is unique (amortized O(len t)). */
static KEI_NOINLINE void kei_str_append_slow(kei_arr **ps, kei_arr *t, int line) {
    kei_arr *a = *ps;
    if (t == a) { /* s = s + s */
        kei_arr *r = kei_str_cat(a, a, line);
        kei_release(a, 0);
        *ps = r;
        return;
    }
    a = kei_str_ensure(ps, t->len, line);
    memcpy(a->data + a->len, t->data, (size_t)t->len);
    a->len += t->len;
}
static inline void kei_str_append(kei_arr **ps, kei_arr *t, int line) {
    int64_t n = t->len;
    if (n == 0) return;
    kei_arr *a = *ps;
    if (a->len == 0) {
        *ps = kei_share(t);
        kei_release(a, 0);
        return;
    }
    if (KEI_LIKELY(a->rc == 1 && a->len <= a->cap - n && t != a)) {
        memcpy(a->data + a->len, t->data, (size_t)n);
        a->len += n;
        return;
    }
    kei_str_append_slow(ps, t, line);
}
static inline void kei_str_append_bytes(kei_arr **ps, const char *p, int64_t n, int line) {
    if (n == 0) return;
    kei_arr *a = *ps;
    if (KEI_UNLIKELY(a->rc > 1 || a->len > a->cap - n)) a = kei_str_ensure(ps, n, line);
    memcpy(a->data + a->len, p, (size_t)n);
    a->len += n;
}
static inline void kei_str_append_byte(kei_arr **ps, int64_t b, int line) {
    if (b < 0 || b > 255) kei_fail("byte out of range", line);
    kei_arr *a = *ps;
    if (KEI_UNLIKELY(a->rc > 1 || a->len >= a->cap)) a = kei_str_ensure(ps, 1, line);
    a->data[a->len++] = (unsigned char)b;
}
static void kei_str_append_int(kei_arr **ps, int64_t v, int line) {
    static const char d2[201] =
        "0001020304050607080910111213141516171819"
        "2021222324252627282930313233343536373839"
        "4041424344454647484950515253545556575859"
        "6061626364656667686970717273747576777879"
        "8081828384858687888990919293949596979899";
    uint64_t u = v < 0 ? 0 - (uint64_t)v : (uint64_t)v;
    uint64_t t = u;
    int64_t n = (v < 0) + 1;
    if (t >= 100000000ULL) {
        if (t >= 10000000000000000ULL) { n += 16; t /= 10000000000000000ULL; }
        if (t >= 100000000ULL) { n += 8; t /= 100000000ULL; }
    }
    if (t >= 10000ULL) { n += 4; t /= 10000ULL; }
    if (t >= 100ULL) { n += 2; t /= 100ULL; }
    if (t >= 10ULL) n += 1;
    kei_arr *a = *ps;
    if (KEI_UNLIKELY(a->rc > 1 || a->len > a->cap - n)) a = kei_str_ensure(ps, n, line);
    unsigned char *p = a->data + a->len + n;
    a->len += n;
    while (u >= 100) {
        uint64_t q = u / 100;
        unsigned r = (unsigned)(u - q * 100) * 2;
        u = q;
        *--p = (unsigned char)d2[r + 1];
        *--p = (unsigned char)d2[r];
    }
    if (u < 10) {
        *--p = (unsigned char)('0' + u);
    } else {
        unsigned r = (unsigned)u * 2;
        *--p = (unsigned char)d2[r + 1];
        *--p = (unsigned char)d2[r];
    }
    if (v < 0) *--p = '-';
}
static kei_arr *kei_str_sub(kei_arr *s, int64_t lo, int64_t hi, int line) {
    if (lo < 0 || lo > hi || hi > s->len) kei_fail("substring out of bounds", line);
    if (lo == hi) return (kei_arr *)&kei_empty_str;
    if (lo == 0 && hi == s->len) return kei_share(s);
    /* a fresh buffer even for one byte: the shared 1-byte strings are found
       by the byte's value, and a secret byte must not choose the memory read */
    return kei_str_lit_alloc((const char *)s->data + lo, hi - lo);
}
static inline bool kei_str_eq(kei_arr *a, kei_arr *b) {
    if (a == b) return true;
    return a->len == b->len && memcmp(a->data, b->data, (size_t)a->len) == 0;
}
static kei_arr *kei_str_of_int(int64_t v) {
    static const char d2[201] =
        "0001020304050607080910111213141516171819"
        "2021222324252627282930313233343536373839"
        "4041424344454647484950515253545556575859"
        "6061626364656667686970717273747576777879"
        "8081828384858687888990919293949596979899";
    char buf[24];
    char *e = buf + sizeof buf, *p = e;
    uint64_t u = v < 0 ? 0 - (uint64_t)v : (uint64_t)v;
    while (u >= 100) {
        uint64_t q = u / 100;
        unsigned r = (unsigned)(u - q * 100) * 2;
        u = q;
        *--p = d2[r + 1];
        *--p = d2[r];
    }
    if (u < 10) {
        *--p = (char)('0' + u);
    } else {
        unsigned r = (unsigned)u * 2;
        *--p = d2[r + 1];
        *--p = d2[r];
    }
    if (v < 0) *--p = '-';
    return kei_str_lit(p, (int64_t)(e - p));
}
static kei_arr *kei_str_byte(int64_t b, int line) {
    if (b < 0 || b > 255) kei_fail("byte out of range", line);
    unsigned char c = (unsigned char)b;
    return kei_str_lit_alloc((const char *)&c, 1); /* not a shared 1-byte string: see kei_str_sub */
}
static inline int64_t kei_str_at(kei_arr *s, int64_t i, int line) {
    if (i < 0 || i >= s->len) kei_fail("string index out of bounds", line);
    return s->data[i];
}
/* kei_str_at for string reads inside contracts: out of line, like kei_at_spec */
static KEI_NOINLINE int64_t kei_str_at_spec(kei_arr *s, int64_t i, int line) {
    return kei_str_at(s, i, line);
}
static void kse_str(void *p) { kei_share(*(kei_arr **)p); }
static void kre_str(void *p) { kei_release(*(kei_arr **)p, 0); }
/* a line from one task is never split by a line from another */
#if defined(KEI_THREADS) && !defined(_WIN32)
#define KEI_OUT_LOCK() flockfile(stdout)
#define KEI_OUT_UNLOCK() funlockfile(stdout)
#else
#define KEI_OUT_LOCK() ((void)0)
#define KEI_OUT_UNLOCK() ((void)0)
#endif
static void kei_println_s(kei_arr *s) { KEI_OUT_LOCK(); fwrite(s->data, 1, (size_t)s->len, stdout); putchar('\n'); KEI_OUT_UNLOCK(); }

static void kei_println_int(int64_t v) { KEI_OUT_LOCK(); kei_write_i64(stdout, v); putchar('\n'); KEI_OUT_UNLOCK(); }
static void kei_println_bool(bool v) { puts(v ? "true" : "false"); }
/* The shortest digits that read back as v, written as a Kei literal the way
   the compiler writes one: plain between 1e-4 and 1e16, otherwise with an
   exponent, and always with a fraction (1.0, 0.1, 1.0e300, 5.0e-324). */
static void kei_fmt_f64(char *out, double v) {
    char b[40], dig[24];
    for (int p = 0; p < 17; p++) { snprintf(b, sizeof b, "%.*e", p, v); if (strtod(b, 0) == v) break; }
    int nd = 0, neg = b[0] == '-';
    const char *q = b + neg;
    for (; *q && *q != 'e'; q++) if (*q != '.') dig[nd++] = *q;
    int ex = atoi(q + 1);
    while (nd > 1 && dig[nd - 1] == '0') nd--;
    char *o = out;
    if (neg) *o++ = '-';
    if (v == 0) { strcpy(o, "0.0"); return; }
    if (ex >= -4 && ex < 16) {
        if (ex < 0) {
            *o++ = '0'; *o++ = '.';
            for (int i = 0; i < -ex - 1; i++) *o++ = '0';
            for (int i = 0; i < nd; i++) *o++ = dig[i];
        } else {
            for (int i = 0; i <= ex; i++) *o++ = i < nd ? dig[i] : '0';
            *o++ = '.';
            if (nd > ex + 1) for (int i = ex + 1; i < nd; i++) *o++ = dig[i];
            else *o++ = '0';
        }
        *o = 0;
    } else {
        *o++ = dig[0]; *o++ = '.';
        if (nd > 1) for (int i = 1; i < nd; i++) *o++ = dig[i];
        else *o++ = '0';
        sprintf(o, "e%d", ex);
    }
}
static void kei_println_f64(double v) { char b[48]; kei_fmt_f64(b, v); puts(b); }
/* `to_str` of a base type other than Int (L7b, ADR 0063): the value as a
   Kei literal. A string is quoted with the escapes Kei reads; another
   control byte is written \xHH, which Kei does not read back. */
static kei_arr *kei_show_str(kei_arr *s) {
    kei_arr *o = kei_str_lit("\"", 1);
    for (int64_t i = 0; i < s->len; i++) {
        unsigned char c = s->data[i];
        const char *e = c == '"' ? "\\\"" : c == '\\' ? "\\\\" : c == '\n' ? "\\n" : c == '\t' ? "\\t" : c == '\r' ? "\\r" : c == 0 ? "\\0" : 0;
        if (e) kei_str_append_bytes(&o, e, 2, 0);
        else if (c < 32 || c == 127) { char h[5]; snprintf(h, sizeof h, "\\x%02X", c); kei_str_append_bytes(&o, h, 4, 0); }
        else kei_str_append_byte(&o, c, 0);
    }
    kei_str_append_byte(&o, '"', 0);
    return o;
}
static kei_arr *kei_show_bool(bool v) { return v ? kei_str_lit("true", 4) : kei_str_lit("false", 5); }
static kei_arr *kei_show_f64(double v) { char b[48]; kei_fmt_f64(b, v); return kei_str_lit(b, (int64_t)strlen(b)); }
static kei_arr *kei_show_u64(int64_t v) { char b[24]; int n = snprintf(b, sizeof b, "%llu", (unsigned long long)(uint64_t)v); return kei_str_lit(b, n); }
static void kei_println_arr_int(kei_arr *a) {
    putchar('[');
    for (int64_t i = 0; i < a->len; i++) {
        if (i) fputs(", ", stdout);
        kei_write_i64(stdout, ((int64_t *)a->data)[i]);
    }
    puts("]");
}
static void kei_println_arr_bool(kei_arr *a) {
    putchar('[');
    for (int64_t i = 0; i < a->len; i++) {
        if (i) fputs(", ", stdout);
        fputs(((bool *)a->data)[i] ? "true" : "false", stdout);
    }
    puts("]");
}
"#;

const RUNTIME_OS: &str = r#"#include <errno.h>
#include <dirent.h>
#include <sys/stat.h>
#include <limits.h>
#ifdef _WIN32
#include <process.h>
#else
#include <unistd.h>
#include <sys/wait.h>
#include <poll.h>
#include <fcntl.h>
#include <signal.h>
#endif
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
/* A pipe whose ends are not inherited by programs started later: a child
   started by another thread must not keep this child's input open. */
#ifndef _WIN32
#ifdef __linux__
int pipe2(int pipefd[2], int flags);
#endif
static int kei_pipe(int fd[2]) {
#ifdef __linux__
    return pipe2(fd, O_CLOEXEC);
#else
    if (pipe(fd) != 0) return -1;
    fcntl(fd[0], F_SETFD, FD_CLOEXEC);
    fcntl(fd[1], F_SETFD, FD_CLOEXEC);
    return 0;
#endif
}
#endif
/* std/os run_io: runs argv with `input` on its standard input and returns
   what it wrote to standard output; its standard error is inherited. The
   exit status (-1 if it could not be run or was killed) is kept for the
   next sys_run_status call. Input is written while output is read, so a
   program that answers before it has read everything does not deadlock. */
static KEI_TLS int64_t kei_run_status;
static int64_t kei_x_sys_run_status(void) { return kei_run_status; }
static kei_arr *kei_x_sys_run_io(kei_arr *argv, kei_arr *input) {
    kei_run_status = -1;
#ifdef _WIN32
    (void)argv; (void)input;
    return kei_str_lit("", 0);
#else
    int64_t n = argv->len;
    if (n == 0) return kei_str_lit("", 0);
    char **a = malloc((size_t)(n + 1) * sizeof(char *));
    if (!a) { fputs("kei: out of memory\n", stderr); exit(102); }
    for (int64_t i = 0; i < n; i++) a[i] = kei_cstr(((kei_arr **)argv->data)[i]);
    a[n] = NULL;
    int in[2], out[2];
    if (kei_pipe(in) != 0) { in[0] = in[1] = -1; }
    if (in[0] < 0 || kei_pipe(out) != 0) {
        if (in[0] >= 0) { close(in[0]); close(in[1]); }
        for (int64_t i = 0; i < n; i++) free(a[i]);
        free(a);
        return kei_str_lit("", 0);
    }
    fflush(stdout);
    fflush(stderr);
    /* a child that exits without reading its input must not stop this program */
    struct sigaction ign, prev;
    memset(&ign, 0, sizeof ign);
    ign.sa_handler = SIG_IGN;
    sigemptyset(&ign.sa_mask);
    sigaction(SIGPIPE, &ign, &prev);
    pid_t pid = fork();
    if (pid == 0) {
        signal(SIGPIPE, SIG_DFL);
        dup2(in[0], 0);
        dup2(out[1], 1);
        close(in[0]); close(in[1]); close(out[0]); close(out[1]);
        execvp(a[0], a);
        _exit(127);
    }
    close(in[0]);
    close(out[1]);
    for (int64_t i = 0; i < n; i++) free(a[i]);
    free(a);
    size_t cap = 4096, got = 0;
    unsigned char *buf = (unsigned char *)malloc(cap);
    if (!buf) { fputs("kei: out of memory\n", stderr); exit(102); }
    if (pid > 0) {
        int wfd = in[1];
        int64_t sent = 0;
        fcntl(wfd, F_SETFL, fcntl(wfd, F_GETFL) | O_NONBLOCK);
        if (input->len == 0) { close(wfd); wfd = -1; }
        for (;;) {
            struct pollfd fds[2];
            int k = 0;
            fds[k].fd = out[0]; fds[k].events = POLLIN; fds[k].revents = 0; k++;
            if (wfd >= 0) { fds[k].fd = wfd; fds[k].events = POLLOUT; fds[k].revents = 0; k++; }
            if (poll(fds, (nfds_t)k, -1) < 0) { if (errno == EINTR) continue; break; }
            if (wfd >= 0 && fds[1].revents) {
                ssize_t w = write(wfd, input->data + sent, (size_t)(input->len - sent));
                if (w > 0) sent += w;
                if ((w < 0 && errno != EAGAIN && errno != EINTR) || sent == input->len) { close(wfd); wfd = -1; }
            }
            if (fds[0].revents) {
                if (got == cap) {
                    cap *= 2;
                    unsigned char *nb = (unsigned char *)realloc(buf, cap);
                    if (!nb) { fputs("kei: out of memory\n", stderr); exit(102); }
                    buf = nb;
                }
                ssize_t r = read(out[0], buf + got, cap - got);
                if (r > 0) got += (size_t)r;
                else if (r == 0 || (errno != EINTR && errno != EAGAIN)) break;
            }
        }
        if (wfd >= 0) close(wfd);
        int st = 0;
        pid_t w;
        while ((w = waitpid(pid, &st, 0)) < 0 && errno == EINTR) {}
        if (w == pid && WIFEXITED(st)) kei_run_status = WEXITSTATUS(st);
    } else {
        close(in[1]);
    }
    close(out[0]);
    sigaction(SIGPIPE, &prev, NULL);
    kei_arr *r = kei_str_lit((const char *)buf, (int64_t)got);
    free(buf);
    return r;
#endif
}
/* Standard input is read without holding its stdio lock: a task blocked
   reading it must not keep another task's `exit` from closing the streams
   (musl's exit locks every FILE). Only one task reads standard input at a
   time, as a program that reads requests does. */
#ifdef _WIN32
#define kei_stdin_getc() getc(stdin)
#else
#define kei_stdin_getc() getc_unlocked(stdin)
#endif
/* std/os read_line: one line of standard input without its line break,
   after flushing standard output; at the end of input kei_stdin_ended is 1
   (a last line without a line break is still a line). */
static KEI_TLS int64_t kei_stdin_ended;
static int64_t kei_x_sys_stdin_ended(void) { return kei_stdin_ended; }
static kei_arr *kei_x_sys_read_line(void) {
    fflush(stdout);
    size_t cap = 256, n = 0;
    unsigned char *buf = (unsigned char *)malloc(cap);
    if (!buf) { fputs("kei: out of memory\n", stderr); exit(102); }
    int ch;
    while ((ch = kei_stdin_getc()) != EOF && ch != '\n') {
        if (n == cap) {
            cap *= 2;
            unsigned char *nb = (unsigned char *)realloc(buf, cap);
            if (!nb) { fputs("kei: out of memory\n", stderr); exit(102); }
            buf = nb;
        }
        buf[n++] = (unsigned char)ch;
    }
    kei_stdin_ended = ch == EOF && n == 0;
    kei_arr *r = kei_str_lit((const char *)buf, (int64_t)n);
    free(buf);
    return r;
}
/* std/os read_bytes: n bytes of standard input (fewer only where the input
   ends), after flushing standard output. It reads from the same buffer as
   read_line, so a header line and the body after it can be read in turn.
   The buffer grows as bytes arrive, so a large n from a peer costs memory
   only for the bytes actually sent. */
static kei_arr *kei_x_sys_read_bytes(int64_t n) {
    fflush(stdout);
    size_t cap = 256, got = 0;
    unsigned char *buf = (unsigned char *)malloc(cap);
    if (!buf) { fputs("kei: out of memory\n", stderr); exit(102); }
    while (n > 0 && got < (size_t)n) {
        if (got == cap) {
            cap *= 2;
            unsigned char *nb = (unsigned char *)realloc(buf, cap);
            if (!nb) { fputs("kei: out of memory\n", stderr); exit(102); }
            buf = nb;
        }
        int ch = kei_stdin_getc();
        if (ch == EOF) break;
        buf[got++] = (unsigned char)ch;
    }
    kei_arr *a = kei_str_lit((const char *)buf, (int64_t)got);
    free(buf);
    return a;
}
/* std/os flush: writes out what standard output holds. */
static void kei_x_flush(void) { fflush(stdout); }
/* std/os self_path: the absolute path of the running program's executable,
   with symbolic links resolved, or "" when the system cannot tell. */
#ifdef __APPLE__
#include <mach-o/dyld.h>
#endif
static kei_arr *kei_x_self_path(void) {
#if defined(_WIN32)
    char *p = NULL;
    if (_get_pgmptr(&p) != 0 || !p || !*p) return kei_str_lit("", 0);
    return kei_real_path(kei_str_lit(p, (int64_t)strlen(p)));
#elif defined(__APPLE__)
    char buf[PATH_MAX];
    uint32_t size = sizeof buf;
    if (_NSGetExecutablePath(buf, &size) != 0) return kei_str_lit("", 0);
    return kei_real_path(kei_str_lit(buf, (int64_t)strlen(buf)));
#elif defined(__linux__)
    return kei_real_path(kei_str_lit("/proc/self/exe", 14));
#else
    return kei_real_path(kei_str_lit("/proc/curproc/file", 18));
#endif
}
/* std/os start/exchange/stop: a program that runs alongside this one,
   talked to through its standard input and output (its standard error is
   inherited). A child belongs to the thread that started it: the table is
   thread-local. exchange writes the input while it reads the output, so a
   child that answers before it has read everything does not deadlock; it
   returns the output up to the first line equal to `until`, keeping what
   follows for the next call. If the child closes its output first, it
   returns all that is left and the child is over (kei_child_answered = 0). */
typedef struct { int pid; int in; int out; unsigned char *buf; size_t len, cap; int over; } kei_child;
static KEI_TLS kei_child *kei_children;
static KEI_TLS int64_t kei_nchildren;
static KEI_TLS int64_t kei_child_answered;
static int64_t kei_x_sys_child_answered(void) { return kei_child_answered; }
static int64_t kei_x_sys_child_start(kei_arr *argv) {
#ifdef _WIN32
    (void)argv;
    return -1;
#else
    int64_t n = argv->len;
    if (n == 0) return -1;
    kei_child *t = (kei_child *)realloc(kei_children, (size_t)(kei_nchildren + 1) * sizeof(kei_child));
    if (!t) { fputs("kei: out of memory\n", stderr); exit(102); }
    kei_children = t;
    int in[2], out[2];
    if (kei_pipe(in) != 0) return -1;
    if (kei_pipe(out) != 0) { close(in[0]); close(in[1]); return -1; }
    char **a = malloc((size_t)(n + 1) * sizeof(char *));
    if (!a) { fputs("kei: out of memory\n", stderr); exit(102); }
    for (int64_t i = 0; i < n; i++) a[i] = kei_cstr(((kei_arr **)argv->data)[i]);
    a[n] = NULL;
    fflush(stdout);
    fflush(stderr);
    pid_t pid = fork();
    if (pid == 0) {
        signal(SIGPIPE, SIG_DFL);
        dup2(in[0], 0);
        dup2(out[1], 1);
        close(in[0]); close(in[1]); close(out[0]); close(out[1]);
        execvp(a[0], a);
        _exit(127);
    }
    for (int64_t i = 0; i < n; i++) free(a[i]);
    free(a);
    close(in[0]);
    close(out[1]);
    if (pid < 0) { close(in[1]); close(out[0]); return -1; }
    fcntl(in[1], F_SETFD, FD_CLOEXEC);
    fcntl(out[0], F_SETFD, FD_CLOEXEC);
    fcntl(in[1], F_SETFL, fcntl(in[1], F_GETFL) | O_NONBLOCK);
    kei_child *c = &kei_children[kei_nchildren];
    c->pid = (int)pid; c->in = in[1]; c->out = out[0]; c->buf = NULL; c->len = 0; c->cap = 0; c->over = 0;
    return kei_nchildren++;
#endif
}
#ifndef _WIN32
/* The length of the output before the line `until` and the length with it
   (both -1 if the buffer has no such line yet). */
static void kei_child_find(kei_child *c, kei_arr *until, int64_t *before, int64_t *after) {
    size_t u = (size_t)until->len;
    *before = -1; *after = -1;
    size_t start = 0;
    while (start < c->len) {
        unsigned char *nl = (unsigned char *)memchr(c->buf + start, '\n', c->len - start);
        if (!nl) return;
        size_t end = (size_t)(nl - c->buf);
        if (end - start == u && memcmp(c->buf + start, until->data, u) == 0) {
            *before = (int64_t)start; *after = (int64_t)end + 1;
            return;
        }
        start = end + 1;
    }
}
#endif
static kei_arr *kei_x_sys_child_exchange(int64_t id, kei_arr *input, kei_arr *until) {
    kei_child_answered = 0;
#ifdef _WIN32
    (void)id; (void)input; (void)until;
    return kei_str_lit("", 0);
#else
    if (id < 0 || id >= kei_nchildren) return kei_str_lit("", 0);
    kei_child *c = &kei_children[id];
    struct sigaction ign, prev;
    memset(&ign, 0, sizeof ign);
    ign.sa_handler = SIG_IGN;
    sigemptyset(&ign.sa_mask);
    sigaction(SIGPIPE, &ign, &prev);
    int64_t sent = 0, before = -1, after = -1;
    int writing = !c->over && c->in >= 0 && input->len > 0;
    kei_child_find(c, until, &before, &after);
    while (before < 0 && !c->over) {
        struct pollfd fds[2];
        int k = 0;
        fds[k].fd = c->out; fds[k].events = POLLIN; fds[k].revents = 0; k++;
        if (writing) { fds[k].fd = c->in; fds[k].events = POLLOUT; fds[k].revents = 0; k++; }
        if (poll(fds, (nfds_t)k, -1) < 0) { if (errno == EINTR) continue; c->over = 1; break; }
        if (writing && fds[1].revents) {
            ssize_t w = write(c->in, input->data + sent, (size_t)(input->len - sent));
            if (w > 0) sent += w;
            if (w < 0 && errno != EAGAIN && errno != EINTR) writing = 0;
            if (sent == input->len) writing = 0;
        }
        if (fds[0].revents) {
            if (c->len == c->cap) {
                size_t nc = c->cap ? c->cap * 2 : 4096;
                unsigned char *nb = (unsigned char *)realloc(c->buf, nc);
                if (!nb) { fputs("kei: out of memory\n", stderr); exit(102); }
                c->buf = nb; c->cap = nc;
            }
            ssize_t r = read(c->out, c->buf + c->len, c->cap - c->len);
            if (r > 0) { c->len += (size_t)r; kei_child_find(c, until, &before, &after); }
            else if (r == 0 || (errno != EINTR && errno != EAGAIN)) c->over = 1;
        }
    }
    sigaction(SIGPIPE, &prev, NULL);
    kei_arr *r;
    if (before >= 0) {
        r = kei_str_lit((const char *)c->buf, before);
        memmove(c->buf, c->buf + after, c->len - (size_t)after);
        c->len -= (size_t)after;
        kei_child_answered = 1;
    } else {
        r = kei_str_lit((const char *)c->buf, (int64_t)c->len);
        c->len = 0;
    }
    return r;
#endif
}
/* Closes the child's input and waits for it: its exit status, or -1. */
static int64_t kei_x_sys_child_stop(int64_t id) {
#ifdef _WIN32
    (void)id;
    return -1;
#else
    if (id < 0 || id >= kei_nchildren) return -1;
    kei_child *c = &kei_children[id];
    if (c->pid <= 0) return -1;
    if (c->in >= 0) { close(c->in); c->in = -1; }
    if (c->out >= 0) { close(c->out); c->out = -1; }
    free(c->buf); c->buf = NULL; c->len = c->cap = 0; c->over = 1;
    int st = 0;
    pid_t w;
    while ((w = waitpid((pid_t)c->pid, &st, 0)) < 0 && errno == EINTR) {}
    c->pid = 0;
    return w > 0 && WIFEXITED(st) ? WEXITSTATUS(st) : -1;
#endif
}
/* ---- std/fs, std/time and std/rand. File operations return an errno value
   (0 on success) or keep it in kei_fs_err for the next fs_error call, so the
   Kei side turns every failure into an `fs.Error` value. Paths reach this
   code only after std/fs has rejected NUL bytes. */
#include <time.h>
#ifdef _WIN32
#include <direct.h>
#include <windows.h>
errno_t rand_s(unsigned int *r);
#else
#ifdef __linux__
#include <sys/random.h>
#endif
#endif
static KEI_TLS int kei_fs_err;
static int64_t kei_x_fs_error(void) { return kei_fs_err; }
/* The kind of an errno value, as the index of std/fs's `ErrorKind`. */
static int64_t kei_x_fs_kind(int64_t e) {
    switch (e) {
    case ENOENT: return 0;
    case EEXIST: return 1;
    case EACCES: case EPERM: return 2;
    case ENOTDIR: return 3;
    case EISDIR: return 4;
    case ENOTEMPTY: return 5;
    case EINVAL: case ENAMETOOLONG: return 6;
    default: return 7;
    }
}
static kei_arr *kei_x_fs_message(int64_t e) {
    const char *m = strerror((int)e);
    return kei_str_lit(m, (int64_t)strlen(m));
}
static kei_arr *kei_x_fs_read(kei_arr *path) {
    char *p = kei_cstr(path);
    FILE *fp = fopen(p, "rb");
    free(p);
    if (!fp) { kei_fs_err = errno; return kei_str_lit("", 0); }
    kei_arr *a = kei_read_all(fp);
    int e = errno;
    fclose(fp);
    if (!a) { kei_fs_err = e ? e : EIO; return kei_str_lit("", 0); }
    kei_fs_err = 0;
    return a;
}
static int64_t kei_fs_put(kei_arr *path, kei_arr *data, const char *mode) {
    char *p = kei_cstr(path);
    FILE *fp = fopen(p, mode);
    free(p);
    if (!fp) return errno;
    size_t w = fwrite(data->data, 1, (size_t)data->len, fp);
    int e = w == (size_t)data->len ? 0 : (errno ? errno : EIO);
    if (fclose(fp) != 0 && !e) e = errno ? errno : EIO;
    return e;
}
static int64_t kei_x_fs_write(kei_arr *path, kei_arr *data) { return kei_fs_put(path, data, "wb"); }
static int64_t kei_x_fs_append(kei_arr *path, kei_arr *data) { return kei_fs_put(path, data, "ab"); }
/* [errno, kind (0 file, 1 directory, 2 other), size, permission bits,
   modification time in Unix seconds], following symbolic links. */
static kei_arr *kei_x_fs_stat(kei_arr *path) {
    char *p = kei_cstr(path);
    struct stat st;
    int r = stat(p, &st);
    int e = errno;
    free(p);
    kei_arr *a = kei_arr_alloc(5, sizeof(int64_t), 0);
    int64_t *v = (int64_t *)a->data;
    memset(v, 0, 5 * sizeof(int64_t));
    if (r != 0) { v[0] = e ? e : EIO; return a; }
    v[1] = S_ISREG(st.st_mode) ? 0 : S_ISDIR(st.st_mode) ? 1 : 2;
    v[2] = st.st_size < 0 ? 0 : (int64_t)st.st_size;
    v[3] = (int64_t)(st.st_mode & 07777);
    v[4] = (int64_t)st.st_mtime;
    return a;
}
static int64_t kei_x_fs_mkdir(kei_arr *path) {
    char *p = kei_cstr(path);
#ifdef _WIN32
    int r = _mkdir(p);
#else
    int r = mkdir(p, 0777);
#endif
    int e = errno;
    free(p);
    return r == 0 ? 0 : e;
}
static int64_t kei_x_fs_remove(kei_arr *path) {
    char *p = kei_cstr(path);
    int r = remove(p);
    int e = errno;
#ifdef _WIN32
    if (r != 0) { r = _rmdir(p); if (r != 0) e = errno; }
#endif
    free(p);
    return r == 0 ? 0 : e;
}
static int64_t kei_x_fs_rename(kei_arr *from, kei_arr *to) {
    char *a = kei_cstr(from), *b = kei_cstr(to);
    int r = rename(a, b);
    int e = errno;
    free(a);
    free(b);
    return r == 0 ? 0 : e;
}
static kei_arr *kei_x_fs_list(kei_arr *path) {
    kei_arr *a = kei_list_dir(path);
    if (!a) { kei_fs_err = errno ? errno : EIO; return kei_arr_alloc(0, sizeof(kei_arr *), 0); }
    kei_fs_err = 0;
    return a;
}
/* Wall-clock milliseconds, kept within the dates std/time covers
   (0001-01-01 to 9999-12-31), as its extern contract promises. */
static int64_t kei_x_time_unix_ms(void) {
#ifdef KEI_SIM
    /* a simulation starts at 2025-01-01T00:00:00Z on its virtual clock */
    KEI_SIM_POINT();
    /* within the dates std/time covers, like the real clock below */
    return kei_sim_now > INT64_C(253402300799999) - INT64_C(1735689600000) ? INT64_C(253402300799999) : INT64_C(1735689600000) + kei_sim_now;
#endif
    struct timespec ts;
    int64_t ms;
    if (timespec_get(&ts, TIME_UTC) != TIME_UTC) ms = (int64_t)time(NULL) * 1000;
    else ms = (int64_t)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
    if (ms < -62135596800000LL) ms = -62135596800000LL;
    if (ms > 253402300799999LL) ms = 253402300799999LL;
    return ms;
}
static int64_t kei_x_time_mono_ms(void) {
#ifdef KEI_SIM
    KEI_SIM_POINT();
    return kei_sim_now;
#endif
#ifdef _WIN32
    return (int64_t)GetTickCount64();
#else
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (int64_t)ts.tv_sec * 1000 + ts.tv_nsec / 1000000;
#endif
}
static void kei_x_time_sleep_ms(int64_t ms) {
#ifdef KEI_FIBERS
    /* a light task sleeps without holding its thread (roadmap C3c) */
    if (kei_fiber_sleep(ms)) return;
#endif
#ifdef _WIN32
    Sleep((DWORD)ms);
#else
    struct timespec ts = { (time_t)(ms / 1000), (long)(ms % 1000) * 1000000L };
    while (nanosleep(&ts, &ts) != 0 && errno == EINTR) {}
#endif
}
/* n bytes from the operating system's CSPRNG. Randomness never degrades
   silently: if the generator fails, the program stops. */
static kei_arr *kei_x_rand_bytes(int64_t n) {
    kei_arr *o = kei_arr_alloc(n, 1, 0);
    int ok = 1;
#if defined(KEI_SIM)
    /* under simulation the bytes come from the run's seed */
    for (int64_t i = 0; i < n; i++) o->data[i] = (unsigned char)(kei_sim_next(&kei_sim_rand_rng) >> 56);
#elif defined(_WIN32)
    for (int64_t i = 0; i < n && ok; i++) {
        unsigned int r;
        if (rand_s(&r) != 0) ok = 0;
        else o->data[i] = (unsigned char)r;
    }
#elif defined(__linux__)
    int64_t got = 0;
    while (got < n) {
        ssize_t k = getrandom(o->data + got, (size_t)(n - got), 0);
        if (k < 0) {
            if (errno == EINTR) continue;
            ok = 0;
            break;
        }
        got += k;
    }
#else
    if (n > 0) arc4random_buf(o->data, (size_t)n);
#endif
    if (!ok) { fputs("kei: the operating system's random number generator failed\n", stderr); exit(103); }
    return o;
}
"#;

/// std/crypto: the verified HACL* code (runtime/hacl/hacl.c, generated by
/// tools/hacl/amalgamate.py) and the wrappers that std/crypto's externs call.
const RUNTIME_CRYPTO: &str = concat!(include_str!("../runtime/hacl/hacl.c"), include_str!("../runtime/crypto.c"));
/// Whether a `crypto_` extern is implemented by libcrux (runtime/libcrux).
pub fn is_mlkem_extern(short: &str) -> bool {
    short.starts_with("crypto_mlkem") || short.starts_with("crypto_sha3")
}

/// Whether a `crypto_` extern is implemented by mldsa-native (runtime/mldsa).
pub fn is_mldsa_extern(short: &str) -> bool {
    short.starts_with("crypto_mldsa")
}

/// The worker pool for `scope` (programs built with KEI_THREADS).
const RUNTIME_THREADS: &str = include_str!("../runtime/threads.c");

/// libcrux's ML-KEM-768/1024 and SHA-3, only for programs that call them (the
/// file is large and adds seconds to every C build).
const RUNTIME_MLKEM: &str = concat!(include_str!("../runtime/libcrux/mlkem.c"), include_str!("../runtime/crypto_mlkem.c"));
/// mldsa-native's ML-DSA-44/65/87, only for programs that call them, for
/// the same reason.
const RUNTIME_MLDSA: &str = concat!(include_str!("../runtime/mldsa/mldsa.c"), include_str!("../runtime/crypto_mldsa.c"));

const RUNTIME_NET: &str = r#"/* ---- std/net: TCP sockets, a readiness poller (epoll / kqueue), clocks and
   worker processes. A handle is (generation << 32) | fd: a handle used after
   its socket was closed (even if the fd number was reused) is rejected. */
#if !defined(_WIN32) && !defined(KEI_SIM)
#include <sys/socket.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <arpa/inet.h>
#include <netdb.h>
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <time.h>
#ifdef __linux__
#include <sys/epoll.h>
#else
#include <sys/event.h>
#endif
static uint32_t *kei_net_gen = 0;
static uint8_t *kei_net_cur = 0;
static uint8_t *kei_net_want = 0;
static uint8_t *kei_net_in_dirty = 0;
static uint8_t *kei_net_isconn = 0;
/* calls in progress on each descriptor, and whether its handle was closed
   meanwhile (the descriptor is then closed when the last call ends) */
static uint32_t *kei_net_busy = 0;
static uint8_t *kei_net_closing = 0;
/* the receive timeout set on a descriptor read by sys_recv_wait (0: none,
   the descriptor is still non-blocking) */
static int32_t *kei_net_rcvto = 0;
static int64_t kei_net_nconn = 0;
static int *kei_net_dirty = 0;
static int kei_net_ndirty = 0;
static int kei_net_capdirty = 0;
static int kei_net_ngen = 0;
static int kei_net_q = -1;
static KEI_TLS int64_t kei_net_status = 0;
/* With tasks (roadmap C3) several threads use sockets: the handle table and
   the poller's bookkeeping are guarded by one lock. */
#ifdef KEI_THREADS
static pthread_mutex_t kei_net_mu = PTHREAD_MUTEX_INITIALIZER;
#define KEI_NET_LOCK() pthread_mutex_lock(&kei_net_mu)
#define KEI_NET_UNLOCK() pthread_mutex_unlock(&kei_net_mu)
#else
#define KEI_NET_LOCK() ((void)0)
#define KEI_NET_UNLOCK() ((void)0)
#endif
static volatile sig_atomic_t kei_net_stop = 0;
static void kei_net_on_stop(int s) { (void)s; __atomic_store_n(&kei_net_stop, 1, __ATOMIC_SEQ_CST); }
static int64_t kei_net_handle_locked(int fd) {
    if (fd >= kei_net_ngen) {
        int n = kei_net_ngen ? kei_net_ngen : 1024;
        while (n <= fd) n *= 2;
        uint32_t *g = (uint32_t *)realloc(kei_net_gen, (size_t)n * sizeof(uint32_t));
        uint8_t *c = (uint8_t *)realloc(kei_net_cur, (size_t)n);
        uint8_t *w = (uint8_t *)realloc(kei_net_want, (size_t)n);
        uint8_t *d = (uint8_t *)realloc(kei_net_in_dirty, (size_t)n);
        uint8_t *k = (uint8_t *)realloc(kei_net_isconn, (size_t)n);
        uint32_t *b = (uint32_t *)realloc(kei_net_busy, (size_t)n * sizeof(uint32_t));
        uint8_t *z = (uint8_t *)realloc(kei_net_closing, (size_t)n);
        int32_t *t = (int32_t *)realloc(kei_net_rcvto, (size_t)n * sizeof(int32_t));
        if (!g || !c || !w || !d || !k || !b || !z || !t) { fputs("kei: out of memory\n", stderr); exit(102); }
        memset(g + kei_net_ngen, 0, (size_t)(n - kei_net_ngen) * sizeof(uint32_t));
        memset(c + kei_net_ngen, 0, (size_t)(n - kei_net_ngen));
        memset(w + kei_net_ngen, 0, (size_t)(n - kei_net_ngen));
        memset(d + kei_net_ngen, 0, (size_t)(n - kei_net_ngen));
        memset(k + kei_net_ngen, 0, (size_t)(n - kei_net_ngen));
        memset(b + kei_net_ngen, 0, (size_t)(n - kei_net_ngen) * sizeof(uint32_t));
        memset(z + kei_net_ngen, 0, (size_t)(n - kei_net_ngen));
        memset(t + kei_net_ngen, 0, (size_t)(n - kei_net_ngen) * sizeof(int32_t));
        kei_net_gen = g; kei_net_cur = c; kei_net_want = w; kei_net_in_dirty = d; kei_net_isconn = k;
        kei_net_busy = b; kei_net_closing = z; kei_net_rcvto = t;
        kei_net_ngen = n;
    }
    kei_net_gen[fd] = (kei_net_gen[fd] + 1) & 0x7fffffff;
    if (!kei_net_gen[fd]) kei_net_gen[fd] = 1;
    kei_net_cur[fd] = 0;
    kei_net_want[fd] = 0;
    kei_net_rcvto[fd] = 0;
    return ((int64_t)kei_net_gen[fd] << 32) | fd;
}
static int64_t kei_net_handle(int fd) {
    KEI_NET_LOCK();
    int64_t h = kei_net_handle_locked(fd);
    KEI_NET_UNLOCK();
    return h;
}
/* A handle for a connection: accepted (counted in sys_conns) or dialed. */
static int64_t kei_net_conn_handle_locked(int fd, bool accepted) {
    int64_t h = kei_net_handle_locked(fd);
    kei_net_isconn[fd] = accepted ? 2 : 1;
    if (accepted) kei_net_nconn++;
    return h;
}
static int64_t kei_x_sys_conns(void) {
    KEI_NET_LOCK();
    int64_t n = kei_net_nconn;
    KEI_NET_UNLOCK();
    return n;
}
static int kei_net_fd_locked(int64_t h) {
    if (h < 0) return -1;
    int fd = (int)(h & 0xffffffff);
    if (fd >= kei_net_ngen || (int64_t)kei_net_gen[fd] != (h >> 32)) return -1;
    return fd;
}
static int kei_net_fd(int64_t h) {
    KEI_NET_LOCK();
    int fd = kei_net_fd_locked(h);
    KEI_NET_UNLOCK();
    return fd;
}
/* The descriptor of h for one system call, or -1. While the call runs the
   descriptor stays open even if another thread closes h, so its number
   cannot be reused for a new connection under the call (roadmap C3); the
   lock is not held during the call. Pair with kei_net_release. */
static int kei_net_acquire(int64_t h) {
    KEI_NET_LOCK();
    int fd = kei_net_fd_locked(h);
    if (fd >= 0) kei_net_busy[fd]++;
    KEI_NET_UNLOCK();
    return fd;
}
/* Closes a descriptor of the runtime; light tasks forget it first. */
static void kei_net_close_fd(int fd) {
#ifdef KEI_FIBERS
    kei_fiber_fd_closed(fd);
#endif
    close(fd);
}
static void kei_net_release(int fd) {
    KEI_NET_LOCK();
    if (--kei_net_busy[fd] == 0 && kei_net_closing[fd]) {
        kei_net_closing[fd] = 0;
        kei_net_close_fd(fd);
    }
    KEI_NET_UNLOCK();
}
static void kei_net_init(void) {
    static int done = 0;
    if (__atomic_exchange_n(&done, 1, __ATOMIC_SEQ_CST)) return;
    signal(SIGPIPE, SIG_IGN);
}
static void kei_fmt_u32(char *out, int v) {
    char b[16]; int n = 0;
    unsigned u = v < 0 ? 0 : (unsigned)v;
    do { b[n++] = (char)('0' + u % 10); u /= 10; } while (u);
    for (int i = 0; i < n; i++) out[i] = b[n - 1 - i];
    out[n] = 0;
}
static int64_t kei_x_sys_listen(kei_arr *host, int64_t port, int64_t backlog, bool reuseport) {
    kei_net_init();
    char *h = kei_cstr(host), ps[16];
    kei_fmt_u32(ps, (int)port);
    struct addrinfo hints, *res = 0;
    memset(&hints, 0, sizeof hints);
    hints.ai_family = AF_UNSPEC; hints.ai_socktype = SOCK_STREAM; hints.ai_flags = AI_PASSIVE;
    int rc = getaddrinfo(h[0] ? h : NULL, ps, &hints, &res);
    free(h);
    if (rc != 0) return -EINVAL;
    int fd = -1, err = EADDRNOTAVAIL;
    for (struct addrinfo *a = res; a; a = a->ai_next) {
        fd = socket(a->ai_family, a->ai_socktype, a->ai_protocol);
        if (fd < 0) { err = errno; continue; }
        int one = 1;
        setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one);
#ifdef SO_REUSEPORT
        if (reuseport) setsockopt(fd, SOL_SOCKET, SO_REUSEPORT, &one, sizeof one);
#endif
        if (bind(fd, a->ai_addr, a->ai_addrlen) == 0 && listen(fd, (int)backlog) == 0) break;
        err = errno; close(fd); fd = -1;
    }
    freeaddrinfo(res);
    if (fd < 0) return -(int64_t)err;
    fcntl(fd, F_SETFL, fcntl(fd, F_GETFL, 0) | O_NONBLOCK);
    fcntl(fd, F_SETFD, FD_CLOEXEC);
    return kei_net_handle(fd);
}
/* A new connection, -1 if none is waiting, or another negative errno. */
static int64_t kei_net_accept_fd(int lfd) {
    for (;;) {
#ifdef __linux__
        int fd = accept4(lfd, NULL, NULL, SOCK_NONBLOCK | SOCK_CLOEXEC);
#else
        int fd = accept(lfd, NULL, NULL);
#endif
        if (fd < 0) {
            if (errno == EINTR) continue;
            if (errno == EAGAIN || errno == EWOULDBLOCK || errno == ECONNABORTED) return -1;
            return -(int64_t)errno;
        }
#ifndef __linux__
        fcntl(fd, F_SETFL, fcntl(fd, F_GETFL, 0) | O_NONBLOCK);
        fcntl(fd, F_SETFD, FD_CLOEXEC);
#endif
        int one = 1;
        setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof one);
#ifdef SO_NOSIGPIPE
        setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &one, sizeof one);
#endif
        KEI_NET_LOCK();
        int64_t h = kei_net_conn_handle_locked(fd, true);
        KEI_NET_UNLOCK();
        return h;
    }
}
static int64_t kei_x_sys_accept(int64_t l) {
    int lfd = kei_net_acquire(l);
    if (lfd < 0) return -EBADF;
    int64_t r = kei_net_accept_fd(lfd);
    kei_net_release(lfd);
    return r;
}
/* Up to max bytes; when the result is empty, sys_status says why:
   1 = nothing to read yet, 2 = end of stream, 3 = error. */
static kei_arr *kei_net_recv_fd(int fd, int64_t max, int flags) {
    static KEI_TLS unsigned char buf[65536];
    if (max > (int64_t)sizeof buf) max = (int64_t)sizeof buf;
    if (max < 1) max = 1;
    for (;;) {
        ssize_t n = recv(fd, buf, (size_t)max, flags);
        if (n > 0) { kei_net_status = 0; return kei_str_lit((const char *)buf, (int64_t)n); }
        if (n == 0) { kei_net_status = 2; return kei_str_lit("", 0); }
        if (errno == EINTR) continue;
        kei_net_status = (errno == EAGAIN || errno == EWOULDBLOCK) ? 1 : 3;
        return kei_str_lit("", 0);
    }
}
static kei_arr *kei_x_sys_recv(int64_t h, int64_t max) {
    int fd = kei_net_acquire(h);
    if (fd < 0) { kei_net_status = 3; return kei_str_lit("", 0); }
    kei_arr *r = kei_net_recv_fd(fd, max, MSG_DONTWAIT);
    kei_net_release(fd);
    return r;
}
/* Like sys_recv, but sleeps in recv for at most timeout_ms: the descriptor
   becomes blocking with that receive timeout (set again only when it
   changes). Every other call keeps non-blocking behaviour with
   MSG_DONTWAIT. A timeout reads as "nothing yet" (status 1). */
static kei_arr *kei_x_sys_recv_wait(int64_t h, int64_t max, int64_t timeout_ms) {
    int fd = kei_net_acquire(h);
    if (fd < 0) { kei_net_status = 3; return kei_str_lit("", 0); }
#ifdef KEI_FIBERS
    /* a light task: read if something is there, else park until the
       scheduler's poller sees data (roadmap C3c) */
    if (kei_cur_fiber) {
        int64_t until = kei_mono_ms() + timeout_ms;
        uint32_t gen = (uint32_t)(h >> 32);
        for (;;) {
            kei_arr *r;
            if (kei_fiber_fd_empty(fd, gen)) {
                /* nothing has arrived since the last read: wait first */
                kei_net_status = 1;
                r = kei_str_lit("", 0);
            } else {
                r = kei_net_recv_fd(fd, max, MSG_DONTWAIT);
                if (kei_net_status != 1) {
                    if (kei_net_status == 0) kei_fiber_fd_filled(fd);
                    kei_net_release(fd);
                    if (kei_net_status == 0) {
                        /* the status is per thread: keep it across the yield */
                        kei_fiber_tick();
                        kei_net_status = 0;
                    }
                    return r;
                }
            }
            int64_t left = until - kei_mono_ms();
            int w = left <= 0 ? 0 : kei_fiber_wait_fd(fd, gen, false, left);
            /* other tasks of this thread ran meanwhile: set the status again */
            if (w == 0) { kei_net_release(fd); kei_net_status = 1; return r; }
            if (w < 0) break;
        }
    }
#endif
    int32_t t = timeout_ms < 1 ? 1 : timeout_ms > 86400000 ? 86400000 : (int32_t)timeout_ms;
    /* the descriptor's mode is changed under the lock, and the cache only
       after both changes succeeded */
    KEI_NET_LOCK();
    bool ok = kei_net_rcvto[fd] == t;
    if (!ok) {
        struct timeval tv;
        tv.tv_sec = t / 1000;
        tv.tv_usec = (t % 1000) * 1000;
        ok = setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof tv) == 0;
        if (ok && kei_net_rcvto[fd] == 0) ok = fcntl(fd, F_SETFL, fcntl(fd, F_GETFL, 0) & ~O_NONBLOCK) == 0;
        kei_net_rcvto[fd] = ok ? t : 0;
    }
    KEI_NET_UNLOCK();
    kei_arr *r = ok ? kei_net_recv_fd(fd, max, 0) : kei_net_recv_fd(fd, max, MSG_DONTWAIT);
    kei_net_release(fd);
    return r;
}
static int64_t kei_x_sys_status(void) { return kei_net_status; }
/* Writes data[from..]; the number of bytes written, -1 if none could be
   written yet, -2 on error. */
static int64_t kei_net_send_fd(int fd, kei_arr *data, int64_t from) {
#ifdef MSG_NOSIGNAL
    int flags = MSG_NOSIGNAL | MSG_DONTWAIT;
#else
    int flags = MSG_DONTWAIT;
#endif
    for (;;) {
        ssize_t n = send(fd, data->data + from, (size_t)(data->len - from), flags);
        if (n >= 0) return (int64_t)n;
        if (errno == EINTR) continue;
        return (errno == EAGAIN || errno == EWOULDBLOCK) ? -1 : -2;
    }
}
static int64_t kei_x_sys_send(int64_t h, kei_arr *data, int64_t from) {
    if (from < 0 || from > data->len) return -2;
    int fd = kei_net_acquire(h);
    if (fd < 0) return -2;
    int64_t r = from == data->len ? 0 : kei_net_send_fd(fd, data, from);
    kei_net_release(fd);
#ifdef KEI_FIBERS
    if (r >= 0) kei_fiber_tick();
#endif
    return r;
}
static void kei_x_sys_close(int64_t h) {
    KEI_NET_LOCK();
    int fd = kei_net_fd_locked(h);
    if (fd >= 0) {
        kei_net_gen[fd] = (kei_net_gen[fd] + 1) & 0x7fffffff;
        kei_net_cur[fd] = 0;
        kei_net_want[fd] = 0;
        uint8_t conn = kei_net_isconn[fd];
        if (conn == 2) kei_net_nconn--;
        kei_net_isconn[fd] = 0;
        /* the handle stops naming the descriptor before it is closed, so the
           number is reused only for a new handle; a call in progress on it
           closes it when it ends. A connection is shut down at once: that
           wakes a task waiting on it and sends the FIN now (not done for a
           listener, which forked workers share). */
        if (kei_net_busy[fd]) {
            kei_net_closing[fd] = 1;
            if (conn) shutdown(fd, SHUT_RDWR);
        } else {
            kei_net_close_fd(fd);
        }
    }
    KEI_NET_UNLOCK();
}
static bool kei_net_queue(void) {
    if (kei_net_q >= 0) return true;
#ifdef __linux__
    kei_net_q = epoll_create1(EPOLL_CLOEXEC);
#else
    kei_net_q = kqueue();
#endif
    return kei_net_q >= 0;
}
/* Sets which readiness of h the poller reports (both false: none).
   Changes are coalesced and flushed in kei_x_sys_wait. */
static bool kei_x_sys_watch(int64_t h, bool rd, bool wr) {
    KEI_NET_LOCK();
    int fd = kei_net_fd_locked(h);
    if (fd < 0 || !kei_net_queue()) { KEI_NET_UNLOCK(); return false; }
    uint8_t want = (uint8_t)((rd ? 1 : 0) | (wr ? 2 : 0));
    kei_net_want[fd] = want;
    if (want != kei_net_cur[fd] && !kei_net_in_dirty[fd]) {
        if (kei_net_ndirty == kei_net_capdirty) {
            int n = kei_net_capdirty ? kei_net_capdirty * 2 : 256;
            int *p = (int *)realloc(kei_net_dirty, (size_t)n * sizeof(int));
            if (!p) { fputs("kei: out of memory\n", stderr); exit(102); }
            kei_net_dirty = p; kei_net_capdirty = n;
        }
        kei_net_dirty[kei_net_ndirty++] = fd;
        kei_net_in_dirty[fd] = 1;
    }
    KEI_NET_UNLOCK();
    return true;
}
/* Ready handles, as handle * 4 + 1 (readable) + 2 (writable), waiting at most
   timeout_ms (-1: no limit). Empty after a timeout or a signal. */
static kei_arr *kei_x_sys_wait(int64_t timeout_ms) {
    enum { N = 1024 };
    int64_t out[N];
    int k = 0;
    KEI_NET_LOCK();
    bool q = kei_net_queue();
    if (!q) KEI_NET_UNLOCK();
    if (q) {
        int t = timeout_ms < 0 ? -1 : timeout_ms > 86400000 ? 86400000 : (int)timeout_ms;
#ifdef __linux__
        for (int i = 0; i < kei_net_ndirty; i++) {
            int fd = kei_net_dirty[i];
            kei_net_in_dirty[fd] = 0;
            uint8_t cur = kei_net_cur[fd], want = kei_net_want[fd];
            if (cur == want) continue;
            int64_t h = ((int64_t)kei_net_gen[fd] << 32) | fd;
            struct epoll_event ev;
            memset(&ev, 0, sizeof ev);
            ev.events = ((want & 1) ? EPOLLIN | EPOLLRDHUP : 0) | ((want & 2) ? EPOLLOUT : 0);
            ev.data.u64 = (uint64_t)h;
            int op = !want ? EPOLL_CTL_DEL : (!cur ? EPOLL_CTL_ADD : EPOLL_CTL_MOD);
            if (epoll_ctl(kei_net_q, op, fd, &ev) == 0 || (op == EPOLL_CTL_DEL && errno == ENOENT)) {
                kei_net_cur[fd] = want;
            } else if (op == EPOLL_CTL_MOD && errno == ENOENT && epoll_ctl(kei_net_q, EPOLL_CTL_ADD, fd, &ev) == 0) {
                kei_net_cur[fd] = want;
            }
        }
        kei_net_ndirty = 0;
        KEI_NET_UNLOCK();
        struct epoll_event evs[N];
        int n = epoll_wait(kei_net_q, evs, N, t);
        for (int i = 0; i < n; i++) {
            int64_t bits = ((evs[i].events & (EPOLLIN | EPOLLRDHUP | EPOLLHUP | EPOLLERR)) ? 1 : 0) | ((evs[i].events & EPOLLOUT) ? 2 : 0);
            out[k++] = (int64_t)evs[i].data.u64 * 4 + bits;
        }
#else
        struct kevent chg[N];
        int nchg = 0;
        for (int i = 0; i < kei_net_ndirty; i++) {
            int fd = kei_net_dirty[i];
            kei_net_in_dirty[fd] = 0;
            uint8_t cur = kei_net_cur[fd], want = kei_net_want[fd];
            if (cur == want) continue;
            int64_t h = ((int64_t)kei_net_gen[fd] << 32) | fd;
            if (nchg + 2 > N) {
                kevent(kei_net_q, chg, nchg, NULL, 0, NULL);
                nchg = 0;
            }
            if ((want & 1) != (cur & 1)) {
                EV_SET(&chg[nchg++], fd, EVFILT_READ, (want & 1) ? (EV_ADD | EV_ENABLE) : EV_DELETE, 0, 0, (void *)(intptr_t)h);
            }
            if ((want & 2) != (cur & 2)) {
                EV_SET(&chg[nchg++], fd, EVFILT_WRITE, (want & 2) ? (EV_ADD | EV_ENABLE) : EV_DELETE, 0, 0, (void *)(intptr_t)h);
            }
            kei_net_cur[fd] = want;
        }
        kei_net_ndirty = 0;
        /* the changes are applied under the lock, so that a handle closed
           meanwhile is not registered again */
        if (nchg) kevent(kei_net_q, chg, nchg, NULL, 0, NULL);
        KEI_NET_UNLOCK();
        struct kevent evs[N];
        struct timespec ts = { t / 1000, (long)(t % 1000) * 1000000L };
        int n = kevent(kei_net_q, NULL, 0, evs, N, t < 0 ? NULL : &ts);
        for (int i = 0; i < n; i++) {
            if (evs[i].flags & EV_ERROR) continue;
            int64_t bits = evs[i].filter == EVFILT_WRITE ? 2 : 1;
            out[k++] = (int64_t)(intptr_t)evs[i].udata * 4 + bits;
        }
#endif
    }
    if (k == 0) return KEI_EMPTY_ARR(sizeof(int64_t));
    kei_arr *a = kei_arr_alloc(k, sizeof(int64_t), 0);
    memcpy(a->data, out, (size_t)k * sizeof(int64_t));
    return a;
}
/* Connects to host:port (resolved with getaddrinfo, which may block),
   trying each address in turn and waiting at most timeout_ms in total.
   The handle of a connected non-blocking socket, -ETIMEDOUT, or another
   negative errno. */
static int64_t kei_x_sys_connect(kei_arr *host, int64_t port, int64_t timeout_ms) {
    kei_net_init();
    char *h = kei_cstr(host), ps[16];
    kei_fmt_u32(ps, (int)port);
    struct addrinfo hints, *res = 0;
    memset(&hints, 0, sizeof hints);
    hints.ai_family = AF_UNSPEC; hints.ai_socktype = SOCK_STREAM;
    struct timespec t0;
    clock_gettime(CLOCK_MONOTONIC, &t0);
    int rc = getaddrinfo(h, ps, &hints, &res);
    free(h);
    if (rc != 0) return -EHOSTUNREACH;
    int fd = -1, err = EHOSTUNREACH;
    for (struct addrinfo *a = res; a; a = a->ai_next) {
        fd = socket(a->ai_family, a->ai_socktype, a->ai_protocol);
        if (fd < 0) { err = errno; continue; }
        fcntl(fd, F_SETFL, fcntl(fd, F_GETFL, 0) | O_NONBLOCK);
        fcntl(fd, F_SETFD, FD_CLOEXEC);
        int r;
        do { r = connect(fd, a->ai_addr, a->ai_addrlen); } while (r < 0 && errno == EINTR);
        if (r < 0 && errno == EINPROGRESS) {
            struct timespec now;
            clock_gettime(CLOCK_MONOTONIC, &now);
            int64_t left = timeout_ms - ((int64_t)(now.tv_sec - t0.tv_sec) * 1000 + (now.tv_nsec - t0.tv_nsec) / 1000000);
            struct pollfd p;
            p.fd = fd; p.events = POLLOUT; p.revents = 0;
            int pr = -2;
#ifdef KEI_FIBERS
            /* woken by an edge that was not this connection's: wait on */
            for (;;) {
                pr = kei_fiber_wait_fd(fd, 0, true, left < 0 ? 0 : left);
                if (pr != 1) break;
                if (poll(&p, 1, 0) > 0) break;
                clock_gettime(CLOCK_MONOTONIC, &now);
                left = timeout_ms - ((int64_t)(now.tv_sec - t0.tv_sec) * 1000 + (now.tv_nsec - t0.tv_nsec) / 1000000);
                if (left <= 0) { pr = 0; break; }
            }
            if (pr == -1) pr = -2;
#endif
            if (pr == -2) {
                do { pr = poll(&p, 1, left < 0 ? 0 : left > 2147483647 ? 2147483647 : (int)left); } while (pr < 0 && errno == EINTR);
            }
            if (pr == 0) { kei_net_close_fd(fd); fd = -1; err = ETIMEDOUT; break; }
            int e = 0;
            socklen_t l = sizeof e;
            if (pr < 0 || getsockopt(fd, SOL_SOCKET, SO_ERROR, &e, &l) < 0) e = errno;
            if (e == 0) break;
            errno = e;
        } else if (r == 0) {
            break;
        }
        err = errno; kei_net_close_fd(fd); fd = -1;
    }
    freeaddrinfo(res);
    if (fd < 0) return -(int64_t)err;
    int one = 1;
    setsockopt(fd, IPPROTO_TCP, TCP_NODELAY, &one, sizeof one);
#ifdef SO_NOSIGPIPE
    setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &one, sizeof one);
#endif
    KEI_NET_LOCK();
    int64_t ch = kei_net_conn_handle_locked(fd, false);
    KEI_NET_UNLOCK();
    return ch;
}
/* Waits (outside the shared poller) until h is readable or writable:
   1 ready, 0 timed out, -1 error. */
static int64_t kei_x_sys_poll_one(int64_t h, bool wr, int64_t timeout_ms) {
    int fd = kei_net_acquire(h);
    if (fd < 0) return -1;
#ifdef KEI_FIBERS
    if (kei_cur_fiber) {
        /* the poller reports edges: look at the descriptor's state first,
           and park only when it is not ready */
        int64_t until = timeout_ms < 0 ? -1 : kei_mono_ms() + (timeout_ms > KEI_WAIT_MAX ? KEI_WAIT_MAX : timeout_ms);
        for (;;) {
            struct pollfd p0;
            p0.fd = fd; p0.events = wr ? POLLOUT : POLLIN; p0.revents = 0;
            if (poll(&p0, 1, 0) > 0) { kei_net_release(fd); kei_fiber_tick(); return (p0.revents & POLLNVAL) ? -1 : 1; }
            int64_t left = until < 0 ? -1 : until - kei_mono_ms();
            int w = left == 0 || (until >= 0 && left < 0) ? 0 : kei_fiber_wait_fd(fd, (uint32_t)(h >> 32), wr, left);
            if (w == 0) { kei_net_release(fd); return 0; }
            if (w < 0) break;
            /* woken: look at the descriptor again (the edge may be stale) */
        }
    }
#endif
    struct pollfd p;
    p.fd = fd; p.events = wr ? POLLOUT : POLLIN; p.revents = 0;
    int t = timeout_ms < 0 ? -1 : timeout_ms > 2147483647 ? 2147483647 : (int)timeout_ms;
    int64_t res;
    for (;;) {
        int r = poll(&p, 1, t);
        if (r < 0 && errno == EINTR) continue;
        res = r < 0 ? -1 : r == 0 ? 0 : (p.revents & POLLNVAL) ? -1 : 1;
        break;
    }
    kei_net_release(fd);
    return res;
}
static kei_arr *kei_x_sys_strerror(int64_t code) {
    const char *m = strerror((int)(code < 0 ? -code : code));
    return kei_str_lit(m, (int64_t)strlen(m));
}
static kei_arr *kei_net_peer_fd(int fd) {
    struct sockaddr_storage ss;
    socklen_t sl = sizeof ss;
    char b[INET6_ADDRSTRLEN] = "";
    if (fd >= 0 && getpeername(fd, (struct sockaddr *)&ss, &sl) == 0) {
        if (ss.ss_family == AF_INET) inet_ntop(AF_INET, &((struct sockaddr_in *)&ss)->sin_addr, b, sizeof b);
        else if (ss.ss_family == AF_INET6) inet_ntop(AF_INET6, &((struct sockaddr_in6 *)&ss)->sin6_addr, b, sizeof b);
    }
    return kei_str_lit(b, (int64_t)strlen(b));
}
static kei_arr *kei_x_sys_peer(int64_t h) {
    int fd = kei_net_acquire(h);
    kei_arr *r = kei_net_peer_fd(fd);
    if (fd >= 0) kei_net_release(fd);
    return r;
}
static bool kei_x_sys_stopping(void) { return __atomic_load_n(&kei_net_stop, __ATOMIC_SEQ_CST) != 0; }
/* Runs n worker processes. Each returns from here with its index; the parent
   restarts workers that die, and on SIGTERM / SIGINT forwards the signal,
   waits for the workers to finish and exits. With n <= 1 there is no fork. */
static int64_t kei_x_sys_workers(int64_t n) {
    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_handler = kei_net_on_stop; /* no SA_RESTART: blocking waits return */
    sigaction(SIGTERM, &sa, NULL);
    sigaction(SIGINT, &sa, NULL);
    kei_net_init();
    if (n <= 1) return 0;
    if (n > 1024) n = 1024;
#ifdef KEI_FIBERS
    /* the schedulers' threads would not exist in the forked workers */
    if (__atomic_load_n(&kei_nscheds, __ATOMIC_ACQUIRE) > 0) {
        fputs("kei: net.workers must be called before any task that takes a capability starts\n", stderr);
        exit(104);
    }
    kei_sched_share = n;
#endif
    pid_t *kids = (pid_t *)calloc((size_t)n, sizeof(pid_t));
    fflush(stdout); fflush(stderr);
    for (int64_t i = 0; i < n; i++) {
        pid_t p = fork();
        if (p == 0) { free(kids); return i; }
        kids[i] = p;
    }
    int64_t live = n;
    while (live > 0) {
        int st;
        pid_t p = wait(&st);
        if (p < 0) {
            if (errno == EINTR) {
                if (kei_net_stop) for (int64_t i = 0; i < n; i++) if (kids[i] > 0) kill(kids[i], SIGTERM);
                continue;
            }
            break;
        }
        for (int64_t i = 0; i < n; i++) {
            if (kids[i] != p) continue;
            kids[i] = 0;
            live--;
            if (!kei_net_stop) {
                fputs("kei: worker ", stderr);
                kei_write_i64(stderr, i);
                fputs(" exited (status ", stderr);
                kei_write_i64(stderr, (int64_t)st);
                fputs("); restarting\n", stderr);
                struct timespec d = { 0, 100000000L };
                nanosleep(&d, NULL);
                fflush(stdout); fflush(stderr);
                pid_t q = fork();
                if (q == 0) { free(kids); return i; }
                if (q > 0) { kids[i] = q; live++; }
            }
        }
    }
    exit(0);
}
#elif defined(KEI_SIM)
/* ---- std/net under `kei test --simulate` (roadmap C4): an in-memory
   network in the one process. A listener is known by its port (the host is
   not looked at); a connection is a pair of sockets, each with a receive
   buffer of KEI_SN_BUF bytes. Reads and writes move a random part of what
   they could (seeded, like the scheduler), so a program meets short reads
   and short writes; a closed side reads as the end of the stream on the
   other. Every call is a point where the scheduler may switch tasks, and a
   wait parks the task until a socket changes or its virtual deadline
   passes. A handle is (1 << 32) | index; indices are not reused. */
#include <time.h>
#define KEI_SN_BUF 65536
typedef struct {
    uint8_t kind;      /* 0 closed, 1 listener, 2 connection */
    uint8_t eof;       /* the other side has closed */
    uint8_t accepted;  /* counted in sys_conns */
    uint8_t want;      /* readiness sys_wait reports: 1 read, 2 write */
    int64_t port;
    int64_t peer;      /* the other side's index, -1 once it closed */
    int64_t *acc;      /* a listener's connections not yet accepted */
    int64_t nacc, capacc;
    unsigned char *buf;
    int64_t len;
} kei_sn_sock;
static kei_sn_sock *kei_sn = 0;
static int64_t kei_sn_n = 0, kei_sn_cap = 0, kei_sn_conns = 0;
static pthread_mutex_t kei_sn_mu = PTHREAD_MUTEX_INITIALIZER;
static kei_cond kei_sn_cv = KEI_COND_INIT;
static KEI_TLS int64_t kei_net_status = 0;
static int64_t kei_sn_new(uint8_t kind) {
    if (kei_sn_n == kei_sn_cap) {
        int64_t n = kei_sn_cap ? kei_sn_cap * 2 : 64;
        kei_sn_sock *p = (kei_sn_sock *)realloc(kei_sn, (size_t)n * sizeof *p);
        if (!p) { fputs("kei: out of memory\n", stderr); exit(102); }
        kei_sn = p; kei_sn_cap = n;
    }
    kei_sn_sock *s = &kei_sn[kei_sn_n];
    memset(s, 0, sizeof *s);
    s->kind = kind;
    s->peer = -1;
    return kei_sn_n++;
}
static int64_t kei_sn_handle(int64_t i) { return ((int64_t)1 << 32) | i; }
static kei_sn_sock *kei_sn_at(int64_t h) {
    if (h < 0 || (h >> 32) != 1) return 0;
    int64_t i = h & 0xffffffff;
    if (i >= kei_sn_n || kei_sn[i].kind == 0) return 0;
    return &kei_sn[i];
}
static kei_sn_sock *kei_sn_peer(kei_sn_sock *s) { return s->peer < 0 ? 0 : &kei_sn[s->peer]; }
/* a random amount from 1 to n (half the time all of it) */
static int64_t kei_sn_part(int64_t n) {
    if (n <= 1 || (kei_sim_next(&kei_sim_sched_rng) & 1)) return n;
    return 1 + (int64_t)(kei_sim_next(&kei_sim_sched_rng) % (uint64_t)n);
}
static void kei_sn_changed(void) { kei_cond_broadcast(&kei_sn_cv); }
/* Waits for a change on the network until at_ms (-1: no limit): false
   once the deadline has passed. */
static bool kei_sn_wait(int64_t at_ms) {
    if (at_ms < 0) { kei_cond_wait(&kei_sn_cv, &kei_sn_mu); return true; }
    if (at_ms <= kei_sim_now) return false;
    struct timespec unused = { 0, 0 };
    return kei_cond_timedwait(&kei_sn_cv, &kei_sn_mu, &unused, at_ms) != ETIMEDOUT;
}
static int64_t kei_sn_deadline(int64_t timeout_ms) {
    if (timeout_ms < 0) return -1;
    return kei_sim_now + (timeout_ms > KEI_WAIT_MAX ? KEI_WAIT_MAX : timeout_ms);
}
/* readiness of a socket: 1 readable, 2 writable */
static int kei_sn_ready(kei_sn_sock *s) {
    if (s->kind == 1) return s->nacc > 0 ? 1 : 0;
    kei_sn_sock *p = kei_sn_peer(s);
    return ((s->len > 0 || s->eof) ? 1 : 0) | ((!p || p->len < KEI_SN_BUF) ? 2 : 0);
}
static int64_t kei_x_sys_conns(void) { return kei_sn_conns; }
static int64_t kei_x_sys_listen(kei_arr *host, int64_t port, int64_t backlog, bool reuseport) {
    (void)host; (void)backlog; (void)reuseport;
    KEI_SIM_POINT();
    if (port < 0 || port > 65535) return -EINVAL;
    if (port == 0) {
        /* any free port, as the system would choose one */
        for (port = 49152; port <= 65535; port++) {
            bool used = false;
            for (int64_t i = 0; i < kei_sn_n; i++)
                if (kei_sn[i].kind == 1 && kei_sn[i].port == port) used = true;
            if (!used) break;
        }
        if (port > 65535) return -EADDRINUSE;
    }
    for (int64_t i = 0; i < kei_sn_n; i++)
        if (kei_sn[i].kind == 1 && kei_sn[i].port == port) return -EADDRINUSE;
    int64_t i = kei_sn_new(1);
    kei_sn[i].port = port;
    return kei_sn_handle(i);
}
static int64_t kei_x_sys_accept(int64_t l) {
    KEI_SIM_POINT();
    kei_sn_sock *s = kei_sn_at(l);
    if (!s) return -EBADF;
    if (s->kind != 1) return -EINVAL;
    if (s->nacc == 0) { KEI_SIM_POLLED(); return -1; }
    int64_t i = s->acc[0];
    memmove(s->acc, s->acc + 1, (size_t)(s->nacc - 1) * sizeof(int64_t));
    s->nacc--;
    kei_sn[i].accepted = 1;
    kei_sn_conns++;
    return kei_sn_handle(i);
}
static kei_arr *kei_sn_recv(kei_sn_sock *s, int64_t max) {
    if (!s || s->kind != 2) { kei_net_status = 3; return kei_str_lit("", 0); }
    if (s->len == 0) { kei_net_status = s->eof ? 2 : 1; return kei_str_lit("", 0); }
    if (max < 1) max = 1;
    int64_t k = kei_sn_part(s->len < max ? s->len : max);
    kei_arr *r = kei_str_lit((const char *)s->buf, k);
    memmove(s->buf, s->buf + k, (size_t)(s->len - k));
    s->len -= k;
    kei_net_status = 0;
    kei_sn_changed();
    return r;
}
static kei_arr *kei_x_sys_recv(int64_t h, int64_t max) {
    KEI_SIM_POINT();
    kei_arr *r = kei_sn_recv(kei_sn_at(h), max);
    if (kei_net_status == 1) KEI_SIM_POLLED();
    return r;
}
static kei_arr *kei_x_sys_recv_wait(int64_t h, int64_t max, int64_t timeout_ms) {
    KEI_SIM_POINT();
    int64_t at = kei_sn_deadline(timeout_ms < 0 ? 0 : timeout_ms);
    pthread_mutex_lock(&kei_sn_mu);
    for (;;) {
        kei_arr *r = kei_sn_recv(kei_sn_at(h), max);
        if (kei_net_status != 1) { pthread_mutex_unlock(&kei_sn_mu); return r; }
        if (at <= kei_sim_now || !kei_sn_wait(at)) {
            /* timed out: other tasks may have set the status meanwhile */
            pthread_mutex_unlock(&kei_sn_mu);
            kei_net_status = 1;
            KEI_SIM_POLLED();
            return r;
        }
        kei_release(r, 0);
    }
}
static int64_t kei_x_sys_status(void) { return kei_net_status; }
static int64_t kei_x_sys_send(int64_t h, kei_arr *data, int64_t from) {
    KEI_SIM_POINT();
    if (from < 0 || from > data->len) return -2;
    kei_sn_sock *s = kei_sn_at(h);
    if (!s || s->kind != 2) return -2;
    if (from == data->len) return 0;
    kei_sn_sock *p = kei_sn_peer(s);
    if (!p) return -2;
    int64_t room = KEI_SN_BUF - p->len;
    if (room <= 0) return -1;
    int64_t want = data->len - from;
    int64_t k = kei_sn_part(want < room ? want : room);
    if (!p->buf) {
        p->buf = (unsigned char *)malloc(KEI_SN_BUF);
        if (!p->buf) { fputs("kei: out of memory\n", stderr); exit(102); }
    }
    memcpy(p->buf + p->len, data->data + from, (size_t)k);
    p->len += k;
    kei_sn_changed();
    return k;
}
static void kei_sn_close(int64_t i) {
    kei_sn_sock *s = &kei_sn[i];
    if (s->kind == 2) {
        if (s->accepted) kei_sn_conns--;
        kei_sn_sock *p = kei_sn_peer(s);
        if (p) { p->eof = 1; p->peer = -1; }
    } else if (s->kind == 1) {
        /* connections nobody accepted: the clients see them close */
        for (int64_t j = 0; j < s->nacc; j++) kei_sn_close(s->acc[j]);
        free(s->acc);
    }
    free(s->buf);
    memset(s, 0, sizeof *s);
    s->peer = -1;
}
static void kei_x_sys_close(int64_t h) {
    KEI_SIM_POINT();
    kei_sn_sock *s = kei_sn_at(h);
    if (!s) return;
    kei_sn_close(h & 0xffffffff);
    kei_sn_changed();
}
static bool kei_x_sys_watch(int64_t h, bool rd, bool wr) {
    kei_sn_sock *s = kei_sn_at(h);
    if (!s) return false;
    s->want = (uint8_t)((rd ? 1 : 0) | (wr ? 2 : 0));
    return true;
}
static kei_arr *kei_x_sys_wait(int64_t timeout_ms) {
    KEI_SIM_POINT();
    int64_t at = kei_sn_deadline(timeout_ms);
    pthread_mutex_lock(&kei_sn_mu);
    for (;;) {
        int64_t k = 0;
        for (int64_t i = 0; i < kei_sn_n; i++)
            if (kei_sn[i].kind && (kei_sn_ready(&kei_sn[i]) & kei_sn[i].want)) k++;
        if (k > 0) {
            kei_arr *a = kei_arr_alloc(k, sizeof(int64_t), 0);
            int64_t *o = (int64_t *)a->data;
            for (int64_t i = 0; i < kei_sn_n; i++) {
                int b = kei_sn[i].kind ? kei_sn_ready(&kei_sn[i]) & kei_sn[i].want : 0;
                if (b) *o++ = kei_sn_handle(i) * 4 + b;
            }
            pthread_mutex_unlock(&kei_sn_mu);
            return a;
        }
        if (timeout_ms == 0 || !kei_sn_wait(at)) break;
    }
    pthread_mutex_unlock(&kei_sn_mu);
    if (timeout_ms == 0) KEI_SIM_POLLED();
    return KEI_EMPTY_ARR(sizeof(int64_t));
}
static int64_t kei_x_sys_connect(kei_arr *host, int64_t port, int64_t timeout_ms) {
    (void)host; (void)timeout_ms;
    KEI_SIM_POINT();
    int64_t l = -1;
    for (int64_t i = 0; i < kei_sn_n; i++)
        if (kei_sn[i].kind == 1 && kei_sn[i].port == port) l = i;
    if (l < 0 || kei_sn[l].nacc >= 4096) return -ECONNREFUSED;
    int64_t a = kei_sn_new(2), b = kei_sn_new(2);
    kei_sn[a].peer = b; kei_sn[b].peer = a;
    kei_sn[a].port = kei_sn[b].port = port;
    kei_sn_sock *s = &kei_sn[l];
    if (s->nacc == s->capacc) {
        int64_t n = s->capacc ? s->capacc * 2 : 16;
        int64_t *p = (int64_t *)realloc(s->acc, (size_t)n * sizeof(int64_t));
        if (!p) { fputs("kei: out of memory\n", stderr); exit(102); }
        s->acc = p; s->capacc = n;
    }
    s->acc[s->nacc++] = b;
    kei_sn_changed();
    return kei_sn_handle(a);
}
static int64_t kei_x_sys_poll_one(int64_t h, bool wr, int64_t timeout_ms) {
    KEI_SIM_POINT();
    int64_t at = kei_sn_deadline(timeout_ms);
    pthread_mutex_lock(&kei_sn_mu);
    int64_t r;
    for (;;) {
        kei_sn_sock *s = kei_sn_at(h);
        if (!s) { r = -1; break; }
        if (kei_sn_ready(s) & (wr ? 2 : 1)) { r = 1; break; }
        if (timeout_ms == 0 || !kei_sn_wait(at)) { r = 0; break; }
    }
    pthread_mutex_unlock(&kei_sn_mu);
    if (r == 0 && timeout_ms == 0) KEI_SIM_POLLED();
    return r;
}
static kei_arr *kei_x_sys_strerror(int64_t code) {
    const char *m = strerror((int)(code < 0 ? -code : code));
    return kei_str_lit(m, (int64_t)strlen(m));
}
static kei_arr *kei_x_sys_peer(int64_t h) {
    return kei_sn_at(h) && kei_sn_at(h)->kind == 2 ? kei_str_lit("127.0.0.1", 9) : kei_str_lit("", 0);
}
static bool kei_x_sys_stopping(void) { return false; }
/* one process: a simulation does not fork */
static int64_t kei_x_sys_workers(int64_t n) { (void)n; return 0; }
#else
/* Windows: networking is not supported yet; every call fails. */
#include <time.h>
static int64_t kei_net_status = 3;
static int64_t kei_x_sys_listen(kei_arr *host, int64_t port, int64_t backlog, bool reuseport) { (void)host; (void)port; (void)backlog; (void)reuseport; return -ENOSYS; }
static int64_t kei_x_sys_accept(int64_t l) { (void)l; return -ENOSYS; }
static kei_arr *kei_x_sys_recv(int64_t h, int64_t max) { (void)h; (void)max; return kei_str_lit("", 0); }
static int64_t kei_x_sys_status(void) { return kei_net_status; }
static int64_t kei_x_sys_send(int64_t h, kei_arr *data, int64_t from) { (void)h; (void)data; (void)from; return -2; }
static void kei_x_sys_close(int64_t h) { (void)h; }
static bool kei_x_sys_watch(int64_t h, bool rd, bool wr) { (void)h; (void)rd; (void)wr; return false; }
static kei_arr *kei_x_sys_wait(int64_t timeout_ms) { (void)timeout_ms; return kei_arr_alloc(0, sizeof(int64_t), 0); }
static int64_t kei_x_sys_connect(kei_arr *host, int64_t port, int64_t timeout_ms) { (void)host; (void)port; (void)timeout_ms; return -ENOSYS; }
static int64_t kei_x_sys_poll_one(int64_t h, bool wr, int64_t timeout_ms) { (void)h; (void)wr; (void)timeout_ms; return -1; }
static int64_t kei_x_sys_conns(void) { return 0; }
static kei_arr *kei_x_sys_recv_wait(int64_t h, int64_t max, int64_t timeout_ms) { (void)h; (void)max; (void)timeout_ms; return kei_str_lit("", 0); }
static kei_arr *kei_x_sys_strerror(int64_t code) { (void)code; return kei_str_lit("networking is not supported on this platform", 44); }
static kei_arr *kei_x_sys_peer(int64_t h) { (void)h; return kei_str_lit("", 0); }
static bool kei_x_sys_stopping(void) { return false; }
static int64_t kei_x_sys_workers(int64_t n) { (void)n; return 0; }
#endif
"#;

pub fn cty(prog: &Program, t: &TypeRef) -> String {
    match prog.base(t) {
        TypeRef::Int => "int64_t".into(),
        TypeRef::F64 => "double".into(),
        TypeRef::Bool => "bool".into(),
        TypeRef::Io | TypeRef::Cap(_) => "kei_io".into(),
        TypeRef::Str => "kei_arr *".into(),
        TypeRef::Unit => "void".into(),
        TypeRef::Named(n) => format!("k_{n}"),
        TypeRef::Array(_) => "kei_arr *".into(),
        TypeRef::Chan(..) => "kei_chan *".into(),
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
            '\r' => o.push_str("\\r"),
            // other control bytes as octal escapes (a raw CR or NUL would break the C source)
            c if (c as u32) < 32 || c as u32 == 127 => o.push_str(&format!("\\{:03o}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// What a block owns and gives up when it ends or returns: a value to
/// release, or a task to wait for (and then release its result).
#[derive(Clone)]
enum Owned {
    Value(String, TypeRef),
    Task(String, TypeRef),
    /// a channel (its storage): the body stops receiving before the tasks
    /// are waited for, and it is freed after them
    Chan(String),
    /// a scope whose tasks without a handle are waited for when its body
    /// ends (roadmap C3)
    Started(String),
}

/// Does the body of scope `scope` start a task without a handle?
fn starts_in(stmts: &[Stmt], scope: &str) -> bool {
    stmts.iter().any(|s| match &s.kind {
        StmtKind::Expr(Expr { kind: ExprKind::Spawn(sc, _), .. }) => sc == scope,
        StmtKind::If { then_b, else_b, .. } => starts_in(then_b, scope) || starts_in(else_b, scope),
        StmtKind::While { body, .. } | StmtKind::Scope { body, .. } => starts_in(body, scope),
        StmtKind::Match { arms, .. } => arms.iter().any(|(_, b)| starts_in(b, scope)),
        StmtKind::Select { arms, after } => {
            arms.iter().any(|(_, b)| starts_in(b, scope)) || after.as_ref().is_some_and(|a| starts_in(&a.body, scope))
        }
        _ => false,
    })
}

/// The functions that `let t = s.spawn(...)` runs in these statements.
fn spawned_in<'a>(stmts: &'a [Stmt], out: &mut Vec<&'a str>) {
    for s in stmts {
        match &s.kind {
            StmtKind::Let { init: Expr { kind: ExprKind::Spawn(_, call), .. }, .. }
            | StmtKind::Expr(Expr { kind: ExprKind::Spawn(_, call), .. }) => {
                if let ExprKind::Call(g, _) = &call.kind {
                    out.push(g.as_str());
                }
            }
            StmtKind::If { then_b, else_b, .. } => {
                spawned_in(then_b, out);
                spawned_in(else_b, out);
            }
            StmtKind::While { body, .. } | StmtKind::Scope { body, .. } => spawned_in(body, out),
            StmtKind::Match { arms, .. } => arms.iter().for_each(|(_, b)| spawned_in(b, out)),
            StmtKind::Select { arms, after } => {
                arms.iter().for_each(|(_, b)| spawned_in(b, out));
                if let Some(a) = after {
                    spawned_in(&a.body, out);
                }
            }
            _ => {}
        }
    }
}

/// Do these statements make a channel?
fn chans_in(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|s| match &s.kind {
        StmtKind::Let { init: Expr { kind: ExprKind::Channel(..), .. }, .. } => true,
        StmtKind::If { then_b, else_b, .. } => chans_in(then_b) || chans_in(else_b),
        StmtKind::While { body, .. } | StmtKind::Scope { body, .. } => chans_in(body),
        StmtKind::Match { arms, .. } => arms.iter().any(|(_, b)| chans_in(b)),
        StmtKind::Select { .. } => true,
        _ => false,
    })
}

fn is_place(e: &Expr) -> bool {
    match &e.kind {
        // `t.await` reads the result kept in the task until its block ends
        ExprKind::Var(_) | ExprKind::Field(..) | ExprKind::Index(..) | ExprKind::Await(_, None) => true,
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
        let fns = crate::ast::index_by_name(&prog.fns, |f| f.name.as_str());
        let types = crate::ast::index_by_name(&prog.types, |t| t.name.as_str());
        let structs = crate::ast::index_by_name(&prog.structs, |s| s.name.as_str());
        let enums = crate::ast::index_by_name(&prog.enums, |e| e.name.as_str());
        let variants = crate::ast::index_variants(&prog.enums);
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
            scope_body: None,
            spawned_after: HashMap::new(),
            spawned_start: HashMap::new(),
            tasks: HashMap::new(),
            no_hoist: 0,
            in_pre: false,
            unique_vars: Vec::new(),
            taken_places: Vec::new(),
            prune_dead: false,
            simulate: false,
            chan_out: String::new(),
            chan_at: 0,
            chan_done: std::collections::HashSet::new(),
            trace: Vec::new(),
        }
    }

    pub fn set_prune_dead(&mut self, prune: bool) {
        self.prune_dead = prune;
    }

    pub fn set_simulate(&mut self, on: bool) {
        self.simulate = on;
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
            TypeRef::F64 => "f64".into(),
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
            TypeRef::F64 => "double".into(),
            TypeRef::Bool => "bool".into(),
            TypeRef::Io | TypeRef::Cap(_) => "kei_io".into(),
            TypeRef::Str => "kei_arr *".into(),
            TypeRef::Unit => "void".into(),
            TypeRef::Named(n) => format!("k_{n}"),
            TypeRef::Array(_) => "kei_arr *".into(),
            TypeRef::Chan(..) => "kei_chan *".into(),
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
        if self.no_hoist > 0
            || is_place(e)
            || !self.has_rc(&t)
            || matches!(e.kind, ExprKind::Var(_) | ExprKind::Inout(_) | ExprKind::Str(_))
        {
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

    fn emit_str_append(&mut self, ind: usize, place: &str, arg: &Expr, line: u32) {
        match &arg.kind {
            ExprKind::Str(s) => {
                if !s.is_empty() {
                    self.emit(ind, &format!("kei_str_append_bytes(&{place}, {}, {}, {line});", c_str(s), s.len()));
                }
            }
            ExprKind::Call(fname, cargs) if fname == "to_str" && cargs.len() == 1 => {
                let (v, _) = self.borrow(&cargs[0], false);
                self.emit(ind, &format!("kei_str_append_int(&{place}, {v}, {line});"));
            }
            ExprKind::Call(fname, cargs) if fname == "from_byte" && cargs.len() == 1 => {
                let (v, _) = self.borrow(&cargs[0], false);
                let bline = arg.span.line;
                self.emit(ind, &format!("kei_str_append_byte(&{place}, {v}, {bline});"));
            }
            _ => {
                let (v, _) = self.borrow(arg, false);
                self.emit(ind, &format!("kei_str_append(&{place}, {v}, {line});"));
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

    /// Is `let name = base.field` the start of an element assignment through
    /// a struct variable's array field (see `taken_places`)?
    fn takes_place(&self, name: &str, base: &Expr, field: &str) -> bool {
        let ExprKind::Var(x) = &base.kind else { return false };
        name.starts_with("__place") && !x.starts_with("__place") && matches!(self.base(&self.field_type(x, field)), TypeRef::Array(_))
    }

    /// The type of field `field` of struct variable `x` (Int if there is none).
    fn field_type(&self, x: &str, field: &str) -> TypeRef {
        match self.base(&self.lookup(x)) {
            TypeRef::Named(sn) => self.prog.find_struct(&sn).and_then(|s| s.fields.iter().find(|(k, _)| k == field)).map(|x| x.1.clone()),
            _ => None,
        }
        .unwrap_or(TypeRef::Int)
    }

    fn own_local(&mut self, name: &str, ty: &TypeRef) {
        if self.has_rc(ty) {
            if let Some(f) = self.owned_frames.last_mut() {
                f.push(Owned::Value(format!("v_{name}"), ty.clone()));
            }
        }
    }

    fn drop_list(&mut self, indent: usize, owned: &[Owned]) {
        for o in owned {
            if let Owned::Chan(c) = o {
                self.line(indent, &format!("kei_chan_body_done(&{c});"));
            }
        }
        for o in owned {
            match o {
                Owned::Chan(_) => {}
                Owned::Started(sc) => self.line(indent, &format!("kei_scope_join(&k_sc_{sc});")),
                Owned::Value(n, t) => {
                    if let Some(r) = self.release(n, t) {
                        self.line(indent, &r);
                    }
                }
                Owned::Task(n, t) => match self.release(&format!("{n}.r"), t) {
                    Some(r) => self.line(indent, &format!("if (kei_task_wait(&{n}.t)) {{ {r} }}")),
                    None => self.line(indent, &format!("kei_task_wait(&{n}.t);")),
                },
            }
        }
        for o in owned {
            if let Owned::Chan(c) = o {
                self.line(indent, &format!("kei_chan_free(&{c});"));
            }
        }
    }

    /// The value `code` of type `ty`, consumed, with every buffer it reaches
    /// owned by it alone (copied where shared), so that it can move to
    /// another thread (roadmap C1).
    fn unshare(&self, code: String, ty: &TypeRef) -> String {
        if !self.has_rc(ty) {
            return code;
        }
        match self.base(ty) {
            TypeRef::Str => format!("kei_unshare({code}, 0, 0)"),
            TypeRef::Array(e) => {
                let (se, ue) = if self.has_rc(&e) {
                    (format!("kse_{}", self.tid(&e)), format!("kdu_{}", self.tid(&e)))
                } else {
                    ("0".into(), "0".into())
                };
                format!("kei_unshare({code}, {se}, {ue})")
            }
            TypeRef::Named(n) => format!("kd_{n}({code})"),
            _ => code,
        }
    }

    /// `let t = s.spawn(g(args))`: the task's arguments move into its record
    /// and it joins the pool.
    fn spawn(&mut self, ind: usize, name: &str, scope: &str, call: &Expr) {
        let ExprKind::Call(g, args) = &call.kind else { return };
        let Some(&fd) = self.fns.get(g.as_str()) else { return };
        let mut fields = vec![format!(".t = {{ .run = k_tkrun_{g}, .scope = &k_sc_{scope} }}")];
        let mut joins = String::new();
        for (i, (a, p)) in args.iter().zip(&fd.params).enumerate() {
            let (v, _) = self.owned(a, false);
            if let TypeRef::Chan(end, _) = &p.ty {
                // the task holds an end of the channel until it returns
                let _ = write!(joins, "kei_chan_add({v}, {}); ", (*end == ChanEnd::Send) as u8);
            }
            fields.push(format!(".a{i} = {}", self.unshare(v, &p.ty)));
        }
        // a task with a channel end may block, so it gets a thread of its own
        // so does a task with a capability: its I/O may block (roadmap C3)
        let start = if fd.params.iter().any(|p| p.ty.is_chan() || matches!(p.ty, TypeRef::Io | TypeRef::Cap(_))) {
            "kei_task_spawn_own"
        } else {
            "kei_task_spawn"
        };
        let s = format!("k_tk_{g} v_{name} = {{ {} }}; {joins}{start}(&v_{name}.t);", fields.join(", "));
        self.emit(ind, &s);
        self.tasks.insert(name.to_string(), (g.clone(), fd.ret.clone()));
        if let Some(f) = self.owned_frames.last_mut() {
            f.push(Owned::Task(format!("v_{name}"), fd.ret.clone()));
        }
    }

    /// `s.spawn(f, x)` as a statement (roadmap C3): the task's record lives
    /// on the heap and is freed by the task's thread when it returns; the
    /// scope waits for every such task when its body ends.
    fn start(&mut self, ind: usize, scope: &str, call: &Expr) {
        let ExprKind::Call(g, args) = &call.kind else { return };
        let Some(&fd) = self.fns.get(g.as_str()) else { return };
        let p = self.fresh("k_st");
        let mut fields = vec![format!(".t = {{ .run = k_tkrun_{g}, .scope = &k_sc_{scope} }}")];
        let mut joins = String::new();
        for (i, (a, pm)) in args.iter().zip(&fd.params).enumerate() {
            let (v, _) = self.owned(a, false);
            if let TypeRef::Chan(end, _) = &pm.ty {
                let _ = write!(joins, "kei_chan_add({v}, {}); ", (*end == ChanEnd::Send) as u8);
            }
            fields.push(format!(".a{i} = {}", self.unshare(v, &pm.ty)));
        }
        let s = format!(
            "{{ k_tk_{g} *{p} = (k_tk_{g} *)kei_task_alloc(sizeof(k_tk_{g})); *{p} = (k_tk_{g}){{ {} }}; {joins}kei_task_start(&{p}->t); }}",
            fields.join(", ")
        );
        self.emit(ind, &s);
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
            ExprKind::Float(v) => (format!("({})", crate::ast::float_lit(*v)), TypeRef::F64),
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
                let (a, ta) = self.borrow(x, spec);
                if self.base(&ta) == TypeRef::F64 {
                    return (format!("(-{a})"), TypeRef::F64);
                }
                let c = if spec || self.mode == Mode::Trusted { format!("(-{a})") } else { format!("kei_ck_neg({a}, {line})") };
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
                if self.base(&tya) == TypeRef::F64 {
                    // IEEE 754 arithmetic; a result that is not finite fails the
                    // run-time check (ADR 0033)
                    let sym = match op {
                        BinOp::Add => "+",
                        BinOp::Sub => "-",
                        BinOp::Mul => "*",
                        BinOp::Div => "/",
                        BinOp::Lt => "<",
                        BinOp::Le => "<=",
                        BinOp::Gt => ">",
                        BinOp::Ge => ">=",
                        BinOp::Eq => "==",
                        _ => "!=",
                    };
                    let raw = format!("({ta} {sym} {tb})");
                    return match op {
                        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div => {
                            let c = if spec && self.in_pre {
                                format!("kei_sp_f({raw})")
                            } else if checked {
                                format!("kei_ck_f({raw}, {line})")
                            } else {
                                raw
                            };
                            (c, TypeRef::F64)
                        }
                        _ => (raw, TypeRef::Bool),
                    };
                }
                let c = match op {
                    BinOp::Add if spec && self.in_pre => format!("kei_sp_add({ta}, {tb})"),
                    BinOp::Sub if spec && self.in_pre => format!("kei_sp_sub({ta}, {tb})"),
                    BinOp::Mul if spec && self.in_pre => format!("kei_sp_mul({ta}, {tb})"),
                    BinOp::Add if checked => format!("kei_ck_add({ta}, {tb}, {line})"),
                    BinOp::Sub if checked => format!("kei_ck_sub({ta}, {tb}, {line})"),
                    BinOp::Mul if checked => format!("kei_ck_mul({ta}, {tb}, {line})"),
                    BinOp::Div if checked => format!("kei_ck_div({ta}, {tb}, {line})"),
                    BinOp::Mod if checked => format!("kei_ck_mod({ta}, {tb}, {line})"),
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
                    let c = if self.mode == Mode::Checked && spec {
                        // not inlined: see kei_at_spec in the runtime
                        format!("kei_str_at_spec({ta}, {ti}, {line})")
                    } else if self.mode == Mode::Checked {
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
                if checked && spec {
                    // not inlined: see kei_at_spec in the runtime
                    let ct = self.cty(&elem);
                    return (format!("(*({ct} *)kei_at_spec({ta}, {ti}, {line}))"), elem);
                }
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
                    TypeRef::Named(n) => Some(self.enums[n.as_str()]),
                    _ => None, // a match on Bool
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
            ExprKind::Await(t, opt) => {
                let rt = self.tasks.get(t).map(|x| x.1.clone()).unwrap_or(TypeRef::Int);
                match opt {
                    None => (format!("(kei_task_wait(&v_{t}.t), v_{t}.r)"), rt),
                    Some(o) => {
                        // Some(result) if the task ran, None if its scope cancelled it first
                        let (some, ts, tn) = self.option_tags(o);
                        let shared = self.share(format!("v_{t}.r"), &rt);
                        let c = format!(
                            "(kei_task_wait(&v_{t}.t) ? ((k_{o}){{ .tag = {ts}, .{some}__0 = {shared} }}) : ((k_{o}){{ .tag = {tn} }}))"
                        );
                        (c, TypeRef::Named(o.clone()))
                    }
                }
            }
            // only as the value of a `let` (compiler/check), emitted by `spawn`
            ExprKind::Spawn(..) => ("0".into(), TypeRef::Int),
            // only as the value of a `let` with its type, emitted by `stmt`
            ExprKind::Channel(..) => ("0".into(), TypeRef::Int),
            ExprKind::Send(c, v) => {
                let declared = match self.lookup(c) {
                    TypeRef::Chan(_, e) => *e,
                    _ => TypeRef::Int,
                };
                let elem = self.base(&declared);
                let (x, _) = self.owned(v, spec);
                let x = self.unshare(x, &elem);
                // checked code tests the value against the element type
                let x = match (self.mode == Mode::Checked).then(|| self.refinement_check(&declared)).flatten() {
                    Some(f) => format!("{}({x}, {line})", self.chan_check_fn(&f, &elem)),
                    None => x,
                };
                let h = self.chan_send_fn(&elem);
                (format!("{h}(v_{c}, {x})"), TypeRef::Bool)
            }
            ExprKind::Recv(c, o) => {
                let elem = match self.lookup(c) {
                    TypeRef::Chan(_, e) => self.base(&e),
                    _ => TypeRef::Int,
                };
                let h = self.chan_recv_fn(&elem, o);
                (format!("{h}(v_{c})"), TypeRef::Named(o.clone()))
            }
        }
    }

    /// Condition and bindings (name, type, C source) for a pattern over `m`.
    fn pattern(&self, en: Option<&EnumDecl>, pat: &Pattern, m: &str) -> (String, Vec<(String, TypeRef, String)>) {
        match pat {
            Pattern::Wildcard => ("1".into(), Vec::new()),
            Pattern::Variant { name, binds } => {
                let Some(en) = en else {
                    return (if name == "true" { m.to_string() } else { format!("!{m}") }, Vec::new());
                };
                let vi = en.variants.iter().position(|v| &v.name == name).unwrap();
                let v = &en.variants[vi];
                let bs =
                    binds.iter().zip(&v.fields).enumerate().map(|(i, (b, t))| (b.clone(), t.clone(), format!("{m}.{name}__{i}"))).collect();
                (format!("{m}.tag == {vi}"), bs)
            }
        }
    }

    /// Fixed-width integer builtins (ADR 0017, 0030). Values stay `int64_t`;
    /// the operations compute in `uint64_t` and wrap to the kind's stored range
    /// (`I32` and `U64` keep the two's-complement pattern), so nothing is
    /// undefined behaviour. Checked mode also checks operands and shift amounts.
    fn fixed_call(&mut self, op: &str, kind: &str, args: &[Expr], spec: bool, line: u32) -> (String, TypeRef) {
        let (w, lo, hi): (u32, i64, i64) = match kind {
            "Byte" => (8, 0, 255),
            "U16" => (16, 0, 65535),
            "U32" => (32, 0, 4294967295),
            "U64" => (64, i64::MIN, i64::MAX),
            _ => (32, -2147483648, 2147483647),
        };
        let checked = !spec && self.mode == Mode::Checked;
        let ty = TypeRef::Named(crate::names::c_ident(&format!("std/core.{kind}")));
        let shift = matches!(op, "shl" | "shr" | "rotl" | "rotr");
        let mut a: Vec<String> = Vec::new();
        for (i, x) in args.iter().enumerate() {
            let v = self.borrow(x, spec).0;
            // every int64_t is a U64 pattern: only its shift amounts are checked
            a.push(if !checked || op == "wrap" || (kind == "U64" && !shift) {
                v
            } else if shift && i == 1 {
                format!("kei_fx_shamt({v}, {w}, {line})")
            } else if shift && kind == "U64" {
                v
            } else {
                format!("kei_fx_arg({v}, {lo}, {hi}, {line})")
            });
        }
        let x = a[0].clone();
        let y = a.get(1).cloned().unwrap_or_default();
        let wrap = |v: String| match kind {
            "I32" => format!("kei_wrap_i32({v})"),
            "U64" => v,
            _ => format!("kei_wrap_u({v}, {w})"),
        };
        let c = match op {
            "wrap" => wrap(x),
            "wrapping_add" => wrap(format!("(int64_t)((uint64_t){x} + (uint64_t){y})")),
            "wrapping_sub" => wrap(format!("(int64_t)((uint64_t){x} - (uint64_t){y})")),
            "wrapping_mul" => wrap(format!("(int64_t)((uint64_t){x} * (uint64_t){y})")),
            "bit_and" => format!("({x} & {y})"),
            "bit_or" => format!("({x} | {y})"),
            "bit_xor" => format!("({x} ^ {y})"),
            "bit_not" => wrap(format!("(~{x})")),
            "shl" => wrap(format!("(int64_t)((uint64_t){x} << {y})")),
            "shr" => format!("(int64_t)((uint64_t){x} >> {y})"),
            "rotl" => format!("kei_rotl({x}, {y}, {w})"),
            _ => format!("kei_rotl({x}, ({w} - {y}) & {}, {w})", w - 1),
        };
        (c, ty)
    }

    /// The conversions between `U64` and `Int`/`U32`, and the unsigned
    /// comparisons (ADR 0030). The value is the bit pattern in an `int64_t`.
    fn u64_conv(&mut self, op: &str, args: &[Expr], spec: bool, line: u32) -> (String, TypeRef) {
        let checked = !spec && self.mode == Mode::Checked;
        let a: Vec<String> = args.iter().map(|x| self.borrow(x, spec).0).collect();
        let x = a[0].clone();
        let y = a.get(1).cloned().unwrap_or_default();
        let nonneg = |v: &str| if checked { format!("kei_fx_arg({v}, 0, INT64_MAX, {line})") } else { v.to_string() };
        let half = |v: &str| if checked { format!("kei_fx_arg({v}, 0, 4294967295, {line})") } else { v.to_string() };
        let u64t = TypeRef::Named(crate::names::c_ident("std/core.U64"));
        let u32t = TypeRef::Named(crate::names::c_ident("std/core.U32"));
        match op {
            "u64_from" => (nonneg(&x), u64t),
            "u64_to_int" => (nonneg(&x), TypeRef::Int),
            "u64_of" => (format!("(int64_t)(((uint64_t){} << 32) | (uint64_t){})", half(&x), half(&y)), u64t),
            "u64_hi" => (format!("(int64_t)((uint64_t){x} >> 32)"), u32t),
            "u64_lo" => (format!("({x} & INT64_C(4294967295))"), u32t),
            "u64_lt" => (format!("((uint64_t){x} < (uint64_t){y})"), TypeRef::Bool),
            _ => (format!("((uint64_t){x} <= (uint64_t){y})"), TypeRef::Bool),
        }
    }

    fn call(&mut self, e: &Expr, name: &str, args: &[Expr], spec: bool) -> (String, TypeRef) {
        let line = e.span.line;
        // names are C identifiers here: `rotr<U32>` arrives as `rotr_x3c_U32_x3e_`
        let decoded = name.strip_suffix("_x3e_").map(|r| format!("{}>", r.replacen("_x3c_", "<", 1)));
        if let Some((op, kind)) = crate::verify::fixed_builtin(decoded.as_deref().unwrap_or(name)) {
            let (op, kind) = (op.to_string(), kind.to_string());
            return self.fixed_call(&op, &kind, args, spec, line);
        }
        if crate::verify::is_u64_builtin(name) {
            return self.u64_conv(name, args, spec, line);
        }
        if name == "__hash_mix" {
            // a struct's or enum's hash takes one more part (L7b)
            let a = self.borrow(&args[0], spec).0;
            let h = self.borrow(&args[1], spec).0;
            return (format!("((int64_t)(((uint64_t)({a}) * 31u + (uint64_t)({h})) % 2147483647u))"), TypeRef::Int);
        }
        if crate::verify::prim_hash(name).is_some() {
            // a hash of a base type (L7b): any value in 0..2^31 that equal
            // values share. These are the hashes of std/intmap and
            // std/strmap (the string's polynomial wraps in 64 bits and is
            // reduced once), which spread keys that differ in their last
            // digits over neighboring slots.
            let x = self.borrow(&args[0], spec).0;
            let t = match name {
                "__hash_str" => format!(
                    "({{ kei_arr *k_hs = {x}; uint64_t k_h = 0; for (int64_t k_i = 0; k_i < k_hs->len; k_i++) k_h = k_h * 1000003u + k_hs->data[k_i] + 1u; (int64_t)(k_h % 2147483647u); }})"
                ),
                "__hash_bool" => format!("(({x}) ? INT64_C(1) : INT64_C(0))"),
                _ => format!("({{ int64_t k_m = ({x}) % INT64_C(2147483647); if (k_m < 0) k_m += INT64_C(2147483647); k_m * INT64_C(48271) % INT64_C(2147483647); }})"),
            };
            return (t, TypeRef::Int);
        }
        if crate::verify::show_builtin(name).is_some() {
            // `to_str` of a base type other than Int (L7b): `kei_show_str` ..
            let x = self.borrow(&args[0], spec).0;
            return (format!("kei_{}({x})", &name[2..]), TypeRef::Str);
        }
        if name == "__str_le" || name == "__str_lt" {
            // the bytewise order of strings (L7, ADR 0052)
            let x = self.borrow(&args[0], spec).0;
            let y = self.borrow(&args[1], spec).0;
            let last = if name == "__str_le" { "<=" } else { "<" };
            return (
                format!(
                    "({{ kei_arr *k_x = {x}, *k_y = {y}; int64_t k_n = k_x->len < k_y->len ? k_x->len : k_y->len; int k_c = k_n ? memcmp(k_x->data, k_y->data, (size_t)k_n) : 0; k_c < 0 || (k_c == 0 && k_x->len {last} k_y->len); }})"
                ),
                TypeRef::Bool,
            );
        }
        if crate::verify::is_f64_builtin(name) {
            let checked = !spec && self.mode == Mode::Checked;
            let x = self.borrow(&args[0], spec).0;
            return match name {
                "f64_from" => (format!("((double)({x}))"), TypeRef::F64),
                "f64_to_int" if checked => (format!("kei_f64_to_int({x}, {line})"), TypeRef::Int),
                "f64_to_int" => (format!("((int64_t)({x}))"), TypeRef::Int),
                "f64_floor" => (format!("__builtin_floor({x})"), TypeRef::F64),
                "f64_ceil" => (format!("__builtin_ceil({x})"), TypeRef::F64),
                "f64_sqrt" if checked => (format!("kei_f64_sqrt({x}, {line})"), TypeRef::F64),
                "f64_sqrt" => (format!("__builtin_sqrt({x})"), TypeRef::F64),
                _ => (format!("__builtin_fabs({x})"), TypeRef::F64),
            };
        }
        match name {
            // only compiled in checked-mode postconditions
            "old" => {
                let (_, t) = self.expr(&args[0], spec);
                if let ExprKind::Var(p) = &args[0].kind {
                    return (format!("kei_old_{p}"), t);
                }
            }
            "println" => {
                if let ExprKind::Str(s) = &args[1].kind {
                    return (format!("puts({})", c_str(s)), TypeRef::Unit);
                }
                let (v, t) = self.borrow(&args[1], spec);
                let f = match self.base(&t) {
                    TypeRef::F64 => "kei_println_f64",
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
                    "({{ int64_t {nn} = {n}; {ct} {vv} = {v}; kei_arr *{t} = {nn} == 0 ? KEI_EMPTY_ARR(sizeof({ct})) : kei_arr_alloc({nn}, sizeof({ct}), {line}); for (int64_t {i} = 0; {i} < {nn}; {i}++) (({ct} *){t}->data)[{i}] = {i} ? {shared} : {vv}; {drop}{t}; }})"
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
        // the body of a scope that starts tasks without a handle waits for
        // them first when it ends
        self.owned_frames.push(self.scope_body.take().map(|sc| vec![Owned::Started(sc)]).unwrap_or_default());
        // the scope body receives on a channel up to its last use of it
        // (roadmap C2): after that statement, sends fail once no receiving
        // task is left
        let ends: Vec<(usize, &str)> = chans_declared(stmts).into_iter().map(|c| (last_use(stmts, c), c)).collect();
        // ... and it may still start tasks that send on it up to the last
        // statement that passes it to a task: the channel cannot close
        // before (roadmap C3)
        for c in chans_declared(stmts) {
            let at = last_spawn(stmts, c);
            match stmts.get(at) {
                Some(s) if at > 0 || !declares(s, c) => close_points(s, c, &mut self.spawned_after, &mut self.spawned_start),
                _ => self.spawned_after.entry(stmts.as_ptr() as usize + at * std::mem::size_of::<Stmt>()).or_default().push(c.to_string()),
            }
        }
        if !stmts.is_empty() {
            for c in self.spawned_start.remove(&(stmts.as_ptr() as usize)).unwrap_or_default() {
                self.line(indent, &format!("kei_chan_body_spawned(&k_chs_{c});"));
            }
        }
        for (i, s) in stmts.iter().enumerate() {
            self.stmt(f, s, indent);
            for c in self.spawned_after.remove(&(s as *const Stmt as usize)).unwrap_or_default() {
                self.line(indent, &format!("kei_chan_body_spawned(&k_chs_{c});"));
            }
            for (_, c) in ends.iter().filter(|(u, _)| *u == i) {
                self.line(indent, &format!("kei_chan_body_done(&k_chs_{c});"));
            }
        }
        let frame = self.owned_frames.pop().unwrap();
        let returns = matches!(stmts.last(), Some(Stmt { kind: StmtKind::Return(_), .. }));
        if !returns {
            self.drop_list(indent, &frame);
        }
        self.vars.pop();
    }

    fn stmt(&mut self, f: &FnDecl, s: &Stmt, ind: usize) {
        let line = s.span.line;
        match &s.kind {
            StmtKind::Let { name, init: Expr { kind: ExprKind::Spawn(scope, call), .. }, .. } => {
                self.spawn(ind, name, scope, call);
            }
            StmtKind::Let { name, ty: Some(t @ TypeRef::Chan(_, elem)), init: Expr { kind: ExprKind::Channel(_, cap), .. }, .. } => {
                let (n, _) = self.borrow(cap, false);
                let elem = self.base(elem);
                let drop = self.chan_drop(&elem);
                let ec = self.cty(&elem);
                let st = format!("k_chs_{name}");
                if self.mode == Mode::Checked {
                    let k = self.fresh("k_cap");
                    self.emit(ind, &format!("int64_t {k} = {n};"));
                    self.check(ind, &format!("{k} >= 1"), "channel capacity is at least 1", line);
                    self.line(ind, &format!("kei_chan {st}; kei_chan_init(&{st}, {k}, sizeof({ec}), {drop});"));
                } else {
                    self.emit(ind, &format!("kei_chan {st}; kei_chan_init(&{st}, {n}, sizeof({ec}), {drop});"));
                }
                self.line(ind, &format!("kei_chan *v_{name} = &{st};"));
                self.vars.last_mut().unwrap().insert(name.clone(), t.clone());
                if let Some(f) = self.owned_frames.last_mut() {
                    f.push(Owned::Chan(st));
                }
            }
            StmtKind::Let { name, init: Expr { kind: ExprKind::Field(base, field), .. }, .. } if self.takes_place(name, base, field) => {
                let ExprKind::Var(x) = &base.kind else { unreachable!() };
                let t = self.field_type(x, field);
                self.emit(ind, &format!("{} v_{name} = v_{x}.{field};", self.cty(&t)));
                self.vars.last_mut().unwrap().insert(name.clone(), t);
                self.taken_places.push((name.clone(), x.clone(), field.clone()));
            }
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
                    let place = format!("v_{name}");
                    for arg in &args {
                        self.emit_str_append(ind, &place, arg, line);
                    }
                    self.type_checks(ind, &t, &place, &format!("`{name}` satisfies its type"), line);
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
                if !self.unique_vars.iter().any(|u| u == name) {
                    self.line(ind + 1, &format!("v_{name} = kei_unique(v_{name}, {se}, {line});"));
                }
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
                        self.emit_str_append(ind, &place, arg, line);
                    }
                }
                self.type_checks(ind, &ft, &place, &format!("field `{field}` satisfies its type"), line);
            }
            StmtKind::AssignField { name, field, value: Expr { kind: ExprKind::Var(place), .. } }
                if self.taken_places.iter().any(|(p, x, f)| p == place && x == name && f == field) =>
            {
                // the place gives the reference back
                self.taken_places.retain(|(p, _, _)| p != place);
                self.emit(ind, &format!("v_{name}.{field} = v_{place};"));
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
                    TypeRef::Named(n) => Some(self.enums[n.as_str()]),
                    _ => None, // a match on Bool
                };
                let m = self.fresh("k_m");
                let temps = self.declare_temps(ind);
                self.line(ind, &format!("{{ {} {m} = {ts};", self.cty(&ty)));
                self.release_list(ind + 1, &temps);
                // a fresh scrutinee is owned by the match and released after it (or on early return)
                let owns_scrutinee = !is_place(scrut) && self.has_rc(&ty);
                if owns_scrutinee {
                    self.owned_frames.push(vec![Owned::Value(m.clone(), ty.clone())]);
                }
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
                            frame.push(Owned::Value(format!("v_{b}"), t.clone()));
                        }
                    }
                    self.vars.push(sc);
                    self.owned_frames.push(frame);
                    self.stmts(f, body, ind + 2);
                    let frame = self.owned_frames.pop().unwrap();
                    if !matches!(body.last(), Some(Stmt { kind: StmtKind::Return(_), .. })) {
                        self.drop_list(ind + 2, &frame);
                    }
                    self.vars.pop();
                }
                self.line(ind + 1, "}");
                if owns_scrutinee {
                    self.owned_frames.pop();
                    if let Some(r) = self.release(&m, &ty) {
                        self.line(ind + 1, &r);
                    }
                }
                self.line(ind, "}");
            }
            StmtKind::While { cond, invariants, decreases, body } => {
                let mut cands: Vec<(String, u32)> = Vec::new();
                collect_assign_index_targets(body, &mut cands);
                let prev_unique = self.unique_vars.len();
                for (name, assign_line) in &cands {
                    if self.unique_vars.iter().any(|u| u == name) {
                        continue;
                    }
                    if !self.vars.iter().any(|s| s.contains_key(name)) {
                        continue;
                    }
                    let ty = self.lookup(name);
                    let elem = match self.base(&ty) {
                        TypeRef::Array(e) => *e,
                        _ => continue,
                    };
                    if expr_unique_safe(cond, name)
                        && invariants.iter().all(|inv| expr_unique_safe(inv, name))
                        && decreases.as_ref().is_none_or(|d| expr_unique_safe(d, name))
                        && stmts_unique_safe(body, name)
                    {
                        let se = if self.has_rc(&elem) { format!("kse_{}", self.tid(&elem)) } else { "0".into() };
                        self.line(ind, &format!("v_{name} = kei_unique(v_{name}, {se}, {assign_line});"));
                        self.unique_vars.push(name.clone());
                    }
                }
                self.line(ind, "for (;;) {");
                if self.trace.contains(&f.name) {
                    self.trace_loop(ind + 1, &f.name, s.span);
                }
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
                self.unique_vars.truncate(prev_unique);
            }
            StmtKind::Return(v) => {
                let all: Vec<Owned> = self.owned_frames.iter().flatten().cloned().collect();
                match v {
                    None => {
                        self.drop_list(ind, &all);
                        self.inout_writeback(f, ind);
                        self.line(ind, "return;");
                    }
                    Some(e) => {
                        let (x, t) = self.owned(e, false);
                        let r = self.fresh("k_ret");
                        let decl = format!("{} {r} = {x};", self.cty(&t));
                        self.emit(ind, &decl);
                        self.drop_list(ind, &all);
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
            StmtKind::Expr(Expr { kind: ExprKind::Spawn(scope, call), .. }) => self.start(ind, scope, call),
            StmtKind::Expr(e) => {
                let (x, _) = self.borrow(e, false);
                self.emit(ind, &format!("(void)({x});"));
            }
            StmtKind::Scope { name, body } => {
                self.line(ind, "{");
                self.line(ind + 1, &format!("kei_scope k_sc_{name} = {{0}};"));
                if starts_in(body, name) {
                    self.scope_body = Some(name.clone());
                }
                self.stmts(f, body, ind + 1);
                self.line(ind, "}");
            }
            StmtKind::Cancel(scope) => self.line(ind, &format!("kei_scope_cancel(&k_sc_{scope});")),
            StmtKind::Select { arms, after } => self.select(f, arms, after.as_ref(), ind, line),
            // erased before code generation (`erase_ghosts`)
            StmtKind::Reveal(_) => {}
        }
    }

    /// `select`: the values to send are made first (in order), then
    /// `kei_select` waits until an arm can go on and says which; values
    /// that were not sent are released before the arm runs.
    fn select(&mut self, f: &FnDecl, arms: &[(Stmt, Vec<Stmt>)], after: Option<&After>, ind: usize, line: u32) {
        let ks = self.fresh("k_sel");
        self.line(ind, "{");
        let mut slots = Vec::new(); // (channel, send?, C variable, element type)
        for (h, _) in arms {
            let op = match &h.kind {
                StmtKind::Let { init, .. } | StmtKind::Expr(init) => init,
                _ => continue,
            };
            let (c, value) = match &op.kind {
                ExprKind::Send(c, v) => (c, Some(v)),
                ExprKind::Recv(c, _) => (c, None),
                _ => continue,
            };
            let declared = match self.lookup(c) {
                TypeRef::Chan(_, e) => *e,
                _ => TypeRef::Int,
            };
            let elem = self.base(&declared);
            let ct = self.cty(&elem);
            let sv = self.fresh("k_sv");
            match value {
                Some(v) => {
                    let (x, _) = self.owned(v, false);
                    let x = self.unshare(x, &elem);
                    let x = match (self.mode == Mode::Checked).then(|| self.refinement_check(&declared)).flatten() {
                        Some(fc) => format!("{}({x}, {})", self.chan_check_fn(&fc, &elem), v.span.line),
                        None => x,
                    };
                    self.emit(ind + 1, &format!("{ct} {sv} = {x};"));
                }
                None => self.line(ind + 1, &format!("{ct} {sv};")),
            }
            slots.push((c.clone(), value.is_some(), sv, elem));
        }
        let ms = match after {
            Some(a) => {
                let (m, _) = self.borrow(&a.ms, false);
                let k = self.fresh("k_ms");
                self.emit(ind + 1, &format!("int64_t {k} = {m};"));
                if self.mode == Mode::Checked {
                    self.check(ind + 1, &format!("{k} >= 0"), "waiting time is not negative", line);
                }
                k
            }
            None => "-1".into(),
        };
        let init: Vec<String> = slots.iter().map(|(c, send, sv, _)| format!("{{ v_{c}, {}, &{sv}, 0 }}", *send as u8)).collect();
        self.line(ind + 1, &format!("kei_sel_arm {ks}[] = {{ {} }};", init.join(", ")));
        self.line(ind + 1, &format!("int {ks}_i = kei_select({ks}, {}, {ms});", slots.len()));
        for (i, (_, send, sv, elem)) in slots.iter().enumerate() {
            if *send {
                if let Some(r) = self.release(sv, elem) {
                    self.line(ind + 1, &format!("if ({ks}_i != {i} || !{ks}[{i}].ok) {{ {r} }}"));
                }
            }
        }
        for (i, (h, body)) in arms.iter().enumerate() {
            // without a time limit the last arm is the only one left
            let head = match (i, after.is_none() && i + 1 == arms.len()) {
                (0, true) => "if (1) {".to_string(),
                (_, true) => "else {".to_string(),
                (0, false) => format!("if ({ks}_i == 0) {{"),
                _ => format!("else if ({ks}_i == {i}) {{"),
            };
            self.line(ind + 1, &head);
            let mut sc = HashMap::new();
            let mut frame = Vec::new();
            if let StmtKind::Let { name, ty, init, .. } = &h.kind {
                let (_, send, sv, _) = &slots[i];
                let (t, v) = match &init.kind {
                    ExprKind::Recv(_, o) => {
                        let (some, ts, tn) = self.option_tags(o);
                        let t = ty.clone().unwrap_or(TypeRef::Named(o.clone()));
                        let ct = self.cty(&t);
                        (t, format!("{ks}[{i}].ok ? ({ct}){{ .tag = {ts}, .{some}__0 = {sv} }} : ({ct}){{ .tag = {tn} }}"))
                    }
                    _ => {
                        debug_assert!(*send);
                        (ty.clone().unwrap_or(TypeRef::Bool), format!("{ks}[{i}].ok"))
                    }
                };
                self.line(ind + 2, &format!("{} v_{name} = {v};", self.cty(&t)));
                self.type_checks(ind + 2, &t, &format!("v_{name}"), &format!("`{name}` satisfies its type"), h.span.line);
                if self.has_rc(&t) {
                    frame.push(Owned::Value(format!("v_{name}"), t.clone()));
                }
                sc.insert(name.clone(), t);
            } else if !slots[i].1 {
                // a value received by an arm that does not bind it
                let (_, _, sv, elem) = &slots[i];
                if let Some(r) = self.release(sv, elem) {
                    self.line(ind + 2, &format!("if ({ks}[{i}].ok) {{ {r} }}"));
                }
            }
            self.vars.push(sc);
            self.owned_frames.push(frame);
            self.stmts(f, body, ind + 2);
            let frame = self.owned_frames.pop().unwrap();
            if !matches!(body.last(), Some(Stmt { kind: StmtKind::Return(_), .. })) {
                self.drop_list(ind + 2, &frame);
            }
            self.vars.pop();
            self.line(ind + 1, "}");
        }
        if let Some(a) = after {
            self.line(ind + 1, "else {");
            self.vars.push(HashMap::new());
            self.owned_frames.push(Vec::new());
            self.stmts(f, &a.body, ind + 2);
            self.owned_frames.pop();
            self.vars.pop();
            self.line(ind + 1, "}");
        }
        self.line(ind, "}");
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
                    "static KEI_NOINLINE k_{n} ks_{n}(k_{n} v); static void kse_{n}(void *p); static KEI_NOINLINE void kr_{n}(k_{n} v); static void kre_{n}(void *p);"
                );
            }
        }
        for n in &ordered {
            if !self.rc_cache.get(n.as_str()).copied().unwrap_or(false) {
                continue;
            }
            let mut s = format!("static KEI_NOINLINE k_{n} ks_{n}(k_{n} v) {{ ");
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
            let _ = write!(s, "static KEI_NOINLINE void kr_{n}(k_{n} v) {{ ");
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

    /// `kd_T`: a value of type T consumed and returned owning every buffer it
    /// reaches alone, and `kdu_T` for elements in place (see `unshare`).
    fn unshare_decls(&mut self) {
        let ordered = ordered_types(self.prog);
        let rc: Vec<String> = ordered.into_iter().filter(|n| self.rc_cache.get(n.as_str()).copied().unwrap_or(false)).collect();
        for n in &rc {
            let _ = writeln!(self.out, "static k_{n} kd_{n}(k_{n} v); static void kdu_{n}(void *p);");
        }
        for n in &rc {
            let mut s = format!("static k_{n} kd_{n}(k_{n} v) {{ ");
            if let Some(&sd) = self.structs.get(n.as_str()) {
                for (f, ft) in &sd.fields {
                    if self.has_rc(ft) {
                        let _ = write!(s, "v.{f} = {}; ", self.unshare(format!("v.{f}"), ft));
                    }
                }
            } else if let Some(&ed) = self.enums.get(n.as_str()) {
                for (vi, v) in ed.variants.iter().enumerate() {
                    for (i, ft) in v.fields.iter().enumerate() {
                        if self.has_rc(ft) {
                            let fld = format!("v.{}__{i}", v.name);
                            let _ = write!(s, "if (v.tag == {vi}) {fld} = {}; ", self.unshare(fld.clone(), ft));
                        }
                    }
                }
            }
            s.push_str("return v; }\n");
            let _ = writeln!(s, "static void kdu_{n}(void *p) {{ *(k_{n} *)p = kd_{n}(*(k_{n} *)p); }}");
            self.out.push_str(&s);
        }
    }

    /// The function that releases a channel's element at a pointer (for the
    /// values left in it), or `0`.
    fn chan_drop(&mut self, elem: &TypeRef) -> String {
        let Some(r) = self.release("(*(T *)p)", elem) else { return "0".into() };
        let n = format!("kcd_{}", self.tid(elem));
        if self.chan_done.insert(n.clone()) {
            let r = r.replace("(T *)", &format!("({} *)", self.cty(elem)));
            let _ = writeln!(self.chan_out, "static void {n}(void *p) {{ {r} }}");
        }
        n
    }

    /// A value about to be sent, tested with the refinement check `f` of the
    /// channel's element type (checked code only).
    fn chan_check_fn(&mut self, f: &str, elem: &TypeRef) -> String {
        let n = format!("kcv_{f}");
        if self.chan_done.insert(n.clone()) {
            let ct = self.cty(elem);
            let _ = writeln!(
                self.chan_out,
                "static {ct} {n}({ct} v, int line) {{ if (!{f}(v)) kei_fail(\"sent value satisfies its type\", line); return v; }}"
            );
        }
        n
    }

    /// `c.send(v)` for values of `elem`: moves v into the channel, or
    /// releases it when no one can receive it.
    fn chan_send_fn(&mut self, elem: &TypeRef) -> String {
        let n = format!("kcs_{}", self.tid(elem));
        if self.chan_done.insert(n.clone()) {
            let rel = self.release("v", elem).unwrap_or_default();
            let _ = writeln!(
                self.chan_out,
                "static bool {n}(kei_chan *c, {} v) {{ if (kei_chan_send(c, &v)) return true; {rel} return false; }}",
                self.cty(elem)
            );
        }
        n
    }

    /// The `Some` variant of Option instance `o`, its tag and `None`'s tag
    /// (found by their shapes, not by their order).
    fn option_tags(&self, o: &str) -> (String, usize, usize) {
        let Some(en) = self.enums.get(o) else { return (String::new(), 0, 1) };
        let ts = en.variants.iter().position(|v| !v.fields.is_empty()).unwrap_or(0);
        let tn = en.variants.iter().position(|v| v.fields.is_empty()).unwrap_or(1);
        (en.variants[ts].name.clone(), ts, tn)
    }

    /// `c.recv()`: Some(the oldest value), or None once the channel is
    /// closed and empty (`o` is the Option instance).
    fn chan_recv_fn(&mut self, elem: &TypeRef, o: &str) -> String {
        let n = format!("kcr_{o}");
        if self.chan_done.insert(n.clone()) {
            let (some, ts, tn) = self.option_tags(o);
            let _ = writeln!(
                self.chan_out,
                "static k_{o} {n}(kei_chan *c) {{ {} v; if (kei_chan_recv(c, &v)) return (k_{o}){{ .tag = {ts}, .{some}__0 = v }}; return (k_{o}){{ .tag = {tn} }}; }}",
                self.cty(elem)
            );
        }
        n
    }

    /// The record of a task running `g` (its arguments and result) and the
    /// function the pool runs it with. When g returns a Result, an Err
    /// cancels the tasks of the scope that have not started.
    fn task_decl(&mut self, g: &str) {
        let Some(&fd) = self.fns.get(g) else { return };
        let mut s = String::from("typedef struct { kei_task t;");
        for (i, p) in fd.params.iter().enumerate() {
            let _ = write!(s, " {} a{i};", self.cty(&p.ty));
        }
        let unit = matches!(fd.ret, TypeRef::Unit);
        if unit {
            let _ = writeln!(s, " }} k_tk_{g};");
        } else {
            let _ = writeln!(s, " {} r; }} k_tk_{g};", self.cty(&fd.ret));
        }
        let args: Vec<String> = (0..fd.params.len()).map(|i| format!("x->a{i}")).collect();
        let set = if unit { "" } else { "x->r = " };
        let _ = write!(s, "static void k_tkrun_{g}(kei_task *tp) {{ k_tk_{g} *x = (k_tk_{g} *)tp; {set}k_{g}({}); ", args.join(", "));
        for (i, p) in fd.params.iter().enumerate() {
            if let TypeRef::Chan(end, _) = &p.ty {
                let _ = write!(s, "kei_chan_leave(x->a{i}, {}); ", (*end == ChanEnd::Send) as u8);
            }
            if let Some(r) = self.release(&format!("x->a{i}"), &p.ty) {
                let _ = write!(s, "{r} ");
            }
        }
        if let TypeRef::Named(rn) = self.base(&fd.ret) {
            if rn.starts_with(&crate::names::c_ident("std/core.Result<")) {
                let err = crate::names::c_ident("std/core.Err<");
                if let Some(vi) = self.enums.get(rn.as_str()).and_then(|en| en.variants.iter().position(|v| v.name.starts_with(&err))) {
                    let _ = write!(s, "if (x->r.tag == {vi}) kei_scope_cancel(tp->scope); ");
                }
            }
        }
        s.push_str("}\n");
        self.out.push_str(&s);
    }

    /// Functions reachable from `main` (and refinement predicates in Checked
    /// mode), matching `compiler/gen/gen.kei`.
    fn reachable_fns(&self) -> Option<std::collections::HashSet<&'a str>> {
        if !self.prune_dead || !self.fns.contains_key("main") {
            return None;
        }
        let checked = self.mode == Mode::Checked;
        let mut seen: std::collections::HashSet<&'a str> = std::collections::HashSet::new();
        let mut stack: Vec<&'a str> = Vec::new();
        let mark = |name: &str, seen: &mut std::collections::HashSet<&'a str>, stack: &mut Vec<&'a str>| {
            if let Some(&f) = self.fns.get(name) {
                if seen.insert(f.name.as_str()) {
                    stack.push(f.name.as_str());
                }
            }
        };
        fn walk_expr<'a>(
            e: &'a Expr,
            fns: &HashMap<&'a str, &'a FnDecl>,
            seen: &mut std::collections::HashSet<&'a str>,
            stack: &mut Vec<&'a str>,
        ) {
            match &e.kind {
                ExprKind::Unary(_, x)
                | ExprKind::Field(x, _)
                | ExprKind::Is(x, _)
                | ExprKind::Spawn(_, x)
                | ExprKind::Channel(_, x)
                | ExprKind::Send(_, x) => walk_expr(x, fns, seen, stack),
                ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => {
                    walk_expr(a, fns, seen, stack);
                    walk_expr(b, fns, seen, stack);
                }
                ExprKind::Call(name, args) => {
                    if let Some(&f) = fns.get(name.as_str()) {
                        if seen.insert(f.name.as_str()) {
                            stack.push(f.name.as_str());
                        }
                    }
                    for a in args {
                        walk_expr(a, fns, seen, stack);
                    }
                }
                ExprKind::Quant(_, _, lo, hi, body) => {
                    walk_expr(lo, fns, seen, stack);
                    walk_expr(hi, fns, seen, stack);
                    walk_expr(body, fns, seen, stack);
                }
                ExprKind::ArrayLit(es) => {
                    for x in es {
                        walk_expr(x, fns, seen, stack);
                    }
                }
                ExprKind::StructLit(_, fs) => {
                    for (_, x) in fs {
                        walk_expr(x, fns, seen, stack);
                    }
                }
                ExprKind::Match(scrut, arms) => {
                    walk_expr(scrut, fns, seen, stack);
                    for (_, body) in arms {
                        walk_expr(body, fns, seen, stack);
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
        fn walk_stmts<'a>(
            ss: &'a [Stmt],
            checked: bool,
            fns: &HashMap<&'a str, &'a FnDecl>,
            seen: &mut std::collections::HashSet<&'a str>,
            stack: &mut Vec<&'a str>,
        ) {
            for s in ss {
                match &s.kind {
                    StmtKind::Let { init: e, .. }
                    | StmtKind::Assign { value: e, .. }
                    | StmtKind::AssignField { value: e, .. }
                    | StmtKind::Expr(e) => walk_expr(e, fns, seen, stack),
                    StmtKind::AssignIndex { index, value, .. } => {
                        walk_expr(index, fns, seen, stack);
                        walk_expr(value, fns, seen, stack);
                    }
                    StmtKind::If { cond, then_b, else_b } => {
                        walk_expr(cond, fns, seen, stack);
                        walk_stmts(then_b, checked, fns, seen, stack);
                        walk_stmts(else_b, checked, fns, seen, stack);
                    }
                    StmtKind::While { cond, invariants, body, .. } => {
                        walk_expr(cond, fns, seen, stack);
                        if checked {
                            for inv in invariants {
                                walk_expr(inv, fns, seen, stack);
                            }
                        }
                        walk_stmts(body, checked, fns, seen, stack);
                    }
                    StmtKind::Match { scrut, arms } => {
                        walk_expr(scrut, fns, seen, stack);
                        for (_, body) in arms {
                            walk_stmts(body, checked, fns, seen, stack);
                        }
                    }
                    StmtKind::Return(Some(e)) => walk_expr(e, fns, seen, stack),
                    StmtKind::Scope { body, .. } => walk_stmts(body, checked, fns, seen, stack),
                    StmtKind::Select { arms, after } => {
                        for (h, body) in arms {
                            walk_stmts(std::slice::from_ref(h), checked, fns, seen, stack);
                            walk_stmts(body, checked, fns, seen, stack);
                        }
                        if let Some(a) = after {
                            walk_expr(&a.ms, fns, seen, stack);
                            walk_stmts(&a.body, checked, fns, seen, stack);
                        }
                    }
                    StmtKind::Return(None) | StmtKind::Cancel(_) | StmtKind::Reveal(_) => {}
                    StmtKind::Assert(e) => {
                        if checked {
                            walk_expr(e, fns, seen, stack);
                        }
                    }
                }
            }
        }

        mark("main", &mut seen, &mut stack);
        if checked {
            for t in &self.prog.types {
                walk_expr(&t.pred, &self.fns, &mut seen, &mut stack);
            }
        }
        while let Some(name) = stack.pop() {
            let Some(&f) = self.fns.get(name) else { continue };
            match f.kind {
                FnKind::Extern | FnKind::Lemma => {}
                FnKind::Spec => {
                    if let Some(eb) = f.expr_body() {
                        walk_expr(eb, &self.fns, &mut seen, &mut stack);
                    }
                }
                FnKind::Function | FnKind::Property | FnKind::Example => {
                    if checked && f.name != "main" {
                        for r in &f.requires {
                            walk_expr(r, &self.fns, &mut seen, &mut stack);
                        }
                        for en in &f.ensures {
                            walk_expr(en, &self.fns, &mut seen, &mut stack);
                        }
                    }
                    walk_stmts(&f.body, checked, &self.fns, &mut seen, &mut stack);
                }
            }
        }
        Some(seen)
    }

    /// Emit the program (without a C `main`).
    pub fn program(&mut self) {
        let reach = self.reachable_fns();
        let is_reach = |f: &FnDecl| reach.as_ref().is_none_or(|r| r.contains(f.name.as_str()));
        let (mut need_os, mut need_net, mut need_crypto, mut need_mlkem, mut need_mldsa) = (false, false, false, false, false);
        for f in &self.prog.fns {
            if f.kind == FnKind::Extern && is_reach(f) {
                let short = f.name.rsplit("_x2e_").next().unwrap_or(&f.name);
                match short {
                    "print" | "eprint" | "args" | "exit" => {}
                    "read_file" | "write_file" | "read_stdin" | "list_dir" | "real_path" | "run" | "env" => {
                        need_os = true;
                    }
                    c if c.starts_with("fs_") || c.starts_with("time_") || c.starts_with("rand_") => {
                        need_os = true;
                    }
                    c if c.starts_with("crypto_") => {
                        need_os = true;
                        need_crypto = true;
                        need_mlkem |= is_mlkem_extern(c);
                        need_mldsa |= is_mldsa_extern(c);
                    }
                    _ => {
                        need_os = true;
                        need_net = true;
                    }
                }
            }
        }
        // functions that run as tasks (roadmap C1): only programs with tasks
        // are built for threads, the rest compile exactly as before
        let mut spawned: Vec<&'a str> = Vec::new();
        for f in &self.prog.fns {
            if self.include_fn(f) && is_reach(f) {
                spawned_in(&f.body, &mut spawned);
            }
        }
        spawned.sort();
        spawned.dedup();
        // channels (roadmap C2) need the same runtime
        let chans = self
            .prog
            .fns
            .iter()
            .any(|f| self.include_fn(f) && is_reach(f) && (f.params.iter().any(|p| p.ty.is_chan()) || chans_in(&f.body)));
        let threads = !spawned.is_empty() || chans || self.simulate;
        if self.simulate {
            self.out.push_str("#define KEI_SIM 1\n");
        }
        if threads {
            self.out.push_str("#define KEI_THREADS 1\n");
        }
        self.out.push_str(RUNTIME);
        if threads {
            self.out.push_str(RUNTIME_THREADS);
        }
        if need_os {
            self.out.push_str(RUNTIME_OS);
        }
        if need_net {
            self.out.push_str(RUNTIME_NET);
        }
        if need_crypto {
            self.out.push_str(RUNTIME_CRYPTO);
        }
        if need_mlkem {
            self.out.push_str(RUNTIME_MLKEM);
        }
        if need_mldsa {
            self.out.push_str(RUNTIME_MLDSA);
        }
        self.out.push('\n');
        self.type_decls();
        if threads {
            self.unshare_decls();
        }
        for f in &self.prog.fns {
            if f.kind == FnKind::Extern && is_reach(f) {
                let s = self.extern_impl(f);
                self.out.push_str(&s);
            }
        }
        for f in &self.prog.fns {
            if self.include_fn(f) && is_reach(f) {
                let _ = writeln!(self.out, "static {} k_{}({});", self.cty(&f.ret), f.name, self.params_c(f));
            }
        }
        for g in &spawned {
            self.task_decl(g);
        }
        if !self.trace.is_empty() {
            // the printers come with the harness (see `harness_types`)
            self.out.push_str(
                "static void kp_int_(int64_t v); static void kp_bool_(bool v); static void kp_str_(kei_arr *v);\n\
                 static void kp_arr_int_(kei_arr *v); static void kp_arr_bool_(kei_arr *v); static void kp_arr_str_(kei_arr *v);\n",
            );
        }
        // refinement predicates, after the prototypes because they may call
        // functions (only checked code tests them; in trusted code they
        // could name spec functions, which are not emitted)
        let types: &[_] = if self.mode == Mode::Checked { &self.prog.types } else { &[] };
        for t in types {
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
        // channel helpers go here, after the types, tasks and refinement
        // predicates they use
        self.chan_at = self.out.len();
        self.out.push('\n');
        for f in &self.prog.fns {
            if self.include_fn(f) && is_reach(f) {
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
            self.in_pre = true;
            for r in &f.requires {
                conds.push(self.expr(r, true).0);
            }
            self.in_pre = false;
            self.no_hoist -= 1;
            self.vars.pop();
            let body = if conds.is_empty() { "true".to_string() } else { conds.join(" && ") };
            // a precondition is mathematical: when its arithmetic leaves
            // `int64_t` (`at + 64 <= len(xs)` with a huge `at`), it does not hold
            let s = format!(
                "static bool k_{}__pre({}) {{ kei_spec_ovf = 0; bool ok = {body}; return ok && !kei_spec_ovf; }}\n",
                f.name,
                self.pre_params_c(f)
            );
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
                let o = format!("kei_old_{}", p.name);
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
            // any other extern calls the runtime function `kei_x_<name>` with the
            // non-capability arguments (std/net is implemented this way)
            other => {
                let args: Vec<String> = f.params.iter().filter(|p| !p.ty.is_cap()).map(|p| format!("v_{}", p.name)).collect();
                let call = format!("kei_x_{other}({})", args.join(", "));
                if f.ret == TypeRef::Unit {
                    format!("{{ {call}; }}")
                } else {
                    format!("{{ return {call}; }}")
                }
            }
        };
        // externs without an `Io` parameter (pure ones, such as std/crypto's)
        // have nothing to mark unused
        let unused: String = f.params.iter().filter(|p| p.ty.is_cap()).map(|p| format!("(void)v_{}; ", p.name)).collect();
        format!("{head} {{ {unused}{body} }}\n")
    }

    pub fn c_main(&mut self) {
        let has_io = self.prog.find_fn("main").map(|m| !m.params.is_empty()).unwrap_or(false);
        let call = if has_io { "kei_io io = {0}; k_main(io);" } else { "k_main();" };
        if self.simulate {
            let s = format!(
                "static void kei_sim_main(kei_task *t) {{ (void)t; {call} exit(0); }}\nint main(int argc, char **argv) {{ kei_argc = argc; kei_argv = argv; kei_sim_run(kei_sim_main); return 0; }}\n"
            );
            self.out.push_str(&s);
            return;
        }
        let s = format!("int main(int argc, char **argv) {{ kei_argc = argc; kei_argv = argv; {call} return 0; }}\n");
        self.out.push_str(&s);
    }

    /// Print the variables in scope that hold integers, booleans, strings or
    /// arrays of them, as one JSON line: a state at the head of this loop.
    fn trace_loop(&mut self, ind: usize, fname: &str, span: Span) {
        let mut vars: Vec<(String, &'static str)> = Vec::new();
        for scope in &self.vars {
            for (n, t) in scope {
                let p = match self.base(t) {
                    TypeRef::Int => "int",
                    TypeRef::Bool => "bool",
                    TypeRef::Str => "str",
                    TypeRef::Array(e) => match self.base(&e) {
                        TypeRef::Int => "arr_int",
                        TypeRef::Bool => "arr_bool",
                        TypeRef::Str => "arr_str",
                        _ => continue,
                    },
                    _ => continue,
                };
                if n != "result" && n != "self" {
                    vars.push((n.clone(), p));
                }
            }
        }
        vars.sort();
        // at most 2000 states per loop, and no array or string longer than
        // 64 (a state without it is still useful): the output stays small
        let mut c = format!(
            "{{ static long kr_n; if (kei_testing && kr_n < 2000) {{ kr_n++; printf(\"{{\\\"loop_trace\\\":\\\"{}\\\",\\\"line\\\":{},\\\"col\\\":{},\\\"vars\\\":{{\\\"_\\\":0\");",
            crate::names::c_ident(fname),
            span.line,
            span.col
        );
        for (n, p) in &vars {
            let print = format!("printf(\",\\\"{n}\\\":\"); kp_{p}_(v_{n});");
            if matches!(*p, "int" | "bool") {
                let _ = write!(c, " {print}");
            } else {
                let _ = write!(c, " if (v_{n}->len <= 64) {{ {print} }}");
            }
        }
        c.push_str(" printf(\"}}\\n\"); } }");
        self.line(ind, &c);
    }

    pub fn finish(self) -> String {
        let mut out = self.out;
        if !self.chan_out.is_empty() {
            out.insert_str(self.chan_at, &self.chan_out);
        }
        out
    }
}

/// The program without its proofs (roadmap V5): `lemma fn`s, the calls to
/// them and `reveal` statements exist only for the prover.
pub fn erase_ghosts(prog: &Program) -> Program {
    let lemmas: std::collections::HashSet<&str> = prog.fns.iter().filter(|f| f.kind == FnKind::Lemma).map(|f| f.name.as_str()).collect();
    fn erase(ss: &[Stmt], lemmas: &std::collections::HashSet<&str>) -> Vec<Stmt> {
        let mut out = Vec::with_capacity(ss.len());
        for s in ss {
            let kind = match &s.kind {
                StmtKind::Reveal(_) => continue,
                StmtKind::Expr(Expr { kind: ExprKind::Call(n, _), .. }) if lemmas.contains(n.as_str()) => continue,
                StmtKind::If { cond, then_b, else_b } => {
                    StmtKind::If { cond: cond.clone(), then_b: erase(then_b, lemmas), else_b: erase(else_b, lemmas) }
                }
                StmtKind::While { cond, invariants, decreases, body } => StmtKind::While {
                    cond: cond.clone(),
                    invariants: invariants.clone(),
                    decreases: decreases.clone(),
                    body: erase(body, lemmas),
                },
                StmtKind::Match { scrut, arms } => {
                    StmtKind::Match { scrut: scrut.clone(), arms: arms.iter().map(|(p, b)| (p.clone(), erase(b, lemmas))).collect() }
                }
                StmtKind::Scope { name, body } => StmtKind::Scope { name: name.clone(), body: erase(body, lemmas) },
                StmtKind::Select { arms, after } => StmtKind::Select {
                    arms: arms.iter().map(|(h, b)| (h.clone(), erase(b, lemmas))).collect(),
                    after: after.as_ref().map(|a| After { clock: a.clock.clone(), ms: a.ms.clone(), body: erase(&a.body, lemmas) }),
                },
                k => k.clone(),
            };
            out.push(Stmt { kind, span: s.span });
        }
        out
    }
    let mut p = prog.clone();
    p.fns.retain(|f| f.kind != FnKind::Lemma);
    for f in p.fns.iter_mut() {
        f.body = erase(&f.body, &lemmas);
    }
    p
}

/// The suffix of the test wrapper of an `extern fn` (roadmap V9).
pub const EXTERN_TEST: &str = "@extern";

/// Whether a function is the test wrapper of an extern (in the Kei program
/// or in its C-named copy). Decided by what it is, not by its name alone: a
/// function whose body only calls a testable extern with its own
/// parameters, so even a user function that happened to look like one
/// would be just as harmless to run.
pub fn is_extern_test(prog: &Program, f: &FnDecl) -> bool {
    let Some(base) = f.name.strip_suffix(EXTERN_TEST).or_else(|| f.name.strip_suffix("_x40_extern")) else { return false };
    let Some(e) = prog.fns.iter().find(|e| e.name == base && extern_testable(e)) else { return false };
    let call = match f.body.as_slice() {
        [Stmt { kind: StmtKind::Return(Some(c)) | StmtKind::Expr(c), .. }] => c,
        _ => return false,
    };
    let ExprKind::Call(callee, args) = &call.kind else { return false };
    f.kind == FnKind::Function
        && callee == &e.name
        && f.params.len() == e.params.len()
        && f.params.iter().zip(&e.params).all(|(a, b)| a.name == b.name && a.ty == b.ty && !a.inout)
        && args.len() == f.params.len()
        && args.iter().zip(&f.params).all(|(a, p)| matches!(&a.kind, ExprKind::Var(v) if *v == p.name))
}

/// Whether property-based testing can call this `extern fn`: no channel or
/// `inout` parameter, and no capability beyond `Rand` and `Clock`, so a call
/// has no effect outside the process.
pub fn extern_testable(f: &FnDecl) -> bool {
    extern_untestable(f).is_none()
}

/// Why property-based testing does not call this `extern fn`, if it does not.
pub fn extern_untestable(f: &FnDecl) -> Option<&'static str> {
    let caps: Vec<&TypeRef> = f.params.iter().map(|p| &p.ty).filter(|t| t.is_cap()).collect();
    if f.kind != FnKind::Extern {
        return Some("not an extern");
    }
    if f.params.iter().any(|p| p.ty.is_chan() || p.inout) {
        return Some("takes a channel end or an inout argument");
    }
    // reading randomness or the clock changes nothing outside the process
    if !caps.iter().all(|t| matches!(t, TypeRef::Cap(c) if crate::ast::cap_members(c).all(|m| m == "Rand" || m == "Clock"))) {
        return Some("takes a capability that acts outside the process (files, network, console, processes)");
    }
    // an extern of the clock that returns nothing waits: it only takes time
    if !caps.is_empty() && f.ret == TypeRef::Unit {
        return Some("only waits and returns nothing to check");
    }
    None
}

/// The program with a test wrapper `NAME@extern` for every testable `extern
/// fn`, imported ones included (roadmap V9): same parameters and contract,
/// and a body that calls the C implementation, so the harness generates
/// inputs that satisfy `requires` and checks `ensures` on what the trusted
/// code returns. Only the test harness uses it; nothing proves the wrappers.
pub fn with_extern_tests(prog: &Program) -> Program {
    let mut p = prog.clone();
    for f in prog.fns.iter().filter(|f| extern_testable(f)) {
        let span = f.span;
        let call = Expr {
            kind: ExprKind::Call(f.name.clone(), f.params.iter().map(|q| Expr { kind: ExprKind::Var(q.name.clone()), span }).collect()),
            span,
        };
        let body = if f.ret == TypeRef::Unit {
            vec![Stmt { kind: StmtKind::Expr(call), span }]
        } else {
            vec![Stmt { kind: StmtKind::Return(Some(call)), span }]
        };
        p.fns.push(FnDecl { name: format!("{}{EXTERN_TEST}", f.name), kind: FnKind::Function, body, public: false, ..f.clone() });
    }
    p
}

/// Functions eligible for property-based testing: no capabilities.
pub fn testable(prog: &Program) -> Vec<&FnDecl> {
    prog.fns
        .iter()
        .filter(|f| f.name != "main" && !matches!(f.kind, FnKind::Spec | FnKind::Extern | FnKind::Lemma))
        // Imported packages are tested in their own module, not by importers;
        // the wrappers of their externs are tested everywhere (they are the
        // evidence for the trusted base of this program).
        .filter(|f| is_extern_test(prog, f) || (!f.name.contains('.') && !f.name.contains("_x2e_")))
        // initial states are checked by the protocol explorer and by
        // stateful testing of actors
        .filter(|f| !prog.protocols.iter().any(|p| p.init == f.name) && !prog.actors.iter().any(|a| a.init == f.name))
        .filter(|f| is_extern_test(prog, f) || f.params.iter().all(|p| !p.ty.is_cap() && !p.ty.is_chan() && !p.inout))
        .collect()
}

/// Generators, printers and shrinkers for every value type.
pub fn harness_types(prog: &Program) -> String {
    let mut types: Vec<TypeRef> = vec![TypeRef::Int, TypeRef::Bool, TypeRef::Str, TypeRef::F64];
    types.extend(prog.types.iter().map(|t| TypeRef::Named(t.name.clone())));
    for n in ordered_types(prog) {
        types.push(TypeRef::Named(n));
    }
    let mut elems = types.clone();
    elems.retain(|t| !matches!(t, TypeRef::Named(n) if prog.find_type(n).is_some()));
    // recursive types (roadmap L3): generators past this depth pick the
    // variant with the fewest fields and empty arrays, so values stay finite
    let mut o = String::from("static int kr_depth;\n#define KR_MAX_DEPTH 6\n");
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
    o.push_str(HARNESS_SCALARS);
    // aliases: rejection sampling over the base generator
    for t in &prog.types {
        let base = prog.base(&t.base);
        let bid = tid(prog, &base);
        let ct = cty(prog, &base);
        let n = &t.name;
        // a box of a recursive type: always exactly one element
        if let (true, TypeRef::Array(e)) = (n.contains("__box"), &base) {
            let (eid, ect, es) = (tid(prog, e), cty(prog, e), alias_suffix(prog, e));
            let _ = write!(
                o,
                "static {ct} kg_{bid}_{n}(void) {{ kei_arr *a = kei_arr_alloc(1, sizeof({ect}), 0); (({ect} *)a->data)[0] = kg_{eid}_{es}(); return a; }}\n\
                 static void kp_{bid}_{n}({ct} v) {{ kp_{eid}_{es}((({ect} *)v->data)[0]); }}\n\
                 static int ks_{bid}_{n}({ct} v, int k, {ct} *out) {{ (void)v; (void)k; (void)out; return 0; }}\n"
            );
            continue;
        }
        // arrays of this refinement: elements from its generator; shrinking
        // only drops elements, so every element keeps satisfying the type
        if scalar_alias(prog, n) {
            let _ = write!(
                o,
                "static {ct} kg_{bid}_{n}(void);\n\
                 static kei_arr *kg_arr_{bid}_arr_{n}(void) {{ uint64_t c = kr_next() % 10; int64_t len = c == 0 || kr_depth > KR_MAX_DEPTH ? 0 : (c < 8 ? (int64_t)(kr_next() % 6) : (int64_t)(kr_next() % 24)); \
                 kei_arr *a = kei_arr_alloc(len, sizeof({ct}), 0); for (int64_t i = 0; i < len; i++) (({ct} *)a->data)[i] = kg_{bid}_{n}(); return a; }}\n\
                 static void kp_arr_{bid}_arr_{n}(kei_arr *a) {{ kp_arr_{bid}_(a); }}\n\
                 static int ks_arr_{bid}_arr_{n}(kei_arr *a, int k, kei_arr **out) {{ return k < a->len ? ks_arr_{bid}_(a, k, out) : 0; }}\n"
            );
        }
        // fixed-width integers (ADR 0017): the whole range, edges included
        let fixed = [("Byte", 0i64, 255i64), ("U16", 0, 65535), ("U32", 0, 4294967295), ("I32", -2147483648, 2147483647)]
            .into_iter()
            .find(|(k, _, _)| *n == crate::names::c_ident(&format!("std/core.{k}")));
        if let Some((_, lo, hi)) = fixed {
            let _ = write!(
                o,
                "static int64_t kg_{bid}_{n}(void) {{ static const int64_t e[] = {{ {lo}, {lo} + 1, {hi} - 1, {hi}, 0, 1 }}; uint64_t c = kr_next() % 4; \
                 if (c == 0) return e[kr_next() % 6]; if (c == 1) {{ int64_t x = (int64_t)(kr_next() % 21) - 10; if (x >= {lo}) return x; }} \
                 return {lo} + (int64_t)(kr_next() % (uint64_t)({hi} - {lo} + 1)); }}\n\
                 static void kp_{bid}_{n}(int64_t v) {{ kp_{bid}_(v); }}\n\
                 static int ks_{bid}_{n}(int64_t v, int k, int64_t *out) {{ return ks_{bid}_(v, k, out); }}\n"
            );
            continue;
        }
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
            let mut g = format!("static {ct} kg_{n}_(void) {{ {ct} v; memset(&v, 0, sizeof v); kr_depth++; ");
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
            g.push_str("kr_depth--; return v; }\n");
            p.push_str("printf(\"}\"); }\n");
            o.push_str(&g);
            o.push_str(&p);
        } else if let Some(ed) = prog.find_enum(&n) {
            let leaf = ed.variants.iter().enumerate().min_by_key(|(_, v)| v.fields.len()).map(|(i, _)| i).unwrap_or(0);
            let mut g = format!(
                "static {ct} kg_{n}_(void) {{ {ct} v; memset(&v, 0, sizeof v); kr_depth++; switch (kr_depth > KR_MAX_DEPTH ? {leaf} : kr_next() % {}) {{ ",
                ed.variants.len()
            );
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
            g.push_str("} kr_depth--; return v; }\n");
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
    uint64_t c = kr_next() % 10; int64_t n = c == 0 || kr_depth > KR_MAX_DEPTH ? 0 : (c < 8 ? (int64_t)(kr_next() % 6) : (int64_t)(kr_next() % 24));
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

/// The generators, printers and shrinkers of Int, Bool, F64 and Str.
const HARNESS_SCALARS: &str = r#"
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
/* F64 (ADR 0033): finite values only, with the edges of the format */
static double kg_f64_(void) {
    static const double e[] = { 0.0, -0.0, 1.0, -1.0, 0.5, 0.1, 2.0, 1.7976931348623157e308, -1.7976931348623157e308,
        2.2250738585072014e-308, 4.9406564584124654e-324, -4.9406564584124654e-324, 9007199254740992.0, 1e16, 3.0 };
    uint64_t c = kr_next() % 4;
    if (c == 0) return e[kr_next() % (sizeof e / sizeof e[0])];
    if (c == 1) return (double)((int64_t)(kr_next() % 2001) - 1000) / (double)(1 + kr_next() % 16);
    for (;;) {
        uint64_t b = kr_next(); double v; memcpy(&v, &b, sizeof v);
        if (__builtin_isfinite(v)) return v;
    }
}
static void kp_f64_(double v) { char b[48]; kei_fmt_f64(b, v); printf("%s", b); }
static int ks_f64_(double v, int k, double *out) {
    double c[3] = { 0.0, __builtin_trunc(v), v / 2 }; int n = 0;
    for (int i = 0; i < 3; i++) {
        if (c[i] == v || !__builtin_isfinite(c[i]) || __builtin_fabs(c[i]) > __builtin_fabs(v)) continue;
        if (n++ == k) { *out = c[i]; return 1; }
    }
    return 0;
}
static kei_arr *kg_str_(void) {
    static const char pool[] = "aZ0 _-+*/=<>(){}[]\"\\\n\tx9";
    uint64_t c = kr_next() % 10; int64_t n = c == 0 ? 0 : (int64_t)(kr_next() % (c < 8 ? 6 : 24));
    kei_arr *a = kei_arr_alloc(n, 1, 0);
    for (int64_t i = 0; i < n; i++) a->data[i] = (kr_next() % 8 == 0) ? (unsigned char)(kr_next() % 256) : (unsigned char)pool[kr_next() % (sizeof pool - 1)];
    return a;
}
/* a string of exactly n random bytes, for a parameter whose `requires` fixes
   its length (a key, a nonce) */
static kei_arr *kg_str_len(int64_t n) {
    kei_arr *a = kei_arr_alloc(n, 1, 0);
    for (int64_t i = 0; i < n; i++) a->data[i] = (unsigned char)(kr_next() % 256);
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
"#;

/// Generators are keyed by base type id plus the alias name (empty if none).
fn alias_suffix(prog: &Program, t: &TypeRef) -> String {
    match t {
        TypeRef::Named(n) if prog.find_type(n).is_some() => n.clone(),
        // an array of a refinement of a scalar: its elements come from the
        // refinement's generator (see `harness_types`)
        TypeRef::Array(e) => match &**e {
            TypeRef::Named(n) if scalar_alias(prog, n) => format!("arr_{n}"),
            _ => String::new(),
        },
        _ => String::new(),
    }
}

fn scalar_alias(prog: &Program, n: &str) -> bool {
    prog.find_type(n).is_some()
        && !n.contains("__box")
        && matches!(prog.base(&TypeRef::Named(n.to_string())), TypeRef::Int | TypeRef::Bool | TypeRef::Str)
}

/// The random generator, timeouts and helpers that the test harness (and
/// the protocol explorer, which prints values with the harness printers)
/// start with.
pub const HARNESS_PRELUDE: &str = r#"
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
/* A test case that runs longer than KR_CASE_SECONDS stops the harness: the
   alarm handler reports {"status":"timeout"} for the current function with
   write() and exits with 124, and `kei` runs the harness again without the
   functions already reported (e.g. a `decreases fuel` loop given a random
   fuel of 2^62 can never hang `kei test`). The handler does not longjmp: the
   case may have been interrupted inside malloc or stdio. POSIX only. */
#define KR_CASE_SECONDS 2
static const char *kr_cur_fn = "";
/* outputs mode (roadmap X9): a row is open between its input and its result */
static int kr_out_open = 0;
static uint64_t kr_cur_tests = 0, kr_cur_discarded = 0;
#if defined(__unix__) || defined(__APPLE__)
#include <signal.h>
#include <unistd.h>
static void kr_put(char *b, int *n, const char *s) { while (*s && *n < 480) b[(*n)++] = *s++; }
static void kr_put_u(char *b, int *n, uint64_t v) { char t[24]; int k = 0; do { t[k++] = (char)('0' + v % 10); v /= 10; } while (v); while (k && *n < 480) b[(*n)++] = t[--k]; }
static void kr_on_alarm(int sig) {
    (void)sig;
    if (kr_out_open) { ssize_t w = write(1, ",\"timeout\":true}\n", 17); (void)w; _exit(124); }
    char b[512]; int n = 0;
    kr_put(b, &n, "{\"fn\":\""); kr_put(b, &n, kr_cur_fn); kr_put(b, &n, "\",\"status\":\"timeout\",\"tests\":");
    kr_put_u(b, &n, kr_cur_tests); kr_put(b, &n, ",\"discarded\":"); kr_put_u(b, &n, kr_cur_discarded);
    kr_put(b, &n, ",\"seconds\":"); kr_put_u(b, &n, KR_CASE_SECONDS); kr_put(b, &n, "}\n");
    ssize_t w = write(1, b, (size_t)n); (void)w;
    _exit(124);
}
static void kr_arm(void) {
    static int installed = 0;
    if (!installed) { struct sigaction sa; memset(&sa, 0, sizeof sa); sa.sa_handler = kr_on_alarm; sigemptyset(&sa.sa_mask); sigaction(SIGALRM, &sa, 0); installed = 1; }
    alarm(KR_CASE_SECONDS);
}
static void kr_disarm(void) { alarm(0); }
#else
static void kr_arm(void) { }
static void kr_disarm(void) { }
#endif
static int kr_skipped(int argc, char **argv, const char *fn) { for (int i = 1; i < argc; i++) if (strcmp(argv[i], fn) == 0) return 1; return 0; }
/* `--outputs NAME...` (roadmap X9): the named functions print what they
   return for each input instead of being tested */
static int kr_outputs(int argc, char **argv) { return argc > 1 && strcmp(argv[1], "--outputs") == 0; }
"#;

/// Generate a test-harness `main` that runs property-based tests.
/// `Str` parameters whose length a `requires` conjunct fixes (`len(key) ==
/// 32`): random strings almost never have it, so the harness generates
/// strings of that length instead of discarding nearly every case.
fn fixed_lengths(prog: &Program, f: &FnDecl) -> Vec<(String, i64)> {
    fn conjuncts<'a>(e: &'a Expr, out: &mut Vec<&'a Expr>) {
        match &e.kind {
            ExprKind::Binary(BinOp::And, a, b) => {
                conjuncts(a, out);
                conjuncts(b, out);
            }
            _ => out.push(e),
        }
    }
    let mut cs = Vec::new();
    for r in &f.requires {
        conjuncts(r, &mut cs);
    }
    let mut out = Vec::new();
    for c in cs {
        let ExprKind::Binary(BinOp::Eq, a, b) = &c.kind else { continue };
        for (l, k) in [(a, b), (b, a)] {
            if let (ExprKind::Call(n, args), ExprKind::Int(k)) = (&l.kind, &k.kind) {
                if let (true, [Expr { kind: ExprKind::Var(v), .. }]) = (n == "len", args.as_slice()) {
                    let is_str = f.params.iter().any(|p| p.name == *v && prog.base(&p.ty) == TypeRef::Str);
                    if is_str && (0..=1 << 20).contains(k) && !out.iter().any(|(n, _)| n == v) {
                        out.push((v.clone(), *k));
                    }
                }
            }
        }
    }
    out
}

/// String lengths that the contracts of an extern's package compare with
/// `len(..)` (`len(key) == 32`, `len(result) == 1120`), and a few lengths
/// past a hash block.
fn length_hints(prog: &Program, f: &FnDecl) -> Vec<i64> {
    fn walk(e: &Expr, out: &mut Vec<i64>) {
        match &e.kind {
            ExprKind::Binary(op, a, b) => {
                if matches!(op, BinOp::Eq | BinOp::Le | BinOp::Lt | BinOp::Ge | BinOp::Gt) {
                    for (l, k) in [(a, b), (b, a)] {
                        if let (ExprKind::Call(n, _), ExprKind::Int(k)) = (&l.kind, &k.kind) {
                            if n == "len" && (1..=1 << 16).contains(k) && !out.contains(k) {
                                out.push(*k);
                            }
                        }
                    }
                }
                walk(a, out);
                walk(b, out);
            }
            ExprKind::Unary(_, a) => walk(a, out),
            _ => {}
        }
    }
    let pkg = |n: &str| n.rfind("_x2e_").or_else(|| n.rfind('.')).map(|i| n[..i].to_string());
    let Some(own) = pkg(&f.name) else { return vec![200, 1000] };
    let mut out = Vec::new();
    for g in prog.fns.iter().filter(|g| pkg(&g.name).as_deref() == Some(own.as_str())) {
        for e in g.requires.iter().chain(&g.ensures) {
            walk(e, &mut out);
        }
    }
    for k in [200, 1000] {
        if !out.contains(&k) {
            out.push(k);
        }
    }
    out.sort_unstable();
    out
}

pub fn harness(prog: &Program, seeds: &HashMap<String, Vec<Vec<i64>>>, iterations: u64, seed: u64) -> String {
    let mut o = String::from(HARNESS_PRELUDE);
    o.push_str(&harness_types(prog));
    let fns = testable(prog);
    for f in &fns {
        let name = &f.name;
        let fields: String = if f.params.is_empty() {
            " char _d;".into()
        } else {
            f.params.iter().map(|p| format!(" {} v_{};", cty(prog, &p.ty), p.name)).collect()
        };
        let _ = writeln!(o, "typedef struct {{{fields} }} ka_{name};");
        let args: Vec<String> = f.params.iter().map(|p| format!("a->v_{}", p.name)).collect();
        let args = args.join(", ");
        let fixed = fixed_lengths(prog, f);
        // the test of an extern also tries the string lengths its package's
        // contracts name (keys, nonces, ciphertexts), which random lengths
        // would never reach, so the checks behind them run too
        let hints = if is_extern_test(prog, f) { length_hints(prog, f) } else { Vec::new() };
        // a capability (only an extern's test wrapper has one) is a token
        // with no value: zero, and nothing to print or shrink
        let gen: String = f
            .params
            .iter()
            .filter(|p| !p.ty.is_cap())
            .map(|p| match fixed.iter().find(|(n, _)| *n == p.name) {
                Some((_, k)) => format!("a.v_{} = kg_str_len({k}); ", p.name),
                None if !hints.is_empty() && prog.base(&p.ty) == TypeRef::Str => format!(
                    "{{ static const int64_t h[] = {{ {} }}; a.v_{} = kr_next() % 2 ? kg_str_len(h[kr_next() % {}]) : kg_str_(); }} ",
                    hints.iter().map(|k| k.to_string()).collect::<Vec<_>>().join(", "),
                    p.name,
                    hints.len()
                ),
                None => format!("a.v_{} = kg_{}_{}(); ", p.name, tid(prog, &p.ty), alias_suffix(prog, &p.ty)),
            })
            .collect();
        let print: String = f
            .params
            .iter()
            .filter(|p| !p.ty.is_cap())
            .enumerate()
            .map(|(i, p)| {
                format!(
                    "{}printf(\"\\\"{}\\\":\"); kp_{}_{}(a->v_{}); ",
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
            .filter(|p| !p.ty.is_cap())
            .map(|p| {
                format!(
                    "    for (int k = 0; k < 4096; k++) {{ ka_{name} c = *a; if (!ks_{}_{}(a->v_{p}, k, &c.v_{p})) break; if (krun_{name}(&c) == 1) {{ *a = c; return 1; }} }}\n",
                    tid(prog, &p.ty),
                    alias_suffix(prog, &p.ty),
                    p = p.name
                )
            })
            .collect();
        // what the function returns, printed (`--outputs`)
        let (keep, show) = if prog.base(&f.ret) == TypeRef::Unit {
            ("(void)".to_string(), "printf(\"null\");".to_string())
        } else {
            (format!("{} r = ", cty(prog, &f.ret)), format!("kp_{}_{}(r);", tid(prog, &f.ret), alias_suffix(prog, &f.ret)))
        };
        let _ = write!(
            o,
            r#"static ka_{name} kgen_{name}(void) {{ ka_{name} a; memset(&a, 0, sizeof a); {gen}return a; }}
static int krun_{name}(const ka_{name} *a) {{
    (void)a;
    if (setjmp(kei_jb)) {{ kei_testing = 0; kr_disarm(); return 1; }}
    kr_arm();
    if (!k_{name}__pre({args})) {{ kr_disarm(); return 2; }}
    kei_testing = 1;
    (void)k_{name}({args});
    kei_testing = 0;
    kr_disarm();
    return 0;
}}
static void kprint_{name}(const ka_{name} *a) {{ (void)a; printf("{{"); {print}printf("}}"); }}
static int kout_{name}(const ka_{name} *a, uint64_t it) {{
    (void)a;
    if (setjmp(kei_jb)) {{ kei_testing = 0; kr_disarm(); kr_out_open = 0; printf(",\"fail\":"); kr_json_str(kei_fail_msg); printf("}}\n"); return 1; }}
    kr_arm();
    if (!k_{name}__pre({args})) {{ kr_disarm(); printf("{{\"fn\":\"{name}\",\"i\":%llu,\"discard\":true}}\n", (unsigned long long)it); return 2; }}
    kr_disarm();
    printf("{{\"fn\":\"{name}\",\"i\":%llu,\"input\":", (unsigned long long)it); kprint_{name}(a);
    fflush(stdout);
    kr_out_open = 1;
    kr_arm();
    kei_testing = 1;
    {keep}k_{name}({args});
    kei_testing = 0;
    kr_disarm();
    kr_out_open = 0;
    printf(",\"out\":"); {show} printf("}}\n");
    return 0;
}}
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
                        if prog.base(&p.ty) == TypeRef::F64 {
                            // the seed holds the bits of the value
                            format!(".v_{} = {}", p.name, crate::ast::float_lit(f64::from_bits(*v as u64)))
                        } else if prog.base(&p.ty) == TypeRef::Bool {
                            format!(".v_{} = ({lit} != 0)", p.name)
                        } else {
                            format!(".v_{} = {lit}", p.name)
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
    let _ = write!(o, "int main(int argc, char **argv) {{\n    setvbuf(stdout, NULL, _IOLBF, 0);\n    const uint64_t iterations = {iterations}ULL;\n    int failures = 0;\n");
    // `--outputs NAME...`: the seeds and then the random inputs of each
    // named function, one line each with what it returned (roadmap X9)
    o.push_str("    if (kr_outputs(argc, argv)) {\n");
    for f in &fns {
        let name = &f.name;
        let iters = if f.params.is_empty() { 1 } else { iterations };
        let _ = write!(
            o,
            r#"        if (kr_skipped(argc, argv, "{name}")) {{
            kr_state = {seed}ULL ^ 0x9E3779B97F4A7C15ULL;
            kr_cur_fn = "{name}";
            for (uint64_t it = 0, ran = 0; ran < {iters}ULL && it < {iters}ULL * 20; it++) {{
                ka_{name} a = it < (uint64_t)knseeds_{name} ? kseeds_{name}[it] : kgen_{name}();
                if (kout_{name}(&a, it) != 2) ran++;
            }}
        }}
"#
        );
    }
    o.push_str("        return 0;\n    }\n");
    for f in &fns {
        let name = &f.name;
        // a function without parameters (an `example`, say) behaves the same every run
        let iters = if f.params.is_empty() { 1 } else { iterations };
        let _ = write!(
            o,
            r#"    {{
        const uint64_t kiters = {iters}ULL;
        kr_state = {seed}ULL ^ 0x9E3779B97F4A7C15ULL;
        uint64_t tests = 0, discarded = 0; int failed = kr_skipped(argc, argv, "{name}");
        kr_cur_fn = "{name}";
        /* KEI_REPLAY: first run each seed once on its own and report it
           (`kei verify` replays counterexamples this way, roadmap X2) */
        if (getenv("KEI_REPLAY") && !failed) {{
            for (int k = 0; k < knseeds_{name}; k++) {{
                ka_{name} a = kseeds_{name}[k];
                int r = krun_{name}(&a);
                printf("{{\"fn\":\"{name}\",\"replay\":%d,\"status\":\"%s\",\"line\":%d,\"message\":", k, r == 1 ? "fail" : r == 2 ? "discard" : "pass", r == 1 ? kei_fail_line : 0);
                kr_json_str(r == 1 ? kei_fail_msg : ""); printf("}}\n");
            }}
        }}
        for (uint64_t it = 0; !failed && tests < kiters && discarded < kiters * 20; it++) {{
            ka_{name} a = it < (uint64_t)knseeds_{name} ? kseeds_{name}[it] : kgen_{name}();
            kr_cur_tests = tests; kr_cur_discarded = discarded;
            int r = krun_{name}(&a);
            if (r == 2) {{ discarded++; continue; }}
            tests++;
            if (r == 1) {{
                const char *msg = kei_fail_msg; int line = kei_fail_line;
                for (int step = 0; step < 2000 && kshrink_{name}(&a); step++) {{ }}
                krun_{name}(&a);
                if (kei_fail_msg) {{ msg = kei_fail_msg; line = kei_fail_line; }}
                printf("{{\"fn\":\"{name}\",\"status\":\"fail\",\"tests\":%llu,\"discarded\":%llu,\"seed_index\":%lld,\"line\":%d,\"message\":", (unsigned long long)tests, (unsigned long long)discarded, it < (uint64_t)knseeds_{name} ? (long long)it : -1LL, line);
                kr_json_str(msg); printf(",\"input\":"); kprint_{name}(&a); printf("}}\n");
                failed = 1; failures++; break;
            }}
        }}
        if (!failed) {{
            const char *st = tests >= kiters ? "pass" : (tests >= 100 || tests * 2 >= kiters) ? "weak" : "gave_up";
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

/// The channels that these statements declare.
fn chans_declared(stmts: &[Stmt]) -> Vec<&str> {
    stmts
        .iter()
        .filter_map(|s| match &s.kind {
            StmtKind::Let { name, init: Expr { kind: ExprKind::Channel(..), .. }, .. } => Some(name.as_str()),
            _ => None,
        })
        .collect()
}

fn declares(s: &Stmt, name: &str) -> bool {
    matches!(&s.kind, StmtKind::Let { name: n, .. } if n == name)
}

/// The index of the last statement that names the variable declared in
/// these statements (names are never shadowed): its declaration if no
/// statement uses it.
fn last_use(stmts: &[Stmt], name: &str) -> usize {
    let decl = stmts.iter().position(|s| declares(s, name)).unwrap_or(0);
    stmts.iter().rposition(|s| !declares(s, name) && stmt_names(s, name)).filter(|&u| u > decl).unwrap_or(decl)
}

/// Where the scope body has passed the channel `name` to its last task, for
/// `s`, the last statement of its block that does (roadmap C3): right after
/// it, or, when it branches (and does not loop), in each branch after that
/// branch's last such statement (at its start if it has none). Inside a
/// loop a later round may start another task, so the point is after the
/// loop. Marking a point more than once is harmless: the runtime counts the
/// body once.
fn close_points(s: &Stmt, name: &str, after: &mut HashMap<usize, Vec<String>>, start: &mut HashMap<usize, Vec<String>>) {
    let mut block = |b: &[Stmt]| match b.iter().rposition(|x| stmt_spawns_with(x, name)) {
        Some(j) => close_points(&b[j], name, after, start),
        None if !b.is_empty() => start.entry(b.as_ptr() as usize).or_default().push(name.to_string()),
        None => {}
    };
    match &s.kind {
        StmtKind::If { then_b, else_b, .. } => {
            block(then_b);
            block(else_b);
        }
        StmtKind::Match { arms, .. } => arms.iter().for_each(|(_, b)| block(b)),
        StmtKind::Select { arms, after: af } => {
            arms.iter().for_each(|(_, b)| block(b));
            if let Some(a) = af {
                block(&a.body);
            }
        }
        StmtKind::Scope { body, .. } => block(body),
        _ => {}
    }
    // also right after the statement itself: covers empty branches
    after.entry(s as *const Stmt as usize).or_default().push(name.to_string());
}

/// The index of the last statement that passes the channel declared in
/// these statements to a task: its declaration if none does.
fn last_spawn(stmts: &[Stmt], name: &str) -> usize {
    let decl = stmts.iter().position(|s| declares(s, name)).unwrap_or(0);
    stmts.iter().rposition(|s| !declares(s, name) && stmt_spawns_with(s, name)).filter(|&u| u > decl).unwrap_or(decl)
}

fn stmt_spawns_with(s: &Stmt, name: &str) -> bool {
    let b = |xs: &[Stmt]| xs.iter().any(|s| stmt_spawns_with(s, name));
    let sp = |e: &Expr| matches!(&e.kind, ExprKind::Spawn(_, call) if expr_names(call, name));
    match &s.kind {
        StmtKind::Let { init, .. } | StmtKind::Expr(init) => sp(init),
        StmtKind::If { then_b, else_b, .. } => b(then_b) || b(else_b),
        StmtKind::While { body, .. } | StmtKind::Scope { body, .. } => b(body),
        StmtKind::Match { arms, .. } => arms.iter().any(|(_, x)| b(x)),
        StmtKind::Select { arms, after } => arms.iter().any(|(_, x)| b(x)) || after.as_ref().is_some_and(|a| b(&a.body)),
        _ => false,
    }
}

fn stmt_names(s: &Stmt, name: &str) -> bool {
    let e = |x: &Expr| expr_names(x, name);
    let b = |xs: &[Stmt]| xs.iter().any(|s| stmt_names(s, name));
    match &s.kind {
        StmtKind::Let { init, .. } => e(init),
        StmtKind::Assign { value, .. } | StmtKind::AssignField { value, .. } => e(value),
        StmtKind::AssignIndex { index, value, .. } => e(index) || e(value),
        StmtKind::If { cond, then_b, else_b } => e(cond) || b(then_b) || b(else_b),
        StmtKind::While { cond, body, .. } => e(cond) || b(body),
        StmtKind::Match { scrut, arms } => e(scrut) || arms.iter().any(|(_, x)| b(x)),
        StmtKind::Return(Some(x)) | StmtKind::Expr(x) | StmtKind::Assert(x) => e(x),
        StmtKind::Scope { body, .. } => b(body),
        StmtKind::Select { arms, after } => {
            arms.iter().any(|(h, x)| stmt_names(h, name) || b(x)) || after.as_ref().is_some_and(|a| e(&a.clock) || e(&a.ms) || b(&a.body))
        }
        StmtKind::Return(None) | StmtKind::Cancel(_) | StmtKind::Reveal(_) => false,
    }
}

fn expr_names(e: &Expr, name: &str) -> bool {
    let r = |x: &Expr| expr_names(x, name);
    match &e.kind {
        ExprKind::Var(v) | ExprKind::Inout(v) | ExprKind::Recv(v, _) | ExprKind::Await(v, _) => v == name,
        ExprKind::Send(c, x) => c == name || r(x),
        ExprKind::Unary(_, x) | ExprKind::Field(x, _) | ExprKind::Is(x, _) | ExprKind::Spawn(_, x) | ExprKind::Channel(_, x) => r(x),
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => r(a) || r(b),
        ExprKind::Quant(_, _, a, b, c) => r(a) || r(b) || r(c),
        ExprKind::ArrayLit(xs) | ExprKind::Call(_, xs) => xs.iter().any(r),
        ExprKind::StructLit(_, fs) => fs.iter().any(|(_, x)| r(x)),
        ExprKind::Match(s, arms) => r(s) || arms.iter().any(|(_, x)| r(x)),
        ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) | ExprKind::Str(_) => false,
    }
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

fn collect_assign_index_targets(stmts: &[Stmt], out: &mut Vec<(String, u32)>) {
    for s in stmts {
        match &s.kind {
            StmtKind::AssignIndex { name, .. } => {
                if !out.iter().any(|(n, _)| n == name) {
                    out.push((name.clone(), s.span.line));
                }
            }
            StmtKind::If { then_b, else_b, .. } => {
                collect_assign_index_targets(then_b, out);
                collect_assign_index_targets(else_b, out);
            }
            StmtKind::Match { arms, .. } => {
                for (_, body) in arms {
                    collect_assign_index_targets(body, out);
                }
            }
            StmtKind::While { body, .. } => collect_assign_index_targets(body, out),
            StmtKind::Select { arms, after } => {
                for (_, body) in arms {
                    collect_assign_index_targets(body, out);
                }
                if let Some(a) = after {
                    collect_assign_index_targets(&a.body, out);
                }
            }
            _ => {}
        }
    }
}

fn pat_binds(p: &Pattern, name: &str) -> bool {
    match p {
        Pattern::Wildcard => false,
        Pattern::Variant { binds, .. } => binds.iter().any(|b| b == name),
    }
}

fn expr_unique_safe(e: &Expr, name: &str) -> bool {
    let ok = |x: &Expr| expr_unique_safe(x, name);
    match &e.kind {
        ExprKind::Call(f, xs) if f == "len" && xs.len() == 1 && matches!(&xs[0].kind, ExprKind::Var(v) if v == name) => true,
        ExprKind::Index(a, b) if matches!(&a.kind, ExprKind::Var(v) if v == name) => ok(b),
        ExprKind::Var(v) | ExprKind::Inout(v) => v != name,
        ExprKind::Unary(_, x)
        | ExprKind::Field(x, _)
        | ExprKind::Is(x, _)
        | ExprKind::Spawn(_, x)
        | ExprKind::Channel(_, x)
        | ExprKind::Send(_, x) => ok(x),
        ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) => ok(a) && ok(b),
        ExprKind::Quant(_, v, a, b, c) => v != name && ok(a) && ok(b) && ok(c),
        ExprKind::ArrayLit(xs) | ExprKind::Call(_, xs) => xs.iter().all(ok),
        ExprKind::StructLit(_, fs) => fs.iter().all(|(_, x)| ok(x)),
        ExprKind::Match(s, arms) => ok(s) && arms.iter().all(|(p, x)| !pat_binds(p, name) && ok(x)),
        _ => true,
    }
}

fn stmts_unique_safe(stmts: &[Stmt], name: &str) -> bool {
    for s in stmts {
        let ok = match &s.kind {
            StmtKind::Let { name: n, init, .. } => n != name && expr_unique_safe(init, name),
            StmtKind::Assign { name: n, value } | StmtKind::AssignField { name: n, value, .. } => {
                n != name && expr_unique_safe(value, name)
            }
            StmtKind::AssignIndex { index, value, .. } => expr_unique_safe(index, name) && expr_unique_safe(value, name),
            StmtKind::If { cond, then_b, else_b } => {
                expr_unique_safe(cond, name) && stmts_unique_safe(then_b, name) && stmts_unique_safe(else_b, name)
            }
            StmtKind::Match { scrut, arms } => {
                expr_unique_safe(scrut, name) && arms.iter().all(|(p, body)| !pat_binds(p, name) && stmts_unique_safe(body, name))
            }
            StmtKind::While { cond, invariants, decreases, body } => {
                expr_unique_safe(cond, name)
                    && invariants.iter().all(|inv| expr_unique_safe(inv, name))
                    && decreases.as_ref().is_none_or(|d| expr_unique_safe(d, name))
                    && stmts_unique_safe(body, name)
            }
            StmtKind::Return(v) => v.as_ref().is_none_or(|x| expr_unique_safe(x, name)),
            StmtKind::Assert(e) | StmtKind::Expr(e) => expr_unique_safe(e, name),
            StmtKind::Scope { name: n, body } => n != name && stmts_unique_safe(body, name),
            StmtKind::Select { arms, after } => {
                arms.iter().all(|(h, body)| stmts_unique_safe(std::slice::from_ref(h), name) && stmts_unique_safe(body, name))
                    && after.as_ref().is_none_or(|a| expr_unique_safe(&a.ms, name) && stmts_unique_safe(&a.body, name))
            }
            StmtKind::Cancel(_) | StmtKind::Reveal(_) => true,
        };
        if !ok {
            return false;
        }
    }
    true
}
