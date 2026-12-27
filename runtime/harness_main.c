/* What the test harness does with the functions it tests (`kei test`, and
   `kei verify` for its counterexamples). The generated code makes, prints,
   shrinks and runs the inputs of each function (struct ktest_fn); which
   inputs to try, when to stop and what to report is decided here. The report
   is JSON, a line for each thing that is known:

     {"at":"f"}                        the tests of f begin, or go on
     {"fn":"f","replay":k,"status":..} what its first input k gave (KEI_REPLAY)
     {"fn":"f","resume":".."}          a case did not end: see ktest_give_up
     {"fn":"f","passed_over":a,..}     its input, which the tests pass over
     {"fn":"f","status":"fail",..}     an input that fails; then smaller ones
     {"fn":"f","status":..}            how the tests of f ended: "pass", "weak"
                                       or "gave_up" by how many inputs could be
                                       run, or "timeout" if too many did not
                                       end */

/* What running one input gave (ktest_try). KTEST_UNCHECKED: a check said
   nothing, since its arithmetic does not fit in 64 bits (ADR 0120) or it goes
   through too many numbers (ADR 0185). */
enum { KTEST_PASS, KTEST_FAIL, KTEST_DISCARD, KTEST_UNREADABLE, KTEST_UNCHECKED };

/* A function under test. An input is a record of its arguments. */
struct ktest_fn {
    const char *name;
    uint64_t cases;                      /* how many inputs to run */
    int params;                          /* that can be made smaller */
    size_t size;                         /* of an input */
    const void *seeds; uint64_t nseeds;  /* the first inputs to run, */
    uint64_t nsaved;                     /* saved regressions before others */
    int (*read)(const char *s, void *a); /* an input as text: 0 if it is none */
    void (*make)(void *a);               /* the next input (see ktest_enum) */
    int (*smaller)(const void *a, int i, int k, void *b); /* b: a with its
                                            parameter i smaller, in the k-th
                                            way: 0 if there are no more */
    void (*print)(const void *a);
    void (*drop)(void *a);
    bool (*may)(const void *a);          /* whether it meets the precondition */
    void (*call)(const void *a);
    bool outputs;                        /* `call` prints the row of the case
                                            (`--outputs`, roadmap X9) */
};

/* Where the tests of the function at hand stand. */
struct ktest_loop {
    uint64_t it;                /* the cases so far */
    uint64_t told, failing;     /* whether each first input has been run on its
                                   own, and 1 + the first of them that failed */
    uint64_t code, idle;        /* the codes of small inputs tried, and those
                                   since the last one that was run */
    uint64_t random, before;    /* whether the random inputs have begun, and
                                   the cases left out before that */
    uint64_t state;             /* of the random numbers, before the input of
                                   the case at hand was made */
    uint64_t tests, small;      /* the cases that count, and the small inputs
                                   among them */
    uint64_t discarded;         /* those left out: the input does not meet the
                                   precondition, */
    uint64_t unchecked, unmade; /* or a check said nothing, or no value of a
                                   type with a `where` was found */
    uint64_t slow, big, full;   /* those that did not end: out of time, and out
                                   of stack or memory; how many of the latter
                                   ran out of memory */
    uint64_t spent;             /* the time, in ms, that the processes before
                                   this one gave to cases that ended */
    uint64_t end;               /* which of these ended the last process, 1 +
                                   its place in ktest_ends */
};
static const char *const ktest_ends[] = { ",\"seconds\":2", ",\"stack\":true", ",\"memory\":true" };
enum { KTEST_TIME, KTEST_STACK, KTEST_MEMORY };
static struct ktest_loop ktest_now;
static const struct ktest_fn *ktest_fn = 0;
static bool ktest_in_pre = false;    /* the precondition is being computed */
static bool ktest_making = false;    /* an input is being made */
static bool ktest_shrinking = false; /* a failure has been reported */
/* the processor time of this process when the tests of the function at hand
   began, and when its last case did, in ms */
static int64_t ktest_since = 0, ktest_case_cpu = 0;
/* `--outputs`: what the row of the case at hand has besides its number. A tab
   stands between the input and what came of it. */
