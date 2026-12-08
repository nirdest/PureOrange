#!/bin/sh
# Decrypt secrets/device.env.age (age identity at /key) and write the secrets cpio to stdout:
# tools/po secrets streams it straight to the board, so plaintext never touches the host
# disk; inside the container it lives only in a tmp dir (ADR 0009).
# Bundle format: KEY=<base64 of the raw value>, one per line (tools/po secrets-set writes it).
set -eu
umask 077
. /src/kernel/source.env
SEC=$(mktemp -d); export SEC
trap 'rm -rf $SEC' EXIT
age -d -i /key /src/secrets/device.env.age > $SEC/env
get() { v=$(sed -n "s/^$1=//p" $SEC/env); [ -n "$v" ] || { echo "bundle lacks $1" >&2; exit 1; }; printf %s "$v" | base64 -d; }
ssid=$(get WIFI_SSID); pass=$(get WIFI_PSK)
case ${#pass} in [89]|[1-5][0-9]|6[0-3]) ;; *) echo "WIFI_PSK must be 8..63 characters" >&2; exit 1;; esac
# hex SSID and the derived 256-bit PSK (IEEE 802.11i PBKDF2): no quoting issues, and the
# passphrase itself never reaches the board
hexssid=$(printf %s "$ssid" | od -An -v -tx1 | tr -d ' \n')
psk=$(openssl kdf -keylen 32 -kdfopt digest:SHA1 -kdfopt "pass:$pass" -kdfopt "salt:$ssid" \
	-kdfopt iter:4096 PBKDF2 | tr -d ':\n' | tr A-F a-f)
printf 'network={\n\tssid=%s\n\tpsk=%s\n}\n' "$hexssid" "$psk" > $SEC/wpa_supplicant.conf
# recovery access point (P5): fixed SSID, WPA2 PSK derived the same way
ap=$(get RECOVERY_PSK)
case ${#ap} in [89]|[1-5][0-9]|6[0-3]) ;; *) echo "RECOVERY_PSK must be 8..63 characters" >&2; exit 1;; esac
openssl kdf -keylen 32 -kdfopt digest:SHA1 -kdfopt "pass:$ap" -kdfopt salt:PureOrange \
	-kdfopt iter:4096 PBKDF2 | tr -d ':\n' | tr A-F a-f > $SEC/ap.psk
# BLE recovery key (ADR 0023): same passphrase, own salt, slow KDF (the request is offline-guessable)
openssl kdf -keylen 32 -kdfopt digest:SHA256 -kdfopt "pass:$ap" -kdfopt "salt:PureOrange BLE recovery" \
	-kdfopt iter:600000 PBKDF2 | tr -d ':\n' | tr A-F a-f > $SEC/ble.key
# optional: Tailscale auth key (rootfs/ts runs only if it is non-empty)
sed -n 's/^TS_AUTHKEY=//p' $SEC/env | base64 -d > $SEC/ts.key
# optional: the agents' provider keys, handed to them by /bin/app (ADR 0030); values are one line
grep -E '^(ANTHROPIC_API_KEY|CLAUDE_CODE_OAUTH_TOKEN|CODEX_API_KEY|OPENAI_API_KEY|OPENROUTER_API_KEY)=' $SEC/env |
	while IFS== read -r k v; do printf '%s=%s\n' "$k" "$(printf %s "$v" | base64 -d)"; done > $SEC/apps.env
get SSH_HOST_KEY > $SEC/host_key
get AUTHORIZED_KEYS > $SEC/authorized_keys
touch -d @$KERNEL_EPOCH $SEC/*
/work/build/usr/gen_init_cpio -t $KERNEL_EPOCH /src/rootfs/secrets.list
