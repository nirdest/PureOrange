# 0037. The vendor boot chain, and how PureOrange could boot without UART

- Status: superseded in part by ADR 0042 (options 1 and 2 implemented after the owner widened the limits, 2026-12-10)
- Date: 2026-12-10

## Context
The owner asked to stop treating the vendor bootloader setup as fixed. The constraints stay as they were: no SPI-NOR writes, no OTP or eFuse changes, and no bootloader replacement without approval and a proven hardware recovery path. Every finding here comes from read-only work: reads of `/dev/mtd0-5` and of the first MiB of the SD card from stock Linux, `printenv` and `help` at the U-Boot prompt, and UART timestamps. Nothing was written. The original SD env and the NOR reads are kept outside git, in `~/.config/pureorange/bootloader-backup/` with SHA256SUMS.

## Facts
- **The chain.**
  - The BootROM prints `try sd...` and `bm:3`, then runs the FSBL/SPL, "U-Boot SPL 2022.10ky (Mar 11 2025)".
  - SPL first looks for U-Boot on the SD card, prints `spl: partition error` / `mmc block read error`, then loads OpenSBI and U-Boot from SPI-NOR.
  - U-Boot then prints "Loading Environment from MMC".
  - Its `bootcmd` is `run distro_bootcmd; run autoboot`. `boot_targets` is `usb0 mmc0 ...`, so it finds `mmc 0:1 /boot/boot.scr` and boots stock.
- **The SD card already carries a vendor boot layout** in front of partition 1, which starts at sector 61440 (30 MiB):
  - sector 0: an SDC bootinfo (magic `0xB00714F0`, spl0 at 0x20000, spl1 at 0x80000, empty) next to the DOS MBR;
  - 0x20000: an FSBL image (ROTPK, then an `AIHD` header at 0x20100), the same SPL build as `mtd2` but not byte-identical;
  - **0x60000: the U-Boot environment that is actually used.** It is 16 KiB, one copy, CRC valid, and holds `bootdelay=3`.
  - The NOR env (`mtd3`) holds `bootdelay=0` and is not read on this board.
- **The compiled default environment** in the NOR U-Boot has `bootdelay=0`, and its last `bootcmd` is the distro boot. If the SD env were corrupted, U-Boot would boot stock at once, with no stop window. This is inferred from the order of the strings in the binary; it has not been tried.
- **U-Boot commands:** `ext4write`, `fatwrite`, `setexpr`, `env` (no `env info`), `mmc read/write`. There is no `bootcount`.
- **Sources:** the vendor tree is `orangepi-xunlong/u-boot-orangepi`, branch `v2022.10-ky` (board `ky/x1`, bootinfo and FSBL JSON configs). The FSBL is signed with an RSA-2048 ROTPK. Its header has `secure=0`; whether the BootROM enforces the signature is not verified. Mainline U-Boot K1 SPL support is in progress (2026); its docs boot SPL over USB fastboot (FDL button) without touching flash. That is a possible recovery path, not yet tried on this board.

## Timing (host UART timestamps; t = 0 at the first BootROM byte after a reset)

Physical power-on is not measured: the bench has no power control. The first BootROM byte is the proxy.

| Stage | Time (median of 10) |
|---|---|
| BootROM → SPL banner | 0.11 s |
| SPL → U-Boot banner (includes the failed SD probe) | 0.85 s |
| U-Boot init → "Autoboot in" (PCIe link-down wait about 1.1 s, HDMI about 0.2 s) | 1.81 s |
| Autoboot countdown: skipped by the bench, 3 s unattended | (3 s) |
| Stop and type the PO commands over UART | 0.55 s |
| Load FIT, 8.5 MB at 15 MB/s (4.5 MB of it is the tailscale layer) | 0.54 s |
| sha256 + uncompress + fdt + vendor teardown | 0.75 s |
| **First BootROM byte → Starting kernel** | **4.62 s** |
| Starting kernel → verified SSH command (ADR 0036) | 1.85 s |
| **First BootROM byte → SSH command** | **about 6.5 s** |

## Options (not executed)
1. **SD env: `bootdelay=0`.** Write a re-CRC'd copy of the 16 KiB blob to SD 0x60000 from stock Linux. The original is backed up.
   - Saves 3 s on unattended stock boots. Bench boots skip the countdown already, so they gain nothing.
   - Risk: the bench must still be able to stop U-Boot with `s` when the delay is 0. That cannot be tested without persisting the change.
   - Recovery: write the backup back from stock or from PureOrange.
2. **Auto-boot PureOrange without UART, try-once.**
   - Put a one-sector flag in the unused SD gap between 1 MiB and 30 MiB, written by stock or PureOrange with `dd`. U-Boot clears the flag with `mmc write` before it boots the slot.
   - Any failure, watchdog reset or hang therefore lands in stock on the next boot. A single-sector write cannot tear the way `saveenv` or `ext4write` on a journaled ext4 could.
   - Hook: `bootcmd` in the SD env (option 1's write), or a `/boot/boot.scr.uimg`, which `distro_bootcmd` tries before `boot.scr`. The second changes the stock boot path (AGENTS rule 2).
   - Expected: about 4.0 s to kernel, about 5.9 s to SSH, unattended.
3. **Drop the tailscale layer from the FIT** (PureOrange-owned, no approval needed). Load it from the apps region after boot, verified against a sha256 pinned in the initrd. Saves about 0.3 s of U-Boot load.
4. **Our own U-Boot on the SD card.** SPL already probes the SD before the NOR, so this would replace no NOR bits. Without the PCIe wait and the HDMI splash, it could reach the kernel in about 2.5 s.
   - This means replacing the bootloader, so it needs explicit approval and a hardware recovery path tried first: either USB fastboot via the FDL button, or an SD-less boot that falls back to NOR.

## Decision
None yet. The owner chooses between options 1, 2 and 4. Option 3 is PureOrange's own work.
