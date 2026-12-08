#!/bin/sh
# Build the static riscv64 userspace: busybox (only the applets below), wpa_supplicant (WPA2)
# and dropbear (SSH), from Debian sources pinned by the container snapshot (/opt/src).
# Called by build.sh; outputs in /work/rv.
set -eu
RV=/work/rv S=/work/usrc
CC=riscv64-linux-gnu-gcc
mkdir -p $RV $S
# -Os with per-function sections: the linker drops what nothing calls (static libc included)
GC="-Os -ffunction-sections -fdata-sections"
# binaries are cached; any change to the sources, this script (options, flags) or the
# toolchain or static libc invalidates them
key=$( { ls /opt/src; git -C /opt/ts rev-parse HEAD; cat "$0" /src/rootfs/blerecover/*.c; $CC --version; dpkg-query -W libc6-dev-riscv64-cross; } | sha256sum)
[ "$(cat $RV/.key 2>/dev/null)" = "$key" ] || rm -f $RV/* $RV/.sources

# wpa_supplicant: nl80211 (static libnl from /opt/rv), AP mode for the recovery access
# point, internal crypto (no OpenSSL), WPA-PSK only.
if [ ! -x $RV/wpa_supplicant ]; then
	rm -rf $S/wpa && mkdir -p $S/wpa && tar -xJf /opt/src/wpa_*.orig.tar.xz -C $S/wpa --strip-components=1
	cat > $S/wpa/wpa_supplicant/.config <<-EOF
	CONFIG_DRIVER_NL80211=y
	CONFIG_LIBNL32=y
	CONFIG_AP=y
	CONFIG_TLS=internal
	CONFIG_INTERNAL_LIBTOMMATH=y
	CONFIG_NO_CONFIG_WRITE=y
	CONFIG_NO_CONFIG_BLOBS=y
	CONFIG_BACKEND=file
	EOF
	CFLAGS="$GC -I/opt/rv/usr/include/libnl3" LDFLAGS="-static -Wl,--gc-sections -L/opt/rv/usr/lib/riscv64-linux-gnu" \
		make -s -C $S/wpa/wpa_supplicant -j"$(nproc)" CC=$CC PKG_CONFIG=true wpa_supplicant
	riscv64-linux-gnu-strip -o $RV/wpa_supplicant $S/wpa/wpa_supplicant/wpa_supplicant
fi

# dropbear: server only, key auth only (also enforced with -s), no zlib/utmp/lastlog.
if [ ! -x $RV/dropbear ]; then
	rm -rf $S/db && mkdir -p $S/db && tar -xjf /opt/src/dropbear_*.orig.tar.bz2 -C $S/db --strip-components=1
	printf '#define DROPBEAR_SVR_PASSWORD_AUTH 0\n#define DROPBEAR_X11FWD 0\n#define DROPBEAR_SVR_AGENTFWD 0\n' > $S/db/localoptions.h
	(cd $S/db && CFLAGS="$GC" LDFLAGS=-Wl,--gc-sections ./configure -q --host=riscv64-linux-gnu --enable-static --disable-zlib \
		--disable-lastlog --disable-utmp --disable-utmpx --disable-wtmp --disable-wtmpx \
		--disable-pututline --disable-pututxline >/dev/null \
	 && make -s -j"$(nproc)" PROGRAMS=dropbear)
	riscv64-linux-gnu-strip -o $RV/dropbear $S/db/dropbear
fi

# busybox: allnoconfig + the applets the board and the bench use (rootfs/*, tools/uart.py
# probes and PO_FINAL commands) and a few for debugging over UART. Fails if Kconfig drops one.
# HTTPD_BASIC_AUTH (unused): 1.37 cuts index.html off a dir URL with CGI on and restores it
# only with BASIC_AUTH, so "/" was a 404.
if [ ! -x $RV/busybox ]; then
	# kconfig stamps the version banner when it writes the config: pin it
	export SOURCE_DATE_EPOCH=$(. /src/kernel/source.env; echo $KERNEL_EPOCH)
	rm -rf $S/bb && mkdir -p $S/bb && tar -xjf /opt/src/busybox_*.orig.tar.bz2 -C $S/bb --strip-components=1
	# blerecover (ADR 0023) as an applet: libc and stdio are already in busybox, so it costs
	# only the protocol and AES-GCM (wpa_supplicant's internal crypto, same pinned source)
	mkdir -p $S/bb/miscutils/bleaes && tar -xJf /opt/src/wpa_*.orig.tar.xz -C $S/bb/miscutils/bleaes \
		--strip-components=2 --wildcards '*/src/crypto/aes*' '*/src/crypto/crypto.h' '*/src/utils/*.h'
	W=$S/bb/miscutils/bleaes
	# losetup -S SIZE: bound the loop device (lo_sizelimit) to the apps region (ADR 0027)
	sed -i -e 's/"cdPo:far" "\\0"/"cdPo:farS:" "\\0"/' -e 's/&opt_o);/\&opt_o, \&opt_S);/' \
		-e 's/char \*opt_o;/char *opt_o, *opt_S = NULL;/' \
		-e 's/set_loop(&d, argv\[0\], offset, 0, flags)/set_loop(\&d, argv[0], offset, opt_S ? xatoull(opt_S) : 0, flags)/' \
		$S/bb/util-linux/losetup.c
	[ $(grep -c opt_S $S/bb/util-linux/losetup.c) = 3 ] || { echo "losetup -S patch did not apply"; exit 1; }
	# ip rule ... uidrange A-B, ipproto N, dport N (FRA_UID_RANGE, FRA_IP_PROTO, FRA_DPORT_RANGE;
	# as numbers 20, 22, 24: the cross headers predate them): the app sandbox's network policy (ADR 0031)
	R=$S/bb/networking/libiproute/iprule.c
	sed -i -e 's/"type\\0""help\\0"$/"type\\0""help\\0""uidrange\\0""ipproto\\0""dport\\0"/' \
		-e 's/ARG_type, ARG_help,$/ARG_type, ARG_help, ARG_uidrange, ARG_ipproto, ARG_dport,/' \
		-e 's/^\t\t} else if (key == ARG_nat ||$/\t\t} else if (key == ARG_uidrange) {\n\t\t\tstruct { uint32_t start, end; } u;\n\t\t\tNEXT_ARG();\n\t\t\tif (sscanf(*argv, "%u-%u", \&u.start, \&u.end) != 2)\n\t\t\t\tinvarg_1_to_2(*argv, "uidrange");\n\t\t\taddattr_l(\&req.n, sizeof(req), 20, \&u, sizeof(u));\n\t\t} else if (key == ARG_ipproto) {\n\t\t\tuint8_t pr;\n\t\t\tNEXT_ARG();\n\t\t\tpr = get_u32(*argv, "ipproto");\n\t\t\taddattr_l(\&req.n, sizeof(req), 22, \&pr, 1);\n\t\t} else if (key == ARG_dport) {\n\t\t\tstruct { uint16_t start, end; } p;\n\t\t\tNEXT_ARG();\n\t\t\tp.start = p.end = get_u32(*argv, "dport");\n\t\t\taddattr_l(\&req.n, sizeof(req), 24, \&p, sizeof(p));\n&/' $R
	[ $(grep -cE 'uidrange|ipproto|dport' $R) = 8 ] || { echo "ip rule uidrange/ipproto/dport patch did not apply"; exit 1; }
	# protocol test on the build host first (rootfs/blerecover/test.c)
	gcc -O1 -I$W -I$W/utils -DCONFIG_NO_STDOUT_DEBUG -o $S/bletest /src/rootfs/blerecover/test.c \
		$W/crypto/aes-gcm.c $W/crypto/aes-internal.c $W/crypto/aes-internal-enc.c && $S/bletest
	cat > $S/bb/miscutils/blerecover.c <<-EOF
	//config:config BLERECOVER
	//config:	bool "blerecover (PureOrange BLE Wi-Fi recovery)"
	//config:	default n
	//applet:IF_BLERECOVER(APPLET(blerecover, BB_DIR_BIN, BB_SUID_DROP))
	//kbuild:lib-\$(CONFIG_BLERECOVER) += blerecover.o
	//usage:#define blerecover_trivial_usage ""
	//usage:#define blerecover_full_usage "Wi-Fi recovery over Bluetooth LE (started by /bin/wifi)"
	//kbuild:CFLAGS_blerecover.o := -I$W -I$W/utils -DCONFIG_NO_STDOUT_DEBUG
	#define main blerecover_main
	#include "/src/rootfs/blerecover/blerecover.c"
	#include "$W/crypto/aes-gcm.c"
	#include "$W/crypto/aes-internal.c"
	#include "$W/crypto/aes-internal-enc.c"
	EOF
	for c in STATIC LONG_OPTS BUSYBOX FEATURE_INSTALLER INCLUDE_SUSv2 \
		ASH FEATURE_SH_MATH ASH_OPTIMIZE_FOR_SIZE ASH_INTERNAL_GLOB ASH_ECHO ASH_PRINTF ASH_TEST \
		ASH_JOB_CONTROL ASH_CMDCMD FEATURE_EDITING FEATURE_TAB_COMPLETION CTTYHACK SETSID \
		BASENAME CAT CHMOD CHOWN CMP CP CUT DATE DD DF DIRNAME DU ENV FALSE HEAD FEATURE_FANCY_HEAD \
		ID LN LS MKDIR MKTEMP MV PRINTENV READLINK REALPATH RM SEQ SHA256SUM SORT STAT SYNC \
		SLEEP FEATURE_FANCY_SLEEP FLOAT_DURATION \
		TAIL FEATURE_FANCY_TAIL TEE TIMEOUT TOUCH TR FEATURE_TR_CLASSES TRUE UNAME UPTIME WC \
		ECHO PRINTF TEST TEST1 FIND FEATURE_FIND_TYPE FEATURE_FIND_NOT FEATURE_FIND_EXEC FEATURE_FIND_MAXDEPTH \
		XARGS GREP EGREP AWK SED VI LESS HEXDUMP \
		PS FREE KILL KILLALL PIDOF TOP DMESG MOUNT FEATURE_MOUNT_FLAGS UMOUNT LOSETUP CHROOT CHPST MKNOD UNSHARE TAR FEATURE_TAR_CREATE FEATURE_TAR_LONG_OPTIONS FEATURE_TAR_GNU_EXTENSIONS HALT POWEROFF REBOOT WATCHDOG \
		IP FEATURE_IP_ADDRESS FEATURE_IP_LINK FEATURE_IP_ROUTE FEATURE_IP_RULE HTTPD FEATURE_HTTPD_CGI \
		FEATURE_HTTPD_SETUID FEATURE_HTTPD_BASIC_AUTH UDHCPC UDHCPD WGET NC PING NETSTAT NTPD BLERECOVER; do echo "CONFIG_$c=y"; done > $S/bb.frag
	# busybox's allnoconfig ignores KCONFIG_ALLCONFIG: turn the list on, take defaults for the
	# options that appear, then turn off every option not listed ("select" restores what's needed)
	# (kconfig keeps the first value it reads for a symbol, so drop the "is not set" lines first)
	sed 's/^\(CONFIG_.*\)=y$/# \1 is not set/' $S/bb.frag > $S/bb.off
	on() { grep -vxF -f $S/bb.off $S/bb/.config > $S/bb.c; cat $S/bb.c $S/bb.frag > $S/bb/.config
		yes '' | make -s -C $S/bb oldconfig >/dev/null; }
	make -s -C $S/bb allnoconfig >/dev/null && on
	sed -i 's/^\(CONFIG_[A-Za-z0-9_]*\)=y$/# \1 is not set/' $S/bb/.config && on
	dropped=$(grep -vxF -f $S/bb/.config $S/bb.frag || true)
	[ -z "$dropped" ] || { printf 'busybox Kconfig dropped:\n%s\n' "$dropped"; exit 1; }
	make -s -C $S/bb -j"$(nproc)" CROSS_COMPILE=riscv64-linux-gnu- busybox >/dev/null
	cp $S/bb/busybox $RV/busybox
fi

# tailscaled (P3 layer): the official extra-small "box" (tailscaled + CLI in one binary), minus
# netstack (we use a TUN device) and plus bakedroots (Let's Encrypt roots: no CA bundle needed)
if [ ! -x $RV/tailscaled ]; then
	export PATH=/opt/go/bin:$PATH GOMODCACHE=/opt/gomod GOCACHE=/work/gocache GOTOOLCHAIN=local \
		GOFLAGS=-mod=mod GOPROXY=off
	cd /opt/ts
	TAGS=$(GOOS= GOARCH= go run ./cmd/featuretags --extra-small | tr , '\n' | grep -vx ts_omit_bakedroots | paste -sd,),ts_include_cli
	TAGS=$TAGS GOOS=linux GOARCH=riscv64 CGO_ENABLED=0 ./build_dist.sh --strip -o $RV/tailscaled ./cmd/tailscaled
	cd - >/dev/null
fi

echo "$key" > $RV/.key
