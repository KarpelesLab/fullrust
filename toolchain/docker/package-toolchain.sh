#!/usr/bin/env bash
# Package a built stage1 + the bootstrap cargo into the release-asset tarball the
# Dockerfile downloads. Run ../build-fork.sh first. The tarball extracts to
# `stage1/` + `cargo` (matching the Dockerfile's `tar -xz -C /opt/fullrust`).
# It carries every target std was built for (host x86_64-unknown-linux-gnu +
# each fullrust target); the `x86_64` in its name is the HOST the compiler runs on.
#
# Usage:  ./package-toolchain.sh [minor] [out.tar.gz]
#   ./package-toolchain.sh 1.100 fullrust-toolchain-1.100-x86_64.tar.gz
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/.." && pwd)"
MINOR="${1:-1.100}"
OUT="${2:-fullrust-toolchain-$MINOR-x86_64.tar.gz}"
BUILD="$ROOT/rust-$MINOR/build/x86_64-unknown-linux-gnu"

[[ -d "$BUILD/stage1" ]]        || { echo "missing $BUILD/stage1 — run $ROOT/build-fork.sh first" >&2; exit 1; }
[[ -x "$BUILD/stage0/bin/cargo" ]] || { echo "missing bootstrap cargo $BUILD/stage0/bin/cargo" >&2; exit 1; }

# shellcheck source=../targets.sh
. "$ROOT/targets.sh"
targets="$(fr_sysroot_targets "$BUILD/stage1" | paste -sd' ')"
[[ " $targets " == *" $FR_DEFAULT_TARGET "* ]] || { echo "no $FR_DEFAULT_TARGET std in $BUILD/stage1" >&2; exit 1; }
[[ -d "$BUILD/stage1/lib/rustlib/x86_64-unknown-linux-gnu/lib" ]] || { echo "no host std in $BUILD/stage1" >&2; exit 1; }
echo "packaging stage1 with std for: x86_64-unknown-linux-gnu (host) $targets"

# Tar directly from the build tree (no copy — /tmp is often a different fs, so a
# hardlink staging fails cross-device). Multiple `-C` place `stage1/` and `cargo`
# at the archive root.
tar -czf "$OUT" \
  -C "$BUILD"            stage1 \
  -C "$BUILD/stage0/bin" cargo
echo "wrote $OUT ($(du -h "$OUT" | cut -f1))"
