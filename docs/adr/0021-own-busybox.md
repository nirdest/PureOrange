# 0021. Build busybox ourselves, with only the applets in use

- Status: accepted
- Date: 2026-12-08

## Context
- **Debian's `busybox-static` is the largest file in the initrd:** about 300 applets, 1.61 MB (948 KB as zstd).
- **Target 3** is a base image of at most 3 MB.

## Decision
- **Source:** busybox 1.37.0 from the pinned Debian snapshot (`apt-get source`). `rootfs/userspace.sh` builds it.
- **Config:**
  - `allnoconfig` plus a list of the applets the board and the bench use: `rootfs/*`, `tools/uart.py` probes, and `PO_FINAL` commands. A few are added for UART debugging.
  - Busybox's `allnoconfig` ignores `KCONFIG_ALLCONFIG`, so the build runs two `oldconfig` passes instead.
  - The build fails if Kconfig drops a listed symbol.
- **Reproducibility:** `SOURCE_DATE_EPOCH` pins the version banner. A rebuild from scratch gives the same bytes.
- **Upstream bug:** in 1.37, with CGI on, `httpd` cuts `index.html` off a directory URL and restores it only when `FEATURE_HTTPD_BASIC_AUTH` is on, so `/` returned 404. `BASIC_AUTH` is enabled for that reason only.
- **Section GC:** `wpa_supplicant` and dropbear are built with `-ffunction-sections -fdata-sections -Wl,--gc-sections`. This saves about 35 KB compressed.

## What broke on the way, and the check that now catches it
- **`sleep 0.5`** needs `FEATURE_FANCY_SLEEP` and `FLOAT_DURATION`. Without them the Wi-Fi supervisor raced past its wait for `wlan0`, and `try` failed, as it should.
- **`$((…))`** needs `FEATURE_SH_MATH`. Without it the supervisor loop died at its first iteration, so the recovery AP would never open. Soak cannot see this; `measure` did.
- **`tests/recovery-ap.sh [slot]`** now boots a slot, drops the station, and expects all of the following:
  - `PO-AP`;
  - a POST through httpd and the CGI, then `PO-WIFI new network`;
  - `PO-MEASURE`;
  - no shell errors.

  Run it for every userspace change.

## Measured
| | Before | After |
|---|---|---|
| busybox | 1.61 MB | 1.06 MB (606 KB zstd) |
| initrd.zst | 1.97 MB | 1.56 MB |
| FIT | 4.11 MB | **3.70 MB** |
| Idle RAM (A/B in one session) | 36.7 MB | 35.3–35.5 MB |

- `tests/recovery-ap.sh` passes. Soak 10/10, IP median 7.22 s.
- **Unexplained:** idle timer IRQs read 43–45/s against 35/s for v0.7.1 in the same session. The kernel is identical, and per-process voluntary wakeups over 30 s are the same in both builds. This is open, not attributed.
