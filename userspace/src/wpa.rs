//! wpasta: WPA2-PSK station supplicant (ADR 0033 step 5a). The AP6256 firmware runs the 4-way
//! handshake itself (4WAY_HANDSHAKE_STA_PSK), so this derives the PMK, sends one nl80211
//! CONNECT carrying it, and waits for PORT_AUTHORIZED. Networks come from a wpa_supplicant-style
//! file, tried in file order (rootfs/wifi writes the newest first); on failure or disconnect
//! the next one is tried.

/// one network: SSID bytes and the PMK
pub struct Net { pub ssid: [u8; 32], pub ssid_len: usize, pub pmk: [u8; 32] }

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
    use crate::nl::{self, Attrs, Msgs};
    use crate::sys::{self, sys};

    fn log(m: &[u8]) { sys::kmsg(b"PO-WPA ", m); }

    fn ifindex(name: &[u8]) -> i32 {
        let fd = sys::socket(2, 2 | sys::SOCK_CLOEXEC, 0); // AF_INET, SOCK_DGRAM
        let mut ifr = [0u8; 40];
        ifr[..name.len()].copy_from_slice(name);
        sys!(29, fd, 0x8933, ifr.as_mut_ptr()); // SIOCGIFINDEX
        sys::close(fd);
        i32::from_le_bytes([ifr[16], ifr[17], ifr[18], ifr[19]])
    }

    /// the nl80211 "mlme" multicast group: connect, disconnect, port authorized
    fn join_mlme(fd: i32) -> bool {
        let mut b = [0u8; 4096];
        let mut l = nl::genl(&mut b, 0x10, nl::NLM_F_REQUEST, 3);
        nl::attr(&mut b, &mut l, 2, b"nl80211\0");
        sys::write(fd, nl::done(&mut b, l));
        let n = sys::read(fd, &mut b);
        if n <= 0 { return false; }
        for (_, p) in Msgs(&b[..n as usize]) {
            if p.len() < 4 { continue; }
            for (t, v) in Attrs(&p[4..]) {
                if t != 7 { continue; } // CTRL_ATTR_MCAST_GROUPS
                for (_, g) in Attrs(v) {
                    let (mut name, mut id) = (&[][..], 0u32);
                    for (k, x) in Attrs(g) {
                        if k == 1 { name = x; }
                        if k == 2 && x.len() >= 4 { id = u32::from_le_bytes([x[0], x[1], x[2], x[3]]); }
                    }
                    if name == b"mlme\0" {
                        return sys!(208, fd, 270, 1, &id as *const u32, 4) == 0; // NETLINK_ADD_MEMBERSHIP
                    }
                }
            }
        }
        false
    }

    /// a request that wants an ack; 0 or -errno
    fn request(fd: i32, m: &[u8]) -> i32 {
        sys::write(fd, m);
        let mut b = [0u8; 1024];
        let n = sys::read(fd, &mut b);
        if n <= 0 { return -5; }
        for (ty, p) in Msgs(&b[..n as usize]) {
            if ty == nl::NLMSG_ERROR && p.len() >= 4 { return i32::from_le_bytes([p[0], p[1], p[2], p[3]]); }
        }
        0
    }

    fn connect(fd: i32, fam: u16, ifi: i32, net: &Net) -> i32 {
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

    pub fn main(argv: &[&[u8]]) -> i32 {
        let path = argv.get(1).copied().unwrap_or(b"/etc/wpa_supplicant.conf\0");
        let mut t = [0u8; 4096];
        let n = sys::read_file(path, &mut t);
        let mut nets: [Net; 4] = core::array::from_fn(|_| Net { ssid: [0; 32], ssid_len: 0, pmk: [0; 32] });
        let count = if n > 0 { parse(&t[..n as usize], &mut nets) } else { 0 };
        if count == 0 { log(b"no network"); return 1; }
        let ifi = ifindex(b"wlan0");
        let Some((cmd, fam)) = nl::run::nl80211() else { log(b"no nl80211"); return 1 };
        let Some((ev, _)) = nl::run::nl80211() else { return 1 };
        if ifi <= 0 || !join_mlme(ev) { log(b"no wlan0 events"); return 1; }
        let sig = sys::signalfd(&[sys::SIGTERM, sys::SIGINT]);
        let mut i = 0;
        let mut b = [0u8; 8192];
        'outer: loop {
            let net = &nets[i % count];
            i += 1;
            let r = connect(cmd, fam, ifi, net);
            if r != 0 { log(b"connect refused"); sys::sleep(2); continue; }
            // association, then the firmware's handshake; give up on this network after 20 s
            let mut authorized = false;
            loop {
                let w = sys::poll_in(&[ev, sig], Some(if authorized { 3600 } else { 20 }));
                if w & 2 != 0 { disconnect(cmd, fam, ifi); log(b"stopped"); return 0; }
                if w <= 0 { if authorized { continue; } log(b"timeout"); disconnect(cmd, fam, ifi); continue 'outer; }
                let n = sys::read(ev, &mut b);
                if n <= 0 { continue; }
                for (_, p) in Msgs(&b[..n as usize]) {
                    if p.len() < 4 { continue; }
                    let (mut ifx, mut status) = (0i32, 0u16);
                    for (t, v) in Attrs(&p[4..]) {
                        if t == 3 && v.len() >= 4 { ifx = i32::from_le_bytes([v[0], v[1], v[2], v[3]]); }
                        if t == 72 && v.len() >= 2 { status = v[0] as u16 | (v[1] as u16) << 8; }
                    }
                    if ifx != ifi { continue; }
                    match p[0] {
                        46 if status == 0 => log(b"associated"),
                        46 => { log(b"association failed"); continue 'outer; }
                        125 => { authorized = true; log(b"authorized"); }
                        48 => { log(b"disconnected"); sys::sleep(2); continue 'outer; }
                        _ => {}
                    }
                }
            }
        }
    }
}
#[cfg(not(test))]
pub use run::main;
