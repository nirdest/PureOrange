//! wpasta: WPA2-PSK station supplicant (ADR 0033 step 5a). The AP6256 firmware runs the 4-way
//! handshake itself (4WAY_HANDSHAKE_STA_PSK), so this derives the PMK, sends one nl80211
//! CONNECT carrying it, and waits for PORT_AUTHORIZED. Networks come from a wpa_supplicant-style
//! file, tried in file order (rootfs/wifi writes the newest first); on failure or disconnect
//! the next one is tried.

/// one network: SSID bytes and the PMK
pub struct Net { pub ssid: [u8; 32], pub ssid_len: usize, pub pmk: [u8; 32] }

/// the last access point a network was joined on: SSID, BSSID, frequency (MHz). Kept on the SD
/// apps region and learned, not configured: a router that changes channel corrects it next join
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Hint { pub ssid: [u8; 32], pub ssid_len: usize, pub bssid: [u8; 6], pub freq: u32 }
pub fn hint_bytes(h: &Hint) -> [u8; 43] {
    let mut b = [0u8; 43];
    b[0] = h.ssid_len as u8;
    b[1..33].copy_from_slice(&h.ssid);
    b[33..39].copy_from_slice(&h.bssid);
    b[39..43].copy_from_slice(&h.freq.to_le_bytes());
    b
}
pub fn hint_parse(b: &[u8]) -> Option<Hint> {
    if b.len() != 43 || b[0] == 0 || b[0] > 32 { return None; }
    let freq = u32::from_le_bytes([b[39], b[40], b[41], b[42]]);
    if !(2400..=7200).contains(&freq) { return None; }
    let mut h = Hint { ssid: [0; 32], ssid_len: b[0] as usize, bssid: [0; 6], freq };
    h.ssid.copy_from_slice(&b[1..33]);
    h.bssid.copy_from_slice(&b[33..39]);
    Some(h)
}

fn unhex(h: &[u8], out: &mut [u8]) -> Option<usize> {
    if h.len() % 2 != 0 || h.len() / 2 > out.len() { return None; }
    let v = |c: u8| match c { b'0'..=b'9' => Some(c - b'0'), b'a'..=b'f' => Some(c - b'a' + 10), b'A'..=b'F' => Some(c - b'A' + 10), _ => None };
    for i in 0..h.len() / 2 { out[i] = v(h[2 * i])? << 4 | v(h[2 * i + 1])?; }
    Some(h.len() / 2)
}

/// PBKDF2-HMAC-SHA1(passphrase, ssid, 4096, 32)
pub fn pmk(pass: &[u8], ssid: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<sha1::Sha1>(pass, ssid, 4096, &mut k);
    k
}

/// the networks of a wpa_supplicant-style file: ssid= hex or "quoted"; psk= 64 hex (the PMK)
/// or "quoted passphrase". At most 4; a malformed block is skipped.
pub fn parse(t: &[u8], out: &mut [Net; 4]) -> usize {
    let mut n = 0;
    for block in t.split(|&c| c == b'}') {
        let Some(i) = block.windows(9).position(|w| w == b"network={") else { continue };
        let (mut ssid, mut psk): (Option<&[u8]>, Option<&[u8]>) = (None, None);
        for line in block[i + 9..].split(|&c| c == b'\n') {
            let line = trim(line);
            if let Some(v) = line.strip_prefix(b"ssid=") { ssid = Some(v); }
            if let Some(v) = line.strip_prefix(b"psk=") { psk = Some(v); }
        }
        let (Some(s), Some(p)) = (ssid, psk) else { continue };
        if n == out.len() { break; }
        let net = &mut out[n];
        net.ssid_len = match quoted(s) { Some(q) if q.len() <= 32 => { net.ssid[..q.len()].copy_from_slice(q); q.len() } Some(_) => continue, None => match unhex(s, &mut net.ssid) { Some(l) if l > 0 => l, _ => continue } };
        match quoted(p) {
            Some(q) if (8..=63).contains(&q.len()) => net.pmk = pmk(q, &net.ssid[..net.ssid_len]),
            Some(_) => continue,
            None => if p.len() != 64 || unhex(p, &mut net.pmk).is_none() { continue },
        }
        n += 1;
    }
    n
}
fn trim(l: &[u8]) -> &[u8] {
    let s = l.iter().position(|c| !c.is_ascii_whitespace()).unwrap_or(l.len());
    let e = l.iter().rposition(|c| !c.is_ascii_whitespace()).map_or(s, |e| e + 1);
    &l[s..e]
}
fn quoted(v: &[u8]) -> Option<&[u8]> { if v.len() >= 2 && v[0] == b'"' && v[v.len() - 1] == b'"' { Some(&v[1..v.len() - 1]) } else { None } }

