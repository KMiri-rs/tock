#!/usr/bin/env bash

# Licensed under the Apache License, Version 2.0 or the MIT License.
# SPDX-License-Identifier: Apache-2.0 OR MIT
# Copyright Tock Contributors 2026.

# Runs the kernel under KMiri with one process, which `kmiri::replay` plays
# from a recording made by capture.sh, and compares the system calls the
# kernel traced with those of the native run. See README.md.
#
# usage: replay.sh APP_TBF RECORDING [NATIVE_LOG]
#
# The KMiri output goes to NAME.kmiri.out and NAME.kmiri.err in the current
# directory, NAME being the recording's file name.
# Environment: MIRIFLAGS_EXTRA (more Miri flags, e.g. -Zmiri-tree-borrows),
# KMIRI_BOARD (the board configured for KMiri, default the one this script
# is in).

set -uo pipefail

[ $# -ge 2 ] || { echo "usage: $0 APP_TBF RECORDING [NATIVE_LOG]" >&2; exit 2; }
APP=$(realpath "$1") REC=$(realpath "$2") NATIVE=${3:-}
BOARD=$(cd "${KMIRI_BOARD:-$(dirname "$0")/..}" && pwd)
OUT=$PWD/$(basename "$REC").kmiri

# The board's machine, with the process image and the recording loaded.
sed -e '/^name = "Apps"/,/^align/ s|^align = 0x1$|align = 0x1\nfile = "'"$APP"'"|' \
    -e '/^name = "Replay"/,/^align/ s|^align = 0x8$|align = 0x8\nfile = "'"$REC"'"|' \
    "$BOARD/kmiri.toml" > "$OUT.toml"

cd "$BOARD"
# The board is `no_std`: `core` from the toolchain's own sysroot.
export MIRI_SYSROOT=${MIRI_SYSROOT:-$(rustc --print sysroot)}
MIRIFLAGS="-Zkmiri-toml=$OUT.toml -Zmiri-permissive-provenance ${MIRIFLAGS_EXTRA:-}" \
    cargo miri run -q --target riscv64imac-unknown-none-elf \
    --features kernel/trace_syscalls,kernel/debug_load_processes > "$OUT.out" 2> "$OUT.err"
echo "KMiri exit status $?: $(grep -c '^error: Undefined Behavior' "$OUT.err") undefined behavior reported"
grep -E '^error' "$OUT.err" | head -3

[ -n "$NATIVE" ] || exit 0
# The kernel's trace lines ("[0] ..."), also those that follow console output
# without a newline (the process console's prompt), as the console output is
# timed differently in the two runs. Timer values differ between the runs;
# everything else must not.
norm() {
    awk '{ n = split($0, part, /\[0\] /); for (k = 2; k <= n; k++) print "[0] " part[k] }' "$1" | sed -E \
        -e 's/SuccessU32\([0-9]+\)/SuccessU32(T)/' \
        -e 's/^(\[0\] cmd\(0x0, 6, )0x[0-9a-f]+/\1T/' \
        -e 's/^(\[0\] (function_call|schedule\[0x0:0\]) @0x[0-9a-f]+\()0x[0-9a-f]+, 0x[0-9a-f]+/\1T, T/'
}
if diff <(norm "$NATIVE") <(norm "$OUT.out") > "$OUT.diff"; then
    echo "system calls: the same as natively ($(norm "$NATIVE" | wc -l) lines)"
else
    echo "system calls: differ from the native run (see $OUT.diff)"
    head -12 "$OUT.diff"
fi
