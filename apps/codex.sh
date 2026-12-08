#!/bin/sh
# Codex CLI for riscv64 (ADR 0028): openai/codex at a pinned commit, cross-built in a Rust
# container. The codex binary does not link V8 (only code-mode-host does). Out: out/apps/codex
set -eu
cd "$(dirname "$0")/.."
REV=44bad110a3b971f06f9e133e81f6cd6af0986770   # openai/codex, 2026-12-08
mkdir -p out/apps
podman run --rm -v "$PWD/out/apps:/out" -v po-cargo:/usr/local/cargo/registry -v po-codex:/w \
	docker.io/library/rust:1-trixie sh -euc "
dpkg --add-architecture riscv64 && apt-get update -qq
apt-get install -y -qq --no-install-recommends gcc-riscv64-linux-gnu g++-riscv64-linux-gnu \
	libc6-dev-riscv64-cross libssl-dev:riscv64 cmake clang >/dev/null
[ -d /w/codex ] || git clone -q https://github.com/openai/codex /w/codex
cd /w/codex && git fetch -q origin $REV && git checkout -q $REV && cd codex-rs
rustup target add riscv64gc-unknown-linux-gnu >/dev/null 2>&1
export CARGO_TARGET_RISCV64GC_UNKNOWN_LINUX_GNU_LINKER=riscv64-linux-gnu-gcc \
	CC_riscv64gc_unknown_linux_gnu=riscv64-linux-gnu-gcc CXX_riscv64gc_unknown_linux_gnu=riscv64-linux-gnu-g++ \
	AR_riscv64gc_unknown_linux_gnu=riscv64-linux-gnu-ar \
	PKG_CONFIG_ALLOW_CROSS=1 PKG_CONFIG_PATH=/usr/lib/riscv64-linux-gnu/pkgconfig \
	OPENSSL_DIR=/usr OPENSSL_LIB_DIR=/usr/lib/riscv64-linux-gnu OPENSSL_INCLUDE_DIR=/usr/include
CARGO_PROFILE_RELEASE_DEBUG=false CARGO_INCREMENTAL=0 cargo build -q --release --locked -p codex-cli --bin codex --target riscv64gc-unknown-linux-gnu
riscv64-linux-gnu-strip -o /out/codex target/riscv64gc-unknown-linux-gnu/release/codex
"
ls -l out/apps/codex
