// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

//! The functions of the KMiri interpreter that this port calls.
//!
//! Without Miri nothing provides them, and they are `unimplemented!()`: the
//! crates of this port then only build.

macro_rules! primitives {
    ($(fn $name:ident($($arg:ident: $ty:ty),*) $(-> $ret:ty)?;)*) => {
        #[cfg(miri)]
        pub(crate) mod primitive {
            use super::*;
            unsafe extern "Rust" {
                $(pub fn $name($($arg: $ty),*) $(-> $ret)?;)*
            }
        }
        #[cfg(not(miri))]
        pub(crate) mod primitive {
            use super::*;
            $(pub unsafe fn $name($(_: $ty),*) $(-> $ret)? {
                unimplemented!()
            })*
        }
    };
}

primitives! {
    fn kern_miri_current_cpu() -> usize;
    fn kern_miri_irq_is_enabled() -> bool;
    fn kern_miri_irq_enable();
    fn kern_miri_irq_disable();
    fn kern_miri_register_irq_entry(entry: fn(u32, u32));
    fn kern_miri_wait_for_interrupt(enable_irq: bool);
    fn kern_miri_irq_line_set_masked(line: u32, masked: bool);
    fn kern_miri_irq_line_ack(line: u32);
    fn kern_miri_time_now() -> u64;
    fn kern_miri_timer_set(deadline: u64);
    fn kern_miri_power_off(code: u32) -> !;
    fn kern_miri_user_step(ctx: usize, pos: *mut UserPosition, why: *mut UserEntry);
    fn kern_miri_object_born(ptr: *mut u8, size: usize, align: usize) -> *mut u8;
    fn kern_miri_object_died(ptr: *mut u8, size: usize, align: usize) -> *mut u8;
    fn kern_miri_dma_map(daddr: usize, ptr: *mut u8, len: usize, dir: usize);
    fn kern_miri_dma_unmap(daddr: usize, len: usize);
}

/// The CPU that runs this.
pub fn current_cpu() -> usize {
    // SAFETY: Has no preconditions.
    unsafe { primitive::kern_miri_current_cpu() }
}

/// Whether interrupts are delivered to this CPU.
pub fn irq_is_enabled() -> bool {
    // SAFETY: Has no preconditions.
    unsafe { primitive::kern_miri_irq_is_enabled() }
}

/// Lets interrupts be delivered to this CPU, those that are pending included.
pub fn irq_enable() {
    // SAFETY: Has no preconditions.
    unsafe { primitive::kern_miri_irq_enable() }
}

/// Stops interrupts from being delivered to this CPU. They stay pending.
pub fn irq_disable() {
    // SAFETY: Has no preconditions.
    unsafe { primitive::kern_miri_irq_disable() }
}

/// The kinds of interrupts, which the interrupt entry is told.
pub const IRQ_TIMER: u32 = 0;
/// Another CPU's interrupt.
pub const IRQ_IPI: u32 = 1;
/// A device's line, which the second argument of the entry names.
pub const IRQ_LINE: u32 = 2;

/// Sets the function that KMiri calls when it delivers an interrupt: on the
/// interrupted context, with interrupts disabled until it returns.
pub fn register_irq_entry(entry: fn(u32, u32)) {
    // SAFETY: `entry` is a function of the kernel that lives forever.
    unsafe { primitive::kern_miri_register_irq_entry(entry) }
}

/// Waits until an interrupt is pending. Leaves interrupts as they are, so that
/// one that is disabled is delivered when they are next enabled.
pub fn wait_for_interrupt() {
    // SAFETY: Has no preconditions.
    unsafe { primitive::kern_miri_wait_for_interrupt(false) }
}

/// Masks or unmasks a device's interrupt line. All are masked at first.
pub fn irq_line_set_masked(line: u32, masked: bool) {
    // SAFETY: Has no preconditions.
    unsafe { primitive::kern_miri_irq_line_set_masked(line, masked) }
}

/// Says that the interrupt of `line` was handled: until then the line is not
/// delivered again.
pub fn irq_line_ack(line: u32) {
    // SAFETY: Has no preconditions.
    unsafe { primitive::kern_miri_irq_line_ack(line) }
}

