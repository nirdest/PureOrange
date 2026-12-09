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
    use crate::sys;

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
}
