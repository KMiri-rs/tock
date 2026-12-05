Replaying processes under KMiri
===============================

KMiri interprets the kernel; it does not execute the machine code of
processes. Where the kernel switches to a process, `kmiri::run_process` calls
a *process stand-in*, which plays the process up to its next trap. The
stand-in here, `kmiri::replay`, plays a process from a recording of that
process running on QEMU: for every trap the process took, the recording holds
`mcause`, `mepc`, the registers, the PMP configuration and the process's RAM.

Replaying a trap

1. checks that the PMP configuration the kernel set up under KMiri is the
   recorded one,
2. stores the recorded RAM contents into the process's memory, wherever the
   PMP lets the process store (the process is untrusted: it may have written
   any of those bytes),
3. loads the recorded registers and `mepc`, and raises the recorded trap.

The kernel thus sees the process as it was on the hardware, and KMiri checks
everything the kernel does with it. The kernel's system call trace
(`kernel/trace_syscalls`) under KMiri can be compared with the native one.


Recording
---------

Build the kernel natively, with the system call trace and the process loading
messages:

    cargo build --release --features kernel/trace_syscalls,kernel/debug_load_processes

Build the application for `rv64imac` with flash at `0x80100080` and RAM at
`0x80300000` (libtock-c: `make TOCK_TARGETS='rv64imac|rv64imac.0x80100080.0x80300000|0x80100080|0x80300000'`),
then, with `qemu-system-riscv64` and `gdb-multiarch` installed:

    replay/capture.sh ../../../../target/riscv64imac-unknown-none-elf/release/qemu_rv64_virt-kmiri APP.tbf OUT

This writes `OUT.native.log` (the console output of a plain run) and
`OUT.rpl` (the recording, from a second run under gdb; `OUT.capture.log` is
its console output).


Replaying
---------

With KMiri installed as the toolchain's Miri:

    replay/replay.sh APP.tbf OUT.rpl OUT.native.log

prints whether KMiri reported undefined behavior and whether the system calls
are the same as in the native run (timer values, which differ between runs,
are left out of the comparison). The KMiri output is in `OUT.rpl.kmiri.out`
and `OUT.rpl.kmiri.err` in the current directory. KMiri ends with "all
started CPUs are halted" once the process has exited and the kernel waits for
an interrupt that no device will raise.



Other boards
------------

The scripts serve other boards configured for KMiri: record on the other
board's native image, and replay with `KMIRI_BOARD` set to the other board's
directory (default: this one). See `../qemu_rv64_virt-test-ci-kmiri`.


Fixtures
--------

`fixtures/` holds two libtock-c (3b28e7d3) applications with their recordings
and native console output, made as above from this board at tock 327a022:

- `led-odd`: the system calls are the same as natively; no undefined behavior.
- `c_hello`: at its first console write, KMiri reports undefined behavior in
  `kernel::processbuffer`: the buffer the process allowed is made into a
  reference from a pointer without provenance. The RISC-V system call path
  keeps the process's registers as `usize` and turns the buffer address into
  a pointer with `CapabilityPtr::from(usize)`, which gives it no provenance
  (tock/tock#4332). This was foreseen in the review of tock/tock#4250 and is
  not fixed upstream.


Limitations
-----------

- Interrupts that the process took on the hardware are not replayed (they are
  skipped); under KMiri, interrupts come from the machine model. A process is
  interrupted only when the kernel switches to it (`kmiri::run_process`), not
  between its instructions. The fixtures' recordings hold no interrupts.
- The process's loads are not checked against the PMP; its stores are, by
  storing the recorded RAM only where the PMP allows it.
- Locked PMP entries (`pmpcfg.L`) and Smepmp's `mseccfg.MML` are not modelled
  (KMiri stops if the kernel uses them); the board uses neither.
- One hart.
