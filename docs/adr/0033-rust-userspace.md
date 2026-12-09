# 0033. Userspace in Rust: one static no_std binary, component by component

- Status: accepted (2026-12-09)
- Date: 2026-12-09

## Context
- **The owner's decision (2026-12-09):** "rewrite everything that remains in Rust", scope "everything, Wi-Fi included". That covers the shell scripts, busybox, blerecover (C), dropbear (SSH) and wpa_supplicant.
- **What stays:**
  - The Linux kernel: no K1 driver exists in Rust (`docs/research/os-architecture.md`).
  - tailscaled (Go): it was not part of the scope.
- **Size is the trap.**
  - A static `std` + glibc hello world is 799 KB.
  - busybox with every applet PureOrange uses is 1.09 MB.
- **Every gate and debug path is shell.** That covers `uart.py` probes, `PO_FINAL`, the `tests/*.sh` heredocs and SSH sessions.

## Decision
- **One multicall binary `/bin/po`.** The applet is argv[0]'s basename, through symlinks in `/bin`. It is `no_std` and `no_main` with no libc:
  - its own `_start`;
  - raw riscv64 syscalls (`userspace/src/sys.rs`);
  - mem* functions with volatile stores.
  - A hello world built this way is 4.9 KB.
- **Toolchain:** Debian's rustc 1.85 plus `libstd-rust-dev:riscv64` (for `core`), from the image's snapshot.
- **Crates:**
  - pinned by `Cargo.lock` (checksummed);
  - pure Rust only: no C build scripts, so the bytes don't depend on the build host;
  - no tokio. I/O is `ppoll` plus signalfd; there are no signal handlers.
- **Build profile:** `opt-level=z`, LTO, `panic=abort`, `--build-id=none`, path prefixes remapped.
- **Tests:** protocol logic is pure and runs under `cargo test` on the build host before every build. Only `sys` and the `run` modules touch the kernel.
- **One component per step.** Each lands behind its existing hardware gate, and the C version stays until the Rust one passes:
  1. blerecover (done, below);
  2. PID 1 and the supervisors (`init`, `wifi`, `apps`, `app`, `ts`, `metrics`, `measure`);
  3. DHCP client and server, the HTTP server and CGI;
  4. netlink: routes, `ip rule uidrange`, cgroups, and the container launcher;
  5. the Wi-Fi supplicant. First probe whether brcmfmac offloads the 4-way handshake (`NL80211_EXT_FEATURE_4WAY_HANDSHAKE_STA_PSK` / `_AP_PSK`): that decides between days and weeks of work;
  6. SSH (dropbear) last, keeping the host key and `board/known_hosts` unchanged.
- **busybox `sh` and the debug applets go last.** The test and recovery tooling depends on them. They stay until a replacement for that toolbox is decided.
- **kmsg markers stay byte-identical:** `PO-READY`, `PO-NET`, `PO-WLAN`, `PO-AP`, `PO-WIFI`, `PO-BLE`. The harness greps for them.

## Step 1: blerecover (measured 2026-12-09)
- **Port:** `userspace/src/ble.rs`, 330 lines including tests. It replaces 298 lines of C, the C test, and AES-GCM borrowed from wpa_supplicant's sources. AES-256-GCM now comes from RustCrypto `aes-gcm` 0.10.
- **Size:** `/bin/po` is 21,416 bytes. `initrd.zst` goes from 1,632,768 to 1,639,424 bytes (+6.6 KB).
- **Reproducibility:** two builds from clean target directories gave the same bytes (`6339cb7b…`).
- **Hardware:**
  - `tests/recovery-ble.sh b` passes: the Mac sends new credentials, then `PO-BLE request accepted`, `PO-WIFI new network`, and `radio off` on SIGTERM.
  - `tests/recovery-ap.sh b` passes.
