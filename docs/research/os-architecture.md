# Research: which OS architecture, and where the orders of magnitude are (2026-12-07)

This is the evidence behind [ROADMAP.md](../../ROADMAP.md).
- Board facts come from read-only probes on stock Ubuntu.
- Size and RAM figures for applications are estimates until measured (P4).

## Board facts (probed)
| Fact | Consequence |
|---|---|
| ISA `rv64imafdcv_…_sscofpmf_sstc_svpbmt`, **no `h`**, no `/dev/kvm` | No hardware virtualization, so no microVMs |
| `sscofpmf`, PMU in `/sys/bus/event_source` | `perf` sampling with low overhead |
| `/sys/power/mem_sleep`: `s2idle [deep]` | Suspend-to-RAM exists: the only path to large energy savings |
| Onboard AP6256: Wi-Fi via `bcmdhd`, Bluetooth `hci0` via `hci_uart` + `btbcm` | The USB Wi-Fi dongle is not needed. Mainline supports the chip with `brcmfmac` (SDIO) and `hci_uart` |
| Boot ROM: "sdcard always has first boot priority" (vendor `board/ky/x1/spl.c`). The stock card carries FSBL, env and U-Boot at sectors 256/768/1664, and the env loads from MMC (`bootdelay=3` there, 0 in SPI) | Our own card can carry our own bootloader with SPI-NOR untouched. The 3 s autoboot delay is not a hardware limit |
| Vendor U-Boot `x1_defconfig`: `CMD_EXT4_WRITE=y`, `ZSTD=y`, `RSA` off | Bootcount rollback in `boot.scr` without `saveenv`. FIT signatures need our own build |
| Stock idle: 474 MB RAM used | The baseline for application layers |

## Kernel options
**Mainline v7.4-rc5** built with our feature set; no Kconfig symbol was dropped.
- `Image` 5.01 MB, DTB 35 KB.
- Drivers exist for everything we use: pinctrl, CCU, reset, I2C, P1 PMIC (regulators and reboot), DWC3 + USB2 PHY + combo PHY, thermal, cpufreq-dt, 8250 UART, plus SD, EMAC, PCIe and SPI.
- **Missing: a K1 watchdog.** There is no driver and no node, and no patch was found.

**Vendor 6.6.63 + stable 6.6.164** (ADR 0017): built, promoted, 10/10 soak. The vendor branch is frozen.

**A Linux-ABI kernel in Rust:**

| Project | State | Fit |
|---|---|---|
| Asterinas | framekernel in safe Rust, ~210 syscalls; x86-64 Tier 1, RISC-V Tier 2; 2026 focus on x86 VMs | closest to a candidate, but no K1 drivers and no container stack |
| StarryOS (on ArceOS) | Linux syscalls, riscv64, musl rootfs; mostly QEMU | research |
| ArceOS | modular unikernel; "compatible with Linux apps" unchecked | research |
| vibeOS | arm64, 0 dependencies, 739 KiB kernel, 259 k lines written by AI agents in 4 days; QEMU virt only, no Linux ABI | the methodology, not the kernel |
| Open Nexus OS | microkernel derived from Redox, pre-proof of concept | none |
| Unikraft, OSv, HermiTux | ELF binary compatibility, ~160 syscalls enough for Go and Python | VMs; no real drivers |

**Conclusion: Linux stays.**
- **Podman** needs the full namespace, cgroup v2, overlayfs, seccomp, netlink and nftables semantics.
- **K1 drivers** amount to hundreds of thousands of lines, and there is no Rust version of any of them.
- **On real hardware** the iteration speed is bounded by boot and hang cycles, not by how fast code is written.
- **The size gain** of a custom kernel is about 2× (≈ 1 MB vs ≈ 2–2.5 MB for a tuned Linux), not orders of magnitude.

## Where the orders of magnitude are
They come from separating the base from the applications, not from replacing the kernel.

