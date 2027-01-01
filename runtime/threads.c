/* ---- structured concurrency (`scope`): a pool of worker threads.
   A task runs a pure function on values moved to it; `kei_task_wait`
   returns once it has finished. A task that has not started when it is
   awaited runs on the awaiting thread, so a thread blocked in a wait only
   waits for tasks that are running elsewhere: nested scopes cannot
   deadlock. Cancelling a scope skips its tasks that have not started.
   Without pthreads (Windows for now) every task runs when it is awaited. */
#include <pthread.h>
#include <sched.h>
#include <errno.h>
#include <time.h>
/* live: tasks started without a handle that have not returned (roadmap C3) */
typedef struct kei_scope { int cancelled; int live; int cancels; /* `scope s cancels { .. }` */ } kei_scope;
typedef struct kei_task {
    void (*run)(struct kei_task *);
    kei_scope *scope;
    struct kei_task *next;
    int state; /* 0 queued, 1 running, 2 done, 3 skipped (cancelled) */
    int own; /* runs on a thread of its own (it may block on a channel) */
    int detached; /* started without a handle: its thread frees the record */
} kei_task;
static int kei_task_join_own(kei_task *t);
/* what a loop that looks at a variable again and again does in between */
static inline void kei_spin_pause(void) {
#if defined(__x86_64__) || defined(__i386__)
    __builtin_ia32_pause();
#elif defined(__aarch64__)
    __asm__ __volatile__("isb");
#endif
}
#ifdef KEI_SIM
static void kei_sim_spawn(kei_task *t);
#endif
/* Make every buffer reachable from `a` (one reference, consumed) owned by
   the result alone, copying the shared ones, so that the value can move to
   another thread. Immortal buffers are shared freely: with KEI_THREADS
   their counts are never written. */
static kei_arr *kei_unshare(kei_arr *a, void (*share_elem)(void *), void (*unshare_elem)(void *)) {
    if (a->rc >= KEI_IMMORTAL_RC) return a;
    a = kei_unique(a, share_elem, 0);
    kei_each(a, unshare_elem);
    return a;
}
static kei_box *kei_box_unshare(kei_box *b, int64_t esz, void (*share_elem)(void *), void (*unshare_elem)(void *)) {
    if (b->rc >= KEI_IMMORTAL_RC) return b;
    if (b->rc != 1) {
        kei_box *c = kei_box_alloc(esz);
        memcpy(c->data, b->data, (size_t)esz);
        KEI_RC_DEC(b);
        if (share_elem) share_elem(c->data);
        b = c;
    }
    if (unshare_elem) unshare_elem(b->data);
    return b;
}
/* unshares a string element of an array (for `[Str]` and fields of that type) */
static void kdu_str(void *p) { *(kei_arr **)p = kei_unshare(*(kei_arr **)p, 0, 0); }
static void kei_task_exec(kei_task *t) {
    /* a task on a thread of its own may cancel the scope meanwhile */
    if (__atomic_load_n(&t->scope->cancelled, __ATOMIC_SEQ_CST)) { t->state = 3; return; }
    t->run(t);
}
/* ---- light tasks (roadmap C3c): tasks that may block (a capability or a
   channel end) run as fibers, each on a stack of its own, on a few
   scheduler threads: one per processor, and the main thread, whose own
   stack becomes a fiber's when the first task starts. A fiber that waits (a
   channel, a task, a socket, a timer) parks and its thread runs another;
   sockets are watched by the epoll/kqueue of a scheduler.

   A fiber that is woken goes on in the thread that woke it (ADR 0224): two
   tasks that hand values to each other are then on one thread, and neither
   has to wake a processor for each value. What a thread does not get to, the
   others take over: its queue, and its sockets and timers while it is at one
   fiber for long, for that computes, or is in a call that the runtime does
   not know about (files, processes, name lookup). Two find such threads: one
   that has just run out of work looks around before it sleeps
   (kei_sched_search), and the watcher, a thread of its own, looks now and
   then while any other is awake (kei_watch).

   So a fiber can be in another thread after any wait. Its references are
   its own, and what threads have of their own is reached through KEI_MY
   (runtime/core.c). Where fibers are not available (other processors,
   Windows) such tasks have threads of their own. */
#if defined(KEI_SIM) && !defined(KEI_FIBERS)
#error "kei test --simulate needs light tasks (x86-64 or AArch64, not Windows)"
#endif
typedef struct kei_fiber kei_fiber;
/* A condition that both threads and fibers can wait on: threads sleep on
   cv, fibers are listed in fw. Every waker holds the mutex the waiter
   passed, so a fiber cannot be woken before it has parked. */
typedef struct kei_cond { pthread_cond_t cv; kei_fiber *fw; } kei_cond;
/* For a thread that is about to wait on a condition with m held: writes out
   what standard output holds, with m released, for the reader may be slow.
   True if it did: what the thread waits for may have come meanwhile, so it has
   to look again, as after any wakeup without a cause. */
static bool kei_out_apart(pthread_mutex_t *m) {
    if (!kei_out_held()) return false;
    pthread_mutex_unlock(m);
    kei_out_write();
    pthread_mutex_lock(m);
    return true;
}
#ifdef KEI_FIBERS
#include <unistd.h>
#include <fcntl.h>
#include <sys/mman.h>
#ifdef __linux__
#include <sys/epoll.h>
#include <sys/prctl.h>
#include <poll.h>
#else
#include <sys/event.h>
#include <poll.h>
#endif
#if defined(__SANITIZE_THREAD__)
#define KEI_TSAN_FIBERS 1
#elif defined(__has_feature)
#if __has_feature(thread_sanitizer)
#define KEI_TSAN_FIBERS 1
#endif
#endif
#ifdef KEI_TSAN_FIBERS
void *__tsan_get_current_fiber(void);
void *__tsan_create_fiber(unsigned flags);
void __tsan_destroy_fiber(void *fiber);
void __tsan_switch_to_fiber(void *fiber, unsigned flags);
#endif
/* kei_ctx_switch(save, to): saves the callee-saved registers on this stack,
   stores the stack pointer in *save and resumes the context saved at `to`. */
void kei_ctx_switch(void **save, void *to);
#if defined(__APPLE__)
#define KEI_SYM(n) "_" #n
#else
#define KEI_SYM(n) #n
#endif
#if !KEI_CHUNK(0)
/* another part has it */
#elif defined(__x86_64__)
__asm__(".text\n" KEI_ONE_ASM(KEI_SYM(kei_ctx_switch)) KEI_SYM(kei_ctx_switch) ":\n"
        "pushq %rbp\npushq %rbx\npushq %r12\npushq %r13\npushq %r14\npushq %r15\n"
        "movq %rsp, (%rdi)\nmovq %rsi, %rsp\n"
        "popq %r15\npopq %r14\npopq %r13\npopq %r12\npopq %rbx\npopq %rbp\nret\n");
#else
__asm__(".text\n" KEI_ONE_ASM(KEI_SYM(kei_ctx_switch)) ".p2align 2\n" KEI_SYM(kei_ctx_switch) ":\n"
        "sub sp, sp, #160\n"
        "stp x19, x20, [sp, #0]\nstp x21, x22, [sp, #16]\nstp x23, x24, [sp, #32]\n"
        "stp x25, x26, [sp, #48]\nstp x27, x28, [sp, #64]\nstp x29, x30, [sp, #80]\n"
        "stp d8, d9, [sp, #96]\nstp d10, d11, [sp, #112]\nstp d12, d13, [sp, #128]\nstp d14, d15, [sp, #144]\n"
        "mov x9, sp\nstr x9, [x0]\nmov sp, x1\n"
        "ldp x19, x20, [sp, #0]\nldp x21, x22, [sp, #16]\nldp x23, x24, [sp, #32]\n"
        "ldp x25, x26, [sp, #48]\nldp x27, x28, [sp, #64]\nldp x29, x30, [sp, #80]\n"
        "ldp d8, d9, [sp, #96]\nldp d10, d11, [sp, #112]\nldp d12, d13, [sp, #128]\nldp d14, d15, [sp, #144]\n"
        "add sp, sp, #160\nret\n");
#endif
/* a fiber's stack: reserved, not committed (pages are used as touched),
   with a guard page below it */
#define KEI_FIBER_STACK ((size_t)64 << 20)
typedef struct kei_sched kei_sched;
/* a fiber is queued or running (RUN), on its way out after asking to park
   (PARKING), parked (PARKED), or woken while still on its way out (WOKEN:
   its thread queues it once it has switched out) */
enum { KEI_F_RUN, KEI_F_PARKING, KEI_F_PARKED, KEI_F_WOKEN };
struct kei_fiber {
    void *sp;
    unsigned char *stack;
    kei_task *task;
    kei_sched *last;             /* where it runs, or ran last */
    kei_fiber *next;             /* run queue */
    kei_fiber *cprev, *cnext;    /* waiters of a kei_cond */
    kei_cond *wcond;             /* the condition it waits on, if any */
    int pstate;                  /* KEI_F_* above, atomic */
    pthread_mutex_t *wait_mu;    /* the mutex of its timed wait */
    int64_t wake_at;             /* timer deadline (monotonic ms), -1: none */
    kei_sched *timer;            /* the scheduler that has its deadline */
    int heap_i;                  /* index in the timer heap of that one, -1:
                                    none; under its mu */
    int firing;                  /* its deadline has passed, and a thread is
                                    at kei_timer_fire; under that mu too */
    int wait_fd;                 /* the descriptor it waits on, -1: none */
    kei_fiber *fdnext;           /* the other fibers waiting on that descriptor */
    int ops;                     /* runtime calls since it last let others run */
    uint32_t id;                 /* under simulation: the order it was started in */
    int polled;                  /* under simulation: its last call polled and
                                    found nothing */
    int timed_out, done;
#ifdef KEI_TSAN_FIBERS
    void *tsan;
#endif
};
struct kei_sched {
    pthread_mutex_t mu;          /* guards the run queue, `sleeping`, the
                                    timer heap and the spare stacks */
    kei_fiber *rq_head, *rq_tail;
    uint64_t pushed, taken;      /* how many fibers the queue has got, and
                                    how many have left it (written under mu) */
    uint64_t saw_pushed, saw_taken; /* the same when the watcher last looked */
    uint64_t look_taken;         /* and when an idle scheduler did, and how */
    int look_same;               /* often in a row it was the same then */
    uint64_t from_taken;         /* `taken` a short while ago, and when that */
    int64_t from;                /* was: how long its fibers run (written by
                                    its own thread) */
    int64_t same_since;          /* when the watcher first saw it at the fiber
                                    that it is still at */
    bool late;                   /* it does not get to its fibers, its sockets
                                    or its timers */
    int behind;                  /* the same, for the one that is to help */
    int sleeping;                /* waits for a poke, its sockets or a timer */
    int q;                       /* epoll / kqueue */
    int wake_r, wake_w;          /* a pipe that wakes the poller */
    void *sp;                    /* the scheduler's own context */
    kei_fiber **heap;            /* fibers with a deadline, earliest first */
    int nheap, capheap;
    unsigned char *spare[16];    /* stacks kept for reuse */
    int nspare;
#ifdef KEI_SIM
    kei_fiber **simq;            /* the ready fibers (picked at random) */
    int nsimq, capsimq, npolled;
#endif
#ifdef KEI_TSAN_FIBERS
    void *tsan;
#endif
};
KEI_STATE(kei_sched *kei_scheds, 0);
KEI_STATE(int kei_nscheds, 0);
/* How many processes share the CPUs: net.workers sets it before it forks,
   so each worker starts CPUs / workers schedulers (at least one). */
