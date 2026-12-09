# 0033. Userspace in Rust: one static no_std binary, component by component

- Status: accepted (2026-12-09)
- Date: 2026-12-09

## Context
- **The owner's decision (2026-12-09):** "rewrite everything that remains in Rust", scope "everything, Wi-Fi included". That covers the shell scripts, busybox, blerecover (C), dropbear (SSH) and wpa_supplicant.
- **What stays:**
  - The Linux kernel: no K1 driver exists in Rust (`docs/research/os-architecture.md`).
  - tailscaled (Go): it was not part of the scope.
- **Size is the trap.**
  - A static `std` + glibc hello world is 799 KB.
  - busybox with every applet PureOrange uses is 1.09 MB.
- **Every gate and debug path is shell.** That covers `uart.py` probes, `PO_FINAL`, the `tests/*.sh` heredocs and SSH sessions.

## Decision
- **One multicall binary `/bin/po`.** The applet is argv[0]'s basename, through symlinks in `/bin`. It is `no_std` and `no_main` with no libc:
  - its own `_start`;
  - raw riscv64 syscalls (`userspace/src/sys.rs`);
  - mem* functions with volatile stores.
  - A hello world built this way is 4.9 KB.
- **Toolchain:** Debian's rustc 1.85 plus `libstd-rust-dev:riscv64` (for `core`), from the image's snapshot.
- **Crates:**
  - pinned by `Cargo.lock` (checksummed);
  - pure Rust only: no C build scripts, so the bytes don't depend on the build host;
  - no tokio. I/O is `ppoll` plus signalfd; there are no signal handlers.
- **Build profile:** `opt-level=z`, LTO, `panic=abort`, `--build-id=none`, path prefixes remapped.
- **Tests:** protocol logic is pure and runs under `cargo test` on the build host before every build. Only `sys` and the `run` modules touch the kernel.
- **One component per step.** Each lands behind its existing hardware gate, and the C version stays until the Rust one passes:
  1. blerecover (done, below);
  2. PID 1 and the supervisors (`init`, `wifi`, `apps`, `app`, `ts`, `metrics`, `measure`);
  3. DHCP client and server, the HTTP server and CGI;
  4. netlink: routes, `ip rule uidrange`, cgroups, and the container launcher;
  5. the Wi-Fi supplicant. First probe whether brcmfmac offloads the 4-way handshake (`NL80211_EXT_FEATURE_4WAY_HANDSHAKE_STA_PSK` / `_AP_PSK`): that decides between days and weeks of work;
  6. SSH (dropbear) last, keeping the host key and `board/known_hosts` unchanged.
- **busybox `sh` and the debug applets go last.** The test and recovery tooling depends on them. They stay until a replacement for that toolbox is decided.
- **kmsg markers stay byte-identical:** `PO-READY`, `PO-NET`, `PO-WLAN`, `PO-AP`, `PO-WIFI`, `PO-BLE`. The harness greps for them.

## Step 1: blerecover (measured 2026-12-09)
- **Port:** `userspace/src/ble.rs`, 330 lines including tests. It replaces 298 lines of C, the C test, and AES-GCM borrowed from wpa_supplicant's sources. AES-256-GCM now comes from RustCrypto `aes-gcm` 0.10.
- **Size:** `/bin/po` is 21,416 bytes. `initrd.zst` goes from 1,632,768 to 1,639,424 bytes (+6.6 KB).
- **Reproducibility:** two builds from clean target directories gave the same bytes (`6339cb7b…`).
- **Hardware:**
  - `tests/recovery-ble.sh b` passes: the Mac sends new credentials, then `PO-BLE request accepted`, `PO-WIFI new network`, and `radio off` on SIGTERM.
  - `tests/recovery-ap.sh b` passes.

## Step 2a: PID 1 (measured 2026-12-09)
- **What changed:** `/init` is now a symlink to `/bin/po` (`userspace/src/init.rs`). It:
  - mounts the pseudo filesystems and runs `busybox --install`;
  - writes `PO-READY`;
  - feeds `/dev/watchdog` (15 s) from its own loop;
  - starts `apps`, `lo`, dropbear, httpd, `wifi` and `ts` as before, keeps the console shell, and reaps orphans;
  - on `po.reboot`: `PO: auto reboot`, stops feeding, sync, umount `/apps`, `reboot(RB_AUTOBOOT)`.
