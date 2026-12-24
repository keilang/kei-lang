package main

import "fmt"

type Node struct{ out []int }

type Graph struct{ nodes []Node }

// n nodes in a ring, with d more edges each to nodes far away.
func build(n, d int) Graph {
	nodes := make([]Node, n)
	for u := range nodes {
		out := []int{(u + 1) % n}
		for k := range d {
			out = append(out, (u*7919+k*104729+17)%n)
		}
		nodes[u] = Node{out}
	}
	return Graph{nodes}
}

type Search struct {
	dist      []int
	seen, far int
}

func search(g Graph, from int) Search {
	n := len(g.nodes)
	dist := make([]int, n)
	for i := range dist {
		dist[i] = -1
	}
	queue := make([]int, n)
	dist[from] = 0
	queue[0] = from
	head, tail, far := 0, 1, 0
	for head < tail {
		u := queue[head]
		head++
		d := dist[u]
		far = d
		for _, v := range g.nodes[u].out {
			if dist[v] < 0 {
				dist[v] = d + 1
				queue[tail] = v
				tail++
			}
		}
	}
	return Search{dist, tail, far}
}

func main() {
	g := build(20000, 4)
	best := search(g, 0)
	seen := 0
	for i := 1; i < 400; i++ {
		s := search(g, i*37%20000)
		if s.far > best.far {
			best = s
		}
		seen += s.seen
	}
	fmt.Println(seen)
	fmt.Println(best.far)
	fmt.Println(best.dist[19999])
}
