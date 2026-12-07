// blerecover: Wi-Fi recovery over Bluetooth LE (ADR 0023). Started by /bin/wifi only while
// the board is offline (recovery mode), stopped when it is back online.
//
// One GATT service, two characteristics:
//
//	nonce   (read):  16 random bytes, replaced after every write attempt
//	request (write): iv(12) || AES-256-GCM(key, iv, aad = nonce, len(ssid) || ssid || passphrase)
//
// key = PBKDF2-SHA256(recovery passphrase, "PureOrange BLE recovery", 600000), from /etc/ble.key
// (hex; the passphrase itself never reaches the board). A valid request goes to /run/wifi/req,
// the same hand-off as the web page; the supervisor re-validates it. No pairing, no bonding:
// the protocol is the authentication, so an eavesdropper learns nothing and cannot replay.
package main

import (
	"bytes"
	"crypto/aes"
	"crypto/cipher"
	"crypto/rand"
	"encoding/binary"
	"encoding/hex"
	"errors"
	"fmt"
	"os"
	"os/signal"
	"strings"
	"syscall"
	"time"

	"golang.org/x/sys/unix"
)

var (
	svcUUID   = uuid("0a7e0001-5e1f-4b8e-9c3a-2f6d8b1e7c40")
	nonceUUID = uuid("0a7e0002-5e1f-4b8e-9c3a-2f6d8b1e7c40")
	reqUUID   = uuid("0a7e0003-5e1f-4b8e-9c3a-2f6d8b1e7c40")
	primary   = []byte{0x00, 0x28} // 0x2800 primary service, little-endian
	charDecl  = []byte{0x03, 0x28} // 0x2803 characteristic
)

// uuid parses a 128-bit UUID into its on-air (little-endian) byte order.
func uuid(s string) []byte {
	b, err := hex.DecodeString(strings.ReplaceAll(s, "-", ""))
	if err != nil || len(b) != 16 {
		panic(s)
	}
	for i := 0; i < 8; i++ {
		b[i], b[15-i] = b[15-i], b[i]
	}
	return b
}

var reqPath = "/run/wifi/req" // read by the supervisor (rootfs/wifi)

type attr struct{ typ, val []byte }

// handles 1..5
func table(nonce []byte) []attr {
	return []attr{
		{primary, svcUUID},
		{charDecl, append([]byte{0x02, 3, 0}, nonceUUID...)}, // read, value at handle 3
		{nonceUUID, nonce},
		{charDecl, append([]byte{0x08, 5, 0}, reqUUID...)}, // write, value at handle 5
		{reqUUID, nil},
	}
}

func kmsg(f string, a ...any) {
	if k, err := os.OpenFile("/dev/kmsg", os.O_WRONLY, 0); err == nil {
		fmt.Fprintf(k, "PO-BLE "+f+"\n", a...)
		k.Close()
	}
}

// ---- mgmt (HCI_CHANNEL_CONTROL): the kernel owns the controller state ----

func mgmt(fd int, op uint16, params ...byte) error {
	b := binary.LittleEndian.AppendUint16(nil, op)
	b = binary.LittleEndian.AppendUint16(b, 0) // controller index: hci0
	b = binary.LittleEndian.AppendUint16(b, uint16(len(params)))
	if _, err := unix.Write(fd, append(b, params...)); err != nil {
		return err
	}
	buf := make([]byte, 512)
	for {
		n, err := unix.Read(fd, buf)
		if err != nil {
			return err
		}
		// Command Complete (1) or Command Status (2): event, index, len, opcode, status
		if n >= 9 && (buf[0] == 1 || buf[0] == 2) && binary.LittleEndian.Uint16(buf[6:]) == op {
			if buf[8] != 0 {
				return fmt.Errorf("mgmt 0x%04x: status 0x%02x", op, buf[8])
			}
			return nil
		}
	}
}