| | Stock Ubuntu | PureOrange base (limit) |
|---|---|---|
| Image | GBs | ≈ 1.5 MB |
| RAM | 474 MB | ≈ 12 MB |
| Power-on → network | tens of seconds | ≈ 3.5 s |

### Application layers (estimates)
| Layer | Disk | RAM | riscv64 |
|---|---|---|---|
| Tailscale (Go, static) | 30–40 MB | 30–50 MB | official build |
| Transmission | ~3 MB | 10–30 MB | Alpine, Debian |
| Podman + crun + conmon + pasta | 80–120 MB | ≈ 0 idle (no daemon) | Alpine, Debian |
| Node.js + Claude Code | ~150 MB | 200–500 MB | via npm and Node; system `ripgrep` |
| Codex CLI (Rust) | ~50 MB | 50–100 MB | build from source |
| Python + Hermes Agent | 150–300 MB | 100–300 MB | some wheels must be built |
| **Total** | **≈ 0.5–0.7 GB** | **≈ 0.5–1.0 GB concurrently** | fits in 2 GB with zram and cgroup limits |

**Energy:** while awake, the OS only matters through wakeups, and the system is already tickless. Large savings need `deep` suspend, which conflicts with always-on Tailscale and Transmission. So it is a mode, not a default.

## Running applications: options compared
| Approach | Overhead | Isolation | Base bloat | Verdict |
|---|---|---|---|---|
| Native in the base | none | none | high | no |
| **erofs layer + namespaces/cgroup/seccomp/Landlock** | ≈ none | good | none | **default** |
| Podman container | ≈ none at runtime, storage duplication | good | none (it is a layer) | for third-party images (few for riscv64) |
| gVisor | — | — | — | no riscv64 |
| microVM | — | — | — | no H extension |
| Unikernel per app | — | — | — | no drivers, no containers |

## Wi-Fi recovery over a phone or Mac
1. **Pre-provisioned hotspot as fallback SSID**, then the tailnet, then SSH. Zero new code, WPA2/3 crypto.
2. **Bluetooth PAN tethering** (iPhone and Android personal hotspot over Bluetooth). Pre-paired; needs bluetoothd and D-Bus in a recovery layer, a few MB. Mac support unverified.
3. **BLE GATT.** Improv Wi-Fi is cleartext, so it would need our own protocol: payload signed with the owner's SSH key and encrypted to the device key, plus a client (Web Bluetooth in Chrome; not iOS Safari).

## Methodology adopted from vibeOS
**How vibeOS works:**
- A coordinator writes briefs and reviews diffs; it never writes features itself.
- Workers run in separate git worktrees.
- A full test matrix runs before every merge.
- Security-critical changes go to an independent agent whose job is to break them with tests.
- `CLAUDE.md` is the contract: hard rules and per-component guarantees.
- Hermetic tests, including power-cut file system tests.

**What PureOrange adds:**
- Hermetic QEMU riscv64 tests for everything that is not a K1 driver.
- A hardware bench: the UART plus a USB power relay.
- A TLA+ model of update and rollback.
- Fuzzing and Kani for Rust parsers.

## Sources
- vibeOS: https://github.com/DimitriFourny/vibeOS
- ArceOS: https://github.com/arceos-org/arceos
- StarryOS: https://github.com/Starry-OS/StarryOS
- Asterinas: https://arxiv.org/abs/2506.03876, https://www.usenix.org/conference/atc25/presentation/peng-yuke
- Unikraft binary compatibility: https://archive.fosdem.org/2024/events/attachments/fosdem-2024-3386-linux-binary-compatible-unikernels-with-unikraft/slides/22472/fosdem24-unikraft-linuxbin_exqxPF3.pdf
- HermiTux: https://www.ssrg.ece.vt.edu/papers/tc21.pdf
- Open Nexus OS: https://open-nexus.netlify.app/blog/state-of-nexus-proof-of-concept
- Improv over BLE (cleartext): https://improv.hexdocs.pm/readme.html
- Vendor build system: https://github.com/orangepi-xunlong/orangepi-build
