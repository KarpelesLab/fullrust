# shellcheck shell=bash disable=SC2034  # FR_RUNNER* are read by the sourcing scripts
# Shared helpers for the fullrust target list: sourced by build-fork.sh,
# run-tests.sh, link-and-test.sh and the test-*/run.sh scripts. Not executable
# on its own. Nothing here hardcodes which minors have which targets: the
# fullrust targets of a minor are whatever its overlay registers (build) or
# whatever std was built for (tests), so minors whose overlay predates a target
# keep working unchanged.
#
# Targets can be named by triple or by a short alias:
#   x86_64 | amd64          x86_64-unknown-linux-fullrust     (native)
#   i686   | i386 | x86     i686-unknown-linux-fullrust       (native on x86_64)
#   aarch64| arm64          aarch64-unknown-linux-fullrust    (qemu-aarch64)
#   armv7  | arm            armv7-unknown-linux-fullrusteabihf (qemu-arm; panic=abort)

FR_DEFAULT_TARGET=x86_64-unknown-linux-fullrust

# fr_resolve_target <alias|triple>  → prints the full triple.
fr_resolve_target() {
  case "$1" in
    x86_64|x86-64|amd64) echo x86_64-unknown-linux-fullrust ;;
    i686|i386|x86)       echo i686-unknown-linux-fullrust ;;
    aarch64|arm64)       echo aarch64-unknown-linux-fullrust ;;
    armv7|arm)           echo armv7-unknown-linux-fullrusteabihf ;;
    *-fullrust*)         echo "$1" ;;
    *) echo "unknown fullrust target '$1' (use a *-fullrust* triple or x86_64/i686/aarch64/armv7)" >&2; return 1 ;;
  esac
}

# fr_spec_targets <rust checkout>  → the fullrust triples the (patched) compiler
# registers in `supported_targets!`, in declaration order.
fr_spec_targets() {
  grep -oE '\("[a-z0-9_]+-[a-z0-9_-]*fullrust[a-z0-9_]*",' "$1/compiler/rustc_target/src/spec/mod.rs" \
    | tr -d '("),' | awk '!seen[$0]++'
}

# fr_sysroot_targets <stage1 dir>  → the fullrust triples std was built for,
# x86_64 first (the default), then the rest sorted.
fr_sysroot_targets() {
  local d t all=()
  for d in "$1"/lib/rustlib/*fullrust*/lib; do
    [[ -d "$d" ]] || continue
    t="${d%/lib}"; all+=("${t##*/}")
  done
  [[ ${#all[@]} -gt 0 ]] || return 0
  printf '%s\n' "${all[@]}" | sort \
    | awk -v d="$FR_DEFAULT_TARGET" '$0==d {print; next} {r[++n]=$0} END {for (i=1;i<=n;i++) print r[i]}'
}

# fr_llvm_backend <triple>  → the LLVM backend (as in bootstrap's llvm.targets).
fr_llvm_backend() {
  case "${1%%-*}" in
    x86_64|i?86)  echo X86 ;;
    aarch64)      echo AArch64 ;;
    arm*|thumb*)  echo ARM ;;
    *) echo "no known LLVM backend for $1" >&2; return 1 ;;
  esac
}

# fr_qemu_arch <triple>  → qemu-user's name for the architecture.
fr_qemu_arch() {
  case "${1%%-*}" in
    x86_64)      echo x86_64 ;;
    i?86)        echo i386 ;;
    aarch64)     echo aarch64 ;;
    arm*|thumb*) echo arm ;;
    *) return 1 ;;
  esac
}

# fr_elf_machine <triple>  → `readelf -h` "Machine:" text for the target.
fr_elf_machine() {
  case "${1%%-*}" in
    x86_64)      echo "X86-64" ;;
    i?86)        echo "Intel 80386" ;;
    aarch64)     echo "AArch64" ;;
    arm*|thumb*) echo "ARM" ;;
  esac
}

