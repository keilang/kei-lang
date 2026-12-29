import copy
import random

from apps import expect, expect_equal, shown

MOST = 10**18


def fee(amount):
    return amount * 37 // 10000


def cost(qty, price):
    return qty * price + fee(qty * price)


class Market:
    """What the program must do, without any regard to speed."""

    def __init__(self):
        self.money, self.shares, self.orders, self.fees, self.numbers = {}, {}, [], 0, 0

    def held(self, who, share=None):
        """What the open orders of an account hold back."""
        if share is None:
            return sum(cost(o["rest"], o["price"]) for o in self.orders if o["who"] == who and o["buy"])
        return sum(o["rest"] for o in self.orders if o["who"] == who and not o["buy"] and o["share"] == share)

    def add(self, who, n):
        self.money[who] = self.money.get(who, 0) + n

    def move(self, who, share, n):
        self.shares[who, share] = self.shares.get((who, share), 0) + n

    def side(self, share, buy):
        """The open orders of a side, the first to trade first."""
        side = [o for o in self.orders if o["share"] == share and o["buy"] == buy]
        return sorted(side, key=lambda o: (-o["price"] if buy else o["price"], o["number"]))

    def order(self, buy, who, share, qty, price):
        free = self.money.get(who, 0) - self.held(who) if buy else self.shares.get((who, share), 0) - self.held(who, share)
        if free < (cost(qty, price) if buy else qty):
            return "short"
        self.numbers += 1
        reply = [str(self.numbers)]
        for o in self.side(share, not buy):
            if not qty or (o["price"] > price if buy else o["price"] < price):
                break
            n, at = min(qty, o["rest"]), o["price"]
            buyer, seller = (who, o["who"]) if buy else (o["who"], who)
            self.add(buyer, -cost(n, at))
            self.add(seller, n * at)
            self.fees += fee(n * at)
            self.move(seller, share, -n)
            self.move(buyer, share, n)
            qty -= n
            o["rest"] -= n
            reply.append(f"{n}@{at}")
        self.orders = [o for o in self.orders if o["rest"]]
        if qty:
            self.orders.append({"number": self.numbers, "who": who, "share": share, "buy": buy, "rest": qty, "price": price})
        return " ".join(reply)

    def best(self, share, buy):
        side = self.side(share, buy)
        return f"{sum(o['rest'] for o in side if o['price'] == side[0]['price'])}@{side[0]['price']}" if side else "-"


class Model:
    def __init__(self):
        self.now, self.saved = Market(), []

    def reply(self, line):
        """The reply to a command that is written correctly."""
        m = self.now
        name, *w = line.split(" ")
        if name == "deposit":
            if sum(m.money.values()) + m.fees + int(w[1]) > MOST:
                return "limit"
            m.add(w[0], int(w[1]))
        elif name == "grant":
            if sum(n for (_, s), n in m.shares.items() if s == w[1]) + int(w[2]) > MOST:
                return "limit"
            m.move(w[0], w[1], int(w[2]))
        elif name in ("buy", "sell"):
            return m.order(name == "buy", w[0], w[1], int(w[2]), int(w[3]))
        elif name == "cancel":
            if not any(o["number"] == int(w[0]) for o in m.orders):
                return "unknown"
            m.orders = [o for o in m.orders if o["number"] != int(w[0])]
        elif name == "money":
            n = m.money.get(w[0], 0)
            return f"{n} {n - m.held(w[0])}"
        elif name == "shares":
            n = m.shares.get((w[0], w[1]), 0)
            return f"{n} {n - m.held(*w)}"
        elif name == "book":
            return m.best(w[0], True) + " " + m.best(w[0], False)
        elif name == "fees":
            return str(m.fees)
        elif name == "begin":
            if len(self.saved) == 100:
                return "limit"
            self.saved.append(copy.deepcopy(m))
        elif not self.saved:
            return "none"
        else:
            last = self.saved.pop()
            if name == "rollback":
                self.now = last
        return "ok"


def answers(app, lines, seconds=20, end="\n"):
    p = app.start(stdin=True)
    p.send(("\n".join(lines) + end).encode())
    p.close_stdin()
    status = p.wait(seconds)
    expect(status == 0, f"exit status {status}, standard error {bytes(p.err[:300])!r}")
    out = bytes(p.out).decode("utf-8", "replace").split("\n")
    expect(out[-1] == "", "the last reply does not end with a newline")
    return out[:-1]


