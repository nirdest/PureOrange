# 0030. Apps run as uid 1000 in a chroot without the board's /dev

- Status: accepted (2026-12-08)
- Date: 2026-12-08

## Context
- **The agents run shell commands as their main job.** Until now `tests/apps.sh` ran Claude Code, Codex and Hermes as root, in a chroot with the board's `/dev` bind-mounted.
- **With a real key, a model could therefore write `/dev/mmcblk0`:** the stock boot files, the stock root and the apps region itself. That breaks hard rules 1–3 by proxy, so it has to be closed before any key is given.
- **What the kernel offers:** it has no seccomp, Landlock or namespaces. Codex's own Linux sandbox needs Landlock and seccomp, so it is bypassed, and the outer sandbox carries the weight.

## Decision
- **One launcher, `/bin/app CMD...`,** lives in the initramfs (immutable, signed with the image). It runs CMD from `/apps/rt`.
- **Its own `/dev`:**
  - a 64 KiB tmpfs holding `null`, `zero`, `full`, `random`, `urandom` and `tty`;
  - a private `devpts` instance, plus `ptmx` and `fd` links.
  - No block, MTD, watchdog or network device exists in the tree.
- **uid/gid 1000** via busybox `chpst -u 1000:1000 -/ /apps/rt`: chroot first, then the privileges are dropped. A non-root process cannot leave a chroot.
- **The tree is root-owned.** The app can write only `/home/po` (its HOME, state and downloads) and `/tmp`.
- **`/apps` is mounted `nosuid,nodev`:** a setuid file or a device node inside the region has no effect.
- **A cleared environment:** only `PATH`, `HOME`, `TERM`, `LANG` and the runtime's settings are set. The caller's `*_API_KEY`, `*_TOKEN` and `*_BASE_URL` variables pass through; nothing else of the board's environment does.
- **A shell and tools in the runtime tree:** dash, bash, coreutils, grep, sed, findutils and git. Without them no agent tool can run. The apt closure is now computed for an empty riscv64 system, because Essential packages are absent from a host-relative one.
- **Hermes fix:** Hermes' package manager rejects riscv64 on every terminal command (`pm.store.current_target`). `apps/hermes.sh` names riscv64 as a target; the store has nothing for it, so commands use the runtime's own bash. This is upstream-worthy.

## The gate without keys
`tests/mock-llm.js` is a scripted endpoint, run in the sandbox on 127.0.0.1:8099. It speaks the Anthropic Messages, OpenAI Responses and Chat Completions APIs, streamed or not.
- **Turn one:** the request offers a shell tool, and the mock calls it to write `/tmp/po-loop-<agent>`.
- **Turn two:** the request carries the tool's result, and the mock answers `PO-LOOP-OK`.

`tests/apps.sh` requires both the file and the answer for each agent. This proves the whole agent loop on the board: request, tool call, command in the sandbox, result, reply. The 401 checks against the real providers stay; they prove network and TLS.

## Keys
- **Path:** the provider keys are optional entries of the age bundle: `ANTHROPIC_API_KEY`, `CLAUDE_CODE_OAUTH_TOKEN`, `CODEX_API_KEY`, `OPENAI_API_KEY`, `OPENROUTER_API_KEY`. They are set with `tools/po secrets-set` and `tools/po secrets`.
- **On the board:** they become `/etc/apps.env` in `secrets.cpio` (0600 root). `/bin/app` hands them to the app's environment; a caller's own variables win.
- **Plaintext:** never on the host disk, and outside the sandbox only root can read the file.

## Measured on the board (2026-12-08, `INSTALL=1 tests/apps.sh a`)
- **Sandbox:** `id -u` = 1000. `/dev` holds `fd full null ptmx pts random tty urandom zero`. Writing `/etc` fails.
- **Full loop through the mock:** Claude Code (Anthropic Messages, `Bash` tool), Hermes (Chat Completions, `terminal` tool) and Codex (Responses, `exec_command` tool) each ran the command in the sandbox and printed the mock's answer.
- **Unchanged:** the 401s from the real providers, Transmission RPC 409, startup times (claude 5.4 s, hermes 11.8 s, codex 0.1 s).
- **Region:** 715 MB of 1 GiB used.

## Consequences
- **Still open: network.** An app can reach anything the board can, including the LAN. A per-uid firewall needs netfilter; that is a later, measured addition.
- **Still open: process visibility.** `/proc` shows every process, read-only for uid 1000.
- **Size:** the shell, coreutils, git and perl add about 140 MB to the runtime tree (rt.tar 151 → 292 MB). Dropping locale, info and gconv brings it to 251 MB; the region holds 674 MB of 1 GiB.