KEI_STATE(int64_t kei_sched_share, 1);
KEI_STATE(unsigned kei_sched_next, 0);
KEI_STATE(pthread_once_t kei_sched_once, PTHREAD_ONCE_INIT);
/* the poller of the watcher's thread, which has no fibers, and whether that
   takes a long nap: who queues more than one fiber then wakes it */
KEI_STATE(kei_sched *kei_watcher, 0);
KEI_STATE(int kei_long_nap, 0);
/* whether an idle scheduler looks for work now, how many are to go to sleep
   at once before the next one looks, and how many the last time */
KEI_STATE(int kei_looking, 0);
KEI_STATE(int kei_look_skip, 0);
KEI_STATE(int kei_look_skips, 0);
KEI_EACH(kei_fiber *kei_my_cur_fiber, kei_my_cur_fiber, 0);
#define kei_cur_fiber KEI_MY(kei_my_cur_fiber)
KEI_EACH(kei_sched *kei_my_cur_sched, kei_my_cur_sched, 0);
#define kei_cur_sched KEI_MY(kei_my_cur_sched)
#ifdef KEI_SIM
/* ---- deterministic simulation (roadmap C4, `kei test --simulate`): every
   task, the program's main included, is a fiber on one scheduler that runs
   on the main thread. Whenever a task talks to another (a channel, a
   select, starting or awaiting a task, a socket, the clock) it yields, and
   the scheduler picks the next fiber to run with a generator seeded by
   KEI_SIM_SEED: the same seed gives the same interleaving. Time is virtual:
   it stands still while a fiber can run and jumps to the next deadline when
   none can. Sockets are an in-memory network (see std/net), std/rand reads
   a seeded generator, and std/time reads the virtual clock. */
KEI_STATE(uint64_t kei_sim_seed, 0);
KEI_STATE(uint64_t kei_sim_sched_rng, 0);
KEI_STATE(uint64_t kei_sim_rand_rng, 0);
KEI_STATE(uint64_t kei_sim_steps, 0);
KEI_STATE(uint64_t kei_sim_limit, 1000000);
KEI_STATE(uint64_t kei_sim_hash, UINT64_C(1469598103934665603));
KEI_STATE(int64_t kei_sim_now, 0);
KEI_STATE(uint32_t kei_sim_fibers, 0);
/* splitmix64 */
static uint64_t kei_sim_next(uint64_t *s) {
    uint64_t z = (*s += UINT64_C(0x9e3779b97f4a7c15));
    z = (z ^ (z >> 30)) * UINT64_C(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)) * UINT64_C(0x94d049bb133111eb);
    return z ^ (z >> 31);
}
#endif
static int64_t kei_mono_ns(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (int64_t)ts.tv_sec * 1000000000 + ts.tv_nsec;
}
static int64_t kei_mono_ms(void) {
#ifdef KEI_SIM
    return kei_sim_now;
#endif
    return kei_mono_ns() / 1000000;
}
/* ---- the timer heap of a scheduler (under its mu) */
static void kei_heap_swap(kei_sched *s, int i, int j) {
    kei_fiber *a = s->heap[i];
    s->heap[i] = s->heap[j]; s->heap[j] = a;
    s->heap[i]->heap_i = i; s->heap[j]->heap_i = j;
}
static void kei_heap_up(kei_sched *s, int i) {
    while (i > 0 && s->heap[(i - 1) / 2]->wake_at > s->heap[i]->wake_at) { kei_heap_swap(s, i, (i - 1) / 2); i = (i - 1) / 2; }
}
static void kei_heap_down(kei_sched *s, int i) {
    for (;;) {
        int l = 2 * i + 1, r = l + 1, m = i;
        if (l < s->nheap && s->heap[l]->wake_at < s->heap[m]->wake_at) m = l;
        if (r < s->nheap && s->heap[r]->wake_at < s->heap[m]->wake_at) m = r;
        if (m == i) return;
        kei_heap_swap(s, i, m);
        i = m;
    }
}
static void kei_heap_remove(kei_sched *s, kei_fiber *f) {
    int i = f->heap_i;
    f->heap_i = -1;
    s->nheap--;
    if (i != s->nheap) {
        s->heap[i] = s->heap[s->nheap];
        s->heap[i]->heap_i = i;
        kei_heap_down(s, i);
        kei_heap_up(s, i);
    }
}
static void kei_timer_set(kei_fiber *f, int64_t at) {
    kei_sched *s = kei_cur_sched;
    pthread_mutex_lock(&s->mu);
    if (s->nheap == s->capheap) {
        int n = s->capheap ? s->capheap * 2 : 64;
        kei_fiber **h = (kei_fiber **)realloc(s->heap, (size_t)n * sizeof *h);
        if (!h) kei_no_memory();
        s->heap = h; s->capheap = n;
    }
    f->timer = s;
    f->wake_at = at;
    f->heap_i = s->nheap;
    s->heap[s->nheap++] = f;
    kei_heap_up(s, f->heap_i);
    pthread_mutex_unlock(&s->mu);
}
/* The running fiber f has been woken: it forgets its deadline. If that has
   just passed, a thread may still be looking at f. */
static void kei_timer_clear(kei_fiber *f) {
    kei_sched *s = f->timer;
    if (!s) return;
    pthread_mutex_lock(&s->mu);
    while (f->firing) {
        pthread_mutex_unlock(&s->mu);
        sched_yield();
        pthread_mutex_lock(&s->mu);
    }
    if (f->heap_i >= 0) kei_heap_remove(s, f);
    pthread_mutex_unlock(&s->mu);
    f->timer = 0;
}
/* ---- running and parking */
static void kei_sched_poke(kei_sched *s) {
    char b = 1;
    ssize_t n = write(s->wake_w, &b, 1);
    (void)n;
}
static void kei_rq_push(kei_sched *s, kei_fiber *f) {
    f->pstate = KEI_F_RUN;
    f->next = 0;
#ifdef KEI_SIM
    if (s->nsimq == s->capsimq) {
        int n = s->capsimq ? s->capsimq * 2 : 64;
        kei_fiber **q = (kei_fiber **)realloc(s->simq, (size_t)n * sizeof *q);
        if (!q) kei_no_memory();
        s->simq = q; s->capsimq = n;
    }
    s->simq[s->nsimq++] = f;
    if (f->polled) s->npolled++;
    return;
#endif
    if (s->rq_tail) s->rq_tail->next = f; else s->rq_head = f;
    s->rq_tail = f;
    __atomic_store_n(&s->pushed, s->pushed + 1, __ATOMIC_SEQ_CST);
}
/* Takes the fiber that has waited longest off the queue, if there is one. */
static kei_fiber *kei_rq_take(kei_sched *s) {
    kei_fiber *f = s->rq_head;
    if (!f) return 0;
    s->rq_head = f->next;
    if (!s->rq_head) s->rq_tail = 0;
    __atomic_store_n(&s->taken, s->taken + 1, __ATOMIC_SEQ_CST);
    return f;
}
/* Queues f on s, whose thread may sleep. */
static void kei_fiber_queue(kei_sched *s, kei_fiber *f) {
    pthread_mutex_lock(&s->mu);
    kei_rq_push(s, f);
    bool more = s->pushed - s->taken > 1;
    /* the scheduler's own thread looks at its queue after polling */
    bool poke = s->sleeping && kei_cur_sched != s;
    if (poke) __atomic_store_n(&s->sleeping, 0, __ATOMIC_SEQ_CST);
    pthread_mutex_unlock(&s->mu);
    if (poke) kei_sched_poke(s);
    if (KEI_UNLIKELY(more && __atomic_load_n(&kei_long_nap, __ATOMIC_RELAXED)) && __atomic_exchange_n(&kei_long_nap, 0, __ATOMIC_SEQ_CST)) kei_sched_poke(kei_watcher);
}
/* Makes a parked fiber runnable (from any thread, once per park). One that is
   still on its way out is queued by its own thread. */
static void kei_fiber_ready(kei_fiber *f) {
    int st = KEI_F_PARKING;
    if (__atomic_compare_exchange_n(&f->pstate, &st, KEI_F_WOKEN, 0, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST)) return;
    kei_sched *s = kei_cur_sched;
    kei_fiber_queue(s ? s : f->last, f);
}
static void kei_switch_to_sched(kei_fiber *f) {
    kei_sched *s = kei_cur_sched;
#ifdef KEI_TSAN_FIBERS
    __tsan_switch_to_fiber(s->tsan, 0);
#endif
    kei_ctx_switch(&f->sp, s->sp);
    KEI_MOVED();
}
static void kei_fiber_parking(kei_fiber *f) {
    f->polled = 0;
    __atomic_store_n(&f->pstate, KEI_F_PARKING, __ATOMIC_SEQ_CST);
}
/* Parks the running fiber and releases `m` (held, may be null). A waker
   that comes before the fiber has switched out marks it WOKEN, and its
   thread queues it again right after the switch. */
