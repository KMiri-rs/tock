Processes as system call scripts under KMiri
============================================

KMiri interprets the kernel; it does not execute the machine code of
processes. Where the kernel switches to a process, `kmiri::run_process` calls
a *process stand-in*. The stand-in `kmiri::script` plays the user script of
the KMiri config: `[[user.step]]` steps that KMiri hands out one at a time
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

The script is closed-loop: arguments may use what this run returned, such as
the time the alarm gave or where `sbrk` put the heap, and `$start`..`$start.3`,
the registers the kernel starts the process with (its flash, the start and
size of its memory, its break).

    script/script.sh APP.tbf SCRIPT.toml [NATIVE_LOG]

runs the kernel with the application loaded into flash and the script, and
compares the kernel's system call trace (`kernel/trace_syscalls`) with that of
the application run natively (see `../replay/README.md` for the native run),
timer values left out.


Fixtures
--------

`fixtures/` holds scripts of libtock-c (3b28e7d3) applications: `c_hello`
(its TBF and native log are in `../replay/fixtures/`), `exit` (prints, waits a
second on the alarm, prints, exits), `led-odd` and `blink` (no LEDs on this
board: their first command fails and they exit), and `c_hello-past-brk`, which
writes past the process's break and takes a store access fault.

At `c_hello`'s and `exit`'s first console write KMiri reports the undefined
behavior of the read-only allow buffer described in `../replay/README.md`.
With that fixed, their system calls are the same as natively.


Limitations
-----------

- A `run` step (the process computing for a while, during which interrupts
  arrive) is not modelled: the stand-in panics.
- One process: KMiri keeps one script.
- The process's code does not run: what the process computes from the
  kernel's results must be written into the script, as the fixtures do.
