# 0012. One boot script per slot; slot selection moves into the typed commands

- Status: accepted. Supersedes the shared `/boot/po/po.scr` of 0008.
- Date: 2026-12-06

## Context
- Review found that `deploy` and `pull` replaced the shared `po.scr` before `try`.
- If the trial failed, the active slot still booted through a script that never passed the gate. Rollback did not cover the script.

## Decision
- `/boot/po/{a,b}.scr` sit beside `{a,b}.itb`. `deploy` and `pull` write only the inactive slot's pair.
- `board/boot.cmd` (typed over UART) reads `/boot/po/slot` unless the host set `slot`. It then runs `load /boot/po/${slot}.scr && source …; reset`.
- If a script is missing or invalid, the board resets into stock instead of stopping at a prompt that U-Boot's watchdog servicing would keep alive.
- `secrets.cpio` stays shared by both slots. A bad secrets bundle breaks both slots' network, but stock remains the default boot and `tools/po secrets` restores it. This risk is accepted.

## Evidence
- `try` promoted slot a booting through `a.scr`.
- A nonexistent slot `c` printed `Failed to load '/boot/po/c.scr'`, then reset into stock.
- A corrupted `b.itb` failed with `sha256 error`, reset, and slot a stayed active.
