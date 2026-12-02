// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

//! Test cases for KMiri. Like any capsule, this crate is untrusted: it has no
//! `unsafe` code and uses only the kernel's public interfaces. Each case comes
//! with a control that uses the same interface as intended.
#![forbid(unsafe_code)]
#![no_std]

use core::cell::Cell;
use core::mem::MaybeUninit;
use core::num::NonZeroU32;
use kernel::ProcessId;
use kernel::grant::{AllowRoCount, AllowRwCount, Grant, UpcallCount};
use kernel::platform::ContextSwitchCallback;
use kernel::platform::chip::ThreadIdProvider;
use kernel::process::Process;
use kernel::syscall::{CommandReturn, SyscallDriver};
use kernel::utilities::single_thread_value::SingleThreadValue;

/// Hands a borrowed `[bool]` to `mut_slice_as_maybeuninit` and reads it back.
/// With `deinit`, the capsule first stores `MaybeUninit::uninit()` through the
/// returned slice; the control does not.
pub fn slice_uninit(deinit: bool) -> bool {
    use kernel::utilities::slice_uninit::mut_slice_as_maybeuninit;
    let mut flags: [bool; 4] = [true; 4];
    {
        let uninit = mut_slice_as_maybeuninit(&mut flags);
        if deinit {
            uninit[0] = MaybeUninit::uninit();
        }
    }
    flags[0]
}

/// Sets up the debug GPIOs (with no pins) and uses `debug_gpio!`. With
/// `block`, the GPIO index argument is a block doing what only `unsafe` code
/// may do; the control passes an index.
// The transmute is the point of the case: clippy must not rewrite it.
#[allow(clippy::transmute_int_to_bool)]
pub fn debug_gpio<P: ThreadIdProvider>(block: bool) -> bool {
    kernel::debug::initialize_debug_gpio::<P>();
    kernel::debug::assign_gpios(&[]);
    let mut made = false;
    if block {
        kernel::debug_gpio!(
            {
                made = core::mem::transmute::<u8, bool>(3);
                0usize
            },
            toggle
        );
    } else {
        kernel::debug_gpio!(0, toggle);
    }
    made
}

// ---------------------------------------------------------------------------
// A driver whose grant type's `Default` looks at the driver's grants.
// ---------------------------------------------------------------------------

pub const DRIVER_A: usize = 0xA_0001;

pub struct AppA {
    /// All-zero bytes are not a valid `&str`.
    pub name: &'static str,
    pub count: usize,
}

impl Default for AppA {
    fn default() -> Self {
        if let Some(driver) = ME.get() {
            driver.apps.each(|_pid, app, _kd| {
                let name: &'static str = app.name;
                driver.seen.set(driver.seen.get() + name.len());
            });
        }
        AppA {
            name: "fresh",
            count: 0,
        }
    }
}

pub type GrantA = Grant<AppA, UpcallCount<1>, AllowRoCount<0>, AllowRwCount<0>>;

pub struct DriverA {
    pub apps: GrantA,
    pub seen: Cell<usize>,
}

static ME: SingleThreadValue<&'static DriverA> = SingleThreadValue::new();

impl DriverA {
    pub fn new(apps: GrantA) -> Self {
        DriverA {
            apps,
            seen: Cell::new(0),
        }
    }

    /// Makes the driver reachable from `AppA::default`.
    pub fn register<P: ThreadIdProvider>(&'static self) {
        let _ = ME.bind_to_thread::<P>(self);
    }
}

impl SyscallDriver for DriverA {
    fn command(&self, _n: usize, _a: usize, _b: usize, pid: ProcessId) -> CommandReturn {
        match self.apps.enter(pid, |app, _| {
            app.count += 1;
            app.name.len()
        }) {
            Ok(n) => CommandReturn::success_u32(n as u32),
            Err(e) => CommandReturn::failure(e.into()),
        }
    }

    fn allocate_grant(&self, pid: ProcessId) -> Result<(), kernel::process::Error> {
        self.apps.enter(pid, |_, _| {})
    }
}

// ---------------------------------------------------------------------------
// An ordinary driver, and a context switch callback that allocates grants.
// ---------------------------------------------------------------------------

pub const DRIVER_B: usize = 0xA_0002;

pub struct AppB {
    pub id: NonZeroU32,
}

impl Default for AppB {
    fn default() -> Self {
        AppB {
            id: NonZeroU32::new(7).unwrap(),
        }
    }
}

pub type GrantB = Grant<AppB, UpcallCount<1>, AllowRoCount<0>, AllowRwCount<0>>;

pub struct DriverB {
    pub grant: GrantB,
}

impl SyscallDriver for DriverB {
    fn command(&self, _n: usize, _a: usize, _b: usize, pid: ProcessId) -> CommandReturn {
        match self.grant.enter(pid, |data, _k| data.id.get()) {
            Ok(v) => CommandReturn::success_u32(v),
            Err(e) => CommandReturn::failure(e.into()),
        }
    }

    fn allocate_grant(&self, pid: ProcessId) -> Result<(), kernel::process::Error> {
        self.grant.enter(pid, |_, _| {})
    }
}

/// Mode 0 only looks; mode 1 allocates 1-byte grants with alignment 1; mode 2
/// allocates 64-byte grants with alignment 8.
pub struct Hook {
    pub mode: Cell<u8>,
}

impl ContextSwitchCallback for Hook {
    fn context_switch_hook(&self, process: &dyn Process) {
        for n in 0..8 {
            if process.grant_is_allocated(n) == Some(false) {
                match self.mode.get() {
                    1 => {
                        let _ = process.allocate_grant(n, 0x7700_0000 + n, 1, 1);
                    }
                    2 => {
                        let _ = process.allocate_grant(n, 0x7700_0000 + n, 64, 8);
                    }
                    _ => {}
                }
            }
        }
    }
}
