// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

//! Kernel-test configuration of the KMiri board.
//!
//! Like `nrf52840dk-test-kernel`, it starts kernel tests before the main loop:
//! by default the tests of that board that need no hardware ([`test`]), one
//! after another. The first program argument can instead name one case of
//! `kmiri-test-capsules` ([`CASES`]). The grant cases need a loaded process,
//! which is a program of KMiri-rs' `user-programs/tock/`.

#![no_std]
#![no_main]

use capsules_core::test::capsule_test::{CapsuleTestClient, CapsuleTestError};
use core::cell::Cell;
use kernel::capabilities;
use kernel::component::Component;
use kernel::platform::ContextSwitchCallback;
use kernel::platform::KernelResources;
use kernel::platform::SyscallDriverLookup;
use kernel::process::Process;
use kernel::utilities::cells::NumericCellExt;
use kernel::{create_capability, debug, static_init};
use kmiri_test_capsules as tc;

mod test;

// How should the kernel respond when a process faults.
const FAULT_RESPONSE: capsules_system::process_policies::PanicFaultPolicy =
    capsules_system::process_policies::PanicFaultPolicy {};

type ThreadId = <kmiri_board::ChipHw as kernel::platform::chip::Chip>::ThreadIdProvider;

/// What the board runs before the main loop.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Case {
    /// The kernel tests, one after another (the default).
    KernelTests,
    /// A capsule de-initializes a borrowed slice through
    /// `mut_slice_as_maybeuninit`, then reads it.
    SliceUninit,
    /// The same without the de-initializing store.
    SliceUninitControl,
    /// A capsule passes a block to `debug_gpio!`.
    DebugGpio,
    /// A capsule passes an index to `debug_gpio!`.
    DebugGpioControl,
    /// `DriverA` is reachable from its grant type's `Default`; the process
    /// calls `DriverA`, which allocates its grant.
    GrantDefault,
    /// The same without making `DriverA` reachable.
    GrantDefaultControl,
    /// The context switch callback allocates 1-byte grants; the process calls
    /// `DriverB`.
    HookAlloc1,
    /// The context switch callback allocates 64-byte grants; the process
    /// calls `DriverB`.
    HookAlloc64,
    /// The context switch callback only looks; the process calls `DriverB`.
    HookControl,
    /// The process calls `DriverB`; then the board reads the byte just below
    /// the start of its grant, which no block of the process holds.
    InjectGrantOverrun,
    /// The process calls `DriverB`; then the board terminates the process and
    /// reads the grant through the pointer it took before.
    InjectGrantAfterFree,
    /// The process calls `DriverB`; then the board reads the first byte of the
    /// grant.
    InjectGrantControl,
}

/// The cases a program argument can name.
const CASES: [(&str, Case); 13] = [
    ("kernel-tests", Case::KernelTests),
    ("slice-uninit", Case::SliceUninit),
    ("slice-uninit-control", Case::SliceUninitControl),
    ("debug-gpio", Case::DebugGpio),
    ("debug-gpio-control", Case::DebugGpioControl),
    ("grant-default", Case::GrantDefault),
    ("grant-default-control", Case::GrantDefaultControl),
    ("hook-alloc-1", Case::HookAlloc1),
    ("hook-alloc-64", Case::HookAlloc64),
    ("hook-control", Case::HookControl),
    ("inject-grant-overrun", Case::InjectGrantOverrun),
    ("inject-grant-after-free", Case::InjectGrantAfterFree),
    ("inject-grant-control", Case::InjectGrantControl),
];

struct CaseCell(Cell<Case>);
// SAFETY: the board runs on one CPU, and only the start of `miri_start` writes
// the cell.
unsafe impl Sync for CaseCell {}
static CASE: CaseCell = CaseCell(Cell::new(Case::KernelTests));

/// Starts the kernel tests one after another, as `nrf52840dk-test-kernel`
/// does.
struct TestLauncher {
    test_index: Cell<usize>,
}

impl TestLauncher {
    fn next(&'static self) {
        let index = self.test_index.get();
        self.test_index.increment();
        match index {
            0 => unsafe { test::sha256_test::run_sha256(self) },
            1 => unsafe { test::hmac_sha256_test::run_hmacsha256(self) },
            2 => unsafe { test::siphash24_test::run_siphash24(self) },
            _ => debug!("All tests finished."),
        }
    }
}

impl CapsuleTestClient for TestLauncher {
    fn done(&'static self, result: Result<(), CapsuleTestError>) {
        if result.is_ok() {
            self.next();
        } else {
            debug!("ERROR: test {} FAILED!", self.test_index.get());
            debug!("Aborting running tests");
        }
    }
}

