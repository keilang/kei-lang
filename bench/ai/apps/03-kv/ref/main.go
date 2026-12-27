// The reference in Go: the file is the store, and memory holds only where
// each value is.
package main

import (
	"bufio"
	"encoding/binary"
	"fmt"
	"hash/crc32"
	"io"
	"os"
	"slices"
	"strconv"
	"strings"
)

const magic = "KVLOG001"
const maxValue = 16777216

type place struct {
	at  int64
	len int
}

type store struct {
	name string
	file *os.File
	size int64
	have map[string]place
}

func check(err error) {
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}

func damaged() {
	fmt.Fprintln(os.Stderr, "damaged")
	os.Exit(2)
}

func open(name string) *store {
	f, err := os.OpenFile(name, os.O_RDWR|os.O_CREATE, 0o644)
	check(err)
	s := &store{name: name, file: f, have: map[string]place{}}
	info, err := f.Stat()
	check(err)
	total := info.Size()
	if total == 0 {
		_, err := f.WriteAt([]byte(magic), 0)
		check(err)
		s.size = 8
		return s
	}
	in := bufio.NewReaderSize(f, 1<<16)
	head := make([]byte, 11)
	if _, err := io.ReadFull(in, head[:8]); err != nil || string(head[:8]) != magic {
		damaged()
	}
	at := int64(8)
	for at+11 <= total {
		_, err := io.ReadFull(in, head)
		check(err)
		k, v := int(binary.LittleEndian.Uint16(head[5:])), int(binary.LittleEndian.Uint32(head[7:]))
		end := at + 11 + int64(k) + int64(v)
		if end > total {
			break
		}
		sum := crc32.NewIEEE()
		sum.Write(head[4:])
		key := make([]byte, k)
		_, err = io.ReadFull(in, key)
		check(err)
		sum.Write(key)
		_, err = io.CopyN(sum, in, int64(v))
		check(err)
		if sum.Sum32() != binary.LittleEndian.Uint32(head) && end == total {
			break
		}
		kind := head[4]
		if sum.Sum32() != binary.LittleEndian.Uint32(head) || k < 1 || k > 255 || v > maxValue || kind != 1 && kind != 2 || kind == 2 && v != 0 {
			damaged()
		}
		if kind == 1 {
			s.have[string(key)] = place{at + 11 + int64(k), v}
		} else {
			delete(s.have, string(key))
		}
		at = end
	}
	check(f.Truncate(at))
	s.size = at
	return s
}

func record(kind byte, key string, value []byte) []byte {
	r := make([]byte, 11, 11+len(key)+len(value))
	r[4] = kind
	binary.LittleEndian.PutUint16(r[5:], uint16(len(key)))
	binary.LittleEndian.PutUint32(r[7:], uint32(len(value)))
	r = append(append(r, key...), value...)
	binary.LittleEndian.PutUint32(r, crc32.ChecksumIEEE(r[4:]))
	return r
}

func (s *store) add(kind byte, key string, value []byte) {
	r := record(kind, key, value)
	_, err := s.file.WriteAt(r, s.size)
	check(err)
	s.have[key] = place{s.size + 11 + int64(len(key)), len(value)}
	if kind == 2 {
		delete(s.have, key)
	}
	s.size += int64(len(r))
}

func (s *store) get(key string) []byte {
	p := s.have[key]
	v := make([]byte, p.len)
	_, err := s.file.ReadAt(v, p.at)
	if p.len > 0 {
		check(err)
	}
	return v
}

func (s *store) keys() []string {
	keys := make([]string, 0, len(s.have))
	for k := range s.have {
		keys = append(keys, k)
	}
	slices.Sort(keys)
	return keys
}

func (s *store) compact() {
	f, err := os.Create(s.name + ".new")
	check(err)
	n := &store{name: s.name, file: f, size: 8, have: map[string]place{}}
	_, err = f.WriteAt([]byte(magic), 0)
	check(err)
	for _, k := range s.keys() {
		n.add(1, k, s.get(k))
	}
	check(os.Rename(s.name+".new", s.name))
	s.file.Close()
	*s = *n
}

func validKey(k string) bool {
	for _, c := range []byte(k) {
		if c < '!' || c > '~' {
			return false
		}
	}
	return 1 <= len(k) && len(k) <= 255
}

// length reads the LEN of a put; -1 if it is not one.
func length(s string) int {
	for _, c := range []byte(s) {
		if c < '0' || c > '9' {
			return -1
		}
	}
	n, err := strconv.Atoi(s)
	if err != nil || n > maxValue {
		return -1
	}
	return n
}

func main() {
	s := open(os.Args[1])
	in, out := bufio.NewReader(os.Stdin), bufio.NewWriter(os.Stdout)
	for {
		if in.Buffered() == 0 {
			out.Flush()
		}
		line, err := in.ReadString('\n')
		if err != nil {
			break
		}
		w := strings.Split(line[:len(line)-1], " ")
		switch {
		case w[0] == "put" && len(w) == 3 && validKey(w[1]) && length(w[2]) >= 0:
			value := make([]byte, length(w[2])+1)
			if in.Buffered() < len(value) {
				out.Flush()
			}
			if _, err := io.ReadFull(in, value); err != nil {
				out.Flush()
				return
			}
			s.add(1, w[1], value[:len(value)-1])
			out.WriteString("ok\n")
		case w[0] == "get" && len(w) == 2 && validKey(w[1]):
			if _, ok := s.have[w[1]]; !ok {
				out.WriteString("none\n")
				break
			}
			v := s.get(w[1])
			fmt.Fprintf(out, "value %d\n", len(v))
			out.Write(v)
			out.WriteString("\n")
		case w[0] == "del" && len(w) == 2 && validKey(w[1]):
			if _, ok := s.have[w[1]]; !ok {
				out.WriteString("none\n")
				break
			}
			s.add(2, w[1], nil)
			out.WriteString("ok\n")
		case w[0] == "count" && len(w) == 1:
			fmt.Fprintln(out, len(s.have))
		case w[0] == "keys" && len(w) == 1:
			fmt.Fprintln(out, "keys", len(s.have))
			for _, k := range s.keys() {
				fmt.Fprintln(out, k)
			}
		case w[0] == "compact" && len(w) == 1:
			s.compact()
			out.WriteString("ok\n")
		default:
			out.WriteString("error\n")
		}
	}
	out.Flush()
}