/// The nanoseconds since the machine started.
pub fn time_now() -> u64 {
    // SAFETY: Has no preconditions.
    unsafe { primitive::kern_miri_time_now() }
}

/// The deadline of a timer that is off.
pub const TIMER_OFF: u64 = u64::MAX;

/// Sets this CPU's timer: its interrupt is pending as long as [`time_now`] is
/// at or after `deadline`.
pub fn timer_set(deadline: u64) {
    // SAFETY: Has no preconditions.
    unsafe { primitive::kern_miri_timer_set(deadline) }
}

/// The transmit register of the console, a UART that is always ready.
static CONSOLE: core::sync::atomic::AtomicPtr<u8> =
    core::sync::atomic::AtomicPtr::new(core::ptr::null_mut());

/// Takes what this layer needs from the boot information that KMiri passes to `miri_start`.
///
/// # Safety
///
/// The arguments are those of `miri_start`.
pub unsafe fn start(argc: isize, argv: *const *const u8) {
    // SAFETY: The pointer to the boot information follows the null pointer at the end of the
    // arguments. Its word 0 is its version, its word 12 the pointer to the register.
    unsafe {
        let info = (*argv.offset(argc + 1)).cast::<usize>();
        assert_eq!(*info, 1);
        CONSOLE.store(
            *info.add(12).cast::<*mut u8>(),
            core::sync::atomic::Ordering::Relaxed,
        );
    }
}

/// Writes to the machine's console.
pub fn console_write(bytes: &[u8]) {
    let register = CONSOLE.load(core::sync::atomic::Ordering::Relaxed);
    for &byte in bytes {
        // SAFETY: It is the transmit register.
        unsafe { register.write_volatile(byte) };
    }
}

/// Ends the run. `code`, up to 255, is the exit status of KMiri, which itself
/// uses 1 and 101.
pub fn power_off(code: u32) -> ! {
    // SAFETY: Has no preconditions.
    unsafe { primitive::kern_miri_power_off(code) }
}

/// Where a user program goes on. The kernel sets it, and [`user_step`] moves it on.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct UserPosition {
    pub pc: usize,
    pub sp: usize,
    pub tls: usize,
    /// What the kernel hands to the program: the results of a system call, or
    /// the arguments of an upcall.
    pub values: [usize; 4],
}

/// Why a user program stopped, as KMiri tells it: the kind, and what the kind
/// tells.
#[repr(C)]
pub(crate) struct UserEntry {
    kind: usize,
    words: [usize; 7],
}

/// Why a user program stopped.
#[derive(Clone, Copy, Debug)]
pub enum UserEvent {
    /// It made the system call of class `nr` with the arguments `args`.
    SystemCall { nr: usize, args: [usize; 6] },
    /// An interrupt, as the interrupt entry gets one of the kernel.
    Interrupt { kind: u32, line: u32 },
    /// It is about to access `len` bytes of memory at `addr`. If the machine's
    /// memory protection allows that, the next [`user_step`] says so and the
    /// access is made.
    Access {
        addr: usize,
        len: usize,
        write: bool,
    },
}

/// Runs a user program up to its next event. `ctx` tells the programs apart,
/// and `access_allowed` answers an [`UserEvent::Access`] of the last call.
pub fn user_step(ctx: usize, position: &mut UserPosition, access_allowed: bool) -> UserEvent {
    // Of the last entry KMiri reads the answer to an access only: this kernel
    // makes no program repeat a system call.
    let mut why = UserEntry {
        kind: 3,
        words: [0, 0, 0, usize::from(access_allowed), 0, 0, 0],
    };
    // SAFETY: Both are valid for reads and writes.
    unsafe { primitive::kern_miri_user_step(ctx, position, &mut why) };
    let words = why.words;
    match why.kind {
        0 => {
            let [nr, args @ ..] = words;
            UserEvent::SystemCall { nr, args }
        }
        2 => UserEvent::Interrupt {
            kind: words[0] as u32,
            line: words[1] as u32,
        },
        3 => UserEvent::Access {
            addr: words[0],
            len: words[1],
            write: words[2] != 0,
        },
        // A page fault (1) needs a page table, which this machine has not.
        kind => panic!("KMiri: unexpected event {kind} of a user program"),
    }
}
