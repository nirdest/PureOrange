# 0002. Boot experimental images one-shot over UART, never touch the stock boot path

- Status: accepted
- Date: 2026-12-05

## Context
- The board must keep its vendor SPI-NOR firmware, its stock Ubuntu boot and a recovery path.
- Warm reboots hang about 1 in 4 times on the stock stack, and nobody can power-cycle the board remotely.
- Rejected options:
  - Editing `/boot/boot.cmd` (the earlier `${kdir}` plan). Package updates and initramfs hooks can rewrite it, and one bad edit makes the stock OS unbootable.
  - `saveenv`. It writes to the stock environment.
  - kexec. The stock kernel has no kexec.
  - Tryboot via U-Boot `ext4write`. It writes to the root filesystem from a 2022 vendor U-Boot, which risks corrupting the stock rootfs.

## Decision
- Experimental artifacts live only in `/boot/po/`.
- `tools/uart.py` does the following:
  1. triggers a normal reboot;
  2. interrupts autoboot with the stop string `s` (3 s window) through the ESP32 UART bridge;
  3. types `board/boot.cmd` (`load` + `booti`) at the prompt.
- Nothing is saved. Any reset (`reboot -f` through the PMIC, the watchdog U-Boot arms, or a power-cycle) returns to the untouched default boot.

## Consequences
- Rollback is automatic and costs nothing. The stock path cannot be damaged by an experiment.
- Each experiment needs the UART bridge and one reboot.
- Unattended boots from Git (M4/M5) will need a persistent slot selector. That gets its own ADR.

## Evidence
- Vendor U-Boot strings show `AUTOBOOT_KEYED` with stop string `s`, `Autoboot in 3 seconds`, the `ext4write` command, and `boot_targets=usb0 mmc0 ...` (read from `/dev/mtd5` and `/dev/mtd3`, read-only).
- Stock config: `# CONFIG_KEXEC is not set`.

## Update 2026-12-05 (first boot)
The fallback assumed above does not exist: 3+ minutes after a hung PureOrange boot, neither of the "60 s with servicing" watchdogs armed by U-Boot reset the board. A failed experiment therefore needs a **manual power-cycle**. Before unattended experiments, M2 must provide a working reset path: the `x1_wdt` driver with a kernel-side open timeout, or a smart plug.

## Update 2026-12-05 (boot 5)
A working reset path now exists without the watchdog. With I2C, the PMIC MFD and regulators in the kernel, `reboot -f` resets the board through the spm8821 PMIC in about 0.2 s. `/init` reboots experimental boots after 90 s unless `po.stay` is on the command line. An early kernel hang, before `/init`, still needs a manual power-cycle until M2 brings in the watchdog.
