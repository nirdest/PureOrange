# Roadmap

Each milestone ends with measurements committed to `results/` and compared to the baseline. Targets are research guides: when one proves unreachable, record the evidence.

## Baseline: stock Orange Pi Ubuntu 24.04, kernel 6.6.63-ky (2026-12-04)
Source: `../orangepi-rv2` reports.
- Kernel `Image` 34.5 MB, initrd 22.8 MB, `/lib/modules` 224 MB.
- Idle at 48–50 °C with governor `performance`, 46 °C with schedutil. IRQs 528–727/s.
- `systemd-analyze` reports 33 s from kernel start to graphical. A full reboot takes about 65 s. 1 in 4 warm reboots hang.
- About 470 MiB RAM in use with services. Power not yet measured: the PMIC reads 0 mA, so an external USB-C meter is required.

## Targets
| Metric | Target | Research goal |
|---|---|---|
| Idle RAM | < 100 MB | < 30 MB |
| Uncompressed kernel | < 10 MB | < 5 MB |
| Linux start → SSH | < 10 s | |
| Power | < 2 W | |
| Idle temperature | < 40 °C (state the ambient) | |
| Reboots in a row | 100 | |
| Build | byte-reproducible, no drift | |

## Milestones
- [x] **M0 Repo and method.** Docs, ADRs, pinned container, reproducible build.
- [x] **M1 Minimal boot** (2026-12-05). The kernel (`allnoconfig` + 39 symbols + 1 patch) and a busybox initramfs boot to an interactive UART shell. Boots are one-shot, and the board returns to stock automatically via PMIC reboot.
  - `Image` **5.04 MB**, with the initramfs included (stock: 34.5 + 22.8 MB). Builds are byte-reproducible.
  - Kernel start → userspace ready: **0.83 s** (stock: about 33 s to graphical).
  - RAM used: **26.3 MB** (MemTotal − MemAvailable).
  - It took 6 boots: the UART needed DMA → patch 0001 dropped DMA, the dram_range supplier was missing, and regulators were needed for the PMIC. See `results/measurements.jsonl`.
- [x] **M2 Base platform** (2026-12-05). Measured idle over 60 s after a 120 s settle, against stock Ubuntu (schedutil):
  - IRQs **26/s** (stock 597/s): `NO_HZ_IDLE` + `HIGH_RES_TIMERS`. With `allnoconfig`'s periodic tick it was 2008/s.
  - Idle **42–43 °C** (stock 52.9 °C), with no heatsink and ambient not measured. The gain comes from cpufreq + schedutil. Those needed the PMU power domains (`KY_PM_DOMAINS` + `MFD_SYSCON`), so that the PMIC, which supplies the CPU, probes before cpufreq.
  - Thermal sensors and the CPU cooling device are up.
  - **Watchdog guards the whole boot** (patch 0002): the core pings it until `/init` feeds it. A hang resets the board in 15–60 s with no human involved.
  - **cpuidle rejected** (ADR 0006): vendor OpenSBI does not resume from non-retentive suspend, and retentive suspend is worse than WFI.
  - RAM 28 MB, `Image` 5.1 MB.
- [x] **M3 Connectivity and SSH** (2026-12-05). The board has no cable, so the uplink is Wi-Fi: an MT7601U on the onboard USB hub (DWC3/xHCI). WPA2 via a static `wpa_supplicant`, DHCP via busybox `udhcpc`, and `dropbear` with key-only auth (ADR 0007).
  - Linux start → SSH login: **7.8 s** (target < 10 s); IP address at 7.3 s. Wi-Fi interface at 2.9 s, associated at 4.6 s.
  - Root causes found along the way:
    - The K1's DMA is not cache-coherent, so it needs `RISCV_ISA_ZICBOM` + `RISCV_ISA_SVPBMT`. `allnoconfig` drops both.
    - The SoC TRNG (`HW_RANDOM_KY`) is needed, or `wpa_supplicant` waits 6 s for entropy.
  - `Image` with the initramfs is 9.9 MB, at the 10 MB limit. Static glibc binaries account for about 1.9 MB of that.
