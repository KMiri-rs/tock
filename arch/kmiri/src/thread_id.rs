// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

//! The [`ThreadIdProvider`] for KMiri.

use kernel::platform::chip::ThreadIdProvider;

use crate::{interrupts, machine};

/// Tells apart the main thread and the interrupt entry of each CPU.
pub enum KmiriThreadIdProvider {}

// SAFETY: The ID is made of the CPU and of whether it is in the interrupt
// entry, which interrupts cannot interrupt.
unsafe impl ThreadIdProvider for KmiriThreadIdProvider {
    fn running_thread_id() -> usize {
        machine::current_cpu() << 1 | usize::from(interrupts::in_entry())
    }
}
