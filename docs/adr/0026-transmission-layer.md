# 0026. Transmission as a FIT layer from Debian's riscv64 packages (experiment)

- Status: accepted as an experiment (runs on the board, 2026-12-08)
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

## Measured on the board (2026-12-08)
- The kernel needed `SIGNALFD` (+495 B zstd): Transmission 4.1 takes its signals through `signalfd()`. Without it the daemon exits with "Couldn't initialize daemon: Function not implemented (38)".
- `transmission-daemon -f -g /run/tr` starts, and RPC on 127.0.0.1:9091 answers 409 (`results/uart/20261208-115547-tr-gate.log`).
- Used RAM grows from 20.4 to 26.4 MB with the daemon running.
- U-Boot prompt to `Starting kernel` grows from 1.23 s to 2.48 s (+1.25 s, twice the estimate). The 18.4 MB FIT is read on every boot, even when the daemon is not used: the main reason for the smaller build below.

- **A real download (2026-12-08, `results/uart/20261208-*-tr-download.log`):**
  - Debian 13.8 riscv64 netinst (612 MB) went into the SD apps region (ADR 0027) in under 240 s, about 2.5 MB/s over Wi-Fi.
  - The peers came from DHT: the Debian tracker port is unreachable from this network, from the Mac as well.
  - Its sha256, read on stock straight from the image, matches Debian's `SHA256SUMS`.
  - While downloading: 18.4k IRQ/s (Wi-Fi SDIO and IPIs), CPU 91 % idle.

## Limits
- **Storage:** the 1 GiB SD apps region of ADR 0027. The NVMe would be the better home for downloads, once the owner agrees.
- **Size breakdown (zstd, per file):** libcrypto 1.72 MB, the daemon 0.93 MB, libc 0.73 MB, libstdc++ 0.72 MB. Debian's libcurl pulls in about 3.5 MB through librtmp (gnutls, nettle, gmp, p11-kit) and libldap (krb5, sasl). The daemon itself needs libpsl (idn2, unistring) and libsystemd.

## Next
- A smaller build: Transmission from source against libcurl with only HTTPS (a single TLS backend, no ldap/krb5/rtmp/ssh), static. Target: under 2 MB zstd.
- Before the layer goes into every slot, check the free space on `/boot`.
