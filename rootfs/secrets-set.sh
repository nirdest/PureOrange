#!/bin/sh
# usage (via tools/po secrets-set KEY, value on stdin): replace KEY in secrets/device.env.age.
# Decrypts and re-encrypts inside the container; plaintext stays in a tmp dir here (ADR 0009).
set -eu
umask 077
k=$1
case $k in WIFI_SSID|WIFI_PSK|SSH_HOST_KEY_B64|AUTHORIZED_KEYS) ;; *) echo "unknown key $k" >&2; exit 2;; esac
v=$(cat)
case $v in *"'"*) echo "value must not contain a single quote" >&2; exit 2;; esac
d=$(mktemp -d); trap 'rm -rf $d' EXIT
age -d -i /key /src/secrets/device.env.age | grep -v "^$k=" > $d/env || true
printf "%s='%s'\n" "$k" "$v" >> $d/env
age -R /src/secrets.recipients -o /src/secrets/device.env.age $d/env
echo "$k updated; run tools/po secrets to install it on the board" >&2
