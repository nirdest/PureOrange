# 0046. Security review 2026-12-10: kernel hardening, container reach to the board

- Status: accepted
- Date: 2026-12-10

## Surface (PureOrange v0.20.0, measured on the board)
- **Listening sockets:** sshd on TCP 22, busybox httpd metrics on TCP 9100, tailscaled's WireGuard on UDP. There is no other listener.
- **sshd** (Rust, ADR 0021) accepts only `root` with an ed25519 key from `authorized_keys`. It has no password or keyboard-interactive auth, no forwarding and no agent. It allows 8 connections, each with a 30 s pre-auth deadline.
- **Recovery:**
  - the AP is WPA2 with a separate PSK;
  - BLE is an authenticated, encrypted protocol keyed by PBKDF2 (600k rounds), with one guess per 2 s (ADR 0023).
- **Root filesystem:** the initramfs is in RAM, so the image never changes. `/sd` is mounted read-only through a read-only loop device. There is no `/dev/mem`, `/dev/port`, kexec, modules, BPF syscall, io_uring or perf.
- **Containers:** rootless podman as uid 1000 with seccomp, cgroup v2 and their own `/dev`. Routing rules keep them off private ranges (ADR 0031, 0032).

## Findings and decisions
1. **Containers reached the board's own sshd and metrics. Fixed.**
   - **Cause:** routing rule 0 (`lookup local`) runs before the uid-1000 prohibit rule, so every local address bypassed it. That covers the Ethernet address, the tailnet address and loopback.
   - **Why the test missed it:** it probed only the Wi-Fi address, which pasta copies into the container, so the container was connecting to itself. Measured from a container: Ethernet `:22` open, tailnet `:22` open.
   - **Fix:** `/bin/app` adds `lookup local` at pref 500, then deletes pref 0. Table 100 now also prohibits 127/8.
   - **Test:** `tests/containers.sh` now probes ports 22 and 9100 on every board address plus the gateway. It fails on the old build and passes on the fixed one.
2. **The kernel ran without the standard hardening. Enabled:**
   - `STRICT_KERNEL_RWX`, `STACKPROTECTOR_STRONG`, `VMAP_STACK`;
   - `HARDENED_USERCOPY`, `SLAB_FREELIST_HARDENED` and `_RANDOM`, `FORTIFY_SOURCE`;
   - `SECURITY_DMESG_RESTRICT`, `SYN_COOKIES`;
   - `kptr_restrict=2` set by `init`.

   Agents in containers run untrusted code, so the kernel is the boundary that matters.

   **Cost** (`soak 5`):
   - `/init` 0.37 → 0.41 s;
   - IP 0.87 s and SSH command 1.23 s, both unchanged;
   - `Image.lz4` +0.12 MB (`Image` 7.4 → 15.5 MB of section padding);
   - `MemTotal` −7 MB.
3. **Open. Owner's choice, or later work:**
   - **Metrics on all interfaces, without auth.** Counters only, nothing secret; reachable from the LAN and the tailnet.
   - **sshd connection slots: fixed.** One LAN host could hold all 8 pre-auth slots and lock the owner out for 30 s at a time. Now one IPv4 source gets at most 4. On the board, a 5th connection from one host was reset while 4 were held, and `ssh-interop` passes 15/15.
   - **No KASLR.** riscv `RANDOMIZE_BASE` needs a seed from the bootloader, and the vendor U-Boot gives none.
   - **No netfilter.** The exposure is two TCP ports and WireGuard; the container isolation is routing-based.
   - **The UART console is a root shell.** That means physical access is root, by design, for recovery.
