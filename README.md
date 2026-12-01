# fullrust

**Compile unmodified Rust crates into fully-static, libc-free Linux binaries.**

fullrust is a patched Rust toolchain whose standard library talks to the Linux
kernel through raw `syscall` instructions instead of libc. An **ordinary crate —
no code changes, no attributes, no `fullrust` dependency** — compiles to a static
`x86_64-unknown-linux-fullrust` ELF that links **no libc and no C runtime**: no
interpreter (`PT_INTERP`), no `.dynamic` section, zero `NEEDED` libraries. The
only thing the binary needs to run is the Linux kernel. The same works for
**aarch64, i686 and armv7** Linux (see [Targets](#targets)).

You use it as a **GitHub Action** or a **Docker image** — no local toolchain to
install, no nightly, no `-Z build-std`, no target JSON.

```rust
// src/main.rs — a completely ordinary program
use std::collections::BTreeMap;
fn main() {
    let mut counts = BTreeMap::new();
    for w in "the quick brown fox the fox".split_whitespace() {
        *counts.entry(w).or_insert(0) += 1;
    }
    println!("{counts:?}");
}
```

```console
$ file    target/x86_64-unknown-linux-fullrust/release/wordcount
ELF 64-bit LSB executable, x86-64, statically linked
$ ldd     target/x86_64-unknown-linux-fullrust/release/wordcount
        not a dynamic executable
$ readelf -d target/x86_64-unknown-linux-fullrust/release/wordcount
There is no dynamic section in this file.
```

Anything that reaches for a C library fails at **link** time — pure-Rust code
links, FFI into a `.so` does not. That's an intended guard-rail, not a bug.

---

## Use it in a GitHub workflow

One step. It runs the fullrust toolchain image against your checked-out crate and
leaves the binary under `target/x86_64-unknown-linux-fullrust/release/`.

```yaml
- uses: actions/checkout@v6
- uses: KarpelesLab/fullrust@master
  with:
    args: --release --bin myapp
```

For another architecture, set `target:` (the binary then lands under
`target/<triple>/release/`):

```yaml
- uses: KarpelesLab/fullrust@master
  with:
    target: aarch64-unknown-linux-fullrust
    args: --release --bin myapp
```

### Attach a static binary to a GitHub Release

```yaml
name: Release
on:
  push:
    tags: ["v*"]          # or: release: { types: [published] }

permissions:
  contents: write          # required to upload release assets

jobs:
  linux-x86_64-static:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v6

      - name: Build the libc-free static binary
        uses: KarpelesLab/fullrust@master
        with:
          args: --release --bin myapp

      - name: Package + attach
        run: |
          tar -C target/x86_64-unknown-linux-fullrust/release \
              -czf "myapp-${{ github.ref_name }}-linux-x86_64-static.tar.gz" myapp
      - uses: softprops/action-gh-release@v2
        with:
          files: myapp-*-linux-x86_64-static.tar.gz
```

### Action inputs

| input | default | meaning |
|---|---|---|
| `command` | `build` | cargo subcommand: `build`, `test`, `run`, `clippy`, … |
| `args` | `--release` | extra cargo args, e.g. `--release --bin myapp --no-default-features` |
| `target` | *(image default: `x86_64-unknown-linux-fullrust`)* | the target triple — see [Targets](#targets) |
| `working-directory` | `.` | the crate to build |
| `image` | `ghcr.io/karpeleslab/fullrust:latest` | pin a Rust version (see [Versions](#versions)) |
| `no-ecosystem` | `false` | skip the ecosystem `[patch.crates-io]` injection (getrandom, rustix, mio, tokio, socket2, memmap2) |

---

## Use it as a `container:` job

The image bakes the toolchain into its environment (`RUSTC`, `CARGO_BUILD_TARGET`,
a `CARGO_HOME` carrying the ecosystem `[patch]`), so a **plain `cargo build` is
already a fullrust build** — the same static, libc-free binary the action
produces:

```yaml
jobs:
  build:
    runs-on: ubuntu-latest
    container: ghcr.io/karpeleslab/fullrust:latest
    steps:
      - uses: actions/checkout@v6
      - run: cargo build --release
      # another target: CARGO_BUILD_TARGET=aarch64-unknown-linux-fullrust cargo build --release
```

## Build locally with Docker

No toolchain install — mount your crate and build:

```console
docker run --rm -v "$PWD":/src ghcr.io/karpeleslab/fullrust:latest build --release
# `test`, `run`, `clippy` work the same way; run `bash` for an interactive shell.
```

The binary lands in your crate's `target/x86_64-unknown-linux-fullrust/release/`.
Pick another target with `CARGO_BUILD_TARGET`:

```console
docker run --rm -v "$PWD":/src -e CARGO_BUILD_TARGET=aarch64-unknown-linux-fullrust \
    ghcr.io/karpeleslab/fullrust:latest build --release
# → target/aarch64-unknown-linux-fullrust/release/
```

---

## Targets

| target | arch | notes |
|---|---|---|
| `x86_64-unknown-linux-fullrust` | x86-64 | the default |
| `aarch64-unknown-linux-fullrust` | 64-bit Arm (ARMv8-A) | |
| `i686-unknown-linux-fullrust` | 32-bit x86 (Pentium 4 / SSE2) | |
| `armv7-unknown-linux-fullrusteabihf` | ARMv7-A, hard-float | **`panic = abort`**: no unwinding, so no `catch_unwind` |

Every image ships all of them; the default is set by `CARGO_BUILD_TARGET`
(image env) and changed with the action's `target:` input, `docker run -e
CARGO_BUILD_TARGET=…`, or the variable in a `container:` job. `docker run --rm
ghcr.io/karpeleslab/fullrust:<tag> cat /opt/fullrust/targets` lists what an
image has — images built before multi-arch support have only x86_64.

`cargo run` / `cargo test` work for every target inside the image: i686 runs
natively on an x86-64 host, and the image bundles `qemu-aarch64`/`qemu-arm` as
cargo's runner for aarch64 and armv7. To run those binaries on an x86-64 host
outside the image, install qemu-user (`apt install qemu-user-static
binfmt-support` registers it, so they then start like native ones).

---

## Versions

Images are published per Rust minor, plus `latest` (the newest):

```
ghcr.io/karpeleslab/fullrust:1.91   …   :1.100   :latest
```

`:<minor>` and `:latest` move to each new build (e.g. when the ecosystem bundle
changes). Every build is also tagged `:<minor>-<commit>` (e.g. `:1.98-33782b9`),
which never moves: pin that, or a digest, for reproducible builds.

Each minor is built from its newest upstream point release (e.g. `:1.99` is
Rust 1.99.1). When upstream ships a new point release, CI rebuilds that minor
and moves its tag automatically.

fullrust supports the **10 newest Rust minors**. When a new one is added, the
oldest is dropped: its last `:<minor>` image stays pullable but gets no more
fixes. 1.88–1.90 were dropped with the 1.100 release.

If you pinned an older build, move to a current one. Earlier 1.95–1.98 builds
turned `std::process::exit(N)` into an abort, and before the libm fix every
version failed to link code that LLVM turns into a `sincos` call (`x.sin_cos()`,
or `sin(x)` and `cos(x)` together). Both are fixed, and the toolchain CI gates
publishing on regression tests for them (`test-regress`) and on the
`os::unix`/`os::linux` suite (`test-osunix`). Builds before the fix for issue #6
never unmapped the stack and TLS block of a thread that wasn't joined (a
dropped `JoinHandle`, every `thread::scope` thread), so a long-running process
that keeps spawning such threads eventually fails with `ENOMEM`;
`test-threadleak` now gates that too.

They're public — no login to pull. Pin one via the action's `image:` input, the
`container:` image, or the `docker run` tag. The action defaults to `:latest`
(the newest minor, currently 1.100); pin a minor (`image:
ghcr.io/karpeleslab/fullrust:1.99`) or an immutable `:<minor>-<commit>` tag to
stay put.

---

## What works

An unmodified crate gets the **real** standard library, with its platform backend
rewritten on raw syscalls:

- **Threads & sync** — `std::thread` (`clone`-backed, per-thread stacks), futex
  `Mutex`/`Condvar`/`RwLock`, native `thread_local!` (`%fs`/TCB TLS).
- **Files & directories**, and **`std::process::Command`** (`fork`+`execve`,
  pipes, `wait`).
- **Networking** — TCP/UDP with a self-contained DNS resolver (`/etc/hosts` +
  `/etc/resolv.conf`, no NSS).
- **Panics unwind** (`catch_unwind`, `Drop` during unwind; armv7 is
  `panic = abort`), and
  `RUST_BACKTRACE=1` prints **symbolized backtraces** — with no libunwind and no
  libc, via an in-tree pure-Rust unwinder.
- **Math** — the full C libm, in pure Rust (rust-lang's `libm`, shipped in
  compiler-builtins): every function has its C name (`sincos`, `frexp`,
  `modf`, `remquo`, `lgamma`, `jn`, …), so calls LLVM generates and crates'
  `extern "C"` declarations link. Only the functions a binary uses are linked in.
- **`std::os::unix` and `std::os::linux`** — the same APIs as on Linux, on every
  version 1.91–1.100: `unix::fs` (`PermissionsExt`, `MetadataExt`,
  `OpenOptionsExt`, `FileExt`, `symlink`, `chown`, `chroot`, `mkfifo`, …),
  `unix::process` (`CommandExt`: `uid`/`gid`/`groups`/`pre_exec`/`exec`/`arg0`/
  `process_group`/`setsid`; `ExitStatusExt`), `unix::net` (`UnixStream`/
  `UnixListener`/`UnixDatagram`, abstract addresses, `peer_cred`, fd/credential
  passing), `unix::{io, ffi, thread, raw, prelude}`, and `linux::{fs, net,
  process (PidFd), raw}`. Plus **`std::os::fd`** (`AsFd`/`OwnedFd`/`AsRawFd`/…).
- **Talking to the kernel directly** — see [below](#raw-syscalls-and-exec).
- **Dependencies** — pure-Rust crates work as-is (e.g. `serde`/`serde_json`). The
  image auto-injects a `[patch.crates-io]` so the common not-quite-pure gateways
  build libc-free too: `getrandom` 0.2/0.4 (and thus `rand`, `uuid`), `rustix`
  1.x, `mio` (incl. Unix-domain sockets), `tokio` (`features = ["full"]`:
  `net` incl. `net::unix`, `process`, `signal`, `fs`, …), and `socket2` 0.5/0.6
  (the full Linux API, plus `Socket::peer_cred`), and `memmap2` 0.9 (file and
  anonymous maps, `remap`, `advise`, …). Opt out with `no-ecosystem: true`. See the
  [ecosystem README](toolchain/fullrust-ecosystem/README.md).

### Raw syscalls and `exec`

With no libc, the `libc`/`nix` crates aren't available. Instead:

- **`std::os::unix` / `std::os::linux`** cover what std wraps (see above).
  `std::os::fullrust::{ffi, process}` are re-exports of the same `os::unix`
  items, so older code that uses them keeps working.
- **`std::os::fullrust::syscall`** — the raw escape hatch for *any* syscall:
  `syscall0`…`syscall6` make the raw syscall (`syscall`, `svc 0` or `int 0x80`)
  and turn a `-errno` return into an `io::Error`. It also has `nr` (the
  target's complete syscall table, generated from the kernel's) and
  `errno` (the Linux error numbers). It needs
  `#[cfg(target_os = "fullrust")]` in portable code.
- **`rustix`** (1.x, from the bundled ecosystem) — typed, safe wrappers such as
  `mmap`, `ioctl`, `setsid`, `prctl`, `memfd`, `epoll` and `timerfd`, on its own
  libc-free backend.

```rust
use std::os::unix::process::CommandExt;
use std::os::fullrust::syscall::{self, nr};
use std::process::Command;

// A kernel call std doesn't wrap:
let tid = unsafe { syscall::syscall0(nr::GETTID) }?;

// Replace the current process image (execve). Only returns on failure:
let err = Command::new("/bin/sh").arg0("sh").args(["-c", "echo hi"]).exec();
```

## Limitations

- **Linux only**: x86-64, AArch64, i686 and ARMv7 (hard-float). armv7 is
  `panic = abort` (32-bit Arm's EHABI unwinding isn't implemented).
- **Static only** — no dynamic linking; FFI into a `.so` cannot link (by design).
- **Not the `unix` target family.** `cfg(unix)` is false — that's exactly what
  keeps the build graph libc-free. `std::os::unix` *exists*, but a third-party
  crate that gates its code on `cfg(unix)` won't see it without a cfg
  broadening (`any(unix, target_os = "fullrust")`). The ecosystem `[patch]`
  does this for the gateways above. Crates that gate their **own** OS code on
  `cfg(unix)` stay unsupported until they get the same fix, even when they use
  rustix: e.g. `tempfile`'s `tempfile()`/`NamedTempFile`,
  `polling`/`async-io`, `cap-std`, `procfs`. Most pure-Rust crates need
  nothing.
- **Ecosystem gaps:** crates that use `signal-hook`/`signal-hook-registry`
  directly (rather than through tokio) don't build, and tokio's unstable
  `io-uring`/`taskdump` stay off. `parking_lot` uses a spinning thread parker.
- **Small std differences:** `JoinHandleExt::as_pthread_t` returns the kernel
  tid (there is no libpthread), and `io::copy` doesn't use the
  `copy_file_range`/`sendfile` fast path. APIs that are unstable upstream too
  (`peer_credentials_unix_socket`, `linux_pidfd`, `unix_socket_ancillary_data`)
  need their feature gates; the image sets `RUSTC_BOOTSTRAP=1`.

---

## Why a standalone `std` (the Go "no-cgo" model)

fullrust gives the standard library its **own platform backend on Linux
syscalls**, instead of routing it through the platform libc. This is the same
architecture as the **Go runtime**: Go issues syscalls itself and only touches
libc when you opt into cgo. fullrust is, in effect, *Rust with cgo off* — the
binary's only boundary to the outside world is the `syscall` instruction. It is
still the real `std`, so ordinary crates compile unchanged.

The deciding principle is **keeping Rust's guarantees end-to-end, all the way to
the kernel** — which a pure-Rust *libc shim* (the Eyra / `c-scape` model) gives
up at a C-shaped wall in the middle of every OS interaction:

- **Zero-cost abstraction survives only without the wall.** `io::Write::write` →
  `syscall` inlines and monomorphizes end to end. An `extern "C"` libc seam is
  opaque to the optimizer — it can't be inlined or specialized across, so you
  forfeit exactly that benefit at exactly the wrong place.
- **Rust types all the way down.** I/O returns `Result`; buffers are slices;
  errors are values — not raw `*mut u8`, `c_int`, NUL-terminated strings and a
  thread-local `errno`, with a double-translation tax on every call.
- **A tiny `unsafe` surface instead of a vast one.** The `unsafe` is the handful
  of `syscall` sites, not an entire glibc-shaped ABI (symbol versioning, struct
  layouts, the TLS model, the `__libc_start_main` handshake) that a shim must
  reproduce exactly or hit UB.

The one accepted cost, like Go: programs target fullrust's std rather than being
able to link arbitrary C libraries. (Pure `no_std + alloc` crates still work
as-is; only code that needs OS services *through* libc is excluded — on purpose.)

---

## How it's built (internals)

fullrust is a source overlay on the Rust compiler that adds the built-in
`*-unknown-linux-fullrust*` targets (see [Targets](#targets)) and a `std::sys` backend on raw syscalls
(the allocator, native TLS, threads, fs/net/process, the pure-Rust unwinder and
backtraces), packaged as a thin Docker image around the prebuilt toolchain. It
tracks released Rust versions (the 10 newest minors, currently 1.91–1.100).

See [`toolchain/README.md`](toolchain/README.md) for the design, the
syscall-backed platform layer, and how the overlay is built and ported across
Rust versions.

### Retired: `cargo-fullrust` / `purestd`

fullrust started as a `no_std` runtime crate (`fullrust` on crates.io) plus a
separate standard library (`purestd`), driven by a `cargo fullrust` subcommand
(`cargo-fullrust` on crates.io) with nightly `-Z build-std` and an
`x86_64-fullrust-linux` target JSON. That approach is **retired** and no longer
maintained: the toolchain above gives unmodified crates the real `std`, and is
what the action and images ship. If you installed `cargo-fullrust`, switch to the
[GitHub Action](#use-it-in-a-github-workflow) or the
[Docker image](#build-locally-with-docker). The old code remains in git history.

## License

MIT OR Apache-2.0.
