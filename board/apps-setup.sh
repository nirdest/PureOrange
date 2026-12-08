#!/bin/sh
# Runs on the stock OS as root (tools/po apps-setup): create the apps region of ADR 0027.
# A zero-filled, immutable file on the stock root holds an ext4. PureOrange never mounts the
# stock filesystem: it reaches the file through a loop device bounded to the file's blocks on
# mmcblk0, so the file must be one contiguous run and must never move (+i: no delete,
# truncate or defrag). The map goes to /boot/po/apps.cpio, which po.cmd appends to the initrd.
set -eu
F=/boot/po/apps.img MB=${1:-1024}   # ponytail: one run only; above ~1 GiB stock's free space
# splits it (2 GiB came out in 12 extents): map several runs with dm-linear when that matters
[ ! -e $F ] || { echo "$F exists; refusing (chattr -i and rm it by hand to start over)" >&2; exit 1; }
# fallocate asks mballoc for the whole run at once (plain dd got scattered blocks); dd then writes
# the zeros in place, so the extents are real data and stock reads what PureOrange wrote
sync   # blocks freed by a recent rm come back only after the journal commits
fallocate -l ${MB}M $F
# filefrag -v rows: "N: logical..: physical_start.. physical_end: length:" (4 KiB blocks)
run() { filefrag -v -b4096 $F | awk -F'[:.]+' '/^ *[0-9]+:/ { s=$4+0; e=$5+0
	if (n++ && s != pe + 1) bad=1; if (n == 1) first=s; pe=e }
	END { if (bad || !n) print "x"; else print first, pe - first + 1 }'; }
run=$(run)   # the check that matters later: same first block, same length
[ "$run" != x ] || { rm $F; echo "no contiguous ${MB} MiB run free; try a smaller size" >&2; exit 1; }
dd if=/dev/zero of=$F bs=4M count=$((MB / 4)) conv=notrunc,fsync status=none
# nodiscard: on a regular file discard punches holes and breaks the run; dd already zeroed it
mkfs.ext4 -q -F -L po-apps -E nodiscard,lazy_itable_init=1,lazy_journal_init=1 $F
# mkfs zero-ranges a few blocks (unwritten extents: stock would read zeros, not what
# PureOrange wrote); write those zeros for real so stock sees the same bytes
filefrag -v -b4096 $F | awk -F'[:.]+' '/unwritten/ {print $2+0, $3-$2+1}' | while read o n; do
	dd if=/dev/zero of=$F bs=4096 seek=$o count=$n conv=notrunc status=none
done
sync
[ "$(run)" = "$run" ] || { echo "the run moved during mkfs" >&2; exit 1; }
set -- $run
[ $(($2 * 4096)) -eq $(stat -c %s $F) ] || { echo "extent length mismatch" >&2; exit 1; }
chattr +i $F
part=$(cat /sys/class/block/$(basename $(findmnt -no SOURCE /))/start)   # 512-byte sectors
uuid=$(blkid -o value -s UUID $F)
d=$(mktemp -d); mkdir $d/etc
echo "$((part * 512 + $1 * 4096)) $(stat -c %s $F) $uuid" > $d/etc/apps.map
(cd $d && echo etc/apps.map | cpio -o -H newc --quiet) > /boot/po/apps.cpio
cat $d/etc/apps.map; rm -r $d
