#!/usr/bin/env bash
# Thin convenience wrapper for the fullrust toolchain image.
#
# rustc, the target, the ecosystem [patch.crates-io] (getrandom, rustix, socket2,
# mio, tokio, memmap2 forks — see toolchain/fullrust-ecosystem), and
# RUSTC_BOOTSTRAP are all baked into the image env + CARGO_HOME config, so a
# plain `cargo build` is already a fullrust build (the same build a GitHub
# `container:` job gets). This wrapper only chooses cargo-vs-verbatim and honors
# the FULLRUST_NO_ECOSYSTEM escape hatch.
#
#   docker run --rm -v "$PWD:/src" ghcr.io/karpeleslab/fullrust:latest            # build --release
#   docker run --rm -v "$PWD:/src" ghcr.io/karpeleslab/fullrust:latest test
#   docker run --rm -v "$PWD:/src" -it ghcr.io/karpeleslab/fullrust:latest bash   # escape hatch
#   docker run --rm -v "$PWD:/src" -e CARGO_BUILD_TARGET=aarch64-unknown-linux-fullrust \
#       ghcr.io/karpeleslab/fullrust:latest                                       # another target
#
# Env:
#   FULLRUST_NO_ECOSYSTEM=1   build against unpatched upstream crates (no ecosystem forks)
#   CARGO_BUILD_TARGET=…      override the target triple (one of /opt/fullrust/targets)
set -euo pipefail

# A fullrust triple this image has no std for would fail deep inside cargo with
# "can't find crate for `std`"; say which targets exist instead. (Non-fullrust
# triples, e.g. the host's, are left to cargo.)
check_target() {
  local t="${CARGO_BUILD_TARGET:-}" list=/opt/fullrust/targets
  case "$t" in *fullrust*) ;; *) return 0 ;; esac
  [ -f "$list" ] || return 0
  grep -qxF "$t" "$list" && return 0
  echo "fullrust: this image has no std for CARGO_BUILD_TARGET=$t; it ships: $(tr '\n' ' ' < "$list")" >&2
  exit 1
}

# Opt out of the ecosystem patches by pointing at a config-less CARGO_HOME
# (rustc + target still come from the image env).
[ -n "${FULLRUST_NO_ECOSYSTEM:-}" ] && export CARGO_HOME=/opt/fullrust/cargo-noeco

# No args at all → `cargo build` (the Dockerfile CMD normally supplies these).
[ $# -eq 0 ] && set -- build

sub="$1"
case "$sub" in
  build|b|test|t|run|r|check|c|rustc|clippy|bench|doc|tree|metadata|update|fetch|add|remove|fix|vendor)
    check_target
    exec cargo "$@"
    ;;
  *)
    # Not a cargo subcommand — run verbatim (e.g. `bash`, a raw binary, …).
    exec "$@"
    ;;
esac
