#if defined(__linux__) && !defined(_GNU_SOURCE)
#define _GNU_SOURCE /* accept4 */
#endif
#include <stdint.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <setjmp.h>
#include <errno.h>

/* A program is one C file with everything in it static. But the C compiler
   uses one core for a file, so a large program is compiled in KEI_PARTS parts
   side by side, each from this same file with its own number KEI_PART, and
   linked. The long functions of the program come in chunks, KEI_CHUNK(c),
   and each chunk is in one part; everything else is in every part that needs
   it. Chunk 0 has what there must be only one of: `main`, the C libraries,
   and the variables of the runtime. KEI_SHARED is for what one part defines
   and the others use. (With zig, each chunk is instead a file with only what
   it uses: compiler/gen/parts.kei.)
   The C libraries (std/crypto's) are the same in every program that calls
   them. For a compiler that keeps what it made (zig), each is a file of its
   own with this runtime (KEI_LIBRARY), and the program only declares what it
   calls of them (KEI_APART). */
#define KEI_HIDDEN __attribute__((visibility("hidden")))
#if defined(KEI_PARTS)
#define KEI_CHUNK(c) ((c) % KEI_PARTS == KEI_PART)
#define KEI_SHARED KEI_HIDDEN
#elif defined(KEI_LIBRARY)
#define KEI_CHUNK(c) 0
#define KEI_SHARED KEI_HIDDEN
#else
#define KEI_CHUNK(c) 1
#define KEI_SHARED static
#endif
/* KEI_ONE is for what the parts and the libraries have one of together:
   chunk 0 defines it. Every variable of the runtime that is written to is
   one of those, KEI_STATE(variable, initial value). A program that is linked
   with another one keeps its own (KEI_OWN: `kei test --erased`). KEI_ONE_ASM
   says the same of a symbol that is defined in assembly. */
#if (defined(KEI_PARTS) || defined(KEI_LIBRARY) || defined(KEI_APART)) && !defined(KEI_OWN)
#define KEI_ONE KEI_HIDDEN
#define KEI_ONE_ASM(symbol) ".globl " symbol "\n"
#else
#define KEI_ONE static
#define KEI_ONE_ASM(symbol) ""
#endif
#if KEI_CHUNK(0)
#define KEI_STATE(variable, ...) KEI_ONE variable = __VA_ARGS__
#else
#define KEI_STATE(variable, ...) extern KEI_ONE variable
#endif
/* KEI_LINKED is for the functions of a C library that a program calls,
   `kei_x_*`. In the program's own file they are static: the C compiler drops
   those that are not called, and with them most of the library. */
#ifdef KEI_LIBRARY
#define KEI_LINKED KEI_HIDDEN
#else
#define KEI_LINKED static
#endif

typedef struct { int _unused; } kei_io;
KEI_STATE(int kei_argc, 0);
KEI_STATE(char **kei_argv, 0);

KEI_STATE(jmp_buf kei_jb, {0});
KEI_STATE(int kei_testing, 0);
KEI_STATE(const char *kei_fail_msg, 0);
KEI_STATE(int kei_fail_line, 0);
KEI_STATE(bool kei_fail_lost, false); /* the check that failed needs a value that a specification could not compute */

#if defined(__GNUC__) || defined(__clang__)
#define KEI_NOINLINE __attribute__((noinline))
#define KEI_COLD __attribute__((noinline, cold)) /* rarely called: made small, not fast */
#define KEI_LIKELY(x) __builtin_expect(!!(x), 1)
#define KEI_UNLIKELY(x) __builtin_expect(!!(x), 0)
#else
#define KEI_NOINLINE
#define KEI_COLD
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

/* Tasks that may wait run as light tasks (runtime/threads.c) where there is
   a switch between their stacks. */
#if defined(KEI_THREADS) && !defined(_WIN32) && (defined(__x86_64__) || defined(__aarch64__)) && !defined(KEI_NO_FIBERS)
#define KEI_FIBERS 1
#endif
/* What each thread has of its own when tasks run on several (`scope`):
       KEI_EACH(kei_box *kei_my_boxes[N], kei_my_boxes, {0});
       #define kei_boxes KEI_MY_ARRAY(kei_my_boxes)
   A light task that has waited can go on in another thread (ADR 0224), in
   the middle of a function. The C compiler does not know that, and may keep
   the address of a _Thread_local variable, which is then that of the thread
   before. So KEI_MY leaves the thread pointer to the processor (x86-64),
   reads it again once KEI_MOVED() has run (AArch64), or asks a function whose
   result the compiler cannot keep. */
#ifndef KEI_THREADS
#define KEI_EACH(declaration, name, ...) KEI_STATE(declaration, __VA_ARGS__)
#define KEI_MY(name) name
#elif !defined(KEI_FIBERS)
#define KEI_EACH(declaration, name, ...) KEI_STATE(_Thread_local declaration, __VA_ARGS__)
#define KEI_MY(name) name
#elif defined(__ELF__)
#define KEI_EACH(declaration, name, ...) KEI_STATE(_Thread_local __attribute__((used)) declaration, __VA_ARGS__)
#if defined(__x86_64__)
/* its place is a constant, and the processor adds the thread pointer */
#define KEI_THREAD_OFFSET(name) ({ uintptr_t kl_my; __asm__("movq $" #name "@tpoff, %0" : "=r"(kl_my)); kl_my; })
#define KEI_MY(name) (*(__typeof__(name) __seg_fs *)KEI_THREAD_OFFSET(name))
#define KEI_MY_ARRAY(name) ((__typeof__((name)[0]) __seg_fs *)KEI_THREAD_OFFSET(name))
#else
KEI_STATE(int kei_moves, 0);
#define KEI_MOVED() __asm__ __volatile__("" : "+m"(kei_moves))
static inline char *kei_thread_at(void) {
    char *p;
    __asm__("mrs %0, tpidr_el0" : "=r"(p) : "m"(kei_moves));
    return p;
}
#define KEI_MY(name) (*({ __typeof__(name) *kl_my; __asm__("add %0, %1, #:tprel_hi12:" #name ", lsl #12\n\tadd %0, %0, #:tprel_lo12_nc:" #name : "=r"(kl_my) : "r"(kei_thread_at())); kl_my; }))
#endif
#else
#define KEI_EACH(declaration, name, ...) \
    KEI_STATE(_Thread_local declaration, __VA_ARGS__); \
    static KEI_NOINLINE __typeof__(name) *kei_at_##name(void) { __typeof__(name) *p = &name; __asm__ __volatile__("" : "+r"(p) : : "memory"); return p; }
