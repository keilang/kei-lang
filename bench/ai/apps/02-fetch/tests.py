import hashlib
import signal
import socket
import threading
import time

from apps import MB, expect, expect_equal, free_port, hostile, shown


class Web:
    """A web server whose answer to a path is a function of the socket."""

    def __init__(self):
        self.pages, self.log, self.lock = {}, [], threading.Lock()
        self.inside, self.most = set(), 0  # the open connections
        self.requests = {}
        self.s = socket.create_server(("127.0.0.1", 0), backlog=1024)
        self.port = self.s.getsockname()[1]
        threading.Thread(target=self.accept, daemon=True).start()

    def accept(self):
        while True:
            try:
                c, _ = self.s.accept()
            except OSError:
                return
            with self.lock:
                self.inside.add(c)
                self.most = max(self.most, len(self.inside))
            threading.Thread(target=self.handle, args=(c,), daemon=True).start()

    def handle(self, c):
        path = None
        try:
            c.settimeout(20)
            c.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            data = b""
            while b"\r\n\r\n" not in data:
                more = c.recv(4096)
                if not more:
                    return
                data += more
            line = data.split(b"\r\n")[0].decode("latin-1")
            path = line.split(" ")[1]
            with self.lock:
                self.requests.setdefault(path, []).append(data)
                self.log.append((time.monotonic(), "start", path))
                n = len(self.requests[path])
            self.pages[path](c, n)
        except (OSError, KeyError, IndexError):
            pass
        finally:
            self.leave(c)
            with self.lock:
                self.log.append((time.monotonic(), "end", path))
            try:
                c.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass
            c.close()

    def leave(self, c):
        """Counts a connection as closed: before the client has all it waits
        for, so that one which opens its next connection at once is not
        blamed for two."""
        with self.lock:
            if c in self.inside:
                self.inside.remove(c)

    def url(self, path):
        return f"http://127.0.0.1:{self.port}{path}"

    def times(self, what, path):
        with self.lock:
            return [t for t, w, p in self.log if w == what and p == path]


def head(status, length=None):
    return f"HTTP/1.1 {status} Some Reason\r\nServer: test\r\n" + (f"Content-Length: {length}\r\n" if length is not None else "") + "\r\n"


def page(web, body, status=200, delay=0.0, length=True):
    def send(c, n):
        time.sleep(delay)
        web.leave(c)
        c.sendall(head(status, len(body) if length else None).encode() + body)

    return send


def in_turn(*pages):
    """The first request gets the first page, and so on; the last one stays."""
    return lambda c, n: pages[min(n, len(pages)) - 1](c, n)


def silence(c, n):
    c.recv(1)


def line(body, status=200):
    return f"{status} {len(body)} {sum(body) % 2**32}"


def fetch(app, limit, timeout, total, urls, seconds=30):
    app.write("urls", "".join(u + "\n" for u in urls))
    return app.run(limit, timeout, total, "urls", seconds=seconds)


def lines(p):
    return p.out.decode("latin-1").split("\n")[:-1]


def check(p, want, status):
    expect_equal(lines(p), want, "the lines")
    expect(p.out.endswith(b"\n") or not want, "the last line has no line break")
    expect_equal(p.p.returncode, status, "the exit status")


@shown
def test_pages(app):
    web = Web()
    web.pages = {"/a": page(web, b"hello"), "/b": page(web, b"", 404), "/c": page(web, bytes(range(256)) * 40, delay=0.2), "/d?x=1": page(web, b"no length", 201, length=False)}
    p = fetch(app, 4, 3000, 10000, [web.url(u) for u in ("/c", "/a", "/b", "/d?x=1", "/a")])
    check(p, [line(bytes(range(256)) * 40), line(b"hello"), "404 0 0", line(b"no length", 201), line(b"hello")], 0)
    request = web.requests["/a"][0].decode("latin-1")
    expect(request.startswith("GET /a HTTP/1.1\r\n"), f"the request is {request!r}")
    headers = [h.lower().replace(" ", "") for h in request.split("\r\n")]
    expect(f"host:127.0.0.1:{web.port}" in headers and "connection:close" in headers, f"Host or Connection is missing: {request!r}")


