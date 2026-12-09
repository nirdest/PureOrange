//! blerecover: Wi-Fi recovery over Bluetooth LE (ADR 0023; Rust port, ADR 0033). Started by
//! /bin/wifi only while the board is offline, stopped (SIGTERM) when it is back online.
//!
//! One GATT service, two characteristics:
//!   nonce   (read):  16 random bytes, replaced after every write attempt
//!   request (write): iv(12) || AES-256-GCM(key, iv, aad = nonce, len(ssid) || ssid || passphrase)
//! key = PBKDF2-SHA256(recovery passphrase, "PureOrange BLE recovery", 600000), from
//! /etc/ble.key (hex). A valid request goes to /run/wifi/req, the AP page's hand-off; the
//! supervisor re-validates it. No pairing, no bonding: the protocol is the authentication.
use aes_gcm::aead::{AeadInPlace, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce, Tag};

/// on-air (little-endian) 128-bit UUIDs 0a7e000N-5e1f-4b8e-9c3a-2f6d8b1e7c40
const fn uuid(n: u8) -> [u8; 16] { [0x40, 0x7c, 0x1e, 0x8b, 0x6d, 0x2f, 0x3a, 0x9c, 0x8e, 0x4b, 0x1f, 0x5e, n, 0x00, 0x7e, 0x0a] }
pub const SVC: [u8; 16] = uuid(1);
pub const NONCE_UUID: [u8; 16] = uuid(2);
pub const REQ_UUID: [u8; 16] = uuid(3);

fn get16(p: &[u8]) -> u16 { p[0] as u16 | (p[1] as u16) << 8 }

/// one connection's ATT state; handles 1..5
pub struct Conn {
    pub mtu: usize,
    pub key: [u8; 32],
    pub nonce: [u8; 16],
    queue: [u8; 256],
    qlen: usize,
    /// set by handle(): the request file's contents ("<ssid hex>\n<passphrase>\n"), or a rejection
    pub req: [u8; 160],
    pub req_len: usize,
    pub rejected: bool,
}

impl Conn {
    pub fn new(key: [u8; 32]) -> Self {
        Conn { mtu: 23, key, nonce: [0; 16], queue: [0; 256], qlen: 0, req: [0; 160], req_len: 0, rejected: false }
    }

    /// opens a request; the nonce is single-use either way (`rnd` refills it)
    fn open_req(&mut self, m: &[u8], rnd: &mut dyn FnMut(&mut [u8])) -> bool {
        let mut pt = [0u8; 256];
        let n = m.len();
        let ok = n >= 12 + 16 + 1 && n - 28 <= pt.len() && {
            let l = n - 28;
            pt[..l].copy_from_slice(&m[12..12 + l]);
            Aes256Gcm::new((&self.key).into())
                .decrypt_in_place_detached(Nonce::from_slice(&m[..12]), &self.nonce, &mut pt[..l], Tag::from_slice(&m[n - 16..]))
                .is_ok()
        };
        rnd(&mut self.nonce);
        if !ok { return false; }
        let (l, s) = (n - 28, pt[0] as usize);
        if s < 1 || s > 32 || l < 1 + s + 8 || l > 1 + s + 64 { return false; }
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut k = 0;
        for &c in &pt[1..1 + s] { self.req[k] = HEX[(c >> 4) as usize]; self.req[k + 1] = HEX[(c & 15) as usize]; k += 2; }
        self.req[k] = b'\n'; k += 1;
        let p = &pt[1 + s..l];
        self.req[k..k + p.len()].copy_from_slice(p); k += p.len();
        self.req[k] = b'\n'; k += 1;
        self.req_len = k;
        true
    }

    fn result(&mut self, o: &mut [u8], op: u8, m: &[u8], rnd: &mut dyn FnMut(&mut [u8])) -> usize {
        if !self.open_req(m, rnd) {
            self.rejected = true;
            return err_pdu(o, op, 5, 0x80);
        }
        o[0] = if op == 0x18 { 0x19 } else { 0x13 };
        1
    }

