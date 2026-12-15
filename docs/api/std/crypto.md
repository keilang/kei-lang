# Package `std/crypto`

std/crypto: hashes, MACs, key derivation, an AEAD, key agreement and
signatures for TLS 1.3 and for applications.

The primitives are HACL* code (formally verified C from Project Everest,
bundled in runtime/hacl): SHA-2, ChaCha20-Poly1305, X25519 and Ed25519,
plus ECDSA P-256 and RSA for certificate verification. The post-quantum
ML-KEM-768/1024 and SHA-3 are libcrux code (runtime/libcrux), and the
post-quantum signature ML-DSA is mldsa-native code (runtime/mldsa). HMAC, HKDF and
PKCS#1 v1.5 padding are written in Kei. Only modern algorithms are offered
(ADR 0006): there is no MD5, SHA-1, RC4 or CBC here, and none will be
added. P-256 and RSA verify signatures in certificate chains only
(ADR 0019); RSA-PSS can also sign, for TLS servers. There is no RSA
encryption, no PKCS#1 v1.5 signing and no P-256 signing.

Byte strings are `Str`, and secret ones (keys, shared secrets, seeds,
plaintexts) are `Secret<Str>` (ADR 0064): code that holds one cannot
branch on it, index with it, compare it with `==` or print it, and only
`declassify` makes it public. Lengths are public and part of every
contract, so a key or nonce of the wrong size is a proof failure at the
call site, not a runtime surprise. Failures that depend on data (a forged tag, a bad
public key) come back as `None` or `false`, never as an exception.
The `crypto_` functions are implemented by the runtime; their contracts
are part of the trusted base listed by `kei cert`.

## Contents