enum { KTEST_NOTHING, KTEST_INPUT, KTEST_OUTPUT };
static int ktest_row = KTEST_NOTHING;

struct ktest_start {
    int argc; char **argv;
    const struct ktest_fn *const *fns; /* a null ends them */
    uint64_t seed;
    int status;
};
static int ktest_main(const struct ktest_start *s);

#if defined(__unix__) || defined(__APPLE__)
#include <pthread.h>
#include <signal.h>
#include <sys/mman.h>
#include <time.h>
#include <unistd.h>
/* A case may take KR_CASE_SECONDS. What counts is the time the processor gave
   it: one that had to wait for other programs goes on, for KR_CASE_WAITS
   seconds at most, so that the results do not depend on how busy the machine
   is. Nor should they depend on how fast it is: of the cases of std and the
   compiler that end at all, the longest takes a twelfth of KR_CASE_SECONDS,
   without optimization. */
#define KR_CASE_SECONDS 2 /* as in ktest_ends */
#define KR_CASE_WAITS 8
static int ktest_case_waits = 0;
static int64_t ktest_cpu_ms(void) { struct timespec t; clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &t); return (int64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000; }
static void ktest_say(const char *s) { ssize_t w = write(1, s, strlen(s)); (void)w; }
static void ktest_say_u(uint64_t v) { char t[24]; int k = sizeof t - 1; t[k] = 0; do { t[--k] = (char)('0' + v % 10); v /= 10; } while (v); ktest_say(t + k); }
/* The case at hand did not end. That says nothing about the contract, so the
   tests go on after it, but in a new process: this one may be inside malloc
   or stdio. `kei` runs the harness again, without the functions that have a
   result, and hands back "resume" (ktest_go_on). (Called in a signal
   handler.) */
static void ktest_give_up(int end) {
    if (ktest_row == KTEST_INPUT) { ktest_say("\t,\"timeout\":true}\n"); _exit(124); }
    if (ktest_shrinking) _exit(124);
    ktest_say("{\"fn\":\""); ktest_say(ktest_fn->name);
    if (ktest_making || ktest_fn->outputs) {
        ktest_say("\",\"status\":\"timeout\",\"tests\":"); ktest_say_u(ktest_now.tests);
        ktest_say(",\"discarded\":"); ktest_say_u(ktest_now.discarded); ktest_say(ktest_ends[end]); ktest_say("}\n");
        _exit(124);
    }
    ktest_now.end = (uint64_t)end + 1;
    ktest_now.spent += (uint64_t)(ktest_case_cpu - ktest_since);
    uint64_t at[sizeof ktest_now / sizeof(uint64_t)]; memcpy(at, &ktest_now, sizeof at);
    ktest_say("\",\"resume\":\"");
    for (size_t i = 0; i < sizeof at / sizeof at[0]; i++) { ktest_say_u(at[i]); ktest_say(" "); }
    ktest_say("\"}\n");
    _exit(124);
}
static void ktest_no_memory(void) { ktest_give_up(KTEST_MEMORY); }
static void ktest_on_alarm(int sig) {
    (void)sig;
    if (ktest_case_waits < KR_CASE_WAITS && ktest_cpu_ms() - ktest_case_cpu < KR_CASE_SECONDS * 900) { ktest_case_waits++; alarm(1); return; }
    ktest_give_up(KTEST_TIME);
}
static void ktest_arm(void) {
    static bool installed = false;
    if (!installed) { struct sigaction sa; memset(&sa, 0, sizeof sa); sa.sa_handler = ktest_on_alarm; sa.sa_flags = SA_RESTART | SA_ONSTACK; sigemptyset(&sa.sa_mask); sigaction(SIGALRM, &sa, 0); installed = true; }
    ktest_case_waits = 0;
    ktest_case_cpu = ktest_cpu_ms();
    alarm(KR_CASE_SECONDS);
}
static void ktest_disarm(void) { alarm(0); }
/* The tests run in a thread of their own, for the sake of its stack: KR_STACK
   bytes on every system, where that of the first thread depends on the
   system's limits and the linker. A case that recurses until it is used up
   touches the guard below it: without optimization even a call in tail
   position takes stack. Any other bad access is a crash.
   A number of 16 bits is a common input, and as the depth of a recursion it
   takes the whole stack where a call takes more than 512 bytes, as most do.
   With 64 MB the limit was 1,024 bytes: near the size of many calls, so that
   a small change of the generated code decided whether such a case ended at
   once or went on to do the work of all those levels. */
