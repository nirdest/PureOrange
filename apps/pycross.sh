set -e
mkdir -p /x/host /x/rv && tar -xzf /s/pyarm.tgz -C /x/host && tar -xzf /s/py.tgz -C /x/rv
H=/x/host/python/bin/python3; RV=/x/rv/python
$H -m pip install -q setuptools==84.2.1 wheel   # pinned: the version lands in WHEEL
for p in "$@"; do $H -m pip download -q --no-deps --no-binary "${p%%==*}" -d /x/src "$p"; done
SC=$(ls $RV/lib/python3.14/_sysconfigdata__linux_riscv64-linux-gnu.py)
# crossenv trick: the build python reads the target's sysconfig
mkdir -p /x/sc && cp $SC /x/sc/
sed -i "s|'/install|'$RV|g" /x/sc/$(basename $SC)
export _PYTHON_SYSCONFIGDATA_NAME=_sysconfigdata__linux_riscv64-linux-gnu PYTHONPATH=/x/sc _PYTHON_HOST_PLATFORM=linux-riscv64
export CC="riscv64-linux-gnu-gcc" LDSHARED="riscv64-linux-gnu-gcc -shared" CFLAGS="-I$RV/include/python3.14" AR=riscv64-linux-gnu-ar
for s in /x/src/*; do $H -m pip wheel -q --no-deps --no-build-isolation -w /s/xw/out $s || echo "FAILED $s"; done
ls /s/xw/out
