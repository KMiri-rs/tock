// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

//! Tells the KMiri interpreter which blocks of process memory the kernel
//! hands out and takes back, so that it checks every access to such a block
//! against its bounds and its lifetime.
//!
//! The blocks are the ones `ProcessStandard` carves from the top of a
//! process's memory: the grant pointers, the upcall queue, the process struct
//! and each grant. The kernel keeps deciding where they go. In a native build
//! these functions do nothing.

#[cfg(not(miri))]
mod imp {
    /// After the kernel carved `size` bytes aligned to `align` at `ptr`.
    /// Returns the pointer to use for the block.
    #[inline(always)]
    pub(crate) fn born(ptr: *mut u8, _size: usize, _align: usize) -> *mut u8 {
        ptr
    }

    /// When the kernel stops using the block at `ptr`.
    #[inline(always)]
    pub(crate) fn died(_ptr: *mut u8) {}
}

#[cfg(miri)]
mod imp {
    unsafe extern "Rust" {
        fn kern_miri_object_born(ptr: *mut u8, size: usize, align: usize) -> *mut u8;
        fn kern_miri_object_died(ptr: *mut u8, size: usize, align: usize) -> *mut u8;
    }

    /// What KMiri takes for both size and alignment if they are unknown.
    const LAYOUT_UNKNOWN: usize = usize::MAX;

    /// After the kernel carved `size` bytes aligned to `align` at `ptr`.
    /// Returns the pointer to use for the block.
    pub(crate) fn born(ptr: *mut u8, size: usize, align: usize) -> *mut u8 {
        // SAFETY: The kernel just carved `size` bytes at `ptr` for one block.
        unsafe { kern_miri_object_born(ptr, size, align) }
    }

    /// When the kernel stops using the block at `ptr`. It does not keep the
    /// layout of a grant.
    pub(crate) fn died(ptr: *mut u8) {
        // SAFETY: The kernel no longer uses the block at `ptr`.
        unsafe {
            kern_miri_object_died(ptr, LAYOUT_UNKNOWN, LAYOUT_UNKNOWN);
        }
    }
}

pub(crate) use imp::*;