#define KR_STACK ((size_t)32 << 20)
#define KR_GUARD ((size_t)1 << 20)
static char *ktest_guard = 0;
static void ktest_on_segv(int sig, siginfo_t *si, void *context) {
    (void)context;
    char *at = (char *)si->si_addr;
    if (at >= ktest_guard && at < ktest_guard + KR_GUARD) ktest_give_up(KTEST_STACK);
    signal(sig, SIG_DFL); /* the access happens again */
}
static void *ktest_thread(void *p) {
    static char own[1 << 16]; /* the handler's stack */
    stack_t st; memset(&st, 0, sizeof st); st.ss_sp = own; st.ss_size = sizeof own;
    if (sigaltstack(&st, 0) == 0) {
        struct sigaction sa; memset(&sa, 0, sizeof sa); sa.sa_sigaction = ktest_on_segv; sa.sa_flags = SA_SIGINFO | SA_ONSTACK; sigemptyset(&sa.sa_mask);
        sigaction(SIGSEGV, &sa, 0); sigaction(SIGBUS, &sa, 0);
    }
    struct ktest_start *s = p;
    s->status = ktest_main(s);
    return 0;
}
/* Runs the tests; the program's exit status. Without the memory or the
   thread, they run in the first thread, on the stack that it has. */
static int ktest_run(struct ktest_start s) {
    pthread_attr_t a; pthread_t t; sigset_t alarms;
    kei_on_no_memory = ktest_no_memory;
    char *m = mmap(0, KR_GUARD + KR_STACK, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0);
    if (m == MAP_FAILED || mprotect(m, KR_GUARD, PROT_NONE) != 0) return ktest_main(&s);
    ktest_guard = m;
    if (pthread_attr_init(&a) != 0 || pthread_attr_setstack(&a, m + KR_GUARD, KR_STACK) != 0 || pthread_create(&t, &a, ktest_thread, &s) != 0) return ktest_main(&s);
    /* the alarm of a case is for the thread that runs it: what the handler
       reports would otherwise change while it reads it */
    sigemptyset(&alarms); sigaddset(&alarms, SIGALRM); pthread_sigmask(SIG_BLOCK, &alarms, 0);
    pthread_join(t, 0);
    return s.status;
}
#else
static int64_t ktest_cpu_ms(void) { return 0; }
static int ktest_run(struct ktest_start s) { return ktest_main(&s); }
static void ktest_arm(void) { }
static void ktest_disarm(void) { }
#endif

/* Counts a case by what it gave: false if it is left out. */
static bool ktest_count(int gave) {
    if (gave == KTEST_PASS || gave == KTEST_FAIL) { ktest_now.tests++; return true; }
    if (gave == KTEST_DISCARD) ktest_now.discarded++;
    if (gave == KTEST_UNCHECKED) ktest_now.unchecked++;
    return false;
}

/* Runs the input `a`: calls the function, or with `--outputs` calls it and
   prints the row of the case. A precondition that cannot be computed (an
   index out of range) is not met. */
static int ktest_try(const struct ktest_fn *f, const void *a) {
    kei_spec_open = 0;
    ktest_in_pre = true;
    if (setjmp(kei_jb)) {
        kei_testing = 0; ktest_disarm();
        if (kei_fail_lost) return KTEST_UNCHECKED;
        return ktest_in_pre ? KTEST_DISCARD : KTEST_FAIL;
    }
    ktest_arm();
    kei_testing = 1;
    int r = KTEST_PASS;
    if (!f->may(a)) r = kei_spec_ovf ? KTEST_UNCHECKED : KTEST_DISCARD;
    ktest_in_pre = false;
    if (r == KTEST_PASS) f->call(a);
    kei_testing = 0; ktest_disarm();
    return r == KTEST_PASS && kei_spec_open ? KTEST_UNCHECKED : r;
}

