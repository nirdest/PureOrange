# 0011. Observability: a Prometheus text endpoint from busybox httpd + one CGI script

- Status: accepted
- Date: 2026-12-06

## Context
- M6 asks for observability without a heavy agent on a 2 GB, heatsink-less board.
- busybox (already in the image) has `httpd`; node_exporter would add a ~20 MB Go binary.

## Decision
- `/init` starts `httpd -p 9100 -h /www`. `GET /cgi-bin/metrics` runs `rootfs/metrics`, a sh+awk script that prints raw counters from `/proc` and `/sys` (CPU, IRQ, context switches, memory, load, thermal zones, cpufreq, per-interface bytes, Wi-Fi signal) under node_exporter metric names.
- Raw counters only: the scraper computes rates, the board keeps no state.
- Logs stay on the board (`dmesg` over SSH). A remote syslog target is added when a collector exists.

## Consequences
- Cost: ~1 KB of script; httpd sleeps in `accept()`, so idle wakeups are unchanged.
- The endpoint is unauthenticated on the LAN. It exposes no secrets, only health numbers.
- `tools/po try` scrapes it over Wi-Fi and stores the result in the UART log.

## Evidence
- Trial boot of slot b: 17 series scraped over Wi-Fi at 7.7 s uptime; promoted.
