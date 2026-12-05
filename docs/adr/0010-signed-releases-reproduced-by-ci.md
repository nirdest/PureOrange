# 0010. Releases: signed by the maintainer, published only if CI reproduces the bytes

- Status: accepted
- Date: 2026-12-06

## Context
- M5 asks for CI/CD, signing and GitOps delivery. The repo is public; the board pulls over Wi-Fi.
- CI signing keys are a secret to guard, and a compromised CI could sign anything it built.

## Decision
- **The maintainer signs; CI only checks.** `tools/po release vX` builds on the laptop, signs `SHA256SUMS` with `ssh-keygen -Y sign` (namespace `pureorange`, key `~/.config/pureorange/release_ed25519`, outside the repo), commits `release/SHA256SUMS{,.sig}` and pushes a tag.
- **CI** (`.github/workflows/build.yml`) rebuilds on amd64 from the same pinned container. On a tag it publishes the release only if its sums equal the signed ones and the signature verifies against `release/allowed_signers`. Uses the built-in `GITHUB_TOKEN`; no repository secrets.
- **The board pulls.** `tools/po pull vX` makes stock Ubuntu download the release, verify the signature and the sha256 of `po.itb` and `po.scr`, and write the inactive slot. `tools/po try` then gates and promotes it as before (ADR 0008).
- `ssh-keygen` over minisign/cosign: it is already on the laptop, the CI runner and the board.

## Consequences
- A release proves two independent builds (arm64 laptop, amd64 CI) produced the same bytes, and that the maintainer approved them.
- Neither GitHub nor CI alone can push an image the board accepts.
- Promotion still needs the laptop on the UART (ADR 0008).