- **Three bugs the gates caught before release:**
  - **Children inherited the blocked SIGCHLD.** It must be cleared between fork and exec, or shells and dropbear never see their own children exit.
  - **The signalfd blocked.** A blocking read stalled the feeder, and the SoC WDT reset the board 15 s later. That is the design working, but the fd must be `SFD_NONBLOCK`.
  - **The harness hung.** Its SSH calls had no keepalive. `uart.py` now uses `ServerAliveInterval`.
- **Gates passed:**
  - `po.reboot=60` reboots at 60 s;
  - `tests/recovery-ap.sh`, `recovery-ble.sh` and `containers.sh` on slot b.
- **Size:** `/bin/po` (init + blerecover) is 25.5 KB. The 29-line shell init is gone.

## Cross-host reproducibility (2026-12-09)
- **v0.10.0 failed the CI byte check.** CI on amd64 built a different `/bin/po` from the maintainer's arm64 build: `.text` differed by 48 bytes.
- **Cause:** cargo hashes the build host's triple into every crate's `-C metadata`. That hash seeds symbol names, and symbol names steer LTO's function order and inlining.
- **Fix:** `userspace/rustc-wrap.sh`, a `RUSTC_WRAPPER`, pins `-C metadata` to a constant. `po` is built from a clean target directory every time, because cargo's cache does not see the wrapper.
- **Result:** arm64 and amd64 hosts give the same bytes (`bcdf47f8…`), and CI prints the userspace binaries' sums on every push.

## Step 5 probe: what the radio firmware offloads (2026-12-09, `wificaps` on the board)
The `po wificaps` applet reads nl80211's extended feature bitmap over generic netlink (`userspace/src/nl.rs`). The AP6256 firmware reports:
- **`4WAY_HANDSHAKE_STA_PSK` yes and `4WAY_HANDSHAKE_STA_1X` yes.** In station mode the firmware runs the WPA2 handshake itself. The Rust station supplicant therefore only derives the PMK (PBKDF2-HMAC-SHA1(passphrase, SSID, 4096)), sends one nl80211 CONNECT carrying it, and waits for `PORT_AUTHORIZED`.
- **`4WAY_HANDSHAKE_AP_PSK` no, and no SAE offload.** For the recovery access point, the authenticator side of the 4-way handshake (EAPOL-Key, PTK/GTK, AES key wrap) must run in userspace, as wpa_supplicant does today.
- **Plan:** 5a is the station supplicant, which removes wpa_supplicant from normal boots. 5b is the AP authenticator, after which wpa_supplicant goes away.

## Step 5a: station supplicant `wpasta` (measured 2026-12-09)
- **What it does:** `userspace/src/wpa.rs` reads the wpa_supplicant-style network file (hex or quoted SSID; 64-hex PMK or quoted passphrase) and derives the PMK with PBKDF2-HMAC-SHA1 (RustCrypto, tested against the IEEE 802.11i vector). It then sends nl80211 CONNECT with the RSN IE and the PMK, and follows the `mlme` multicast events: associated, `PORT_AUTHORIZED`, disconnect. It moves to the next network on refusal, after 20 s without authorization, or on disconnect.
- **Where it runs:** `/bin/wifi` uses it in station mode. wpa_supplicant now runs only for the recovery access point (step 5b).
- **Measured:**
  - associated and authorized 2.9 s after start;
  - 64 KB RSS;
  - boot to `PO-NET` unchanged at about 8.6 s from kernel start, dominated by firmware load and DHCP;
  - `/bin/po` is 37,824 bytes and `initrd.zst` is 1,648,128 bytes.
- **Gates:** `recovery-ap`, `recovery-ble` and `containers` pass on slot a. After new credentials for a network that doesn't exist, `wpasta` gets `connect refused` and falls back to the provisioned network (associated, authorized, `PO-NET`).

