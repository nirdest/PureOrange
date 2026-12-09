ARG BASE=localhost/pureorange-build
FROM $BASE
# tests/ssh-interop.sh: run /bin/po (riscv64) as sshd under qemu-user against real OpenSSH
RUN apt-get update -qq && apt-get install -y -qq --no-install-recommends qemu-user openssh-client python3-minimal >/dev/null && rm -rf /var/lib/apt/lists/*
