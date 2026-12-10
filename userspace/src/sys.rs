//! The kernel interface: raw riscv64 Linux syscalls, nothing else (no libc). Also the mem*
//! symbols the compiler expects.
use core::arch::asm;

pub const AT_FDCWD: isize = -100;

#[inline(always)]
pub unsafe fn sc(n: usize, a: [usize; 6]) -> isize {
    let r: isize;
    asm!("ecall", in("a7") n, inlateout("a0") a[0] => r, in("a1") a[1], in("a2") a[2],
         in("a3") a[3], in("a4") a[4], in("a5") a[5], options(nostack));
    r
}
macro_rules! sys { ($n:expr $(, $a:expr)*) => {{ #[allow(unused_mut)] let mut v = [0usize; 6]; let mut _i = 0; $( v[_i] = $a as usize; _i += 1; )* unsafe { $crate::sys::sc($n, v) } }}; }
pub(crate) use sys;

pub fn exit(c: i32) -> ! { sys!(94, c); unsafe { asm!("unimp", options(noreturn)) } }
pub fn read(fd: i32, b: &mut [u8]) -> isize { sys!(63, fd, b.as_mut_ptr(), b.len()) }
pub fn write(fd: i32, b: &[u8]) -> isize { sys!(64, fd, b.as_ptr(), b.len()) }
pub fn write_all(fd: i32, mut b: &[u8]) -> bool {
    while !b.is_empty() {
        let n = write(fd, b);
        if n <= 0 { return false; }
        b = &b[n as usize..];
    }
    true
}
pub fn close(fd: i32) { sys!(57, fd); }
/// path must end in a NUL byte
pub fn open(path: &[u8], flags: usize, mode: usize) -> i32 { sys!(56, AT_FDCWD, path.as_ptr(), flags, mode) as i32 }
pub const O_RDONLY: usize = 0;
pub const O_WRONLY: usize = 1;
pub const O_CREAT: usize = 0o100;
pub const O_TRUNC: usize = 0o1000;
pub const O_CLOEXEC: usize = 0o2000000;
pub fn rename(from: &[u8], to: &[u8]) -> isize { sys!(276, AT_FDCWD, from.as_ptr(), AT_FDCWD, to.as_ptr(), 0) }
pub fn getrandom(b: &mut [u8]) {
    let mut d = 0;
    while d < b.len() {
        let n = sys!(278, b[d..].as_mut_ptr(), b.len() - d, 0);
        if n > 0 { d += n as usize; }
    }
}
/// CLOCK_MONOTONIC, seconds
pub fn now() -> u64 { let mut t = [0u64; 2]; sys!(113, 1, t.as_mut_ptr()); t[0] }
pub fn sleep(s: u64) { let ts = [s, 0u64]; sys!(101, ts.as_ptr(), 0); }

/// read a whole small file (path NUL-terminated) into b; length or negative errno
pub fn read_file(path: &[u8], b: &mut [u8]) -> isize {
    let fd = open(path, O_RDONLY | O_CLOEXEC, 0);
    if fd < 0 { return fd as isize; }
    let mut n = 0;
    while n < b.len() {
        let r = read(fd, &mut b[n..]);
        if r <= 0 { break; }
        n += r as usize;
    }
    close(fd);
    n as isize
}

/// one line to /dev/kmsg: dmesg and the console, even if the tty path breaks
/// leading decimal digits (argv numbers)
pub fn num(a: &[u8]) -> u32 { a.iter().take_while(|c| c.is_ascii_digit()).fold(0u32, |v, &c| v.wrapping_mul(10).wrapping_add((c - b'0') as u32)) }

pub fn kmsg(tag: &[u8], msg: &[u8]) {
    let mut b = [0u8; 192];
    let mut l = 0;
    for part in [tag, msg, b"\n"] {
        let k = part.len().min(b.len() - l);
        b[l..l + k].copy_from_slice(&part[..k]);
        l += k;
    }
    let fd = open(b"/dev/kmsg\0", O_WRONLY | O_CLOEXEC, 0);
    if fd >= 0 { write(fd, &b[..l]); close(fd); }
}

pub unsafe fn cstr<'a>(p: *const u8) -> &'a [u8] {
    let mut n = 0;
    while *p.add(n) != 0 { n += 1; }
    core::slice::from_raw_parts(p, n)
}
/// a C string including its NUL (for paths passed back to the kernel)
pub unsafe fn cstr_z<'a>(p: *const u8) -> &'a [u8] { let s = cstr(p); core::slice::from_raw_parts(p, s.len() + 1) }
pub fn basename(p: &[u8]) -> &[u8] { p.rsplit(|&c| c == b'/').next().unwrap_or(p) }

// sockets
pub fn socket(dom: usize, ty: usize, proto: usize) -> i32 { sys!(198, dom, ty, proto) as i32 }
pub fn bind(fd: i32, addr: &[u8]) -> isize { sys!(200, fd, addr.as_ptr(), addr.len()) }
pub fn listen(fd: i32, n: usize) -> isize { sys!(201, fd, n) }
pub fn accept(fd: i32) -> i32 { sys!(242, fd, 0, 0, O_CLOEXEC) as i32 }
pub const SOCK_RAW: usize = 3;
pub const SOCK_SEQPACKET: usize = 5;
pub const SOCK_CLOEXEC: usize = 0o2000000;

// signals: blocked, then read from a signalfd alongside the other fds (no handlers)
pub fn signalfd(sigs: &[usize]) -> i32 {
    let mask: u64 = sigs.iter().fold(0, |m, s| m | 1 << (s - 1));
    sys!(135, 0, &mask as *const u64, 0, 8); // rt_sigprocmask(SIG_BLOCK)
    sys!(74, -1isize, &mask as *const u64, 8, O_CLOEXEC | 0o4000) as i32 // SFD_NONBLOCK: drained in loops
}
pub const SIGINT: usize = 2;
pub const SIGTERM: usize = 15;

/// ppoll on fds for POLLIN; returns a bitmask of ready fds' indexes, 0 on timeout, <0 on error
pub fn poll_in(fds: &[i32], timeout_s: Option<u64>) -> isize {
    poll_in_ms(fds, timeout_s.map(|s| s * 1000))
}

pub fn poll_in_ms(fds: &[i32], timeout_ms: Option<u64>) -> isize {
    let mut p = [0u64; 4]; // struct pollfd { int fd; short events, revents; } = 8 bytes
    for (i, &fd) in fds.iter().enumerate() { p[i] = (fd as u32 as u64) | (1u64 << 32); }
    let ts = timeout_ms.map(|ms| [ms / 1000, ms % 1000 * 1_000_000]);
    let r = sys!(73, p.as_mut_ptr(), fds.len(), ts.as_ref().map_or(core::ptr::null(), |t| t.as_ptr()), 0, 8);
    if r <= 0 { return r; }
    let mut m = 0;
    for i in 0..fds.len() { if (p[i] >> 48) != 0 { m |= 1 << i; } }
    m
}

#[no_mangle]
// volatile stores: LLVM would otherwise turn these loops back into calls to themselves
unsafe extern "C" fn memcpy(d: *mut u8, s: *const u8, n: usize) -> *mut u8 {
    // 8 bytes at a time when both can be aligned alike (no misaligned accesses: the X60 traps them)
    let mut i = 0;
    if (d as usize ^ s as usize) & 7 == 0 {
        while i < n && (d as usize + i) & 7 != 0 { d.add(i).write_volatile(*s.add(i)); i += 1; }
        while i + 8 <= n { (d.add(i) as *mut u64).write_volatile(*(s.add(i) as *const u64)); i += 8; }
    }
    while i < n { d.add(i).write_volatile(*s.add(i)); i += 1; }
    d
}
#[no_mangle]
unsafe extern "C" fn memmove(d: *mut u8, s: *const u8, n: usize) -> *mut u8 {
    if (d as usize) <= (s as usize) { memcpy(d, s, n) } else { let mut i = n; while i > 0 { i -= 1; d.add(i).write_volatile(*s.add(i)); } d }
}
#[no_mangle]
unsafe extern "C" fn memset(d: *mut u8, c: i32, n: usize) -> *mut u8 {
    let mut i = 0;
    while i < n && (d as usize + i) & 7 != 0 { d.add(i).write_volatile(c as u8); i += 1; }
    let w = (c as u8 as u64) * 0x0101_0101_0101_0101;
    while i + 8 <= n { (d.add(i) as *mut u64).write_volatile(w); i += 8; }
    while i < n { d.add(i).write_volatile(c as u8); i += 1; }
    d
}
#[no_mangle]
unsafe extern "C" fn memcmp(a: *const u8, b: *const u8, n: usize) -> i32 {
    let mut i = 0;
    while i < n { let (x, y) = (*a.add(i), *b.add(i)); if x != y { return x as i32 - y as i32; } i += 1; }
    0
}
#[no_mangle]
unsafe extern "C" fn bcmp(a: *const u8, b: *const u8, n: usize) -> i32 { memcmp(a, b, n) }