/* The first inputs of a function: its seeds, then those handed over as text
   (counterexamples and saved regressions that are not all scalars). */
static uint64_t ktest_firsts(const struct ktest_fn *f) {
    const char *pos = ktest_inputs; uint64_t n = f->nseeds;
    while (ktest_input_next(f->name, &pos)) n++;
    return n;
}
static int ktest_first(const struct ktest_fn *f, uint64_t k, void *a) {
    if (k < f->nseeds) { memcpy(a, (const char *)f->seeds + k * f->size, f->size); return 1; }
    const char *pos = ktest_inputs, *l = 0;
    for (uint64_t j = f->nseeds; j <= k; j++) l = ktest_input_next(f->name, &pos);
    return l && f->read(l, a);
}

static void ktest_status(const char *status) {
    printf("{\"fn\":\"%s\",\"status\":\"%s\",\"tests\":%llu,\"discarded\":%llu", ktest_fn->name, status, (unsigned long long)ktest_now.tests, (unsigned long long)ktest_now.discarded);
}
/* The input `a` failed. */
static void ktest_failure(const struct ktest_fn *f, const void *a, uint64_t firsts) {
    ktest_status("fail");
    printf(",\"seed_index\":%lld,\"line\":%d,\"message\":", ktest_now.it < firsts ? (long long)ktest_now.it : -1LL, kei_fail_line);
    ktest_json_str(kei_fail_msg); printf(",\"input\":"); f->print(a); printf("}\n");
}
/* Makes `a`, which fails, one step smaller, if a smaller input fails too. */
static bool ktest_shrink(const struct ktest_fn *f, void *a, void *b) {
    for (int i = 0; i < f->params; i++)
        for (int k = 0; k < 4096; k++) {
            memcpy(b, a, f->size); ktest_bad = 0;
            if (!f->smaller(a, i, k, b)) break;
            if (!ktest_bad && ktest_try(f, b) == KTEST_FAIL) { memcpy(a, b, f->size); return true; }
        }
    return false;
}

/* Makes the next small or random input. */
static void ktest_make(const struct ktest_fn *f, bool small, uint64_t code, void *a) {
    ktest_bad = 0; ktest_making = true;
    if (small) { ktest_enum = 1; ktest_code = code; f->make(a); ktest_enum = 0; }
    else { ktest_now.state = ktest_state; f->make(a); }
    ktest_making = false;
}

/* Whether `f` is tested in this run: the arguments name the functions that
   have a result, and "FN=.." says where the tests of FN go on. */
static bool ktest_begin(const struct ktest_fn *f, const struct ktest_start *s) {
    size_t n = strlen(f->name);
    ktest_fn = f; ktest_state = s->seed; ktest_tame = 0; memset(&ktest_now, 0, sizeof ktest_now);
    ktest_since = ktest_case_cpu = ktest_cpu_ms();
    for (int i = 1; i < s->argc; i++) {
        const char *w = s->argv[i];
        if (strncmp(w, f->name, n) != 0) continue;
        if (w[n] == 0) return false;
        if (w[n] != '=') continue;
        uint64_t at[sizeof ktest_now / sizeof(uint64_t)]; char *p = s->argv[i] + n + 1;
        for (size_t k = 0; k < sizeof at / sizeof at[0]; k++) at[k] = strtoull(p, &p, 10);
        memcpy(&ktest_now, at, sizeof at);
    }
    return true;
}

/* Such an input mostly has a large number in it. So after a slow case, one that
   ran out of memory, which takes about as long, or KR_BIG that ran out of
   stack, the random numbers are at most 1,000, and after the second slow case at most 10: for some functions, like
   a Fibonacci number by its definition, each step doubles the work. */
