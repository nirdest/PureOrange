package main

import (
	"bytes"
	"crypto/aes"
	"crypto/cipher"
	"crypto/rand"
	"os"
	"path/filepath"
	"testing"
)

// A client session as Web Bluetooth runs it: discovery, MTU, read nonce, long write.
func TestSession(t *testing.T) {
	reqPath = filepath.Join(t.TempDir(), "req")
	k := make([]byte, 32)
	rand.Read(k)
	blk, _ := aes.NewCipher(k)
	key, _ := cipher.NewGCM(blk)
	c := &conn{mtu: 23, key: key}
	c.newNonce()

	if r := c.handle([]byte{0x10, 1, 0, 0xff, 0xff, 0x00, 0x28}); r[0] != 0x11 || !bytes.Equal(r[6:], svcUUID) {
		t.Fatalf("service discovery: % x", r)
	}
	if r := c.handle([]byte{0x08, 1, 0, 5, 0, 0x03, 0x28}); r[0] != 0x09 || r[2] != 2 {
		t.Fatalf("characteristic discovery: % x", r)
	}
	if r := c.handle([]byte{0x08, 3, 0, 5, 0, 0x03, 0x28}); r[0] != 0x09 || r[2] != 4 {
		t.Fatalf("second characteristic: % x", r)
	}
	if r := c.handle([]byte{0x04, 4, 0, 5, 0}); r[0] != 0x05 || r[1] != 1 {
		t.Fatalf("find information: % x", r)
	}
	nonce := c.handle([]byte{0x0A, 3, 0})[1:]
	if len(nonce) != 16 {
		t.Fatalf("nonce: % x", nonce)
	}
	seal := func(nonce []byte, ssid, psk string) []byte {
		iv := make([]byte, 12)
		rand.Read(iv)
		return append(iv, key.Seal(nil, iv, append(append([]byte{byte(len(ssid))}, ssid...), psk...), nonce)...)
	}
	msg := seal(nonce, "Home Net", "pass+word 1")
	for off := 0; off < len(msg); off += 18 { // MTU 23: 18 bytes per Prepare Write
		part := msg[off:min(off+18, len(msg))]
		if r := c.handle(append([]byte{0x16, 5, 0, byte(off), byte(off >> 8)}, part...)); r[0] != 0x17 {
			t.Fatalf("prepare write: % x", r)
		}
	}
	if r := c.handle([]byte{0x18, 1}); r[0] != 0x19 {
		t.Fatalf("execute write: % x", r)
	}
	got, _ := os.ReadFile(reqPath)
	if string(got) != "486f6d65204e6574\npass+word 1\n" {
		t.Fatalf("request file: %q", got)
	}
	// replay: the nonce was rotated, so the same message must fail
	if r := c.handle(append([]byte{0x12, 5, 0}, msg...)); r[0] != 0x01 || r[4] != 0x80 {
		t.Fatalf("replay accepted: % x", r)
	}
	// a wrong key fails too
	k2 := make([]byte, 32)
	b2, _ := aes.NewCipher(k2)
	g2, _ := cipher.NewGCM(b2)
	iv := make([]byte, 12)
	if r := c.handle(append([]byte{0x12, 5, 0}, append(iv, g2.Seal(nil, iv, []byte("\x01xpassword"), c.nonce)...)...)); r[0] != 0x01 {
		t.Fatalf("wrong key accepted: % x", r)
	}
}
