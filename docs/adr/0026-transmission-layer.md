# 0026. Transmission as a FIT layer from Debian's riscv64 packages (experiment)

- Status: proposed (built, not yet booted)
- Date: 2026-12-08

## Context
- **Goal:** the first application from ADR 0025, running on the board for real.
- **The quickest honest path:** Debian ships `transmission-daemon` for riscv64 (4.1.0~beta2, trixie snapshot). Building it statically with a minimal TLS and HTTP stack is the later, smaller option.

## Decision
- **Downloaded at image build.** The Containerfile fetches the daemon and the packages of its libraries (`rootfs/transmission.pkgs`) and unpacks them into `/opt/tr`. The versions are pinned by `SNAPSHOT`. No maintainer scripts run.
- **Assembled by `build.sh`.** It walks the daemon's DT_NEEDED closure (43 libraries) and writes a cpio with the binary, the libraries in `/lib/riscv64-linux-gnu` and the loader link. mtimes are pinned. The cpio is zstd-compressed into the third FIT ramdisk, `transmission`, which `po.cmd` appends like the Tailscale layer.
- **Not started by `/init` yet.** The hardware gate starts it by hand: `transmission-daemon -f -g /run/tr`, then an RPC request to 127.0.0.1:9091 must answer 409 with a session id.

## Measured (build only)
- Layer: 9.87 MB zstd, about 25 MB unpacked in RAM.
- FIT grows from 8.5 to 18.4 MB. At about 15.6 MB/s from the SD card, U-Boot load time should grow by roughly 0.6 s. This is an estimate, not measured on the board.
- Most of the size comes from libcurl and its dependencies (ldap, krb5, gnutls, rtmp, ssh2), not from Transmission.

## Next
- Boot gate on the board, then idle RAM and IRQ/s with the daemon running.
- A smaller build: Transmission from source against libcurl with only HTTPS (a single TLS backend, no ldap/krb5/rtmp/ssh), static. Target: under 2 MB zstd.
- Before the layer goes into every slot, check the free space on `/boot`.
