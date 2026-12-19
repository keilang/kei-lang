package main

import (
	"bufio"
	"bytes"
	"fmt"
	"net/http"
	"strconv"
	"strings"
)

func request(i int) string {
	return "GET /users/" + strconv.Itoa(i%1000) + "/posts?page=" + strconv.Itoa(i%7) + "&sort=new HTTP/1.1\r\n" +
		"Host: example.com\r\nUser-Agent: bench/1.0\r\nAccept: application/json\r\n" +
		"Accept-Encoding: gzip, deflate\r\nCookie: session=abc" + strconv.Itoa(i) + "\r\nConnection: keep-alive\r\n\r\n"
}

// The captures of a pattern like /users/:id/posts, or nil.
func route(pattern, path string) []string {
	ps, xs := strings.Split(strings.Trim(pattern, "/"), "/"), strings.Split(strings.Trim(path, "/"), "/")
	if len(ps) != len(xs) {
		return nil
	}
	caps := []string{}
	for i, p := range ps {
		if strings.HasPrefix(p, ":") {
			caps = append(caps, xs[i])
		} else if p != xs[i] {
			return nil
		}
	}
	return caps
}

func main() {
	var reqs []string
	for i := 0; i < 1000; i++ {
		reqs = append(reqs, request(i))
	}
	matched, pages, size := 0, 0, 0
	for n := 0; n < 300000; n++ {
		r, err := http.ReadRequest(bufio.NewReader(strings.NewReader(reqs[n%1000])))
		if err != nil {
			continue
		}
		caps := route("/users/:id/posts", r.URL.Path)
		if caps == nil {
			continue
		}
		matched++
		page := r.URL.Query().Get("page")
		if page == "" {
			page = "1"
		}
		if len(page) == 1 && page[0] >= '0' && page[0] <= '9' {
			pages += int(page[0] - '0')
		}
		keep := "false"
		if !r.Close {
			keep = "true"
		}
		body := `{"user":"` + caps[0] + `","page":` + page + `,"keep":` + keep + `}`
		var b bytes.Buffer
		b.WriteString("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: ")
		b.WriteString(strconv.Itoa(len(body)))
		b.WriteString("\r\n")
		if r.Close {
			b.WriteString("connection: close\r\n")
		}
		b.WriteString("\r\n")
		b.WriteString(body)
		size += b.Len()
	}
	fmt.Println(matched)
	fmt.Println(pages)
	fmt.Println(size)
}
