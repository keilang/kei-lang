#define KEI_THREADS 1
#include "base.c"
#include "threads.c"
/* Roadmap C2: a producer waits for room in a channel of capacity 1 while
   the scope body waits for the producer to finish before receiving. The
   runtime must stop with status 105 instead of hanging. */
typedef struct { kei_task t; kei_chan *out; } prod;
static void run_prod(kei_task *tt) {
    prod *p = (prod *)tt;
    for (int64_t i = 0; i < 10; i++)
        if (!kei_chan_send(p->out, &i)) break;
    kei_chan_leave(p->out, 1);
}
int main(void) {
    kei_scope sc = {0};
    kei_chan ch;
    kei_chan_init(&ch, 1, sizeof(int64_t), 0);
    prod p;
    memset(&p, 0, sizeof p);
    p.t.run = run_prod;
    p.t.scope = &sc;
    p.out = &ch;
    kei_chan_add(&ch, 1);
    kei_task_spawn_own(&p.t);
    kei_task_wait(&p.t);
    puts("not reached");
    return 0;
}
