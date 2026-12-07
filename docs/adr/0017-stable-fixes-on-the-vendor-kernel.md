# 0017. Stable fixes on the vendor kernel: diff at build time plus one merge patch

- Status: accepted. It amends 0005 (patches, not a copied tree).
- Date: 2026-12-07

## Context
- **The vendor tree is frozen.** `orange-pi-6.6-ky` is still at `ae9e974` (6.6.63, March 2025), and `orangepi-build` has no newer branch for the RV2. Stable is at 6.6.164: 101 releases, 221 changed files in our network and USB attack surface alone, plus RISC-V fixes such as saving `SR_SUM` across context switches.
- **Vendor changes to upstream files are few.** The vendor tree adds about 3.8 M lines on top of 6.6.63, but modifies only 288 upstream files.
- **Conflicts are few.** Applied three-way, `v6.6.63..v6.6.164` conflicts in 15 files. Nine of them are in our build, with 11 conflict hunks.
- **Mainline (v7.4-rc5) is the destination, but not yet.** It builds with our feature set: every symbol is kept, `Image` is 5.01 MB, DTB 35 KB. But it has no K1 watchdog driver, and that driver is our recovery net. Branch 6.6 LTS also ends soon, so this ADR is a bridge.

## Decision
- **Sources.** `kernel/source.env` pins `v6.6.63` and `v6.6.164` by commit hash, plus `STABLE_SKIP`, the 16 conflicting paths.
- **Base commit.** `build.sh` applies `git diff v6.6.63 v6.6.164` to the vendor tree, skipping those paths. It commits the result once and tags it after its inputs.
- **Hand merges.** `kernel/patches/0000-*` carries the merged changes for the 7 built files that needed them. In `cpufeature.h` and `hwcap.h` the vendor version wins. The 6 files outside our build keep their vendor version.
- **Warm builds.** A build skips the reset and the patch application when the tree already equals base plus patches. Rewriting `processor.h` would otherwise force a full rebuild: 78 s instead of 3 s.
- **Rejected alternatives:**
  - a fork of the vendor tree: a second repository to maintain;
  - the stable diff as a patch file: 1.1 M lines in git.

## Verification
- Cold base build: 152 s to prepare the tree and 69 s to build. Warm build: 3 s with unchanged sums.
- `try` promoted the slot.
- 10/10 soak with `stock_back`.
- No warnings from our kernel. The BUG and WARNING lines in the trial log come from stock Ubuntu shutting down and booting again.
- Network time over four alternating A/B series: 6.6.63 gave 8.36 and 7.46 s, 6.6.164 gave 7.50 and 7.43 s. No regression.

## Next
- Port the vendor watchdog (`x1_wdt.c`) to mainline, then trial mainline the same way.
- Each later stable release only changes `STABLE_REV`, plus `STABLE_SKIP` and `0000` if new conflicts appear.
