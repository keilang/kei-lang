import copy
import random

import apps
from apps import expect, expect_equal, shown

# What the program did before must stay as it is: the tests of 06-market, with
# its model of the program, are part of this task.
before = apps.module_of("06-market")
for name, value in list(vars(before).items()):
    if name.startswith("test_") and name not in ("test_example", "test_open_orders", "test_wrong_commands"):
        globals()[name] = value
check_model, compare, answers, script, state = before.check_model, before.compare, before.answers, before.script, before.state


def cost(qty, price, rate):
    return qty * price + qty * price * rate // 10000


class Market(before.Market):
    def __init__(self):
        super().__init__()
        self.rate, self.clock = 37, 0

    def held(self, who, share=None):
        if share is None:
            return sum(cost(o["rest"], o["price"], o["rate"]) for o in self.orders if o["who"] == who and o["buy"])
        return super().held(who, share)

    def side(self, share, buy):
        side = [o for o in self.orders if o["share"] == share and o["buy"] == buy]
        return sorted(side, key=lambda o: (-o["price"] if buy else o["price"], o["place"]))

    def order(self, buy, who, share, qty, price, end=None):
        if end is not None and self.clock >= end:
            return "late"
        o = {"number": self.numbers + 1, "who": who, "share": share, "buy": buy, "rest": qty, "price": price, "rate": self.rate, "end": end}
        if self.short(o):
            return "short"
        self.numbers += 1
        return self.place(o)

    def short(self, o):
        who, share = o["who"], o["share"]
        if o["buy"]:
            return self.money.get(who, 0) - self.held(who) < cost(o["rest"], o["price"], o["rate"])
        return self.shares.get((who, share), 0) - self.held(who, share) < o["rest"]

    def place(self, new):
        """Trades an order, and leaves the rest open at the end of the line."""
        reply = [str(new["number"])]
        for o in self.side(new["share"], not new["buy"]):
            if not new["rest"] or (o["price"] > new["price"] if new["buy"] else o["price"] < new["price"]):
                break
            n, at = min(new["rest"], o["rest"]), o["price"]
            buy, sell = (new, o) if new["buy"] else (o, new)
            self.add(buy["who"], -cost(n, at, buy["rate"]))
            self.add(sell["who"], n * at)
            self.fees += cost(n, at, buy["rate"]) - n * at
            self.move(sell["who"], new["share"], -n)
            self.move(buy["who"], new["share"], n)
            new["rest"] -= n
            o["rest"] -= n
            reply.append(f"{n}@{at}")
        self.orders = [o for o in self.orders if o["rest"]]
        if new["rest"]:
            new["place"] = max((o["place"] for o in self.orders), default=0) + 1
            self.orders.append(new)
        return " ".join(reply)

    def amend(self, number, qty, price):
        o = next((o for o in self.orders if o["number"] == number), None)
        if not o:
            return "unknown"
        if price == o["price"] and qty <= o["rest"]:
            o["rest"] = qty
            return str(number)
        all_orders = self.orders
        self.orders = [x for x in all_orders if x is not o]
        new = dict(o, rest=qty, price=price, rate=self.rate)
        if self.short(new):
            self.orders = all_orders
            return "short"
        return self.place(new)

    def time(self, t):
        if self.clock > t:
            return "late"
        self.clock = t
        self.orders = [o for o in self.orders if o["end"] is None or o["end"] > t]
        return "ok"


class Model(before.Model):
    def __init__(self):
        self.now, self.saved = Market(), []

    def reply(self, line):
        name, *w = line.split(" ")
        if name == "rate":
            self.now.rate = int(w[0])
            return "ok"
        if name == "time":
            return self.now.time(int(w[0]))
        if name == "amend":
            return self.now.amend(*map(int, w))
        if name in ("buy", "sell"):
            return self.now.order(name == "buy", w[0], w[1], *map(int, w[2:]))
        return super().reply(line)


def check(app, lines):
    check_model(app, lines, Model())


def with_state(lines, names, shares):
    """After each command, everything is shown."""
    return [x for line in lines for x in [line] + state(names, shares)]


@shown
def test_example(app):
    lines = script("""
        deposit ann 100000
        grant bob kei 100
        sell bob kei 60 25
        sell bob kei 20 25 500
        sell bob kei 10 26
        amend 1 50 25
        amend 2 10 26
        book kei
        shares bob kei
        rate 100
        buy ann kei 55 25
        money ann
        begin
        time 500
        book kei
        amend 3 5 24
        shares ann kei
        rollback
        time 400
        time 399
        book kei
        buy ann kei 1 1 400
        amend 1 1 1
        rate 1001""")
    want = script("""
        ok
        ok
        1
        2
        3
        1
        2
        - 50@25
        100 30
        ok
        4 50@25
        98738 98612
        ok
        ok
        5@25 10@26
        3 5@25
        55 55
        ok
        ok
        late
        5@25 20@26
        late
        unknown
        error""")
    compare(lines, answers(app, lines), want)


