# Package `std/net`

std/net: TCP sockets, a readiness poller, clocks and worker processes.

Sockets are non-blocking: `accept`, `recv` and `send` never wait, and
`wait` blocks until some watched socket is ready (epoll on Linux, kqueue
on macOS and the BSDs). Handles carry a generation, so a handle used after
`close` is rejected even if the operating system reuses the descriptor.
Sockets and the poller need `Net`, clocks `Clock`, and worker processes
`Proc` (`Io` can be passed for any of them, ADR 0029). The `sys_` functions are
implemented by the Kei runtime; their contracts are part of the trusted
base listed by `kei cert`. Windows is not supported yet: every call fails.

## Contents

- [`Listener`](#listener)
- [`Conn`](#conn)
- [`Accept`](#accept)
- [`Recv`](#recv)
- [`Event`](#event)
- [`listen`](#listen)
- [`accept`](#accept-1)
- [`recv`](#recv-1)
- [`recv_wait`](#recv_wait)
- [`send`](#send)
- [`close`](#close)
- [`close_listener`](#close_listener)
- [`peer`](#peer)
- [`dial`](#dial)
- [`ready`](#ready)
- [`accept_ready`](#accept_ready)
- [`accepted_conns`](#accepted_conns)
- [`watch`](#watch)
- [`watch_listener`](#watch_listener)
- [`unwatch_listener`](#unwatch_listener)
- [`unwatch`](#unwatch)
- [`wait`](#wait)
- [`conn_id`](#conn_id)
- [`listener_id`](#listener_id)
- [`now_ms`](#now_ms)
- [`unix_time`](#unix_time)
- [`workers`](#workers)
- [`stopping`](#stopping)

## Types

### `Listener`

```kei
pub struct Listener { h: Int }
```

A listening socket.

### `Conn`

```kei
pub struct Conn { h: Int }
```

A connection.

### `Accept`

```kei
pub enum Accept {
    Accepted(Conn),
    // no connection is waiting
    NoConn,
    AcceptFailed(Str),
}
```

### `Recv`

```kei
pub enum Recv {
    // between 1 and `max` bytes
    Data(Str),
    // nothing has arrived yet
    Pending,
    // the peer closed its side
    Closed,
    RecvFailed,
}
```

### `Event`

```kei
pub struct Event { id: Int, readable: Bool, writable: Bool }
```

A ready socket: its handle (compare with `conn_id` / `listener_id`).

## Functions

### `listen`

```kei
pub fn listen(net: Net, host: Str, port: Int, backlog: Int, shared: Bool) -> Result<Listener, Str>
    requires 0 <= port && port <= 65535 && 1 <= backlog && backlog <= 65535
```

Listens for TCP connections on host:port ("" or "0.0.0.0" for every IPv4
address, "::" for IPv6). With `shared`, several processes may listen on
the same port and the kernel spreads connections between them
(SO_REUSEPORT); `workers` uses this. On failure, `Err` holds the operating
system's message.

### `accept`

```kei
pub fn accept(net: Net, l: Listener) -> Accept
```

Takes a waiting connection without blocking. New connections have
TCP_NODELAY set.

### `recv`

```kei
pub fn recv(net: Net, c: Conn, max: Int) -> Recv
    requires 1 <= max
    ensures match result { Data(s) => 1 <= len(s) && len(s) <= max, _ => true }
```

Reads what has arrived, up to `max` bytes (at most 64 KiB at a time),
without blocking.

### `recv_wait`

```kei
pub fn recv_wait(net: Net, c: Conn, max: Int, timeout_ms: Int) -> Recv
    requires 1 <= max && 1 <= timeout_ms && timeout_ms <= 86400000
    ensures match result { Data(s) => 1 <= len(s) && len(s) <= max, _ => true }
```

Waits at most `timeout_ms` milliseconds for bytes to arrive, then reads
up to `max` of them (at most 64 KiB at a time): Pending if nothing came in
time. For a task that owns the connection (roadmap C3): the task sleeps in
the read itself, with no separate wait for readiness. A connection read
this way must not also be watched by `wait`.

### `send`

```kei
pub fn send(net: Net, c: Conn, data: Str, from: Int) -> Int
    requires 0 <= from && from <= len(data)
    ensures -1 <= result && result <= len(data) - from
```

Writes as much of data[from..] as the socket accepts without blocking.
Returns the number of bytes written (0 if none fit now), or -1 if the
connection failed.

### `close`

```kei
pub fn close(net: Net, c: Conn)
```

Closes a connection. Closing it again does nothing.

### `close_listener`

```kei
pub fn close_listener(net: Net, l: Listener)
```

### `peer`

```kei
pub fn peer(net: Net, c: Conn) -> Str {
    return sys_peer(net, c.h)
}
```

The peer's IP address, or "" if unknown.

### `dial`

```kei
pub fn dial(net: Net, host: Str, port: Int, timeout_ms: Int) -> Result<Conn, Str>
    requires 0 <= port && port <= 65535 && 0 <= timeout_ms
```

Connects to host:port, trying each of its addresses (IPv6 and IPv4) in
turn and waiting at most `timeout_ms` milliseconds in total. The
host name is resolved with the system resolver, which may block for
longer. The connection is non-blocking, like an accepted one. On failure,
`Err` says why the connection could not be made.

### `ready`

```kei
pub fn ready(net: Net, c: Conn, writable: Bool, timeout_ms: Int) -> Int
    requires 0 <= timeout_ms
    ensures -1 <= result && result <= 1
{
    return sys_poll_one(net, c.h, writable, timeout_ms)
}
```

Waits until c can be read (or written, with `writable`), at most
`timeout_ms` milliseconds, without using the poller of `wait`: 1 when
ready, 0 on timeout, -1 on error. For clients; a server should use `wait`.

### `accept_ready`

```kei
pub fn accept_ready(net: Net, l: Listener, timeout_ms: Int) -> Int
    requires 0 <= timeout_ms
    ensures -1 <= result && result <= 1
{
    return sys_poll_one(net, l.h, false, timeout_ms)
}
```

Waits until a connection is waiting on l, at most `timeout_ms`
milliseconds: 1 when one is, 0 on timeout, -1 on error. With `accept`,
this is how a task serves connections without the poller (roadmap C3).

### `accepted_conns`

```kei
pub fn accepted_conns(net: Net) -> Int
    ensures 0 <= result
```

The connections this process accepted and has not closed yet (dialed
ones are not counted). A server that starts a task per connection
compares it with its limit before accepting another.

### `watch`

```kei
pub fn watch(net: Net, c: Conn, readable: Bool, writable: Bool) -> Bool {
    return sys_watch(net, c.h, readable, writable)
}
```

Which readiness of a connection `wait` reports.

### `watch_listener`

```kei
pub fn watch_listener(net: Net, l: Listener) -> Bool {
    return sys_watch(net, l.h, true, false)
}
```

### `unwatch_listener`

```kei
pub fn unwatch_listener(net: Net, l: Listener) -> Bool {
    return sys_watch(net, l.h, false, false)
}
```

### `unwatch`

```kei
pub fn unwatch(net: Net, c: Conn) -> Bool {
    return sys_watch(net, c.h, false, false)
}
```

### `wait`

```kei
pub fn wait(net: Net, timeout_ms: Int) -> [Event]
    requires -1 <= timeout_ms
```

Waits until a watched socket is ready, at most `timeout_ms` milliseconds
(-1: no limit). Returns early, possibly with no events, on a signal.

### `conn_id`

```kei
pub fn conn_id(c: Conn) -> Int {
    return c.h
}
```

### `listener_id`

```kei
pub fn listener_id(l: Listener) -> Int {
    return l.h
}
```

### `now_ms`

```kei
pub fn now_ms(clk: Clock) -> Int
    ensures 0 <= result && result <= 4611686018427387903
{
    return sys_now_ms(clk)
}
```

Milliseconds on a monotonic clock (for timeouts).

### `unix_time`

```kei
pub fn unix_time(clk: Clock) -> Int {
    return sys_unix_time(clk)
}
```

Seconds since 1970-01-01 00:00:00 UTC.

### `workers`

```kei
pub fn workers(proc: Proc, n: Int) -> Int
    ensures 0 <= result && (n <= 1 ==> result == 0) && (n > 1 ==> result < n)
{
    return sys_workers(proc, n)
}
```

Starts n worker processes (n <= 1: none) and returns the index of the
worker that is running, from 0 to n - 1. The first process stays behind
as a supervisor: it restarts workers that die and, on SIGTERM or SIGINT,
asks them to stop, waits for them and exits. Installs the SIGTERM and
SIGINT handlers that `stopping` reports, also when n <= 1.

### `stopping`

```kei
pub fn stopping(proc: Proc) -> Bool {
    return sys_stopping(proc)
}
```

SIGTERM or SIGINT has arrived (after `workers` installed the handlers):
finish the work in progress and stop.
