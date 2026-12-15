// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

//! Configuration of the qemu-system-riscv64 "virt" board for CI, for KMiri.
//!
//! The board is `qemu_rv64_virt-test-ci` as is: `main` below is that board's
//! `main`. What this configuration adds is the entry point under KMiri, which
//! interprets the kernel instead of running it on a RISC-V CPU, and the
//! description of the machine for KMiri (`kmiri.toml`).

#![no_std]
#![no_main]

use kernel::capabilities;
use kernel::component::Component;
use kernel::platform::KernelResources;
use kernel::platform::SyscallDriverLookup;
use kernel::{create_capability, debug, static_init};

// How should the kernel respond when a process faults.
const FAULT_RESPONSE: capsules_system::process_policies::PanicFaultPolicy =
    capsules_system::process_policies::PanicFaultPolicy {};

type ScreenDriver = capsules_extra::screen::screen::Screen<'static>;
type ScreenAdapter = capsules_extra::screen::screen_adapters::ScreenARGB8888ToMono8BitPage<
    'static,
    qemu_rv64_virt_lib::ScreenHw,
>;
type ScreenSplitUser = components::screen::ScreenSplitUserComponentType<ScreenAdapter>;
type ScreenOnLed = components::screen_on::ScreenOnLedComponentType<ScreenSplitUser, 4, 128, 64>;
type ScreenOnLedSingle =
    capsules_extra::screen::screen_on_led::ScreenOnLedSingle<'static, ScreenOnLed>;

type LedDriver = capsules_core::led::LedDriver<'static, ScreenOnLedSingle, 4>;

type ButtonDriver = capsules_extra::button_keyboard::ButtonKeyboard<'static>;

type SyscallReturnTestDriver = components::syscall_return_test::SyscallReturnTestComponentType;

struct Platform {
    base: qemu_rv64_virt_lib::QemuRv64VirtPlatform,
    screen: Option<&'static ScreenDriver>,
    led: Option<&'static LedDriver>,
    buttons: Option<&'static ButtonDriver>,
    syscall_return_test: &'static SyscallReturnTestDriver,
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
            capsules_core::led::DRIVER_NUM => {
                if let Some(led_driver) = self.led {
                    f(Some(led_driver))
                } else {
                    f(None)
                }
            }
            capsules_core::button::DRIVER_NUM => {
                if let Some(button_driver) = self.buttons {
                    f(Some(button_driver))
                } else {
                    f(None)
                }
            }
            capsules_extra::syscall_return_test::DRIVER_NUM => f(Some(self.syscall_return_test)),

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
    type ContextSwitchCallback = <qemu_rv64_virt_lib::QemuRv64VirtPlatform as KernelResources<
        qemu_rv64_virt_lib::ChipHw,
    >>::ContextSwitchCallback;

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
        self.base.context_switch_callback()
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

    //--------------------------------------------------------------------------
    // SCREEN
    //--------------------------------------------------------------------------

    let (screen, led) = base_platform
        .virtio_gpu_screen
        .map_or((None, None), |screen| {
            let screen_split = components::screen::ScreenSplitMuxComponent::new(screen).finalize(
                components::screen_split_mux_component_static!(ScreenAdapter),
            );

            let screen_split_userspace =
                components::screen::ScreenSplitUserComponent::new(screen_split, 0, 0, 128, 64)
                    .finalize(components::screen_split_user_component_static!(
                        ScreenAdapter
                    ));

            let screen_split_kernel =
                components::screen::ScreenSplitUserComponent::new(screen_split, 0, 64, 128, 64)
                    .finalize(components::screen_split_user_component_static!(
                        ScreenAdapter
                    ));

            let screen = components::screen::ScreenComponent::new(
                board_kernel,
                capsules_extra::screen::screen::DRIVER_NUM,
                screen_split_userspace,
                None,
                create_capability!(capabilities::MemoryAllocationCapability),
            )
            .finalize(components::screen_component_static!(1032));

            let screen_on_leds =
                components::screen_on::ScreenOnLedComponent::new(screen_split_kernel).finalize(
                    components::screen_on_led_component_static!(ScreenSplitUser, 4, 128, 64),
                );

            let led =
                components::led::LedsComponent::new().finalize(components::led_component_static!(
                    ScreenOnLedSingle,
                    capsules_extra::screen::screen_on_led::ScreenOnLedSingle::new(
                        screen_on_leds,
                        0
                    ),
                    capsules_extra::screen::screen_on_led::ScreenOnLedSingle::new(
                        screen_on_leds,
                        1
                    ),
                    capsules_extra::screen::screen_on_led::ScreenOnLedSingle::new(
                        screen_on_leds,
                        2
                    ),
                    capsules_extra::screen::screen_on_led::ScreenOnLedSingle::new(
                        screen_on_leds,
                        3
                    ),
                ));

            (Some(screen), Some(led))
        });

