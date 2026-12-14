//! std/net and std/http against real sockets: builds tests/http/server (a
//! server with small limits and short timeouts) and talks to it over TCP.
//! Unix only. Requires `z3` and a C compiler (`zig` or `cc`) on PATH.
#![cfg(unix)]

use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

fn build(name: &str) -> std::path::PathBuf {
    build_pkg("tests/http/server", name)
}

fn build_pkg(pkg: &str, name: &str) -> std::path::PathBuf {
    let bin = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
    let out = Command::new(env!("CARGO_BIN_EXE_kei"))
        .args(["build", pkg, "-o", bin.to_str().unwrap()])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("run kei");
    assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stderr).contains("fully verified"));
    bin
}

struct Server {
    child: Child,
    port: u16,
}

impl Server {
    fn start(bin: &std::path::Path, arg: &str, port: u16) -> Server {
        Server::start_args(bin, &[arg], port)
    }
    fn start_args(bin: &std::path::Path, args: &[&str], port: u16) -> Server {
        let child = Command::new(bin).args(args).spawn().expect("start server");
        let t = Instant::now();
        while TcpStream::connect(("127.0.0.1", port)).is_err() {
            assert!(t.elapsed() < Duration::from_secs(10), "server did not start");
            std::thread::sleep(Duration::from_millis(20));
        }
        Server { child, port }
    }
    fn conn(&self) -> TcpStream {
        let s = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        s
    }
    fn stop(mut self) -> i32 {
        let pid = self.child.id().to_string();
        Command::new("kill").args(["-TERM", &pid]).status().unwrap();
        let t = Instant::now();
        loop {
            if let Some(st) = self.child.try_wait().unwrap() {
                return st.code().unwrap_or(-1);
            }
            assert!(t.elapsed() < Duration::from_secs(10), "server did not stop");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

/// Reads one response: head and a Content-Length body.
fn response(s: &mut TcpStream) -> String {
    let mut buf = Vec::new();
    let mut b = [0u8; 65536];
    loop {
        if let Some(end) = find(&buf, b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buf[..end]).to_lowercase();
            let cl: usize = head.lines().find_map(|l| l.strip_prefix("content-length: ")).map(|v| v.trim().parse().unwrap()).unwrap_or(0);
            let bodiless = head.starts_with("http/1.1 1") || head.starts_with("http/1.1 204") || head.starts_with("http/1.1 304");
            let want = end + 4 + if bodiless { 0 } else { cl };
            if buf.len() >= want {
                let r = String::from_utf8_lossy(&buf[..want]).into_owned();
                // keep pipelined bytes for the next call
                PENDING.with(|p| p.borrow_mut().extend_from_slice(&buf[want..]));
                return r;
            }
        }
        let n = s.read(&mut b).unwrap_or(0);
        if n == 0 {
            return String::from_utf8_lossy(&buf).into_owned();
        }
        buf.extend_from_slice(&b[..n]);
    }
}

thread_local! {
    static PENDING: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    h.windows(n.len()).position(|w| w == n)
}

fn exchange(srv: &Server, req: &str) -> String {
    let mut s = srv.conn();
    s.write_all(req.as_bytes()).unwrap();
    response(&mut s)
}

/// The peer closed the connection (after reading what was left).
fn closed(s: &mut TcpStream) -> bool {
    let mut b = [0u8; 4096];
    loop {
        match s.read(&mut b) {
            Ok(0) => return true,
            Ok(_) => continue,
            Err(_) => return false,
        }
    }
}

#[test]
fn http_server_end_to_end() {
    let bin = build("kei-http-test");
    let srv = Server::start(&bin, "1", 18200);

    // a plain request, with Date and handler headers
    let r = exchange(&srv, "GET /x HTTP/1.1\r\nHost: t\r\n\r\n");
    assert!(r.starts_with("HTTP/1.1 404 Not Found\r\n"), "{r}");
    assert!(r.contains("\r\nx-test: 1\r\n") && r.contains("\r\ndate: ") && r.ends_with("nope\n"), "{r}");

    // bodies: Content-Length and chunked
    let r = exchange(&srv, "POST /echo?q HTTP/1.1\r\nHost: t\r\nContent-Length: 5\r\n\r\nhello");
    assert!(r.ends_with("POST /echo?q 5:hello"), "{r}");
    let r = exchange(
        &srv,
        "POST /echo HTTP/1.1\r\nHost: t\r\nTransfer-Encoding: chunked\r\n\r\n4;x=1\r\nWiki\r\n5\r\npedia\r\n0\r\nT: v\r\n\r\n",
    );
    assert!(r.ends_with("POST /echo 9:Wikipedia"), "{r}");

    // pipelining and keep-alive: two requests in one write, answered in order
    let mut s = srv.conn();
    s.write_all(b"GET /echo?1 HTTP/1.1\r\nHost: t\r\n\r\nGET /echo?2 HTTP/1.1\r\nHost: t\r\n\r\n").unwrap();
    PENDING.with(|p| p.borrow_mut().clear());
    let a = response(&mut s);
    let rest = PENDING.with(|p| std::mem::take(&mut *p.borrow_mut()));
    let b = if rest.is_empty() { response(&mut s) } else { String::from_utf8_lossy(&rest).into_owned() };
    assert!(a.ends_with("/echo?1 0:") && b.contains("/echo?2 0:"), "{a}\n---\n{b}");

    // HTTP/1.0 closes after the response
    let mut s = srv.conn();
    s.write_all(b"GET /echo HTTP/1.0\r\n\r\n").unwrap();
    let r = response(&mut s);
    assert!(r.contains("connection: close"), "{r}");
    assert!(closed(&mut s));

    // malformed and oversized requests are rejected and the connection closed
    for (req, status) in [
        ("POST / HTTP/1.1\r\nHost: t\r\nContent-Length: 3\r\nTransfer-Encoding: chunked\r\n\r\n", "400"),
        ("POST / HTTP/1.1\r\nHost: t\r\nContent-Length: 3\r\nContent-Length: 4\r\n\r\n", "400"),
        ("GET / HTTP/1.1\nHost: t\r\n\r\n", "400"),
        ("GET / HTTP/1.1\r\nHost: t\r\n x: folded\r\n\r\n", "400"),
        ("GET / HTTP/1.1\r\n\r\n", "400"),
        ("GET / HTTP/3.0\r\nHost: t\r\n\r\n", "505"),
        ("POST / HTTP/1.1\r\nHost: t\r\nTransfer-Encoding: gzip\r\n\r\n", "501"),
        ("POST / HTTP/1.1\r\nHost: t\r\nContent-Length: 5000\r\n\r\n", "413"),
        ("POST / HTTP/1.1\r\nHost: t\r\nExpect: tea\r\n\r\n", "417"),
    ] {
        let mut s = srv.conn();
        s.write_all(req.as_bytes()).unwrap();
        let r = response(&mut s);
        assert!(r.starts_with(&format!("HTTP/1.1 {status} ")), "{req:?} -> {r}");
        assert!(r.contains("connection: close"), "{r}");
        assert!(closed(&mut s), "{req:?}");
    }
    let big = format!("GET / HTTP/1.1\r\nHost: t\r\nX: {}\r\n\r\n", "a".repeat(2000));
    assert!(exchange(&srv, &big).starts_with("HTTP/1.1 431 "));
    let many: String = (0..11).map(|i| format!("H{i}: v\r\n")).collect();
    assert!(exchange(&srv, &format!("GET / HTTP/1.1\r\nHost: t\r\n{many}\r\n")).starts_with("HTTP/1.1 431 "));

    // Expect: 100-continue
    let mut s = srv.conn();
    s.write_all(b"POST /echo HTTP/1.1\r\nHost: t\r\nContent-Length: 2\r\nExpect: 100-continue\r\n\r\n").unwrap();
    let r = response(&mut s);
    assert!(r.starts_with("HTTP/1.1 100 Continue\r\n"), "{r}");
    s.write_all(b"ok").unwrap();
    assert!(response(&mut s).ends_with("2:ok"));

    // a large response arrives whole (partial writes)
    let r = exchange(&srv, "GET /big HTTP/1.1\r\nHost: t\r\n\r\n");
    assert!(r.contains("content-length: 1000000\r\n") && r.len() > 1000000, "{}", r.len());

    // HEAD: the length of the body, but no body
    let mut s = srv.conn();
    s.write_all(b"HEAD /echo HTTP/1.1\r\nHost: t\r\nConnection: close\r\n\r\n").unwrap();
    let mut all = String::new();
    s.read_to_string(&mut all).unwrap();
    assert!(all.contains("content-length: 13\r\n") && all.ends_with("\r\n\r\n"), "{all}");

    // a request head that is too slow gets 408; an idle connection is closed
    let mut s = srv.conn();
    s.write_all(b"GET / HTTP/1.1\r\nHo").unwrap();
    let t = Instant::now();
    let r = response(&mut s);
    assert!(r.starts_with("HTTP/1.1 408 "), "{r}");
    assert!(t.elapsed() >= Duration::from_millis(300) && t.elapsed() < Duration::from_secs(4), "{:?}", t.elapsed());
    let mut s = srv.conn();
    let t = Instant::now();
    assert!(closed(&mut s));
    assert!(t.elapsed() >= Duration::from_millis(300), "{:?}", t.elapsed());

    // the connection limit (50): extra connections wait, and are served
    // once others close
    let idle: Vec<TcpStream> = (0..50).map(|_| srv.conn()).collect();
    std::thread::sleep(Duration::from_millis(100));
    let mut s = srv.conn();
    s.write_all(b"GET /echo HTTP/1.1\r\nHost: t\r\n\r\n").unwrap();
    s.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
    let mut b = [0u8; 16];
    assert!(s.read(&mut b).is_err(), "served beyond the connection limit");
    for c in &idle {
        c.shutdown(Shutdown::Both).unwrap();
    }
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    assert!(response(&mut s).ends_with(" 0:"));
    drop(idle);

    // SIGTERM: the server finishes and exits cleanly
    // static files, routes and queries (std/http S8): traversal never escapes the root
    let get = |path: &str| exchange(&srv, &format!("GET {path} HTTP/1.1\r\nHost: t\r\n\r\n"));
    let r = get("/pub/");
    assert!(
        r.starts_with("HTTP/1.1 200 ") && r.contains("content-type: text/html") && r.contains("x-content-type-options: nosniff"),
        "{r}"
    );
    assert!(r.ends_with("<p>index</p>\n"), "{r}");
    assert!(get("/pub/style.css").contains("content-type: text/css"));
    for bad in [
        "/pub/../../net.rs",
        "/pub/%2e%2e/%2e%2e/net.rs",
        "/pub/..%2f..%2fnet.rs",
        "/files/%2e%2e/%2e%2e/net.rs",
        "/pub/../server/main.kei",
        "/pub/%2e%2e/server/main.kei",
    ] {
        let r = get(bad);
        assert!(r.starts_with("HTTP/1.1 404 "), "{bad}: {r}");
    }
    for bad in ["/pub/a%00b", "/pub/a%5cb", "/pub/%zz", "/q?name=%zz"] {
        let r = get(bad);
        assert!(r.starts_with("HTTP/1.1 400 "), "{bad}: {r}");
    }
    assert!(get("/files/style.css").ends_with("body { color: red }\n"));
    assert!(get("/users/42").ends_with("user 42"));
    assert!(get("/users/a%2Fb").starts_with("HTTP/1.1 404 "));
    assert!(get("/q?name=k%C3%A9i+lang").ends_with("name=k\u{e9}i lang"));
    assert!(get("/q").ends_with("none"));
    let r = exchange(&srv, "POST /pub/index.html HTTP/1.1\r\nHost: t\r\nContent-Length: 0\r\n\r\n");
    assert!(r.starts_with("HTTP/1.1 405 ") && r.contains("allow: GET, HEAD"), "{r}");

    assert_eq!(srv.stop(), 0);
}

#[test]
fn http_server_with_worker_processes() {
    let bin = build("kei-http-workers");
    let srv = Server::start(&bin, "2", 18201);
    for i in 0..50 {
        let r = exchange(&srv, &format!("GET /echo?{i} HTTP/1.1\r\nHost: t\r\nConnection: close\r\n\r\n"));
        assert!(r.ends_with(&format!("/echo?{i} 0:")), "{r}");
    }
    assert_eq!(srv.stop(), 0);
}

/// Runs the Kei client (tests/http/client) and returns (exit code, output).
fn client(bin: &std::path::Path, args: &[&str]) -> (i32, String) {
    let out = Command::new(bin).args(args).output().expect("run client");
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned())
}

/// A one-shot server: answers each connection with the next canned response
/// (then closes), and records the requests it received.
fn canned(responses: Vec<&'static [u8]>) -> (u16, std::thread::JoinHandle<Vec<String>>) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let h = std::thread::spawn(move || {
        let mut seen = Vec::new();
        for r in responses {
            let (mut s, _) = l.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut buf = Vec::new();
            let mut b = [0u8; 4096];
            while find(&buf, b"\r\n\r\n").is_none() {
                let n = s.read(&mut b).unwrap_or(0);
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&b[..n]);
            }
            seen.push(String::from_utf8_lossy(&buf).into_owned());
            if !r.is_empty() {
                s.write_all(r).unwrap();
            } else {
                std::thread::sleep(Duration::from_millis(3500));
            }
        }
        seen
    });
    (port, h)
}

