//! sshd: SSH server (ADR 0033 step 6), replaces dropbear. Only what this board's users need:
//! curve25519-sha256 (+ strict kex), ssh-ed25519 host and user keys, aes256-gcm@openssh.com,
//! public-key auth for root, one session channel per connection (exec, shell, pty), keepalive
//! replies, flow control. The host key file is dropbear's ed25519 format, so known_hosts holds.
//! ponytail: no rekey (a client KEXINIT ends the connection: OpenSSH rekeys AES-GCM only after
//! ~2^32 blocks), no port forwarding, no agent, no password, no RSA.
use aes_gcm::{aead::AeadInPlace, Aes256Gcm, KeyInit, Nonce, Tag};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use sha2::{Digest, Sha256};

pub const KEX: &[u8] = b"curve25519-sha256,curve25519-sha256@libssh.org,kex-strict-s-v00@openssh.com";
pub const HOSTKEY: &[u8] = b"ssh-ed25519";
pub const CIPHER: &[u8] = b"aes256-gcm@openssh.com";
pub const VERSION: &[u8] = b"SSH-2.0-PureOrange";

/// a reader over SSH wire data; every getter is bounds-checked
pub struct R<'a> { pub b: &'a [u8], pub i: usize }
impl<'a> R<'a> {
    pub fn new(b: &'a [u8]) -> Self { R { b, i: 0 } }
    pub fn u8(&mut self) -> Option<u8> { let v = *self.b.get(self.i)?; self.i += 1; Some(v) }
    pub fn u32(&mut self) -> Option<u32> {
        let s = self.b.get(self.i..self.i + 4)?;
        self.i += 4;
        Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
    }
    pub fn str(&mut self) -> Option<&'a [u8]> {
        let n = self.u32()? as usize;
        let s = self.b.get(self.i..self.i.checked_add(n)?)?;
        self.i += n;
        Some(s)
    }
}

/// a writer into a fixed buffer
pub struct W<'a> { pub b: &'a mut [u8], pub n: usize }
impl<'a> W<'a> {
    pub fn new(b: &'a mut [u8]) -> Self { W { b, n: 0 } }
    pub fn u8(&mut self, v: u8) -> &mut Self { self.b[self.n] = v; self.n += 1; self }
    pub fn u32(&mut self, v: u32) -> &mut Self { self.raw(&v.to_be_bytes()) }
    pub fn raw(&mut self, s: &[u8]) -> &mut Self { self.b[self.n..self.n + s.len()].copy_from_slice(s); self.n += s.len(); self }
    pub fn str(&mut self, s: &[u8]) -> &mut Self { self.u32(s.len() as u32).raw(s) }
}

/// a free slot, and fewer than half of all slots held by `ip`
fn admit(kids: &[(isize, [u8; 4])], ip: [u8; 4]) -> bool {
    kids.iter().any(|k| k.0 == 0) && kids.iter().filter(|k| k.0 != 0 && k.1 == ip).count() < kids.len() / 2
}

/// does a comma-separated name-list contain `name`
pub fn has(list: &[u8], name: &[u8]) -> bool { list.split(|&c| c == b',').any(|x| x == name) }

/// the 32-byte seed and public key of dropbear's ed25519 host key file
pub fn host_key(f: &[u8]) -> Option<([u8; 32], [u8; 32])> {
    let mut r = R::new(f);
    if r.str()? != HOSTKEY { return None; }
    let k = r.str()?;
    if k.len() != 64 { return None; }
    let (mut s, mut p) = ([0u8; 32], [0u8; 32]);
    s.copy_from_slice(&k[..32]);
    p.copy_from_slice(&k[32..]);
    if SigningKey::from_bytes(&s).verifying_key().to_bytes() != p { return None; }
    Some((s, p))
}

fn b64(s: &[u8], out: &mut [u8]) -> Option<usize> {
    let v = |c: u8| match c { b'A'..=b'Z' => Some(c - b'A'), b'a'..=b'z' => Some(c - b'a' + 26), b'0'..=b'9' => Some(c - b'0' + 52), b'+' => Some(62), b'/' => Some(63), _ => None };
    let (mut acc, mut bits, mut n) = (0u32, 0, 0);
    for &c in s {
        if c == b'=' { break; }
        acc = acc << 6 | v(c)? as u32;
        bits += 6;
        if bits >= 8 { bits -= 8; *out.get_mut(n)? = (acc >> bits) as u8; n += 1; }
    }
    Some(n)
}

/// is the ed25519 public key in authorized_keys? Lines with options (from=, command=) are skipped:
/// we would not enforce them
pub fn authorized(text: &[u8], key: &[u8; 32]) -> bool {
    for line in text.split(|&c| c == b'\n') {
        let mut f = line.split(|&c| c == b' ' || c == b'\t').filter(|x| !x.is_empty());
        if f.next() != Some(HOSTKEY) { continue; }
        let mut blob = [0u8; 64];
        let Some(n) = f.next().and_then(|b| b64(b, &mut blob)) else { continue };
        let mut r = R::new(&blob[..n]);
        if r.str() == Some(HOSTKEY) && r.str() == Some(&key[..]) && r.i == n { return true; }
    }
    false
}

/// a public key blob: string "ssh-ed25519", string key
pub fn key_blob<'a>(b: &'a mut [u8; 51], k: &[u8; 32]) -> &'a [u8] { W::new(&mut b[..]).str(HOSTKEY).str(k); &b[..] }

