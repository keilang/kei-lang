#include <stdio.h>
#include <stdlib.h>
#include <stdbool.h>
#include <stdint.h>
static int64_t count_primes(int64_t n) {
    bool *is = malloc(n); for (int64_t i = 0; i < n; i++) is[i] = true;
    int64_t count = 0;
    for (int64_t i = 2; i < n; i++) if (is[i]) { count++; for (int64_t j = i * 2; j < n; j += i) is[j] = false; }
    free(is); return count;
}
int main(void) { int64_t t = 0; for (int r = 0; r < 20; r++) t += count_primes(5000000); printf("%lld\n", (long long)t); }
