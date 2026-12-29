// The reference in Go: a goroutine for each URL, and a semaphore for LIMIT.
package main

import (
	"bufio"
	"context"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"os"
	"os/signal"
	"regexp"
	"strconv"
	"strings"
	"syscall"
	"time"
)

var form = regexp.MustCompile(`^http://127\.0\.0\.1:([0-9]{1,5})/[!-~]*$`)

func usage() {
	fmt.Fprintln(os.Stderr, "usage: fetch LIMIT TIMEOUT_MS TOTAL_MS FILE")
	os.Exit(2)
}

func number(s string, lo, hi int) int {
	n, err := strconv.Atoi(s)
	if err != nil || n < lo || n > hi {
		usage()
	}
	return n
}

// attempt gets a URL once: its line, and whether to try again.
func attempt(ctx context.Context, client *http.Client, url string, timeout time.Duration) (string, bool) {
	one, cancel := context.WithTimeout(ctx, timeout)
	defer cancel()
	line, status, err := get(one, client, url)
	if ctx.Err() != nil {
		return "canceled", false
	}
	var late net.Error
	if err != nil && (one.Err() != nil || errors.As(err, &late) && late.Timeout()) {
		return "timeout", false
	}
	if err != nil {
		return "failed", true
	}
	return line, status == 503
}

func get(ctx context.Context, client *http.Client, url string) (string, int, error) {
	req, err := http.NewRequestWithContext(ctx, "GET", url, nil)
	if err != nil {
		return "", 0, err
	}
	req.Close = true
	resp, err := client.Do(req)
	if err != nil {
		return "", 0, err
	}
	defer resp.Body.Close()
	var n int64
	var sum uint32
	buf := make([]byte, 32768)
	for {
		k, err := resp.Body.Read(buf)
		for _, b := range buf[:k] {
			sum += uint32(b)
		}
		n += int64(k)
		if err == io.EOF {
			return fmt.Sprintf("%d %d %d", resp.StatusCode, n, sum), resp.StatusCode, nil
		}
		if err != nil {
			return "", 0, err
		}
	}
}

// fetch gets a URL. The caller has taken a place for the first attempt.
func fetch(ctx context.Context, client *http.Client, places chan struct{}, url string, timeout time.Duration) string {
	for i := 1; ; i++ {
		line, again := attempt(ctx, client, url, timeout)
		<-places
		if !again || i == 3 {
			return line
		}
		select {
		case <-ctx.Done():
			return "canceled"
		case <-time.After(time.Duration(i) * 100 * time.Millisecond):
		}
		select {
		case <-ctx.Done():
			return "canceled"
		case places <- struct{}{}:
		}
	}
}

func main() {
	if len(os.Args) != 5 {
		usage()
	}
	limit := number(os.Args[1], 1, 1000)
	timeout := time.Duration(number(os.Args[2], 1, 1<<31)) * time.Millisecond
	total := time.Duration(number(os.Args[3], 1, 1<<31)) * time.Millisecond
	ctx, stop := signal.NotifyContext(context.Background(), syscall.SIGTERM)
	defer stop()
	ctx, cancel := context.WithTimeout(ctx, total)
	defer cancel()
	data, err := os.ReadFile(os.Args[4])
	if err != nil {
		usage()
	}
	var urls []string
	if len(data) > 0 {
		urls = strings.Split(strings.TrimSuffix(string(data), "\n"), "\n")
	}
	for _, u := range urls {
		m := form.FindStringSubmatch(u)
		if m == nil {
			usage()
		}
		number(m[1], 1, 65535)
	}
	client := &http.Client{
		Transport:     &http.Transport{DisableKeepAlives: true, DisableCompression: true, ReadBufferSize: 4096, MaxResponseHeaderBytes: 1 << 16},
		CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse },
	}
	places := make(chan struct{}, limit)
	lines := make([]chan string, len(urls))
	for i := range urls {
		lines[i] = make(chan string, 1)
	}
	go func() {
		for i := range urls {
			select {
			case <-ctx.Done():
				lines[i] <- "canceled"
			case places <- struct{}{}:
				go func() { lines[i] <- fetch(ctx, client, places, urls[i], timeout) }()
			}
		}
	}()
	out := bufio.NewWriter(os.Stdout)
	status := 0
	for _, l := range lines {
		line := <-l
		fmt.Fprintln(out, line)
		out.Flush()
		if line == "canceled" {
			status = 3
		} else if status == 0 && (line == "timeout" || line == "failed") {
			status = 1
		}
	}
	os.Exit(status)
}
