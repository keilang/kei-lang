package main

import (
	"fmt"
	"strconv"
)

func countByte(s []byte, b byte) int {
	c := 0
	for _, x := range s {
		if x == b {
			c++
		}
	}
	return c
}

func main() {
	total := 0
	for r := 0; r < 200; r++ {
		var s []byte
		for i := 0; i < 200000; i++ {
			s = strconv.AppendInt(s, int64(i), 10)
			s = append(s, ',')
		}
		c := countByte(s, ',')
		if total < 1000000000 && c < 1000000000 {
			total += c
		}
	}
	fmt.Println(total)
}
