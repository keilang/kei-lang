#include <stdio.h>
#include <stdlib.h>

static long count_byte(const char *s, long n, char b) {
    long c = 0;
    for (long i = 0; i < n; i++) c += s[i] == b;
    return c;
}

int main(void) {
    long total = 0;
    for (int r = 0; r < 200; r++) {
        long cap = 16, n = 0;
        char *s = malloc(cap);
        for (long i = 0; i < 200000; i++) {
            if (n + 24 > cap) { cap *= 2; s = realloc(s, cap); }
            n += sprintf(s + n, "%ld,", i);
        }
        long c = count_byte(s, n, ',');
        if (total < 1000000000 && c < 1000000000) total += c;
        free(s);
    }
    printf("%ld\n", total);
    return 0;
}
