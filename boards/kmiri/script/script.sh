#!/usr/bin/env bash

# Licensed under the Apache License, Version 2.0 or the MIT License.
# SPDX-License-Identifier: Apache-2.0 OR MIT
# Copyright Tock Contributors 2026.

# Runs the kernel under KMiri with a process whose system calls are the steps
# of a file, and compares the system calls the kernel traced with those of a
# native run of the application. See README.md.
#
# usage: script.sh APP_TBF STEPS_TOML [NATIVE_LOG]
#
# APP_TBF empty: no application. STEPS_TOML without steps: each process (up
# to the board's four) only waits for upcalls (fixtures/idle.toml). For
# several processes, APP_TBF is the application flash with the applications in
# it (apps.py) and STEPS_TOML a `[user]` table that lists their step files
# (`program = [...]`, paths absolute), each with the address where the kernel
# starts its application (`entry`). The KMiri output goes to NAME.kmiri.out
# and NAME.kmiri.err in the current directory, NAME being the step file's
# name, and a file that the board's config names by a relative path (the
# screen of a `[[virtio_gpu]]`) to NAME.kmiri.FILE there.
# Environment: MIRIFLAGS_EXTRA (more Miri flags, e.g. -Zmiri-tree-borrows),
# KMIRI_BOARD (the board's directory, default the kmiri-test-ci board),
# KMIRI_USER_PROGRAM (a crate with applications that are Rust functions, of
# KMiri-rs' user-programs/: STEPS_TOML then only gives the output its name),
# KMIRI_MACHINE (its machine, default the board's kmiri.toml), KMIRI_TARGET
# (default that of the native runs), NATIVE_LONGER (set: the native run went
# on after the steps end, for an application that never exits and whose steps
# end waiting; each process's system calls are compared up to the one before
# its last under KMiri).

set -uo pipefail

