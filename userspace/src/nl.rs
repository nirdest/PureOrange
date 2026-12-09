//! Netlink (ADR 0033): message building and attribute walking, pure; the socket in `run`.
//! Generic netlink resolves nl80211 by name.

/// append one attribute (type, payload) to b at *l, 4-byte aligned
pub fn attr(b: &mut [u8], l: &mut usize, ty: u16, p: &[u8]) {
    let n = 4 + p.len();
    b[*l..*l + 4].copy_from_slice(&[(n & 0xff) as u8, (n >> 8) as u8, ty as u8, (ty >> 8) as u8]);
    b[*l + 4..*l + n].copy_from_slice(p);
    *l += (n + 3) & !3;
}

/// iterate attributes in a payload: (type without flags, payload)
pub struct Attrs<'a>(pub &'a [u8]);
impl<'a> Iterator for Attrs<'a> {
    type Item = (u16, &'a [u8]);
    fn next(&mut self) -> Option<Self::Item> {
        let b = self.0;
        if b.len() < 4 { return None; }
        let n = (b[0] as usize | (b[1] as usize) << 8).max(4);
        if n > b.len() { return None; }
        let ty = (b[2] as u16 | (b[3] as u16) << 8) & 0x3fff;
        self.0 = &b[((n + 3) & !3).min(b.len())..];
        Some((ty, &b[4..n]))
    }
}

/// iterate netlink messages in one recv buffer: (type, flags, payload after the 16-byte header)
pub struct Msgs<'a>(pub &'a [u8]);
impl<'a> Iterator for Msgs<'a> {
    type Item = (u16, &'a [u8]);
    fn next(&mut self) -> Option<Self::Item> {
        let b = self.0;
        if b.len() < 16 { return None; }
        let n = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize;
        if n < 16 || n > b.len() { return None; }
        let ty = b[4] as u16 | (b[5] as u16) << 8;
        self.0 = &b[((n + 3) & !3).min(b.len())..];
        Some((ty, &b[16..n]))
    }
}

/// a netlink request: header (len patched by `done`), genl header (cmd, version 1)
pub fn genl(b: &mut [u8], family: u16, flags: u16, cmd: u8) -> usize {
    b[..20].copy_from_slice(&[0, 0, 0, 0, family as u8, (family >> 8) as u8, flags as u8, (flags >> 8) as u8,
        1, 0, 0, 0, 0, 0, 0, 0, cmd, 1, 0, 0]);
    20
}
pub fn done(b: &mut [u8], l: usize) -> &[u8] { b[..4].copy_from_slice(&(l as u32).to_le_bytes()); &b[..l] }

pub const NLM_F_REQUEST: u16 = 1;
pub const NLM_F_DUMP: u16 = 0x300;
pub const NLMSG_DONE: u16 = 3;
pub const NLMSG_ERROR: u16 = 2;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let mut b = [0u8; 64];
        let mut l = genl(&mut b, 0x10, NLM_F_REQUEST, 3);
        attr(&mut b, &mut l, 2, b"nl80211\0");
        attr(&mut b, &mut l, 7, &[1, 2, 3, 4, 5]);
        let m = done(&mut b, l).to_vec();
        let (ty, p) = Msgs(&m).next().unwrap();
        assert_eq!(ty, 0x10);
        let a: Vec<_> = Attrs(&p[4..]).collect();
        assert_eq!(a, [(2u16, &b"nl80211\0"[..]), (7, &[1, 2, 3, 4, 5][..])]);
    }
}

#[cfg(not(test))]
pub mod run {
    use super::*;
    use crate::sys::{self, sys};

    /// a NETLINK_GENERIC socket and the nl80211 family id
    pub fn nl80211() -> Option<(i32, u16)> {
        let fd = sys::socket(16, sys::SOCK_RAW | sys::SOCK_CLOEXEC, 16);
        if fd < 0 { return None; }
        let mut b = [0u8; 4096];
        let mut l = genl(&mut b, 0x10, NLM_F_REQUEST, 3); // GENL_ID_CTRL, CTRL_CMD_GETFAMILY
        attr(&mut b, &mut l, 2, b"nl80211\0"); // CTRL_ATTR_FAMILY_NAME
        sys::write(fd, done(&mut b, l));
        let n = sys::read(fd, &mut b);
        if n <= 0 { return None; }
        for (ty, p) in Msgs(&b[..n as usize]) {
            if ty != 0x10 || p.len() < 4 { continue; }
            for (t, v) in Attrs(&p[4..]) {
                if t == 1 && v.len() >= 2 { return Some((fd, v[0] as u16 | (v[1] as u16) << 8)); } // CTRL_ATTR_FAMILY_ID
            }
        }
        None
    }

    pub fn ifindex(name: &[u8]) -> i32 {
        let fd = sys::socket(2, 2 | sys::SOCK_CLOEXEC, 0); // AF_INET, SOCK_DGRAM
        let mut ifr = [0u8; 40];
        ifr[..name.len()].copy_from_slice(name);
        sys!(29, fd, 0x8933, ifr.as_mut_ptr()); // SIOCGIFINDEX
        sys::close(fd);
        i32::from_le_bytes([ifr[16], ifr[17], ifr[18], ifr[19]])
    }

    /// the nl80211 "mlme" multicast group: connect, disconnect, port authorized
    pub fn join_mlme(fd: i32) -> bool {
        let mut b = [0u8; 4096];
        let mut l = genl(&mut b, 0x10, NLM_F_REQUEST, 3);
        attr(&mut b, &mut l, 2, b"nl80211\0");
        sys::write(fd, done(&mut b, l));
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
    pub fn request(fd: i32, m: &[u8]) -> i32 {
        sys::write(fd, m);
        let mut b = [0u8; 1024];
        let n = sys::read(fd, &mut b);
        if n <= 0 { return -5; }
        for (ty, p) in Msgs(&b[..n as usize]) {
            if ty == NLMSG_ERROR && p.len() >= 4 { return i32::from_le_bytes([p[0], p[1], p[2], p[3]]); }
        }
        0
    }


    /// NL80211_CMD_SET_INTERFACE: 2 = station, 3 = access point
    /// drop every IPv4 address of an interface (and with them its routes): a station that lost its
    /// access point must not keep a live-looking address. The firmware leaves carrier up, so the
    /// kernel would go on routing into the dead link, and rootfs/wifi would think it is online
    pub fn flush_ipv4(ifi: i32) {
        let fd = sys::socket(16, sys::SOCK_RAW | sys::SOCK_CLOEXEC, 0); // NETLINK_ROUTE
        if fd < 0 { return; }
        for _ in 0..8 {
            // RTM_DELADDR with no address attribute deletes the interface's first IPv4 address
            let mut b = [0u8; 24];
            b[4..8].copy_from_slice(&[21, 0, 5, 0]); // RTM_DELADDR, REQUEST|ACK
            b[16] = 2; // AF_INET
            b[20..24].copy_from_slice(&ifi.to_le_bytes());
            if request(fd, done(&mut b, 24)) != 0 { break; }
        }
        sys::close(fd);
    }

    pub fn set_iftype(fd: i32, fam: u16, ifi: i32, t: u32) -> i32 {
        let mut b = [0u8; 64];
        let mut l = genl(&mut b, fam, NLM_F_REQUEST | 4, 6);
        attr(&mut b, &mut l, 3, &ifi.to_le_bytes());
        attr(&mut b, &mut l, 5, &t.to_le_bytes());
        request(fd, done(&mut b, l))
    }
}