## Step 5b: recovery access point authenticator `wpaap`; wpa_supplicant removed (2026-12-09)
- **First test with a real client.** Until now the recovery AP had never been joined by a real client. `recovery-ap.sh` posts to the board's own page, and the bench Mac has only Wi-Fi, so it cannot leave its network. The owner attached a Linux phone (NetworkManager) over USB networking, so the phone's Wi-Fi is free to switch.
  - The phone first joined the wpa_supplicant AP with a throwaway passphrase: 9 s, DHCP, the page loaded.
  - That run's `-ddd -K` log is the reference: the nl80211 sequence, beacon head and tail, key_info values, and a real handshake. It now serves as the unit-test vector in `wpaap.rs` (passphrase `testtest123`, not a secret).
- **What `wpaap` does** (`userspace/src/wpaap.rs`):
  - **Setup.** Sets the interface to AP and sends START_AP with the same beacon as wpa_supplicant, plus SOCKET_OWNER. Installs a random GTK as default key 1.
  - **Per station** (from the `mlme` NEW_STATION event):
    - Sends EAPOL-Key 1/4 over an `AF_PACKET` socket.
    - Checks 2/4 in this order: MIC under the PTK first, then the replay counter, then the RSN IE against the one in the association request.
    - Sends 3/4: RSN IE and GTK KDE, AES-key-wrapped (RFC 3394 over the `aes` crate).
    - On 4/4, installs the pairwise key once and authorizes the station.
    - Retransmits 1/4 and 3/4 every 1 s; after 4 tries the station is deauthenticated.
  - **On SIGTERM.** Stops the AP and switches the interface back to station. `wpasta` also switches to station on start, so a crashed AP cannot leave the station refused.
  - **Scope cuts.** No GTK rekey, PMKSA cache, PMF or 802.11r, and at most 4 stations.
- **Tests.**
  - **Host.** PTK, MIC and the full 1/4..4/4 exchange against the phone's frames; RFC 3394 4.1; truncated, oversized and forged frames.
  - **Hardware** (`tests/recovery-ap-phone.sh`, new gate): the phone is refused with a wrong passphrase. With the recovery passphrase it gets an address and the page. The board logs `PO-WPA ap client joined`.
  - **Other gates.** `recovery-ap` and `containers` pass. `recovery-ble` passes, though the first attempt failed on the Mac side: the board advertised and accepted the connection, but the Mac client sent nothing.
  - **Switch back to station.** After the AP the board re-associates in about 3 s.
- **Removed.** wpa_supplicant and its build (1.47 MB static); libnl is no longer linked into anything.
- **Sizes.** `initrd.zst` shrinks from 1,648,128 to 1,261,056 bytes (-23 %). `/bin/po` grows to 50,104 bytes.

## BLE recovery from a phone (2026-12-09, v0.12.0)
- **Setup.** The Linux phone runs `tests/ble-client.py` under BlueZ: `PHONE=1 tests/recovery-ble.sh`. The recovery key goes to a private tmpfs directory on the phone over stdin and is removed after the run.
- **Without retries:** 3 of 6 runs passed, strictly alternating. In each failure the phone found the board, but the LE connection timed out, and the board never logged `PO-BLE connected`.
- **With up to 3 scan-and-connect attempts (as a person would tap again):** 4 of 4 passed. The first attempt timed out in 3 of them; the second attempt always connected, within the same boot.
- **Cause: the phone, not the board.** Experiment (`blerecover` restarted in a loop, each run a fresh connect):
  - **A, station only:** the first attempt failed in 1 of 5 runs, and that was the first one.
  - **B, recovery AP up (`wpaap`):** 0 of 5 failed, so steady Wi-Fi and BT coexistence is fine.
  - **C, phone idle 200 s while the board kept running:** run 1 failed again, runs 2 and 3 succeeded.
  - The first LE connect after the phone has been idle times out, whatever the board's state. The client's retry is the right fix: an app or a person taps again.

## Step 3a: DHCP client and server `dhcpc`, `dhcpd` (2026-12-09)
- **`dhcpc`** (`userspace/src/dhcp.rs`) replaces busybox `udhcpc` and `rootfs/udhcpc.script`.
  - DISCOVER, OFFER, REQUEST and ACK go over `AF_PACKET` with the broadcast flag set, because there is no address yet.
  - The lease is applied with rtnetlink: address, default route and `resolv.conf`, written then renamed.
  - It renews at half the lease (ciaddr, every 10 s). When the lease runs out it drops the address and starts over; on a NAK it also starts over.
  - `PO-NET ip=… uptime=…s` is unchanged.
  - Measured: 72 KB RSS. Internet works through the new route and DNS.
