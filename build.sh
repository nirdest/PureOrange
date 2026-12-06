#!/bin/sh
# Build kernel + built-in initramfs + DTB inside the pinned container (Containerfile).
# Repo is mounted at /src, cache volume at /work. Artifacts land in /src/out.
set -eu
. /src/kernel/source.env
K=/work/linux O=/work/build

# Source is pinned by commit hash: git verifies content, no tarball checksum to babysit.
# HEAD is our last patch after a build, so test for the pinned commit, not HEAD.
if ! git -C $K cat-file -e "$KERNEL_REV^{commit}" 2>/dev/null; then
	rm -rf $K && git init -q $K
	git -C $K fetch -q --depth 1 "$KERNEL_URL" "$KERNEL_REV"
	git -C $K -c advice.detachedHead=false checkout -q FETCH_HEAD
fi
# Pristine tree + our patches, every build: the repo is the only source of changes.
git -C $K am --abort 2>/dev/null || true     # a failed earlier build may leave one open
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
# fresh git checkout changes the initrd.
awk '$1 == "file" {print $3}' /src/rootfs/initramfs.list | while read -r f; do
	eval "touch -d @$KERNEL_EPOCH $f"
done

mkdir -p $O
cp /src/kernel/rv2.config $O/fragment
make -s -C $K O=$O KCONFIG_ALLCONFIG=$O/fragment allnoconfig
# Kconfig silently drops symbols whose dependencies are unmet. Fail loudly instead.
dropped=$(grep '^CONFIG_' $O/fragment | grep -vxF -f $O/.config || true)
[ -z "$dropped" ] || { printf 'Kconfig dropped:\n%s\n' "$dropped"; exit 1; }

make -s -C $K O=$O -j"$(nproc)" Image ky/x1_orangepi-rv2.dtb

# Userspace is a separate initrd (ADR 0008); gen_init_cpio is built with the kernel.
mkdir -p /src/out && cd /src/out
$O/usr/gen_init_cpio -t $KERNEL_EPOCH /src/rootfs/initramfs.list > initrd.cpio
cp $O/arch/riscv/boot/Image Image
cp $O/arch/riscv/boot/dts/ky/x1_orangepi-rv2.dtb rv2.dtb
cp $O/.config config
# one FIT per slot: kernel + initrd + dtb, each sha256-checked by bootm; SOURCE_DATE_EPOCH
# pins its timestamp
cp /src/board/po.its . && mkimage -q -f po.its po.itb && rm po.its
mkimage -q -A riscv -O linux -T script -C none -d /src/board/po.cmd po.scr
sha256sum Image initrd.cpio rv2.dtb po.itb po.scr config > SHA256SUMS   # no pipe: set -e sees a failure
cat SHA256SUMS
