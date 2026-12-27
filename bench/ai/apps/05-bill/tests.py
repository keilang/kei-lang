import random
from fractions import Fraction

from apps import expect, expect_equal, shown

DECIMALS = {"JPY": 0, "USD": 2, "KWD": 3}
MODES = ["down", "half-up", "half-even"]


def rounded(x, mode):
    """An exact number as an integer."""
    size, rest = divmod(abs(x.numerator), x.denominator)
    twice = 2 * rest
    if mode == "half-up" and twice >= x.denominator or mode == "half-even" and (twice > x.denominator or twice == x.denominator and size % 2):
        size += 1
    return size if x >= 0 else -size


def amount(units, currency):
    n = DECIMALS[currency]
    digits = str(abs(units)).rjust(n + 1, "0")
    return ("-" if units < 0 else "") + (digits[:-n] + "." + digits[-n:] if n else digits)


def rate_text(rate):
    text = f"{int(rate)}.{int(rate % 1 * 10**6):06}"
    return text.rstrip("0").rstrip(".")


def invoice(currency, mode, items):
    sums = {}
    for quantity, price, rate, *discount in items:
        cost = Fraction(quantity) * Fraction(price) * (100 - Fraction(discount[0] if discount else 0)) / 100
        sums[Fraction(rate)] = sums.get(Fraction(rate), 0) + cost
    lines, total, unit = [], 0, 10 ** DECIMALS[currency]
    for rate in sorted(sums):
        net, tax = rounded(sums[rate] * unit, mode), rounded(sums[rate] * unit * rate / 100, mode)
        total += net + tax
        lines.append(f"tax {rate_text(rate)} {amount(net, currency)} {amount(tax, currency)}")
    return lines + [f"total {amount(total, currency)}"]


def split(currency, whole, weights):
    units = Fraction(whole) * 10 ** DECIMALS[currency]
    weights = [Fraction(w) for w in weights]
    exact = [abs(units) * w / sum(weights) for w in weights]
    shares = [int(x) for x in exact]
    order = sorted(range(len(shares)), key=lambda i: (shares[i] - exact[i], i))
    for i in order[:int(abs(units)) - sum(shares)]:
        shares[i] += 1
    return ["split " + " ".join(amount(s if units >= 0 else -s, currency) for s in shares)]


def savings(currency, mode, principal, rate, months):
    start = balance = int(Fraction(principal) * 10 ** DECIMALS[currency])
    for _ in range(int(months)):
        balance += rounded(balance * Fraction(rate) / 1200, mode)
    return [f"savings {amount(balance, currency)} {amount(balance - start, currency)}"]


def text_of(kind, args):
    """A statement as it is written in the file."""
    if kind == "invoice":
        currency, mode, items = args
        return "\n".join([f"invoice {currency} {mode}"] + ["item " + " ".join(i) for i in items] + ["end"])
    if kind == "split":
        currency, whole, weights = args
        return " ".join(["split", currency, whole] + weights)
    return " ".join(["savings"] + [str(a) for a in args])


KINDS = {"invoice": invoice, "split": split, "savings": savings}


def results(app, text, seconds=20):
    p = app.run(app.write("in.txt", text), seconds=seconds)
    expect(p.p.returncode == 0, f"exit status {p.p.returncode}, standard error {bytes(p.err[:300])!r}")
    return bytes(p.out).decode("utf-8", "replace")


def check(app, statements):
    """Runs statements, and names the first with a wrong result."""
    out = results(app, "\n".join(text_of(k, a) for k, a in statements) + "\n")
    lines, at = out.split("\n"), 0
    for kind, args in statements:
        want = KINDS[kind](*args)
        text = text_of(kind, args)
        expect_equal(lines[at:at + len(want)], want, f"the result of {text if len(text) < 600 else text[:600] + '...'!r}")
        at += len(want)
    expect_equal(lines[at:], [""], "what follows the last result")


def number(r, whole=12, decimals=6, sign=False):
    text = str(r.randrange(10 ** r.randint(1, whole)))
    n = r.randint(0, decimals)
    if n:
        text += "." + "".join(r.choice("0123456789") for _ in range(n))
    return ("-" if sign and r.random() < 0.4 else "") + text


def percent(r):
    return r.choice(["0", "5", "8", "8.0", "08", "10", "10.00", "7.25", "100", "19.6", "0.000001", "99.999999", number(r, 1), number(r, 1)])


