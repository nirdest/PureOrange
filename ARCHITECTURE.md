# Architecture

## Today (M4)

```
 host (laptop or CI)                         Orange Pi RV2
 ───────────────────                         ────────────────────────────────────────
 Containerfile (debian@digest +              SPI-NOR: FSBL → OpenSBI 1.3 → U-Boot 2022.10ky
   snapshot.debian.org date)                    (vendor, never modified)
     │                                              │ stop string "s" over UART
 build.sh                                           ▼
   kernel @ commit + kernel/patches/          U-Boot prompt ◄── tools/uart.py types board/boot.cmd
   allnoconfig + kernel/rv2.config                  │ source /boot/po/po.scr → slot (a|b)
   rootfs/userspace.sh: static wpa_supplicant,      │ bootm /boot/po/<slot>.itb (sha256 per part)
     dropbear (Debian sources)                      ▼
   initrd (gen_init_cpio: busybox + those)    Linux 6.6 (6.4 MB) + initrd in RAM (3.6 MB)
     │  + local.env, secrets/ (gitignored)          │ /init: watchdog feeder, Wi-Fi, DHCP, dropbear
     ▼                                              ▼
 out/po.itb  po.scr  SHA256SUMS                SSH on Wi-Fi at ~7.8 s
     │ tools/po deploy → inactive slot              │ reboot -f (PMIC), WDT, or /init timer
     │ tools/po try → health gate → promote         ▼
     └──────────────────────────────────►     stock Ubuntu boots again (default path)
```

### Components and why

| Component | Choice | Why | ADR |
|---|---|---|---|
| Firmware | vendor, untouched | Requirement. Mainline U-Boot still needs the vendor FSBL for DDR. | 0002 |
| Boot | typed over UART: `source /boot/po/po.scr`, no `saveenv`, no `boot.scr` edits | Zero writes to the stock path; any reset lands in stock. | 0002, 0008 |
| Slots | `/boot/po/{a,b}.itb` FIT, sha256-verified by `bootm`; host trial + promote | No boot counter can persist under the constraints; rollback is host-orchestrated. | 0008 |
| Kernel | vendor `linux-orangepi` 6.6-ky, `allnoconfig` + fragment + patches | Matches the firmware DT and drivers. Mainline lacks reset, watchdog and USB2 for K1. | 0003, 0005 |
| Root | initrd in RAM, rebuilt from a verified, reproducible image every boot | Immutable without an on-disk root; nothing persists, nothing drifts. | 0008 |
| Userspace | busybox + static wpa_supplicant + dropbear | No libc on the target, ~1.9 MB for both static binaries. | 0007 |
| Recovery | SoC watchdog from probe (patch 0002), `/init` auto-reboot | Every hang returns to stock without a human. | 0002 |
| Build | pinned OCI container, `podman` or CI | Same bits everywhere; byte-reproducible artifacts. | 0004 |

## Target (M5–M6), added only when measured as needed

- **Persistent state.** Not needed yet: the whole root, `/var` included, lives in RAM. When it is, the user chooses where it lives (a new partition, the NVMe, or the stock root), since each carries risk to their data.
- **Unattended boot.** Booting PureOrange without the laptop needs a slot selector in the stock boot path, which only the user can authorize (ADR 0008).
- **Delivery (GitOps).** CI builds and signs artifacts (minisign or cosign). The device pulls by Git tag/sha, verifies the signature, writes the inactive slot and reboots. Health checks run before the slot is committed.
- **Secrets.** SOPS + age. The device key is generated on the device and only its public part is in Git. Secrets are decrypted at runtime into tmpfs.
- **Observability.** The device exports a compact metrics endpoint (node-exporter-like, or a pushed textfile). Logs go off-device. Heavy processing happens elsewhere.
- **Connectivity.** Wi-Fi today (no cable at the board). Ethernet (`X1_EMAC`) when a cable is available: no firmware, no secrets.
