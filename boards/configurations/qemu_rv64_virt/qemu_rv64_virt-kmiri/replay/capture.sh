#!/usr/bin/env bash

# Licensed under the Apache License, Version 2.0 or the MIT License.
# SPDX-License-Identifier: Apache-2.0 OR MIT
# Copyright Tock Contributors 2026.

# Runs one process on QEMU twice: once to record the kernel's console output
# (OUT.native.log), once under gdb to record the process's traps (OUT.rpl).
# See README.md.
#
# usage: capture.sh KERNEL_ELF APP_TBF OUT
#
# Environment: QEMU (default qemu-system-riscv64), GDB (default
# gdb-multiarch), CAPTURE_SECS (how long the native run lasts, default 10).

set -euo pipefail

[ $# -eq 3 ] || { echo "usage: $0 KERNEL_ELF APP_TBF OUT" >&2; exit 2; }
KERNEL=$1 APP=$2 OUT=$3
HERE=$(cd "$(dirname "$0")" && pwd)
QEMU=${QEMU:-qemu-system-riscv64}
GDB=${GDB:-gdb-multiarch}
SECS=${CAPTURE_SECS:-10}
QEMU_ARGS=(-machine virt -semihosting
    -global driver=riscv-cpu,property=smepmp,value=true
    -global virtio-mmio.force-legacy=false
    -bios "$KERNEL" -device "loader,file=$APP,addr=0x80100000"
    -display none -monitor none)

# The native run. The kernel idles once the process has exited.
rm -f "$OUT.native.log"
timeout "$SECS" "$QEMU" "${QEMU_ARGS[@]}" -serial "file:$OUT.native.log" < /dev/null || true

# The process's RAM, from the kernel's `debug_load_processes` output.
range=$(grep -oE 'Loading: .* \[0\] .*ram=0x[0-9A-Fa-f]+-0x[0-9A-Fa-f]+' "$OUT.native.log" |
    grep -oE '0x[0-9A-Fa-f]+-0x[0-9A-Fa-f]+$' | head -1)
[ -n "$range" ] || { echo "no process loaded (build the kernel with kernel/debug_load_processes)" >&2; exit 1; }
start=${range%-*} end=${range#*-}
len=$(printf '%x' $((end - start + 1)))

# The recorded run, stopped at reset until gdb attaches.
"$QEMU" "${QEMU_ARGS[@]}" -serial "file:$OUT.capture.log" -s -S < /dev/null &
qemu=$!
trap 'kill $qemu 2>/dev/null || true' EXIT
sleep 1
CAP_RAM_START=$start CAP_RAM_LEN=$len CAP_OUT="$OUT.rpl" \
    "$GDB" -q -batch -nx "$KERNEL" -ex "source $HERE/capture.py"
