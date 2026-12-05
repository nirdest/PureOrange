#!/bin/sh
# Build the static riscv64 userspace that busybox lacks: wpa_supplicant (WPA2) and
# dropbear (SSH), from Debian sources pinned by the container snapshot (/opt/src).
# Also generates per-device files from gitignored inputs (local.env, secrets/).
# Called by build.sh; outputs in /work/rv (binaries) and /work/gen (generated files).
set -eu
RV=/work/rv GEN=/work/gen S=/work/usrc
CC=riscv64-linux-gnu-gcc
mkdir -p $RV $GEN $S
# binaries are cached; a new source set (snapshot bump) invalidates them
[ "$(cat $RV/.sources 2>/dev/null)" = "$(ls /opt/src)" ] || rm -f $RV/* $GEN/dropbearkey

# wpa_supplicant: WEXT driver (no libnl), internal crypto (no OpenSSL), WPA-PSK only.
if [ ! -x $RV/wpa_supplicant ]; then
	rm -rf $S/wpa && mkdir -p $S/wpa && tar -xJf /opt/src/wpa_*.orig.tar.xz -C $S/wpa --strip-components=1
	cat > $S/wpa/wpa_supplicant/.config <<-EOF
	CONFIG_DRIVER_WEXT=y
	CONFIG_TLS=internal
	CONFIG_INTERNAL_LIBTOMMATH=y
	CONFIG_NO_CONFIG_WRITE=y
	CONFIG_NO_CONFIG_BLOBS=y
	CONFIG_BACKEND=file
	EOF
	CFLAGS=-Os LDFLAGS=-static make -s -C $S/wpa/wpa_supplicant -j"$(nproc)" CC=$CC wpa_supplicant
	riscv64-linux-gnu-strip -o $RV/wpa_supplicant $S/wpa/wpa_supplicant/wpa_supplicant
fi

# dropbear: server only, key auth only (also enforced with -s), no zlib/utmp/lastlog.
if [ ! -x $RV/dropbear ] || [ ! -x $GEN/dropbearkey ]; then
	rm -rf $S/db && mkdir -p $S/db && tar -xjf /opt/src/dropbear_*.orig.tar.bz2 -C $S/db --strip-components=1
	printf '#define DROPBEAR_SVR_PASSWORD_AUTH 0\n#define DROPBEAR_X11FWD 0\n#define DROPBEAR_SVR_AGENTFWD 0\n' > $S/db/localoptions.h
	cp -a $S/db $S/db-host
	# host-side dropbearkey, only to generate the persistent host key below
	(cd $S/db-host && ./configure -q --disable-zlib >/dev/null && make -s -j"$(nproc)" PROGRAMS=dropbearkey)
	cp $S/db-host/dropbearkey $GEN/dropbearkey
	(cd $S/db && ./configure -q --host=riscv64-linux-gnu --enable-static --disable-zlib \
		--disable-lastlog --disable-utmp --disable-utmpx --disable-wtmp --disable-wtmpx \
		--disable-pututline --disable-pututxline >/dev/null \
	 && make -s -j"$(nproc)" PROGRAMS=dropbear)
	riscv64-linux-gnu-strip -o $RV/dropbear $S/db/dropbear
fi

ls /opt/src > $RV/.sources

# Per-device inputs (never in git): Wi-Fi credentials, SSH host key, authorized keys.
. /src/local.env
mkdir -p /src/secrets
[ -s /src/secrets/dropbear_ed25519_host_key ] ||
	$GEN/dropbearkey -t ed25519 -f /src/secrets/dropbear_ed25519_host_key >/dev/null
[ -s /src/secrets/authorized_keys ] || { echo "missing secrets/authorized_keys" >&2; exit 1; }
printf 'network={\n\tssid="%s"\n\tpsk="%s"\n}\n' "$PO_WIFI_SSID" "$PO_WIFI_PSK" > $GEN/wpa_supplicant.conf