[ $# -ge 2 ] || { echo "usage: $0 APP_TBF STEPS_TOML [NATIVE_LOG]" >&2; exit 2; }
APP=${1:+$(realpath "$1")} SCRIPT=$(realpath "$2") NATIVE=${3:-}
BOARD=$(cd "${KMIRI_BOARD:-$(dirname "$0")/../../configurations/kmiri/kmiri-test-ci}" && pwd)
OUT=$PWD/$(basename "$SCRIPT" .toml).kmiri
IDLE=$(cd "$(dirname "$0")" && pwd)/fixtures/idle.toml

# The machine with the process image loaded, the machine settings of
# KMIRI_EXTRA_TOML (a file, if set: what the console receives), and the steps
# as the user program (`[user] program`).
{
    sed -e "${APP:+/^name = \"Apps\"/,/^align/ s|^align = 0x1\$|align = 0x1\\nfile = \"$APP\"|}" \
        -e 's|^screendump = "\([^/][^"]*\)"|screendump = "'"$OUT"'.\1"|' "${KMIRI_MACHINE:-$BOARD/kmiri.toml}"
    [ -n "${KMIRI_EXTRA_TOML:-}" ] && { echo; cat "$KMIRI_EXTRA_TOML"; }
    if [ -n "${KMIRI_USER_PROGRAM:-}" ]; then
        :
    elif grep -q '^\[user\]' "$SCRIPT"; then
        echo; cat "$SCRIPT"
    elif grep -q '^\[\[step\]\]' "$SCRIPT"; then
        printf '\n[user]\nprogram = "%s"\n' "$SCRIPT"
    elif [ -n "$APP" ]; then
        printf '\n[user]\nprogram = ["%s", "%s", "%s", "%s"]\n' "$IDLE" "$IDLE" "$IDLE" "$IDLE"
    fi
} > "$OUT.toml"

cd "$BOARD"
# The board is `no_std`: `core` from the toolchain's own sysroot.
export MIRI_SYSROOT=${MIRI_SYSROOT:-$(rustc --print sysroot)}
MIRIFLAGS="-Zkmiri-toml=$OUT.toml -Zmiri-permissive-provenance ${MIRIFLAGS_EXTRA:-}" \
    cargo miri run -q ${KMIRI_USER_PROGRAM:+--config "paths=[\"$KMIRI_USER_PROGRAM\"]"} --target "${KMIRI_TARGET:-riscv64imac-unknown-none-elf}" \
    --features kernel/trace_syscalls,kernel/debug_load_processes > "$OUT.out" 2> "$OUT.err"
echo "KMiri exit status $?: $(grep -c '^error: Undefined Behavior' "$OUT.err") undefined behavior reported"
grep -E '^error' "$OUT.err" | head -3
grep -cE '^\[kmiri user\] .*(step [0-9]*:|[0-9]+) returned' "$OUT.err" | sed 's/^/system calls that returned to the steps: /'

[ -n "$NATIVE" ] || exit 0
# The kernel's trace lines ("[PROCESS] ..."), timer values left out. A line
# may follow console text that ended without a line break.
trace() {
    awk '{
        s = $0
        while (match(s, /\[[0-9]+\] /)) {
            tag = substr(s, RSTART, RLENGTH)
            s = substr(s, RSTART + RLENGTH)
            if (match(s, /\[[0-9]+\] /)) print tag substr(s, 1, RSTART - 1)
            else { print tag s; s = "" }
        }
    }' "$1"
}
# The first `function_call` of a process hands it the start of its flash, and
# the start and the length of its memory. The kernel keeps its process struct
# at the top of that memory, and the struct holds the processor's registers and
# protection regions as the port keeps them: the length is not the native one
# and is compared on its own. The kernel also prints where the memory ends when
# it loads the process, and memop 3 returns it.
START='^(\[[0-9]+\]) (function_call @0x[0-9a-f]+\(0x80[0-9a-f]{6}, 0x80[0-9a-f]{6}, )(0x[0-9a-f]+)'
norm() {
    trace "$1" | sed -E -e "s/$START/\1 \2L/;t" \
        -e 's/^(\[[0-9]+\] flash=[^ ]* ram=0x[0-9A-F]+-)0x[0-9A-F]+/\1E/' \
        -e 's/^(\[[0-9]+\] memop\(3, 0x0\) = SuccessPtr\(CapabilityPtr \{ ptr: )0x[0-9a-f]+/\1E/' \
        -e 's/SuccessU32\([0-9]+\)/SuccessU32(T)/' \
        -e 's/^(\[[0-9]+\] cmd\(0x0, 6, )0x[0-9a-f]+/\1T/' \
        -e 's/^(\[[0-9]+\] (function_call|schedule\[0x0:0\]) @0x[0-9a-f]+\()0x[0-9a-f]+, 0x[0-9a-f]+/\1T, T/'
}
lengths() { trace "$1" | sed -nE "s/$START.*/\1 \3/p" | sort; }
# The lines of each process are compared: how the kernel interleaves two
# processes depends on when their interrupts come.
norm "$NATIVE" > "$OUT.native.trace"
norm "$OUT.out" > "$OUT.trace"
: > "$OUT.diff"
same=1 compared=0
for p in $(sed 's/^\[\([0-9]*\)\].*/\1/' "$OUT.native.trace" "$OUT.trace" | sort -un); do
    grep "^\[$p\] " "$OUT.native.trace" > "$OUT.native.trace.$p"
    grep "^\[$p\] " "$OUT.trace" > "$OUT.trace.$p"
    lines=$(wc -l < "$OUT.trace.$p")
    if [ -n "${NATIVE_LONGER:-}" ] && [ "$lines" -gt 0 ] && [ "$(wc -l < "$OUT.native.trace.$p")" -gt "$lines" ]; then
        sed -i "$lines,\$d" "$OUT.native.trace.$p" "$OUT.trace.$p"
    fi
    diff "$OUT.native.trace.$p" "$OUT.trace.$p" >> "$OUT.diff" || same=0
    compared=$((compared + $(wc -l < "$OUT.native.trace.$p")))
    rm -f "$OUT.native.trace.$p" "$OUT.trace.$p"
done
if [ $same = 1 ]; then
    echo "system calls: the same as natively ($compared lines)"
else
    echo "system calls: differ from the native run (see $OUT.diff)"
    head -12 "$OUT.diff"
fi
join <(lengths "$NATIVE") <(lengths "$OUT.out") | while read -r p native kmiri; do
    echo "memory of process $p: $((kmiri)) bytes, natively $((native)) ($((kmiri - native)))"
done
rm -f "$OUT.native.trace" "$OUT.trace"
