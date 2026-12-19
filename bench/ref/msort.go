package main

import "fmt"

func main() {
	n, check := 1000000, 0
	for round := 0; round < 5; round++ {
		a, b := make([]int, n), make([]int, n)
		x := 12345 + round
		for i := range a {
			x = (x*1103515245 + 12345) % 2147483648
			a[i] = x
		}
		for w := 1; w < n; w *= 2 {
			for lo := 0; lo < n; {
				mid, hi := min(lo+w, n), min(lo+2*w, n)
				p, q := lo, mid
				for k := lo; k < hi; k++ {
					if q >= hi || (p < mid && a[p] <= a[q]) {
						b[k] = a[p]
						p++
					} else {
						b[k] = a[q]
						q++
					}
				}
				lo = hi
			}
			a, b = b, a
		}
		ok := true
		for i := 1; i < n; i++ {
			if a[i-1] > a[i] {
				ok = false
			}
		}
		if v := a[n/2]; ok && v >= 0 {
			check = (check + v%1000000007) % 1000000007
		}
	}
	fmt.Println(check)
}
