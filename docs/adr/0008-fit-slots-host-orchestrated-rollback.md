# 0008. A/B FIT slots in /boot/po with host-orchestrated trial and rollback

- Status: accepted. It supersedes the boot mechanics of 0002; the safety rules of 0002 still hold. Superseded in part by ADR 0042: an unattended `po.auto` boot does not return to stock.
- Date: 2026-12-05

## Context
- M4 asks for an immutable root, A/B slots and automatic rollback. The constraints in AGENTS.md rule out the usual ways of persisting a boot decision before a boot:
  - no `saveenv`;
  - no edits to `boot.scr` or `orangepiEnv.txt`;
  - no U-Boot `ext4write`, and no read-write mount of the stock root from PureOrange.
- So a U-Boot-side boot counter cannot exist, and only stock Ubuntu (via `tools/po`) may write under `/boot/po`.
- The `Image` had grown to 9.9 MB because it embedded the whole userspace.
- The vendor U-Boot 2022.10 has `bootm`, `source`, `env import`, `iminfo` and `unlz4`/`unzip`, and its SPL already boots a sha256-checked FIT.

## Decision
- **One FIT image per slot,** `/boot/po/a.itb` and `/boot/po/b.itb`. Each holds the kernel, the initramfs (as a separate cpio ramdisk) and the dtb, each with a sha256 hash that `bootm` verifies. The kernel no longer embeds the initramfs.
- **"Immutable root" means** the root is rebuilt in RAM from a verified, byte-reproducible image on every boot, and nothing is written back. There is no on-disk rootfs to drift. `/var` and everything else is tmpfs, until something needs persistence; where that lives is then the user's call.
- **The boot path.** `tools/po boot` types three lines over UART: `setenv bootargs ...`, then `load` of `/boot/po/po.scr`, then `source`. The script picks `${slot}` if the host set one, or reads `/boot/po/slot` (`slot=a`) with `env import -t`, which changes RAM only. Then it loads and `bootm`s that slot's FIT.
- **Rollback is orchestrated by the host:**
  1. `tools/po deploy` writes `out/po.itb` into the inactive slot.
  2. `tools/po try` trial-boots that slot. The health gate is `PO-READY`, then `PO-NET`, then a real SSH login from the laptop.
  3. On a pass, the host promotes the slot by rewriting `/boot/po/slot` from stock. On a fail, `slot` is untouched and the next boot uses the old slot.
- Any reset still lands in stock: PMIC reboot, watchdog, or the `/init` timer.

## Consequences
- Rollback is automatic but needs the laptop. With these constraints no on-device rollback is possible, and we do not claim one. A device that boots PureOrange unattended would need a slot selector in the boot path, which only the user can authorize.
- FIT files contain the Wi-Fi PSK and the SSH host key. They are root-only (600) on the board and must never be published.
- The reproducibility check covers `po.itb` as well as the `Image`.
- The kernel size target now measures the kernel alone.
