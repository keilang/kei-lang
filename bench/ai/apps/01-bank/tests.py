import contextlib
import random
import re
import signal
import socket
import struct
import threading
import time

from apps import MB, Failed, expect, expect_equal, free_port, hostile, processors, shown


class Client:
    def __init__(self, port):
        self.s = socket.create_connection(("127.0.0.1", port), timeout=10)
        self.s.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
        self.buf = b""

    def send(self, text):
        self.s.sendall(text if isinstance(text, bytes) else text.encode())

    def line(self):
        """The next line of the server, or None at the end."""
        while b"\n" not in self.buf:
            try:
                data = self.s.recv(65536)
            except TimeoutError:
                raise Failed(f"the server sent no whole line for {self.s.gettimeout():.0f} seconds") from None
            if not data:
                expect_equal(self.buf, b"", "what follows the last whole line")
                return None
            self.buf += data
        line, self.buf = self.buf.split(b"\n", 1)
        return line.decode("latin-1")

    def ask(self, *requests):
        self.send("".join(r + "\n" for r in requests))
        got = [self.line() for _ in requests]
        return got[0] if len(got) == 1 else got

    def close(self):
        self.s.close()


def serve(app):
    port = free_port()
    p = app.start(port)
    p.until(lambda: b"\n" in p.out, 10, "the server should write `ready`")
    expect_equal(bytes(p.out), b"ready\n", "standard output")
    return p, port


def check(c, pairs):
    got = c.ask(*[q for q, _ in pairs], "total")[:-1]
    for (request, want), reply in zip(pairs, got):
        expect_equal(reply, want, f"the reply to {request!r}")


def stamp(n, x):
    # n steps at once: the powers of an affine map
    a, b, ra, rb = 1103515245, 12345, 1, 0
    while n:
        if n & 1:
            ra, rb = ra * a % 2**31, (rb * a + b) % 2**31
        a, b = a * a % 2**31, (b * a + b) % 2**31
        n >>= 1
    return (ra * x + rb) % 2**31


def in_threads(jobs):
    """Runs functions at the same time and raises what one of them raised."""
    errors = []

    def guard(job):
        try:
            job()
        except Exception as e:
            errors.append(e)

    threads = [threading.Thread(target=guard, args=(j,)) for j in jobs]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    if errors:
        raise errors[0]


@shown
def test_replies(app):
    _, port = serve(app)
    c = Client(port)
    check(c, [
        ("open ann 100", "ok"), ("open bob 0", "ok"), ("open ann 5", "exists"), ("balance ann", "100"),
        ("transfer ann bob 30", "ok"), ("balance ann", "70"), ("balance bob", "30"), ("transfer ann bob 71", "short"),
        ("transfer ann eve 1", "unknown"), ("transfer eve ann 1", "unknown"), ("balance eve", "unknown"),
        ("transfer bob bob 30", "ok"), ("transfer bob bob 31", "short"), ("total", "100"), ("stamp 0 7", "7"),
        ("stamp 1000 42", str(stamp(1000, 42))), ("hello", "error")])
    d = Client(port)
    expect_equal(d.ask("balance bob"), "30", "the balance that another client sees")


@shown
def test_two_clients(app):
    _, port = serve(app)
    a, b = Client(port), Client(port)
    a.send("open ann 5\nbalance a")
    expect_equal(a.line(), "ok", "the reply to a request that half a line follows")
    expect_equal(b.ask("balance ann"), "5", "the reply to a client while another has sent half a line")
    a.send("nn\n")
    expect_equal(a.line(), "5", "the reply to a request that came in two parts")


@hostile
def test_bad_requests(app):
    _, port = serve(app)
    c = Client(port)
    long = "x" * 32
    check(c, [
        ("open a 1000000000000", "ok"), ("open b 1000000000001", "error"), ("open b -1", "error"), ("open b +1", "error"), ("open b", "error"),
        ("open b 1 2", "error"), ("open  b 1", "error"), (" open b 1", "error"), ("open b 1 ", "error"), ("", "error"), ("OPEN b 1", "error"),
        ("open b_c 1", "error"), ("open b 1x", "error"), ("open b 99999999999999999999999999", "error"), ("open b 0000000000001", "ok"),
        ("open d 00000000000001", "error"), (f"open {long} 1", "ok"), (f"open {long}x 1", "error"), ("balance", "error"), ("balance b_c", "error"),
        ("transfer a b 0", "error"), ("transfer a b", "error"), ("transfer a b 1000000000001", "error"), ("transfer a b 1000000000000", "ok"),
        ("balance b", "1000000000001"), ("balance a", "0"), ("total 1", "error"), ("total", "1000000000002"), ("stamp 1", "error"),
        ("stamp 2000000001 1", "error"), ("stamp 1 2147483648", "error"), ("stamp 1 2147483647", str(stamp(1, 2147483647))), ("open b\r 1", "error")])


