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
static kei_arr *kei_x_crypto_sha256(kei_arr *m) {
    kei_crypto_len(m);
    kei_arr *o = kei_crypto_out(32);
    Hacl_Hash_SHA2_hash_256(o->data, m->data, (uint32_t)m->len);
    return o;
}
static kei_arr *kei_x_crypto_sha384(kei_arr *m) {
    kei_crypto_len(m);
    kei_arr *o = kei_crypto_out(48);
    Hacl_Hash_SHA2_hash_384(o->data, m->data, (uint32_t)m->len);
    return o;
}
static kei_arr *kei_x_crypto_sha512(kei_arr *m) {
    kei_crypto_len(m);
    kei_arr *o = kei_crypto_out(64);
    Hacl_Hash_SHA2_hash_512(o->data, m->data, (uint32_t)m->len);
    return o;
}
/* ChaCha20-Poly1305 (RFC 8439): ciphertext followed by the 16-byte tag. */
static kei_arr *kei_x_crypto_chacha20poly1305_seal(kei_arr *key, kei_arr *nonce, kei_arr *aad, kei_arr *pt) {
    if (key->len != 32 || nonce->len != 12) kei_fail("chacha20poly1305: bad key or nonce length", 0);
    kei_crypto_len(aad); kei_crypto_len(pt);
    kei_arr *o = kei_crypto_out(pt->len + 16);
    Hacl_AEAD_Chacha20Poly1305_encrypt(o->data, o->data + pt->len, pt->data, (uint32_t)pt->len, aad->data, (uint32_t)aad->len, key->data, nonce->data);
    return o;
}
/* A flag byte followed by the plaintext: 1 and the plaintext when the tag
   is valid, a lone 0 otherwise. The unauthenticated plaintext is wiped and
   never returned. Kei turns this into Option<Str>, so no global status. */
static kei_arr *kei_x_crypto_chacha20poly1305_open(kei_arr *key, kei_arr *nonce, kei_arr *aad, kei_arr *ct) {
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
static kei_arr *kei_x_crypto_x25519_public(kei_arr *sk) {
    if (sk->len != 32) kei_fail("x25519: bad key length", 0);
    kei_arr *o = kei_crypto_out(32);
    Hacl_Curve25519_51_secret_to_public(o->data, sk->data);
    return o;
}
/* The shared secret; empty when it is all zero (a low-order public key). */
static kei_arr *kei_x_crypto_x25519(kei_arr *sk, kei_arr *pk) {
    if (sk->len != 32 || pk->len != 32) kei_fail("x25519: bad key length", 0);
    kei_arr *o = kei_crypto_out(32);
    if (!Hacl_Curve25519_51_ecdh(o->data, sk->data, pk->data)) {
        kei_release(o, 0);
        return kei_str_lit("", 0);
    }
    return o;
}
static kei_arr *kei_x_crypto_ed25519_public(kei_arr *sk) {
    if (sk->len != 32) kei_fail("ed25519: bad key length", 0);
    kei_arr *o = kei_crypto_out(32);
    Hacl_Ed25519_secret_to_public(o->data, sk->data);
    return o;
}
static kei_arr *kei_x_crypto_ed25519_sign(kei_arr *sk, kei_arr *m) {
    if (sk->len != 32) kei_fail("ed25519: bad key length", 0);
    kei_crypto_len(m);
    kei_arr *o = kei_crypto_out(64);
    Hacl_Ed25519_sign(o->data, sk->data, (uint32_t)m->len, m->data);
    return o;
}
static bool kei_x_crypto_ed25519_verify(kei_arr *pk, kei_arr *m, kei_arr *sig) {
    if (pk->len != 32 || sig->len != 64 || (uint64_t)m->len > 0xffffffffu) return false;
    return Hacl_Ed25519_verify(pk->data, (uint32_t)m->len, m->data, sig->data);
}
/* Constant-time equality: the time depends only on the lengths. */
static bool kei_x_crypto_equal(kei_arr *a, kei_arr *b) {
    if (a->len != b->len) return false;
    unsigned char d = 0;
    for (int64_t i = 0; i < a->len; i++) d |= (unsigned char)(a->data[i] ^ b->data[i]);
    return d == 0;
}
#if defined(_WIN32)
errno_t rand_s(unsigned int *r);
#elif defined(__linux__)
#include <sys/random.h>
#endif
/* n bytes from the operating system's CSPRNG; empty if it fails. */
static kei_arr *kei_x_crypto_random(int64_t n) {
    if (n <= 0) return kei_str_lit("", 0);
    kei_arr *o = kei_crypto_out(n);
#if defined(_WIN32)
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
