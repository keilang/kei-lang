// Trades shares. The whole market is one value that `begin` copies.
package main

import (
	"bufio"
	"fmt"
	"io"
	"maps"
	"os"
	"slices"
	"strconv"
	"strings"
)

const most = 1_000_000_000_000_000_000

type stock struct{ all, held int64 }

type order struct {
	number      int64
	who         string
	rest, price int64
	rate        int64 // of the fee, in hundredths of a percent
	end         int64 // the time when it ends, or 0
}

// Both sides in the order in which they trade, the next one last.
type book struct {
	buys, sells []order
	shares      int64
}

type holding struct{ who, share string }

type market struct {
	money    map[string]stock
	holdings map[holding]stock
	books    map[string]book
	total    int64 // of all money, with the fees
	fees     int64
	numbers  int64
	rate     int64
	clock    int64
}

func (m *market) copy() *market {
	c := *m
	c.money = maps.Clone(m.money)
	c.holdings = maps.Clone(m.holdings)
	c.books = maps.Clone(m.books)
	for s, b := range c.books {
		b.buys, b.sells = slices.Clone(b.buys), slices.Clone(b.sells)
		c.books[s] = b
	}
	return &c
}

// Of an amount of at most 10^18; amount * rate would be too large.
func fee(amount, rate int64) int64 {
	return amount/10000*rate + amount%10000*rate/10000
}

func cost(qty, price, rate int64) int64 {
	return qty*price + fee(qty*price, rate)
}

// What the order holds back when n are left of it.
func (o order) holds(buy bool, n int64) int64 {
	if buy {
		return cost(n, o.price, o.rate)
	}
	return n
}

func (m *market) pay(who string, all, held int64) {
	s := m.money[who]
	m.money[who] = stock{s.all + all, s.held + held}
}

func (m *market) move(who, share string, all, held int64) {
	k := holding{who, share}
	s := m.holdings[k]
	m.holdings[k] = stock{s.all + all, s.held + held}
}

func (m *market) hold(buy bool, who, share string, n int64) {
	if buy {
		m.pay(who, 0, n)
	} else {
		m.move(who, share, 0, n)
	}
}

func (m *market) free(buy bool, who, share string) int64 {
	s := m.holdings[holding{who, share}]
	if buy {
		s = m.money[who]
	}
	return s.all - s.held
}

func (m *market) order(buy bool, share string, o order) string {
	if o.end != 0 && o.end <= m.clock {
		return "late"
	}
	o.rate = m.rate
	if m.free(buy, o.who, share) < o.holds(buy, o.rest) {
		return "short"
	}
	m.numbers++
	o.number = m.numbers
	return m.trade(buy, share, o)
}

// Trades with the other side and leaves the rest open. There is enough free.
func (m *market) trade(buy bool, share string, o order) string {
	m.hold(buy, o.who, share, o.holds(buy, o.rest))
	reply := strconv.FormatInt(o.number, 10)
	b := m.books[share]
	mine, other := &b.sells, &b.buys
	if buy {
		mine, other = &b.buys, &b.sells
	}
	for o.rest > 0 && len(*other) > 0 {
		x := &(*other)[len(*other)-1]
		if buy && x.price > o.price || !buy && x.price < o.price {
			break
		}
		n := min(o.rest, x.rest)
		if buy {
			m.settle(&o, x, share, n, x.price)
		} else {
			m.settle(x, &o, share, n, x.price)
		}
		reply += fmt.Sprintf(" %d@%d", n, x.price)
		if x.rest == 0 {
			*other = (*other)[:len(*other)-1]
		}
	}
	if o.rest > 0 {
		// before the older orders that are not worse
		i, _ := slices.BinarySearchFunc(*mine, o.price, func(x order, p int64) int {
			if buy && x.price < p || !buy && x.price > p {
				return -1
			}
			return 1
		})
		*mine = slices.Insert(*mine, i, o)
	}
	m.books[share] = b
	return reply
}

// Moves the shares and the money of a trade between two orders.
func (m *market) settle(buy, sell *order, share string, qty, price int64) {
	m.pay(buy.who, -cost(qty, price, buy.rate), buy.holds(true, buy.rest-qty)-buy.holds(true, buy.rest))
	m.pay(sell.who, qty*price, 0)
	m.fees += fee(qty*price, buy.rate)
	m.move(sell.who, share, -qty, -qty)
	m.move(buy.who, share, qty, 0)
	buy.rest -= qty
	sell.rest -= qty
}

// Calls f for each side of each book, until it returns true, and keeps the
// side that f returns.
func (m *market) sides(f func(buy bool, share string, side []order) ([]order, bool)) bool {
	for share, b := range m.books {
		var done bool
		if b.buys, done = f(true, share, b.buys); !done {
			b.sells, done = f(false, share, b.sells)
		}
		m.books[share] = b
		if done {
			return true
		}
	}
	return false
}

func (m *market) cancel(number int64) string {
	found := m.sides(func(buy bool, share string, side []order) ([]order, bool) {
		i := slices.IndexFunc(side, func(o order) bool { return o.number == number })
		if i < 0 {
			return side, false
		}
		m.hold(buy, side[i].who, share, -side[i].holds(buy, side[i].rest))
		return slices.Delete(side, i, i+1), true
	})
	if found {
		return "ok"
	}
	return "unknown"
}