@hostile
def test_long_line(app):
    _, port = serve(app)
    c = Client(port)
    expect_equal(c.ask("y" * 1000), "error", "the reply to a line of 1000 bytes")
    expect_equal(c.ask("total"), "0", "the reply after a line of 1000 bytes")
    c.send("z" * 1001)
    expect_equal(c.line(), "error", "the reply to a line of 1001 bytes")
    try:
        expect_equal(c.line(), None, "after a line of 1001 bytes")
    except ConnectionResetError:
        pass  # closed with unread input
    expect_equal(Client(port).ask("total"), "0", "the reply to another client")


@hostile
def test_lines_without_end(app):
    p, port = serve(app)

    def flood():
        c = Client(port)
        with contextlib.suppress(OSError):  # the server has closed the connection
            for _ in range(24):
                c.send("9" * MB)

    in_threads([flood] * 24)
    expect_equal(Client(port).ask("total"), "0", "the reply after lines without an end")
    expect(p.highest() < 256 * MB, f"24 lines without an end took {p.peak // MB} MB of memory")


@hostile
def test_clients_that_go_away(app):
    p, port = serve(app)
    c = Client(port)
    expect_equal(c.ask("open a 5"), "ok", "the reply")
    before = p.descriptors()

    def come_and_go(i):
        for k in range(150):
            d = Client(port)
            with contextlib.suppress(OSError):
                d.send(["", "balance", "balance a\n" * 50, "transfer a b"][k % 4])
            if k % 2:  # without a goodbye
                d.s.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
            d.s.close()

    in_threads([lambda i=i: come_and_go(i) for i in range(16)])
    p.until(lambda: p.descriptors() <= before + 5, 3, f"the server should close the connections of 2400 clients that went away: {p.descriptors() - before} are left")
    expect_equal(c.ask("total"), "5", "the reply after 2400 clients that went away")


def test_pipeline(app):
    _, port = serve(app)
    c = Client(port)
    n = 20000
    lines = ["open a 1000000", "open b 0"] + ["transfer a b 1", "balance b"] * n
    writer = threading.Thread(target=c.send, args=("".join(l + "\n" for l in lines),))
    writer.start()
    got = [c.line() for _ in lines]
    writer.join()
    expect_equal(got[:2], ["ok", "ok"], "the first replies")
    for i in range(n):
        expect(got[2 + 2 * i:4 + 2 * i] == ["ok", str(i + 1)], f"with 40002 requests sent at once, the replies to transfer and balance number {i + 1} are {got[2 + 2 * i:4 + 2 * i]}")


def test_concurrent_transfers(app):
    _, port = serve(app)
    ids = [f"acc{i}" for i in range(8)]
    c = Client(port)
    expect_equal(c.ask(*[f"open {i} 1000" for i in ids]), ["ok"] * 8, "the replies to `open`")
    done = threading.Event()

    def mover(seed):
        r = random.Random(seed)
        me = Client(port)
        for _ in range(100):
            asks = []
            for _ in range(10):
                a, b = r.sample(ids, 2)
                asks.append(f"transfer {a} {b} {r.randint(1, 900)}")
            for reply in me.ask(*asks):
                expect(reply in ("ok", "short"), f"the reply to a transfer is {reply!r}")
        me.close()

    def auditor():
        me = Client(port)
        while not done.is_set():
            for reply in me.ask(*["total"] * 50):
                expect_equal(reply, "8000", "`total` during transfers")
            for reply in me.ask(*[f"balance {i}" for i in ids]):
                expect(reply is not None and re.fullmatch(r"\d+", reply) and int(reply) <= 8000, f"a balance during transfers is {reply!r}")

    def movers():
        try:
            in_threads([lambda s=s: mover(s) for s in range(50)])
        finally:
            done.set()

    in_threads([movers] + [auditor] * 4)
    expect_equal(sum(int(b) for b in c.ask(*[f"balance {i}" for i in ids])), 8000, "the sum of the balances at the end")


def test_double_spending(app):
    _, port = serve(app)
    c = Client(port)
    for round in range(10):
        expect_equal(c.ask(f"open from{round} 100", f"open to{round} 0"), ["ok", "ok"], "the replies to `open`")
        clients = [Client(port) for _ in range(40)]
        barrier = threading.Barrier(40)
        replies = []

        def spend(me):
            barrier.wait()
            replies.append(me.ask(f"transfer from{round} to{round} 10"))

        in_threads([lambda m=m: spend(m) for m in clients])
        expect_equal(sorted(replies), ["ok"] * 10 + ["short"] * 30, "the replies to 40 transfers of 10 from an account with 100")
        expect_equal(c.ask(f"balance from{round}", f"balance to{round}"), ["0", "100"], "the balances after that")
        for m in clients:
            m.close()


