#!/usr/bin/env python3

# Licensed under the Apache License, Version 2.0 or the MIT License.
# SPDX-License-Identifier: Apache-2.0 OR MIT
# Copyright Tock Contributors 2026.

"""Runs the kernel natively on QEMU with applications in flash and records
its console output: the run that script.sh compares a step file with.

usage: native.py KERNEL_ELF OUT_LOG [APP_TBF[@ADDR] ...] [options]

  --secs N              how long the run lasts (default 10); the kernel idles
                        once its processes have exited
  --device DEV          a QEMU device to attach, e.g. virtio-gpu-device
                        (repeatable; none by default, as under KMiri)
  --input AFTER:MS:TEXT once AFTER (empty: at once) has appeared on the
                        console, wait MS milliseconds and type TEXT, with \\n,
                        \\r and \\\\ escapes (repeatable; in order), as the
                        `[[virtio_console.input]]` of a KMiri config does
  --key AFTER:MS:KEY    the same, but press and release KEY (a QEMU key name,
                        e.g. `up`) on the VirtIO keyboard, through QMP's
                        `input-send-event`, one command for each, as Tock's CI
                        does; in order with the --input ones. A KMiri config
                        has two `[[virtio_keyboard.input]]` entries for it

An application goes at ADDR, by default 0x80100000, the start of the board's
application flash.
"""

import argparse
import json
import os
import select
import socket
import subprocess
import sys
import tempfile
import time


def unescape(text):
    return text.encode().decode("unicode_escape").encode("latin-1")


class Event(argparse.Action):
    """--input and --key, kept in the order they are given."""

    def __call__(self, parser, namespace, value, option_string=None):
        after, ms, what = value.split(":", 2)
        what = unescape(what) if option_string == "--input" else what
        events = getattr(namespace, "events", None) or []
        events.append((option_string, unescape(after), int(ms) / 1000, what))
        namespace.events = events


class Qmp:
    """QEMU's machine protocol, on a UNIX socket."""

    def __init__(self, path):
        self.sock = socket.socket(socket.AF_UNIX)
        self.sock.connect(path)
        self.file = self.sock.makefile("rwb")
        self.reply()  # the greeting
        self.execute("qmp_capabilities")

    def reply(self):
        while True:
            message = json.loads(self.file.readline())
            if "event" not in message:
                return message

    def execute(self, command, arguments=None):
        message = {"execute": command}
        if arguments is not None:
            message["arguments"] = arguments
        self.file.write(json.dumps(message).encode() + b"\n")
        self.file.flush()
        reply = self.reply()
        if "error" in reply:
            sys.exit(f"native.py: QMP {command}: {reply['error']}")

    def key(self, key, down):
        event = {"type": "key", "data": {"down": down, "key": {"type": "qcode", "data": key}}}
        self.execute("input-send-event", {"events": [event]})


def main():
    ap = argparse.ArgumentParser(usage=__doc__)
    ap.add_argument("kernel")
    ap.add_argument("out")
    ap.add_argument("apps", nargs="*")
    ap.add_argument("--secs", type=float, default=10)
    ap.add_argument("--device", action="append", default=[])
    ap.add_argument("--input", action=Event, dest="events", default=[])
    ap.add_argument("--key", action=Event, dest="events", default=[])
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
    inputs = args.events
    qmp, qmp_path = None, None
    if any(kind == "--key" for kind, *_ in inputs):
        qmp_path = os.path.join(tempfile.mkdtemp(), "qmp")
        cmd += ["-qmp", f"unix:{qmp_path},server=on,wait=off"]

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
            kind, after, delay, what = inputs[0]
            if seen is None and out.find(after, pos) >= 0:
                seen = time.monotonic()
                pos = out.find(after, pos) + len(after)
            if seen is not None and time.monotonic() - seen >= delay:
                if kind == "--key":
                    qmp = qmp or Qmp(qmp_path)
                    qmp.key(what, True)
                    qmp.key(what, False)
                else:
                    qemu.stdin.write(what)
                    qemu.stdin.flush()
                inputs.pop(0)
                seen = None
    qemu.kill()
    qemu.wait()
    with open(args.out, "wb") as f:
        f.write(out)
    if inputs:
        sys.exit(f"native.py: the console never showed {inputs[0][1]!r}")


if __name__ == "__main__":
    main()
