# 0047. The apps region spans several runs, joined by device-mapper linear

- Status: accepted (extends ADR 0027)
- Date: 2026-12-10

## Context
- **Why more space.** The owner asked for the agents, Transmission and an SMB share, all on the board in containers. One GiB of apps region cannot hold them plus downloads.
- **Why not NVMe.** NVMe stays off-limits for app data (owner, 2026-12-08).
- **Why one file cannot work.** The stock root has 8.4 GB free. Still, `fallocate` of 6 GiB gave nothing contiguous longer than 128 MiB, because ext4 caps an extent run at a block-group span. A single bounded loop device cannot map such a file.

## Decision
- **`board/apps-setup.sh`:** records every physical run of `/boot/po/apps.img` in file order, merging adjacent extents. It checks that the runs are unchanged after mkfs, then writes them to `/etc/apps.map`: the UUID first, then one `byte_offset byte_length` line per run.
- **`/bin/dmlinear`:** a new Rust applet of about 100 lines, unit-tested. It creates `/dev/dm-0` ("po-apps") from those runs with linear targets, through the DM ioctls, since busybox has no `dmsetup`.
- **`/bin/apps`:** mounts `/dev/dm-0` only if the ext4 superblock read through it carries the recorded UUID.
- **Kernel:** `CONFIG_MD` and `CONFIG_BLK_DEV_DM`.
- **Stock and partitions:** the stock root and the partition table are not touched. Repartitioning was rejected: shrinking the stock root from PureOrange could move blocks under the live region and rewrite the MBR beside the vendor bootinfo.

## Consequences
- **Region size:** 6 GiB, made of two runs on this card. The stock root keeps 3.4 GB free.
- **Mount time:** `/apps` is mounted 40 ms after `PO-READY`.
- **Gate:** `tests/containers.sh` with `INSTALL=1` reinstalled the runtime into the new region and passed.
- **SD wear:** torrent writes now land on the card that also holds the U-Boot env and the recovery OS.
