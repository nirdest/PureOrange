//! PureOrange userspace (ADR 0033): one static, no_std, libc-free multicall binary for riscv64.
//! The applet is argv[0]'s basename (symlinks in /bin). Protocol logic is pure and unit-tested on
//! the build host (`cargo test`); only `sys` touches the kernel.
#![cfg_attr(not(test), no_std)]
#![cfg_attr(not(test), no_main)]

mod ble;
mod dhcp;
mod dm;
mod init;
mod nl;
mod wificaps;
mod wpa;
mod ssh;
mod wpaap;
#[cfg(not(test))]
mod sys;

#[cfg(not(test))]
core::arch::global_asm!(".globl _start", "_start:", "mv a0, sp", "andi sp, sp, -16", "call po_main", "unimp");

#[cfg(not(test))]
#[no_mangle]
unsafe extern "C" fn po_main(sp: *const usize) -> ! {
    let argc = *sp;
    let argv = core::slice::from_raw_parts(sp.add(1) as *const *const u8, argc);
    let name = if argc > 0 { sys::basename(sys::cstr(argv[0])) } else { b"" };
    let envp = {
        let e = sp.add(2 + argc) as *const *const u8;
        let mut n = 0;
        while !(*e.add(n)).is_null() { n += 1; }
        core::slice::from_raw_parts(e, n)
    };
    let rc = match name {
        b"init" => init::main(envp),
        b"blerecover" => ble::main(),
        b"wificaps" => wificaps::main(),
        b"dmlinear" => {
            let mut a: [&[u8]; 2] = [b""; 2];
            for (i, p) in argv.iter().take(2).enumerate() { a[i] = sys::cstr(*p); }
            dm::main(&a[..argc.min(2)])
        }
        b"dhcpd" => {
            let mut a: [&[u8]; 2] = [b""; 2];
            for (i, &p) in argv.iter().take(2).enumerate() { a[i] = sys::cstr_z(p); }
            dhcp::server_main(&a[..argc.min(2)])
        }
        b"sshd" => {
            let mut a: [&[u8]; 4] = [b""; 4];
            for (i, &p) in argv.iter().take(4).enumerate() { a[i] = sys::cstr_z(p); }
            ssh::main(&a[..argc.min(4)])
        }
        b"dhcpc" => {
            let mut a: [&[u8]; 3] = [b""; 3];
            for (i, &p) in argv.iter().take(3).enumerate() { a[i] = sys::cstr_z(p); }
            dhcp::main(&a[..argc.min(3)])
        }
        b"wpaap" => {
            let mut a: [&[u8]; 2] = [b""; 2];
            for (i, &p) in argv.iter().take(2).enumerate() { a[i] = sys::cstr_z(p); }
            wpaap::main(&a[..argc.min(2)])
        }
        b"wpasta" => {
            let mut a: [&[u8]; 4] = [b""; 4];
            for (i, &p) in argv.iter().take(4).enumerate() { a[i] = sys::cstr_z(p); }
            wpa::main(&a[..argc.min(4)])
        }
        _ => {
            sys::write_all(2, b"po: unknown applet\n");
            127
        }
    };
    sys::exit(rc)
}

#[cfg(not(test))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    sys::kmsg(b"PO-PANIC ", b"");
    sys::exit(101)
}
