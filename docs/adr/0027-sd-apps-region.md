# 0027. Apps region: an immutable file on the SD card, reached through a bounded loop device

- Status: accepted (hardware-checked 2026-12-08)
- Date: 2026-12-08

## Context
- **Applications need persistent storage:** Transmission downloads, and later Node, Python and agent state (ADR 0025, 0026). PureOrange runs from RAM and had no block layer.
- **The owner ruled out the NVMe for now** (it holds other projects) and chose the SD card.
- **The SD card has one partition.** `mmcblk0p1` is the stock root and `/boot` at once. Only 160 MB is unallocated at the end of the card. PureOrange must never mount the stock filesystem read-write. A read-only mount is not safe either: ext4 replays a dirty journal on `ro` unless it is given `noload`, and stock warm reboots do leave dirty journals.

## Decision
- **One preallocated, immutable file on stock: `/boot/po/apps.img`** (`tools/po apps-setup`, `board/apps-setup.sh`, once per board).
  - `sync`, then `fallocate` one physical run. The script checks with `filefrag` and refuses a fragmented file.
  - `dd` zeros in place, so the extents are written data and stock reads what PureOrange wrote.
  - `mkfs.ext4 -E nodiscard`: on a regular file discard punches holes and breaks the run.
  - Rewrite the few extents mkfs leaves unwritten, check that the run did not move, then `chattr +i`. Deleting, truncating or defragmenting the file would hand its blocks back to stock while PureOrange still writes them.
  - Never shrink (`resize2fs`) or defragment the stock root.
- **The map is device-specific, so it lives outside the image.** `/boot/po/apps.cpio` carries `/etc/apps.map` (byte offset on `mmcblk0`, size, ext4 UUID). `po.cmd` appends it like `secrets.cpio`.
- **PureOrange (`/bin/apps`, started by `/init`):**
  - `losetup -o OFFSET -S SIZE /dev/loop0 /dev/mmcblk0`. `-S` is a small busybox patch (`lo_sizelimit`). The loop device covers exactly the file's bytes, so a corrupt superblock cannot make ext4 reach past them.
  - Mounts only if the superblock seen through the loop device has the ext4 magic and the recorded UUID. Otherwise it logs `PO-APPS refused`.
- **Flush before the auto reboot.** `/init` freezes the watchdog feeder first, then runs `sync` and `umount /apps`, then `reboot -f`. A hung flush still ends in a WDT reset.
- **SD host:** patch 0010 turns `sdhci0` back on (patch 0005 kept it off), with `no-1-8-v`. A card left in 1.8 V UHS signalling by a warm reset might not be readable by the boot ROM and U-Boot. The card runs at high speed, 3.3 V.
- **Kernel:** `BLOCK`, `MMC_BLOCK`, `BLK_DEV_LOOP`, `EXT4_FS`. `Image.zst` +306 KB (2.271 → 2.578 MB).

## Measured on the board (2026-12-08)
- 1 GiB region: one run of 262144 blocks. 2 GiB came out in 9–12 extents: stock's free space is split.
- Mount at 2.2 s after kernel start. Without `FEATURE_MOUNT_FLAGS` busybox passes `noatime` to ext4 as data, and ext4 rejects it, so the region mounts with the default `relatime`.
- Write → `sync` → reboot → stock `debugfs` reads the file. `e2fsck -fn` is clean.
- **Crash gate:** a WDT reset during a 600 MB `dd` (250 MB dirty, 148 MB in writeback).
  - The next PureOrange mount logs `recovery complete`, and the earlier file is intact.
  - Stock `e2fsck -fn` is clean, the state is `clean`, and the physical run is unchanged.
  - Stock booted and took SSH after every run.

## Limits
- **1 GiB.** A larger region needs several runs: dm-linear, or a dedicated partition. A partition would change the stock card's partition table, so that is the owner's call.
- **SD wear and speed.** Torrents write a lot. The NVMe is the better home once the owner agrees.
