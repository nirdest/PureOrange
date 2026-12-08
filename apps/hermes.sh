#!/bin/sh
# Hermes Agent tree for the SD apps region (ADR 0028). Runs on the host (uv); the riscv64
# C extensions without PyPI wheels are cross-built in the container by apps/pycross.sh.
# Out: out/apps/hermes.tar, extracted into the same chroot as apps/rt.sh (it has the libc).
set -eu
cd "$(dirname "$0")/.."
REV=29ab346bbb94bda074bfcb0606b00833e3664b0c          # NousResearch/hermes-agent, 2026-12-07
PBS=20261201 PY=3.14.10
W=$PWD/out/apps/hermes-work; rm -rf $W; mkdir -p $W/stage/opt
T=cpython-$PY+$PBS-riscv64-unknown-linux-gnu-install_only_stripped.tar.gz
A=cpython-$PY+$PBS-aarch64-unknown-linux-gnu-install_only_stripped.tar.gz
for f in $T:py.tgz $A:pyarm.tgz; do
	curl -fsSL -o $W/${f#*:} https://github.com/astral-sh/python-build-standalone/releases/download/$PBS/${f%%:*}
done
curl -fsSL https://github.com/astral-sh/python-build-standalone/releases/download/$PBS/SHA256SUMS > $W/SUMS
for f in $T:py.tgz $A:pyarm.tgz; do
	echo "$(grep " ${f%%:*}\$" $W/SUMS | cut -d' ' -f1)  $W/${f#*:}" | shasum -a 256 -c - >/dev/null
done
tar -xzf $W/py.tgz -C $W/stage/opt
git init -q $W/src && git -C $W/src fetch -q --depth 1 https://github.com/NousResearch/hermes-agent $REV && git -C $W/src checkout -q FETCH_HEAD
(cd $W/src && uv pip compile -q --python-platform riscv64-unknown-linux --python-version 3.14 pyproject.toml -o $W/req.txt)   # cwd: its [tool.uv] settings apply
# no riscv64 wheels on PyPI: psutil, httptools are cross-built; the rest (cffi, cryptography,
# pillow, pillow-heif, firecrawl-anydoc, resvg-py) are left out: not on the chat path
NOWHEEL='cffi|cryptography|firecrawl-anydoc|httptools|pillow|pillow-heif|psutil|resvg-py'
grep -vE "^($NOWHEEL)==" $W/req.txt > $W/req-ok.txt
S=$W/stage/opt/hermes-site
uv pip install -q --python-platform riscv64-unknown-linux --python-version 3.14 --only-binary :all: --no-deps --target $S -r $W/req-ok.txt
(cd $W/src && HERMES_NIX_BUILD=1 uv build -q --wheel -o $W/wheel .)   # the build refuses plain installs otherwise
uv pip install -q --python-platform riscv64-unknown-linux --python-version 3.14 --no-deps --target $S $W/wheel/*.whl
mkdir -p $W/xw && cp apps/pycross.sh $W/xw/build.sh
podman run --rm -v "$W:/s" localhost/pureorange-build sh /s/xw/build.sh psutil==7.2.2 httptools==0.8.0 >/dev/null
for w in $W/xw/out/*.whl; do unzip -qo $w -d $S; done
# Hermes knows arm64 and x64 only (riscv64 normalizes to "unknown"), and every terminal command
# asks its package manager for the PATH (pm.store.current_target): name riscv64 in both places. Its store has nothing for it, so
# commands run with the runtime's own bash and PATH. Upstream-worthy.
sed -i.orig 's/    elif machine in ("x86_64", "amd64", "x64"):/    elif machine == "riscv64":\
        arch = "riscv64"\
&/' $S/pm/store.py && grep -q 'arch = "riscv64"' $S/pm/store.py && rm $S/pm/store.py.orig
F=$S/hermes_platform/host/facts.py; sed -i.orig 's/^    "arm64": "arm64", "aarch64": "arm64",$/& "riscv64": "riscv64",/' $F && grep -q '"riscv64": "riscv64"' $F && rm $F.orig
COPYFILE_DISABLE=1 tar -C $W/stage -cf out/apps/hermes.tar opt
ls -l out/apps/hermes.tar
