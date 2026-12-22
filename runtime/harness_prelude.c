
/* `kei test` compiles a large harness as several programs side by side:
   KR_TEST(i) says whether this one tests function i (every one, unless the
   compiler's command line defines it) */
#ifndef KR_TEST
#define KR_TEST(i) 1
#endif
/* for the functions that make, read, print and shrink inputs, and for
   `ktest_main`, in a harness that is optimized (`kei test -n` with many cases):
   optimizing them takes longer than running them */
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
   smaller code produced; ktest_enum_bad marks an input outside its type. */
static int ktest_enum, ktest_enum_bad;
static uint64_t ktest_code;
static uint64_t ktest_below(uint64_t n) {
    if (ktest_enum) { uint64_t d = ktest_code % n; ktest_code /= n; return d; }
    return ktest_next() % n;
}
static int64_t ktest_int(void) {
    if (ktest_enum) { static const int64_t s[] = { 0, 1, -1, 2 }; return s[ktest_below(4)]; }
    uint64_t c = ktest_next() % 10;
    if (c < 3) return (int64_t)(ktest_next() % 21) - 10;
    if (c < 6) return (int64_t)(ktest_next() % 2001) - 1000;
    if (c < 8) return (int64_t)ktest_next();
    return ktest_edges[ktest_next() % (sizeof(ktest_edges) / sizeof(ktest_edges[0]))];
}
static void ktest_json_str(const char *s) { putchar('"'); for (; s && *s; s++) { if (*s == '"' || *s == '\\') putchar('\\'); putchar(*s); } putchar('"'); }
/* A test case that runs longer than KR_CASE_SECONDS stops the harness: the
   alarm handler reports {"status":"timeout"} for the current function with
   write() and exits with 124, and `kei` runs the harness again without the
   functions already reported (e.g. a `decreases fuel` loop given a random
   fuel of 2^62 can never hang `kei test`). The handler does not longjmp: the
   case may have been interrupted inside malloc or stdio. POSIX only.
   What counts is the time the processor gave the case: one that had to wait
   for other programs goes on, for KR_CASE_WAITS seconds at most, so that the
   results do not depend on how busy the machine is. Nor should they depend
   on how fast it is: of the cases of std and the compiler that end at all,
   the longest takes less than half of KR_CASE_SECONDS, without optimization
   (an array of the 100,000,000 elements that `std/arrays.fill` allows). */
#define KR_CASE_SECONDS 5
#define KR_CASE_WAITS 8
static const char *ktest_cur_fn = "";
/* outputs mode (roadmap X9): a row is open between its input and its result */
static int ktest_out_open = 0;
static uint64_t ktest_cur_tests = 0, ktest_cur_discarded = 0;
#if defined(__unix__) || defined(__APPLE__)
#include <pthread.h>
#include <signal.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>
static int64_t ktest_case_cpu = 0;
static int ktest_case_waits = 0;
static int64_t ktest_cpu_ms(void) { struct timespec t; clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &t); return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000; }
static void ktest_put(char *b, int *n, const char *s) { while (*s && *n < 480) b[(*n)++] = *s++; }
static void ktest_put_u(char *b, int *n, uint64_t v) { char t[24]; int k = 0; do { t[k++] = (char)('0' + v % 10); v /= 10; } while (v); while (k && *n < 480) b[(*n)++] = t[--k]; }
/* The case at hand ended without a result, for the reason `limit`. */
static void ktest_give_up(const char *limit) {
    if (ktest_out_open) { ssize_t w = write(1, "\t,\"timeout\":true}\n", 18); (void)w; _exit(124); }
    char b[512]; int n = 0;
    ktest_put(b, &n, "{\"fn\":\""); ktest_put(b, &n, ktest_cur_fn); ktest_put(b, &n, "\",\"status\":\"timeout\",\"tests\":");
    ktest_put_u(b, &n, ktest_cur_tests); ktest_put(b, &n, ",\"discarded\":"); ktest_put_u(b, &n, ktest_cur_discarded);
    ktest_put(b, &n, limit); ktest_put(b, &n, "}\n");
    ssize_t w = write(1, b, (size_t)n); (void)w;
    _exit(124);
}
static void ktest_on_alarm(int sig) {
    (void)sig;
    if (ktest_case_waits < KR_CASE_WAITS && ktest_cpu_ms() - ktest_case_cpu < KR_CASE_SECONDS * 900) { ktest_case_waits++; alarm(1); return; }
    char b[32]; int n = 0;
    ktest_put(b, &n, ",\"seconds\":"); ktest_put_u(b, &n, KR_CASE_SECONDS); b[n] = 0;
    ktest_give_up(b);
}
/* The tests run in a thread of their own, for the sake of its stack: KR_STACK
   bytes on every system, where that of the first thread depends on the
   system's limits and the linker. A case that recurses until it is used up
   stops the harness in the same way, with "stack" in place of "seconds":
   without optimization even a call in tail position takes stack. Any other
   bad access is a crash. */
