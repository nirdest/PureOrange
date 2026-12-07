/* blerecover: Wi-Fi recovery over Bluetooth LE (ADR 0023). Started by /bin/wifi only while the
 * board is offline, stopped (SIGTERM) when it is back online.
 *
 * One GATT service, two characteristics:
 *   nonce   (read):  16 random bytes, replaced after every write attempt
 *   request (write): iv(12) || AES-256-GCM(key, iv, aad = nonce, len(ssid) || ssid || passphrase)
 * key = PBKDF2-SHA256(recovery passphrase, "PureOrange BLE recovery", 600000), from /etc/ble.key
 * (hex). A valid request goes to /run/wifi/req, the AP page's hand-off; the supervisor
 * re-validates it. No pairing, no bonding: the protocol is the authentication.
 * AES-GCM comes from wpa_supplicant's internal crypto (src/crypto), already in the image. */
#define _GNU_SOURCE   /* accept4 */
#include <errno.h>
#include <signal.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/random.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <unistd.h>

int aes_gcm_ad(const uint8_t *key, size_t key_len, const uint8_t *iv, size_t iv_len,
	       const uint8_t *crypt, size_t crypt_len, const uint8_t *aad, size_t aad_len,
	       const uint8_t *tag, uint8_t *plain);

/* the one helper aes-gcm.c needs from wpa_supplicant's os_unix.c: constant-time tag compare */
int os_memcmp_const(const void *a, const void *b, size_t n)
{
	const uint8_t *x = a, *y = b;
	uint8_t d = 0;
	while (n--) d |= *x++ ^ *y++;
	return d;
}

#define AF_BT 31
#define BTPROTO_L2CAP 0
#define BTPROTO_HCI 1
#define HCI_CHANNEL_CONTROL 3
#define BDADDR_LE_RANDOM 2
struct sockaddr_hci { sa_family_t family; uint16_t dev, channel; };
struct sockaddr_l2 { sa_family_t family; uint16_t psm; uint8_t bdaddr[6]; uint16_t cid; uint8_t type; };

/* on-air (little-endian) 128-bit UUIDs 0a7e000N-5e1f-4b8e-9c3a-2f6d8b1e7c40 */
#define UUID(n) {0x40,0x7c,0x1e,0x8b,0x6d,0x2f,0x3a,0x9c,0x8e,0x4b,0x1f,0x5e,n,0x00,0x7e,0x0a}
static const uint8_t svc[16] = UUID(1), nonce_uuid[16] = UUID(2), req_uuid[16] = UUID(3);
static const char *req_path = "/run/wifi/req";   /* read by the supervisor (rootfs/wifi) */

static void kmsg(const char *f, ...)
{
	char b[160] = "PO-BLE ";
	va_list a;
	va_start(a, f);
	vsnprintf(b + 7, sizeof(b) - 8, f, a);
	va_end(a);
	strcat(b, "\n");
	FILE *k = fopen("/dev/kmsg", "w");
	if (k) { fputs(b, k); fclose(k); }
}

static uint16_t get16(const uint8_t *p) { return p[0] | p[1] << 8; }

/* ---- mgmt (HCI_CHANNEL_CONTROL): the kernel owns the controller state ---- */
static int mfd = -1;

static int mgmt(uint16_t op, const uint8_t *p, uint16_t n)
{
	uint8_t b[512] = {op, op >> 8, 0, 0, n, n >> 8};   /* opcode, index hci0, length */
	memcpy(b + 6, p, n);
	if (write(mfd, b, 6 + n) < 0) return -errno;
	for (;;) {
		ssize_t r = read(mfd, b, sizeof(b));
		if (r < 0) return -errno;
		/* Command Complete (1) or Status (2): event, index, len, opcode, status */
		if (r >= 9 && (b[0] == 1 || b[0] == 2) && get16(b + 6) == op) return b[8];
	}
}

static __attribute__((unused)) void radio_off(int sig)
{
	uint8_t z = 0;
	mgmt(0x003F, &z, 1);   /* Remove Advertising (all) */
	mgmt(0x0005, &z, 1);   /* Set Powered: off */
	if (sig) { kmsg("radio off"); _exit(0); }
}

