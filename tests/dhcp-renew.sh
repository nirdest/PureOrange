#!/bin/sh
# DHCP lease timers (ADR 0033 step 3a) without hardware: dhcpd (60 s lease) and dhcpc as riscv64
# under qemu-user on a veth pair in a container. The address must outlive the lease while the
# server answers renewals, come back at once when something else drops it, and be dropped once
# the server is gone and the lease runs out.
# usage: tests/dhcp-renew.sh   (after a build; ENGINE=docker BASE=pureorange-build in CI)
set -eu
cd "$(dirname "$0")/.."
E=${ENGINE:-podman}
$E build -q -t po-sshtest --build-arg BASE=${BASE:-localhost/pureorange-build} -f tests/sshtest.Containerfile tests > /dev/null
$E run --rm -i --cap-add NET_ADMIN --cap-add NET_RAW -v po-work:/work po-sshtest sh -s <<'IN'
set -u
ip link add wlan0 type veth peer name c0 && ip link set wlan0 up && ip link set c0 up || { echo "FAIL: no veth"; exit 1; }
cd /tmp; ln -sf /work/rv/po dhcpd; ln -sf /work/rv/po dhcpc
has() { ip -4 addr show c0 | grep -q 'inet 192.168.4.'; }
mkdir -p /apps   # the SD apps region: dhcpc keeps its last address in /apps/state
qemu-riscv64 ./dhcpd 60 & S=$!
qemu-riscv64 ./dhcpc c0 & C=$!
t=0; until has || [ $t = 10 ]; do sleep 1; t=$((t+1)); done
has && echo "ok   bound after ${t} s" || { echo "FAIL: no lease"; exit 1; }
sleep 100   # renewal due at 30 s; without an ACK the address goes at ~60 s
has && echo "ok   address held past the 60 s lease (renewed)" || { echo "FAIL: lost the address with the server up"; exit 1; }
ip addr flush dev c0   # what wpasta does when the station loses its access point
t=0; until has || [ $t = 10 ]; do sleep 1; t=$((t+1)); done
has && echo "ok   address back ${t} s after it was dropped" || { echo "FAIL: no new lease after the address was dropped"; exit 1; }
# restart: the cached address is asked for at once (INIT-REBOOT) and confirmed
[ "$(od -An -tu1 /apps/state/dhcp-c0 | tr -s ' ')" = " 192 168 4 10" ] && echo "ok   address cached" || { echo "FAIL: no cache"; exit 1; }
kill $C; sleep 1; ip addr flush dev c0; qemu-riscv64 ./dhcpc c0 & C=$!
t=0; until has || [ $t = 20 ]; do sleep 0.1; t=$((t+1)); done
[ $t -lt 10 ] && echo "ok   cached address confirmed in $t/10 s" || { echo "FAIL: INIT-REBOOT took $t/10 s"; exit 1; }
# a stale cache entry: the server refuses it and the client falls back to DISCOVER
kill $C; sleep 1; ip addr flush dev c0; printf '\300\250\004\143' > /apps/state/dhcp-c0   # 192.168.4.99
qemu-riscv64 ./dhcpc c0 & C=$!
t=0; until has || [ $t = 10 ]; do sleep 1; t=$((t+1)); done
has && [ "$(od -An -tu1 /apps/state/dhcp-c0 | tr -s ' ')" = " 192 168 4 10" ] && echo "ok   stale cache refused, new lease in ${t} s" || { echo "FAIL: stale cache"; exit 1; }
kill $S; sleep 75   # next renewal within 30 s, then 30 s of unanswered renewals
has && { echo "FAIL: address kept after the lease ran out"; exit 1; } || echo "ok   address dropped once the lease ran out"
IN