func advertise(on bool) (int, error) {
	fd, err := unix.Socket(unix.AF_BLUETOOTH, unix.SOCK_RAW|unix.SOCK_CLOEXEC, unix.BTPROTO_HCI)
	if err != nil {
		return -1, err
	}
	if err = unix.Bind(fd, &unix.SockaddrHCI{Dev: 0xffff, Channel: unix.HCI_CHANNEL_CONTROL}); err != nil {
		return -1, err
	}
	if !on {
		mgmt(fd, 0x003F, 0) // Remove Advertising (all)
		return fd, mgmt(fd, 0x0005, 0)
	}
	name := make([]byte, 249+11)
	copy(name, "PureOrange")
	adv := append([]byte{17, 0x07}, svcUUID...) // complete list of 128-bit service UUIDs
	addr := make([]byte, 6)
	rand.Read(addr)
	addr[5] |= 0xC0 // random static address (two top bits set)
	steps := []struct {
		op uint16
		p  []byte
	}{
		// all while the controller is off. LE only, from a fresh random static address: a phone
		// or Mac bonded to the stock OS's public address would try its stale keys (macOS: "Peer
		// removed pairing information"), and the board is not trackable across recoveries.
		// (Privacy/RPA would need the kernel's AES cipher; a static address needs nothing.)
		{0x000D, []byte{1}}, // Set LE
		{0x002A, []byte{0}}, // Set BR/EDR: off
		{0x002B, addr},      // Set Static Address
		{0x0009, []byte{0}}, // Set Bondable: off, nothing is stored
		{0x000F, name},      // Set Local Name
		{0x0005, []byte{1}}, // Set Powered
		// Add Advertising: instance 1; flags: connectable, discoverable, local name in scan response
		{0x003E, append([]byte{1, 0x43, 0, 0, 0, 0, 0, 0, 0, byte(len(adv)), 0}, adv...)},
	}
	for _, s := range steps {
		if err := mgmt(fd, s.op, s.p...); err != nil {
			return -1, err
		}
	}
	return fd, nil
}

// ---- ATT server on the LE fixed channel ----

type conn struct {
	fd    int
	mtu   int
	key   cipher.AEAD
	nonce []byte
	queue []byte // prepared (long) write
}

func errPDU(req byte, h uint16, code byte) []byte {
	return []byte{0x01, req, byte(h), byte(h >> 8), code}
}

func (c *conn) newNonce() {
	c.nonce = make([]byte, 16)
	rand.Read(c.nonce)
}

// open checks a request and hands it to the supervisor. The nonce is single-use either way.
func (c *conn) open(msg []byte) error {
	defer c.newNonce()
	if len(msg) < 12+16+1 {
		return errors.New("short")
	}
	pt, err := c.key.Open(nil, msg[:12], msg[12:], c.nonce)
	if err != nil {
		return err
	}
	n := int(pt[0])
	if n < 1 || n > 32 || len(pt) < 1+n+8 || len(pt) > 1+n+64 {
		return errors.New("bad lengths")
	}
	req := hex.EncodeToString(pt[1:1+n]) + "\n" + string(pt[1+n:]) + "\n"
	if err := os.WriteFile(reqPath+".ble", []byte(req), 0600); err != nil {
		return err
	}
	return os.Rename(reqPath+".ble", reqPath)
}

func (c *conn) handle(p []byte) []byte {
	u16 := func(i int) uint16 { return binary.LittleEndian.Uint16(p[i:]) }
	at := table(c.nonce)
	op := p[0]
	switch {
	case op == 0x02 && len(p) >= 3: // Exchange MTU
		c.mtu = min(int(u16(1)), 247)
		return []byte{0x03, 247, 0}
	case op == 0x10 && len(p) >= 7: // Read By Group Type (primary services)
		if bytes.Equal(p[5:], primary) && u16(1) <= 1 && u16(3) >= 1 {
			return append([]byte{0x11, 20, 1, 0, 5, 0}, svcUUID...)
		}
		return errPDU(op, u16(1), 0x0A)
	case op == 0x06 && len(p) >= 7: // Find By Type Value (primary service by UUID)
		if bytes.Equal(p[5:7], primary) && bytes.Equal(p[7:], svcUUID) && u16(1) <= 1 && u16(3) >= 1 {
			return []byte{0x07, 1, 0, 5, 0}
		}
		return errPDU(op, u16(1), 0x0A)
	case op == 0x08 && len(p) >= 7: // Read By Type (characteristic declarations)
		r := []byte{0x09, 21}
		for h := max(int(u16(1)), 1); h <= min(int(u16(3)), len(at)); h++ {
			a := at[h-1]
			if bytes.Equal(p[5:], a.typ) && len(a.typ) == 2 && len(r)+21 <= c.mtu {
				r = append(binary.LittleEndian.AppendUint16(r, uint16(h)), a.val...)
			}
		}
		if len(r) > 2 {
			return r
		}
		return errPDU(op, u16(1), 0x0A)
	case op == 0x04 && len(p) >= 5: // Find Information (descriptors)
		var r []byte
		for h := max(int(u16(1)), 1); h <= min(int(u16(3)), len(at)); h++ {
			f := byte(1)
			if len(at[h-1].typ) == 16 {
				f = 2
			}
			if r == nil {
				r = []byte{0x05, f}
			}
			if r[1] != f || len(r)+2+len(at[h-1].typ) > c.mtu {
				break
			}
			r = append(binary.LittleEndian.AppendUint16(r, uint16(h)), at[h-1].typ...)
		}
		if r != nil {
			return r
		}
		return errPDU(op, u16(1), 0x0A)
	case (op == 0x0A && len(p) >= 3) || (op == 0x0C && len(p) >= 5): // Read, Read Blob
		h, off := int(u16(1)), 0
		if op == 0x0C {
			off = int(u16(3))
		}
		if h < 1 || h > len(at) {
			return errPDU(op, uint16(h), 0x01)
		}
		if h == 5 {
			return errPDU(op, uint16(h), 0x02)
		}
		v := at[h-1].val
		if off > len(v) {
			return errPDU(op, uint16(h), 0x07)
		}
		v = v[off:]
		return append([]byte{op + 1}, v[:min(len(v), c.mtu-1)]...)
	case op == 0x12 && len(p) >= 3: // Write Request
		if u16(1) != 5 {
			return errPDU(op, u16(1), 0x03)
		}
		return c.result(op, p[3:])
	case op == 0x16 && len(p) >= 5: // Prepare Write (long write)
		if u16(1) != 5 {
			return errPDU(op, u16(1), 0x03)
		}
		if int(u16(3)) != len(c.queue) || len(c.queue)+len(p)-5 > 256 {
			return errPDU(op, 5, 0x07)
		}
		c.queue = append(c.queue, p[5:]...)
		return append([]byte{0x17}, p[1:]...)
	case op == 0x18 && len(p) >= 2: // Execute Write
		q := c.queue
		c.queue = nil
		if p[1] == 0 {
			return []byte{0x19}
		}
		return c.result(op, q)
	case op&0x40 != 0: // commands (no response)
		return nil
	}
	return errPDU(op, 0, 0x06)
}

