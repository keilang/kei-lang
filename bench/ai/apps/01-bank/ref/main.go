// The reference in Go: a goroutine for each client and one lock for the bank.
package main

import (
	"bufio"
	"bytes"
	"fmt"
	"net"
	"os"
	"os/signal"
	"strconv"
	"strings"
	"sync"
	"syscall"
)

const maxAccounts = 100000

type bank struct {
	mu       sync.Mutex
	accounts map[string]int64
	total    int64
}

func (b *bank) open(id string, amount int64) string {
	b.mu.Lock()
	defer b.mu.Unlock()
	if _, ok := b.accounts[id]; ok {
		return "exists"
	}
	if len(b.accounts) == maxAccounts {
		return "full"
	}
	b.accounts[id] = amount
	b.total += amount
	return "ok"
}

func (b *bank) transfer(from, to string, amount int64) string {
	b.mu.Lock()
	defer b.mu.Unlock()
	have, ok := b.accounts[from]
	_, ok2 := b.accounts[to]
	if !ok || !ok2 {
		return "unknown"
	}
	if have < amount {
		return "short"
	}
	b.accounts[from] -= amount
	b.accounts[to] += amount
	return "ok"
}

func (b *bank) balance(id string) string {
	b.mu.Lock()
	defer b.mu.Unlock()
	have, ok := b.accounts[id]
	if !ok {
		return "unknown"
	}
	return strconv.FormatInt(have, 10)
}

func (b *bank) sum() string {
	b.mu.Lock()
	defer b.mu.Unlock()
	return strconv.FormatInt(b.total, 10)
}

func validID(s string) bool {
	for _, c := range []byte(s) {
		if !(c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z' || c >= '0' && c <= '9') {
			return false
		}
	}
	return 1 <= len(s) && len(s) <= 32
}

// number reads decimal digits; -1 if s is something else or out of range.
func number(s string, lo, hi int64) int64 {
	if len(s) < 1 || len(s) > 13 {
		return -1
	}
	n := int64(0)
	for _, c := range []byte(s) {
		if c < '0' || c > '9' {
			return -1
		}
		n = n*10 + int64(c-'0')
	}
	if n < lo || n > hi {
		return -1
	}
	return n
}

func stamp(n, x int64) int64 {
	for ; n > 0; n-- {
		x = (x*1103515245 + 12345) % (1 << 31)
	}
	return x
}

func (b *bank) reply(line string) string {
	w := strings.Split(line, " ")
	const most = 1000000000000
	switch {
	case w[0] == "open" && len(w) == 3 && validID(w[1]):
		if a := number(w[2], 0, most); a >= 0 {
			return b.open(w[1], a)
		}
	case w[0] == "transfer" && len(w) == 4 && validID(w[1]) && validID(w[2]):
		if a := number(w[3], 1, most); a >= 0 {
			return b.transfer(w[1], w[2], a)
		}
	case w[0] == "balance" && len(w) == 2 && validID(w[1]):
		return b.balance(w[1])
	case w[0] == "total" && len(w) == 1:
		return b.sum()
	case w[0] == "stamp" && len(w) == 3:
		n, x := number(w[1], 0, 2000000000), number(w[2], 0, 1<<31-1)
		if n >= 0 && x >= 0 {
			return strconv.FormatInt(stamp(n, x), 10)
		}
	}
	return "error"
}

func (b *bank) serve(c net.Conn) {
	defer c.Close()
	in, out := bufio.NewReaderSize(c, 1001), bufio.NewWriter(c)
	for {
		line, err := in.ReadSlice('\n')
		if err == bufio.ErrBufferFull {
			out.WriteString("error\n")
			out.Flush()
			return
		}
		if err != nil {
			return
		}
		out.WriteString(b.reply(string(line[:len(line)-1])) + "\n")
		// half a request in the buffer is no reason to keep replies back
		rest, _ := in.Peek(in.Buffered())
		if bytes.IndexByte(rest, '\n') < 0 && out.Flush() != nil {
			return
		}
	}
}

func main() {
	l, err := net.Listen("tcp", "127.0.0.1:"+os.Args[1])
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
	stop := make(chan os.Signal, 1)
	signal.Notify(stop, syscall.SIGTERM)
	go func() {
		<-stop
		os.Exit(0)
	}()
	fmt.Println("ready")
	b := &bank{accounts: map[string]int64{}}
	for {
		c, err := l.Accept()
		if err != nil {
			continue
		}
		go b.serve(c)
	}
}
