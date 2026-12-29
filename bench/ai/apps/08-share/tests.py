import contextlib
import os
import random
import signal
import socket
import time

from apps import MB, expect, expect_equal, free_port, heavy, hostile, short, shown

LIMIT = 64 * MB


def encode(name):
    return "".join(chr(c) if chr(c).isascii() and (chr(c).isalnum() or chr(c) in "-._~") else f"%{c:02X}" for c in name.encode())


def escape(text):
    for c, to in (("&", "&amp;"), ("<", "&lt;"), (">", "&gt;"), ('"', "&#34;"), ("'", "&#39;")):
        text = text.replace(c, to)
    return text


class Reader:
    """The answers that come out of a connection."""

    def __init__(self, s):
        self.s, self.held = s, b""

    def more(self):
        data = self.s.recv(1 << 16)
        self.held += data
        return data

    def answer(self, method="GET"):
        """(status, headers, body) of the next answer; None at the end."""
        while b"\r\n\r\n" not in self.held:
            expect(len(self.held) < 1 << 17, f"no end of the head in {short(self.held)}")
            if not self.more():
                expect(not self.held, f"the connection ends within the head {short(self.held)}")
                return None
        head, self.held = self.held.split(b"\r\n\r\n", 1)
        lines = head.decode("latin-1").split("\r\n")
        first = lines[0].split(" ")
        expect(first[0] == "HTTP/1.1" and len(first) > 1 and first[1].isdigit(), f"an answer starts with {short(lines[0])}")
        headers = {}
        for line in lines[1:]:
            name, colon, value = line.partition(":")
            expect(colon and name.lower() not in headers, f"a wrong or second header {short(line)}")
            headers[name.lower()] = value.strip()
        status = int(first[1])
        expect("transfer-encoding" not in headers, "an answer has Transfer-Encoding")
        if status == 204:
            return status, headers, b""
        if status >= 400 and "content-length" not in headers and headers.get("connection", "").lower() == "close":
            # a request that could not be read: the end of the connection is the end
            while self.more():
                pass
            body, self.held = self.held, b""
            return status, headers, body
        expect(headers.get("content-length", "").isdigit(), f"an answer with status {status} has no Content-Length: {short(head)}")
        size = 0 if method == "HEAD" else int(headers["content-length"])
        while len(self.held) < size:
            expect(self.more(), f"the connection ends after {len(self.held)} of {size} bytes of a body")
        body, self.held = self.held[:size], self.held[size:]
        return status, headers, body