    //--------------------------------------------------------------------------
    // SIMULATED BUTTONS USING KEYBOARD
    //--------------------------------------------------------------------------

    let buttons = base_platform.virtio_input_keyboard.map(|keyboard| {
        let key_mappings = static_init!(
            [u16; 4],
            [
                103, // UP
                14,  // BACKSPACE
                108, // DOWN
                28,  // ENTER
            ]
        );

        components::button_keyboard::KeyboardButtonComponent::new(
            board_kernel,
            capsules_extra::button_keyboard::DRIVER_NUM,
            keyboard,
            key_mappings,
            create_capability!(capabilities::MemoryAllocationCapability),
        )
        .finalize(components::keyboard_button_component_static!())
    });

    //--------------------------------------------------------------------------
    // SYSCALL RETURN TEST CAPSULE
    //--------------------------------------------------------------------------

    let syscall_return_test = components::syscall_return_test::SyscallReturnTestComponent::new(
        board_kernel,
        capsules_extra::syscall_return_test::DRIVER_NUM,
        create_capability!(capabilities::MemoryAllocationCapability),
    )
    .finalize(components::syscall_return_test_component_static!());

    //--------------------------------------------------------------------------
    // PLATFORM
    //--------------------------------------------------------------------------

    let platform = Platform {
        base: base_platform,
        screen,
        led,
        buttons,
        syscall_return_test,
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

    debug!("Entering main loop.");

    board_kernel.kernel_loop(
        &platform,
        chip,
        Some(&platform.base.ipc),
        &main_loop_capability,
    );
}

/// A process under KMiri, which does not execute process machine code: it
/// waits for upcalls (`yield-wait`).
#[cfg(miri)]
fn process_stand_in(process: &mut kmiri::ProcessContext) -> kmiri::ProcessTrap {
    process.set_a(0, 1); // yield-wait
    process.set_a(4, 0); // system call class: yield
    kmiri::ProcessTrap::EnvCall
}

/// The `Replay` region of `kmiri.toml`.
#[cfg(miri)]
const REPLAY_BASE: usize = 0x8400_0000;
#[cfg(miri)]
const REPLAY_SIZE: usize = 0x40_0000;

/// Entry point under KMiri: the interpreter starts here, where the hardware
/// would start at `rv64i::initialize_ram_jump_to_main`.
#[cfg(miri)]
#[unsafe(no_mangle)]
fn miri_start(_argc: isize, _argv: *const *const u8) -> isize {
    unsafe {
        kmiri::reset();
        // QEMU's command line (the board's Makefile) gives the hart Smepmp.
        kmiri::enable_smepmp();
        kmiri::set_process_stand_in(process_stand_in);
        // The user script of `kmiri.toml` (`[[user.step]]`), or a recording
        // of the process on the hardware, if `kmiri.toml` loads one into the
        // `Replay` region, replaces the stand-in above.
        let script = kmiri::script::install();
        let replay = kmiri::replay::install(REPLAY_BASE as *const u8, REPLAY_SIZE);
        assert!(!(script && replay), "KMiri: both a user script and a recording");
        main();
    }
    0
}