#define KEI_MY(name) (*kei_at_##name())
#endif
#ifndef KEI_MOVED
#define KEI_MOVED() ((void)0)
#endif
#ifndef KEI_MY_ARRAY /* gcc loses __seg_fs of a whole array */
#define KEI_MY_ARRAY(name) KEI_MY(name)
#endif
#ifdef KEI_FIBERS
/* errno is such a variable too */
static KEI_NOINLINE int *kei_errno_at(void) { int *p = &errno; __asm__ __volatile__("" : "+r"(p) : : "memory"); return p; }
#undef errno
#define errno (*kei_errno_at())
#endif
/* The arithmetic of a specification has no bounds in a proof, and 64 bits
   here. When a value does not fit, kei_sp_* sets kei_spec_ovf, and the check
   that needed the value says nothing (ADR 0120). The value of a division by
   zero is unknown in a proof, so a contract that is proved holds whatever it
   is: here it is 0.
   A check stands between kei_spec_begin and kei_spec_end. Checks nest: a
   contract can call functions, which check their own. */
KEI_EACH(int kei_my_spec_ovf, kei_my_spec_ovf, 0);
#define kei_spec_ovf KEI_MY(kei_my_spec_ovf)
KEI_EACH(int kei_my_spec_depth, kei_my_spec_depth, 0);
#define kei_spec_depth KEI_MY(kei_my_spec_depth)
KEI_EACH(int kei_my_spec_open, kei_my_spec_open, 0);
#define kei_spec_open KEI_MY(kei_my_spec_open) /* a check said nothing (for `kei test`) */
#define KEI_SPEC_LOST (kei_spec_depth > 0 && kei_spec_ovf)

#if !KEI_CHUNK(0)
KEI_ONE _Noreturn void kei_fail(const char *msg, int line);
#else
KEI_ONE KEI_NOINLINE _Noreturn void kei_fail(const char *msg, int line) {
    if (KEI_SPEC_LOST) msg = "a contract needs a number that does not fit in 64 bits, or goes through too many, and cannot be checked";
    if (kei_testing) { kei_fail_msg = msg; kei_fail_line = line; kei_fail_lost = KEI_SPEC_LOST; kei_spec_depth = 0; longjmp(kei_jb, 1); }
    fputs("kei: runtime check failed at line ", stderr);
    kei_write_i64(stderr, (int64_t)line);
    fputs(": ", stderr);
    fputs(msg, stderr);
    fputc('\n', stderr);
    exit(101);
}
#endif

/* Memory has run out: the program ends, or in a test the case at hand. A test
   may not have a buffer of more than KEI_TEST_BYTES (kei_large): whether the
   machine has the memory must not decide what the test finds. */
KEI_STATE(void (*kei_on_no_memory)(void), 0);
static KEI_NOINLINE _Noreturn void kei_no_memory(void) {
    if (kei_testing && kei_on_no_memory) kei_on_no_memory();
    fputs("kei: out of memory\n", stderr);
    exit(102);
}
#define KEI_TEST_BYTES (INT64_C(1) << 28)
static inline void kei_large(int64_t bytes) { if (KEI_UNLIKELY(kei_testing && bytes > KEI_TEST_BYTES)) kei_no_memory(); }

static inline void kei_spec_begin(void) { if (kei_spec_depth++ == 0) kei_spec_ovf = 0; }
static inline void kei_spec_end(bool holds, const char *what, int line) {
    kei_spec_depth--;
    if (kei_spec_ovf) kei_spec_open = 1;
    else if (!holds) kei_fail(what, line);
}
/* The same for a step of a proof, such as a loop invariant: when it says
   nothing, kei_spec_open stays `was`, what the checks before it left (ADR 0209). */
static inline void kei_spec_aside(int was, bool holds, const char *what, int line) {
    kei_spec_end(holds, what, line);
    kei_spec_open = was;
}
static inline int64_t kei_ck_add(int64_t a, int64_t b, int line) { int64_t r; if (__builtin_add_overflow(a, b, &r)) kei_fail("integer overflow", line); return r; }
static inline int64_t kei_ck_sub(int64_t a, int64_t b, int line) { int64_t r; if (__builtin_sub_overflow(a, b, &r)) kei_fail("integer overflow", line); return r; }
static inline int64_t kei_ck_mul(int64_t a, int64_t b, int line) { int64_t r; if (__builtin_mul_overflow(a, b, &r)) kei_fail("integer overflow", line); return r; }
/* A quantifier over a range of more than KEI_SPEC_WIDE numbers, such as every
   Int, is not gone through: it looks at the first and the last KEI_SPEC_NEAR
   numbers and those around 0. A number that settles it does; otherwise the
   check says nothing, like one whose arithmetic does not fit (ADR 0185). */
