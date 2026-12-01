//! Regression test for issue #6: a thread whose handle is never joined must
//! still have its stack and native-TLS block unmapped once it exits. Covers
//! dropped `JoinHandle`s, `thread::scope` (which never joins the native
//! handle), `JoinHandleExt::into_pthread_t`, and plain joins, then checks that
//! the number of mappings and the address-space size stay bounded.

use std::os::unix::thread::JoinHandleExt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const ROUNDS: usize = 500; // per kind; ~2 MiB of stack each if leaked

fn maps() -> usize {
    std::fs::read_to_string("/proc/self/maps").unwrap().lines().count()
}

fn vm_size_kib() -> usize {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = status.lines().find(|l| l.starts_with("VmSize:")).unwrap();
    line.split_whitespace().nth(1).unwrap().parse().unwrap()
}

/// Under qemu-user, VmSize is qemu's own host process (JIT buffers, host
/// thread stacks), not the guest's; /proc/self/maps is the guest's view.
fn under_qemu() -> bool {
    let host = std::fs::read_to_string("/proc/sys/kernel/arch").unwrap_or_default();
    let host = host.trim();
    let ours = std::env::consts::ARCH;
    !host.is_empty() && host != ours && !(ours == "x86" && host == "x86_64")
}

static RUNNING: AtomicUsize = AtomicUsize::new(0);

fn body() {
    RUNNING.fetch_add(1, Ordering::SeqCst);
    // Touch a thread-local so the TLS block is really used.
    thread_local!(static X: std::cell::Cell<u64> = const { std::cell::Cell::new(0) });
    X.with(|x| x.set(x.get() + 1));
    RUNNING.fetch_sub(1, Ordering::SeqCst);
}

/// Wait until every detached thread has finished its body (it may still be
/// on its way out of the kernel; the next spawn/drop reaps it).
fn settle() {
    let t = Instant::now();
    while RUNNING.load(Ordering::SeqCst) != 0 {
        assert!(t.elapsed() < Duration::from_secs(30), "threads did not finish");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn check(kind: &str, maps0: usize, vm0: usize) {
    settle();
    // Give exiting threads a moment, then one more spawn+join reaps them.
    std::thread::sleep(Duration::from_millis(50));
    std::thread::spawn(|| {}).join().unwrap();
    let (m, vm) = (maps(), vm_size_kib());
    println!("{kind:>12}: maps {maps0} -> {m}, VmSize {vm0} -> {vm} KiB");
    // A leak is 2 mappings and ~2 MiB per thread: 500 threads would add
    // ~1000 mappings and ~1 GiB. Allow slack for allocator segments and the
    // few threads that may still be exiting.
    assert!(m < maps0 + 64, "{kind}: mappings grew from {maps0} to {m} (leaked stacks?)");
    if !under_qemu() {
        assert!(vm < vm0 + 64 * 1024, "{kind}: VmSize grew from {vm0} to {vm} KiB (leaked stacks?)");
    }
}

fn main() {
    // Warm up allocator / runtime state before taking the baseline.
    for _ in 0..8 {
        std::thread::spawn(body).join().unwrap();
    }
    std::thread::scope(|s| {
        s.spawn(body);
    });
    let (maps0, vm0) = (maps(), vm_size_kib());

    for _ in 0..ROUNDS {
        std::thread::spawn(body).join().unwrap();
    }
    check("joined", maps0, vm0);

    for i in 0..ROUNDS {
        drop(std::thread::spawn(body));
        if i % 50 == 0 {
            settle();
        }
    }
    check("dropped", maps0, vm0);

    for _ in 0..ROUNDS {
        std::thread::scope(|s| {
            s.spawn(body);
            s.spawn(body);
        });
    }
    check("scoped", maps0, vm0);

    for i in 0..ROUNDS {
        let _tid = std::thread::spawn(body).into_pthread_t();
        if i % 50 == 0 {
            settle();
        }
    }
    check("into_pthread", maps0, vm0);

    // A handle dropped while its thread is still running must not free the
    // stack under it: park the thread, drop the handle, then let it go on
    // using its stack.
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let (done_tx, done_rx) = std::sync::mpsc::channel::<u64>();
    drop(std::thread::spawn(move || {
        let mut buf = [0u8; 64 * 1024];
        rx.recv().unwrap();
        for (i, b) in buf.iter_mut().enumerate() {
            *b = i as u8;
        }
        // Spawning and dropping from here runs the reaper while this
        // (handle-less) thread is still alive.
        drop(std::thread::spawn(|| {}));
        done_tx.send(buf.iter().map(|&b| b as u64).sum()).unwrap();
    }));
    std::thread::spawn(|| {}).join().unwrap(); // reaper runs; must skip the live thread
    tx.send(()).unwrap();
    let sum = done_rx.recv_timeout(Duration::from_secs(30)).unwrap();
    assert_eq!(sum, (0..64 * 1024u64).map(|i| i % 256).sum::<u64>());

    println!("OK: thread stacks and TLS blocks are reclaimed for joined, dropped, scoped and detached threads");
}