/// What runs before the kernel switches to a process: the hook of the case and,
/// in the inject cases, the board's own access to the grant.
struct SwitchHook {
    hook: tc::Hook,
    case: Case,
    switches: Cell<usize>,
}

impl ContextSwitchCallback for SwitchHook {
    fn context_switch_hook(&self, process: &dyn Process) {
        self.hook.context_switch_hook(process);
        // The process allocated its grant between the first switch and the
        // second one.
        let switch = self.switches.get();
        self.switches.increment();
        if switch == 1
            && matches!(
                self.case,
                Case::InjectGrantOverrun | Case::InjectGrantAfterFree | Case::InjectGrantControl
            )
        {
            self.inject(process);
        }
    }
}

impl SwitchHook {
    /// The board's own access to the grant of `DriverB`.
    fn inject(&self, process: &dyn Process) {
        let num = process
            .lookup_grant_from_driver_num(tc::DRIVER_B)
            .unwrap_or_else(|_| panic!("the process has no grant of DriverB"));
        let grant = process.enter_grant(num).unwrap().as_ptr();
        // SAFETY: the grant was entered just above.
        unsafe { process.leave_grant(num) };
        // SAFETY: none for the inject cases; the control reads the first byte
        // of an allocated grant.
        let byte = unsafe {
            match self.case {
                Case::InjectGrantOverrun => grant.wrapping_sub(1).read(),
                Case::InjectGrantAfterFree => {
                    process.terminate(None);
                    grant.read()
                }
                _ => grant.read(),
            }
        };
        debug!("inject: the board read {}", byte);
    }
}

type ScreenDriver = capsules_extra::screen::screen::Screen<'static>;

struct Platform {
    base: kmiri_board::KmiriPlatform,
    screen: Option<&'static ScreenDriver>,
    driver_a: &'static tc::DriverA,
    driver_b: &'static tc::DriverB,
    hook: &'static SwitchHook,
}

impl SyscallDriverLookup for Platform {
    fn with_driver<F, R>(&self, driver_num: usize, f: F) -> R
    where
        F: FnOnce(Option<&dyn kernel::syscall::SyscallDriver>) -> R,
    {
        match driver_num {
            capsules_extra::screen::screen::DRIVER_NUM => {
                if let Some(screen_driver) = self.screen {
                    f(Some(screen_driver))
                } else {
                    f(None)
                }
            }
            tc::DRIVER_A => f(Some(self.driver_a)),
            tc::DRIVER_B => f(Some(self.driver_b)),

            _ => self.base.with_driver(driver_num, f),
        }
    }
}

impl KernelResources<kmiri_board::ChipHw> for Platform {
    type SyscallDriverLookup = Self;
    type SyscallFilter =
        <kmiri_board::KmiriPlatform as KernelResources<kmiri_board::ChipHw>>::SyscallFilter;
    type ProcessFault =
        <kmiri_board::KmiriPlatform as KernelResources<kmiri_board::ChipHw>>::ProcessFault;
    type Scheduler =
        <kmiri_board::KmiriPlatform as KernelResources<kmiri_board::ChipHw>>::Scheduler;
    type SchedulerTimer =
        <kmiri_board::KmiriPlatform as KernelResources<kmiri_board::ChipHw>>::SchedulerTimer;
    type WatchDog = <kmiri_board::KmiriPlatform as KernelResources<kmiri_board::ChipHw>>::WatchDog;
    type ContextSwitchCallback = SwitchHook;

    fn syscall_driver_lookup(&self) -> &Self::SyscallDriverLookup {
        self
    }
    fn syscall_filter(&self) -> &Self::SyscallFilter {
        self.base.syscall_filter()
    }
    fn process_fault(&self) -> &Self::ProcessFault {
        self.base.process_fault()
    }
    fn scheduler(&self) -> &Self::Scheduler {
        self.base.scheduler()
    }
    fn scheduler_timer(&self) -> &Self::SchedulerTimer {
        self.base.scheduler_timer()
    }
    fn watchdog(&self) -> &Self::WatchDog {
        self.base.watchdog()
    }
    fn context_switch_callback(&self) -> &Self::ContextSwitchCallback {
        self.hook
    }
}

extern crate kmiri_user_program;

// SAFETY: The crate `kmiri_user_program` defines it, with this signature.
unsafe extern "Rust" {
    /// Tells KMiri which functions are the applications (`boards/kmiri/user-program`).
    safe fn kmiri_user_program();
}

