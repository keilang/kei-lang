/* ---- std/crypto: thin wrappers over the verified HACL* code above. Every
   wrapper checks its lengths again (the Kei contracts already require them)
   and returns a fresh string; arguments are borrowed. */
static kei_arr *kei_crypto_out(int64_t n) {
    kei_arr *a = kei_arr_alloc(n, 1, 0);
    a->len = n;
    return a;
}
/* HACL* takes 32-bit lengths; longer inputs stop the program rather than
   being truncated. */
static void kei_crypto_len(kei_arr *m) {
    if ((uint64_t)m->len > 0xffffffffu) kei_fail("crypto: input longer than 4 GiB", 0);
}
KEI_LINKED kei_arr *kei_x_crypto_sha256(kei_arr *m) {
    kei_crypto_len(m);
    kei_arr *o = kei_crypto_out(32);
    Hacl_Hash_SHA2_hash_256(o->data, m->data, (uint32_t)m->len);
    return o;
}
KEI_LINKED kei_arr *kei_x_crypto_sha384(kei_arr *m) {
    kei_crypto_len(m);
    kei_arr *o = kei_crypto_out(48);
    Hacl_Hash_SHA2_hash_384(o->data, m->data, (uint32_t)m->len);
    return o;
}
KEI_LINKED kei_arr *kei_x_crypto_sha512(kei_arr *m) {
    kei_crypto_len(m);
    kei_arr *o = kei_crypto_out(64);
    Hacl_Hash_SHA2_hash_512(o->data, m->data, (uint32_t)m->len);
    return o;
}
/* ChaCha20-Poly1305 (RFC 8439): ciphertext followed by the 16-byte tag. */
KEI_LINKED kei_arr *kei_x_crypto_chacha20poly1305_seal(kei_arr *key, kei_arr *nonce, kei_arr *aad, kei_arr *pt) {
    if (key->len != 32 || nonce->len != 12) kei_fail("chacha20poly1305: bad key or nonce length", 0);
    kei_crypto_len(aad); kei_crypto_len(pt);
    kei_arr *o = kei_crypto_out(pt->len + 16);
    Hacl_AEAD_Chacha20Poly1305_encrypt(o->data, o->data + pt->len, pt->data, (uint32_t)pt->len, aad->data, (uint32_t)aad->len, key->data, nonce->data);
    return o;
}
/* A flag byte followed by the plaintext: 1 and the plaintext when the tag
   is valid, a lone 0 otherwise. The unauthenticated plaintext is wiped and
   never returned. Kei turns this into Option<Str>, so no global status. */
