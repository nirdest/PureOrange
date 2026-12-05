# 0006. Idle with WFI only while the vendor OpenSBI is in SPI-NOR

- Status: accepted
- Date: 2026-12-05

## Context
The vendor kernel ships with deep idle off: `x1.dtsi` has its `idle-states` block commented out, and stock has neither `RISCV_SBI_CPUIDLE` nor the SoC broadcast timer (`KY_X1_TIMER`). The vendor OpenSBI 1.3 advertises the SBI SUSP/HSM extensions. M2 tested whether deep idle buys anything. Every boot recovered by itself through the watchdog (M2d).

## Decision
No cpuidle driver. CPUs idle with WFI, as on stock.

## Evidence (`results/measurements.jsonl`, `m2e-*`)
- **CPU non-retentive (`0x90000000`) with the riscv hrtimer broadcast:** the kernel hangs right after `cpuidle-riscv-sbi: idle driver registered`.
- **The same state with the SoC broadcast timer:** the same hang. Enabling that timer needed a Kconfig change and a rename, because the driver no longer builds on 6.6. So the broadcast timer is not the cause: the firmware does not resume harts from non-retentive suspend.
- **Default retentive suspend (`0x0`):** it boots, but SBI returns at once. That gives 309k idle entries/s and 48.3 °C, against 43.0 °C with WFI.

## Consequences
- Idle power rests on tickless idle (M2b) and DVFS (M2c): about 43 °C idle with no heatsink.
- Revisit when the firmware can change. That needs mainline OpenSBI with K1 suspend, which in turn means a firmware update outside SPI-NOR's stock image, so it needs the user's decision.
