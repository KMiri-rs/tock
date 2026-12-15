#!/usr/bin/env python3

# Licensed under the Apache License, Version 2.0 or the MIT License.
# SPDX-License-Identifier: Apache-2.0 OR MIT
# Copyright Tock Contributors 2026.

"""Runs the kernel natively on QEMU with applications in flash and records
its console output: the run that script.sh compares a user script with.

usage: native.py KERNEL_ELF OUT_LOG [APP_TBF[@ADDR] ...] [options]

  --secs N              how long the run lasts (default 10); the kernel idles
                        once its processes have exited
  --device DEV          a QEMU device to attach, e.g. virtio-gpu-device
                        (repeatable; none by default, as under KMiri)
  --input AFTER:MS:TEXT once AFTER (empty: at once) has appeared on the
                        console, wait MS milliseconds and type TEXT, with \\n,
                        \\r and \\\\ escapes (repeatable; in order), as the
                        `[[uart16550.input]]` of a KMiri config does

An application goes at ADDR, by default 0x80100000, the start of the board's
application flash.
"""

import argparse
import os
import select
import subprocess
import sys
import time


def unescape(text):
    return text.encode().decode("unicode_escape").encode("latin-1")


def main():
    ap = argparse.ArgumentParser(usage=__doc__)
    ap.add_argument("kernel")
    ap.add_argument("out")
    ap.add_argument("apps", nargs="*")
    ap.add_argument("--secs", type=float, default=10)
    ap.add_argument("--device", action="append", default=[])
    ap.add_argument("--input", action="append", default=[])
    ap.add_argument("--qemu", default=os.environ.get("QEMU", "qemu-system-riscv64"))
    args = ap.parse_args()

    cmd = [args.qemu, "-machine", "virt", "-semihosting",
           "-global", "driver=riscv-cpu,property=smepmp,value=true",
           "-global", "virtio-mmio.force-legacy=false",
           "-bios", args.kernel, "-display", "none", "-monitor", "none",
           "-serial", "stdio"]
    for dev in args.device:
        cmd += ["-device", dev]
    for app in args.apps:
        path, _, addr = app.partition("@")
        cmd += ["-device", f"loader,file={path},addr={addr or '0x80100000'}"]
    inputs = []
    for spec in args.input:
        after, ms, text = spec.split(":", 2)
        inputs.append((unescape(after), int(ms) / 1000, unescape(text)))

    qemu = subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    out = b""
    start = time.monotonic()
    seen = None  # when the next input's AFTER appeared
    pos = 0  # the console output the next input's AFTER is looked for in
    while time.monotonic() - start < args.secs:
        ready, _, _ = select.select([qemu.stdout], [], [], 0.01)
        if ready:
            data = os.read(qemu.stdout.fileno(), 4096)
            if not data:
                break
            out += data
        if inputs:
            after, delay, text = inputs[0]
            if seen is None and out.find(after, pos) >= 0:
                seen = time.monotonic()
                pos = out.find(after, pos) + len(after)
            if seen is not None and time.monotonic() - seen >= delay:
                qemu.stdin.write(text)
                qemu.stdin.flush()
                inputs.pop(0)
                seen = None
    qemu.kill()
    qemu.wait()
    with open(args.out, "wb") as f:
        f.write(out)
    if inputs:
        sys.exit(f"native.py: the console never showed {inputs[0][0]!r}")


if __name__ == "__main__":
    main()
