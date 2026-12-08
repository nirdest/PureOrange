# 0024. The watchdog stays armed through shutdown

- Status: accepted (hardware-checked 2026-12-08)
- Date: 2026-12-08

## Context
- **The incident (2026-12-08).** The recovery-AP test boot reached `/init`'s automatic reboot (`po.reboot`). The init script freezes the userspace feeder, then calls `reboot -f`, relying on the SoC watchdog if the reboot hangs (ADR 0013).
- **The board never reset.** It stayed in PureOrange for more than 40 minutes. Userspace was still running: ntpd kept writing to the tty. kmsg output, the Wi-Fi supervisor and BLE advertising all stopped. That fits a reboot hung inside the kernel after printk was blocked.
- **The likely cause of the missing reset (hypothesis until the hardware checks below pass).** The vendor driver `x1_wdt.c` has a `.shutdown` hook that stops the watchdog in `device_shutdown()`. Any hang after that point is unrecoverable without a human.

## Decision
- **Patch 0009.** `spa_wdt_shutdown()` still cancels the in-kernel feed timer, but leaves an active watchdog enabled. Nothing feeds it after that, so a hung reboot ends in a watchdog reset within the timeout (15 s, set by `busybox watchdog -T 15`).
- **No change for a normal reboot.** The PMIC restart wins long before the timeout.
- **`tests/recovery-ap.sh`:** `nc` gets a 10 s timeout. The supervisor tore the AP down before httpd answered, and the hung `nc` kept the console shell blocked.

## Checked on hardware (2026-12-08)
- Freezing the feeder (`killall -STOP watchdog`) resets the board in 13.4 s.
- 10 of 10 boots that race `blerecover` against `killall -STOP watchdog; reboot -f` came back to stock.
- The original hang did not reproduce, so the cause stays a hypothesis. The patch is still a strict improvement: a hang after `device_shutdown` now ends in a reset.

## Still open
- A soak of reboots with this patch.
- If possible, a forced hang after `device_shutdown` (for example, a test-only hang in a late shutdown hook) that must end in a reset.