def compare(lines, got, want):
    """Names the first command with a wrong reply."""
    for i, line in enumerate(lines):
        before = "; ".join(lines[max(0, i - 8):i])
        expect(i < len(got), f"there is no reply to {line!r}, command {i + 1}")
        expect(got[i] == want[i], f"the reply to {line!r} after {'... ' if i > 8 else ''}{before!r} is {got[i]!r}, expected {want[i]!r}")
    expect_equal(got[len(lines):], [], "what follows the last reply")


def check_model(app, lines, model):
    compare(lines, answers(app, lines), [model.reply(line) for line in lines])


def check(app, lines):
    check_model(app, lines, Model())


def script(text):
    return [line.strip() for line in text.strip().split("\n")]


def state(names, shares):
    """Commands that show everything."""
    return [f"money {n}" for n in names] + [f"shares {n} {s}" for n in names for s in shares] + [f"book {s}" for s in shares] + ["fees"]


@shown
def test_example(app):
    lines = script("""
        deposit ann 100000
        grant bob kei 100
        sell bob kei 60 25
        sell bob kei 40 24
        book kei
        buy ann kei 70 25
        money ann
        shares ann kei
        fees
        begin
        cancel 1
        book kei
        rollback
        book kei
        buy ann kei 100000 1000
        hello""")
    want = script("""
        ok
        ok
        1
        2
        - 40@24
        3 40@24 30@25
        98285 98285
        70 70
        5
        ok
        ok
        - -
        ok
        - 30@25
        short
        error""")
    compare(lines, answers(app, lines), want)


@shown
def test_open_orders(app):
    check(app, script("""
        deposit ann 1000000
        buy ann kei 100 50
        buy ann kei 10 60
        money ann
        book kei
        grant bob kei 200
        sell bob kei 30 50
        money ann
        money bob
        shares bob kei
        book kei
        cancel 1
        cancel 1
        cancel 2
        money ann
        book kei
        commit"""))


def test_wrong_commands(app):
    good = ["deposit ann 5", "grant ann kei 7", "money ann", "shares ann kei", "money nobody", "shares ann x", "book x"]
    bad = ["", " ", "deposit", "deposit ann", "deposit ann 0", "deposit ann -1", "deposit ann +1", "deposit ann 1.0", "deposit ann 1 1", "deposit  ann 1", "deposit ann 1 ", " deposit ann 1",
           "deposit ann 1000000000000001", "deposit ann 00000000000000001", "deposit ann 99999999999999999999999", "deposit a_b 1", "deposit " + "a" * 17 + " 1", "deposit \u00e9 1", "DEPOSIT ann 1",
           "grant ann kei 0", "grant ann kei 1000000001", "grant ann 1", "buy ann kei 1", "buy ann kei 0 1", "buy ann kei 1 0", "buy ann kei 1000000001 1", "buy ann kei 1 1000000001", "sell ann kei 1 x",
           "sell ann kei 0 1", "sell ann k-i 1 1", "cancel", "cancel x", "cancel -1", "cancel 1 1", "cancel 12345678901234567", "money", "money a b", "shares ann", "book", "book a b", "fees 1", "begin 1",
           "commit 1", "rollback now", "deposit ann 1\r", "deposit ann\t1", "money ann\0"]
    lines, want, model = [], [], Model()
    for b in bad:
        lines += [b] + good[2:4]
        want += ["error"] + [model.reply(g) for g in good[2:4]]
    fine = good + ["deposit " + "a" * 16 + " 0000000000000001", "deposit 7 1000000000000000", "cancel 0", "cancel 9999999999999999", "money 7"]
    compare(lines + fine, answers(app, lines + fine), want + [model.reply(g) for g in fine])


def test_input_that_ends_without_a_newline(app):
    expect_equal(answers(app, ["deposit ann 5", "money ann"], end=""), ["ok", "5 5"], "the replies")
    expect_equal(answers(app, [], end=""), [], "the replies to nothing")


def test_replies_come_at_once(app):
    """A person at a terminal sees the reply before typing the next command."""
    p = app.start(stdin=True)
    for i in range(1, 4):
        p.send(b"fees\n")
        p.until(lambda: p.out.count(b"\n") == i, 5, "a reply should come before the next command")