func (c *conn) result(op byte, msg []byte) []byte {
	if err := c.open(msg); err != nil {
		kmsg("request rejected (%v)", err)
		time.Sleep(2 * time.Second) // online guessing: at most one try per 2 s
		return errPDU(op, 5, 0x80)
	}
	kmsg("request accepted")
	if op == 0x18 {
		return []byte{0x19}
	}
	return []byte{0x13}
}

func serve(key cipher.AEAD) error {
	fd, err := unix.Socket(unix.AF_BLUETOOTH, unix.SOCK_SEQPACKET|unix.SOCK_CLOEXEC, unix.BTPROTO_L2CAP)
	if err != nil {
		return err
	}
	// the address type must match the static address: L2CAP matches fixed channels by it
	if err = unix.Bind(fd, &unix.SockaddrL2{CID: 4, AddrType: unix.BDADDR_LE_RANDOM}); err != nil {
		return err
	}
	if err = unix.Listen(fd, 1); err != nil {
		return err
	}
	buf := make([]byte, 512)
	for {
		nfd, _, err := unix.Accept(fd)
		if err != nil {
			return err
		}
		// an idle client must not hold the only connection: 60 s without a request drops it
		unix.SetsockoptTimeval(nfd, unix.SOL_SOCKET, unix.SO_RCVTIMEO, &unix.Timeval{Sec: 60})
		c := &conn{fd: nfd, mtu: 23, key: key}
		c.newNonce()
		kmsg("connected")
		for {
			n, err := unix.Read(nfd, buf)
			if err != nil || n == 0 {
				break
			}
			if r := c.handle(buf[:n]); r != nil {
				unix.Write(nfd, r)
			}
		}
		unix.Close(nfd)
		kmsg("disconnected")
	}
}

func main() {
	h, err := os.ReadFile("/etc/ble.key")
	k, err2 := hex.DecodeString(strings.TrimSpace(string(h)))
	if err != nil || err2 != nil || len(k) != 32 {
		kmsg("no key (/etc/ble.key)")
		os.Exit(1)
	}
	blk, _ := aes.NewCipher(k)
	key, _ := cipher.NewGCM(blk)
	if _, err := advertise(true); err != nil {
		kmsg("advertise: %v", err)
		os.Exit(1)
	}
	kmsg("advertising")
	sig := make(chan os.Signal, 1)
	signal.Notify(sig, syscall.SIGTERM, syscall.SIGINT)
	go func() { <-sig; advertise(false); kmsg("radio off"); os.Exit(0) }()
	if err := serve(key); err != nil {
		kmsg("serve: %v", err)
		advertise(false)
		os.Exit(1)
	}
}
