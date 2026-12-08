#!/bin/sh
# Hardware test of the app runtime (ADR 0028): boot PureOrange, optionally install the trees
# from out/apps over SSH (INSTALL=1), then start each app in the /apps/rt chroot.
# usage: [INSTALL=1] tests/apps.sh [slot]
set -eu
cd "$(dirname "$0")/.."
[ -f local.env ] && { set -a; . ./local.env; set +a; }
T=$(mktemp -d); trap 'rm -rf $T' EXIT
PO_IPFILE=$T/ip PO_WAIT=1000 PO_SLOT=${1:-} PO_ARGS=po.reboot=950 \
	PO_FINAL='sleep 840; cd /; sync; umount -l /apps/rt/dev/pts /apps/rt/dev /apps/rt/proc /apps; sync; reboot -f' \
	python3 tools/uart.py apps > $T/uart.out 2>&1 &
i=0; until [ -s $T/ip ]; do [ $((i += 1)) -le 60 ] || { echo "FAIL: no PO-NET"; cat $T/uart.out; exit 1; }; sleep 2; done
P() { ssh -o UserKnownHostsFile=board/known_hosts -o BatchMode=yes root@$(cat $T/ip) "$@"; }
if [ "${INSTALL:-}" ]; then
	P 'rm -rf /apps/rt /apps/claude; mkdir /apps/rt'
	for f in rt.tar hermes.tar; do P 'tar -x -C /apps/rt' < out/apps/$f; done
	[ ! -f out/apps/codex ] || P 'cat > /apps/rt/usr/bin/codex && chmod 755 /apps/rt/usr/bin/codex' < out/apps/codex
fi
P 'mkdir -p /apps/rt/opt/po && cat > /apps/rt/opt/po/mock-llm.js' < tests/mock-llm.js
P 'sh -s' <<'EOF' 2>&1 | tee $T/r
cd /apps/rt
# the sandbox (ADR 0030): no block device, no root, the stock system out of reach
echo "sandbox: $(app /bin/sh -c 'echo $(id -u) $(ls /dev) $(touch /etc/x 2>/dev/null || echo ro)' < /dev/null)"
up() { cut -d" " -f1 /proc/uptime; }
run() { s=$(up); out=$(timeout 300 app "$@" < /dev/null 2>&1 | head -1); echo "$out | $(echo "$(up) - $s" | awk '{printf "%.1f", $1 - $3}') s"; }
gw=$(ip route | awk '/^default/ {print $3; exit}')
echo "lan: $(app /usr/bin/node -e "fetch('http://$gw/').then(() => console.log('open'), e => console.log('blocked', (e.cause || {}).code))" < /dev/null)"
echo "df: $(df -k /apps | tail -1)"
echo "claude: $(run /usr/bin/node /opt/claude-code/cli.js --version)"
echo "hermes: $(run /opt/python/bin/python3 /opt/hermes-site/bin/hermes --version)"
[ -x usr/bin/codex ] && echo "codex: $(run /usr/bin/codex --version)"
# the request path of each agent, with dummy keys: an auth error from the provider is the pass
api() { timeout 300 app "$@" < /dev/null 2>&1 | grep -oiE "invalid api key|401[^,]{0,40}|unauthorized|incorrect api key" | head -1; }
echo "claude api: $(ANTHROPIC_API_KEY=sk-ant-dummy api /usr/bin/node /opt/claude-code/cli.js -p ok)"
echo "hermes api: $(OPENROUTER_API_KEY=sk-or-dummy api /opt/python/bin/python3 /opt/hermes-site/bin/hermes -z ok --provider openrouter)"
[ -x usr/bin/codex ] && echo "codex api: $(CODEX_API_KEY=sk-dummy api /usr/bin/codex exec --skip-git-repo-check ok)"
# one full agent turn against tests/mock-llm.js: the model asks for a shell command, the agent
# runs it in the sandbox, sends the result back and prints the model's answer
app /usr/bin/node /opt/po/mock-llm.js 8099 > /tmp/mock.log 2>&1 & sleep 3
loop() { a=$1; shift; rm -f tmp/po-loop-$a; timeout 300 app "$@" < /dev/null > /tmp/loop-$a.log 2>&1
	echo "loop $a: $([ -f tmp/po-loop-$a ] && echo tool-ran) $(grep -o PO-LOOP-OK /tmp/loop-$a.log | head -1)"
	grep -q PO-LOOP-OK /tmp/loop-$a.log || tail -3 /tmp/loop-$a.log | cut -c1-200; }
M=http://127.0.0.1:8099
ANTHROPIC_BASE_URL=$M ANTHROPIC_API_KEY=sk-mock loop claude /usr/bin/node /opt/claude-code/cli.js -p "run echo" --allowedTools Bash
H="/opt/python/bin/python3 /opt/hermes-site/bin/hermes"
for kv in model.provider=custom model.base_url=$M/v1 model.default=mock model.context_length=128000; do
	app $H config set ${kv%%=*} ${kv#*=} > /dev/null; done
OPENAI_API_KEY=sk-mock loop hermes $H -z "run echo"
[ -x usr/bin/codex ] && CODEX_API_KEY=sk-mock loop codex /usr/bin/codex exec --skip-git-repo-check -m mock -c model_provider=mock \
	-c "model_providers.mock={name=\"mock\",base_url=\"$M/v1\",wire_api=\"responses\",env_key=\"CODEX_API_KEY\"}" --dangerously-bypass-approvals-and-sandbox "run echo"
kill %1; cat /tmp/mock.log | cut -c1-300
app /usr/bin/transmission-daemon -f -g /home/po/tr > /tmp/tr.log 2>&1 &
sleep 10; echo "transmission rpc: $(wget -S -O /dev/null http://127.0.0.1:9091/transmission/rpc 2>&1 | grep -o 'HTTP/1.1 [0-9]*')"
killall transmission-daemon; free | sed -n 2p
EOF
rc=0
for k in "sandbox: 1000 fd full null ptmx pts random tty urandom zero ro" "lan: blocked" "claude: 2." "hermes: Hermes Agent" "transmission rpc: HTTP/1.1 409" "claude api: ." "loop claude: tool-ran PO-LOOP-OK" "loop hermes: tool-ran PO-LOOP-OK" "loop codex: tool-ran PO-LOOP-OK" "hermes api: ." "codex api: ."; do
	grep -q "$k" $T/r || { echo "FAIL: no '$k'"; rc=1; }
done
P "killall sleep" || true   # end PO_FINAL's sleep: sync, unmount, reboot now
wait; tail -1 $T/uart.out; [ $rc = 0 ] && echo PASS; exit $rc
