// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

use core::panic::PanicInfo;

use kernel::debug;

use kmiri_chip::console::PanicConsole;

/// Panic handler.
#[cfg(not(test))]
#[panic_handler]
pub fn panic_fmt(pi: &PanicInfo) -> ! {
    debug::panic_print::<PanicConsole, _, _>((), pi, &|| (), crate::PANIC_RESOURCES.get());

    kmiri::machine::power_off(2)
}