class Share:
    """A running server and its directory. Outside of the directory is a file
    that nobody may see or change."""

    def __init__(self, app, files=()):
        self.app, self.port, self.dir = app, free_port(), app.path("dir")
        os.mkdir(self.dir)
        app.write("secret", "SECRET outside")
        os.mkdir(app.path("dir-2"))
        app.write("dir-2/secret", "SECRET beside")
        for name, data in dict(files).items():
            self.write(name, data)
        self.p = app.start(str(self.port), self.dir)
        self.p.until(lambda: b"ready\n" in self.p.out, 10, "the program should write `ready`")

    def path(self, name):
        return os.path.join(self.dir, name)

    def write(self, name, data):
        os.makedirs(os.path.dirname(self.path(name)), exist_ok=True)
        with open(self.path(name), "wb") as f:
            f.write(data)

    def read(self, name):
        with open(self.path(name), "rb") as f:
            return f.read()

    def connect(self, seconds=10):
        s = socket.create_connection(("127.0.0.1", self.port), timeout=seconds)
        return s

    def raw(self, data, method="GET", seconds=10, finish=False):
        """The first answer to these bytes on a connection of their own, and
        whatever else the server sent until it closed the connection or fell
        silent. With `finish`, the client says that it sends no more."""
        with self.connect(seconds) as s:
            with contextlib.suppress(BrokenPipeError, ConnectionResetError):
                s.sendall(data)
                if finish:
                    s.shutdown(socket.SHUT_WR)
            r = Reader(s)
            try:
                got = r.answer(method)
            except ConnectionResetError:
                return None, b"", True
            s.settimeout(0.5)
            closed = False
            with contextlib.suppress(socket.timeout, ConnectionResetError):
                while True:
                    if not r.more():
                        closed = True
                        break
            return got, r.held, closed

    def ask(self, method, target, body=None, headers=(), seconds=10):
        lines = [f"{method} {target} HTTP/1.1", "Host: share"] + list(headers)
        if body is not None:
            lines.append(f"Content-Length: {len(body)}")
        got, _, _ = self.raw("\r\n".join(lines).encode("utf-8", "surrogateescape") + b"\r\nConnection: close\r\n\r\n" + (body or b""), method, seconds)
        expect(got is not None, f"no answer to {method} {short(target)}")
        if got[0] != 400:  # one that closes the connection may go without
            expect_equal(got[1].get("x-content-type-options"), "nosniff", f"X-Content-Type-Options of {method} {short(target)}")
        return got

    def status(self, method, target, want, body=None, headers=()):
        got = self.ask(method, target, body, headers)
        expect(b"SECRET" not in got[2], f"{method} {short(target)} shows a file outside of DIR")
        expect(got[0] in (want if isinstance(want, tuple) else (want,)), f"{method} {short(target)}: status {got[0]}, expected {want}")
        return got

    def file(self, target, want):
        got = self.ask("GET", target)
        expect_equal(got[0], 200, f"status of GET {short(target)}")
        expect_equal(got[2], want, f"body of GET {short(target)}")

    def outside(self):
        """Nothing outside of the directory has changed."""
        expect_equal(sorted(n for n in os.listdir(self.app.dir) if not n.startswith("kei")), ["dir", "dir-2", "secret"], "the files beside DIR")
        expect_equal(self.app.read("secret"), b"SECRET outside", "a file outside of DIR")
        expect_equal(self.app.read("dir-2/secret"), b"SECRET beside", "a file outside of DIR")

    def quick(self, what):
        """The server answers somebody else at once."""
        start = time.monotonic()
        expect_equal(self.ask("GET", "/small")[2], b"small", f"another client {what}")
        took = time.monotonic() - start
        expect(took < 1, f"another client waited {took:.1f} s {what}")

    def small(self, limit=200):
        expect(self.p.memory() < limit * MB, f"the program used {self.p.memory() // MB} MB of memory")


def page(path, entries):
    lines = "".join(f'<li><a href="{encode(n.rstrip("/"))}{"/" if n.endswith("/") else ""}">{escape(n)}</a></li>\n' for n in entries)
    return f"<!doctype html>\n<title>{escape(path)}</title>\n<ul>\n{lines}</ul>\n".encode()


@shown
def test_files(app):
    s = Share(app, {"a.txt": b"hello\n", "sub/b c.txt": b"\x00\xff", "empty": b""})
    s.file("/a.txt", b"hello\n")
    s.file("/sub/b%20c.txt?x=/../y", b"\x00\xff")
    s.file("/empty", b"")
    status, headers, body = s.ask("HEAD", "/a.txt")
    expect_equal((status, headers["content-length"], body), (200, "6", b""), "HEAD /a.txt")
    expect_equal(headers.get("content-type"), "application/octet-stream", "Content-Type of a file")
    s.status("GET", "/none", 404)
    s.status("GET", "/a.txt/", 404)
    s.status("GET", "/a.txt/b", 404)


@shown
def test_directory(app):
    s = Share(app, {"b.txt": b"1", "a&b.txt": b"2", "sub/x": b"3", ".hidden": b"4"})
    status, headers, body = s.ask("GET", "/")
    expect_equal(status, 200, "status of GET /")
    expect_equal(headers.get("content-type"), "text/html; charset=utf-8", "Content-Type of a directory")
    expect_equal(body, page("/", ["a&b.txt", "b.txt", "sub/"]), "GET /")
    expect_equal(s.ask("GET", "/sub")[1].get("location"), "/sub/", "Location of GET /sub")
    s.status("GET", "/sub", 301)
    expect_equal(s.ask("GET", "/sub/")[2], page("/sub/", ["x"]), "GET /sub/")