#[test]
fn http_client_end_to_end() {
    let bin = build_pkg("tests/http/client", "kei-http-client");
    let (port, h) = canned(vec![
        b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nWiki\r\n5\r\npedia\r\n0\r\n\r\n",
        b"HTTP/1.0 200 OK\r\nContent-Type: a/b\r\n\r\nuntil close",
        b"HTTP/1.1 204 No Content\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nContent-Length: 4\r\n\r\nabcd",
        b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nshort",
        b"HTX/1.1 200 OK\r\n\r\n",
        b"",
    ]);
    let url = format!("http://127.0.0.1:{port}/p?q=1");
    let (c, o) = client(&bin, &["GET", &url]);
    assert_eq!((c, o.as_str()), (0, "200\ntext/plain\nWikipedia"));
    let (c, o) = client(&bin, &["GET", &url]);
    assert_eq!((c, o.as_str()), (0, "200\na/b\nuntil close"));
    let (c, o) = client(&bin, &["POST", &url, "data"]);
    assert_eq!((c, o.as_str()), (0, "204\n\n"));
    let (c, o) = client(&bin, &["GET", &url]);
    assert!(c == 1 && o.contains("framing"), "{o}");
    let (c, o) = client(&bin, &["GET", &url]);
    assert!(c == 1 && o.contains("closed before"), "{o}");
    let (c, o) = client(&bin, &["GET", &url]);
    assert!(c == 1 && o.contains("status line"), "{o}");
    let t = Instant::now();
    let (c, o) = client(&bin, &["GET", &url]);
    assert!(c == 1 && o.contains("timed out") && t.elapsed() < Duration::from_secs(5), "{o}");
    let seen = h.join().unwrap();
    assert!(seen[0].starts_with("GET /p?q=1 HTTP/1.1\r\nhost: 127.0.0.1:"), "{}", seen[0]);
    assert!(seen[0].contains("\r\nx-from: kei\r\n") && seen[0].contains("\r\nconnection: close\r\n"), "{}", seen[0]);
    assert!(seen[2].starts_with("POST /p?q=1 ") && seen[2].contains("content-length: 4\r\n"), "{}", seen[2]);

    // against the Kei server, and errors that never reach the network
    let srv_bin = build("kei-http-client-srv");
    let srv = Server::start(&srv_bin, "3", 18202);
    let (c, o) = client(&bin, &["POST", "http://localhost:18202/echo", "hello"]);
    assert_eq!((c, o.as_str()), (0, "200\ntext/plain; charset=utf-8\nPOST /echo 5:hello"));
    let (c, o) = client(&bin, &["GET", "http://127.0.0.1:18202/big"]);
    assert!(c == 0 && o.len() == 1_000_000 + "200\ntext/plain; charset=utf-8\n".len(), "{}", o.len());
    assert_eq!(srv.stop(), 0);
    assert!(client(&bin, &["GET", "ftp://x/"]).1.contains("only http://"));
    assert!(client(&bin, &["GET", "http://a b/"]).1.contains("invalid host"));
    assert!(client(&bin, &["GET", "http://x:99999/"]).1.contains("invalid port"));
    assert!(client(&bin, &["BAD METHOD", "http://x/"]).1.contains("invalid method"));
}