static void kei_fiber_park(pthread_mutex_t *m) {
    kei_fiber *f = kei_cur_fiber;
    kei_fiber_parking(f);
    if (m) pthread_mutex_unlock(m);
    kei_switch_to_sched(f);
}
/* Lets the other fibers of its thread run (and the poller look at sockets
   and timers) before the running fiber goes on. */
static void kei_fiber_yield(void) {
    kei_fiber *f = kei_cur_fiber;
    if (!f) return;
    f->ops = 0;
    __atomic_store_n(&f->pstate, KEI_F_WOKEN, __ATOMIC_SEQ_CST); /* queued again at the back once it has switched out */
    kei_switch_to_sched(f);
}
/* Called by runtime operations that did not wait: a fiber that never waits
   yields now and then, so it cannot starve the others on its thread. */
static void kei_fiber_tick(void) {
    kei_fiber *f = kei_cur_fiber;
#ifdef KEI_SIM
    if (f) kei_fiber_yield();
#else
    if (f && ++f->ops >= 64) kei_fiber_yield();
#endif
}
#ifdef KEI_SIM
/* A point where a simulated task may be switched out; the flag it carries
   into the switch says whether its previous call only polled. */
static void kei_sim_point(void) {
    kei_fiber *f = kei_cur_fiber;
    if (!f) return;
    kei_fiber_yield();
    f->polled = 0;
}
/* The call that just returned polled and found nothing (no value, no
   data, no connection): when every ready task is only polling, time moves
   to the next deadline. */
static void kei_sim_polled(void) {
    if (kei_cur_fiber) kei_cur_fiber->polled = 1;
}
#endif
/* ---- conditions */
static void kei_cond_init(kei_cond *c, pthread_condattr_t *at) { pthread_cond_init(&c->cv, at); c->fw = 0; }
static void kei_cond_destroy(kei_cond *c) { pthread_cond_destroy(&c->cv); }
static void kei_cond_unlink(kei_cond *c, kei_fiber *f) {
    if (f->cprev) f->cprev->cnext = f->cnext; else c->fw = f->cnext;
    if (f->cnext) f->cnext->cprev = f->cprev;
    f->cprev = f->cnext = 0;
    f->wcond = 0;
}
static void kei_cond_add(kei_cond *c, kei_fiber *f) {
    f->cprev = 0;
    f->cnext = c->fw;
    if (c->fw) c->fw->cprev = f;
    c->fw = f;
    f->wcond = c;
}
static void kei_cond_wait(kei_cond *c, pthread_mutex_t *m) {
    kei_fiber *f = kei_cur_fiber;
    if (!f) { if (!kei_out_apart(m)) pthread_cond_wait(&c->cv, m); return; }
    kei_cond_add(c, f);
    kei_fiber_park(m);
    pthread_mutex_lock(m);
}
static void kei_cond_broadcast(kei_cond *c) {
    pthread_cond_broadcast(&c->cv);
    while (c->fw) {
        kei_fiber *f = c->fw;
        kei_cond_unlink(c, f);
        kei_fiber_ready(f);
    }
}
static void kei_cond_signal(kei_cond *c) {
    pthread_cond_signal(&c->cv);
    if (c->fw) {
        kei_fiber *f = c->fw;
        kei_cond_unlink(c, f);
        kei_fiber_ready(f);
    }
}
/* Waits until signalled or until `until` (a time on `clk`, for threads)
   / `at_ms` (monotonic ms, for fibers): ETIMEDOUT or 0. */
static int kei_cond_timedwait(kei_cond *c, pthread_mutex_t *m, const struct timespec *until, int64_t at_ms) {
    kei_fiber *f = kei_cur_fiber;
    if (!f) return kei_out_apart(m) ? 0 : pthread_cond_timedwait(&c->cv, m, until);
    kei_cond_add(c, f);
    f->wait_mu = m;
    f->timed_out = 0;
    kei_timer_set(f, at_ms);
    kei_fiber_park(m);
    kei_timer_clear(f);
    pthread_mutex_lock(m);
    f->wait_mu = 0;
    return f->timed_out ? ETIMEDOUT : 0;
}
/* ---- sockets: a descriptor is watched, edge-triggered, by the poller of
   the scheduler whose fiber waited on it first. The table below says, per
   descriptor, which poller watches it (for which generation of the handle)
   and which fibers wait to read or write (from any scheduler: an edge wakes
   them all). The edges are counted, each direction by itself: a fiber takes
   the count before it looks at the descriptor, and parks only while the
   count is still that, so an edge that came after its look is not missed,
   whatever other fibers did about it. `empty`: the last read found nothing,
   so until the next edge another read would find nothing either. The entry
   is cleared when the runtime closes the descriptor. */
typedef struct { kei_sched *s; uint32_t gen, rn, wn; bool empty; kei_fiber *rf, *wf; } kei_fdw;
KEI_STATE(pthread_mutex_t kei_fdw_mu, PTHREAD_MUTEX_INITIALIZER);
KEI_STATE(kei_fdw *kei_fdws, 0);
KEI_STATE(int kei_nfdws, 0);
static kei_fdw *kei_fdw_at(int fd) {
    if (fd >= kei_nfdws) {
        int n = kei_nfdws ? kei_nfdws : 1024;
        while (n <= fd) n *= 2;
        kei_fdw *p = (kei_fdw *)realloc(kei_fdws, (size_t)n * sizeof *p);
        if (!p) kei_no_memory();
        memset(p + kei_nfdws, 0, (size_t)(n - kei_nfdws) * sizeof *p);
        kei_fdws = p; kei_nfdws = n;
    }
    return &kei_fdws[fd];
}
static bool kei_sched_watch(kei_sched *s, int fd, uint32_t gen) {
#ifdef __linux__
    struct epoll_event ev;
    ev.events = EPOLLIN | EPOLLOUT | EPOLLRDHUP | EPOLLET;
    ev.data.u64 = ((uint64_t)gen << 32) | (uint32_t)fd;
    if (epoll_ctl(s->q, EPOLL_CTL_ADD, fd, &ev) == 0) return true;
    return errno == EEXIST && epoll_ctl(s->q, EPOLL_CTL_MOD, fd, &ev) == 0;
#else
    struct kevent ch[2];
    EV_SET(&ch[0], fd, EVFILT_READ, EV_ADD | EV_CLEAR, 0, 0, (void *)(uintptr_t)gen);
    EV_SET(&ch[1], fd, EVFILT_WRITE, EV_ADD | EV_CLEAR, 0, 0, (void *)(uintptr_t)gen);
    return kevent(s->q, ch, 2, 0, 0, 0) == 0;
#endif
}
/* Wakes every fiber on the list (under kei_fdw_mu). */
static void kei_fdw_wake(kei_fiber **list) {
    kei_fiber *f = *list;
    *list = 0;
    while (f) {
        kei_fiber *n = f->fdnext;
        f->fdnext = 0;
        kei_fiber_ready(f);
        f = n;
    }
}
/* Takes f off the list; false if it is not there (under kei_fdw_mu). */
static bool kei_fdw_unlink(kei_fiber **list, kei_fiber *f) {
    for (kei_fiber **p = list; *p; p = &(*p)->fdnext) {
        if (*p == f) { *p = f->fdnext; f->fdnext = 0; return true; }
    }
    return false;
}
/* The longest wait that is counted (about 24 days): longer ones are
   clamped, so a deadline never overflows. */
#define KEI_WAIT_MAX ((int64_t)2147483647)
/* The number of edges that fd (of handle generation gen) has had so far, for
   the call of kei_fiber_wait_fd after a look that finds nothing; 0 while it
   is not watched. *empty: a read would find nothing. */
static uint32_t kei_fiber_fd_edges(int fd, uint32_t gen, bool wr, bool *empty) {
    uint32_t n = 0;
    *empty = false;
    if (!kei_cur_fiber) return 0;
    pthread_mutex_lock(&kei_fdw_mu);
    if (fd < kei_nfdws && kei_fdws[fd].s && kei_fdws[fd].gen == gen) {
        n = wr ? kei_fdws[fd].wn : kei_fdws[fd].rn;
        *empty = kei_fdws[fd].empty;
    }
    pthread_mutex_unlock(&kei_fdw_mu);
    return n;
}
/* Waits, in a fiber, until fd (of handle generation gen) is readable (or
   writable) or timeout_ms (< 0: no limit) has passed: 1 ready (or worth
   trying again), 0 timed out, -1 not handled here (the caller polls). The
   caller has looked at fd when it had had `seen` edges, and found nothing. */
static int kei_fiber_wait_fd(int fd, uint32_t gen, bool wr, uint32_t seen, int64_t timeout_ms) {
    kei_fiber *f = kei_cur_fiber;
    if (!f) return -1;
    pthread_mutex_lock(&kei_fdw_mu);
    kei_fdw *w = kei_fdw_at(fd);
    if (!w->s || w->gen != gen) {
        /* a descriptor this table has not seen with this handle: watch it
           (what it is ready for now comes as its first edge) */
        if (!kei_sched_watch(kei_cur_sched, fd, gen)) { pthread_mutex_unlock(&kei_fdw_mu); return -1; }
        kei_fdw_wake(&w->rf);
        kei_fdw_wake(&w->wf);
        w->s = kei_cur_sched; w->gen = gen; w->rn = w->wn = 1; w->empty = false;
    } else if ((wr ? w->wn : w->rn) != seen) {
        pthread_mutex_unlock(&kei_fdw_mu);
        return 1;
    }
    if (!wr) w->empty = true; /* the caller's read found nothing, and no edge came since */
    if (timeout_ms == 0) { pthread_mutex_unlock(&kei_fdw_mu); return 0; }
    kei_fiber **list = wr ? &w->wf : &w->rf;
    f->fdnext = *list;
    *list = f;
    f->wait_fd = fd;
    f->timed_out = 0;
    if (timeout_ms > 0) kei_timer_set(f, kei_mono_ms() + (timeout_ms > KEI_WAIT_MAX ? KEI_WAIT_MAX : timeout_ms));
    kei_fiber_park(&kei_fdw_mu);
    kei_timer_clear(f);
    f->wait_fd = -1;
    f->ops = 0;
    return f->timed_out ? 0 : 1;
}
/* The runtime is closing fd: forget it, and wake whoever waits on it (they
   find the handle closed). */
