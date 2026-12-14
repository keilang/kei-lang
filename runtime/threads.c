/* ---- structured concurrency (`scope`): a pool of worker threads.
   A task runs a pure function on values moved to it; `kei_task_wait`
   returns once it has finished. A task that has not started when it is
   awaited runs on the awaiting thread, so a thread blocked in a wait only
   waits for tasks that are running elsewhere: nested scopes cannot
   deadlock. Cancelling a scope skips its tasks that have not started.
   Without pthreads (Windows for now) every task runs when it is awaited. */
#include <pthread.h>
#include <errno.h>
#include <time.h>
/* live: tasks started without a handle that have not returned (roadmap C3) */
typedef struct kei_scope { int cancelled; int live; } kei_scope;
typedef struct kei_task {
    void (*run)(struct kei_task *);
    kei_scope *scope;
    struct kei_task *next;
    int state; /* 0 queued, 1 running, 2 done, 3 skipped (cancelled) */
    int own; /* runs on a thread of its own (it may block on a channel) */
    int detached; /* started without a handle: its thread frees the record */
} kei_task;
static int kei_task_join_own(kei_task *t);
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
/* unshares a string element of an array (for `[Str]` and fields of that type) */
static void kdu_str(void *p) { *(kei_arr **)p = kei_unshare(*(kei_arr **)p, 0, 0); }
static void kei_task_exec(kei_task *t) {
    /* a task on a thread of its own may cancel the scope meanwhile */
    if (__atomic_load_n(&t->scope->cancelled, __ATOMIC_SEQ_CST)) { t->state = 3; return; }
    t->run(t);
}
#if defined(_WIN32) || !defined(KEI_THREADS)
static void kei_threads_start(void) {}
static void kei_task_spawn(kei_task *t) { t->state = 0; t->next = 0; }
static int kei_task_wait(kei_task *t) {
    if (t->own) return kei_task_join_own(t);
    if (t->state == 0) { t->state = 1; kei_task_exec(t); if (t->state == 1) t->state = 2; }
    return t->state == 2;
}
static void kei_scope_cancel(kei_scope *s) { __atomic_store_n(&s->cancelled, 1, __ATOMIC_SEQ_CST); }
#else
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
    if (t->own) return kei_task_join_own(t);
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
   it waits for); this uses pthreads on every platform, Windows included.

   Deadlocks: tasks can still wait for each other in a cycle (a producer
   waits for room while the body waits for the producer to finish). Every
   channel and every thread that can wait on one is guarded by one lock, so
   when the last such thread starts to wait and no waiting thread could go
   on, the program stops with exit status 105 instead of hanging. Pool
   tasks never wait on channels and always finish, so they do not count. */
static pthread_mutex_t kei_ch_mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t kei_own_exit = PTHREAD_COND_INITIALIZER;
typedef struct kei_chan {
    int64_t cap, head, len, esz;
    unsigned char *buf;
    int senders, receivers, body, body_send; /* body: the scope body still
        receives; body_send: it may still start tasks that send */
    int wait_send, wait_recv; /* threads waiting for room / for a value */
    void (*drop)(void *);
    pthread_cond_t can_recv, can_send;
    struct kei_chan *prev, *next; /* the live channels */
} kei_chan;
/* A thread waiting for a task on a thread of its own to finish. */
/* A thread waiting for a task on a thread of its own to finish (t), or for
   the tasks a scope started without a handle (s). */
typedef struct kei_jwait { kei_task *t; kei_scope *s; struct kei_jwait *next; } kei_jwait;
static kei_chan *kei_chans = 0;
static kei_jwait *kei_jwaits = 0;
/* threads waiting in a `select` sleep on one condition, woken whenever a
   channel changes */
static pthread_cond_t kei_sel_cv;
static int kei_sel_waiting = 0;
static void kei_sel_wake(void) { if (kei_sel_waiting) pthread_cond_broadcast(&kei_sel_cv); }
/* threads that may wait on a channel or a task (the main thread and the
   tasks with channel ends), and how many of them are waiting */