    /// one ATT PDU in, the response out (0: none)
    pub fn handle(&mut self, p: &[u8], o: &mut [u8], rnd: &mut dyn FnMut(&mut [u8])) -> usize {
        let n = p.len();
        if n == 0 { return 0; }
        let op = p[0];
        let s = if n >= 3 { get16(&p[1..]) } else { 0 };
        let e = if n >= 5 { get16(&p[3..]) } else { 0 };
        match op {
            0x02 if n >= 3 => { // Exchange MTU
                self.mtu = (s as usize).min(247);
                o[..3].copy_from_slice(&[0x03, 247, 0]);
                return 3;
            }
            0x10 => { // Read By Group Type: the one primary service
                if n == 7 && get16(&p[5..]) == 0x2800 && s <= 1 && e >= 1 {
                    o[..6].copy_from_slice(&[0x11, 20, 1, 0, 5, 0]);
                    o[6..22].copy_from_slice(&SVC);
                    return 22;
                }
                return err_pdu(o, op, s, 0x0A);
            }
            0x06 => { // Find By Type Value: primary service by UUID
                if n == 23 && get16(&p[5..]) == 0x2800 && p[7..23] == SVC && s <= 1 && e >= 1 {
                    o[..5].copy_from_slice(&[0x07, 1, 0, 5, 0]);
                    return 5;
                }
                return err_pdu(o, op, s, 0x0A);
            }
            0x08 => { // Read By Type: characteristic declarations
                let mut l = 2;
                o[0] = 0x09; o[1] = 21;
                if n == 7 && get16(&p[5..]) == 0x2803 {
                    for h in [2u16, 4] {
                        if h >= s && h <= e && l + 21 <= self.mtu {
                            o[l] = h as u8; o[l + 1] = 0;
                            l += 2 + decl(&mut o[l + 2..], h);
                        }
                    }
                }
                return if l > 2 { l } else { err_pdu(o, op, s, 0x0A) };
            }
            0x04 => { // Find Information: handles 1..5 and their 16-bit or 128-bit types
                let mut l = 0;
                let mut h = s.max(1);
                while h <= e && h <= 5 {
                    let (fmt, tl) = if h == 3 || h == 5 { (2u8, 16) } else { (1u8, 2) };
                    if l == 0 { o[0] = 0x05; o[1] = fmt; l = 2; }
                    if o[1] != fmt || l + 2 + tl > self.mtu { break; }
                    o[l] = h as u8; o[l + 1] = 0;
                    if fmt == 2 { o[l + 2..l + 18].copy_from_slice(if h == 3 { &NONCE_UUID } else { &REQ_UUID }); }
                    else { let t: u16 = if h == 1 { 0x2800 } else { 0x2803 }; o[l + 2] = t as u8; o[l + 3] = (t >> 8) as u8; }
                    l += 2 + tl;
                    h += 1;
                }
                return if l > 0 { l } else { err_pdu(o, op, s, 0x0A) };
            }
            0x0A | 0x0C if n >= 3 && (op == 0x0A || n >= 5) => { // Read, Read Blob
                let mut v = [0u8; 22];
                let off = if op == 0x0C { e as usize } else { 0 };
                let vl = match s {
                    1 => { v[..16].copy_from_slice(&SVC); 16 }
                    2 | 4 => decl(&mut v, s),
                    3 => { v[..16].copy_from_slice(&self.nonce); 16 }
                    5 => return err_pdu(o, op, s, 0x02),
                    _ => return err_pdu(o, op, s, 0x01),
                };
                if off > vl { return err_pdu(o, op, s, 0x07); }
                let k = (vl - off).min(self.mtu - 1);
                o[0] = op + 1;
                o[1..1 + k].copy_from_slice(&v[off..off + k]);
                return 1 + k;
            }
            0x12 if n >= 3 => { // Write Request
                if s != 5 { return err_pdu(o, op, s, 0x03); }
                return self.result(o, op, &p[3..], rnd);
            }
            0x16 if n >= 5 => { // Prepare Write (long write)
                if s != 5 { return err_pdu(o, op, s, 0x03); }
                if e as usize != self.qlen || self.qlen + n - 5 > self.queue.len() { return err_pdu(o, op, 5, 0x07); }
                self.queue[self.qlen..self.qlen + n - 5].copy_from_slice(&p[5..]);
                self.qlen += n - 5;
                o[0] = 0x17;
                o[1..n].copy_from_slice(&p[1..]);
                return n;
            }
            0x18 if n >= 2 => { // Execute Write
                let q = self.qlen;
                self.qlen = 0;
                if p[1] == 0 { o[0] = 0x19; return 1; }
                let mut m = [0u8; 256];
                m[..q].copy_from_slice(&self.queue[..q]);
                return self.result(o, op, &m[..q], rnd);
            }
            _ => {}
        }
        if op & 0x40 != 0 { return 0; } // commands: no response
        err_pdu(o, op, 0, 0x06)
    }
}

