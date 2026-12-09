//! wificaps: what the radio's firmware does by itself (nl80211 extended features). Decides
//! whether the Rust supplicant (ADR 0033 step 5) only hands over a PMK or runs EAPOL itself.
#[cfg(not(test))]
pub fn main() -> i32 {
    use crate::nl::{self, Attrs, Msgs};
    use crate::sys;
    let Some((fd, fam)) = nl::run::nl80211() else { sys::write_all(1, b"no nl80211\n"); return 1 };
    let mut b = [0u8; 16384];
    let mut l = nl::genl(&mut b, fam, nl::NLM_F_REQUEST | nl::NLM_F_DUMP, 1); // NL80211_CMD_GET_WIPHY
    nl::attr(&mut b, &mut l, 174, &[]); // NL80211_ATTR_SPLIT_WIPHY_DUMP: ext features are in a later part
    sys::write(fd, nl::done(&mut b, l));
    const NAMES: [(usize, &[u8]); 5] = [(15, b"4WAY_HANDSHAKE_STA_PSK"), (16, b"4WAY_HANDSHAKE_STA_1X"),
        (39, b"SAE_OFFLOAD"), (51, b"4WAY_HANDSHAKE_AP_PSK"), (52, b"SAE_OFFLOAD_AP")];
    loop {
        let n = sys::read(fd, &mut b);
        if n <= 0 { return 1; }
        for (ty, p) in Msgs(&b[..n as usize]) {
            if ty == nl::NLMSG_DONE || ty == nl::NLMSG_ERROR { return 0; }
            if p.len() < 4 { continue; }
            for (t, v) in Attrs(&p[4..]) {
                if t != 217 { continue; } // NL80211_ATTR_EXT_FEATURES: a bitmap
                for (bit, name) in NAMES {
                    let on = bit / 8 < v.len() && v[bit / 8] & (1 << (bit % 8)) != 0;
                    sys::write_all(1, name);
                    sys::write_all(1, if on { b" yes\n" } else { b" no\n" });
                }
            }
        }
    }
}