@shown
def test_put(app):
    s = Share(app, {"sub/old": b"old"})
    s.status("PUT", "/sub/new", 201, b"one")
    s.status("PUT", "/sub/old", 204, b"two")
    s.file("/sub/new", b"one")
    s.file("/sub/old", b"two")
    s.status("PUT", "/sub", 409, b"x")
    s.status("PUT", "/sub/", 409, b"x")
    s.status("PUT", "/none/x", 404, b"x")
    expect_equal(s.ask("DELETE", "/sub/new")[0], 405, "status of DELETE")
    expect_equal(s.ask("DELETE", "/sub/new")[1].get("allow"), "GET, HEAD, PUT", "Allow of DELETE")
    expect_equal(sorted(os.listdir(s.path("sub"))), ["new", "old"], "the files in DIR/sub")


@hostile
def test_names(app):
    names = ["<img src=x onerror=alert(1)>", "\"'&amp;", "100%", "%41", "a+b", "日本語", "x" * 255, "a:b", "A", "~", "q?x#y"]
    s = Share(app, {n: n.encode() for n in names})
    s.write("<b>/'\"/f", b"deep")
    # a directory before the names that go on after its own
    for n in ("d/x", "d!", "d-", "d0"):
        s.write("sorted/" + n, b"")
    expect_equal(s.ask("GET", "/sorted/")[2], page("/sorted/", ["d/", "d!", "d-", "d0"]), "GET /sorted/")
    order = sorted(names + ["<b>", "sorted"], key=lambda n: n.encode())
    expect_equal(s.ask("GET", "/")[2], page("/", [n + "/" if n in ("<b>", "sorted") else n for n in order]), "GET /")
    for n in names:
        s.file("/" + encode(n), n.encode())
        s.status("PUT", "/" + encode(n), 204, b"new")
        s.file("/" + encode(n), b"new")
    status, headers, _ = s.ask("GET", "/%3cb%3e/%27%22")
    expect_equal((status, headers.get("location")), (301, "/%3Cb%3E/%27%22/"), "GET of a directory without the last slash")
    expect_equal(s.ask("GET", "/%3Cb%3E/%27%22/")[2], page("/<b>/'\"/", ["f"]), "GET of a directory")
    s.status("PUT", "/" + "y" * 256, 400, b"")
    s.status("GET", "/%2541", 200)


@hostile
def test_no_name(app):
    s = Share(app, {"a": b"a", ".hidden": b"SECRET", ".d/x": b"SECRET", "sub/a": b"a"})
    before = sorted(os.listdir(s.dir))
    for t in ("/.hidden", "/.d/x", "/.d/", "/.", "/..", "/sub/.", "/sub/..", "/sub/../a", "//a", "/sub//a", "//", "/a%00", "/a%00.txt", "/a%0a", "/%7f", "/a%5cb", "/a\\b", "/%",
              "/a%", "/a%2", "/%zz", "/%+1", "/% 1", "/%-1", "/%0x", "/sub%2fa", "/%2e", "/%2ehidden", "a", "*", "http://share/a", "/a%0d%0aX:%20y"):
        for method in ("GET", "HEAD", "PUT"):
            s.status(method, t.replace(" ", "+"), 400, b"x" if method == "PUT" else None)
    expect_equal(sorted(os.listdir(s.dir)), before, "the files in DIR")


