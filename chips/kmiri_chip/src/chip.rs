// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

//! The chip and its interrupts.

use core::fmt::Write;

use kernel::debug;
use kernel::platform::chip::{Chip, InterruptService};

use kmiri::mpu::KmiriMpu;
use kmiri::syscall::SysCall;
use kmiri::thread_id::KmiriThreadIdProvider;
use kmiri::{interrupts, machine};
use virtio::transports::mmio::VirtIOMMIODevice;

use crate::timer::Timer;
use crate::virtio_mmio::{self, FIRST_LINE, TRANSPORTS};

pub struct KmiriChip<'a, I: InterruptService + 'a> {
    userspace_kernel_boundary: SysCall<'a>,
    mpu: &'a KmiriMpu,
    timer: &'a Timer<'a>,
    interrupt_service: &'a I,
}

pub struct KmiriDefaultPeripherals {
    pub virtio_mmio: [VirtIOMMIODevice; TRANSPORTS],
}

impl KmiriDefaultPeripherals {
    pub fn new() -> Self {
        Self {
            virtio_mmio: core::array::from_fn(virtio_mmio::transport),
        }
    }
}

impl InterruptService for KmiriDefaultPeripherals {
    /// Handles the interrupt of the device's line `interrupt`.
    fn service_interrupt(&self, interrupt: u32) -> bool {
        match interrupt
            .checked_sub(FIRST_LINE)
            .and_then(|n| self.virtio_mmio.get(n as usize))
        {
            Some(transport) => {
                transport.handle_interrupt();
                true
            }
            None => false,
        }
    }
}

impl<'a, I: InterruptService + 'a> KmiriChip<'a, I> {
    pub fn new(interrupt_service: &'a I, timer: &'a Timer<'a>, mpu: &'a KmiriMpu) -> Self {
        Self {
            userspace_kernel_boundary: SysCall::new(mpu),
            mpu,
            timer,
            interrupt_service,
        }
    }

    /// Enables the devices' interrupts and then all interrupts.
    pub fn enable_interrupts(&self) {
        for n in 0..TRANSPORTS as u32 {
            interrupts::enable_line(FIRST_LINE + n);
        }
        machine::irq_enable();
    }
}

impl<'a, I: InterruptService + 'a> Chip for KmiriChip<'a, I> {
    type MPU = KmiriMpu;
    type UserspaceKernelBoundary = SysCall<'a>;
    type ThreadIdProvider = KmiriThreadIdProvider;

    fn init() {}

    fn mpu(&self) -> &Self::MPU {
        self.mpu
    }

    fn userspace_kernel_boundary(&self) -> &Self::UserspaceKernelBoundary {
        &self.userspace_kernel_boundary
    }

    fn service_pending_interrupts(&self) {
        while interrupts::any_pending() {
            if interrupts::timer_fired() {
                self.timer.handle_interrupt();
            }
            while let Some(line) = interrupts::pending_line() {
                if !self.interrupt_service.service_interrupt(line) {
                    debug!("No handler for interrupt line {}", line);
                }
                interrupts::complete_line(line);
            }
        }
    }

    fn has_pending_interrupts(&self) -> bool {
        interrupts::any_pending()
    }

    fn sleep(&self) {
        machine::wait_for_interrupt();
    }

    fn with_interrupts_disabled<F, R>(&self, f: F) -> R
    where
        F: FnOnce() -> R,
    {
        interrupts::with_disabled(f)
    }

    unsafe fn print_state(_this: Option<&Self>, writer: &mut dyn Write) {
        let _ = writer.write_fmt(format_args!(
            "\r\n---| KMiri machine |---\r\n Interrupts enabled: {}\r\n Pending: timer {}, first line {:?}\r\n",
            machine::irq_is_enabled(),
            interrupts::timer_fired(),
            interrupts::pending_line(),
        ));
    }
}
