QEMU RISC-V 64 bit `virt` Configuration Board for KMiri
=======================================================

The `qemu_rv64_virt` board run by [KMiri](https://github.com/KMiri-rs/KMiri),
which interprets the kernel and reports undefined behavior. `src/main.rs` is
that board's `main` unchanged, plus the entry point under KMiri; `kmiri.toml`
describes the machine to KMiri: memory, the linker-script symbols of the
native image, the CLINT, the PLIC, the UART and the (empty) VirtIO MMIO
transports. The RISC-V instructions KMiri cannot interpret are done by
`arch/kmiri`.

With KMiri installed as the toolchain's Miri:

    MIRI_SYSROOT=$(rustc --print sysroot) \
    MIRIFLAGS="-Zkmiri-toml=$PWD/kmiri.toml -Zmiri-permissive-provenance" \
    cargo miri run --target riscv64imac-unknown-none-elf

prints the kernel's console output, the same as on QEMU with no application
installed and no VirtIO device attached. KMiri then stops with "all started
CPUs are halted": the kernel waits for an interrupt that no device will
raise.

This board has no Makefile: on QEMU, use `boards/qemu_rv64_virt`. If the
native image's layout changes, the `[layout]` values in `kmiri.toml` need to
follow (`llvm-nm` on the native `qemu_rv64_virt` image).

KMiri does not execute process machine code. A process is played from a
system call script that `kmiri.toml` names (`[user] program`, see
`script/README.md`); `script/fixtures/idle.toml` is a process that only waits
for upcalls.
