//! dhcpc: DHCPv4 client for wlan0 (ADR 0033 step 3), replaces busybox udhcpc + its script.
//! Frames go over AF_PACKET (no address yet); the lease is applied with rtnetlink; renews at
//! half the lease, starts over when it runs out. Logs PO-NET like the old script.

pub const DISCOVER: u8 = 1;
pub const OFFER: u8 = 2;
pub const REQUEST: u8 = 3;
pub const ACK: u8 = 5;
pub const NAK: u8 = 6;

/// a DHCP message: BOOTP header, magic cookie, options; broadcast flag so replies reach us without an address
pub fn msg(b: &mut [u8], ty: u8, xid: u32, mac: &[u8; 6], ciaddr: [u8; 4], req: Option<([u8; 4], [u8; 4])>) -> usize {
    b[..300].fill(0);
    b[..4].copy_from_slice(&[1, 1, 6, 0]);
    b[4..8].copy_from_slice(&xid.to_be_bytes());
    b[10] = 0x80;
    b[12..16].copy_from_slice(&ciaddr);
    b[28..34].copy_from_slice(mac);
    b[236..240].copy_from_slice(&[99, 130, 83, 99]);
    let mut o = 240;
    let mut opt = |b: &mut [u8], t: u8, v: &[u8]| { b[o] = t; b[o + 1] = v.len() as u8; b[o + 2..o + 2 + v.len()].copy_from_slice(v); o += 2 + v.len(); };
    opt(b, 53, &[ty]);
    // server 0.0.0.0: INIT-REBOOT (RFC 2131 4.3.2), the cached address without a server id
    if let Some((ip, server)) = req { opt(b, 50, &ip); if server != [0; 4] { opt(b, 54, &server); } }
    opt(b, 55, &[1, 3, 6, 51, 54]);
    b[o] = 255;
    300 // BOOTP minimum, padded with zeros
}

#[derive(Default, Debug, PartialEq)]
pub struct Lease { pub ty: u8, pub ip: [u8; 4], pub server: [u8; 4], pub prefix: u8, pub router: [u8; 4], pub dns: [[u8; 4]; 3], pub ndns: usize, pub secs: u32 }

/// a reply to us (xid, chaddr), bounds-checked
pub fn parse(p: &[u8], xid: u32, mac: &[u8; 6]) -> Option<Lease> {
    if p.len() < 241 || p[0] != 2 || p[4..8] != xid.to_be_bytes() || p[28..34] != mac[..] || p[236..240] != [99, 130, 83, 99] { return None; }
    let mut l = Lease { prefix: 24, secs: 3600, ..Default::default() };
    l.ip.copy_from_slice(&p[16..20]);
    let mut i = 240;
    while i < p.len() && p[i] != 255 {
        if p[i] == 0 { i += 1; continue; }
        if i + 2 > p.len() { break; }
        let (t, n) = (p[i], p[i + 1] as usize);
        let Some(v) = p.get(i + 2..i + 2 + n) else { break };
        let ip4 = |v: &[u8]| { let mut a = [0u8; 4]; a.copy_from_slice(&v[..4]); a };
        match (t, n) {
            (53, 1) => l.ty = v[0],
            (1, 4) => l.prefix = u32::from_be_bytes(ip4(v)).leading_ones() as u8,
            (3, 4..) => l.router = ip4(v),
            (6, 4..) => for c in v.chunks_exact(4).take(3) { l.dns[l.ndns] = ip4(c); l.ndns += 1; },
            (51, 4) => l.secs = u32::from_be_bytes(ip4(v)),
            (54, 4) => l.server = ip4(v),
            _ => {}
        }
        i += 2 + n;
    }
    if l.ty == 0 { None } else { Some(l) }
}

/// IPv4 + UDP around a DHCP message (client 68 -> 67, server 67 -> 68), to the limited broadcast address
pub fn ip_udp(b: &mut [u8], src: [u8; 4], sport: u8, payload: usize) -> usize {
    let n = 28 + payload;
    b[..28].fill(0);
    b[..4].copy_from_slice(&[0x45, 0, (n >> 8) as u8, n as u8]);
    b[8] = 64;
    b[9] = 17;
    b[12..16].copy_from_slice(&src);
    b[16..20].fill(255);
    let mut s: u32 = 0;
    for c in b[..20].chunks(2) { s += (c[0] as u32) << 8 | c[1] as u32; }
    while s > 0xffff { s = (s & 0xffff) + (s >> 16); }
    b[10..12].copy_from_slice(&(!(s as u16)).to_be_bytes());
    b[20..28].copy_from_slice(&[0, sport, 0, if sport == 68 { 67 } else { 68 }, ((8 + payload) >> 8) as u8, (8 + payload) as u8, 0, 0]); // UDP checksum 0: none
    n
}