#define KR_BIG 10
static void ktest_choose(void) { ktest_tame = ktest_now.slow > 1 ? 2 : ktest_now.slow > 0 || ktest_now.full > 0 || ktest_now.big >= KR_BIG; }
/* Goes on after the case that ended the last process: makes its input again
   and says what it was. The tests of the function end here (false) after more
   than KEI_SLOW_CASES slow cases, or when many of its cases do not end even
   with small numbers. */
static bool ktest_go_on(const struct ktest_fn *f, uint64_t firsts, void *a) {
    struct ktest_loop *now = &ktest_now;
    const char *end = ktest_ends[now->end - 1], *slow = getenv("KEI_SLOW_CASES");
    ktest_choose();
    if (now->it < firsts) ktest_first(f, now->it, a);
    else { ktest_state = now->state; ktest_make(f, !now->random, now->code - 1, a); }
    if (!now->told) printf("{\"fn\":\"%s\",\"replay\":%llu,\"status\":\"timeout\"%s}\n", f->name, (unsigned long long)now->it, end);
    if (now->end - 1 == KTEST_TIME) now->slow++; else now->big++;
    if (now->end - 1 == KTEST_MEMORY) now->full++;
    now->end = 0; now->it++;
    ktest_choose();
    bool over = now->slow > (slow ? strtoull(slow, 0, 10) : 0) || (now->big >= 2 * KR_BIG && now->big * 4 > now->tests);
    if (over) { ktest_status("timeout"); printf(",\"input\":"); }
    else printf("{\"fn\":\"%s\",\"passed_over\":", f->name);
    f->print(a); printf("%s}\n", end);
    f->drop(a);
    return !over;
}

/* The cases of a function may take 10 seconds in all, and KR_MEAN_MS each on
   average where there are more than a thousand, which is much longer than most take. Some functions take long
   even for small inputs, such as the moves of a tower of ten discs: they are
   reported with the cases so far. */
#define KR_MEAN_MS 10
static uint64_t ktest_spent(void) { return ktest_now.spent + (uint64_t)(ktest_case_cpu - ktest_since); }
static bool ktest_long(const struct ktest_fn *f) { return ktest_spent() >= (f->cases > 1000 ? f->cases : 1000) * KR_MEAN_MS; }