- **`dhcpd`** replaces `udhcpd` and its config on the recovery AP. It serves 192.168.4.10..20 by MAC (/24, lease 1 h, no router or DNS) and refuses requests for an address it did not offer. The client unit test reads its replies.
- **Busybox applets removed:** `udhcpc`, `udhcpd` and `wget`. `wget` segfaulted on the board even with an IP literal (static glibc), and nothing on the board uses it; `ts` gives `ntpd` IP literals.
- **Renewal is not yet tested on hardware.** The home router's lease is long, so it has not run.
- **Gates:** `recovery-ap-phone` (the phone gets 192.168.4.10 from `dhcpd`), `recovery-ap`, `recovery-ble` from the phone, and `containers` pass. Boot to `PO-NET` is unchanged at 8.5 s from kernel start.
- **Sizes:** `/bin/po` is 58,296 bytes; `initrd.zst` is 1,250,304 bytes.
- **Regression caught by the v0.13.0 soak:** `net_s` went from 7.45 s to 10.4 s. The station authorized at 5.4 s, but `PO-NET` came only at 10.9 s.
  - **Cause:** `dhcpc` took a fresh xid for every retransmit and backed off 2, 4, 4 s. The first DISCOVERs go out before association and are lost, and a reply slower than the retry interval no longer matched the current xid.
  - **Fix (v0.13.1):** one xid per exchange and a retry every 1 s, as `udhcpc -T 1` does. `PO-NET` is back at 8.07 s, with authorized at 5.41 s.
- **v0.13.1 soak:** median `net_s` 7.44 s, with one outlier at 16.03 s.
  - In the outlier the station authorized at 4.9 s, so the time went into DHCP.
  - `dhcpc` now logs `PO-DHCP offer after discovers=N` and the restarts from REQUEST, to explain the next outlier.
  - In 10 diagnostic boots the outlier did not recur. Every boot received the OFFER after the 6th DISCOVER, about 2 s after authorization; the router seems to check the address before offering it. `PO-NET` came at 7.27–7.88 s.

## Step 6: SSH server `sshd` (2026-12-09)
- **Before writing it, we checked what it must serve:**
  - **Uses.** The tools use exec with stdin (binary uploads, `sh -s` heredocs), exit codes, BatchMode, and keepalive (`ServerAliveInterval=5`). They use no `scp`, forwarding or agent.
  - **Keys.** Every key involved is ed25519: `authorized_keys`, the Mac's identity, and the host key. The host key is dropbear's format (string `ssh-ed25519`, string seed||pub) and is read unchanged, so `board/known_hosts` holds. This was checked against the real key in the container.
  - **Dependencies.** The new ones are `x25519-dalek`, `ed25519-dalek` and `sha2`, all `default-features = false`. None of them pulls in `getrandom`, libc, std or alloc.
- **What it does** (`userspace/src/ssh.rs`):
  - curve25519-sha256 with strict kex, ssh-ed25519, and aes256-gcm@openssh.com using the existing `aes-gcm`.
  - Public-key auth for root, two-phase with `PK_OK`. A signature must check out under `verify_strict`. `authorized_keys` lines with options are skipped, because we would not enforce them. At most 20 attempts within 30 s.
  - One session channel: exec, shell and PTY (`/dev/ptmx`), window-change, exit-status, stderr as extended data, and flow control with a 256 KB window. Keepalive and other global requests get `REQUEST_FAILURE`.
  - One fork per connection, so untrusted bytes are never parsed in the listener; at most 8 connections. Init respawns the listener, at most every 5 s.
  - Logins are logged as `PO-SSH login root from <ip>`.
  - **Not supported:** rekey (a client KEXINIT ends the connection), forwarding, agent, password and RSA.
- **Host interop test:** `tests/ssh-interop.sh` runs `/bin/po` as sshd under qemu-riscv64 against OpenSSH 10.0, with a throwaway host key in dropbear's format. 15 of 15 checks pass:
  - exit status;
  - stdout and stderr kept separate;
  - 5 MB stdin round trip and 5 MB written to a file;
  - `sh -s`;
  - keepalive over 6 s;
  - PTY, PTY exit status, login shell;
  - concurrent sessions;
  - refusal of a wrong key, another user, or a wrong host key;
  - the listener survives.
