#include <stdio.h>

static long steps(long start) {
    long x = start, n = 0;
    while (x != 1 && n < 10000) {
        if (x % 2 == 0) x = x / 2;
        else if (x < 1000000000000000) x = 3 * x + 1;
        else return n;
        n++;
    }
    return n;
}

int main(void) {
    long best = 0, arg = 1;
    for (long i = 1; i < 3000000; i++) {
        long s = steps(i);
        if (s > best) { best = s; arg = i; }
    }
    printf("%ld\n%ld\n", arg, best);
    return 0;
}
