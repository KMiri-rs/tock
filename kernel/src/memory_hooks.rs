// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

//! Hooks at the points where the kernel hands out memory and takes it back,
//! and where it hands memory to devices.
//!
//! An architecture can use them to keep track of what the memory is used for.
//! Hardware does not, so by default a hook does nothing and returns the pointer
//! that it is given.
//!
//! The objects are the blocks that `ProcessStandard` carves from the top of a
//! process's memory: the grant pointers, the upcall queue, the process struct
//! and the grants, except custom grants. The kernel decides where they go either way.
//!
//! The buffers of [`dma_slice`](crate::utilities::dma_slice) are handed to
//! devices when they are made and taken back when they are given up. For memory that a
//! driver hands over otherwise, such as the rings of a VirtIO queue, the driver
//! calls the hooks itself.
//!
//! An architecture crate depends on this one, so the kernel cannot name the
//! functions of an architecture. One that implements the hooks defines them as
//! the symbols that `from_arch` declares, and has its `cfg` select that module.
//! KMiri's is the only one so far.

/// What devices may do with memory that is handed to them.
#[derive(Clone, Copy, Debug)]
pub enum DmaDirection {
    /// They read it.
    ToDevice,
    /// They write it.
    FromDevice,
    /// They read and write it.
    Bidirectional,
}

/// Does nothing: for hardware, and for tests on a host.
#[cfg(not(all(miri, target_os = "none")))]
mod no_op {
    use super::DmaDirection;

    /// The kernel carved an object of `size` bytes aligned to `align` at `ptr`.
    /// Returns the pointer to use for the object.
    #[inline(always)]
    pub(crate) fn object_allocated(ptr: *mut u8, _size: usize, _align: usize) -> *mut u8 {
        ptr
    }

    /// The kernel stops using the object at `ptr`. `layout` is its size and
    /// alignment, `None` if the caller does not know them. Returns the pointer
    /// to reuse the memory with.
    #[inline(always)]
    pub(crate) fn object_freed(ptr: *mut u8, _layout: Option<(usize, usize)>) -> *mut u8 {
        ptr
    }

    /// Devices may access the `len` bytes at `ptr` from now on. They see them
    /// at the address `daddr`.
    #[inline(always)]
    pub fn dma_mapped(_daddr: usize, _ptr: *mut u8, _len: usize, _direction: DmaDirection) {}

    /// Devices may no longer access the `len` bytes that they see at `daddr`,
    /// for which `dma_mapped` was called with the same `daddr` and `len`.
    #[inline(always)]
    pub fn dma_unmapped(_daddr: usize, _len: usize) {}
}

/// The functions of the architecture crate. See `no_op` for what each means.
#[cfg(all(miri, target_os = "none"))]
mod from_arch {
    use super::DmaDirection;

    unsafe extern "Rust" {
        #[link_name = "tock_memory_hooks_object_allocated"]
        pub(crate) safe fn object_allocated(ptr: *mut u8, size: usize, align: usize) -> *mut u8;
        #[link_name = "tock_memory_hooks_object_freed"]
        pub(crate) safe fn object_freed(ptr: *mut u8, layout: Option<(usize, usize)>) -> *mut u8;
        #[link_name = "tock_memory_hooks_dma_mapped"]
        pub safe fn dma_mapped(daddr: usize, ptr: *mut u8, len: usize, direction: DmaDirection);
        #[link_name = "tock_memory_hooks_dma_unmapped"]
        pub safe fn dma_unmapped(daddr: usize, len: usize);
    }
}

// The only place that chooses between the two.
#[cfg(all(miri, target_os = "none"))]
use from_arch as imp;
#[cfg(not(all(miri, target_os = "none")))]
use no_op as imp;

pub use imp::{dma_mapped, dma_unmapped};
pub(crate) use imp::{object_allocated, object_freed};
