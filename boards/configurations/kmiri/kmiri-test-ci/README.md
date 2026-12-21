KMiri Configuration Board for CI
================================

The KMiri board (`boards/kmiri`) set up as `qemu_rv64_virt-test-ci`, on which
Tock's CI runs its QEMU tests (`tools/ci/qemu-virt-ci-runner`): the same
capsules, driver numbers and process slots. `kmiri.toml` describes the machine:
one CPU and VirtIO devices.

Of the VirtIO RNG, keyboard and GPU that the QEMU board's Makefile attaches,
`kmiri.toml` has the RNG and the GPU, where QEMU puts them when attached
without the keyboard. The kernel's keyboard driver gives the event queue 3
entries, which KMiri reports (the size of a split virtqueue is a power of 2,
VIRTIO 1.3 section 2.7; QEMU does not check it), so with the keyboard the
kernel stops while it starts; only the CI test that types on the keyboard adds
it (`ci/ci.sh`). Without it the kernel has a screen and LEDs (which this board
draws on the screen), and no buttons (which it reads from the keyboard). The
GPU keeps the image that QEMU's `screendump` would give in `screen.ppm` (run by
`script.sh`, in `NAME.kmiri.screen.ppm` in the current directory): Tock's CI
compares the SHA-256 of that image with the expected one for the tests that
draw (`tools/ci/qemu-virt-ci-runner/src/boards/qemu_rv64_virt.rs`).

Under Stacked Borrows the kernel stops at its first drawing: the GPU driver
hands the device the address of the frame (`as_ptr() as u64`, which exposes a
shared child of the `&'static mut`) and then moves that `&'static mut` into a
`TakeCell`, a reborrow that Stacked Borrows counts as a write and that removes
the exposed tag before the device reads the frame. Tree Borrows accepts it,
and is the mode to run these tests in.


The CI tests
------------

`ci/ci.sh [TEST ...]` runs the CI's tests under KMiri, in directory TEST of the
current directory: the CI's application, its system calls taken from its step
file (see `boards/kmiri/script`), the console input the test types
(`[[virtio_console.input]]`), and the checks of the CI: its needles in the
console output and, for the tests that draw, the SHA-256 of the screen, taken
once the kernel waits with its process exited. A test fails if KMiri reports
undefined behavior.

It also compares the system calls with those of the native run,
`ci/TEST.native.log`: the `qemu_rv64_virt-test-ci` image on QEMU with the RNG
and the GPU only, made with `boards/kmiri/script/native.py` and the test's
input. The step files are those of `boards/kmiri/script/fixtures` and, for the
applications only these tests run, `ci/*.toml`; `syscall-return.toml` is
written by `trace2script.py` from its native run.

`led-odd-logo` and `pconsole-list` run two processes, each with its own step
file: `ci/tock-logo.0x80110080.tbf` and `ci/blink.0x80110080.tbf` are the
second applications, built for the second place in flash, and `ci/blink.toml`
is `blink` on this board, which has LEDs. `blink` never exits; its steps end
waiting after a second of blinking, and its system calls are compared with the
native run's up to there. `button_print` runs on the board's machine with the
VirtIO keyboard added before the GPU, where QEMU puts it when attached after
the RNG and the GPU (its native run is made with `--device
virtio-keyboard-device` last): the CI's up arrow, which the board makes button
0, goes down 100 ms after the process has printed "[TEST] Button Press" and up
1 ms later (`[[virtio_keyboard.input]]`).

As the kernel is, KMiri reports undefined behavior in the nine tests in which
a process allows a buffer: tock/tock#4332 (see "Fixtures" in
`boards/kmiri/script/README.md`). `led-odd` and `pconsole-help` pass, and
`button_print` stops while the kernel starts, at the keyboard's event queue of
3 entries. With those two fixed (the queue given 4 entries), the twelve pass,
and the system calls of each process are those of the native run except in
`console`, `tock-logo` and `led-odd-logo`: there the console input, and the
GPU's answer to the frame the process writes, come sooner in machine time than
on QEMU, before the process yields to wait for them, and the kernel schedules
the upcall before the process's `yield` rather than after it.

The memory of a process is 160 bytes shorter than natively, which `script.sh`
prints on its own: the kernel keeps its `ProcessStandard` at the top of that
memory, and here it holds 128 bytes of registers instead of 272 and 208 bytes
of memory protection regions instead of 224.
