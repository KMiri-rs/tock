Processes under KMiri
=====================

KMiri interprets the kernel; it does not execute the machine code of
processes. Where the kernel switches to a process, the next *steps* of the
process are taken from a file that the machine description names (`[user]
program`): the system calls the application makes and the memory it accesses.
The process itself is the kernel's own: loaded from its TBF in flash, with its
memory, grants and upcalls; only what the process's code would compute is
written down. KMiri runs the user programs of other kernels in the same way.

A step is

- a system call: `nr` is the class (0 yield, 1 subscribe, 2 command, 3
  read-write allow, 4 read-only allow, 5 memop, 6 exit) and `args` its four
  arguments. `expect` checks the first value the kernel returns (the return
  variant). The step's `name` names the four values returned: `$name`,
  `$name.1`, `$name.2`, `$name.3`. Where the kernel resumes the process in an
  upcall after a `yield`, those are the upcall's arguments.
- a memory access of the process: `write`, `check`, `load`. The architecture
  layer looks it up in the memory protection (`arch/kmiri/src/mpu.rs`), as the
  kernel configured it; if the process may not make it, the process faults.
- `run = "<nanoseconds>"`: the process computes for that long. The machine's
  time moves on, and an interrupt that becomes pending meanwhile interrupts
  the process; it goes on when the kernel next runs it.

Arguments may use what this run returned, such as the time the alarm gave or
where `sbrk` put the heap, and `$start`..`$start.3`, the values the kernel
starts the process with (its flash, the start and size of its memory, its
break).

    script/script.sh APP.tbf STEPS.toml [NATIVE_LOG]

runs the `kmiri-test-ci` board (`KMIRI_BOARD` names another one) with the
application loaded into flash and the steps, and compares the kernel's system
call trace (`kernel/trace_syscalls`) with that of the application run
natively, timer values left out. The length of the process's memory, which the
kernel hands the process when it starts it, is compared on its own: it includes
the kernel's process struct, whose size depends on the architecture layer.
KMiri's output is in `STEPS.kmiri.out` and `STEPS.kmiri.err` in the current
directory. KMiri ends with "all started CPUs are halted" once the process has
exited and the kernel waits for an interrupt that no device will raise.


Several processes
-----------------

Each process has its own step file. KMiri keeps a process's place in its steps
in the process's program counter, which the kernel keeps for each process:
when the kernel switches between processes, each goes on where it was. A
process whose program counter the kernel set itself either goes on (an upcall)
or starts: at the address where the kernel starts an application (its first
`function_call` in the native trace, the `init` function of its TBF) it takes
the steps that the machine description gives for that address,

    [user]
    program = [
        { file = "/path/led-odd.toml", entry = 0x801000a8 },
        { file = "/path/tock-logo.toml", entry = 0x801100a8 },
    ]

so that the steps do not depend on which process the scheduler runs first (on
this board the round-robin scheduler starts with the last one loaded).
`script.sh` takes such a `[user]` table in place of a step file, and in place
of the TBF the application flash with the applications in it:

    script/apps.py OUT.apps FIRST.tbf SECOND.tbf@0x10000

lays them out as tockloader does for applications linked for fixed addresses:
the first at the start of the application flash, the second 0x10000 on, built
for flash at `0x80110080` and RAM at `0x80310000`, and a padding TBF between
them. `native.py` loads the same file (`OUT.apps@0x80100000`). The system calls
are compared process by process: how the kernel interleaves two processes
depends on when their interrupts come. See the `led-odd-logo` and
`pconsole-list` tests of `boards/configurations/kmiri/kmiri-test-ci/ci/ci.sh`.


The native run
--------------

The native runs are those of the `qemu_rv64_virt` board on QEMU. The
application's memory is at the same addresses there and under KMiri. Build the
board with the system call trace and the process loading messages, from
`boards/configurations/qemu_rv64_virt/qemu_rv64_virt-test-ci`:

    cargo build --release --features kernel/trace_syscalls,kernel/debug_load_processes

Build the application for `rv64imac` with flash at `0x80100080` and RAM at
`0x80300000` (libtock-c: `make TOCK_TARGETS='rv64imac|rv64imac.0x80100080.0x80300000|0x80100080|0x80300000'`),
then, with `qemu-system-riscv64` installed,

    script/native.py KERNEL_ELF OUT.native.log APP.tbf \
        --device virtio-rng-device --device virtio-gpu-device

records the console output of the application (`--input` types into the
console, `--key` on a VirtIO keyboard; see `native.py --help`). Give QEMU the
devices of the machine description: with other devices the kernel sets up other
drivers, the process starts with other memory and its system calls get other
answers.

`script/trace2script.py OUT.native.log > STEPS.toml` writes the steps from the
native run's trace: its system calls in order, each returned value checked
against the native run, but for the end of the process's memory (memop 3),
which depends on the port, with the text of each console write taken from the
console output. It does for applications whose behavior the trace shows, such
as libtock-c's `tests/syscall-return`; what an application computes from data
the trace does not show (the character it read, the picture it drew) must be
written into the steps by hand.


Fixtures
--------

`fixtures/` holds the steps of libtock-c (3b28e7d3) applications, with their
TBFs and native console output. The native runs are of a machine without RNG
and GPU, and of a `qemu_rv64_virt` image without the capsules that
`qemu_rv64_virt-test-ci` adds, at tock 327a022: `c_hello`, `exit` (prints, waits
a second on the alarm, prints, exits), `led-odd` and `blink` (no LEDs without a
screen: their first command fails and they exit), `c_hello-past-brk`, which
writes past the process's break and faults, and `busy` (`busy.c`): it sets the
alarm a second ahead and computes for two seconds before it waits for the
alarm, so that the alarm's interrupt comes while the process runs (a `run`
step). With `busy-1ms.toml`, which computes for a millisecond only, the
interrupt comes after the process has yielded: the kernel schedules the upcall
after the process's `yield` rather than before, the one difference from the
native trace.

At the first console write of `c_hello`, `exit` and `busy` KMiri reports
undefined behavior in `kernel::processbuffer`: the buffer the process allowed is
made into a reference from a pointer without provenance. The process's registers
are kept as `usize`, and the buffer address becomes a pointer with
`CapabilityPtr::from(usize)`, which gives it no provenance (tock/tock#4332).
This was foreseen in the review of tock/tock#4250 and is not fixed upstream.


Limitations
-----------

- An application that never exits is written down up to some point, where its
  steps end waiting (a `yield` whose upcall never comes).
- The process's code does not run: what the process computes from the kernel's
  results must be written into the steps, as the fixtures do.
- The kernel's own accesses to process memory are not looked up in the memory
  protection table.
