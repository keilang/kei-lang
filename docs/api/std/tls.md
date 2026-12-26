# Package `std/tls`

std/tls: TLS 1.3 (RFC 8446), written in Kei: the key schedule, record
protection, and the client and server handshakes. A `Session` is a pure
state machine; blocking `dial`, `dial_pinned`, `accept`, `write`, `read`
and `shutdown` run it on top of `std/net`.

Both sides use only TLS_CHACHA20_POLY1305_SHA256. The key exchange is the
hybrid post-quantum X25519MLKEM768 whenever the peer offers it, else
X25519 (a client sends key shares for both). `dial`
trusts a server whose certificate chain leads to a trusted root (see
`system_roots`) and is valid for the host name (`std/x509`, ADR 0023);
the server must then sign the handshake using Ed25519 or RSA-PSS (with a
key of 3072 bits or more, ADR 0019). `dial_pinned` trusts a server that
proves possession of a pinned Ed25519 key instead; there is no mode that
skips authentication. A server (`identity`, `accept`) presents a
certificate chain and signs the handshake with Ed25519 or RSA-PSS (3072
bits or more); it asks for no client certificate, and sends a
HelloRetryRequest to clients that offer a supported group without a key
share for one.
Resumption and early data come later.

Only what ADR 0006 allows is here: TLS 1.3, AEAD record protection and
HKDF with SHA-256 or SHA-384. The cryptography comes from `std/crypto`
(verified HACL* and libcrux code); this package implements the protocol layer, and its
contracts (lengths, the nonce construction, record size limits) are proved.

## Contents

