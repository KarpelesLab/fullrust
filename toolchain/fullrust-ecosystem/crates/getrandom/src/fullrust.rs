//! Implementation for the `fullrust` target (libc-free Rust std on the Linux
//! kernel). Entropy comes from the Linux `getrandom(2)` syscall issued directly
//! — exactly what `std::sys::random` does on this target — so no libc and no
//! `/dev/urandom` file descriptor are needed.
//!
//! The syscall goes through fullrust std's `std::os::fullrust::syscall`, whose
//! `nr` table is the target architecture's own, so this works unchanged on
//! every fullrust target (x86_64, i686, aarch64, armv7).
extern crate std;

use crate::Error;
use core::{mem::MaybeUninit, num::NonZeroU32};
use std::os::fullrust::syscall::{nr, syscall3};

// Linux errno; the same value on every architecture.
const EINTR: i32 = 4;

pub fn getrandom_inner(mut dest: &mut [MaybeUninit<u8>]) -> Result<(), Error> {
    while !dest.is_empty() {
        // getrandom(buf, buflen, flags = 0): draw from the urandom source,
        // blocking only until it has been seeded (early boot). Returns the
        // number of bytes written.
        let ret = unsafe { syscall3(nr::GETRANDOM, dest.as_mut_ptr() as usize, dest.len(), 0) };
        match ret {
            // Progress: advance past the bytes the kernel filled.
            Ok(n) if n > 0 => dest = dest.get_mut(n..).ok_or(Error::UNEXPECTED)?,
            // EOF from an infinite random stream is impossible.
            Ok(_) => return Err(Error::UNEXPECTED),
            Err(e) => {
                let errno = e.raw_os_error().unwrap_or(0);
                if errno == EINTR {
                    continue;
                }
                // `errno` is a small positive value, far below `INTERNAL_START`;
                // `NonZeroU32::new` rejects the impossible `0`.
                let code = NonZeroU32::new(errno as u32).ok_or(Error::UNEXPECTED)?;
                return Err(Error::from(code));
            }
        }
    }
    Ok(())
}