static int advertise(void)
{
	struct sockaddr_hci a = {AF_BT, 0xffff, HCI_CHANNEL_CONTROL};
	mfd = socket(AF_BT, SOCK_RAW | SOCK_CLOEXEC, BTPROTO_HCI);
	if (mfd < 0 || bind(mfd, (void *)&a, sizeof(a)) < 0) return -errno;
	uint8_t on = 1, off = 0, addr[6], name[260] = "PureOrange";
	uint8_t adv[11 + 18] = {1, 0x43, 0, 0, 0, 0, 0, 0, 0, 18, 0, 17, 0x07};
	memcpy(adv + 13, svc, 16);
	getrandom(addr, 6, 0);
	addr[5] |= 0xC0;   /* random static address */
	/* All while the controller is off. LE only, from a fresh random static address: a phone
	 * or Mac bonded to the stock OS's public address would try its stale keys (macOS: "Peer
	 * removed pairing information"), and the board is not trackable across recoveries. */
	struct { uint16_t op; const uint8_t *p; uint16_t n; } s[] = {
		{0x000D, &on, 1},          /* Set LE */
		{0x002A, &off, 1},         /* Set BR/EDR: off */
		{0x002B, addr, 6},         /* Set Static Address */
		{0x0009, &off, 1},         /* Set Bondable: off, nothing is stored */
		{0x000F, name, 260},       /* Set Local Name */
		{0x0005, &on, 1},          /* Set Powered */
		/* Add Advertising: instance 1; connectable, discoverable, name in scan response */
		{0x003E, adv, sizeof(adv)},
	};
	for (unsigned i = 0; i < sizeof(s) / sizeof(s[0]); i++) {
		int r = mgmt(s[i].op, s[i].p, s[i].n);
		if (r) { kmsg("advertise: mgmt 0x%04x: %d", s[i].op, r); return -1; }
	}
	return 0;
}

/* ---- ATT server on the LE fixed channel; handles 1..5 ---- */
struct conn { int mtu; uint8_t key[32], nonce[16], queue[256]; int qlen; };

static int err_pdu(uint8_t *o, uint8_t req, uint16_t h, uint8_t code)
{
	o[0] = 0x01; o[1] = req; o[2] = h; o[3] = h >> 8; o[4] = code;
	return 5;
}

/* declaration value of characteristic handle h (2 or 4) */
static int decl(uint8_t *o, int h)
{
	o[0] = h == 2 ? 0x02 : 0x08;   /* read / write */
	o[1] = h + 1; o[2] = 0;
	memcpy(o + 3, h == 2 ? nonce_uuid : req_uuid, 16);
	return 19;
}

/* opens a request and hands it to the supervisor; the nonce is single-use either way */
static int open_req(struct conn *c, const uint8_t *m, int n)
{
	uint8_t pt[256];
	int ok = n >= 12 + 16 + 1 && n - 28 <= (int)sizeof(pt) &&
		 !aes_gcm_ad(c->key, 32, m, 12, m + 12, n - 28, c->nonce, 16, m + n - 16, pt);
	getrandom(c->nonce, 16, 0);
	if (!ok) return -1;
	int l = n - 28, s = pt[0];
	if (s < 1 || s > 32 || l < 1 + s + 8 || l > 1 + s + 64) return -1;
	char tmp[64];
	snprintf(tmp, sizeof(tmp), "%s.ble", req_path);
	FILE *f = fopen(tmp, "w");
	if (!f) return -1;
	for (int i = 0; i < s; i++) fprintf(f, "%02x", pt[1 + i]);
	fprintf(f, "\n%.*s\n", l - 1 - s, (char *)pt + 1 + s);
	if (fclose(f) || rename(tmp, req_path)) return -1;
	return 0;
}

static int result(struct conn *c, uint8_t *o, uint8_t op, const uint8_t *m, int n)
{
	if (open_req(c, m, n)) {
		kmsg("request rejected");
		sleep(2);   /* online guessing: at most one try per 2 s */
		return err_pdu(o, op, 5, 0x80);
	}
	kmsg("request accepted");
	o[0] = op == 0x18 ? 0x19 : 0x13;
	return 1;
}

