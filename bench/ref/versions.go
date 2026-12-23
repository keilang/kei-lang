package main

import "fmt"

type Tree struct {
	l *Tree
	v int
	r *Tree
}

func insert(t *Tree, v int) *Tree {
	switch {
	case t == nil:
		return &Tree{nil, v, nil}
	case v < t.v:
		return &Tree{insert(t.l, v), t.v, t.r}
	case v > t.v:
		return &Tree{t.l, t.v, insert(t.r, v)}
	}
	return t
}

func has(t *Tree, v int) bool {
	if t == nil {
		return false
	}
	if v < t.v {
		return has(t.l, v)
	}
	return v == t.v || has(t.r, v)
}

func main() {
	versions := []*Tree{nil}
	for i := range 50000 {
		versions = append(versions, insert(versions[i], i*7919%50021))
	}
	hits := 0
	for i := range 300000 {
		if has(versions[i*31%50001], i*17%50021) {
			hits++
		}
	}
	fmt.Println(hits)
}
