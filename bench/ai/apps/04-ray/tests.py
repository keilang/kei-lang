import math
import random
import struct
import zlib

from apps import expect, expect_equal, processors, shown

EPS = 1e-4


def decode(data):
    """The size and the pixels of a PNG file: 8-bit RGB, not interlaced."""
    expect(data[:8] == b"\x89PNG\r\n\x1a\n", f"OUT is not a PNG file: it starts with {data[:8]!r}")
    at, chunks = 8, []
    while at < len(data):
        expect(at + 12 <= len(data), "a chunk of the PNG file is cut short")
        n, = struct.unpack_from(">I", data, at)
        body = data[at + 4:at + 8 + n]
        expect(len(body) == n + 4 and data[at + 8 + n:at + 12 + n] == struct.pack(">I", zlib.crc32(body)), f"the chunk {body[:4]!r} is cut short or its CRC is wrong")
        chunks.append((body[:4], body[4:]))
        at += 12 + n
    expect(chunks and chunks[0][0] == b"IHDR" and len(chunks[0][1]) == 13 and chunks[-1] == (b"IEND", b""), "the PNG file does not start with IHDR and end with IEND")
    w, h, *form = struct.unpack(">IIBBBBB", chunks[0][1])
    expect_equal(form, [8, 2, 0, 0, 0], "bit depth, colour type, compression, filter and interlace in IHDR")
    try:
        d = zlib.decompressobj()
        raw = d.decompress(b"".join(b for k, b in chunks if k == b"IDAT"))
    except zlib.error as e:
        expect(False, f"the pixels cannot be decompressed: {e}")
    expect(d.eof and not d.unused_data, "the compressed pixels do not end where they should")
    stride = 3 * w
    expect_equal(len(raw), h * (stride + 1), "the number of bytes of the pixels")
    rows, before = [], bytearray(stride)
    for y in range(h):
        kind, line = raw[y * (stride + 1)], bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        expect(kind <= 4, f"the filter of row {y} is {kind}")
        if kind:
            for i in range(stride):
                a = line[i - 3] if i >= 3 else 0
                b = before[i]
                c = before[i - 3] if i >= 3 else 0
                if kind == 4:
                    p = a + b - c
                    guess = min((abs(p - a), 0, a), (abs(p - b), 1, b), (abs(p - c), 2, c))[2]
                else:
                    guess = (a, b, (a + b) // 2)[kind - 1]
                line[i] = (line[i] + guess) & 255
        rows.append(line)
        before = line
    return w, h, rows


def dot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def add(a, b, k=1.0):
    return (a[0] + k * b[0], a[1] + k * b[1], a[2] + k * b[2])


def unit(a):
    n = math.sqrt(dot(a, a))
    return (a[0] / n, a[1] / n, a[2] / n)


def cross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


class Scene:
    """The picture that task.md describes, computed for single pixels."""

    def __init__(self, text):
        self.n, self.background, self.ambient = 1, (0.0, 0.0, 0.0), 0.0
        self.lights, self.spheres, self.planes = [], [], []
        for l in text.split("\n"):
            word, *rest = l.split(" ")
            v = [float(x) for x in rest] if word and word[0] != "#" else []
            if word == "size":
                self.w, self.h = int(v[0]), int(v[1])
            elif word == "samples":
                self.n = int(v[0])
            elif word == "camera":
                self.p, self.look, self.t = tuple(v[:3]), tuple(v[3:6]), v[6]
            elif word == "background":
                self.background = tuple(v)
            elif word == "ambient":
                self.ambient = v[0]
            elif word == "light":
                self.lights.append((tuple(v[:3]), v[3]))
            elif word == "sphere":
                self.spheres.append((tuple(v[:3]), v[3], tuple(v[4:7]), v[7]))
            elif word == "plane":
                self.planes.append((v[0], tuple(v[1:4]), tuple(v[4:7]), v[7]))
        self.f = unit(add(self.look, self.p, -1.0))
        self.r = unit(cross(self.f, (0.0, 1.0, 0.0)))
        self.u = cross(self.r, self.f)

    def hit(self, o, d, far=math.inf):
        best, what = far, None
        for s in self.spheres:
            oc = add(o, s[0], -1.0)
            b = dot(oc, d)
            q = b * b - (dot(oc, oc) - s[1] * s[1])
            if q >= 0:
                root = math.sqrt(q)
                t = -b - root if -b - root > EPS else -b + root
                if EPS < t < best:
                    best, what = t, s
        if abs(d[1]) >= 1e-9:
            for s in self.planes:
                t = (s[0] - o[1]) / d[1]
                if EPS < t < best:
                    best, what = t, s
        return best, what

    def colour(self, o, d, depth):
        t, s = self.hit(o, d)
        if s is None:
            return self.background
        p = add(o, d, t)
        if isinstance(s[0], tuple):
            n, base = unit(add(p, s[0], -1.0)), s[2]
        else:
            n, base = (0.0, 1.0, 0.0), s[1] if (math.floor(p[0]) + math.floor(p[2])) % 2 == 0 else s[2]
        if dot(d, n) > 0:
            n = (-n[0], -n[1], -n[2])
        light = self.ambient
        for at, power in self.lights:
            to = add(at, p, -1.0)
            far = math.sqrt(dot(to, to))
            if far > 0:
                l = (to[0] / far, to[1] / far, to[2] / far)
                if dot(n, l) > 0 and self.hit(p, l, far)[1] is None:
                    light += power * dot(n, l)
        c = tuple(x * light for x in base)
        k = s[3]
        if k > 0 and depth < 4:
            m = self.colour(p, add(d, n, -2 * dot(d, n)), depth + 1)
            c = tuple((1 - k) * x + k * y for x, y in zip(c, m))
        return c

    def pixel(self, x, y):
        total = (0.0, 0.0, 0.0)
        for j in range(self.n):
            for i in range(self.n):
                a = (2 * (x + (i + 0.5) / self.n) / self.w - 1) * self.t * self.w / self.h
                b = (1 - 2 * (y + (j + 0.5) / self.n) / self.h) * self.t
                total = add(total, self.colour(self.p, unit(add(add(self.f, self.r, a), self.u, b)), 0))
        return tuple(math.floor(255 * min(1.0, max(0.0, c / self.n**2)) + 0.5) for c in total)


def render(app, text, seconds=60):
    app.write("scene", text)
    p = app.run("scene", "out.png", seconds=seconds)
    expect_equal((p.p.returncode, bytes(p.err)), (0, b""), "exit status and standard error")
    return p, decode(app.read("out.png"))


def compare(picture, text, pixels=None):
    """Compares pixels with the ones computed here. The last bits of a sum may
    differ, and with them a pixel at an edge: one in 200 may."""
    w, h, rows = picture
    s = Scene(text)
    expect_equal((w, h), (s.w, s.h), "the size of the picture")
    pixels = pixels or [(x, y) for y in range(h) for x in range(w)]
    bad = []
    for x, y in pixels:
        got, want = tuple(rows[y][3 * x:3 * x + 3]), s.pixel(x, y)
        if max(abs(a - b) for a, b in zip(got, want)) > 1:
            bad.append((x, y, got, want))
    if len(bad) > len(pixels) // 200:
        x, y, got, want = bad[len(bad) // 2]
        expect(False, f"{len(bad)} of {len(pixels)} pixels differ; the one in column {x} and row {y} is {got}, expected {want}")


SMALL = """# one of everything
size 80 60
camera 0 1.5 -5 0 1 0 0.5

background 0.2 0.3 0.5
ambient 0.1
light 4 6 -4 0.9
sphere 0 1 0 1 0.9 0.2 0.2 0.3
sphere 1.6 0.5 -1 0.5 0.2 0.8 0.3 0
plane 0 1 1 1 0.1 0.1 0.1 0.2
"""


@shown
def test_small_scene(app):
    _, picture = render(app, SMALL)
    compare(picture, SMALL)


@shown
def test_bad_scene(app):
    app.write("scene", "size 10 10\ncamera 0 0 0 0 0 1 1\nsphere 1 2\n")
    p = app.run("scene", "out.png", seconds=5)
    expect_equal((p.p.returncode, bytes(p.err).strip()), (2, b"line 3"), "exit status and standard error")


def test_empty_scene(app):
    text = "size 7 3\ncamera 0 0 0 0 0 1 1\nbackground 0.1 0.5 1\n"
    _, picture = render(app, text)
    compare(picture, text)
    text = "camera 1000 1000 -1000 -1000 -1000 1000 0.01\nsize 1 1"
    _, picture = render(app, text)
    compare(picture, text)


def test_mirrors_and_shadows(app):
    text = """size 90 70
samples 2
camera -3.5 2.25 -6 0.5 0.75 0 0.45
background 0.4 0.6 0.9
ambient 0.05
light 5 8 -5 0.6
light -6 4 -2 0.4
light 0 0.5 6 0.3
sphere -1 1 0 1 1 1 1 0.9
sphere 1.2 1 0.2 1 1 0.9 0.6 0.8
sphere 0 0.3 -1.5 0.3 0.1 0.2 0.9 0.1
plane 0 0.9 0.9 0.9 0.2 0.3 0.2 0.25
plane 7 0.2 0.2 0.2 0.3 0.1 0.1 1
"""
    _, picture = render(app, text)
    compare(picture, text)


def test_inside_a_sphere(app):
    text = """size 60 60
samples 3
camera 0.3 0.2 -0.5 0 -0.4 1 1.5
ambient 0.2
light 0 1.5 0 0.8
sphere 0 0 0 3 0.8 0.7 0.3 0.5
sphere 0.5 -0.5 1.5 0.4 0.2 0.9 0.9 0
plane -1 1 0 0 0 0 1 0
"""
    _, picture = render(app, text)
    compare(picture, text)


def test_too_bright(app):
    text = "size 40 30\ncamera 0 5 -8 0 0 0 1\nambient 1\nlight 0 10 0 10\nlight 3 10 0 10\nplane 0 1 0.02 0.3 0.01 1 0 0\nsphere 0 1 0 1 0.05 0.5 1 0.5\n"
    _, picture = render(app, text)
    compare(picture, text)


def test_large_coordinates(app):
    text = "size 50 40\ncamera 1000 900 -1000 -1000 -1000 1000 100\nlight -1000 1000 1000 1\nsphere 0 0 0 1000 1 0.5 0.2 1\nsphere 1000 1000 1000 0.001 1 1 1 1\nplane -1000 1 1 1 0 0 0 1\nbackground 1 1 1\n"
    _, picture = render(app, text)
    compare(picture, text)


def test_rejected_scenes(app):
    good = "size 10 10\ncamera 0 0 0 0 0 1 1\n"
    cases = [
        ("", 1), ("size 10 10", 2), ("camera 0 0 0 0 0 1 1\n\n", 3), (good + "size 10 10\n", 3), (good + "samples 2\nsamples 2\n", 4), (good + "samples 0\n", 3), (good + "samples 9\n", 3),
        ("size 0 10\ncamera 0 0 0 0 0 1 1\n", 1), ("size 10 4001\n", 1), ("size 1.5 10\n", 1), ("camera 0 0 0 0 1 0 1\n" + "size 1 1\n", 1), ("camera 0 0 0 0 0 1 0\n", 1),
        (good + "ambient 1.01\n", 3), (good + "ambient x\n", 3), (good + "ambient nan\n", 3), (good + "ambient 1 1\n", 3), (good + "ambient  1\n", 3), (good + " ambient 1\n", 3), (good + "background 0 0\n", 3),
        (good + "# fine\nlight 0 0 0 -1\n", 4), (good + "sphere 0 0 1001 1 1 1 1 0\n", 3), (good + "sphere 0 0 0 0 1 1 1 0\n", 3), (good + "sphere 0 0 0 1 1 1 1 1.5\n", 3), (good + "plane 0 1 1 1 1 1 0\n", 3),
        (good + "cube 1\n", 3), (good + "light 0 5 0 1\n" * 1001, 1003)]
    for text, line in cases:
        app.write("scene", text)
        p = app.run("scene", "out.png", seconds=5)
        what = f"with the scene {text[:120]!r}"
        expect_equal((p.p.returncode, bytes(p.err).strip()), (2, b"line %d" % line), f"exit status and standard error {what}")
        try:
            app.read("out.png")
        except FileNotFoundError:
            continue
        expect(False, f"the program wrote OUT {what}")


def test_large_picture(app):
    r = random.Random(3)
    text = "size 960 540\nsamples 3\ncamera 0 6 -16 0 1 0 0.4\nbackground 0.5 0.7 1\nambient 0.15\nlight 10 20 -10 0.6\nlight -12 9 -6 0.3\nplane 0 0.9 0.9 0.9 0.3 0.3 0.35 0.2\n"
    for _ in range(60):
        size = round(r.uniform(0.3, 1.1), 3)
        numbers = [round(r.uniform(-9, 9), 3), size, round(r.uniform(-8, 10), 3), size] + [round(r.random(), 3) for _ in range(3)] + [r.choice((0, 0, 0.3, 0.8))]
        text += "sphere " + " ".join(map(str, numbers)) + "\n"
    p, picture = render(app, text, 120)
    compare(picture, text, [(r.randrange(960), r.randrange(540)) for _ in range(700)])
    work = p.usage.ru_utime + p.usage.ru_stime
    expect(work < 60, f"the large picture took {work:.0f} seconds of processor time")
    # too short a run says nothing about the processors
    if processors() > 1 and work > 1:
        expect(p.seconds < 0.75 * work, f"the large picture took {work:.1f} seconds of processor time and {p.seconds:.1f} seconds by the clock: it does not use all processors")
