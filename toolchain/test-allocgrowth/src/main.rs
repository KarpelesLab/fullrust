//! Allocator memory-growth regressions (December 2026 audit): memory must stay
//! bounded under thread churn, pages emptied by frees on another thread must be
//! reusable / returned, and over-aligned small objects must not get one
//! mapping each. RSS checks are skipped under qemu-user (RSS is qemu's own).

use std::alloc::{alloc, dealloc, Layout};
use std::sync::mpsc;

fn statm_rss() -> usize {
    let s = std::fs::read_to_string("/proc/self/statm").unwrap();
    s.split(' ').nth(1).unwrap().parse::<usize>().unwrap() * 4096
}
fn maps() -> usize {
    std::fs::read_to_string("/proc/self/maps").unwrap().lines().count()
}
fn under_qemu() -> bool {
    let host = std::fs::read_to_string("/proc/sys/kernel/arch").unwrap_or_default();
    let host = host.trim();
    let ours = std::env::consts::ARCH;
    !host.is_empty() && host != ours && !(ours == "x86" && host == "x86_64")
}
const MB: usize = 1 << 20;

fn main() {
    let qemu = under_qemu();
    let mut failed = false;
    let mut check = |name: &str, ok: bool, detail: String| {
        println!("{} {name}: {detail}", if ok { "ok  " } else { "FAIL" });
        failed |= !ok;
    };

    // 1. Thread churn: each short-lived worker allocates 10 x 200 KB and hands
    //    one block to main, which keeps it. Live data grows by 200 KB per
    //    worker; the allocator must not grow by the worker's whole footprint.
    let workers = if qemu { 60 } else { 300 };
    let lay = Layout::from_size_align(200_000, 8).unwrap();
    let mut kept = Vec::new();
    let rss0 = statm_rss();
    for _ in 0..workers {
        let (tx, rx) = mpsc::channel::<usize>();
        std::thread::spawn(move || {
            let mut v: Vec<usize> = (0..10).map(|_| unsafe { alloc(lay) } as usize).collect();
            for &p in &v {
                unsafe { std::ptr::write_bytes(p as *mut u8, 1, lay.size()) };
            }
            tx.send(v.pop().unwrap()).unwrap();
            for p in v {
                unsafe { dealloc(p as *mut u8, lay) };
            }
        })
        .join()
        .unwrap();
        kept.push(rx.recv().unwrap());
    }
    let live = workers * lay.size();
    let grown = statm_rss().saturating_sub(rss0);
    if !qemu {
        check("thread churn keeps RSS near live data", grown < live * 2 + 32 * MB, format!("live {} MB, RSS grew {} MB", live / MB, grown / MB));
    }
    for p in kept.drain(..) {
        unsafe { dealloc(p as *mut u8, lay) };
    }

    // 2. Cross-thread free: main allocates 64 MB of 256-byte blocks, another
    //    thread frees them all; then main allocates a different size class.
    //    The emptied pages must be reused or returned, not kept forever.
    let small = Layout::from_size_align(256, 8).unwrap();
    let n = 64 * MB / 256;
    let blocks: Vec<usize> = (0..n)
        .map(|_| {
            let p = unsafe { alloc(small) };
            unsafe { *p = 1 };
            p as usize
        })
        .collect();
    std::thread::spawn(move || {
        for p in blocks {
            unsafe { dealloc(p as *mut u8, small) };
        }
    })
    .join()
    .unwrap();
    let other = Layout::from_size_align(1000, 8).unwrap();
    let again: Vec<usize> = (0..n / 4)
        .map(|_| {
            let p = unsafe { alloc(other) };
            unsafe { *p = 1 };
            p as usize
        })
        .collect();
    for p in again {
        unsafe { dealloc(p as *mut u8, other) };
    }
    let rss = statm_rss();
    if !qemu {
        check("pages freed by another thread are released", rss < rss0 + 48 * MB, format!("RSS {} MB (start {} MB)", rss / MB, rss0 / MB));
    }

    // 3. Over-aligned small objects share pages (no mapping per object).
    let m0 = maps();
    let al = Layout::from_size_align(64, 128).unwrap();
    let v: Vec<usize> = (0..20_000)
        .map(|_| {
            let p = unsafe { alloc(al) };
            assert_eq!(p as usize % 128, 0, "misaligned");
            p as usize
        })
        .collect();
    let m = maps();
    check("128-aligned 64-byte objects share mappings", m < m0 + 200, format!("maps {m0} -> {m}"));
    for p in v {
        unsafe { dealloc(p as *mut u8, al) };
    }

    if failed {
        println!("FAILED");
        std::process::exit(1);
    }
    println!("OK: allocator memory stays bounded");
}
