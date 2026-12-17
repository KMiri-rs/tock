QEMU RISC-V 64 bit `virt` Configuration Board for CI, for KMiri
===============================================================

The `qemu_rv64_virt-test-ci` board, on which Tock's CI runs its QEMU tests
(`tools/ci/qemu-virt-ci-runner`), run by
[KMiri](https://github.com/KMiri-rs/KMiri) instead. `src/main.rs` is that
board's `main` unchanged, plus the entry point under KMiri. `kmiri.toml` is
that of `qemu_rv64_virt-kmiri` with the layout of this board's image.

Of the VirtIO RNG, keyboard and GPU that the board's Makefile attaches on
QEMU, `kmiri.toml` has the RNG and the GPU, where QEMU puts them when attached
without the keyboard. The kernel's keyboard driver gives the event queue 3
entries, which KMiri reports (the size of a split virtqueue is a power of 2,
VIRTIO 1.3 section 2.7; QEMU does not check it), so with the keyboard the
kernel stops while it starts; only the CI test that types on the keyboard adds
it (`ci/ci.sh`). Without it the kernel has a screen and LEDs (which this board
draws on the screen), and no buttons (which it reads from the keyboard). The
GPU keeps the image that QEMU's `screendump`
would give in `screen.ppm` (run by `script.sh`, in `NAME.kmiri.screen.ppm` in
the current directory): Tock's CI compares the SHA-256 of that image with the expected one for the tests that
draw (`tools/ci/qemu-virt-ci-runner/src/boards/qemu_rv64_virt.rs`). On QEMU
the screen of those tests is the same without the keyboard.

Under Stacked Borrows the kernel stops at its first drawing: the GPU driver
hands the device the address of the frame (`as_ptr() as u64`, which exposes a
shared child of the `&'static mut`) and then moves that `&'static mut` into a
`TakeCell`, a reborrow that Stacked Borrows counts as a write and that removes
the exposed tag before the device reads the frame. Tree Borrows accepts it,
and is the mode to run these tests in.

Running the kernel and playing a process from a user script work as for
`qemu_rv64_virt-kmiri` (see its `README.md` and `script/README.md`), with the
scripts there. Run natively on this board's image, built as described there,
on QEMU with the RNG and the GPU only, so that the kernel sees the same
machine on QEMU and under KMiri. With other devices, the kernel sets up other
drivers: the processes start with other memory, and their system calls get
other answers.

    ../qemu_rv64_virt-kmiri/script/native.py KERNEL_ELF OUT.native.log APP.tbf \
        --device virtio-rng-device --device virtio-gpu-device
    KMIRI_BOARD=. ../qemu_rv64_virt-kmiri/script/script.sh APP.tbf SCRIPT.toml OUT.native.log


The CI tests
------------

`ci/ci.sh [TEST ...]` runs the CI's tests of this board under KMiri, in
directory TEST of the current directory: the CI's application, played by its
user script, the console input the test types (`[[uart16550.input]]`, timed
in ticks of `mtime`, 10 MHz), and the checks of the CI: its needles in the
console output and, for the tests that draw, the SHA-256 of the screen, taken
once the kernel waits with its process exited. A test fails if KMiri reports
undefined behavior. It also compares the system calls with those of the
native run (`ci/TEST.native.log`, made with `native.py` as above, with the
test's input). The scripts are those of `../qemu_rv64_virt-kmiri/script/fixtures`
and, for the applications only these tests run, `ci/*.toml`;
`syscall-return.toml` is written by `script/trace2script.py` from its native
run.

Of the CI's twelve tests, `ci.sh` runs all twelve. `led-odd-logo` and
`pconsole-list` run two processes, each from its own script (see "Several
processes" in `script/README.md`): `ci/tock-logo.0x80110080.tbf` and
`ci/blink.0x80110080.tbf` are the second applications, built for the second
place in flash, and `ci/blink.toml` is `blink` on this board, which has LEDs.
`blink` never exits; its script ends waiting after a second of blinking, and
its system calls are compared with the native run's up to there.
`button_print` runs on the board's machine with the VirtIO keyboard added
after the GPU, where QEMU puts it when attached after the RNG and the GPU
(its native run is made with `--device virtio-keyboard-device` last): the CI's
up arrow, which the board makes button 0, goes down 100 ms after the process
has printed "[TEST] Button Press" and up 1 ms later (`[[virtio_keyboard.input]]`).

As the kernel is, KMiri reports undefined behavior in the nine tests in which
a process allows a buffer: tock/tock#4332 (see `script/README.md`); `led-odd`
and `pconsole-help` pass; `button_print` stops while the kernel starts, at the
keyboard's event queue of 3 entries. With those fixed (the queue given 4
entries), the twelve pass, and the system calls of each process are those of
the native run except in `console`, `tock-logo` and `led-odd-logo`: there the
console input, and the GPU's answer to the frame the process writes, come
sooner in machine time than on QEMU, before the process yields to wait for
them, and the kernel schedules the upcall before the process's `yield` rather
than after it.
