//! Behaviours where fullrust std must match x86_64-unknown-linux-gnu std
//! (found by the December 2026 audit). Each check prints `ok`/`FAIL`; the
//! process exits non-zero if any failed. Child processes are this binary
//! re-executed with a mode argument.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static FAILED: AtomicBool = AtomicBool::new(false);

fn check(name: &str, ok: bool, detail: impl std::fmt::Debug) {
    if ok {
        println!("ok   {name}");
    } else {
        println!("FAIL {name}: {detail:?}");
        FAILED.store(true, Ordering::SeqCst);
    }
}

fn me() -> Command {
    Command::new(std::env::current_exe().unwrap())
}

fn scratch() -> PathBuf {
    let d = std::env::temp_dir().join(format!("compat-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn child_mode(mode: &str) -> bool {
    match mode {
        "argbytes" => {
            // Print each arg's bytes as hex.
            for a in std::env::args_os().skip(2) {
                println!("{}", a.as_bytes().iter().map(|b| format!("{b:02x}")).collect::<String>());
            }
        }
        "envbytes" => {
            let v = std::env::var_os("COMPAT_X").unwrap_or_default();
            println!("{}", v.as_bytes().iter().map(|b| format!("{b:02x}")).collect::<String>());
        }
        "closedout" => {
            // Started with fd 1 closed: a new file must not land on fd 1.
            let p = PathBuf::from(std::env::args_os().nth(2).unwrap());
            let mut f = std::fs::File::create(&p).unwrap();
            println!("STDOUT-LEAK");
            f.write_all(b"file-data").unwrap();
        }
        "closedin" => {
            // Started with fd 0 closed: a piped child stdin must still work.
            let mut c = Command::new("cat").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
            c.stdin.take().unwrap().write_all(b"piped-ok").unwrap();
            let out = c.wait_with_output().unwrap();
            std::fs::write(std::env::args_os().nth(2).unwrap(), &out.stdout).unwrap();
        }
        "tmpdir" => println!("{}", std::env::temp_dir().display()),
        "abort" => std::process::abort(),
        "setvar_eq" => std::env::set_var("K=V", "x"),
        "setvar_nul" => std::env::set_var("K", "a\0b"),
        _ => return false,
    }
    true
}

fn main() {
    if let Some(mode) = std::env::args().nth(1) {
        if child_mode(&mode) {
            return;
        }
    }
    let dir = scratch();

    // args / env keep raw bytes.
    let out = me().arg("argbytes").arg(OsString::from_vec(b"a\xffb".to_vec())).output().unwrap();
    check("non-UTF-8 argv bytes survive", String::from_utf8_lossy(&out.stdout).trim() == "61ff62", &out);
    let out = me().arg("envbytes").env("COMPAT_X", OsString::from_vec(b"\xff\xfe".to_vec())).output().unwrap();
    check("non-UTF-8 env bytes survive", String::from_utf8_lossy(&out.stdout).trim() == "fffe", &out);

    // Closed stdio fds are reopened on /dev/null at startup.
    let f = dir.join("closedout");
    let st = unsafe {
        me().arg("closedout").arg(&f).pre_exec(|| {
            std::os::fullrust::syscall::syscall1(std::os::fullrust::syscall::nr::CLOSE, 1).map(drop)
        })
    }
    .status()
    .unwrap();
    let got = std::fs::read(&f).unwrap_or_default();
    check("closed stdout: println! doesn't write into a new file", st.success() && got == b"file-data", (st, String::from_utf8_lossy(&got)));
    let f = dir.join("closedin");
    let st = unsafe {
        me().arg("closedin").arg(&f).pre_exec(|| {
            std::os::fullrust::syscall::syscall1(std::os::fullrust::syscall::nr::CLOSE, 0).map(drop)
        })
    }
    .status()
    .unwrap();
    let got = std::fs::read(&f).unwrap_or_default();
    check("closed stdin: piped child stdin still works", st.success() && got == b"piped-ok", (st, String::from_utf8_lossy(&got)));

    // remove_dir_all never follows a symlink, and handles trees deeper than PATH_MAX.
    let victim = dir.join("victim");
    std::fs::create_dir_all(&victim).unwrap();
    std::fs::write(victim.join("keep"), b"x").unwrap();
    let tree = dir.join("tree");
    std::fs::create_dir_all(tree.join("a")).unwrap();
    std::os::unix::fs::symlink(&victim, tree.join("a/link")).unwrap();
    std::fs::write(tree.join("a/file"), b"x").unwrap();
    let r = std::fs::remove_dir_all(&tree);
    check("remove_dir_all removes the tree", r.is_ok() && !tree.exists(), &r);
    check("remove_dir_all doesn't follow symlinks", victim.join("keep").exists(), ());
    let deep = dir.join("deep");
    let mut p = deep.clone();
    std::fs::create_dir_all(&deep).unwrap();
    std::env::set_current_dir(&deep).unwrap();
    let comp = "d".repeat(200);
    for _ in 0..30 {
        std::fs::create_dir(&comp).unwrap();
        std::env::set_current_dir(&comp).unwrap();
        p.push(&comp);
    }
    let cwd = std::env::current_dir();
    check("current_dir longer than 4096 bytes", cwd.as_ref().map(|c| c.as_os_str().len() > 6000).unwrap_or(false), cwd.as_ref().map(|c| c.as_os_str().len()));
    std::env::set_current_dir(&dir).unwrap();
    let r = std::fs::remove_dir_all(&deep);
    check("remove_dir_all on a tree deeper than PATH_MAX", r.is_ok() && !deep.exists(), &r);

    // fs::copy: to /dev/null works; the destination is created with the source mode.
    let src = dir.join("secret");
    std::fs::write(&src, vec![7u8; 1 << 20]).unwrap();
    std::fs::set_permissions(&src, std::fs::Permissions::from_mode(0o600)).unwrap();
    let r = std::fs::copy(&src, "/dev/null");
    check("fs::copy to /dev/null", matches!(r, Ok(1048576)), &r);
    let dst = dir.join("secret-copy");
    std::fs::copy(&src, &dst).unwrap();
    let m = std::fs::metadata(&dst).unwrap().permissions().mode();
    check("Permissions::mode() keeps the file-type bits", m == 0o100600, format!("{m:o}"));

    // canonicalize of a pipe fd is NotFound, like realpath.
    let (r, _w) = std::io::pipe().unwrap();
    use std::os::fd::AsRawFd;
    let c = std::fs::canonicalize(format!("/proc/self/fd/{}", r.as_raw_fd()));
    check("canonicalize(pipe) is an error", c.is_err(), &c);

    // temp_dir honours TMPDIR.
    let out = me().arg("tmpdir").env("TMPDIR", "/var/tmp").output().unwrap();
    check("temp_dir() honours TMPDIR", String::from_utf8_lossy(&out.stdout).trim() == "/var/tmp", &out);

    // abort() dies of SIGABRT.
    let st = me().arg("abort").stderr(Stdio::null()).status().unwrap();
    check("process::abort raises SIGABRT", st.signal() == Some(6), st);

    // set_var rejects '=' in the key and NUL anywhere (panics, like gnu).
    for m in ["setvar_eq", "setvar_nul"] {
        let st = me().arg(m).stderr(Stdio::null()).status().unwrap();
        check(&format!("set_var rejects bad input ({m})"), !st.success(), st);
    }

    // strerror text for errnos beyond the common ones.
    let e = std::io::Error::from_raw_os_error(26).to_string();
    check("ETXTBSY message", e.starts_with("Text file busy"), &e);

    // SystemTime before 1970.
    let before = UNIX_EPOCH.checked_sub(Duration::from_secs(86400));
    check("SystemTime before the epoch", before.is_some(), before);
    let old = dir.join("old");
    std::fs::write(&old, b"x").unwrap();
    let t1960 = UNIX_EPOCH - Duration::from_secs(315_651_600);
    std::fs::File::options().write(true).open(&old).unwrap().set_modified(t1960).unwrap();
    let m = std::fs::metadata(&old).unwrap().modified().unwrap();
    check("pre-1970 mtime round-trips", m == t1960, (m, t1960));
    check("SystemTime ordering across the epoch", t1960 < UNIX_EPOCH && UNIX_EPOCH < SystemTime::now(), ());
    check("pre-epoch duration_since", UNIX_EPOCH.duration_since(t1960).ok() == Some(Duration::from_secs(315_651_600)), ());

    // "Forever" waits really wait.
    let flag = Arc::new(AtomicBool::new(false));
    let f2 = flag.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::MAX);
        f2.store(true, Ordering::SeqCst);
    });
    let pair = Arc::new((Mutex::new(()), Condvar::new()));
    let (p2, f3) = (pair.clone(), flag.clone());
    std::thread::spawn(move || {
        let g = p2.0.lock().unwrap();
        let _ = p2.1.wait_timeout_while(g, Duration::MAX, |_| true);
        f3.store(true, Ordering::SeqCst);
    });
    let f4 = flag.clone();
    std::thread::spawn(move || {
        std::thread::park_timeout(Duration::MAX);
        // Spurious wakeups are allowed; count only a quick return loop.
        let t = Instant::now();
        let mut n = 0;
        while t.elapsed() < Duration::from_millis(100) {
            std::thread::park_timeout(Duration::MAX);
            n += 1;
        }
        if n > 1000 {
            f4.store(true, Ordering::SeqCst);
        }
    });
    let t = Instant::now();
    std::thread::sleep(Duration::from_millis(300));
    check("sleep/wait_timeout/park_timeout(Duration::MAX) don't return early", !flag.load(Ordering::SeqCst), ());
    check("thread::sleep(300ms) slept at least 300ms", t.elapsed() >= Duration::from_millis(300), t.elapsed());

    // available_parallelism is sane.
    let n = std::thread::available_parallelism();
    check("available_parallelism", n.is_ok(), &n);

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::io::stdout().flush();
    let mut s = String::new();
    let _ = std::io::empty().read_to_string(&mut s);
    let _ = Path::new("/");
    if FAILED.load(Ordering::SeqCst) {
        println!("FAILED");
        std::process::exit(1);
    }
    println!("OK: all compat checks passed");
    std::process::exit(0); // background "forever" threads are still sleeping
}