@shown
def test_trouble(app):
    web = Web()
    web.pages = {"/ok": page(web, b"x"), "/slow": page(web, b"late", delay=5), "/busy": in_turn(page(web, b"wait", 503), page(web, b"done"))}
    p = fetch(app, 2, 500, 20000, [web.url("/slow"), web.url("/busy"), f"http://127.0.0.1:{free_port()}/", web.url("/ok")])
    check(p, ["timeout", line(b"done"), "failed", line(b"x")], 1)


def test_bad_input(app):
    web = Web()
    web.pages = {"/": page(web, b"x")}
    app.write("urls", web.url("/") + "\n")
    app.write("bad", web.url("/") + "\nftp://127.0.0.1:1/\n")
    app.write("port", "http://127.0.0.1:70000/\n")
    app.write("empty", "")
    app.write("no-end", web.url("/"))
    for args in ([], ["1"], ["0", "100", "100", "urls"], ["1001", "100", "100", "urls"], ["x", "100", "100", "urls"], ["1", "100", "100", "missing"], ["1", "100", "1000", "bad"], ["1", "100", "1000", "port"], ["1", "100", "100", "urls", "more"]):
        p = app.run(*args, seconds=5)
        expect((p.p.returncode, bytes(p.out)) == (2, b""), f"`fetch {' '.join(args)}` should end with status 2 and write nothing: status {p.p.returncode}, standard output {bytes(p.out)!r}")
    check(app.run("1", "1000", "5000", "empty", seconds=5), [], 0)
    check(app.run("1", "1000", "5000", "no-end", seconds=5), [line(b"x")], 0)


def test_limit(app):
    web = Web()
    web.pages = {f"/{i}": page(web, str(i).encode() * 100, delay=0.2) for i in range(60)}
    p = fetch(app, 12, 5000, 30000, [web.url(f"/{i}") for i in range(60)])
    check(p, [line(str(i).encode() * 100) for i in range(60)], 0)
    expect(web.most <= 12, f"with LIMIT 12, {web.most} connections were open at the same time")
    expect(web.most == 12, f"with LIMIT 12 and 60 URLs, at most {web.most} connections were open at the same time")
    expect(p.seconds < 2.5, f"60 pages that take 0.2 seconds each took {p.seconds:.1f} seconds with LIMIT 12")


def test_lines_come_early(app):
    web = Web()
    web.pages = {"/1": page(web, b"one"), "/2": page(web, b"two", delay=0.6), "/3": page(web, b"three"), "/4": page(web, b"four", delay=2.5)}
    app.write("urls", "".join(web.url(u) + "\n" for u in ("/1", "/2", "/3", "/4")))
    p = app.start(4, 5000, 10000, "urls")
    p.until(lambda: p.out.count(b"\n") >= 1, 0.5, "the first line should come while the second URL is loading")
    p.until(lambda: p.out.count(b"\n") >= 3, 1.2, "the lines 1 to 3 should come while the fourth URL is loading")
    expect_equal(p.out.count(b"\n"), 3, "the number of lines while the fourth URL is loading")
    p.wait(5)
    check(p, [line(b"one"), line(b"two"), line(b"three"), line(b"four")], 0)


def test_timeout_is_for_the_whole_attempt(app):
    web = Web()

    def drip(c, n):
        c.sendall(head(200, 1000).encode())
        for _ in range(100):
            c.sendall(b"0123456789")
            time.sleep(0.05)

    web.pages = {"/drip": drip, "/silent": silence, "/ok": page(web, b"fine", delay=0.4)}
    p = fetch(app, 3, 700, 20000, [web.url(u) for u in ("/drip", "/silent", "/ok")])
    check(p, ["timeout", "timeout", line(b"fine")], 1)
    expect(p.seconds < 1.5, f"attempts with a timeout of 0.7 seconds took {p.seconds:.1f} seconds")
    expect_equal(len(web.requests["/drip"]), 1, "the number of attempts after a timeout")


