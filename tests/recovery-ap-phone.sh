#!/bin/sh
# Hardware test of the recovery access point with a real client (ADR 0019, 0033): boot slot
# ${1:-active}, drop the station, and once "PureOrange" is on the air the phone joins with a wrong
# passphrase (must fail) and with the recovery passphrase (must get an address and the page).
# The phone (PO_PHONE in local.env) is a Linux phone with NetworkManager, reached over USB, so
# its Wi-Fi is free to switch. The passphrase goes to it on stdin (~/.config/pureorange/recovery-psk).
set -eu
cd "$(dirname "$0")/.."
set -a; . ./local.env; set +a
F='killall dhcpc; ip addr flush dev wlan0; sleep 220; measure 5; reboot -f'
PO_WAIT=330 PO_SLOT=${1:-} PO_ARGS=po.reboot=400 PO_FINAL="$F" tools/po boot recovery-ap-phone >/dev/null 2>&1 &
# join SSID with the passphrase on stdin; prints the address and page title; restores the phone's network
join() {
	ssh -o BatchMode=yes -o ConnectTimeout=5 -o ServerAliveInterval=5 -o ServerAliveCountMax=3 "$PO_PHONE" "sudo -n sh -c 'umask 077; read -r p; printf \"802-11-wireless-security.psk:%s\n\" \"\$p\" > /run/po.pw'
	home=\$(nmcli -t -f NAME,DEVICE con show --active | sed -n 's/:wlan0\$//p')
	sudo -n nmcli con delete po-test > /dev/null 2>&1
	sudo -n nmcli con add type wifi ifname wlan0 con-name po-test ssid PureOrange autoconnect no wifi-sec.key-mgmt wpa-psk \
		wifi-sec.psk-flags 2 ipv4.method auto ipv6.method disabled > /dev/null
	sudo -n nmcli --wait 30 con up po-test passwd-file /run/po.pw > /dev/null 2>&1
	echo addr=\$(ip -4 -br addr show wlan0 | grep -o '192.168.4.[0-9]*') page=\$(wget -q -T5 -O- http://192.168.4.1/ 2>/dev/null | grep -c '<title>PureOrange')
	sudo -n nmcli con delete po-test > /dev/null; sudo -n rm -f /run/po.pw
	[ -n \"\$home\" ] && sudo -n nmcli --wait 30 con up \"\$home\" > /dev/null 2>&1 || true"
}
# no phone, no test: say so instead of dying silently in a failed substitution under set -e
ssh -o BatchMode=yes -o ConnectTimeout=5 "$PO_PHONE" true 2>/dev/null || { echo "FAIL: phone unreachable over USB ($PO_PHONE)"; wait || true; exit 1; }
seen=
for i in $(seq 60); do
	ssh -o BatchMode=yes -o ConnectTimeout=5 -o ServerAliveInterval=5 -o ServerAliveCountMax=3 "$PO_PHONE" 'sudo -n iw dev wlan0 scan 2>/dev/null | grep -q "SSID: PureOrange$"' && { seen=1; break; }
	sleep 5
done
[ -n "$seen" ] || { echo "FAIL: phone did not see PureOrange"; wait || true; exit 1; }
wrong=$(echo "not-the-recovery-psk" | join); echo "wrong passphrase: $wrong"
right=$(join < ~/.config/pureorange/recovery-psk); echo "recovery passphrase: $right"
wait || true
L=$(ls -t results/uart/*recovery-ap-phone*.log | head -1)
case $wrong in "addr= page=0") ;; *) echo "FAIL: wrong passphrase got through ($wrong)"; exit 1;; esac
case $right in addr=192.168.4.*" page=1") ;; *) echo "FAIL: phone did not join ($right)"; exit 1;; esac
for m in PO-AP "PO-WPA ap up" "PO-WPA ap client joined" PO-MEASURE; do grep -aq "$m" "$L" || { echo "FAIL: no $m in $L"; exit 1; }; done
! grep -aqE "syntax error|applet not found|: not found|PO-WPA ap (no key|start failed)" "$L" || { echo "FAIL: error in $L"; exit 1; }
echo "PASS $L"
