# Roadmap

## North star
**Insert a card and power on. Within 4 s the board is on the network. Everything it runs is declared in git, built byte-for-byte reproducibly, verified before it runs, isolated from everything else, and revertible without touching the board.**

PureOrange stays a Linux system: the requirements below rule out anything else today (see [research](docs/research/os-architecture.md)). The ambition is in what surrounds the kernel:
- a base OS of a few megabytes;
- applications as separate, verified, sandboxed layers, so Linux compatibility never inflates the base;
- updates and recovery that never need a human at the board.

## Non-negotiable requirements
- **Linux applications run unmodified.** That covers Tailscale natively and everything else in rootless Podman containers, native riscv64 or emulated amd64/arm64 (ADR 0032).
- **Hardware:** Ethernet, Wi-Fi, Bluetooth, USB, SD, NVMe.
- **Recovery without physical access.** If Wi-Fi is lost, a phone or MacBook can bring the board back online and hand it a new SSID and password.
- **Declarative, immutable, reproducible.** A minimal base; applications added declaratively, only when needed. GitOps, deterministic builds, secret management, atomic updates and rollback.
- **Observable at minimal overhead:** metrics, logs, and profiling of critical components.
- **Never traded away for size:** security, recovery, required functionality.
- **The working system is the baseline.** Every phase is measured against the last good release, and the stock card stays untouched.

## Targets
Current = v0.5.0, measured. G1 = the target for this roadmap. Limit = the estimated physical or architectural floor on this board. Each number is accepted only from `results/measurements.jsonl`, A/B against the previous release.

