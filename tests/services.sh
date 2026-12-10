#!/bin/sh
# Hardware test of the container services (ADR 0048): boot PureOrange (slot $1, default the
# active one), wait for PO-SVC, then from this host over the LAN: Transmission RPC refuses
# without the password (401) and asks for a session id with it (409); SMB lists "downloads"
# for po and refuses a wrong password. Needs APPS_PASS (copy in ~/.config/pureorange/apps.pass).
# usage: tests/services.sh [slot]
set -u
cd "$(dirname "$0")/.."
[ -f local.env ] && { set -a; . ./local.env; set +a; }
P=$(cat ~/.config/pureorange/apps.pass) || exit 1
T=$(mktemp -d); trap 'rm -rf $T' EXIT
PO_IPFILE=$T/ip PO_WAIT=700 PO_SLOT=${1:-} PO_ARGS=po.reboot=650 PO_FINAL='sleep 600; reboot -f' \
	python3 tools/uart.py services > $T/uart.out 2>&1 &
i=0; until [ -s $T/ip ]; do [ $((i += 1)) -le 60 ] || { echo "FAIL: no PO-NET"; exit 1; }; sleep 2; done
ip=$(cat $T/ip)
S() { ssh -o UserKnownHostsFile=board/known_hosts -o BatchMode=yes root@$ip "$@"; }
i=0; until S 'dmesg | grep -q "PO-SVC samba"'; do [ $((i += 1)) -le 60 ] || break; sleep 5; done
rc=0; ok() { echo "ok: $1"; }; no() { echo "FAIL: $1"; rc=1; }
S 'dmesg | grep PO-SVC'
c=$(curl -s -o /dev/null -w %{http_code} -m 10 http://$ip:9091/transmission/rpc); [ "$c" = 401 ] && ok "rpc without password: 401" || no "rpc without password: $c"
c=$(curl -s -o /dev/null -w %{http_code} -m 10 -u po:$P http://$ip:9091/transmission/rpc); [ "$c" = 409 ] && ok "rpc with password: 409" || no "rpc with password: $c"
smbutil view "//po:$P@$ip" 2>&1 | grep -q downloads && ok "smb lists downloads" || no "smb share"
smbutil view "//po:wrong-$P@$ip" 2>&1 | grep -q downloads && no "smb took a wrong password" || ok "smb refuses a wrong password"
S 'killall sleep' || true   # end PO_FINAL: reboot now
wait; tail -1 $T/uart.out; [ $rc = 0 ] && echo PASS; exit $rc
