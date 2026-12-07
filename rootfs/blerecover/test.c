/* A client session as Web Bluetooth runs it: discovery, MTU 23, nonce read, long write; then a
 * replay and a wrong key must fail. Built and run on the build host by userspace.sh. */
#define TEST
#include "blerecover.c"
#include <assert.h>
int aes_gcm_ae(const uint8_t *key, size_t key_len, const uint8_t *iv, size_t iv_len,
	       const uint8_t *plain, size_t plain_len, const uint8_t *aad, size_t aad_len,
	       uint8_t *crypt, uint8_t *tag);

static int seal(const uint8_t *key, const uint8_t *nonce, const char *ssid, const char *psk, uint8_t *m)
{
	uint8_t pt[128];
	int s = strlen(ssid), l = 1 + s + strlen(psk);
	pt[0] = s; memcpy(pt + 1, ssid, s); memcpy(pt + 1 + s, psk, strlen(psk));
	getrandom(m, 12, 0);
	aes_gcm_ae(key, 32, m, 12, pt, l, nonce, 16, m + 12, m + 12 + l);
	return 12 + l + 16;
}

int main(void)
{
	char path[] = "/tmp/blerecover-test-req";
	req_path = path;
	struct conn c = {.mtu = 23};
	getrandom(c.key, 32, 0); getrandom(c.nonce, 16, 0);
	uint8_t o[512], m[256], nonce[16];
	int n;
	n = handle(&c, (uint8_t[]){0x10, 1, 0, 0xff, 0xff, 0x00, 0x28}, 7, o);
	assert(n == 22 && o[0] == 0x11 && !memcmp(o + 6, svc, 16));
	n = handle(&c, (uint8_t[]){0x08, 1, 0, 5, 0, 0x03, 0x28}, 7, o);
	assert(n == 23 && o[0] == 0x09 && o[2] == 2);   /* MTU 23: one declaration per PDU */
	n = handle(&c, (uint8_t[]){0x08, 3, 0, 5, 0, 0x03, 0x28}, 7, o);
	assert(o[0] == 0x09 && o[2] == 4 && !memcmp(o + 7, req_uuid, 16));
	n = handle(&c, (uint8_t[]){0x04, 4, 0, 5, 0}, 5, o);
	assert(o[0] == 0x05 && o[1] == 1 && o[2] == 4);
	n = handle(&c, (uint8_t[]){0x04, 5, 0, 5, 0}, 5, o);
	assert(o[0] == 0x05 && o[1] == 2 && !memcmp(o + 4, req_uuid, 16));
	n = handle(&c, (uint8_t[]){0x0A, 3, 0}, 3, o);
	assert(n == 17 && o[0] == 0x0B);
	memcpy(nonce, o + 1, 16);
	int ml = seal(c.key, nonce, "Home Net", "pass+word 1", m);
	for (int off = 0; off < ml; off += 18) {   /* 18 bytes per Prepare Write at MTU 23 */
		uint8_t p[23] = {0x16, 5, 0, off, off >> 8};
		int k = ml - off < 18 ? ml - off : 18;
		memcpy(p + 5, m + off, k);
		assert(handle(&c, p, 5 + k, o) == 5 + k && o[0] == 0x17);
	}
	assert(handle(&c, (uint8_t[]){0x18, 1}, 2, o) == 1 && o[0] == 0x19);
	char got[128] = "";
	FILE *f = fopen(path, "r");
	fread(got, 1, sizeof(got) - 1, f); fclose(f); unlink(path);
	assert(!strcmp(got, "486f6d65204e6574\npass+word 1\n"));
	uint8_t w[300] = {0x12, 5, 0};
	memcpy(w + 3, m, ml);   /* replay: the nonce was rotated */
	assert(handle(&c, w, 3 + ml, o) == 5 && o[0] == 0x01 && o[4] == 0x80);
	uint8_t bad[32] = {0};
	ml = seal(bad, c.nonce, "x", "password", m);   /* wrong key, current nonce */
	memcpy(w + 3, m, ml);
	assert(handle(&c, w, 3 + ml, o) == 5 && o[4] == 0x80 && access(path, F_OK));
	puts("blerecover test: ok");
	return 0;
}
