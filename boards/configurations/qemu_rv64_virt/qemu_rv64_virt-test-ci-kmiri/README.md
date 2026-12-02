QEMU RISC-V 64 bit `virt` Configuration Board for CI, for KMiri
===============================================================

The `qemu_rv64_virt-test-ci` board, on which Tock's CI runs its QEMU tests
(`tools/ci/qemu-virt-ci-runner`), run by
[KMiri](https://github.com/KMiri-rs/KMiri) instead. `src/main.rs` is that
board's `main` unchanged, plus the entry point under KMiri. `kmiri.toml` is
that of `qemu_rv64_virt-kmiri` with the layout of this board's image.

KMiri does not model the VirtIO RNG, keyboard and GPU that the board's
Makefile attaches on QEMU. Under KMiri the kernel finds none of them, so it
has no screen, no LEDs (which this board draws on the screen) and no buttons
(which it reads from the keyboard).

Running the kernel and replaying a process work as for
`qemu_rv64_virt-kmiri` (see its `README.md` and `replay/README.md`), with the
scripts there. Record on this board's native image, built as described there,
on QEMU without those devices (`capture.sh` attaches none), so that the kernel
sees the same machine on QEMU and under KMiri. With the devices, the kernel
sets up the screen, LED and button drivers: the processes start with more
memory, and their LED and button system calls get other answers.

    ../qemu_rv64_virt-kmiri/replay/capture.sh KERNEL_ELF APP.tbf OUT
    KMIRI_BOARD=. ../qemu_rv64_virt-kmiri/replay/replay.sh APP.tbf OUT.rpl OUT.native.log
