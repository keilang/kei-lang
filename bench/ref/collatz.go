package main

import "fmt"

func steps(start int) int {
	x, n := start, 0
	for x != 1 && n < 10000 {
		if x%2 == 0 {
			x = x / 2
		} else if x < 1000000000000000 {
			x = 3*x + 1
		} else {
			return n
		}
		n++
	}
	return n
}

func main() {
	best, arg := 0, 1
	for i := 1; i < 3000000; i++ {
		if s := steps(i); s > best {
			best, arg = s, i
		}
	}
	fmt.Println(arg)
	fmt.Println(best)
}
