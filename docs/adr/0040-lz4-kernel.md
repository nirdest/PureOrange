# 0040. The kernel in the FIT is LZ4, not zstd

- Status: accepted
- Date: 2026-12-10

## Context
U-Boot time is part of power-on → SSH. In the slot script, from `## Executing script` to the device tree being loaded, the vendor U-Boot spent:
- 0.57 s reading the 9.0 MB FIT from the SD card (15 MB/s);
- 0.26 s unpacking the zstd -19 kernel (2.85 MB → 7.4 MB, 28 MB/s);
- about 0.2 s on sha256 checks and copies.

A further 0.22 s from "Loading Device Tree ... OK" to "Starting kernel" is vendor U-Boot work; changing it would mean changing the bootloader. The SD read speed belongs to the bootloader as well.

## Decision
- The kernel is compressed with `lz4 -9 -BI -B6 --no-frame-crc`: LZ4 HC, independent 1 MB blocks, no frame checksum. The vendor `booti` detects it by magic and unpacks it through the same `kernel_comp_addr_r` path.
- The initrd stays zstd. The kernel unpacks it, and that is not on the Wi-Fi path (ADR 0039).
- The build container gets `lz4`.

## Consequences
- Unpacking takes 82 ms instead of 261 ms. The kernel part grows from 2.85 to 3.76 MB, about 55 ms more to read.
- Script → device tree loaded, U-Boot's own timestamps, soak 10 median:

  | Build | Time |
  |---|---|
  | LZ4 | **1.02 s** |
  | zstd, same day | 1.08 s / 1.14 s |

- FIT is 9.94 MB.
- Kernel start → verified SSH command is unchanged at 1.26 s median, 1.35 s max (10/10, including the first boot after stock). Address median 0.91 s, max 0.94 s.
- Next in U-Boot is the Tailscale layer: 5 MB, about 0.33 s to read plus its sha256, on every boot, for a service that starts after the network. Taking it out of the FIT needs another verified home for it (the apps region is written by PureOrange, `pull` runs on stock). That is a separate decision.