- **Measured on the board** (20 MB over Wi-Fi, against dropbear on the same boot):

  | | Rust `sshd` | dropbear |
  |---|---|---|
  | Listener RSS | 128 KB | 1032 KB |
  | Login | 175 ms | 245 ms |
  | System CPU, download | 3.5 s | 4.5–4.9 s |
  | System CPU, upload | 8.3–13.6 s | 12.6–14.0 s |

  - Wall-clock time is dominated by Wi-Fi; it varied by 2× between runs.
  - `memcpy` and `memset` now copy 8 bytes at a time when both pointers can be aligned (the X60 traps misaligned accesses), and channel data is read straight into the outgoing packet.
- **Rollout:** this release runs the Rust `sshd` on port 22 and keeps dropbear on 2222 as the fallback. The next release removes dropbear.
- **Size:** `/bin/po` is 112,328 bytes, of which about 54 KB is the ed25519/x25519 code.
- **v0.14.0** (Rust `sshd` on 22, dropbear on 2222): soak 10/10, net median 7.28 s (max 7.32 s). Every boot's login check went through the Rust `sshd`. The interop test now runs in CI on amd64 and passes.
- **v0.15.0 removes dropbear** (build, initramfs, CI sum list, init spawn). The host key path `/etc/dropbear/…` stays, so the secrets bundle is unchanged.
  - `initrd.zst` is 1,085,440 bytes, 34 % below the 1,648,128 of v0.11.0.
  - Gates: `ssh-interop` 15/15; `containers`, `recovery-ap` and `recovery-ble` (Mac) pass.
  - `recovery-ap-phone` could not run: the phone dropped off USB mid-test. Its AP code (`wpaap`, `dhcpd`) has not changed since v0.13.1, where that gate passed. The phone tests now time out instead of hanging.

## DHCP renewal, checked without the router (2026-12-09)
The home router's lease is long, so `dhcpc` had never renewed on hardware. `tests/dhcp-renew.sh` (host and CI) runs `dhcpd 60` and `dhcpc` as riscv64 under qemu-user on a veth pair. `dhcpd` takes the lease length as an argument; the default stays 3600 s.

The test found a real bug: the address stayed after the lease ran out. `dhcpc` deleted it as /32 with `IFA_ADDRESS`, and the kernel then also matches the prefix length, so the delete of the /24 address did nothing. That affected lease expiry, a NAK, and a change of address. Deletes now carry only `IFA_LOCAL`.

All three checks pass: bound after 1 s, the address held past the 60 s lease with the server up, and the address dropped once the server was gone.

## Wi-Fi drops seen in long sessions (2026-12-10)
- **What was seen.** In one 1300 s session downloading over the internet (`agents2`), the router dropped the station at 631 s and 1251 s. `wpasta` re-associated within 4.7 s each time. In another boot (`cleanup-wifi`), DHCP got no OFFER for 28 DISCOVERs, the station was dropped at 22.7 s, re-associated, and `PO-NET` came at 29.8 s. The 10-boot soaks are shorter than 10 minutes and never saw a drop.
- **Instrumented.** The `disconnected` line now carries the 802.11 reason code and whether the AP sent it (`disconnected reason=NNNNN by=ap|us`), so the next drop names its cause. For example, 15 and 16 are key-handshake timeouts, which would point at the group key.
- **Load test (`wifi-load`, 1300 s, slot b):**

  | | Result |
  |---|---|
  | Uploads | 172 × 50 MB from the Mac through the Rust `sshd`, none failed |
  | SSH logins | 245 probes every 5 s: 240 succeeded, average 0.25 s, maximum 0.47 s |
  | Failed logins | 5, all in the last minute, during the planned reboot |
  | Disconnects | 0 |
  | Station authorized | 4.93 s |
  | `PO-NET` | 7.23 s |

  - **Tailscale:** with `TS_AUTHKEY` in the bundle, `PO-TS ip=` came at 11.3 s from kernel start, and the tailnet listed the node `pureorange`.
- **Open:** the drops did not recur under this load. The reason code will tell what they are when they come back.
