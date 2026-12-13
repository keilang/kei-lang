#define KEI_THREADS 1
#include "base.c"
#include "threads.c"
typedef struct { kei_task t; int64_t n; int64_t r; } fj;
static void run_fib(kei_task *tt) {
    fj *j = (fj *)tt;
    if (j->n < 12) { int64_t a=0,b=1; for (int i=0;i<j->n;i++){int64_t c=a+b;a=b;b=c;} j->r=a; return; }
    kei_scope sc = {0};
    fj x = {{run_fib,&sc,0,0}, j->n-1, 0}, y = {{run_fib,&sc,0,0}, j->n-2, 0};
    kei_task_spawn(&x.t); kei_task_spawn(&y.t);
    kei_task_wait(&y.t); kei_task_wait(&x.t);
    j->r = x.r + y.r;
}
int main(void) {
    kei_threads_start();
    kei_scope sc = {0};
    fj r = {{run_fib,&sc,0,0}, 27, 0};
    kei_task_spawn(&r.t); kei_task_wait(&r.t);
    printf("%lld\n", (long long)r.r);
    return r.r != 196418;
}
