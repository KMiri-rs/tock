// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

//! Memory protection: a table of the memory that a process may access.
//!
//! KMiri asks before each access of a user program (see
//! [`UserEvent::Access`](crate::machine::UserEvent::Access)), and
//! [`KmiriMpu::allows`] answers. The kernel's own accesses are not checked
//! against the table.
//!
//! The regions are placed as on the chips whose regions start and end at any
//! multiple of 4 bytes, so that a process's memory lies where it does there.

use core::cell::Cell;
use core::fmt;

use kernel::platform::mpu::{MPU, Permissions, Region};

/// What the addresses of a region are multiples of.
const GRANULARITY: usize = 4;
/// How many regions a process can have.
const REGIONS: usize = 8;

/// Memory from `start` up to `end` and what a process may do with it.
#[derive(Clone, Copy)]
struct MpuRegion {
    start: usize,
    end: usize,
    permissions: Permissions,
}

impl MpuRegion {
    /// Whether `size` bytes at `start` share a byte with this region, which has
    /// none if the process's break is at the start of its memory.
    fn overlaps(&self, start: usize, size: usize) -> bool {
        self.start.max(start) < self.end.min(start + size)
    }

    fn allows(&self, write: bool) -> bool {
        match self.permissions {
            Permissions::ReadWriteExecute | Permissions::ReadWriteOnly => true,
            Permissions::ReadExecuteOnly | Permissions::ReadOnly => !write,
            Permissions::ExecuteOnly => false,
        }
    }
}

/// The regions of a process.
#[derive(Clone, Copy, Default)]
pub struct KmiriMpuConfig {
    regions: [Option<MpuRegion>; REGIONS],
    /// Which of `regions` is the process's RAM.
    app_memory: Option<usize>,
}

impl KmiriMpuConfig {
    /// The first region that is not used.
    fn free(&self) -> Option<usize> {
        self.regions.iter().position(|region| region.is_none())
    }

    /// Whether a region overlaps `size` bytes at `start`.
    fn used(&self, start: usize, size: usize) -> bool {
        self.regions
            .iter()
            .flatten()
            .any(|region| region.overlaps(start, size))
    }
}

impl fmt::Display for KmiriMpuConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "\r\n Memory protection:\r\n")?;
        for (i, region) in self.regions.iter().enumerate() {
            if let Some(region) = region {
                write!(
                    f,
                    "  region {}: [{:#010X}:{:#010X}) {:?}\r\n",
                    i, region.start, region.end, region.permissions
                )?;
            }
        }
        Ok(())
    }
}

/// The memory protection of the machine.
pub struct KmiriMpu {
    /// The regions of the process that runs next.
    active: Cell<KmiriMpuConfig>,
}

impl KmiriMpu {
    pub fn new() -> Self {
        KmiriMpu {
            active: Cell::new(KmiriMpuConfig::default()),
        }
    }

    /// Whether the process may read or write `len` bytes at `addr`. The first
    /// region that the access touches decides, and must hold all of it.
    pub fn allows(&self, addr: usize, len: usize, write: bool) -> bool {
        self.active
            .get()
            .regions
            .iter()
            .flatten()
            .find(|region| region.overlaps(addr, len))
            .is_some_and(|region| {
                region.start <= addr && addr + len <= region.end && region.allows(write)
            })
    }
}

// SAFETY: A process accesses memory only where `allows` says so, by the regions
// that `configure_mpu` was last given.
unsafe impl MPU for KmiriMpu {
    type MpuConfig = KmiriMpuConfig;

    // The regions are for processes only: there is nothing to switch when the
    // kernel runs.
    fn enable_app_mpu(&self) {}
    unsafe fn disable_app_mpu(&self) {}

    fn number_total_regions(&self) -> usize {
        REGIONS
    }

    fn new_config(&self) -> Option<Self::MpuConfig> {
        Some(KmiriMpuConfig::default())
    }

    fn reset_config(&self, config: &mut Self::MpuConfig) {
        *config = KmiriMpuConfig::default();
    }

    fn allocate_region(
        &self,
        unallocated_memory_start: *const u8,
        unallocated_memory_size: usize,
        min_region_size: usize,
        permissions: Permissions,
        config: &mut Self::MpuConfig,
    ) -> Option<Region> {
        let free = config.free()?;
        let start = unallocated_memory_start
            .addr()
            .next_multiple_of(GRANULARITY);
        let size = min_region_size
            .next_multiple_of(GRANULARITY)
            .max(GRANULARITY);

        // A region that the process cannot write may end up to 3 bytes past
        // the memory: existing applications have a flash of such a size
        // (https://github.com/tock/tock/issues/3544).
        let past_end = match permissions {
            Permissions::ReadWriteExecute | Permissions::ReadWriteOnly => 0,
            Permissions::ReadExecuteOnly | Permissions::ReadOnly | Permissions::ExecuteOnly => {
                GRANULARITY - 1
            }
        };
        if start + size > unallocated_memory_start.addr() + unallocated_memory_size + past_end
            || config.used(start, size)
        {
            return None;
        }

        config.regions[free] = Some(MpuRegion {
            start,
            end: start + size,
            permissions,
        });
        Some(Region::new(unallocated_memory_start.with_addr(start), size))
    }

