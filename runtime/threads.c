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
    int own; /* runs on a thread of its own (it may block on a channel) */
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

/* ---- channels (roadmap C2): a bounded FIFO between the tasks of a scope.
   Only tasks send. A channel counts the tasks holding its send end and its
   receivers (the tasks holding its receive end, and the scope body until
   the body ends): `recv` on an empty channel with no sender left returns 0
   (None), and `send` with no receiver left returns 0 (false), so neither
   side can wait for ever on a partner that is gone. Values are moved in and
   out (the caller unshares them first), so RC stays non-atomic.
   A task that holds a channel end may block, so it runs on a thread of its
   own rather than in the pool (a blocked pool worker could starve the task
   it waits for); this uses pthreads on every platform, Windows included. */
#include <pthread.h>
typedef struct kei_chan {
    int64_t cap, head, len, esz;
    unsigned char *buf;
    int senders, receivers, body;
    void (*drop)(void *);
    pthread_mutex_t mu;
    pthread_cond_t can_recv, can_send;
} kei_chan;
static void kei_chan_init(kei_chan *c, int64_t cap, int64_t esz, void (*drop)(void *)) {
    c->cap = cap;
    c->head = c->len = 0;
    c->esz = esz;
    c->buf = (unsigned char *)malloc((size_t)(cap * esz));
    if (!c->buf) { fputs("kei: out of memory\n", stderr); exit(102); }
    c->senders = 0;
    c->receivers = 1; /* the scope body */
    c->body = 1;
    c->drop = drop;
    pthread_mutex_init(&c->mu, 0);
    pthread_cond_init(&c->can_recv, 0);
    pthread_cond_init(&c->can_send, 0);
}
static void kei_chan_add(kei_chan *c, int sender) {
    pthread_mutex_lock(&c->mu);
    if (sender) c->senders++; else c->receivers++;
    pthread_mutex_unlock(&c->mu);
}
static void kei_chan_leave(kei_chan *c, int sender) {
    pthread_mutex_lock(&c->mu);
    if (sender) { if (--c->senders == 0) pthread_cond_broadcast(&c->can_recv); }
    else if (--c->receivers == 0) pthread_cond_broadcast(&c->can_send);
    pthread_mutex_unlock(&c->mu);
}
/* The scope body is done receiving (it ends, or returns from inside). */
static void kei_chan_body_done(kei_chan *c) {
    pthread_mutex_lock(&c->mu);
    if (c->body) { c->body = 0; if (--c->receivers == 0) pthread_cond_broadcast(&c->can_send); }
    pthread_mutex_unlock(&c->mu);
}
/* Moves the value at v into the channel, waiting while it is full; 0 (the
   value not taken: the caller releases it) when no receiver is left. */
static bool kei_chan_send(kei_chan *c, const void *v) {
    pthread_mutex_lock(&c->mu);
    while (c->len == c->cap && c->receivers > 0) pthread_cond_wait(&c->can_send, &c->mu);
    if (c->receivers == 0) { pthread_mutex_unlock(&c->mu); return false; }
    memcpy(c->buf + ((c->head + c->len) % c->cap) * c->esz, v, (size_t)c->esz);
    c->len++;
    pthread_cond_signal(&c->can_recv);
    pthread_mutex_unlock(&c->mu);
    return true;
}
/* Moves the oldest value into out, waiting while the channel is empty and a
   sender is left; 0 when it is empty and every sender has finished. */
static bool kei_chan_recv(kei_chan *c, void *out) {
    pthread_mutex_lock(&c->mu);
    while (c->len == 0 && c->senders > 0) pthread_cond_wait(&c->can_recv, &c->mu);
    if (c->len == 0) { pthread_mutex_unlock(&c->mu); return false; }
    memcpy(out, c->buf + c->head * c->esz, (size_t)c->esz);
    c->head = (c->head + 1) % c->cap;
    c->len--;
    pthread_cond_signal(&c->can_send);
    pthread_mutex_unlock(&c->mu);
    return true;
}
/* After every task of the scope has finished: release what is left. */
static void kei_chan_free(kei_chan *c) {
    if (c->drop) for (int64_t i = 0; i < c->len; i++) c->drop(c->buf + ((c->head + i) % c->cap) * c->esz);
    free(c->buf);
    pthread_mutex_destroy(&c->mu);
    pthread_cond_destroy(&c->can_recv);
    pthread_cond_destroy(&c->can_send);
}
/* Tasks with a channel end: one thread each, joined by kei_task_wait. */
typedef struct kei_own { kei_task *t; pthread_t th; } kei_own;
static void *kei_own_main(void *arg) {
    kei_task *t = (kei_task *)arg;
    t->run(t);
    return 0;
}
static void kei_task_spawn_own(kei_task *t, pthread_t *th) {
    kei_threads_start();
    t->own = 1;
    t->state = 1;
    t->next = 0;
    pthread_attr_t at;
    pthread_attr_init(&at);
    pthread_attr_setstacksize(&at, (size_t)64 << 20);
    if (pthread_create(th, &at, kei_own_main, t) != 0) { fputs("kei: cannot start a thread\n", stderr); exit(104); }
    pthread_attr_destroy(&at);
}
static int kei_task_join_own(kei_task *t, pthread_t *th) {
    if (t->state == 1) { pthread_join(*th, 0); t->state = 2; }
    return 1;
}
