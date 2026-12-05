// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

//! Kernel-test configuration of the qemu-system-riscv64 "virt" board, for
//! KMiri.
//!
//! The board is `qemu_rv64_virt` (this `main` is its `main`) and, like
//! `nrf52840dk-test-kernel`, it starts kernel tests before the main loop: by
//! default the tests of that board that need no hardware ([`test`]), one after
//! another. Under KMiri the first program argument can instead name one case of
//! `kmiri-test-capsules` ([`CASES`]). The grant cases need a loaded process;
//! KMiri does not execute its code, and a stand-in makes the case's system
//! calls in its place (`stand_in`).

#![no_std]
#![no_main]

use capsules_core::test::capsule_test::{CapsuleTestClient, CapsuleTestError};
use core::cell::Cell;
use kernel::capabilities;
use kernel::component::Component;
use kernel::platform::KernelResources;
use kernel::platform::SyscallDriverLookup;
use kernel::utilities::cells::NumericCellExt;
use kernel::{create_capability, debug, static_init};
use kmiri_test_capsules as tc;

mod test;

// How should the kernel respond when a process faults.
const FAULT_RESPONSE: capsules_system::process_policies::PanicFaultPolicy =
    capsules_system::process_policies::PanicFaultPolicy {};

type ThreadId = <qemu_rv64_virt_lib::ChipHw as kernel::platform::chip::Chip>::ThreadIdProvider;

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
}

/// The cases a program argument can name.
#[allow(dead_code)]
const CASES: [(&str, Case); 10] = [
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
];

struct CaseCell(Cell<Case>);
// SAFETY: the board runs on one hart, and only `miri_start` writes the cell,
// before `main`.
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

type ScreenDriver = capsules_extra::screen::screen::Screen<'static>;

struct Platform {
    base: qemu_rv64_virt_lib::QemuRv64VirtPlatform,
    screen: Option<&'static ScreenDriver>,
    driver_a: &'static tc::DriverA,
    driver_b: &'static tc::DriverB,
    hook: &'static tc::Hook,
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

impl KernelResources<qemu_rv64_virt_lib::ChipHw> for Platform {
    type SyscallDriverLookup = Self;
    type SyscallFilter = <qemu_rv64_virt_lib::QemuRv64VirtPlatform as KernelResources<
        qemu_rv64_virt_lib::ChipHw,
    >>::SyscallFilter;
    type ProcessFault = <qemu_rv64_virt_lib::QemuRv64VirtPlatform as KernelResources<
        qemu_rv64_virt_lib::ChipHw,
    >>::ProcessFault;
    type Scheduler = <qemu_rv64_virt_lib::QemuRv64VirtPlatform as KernelResources<
        qemu_rv64_virt_lib::ChipHw,
    >>::Scheduler;
    type SchedulerTimer = <qemu_rv64_virt_lib::QemuRv64VirtPlatform as KernelResources<
        qemu_rv64_virt_lib::ChipHw,
    >>::SchedulerTimer;
    type WatchDog = <qemu_rv64_virt_lib::QemuRv64VirtPlatform as KernelResources<
        qemu_rv64_virt_lib::ChipHw,
    >>::WatchDog;
    type ContextSwitchCallback = tc::Hook;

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

/// Main function called after RAM initialized.
///
/// # Safety
///
/// ## `no_mangle`
///
/// We use `main` as a symbol in the arch crate's initialization routine to jump
/// here. We guarantee no other symbol has the same name.
///
/// Note: this requires a global/uniqueness guarantee.
/// See <https://github.com/tock/tock/issues/5250>.
#[unsafe(no_mangle)]
pub unsafe fn main() {
    let main_loop_capability = create_capability!(capabilities::MainLoopCapability);

    let (board_kernel, base_platform, chip) = qemu_rv64_virt_lib::start();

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
        tc::Hook,
        tc::Hook {
            mode: Cell::new(match case {
                Case::HookAlloc1 => 1,
                Case::HookAlloc64 => 2,
                _ => 0,
            }),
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
        /// The start of the kernel text (Included only for kernel PMP)
        static _stext: u8;
        /// The end of the kernel text (Included only for kernel PMP)
        static _etext: u8;
        /// The start of the kernel / app / storage flash (Included only for kernel PMP)
        static _sflash: u8;
        /// The end of the kernel / app / storage flash (Included only for kernel PMP)
        static _eflash: u8;
        /// The start of the kernel / app RAM (Included only for kernel PMP)
        static _ssram: u8;
        /// The end of the kernel / app RAM (Included only for kernel PMP)
        static _esram: u8;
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
        | Case::HookControl => {}
    }

    debug!("Entering main loop.");

    board_kernel.kernel_loop(
        &platform,
        chip,
        Some(&platform.base.ipc),
        &main_loop_capability,
    );
}

/// The process under KMiri, which does not execute process machine code: the
/// system calls of the case, one per run, then `yield-wait`.
#[cfg(miri)]
mod stand_in {
    use super::{CASE, Case};
    use core::sync::atomic::{AtomicUsize, Ordering};
    use kmiri::{ProcessContext, ProcessTrap};

    const YIELD: usize = 0;
    const COMMAND: usize = 2;

    static STEP: AtomicUsize = AtomicUsize::new(0);

    fn syscall(p: &mut ProcessContext, class: usize, args: [usize; 4]) -> ProcessTrap {
        for (n, arg) in args.into_iter().enumerate() {
            p.set_a(n, arg);
        }
        p.set_a(4, class);
        ProcessTrap::EnvCall
    }

    pub fn run(p: &mut ProcessContext) -> ProcessTrap {
        let step = STEP.fetch_add(1, Ordering::Relaxed);
        match (CASE.0.get(), step) {
            (Case::GrantDefault | Case::GrantDefaultControl, 0) => {
                syscall(p, COMMAND, [super::tc::DRIVER_A, 1, 0, 0])
            }
            (Case::HookAlloc1 | Case::HookAlloc64 | Case::HookControl, 0) => {
                syscall(p, COMMAND, [super::tc::DRIVER_B, 1, 0, 0])
            }
            _ => syscall(p, YIELD, [1, 0, 0, 0]),
        }
    }
}

/// Entry point under KMiri: the interpreter starts here, where the hardware
/// would start at `rv64i::initialize_ram_jump_to_main`. The first program
/// argument, if any, names the case to run.
#[cfg(miri)]
#[unsafe(no_mangle)]
fn miri_start(argc: isize, argv: *const *const u8) -> isize {
    unsafe {
        if argc > 1 {
            let name = core::ffi::CStr::from_ptr(argv.add(1).read().cast()).to_bytes();
            match CASES.iter().find(|(n, _)| n.as_bytes() == name) {
                Some((_, case)) => CASE.0.set(*case),
                None => panic!("unknown case"),
            }
        }
        kmiri::reset();
        kmiri::set_process_stand_in(stand_in::run);
        main();
    }
    0
}
