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

// 0.37 % of an amount of at most 10^18; amount * 37 would be too large.
func fee(amount int64) int64 {
	return amount/10000*37 + amount%10000*37/10000
}

func cost(qty, price int64) int64 {
	return qty*price + fee(qty*price)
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

func (m *market) trade(buy bool, who, share string, qty, price int64) string {
	if buy {
		if s := m.money[who]; s.all-s.held < cost(qty, price) {
			return "short"
		}
		m.pay(who, 0, cost(qty, price))
	} else {
		if s := m.holdings[holding{who, share}]; s.all-s.held < qty {
			return "short"
		}
		m.move(who, share, 0, qty)
	}
	m.numbers++
	reply := strconv.FormatInt(m.numbers, 10)
	b := m.books[share]
	mine, other := &b.sells, &b.buys
	if buy {
		mine, other = &b.buys, &b.sells
	}
	rest := qty
	for rest > 0 && len(*other) > 0 {
		o := &(*other)[len(*other)-1]
		if buy && o.price > price || !buy && o.price < price {
			break
		}
		n := min(rest, o.rest)
		if buy {
			m.settle(who, o.who, share, n, o.price, cost(rest, price)-cost(rest-n, price))
		} else {
			m.settle(o.who, who, share, n, o.price, cost(o.rest, o.price)-cost(o.rest-n, o.price))
		}
		reply += fmt.Sprintf(" %d@%d", n, o.price)
		rest -= n
		o.rest -= n
		if o.rest == 0 {
			*other = (*other)[:len(*other)-1]
		}
	}
	if rest > 0 {
		// before the older orders that are not worse
		i, _ := slices.BinarySearchFunc(*mine, price, func(o order, p int64) int {
			if buy && o.price < p || !buy && o.price > p {
				return -1
			}
			return 1
		})
		*mine = slices.Insert(*mine, i, order{m.numbers, who, rest, price})
	}
	m.books[share] = b
	return reply
}

// Moves the shares and the money of a trade; released is what the buyer's
// order no longer holds back.
func (m *market) settle(buyer, seller, share string, qty, price, released int64) {
	m.pay(buyer, -cost(qty, price), -released)
	m.pay(seller, qty*price, 0)
	m.fees += fee(qty * price)
	m.move(seller, share, -qty, -qty)
	m.move(buyer, share, qty, 0)
}

func (m *market) cancel(number int64) string {
	for share, b := range m.books {
		for _, side := range []*[]order{&b.buys, &b.sells} {
			i := slices.IndexFunc(*side, func(o order) bool { return o.number == number })
			if i < 0 {
				continue
			}
			o := (*side)[i]
			if side == &b.buys {
				m.pay(o.who, 0, -cost(o.rest, o.price))
			} else {
				m.move(o.who, share, 0, -o.rest)
			}
			*side = slices.Delete(*side, i, i+1)
			m.books[share] = b
			return "ok"
		}
	}
	return "unknown"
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
	case (w[0] == "buy" || w[0] == "sell") && len(w) == 5:
		qty, ok := inRange(w[3], 1e9)
		price, ok2 := inRange(w[4], 1e9)
		if ok && ok2 && isName(w[1]) && isName(w[2]) {
			return m.trade(w[0] == "buy", w[1], w[2], qty, price)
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
	a := app{now: &market{money: map[string]stock{}, holdings: map[holding]stock{}, books: map[string]book{}}}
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
