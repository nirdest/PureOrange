# 0022. Tailscale as the first layer, carried in the FIT

- Status: accepted
- Date: 2026-12-08

## Context
- **Tailscale is the first P3 layer.** It is what lets the board be managed without the LAN or the UART, so updates and the other applications all depend on it.
- **No storage stack in the kernel yet.** Persistent storage (NVMe) needs PCIe, NVMe, the block layer and ext4, and `/mnt` is a shared filesystem.

## Decision
- **Binary:** the official `build_dist.sh` "box", one binary that is both tailscaled and the CLI.
  - Built from source, tag v1.106.4 (commit pinned).
  - Go 1.27.4, pinned by sha256 per host architecture; modules from `go.sum`; built offline.
  - Feature tags: Tailscale's own `--extra-small` set, but with `bakedroots` kept. Those are the Let's Encrypt roots, so no CA bundle is needed.
  - 12.8 MB, 4.5 MB as zstd. The default build is 54 MB.
- **Networking:** a real TUN device (`CONFIG_TUN`, policy routing) instead of the userspace netstack, which `--extra-small` omits. Incoming SSH reaches dropbear directly.
- **Kernel symbols the Go runtime needs:** `EPOLL` and `EVENTFD`; without them Go dies with "epollcreate failed with 38". Also `TIMERFD`, `INOTIFY_USER` and `ADVISE_SYSCALLS`. Image +40 KB zstd in total.
- **Layer format:** a second zstd cpio (`rootfs/tailscale.list`) stored as another sha256-checked ramdisk image in the same FIT. `po.cmd` appends it after the base initrd and skips it if it fails verification.
  - It goes through A/B slots, signed releases and the CI byte-for-byte check unchanged.
  - It runs from RAM, which is acceptable for a 13 MB binary. Large layers (Node, Python) will need erofs on NVMe.
- **`/bin/ts`, the start script:**
  1. Clock first, because TLS needs it and there is no RTC. busybox `ntpd` queries anycast IPs (Cloudflare, Google), since static glibc cannot resolve names.
  2. `tailscaled` with in-memory state, logging to `/run`.
  3. `tailscale up` with `TS_AUTHKEY` from the age bundle. It runs only if the key is set.
- **Log hygiene:** the UART sanitizer masks one-time login URLs, and tailscaled's log never reaches the console.

## Measured
- **Startup:** the clock is set 1–2 s after DHCP. tailscaled reaches the control plane about 2 s later; without a key it reports "Logged out" with a login URL.
- **RAM:** +19 MB with tailscaled running (free: 41 MB against 22 MB).
- **Boot time:** the FIT grows to 8.27 MB, and U-Boot reads it in 522 ms instead of 246 ms (+0.28 s). PO-READY is 1.17 s.
- **Tests:** soak 10/10; `tests/recovery-ap.sh` passes.

## Open
- **Auth key:** none set yet, so the tailnet path is not verified end to end.
- **State is in memory:** with an ephemeral key, each boot is a new node. A stable identity needs persistent storage.
- **NTP is unauthenticated.**
