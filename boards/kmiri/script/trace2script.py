#!/usr/bin/env python3

# Licensed under the Apache License, Version 2.0 or the MIT License.
# SPDX-License-Identifier: Apache-2.0 OR MIT
# Copyright Tock Contributors 2026.

"""Writes a user script (`[[step]]` tables, a program file for `[user] program`) from a native run's system call
trace (`trace_syscalls`): the system calls the process made, in order, with
the return registers checked against those of the native run.

usage: trace2script.py NATIVE_LOG > SCRIPT_TOML

What the trace does not show is filled in as the application does it: the
text of each console write is taken from the console output, in order, and
the result byte of yield-no-wait goes on the process's stack. Addresses in
the process's memory or flash are written relative to its start registers
($start.1, $start).
"""
import re
import sys

ERR = {"FAIL": 1, "BUSY": 2, "ALREADY": 3, "OFF": 4, "RESERVE": 5, "INVAL": 6, "SIZE": 7,
       "CANCEL": 8, "NOMEM": 9, "NOSUPPORT": 10, "NODEVICE": 11, "UNINSTALLED": 12, "NOACK": 13}
# Variant: (class in a0, which fields follow in a1..a3)
CLASS = {"Failure": 0, "FailureU32": 1, "FailureU32U32": 2, "FailureU64": 3,
         "SubscribeFailure": 4, "AllowReadWriteFailure": 5, "AllowReadOnlyFailure": 5,
         "UserspaceReadableAllowFailure": 5, "Success": 128, "SuccessU32": 129,
         "SuccessU32U32": 130, "SuccessU64": 131, "SuccessU32U32U32": 132,
         "SuccessU32U64": 133, "SubscribeSuccess": 134, "AllowReadWriteSuccess": 135,
         "AllowReadOnlySuccess": 135, "UserspaceReadableAllowSuccess": 135,
         "SuccessPtr": 136, "SuccessAddr": 137}
NR = {"subscribe": 1, "cmd": 2, "read-write allow": 3, "read-only allow": 4, "memop": 5,
      "userspace readable allow": 7}


def toml_str(b):
    out = []
    for c in b:
        ch = chr(c)
        if ch == "\\": out.append("\\\\")
        elif ch == '"': out.append('\\"')
        elif ch == "\n": out.append("\\n")
        elif ch == "\r": out.append("\\r")
        elif ch == "\t": out.append("\\t")
        elif 0x20 <= c < 0x7f: out.append(ch)
        else: out.append("\\u%04x" % c)
    return '"' + "".join(out) + '"'


def main():
    raw = open(sys.argv[1], "rb").read()
    raw = raw[raw.index(b"Entering main loop.\r\n") + len(b"Entering main loop.\r\n"):]
    trace, text = [], bytearray()
    # Kernel lines end in \r\n; the trace's lines start with "[0] ".
    pos = 0
    for m in re.finditer(rb"\[0\] [^\r\n]*\r\n", raw):
        text += raw[pos:m.start()]
        trace.append(m.group()[4:-2].decode())
        pos = m.end()
    text += raw[pos:]
    text = bytearray(text.replace(b"tock$ ", b""))

    start = re.match(r"function_call @(0x[0-9a-f]+)\((0x[0-9a-f]+), (0x[0-9a-f]+), (0x[0-9a-f]+)", trace[0])
    flash, ram, size = int(start.group(2), 16), int(start.group(3), 16), int(start.group(4), 16)

    def rel(v):
        if ram <= v < ram + size + 1:
            return "$start.1+%#x" % (v - ram) if v != ram else "$start.1"
        if flash <= v < flash + 0x100000 and v != flash:
            return "$start+%#x" % (v - flash)
        if v == flash:
            return "$start"
        return "%#x" % v if v > 9 else str(v)

    def num(s):
        s = s.strip()
        if s in ERR: return ERR[s]
        m = re.match(r"CapabilityPtr \{ ptr: (0x[0-9a-f]+) \}", s)
        if m: return int(m.group(1), 16)
        return int(s, 0)

    def expect(ret):
        m = re.match(r"(\w+)(?:\((.*)\))?$", ret)
        name, fields = m.group(1), m.group(2)
        regs = [str(CLASS[name])]
        if fields:
            parts = [p for p in re.split(r",\s*(?![^{]*\})", fields)]
            regs += [rel(num(p)) if p.strip() not in ERR else str(ERR[p.strip()]) for p in parts]
        return regs

    steps = []
    def step(**kw):
        steps.append(kw)

    stack_byte = "$start.1+0x7f0"
    i = 1
    while i < len(trace):
        line = trace[i]
        m = re.match(r"(subscribe|cmd|read-write allow|read-only allow|memop|userspace readable allow)\((.*)\) = (.*)$", line)
        if m:
            kind, args, ret = m.group(1), [a.strip() for a in m.group(2).split(",")], m.group(3)
            args = [rel(int(a.lstrip("@"), 0)) for a in args]
            if kind == "read-only allow" and line.startswith("read-only allow(0x1, 1,") and args[3] != "0":
                n = int(args[3], 0)
                data, text[:n] = bytes(text[:n]), b""
                step(write=args[2], data=data)
            regs = expect(ret)
            if kind == "memop" and int(args[0], 0) == 3:
                # The end of the process's memory, which depends on the size of
                # the kernel's process struct and so on the port.
                regs = regs[:1]
            step(nr=NR[kind], args=args, expect=regs, comment=line)
        elif line.startswith("yield. which: WaitFor"):
            # The upcall it waits for: the schedule line next to it.
            j = i + 1
            while not trace[j].startswith("Yield-WaitFor"):
                j += 1
            k = i - 1
            sched = None
            for t in trace[k:j]:
                s = re.match(r"schedule\[(0x[0-9a-f]+):(\d+)\]", t)
                if s: sched = s
            vals = re.match(r"Yield-WaitFor: \[\w+\] \((.*)\)", trace[j]).group(1).split(",")
            step(nr=0, args=["2", sched.group(1), sched.group(2)],
                 expect=[str(int(v, 0)) for v in vals], comment="yield-wait-for " + trace[j])
            i = j
        elif line.startswith("yield. which: NoWait"):
            step(nr=0, args=["0", stack_byte], comment="yield-no-wait, result byte on the stack")
            step(check=stack_byte, hex="00", comment="no upcall ran")
        elif line.startswith("yield. which: Wait"):
            step(nr=0, args=["1"], comment=line)
        elif line.startswith("exit("):
            step(nr=6, args=["0", "0"], comment=line)
        i += 1
    if text.strip():
        sys.exit("trace2script: console text left over: %r" % bytes(text[:80]))

    print("# Written by trace2script.py from %s: %d steps." % (sys.argv[1].split("/")[-1], len(steps)))
    for s in steps:
        print()
        print("[[step]]" + ("   # " + s["comment"] if "comment" in s else ""))
        if "nr" in s:
            print("nr = %d" % s["nr"])
            print("args = [%s]" % ", ".join('"%s"' % a for a in s["args"]))
            if "expect" in s:
                e = s["expect"]
                print('expect = "%s"' % e[0] if len(e) == 1 else "expect = [%s]" % ", ".join('"%s"' % x for x in e))
        elif "write" in s:
            print('write = "%s"' % s["write"])
            print("data = " + toml_str(s["data"]))
        elif "check" in s:
            print('check = "%s"' % s["check"])
            print('hex = "%s"' % s["hex"])


main()
