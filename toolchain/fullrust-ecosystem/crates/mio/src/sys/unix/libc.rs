//! A private, minimal stand-in for the `libc` crate on the `fullrust` target.
//!
//! `fullrust` (`{x86_64,i686,aarch64}-unknown-linux-fullrust`,
//! `armv7-unknown-linux-fullrusteabihf`) is the Linux kernel ABI with no C
//! library, so mio's ordinary Linux code paths (epoll selector, eventfd
//! waker, `net`/`tcp`/`udp`/`uds`, `pipe`) are compiled unchanged and resolve their
//! `libc::…` paths to this module instead. It supplies exactly the types,
//! constants and functions those paths use, with the Linux layouts and values
//! of each supported architecture (the constants below are the same on all
//! four; only `epoll_event` and `sockaddr_storage`'s alignment differ). The
//! functions are raw system calls through fullrust std's
//! `std::os::fullrust::syscall`, whose `nr` table is the target
//! architecture's own, so no per-architecture `asm!` lives here.
//!
//! One deliberate difference from libc: the functions return the **raw kernel
//! result** (`-errno` on failure) instead of `-1` + `errno`, since there is no
//! C `errno` for `io::Error::last_os_error()` to read. mio's `syscall!` macro
//! has a matching `fullrust` arm that maps negative results to
//! `io::Error::from_raw_os_error(-res)`; the only direct (non-`syscall!`) libc
//! calls on the Linux path, in `pipe.rs`, are routed through `syscall!` too.
#![allow(dead_code, non_camel_case_types, non_upper_case_globals, clippy::missing_safety_doc)]

use std::io;
use std::os::fullrust::syscall::{self as sc, nr};

// ---------------------------------------------------------------------------
// Primitive types
// ---------------------------------------------------------------------------

pub(crate) type c_int = core::ffi::c_int;
pub(crate) type c_uint = core::ffi::c_uint;
pub(crate) type c_char = core::ffi::c_char;
pub(crate) type c_void = core::ffi::c_void;
pub(crate) type c_ulong = core::ffi::c_ulong;
pub(crate) type size_t = usize;
pub(crate) type ssize_t = isize;
pub(crate) type socklen_t = u32;
pub(crate) type sa_family_t = u16;