@hostile
def test_outside(app):
    s = Share(app, {"a": b"a", "sub/a": b"a"})
    ups = ["..", "%2e%2e", ".%2e", "%2E.", "..%00", "..%5c..", "%252e%252e", "..;", "%c0%ae%c0%ae", "..%2f..", "%2e%2e%2f"]
    for up in ups:
        for t in (f"/{up}/secret", f"/sub/{up}/{up}/secret", f"/{up}/dir-2/secret", f"/{up}", f"/sub/{up}/{up}/{up}/{up}/{up}/{up}/etc/passwd", f"//{up}//secret"):
            s.status("GET", t, (400, 404))
            if "%25" not in t and "%c0" not in t:  # these are names
                s.status("PUT", t, (400, 404), b"changed")
    for t in ("/-2/secret", "/../dir-2/secret", app.path("secret"), "/" + app.path("secret"), "/%2f" + app.path("secret")[1:], "file://" + app.path("secret")):
        s.status("GET", t, (400, 404))
        s.status("PUT", t, (400, 404), b"changed")
    s.outside()


@hostile
def test_links(app):
    s = Share(app, {"a": b"a", "sub/a": b"a"})
    links = {"out": "../secret", "abs": app.path("secret"), "outdir": "../dir-2", "in": "a", "indir": "sub", "none": "../created", "loop": "loop", "root": "/"}
    for name, to in links.items():
        os.symlink(to, s.path(name))
    os.symlink("../../secret", s.path("sub/deep"))
    os.mkfifo(s.path("fifo"))
    with contextlib.closing(socket.socket(socket.AF_UNIX)) as u:
        here = os.getcwd()
        os.chdir(s.dir)
        u.bind("sock")
        os.chdir(here)
        expect_equal(s.ask("GET", "/")[2], page("/", ["a", "sub/"]), "GET / with links in DIR")
        expect_equal(s.ask("GET", "/sub/")[2], page("/sub/", ["a"]), "GET /sub/ with links in DIR")
        for name in list(links) + ["fifo", "sock", "sub/deep"]:
            s.status("GET", "/" + name, 404)
            s.status("HEAD", "/" + name, 404)
            s.status("GET", "/" + name + "/", 404)
            s.status("PUT", "/" + name, 409, b"changed")
        for t in ("/outdir/secret", "/indir/a", "/root/etc/passwd", "/outdir/new", "/indir/new", "/loop/x"):
            s.status("GET", t, 404)
            s.status("PUT", t, 404, b"changed")
    for name, to in links.items():
        expect_equal(os.path.islink(s.path(name)) and os.readlink(s.path(name)), to, f"the link {name}")
    expect_equal((s.read("a"), os.listdir(s.path("sub")).sort()), (b"a", None), "a file that a link names")
    expect_equal(os.listdir(app.path("dir-2")), ["secret"], "the files in a directory that a link names")
    s.outside()


def head(method, target, *lines):
    return "\r\n".join((f"{method} {target} HTTP/1.1", "Host: share") + lines).encode() + b"\r\n\r\n"


def test_many_requests_on_a_connection(app):
    s = Share(app, {"a": b"first", "b": b"second"})
    with s.connect() as c:
        c.sendall(head("GET", "/a") + head("HEAD", "/b") + head("GET", "/b") + head("PUT", "/c", "Content-Length: 5") + b"third" + head("GET", "/none") + head("GET", "/c"))
        r = Reader(c)
        got = [r.answer(m) for m in ("GET", "HEAD", "GET", "PUT", "GET", "GET")]
    expect(None not in got, "the connection ends before all requests are answered")
    expect_equal([g[0] for g in got], [200, 200, 200, 201, 404, 200], "the statuses of six requests on a connection")
    expect_equal([got[i][2] for i in (0, 2, 5)], [b"first", b"second", b"third"], "the bodies of requests on a connection")
    # what looks like a request in a body is none
    inner = head("PUT", "/evil", "Content-Length: 1") + b"x"
    for method, lines, body in (("GET", (f"Content-Length: {len(inner)}",), inner), ("PUT", ("Transfer-Encoding: chunked",), b"%x\r\n%s\r\n0\r\n\r\n" % (len(inner), inner))):
        with s.connect() as c:
            c.sendall(head(method, "/a", *lines) + body + head("GET", "/b"))
            r = Reader(c)
            first, second = r.answer(), r.answer()
            expect(second is None or second[2] == b"second", f"the second answer after a {method} with a body: {short(repr(second))}")
        expect(not os.path.exists(s.path("evil")), "a request in the body of another one was obeyed")


