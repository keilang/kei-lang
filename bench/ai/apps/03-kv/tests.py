import contextlib
import os
import random
import struct
import threading
import time
import zlib

from apps import MB, expect, expect_equal, heavy, hostile, short, shown

MAGIC = b"KVLOG001"


def record(key, value=None):
    rest = struct.pack("<BHI", 2 if value is None else 1, len(key), len(value or b"")) + key + (value or b"")
    return struct.pack("<I", zlib.crc32(rest)) + rest


def parse(data):
    """The records of a file that must be whole."""
    expect(data[:8] == MAGIC, f"FILE starts with {data[:8]!r}")
    at, out = 8, []
    while at < len(data):
        expect(at + 11 <= len(data), f"FILE ends within a record at byte {at}")
        crc, kind, k, v = struct.unpack_from("<IBHI", data, at)
        end = at + 11 + k + v
        expect(end <= len(data), f"FILE ends within a record at byte {at}")
        expect(crc == zlib.crc32(data[at + 4:end]), f"the CRC of the record at byte {at} is wrong")
        expect(kind in (1, 2), f"the kind of the record at byte {at} is {kind}")
        out.append((data[at + 11:at + 11 + k], data[at + 11 + k:end] if kind == 1 else None))
        at = end
    return out


def state(records):
    have = {}
    for k, v in records:
        if v is None:
            have.pop(k, None)
        else:
            have[k] = v
    return have


def put(key, value):
    return b"put %s %d\n%s\n" % (key, len(value), value)


def value(v):
    return b"value %d\n%s\n" % (len(v), v)


class Store:
    """A running program, asked one command after the other."""

    def __init__(self, app, name="db"):
        self.p = app.start(name, stdin=True)
        self.seen = 0

    def ask(self, command, want, seconds=10):
        self.p.send(command)
        self.reply(want, seconds, command)

    def reply(self, want, seconds=10, command=b""):
        need = self.seen + len(want)
        self.p.until(lambda: len(self.p.out) >= need, seconds, f"the reply to {short(command, 80)} should come")
        expect_equal(bytes(self.p.out[self.seen:need]), want, f"the reply to {short(command, 80)}")
        self.seen = need

    def end(self):
        self.p.close_stdin()
        expect_equal(self.p.wait(10, "at the end of the input the program should end"), 0, "the exit status")
        expect_equal(bytes(self.p.out[self.seen:]), b"", "what follows the last reply")


def whole(app, commands, name="db", seconds=30):
    """Sends all commands at once and returns the output."""
    s = Store(app, name)

    def write():
        with contextlib.suppress(OSError):  # the program has ended: its exit status or its output says why
            s.p.p.stdin.write(commands)
        s.p.close_stdin()

    threading.Thread(target=write, daemon=True).start()
    expect_equal(s.p.wait(seconds, "at the end of the input the program should end"), 0, "the exit status")
    return s.p


@shown
def test_commands(app):
    s = Store(app)
    s.ask(b"count\n", b"0\n")
    s.ask(put(b"b", b"two\nlines"), b"ok\n")
    s.ask(put(b"a", b""), b"ok\n")
    s.ask(b"get b\n", value(b"two\nlines"))
    s.ask(b"get a\n", b"value 0\n\n")
    s.ask(b"get c\n", b"none\n")
    s.ask(b"keys\n", b"keys 2\na\nb\n")
    s.ask(b"del b\n", b"ok\n")
    s.ask(b"del b\n", b"none\n")
    s.ask(b"what\n", b"error\n")
    expect_equal(app.read("db"), MAGIC + record(b"b", b"two\nlines") + record(b"a", b"") + record(b"b"), "FILE")
    s.ask(b"compact\n", b"ok\n")
    expect_equal(app.read("db"), MAGIC + record(b"a", b""), "FILE after `compact`")
    s.ask(put(b"z", b"1"), b"ok\n")
    s.end()
    t = Store(app)
    t.ask(b"keys\n", b"keys 2\na\nz\n")
    t.end()


@shown
def test_last_record_is_incomplete(app):
    app.write("db", MAGIC + record(b"k", b"v") + record(b"lost", b"value")[:-2])
    s = Store(app)
    s.ask(b"keys\n", b"keys 1\nk\n")
    s.ask(put(b"n", b"new"), b"ok\n")
    s.end()
    expect_equal(app.read("db"), MAGIC + record(b"k", b"v") + record(b"n", b"new"), "FILE")


