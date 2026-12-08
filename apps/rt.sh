#!/bin/sh
# App runtime tree (Claude Code, Transmission, a shell and git for the agents' tools; Hermes adds Python) for the SD apps region (ADR 0028), built in the container:
# Debian riscv64 Node 20 (same SNAPSHOT as the image) + ripgrep + the last npm release
# that still ships cli.js (2.1.112; later ones are x64/arm64 binaries only). Out: out/apps/rt.tar
set -eu
V=2.1.112
SRI=sha512-9FUgJ0EOvILyhIqxFKNVliebiUjL68dwpEW3eGSSe0vkVDJ1c5qMDNWc22gW3zkD7zRAqtfQPSGv0t4vMM2DPA==
EPOCH=$(. /src/kernel/source.env; echo $KERNEL_EPOCH)
W=/work/apps/rt; rm -rf $W; mkdir -p $W/debs $W/root
cd $W/debs
apt-get update -qq
# the full dependency closure, as apt would install it on an empty riscv64 system (no recommends):
# the agents' tools need a shell, coreutils and git, which are Essential and so absent from a host-relative closure
touch $W/status; A="-o APT::Architecture=riscv64 -o APT::Architectures::=riscv64 -o Dir::State::status=$W/status"
apt-get download -q $A $(apt-get -s $A install --no-install-recommends nodejs ripgrep transmission-daemon dash bash coreutils grep sed findutils git \
	| awk '/^Inst / {print $2}') >/dev/null 2>&1
for d in *.deb; do dpkg-deb -x $d $W/root; done
curl -fsSL -o $W/cc.tgz https://registry.npmjs.org/@anthropic-ai/claude-code/-/claude-code-$V.tgz
[ "sha512-$(openssl dgst -sha512 -binary $W/cc.tgz | base64 -w0)" = "$SRI" ] || { echo "claude-code $V: integrity mismatch"; exit 1; }
mkdir -p $W/root/opt/claude-code && tar -xzf $W/cc.tgz -C $W/root/opt/claude-code --strip-components=1
rm -rf $W/root/usr/share/doc $W/root/usr/share/man $W/root/usr/share/lintian $W/root/usr/share/info $W/root/usr/share/locale $W/root/usr/lib/riscv64-linux-gnu/gconv $W/root/opt/claude-code/vendor/ripgrep
ln -s usr/lib $W/root/lib; ln -s usr/bin $W/root/bin   # usrmerge links (base-files makes them)
# CA store: the image's own (ca-certificates, same SNAPSHOT); Codex and OpenSSL users need it
mkdir -p $W/root/etc/ssl/certs && cp /etc/ssl/certs/ca-certificates.crt $W/root/etc/ssl/certs/
mkdir -p $W/root/tmp $W/root/proc $W/root/dev $W/root/etc $W/root/root
find $W/root -exec touch -h -d @$EPOCH {} +
mkdir -p /src/out/apps
tar --sort=name --owner=0 --group=0 --numeric-owner --mtime=@$EPOCH -C $W/root -cf /src/out/apps/rt.tar .
du -sh $W/root; ls -l /src/out/apps/rt.tar; sha256sum /src/out/apps/rt.tar
