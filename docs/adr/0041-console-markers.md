# 0041. Boot-step markers stay on the console; optional Wi-Fi firmware loads quietly

- Status: accepted
- Date: 2026-12-10

## Context
Each PO-* line written to `/dev/kmsg` at warning level is printed synchronously to the 115200 baud console. That costs the writer about 3 ms, and about eight such lines sit between `wlan0` appearing and the address. The idea was to print the diagnostic ones (`PO-WPA`, `PO-DHCP`, `PO-WLAN`, `PO-APPS`, `PO-SSH`) at notice level, so they go to dmesg only.

## Measured
All runs are 5- or 10-boot soaks on the same build and at the same hour:

| Variant | Address, median |
|---|---|
| Notice level | 1.00 s |
| Notice level + `cpufreq.default_governor=performance` | 1.00 s |
| Notice level + `cpuidle.off=1` | 1.00 s |
| Notice level + `loglevel=6` (markers printed again) | 0.93 s |
| v0.18.0 control | 0.91 s |
| Markers back on the console | 0.88 s |

The step that grows is `wlan0` → `wpasta` start, which is mostly `ip link set wlan0 up`:
- 62-77 ms with the markers printed;
- 104-132 ms without them;
- 76-91 ms without them and with Bluetooth off.

On a running board the same command takes 6-9 ms. So at boot it waits on chip state, and a few ms of console output before it shortens the wait. The mechanism is not known.

## Decision
- **Keep the markers at warning level, on the console.**
- **Patch 0016:** brcmfmac requests optional firmware (the CLM blob) with `firmware_request_nowarn()`. This drops a 115-character warning from the firmware-load path. With the markers on the console, soak 10 gives an address at 0.88 s median.

## Open
Why `ip link set wlan0 up` right after the firmware is up costs 60-130 ms. A bounded experiment is to delay the first link-up by a fixed amount and look for a minimum. Instrumenting `brcmf_netdev_open` is the other way.
