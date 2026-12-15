package main

import (
	"fmt"
	"strconv"
)

func main() {
	m := map[string]int{}
	for i := 0; i < 2000000; i++ {
		k := "w" + strconv.Itoa(i%200000)
		if n, ok := m[k]; ok {
			if n < 1000000000 {
				m[k] = n + 1
			}
		} else {
			m[k] = 1
		}
	}
	im := map[int]int{}
	for j := 0; j < 1000000; j++ {
		im[j*7919%1000003] = j
	}
	hits := 0
	for j := 0; j < 1000000; j++ {
		if _, ok := im[j]; ok {
			hits++
		}
		if j%2 == 0 {
			delete(im, j)
		}
	}
	fmt.Println(len(m))
	fmt.Println(m["w12345"])
	fmt.Println(hits)
	fmt.Println(len(im))
}
