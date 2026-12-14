#define KEI_THREADS 1
#include "base.c"
#include "threads.c"
/* Roadmap C2a: channels between tasks on threads of their own.
   1. P producers send (id, i) for i < M into a channel of capacity C; the
      scope body receives everything: per producer the values come in order
      (FIFO) and none is lost or repeated; the channel never holds more than C.
      P, M and C are drawn at random (fixed seed) for each of 20 rounds.
   2. A pipeline of strings: producers -> 2 workers (append "!") -> body;
      every buffer is freed (KEI_TRACK_ALLOC reports live=0).
   3. Receivers gone: the body stops receiving early; senders get false and
      finish instead of waiting for ever. */
static void drop_str(void *p) { kei_release(*(kei_arr **)p, 0); }
typedef struct { kei_task t; kei_chan *out; int64_t id, m; } prod;
static void run_prod(kei_task *tt) {
    prod *p = (prod *)tt;
    for (int64_t i = 0; i < p->m; i++) {
        int64_t v = p->id * 1000000 + i;
        if (!kei_chan_send(p->out, &v)) break;
    }
    kei_chan_leave(p->out, 1);
}
typedef struct { kei_task t; kei_chan *out; int64_t id, m; } sprod;
static void run_sprod(kei_task *tt) {
    sprod *p = (sprod *)tt;
    for (int64_t i = 0; i < p->m; i++) {
        kei_arr *s = kei_str_of_int(p->id * 1000 + i);
        if (!kei_chan_send(p->out, &s)) { kei_release(s, 0); break; }
    }
    kei_chan_leave(p->out, 1);
}
typedef struct { kei_task t; kei_chan *in, *out; } worker;
static void run_worker(kei_task *tt) {
    worker *w = (worker *)tt;
    kei_arr *s;
    while (kei_chan_recv(w->in, &s)) {
        kei_str_append(&s, KEI_LIT("!", 1), 0);
        if (!kei_chan_send(w->out, &s)) { kei_release(s, 0); break; }
    }
    kei_chan_leave(w->in, 0);
    kei_chan_leave(w->out, 1);
}
int main(void) {
    enum { PMAX = 6 };
    uint64_t seed = 0x9e3779b97f4a7c15u;
    for (int round = 0; round < 20; round++) {
        seed = seed * 6364136223846793005u + 1442695040888963407u;
        int P = 1 + (int)((seed >> 33) % PMAX);
        int64_t M = 1 + (int64_t)((seed >> 17) % 3000);
        int64_t C = 1 + (int64_t)((seed >> 45) % 8);
        kei_scope sc = {0};
        kei_chan ch;
        kei_chan_init(&ch, C, sizeof(int64_t), 0);
        prod ps[PMAX];
        for (int i = 0; i < P; i++) {
            memset(&ps[i], 0, sizeof ps[i]);
            ps[i].t.run = run_prod; ps[i].t.scope = &sc; ps[i].out = &ch; ps[i].id = i; ps[i].m = M;
            kei_chan_add(&ch, 1);
            kei_task_spawn_own(&ps[i].t);
        }
        /* the body starts no more senders: the channel may close */
        kei_chan_body_spawned(&ch);
        int64_t next[PMAX] = {0}, got = 0;
        int64_t v;
        while (kei_chan_recv(&ch, &v)) {
            int64_t id = v / 1000000, i = v % 1000000;
            if (id < 0 || id >= P || i != next[id]) { printf("out of order: %lld\n", (long long)v); return 1; }
            int64_t held = kei_chan_len(&ch);
            if (held > C) { puts("over capacity"); return 1; }
            next[id]++;
            got++;
        }
        kei_chan_body_done(&ch);
        for (int i = 0; i < P; i++) kei_task_wait(&ps[i].t);
        kei_chan_free(&ch);
        if (got != P * M) { printf("got %lld\n", (long long)got); return 1; }
    }
    puts("fifo ok");
    {
        kei_scope sc = {0};
        kei_chan a, b;
        kei_chan_init(&a, 2, sizeof(kei_arr *), drop_str);
        kei_chan_init(&b, 3, sizeof(kei_arr *), drop_str);
        sprod ps[3];
        worker ws[2];
        for (int i = 0; i < 3; i++) {
            memset(&ps[i], 0, sizeof ps[i]);
            ps[i].t.run = run_sprod; ps[i].t.scope = &sc; ps[i].out = &a; ps[i].id = i; ps[i].m = 2000;
            kei_chan_add(&a, 1);
            kei_task_spawn_own(&ps[i].t);
        }
        for (int i = 0; i < 2; i++) {
            memset(&ws[i], 0, sizeof ws[i]);
            ws[i].t.run = run_worker; ws[i].t.scope = &sc; ws[i].in = &a; ws[i].out = &b;
            kei_chan_add(&a, 0);
            kei_chan_add(&b, 1);
            kei_task_spawn_own(&ws[i].t);
        }
        kei_chan_body_spawned(&b);
        /* the body only receives from b */
        kei_chan_body_done(&a);
        int64_t n = 0, bang = 0;
        kei_arr *s;
        while (kei_chan_recv(&b, &s)) { n++; bang += s->len > 0 && s->data[s->len - 1] == '!'; kei_release(s, 0); }
        kei_chan_body_done(&b);
        for (int i = 0; i < 3; i++) kei_task_wait(&ps[i].t);
        for (int i = 0; i < 2; i++) kei_task_wait(&ws[i].t);
        kei_chan_free(&a);
        kei_chan_free(&b);
        printf("pipeline %lld %lld\n", (long long)n, (long long)bang);
    }
    {
        kei_scope sc = {0};
        kei_chan a;
        kei_chan_init(&a, 4, sizeof(kei_arr *), drop_str);
        sprod ps[3];
        for (int i = 0; i < 3; i++) {
            memset(&ps[i], 0, sizeof ps[i]);
            ps[i].t.run = run_sprod; ps[i].t.scope = &sc; ps[i].out = &a; ps[i].id = i; ps[i].m = 1000000;
            kei_chan_add(&a, 1);
            kei_task_spawn_own(&ps[i].t);
        }
        kei_chan_body_spawned(&a);
        kei_arr *s;
        for (int i = 0; i < 10 && kei_chan_recv(&a, &s); i++) kei_release(s, 0);
        kei_chan_body_done(&a);
        for (int i = 0; i < 3; i++) kei_task_wait(&ps[i].t);
        kei_chan_free(&a);
        puts("early stop ok");
    }
    return 0;
}
