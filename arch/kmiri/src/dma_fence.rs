// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

//! The [`DmaFence`] for KMiri.

use kernel::platform::dma_fence::DmaFence;

/// A fence that does nothing: KMiri executes the kernel's memory accesses and
/// those of the devices one after the other, on the same memory.
#[derive(Clone, Copy, Debug)]
pub struct KmiriDmaFence;

// SAFETY: See `KmiriDmaFence`: there is no order to establish.
unsafe impl DmaFence for KmiriDmaFence {
    fn release<T>(self, _buf: *mut [T]) {}
    fn acquire<T>(self, _buf: *mut [T]) {}
}
