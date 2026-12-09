//! wpaap: WPA2-PSK authenticator of the recovery access point (ADR 0033 step 5b). The radio
//! firmware does not run the AP side of the 4-way handshake (no 4WAY_HANDSHAKE_AP_PSK), so this
//! does: nl80211 START_AP, a group key, then per station EAPOL-Key 1/4..4/4 over a packet
//! socket, pairwise key install and port authorization. The nl80211 sequence copies what
//! wpa_supplicant's AP mode sent on this board (scratch log 2026-12-09, phone as client).
//! ponytail: no GTK rekey, no PMKSA cache, no PMF, no 802.11r: the AP lives in 5-minute windows.
use hmac::{Hmac, Mac};
use sha1::Sha1;

/// RSN IE of beacon and message 3: CCMP/CCMP/PSK, capabilities 0x000c as wpa_supplicant sent
pub const RSN: [u8; 22] = [0x30, 20, 1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 2, 0x0c, 0];

fn hmac_sha1(k: &[u8], parts: &[&[u8]]) -> [u8; 20] {
    let mut m = <Hmac<Sha1> as Mac>::new_from_slice(k).unwrap(); // HMAC takes any key length
    for p in parts { m.update(p); }
    m.finalize().into_bytes().into()
}

/// PTK = PRF-384(PMK, "Pairwise key expansion", min/max(AA, SPA) || min/max(ANonce, SNonce))
pub fn ptk(pmk: &[u8; 32], aa: &[u8; 6], spa: &[u8; 6], an: &[u8], sn: &[u8]) -> [u8; 48] {
    let (a1, a2) = if aa < spa { (aa, spa) } else { (spa, aa) };
    let (n1, n2) = if an < sn { (an, sn) } else { (sn, an) };
    let mut o = [0u8; 60];
    for i in 0..3u8 {
        let h = hmac_sha1(pmk, &[b"Pairwise key expansion\0", a1, a2, n1, n2, &[i]]);
        o[i as usize * 20..][..20].copy_from_slice(&h);
    }
    let mut p = [0u8; 48];
    p.copy_from_slice(&o[..48]);
    p
}

const MIC: core::ops::Range<usize> = 81..97;

/// HMAC-SHA1-128 over the EAPOL frame with its MIC field zeroed (descriptor version 2)
pub fn mic(kck: &[u8], f: &[u8]) -> [u8; 16] {
    let z = [0u8; 16];
    let h = hmac_sha1(kck, &[&f[..MIC.start], &z, &f[MIC.end..]]);
    let mut m = [0u8; 16];
    m.copy_from_slice(&h[..16]);
    m
}

/// RFC 3394 AES key wrap; p.len() a multiple of 8, out at least p.len() + 8
pub fn wrap(kek: &[u8], p: &[u8], out: &mut [u8]) -> usize {
    use aes::cipher::{generic_array::GenericArray, BlockEncrypt, KeyInit};
    let c = aes::Aes128::new(GenericArray::from_slice(kek));
    let n = p.len() / 8;
    out[8..8 + p.len()].copy_from_slice(p);
    let mut a = [0xa6u8; 8];
    for j in 0..6 {
        for i in 1..=n {
            let mut b = [0u8; 16];
            b[..8].copy_from_slice(&a);
            b[8..].copy_from_slice(&out[8 * i..8 * i + 8]);
            c.encrypt_block(GenericArray::from_mut_slice(&mut b));
            a.copy_from_slice(&b[..8]);
            for (x, y) in a.iter_mut().zip(((n * j + i) as u64).to_be_bytes()) { *x ^= y; }
            out[8 * i..8 * i + 8].copy_from_slice(&b[8..]);
        }
    }
    out[..8].copy_from_slice(&a);
    8 + p.len()
}

/// an EAPOL-Key frame (802.1X v2, RSN descriptor), MIC filled in when a KCK is given
pub fn key_frame(b: &mut [u8], info: u16, replay: u64, nonce: &[u8; 32], data: &[u8], kck: Option<&[u8]>) -> usize {
    let n = 99 + data.len();
    b[..n].fill(0);
    b[..4].copy_from_slice(&[2, 3, ((n - 4) >> 8) as u8, (n - 4) as u8]);
    b[4] = 2;
    b[5..7].copy_from_slice(&info.to_be_bytes());
    b[7..9].copy_from_slice(&16u16.to_be_bytes()); // CCMP key length
    b[9..17].copy_from_slice(&replay.to_be_bytes());
    b[17..49].copy_from_slice(nonce);
    b[97..99].copy_from_slice(&(data.len() as u16).to_be_bytes());
    b[99..n].copy_from_slice(data);
    if let Some(k) = kck { let m = mic(k, &b[..n]); b[MIC].copy_from_slice(&m); }
    n
}

