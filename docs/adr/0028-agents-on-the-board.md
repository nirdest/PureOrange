# 0028. Claude Code and Hermes Agent on the board (experiment)

- Status: accepted as an experiment (both run on the RV2, 2026-12-08)
- Date: 2026-12-08

## Context
- **The goal:** run Claude Code, Codex CLI and Hermes Agent on the Orange Pi RV2 (2 GB RAM). ADR 0025 proposed a pinned Debian riscv64 runtime on storage. ADR 0027 gave the board the storage: the 1 GiB SD apps region.
- **Claude Code:** npm releases after 2.1.112 ship only x64 and arm64 native binaries. 2.1.112 (found by bisecting the registry) is the last release with `cli.js`, which needs Node ≥ 18.
- **Hermes Agent:** needs Python 3.14 (Debian trixie has 3.13). python-build-standalone 20261201 ships CPython 3.14.10 for riscv64. Most dependencies have riscv64 or pure-Python wheels. Eight do not: cffi, cryptography, firecrawl-anydoc, httptools, pillow, pillow-heif, psutil, resvg-py.

## Decision
- **One chroot tree, `/apps/rt` (ADR 0029; first tried as `/apps/claude`):**
  - `apps/rt.sh` (container): the apt closure of `nodejs:riscv64` and `ripgrep:riscv64` from the image's `SNAPSHOT`, plus Claude Code 2.1.112 checked against its npm SRI hash. 140 MB.
  - `apps/hermes.sh` (host, uv): CPython 3.14.10, Hermes at a pinned commit, the wheel closure. psutil and httptools are cross-built in the container (`apps/pycross.sh`: a build-platform Python reading the riscv64 sysconfig). 187 MB.
- **Installed over SSH during a PureOrange session.** `uart.py` writes the board's address to `PO_IPFILE`; the host streams a tar into `/apps`. Busybox gains `tar`, `chroot` and `mount -o bind`/`noatime` (`FEATURE_MOUNT_FLAGS`), +4.6 KB initrd.
- **Run:** `chroot /apps/claude` with `/proc` and a `/dev` bind mount.
  - Node needs `--use-bundled-ca`: the tree has no CA store.
  - The kernel needs `FILE_LOCKING` (+7.5 KB zstd). Without it Hermes logs "no file locks here" and its gateway exits with "Gateway runtime already owns profile".

## Measured on the board (2026-12-08)
- **`claude --version`:** 5.3 s.
- **`claude -p` with a dummy key:** TLS to api.anthropic.com works and the CLI reports "Invalid API key". 14.7 s, peak RSS 212 MB.
- **`hermes --help`:** 26 s cold.
- **`hermes -z … --provider openrouter` with a dummy key:** reaches OpenRouter and reports HTTP 401. Peak RSS 345 MB (CLI plus gateway).
- **A real answer needs the owner's keys,** through `tools/po secrets-set`: `CLAUDE_CODE_OAUTH_TOKEN` or `ANTHROPIC_API_KEY`, and a Hermes provider key.

## Measured on the board, all four together (2026-12-08, `tests/apps.sh b`)
- **Startup:** `claude --version` 5.4 s, `hermes --version` 12.1 s, `codex --version` 0.1 s.
- **Request path with dummy keys:**
  - Claude Code: "Invalid API key"
  - Hermes via OpenRouter: 401
  - Codex: "401 Unauthorized: Incorrect API key"
  - Transmission RPC: 409
- **Codex peak RSS:** 121 MB.
- **Apps region:** 576 MB of 1 GiB used.

## Limits and next
- **Not yet reproducible bytes:** the trees are built from pinned inputs but not checked by sha256 in CI. Hermes is staged on the host with uv.
- **Claude Code is pinned to 2.1.112.** Newer versions need a riscv64 build of their native binary, or the JS extracted from it.
- **Hermes without cffi, cryptography and pillow:** documents, images and some providers are not available.
- **Codex CLI:** the `codex` binary does not depend on V8 (only `code-mode-host` does). A riscv64 cross-build is next.