static int kei_dl_live = 1, kei_dl_blocked = 0;
static void kei_dl_check(void) {
    if (kei_dl_blocked < kei_dl_live) return;
    for (kei_chan *c = kei_chans; c; c = c->next) {
        if (c->wait_send && (c->len < c->cap || c->receivers == 0)) return;
        if (c->wait_recv && (c->len > 0 || c->senders == 0)) return;
    }
    for (kei_jwait *w = kei_jwaits; w; w = w->next)
        if (w->t ? w->t->state != 1 : w->s->live == 0) return;
    fputs("kei: deadlock: every task is waiting on a channel or on another task\n", stderr);
    for (kei_chan *c = kei_chans; c; c = c->next)
        if (c->wait_recv && c->body_send) {
            fputs("  a channel stays open while the scope body can still pass it to a task: it closes only after the\n"
                  "  body's last statement that does (make the channel inside the loop, or count the values to receive)\n", stderr);
            break;
        }
    exit(105);
}
/* Waits on cv (kei_ch_mu held), stopping the program on a deadlock. */
static void kei_ch_wait(pthread_cond_t *cv) {
    kei_dl_blocked++;
    kei_dl_check();
    pthread_cond_wait(cv, &kei_ch_mu);
    kei_dl_blocked--;
}
static void kei_chan_init(kei_chan *c, int64_t cap, int64_t esz, void (*drop)(void *)) {
    c->cap = cap;
    c->head = c->len = 0;
    c->esz = esz;
    /* a capacity whose buffer size overflows is as impossible as one that
       does not fit in memory */
    if (cap < 1 || esz < 1 || cap > INT64_MAX / esz || (uint64_t)(cap * esz) > (uint64_t)SIZE_MAX) {
        fputs("kei: out of memory\n", stderr);
        exit(102);
    }
    c->buf = (unsigned char *)malloc((size_t)(cap * esz));
    if (!c->buf) { fputs("kei: out of memory\n", stderr); exit(102); }
    c->senders = 1; /* until the body has started its sending tasks */
    c->body_send = 1;
    c->receivers = 1; /* the scope body */
    c->body = 1;
    c->wait_send = c->wait_recv = 0;
    c->drop = drop;
    pthread_cond_init(&c->can_recv, 0);
    pthread_cond_init(&c->can_send, 0);
    pthread_mutex_lock(&kei_ch_mu);
    c->prev = 0;
    c->next = kei_chans;
    if (kei_chans) kei_chans->prev = c;
    kei_chans = c;
    pthread_mutex_unlock(&kei_ch_mu);
}
static void kei_chan_add(kei_chan *c, int sender) {
    pthread_mutex_lock(&kei_ch_mu);
    if (sender) c->senders++; else c->receivers++;
    pthread_mutex_unlock(&kei_ch_mu);
}
static void kei_chan_leave(kei_chan *c, int sender) {
    pthread_mutex_lock(&kei_ch_mu);
    if (sender) { if (--c->senders == 0) pthread_cond_broadcast(&c->can_recv); }
    else if (--c->receivers == 0) pthread_cond_broadcast(&c->can_send);
    kei_sel_wake();
    pthread_mutex_unlock(&kei_ch_mu);
}
/* The scope body passes the channel to no more tasks: once the tasks that
   send have returned, the channel closes (kei_ch_mu held). */
static void kei_chan_body_spawned_locked(kei_chan *c) {
    if (c->body_send) { c->body_send = 0; if (--c->senders == 0) pthread_cond_broadcast(&c->can_recv); }
}
static void kei_chan_body_spawned(kei_chan *c) {
    pthread_mutex_lock(&kei_ch_mu);
    kei_chan_body_spawned_locked(c);
    kei_sel_wake();
    pthread_mutex_unlock(&kei_ch_mu);
}
/* The scope body is done receiving (it ends, or returns from inside). */
static void kei_chan_body_done(kei_chan *c) {
    pthread_mutex_lock(&kei_ch_mu);
    kei_chan_body_spawned_locked(c);
    if (c->body) { c->body = 0; if (--c->receivers == 0) pthread_cond_broadcast(&c->can_send); }
    kei_sel_wake();
    pthread_mutex_unlock(&kei_ch_mu);
}
/* Moves the value at v into the channel, waiting while it is full; 0 (the
   value not taken: the caller releases it) when no receiver is left. */