/// the DHCP payload of a received IPv4 packet for UDP port `port`
pub fn udp_to(f: &[u8], port: u8) -> Option<&[u8]> {
    if f.len() < 28 || f[0] >> 4 != 4 || f[9] != 17 { return None; }
    let h = (f[0] & 15) as usize * 4;
    let n = ((f[2] as usize) << 8 | f[3] as usize).min(f.len());
    if h < 20 || n < h + 8 || f[h + 2..h + 4] != [0, port] { return None; }
    Some(&f[h + 8..n])
}


/// option `t` of a DHCP message, bounds-checked
pub fn opt(p: &[u8], t: u8) -> Option<&[u8]> {
    let mut i = 240;
    while i + 1 < p.len() && p[i] != 255 {
        if p[i] == 0 { i += 1; continue; }
        let v = p.get(i + 2..i + 2 + p[i + 1] as usize)?;
        if p[i] == t { return Some(v); }
        i += 2 + v.len();
    }
    None
}

/// an nl80211 PORT_AUTHORIZED (125) event for interface `ifi` among these netlink messages
pub fn authorized(m: &[u8], ifi: i32) -> bool {
    let mut o = 0;
    while o + 20 <= m.len() {
        let len = u32::from_le_bytes([m[o], m[o + 1], m[o + 2], m[o + 3]]) as usize;
        if len < 20 || o + len > m.len() { return false; }
        if m[o + 16] == 125 {
            let mut a = o + 20;
            while a + 4 <= o + len {
                let (al, at) = (u16::from_le_bytes([m[a], m[a + 1]]) as usize, u16::from_le_bytes([m[a + 2], m[a + 3]]));
                if al < 4 || a + al > o + len { break; }
                if at == 3 && al == 8 && i32::from_le_bytes([m[a + 4], m[a + 5], m[a + 6], m[a + 7]]) == ifi { return true; }
                a += (al + 3) & !3;
            }
        }
        o += (len + 3) & !3;
    }
    false
}

/// carrier state of interface `ifi` from the last RTM_NEWLINK among these messages (IFF_LOWER_UP)
pub fn carrier(m: &[u8], ifi: i32) -> Option<bool> {
    let (mut o, mut r) = (0, None);
    while o + 32 <= m.len() {
        let len = u32::from_le_bytes([m[o], m[o + 1], m[o + 2], m[o + 3]]) as usize;
        if len < 32 || o + len > m.len() { break; }
        let idx = i32::from_le_bytes([m[o + 20], m[o + 21], m[o + 22], m[o + 23]]);
        if u16::from_le_bytes([m[o + 4], m[o + 5]]) == 16 && idx == ifi {
            r = Some(u32::from_le_bytes([m[o + 24], m[o + 25], m[o + 26], m[o + 27]]) & 0x10000 != 0);
        }
        o += (len + 3) & !3;
    }
    r
}

/// an RTM_DELADDR notification for `ip` on interface `ifi` among these netlink messages
pub fn lost(m: &[u8], ifi: i32, ip: [u8; 4]) -> bool {
    let mut o = 0;
    while o + 24 <= m.len() {
        let len = u32::from_le_bytes([m[o], m[o + 1], m[o + 2], m[o + 3]]) as usize;
        if len < 24 || o + len > m.len() { return false; }
        let ty = u16::from_le_bytes([m[o + 4], m[o + 5]]);
        let idx = i32::from_le_bytes([m[o + 20], m[o + 21], m[o + 22], m[o + 23]]);
        if ty == 21 && idx == ifi {
            let mut a = o + 24;
            while a + 4 <= o + len {
                let (al, at) = (u16::from_le_bytes([m[a], m[a + 1]]) as usize, u16::from_le_bytes([m[a + 2], m[a + 3]]));
                if al < 4 || a + al > o + len { break; }
                if at == 2 && al == 8 && m[a + 4..a + 8] == ip { return true; } // IFA_LOCAL
                a += (al + 3) & !3;
            }
        }
        o += (len + 3) & !3;
    }
    false
}

