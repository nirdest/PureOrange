# PureOrange

A minimal, declarative, reproducible, immutable Linux OS. It is built from `allnoconfig` up: each feature is added only when a measurement justifies it.
First target: **Orange Pi RV2** (SpacemiT K1 / "Ky X1", 8× X60 RISC-V, 2 GB RAM).

Status: **Phase I done** (v0.5.0: vendor kernel + stable 6.6.164). Next: an own SD card with its own bootloader, mainline, verified application layers and OTA. Goals and phases in [ROADMAP.md](ROADMAP.md).
- It boots from verified A/B FIT slots into a root that lives only in RAM.
- It has DVFS, tickless idle, thermal, a watchdog and Wi-Fi, and runs a host-key-checked SSH command about 1.25 s after kernel start and **5.1 s after the first BootROM byte, unattended** (U-Boot boots it through a try-once flag on the SD card, ADR 0042; Wi-Fi address at about 0.87 s after kernel start).
- It passed 100/100, then 20/20 after the M7 kernel trim, consecutive boots, and returns to stock by itself.
- Releases are signed and published only when CI (amd64) reproduces the laptop's (arm64) bytes. Secrets live in git only age-encrypted.
- It serves Prometheus metrics on port 9100 (unprivileged CGI).

| | stock Orange Pi Ubuntu | PureOrange (M7) |
|---|---|---|
| Kernel `Image` | 34.5 MB (+22.8 MB initrd) | **4.9 MB** (+3.6 MB initrd with Wi-Fi, SSH, metrics) |
| Kernel start → userspace | ~33 s (to graphical) | **0.97 s** |
| Kernel start → IP / SSH command | — | **0.87 s** median IP (`PO-NET`); **1.25 s** median verified SSH command (soak, ADR 0036-0041; was 7.4 s to an IP) |
| First BootROM byte → SSH command, unattended | stock: 3 s countdown + Ubuntu | **5.10 s** median (`tools/po auto`, ADR 0042, 0043; 3.8 s of it is the vendor SPL/U-Boot) |
| RAM used, idle | 510 MB (Ubuntu, 2 min after boot) | **26 MB**; **51 MB** with Tailscale up (`free`, v0.20.0) |
| Idle IRQs / temperature | 597/s, 52.9 °C | **29/s, 40.75 °C avg / 41.0 °C max** (onboard Wi-Fi, ADR 0018) |
| Reboots in a row | 1 in 4 warm reboots hang | **100/100**, then **20/20** after the M7 trim |
| RAM, MemTotal − MemAvailable | ~470 MiB (with services) | **36 MB** (about 23 MB actually allocated; the rest is the kernel's free-page reserve) |
| Kernel config | 1725 `=y` / 700 `=m`, debug on | `allnoconfig` + [93 symbols](kernel/rv2.config) + [2 patches](kernel/patches), no modules |
| Build | on-board, ~hours | in a container, reproducible sha256 on arm64 and amd64 |

Idle numbers: 60 s after a 120 s settle, no heatsink, room temperature not controlled. The M2 figures (26 IRQ/s, 42 °C) predate Wi-Fi.

### Brief targets

| Target | Result |
|---|---|
| Idle RAM < 100 MB | met: 36 MB (MemTotal − MemAvailable) |
| Research: idle RAM < 30 MB | **not met** by that metric (36 MB); about 23 MB is actually allocated, the rest is the kernel's free-page reserve |
| Kernel < 10 MB (research < 5 MB) | both met: 4.9 MB |
| Boot to SSH < 10 s | met: IP at 7.4 s median, SSH login at 7.8 s, from kernel start (U-Boot adds ~1.5 s after the 3 s autoboot) |
| 100 reboots in a row | met: 100/100 |
| Reproducible, no drift | met: byte-identical on two hosts; RAM root |
| Idle < 40 °C | **not met**: 40.7–40.9 °C bare board, ambient unknown. Gating the 21 unused clocks (patch 0003) measured no thermal gain. Remaining levers: a heatsink, Ethernet instead of the USB Wi-Fi dongle |
| Power < 2 W | **not measured**: needs an external USB meter |

## Quick start

```sh
cp local.env.example local.env   # board ssh and UART bridge addresses (never committed)
tools/po image                   # build the pinned build container (once)
printf %s "$pass" | tools/po secrets-set WIFI_PSK  # edit the age bundle (also WIFI_SSID,
                                 #   SSH_HOST_KEY, AUTHORIZED_KEYS); key in ~/.config/pureorange
tools/po build                   # -> out/po.itb (kernel + initrd + dtb), SHA256SUMS
tools/po secrets                 # install the decrypted bundle as /boot/po/secrets.cpio
tools/po deploy                  # into the inactive slot /boot/po/{a,b}.{itb,scr} (stock untouched)
tools/po pull v0.4.1             # or: the board fetches a release signed for that tag (>= v0.4.1)
tools/po try                     # trial-boot it; promote only if it boots, joins Wi-Fi and takes SSH
tools/po boot m7                 # one-shot UART boot of the active slot, return to stock
```

## Layout

| path | what |
|---|---|
| `kernel/` | pinned kernel source (`source.env`), the config fragment on top of `allnoconfig`, and `patches/` applied to it |
| `rootfs/` | `/init` and the `gen_init_cpio` list for the built-in initramfs |
| `board/` | `boot.cmd` (typed over UART), `po.cmd` (per-slot boot script), `po.its` (FIT layout) |
| `build.sh`, `Containerfile` | the whole build, run inside a pinned Debian snapshot container |
| `tools/` | host side: `po` (entry point) and `uart.py` (boot and measure over the UART bridge) |
| `results/` | raw measurements and UART logs |
| `docs/adr/` | architecture decisions; `docs/research/` holds comparative research |

Read next: [PHILOSOPHY.md](PHILOSOPHY.md), [ARCHITECTURE.md](ARCHITECTURE.md), [ROADMAP.md](ROADMAP.md), [AGENTS.md](AGENTS.md).
