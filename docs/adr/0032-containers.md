# 0032. The board runs containers: rootless podman + crun + pasta

- Status: accepted (2026-12-09). Supersedes 0028 and 0029 (native agent and Transmission trees); amends 0030 (the sandbox now hosts podman) and 0026 (Transmission).
- Date: 2026-12-09

## Context
- **The owner's decision (2026-12-09):** Claude Code, Codex, Hermes and Transmission will run in containers they manage themselves. The board must run containers, as efficiently as possible, and should be able to run images of other architectures.
- **The hand-built trees cost a lot to keep:** one per app (Node + npm tarball, a cross-built Python with patched wheels, a 219 MB Codex built from source) and a reproducibility fight for each.
- **The options:**
  - Docker: dockerd + containerd resident, tens of MB of RAM before a single container.
  - Podman: no daemon; a container costs conmon (about 0.2 MB of code), the OCI runtime is gone after start.
  - crun versus runc: crun is C (0.5 MB), runc is Go (10 MB) and slower to start.
  - Networking: netavark/CNI needs veth, a bridge and nftables in the kernel. pasta (passt, 0.3 MB) runs in userspace with no new kernel subsystem.

## Decision
- **Rootless podman 5.4 + crun + conmon + pasta**, Debian riscv64 at the image's snapshot. `apps/podman.sh` builds the tree (`out/apps/rt.tar`). It unpacks into `/apps/rt` on the SD apps region (ADR 0027), and CI rebuilds it to the same bytes (`apps/SHA256SUMS`).
- **Rootless, as uid 1000.** Container ids map to 100000-165535, so even `--privileged` or `--device` cannot hand a container the SD card, SPI-NOR or the NVMe. Rootful podman would make that depend on every flag being right.
- **`/bin/app` prepares the host once per boot**, keeping ADR 0030's private `/dev`. It adds:
  - `/dev/net/tun` (pasta) and `/dev/shm` (podman's lock table);
  - a `/run` tmpfs with `XDG_RUNTIME_DIR`;
  - cgroup v2 with `memory pids cpu` delegated to `/po`, owned by uid 1000 (there is no systemd);
  - bind mounts that make only `newuidmap` and `newgidmap` setuid (`/apps` stays `nosuid`).
- **The command runs where `/` is the tree.** It gets a private mount namespace, the tree is moved onto `/`, then chroot. The kernel refuses user namespaces to a process chrooted below its namespace's root, and `pivot_root` refuses the initramfs.
- **Network:** pasta's sockets belong to uid 1000 in the board's namespace, so ADR 0031's uid policy routing covers every container unchanged: the internet is reachable; the LAN, tailnet and link-local are not.
- **Foreign architectures:** `BINFMT_MISC` plus the static `qemu-x86_64` and `qemu-aarch64` from Debian, registered with the F flag, so images need no copy of qemu. `podman run --arch amd64|arm64` just works.
- **Kernel (P7 block in `kernel/rv2.config`):**
  - `NAMESPACES USER_NS PID_NS NET_NS IPC_NS UTS_NS`;
  - `CGROUPS MEMCG CGROUP_PIDS CGROUP_SCHED FAIR_GROUP_SCHED CFS_BANDWIDTH`;
  - `OVERLAY_FS`, `POSIX_MQUEUE`, `SECCOMP_FILTER`, `BINFMT_MISC`, `PROC_SYSCTL`.
  - No veth, bridge or netfilter.
- **Busybox gains `unshare`.**
- **Removed:**
  - `apps/rt.sh`, `hermes.sh`, `pycross.sh`, `codex.sh`;
  - `tests/mock-llm.js`;
  - the provider-key path (`/etc/apps.env`): keys now belong to the containers.

## Measured on the board (2026-12-09, `tests/containers.sh a`, `spike4`)
- **Kernel:** `Image` 5.42 → 5.74 MB (+320 KB), `Image.zst` +143 KB.
- **Tree:** 221 MB unpacked (podman 42 MB, its helpers 54 MB, qemu 29 MB); 26 % of the 1 GiB region with alpine pulled.
- **RAM:** about 28 MB used at idle with podman installed; podman adds nothing while no container runs. A running `sleep` container adds about 4.5 MB (conmon + pasta).
- **Speed:**
  - `podman run --rm alpine true` takes 0.70 s, or 0.76 s with pasta networking.
  - `--arch` adds 2.6 s: podman resolves the image's platform again.
  - Pulling alpine takes 5.5 s.
- **Emulation:** a shell loop of 100,000 iterations takes 4.5 s natively, 18 s on amd64 and 26 s on arm64 (qemu-user).
- **Checks passed:**
  - rootless, cgroup v2, seccomp, overlay;
  - `--privileged` sees 0 block devices;
  - HTTPS to the internet works;
  - the board's own sshd on its LAN address is unreachable from a container.

### Transmission (2026-12-09)
- **Setup.** Run as `app podman run alpine:3.22` with `transmission-daemon` 4.0.6 (native riscv64 package). The test torrent is Debian 13.8 riscv64 netinst; the download was stopped at 23 % and deleted.
- **Result over 90 s:**
  - 140 MB downloaded, peak 6.4 MB/s over Wi-Fi;
  - 16 peers connected, 14 sending;
  - daemon RSS 21 MB;
  - 25 s of CPU time, about a quarter of one of the eight cores;
  - SoC at 53 °C.
- **Network.** Outbound peer and DHT traffic go through pasta; the LAN stays blocked. Incoming peer connections are not forwarded, which is acceptable for a leecher.

## Consequences
- **Images go on the SD apps region (1 GiB).** Large agent images (Node or Python bases, hundreds of MB) will fill it. Growing it means recreating the immutable `apps.img` (ADR 0027).
- **Emulated images are 4-6x slower.** Prefer riscv64 images. Agents written in Node or Python mostly have one.
- **ADR 0031's LAN block now applies to every container.** A container that must reach the LAN needs a `throw` route in table 100.
- **No container survives a reboot by itself.** There is no init system to restart them; a supervisor is future work.
