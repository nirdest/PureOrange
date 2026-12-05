# 0007. Static userspace from pinned Debian sources; device secrets outside git

- Status: accepted
- Date: 2026-12-05

## Context
SSH over Wi-Fi (M3) needs two programs busybox lacks: a WPA2 supplicant and an SSH server. The image also has to carry per-device secrets: the Wi-Fi PSK and the SSH host key.

## Decision
- **Build from source.** `wpa_supplicant` and `dropbear` are built statically against glibc by `rootfs/userspace.sh`. The sources are Debian's, fetched by `apt-get source` from the same snapshot that pins the container, so `.dsc` hashes verify them.
  - `wpa_supplicant` uses the WEXT driver and internal crypto. That needs neither libnl nor OpenSSL and costs the kernel only `CFG80211_WEXT`.
  - `dropbear` is server-only, key-only (no password auth), without zlib or utmp.
- **Static glibc is safe here.** `getpwnam` in a static glibc binary works with a bare `/etc/passwd`, because glibc ≥ 2.34 has nss_files built in. This was checked on the board in an empty chroot.
- **Secrets stay out of git.**
  - The Wi-Fi SSID and PSK come from `local.env`.
  - The SSH host key and `authorized_keys` live in `secrets/`. The host key is generated once; `authorized_keys` is copied from the user's public key by default.
  - Both directories are gitignored. The build bakes them into the initramfs. The board stores `/boot/po` as root-only (mode 600).
  - `secrets/known_hosts` pins the host key for the laptop.

## Consequences
- The binaries cost about 1.9 MB: about 0.9 MB each, mostly static glibc. musl would roughly halve that, but it would need a cross toolchain the snapshot does not ship. Revisit with the size work.
- `out/Image` now contains secrets. Never publish it. Signed public releases (M5) need the secrets split out of the image, for example a separate encrypted blob via SOPS/age.
- WEXT is deprecated upstream, but it is enough for an MT7601U on WPA2. Switch to nl80211 when libnl or a smaller supplicant is worth its cost.
