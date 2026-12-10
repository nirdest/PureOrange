# 0038. Tailscale as a squashfs file; Ethernet and SD hosts probe asynchronously

- Status: accepted (supersedes the layer format in ADR 0022)
- Date: 2026-12-10

## Context
After ADR 0036, `initcall_debug` showed the kernel reaching `/init` at 0.78 s for two reasons:
- **Unpacking the initramfs** took from 0.17 s to 0.74 s. Most of that was the Tailscale layer: a 4.5 MB zstd cpio that expands to a 12.8 MB `tailscaled`, and the kernel inflates it before `/init`.
- **Two slow initcalls:** `emac_driver_init` takes 0.27 s (PHY setup) and `ky_sdhci_driver_init` 0.17 s. Neither runs async, because the vendor's `CONFIG_KY_PARALLEL_BOOTING` is off.

The two paths end at the same moment, so fixing either one alone gained only 0.04 s. That was measured on async probe alone.

## Decision
- **The Tailscale layer is an uncompressed cpio** holding `/bin/ts` and `/lib/ts.sqfs`. The squashfs is zstd level 19 with 128 KiB blocks; mksquashfs runs with `-processors 1` and SOURCE_DATE_EPOCH, so the bytes are stable.
  - The kernel copies 5 MB. `/bin/ts` mounts the image read-only through `/dev/loop1` once the network is up, and pages are read in as `tailscaled` uses them.
  - Kernel: `SQUASHFS`, `SQUASHFS_ZSTD`. Build container: `squashfs-tools`.
- **`driver_async_probe=x1_emac,sdhci-ky`** in the slot script. `/bin/apps` already waits for `mmcblk0`, and `/bin/wifi` waits for `wlan0`.
- `tools/po image` builds for the host's own architecture. `tests/containers.sh` caches an amd64 debian image, and a plain `podman build` reused it as the base. The kernel build then failed with exit 127.

## Consequences
- `/init` at 0.51 s (was 0.78 s). Address at 1.16 s (was 1.42 s). Kernel start → verified SSH command: **1.52 s median** (soak 10; v0.16.0: 1.85 s).
- The FIT grows from 8.50 to 8.97 MB: block compression costs 0.46 MB, about 30 ms more in U-Boot.
- RAM after boot is unchanged within 1 MB (MemAvailable 1957 MB in both).
- Tailscale comes up as before (`PO-TS` at 5.7 s in the test boot).
- **Known slow case.** The first PureOrange boot after a *stock* reboot sometimes gets no answer to the hinted CONNECT. It then sees status 16, and DHCP after association is 2 s slow: 6.7 s to an address, 1 of 10 in this soak. Boots after a PureOrange `reboot -f` don't show it. The likeliest cause is the access point still holding the stock OS's station state; that is not verified.

## Evidence
`results/measurements.jsonl`, 2026-12-10:
- soak3 async only: `/init` 0.74 s;
- soak3 without the layer, with and without async: 0.75 s and 0.51 s;
- soak10 on slot b with this build: 0.51 s, SSH 1.52 s.

The `initcall_debug` boot is in `results/uart/*-icd.log`.