# fr_check_elf <triple> <elf>  → fails (with a message) unless <elf> is a
# static, NEEDED-free executable for the target's architecture. Proves the
# right target was actually built (with binfmt_misc a wrong-arch binary would
# otherwise run just as well).
fr_check_elf() {
  local want; want="$(fr_elf_machine "$1")"
  if [[ -n "$want" ]] && ! readelf -h "$2" 2>/dev/null | grep -E '^ *Machine:' | grep -qF "$want"; then
    echo "$2: not a $want ELF ($(readelf -h "$2" 2>/dev/null | sed -n 's/^ *Machine: *//p'))"; return 1
  fi
  if readelf -l "$2" 2>/dev/null | grep -qi INTERP; then echo "$2: has PT_INTERP (dynamic)"; return 1; fi
  if readelf -d "$2" 2>/dev/null | grep -qi NEEDED; then echo "$2: has NEEDED entries (not libc-free)"; return 1; fi
}

# fr_runner <triple>  → sets the FR_RUNNER array to the command prefix that
# runs a binary of <triple> here (empty = run it directly); returns 1 if there
# is none. Precedence, as for `cargo run`:
#   1. CARGO_TARGET_<TRIPLE>_RUNNER (cargo's own variable; word-split);
#   2. the host runs it natively (x86_64 host: x86_64 + i686);
#   3. a binfmt_misc qemu-<arch> handler is registered (direct exec; this is
#      what CI uses — it also covers binaries that exec themselves);
#   4. a qemu-user binary: $FULLRUST_QEMU_DIR/qemu-<arch>,
#      ~/.local/qemu/qemu-<arch>, then qemu-<arch>-static / qemu-<arch> on PATH.
#      Without binfmt_misc, a test that re-execs itself (test-regress's exit
#      codes, test-syscall) cannot start its child — FR_RUNNER_NOTE says so.
fr_runner() {
  local t="$1" var qarch host f q
  FR_RUNNER=(); FR_RUNNER_NOTE=""
  var="CARGO_TARGET_$(tr 'a-z-' 'A-Z_' <<<"$t")_RUNNER"
  if [[ -n "${!var:-}" ]]; then
    read -ra FR_RUNNER <<<"${!var}"
    FR_RUNNER_NOTE="runner from \$$var"
    return 0
  fi
  qarch="$(fr_qemu_arch "$t")" || { echo "don't know how to run $t" >&2; return 1; }
  host="$(uname -m)"
  if [[ "$qarch" == "$host" || ( "$host" == x86_64 && "$qarch" == i386 ) ]]; then
    FR_RUNNER_NOTE="native"; return 0
  fi
  for f in /proc/sys/fs/binfmt_misc/qemu-"$qarch"*; do
    if [[ -f "$f" ]] && [[ "$(head -n1 "$f")" == enabled ]]; then
      FR_RUNNER_NOTE="binfmt_misc ($(basename "$f"))"; return 0
    fi
  done
  for q in ${FULLRUST_QEMU_DIR:+"$FULLRUST_QEMU_DIR/qemu-$qarch"} "$HOME/.local/qemu/qemu-$qarch" \
           "$(command -v "qemu-$qarch-static" || true)" "$(command -v "qemu-$qarch" || true)"; do
    if [[ -n "$q" && -x "$q" ]]; then
      FR_RUNNER=("$q")
      FR_RUNNER_NOTE="$q (no binfmt_misc: tests that exec their own binary will fail)"
      return 0
    fi
  done
  echo "no way to run $t here: install qemu-user (qemu-$qarch), register it with binfmt_misc, or set $var" >&2
  return 1
}

# fr_panic_abort <rustc> <triple>  → true if the target defaults to
# panic=abort (no unwinding: catch_unwind / unwind tests don't apply). Read
# from the compiler's own target spec; falls back to armv7 (32-bit ARM's EHABI
# unwinding isn't implemented) if the spec can't be printed.
fr_panic_abort() {
  local json
  if json="$(RUSTC_BOOTSTRAP=1 "$1" -Z unstable-options --print target-spec-json --target "$2" 2>/dev/null)"; then
    grep -qE '"panic-strategy": *"abort"' <<<"$json"
  else
    [[ "$2" == arm* || "$2" == thumb* ]]
  fi
}