#[cfg(test)]
mod tests {
    use super::*;
    fn nets() -> [Net; 4] { core::array::from_fn(|_| Net { ssid: [0; 32], ssid_len: 0, pmk: [0; 32] }) }
    #[test]
    fn pmk_vector() {
        // IEEE 802.11i-2004 H.4.1 (and openssl kdf PBKDF2 SHA1 4096)
        let mut want = [0u8; 32];
        unhex(b"f42c6fc52df0ebef9ebb4b90b38a5f902e83fe1b135a70e23aed762e9710a12e", &mut want).unwrap();
        assert_eq!(pmk(b"password", b"IEEE"), want);
    }
    #[test]
    fn files() {
        let mut o = nets();
        let mut hh = Hint { ssid: [0; 32], ssid_len: 4, bssid: [1, 2, 3, 4, 5, 6], freq: 2437 };
        hh.ssid[..4].copy_from_slice(b"Home");
        assert_eq!(hint_parse(&hint_bytes(&hh)), Some(hh));
        let mut bad = hint_bytes(&hh);
        bad[39] = 0; bad[40] = 0; // frequency 0
        assert_eq!(hint_parse(&bad), None);
        assert_eq!(hint_parse(&hint_bytes(&hh)[..42]), None);
        let t = b"network={\n\tssid=486f6d65\n\tpsk=\"pass+word 1\"\n\tpriority=1\n}\nnetwork={\n\tssid=4f6c64\n\tpsk=00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff\n}\nnetwork={\n\tssid=zz\n\tpsk=\"short\"\n}\n";
        assert_eq!(parse(t, &mut o), 2);
        assert_eq!(&o[0].ssid[..o[0].ssid_len], b"Home");
        assert_eq!(o[0].pmk, pmk(b"pass+word 1", b"Home"));
        assert_eq!(&o[1].ssid[..o[1].ssid_len], b"Old");
        assert_eq!(o[1].pmk[..3], [0x00, 0x11, 0x22]);
    }
}

#[cfg(not(test))]
mod run {
    use super::*;
    use crate::nl::{self, Attrs, Msgs, run::{ifindex, join_mlme, request, set_iftype}};
    use crate::sys::{self, sys};

    fn log(m: &[u8]) { sys::kmsg(b"PO-WPA ", m); }

    fn connect(fd: i32, fam: u16, ifi: i32, net: &Net, hint: Option<&Hint>) -> i32 {
        let mut b = [0u8; 512];
        let mut l = nl::genl(&mut b, fam, nl::NLM_F_REQUEST | 4, 46); // NLM_F_ACK, NL80211_CMD_CONNECT
        let u32le = |v: u32| v.to_le_bytes();
        nl::attr(&mut b, &mut l, 3, &ifi.to_le_bytes());           // IFINDEX
        nl::attr(&mut b, &mut l, 52, &net.ssid[..net.ssid_len]);   // SSID
        nl::attr(&mut b, &mut l, 53, &u32le(0));                    // AUTH_TYPE: open system
        nl::attr(&mut b, &mut l, 70, &[]);                          // PRIVACY
        nl::attr(&mut b, &mut l, 75, &u32le(2));                    // WPA_VERSIONS: WPA2
        nl::attr(&mut b, &mut l, 73, &u32le(0x000FAC04));           // CIPHER_SUITES_PAIRWISE: CCMP
        nl::attr(&mut b, &mut l, 74, &u32le(0x000FAC04));           // CIPHER_SUITE_GROUP: CCMP
        nl::attr(&mut b, &mut l, 76, &u32le(0x000FAC02));           // AKM_SUITES: PSK
        // RSN IE for the association request: v1, CCMP group, CCMP pairwise, PSK, no capabilities
        nl::attr(&mut b, &mut l, 42, &[0x30, 20, 1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 2, 0, 0]);
        nl::attr(&mut b, &mut l, 254, &net.pmk);                    // PMK: the firmware runs the handshake
        if let Some(h) = hint {
            // brcmfmac turns these hints into a hard BSSID and channel: the caller falls back
            nl::attr(&mut b, &mut l, 200, &h.bssid);                 // MAC_HINT
            nl::attr(&mut b, &mut l, 201, &h.freq.to_le_bytes());    // WIPHY_FREQ_HINT
        }
        nl::attr(&mut b, &mut l, 204, &[]);                         // SOCKET_OWNER: we exit, it disconnects
        request(fd, nl::done(&mut b, l))
    }

