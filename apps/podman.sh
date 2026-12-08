#!/bin/sh
# Container host tree for the SD apps region (ADR 0032), built in the container: rootless
# podman + crun + conmon, pasta for the network, newuidmap/newgidmap for the user namespace,
# and two static qemu-user binaries for foreign-arch images. Debian riscv64, same SNAPSHOT
# as the image. Out: out/apps/rt.tar (unpacked into /apps/rt on the board).
set -eu
EPOCH=$(. /src/kernel/source.env; echo $KERNEL_EPOCH)
W=/work/apps/rt; rm -rf $W; mkdir -p $W/debs $W/root
cd $W/debs
apt-get update -qq
# the dependency closure on an empty riscv64 system (no recommends)
touch $W/status; A="-o APT::Architecture=riscv64 -o APT::Architectures::=riscv64 -o Dir::State::status=$W/status"
apt-get download -q $A $(apt-get -s $A install --no-install-recommends podman crun conmon passt uidmap qemu-user \
	| awk '/^Inst / {print $2}') >/dev/null 2>&1
for d in *.deb; do dpkg-deb -x $d $W/root; done
R=$W/root
# qemu-user: keep the two foreign arches worth running (static binaries, registered with F)
find $R/usr/bin -name 'qemu-*' ! -name qemu-x86_64 ! -name qemu-aarch64 -delete
rm -rf $R/usr/share/doc $R/usr/share/man $R/usr/share/lintian $R/usr/share/info $R/usr/share/locale \
	$R/usr/lib/riscv64-linux-gnu/gconv
ln -s usr/lib $R/lib; ln -s usr/bin $R/bin; ln -s usr/sbin $R/sbin   # usrmerge links
mkdir -p $R/etc/ssl/certs && cp /etc/ssl/certs/ca-certificates.crt $R/etc/ssl/certs/
# the one user: uid 1000 runs podman, its containers' ids map to 100000-165535
echo 'root:x:0:0::/root:/bin/sh' > $R/etc/passwd; echo 'po:x:1000:1000::/home/po:/bin/sh' >> $R/etc/passwd
echo 'root:x:0:' > $R/etc/group; echo 'po:x:1000:' >> $R/etc/group
echo 'po:100000:65536' > $R/etc/subuid; cp $R/etc/subuid $R/etc/subgid
mkdir -p $R/etc/containers
cat > $R/etc/containers/containers.conf <<'EOF'
[containers]
keyring = false
[engine]
runtime = "crun"
cgroup_manager = "cgroupfs"
events_logger = "file"
EOF
echo 'unqualified-search-registries = ["docker.io"]' > $R/etc/containers/registries.conf
[ -f $R/etc/containers/policy.json ] || echo '{"default":[{"type":"insecureAcceptAnything"}]}' > $R/etc/containers/policy.json
mkdir -p $R/var/tmp $R/tmp $R/proc $R/dev $R/sys $R/run $R/home/po $R/root
find $R -exec touch -h -d @$EPOCH {} +
mkdir -p /src/out/apps
tar --sort=name --owner=0 --group=0 --numeric-owner --mtime=@$EPOCH -C $R -cf /src/out/apps/rt.tar .
du -sh $R; ls -l /src/out/apps/rt.tar; sha256sum /src/out/apps/rt.tar
