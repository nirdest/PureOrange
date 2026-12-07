# 0018. Onboard Wi-Fi (AP6256) through brcmfmac; the USB dongle leaves the boot path

- Status: accepted. It supersedes the Wi-Fi part of 0007 (MT7601U).
- Date: 2026-12-07

## Context
- **The recovery access point (P5) needs AP mode.** The MT7601U dongles do station and monitor only. The onboard AP6256 (BCM43456 on SDIO, `sdhci1`) can run AP and station at the same time (`#{AP} <= 2, #{managed} <= 4, #channels <= 2`).
- **The vendor DTS wires the chip for bcmdhd.** It describes it for the out-of-tree `bcmdhd` with a private power sequencer. The vendor SDHCI driver also skips the SDIO scan and expects bcmdhd to trigger it.

## Decision
- **Kernel patches:**
  - **0004** describes the chip the upstream way: `mmc-pwrseq-simple` on WL_REG_ON (GPIO 67) and a `brcm,bcm4329-fmac` child.
  - **0005** keeps the SD-card and eMMC hosts off, so PureOrange never touches the stock card.
  - **0006** scans an SDIO host that has a pwrseq.
  - **0007** runs the bus at SDR50.
- **Firmware:** the `brcmfmac43456-sdio.bin` firmware and the RV2 NVRAM come from `orangepi-xunlong/firmware` at a pinned commit, checked by sha256 in the Containerfile. They are byte-identical to stock. There is no clm_blob: the firmware's built-in channel table is enough here.
- **brcmfmac is FullMAC,** so MT7601U, `mac80211` and minstrel go, and so does the dongle's firmware. USB host stays.

## Measurements (all on the board)
- **SDR104 was unreliable.** It is the stock speed, at 187.5 MHz, but our tuning found fragmented pass windows, and 2 of 10 boots hit SDIO timeouts (-110) right after firmware load, leaving the board without Wi-Fi. At SDR50 there were 40/40 boots with zero SDIO errors.
- **Boot timing (soak 20):**
  - wlan0 is up at 1.69 s, against 2.99 s with the dongle;
  - IP median 7.21 s, against 7.4 s;
  - PO-READY is 1.15 s, against 0.96 s, because the SDIO tuning runs before `/init`.
- **Idle (60 s after a 120 s settle):**

  | | Dongle | Onboard |
  |---|---|---|
  | IRQ/s | 189 | **29** |
  | ctxt/s | 325 | **17** |
  | Temperature avg / max | 42.2 / 43.0 °C | **40.75 / 41.0 °C** |
  | RAM | 35.5 MB | 35.9 MB |

- **Size:** `Image` 4.91 → 4.38 MB, even with MMC and brcmfmac added. The initrd grows by 0.54 MB of firmware.

## Open
- **Slow association, occasionally.** Two of 20 boots took 14.7 and 20.6 s to get an IP: association was slow, with no SDIO errors. wpa_supplicant still uses WEXT, which the kernel warns about. Moving to nl80211 is needed for AP mode anyway (P5).
- **PO-READY:** probing SDHCI asynchronously would give back the 0.2 s.
