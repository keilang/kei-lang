#include <stdio.h>
#include <stdlib.h>

typedef struct Node { struct Node *l, *r; } Node;

static Node *make(int depth) {
    Node *n = malloc(sizeof(Node));
    if (depth == 0) { n->l = n->r = NULL; return n; }
    n->l = make(depth - 1);
    n->r = make(depth - 1);
    return n;
}

static long count(const Node *t) {
    if (!t) return 0;
    long n = 1 + count(t->l) + count(t->r);
    return n > 1000000000 ? 1000000000 : n;
}

static void drop(Node *t) {
    if (!t) return;
    drop(t->l);
    drop(t->r);
    free(t);
}

int main(void) {
    Node *long_lived = make(16);
    long total = 0, iters = 32768;
    for (int d = 4; d <= 16; d += 2) {
        long sum = 0;
        for (long i = 0; i < iters; i++) {
            Node *t = make(d);
            long n = count(t);
            if (sum <= 1000000000 - n) sum += n;
            drop(t);
        }
        printf("%ld\n", sum);
        if (total <= 999000000000) total += sum;
        iters /= 4;
    }
    printf("%ld\n%ld\n", count(long_lived), total);
    drop(long_lived);
    return 0;
}
