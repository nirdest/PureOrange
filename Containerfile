# Pinned build environment: base image by digest, packages from a fixed
# snapshot.debian.org date. Same image on a laptop and in CI. See ADR 0004.
# multi-arch index of debian:trixie-20261123-slim: same pin on arm64 laptops and amd64 CI
FROM docker.io/library/debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0
ARG SNAPSHOT=20261201T000000Z
RUN rm -f /etc/apt/sources.list.d/* \
 && echo "deb [check-valid-until=no] http://snapshot.debian.org/archive/debian/${SNAPSHOT} trixie main non-free-firmware" > /etc/apt/sources.list \
 && echo "deb-src [check-valid-until=no] http://snapshot.debian.org/archive/debian/${SNAPSHOT} trixie main" >> /etc/apt/sources.list \
 && dpkg --add-architecture riscv64 \
 && apt-get update \
 && apt-get install -y --no-install-recommends zstd \
      gcc libc6-dev libssl-dev make bc bison flex git ca-certificates gcc-riscv64-linux-gnu libc6-dev-riscv64-cross pkgconf dpkg-dev xz-utils bzip2 u-boot-tools device-tree-compiler age openssl curl \
 && cd /tmp && apt-get download busybox-static:riscv64 libnl-3-dev:riscv64 libnl-genl-3-dev:riscv64 \
 && for d in libnl-*.deb; do dpkg-deb -x $d /opt/rv; done \
 && dpkg-deb -x busybox-static_*_riscv64.deb /opt/rv \
 && FW=https://raw.githubusercontent.com/orangepi-xunlong/firmware/db5e86200ae592c467c4cfa50ec0c66cbc40b158 \
 && mkdir -p /opt/rv/brcm && cd /opt/rv/brcm \
 && curl -fsSLo brcmfmac43456-sdio.bin $FW/brcm/brcmfmac43456-sdio.bin \
 && curl -fsSLo brcmfmac43456-sdio.txt $FW/nvram_ap6256.txt-orangepirv2 \
 && printf '%s  %s\n' 7978727a783db09f44de2e87b3348adf0fa0b1c6f85ee093545f94f0e57f180f brcmfmac43456-sdio.bin \
      79f296e0da04fe4a038b735a4ff53e83539340e9a99e878407114c52bf81bda9 brcmfmac43456-sdio.txt | sha256sum -c \
 && mkdir -p /opt/src && cd /opt/src && apt-get source --download-only wpa dropbear \
 && rm -rf /var/lib/apt/lists/* /tmp/*
