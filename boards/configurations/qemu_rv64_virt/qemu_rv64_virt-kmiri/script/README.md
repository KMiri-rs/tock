Processes as system call scripts under KMiri
============================================

KMiri interprets the kernel; it does not execute the machine code of
processes. Where the kernel switches to a process, `kmiri::run_process` calls
a *process stand-in*. The stand-in `kmiri::script` plays the user script of
the KMiri config: `[[step]]` steps of a file that the config names
(`[user] program`), which KMiri hands out one at a time
(`kern_miri_user_step`), the same scripts KMiri runs for the user programs of
other kernels. The process itself is the kernel's own: loaded from its TBF in
flash, with its memory, grants and upcalls; only what the process's code
would compute is scripted.

A step is

- a system call: `nr` is the class (`a4`: 0 yield, 1 subscribe, 2 command,
  3 read-write allow, 4 read-only allow, 5 memop, 6 exit), `args` are `a0` to
  `a3`. `expect` checks `a0` as the kernel returns it (the return variant).
  The step's `name` names `a0`..`a3`: `$name`, `$name.1`, `$name.2`,
  `$name.3`. Where the kernel resumes the process in an upcall after a
  `yield`, those are the upcall's arguments.
- a memory access of the process: `write`, `check`, `load` (see KMiri's
  `shims/kmiri_user.rs`). The stand-in asks the PMP, as the kernel configured
  it, whether user mode may make it; if not, the process takes the access
  fault.
- `run = "<nanoseconds>"`: the process computes in user mode for that long.
  The machine's time moves on, and an interrupt that became pending meanwhile
  (one that `mie` enables) traps out of user mode, as on the hardware: the
  process is interrupted, and the script goes on when the kernel next runs
  it.

The script is closed-loop: arguments may use what this run returned, such as
the time the alarm gave or where `sbrk` put the heap, and `$start`..`$start.3`,
the registers the kernel starts the process with (its flash, the start and
size of its memory, its break).

    script/script.sh APP.tbf SCRIPT.toml [NATIVE_LOG]

runs the kernel with the application loaded into flash and the script, and
compares the kernel's system call trace (`kernel/trace_syscalls`) with that of
the application run natively, timer values left out. KMiri's output is in
`SCRIPT.kmiri.out` and `SCRIPT.kmiri.err` in the current directory. KMiri ends
with "all started CPUs are halted" once the process has exited and the kernel
waits for an interrupt that no device will raise.


The native run
--------------

Build this board natively, with the system call trace and the process loading
messages:

    cargo build --release --features kernel/trace_syscalls,kernel/debug_load_processes

Build the application for `rv64imac` with flash at `0x80100080` and RAM at
`0x80300000` (libtock-c: `make TOCK_TARGETS='rv64imac|rv64imac.0x80100080.0x80300000|0x80100080|0x80300000'`),
then, with `qemu-system-riscv64` installed,

    script/native.py ../../../../target/riscv64imac-unknown-none-elf/release/qemu_rv64_virt-kmiri OUT.native.log APP.tbf

records the console output of the application run on QEMU (`--input` types
into the console, `--device` attaches a VirtIO device; see `native.py
--help`). Run natively on the machine KMiri models: with other devices the
kernel sets up other drivers, the process starts with other memory and its
system calls get other answers.

`script/trace2script.py OUT.native.log > SCRIPT.toml` writes a script from
the native run's trace: its system calls in order, each return register
checked against the native run, with the text of each console write taken
from the console output. It does for applications whose behavior the trace
shows, such as libtock-c's `tests/syscall-return`; what an application
computes from data the trace does not show (the character it read, the
picture it drew) must be written into the script by hand.

The scripts serve other boards configured for KMiri: run natively on the other
board's image, and run the script with `KMIRI_BOARD` set to the other board's
directory (default: this one). See `../qemu_rv64_virt-test-ci-kmiri`.


Fixtures
--------

`fixtures/` holds scripts of libtock-c (3b28e7d3) applications, with their
TBFs and native console output made as above from this board at tock 327a022:
`c_hello`, `exit` (prints, waits a second on the alarm, prints, exits),
`led-odd` and `blink` (no LEDs on this board: their first command fails and
they exit), `c_hello-past-brk`, which writes past the process's break and
takes a store access fault, and `busy` (`busy.c`): it sets the alarm a second
ahead and computes for two seconds before it waits for the alarm, so that the
alarm's interrupt comes while the process runs (a `run` step). With
`busy-1ms.toml`, which computes for a millisecond only, the interrupt comes
after the process has yielded: the kernel schedules the upcall after the
process's `yield` rather than before, the one difference from the native
trace.

At the first console write of `c_hello`, `exit` and `busy` KMiri reports undefined
behavior in `kernel::processbuffer`: the buffer the process allowed is made
into a reference from a pointer without provenance. The RISC-V system call
path keeps the process's registers as `usize` and turns the buffer address
into a pointer with `CapabilityPtr::from(usize)`, which gives it no provenance
(tock/tock#4332). This was foreseen in the review of tock/tock#4250 and is not
fixed upstream. With that fixed, their system calls are the same as natively.


Limitations
-----------

- One process: KMiri keeps one script.
- The process's code does not run: what the process computes from the
  kernel's results must be written into the script, as the fixtures do.
