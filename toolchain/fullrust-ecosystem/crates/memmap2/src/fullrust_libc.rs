//! A private, minimal stand-in for the `libc` crate on the `fullrust` target.
//!
//! `fullrust` (`{x86_64,i686,aarch64}-unknown-linux-fullrust`,
//! `armv7-unknown-linux-fullrusteabihf`) is the Linux kernel ABI with no C
//! library, so memmap2's ordinary Linux code (`unix.rs`, `advice.rs`) is
//! compiled unchanged and resolves its `libc::…` paths to this module. It
//! supplies exactly the types, constants and functions those paths use, with
//! the Linux values (identical on all four architectures). The functions are
//! raw system calls through fullrust std's `std::os::fullrust::syscall`, whose
//! `nr` table is the target architecture's own.
//!
//! The functions keep the libc convention (`-1` / `MAP_FAILED` on failure).
//! There is no C `errno`, so the failing call's error is kept in a private
//! thread-local and `unix.rs` reads it back through [`last_os_error`] instead
//! of `io::Error::last_os_error()`.
#![allow(dead_code, non_camel_case_types, non_upper_case_globals, clippy::missing_safety_doc)]

use std::cell::Cell;
use std::io;
use std::os::fullrust::syscall::{self as sc, nr};

pub(crate) type c_int = core::ffi::c_int;
pub(crate) type c_ulong = core::ffi::c_ulong;
pub(crate) type c_void = core::ffi::c_void;
pub(crate) type size_t = usize;
pub(crate) type off_t = isize;
pub(crate) type off64_t = i64;

// errno -------------------------------------------------------------------

thread_local! {
    static ERRNO: Cell<i32> = const { Cell::new(0) };
}

/// The error of the last failed call made through this module on this thread.
pub(crate) fn last_os_error() -> io::Error {
    io::Error::from_raw_os_error(ERRNO.with(Cell::get))
}

fn fail(e: io::Error) {
    ERRNO.with(|c| c.set(e.raw_os_error().unwrap_or(EINVAL)));
}

/// libc-style `int` result: the value, or `-1` with the error recorded.
fn int(r: io::Result<usize>) -> c_int {
    match r {
        Ok(v) => v as c_int,
        Err(e) => {
            fail(e);
            -1
        }
    }
}

/// libc-style pointer result: the address, or `MAP_FAILED` with the error recorded.
fn ptr(r: io::Result<usize>) -> *mut c_void {
    match r {
        Ok(v) => v as *mut c_void,
        Err(e) => {
            fail(e);
            MAP_FAILED
        }
    }
}

// Constants (Linux generic values: x86_64, i686, aarch64, armv7) ----------

pub(crate) const EINVAL: c_int = 22;
pub(crate) const EOVERFLOW: c_int = 75;

pub(crate) const PROT_READ: c_int = 0x1;
pub(crate) const PROT_WRITE: c_int = 0x2;
pub(crate) const PROT_EXEC: c_int = 0x4;

pub(crate) const MAP_SHARED: c_int = 0x01;
pub(crate) const MAP_PRIVATE: c_int = 0x02;
pub(crate) const MAP_ANON: c_int = 0x20;
pub(crate) const MAP_NORESERVE: c_int = 0x4000;
pub(crate) const MAP_POPULATE: c_int = 0x8000;
pub(crate) const MAP_STACK: c_int = 0x20000;
pub(crate) const MAP_HUGETLB: c_int = 0x40000;
pub(crate) const MAP_HUGE_SHIFT: c_int = 26;
pub(crate) const MAP_HUGE_MASK: c_int = 0x3f;
pub(crate) const MAP_FAILED: *mut c_void = !0usize as *mut c_void;

pub(crate) const MREMAP_MAYMOVE: c_int = 1;

pub(crate) const MS_ASYNC: c_int = 1;
pub(crate) const MS_SYNC: c_int = 4;

pub(crate) const MADV_NORMAL: c_int = 0;
pub(crate) const MADV_RANDOM: c_int = 1;
pub(crate) const MADV_SEQUENTIAL: c_int = 2;
pub(crate) const MADV_WILLNEED: c_int = 3;
pub(crate) const MADV_DONTNEED: c_int = 4;
pub(crate) const MADV_FREE: c_int = 8;
pub(crate) const MADV_REMOVE: c_int = 9;
pub(crate) const MADV_DONTFORK: c_int = 10;
pub(crate) const MADV_DOFORK: c_int = 11;
pub(crate) const MADV_MERGEABLE: c_int = 12;
pub(crate) const MADV_UNMERGEABLE: c_int = 13;
pub(crate) const MADV_HUGEPAGE: c_int = 14;
pub(crate) const MADV_NOHUGEPAGE: c_int = 15;
pub(crate) const MADV_DONTDUMP: c_int = 16;
pub(crate) const MADV_DODUMP: c_int = 17;
pub(crate) const MADV_POPULATE_READ: c_int = 22;
pub(crate) const MADV_POPULATE_WRITE: c_int = 23;
pub(crate) const MADV_HWPOISON: c_int = 100;