#define KEI_SPEC_WIDE (UINT64_C(1) << 20)
#define KEI_SPEC_NEAR INT64_C(128)
static inline bool kei_sp_wide(int64_t lo, int64_t hi) { return lo < hi && (uint64_t)hi - (uint64_t)lo > KEI_SPEC_WIDE; }
/* the number to look at after i, in a wide range */
static KEI_NOINLINE int64_t kei_sp_next(int64_t i, int64_t lo, int64_t hi) {
    int64_t last = hi - KEI_SPEC_NEAR;
    i++;
    if ((uint64_t)i - (uint64_t)lo < (uint64_t)KEI_SPEC_NEAR || i >= last) return i;
    if (i < -KEI_SPEC_NEAR) return last < -KEI_SPEC_NEAR ? last : -KEI_SPEC_NEAR;
    return i < KEI_SPEC_NEAR ? i : last;
}
/* the value of a quantifier: `settled` by a number, or by the whole range */
static inline bool kei_sp_seen(bool holds, bool settled, bool wide) { if (wide && !settled) kei_spec_ovf = 1; return holds; }
static inline int64_t kei_sp_add(int64_t a, int64_t b) { int64_t r; if (__builtin_add_overflow(a, b, &r)) { kei_spec_ovf = 1; return 0; } return r; }
static inline int64_t kei_sp_sub(int64_t a, int64_t b) { int64_t r; if (__builtin_sub_overflow(a, b, &r)) { kei_spec_ovf = 1; return 0; } return r; }
static inline int64_t kei_sp_mul(int64_t a, int64_t b) { int64_t r; if (__builtin_mul_overflow(a, b, &r)) { kei_spec_ovf = 1; return 0; } return r; }
static inline int64_t kei_sp_div(int64_t a, int64_t b) { if (b == 0) return 0; return b == -1 ? kei_sp_sub(0, a) : a / b; }
static inline int64_t kei_sp_mod(int64_t a, int64_t b) { return b == 0 || b == -1 ? 0 : a % b; }
static inline int64_t kei_sp_f64_to_int(double v) { if (!(v > -9223372036854775809.0 && v < 9223372036854775808.0)) { kei_spec_ovf = 1; return 0; } return (int64_t)v; }
static inline double kei_ck_f(double v, int line) { if (!__builtin_isfinite(v)) kei_fail("floating-point result is not finite", line); return v; }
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
/* What comes before the elements. The number of elements there is room for
   and the size of one share a word, so that with five words of elements the
   array fills a cache line (ADR 0155). kei_arr_alloc refuses an array that
   does not fit in it. */
#define KEI_ARR_HEAD union { int64_t rc; struct kei_arr *next; }; int64_t len; int64_t room
#define KEI_ESZ_BITS 20
#define KEI_ROOM(cap, esz) ((int64_t)(cap) * (INT64_C(1) << KEI_ESZ_BITS) + (int64_t)(esz))
#define KEI_CAP_MAX (INT64_MAX >> KEI_ESZ_BITS)
/* The proofs take it that 32 arrays have no more than 2^48 elements together
   (ADR 0166, max_len and `held` in compiler/verify). */
_Static_assert(KEI_CAP_MAX < (INT64_C(1) << 43), "an array longer than the proofs assume");
#define KEI_ESZ_MAX ((INT64_C(1) << KEI_ESZ_BITS) - 1)
typedef struct kei_arr { KEI_ARR_HEAD; _Alignas(8) unsigned char data[]; } kei_arr;
static inline int64_t kei_cap(const kei_arr *a) { return a->room >> KEI_ESZ_BITS; }
static inline int64_t kei_esz(const kei_arr *a) { return a->room & KEI_ESZ_MAX; }
/* The length, which is never negative. Told so, the C compiler makes one
   comparison of `0 <= i && i < len(xs)`. */
static inline int64_t kei_len(const kei_arr *a) { if (a->len < 0) __builtin_unreachable(); return a->len; }
typedef struct { KEI_ARR_HEAD; _Alignas(8) unsigned char data[8]; } kei_static_str;
#define KEI_IMMORTAL_RC (INT64_C(1) << 60)
KEI_STATE(kei_static_str kei_empty_str, { { KEI_IMMORTAL_RC }, 0, KEI_ROOM(0, 1), {0} });
#define KEI_EMPTY_ARR(esz_) ({ _Static_assert((esz_) <= KEI_ESZ_MAX, "an array element of a megabyte or more"); static kei_static_str kei_ea_ = { { KEI_IMMORTAL_RC }, 0, KEI_ROOM(0, esz_), {0} }; (kei_arr *)&kei_ea_; })
/* An array literal whose elements are known when compiling: one immortal
   buffer in static storage, laid out like kei_arr. */
#define KEI_CONST_ARR(T, N, ...) ({ _Static_assert(sizeof(T) <= KEI_ESZ_MAX, "an array element of a megabyte or more"); static struct { KEI_ARR_HEAD; _Alignas(8) T data[N]; } kei_ca_ = { { KEI_IMMORTAL_RC }, N, KEI_ROOM(N, sizeof(T)), { __VA_ARGS__ } }; (kei_arr *)&kei_ca_; })
/* Programs that run tasks on several threads (`scope`) are built with
   KEI_THREADS. Tasks never share a buffer (values are moved or deep-copied
   at spawn and await), so reference counts stay non-atomic; only immortal
   buffers are reachable from several threads, and with KEI_THREADS their
   count is never written. The free lists become per-thread. Programs
   without tasks compile exactly as before. */
#ifdef KEI_THREADS
#define KEI_RC_INC0(a) do { if (KEI_LIKELY((a)->rc < KEI_IMMORTAL_RC)) (a)->rc++; } while (0)
#define KEI_RC_DEC0(a) do { if (KEI_LIKELY((a)->rc < KEI_IMMORTAL_RC)) (a)->rc--; } while (0)
#define KEI_RC_DROPS0(a) ((a)->rc < KEI_IMMORTAL_RC && --(a)->rc <= 0)
#else
#define KEI_RC_INC0(a) ((a)->rc++)
#define KEI_RC_DEC0(a) ((a)->rc--)
#define KEI_RC_DROPS0(a) (--(a)->rc <= 0)
#endif

#ifdef KEI_RC_STATS
/* Measurement aid: count reference count operations, buffer allocations and
   copy-on-write copies, and report them at exit (`KEI_CC="cc -DKEI_RC_STATS"`). */