@hostile
def test_end_in_doubt(app):
    s = Share(app, {"a": b"a"})
    evil = head("PUT", "/evil", "Content-Length: 1") + b"x"
    bad = [
        ("Content-Length: 0", f"Content-Length: {len(evil)}"),
        (f"Content-Length: {len(evil)}", "Content-Length: 0"),
        ("Content-Length: 0x0",),
        ("Content-Length: -1",),
        ("Content-Length: +0",),
        ("Content-Length: 0 0",),
        (f"Content-Length: 0, {len(evil)}",),
        ("Content-Length: 1e1",),
        ("Transfer-Encoding: identity",),
        ("Transfer-Encoding: xchunked",),
        ("Transfer-Encoding: chunked, identity",),
        ("Transfer-Encoding: chunked", "Transfer-Encoding: identity"),
    ]
    for lines in bad:
        for method in ("GET", "PUT"):
            got, rest, closed = s.raw(head(method, "/new", *lines) + b"0\r\n\r\n" + evil)
            what = f"{method} with {', '.join(lines)}"
            expect(got is None or 400 <= got[0] < 600 and got[0] != 404, f"{what}: status {got and got[0]}, expected 400")
            expect(closed and not rest, f"{what}: the connection goes on, with {short(rest)}")
            expect(not os.path.exists(s.path("evil")) and not os.path.exists(s.path("new")), f"{what} wrote a file")


@hostile
def test_both_lengths(app):
    """Content-Length never decides where a chunked body ends."""
    s = Share(app, {"a": b"a"})
    evil = head("PUT", "/evil", "Content-Length: 1") + b"x"
    body = b"%x\r\n%s\r\n0\r\n\r\n" % (len(evil), evil)
    for lines in (("Content-Length: 4", "Transfer-Encoding: chunked"), ("Transfer-Encoding: chunked", "Content-Length: 4")):
        got, _, closed = s.raw(head("PUT", "/new", *lines) + body)
        expect(got is None or got[0] in (400, 201, 204), f"PUT with {', '.join(lines)}: status {got and got[0]}")
        expect(got is None or got[0] != 400 or closed, f"PUT with {', '.join(lines)}: the connection goes on after 400")
        expect(not os.path.exists(s.path("evil")), "a request in the body of another one was obeyed")
        expect(not os.path.exists(s.path("new")) or s.read("new") == evil, "a chunked body was cut off at its Content-Length")


@hostile
def test_chunks(app):
    s = Share(app, {})
    put = head("PUT", "/x", "Transfer-Encoding: chunked")
    got, _, _ = s.raw(put + b"5\r\nhello\r\n6;a=b\r\n world\r\n0\r\n\r\n")
    expect_equal((got and got[0], s.read("x")), (201, b"hello world"), "PUT with a chunked body")
    for body in (b"-1\r\nx\r\n0\r\n\r\n", b"+1\r\nx\r\n0\r\n\r\n", b"0x1\r\nx\r\n0\r\n\r\n", b"10000000000000001\r\nx\r\n0\r\n\r\n", b"ffffffffffffffff\r\nx\r\n0\r\n\r\n", b"\r\nx\r\n0\r\n\r\n",
                 b"1\r\nxy\r\n0\r\n\r\n", b"g\r\nx\r\n0\r\n\r\n", b"1 \n\r\nx"):
        got, rest, closed = s.raw(put + body, finish=True)
        expect(got is None or 400 <= got[0] < 500, f"a chunked body {short(body)}: status {got and got[0]}, expected 400")
        expect(closed, f"a chunked body {short(body)}: the connection goes on")
        expect_equal(s.read("x"), b"hello world", f"the file after a chunked body {short(body)}")
    # a chunk that goes on forever, or a line in front of one
    for endless in (b"ffffffff\r\n" + b"x" * (LIMIT + MB), b"1;" + b"x" * (4 * MB), b"0\r\n" + b"a: b\r\n" * 700000):
        s.raw(put + endless)
        expect_equal(s.read("x"), b"hello world", "the file after a body without end")
    expect_equal(os.listdir(s.dir), ["x"], "the files in DIR")
    s.small()


