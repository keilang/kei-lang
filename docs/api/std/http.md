# Package `std/http`

std/http: HTTP/1.1 messages (RFC 9110, RFC 9112), written in Kei and proved.

The parser is strict where leniency enables attacks: lines end in CR LF,
header names are tokens, header values never contain CR, LF or NUL, and a
request whose body length is ambiguous (Content-Length together with
Transfer-Encoding, or two Content-Length headers) is rejected, so request
smuggling through this parser is impossible. Every function is proved free
of out-of-bounds accesses and overflow, and every loop terminates.

## Contents

- [`Name`](#name)
- [`Value`](#value)
- [`Header`](#header)
- [`Request`](#request)
- [`Limits`](#limits)
- [`Head`](#head)
- [`Body`](#body)
- [`Status`](#status)
- [`Response`](#response)
- [`Serve`](#serve)
- [`Host`](#host)
- [`Config`](#config)
- [`Server`](#server)
- [`Next`](#next)
- [`Conn`](#conn)
- [`SafePath`](#safepath)
- [`PathError`](#patherror)
- [`Param`](#param)
- [`Route`](#route)
- [`Routed`](#routed)
- [`Client`](#client)
- [`Url`](#url)
- [`ClientResponse`](#clientresponse)
- [`ClientOptions`](#clientoptions)
- [`Reason`](#reason)
- [`Failure`](#failure)
- [`Stream`](#stream)
- [`Answer`](#answer)
- [`token`](#token)
- [`field_value`](#field_value)
- [`target_text`](#target_text)
- [`headers_ok`](#headers_ok)
- [`status_code`](#status_code)
- [`safe_path`](#safe_path)
- [`is_tchar`](#is_tchar)
- [`is_field_byte`](#is_field_byte)
- [`is_target_byte`](#is_target_byte)
- [`is_token`](#is_token)
- [`is_field_value`](#is_field_value)
- [`small`](#small)
- [`limits_ok`](#limits_ok)
- [`default_limits`](#default_limits)
- [`head_end`](#head_end)
- [`eq_ci`](#eq_ci)
- [`has_token`](#has_token)
- [`decimal`](#decimal)
- [`parse_head`](#parse_head)
- [`chunked_body`](#chunked_body)
- [`reason`](#reason-1)
- [`respond`](#respond)
- [`text`](#text)
- [`html`](#html)
- [`json`](#json)
- [`with_header`](#with_header)
- [`bodiless`](#bodiless)
- [`serialize`](#serialize)
- [`date_line`](#date_line)
- [`config_ok`](#config_ok)
- [`defaults`](#defaults)
- [`with_tls`](#with_tls)
- [`server_ok`](#server_ok)
- [`serve`](#serve-1)
- [`running`](#running)
- [`error`](#error)
- [`worker`](#worker)
- [`next`](#next-1)
- [`reply`](#reply)
- [`listen`](#listen)
- [`accept`](#accept)
- [`close`](#close)
- [`receive`](#receive)
- [`receive_head`](#receive_head)
- [`receive_part`](#receive_part)
- [`send`](#send)
- [`send_head`](#send_head)
- [`send_part`](#send_part)
- [`send_end`](#send_end)
- [`bad_segment_at`](#bad_segment_at)
- [`is_path_poison`](#is_path_poison)
- [`path_byte_ok`](#path_byte_ok)
- [`is_safe_path`](#is_safe_path)
- [`path_clean`](#path_clean)
- [`query_get`](#query_get)
- [`query_or`](#query_or)
- [`route_match`](#route_match)
- [`route`](#route-1)
- [`match_route`](#match_route)
- [`not_found`](#not_found)
- [`not_allowed`](#not_allowed)
- [`allow`](#allow)
- [`security_headers`](#security_headers)
- [`allow_origin`](#allow_origin)
- [`access_line`](#access_line)
- [`content_type`](#content_type)
- [`serve_file`](#serve_file)
- [`static_file`](#static_file)
- [`parse_url`](#parse_url)
- [`client_defaults`](#client_defaults)
- [`get`](#get)
- [`open`](#open)
- [`read`](#read)
- [`close_body`](#close_body)
- [`fetch`](#fetch)
- [`header_value`](#header_value)

## Types

### `Name`

```kei
pub type Name = Str where token(self)
```

Header names and values that cannot break a message apart. The response
functions take these types, so handlers must prove (or check) that what
they put in a header cannot inject another header or end the head early;
`serialize` drops any header that is not well-formed anyway.

### `Value`

```kei
pub type Value = Str where field_value(self)
```

### `Header`

```kei
pub struct Header { name: Str, value: Str }
```

### `Request`

```kei
pub struct Request {
    method: Str,
    // the request target as sent, and its path and query (without `?`)
    target: Str,
    path: Str,
    query: Str,
    // 0 for HTTP/1.0, 1 for HTTP/1.1
    minor: Int,
    headers: [Header],
    host: Str,
    // the body length from Content-Length, or -1 when there is none
    content_length: Int,
    chunked: Bool,
    keep_alive: Bool,
    // the client sent `Expect: 100-continue` and waits before sending the body
    expect_continue: Bool,
    body: Str,
}
```

### `Limits`

```kei
pub struct Limits {
    // request line and headers together, in bytes
    max_head: Int,
    max_headers: Int,
    max_body: Int,
}
```

### `Head`

```kei
pub enum Head {
    // more bytes are needed
    Incomplete,
    // the request (with an empty body) and the number of bytes its head took
    Parsed(Request, Int),
    // the request is malformed or too large: answer with this status and close
    Rejected(Int),
}
```

### `Body`

```kei
pub enum Body {
    // more bytes are needed
    BodyIncomplete,
    // the decoded body and the index just past the message
    BodyDone(Str, Int),
    // malformed or too large: answer with this status and close
    BodyRejected(Int),
}
```

### `Status`

```kei
pub type Status = Int where 100 <= self && self <= 599
```

### `Response`

```kei
pub struct Response {
    status: Status,
    headers: [Header],
    body: Str,
}
```

### `Serve`

```kei
pub capability Serve = Net + Clock + Rand
```

What serving may do (ADR 0057). `Serve` is what handling connections
needs: sockets with deadlines and fresh secrets for HTTPS. `Host` adds
`Proc` for starting worker processes, which only `serve` and `listen` do;
request handlers get `Serve` and cannot run programs. Neither reads files:
`static_file` takes `Fs` separately.

### `Host`

```kei
pub capability Host = Serve + Proc
```

### `Config`

```kei
pub struct Config {
    host: Str,
    port: Int,
    // worker processes (1: no fork)
    workers: Int,
    backlog: Int,
    limits: Limits,
    // time to receive a whole request head (and body), from its first byte
    read_timeout_ms: Int,
    // time a kept-alive connection may wait for its next request
    idle_timeout_ms: Int,
    // time to send a response
    write_timeout_ms: Int,
    // open connections per worker
    max_conns: Int,
    // on SIGTERM / SIGINT, time to finish requests in progress
    drain_timeout_ms: Int,
    // serve HTTPS with this identity (see `with_tls`); None for plain HTTP
    tls: Option<tls.Identity>,
}
```

### `Server`

```kei
pub opaque struct Server { .. }
```

### `Next`

```kei
pub enum Next {
    // a request; answer it with `reply` and this ticket
    Incoming(Int, Request),
    // nothing to do yet (a timeout, a signal, or I/O in progress)
    Idle,
}
```

### `Conn`

```kei
pub opaque struct Conn { .. }
```

A connection served by its own task.

### `SafePath`

```kei
pub type SafePath = Str where safe_path(self)
```

### `PathError`

```kei
pub struct PathError {
    at: Int,
}
```

Why `path_clean` rejected a path: the offset of a NUL or backslash, which
a path may not contain.

### `Param`

```kei
pub enum Param {
    Found(Str),
    Missing,
    Malformed,
}
```

A query parameter: found (decoded), missing, or present but malformed.

### `Route`

```kei
pub struct Route<R> { method: Name, pattern: Str, tag: R }
```

A route: requests with this method whose path matches the pattern (see
`route_match`) go to `tag`. A GET route also serves HEAD.

### `Routed`

```kei
pub enum Routed<R> {
    // the first route that matches, with the path's captures
    Matched(R, [Str]),
    // no route's pattern matches the path
    NoRoute,
    // patterns match the path, but none for this method: the methods
    // that would be allowed (for the Allow header of a 405)
    NotAllowed([Name]),
}
```

What `match_route` found for a request.

### `Client`

```kei
pub capability Client = tls.Handshake + tls.TrustStore
```

What a request may do: the network with a deadline, a handshake for
`https://`, and the system's trusted roots (a file named by the environment).

### `Url`

```kei
pub struct Url {
    // whether the scheme is https
    secure: Bool,
    host: Str,
    port: Int,
    // origin-form: path and query, starting with "/"
    target: Str,
}
```

### `ClientResponse`

```kei
pub struct ClientResponse {
    status: Int,
    headers: [Header],
    body: Str,
}
```

### `ClientOptions`

```kei
pub struct ClientOptions {
    timeout_ms: Int,
    limits: Limits,
    // trusted roots for https://; empty means the system's
    roots: [x509.Cert],
}
```

### `Reason`

```kei
pub enum Reason {
    // the URL, the method, a header or an option is not valid; nothing was sent
    BadRequest,
    // no connection could be made
    Unreachable,
    // the time of `ClientOptions.timeout_ms` is over
    TimedOut,
    // the connection ended before the response did
    Broken,
    // what came is not HTTP, or its head is over the limits
    NotHttp,
}
```

Why there is no response, or no more of it.

### `Failure`

```kei
pub struct Failure { reason: Reason, message: Str }
```

### `Stream`

```kei
pub opaque struct Stream { .. }
```

The body of a response that comes in pieces, for `read`.

### `Answer`

```kei
pub struct Answer {
    status: Int,
    headers: [Header],
    // for `read`; a response without a body has one that is empty
    body: Stream,
}
```

## Specifications

### `token`

```kei
pub spec fn token(s: Str) -> Bool {
    return 1 <= len(s) && (forall i in 0..len(s): is_tchar(s[i]))
}
```

### `field_value`

```kei
pub spec fn field_value(s: Str) -> Bool {
    return forall i in 0..len(s): is_field_byte(s[i])
}
```

### `target_text`

```kei
pub spec fn target_text(s: Str) -> Bool {
    return 1 <= len(s) && (forall i in 0..len(s): is_target_byte(s[i]))
}
```

### `headers_ok`

```kei
pub spec fn headers_ok(hs: [Header]) -> Bool {
    return forall i in 0..len(hs): token(hs[i].name) && field_value(hs[i].value)
}
```

### `status_code`

```kei
pub spec fn status_code(s: Int) -> Bool {
    return 100 <= s && s <= 599
}
```

### `safe_path`

```kei
pub spec fn safe_path(p: Str) -> Bool {
    return 1 <= len(p) && p[0] == '/' && (forall i in 0..len(p): path_byte_ok(p, i))
}
```

## Functions

### `is_tchar`

```kei
pub fn is_tchar(c: Int) -> Bool {
    return ('a' <= c && c <= 'z') || ('A' <= c && c <= 'Z') || ('0' <= c && c <= '9') || c == 33 || (35 <= c && c <= 39)
        || c == 42 || c == 43 || c == 45 || c == 46 || (94 <= c && c <= 96) || c == 124 || c == 126
}
```

tchar = "!" / "#" / "$" / "%" / "&" / "'" / "*" / "+" / "-" / "." /
        "^" / "_" / "`" / "|" / "~" / DIGIT / ALPHA

### `is_field_byte`

```kei
pub fn is_field_byte(c: Int) -> Bool {
    return (32 <= c && c <= 126) || (128 <= c && c <= 255) || c == 9
}
```

A byte allowed inside a field value: visible ASCII, obs-text, space or tab.
Never CR, LF, NUL or another control character.

### `is_target_byte`

```kei
pub fn is_target_byte(c: Int) -> Bool {
    return 33 <= c && c <= 126
}
```

A byte allowed in a request target: visible ASCII (no space, no controls).

### `is_token`

```kei
pub fn is_token(s: Str) -> Bool
    ensures result == token(s)
```

Run-time forms of `token` and `field_value`.

### `is_field_value`

```kei
pub fn is_field_value(s: Str) -> Bool
    ensures result == field_value(s)
```

### `small`

```kei
pub fn small(s: Str) -> Bool {
    return len(s) <= 4611686018427387904
}
```

Inputs are at most 2^62 bytes, so positions never overflow.

### `limits_ok`

```kei
pub fn limits_ok(l: Limits) -> Bool {
    return 64 <= l.max_head && l.max_head <= 1073741824 && 1 <= l.max_headers && l.max_headers <= 100000 && 0 <= l.max_body
        && l.max_body <= 1099511627776
}
```

### `default_limits`

```kei
pub fn default_limits() -> Limits
    ensures limits_ok(result)
{
    return Limits { max_head: 16384, max_headers: 100, max_body: 1048576 }
}
```

16 KiB of head, 100 headers, 1 MiB of body.

### `head_end`

```kei
pub fn head_end(buf: Str, from: Int) -> Int
    requires small(buf) && 0 <= from && from <= len(buf)
    ensures result == -1 || (from + 4 <= result && result <= len(buf))
    ensures result != -1 ==> buf[result - 4] == 13 && buf[result - 3] == 10 && buf[result - 2] == 13 && buf[result - 1] == 10
```

The index just past the first CR LF CR LF that ends at or after `from` + 4,
or -1 if there is none. A server calls this as bytes arrive, starting from
where the previous search stopped (minus 3), so scanning stays linear.

### `eq_ci`

```kei
pub fn eq_ci(s: Str, word: Str) -> Bool {
    return eq_ci_at(s, 0, len(s), word)
}
```

`s` equals `word` (written in lower case) ignoring ASCII case.

### `has_token`

```kei
pub fn has_token(v: Str, word: Str) -> Bool
```

The comma-separated list `v` contains `word` (lower case), ignoring case
and optional whitespace around the elements.

### `decimal`

```kei
pub fn decimal(s: Str) -> Int
    ensures -1 <= result && result < 1000000000000000000
```

A decimal Content-Length of at most 18 digits, or -1.

### `parse_head`

```kei
pub fn parse_head(buf: Str, lim: Limits) -> Head
    requires limits_ok(lim)
    ensures match result {
        Parsed(r, n) => 0 < n && n <= len(buf) && n <= lim.max_head && token(r.method) && target_text(r.target)
            && (r.minor == 0 || r.minor == 1) && len(r.headers) <= lim.max_headers && headers_ok(r.headers)
            && field_value(r.host)
            && -1 <= r.content_length && r.content_length <= lim.max_body && !(r.chunked && r.content_length >= 0)
            && len(r.body) == 0 && 1 <= len(r.path),
        Rejected(s) => status_code(s),
        Incomplete => len(buf) < lim.max_head,
    }
```

Parses the request line and header fields at the start of `buf`.

### `chunked_body`

```kei
pub fn chunked_body(buf: Str, from: Int, lim: Limits) -> Body
    requires limits_ok(lim) && 0 <= from && from <= len(buf)
    ensures match result {
        BodyDone(b, n) => from <= n && n <= len(buf) && len(b) <= lim.max_body,
        BodyRejected(s) => status_code(s),
        BodyIncomplete => true,
    }
```

Decodes the chunked body that starts at `from`.

### `reason`

```kei
pub fn reason(s: Int) -> Str
```

The reason phrase for a status code ("" for unknown codes, which is allowed).

### `respond`

```kei
pub fn respond(status: Status, content_type: Value, body: Str) -> Response
```

A response with a Content-Type and a body.

### `text`

```kei
pub fn text(status: Status, body: Str) -> Response {
    return respond(status, "text/plain; charset=utf-8", body)
}
```

A plain-text (UTF-8) response.

### `html`

```kei
pub fn html(status: Status, body: Str) -> Response {
    return respond(status, "text/html; charset=utf-8", body)
}
```

An HTML (UTF-8) response.

### `json`

```kei
pub fn json(status: Status, body: Str) -> Response {
    return respond(status, "application/json", body)
}
```

A JSON response; the body is sent as given.

### `with_header`

```kei
pub fn with_header(r: Response, name: Name, value: Value) -> Response
```

The response with one more header field. Content-Length,
Transfer-Encoding and Connection are managed by the server and dropped.

### `bodiless`

```kei
pub fn bodiless(s: Int) -> Bool {
    return (100 <= s && s <= 199) || s == 204 || s == 304
}
```

Statuses whose responses never carry a body (RFC 9110 sections 15.2, 15.3.5, 15.4.5).

### `serialize`

```kei
pub fn serialize(r: Response, head_only: Bool, keep_alive: Bool) -> Str {
    return wire(r, head_only, keep_alive, "")
}
```

The bytes of `r` on the wire, after `HTTP/1.1 <status> <reason>`. The body
is omitted for HEAD requests and bodiless statuses.

### `date_line`

```kei
pub fn date_line(t: Int) -> Str
```

`Date: Sun, 06 Nov 1994 08:49:37 GMT` and CR LF, for a Unix time.

### `config_ok`

```kei
pub fn config_ok(c: Config) -> Bool {
    return 0 <= c.port && c.port <= 65535 && 1 <= c.workers && c.workers <= 1024 && 1 <= c.backlog && c.backlog <= 65535
        && limits_ok(c.limits) && 1 <= c.read_timeout_ms && c.read_timeout_ms <= 86400000 && 1 <= c.idle_timeout_ms
        && c.idle_timeout_ms <= 86400000 && 1 <= c.write_timeout_ms && c.write_timeout_ms <= 86400000 && 1 <= c.max_conns
        && c.max_conns <= 1000000 && 0 <= c.drain_timeout_ms && c.drain_timeout_ms <= 86400000
}
```

### `defaults`

```kei
pub fn defaults(host: Str, port: Int) -> Config
    requires 0 <= port && port <= 65535
    ensures config_ok(result)
{
    return Config { host: host, port: port, workers: 1, backlog: 1024, limits: default_limits(), read_timeout_ms: 10000,
        idle_timeout_ms: 60000, write_timeout_ms: 30000, max_conns: 10000, drain_timeout_ms: 10000, tls: None }
}
```

One worker, default limits, 10 s to read a request, 60 s keep-alive,
30 s to write, 10000 connections, 10 s to drain.

### `with_tls`

```kei
pub fn with_tls(c: Config, id: tls.Identity) -> Config
    ensures config_ok(result) == config_ok(c)
```

The same configuration, serving HTTPS (TLS 1.3) with `id`, which
`tls.identity` loads from the certificate chain and key files. The TLS
handshake must finish within the read timeout.

### `server_ok`

```kei
pub fn server_ok(s: Server) -> Bool
```

### `serve`

```kei
pub fn serve(io: Host, cfg: Config) -> Server
    requires config_ok(cfg)
    ensures server_ok(result)
```

Listens, starts the worker processes and returns the server of this
worker. If listening fails, `running` is false and `error` says why.

### `running`

```kei
pub fn running(srv: Server) -> Bool
```

The server is still serving: true until listening failed, or until it
was asked to stop (SIGTERM / SIGINT) and has finished or abandoned the
requests in progress.

### `error`

```kei
pub fn error(srv: Server) -> Str
```

Why the server is not running ("" if it stopped normally).

### `worker`

```kei
pub fn worker(srv: Server) -> Int
```

The index of this worker process, from 0.

### `next`

```kei
pub fn next(io: Serve, inout srv: Server) -> Next
```

Waits for and processes I/O until a request is ready, then returns it.
Returns Idle after about a second without a request, so the loop can do
other work, and when the server has stopped.

### `reply`

```kei
pub fn reply(io: Serve, inout srv: Server, ticket: Int, resp: Response)
```

Sends the response to the request with this ticket. A ticket that is not
waiting for a response (already answered, or its connection closed) is
ignored. The connection is kept alive if the client allows it and the
server is not stopping.

### `listen`

```kei
pub fn listen(io: Host, cfg: Config) -> Server
    requires config_ok(cfg)
    ensures server_ok(result)
```

Listens and starts the worker processes, like `serve`, for a server that
takes its connections with `accept`.

### `accept`

```kei
pub fn accept(io: Serve, inout srv: Server) -> Option<Conn>
```

Waits (about a second at most) for a connection and returns it, or None.
At the connection limit it waits for connections to close instead. Once
the server is asked to stop, it closes the listening socket and
`running` becomes false.

### `close`

```kei
pub fn close(io: Net, inout c: Conn)
```

Closes the connection; `receive` then returns None. A task that stops
serving before `receive` returned None must call this, or the connection
stays open (and counts against `max_conns`).

### `receive`

```kei
pub fn receive(io: Serve, inout c: Conn) -> Option<Request> {
    return next_request(io, &c, true)
}
```

Waits for the next request on the connection and returns it, or None
once the connection is finished (it is then closed). Answer each request
with `send` before asking for the next; a request left unanswered gets
500 and the connection is closed.

### `receive_head`

```kei
pub fn receive_head(io: Serve, inout c: Conn) -> Option<Request>
```

Like `receive`, but returns when the head of the request has come. The `body`
is empty: `receive_part` reads it. Its length may be up to `limits.max_body`,
which can be more than the memory.

### `receive_part`

```kei
pub fn receive_part(io: Serve, inout c: Conn) -> Result<Str, Status>
```

The next piece of the body of the request that `receive_head` returned last,
of at most 64 KiB; "" when the body is complete. `Err(status)` says why there
will be no whole body, with the status for the answer: 400 if it is malformed
or the client has gone, 408 if nothing came for the read timeout, 413 if it is
longer than `limits.max_body`.

### `send`

```kei
pub fn send(io: Serve, inout c: Conn, resp: Response)
```

Sends the response to the request `receive` returned last, waiting until
it is written (within the write timeout). The connection is kept alive if
the client allows it and the server is not stopping. Does nothing if no
request is waiting for a response.

It can also answer a request of `receive_head` before all of its body has
been read; the connection is then closed.

### `send_head`

```kei
pub fn send_head(io: Serve, inout c: Conn, status: Status, headers: [Header], length: Option<Int>) -> Bool
    requires match length { Some(n) => 0 <= n, None => true }
```

Begins the answer to the request that was received last, without its body:
`send_part` sends that in pieces. With `Some(n)` the body has n bytes, and the
answer is complete once they are sent; with `None` nobody knows yet how many
it has, and `send_end` completes it. False if the client has gone or no
request waits for an answer.

    let f = fs.open(io, path)?
    if http.send_head(io, &conn, 200, [], Some(size)) { .. http.send_part(io, &conn, piece) .. }

### `send_part`

```kei
pub fn send_part(io: Serve, inout c: Conn, data: Str) -> Bool
```

Sends the next piece of the body that `send_head` announced, and waits until
the client has taken it (each piece within the write timeout). Nothing is sent
where the answer has no body, as for `HEAD`. False if the client has gone; so
it has after more bytes than were announced, because the connection is then
closed.

### `send_end`

```kei
pub fn send_end(io: Serve, inout c: Conn) -> Bool
```

Completes the answer that `send_head` began. If fewer bytes were sent than
announced, the connection is closed, so that the client can tell. After an
answer of known length that is complete it does nothing. False if the client
did not get all of the answer, as far as the server knows: it has gone, or
some of the body is missing.

### `bad_segment_at`

```kei
pub fn bad_segment_at(p: Str, j: Int) -> Bool {
    return 0 <= j && j < len(p) && (p[j] == '/' || (p[j] == '.' && (j == len(p) - 1 || p[j + 1] == '/'))
        || (p[j] == '.' && j < len(p) - 1 && p[j + 1] == '.' && (j == len(p) - 2 || p[j + 2] == '/')))
}
```

A dot segment (`.` or `..`) or an empty segment starts at j.

### `is_path_poison`

```kei
pub fn is_path_poison(c: Int) -> Bool {
    return c == 0 || c == 92
}
```

A byte that never appears in a safe path.

### `path_byte_ok`

```kei
pub fn path_byte_ok(p: Str, i: Int) -> Bool {
    return 0 <= i && i < len(p) && !is_path_poison(p[i]) && (p[i] != '/' || !bad_segment_at(p, i + 1))
}
```

An absolute, normalized path: it starts with `/`, and no segment is empty,
`.` or `..` (a single trailing `/` is allowed). Joined to a directory, it
names a file inside that directory.
The byte at i (0 <= i < len(p)) is not poison and does not start a bad segment.

### `is_safe_path`

```kei
pub fn is_safe_path(p: Str) -> Bool
    ensures result == safe_path(p)
```

### `path_clean`

```kei
pub fn path_clean(p: Str) -> Result<SafePath, PathError>
```

Normalizes a decoded URL path the way a file server must: resolves `.` and
`..` (never above the root), collapses repeated slashes and keeps one
trailing slash. A NUL or backslash anywhere is reported as `Err(PathError)`.

### `query_get`

```kei
pub fn query_get(q: Str, key: Str) -> Param
```

The first value of `key` in an `application/x-www-form-urlencoded` query
such as `a=1&name=k%C3%A9i+lang` (`+` is a space, `%XX` a byte). Keys are
compared after decoding. A value with a broken `%` escape is `Malformed`.

### `query_or`

```kei
pub fn query_or(q: Str, key: Str, default: Str) -> Str
```

The value of `key`, or `default` when it is missing or malformed.

### `route_match`

```kei
pub fn route_match(pattern: Str, path: Str) -> Option<[Str]>
```

Matches a path against a pattern like `/users/:id/files/*`: `:name`
captures one segment and a final `*` captures the rest (which may be
empty). Captures are percent-decoded; a capture with a broken escape, or
one that decodes to a string containing `/`, does not match. Returns the
captures in order, or `None` when the path does not match.

### `route`

```kei
pub fn route<R>(method: Name, pattern: Str, tag: R) -> Route<R> {
    return Route { method: method, pattern: pattern, tag: tag }
}
```

### `match_route`

```kei
pub fn match_route<R>(routes: [Route<R>], req: Request) -> Routed<R>
```

The first route (in table order) whose method and pattern match the
request; HEAD requests also match GET routes.

### `not_found`

```kei
pub fn not_found() -> Response {
    return text(404, "not found\n")
}
```

404 Not Found, as plain text.

### `not_allowed`

```kei
pub fn not_allowed(methods: [Name]) -> Response {
    return allow(text(405, "method not allowed\n"), methods)
}
```

405 Method Not Allowed, as plain text, with the Allow header.

### `allow`

```kei
pub fn allow(r: Response, methods: [Name]) -> Response
```

The response with an Allow header listing the methods.

### `security_headers`

```kei
pub fn security_headers(r: Response) -> Response
```

Headers that make browsers stricter with the response: no MIME
sniffing, no framing by other sites, and no Referer to other sites.

### `allow_origin`

```kei
pub fn allow_origin(r: Response, origin: Value) -> Response
```

Allows the given origin (for example `https://example.com`, or `*`) to
read the response from scripts (CORS).

### `access_line`

```kei
pub fn access_line(req: Request, resp: Response, millis: Int) -> Str {
    return log_safe(req.method) + " " + log_safe(req.path) + " " + to_str(resp.status) + " " + to_str(len(resp.body)) + " "
        + to_str(millis) + "ms"
}
```

One line for an access log: method, path, status, body length and the
time taken. Bytes that could forge log lines (controls, non-ASCII) in the
method or path are written as `%XX`.

### `content_type`

```kei
pub fn content_type(name: Str) -> Str
    ensures field_value(result)
```

The Content-Type for a file name, by extension (lowercase).

### `serve_file`

```kei
pub fn serve_file(io: Fs, root: Str, path: SafePath) -> Response
```

Serves the file at `path` under the directory `root` (a path ending in
`/index.html` is served for a trailing slash). Responses carry
`x-content-type-options: nosniff`. A missing or unreadable file is 404.
Symbolic links inside `root` are followed, so keep `root` free of links
that point outside it.

### `static_file`

```kei
pub fn static_file(io: Fs, prefix: Str, root: Str, req: Request) -> Response
```

Serves the files under the directory `root` at the URL prefix `prefix`
(for example "/static/" or "/"). Only GET and HEAD are allowed (405
otherwise). The whole path is percent-decoded and normalized first, and
only then matched against the prefix, so `/static/../secret` is `/secret`
and does not match; a path that cannot be made safe (a broken escape, NUL
or backslash) is 400, and a path outside the prefix is 404.

### `parse_url`

```kei
pub fn parse_url(s: Str) -> Result<Url, Str>
```

Splits `http[s]://host[:port][/path][?query]`. The host is a name or an
IP address (IPv6 in brackets); user info, fragments and other schemes are
rejected.

### `client_defaults`

```kei
pub fn client_defaults() -> ClientOptions
```

30 seconds in total; responses up to 64 KiB of head, 100 header fields
and 16 MiB of body; the system's roots for https://.

### `get`

```kei
pub fn get(io: Client, url: Str) -> Result<ClientResponse, Str> {
    return fetch(io, "GET", url, array(0, Header { name: "x", value: "" }), "", client_defaults())
}
```

GET with the default options.

### `open`

```kei
pub fn open(io: Client, method: Str, url: Str, headers: [Header], body: Str, opt: ClientOptions) -> Result<Answer, Failure> {
    return begin(io, method, url, headers, body, opt, 999999999999999999)
}
```

Sends one request and reads the head of the response. The body is then read
in pieces, so it can be larger than the memory:

    var a = http.open(io, "GET", url, [], "", http.client_defaults())?
    while true
        decreases *
    {
        match http.read(io, &a.body)? { Some(s) => { .. } None => { break } }
    }

`timeout_ms` covers everything from connecting to the last byte. There is no
limit on the body: `limits.max_body` is for `fetch`. The connection closes
with the last piece and with an error; to stop earlier, call `close_body`.

### `read`

```kei
pub fn read(io: tls.Transport, inout s: Stream) -> Result<Option<Str>, Failure>
    ensures match result { Ok(p) => match p { Some(d) => 0 < len(d), None => true }, Err(_) => true }
```

The next piece of the body, or `None` after the last one. A piece has at
least one byte.

### `close_body`

```kei
pub fn close_body(io: tls.Transport, inout s: Stream)
```

Closes the connection of a body that is not wanted any more.

### `fetch`

```kei
pub fn fetch(io: Client, method: Str, url: Str, headers: [Header], body: Str, opt: ClientOptions) -> Result<ClientResponse, Str>
```

Sends one request and reads the whole response. The method must be a token
and every header a valid field; otherwise nothing is sent. `Err(why)`
explains why there is no response: a bad URL or header, a connection error,
a timeout, or a response that is malformed or over the limits. `open` tells
these apart, and reads the body in pieces.

### `header_value`

```kei
pub fn header_value(hs: [Header], name: Str) -> Str
```

The value of the first header field called `name` (any case), or "".
