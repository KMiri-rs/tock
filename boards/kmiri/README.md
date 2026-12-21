KMiri Board
===========

Tock on the machine that [KMiri](https://github.com/KMiri-rs/KMiri), an
interpreter that checks a kernel for undefined behavior, gives it. The board
is `boards/qemu_rv64_virt` on `arch/kmiri` and `chips/kmiri_chip`: the same
capsules and the same VirtIO drivers. Its console is a VirtIO console, driven
by the kernel's own driver; the machine's plain text output is used only by
the panic handler.

This crate is a library. The boards to run are in `boards/configurations/kmiri`:

- `kmiri-test-ci`: what Tock's CI runs on QEMU.
- `kmiri-test-kernel`: kernel tests that start before the main loop.

`script/` runs a board with processes and compares it with a native run.