/// the recovery AP's server (replaces udhcpd): 192.168.4.10..20 by MAC, mask /24, no router or DNS.
/// A request in, the reply (OFFER, ACK or NAK) built in `out`: (length, client MAC)
pub const SERVER: [u8; 4] = [192, 168, 4, 1];
pub fn serve(p: &[u8], macs: &mut [[u8; 6]; 11], out: &mut [u8], secs: u32) -> Option<(usize, [u8; 6])> {
    if p.len() < 241 || p[0] != 1 || p[1] != 1 || p[2] != 6 || p[236..240] != [99, 130, 83, 99] { return None; }
    let mut mac = [0u8; 6];
    mac.copy_from_slice(&p[28..34]);
    let ty = match opt(p, 53) { Some(&[t]) => t, _ => return None };
    if ty != DISCOVER && ty != REQUEST { return None; }
    if let Some(s) = opt(p, 54) { if s != SERVER { return None; } } // it chose another server
    // ponytail: 11 addresses, the oldest is not reused when full; a recovery page needs one
    let i = macs.iter().position(|m| *m == mac).or_else(|| macs.iter().position(|m| *m == [0; 6]))?;
    macs[i] = mac;
    let ip = [192, 168, 4, 10 + i as u8];
    let wanted = opt(p, 50).or(if p[12..16] != [0; 4] { Some(&p[12..16]) } else { None });
    let reply = if ty == DISCOVER { OFFER } else if wanted.map_or(true, |w| w == ip) { ACK } else { NAK };
    out[..300].fill(0);
    out[..4].copy_from_slice(&[2, 1, 6, 0]);
    out[4..8].copy_from_slice(&p[4..8]);   // xid
    out[10..12].copy_from_slice(&p[10..12]); // flags
    if reply != NAK { out[16..20].copy_from_slice(&ip); }
    out[28..34].copy_from_slice(&mac);
    out[236..240].copy_from_slice(&[99, 130, 83, 99]);
    let s = secs.to_be_bytes();
    let o = [53, 1, reply, 54, 4, 192, 168, 4, 1, 51, 4, s[0], s[1], s[2], s[3], 1, 4, 255, 255, 255, 0, 255];
    out[240..240 + o.len()].copy_from_slice(&o);
    Some((300, mac))
}

#[cfg(test)]
mod tests {
    use super::*;
    const MAC: [u8; 6] = [2, 0, 0, 0, 0, 1];
    #[test]
    fn exchange() {
        let mut b = [0u8; 600];
        let n = msg(&mut b[28..], REQUEST, 7, &MAC, [0; 4], Some(([192, 168, 1, 8], [192, 168, 1, 1])));
        let f = ip_udp(&mut b, [0; 4], 68, n);
        assert_eq!(f, 328);
        // checksum over the header sums to 0xffff
        let mut s: u32 = b[..20].chunks(2).map(|c| (c[0] as u32) << 8 | c[1] as u32).sum();
        while s > 0xffff { s = (s & 0xffff) + (s >> 16); }
        assert_eq!(s, 0xffff);
        // turn it into the server's ACK
        let mut r = b;
        r[20..24].copy_from_slice(&[0, 67, 0, 68]);
        let p = &mut r[28..];
        p[0] = 2;
        p[16..20].copy_from_slice(&[192, 168, 1, 8]);
        p[240..].fill(0);
        p[240..272].copy_from_slice(&[53, 1, 5, 1, 4, 255, 255, 255, 0, 3, 4, 192, 168, 1, 1, 6, 8, 1, 1, 1, 1, 8, 8, 8, 8, 51, 4, 0, 0, 0x0e, 0x10, 255]);
        let l = parse(udp_to(&r[..f], 68).unwrap(), 7, &MAC).unwrap();
        assert_eq!((l.ty, l.ip, l.prefix, l.router, l.ndns, l.dns[1], l.secs), (ACK, [192, 168, 1, 8], 24, [192, 168, 1, 1], 2, [8, 8, 8, 8], 3600));
        assert!(parse(udp_to(&r[..f], 68).unwrap(), 8, &MAC).is_none()); // other xid
    }
    #[test]
    fn port_authorized() {
        // nlmsghdr, genl header (cmd 125), NL80211_ATTR_IFINDEX = 3
        let mut m = [0u8; 28];
        m[..4].copy_from_slice(&28u32.to_le_bytes());
        m[16] = 125;
        m[20..28].copy_from_slice(&[8, 0, 3, 0, 3, 0, 0, 0]);
        assert!(authorized(&m, 3));
        assert!(!authorized(&m, 4));
        m[16] = 46;
        assert!(!authorized(&m, 3));
        assert!(!authorized(&m[..25], 3));
    }

