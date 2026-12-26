// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

//! The memory hooks of the kernel ([`kernel::memory_hooks`], which says when
//! each is called) for KMiri.
//!
//! KMiri keeps track of the objects in process memory, and checks every access
//! to one against its bounds and its lifetime. It keeps track of what is handed
//! to devices, and checks every access of a device against that.
//!
//! The kernel crate cannot call this crate by name, so it finds these functions
//! by their symbols.

use crate::machine::primitive;
use kernel::memory_hooks::DmaDirection;

/// What KMiri takes for both size and alignment if they are unknown.
const LAYOUT_UNKNOWN: (usize, usize) = (usize::MAX, usize::MAX);

#[unsafe(export_name = "tock_memory_hooks_object_allocated")]
fn object_allocated(ptr: *mut u8, size: usize, align: usize) -> *mut u8 {
    if ptr.is_null() {
        return ptr;
    }
    // SAFETY: The kernel just carved `size` bytes at `ptr` for one object.
    unsafe { primitive::kern_miri_object_born(ptr, size, align) }
}

#[unsafe(export_name = "tock_memory_hooks_object_freed")]
fn object_freed(ptr: *mut u8, layout: Option<(usize, usize)>) -> *mut u8 {
    let (size, align) = layout.unwrap_or(LAYOUT_UNKNOWN);
    // SAFETY: The kernel no longer uses the object at `ptr`.
    unsafe { primitive::kern_miri_object_died(ptr, size, align) }
}

#[unsafe(export_name = "tock_memory_hooks_dma_mapped")]
fn dma_mapped(daddr: usize, ptr: *mut u8, len: usize, direction: DmaDirection) {
    let direction = match direction {
        DmaDirection::ToDevice => 0,
        DmaDirection::FromDevice => 1,
        DmaDirection::Bidirectional => 2,
    };
    // SAFETY: KMiri records the range and accesses nothing.
    unsafe { primitive::kern_miri_dma_map(daddr, ptr, len, direction) }
}

#[unsafe(export_name = "tock_memory_hooks_dma_unmapped")]
fn dma_unmapped(daddr: usize, len: usize) {
    // SAFETY: KMiri drops its record of the range and accesses nothing.
    unsafe { primitive::kern_miri_dma_unmap(daddr, len) }
}
