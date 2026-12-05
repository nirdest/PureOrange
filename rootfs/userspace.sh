#!/bin/sh
# Build the static riscv64 userspace that busybox lacks: wpa_supplicant (WPA2) and
# dropbear (SSH), from Debian sources pinned by the container snapshot (/opt/src).
# Called by build.sh; outputs in /work/rv (binaries); /work/gen/dropbearkey runs on the host.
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