@shown
def test_what_it_did_before(app):
    before.test_example(app)
    before.test_open_orders(app)


def test_wrong_commands(app):
    before.test_wrong_commands(app)
    bad = ["rate", "rate -1", "rate 1001", "rate 1 1", "rate x", "time", "time 0", "time 1000000000000001", "time 1 1", "time -5", "amend 1", "amend 1 1", "amend 1 0 1", "amend 1 1 0", "amend 1 1000000001 1",
           "amend 1 1 1000000001", "amend x 1 1", "amend 1 1 1 1", "buy ann kei 1 1 0", "buy ann kei 1 1 x", "buy ann kei 1 1 1000000000000001", "sell ann kei 1 1 1 1", "sell ann kei 1 1 "]
    model, lines, want = Model(), [], []
    for good in ["deposit ann 100", "buy ann kei 1 1 1000000000000000", "rate 0", "rate 1000", "rate 0037", "amend 0 1 1", "amend 1 1 1"]:
        lines.append(good)
        want.append(model.reply(good))
    for b in bad:
        lines += [b, "money ann", "book kei"]
        want += ["error", model.reply("money ann"), model.reply("book kei")]
    compare(lines, answers(app, lines), want)


def test_each_order_keeps_its_rate(app):
    lines = ["deposit ann 100000000", "deposit cat 100000000", "grant bob kei 100000"]
    lines += ["buy ann kei 100 997", "rate 1000", "buy ann kei 100 997", "rate 0", "buy cat kei 100 997", "rate 250", "buy cat kei 100 996"]
    # an order that sells pays nothing, whatever its rate is
    lines += ["sell bob kei 33 1", "rate 3", "sell bob kei 133 2", "sell bob kei 77 990", "cancel 3", "sell bob kei 50 996", "rate 999", "cancel 4", "sell bob kei 100 500", "rate 1", "buy ann kei 70 501"]
    check(app, with_state(lines, ["ann", "bob", "cat"], ["kei"]))


def test_amended_order_keeps_its_rate_or_not(app):
    lines = ["deposit ann 10000000", "grant bob kei 10000", "rate 500", "buy ann kei 100 999", "rate 20", "amend 1 90 999", "amend 1 91 999", "rate 700", "amend 1 91 999", "amend 1 91 998", "rate 0",
             "sell bob kei 1 1", "amend 1 1 998", "amend 1 1 1", "cancel 1"]
    check(app, with_state(lines, ["ann", "bob"], ["kei"]))


def test_amend_and_the_line(app):
    setup = ["deposit ann 10000000", "grant bob kei 1000", "grant eve kei 1000"] + [f"{'sell bob' if i % 2 else 'sell eve'} kei 10 50" for i in range(5)] + [f"buy ann kei 10 {p}" for p in (40, 40, 41, 40)]
    trade = ["buy ann kei 7 50", "buy ann kei 28 55", "sell bob kei 23 1"]
    for change in ("amend 1 9 50", "amend 1 10 50", "amend 1 11 50", "amend 3 5 50", "amend 3 5 49", "amend 3 5 51", "amend 5 1000 50", "amend 2 990 50", "amend 2 991 50", "amend 3 25 41", "amend 3 25 40", "amend 3 45 1",
                   "amend 6 10 40", "amend 6 1 40", "amend 6 11 40", "amend 7 10 41", "amend 8 10 40", "amend 7 25 50", "amend 7 55 60", "amend 7 250000 40", "amend 7 249000 40", "amend 10 1 1"):
        check(app, setup + with_state([change] + trade, ["ann", "bob", "eve"], ["kei"]))
        # an order that has traded in part, and one that is changed twice
        check(app, setup + ["buy ann kei 4 50", "sell bob kei 4 41", change, "book kei", change] + with_state(trade, ["ann", "bob", "eve"], ["kei"]))


def test_amend_with_just_enough(app):
    """What the old order holds back counts for the new one."""
    lines = ["deposit ann 10037", "buy ann kei 100 100", "money ann", "amend 1 101 100", "book kei", "money ann", "amend 1 50 200", "amend 1 50 201", "deposit ann 1", "amend 1 1 10001", "book kei", "money ann",
             "grant bob kei 50", "sell bob kei 50 20000", "amend 2 51 20000", "amend 2 51 30000", "amend 2 50 30000", "shares bob kei", "amend 2 50 100", "money ann", "money bob"]
    check(app, lines)


