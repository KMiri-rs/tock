QEMU RISC-V 64 bit `virt` Kernel-Test Configuration Board, for KMiri
====================================================================

The `qemu_rv64_virt` board with kernel tests, for running under
[KMiri](https://github.com/KMiri-rs/KMiri), an interpreter for Rust that
checks for undefined behavior. Like `nrf52840dk-test-kernel`, the board starts
the tests before the main loop and reports on the console:

- By default, the tests of `nrf52840dk-test-kernel` that need no hardware
  (software SHA-256, HMAC-SHA256 and SipHash-2-4). `src/test/` holds copies of
  that board's files. The run ends with `All tests finished.`
- Under KMiri, the first program argument can name one case of the capsules in
  `capsules/` instead (see `CASES` in `src/main.rs`). Each case has a control
  (`<case>-control`) that uses the same kernel interface as intended. The
  grant cases need a loaded process: give the `Apps` region of `kmiri.toml` an
  application image (`file = "<image>.tbf"`). KMiri does not execute process
  code; a stand-in (`stand_in` in `src/main.rs`) makes the case's system calls
  in the process's place.

`src/main.rs` is the `main` of `qemu_rv64_virt` with the tests added, plus the
entry point under KMiri. `kmiri.toml` describes the machine, with the layout
of this board's release image (`llvm-nm`).

Running
-------

On QEMU, build with `cargo build --release` and start
`qemu-system-riscv64 -machine virt -semihosting -bios <image>`.

Under KMiri, from this directory:

```
MIRI_SYSROOT=$(rustc --print sysroot) \
MIRIFLAGS="-Zkmiri-toml=$PWD/kmiri.toml -Zmiri-permissive-provenance" \
cargo miri run --release --target riscv64imac-unknown-none-elf [-- <case>]
```

`--release` matters, as natively: the software SHA-256 test relies on the
release profile's wrapping arithmetic, and with the overflow checks of the
dev profile it panics (`capsules/extra/src/sha256.rs`).

The run ends when the kernel waits for interrupts that nothing can raise
(KMiri: "all started CPUs are halted"), or at the first undefined behavior.