static bool kei_chan_send(kei_chan *c, const void *v) {
    pthread_mutex_lock(&kei_ch_mu);
    while (c->len == c->cap && c->receivers > 0) {
        c->wait_send++;
        kei_ch_wait(&c->can_send);
        c->wait_send--;
    }
    if (c->receivers == 0) { pthread_mutex_unlock(&kei_ch_mu); return false; }
    memcpy(c->buf + ((c->head + c->len) % c->cap) * c->esz, v, (size_t)c->esz);
    c->len++;
    pthread_cond_signal(&c->can_recv);
    kei_sel_wake();
    pthread_mutex_unlock(&kei_ch_mu);
    return true;
}
/* Moves the oldest value into out, waiting while the channel is empty and a
   sender is left; 0 when it is empty and every sender has finished. */
static bool kei_chan_recv(kei_chan *c, void *out) {
    pthread_mutex_lock(&kei_ch_mu);
    while (c->len == 0 && c->senders > 0) {
        c->wait_recv++;
        kei_ch_wait(&c->can_recv);
        c->wait_recv--;
    }
    if (c->len == 0) { pthread_mutex_unlock(&kei_ch_mu); return false; }
    memcpy(out, c->buf + c->head * c->esz, (size_t)c->esz);
    c->head = (c->head + 1) % c->cap;
    c->len--;
    pthread_cond_signal(&c->can_send);
    kei_sel_wake();
    pthread_mutex_unlock(&kei_ch_mu);
    return true;
}
/* Time limits follow a clock that never jumps where the platform lets the
   condition use one (not macOS: there the wall clock). */
#if defined(__APPLE__) || defined(_WIN32)
#define KEI_SEL_CLOCK CLOCK_REALTIME
#else
#define KEI_SEL_CLOCK CLOCK_MONOTONIC
#endif
static pthread_once_t kei_sel_once = PTHREAD_ONCE_INIT;
static void kei_sel_init(void) {
    pthread_condattr_t at;
    pthread_condattr_init(&at);
#if !defined(__APPLE__) && !defined(_WIN32)
    pthread_condattr_setclock(&at, CLOCK_MONOTONIC);
#endif
    pthread_cond_init(&kei_sel_cv, &at);
    pthread_condattr_destroy(&at);
}
/* One arm of a `select`: send the value at v, or receive into v. ok says
   whether the value went (send) or came (recv). */
typedef struct { kei_chan *c; int send; void *v; bool ok; } kei_sel_arm;
/* Takes the arm if it can go on now (kei_ch_mu held). */
static bool kei_sel_try(kei_sel_arm *a) {
    kei_chan *c = a->c;
    if (a->send) {
        if (c->receivers == 0) { a->ok = false; return true; }
        if (c->len == c->cap) return false;
        memcpy(c->buf + ((c->head + c->len) % c->cap) * c->esz, a->v, (size_t)c->esz);
        c->len++;
        pthread_cond_signal(&c->can_recv);
    } else {
        if (c->len == 0) {
            if (c->senders > 0) return false;
            a->ok = false;
            return true;
        }
        memcpy(a->v, c->buf + c->head * c->esz, (size_t)c->esz);
        c->head = (c->head + 1) % c->cap;
        c->len--;
        pthread_cond_signal(&c->can_send);
    }
    kei_sel_wake();
    a->ok = true;
    return true;
}
/* Waits until one of the n arms can go on and takes it, starting from a
   random arm so that no channel is always preferred; returns its index, or
   n once ms milliseconds have passed (ms < 0: no time limit). A select
   without a time limit waits like a send or recv on each of its channels,
   so deadlock detection counts it; one with a limit always ends. */