    #[test]
    fn carrier_event() {
        // nlmsghdr (RTM_NEWLINK 16), ifinfomsg: family, pad, type, index 2, flags
        let mut m = [0u8; 32];
        m[..4].copy_from_slice(&32u32.to_le_bytes());
        m[4] = 16;
        m[20] = 2;
        m[24..28].copy_from_slice(&0x11043u32.to_le_bytes());
        assert_eq!(carrier(&m, 2), Some(true));
        assert_eq!(carrier(&m, 3), None);
        m[24..28].copy_from_slice(&0x1003u32.to_le_bytes());
        assert_eq!(carrier(&m, 2), Some(false));
        m[4] = 20; // RTM_NEWADDR
        assert_eq!(carrier(&m, 2), None);
        assert_eq!(carrier(&m[..31], 2), None);
    }

    #[test]
    fn init_reboot() {
        // REQUEST for a cached address without a server id: dhcpd ACKs its own assignment, NAKs another
        let (mut b, mut out, mut macs) = ([0u8; 300], [0u8; 300], [[0u8; 6]; 11]);
        let n = msg(&mut b, DISCOVER, 9, &MAC, [0; 4], None);
        serve(&b[..n], &mut macs, &mut out, 3600).unwrap();
        let n = msg(&mut b, REQUEST, 9, &MAC, [0; 4], Some(([192, 168, 4, 10], [0; 4])));
        assert!(opt(&b[..n], 54).is_none());
        let k = serve(&b[..n], &mut macs, &mut out, 3600).unwrap().0;
        assert_eq!(parse(&out[..k], 9, &MAC).unwrap().ty, ACK);
        let n = msg(&mut b, REQUEST, 9, &MAC, [0; 4], Some(([192, 168, 4, 99], [0; 4])));
        let k = serve(&b[..n], &mut macs, &mut out, 3600).unwrap().0;
        assert_eq!(parse(&out[..k], 9, &MAC).unwrap().ty, NAK);
    }

    #[test]
    fn deladdr() {
        // RTM_DELADDR for 192.168.1.8 on ifindex 3: header, ifaddrmsg, IFA_ADDRESS, IFA_LOCAL
        let mut m = [0u8; 40];
        m[..4].copy_from_slice(&40u32.to_le_bytes());
        m[4] = 21;
        m[16] = 2; m[17] = 24;
        m[20..24].copy_from_slice(&3i32.to_le_bytes());
        m[24..32].copy_from_slice(&[8, 0, 1, 0, 192, 168, 1, 8]);
        m[32..40].copy_from_slice(&[8, 0, 2, 0, 192, 168, 1, 8]);
        assert!(lost(&m, 3, [192, 168, 1, 8]));
        assert!(!lost(&m, 4, [192, 168, 1, 8]));
        assert!(!lost(&m, 3, [192, 168, 1, 9]));
        m[4] = 20; // RTM_NEWADDR
        assert!(!lost(&m, 3, [192, 168, 1, 8]));
        assert!(!lost(&m[..30], 3, [192, 168, 1, 8])); // truncated
    }

    #[test]
    fn hostile() {
        let mut b = [0u8; 600];
        let n = msg(&mut b[28..], ACK, 7, &MAC, [0; 4], None);
        b[28] = 2;
        b[28 + 240..28 + 244].copy_from_slice(&[6, 250, 1, 2]); // option longer than the packet
        let f = ip_udp(&mut b, [0; 4], 68, n);
        b[20..24].copy_from_slice(&[0, 67, 0, 68]);
        assert!(parse(udp_to(&b[..f], 68).unwrap(), 7, &MAC).is_none());
        for k in 0..f { let _ = udp_to(&b[..k], 68).map(|p| parse(p, 7, &MAC)); }
    }
    #[test]
    fn server() {
        let (mut b, mut out, mut macs) = ([0u8; 600], [0u8; 300], [[0u8; 6]; 11]);
        let n = msg(&mut b, DISCOVER, 9, &MAC, [0; 4], None);
        let (k, m) = serve(&b[..n], &mut macs, &mut out, 3600).unwrap();
        assert_eq!(m, MAC);
        let o = parse(&out[..k], 9, &MAC).unwrap(); // our own client understands it
        assert_eq!((o.ty, o.ip, o.server, o.prefix, o.secs), (OFFER, [192, 168, 4, 10], SERVER, 24, 3600));
        let n = msg(&mut b, REQUEST, 9, &MAC, [0; 4], Some((o.ip, SERVER)));
        let k = serve(&b[..n], &mut macs, &mut out, 3600).unwrap().0;
        assert_eq!(parse(&out[..k], 9, &MAC).unwrap().ty, ACK);
        let n = msg(&mut b, REQUEST, 9, &MAC, [0; 4], Some(([192, 168, 4, 77], SERVER)));
        let k = serve(&b[..n], &mut macs, &mut out, 3600).unwrap().0;
        assert_eq!(parse(&out[..k], 9, &MAC).unwrap().ty, NAK);
        let n = msg(&mut b, REQUEST, 9, &MAC, [0; 4], Some(([10, 0, 0, 5], [10, 0, 0, 1])));
        assert!(serve(&b[..n], &mut macs, &mut out, 3600).is_none()); // for another server
        for k in 0..n { let _ = serve(&b[..k], &mut macs, &mut out, 3600); }
        b[242] = 250; // option overruns the packet
        assert!(serve(&b[..n], &mut macs, &mut out, 3600).is_none());
    }
}

