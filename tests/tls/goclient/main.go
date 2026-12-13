// A TLS 1.3 client built on Go's crypto/tls, for interoperability tests of
// the std/tls server (tests/tls/server).
//
//	go run . gen <dir>
//	go run . <port> <dir> <server name> <message> [mode]
//
// "gen" writes a test root and leaf certificates for "localhost" into <dir>:
// root.pem, and for each kind K in ed, rsa, rsa2048, p256 a chain K.pem
// (leaf, then root) and its PKCS#8 key K.key; rsa1.key is the RSA-3072 key
// in PKCS#1 form.
//
// The client mode trusts <dir>/root.pem, sends the message and a newline,
// prints what the server sends until it closes, then "closed". Mode "p256"
// offers only the P-256 group; mode "hrr" prefers P-256 but also offers
// X25519, so the first ClientHello has no X25519 key share and the server
// must send a HelloRetryRequest; "pqhrr" does the same with X25519MLKEM768.
// Modes "pq" and "x25519" offer only that group. Mode "http" treats the message as
// comma-separated paths instead and fetches each over one keep-alive HTTPS
// connection with net/http, printing "<status> <body>" per path and then
// "connections <n>".
package main

import (
	"crypto"
	"crypto/ecdsa"
	"crypto/ed25519"
	"crypto/elliptic"
	"crypto/rand"
	"crypto/rsa"
	"crypto/tls"
	"crypto/x509"
	"crypto/x509/pkix"
	"encoding/pem"
	"fmt"
	"io"
	"math/big"
	"net"
	"net/http"
	"net/http/httptrace"
	"os"
	"path/filepath"
	"strings"
	"time"
)

func write(dir, name, kind string, der []byte, more ...[]byte) {
	f, err := os.Create(filepath.Join(dir, name))
	if err != nil {
		panic(err)
	}
	defer f.Close()
	pem.Encode(f, &pem.Block{Type: kind, Bytes: der})
	for _, m := range more {
		pem.Encode(f, &pem.Block{Type: kind, Bytes: m})
	}
}

func gen(dir string) {
	now := time.Now()
	rootKey, _ := ecdsa.GenerateKey(elliptic.P256(), rand.Reader)
	root := &x509.Certificate{
		SerialNumber: big.NewInt(1), Subject: pkix.Name{CommonName: "Kei Server Test Root"},
		NotBefore: now.Add(-time.Hour), NotAfter: now.Add(24 * time.Hour),
		IsCA: true, BasicConstraintsValid: true, KeyUsage: x509.KeyUsageCertSign,
	}
	rootDER, err := x509.CreateCertificate(rand.Reader, root, root, rootKey.Public(), rootKey)
	if err != nil {
		panic(err)
	}
	root, _ = x509.ParseCertificate(rootDER)
	write(dir, "root.pem", "CERTIFICATE", rootDER)
	for i, kind := range []string{"ed", "rsa", "rsa2048", "p256"} {
		var key crypto.Signer
		switch kind {
		case "ed":
			_, key, _ = ed25519.GenerateKey(rand.Reader)
		case "rsa":
			k, _ := rsa.GenerateKey(rand.Reader, 3072)
			write(dir, "rsa1.key", "RSA PRIVATE KEY", x509.MarshalPKCS1PrivateKey(k))
			key = k
		case "rsa2048":
			key, _ = rsa.GenerateKey(rand.Reader, 2048)
		case "p256":
			key, _ = ecdsa.GenerateKey(elliptic.P256(), rand.Reader)
		}
		leaf := &x509.Certificate{
			SerialNumber: big.NewInt(int64(10 + i)), Subject: pkix.Name{CommonName: "localhost"},
			DNSNames: []string{"localhost"}, NotBefore: now.Add(-time.Hour), NotAfter: now.Add(time.Hour),
			KeyUsage: x509.KeyUsageDigitalSignature, ExtKeyUsage: []x509.ExtKeyUsage{x509.ExtKeyUsageServerAuth},
		}
		der, err := x509.CreateCertificate(rand.Reader, leaf, root, key.Public(), rootKey)
		if err != nil {
			panic(err)
		}
		write(dir, kind+".pem", "CERTIFICATE", der, rootDER)
		p8, err := x509.MarshalPKCS8PrivateKey(key)
		if err != nil {
			panic(err)
		}
		write(dir, kind+".key", "PRIVATE KEY", p8)
	}
}