    fn disconnect(fd: i32, fam: u16, ifi: i32) {
        let mut b = [0u8; 64];
        let mut l = nl::genl(&mut b, fam, nl::NLM_F_REQUEST | 4, 48);
        nl::attr(&mut b, &mut l, 3, &ifi.to_le_bytes());
        nl::attr(&mut b, &mut l, 54, &3u16.to_le_bytes()); // REASON_CODE: deauth leaving
        request(fd, nl::done(&mut b, l));
    }

    /// the operating frequency of the associated interface (NL80211_CMD_GET_INTERFACE)
    fn iface_freq(fd: i32, fam: u16, ifi: i32) -> u32 {
        let mut b = [0u8; 64];
        let mut l = nl::genl(&mut b, fam, nl::NLM_F_REQUEST, 5);
        nl::attr(&mut b, &mut l, 3, &ifi.to_le_bytes());
        sys::write(fd, nl::done(&mut b, l));
        let mut r = [0u8; 2048];
        let n = sys::read(fd, &mut r);
        if n <= 0 { return 0; }
        for (_, p) in Msgs(&r[..n as usize]) {
            if p.len() < 4 { continue; }
            for (t, v) in Attrs(&p[4..]) { if t == 38 && v.len() >= 4 { return u32::from_le_bytes([v[0], v[1], v[2], v[3]]); } }
        }
        0
    }

    const HINT: &[u8] = b"/apps/state/wifi\0";
    fn save_hint(h: &Hint) {
        if sys!(34, sys::AT_FDCWD, b"/apps/state\0".as_ptr(), 0o700) < 0 && sys::open(b"/apps/state\0", sys::O_RDONLY | sys::O_CLOEXEC, 0) < 0 { return; }
        let f = sys::open(b"/apps/state/wifi.new\0", sys::O_WRONLY | sys::O_CREAT | sys::O_TRUNC | sys::O_CLOEXEC, 0o600);
        if f < 0 { return; }
        let ok = sys::write_all(f, &hint_bytes(h));
        sys!(82, f);
        sys::close(f);
        if ok { sys::rename(b"/apps/state/wifi.new\0", HINT); }
    }

