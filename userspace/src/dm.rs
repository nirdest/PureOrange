//! dmlinear MAP (ADR 0047): join the runs of the SD apps region into one block device,
//! /dev/dm-0 ("po-apps"), with device-mapper linear targets. MAP (/etc/apps.map, written by
//! board/apps-setup.sh on stock): the ext4 UUID on the first line, then one "byte_offset
//! byte_length" line per run on mmcblk0 (179:0). /bin/apps checks the UUID before mounting.

const HDR: usize = 312; // struct dm_ioctl
const SPEC: usize = 40; // struct dm_target_spec

fn u64_of(a: &[u8]) -> Option<u64> {
    if a.is_empty() || !a.iter().all(u8::is_ascii_digit) { return None; }
    a.iter().try_fold(0u64, |v, &c| v.checked_mul(10)?.checked_add((c - b'0') as u64))
}

fn put(b: &mut [u8], at: usize, v: &[u8]) { b[at..at + v.len()].copy_from_slice(v); }

/// struct dm_ioctl, version 4.0.0, for the device "po-apps"
fn header(b: &mut [u8], size: usize, targets: u32) {
    b[..HDR].fill(0);
    put(b, 0, &4u32.to_ne_bytes());
    put(b, 12, &(size as u32).to_ne_bytes()); // data_size
    put(b, 16, &(HDR as u32).to_ne_bytes()); // data_start
    put(b, 20, &targets.to_ne_bytes());
    put(b, 48, b"po-apps");
}

/// DM_TABLE_LOAD buffer for the runs in `map`; its length, or None for a bad map
fn table(map: &[u8], b: &mut [u8]) -> Option<usize> {
    let mut at = HDR;
    let mut start = 0u64; // sectors, in the joined device
    let mut n = 0u32;
    for l in map.split(|&c| c == b'\n').skip(1).filter(|l| !l.is_empty()) {
        let mut f = l.split(|&c| c == b' ');
        let (off, len) = (u64_of(f.next()?)?, u64_of(f.next()?)?);
        if f.next().is_some() || off % 512 != 0 || len % 512 != 0 || len == 0 { return None; }
        // params: "179:0 <sector>", NUL-terminated, the spec padded to 8 bytes
        let mut p = [0u8; 40];
        let mut k = 0;
        for &c in b"179:0 " { p[k] = c; k += 1; }
        let mut d = [0u8; 20];
        let mut v = off / 512;
        let mut m = 0;
        loop { d[m] = b'0' + (v % 10) as u8; m += 1; v /= 10; if v == 0 { break; } }
        while m > 0 { m -= 1; p[k] = d[m]; k += 1; }
        let next = (SPEC + k + 1 + 7) & !7;
        if at + next > b.len() { return None; }
        b[at..at + next].fill(0);
        put(b, at, &start.to_ne_bytes());
        put(b, at + 8, &(len / 512).to_ne_bytes());
        put(b, at + 20, &(next as u32).to_ne_bytes());
        put(b, at + 24, b"linear");
        put(b, at + SPEC, &p[..k]);
        start += len / 512;
        at += next;
        n += 1;
    }
    if n == 0 { return None; }
    header(b, at, n);
    Some(at)
}

#[cfg(not(test))]
pub fn main(argv: &[&[u8]]) -> i32 {
    use crate::sys::{self, sys};
    const fn io(nr: usize) -> usize { 0xC000_0000 | (HDR << 16) | (0xfd << 8) | nr } // _IOWR(0xfd, nr, dm_ioctl)
    let mut map = [0u8; 4096];
    let n = sys::read_file(argv.get(1).copied().unwrap_or(b"/etc/apps.map\0"), &mut map);
    let mut b = [0u8; 8192];
    let Some(_) = table(&map[..n.max(0) as usize], &mut b) else { sys::kmsg(b"PO-APPS ", b"bad map"); return 1 };
    let c = sys::open(b"/dev/mapper/control\0", 2 | sys::O_CLOEXEC, 0);
    let mut h = [0u8; HDR];
    header(&mut h, HDR, 0);
    let ok = c >= 0
        && sys!(29, c, io(3), h.as_mut_ptr()) == 0 // DM_DEV_CREATE
        && sys!(29, c, io(9), b.as_mut_ptr()) == 0 // DM_TABLE_LOAD
        && { header(&mut h, HDR, 0); sys!(29, c, io(6), h.as_mut_ptr()) == 0 }; // DM_DEV_SUSPEND: resume
    if !ok { sys::kmsg(b"PO-APPS ", b"device-mapper failed"); return 1; }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn builds_linear_table() {
        let mut b = [0u8; 1024];
        let n = table(b"uuid\n31457280 134217728\n1073741824 4096\n", &mut b).unwrap();
        assert_eq!(&b[20..24], &2u32.to_ne_bytes()); // two targets
        assert_eq!(&b[12..16], &(n as u32).to_ne_bytes());
        let s = HDR;
        assert_eq!(&b[s + 8..s + 16], &(134217728u64 / 512).to_ne_bytes());
        assert_eq!(&b[s + 24..s + 30], b"linear");
        assert_eq!(&b[s + SPEC..s + SPEC + 12], b"179:0 61440\0");
        let next = u32::from_ne_bytes(b[s + 20..s + 24].try_into().unwrap()) as usize;
        assert_eq!(next % 8, 0);
        let t = s + next; // second run starts where the first ends, in the joined device
        assert_eq!(&b[t..t + 8], &(134217728u64 / 512).to_ne_bytes());
        assert_eq!(&b[t + SPEC..t + SPEC + 14], b"179:0 2097152\0");
        assert_eq!(n, t + next);
    }
    #[test]
    fn refuses_bad_maps() {
        let mut b = [0u8; 1024];
        assert!(table(b"uuid\n", &mut b).is_none());
        assert!(table(b"uuid\n100 4096\n", &mut b).is_none()); // not sector-aligned
        assert!(table(b"uuid\n4096 x\n", &mut b).is_none());
        assert!(table(b"uuid\n4096 4096 7\n", &mut b).is_none());
    }
}
