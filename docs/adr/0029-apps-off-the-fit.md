# 0029. Applications live in the SD apps region, not in the FIT

- Status: accepted (2026-12-08). Supersedes the FIT-layer decision of ADR 0026.
- Date: 2026-12-08

## Context
- **The Transmission FIT layer of ADR 0026 is paid by every boot**, even when the daemon is unused:
  - FIT 8.5 → 18.4 MB
  - U-Boot load +1.25 s
  - about 40 MB of RAM (unpacked into the initramfs)
- **ADR 0027 gave the board persistent storage**, and ADR 0028 a chroot runtime tree with Debian's libc, Node and Python.

## Decision
- **The FIT carries only the base system and Tailscale.** The Transmission layer and its Containerfile step are gone.
- **Transmission joins the runtime tree.** `apps/rt.sh` adds `transmission-daemon:riscv64` to the same apt closure as Node and ripgrep. The tree is installed into `/apps/rt`, and Hermes (`apps/hermes.sh`) is installed into the same tree.
- **One hardware gate for all of them:** `tests/apps.sh`, with `INSTALL=1` to (re)install the trees. It starts Claude Code, Hermes, Codex (when built) and Transmission in the chroot, then ends the session at once.

## Measured on the board (2026-12-08, `tests/apps.sh b`)
- **FIT:** 18.39 → 8.84 MB.
- **Boot:** U-Boot prompt → `Starting kernel` 1.99 s. `Starting kernel` → `PO-READY` 1.90 s (was 2.6 s).
- **Used RAM in PureOrange** (total − available): 74 → 29 MB.
- **Apps:**
  - `claude --version`: 10.1 s
  - `hermes --version`: 4.4 s
  - Transmission RPC: 409
- **Region:** 368 MB of 1 GiB used by rt, Hermes and state.
