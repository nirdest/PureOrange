# 0031. Apps reach the internet, not the LAN

- Status: accepted (2026-12-08)
- Date: 2026-12-08

## Context
- **ADR 0030 left the network open.** A sandboxed agent (uid 1000) could reach everything the board can: the home router's admin page, other LAN hosts, link-local services and the tailnet.
- **The kernel has no netfilter**, and adding nftables means a kernel subsystem plus a userspace tool and libraries.
- **The kernel already has policy routing** (`IP_MULTIPLE_TABLES`). Its rules can match a socket's uid, protocol and port (`FRA_UID_RANGE`, `FRA_IP_PROTO`, `FRA_DPORT_RANGE`).

## Decision
- **Busybox `ip rule` learns three selectors**, through a sed patch in `rootfs/userspace.sh`: `uidrange A-B`, `ipproto N` and `dport N`. The attributes are passed by number (20, 22, 24) because the cross headers predate them.
- **`/bin/app` sets the policy once per boot,** alongside the sandbox's `/dev`:
  - `ip rule pref 100 uidrange 1000-1000 lookup 100`. Table 100 holds `prohibit` routes for 10/8, 172.16/12, 192.168/16, 169.254/16 and 100.64/10 (tailnet).
  - `ip rule pref 99 uidrange 1000-1000 ipproto 17|6 dport 53 lookup main`: DNS stays open wherever DHCP puts the resolver.
- **Other destinations are untouched.** Any other destination finds no route in table 100 and falls through to `main`, so the internet stays reachable.
- **Loopback is untouched.** The `local` table comes first, so 127.0.0.1 works: the mock endpoint and Transmission RPC.
- **Replies are covered too.** The rules apply to every locally generated packet of uid 1000, including replies. A LAN host therefore cannot talk to an app's listening socket either.

## Measured on the board (2026-12-08, `tests/apps.sh a`)
- **From the sandbox:** `fetch('http://<gateway>/')` fails with `EACCES`.
- **Still working:** the three providers answer 401, the three agent loops pass through the mock, and Transmission RPC answers 409.
- **Cost:** one busybox patch of about 20 lines and `FEATURE_IP_RULE`. The kernel is unchanged.

## Consequences
- **No IPv6 rules.** The kernel has no IPv6.
- **Transmission cannot peer with LAN hosts.** Internet peers are unaffected.
- **LAN access for a specific app** would be one more `throw` route in table 100.
