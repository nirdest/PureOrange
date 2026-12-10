# 0039. Wi-Fi host registers early, Bluetooth probes without the power-off wait, no unaligned-access probe

- Status: accepted
- Date: 2026-12-10

## Context
After ADR 0038, `initcall_debug` on v0.17.1 showed what still stood before Wi-Fi and `/init`:
- **The SDIO host registered at 0.29 s.** `sdhci-of-x1` was a device-level driver, so its probe waited behind crypto self-tests (`jent_mod_init`, 28 ms), USB (`ky_hub` 21 ms, `dwc3` 9 ms), cpufreq (16 ms) and more. The AP6256 power sequence (100 ms), SDIO tuning and the firmware download all followed, so `wlan0` appeared at 0.70 s.
- **`/init` at 0.53 s waited for Bluetooth.** The kernel waits for every async probe before it starts `/init`. The `hci_bcm` serdev probe took 253 ms: `bcm_gpio_set_power()` sleeps 100-120 ms after *every* call, also after powering the chip off, and probe powers it off and then on again.
- **`check_unaligned_access_all_cpus` took 48 ms** before everything else. It measured "fast" on all 8 X60 cores.
- **Bluetooth and Wi-Fi share the AP6256.** With `initcall_blacklist=hci_uart_init` on one boot, the Wi-Fi firmware download took 120 ms instead of 190 ms whenever it overlapped the Bluetooth patch download.

## Decision
- **Patch 0013:** `sdhci-of-x1` registers at `subsys_initcall_sync`, after the MMC core and the PMIC regulators.
- **Patch 0015:** `mmc-pwrseq-simple` registers at `subsys_initcall`. Without it, the SDIO host's first probe returned -EPROBE_DEFER and ran again only at 0.26 s.
- **Patch 0014:** `hci_bcm` holds the chip off for 10 ms instead of 100-120 ms. The full wait stays after power-on.
- **Config:** `NONPORTABLE` and `RISCV_EFFICIENT_UNALIGNED_ACCESS` replace the boot-time probe. The kernel image only ever runs on this SoC.

With the host probing from 0.12 s, the Wi-Fi firmware download (0.37-0.50 s) now ends before the Bluetooth patch download starts (0.50 s). That ordering follows from the timing; nothing enforces it.

## Consequences
- Measured on soak 10, slot a, against v0.17.1 soak 10:

  | | This build | v0.17.1 |
  |---|---|---|
  | `/init` | 0.37 s | 0.52 s |
  | `wlan0` | 0.53-0.60 s | 0.68-0.75 s |
  | Address (boots after a PureOrange reboot) | 0.84-0.97 s | 1.00-1.15 s |
  | Kernel start → verified SSH command, median | **1.24 s** | 1.40 s |

- Gates pass: `tests/recovery-ble.sh` (Bluetooth power timing changed) and `tests/recovery-ap.sh`.
- **Known slow case is unchanged.** The first boot after a stock reboot still misses the hinted CONNECT (ADR 0038).
- `jent_mod_init` (28 ms) still runs, because `BT` selects `CRYPTO_ECDH` and that pulls in the DRBG. It is no longer on the Wi-Fi path.

## Addendum: SSH handshake and the first boot after stock
- **SSH.** On a running board, `ssh root@board true` takes 0.14-0.15 s from the Mac, and Wi-Fi RTT is 4.5 ms. The rest is the client process and 2-3 round trips, so the board's sshd is not where the remaining 0.3 s between address and SSH command goes. sshd now sets `TCP_NODELAY` and sends its banner in one write. That is standard for an interactive server, but it showed no measurable change in the handshake.
- **First boot after stock.** A soak that deauthenticates before each reboot (`PO_REBOOT="killall wpasta; sleep 1; reboot -f"`) still got answers to the hinted CONNECT (0.83-0.86 s to an address, 4/4). In the same run, boot 0, the first after stock, also answered.
  - So the access point forgetting the station is not the cause, and the miss is intermittent.
  - Stock drives the same chip with the vendor `bcmdhd` driver. Its state at handover is the remaining suspect. Normal PureOrange-only operation and cold boots do not go through that handover.
