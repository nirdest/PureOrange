# 0044. Own kernel, unikernel or Linux-compatible ABI: evaluated, Linux stays for now

- Status: accepted (records the evidence behind the owner's 2026-12-09 choice: userspace in Rust, Linux kernel stays)
- Date: 2026-12-10

## What PureOrange needs from a kernel (measured, v0.20.0)
- **Our Rust userspace** (init, sshd, dhcpc, wifi, recovery AP/BLE; 2991 lines) makes 36 distinct syscalls (`sys!` numbers in `userspace/src`).
  - A Linux-compatible ABI for it alone is small: file I/O, fork/exec/wait, poll, signalfd, sockets, mount, reboot.
- **The rest of the product needs far more than that:**
  - **Tailscale** (Go runtime): tun, netlink routes and rules, about 60+ syscalls, and futex threading.
  - **Containers** (ADR 0030-0032): user, mount, pid and net namespaces, cgroups, overlayfs, seccomp and nftables.
  - **Hardware:**
    - Wi-Fi: brcmfmac over SDIO, with firmware and clm_blob;
    - Bluetooth: `hci_bcm` on a UART;
    - the SpacemiT K1 clock, pinctrl, PMIC (spm8821), WDT and DVFS drivers.
- **Today's Linux:** `vmlinux` has 5.27 MB of text, and `Image` is 7.4 MB (3.76 MB LZ4). 567 options are `=y`. Idle RAM is 26 MB in use, 51 MB with Tailscale.

## Options
1. **Own kernel / Rust unikernel** (e.g. Hermit, which runs riscv64 under QEMU).
   - No such project has drivers for this SoC, or an SDIO Wi-Fi driver for any SoC.
   - Porting brcmfmac (about 60k lines of C plus its firmware protocol), the SDIO host, the K1 clocks and the PMIC is the whole job. Every bug there costs a power-cycle.
   - It also loses Tailscale and containers unless the Linux ABI is reimplemented, namespaces included.
2. **Linux-compatible ABI on our own kernel.**
   - It only pays off if the drivers exist: the same blocker as option 1.
   - Even the userspace-only subset leaves the network path without a driver.
3. **Shrink Linux further** (current path): drop subsystems, initcalls and drivers by measurement (ADRs 0036-0041), with patches upstream where they are fixes.

## Decision
Option 3.

Options 1 and 2 stay research ideas until one of these exists:
- a Rust SDIO and brcmfmac driver that we could run and measure first as a Linux module (Rust-for-Linux), or
- an owner decision to drop Wi-Fi, Tailscale or containers from the product.

## Consequences
- The orders-of-magnitude gains are in userspace and RAM, where they are already 10x against stock (26 MB vs 510 MB). The kernel itself shrinks only incrementally.
- **Next measurable kernel step:**
  - `CONFIG_*` bisection for text size;
  - `initcall_debug` times, to find what still runs before `/init` (0.37 s).
