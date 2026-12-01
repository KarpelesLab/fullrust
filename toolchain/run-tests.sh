#!/usr/bin/env bash
# Build and run test crates against a freshly-built stage1 toolchain (no rustup
# link needed: stage1 rustc + the bootstrap cargo from the same build tree).
# Each test crate exits non-zero on failure; the binary must also be a static,
# libc-free ELF (no INTERP/NEEDED) of the target's architecture.
#
# Usage:  ./run-tests.sh <minor> [--target T[,T…]|all] [test crates...]
#   ./run-tests.sh 1.100                          # x86_64, default crate set
#   ./run-tests.sh 1.100 --target aarch64         # one target (triple or alias)
#   ./run-tests.sh 1.100 --target all             # every fullrust target built
#   ./run-tests.sh 1.100 --target armv7 test-hello test-backtrace
# FULLRUST_TARGET=<T> is the same as --target <T>.
#
# Targets run natively (x86_64, i686 on an x86_64 host) or under qemu-user
# (aarch64, armv7): see fr_runner in targets.sh for how the runner is picked
# (CARGO_TARGET_<TRIPLE>_RUNNER, binfmt_misc, ~/.local/qemu, PATH). Crates that
# need unwinding (test-unwind) are skipped on panic=abort targets (armv7).
# Crates with their own run.sh (test-backtrace, test-stackoverflow) are run
# through it.
set -euo pipefail

usage() { sed -n '2,/^set -euo/{/^set -euo/d;s/^# \{0,1\}//;p}' "$0"; }

HERE="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=targets.sh
. "$HERE/targets.sh"

MINOR=""; TARGET_ARG="${FULLRUST_TARGET:-$FR_DEFAULT_TARGET}"; CRATES=()
while [[ $# -gt 0 ]]; do
  case "$1" in
    --target)   TARGET_ARG="${2:?--target needs a value}"; shift 2 ;;
    --target=*) TARGET_ARG="${1#*=}"; shift ;;
    -h|--help)  usage; exit 0 ;;
    -*)         echo "unknown option $1" >&2; usage >&2; exit 2 ;;
    *)          if [[ -z "$MINOR" ]]; then MINOR="$1"; else CRATES+=("$1"); fi; shift ;;
  esac
done
[[ -n "$MINOR" ]] || { usage >&2; exit 2; }
[[ ${#CRATES[@]} -gt 0 ]] || CRATES=(test-hello test-process test-syscall test-osextra test-osunix test-threadleak test-compat test-allocgrowth)
# Crates that need panic=unwind (catch_unwind, Drop during unwinding).
UNWIND_CRATES=" test-unwind "

BUILD="$HERE/rust-$MINOR/build/x86_64-unknown-linux-gnu"
STAGE1="$BUILD/stage1"
export RUSTC="$STAGE1/bin/rustc"
CARGO="$BUILD/stage0/bin/cargo"
export CARGO               # the test-*/run.sh scripts use RUSTC + CARGO when both are set
export RUSTC_BOOTSTRAP=1   # some test crates use #![feature]
[[ -x "$RUSTC" ]] || { echo "missing $RUSTC — run build-fork.sh first" >&2; exit 1; }

mapfile -t BUILT < <(fr_sysroot_targets "$STAGE1")
if [[ "$TARGET_ARG" == all ]]; then
  TARGETS=("${BUILT[@]}")
else
  TARGETS=()
  IFS=, read -ra names <<<"$TARGET_ARG"
  for n in "${names[@]}"; do t="$(fr_resolve_target "$n")"; TARGETS+=("$t"); done
fi
[[ ${#TARGETS[@]} -gt 0 ]] || { echo "no fullrust std in $STAGE1 — run build-fork.sh first" >&2; exit 1; }

failed=(); passed=0; skipped=()
fail() { echo "::error::FAIL $1"; failed+=("$1"); }

for T in "${TARGETS[@]}"; do
  echo "== target $T =="
  if ! printf '%s\n' "${BUILT[@]}" | grep -qxF "$T"; then
    fail "$T (no std for it in the stage1 sysroot; built: ${BUILT[*]:-none})"; continue
  fi
  if ! fr_runner "$T"; then fail "$T (cannot run its binaries here)"; continue; fi
  echo "   runs: ${FR_RUNNER_NOTE}"
  export FULLRUST_TARGET="$T"
  abort=0; fr_panic_abort "$RUSTC" "$T" && abort=1

  for crate in "${CRATES[@]}"; do
    name="$crate [$T]"
    if [[ $abort == 1 && "$UNWIND_CRATES" == *" $crate "* ]]; then
      echo "SKIP $name (panic=abort target: no unwinding)"; skipped+=("$name"); continue
    fi
    dir="$HERE/$crate"
    [[ -f "$dir/Cargo.toml" ]] || { fail "$name (no such test crate)"; continue; }
    echo "::group::$name"
    ok=1
    if [[ -x "$dir/run.sh" ]]; then
      # Self-checking crate (inspects output / exit codes itself).
      "$dir/run.sh" "$MINOR" "$T" || ok=0
    else
      bin="$(sed -n 's/^name = "\(.*\)"/\1/p' "$dir/Cargo.toml" | head -1)"
      # Pin the target dir: a user/CI `build.target-dir` would otherwise put the
      # binary elsewhere and we'd run a stale one left in $dir/target.
      rm -rf "$dir/target"
      CARGO_TARGET_DIR="$dir/target" "$CARGO" build --release --target "$T" --manifest-path "$dir/Cargo.toml" || ok=0
      exe="$dir/target/$T/release/$bin"
      if [[ $ok == 1 ]]; then
        fr_check_elf "$T" "$exe" || ok=0
        (cd "$dir" && ${FR_RUNNER[@]+"${FR_RUNNER[@]}"} "$exe" one two three) || ok=0
      fi
    fi
    echo "::endgroup::"
    if [[ $ok == 1 ]]; then echo "PASS $name"; passed=$((passed + 1)); else fail "$name"; fi
  done

  # Regression checks (TLS layout with PT_TLS size % 16 != 0, process::exit
  # codes, libm C symbols): its own script, since it builds two variants and
  # inspects PT_TLS.
  echo "::group::test-regress [$T]"
  if "$HERE/test-regress/run.sh" "$MINOR" "$T"; then ok=1; else ok=0; fi
  echo "::endgroup::"
  if [[ $ok == 1 ]]; then echo "PASS test-regress [$T]"; passed=$((passed + 1)); else fail "test-regress [$T]"; fi
done

[[ ${#skipped[@]} -eq 0 ]] || echo "skipped: ${skipped[*]}"
if [[ ${#failed[@]} -gt 0 ]]; then
  echo "failed: ${failed[*]}"; exit 1
fi
echo "all $passed test runs passed on: ${TARGETS[*]}"