/// a received EAPOL-Key frame, bounds-checked: (frame without link padding, key info, replay, nonce, key data)
pub fn parse(f: &[u8]) -> Option<(&[u8], u16, u64, &[u8], &[u8])> {
    if f.len() < 99 || f[1] != 3 || f[4] != 2 { return None; }
    let body = (f[2] as usize) << 8 | f[3] as usize;
    let dl = (f[97] as usize) << 8 | f[98] as usize;
    if 4 + body > f.len() || 95 + dl > body { return None; }
    let mut r = [0u8; 8];
    r.copy_from_slice(&f[9..17]);
    Some((&f[..4 + body], u16::from_be_bytes([f[5], f[6]]), u64::from_be_bytes(r), &f[17..49], &f[99..99 + dl]))
}

/// the RSN element among IEs (TLVs), empty if absent or malformed
pub fn rsn_ie(ies: &[u8]) -> &[u8] {
    let mut i = 0;
    while i + 2 <= ies.len() {
        let e = i + 2 + ies[i + 1] as usize;
        if e > ies.len() { break; }
        if ies[i] == 0x30 { return &ies[i..e]; }
        i = e;
    }
    &[]
}

pub enum Act { None, Send(usize), Install([u8; 16]), Drop }

/// one station's handshake. state: 1 = sent 1/4, 2 = sent 3/4, 3 = done
pub struct Sta { pub mac: [u8; 6], pub state: u8, pub anonce: [u8; 32], pub replay: u64, pub base: u64,
    pub ptk: [u8; 48], pub tries: u8, pub due: u64, pub ie: [u8; 40], pub ie_len: usize }