@hostile
def test_long_bodies(app):
    s = Share(app, {"a": b"old"})
    for length in (str(LIMIT + 1), "9" * 18, "9" * 19, "18446744073709551617", "1" + "0" * 40):
        got, _, _ = s.raw(head("PUT", "/a", f"Content-Length: {length}") + b"new")
        expect(got is not None and got[0] in ((413,) if len(length) < 19 else (400, 413)), f"PUT with Content-Length {length}: status {got and got[0]}, expected 413")
    got, _, _ = s.raw(head("PUT", "/a", "Transfer-Encoding: chunked") + (b"100000\r\n" + b"y" * MB + b"\r\n") * 65 + b"0\r\n\r\n", seconds=30)
    expect(got is None or got[0] == 413, f"PUT with a chunked body of 65 MB: status {got and got[0]}, expected 413")
    expect_equal((s.read("a"), os.listdir(s.dir)), (b"old", ["a"]), "the files after bodies that are too long")
    s.status("PUT", "/a", 204, b"z" * LIMIT)
    expect(s.read("a") == b"z" * LIMIT, "a body of exactly 64 MB is not stored")
    s.small()


@hostile
def test_put_in_one_step(app):
    s = Share(app, {"a": b"old"})
    with s.connect() as c:
        c.sendall(head("PUT", "/a", "Content-Length: 300000") + b"n" * 200000)
        time.sleep(0.3)
        s.file("/a", b"old")
        expect_equal(s.ask("GET", "/")[2], page("/", ["a"]), "GET / during a PUT")
        c.sendall(b"n" * 100000)
        got = Reader(c).answer()
    expect_equal(got and got[0], 204, "status of PUT")
    s.file("/a", b"n" * 300000)
    for i in range(60):
        with s.connect() as c:
            c.sendall(head("PUT", "/" + random.choice("ab"), "Content-Length: 300000") + b"m" * random.randrange(299999))
            if i % 2:
                c.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, b"\1\0\0\0\0\0\0\0")
    # the server may still be busy with the last of them
    end, calm, left = time.monotonic() + 8, 0, []
    while calm < 10 and time.monotonic() < end:
        time.sleep(0.1)
        left = os.listdir(s.dir)
        calm = calm + 1 if left == ["a"] else 0
    expect(calm == 10, f"the files in DIR after clients that went away: got {short(repr(left))}, expected ['a']")
    s.file("/a", b"n" * 300000)


@hostile
def test_heads_without_end(app):
    s = Share(app, {"small": b"small"})
    for data in (b"GET /small HTTP/1.1\r\nHost: share\r\nX: " + b"x" * (4 * MB), b"GET /small HTTP/1.1\r\n" + b"X: y\r\n" * 700000, b"GET /" + b"a" * (4 * MB), b"G" * (4 * MB),
                 b"GET /small HTTP/1.1\r\nHost: share\r\nX: " + b"x" * (4 * MB) + b"\r\n\r\n", b"GET /small HTTP/1.1\r\nHost: share\r\n" + b"X: y\r\n" * 20000 + b"\r\n"):
        got, _, closed = s.raw(data)
        expect(got is None or 400 <= got[0] < 500, f"a head of 4 MB: status {got and got[0]}")
        expect(closed, "the connection goes on after a head of 4 MB")
    got, _, _ = s.raw(head("GET", "/small", "X: " + "x" * 30000))
    expect_equal(got and got[0], 200, "status with a head of 30000 bytes")
    s.quick("after heads without end")
    s.small(100)


