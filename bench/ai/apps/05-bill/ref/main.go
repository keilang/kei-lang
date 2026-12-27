package main

import (
	"bufio"
	"fmt"
	"math/big"
	"os"
	"sort"
	"strings"
)

var decimals = map[string]int{"JPY": 0, "USD": 2, "KWD": 3}

var one = big.NewInt(1)

func power(n int) *big.Int {
	return new(big.Int).Exp(big.NewInt(10), big.NewInt(int64(n)), nil)
}

// number reads a NUMBER as an integer of millionths.
func number(s string, signed bool) (*big.Int, bool) {
	negative := signed && strings.HasPrefix(s, "-")
	if negative {
		s = s[1:]
	}
	whole, rest, point := strings.Cut(s, ".")
	if len(whole) < 1 || len(whole) > 12 || len(rest) > 6 || point && rest == "" {
		return nil, false
	}
	for _, c := range []byte(whole + rest) {
		if c < '0' || c > '9' {
			return nil, false
		}
	}
	n, _ := new(big.Int).SetString(whole+rest+strings.Repeat("0", 6-len(rest)), 10)
	if negative {
		n.Neg(n)
	}
	return n, true
}

func percent(s string) (*big.Int, bool) {
	n, ok := number(s, false)
	return n, ok && n.Cmp(big.NewInt(100_000_000)) <= 0
}

// money reads an amount in units of a currency.
func money(s string, places int, signed bool) (*big.Int, bool) {
	n, ok := number(s, signed)
	_, rest, _ := strings.Cut(s, ".")
	if !ok || len(rest) > places {
		return nil, false
	}
	return n.Quo(n, power(6-places)), true
}

// divide is a / b, rounded; b is positive.
func divide(a, b *big.Int, mode string) *big.Int {
	q, r := new(big.Int).QuoRem(a, b, new(big.Int))
	half := new(big.Int).Lsh(r.Abs(r), 1).Cmp(b)
	if mode == "half-up" && half >= 0 || mode == "half-even" && (half > 0 || half == 0 && q.Bit(0) == 1) {
		if a.Sign() < 0 {
			return q.Sub(q, one)
		}
		return q.Add(q, one)
	}
	return q
}

func amount(n *big.Int, places int) string {
	s := new(big.Int).Abs(n).String()
	if places > 0 {
		if len(s) <= places {
			s = strings.Repeat("0", places+1-len(s)) + s
		}
		s = s[:len(s)-places] + "." + s[len(s)-places:]
	}
	if n.Sign() < 0 {
		return "-" + s
	}
	return s
}

type bill struct {
	places int
	mode   string
	sums   map[int64]*big.Int // of each rate in millionths, in 10^-20
}

func (b *bill) item(args []string) bool {
	if len(args) != 3 && len(args) != 4 {
		return false
	}
	quantity, ok1 := number(args[0], false)
	price, ok2 := number(args[1], true)
	rate, ok3 := percent(args[2])
	discount, ok4 := new(big.Int), true
	if len(args) == 4 {
		discount, ok4 = percent(args[3])
	}
	if !ok1 || !ok2 || !ok3 || !ok4 {
		return false
	}
	cost := new(big.Int).Mul(quantity, price)
	cost.Mul(cost, discount.Sub(big.NewInt(100_000_000), discount))
	key := rate.Int64()
	if b.sums[key] == nil {
		b.sums[key] = new(big.Int)
	}
	b.sums[key].Add(b.sums[key], cost)
	return true
}

func (b *bill) end(out *strings.Builder) {
	var rates []int64
	for r := range b.sums {
		rates = append(rates, r)
	}
	sort.Slice(rates, func(i, j int) bool { return rates[i] < rates[j] })
	total := new(big.Int)
	for _, r := range rates {
		net := divide(b.sums[r], power(20-b.places), b.mode)
		tax := divide(new(big.Int).Mul(b.sums[r], big.NewInt(r)), power(28-b.places), b.mode)
		total.Add(total, net).Add(total, tax)
		rate := strings.TrimRight(strings.TrimRight(fmt.Sprintf("%d.%06d", r/1_000_000, r%1_000_000), "0"), ".")
		fmt.Fprintf(out, "tax %s %s %s\n", rate, amount(net, b.places), amount(tax, b.places))
	}
	fmt.Fprintf(out, "total %s\n", amount(total, b.places))
}

