package main

import (
	"fmt"
	"slices"
	"strconv"
)

type Doc struct {
	lines  []string
	cursor int
}

// The last 100 versions, in a ring.
type Editor struct {
	doc        Doc
	past       []Doc
	next, kept int
}

func (e *Editor) edit(at int, text string) {
	e.past[e.next] = e.doc
	e.next = (e.next + 1) % len(e.past)
	if e.kept < len(e.past) {
		e.kept++
	}
	e.doc.lines = slices.Clone(e.doc.lines)
	e.doc.lines[at] = text
	e.doc.cursor = at
}

func (e *Editor) undo() {
	if e.kept == 0 {
		return
	}
	if e.next == 0 {
		e.next = len(e.past)
	}
	e.next--
	e.kept--
	e.doc = e.past[e.next]
}

func size(d Doc) int {
	n := 0
	for _, s := range d.lines {
		if n < 1000000000000 && len(s) < 1000000 {
			n += len(s)
		}
	}
	return n
}

func main() {
	empty := Doc{lines: slices.Repeat([]string{"a line of text"}, 2000)}
	e := Editor{doc: empty, past: slices.Repeat([]Doc{empty}, 100)}
	sum := 0
	for i := range 200000 {
		if i%4 == 3 {
			e.undo()
		} else {
			e.edit(i*7919%2000, "line "+strconv.Itoa(i))
		}
		sum += e.doc.cursor
	}
	fmt.Println(size(e.doc))
	fmt.Println(sum)
}