static void kei_fiber_fd_closed(int fd) {
    pthread_mutex_lock(&kei_fdw_mu);
    if (fd >= 0 && fd < kei_nfdws) {
        kei_fdw *w = &kei_fdws[fd];
        kei_fdw_wake(&w->rf);
        kei_fdw_wake(&w->wf);
        memset(w, 0, sizeof *w);
    }
    pthread_mutex_unlock(&kei_fdw_mu);
}
/* A read on fd found data. */
static void kei_fiber_fd_filled(int fd) {
    pthread_mutex_lock(&kei_fdw_mu);
    if (fd < kei_nfdws) kei_fdws[fd].empty = false;
    pthread_mutex_unlock(&kei_fdw_mu);
}
/* An edge on fd reported to scheduler s. */
static void kei_fdw_event(kei_sched *s, int fd, uint32_t gen, bool rd, bool wr) {
    pthread_mutex_lock(&kei_fdw_mu);
    if (fd < kei_nfdws) {
        kei_fdw *w = &kei_fdws[fd];
        if (w->s == s && w->gen == gen) {
            /* (a count is never 0) */
            if (rd) {
                w->empty = false;
                if (++w->rn == 0) w->rn = 1;
                kei_fdw_wake(&w->rf);
            }
            if (wr) {
                if (++w->wn == 0) w->wn = 1;
                kei_fdw_wake(&w->wf);
            }
        }
    }
    pthread_mutex_unlock(&kei_fdw_mu);
}
/* The deadline of f has passed. f may have been woken already, and then
   waits in kei_timer_clear for this to end. */
static void kei_timer_fire(kei_fiber *f) {
    if (f->wait_fd >= 0) {
        pthread_mutex_lock(&kei_fdw_mu);
        kei_fdw *w = &kei_fdws[f->wait_fd];
        if (kei_fdw_unlink(&w->rf, f) || kei_fdw_unlink(&w->wf, f)) {
            f->timed_out = 1;
            kei_fiber_ready(f);
        }
        pthread_mutex_unlock(&kei_fdw_mu);
    } else if (f->wait_mu) {
        pthread_mutex_lock(f->wait_mu);
        if (f->wcond) {
            kei_cond_unlink(f->wcond, f);
            f->timed_out = 1;
            kei_fiber_ready(f);
        }
        pthread_mutex_unlock(f->wait_mu);
    } else {
        /* a sleep */
        f->timed_out = 1;
        kei_fiber_ready(f);
    }
}
/* Wakes the fibers of s whose deadlines have passed. */
static void kei_timers_fire(kei_sched *s, int64_t now) {
    for (;;) {
        pthread_mutex_lock(&s->mu);
        kei_fiber *f = s->nheap > 0 && s->heap[0]->wake_at <= now ? s->heap[0] : 0;
        if (f) { kei_heap_remove(s, f); f->firing = 1; }
        pthread_mutex_unlock(&s->mu);
        if (!f) return;
        kei_timer_fire(f);
        pthread_mutex_lock(&s->mu);
        f->firing = 0;
        pthread_mutex_unlock(&s->mu);
    }
}
/* Sleeps for ms milliseconds in a fiber; false outside one. */
static bool kei_fiber_sleep(int64_t ms) {
    kei_fiber *f = kei_cur_fiber;
    if (!f) return false;
    f->wait_mu = 0;
    f->wait_fd = -1;
    kei_fiber_parking(f); /* another thread may see the deadline pass before this one has switched out */
    kei_timer_set(f, kei_mono_ms() + (ms < 0 ? 0 : ms > KEI_WAIT_MAX ? KEI_WAIT_MAX : ms));
    kei_switch_to_sched(f);
    kei_timer_clear(f);
    return true;
}
/* ---- the scheduler threads */
static void kei_task_finished(kei_task *t);
static void kei_fiber_entry(void) {
    kei_fiber *f = kei_cur_fiber;
    kei_task *t = f->task;
#ifdef KEI_SIM
    /* a pure task whose scope was cancelled before it started is skipped */
    if (t->own == 2 && __atomic_load_n(&t->scope->cancelled, __ATOMIC_SEQ_CST)) t->state = 3;
    else
#endif
    t->run(t);
    kei_task_finished(t);
    f->done = 1;
    kei_switch_to_sched(f);
}
/* Looks at the sockets of s and at its deadlines; waits for them up to ns
   nanoseconds (< 0: no limit). A thread can do this for another one: what is
   woken goes on here, but a poke is left to the thread it is for. */
static void kei_sched_poll(kei_sched *s, int64_t ns) {
    bool own = s == kei_cur_sched;
#ifdef __linux__
    struct epoll_event ev[256];
    int timeout_ms = ns < 0 ? -1 : (int)(ns / 1000000);
    if (ns > 0 && ns < 1000000) {
        struct pollfd p = { s->q, POLLIN, 0 };
        struct timespec ts = { 0, (long)ns };
        if (ppoll(&p, 1, &ts, 0) <= 0) goto timers;
    }
    int n = epoll_wait(s->q, ev, 256, timeout_ms);
    for (int i = 0; i < n; i++) {
        uint64_t d = ev[i].data.u64;
        if (d == UINT64_MAX) { char b[64]; while (own && read(s->wake_r, b, sizeof b) > 0) {} continue; }
        uint32_t e = ev[i].events;
        kei_fdw_event(s, (int)(uint32_t)d, (uint32_t)(d >> 32), e & (EPOLLIN | EPOLLRDHUP | EPOLLHUP | EPOLLERR),
                      e & (EPOLLOUT | EPOLLHUP | EPOLLERR));
    }
#else
    struct kevent ev[256];
    struct timespec ts, *tp = 0;
    if (ns >= 0) { ts.tv_sec = (time_t)(ns / 1000000000); ts.tv_nsec = (long)(ns % 1000000000); tp = &ts; }
    int n = kevent(s->q, 0, 0, ev, 256, tp);
    for (int i = 0; i < n; i++) {
        int fd = (int)ev[i].ident;
        if (fd == s->wake_r && ev[i].filter == EVFILT_READ && ev[i].udata == (void *)UINTPTR_MAX) {
            char b[64]; while (own && read(s->wake_r, b, sizeof b) > 0) {}
            continue;
        }
        uint32_t gen = (uint32_t)(uintptr_t)ev[i].udata;
        kei_fdw_event(s, fd, gen, ev[i].filter == EVFILT_READ, ev[i].filter == EVFILT_WRITE);
    }
#endif
#ifdef __linux__
timers:
#endif
    kei_timers_fire(s, kei_mono_ms());
}
static void kei_fiber_free_stack(kei_sched *s, unsigned char *st) {
    pthread_mutex_lock(&s->mu);
    bool keep = s->nspare < 16;
    if (keep) s->spare[s->nspare++] = st;
    pthread_mutex_unlock(&s->mu);
    if (!keep) munmap(st, KEI_FIBER_STACK + 4096);
}
/* What there is to do for a fiber that has switched to the scheduler s. */
static void kei_sched_left(kei_sched *s, kei_fiber *f) {
    kei_cur_fiber = 0;
    if (f->done) {
#ifdef KEI_TSAN_FIBERS
        __tsan_destroy_fiber(f->tsan);
#endif
        kei_fiber_free_stack(s, f->stack);
        free(f);
        return;
    }
    /* once it is PARKED, another thread can wake it and run it */
    int st = KEI_F_PARKING;
    if (!__atomic_compare_exchange_n(&f->pstate, &st, KEI_F_PARKED, 0, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST)) kei_fiber_queue(s, f);
}
/* ---- taking over from another scheduler */
/* From here on s measures how long its fibers run. */
static void kei_sched_measure(kei_sched *s) {
    __atomic_store_n(&s->from_taken, __atomic_load_n(&s->taken, __ATOMIC_RELAXED), __ATOMIC_RELAXED);
    __atomic_store_n(&s->from, kei_mono_ns(), __ATOMIC_RELAXED);
}
/* Whether it helps to take over fibers of t, which has been at the same one
   for `same` nanoseconds. Moving one costs a few microseconds. So the one
   that they wait for, or those of t on average, have to run for some time
   (KEI_RUN_LONG), or it is long until the last one of them runs
   (KEI_QUEUE_LONG). */
#define KEI_RUN_LONG INT64_C(20000)
#define KEI_QUEUE_LONG INT64_C(250000)
static bool kei_sched_worth(kei_sched *t, int64_t same) {
    uint64_t taken = __atomic_load_n(&t->taken, __ATOMIC_SEQ_CST);
    int64_t queued = (int64_t)(__atomic_load_n(&t->pushed, __ATOMIC_SEQ_CST) - taken);
    if (queued <= 0) return false;
    if (same >= KEI_RUN_LONG) return true;
    int64_t runs = (int64_t)(taken - __atomic_load_n(&t->from_taken, __ATOMIC_RELAXED));
    int64_t each = (kei_mono_ns() - __atomic_load_n(&t->from, __ATOMIC_RELAXED)) / (runs > 0 ? runs : 1);
    return each >= KEI_RUN_LONG || each * queued >= KEI_QUEUE_LONG;
}
/* Moves half of the queue of t to that of s. */
static void kei_sched_steal(kei_sched *s, kei_sched *t) {
    kei_fiber *l = 0, **end = &l;
    pthread_mutex_lock(&t->mu);
    for (uint64_t n = (t->pushed - t->taken + 1) / 2; n > 0; n--) {
        kei_fiber *f = kei_rq_take(t);
        if (!f) break;
        f->next = 0;
        *end = f;
        end = &f->next;
    }
    pthread_mutex_unlock(&t->mu);
    pthread_mutex_lock(&s->mu);
    while (l) {
        kei_fiber *f = l;
        l = f->next;
        kei_rq_push(s, f);
    }
    pthread_mutex_unlock(&s->mu);
}
static bool kei_sched_empty(kei_sched *s) { return __atomic_load_n(&s->pushed, __ATOMIC_SEQ_CST) == __atomic_load_n(&s->taken, __ATOMIC_SEQ_CST); }
/* How long s may sleep, at most ns (< 0: no limit). */
static int64_t kei_sched_until(kei_sched *s, int64_t ns) {
    pthread_mutex_lock(&s->mu);
    int64_t at = s->nheap > 0 ? s->heap[0]->wake_at : -1;
    pthread_mutex_unlock(&s->mu);
    if (at < 0) return ns;
    int64_t d = at - kei_mono_ms();
    d = d < 0 ? 0 : d > 86400000 ? INT64_C(86400000000000) : d * 1000000;
    return ns >= 0 && ns < d ? ns : d;
}
/* Whether s has nothing to do, and no need to be helped. */
static bool kei_sched_rests(kei_sched *s) { return __atomic_load_n(&s->sleeping, __ATOMIC_SEQ_CST) && kei_sched_empty(s); }
/* An idle scheduler takes over from those that the watcher found behind. */
static void kei_sched_help(kei_sched *s) {
    int n = kei_nscheds, me = (int)(s - kei_scheds);
    for (int i = 1; i < n; i++) {
        kei_sched *t = &kei_scheds[(me + i) % n];
        if (!__atomic_load_n(&t->behind, __ATOMIC_SEQ_CST) || !__atomic_exchange_n(&t->behind, 0, __ATOMIC_SEQ_CST)) continue;
        kei_sched_poll(t, 0);
        kei_sched_steal(s, t);
    }
}
/* A thread that has just run out of work often finds more at once: it looks
   for it KEI_LOOKS times, every KEI_LOOK_EACH nanoseconds, before it sleeps.
   It takes fibers from a thread that has been at the same one since the last
   look. Two tasks that hand values to each other change places much faster
   than that, and stay together. One thread at a time looks, and after looks
   that found nothing more and more threads go to sleep without one. */