| # | Metric | Current | G1 | Limit |
|---|---|---|---|---|
| 1 | Power-on → IP | ≈ 14 s (3 s of it autoboot) | ≤ 5 s | ≈ 3.5 s (DDR training 0.85, boot 0.3, kernel 0.3, Wi-Fi + DHCP ≈ 2) |
| 2 | Power-on → reachable on the tailnet | — | ≤ 8 s | |
| 3 | Base image, compressed: FIT (kernel + initramfs + DTB); the bootloader counts once P1 ships our own | 3.7 MB FIT (zstd, own busybox: ADR 0020, 0021) | ≤ 3 MB | ≈ 1.5 MB |
| 4 | SD image (base + Tailscale layer); other layers live on NVMe, pulled per the manifest | 8.27 MB FIT: base 3.75 + Tailscale 4.52 (ADR 0022) | ≤ 32 MB | ≈ 20 MB |
| 4b | All six applications as compressed (zstd) erofs layers | — | ≤ 150 MB | ≤ 100 MB: Node and Python dominate |
| 5 | Base RAM (MemTotal − MemAvailable) | 35 MB | ≤ 24 MB | ≈ 12 MB |
| 6 | Idle RAM with Tailscale + Transmission | — | ≤ 120 MB | |
| 7 | Peak RAM, all six applications | — | ≤ 1.5 GB, no OOM in 24 h | |
| 8 | Our code on the device | ≈ 470 lines of sh | ≤ 3000 lines, update agent, provisioning and metrics included | |
| 9 | Out-of-tree kernel patches | 4, on a frozen vendor tree | ≤ 1 (watchdog, sent upstream) | 0 |
| 10 | Kernel freshness | 6.6.164 (vendor fork + stable) | mainline, ≤ 30 days behind | |
| 11 | Update | laptop + UART, whole FIT | over the tailnet, changed layers only; switch ≤ 60 s; automatic rollback ≤ 90 s | power cut at any instant: 1000/1000 still boot |
| 12 | Recovery when Wi-Fi is lost | needs the board | ≤ 2 min, no physical access, 100 % of scripted scenarios | |
| 13 | Reliability | 100 boots in a row | 1000 boots in a row; 30 days of uptime | |
| 14 | Exposed network services | SSH + metrics on the LAN | none on the LAN; management only via the tailnet | |
| 15 | Application isolation | none (one process space, root) | every layer in its own namespaces, cgroup, seccomp and Landlock, with only its own secrets | |
| 16 | Boot chain | vendor U-Boot from the card, FIT sha256 only | own U-Boot on our card, signed FIT, rollback by bootcount | real root of trust needs eFuse secure boot (irreversible: owner's call) |
| 17 | Reproducibility | base byte-identical on arm64 and amd64 | whole SD image byte-identical; cold build ≤ 15 min; offline from a source mirror | independent toolchain (diverse double-compiling) |
| 18 | Observability overhead | metrics CGI, kmsg | < 1 % CPU, < 5 MB RAM; `perf` sampling on demand | |
| 19 | Energy (no power meter: proxies) | 189 IRQ/s, 99 % idle, 1.19 GHz average clock | −50 % wakeups/s; deep idle residency and suspend measured from `/proc` and `/sys`; clocks/PHYs/blocks off verified by register or sysfs state | watts only if a meter appears |
| 20 | Idle temperature | 40.7–40.9 °C | < 40 °C at a stated ambient | |

## Phases
Every phase has a gate: its targets measured on the board, an A/B against the last release, `tools/po soak` passing, and an independent review of anything that touches boot, update, network or secrets. A phase that misses its gate is reverted or re-planned. It is never merged on hope.

### Phase I: Minimal Linux on the stock card (done, v0.1–v0.5)
- `allnoconfig` + 95 symbols. Kernel 4.9 MB, userspace ready in 0.96 s, IP in 7.4 s, RAM 35 MB.
- A/B FIT slots, trial-and-promote, signed releases that CI reproduces byte for byte.
- age-encrypted secrets that never touch the host disk.
- 100/100 boots in a row; built-in watchdog and panic recovery.
- Vendor kernel 6.6.63 + stable 6.6.164.
- Details: git history, ADRs 0001–0017, `results/`.

### P1: Own card
The board boots from our card with no laptop and no UART.
- **Card image.** Written by `tools/po card`: bootinfo, FSBL, env and U-Boot at the vendor offsets (sectors 0/256/768/1664), then one ext4 boot partition, a few MB, holding the slots.
- **Own U-Boot.** Built from the vendor `v2022.10-ky` source, pinned: `bootdelay=0`, FIT signatures on, Ethernet probe and USB scan off.
- **Rollback on the device.** `boot.scr` counts trial boots in a file using `ext4write`, and Linux confirms a good boot. U-Boot falls back to the previous slot with no host.
- **Gate:**
  - power-on → IP ≤ 8 s;
  - a broken slot is rolled back with no human;
  - 100 boots in a row from the card;
  - the stock card still boots unchanged.

### P2: Mainline and onboard radios
- **Watchdog.** Port the vendor `x1_wdt.c` to mainline and send it upstream. This must land before the first mainline boot.
- **Mainline boot.** Boot mainline on our card. Re-test patch 0003 there; drop it if mainline does not need it.
- **Onboard radios.** Wi-Fi AP6256 via `brcmfmac` over SDIO and Bluetooth via `hci_uart` + `btbcm`. Remove the USB dongle, which costs 145 IRQ/s and a USB stack in the boot path.
- **Kernel trim:** smaller printk buffers (−460 KB RAM, not image: they are zeros in the compressed FIT), kernel hardening (`STRICT_KERNEL_RWX`, stack protector, hardened usercopy) with its cost measured.
- **Gate:** targets 1, 3, 5, 9 and 10; 1000 boots in a row.

### P3: Layers and OTA
- **Layers.** Applications ship as read-only erofs images, checked by dm-verity, addressed by content hash and signed per release.
- **Manifest.** `device.toml` in git declares the base version, the layers and the per-layer secrets. CI builds the layers from pinned packages (Alpine riscv64, or a Debian snapshot where glibc is needed).
- **Update agent.** Rust, ≤ 1500 lines. It pulls the signed manifest over the tailnet, fetches changed layers only, verifies, stages and switches atomically, and rolls back on a failed health check.
- **Tailscale** is the first layer. After it lands, management no longer needs the LAN or the UART.
- **Gate:** targets 2, 11 and 14. The update and rollback state machine passes a TLA+ model check, and 1000 relay power cuts during updates all leave a bootable board.

### P4: Applications
- **Podman, rootless.** Kernel set: namespaces, cgroup v2, overlayfs, seccomp, nftables or pasta.
- **Agents and Transmission run in containers the owner manages** (owner's decision, 2026-12-09); the board provides the container host.
- **Sandboxing.** Every application runs as its own user in its own namespaces, with cgroup limits. Its secrets come only from its own tmpfs. AI agents never see other layers' keys.
- **Memory:** zram, plus a measured RSS budget for each layer.
- **Gate:** targets 4, 6, 7 and 15; all six applications pass a 24-hour workload with no OOM.
- **Status (2026-12-09):** rootless podman + crun + pasta runs native and amd64/arm64 images from the SD apps region; `podman run` 0.7 s, 4.5 MB per idle container, LAN blocked, no block devices (ADR 0032, `tests/containers.sh`). Claude Code (alpine + Node), Codex (native riscv64 binary) and Hermes (riscv64 CPython) each reached their provider (401 with dummy keys) from rootless containers. Codex under qemu-aarch64 is too slow to use: run agents as riscv64.

### P5: Recovery without physical access (owner's choice: own access point + web page)
Status: the access point, page and fallback work on the board (v0.7.0, ADR 0019). BLE recovery (encrypted GATT request, web page and scripted client) passed its hardware test (ADR 0023). Still open: persisting credentials (needs P3 storage), a scan while the AP is up, and a scripted phone test.
1. **Recovery access point.** If the board has no uplink for 60 s, the onboard radio (AP6256: AP and station at the same time; the MT7601U dongles cannot do AP) opens a WPA2 access point.
   - The AP's PSK comes from the secrets bundle.
   - busybox `httpd` serves one page on that interface only. It takes an SSID and password, validates them, writes them to `/mnt/pureorange` and rejoins the uplink. Its DHCP comes from busybox `udhcpd`.
   - No new daemon, and no open AP: WPA2 is the authentication.
2. **Second paths:** BLE recovery (done, ADR 0023); a pre-provisioned phone hotspot as fallback SSID.
- **Gate:** target 12, over scripted scenarios: password changed, AP gone, AP channel moved.

### P6: Energy
- **No power meter** (owner, 2026-12-07). Measure proxies instead: wakeups and IRQ/s, idle residency, clock frequencies, temperature, and the state of each block as read back from registers or sysfs.
- **Levers, each one an A/B:**
  - unused blocks off: the two GbE PHYs without a cable, HDMI/DPU, USB ports;
  - DDR frequency levels;
  - Wi-Fi power save;
  - `deep` suspend with wake-on-WLAN and RTC for a scheduled-sleep mode.
- **Gate:** targets 19 and 20.

### P7: Proof
- **Endurance:** 1000 boots in a row and a 30-day soak.
- **Formal model:** a TLA+ model of update, rollback and bootcount, covering every crash point.
- **Rust components:** cargo-fuzz and Kani on every parser that takes network or Bluetooth input.
- **Review:** an independent red-team agent reviews every security-relevant change, and its findings go back to the author before merge.
- **Gate:** targets 13, 17 and 18.

## Research track (no merges without a phase gate)
- **Asterinas** (Linux-ABI framekernel in safe Rust): revisit when RISC-V reaches Tier 1 and containers work.
- **Rust in userspace** wherever new code parses untrusted input.
- **eFuse secure boot of the K1.** It is the only real root of trust, and it is irreversible: the owner's decision only.
- **Falcon mode** (SPL → OpenSBI → Linux) to cut U-Boot entirely.
- **Diverse double-compiling** of the toolchain.

## Rejected, with evidence
| Option | Why |
|---|---|
| Own Rust kernel | Podman needs the full namespace, cgroup, overlayfs and seccomp semantics. K1 needs SDIO, Broadcom FullMAC, BT HCI, DWC3, PCIe/NVMe and PMIC drivers. A new kernel has no audit and no CVE flow, and would gain about 2× in size, not orders of magnitude |
| MicroVMs (Firecracker, Kata) | The X60 cores have no H extension, so there is no KVM |
| gVisor | No riscv64 |
| A unikernel per application | No drivers for the real hardware, no containers |
| NixOS as base | No riscv64 binary cache: builds take hours. Its ideas (pinned closures, generations) are taken anyway |
| Improv Wi-Fi as is | Credentials in cleartext over BLE |

## Owner decisions (2026-12-07)
1. **Own SD card:** coming later. Until then, all work stays on the stock card through `/boot/po` slots, and P1 waits.
2. **NVMe:** allowed, only under `/mnt/pureorange/`.
3. **No power meter:** P6 uses proxies. A USB power relay for automated power-cut tests is still open.
4. **Recovery:** own access point with a web page for SSID and password (P5).

## Owner decisions (2026-12-08)
1. **App storage on the SD card, not the NVMe, for now:** the 1 GiB immutable apps region of ADR 0027.
