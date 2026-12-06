# 0014. Gate unused clocks: keep only CPU, CCI, DDR and secure clocks out of clk_disable_unused

- Status: accepted, pending a power measurement. It supersedes the `clk_ignore_unused` part of 0013.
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

## Decision
- **Patch 0003** marks exactly those clocks `CLK_IGNORE_UNUSED`, by clock id, in `ky_ccu_probe`.
- **`clk_ignore_unused` leaves the built-in command line.** 21 unused clocks are now gated: PLL3 and PLL1 dividers, PCIe1, DMA, QSPI, SDH0/2, HDMI, TWSI4-7.

## Consequences
- **No thermal gain was measured.** In the alternated A/B idle run (clkab) the mean was 42.4 °C with the patch and 42.4 °C without it. It is kept by the maintainer's decision until a power meter shows whether the 21 gated clocks save milliwatts. If they do not, revert it (commit `501a3f0` has the revert).
- **If a future driver needs one of the gated clocks,** it claims it through its DT `clocks` property, as it should.
- **If a hang ever comes back at "Disabling unused clocks",** the built-in WDT open timeout (0013) still resets the board.

## Evidence
See `results/measurements.jsonl`: m7-clk1 … clk8, the try and soak runs, and clkab-a/b.
