QEMU RISC-V 64 bit `virt` Configuration Board for CI, for KMiri
===============================================================

The `qemu_rv64_virt-test-ci` board, on which Tock's CI runs its QEMU tests
(`tools/ci/qemu-virt-ci-runner`), run by
[KMiri](https://github.com/KMiri-rs/KMiri) instead. `src/main.rs` is that
board's `main` unchanged, plus the entry point under KMiri. `kmiri.toml` is
that of `qemu_rv64_virt-kmiri` with the layout of this board's image.

Of the VirtIO RNG, keyboard and GPU that the board's Makefile attaches on
QEMU, KMiri models the RNG and the GPU (`kmiri.toml` puts them where QEMU
puts them when attached without the keyboard). Under KMiri the kernel has a
screen and LEDs (which this board draws on the screen), and no buttons (which
it reads from the keyboard). The GPU keeps the image that QEMU's `screendump`
would give in `screen.ppm`, next to the configuration file in use: Tock's CI
compares the SHA-256 of that image with the expected one for the tests that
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
