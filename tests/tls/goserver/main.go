// A TLS 1.3 server built on Go's crypto/tls, for interoperability tests of
// std/tls. It uses an Ed25519 certificate made from a fixed seed, prints
// "ready <port> <public key hex>" and then, for each connection, reads one
// line and answers "echo: <line>" before closing (with close_notify).
//
//	go run . [port] [mode]
//
// mode "big" sends 100000 bytes and a newline before the answer.
package main

import (
	"bufio"
	"crypto/ed25519"
	"crypto/rand"
	"crypto/tls"
	"crypto/x509"
	"crypto/x509/pkix"
	"encoding/hex"
	"fmt"
	"math/big"
	"net"
	"os"
	"time"
)

func main() {
	port := "0"
	if len(os.Args) > 1 {
		port = os.Args[1]
	}
	mode := ""
	if len(os.Args) > 2 {
		mode = os.Args[2]
	}
	seed := make([]byte, 32)
	for i := range seed {
		seed[i] = byte(i + 1)
	}
	key := ed25519.NewKeyFromSeed(seed)
	tmpl := &x509.Certificate{
		SerialNumber: big.NewInt(1),
		Subject:      pkix.Name{CommonName: "localhost"},
		DNSNames:     []string{"localhost"},
		NotBefore:    time.Now().Add(-time.Hour),
		NotAfter:     time.Now().Add(time.Hour),
	}
	der, err := x509.CreateCertificate(rand.Reader, tmpl, tmpl, key.Public(), key)
	if err != nil {
		panic(err)
	}
	cfg := &tls.Config{
		MinVersion:       tls.VersionTLS13,
		Certificates:     []tls.Certificate{{Certificate: [][]byte{der}, PrivateKey: key}},
		CurvePreferences: []tls.CurveID{tls.X25519},
	}
	ln, err := tls.Listen("tcp", "127.0.0.1:"+port, cfg)
	if err != nil {
		panic(err)
	}
	pub := key.Public().(ed25519.PublicKey)
	fmt.Printf("ready %d %s\n", ln.Addr().(*net.TCPAddr).Port, hex.EncodeToString(pub))
	for {
		c, err := ln.Accept()
		if err != nil {
			return
		}
		go serve(c.(*tls.Conn), mode)
	}
}

func serve(c *tls.Conn, mode string) {
	defer c.Close()
	c.SetDeadline(time.Now().Add(10 * time.Second))
	if err := c.Handshake(); err != nil {
		fmt.Fprintln(os.Stderr, "handshake:", err)
		return
	}
	line, err := bufio.NewReader(c).ReadString('\n')
	if err != nil {
		fmt.Fprintln(os.Stderr, "read:", err)
		return
	}
	if mode == "big" {
		big := make([]byte, 100000)
		for i := range big {
			big[i] = 'a' + byte(i%26)
		}
		c.Write(big)
		c.Write([]byte("\n"))
	}
	c.Write([]byte("echo: " + line))
}