#define KEI_LOOKS 5
#define KEI_LOOK_EACH INT64_C(5000)
#define KEI_LOOK_SKIPS 63
static void kei_sched_search(kei_sched *s) {
    int skip = __atomic_load_n(&kei_look_skip, __ATOMIC_RELAXED);
    if (skip > 0) { __atomic_store_n(&kei_look_skip, skip - 1, __ATOMIC_RELAXED); return; }
    if (__atomic_exchange_n(&kei_looking, 1, __ATOMIC_SEQ_CST)) return;
    int n = kei_nscheds, me = (int)(s - kei_scheds);
    int busy = 1; /* as many threads as there are processors are enough */
    for (int k = 0; k <= KEI_LOOKS && 0 < busy && busy < n - 1 && kei_sched_empty(s); k++) {
        if (k > 0) for (int64_t until = kei_mono_ns() + KEI_LOOK_EACH; kei_mono_ns() < until;) kei_spin_pause();
        busy = 0;
        for (int i = 1; i < n; i++) {
            kei_sched *t = &kei_scheds[(me + i) % n];
            if (kei_sched_rests(t)) continue;
            busy++;
            uint64_t taken = __atomic_load_n(&t->taken, __ATOMIC_SEQ_CST);
            t->look_same = k > 0 && taken == t->look_taken ? t->look_same + 1 : 0;
            if (t->look_same > 0 && kei_sched_worth(t, t->look_same * KEI_LOOK_EACH)) kei_sched_steal(s, t);
            t->look_taken = taken;
        }
    }
    if (busy > 0) {
        int skips = kei_sched_empty(s) ? __atomic_load_n(&kei_look_skips, __ATOMIC_RELAXED) * 2 + 1 : 0;
        if (skips > KEI_LOOK_SKIPS) skips = KEI_LOOK_SKIPS;
        __atomic_store_n(&kei_look_skips, skips, __ATOMIC_RELAXED);
        __atomic_store_n(&kei_look_skip, skips, __ATOMIC_RELAXED);
    }
    __atomic_store_n(&kei_looking, 0, __ATOMIC_SEQ_CST);
}
/* s has nothing to do. */
static void kei_sched_idle(kei_sched *s) {
    /* what the tasks have written goes out first */
    if (kei_out_held()) { kei_out_write(); return; }
    kei_sched_help(s);
    if (s != kei_scheds) kei_sched_search(s); /* there is one more than there are processors */
    pthread_mutex_lock(&s->mu);
    bool idle = !s->rq_head;
    if (idle) __atomic_store_n(&s->sleeping, 1, __ATOMIC_SEQ_CST);
    pthread_mutex_unlock(&s->mu);
    if (!idle) return;
    kei_sched_poll(s, kei_sched_until(s, -1));
    pthread_mutex_lock(&s->mu);
    __atomic_store_n(&s->sleeping, 0, __ATOMIC_SEQ_CST);
    pthread_mutex_unlock(&s->mu);
    kei_sched_measure(s);
    /* the watcher sleeps only while all the others do */
    if (__atomic_load_n(&kei_watcher->sleeping, __ATOMIC_SEQ_CST) && __atomic_exchange_n(&kei_watcher->sleeping, 0, __ATOMIC_SEQ_CST)) kei_sched_poke(kei_watcher);
}
static void kei_exact_naps(void) {
#ifdef __linux__
    prctl(PR_SET_TIMERSLACK, 1000L); /* within a microsecond, not 50 */
#endif
}
/* ---- the watcher, a thread that runs no fibers. It naps, looks at the
   schedulers, and if one is behind while another sleeps wakes that one to
   help. After a look that found nothing the next nap is a little longer, up
   to KEI_NAP_MAX nanoseconds, for each costs a few microseconds. */
#define KEI_NAP_MIN INT64_C(20000)
#define KEI_NAP_MAX INT64_C(1000000)
/* There are more schedulers than processors, and as many threads as there are
   processors are enough while they get on. One that is at a fiber for so long
   may be waiting in a call, and then another one takes its place. */