fn err_pdu(o: &mut [u8], req: u8, h: u16, code: u8) -> usize {
    o[..5].copy_from_slice(&[0x01, req, h as u8, (h >> 8) as u8, code]);
    5
}

/// declaration value of characteristic handle h (2 or 4)
fn decl(o: &mut [u8], h: u16) -> usize {
    o[0] = if h == 2 { 0x02 } else { 0x08 }; // read / write
    o[1] = h as u8 + 1; o[2] = 0;
    o[3..19].copy_from_slice(if h == 2 { &NONCE_UUID } else { &REQ_UUID });
    19
}

#[cfg(not(test))]
mod run {
    use super::*;
    use crate::sys;

    const AF_BT: usize = 31;
    const REQ: &[u8] = b"/run/wifi/req\0"; // read by the supervisor (rootfs/wifi)
    const REQ_TMP: &[u8] = b"/run/wifi/req.ble\0";

    fn log(m: &[u8]) { sys::kmsg(b"PO-BLE ", m); }

    /// mgmt (HCI_CHANNEL_CONTROL): the kernel owns the controller state. Status, or -errno.
    fn mgmt(fd: i32, op: u16, p: &[u8]) -> isize {
        let mut b = [0u8; 512];
        b[..6].copy_from_slice(&[op as u8, (op >> 8) as u8, 0, 0, p.len() as u8, (p.len() >> 8) as u8]); // index hci0
        b[6..6 + p.len()].copy_from_slice(p);
        let r = sys::write(fd, &b[..6 + p.len()]);
        if r < 0 { return r; }
        loop {
            let r = sys::read(fd, &mut b);
            if r < 0 { return r; }
            // Command Complete (1) or Status (2): event, index, len, opcode, status
            if r >= 9 && (b[0] == 1 || b[0] == 2) && get16(&b[6..]) == op { return b[8] as isize; }
        }
    }

    fn radio_off(fd: i32) {
        mgmt(fd, 0x003F, &[0]); // Remove Advertising (all)
        mgmt(fd, 0x0005, &[0]); // Set Powered: off
    }

    fn advertise() -> Result<i32, ()> {
        let fd = sys::socket(AF_BT, sys::SOCK_RAW | sys::SOCK_CLOEXEC, 1); // BTPROTO_HCI
        let a = [AF_BT as u8, 0, 0xff, 0xff, 3, 0]; // sockaddr_hci { family, dev = none, HCI_CHANNEL_CONTROL }
        if fd < 0 || sys::bind(fd, &a) < 0 { log(b"advertise: no mgmt socket"); return Err(()); }
        let mut addr = [0u8; 6];
        sys::getrandom(&mut addr);
        addr[5] |= 0xC0; // random static address
        let mut name = [0u8; 260];
        name[..10].copy_from_slice(b"PureOrange");
        let mut adv = [0u8; 29];
        adv[..13].copy_from_slice(&[1, 0x43, 0, 0, 0, 0, 0, 0, 0, 18, 0, 17, 0x07]);
        adv[13..].copy_from_slice(&SVC);
        // All while the controller is off. LE only, from a fresh random static address: a phone
        // or Mac bonded to the stock OS's public address would try its stale keys (macOS: "Peer
        // removed pairing information"), and the board is not trackable across recoveries.
        let steps: [(u16, &[u8]); 7] = [
            (0x000D, &[1]),  // Set LE
            (0x002A, &[0]),  // Set BR/EDR: off
            (0x002B, &addr), // Set Static Address
            (0x0009, &[0]),  // Set Bondable: off, nothing is stored
            (0x000F, &name), // Set Local Name
            (0x0005, &[1]),  // Set Powered
            (0x003E, &adv),  // Add Advertising: instance 1; connectable, discoverable, name in scan response
        ];
        for (op, p) in steps {
            if mgmt(fd, op, p) != 0 { log(b"advertise: mgmt command failed"); return Err(()); }
        }
        Ok(fd)
    }

