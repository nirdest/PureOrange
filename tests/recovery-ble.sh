#!/bin/sh
# Hardware test of BLE recovery (ADR 0023): like recovery-ap.sh, but the Mac sends the new
# credentials over Bluetooth LE (tests/ble-client.py) while the board is in recovery mode.
# usage: tests/recovery-ble.sh [slot]   (PYTHON: an interpreter with bleak + cryptography)
set -eu
cd "$(dirname "$0")/.."
F='killall wpa_supplicant udhcpc; ip addr flush dev wlan0; sleep 95; measure 5; reboot -f'   # F must end within uart.py's 120 s wait for the reboot
PO_SLOT=${1:-} PO_ARGS=po.reboot=200 PO_FINAL="$F" tools/po boot recovery-ble >/dev/null 2>&1 &
sleep 60   # boot, then 60 s offline before recovery mode opens
${PYTHON:-python3} tests/ble-client.py "Test Net" "abc+12345" || echo "client failed"   # still wait for the board
wait || true
L=$(ls -t results/uart/*recovery-ble*.log | head -1)
for m in "PO-BLE advertising" "PO-BLE request accepted" "PO-WIFI new network" PO-MEASURE; do
	grep -aq "$m" "$L" || { echo "FAIL: no $m in $L"; exit 1; }
done
! grep -aqE "syntax error|applet not found|: not found|PO-BLE (no key|advertise|serve)" "$L" || { echo "FAIL: error in $L"; exit 1; }
echo "PASS $L"