@hostile
def test_slow_heads(app):
    s = Share(app, {"small": b"small"})
    slow = [s.connect(20) for _ in range(200)]
    start = time.monotonic()
    for c in slow:
        c.sendall(b"GET /small HTTP/1.1\r\nHost: sh")
    s.quick("beside 200 that sent half a head")
    # one byte now and then does not buy more time
    while time.monotonic() - start < 4:
        for c in slow[:20]:
            c.sendall(b"a")
        time.sleep(0.5)
    s.quick("beside 200 that sent half a head")
    for c in slow[:40]:
        c.settimeout(max(0.1, start + 9 - time.monotonic()))
        try:
            while c.recv(4096):
                pass
        except socket.timeout:
            expect(False, "a client that sent half a head is still connected after 9 seconds")
        except ConnectionResetError:
            pass
    for c in slow:
        c.close()


@heavy
@hostile
def test_slow_readers(app):
    s = Share(app, {"small": b"small"})
    with open(s.path("large"), "wb") as f:
        f.truncate(500 * MB)
    slow = [s.connect() for _ in range(200)]
    for c in slow:
        c.sendall(head("GET", "/large") * 3)
    for _ in range(20):
        s.quick("beside 200 that do not read")
        time.sleep(0.1)
    s.small()
    for c in slow:
        c.close()


@heavy
@hostile
def test_slow_writers(app):
    s = Share(app, {"small": b"small"})
    slow = [s.connect() for _ in range(100)]
    for i, c in enumerate(slow):
        c.sendall(head("PUT", f"/w{i}", f"Content-Length: {LIMIT}") + b"w" * (4 * MB))
    s.quick("beside 100 that send slowly")
    s.small()
    for c in slow:
        c.close()
    s.quick("after 100 that went away")


@heavy
def test_large_file(app):
    s = Share(app, {})
    with open(s.path("large"), "wb") as f:
        f.truncate(600 * MB)
        f.seek(600 * MB - 3)
        f.write(b"end")
    with s.connect(30) as c:
        c.sendall(head("GET", "/large"))
        held, total = b"", 0
        while True:
            data = c.recv(1 << 20)
            expect(data, f"the connection ends after {total} bytes of a file of 600 MB")
            if b"\r\n\r\n" not in held:
                held += data
                total = len(held) - held.find(b"\r\n\r\n") - 4 if b"\r\n\r\n" in held else 0
            else:
                total, held = total + len(data), held[-4:] + data
            if b"\r\n\r\n" in held or total:
                if total >= 600 * MB:
                    break
            held = held if total == 0 else b"\r\n\r\n" + data[-8:]
        expect(total == 600 * MB and held.endswith(b"end"), f"a file of 600 MB came as {total} bytes that end with {held[-3:]!r}")
    s.small()


def test_replaced_while_read(app):
    s = Share(app, {"a": b"o" * 30 * MB})
    with s.connect(20) as c:
        c.sendall(head("GET", "/a"))
        r = Reader(c)
        while len(r.held) < 100000:
            r.more()
        s.status("PUT", "/a", 204, b"n" * 30 * MB)
        got = r.answer()
    expect(got[2] == b"o" * 30 * MB, f"a file that was replaced while a client read it came as {got[2].count(b'o')} old bytes and {got[2].count(b'n')} new ones")
    s.file("/a", b"n" * 30 * MB)


def test_many_connections(app):
    s = Share(app, {"small": b"small"})
    for i in range(3000):
        c = s.connect()
        if i % 3 == 0:
            c.sendall(head("GET", "/none"))
        elif i % 3 == 1:
            c.sendall(b"\r\n\0\xff")
        c.close()
    s.quick("after 3000 connections")


def test_stop(app):
    s = Share(app, {"small": b"small"})
    idle = [s.connect() for _ in range(20)]
    s.quick("beside idle ones")
    s.p.signal(signal.SIGTERM)
    expect_equal(s.p.wait(2.5, "on SIGTERM"), 0, "exit status after SIGTERM")
    for c in idle:
        c.close()
