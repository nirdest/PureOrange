#!/bin/sh
# Decrypt secrets/device.env.age (age identity mounted at /key) into a tmp dir inside the
# container and pack it as out/secrets.cpio. Plaintext never touches the host disk.
# Run by `tools/po secrets` after a build (needs /work/build/usr/gen_init_cpio).
set -eu
umask 077
. /src/kernel/source.env
SEC=$(mktemp -d); export SEC
age -d -i /key /src/secrets/device.env.age > $SEC/env
. $SEC/env
printf 'network={\n\tssid="%s"\n\tpsk="%s"\n}\n' "$WIFI_SSID" "$WIFI_PSK" > $SEC/wpa_supplicant.conf
printf '%s' "$SSH_HOST_KEY_B64" | base64 -d > $SEC/host_key
printf '%s\n' "$AUTHORIZED_KEYS" > $SEC/authorized_keys
touch -d @$KERNEL_EPOCH $SEC/*
/work/build/usr/gen_init_cpio -t $KERNEL_EPOCH /src/rootfs/secrets.list > /src/out/secrets.cpio
rm -rf $SEC
