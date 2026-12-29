package main

import (
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"os"
	"os/signal"
	"path/filepath"
	"strconv"
	"strings"
	"syscall"
	"time"
)

const maxBody = 64 << 20

var root string

func isName(s string) bool {
	if len(s) < 1 || len(s) > 255 || s[0] == '.' {
		return false
	}
	for i := 0; i < len(s); i++ {
		if s[i] < 32 || s[i] == 127 || s[i] == '/' || s[i] == '\\' {
			return false
		}
	}
	return true
}

func decode(s string) (string, bool) {
	var b strings.Builder
	for i := 0; i < len(s); i++ {
		if s[i] != '%' {
			b.WriteByte(s[i])
			continue
		}
		if i+2 >= len(s) {
			return "", false
		}
		n, err := strconv.ParseUint(s[i+1:i+3], 16, 8)
		if err != nil {
			return "", false
		}
		b.WriteByte(byte(n))
		i += 2
	}
	return b.String(), true
}

func encode(s string) string {
	var b strings.Builder
	for i := 0; i < len(s); i++ {
		c := s[i]
		if 'a' <= c && c <= 'z' || 'A' <= c && c <= 'Z' || '0' <= c && c <= '9' || strings.IndexByte("-._~", c) >= 0 {
			b.WriteByte(c)
		} else {
			fmt.Fprintf(&b, "%%%02X", c)
		}
	}
	return b.String()
}

var escaper = strings.NewReplacer("&", "&amp;", "<", "&lt;", ">", "&gt;", `"`, "&#34;", "'", "&#39;")

// The names of a request path, and whether it ends with a slash.
func names(uri string) ([]string, bool, bool) {
	path, _, _ := strings.Cut(uri, "?")
	if !strings.HasPrefix(path, "/") {
		return nil, false, false
	}
	parts := strings.Split(path[1:], "/")
	last := len(parts) - 1
	slash := parts[last] == ""
	if slash {
		parts = parts[:last]
	}
	for i, p := range parts {
		d, ok := decode(p)
		if !ok || !isName(d) {
			return nil, false, false
		}
		parts[i] = d
	}
	return parts, slash, true
}

// What the names lead to, without following a link: every one but the last
// has to be a directory.
func find(parts []string) (string, os.FileInfo, error) {
	at := root
	info, err := os.Stat(at)
	for _, p := range parts {
		if err != nil {
			return "", nil, err
		}
		if !info.IsDir() {
			return "", nil, os.ErrNotExist
		}
		at = filepath.Join(at, p)
		info, err = os.Lstat(at)
	}
	return at, info, err
}

func fail(w http.ResponseWriter, status int) {
	text := http.StatusText(status) + "\n"
	w.Header().Set("Content-Type", "text/plain; charset=utf-8")
	w.Header().Set("Content-Length", strconv.Itoa(len(text)))
	w.WriteHeader(status)
	io.WriteString(w, text)
}

