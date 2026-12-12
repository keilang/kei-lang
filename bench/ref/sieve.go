package main

import "fmt"

func countPrimes(n int) int {
	sv := make([]bool, n)
	for i := range sv {
		sv[i] = true
	}
	count := 0
	for i := 2; i < n; i++ {
		if sv[i] {
			count++
			for j := i * 2; j < n; j += i {
				sv[j] = false
			}
		}
	}
	return count
}

func main() {
	total := 0
	for r := 0; r < 20; r++ {
		total += countPrimes(5000000)
	}
	fmt.Println(total)
}
