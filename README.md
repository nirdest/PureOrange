# PureOrange

A minimal, declarative, reproducible, immutable Linux OS. It is built from `allnoconfig` up: each feature is added only when a measurement justifies it.
First target: **Orange Pi RV2** (SpacemiT K1 / "Ky X1", 8× X60 RISC-V, 2 GB RAM).

Status: **M6 done.**
- It boots from verified A/B FIT slots into a root that lives only in RAM.
- It has DVFS, tickless idle, thermal, a watchdog and Wi-Fi, and is reachable over SSH 7.8 s after kernel start.
- It idles at 26 IRQ/s and 42–43 °C (stock: 597/s and 52.9 °C).
- It passed 100/100 consecutive boots and returns to stock by itself.
- Releases are signed and published only when CI (amd64) reproduces the laptop's (arm64) bytes; secrets live in git only age-encrypted.

- It serves Prometheus metrics on port 9100.

Next: power measurement (needs an external meter); see [ROADMAP.md](ROADMAP.md).

| | stock Orange Pi Ubuntu | PureOrange M4 |
|---|---|---|
| Kernel `Image` | 34.5 MB (+22.8 MB initrd) | **6.4 MB** (+3.6 MB initrd with Wi-Fi + SSH) |
| Kernel start → userspace | ~33 s (to graphical) | **1.3 s** |
| Kernel start → SSH login | — | **7.8 s** (Wi-Fi, DHCP) |
| Idle IRQs / temperature | 597/s, 52.9 °C | **26/s, 42–43 °C** |
| Reboots in a row | 1 in 4 warm reboots hang | **100/100** |
| RAM used after boot | ~470 MiB (with services) | **28 MB** |
| Kernel config | 1725 `=y` / 700 `=m`, debug on | `allnoconfig` + [87 symbols](kernel/rv2.config) + [2 patches](kernel/patches), no modules |
| Build | on-board, ~hours | in a container, ~2 min clean, reproducible sha256 |

## Quick start

```sh
cp local.env.example local.env   # board ssh, UART bridge, Wi-Fi credentials (never committed)
tools/po image                   # build the pinned build container (once)
tools/po build                   # -> out/po.itb (kernel + initrd + dtb), SHA256SUMS
tools/po deploy                  # into the inactive slot /boot/po/{a,b}.itb (stock boot untouched)
tools/po pull v0.1.0             # or: the board fetches a signed release into the inactive slot
tools/po try                     # trial-boot it; promote only if it boots, joins Wi-Fi and takes SSH
tools/po boot m4                 # one-shot UART boot of the active slot, return to stock
```

## Layout

| path | what |
|---|---|
| `kernel/` | pinned kernel source (`source.env`), the config fragment on top of `allnoconfig`, and `patches/` applied to it |
| `rootfs/` | `/init` and the `gen_init_cpio` list for the built-in initramfs |
| `board/` | `boot.cmd` (typed over UART), `po.cmd` (slot selection script), `po.its` (FIT layout) |
| `build.sh`, `Containerfile` | the whole build, run inside a pinned Debian snapshot container |
| `tools/` | host side: `po` (entry point) and `uart.py` (boot and measure over the UART bridge) |
| `results/` | raw measurements and UART logs |
| `docs/adr/` | architecture decisions; `docs/research/` holds comparative research |

Read next: [PHILOSOPHY.md](PHILOSOPHY.md), [ARCHITECTURE.md](ARCHITECTURE.md), [ROADMAP.md](ROADMAP.md), [AGENTS.md](AGENTS.md).
