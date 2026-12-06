# 0013. Recovery nets live in the kernel; bootargs live in the slot script

- Status: accepted. Supersedes the boot flow of 0012 (typed bootargs).
- Date: 2026-12-06

## Context
- Incident m7-ssetenv: a stop key still in flight reached the U-Boot prompt and turned `setenv bootargs` into `ssetenv`.
- The kernel booted with the DT's default command line. It had no `clk_ignore_unused`, so it hung at the unused-clock disable. It had no `watchdog.open_timeout`, so the kernel fed the WDT forever.
- The health gate refused the slot, but the board needed a human power cycle. Safety depended on characters typed over a UART.

## Decision
- **Safety-critical settings are built into the kernel** (`rv2.config`):
  - `WATCHDOG_OPEN_TIMEOUT=30`;
  - `PANIC_TIMEOUT=10`;
  - `CMDLINE="clk_ignore_unused"` with `CMDLINE_EXTEND`, appended to whatever the bootloader passes.
- **`bootargs` move into each slot's script** (`board/po.cmd`), so they are versioned and sha-verified with the image. The host types only `setenv po_args …` for experiments, plus `setenv slot X` for a trial.
- **`uart.py` sends Ctrl-C before typing**, which clears stray stop keys.
- **Releases before v0.3.0 lack all of this**, so `tools/po pull` refuses any release whose `po.scr` does not set `bootargs`.

## Evidence
- m7-opentimeout: with no feeder, no reboot command and no timeout on the command line, the SoC WDT reset the board 31.5 s after kernel start.
- 20/20 consecutive boots followed. v0.3.0 was reproduced by CI, pulled and promoted.
- `pull v0.2.0` exited 1 with the slot unchanged.
