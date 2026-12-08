#!/bin/sh
# Hardware test of the app runtime (ADR 0028): boot PureOrange, optionally install the trees
# from out/apps over SSH (INSTALL=1), then start each app in the /apps/rt chroot.
# usage: [INSTALL=1] tests/apps.sh [slot]
set -eu
cd "$(dirname "$0")/.."
[ -f local.env ] && { set -a; . ./local.env; set +a; }
T=$(mktemp -d); trap 'rm -rf $T' EXIT
PO_IPFILE=$T/ip PO_WAIT=1000 PO_SLOT=${1:-} PO_ARGS=po.reboot=950 \
	PO_FINAL='sleep 840; cd /; sync; umount -l /apps/rt/proc /apps/rt/dev /apps; sync; reboot -f' \
	python3 tools/uart.py apps > $T/uart.out 2>&1 &
i=0; until [ -s $T/ip ]; do [ $((i += 1)) -le 60 ] || { echo "FAIL: no PO-NET"; cat $T/uart.out; exit 1; }; sleep 2; done
P() { ssh -o UserKnownHostsFile=board/known_hosts -o BatchMode=yes root@$(cat $T/ip) "$@"; }
if [ "${INSTALL:-}" ]; then
	P 'rm -rf /apps/rt /apps/claude; mkdir /apps/rt'
	for f in rt.tar hermes.tar; do P 'tar -x -C /apps/rt' < out/apps/$f; done
	[ ! -f out/apps/codex ] || P 'cat > /apps/rt/usr/bin/codex && chmod 755 /apps/rt/usr/bin/codex' < out/apps/codex
fi
P 'sh -s' <<'EOF' 2>&1 | tee $T/r
cd /apps/rt; mount -t proc proc proc; mount -o bind /dev dev; cp /etc/resolv.conf etc/
export HOME=/root NODE_OPTIONS=--use-bundled-ca PYTHONPATH=/opt/hermes-site
up() { cut -d" " -f1 /proc/uptime; }
run() { s=$(up); out=$(timeout 300 chroot . "$@" < /dev/null 2>&1 | head -1); echo "$out | $(echo "$(up) - $s" | awk '{printf "%.1f", $1 - $3}') s"; }
echo "df: $(df -k /apps | tail -1)"
echo "claude: $(run /usr/bin/node /opt/claude-code/cli.js --version)"
echo "hermes: $(run /opt/python/bin/python3 /opt/hermes-site/bin/hermes --version)"
[ -x usr/bin/codex ] && echo "codex: $(run /usr/bin/codex --version)"
# the request path of each agent, with dummy keys: an auth error from the provider is the pass
api() { timeout 300 chroot . "$@" < /dev/null 2>&1 | grep -oiE "invalid api key|401[^,]{0,40}|unauthorized|incorrect api key" | head -1; }
echo "claude api: $(ANTHROPIC_API_KEY=sk-ant-dummy api /usr/bin/node /opt/claude-code/cli.js -p ok)"
echo "hermes api: $(OPENROUTER_API_KEY=sk-or-dummy api /opt/python/bin/python3 /opt/hermes-site/bin/hermes -z ok --provider openrouter)"
[ -x usr/bin/codex ] && echo "codex api: $(CODEX_API_KEY=sk-dummy api /usr/bin/codex exec --skip-git-repo-check ok)"
mkdir -p tr; chroot . /usr/bin/transmission-daemon -f -g /tr > /tmp/tr.log 2>&1 &
sleep 10; echo "transmission rpc: $(wget -S -O /dev/null http://127.0.0.1:9091/transmission/rpc 2>&1 | grep -o 'HTTP/1.1 [0-9]*')"
killall transmission-daemon; free | sed -n 2p
EOF
rc=0
for k in "claude: 2." "hermes: Hermes Agent" "transmission rpc: HTTP/1.1 409" "claude api: ." "hermes api: ." "codex api: ."; do
	grep -q "$k" $T/r || { echo "FAIL: no '$k'"; rc=1; }
done
P "killall sleep" || true   # end PO_FINAL's sleep: sync, unmount, reboot now
wait; tail -1 $T/uart.out; [ $rc = 0 ] && echo PASS; exit $rc
