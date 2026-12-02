// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

//! The RISC-V machine under KMiri: what stands in for the instructions that
//! KMiri cannot interpret.
//!
//! KMiri runs the kernel in an interpreter for Rust, which has no meaning for
//! inline assembly. Tock keeps its RISC-V assembly in a few places of
//! `arch/riscv` and `libraries/riscv-csr`, each with a non-assembly branch for
//! host builds. Under KMiri (Miri on the bare-metal target) those places call
//! this crate, and the rest of the kernel, the chip and the board run
//! unchanged. Outside KMiri this crate holds only the PMP decision ([`pmp`]);
//! Miri on a host target (`cargo miri test`) gets the host mocks as before.
//!
//! This crate keeps the machine-mode CSR file and does what the hardware and
//! the trap entry assembly do when a trap is taken. Interrupts themselves,
//! the clock and the devices belong to the KMiri machine; this crate reaches
//! them through the `kern_miri_*` functions.
//!
//! What is modelled:
//!
//! - `mstatus.MIE` is the interrupt flag of the KMiri CPU. The other bits of
//!   `mstatus` read back what was written.
//! - `mie`: the machine software, timer and external interrupt bits mask and
//!   unmask those interrupts in the KMiri machine. Reset value 0.
//! - `mip`: those three bits show whether the device raises the interrupt.
//!   Writes to them are ignored.
//! - `mcause`: set to the trap's cause when a trap is taken.
//! - `pmpcfg*` and `pmpaddr*` (on RV64, address bits 55..2 only) read back
//!   what was written. They decide which stores a process stand-in may make
//!   ([`pmp`], [`ProcessContext::store`]).
//! - Every other CSR (`mtvec`, `mscratch`, `mepc`, `mtval`, `mseccfg`,
//!   counters) reads back what was written and has no effect on the kernel.
//! - Processes: KMiri does not execute process machine code. Where the kernel
//!   switches to a process, a stand-in set by the board plays the process up
//!   to its next trap ([`set_process_stand_in`]).

#![cfg_attr(not(test), no_std)]

pub mod pmp;

#[cfg(all(miri, target_os = "none"))]
mod machine;
#[cfg(all(miri, target_os = "none"))]
pub use machine::*;
#[cfg(all(miri, target_os = "none"))]
pub mod replay;
