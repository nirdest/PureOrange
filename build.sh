#!/bin/sh
# Build kernel + built-in initramfs + DTB inside the pinned container (Containerfile).
# Repo is mounted at /src, cache volume at /work. Artifacts land in /src/out.
set -eu
. /src/kernel/source.env
K=/work/linux O=/work/build

# Sources are pinned by commit hash: git verifies content, no tarball checksum to babysit.
[ -d $K/.git ] || git init -q $K
for r in "$KERNEL_URL $KERNEL_REV" "$STABLE_URL $STABLE_BASE" "$STABLE_URL $STABLE_REV"; do
	set -- $r; git -C $K cat-file -e "$2^{commit}" 2>/dev/null || git -C $K fetch -q --depth 1 "$1" "$2"
done
git -C $K am --abort 2>/dev/null || true     # a failed earlier build may leave one open
# Base = vendor + stable diff (skipping STABLE_SKIP), committed once and cached under a tag
# named after its inputs. Every build then resets to it: the repo is the only source of changes.
base=po-base-$(echo "$KERNEL_REV $STABLE_BASE $STABLE_REV $STABLE_SKIP" | sha256sum | cut -c1-12)
if ! git -C $K rev-parse -q --verify "$base" >/dev/null; then
	git -C $K reset -q --hard "$KERNEL_REV" && git -C $K clean -qfd
	git -C $K diff "$STABLE_BASE" "$STABLE_REV" | git -C $K apply -q --3way $(printf -- '--exclude=%s ' $STABLE_SKIP)
	GIT_COMMITTER_DATE="@$KERNEL_EPOCH" git -C $K -c user.name=PureOrange -c user.email=pureorange@localhost \
		commit -qm "stable: v6.6.63..v6.6.164 on the vendor tree" --date="@$KERNEL_EPOCH"
	git -C $K tag "$base"
fi
# Base + our patches. Skipped when the tree already is exactly that: rewriting a header
# like processor.h would otherwise force a full kernel rebuild every time.
head=po-head-$( { echo $base; cat /src/kernel/patches/*.patch; } | sha256sum | cut -c1-12)
if [ "$(git -C $K rev-parse -q --verify HEAD)" != "$(git -C $K rev-parse -q --verify $head)" ] \
   || [ -n "$(git -C $K status --porcelain)" ]; then
	git -C $K reset -q --hard "$base" && git -C $K clean -qfd
	# git am: one commit per patch, so `tools/po shell` + format-patch exports only new work
	for p in /src/kernel/patches/*.patch; do
		[ -e "$p" ] && git -C $K -c user.name=PureOrange -c user.email=pureorange@localhost \
			am -q --committer-date-is-author-date "$p"
	done
	git -C $K tag -f "$head" >/dev/null
fi

sh /src/rootfs/userspace.sh
sh /src/userspace/build.sh   # the Rust applets (ADR 0033) -> /work/rv/po

export ARCH=riscv CROSS_COMPILE=riscv64-linux-gnu-
export KBUILD_BUILD_TIMESTAMP="@$KERNEL_EPOCH" KBUILD_BUILD_USER=pureorange \
	KBUILD_BUILD_HOST=pureorange KBUILD_BUILD_VERSION=1 SOURCE_DATE_EPOCH=$KERNEL_EPOCH
export PO_SRC=/src PO_BUSYBOX=/work/rv/busybox

# gen_init_cpio stores each file's mtime: pin them, or a rebuilt (identical) binary or a
# fresh git checkout changes the initrd.
cat /src/rootfs/initramfs.list /src/rootfs/tailscale.list | awk '$1 == "file" {print $3}' | while read -r f; do
	eval "touch -c -d @$KERNEL_EPOCH $f"   # -c: a missing input must fail gen_init_cpio, not become empty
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
# Kernel: LZ4 HC, independent 1 MB blocks, no frame CRC (U-Boot's lz4 reader): booti unpacks
# it via the vendor env's kernel_comp_addr_r in 82 ms where zstd -19 took 261 ms, for 0.9 MB
# (55 ms) more to read (ADR 0040). Initrd: zstd -19 single-threaded, the kernel unpacks it
# (RD_ZSTD) off the Wi-Fi path. Pad the initrd to 512: the secrets cpio U-Boot appends must
# start 4-aligned, and the kernel skips zeros.
lz4 -9 -BI -B6 --no-frame-crc -qf Image Image.lz4
zstd -19 -T1 -qf initrd.cpio -o initrd.zst && truncate -s %512 initrd.zst
# Tailscale: a zstd squashfs shipped beside the FIT as /boot/po/<slot>.ts (ADR 0043), so U-Boot
# no longer reads and hashes 5 MB on every boot. The FIT layer keeps /bin/ts and the image's
# sha256, which /bin/ts checks against the loop device before mounting it
rm -rf ts.d && mkdir ts.d && cp /work/rv/tailscaled ts.d/ && ln -s tailscaled ts.d/tailscale
# timestamps: SOURCE_DATE_EPOCH (exported above) sets them all; -processors 1: byte-stable
mksquashfs ts.d ts.sqfs -noappend -quiet -all-root -no-xattrs -no-progress -comp zstd -Xcompression-level 19 -processors 1
rm -r ts.d && touch -c -d @$KERNEL_EPOCH ts.sqfs
sha256sum < ts.sqfs | cut -c1-64 > ts.sha256 && touch -c -d @$KERNEL_EPOCH ts.sha256
$O/usr/gen_init_cpio -t $KERNEL_EPOCH /src/rootfs/tailscale.list > tailscale.cpio && truncate -s %512 tailscale.cpio && rm ts.sha256
# one FIT per slot: kernel + initrd + dtb, each sha256-checked by bootm; SOURCE_DATE_EPOCH
# pins its timestamp
cp /src/board/po.its . && mkimage -q -f po.its po.itb && rm po.its
mkimage -q -A riscv -O linux -T script -C none -d /src/board/po.cmd po.scr
sha256sum Image initrd.cpio Image.lz4 initrd.zst tailscale.cpio ts.sqfs rv2.dtb po.itb po.scr config > SHA256SUMS   # no pipe: set -e sees a failure
cat SHA256SUMS