func (m *market) amend(number, qty, price int64) string {
	reply := "unknown"
	var again func() string
	m.sides(func(buy bool, share string, side []order) ([]order, bool) {
		i := slices.IndexFunc(side, func(o order) bool { return o.number == number })
		if i < 0 {
			return side, false
		}
		o := side[i]
		held := o.holds(buy, o.rest)
		if price == o.price && qty <= o.rest {
			m.hold(buy, o.who, share, o.holds(buy, qty)-held)
			side[i].rest = qty
			reply = strconv.FormatInt(number, 10)
			return side, true
		}
		o.rest, o.price, o.rate = qty, price, m.rate
		if m.free(buy, o.who, share)+held < o.holds(buy, qty) {
			reply = "short"
			return side, true
		}
		m.hold(buy, o.who, share, -held)
		again = func() string { return m.trade(buy, share, o) }
		return slices.Delete(side, i, i+1), true
	})
	if again != nil {
		return again()
	}
	return reply
}

func (m *market) time(t int64) string {
	if t < m.clock {
		return "late"
	}
	m.clock = t
	m.sides(func(buy bool, share string, side []order) ([]order, bool) {
		return slices.DeleteFunc(side, func(o order) bool {
			ends := o.end != 0 && o.end <= t
			if ends {
				m.hold(buy, o.who, share, -o.holds(buy, o.rest))
			}
			return ends
		}), false
	})
	return "ok"
}

func best(side []order) string {
	if len(side) == 0 {
		return "-"
	}
	price, qty := side[len(side)-1].price, int64(0)
	for i := len(side) - 1; i >= 0 && side[i].price == price; i-- {
		qty += side[i].rest
	}
	return fmt.Sprintf("%d@%d", qty, price)
}

func isName(s string) bool {
	for i := 0; i < len(s); i++ {
		c := s[i]
		if (c < 'a' || c > 'z') && (c < 'A' || c > 'Z') && (c < '0' || c > '9') {
			return false
		}
	}
	return len(s) >= 1 && len(s) <= 16
}

func number(s string) (int64, bool) {
	if len(s) < 1 || len(s) > 16 {
		return 0, false
	}
	n := int64(0)
	for i := 0; i < len(s); i++ {
		if s[i] < '0' || s[i] > '9' {
			return 0, false
		}
		n = n*10 + int64(s[i]-'0')
	}
	return n, true
}

func inRange(s string, hi int64) (int64, bool) {
	n, ok := number(s)
	return n, ok && n >= 1 && n <= hi
}

type app struct {
	now   *market
	saved []*market
}

func (a *app) reply(line string) string {
	w := strings.Split(line, " ")
	m := a.now
	switch {
	case w[0] == "deposit" && len(w) == 3:
		if n, ok := inRange(w[2], 1e15); ok && isName(w[1]) {
			if m.total+n > most {
				return "limit"
			}
			m.total += n
			m.pay(w[1], n, 0)
			return "ok"
		}
	case w[0] == "grant" && len(w) == 4:
		if n, ok := inRange(w[3], 1e9); ok && isName(w[1]) && isName(w[2]) {
			b := m.books[w[2]]
			if b.shares+n > most {
				return "limit"
			}
			b.shares += n
			m.books[w[2]] = b
			m.move(w[1], w[2], n, 0)
			return "ok"
		}
	case (w[0] == "buy" || w[0] == "sell") && (len(w) == 5 || len(w) == 6):
		qty, ok := inRange(w[3], 1e9)
		price, ok2 := inRange(w[4], 1e9)
		end, ok3 := int64(0), true
		if len(w) == 6 {
			end, ok3 = inRange(w[5], 1e15)
		}
		if ok && ok2 && ok3 && isName(w[1]) && isName(w[2]) {
			return m.order(w[0] == "buy", w[2], order{who: w[1], rest: qty, price: price, end: end})
		}
	case w[0] == "amend" && len(w) == 4:
		n, ok := number(w[1])
		qty, ok2 := inRange(w[2], 1e9)
		price, ok3 := inRange(w[3], 1e9)
		if ok && ok2 && ok3 {
			return m.amend(n, qty, price)
		}
	case w[0] == "time" && len(w) == 2:
		if t, ok := inRange(w[1], 1e15); ok {
			return m.time(t)
		}
	case w[0] == "rate" && len(w) == 2:
		if n, ok := number(w[1]); ok && n <= 1000 {
			m.rate = n
			return "ok"
		}
	case w[0] == "cancel" && len(w) == 2:
		if n, ok := number(w[1]); ok {
			return m.cancel(n)
		}
	case w[0] == "money" && len(w) == 2 && isName(w[1]):
		s := m.money[w[1]]
		return fmt.Sprint(s.all, s.all-s.held)
	case w[0] == "shares" && len(w) == 3 && isName(w[1]) && isName(w[2]):
		s := m.holdings[holding{w[1], w[2]}]
		return fmt.Sprint(s.all, s.all-s.held)
	case w[0] == "book" && len(w) == 2 && isName(w[1]):
		b := m.books[w[1]]
		return best(b.buys) + " " + best(b.sells)
	case line == "fees":
		return strconv.FormatInt(m.fees, 10)
	case line == "begin":
		if len(a.saved) == 100 {
			return "limit"
		}
		a.saved = append(a.saved, m.copy())
		return "ok"
	case line == "commit" || line == "rollback":
		if len(a.saved) == 0 {
			return "none"
		}
		if line == "rollback" {
			a.now = a.saved[len(a.saved)-1]
		}
		a.saved = a.saved[:len(a.saved)-1]
		return "ok"
	}
	return "error"
}

func main() {
	a := app{now: &market{money: map[string]stock{}, holdings: map[holding]stock{}, books: map[string]book{}, rate: 37}}
	in, out := bufio.NewReader(os.Stdin), bufio.NewWriter(os.Stdout)
	for {
		line, err := in.ReadString('\n')
		if line != "" {
			fmt.Fprintln(out, a.reply(strings.TrimSuffix(line, "\n")))
		}
		if in.Buffered() == 0 {
			out.Flush()
		}
		if err == io.EOF {
			return
		}
	}
}
