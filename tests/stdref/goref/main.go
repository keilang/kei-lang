// The reference for tests/stdref: Go's path and time packages. Each line of
// standard input is processed in the mode given as the first argument, and
// the answers are printed in the same format as tests/stdref/kei.
package main

import (
	"bufio"
	"fmt"
	"os"
	"path"
	"path/filepath"
	"strconv"
	"strings"
	"time"
)

func local(p string) string {
	if p == "" || strings.HasPrefix(p, "/") || !filepath.IsLocal(p) {
		return "-"
	}
	return path.Clean(p)
}

func main() {
	mode := os.Args[1]
	in := bufio.NewScanner(os.Stdin)
	in.Buffer(make([]byte, 1<<20), 1<<20)
	out := bufio.NewWriter(os.Stdout)
	defer out.Flush()
	for in.Scan() {
		line := in.Text()
		switch mode {
		case "path":
			fmt.Fprintf(out, "%s|%s|%s|%s|%s|%s\n", path.Clean(line), path.Base(line), path.Dir(line), path.Ext(line), path.Join(line, "x/../y"), local(line))
		case "time":
			t, _ := strconv.ParseInt(line, 10, 64)
			u := time.Unix(t, 0).UTC()
			fmt.Fprintf(out, "%s|%d\n", u.Format("2006-01-02T15:04:05Z"), int(u.Weekday()))
		case "parse":
			t, err := time.Parse(time.RFC3339, line)
			if err != nil {
				fmt.Fprintln(out, "error")
			} else {
				fmt.Fprintln(out, t.Unix())
			}
		}
	}
}
