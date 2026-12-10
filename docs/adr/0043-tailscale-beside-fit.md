# 0043. The Tailscale squashfs lives beside the FIT, not inside it

- Status: accepted (supersedes the packaging part of ADR 0038)
- Date: 2026-12-10

## Context
Since ADR 0038 the FIT has carried a 5 MB zstd squashfs holding tailscaled. U-Boot read and sha256-checked it on every boot, although nothing needs Tailscale before the network is up. Once PureOrange boots unattended (ADR 0042), that U-Boot time sits on the real power-on path.

## Decision
- **Where the image lives.** `build.sh` ships `ts.sqfs` next to `po.itb`, and slots install it as `/boot/po/<slot>.ts`. Its sha256 is in the slot's `.ok` and in the release `SHA256SUMS`.
- **What stays in the FIT.** The FIT's tailscale layer keeps only `/bin/ts` and `/lib/ts.sha256`.
- **Which slot.** `po.cmd` passes `po.slot=${slot}`.
- **Mount sequence in `/bin/ts`**, after DHCP and NTP:
  1. Mount the SD partition through a read-only loop device (`ro,noload,nodev,nosuid,noexec`). A `ro` mount of the writable partition would still let ext4 clean up orphan inodes on the stock root.
  2. Attach the slot's image to a read-only loop device.
  3. Hash the loop device itself, so nothing can swap the file between the check and the mount. The hash must equal the one in the FIT.
  4. Mount the squashfs.

  A mismatch logs `PO-TS image sha256 mismatch` and leaves Tailscale off. The rest of the system is unaffected.
- **Releases.** CI publishes `ts.sqfs`, and `tools/po pull` downloads and verifies it.

## Consequences
- **FIT size:** 10 MB → 4.96 MB.
- **Unattended boots** (`tools/po auto 5`, 5/5):

  | | Before | After |
  |---|---|---|
  | First BootROM byte → kernel | 4.18 s | **3.77 s** |
  | First BootROM byte → SSH command | 5.46 s | **5.10 s** median (5.22 s max) |

- **No cost after kernel start:** `tools/po soak 10` gives kernel start → SSH command 1.23 s median (v0.18.0: 1.22 s), 10/10. The 1.33 s in the `auto` run was spread between runs; `/bin/ts` starts only after DHCP and NTP. `dmesg` shows the stock root mounted `ro without journal` and no orphan cleanup.
- **Tailscale timing:** `PO-TS ip=` at 5.9 s uptime.
- **Compatibility:** releases before this one have no `ts.sqfs`. `pull` fetches it only when the signed `SHA256SUMS` lists it, and `install_slot` treats it as optional, so pulling an older tag still installs a working slot.
