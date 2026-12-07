# Pinned build environment: base image by digest, packages from a fixed
# snapshot.debian.org date. Same image on a laptop and in CI. See ADR 0004.
# multi-arch index of debian:trixie-20261123-slim: same pin on arm64 laptops and amd64 CI
FROM docker.io/library/debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0
ARG SNAPSHOT=20261201T000000Z
COPY rootfs/transmission.pkgs /tmp/tr.pkgs
RUN rm -f /etc/apt/sources.list.d/* \
 && echo "deb [check-valid-until=no] http://snapshot.debian.org/archive/debian/${SNAPSHOT} trixie main non-free-firmware" > /etc/apt/sources.list \
 && echo "deb-src [check-valid-until=no] http://snapshot.debian.org/archive/debian/${SNAPSHOT} trixie main" >> /etc/apt/sources.list \
 && dpkg --add-architecture riscv64 \
 && apt-get update \
 && apt-get install -y --no-install-recommends zstd \
      gcc libc6-dev libssl-dev make bc bison flex git ca-certificates gcc-riscv64-linux-gnu libc6-dev-riscv64-cross pkgconf dpkg-dev xz-utils bzip2 u-boot-tools device-tree-compiler age openssl curl \
 && cd /tmp && apt-get download libnl-3-dev:riscv64 libnl-genl-3-dev:riscv64 \
 && for d in libnl-*.deb; do dpkg-deb -x $d /opt/rv; done \
 # Transmission layer (ADR 0026): Debian's riscv64 daemon and the packages of its libraries,
 # unpacked only (no maintainer scripts), versions pinned by SNAPSHOT
 && mkdir -p /tmp/tr && cd /tmp/tr && apt-get download $(sed 's/$/:riscv64/' /tmp/tr.pkgs) \
 && for d in *.deb; do dpkg-deb -x $d /opt/tr; done && cd /tmp && rm -rf /tmp/tr \
 && FW=https://raw.githubusercontent.com/orangepi-xunlong/firmware/db5e86200ae592c467c4cfa50ec0c66cbc40b158 \
 && mkdir -p /opt/rv/brcm && cd /opt/rv/brcm \
 && curl -fsSLo brcmfmac43456-sdio.bin $FW/brcm/brcmfmac43456-sdio.bin \
 && curl -fsSLo brcmfmac43456-sdio.txt $FW/nvram_ap6256.txt-orangepirv2 \
 && curl -fsSLo BCM4345C5.hcd $FW/BCM4345C5.hcd \
 && printf '%s  %s\n' 7978727a783db09f44de2e87b3348adf0fa0b1c6f85ee093545f94f0e57f180f brcmfmac43456-sdio.bin \
      79f296e0da04fe4a038b735a4ff53e83539340e9a99e878407114c52bf81bda9 brcmfmac43456-sdio.txt \
      e7afc52ca4c87cc38d4afe4a9923a3a87d82b973bda1edaa950dce5c6073f211 BCM4345C5.hcd | sha256sum -c \
 && mkdir -p /opt/src && cd /opt/src && apt-get source --download-only wpa dropbear busybox \
 && rm -rf /var/lib/apt/lists/* /tmp/*
# Tailscale (P3 first layer): Go toolchain and the source with its modules, pinned by sha256,
# tag commit and go.sum; only the modules the build needs (go list -deps; all of go.mod is
# ~1.5 GB). Built offline in rootfs/userspace.sh; Go cross builds are byte-stable
# across host architectures (-trimpath, same toolchain version).
RUN A=$(dpkg --print-architecture) \
 && case $A in amd64) S=7226736c2339719cda28fbf3a54d71aa63bcefe376e98cef00034268dab24840;; \
      arm64) S=3392582988a273a87ab5043ee1b2c9c17a2c3c00580bf9326c47a2e0aaaeac92;; *) exit 1;; esac \
 && curl -fsSLo /tmp/go.tgz https://go.dev/dl/go1.27.4.linux-$A.tar.gz \
 && echo "$S  /tmp/go.tgz" | sha256sum -c && tar -xzf /tmp/go.tgz -C /opt && rm /tmp/go.tgz \
 && git clone -q --depth 1 -b v1.106.4 https://github.com/tailscale/tailscale /opt/ts \
 && test "$(git -C /opt/ts rev-parse HEAD)" = 495fc46e0376ace00c2c941cafd9d43a7be01e73 \
 && cd /opt/ts && export PATH=/opt/go/bin:$PATH GOMODCACHE=/opt/gomod GOTOOLCHAIN=local GOFLAGS=-mod=mod \
 && go list -deps ./cmd/mkversion ./cmd/featuretags >/dev/null \
 && T=$(go run ./cmd/featuretags --extra-small | tr , '\n' | grep -vx ts_omit_bakedroots | paste -sd,),ts_include_cli \
 && GOOS=linux GOARCH=riscv64 CGO_ENABLED=0 go list -deps -tags "$T" ./cmd/tailscaled >/dev/null \
 && rm -rf /root/.cache
