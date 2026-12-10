# 0048. Transmission and an SMB share run in containers on the board

- Status: accepted
- Date: 2026-12-10

## Context
The owner asked for agents and a torrent client in containers, plus SMB on the board. Container policy: rootless podman as uid 1000, no LAN, no tailnet, no route to the board's own addresses (ADR 0031, 0032, 0046). Services must still answer their clients.

## Decision
- **`/bin/services`** (initrd, started by `init`):
  - It waits for `/apps` and a default route.
  - On first boot it builds two images on the board: Alpine 3.22 riscv64 plus `apk add transmission-daemon`, and the same with `samba`.
  - It then runs them with `--restart=always`. Data lives in `/apps/rt/home/po/{downloads,transmission}`, owned by uid 1000.
- **Transmission 4.0.6.** RPC and web UI on 9091 with auth (user `po`). Peers on 51413 TCP and UDP.
- **Samba 4.21.9.** One share, `downloads`, read-write for `po` only.
  - SMB2.10 minimum, no guest, no NetBIOS.
  - `force user = root`, i.e. the container's root, uid 1000 outside, so files are owned the same as Transmission's.
  - `net.ipv4.ip_unprivileged_port_start=445`, so pasta can bind 445 as uid 1000. Port 22 stays root's.
- **Password.** One secret, `APPS_PASS`, through `tools/po secrets-set` into `/etc/apps.pass` (0600). Without it, no service starts. The owner's copy is in `~/.config/pureorange/apps.pass`, never in git.
- **Answering clients.**
  - uid-1000 TCP from source port 9091 or 445 looks up table 52 (tailnet), then main, before the prohibit table.
  - Busybox `ip rule` gains `sport` (`FRA_SPORT_RANGE`).
  - **Measured:** pasta opens a container's outbound connections from an ephemeral host port (a container's `nc -p 445` left from port 37640). The ephemeral range 32768–60999 excludes 445 and 9091, so the exception does not open the LAN to containers.
- **Hardware test:** `tests/services.sh`.

## Consequences
- **Measured on the board:**
  - services up 8.4 s (Transmission) and 9.6 s (Samba) after kernel start;
  - LAN: RPC 401 without the password, 409 with it, and `session-get` returns 4.0.6 with `/downloads`;
  - SMB lists `downloads` for `po` and refuses a wrong password;
  - the same over the tailnet;
  - `tests/containers.sh` passes with the services running.
- **Images:** 17 MB (Transmission) and 61 MB (Samba).
- **Not byte-reproducible:** the images follow Alpine's package index at build time. Pinning them (digest plus package versions) is open.
- **Peer port 51413** is closed from outside (router NAT). Outbound peers work.
- **Storage:** downloads share the 6 GiB SD region (ADR 0047) and wear the SD card.