func split(args []string, out *strings.Builder) bool {
	if len(args) < 3 || len(args) > 1002 {
		return false
	}
	places, ok := decimals[args[0]]
	if !ok {
		return false
	}
	whole, ok := money(args[1], places, true)
	if !ok {
		return false
	}
	negative := whole.Sign() < 0
	whole.Abs(whole)
	var weights []*big.Int
	sum := new(big.Int)
	for _, a := range args[2:] {
		w, ok := number(a, false)
		if !ok {
			return false
		}
		weights = append(weights, w)
		sum.Add(sum, w)
	}
	if sum.Sign() == 0 {
		return false
	}
	left := new(big.Int).Set(whole)
	var shares, lost []*big.Int
	var order []int
	for i, w := range weights {
		q, r := new(big.Int).QuoRem(w.Mul(w, whole), sum, new(big.Int))
		shares, lost, order = append(shares, q), append(lost, r), append(order, i)
		left.Sub(left, q)
	}
	sort.SliceStable(order, func(i, j int) bool { return lost[order[i]].Cmp(lost[order[j]]) > 0 })
	for _, i := range order[:left.Int64()] {
		shares[i].Add(shares[i], one)
	}
	out.WriteString("split")
	for _, s := range shares {
		if negative {
			s.Neg(s)
		}
		out.WriteString(" " + amount(s, places))
	}
	out.WriteString("\n")
	return true
}

func savings(args []string, out *strings.Builder) bool {
	if len(args) != 5 {
		return false
	}
	places, ok1 := decimals[args[0]]
	ok2 := isMode(args[1])
	if !ok1 || !ok2 {
		return false
	}
	start, ok1 := money(args[2], places, false)
	rate, ok2 := percent(args[3])
	months, ok3 := number(args[4], false)
	if !ok1 || !ok2 || !ok3 || strings.Contains(args[4], ".") {
		return false
	}
	n := months.Int64() / 1_000_000
	if n < 1 || n > 1200 {
		return false
	}
	balance := new(big.Int).Set(start)
	for ; n > 0; n-- {
		balance.Add(balance, divide(new(big.Int).Mul(balance, rate), big.NewInt(1_200_000_000), args[1]))
	}
	fmt.Fprintf(out, "savings %s %s\n", amount(balance, places), amount(new(big.Int).Sub(balance, start), places))
	return true
}

func isMode(s string) bool {
	return s == "down" || s == "half-up" || s == "half-even"
}

func main() {
	f, err := os.Open(os.Args[1])
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
	var out strings.Builder
	var open *bill
	lines := bufio.NewScanner(f)
	lines.Buffer(nil, 1<<26)
	n := 0
	bad := func() {
		fmt.Fprintf(os.Stderr, "line %d\n", n)
		os.Exit(2)
	}
	for lines.Scan() {
		n++
		line := lines.Text()
		if line == "" || line[0] == '#' {
			continue
		}
		args := strings.Split(line, " ")
		word, args := args[0], args[1:]
		ok := false
		switch {
		case open != nil && word == "item":
			ok = open.item(args)
		case open != nil && word == "end" && len(args) == 0:
			open.end(&out)
			open, ok = nil, true
		case open != nil:
		case word == "invoice" && len(args) == 2 && isMode(args[1]):
			var places int
			places, ok = decimals[args[0]]
			open = &bill{places, args[1], map[int64]*big.Int{}}
		case word == "split":
			ok = split(args, &out)
		case word == "savings":
			ok = savings(args, &out)
		}
		if !ok {
			bad()
		}
	}
	if open != nil {
		n++
		bad()
	}
	os.Stdout.WriteString(out.String())
}