- [x] **M4 Immutable root and A/B** (2026-12-06, ADR 0008).
  - **Immutable root.** The root is rebuilt in RAM every boot from a verified, byte-reproducible initrd. Nothing is written back, so nothing drifts. Persistent `/var` waits until something needs it, and the user picks where it lives.
  - **A/B FIT slots** `/boot/po/{a,b}.itb`. U-Boot `bootm` checks the sha256 of the kernel, initrd and dtb. If a slot fails to load or verify, the board resets into stock.
  - **Rollback is orchestrated by the host:**
    - `tools/po try` promotes a slot only after it boots, joins Wi-Fi and accepts an SSH login.
    - A good slot was promoted and a corrupted one rejected.
    - A boot counter on the device is impossible without writes to the stock boot path.
  - **100 consecutive boots, PureOrange → PureOrange: 100/100 pass,** with no watchdog resets. This needed no power switch.
    - Userspace ready in 1.34 s (median), max 1.36 s.
    - IP address in 7.34 s (median); p90 8.4 s, max 14.6 s (one slow DHCP).
  - Kernel `Image` alone is 6.4 MB (target < 10 MB). Initrd 3.6 MB.
- [x] **M5 GitOps, signing and secrets** (2026-12-06, ADR 0009, 0010, 0012).
  - **Secrets out of the image.** `po.itb` is device-neutral. Secrets live in git as one age-encrypted bundle, `secrets/device.env.age`, and reach the board as `/boot/po/secrets.cpio`, appended to the initrd at boot. `sops` is not in the Debian snapshot, and plain `age` covers four values.
  - **Cross-host reproducibility.** CI (GitHub Actions, amd64) rebuilt v0.1.0 byte-identical to the arm64 laptop build: all six artifacts.
  - **Signed releases.** The maintainer signs `SHA256SUMS` with `ssh-keygen -Y`. CI publishes only if its bytes match and the signature verifies, so it holds no secrets.
  - **Pull and gate.** `tools/po pull v0.1.0`: stock Ubuntu downloaded the release, verified signature and sha256, and wrote the inactive slot; `tools/po try` promoted it. With a foreign signer key, `pull` exited 255. The inactive slot, which held a different image, kept its mtime and size, and the temp dir was removed.
- [x] **M6 Observability** (2026-12-06, ADR 0011).
  - **Metrics endpoint.** `http://<board>:9100/cgi-bin/metrics` serves Prometheus text, from busybox `httpd` plus one sh script. 17 series, scraped over Wi-Fi at 7.7 s uptime.
  - **Health checks.** `tools/po try` gates on boot, network, SSH login, and records a metrics scrape.
  - **Open, needs hardware or a collector.**
    - Power (< 2 W target) needs an external USB meter.
    - Remote logs need a syslog collector (`syslogd -R`).
- [x] **M7 Optimize and harden** (2026-12-06, ADR 0013). Each step passed `tools/po try` (boot, Wi-Fi, SSH, metrics), and the result passed 20/20 consecutive boots.
  - **Done.**
    - Recovery nets are built into the kernel (WDT open timeout, panic reboot, `clk_ignore_unused`), after a typed-bootargs failure needed a power cycle (m7-ssetenv). Verified: an unfed boot reset at 31.5 s; 20/20 consecutive boots after.
    - Recovery net: `/init` freezes the watchdog feeder before `reboot -f`, so a CPU wedged in the kernel still ends in a WDT reset (m7-wedge).
    - Kernel `Image` shrank 6.4 → 4.9 MB, and PO-READY 1.34 → 0.97 s. The changes: `EXPERT` (allnoconfig drops default-on BLOCK, IO_URING, AIO, VT, SLUB_DEBUG…), `-Os`, no signed-regdb RSA, no vector.
    - httpd runs as uid 65534.
    - `measure` reports the top IRQ sources.
  - **Rejected after measuring.**
    - Removing `clk_ignore_unused`: the kernel hangs at the unused-clock disable.
    - `nr_cpus=4`: the difference was within noise.
  - **Open.**
    - Unused-clock gating. The vendor CCU leaves CPU-cluster and DDR clocks unclaimed, and it hangs reading `ssp2_sec_clk` (m7-clkdbg). This needs a CCU patch marking those clocks critical first.
    - Coalesce the dongle's ~145 xHCI IRQ/s (`imod-interval-ns`).
    - `freq_list` for faster Wi-Fi association.
    - Power with an external meter.
- [ ] **Later.**
  - Mainline kernel (≥ 7.2) once reset, watchdog and USB2 land.
  - Compressed `Image` in the FIT (~0.2 s of SD read), kernel size below 3 MB.
  - Other boards and architectures.
  - Nix if its reproducibility beats the container on cost.