func main() {
	if len(os.Args) == 3 && os.Args[1] == "gen" {
		gen(os.Args[2])
		return
	}
	if len(os.Args) < 5 {
		fmt.Fprintln(os.Stderr, "usage: goclient <port> <dir> <server name> <message> [mode]")
		os.Exit(2)
	}
	rootPEM, err := os.ReadFile(filepath.Join(os.Args[2], "root.pem"))
	if err != nil {
		panic(err)
	}
	pool := x509.NewCertPool()
	pool.AppendCertsFromPEM(rootPEM)
	cfg := &tls.Config{RootCAs: pool, ServerName: os.Args[3], MinVersion: tls.VersionTLS13}
	if len(os.Args) > 5 && os.Args[5] == "p256" {
		cfg.CurvePreferences = []tls.CurveID{tls.CurveP256}
	}
	if len(os.Args) > 5 && os.Args[5] == "hrr" {
		cfg.CurvePreferences = []tls.CurveID{tls.CurveP256, tls.X25519}
	}
	if len(os.Args) > 5 && os.Args[5] == "pqhrr" {
		cfg.CurvePreferences = []tls.CurveID{tls.CurveP256, tls.X25519MLKEM768}
	}
	if len(os.Args) > 5 && os.Args[5] == "pq" {
		cfg.CurvePreferences = []tls.CurveID{tls.X25519MLKEM768}
	}
	if len(os.Args) > 5 && os.Args[5] == "x25519" {
		cfg.CurvePreferences = []tls.CurveID{tls.X25519}
	}
	if len(os.Args) > 5 && os.Args[5] == "http" {
		fetch(cfg, os.Args[1], os.Args[3], strings.Split(os.Args[4], ","))
		return
	}
	c, err := tls.DialWithDialer(&net.Dialer{Timeout: 10 * time.Second}, "tcp", "127.0.0.1:"+os.Args[1], cfg)
	if err != nil {
		fmt.Fprintln(os.Stderr, "dial:", err)
		os.Exit(1)
	}
	c.SetDeadline(time.Now().Add(10 * time.Second))
	if _, err := c.Write([]byte(os.Args[4] + "\n")); err != nil {
		fmt.Fprintln(os.Stderr, "write:", err)
		os.Exit(1)
	}
	data, err := io.ReadAll(c)
	os.Stdout.Write(data)
	if err != nil {
		fmt.Fprintln(os.Stderr, "read:", err)
		os.Exit(1)
	}
	fmt.Println("closed")
}

func fetch(cfg *tls.Config, port, name string, paths []string) {
	client := &http.Client{Timeout: 10 * time.Second, Transport: &http.Transport{TLSClientConfig: cfg}}
	conns := 0
	trace := &httptrace.ClientTrace{GotConn: func(i httptrace.GotConnInfo) {
		if !i.Reused {
			conns++
		}
	}}
	for _, p := range paths {
		req, _ := http.NewRequest("GET", "https://"+name+":"+port+p, nil)
		req = req.WithContext(httptrace.WithClientTrace(req.Context(), trace))
		resp, err := client.Do(req)
		if err != nil {
			fmt.Fprintln(os.Stderr, "get:", err)
			os.Exit(1)
		}
		body, err := io.ReadAll(resp.Body)
		resp.Body.Close()
		if err != nil {
			fmt.Fprintln(os.Stderr, "read:", err)
			os.Exit(1)
		}
		fmt.Printf("%d %s\n", resp.StatusCode, body)
	}
	fmt.Printf("connections %d\n", conns)
}
