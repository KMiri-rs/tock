QEMU RISC-V 32 bit `virt` Configuration Board for KMiri
=======================================================

The `qemu_rv32_virt` board run by [KMiri](https://github.com/KMiri-rs/KMiri),
which interprets the kernel and reports undefined behavior. `src/main.rs` is
that board's `main` unchanged, plus the entry point under KMiri; `kmiri.toml`
describes the machine to KMiri: memory, the linker-script symbols of the
native image, the CLINT, the PLIC, the UART and the (empty) VirtIO MMIO
transports. The RISC-V instructions KMiri cannot interpret are done by
`arch/kmiri`. As on QEMU (the board's Makefile), the hart has Smepmp, which
the kernel uses to lock its own PMP entries.

With KMiri installed as the toolchain's Miri:

    MIRI_SYSROOT=$(rustc --print sysroot) \
    MIRIFLAGS="-Zkmiri-toml=$PWD/kmiri.toml -Zmiri-permissive-provenance" \
    cargo miri run --target riscv32imac-unknown-none-elf

prints the kernel's console output, the same as on QEMU with no application
installed and no VirtIO device attached. KMiri then stops with "all started
CPUs are halted": the kernel waits for an interrupt that no device will
raise.

This board has no Makefile: on QEMU, use `boards/qemu_rv32_virt`. If the
native image's layout changes, the `[layout]` values in `kmiri.toml` need to
follow (`llvm-nm` on the native `qemu_rv32_virt` image).

KMiri does not execute process machine code. The board's process stand-in
waits for upcalls. The replay of a process recorded on QEMU
(`boards/configurations/qemu_rv64_virt/qemu_rv64_virt-kmiri/replay`) works
here too, with a recording made on `qemu-system-riscv32` (the trap entry is
`start_trap`). The `[layout]` values must then be those of the image the
recording was made with: the kernel's PMP entries for its own code follow
them, and the replay checks the PMP against the recording.
