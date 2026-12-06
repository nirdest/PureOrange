# 0016. One slot reader, a readiness marker, and a soak that can fail

- Status: accepted. It refines 0012 (A/B slots).
- Date: 2026-12-07

## Context
`deploy`, `pull` and `try` each derived the inactive slot as "b if a, else a".
- An empty or corrupt `/boot/po/slot`, or an ssh failure, became `a`. That could be the slot actually booting.
- `deploy b` could overwrite the active slot.
- The FIT and the script are replaced by two `mv`s. An interruption between them leaves a mixed pair, which `try` would happily trial.
- `soak` exited 0 even when boots failed, and never checked that stock came back.

## Decision
- **One `active()` reader** returns `a`, `b`, or empty (no slot file on a fresh board). Anything else, or an ssh failure, aborts before anything is written. Deploying into the active slot is refused.
- **Readiness marker.** `install_slot` deletes `<slot>.ok`, moves both files, then writes `<slot>.ok` as the pair's sha256. `try` trials only a slot whose marker verifies. An interrupted install, or a pair changed afterwards, cannot be promoted.
- **First install.** It writes no slot file. The first `try` trials and promotes `a`.
- **Soak verdict.** `soak` waits for stock SSH after the last boot, records `stock_back`, and exits non-zero unless all N boots passed and stock returned.
- **Build.** `build.sh` reuses the kernel tree when the pinned commit is present, rather than when HEAD equals it, because after a build HEAD is the last patch. It writes `SHA256SUMS` without a pipe, so a missing artifact fails the build.

## Verification
- `tests/slots.sh` runs on the host with ssh, scp and the UART trial stubbed. It covers a first deploy, a→b, b→a, an explicit deploy into the active slot, a failed gate, a missing marker, a pair changed after install, a bad or empty slot file, and an ssh failure. The pre-change `tools/po` fails 16 of its checks.
- On the board: deploy, try (promoted), and `soak 3` (3/3, `stock_back: true`).
- A warm build does not fetch and takes 6 s.
