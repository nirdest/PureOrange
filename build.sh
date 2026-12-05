#!/bin/sh
# Build kernel + built-in initramfs + DTB inside the pinned container (Containerfile).
# Repo is mounted at /src, cache volume at /work. Artifacts land in /src/out.
set -eu
. /src/kernel/source.env
K=/work/linux O=/work/build

# Source is pinned by commit hash: git verifies content, no tarball checksum to babysit.
if [ "$(git -C $K rev-parse HEAD 2>/dev/null)" != "$KERNEL_REV" ]; then
	rm -rf $K && git init -q $K
	git -C $K fetch -q --depth 1 "$KERNEL_URL" "$KERNEL_REV"
	git -C $K -c advice.detachedHead=false checkout -q FETCH_HEAD
fi
# Pristine tree + our patches, every build: the repo is the only source of changes.
git -C $K reset -q --hard "$KERNEL_REV"
# git am: one commit per patch, so `tools/po shell` + format-patch exports only new work
for p in /src/kernel/patches/*.patch; do
	[ -e "$p" ] && git -C $K -c user.name=PureOrange -c user.email=pureorange@localhost \
		am -q --committer-date-is-author-date "$p"
done

sh /src/rootfs/userspace.sh

export ARCH=riscv CROSS_COMPILE=riscv64-linux-gnu-
export KBUILD_BUILD_TIMESTAMP="@$KERNEL_EPOCH" KBUILD_BUILD_USER=pureorange \
	KBUILD_BUILD_HOST=pureorange KBUILD_BUILD_VERSION=1 SOURCE_DATE_EPOCH=$KERNEL_EPOCH
export PO_SRC=/src PO_BUSYBOX=/opt/rv/usr/bin/busybox

# gen_init_cpio stores each file's mtime: pin them, or a rebuilt (identical) binary or a
# fresh git checkout changes the Image.
awk '$1 == "file" {print $3}' /src/rootfs/initramfs.list | while read -r f; do
	eval "touch -d @$KERNEL_EPOCH $f"
done

mkdir -p $O
# ...and with mtimes pinned in the past make would never see a changed input: always regenerate.
rm -f $O/usr/initramfs_data.cpio*
{ cat /src/kernel/rv2.config; echo 'CONFIG_INITRAMFS_SOURCE="/src/rootfs/initramfs.list"'; } > $O/fragment
make -s -C $K O=$O KCONFIG_ALLCONFIG=$O/fragment allnoconfig
# Kconfig silently drops symbols whose dependencies are unmet. Fail loudly instead.
dropped=$(grep '^CONFIG_' $O/fragment | grep -vxF -f $O/.config || true)
[ -z "$dropped" ] || { printf 'Kconfig dropped:\n%s\n' "$dropped"; exit 1; }

make -s -C $K O=$O -j"$(nproc)" Image ky/x1_orangepi-rv2.dtb

mkdir -p /src/out
cp $O/arch/riscv/boot/Image /src/out/Image
cp $O/arch/riscv/boot/dts/ky/x1_orangepi-rv2.dtb /src/out/rv2.dtb
cp $O/.config /src/out/config
cd /src/out && sha256sum Image rv2.dtb config | tee SHA256SUMS