    fn unhex(h: &[u8], k: &mut [u8; 32]) -> bool {
        fn v(c: u8) -> Option<u8> { match c { b'0'..=b'9' => Some(c - b'0'), b'a'..=b'f' => Some(c - b'a' + 10), b'A'..=b'F' => Some(c - b'A' + 10), _ => None } }
        if h.len() < 64 { return false; }
        for i in 0..32 {
            match (v(h[2 * i]), v(h[2 * i + 1])) { (Some(a), Some(b)) => k[i] = a << 4 | b, _ => return false }
        }
        true
    }

    fn hand_off(c: &Conn) -> bool {
        let fd = sys::open(REQ_TMP, sys::O_WRONLY | sys::O_CREAT | sys::O_TRUNC | sys::O_CLOEXEC, 0o600);
        if fd < 0 { return false; }
        let ok = sys::write_all(fd, &c.req[..c.req_len]);
        sys::close(fd);
        ok && sys::rename(REQ_TMP, REQ) == 0
    }

    pub fn main() -> i32 {
        let mut key = [0u8; 32];
        let mut h = [0u8; 80];
        let n = sys::read_file(b"/etc/ble.key\0", &mut h);
        if n < 64 { log(b"no key (/etc/ble.key)"); return 1; }
        if !unhex(&h[..n as usize], &mut key) { log(b"bad key"); return 1; }
        let sig = sys::signalfd(&[sys::SIGTERM, sys::SIGINT]);
        let Ok(mfd) = advertise() else { return 1 };
        log(b"advertising");
        // ATT fixed channel (cid 4). The address type must match the static address: L2CAP
        // matches fixed channels by it (BDADDR_LE_RANDOM)
        let a = [AF_BT as u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4, 0, 2, 0];
        let fd = sys::socket(AF_BT, sys::SOCK_SEQPACKET | sys::SOCK_CLOEXEC, 0); // BTPROTO_L2CAP
        if fd < 0 || sys::bind(fd, &a) < 0 || sys::listen(fd, 1) < 0 {
            log(b"serve: no L2CAP socket");
            radio_off(mfd);
            return 1;
        }
        let mut rnd = |b: &mut [u8]| sys::getrandom(b);
        let mut c = Conn::new(key);
        loop {
            if sys::poll_in(&[fd, sig], None) & 2 != 0 { break; }
            let cfd = sys::accept(fd);
            if cfd < 0 { continue; }
            c.mtu = 23; c.qlen = 0;
            sys::getrandom(&mut c.nonce);
            log(b"connected");
            let (mut i, mut o) = ([0u8; 512], [0u8; 512]);
            let mut stop = false;
            loop {
                // an idle client must not hold the only connection
                let r = sys::poll_in(&[cfd, sig], Some(60));
                if r & 2 != 0 { stop = true; break; }
                if r <= 0 { break; }
                let n = sys::read(cfd, &mut i);
                if n <= 0 { break; }
                c.req_len = 0; c.rejected = false;
                let mut k = c.handle(&i[..n as usize], &mut o, &mut rnd);
                if c.req_len > 0 && !hand_off(&c) { c.rejected = true; c.req_len = 0; k = k_err(&mut o, i[0]); }
                if c.rejected {
                    log(b"request rejected");
                    sys::sleep(2); // online guessing: at most one try per 2 s
                } else if c.req_len > 0 {
                    log(b"request accepted");
                }
                if k > 0 { sys::write(cfd, &o[..k]); }
            }
            sys::close(cfd);
            log(b"disconnected");
            if stop { break; }
        }
        radio_off(mfd);
        log(b"radio off");
        0
    }

