# Architecture

## Today (M7)

```
 host (laptop or CI)                         Orange Pi RV2
 ───────────────────                         ────────────────────────────────────────
 Containerfile (debian@digest +              SPI-NOR: FSBL → OpenSBI 1.3 → U-Boot 2022.10ky
   snapshot.debian.org date)                    (vendor, never modified)
     │                                              │ stop string "s" over UART
 build.sh                                           ▼
   kernel @ commit + kernel/patches/          U-Boot prompt ◄── tools/uart.py types board/boot.cmd
   allnoconfig + kernel/rv2.config                  │ slot (a|b) → source /boot/po/<slot>.scr
   rootfs/userspace.sh: busybox;                     │ imxtract /boot/po/<slot>.itb (sha256 per part)
     userspace/: Rust /bin/po (no_std)              ▼
   initrd (gen_init_cpio: busybox + those)    Linux 6.6 (4.9 MB) + initrd in RAM (3.6 MB)
     │  secrets/device.env.age → secrets.cpio       │ + /boot/po/secrets.cpio appended /init (Rust): watchdog feeder, Wi-Fi, DHCP, sshd
     ▼                                              ▼
 out/po.itb  po.scr  SHA256SUMS                SSH on Wi-Fi at ~7.5 s
     │ release: signed sums, CI reproduces (amd64)  │
     │ tools/po pull/deploy → inactive slot         │ reboot -f (PMIC), WDT, or /init timer
     │ tools/po try → health gate → promote         ▼
     └──────────────────────────────────►     stock Ubuntu boots again (default path)
```

### Components and why

| Component | Choice | Why | ADR |
|---|---|---|---|
| Firmware | vendor, untouched | Requirement. Mainline U-Boot still needs the vendor FSBL for DDR. | 0002 |
| Boot | typed over UART: `source /boot/po/<slot>.scr`, no `saveenv`, no `boot.scr` edits | Zero writes to the stock path; any reset lands in stock. | 0002, 0008 |
| Slots | `/boot/po/{a,b}.itb` FIT, sha256-verified by `imxtract`; host trial + promote | No boot counter can persist under the constraints; rollback is host-orchestrated. | 0008 |
| Kernel | vendor `linux-orangepi` 6.6-ky, `allnoconfig` + fragment + patches | Matches the firmware DT and drivers. Mainline lacks reset, watchdog and USB2 for K1. | 0003, 0005 |
| Root | initrd in RAM, rebuilt from a verified, reproducible image every boot | Immutable without an on-disk root; nothing persists, nothing drifts. | 0008 |
| Userspace | busybox + Rust `/bin/po` (PID 1, Wi-Fi station and AP, DHCP, SSH, BLE recovery) | No libc on the target; po is no_std (ADR 0033). | 0007, 0033 |
| Recovery | SoC watchdog from probe (patch 0002), `/init` auto-reboot | Every hang returns to stock without a human. | 0002 |
| Build | pinned OCI container, `podman` or CI | Same bits on arm64 laptop and amd64 CI. | 0004 |
| Secrets | age bundle in git → `secrets.cpio` beside the image | Images stay public and device-neutral. | 0009 |
| Metrics | busybox `httpd` + CGI, Prometheus text on :9100 | No agent binary, no state, no idle cost. | 0011 |
| Delivery | maintainer-signed sums, CI publishes on match, board pulls | No CI secrets; two independent builds must agree. | 0010 |

## Target (M6+), added only when measured as needed

- **Persistent state.** Not needed yet: the whole root, `/var` included, lives in RAM. When it is, the user chooses where it lives (a new partition, the NVMe, or the stock root), since each carries risk to their data.
- **Unattended boot.** Booting PureOrange without the laptop needs a slot selector in the stock boot path, which only the user can authorize (ADR 0008).
- **Observability.** Remote logs (`syslogd -R`) once a collector exists. Power from an external meter.
- **Connectivity.** Wi-Fi today (no cable at the board). Ethernet (`X1_EMAC`) when a cable is available: no firmware, no secrets.