/// Where KMiri starts the kernel. The first program argument, if any, names the
/// case to run.
#[unsafe(no_mangle)]
fn miri_start(argc: isize, argv: *const *const u8) -> isize {
    kmiri_user_program();
    // SAFETY: These are the arguments of `miri_start`.
    unsafe { kmiri_board::take_boot_info(argc, argv) };
    if argc > 1 {
        // SAFETY: KMiri passes `argc` arguments, each a C string.
        let name = unsafe { core::ffi::CStr::from_ptr(argv.add(1).read().cast()) }.to_bytes();
        match CASES.iter().find(|(n, _)| n.as_bytes() == name) {
            Some((_, case)) => CASE.0.set(*case),
            None => panic!("unknown case"),
        }
    }

    // SAFETY: KMiri calls this function once, at the start.
    unsafe { main() }
}

/// Main function, called once at the start.
unsafe fn main() -> ! {
    let main_loop_capability = create_capability!(capabilities::MainLoopCapability);

    let (board_kernel, base_platform, chip) = kmiri_board::start();

    let screen = base_platform.virtio_gpu_screen.map(|screen| {
        components::screen::ScreenComponent::new(
            board_kernel,
            capsules_extra::screen::screen::DRIVER_NUM,
            screen,
            None,
            create_capability!(capabilities::MemoryAllocationCapability),
        )
        .finalize(components::screen_component_static!(1032))
    });

    let case = CASE.0.get();
    let memory_allocation_cap = create_capability!(capabilities::MemoryAllocationCapability);
    let driver_a = static_init!(
        tc::DriverA,
        tc::DriverA::new(board_kernel.create_grant(tc::DRIVER_A, &memory_allocation_cap))
    );
    if case == Case::GrantDefault {
        driver_a.register::<ThreadId>();
    }
    let driver_b = static_init!(
        tc::DriverB,
        tc::DriverB {
            grant: board_kernel.create_grant(tc::DRIVER_B, &memory_allocation_cap),
        }
    );
    let hook = static_init!(
        SwitchHook,
        SwitchHook {
            hook: tc::Hook {
                mode: Cell::new(match case {
                    Case::HookAlloc1 => 1,
                    Case::HookAlloc64 => 2,
                    _ => 0,
                }),
            },
            case,
            switches: Cell::new(0),
        }
    );

    let platform = Platform {
        base: base_platform,
        screen,
        driver_a,
        driver_b,
        hook,
    };

    // Start the process console:
    let _ = platform.base.process_console_start();

    // These symbols are defined in the linker script.
    extern "C" {
        /// Beginning of the ROM region containing app images.
        static _sapps: u8;
        /// End of the ROM region containing app images.
        static _eapps: u8;
        /// Beginning of the RAM region for app memory.
        static mut _sappmem: u8;
        /// End of the RAM region for app memory.
        static _eappmem: u8;
    }
    let process_mgmt_cap = create_capability!(capabilities::ProcessManagementCapability);

    kernel::process::load_processes(
        board_kernel,
        chip,
        core::slice::from_raw_parts(
            core::ptr::addr_of!(_sapps),
            core::ptr::addr_of!(_eapps) as usize - core::ptr::addr_of!(_sapps) as usize,
        ),
        core::slice::from_raw_parts_mut(
            core::ptr::addr_of_mut!(_sappmem),
            core::ptr::addr_of!(_eappmem) as usize - core::ptr::addr_of!(_sappmem) as usize,
        ),
        &FAULT_RESPONSE,
        &process_mgmt_cap,
    )
    .unwrap_or_else(|err| {
        debug!("Error loading processes!");
        debug!("{:?}", err);
    });

    match case {
        Case::KernelTests => {
            let launcher = static_init!(
                TestLauncher,
                TestLauncher {
                    test_index: Cell::new(0),
                }
            );
            launcher.next();
        }
        case @ (Case::SliceUninit | Case::SliceUninitControl) => {
            let flag = tc::slice_uninit(case == Case::SliceUninit);
            debug!("slice-uninit: the capsule read {}", flag);
        }
        case @ (Case::DebugGpio | Case::DebugGpioControl) => {
            let made = tc::debug_gpio::<ThreadId>(case == Case::DebugGpio);
            debug!("debug-gpio: the capsule made {}", made);
        }
        // The process makes these happen.
        Case::GrantDefault
        | Case::GrantDefaultControl
        | Case::HookAlloc1
        | Case::HookAlloc64
        | Case::HookControl
        | Case::InjectGrantOverrun
        | Case::InjectGrantAfterFree
        | Case::InjectGrantControl => {}
    }

    debug!("Entering main loop.");

    board_kernel.kernel_loop(
        &platform,
        chip,
        Some(&platform.base.ipc),
        &main_loop_capability,
    );
}
