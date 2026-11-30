#!/usr/bin/env bash
# Build + run the regression checks (see src/main.rs) for one fullrust toolchain:
#   ./run.sh 1.100 [target]        # target: triple or alias, default x86_64
#                                  # (or $FULLRUST_TARGET)
# Builds twice — with and without an extra 8-byte thread-local — and requires
# that at least one build has round_up(PT_TLS memsz, p_align) NOT a multiple of
# 16 (exactly the layout the 1.88/1.89 max(16) TLS rounding broke), checked with
# `readelf -l`. Also checks the binary really calls `sincos` and `sincosf`
# (LLVM's fold of a sin+cos pair), so the sincos check isn't vacuous.
# Non-native targets run under qemu-user (see fr_runner in ../targets.sh).
set -u
cd "$(dirname "$0")" || exit 1
# shellcheck source=../targets.sh
. ../targets.sh
V="${1:?usage: run.sh <minor, e.g. 1.100> [target]}"
T="$(fr_resolve_target "${2:-${FULLRUST_TARGET:-$FR_DEFAULT_TARGET}}")" || exit 1
fr_runner "$T" || exit 1
# Under run-tests.sh / CI there is no rustup link: it exports RUSTC (the stage1
# rustc) and CARGO (the bootstrap cargo). Otherwise use the linked toolchain.
if [ -n "${RUSTC:-}" ] && [ -n "${CARGO:-}" ]; then CARGO_CMD=("$CARGO"); else CARGO_CMD=(cargo "+fullrust-$V"); fi

# A disassembler that understands $1: GNU objdump on x86 hosts only knows x86,
# so for other targets prefer the llvm-objdump of the stage1's own LLVM build
# (RUSTC=<build>/stage1/bin/rustc → <build>/llvm/bin), then one on PATH.
disassemble() {
    local c out cands=()
    case "$T" in x86_64-*|i?86-*) cands=(objdump) ;; esac
    [ -n "${RUSTC:-}" ] && cands+=("$(dirname "$(dirname "$(dirname "$RUSTC")")")/llvm/bin/llvm-objdump")
    cands+=(llvm-objdump objdump)
    for c in "${cands[@]}"; do
        command -v "$c" >/dev/null 2>&1 || continue
        out="$("$c" -d "$1" 2>/dev/null)" || continue
        grep -qE '^[0-9a-f]+ <[^>]+>:$' <<<"$out" || continue
        printf '%s\n' "$out"; return 0
    done
    return 1
}

fail=0; odd=0; checkable=0
for variant in plain pad8; do
    flags=""; [ "$variant" = pad8 ] && flags="--cfg tls_pad8"
    rm -rf target
    # Unstripped, so the sincos call check below can see symbol names.
    CARGO_PROFILE_RELEASE_STRIP=false RUSTFLAGS="$flags" CARGO_TARGET_DIR=target "${CARGO_CMD[@]}" build --release --target "$T" >build.log 2>&1 || {
        echo "FAIL build ($variant, $T)"; cat build.log; exit 1; }
    BIN=target/$T/release/regress-fullrust
    fr_check_elf "$T" "$BIN" || { echo "FAIL $variant: bad ELF"; fail=1; }
    memsz=$(readelf -lW "$BIN" | awk '$1=="TLS"{print $6}')
    align=$(readelf -lW "$BIN" | awk '$1=="TLS"{print $8}')
    rounded=$(( (memsz + align - 1) / align * align ))
    m=$((rounded % 16))
    [ "$m" != 0 ] && odd=1
    # With p_align >= 16 no layout can be "odd"; the check only applies below that.
    [ $((align)) -lt 16 ] && checkable=1
    echo "== $V $T $variant: PT_TLS memsz=$((memsz)) align=$((align)) round_up(memsz,align)=$rounded (%16=$m)"
    # LLVM folds the f32 pair into sincosf everywhere but 32-bit x86, where
    # it keeps sinf+cosf (the f64 sincos fold still happens there).
    folds=(sincos sincosf)
    case "$T" in i?86-*) folds=(sincos) ;; esac
    if dis="$(disassemble "$BIN")"; then
        for f in "${folds[@]}"; do
            # x86: call; aarch64: bl; arm: bl/blx. GNU and LLVM address formats.
            grep -qE "(call[lq]?|blx?)[[:space:]]+(0x)?[0-9a-f]+ <$f>" <<<"$dis" || { echo "FAIL $variant: no call to $f (LLVM didn't fold sin+cos?)"; fail=1; }
        done
    else
        # No disassembler for this arch: at least require the symbols to be
        # linked in (gc-sections drops unused ones).
        echo "note: no disassembler for $T; checking sincos/sincosf are linked instead of called"
        for f in "${folds[@]}"; do
            readelf -sW "$BIN" | awk '{print $8}' | grep -qx "$f" || { echo "FAIL $variant: $f not linked"; fail=1; }
        done
    fi
    ${FR_RUNNER[@]+"${FR_RUNNER[@]}"} "$BIN"; code=$?
    [ "$code" = 0 ] || { echo "FAIL $variant: exit $code"; fail=1; }
done
rm -f build.log
if [ "$checkable" = 1 ] && [ "$odd" = 0 ]; then echo "FAIL neither build had round_up(memsz, p_align) % 16 != 0"; fail=1; fi
[ "$fail" = 0 ] && echo "REGRESS $V $T: ALL OK" || echo "REGRESS $V $T: FAILED"
exit $fail
