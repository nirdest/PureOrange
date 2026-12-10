//! PID 1 (ADR 0033, replaces rootfs/init): mount the pseudo filesystems, report readiness, feed
//! the SoC watchdog, start the services, keep a shell on the console, reap orphans, and always
//! return to stock after po.reboot seconds (ADR 0008).
//!
//! The watchdog is fed from this loop, so a wedged PID 1 resets the board in 15 s. Before the
//! scheduled reboot it stops feeding first: if a CPU is wedged in the kernel, reboot hangs
//! waiting for it (m7-clksum) and the WDT then resets the board. po.nowdt (test only): never
//! open it; watchdog.open_timeout then resets the board.
/// "po.reboot=N" in the kernel command line
fn cmdline_num(c: &[u8], key: &[u8]) -> Option<u64> {
    let i = c.windows(key.len()).position(|w| w == key)? + key.len();
    let d: &[u8] = &c[i..];
    let n = d.iter().take_while(|b| b.is_ascii_digit()).fold(0u64, |n, &b| n * 10 + (b - b'0') as u64);
    if d.first().map_or(false, |b| b.is_ascii_digit()) { Some(n) } else { None }
}
fn has(c: &[u8], w: &[u8]) -> bool { c.windows(w.len()).any(|x| x == w) }

/// /proc/net/route has a default route ("Destination" 00000000): DHCP bound on some interface
fn has_default(t: &[u8]) -> bool { t.split(|&b| b == b'\n').skip(1).any(|l| l.split(|&b| b == b'\t').nth(1) == Some(b"00000000")) }

fn cat(b: &mut [u8], parts: &[&[u8]]) -> usize {
    let mut l = 0;
    for p in parts { let k = p.len().min(b.len() - l); b[l..l + k].copy_from_slice(&p[..k]); l += k; }
    l
}