static int kei_select(kei_sel_arm *a, int n, int64_t ms) {
    static KEI_TLS uint64_t seed;
    if (!seed) seed = (uint64_t)(uintptr_t)&seed | 1;
    seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17;
    int start = (int)(seed % (uint64_t)n);
    pthread_once(&kei_sel_once, kei_sel_init);
    struct timespec until;
    if (ms > 0) {
        clock_gettime(KEI_SEL_CLOCK, &until);
        int64_t s = ms / 1000, ns = (ms % 1000) * 1000000 + until.tv_nsec;
        until.tv_sec += (time_t)(s + ns / 1000000000);
        until.tv_nsec = (long)(ns % 1000000000);
    }
    bool expired = ms == 0;
    pthread_mutex_lock(&kei_ch_mu);
    for (;;) {
        for (int j = 0; j < n; j++) {
            int i = (start + j) % n;
            if (kei_sel_try(&a[i])) { pthread_mutex_unlock(&kei_ch_mu); return i; }
        }
        if (expired) { pthread_mutex_unlock(&kei_ch_mu); return n; }
        kei_sel_waiting++;
        if (ms < 0) {
            for (int i = 0; i < n; i++) { if (a[i].send) a[i].c->wait_send++; else a[i].c->wait_recv++; }
            kei_ch_wait(&kei_sel_cv);
            for (int i = 0; i < n; i++) { if (a[i].send) a[i].c->wait_send--; else a[i].c->wait_recv--; }
        } else if (pthread_cond_timedwait(&kei_sel_cv, &kei_ch_mu, &until) == ETIMEDOUT) {
            expired = true;
        }
        kei_sel_waiting--;
    }
}
/* The number of values in the channel now (for tests). */
static int64_t kei_chan_len(kei_chan *c) {
    pthread_mutex_lock(&kei_ch_mu);
    int64_t n = c->len;
    pthread_mutex_unlock(&kei_ch_mu);
    return n;
}
/* After every task of the scope has finished: release what is left. */
static void kei_chan_free(kei_chan *c) {
    pthread_mutex_lock(&kei_ch_mu);
    if (c->prev) c->prev->next = c->next; else kei_chans = c->next;
    if (c->next) c->next->prev = c->prev;
    pthread_mutex_unlock(&kei_ch_mu);
    if (c->drop) for (int64_t i = 0; i < c->len; i++) c->drop(c->buf + ((c->head + i) % c->cap) * c->esz);
    free(c->buf);
    pthread_cond_destroy(&c->can_recv);
    pthread_cond_destroy(&c->can_send);
}
static pthread_once_t kei_own_once = PTHREAD_ONCE_INIT;
static void kei_own_init(void) {
    /* as for the pool: the immortal one-byte strings exist before a second
       thread does */
    for (int b = 0; b < 256; b++) kei_byte_str((unsigned char)b);
}
/* The buffers this thread kept for reuse: freed when it ends. */
static void kei_pool_drain(void) {
    for (int c = 0; c < KEI_POOL_CLASSES; c++) {
        while (kei_pool[c]) {
            kei_arr *a = kei_pool[c];
            kei_pool[c] = a->next;
            free(a);
        }
        kei_pool_n[c] = 0;
    }
}
/* Tasks with a channel end run on threads of their own. A thread whose task
   has finished waits for the next such task (up to KEI_OWN_IDLE idle
   threads), so a program that runs many short tasks does not start a
   thread for each. */