def test_price_then_age(app):
    lines = ["deposit ann 1000000000", "deposit cat 1000000000"] + [f"grant {w} kei 1000" for w in ("bob", "dan", "eve")]
    lines += ["sell bob kei 5 30", "sell dan kei 6 20", "sell eve kei 7 20", "sell bob kei 8 20", "sell dan kei 9 10", "book kei"]
    # an order that has traded in part keeps its place
    lines += ["buy ann kei 11 20", "book kei", "buy ann kei 1 20", "buy ann kei 3 20", "buy ann kei 100 25", "book kei", "sell eve kei 1 1", "buy cat kei 5 25", "buy cat kei 5 26", "buy ann kei 5 26",
              "sell eve kei 12 25", "sell eve kei 200 2"]
    check(app, lines + state(["ann", "bob", "cat", "dan", "eve"], ["kei"]))


def test_better_price_than_offered(app):
    """The buyer gets back what the order held back for the difference."""
    lines = ["deposit ann 100371", "grant bob kei 100"]
    lines += ["sell bob kei 10 999", "sell bob kei 13 7", "buy ann kei 100 1000", "money ann", "buy ann kei 1 1", "sell bob kei 60 3", "money ann", "cancel 3", "money ann", "money bob", "shares bob kei"]
    check(app, lines)


def test_fee_is_rounded_for_each_trade(app):
    lines = ["deposit ann 10000000", "grant bob kei 100000"]
    for price in (1, 26, 27, 28, 269, 270, 271, 272, 540, 541, 9999, 10000):
        lines += [f"sell bob kei 1 {price}"] * 3 + ["money ann", f"buy ann kei 3 {price}", "money ann", "fees"]
        lines += [f"buy ann kei 7 {price}", "money ann"] + [f"sell bob kei {n} {price}" for n in (1, 2, 3)] + ["money ann", "sell bob kei 1 1", "money ann", "fees"]
    check(app, lines)


def test_exactly_enough(app):
    lines = ["deposit ann 10036", "buy ann kei 100 100", "deposit ann 1", "buy ann kei 100 100", "money ann", "buy ann kei 1 1", "deposit ann 1", "buy ann kei 1 1", "money ann",
             "grant ann kei 5", "sell ann kei 6 500", "sell ann kei 5 500", "sell ann kei 1 500", "shares ann kei"]
    check(app, lines)


def test_trading_with_oneself(app):
    lines = ["deposit ann 1000000", "grant ann kei 100", "sell ann kei 100 270", "buy ann kei 40 300", "buy ann kei 100 271", "sell ann kei 80 271", "sell ann kei 100 1"]
    check(app, [x for line in lines for x in [line] + state(["ann"], ["kei"])] + ["cancel 1", "cancel 3", "cancel 4", "cancel 5", "cancel 6"] + state(["ann"], ["kei"]))


def test_large_numbers(app):
    """Up to 10^18 in one order: 37 times as much does not fit in 64 bits."""
    big = 10**15
    lines = [f"deposit ann {big}"] * 700 + [f"deposit cat {big}"] * 299 + [f"deposit cat {big - 1}", f"deposit eve {big}", "deposit eve 2", "deposit eve 1", "deposit eve 1"]
    lines += ["buy ann kei 1000000000 1000000000", "buy ann kei 1000000000 697000001", "money ann", "cancel 1", "buy ann kei 999999999 697413569", "money ann", "grant bob kei 1000000000"]
    lines += ["sell bob kei 300000000 1", "money ann", "money bob", "fees", "sell bob kei 1000000000 1", "sell bob kei 700000000 697413569", "money ann", "money bob", "fees", "book kei", "deposit ann 1"]
    lines += ["buy cat kei 1 1000000000", "money cat"]
    check(app, lines)


def test_limit_of_shares(app):
    """The limit is for each kind of share."""
    lines = ["grant ann kei 1000000000"] * 3 + ["grant ann go 1000000000", "shares ann kei", "shares ann go"]
    check(app, lines)


def test_rollback(app):
    setup = ["deposit ann 1000000", "deposit cat 5000", "grant bob kei 1000", "grant ann go 50", "sell bob kei 10 30", "sell bob kei 10 30", "sell bob kei 10 31", "buy ann kei 10 20", "buy ann kei 10 20", "buy cat kei 5 21"]
    show = state(["ann", "bob", "cat", "new"], ["kei", "go", "new"])
    changes = [["deposit ann 7"], ["deposit new 7"], ["grant bob kei 1"], ["grant new new 1"], ["cancel 1"], ["cancel 4"], ["cancel 6"], ["buy cat kei 3 30"], ["buy ann kei 25 31"], ["buy ann kei 500 40"],
               ["sell bob kei 3 1"], ["sell bob kei 500 1"], ["sell bob kei 1 30"], ["buy ann kei 1 20"], ["sell ann go 50 1"], ["buy cat go 1 1"], ["sell bob kei 1 1", "buy ann kei 1 30", "cancel 2"]]
    after = ["buy ann kei 12 30", "sell bob kei 12 20"]
    for first in ("begin", "begin"):
        lines = list(setup)
        for c in changes:
            lines += ["begin"] + c + show + ["rollback"] + show
            # once more, inside another transaction that is kept or not
            lines += ["begin", "begin"] + c + ["commit"] + show + ["rollback"] + show
        # then the lines at each price are still in order
        check(app, lines + after + show)


