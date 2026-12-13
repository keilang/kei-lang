/* ---- structured concurrency (`scope`): a pool of worker threads.
   A task runs a pure function on values moved to it; `kei_task_wait`
   returns once it has finished. A task that has not started when it is
   awaited runs on the awaiting thread, so a thread blocked in a wait only
   waits for tasks that are running elsewhere: nested scopes cannot
   deadlock. Cancelling a scope skips its tasks that have not started.
   Without pthreads (Windows for now) every task runs when it is awaited. */
typedef struct kei_scope { int cancelled; } kei_scope;
typedef struct kei_task {
    void (*run)(struct kei_task *);
    kei_scope *scope;
    struct kei_task *next;
    int state; /* 0 queued, 1 running, 2 done, 3 skipped (cancelled) */
} kei_task;
/* Make every buffer reachable from `a` (one reference, consumed) owned by
   the result alone, copying the shared ones, so that the value can move to
   another thread. Immortal buffers are shared freely: with KEI_THREADS
   their counts are never written. */
static kei_arr *kei_unshare(kei_arr *a, void (*share_elem)(void *), void (*unshare_elem)(void *)) {
    if (a->rc >= KEI_IMMORTAL_RC) return a;
    a = kei_unique(a, share_elem, 0);
    if (unshare_elem) for (int64_t i = 0; i < a->len; i++) unshare_elem(a->data + i * a->esz);
    return a;
}
static void kei_task_exec(kei_task *t) {
    if (t->scope->cancelled) { t->state = 3; return; }
    t->run(t);
}
#if defined(_WIN32) || !defined(KEI_THREADS)
static void kei_threads_start(void) {}
static void kei_task_spawn(kei_task *t) { t->state = 0; t->next = 0; }
static int kei_task_wait(kei_task *t) {
    if (t->state == 0) { t->state = 1; kei_task_exec(t); if (t->state == 1) t->state = 2; }
    return t->state == 2;
}
static void kei_scope_cancel(kei_scope *s) { s->cancelled = 1; }
#else
#include <pthread.h>
#include <unistd.h>
static pthread_mutex_t kei_tq_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t kei_tq_work = PTHREAD_COND_INITIALIZER;
static pthread_cond_t kei_tq_done = PTHREAD_COND_INITIALIZER;
static kei_task *kei_tq_head = 0, *kei_tq_tail = 0;
static pthread_once_t kei_tq_once = PTHREAD_ONCE_INIT;
/* Runs `t`, which the caller took off the queue (state 1). */
static void kei_task_run_taken(kei_task *t) {
    int cancelled;
    pthread_mutex_lock(&kei_tq_mu);
    cancelled = t->scope->cancelled;
    pthread_mutex_unlock(&kei_tq_mu);
    int st = 2;
    if (cancelled) st = 3; else t->run(t);
    pthread_mutex_lock(&kei_tq_mu);
    t->state = st;
    pthread_cond_broadcast(&kei_tq_done);
    pthread_mutex_unlock(&kei_tq_mu);
}
static void kei_tq_unlink(kei_task *t) {
    kei_task **pp = &kei_tq_head, *prev = 0;
    while (*pp && *pp != t) { prev = *pp; pp = &(*pp)->next; }
    if (*pp) { *pp = t->next; if (kei_tq_tail == t) kei_tq_tail = prev; }
}
static void *kei_worker(void *arg) {
    (void)arg;
    pthread_mutex_lock(&kei_tq_mu);
    for (;;) {
        while (!kei_tq_head) pthread_cond_wait(&kei_tq_work, &kei_tq_mu);
        kei_task *t = kei_tq_head;
        kei_tq_head = t->next;
        if (!kei_tq_head) kei_tq_tail = 0;
        t->state = 1;
        pthread_mutex_unlock(&kei_tq_mu);
        kei_task_run_taken(t);
        pthread_mutex_lock(&kei_tq_mu);
    }
    return 0;
}
static void kei_tq_init(void) {
    /* the immortal one-byte strings are filled in before any second thread
       exists, so that no two threads write them */
    for (int b = 0; b < 256; b++) kei_byte_str((unsigned char)b);
    long n = sysconf(_SC_NPROCESSORS_ONLN);
    if (n < 1) n = 1;
    if (n > 256) n = 256;
    for (long i = 0; i < n; i++) {
        pthread_t th;
        pthread_attr_t at;
        pthread_attr_init(&at);
        pthread_attr_setstacksize(&at, (size_t)64 << 20);
        pthread_attr_setdetachstate(&at, PTHREAD_CREATE_DETACHED);
        if (pthread_create(&th, &at, kei_worker, 0) != 0) { pthread_attr_destroy(&at); break; }
        pthread_attr_destroy(&at);
    }
}
static void kei_threads_start(void) { pthread_once(&kei_tq_once, kei_tq_init); }
static void kei_task_spawn(kei_task *t) {
    /* property tests catch failures with longjmp, which cannot cross
       threads: there, tasks run when they are awaited */
    if (kei_testing) { t->state = 0; t->next = 0; return; }
    kei_threads_start();
    pthread_mutex_lock(&kei_tq_mu);
    t->state = 0;
    t->next = 0;
    if (kei_tq_tail) kei_tq_tail->next = t; else kei_tq_head = t;
    kei_tq_tail = t;
    pthread_cond_signal(&kei_tq_work);
    pthread_mutex_unlock(&kei_tq_mu);
}
/* Waits for `t`; 1 if it ran, 0 if its scope was cancelled before it started. */
static int kei_task_wait(kei_task *t) {
    pthread_mutex_lock(&kei_tq_mu);
    if (t->state == 0) {
        kei_tq_unlink(t);
        t->state = 1;
        pthread_mutex_unlock(&kei_tq_mu);
        kei_task_run_taken(t);
        pthread_mutex_lock(&kei_tq_mu);
    }
    while (t->state == 1) pthread_cond_wait(&kei_tq_done, &kei_tq_mu);
    int ran = t->state == 2;
    pthread_mutex_unlock(&kei_tq_mu);
    return ran;
}
static void kei_scope_cancel(kei_scope *s) {
    pthread_mutex_lock(&kei_tq_mu);
    s->cancelled = 1;
    pthread_mutex_unlock(&kei_tq_mu);
}
#endif
