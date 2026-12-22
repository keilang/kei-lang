
static int64_t kg_int_(void) { return kr_int(); }
static bool kg_bool_(void) { return kr_enum ? kr_below(2) != 0 : (kr_next() & 1) != 0; }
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
    if (kr_enum) { static const double s[] = { 0.0, 1.0, -1.0 }; return s[kr_below(3)]; }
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
    if (kr_enum) {
        int64_t m = (int64_t)kr_below(3); kei_arr *s = kei_arr_alloc(m, 1, 0);
        for (int64_t i = 0; i < m; i++) s->data[i] = (unsigned char)('a' + kr_below(2));
        return s;
    }
    uint64_t c = kr_next() % 10; int64_t n = c == 0 ? 0 : (int64_t)(kr_next() % (c < 8 ? 6 : 24));
    kei_arr *a = kei_arr_alloc(n, 1, 0);
    for (int64_t i = 0; i < n; i++) a->data[i] = (kr_next() % 8 == 0) ? (unsigned char)(kr_next() % 256) : (unsigned char)pool[kr_next() % (sizeof pool - 1)];
    return a;
}
/* a string of exactly n random bytes, for a parameter whose `requires` fixes
   its length (a key, a nonce) */
static kei_arr *kg_str_len(int64_t n) {
    kei_arr *a = kei_arr_alloc(n, 1, 0);
    for (int64_t i = 0; i < n; i++) a->data[i] = (unsigned char)(kr_enum ? 'a' + kr_below(2) : kr_next() % 256);
    return a;
}
/* the first n bytes of s in quotes */
static void kp_text(kei_arr *s, int64_t n) {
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
static void kp_str_(kei_arr *s) {
    if (!kr_out_mode || s->len <= KR_LONG) { kp_text(s, s->len); return; }
    printf("{\"@long\":");
    kp_text(s, KR_LONG);
    printf(",\"bytes\":%lld,\"hash\":\"%016llx\"}", (long long)s->len, (unsigned long long)kr_hash(s->data, s->len));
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
/* Reading inputs back (roadmap X10): `kei verify` hands the harness the
   counterexamples it cannot write as C constants (arrays, structs, enums,
   strings) on standard input, one `NAME {"param":value,..}` line each, in
   the JSON the kp_ functions print. kq_ functions read one value at kq_at
   and return 0 when the text is not one. */
static const char *kq_at = "";
static void kq_ws(void) { while (*kq_at == ' ' || *kq_at == '\t') kq_at++; }
static int kq_lit(const char *s) { kq_ws(); size_t n = strlen(s); if (strncmp(kq_at, s, n) != 0) return 0; kq_at += n; return 1; }
static int kq_int_(int64_t *out) {
    kq_ws();
    const char *p = kq_at; int neg = 0; uint64_t v = 0; int any = 0;
    if (*p == '-') { neg = 1; p++; }
    while (*p >= '0' && *p <= '9') { uint64_t d = (uint64_t)(*p - '0'); if (v > (UINT64_MAX - d) / 10) return 0; v = v * 10 + d; p++; any = 1; }
    if (!any || v > (neg ? (uint64_t)INT64_MAX + 1 : (uint64_t)INT64_MAX)) return 0;
    kq_at = p; *out = neg ? (int64_t)(0 - v) : (int64_t)v; return 1;
}
static int kq_bool_(bool *out) { if (kq_lit("true")) { *out = true; return 1; } if (kq_lit("false")) { *out = false; return 1; } return 0; }
static int kq_f64_(double *out) { kq_ws(); char *e; double v = strtod(kq_at, &e); if (e == kq_at || !__builtin_isfinite(v)) return 0; kq_at = e; *out = v; return 1; }
static int kq_hex(char c) { return c >= '0' && c <= '9' ? c - '0' : c >= 'a' && c <= 'f' ? c - 'a' + 10 : c >= 'A' && c <= 'F' ? c - 'A' + 10 : -1; }
static int kq_str_(kei_arr **out) {
    kq_ws();
    if (*kq_at != '"') return 0;
    const char *p = kq_at + 1; size_t n = 0, cap = 16; unsigned char *b = malloc(cap);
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
                int h0 = kq_hex(p[0]), h1 = h0 < 0 ? -1 : kq_hex(p[1]), h2 = h1 < 0 ? -1 : kq_hex(p[2]), h3 = h2 < 0 ? -1 : kq_hex(p[3]);
                if (h3 < 0 || h0 != 0 || h1 != 0) { free(b); return 0; } /* bytes only */
                c = h2 * 16 + h3; p += 4;
            } else { free(b); return 0; }
        }
        if (n == cap) { unsigned char *nb = realloc(b, cap *= 2); if (!nb) { free(b); return 0; } b = nb; }
        b[n++] = (unsigned char)c;
    }
    kei_arr *a = kei_arr_alloc((int64_t)n, 1, 0);
    if (n) memcpy(a->data, b, n);
    free(b); kq_at = p; *out = a; return 1;
}
/* the input lines, when KEI_INPUTS is set */
static char *kr_inputs = 0;
static void kr_inputs_load(void) {
    if (!getenv("KEI_INPUTS")) return;
    size_t n = 0, cap = 4096; char *b = malloc(cap + 1);
    if (!b) return;
    size_t got;
    while ((got = fread(b + n, 1, cap - n, stdin)) > 0) {
        n += got;
        if (n == cap) { char *nb = realloc(b, cap * 2 + 1); if (!nb) break; b = nb; cap *= 2; }
    }
    b[n] = 0; kr_inputs = b;
}
/* the next input line for function `fn` at or after *pos (its text after
   the name), or 0 */
static const char *kr_input_next(const char *fn, const char **pos) {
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