KEI_LINKED kei_arr *kei_x_crypto_chacha20poly1305_open(kei_arr *key, kei_arr *nonce, kei_arr *aad, kei_arr *ct) {
    kei_crypto_len(aad); kei_crypto_len(ct);
    if (key->len != 32 || nonce->len != 12 || ct->len < 16) return kei_str_lit("\0", 1);
    int64_t n = ct->len - 16;
    kei_arr *o = kei_crypto_out(n + 1);
    uint32_t r = Hacl_AEAD_Chacha20Poly1305_decrypt(o->data + 1, ct->data, (uint32_t)n, aad->data, (uint32_t)aad->len, key->data, nonce->data, ct->data + n);
    if (r != 0) {
        memset(o->data, 0, (size_t)(n + 1));
        kei_release(o, 0);
        return kei_str_lit("\0", 1);
    }
    o->data[0] = 1;
    return o;
}
KEI_LINKED kei_arr *kei_x_crypto_x25519_public(kei_arr *sk) {
    if (sk->len != 32) kei_fail("x25519: bad key length", 0);
    kei_arr *o = kei_crypto_out(32);
    Hacl_Curve25519_51_secret_to_public(o->data, sk->data);
    return o;
}
/* The shared secret; empty when it is all zero (a low-order public key). */
KEI_LINKED kei_arr *kei_x_crypto_x25519(kei_arr *sk, kei_arr *pk) {
    if (sk->len != 32 || pk->len != 32) kei_fail("x25519: bad key length", 0);
    kei_arr *o = kei_crypto_out(32);
    if (!Hacl_Curve25519_51_ecdh(o->data, sk->data, pk->data)) {
        kei_release(o, 0);
        return kei_str_lit("", 0);
    }
    return o;
}
KEI_LINKED kei_arr *kei_x_crypto_ed25519_public(kei_arr *sk) {
    if (sk->len != 32) kei_fail("ed25519: bad key length", 0);
    kei_arr *o = kei_crypto_out(32);
    Hacl_Ed25519_secret_to_public(o->data, sk->data);
    return o;
}
KEI_LINKED kei_arr *kei_x_crypto_ed25519_sign(kei_arr *sk, kei_arr *m) {
    if (sk->len != 32) kei_fail("ed25519: bad key length", 0);
    kei_crypto_len(m);
    kei_arr *o = kei_crypto_out(64);
    Hacl_Ed25519_sign(o->data, sk->data, (uint32_t)m->len, m->data);
    return o;
}
KEI_LINKED bool kei_x_crypto_ed25519_verify(kei_arr *pk, kei_arr *m, kei_arr *sig) {
    if (pk->len != 32 || sig->len != 64 || (uint64_t)m->len > 0xffffffffu) return false;
    return Hacl_Ed25519_verify(pk->data, (uint32_t)m->len, m->data, sig->data);
}
/* Constant-time equality: the time depends only on the lengths. */
KEI_LINKED bool kei_x_crypto_equal(kei_arr *a, kei_arr *b) {
    if (a->len != b->len) return false;
    unsigned char d = 0;
    for (int64_t i = 0; i < a->len; i++) d |= (unsigned char)(a->data[i] ^ b->data[i]);
    return d == 0;
}
#if defined(_WIN32)
errno_t rand_s(unsigned int *r);
#elif defined(__linux__)
#include <errno.h>
#include <sys/random.h>
#endif
/* n bytes from the operating system's CSPRNG; empty if it fails. */
KEI_LINKED kei_arr *kei_x_crypto_random(int64_t n) {
    if (n <= 0) return kei_str_lit("", 0);
    kei_arr *o = kei_crypto_out(n);
#if defined(KEI_SIM)
    /* under `kei test --simulate` the bytes come from the run's seed */
    for (int64_t i = 0; i < n; i++) o->data[i] = (unsigned char)(kei_sim_next(&kei_sim_rand_rng) >> 56);
#elif defined(_WIN32)
    for (int64_t i = 0; i < n; i++) {
        unsigned int r;
        if (rand_s(&r) != 0) { kei_release(o, 0); return kei_str_lit("", 0); }
        o->data[i] = (unsigned char)r;
    }
#elif defined(__linux__)
    int64_t got = 0;
    while (got < n) {
        ssize_t k = getrandom(o->data + got, (size_t)(n - got), 0);
        if (k < 0) {
            if (errno == EINTR) continue;
            kei_release(o, 0);
            return kei_str_lit("", 0);
        }
        got += k;
    }
#else
    arc4random_buf(o->data, (size_t)n);
#endif
    return o;
}
/* ---- signatures used by WebPKI certificates (ADR 0019). Hash kinds are the
   indices of std/crypto's `Hash`: 0 SHA-256, 1 SHA-384, 2 SHA-512. */
/* ECDSA P-256: `pk` is x||y (64 bytes), `sig` is r||s (64 bytes). HACL*
   checks that the key is a point on the curve and that 0 < r, s < order. */
KEI_LINKED bool kei_x_crypto_p256_verify(int64_t h, kei_arr *pk, kei_arr *m, kei_arr *sig) {
    if (pk->len != 64 || sig->len != 64 || (uint64_t)m->len > 0xffffffffu) return false;
    uint8_t *r = (uint8_t *)sig->data, *s = (uint8_t *)sig->data + 32;
    uint32_t n = (uint32_t)m->len;
    uint8_t *k = (uint8_t *)pk->data, *d = (uint8_t *)m->data;
    switch (h) {
    case 0: return Hacl_P256_ecdsa_verif_p256_sha2(n, d, k, r, s);
    case 1: return Hacl_P256_ecdsa_verif_p256_sha384(n, d, k, r, s);
    case 2: return Hacl_P256_ecdsa_verif_p256_sha512(n, d, k, r, s);
    default: return false;
    }
}
static uint32_t kei_crypto_bits(kei_arr *b) {
    uint32_t bits = (uint32_t)b->len * 8;
    unsigned char c = b->len > 0 ? (unsigned char)b->data[0] : 0;
    for (int i = 7; i >= 0 && !(c >> i & 1); i--) bits--;
    return bits;
}
static Spec_Hash_Definitions_hash_alg kei_crypto_alg(int64_t h) {
    return h == 1 ? Spec_Hash_Definitions_SHA2_384 : h == 2 ? Spec_Hash_Definitions_SHA2_512 : Spec_Hash_Definitions_SHA2_256;
}
/* RSASSA-PSS with MGF1 over the same hash. `n` and `e` are big-endian with
   no leading zero byte; the Kei side bounds their sizes. */