KEI_STATE(int64_t kei_rcs[4], {0});
KEI_STATE(int kei_rcs_reg, 0);
static void kei_rcs_report(void) {
    static const char *names[4] = { "kei-rc: inc=", " dec=", " alloc=", " copy=" };
    for (int i = 0; i < 4; i++) { fputs(names[i], stderr); kei_write_i64(stderr, kei_rcs[i]); }
    fputc('\n', stderr);
}
static inline void kei_rcs_add(int i) {
    if (!__atomic_exchange_n(&kei_rcs_reg, 1, __ATOMIC_RELAXED)) atexit(kei_rcs_report);
    __atomic_add_fetch(&kei_rcs[i], 1, __ATOMIC_RELAXED);
}
#define KEI_RC_INC(a) do { kei_rcs_add(0); KEI_RC_INC0(a); } while (0)
#define KEI_RC_DEC(a) do { kei_rcs_add(1); KEI_RC_DEC0(a); } while (0)
#define KEI_RC_DROPS(a) (kei_rcs_add(1), KEI_RC_DROPS0(a))
#define KEI_RCS_ALLOC() kei_rcs_add(2)
/* a copy of a shared buffer; filling an immortal empty one is an allocation
   (without KEI_THREADS, releases still lower an immortal count a little) */
#define KEI_RCS_COPY(a) do { if ((a)->rc < KEI_IMMORTAL_RC / 2) kei_rcs_add(3); } while (0)
#else
#define KEI_RC_INC(a) KEI_RC_INC0(a)
#define KEI_RC_DEC(a) KEI_RC_DEC0(a)
#define KEI_RC_DROPS(a) KEI_RC_DROPS0(a)
#define KEI_RCS_ALLOC() ((void)0)
#define KEI_RCS_COPY(a) ((void)0)
#endif

#ifdef KEI_TRACK_ALLOC
/* Debug aid: count live buffers and report them at exit (used by the test suite). */
KEI_STATE(int64_t kei_live, 0);
static void kei_report_live(void) { fputs("kei-alloc: live=", stderr); kei_write_i64(stderr, kei_live); fputc('\n', stderr); }
KEI_STATE(int kei_live_reg, 0);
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
KEI_STATE(_Alignas(8) unsigned char kei_byte_strs[256][sizeof(kei_static_str)], {0});
static KEI_NOINLINE kei_arr *kei_byte_str_init(unsigned char b) {
    kei_arr *a = (kei_arr *)kei_byte_strs[b];
    a->rc = KEI_IMMORTAL_RC; a->len = 1; a->room = KEI_ROOM(1, 1); a->data[0] = b;
    return a;
}
static inline kei_arr *kei_byte_str(unsigned char b) {
    kei_arr *a = (kei_arr *)kei_byte_strs[b];
    if (KEI_UNLIKELY(!a->len)) return kei_byte_str_init(b);
    return a;
}
/* Small blocks, for the boxes and small arrays below, are cut one after
   another from chunks of KEI_CUT_CHUNK bytes (ADR 0144, 0155). A block that
   is freed goes to the list of its class and stays there. The boxes have the
   classes from 0, the small arrays those from KEI_BOX_CLASSES. They have
   chunks of their own: an array starts at a multiple of KEI_LINE, the size
   of a cache line. */
#define KEI_BOX_CLASSES 32
#define KEI_POOL_CUT 4
#define KEI_CUT_CLASSES (KEI_BOX_CLASSES + KEI_POOL_CUT)
#define KEI_CUT_CHUNK (INT64_C(64) << 10)
#define KEI_LINE 64
/* the largest block of each kind of chunk: a box, a small array */
#define KEI_CUT_MAX(arr) ((arr) ? (int64_t)KEI_LINE << (KEI_POOL_CUT - 1) : (int64_t)KEI_BOX_CLASSES * 8)
/* the parts of the newest chunks that are not cut yet */
KEI_EACH(char *kei_my_cut_at[2], kei_my_cut_at, {0});
#define kei_cut_at KEI_MY_ARRAY(kei_my_cut_at)
KEI_EACH(int64_t kei_my_cut_left[2], kei_my_cut_left, {0});
#define kei_cut_left KEI_MY_ARRAY(kei_my_cut_left)
#ifdef KEI_THREADS
/* A thread that frees what others make would collect blocks for ever: when
   its list of a class holds KEI_POOL_KEEP bytes, it gives the list away, and
   a thread without blocks of that class takes the lists that were given. A
   given list is linked to the next one through the second word of its first
   block. The last two entries have what was left of the chunks of threads
   that ended, with the number of bytes in the first word. */
KEI_STATE(void *kei_given[KEI_CUT_CLASSES + 2], {0});
static inline void **kei_given_next(void *first) { return (void **)first + 1; }
static void kei_give(int64_t cls, void *first) {
    void **link = kei_given_next(first);
    *link = __atomic_load_n(&kei_given[cls], __ATOMIC_RELAXED);
    while (!__atomic_compare_exchange_n(&kei_given[cls], link, first, 1, __ATOMIC_RELEASE, __ATOMIC_RELAXED)) {}
}
static void *kei_take(int64_t cls) {
    if (!__atomic_load_n(&kei_given[cls], __ATOMIC_RELAXED)) return 0;
    void *mine = __atomic_exchange_n(&kei_given[cls], (void *)0, __ATOMIC_ACQUIRE);
    if (!mine) return 0;
    for (void *l = *kei_given_next(mine); l;) {
        void *next = *kei_given_next(l);
        kei_give(cls, l);
        l = next;
    }
    return mine;
}
/* What is left of this thread's chunks, given away when it ends. */
static void kei_cut_drain(void) {
    for (int arr = 0; arr < 2; arr++) {
        if (kei_cut_left[arr] >= KEI_CUT_MAX(arr)) {
            *(int64_t *)(void *)kei_cut_at[arr] = kei_cut_left[arr];
            kei_give(KEI_CUT_CLASSES + arr, kei_cut_at[arr]);
        }
        kei_cut_left[arr] = 0;
    }
}
#endif
/* A new block for a box (arr = 0) or for a small array (arr = 1). */
static void *kei_cut(int arr, int64_t size) {
    if (kei_cut_left[arr] < size) {
        char *chunk = 0;
        int64_t bytes = KEI_CUT_CHUNK;
#ifdef KEI_THREADS
        chunk = (char *)kei_take(KEI_CUT_CLASSES + arr);
        if (chunk) bytes = *(int64_t *)(void *)chunk;
#endif
        if (!chunk) {
            chunk = (char *)malloc((size_t)KEI_CUT_CHUNK + (arr ? KEI_LINE : 0));
            if (!chunk) kei_no_memory();
            if (arr) chunk += -(uintptr_t)chunk & (KEI_LINE - 1);
        }
        kei_cut_at[arr] = chunk;
        kei_cut_left[arr] = bytes;
    }
    void *b = kei_cut_at[arr];
    kei_cut_at[arr] += size;
    kei_cut_left[arr] -= size;
    return b;
}
/* The free lists of buffers of up to KEI_POOL_MAX bytes of elements, last in
   first out. A buffer of class c is KEI_LINE << c bytes with its header, and
   every buffer whose room in bytes (cap * esz) is at most KEI_POOL_MAX is
   one of class kei_pool_cls(cap * esz): it goes back to that class however
   the size of an element divides it (24-byte elements, such as an enum with
   two boxed fields, have one in the 40 bytes of class 0). A list keeps up to
   KEI_POOL_KEEP bytes: enough for a program that frees a large structure and
   builds it again to reuse its buffers instead of going back to malloc,
   which is slow in musl. The buffers of the first KEI_POOL_CUT classes are
   cut from chunks, so they are never freed: a full list of them grows, or is
   given away. */
