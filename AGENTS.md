# AGENTS.md — rules for humans and agents working on PureOrange

## Hard safety rules (never break these)
1. **Never write to SPI-NOR** (`/dev/mtd*`), OTP or eFuses. Never run `saveenv` in U-Boot. The vendor FSBL, OpenSBI and U-Boot in the NOR stay as shipped. The SD-card U-Boot env at 0x60000 changes only through `tools/po sd-env` (CRC, read-back, backup; ADR 0042).
2. **Never brick the board.** Since 2026-12-10 the owner treats the stock OS on the SD card and the NVMe files as expendable, so experiments may change them (ADR 0042). What must survive every experiment is a way back: the UART stop in U-Boot, and an unarmed reset that boots a working system. PureOrange artifacts live in `/boot/po/` (A/B FIT slots with per-slot scripts, ADR 0008, 0012); they boot one-shot over UART (`tools/po boot`) or unattended through the try-once flag (`tools/po auto`).
3. **Do not touch user data:** `/mnt` (NVMe) holds other projects. PureOrange may use only `/mnt/pureorange/` (owner's OK, 2026-12-07). The stock Ubuntu, SSH (Tailscale), the UART bridge and the recovery path must keep working after every experiment.
4. **No secrets or access details in git.** That covers IPs, hostnames, passwords, Wi-Fi credentials and keys. Put them in `local.env` (gitignored); future secrets go through SOPS/age (ROADMAP M5).
5. **Ask the user before every reboot or power-affecting action** unless they have pre-approved a batch. Warm reboots hang about 1 in 4 times on the stock stack, and only a human can power-cycle the board.
6. **Never run a second heavy job on the board.** It has no heatsink and reaches 95 °C under `make -j8`. Build on the host, in the container.

## Method
Observe → Hypothesis → Experiment → Measure → Compare → Accept/Rollback → Commit.
- Record the baseline first, then change one thing. Append the numbers to `results/measurements.jsonl` and keep the raw logs in `results/uart/`.
- Every kernel symbol in `kernel/rv2.config` needs a reason, either a comment or an ADR. `build.sh` fails if Kconfig drops one.
- Write an ADR in `docs/adr/` (template: 0001) for each significant decision. Supersede old ADRs; do not edit them.
- Docs and commit messages are in English. Use imperative mood and conventional prefixes (`kernel:`, `rootfs:`, `tools:`, `docs:`).

## Kernel changes = patches
The kernel tree is never copied into this repo (ADR 0005). Each change is one patch in `kernel/patches/`, applied in order to the pinned commit on every build.
```sh
tools/po shell                         # pristine tree + current patches after the last build
# edit, then:
git add -A && git commit -m "subsystem: what and why"
git format-patch -1 --zero-commit --no-signature -o /src/kernel/patches/
```
Name patches `NNNN-...`, one logical change each, with the reason and the measurement in the commit message. Upstream-worthy fixes should be sent upstream.

## Commands
```sh
tools/po image     # (re)build the pinned build container
tools/po build     # vendor kernel + stable fixes (ADR 0017), initrd, dtb -> out/po.itb (+ parts), prints sha256
tools/po shell     # bash in the build container, cwd = kernel tree (/work/linux)
tools/po deploy    # out/po.itb -> inactive slot /boot/po/{a,b}.itb (local build, no release)
tools/po secrets-set KEY  # value on stdin: re-encrypt secrets/device.env.age in the container
tools/po secrets   # decrypt secrets/device.env.age in the container, stream it to /boot/po/secrets.cpio (never on the host disk)
tools/po release vX  # sign this build's sums, tag; CI publishes if its amd64 build matches
tools/po pull vX   # the board downloads release vX (>= v0.4.1, signed for that tag), verifies it, writes the inactive slot
tools/po try       # trial-boot the inactive slot; promote it after READY + NET + SSH login
tools/po boot X    # one-shot boot of the active slot, probes, back to stock; log in results/uart/
tools/po soak N    # N consecutive PureOrange boots (never through stock), then stock
tools/po auto N    # N unattended boots via the SD try-once flag, timed from the first BootROM byte (ADR 0042)
tools/po sd-env show|apply|restore  # the SD U-Boot env: board/sd-env.txt merged in, CRC, read-back
tools/po stock     # leave PureOrange for stock (try-once flag cleared)
tools/po apps-setup [MiB]  # once per board: the SD apps region (ADR 0027), an immutable file on stock
tests/recovery-ap.sh [slot]  # hardware test of the recovery AP; run it for every userspace change
tests/containers.sh [slot] # container host gate (ADR 0032): rootless podman, native + amd64/arm64 images, no block devices, LAN blocked; INSTALL=1 unpacks out/apps/rt.tar into /apps/rt first
tests/recovery-ble.sh [slot] # same over Bluetooth LE from the Mac (PYTHON = venv with bleak, cryptography)
tests/recovery-ap-phone.sh [slot] # recovery AP with a real client: the phone (PO_PHONE, USB networking) must fail with a wrong passphrase and join with the recovery one
tests/ssh-interop.sh   # host + CI: the Rust sshd (riscv64, qemu-user) against real OpenSSH: exec, stdin, pty, keepalive, refusals
tests/dhcp-renew.sh    # host + CI: dhcpc renews a 60 s lease from dhcpd over veth, and drops the address once the server is gone
```
Reproducibility check: wipe `/work/build`, `/work/rv` and `/work/usrc` in the `po-work` volume, rebuild, and check that `out/SHA256SUMS` is unchanged.
Images are device-neutral. Secrets exist in plaintext only inside the container and in `/boot/po/secrets.cpio` (ADR 0009). Keys stay in `~/.config/pureorange/` (age identity, release signing key).

## Board facts that cost time to learn
- Safety never depends on what is typed over UART: a late stop key once turned `setenv` into `ssetenv` (m7-ssetenv). `uart.py` sends Ctrl-C first; recovery settings (WDT open timeout, panic reboot) are in the kernel.
- U-Boot stop string is `s` (`AUTOBOOT_STOP_STR`). The env U-Boot actually loads is on the SD card at 0x60000, 16 KiB, one copy; ours has `bootdelay=0` and the try-once hook (ADR 0042), so the bench sends the stop key from the SPL banner on. U-Boot's console line limit is ~256 characters, and at a `> ` continuation prompt only Ctrl-C helps. The NOR env (`mtd3`, bootdelay 0) is not read. The SD card also carries a bootinfo and an FSBL copy before partition 1 (ADR 0037). Read-only backups are in `~/.config/pureorange/bootloader-backup/`. `reboot uboot` from Linux also lands in the U-Boot shell (vendor `ky_reboot`).
- Try-once flag (ADR 0042): `POT1` at SD sector 0x8000. U-Boot clears it and boots the active slot with `po.auto`; a healthy `po.auto` boot re-arms it (`PO-AUTO armed`) and never returns to stock by itself. Every bench tool clears it first (`uart.reboot_any`, `tools/po need_stock`), so the bench always ends in stock. Arm by hand from stock: `printf POT1 | sudo dd of=/dev/mmcblk0 bs=512 seek=32768 && sync`.
- The Tailscale squashfs is `/boot/po/<slot>.ts` beside the FIT (ADR 0043); `/bin/ts` mounts the stock root through a read-only loop device (loop2; the apps region is loop0, the image loop1).
- The SD card is `mmc 0:1`. `boot_targets` tries `usb0` first.
- U-Boot arms two 60 s watchdogs (PMIC and `watchdog@d4080000`) "with servicing"; they do not reset a hung PureOrange kernel.
- Our recovery nets (M2d): the SoC WDT runs from driver probe (patch 0002). The kernel pings it until `/init` starts `busybox watchdog` (15 s), or for at most 30 s (`WATCHDOG_OPEN_TIMEOUT`, built in, so it holds whatever command line arrives). After that, `/init` reboots on `po.reboot`; it freezes the feeder first, so a wedged `reboot -f` still ends in a WDT reset. Only a hang before the WDT driver probes (~0.6 s) still needs a human.
- Unused clocks are gated thanks to patch 0003, which keeps the CPU, CCI, DDR and secure clocks out of `clk_disable_unused`. Without the patch the kernel gates unclaimed CPU and DDR clocks and hangs reading `ssp2_sec_clk`, so `clk_ignore_unused` would be required (m7-clkdbg).
- Never read debugfs `clk/clk_summary`: it wedges a CPU (m7-clksum).
- Reset goes through the PMIC (spm8821 on I2C, `MFD_KY_PMIC`). OpenSBI 1.3 has no SRST.
- The UART driver is `SERIAL_PXA_KY_X1` (`ky,pxa-uart`) and pinctrl is `pinconf-single-aib` (`PINCTRL_SINGLE`).
- Network: one GbE port (eth0) is cabled as a fallback (ADR 0035); Wi-Fi stays the primary route. The uplink is the onboard AP6256 (brcmfmac, SDIO at SDR50: SDR104 times out, ADR 0018). After 60 s without an address `/bin/wifi` opens the WPA2 recovery AP `PureOrange` with a web page for new credentials (ADR 0019). macOS redacts scanned SSIDs, so check the AP from the board side (`carrier`, `ps`).
- Bluetooth (ADR 0023): the AP6256 BT sits on uart2 and is driven by upstream `hci_bcm` (patch 0008). The stock public address is bonded on the owner's devices, so PureOrange advertises from a random static address. An LE ATT socket must then bind `BDADDR_LE_RANDOM`, or it never accepts a connection.
- Apps region (ADR 0027): `/boot/po/apps.img` is `chattr +i`, and PureOrange writes its blocks through a bounded loop device on `mmcblk0`. Never remove, move or defragment it, and never shrink the stock root, while `apps.cpio` maps it.
- Containers run only through `/bin/app podman ...` (ADR 0030, 0032): rootless as uid 1000, from `/apps/rt` with its own `/dev` (no block devices) and no route to the LAN or tailnet (ADR 0031). Never bind the board's `/dev` into the tree and never run podman as root: `--privileged` would then reach the SD card.
- UART input: a long `PO_FINAL` line sent in one burst lost its middle; `uart.py` paces sends in 32-byte chunks, and even paced lines can lose a byte (an unclosed quote, then nothing runs). So once SSH works, `uart.py` hands `PO_FINAL` over SSH, detached, with output on the console; UART is only the fallback. Set `PO_WAIT` when a `PO_FINAL` runs longer than 120 s.
- The console shows only warnings and PO-* markers (`loglevel=5`, ADR 0036): kernel info lines are in `dmesg`. Use `PO_ARGS=loglevel=7` to see them over UART. The end-to-end SSH probe targets the address in `~/.cache/pureorange/ip` (Wi-Fi, set by hand); a stale address there once sent an hour of analysis after the wrong interface.
- The board's busybox has `head`, `hexdump` and `printf`, but no `od`, `md5sum` or `dd conv=`.
- initramfs lists: a `dir` line must come before any file under it. The kernel creates no parent directories, so the file silently goes missing.
- Prior research (Russian): `../orangepi-rv2/` (reports, `experiments/LOG.md`, `HANDOFF.md`).