func get(w http.ResponseWriter, r *http.Request, parts []string, slash bool) {
	at, info, err := find(parts)
	if err != nil || !info.IsDir() && (!info.Mode().IsRegular() || slash) {
		fail(w, 404)
		return
	}
	if !info.IsDir() {
		f, err := os.OpenFile(at, os.O_RDONLY|syscall.O_NOFOLLOW|syscall.O_NONBLOCK, 0)
		if err != nil {
			fail(w, 404)
			return
		}
		defer f.Close()
		info, err = f.Stat()
		if err != nil || !info.Mode().IsRegular() {
			fail(w, 404)
			return
		}
		w.Header().Set("Content-Type", "application/octet-stream")
		w.Header().Set("Content-Length", strconv.FormatInt(info.Size(), 10))
		w.WriteHeader(200)
		if r.Method == "GET" {
			c := http.NewResponseController(w)
			buf := make([]byte, 64<<10)
			for left := info.Size(); left > 0; {
				n, err := f.Read(buf[:min(left, int64(len(buf)))])
				if n == 0 || err != nil {
					panic(http.ErrAbortHandler)
				}
				c.SetWriteDeadline(time.Now().Add(60 * time.Second))
				if _, err := w.Write(buf[:n]); err != nil {
					return
				}
				left -= int64(n)
			}
		}
		return
	}
	if !slash {
		to := ""
		for _, p := range parts {
			to += "/" + encode(p)
		}
		w.Header().Set("Location", to+"/")
		fail(w, 301)
		return
	}
	entries, err := os.ReadDir(at)
	if err != nil {
		fail(w, 404)
		return
	}
	path := "/"
	for _, p := range parts {
		path += p + "/"
	}
	var b strings.Builder
	fmt.Fprintf(&b, "<!doctype html>\n<title>%s</title>\n<ul>\n", escaper.Replace(path))
	for _, e := range entries {
		end := ""
		if e.IsDir() {
			end = "/"
		} else if !e.Type().IsRegular() {
			continue
		}
		if isName(e.Name()) {
			fmt.Fprintf(&b, "<li><a href=\"%s%s\">%s%s</a></li>\n", encode(e.Name()), end, escaper.Replace(e.Name()), end)
		}
	}
	b.WriteString("</ul>\n")
	w.Header().Set("Content-Type", "text/html; charset=utf-8")
	w.Header().Set("Content-Length", strconv.Itoa(b.Len()))
	w.WriteHeader(200)
	io.WriteString(w, b.String())
}

func put(w http.ResponseWriter, r *http.Request, parts []string, slash bool) {
	if slash {
		fail(w, 409)
		return
	}
	if r.ContentLength > maxBody {
		w.Header().Set("Connection", "close")
		fail(w, 413)
		return
	}
	dir, info, err := find(parts[:len(parts)-1])
	if err != nil || !info.IsDir() {
		fail(w, 404)
		return
	}
	at := filepath.Join(dir, parts[len(parts)-1])
	info, err = os.Lstat(at)
	if err == nil && !info.Mode().IsRegular() {
		fail(w, 409)
		return
	}
	f, err := os.CreateTemp(dir, ".share-*")
	if err != nil {
		fail(w, 500)
		return
	}
	defer os.Remove(f.Name())
	n, err := io.Copy(f, http.MaxBytesReader(w, r.Body, maxBody))
	if err2 := f.Close(); err == nil {
		err = err2
	}
	var long *http.MaxBytesError
	if errors.As(err, &long) {
		fail(w, 413)
		return
	}
	if err != nil || r.ContentLength >= 0 && n != r.ContentLength {
		w.Header().Set("Connection", "close")
		fail(w, 400)
		return
	}
	old, err := os.Lstat(at)
	if err == nil && !old.Mode().IsRegular() {
		fail(w, 409)
		return
	}
	os.Chmod(f.Name(), 0o644)
	if os.Rename(f.Name(), at) != nil {
		fail(w, 500)
		return
	}
	if err == nil {
		w.WriteHeader(204)
	} else {
		w.Header().Set("Content-Length", "0")
		w.WriteHeader(201)
	}
}

func serve(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("X-Content-Type-Options", "nosniff")
	if r.Method != "GET" && r.Method != "HEAD" && r.Method != "PUT" {
		w.Header().Set("Allow", "GET, HEAD, PUT")
		fail(w, 405)
		return
	}
	parts, slash, ok := names(r.RequestURI)
	if !ok {
		fail(w, 400)
		return
	}
	if r.Method == "PUT" {
		put(w, r, parts, slash)
		return
	}
	io.Copy(io.Discard, http.MaxBytesReader(w, r.Body, maxBody))
	get(w, r, parts, slash)
}

func main() {
	if len(os.Args) != 3 {
		fmt.Fprintln(os.Stderr, "usage: share PORT DIR")
		os.Exit(2)
	}
	root = os.Args[2]
	l, err := net.Listen("tcp", "127.0.0.1:"+os.Args[1])
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
	stop := make(chan os.Signal, 1)
	signal.Notify(stop, syscall.SIGTERM)
	s := &http.Server{Handler: http.HandlerFunc(serve), ReadHeaderTimeout: 5 * time.Second, MaxHeaderBytes: 60 << 10}
	go s.Serve(l)
	fmt.Println("ready")
	<-stop
	os.Exit(0)
}