fn h_str(h: &mut Sha256, s: &[u8]) { h.update((s.len() as u32).to_be_bytes()); h.update(s); }
fn h_mpint(h: &mut Sha256, k: &[u8; 32]) {
    let z = k.iter().position(|&c| c != 0).unwrap_or(32);
    let k = &k[z..];
    let pad = !k.is_empty() && k[0] & 0x80 != 0;
    h.update(((k.len() + pad as usize) as u32).to_be_bytes());
    if pad { h.update([0u8]); }
    h.update(k);
}

/// exchange hash H of curve25519-sha256 (RFC 8731): V_C, V_S, I_C, I_S, K_S, Q_C, Q_S, mpint K
pub fn exchange_hash(vc: &[u8], vs: &[u8], ic: &[u8], is: &[u8], ks: &[u8], qc: &[u8], qs: &[u8], k: &[u8; 32]) -> [u8; 32] {
    let mut h = Sha256::new();
    for s in [vc, vs, ic, is, ks, qc, qs] { h_str(&mut h, s); }
    h_mpint(&mut h, k);
    h.finalize().into()
}

/// key material: HASH(K || H || letter || session_id)
pub fn derive(k: &[u8; 32], h: &[u8; 32], letter: u8, sid: &[u8; 32]) -> [u8; 32] {
    let mut d = Sha256::new();
    h_mpint(&mut d, k);
    d.update(h);
    d.update([letter]);
    d.update(sid);
    d.finalize().into()
}

/// aes256-gcm@openssh.com for one direction: the length is authenticated data, the nonce's
/// last 8 bytes count packets
pub struct Gcm { c: Aes256Gcm, iv: [u8; 12] }
impl Gcm {
    pub fn new(key: &[u8; 32], iv: &[u8; 32]) -> Gcm {
        let mut v = [0u8; 12];
        v.copy_from_slice(&iv[..12]);
        Gcm { c: Aes256Gcm::new(key.into()), iv: v }
    }
    fn step(&mut self) {
        let mut c = [0u8; 8];
        c.copy_from_slice(&self.iv[4..]);
        self.iv[4..].copy_from_slice(&u64::from_be_bytes(c).wrapping_add(1).to_be_bytes());
    }
    /// p = length (4) || body; body encrypted in place, tag returned
    pub fn seal(&mut self, p: &mut [u8]) -> [u8; 16] {
        let (len, body) = p.split_at_mut(4);
        let t = self.c.encrypt_in_place_detached(Nonce::from_slice(&self.iv), len, body).unwrap(); // only fails on > 64 GB
        self.step();
        t.into()
    }
    pub fn open(&mut self, p: &mut [u8], tag: &[u8]) -> bool {
        let (len, body) = p.split_at_mut(4);
        let ok = self.c.decrypt_in_place_detached(Nonce::from_slice(&self.iv), len, body, Tag::from_slice(tag)).is_ok();
        self.step();
        ok
    }
}

/// what the client signs for public-key auth (RFC 4252 7)
pub fn auth_data<'a>(b: &'a mut [u8], sid: &[u8; 32], user: &[u8], service: &[u8], blob: &[u8]) -> &'a [u8] {
    let mut w = W::new(b);
    w.str(sid).u8(50).str(user).str(service).str(b"publickey").u8(1).str(HOSTKEY).str(blob);
    let n = w.n;
    &b[..n]
}

/// verify an ssh-ed25519 signature blob (string alg, string sig) by `key` over `msg`
pub fn verify(key: &[u8; 32], sig: &[u8], msg: &[u8]) -> bool {
    let mut r = R::new(sig);
    if r.str() != Some(HOSTKEY) { return false; }
    let Some(s) = r.str() else { return false };
    let (Ok(k), Ok(s)) = (VerifyingKey::from_bytes(key), <[u8; 64]>::try_from(s)) else { return false };
    k.verify_strict(msg, &Signature::from_bytes(&s)).is_ok()
}

