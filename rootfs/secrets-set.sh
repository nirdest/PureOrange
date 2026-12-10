#!/bin/sh
# usage (via tools/po secrets-set KEY, raw value on stdin): set KEY in secrets/device.env.age.
# Decrypts and re-encrypts inside the container (ADR 0009). Values are stored base64, so any
# bytes (quotes, newlines, several authorized keys) survive. A failed decrypt aborts before
# anything is written; the new bundle replaces the old one only once fully encrypted.
set -eu
umask 077
k=$1
case $k in WIFI_SSID|WIFI_PSK|SSH_HOST_KEY|AUTHORIZED_KEYS|RECOVERY_PSK|TS_AUTHKEY|APPS_PASS) ;; *) echo "unknown key $k" >&2; exit 2;; esac
d=$(mktemp -d); trap 'rm -rf $d' EXIT
b=/src/secrets/device.env.age
if [ -e $b ]; then age -d -i /key $b > $d/env; else : > $d/env; fi
grep -v "^$k=" $d/env > $d/new || true
printf '%s=%s\n' "$k" "$(base64 -w0)" >> $d/new
age -R /src/secrets.recipients -o $b.new $d/new
mv $b.new $b
echo "$k set; run tools/po secrets to install the bundle on the board" >&2