#define KR_STACK ((size_t)64 << 20)
#define KR_GUARD ((size_t)1 << 20) /* the bytes below it, which nothing may touch */
static char *ktest_guard = 0;
static void ktest_on_segv(int sig, siginfo_t *si, void *context) {
    (void)context;
    char *at = (char *)si->si_addr;
    if (at >= ktest_guard && at < ktest_guard + KR_GUARD) ktest_give_up(",\"stack\":true");
    signal(sig, SIG_DFL); /* the access happens again */
}
struct ktest_start { int argc; char **argv; int status; };
static int ktest_main(int argc, char **argv);
static void *ktest_thread(void *p) {
    static char own[1 << 16]; /* the handler's stack */
    stack_t st; memset(&st, 0, sizeof st); st.ss_sp = own; st.ss_size = sizeof own;
    if (sigaltstack(&st, 0) == 0) {
        struct sigaction sa; memset(&sa, 0, sizeof sa); sa.sa_sigaction = ktest_on_segv; sa.sa_flags = SA_SIGINFO | SA_ONSTACK; sigemptyset(&sa.sa_mask);
        sigaction(SIGSEGV, &sa, 0); sigaction(SIGBUS, &sa, 0);
    }
    struct ktest_start *s = p;
    s->status = ktest_main(s->argc, s->argv);
    return 0;
}
/* Runs the tests; the program's exit status. Without the memory or the
   thread, they run in the first thread, on the stack that it has. */
static int ktest_run(int argc, char **argv) {
    struct ktest_start s = { argc, argv, 0 };
    pthread_attr_t a; pthread_t t; sigset_t alarms;
    char *m = mmap(0, KR_GUARD + KR_STACK, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0);
    if (m == MAP_FAILED || mprotect(m, KR_GUARD, PROT_NONE) != 0) return ktest_main(argc, argv);
    ktest_guard = m;
    if (pthread_attr_init(&a) != 0 || pthread_attr_setstack(&a, m + KR_GUARD, KR_STACK) != 0 || pthread_create(&t, &a, ktest_thread, &s) != 0) return ktest_main(argc, argv);
    /* the alarm of a case is for the thread that runs it: what the handler
       reports would otherwise change while it reads it */
    sigemptyset(&alarms); sigaddset(&alarms, SIGALRM); pthread_sigmask(SIG_BLOCK, &alarms, 0);
    pthread_join(t, 0);
    return s.status;
}
static void ktest_arm(void) {
    static int installed = 0;
    if (!installed) { struct sigaction sa; memset(&sa, 0, sizeof sa); sa.sa_handler = ktest_on_alarm; sa.sa_flags = SA_RESTART | SA_ONSTACK; sigemptyset(&sa.sa_mask); sigaction(SIGALRM, &sa, 0); installed = 1; }
    ktest_case_waits = 0;
    ktest_case_cpu = ktest_cpu_ms();
    alarm(KR_CASE_SECONDS);
}
static void ktest_disarm(void) { alarm(0); }
#else
static int ktest_main(int argc, char **argv);
static int ktest_run(int argc, char **argv) { return ktest_main(argc, argv); }
static void ktest_arm(void) { }
static void ktest_disarm(void) { }
#endif
static int ktest_skipped(int argc, char **argv, const char *fn) { for (int i = 1; i < argc; i++) if (strcmp(argv[i], fn) == 0) return 1; return 0; }
/* `--outputs NAME...` (roadmap X9): the named functions print what they
   return for each input instead of being tested, one row of JSON for each
   with a tab between the input and what came of it. In this mode a string of
   more than KR_LONG bytes prints as {"@long":"its first KR_LONG bytes",
   "bytes":N,"hash":"H"}: `kei review` only asks whether two of them are the
   same, and a function that writes a program returns megabytes. Two strings
   of the same length that differ in at most 8 bytes in a row, aligned, never
   have the same hash. */
#define KR_LONG 1024
static int ktest_out_mode = 0;
static int ktest_outputs(int argc, char **argv) { return ktest_out_mode = argc > 1 && strcmp(argv[1], "--outputs") == 0; }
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