- [`Hash`](#hash)
- [`MlKemKeys`](#mlkemkeys)
- [`Encapsulated`](#encapsulated)
- [`MlDsa`](#mldsa)
- [`MlDsaKeys`](#mldsakeys)
- [`mlkem_keys_ok`](#mlkem_keys_ok)
- [`mlkem1024_keys_ok`](#mlkem1024_keys_ok)
- [`mldsa_keys_ok`](#mldsa_keys_ok)
- [`size`](#size)
- [`block_size`](#block_size)
- [`hash`](#hash-1)
- [`sha256`](#sha256)
- [`sha384`](#sha384)
- [`sha512`](#sha512)
- [`hmac`](#hmac)
- [`hkdf_extract`](#hkdf_extract)
- [`hkdf_expand`](#hkdf_expand)
- [`seal`](#seal)
- [`open`](#open)
- [`x25519_public`](#x25519_public)
- [`x25519`](#x25519)
- [`ed25519_public`](#ed25519_public)
- [`ed25519_sign`](#ed25519_sign)
- [`ed25519_verify`](#ed25519_verify)
- [`p256_verify`](#p256_verify)
- [`rsa_key_ok`](#rsa_key_ok)
- [`rsa_pkcs1_verify`](#rsa_pkcs1_verify)
- [`rsa_pss_verify`](#rsa_pss_verify)
- [`rsa_pss_sign`](#rsa_pss_sign)
- [`sha3_256`](#sha3_256)
- [`mlkem768_keygen`](#mlkem768_keygen)
- [`mlkem768_generate`](#mlkem768_generate)
- [`mlkem768_encaps`](#mlkem768_encaps)
- [`mlkem768_encaps_random`](#mlkem768_encaps_random)
- [`mlkem768_decaps`](#mlkem768_decaps)
- [`mlkem1024_keygen`](#mlkem1024_keygen)
- [`mlkem1024_generate`](#mlkem1024_generate)
- [`mlkem1024_encaps`](#mlkem1024_encaps)
- [`mlkem1024_encaps_random`](#mlkem1024_encaps_random)
- [`mlkem1024_decaps`](#mlkem1024_decaps)
- [`mldsa_public_size`](#mldsa_public_size)
- [`mldsa_secret_size`](#mldsa_secret_size)
- [`mldsa_signature_size`](#mldsa_signature_size)
- [`mldsa_keygen`](#mldsa_keygen)
- [`mldsa_generate`](#mldsa_generate)
- [`mldsa_public_from_secret`](#mldsa_public_from_secret)
- [`mldsa_sign`](#mldsa_sign)
- [`mldsa_sign_random`](#mldsa_sign_random)
- [`mldsa_verify`](#mldsa_verify)
- [`equal`](#equal)
- [`random`](#random)

## Types

### `Hash`

```kei
pub enum Hash { Sha256, Sha384, Sha512 }
```

A hash function of the SHA-2 family.

### `MlKemKeys`

```kei
pub struct MlKemKeys {
    ek: Str,
    dk: Secret<Str>,
}
```

An ML-KEM-768 key pair: the encapsulation key is public, the
decapsulation key is secret.

### `Encapsulated`

```kei
pub struct Encapsulated {
    ct: Str,
    secret: Secret<Str>,
}
```

A ciphertext for the holder of the decapsulation key, and the shared
secret it carries.

### `MlDsa`

```kei
pub enum MlDsa { MlDsa44, MlDsa65, MlDsa87 }
```

A parameter set: ML-DSA-44 (category 2), ML-DSA-65 (category 3) and
ML-DSA-87 (category 5).

### `MlDsaKeys`

```kei
pub struct MlDsaKeys {
    public: Str,
    secret: Secret<Str>,
}
```

An ML-DSA key pair: the public key verifies, the secret key signs.

## Specifications

### `mlkem_keys_ok`

```kei
pub spec fn mlkem_keys_ok(k: MlKemKeys) -> Bool {
    return len(k.ek) == 1184 && len(k.dk) == 2400
}
```

Whether `k` has the sizes of ML-KEM-768 keys.

### `mlkem1024_keys_ok`

```kei
pub spec fn mlkem1024_keys_ok(k: MlKemKeys) -> Bool {
    return len(k.ek) == 1568 && len(k.dk) == 3168
}
```

Whether `k` has the sizes of ML-KEM-1024 keys.

### `mldsa_keys_ok`

```kei
pub spec fn mldsa_keys_ok(p: MlDsa, k: MlDsaKeys) -> Bool {
    return len(k.public) == mldsa_public_size(p) && len(k.secret) == mldsa_secret_size(p)
}
```

Whether `k` has the sizes of `p`'s keys.

## Functions

### `size`

```kei
pub fn size(h: Hash) -> Int {
    return if h is Sha256 { 32 } else if h is Sha384 { 48 } else { 64 }
}
```

The digest length in bytes.

### `block_size`

```kei
pub fn block_size(h: Hash) -> Int {
    return if h is Sha256 { 64 } else { 128 }
}
```

The block length in bytes (what HMAC pads keys to).

### `hash`

```kei
pub fn hash(h: Hash, data: Str) -> Str
    ensures len(result) == size(h)
{
    // the digest of public data is public
    return declassify(digest(h, data))
}
```

The digest of `data`.

### `sha256`

```kei
pub fn sha256(data: Str) -> Str
    ensures len(result) == 32
{
    return hash(Sha256, data)
}
```

### `sha384`

```kei
pub fn sha384(data: Str) -> Str
    ensures len(result) == 48
{
    return hash(Sha384, data)
}
```

### `sha512`

```kei
pub fn sha512(data: Str) -> Str
    ensures len(result) == 64
{
    return hash(Sha512, data)
}
```

### `hmac`

```kei
pub fn hmac(h: Hash, key: Secret<Str>, msg: Secret<Str>) -> Secret<Str>
    ensures len(result) == size(h)
```

HMAC of `msg` under `key`. Keys longer than the block are hashed first,
as the RFC says; any key length is accepted. The MAC is secret: it is a
key in HKDF; a tag that is sent (TLS Finished) is declassified by the
caller, and a received tag is compared with `equal`.

### `hkdf_extract`

```kei
pub fn hkdf_extract(h: Hash, salt: Secret<Str>, ikm: Secret<Str>) -> Secret<Str>
    ensures len(result) == size(h)
{
    return hmac(h, salt, ikm)
}
```

HKDF-Extract: a pseudorandom key from input keying material and a salt.
An empty salt means a block of zeros, as the RFC says.

### `hkdf_expand`

```kei
pub fn hkdf_expand(h: Hash, prk: Secret<Str>, info: Str, n: Int) -> Secret<Str>
    requires 0 <= n && n <= 255 * size(h)
    ensures len(result) == n
```

HKDF-Expand: `n` bytes of output keying material from `prk` and `info`.
The RFC allows at most 255 blocks.

### `seal`

```kei
pub fn seal(key: Secret<Str>, nonce: Str, aad: Str, plain: Secret<Str>) -> Str
    requires len(key) == 32 && len(nonce) == 12
    ensures len(result) == len(plain) + 16
{
    return crypto_chacha20poly1305_seal(key, nonce, aad, plain)
}
```

Encrypts and authenticates `plain`, and authenticates `aad`. The result is
the ciphertext followed by the 16-byte tag. A nonce must never be reused
with the same key.

### `open`

```kei
pub fn open(key: Secret<Str>, nonce: Str, aad: Str, sealed: Str) -> Option<Secret<Str>>
    requires len(key) == 32 && len(nonce) == 12
```

The plaintext of `sealed` if its tag is valid for `key`, `nonce` and
`aad`; `None` otherwise. Nothing of a forged message is returned. The
plaintext stays secret until the caller declassifies what it reads.

### `x25519_public`

```kei
pub fn x25519_public(secret: Secret<Str>) -> Str
    requires len(secret) == 32
    ensures len(result) == 32
{
    return crypto_x25519_public(secret)
}
```

The public key for a 32-byte secret.

### `x25519`

```kei
pub fn x25519(secret: Secret<Str>, peer: Str) -> Option<Secret<Str>>
    requires len(secret) == 32 && len(peer) == 32
```

The shared secret with `peer`, or `None` when it would be all zeros (a
low-order public key, which TLS 1.3 must reject).

### `ed25519_public`

```kei
pub fn ed25519_public(secret: Secret<Str>) -> Str
    requires len(secret) == 32
    ensures len(result) == 32
{
    return crypto_ed25519_public(secret)
}
```

The public key for a 32-byte secret seed.

### `ed25519_sign`

```kei
pub fn ed25519_sign(secret: Secret<Str>, msg: Str) -> Str
    requires len(secret) == 32
    ensures len(result) == 64
{
    return crypto_ed25519_sign(secret, msg)
}
```

The 64-byte signature of `msg`.

### `ed25519_verify`

```kei
pub fn ed25519_verify(public: Str, msg: Str, sig: Str) -> Bool {
    return crypto_ed25519_verify(public, msg, sig)
}
```

Whether `sig` is a valid signature of `msg` under `public`. Wrong lengths
are simply invalid.

### `p256_verify`

```kei
pub fn p256_verify(h: Hash, public: Str, msg: Str, sig: Str) -> Bool
```

Whether ECDSA signature `sig` (r||s, 64 bytes) of `msg` is valid under the
P-256 key `public` in uncompressed form (0x04||x||y, 65 bytes, as in a
certificate). The key is checked to be on the curve.

### `rsa_key_ok`

```kei
pub fn rsa_key_ok(n: Str, e: Str) -> Bool
    ensures result ==> 256 <= len(n) && len(n) <= 1024 && 1 <= len(e) && len(e) <= 4
```

Whether `n` and `e` (big-endian, no leading zero byte) make an RSA key we
accept: a modulus of 2048 to 8192 bits and an odd exponent from 3 to
2^31 - 1.

### `rsa_pkcs1_verify`

```kei
pub fn rsa_pkcs1_verify(h: Hash, n: Str, e: Str, msg: Str, sig: Str) -> Bool
```

Whether `sig` is a valid RSASSA-PKCS1-v1_5 signature of `msg` under the
key (`n`, `e`). The padding is rebuilt and compared whole, so there is no
lenient parsing to exploit.

### `rsa_pss_verify`

```kei
pub fn rsa_pss_verify(h: Hash, n: Str, e: Str, msg: Str, sig: Str) -> Bool
```

Whether `sig` is a valid RSASSA-PSS signature of `msg` under the key
(`n`, `e`), with MGF1 over the same hash and a salt as long as the digest
(what TLS 1.3 and the WebPKI require).

### `rsa_pss_sign`

```kei
pub fn rsa_pss_sign(h: Hash, n: Str, e: Str, d: Secret<Str>, salt: Str, msg: Str) -> Option<Str>
    ensures match result { Some(s) => len(s) == len(n), _ => true }
```

The RSASSA-PSS signature of `msg` under the private key (`n`, `e`, `d`),
with MGF1 over the same hash and `salt` (fresh random bytes as long as the
digest), or `None` if the key is not one `rsa_key_ok` accepts or does not
work. This is what a TLS server signs its handshake with (ADR 0019 accepts
RSA-PSS there); there is no PKCS#1 v1.5 signing.

### `sha3_256`

```kei
pub fn sha3_256(data: Str) -> Str
    ensures len(result) == 32
{
    return crypto_sha3_256(data)
}
```

The SHA3-256 digest of `data`.

### `mlkem768_keygen`

```kei
pub fn mlkem768_keygen(seed: Secret<Str>) -> MlKemKeys
    requires len(seed) == 64
    ensures mlkem_keys_ok(result)
```

The key pair for a 64-byte seed (d and z of FIPS 203). The same seed
always gives the same keys; use `mlkem768_generate` for fresh ones.

### `mlkem768_generate`

```kei
pub fn mlkem768_generate(rng: Rand) -> Option<MlKemKeys>
    ensures match result { Some(k) => mlkem_keys_ok(k), _ => true }
```

A fresh key pair from the operating system's random number generator,
or `None` if it fails.

### `mlkem768_encaps`

```kei
pub fn mlkem768_encaps(ek: Str, rand: Secret<Str>) -> Option<Encapsulated>
    requires len(rand) == 32
    ensures match result { Some(e) => len(e.ct) == 1088 && len(e.secret) == 32, _ => true }
```

Encapsulates a fresh shared secret to `ek`, using 32 bytes of randomness.
`rand` must be fresh, secret random bytes: whoever knows or can guess it
can compute the shared secret from `ek` alone, so never pass a constant,
a counter or a value derived from public data. `mlkem768_encaps_random`
takes them from the operating system; this form is for known-answer
tests and for callers that already hold fresh randomness.
`None` when `ek` is not a valid encapsulation key (FIPS 203 input check:
the wrong length, or a coefficient that is not reduced).

### `mlkem768_encaps_random`

```kei
pub fn mlkem768_encaps_random(rng: Rand, ek: Str) -> Option<Encapsulated>
    ensures match result { Some(e) => len(e.ct) == 1088 && len(e.secret) == 32, _ => true }
```

Encapsulates a fresh shared secret to `ek` with 32 bytes from the
operating system's random number generator; `None` if it fails or `ek`
is not a valid encapsulation key.

### `mlkem768_decaps`

```kei
pub fn mlkem768_decaps(dk: Secret<Str>, ct: Str) -> Secret<Str>
    requires len(dk) == 2400 && len(ct) == 1088
    ensures len(result) == 32
{
    return crypto_mlkem768_decaps(dk, ct)
}
```

The shared secret in `ct`. A tampered ciphertext does not fail: it gives
an unrelated secret (implicit rejection), so whatever the secret protects
fails to decrypt instead.

### `mlkem1024_keygen`

```kei
pub fn mlkem1024_keygen(seed: Secret<Str>) -> MlKemKeys
    requires len(seed) == 64
    ensures mlkem1024_keys_ok(result)
```

The ML-KEM-1024 key pair for a 64-byte seed (d and z of FIPS 203).

### `mlkem1024_generate`

```kei
pub fn mlkem1024_generate(rng: Rand) -> Option<MlKemKeys>
    ensures match result { Some(k) => mlkem1024_keys_ok(k), _ => true }
```

A fresh ML-KEM-1024 key pair from the operating system's random number
generator, or `None` if it fails.

### `mlkem1024_encaps`

```kei
pub fn mlkem1024_encaps(ek: Str, rand: Secret<Str>) -> Option<Encapsulated>
    requires len(rand) == 32
    ensures match result { Some(e) => len(e.ct) == 1568 && len(e.secret) == 32, _ => true }
```

Encapsulates a fresh shared secret to the ML-KEM-1024 key `ek`; `None`
when `ek` is not a valid encapsulation key. `rand` must be fresh, secret
random bytes, as for `mlkem768_encaps`; `mlkem1024_encaps_random` takes
them from the operating system.

### `mlkem1024_encaps_random`

```kei
pub fn mlkem1024_encaps_random(rng: Rand, ek: Str) -> Option<Encapsulated>
    ensures match result { Some(e) => len(e.ct) == 1568 && len(e.secret) == 32, _ => true }
```

Encapsulates to the ML-KEM-1024 key `ek` with 32 bytes from the operating
system's random number generator; `None` if it fails or `ek` is invalid.

### `mlkem1024_decaps`

```kei
pub fn mlkem1024_decaps(dk: Secret<Str>, ct: Str) -> Secret<Str>
    requires len(dk) == 3168 && len(ct) == 1568
    ensures len(result) == 32
{
    return crypto_mlkem1024_decaps(dk, ct)
}
```

The shared secret in the ML-KEM-1024 ciphertext `ct` (implicit rejection,
as for ML-KEM-768).

### `mldsa_public_size`

```kei
pub fn mldsa_public_size(p: MlDsa) -> Int
    ensures result == mldsa_sizes(mldsa_level(p), 0)
{
    return if p is MlDsa44 { 1312 } else if p is MlDsa65 { 1952 } else { 2592 }
}
```

The length of a public key of `p`.

### `mldsa_secret_size`

```kei
pub fn mldsa_secret_size(p: MlDsa) -> Int
    ensures result == mldsa_sizes(mldsa_level(p), 1)
{
    return if p is MlDsa44 { 2560 } else if p is MlDsa65 { 4032 } else { 4896 }
}
```

The length of a secret key of `p`.

### `mldsa_signature_size`

```kei
pub fn mldsa_signature_size(p: MlDsa) -> Int
    ensures result == mldsa_sizes(mldsa_level(p), 2)
{
    return if p is MlDsa44 { 2420 } else if p is MlDsa65 { 3309 } else { 4627 }
}
```

The length of a signature of `p`.

### `mldsa_keygen`

```kei
pub fn mldsa_keygen(p: MlDsa, seed: Secret<Str>) -> MlDsaKeys
    requires len(seed) == 32
    ensures mldsa_keys_ok(p, result)
```

The key pair of `p` for a 32-byte seed. The same seed always gives the
same keys; use `mldsa_generate` for fresh ones.

### `mldsa_generate`

```kei
pub fn mldsa_generate(p: MlDsa, rng: Rand) -> Option<MlDsaKeys>
    ensures match result { Some(k) => mldsa_keys_ok(p, k), _ => true }
```

A fresh key pair of `p` from the operating system's random number
generator, or `None` if it fails. To keep a key in its compact form (the
32-byte seed that FIPS 204 recommends storing), take the seed with
`random` and call `mldsa_keygen` instead.

### `mldsa_public_from_secret`

```kei
pub fn mldsa_public_from_secret(p: MlDsa, secret: Secret<Str>) -> Option<Str>
    ensures match result { Some(k) => len(k) == mldsa_public_size(p), _ => true }
```

The public key of the secret key `secret` of `p`, or `None` when
`secret` is not a well-formed secret key (the wrong length, a coefficient
out of range, or a stored public-key hash that does not match). Signing
does not check the secret key, and a malformed one gives signatures that
never verify; check a secret key read from storage with this first.

### `mldsa_sign`

```kei
pub fn mldsa_sign(p: MlDsa, secret: Secret<Str>, msg: Str, ctx: Str, rnd: Secret<Str>) -> Option<Str>
    requires len(secret) == mldsa_secret_size(p)
    requires len(ctx) <= 255 && len(rnd) == 32
    ensures match result { Some(s) => len(s) == mldsa_signature_size(p), _ => true }
```

The signature of `msg` under the context `ctx` with the secret key of
`p`. `rnd` is 32 bytes: fresh random bytes give the hedged signing that
FIPS 204 recommends (`mldsa_sign_random` fetches them), all zero bytes
the deterministic variant. `None` only if signing gives up after the
bounded number of attempts, which does not happen in practice.

### `mldsa_sign_random`

```kei
pub fn mldsa_sign_random(p: MlDsa, rng: Rand, secret: Secret<Str>, msg: Str, ctx: Str) -> Option<Str>
    requires len(secret) == mldsa_secret_size(p)
    requires len(ctx) <= 255
    ensures match result { Some(s) => len(s) == mldsa_signature_size(p), _ => true }
```

Hedged signing with 32 bytes from the operating system's random number
generator; `None` if it fails or signing gives up.

### `mldsa_verify`

```kei
pub fn mldsa_verify(p: MlDsa, public: Str, msg: Str, ctx: Str, sig: Str) -> Bool {
    return crypto_mldsa_verify(mldsa_level(p), public, msg, ctx, sig)
}
```

Whether `sig` is a valid signature of `msg` under the context `ctx` and
the public key of `p`. A key, signature or context of the wrong length is
simply invalid.

### `equal`

```kei
pub fn equal(a: Secret<Str>, b: Secret<Str>) -> Secret<Bool>
    ensures result ==> len(a) == len(b)
{
    return crypto_equal(a, b)
}
```

Equality whose running time depends only on the lengths, for comparing
MACs and other secrets. `==` stops at the first difference, which is why
the checker refuses it on a `Secret`. The answer is secret too: whether
two secrets match says something about them, so the caller writes
`declassify(crypto.equal(a, b))` where acting on it is the point (a MAC or
Finished check), and a reviewer reads that line.

### `random`

```kei
pub fn random(rng: Rand, n: Int) -> Option<Secret<Str>>
    requires 0 <= n && n <= 1048576
```

`n` bytes from the operating system's random number generator, or `None`
if it fails. They are secret: declassify those meant to be public (a
nonce or a TLS random).
