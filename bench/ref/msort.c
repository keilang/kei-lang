#include <stdio.h>
#include <stdlib.h>

int main(void) {
    long n = 1000000, check = 0;
    for (int round = 0; round < 5; round++) {
        long *a = malloc(sizeof(long) * n), *b = calloc(n, sizeof(long));
        long x = 12345 + round;
        for (long i = 0; i < n; i++) {
            x = (x * 1103515245 + 12345) % 2147483648;
            a[i] = x;
        }
        for (long w = 1; w < n; w *= 2) {
            for (long lo = 0; lo < n;) {
                long mid = lo + w < n ? lo + w : n, hi = mid + w < n ? mid + w : n;
                long p = lo, q = mid;
                for (long k = lo; k < hi; k++) {
                    if (q >= hi || (p < mid && a[p] <= a[q])) b[k] = a[p++];
                    else b[k] = a[q++];
                }
                lo = hi;
            }
            long *t = a; a = b; b = t;
        }
        int ok = 1;
        for (long i = 1; i < n; i++) if (a[i - 1] > a[i]) ok = 0;
        long v = a[n / 2];
        if (ok && v >= 0) check = (check + v % 1000000007) % 1000000007;
        free(a);
        free(b);
    }
    printf("%ld\n", check);
    return 0;
}