def test_bad_commands(app):
    key = b"k" * 255
    commands = [
        (b"\n", b"error\n"), (b"count \n", b"error\n"), (b" count\n", b"error\n"), (b"get\n", b"error\n"), (b"get a b\n", b"error\n"), (b"get  a\n", b"error\n"),
        (b"put a\n", b"error\n"), (b"put a x\n", b"error\n"), (b"put a -1\n", b"error\n"), (b"put a 16777217\n", b"error\n"), (b"put a 99999999999999999999\n", b"error\n"),
        (b"put a\x7f 1\n", b"error\n"), (b"put " + key + b"k 1\n", b"error\n"), (put(key, b"x"), b"ok\n"), (b"get " + key + b"\n", value(b"x")), (b"get " + key + b"k\n", b"error\n"),
        (b"put a 1 2\n", b"error\n"), (put(b"!~", b"\0\xff\n\r"), b"ok\n"), (b"get !~\n", value(b"\0\xff\n\r")), (b"PUT a 1\n", b"error\n"), (b"compact x\n", b"error\n"), (b"count\n", b"2\n")]
    p = whole(app, b"".join(c for c, _ in commands))
    expect_equal(bytes(p.out), b"".join(r for _, r in commands), "the replies")


def test_every_torn_end(app):
    good = MAGIC + record(b"a", b"1") + record(b"b", b"2" * 30)
    last = record(b"c", b"tail")
    broken = bytearray(last)
    broken[-1] ^= 1
    for i, tail in enumerate([last[:n] for n in range(len(last))] + [bytes(broken)]):
        app.write(f"db{i}", good + tail)
        s = Store(app, f"db{i}")
        s.ask(b"count\n", b"2\n")
        expect_equal(app.read(f"db{i}"), good, f"FILE after opening one that ends with {tail!r}")
        s.ask(b"get b\n", value(b"2" * 30))
        s.ask(b"del a\n", b"ok\n")
        s.end()
        expect_equal(app.read(f"db{i}"), good + record(b"a"), "FILE after a `del`")


@hostile
def test_lengths_that_lie(app):
    """A last record that says it goes on for up to 4 GB."""
    good = MAGIC + record(b"a", b"1")
    for i, (key, val, tail) in enumerate([(1, 2**32 - 1, b"c"), (65535, 2**32 - 1, b""), (1, 2**31, b"c" * 100), (1, 2**31 - 1, b""), (1, 2**32 - 12, b"c" + b"x" * 1000)]):
        app.write(f"db{i}", good + struct.pack("<IBHI", 7, 1, key, val) + tail)
        s = Store(app, f"db{i}")
        s.ask(b"count\n", b"1\n")
        s.ask(b"get a\n", value(b"1"))
        expect(s.p.highest() < 100 * MB, f"a record that lies about its length took {s.p.peak // MB} MB of memory")
        s.end()
        expect_equal(app.read(f"db{i}"), good, "FILE after opening one with a last record that lies about its length")


def test_new_files(app):
    app.write("empty", b"")
    for name in ("empty", "missing"):
        s = Store(app, name)
        s.ask(b"count\n", b"0\n")
        expect_equal(app.read(name), MAGIC, f"FILE when it was {name}")
        s.end()


@hostile
def test_damage(app):
    a, b, c = record(b"a", b"1"), record(b"b", b"22"), record(b"c", b"3")

    def flipped(r, at):
        r = bytearray(r)
        r[at] ^= 1
        return bytes(r)

    def odd(kind, key, v):
        rest = struct.pack("<BHI", kind, len(key), len(v)) + key + v
        return struct.pack("<I", zlib.crc32(rest)) + rest

    files = {
        "another beginning": b"KVLOG002" + a, "a short beginning of something else": b"hello", "a wrong value in the middle": MAGIC + a + flipped(b, -1) + c,
        "a wrong CRC in the middle": MAGIC + flipped(a, 0) + b + c, "a wrong kind in the middle": MAGIC + a + odd(3, b"b", b"2") + c,
        "a delete with a value in the middle": MAGIC + a + odd(2, b"a", b"x") + c, "a key of length 0 in the middle": MAGIC + odd(1, b"", b"x") + c}
    for i, (what, data) in enumerate(files.items()):
        app.write(f"db{i}", data)
        p = app.start(f"db{i}", stdin=True)
        try:
            p.p.stdin.close()
        except BrokenPipeError:
            pass
        expect_equal(p.wait(5), 2, f"the exit status with {what}")
        expect_equal(bytes(p.err).strip(), b"damaged", f"standard error with {what}")
        expect_equal(bytes(p.out), b"", f"standard output with {what}")
        expect_equal(app.read(f"db{i}"), data, f"FILE after {what}")


@heavy
def test_random_commands(app):
    r = random.Random(7)
    have, commands, want = {}, [], []
    keys = [bytes(r.choices(range(33, 127), k=r.randint(1, 6))) for _ in range(200)]
    for _ in range(6000):
        k, what = r.choice(keys), r.random()
        if what < 0.5:
            v = r.randbytes(r.choice((0, 1, 10, 300)))
            have[k] = v
            commands.append(put(k, v))
            want.append(b"ok\n")
        elif what < 0.75:
            commands.append(b"get " + k + b"\n")
            want.append(value(have[k]) if k in have else b"none\n")
        elif what < 0.97:
            commands.append(b"del " + k + b"\n")
            want.append(b"ok\n" if have.pop(k, None) is not None else b"none\n")
        elif what < 0.99:
            commands.append(b"keys\n")
            want.append(b"keys %d\n" % len(have) + b"".join(x + b"\n" for x in sorted(have)))
        else:
            commands.append(b"compact\n")
            want.append(b"ok\n")
    p = whole(app, b"".join(commands))
    expect_equal(bytes(p.out), b"".join(want), "the replies to 6000 random commands")
    expect_equal(state(parse(app.read("db"))), have, "the contents of FILE")