#define KEI_POOL_CLASSES 7
#define KEI_POOL_KEEP (INT64_C(8) << 20)
#define KEI_POOL_BYTES(cls) (((int64_t)KEI_LINE << (cls)) - (int64_t)sizeof(kei_arr))
#define KEI_POOL_MAX KEI_POOL_BYTES(KEI_POOL_CLASSES - 1)
KEI_EACH(kei_arr *kei_my_pool[KEI_POOL_CLASSES], kei_my_pool, {0});
#define kei_pool KEI_MY_ARRAY(kei_my_pool)
KEI_EACH(int kei_my_pool_n[KEI_POOL_CLASSES], kei_my_pool_n, {0});
#define kei_pool_n KEI_MY_ARRAY(kei_my_pool_n)
static inline int kei_pool_cls(int64_t need) {
#if defined(__GNUC__) || defined(__clang__)
    /* KEI_LINE / 2: whatever fits in the first class is of it */
    return 58 - __builtin_clzll((unsigned long long)(need + (int64_t)sizeof(kei_arr) - 1) | (KEI_LINE / 2));
#else
    int cls = 0;
    while (KEI_POOL_BYTES(cls) < need) cls++;
    return cls;
#endif
}
/* Buffers that are not cut from a chunk come from libc. They start one word
   into what malloc gives, so that the elements are at a multiple of 16 bytes:
   on some processors memcpy is a third slower on large arrays that are not. */
#define KEI_SYS_PAD 8
/* One with room for `bytes` bytes of elements; `old`, if any, moves into it. */
static KEI_COLD kei_arr *kei_sys_get(kei_arr *old, int64_t bytes) {
    kei_large(bytes);
    char *p = (char *)realloc(old ? (char *)old - KEI_SYS_PAD : 0, KEI_SYS_PAD + sizeof(kei_arr) + (size_t)bytes);
    if (!p) kei_no_memory();
    return (kei_arr *)(void *)(p + KEI_SYS_PAD);
}
static inline void kei_sys_free(kei_arr *a) { free((char *)a - KEI_SYS_PAD); }
/* The last large buffers that were freed, up to KEI_BIG_MAX bytes each. A
   loop that makes such an array each time around would otherwise make libc
   give the pages back and ask for them again. */
#define KEI_BIG 4u
#define KEI_BIG_MAX (INT64_C(1) << 20)
KEI_EACH(kei_arr *kei_my_big[KEI_BIG], kei_my_big, {0});
#define kei_big KEI_MY_ARRAY(kei_my_big)
KEI_EACH(unsigned kei_my_big_at, kei_my_big_at, 0);
#define kei_big_at KEI_MY(kei_my_big_at)
/* A buffer for `need` bytes of elements that no free list has; *bytes is what
   it has room for. A small one is cut from a chunk. A large one is one of
   those kept above, if that has room for at most a quarter more: the last one
   freed comes first, as the processor still has it in its cache. */
static KEI_COLD kei_arr *kei_buf_new(int64_t need, int64_t *bytes) {
    if (need <= KEI_POOL_MAX) {
        int cls = kei_pool_cls(need);
        *bytes = need = KEI_POOL_BYTES(cls);
        if (cls < KEI_POOL_CUT) {
#ifdef KEI_THREADS
            kei_pool_n[cls] = 0;
            kei_arr *t = (kei_arr *)kei_take(KEI_BOX_CLASSES + cls);
            if (t) { kei_pool[cls] = t->next; return t; }
#endif
            return (kei_arr *)kei_cut(1, (int64_t)KEI_LINE << cls);
        }
    } else if (need <= KEI_BIG_MAX) {
        for (unsigned i = 1; i <= KEI_BIG; i++) {
            unsigned at = (kei_big_at + KEI_BIG - i) % KEI_BIG;
            kei_arr *a = kei_big[at];
            if (!a) continue;
            *bytes = kei_cap(a) * kei_esz(a);
            if (*bytes >= need && *bytes - need <= need / 4) { kei_big[at] = 0; kei_big_at = at; return a; }
        }
    }
    *bytes = need;
    return kei_sys_get(0, need);
}
/* Takes back a buffer with room for `bytes` bytes that is large, or whose
   list is full. */