def test_an_order_that_trades_with_its_own_account_when_amended(app):
    lines = ["deposit ann 100000", "grant ann kei 100", "sell ann kei 60 100", "buy ann kei 80 90", "amend 2 70 100", "amend 2 5 101", "sell ann kei 10 200", "amend 3 40 100", "amend 3 40 101"]
    check(app, with_state(lines, ["ann"], ["kei"]))


def test_time(app):
    lines = ["deposit ann 1000000", "grant bob kei 1000", "grant bob go 1000", "buy ann kei 10 50 100", "buy ann kei 10 51 101", "buy ann kei 10 50", "sell bob kei 10 60 100", "sell bob kei 10 61 99", "sell bob go 7 60 100"]
    lines += ["buy ann go 1 5 1000000000000000", "time 98", "time 98", "time 97", "time 99", "buy ann kei 1 1 99", "buy ann kei 1 1 98", "buy ann kei 1 1 100", "buy ann kei 1000000 1000 99", "cancel 5", "cancel 4"]
    lines += ["sell bob kei 15 50 100", "time 100", "cancel 1", "amend 2 9 51", "amend 2 9 52", "time 101", "sell bob kei 1000 1 102", "sell bob kei 990 1 102", "time 1000000", "time 999999999999999", "time 1000000000000000"]
    check(app, with_state(lines, ["ann", "bob"], ["kei", "go"]))


def test_amended_order_still_ends(app):
    lines = ["deposit ann 1000000", "grant bob kei 100", "buy ann kei 10 50 100", "buy ann kei 10 50 200", "buy ann kei 10 50", "amend 1 5 50", "amend 2 20 50", "amend 3 20 51", "time 100", "time 200", "sell bob kei 1 51"]
    check(app, with_state(lines, ["ann", "bob"], ["kei"]))


def test_rollback_of_the_new_commands(app):
    setup = ["deposit ann 1000000", "grant bob kei 1000", "rate 50", "time 10"]
    setup += ["buy ann kei 10 50 100", "buy ann kei 10 50", "buy ann kei 10 50 200", "sell bob kei 10 60 100", "sell bob kei 10 60", "sell bob kei 10 60 200"]
    show = state(["ann", "bob"], ["kei"]) + ["time 10", "buy ann go 1000 7"]
    lines = list(setup)
    for change in (["rate 900"], ["time 100"], ["time 11"], ["amend 1 9 50"], ["amend 2 11 50"], ["amend 2 10 60"], ["amend 4 1 60"], ["amend 5 10 50"], ["amend 6 25 40"], ["amend 1 9 50", "time 100"],
                   ["rate 1000", "amend 1 10 51", "time 500"], ["rate 7", "buy ann kei 1 1 11", "time 11"]):
        lines += ["begin"] + change + show + ["rollback"] + show[:-2] + ["begin", "begin"] + change + ["commit"] + show + ["rollback"] + show[:-2]
    # then the lines at each price are still in order
    check(app, lines + ["buy ann kei 12 60", "sell bob kei 12 50", "time 100"] + show)


def random_commands(r, n):
    lines, clock = [], 0
    for line in before.random_commands(r, n, True):
        w, k = line.split(" "), r.random()
        if w[0] in ("buy", "sell") and k < 0.3:
            line += f" {max(1, clock + r.randint(0, 40))}"
        lines.append(line)
        if k < 0.25:
            lines.append(f"amend {r.randint(1, max(2, n // 4))} {r.randint(1, 60)} {r.randint(95, 105)}")
        elif k < 0.3:
            clock += r.randint(0, 15)
            lines.append(f"time {max(1, clock)}")
        elif k < 0.33:
            lines.append(f"rate {r.choice([0, 1, 37, 1000, r.randint(0, 1000)])}")
    return lines


def test_random_new_commands(app):
    r = random.Random(16)
    for i in range(60):
        check(app, random_commands(r, 40 + 10 * i))


def test_many_new_commands(app):
    r = random.Random(18)
    lines = [f"deposit p{i} 1000000000000" for i in range(2000)] + [f"grant p{i} s{i % 4} 1000000" for i in range(2000)]
    lines += [f"{'buy' if i % 2 else 'sell'} p{i % 2000} s{i % 2000 % 4} 10 {r.randint(1, 4000) if i % 2 else r.randint(6000, 9999)} {100 + i}" for i in range(20000)]
    want = ["ok"] * 4000 + [str(i + 1) for i in range(20000)]
    for i in range(2500):
        n = r.randint(12000, 20000)
        lines += [f"time {100 + i}", "begin", f"amend {n} {r.randint(1, 10)} 5000", "rollback"]
        want += ["ok", "ok", None, "ok"]
    got = answers(app, lines, seconds=20)
    compare(lines, got, [g if w is None else w for g, w in zip(got, want)] + want[len(got):])
