# 0015. Independent review: secrets never on the host, tag-bound signatures, stricter gate

- Status: accepted. It supersedes parts of 0009 (bundle format, delivery), 0010 (signature namespace) and 0013 (release floor).
- Date: 2026-12-07

## Findings and decisions
1. **Secrets touched the host disk.** `secrets.sh` wrote `out/secrets.cpio` into the host-mounted repo, and a failed `scp` left it there.
   - The cpio now streams from the container to the board.
   - It is written as `secrets.cpio.new` and renamed only if `cpio -it` lists its files.
2. **`secrets-set` could wipe the bundle.** `age -d … | grep … || true` hid a failed decrypt, so the bundle was re-encrypted with only the new key in it. Multi-line values also left stray lines that were then *sourced as shell*.
   - Decryption now fails loudly.
   - Every value is stored base64 (`KEY=<b64>`) and parsed with `sed`, never sourced.
   - The new bundle replaces the old one only once it is fully encrypted.
   - `SSH_HOST_KEY_B64` is renamed `SSH_HOST_KEY`.
3. **Wi-Fi quoting.** `ssid="…"` and `psk="…"` broke on quotes and newlines.
   - The SSID is now written as hex.
   - The PSK is derived in the container (PBKDF2-SHA1, 4096 iterations, IEEE 802.11i test vector checked) and written as 64 hex digits.
   - The passphrase itself no longer reaches the board.
4. **Signatures were not bound to the tag.** A substituted release could serve an older signed build under a new tag.
   - Releases are now signed in namespace `pureorange-<tag>`, and `allowed_signers` accepts `pureorange-v*`.
   - CI and `pull` verify against the requested tag.
   - Releases before v0.4.1 no longer verify, which replaces the `setenv bootargs` heuristic of 0013.
5. **Health gate.**
   - `PO-NET` and `PO-READY` are searched from kernel start. Before, a `PO-NET` printed during probes or `measure` was skipped, which is why measure runs showed `net: None`.
   - The gate now also requires stock to come back.
   - A missed U-Boot prompt sends `reset` instead of leaving U-Boot at a prompt that it keeps fed.
6. **Measurement.**
   - `measure` divides by the elapsed `/proc/uptime`, not the nominal seconds.
   - It counts IRQ columns from the `/proc/interrupts` header (online CPUs), reports the hottest zone as `temp_max`, and drops the dead deep-idle fields (ADR 0006).
   - `metrics` uses node_exporter's labels: `cpu` and `mode` on `node_cpu_seconds_total`, `cpu` on `node_cpu_scaling_frequency_hertz`, and fractional °C.
7. **Stale userspace cache.** The cache key covered only the source list. It is now a hash of the sources, `userspace.sh` itself and the compiler version.
   - The dead host `dropbearkey` build is removed. To rotate the host key, generate one with dropbear from the same sources.

## Trust boundaries (unchanged, now stated)
- **The signature** protects the path from the maintainer's laptop to the board against a compromise of GitHub or CI. CI cannot sign.
- **On the board,** U-Boot checks the FIT sha256 (integrity) and the script image CRC. That is not authenticity: root on stock Ubuntu, or physical access to the SD card, can replace anything under `/boot/po`.
- **Real verified boot** would need keys in U-Boot, which lives in SPI-NOR, and SPI-NOR is out of bounds.