static KEI_COLD void kei_buf_free(kei_arr *a, int64_t bytes) {
    if (bytes > KEI_POOL_MAX && bytes <= KEI_BIG_MAX) {
        kei_arr *old = kei_big[kei_big_at];
        kei_big[kei_big_at] = a;
        kei_big_at = (kei_big_at + 1) % KEI_BIG;
        if (!old) return;
        a = old;
    } else if (bytes <= KEI_POOL_BYTES(KEI_POOL_CUT - 1)) {
        int cls = kei_pool_cls(bytes);
        a->next = kei_pool[cls];
#ifdef KEI_THREADS
        kei_pool[cls] = 0;
        kei_pool_n[cls] = 0;
        kei_give(KEI_BOX_CLASSES + cls, a);
#else
        kei_pool[cls] = a;
#endif
        return;
    }
    kei_sys_free(a);
}
static inline void kei_pool_put(kei_arr *a) {
    int64_t bytes = kei_cap(a) * kei_esz(a);
    if (KEI_LIKELY(bytes <= KEI_POOL_MAX)) {
        int cls = kei_pool_cls(bytes);
        if (KEI_LIKELY(kei_pool_n[cls] < ((KEI_POOL_KEEP / KEI_LINE) >> cls))) {
            a->next = kei_pool[cls];
            kei_pool[cls] = a;
            kei_pool_n[cls]++;
            return;
        }
    }
    kei_buf_free(a, bytes);
}
static KEI_NOINLINE kei_arr *kei_arr_make(int64_t n, int64_t esz, int line) {
    if (n < 0) kei_fail("negative array length", line);
    if (n > KEI_CAP_MAX || esz > KEI_ESZ_MAX) kei_no_memory();
    int64_t need = (n ? n : 1) * esz, bytes;
    kei_arr *a = 0;
    if (KEI_LIKELY(need <= KEI_POOL_MAX)) {
        int cls = kei_pool_cls(need);
        bytes = KEI_POOL_BYTES(cls);
        a = kei_pool[cls];
        if (KEI_LIKELY(a != 0)) { kei_pool[cls] = a->next; kei_pool_n[cls]--; }
    }
    if (KEI_UNLIKELY(!a)) a = kei_buf_new(need, &bytes);
    a->rc = 1; a->len = n; a->room = KEI_ROOM(esz ? bytes / esz : n, esz);
    KEI_ALLOCATED();
    return a;
}
static inline kei_arr *kei_arr_alloc(int64_t n, int64_t esz, int line) { KEI_RCS_ALLOC(); return kei_arr_make(n, esz, line); }
static inline kei_arr *kei_share(kei_arr *a) { KEI_RC_INC(a); return a; }
/* Calls f, if there is one, on each element. The length and the size are read
   once: f writes to memory, so the C compiler would read them again for each
   element, after that write. */
static inline void kei_each(kei_arr *a, void (*f)(void *)) {
    if (!f) return;
    int64_t esz = kei_esz(a);
    for (unsigned char *p = a->data, *end = p + a->len * esz; p < end; p += esz) f(p);
}
static KEI_NOINLINE kei_arr *kei_unique_slow(kei_arr *a, void (*share_elem)(void *), int line) {
    KEI_RCS_COPY(a);
    kei_arr *b = kei_arr_alloc(a->len, kei_esz(a), line);
    memcpy(b->data, a->data, (size_t)(a->len * kei_esz(a)));
    KEI_RC_DEC(a);
    kei_each(b, share_elem);
    return b;
}
static inline kei_arr *kei_unique(kei_arr *a, void (*share_elem)(void *), int line) {
    if (KEI_LIKELY(a->rc == 1)) return a;
    return kei_unique_slow(a, share_elem, line);
}
static KEI_NOINLINE void kei_release_slow(kei_arr *a, void (*release_elem)(void *)) {
    kei_each(a, release_elem);
    KEI_FREED();
    kei_pool_put(a);
}
/* Room for `cap` elements, more than it has, in a buffer with one owner. */
static KEI_NOINLINE kei_arr *kei_arr_grow(kei_arr *a, int64_t cap) {
    int64_t esz = kei_esz(a), had = kei_cap(a) * esz;
    if (cap > KEI_CAP_MAX) kei_no_memory();
    if (had > KEI_POOL_BYTES(KEI_POOL_CUT - 1) && cap * esz > KEI_POOL_MAX) {
        a = kei_sys_get(a, cap * esz);
        a->room = KEI_ROOM(cap, esz);
        return a;
    }
    kei_arr *b = kei_arr_make(cap, esz, 0);
    b->len = a->len;
    memcpy(b->data, a->data, (size_t)(a->len * esz));
    kei_release_slow(a, 0);
    return b;
}
static inline void kei_release(kei_arr *a, void (*release_elem)(void *)) {
    if (!a || !KEI_RC_DROPS(a)) return;
    kei_release_slow(a, release_elem);
}
/* An element that is an array or a string: to share it is to count it. The
   generated code uses the two functions after these for an array of them,
   without a call for each element. */
static void kse_str(void *p) { kei_share(*(kei_arr **)p); }
static void kre_str(void *p) { kei_release(*(kei_arr **)p, 0); }
static KEI_NOINLINE kei_arr *kei_unique_arrs_slow(kei_arr *a, int line) {
    a = kei_unique_slow(a, 0, line);
    for (kei_arr **p = (kei_arr **)(void *)a->data, **end = p + a->len; p < end; p++) KEI_RC_INC(*p);
    return a;
}
static inline kei_arr *kei_unique_arrs(kei_arr *a, int line) {
    if (KEI_LIKELY(a->rc == 1)) return a;
    return kei_unique_arrs_slow(a, line);
}
/* Their elements have nothing else to release (kre_str). */
static KEI_NOINLINE void kei_release_strs_slow(kei_arr *a) {
    for (kei_arr **p = (kei_arr **)(void *)a->data, **end = p + a->len; p < end; p++) kei_release(*p, 0);
    kei_release_slow(a, 0);
}
static inline void kei_release_strs(kei_arr *a) {
    if (!a || !KEI_RC_DROPS(a)) return;
    kei_release_strs_slow(a);
}
/* A box: the payload of a recursive type (ADR 0010), one value behind a
   reference count and nothing else (ADR 0079). Boxes are never written
   after they are made, so they need no copy on write. Boxes of up to 256
   bytes are cut from chunks, one after the other with nothing in between,
   which keeps the nodes of a tree close together (ADR 0144). A free one goes
   to the list of its size, in steps of 8 bytes, and stays there. */
