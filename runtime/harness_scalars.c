
static int64_t kg_int(void) { return ktest_int(); }
static bool kg_bool(void) { return ktest_enum ? ktest_below(2) != 0 : (ktest_next() & 1) != 0; }
static void kp_int(int64_t v) { printf("%lld", (long long)v); }
static void kp_bool(bool v) { printf(v ? "true" : "false"); }
/* an unsigned number of 64 bits, which an Int holds: the top half is negative */
static int64_t ktest_u64(void) { int64_t v = ktest_int(); return ktest_tame && v < 0 ? -v : v; }
/* a number of a fixed-width type (ADR 0017), the ends of its range included */
static int64_t ktest_fixed(int64_t lo, int64_t hi) {
    const int64_t ends[] = { lo, lo + 1, hi - 1, hi, 0, 1 };
    if (ktest_enum) { const int64_t s[] = { 0, 1, hi, lo }; return s[ktest_below(lo ? 4 : 3)]; }
    uint64_t c = ktest_next() % 4;
    const int64_t most = ktest_tame > 1 ? 10 : 1000;
    if (ktest_tame) return (int64_t)(ktest_next() % ((uint64_t)(hi < most ? hi : most) + 1));
    if (c == 0) return ends[ktest_next() % 6];
    if (c == 1) { int64_t v = (int64_t)(ktest_next() % 21) - 10; if (v >= lo) return v; }
    return lo + (int64_t)(ktest_next() % (uint64_t)(hi - lo + 1));
}
/* Towards 0: all the way, half of it, a quarter and so on down to 1; and by 2,
   for a type of even numbers. */
static int ksh_int(int64_t v, int k, int64_t *out) {
    if (v == 0) return 0;
    if (k-- == 0) { *out = 0; return 1; }
    for (int64_t d = v / 2; d != 0; d /= 2) if (k-- == 0) { *out = v - d; return 1; }
    if (k == 0 && (v > 2 || v < -2)) { *out = v > 0 ? v - 2 : v + 2; return 1; }
    return 0;
}
static int ksh_bool(bool v, int k, bool *out) { if (v && k == 0) { *out = false; return 1; } return 0; }
/* F64 (ADR 0033): finite values only, with the edges of the format */
static double kg_f64(void) {
    static const double e[] = { 0.0, -0.0, 1.0, -1.0, 0.5, 0.1, 2.0, 1.7976931348623157e308, -1.7976931348623157e308,
        2.2250738585072014e-308, 4.9406564584124654e-324, -4.9406564584124654e-324, 9007199254740992.0, 1e16, 3.0 };
    if (ktest_enum) { static const double s[] = { 0.0, 1.0, -1.0 }; return s[ktest_below(3)]; }
    uint64_t c = ktest_tame ? 1 : ktest_next() % 4;
    if (c == 0) return e[ktest_next() % (sizeof e / sizeof e[0])];
    if (c == 1) return (double)((int64_t)(ktest_next() % 2001) - 1000) / (double)(1 + ktest_next() % 16);
    for (;;) {
        uint64_t b = ktest_next(); double v; memcpy(&v, &b, sizeof v);
        if (__builtin_isfinite(v)) return v;
    }
}
static void kp_f64(double v) { char b[48]; kei_fmt_f64(b, v); printf("%s", b); }
static int ksh_f64(double v, int k, double *out) {
    double c[3] = { 0.0, __builtin_trunc(v), v / 2 }; int n = 0;
    for (int i = 0; i < 3; i++) {
        if (c[i] == v || !__builtin_isfinite(c[i]) || __builtin_fabs(c[i]) > __builtin_fabs(v)) continue;
        if (n++ == k) { *out = c[i]; return 1; }
    }
    return 0;
}
static kei_arr *kg_str(void) {
    static const char pool[] = "aZ0 _-+*/=<>(){}[]\"\\\n\tx9";
    if (ktest_enum) {
        int64_t m = (int64_t)ktest_below(3); kei_arr *s = kei_arr_alloc(m, 1, 0);
        for (int64_t i = 0; i < m; i++) s->data[i] = (unsigned char)('a' + ktest_below(2));
        return s;
    }
    uint64_t c = ktest_next() % 10; int64_t n = c == 0 ? 0 : (int64_t)(ktest_next() % (c < 8 ? 6 : 24));
    kei_arr *a = kei_arr_alloc(n, 1, 0);
    for (int64_t i = 0; i < n; i++) a->data[i] = (ktest_next() % 8 == 0) ? (unsigned char)(ktest_next() % 256) : (unsigned char)pool[ktest_next() % (sizeof pool - 1)];
    return a;
}
/* a string of exactly n random bytes, for a parameter whose `requires` fixes
   its length (a key, a nonce) */
