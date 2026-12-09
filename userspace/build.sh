#!/bin/sh
# Build the userspace binary in the pinned build container (ADR 0033): host tests first, then
# the static riscv64 binary. Rust and the riscv64 core library come from the image's Debian
# snapshot; crates from Cargo.lock (checksummed). Out: $OUT/po (default /work/rv/po).
set -eu
cd "$(dirname "$0")"
export CARGO_HOME=${CARGO_HOME:-/work/cargo} SOURCE_DATE_EPOCH=0
# every build path is remapped: build scripts' OUT_DIR (in the target dir) reaches panic locations
T=${TARGET:-/work/po-target}
export RUSTC_WRAPPER=$PWD/rustc-wrap.sh
rm -rf $T   # always clean: cargo's cache ignores the wrapper and flags it cannot see
cargo test -q --release --locked 2>&1 | grep -E 'test result|panicked|error' || true
cargo test -q --release --locked > /dev/null 2>&1
RUSTFLAGS="-C linker=riscv64-linux-gnu-gcc -C relocation-model=static -C link-arg=-nostartfiles -C link-arg=-nostdlib \
-C link-arg=-static -C link-arg=-Wl,--build-id=none -C link-arg=-Wl,--gc-sections \
--remap-path-prefix=$PWD=. --remap-path-prefix=$CARGO_HOME=/cargo --remap-path-prefix=$T=/target" \
	cargo build -q --release --locked --target riscv64gc-unknown-linux-gnu --target-dir $T
mkdir -p ${OUT:-/work/rv}
cp $T/riscv64gc-unknown-linux-gnu/release/po ${OUT:-/work/rv}/po
ls -l ${OUT:-/work/rv}/po | awk '{print $5, $NF}'; sha256sum ${OUT:-/work/rv}/po
