// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

//! The architecture layer for KMiri.
//!
//! KMiri runs the kernel in an interpreter for Rust. The machine it gives the
//! kernel is no real CPU: it has no registers, no instructions and no
//! interrupt controller. The kernel asks for what it needs by calling
//! functions of the interpreter ([`machine`]): the time, a timer, interrupt
//! lines, the next step of a user program.
//!
//! This crate implements the kernel's architecture traits on those functions:
//! the system call boundary ([`syscall`]), memory protection ([`mpu`]), the
//! DMA fence ([`dma_fence`]) and the thread ID ([`thread_id`]). Process
//! allocation and DMA use the memory primitives directly in the kernel and
//! VirtIO drivers. No other architecture crate runs under KMiri.

#![no_std]

pub mod dma_fence;
pub mod interrupts;
pub mod machine;
pub mod mpu;
pub mod syscall;
pub mod thread_id;