#[cfg(not(test))]
mod run {
    use super::*;
    use crate::nl::{self, run::request};
    use crate::sys::{self, sys};

    fn rt(fd: i32, ty: u16, flags: u16, body: &[u8], attrs: &[(u16, &[u8])]) -> i32 {
        let mut b = [0u8; 256];
        b[4..8].copy_from_slice(&[ty as u8, (ty >> 8) as u8, flags as u8, (flags >> 8) as u8]);
        b[16..16 + body.len()].copy_from_slice(body);
        let mut l = 16 + body.len();
        for (t, v) in attrs { nl::attr(&mut b, &mut l, *t, v); }
        request(fd, nl::done(&mut b, l))
    }
    const NEW: u16 = 1 | 4 | 0x400 | 0x100; // REQUEST, ACK, CREATE, REPLACE

    fn addr(fd: i32, ty: u16, ifi: i32, ip: [u8; 4], prefix: u8) -> i32 {
        let mut m = [2, prefix, 0, 0, 0, 0, 0, 0]; // ifaddrmsg: AF_INET, prefix, flags, scope universe, index
        m[4..].copy_from_slice(&ifi.to_le_bytes());
        // delete by IFA_LOCAL only: with IFA_ADDRESS the kernel also matches the prefix length, and a
        // /32 delete of a /24 address silently did nothing (found by tests/dhcp-renew.sh)
        if ty == 20 { rt(fd, ty, NEW, &m, &[(2, &ip), (1, &ip)]) } else { rt(fd, ty, 1 | 4, &m, &[(2, &ip)]) }
    }

    fn apply(fd: i32, ifi: i32, l: &Lease, old: &mut [u8; 4], metric: u32) {
        if *old != [0; 4] && *old != l.ip { addr(fd, 21, ifi, *old, 32); } // RTM_DELADDR
        addr(fd, 20, ifi, l.ip, l.prefix);
        *old = l.ip;
        if l.router != [0; 4] {
            // rtmsg: AF_INET, dst 0/0, main table, boot protocol, universe, unicast
            // RTA_PRIORITY: Wi-Fi (metric 0) stays the uplink; a cabled port is the fallback
            rt(fd, 24, NEW, &[2, 0, 0, 0, 254, 3, 0, 1, 0, 0, 0, 0], &[(5, &l.router), (4, &ifi.to_le_bytes()), (6, &metric.to_le_bytes())]);
        }
        let mut r = [0u8; 128];
        let mut n = 0;
        for d in &l.dns[..l.ndns] {
            for p in [&b"nameserver "[..], &dotted(d)] { let (s, k) = (p, p.iter().position(|&c| c == 0).unwrap_or(p.len())); r[n..n + k].copy_from_slice(&s[..k]); n += k; }
            r[n] = b'\n';
            n += 1;
        }
        let f = sys::open(b"/etc/resolv.conf.new\0", sys::O_WRONLY | sys::O_CREAT | sys::O_TRUNC | sys::O_CLOEXEC, 0o644);
        if f >= 0 { sys::write_all(f, &r[..n]); sys::close(f); sys::rename(b"/etc/resolv.conf.new\0", b"/etc/resolv.conf\0"); }
        let mut m = [0u8; 64];
        let mut k = 0;
        for p in [&b"ip="[..], &dotted(&l.ip), b" uptime="] { let e = p.iter().position(|&c| c == 0).unwrap_or(p.len()); m[k..k + e].copy_from_slice(&p[..e]); k += e; }
        let mut u = [0u8; 32];
        let un = sys::read_file(b"/proc/uptime\0", &mut u).max(0) as usize;
        let e = u[..un].iter().position(|&c| c == b' ').unwrap_or(0);
        m[k..k + e].copy_from_slice(&u[..e]);
        k += e;
        m[k] = b's';
        sys::kmsg(b"PO-NET ", &m[..k + 1]);
    }