@hostile
def test_broken_answers(app):
    web = Web()

    def cut(c, n):
        c.sendall(head(200, 100).encode() + b"only this")

    def garbage(c, n):
        c.sendall(b"SSH-2.0-OpenSSH_9.6\r\n\r\n")

    def nothing(c, n):
        pass

    def headers_only(c, n):
        c.sendall(b"HTTP/1.1 200 OK\r\nContent-Len")

    def small(c, n):
        for b in (head(200, 5).replace("Content-Length", "content-LENGTH") + "abcde").encode():
            c.sendall(bytes([b]))
            time.sleep(0.002)

    def longer(c, n):
        # what follows the body is not part of it
        c.sendall(head(200, 3).encode() + b"abcdef")

    web.pages = {"/cut": cut, "/garbage": garbage, "/nothing": nothing, "/headers": headers_only, "/small": small, "/longer": longer}
    p = fetch(app, 6, 3000, 20000, [web.url(u) for u in web.pages])
    check(p, ["failed"] * 4 + [line(b"abcde"), line(b"abc")], 1)
    expect_equal([len(web.requests[u]) for u in web.pages], [3, 3, 3, 3, 1, 1], "the number of attempts for each URL")


@hostile
def test_hostile_servers(app):
    web = Web()

    def says(*fields, body=b"abcde", status="200 OK"):
        return lambda c, n: c.sendall(f"HTTP/1.1 {status}\r\n{''.join(x + chr(13) + chr(10) for x in fields)}\r\n".encode() + body)

    def endless(first, more):
        def send(c, n):
            c.sendall(first)
            for _ in range(150):
                c.sendall(more * (MB // len(more)))

        return send

    bad = {f"/length-{i}": says(*x) for i, x in enumerate((
        ["Content-Length: -5"], ["Content-Length: +5"], ["Content-Length: 0x5"], ["Content-Length: 5 5"], ["Content-Length: 5a"],
        ["Content-Length: 18446744073709551621"], ["Content-Length: 4294967301"], ["Content-Length: 5", "Content-Length: 6"], ["Content-Length: 99999999999"]))}
    bad |= {f"/status-{i}": says("Content-Length: 5", status=x) for i, x in enumerate(("OK", "20", "2000 OK", "2x0 OK", "-200 OK"))}
    web.pages |= bad
    p = fetch(app, 20, 3000, 20000, [web.url(u) for u in bad])
    check(p, ["failed"] * len(bad), 1)
    ends = {"/header": endless(b"HTTP/1.1 200 OK\r\nX: ", b"x"), "/headers": endless(b"HTTP/1.1 200 OK\r\n", b"X: y\r\n"), "/status": endless(b"HTTP/1.1 200 ", b"x"),
            "/interim": endless(b"", b"HTTP/1.1 100 Continue\r\n\r\n")}
    web.pages |= ends | {"/ok": page(web, b"fine")}
    p = fetch(app, 5, 3000, 20000, [web.url(u) for u in ends] + [web.url("/ok")])
    expect(all(l in ("failed", "timeout") for l in lines(p)[:-1]), f"the lines for heads without an end: {lines(p)[:-1]}")
    expect_equal(lines(p)[-1:], [line(b"fine")], "the line for a page beside them")
    expect(p.peak < 100 * MB, f"heads without an end took {p.peak // MB} MB of memory")


def test_retries(app):
    web = Web()
    busy = page(web, b"busy", 503)
    web.pages = {"/third": in_turn(busy, busy, page(web, b"at last")), "/never": busy, "/late": in_turn(busy, silence), "/error": page(web, b"no", 500)}
    p = fetch(app, 4, 600, 20000, [web.url(u) for u in web.pages])
    check(p, [line(b"at last"), line(b"busy", 503), "timeout", line(b"no", 500)], 1)
    expect_equal([len(web.requests[u]) for u in web.pages], [3, 3, 2, 1], "the number of attempts for each URL")
    for path in ("/third", "/never"):
        starts, ends = web.times("start", path), web.times("end", path)
        for i, want in ((1, 0.1), (2, 0.2)):
            gap = starts[i] - ends[i - 1]
            expect(want - 0.02 <= gap < want + 0.25, f"attempt {i + 1} started {gap:.3f} seconds after attempt {i} ended, expected {want}")


def test_waiting_takes_no_place(app):
    web = Web()
    web.pages = {"/busy": page(web, b"busy", 503)}
    web.pages.update({f"/{i}": page(web, b"x", delay=0.02) for i in range(5)})
    p = fetch(app, 1, 2000, 20000, [web.url("/busy")] + [web.url(f"/{i}") for i in range(5)])
    check(p, [line(b"busy", 503)] + [line(b"x")] * 5, 0)
    expect_equal(web.most, 1, "with LIMIT 1, the connections open at the same time")
    first, second = web.times("end", "/busy")[0], web.times("start", "/0")[0]
    expect(second - first < 0.08, f"with LIMIT 1, the next URL started {second - first:.2f} seconds after another began to wait for its second attempt")


def stopped(app, stop, total):
    web = Web()
    web.pages = {"/ok": page(web, b"x"), "/slow": page(web, b"y", delay=8), "/busy": page(web, b"b", 503)}
    urls = ["/ok", "/slow", "/ok", "/slow"] + ["/slow"] * 20
    app.write("urls", "".join(web.url(u) + "\n" for u in urls))
    p = app.start(4, 20000, total, "urls")
    begun = time.monotonic()
    if stop:
        p.until(lambda: p.out.count(b"\n") >= 1, 3, "the first line should come early")
        time.sleep(0.5)
        begun = time.monotonic()
        p.signal(signal.SIGTERM)
    p.wait(total / 1000 + 3)
    took = p.ended - begun - (0 if stop else total / 1000)
    check(p, [line(b"x"), "canceled", line(b"x")] + ["canceled"] * 21, 3)
    expect(took < 0.6, f"the program ended {took:.2f} seconds after it should stop")
    expect(took > -0.1, f"the program ended {-took:.2f} seconds before TOTAL_MS had passed")


def test_total_time(app):
    stopped(app, False, 1000)


def test_sigterm(app):
    stopped(app, True, 60000)


def test_large_body(app):
    web = Web()
    block = hashlib.sha256(b"block").digest() * 2048  # 64 KB
    n = 4800  # 300 MB

    def large(length):
        def send(c, _):
            c.sendall(head(200, n * len(block) if length else None).encode())
            for _ in range(n):
                c.sendall(block)

        return send

    web.pages = {"/a": large(True), "/b": large(False)}
    p = fetch(app, 2, 60000, 60000, [web.url("/a"), web.url("/b")], seconds=60)
    want = f"200 {n * len(block)} {sum(block) * n % 2**32}"
    check(p, [want, want], 0)
    expect(p.peak < 100 * MB, f"with two bodies of 300 MB, the program uses {p.peak // MB} MB")


def test_many(app):
    web = Web()
    web.pages = {f"/{i}": page(web, str(i).encode(), (200, 201, 404, 500, 299)[i % 5], delay=0.05) for i in range(3000)}
    p = fetch(app, 200, 10000, 60000, [web.url(f"/{i}") for i in range(3000)], seconds=60)
    check(p, [line(str(i).encode(), (200, 201, 404, 500, 299)[i % 5]) for i in range(3000)], 0)
    expect(web.most <= 200, f"with LIMIT 200, {web.most} connections were open at the same time")
