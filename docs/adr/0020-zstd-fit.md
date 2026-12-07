# 0020. zstd-compressed kernel and initrd in the FIT

- Status: accepted
- Date: 2026-12-07

## Context
- **Target 3 (ROADMAP)** is a base image of at most 3 MB.
- **The FIT was 8.6 MB,** with the Image (4.36 MB) and the initrd (4.66 MB) both stored uncompressed.

## Decision
- **The build compresses both parts with `zstd -19 -T1`.** Single-threaded output is byte-stable.
- **Kernel:**
  - The vendor `booti` detects the zstd magic and unpacks the Image through `kernel_comp_addr_r`, which is already set in the vendor env.
  - `booti` sizes its zstd workspace by `kernel_comp_size`. The vendor env sets that to 256 MB, so the allocation failed (268 MB).
  - `po.cmd` therefore sets `kernel_comp_size` to the real size, in RAM, never saved. The Image uses a 1 MB window (`wlog=20`), so the smaller workspace is enough.
- **Initrd:**
  - The kernel unpacks it (`RD_ZSTD`).
  - It is padded to 512 bytes, because the uncompressed secrets cpio that U-Boot appends must start at a 4-aligned offset. The kernel skips the zero padding.

## Measured
| | Before | After |
|---|---|---|
| FIT | 8.60 MB | **4.11 MB** |
| U-Boot, slot script → `Starting kernel` | 0.835 s | **0.59 s** (less to read from SD outweighs the unpacking) |
| PO-READY | 1.16 s | 1.17 s |
| Image | | +49 KB (zstd decompressor) |

Soak 10/10, IP median 7.18 s.

## Next for target 3
- A smaller initrd: most of it is wpa_supplicant (1.47 MB), dropbear, busybox and the Wi-Fi firmware (0.54 MB).
- Kernel trims from ROADMAP P2: printk buffers and crypto self-tests.