@shown
def test_example(app):
    text = "# a shop\ninvoice JPY down\nitem 3 100 10\nitem 1.5 298 8 5\nend\n\nsplit USD 100 1 1 1\nsavings USD half-even 1000 5 12\n"
    expect_equal(results(app, text), "tax 8 424 33\ntax 10 300 30\ntotal 787\nsplit 33.34 33.33 33.33\nsavings 1051.16 51.16\n", "the output")


@shown
def test_rejected_line(app):
    p = app.run(app.write("in.txt", "split JPY 10 1 1\n\nsplit JPY 10.5 1 1\n"))
    expect_equal((p.p.returncode, bytes(p.out), bytes(p.err).strip()), (2, b"", b"line 3"), "exit status, standard output and standard error")


def test_tax_once_for_each_rate(app):
    many = [["1", "14", "8"]] * 7 + [["1", "19", "10"]] * 9
    check(app, [("invoice", (c, m, many)) for c in DECIMALS for m in MODES]
          # the tax comes from the exact sum, not from the rounded one
          + [("invoice", ("JPY", m, [["1", "12.5", "100"], ["0.5", "9.99", "50"]])) for m in MODES]
          # one rate, written in several ways
          + [("invoice", ("USD", "half-up", [["1", "1.11", "8"], ["1", "2.22", "8.0"], ["1", "3.33", "08.000"], ["1", "1", "7.250"], ["1", "1", "0"], ["1", "1", "0.0"], ["1", "1", "10"], ["1", "1", "100"]])),
             ("invoice", ("JPY", "down", []))])


def test_halves(app):
    cases = []
    for mode in MODES:
        for whole in range(4):
            for rest in ("499999", "5", "500001", "50"):
                for sign in ("", "-"):
                    cases.append(("invoice", ("JPY", mode, [["1", f"{sign}{whole}.{rest}", "0"]])))
                    cases.append(("invoice", ("KWD", mode, [["0.001", f"{sign}{whole}.{rest}", "100"]])))
        cases.append(("invoice", ("JPY", mode, [["2", "-0.1", "10"]])))
        cases.append(("savings", ("JPY", mode, "600", "1", 3)))
        cases.append(("savings", ("JPY", mode, "1800", "1", 3)))
        # 2.675 and 1.005 are no binary fractions
        cases.append(("invoice", ("USD", mode, [["1", "2.675", "0"], ["1", "1.005", "10"], ["3", "0.335", "100"]])))
    check(app, cases)


def test_numbers_of_every_size(app):
    big = "999999999999.999999"
    check(app, [("invoice", (c, m, [[big, big, "99.999999", "0.000001"]] * 3 + [[big, "-" + big, "100"], ["0.000001", "0.000001", "0.000001", "99.999999"]])) for c in DECIMALS for m in MODES])


def test_a_hair_from_a_half(app):
    """Halves that only the last of forty digits decides."""
    cases = []
    for mode in MODES:
        for sign in ("", "-"):
            for tiny in ([], [["0.000001", "0.000001", "50", "99.999999"]], [["0.000001", "-0.000001", "50", "99.999999"]]):
                cases.append(("invoice", ("JPY", mode, [["999999999999", f"{sign}999999999999", "50"], ["1", f"{sign}0.5", "50"]] + tiny)))
                cases.append(("invoice", ("USD", mode, [["999999999999", f"{sign}999999999999.01", "50"]] + tiny)))
    check(app, cases)


def test_shares(app):
    check(app, [
        ("split", ("JPY", "100", ["1", "1", "1"])),
        ("split", ("JPY", "-100", ["1", "1", "1"])),
        ("split", ("JPY", "10", ["1", "2", "4", "8"])),  # the last loses most of a unit
        ("split", ("USD", "0.05", ["3", "7"])),
        ("split", ("USD", "-0.05", ["0.3", "0.7"])),
        ("split", ("JPY", "5", ["0", "1", "0", "1"])),
        ("split", ("JPY", "0", ["1", "2"])),
        ("split", ("JPY", "-0", ["1", "2"])),
        ("split", ("KWD", "1.5", ["1"])),
        ("split", ("KWD", "999999999999.999", ["999999999999.999999", "999999999999.999998", "0.000001"])),
        ("split", ("JPY", "999", ["1"] * 1000)),
        ("split", ("JPY", "999999999999", [f"{i}.{i:06}" for i in range(1, 1001)])),
    ])


def test_savings(app):
    check(app, [("savings", (c, m, p, rate, n)) for c in DECIMALS for m in MODES for p, rate, n in [
        ("1000", "5", 12), ("999999999999", "0.1", 1200), ("1", "100", 1), ("0", "3", 5), ("123456", "0", 7), ("777777", "3.141592", 360)]])


