# 0004. Build in a pinned OCI container; defer Nix

- Status: accepted
- Date: 2026-12-05

## Context
- Builds must be reproducible and run both on the developer's machine and in CI.
- The developer machine is macOS on arm64, with about 8 GB of free disk and no Nix. A kernel tree does not build on case-insensitive APFS.
- Building on the board takes hours and reaches 95 °C without a heatsink.
- Nix gives the strongest reproducibility, but there is no binary cache for riscv64 and no Linux builder on this Mac. Its cost is real; its benefit over a pinned container for a kernel plus a busybox initramfs is not yet demonstrated.

## Decision
- The `Containerfile` pins the base image `debian:trixie-slim@sha256:65d15c…` and pulls packages from `snapshot.debian.org/archive/debian/20261201T000000Z` (gcc-riscv64-linux-gnu 14.2, busybox-static 1.37.0-6+b9; apt verifies their signatures).
- The kernel is pinned by git commit.
- `KBUILD_BUILD_TIMESTAMP`, `KBUILD_BUILD_USER`, `KBUILD_BUILD_HOST` and `KBUILD_BUILD_VERSION` are fixed. The build path is fixed at `/work`.
- Runs under `podman` locally and Docker/podman in CI.

## Consequences
- One recipe works everywhere.
- Cross-host bit-identity (arm64 laptop vs x86_64 CI) still has to be measured (M5).
- Revisit Nix when the package set grows beyond what a few pinned debs and source builds can handle.

## Evidence
- Two clean builds (2026-12-05, podman on M1) produced identical sha256 for `Image`, `rv2.dtb` and `config`.
