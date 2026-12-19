package main

import "fmt"

type Node struct{ l, r *Node }

func make_(depth int) *Node {
	if depth == 0 {
		return &Node{}
	}
	return &Node{make_(depth - 1), make_(depth - 1)}
}

func count(t *Node) int {
	if t == nil {
		return 0
	}
	n := 1 + count(t.l) + count(t.r)
	if n > 1000000000 {
		return 1000000000
	}
	return n
}

func main() {
	longLived := make_(16)
	total, iters := 0, 32768
	for d := 4; d <= 16; d += 2 {
		sum := 0
		for i := 0; i < iters; i++ {
			n := count(make_(d))
			if sum <= 1000000000-n {
				sum += n
			}
		}
		fmt.Println(sum)
		if total <= 999000000000 {
			total += sum
		}
		iters /= 4
	}
	fmt.Println(count(longLived))
	fmt.Println(total)
}