typedef struct kei_box { union { int64_t rc; struct kei_box *next; }; _Alignas(8) unsigned char data[]; } kei_box;
#define KEI_CONST_BOX(T, ...) ({ static struct { union { int64_t rc; kei_box *next; }; T data; } kei_cb_ = { { KEI_IMMORTAL_RC }, __VA_ARGS__ }; (kei_box *)&kei_cb_; })
KEI_EACH(kei_box *kei_my_box_pool[KEI_BOX_CLASSES], kei_my_box_pool, {0});
#define kei_box_pool KEI_MY_ARRAY(kei_my_box_pool)
static inline int64_t kei_box_cls(int64_t esz) { return ((int64_t)sizeof(kei_box) + esz + 7) / 8 - 1; }
#ifdef KEI_THREADS
KEI_EACH(int64_t kei_my_box_n[KEI_BOX_CLASSES], kei_my_box_n, {0});
#define kei_box_n KEI_MY_ARRAY(kei_my_box_n)
/* What this thread kept for reuse, given away when it ends. */
static void kei_box_drain(void) {
    for (int64_t c = 0; c < KEI_BOX_CLASSES; c++) {
        if (kei_box_pool[c]) kei_give(c, kei_box_pool[c]);
        kei_box_pool[c] = 0;
        kei_box_n[c] = 0;
    }
}
#endif
/* A box of a class whose list is empty. */
static KEI_NOINLINE kei_box *kei_box_more(int64_t cls) {
#ifdef KEI_THREADS
    /* what a taken list holds is not counted: at worst this thread gives its
       list away when it is twice as long */
    kei_box_n[cls] = 0;
    kei_box *t = (kei_box *)kei_take(cls);
    if (t) { kei_box_pool[cls] = t->next; return t; }
#endif
    return (kei_box *)kei_cut(0, (cls + 1) * 8);
}
static inline kei_box *kei_box_alloc(int64_t esz) {
    int64_t cls = kei_box_cls(esz);
    kei_box *b;
    if (KEI_LIKELY(cls < KEI_BOX_CLASSES)) {
        b = kei_box_pool[cls];
        if (KEI_LIKELY(b != 0)) {
            kei_box_pool[cls] = b->next;
#ifdef KEI_THREADS
            kei_box_n[cls]--;
#endif
        } else {
            b = kei_box_more(cls);
        }
    } else {
        b = (kei_box *)malloc(sizeof(kei_box) + (size_t)esz);
        if (!b) kei_no_memory();
    }
    b->rc = 1;
    KEI_ALLOCATED();
    KEI_RCS_ALLOC();
    return b;
}
/* The value in a box, in checked builds. Besides the check, the possible
   call to kei_fail keeps clang (18, and zig cc's) from a miscompile: when a
   function takes a struct by value, passes it to a recursive function that
   tail-call elimination turned into a loop, and then reads it again, the
   loop's writes to its by-value argument could reach the caller's copy
   (llvm/llvm-project#64289 is a similar case). */
static inline void *kei_box_at(kei_box *b, int line) {
    if (KEI_UNLIKELY(!b)) kei_fail("missing box", line);
    return b->data;
}
static inline kei_box *kei_box_share(kei_box *b) { KEI_RC_INC(b); return b; }
static KEI_NOINLINE void kei_box_free(kei_box *b, int64_t esz, void (*release_elem)(void *)) {
    if (release_elem) release_elem(b->data);
    KEI_FREED();
    int64_t cls = kei_box_cls(esz);
    if (cls >= KEI_BOX_CLASSES) { free(b); return; }
    b->next = kei_box_pool[cls];
    kei_box_pool[cls] = b;
#ifdef KEI_THREADS
    if (++kei_box_n[cls] >= KEI_POOL_KEEP / ((cls + 1) * 8)) {
        kei_box_pool[cls] = 0;
        kei_box_n[cls] = 0;
        kei_give(cls, b);
    }
#endif
}
static inline void kei_box_release(kei_box *b, int64_t esz, void (*release_elem)(void *)) {
    if (!KEI_RC_DROPS(b)) return;
    kei_box_free(b, esz, release_elem);
}
/* Append one element (esz bytes at elem, already owned) to the array in *pa.
   In place when the buffer is unique, amortized O(1); copies when shared. */
static KEI_NOINLINE void kei_push_slow(kei_arr **pa, const void *elem, void (*share_elem)(void *), int line) {
    kei_arr *a = *pa;
    /* from the length, not the old capacity: copies of shared buffers must not keep doubling */
    int64_t cap = a->len < 4 ? 4 : a->len * 2;
    if (cap < a->len + 1) cap = a->len + 1;
    if (a->rc > 1) {
        KEI_RCS_COPY(a);
        kei_arr *b = kei_arr_alloc(cap, kei_esz(a), line);
        b->len = a->len;
        if (a->len > 0) memcpy(b->data, a->data, (size_t)(a->len * kei_esz(a)));
        KEI_RC_DEC(a);
        kei_each(b, share_elem);
        a = b;
    } else {
        a = kei_arr_grow(a, cap);
    }
    memcpy(a->data + a->len * kei_esz(a), elem, (size_t)kei_esz(a));
    a->len++;
    *pa = a;
}
static inline void kei_push(kei_arr **pa, const void *elem, void (*share_elem)(void *), int line) {
    kei_arr *a = *pa;
    if (KEI_LIKELY(a->rc == 1 && a->len < kei_cap(a))) {
        memcpy(a->data + a->len * kei_esz(a), elem, (size_t)kei_esz(a));
        a->len++;
        return;
    }
    kei_push_slow(pa, elem, share_elem, line);
}
/* Keep the first n elements of the array in *pa: in place when the buffer is
   unique, a copy of them when it is shared. */
