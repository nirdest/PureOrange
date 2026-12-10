# 0036. Kernel start to SSH command in about 2 s

- Status: accepted
- Date: 2026-12-10

## Context
The owner asked for 3 s from power-on to an SSH session. Power-on runs the vendor BootROM, SPL and U-Boot, and PureOrange is booted one-shot over UART (ADR 0008, 0012); that part is studied separately. This ADR covers the part PureOrange owns: from U-Boot's "Starting kernel" to the first SSH command that runs with the host key checked against `board/known_hosts`.

Baseline, v0.15.2: Wi-Fi had an address at 7.3 s (median of 10). On warm reboots the first association often failed (4 of 5 boots, about 5 s lost). DHCP answered only after 6 or 7 DISCOVERs.

## Decision
1. **Measure it end to end.** `tools/uart.py` and `tools/soak.py` start a client on the Mac the moment "Starting kernel" appears. The client opens a fresh TCP connection every 100 ms. Once one succeeds, it runs `ssh -o StrictHostKeyChecking=yes -o BatchMode=yes ... cat /proc/sys/kernel/random/boot_id` and requires exit 0 and a 36-character boot id. The client is a separate process (`uart.py --e2e`). Soak results gain `ssh_cmd_s_median` and `ssh_cmd_s_max`. The target address is `~/.cache/pureorange/ip`, outside git.
2. **Learned association hint.** On authorization, `wpasta` stores the access point's SSID, BSSID and frequency in `/apps/state/wifi`. The directory is mode 0700, root only, on the SD apps region (ADR 0027). The file is written with fsync and rename, and only when it changes.
   - The next CONNECT carries `MAC_HINT` and `WIPHY_FREQ_HINT`. brcmfmac turns hints into a hard BSSID and channel, so a hinted attempt gets 1 s; it normally completes in 0.15–0.2 s. On 2 of about 7 first boots after a stock reboot, the hinted CONNECT got no answer at all. With a 3 s limit those boots reached an address at 6.4 s on Ethernet and 9.4 s on Wi-Fi. After that, `wpasta` disconnects, takes its own DISCONNECT event and tries once without hints.
   - The owner had suggested putting the BSSID and channel in the secrets bundle. A learned value follows a router that changes channel. A bundled one would be wrong on every boot until someone edits the secrets.
3. **DHCP without waiting.**
   - `dhcpc` joins the nl80211 MLME group and sends at once on `PORT_AUTHORIZED`, not on its 1 s grid.
   - It keeps the last address in `/apps/state/dhcp-<if>` and asks for it first, with an INIT-REBOOT REQUEST (option 50, no server id).
   - A NAK, or three unanswered tries counted from authorization, falls back to DISCOVER. A NAK also clears the cache.
   - On Ethernet the same trigger is the carrier: `RTM_NEWLINK` with `IFF_LOWER_UP`. The eth0 fallback lease moved from 6.7–6.9 s to 4.1 s; the carrier itself comes up at about 2.9 s.
4. **Gratuitous ARP on every new lease.** A Mac that probed the address during the reboot holds it as REJECT for 20 s (`net.link.ether.inet.host_down_time`). The announcement cleared that 0.45 s after the address came up.
5. **`loglevel=5`** in the slot script. Printing every info line to the 115200-baud console was the largest single cost: about 0.45 s to `/init` and 0.7 s to the address. Warnings and PO-* markers (level 4) still reach the console, and everything stays in dmesg. Kernel patch 0011 raises the "boots up because of SoC watchdog reset" line from info to warning, because `tools/soak.py` reads it.
6. **No warning splats on the console.** Without `CONFIG_RPMSG`, `register_rpmsg_driver()` is a stub that does `WARN_ON(1)`. The vendor i2c and UART drivers register their remote-CPU rpmsg clients unconditionally, so every boot printed two full backtraces, about 3 KB at 115200 baud, before `/init`. Kernel patch 0012 builds those clients only with rpmsg: `/init` moved from 1.10 s to 0.78 s.
7. **Smaller fixes.**
   - `rootfs/wifi` polls for `wlan0` every 50 ms, not every 0.5 s.
   - The sshd listen backlog goes from 8 to 64; a probing client filled it, and the kernel dropped SYNs.
   - `arp_ignore=1` and `arp_announce=2`: with Ethernet and Wi-Fi on one subnet, each interface answers ARP only for its own address.
   - `wpasta` logs the 802.11 status code of a failed association.

## Consequences
- Kernel start to verified SSH command: **1.82 s median, 2.13 s max** (soak 10, client probing from kernel start). The address arrives at 1.42 s, `/init` at 0.78 s. Before: 7.3 s to an address, and SSH later still. The steps: hint and INIT-REBOOT gave 3.69 s, `loglevel=5` 2.15 s, patch 0012 1.82 s.
- A stale or wrong hint costs one failed association. The bench test (bogus BSSID and frequency) was refused in 0.33 s (status 16). It then joined after a full scan at 4.5 s and had an address at 6.6 s. The next boot learned the right hint and was back to 1.75 s.
- A stale cached address costs one NAK, or three tries when the server stays silent. `tests/dhcp-renew.sh` covers the confirm, refuse and no-cache cases.
- `tools/soak.py` no longer relies only on the driver's "because of SoC watchdog reset" line. In 3 forced watchdog resets (`po.nowdt`, reset 31 s after kernel start), the driver read WSR as set only once. Soak now also times each `reboot -f`: if the next SPL banner comes more than 5 s later, the watchdog finished the reboot and the boot fails.
- Kernel info messages are no longer on the UART during a boot. Read them with `dmesg` over SSH. For a debugging session, put `loglevel=7` in `PO_ARGS`.
- Nothing here depends on this network. The hint and the lease are learned on the board and never built into the image.

## Evidence
- `results/measurements.jsonl`, 2026-12-10:
  - baseline soak5 on v0.15.2: net 14.0 s median, with association failures;
  - soak5 with hint and INIT-REBOOT: net 2.4 s, SSH command 3.69 s;
  - soak5 with `loglevel=5`: SSH command 2.15 s.
- Bogus-hint boot: `results/uart/*-badhint.log` and the soak2 run after it.
- A false trail, for the record: for an hour the probe aimed at the Ethernet address (.11). The address file had been written from an earlier boot where Ethernet got its lease first. The probe then "waited" for eth0 at 8 to 9 s, which looked like a Wi-Fi or macOS ARP problem. `uart.py` no longer writes that file.
