# 0034. Kernel alternatives: own kernel, unikernel, Linux-ABI kernels

- Status: accepted (research record)
- Date: 2026-12-09

## Context
The goal asks to look beyond Linux: our own kernel, Rust kernels, unikernels and kernels with a Linux-compatible ABI, aiming for reductions by orders of magnitude. This records what the image consists of and what any kernel must provide here, and why we keep Linux for now.

## Measurements (v0.13.0 build)
| Part | Bytes | Share of `po.itb` |
|---|---|---|
| `Image.zst` (kernel) | 2,728,654 | 32 % |
| `tailscale.zst` (Go, official `--extra-small`, no netstack) | 4,516,352 | 52 % |
| `initrd.zst` (busybox, dropbear, `/bin/po`, Wi-Fi/BT firmware) | 1,250,304 | 15 % |
| `rv2.dtb` | 113,187 | 1 % |
| `po.itb` total | 8,610,456 | |

Kernel built-in code and data by subsystem (`size` of `built-in.a`, uncompressed): drivers 1.41 MB, net 1.33 MB, kernel 1.12 MB, fs 0.83 MB, mm 0.33 MB, lib 0.18 MB, block 0.12 MB, crypto 0.07 MB. The largest leaves are fs/ext4 299 KB, net/bluetooth 281 KB, drivers/usb 239 KB, net/wireless 194 KB, brcmfmac 156 KB, mmc 132 KB and clk 110 KB.

## What any kernel must provide on this board
1. **SoC and board drivers.** SpacemiT K1 clocks and resets (patch 0003), pinctrl, the PXA-style UART, the SoC watchdog (patch 0002), the spm8821 PMIC on I2C (reset and DVFS supply), SDHCI at SDR50, thermal and cpufreq. Today these exist only in the vendor Linux tree.
2. **Radio.** brcmfmac over SDIO, with firmware offload for the station handshake (ADR 0033 step 5a), nl80211 AP mode and Bluetooth `hci_bcm` over serdev.
3. **Containers (ADR 0032).** The agents run in rootless podman: crun, conmon and pasta. They need user, PID, net, IPC and UTS namespaces, delegated cgroup v2, overlayfs, seccomp filters, `binfmt_misc` for `--arch`, TUN, epoll/eventfd/signalfd, and the full Linux syscall ABI used by glibc, musl, Node, Python and Go.

## Alternatives
- **Our own kernel.**
  - The userspace we wrote in Rust is about 60 KB, so a small kernel is plausible for the **recovery path** alone: Wi-Fi, BLE and a web page.
  - It would have to re-implement items 1 and 2: about 1.5 MB of driver code that has no other source, no datasheet for the radio firmware interface beyond brcmfmac, and no way to test except on this board.
  - Item 3 rules it out as the main OS: the products we must run *are* Linux containers.
- **Unikernels (Hermit, Unikraft and similar).**
  - One application, one address space, no processes or namespaces. That is incompatible with podman and with four separate agents on one board.
  - They target VMs; none drives K1, SDIO or brcmfmac.
- **Linux-ABI kernels in Rust (Asterinas, Kerla).**
  - Asterinas is the most mature. Its 2026 priority is production use in standard and confidential x86-64 VMs; RISC-V is Tier 2: it builds and passes basic tests, but the full suite does not run. It cannot load Linux modules by design.
  - **Not verified:** whether Asterinas supports cgroup v2 delegation, user namespaces and overlayfs to the level rootless podman needs.
  - Either way it has no K1 or brcmfmac drivers, so item 1 alone would be a port of the whole board support.
  - Kerla is a small research kernel; there is no evidence of the namespace and cgroup support that containers need.
- **Keep Linux, minimize it.** This is the current path. Every symbol has a reason (`kernel/rv2.config`), and the userspace around it moves to Rust (ADR 0033).

## Decision
Keep the vendor Linux kernel with stable fixes (ADR 0017) as the only kernel. Revisit when either:
- a Linux-ABI kernel supports rootless containers on riscv64 hardware, or
- the recovery path is split out as a separate tiny image (an option, not a plan).

The orders-of-magnitude levers that are measurable today are in the parts we control:
- **Userspace.** C plus shell becomes one Rust binary: wpa_supplicant 1.47 MB and udhcpc/udhcpd/wget were replaced by 58 KB, and `initrd.zst` shrank by 24 % so far. dropbear (964 KB) and busybox (1.09 MB) are the remaining targets.
- **Tailscale.** At 52 % of the image it is the largest item. It is already the official minimum build, so it shrinks only if upstream does or if it stops being part of the base image.
- **Kernel.** Measure the cost of each subsystem. Bluetooth alone is 281 KB, for a recovery path that is also served by Wi-Fi.

## Consequences
- No kernel rewrite. Size, RAM and boot work goes into userspace (ADR 0033), Tailscale packaging and per-subsystem kernel measurements.
- This ADR is to be superseded if a Linux-ABI kernel gains rootless containers on riscv64.

## Evidence
- Sizes: `out/` and `/work/build/*/built-in.a` of the v0.13.0 build.
- Asterinas paper (USENIX ATC 2025): https://www.usenix.org/conference/atc25/presentation/peng-yuke
- Asterinas README (2026 priorities): https://cdn.jsdelivr.net/gh/asterinas/asterinas@main/README.md
- Asterinas book, architecture tiers: https://asterinas.github.io/book/kernel
- Asterinas 0.19: https://phoronix.com/news/Asterinas-0.19-Released