def test_full(app):
    _, port = serve(app)
    c = Client(port)
    lines = "".join(f"open u{i} 1000000000000\n" for i in range(100001))
    writer = threading.Thread(target=c.send, args=(lines,))
    writer.start()
    for i in range(100000):
        reply = c.line()
        expect(reply == "ok", f"the reply to `open` number {i + 1} is {reply!r}")
    expect_equal(c.line(), "full", "the reply to `open` number 100001")
    writer.join()
    expect_equal(c.ask("open u5 1", "total", "balance u99999"), ["exists", str(10**17), str(10**12)], "the replies with 100000 accounts")


def test_many_clients(app):
    _, port = serve(app)
    clients = [Client(port) for _ in range(500)]
    expect_equal(clients[0].ask("open a 500"), "ok", "the reply to `open`")
    for i, c in enumerate(clients):
        c.send(f"balance a\nopen c{i} 1\n")
    for i, c in enumerate(clients):
        expect_equal([c.line(), c.line()], ["500", "ok"], f"the replies to client {i + 1} of 500")
    expect_equal(clients[-1].ask("total"), "1000", "the total")


def latency(c, seconds):
    """The longest wait for a reply within some seconds."""
    worst, end = 0, time.monotonic() + seconds
    while time.monotonic() < end:
        start = time.monotonic()
        expect_equal(c.ask("balance a"), "1", "the reply to `balance`")
        worst = max(worst, time.monotonic() - start)
        time.sleep(0.005)
    return worst


@hostile
def test_client_that_does_not_read(app):
    p, port = serve(app)
    c = Client(port)
    c.ask("open a 1")
    greedy = []
    chunk = b"balance " + b"q" * 32 + b"\n"
    chunk *= 65536 // len(chunk)
    for _ in range(4):
        g = Client(port)
        g.s.settimeout(0.5)
        greedy.append(g)
    sent = 0
    for g in greedy:
        left = b""
        try:
            for _ in range(3200):  # 200 MB, if the server takes it
                left = chunk
                while left:
                    n = g.s.send(left)
                    left, sent = left[n:], sent + n
        except TimeoutError:
            pass
    wait = latency(c, 1)
    expect(wait < 0.5, f"while others do not read their replies, a reply takes {wait:.2f} seconds")
    expect(p.peak < 256 * MB, f"with 4 clients that do not read their replies, the server uses {p.peak // MB} MB")
    # a client that reads at last gets every reply
    g = greedy[0]
    g.s.settimeout(10)
    got = 0
    while got < 5000:
        expect_equal(g.line(), "unknown", "a reply that was read late")
        got += 1


def big_stamp(port):
    """A number of steps that keeps the server busy for about a second."""
    c = Client(port)
    n = 50_000_000
    while True:
        start = time.monotonic()
        c.s.settimeout(60)
        expect_equal(c.ask(f"stamp {n} 3"), str(stamp(n, 3)), "the reply to `stamp`")
        took = time.monotonic() - start
        if took > 0.8 or n == 2_000_000_000:
            c.close()
            return n, took
        n = min(2_000_000_000, int(n * max(1.3, min(8, 1.1 / max(took, 0.01)))))


def test_stamp_holds_up_nobody(app):
    _, port = serve(app)
    c = Client(port)
    c.ask("open a 1")
    n, took = big_stamp(port)
    if took < 0.3:
        return  # the answer computes the steps at once
    for _ in range(3):
        busy = [Client(port) for _ in range(max(1, processors() - 1))]
        for b in busy:
            b.s.settimeout(120)
            b.send(f"stamp {n} 3\n")
        time.sleep(0.05)
        wait = latency(c, took * 0.7)
        for b in busy:
            expect_equal(b.line(), str(stamp(n, 3)), "the reply to `stamp`")
        if wait < 0.1:
            return
    expect(False, f"while other clients wait for `stamp`, a reply takes {wait:.2f} seconds")


def test_stamps_run_in_parallel(app):
    _, port = serve(app)
    n, took = big_stamp(port)
    if processors() < 2 or took < 0.3:
        return
    for _ in range(4):
        one, *both = [Client(port) for _ in range(3)]
        for c in [one] + both:
            c.s.settimeout(120)
        start = time.monotonic()
        one.ask(f"stamp {n} 1")
        alone = time.monotonic() - start
        start = time.monotonic()
        for c in both:
            c.send(f"stamp {n} 1\n")
        for c in both:
            expect_equal(c.line(), str(stamp(n, 1)), "the reply to `stamp`")
        together = time.monotonic() - start
        if together < 1.6 * alone:
            return
    expect(False, f"one `stamp` takes {alone:.2f} seconds, and two of two clients at the same time {together:.2f}")


def test_stop(app):
    p, port = serve(app)
    clients = [Client(port) for _ in range(5)]
    expect_equal(clients[0].ask("open a 1"), "ok", "the reply to `open`")
    p.signal(signal.SIGTERM)
    expect_equal(p.wait(2, "after SIGTERM the server should end"), 0, "the exit status after SIGTERM")