/// our signature blob over H
pub fn sign(seed: &[u8; 32], h: &[u8; 32], out: &mut [u8; 83]) {
    let s = SigningKey::from_bytes(seed).sign(h).to_bytes();
    let mut w = W::new(out);
    w.str(HOSTKEY).str(&s);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn admit_caps_one_source() {
        let a = [10, 0, 0, 1];
        let mut k = [(0isize, [0u8; 4]); 8];
        for i in 0..4 { assert!(admit(&k, a)); k[i] = (i as isize + 1, a); }
        assert!(!admit(&k, a));             // half the slots: no more for this source
        assert!(admit(&k, [10, 0, 0, 2]));  // another host still gets in
        for i in 4..8 { k[i] = (i as isize + 1, [10, 0, 0, i as u8]); }
        assert!(!admit(&k, [10, 0, 0, 9])); // all slots taken
    }
    #[test]
    fn reader_bounds() {
        let b = [0, 0, 0, 5, b'a'];
        assert_eq!(R::new(&b).str(), None);
        let b = [0xff, 0xff, 0xff, 0xff];
        assert_eq!(R::new(&b).str(), None);
        assert!(has(b"a,curve25519-sha256,b", b"curve25519-sha256") && !has(b"curve25519-sha2", b"curve25519-sha256"));
    }
    #[test]
    fn keys_and_auth() {
        let seed = [7u8; 32];
        let p = SigningKey::from_bytes(&seed).verifying_key().to_bytes();
        let mut f = [0u8; 83];
        { let mut w = W::new(&mut f); let mut k = [0u8; 64]; k[..32].copy_from_slice(&seed); k[32..].copy_from_slice(&p); w.str(HOSTKEY).str(&k); }
        assert_eq!(host_key(&f), Some((seed, p)));
        f[82] ^= 1; // public half does not match the seed
        assert_eq!(host_key(&f), None);
        for n in 0..83 { let _ = host_key(&f[..n]); }
        // authorized_keys line for p, as ssh-keygen writes it
        let mut blob = [0u8; 51];
        key_blob(&mut blob, &p);
        const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut line = std::vec::Vec::from(&b"ssh-ed25519 "[..]);
        for c in blob.chunks(3) {
            let v = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
            for i in 0..4 { line.push(if i <= c.len() { T[(v >> (18 - 6 * i) & 63) as usize] } else { b'=' }); }
        }
        line.extend_from_slice(b" me@mac\n");
        assert!(authorized(&line, &p));
        assert!(!authorized(&line, &[1; 32]));
        let mut opt = std::vec::Vec::from(&b"command=\"true\" "[..]);
        opt.extend_from_slice(&line);
        assert!(!authorized(&opt, &p)); // options are not enforced, so the line does not count
        // a signature over the auth data verifies; one bit flipped does not
        let sid = [3u8; 32];
        let mut d = [0u8; 256];
        let msg = auth_data(&mut d, &sid, b"root", b"ssh-connection", &blob).to_vec();
        let s = SigningKey::from_bytes(&seed).sign(&msg).to_bytes();
        let mut sb = [0u8; 83];
        W::new(&mut sb).str(HOSTKEY).str(&s);
        assert!(verify(&p, &sb, &msg));
        sb[50] ^= 1;
        assert!(!verify(&p, &sb, &msg));
        for n in 0..83 { let _ = verify(&p, &sb[..n], &msg); }
    }
    #[test]
    fn gcm_roundtrip_and_tamper() {
        let (k, iv) = ([1u8; 32], [2u8; 32]);
        let (mut a, mut b) = (Gcm::new(&k, &iv), Gcm::new(&k, &iv));
        for i in 0..3u8 {
            let mut p = [0, 0, 0, 16, 4, 21, i, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
            let t = a.seal(&mut p);
            let mut q = p;
            assert!(b.open(&mut q, &t));
            assert_eq!(q[5..7], [21, i]);
        }
        let mut p = [0, 0, 0, 16, 4, 21, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let t = a.seal(&mut p);
        p[0] ^= 1; // the length is authenticated
        assert!(!b.open(&mut p, &t));
    }
    #[test]
    fn mpint() {
        let mut h1 = Sha256::new();
        h_mpint(&mut h1, &[0x80; 32]);
        let mut h2 = Sha256::new();
        h2.update([0, 0, 0, 33, 0]);
        h2.update([0x80; 32]);
        assert_eq!(h1.finalize(), h2.finalize());
    }
}

#[cfg(not(test))]
mod run {
    use super::*;
    use crate::sys::{self, sys};

    const LWIN: usize = 1 << 18; // our receive window: bounds what waits for the child's stdin
    const MAXP: usize = 35000;

    fn log(m: &[u8]) { sys::kmsg(b"PO-SSH ", m); }

    struct Conn {
        fd: i32,
        ib: [u8; MAXP + 64], il: usize,           // bytes from the socket, not yet a packet
        pk: [u8; MAXP], pl: usize,                // the current packet's payload
        ob: [u8; MAXP + 64],
        cin: Option<Gcm>, cout: Option<Gcm>,
        deadline: u64,                            // before auth: give up at this time
    }

    impl Conn {
        fn send(&mut self, payload: &[u8]) {
            self.ob[5..5 + payload.len()].copy_from_slice(payload);
            self.frame(payload.len());
        }

        /// pad, encrypt and write the payload already at ob[5..5 + plen]
        fn frame(&mut self, plen: usize) {
            let blk = if self.cout.is_some() { 16 } else { 8 };
            let head = if self.cout.is_some() { 1 } else { 5 }; // gcm: the length is not padded
            let mut pad = blk - (head + plen) % blk;
            if pad < 4 { pad += blk; }
            let len = 1 + plen + pad;
            let o = &mut self.ob;
            o[..4].copy_from_slice(&(len as u32).to_be_bytes());
            o[4] = pad as u8;
            o[5 + plen..4 + len].fill(0);
            let mut n = 4 + len;
            if let Some(g) = &mut self.cout {
                let t = g.seal(&mut o[..n]);
                o[n..n + 16].copy_from_slice(&t);
                n += 16;
            }
            if !sys::write_all(self.fd, &o[..n]) { sys::exit(0); }
        }

        /// CHANNEL_DATA (or EXTENDED_DATA stderr) read from fd straight into the packet; read()'s result
        fn send_from(&mut self, fd: i32, chan: u32, ext: bool, max: usize) -> isize {
            let h = if ext { 13 } else { 9 }; // type, channel, [data type], string length
            let k = sys::read(fd, &mut self.ob[5 + h..5 + h + max]);
            if k <= 0 { return k; }
            let o = &mut self.ob;
            o[5] = if ext { 95 } else { 94 };
            o[6..10].copy_from_slice(&chan.to_be_bytes());
            if ext { o[10..14].copy_from_slice(&1u32.to_be_bytes()); }
            o[h + 1..h + 5].copy_from_slice(&(k as u32).to_be_bytes());
            self.frame(h + k as usize);
            k
        }

        /// the next complete packet into pk; None when more socket data is needed
        fn parse(&mut self) -> Option<()> {
            if self.il < 4 { return None; }
            let len = u32::from_be_bytes([self.ib[0], self.ib[1], self.ib[2], self.ib[3]]) as usize;
            let tag = if self.cin.is_some() { 16 } else { 0 };
            if len < 5 || len > MAXP || (self.cin.is_some() && len % 16 != 0) { sys::exit(0); }
            if self.il < 4 + len + tag { return None; }
            if let Some(g) = &mut self.cin {
                let (p, t) = self.ib.split_at_mut(4 + len);
                if !g.open(p, &t[..16]) { log(b"bad packet tag"); sys::exit(0); }
            }
            let pad = self.ib[4] as usize;
            if pad + 1 > len { sys::exit(0); }
            self.pl = len - 1 - pad;
            self.pk[..self.pl].copy_from_slice(&self.ib[5..5 + self.pl]);
            let used = 4 + len + tag;
            self.ib.copy_within(used..self.il, 0);
            self.il -= used;
            Some(())
        }

        fn fill(&mut self) {
            let left = self.deadline.saturating_sub(sys::now());
            if self.deadline != 0 && (left == 0 || sys::poll_in(&[self.fd], Some(left)) <= 0) { sys::exit(0); }
            let n = sys::read(self.fd, &mut self.ib[self.il..]);
            if n <= 0 { sys::exit(0); }
            self.il += n as usize;
        }

        /// blocking: the next packet that is not IGNORE/DEBUG/UNIMPLEMENTED
        fn recv(&mut self) -> &[u8] {
            loop {
                while self.parse().is_none() { self.fill(); }
                if self.pl > 0 && !matches!(self.pk[0], 2 | 3 | 4) { return &self.pk[..self.pl]; }
            }
        }
    }

    pub fn main(argv: &[&[u8]]) -> i32 {
        let port = argv.get(1).map_or(22, |a| sys::num(a)) as u16;
        let hk = argv.get(2).copied().unwrap_or(b"/etc/dropbear/dropbear_ed25519_host_key\0");
        let ak = argv.get(3).copied().unwrap_or(b"/root/.ssh/authorized_keys\0");
        let mut f = [0u8; 128];
        let n = sys::read_file(hk, &mut f);
        let Some((seed, pubk)) = host_key(&f[..n.max(0) as usize]) else { log(b"no host key"); return 1 };
        f.fill(0);
        let l = sys::socket(2, 1 | sys::SOCK_CLOEXEC, 0); // AF_INET, SOCK_STREAM
        let one = 1u32;
        sys!(208, l, 1, 2, &one as *const u32, 4); // SO_REUSEADDR
        // TCP_NODELAY (inherited by accepted sockets): each frame is one write, and Nagle held
        // a small one back until the client's delayed ACK, during the handshake (ADR 0039)
        sys!(208, l, 6, 1, &one as *const u32, 4);
        let mut sa = [0u8; 16];
        sa[..4].copy_from_slice(&[2, 0, (port >> 8) as u8, port as u8]);
        if sys::bind(l, &sa) < 0 || sys::listen(l, 64) < 0 { log(b"cannot listen"); return 1; }
        let sig = sys::signalfd(&[17, sys::SIGTERM]); // SIGCHLD
        // live sessions: child pid and peer IPv4. One source gets at most half the slots, so a
        // single LAN host holding pre-auth connections cannot lock the owner out (ADR 0046)
        let mut kids = [(0isize, [0u8; 4]); 8];
        loop {
            let w = sys::poll_in(&[l, sig], None);
            if w > 0 && w & 2 != 0 {
                let mut si = [0u8; 128];
                while sys::read(sig, &mut si) > 0 {
                    if si[0] == sys::SIGTERM as u8 { return 0; }
                }
                loop { // wait4(-1, WNOHANG)
                    let p = sys!(260, -1isize, 0, 1, 0);
                    if p <= 0 { break; }
                    for k in kids.iter_mut() { if k.0 == p { k.0 = 0; } }
                }
            }
            if w <= 0 || w & 1 == 0 { continue; }
            let mut pa = [0u8; 16];
            let mut pl = 16u32;
            let c = sys!(242, l, pa.as_mut_ptr(), &mut pl as *mut u32, sys::O_CLOEXEC) as i32;
            if c < 0 { continue; }
            let ip = [pa[4], pa[5], pa[6], pa[7]];
            if !admit(&kids, ip) { sys::close(c); continue; }
            let pid = sys!(220, 17, 0, 0, 0, 0);
            if pid == 0 {
                sys::close(l);
                sys::close(sig);
                session(c, &seed, &pubk, ak, &pa[4..8]);
                sys::exit(0);
            }
            if pid > 0 { if let Some(k) = kids.iter_mut().find(|k| k.0 == 0) { *k = (pid, ip); } }
            sys::close(c);
        }
    }

    fn session(fd: i32, seed: &[u8; 32], pubk: &[u8; 32], ak: &[u8], peer: &[u8]) {
        // the parser runs here, in a child: a bug ends this connection, not the listener
        let mut c = Conn { fd, ib: [0; MAXP + 64], il: 0, pk: [0; MAXP], pl: 0, ob: [0; MAXP + 64], cin: None, cout: None, deadline: sys::now() + 30 };
        let mut vs = [0u8; 20];
        vs[..VERSION.len()].copy_from_slice(VERSION);
        vs[VERSION.len()..VERSION.len() + 2].copy_from_slice(b"\r\n");
        sys::write_all(fd, &vs[..VERSION.len() + 2]); // one segment
        // client version line (other lines before it are allowed)
        let mut vc = [0u8; 256];
        let vcl;
        loop {
            c.fill();
            let Some(e) = c.ib[..c.il].iter().position(|&x| x == b'\n') else { if c.il > 250 { return; } continue };
            let line = &c.ib[..e];
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            let take = line.starts_with(b"SSH-2.0-") && line.len() < 256;
            if take { vc[..line.len()].copy_from_slice(line); }
            let n = line.len();
            c.ib.copy_within(e + 1..c.il, 0);
            c.il -= e + 1;
            if take { vcl = n; break; }
        }
        // KEXINIT
        let mut is = [0u8; 512];
        let isl = {
            let mut cookie = [0u8; 16];
            sys::getrandom(&mut cookie);
            let mut w = W::new(&mut is);
            w.u8(20).raw(&cookie).str(KEX).str(HOSTKEY).str(CIPHER).str(CIPHER).str(b"hmac-sha2-256").str(b"hmac-sha2-256")
                .str(b"none").str(b"none").str(b"").str(b"").u8(0).u32(0);
            w.n
        };
        c.send(&is[..isl]);
        let mut ic = [0u8; 2048];
        let icl;
        {
            let p = c.recv();
            if p[0] != 20 || p.len() > ic.len() { return; }
            icl = p.len();
            ic[..icl].copy_from_slice(p);
            let mut r = R::new(&ic[17..icl]);
            let (Some(kex), Some(hkl), Some(c2s), Some(s2c)) = (r.str(), r.str(), r.str(), r.str()) else { return };
            let (_, _, Some(z1), Some(z2)) = (r.str(), r.str(), r.str(), r.str()) else { return };
            if !(has(kex, b"curve25519-sha256") || has(kex, b"curve25519-sha256@libssh.org")) || !has(hkl, HOSTKEY)
                || !has(c2s, CIPHER) || !has(s2c, CIPHER) || !has(z1, b"none") || !has(z2, b"none") {
                log(b"no common algorithms");
                return;
            }
        }
        // ECDH
        let p = c.recv();
        let mut r = R::new(&p[1..]);
        let qc = match (p[0], r.str()) { (30, Some(q)) if q.len() == 32 => <[u8; 32]>::try_from(q).unwrap(), _ => return };
        let mut e = [0u8; 32];
        sys::getrandom(&mut e);
        let qs = x25519_dalek::x25519(e, x25519_dalek::X25519_BASEPOINT_BYTES);
        let k = x25519_dalek::x25519(e, qc);
        e.fill(0);
        if k == [0; 32] { return; }
        let mut ksb = [0u8; 51];
        let ks = key_blob(&mut ksb, pubk);
        let h = exchange_hash(&vc[..vcl], VERSION, &ic[..icl], &is[..isl], ks, &qc, &qs, &k);
        let sid = h;
        let mut sig = [0u8; 83];
        sign(seed, &h, &mut sig);
        let mut m = [0u8; 256];
        let n = { let mut w = W::new(&mut m); w.u8(31).str(ks).str(&qs).str(&sig); w.n };
        c.send(&m[..n]);
        c.send(&[21]); // NEWKEYS
        c.cout = Some(Gcm::new(&derive(&k, &h, b'D', &sid), &derive(&k, &h, b'B', &sid)));
        if c.recv() != &[21u8][..] { return; }
        c.cin = Some(Gcm::new(&derive(&k, &h, b'C', &sid), &derive(&k, &h, b'A', &sid)));
        // strict kex: sequence numbers restart here; we never use them (AEAD), nothing to do
        let p = c.recv();
        if p[0] != 5 || R::new(&p[1..]).str() != Some(&b"ssh-userauth"[..]) { return; }
        let n = { let mut w = W::new(&mut m); w.u8(6).str(b"ssh-userauth"); w.n };
        c.send(&m[..n]);
        // public-key auth for root, at most 20 requests, within the 30 s deadline
        let mut text = [0u8; 4096];
        let tn = sys::read_file(ak, &mut text).max(0) as usize;
        let mut ok = false;
        for _ in 0..20 {
            let p = c.recv();
            if p[0] != 50 { return; }
            let p = &c.pk[..c.pl];
            let mut r = R::new(&p[1..]);
            let (Some(user), Some(service), Some(method)) = (r.str(), r.str(), r.str()) else { return };
            let mut answer = 51u8;
            let mut blobk = [0u8; 32];
            if method == b"publickey" && user == b"root" && service == b"ssh-connection" {
                let (Some(has_sig), Some(alg), Some(blob)) = (r.u8(), r.str(), r.str()) else { return };
                let mut br = R::new(blob);
                if alg == HOSTKEY && br.str() == Some(HOSTKEY) {
                    if let Some(kb) = br.str().filter(|k| k.len() == 32) {
                        blobk.copy_from_slice(kb);
                        if authorized(&text[..tn], &blobk) {
                            if has_sig == 0 { answer = 60; }
                            else if let Some(s) = r.str() {
                                let mut d = [0u8; 256];
                                let mut bb = [0u8; 51];
                                let msg = auth_data(&mut d, &sid, b"root", b"ssh-connection", key_blob(&mut bb, &blobk));
                                if verify(&blobk, s, msg) { answer = 52; }
                            }
                        }
                    }
                }
            }
            let n = match answer {
                60 => { let mut bb = [0u8; 51]; let b = key_blob(&mut bb, &blobk); let mut w = W::new(&mut m); w.u8(60).str(HOSTKEY).str(b); w.n }
                52 => 1,
                _ => { let mut w = W::new(&mut m); w.u8(51).str(b"publickey").u8(0); w.n }
            };
            if answer == 52 { m[0] = 52; }
            c.send(&m[..n]);
            if answer == 52 { ok = true; break; }
        }
        if !ok { log(b"auth failed"); return; }
        let mut a = [0u8; 15];
        let mut an = 0;
        for (i, &x) in peer.iter().enumerate() {
            if i > 0 { a[an] = b'.'; an += 1; }
            for (d, z) in [(100, x >= 100), (10, x >= 10), (1, true)] { if z { a[an] = b'0' + x / d % 10; an += 1; } }
        }
        let mut lm = [0u8; 40];
        let ln = { let mut w = W::new(&mut lm); w.raw(b"login root from ").raw(&a[..an]); w.n };
        log(&lm[..ln]);
        c.deadline = 0;
        channel(&mut c);
    }

    struct Child { pid: isize, inp: i32, out: i32, err: i32, status: Option<u32> }

    fn spawn(cmd: Option<&[u8]>, pty: Option<(i32, [u8; 16])>, term: &[u8]) -> Option<Child> {
        let mut p = [[-1i32; 2]; 3];
        if pty.is_none() { for q in p.iter_mut() { if sys!(59, q.as_mut_ptr(), sys::O_CLOEXEC) < 0 { return None; } } }
        let mut c0 = [0u8; 4096];
        let (argv0, carg): (&[u8], &[u8]) = match cmd {
            Some(s) if s.len() < 4000 => { c0[..s.len()].copy_from_slice(s); (b"sh\0", &c0[..s.len() + 1]) }
            Some(_) => return None,
            None => (b"-sh\0", b""),
        };
        let mut t = [0u8; 64];
        let tl = term.len().min(58);
        t[..5].copy_from_slice(b"TERM=");
        t[5..5 + tl].copy_from_slice(&term[..tl]);
        let env: [*const u8; 7] = [b"HOME=/root\0".as_ptr(), b"USER=root\0".as_ptr(), b"LOGNAME=root\0".as_ptr(), b"SHELL=/bin/sh\0".as_ptr(),
            b"PATH=/usr/sbin:/usr/bin:/sbin:/bin\0".as_ptr(), if tl > 0 { t.as_ptr() } else { core::ptr::null() }, core::ptr::null()];
        let argv: [*const u8; 4] = [argv0.as_ptr(), if cmd.is_some() { b"-c\0".as_ptr() } else { core::ptr::null() },
            if cmd.is_some() { carg.as_ptr() } else { core::ptr::null() }, core::ptr::null()];
        let pid = sys!(220, 17, 0, 0, 0, 0);
        if pid == 0 {
            let z = 0u64;
            sys!(135, 2, &z as *const u64, 0, 8); // unblock SIGCHLD for the shell
            sys!(157); // setsid
            if let Some((_, path)) = pty {
                let s = sys::open(&path, 2, 0); // the slave becomes the controlling terminal
                sys!(29, s, 0x540E, 0);
                for i in 0..3 { sys!(24, s, i, 0); }
            } else {
                sys!(24, p[0][0], 0, 0);
                sys!(24, p[1][1], 1, 0);
                sys!(24, p[2][1], 2, 0);
            }
            sys!(49, b"/root\0".as_ptr());
            sys!(221, b"/bin/sh\0".as_ptr(), argv.as_ptr(), env.as_ptr());
            sys::exit(127);
        }
        if pid < 0 { return None; }
        let nb = |fd: i32| { sys!(25, fd, 4, 0o4000); fd }; // F_SETFL O_NONBLOCK
        Some(match pty {
            Some((m, _)) => Child { pid, inp: nb(m), out: m, err: -1, status: None },
            None => {
                sys::close(p[0][0]); sys::close(p[1][1]); sys::close(p[2][1]);
                Child { pid, inp: nb(p[0][1]), out: nb(p[1][0]), err: nb(p[2][0]), status: None }
            }
        })
    }

    fn winsize(fd: i32, cols: u32, rows: u32) {
        let ws = [rows as u16, cols as u16, 0, 0];
        sys!(29, fd, 0x5414, ws.as_ptr()); // TIOCSWINSZ
    }

    fn channel(c: &mut Conn) {
        let sig = sys::signalfd(&[17]); // SIGCHLD of the shell
        let mut m = [0u8; 512];
        let (mut theirs, mut open) = (0u32, false);
        let (mut rwin, mut rmax) = (0usize, 0usize);
        let mut child: Option<Child> = None;
        let mut pty: Option<(i32, [u8; 16])> = None;
        let mut term = [0u8; 64];
        let mut terml = 0;
        let mut pend = [0u8; LWIN];
        let (mut ps, mut pe, mut consumed) = (0usize, 0usize, 0usize);
        let (mut eof_in, mut done) = (false, false);
        loop {
            // finished: exit status, EOF, CLOSE (then wait for the client's CLOSE)
            if let Some(ch) = &child {
                if !done && ch.status.is_some() && ch.out < 0 && ch.err < 0 {
                    let st = ch.status.unwrap();
                    let n = { let mut w = W::new(&mut m); w.u8(98).u32(theirs).str(b"exit-status").u8(0).u32(st); w.n };
                    c.send(&m[..n]);
                    let n = { let mut w = W::new(&mut m); w.u8(96).u32(theirs); w.n };
                    c.send(&m[..n]);
                    let n = { let mut w = W::new(&mut m); w.u8(97).u32(theirs); w.n };
                    c.send(&m[..n]);
                    done = true;
                }
            }
            let mut fds = [0u64; 5];
            let mut nf = 0;
            let mut add = |fd: i32, ev: u64| { fds[nf] = (fd as u32 as u64) | (ev << 32); nf += 1; };
            let room = LWIN - (pe - ps) > MAXP;
            add(if room { c.fd } else { -1 }, 1);
            add(sig, 1);
            let ch = child.as_ref();
            let can = rwin > 0 && !done;
            add(ch.map_or(-1, |x| if can { x.out } else { -1 }), 1);
            add(ch.map_or(-1, |x| if can { x.err } else { -1 }), 1);
            add(ch.map_or(-1, |x| if pe > ps { x.inp } else { -1 }), 4);
            // the socket may still hold whole packets from the last read
            let timeout = [0u64, 0];
            let ready = c.parse_pending();
            let r = sys!(73, fds.as_mut_ptr(), nf, if ready { timeout.as_ptr() } else { core::ptr::null() }, 0, 8);
            if r < 0 { continue; }
            let rev = |i: usize| fds[i] >> 48 != 0;
            if rev(1) {
                let mut si = [0u8; 128];
                while sys::read(sig, &mut si) > 0 {}
                if let Some(ch) = &mut child {
                    let mut st = 0i32;
                    if sys!(260, ch.pid, &mut st as *mut i32, 1, 0) == ch.pid {
                        ch.status = Some(if st & 0x7f == 0 { (st >> 8 & 0xff) as u32 } else { 128 + (st & 0x7f) as u32 });
                        if pty.is_some() && ch.out >= 0 {
                            // drain what the shell left in the terminal, then close it
                            while rwin > 0 {
                                let k = c.send_from(ch.out, theirs, false, rwin.min(rmax).min(32768));
                                if k <= 0 { break; }
                                rwin -= k as usize;
                            }
                            sys::close(ch.out); ch.out = -1; ch.inp = -1;
                        }
                    }
                }
            }
            for (i, ext) in [(2usize, false), (3, true)] {
                if !rev(i) { continue; }
                let Some(ch) = &mut child else { continue };
                let fd = if ext { ch.err } else { ch.out };
                let k = c.send_from(fd, theirs, ext, rwin.min(rmax).min(32768));
                if k > 0 {
                    rwin -= k as usize;
                } else if k == 0 || k != -11 { // EOF, or EIO from a closed terminal
                    sys::close(fd);
                    if ext { ch.err = -1 } else { ch.out = -1; if pty.is_some() { ch.inp = -1; } }
                }
            }
            if rev(4) {
                if let Some(ch) = &child {
                    let k = sys::write(ch.inp, &pend[ps..pe]);
                    if k > 0 { ps += k as usize; consumed += k as usize; }
                    if ps == pe { ps = 0; pe = 0; }
                    if consumed >= LWIN / 2 {
                        let n = { let mut w = W::new(&mut m); w.u8(93).u32(theirs).u32(consumed as u32); w.n };
                        c.send(&m[..n]);
                        consumed = 0;
                    }
                }
            }
            if let Some(ch) = &mut child {
                if eof_in && ps == pe && ch.inp >= 0 && pty.is_none() { sys::close(ch.inp); ch.inp = -1; }
            }
            if !(rev(0) || ready) { continue; }
            if rev(0) {
                let n = sys::read(c.fd, &mut c.ib[c.il..]);
                if n <= 0 { if let Some(ch) = &child { sys!(129, -ch.pid, 1); } return; } // SIGHUP to the session
                c.il += n as usize;
            }
            while c.parse().is_some() {
                let p = &c.pk[..c.pl];
                if p.is_empty() { continue; }
                let mut r = R::new(&p[1..]);
                match p[0] {
                    1 => { if let Some(ch) = &child { sys!(129, -ch.pid, 1); } return; }
                    2 | 3 | 4 => {}
                    20 => { log(b"rekey not supported"); return; }
                    80 => { // global request: keepalive@openssh.com and others
                        let (_, want) = (r.str(), r.u8());
                        if want == Some(1) { c.send(&[82]); }
                    }
                    90 => {
                        let (Some(ty), Some(s), Some(win), Some(mx)) = (r.str(), r.u32(), r.u32(), r.u32()) else { return };
                        let n = if open || ty != b"session" {
                            let mut w = W::new(&mut m); w.u8(92).u32(s).u32(1).str(b"").str(b""); w.n
                        } else {
                            open = true; theirs = s; rwin = win as usize; rmax = (mx as usize).min(32768);
                            let mut w = W::new(&mut m); w.u8(91).u32(s).u32(0).u32(LWIN as u32).u32(32768); w.n
                        };
                        c.send(&m[..n]);
                    }
                    93 => { if let (Some(_), Some(a)) = (r.u32(), r.u32()) { rwin = rwin.saturating_add(a as usize).min(u32::MAX as usize); } }
                    94 => {
                        let (Some(_), Some(d)) = (r.u32(), r.str()) else { return };
                        if child.is_none() || pe + d.len() > LWIN { return; } // the client overran our window
                        pend[pe..pe + d.len()].copy_from_slice(d);
                        pe += d.len();
                    }
                    96 => eof_in = true,
                    97 => { if !done { let n = { let mut w = W::new(&mut m); w.u8(97).u32(theirs); w.n }; c.send(&m[..n]); } if let Some(ch) = &child { sys!(129, -ch.pid, 1); } return; }
                    98 => {
                        let (Some(_), Some(ty), Some(want)) = (r.u32(), r.str(), r.u8()) else { return };
                        let mut ok = false;
                        match ty {
                            b"pty-req" if child.is_none() && pty.is_none() => {
                                let (Some(t), Some(cols), Some(rows)) = (r.str(), r.u32(), r.u32()) else { return };
                                terml = t.len().min(58);
                                term[..terml].copy_from_slice(&t[..terml]);
                                let mfd = sys::open(b"/dev/ptmx\0", 2 | 0o400 | sys::O_CLOEXEC, 0); // O_RDWR O_NOCTTY
                                let (zero, mut n) = (0i32, 0u32);
                                if mfd >= 0 && sys!(29, mfd, 0x40045431, &zero as *const i32) == 0 && sys!(29, mfd, 0x80045430, &mut n as *mut u32) == 0 {
                                    let mut path = [0u8; 16];
                                    let mut w = W::new(&mut path);
                                    w.raw(b"/dev/pts/");
                                    if n >= 100 { w.u8(b'0' + (n / 100 % 10) as u8); }
                                    if n >= 10 { w.u8(b'0' + (n / 10 % 10) as u8); }
                                    w.u8(b'0' + (n % 10) as u8);
                                    winsize(mfd, cols, rows);
                                    pty = Some((mfd, path));
                                    ok = true;
                                }
                            }
                            b"window-change" => { if let (Some((fd, _)), Some(cols), Some(rows)) = (pty, r.u32(), r.u32()) { winsize(fd, cols, rows); } }
                            b"exec" | b"shell" if child.is_none() => {
                                let cmd = if ty == b"exec" { match r.str() { Some(s) => Some(s), None => return } } else { None };
                                let mut cb = [0u8; 4096];
                                let cmd = cmd.map(|s| { let l = s.len().min(4095); cb[..l].copy_from_slice(&s[..l]); &cb[..l] });
                                child = spawn(cmd, pty, &term[..terml]);
                                ok = child.is_some();
                            }
                            _ => {}
                        }
                        if want == 1 { let n = { let mut w = W::new(&mut m); w.u8(if ok { 99 } else { 100 }).u32(theirs); w.n }; c.send(&m[..n]); }
                    }
                    _ => {
                        // UNIMPLEMENTED with the packet's sequence number: we do not count; 0 is harmless for OpenSSH
                        let n = { let mut w = W::new(&mut m); w.u8(3).u32(0); w.n };
                        c.send(&m[..n]);
                    }
                }
            }
        }
    }

    impl Conn {
        /// is a whole packet already buffered (so poll must not block)?
        fn parse_pending(&self) -> bool {
            if self.il < 4 { return false; }
            let len = u32::from_be_bytes([self.ib[0], self.ib[1], self.ib[2], self.ib[3]]) as usize;
            self.il >= 4 + len + if self.cin.is_some() { 16 } else { 0 }
        }
    }
}
#[cfg(not(test))]
pub use run::main;
