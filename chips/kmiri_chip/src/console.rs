// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

//! The machine's console, for the output of a panic. The kernel's console is
//! a VirtIO device, which needs the main loop.

use core::fmt;
use core::panic::PanicInfo;

use kernel::platform::chip::PanicWriter;
use kernel::utilities::io_write::IoWrite;

/// Writes to the machine's console, without interrupts.
pub struct PanicConsole;

impl IoWrite for PanicConsole {
    fn write(&mut self, buf: &[u8]) -> usize {
        kmiri::machine::console_write(buf);
        buf.len()
    }
}

impl fmt::Write for PanicConsole {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.write(s.as_bytes());
        Ok(())
    }
}

impl PanicWriter for PanicConsole {
    type Config = ();

    fn create_panic_writer(_config: (), _panic: &PanicInfo) -> impl IoWrite + fmt::Write {
        PanicConsole
    }
}
