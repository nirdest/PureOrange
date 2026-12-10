#!/bin/sh
# Hardware test of the container host (ADR 0032): boot PureOrange, optionally install the tree
# from out/apps over SSH (INSTALL=1), then pull and run images as rootless podman (uid 1000).
# usage: [INSTALL=1] tests/containers.sh [slot]
set -eu
cd "$(dirname "$0")/.."
[ -f local.env ] && { set -a; . ./local.env; set +a; }
T=$(mktemp -d); trap 'rm -rf $T' EXIT
PO_IPFILE=$T/ip PO_WAIT=1000 PO_SLOT=${1:-} PO_ARGS=po.reboot=950 \
	PO_FINAL='sleep 840; cd /; sync; umount -l /apps/rt/sys/fs/cgroup /apps/rt/sys /apps/rt/run /apps/rt/dev/shm /apps/rt/dev/pts /apps/rt/dev /apps/rt/proc /apps/rt /apps; sync; reboot -f' \
	python3 tools/uart.py containers > $T/uart.out 2>&1 &
i=0; until [ -s $T/ip ]; do [ $((i += 1)) -le 60 ] || { echo "FAIL: no PO-NET"; cat $T/uart.out; exit 1; }; sleep 2; done
P() { ssh -o UserKnownHostsFile=board/known_hosts -o BatchMode=yes root@$(cat $T/ip) "$@"; }
[ -z "${INSTALL:-}" ] || P 'rm -rf /apps/rt /apps/claude; mkdir /apps/rt && tar -x -C /apps/rt' < out/apps/rt.tar
P "IP=$(cat $T/ip) sh -s" <<'EOF' 2>&1 | tee $T/r
up() { cut -d" " -f1 /proc/uptime; }
t() { s=$(up); "$@" < /dev/null > /tmp/t.out 2>&1; echo "$(awk -v a=$s -v b=$(up) 'BEGIN{printf "%.1f", b - a}') s $(grep -v WARN /tmp/t.out | tail -1)"; }
echo "info: $(app podman info --format '{{.Host.Security.Rootless}} {{.Host.CgroupsVersion}} {{.Host.Security.SECCOMPEnabled}} {{.Store.GraphDriverName}}' < /dev/null)"
echo "pull: $(t app podman pull -q --arch riscv64 docker.io/library/alpine:3.22)"
for i in 1 2; do echo "run: $(t app podman run --rm --network none alpine:3.22 true)"; done   # --arch costs 2.6 s more
echo "native: $(app podman run --rm --arch riscv64 alpine:3.22 uname -m < /dev/null)"
# rootless: --privileged gets the container's own devices, never the board's block devices
echo "devices: $(app podman run --rm --privileged --arch riscv64 alpine:3.22 sh -c 'ls /dev | grep -cE "mmcblk|nvme|mtd|loop"' < /dev/null)"
echo "internet: $(app podman run --rm --arch riscv64 alpine:3.22 wget -qO- -T10 https://example.com < /dev/null 2>&1 | grep -o '<title>.*</title>')"
# ADR 0031, 0046: no address of the board (Wi-Fi, Ethernet, tailnet, loopback, the gateway pasta
# maps) answers a container on sshd or metrics. The Wi-Fi address alone passed by accident:
# pasta copies it into the container, which then talks to itself
A=$(ip -4 -o addr | awk '{print $4}' | cut -d/ -f1 | tr '\n' ' ')
echo "lan: $(app podman run --rm --arch riscv64 alpine:3.22 sh -c "G=\$(ip route | awk '/default/{print \$3}'); for a in \$G $A; do for p in 22 9100; do nc -w3 \$a \$p </dev/null >/dev/null 2>&1 && echo HIT \$a:\$p; done; done" < /dev/null 2>&1 | grep -q HIT && echo open || echo blocked)"
for a in amd64 arm64; do echo "$a: $(t app podman run --rm --arch $a alpine:3.22 uname -m)"; done
app podman image prune -af > /dev/null < /dev/null
echo "df: $(df -k /apps | tail -1)"; free | sed -n 2p
EOF
rc=0
for k in "info: true v2 true overlay" "native: riscv64" "devices: 0" "internet: <title>" "lan: blocked" "amd64: .* x86_64" "arm64: .* aarch64"; do
	grep -q "$k" $T/r || { echo "FAIL: no '$k'"; rc=1; }
done
P "killall sleep" || true   # end PO_FINAL's sleep: sync, unmount, reboot now
wait; tail -1 $T/uart.out; [ $rc = 0 ] && echo PASS; exit $rc
