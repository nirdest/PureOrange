#!/bin/sh
# Host-only check of tools/po slot handling (deploy / try): ssh, scp and the UART trial are
# stubbed, /boot/po lives in a temp dir. Needs out/po.itb and out/po.scr. usage: sh tests/slots.sh
set -u
cd "$(dirname "$0")/.."
T=$(mktemp -d); trap 'rm -rf $T' EXIT
mkdir -p $T/bin $T/boot $T/up
cat > $T/bin/ssh <<STUB
#!/bin/sh
[ -n "\${SSH_FAIL:-}" ] && exit 255
shift; c=\$(printf '%s' "\$*" | sed -e 's#/boot/po#$T/boot#g' -e 's#/tmp/po-up#$T/up#g' -e 's#sudo -n ##g' -e 's#chown root:root[^&]*&&##')
sh -c "\$c"
STUB
cat > $T/bin/scp <<STUB
#!/bin/sh
for a; do d=\$a; done; set -- \$(printf '%s ' "\$@" | sed 's/^-q //')
for f; do [ "\$f" = "\$d" ] || cp "\$f" $T/up/; done
STUB
cat > $T/bin/python3 <<'STUB'
#!/bin/sh
[ "$1" = tools/uart.py ] && exit "${TRIAL_RC:-0}"
exec /usr/bin/env -S python3 "$@"
STUB
chmod +x $T/bin/*
export PATH=$T/bin:$PATH
fails=0
ok()  { if "$@" >/dev/null 2>&1; then :; else echo "FAIL (expected success): $*"; fails=$((fails+1)); fi; }
bad() { if "$@" >/dev/null 2>&1; then echo "FAIL (expected refusal): $*"; fails=$((fails+1)); fi; }
slot() { cat $T/boot/slot 2>/dev/null; }
eq()  { [ "$1" = "$2" ] || { echo "FAIL: got '$1', want '$2' ($3)"; fails=$((fails+1)); }; }

ok tools/po deploy;            eq "$(slot)" "" "first deploy writes no slot file"
[ -s $T/boot/a.ok ] || { echo "FAIL: fresh board did not get slot a"; fails=$((fails+1)); }
ok tools/po try;               eq "$(slot)" "slot=a" "first try trials and promotes a"
ok tools/po deploy;            ok tools/po try; eq "$(slot)" "slot=b" "a -> b"
ok tools/po deploy;            ok tools/po try; eq "$(slot)" "slot=a" "b -> a"
bad tools/po deploy a;         eq "$(slot)" "slot=a" "explicit deploy into the active slot is refused"
TRIAL_RC=1 bad tools/po try;   eq "$(slot)" "slot=a" "a failed gate keeps the active slot"
rm $T/boot/b.ok;               bad tools/po try; eq "$(slot)" "slot=a" "incomplete pair (no marker) cannot be tried"
ok tools/po deploy; echo x >> $T/boot/b.scr
bad tools/po try;              eq "$(slot)" "slot=a" "a pair changed after install cannot be tried"
before=$(ls -l $T/boot | md5sum)
echo slot=x > $T/boot/slot;    bad tools/po deploy; bad tools/po try
: > $T/boot/slot;              bad tools/po deploy
echo slot=a > $T/boot/slot
SSH_FAIL=1 bad tools/po deploy; SSH_FAIL=1 bad tools/po try
eq "$(ls -l $T/boot | md5sum)" "$before" "nothing written on refusal"
[ $fails = 0 ] && echo "slots: all checks passed" || { echo "slots: $fails failed"; exit 1; }
