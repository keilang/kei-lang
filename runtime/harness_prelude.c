
/* `kei test` compiles a large harness as several programs side by side:
   KR_TEST(i) says whether this one tests function i (every one, unless the
   compiler's command line defines it) */
#ifndef KR_TEST
#define KR_TEST(i) 1
#endif
/* for the functions that make, read, print and shrink inputs, and for
   `main`, in a harness that is optimized (`kei test -n` with many cases):
   optimizing them takes longer than running them */
#if defined(__clang__)
#define KR_PLAIN __attribute__((optnone))
#elif defined(__GNUC__)
#define KR_PLAIN __attribute__((optimize("O0")))
#else
#define KR_PLAIN
#endif
static uint64_t kr_state;
static uint64_t kr_next(void) { uint64_t x = kr_state; x ^= x << 13; x ^= x >> 7; x ^= x << 17; kr_state = x; return x; }
static const int64_t kr_edges[] = { 0, 1, -1, 2, -2, INT64_MAX, INT64_MIN, INT64_MAX - 1, INT64_MIN + 1, 255, 256, 65535, 65536, 2147483647, -2147483648LL };
/* small inputs in order (roadmap X11): while kr_enum is set, each choice a
   generator makes takes the next digit of kr_code instead of a random
   number, so codes 0, 1, 2, ... walk through the small inputs. A code that
   leaves digits over (kr_code != 0 afterwards) repeats an input that a
   smaller code produced; kr_enum_bad marks an input outside its type. */
static int kr_enum, kr_enum_bad;
static uint64_t kr_code;
static uint64_t kr_below(uint64_t n) {
    if (kr_enum) { uint64_t d = kr_code % n; kr_code /= n; return d; }
    return kr_next() % n;
}
static int64_t kr_int(void) {
    if (kr_enum) { static const int64_t s[] = { 0, 1, -1, 2 }; return s[kr_below(4)]; }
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
   case may have been interrupted inside malloc or stdio. POSIX only.
   What counts is the time the processor gave the case: one that had to wait
   for other programs goes on, for KR_CASE_WAITS seconds at most, so that the
   results do not depend on how busy the machine is. */
#define KR_CASE_SECONDS 2
#define KR_CASE_WAITS 8
static const char *kr_cur_fn = "";
/* outputs mode (roadmap X9): a row is open between its input and its result */
static int kr_out_open = 0;
static uint64_t kr_cur_tests = 0, kr_cur_discarded = 0;
#if defined(__unix__) || defined(__APPLE__)
#include <signal.h>
#include <sys/resource.h>
#include <time.h>
#include <unistd.h>
static int64_t kr_case_cpu = 0;
static int kr_case_waits = 0;
static int64_t kr_cpu_ms(void) { struct timespec t; clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &t); return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000; }
static void kr_put(char *b, int *n, const char *s) { while (*s && *n < 480) b[(*n)++] = *s++; }
static void kr_put_u(char *b, int *n, uint64_t v) { char t[24]; int k = 0; do { t[k++] = (char)('0' + v % 10); v /= 10; } while (v); while (k && *n < 480) b[(*n)++] = t[--k]; }
/* The case at hand ended without a result, for the reason `limit`. */
static void kr_give_up(const char *limit) {
    if (kr_out_open) { ssize_t w = write(1, ",\"timeout\":true}\n", 17); (void)w; _exit(124); }
    char b[512]; int n = 0;
    kr_put(b, &n, "{\"fn\":\""); kr_put(b, &n, kr_cur_fn); kr_put(b, &n, "\",\"status\":\"timeout\",\"tests\":");
    kr_put_u(b, &n, kr_cur_tests); kr_put(b, &n, ",\"discarded\":"); kr_put_u(b, &n, kr_cur_discarded);
    kr_put(b, &n, limit); kr_put(b, &n, "}\n");
    ssize_t w = write(1, b, (size_t)n); (void)w;
    _exit(124);
}
static void kr_on_alarm(int sig) {
    (void)sig;
    if (kr_case_waits < KR_CASE_WAITS && kr_cpu_ms() - kr_case_cpu < KR_CASE_SECONDS * 900) { kr_case_waits++; alarm(1); return; }
    char b[32]; int n = 0;
    kr_put(b, &n, ",\"seconds\":"); kr_put_u(b, &n, KR_CASE_SECONDS); b[n] = 0;
    kr_give_up(b);
}
/* A case that recurses until the stack is used up stops the harness in the
   same way, with "stack" in place of "seconds": without optimization even a
   call in tail position takes stack. Any other bad access is a crash. */
#define KR_STACK_NEAR ((uintptr_t)4 << 20)
static uintptr_t kr_stack_end = 0;
static void kr_on_segv(int sig, siginfo_t *si, void *context) {
    (void)context;
    uintptr_t at = (uintptr_t)si->si_addr;
    if (at > kr_stack_end - KR_STACK_NEAR && at < kr_stack_end + KR_STACK_NEAR) kr_give_up(",\"stack\":true");
    signal(sig, SIG_DFL); /* the access happens again */
}
static void kr_watch_stack(void) {
    static char own[1 << 16]; /* the handler's stack */
    char here;
    struct rlimit r;
    if (getrlimit(RLIMIT_STACK, &r) != 0 || r.rlim_cur == RLIM_INFINITY || (uintptr_t)&here < r.rlim_cur) return;
    kr_stack_end = (uintptr_t)&here - (uintptr_t)r.rlim_cur;
    stack_t st; memset(&st, 0, sizeof st); st.ss_sp = own; st.ss_size = sizeof own;
    if (sigaltstack(&st, 0) != 0) return;
    struct sigaction sa; memset(&sa, 0, sizeof sa); sa.sa_sigaction = kr_on_segv; sa.sa_flags = SA_SIGINFO | SA_ONSTACK; sigemptyset(&sa.sa_mask);
    sigaction(SIGSEGV, &sa, 0); sigaction(SIGBUS, &sa, 0);
}
static void kr_arm(void) {
    static int installed = 0;
    if (!installed) { struct sigaction sa; memset(&sa, 0, sizeof sa); sa.sa_handler = kr_on_alarm; sa.sa_flags = SA_RESTART | SA_ONSTACK; sigemptyset(&sa.sa_mask); sigaction(SIGALRM, &sa, 0); installed = 1; }
    kr_case_waits = 0;
    kr_case_cpu = kr_cpu_ms();
    alarm(KR_CASE_SECONDS);
}
static void kr_disarm(void) { alarm(0); }
#else
static void kr_watch_stack(void) { }
static void kr_arm(void) { }
static void kr_disarm(void) { }
#endif
static int kr_skipped(int argc, char **argv, const char *fn) { for (int i = 1; i < argc; i++) if (strcmp(argv[i], fn) == 0) return 1; return 0; }
/* `--outputs NAME...` (roadmap X9): the named functions print what they
   return for each input instead of being tested */
static int kr_outputs(int argc, char **argv) { return argc > 1 && strcmp(argv[1], "--outputs") == 0; }
