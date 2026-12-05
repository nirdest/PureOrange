# 0009. Secrets: one age-encrypted bundle in git, delivered beside the image, never inside it

- Status: accepted. It supersedes the secret handling of 0007.
- Date: 2026-12-06

## Context
- M5 builds and publishes images from CI, so a release image must not contain the Wi-Fi PSK or the SSH host key.
- The brief names SOPS/age. `age` is in the pinned Debian snapshot; `sops` is not.

## Decision
- **The public image is device-neutral.** `po.itb` and its initrd carry no per-device data, and CI builds exactly that.
- **The secrets bundle lives in git, encrypted.** `secrets/device.env.age` holds the SSID, PSK, SSH host key and `authorized_keys`. It is encrypted to the recipients in `secrets.recipients`.
  - Today that is one key, the laptop's age identity at `~/.config/pureorange/age.key`. It never enters the repo.
  - Plain `age` is enough for four values. `sops`' per-field encryption would only add a tool from outside the snapshot.
- **Decryption happens in the build container.** `tools/po secrets` decrypts inside the container, so plaintext never touches the host disk. It packs `out/secrets.cpio`, installs it as `/boot/po/secrets.cpio` (root, 600) and deletes the local copy.
  - It is shared by both slots: rotating a secret needs no new image.
- **Delivery at boot.** `po.scr` extracts each FIT part with `imxtract`, which verifies its sha256. It loads `secrets.cpio` right after the initrd and boots the concatenation with `booti`. The kernel unpacks both archives.
- **`board/known_hosts`** pins the device's public host key for the laptop. It is public and committed.

## Consequences
- CI, releases and signatures handle only public bits.
- Lose the age key and the bundle is unreadable. Every value in it can be recreated: the PSK, a new host key plus a new `known_hosts`, and the public key. A second recipient (a backup key) can be added to `secrets.recipients` at any time.
- `secrets.cpio` on the board is protected only by file permissions, like the stock OS's own secrets.

## Evidence
- The public `initrd.cpio` contains neither the PSK nor a private key (`strings` check).
- `tools/po try` promoted a slot that booted with the appended `secrets.cpio`: Wi-Fi joined and the SSH login passed.
- A corrupted slot failed at `imxtract` with `sha256 error`, then reset into stock.
