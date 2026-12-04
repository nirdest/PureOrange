# Comparative research: how other systems solve what PureOrange needs

Date: 2026-12-05. Confidence markers:
- **[v]**: verified on the board or in source.
- **[s]**: from a search result or summary, page not fully read.
- **[k]**: background knowledge, to verify before relying on it.

Board-specific research (mainline status, OpenWrt/Armbian/Fedora ports, power and thermal) is in `../orangepi-rv2/research_notes/` and its report. It is not repeated here.

## What we need to decide
1. How the image is defined and built (reproducibility).
2. How the root is made immutable and where state lives.
3. How updates and rollback work.
4. How the device is managed (SSH vs API, GitOps pull).
5. What it costs on 2 GB RAM / riscv64.

## Systems

| System | Definition / build | Immutability | Update / rollback | Mgmt | Fit for RV2 now | What we take |
|---|---|---|---|---|---|---|
| **NixOS** | Nix expressions; the derivation hash pins everything [k] | `/nix/store` read-only; generations [k] | switch generation; bootloader lists generations [k] | SSH, `nixos-rebuild`, deploy-rs [k] | No RV2 port, no riscv64 binary cache; cross-building would need a Linux builder [v: research notes] | Content-addressed inputs; atomic generation switch; declarative everything |
| **not-os** | NixOS module system emits kernel + initrd + squashfs (about 47 MB) [s] | whole root is read-only squashfs [s] | replace the image; iPXE / signed boot [s] | runit [s] | Concept fits; repo quiet since 2024 [s] | "OS = kernel + initrd + one read-only image" generated from a config |
| **Buildroot** | Kconfig defconfig; builds its own toolchain; `BR2_REPRODUCIBLE` [k] | typically a read-only rootfs image [k] | none built in (pair with RAUC/SWUpdate) [k] | none | No SpacemiT K1 defconfig found [s]; vendor has gitee `spacemit-buildroot` [s] | Defconfig-as-source-of-truth; `allnoconfig`-style minimalism; reproducible-build knobs |
| **Yocto** | layers + recipes; sstate; strong reproducibility tooling [k] | read-only rootfs feature [k] | via RAUC/Mender/SWUpdate [k] | none | `meta-spacemit` vendor layer exists [s]; heavy (hours of builds, 50+ GB disk) [k] | Not worth its weight for one board yet |
| **OpenWrt** | buildroot-derived, package feeds [k] | squashfs ro + jffs2/ubifs/f2fs overlay [k] | sysupgrade; no A/B by default [k] | ubus/uci/LuCI | K1 target PR #23231, tested on RV2 2 GB, kernel 6.18 [v: research notes] | ro squashfs + small overlay as the state model; procd's tiny footprint |
| **Talos** | single image, config is a YAML machine config [k] | fully immutable, no shell, no SSH [k] | A/B with automatic rollback [k] | gRPC API only (talosctl) [k] | Built for Kubernetes nodes; no riscv64 support [k]; RAM too large for 2 GB idle targets | API-driven management, no interactive shell in production, A/B + health-gated commit |
| **Alpenglow** | musl + dinit + Linux 7.0, "Oil" package manager [s] | diskless mode (RAM root) besides rootfs mode [s] | n/a | n/a | Very young; claims boot to login in 0.6 s [s] | Proof that sub-second userspace boot is reachable; dinit as a candidate init if busybox init proves too small |
| **Infix** (kernelkit) | Buildroot-based, YANG/NETCONF config [s] | ro squashfs, A/B [k] | RAUC [k] | NETCONF/RESTCONF | BPI-F3 (same K1) merged on mainline U-Boot + OpenSBI 1.8.1 + 6.18 [v: research notes] | Closest real-world reference for a K1 appliance OS with A/B |

## Decisions this research supports (see ADRs)
- **Build.** Use a pinned container now (ADR 0004). Nix and Yocto cost too much on this host and arch for today's scope. Buildroot has no K1 board support we can reuse, and its own toolchain build is redundant next to Debian's cross-gcc. Borrowed practices: Buildroot's defconfig-as-truth and `BR2_REPRODUCIBLE` env, and Nix's pin-by-hash.
- **Rootfs.** For now, keep the whole userspace in the built-in initramfs, the not-os / Alpenglow-diskless model. It is the smallest TCB and immutable by construction because RAM is rebuilt every boot. Add an erofs/squashfs root only when the userspace outgrows sensible initramfs size, which can be measured as boot ms per MB loaded.
- **Updates.** Use A/B with a health-gated commit, as Talos, Infix and RAUC do. The RV2-specific problem is storing the slot and counter without `saveenv`; that is an open item for M4.
- **Management.** Start with SSH (dropbear, keys only) for development. Move towards Talos-style pull-only GitOps, with no interactive login in production.

## Open questions
- Does the vendor U-Boot honour the `ky_reboot` flag register (`0x55f` → stay in the shell)? If it does, that register could carry a slot or try-boot bit across a reset without writing to storage.
- Mainline 7.2 kernel on vendor OpenSBI 1.3 + U-Boot 2022.10: does it boot at all? Mainline DT is needed, and SRST is missing.
