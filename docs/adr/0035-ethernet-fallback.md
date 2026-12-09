# 0035. Ethernet as a fallback path; a dropped station gives up its address

## Status
Accepted (2026-12-10)

## Context
- **A second path.** The owner cabled `end0`. Wi-Fi stays the uplink, but SSH and Tailscale should survive a Wi-Fi drop.
- **The kernel had no Ethernet.** The vendor driver (`x1_emac`) and the board's PHY (Motorcomm YT8531) were not configured.
- **A dropped station looked alive.** A diagnostic boot stopped `wpasta`. Afterwards `wlan0` still had `carrier=1` and `operstate=up`, kept its address, and kept its routes. As a result:
  - the kernel went on routing replies and outbound traffic into the dead link, so `ignore_routes_with_linkdown` could not help;
  - `rootfs/wifi` decides "online" from the address, so after a lost access point the recovery AP would have opened only when the DHCP lease ran out, which can take hours. The recovery tests never saw this because they delete the address themselves.

## Decision
- **Kernel:** `X1_EMAC`, `MOTORCOMM_PHY`, `PHYLIB`, and `EEPROM_AT24` plus `NVMEM`. The MAC address lives in the 24c02 EEPROM that the dts names through nvmem. Cost: `Image` +111 KB, `po.itb` +50 KB.
- **`init`:**
  - if `eth0` exists, bring it up and run `dhcpc eth0 100`;
  - set `ignore_routes_with_linkdown=1` for links that do drop carrier.
- **`dhcpc` takes a route metric** (`argv[2]`). Wi-Fi uses 0 and Ethernet 100, so Wi-Fi stays the default route.
- **`wpasta` flushes the IPv4 addresses of `wlan0`** on a disconnect and on stop, which removes their routes too.
- **`dhcpc` watches address events** (`RTMGRP_IPV4_IFADDR`) on a separate netlink socket. When something else deletes its bound address, it starts DISCOVER at once.
- **`rootfs/wifi` stops its own `dhcpc` by pid** rather than `killall`, so the Ethernet client keeps running.

## Measured (2026-12-10, slot a)
- **Boot:** `eth0` links at 1 Gb/s at 6.0 s and gets its lease at 8.0 s. Wi-Fi is authorized at 5.7 s and gets its lease at 8.1 s.

| Step | Time from kernel start |
|---|---|
| Tailscale up | 12.2 s |
| `wpasta` stopped; it dropped the `wlan0` address and `dhcpc` noticed (`address dropped, discover again`) | 12.6 s |
| `wlan0` has no address; the route to 1.1.1.1 goes through `eth0` | 15.6 s |
| `wpasta` restarted, authorized | 38.4 s |
| `PO-NET` on `wlan0` (2.5 s after authorized); the route to 1.1.1.1 goes back through `wlan0` | 40.9 s |

- **With Wi-Fi down:**
  - SSH to the Ethernet address works (0.19 s);
  - NTP to an internet server through `eth0` succeeds;
  - `tailscale ping` from the Mac gets a pong in 12 ms, direct via the Ethernet address.
- **`tests/dhcp-renew.sh`** now also deletes the address under a bound `dhcpc`. The address is back at once (0 s).

## Consequences
- An image with no cable, or a board without `eth0`, behaves as before.
- Without a cable the Ethernet `dhcpc` sends a DISCOVER every second; it costs a wakeup per second.
- Every boot registers a new Tailscale node (`pureorange-1`, `-2`, …), because Tailscale's state lives in RAM. Persistent state is the next step.