static KEI_NOINLINE void kei_keep_slow(kei_arr **pa, int64_t n, void (*share_elem)(void *), int line) {
    kei_arr *a = *pa;
    KEI_RCS_COPY(a);
    kei_arr *b = kei_arr_alloc(n, kei_esz(a), line);
    memcpy(b->data, a->data, (size_t)(n * kei_esz(a)));
    KEI_RC_DEC(a);
    kei_each(b, share_elem);
    *pa = b;
}
static inline void kei_keep(kei_arr **pa, int64_t n, void (*share_elem)(void *), void (*release_elem)(void *), int line) {
    kei_arr *a = *pa;
    if (n < 0 || n > a->len) kei_fail("array index out of bounds", line);
    if (KEI_UNLIKELY(a->rc != 1)) { kei_keep_slow(pa, n, share_elem, line); return; }
    int64_t had = a->len, esz = kei_esz(a);
    a->len = n;
    if (release_elem) for (int64_t i = n; i < had; i++) release_elem(a->data + i * esz);
}
/* push(xs, v) as a value: a new array, xs unchanged. */
static kei_arr *kei_pushed(kei_arr *a, const void *elem, void (*share_elem)(void *), int line) {
    kei_arr *b = kei_share(a);
    kei_push(&b, elem, share_elem, line);
    return b;
}
static inline void *kei_at(kei_arr *a, int64_t i, int line) {
    if (i < 0 || i >= a->len) kei_fail("array index out of bounds", line);
    return a->data + i * kei_esz(a);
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
    kei_arr *a = kei_arr_alloc(n, 1, 0);
    memcpy(a->data, s, (size_t)n);
    return a;
}
/* A string literal: immortal static buffer (no heap allocation or init branch). */
#define KEI_LIT(s, n) ((n) == 0 ? (kei_arr *)&kei_empty_str : (n) == 1 ? kei_byte_str((unsigned char)(s)[0]) : ({ static struct { KEI_ARR_HEAD; _Alignas(8) unsigned char data[(n) + 1]; } kl_lit = { { KEI_IMMORTAL_RC }, (n), KEI_ROOM(n, 1), s }; (kei_arr *)&kl_lit; }))
static inline kei_arr *kei_str_lit(const char *s, int64_t n) {
    if (n == 0) return (kei_arr *)&kei_empty_str;
    if (n == 1) return kei_byte_str((unsigned char)s[0]);
    return kei_str_lit_alloc(s, n);
}
static KEI_NOINLINE kei_arr *kei_str_cat(kei_arr *a, kei_arr *b, int line) {
    if (a->len == 0) return kei_share(b);
    if (b->len == 0) return kei_share(a);
    if (a->len > KEI_CAP_MAX - b->len) kei_no_memory();
    kei_arr *r = kei_arr_alloc(a->len + b->len, 1, line);
    memcpy(r->data, a->data, (size_t)a->len);
    memcpy(r->data + a->len, b->data, (size_t)b->len);
    return r;
}
/* Ensure *ps is unique with room for at least `add` more bytes. */
static KEI_NOINLINE kei_arr *kei_str_ensure(kei_arr **ps, int64_t add, int line) {
    kei_arr *a = *ps;
    if (a->len > KEI_CAP_MAX / 2 - add) kei_no_memory();
    int64_t need = a->len + add;
    int64_t cap = a->len * 2 > need ? a->len * 2 : need;
    if (cap < 32) cap = 32;
    if (a->rc > 1) {
        KEI_RCS_COPY(a);
        kei_arr *b = kei_arr_alloc(cap, 1, line);
        if (a->len > 0) memcpy(b->data, a->data, (size_t)a->len);
        b->len = a->len;
        KEI_RC_DEC(a);
        a = b;
    } else {
        a = kei_arr_grow(a, cap);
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
    if (KEI_LIKELY(a->rc == 1 && a->len <= kei_cap(a) - n && t != a)) {
        memcpy(a->data + a->len, t->data, (size_t)n);
        a->len += n;
        return;
    }
    kei_str_append_slow(ps, t, line);
}
static inline void kei_str_append_bytes(kei_arr **ps, const char *p, int64_t n, int line) {
    if (n == 0) return;
    kei_arr *a = *ps;
    if (KEI_UNLIKELY(a->rc > 1 || a->len > kei_cap(a) - n)) a = kei_str_ensure(ps, n, line);
    memcpy(a->data + a->len, p, (size_t)n);
    a->len += n;
}
static inline void kei_str_append_byte(kei_arr **ps, int64_t b, int line) {
    if (b < 0 || b > 255) kei_fail("byte out of range", line);
    kei_arr *a = *ps;
    if (KEI_UNLIKELY(a->rc > 1 || a->len >= kei_cap(a))) a = kei_str_ensure(ps, 1, line);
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
    if (KEI_UNLIKELY(a->rc > 1 || a->len > kei_cap(a) - n)) a = kei_str_ensure(ps, n, line);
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
/* a line from one task is never split by a line from another */
#if defined(KEI_THREADS) && !defined(_WIN32)
#define KEI_OUT_LOCK() flockfile(stdout)
#define KEI_OUT_UNLOCK() funlockfile(stdout)
#else
#define KEI_OUT_LOCK() ((void)0)
#define KEI_OUT_UNLOCK() ((void)0)
#endif
/* What a program has written must not stay in the buffer while the program
   waits: whoever reads it may be what the program waits for. Terminals get
   each line at once; for a pipe or a file, stdio keeps kilobytes. Each place
   that waits calls kei_out_settle first (ADR 0219). It does nothing while
   another thread is writing: that thread comes to wait as well. */
#if defined(__linux__) || defined(__APPLE__)
#ifdef __linux__
#include <stdio_ext.h>
#define KEI_OUT_PENDING() (__fpending(stdout) > 0)
#else
#define KEI_OUT_PENDING() (stdout->_bf._base && stdout->_p > stdout->_bf._base)
#endif
/* set once standard output cannot be written: what it holds stays there, and
   nobody tries again for it */
KEI_STATE(int kei_out_lost, 0);
static bool kei_out_held(void) {
    if (__atomic_load_n(&kei_out_lost, __ATOMIC_RELAXED) || ftrylockfile(stdout) != 0) return false;
    bool held = KEI_OUT_PENDING();
    funlockfile(stdout);
    return held;
}
static void kei_out_write(void) {
    if (fflush(stdout) != 0) __atomic_store_n(&kei_out_lost, 1, __ATOMIC_RELAXED);
}
#else
static bool kei_out_held(void) { return false; }
static void kei_out_write(void) {}
#endif
static void kei_out_settle(void) { if (kei_out_held()) kei_out_write(); }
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
