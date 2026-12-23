/* `kei test --erased` (roadmap R7, ADR 0128): each case also calls the
   function as `kei build` compiles it, without run-time checks and optimized,
   from a file of its own that is linked with the harness. Both results are
   printed, in memory, and have to read the same. While ktest_to is set, what
   the harness prints goes there. */
static FILE *ktest_to = 0;
static FILE *ktest_out(void) { return ktest_to ? ktest_to : stdout; }
static char *ktest_said[2]; /* the results with checks and without, printed */
static size_t ktest_length[2];
static void ktest_listen(int k) {
    ktest_to = open_memstream(&ktest_said[k], &ktest_length[k]);
    if (!ktest_to) kei_no_memory();
}
static void ktest_heard(void) {
    if (fclose(ktest_to) != 0) kei_no_memory();
    ktest_to = 0;
}
/* The case fails, at the line of its function, if the results differ. */
static void ktest_compare(int line) {
    static char message[1024];
    if (ktest_length[0] != ktest_length[1] || memcmp(ktest_said[0], ktest_said[1], ktest_length[0]) != 0) {
        snprintf(message, sizeof message, "without run-time checks the result is %.400s%s, not %.400s%s", ktest_said[1], ktest_length[1] > 400 ? ".." : "", ktest_said[0], ktest_length[0] > 400 ? ".." : "");
        kei_fail(message, line);
    }
    free(ktest_said[0]); free(ktest_said[1]);
}
#undef stdout
#define stdout ktest_out()
#undef printf
#define printf(...) fprintf(ktest_out(), __VA_ARGS__)
#undef putchar
#define putchar(c) putc(c, ktest_out())