KEI_LINKED bool kei_x_crypto_rsa_pss_verify(int64_t h, kei_arr *n, kei_arr *e, int64_t salt, kei_arr *sig, kei_arr *m) {
    if (h < 0 || h > 2 || n->len < 1 || n->len > 2048 || e->len < 1 || e->len > n->len) return false;
    if (salt < 0 || salt > n->len || sig->len != n->len || (uint64_t)m->len > 0xffffffffu) return false;
    if (n->data[0] == 0 || e->data[0] == 0) return false;
    return Hacl_RSAPSS_rsapss_pkey_verify(kei_crypto_alg(h), kei_crypto_bits(n), kei_crypto_bits(e),
        (uint8_t *)n->data, (uint8_t *)e->data, (uint32_t)salt,
        (uint32_t)sig->len, (uint8_t *)sig->data, (uint32_t)m->len, (uint8_t *)m->data);
}
/* RSASSA-PSS signature of m under the private key (n, e, d), with MGF1 over
   the same hash and the given salt, as len(n) bytes; "" when the key is
   malformed or signing fails. HACL* exponentiates in constant time and
   checks the signature before returning it. d is passed padded to len(n)
   bytes so that its bit length does not leak through dBits. */
KEI_LINKED kei_arr *kei_x_crypto_rsa_pss_sign(int64_t h, kei_arr *n, kei_arr *e, kei_arr *d, kei_arr *salt, kei_arr *m) {
    if (h < 0 || h > 2 || n->len < 1 || n->len > 2048 || e->len < 1 || e->len > n->len || d->len < 1 || d->len > n->len)
        return kei_str_lit("", 0);
    if (salt->len > n->len || (uint64_t)m->len > 0xffffffffu || n->data[0] == 0 || e->data[0] == 0)
        return kei_str_lit("", 0);
    uint8_t *dp = calloc((size_t)n->len, 1);
    if (!dp) return kei_str_lit("", 0);
    memcpy(dp + (n->len - d->len), d->data, (size_t)d->len);
    kei_arr *o = kei_crypto_out(n->len);
    bool ok = Hacl_RSAPSS_rsapss_skey_sign(kei_crypto_alg(h), kei_crypto_bits(n), kei_crypto_bits(e), (uint32_t)n->len * 8,
        (uint8_t *)n->data, (uint8_t *)e->data, dp, (uint32_t)salt->len, (uint8_t *)salt->data,
        (uint32_t)m->len, (uint8_t *)m->data, (uint8_t *)o->data);
    memset(dp, 0, (size_t)n->len);
    free(dp);
    if (!ok) {
        kei_release(o, 0);
        return kei_str_lit("", 0);
    }
    return o;
}
/* The raw RSA public operation s^e mod n, as len(n) big-endian bytes, or ""
   when s >= n, n is even or the sizes are out of range. PKCS#1 v1.5 padding
   is checked in Kei. */
KEI_LINKED kei_arr *kei_x_crypto_rsa_public(kei_arr *n, kei_arr *e, kei_arr *s) {
    if (n->len < 1 || n->len > 2048 || e->len < 1 || e->len > n->len || s->len != n->len) return kei_str_lit("", 0);
    if (n->data[0] == 0 || e->data[0] == 0) return kei_str_lit("", 0);
    uint32_t nb = (uint32_t)n->len, limbs = (nb + 7) / 8, ebits = kei_crypto_bits(e);
    uint64_t *bn = Hacl_Bignum64_new_bn_from_bytes_be(nb, (uint8_t *)n->data);
    uint64_t *bs = Hacl_Bignum64_new_bn_from_bytes_be(nb, (uint8_t *)s->data);
    uint64_t *be = Hacl_Bignum64_new_bn_from_bytes_be((uint32_t)e->len, (uint8_t *)e->data);
    uint64_t *res = calloc(limbs, sizeof(uint64_t));
    kei_arr *o = kei_str_lit("", 0);
    if (bn && bs && be && res && Hacl_Bignum64_mod_exp_vartime(limbs, bn, bs, ebits, be, res)) {
        kei_release(o, 0);
        o = kei_crypto_out(n->len);
        /* bn_to_bytes_be writes `len` bytes from the low end of the limbs. */
        Hacl_Bignum64_bn_to_bytes_be(nb, res, (uint8_t *)o->data);
    }
    free(bn); free(bs); free(be); free(res);
    return o;
}
