#define KEI_THREADS 1
#include "base.c"
#include "threads.c"
typedef struct { kei_task t; int64_t seed; kei_arr *out; int64_t sum; } job;
static void run_job(kei_task *tt) {
    job *j = (job *)tt;
    kei_arr *s = KEI_LIT("", 0);
    kei_arr *xs = kei_arr_alloc(0, 8, 0);
    for (int64_t i = 0; i < 2000; i++) {
        kei_arr *b = kei_str_byte('a' + (j->seed + i) % 26, 0);
        kei_str_append(&s, b, 0);
        kei_release(b, 0);
        kei_str_append(&s, KEI_LIT("xy", 2), 0);
        kei_arr *n = kei_str_of_int(i * j->seed);
        kei_str_append(&s, n, 0);
        kei_release(n, 0);
        int64_t v = i * j->seed;
        kei_push(&xs, &v, 0, 0);
    }
    int64_t sum = 0;
    for (int64_t i = 0; i < xs->len; i++) sum += ((int64_t *)xs->data)[i];
    kei_release(xs, 0);
    j->out = s; j->sum = sum;
}
int main(void) {
    kei_threads_start();
    enum { N = 64 };
    for (int round = 0; round < 50; round++) {
        kei_scope sc = {0};
        job js[N];
        for (int i = 0; i < N; i++) { memset(&js[i], 0, sizeof js[i]); js[i].t.run = run_job; js[i].t.scope = &sc; js[i].seed = i + 1; kei_task_spawn(&js[i].t); }
        if (round % 7 == 3) kei_scope_cancel(&sc);
        int64_t total = 0; int ran = 0;
        for (int i = 0; i < N; i++) if (kei_task_wait(&js[i].t)) { ran++; total += js[i].sum; total += js[i].out->len; kei_release(js[i].out, 0); }
        if (round % 7 != 3) { int64_t want = 0; for (int i = 0; i < N; i++) { want += (int64_t)(i+1) * 1999 * 2000 / 2; } if (ran != N) { printf("ran %d\n", ran); return 1; } (void)want; }
        if (round == 0 || round == 3) printf("round %d ran=%d total=%lld\n", round, ran, (long long)total);
    }
    puts("ok");
    return 0;
}
