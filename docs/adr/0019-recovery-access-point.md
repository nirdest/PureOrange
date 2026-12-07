# 0019. Recovery access point with a web page (P5, first step)

- Status: accepted
- Date: 2026-12-07

## Context
- **Owner's choice (2026-12-07):** if the board loses Wi-Fi, it opens its own access point. The owner enters a new SSID and password on a web page.
- **The radio can do it:** the AP6256 runs AP mode (ADR 0018).
- **WEXT cannot:** wpa_supplicant was built with WEXT, which has no AP mode.

## Decision
- **wpa_supplicant uses nl80211 and AP mode.** It is linked statically against libnl from Debian (`libnl-3-dev`, `libnl-genl-3-dev`, riscv64), and `CFG80211_WEXT` goes.
- **`/bin/wifi` (sh) is the supervisor.** It runs the station. After 60 s without an IPv4 address it switches the single interface to an AP:
  - SSID `PureOrange`, WPA2-PSK/CCMP, channel 6, 192.168.4.1/24;
  - busybox `udhcpd` hands out addresses;
  - busybox `httpd` serves `/www-ap`, bound to 192.168.4.1 only and running as nobody.
- **In AP mode it retries the known network every 5 minutes.**
- **The CGI runs unprivileged** and only writes `/run/wifi/req` (hex SSID, passphrase). Root re-validates the request: SSID 1–32 bytes; passphrase 8–63 printable ASCII or 64 hex. Then it writes `/run/wifi.conf` and returns to station mode. If that fails, the AP reopens after 60 s.
- **The AP PSK is a secret.** `RECOVERY_PSK` lives in the age bundle. Only the derived 256-bit PSK (`/etc/ap.psk`) reaches the board. The owner's copy is in `~/.config/pureorange/recovery-psk`.
- **`po.ap` (test only)** opens the AP at boot.

## Measured on the board
- **Forced AP (`po.ap`):** `wlan0` carrier 1; wpa_supplicant (AP), udhcpd and httpd running; the page is served.
- **Station killed:** the AP opens after 61 s (`PO-AP` at 67.8 s).
- **Request from the page:** the board is back in station mode with an IP 6 s after the request is picked up.
- **CGI:** a form with `Test+Net` / `abc%2B12345` gives SSID `Test Net` and passphrase `abc+12345`.
- **Soak 10/10** with nl80211: IP median 7.22 s, max 7.28 s. The 14–20 s associations seen with WEXT (ADR 0018) did not recur.

## Limits (next steps)
- **New credentials live in RAM until reboot.** Persisting them needs `/mnt/pureorange` (NVMe, P3). Today every PureOrange boot returns to stock after `po.reboot` anyway.
- **One interface:** AP and station take turns instead of running at the same time, so there is no `iw` and no second netdev. A station scan while the AP is up is P5 work.
- **Not tested from a phone:** joining from a phone has not been checked by hand yet. The Mac running the bench cannot leave its network.
- **dropbear and the metrics endpoint also listen on the AP side.** SSH is key-only, and metrics carry no secrets.
