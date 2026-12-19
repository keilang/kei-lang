#include <stdio.h>
#include <stdlib.h>

typedef struct { long id, bal; } Acct;

static long total(const Acct *xs, long n) {
    long s = 0;
    for (long i = 0; i < n; i++) {
        long b = xs[i].bal;
        if (b > -1000000000 && b < 1000000000 && s > -1000000000000 && s < 1000000000000) s += b;
    }
    return s;
}

int main(void) {
    long n = 100000;
    Acct *xs = malloc(sizeof(Acct) * n);
    for (long i = 0; i < n; i++) xs[i] = (Acct){i, i % 100};
    long acc = 0;
    for (int r = 0; r < 2000; r++) {
        for (long k = 0; k < n; k++) {
            Acct a = xs[k];
            if (a.bal < 1000000) a.bal++;
            xs[k] = a;
        }
        long t = total(xs, n);
        if (acc < 1000000000000 && acc > -1000000000000 && t > -1000000000000 && t < 1000000000000) acc += t;
    }
    printf("%ld\n", acc);
    free(xs);
    return 0;
}
