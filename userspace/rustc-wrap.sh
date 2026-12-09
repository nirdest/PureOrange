#!/bin/sh
# RUSTC_WRAPPER (ADR 0033): cargo hashes the build host's triple into every crate's
# -C metadata, which seeds symbol names, and so LTO's function order and inlining: the same
# sources gave different riscv64 code on arm64 and amd64 hosts. Pin metadata to a
# host-independent value (crate names already differ; one version of each crate is locked).
r=$1; shift
p=
for a; do
	shift
	[ "$p" = -C ] && case $a in metadata=*) a=metadata=pureorange ;; esac
	set -- "$@" "$a"; p=$a
done
exec "$r" "$@"
