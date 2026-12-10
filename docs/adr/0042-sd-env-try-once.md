# 0042. U-Boot boots PureOrange unattended through a try-once flag; bootdelay 0

- Status: accepted (implements option 2 of ADR 0037, plus option 1 with a stop window kept)
- Date: 2026-12-10

## Context
On 2026-12-10 the owner allowed any experiment that cannot brick the board. The stock OS on the SD card and the NVMe files no longer have to be kept. Bricking risks stay off-limits: SPI-NOR, OTP/eFuse, and anything that would remove the UART stop or the way back to a bootable system.

The U-Boot environment that is actually loaded is a 16 KiB blob on the SD card at 0x60000 (ADR 0037), not in the NOR. Until now PureOrange booted only when the bench typed commands at the U-Boot prompt. A real power-on went through a 3 s countdown and then into stock.

## Decision
- **`board/sd-env.txt`** holds our keys. `tools/po sd-env apply` merges them into the live env, rewrites the CRC, writes only the 16 KiB region and reads it back. `restore` writes the backup taken before the first change.
- **`bootcmd = run po_once; <vendor bootcmd>`.**
  - `po_once` reads SD sector 0x8000 (16 MiB, inside the zero gap between the vendor blobs at 1-2.2 MiB and partition 1 at 30 MiB).
  - If the sector starts with `POT1`, it zeroes it with `mmc write` before anything else, then sources the active slot's script with `po.auto` in the kernel arguments.
  - So a PureOrange that fails, hangs into the watchdog, or reboots without re-arming lands in stock on the next boot. A one-sector raw write cannot tear the way `saveenv` or `ext4write` on a journaled ext4 can.
- **Arming:** `printf POT1 | dd of=/dev/mmcblk0 bs=512 seek=32768`, from stock or from PureOrange.
- **`bootdelay=0`.** The bench sends the stop key from the SPL banner on, so U-Boot's single check finds it. Bench stops worked with both 1 and 0.
- **Order of testing.** The flag logic was first typed and run at the prompt, without any saving. The persistent write came after it worked.
  - U-Boot's console line limit (~256 chars) is why `po_once` is split into four short variables.
  - Found on the way: at a `> ` continuation prompt a bare `reset` is just more text. `uart.py` now sends Ctrl-C first.
- **`tools/po auto N`:** N unattended boots, armed each time, timed from the first BootROM byte, then back to stock.

## Consequences
First BootROM byte → verified SSH command, unattended (`tools/po auto`):

| U-Boot env | BootROM → kernel | BootROM → SSH |
|---|---|---|
| `bootdelay=1` | 5.19 s | 6.46 s median |
| **`bootdelay=0`** | **4.21 s** | **5.47 s median**, 5.56 s max (5/5, then 2/2) |

- The original chain had a 3 s countdown and no unattended PureOrange boot at all.
- What remains before the kernel is vendor U-Boot code in the NOR:
  - SPL's failed SD probe, 0.7 s;
  - PCIe link-down wait, 1.1 s;
  - HDMI probing, 0.3 s;
  - FIT load and verify, 1.0 s;
  - teardown, 0.2 s.

  Only our own U-Boot (option 4 of ADR 0037) removes those.
- PureOrange is not the default yet: it boots unattended only when armed. Making it the default means PureOrange re-arms on every healthy `po.auto` boot, and `init` skips its 90 s return-to-stock on such boots. That, and moving `deploy`/`pull` off stock, is the next step.
- **Recovery is unchanged in kind:**
  - an unarmed reset boots stock;
  - UART still stops U-Boot;
  - `tools/po sd-env restore` puts the vendor env back.

## Addendum: PureOrange as the default
- **`init` on a `po.auto` boot.** There is no 90 s return to stock unless `po.reboot=` is given.
  - Once sshd runs and a default route exists, `init` writes `POT1` back to sector 0x8000 itself, with `pwrite` and `fsync`, and logs `PO-AUTO armed`.
  - Bench boots typed at U-Boot carry no `po.auto` and never touch the flag.
- **Bench.** `uart.reboot_any()` reboots from whichever OS runs, and clears the flag first, or sets it for `auto`.
  - `tools/po` commands that write from stock leave PureOrange first (`need_stock`). `tools/po stock` does only that.
- **Tested:**
  - `tools/po auto 3`: the harness armed only the first boot, and each next one came from PureOrange's own `PO-AUTO armed`. BootROM → SSH 5.38 / 5.46 / 5.47 s, then the final cleared reboot landed in stock.
  - **Death before health:** `reboot -f` typed right after `PO-READY` on an unattended boot. There was no `PO-AUTO armed`, no second `PO once`, and the next boot was stock.
  - `recovery-ap` and `recovery-ble` pass with the new stop handling.
- **Trade-off.** A build that hangs *after* arming cycles PureOrange → watchdog → PureOrange. It is reachable between cycles, and the UART stop still works. Stock stays on the card as the recovery OS.
