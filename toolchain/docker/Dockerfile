# fullrust toolchain image — compile any Cargo project into a static, libc-free
# `x86_64-unknown-linux-fullrust` binary (the default), or for any other
# fullrust target the toolchain ships — `aarch64-unknown-linux-fullrust`,
# `i686-unknown-linux-fullrust`, `armv7-unknown-linux-fullrusteabihf` — by
# setting CARGO_BUILD_TARGET. /opt/fullrust/targets lists this image's targets.
#
# Like KarpelesLab/decryptd, this image is a thin package around a published
# release asset: it downloads the prebuilt fullrust stage1 toolchain tarball
# (rustc + host & fullrust sysroots + rust-lld + the bootstrap cargo) and adds
# the ecosystem bundle + entrypoint. The heavy toolchain build runs once in the
# `fullrust toolchain` workflow (which attaches the tarball to a release); this
# Dockerfile just repackages it, so the image rebuilds in seconds — e.g. when
# only the ecosystem bundle changes — without rebuilding the compiler.
#
# Build context is `toolchain/`; built in CI by docker/fullrust-image.yml via
# docker/build-push-action with --build-arg FULLRUST_TOOLCHAIN_URL=<asset>.
#
# rustc, target, the ecosystem patches, and RUSTC_BOOTSTRAP are baked into the
# image env + cargo config, so a plain `cargo build` here is already a fullrust
# build — the composite action (`docker run …`) and a GitHub `container:` job
# running a raw `cargo build` produce the IDENTICAL build.

# Node.js (what actions/checkout@v6 targets — node 24) so GitHub `container:`
# jobs can run JS actions in-container. Lean: just the node binary; its
# libstdc++6/libc deps come from build-essential. The bookworm-built node binary
# runs fine on the newer trixie base (forward-compatible glibc/libstdc++).
FROM node:24-bookworm-slim AS node

# qemu-user for `cargo run`/`cargo test` on the non-x86 fullrust targets (wired
# up below as cargo's per-target runner). Only the two emulators we need are
# taken from Debian's (static) qemu-user package — ~30 MB instead of the whole
# package; i686 binaries run natively on the x86_64 host.
FROM debian:trixie-slim AS qemu
RUN set -eux; \
    apt-get update; \
    cd /tmp; apt-get download qemu-user; \
    dpkg-deb -x qemu-user_*.deb /tmp/x; \
    mkdir -p /qemu; \
    cp /tmp/x/usr/bin/qemu-aarch64 /tmp/x/usr/bin/qemu-arm /qemu/; \
    /qemu/qemu-aarch64 --version

# Trixie (glibc 2.41 / libstdc++ from GCC 14), NOT bookworm: the host rustc/cargo
# shipped in the toolchain asset are built on the ubuntu-24.04 CI runner and
# require GLIBC_2.39 + GLIBCXX_3.4.32, which bookworm (glibc 2.36 / GCC 12) lacks.
# `fullrust-toolchain.yml` pins runs-on: ubuntu-24.04 so this floor stays fixed.
FROM debian:trixie-slim

# Host toolchain for build scripts / proc-macros + cargo's libgcc_s + node's
# libstdc++6 + TLS roots + git; curl to fetch the toolchain tarball at build.
RUN apt-get update && apt-get install -y --no-install-recommends \
        build-essential ca-certificates git curl \
    && rm -rf /var/lib/apt/lists/*

COPY --from=node /usr/local/bin/node /usr/local/bin/node
COPY --from=qemu /qemu/ /opt/fullrust/qemu/

# The prebuilt stage1 toolchain + bootstrap cargo, a GitHub release asset (the
# tarball extracts to `stage1/` + `cargo`; its sysroot holds std for the host
# and every fullrust target). Override to pin a specific version.
ARG FULLRUST_TOOLCHAIN_URL
RUN set -eux; \
    test -n "${FULLRUST_TOOLCHAIN_URL}"; \
    mkdir -p /opt/fullrust; \
    curl -fSL --retry 5 --retry-delay 3 --retry-all-errors "${FULLRUST_TOOLCHAIN_URL}" \
      | tar -xz --no-same-owner -C /opt/fullrust; \
    mv /opt/fullrust/cargo /usr/local/bin/cargo; \
    chmod +x /usr/local/bin/cargo

# Ecosystem bundle (getrandom, rustix, socket2, mio, tokio, memmap2 forks) + entrypoint, from the
# repo (context = toolchain/). Generate the cargo config that patches those
# crates for fullrust: patch KEY = dir name (so two majors of one crate coexist),
# `package` = the real crate name cargo matches by version.
COPY fullrust-ecosystem /opt/fullrust/ecosystem
COPY docker/entrypoint.sh /usr/local/bin/fullrust-build
RUN set -eux; \
    mkdir -p /opt/fullrust/cargo /opt/fullrust/cargo-noeco; \
    { echo "# Generated: ecosystem [patch.crates-io] for the fullrust target."; \
      echo "[patch.crates-io]"; \
      for d in /opt/fullrust/ecosystem/crates/*/; do \
        dir="$(basename "$d")"; \
        pkg="$(sed -n 's/^name *= *"\([^"]*\)".*/\1/p' "$d/Cargo.toml" | head -1)"; \
        echo "\"$dir\" = { path = \"/opt/fullrust/ecosystem/crates/$dir\", package = \"$pkg\" }"; \
      done; } > /opt/fullrust/cargo/config.toml; \
    chmod +x /usr/local/bin/fullrust-build

# CARGO_BUILD_TARGET is the default target; override it (`docker run -e
# CARGO_BUILD_TARGET=aarch64-unknown-linux-fullrust …`, or the action's
# `target:` input) to build for another fullrust target. The runners make
# `cargo run`/`cargo test` work for the non-x86 ones (harmless if absent).
ENV FULLRUST_HOME=/opt/fullrust \
    RUSTC=/opt/fullrust/stage1/bin/rustc \
    CARGO_BUILD_TARGET=x86_64-unknown-linux-fullrust \
    CARGO_HOME=/opt/fullrust/cargo \
    RUSTC_BOOTSTRAP=1 \
    CARGO_TARGET_AARCH64_UNKNOWN_LINUX_FULLRUST_RUNNER=/opt/fullrust/qemu/qemu-aarch64 \
    CARGO_TARGET_ARMV7_UNKNOWN_LINUX_FULLRUSTEABIHF_RUNNER=/opt/fullrust/qemu/qemu-arm

# Record which fullrust targets this toolchain has std for (older toolchains:
# x86_64 only) in /opt/fullrust/targets — the entrypoint validates
# CARGO_BUILD_TARGET against it — and smoke-test each one.
RUN set -eux; \
    for d in /opt/fullrust/stage1/lib/rustlib/*fullrust*/lib; do \
      t="${d%/lib}"; echo "${t##*/}"; \
    done | sort > /opt/fullrust/targets; \
    cat /opt/fullrust/targets; \
    grep -qx "$CARGO_BUILD_TARGET" /opt/fullrust/targets; \
    for t in $(cat /opt/fullrust/targets); do \
      "$RUSTC" --print target-list | grep -qx "$t"; \
    done; \
    cargo --version >/dev/null; \
    node --version >/dev/null; \
    /opt/fullrust/qemu/qemu-arm --version >/dev/null

WORKDIR /src
ENTRYPOINT ["/usr/local/bin/fullrust-build"]
CMD ["build", "--release"]