impl Sta {
    pub fn new(mac: [u8; 6], anonce: [u8; 32], ie: &[u8]) -> Sta {
        let mut s = Sta { mac, state: 1, anonce, replay: 0, base: 0, ptk: [0; 48], tries: 0, due: 0, ie: [0; 40], ie_len: 0 };
        if ie.len() <= 40 { s.ie[..ie.len()].copy_from_slice(ie); s.ie_len = ie.len(); }
        s
    }
    /// message 1/4: pairwise, ack; a new replay counter on every (re)send
    pub fn msg1(&mut self, b: &mut [u8]) -> usize { self.replay += 1; key_frame(b, 0x008a, self.replay, &self.anonce, &[], None) }
    /// message 3/4: pairwise, install, ack, mic, secure, encrypted data = RSN IE + GTK KDE, wrapped with the KEK
    pub fn msg3(&mut self, b: &mut [u8], gtk: &[u8; 16]) -> usize {
        self.replay += 1;
        let mut p = [0u8; 48];
        p[..22].copy_from_slice(&RSN);
        p[22..30].copy_from_slice(&[0xdd, 22, 0x00, 0x0f, 0xac, 1, 1, 0]); // GTK KDE, key id 1, tx
        p[30..46].copy_from_slice(gtk);
        p[46] = 0xdd; // padding to a multiple of 8
        let mut w = [0u8; 56];
        wrap(&self.ptk[16..32], &p, &mut w);
        let kck = self.ptk;
        key_frame(b, 0x13ca, self.replay, &self.anonce, &w, Some(&kck[..16]))
    }
    /// a frame from this station; the MIC is checked before anything else in it is trusted
    pub fn rx(&mut self, f: &[u8], pmk: &[u8; 32], aa: &[u8; 6], gtk: &[u8; 16], b: &mut [u8]) -> Act {
        let Some((f, info, replay, nonce, data)) = parse(f) else { return Act::None };
        if info & 0x0007 != 2 || info & 0x0088 != 0x0008 || info & 0x0100 == 0 { return Act::None; } // v2, pairwise, no ack, mic
        if self.state == 1 && info & 0x0200 == 0 && replay > self.base && replay <= self.replay {
            let p = ptk(pmk, aa, &self.mac, &self.anonce, nonce);
            if mic(&p[..16], f) != f[MIC] { return Act::None; } // wrong passphrase or forged
            if self.ie_len > 0 && data != rsn_ie(&self.ie[..self.ie_len]) { return Act::Drop; }
            self.ptk = p;
            self.state = 2;
            self.base = self.replay;
            self.tries = 1;
            return Act::Send(self.msg3(b, gtk));
        }
        if self.state == 2 && info & 0x0200 != 0 && replay > self.base && replay <= self.replay && mic(&self.ptk[..16], f) == f[MIC] {
            self.state = 3;
            let mut tk = [0u8; 16];
            tk.copy_from_slice(&self.ptk[32..48]);
            return Act::Install(tk);
        }
        Act::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn h(s: &str) -> Vec<u8> { (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect() }
    // a real handshake: board AP (wpa_supplicant, passphrase "testtest123"), phone client, 2026-12-09
    const AA: [u8; 6] = [0x9c, 0xb8, 0xb4, 0x41, 0xad, 0x7e];
    const SPA: [u8; 6] = [0x32, 0xcb, 0xf8, 0x56, 0x8b, 0xd5];
    const ANONCE: &str = "ed5f99fca15e5a6b30b991a46fc555b204629d973f26c0494bbad2f3e543a370";
    const MSG2: &str = "0103007502010a0000000000000000000159ccc31c8b28522002b16e309eec17cbeedc22237ece7503ddb4916a28e422d1000000000000000000000000000000000000000000000000000000000000000015b11bfeb85e0c7154362a244f19bfe6001630140100000fac040100000fac040100000fac028c00";
    const MSG4: &str = "0103005f02030a00000000000000000002000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000001533fd050cbf6a3b43d455a6b520e1550000";
    const PTK: &str = "24bbfff758cfe382e21b2c224d187fb5db199cd2d6dd920742e35abfa2b93f39273df197def99d12cd6ad8c4f34f0f48";
    fn pmk() -> [u8; 32] { crate::wpa::pmk(b"testtest123", b"PureOrange") }

    #[test]
    fn crypto_vectors() {
        let m2 = h(MSG2);
        assert_eq!(ptk(&pmk(), &AA, &SPA, &h(ANONCE), &m2[17..49]).to_vec(), h(PTK));
        assert_eq!(mic(&h(PTK)[..16], &m2).to_vec(), m2[81..97].to_vec());
        let mut o = [0u8; 24]; // RFC 3394 4.1
        wrap(&h("000102030405060708090a0b0c0d0e0f"), &h("00112233445566778899aabbccddeeff"), &mut o);
        assert_eq!(o.to_vec(), h("1fa68b0a8112b447aef34bd8fb5a7b829d3e862371d2cfe5"));
    }

    #[test]
    fn handshake() {
        let mut a = [0u8; 32];
        a.copy_from_slice(&h(ANONCE));
        let ie = h("30140100000fac040100000fac040100000fac028c00");
        let mut s = Sta::new(SPA, a, &ie);
        let (mut b, gtk) = ([0u8; 256], [7u8; 16]);
        assert_eq!(s.msg1(&mut b), 99);
        assert_eq!(&b[..9], &h("0203005f02008a0010")[..]);
        // the phone's 2/4 answers replay 1; a frame with a flipped bit is ignored
        let mut bad = h(MSG2); bad[60] ^= 1;
        assert!(matches!(s.rx(&bad, &pmk(), &AA, &gtk, &mut b), Act::None));
        let Act::Send(n) = s.rx(&h(MSG2), &pmk(), &AA, &gtk, &mut b) else { panic!() };
        assert_eq!(n, 99 + 56);
        assert_eq!(&b[5..7], &[0x13, 0xca]);
        assert_eq!(mic(&h(PTK)[..16], &b[..n]).to_vec(), b[81..97].to_vec());
        let Act::Install(tk) = s.rx(&h(MSG4), &pmk(), &AA, &gtk, &mut b) else { panic!() };
        assert_eq!(tk.to_vec(), h(PTK)[32..].to_vec());
        assert!(matches!(s.rx(&h(MSG4), &pmk(), &AA, &gtk, &mut b), Act::None)); // installed once
    }

    #[test]
    fn hostile_frames() {
        let mut s = Sta::new(SPA, [0; 32], &[]);
        let mut b = [0u8; 256];
        s.msg1(&mut b);
        let m2 = h(MSG2);
        for n in 0..m2.len() { let _ = s.rx(&m2[..n], &pmk(), &AA, &[0; 16], &mut b); }
        let mut long = m2.clone(); long[97] = 0xff; long[98] = 0xff;
        assert!(parse(&long).is_none());
        let mut big = m2.clone(); big[2] = 0xff;
        assert!(parse(&big).is_none());
        assert!(rsn_ie(&[0x30, 50, 1]).is_empty());
        let mut other = Sta::new(SPA, [1; 32], &h("30140100000fac040100000fac040100000fac020000"));
        other.msg1(&mut b);
        assert!(matches!(other.rx(&m2, &pmk(), &AA, &[0; 16], &mut b), Act::None)); // wrong ANonce: MIC fails first
    }
}

#[cfg(not(test))]
mod run {
    use super::*;
    use crate::nl::{self, Attrs, Msgs, run::{ifindex, join_mlme, request, set_iftype}};
    use crate::sys::{self, sys};

    fn log(m: &[u8]) { sys::kmsg(b"PO-WPA ap ", m); }

    fn send(fd: i32, fam: u16, cmd: u8, f: impl FnOnce(&mut [u8], &mut usize)) -> i32 {
        let mut b = [0u8; 512];
        let mut l = nl::genl(&mut b, fam, nl::NLM_F_REQUEST | 4, cmd);
        f(&mut b, &mut l);
        request(fd, nl::done(&mut b, l))
    }

    fn start_ap(fd: i32, fam: u16, ifi: i32, mac: &[u8; 6]) -> i32 {
        // beacon head: management header, timestamp, interval 100, capabilities ESS+privacy+short slot, SSID, rates, DS channel 6
        let mut head = [0u8; 61];
        head[..4].copy_from_slice(&[0x80, 0, 0, 0]);
        head[4..10].fill(0xff);
        head[10..16].copy_from_slice(mac);
        head[16..22].copy_from_slice(mac);
        head[32..61].copy_from_slice(&[0x64, 0, 0x11, 0x04, 0, 10, b'P', b'u', b'r', b'e', b'O', b'r', b'a', b'n', b'g', b'e',
            1, 8, 0x82, 0x84, 0x8b, 0x96, 0x0c, 0x12, 0x18, 0x24, 3, 1, 6]);
        // tail: ERP, extended rates, RSN, HT capabilities and operation, extended capabilities, WMM (as wpa_supplicant sent)
        let mut tail = [0u8; 109];
        tail[..9].copy_from_slice(&[0x2a, 1, 4, 0x32, 4, 0x30, 0x48, 0x60, 0x6c]);
        tail[9..31].copy_from_slice(&RSN);
        tail[31..].copy_from_slice(&[0x2d, 0x1a, 0x2c, 0x00, 0x1f, 0xff, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x01, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            0x3d, 0x16, 6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            0xdd, 0x18, 0x00, 0x50, 0xf2, 0x02, 0x01, 0x01, 0x01, 0x00, 0x03, 0xa4, 0x00, 0x00, 0x27, 0xa4, 0x00, 0x00,
            0x42, 0x43, 0x5e, 0x00, 0x62, 0x32, 0x2f, 0x00]);
        send(fd, fam, 15, |b, l| { // NL80211_CMD_START_AP
            nl::attr(b, l, 3, &ifi.to_le_bytes());
            nl::attr(b, l, 14, &head);
            nl::attr(b, l, 15, &tail);
            nl::attr(b, l, 12, &100u32.to_le_bytes());          // BEACON_INTERVAL
            nl::attr(b, l, 13, &2u32.to_le_bytes());            // DTIM_PERIOD
            nl::attr(b, l, 52, b"PureOrange");                  // SSID
            nl::attr(b, l, 126, &0u32.to_le_bytes());           // HIDDEN_SSID: no
            nl::attr(b, l, 38, &2437u32.to_le_bytes());         // WIPHY_FREQ: channel 6, no HT40
            nl::attr(b, l, 70, &[]);                            // PRIVACY
            nl::attr(b, l, 53, &0u32.to_le_bytes());            // AUTH_TYPE: open system
            nl::attr(b, l, 75, &2u32.to_le_bytes());            // WPA_VERSIONS: WPA2
            nl::attr(b, l, 76, &0x000FAC02u32.to_le_bytes());   // AKM: PSK
            nl::attr(b, l, 73, &0x000FAC04u32.to_le_bytes());   // pairwise CCMP
            nl::attr(b, l, 74, &0x000FAC04u32.to_le_bytes());   // group CCMP
            nl::attr(b, l, 204, &[]);                           // SOCKET_OWNER: stops if we die
        })
    }

    fn new_key(fd: i32, fam: u16, ifi: i32, idx: u8, key: &[u8; 16], mac: Option<&[u8; 6]>) -> i32 {
        send(fd, fam, 11, |b, l| { // NL80211_CMD_NEW_KEY
            nl::attr(b, l, 3, &ifi.to_le_bytes());
            nl::attr(b, l, 7, key);
            nl::attr(b, l, 8, &[idx]);
            nl::attr(b, l, 9, &0x000FAC04u32.to_le_bytes());
            if let Some(m) = mac { nl::attr(b, l, 6, m); }
        })
    }

    fn del_station(fd: i32, fam: u16, ifi: i32, mac: &[u8; 6]) {
        send(fd, fam, 20, |b, l| { nl::attr(b, l, 3, &ifi.to_le_bytes()); nl::attr(b, l, 6, mac); });
    }

    fn sockaddr(ifi: i32, mac: &[u8; 6]) -> [u8; 20] {
        let mut a = [0u8; 20]; // sockaddr_ll
        a[..4].copy_from_slice(&[17, 0, 0x88, 0x8e]); // AF_PACKET, ETH_P_PAE
        a[4..8].copy_from_slice(&ifi.to_le_bytes());
        a[11] = 6;
        a[12..18].copy_from_slice(mac);
        a
    }

    fn tx(pkt: i32, ifi: i32, mac: &[u8; 6], f: &[u8]) {
        let a = sockaddr(ifi, mac);
        sys!(206, pkt, f.as_ptr(), f.len(), 0, a.as_ptr(), a.len()); // sendto
    }

    pub fn main(argv: &[&[u8]]) -> i32 {
        let path = argv.get(1).copied().unwrap_or(b"/etc/ap.psk\0");
        let mut t = [0u8; 80];
        let n = sys::read_file(path, &mut t);
        let mut pmk = [0u8; 32];
        let hex = |c: u8| match c { b'0'..=b'9' => c - b'0', b'a'..=b'f' => c - b'a' + 10, _ => 0xff };
        if n < 64 || (0..32).any(|i| { let (a, b) = (hex(t[2 * i]), hex(t[2 * i + 1])); pmk[i] = a << 4 | (b & 15); a | b > 15 }) {
            log(b"no key"); return 1;
        }
        let ifi = ifindex(b"wlan0");
        let mut mac = [0u8; 6];
        {
            let fd = sys::socket(2, 2 | sys::SOCK_CLOEXEC, 0);
            let mut ifr = [0u8; 40];
            ifr[..5].copy_from_slice(b"wlan0");
            sys!(29, fd, 0x8927, ifr.as_mut_ptr()); // SIOCGIFHWADDR
            sys::close(fd);
            mac.copy_from_slice(&ifr[18..24]);
        }
        let Some((cmd, fam)) = nl::run::nl80211() else { log(b"no nl80211"); return 1 };
        let Some((ev, _)) = nl::run::nl80211() else { return 1 };
        if ifi <= 0 || !join_mlme(ev) { log(b"no wlan0 events"); return 1; }
        set_iftype(cmd, fam, ifi, 3);
        if start_ap(cmd, fam, ifi, &mac) != 0 { log(b"start failed"); set_iftype(cmd, fam, ifi, 2); return 1; }
        let mut gtk = [0u8; 16];
        sys::getrandom(&mut gtk);
        new_key(cmd, fam, ifi, 1, &gtk, None);
        send(cmd, fam, 10, |b, l| { // NL80211_CMD_SET_KEY: key 1 is the default group key
            nl::attr(b, l, 3, &ifi.to_le_bytes());
            nl::attr(b, l, 8, &[1]);
            nl::attr(b, l, 11, &[]);
            nl::attr(b, l, 110, &[4, 0, 2, 0]); // KEY_DEFAULT_TYPES { MULTICAST }
        });
        let pkt = sys::socket(17, 2 | sys::SOCK_CLOEXEC, 0x8e88); // AF_PACKET, SOCK_DGRAM, htons(ETH_P_PAE)
        sys::bind(pkt, &sockaddr(ifi, &[0; 6]));
        let sig = sys::signalfd(&[sys::SIGTERM, sys::SIGINT]);
        log(b"up");
        const NONE: Option<Sta> = None;
        let mut sta: [Option<Sta>; 4] = [NONE; 4]; // ponytail: 4 stations, enough for a recovery page
        let (mut b, mut f) = ([0u8; 8192], [0u8; 512]);
        loop {
            let w = sys::poll_in(&[ev, pkt, sig], Some(1));
            if w > 0 && w & 4 != 0 {
                send(cmd, fam, 16, |b, l| nl::attr(b, l, 3, &ifi.to_le_bytes())); // STOP_AP
                set_iftype(cmd, fam, ifi, 2);
                log(b"stopped");
                return 0;
            }
            if w > 0 && w & 1 != 0 {
                let n = sys::read(ev, &mut b);
                for (_, p) in Msgs(&b[..n.max(0) as usize]) {
                    if p.len() < 4 || (p[0] != 19 && p[0] != 20) { continue; } // NEW_STATION, DEL_STATION
                    let (mut ifx, mut m, mut ie) = (0i32, [0u8; 6], &[][..]);
                    for (t, v) in Attrs(&p[4..]) {
                        if t == 3 && v.len() >= 4 { ifx = i32::from_le_bytes([v[0], v[1], v[2], v[3]]); }
                        if t == 6 && v.len() == 6 { m.copy_from_slice(v); }
                        if t == 42 { ie = v; }
                    }
                    if ifx != ifi { continue; }
                    let slot = sta.iter().position(|s| s.as_ref().is_some_and(|s| s.mac == m))
                        .or_else(|| sta.iter().position(|s| s.is_none()));
                    let Some(i) = slot else { del_station(cmd, fam, ifi, &m); continue };
                    if p[0] == 20 { sta[i] = None; continue; }
                    let mut an = [0u8; 32];
                    sys::getrandom(&mut an);
                    let mut s = Sta::new(m, an, rsn_ie(ie));
                    let n = s.msg1(&mut f);
                    tx(pkt, ifi, &m, &f[..n]);
                    s.tries = 1;
                    s.due = sys::now() + 1;
                    sta[i] = Some(s);
                }
            }
            if w > 0 && w & 2 != 0 {
                let mut a = [0u8; 20];
                let mut al = 20u32;
                let n = sys!(207, pkt, b.as_mut_ptr(), b.len(), 0x40, a.as_mut_ptr(), &mut al as *mut u32); // recvfrom, MSG_DONTWAIT
                if n > 0 {
                    if let Some(s) = sta.iter_mut().flatten().find(|s| s.mac == a[12..18]) {
                        match s.rx(&b[..n as usize], &pmk, &mac, &gtk, &mut f) {
                            Act::Send(k) => { tx(pkt, ifi, &s.mac.clone(), &f[..k]); s.due = sys::now() + 1; }
                            Act::Install(tk) => {
                                new_key(cmd, fam, ifi, 0, &tk, Some(&s.mac));
                                let m = s.mac;
                                send(cmd, fam, 18, |b, l| { // SET_STATION: authorized
                                    nl::attr(b, l, 3, &ifi.to_le_bytes());
                                    nl::attr(b, l, 6, &m);
                                    nl::attr(b, l, 67, &[2, 0, 0, 0, 2, 0, 0, 0]); // STA_FLAGS2 mask, set
                                });
                                log(b"client joined");
                            }
                            Act::Drop => { del_station(cmd, fam, ifi, &s.mac.clone()); s.state = 0; }
                            Act::None => {}
                        }
                    }
                }
            }
            // retransmit 1/4 and 3/4 once a second, give up after 4 tries
            let now = sys::now();
            for slot in sta.iter_mut() {
                let Some(s) = slot else { continue };
                if s.state == 0 { *slot = None; continue; }
                if s.state == 3 || now < s.due { continue; }
                if s.tries >= 4 { del_station(cmd, fam, ifi, &s.mac); log(b"handshake timeout"); *slot = None; continue; }
                s.base = if s.state == 1 { s.base } else { s.replay - 1 };
                let n = if s.state == 1 { s.msg1(&mut f) } else { s.msg3(&mut f, &gtk) };
                let m = s.mac;
                tx(pkt, ifi, &m, &f[..n]);
                s.tries += 1;
                s.due = now + 1;
            }
        }
    }
}
#[cfg(not(test))]
pub use run::main;
