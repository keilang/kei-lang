/* ---- std/crypto: ML-KEM-768 and -1024 (FIPS 203) and SHA3-256 over the verified
   libcrux code above. The extracted C does not wipe secrets, so these
   wrappers wipe every secret stack copy they make. Arguments are borrowed;
   results are fresh strings. */
static void kei_mlkem_wipe(void *p, size_t n) {
    volatile uint8_t *q = (volatile uint8_t *)p;
    while (n--) *q++ = 0;
}
KEI_LINKED kei_arr *kei_x_crypto_sha3_256(kei_arr *m) {
    kei_arr *o = kei_arr_alloc(32, 1, 0);
    Eurydice_mut_borrow_slice_u8 out = { o->data, 32 };
    Eurydice_borrow_slice_u8 in = { m->data, (size_t)m->len };
    libcrux_sha3_portable_sha256(out, in);
    return o;
}
/* The encapsulation key (1184 bytes) followed by the decapsulation key
   (2400 bytes), from a 64-byte seed (d || z of FIPS 203). */
KEI_LINKED kei_arr *kei_x_crypto_mlkem768_keygen(kei_arr *seed) {
    if (seed->len != 64) kei_fail("mlkem768: bad seed length", 0);
    Eurydice_arr_c7 r;
    memcpy(r.data, seed->data, 64);
    libcrux_ml_kem_mlkem768_MlKem768KeyPair kp = libcrux_ml_kem_mlkem768_portable_generate_key_pair(r);
    kei_arr *o = kei_arr_alloc(1184 + 2400, 1, 0);
    memcpy(o->data, kp.pk.data, 1184);
    memcpy(o->data + 1184, kp.sk.data, 2400);
    kei_mlkem_wipe(&r, sizeof r);
    kei_mlkem_wipe(&kp, sizeof kp);
    return o;
}
/* The ciphertext (1088 bytes) followed by the shared secret (32 bytes), or
   "" when `ek` fails the input check of FIPS 203 (wrong length, or a
   coefficient that is not reduced modulo q). */
KEI_LINKED kei_arr *kei_x_crypto_mlkem768_encaps(kei_arr *ek, kei_arr *rand) {
    if (rand->len != 32) kei_fail("mlkem768: bad randomness length", 0);
    if (ek->len != 1184) return kei_str_lit("", 0);
    Eurydice_arr_5f pk;
    memcpy(pk.data, ek->data, 1184);
    if (!libcrux_ml_kem_mlkem768_portable_validate_public_key(&pk)) return kei_str_lit("", 0);
    Eurydice_arr_ec m;
    memcpy(m.data, rand->data, 32);
    tuple_f4 c = libcrux_ml_kem_mlkem768_portable_encapsulate(&pk, m);
    kei_arr *o = kei_arr_alloc(1088 + 32, 1, 0);
    memcpy(o->data, c.fst.data, 1088);
    memcpy(o->data + 1088, c.snd.data, 32);
    kei_mlkem_wipe(&m, sizeof m);
    kei_mlkem_wipe(&c, sizeof c);
    return o;
}
/* The 32-byte shared secret. A malformed ciphertext gives a pseudorandom
   secret (implicit rejection), so the handshake fails later, at Finished. */
KEI_LINKED kei_arr *kei_x_crypto_mlkem768_decaps(kei_arr *dk, kei_arr *ct) {
    if (dk->len != 2400 || ct->len != 1088) kei_fail("mlkem768: bad key or ciphertext length", 0);
    Eurydice_arr_7d sk;
    Eurydice_arr_2b c;
    memcpy(sk.data, dk->data, 2400);
    memcpy(c.data, ct->data, 1088);
    Eurydice_arr_ec s = libcrux_ml_kem_mlkem768_portable_decapsulate(&sk, &c);
    kei_arr *o = kei_arr_alloc(32, 1, 0);
    memcpy(o->data, s.data, 32);
    kei_mlkem_wipe(&sk, sizeof sk);
    kei_mlkem_wipe(&s, sizeof s);
    return o;
}
/* ML-KEM-1024, the same three operations with the larger sizes: an
   encapsulation key of 1568 bytes, a decapsulation key of 3168 bytes and a
   ciphertext of 1568 bytes. */
KEI_LINKED kei_arr *kei_x_crypto_mlkem1024_keygen(kei_arr *seed) {
    if (seed->len != 64) kei_fail("mlkem1024: bad seed length", 0);
    Eurydice_arr_c7 r;
    memcpy(r.data, seed->data, 64);
    libcrux_ml_kem_mlkem1024_MlKem1024KeyPair kp = libcrux_ml_kem_mlkem1024_portable_generate_key_pair(r);
    kei_arr *o = kei_arr_alloc(1568 + 3168, 1, 0);
    memcpy(o->data, kp.pk.data, 1568);
    memcpy(o->data + 1568, kp.sk.data, 3168);
    kei_mlkem_wipe(&r, sizeof r);
    kei_mlkem_wipe(&kp, sizeof kp);
    return o;
}
KEI_LINKED kei_arr *kei_x_crypto_mlkem1024_encaps(kei_arr *ek, kei_arr *rand) {
    if (rand->len != 32) kei_fail("mlkem1024: bad randomness length", 0);
    if (ek->len != 1568) return kei_str_lit("", 0);
    Eurydice_arr_d1 pk;
    memcpy(pk.data, ek->data, 1568);
    if (!libcrux_ml_kem_mlkem1024_portable_validate_public_key(&pk)) return kei_str_lit("", 0);
    Eurydice_arr_ec m;
    memcpy(m.data, rand->data, 32);
    tuple_25 c = libcrux_ml_kem_mlkem1024_portable_encapsulate(&pk, m);
    kei_arr *o = kei_arr_alloc(1568 + 32, 1, 0);
    memcpy(o->data, c.fst.data, 1568);
    memcpy(o->data + 1568, c.snd.data, 32);
    kei_mlkem_wipe(&m, sizeof m);
    kei_mlkem_wipe(&c, sizeof c);
    return o;
}
KEI_LINKED kei_arr *kei_x_crypto_mlkem1024_decaps(kei_arr *dk, kei_arr *ct) {
    if (dk->len != 3168 || ct->len != 1568) kei_fail("mlkem1024: bad key or ciphertext length", 0);
    Eurydice_arr_a8 sk;
    Eurydice_arr_d1 c;
    memcpy(sk.data, dk->data, 3168);
    memcpy(c.data, ct->data, 1568);
    Eurydice_arr_ec s = libcrux_ml_kem_mlkem1024_portable_decapsulate(&sk, &c);
    kei_arr *o = kei_arr_alloc(32, 1, 0);
    memcpy(o->data, s.data, 32);
    kei_mlkem_wipe(&sk, sizeof sk);
    kei_mlkem_wipe(&s, sizeof s);
    return o;
}
