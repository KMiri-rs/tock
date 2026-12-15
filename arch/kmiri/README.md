KMiri Support for RISC-V
========================

[KMiri](https://github.com/KMiri-rs/KMiri) is Miri extended to run a kernel
on a bare-metal target: it interprets the kernel and reports undefined
behavior, as Miri does for programs on a host. It has no meaning for inline
assembly, so the places of `arch/riscv` and `libraries/riscv-csr` that use
assembly call this crate when built for KMiri (Miri on a `target_os = "none"`
target). This crate keeps the machine-mode CSRs and does what the hardware
and the trap entry assembly do when a trap is taken. The rest of the kernel,
the chip and the board run unchanged.

KMiri does not execute the machine code of processes. Where the kernel
switches to a process, a stand-in set by the board plays the process up to
its next trap.

The `script` module is such a stand-in: it plays the user script of the KMiri
config (`[[user.step]]`, the closed-loop system call scripts KMiri runs for the
ports of other kernels too) and asks the PMP before each memory access of the
script. The `replay` module is another: it plays a process from a recording of
that process on QEMU. The `pmp` module decides, as the hardware does, which
stores the kernel's PMP configuration lets a process make; it is also built
for the host, where its unit tests run.

Outside KMiri this crate is not used. See the crate documentation
(`src/lib.rs`) for what is modelled, and
`boards/configurations/qemu_rv64_virt/qemu_rv64_virt-kmiri` for a board
configured for KMiri.