static int handle(struct conn *c, const uint8_t *p, int n, uint8_t *o)
{
	uint8_t op = p[0];
	uint16_t s = n >= 3 ? get16(p + 1) : 0, e = n >= 5 ? get16(p + 3) : 0;
	switch (op) {
	case 0x02:   /* Exchange MTU */
		if (n < 3) break;
		c->mtu = s < 247 ? s : 247;
		o[0] = 0x03; o[1] = 247; o[2] = 0;
		return 3;
	case 0x10:   /* Read By Group Type: the one primary service */
		if (n == 7 && get16(p + 5) == 0x2800 && s <= 1 && e >= 1) {
			o[0] = 0x11; o[1] = 20; o[2] = 1; o[3] = 0; o[4] = 5; o[5] = 0;
			memcpy(o + 6, svc, 16);
			return 22;
		}
		return err_pdu(o, op, s, 0x0A);
	case 0x06:   /* Find By Type Value: primary service by UUID */
		if (n == 23 && get16(p + 5) == 0x2800 && !memcmp(p + 7, svc, 16) && s <= 1 && e >= 1) {
			o[0] = 0x07; o[1] = 1; o[2] = 0; o[3] = 5; o[4] = 0;
			return 5;
		}
		return err_pdu(o, op, s, 0x0A);
	case 0x08: { /* Read By Type: characteristic declarations */
		int l = 2;
		o[0] = 0x09; o[1] = 21;
		if (n == 7 && get16(p + 5) == 0x2803)
			for (int h = 2; h <= 4; h += 2)
				if (h >= s && h <= e && l + 21 <= c->mtu) {
					o[l] = h; o[l + 1] = 0;
					l += 2 + decl(o + l + 2, h);
				}
		return l > 2 ? l : err_pdu(o, op, s, 0x0A);
	}
	case 0x04: { /* Find Information: handles 1..5 and their 16-bit or 128-bit types */
		int l = 0;
		for (int h = s < 1 ? 1 : s; h <= e && h <= 5; h++) {
			int fmt = (h == 3 || h == 5) ? 2 : 1, tl = fmt == 2 ? 16 : 2;
			if (!l) { o[0] = 0x05; o[1] = fmt; l = 2; }
			if (o[1] != fmt || l + 2 + tl > c->mtu) break;
			o[l] = h; o[l + 1] = 0;
			if (fmt == 2) memcpy(o + l + 2, h == 3 ? nonce_uuid : req_uuid, 16);
			else { uint16_t t = h == 1 ? 0x2800 : 0x2803; o[l + 2] = t; o[l + 3] = t >> 8; }
			l += 2 + tl;
		}
		return l ? l : err_pdu(o, op, s, 0x0A);
	}
	case 0x0A: case 0x0C: { /* Read, Read Blob */
		if (n < 3 || (op == 0x0C && n < 5)) break;
		uint8_t v[22];
		int vl, off = op == 0x0C ? e : 0;
		if (s == 1) { memcpy(v, svc, 16); vl = 16; }
		else if (s == 2 || s == 4) vl = decl(v, s);
		else if (s == 3) { memcpy(v, c->nonce, 16); vl = 16; }
		else if (s == 5) return err_pdu(o, op, s, 0x02);
		else return err_pdu(o, op, s, 0x01);
		if (off > vl) return err_pdu(o, op, s, 0x07);
		vl -= off;
		if (vl > c->mtu - 1) vl = c->mtu - 1;
		o[0] = op + 1;
		memcpy(o + 1, v + off, vl);
		return 1 + vl;
	}
	case 0x12:   /* Write Request */
		if (n < 3) break;
		if (s != 5) return err_pdu(o, op, s, 0x03);
		return result(c, o, op, p + 3, n - 3);
	case 0x16:   /* Prepare Write (long write) */
		if (n < 5) break;
		if (s != 5) return err_pdu(o, op, s, 0x03);
		if (e != c->qlen || c->qlen + n - 5 > (int)sizeof(c->queue)) return err_pdu(o, op, 5, 0x07);
		memcpy(c->queue + c->qlen, p + 5, n - 5);
		c->qlen += n - 5;
		o[0] = 0x17;
		memcpy(o + 1, p + 1, n - 1);
		return n;
	case 0x18: { /* Execute Write */
		if (n < 2) break;
		int q = c->qlen;
		c->qlen = 0;
		if (!p[1]) { o[0] = 0x19; return 1; }
		return result(c, o, op, c->queue, q);
	}
	}
	if (op & 0x40) return 0;   /* commands: no response */
	return err_pdu(o, op, 0, 0x06);
}

#ifndef TEST
int main(int argc, char **argv)
{
	(void)argc; (void)argv;
	struct conn c = {0};
	char h[80] = "";
	FILE *f = fopen("/etc/ble.key", "r");
	if (!f || !fgets(h, sizeof(h), f)) { kmsg("no key (/etc/ble.key)"); return 1; }
	fclose(f);
	for (int i = 0; i < 32; i++)
		if (sscanf(h + 2 * i, "%2hhx", &c.key[i]) != 1) { kmsg("bad key"); return 1; }
	if (advertise()) return 1;
	kmsg("advertising");
	signal(SIGTERM, radio_off);
	signal(SIGINT, radio_off);
	struct sockaddr_l2 a = {AF_BT, 0, {0}, 4, BDADDR_LE_RANDOM};   /* ATT fixed channel */
	/* the address type must match the static address: L2CAP matches fixed channels by it */
	int fd = socket(AF_BT, SOCK_SEQPACKET | SOCK_CLOEXEC, BTPROTO_L2CAP);
	if (fd < 0 || bind(fd, (void *)&a, sizeof(a)) || listen(fd, 1)) {
		kmsg("serve: %s", strerror(errno));
		radio_off(0);
		return 1;
	}
	for (;;) {
		int cfd = accept4(fd, NULL, NULL, SOCK_CLOEXEC);
		if (cfd < 0) continue;
		/* an idle client must not hold the only connection */
		struct timeval tv = {60, 0};
		setsockopt(cfd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
		c.mtu = 23; c.qlen = 0;
		getrandom(c.nonce, 16, 0);
		kmsg("connected");
		uint8_t in[512], out[512];
		ssize_t n;
		while ((n = read(cfd, in, sizeof(in))) > 0) {
			int r = handle(&c, in, n, out);
			if (r > 0) write(cfd, out, r);
		}
		close(cfd);
		kmsg("disconnected");
	}
}
#endif