static kei_arr *ktest_str_len(int64_t n) {
    kei_arr *a = kei_arr_alloc(n, 1, 0);
    for (int64_t i = 0; i < n; i++) a->data[i] = (unsigned char)(ktest_enum ? 'a' + ktest_below(2) : ktest_next() % 256);
    return a;
}
/* the first n bytes of s in quotes */
static void ktest_text(kei_arr *s, int64_t n) {
    int64_t from = 0; /* the bytes from here to i are printed as they are */
    putchar('"');
    for (int64_t i = 0; i < n; i++) {
        unsigned char c = s->data[i];
        if (c >= 32 && c < 127 && c != '"' && c != '\\') continue;
        fwrite(s->data + from, 1, (size_t)(i - from), stdout);
        from = i + 1;
        if (c == '"' || c == '\\') printf("\\%c", c);
        else printf("\\u%04x", c);
    }
    fwrite(s->data + from, 1, (size_t)(n - from), stdout);
    putchar('"');
}
static void kp_str(kei_arr *s) {
    if (!ktest_out_mode || s->len <= KR_LONG) { ktest_text(s, s->len); return; }
    printf("{\"@long\":");
    ktest_text(s, KR_LONG);
    printf(",\"bytes\":%lld,\"hash\":\"%016llx\"}", (long long)s->len, (unsigned long long)ktest_hash(s->data, s->len));
}
static int ksh_str(kei_arr *s, int k, kei_arr **out) {
    if (k < s->len) { /* drop byte k */
        kei_arr *b = kei_arr_alloc(s->len - 1, 1, 0);
        memcpy(b->data, s->data, (size_t)k); memcpy(b->data + k, s->data + k + 1, (size_t)(s->len - k - 1));
        *out = b; return 1;
    }
    k -= (int)s->len;
    for (int64_t i = 0; i < s->len; i++) { /* simplify one byte to 'a' */
        if (s->data[i] == 'a') continue;
        if (k-- == 0) { kei_arr *b = kei_str_lit((const char *)s->data, s->len); b->data[i] = 'a'; *out = b; return 1; }
    }
    return 0;
}
/* Reading inputs back (roadmap X10): `kei verify` hands the harness the
   counterexamples it cannot write as C constants (arrays, structs, enums,
   strings) on standard input, one `NAME {"param":value,..}` line each, in
   the JSON the kp_ functions print. kq_ functions read one value at ktest_at
   and return 0 when the text is not one. */
static const char *ktest_at = "";
static void ktest_ws(void) { while (*ktest_at == ' ' || *ktest_at == '\t') ktest_at++; }
static int ktest_lit(const char *s) { ktest_ws(); size_t n = strlen(s); if (strncmp(ktest_at, s, n) != 0) return 0; ktest_at += n; return 1; }
static int kq_int(int64_t *out) {
    ktest_ws();
    const char *p = ktest_at; int neg = 0; uint64_t v = 0; int any = 0;
    if (*p == '-') { neg = 1; p++; }
    while (*p >= '0' && *p <= '9') { uint64_t d = (uint64_t)(*p - '0'); if (v > (UINT64_MAX - d) / 10) return 0; v = v * 10 + d; p++; any = 1; }
    if (!any || v > (neg ? (uint64_t)INT64_MAX + 1 : (uint64_t)INT64_MAX)) return 0;
    ktest_at = p; *out = neg ? (int64_t)(0 - v) : (int64_t)v; return 1;
}
static int kq_bool(bool *out) { if (ktest_lit("true")) { *out = true; return 1; } if (ktest_lit("false")) { *out = false; return 1; } return 0; }
static int kq_f64(double *out) { ktest_ws(); char *e; double v = strtod(ktest_at, &e); if (e == ktest_at || !__builtin_isfinite(v)) return 0; ktest_at = e; *out = v; return 1; }
static int ktest_hex(char c) { return c >= '0' && c <= '9' ? c - '0' : c >= 'a' && c <= 'f' ? c - 'a' + 10 : c >= 'A' && c <= 'F' ? c - 'A' + 10 : -1; }
static int kq_str(kei_arr **out) {
    ktest_ws();
    if (*ktest_at != '"') return 0;
    const char *p = ktest_at + 1; size_t n = 0, cap = 16; unsigned char *b = malloc(cap);
    if (!b) return 0;
    for (;;) {
        int c = (unsigned char)*p++;
        if (c == '"') break;
        if (c == 0 || c == '\n') { free(b); return 0; }
        if (c == '\\') {
            int e = (unsigned char)*p++;
            if (e == 'n') c = '\n'; else if (e == 't') c = '\t'; else if (e == 'r') c = '\r';
            else if (e == '"' || e == '\\' || e == '/') c = e;
            else if (e == 'u') {
                int h0 = ktest_hex(p[0]), h1 = h0 < 0 ? -1 : ktest_hex(p[1]), h2 = h1 < 0 ? -1 : ktest_hex(p[2]), h3 = h2 < 0 ? -1 : ktest_hex(p[3]);
                if (h3 < 0 || h0 != 0 || h1 != 0) { free(b); return 0; } /* bytes only */
                c = h2 * 16 + h3; p += 4;
            } else { free(b); return 0; }
        }
        if (n == cap) { unsigned char *nb = realloc(b, cap *= 2); if (!nb) { free(b); return 0; } b = nb; }
        b[n++] = (unsigned char)c;
    }
    kei_arr *a = kei_arr_alloc((int64_t)n, 1, 0);
    if (n) memcpy(a->data, b, n);
    free(b); ktest_at = p; *out = a; return 1;
}
/* the input lines, when KEI_INPUTS is set */
static char *ktest_inputs = 0;
static void ktest_inputs_load(void) {
    if (!getenv("KEI_INPUTS")) return;
    size_t n = 0, cap = 4096; char *b = malloc(cap + 1);
    if (!b) return;
    size_t got;
    while ((got = fread(b + n, 1, cap - n, stdin)) > 0) {
        n += got;
        if (n == cap) { char *nb = realloc(b, cap * 2 + 1); if (!nb) break; b = nb; cap *= 2; }
    }
    b[n] = 0; ktest_inputs = b;
}
/* the next input line for function `fn` at or after *pos (its text after
   the name), or 0 */
static const char *ktest_input_next(const char *fn, const char **pos) {
    size_t fl = strlen(fn);
    const char *l = *pos;
    while (l && *l) {
        const char *e = strchr(l, '\n');
        const char *next = e ? e + 1 : l + strlen(l);
        if (strncmp(l, fn, fl) == 0 && l[fl] == ' ') { *pos = next; return l + fl + 1; }
        l = next;
    }
    *pos = l;
    return 0;
}