def test_nested_transactions(app):
    show = state(["ann"], ["kei"])
    lines = ["rollback", "commit", "deposit ann 1000000"]
    for i in range(101):
        lines += ["begin", f"deposit ann {i + 1}", f"buy ann kei {i + 1} 7"]
    lines += show
    for i in range(101):
        lines += ["commit" if i % 3 == 0 else "rollback"] + show
    check(app, lines + ["buy ann kei 1 7"] + show)


def random_commands(r, n, wild):
    people, shares = ["ann", "bob", "cat", "Ann"], ["kei", "go"]
    lines = [f"deposit {p} {r.randrange(1, 10**r.randint(3, 9))}" for p in people for _ in range(2)] + [f"grant {p} {s} {r.randrange(1, 200)}" for p in people for s in shares]
    while len(lines) < n:
        who, share, k = r.choice(people), r.choice(shares), r.random()
        if k < 0.5:
            lines.append(f"{r.choice(['buy', 'sell'])} {who} {share} {r.randint(1, 60)} {r.randint(95, 105) if wild else r.choice([1, 99, 100, 101, 10**6])}")
        elif k < 0.6:
            lines.append(f"cancel {r.randint(1, max(2, n // 4))}")
        elif k < 0.8:
            lines.append(r.choice(state([who], [share])))
        elif k < 0.95:
            lines.append(r.choice(["begin", "begin", "rollback", "commit"]))
        else:
            lines.append(f"deposit {who} {r.randint(1, 10000)}" if k < 0.97 else f"grant {who} {share} {r.randint(1, 100)}")
    return lines + state(people, shares)


def test_random_commands(app):
    r = random.Random(6)
    for i in range(40):
        check(app, random_commands(r, 40 + 10 * i, i % 2))


def test_money_and_shares_are_kept(app):
    """Whatever happens, the sums are those of the deposits and grants."""
    r = random.Random(7)
    lines = [f"deposit p{i} {10**6 + i}" for i in range(50)] + [f"grant p{i} kei {1000 + i}" for i in range(50)]
    lines += [f"{r.choice(['buy', 'sell'])} p{r.randrange(50)} kei {r.randint(1, 90)} {r.randint(80, 120)}" for _ in range(5000)]
    got = answers(app, lines + [f"money p{i}" for i in range(50)] + [f"shares p{i} kei" for i in range(50)] + ["fees"])
    expect_equal(len(got), len(lines) + 101, "the number of replies")
    money, shares = ([[int(x) for x in line.split()] for line in part] for part in (got[-101:-51], got[-51:-1]))
    expect_equal(sum(m[0] for m in money) + int(got[-1]), sum(10**6 + i for i in range(50)), "all money together")
    expect_equal(sum(s[0] for s in shares), sum(1000 + i for i in range(50)), "all shares together")
    expect(all(0 <= free <= n for n, free in money + shares), "somebody has less than nothing, or more free than there is")


def test_many_open_orders(app):
    r = random.Random(8)
    lines = [f"deposit p{i} 1000000000000" for i in range(2000)] + [f"grant p{i} s{i % 4} 1000000" for i in range(2000)]
    lines += [f"{'buy' if i % 2 else 'sell'} p{i % 2000} s{i % 2000 % 4} 10 {r.randint(1, 4000) if i % 2 else r.randint(6000, 9999)}" for i in range(20000)]
    for i in range(2000):
        a, s = r.randrange(2000), r.randrange(4)
        lines += ["begin", f"buy p{a} s{s} 25 9999", f"cancel {r.randint(1, 20000)}", r.choice(["commit", "rollback"]), f"book s{s}"]
    got = answers(app, lines, seconds=20)
    expect_equal(len(got), len(lines), "the number of replies")
    expect(all(g == "ok" for g in got[:4000]) and all(g == str(i + 1) for i, g in enumerate(got[4000:24000])), "an order at the start did not stay open")
