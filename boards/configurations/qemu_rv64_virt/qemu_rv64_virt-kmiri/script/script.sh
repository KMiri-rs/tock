#!/usr/bin/env bash

# Licensed under the Apache License, Version 2.0 or the MIT License.
# SPDX-License-Identifier: Apache-2.0 OR MIT
# Copyright Tock Contributors 2026.

# Runs the kernel under KMiri with one process, which the user script plays
# (`kmiri::script`), and compares the system calls the kernel traced with
# those of a native run of the application. See README.md.
#
# usage: script.sh APP_TBF SCRIPT_TOML [NATIVE_LOG]
#
# APP_TBF empty: no application. The KMiri output goes to NAME.kmiri.out and
# NAME.kmiri.err in the current directory, NAME being the script's file name,
# and a file that the board's config names by a relative path (the screen of
# a `[[virtio_gpu]]`) to NAME.kmiri.FILE there.
# Environment: MIRIFLAGS_EXTRA (more Miri flags, e.g. -Zmiri-tree-borrows),
# KMIRI_BOARD (the board configured for KMiri, default the one this script
# is in), KMIRI_TARGET (its target, default riscv64imac-unknown-none-elf).

set -uo pipefail

[ $# -ge 2 ] || { echo "usage: $0 APP_TBF SCRIPT_TOML [NATIVE_LOG]" >&2; exit 2; }
APP=${1:+$(realpath "$1")} SCRIPT=$(realpath "$2") NATIVE=${3:-}
BOARD=$(cd "${KMIRI_BOARD:-$(dirname "$0")/..}" && pwd)
OUT=$PWD/$(basename "$SCRIPT" .toml).kmiri

# The board's machine with the process image loaded, the machine settings of
# KMIRI_EXTRA_TOML (a file, if set: what the console receives), and the script
# as the user program (`[user] program`).
{
    sed -e "${APP:+/^name = \"Apps\"/,/^align/ s|^align = 0x1\$|align = 0x1\\nfile = \"$APP\"|}" \
        -e 's|^screendump = "\([^/][^"]*\)"|screendump = "'"$OUT"'.\1"|' "$BOARD/kmiri.toml"
    [ -n "${KMIRI_EXTRA_TOML:-}" ] && { echo; cat "$KMIRI_EXTRA_TOML"; }
    grep -q '^\[\[step\]\]' "$SCRIPT" && printf '\n[user]\nprogram = "%s"\n' "$SCRIPT"
} > "$OUT.toml"

cd "$BOARD"
# The board is `no_std`: `core` from the toolchain's own sysroot.
export MIRI_SYSROOT=${MIRI_SYSROOT:-$(rustc --print sysroot)}
MIRIFLAGS="-Zkmiri-toml=$OUT.toml -Zmiri-permissive-provenance ${MIRIFLAGS_EXTRA:-}" \
    cargo miri run -q --target "${KMIRI_TARGET:-riscv64imac-unknown-none-elf}" \
    --features kernel/trace_syscalls,kernel/debug_load_processes > "$OUT.out" 2> "$OUT.err"
echo "KMiri exit status $?: $(grep -c '^error: Undefined Behavior' "$OUT.err") undefined behavior reported"
grep -E '^error' "$OUT.err" | head -3
grep -c '^\[kmiri user\] step [0-9]*: returned' "$OUT.err" | sed 's/^/system calls that returned to the script: /'

[ -n "$NATIVE" ] || exit 0
# The kernel's trace lines, timer values left out.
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
