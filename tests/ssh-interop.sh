#!/bin/sh
# Host-side interop test of the Rust sshd (ADR 0033 step 6) against real OpenSSH: runs /bin/po
# as sshd under qemu-riscv64 in a container with openssh-client, with a throwaway host key in
# dropbear's format and a throwaway user key. Checks what the board's tools rely on.
# usage: tests/ssh-interop.sh   (after a build; ENGINE=docker BASE=pureorange-build in CI)
set -eu
cd "$(dirname "$0")/.."
E=${ENGINE:-podman}
$E build -q -t po-sshtest --build-arg BASE=${BASE:-localhost/pureorange-build} -f tests/sshtest.Containerfile tests > /dev/null
$E run --rm -i -v "$PWD:/src" -v po-work:/work po-sshtest sh -s <<'IN'
set -u
cd /tmp
ssh-keygen -q -t ed25519 -N '' -f hk && ssh-keygen -q -t ed25519 -N '' -f u && ssh-keygen -q -t ed25519 -N '' -f other
# dropbear's ed25519 file: string "ssh-ed25519", string seed||pub (from the OpenSSH private key)
python3 - <<'PY'
import base64, struct
b = base64.b64decode(''.join(open('hk').read().split('\n')[1:-2]))
def s(b, i): n = struct.unpack('>I', b[i:i+4])[0]; return b[i+4:i+4+n], i+4+n
i = len(b'openssh-key-v1\0')
for _ in range(3): _, i = s(b, i)            # cipher, kdf, kdf options
i += 4; _, i = s(b, i); priv, _ = s(b, i)     # nkeys, public blob, private section
j = 8; _, j = s(priv, j); pub, j = s(priv, j); sk, j = s(priv, j)
w = lambda x: struct.pack('>I', len(x)) + x
open('hk.db', 'wb').write(w(b'ssh-ed25519') + w(sk[:32] + pub))
PY
cp u.pub ak
echo "[127.0.0.1]:2222 $(cut -d' ' -f1,2 hk.pub)" > kh
ln -sf /work/rv/po sshd
qemu-riscv64 ./sshd 2222 /tmp/hk.db /tmp/ak & sleep 1
S="ssh -F /dev/null -p 2222 -i u -o IdentitiesOnly=yes -o BatchMode=yes -o StrictHostKeyChecking=yes -o UserKnownHostsFile=kh -o ConnectTimeout=5"
ok=0 bad=0
t() { if [ "$2" = "$3" ]; then echo "ok   $1"; ok=$((ok+1)); else echo "FAIL $1: got [$2] want [$3]"; bad=$((bad+1)); fi; }
$S root@127.0.0.1 'exit 3' < /dev/null; t "exit status" "$?" 3
t "stdout" "$($S root@127.0.0.1 'echo out; echo err >&2' 2>/dev/null < /dev/null)" out
t "stderr" "$($S root@127.0.0.1 'echo out; echo err >&2' 2>&1 >/dev/null < /dev/null)" err
head -c 5000000 /dev/urandom > big
t "5 MB stdin->stdout" "$($S root@127.0.0.1 cat < big | sha256sum | cut -c1-16)" "$(sha256sum < big | cut -c1-16)"
t "5 MB to a file" "$($S root@127.0.0.1 'cat > /tmp/up; sha256sum < /tmp/up' < big | cut -c1-16)" "$(sha256sum < big | cut -c1-16)"
t "sh -s heredoc" "$(printf 'a=4\necho $((a*2))\n' | $S root@127.0.0.1 sh -s)" 8
t "keepalive" "$($S -o ServerAliveInterval=1 -o ServerAliveCountMax=2 root@127.0.0.1 'sleep 6; echo alive' < /dev/null)" alive
t "pty" "$($S -tt root@127.0.0.1 'tty' < /dev/null 2>/dev/null | tr -d '\r' | cut -c1-9)" /dev/pts/
t "pty exit status" "$($S -tt root@127.0.0.1 'exit 7' < /dev/null > /dev/null 2>&1; echo $?)" 7
t "shell" "$(printf 'echo $0\nexit\n' | $S -T root@127.0.0.1 2>/dev/null)" -sh
$S root@127.0.0.1 'sleep 2; echo one' < /dev/null > c1 & $S root@127.0.0.1 'sleep 2; echo two' < /dev/null > c2; wait $!
t "concurrent" "$(cat c1 c2 | tr '\n' ' ')" "one two "
t "wrong key" "$(ssh -F /dev/null -p 2222 -i other -o IdentitiesOnly=yes -o BatchMode=yes -o UserKnownHostsFile=kh root@127.0.0.1 true < /dev/null 2>&1 | grep -c 'Permission denied')" 1
t "other user" "$($S nobody@127.0.0.1 true < /dev/null 2>&1 | grep -c 'Permission denied')" 1
t "host key" "$(ssh -F /dev/null -p 2222 -i u -o BatchMode=yes -o StrictHostKeyChecking=yes -o UserKnownHostsFile=/dev/null root@127.0.0.1 true < /dev/null 2>&1 | grep -c 'verification failed')" 1
t "listener alive" "$($S root@127.0.0.1 echo still < /dev/null)" still
echo "pass=$ok fail=$bad"
[ $bad = 0 ]
IN