#define KEI_STUCK INT64_C(1000000)
/* Whether something of s is due that its thread has not looked at. */
static bool kei_sched_due(kei_sched *s) {
    if (kei_sched_until(s, -1) == 0) return true;
    struct pollfd p = { s->q, POLLIN, 0 };
    return poll(&p, 1, 0) > 0;
}
static bool kei_scheds_rest(void) {
    for (int i = 0; i < kei_nscheds; i++) if (!kei_sched_rests(&kei_scheds[i])) return false;
    return true;
}
/* True if a scheduler was behind and got help. */
static bool kei_watch(void) {
    kei_sched *rests = 0;
    bool late = false, stuck = false;
    int busy = 0;
    int64_t now = kei_mono_ns();
    for (int i = 0; i < kei_nscheds; i++) {
        kei_sched *t = &kei_scheds[i];
        uint64_t taken = __atomic_load_n(&t->taken, __ATOMIC_SEQ_CST);
        uint64_t pushed = __atomic_load_n(&t->pushed, __ATOMIC_SEQ_CST);
        if (kei_sched_rests(t)) {
            rests = t;
            t->late = false;
        } else {
            /* it is at the same fiber as at the last look, or a fiber that was in its queue then still is */
            bool same = taken == t->saw_taken;
            if (!same) t->same_since = now; /* a little later than it was */
            busy++;
            t->late = pushed != taken ? (same || (int64_t)(t->saw_pushed - taken) > 0) && kei_sched_worth(t, now - t->same_since) : same && kei_sched_due(t);
            late |= t->late;
            stuck |= t->late && same && now - t->same_since >= KEI_STUCK;
        }
        t->saw_taken = taken;
        t->saw_pushed = pushed;
    }
    if (!rests || !(stuck || (late && busy < kei_nscheds - 1))) return false;
    for (int i = 0; i < kei_nscheds; i++)
        if (kei_scheds[i].late) { kei_scheds[i].late = false; __atomic_store_n(&kei_scheds[i].behind, 1, __ATOMIC_SEQ_CST); }
    pthread_mutex_lock(&rests->mu);
    bool poke = rests->sleeping;
    __atomic_store_n(&rests->sleeping, 0, __ATOMIC_SEQ_CST);
    pthread_mutex_unlock(&rests->mu);
    if (poke) kei_sched_poke(rests);
    return true;
}
static void *kei_watcher_main(void *arg) {
    kei_sched *w = (kei_sched *)arg;
    kei_cur_sched = w;
    kei_exact_naps();
    int64_t nap = KEI_NAP_MIN;
    int rests = 0;
    for (;;) {
        bool lng = nap == KEI_NAP_MAX;
        if (lng) __atomic_store_n(&kei_long_nap, 1, __ATOMIC_SEQ_CST);
        kei_sched_poll(w, nap);
        bool woken = lng && !__atomic_exchange_n(&kei_long_nap, 0, __ATOMIC_SEQ_CST);
        nap = kei_watch() || woken ? KEI_NAP_MIN : nap + nap / 4 < KEI_NAP_MAX ? nap + nap / 4 : KEI_NAP_MAX;
        /* what the tasks have written does not wait for them to pause */
        if (lng) kei_out_settle();
        rests = kei_scheds_rest() ? rests + 1 : 0;
        if (rests < 32) continue;
        __atomic_store_n(&w->sleeping, 1, __ATOMIC_SEQ_CST);
        if (kei_scheds_rest()) kei_sched_poll(w, -1);
        __atomic_store_n(&w->sleeping, 0, __ATOMIC_SEQ_CST);
        rests = 0;
        nap = KEI_NAP_MIN;
    }
    return 0;
}
static void kei_sched_loop(kei_sched *s) {
    int turns = 0;
    for (;;) {
        pthread_mutex_lock(&s->mu);
        kei_fiber *f = kei_rq_take(s);
        pthread_mutex_unlock(&s->mu);
        if (!f) { kei_sched_idle(s); continue; }
        /* look at sockets and timers now and then even when busy */
        if (++turns == 64) { turns = 0; kei_sched_poll(s, 0); kei_sched_measure(s); }
        f->last = s;
        kei_cur_fiber = f;
#ifdef KEI_TSAN_FIBERS
        __tsan_switch_to_fiber(f->tsan, 0);
#endif
        kei_ctx_switch(&s->sp, f->sp);
        kei_sched_left(s, f);
    }
}
static void *kei_sched_main(void *arg) {
    kei_sched *s = (kei_sched *)arg;
    kei_cur_sched = s;
#ifdef KEI_TSAN_FIBERS
    s->tsan = __tsan_get_current_fiber();
#endif
    kei_sched_loop(s);
    return 0;
}
static unsigned char *kei_stack_map(size_t size) {
    void *m = mmap(0, size + 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANON
#ifdef MAP_NORESERVE
                   | MAP_NORESERVE
#endif
                   , -1, 0);
    /* each stack is two mappings: vm.max_map_count (65530 by default
       on Linux) limits a process to about 32,000 light tasks */
    if (m == MAP_FAILED || mprotect(m, 4096, PROT_NONE) != 0) {
        fputs("kei: cannot allocate a task stack (too many tasks)\n", stderr);
        exit(104);
    }
    return (unsigned char *)m;
}
/* The context that runs entry on the stack st when it is switched to. */
static void *kei_stack_context(unsigned char *st, size_t size, void (*entry)(void)) {
    uintptr_t top = ((uintptr_t)(st + 4096 + size)) & ~(uintptr_t)15;
#if defined(__x86_64__)
    void **sp = (void **)top;
    *--sp = 0;                             /* the entry's (absent) return address */
    *--sp = (void *)entry;                 /* where kei_ctx_switch returns */
    for (int k = 0; k < 6; k++) *--sp = 0; /* rbp rbx r12 r13 r14 r15 */
#else
    void **sp = (void **)(top - 160);
    memset(sp, 0, 160);
    sp[11] = (void *)entry;                /* x30 */
#endif
    return sp;
}
#ifndef KEI_SIM
#define KEI_SCHED_STACK ((size_t)1 << 20)
/* The scheduler of the main thread begins when the program's main waits. */
static void kei_main_sched_entry(void) {
    kei_sched *s = kei_cur_sched;
    kei_sched_left(s, kei_cur_fiber);
    kei_sched_loop(s);
}
/* From here on the program's main is a fiber, on the stack it has. */
static void kei_main_to_fiber(kei_sched *s) {
    kei_fiber *f = (kei_fiber *)calloc(1, sizeof *f);
    if (!f) kei_no_memory();
    f->last = s;
    f->wake_at = f->heap_i = f->wait_fd = -1;
    s->sp = kei_stack_context(kei_stack_map(KEI_SCHED_STACK), KEI_SCHED_STACK, kei_main_sched_entry);
#ifdef KEI_TSAN_FIBERS
    f->tsan = __tsan_get_current_fiber();
    s->tsan = __tsan_create_fiber(0);
#endif
    kei_cur_sched = s;
    kei_cur_fiber = f;
    kei_sched_measure(s);
}
#endif
static void kei_scheds_init(void) {
#ifdef KEI_SIM
    /* one scheduler, run by kei_sim_run on the main thread */
    kei_scheds = (kei_sched *)calloc(1, sizeof(kei_sched));
    if (!kei_scheds) kei_no_memory();
    pthread_mutex_init(&kei_scheds[0].mu, 0);
    kei_scheds[0].q = -1;
    kei_scheds[0].wake_r = kei_scheds[0].wake_w = -1;
    __atomic_store_n(&kei_nscheds, 1, __ATOMIC_RELEASE);
#else
    long n = sysconf(_SC_NPROCESSORS_ONLN);
#ifdef __linux__
    {   /* the CPUs this process may run on (taskset, container limits) */
        cpu_set_t cs;
        if (sched_getaffinity(0, sizeof cs, &cs) == 0 && CPU_COUNT(&cs) > 0) n = CPU_COUNT(&cs);
    }
#endif
    /* the CPUs are shared among the worker processes (see net.workers) */
    n /= kei_sched_share;
    if (n < 1) n = 1;
    if (n > 256) n = 256;
    n++; /* scheds[0] is that of the main thread */
    kei_scheds = (kei_sched *)calloc((size_t)n + 1, sizeof(kei_sched));
    if (!kei_scheds) kei_no_memory();
    kei_watcher = &kei_scheds[n];
    for (long i = 0; i <= n; i++) {
        kei_sched *s = &kei_scheds[i];
        pthread_mutex_init(&s->mu, 0);
        int p[2];
#ifdef __linux__
        s->q = epoll_create1(EPOLL_CLOEXEC);
#else
        s->q = kqueue();
#endif
        if (s->q < 0 || pipe(p) != 0) { fputs("kei: cannot start the scheduler\n", stderr); exit(104); }
        fcntl(p[0], F_SETFL, fcntl(p[0], F_GETFL, 0) | O_NONBLOCK);
        fcntl(p[1], F_SETFL, fcntl(p[1], F_GETFL, 0) | O_NONBLOCK);
        fcntl(p[0], F_SETFD, FD_CLOEXEC);
        fcntl(p[1], F_SETFD, FD_CLOEXEC);
        s->wake_r = p[0]; s->wake_w = p[1];
#ifdef __linux__
        struct epoll_event ev;
        ev.events = EPOLLIN;
        ev.data.u64 = UINT64_MAX;
        epoll_ctl(s->q, EPOLL_CTL_ADD, p[0], &ev);
#else
        struct kevent ch;
        EV_SET(&ch, p[0], EVFILT_READ, EV_ADD, 0, 0, (void *)UINTPTR_MAX);
        kevent(s->q, &ch, 1, 0, 0, 0);
#endif
    }
    __atomic_store_n(&kei_nscheds, (int)n, __ATOMIC_RELEASE);
    kei_main_to_fiber(&kei_scheds[0]);
    for (long i = 1; i <= n; i++) {
        pthread_t th;
        pthread_attr_t at;
        pthread_attr_init(&at);
        pthread_attr_setstacksize(&at, KEI_SCHED_STACK);
        pthread_attr_setdetachstate(&at, PTHREAD_CREATE_DETACHED);
        if (pthread_create(&th, &at, i < n ? kei_sched_main : kei_watcher_main, &kei_scheds[i]) != 0) { fputs("kei: cannot start a thread\n", stderr); exit(104); }
        pthread_attr_destroy(&at);
    }
#endif
}
/* Starts task t as a fiber, on each of the schedulers in turn. */
static void kei_fiber_start(kei_task *t) {
    pthread_once(&kei_sched_once, kei_scheds_init);
#ifdef KEI_SIM
    kei_sched *s = &kei_scheds[0];
#else
    kei_sched *s = &kei_scheds[1 + __atomic_fetch_add(&kei_sched_next, 1, __ATOMIC_RELAXED) % (unsigned)(kei_nscheds - 1)];
#endif
    kei_fiber *f = (kei_fiber *)calloc(1, sizeof *f);
    if (!f) kei_no_memory();
    unsigned char *st = 0;
    pthread_mutex_lock(&s->mu);
    if (s->nspare > 0) st = s->spare[--s->nspare];
    pthread_mutex_unlock(&s->mu);
    if (!st) st = kei_stack_map(KEI_FIBER_STACK);
    f->stack = st;
    f->task = t;
    f->last = s;
    f->wake_at = f->heap_i = f->wait_fd = -1;
#ifdef KEI_SIM
    f->id = ++kei_sim_fibers;
#endif
    f->sp = kei_stack_context(st, KEI_FIBER_STACK, kei_fiber_entry);
#ifdef KEI_TSAN_FIBERS
    f->tsan = __tsan_create_fiber(0);
#endif
    kei_fiber_queue(s, f);
}
#else
static void kei_fiber_yield(void) {}
static void kei_fiber_tick(void) {}
static void kei_fiber_fd_closed(int fd) { (void)fd; }
static void kei_cond_init(kei_cond *c, pthread_condattr_t *at) { pthread_cond_init(&c->cv, at); c->fw = 0; }
static void kei_cond_destroy(kei_cond *c) { pthread_cond_destroy(&c->cv); }
static void kei_cond_wait(kei_cond *c, pthread_mutex_t *m) { if (!kei_out_apart(m)) pthread_cond_wait(&c->cv, m); }
static void kei_cond_broadcast(kei_cond *c) { pthread_cond_broadcast(&c->cv); }
static void kei_cond_signal(kei_cond *c) { pthread_cond_signal(&c->cv); }
static int kei_cond_timedwait(kei_cond *c, pthread_mutex_t *m, const struct timespec *until, int64_t at_ms) {
    (void)at_ms;
    return kei_out_apart(m) ? 0 : pthread_cond_timedwait(&c->cv, m, until);
}
#endif
#define KEI_COND_INIT { PTHREAD_COND_INITIALIZER, 0 }
/* where a simulated task lets the scheduler choose who runs next */
#ifdef KEI_SIM
#define KEI_SIM_POINT() kei_sim_point()
#define KEI_SIM_POLLED() kei_sim_polled()
#else
#define KEI_SIM_POLLED() ((void)0)
#define KEI_SIM_POINT() ((void)0)
#endif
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
KEI_STATE(pthread_mutex_t kei_tq_mu, PTHREAD_MUTEX_INITIALIZER);
KEI_STATE(pthread_cond_t kei_tq_work, PTHREAD_COND_INITIALIZER);
KEI_STATE(kei_cond kei_tq_done, KEI_COND_INIT);
KEI_STATE(kei_task *kei_tq_head, 0);
KEI_STATE(kei_task *kei_tq_tail, 0);
KEI_STATE(pthread_once_t kei_tq_once, PTHREAD_ONCE_INIT);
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
    kei_cond_broadcast(&kei_tq_done);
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
#ifdef KEI_SIM
    kei_sim_spawn(t);
    return;
#endif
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
    while (t->state == 1) kei_cond_wait(&kei_tq_done, &kei_tq_mu);
    int ran = t->state == 2;
    pthread_mutex_unlock(&kei_tq_mu);
    return ran;
}
static void kei_scope_cancel(kei_scope *s) {
    KEI_SIM_POINT();
    pthread_mutex_lock(&kei_tq_mu);
    s->cancelled = 1;
    pthread_mutex_unlock(&kei_tq_mu);
}
#endif
/* A task of s returned an Err. */
static void kei_scope_failed(kei_scope *s) { if (s->cancels) kei_scope_cancel(s); }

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
KEI_STATE(pthread_mutex_t kei_ch_mu, PTHREAD_MUTEX_INITIALIZER);
KEI_STATE(kei_cond kei_own_exit, KEI_COND_INIT);
typedef struct kei_chan {
    int64_t cap, head, len, esz;
    unsigned char *buf;
    int senders, receivers, body, body_send; /* body: the scope body still
        receives; body_send: it may still start tasks that send */
    int wait_send, wait_recv; /* threads waiting for room / for a value */
    void (*drop)(void *);
    kei_cond can_recv, can_send;
    struct kei_chan *prev, *next; /* the live channels */
} kei_chan;
/* A value that the tasks of a scope share (roadmap C6, ADR 0197). A task takes
   it, and gives it back; the others wait for it. Only the task that holds it
   touches what is at v, so RC stays non-atomic (the caller unshares what goes
   in and what comes out). held is all that a task needs when nobody waits, and
   waiting counts the tasks that sleep. One of them can wake up too late again
   and again: owed is then 1, and the next task that gives the value back makes
   it 2 instead of clearing held, so that only a task which waits can have it. */