/// examples/todo: the JSON API, the page and the static files, end to end.
#[test]
fn todo_example_end_to_end() {
    let bin = build_pkg("examples/todo", "kei-todo");
    let srv = Server::start(&bin, "18203", 18203);
    let post = |body: &str, ct: &str| {
        exchange(
            &srv,
            &format!(
                "POST /api/todos HTTP/1.1\r\nHost: x\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
        )
    };
    let r = exchange(&srv, "GET /api/todos HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
    assert!(r.starts_with("HTTP/1.1 200") && r.ends_with("\r\n\r\n[]\n"), "{r}");
    let r = post("{\"title\":\"<b>\\\"x\\\"</b>\"}", "application/json");
    assert!(r.starts_with("HTTP/1.1 201") && r.contains("location: /api/todos/1"), "{r}");
    assert!(r.ends_with("{\"id\":1,\"title\":\"<b>\\\"x\\\"</b>\",\"done\":false}\n"), "{r}");
    let r = post("{\"title\":\"x\",\"dnoe\":true}", "application/json");
    assert!(r.starts_with("HTTP/1.1 400") && r.contains("unknown field"), "{r}");
    let r = post("{\"title\":\"x\"}", "text/plain");
    assert!(r.starts_with("HTTP/1.1 400") && r.contains("content-type"), "{r}");
    let body = "{\"done\":true}";
    let r = exchange(&srv, &format!("PATCH /api/todos/1 HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()));
    assert!(r.starts_with("HTTP/1.1 200") && r.contains("\"done\":true"), "{r}");
    let r = exchange(&srv, "PUT /api/todos/1 HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
    assert!(r.starts_with("HTTP/1.1 405") && r.contains("allow: GET, HEAD, PATCH, DELETE"), "{r}");
    let r = exchange(&srv, "DELETE /api/todos/1 HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
    assert!(r.starts_with("HTTP/1.1 204"), "{r}");
    let r = exchange(&srv, "GET /api/todos/1 HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
    assert!(r.starts_with("HTTP/1.1 404"), "{r}");
    let r = exchange(&srv, "GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
    assert!(r.starts_with("HTTP/1.1 200") && r.contains("text/html") && r.contains("/static/app.js"), "{r}");
    let r = exchange(&srv, "GET /static/../main.kei HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
    assert!(r.starts_with("HTTP/1.1 404"), "{r}");
    assert_eq!(srv.stop(), 0);
}

/// std/tls against Go's crypto/tls (tests/tls/goserver): a full TLS 1.3
/// handshake with a pinned Ed25519 key, an echo, a 100 kB answer spanning
/// many records, and a refused connection when the pin is wrong.
#[test]
fn tls_client_against_go() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let go_bin = std::env::temp_dir().join(format!("kei-goserver-{}", std::process::id()));
    let out = Command::new("go")
        .args(["build", "-o", go_bin.to_str().unwrap(), "."])
        .current_dir(root.join("tests/tls/goserver"))
        .output()
        .expect("go is needed for this test (Go's crypto/tls is the peer)");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let client = build_pkg("tests/tls/client", "kei-tlsclient");
    let run = |mode: &str, msg: &str, wrong_pin: bool| {
        let mut srv = Command::new(&go_bin).args(["0", mode]).stdout(std::process::Stdio::piped()).spawn().expect("start go server");
        let mut line = String::new();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(srv.stdout.take().unwrap()), &mut line).unwrap();
        let f: Vec<&str> = line.split_whitespace().collect();
        assert_eq!(f[0], "ready", "{line}");
        let pin = if wrong_pin { "00".repeat(32) } else { f[2].to_string() };
        let o = Command::new(&client).args(["127.0.0.1", f[1], &pin, msg]).output().unwrap();
        let _ = srv.kill();
        let _ = srv.wait();
        (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
    };
    let (code, out, err) = run("", "hello tls", false);
    assert_eq!((code, out.as_str()), (0, "echo: hello tls\nclosed\n"), "{err}");
    assert!(err.contains("key exchange: X25519\n"), "{err}");
    // a server that only speaks the post-quantum hybrid
    let (code, out, err) = run("pq", "hello pq", false);
    assert_eq!((code, out.as_str()), (0, "echo: hello pq\nclosed\n"), "{err}");
    assert!(err.contains("key exchange: X25519MLKEM768\n"), "{err}");
    let (code, out, err) = run("big", "hi", false);
    assert_eq!(code, 0, "{err}");
    assert_eq!(out.len(), 100_000 + 1 + "echo: hi\n".len() + "closed\n".len());
    assert!(out.ends_with("\necho: hi\nclosed\n"));
    let (code, _, err) = run("", "x", true);
    assert_eq!(code, 1);
    assert!(err.contains("does not hold the pinned key"), "{err}");

    // Certificate chains: the server prints its root (DER, hex) and serves
    // leaf + intermediate for "localhost".
    let chain = |mode: &str, host: &str, other_root: bool| {
        let mut srv = Command::new(&go_bin).args(["0", mode]).stdout(std::process::Stdio::piped()).spawn().expect("start go server");
        let mut line = String::new();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(srv.stdout.take().unwrap()), &mut line).unwrap();
        let f: Vec<&str> = line.split_whitespace().collect();
        assert_eq!(f[0], "ready", "{line}");
        // another root: the Ed25519 root of the std/x509 fixtures
        let root = if other_root { ed_root_hex(root) } else { f[2].to_string() };
        let o = Command::new(&client).args([host, f[1], &format!("root={root}"), "hi"]).output().unwrap();
        let _ = srv.kill();
        let _ = srv.wait();
        (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
    };
    for mode in ["chain-rsa", "chain-ed"] {
        let (code, out, err) = chain(mode, "localhost", false);
        assert_eq!((code, out.as_str()), (0, "echo: hi\nclosed\n"), "{mode}: {err}");
    }
    let refused = |mode: &str, host: &str, other_root: bool, why: &str| {
        let (code, _, err) = chain(mode, host, other_root);
        assert_eq!(code, 1, "{mode}");
        assert!(err.contains(why), "{mode}: {err}");
    };
    refused("chain-ed", "127.0.0.1", false, "not valid for 127.0.0.1");
    refused("chain-ed", "localhost", true, "no trusted issuer");
    refused("expired", "localhost", false, "expired");
    // handshake signatures with P-256 or RSA under 3072 bits are not accepted (ADR 0019)
    refused("chain-p256", "localhost", false, "alert 40");
    refused("chain-rsa2048", "localhost", false, "not accepted for handshakes");

    // https:// through std/http's client
    let https = build_pkg("tests/tls/https", "kei-https");
    let mut srv = Command::new(&go_bin).args(["0", "https"]).stdout(std::process::Stdio::piped()).spawn().expect("start go server");
    let mut line = String::new();
    std::io::BufRead::read_line(&mut std::io::BufReader::new(srv.stdout.take().unwrap()), &mut line).unwrap();
    let f: Vec<&str> = line.split_whitespace().collect();
    let get = |url: String| {
        let o = Command::new(&https).args([url.as_str(), f[2]]).output().unwrap();
        (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr))
    };
    let r1 = get(format!("https://localhost:{}/a/b?x=1", f[1]));
    let r2 = get(format!("https://127.0.0.1:{}/", f[1]));
    let _ = srv.kill();
    let _ = srv.wait();
    assert_eq!(r1, (0, "200 hello https GET /a/b\n".to_string()));
    assert!(r2.0 == 1 && r2.1.contains("not valid for 127.0.0.1"), "{r2:?}");
}

/// The std/tls server (tests/tls/server) against Go's crypto/tls client
/// (tests/tls/goclient) and against the std/tls client: Ed25519 and
/// RSA-3072 identities (PKCS#8 and PKCS#1 keys), identities that are
/// refused (RSA-2048, P-256, a key of another certificate), a client that
/// needs a HelloRetryRequest and a client without X25519.
#[test]
fn tls_server_against_go() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let go_bin = std::env::temp_dir().join(format!("kei-goclient-{}", std::process::id()));
    let out = Command::new("go")
        .args(["build", "-o", go_bin.to_str().unwrap(), "."])
        .current_dir(root.join("tests/tls/goclient"))
        .output()
        .expect("go is needed for this test (Go's crypto/tls is the peer)");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let dir = std::env::temp_dir().join(format!("kei-tlsserver-certs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let d = dir.to_str().unwrap().to_string();
    let o = Command::new(&go_bin).args(["gen", &d]).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let server = build_pkg("tests/tls/server", "kei-tlsserver");
    // not "kei-tlsclient": tls_client_against_go runs in parallel and would
    // overwrite the binary while this test runs it
    let client = build_pkg("tests/tls/client", "kei-tlsclient-srv");
    let path = |f: &str| dir.join(f).to_str().unwrap().to_string();
    // starts the server for `n` connections and waits for "ready"
    let start = |cert: &str, key: &str, n: &str| {
        let mut srv = Command::new(&server)
            .args([path(cert), path(key), "18204".to_string(), n.to_string()])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("start server");
        // "ready" comes on stderr, which is not buffered
        let mut e = std::io::BufReader::new(srv.stderr.take().unwrap());
        let mut line = String::new();
        std::io::BufRead::read_line(&mut e, &mut line).unwrap();
        let r = std::io::BufReader::new(srv.stdout.take().unwrap());
        (srv, r, line)
    };
    let go_at = |port: &str, args: &[&str]| {
        let mut a = vec![port, d.as_str()];
        a.extend_from_slice(args);
        let o = Command::new(&go_bin).args(&a).output().unwrap();
        (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
    };
    let go = |args: &[&str]| go_at("18204", args);
    let root_hex = pem_der_hex(&dir.join("root.pem"), 1);
    for (cert, key) in [("ed.pem", "ed.key"), ("rsa.pem", "rsa.key"), ("rsa.pem", "rsa1.key")] {
        let (mut srv, mut r, line) = start(cert, key, "7");
        assert_eq!(line, "ready\n", "{cert} {key}");
        // Go's default offers X25519MLKEM768, which the server prefers
        for (mode, kx) in
            [("", "X25519MLKEM768"), ("pq", "X25519MLKEM768"), ("x25519", "X25519"), ("hrr", "X25519"), ("pqhrr", "X25519MLKEM768")]
        {
            let (code, out, err) = go(&["localhost", "hello", mode]);
            assert_eq!((code, out.as_str()), (0, format!("echo localhost {kx}: hello\nclosed\n").as_str()), "{cert} {key} {mode}: {err}");
        }
        let (code, _, err) = go(&["localhost", "x", "p256"]);
        assert_eq!(code, 1, "{cert} {key}");
        assert!(err.contains("handshake failure"), "{err}");
        let o = Command::new(&client).args(["localhost", "18204", &format!("root={root_hex}"), "from kei"]).output().unwrap();
        assert_eq!(
            String::from_utf8_lossy(&o.stdout),
            "echo localhost X25519MLKEM768: from kei\nclosed\n",
            "{}",
            String::from_utf8_lossy(&o.stderr)
        );
        assert_eq!(srv.wait().unwrap().code(), Some(0));
        let mut rest = String::new();
        std::io::Read::read_to_string(&mut r, &mut rest).unwrap();
        assert_eq!(rest, "refused: the client supports neither X25519MLKEM768 nor X25519\n");
    }
    // std/http serving HTTPS: three requests over one keep-alive connection
    let https = build_pkg("tests/http/server", "kei-https-server");
    for (cert, key) in [("ed.pem", "ed.key"), ("rsa.pem", "rsa.key")] {
        let srv = Server::start_args(&https, &["4", &path(cert), &path(key)], 18205);
        let (code, out, err) = go_at("18205", &["localhost", "/users/1,/users/2,/q?name=kei", "http"]);
        assert_eq!(code, 0, "{err}");
        assert_eq!(out, "200 user 1\n200 user 2\n200 name=kei\nconnections 1\n", "{cert}: {err}");
        // a client that speaks plain HTTP to the HTTPS port is closed without an answer
        let mut c = srv.conn();
        c.write_all(b"GET / HTTP/1.1\r\nHost: t\r\n\r\n").unwrap();
        let mut b = Vec::new();
        let _ = c.read_to_end(&mut b);
        assert!(!String::from_utf8_lossy(&b).contains("HTTP/1.1"), "{b:?}");
        assert_eq!(srv.stop(), 0);
    }
    for (cert, key, why) in [
        ("rsa2048.pem", "rsa2048.key", "below 3072 bits"),
        ("p256.pem", "p256.key", "ECDSA keys cannot sign"),
        ("ed.pem", "rsa.key", "does not belong to the first certificate"),
    ] {
        let (mut srv, _, line) = start(cert, key, "1");
        assert!(line.starts_with("identity: ") && line.contains(why), "{line}");
        assert_eq!(srv.wait().unwrap().code(), Some(1));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The DER (hex) of the Ed25519 root in tests/x509/data/chain-ed25519.pem.
fn ed_root_hex(root: &std::path::Path) -> String {
    pem_der_hex(&root.join("tests/x509/data/chain-ed25519.pem"), 2)
}

/// The DER (hex) of the `nth` (from 1) certificate of a PEM file.
fn pem_der_hex(file: &std::path::Path, nth: usize) -> String {
    let pem = std::fs::read_to_string(file).unwrap();
    let block = pem.split("-----BEGIN CERTIFICATE-----").nth(nth).unwrap().split("-----END CERTIFICATE-----").next().unwrap();
    let b64: String = block.chars().filter(|c| !c.is_whitespace()).collect();
    let mut out = Vec::new();
    let mut acc = 0u32;
    let mut bits = 0;
    for c in b64.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out.iter().map(|b| format!("{b:02x}")).collect()
}

/// Light tasks on one scheduler thread (`taskset -c 0` where it exists):
/// a timed-out read reports Pending, two readers of one connection both
/// wake, dialing reuses a closed descriptor number, and a task polling a
/// channel lets the producer on its thread run.
#[test]
fn light_tasks_share_one_thread() {
    let bin = build_pkg("tests/lighttask", "kei-lighttask");
    let one_cpu = cfg!(target_os = "linux") && Command::new("taskset").arg("--version").output().is_ok();
    let mut cmd = if one_cpu {
        let mut c = Command::new("taskset");
        c.args(["-c", "0"]).arg(&bin);
        c
    } else {
        Command::new(&bin)
    };
    let mut child = cmd.stdout(std::process::Stdio::piped()).spawn().expect("start");
    let t0 = std::time::Instant::now();
    loop {
        if child.try_wait().unwrap().is_some() {
            break;
        }
        assert!(t0.elapsed() < Duration::from_secs(30), "light tasks hung");
        std::thread::sleep(Duration::from_millis(50));
    }
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let mut lines: Vec<&str> = text.lines().collect();
    lines.sort();
    assert_eq!(lines.len(), 8, "{text}");
    assert_eq!(&lines[..5], &["dial ok", "dial ok", "dial ok", "eof closed", "got 100"], "{text}");
    assert_eq!(lines[5], "idle pending", "{text}");
    assert!(lines[6].starts_with("r1 data ") && lines[7].starts_with("r2 data "), "{text}");
}

/// Roadmap C3: one task per connection. tests/tasknet accepts 40
/// connections and starts a task for each (`s.spawn(serve, io, c)`); every
/// task echoes with blocking-style I/O, and all of them run at once.
#[test]
fn one_task_per_connection_serves_clients_in_parallel() {
    use std::io::{BufRead, BufReader, Read, Write};
    let bin = build_pkg("tests/tasknet", "kei-tasknet");
    let n = 40;
    let mut child = Command::new(&bin)
        .args(["18206", &n.to_string()])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("start server");
    let mut ready = String::new();
    BufReader::new(child.stderr.take().unwrap()).read_line(&mut ready).unwrap();
    assert_eq!(ready, "ready\n");
    // every client waits, after its first answer, until all have had one:
    // the server can only answer them all if their tasks run at once
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(n));
    let clients: Vec<_> = (0..n)
        .map(|i| {
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                let mut s = TcpStream::connect(("127.0.0.1", 18206)).unwrap();
                s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
                for k in 0..10 {
                    let msg = format!("conn {i} line {k} {}\n", "x".repeat(k * 700));
                    s.write_all(msg.as_bytes()).unwrap();
                    let mut got = vec![0u8; msg.len()];
                    s.read_exact(&mut got).unwrap();
                    assert_eq!(got, msg.as_bytes());
                    if k == 0 {
                        barrier.wait();
                    }
                }
            })
        })
        .collect();
    for c in clients {
        c.join().unwrap();
    }
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout), format!("served {n}\n"));
}

#[test]
fn http_server_with_one_task_per_connection() {
    use std::io::{Read, Write};
    let bin = build_pkg("tests/httptask", "kei-httptask");
    let srv = Server::start(&bin, "18207", 18207);
    // a client that sends half a request head holds up nobody
    let mut slow = srv.conn();
    slow.write_all(b"GET /hello HTTP/1.1\r\nHo").unwrap();
    // many keep-alive clients at once; each waits, after its first answer,
    // until all have had one, so their tasks must run side by side
    let n = 30;
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(n));
    let clients: Vec<_> = (0..n)
        .map(|i| {
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                let mut s = TcpStream::connect(("127.0.0.1", 18207)).unwrap();
                s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
                for k in 0..5 {
                    let body = format!("client {i} request {k} {}", "y".repeat(k * 900));
                    let req = format!("POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n{body}", body.len());
                    s.write_all(req.as_bytes()).unwrap();
                    let r = response(&mut s);
                    assert!(r.starts_with("HTTP/1.1 200"), "{r}");
                    assert!(r.ends_with(&body), "{r}");
                    if k == 0 {
                        barrier.wait();
                    }
                }
            })
        })
        .collect();
    for c in clients {
        c.join().unwrap();
    }
    // pipelined requests are answered in order on one connection
    let mut p = srv.conn();
    p.write_all(b"GET /hello?name=a HTTP/1.1\r\nHost: x\r\n\r\nGET /hello?name=b HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
    PENDING.with(|q| q.borrow_mut().clear());
    let first = response(&mut p);
    let rest = PENDING.with(|q| std::mem::take(&mut *q.borrow_mut()));
    let second = if rest.is_empty() { response(&mut p) } else { String::from_utf8_lossy(&rest).into_owned() };
    assert!(first.ends_with("hello a\n"), "{first}");
    assert!(second.ends_with("hello b\n"), "{second}");
    // a task that stops serving closes its connection with http.close
    let mut c = srv.conn();
    c.write_all(b"GET /close HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
    let mut all = String::new();
    c.read_to_string(&mut all).unwrap();
    assert!(all.starts_with("HTTP/1.1 404"), "{all}");
    // a bad request gets 400 and the connection is closed
    let mut b = srv.conn();
    b.write_all(b"BAD\r\n\r\n").unwrap();
    let mut all = String::new();
    b.read_to_string(&mut all).unwrap();
    assert!(all.starts_with("HTTP/1.1 400"), "{all}");
    // the slow client finishes its request and is answered
    slow.write_all(b"st: x\r\n\r\n").unwrap();
    assert!(response(&mut slow).ends_with("hello world\n"));
    // SIGTERM: idle connections close and the server exits cleanly
    drop(p);
    assert_eq!(srv.stop(), 0);
}

/// What a conformance case expects: a status in a range, or no answer yet
/// (the server must wait for the rest of an incomplete request).
enum Expect {
    Status(u16, u16),
    Wait,
}

/// HTTP/1.1 conformance (RFC 9110 / 9112), in the spirit of h1spec: each
/// case is sent on its own connection, and the first status line (or the
/// lack of one within 300 ms) is checked.
fn conformance(port: u16) -> Vec<String> {
    use std::io::{Read, Write};
    use Expect::*;
    let cases: Vec<(&str, &[u8], Expect)> = vec![
        ("plain GET", b"GET /echo HTTP/1.1\r\nHost: x\r\n\r\n", Status(200, 299)),
        ("HTTP/1.0 without Host", b"GET /echo HTTP/1.0\r\n\r\n", Status(200, 299)),
        ("empty header value", b"GET /echo HTTP/1.1\r\nHost: x\r\nX-Empty:\r\n\r\n", Status(200, 299)),
        ("tabs and spaces around a value", b"GET /echo HTTP/1.1\r\nHost: x\r\nX-A: \t v \t\r\n\r\n", Status(200, 299)),
        ("POST with Content-Length", b"POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 5\r\n\r\nhello", Status(200, 299)),
        ("chunked body", b"POST /echo HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n\r\n", Status(200, 299)),
        ("Expect: 100-continue", b"POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 5\r\nExpect: 100-continue\r\n\r\n", Status(100, 100)),
        ("missing Host", b"GET /echo HTTP/1.1\r\n\r\n", Status(400, 499)),
        ("two Host fields", b"GET /echo HTTP/1.1\r\nHost: a\r\nHost: b\r\n\r\n", Status(400, 499)),
        ("negative Content-Length", b"POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: -1\r\n\r\n", Status(400, 499)),
        ("non-numeric Content-Length", b"POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 1x\r\n\r\nx", Status(400, 499)),
        (
            "Content-Length past 64 bits",
            b"POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 99999999999999999999999\r\n\r\n",
            Status(400, 499),
        ),
        (
            "conflicting Content-Length values",
            b"POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\nab",
            Status(400, 499),
        ),
        (
            "Transfer-Encoding with Content-Length",
            b"POST /echo HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\ncontent-length: 5\r\n\r\n0\r\n\r\n",
            Status(400, 499),
        ),
        ("unknown Transfer-Encoding", b"POST /echo HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: gzip\r\n\r\n", Status(400, 599)),
        ("control byte in a value", b"GET /echo HTTP/1.1\r\nHost: x\r\nX-A: a\x01b\r\n\r\n", Status(400, 499)),
        ("space before the colon", b"GET /echo HTTP/1.1\r\nHost : x\r\n\r\n", Status(400, 499)),
        ("bad byte in a field name", b"GET /echo HTTP/1.1\r\nHost: x\r\nX(A): b\r\n\r\n", Status(400, 499)),
        ("obsolete line folding", b"GET /echo HTTP/1.1\r\nHost: x\r\nX-A: a\r\n b\r\n\r\n", Status(400, 499)),
        ("bare LF line ends", b"GET /echo HTTP/1.1\nHost: x\n\n", Status(400, 499)),
        ("no HTTP version", b"GET /echo\r\nHost: x\r\n\r\n", Status(400, 599)),
        ("unknown HTTP version", b"GET /echo HTTP/1.7\r\nHost: x\r\n\r\n", Status(400, 599)),
        ("garbage before the method", b"\x00\x01GET /echo HTTP/1.1\r\nHost: x\r\n\r\n", Status(400, 599)),
        ("incomplete method", b"GE", Wait),
        ("incomplete target", b"GET /ec", Wait),
        ("incomplete version", b"GET /echo HTTP/1", Wait),
        ("incomplete request line", b"GET /echo HTTP/1.1\r", Wait),
        ("incomplete field name", b"GET /echo HTTP/1.1\r\nHo", Wait),
        ("incomplete field value", b"GET /echo HTTP/1.1\r\nHost: x", Wait),
        ("head without the empty line", b"GET /echo HTTP/1.1\r\nHost: x\r\n", Wait),
        ("incomplete body", b"POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 5\r\n\r\nhel", Wait),
        ("incomplete chunk", b"POST /echo HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhel", Wait),
    ];
    let mut failed = Vec::new();
    let threads: Vec<_> = cases
        .into_iter()
        .map(|(name, req, want)| {
            std::thread::spawn(move || {
                let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
                s.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
                s.write_all(req).unwrap();
                let mut buf = [0u8; 256];
                let got = match s.read(&mut buf) {
                    Ok(n) if n > 0 => {
                        let line = String::from_utf8_lossy(&buf[..n]).to_string();
                        line.get(9..12).and_then(|c| c.parse::<u16>().ok())
                    }
                    _ => None,
                };
                let ok = match (&want, got) {
                    (Status(lo, hi), Some(c)) => *lo <= c && c <= *hi,
                    (Wait, None) => true,
                    _ => false,
                };
                if ok {
                    None
                } else {
                    Some(format!("{name}: got {got:?}"))
                }
            })
        })
        .collect();
    for t in threads {
        if let Some(f) = t.join().unwrap() {
            failed.push(f);
        }
    }
    failed
}

#[test]
fn http_server_conforms_to_http_1_1() {
    let bin = build("kei-http-conformance");
    for (mode, port) in [("5", 18209), ("6", 18210)] {
        let srv = Server::start(&bin, mode, port);
        let failed = conformance(port);
        assert!(failed.is_empty(), "mode {mode}: {failed:?}");
        assert_eq!(srv.stop(), 0);
    }
}

/// Slow clients cannot starve the server: connections that trickle a head
/// or a body a byte at a time, and connections that send nothing, are cut
/// at the read timeout (400 ms here, counted from the first byte and not
/// reset by each byte; the event loop looks at deadlines about once a
/// second), while a normal client keeps being served.
fn slow_clients(port: u16) {
    use std::io::{Read, Write};
    // 30 connections trickling a head, 10 trickling a body, 5 silent ones
    let mut slow = Vec::new();
    for k in 0..45 {
        slow.push(std::thread::spawn(move || {
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            s.set_read_timeout(Some(Duration::from_millis(20))).unwrap();
            let t0 = Instant::now();
            let msg: Vec<u8> = if k < 30 {
                b"GET /echo HTTP/1.1\r\nHost: x\r\nX-Slow: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_vec()
            } else if k < 40 {
                let mut m = b"POST /echo HTTP/1.1\r\nHost: x\r\nContent-Length: 1000\r\n\r\n".to_vec();
                m.extend(std::iter::repeat_n(b'b', 1000));
                m
            } else {
                Vec::new()
            };
            let mut i = 0;
            let mut buf = [0u8; 512];
            while t0.elapsed() < Duration::from_secs(4) {
                if i < msg.len() && s.write_all(&msg[i..i + 1]).is_err() {
                    return t0.elapsed();
                }
                i += 1;
                match s.read(&mut buf) {
                    // an answer (408 or 413) or the end: the server gave up
                    Ok(_) => return t0.elapsed(),
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut => {}
                    Err(_) => return t0.elapsed(),
                }
                std::thread::sleep(Duration::from_millis(30));
            }
            Duration::from_secs(99)
        }));
    }
    std::thread::sleep(Duration::from_millis(100));
    // meanwhile a normal client is answered promptly, again and again
    for _ in 0..20 {
        let t = Instant::now();
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        s.write_all(b"GET /echo HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n").unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        assert!(out.starts_with("HTTP/1.1 200"), "{out}");
        assert!(t.elapsed() < Duration::from_millis(500), "a normal request took {:?}", t.elapsed());
        std::thread::sleep(Duration::from_millis(30));
    }
    for (k, h) in slow.into_iter().enumerate() {
        let took = h.join().unwrap();
        assert!(took < Duration::from_millis(2500), "slow connection {k} was kept for {took:?}");
    }
}

#[test]
fn slow_clients_do_not_starve_the_server() {
    let bin = build("kei-http-slow");
    // not the conformance test's ports: the two tests run in parallel
    for (mode, port) in [("5", 18211), ("6", 18212)] {
        let srv = Server::start(&bin, mode, port);
        slow_clients(port);
        assert_eq!(srv.stop(), 0);
    }
}
