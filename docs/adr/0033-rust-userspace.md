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

## Step 2a: PID 1 (measured 2026-12-09)
- **What changed:** `/init` is now a symlink to `/bin/po` (`userspace/src/init.rs`). It:
  - mounts the pseudo filesystems and runs `busybox --install`;
  - writes `PO-READY`;
  - feeds `/dev/watchdog` (15 s) from its own loop;
  - starts `apps`, `lo`, dropbear, httpd, `wifi` and `ts` as before, keeps the console shell, and reaps orphans;
  - on `po.reboot`: `PO: auto reboot`, stops feeding, sync, umount `/apps`, `reboot(RB_AUTOBOOT)`.
- **Three bugs the gates caught before release:**
  - **Children inherited the blocked SIGCHLD.** It must be cleared between fork and exec, or shells and dropbear never see their own children exit.
  - **The signalfd blocked.** A blocking read stalled the feeder, and the SoC WDT reset the board 15 s later. That is the design working, but the fd must be `SFD_NONBLOCK`.
  - **The harness hung.** Its SSH calls had no keepalive. `uart.py` now uses `ServerAliveInterval`.
- **Gates passed:**
  - `po.reboot=60` reboots at 60 s;
  - `tests/recovery-ap.sh`, `recovery-ble.sh` and `containers.sh` on slot b.
- **Size:** `/bin/po` (init + blerecover) is 25.5 KB. The 29-line shell init is gone.

## Cross-host reproducibility (2026-12-09)
- **v0.10.0 failed the CI byte check.** CI on amd64 built a different `/bin/po` from the maintainer's arm64 build: `.text` differed by 48 bytes.
- **Cause:** cargo hashes the build host's triple into every crate's `-C metadata`. That hash seeds symbol names, and symbol names steer LTO's function order and inlining.
- **Fix:** `userspace/rustc-wrap.sh`, a `RUSTC_WRAPPER`, pins `-C metadata` to a constant. `po` is built from a clean target directory every time, because cargo's cache does not see the wrapper.
- **Result:** arm64 and amd64 hosts give the same bytes (`bcdf47f8…`), and CI prints the userspace binaries' sums on every push.

## Step 5 probe: what the radio firmware offloads (2026-12-09, `wificaps` on the board)
The `po wificaps` applet reads nl80211's extended feature bitmap over generic netlink (`userspace/src/nl.rs`). The AP6256 firmware reports:
- **`4WAY_HANDSHAKE_STA_PSK` yes and `4WAY_HANDSHAKE_STA_1X` yes.** In station mode the firmware runs the WPA2 handshake itself. The Rust station supplicant therefore only derives the PMK (PBKDF2-HMAC-SHA1(passphrase, SSID, 4096)), sends one nl80211 CONNECT carrying it, and waits for `PORT_AUTHORIZED`.
- **`4WAY_HANDSHAKE_AP_PSK` no, and no SAE offload.** For the recovery access point, the authenticator side of the 4-way handshake (EAPOL-Key, PTK/GTK, AES key wrap) must run in userspace, as wpa_supplicant does today.
- **Plan:** 5a is the station supplicant, which removes wpa_supplicant from normal boots. 5b is the AP authenticator, after which wpa_supplicant goes away.

## Step 5a: station supplicant `wpasta` (measured 2026-12-09)
- **What it does:** `userspace/src/wpa.rs` reads the wpa_supplicant-style network file (hex or quoted SSID; 64-hex PMK or quoted passphrase) and derives the PMK with PBKDF2-HMAC-SHA1 (RustCrypto, tested against the IEEE 802.11i vector). It then sends nl80211 CONNECT with the RSN IE and the PMK, and follows the `mlme` multicast events: associated, `PORT_AUTHORIZED`, disconnect. It moves to the next network on refusal, after 20 s without authorization, or on disconnect.
- **Where it runs:** `/bin/wifi` uses it in station mode. wpa_supplicant now runs only for the recovery access point (step 5b).
- **Measured:**
  - associated and authorized 2.9 s after start;
  - 64 KB RSS;
  - boot to `PO-NET` unchanged at about 8.6 s from kernel start, dominated by firmware load and DHCP;
  - `/bin/po` is 37,824 bytes and `initrd.zst` is 1,648,128 bytes.
- **Gates:** `recovery-ap`, `recovery-ble` and `containers` pass on slot a. After new credentials for a network that doesn't exist, `wpasta` gets `connect refused` and falls back to the provisioned network (associated, authorized, `PO-NET`).
