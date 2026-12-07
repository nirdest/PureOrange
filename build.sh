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
# zstd -19, single-threaded (byte-stable): booti unpacks the Image to kernel_addr_r via the
# vendor env's kernel_comp_addr_r; the kernel unpacks the initrd (RD_ZSTD). Pad the initrd
# to 512: the secrets cpio U-Boot appends must start 4-aligned, and the kernel skips zeros.
zstd -19 -T1 --zstd=wlog=20 -qf Image -o Image.zst   # window 1 MB < kernel_comp_size
zstd -19 -T1 -qf initrd.cpio -o initrd.zst && truncate -s %512 initrd.zst
$O/usr/gen_init_cpio -t $KERNEL_EPOCH /src/rootfs/tailscale.list | zstd -19 -T1 -q > tailscale.zst && truncate -s %512 tailscale.zst
# Transmission layer (ADR 0026): the daemon and the shared libraries it needs (DT_NEEDED
# closure) from Debian's riscv64 packages in /opt/tr, plus the dynamic loader
need() { riscv64-linux-gnu-readelf -d "$1" | sed -n 's/.*Shared library: \[\(.*\)\]/\1/p'; }
{ echo "dir /usr 0755 0 0"; echo "dir /usr/bin 0755 0 0"; echo "dir /lib 0755 0 0"
  echo "dir /lib/riscv64-linux-gnu 0755 0 0"
  echo "file /usr/bin/transmission-daemon /opt/tr/usr/bin/transmission-daemon 0755 0 0"
  todo=/opt/tr/usr/bin/transmission-daemon seen=
  while [ -n "$todo" ]; do set -- $todo; f=$1; shift; todo="$*"
	for l in $(need $f); do
		case " $seen " in *" $l "*) continue;; esac; seen="$seen $l"
		p=$(readlink -f $(find /opt/tr/usr/lib /opt/tr/lib -name "$l" | head -1))
		echo "file /lib/riscv64-linux-gnu/$l $p 0755 0 0"; todo="$todo $p"
	done
  done
  echo "slink /lib/ld-linux-riscv64-lp64d.so.1 riscv64-linux-gnu/ld-linux-riscv64-lp64d.so.1 0777 0 0"
} | sort -k2,2 -u > transmission.list
find /opt/tr -type f -exec touch -h -d @$KERNEL_EPOCH {} +
$O/usr/gen_init_cpio -t $KERNEL_EPOCH transmission.list | zstd -19 -T1 -q > transmission.zst && truncate -s %512 transmission.zst
# one FIT per slot: kernel + initrd + dtb, each sha256-checked by bootm; SOURCE_DATE_EPOCH
# pins its timestamp
cp /src/board/po.its . && mkimage -q -f po.its po.itb && rm po.its
mkimage -q -A riscv -O linux -T script -C none -d /src/board/po.cmd po.scr
sha256sum Image initrd.cpio Image.zst initrd.zst tailscale.zst transmission.zst rv2.dtb po.itb po.scr config > SHA256SUMS   # no pipe: set -e sees a failure
cat SHA256SUMS