#[cfg(not(test))]
mod run {
    use super::*;
use crate::sys::{self, sys};

fn spawn(argv: &[&[u8]], envp: &[*const u8]) -> isize {
    // every argument ends in NUL; argv/envp arrays end in a null pointer
    let mut a = [core::ptr::null::<u8>(); 8];
    for (i, s) in argv.iter().enumerate() { a[i] = s.as_ptr(); }
    let pid = sys!(220, 17, 0, 0, 0, 0); // clone(SIGCHLD): fork
    if pid == 0 {
        // the child must not inherit PID 1's blocked SIGCHLD (signalfd): shells and sshd
        // would never see their own children exit
        let z = 0u64;
        sys!(135, 2, &z as *const u64, 0, 8); // rt_sigprocmask(SIG_SETMASK, {})
        sys!(221, a[0], a.as_ptr(), envp.as_ptr()); // execve
        sys::exit(127);
    }
    pid
}

fn mount(src: &[u8], dst: &[u8], fs: &[u8], data: &[u8]) {
    sys!(40, src.as_ptr(), dst.as_ptr(), fs.as_ptr(), 0, if data.is_empty() { core::ptr::null() } else { data.as_ptr() });
}

use sys::now;

fn default_route() -> bool {
    let mut t = [0u8; 2048];
    let n = sys::read_file(b"/proc/net/route\0", &mut t);
    n > 0 && has_default(&t[..n as usize])
}

/// "POT1" at SD sector 0x8000 (16 MiB): U-Boot's po_once boots PureOrange once and clears it
fn arm() -> bool {
    let f = sys::open(b"/dev/mmcblk0\0", sys::O_WRONLY | sys::O_CLOEXEC, 0);
    let ok = f >= 0 && sys!(68, f, b"POT1".as_ptr(), 4, 0x8000 * 512) == 4 && sys!(82, f) == 0; // pwrite64, fsync
    if f >= 0 { sys::close(f); }
    sys::kmsg(b"PO-AUTO ", if ok { b"armed: the next boot is PureOrange" } else { b"arming failed" });
    true // once: a failure is logged, not retried every second
}

pub fn main(envp: &[*const u8]) -> i32 {
    mount(b"dev\0", b"/dev\0", b"devtmpfs\0", b"");
    let mut env = [core::ptr::null::<u8>(); 16];
    env[0] = b"PATH=/bin:/sbin:/usr/bin:/usr/sbin\0".as_ptr();
    for (i, &e) in envp.iter().take(14).enumerate() { env[i + 1] = e; }
    let env = &env[..];
    let wait = |pid: isize| { let mut st = 0i32; while sys!(260, pid, &mut st as *mut i32, 0, 0) == -4 {} };
    wait(spawn(&[b"/bin/busybox\0", b"--install\0", b"-s\0", b"/bin\0"], env));
    mount(b"proc\0", b"/proc\0", b"proc\0", b"");
    mount(b"sys\0", b"/sys\0", b"sysfs\0", b"");
    sys!(34, sys::AT_FDCWD, b"/dev/pts\0".as_ptr(), 0o755); // mkdirat
    mount(b"devpts\0", b"/dev/pts\0", b"devpts\0", b"");

    let mut up = [0u8; 32];
    let n = sys::read_file(b"/proc/uptime\0", &mut up).max(0) as usize;
    let up = up[..n].split(|&c| c == b' ').next().unwrap_or(b"");
    let mut l = [0u8; 48];
    let k = cat(&mut l, &[up, b"s"]);
    sys::kmsg(b"PO-READY uptime=", &l[..k]);

    let mut c = [0u8; 1024];
    let n = sys::read_file(b"/proc/cmdline\0", &mut c).max(0) as usize;
    let c = &c[..n];
    // bench boots (typed at U-Boot) return to stock after 90 s. An unattended boot through the
    // SD try-once flag (po.auto, ADR 0042) stays, and re-arms the flag once it is healthy, so
    // the next power-on boots PureOrange again; one that dies first lands in stock
    let auto = has(c, b"po.auto");
    let deadline = match cmdline_num(c, b"po.reboot=") { Some(n) => now() + n, None if auto => u64::MAX, None => now() + 90 };
    let mut armed = !auto;
    let wdt = if has(c, b"po.nowdt") { -1 } else { sys::open(b"/dev/watchdog\0", sys::O_WRONLY | sys::O_CLOEXEC, 0) };
    if wdt >= 0 {
        let t: i32 = 15;
        sys!(29, wdt, 0xC0045706usize, &t as *const i32); // WDIOC_SETTIMEOUT
        sys::write(wdt, b"\0");
    }
    let sig = sys::signalfd(&[17]); // SIGCHLD

    // the SD apps region (ADR 0027) first: services may live there
    wait(spawn(&[b"/bin/apps\0"], env));
    wait(spawn(&[b"/bin/ip\0", b"link\0", b"set\0", b"lo\0", b"up\0"], env));
    // Ethernet, if cabled, is the fallback path (metric 100; Wi-Fi stays the uplink). Routes of a
    // link without carrier are skipped, so a dropped Wi-Fi with a live lease does not black-hole
    // two interfaces on one subnet (ADR 0035): each answers ARP only for its own address
    // (arp_ignore 1, arp_announce 2); otherwise a peer may cache the Ethernet MAC for the Wi-Fi
    // address and lose the board when the cable goes
    for (k, v) in [(&b"/proc/sys/net/ipv4/conf/all/ignore_routes_with_linkdown\0"[..], b"1"),
                   (b"/proc/sys/net/ipv4/conf/all/arp_ignore\0", b"1"),
                   (b"/proc/sys/net/ipv4/conf/all/arp_announce\0", b"2"),
                   // kernel pointers hidden even where a format would print them (ADR 0046)
                   (b"/proc/sys/kernel/kptr_restrict\0", b"2")] {
        let f = sys::open(k, sys::O_WRONLY | sys::O_CLOEXEC, 0);
        if f >= 0 { sys::write_all(f, v); sys::close(f); }
    }
    // SSH needs no address: listen now, reachable as soon as DHCP completes (respawned below)
    let mut sshd = spawn(&[b"/bin/sshd\0"], env);
    let mut sshd_next = 0u64;
    // GET /cgi-bin/metrics (M6); CGI runs unprivileged
    spawn(&[b"/bin/httpd\0", b"-p\0", b"9100\0", b"-h\0", b"/www\0", b"-u\0", b"65534:65534\0"], env);
    spawn(&[b"/bin/wifi\0"], env); // station, falling back to the recovery access point (P5)
    // after Wi-Fi: bringing eth0 up takes 40 ms of PHY setup, and Wi-Fi is the uplink
    let e = sys::open(b"/sys/class/net/eth0\0", sys::O_RDONLY | sys::O_CLOEXEC, 0);
    if e >= 0 {
        sys::close(e);
        wait(spawn(&[b"/bin/ip\0", b"link\0", b"set\0", b"eth0\0", b"up\0"], env));
        spawn(&[b"/bin/dhcpc\0", b"eth0\0", b"100\0"], env);
    }
    if sys::open(b"/bin/ts\0", sys::O_RDONLY | sys::O_CLOEXEC, 0) >= 0 { spawn(&[b"/bin/ts\0"], env); } // Tailscale (P3)
    spawn(&[b"/bin/services\0"], env); // Transmission and SMB in containers (ADR 0048)
    let shell = |env: &[*const u8]| spawn(&[b"/bin/setsid\0", b"cttyhack\0", b"sh\0"], env);
    let mut sh = shell(env);

    loop {
        let t = now();
        if t >= deadline { break; }
        sys::poll_in(&[sig], Some((deadline - t).min(if armed { 5 } else { 1 })));
        if wdt >= 0 { sys::write(wdt, b"\0"); }
        let mut si = [0u8; 128];
        while sys::read(sig, &mut si) > 0 {}
        // reap every exited child; respawn the console shell
        loop {
            let mut st = 0i32;
            let p = sys!(260, -1isize, &mut st as *mut i32, 1, 0); // wait4(-1, WNOHANG)
            if p <= 0 { break; }
            if p == sh { sh = shell(env); }
            if p == sshd { sshd = 0; }
        }
        // a dead sshd comes back, at most every 5 s
        if sshd <= 0 && now() >= sshd_next { sshd = spawn(&[b"/bin/sshd\0"], env); sshd_next = now() + 5; }
        if !armed && sshd > 0 && default_route() { armed = arm(); }
    }
    sys::kmsg(b"PO: auto reboot", b"");
    // the feeder is frozen from here; the apps region is flushed and unmounted before reboot
    sys!(81); // sync
    sys!(39, b"/apps\0".as_ptr(), 0); // umount2
    sys!(142, 0xfee1dead_usize, 672274793, 0x01234567, 0); // reboot(RB_AUTOBOOT)
    loop { sys::sleep(60); }
}

}
#[cfg(not(test))]
pub use run::main;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cmdline() {
        let c = b"console=ttyS0 po.reboot=1450 po.slot=a";
        assert_eq!(cmdline_num(c, b"po.reboot="), Some(1450));
        assert_eq!(cmdline_num(b"po.reboot=x", b"po.reboot="), None);
        assert!(!has_default(b"Iface\tDestination\tGateway\nwlan0\t0001A8C0\t00000000\n"));
        assert!(has_default(b"Iface\tDestination\tGateway\nwlan0\t00000000\t0101A8C0\n"));
        assert_eq!(cmdline_num(b"quiet", b"po.reboot="), None);
        assert!(has(b"a po.nowdt b", b"po.nowdt") && !has(b"a b", b"po.nowdt"));
    }
}