    fn remove_memory_region(&self, region: Region, config: &mut Self::MpuConfig) -> Result<(), ()> {
        let start = region.start_address().addr();
        let end = start + region.size();
        *config
            .regions
            .iter_mut()
            .find(|r| r.is_some_and(|r| r.start == start && r.end == end))
            .ok_or(())? = None;
        Ok(())
    }

    fn allocate_app_memory_region(
        &self,
        unallocated_memory_start: *const u8,
        unallocated_memory_size: usize,
        min_memory_size: usize,
        initial_app_memory_size: usize,
        initial_kernel_memory_size: usize,
        permissions: Permissions,
        config: &mut Self::MpuConfig,
    ) -> Option<(*const u8, usize)> {
        if config.app_memory.is_some() {
            return None;
        }
        let free = config.free()?;
        let start = unallocated_memory_start
            .addr()
            .next_multiple_of(GRANULARITY);
        let app_size = initial_app_memory_size
            .next_multiple_of(GRANULARITY)
            .max(GRANULARITY);

        // The region covers what the process may access; the block has room
        // for the kernel's part, too.
        let block_size = min_memory_size.max(app_size + initial_kernel_memory_size);
        if start + block_size > unallocated_memory_start.addr() + unallocated_memory_size
            || config.used(start, block_size)
        {
            return None;
        }

        config.regions[free] = Some(MpuRegion {
            start,
            end: start + app_size,
            permissions,
        });
        config.app_memory = Some(free);
        Some((unallocated_memory_start.with_addr(start), block_size))
    }

    fn update_app_memory_region(
        &self,
        app_memory_break: *const u8,
        kernel_memory_break: *const u8,
        permissions: Permissions,
        config: &mut Self::MpuConfig,
    ) -> Result<(), ()> {
        let region = config.regions[config.app_memory.ok_or(())?]
            .as_mut()
            .ok_or(())?;
        let end = app_memory_break.addr().next_multiple_of(GRANULARITY);
        if end > kernel_memory_break.addr() {
            return Err(());
        }
        region.end = end;
        region.permissions = permissions;
        Ok(())
    }

    unsafe fn configure_mpu(&self, config: &Self::MpuConfig) {
        self.active.set(*config);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAM: *const u8 = core::ptr::without_provenance(0x8030_0001);

    #[test]
    fn app_memory_grows_up_to_the_kernels_part() {
        let mpu = KmiriMpu::new();
        let mut config = mpu.new_config().unwrap();
        let rw = Permissions::ReadWriteOnly;
        let (start, size) = mpu
            .allocate_app_memory_region(RAM, 0x1000, 0x800, 0, 0x100, rw, &mut config)
            .unwrap();
        assert_eq!((start.addr(), size), (0x8030_0004, 0x800));

        // Nothing is protected by a configuration before `configure_mpu`.
        assert!(!mpu.allows(0x8030_0004, 4, false));
        unsafe { mpu.configure_mpu(&config) };
        assert!(mpu.allows(0x8030_0004, 4, true));
        assert!(!mpu.allows(0x8030_0004, 5, true));

        let kernel_break = start.wrapping_add(0x700);
        let grow = |to: usize, config: &mut KmiriMpuConfig| {
            mpu.update_app_memory_region(start.wrapping_add(to), kernel_break, rw, config)
        };
        assert_eq!(grow(0x701, &mut config), Err(()));
        assert_eq!(grow(0x6fd, &mut config), Ok(()));
        unsafe { mpu.configure_mpu(&config) };
        assert!(mpu.allows(0x8030_0004, 0x700, true));
        assert!(!mpu.allows(0x8030_0004, 0x701, true));
    }

    #[test]
    fn regions_do_not_overlap() {
        let mpu = KmiriMpu::new();
        let mut config = mpu.new_config().unwrap();
        let flash: *const u8 = core::ptr::without_provenance(0x8010_0000);
        let rx = Permissions::ReadExecuteOnly;
        // The flash of an application may end inside the last granule.
        let region = mpu
            .allocate_region(flash, 0x101, 0x101, rx, &mut config)
            .unwrap();
        assert_eq!(region.size(), 0x104);
        assert!(
            mpu.allocate_region(flash, 0x100, 4, rx, &mut config)
                .is_none()
        );
        // Memory that the process may write must not.
        let rw = Permissions::ReadWriteOnly;
        let next = flash.wrapping_add(0x104);
        assert!(
            mpu.allocate_region(next, 0x101, 0x101, rw, &mut config)
                .is_none()
        );

        unsafe { mpu.configure_mpu(&config) };
        assert!(mpu.allows(flash.addr(), 0x104, false));
        assert!(!mpu.allows(flash.addr(), 4, true));

        assert_eq!(mpu.remove_memory_region(region, &mut config), Ok(()));
        assert_eq!(mpu.remove_memory_region(region, &mut config), Err(()));
    }
}
