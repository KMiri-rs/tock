// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

//! Where the VirtIO MMIO transports are. A board's KMiri config puts a device,
//! or an empty transport, at each of these addresses.

use kernel::utilities::StaticRef;
use virtio::transports::mmio::{VirtIOMMIODevice, VirtIOMMIODeviceRegisters};

/// The number of transports.
pub const TRANSPORTS: usize = 8;
/// The interrupt line of transport 0. The others have the following ones.
pub const FIRST_LINE: u32 = 1;

const FIRST_BASE: usize = 0x1000_1000;
const STRIDE: usize = 0x1000;

/// Transport `n`.
pub(crate) fn transport(n: usize) -> VirtIOMMIODevice {
    let base = (FIRST_BASE + n * STRIDE) as *const VirtIOMMIODeviceRegisters;
    // SAFETY: The machine has the registers of a transport at this address, for
    // as long as the kernel runs.
    VirtIOMMIODevice::new(unsafe { StaticRef::new(base) })
}
