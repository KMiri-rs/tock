// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

//! Interrupts.
//!
//! Tock handles interrupts in the kernel's main loop. The interrupt entry only
//! notes what came and keeps it from coming again until the main loop has
//! handled it: it turns the timer off, and a device's line is not delivered
//! again before it is acknowledged.
//!
//! The state here is that of the one CPU that Tock runs on.

use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::machine;

/// Whether the CPU is in the interrupt entry.
static IN_ENTRY: AtomicBool = AtomicBool::new(false);
/// The timer's interrupt came and the main loop has not handled it.
static TIMER_FIRED: AtomicBool = AtomicBool::new(false);
/// The devices' lines that came and that the main loop has not handled: bit
/// `n` is line `n`.
static LINES: AtomicUsize = AtomicUsize::new(0);

/// Has KMiri deliver interrupts to this port. They are still disabled.
pub fn init() {
    machine::register_irq_entry(entry);
}

fn entry(kind: u32, line: u32) {
    IN_ENTRY.store(true, Ordering::Relaxed);
    match kind {
        machine::IRQ_TIMER => {
            machine::timer_set(machine::TIMER_OFF);
            TIMER_FIRED.store(true, Ordering::Relaxed);
        }
        machine::IRQ_LINE => {
            assert!(line < usize::BITS, "no such interrupt line");
            LINES.fetch_or(1 << line, Ordering::Relaxed);
        }
        // Nothing on this machine sends one to the kernel's only CPU.
        machine::IRQ_IPI => {}
        _ => panic!("unknown kind of interrupt"),
    }
    IN_ENTRY.store(false, Ordering::Relaxed);
}

/// Whether this runs in the interrupt entry.
pub fn in_entry() -> bool {
    IN_ENTRY.load(Ordering::Relaxed)
}

/// Runs `f` with interrupts disabled.
pub fn with_disabled<R>(f: impl FnOnce() -> R) -> R {
    let enabled = machine::irq_is_enabled();
    machine::irq_disable();
    let result = f();
    if enabled {
        machine::irq_enable();
    }
    result
}

/// Sets the timer to `deadline` (nanoseconds, or [`machine::TIMER_OFF`]). An
/// interrupt of an earlier deadline that was not handled yet is forgotten.
pub fn timer_set(deadline: u64) {
    with_disabled(|| {
        TIMER_FIRED.store(false, Ordering::Relaxed);
        machine::timer_set(deadline);
    });
}

/// Whether the timer's interrupt came and [`timer_set`] was not called since.
pub fn timer_fired() -> bool {
    TIMER_FIRED.load(Ordering::Relaxed)
}

/// Enables a device's line.
pub fn enable_line(line: u32) {
    machine::irq_line_set_masked(line, false);
}

/// The first line that came and was not completed.
pub fn pending_line() -> Option<u32> {
    match LINES.load(Ordering::Relaxed) {
        0 => None,
        lines => Some(lines.trailing_zeros()),
    }
}

/// The device's interrupt on `line` was handled.
pub fn complete_line(line: u32) {
    with_disabled(|| {
        LINES.fetch_and(!(1 << line), Ordering::Relaxed);
        machine::irq_line_ack(line);
    });
}

/// Whether an interrupt came that the main loop has to handle.
pub fn any_pending() -> bool {
    timer_fired() || pending_line().is_some()
}

/// The CPU is in a user program: takes the interrupts that are pending. Returns
/// whether there is now something for the main loop to handle.
///
/// Must be called with interrupts disabled, and returns with them disabled.
pub(crate) fn take_from_user() -> bool {
    machine::irq_enable();
    user_mode();
    machine::irq_disable();
    any_pending()
}

/// Where the CPU is in user mode with interrupts enabled. It is a function of
/// its own so that a KMiri config can name this point.
#[inline(never)]
fn user_mode() {}
