#!/usr/bin/env bash
# Build the fullrust fork toolchain for a given Rust version:
#   1. clone rust-lang/rust at the tag (if not already present),
#   2. apply our source overlay (patches/fullrust-<minor>.patch),
#   3. drop in the build config (bootstrap-<minor>.toml),
#   4. build stage1 + std for the host and EVERY fullrust target the overlay
#      registers (x86_64/aarch64/i686-unknown-linux-fullrust,
#      armv7-unknown-linux-fullrusteabihf — whichever this minor's overlay has).
#
# Usage:  ./build-fork.sh 1.100.0
#   FULLRUST_TARGETS=x86_64 ./build-fork.sh 1.100.0     # local: only some targets
#                                                       # (comma list, aliases ok)
# Then verify with:  ./run-tests.sh 1.100 --target all   (or ./link-and-test.sh 1.100)
set -euo pipefail

VER="${1:?usage: build-fork.sh <version, e.g. 1.100.0>}"
MINOR="${VER%.*}"                      # 1.100.0 -> 1.100
HERE="$(cd "$(dirname "$0")" && pwd)"
RUST="$HERE/rust-$MINOR"
PATCH="$HERE/patches/fullrust-$MINOR.patch"
CONFIG="$HERE/bootstrap-$MINOR.toml"
HOST=x86_64-unknown-linux-gnu
# shellcheck source=targets.sh
. "$HERE/targets.sh"

[[ -f "$PATCH" ]]  || { echo "missing overlay $PATCH" >&2; exit 1; }
[[ -f "$CONFIG" ]] || { echo "missing config $CONFIG" >&2; exit 1; }

if [[ ! -d "$RUST/.git" ]]; then
  echo "== cloning rust $VER =="
  # A restored build cache may have recreated $RUST/build without the source
  # (no .git), and git clone refuses a non-empty target. Preserve the cached
  # build/ (same-fs temp → the move is a rename, not a 2 GB copy), clone the
  # source fresh, then fold the build dir back in so the compile stays incremental.
  saved_build=""
  if [[ -d "$RUST/build" ]]; then
    saved_build="$(mktemp -d -p "$HERE")"
    mv "$RUST/build" "$saved_build/build"
  fi
  rm -rf "$RUST"
  git clone --depth 1 --branch "$VER" https://github.com/rust-lang/rust.git "$RUST"
  if [[ -n "$saved_build" ]]; then
    mv "$saved_build/build" "$RUST/build"
    rmdir "$saved_build"
  fi
fi

# The overlay patches vendored submodules; they must be checked out BEFORE the
# patch (x.py only initializes them later, at build time, too late for `git
# apply`). Which of these are actually submodules varies by version: stdarch was
# a submodule through 1.89 but de-vendored into the main tree in 1.90 (and
# std_detect moved to library/std_detect), so only init the ones this version
# actually registers. Keep this candidate list in sync with regen-overlay.sh.
echo "== initializing vendored submodules the overlay patches =="
for sm in library/backtrace library/stdarch; do
  if grep -qE "^[[:space:]]*path = ${sm}[[:space:]]*\$" "$RUST/.gitmodules" 2>/dev/null; then
    git -C "$RUST" submodule update --init "$sm"
  fi
done

# Apply the overlay unless it is already applied (reverse-check succeeds).
if git -C "$RUST" apply --check --reverse "$PATCH" 2>/dev/null; then
  echo "== overlay already applied =="
else
  echo "== applying overlay $PATCH =="
  git -C "$RUST" apply "$PATCH"
fi

cp "$CONFIG" "$RUST/bootstrap.toml"

# The fullrust targets to build std for: every one the overlay registers, or
# the FULLRUST_TARGETS subset (local quick builds).
mapfile -t SPEC_TARGETS < <(fr_spec_targets "$RUST")
[[ ${#SPEC_TARGETS[@]} -gt 0 ]] || { echo "the overlay registers no *-fullrust* target?" >&2; exit 1; }
if [[ -n "${FULLRUST_TARGETS:-}" ]]; then
  TARGETS=()
  IFS=, read -ra want <<<"$FULLRUST_TARGETS"
  for t in "${want[@]}"; do
    t="$(fr_resolve_target "$t")"
    printf '%s\n' "${SPEC_TARGETS[@]}" | grep -qxF "$t" \
      || { echo "$t is not registered by the $MINOR overlay (has: ${SPEC_TARGETS[*]})" >&2; exit 1; }
    TARGETS+=("$t")
  done
else
  TARGETS=("${SPEC_TARGETS[@]}")
fi

# Every target needs its LLVM backend. bootstrap's LLVM stamp only hashes the
# llvm-project commit, NOT `llvm.targets`, so an LLVM built (or restored from
# the CI cache) before a backend was added is silently reused and rustc then
# can't codegen for the new target. Check the config, then the built LLVM, and
# drop the stamp so bootstrap re-runs cmake (an incremental add, not a rebuild).
llvm_targets="$(sed -n 's/^[[:space:]]*targets[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' "$CONFIG" | head -n1)"
llvm_config="$RUST/build/$HOST/llvm/bin/llvm-config"
for t in "${TARGETS[@]}"; do
  b="$(fr_llvm_backend "$t")"
  if [[ -n "$llvm_targets" ]] && [[ ";$llvm_targets;" != *";$b;"* ]]; then
    echo "$CONFIG: llvm.targets = \"$llvm_targets\" lacks $b, needed for $t" >&2; exit 1
  fi
  if [[ -x "$llvm_config" ]] && [[ " $("$llvm_config" --targets-built) " != *" $b "* ]]; then
    echo "== cached LLVM was built without the $b backend: forcing an LLVM reconfigure =="
    rm -f "$RUST/build/$HOST/llvm/.llvm-stamp" "$RUST/build/$HOST/llvm/llvm-finished-building"
  fi
done

echo "== building stage1 + std for HOST ($HOST) + ${TARGETS[*]} =="
cd "$RUST"
# Build the host std too, in the SAME invocation: it must be in the sysroot or
# cargo can't compile build scripts / proc-macros (they run on the host) — real
# crates (serde, thiserror, …) then fail with `can't find crate for std`.
# Building a subset of targets alone drops the others from the stage1 sysroot.
BOOTSTRAP_SKIP_TARGET_SANITY=1 \
  python3 x.py build library \
    --target "$(IFS=,; echo "$HOST,${TARGETS[*]}")" --stage 1

echo "== done. verify with: $HERE/run-tests.sh $MINOR --target all =="
