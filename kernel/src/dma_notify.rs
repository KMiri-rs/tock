// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

//! Tells the KMiri interpreter which memory devices may access.
//!
//! The kernel says what it hands to DMA devices and when it takes it back, so
//! that KMiri checks each access of a device against what the driver handed
//! over. In a native build these functions do nothing.
//!
//! The buffers of [`dma_slice`](crate::utilities::dma_slice) are handed over
//! when they are made and taken back by their `take`. Memory that a driver
//! hands over otherwise, such as the rings of a VirtIO queue, the driver
//! announces itself.

/// What a device may do with memory handed to it.
#[derive(Clone, Copy, Debug)]
pub enum Direction {
    /// The device reads it.
    DeviceReads = 0,
    /// The device writes it.
    DeviceWrites = 1,
    /// The device reads and writes it.
    DeviceReadsWrites = 2,
}

// Not under Miri on a host target (`cargo miri test`), which does not have
// these functions.
#[cfg(not(all(miri, target_os = "none")))]
mod imp {
    use super::Direction;

    /// The kernel hands the `count` values of `T` at `ptr` to devices.
    #[inline(always)]
    pub fn map<T>(_ptr: *const T, _count: usize, _direction: Direction) {}

    /// The kernel takes back the `count` values of `T` at `ptr`, which it
    /// handed over by `map` with the same `ptr` and `count`.
    #[inline(always)]
    pub fn unmap<T>(_ptr: *const T, _count: usize) {}
}

#[cfg(all(miri, target_os = "none"))]
mod imp {
    use super::Direction;
    use core::mem::size_of;

    unsafe extern "Rust" {
        fn kern_miri_dma_map(daddr: usize, ptr: *mut u8, len: usize, dir: usize);
        fn kern_miri_dma_unmap(daddr: usize, len: usize);
    }

    /// The kernel hands the `count` values of `T` at `ptr` to devices.
    pub fn map<T>(ptr: *const T, count: usize, direction: Direction) {
        // SAFETY: A notification, which KMiri checks.
        unsafe {
            // This machine translates no device addresses.
            kern_miri_dma_map(
                ptr.addr(),
                ptr.cast_mut().cast(),
                count * size_of::<T>(),
                direction as usize,
            )
        }
    }

    /// The kernel takes back the `count` values of `T` at `ptr`, which it
    /// handed over by `map` with the same `ptr` and `count`.
    pub fn unmap<T>(ptr: *const T, count: usize) {
        // SAFETY: A notification, which KMiri checks.
        unsafe { kern_miri_dma_unmap(ptr.addr(), count * size_of::<T>()) }
    }
}

pub use imp::*;
