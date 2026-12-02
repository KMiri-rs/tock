# Licensed under the Apache License, Version 2.0 or the MIT License.
# SPDX-License-Identifier: Apache-2.0 OR MIT
# Copyright Tock Contributors 2026.

# gdb script (run inside gdb, see capture.sh): records every trap a process
# takes on QEMU, for `kmiri::replay`.
#
# A trap is taken from a process when `start_trap` runs with `mscratch` not 0.
# For each, the recording gets `mcause`, `mepc`, `x1`..`x31`, `pmpcfg0`,
# `pmpcfg2`, `pmpaddr0`..`pmpaddr15` and the process's RAM, as `kmiri::replay`
# reads them (little-endian; header: the magic `KMRPLAY2`, the RAM's start and
# length). Recording ends after the `exit` system call, or after CAP_MAX
# traps.
#
# Environment: CAP_RAM_START, CAP_RAM_LEN (hexadecimal), CAP_OUT (file),
# CAP_MAX (default 5000), CAP_GDB_PORT (default 1234).

import os
import struct

import gdb

ram_start = int(os.environ["CAP_RAM_START"], 16)
ram_len = int(os.environ["CAP_RAM_LEN"], 16)
max_records = int(os.environ.get("CAP_MAX", "5000"))
port = os.environ.get("CAP_GDB_PORT", "1234")

ENVCALL_FROM_U = 8
SYSCALL_EXIT = 6

gdb.execute("set pagination off")
gdb.execute("set confirm off")
gdb.execute("target remote :" + port)
gdb.execute("break *start_trap")
inferior = gdb.selected_inferior()


def reg(name):
    return int(gdb.parse_and_eval("$" + name)) & 0xFFFFFFFFFFFFFFFF


records = 0
exited = False
with open(os.environ["CAP_OUT"], "wb") as out:
    out.write(b"KMRPLAY2" + struct.pack("<QQ", ram_start, ram_len))
    while records < max_records and not exited:
        try:
            gdb.execute("continue", to_string=True)
        except gdb.error:
            break
        if reg("mscratch") == 0:
            continue  # a trap taken from the kernel
        mcause, mepc = reg("mcause"), reg("mepc")
        regs = [reg("x%d" % i) for i in range(1, 32)]
        pmp = [reg("pmpcfg0"), reg("pmpcfg2")] + [reg("pmpaddr%d" % i) for i in range(16)]
        ram = bytes(inferior.read_memory(ram_start, ram_len))
        out.write(struct.pack("<QQ", mcause, mepc))
        out.write(struct.pack("<31Q", *regs))
        out.write(struct.pack("<18Q", *pmp))
        out.write(ram)
        records += 1
        # The system call class is in a4 (x14).
        exited = mcause == ENVCALL_FROM_U and regs[13] == SYSCALL_EXIT

print("CAPTURED %d records, exit seen: %s" % (records, exited))
gdb.execute("kill")