#define KEI_OWN_IDLE 64
static kei_task *kei_own_head = 0, *kei_own_tail = 0;
static int kei_own_idle = 0, kei_own_queued = 0;
static pthread_cond_t kei_own_work = PTHREAD_COND_INITIALIZER;
static void *kei_own_main(void *arg) {
    kei_task *t = (kei_task *)arg;
    for (;;) {
        t->run(t);
        pthread_mutex_lock(&kei_ch_mu);
        if (t->detached) {
            /* nobody waits for this record: the scope only counts it */
            t->scope->live--;
            free(t);
        } else {
            /* the record belongs to the waiter from here on */
            t->state = 2;
        }
        kei_dl_live--;
        pthread_cond_broadcast(&kei_own_exit);
        kei_dl_check();
        if (kei_own_idle >= KEI_OWN_IDLE) {
            pthread_mutex_unlock(&kei_ch_mu);
            break;
        }
        kei_own_idle++;
        while (!kei_own_head) pthread_cond_wait(&kei_own_work, &kei_ch_mu);
        kei_own_idle--;
        t = kei_own_head;
        kei_own_head = t->next;
        if (!kei_own_head) kei_own_tail = 0;
        kei_own_queued--;
        pthread_mutex_unlock(&kei_ch_mu);
    }
    kei_pool_drain();
    return 0;
}
static void kei_task_spawn_own(kei_task *t) {
    pthread_once(&kei_own_once, kei_own_init);
    t->own = 1;
    t->state = 1;
    t->next = 0;
    pthread_mutex_lock(&kei_ch_mu);
    kei_dl_live++;
    if (kei_own_idle > kei_own_queued) {
        /* an idle thread takes it */
        if (kei_own_tail) kei_own_tail->next = t; else kei_own_head = t;
        kei_own_tail = t;
        kei_own_queued++;
        pthread_cond_signal(&kei_own_work);
        pthread_mutex_unlock(&kei_ch_mu);
        return;
    }
    pthread_mutex_unlock(&kei_ch_mu);
    pthread_t th;
    pthread_attr_t at;
    pthread_attr_init(&at);
    pthread_attr_setstacksize(&at, (size_t)64 << 20);
    pthread_attr_setdetachstate(&at, PTHREAD_CREATE_DETACHED);
    if (pthread_create(&th, &at, kei_own_main, t) != 0) { fputs("kei: cannot start a thread\n", stderr); exit(104); }
    pthread_attr_destroy(&at);
}
/* Waits for a task on a thread of its own; it always runs, so 1. */
static int kei_task_join_own(kei_task *t) {
    pthread_mutex_lock(&kei_ch_mu);
    if (t->state == 1) {
        kei_jwait w = { t, 0, kei_jwaits };
        kei_jwaits = &w;
        while (t->state == 1) kei_ch_wait(&kei_own_exit);
        kei_jwait **pp = &kei_jwaits;
        while (*pp != &w) pp = &(*pp)->next;
        *pp = w.next;
    }
    pthread_mutex_unlock(&kei_ch_mu);
    return 1;
}
/* A task started without a handle (roadmap C3): its record comes from
   kei_task_alloc and its thread frees it. kei_scope_join waits for all of
   a scope's such tasks. */
static void *kei_task_alloc(size_t n) {
    void *p = malloc(n);
    if (!p) { fputs("kei: out of memory\n", stderr); exit(102); }
    return p;
}
static void kei_task_start(kei_task *t) {
    /* the property-test harness runs a task on its own thread, where a
       failure can return to the harness */
    if (kei_testing) { t->run(t); free(t); return; }
    t->detached = 1;
    pthread_mutex_lock(&kei_ch_mu);
    t->scope->live++;
    pthread_mutex_unlock(&kei_ch_mu);
    kei_task_spawn_own(t);
}
static void kei_scope_join(kei_scope *s) {
    pthread_mutex_lock(&kei_ch_mu);
    if (s->live > 0) {
        kei_jwait w = { 0, s, kei_jwaits };
        kei_jwaits = &w;
        while (s->live > 0) kei_ch_wait(&kei_own_exit);
        kei_jwait **pp = &kei_jwaits;
        while (*pp != &w) pp = &(*pp)->next;
        *pp = w.next;
    }
    pthread_mutex_unlock(&kei_ch_mu);
}