def killed(app, r, have, compacting):
    """Runs commands until the program is killed at a random moment. Returns
    what may be in FILE: the state after each command that was sent, from the
    last one that was answered."""
    s = Store(app)
    states, script = [dict(have)], []
    now = dict(have)
    for i in range(4000):
        k = b"key%d" % r.randrange(60)
        if compacting and i % 5 == 4:
            script.append(b"compact\n")
        elif r.random() < 0.8 or k not in now:
            v = b"%d:" % i + b"v" * r.choice((3, 50, 5000))
            now[k] = v
            script.append(put(k, v))
        else:
            del now[k]
            script.append(b"del " + k + b"\n")
        states.append(dict(now))

    def feed():
        try:
            for c in script:
                s.p.p.stdin.write(c)
                s.p.p.stdin.flush()
        except (OSError, ValueError):
            pass

    threading.Thread(target=feed, daemon=True).start()
    s.p.until(lambda: len(s.p.out) >= 3, 10, "the first reply should come")
    time.sleep(r.random() * 0.15)
    s.p.kill()
    for t in s.p.threads:
        t.join(5)
    out = bytes(s.p.out)
    answered = out.count(b"\n")
    expect_equal(out, b"ok\n" * answered, "the replies before the program was killed")
    return answered, states


def survives(app, compacting):
    r = random.Random(11 + compacting)
    have = {}
    # a compaction is a smaller target than a stream of puts
    for round in range(24 if compacting else 12):
        answered, states = killed(app, r, have, compacting)
        # what other programs see: whole records, then at most a torn one
        s = Store(app)
        s.ask(b"count\n", b"")
        s.p.until(lambda: b"\n" in s.p.out, 10, "after it was killed, the program should open FILE again")
        got = state(parse(app.read("db")))
        # a command may have been done but not answered yet
        expect(any(got == x for x in states[answered:]), f"round {round + 1}: the program answered {answered} commands before it was killed, but FILE has another state ({len(got)} keys, {len(states[answered])} expected)")
        expect_equal(bytes(s.p.out), b"%d\n" % len(got), "the reply to `count`")
        s.seen = len(s.p.out)
        s.end()
        have = got


@heavy
def test_killed_while_writing(app):
    survives(app, False)


@heavy
def test_killed_while_compacting(app):
    survives(app, True)


@heavy
def test_many_small_puts(app):
    n = 20000
    start = time.monotonic()
    p = whole(app, b"".join(put(b"k%d" % (i % 5000), b"value %d" % i) for i in range(n)), seconds=30)
    took = time.monotonic() - start
    expect_equal(bytes(p.out), b"ok\n" * n, "the replies to 20000 puts")
    expect(took < 10, f"20000 small puts took {took:.1f} seconds")
    expect_equal(len(parse(app.read("db"))), n, "the number of records")


@heavy
def test_open_many_records(app):
    n = 200000
    app.write("db", MAGIC + b"".join(record(b"key%d" % (i % 50000), b"value %d" % i) for i in range(n)))
    start = time.monotonic()
    s = Store(app)
    s.ask(b"count\n", b"50000\n", 30)
    took = time.monotonic() - start
    expect(took < 10, f"opening a store of 200000 small records took {took:.1f} seconds")
    s.ask(b"get key49999\n", value(b"value %d" % (n - 1)))
    s.end()


@heavy
def test_larger_than_memory(app):
    piece = os.urandom(MB - 16)
    n = 300
    with open(app.path("db"), "wb") as f:
        f.write(MAGIC)
        for i in range(n):
            f.write(record(b"big%d" % i, b"%015d\n" % i + piece))
    s = Store(app)
    s.ask(b"count\n", b"300\n", 30)
    for i in (0, 299, 150):
        s.ask(b"get big%d\n" % i, value(b"%015d\n" % i + piece))
    for i in range(0, n, 2):
        s.ask(b"del big%d\n" % i, b"ok\n")
    s.ask(put(b"last", piece), b"ok\n")
    s.ask(b"compact\n", b"ok\n", 60)
    s.ask(b"count\n", b"151\n")
    s.ask(b"get big7\n", value(b"%015d\n" % 7 + piece))
    peak = s.p.peak
    s.end()
    expect(peak < 100 * MB, f"with 300 MB of values, the program uses {peak // MB} MB")
    want = 8 + sum(11 + len(b"big%d" % i) + MB for i in range(1, n, 2)) + 11 + 4 + len(piece)
    expect_equal(os.path.getsize(app.path("db")), want, "the size of FILE after `compact`")
