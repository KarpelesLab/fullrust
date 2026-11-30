#!/usr/bin/env bash
# Link the freshly-built stage1 toolchain as a rustup toolchain, then build and
# run the test crate for a fullrust target, verifying the output is a
# statically-linked, libc-free ELF.
#
# Usage:  ./link-and-test.sh [minor] [target]
#   ./link-and-test.sh 1.100              # x86_64-unknown-linux-fullrust
#   ./link-and-test.sh 1.100 aarch64      # under qemu-user (see targets.sh)
set -euo pipefail

VER="${1:-1.100}"
HERE="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=targets.sh
. "$HERE/targets.sh"
RUST="$HERE/rust-$VER"
STAGE1="$RUST/build/x86_64-unknown-linux-gnu/stage1"
TOOLCHAIN="fullrust-$VER"
TARGET="$(fr_resolve_target "${2:-${FULLRUST_TARGET:-$FR_DEFAULT_TARGET}}")"

if [[ ! -x "$STAGE1/bin/rustc" ]]; then
  echo "stage1 rustc not found at $STAGE1/bin/rustc — build first" >&2
  exit 1
fi
fr_runner "$TARGET"

echo "== linking toolchain $TOOLCHAIN -> $STAGE1 =="
rustup toolchain link "$TOOLCHAIN" "$STAGE1"

echo "== fullrust targets with std: $(fr_sysroot_targets "$STAGE1" | paste -sd' ') =="
ls "$STAGE1/lib/rustlib/$TARGET/lib/" | head || true

echo "== building test crate for $TARGET =="
cd "$HERE/test-hello"
cargo "+$TOOLCHAIN" build --release --target "$TARGET"

BIN="target/$TARGET/release/hello-fullrust"
echo "== file =="
file "$BIN"
echo "== dynamic-section NEEDED (expect: none) =="
readelf -d "$BIN" 2>/dev/null | grep -i needed || echo "  (no NEEDED entries — no shared libs)"
fr_check_elf "$TARGET" "$BIN"
echo "== run ($FR_RUNNER_NOTE) =="
${FR_RUNNER[@]+"${FR_RUNNER[@]}"} ./"$BIN" one two three
echo "== exit code: $? =="
