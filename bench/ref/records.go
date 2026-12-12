package main

import "fmt"

type Acct struct{ id, bal int }

func total(xs []Acct) int {
	s := 0
	for i := range xs {
		b := xs[i].bal
		if b > -1000000000 && b < 1000000000 && s > -1000000000000 && s < 1000000000000 {
			s += b
		}
	}
	return s
}

func main() {
	n := 100000
	var xs []Acct
	for i := 0; i < n; i++ {
		xs = append(xs, Acct{i, i % 100})
	}
	acc := 0
	for r := 0; r < 2000; r++ {
		for k := range xs {
			a := xs[k]
			if a.bal < 1000000 {
				a.bal++
			}
			xs[k] = a
		}
		t := total(xs)
		if acc < 1000000000000 && acc > -1000000000000 && t > -1000000000000 && t < 1000000000000 {
			acc += t
		}
	}
	fmt.Println(acc)
}