typedef struct kei_shared {
    void *v;
    int64_t esz;
    int held, waiting, owed;
    kei_cond back;
    struct kei_shared *prev, *next; /* the live ones */
} kei_shared;
/* A thread waiting for a task on a thread of its own to finish (t), or for
   the tasks a scope started without a handle (s). */
typedef struct kei_jwait { kei_task *t; kei_scope *s; struct kei_jwait *next; } kei_jwait;
KEI_STATE(kei_chan *kei_chans, 0);
KEI_STATE(kei_shared *kei_shareds, 0);
KEI_STATE(kei_jwait *kei_jwaits, 0);
/* threads waiting in a `select` sleep on one condition, woken whenever a
   channel changes */
KEI_STATE(kei_cond kei_sel_cv, {0});
KEI_STATE(int kei_sel_waiting, 0);
static void kei_sel_wake(void) { if (kei_sel_waiting) kei_cond_broadcast(&kei_sel_cv); }
/* threads that may wait on a channel or a task (the main thread and the
   tasks with channel ends), and how many of them are waiting */
KEI_STATE(int kei_dl_live, 1);
KEI_STATE(int kei_dl_blocked, 0);
static void kei_dl_check(void) {
    if (kei_dl_blocked < kei_dl_live) return;
    for (kei_chan *c = kei_chans; c; c = c->next) {
        if (c->wait_send && (c->len < c->cap || c->receivers == 0)) return;
        if (c->wait_recv && (c->len > 0 || c->senders == 0)) return;
    }
    for (kei_shared *s = kei_shareds; s; s = s->next)
        if (__atomic_load_n(&s->waiting, __ATOMIC_SEQ_CST) && (!__atomic_load_n(&s->held, __ATOMIC_SEQ_CST) || s->owed == 2)) return;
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
static void kei_ch_wait(kei_cond *cv) {
    kei_dl_blocked++;
    kei_dl_check();
    kei_cond_wait(cv, &kei_ch_mu);
    kei_dl_blocked--;
}
static void kei_chan_init(kei_chan *c, int64_t cap, int64_t esz, void (*drop)(void *)) {
    c->cap = cap;
    c->head = c->len = 0;
    c->esz = esz;
    /* a capacity whose buffer size overflows is as impossible as one that
       does not fit in memory */
    if (cap < 1 || esz < 1 || cap > INT64_MAX / esz || (uint64_t)(cap * esz) > (uint64_t)SIZE_MAX) kei_no_memory();
    c->buf = (unsigned char *)malloc((size_t)(cap * esz));
    if (!c->buf) kei_no_memory();
    c->senders = 1; /* until the body has started its sending tasks */
    c->body_send = 1;
    c->receivers = 1; /* the scope body */
    c->body = 1;
    c->wait_send = c->wait_recv = 0;
    c->drop = drop;
    kei_cond_init(&c->can_recv, 0);
    kei_cond_init(&c->can_send, 0);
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
    if (sender) { if (--c->senders == 0) kei_cond_broadcast(&c->can_recv); }
    else if (--c->receivers == 0) kei_cond_broadcast(&c->can_send);
    kei_sel_wake();
    pthread_mutex_unlock(&kei_ch_mu);
}
/* The scope body passes the channel to no more tasks: once the tasks that
   send have returned, the channel closes (kei_ch_mu held). */
static void kei_chan_body_spawned_locked(kei_chan *c) {
    if (c->body_send) { c->body_send = 0; if (--c->senders == 0) kei_cond_broadcast(&c->can_recv); }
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
    if (c->body) { c->body = 0; if (--c->receivers == 0) kei_cond_broadcast(&c->can_send); }
    kei_sel_wake();
    pthread_mutex_unlock(&kei_ch_mu);
}
/* Moves the value at v into the channel, waiting while it is full; 0 (the
   value not taken: the caller releases it) when no receiver is left. */
static bool kei_chan_send(kei_chan *c, const void *v) {
    KEI_SIM_POINT();
    pthread_mutex_lock(&kei_ch_mu);
    while (c->len == c->cap && c->receivers > 0) {
        c->wait_send++;
        kei_ch_wait(&c->can_send);
        c->wait_send--;
    }
    if (c->receivers == 0) { pthread_mutex_unlock(&kei_ch_mu); return false; }
    memcpy(c->buf + ((c->head + c->len) % c->cap) * c->esz, v, (size_t)c->esz);
    c->len++;
    kei_cond_signal(&c->can_recv);
    kei_sel_wake();
    pthread_mutex_unlock(&kei_ch_mu);
    return true;
}
/* Moves the oldest value into out, waiting while the channel is empty and a
   sender is left; 0 when it is empty and every sender has finished. */
static bool kei_chan_recv(kei_chan *c, void *out) {
    KEI_SIM_POINT();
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
    kei_cond_signal(&c->can_send);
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
KEI_STATE(pthread_once_t kei_sel_once, PTHREAD_ONCE_INIT);
static void kei_sel_init(void) {
    pthread_condattr_t at;
    pthread_condattr_init(&at);
#if !defined(__APPLE__) && !defined(_WIN32)
    pthread_condattr_setclock(&at, CLOCK_MONOTONIC);
#endif
    kei_cond_init(&kei_sel_cv, &at);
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
        kei_cond_signal(&c->can_recv);
    } else {
        if (c->len == 0) {
            if (c->senders > 0) return false;
            a->ok = false;
            return true;
        }
        memcpy(a->v, c->buf + c->head * c->esz, (size_t)c->esz);
        c->head = (c->head + 1) % c->cap;
        c->len--;
        kei_cond_signal(&c->can_send);
    }
    kei_sel_wake();
    a->ok = true;
    return true;
}
#ifndef KEI_SIM
KEI_EACH(uint64_t kei_my_sel_seed, kei_my_sel_seed, 0);
#define kei_sel_seed KEI_MY(kei_my_sel_seed)
#endif
/* Waits until one of the n arms can go on and takes it, starting from a
   random arm so that no channel is always preferred; returns its index, or
   n once ms milliseconds have passed (ms < 0: no time limit). A select
   without a time limit waits like a send or recv on each of its channels,
   so deadlock detection counts it; one with a limit always ends. */
static int kei_select(kei_sel_arm *a, int n, int64_t ms) {
#ifdef KEI_SIM
    KEI_SIM_POINT();
    int start = (int)(kei_sim_next(&kei_sim_sched_rng) % (uint64_t)n);
#else
    if (!kei_sel_seed) kei_sel_seed = (uint64_t)(uintptr_t)&kei_sel_seed | 1;
    kei_sel_seed ^= kei_sel_seed << 13; kei_sel_seed ^= kei_sel_seed >> 7; kei_sel_seed ^= kei_sel_seed << 17;
    int start = (int)(kei_sel_seed % (uint64_t)n);
#endif
    pthread_once(&kei_sel_once, kei_sel_init);
    struct timespec until;
    int64_t at_ms = 0;
#ifdef KEI_FIBERS
    if (ms > 0) at_ms = kei_mono_ms() + (ms > KEI_WAIT_MAX ? KEI_WAIT_MAX : ms);
#endif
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
            if (kei_sel_try(&a[i])) { pthread_mutex_unlock(&kei_ch_mu); kei_fiber_tick(); return i; }
        }
        if (expired) {
            pthread_mutex_unlock(&kei_ch_mu);
            /* a select that polls (ms == 0) in a loop must not keep the
               other tasks of its thread from running */
            if (ms == 0) { KEI_SIM_POLLED(); kei_fiber_yield(); }
            return n;
        }
        kei_sel_waiting++;
        if (ms < 0) {
            for (int i = 0; i < n; i++) { if (a[i].send) a[i].c->wait_send++; else a[i].c->wait_recv++; }
            kei_ch_wait(&kei_sel_cv);
            for (int i = 0; i < n; i++) { if (a[i].send) a[i].c->wait_send--; else a[i].c->wait_recv--; }
        } else if (kei_cond_timedwait(&kei_sel_cv, &kei_ch_mu, &until, at_ms) == ETIMEDOUT) {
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
    kei_cond_destroy(&c->can_recv);
    kei_cond_destroy(&c->can_send);
}

/* ---- shared values (roadmap C6): see kei_shared above. */
static void kei_shared_init(kei_shared *s, void *v, int64_t esz) {
    s->v = v;
    s->esz = esz;
    s->held = s->waiting = s->owed = 0;
    kei_cond_init(&s->back, 0);
    pthread_mutex_lock(&kei_ch_mu);
    s->prev = 0;
    s->next = kei_shareds;
    if (kei_shareds) kei_shareds->prev = s;
    kei_shareds = s;
    pthread_mutex_unlock(&kei_ch_mu);
}
static bool kei_shared_try(kei_shared *s) {
    int none = 0;
    /* not relaxed: a task that has just counted itself in waiting must see
       held as it is after that, or the one that clears held misses it */
    return __atomic_load_n(&s->held, __ATOMIC_SEQ_CST) == 0
        && __atomic_compare_exchange_n(&s->held, &none, 1, 0, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST);
}
/* Moves the value into out, waiting while another task has it. */
static void kei_shared_take(kei_shared *s, void *out) {
    KEI_SIM_POINT();
    bool got = kei_shared_try(s);
#ifndef KEI_SIM
    /* most functions are done with it sooner than a task can sleep and wake */
    for (int i = 0; !got && i < 100; i++) { kei_spin_pause(); got = kei_shared_try(s); }
#endif
    if (!got) {
        int late = 0;
        pthread_mutex_lock(&kei_ch_mu);
        __atomic_fetch_add(&s->waiting, 1, __ATOMIC_SEQ_CST);
        while (!kei_shared_try(s)) {
            /* handed over, but only to a task that has slept already */
            if (late && s->owed == 2) { __atomic_store_n(&s->owed, 0, __ATOMIC_SEQ_CST); break; }
            if (++late > 8) __atomic_store_n(&s->owed, 1, __ATOMIC_SEQ_CST);
            kei_ch_wait(&s->back);
        }
        __atomic_fetch_sub(&s->waiting, 1, __ATOMIC_SEQ_CST);
        pthread_mutex_unlock(&kei_ch_mu);
    }
    memcpy(out, s->v, (size_t)s->esz);
}
/* Moves the value at v back. */
static void kei_shared_give(kei_shared *s, const void *v) {
    memcpy(s->v, v, (size_t)s->esz);
    if (__atomic_load_n(&s->owed, __ATOMIC_SEQ_CST) == 1) {
        pthread_mutex_lock(&kei_ch_mu);
        bool pay = s->owed == 1 && s->waiting > 0;
        __atomic_store_n(&s->owed, pay ? 2 : 0, __ATOMIC_SEQ_CST);
        if (pay) kei_cond_signal(&s->back);
        pthread_mutex_unlock(&kei_ch_mu);
        if (pay) { kei_fiber_tick(); return; }
    }
    __atomic_store_n(&s->held, 0, __ATOMIC_SEQ_CST);
    if (__atomic_load_n(&s->waiting, __ATOMIC_SEQ_CST) > 0) {
        pthread_mutex_lock(&kei_ch_mu);
        kei_cond_signal(&s->back);
        pthread_mutex_unlock(&kei_ch_mu);
    }
    kei_fiber_tick();
}
/* After every task of the scope has finished: the caller releases the value. */
static void kei_shared_free(kei_shared *s) {
    pthread_mutex_lock(&kei_ch_mu);
    if (s->prev) s->prev->next = s->next; else kei_shareds = s->next;
    if (s->next) s->next->prev = s->prev;
    pthread_mutex_unlock(&kei_ch_mu);
    kei_cond_destroy(&s->back);
}
KEI_STATE(pthread_once_t kei_own_once, PTHREAD_ONCE_INIT);
static void kei_own_init(void) {
    /* as for the pool: the immortal one-byte strings exist before a second
       thread does */
    for (int b = 0; b < 256; b++) kei_byte_str((unsigned char)b);
}
/* The buffers this thread kept for reuse: freed when it ends, or for small
   ones, which are parts of chunks, given to the other threads. */
static void kei_pool_drain(void) {
    for (int c = 0; c < KEI_POOL_CLASSES; c++) {
        if (c < KEI_POOL_CUT && kei_pool[c]) {
            kei_give(KEI_BOX_CLASSES + c, kei_pool[c]);
            kei_pool[c] = 0;
        }
        while (kei_pool[c]) {
            kei_arr *a = kei_pool[c];
            kei_pool[c] = a->next;
            kei_sys_free(a);
        }
        kei_pool_n[c] = 0;
    }
    kei_box_drain();
    for (unsigned i = 0; i < KEI_BIG; i++) if (kei_big[i]) { kei_sys_free(kei_big[i]); kei_big[i] = 0; }
    kei_cut_drain();
}
/* Tasks with a channel end run on threads of their own. A thread whose task
   has finished waits for the next such task (up to KEI_OWN_IDLE idle
   threads), so a program that runs many short tasks does not start a
   thread for each. */
#define KEI_OWN_IDLE 64
KEI_STATE(kei_task *kei_own_head, 0);
KEI_STATE(kei_task *kei_own_tail, 0);
KEI_STATE(int kei_own_idle, 0);
KEI_STATE(int kei_own_queued, 0);
KEI_STATE(pthread_cond_t kei_own_work, PTHREAD_COND_INITIALIZER);
/* A task with a thread (or fiber) of its own has returned (kei_ch_mu held). */
static void kei_task_finished_locked(kei_task *t) {
    if (t->detached) {
        /* nobody waits for this record: the scope only counts it */
        t->scope->live--;
        free(t);
    } else {
        /* the record belongs to the waiter from here on (3: a simulated
           pure task skipped because its scope was cancelled) */
        if (t->state != 3) t->state = 2;
    }
    kei_dl_live--;
    kei_cond_broadcast(&kei_own_exit);
    kei_dl_check();
}
static void kei_task_finished(kei_task *t) {
    pthread_mutex_lock(&kei_ch_mu);
    kei_task_finished_locked(t);
    pthread_mutex_unlock(&kei_ch_mu);
}
static void *kei_own_main(void *arg) {
    kei_task *t = (kei_task *)arg;
    for (;;) {
        t->run(t);
        pthread_mutex_lock(&kei_ch_mu);
        kei_task_finished_locked(t);
        if (kei_own_idle >= KEI_OWN_IDLE) {
            pthread_mutex_unlock(&kei_ch_mu);
            break;
        }
        kei_own_idle++;
        while (!kei_own_head) if (!kei_out_apart(&kei_ch_mu)) pthread_cond_wait(&kei_own_work, &kei_ch_mu);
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
#ifdef KEI_FIBERS
    pthread_mutex_unlock(&kei_ch_mu);
    kei_fiber_start(t);
    KEI_SIM_POINT();
    return;
#endif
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
/* Waits for a task on a thread of its own; 1 if it ran (it always does,
   except a simulated pure task of a cancelled scope). */
static int kei_task_join_own(kei_task *t) {
    KEI_SIM_POINT();
    pthread_mutex_lock(&kei_ch_mu);
    if (t->state == 1) {
        kei_jwait w = { t, 0, kei_jwaits };
        kei_jwaits = &w;
        while (t->state == 1) kei_ch_wait(&kei_own_exit);
        kei_jwait **pp = &kei_jwaits;
        while (*pp != &w) pp = &(*pp)->next;
        *pp = w.next;
    }
    int ran = t->state == 2;
    pthread_mutex_unlock(&kei_ch_mu);
    return ran;
}
/* A task started without a handle (roadmap C3): its record comes from
   kei_task_alloc and its thread frees it. kei_scope_join waits for all of
   a scope's such tasks. */
static void *kei_task_alloc(size_t n) {
    void *p = malloc(n);
    if (!p) kei_no_memory();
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
    KEI_SIM_POINT();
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
#ifdef KEI_SIM
/* A pure task under simulation: a fiber like any other, so that it can
   interleave with the rest (own == 2: skipped if its scope is cancelled
   before it starts). */
static void kei_sim_spawn(kei_task *t) {
    t->own = 2;
    t->state = 1;
    t->next = 0;
    pthread_mutex_lock(&kei_ch_mu);
    kei_dl_live++;
    pthread_mutex_unlock(&kei_ch_mu);
    kei_fiber_start(t);
    KEI_SIM_POINT();
}
/* The scheduler of a simulation, on the main thread: picks a ready fiber
   at random (seeded), and when none is ready moves the virtual clock to
   the next deadline. Never returns: the program ends when its main does. */
static void kei_sim_sched_main(kei_sched *s) {
    for (;;) {
        kei_timers_fire(s, kei_sim_now);
        int n = s->nsimq;
        if (n == 0) {
            if (s->nheap == 0) {
                fflush(stdout);
                fputs("kei: simulation stalled: every task is waiting and no timer is set (a deadlock, or a socket that nobody writes to)\n", stderr);
                exit(105);
            }
            kei_sim_now = s->heap[0]->wake_at;
            continue;
        }
        if (s->npolled == n) {
            /* every ready task only polls (and finds nothing): time
               passes to the next deadline */
            if (s->nheap > 0 && s->heap[0]->wake_at > kei_sim_now) kei_sim_now = s->heap[0]->wake_at;
            kei_timers_fire(s, kei_sim_now);
            n = s->nsimq;
        }
        int k = (int)(kei_sim_next(&kei_sim_sched_rng) % (uint64_t)n);
        kei_fiber *f = s->simq[k];
        s->simq[k] = s->simq[--s->nsimq];
        if (f->polled) s->npolled--;
        if (++kei_sim_steps > kei_sim_limit) {
            fflush(stdout);
            fputs("kei: simulation did not finish within ", stderr);
            kei_write_i64(stderr, (int64_t)kei_sim_limit);
            fputs(" scheduling steps (a livelock, or a program that does not end)\n", stderr);
            exit(106);
        }
        kei_sim_hash = (kei_sim_hash ^ f->id) * UINT64_C(1099511628211);
        kei_cur_fiber = f;
        kei_ctx_switch(&s->sp, f->sp);
        kei_sched_left(s, f);
    }
}
/* With KEI_SIM_REPORT set, the run ends with a line on stderr that names
   the interleaving (kei test --simulate compares it across runs); it starts
   on a line of its own whatever the program wrote before. */
static void kei_sim_report(void) {
    if (!getenv("KEI_SIM_REPORT")) return;
    fflush(stdout);
    fprintf(stderr, "\nkei-sim: seed=%llu steps=%llu time_ms=%lld schedule=%016llx\n", (unsigned long long)kei_sim_seed,
            (unsigned long long)kei_sim_steps, (long long)kei_sim_now, (unsigned long long)kei_sim_hash);
}
KEI_STATE(kei_scope kei_sim_scope, {0});
KEI_STATE(kei_task kei_sim_task, {0});
/* Runs the program's main (run) as the first fiber of a simulation. */
static void kei_sim_run(void (*run)(kei_task *)) {
    const char *e = getenv("KEI_SIM_SEED");
    kei_sim_seed = e ? strtoull(e, 0, 10) : 0;
    kei_sim_sched_rng = kei_sim_seed;
    kei_sim_rand_rng = kei_sim_seed ^ UINT64_C(0x5851f42d4c957f2d);
    e = getenv("KEI_SIM_STEPS");
    if (e && strtoull(e, 0, 10) > 0) kei_sim_limit = strtoull(e, 0, 10);
    atexit(kei_sim_report);
    pthread_once(&kei_sched_once, kei_scheds_init);
    kei_cur_sched = &kei_scheds[0];
    kei_sim_task.run = run;
    kei_sim_task.scope = &kei_sim_scope;
    kei_sim_task.own = 1;
    kei_sim_task.state = 1;
    kei_fiber_start(&kei_sim_task);
    kei_sim_sched_main(&kei_scheds[0]);
}
#endif
