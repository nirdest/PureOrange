# 0045. No SBI cpuidle: the vendor OpenSBI has no usable idle state

- Status: accepted (experiment rejected)
- Date: 2026-12-10

## Context
Idle cores only execute WFI: the vendor `x1.dtsi` keeps its SBI idle states commented out, and `RISCV_SBI_CPUIDLE` is off. A deeper idle state is the obvious energy lever on a board without a heatsink.

## Experiment
All tests were one-shot bench boots of slot b. Each hang ended in a watchdog reset, and the board was back in stock with no human involved.

1. **`CPU_NONRET`** (SBI HSM suspend `0x90000000`, `local-timer-stop`) on all eight cores.
   - **Result:** at about 0.23 s every core stalls (RCU stall), then the WDT resets the board.
2. **Same state, plus the SoC broadcast timer** (`ky,soc-timer`, `counter0` has `ky,timer-broadcast`).
   - Enabling it needed two fixes to the vendor driver: it was hidden behind `COMPILE_TEST`, and its `timer_shutdown()` clashes with the core function of 6.2+.
   - **Result:** the same hang, then the WDT reset at 20 s.
3. **Retentive `cpu-ret`** (`0x10000000`, from `x1-pro.dtsi`).
   - It boots, and the driver registers for all CPUs.
   - Over 10 s, CPU3 entered the state 266,903 times for 4.15 s in total: 15.5 µs per entry, about 26,000 SBI round trips per second per idle core.
   - That is not sleep. The firmware returns almost at once, so the core spins through M-mode instead of resting in WFI.
   - `PO-NET` and SSH were slower than usual on this build.

## Decision
- Keep WFI only: no SBI cpuidle, no idle-state DT patch, no SoC timer driver.
- The vendor's own choice to comment the states out stands.
- Reconsider only with a different OpenSBI (one built by us) whose HSM suspend actually gates the core. Measure that with a power meter, not with temperature.
