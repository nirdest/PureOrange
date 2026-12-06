# 0014. Gating unused clocks: works, measured no gain, rejected

- Status: rejected. 0013 stands: `clk_ignore_unused` stays built in.
- Date: 2026-12-07

## Context
- Without `clk_ignore_unused` the kernel hung at "clk: Disabling unused clocks", so every clock the firmware left running stayed on.
- No DT consumer claims the CPU cluster, CCI-550 and DDR clocks.
- Reading the APBC2 secure-domain gates from S-mode hangs the bus.

## Method
- A temporary debug patch to `clk.c` allowed only listed clocks to be disabled or unprepared, and printed each action. It was built by `mkdbg.sh` in the session scratchpad and never committed.
- The kernel was booted without `clk_ignore_unused`, from slot b, without promoting it.
- With nothing allowed, the board booted. So the walk itself is harmless and the hangs come from gating or reading specific clocks.
- Two allowlists booted 3/3:
  - every clock except CPU, CCI, DDR (with DPLL and DFC levels) and `_sec`;
  - the same set minus CCI-550.
- Earlier failures:
  - gating the CPU, DDR and CCI clocks hung the board;
  - reading `ssp2_sec_clk` hung the board;
  - debug printk under the clock locks shifted where a hang showed up, so the last console line before a hang is not proof of its cause.

## Tried
- **Patch 0003** (commit `225e771`, reverted in the next commit) marks exactly those clocks `CLK_IGNORE_UNUSED`, by clock id, in `ky_ccu_probe`.
- **`clk_ignore_unused` left the built-in command line,** and 21 unused clocks were gated: PLL3 and PLL1 dividers, PCIe1, DMA, QSPI, SDH0/2, HDMI, TWSI4-7.

- It booted, joined Wi-Fi and accepted SSH (try, 3/3 boots).

## Decision
- **Rejected.** In an alternated A/B idle measurement in one session (clkab), the mean temperature was 42.4 °C with the patch and 42.4 °C without it. The ambient drift between days (40.8 → 42 °C) is larger than any effect.
- A patch that brings no measured gain is not worth keeping in the TCB, especially when it gates DMA, PCIe1 and I2C clocks on a vendor CCU.

## Consequences
- The patch and the diagnosis stay in history (`225e771`).
- Re-test it when an external power meter is available: gating may save milliwatts that temperature cannot resolve.

## Evidence
See `results/measurements.jsonl`: m7-clk1 … clk8, the try and soak runs, and clkab-a/b.