- [`Keys`](#keys)
- [`Plain`](#plain)
- [`RecordError`](#recorderror)
- [`Phase`](#phase)
- [`Session`](#session)
- [`Start`](#start)
- [`Step`](#step)
- [`Identity`](#identity)
- [`Transport`](#transport)
- [`Handshake`](#handshake)
- [`TrustStore`](#truststore)
- [`Conn`](#conn)
- [`session_ok`](#session_ok)
- [`expand_label`](#expand_label)
- [`derive_secret`](#derive_secret)
- [`early_secret`](#early_secret)
- [`handshake_secret`](#handshake_secret)
- [`master_secret`](#master_secret)
- [`next_traffic_secret`](#next_traffic_secret)
- [`finished`](#finished)
- [`traffic_keys`](#traffic_keys)
- [`alert`](#alert)
- [`handshake`](#handshake-1)
- [`application_data`](#application_data)
- [`max_plaintext`](#max_plaintext)
- [`max_ciphertext`](#max_ciphertext)
- [`max_seq`](#max_seq)
- [`nonce`](#nonce)
- [`seal_record`](#seal_record)
- [`alert_for`](#alert_for)
- [`record_length`](#record_length)
- [`open_record`](#open_record)
- [`max_message`](#max_message)
- [`client`](#client)
- [`client_roots`](#client_roots)
- [`key_exchange`](#key_exchange)
- [`server_name`](#server_name)
- [`is_connected`](#is_connected)
- [`error`](#error)
- [`is_done`](#is_done)
- [`take`](#take)
- [`seal`](#seal)
- [`close`](#close)
- [`input`](#input)
- [`identity`](#identity-1)
- [`server`](#server)
- [`server_for`](#server_for)
- [`is_valid`](#is_valid)
- [`dial`](#dial)
- [`system_roots`](#system_roots)
- [`roots_of`](#roots_of)
- [`dial_pinned`](#dial_pinned)
- [`accept`](#accept)
- [`write`](#write)
- [`read`](#read)
- [`shutdown`](#shutdown)

## Types

### `Keys`

```kei
pub struct Keys { key: Secret<Str>, iv: Str }
```

A record protection key and IV.

### `Plain`

```kei
pub struct Plain { content_type: Int, data: Str }
```

An opened record: its real content type and its content.

### `RecordError`

```kei
pub enum RecordError {
    // the header is not that of a TLS 1.3 protected record
    BadHeader,
    // longer than the protocol allows
    Overflow,
    // the tag did not verify (bad_record_mac)
    BadMac,
    // no non-zero content type after removing padding
    NoContentType,
}
```

Why a record was refused. Every error is fatal for the connection; the
alert to send is given by `alert_for`.

### `Phase`

```kei
pub enum Phase {
    WaitClientHello,
    WaitClientFinished,
    WaitServerHello,
    WaitExtensions,
    WaitCertificate,
    WaitVerify,
    WaitFinished,
    Connected,
    Closed,
    Failed(Str),
}
```

Where a client is in the handshake.

### `Session`

```kei
pub struct Session {
    phase: Phase,
    // our X25519 secret and the pinned server key (zeros unless pinned)
    secret: Secret<Str>,
    pin: Str,
    pinned: Bool,
    // certificate validation: trusted roots, host name, time as
    // YYYYMMDDHHMMSS, and the key of the validated server certificate
    roots: [x509.Cert],
    host: Str,
    now: Int,
    key: x509.PublicKey,
    // handshake messages so far, for the transcript hash
    transcript: Str,
    // traffic secrets: client and server, handshake then application
    c_secret: Secret<Str>,
    s_secret: Secret<Str>,
    read: Keys,
    read_seq: Int,
    write: Keys,
    write_seq: Int,
    // received bytes not yet framed into records, and handshake bytes not
    // yet framed into messages
    inbuf: Str,
    hsbuf: Str,
    // application data received and not yet taken
    app: Str,
    // the handshake secret, kept until the master secret is derived
    hs: Secret<Str>,
    // the server side: whether this is a server, the certificate chain it
    // presents (DER, leaf first) and its signing key, the random bytes and
    // PSS salt for this handshake, the name the client asked for, and how
    // many bytes of refused early data may still be skipped
    server: Bool,
    chain: [Str],
    skey: x509.PrivateKey,
    random: Str,
    salt: Str,
    sni: Str,
    early: Int,
    // a HelloRetryRequest was sent (only one is allowed), and the group it
    // asked for
    hrr: Bool,
    group: Int,
    // ML-KEM: a client's decapsulation key (2400 bytes); a server's 32
    // random bytes for encapsulation
    kem: Secret<Str>,
}
```

A TLS 1.3 connection, client or server, without I/O: feed it the bytes
that arrive with `input` and send what it returns. A client trusts the
server only
if its certificate chain leads to one of `roots` and is valid for `host`
at `now`, or, for a pinned client, if it proves possession of the pinned
Ed25519 key; there is no way to skip that check.

### `Start`

```kei
pub struct Start { session: Session, hello: Str }
```

A new client and its first flight (the ClientHello record). `secret` is a
fresh X25519 secret, `kem_seed` a fresh 64-byte ML-KEM seed and `random`
32 fresh random bytes, all independent (from `crypto.random`); `pin` is
the server's Ed25519 public key.

### `Step`

```kei
pub struct Step { session: Session, out: Str }
```

What a step produced: the new state and the bytes to send.

### `Identity`

```kei
pub struct Identity { chain: [Str], key: x509.PrivateKey }
```

What a server presents: its certificate chain (DER, leaf first) and the
private key of the leaf. Build it with `identity`, which checks that the
two belong together.

### `Transport`

```kei
pub capability Transport = Net + Clock
```

What each part of a connection may do (ADR 0057): moving bytes with a
deadline needs the network and the clock; a handshake also draws fresh
secrets; finding the system's roots reads a file named by the environment.

### `Handshake`

```kei
pub capability Handshake = Transport + Rand
```

### `TrustStore`

```kei
pub capability TrustStore = Fs + Env
```

### `Conn`

```kei
pub struct Conn { tcp: net.Conn, session: Session }
```

A TLS connection over TCP: the socket and the session state.

## Specifications

### `session_ok`

```kei
pub spec fn session_ok(c: Session) -> Bool {
    return len(c.secret) == 32 && len(c.pin) == 32 && len(c.read.key) == 32 && len(c.read.iv) == 12 && len(c.write.key) == 32 && len(c.write.iv) == 12 && 0 <= c.read_seq && c.read_seq <= max_seq() && 0 <= c.write_seq && c.write_seq <= max_seq() && len(c.c_secret) == 32 && len(c.s_secret) == 32
}
```

## Functions

### `expand_label`

```kei
pub fn expand_label(h: crypto.Hash, secret: Secret<Str>, label: Str, context: Str, n: Int) -> Secret<Str>
    requires len(label) <= 249 && len(context) <= 255
    requires 0 <= n && n <= 255 * crypto.size(h)
    ensures len(result) == n
```

HKDF-Expand-Label(secret, label, context, n): HKDF-Expand with the
HkdfLabel structure, whose label is "tls13 " followed by `label`.

### `derive_secret`

```kei
pub fn derive_secret(h: crypto.Hash, secret: Secret<Str>, label: Str, transcript: Str) -> Secret<Str>
    requires len(label) <= 249 && len(transcript) <= 255
    ensures len(result) == crypto.size(h)
{
    return expand_label(h, secret, label, transcript, crypto.size(h))
}
```

Derive-Secret(secret, label, messages), given the transcript hash of the
messages (the hash of their concatenation).

### `early_secret`

```kei
pub fn early_secret(h: crypto.Hash, psk: Secret<Str>) -> Secret<Str>
    ensures len(result) == crypto.size(h)
```

The early secret, from a pre-shared key, or "" for none (a block of
zeros, as the RFC says).

### `handshake_secret`

```kei
pub fn handshake_secret(h: crypto.Hash, early: Secret<Str>, shared: Secret<Str>) -> Secret<Str>
    ensures len(result) == crypto.size(h)
{
    return crypto.hkdf_extract(h, derived(h, early), shared)
}
```

The handshake secret, from the early secret and the (EC)DHE shared secret.

### `master_secret`

```kei
pub fn master_secret(h: crypto.Hash, handshake: Secret<Str>) -> Secret<Str>
    ensures len(result) == crypto.size(h)
{
    return crypto.hkdf_extract(h, derived(h, handshake), zeros(crypto.size(h)))
}
```

The master secret, from the handshake secret.

### `next_traffic_secret`

```kei
pub fn next_traffic_secret(h: crypto.Hash, secret: Secret<Str>) -> Secret<Str>
    ensures len(result) == crypto.size(h)
{
    return expand_label(h, secret, "traffic upd", "", crypto.size(h))
}
```

The next generation of a traffic secret (KeyUpdate).

### `finished`

```kei
pub fn finished(h: crypto.Hash, secret: Secret<Str>, transcript: Str) -> Secret<Str>
    ensures len(result) == crypto.size(h)
```

The verify_data of a Finished message: HMAC over the transcript hash with
a key derived from the sender's handshake traffic secret. It stays secret
until it is sent; a received one is compared with `crypto.equal`.

### `traffic_keys`

```kei
pub fn traffic_keys(h: crypto.Hash, secret: Secret<Str>, key_len: Int) -> Keys
    requires 0 <= key_len && key_len <= 255
    ensures len(result.key) == key_len && len(result.iv) == 12
{
    // the IV only keeps the per-record nonces distinct: the AEAD takes the
    // nonce as a public input, and its security rests on the key alone
    return Keys { key: expand_label(h, secret, "key", "", key_len), iv: declassify(expand_label(h, secret, "iv", "", 12)) }
}
```

The write key (`key_len` bytes) and the 12-byte IV for a traffic secret.

### `alert`

```kei
pub fn alert() -> Int {
    return 21
}
```

Content types.

### `handshake`

```kei
pub fn handshake() -> Int {
    return 22
}
```

### `application_data`

```kei
pub fn application_data() -> Int {
    return 23
}
```

### `max_plaintext`

```kei
pub fn max_plaintext() -> Int {
    return 16384
}
```

The largest plaintext fragment, and the largest protected record body.

### `max_ciphertext`

```kei
pub fn max_ciphertext() -> Int {
    return 16640
}
```

### `max_seq`

```kei
pub fn max_seq() -> Int {
    return 4611686018427387903
}
```

Records per key are counted with a 62-bit sequence number; a connection
must update its keys (or close) before reaching this.

### `nonce`

```kei
pub fn nonce(iv: Str, seq: Int) -> Str
    requires len(iv) == 12 && 0 <= seq && seq <= max_seq()
    ensures len(result) == 12
```

The per-record nonce: the IV xored with the sequence number, written as a
64-bit big-endian number padded on the left to 12 bytes.

### `seal_record`

```kei
pub fn seal_record(k: Keys, seq: Int, content_type: Int, data: Str, pad: Int) -> Str
    requires len(k.key) == 32 && len(k.iv) == 12 && 0 <= seq && seq <= max_seq()
    requires 20 <= content_type && content_type <= 23
    requires len(data) <= max_plaintext() && 0 <= pad && len(data) + 1 + pad <= max_plaintext() + 1
    ensures len(result) == 5 + len(data) + 1 + pad + 16
```

Protects one record: the TLSInnerPlaintext (`data`, the real content type,
then `pad` zero bytes of padding) is sealed with ChaCha20-Poly1305 and the
record header as associated data. The result is the whole record.

### `alert_for`

```kei
pub fn alert_for(e: RecordError) -> Int
```

The alert description for a record error (RFC 8446 section 6.2).

### `record_length`

```kei
pub fn record_length(buf: Str) -> Int
    ensures result == -1 || result == 0 || (6 <= result && result <= 5 + max_ciphertext())
    ensures result > 0 ==> result <= len(buf)
```

The length of the whole record at the start of `buf`, 0 if more bytes
are needed, or -1 if the header is not acceptable. Use it to frame
records from a byte stream.

### `open_record`

```kei
pub fn open_record(k: Keys, seq: Int, record: Str) -> Result<Plain, RecordError>
    requires len(k.key) == 32 && len(k.iv) == 12 && 0 <= seq && seq <= max_seq()
```

Opens one protected record (as framed by `record_length`).

### `max_message`

```kei
pub fn max_message() -> Int {
    return 65536
}
```

The largest handshake message accepted (certificate chains included).

### `client`

```kei
pub fn client(secret: Secret<Str>, kem_seed: Secret<Str>, random: Str, pin: Str, server_name: Str) -> Start
    requires len(secret) == 32 && len(kem_seed) == 64 && len(random) == 32 && len(pin) == 32 && len(server_name) <= 255
    ensures session_ok(result.session)
```

### `client_roots`

```kei
pub fn client_roots(secret: Secret<Str>, kem_seed: Secret<Str>, random: Str, roots: [x509.Cert], server_name: Str, now: Int) -> Start
    requires len(secret) == 32 && len(kem_seed) == 64 && len(random) == 32 && len(server_name) <= 255
    ensures session_ok(result.session)
{
    return new_client(secret, kem_seed, random, zeros(32), false, roots, server_name, now)
}
```

A new client that validates the server's certificate chain against
`roots` for `server_name` at `now` (YYYYMMDDHHMMSS, see
`x509.time_of_unix`).

### `key_exchange`

```kei
pub fn key_exchange(c: Session) -> Str
```

The key exchange of the handshake: "X25519MLKEM768" or "X25519" once
the hellos are exchanged, "" before.

### `server_name`

```kei
pub fn server_name(c: Session) -> Str {
    return c.sni
}
```

The name the client asked for (server_name), or "".

### `is_connected`

```kei
pub fn is_connected(c: Session) -> Bool {
    return c.phase is Connected
}
```

### `error`

```kei
pub fn error(c: Session) -> Str
```

Why the connection failed, or "" if it has not.

### `is_done`

```kei
pub fn is_done(c: Session) -> Bool {
    return c.phase is Closed || c.phase is Failed
}
```

Whether the connection is over (closed by the peer or failed).

### `take`

```kei
pub fn take(inout c: Session) -> Str
    requires session_ok(c)
    ensures session_ok(c)
```

The application data received so far, which the caller now owns.

### `seal`

```kei
pub fn seal(c: Session, data: Str) -> Step
    requires session_ok(c)
    ensures session_ok(result.session)
```

Encrypts application data (at most 16 KiB per record; longer data is
split). Only once connected.

### `close`

```kei
pub fn close(c: Session) -> Step
    requires session_ok(c)
    ensures session_ok(result.session)
```

A close_notify alert, to send before closing.

### `input`

```kei
pub fn input(c: Session, data: Str) -> Step
    requires session_ok(c)
    ensures session_ok(result.session)
```

Feeds received bytes to the client. Returns the new state and the bytes
to send (the client Finished, a KeyUpdate, ...).

### `identity`

```kei
pub fn identity(cert_pem: Str, key_pem: Str) -> Result<Identity, Str>
```

The server identity from PEM text: `cert_pem` holds the certificate chain,
leaf first (as in Let's Encrypt's fullchain.pem), and `key_pem` the leaf's
private key (Ed25519, or RSA with 3072 bits or more; ADR 0019). Refused
with a message when they do not match or the key cannot sign handshakes.

### `server`

```kei
pub fn server(id: Identity, secret: Secret<Str>, kem_rand: Secret<Str>, random: Str, salt: Str) -> Session
    requires len(secret) == 32 && len(kem_rand) == 32 && len(random) == 32 && len(salt) == 32
    ensures session_ok(result)
```

A new server connection, waiting for a ClientHello. `secret` is a fresh
X25519 secret, `kem_rand` 32 fresh random bytes for ML-KEM encapsulation,
`random` 32 fresh random bytes and `salt` 32 fresh random bytes for an
RSA-PSS signature (all independent, from `crypto.random`).

### `server_for`

```kei
pub fn server_for(io: Rand, id: Identity) -> Option<Session>
    ensures match result { Some(c) => session_ok(c), _ => true }
```

A new server connection with fresh secrets from the operating system, or
`None` if there is no randomness.

### `is_valid`

```kei
pub fn is_valid(c: Session) -> Bool
    ensures result ==> session_ok(c)
{
    return len(c.secret) == 32 && len(c.pin) == 32 && len(c.read.key) == 32 && len(c.read.iv) == 12 && len(c.write.key) == 32 && len(c.write.iv) == 12 && 0 <= c.read_seq && c.read_seq <= max_seq() && 0 <= c.write_seq && c.write_seq <= max_seq() && len(c.c_secret) == 32 && len(c.s_secret) == 32
}
```

The run-time form of `session_ok`, for callers that keep sessions where
the invariant cannot be carried (inside an `Option` in a table).

### `dial`

```kei
pub fn dial(io: Handshake, host: Str, port: Int, roots: [x509.Cert], timeout_ms: Int) -> Result<Conn, Str>
    requires 0 <= port && port <= 65535 && 0 <= timeout_ms && timeout_ms <= 3600000
    ensures match result { Ok(c) => session_ok(c.session), _ => true }
```

Connects to host:port and completes a TLS 1.3 handshake, trusting the
server only if its certificate chain leads to one of `roots` (for
example `system_roots(io)`) and is valid for `host` now. Everything, the
TCP connection included, must finish within `timeout_ms` milliseconds.

### `system_roots`

```kei
pub fn system_roots(io: TrustStore) -> Result<[x509.Cert], Str>
```

The trusted roots of the operating system: the PEM bundle named by the
SSL_CERT_FILE environment variable, else the first bundle found at the
usual places (Debian, Ubuntu and Alpine; Fedora and RHEL; macOS and the
BSDs; openSUSE). Certificates that do not parse are skipped.

### `roots_of`

```kei
pub fn roots_of(pem: Str) -> Result<[x509.Cert], Str>
```

The certificates of a PEM bundle; those that do not parse are skipped.

### `dial_pinned`

```kei
pub fn dial_pinned(io: Handshake, host: Str, port: Int, pin: Str, timeout_ms: Int) -> Result<Conn, Str>
    requires 0 <= port && port <= 65535 && 0 <= timeout_ms && timeout_ms <= 3600000
    ensures match result { Ok(c) => session_ok(c.session), _ => true }
```

Like `dial`, but trusts the server only if it proves possession of `pin`
(its Ed25519 public key); the certificate it sends is not examined.

### `accept`

```kei
pub fn accept(io: Handshake, tcp: net.Conn, id: Identity, timeout_ms: Int) -> Result<Conn, Str>
    requires 0 <= timeout_ms && timeout_ms <= 3600000
    ensures match result { Ok(c) => session_ok(c.session), _ => true }
```

Completes the server side of a TLS 1.3 handshake on an accepted TCP
connection, presenting `id`, within `timeout_ms` milliseconds. On failure
the socket is closed (after an alert, where one can be sent).

### `write`

```kei
pub fn write(io: Transport, inout c: Conn, data: Str, timeout_ms: Int) -> Result<Int, Str>
    requires session_ok(c.session) && 0 <= timeout_ms && timeout_ms <= 3600000
    ensures session_ok(c.session)
    ensures match result { Ok(n) => n == len(data), Err(_) => is_done(c.session) }
```

Sends application data; the result is the number of bytes sent, all of
them. After an error the connection has failed: part of a record may be on
its way, so nothing can follow it, and only `shutdown` is left.

### `read`

```kei
pub fn read(io: Transport, inout c: Conn, timeout_ms: Int) -> Result<Str, Str>
    requires session_ok(c.session) && 0 <= timeout_ms && timeout_ms <= 3600000
    ensures session_ok(c.session)
```

Waits up to `timeout_ms` for application data. `Ok("")` means the peer
closed the connection cleanly (close_notify).

### `shutdown`

```kei
pub fn shutdown(io: Transport, inout c: Conn)
    requires session_ok(c.session)
    ensures session_ok(c.session)
```

Sends close_notify (best effort) and closes the socket.
