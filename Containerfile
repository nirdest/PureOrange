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
 && apt-get install -y --no-install-recommends \
      gcc libc6-dev libssl-dev make bc bison flex git ca-certificates gcc-riscv64-linux-gnu libc6-dev-riscv64-cross pkgconf dpkg-dev xz-utils bzip2 u-boot-tools device-tree-compiler age openssl \
 && cd /tmp && apt-get download busybox-static:riscv64 \
 && dpkg-deb -x busybox-static_*_riscv64.deb /opt/rv \
 && apt-get download firmware-mediatek \
 && dpkg-deb --fsys-tarfile firmware-mediatek_*.deb | tar -x -C /opt/rv ./usr/lib/firmware/mediatek/mt7601u.bin \
 && mkdir -p /opt/src && cd /opt/src && apt-get source --download-only wpa dropbear \
 && rm -rf /var/lib/apt/lists/* /tmp/*
