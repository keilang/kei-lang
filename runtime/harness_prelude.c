
/* `kei test` compiles a large harness as several programs side by side:
   KR_TEST(i) says whether this one tests function i (every one, unless the
   compiler's command line defines it) */
#ifndef KR_TEST
#define KR_TEST(i) 1
#endif
/* for the functions that make, read, print and shrink inputs, in a harness
   that is optimized (`kei test -n` with many cases): optimizing them takes
   longer than running them */
#if defined(__clang__)
#define KR_PLAIN __attribute__((optnone))
#elif defined(__GNUC__)
#define KR_PLAIN __attribute__((optimize("O0")))
#else
#define KR_PLAIN
#endif
static uint64_t ktest_state;
static uint64_t ktest_next(void) { uint64_t x = ktest_state; x ^= x << 13; x ^= x >> 7; x ^= x << 17; ktest_state = x; return x; }
static const int64_t ktest_edges[] = { 0, 1, -1, 2, -2, INT64_MAX, INT64_MIN, INT64_MAX - 1, INT64_MIN + 1, 255, 256, 65535, 65536, 2147483647, -2147483648LL };
/* small inputs in order (roadmap X11): while ktest_enum is set, each choice a
   generator makes takes the next digit of ktest_code instead of a random
   number, so codes 0, 1, 2, ... walk through the small inputs. A code that
   leaves digits over (ktest_code != 0 afterwards) repeats an input that a
   smaller code produced. */
static int ktest_enum;
static uint64_t ktest_code;
static uint64_t ktest_below(uint64_t n) {
    if (ktest_enum) { uint64_t d = ktest_code % n; ktest_code /= n; return d; }
    return ktest_next() % n;
}
/* how small the random numbers are: any, 1: at most 1,000, 2: at most 10
   (ktest_choose) */
static int ktest_tame;
static int64_t ktest_int(void) {
    if (ktest_enum) { static const int64_t s[] = { 0, 1, -1, 2 }; return s[ktest_below(4)]; }
    uint64_t c = ktest_next() % (ktest_tame > 1 ? 3 : ktest_tame ? 6 : 10);
    if (c < 3) return (int64_t)(ktest_next() % 21) - 10;
    if (c < 6) return (int64_t)(ktest_next() % 2001) - 1000;
    if (c < 8) return (int64_t)ktest_next();
    return ktest_edges[ktest_next() % (sizeof(ktest_edges) / sizeof(ktest_edges[0]))];
}
/* A generator, or a step that makes an input smaller, sets ktest_bad when its
   value is outside its type (ADR 0120): such an input is not run. */
static int ktest_bad;
/* The value of C, an expression of a specification: kei_spec_ovf says whether
   it could not be computed (see runtime/core.c). */
#define KTEST_SPEC(C) ({ kei_spec_begin(); __typeof__(C) kl_v = (C); kei_spec_depth--; kl_v; })
/* whether the condition C of a specification holds, and could be computed */
#define KTEST_HOLDS(C) ({ bool kl_ok = KTEST_SPEC(C); kl_ok && !kei_spec_ovf; })
static void ktest_json_str(const char *s) { putchar('"'); for (; s && *s; s++) { if (*s == '"' || *s == '\\') putchar('\\'); putchar(*s); } putchar('"'); }
/* `--outputs` (roadmap X9): the functions print what they return for each
   input instead of being tested. Then a string of more than KR_LONG bytes
   prints as {"@long":"its first KR_LONG bytes","bytes":N,"hash":"H"}: `kei
   review` only asks whether two of them are the same, and a function that
   writes a program returns megabytes. Two strings of the same length that
   differ in at most 8 bytes in a row, aligned, never have the same hash. */
#define KR_LONG 1024
static bool ktest_out_mode = false;
static uint64_t ktest_hash(const unsigned char *s, int64_t n) {
    uint64_t h = 0, w;
    for (int64_t i = 0; i < n; i += 8) {
        w = 0;
        memcpy(&w, s + i, n - i < 8 ? (size_t)(n - i) : 8);
        h = (h ^ w) * 0x9E3779B97F4A7C15ULL;
        h ^= h >> 32;
    }
    return h;
}
