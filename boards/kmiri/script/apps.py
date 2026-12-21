#!/usr/bin/env python3

# Licensed under the Apache License, Version 2.0 or the MIT License.
# SPDX-License-Identifier: Apache-2.0 OR MIT
# Copyright Tock Contributors 2026.

"""Writes the application flash with several applications in it, as
tockloader lays out applications that are linked for fixed addresses: each at
its address, and a padding TBF over the room between one and the next, which
the kernel skips when it looks for the next process.

usage: apps.py OUT APP_TBF[@OFFSET] ...

OFFSET is where the application goes from the start of the application flash
(default: after the one before). OUT is the flash from its start, for
script.sh, or for native.py to load at 0x80100000.
"""

import struct
import sys


def padding(size):
    """A TBF header of version 2 that covers `size` bytes and has no
    application: the checksum is the XOR of the header's other words."""
    first = 2 | (16 << 16)
    return struct.pack("<HHIII", 2, 16, size, 0, first ^ size) + bytes(size - 16)


def main():
    if len(sys.argv) < 3:
        sys.exit(__doc__)
    flash = b""
    for app in sys.argv[2:]:
        path, _, offset = app.partition("@")
        offset = int(offset, 0) if offset else len(flash)
        if offset < len(flash) or 0 < offset - len(flash) < 16:
            sys.exit(f"apps.py: no room for {path} at {offset:#x}")
        if offset > len(flash):
            flash += padding(offset - len(flash))
        with open(path, "rb") as f:
            flash += f.read()
    with open(sys.argv[1], "wb") as f:
        f.write(flash)


if __name__ == "__main__":
    main()