/* The tests of one function; 1 when one failed. */
static int ktest_test(const struct ktest_fn *f, const struct ktest_start *s) {
    static const char *const statuses[] = { "pass", "fail", "discard", "unreadable", "unchecked" };
    struct ktest_loop *now = &ktest_now;
    if (!ktest_begin(f, s)) return 0;
    printf("{\"at\":\"%s\"}\n", f->name);
    const uint64_t firsts = ktest_firsts(f);
    void *a = malloc(f->size), *b = malloc(f->size);
    if (!a || !b) kei_no_memory();
    if (now->end && !ktest_go_on(f, firsts, a)) { free(a); free(b); return 0; }
    /* KEI_REPLAY (`kei verify`, roadmap X2): say of each first input what it
       gave, whatever the others do */
    for (; getenv("KEI_REPLAY") && !now->told && now->it < firsts; now->it++) {
        int r = ktest_first(f, now->it, a) ? ktest_try(f, a) : KTEST_UNREADABLE;
        printf("{\"fn\":\"%s\",\"replay\":%llu,\"status\":\"%s\",\"line\":%d,\"message\":", f->name, (unsigned long long)now->it, statuses[r], r == KTEST_FAIL ? kei_fail_line : 0);
        ktest_json_str(r == KTEST_FAIL ? kei_fail_msg : ""); printf("}\n");
        if (r == KTEST_FAIL && !now->failing) now->failing = now->it + 1;
        if (!now->failing) ktest_count(r); /* else when it is run again */
    }
    if (now->failing) now->it = now->failing - 1;
    now->failing = 0; now->told = 1;
    /* the first inputs, then small ones in order, then random ones */
    bool out_of_time = false;
    for (; now->tests < f->cases; now->it++) {
        bool small = false;
        if ((out_of_time = ktest_long(f))) break;
        /* a contract that says nothing of so many inputs, small ones first,
           says nothing of any */
        if (now->unchecked >= 300 && now->tests == 0) break;
        if (now->it < firsts) {
            /* a seed of the solver mostly has a large number, too */
            if (ktest_tame > 1 && now->it >= f->nsaved && now->it < f->nseeds) continue;
            if (!ktest_first(f, now->it, a)) continue;
        } else if (!now->random && now->tests * 2 < f->cases && now->code < KR_ENUM_CODES && now->idle < 1024) {
            /* at most half of the cases (roadmap X11). A long run of codes
               that run nothing means that there are no more small inputs, or
               that they do not meet the precondition. */
            now->idle++;
            ktest_make(f, true, now->code++, a);
            if (ktest_code || ktest_bad) { f->drop(a); continue; }
            small = true;
        } else {
            const uint64_t left_out = now->discarded + now->unchecked + now->unmade;
            if (!now->random) { now->random = 1; now->before = left_out; }
            if (left_out - now->before >= f->cases * 20) break;
            ktest_make(f, false, 0, a);
            if (ktest_bad) {
                /* each of these took 1,000 tries */
                now->unmade++; f->drop(a);
                if (now->unmade >= 20 && now->unmade > now->tests) break;
                continue;
            }
        }
        int r = ktest_try(f, a);
        bool counts = ktest_count(r);
        if (r == KTEST_FAIL) {
            ktest_failure(f, a, firsts);
            /* each smaller one is reported too, as the next may not end */
            ktest_shrinking = true;
            for (int step = 0; step < 2000 && ktest_shrink(f, a, b); step++) ktest_failure(f, a, firsts);
            ktest_shrinking = false;
            free(a); free(b);
            return 1;
        }
        if (small && counts) { now->small++; now->idle = 0; }
        f->drop(a);
    }
    free(a); free(b);
    ktest_status(now->tests >= f->cases ? "pass" : now->tests >= 100 || now->tests * 2 >= f->cases ? "weak" : "gave_up");
    printf(",\"enumerated\":%llu", (unsigned long long)now->small);
    if (now->unchecked) printf(",\"unchecked\":%llu", (unsigned long long)now->unchecked);
    if (now->unmade) printf(",\"unmade\":%llu", (unsigned long long)now->unmade);
    if (now->slow + now->big) printf(",\"stopped\":%llu", (unsigned long long)(now->slow + now->big));
    if (out_of_time) printf(",\"seconds\":%llu", (unsigned long long)(ktest_spent() / 1000));
    printf("}\n");
    return 0;
}

/* `--outputs NAME..` (roadmap X9): what a named function returns for its
   seeds and then for random inputs, a row each. */
static int ktest_outputs(const struct ktest_fn *f, const struct ktest_start *s) {
    if (ktest_begin(f, s)) return 0;
    ktest_out_mode = true;
    void *a = malloc(f->size);
    if (!a) kei_no_memory();
    for (uint64_t i = 0, ran = 0, unmade = 0; ran < f->cases && i < f->cases * 20 && (unmade < 20 || unmade <= ran); i++) {
        if (i >= f->nseeds) ktest_make(f, false, 0, a); else { ktest_bad = 0; ktest_first(f, i, a); }
        printf("{\"fn\":\"%s\",\"i\":%llu", f->name, (unsigned long long)i);
        ktest_row = KTEST_NOTHING;
        if (ktest_bad) unmade++; else ktest_try(f, a);
        if (ktest_row == KTEST_NOTHING) printf(",\"discard\":true");
        else ran++;
        if (ktest_row == KTEST_INPUT) { printf("\t,\"fail\":"); ktest_json_str(kei_fail_msg); }
        printf("}\n");
        f->drop(a);
    }
    free(a);
    return 0;
}

static int ktest_main(const struct ktest_start *s) {
    static char lines[65536];
    setvbuf(stdout, lines, _IOLBF, sizeof lines);
    ktest_inputs_load();
    int failed = 0;
    for (const struct ktest_fn *const *f = s->fns; *f; f++) failed |= (*f)->outputs ? ktest_outputs(*f, s) : ktest_test(*f, s);
    return failed;
}
