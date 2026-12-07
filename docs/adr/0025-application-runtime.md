# 0025. Application runtime: a pinned Debian riscv64 userland as an image (plan)

- Status: proposed
- Date: 2026-12-08

## Context
- **Target applications:** Tailscale, Transmission, Claude Code, Codex CLI and Hermes Agent, all on 2 GB of RAM.
- **What each one needs on riscv64** (state on 2026-12-08):

| App | riscv64 build | Runtime needed |
|---|---|---|
| Tailscale | Our Go build (ADR 0022) | None |
| Transmission | Debian package `transmission-daemon` | glibc, libevent, curl, OpenSSL |
| Claude Code | No native binary: the installer reports "Unsupported architecture", and the issue requesting riscv64 is still open. The npm package needs a native optional dependency that does not exist for riscv64 | Node.js plus the JS package. The workable route is open |
| Codex CLI | No official build. Upstream Rust (`codex-rs`) builds with cargo, but V8 must be built from source for riscv64 (one unofficial report: about 31 min) | A static Rust binary is the goal |
| Hermes Agent | Pure Python, 3.11 to 3.14, uv-based installer | CPython plus wheels; some deps may lack riscv64 wheels |

- **These runtimes are too large for the initramfs.** Node.js, CPython and their packages run to hundreds of MB. The base image should stay a few MB.

## Proposal
- **Base stays as is:** a FIT with kernel, busybox and recovery. It does not grow per application.
- **One read-only application image.** It is a Debian riscv64 userland pinned to the same snapshot as the Containerfile (`SNAPSHOT=`), built as erofs in the container and checked by sha256, like the FIT parts.
  - It is stored on `/mnt/pureorange` (NVMe, owner's OK). Each application gets its own writable state directory there.
  - Contents: Node.js and the Claude Code npm package; CPython 3.13 and Hermes in a venv; `transmission-daemon`; Codex once a riscv64 build exists.
- **Started per application** in its own mount and PID namespace, with cgroup v2 memory limits so one OOM does not take down Wi-Fi recovery. Tailscale stays in the base layer.
- **Kernel additions to measure:** BLOCK, NVMe, ext4 (read-only mount of the shared disk first), EROFS, OVERLAY_FS, namespaces (MNT/PID/NET/UTS/IPC/USER) and cgroups (MEMCG, CPU). Each one gets a reason in `rv2.config`.

## Measured (build only, not booted)
- The full set (BLOCK, PCI + PCI_MSI + PCI_X1_HOST, NVMe, ext4, EROFS, OVERLAY_FS, the namespaces, SYSVIPC, CGROUPS + MEMCG + PIDS, SHMEM/TMPFS) grows the zstd kernel from 2 270 706 to 2 791 633 bytes (+521 KB, +23 %).
- The vendor `PCIE_KY` cannot be enabled: it depends on `PCI_MSI_IRQ_DOMAIN`, which no longer exists in 6.6. `PCI_X1_HOST` works.
- **Option worth measuring:** ship these as a second kernel config (an "apps" FIT). The recovery-only base would then keep the small kernel.

## Prerequisites
- **Resident mode** (supersedes ADR 0008's "always back to stock"). It requires remote management over the tailnet to work, which needs `TS_AUTHKEY`, and a reboot path that cannot hang (ADR 0024, verified on hardware).
- **A safe NVMe mount rule** (rule 3 in AGENTS). The shared filesystem is mounted read-only unless the journal is clean, and only `/mnt/pureorange` is ever written.

## Gate
- Each application starts and does its basic job on the board, and the measured idle RAM is recorded.
- **Order: Transmission, then Hermes, then Claude Code.** Transmission comes first because it is the cheapest. Codex follows after a riscv64 build exists.

## Sources
- [Claude Code riscv64 request](https://claudeissues.com/issue/59813-add-native-binary-support-for-linux-riscv64), [Claude Code on RISC-V via npm](https://junsun.net/wordpress/tag/claude/)
- [Codex install docs](https://raw.githubusercontent.com/openai/codex/HEAD/docs/install.md), [Codex RISC-V cross-compile report](https://gitcode.csdn.net/6a14774b10ee7a33f2750ea3.html)
- [Hermes Agent installation](https://hermes-agent.nousresearch.com/docs/getting-started/installation)
