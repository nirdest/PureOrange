# Philosophy

PureOrange draws on UNIX, KISS, YAGNI, suckless, NixOS, GitOps, minimal TCB, energy-proportional computing and SRE. Each idea is listed with what it means here in practice.

| Principle | In practice |
|---|---|
| **Add, don't remove** | Start from `allnoconfig` and an empty initramfs. A feature enters only after a measurement or a hard requirement justifies it. Do not trim a vendor defconfig down. |
| **Git is the only source of truth** | Kernel revision, config fragment, rootfs list, build container and boot commands are all in this repo. The board holds no state that cannot be rebuilt from Git, apart from declared persistent data. |
| **Reproducible and deterministic** | Inputs are pinned by hash: kernel by commit, base image by digest, packages by `snapshot.debian.org` date. Build time, user and host are fixed. Two clean builds must give the same sha256. |
| **Immutable by design** | The system image is read-only and replaced as a whole. Mutable state is explicit and small. Rollback means booting the previous image. |
| **Secure by default** | Small TCB: no modules, no unused drivers, no listening services except the ones declared. Secrets never enter Git in plaintext. |
| **Every dependency has a price** | Before adding a dependency, record why it is needed and what it costs: bytes, RAM, boot ms, wakeups/s. Prefer upstream and existing tools to new code. |
| **Measure, don't guess** | No change is accepted without a baseline and a result. Regressions are recorded alongside wins. |
| **Observable and reversible** | Every critical action leaves a log, such as the UART timestamps and `results/`. Every change has a documented way back. |
| **Energy proportional** | Idle should cost close to nothing: deep idle states, schedutil, no busy polling, no needless wakeups. Heavy processing runs off the device. |
| **Simplicity over architecture** | A concept is adopted only when it pays for itself on this hardware. Examples: A/B partitions, Nix, OTA frameworks. |
