# Architecture

## Today (M1)

```
 host (laptop or CI)                         Orange Pi RV2
 ───────────────────                         ────────────────────────────────────────
 Containerfile (debian@digest +              SPI-NOR: FSBL → OpenSBI 1.3 → U-Boot 2022.10ky
   snapshot.debian.org date)                    (vendor, never modified)
     │                                              │ stop string "s" over UART
 build.sh                                           ▼
   kernel @ commit (vendor 6.6-ky)            U-Boot prompt ◄── tools/uart.py types board/boot.cmd
   allnoconfig + kernel/rv2.config                  │ load mmc 0:1 /boot/po/{Image,rv2.dtb}
   initramfs (gen_init_cpio, busybox)               ▼
     │                                        Linux 6.6 (≈5 MB Image, initramfs built in)
     ▼                                              │
 out/Image  out/rv2.dtb  SHA256SUMS ──scp──►  /init (busybox) → shell on ttyS0
                                                    │ reboot -f (PMIC) or WDT
                                                    ▼
                                              stock Ubuntu boots again (default path)
```

### Components and why

| Component | Choice | Why | ADR |
|---|---|---|---|
| Firmware | vendor, untouched | Requirement. Mainline U-Boot still needs the vendor FSBL for DDR. | 0002 |
| Boot of experiments | one-shot via UART prompt, no `saveenv`, no `boot.scr` edits | Zero writes to the stock path. Default boot rolls back. | 0002 |
| Kernel | vendor `linux-orangepi` 6.6-ky, `allnoconfig` + fragment | Matches the firmware DT and drivers. Mainline lacks reset, watchdog and USB2 for K1. | 0003 |
| Userspace | built-in initramfs, Debian `busybox-static` | One file to boot. No initrd image, no mkimage, no hooks. Deterministic cpio. | 0003 |
| Build | pinned OCI container, `podman` or CI | Same bits everywhere. Kernel trees need a case-sensitive FS (not macOS). | 0004 |

## Target (M2–M6), added only when measured as needed

- **Storage.** The image is read-only: the kernel plus either an initramfs-only rootfs or a squashfs/erofs root. `/var` is explicit persistent state on a separate partition or the NVMe. Other data stays untouched.
- **Boot and update.** A/B images in `/boot/po/{a,b}` with a boot counter. The open question is where the counter lives without `saveenv`: candidates are U-Boot `ext4write` to a dedicated small partition, or the `ky_reboot` flag register. Rollback happens on N failed boots or a watchdog reset.
- **Delivery (GitOps).** CI builds and signs artifacts (minisign or cosign). The device pulls by Git tag/sha, verifies the signature, writes the inactive slot and reboots. Health checks run before the slot is committed.
- **Secrets.** SOPS + age. The device key is generated on the device and only its public part is in Git. Secrets are decrypted at runtime into tmpfs.
- **Observability.** The device exports a compact metrics endpoint (node-exporter-like, or a pushed textfile). Logs go off-device. Heavy processing happens elsewhere.
- **Connectivity.** Ethernet first (in-tree vendor EMAC, no firmware, no secrets). Wi-Fi only if needed.