// ---------------------------------------------------------------------------
// Structs (Linux layouts)
// ---------------------------------------------------------------------------

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct in_addr {
    pub s_addr: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct in6_addr {
    pub s6_addr: [u8; 16],
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct sockaddr {
    pub sa_family: sa_family_t,
    pub sa_data: [c_char; 14],
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct sockaddr_in {
    pub sin_family: sa_family_t,
    pub sin_port: u16,
    pub sin_addr: in_addr,
    pub sin_zero: [u8; 8],
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct sockaddr_in6 {
    pub sin6_family: sa_family_t,
    pub sin6_port: u16,
    pub sin6_flowinfo: u32,
    pub sin6_addr: in6_addr,
    pub sin6_scope_id: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct sockaddr_un {
    pub sun_family: sa_family_t,
    pub sun_path: [c_char; 108],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct sockaddr_storage {
    pub ss_family: sa_family_t,
    __ss_pad1: [u8; SS_ALIGN - 2],
    // glibc: `unsigned long`, so 8-aligned on 64-bit and 4-aligned on 32-bit.
    __ss_align: usize,
    __ss_pad2: [u8; 128 - 2 * SS_ALIGN],
}
const SS_ALIGN: usize = core::mem::size_of::<usize>();

/// `struct epoll_event`. On x86_64 the kernel declares it
/// `__attribute__((packed))` (12 bytes), unlike every other architecture.
/// i386 has the same 12-byte layout naturally (`u64` is 4-aligned there);
/// arm and aarch64 pad it to 16 bytes.
#[cfg_attr(target_arch = "x86_64", repr(C, packed))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub(crate) struct epoll_event {
    pub events: u32,
    pub u64: u64,
}

// Compile-time layout checks against the kernel ABI.
const _: () = {
    #[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
    assert!(core::mem::size_of::<epoll_event>() == 12);
    #[cfg(not(any(target_arch = "x86_64", target_arch = "x86")))]
    assert!(core::mem::size_of::<epoll_event>() == 16);
    assert!(core::mem::size_of::<sockaddr>() == 16);
    assert!(core::mem::size_of::<sockaddr_in>() == 16);
    assert!(core::mem::size_of::<sockaddr_in6>() == 28);
    assert!(core::mem::size_of::<sockaddr_un>() == 110);
    assert!(core::mem::size_of::<sockaddr_storage>() == 128);
    assert!(core::mem::align_of::<sockaddr_storage>() == core::mem::size_of::<usize>());
};

// ---------------------------------------------------------------------------
// Constants (Linux values; identical on x86_64, x86, arm and aarch64)
// ---------------------------------------------------------------------------

// errno
pub(crate) const EINTR: c_int = 4;
pub(crate) const EAGAIN: c_int = 11;
pub(crate) const EINPROGRESS: c_int = 115;

// socket domains / types / options
pub(crate) const AF_UNSPEC: c_int = 0;
pub(crate) const AF_UNIX: c_int = 1;
pub(crate) const AF_INET: c_int = 2;
pub(crate) const AF_INET6: c_int = 10;
pub(crate) const SOCK_STREAM: c_int = 1;
pub(crate) const SOCK_DGRAM: c_int = 2;
pub(crate) const SOCK_NONBLOCK: c_int = 0o4000;
pub(crate) const SOCK_CLOEXEC: c_int = 0o2000000;
pub(crate) const SOL_SOCKET: c_int = 1;
pub(crate) const SO_REUSEADDR: c_int = 2;
pub(crate) const IPPROTO_IPV6: c_int = 41;
pub(crate) const IPV6_V6ONLY: c_int = 26;
pub(crate) const SOMAXCONN: c_int = 4096;

// fcntl / ioctl / open flags
pub(crate) const F_SETFD: c_int = 2;
pub(crate) const F_GETFL: c_int = 3;
pub(crate) const F_SETFL: c_int = 4;
pub(crate) const FD_CLOEXEC: c_int = 1;
pub(crate) const O_NONBLOCK: c_int = 0o4000;
pub(crate) const O_CLOEXEC: c_int = 0o2000000;
pub(crate) const FIONBIO: c_ulong = 0x5421;

// eventfd
pub(crate) const EFD_NONBLOCK: c_int = 0o4000;
pub(crate) const EFD_CLOEXEC: c_int = 0o2000000;

// epoll
pub(crate) const EPOLL_CLOEXEC: c_int = 0o2000000;
pub(crate) const EPOLL_CTL_ADD: c_int = 1;
pub(crate) const EPOLL_CTL_DEL: c_int = 2;
pub(crate) const EPOLL_CTL_MOD: c_int = 3;
pub(crate) const EPOLLIN: c_int = 0x1;
pub(crate) const EPOLLPRI: c_int = 0x2;
pub(crate) const EPOLLOUT: c_int = 0x4;
pub(crate) const EPOLLERR: c_int = 0x8;
pub(crate) const EPOLLHUP: c_int = 0x10;
pub(crate) const EPOLLRDNORM: c_int = 0x40;
pub(crate) const EPOLLRDBAND: c_int = 0x80;
pub(crate) const EPOLLWRNORM: c_int = 0x100;
pub(crate) const EPOLLWRBAND: c_int = 0x200;
pub(crate) const EPOLLMSG: c_int = 0x400;
pub(crate) const EPOLLRDHUP: c_int = 0x2000;
pub(crate) const EPOLLEXCLUSIVE: c_int = 1 << 28;
pub(crate) const EPOLLWAKEUP: c_int = 1 << 29;
pub(crate) const EPOLLONESHOT: c_int = 1 << 30;
pub(crate) const EPOLLET: c_int = 1 << 31;

// ---------------------------------------------------------------------------
// Raw syscalls, through fullrust std (the target architecture's own numbers)
// ---------------------------------------------------------------------------

/// Re-encode std's decoded result as the raw kernel return (`-errno`).
#[inline]
fn raw(r: io::Result<usize>) -> isize {
    match r {
        Ok(v) => v as isize,
        Err(e) => -(e.raw_os_error().unwrap_or(5 /* EIO */) as isize),
    }
}
#[inline]
unsafe fn sys1(n: usize, a: usize) -> isize {
    raw(sc::syscall1(n, a))
}
#[inline]
unsafe fn sys2(n: usize, a: usize, b: usize) -> isize {
    raw(sc::syscall2(n, a, b))
}
#[inline]
unsafe fn sys3(n: usize, a: usize, b: usize, c: usize) -> isize {
    raw(sc::syscall3(n, a, b, c))
}
#[inline]
unsafe fn sys4(n: usize, a: usize, b: usize, c: usize, d: usize) -> isize {
    raw(sc::syscall4(n, a, b, c, d))
}
#[inline]
unsafe fn sys5(n: usize, a: usize, b: usize, c: usize, d: usize, e: usize) -> isize {
    raw(sc::syscall5(n, a, b, c, d, e))
}
#[inline]
unsafe fn sys6(n: usize, a: usize, b: usize, c: usize, d: usize, e: usize, f: usize) -> isize {
    raw(sc::syscall6(n, a, b, c, d, e, f))
}

// Integer arguments are sign-extended (`as isize as usize`) exactly as the C
// ABI would pass an `int` in a register; the kernel truncates to `int`.
#[inline]
fn i(v: c_int) -> usize {
    v as isize as usize
}

// ---------------------------------------------------------------------------
// Functions: libc signatures, raw kernel return values (`-errno` on error)
// ---------------------------------------------------------------------------

pub(crate) unsafe fn close(fd: c_int) -> c_int {
    sys1(nr::CLOSE, i(fd)) as c_int
}

pub(crate) unsafe fn socket(domain: c_int, ty: c_int, protocol: c_int) -> c_int {
    sys3(nr::SOCKET, i(domain), i(ty), i(protocol)) as c_int
}

pub(crate) unsafe fn socketpair(domain: c_int, ty: c_int, protocol: c_int, sv: *mut c_int) -> c_int {
    sys4(nr::SOCKETPAIR, i(domain), i(ty), i(protocol), sv as usize) as c_int
}

pub(crate) unsafe fn bind(fd: c_int, addr: *const sockaddr, len: socklen_t) -> c_int {
    sys3(nr::BIND, i(fd), addr as usize, len as usize) as c_int
}

pub(crate) unsafe fn connect(fd: c_int, addr: *const sockaddr, len: socklen_t) -> c_int {
    sys3(nr::CONNECT, i(fd), addr as usize, len as usize) as c_int
}

pub(crate) unsafe fn listen(fd: c_int, backlog: c_int) -> c_int {
    sys2(nr::LISTEN, i(fd), i(backlog)) as c_int
}

pub(crate) unsafe fn accept4(
    fd: c_int,
    addr: *mut sockaddr,
    len: *mut socklen_t,
    flags: c_int,
) -> c_int {
    sys4(nr::ACCEPT4, i(fd), addr as usize, len as usize, i(flags)) as c_int
}

pub(crate) unsafe fn setsockopt(
    fd: c_int,
    level: c_int,
    name: c_int,
    value: *const c_void,
    len: socklen_t,
) -> c_int {
    sys5(nr::SETSOCKOPT, i(fd), i(level), i(name), value as usize, len as usize) as c_int
}

pub(crate) unsafe fn getsockopt(
    fd: c_int,
    level: c_int,
    name: c_int,
    value: *mut c_void,
    len: *mut socklen_t,
) -> c_int {
    sys5(nr::GETSOCKOPT, i(fd), i(level), i(name), value as usize, len as usize) as c_int
}

/// Three-argument `fcntl(fd, cmd, arg)` (all mio uses on Linux-ABI paths).
pub(crate) unsafe fn fcntl(fd: c_int, cmd: c_int, arg: c_int) -> c_int {
    sys3(nr::FCNTL, i(fd), i(cmd), i(arg)) as c_int
}

pub(crate) unsafe fn ioctl(fd: c_int, request: c_ulong, arg: *const c_int) -> c_int {
    sys3(nr::IOCTL, i(fd), request as usize, arg as usize) as c_int
}

pub(crate) unsafe fn pipe2(fds: *mut c_int, flags: c_int) -> c_int {
    sys2(nr::PIPE2, fds as usize, i(flags)) as c_int
}

pub(crate) unsafe fn eventfd(initval: c_uint, flags: c_int) -> c_int {
    sys2(nr::EVENTFD2, initval as usize, i(flags)) as c_int
}

pub(crate) unsafe fn epoll_create1(flags: c_int) -> c_int {
    sys1(nr::EPOLL_CREATE1, i(flags)) as c_int
}

pub(crate) unsafe fn epoll_ctl(epfd: c_int, op: c_int, fd: c_int, event: *mut epoll_event) -> c_int {
    sys4(nr::EPOLL_CTL, i(epfd), i(op), i(fd), event as usize) as c_int
}

pub(crate) unsafe fn epoll_wait(
    epfd: c_int,
    events: *mut epoll_event,
    maxevents: c_int,
    timeout: c_int,
) -> c_int {
    // `epoll_pwait` with no signal mask is `epoll_wait`, and unlike the latter
    // it exists on every architecture (aarch64 has no `epoll_wait`).
    sys6(nr::EPOLL_PWAIT, i(epfd), events as usize, i(maxevents), i(timeout), 0, 0) as c_int
}