def test_savings_without_limit(app):
    # the balance grows to more than fifty digits
    check(app, [("savings", (c, m, "999999999999", "99.999999", 1200)) for c in DECIMALS for m in MODES])


def test_random_statements(app):
    r = random.Random(20261227)
    statements = []
    for _ in range(400):
        c, m = r.choice(list(DECIMALS)), r.choice(MODES)
        kind = r.choice(["invoice", "split", "savings"])
        if kind == "invoice":
            args = (c, m, [[number(r), number(r, sign=True), percent(r)] + ([percent(r)] if r.random() < 0.4 else []) for _ in range(r.randint(0, 12))])
        elif kind == "split":
            args = (c, number(r, decimals=DECIMALS[c], sign=True), [number(r) for _ in range(r.randint(1, 9))] + ["1"])
        else:
            args = (c, m, number(r, decimals=DECIMALS[c]), percent(r), r.randint(1, 60))
        statements.append((kind, args))
    check(app, statements)


def test_large_invoice(app):
    r = random.Random(5)
    items = [[number(r, 4, 3), number(r, 7, 2, sign=True), r.choice(["8", "10", "0", "7.25"])] + (["12.5"] if i % 3 == 0 else []) for i in range(200000)]
    p = app.run(app.write("in.txt", text_of("invoice", ("USD", "half-even", items)) + "\n"), seconds=60)
    expect(p.p.returncode == 0, f"exit status {p.p.returncode}, standard error {bytes(p.err[:300])!r}")
    expect_equal(bytes(p.out).decode().split("\n"), invoice("USD", "half-even", items) + [""], "the output for 200000 items")
    expect(p.seconds < 10, f"200000 items took {p.seconds:.1f} seconds")


def test_rejected_files(app):
    good = "split JPY 10 1 1\ninvoice USD down\nitem 1 1 1\nend\n"
    invoice_lines = ["item 1 1", "item 1 1 1 1 1", "item -1 1 1", "item 1 1 -1", "item 1 1 100.000001", "item 1 1 1 101", "item 1 1 1 -0", "item 1 .5 1", "item 1 5. 1", "item 1 +5 1", "item 1 1e3 1", "item 1  1 1", "item 1 1 1 ",
                     "item 1 1234567890123 1", "item 1 1.1234567 1", "item 1 -- 1", "item 1 - 1", "item 1 1,5 1", "item 1 \u0661 1", "invoice USD down", "split JPY 1 1", "end now", "Item 1 1 1", " item 1 1 1"]
    lines = ["end", "item 1 1 1", "invoice EUR down", "invoice USD up", "invoice USD", "invoice usd down", "split USD 1.001 1", "split USD 1", "split USD 1 0 0.0", "split USD 1 -1 2", "split USD 1 " + " ".join(["1"] * 1001), "split JPY 1. 1",
             "savings USD down 1 1 0", "savings USD down 1 1 1201", "savings USD down 1 1 1.0", "savings USD down -1 1 1", "savings USD down 1 100.1 1", "savings JPY down 1.0 1 1", "savings USD down 1 1", "savings USD 1 1 1", "total", "\t"]
    cases = [(good + "invoice USD down\n" + x + "\nend\n", 6) for x in invoice_lines] + [(good + x + "\n" + good, 5) for x in lines]
    cases += [(good + "invoice USD down\nitem 1 1 1\n", 7), (good + "invoice USD down\nitem 1 1 1", 7), (good + "\n# x\nnonsense\nnonsense\n", 7)]
    for text, line in cases:
        p = app.run(app.write("in.txt", text))
        got = (p.p.returncode, bytes(p.out), bytes(p.err).strip())
        bad = (text.split("\n") + [""])[line - 1]
        expect(got == (2, b"", b"line %d" % line), f"with {bad[:80]!r} in line {line}, exit status, standard output and standard error are {got!r}")


def test_accepted_files(app):
    expect_equal(results(app, ""), "", "the output for an empty file")
    expect_equal(results(app, "\n#\n# x"), "", "the output for a file of comments")
    expect_equal(results(app, "invoice JPY down\n\n# nothing\nitem 007 0001.10 010\nend"), "tax 10 7 0\ntotal 7\n", "the output without a newline at the end")
    expect_equal(results(app, "savings JPY down 000100 012 0012\n"), "savings 112 12\n", "the output for numbers with zeros in front")