    /// the request decrypted but could not be handed over: answer as a rejection
    fn k_err(o: &mut [u8], op: u8) -> usize { err_pdu(o, op, 5, 0x80) }
}
#[cfg(not(test))]
pub use run::main;

#[cfg(test)]
mod tests {
    //! A client session as Web Bluetooth runs it: discovery, MTU 23, nonce read, long write;
    //! then a replay and a wrong key must fail.
    use super::*;
    use std::io::Read;

    fn rnd(b: &mut [u8]) { std::fs::File::open("/dev/urandom").unwrap().read_exact(b).unwrap(); }

    fn seal(key: &[u8; 32], nonce: &[u8], ssid: &[u8], psk: &[u8]) -> Vec<u8> {
        let mut pt = vec![ssid.len() as u8];
        pt.extend_from_slice(ssid); pt.extend_from_slice(psk);
        let mut iv = [0u8; 12]; rnd(&mut iv);
        let tag = Aes256Gcm::new(key.into()).encrypt_in_place_detached(Nonce::from_slice(&iv), nonce, &mut pt).unwrap();
        [&iv[..], &pt, &tag].concat()
    }

    #[test]
    fn session() {
        let mut key = [0u8; 32]; rnd(&mut key);
        let mut c = Conn::new(key); rnd(&mut c.nonce);
        let mut r = |b: &mut [u8]| rnd(b);
        let mut o = [0u8; 512];
        let n = c.handle(&[0x10, 1, 0, 0xff, 0xff, 0x00, 0x28], &mut o, &mut r);
        assert!(n == 22 && o[0] == 0x11 && o[6..22] == SVC);
        let n = c.handle(&[0x08, 1, 0, 5, 0, 0x03, 0x28], &mut o, &mut r);
        assert!(n == 23 && o[0] == 0x09 && o[2] == 2); // MTU 23: one declaration per PDU
        c.handle(&[0x08, 3, 0, 5, 0, 0x03, 0x28], &mut o, &mut r);
        assert!(o[0] == 0x09 && o[2] == 4 && o[7..23] == REQ_UUID);
        c.handle(&[0x04, 4, 0, 5, 0], &mut o, &mut r);
        assert!(o[0] == 0x05 && o[1] == 1 && o[2] == 4);
        c.handle(&[0x04, 5, 0, 5, 0], &mut o, &mut r);
        assert!(o[0] == 0x05 && o[1] == 2 && o[4..20] == REQ_UUID);
        let n = c.handle(&[0x0A, 3, 0], &mut o, &mut r);
        assert!(n == 17 && o[0] == 0x0B);
        let nonce = o[1..17].to_vec();
        let m = seal(&key, &nonce, b"Home Net", b"pass+word 1");
        for off in (0..m.len()).step_by(18) { // 18 bytes per Prepare Write at MTU 23
            let k = (m.len() - off).min(18);
            let p = [&[0x16, 5, 0, off as u8, (off >> 8) as u8][..], &m[off..off + k]].concat();
            assert!(c.handle(&p, &mut o, &mut r) == 5 + k && o[0] == 0x17);
        }
        assert!(c.handle(&[0x18, 1], &mut o, &mut r) == 1 && o[0] == 0x19);
        assert_eq!(&c.req[..c.req_len], b"486f6d65204e6574\npass+word 1\n");
        // replay: the nonce was rotated
        c.req_len = 0;
        let w = [&[0x12, 5, 0][..], &m].concat();
        assert!(c.handle(&w, &mut o, &mut r) == 5 && o[0] == 0x01 && o[4] == 0x80 && c.rejected && c.req_len == 0);
        // wrong key, current nonce
        c.rejected = false;
        let m = seal(&[0; 32], &c.nonce.clone(), b"x", b"password");
        let w = [&[0x12, 5, 0][..], &m].concat();
        assert!(c.handle(&w, &mut o, &mut r) == 5 && o[4] == 0x80 && c.rejected && c.req_len == 0);
    }
}
