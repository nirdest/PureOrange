#!/bin/sh
# Codex CLI for riscv64 (ADR 0028): openai/codex at a pinned commit, cross-built in a slim
# Debian container. The codex binary does not link V8 (only code-mode-host does).
# Sized for a 20 GB / 6 GB podman VM: minimal rustup profile in a volume, no LTO, no debuginfo,
# 1 job, opt-level s, and 1 for codex-core and codex-tui (rustc on them at -O3/-O2 was OOM-killed). Out: out/apps/codex
set -eu
cd "$(dirname "$0")/.."
REV=44bad110a3b971f06f9e133e81f6cd6af0986770   # openai/codex, 2026-12-08
mkdir -p out/apps
podman run --rm -v "$PWD/out/apps:/out" -v po-rust:/r -v po-codex:/w \
	docker.io/library/debian:trixie-slim sh -euc "
dpkg --add-architecture riscv64 && apt-get update -qq
apt-get install -y -qq --no-install-recommends ca-certificates curl git gcc libc6-dev pkgconf \
	gcc-riscv64-linux-gnu g++-riscv64-linux-gnu libc6-dev-riscv64-cross libssl-dev:riscv64 >/dev/null 2>&1
export RUSTUP_HOME=/r/rustup CARGO_HOME=/r/cargo RUSTUP_TOOLCHAIN=1.99.1 PATH=/r/cargo/bin:\$PATH
[ -x /r/cargo/bin/rustup ] || curl -fsSL https://sh.rustup.rs | sh -s -- -q -y --profile minimal --default-toolchain none --no-modify-path
rustup toolchain install --profile minimal 1.99.1 -t riscv64gc-unknown-linux-gnu >/dev/null
[ -d /w/codex ] || git clone -q https://github.com/openai/codex /w/codex
cd /w/codex && git fetch -q origin $REV && git checkout -q $REV && cd codex-rs
export CARGO_TARGET_RISCV64GC_UNKNOWN_LINUX_GNU_LINKER=riscv64-linux-gnu-gcc \
	CC_riscv64gc_unknown_linux_gnu=riscv64-linux-gnu-gcc CXX_riscv64gc_unknown_linux_gnu=riscv64-linux-gnu-g++ \
	AR_riscv64gc_unknown_linux_gnu=riscv64-linux-gnu-ar \
	PKG_CONFIG_ALLOW_CROSS=1 PKG_CONFIG_PATH=/usr/lib/riscv64-linux-gnu/pkgconfig \
	OPENSSL_LIB_DIR=/usr/lib/riscv64-linux-gnu OPENSSL_INCLUDE_DIR=/usr/include \
	CARGO_PROFILE_RELEASE_DEBUG=false CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_OPT_LEVEL=s CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=1
cargo build --release --locked --config 'profile.release.package.codex-core.opt-level=1' --config 'profile.release.package.codex-tui.opt-level=1' -p codex-cli --bin codex --target riscv64gc-unknown-linux-gnu
riscv64-linux-gnu-strip -o /out/codex target/riscv64gc-unknown-linux-gnu/release/codex
"
ls -l out/apps/codex