    /// write the cached address (0.0.0.0 clears it) atomically; only if /apps/state can exist
    fn save(path: &[u8; 48], ip: [u8; 4]) {
        if sys!(34, sys::AT_FDCWD, b"/apps/state\0".as_ptr(), 0o700) < 0 && sys::open(b"/apps/state\0", sys::O_RDONLY | sys::O_CLOEXEC, 0) < 0 { return; }
        let mut t = [0u8; 52];
        let n = path.iter().position(|&c| c == 0).unwrap_or(48);
        t[..n].copy_from_slice(&path[..n]);
        t[n..n + 4].copy_from_slice(b".new");
        let f = sys::open(&t, sys::O_WRONLY | sys::O_CREAT | sys::O_TRUNC | sys::O_CLOEXEC, 0o600);
        if f < 0 { return; }
        let ok = sys::write_all(f, &ip);
        sys!(82, f); // fsync: a torn write must not leave garbage for the next boot
        sys::close(f);
        if ok { sys::rename(&t, &path[..]); }
    }

    /// "a.b.c.d", NUL-padded
    fn dotted(a: &[u8; 4]) -> [u8; 16] {
        let mut o = [0u8; 16];
        let mut n = 0;
        for (i, &x) in a.iter().enumerate() {
            if i > 0 { o[n] = b'.'; n += 1; }
            if x >= 100 { o[n] = b'0' + x / 100; n += 1; }
            if x >= 10 { o[n] = b'0' + x / 10 % 10; n += 1; }
            o[n] = b'0' + x % 10;
            n += 1;
        }
        o
    }

    /// dhcpd: the recovery AP's DHCP server on wlan0
    /// argv[1]: lease seconds (default 3600; tests/dhcp-renew.sh uses a short one)
    pub fn server_main(argv: &[&[u8]]) -> i32 {
        let secs = argv.get(1).map_or(0, |a| sys::num(a) as u32);
        let secs = if secs == 0 { 3600 } else { secs };
        let ifi = nl::run::ifindex(b"wlan0");
        let pkt = sys::socket(17, 2 | sys::SOCK_CLOEXEC, 0x0008);
        let mut sa = [0u8; 20];
        sa[..4].copy_from_slice(&[17, 0, 0x08, 0x00]);
        sa[4..8].copy_from_slice(&ifi.to_le_bytes());
        sa[11] = 6;
        sys::bind(pkt, &sa);
        let sig = sys::signalfd(&[sys::SIGTERM, sys::SIGINT]);
        if ifi <= 0 || pkt < 0 { sys::kmsg(b"PO-DHCP ", b"server: no interface"); return 1; }
        let (mut r, mut b, mut macs) = ([0u8; 2048], [0u8; 400], [[0u8; 6]; 11]);
        loop {
            let w = sys::poll_in(&[pkt, sig], None);
            if w > 0 && w & 2 != 0 { return 0; }
            let n = sys!(207, pkt, r.as_mut_ptr(), r.len(), 0x40, 0, 0);
            if n <= 0 { continue; }
            let Some(p) = udp_to(&r[..n as usize], 67) else { continue };
            let Some((k, mac)) = serve(p, &mut macs, &mut b[28..], secs) else { continue };
            let f = ip_udp(&mut b, SERVER, 67, k);
            sa[12..18].copy_from_slice(&mac);
            sys!(206, pkt, b.as_ptr(), f, 0, sa.as_ptr(), 20);
        }
    }

