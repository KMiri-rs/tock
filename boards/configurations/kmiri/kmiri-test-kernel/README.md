KMiri Kernel-Test Configuration Board
=====================================

The KMiri board (`boards/kmiri`) with kernel tests. Like
`nrf52840dk-test-kernel`, it starts the tests before the main loop and reports
on the console:

- By default, the tests of `nrf52840dk-test-kernel` that need no hardware
  (software SHA-256, HMAC-SHA256 and SipHash-2-4). `src/test/` holds copies of
  that board's files. The run ends with `All tests finished.`
- The first program argument can name one case of the capsules in `capsules/`
  instead (see `CASES` in `src/main.rs`). Each case has a control
  (`<case>-control`) that uses the same kernel interface as intended. The
  grant cases need a loaded process: give the `Apps` region of `kmiri.toml` an
  application image (`file = "<image>.tbf"`) and link the program that the
  process runs, `driver_a` or `driver_b` of KMiri-rs' `user-programs/tock/`:
  `build.sh tock/driver_a <dir>`, then
  `cargo miri run --config 'paths=["<dir>"]'`. (`steps/` has the same as
  `[user] program` files.) KMiri does not execute the machine code of a
  process.

`kmiri.toml` describes the machine: one CPU and a console.

Running
-------

From this directory:

```
MIRI_SYSROOT=$(rustc --print sysroot) \
MIRIFLAGS="-Zkmiri-toml=$PWD/kmiri.toml -Zmiri-permissive-provenance" \
cargo miri run --release --target riscv64imac-unknown-none-elf [-- <case>]
```

The target only gives the data layout; the kernel is interpreted, and nothing
in it depends on the processor. `--release` matters, as on hardware: the
software SHA-256 test relies on the release profile's wrapping arithmetic, and
with the overflow checks of the dev profile it panics
(`capsules/extra/src/sha256.rs`).

The run ends when the kernel waits for interrupts that nothing can raise
(KMiri: "all started CPUs are halted"), or at the first undefined behavior.
