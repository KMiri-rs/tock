Tock Architecture Support for KMiri
===================================

[KMiri](https://github.com/KMiri-rs/KMiri) is Miri extended to run a kernel:
it interprets the kernel and reports undefined behavior, as Miri does for
programs on a host. It models no real processor. A kernel reaches the machine
through a small set of primitives, `kern_miri_*`, that say what the kernel
wants of a machine (turn interrupts off, set the timer, run the process until
it needs the kernel) and not how a processor does it.

This crate is the architecture layer of Tock on those primitives, next to
`arch/cortex-m` and `arch/riscv`:

- `machine`: the CPU, interrupt, timer and user execution primitives used by
  this architecture.
- `interrupts`: the interrupt entry. It only records what happened; the kernel
  loop does the work, as on the other architectures.
- `syscall`: `UserspaceKernelBoundary`. A process is a list of steps in the
  machine description; `switch_to_process` runs it until the next system call,
  fault or interrupt.
- `mpu`: memory protection as a table of regions. Each access that a step
  makes is looked up in it. The kernel's own accesses to process memory are
  not: they are ordinary Rust, which KMiri checks itself.
- `thread_id`, `dma_fence`: the other traits that the kernel asks of an
  architecture.

The kernel declares the memory primitives it uses directly, because the
architecture crate already depends on the kernel. `kernel/src/process_standard.rs`
registers the grant table, upcall queue, process struct and grants, except
custom grants.
`kernel/src/utilities/dma_slice.rs` and the VirtIO drivers register the buffers
and rings a device may access. These calls are compiled only for a bare-metal
Miri target, leaving host tests and hardware builds unchanged.

`cargo test -p kmiri` runs the unit tests of `mpu` on the host. The other parts
do something only under KMiri; built otherwise, the primitives panic.

See `chips/kmiri_chip` and `boards/kmiri` for the chip and the board, and
`boards/configurations/kmiri` for the boards to run.
