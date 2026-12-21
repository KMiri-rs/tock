// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

//! Chip support for the machine that KMiri gives the kernel: one CPU, a timer
//! and VirtIO devices.

#![no_std]

pub use virtio;

pub mod chip;
pub mod console;
pub mod timer;
pub mod virtio_mmio;
