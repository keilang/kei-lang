
static int64_t kg_int_(void) { return kr_int(); }
static bool kg_bool_(void) { return (kr_next() & 1) != 0; }
static void kp_int_(int64_t v) { printf("%lld", (long long)v); }
static void kp_bool_(bool v) { printf(v ? "true" : "false"); }
static int ks_int_(int64_t v, int k, int64_t *out) {
    int64_t c[3] = { 0, v / 2, v > 0 ? v - 1 : v + 1 }; int n = 0;
    for (int i = 0; i < 3; i++) {
        if (c[i] == v) continue;
        if (v < 0 ? c[i] < v : c[i] > v) continue;
        if (n++ == k) { *out = c[i]; return 1; }
    }
    return 0;
}
static int ks_bool_(bool v, int k, bool *out) { if (v && k == 0) { *out = false; return 1; } return 0; }
/* F64 (ADR 0033): finite values only, with the edges of the format */
static double kg_f64_(void) {
    static const double e[] = { 0.0, -0.0, 1.0, -1.0, 0.5, 0.1, 2.0, 1.7976931348623157e308, -1.7976931348623157e308,
        2.2250738585072014e-308, 4.9406564584124654e-324, -4.9406564584124654e-324, 9007199254740992.0, 1e16, 3.0 };
    uint64_t c = kr_next() % 4;
    if (c == 0) return e[kr_next() % (sizeof e / sizeof e[0])];
    if (c == 1) return (double)((int64_t)(kr_next() % 2001) - 1000) / (double)(1 + kr_next() % 16);
    for (;;) {
        uint64_t b = kr_next(); double v; memcpy(&v, &b, sizeof v);
        if (__builtin_isfinite(v)) return v;
    }
}
static void kp_f64_(double v) { char b[48]; kei_fmt_f64(b, v); printf("%s", b); }
static int ks_f64_(double v, int k, double *out) {
    double c[3] = { 0.0, __builtin_trunc(v), v / 2 }; int n = 0;
    for (int i = 0; i < 3; i++) {
        if (c[i] == v || !__builtin_isfinite(c[i]) || __builtin_fabs(c[i]) > __builtin_fabs(v)) continue;
        if (n++ == k) { *out = c[i]; return 1; }
    }
    return 0;
}
static kei_arr *kg_str_(void) {
    static const char pool[] = "aZ0 _-+*/=<>(){}[]\"\\\n\tx9";
    uint64_t c = kr_next() % 10; int64_t n = c == 0 ? 0 : (int64_t)(kr_next() % (c < 8 ? 6 : 24));
    kei_arr *a = kei_arr_alloc(n, 1, 0);
    for (int64_t i = 0; i < n; i++) a->data[i] = (kr_next() % 8 == 0) ? (unsigned char)(kr_next() % 256) : (unsigned char)pool[kr_next() % (sizeof pool - 1)];
    return a;
}
/* a string of exactly n random bytes, for a parameter whose `requires` fixes
   its length (a key, a nonce) */
static kei_arr *kg_str_len(int64_t n) {
    kei_arr *a = kei_arr_alloc(n, 1, 0);
    for (int64_t i = 0; i < n; i++) a->data[i] = (unsigned char)(kr_next() % 256);
    return a;
}
static void kp_str_(kei_arr *s) {
    putchar('"');
    for (int64_t i = 0; i < s->len; i++) {
        unsigned char c = s->data[i];
        if (c == '"' || c == '\\') printf("\\%c", c);
        else if (c >= 32 && c < 127) putchar(c);
        else printf("\\u%04x", c);
    }
    putchar('"');
}
static int ks_str_(kei_arr *s, int k, kei_arr **out) {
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
