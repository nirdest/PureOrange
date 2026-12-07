#!/bin/sh
# Hardware test of the recovery path (ADR 0019): boot slot ${1:-active}, drop the station, expect
# the access point within ~60 s, post new credentials through httpd + CGI, expect the
# supervisor to take them. Catches userspace regressions soak cannot (shell math, applets).
set -eu
cd "$(dirname "$0")/.."
F='killall wpa_supplicant udhcpc; ip addr flush dev wlan0; sleep 75; printf "POST /cgi-bin/wifi HTTP/1.0\r\nContent-Length: 29\r\n\r\nssid=Test+Net&psk=abc%%2B12345" | timeout 10 nc 192.168.4.1 80 | tail -1; sleep 8; measure 5; reboot -f'
PO_SLOT=${1:-} PO_ARGS=po.reboot=200 PO_FINAL="$F" tools/po boot recovery-ap >/dev/null 2>&1 || true
L=$(ls -t results/uart/*recovery-ap*.log | head -1)
for m in PO-AP "PO-WIFI new network" PO-MEASURE; do grep -aq "$m" "$L" || { echo "FAIL: no $m in $L"; exit 1; }; done
! grep -aqE "syntax error|applet not found|: not found" "$L" || { echo "FAIL: shell error in $L"; exit 1; }
echo "PASS $L"