pub(crate) const F_GET_SEALS: c_int = 1034;
pub(crate) const F_SEAL_SHRINK: c_int = 0x0002;
pub(crate) const F_SEAL_WRITE: c_int = 0x0008;

pub(crate) const _SC_PAGESIZE: c_int = 30;

// Functions ---------------------------------------------------------------

pub(crate) unsafe fn mmap64(
    addr: *mut c_void,
    len: size_t,
    prot: c_int,
    flags: c_int,
    fd: c_int,
    off: off64_t,
) -> *mut c_void {
    #[cfg(target_pointer_width = "64")]
    let r = unsafe {
        sc::syscall6(nr::MMAP, addr as usize, len, prot as usize, flags as usize, fd as usize, off as usize)
    };
    // 32-bit: mmap2 takes the offset in 4096-byte units on i386 and arm,
    // whatever the page size, which is what reaches past 4 GiB.
    #[cfg(target_pointer_width = "32")]
    let r = if off < 0 || off & 0xfff != 0 || (off >> 12) > u32::MAX as i64 {
        Err(io::Error::from_raw_os_error(EINVAL))
    } else {
        unsafe {
            sc::syscall6(
                nr::MMAP2,
                addr as usize,
                len,
                prot as usize,
                flags as usize,
                fd as usize,
                (off >> 12) as usize,
            )
        }
    };
    ptr(r)
}

pub(crate) unsafe fn mmap(
    addr: *mut c_void,
    len: size_t,
    prot: c_int,
    flags: c_int,
    fd: c_int,
    off: off_t,
) -> *mut c_void {
    unsafe { mmap64(addr, len, prot, flags, fd, off as off64_t) }
}

pub(crate) unsafe fn munmap(addr: *mut c_void, len: size_t) -> c_int {
    int(unsafe { sc::syscall2(nr::MUNMAP, addr as usize, len) })
}

pub(crate) unsafe fn mremap(
    addr: *mut c_void,
    old_len: size_t,
    new_len: size_t,
    flags: c_int,
) -> *mut c_void {
    ptr(unsafe { sc::syscall4(nr::MREMAP, addr as usize, old_len, new_len, flags as usize) })
}

pub(crate) unsafe fn msync(addr: *mut c_void, len: size_t, flags: c_int) -> c_int {
    int(unsafe { sc::syscall3(nr::MSYNC, addr as usize, len, flags as usize) })
}

pub(crate) unsafe fn mprotect(addr: *mut c_void, len: size_t, prot: c_int) -> c_int {
    int(unsafe { sc::syscall3(nr::MPROTECT, addr as usize, len, prot as usize) })
}

pub(crate) unsafe fn madvise(addr: *mut c_void, len: size_t, advice: c_int) -> c_int {
    int(unsafe { sc::syscall3(nr::MADVISE, addr as usize, len, advice as usize) })
}

pub(crate) unsafe fn mlock(addr: *const c_void, len: size_t) -> c_int {
    int(unsafe { sc::syscall2(nr::MLOCK, addr as usize, len) })
}

pub(crate) unsafe fn munlock(addr: *const c_void, len: size_t) -> c_int {
    int(unsafe { sc::syscall2(nr::MUNLOCK, addr as usize, len) })
}

/// Only the argument-less commands memmap2 uses (`F_GET_SEALS`).
pub(crate) unsafe fn fcntl(fd: c_int, cmd: c_int) -> c_int {
    int(unsafe { sc::syscall2(nr::FCNTL, fd as usize, cmd as usize) })
}

pub(crate) unsafe fn ioctl<T>(fd: c_int, request: c_ulong, arg: *mut T) -> c_int {
    int(unsafe { sc::syscall3(nr::IOCTL, fd as usize, request as usize, arg as usize) })
}

/// Only `_SC_PAGESIZE`: `AT_PAGESZ` from the auxiliary vector, 4096 if unreadable.
pub(crate) unsafe fn sysconf(name: c_int) -> core::ffi::c_long {
    if name != _SC_PAGESIZE {
        return -1;
    }
    const AT_PAGESZ: usize = 6;
    const W: usize = core::mem::size_of::<usize>();
    if let Ok(auxv) = std::fs::read("/proc/self/auxv") {
        for pair in auxv.chunks_exact(2 * W) {
            let key = usize::from_ne_bytes(pair[..W].try_into().unwrap());
            if key == AT_PAGESZ {
                return usize::from_ne_bytes(pair[W..].try_into().unwrap()) as core::ffi::c_long;
            }
        }
    }
    4096
}