    pub fn main(argv: &[&[u8]]) -> i32 {
        let path = argv.get(1).copied().unwrap_or(b"/etc/wpa_supplicant.conf\0");
        log(b"start");
        let mut t = [0u8; 4096];
        let n = sys::read_file(path, &mut t);
        let mut nets: [Net; 4] = core::array::from_fn(|_| Net { ssid: [0; 32], ssid_len: 0, pmk: [0; 32] });
        let count = if n > 0 { parse(&t[..n as usize], &mut nets) } else { 0 };
        if count == 0 { log(b"no network"); return 1; }
        log(b"pmk ready");
        let ifi = ifindex(b"wlan0");
        let Some((cmd, fam)) = nl::run::nl80211() else { log(b"no nl80211"); return 1 };
        let Some((ev, _)) = nl::run::nl80211() else { return 1 };
        if ifi <= 0 || !join_mlme(ev) { log(b"no wlan0 events"); return 1; }
        set_iftype(cmd, fam, ifi, 2); // station, whatever state the access point left behind
        let sig = sys::signalfd(&[sys::SIGTERM, sys::SIGINT]);
        let mut hb = [0u8; 64];
        let k = sys::read_file(HINT, &mut hb);
        let mut hint = if k > 0 { hint_parse(&hb[..k as usize]) } else { None };
        let mut i = 0;
        let mut b = [0u8; 8192];
        'outer: loop {
            let net = &nets[i % count];
            // the learned access point first, once: a stale BSSID or channel costs 1 s, then a full scan
            let h = hint.filter(|h| h.ssid_len == net.ssid_len && h.ssid[..h.ssid_len] == net.ssid[..net.ssid_len]);
            if h.is_some() { hint = None; } else { i += 1; }
            let r = connect(cmd, fam, ifi, net, h.as_ref());
            if r != 0 { log(b"connect refused"); sys::sleep(2); continue; }
            log(if h.is_some() { b"connect sent (hint)" } else { b"connect sent" });
            // association, then the firmware's handshake; give up after 20 s, or 1 s on a hint:
            // hinted ones answer in 0.15-0.2 s, and after a stock reboot one sometimes never answers
            let mut authorized = false;
            let mut bssid = [0u8; 6];
            loop {
                let w = sys::poll_in_ms(&[ev, sig], Some(if authorized { 3_600_000 } else if h.is_some() { 1000 } else { 20_000 }));
                if w & 2 != 0 { disconnect(cmd, fam, ifi); nl::run::flush_ipv4(ifi); log(b"stopped"); return 0; }
                if w <= 0 {
                    if authorized { continue; }
                    log(b"timeout");
                    disconnect(cmd, fam, ifi);
                    // our own DISCONNECT event must not abort the next attempt: take it here
                    while sys::poll_in(&[ev], Some(1)) > 0 {
                        let n = sys::read(ev, &mut b);
                        if n > 0 && Msgs(&b[..n as usize]).any(|(_, p)| p.first() == Some(&48)) { break; }
                    }
                    continue 'outer;
                }
                let n = sys::read(ev, &mut b);
                if n <= 0 { continue; }
                for (_, p) in Msgs(&b[..n as usize]) {
                    if p.len() < 4 { continue; }
                    let (mut ifx, mut status, mut reason, mut by_ap) = (0i32, 0u16, 0u16, false);
                    for (t, v) in Attrs(&p[4..]) {
                        if t == 3 && v.len() >= 4 { ifx = i32::from_le_bytes([v[0], v[1], v[2], v[3]]); }
                        if t == 72 && v.len() >= 2 { status = v[0] as u16 | (v[1] as u16) << 8; }
                        if t == 54 && v.len() >= 2 { reason = v[0] as u16 | (v[1] as u16) << 8; } // REASON_CODE
                        if t == 71 { by_ap = true; }                                           // DISCONNECTED_BY_AP
                        if t == 6 && v.len() == 6 && p[0] == 46 { bssid.copy_from_slice(v); }  // MAC: the BSSID joined
                    }
                    if ifx != ifi { continue; }
                    match p[0] {
                        46 if status == 0 => log(b"associated"),
                        46 => {
                            // 802.11 status code, e.g. 30 = rejected for now (PMF: the access point
                            // still holds the association a warm reboot never tore down)
                            let mut m = *b"association failed status=00000";
                            for (i, d) in [10000u16, 1000, 100, 10, 1].iter().enumerate() { m[26 + i] = b'0' + (status / d % 10) as u8; }
                            log(&m); continue 'outer;
                        }
                        125 => {
                            authorized = true;
                            log(b"authorized");
                            let f = iface_freq(cmd, fam, ifi);
                            let mut n = Hint { ssid: [0; 32], ssid_len: net.ssid_len, bssid, freq: f };
                            n.ssid[..net.ssid_len].copy_from_slice(&net.ssid[..net.ssid_len]);
                            if f != 0 && bssid != [0; 6] && Some(n) != h { save_hint(&n); }
                        }
                        48 => {
                            // "disconnected reason=NN by=ap|us": 802.11 reason code (e.g. 2/15/16 = key handshake timeouts)
                            let mut m = *b"disconnected reason=00000 by=us";
                            for (i, d) in [10000u16, 1000, 100, 10, 1].iter().enumerate() { m[20 + i] = b'0' + (reason / d % 10) as u8; }
                            if by_ap { m[29..31].copy_from_slice(b"ap"); }
                            nl::run::flush_ipv4(ifi); // dhcpc sees it go and asks again
                            log(&m); sys::sleep(2); continue 'outer;
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}
#[cfg(not(test))]
pub use run::main;
