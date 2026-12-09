#!/bin/sh
# Hardware test of BLE recovery (ADR 0023): like recovery-ap.sh, but the Mac sends the new
# credentials over Bluetooth LE (tests/ble-client.py) while the board is in recovery mode.
# usage: tests/recovery-ble.sh [slot]   (PYTHON: an interpreter with bleak + cryptography; PHONE=1: run the client on the phone)
set -eu
cd "$(dirname "$0")/.."
F='killall dhcpc; ip addr flush dev wlan0; sleep 95; measure 5; reboot -f'   # F must end within uart.py's 120 s wait for the reboot
PO_SLOT=${1:-} PO_ARGS=po.reboot=200 PO_FINAL="$F" tools/po boot recovery-ble >/dev/null 2>&1 &
sleep 60   # boot, then 60 s offline before recovery mode opens
if [ -n "${PHONE:-}" ]; then   # the client on the phone (PO_PHONE in local.env, venv ~/.po-ble with bleak + cryptography)
	set -a; . ./local.env; set +a
	# key and script on stdin into a private tmpfs dir, removed after the run
	{ cat ~/.config/pureorange/recovery-psk; echo; cat tests/ble-client.py; } | ssh -o BatchMode=yes -o ConnectTimeout=5 -o ServerAliveInterval=5 -o ServerAliveCountMax=3 "$PO_PHONE" \
		'sudo -n systemctl start bluetooth; d=/run/user/$(id -u)/po; umask 077; mkdir -p $d/.config/pureorange; read -r p; printf %s "$p" > $d/.config/pureorange/recovery-psk
		cat > $d/c.py; HOME=$d ~/.po-ble/bin/python $d/c.py "Test Net" "abc+12345"; r=$?; rm -rf $d; exit $r' || echo "client failed"
else
	${PYTHON:-python3} tests/ble-client.py "Test Net" "abc+12345" || echo "client failed"   # still wait for the board
fi
wait || true
L=$(ls -t results/uart/*recovery-ble*.log | head -1)
for m in "PO-BLE advertising" "PO-BLE request accepted" "PO-WIFI new network" PO-MEASURE; do
	grep -aq "$m" "$L" || { echo "FAIL: no $m in $L"; exit 1; }
done
! grep -aqE "syntax error|applet not found|: not found|PO-BLE (no key|advertise|serve)" "$L" || { echo "FAIL: error in $L"; exit 1; }
echo "PASS $L"
