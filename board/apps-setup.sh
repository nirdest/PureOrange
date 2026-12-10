#!/bin/sh
# Runs on the stock OS as root (tools/po apps-setup): create the apps region of ADR 0027, 0047.
# A zero-filled, immutable file on the stock root holds an ext4. PureOrange never mounts the
# stock filesystem: it joins the file's block runs on mmcblk0 with device-mapper linear
# (/bin/dmlinear), so the file must never move (+i: no delete, truncate or defrag). ext4 hands
# out runs of at most 128 MiB. The map goes to /boot/po/apps.cpio, which po.cmd appends.
set -eu
F=/boot/po/apps.img MB=${1:-1024}
[ ! -e $F ] || { echo "$F exists; refusing (chattr -i and rm it by hand to start over)" >&2; exit 1; }
# fallocate asks mballoc for the whole run at once (plain dd got scattered blocks); dd then writes
# the zeros in place, so the extents are real data and stock reads what PureOrange wrote
sync   # blocks freed by a recent rm come back only after the journal commits
fallocate -l ${MB}M $F
# filefrag -v rows: "N: logical..: physical_start.. physical_end: length:" (4 KiB blocks); the
# runs, in file order, as "first_block length" (adjacent extents merged); logical order must
# follow physical extents one by one, which filefrag lists in logical order
runs() { filefrag -v -b4096 $F | awk -F'[:.]+' '/^ *[0-9]+:/ { s=$4+0; e=$5+0
	if (n++ && s == pe + 1) { len += e - s + 1 } else { if (n > 1) print first, len; first = s; len = e - s + 1 }
	pe = e } END { if (n) print first, len }'; }
runs=$(runs)   # the check that matters later: the same runs after mkfs
dd if=/dev/zero of=$F bs=4M count=$((MB / 4)) conv=notrunc,fsync status=none
# nodiscard: on a regular file discard punches holes and breaks the run; dd already zeroed it
mkfs.ext4 -q -F -L po-apps -E nodiscard,lazy_itable_init=1,lazy_journal_init=1 $F
# mkfs zero-ranges a few blocks (unwritten extents: stock would read zeros, not what
# PureOrange wrote); write those zeros for real so stock sees the same bytes
filefrag -v -b4096 $F | awk -F'[:.]+' '/unwritten/ {print $2+0, $3-$2+1}' | while read o n; do
	dd if=/dev/zero of=$F bs=4096 seek=$o count=$n conv=notrunc status=none
done
sync
[ "$(runs)" = "$runs" ] || { echo "a run moved during mkfs" >&2; exit 1; }
[ $(($(echo "$runs" | awk '{t += $2} END {print t}') * 4096)) -eq $(stat -c %s $F) ] || { echo "extent length mismatch" >&2; exit 1; }
chattr +i $F
part=$(cat /sys/class/block/$(basename $(findmnt -no SOURCE /))/start)   # 512-byte sectors
uuid=$(blkid -o value -s UUID $F)
d=$(mktemp -d); mkdir $d/etc
{ echo "$uuid"; echo "$runs" | while read b n; do echo "$((part * 512 + b * 4096)) $((n * 4096))"; done; } > $d/etc/apps.map
(cd $d && echo etc/apps.map | cpio -o -H newc --quiet) > /boot/po/apps.cpio
cat $d/etc/apps.map; rm -r $d
