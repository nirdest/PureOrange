# 0003. Vendor 6.6-ky kernel, built up from allnoconfig, initramfs built in

- Status: accepted
- Date: 2026-12-05

## Context
- Stock kernel: a debug build with 1725 `=y` and 700 `=m` options, a 34.5 MB `Image` and a 22.8 MB initrd.
- Mainline Linux (7.2) has K1 cpufreq, thermal and SD. It still lacks a watchdog, reset (OpenSBI 1.3 has no SRST), USB2, GPU and display.
- The mainline DT is not the one the vendor firmware expects.

## Decision
- Use `orangepi-xunlong/linux-orangepi`, branch `orange-pi-6.6-ky` at commit `ae9e974`. This is the tree the stock image runs.
- Configuration is `allnoconfig` plus `kernel/rv2.config` (`KCONFIG_ALLCONFIG`). `build.sh` fails if any fragment line is missing from the final `.config`, so a silently dropped symbol cannot slip through.
- No loadable modules.
- Userspace is a built-in initramfs (`CONFIG_INITRAMFS_SOURCE`, `gen_init_cpio` list) containing Debian `busybox-static` and a shell `/init`.
- The DTB is built from the same tree.

## Consequences
- Every driver is a deliberate addition. Unknown dependencies show up as boot failures, so the first boots use `earlycon=sbi loglevel=7`.
- Revisit mainline when reset and watchdog land; that needs a new ADR.

## Evidence
- First build: `Image` 4,956,672 bytes, initramfs included, 35 fragment symbols, all of them applied.