    pub fn main(argv: &[&[u8]]) -> i32 {
        let ifname = argv.get(1).map_or(&b"wlan0"[..], |a| &a[..a.len() - 1]);
        let metric = argv.get(2).map_or(0, |a| sys::num(a)); // argv[2]: default route metric
        let ifi = nl::run::ifindex(ifname);
        let mut mac = [0u8; 6];
        {
            let fd = sys::socket(2, 2 | sys::SOCK_CLOEXEC, 0);
            let mut ifr = [0u8; 40];
            ifr[..ifname.len()].copy_from_slice(ifname);
            sys!(29, fd, 0x8927, ifr.as_mut_ptr()); // SIOCGIFHWADDR
            sys::close(fd);
            mac.copy_from_slice(&ifr[18..24]);
        }
        let pkt = sys::socket(17, 2 | sys::SOCK_CLOEXEC, 0x0008); // AF_PACKET, SOCK_DGRAM, htons(ETH_P_IP)
        let mut sa = [0u8; 20];
        sa[..4].copy_from_slice(&[17, 0, 0x08, 0x00]);
        sa[4..8].copy_from_slice(&ifi.to_le_bytes());
        sa[11] = 6;
        sa[12..18].fill(0xff);
        sys::bind(pkt, &sa);
        let rtfd = sys::socket(16, sys::SOCK_RAW | sys::SOCK_CLOEXEC, 0); // NETLINK_ROUTE
        let sig = sys::signalfd(&[sys::SIGTERM, sys::SIGINT]);
        // address events (RTMGRP_IPV4_IFADDR): wpasta drops the address when the station loses its
        // access point; a separate socket, so request()'s ACK reads never see a notification
        let evfd = sys::socket(16, sys::SOCK_RAW | sys::SOCK_CLOEXEC | 0o4000, 0); // + SOCK_NONBLOCK
        let mut snl = [0u8; 12];
        snl[0] = 16; // AF_NETLINK
        snl[8] = 0x11; // + RTMGRP_LINK: a cable's carrier, the wired twin of PORT_AUTHORIZED
        sys::bind(evfd, &snl);
        // nl80211 PORT_AUTHORIZED: ask the moment the station can pass frames, not on the 1 s grid
        let mlme = nl::run::nl80211().map_or(-1, |(fd, _)| if nl::run::join_mlme(fd) { fd } else { -1 });
        if ifi <= 0 || pkt < 0 || rtfd < 0 { sys::kmsg(b"PO-DHCP ", b"no interface"); return 1; }
        // the last address, kept on the SD apps region: next boot asks for it first (INIT-REBOOT);
        // the server confirms or refuses it, so a stale entry costs only the short window below
        let mut cpath = [0u8; 48];
        let pre = b"/apps/state/dhcp-";
        cpath[..pre.len()].copy_from_slice(pre);
        cpath[pre.len()..pre.len() + ifname.len().min(16)].copy_from_slice(&ifname[..ifname.len().min(16)]);
        let mut cached = [0u8; 4];
        let mut cb = [0u8; 8];
        if sys::read_file(&cpath, &mut cb) == 4 { cached.copy_from_slice(&cb[..4]); }
        let (mut b, mut r) = ([0u8; 600], [0u8; 2048]);
        let mut cur = [0u8; 4];
        let mut xb = [0u8; 4];
        // state: 0 discover, 1 requesting (offer in hand), 2 bound, 3 renewing, 4 init-reboot
        let (mut st, mut lease, mut due, mut wait, mut tries) = (0u8, Lease::default(), 0u64, 1u64, 0u32);
        if cached != [0; 4] { st = 4; }
        let mut xid = 0u32;
        let mut up = false;
        loop {
            let now = sys::now();
            if now >= due {
                match st {
                    2 => { st = 3; tries = 0; }
                    3 if tries * 10 >= lease.secs as u32 / 2 => { // lease ran out: drop the address, start over
                        addr(rtfd, 21, ifi, cur, 32); cur = [0; 4]; st = 0; tries = 0;
                    }
                    1 if tries >= 4 => { sys::kmsg(b"PO-DHCP ", b"no ack, discover again"); st = 0; tries = 0; }
                    4 if tries >= 3 => { sys::kmsg(b"PO-DHCP ", b"cached address unanswered, discover"); st = 0; tries = 0; }
                    _ => {}
                }
                // one xid per exchange, kept across retransmits: a reply slower than the retry interval
                // must still match (a fresh xid per send cost 6 s to PO-NET at boot)
                if tries == 0 && st != 1 { sys::getrandom(&mut xb); xid = u32::from_ne_bytes(xb); }
                let n = match st {
                    0 => msg(&mut b[28..], DISCOVER, xid, &mac, [0; 4], None),
                    1 => msg(&mut b[28..], REQUEST, xid, &mac, [0; 4], Some((lease.ip, lease.server))),
                    4 => msg(&mut b[28..], REQUEST, xid, &mac, [0; 4], Some((cached, [0; 4]))),
                    _ => msg(&mut b[28..], REQUEST, xid, &mac, cur, None), // renew: ciaddr only
                };
                let f = ip_udp(&mut b, if st == 3 { cur } else { [0; 4] }, 68, n);
                sys!(206, pkt, b.as_ptr(), f, 0, sa.as_ptr(), 20);
                if st == 0 && tries < 8 { sys::kmsg(b"PO-DHCP tx discover ", &[b'0' + tries as u8]); }
                tries += 1;
                // every second until bound, as udhcpc -T 1: the first DISCOVERs go out before wpasta has
                // associated and are lost (a 2-4 s backoff cost 3 s to PO-NET in the v0.13.0 soak)
                wait = if st == 3 { 10 } else { 1 };
                due = now + wait;
            }
            let w = sys::poll_in(&[pkt, sig, evfd, mlme], Some(due.saturating_sub(sys::now()).max(1)));
            if w > 0 && w & 8 != 0 {
                let mut e = [0u8; 4096];
                let n = sys::read(mlme, &mut e);
                if n > 0 && (st == 0 || st == 4) && authorized(&e[..n as usize], ifi) {
                    sys::kmsg(b"PO-DHCP ", b"port authorized, asking now");
                    tries = 0; due = 0;
                    if cached != [0; 4] { st = 4; } // the cached-address window counts from here
                }
                if w & 7 == 0 { continue; }
            }
            if w > 0 && w & 2 != 0 { return 0; }
            if w > 0 && w & 4 != 0 {
                let mut e = [0u8; 2048];
                let n = sys::read(evfd, &mut e);
                // Ethernet link up (autonegotiation ends ~4.5 s after boot): ask now, the cached
                // address first; on Wi-Fi PORT_AUTHORIZED above is the later, right moment
                if n > 0 && ifname[0] != b'w' {
                    if let Some(c) = carrier(&e[..n as usize], ifi) {
                        if c && !up && (st == 0 || st == 4) {
                            sys::kmsg(b"PO-DHCP ", b"carrier up, asking now");
                            tries = 0; due = 0;
                            if cached != [0; 4] { st = 4; }
                        }
                        up = c;
                    }
                }
                // our bound address deleted by someone else (not us: we zero cur first): start over now
                if n > 0 && (st == 2 || st == 3) && cur != [0; 4] && lost(&e[..n as usize], ifi, cur) {
                    sys::kmsg(b"PO-DHCP ", b"address dropped, ask for it again");
                    cached = cur; cur = [0; 4]; st = 4; tries = 0; due = 0;
                }
                if w & 1 == 0 { continue; }
            }
            if w <= 0 || w & 1 == 0 { continue; }
            let n = sys!(207, pkt, r.as_mut_ptr(), r.len(), 0x40, 0, 0);
            if n <= 0 { continue; }
            let Some(l) = udp_to(&r[..n as usize], 68).and_then(|p| parse(p, xid, &mac)) else { continue };
            match (st, l.ty) {
                (0, OFFER) if l.server != [0; 4] => {
                    let d = [b'0' + (tries / 10 % 10) as u8, b'0' + (tries % 10) as u8];
                    sys::kmsg(b"PO-DHCP offer after discovers=", &d);
                    lease = l; st = 1; tries = 0; due = 0;
                }
                (1 | 3 | 4, ACK) => {
                    let server = lease.server;
                    lease = l;
                    if lease.server == [0; 4] { lease.server = server; }
                    apply(rtfd, ifi, &lease, &mut cur, metric);
                    st = 2; tries = 0;
                    due = sys::now() + (lease.secs as u64 / 2).max(30);
                    if lease.ip != cached { save(&cpath, lease.ip); cached = lease.ip; }
                    // gratuitous ARP: a peer that gave up on this address during the reboot (macOS
                    // marks it down for 20 s) takes it back at once (measured: 0.45 s, not 20 s)
                    let mut a = sa;
                    a[2..4].copy_from_slice(&[0x08, 0x06]); // ETH_P_ARP
                    let mut g = [0u8; 28];
                    g[..8].copy_from_slice(&[0, 1, 8, 0, 6, 4, 0, 1]); // Ethernet, IPv4, request
                    g[8..14].copy_from_slice(&mac);
                    g[14..18].copy_from_slice(&lease.ip);
                    g[24..28].copy_from_slice(&lease.ip);
                    sys!(206, pkt, g.as_ptr(), 28, 0, a.as_ptr(), 20);
                }
                (4, NAK) => { sys::kmsg(b"PO-DHCP ", b"cached address refused, discover"); save(&cpath, [0; 4]); cached = [0; 4]; st = 0; tries = 0; due = 0; }
                (1 | 3, NAK) => { if cur != [0; 4] { addr(rtfd, 21, ifi, cur, 32); cur = [0; 4]; } st = 0; tries = 0; due = 0; }
                _ => {}
            }
            let _ = wait;
        }
    }
}
#[cfg(not(test))]
pub use run::main;
#[cfg(not(test))]
pub use run::server_main;
