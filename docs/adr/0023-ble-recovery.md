# 0023. Wi-Fi recovery over Bluetooth LE (P5, second path)

- Status: accepted (busybox applet hardware-tested 2026-12-08)
- Date: 2026-12-08

## Context
- **Goal (owner, 2026-12-08):** safe recovery of Wi-Fi over Bluetooth from a phone or a MacBook.
- **The recovery AP (ADR 0019) has a gap:** whoever uses it has to leave their own network. The bench Mac cannot do that, so the AP was never tested from a client.
- **The AP6256 carries a Bluetooth 5.2 controller.** It sits on uart2 (ttyS2). The stock OS attaches it from userspace with `brcm_patchram_plus` and powers it through an out-of-tree `ky,bt-pwrseq`.
- **Improv Wi-Fi sends credentials in cleartext.** Plain GATT without pairing is readable by anyone nearby. LE pairing with Just Works has no MITM protection, and a fixed passkey can be cracked offline.

## Decision
- **Kernel (patch 0008, `rv2.config`).**
  - The controller is a serdev child of `&uart2`, `brcm,bcm4345c5`, with BT_REG_ON on GPIO 63 and a max speed of 1.5 Mbaud. Upstream `hci_bcm` powers it, loads `brcm/BCM4345C5.hcd` and switches baud.
  - Firmware: the same file stock loads, pinned by sha256 in the Containerfile.
  - Config: LE only (`BT_LE`). No BR/EDR profiles, RFCOMM or audio.
  - `CRYPTO_MANAGER_DISABLE_TESTS` drops the crypto self-tests that BT drags in, saving 186 KB of zstd kernel.
- **`blerecover` (C, about 300 lines, `rootfs/blerecover/blerecover.c`), built as an applet of our busybox.** It reuses busybox's libc and stdio. AES-GCM comes from wpa_supplicant's internal crypto (`aes-gcm.c`, `aes-internal*.c`, from the same pinned source). The first version was Go (stdlib + `x/sys/unix`) and passed the same hardware test; the C port replaced it for size.
  - The kernel does the radio work. Advertising goes through the mgmt socket (`HCI_CHANNEL_CONTROL`), so the kernel owns the controller state. GATT is served on the L2CAP ATT fixed channel. There is no bluetoothd, no D-Bus and no BlueZ userspace.
  - The service has two characteristics:
    - `nonce` (read): 16 random bytes, replaced after every write attempt;
    - `request` (write): `iv(12) ‖ AES-256-GCM(K, iv, aad = nonce, len(ssid) ‖ ssid ‖ passphrase)`.
  - The key is `K = PBKDF2-SHA256(RECOVERY_PSK, "PureOrange BLE recovery", 600 000)`. It is derived in the container (`secrets.sh`), so only the key reaches the board, as `/etc/ble.key`. The AP's WPA2 PSK uses a different salt and KDF.
  - The protocol is the authentication. No pairing and no bonding (Bondable off), so nothing is stored. An eavesdropper sees ciphertext. A replay fails because the nonce is single-use. A wrong key is rejected after a 2 s delay, so online guessing gets at most one try per 2 s. Offline guessing from a captured request costs 600 000 PBKDF2 rounds per guess.
  - A valid request is written to `/run/wifi/req`, the same hand-off as the AP's CGI. The supervisor re-validates it as before (ADR 0019).
  - **Address:** LE only, from a fresh random static address on every start. A phone or Mac bonded to the stock OS's public address otherwise tries its stale keys: on macOS that fails with "Peer removed pairing information". It also means the board cannot be tracked across recoveries. RPA privacy would need the kernel's AES cipher (`CRYPTO_AES`), and a static address needs nothing. The ATT socket must be bound to `BDADDR_LE_RANDOM`, because L2CAP matches fixed channels by address type.
- **It runs only while offline.** `/bin/wifi` starts it together with the AP and kills it on the way back to station mode. On SIGTERM it removes the advertisement and powers the controller off. Recovery mode is the only time the radio is on.
- **Clients:**
  - `tools/ble.html`: Web Bluetooth and WebCrypto in one page, for Chrome on macOS and Android, and Bluefy on iOS. It must be opened from https or `http://localhost`.
  - `tests/ble-client.py`: its scripted twin, using bleak.
- **Hardware test:** `tests/recovery-ble.sh [slot]`. It drops the station, the Mac sends new credentials over BLE, and the board must log `PO-BLE request accepted` and then `PO-WIFI new network`. The Mac stays on its own network, so for the first time the recovery path is tested end to end with a real client.
- **Unit test:** `rootfs/blerecover/test.c` runs on every build (in `userspace.sh`) and a full client session through the ATT handler: discovery, nonce read, long write. It also checks that a replay and a wrong key are rejected.

## Measured on the board
- **Firmware load:** hci_bcm loads the firmware at boot in about 1.2 s (`BCM4345C5 Ampak_CL1 UART 37.4 MHz BT 5.2 … build 1141`).
- **Boot time:** PO-READY moved from 1.17 s to 1.29 s, because the serdev probe takes 256 ms (BT_REG_ON settle and patch RAM). `driver_async_probe=hci_uart_bcm,sdhci-ky` did not change it, so it was dropped.
- **Hardware test:** `tests/recovery-ble.sh` passed. Timeline: advertising at 68 s, then connected, request accepted, disconnected; new network at 142.6 s; radio off.
- **Size:**
  - Go version: 1.84 MB stripped, 0.72 MB in zstd; the base initrd grew from 1.62 to 2.33 MB.
  - Standalone static C (glibc): 528 KB, 281 KB in zstd, almost all of it libc and stdio.
  - busybox applet: initrd 1.617 → 1.620 MB in zstd (+3.6 KB), 200× less than Go. Hardware test passed (`results/uart/20261208-114816-recovery-ble.log`): request accepted at 86 s, new network at 88 s, radio off right after. Idle afterwards: 60 IRQ/s.
  - Kernel net change: BT (+~200 KB) minus the crypto self-tests (−186 KB).

## Limits (next steps)
- **Credentials live in RAM only**, as in ADR 0019, until `/mnt/pureorange` storage exists.
- **No phone has been tested yet.** Bluefy (iOS) and Chrome (Android) still need one manual run each.
- **Brute force across reconnects:** the 2 s delay is per attempt, and a client can reconnect. A per-boot failure budget would close this.
