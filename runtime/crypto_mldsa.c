/* ---- std/crypto: ML-DSA (FIPS 204) over the mldsa-native code above, in
   its "pure" form with a context string (Algorithms 2 and 3). The level is
   0, 1 or 2 for ML-DSA-44, -65 and -87. mldsa-native wipes its own secret
   intermediates; these wrappers wipe the copies they make. Arguments are
   borrowed; results are fresh strings. */
static void kei_mldsa_wipe(void *p, size_t n) {
    volatile uint8_t *q = (volatile uint8_t *)p;
    while (n--) *q++ = 0;
}
static const int64_t kei_mldsa_pk_len[3] = { 1312, 1952, 2592 };
static const int64_t kei_mldsa_sk_len[3] = { 2560, 4032, 4896 };
static const int64_t kei_mldsa_sig_len[3] = { 2420, 3309, 4627 };
static int kei_mldsa_level(int64_t level) {
    if (level < 0 || level > 2) kei_fail("mldsa: bad parameter set", 0);
    return (int)level;
}
/* The public key followed by the secret key, from a 32-byte seed (the xi of
   ML-DSA.KeyGen_internal). */
KEI_LINKED kei_arr *kei_x_crypto_mldsa_keygen(int64_t level, kei_arr *seed) {
    int l = kei_mldsa_level(level);
    if (seed->len != 32) kei_fail("mldsa: bad seed length", 0);
    uint8_t pk[2592], sk[4896];
    int r = l == 0 ? kei_mldsa44_keypair_internal(pk, sk, seed->data)
          : l == 1 ? kei_mldsa65_keypair_internal(pk, sk, seed->data)
                   : kei_mldsa87_keypair_internal(pk, sk, seed->data);
    if (r != 0) kei_fail("mldsa: key generation failed", 0);
    int64_t np = kei_mldsa_pk_len[l], ns = kei_mldsa_sk_len[l];
    kei_arr *o = kei_arr_alloc(np + ns, 1, 0);
    memcpy(o->data, pk, (size_t)np);
    memcpy(o->data + np, sk, (size_t)ns);
    kei_mldsa_wipe(sk, sizeof sk);
    return o;
}
/* The signature of `msg` under context `ctx` (at most 255 bytes) with the
   32 bytes `rnd` (all zero for the deterministic variant), or "" in the
   astronomically unlikely case that the rejection loop runs out of
   attempts, or "" for a secret key of the wrong length.
   M' = 0 || len(ctx) || ctx || msg, as in ML-DSA.Sign. */
KEI_LINKED kei_arr *kei_x_crypto_mldsa_sign(int64_t level, kei_arr *sk, kei_arr *msg, kei_arr *ctx, kei_arr *rnd) {
    int l = kei_mldsa_level(level);
    if (ctx->len > 255 || rnd->len != 32) kei_fail("mldsa: bad context or randomness length", 0);
    if (sk->len != kei_mldsa_sk_len[l]) return kei_str_lit("", 0);
    uint8_t pre[257];
    pre[0] = 0;
    pre[1] = (uint8_t)ctx->len;
    if (ctx->len > 0) memcpy(pre + 2, ctx->data, (size_t)ctx->len);
    uint8_t sig[4627];
    size_t prelen = (size_t)ctx->len + 2, mlen = (size_t)msg->len;
    int r = l == 0 ? kei_mldsa44_signature_internal(sig, msg->data, mlen, pre, prelen, rnd->data, sk->data, 0)
          : l == 1 ? kei_mldsa65_signature_internal(sig, msg->data, mlen, pre, prelen, rnd->data, sk->data, 0)
                   : kei_mldsa87_signature_internal(sig, msg->data, mlen, pre, prelen, rnd->data, sk->data, 0);
    if (r != 0) return kei_str_lit("", 0);
    int64_t n = kei_mldsa_sig_len[l];
    kei_arr *o = kei_arr_alloc(n, 1, 0);
    memcpy(o->data, sig, (size_t)n);
    return o;
}
/* The public key that belongs to the secret key `sk`, or "" when `sk` is
   not a well-formed secret key of this level (wrong length, coefficients
   out of range, or a public-key hash tr that does not match). */
KEI_LINKED kei_arr *kei_x_crypto_mldsa_public_of(int64_t level, kei_arr *sk) {
    int l = kei_mldsa_level(level);
    if (sk->len != kei_mldsa_sk_len[l]) return kei_str_lit("", 0);
    uint8_t pk[2592];
    int r = l == 0 ? kei_mldsa44_pk_from_sk(pk, sk->data)
          : l == 1 ? kei_mldsa65_pk_from_sk(pk, sk->data)
                   : kei_mldsa87_pk_from_sk(pk, sk->data);
    if (r != 0) return kei_str_lit("", 0);
    int64_t n = kei_mldsa_pk_len[l];
    kei_arr *o = kei_arr_alloc(n, 1, 0);
    memcpy(o->data, pk, (size_t)n);
    return o;
}
/* Whether `sig` is a valid signature of `msg` under context `ctx` and the
   public key `pk`. Anything of the wrong length is simply invalid. */
KEI_LINKED bool kei_x_crypto_mldsa_verify(int64_t level, kei_arr *pk, kei_arr *msg, kei_arr *ctx, kei_arr *sig) {
    int l = kei_mldsa_level(level);
    if (pk->len != kei_mldsa_pk_len[l] || sig->len != kei_mldsa_sig_len[l] || ctx->len > 255) return false;
    size_t mlen = (size_t)msg->len, clen = (size_t)ctx->len;
    int r = l == 0 ? kei_mldsa44_verify(sig->data, msg->data, mlen, ctx->data, clen, pk->data)
          : l == 1 ? kei_mldsa65_verify(sig->data, msg->data, mlen, ctx->data, clen, pk->data)
                   : kei_mldsa87_verify(sig->data, msg->data, mlen, ctx->data, clen, pk->data);
    return r == 0;
}
