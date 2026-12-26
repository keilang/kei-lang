// A TLS 1.3 server built on Go's crypto/tls, for interoperability tests of
// std/tls. It uses an Ed25519 certificate made from a fixed seed, prints
// "ready <port> <public key hex>" and then, for each connection, reads one
// line and answers "echo: <line>" before closing (with close_notify).
//
//	go run . [port] [mode]
//
// The server offers only X25519 unless the mode is "pq", which offers only
// X25519MLKEM768. Mode "big" sends 100000 bytes and a newline before the
// answer. The modes
// "chain-rsa" (RSA-3072 leaf), "chain-ed" (Ed25519 leaf), "chain-p256"
// (P-256 leaf), "chain-rsa2048" (RSA-2048 leaf) and "expired" (expired
// Ed25519 leaf) serve a WebPKI-style chain instead: leaf for "localhost",
// then a P-256 intermediate, under an RSA-2048 root that signs with PKCS#1
// v1.5. They print the root certificate (DER, hex) in place of the key.
// Mode "https" serves HTTP/1.1 over the "chain-ed" chain instead of the
// echo protocol: every request gets "hello https <method> <path>", but /end
// and /cut get a body without a length, which /cut ends without close_notify.
package main

import (
	"bufio"
	"crypto"
	"crypto/ecdsa"
	"crypto/ed25519"
	"crypto/elliptic"
	"crypto/rand"
	"crypto/rsa"
	"crypto/tls"
	"crypto/x509"
	"crypto/x509/pkix"
	"encoding/hex"
	"fmt"
	"math/big"
	"net"
	"net/http"
	"os"
	"strings"
	"time"
)

// chain makes a root, an intermediate and a leaf certificate for the chain
// modes and returns the leaf chain, the leaf key and the root's DER.
func chain(mode string) ([][]byte, crypto.Signer, []byte) {
	now := time.Now()
	rootKey, _ := rsa.GenerateKey(rand.Reader, 2048)
	root := &x509.Certificate{
		SerialNumber: big.NewInt(10), Subject: pkix.Name{CommonName: "Kei Test Root"},
		NotBefore: now.Add(-time.Hour), NotAfter: now.Add(24 * time.Hour),
		IsCA: true, BasicConstraintsValid: true, KeyUsage: x509.KeyUsageCertSign,
	}
	rootDER, err := x509.CreateCertificate(rand.Reader, root, root, rootKey.Public(), rootKey)
	if err != nil {
		panic(err)
	}
	root, _ = x509.ParseCertificate(rootDER)
	interKey, _ := ecdsa.GenerateKey(elliptic.P256(), rand.Reader)
	inter := &x509.Certificate{
		SerialNumber: big.NewInt(11), Subject: pkix.Name{CommonName: "Kei Test Intermediate"},
		NotBefore: now.Add(-time.Hour), NotAfter: now.Add(24 * time.Hour),
		IsCA: true, BasicConstraintsValid: true, MaxPathLenZero: true, KeyUsage: x509.KeyUsageCertSign,
	}
	interDER, err := x509.CreateCertificate(rand.Reader, inter, root, interKey.Public(), rootKey)
	if err != nil {
		panic(err)
	}
	inter, _ = x509.ParseCertificate(interDER)
	var leafKey crypto.Signer
	switch mode {
	case "chain-rsa":
		leafKey, _ = rsa.GenerateKey(rand.Reader, 3072)
	case "chain-rsa2048":
		leafKey, _ = rsa.GenerateKey(rand.Reader, 2048)
	case "chain-p256":
		leafKey, _ = ecdsa.GenerateKey(elliptic.P256(), rand.Reader)
	default:
		_, leafKey, _ = ed25519.GenerateKey(rand.Reader)
	}
	leaf := &x509.Certificate{
		SerialNumber: big.NewInt(12), Subject: pkix.Name{CommonName: "localhost"},
		DNSNames: []string{"localhost"}, NotBefore: now.Add(-time.Hour), NotAfter: now.Add(time.Hour),
		KeyUsage: x509.KeyUsageDigitalSignature, ExtKeyUsage: []x509.ExtKeyUsage{x509.ExtKeyUsageServerAuth},
	}
	if mode == "expired" {
		leaf.NotBefore = now.Add(-2 * time.Hour)
		leaf.NotAfter = now.Add(-time.Hour)
	}
	leafDER, err := x509.CreateCertificate(rand.Reader, leaf, inter, leafKey.Public(), interKey)
	if err != nil {
		panic(err)
	}
	return [][]byte{leafDER, interDER}, leafKey, rootDER
}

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
	cert := tls.Certificate{Certificate: [][]byte{der}, PrivateKey: key}
	shown := hex.EncodeToString(key.Public().(ed25519.PublicKey))
	if strings.HasPrefix(mode, "chain-") || mode == "expired" || mode == "https" {
		certs, leafKey, rootDER := chain(mode)
		cert = tls.Certificate{Certificate: certs, PrivateKey: leafKey}
		shown = hex.EncodeToString(rootDER)
	}
	cfg := &tls.Config{
		MinVersion:       tls.VersionTLS13,
		Certificates:     []tls.Certificate{cert},
		CurvePreferences: []tls.CurveID{tls.X25519},
	}
	if mode == "pq" {
		cfg.CurvePreferences = []tls.CurveID{tls.X25519MLKEM768}
	}
	ln, err := tls.Listen("tcp", "127.0.0.1:"+port, cfg)
	if err != nil {
		panic(err)
	}
	fmt.Printf("ready %d %s\n", ln.Addr().(*net.TCPAddr).Port, shown)
	if mode == "https" {
		http.Serve(ln, http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
			if r.URL.Path == "/end" || r.URL.Path == "/cut" {
				unsized(w, r.URL.Path == "/cut")
				return
			}
			fmt.Fprintf(w, "hello https %s %s", r.Method, r.URL.Path)
		}))
		return
	}
	for {
		c, err := ln.Accept()
		if err != nil {
			return
		}
		go serve(c.(*tls.Conn), mode)
	}
}

// unsized answers without a Content-Length, so the body ends with the
// connection: with close_notify, or cut off without it.
func unsized(w http.ResponseWriter, cut bool) {
	conn, _, err := w.(http.Hijacker).Hijack()
	if err != nil {
		panic(err)
	}
	conn.Write([]byte("HTTP/1.1 200 OK\r\n\r\nup to the end"))
	if cut {
		conn.(*tls.Conn).NetConn().Close()
	}
	conn.Close()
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
