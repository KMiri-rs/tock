// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

//! The boundary between the kernel and processes.
//!
//! KMiri does not execute the machine code of a process. Where the kernel
//! switches to one, KMiri hands out what the process does next, step by step,
//! from the steps in its config: a system call, or an access to the process's
//! memory ([`UserEvent`]). What the kernel sets is where the process goes on
//! ([`UserPosition`]), with the results of a system call or the arguments of an
//! upcall.

use core::fmt::Write;

use kernel::ErrorCode;
use kernel::process::FunctionCall;
use kernel::syscall::{ContextSwitchReason, Syscall, SyscallReturn, UserspaceKernelBoundary};
use kernel::utilities::arch_helpers;
use kernel::utilities::helpers::usize_as_native_mut;

use crate::interrupts;
use crate::machine::{self, UserEvent, UserPosition};
use crate::mpu::KmiriMpu;

#[cfg(target_pointer_width = "64")]
use arch_helpers::{
    encode_syscall_return_trd64bit as encode_syscall_return,
    encode_upcall_trd64bit as encode_upcall,
    syscall_from_register_arguments_trd64bit as syscall_from_register_arguments,
};
#[cfg(target_pointer_width = "32")]
use arch_helpers::{
    encode_syscall_return_trd104 as encode_syscall_return, encode_upcall_trd104 as encode_upcall,
    syscall_from_register_arguments_trd104 as syscall_from_register_arguments,
};

/// An access that memory protection did not allow.
#[derive(Clone, Copy)]
struct Fault {
    addr: usize,
    write: bool,
}

/// What the kernel keeps of a process that does not run.
#[derive(Default)]
pub struct KmiriStoredState {
    position: UserPosition,
    /// The class and the arguments of the last system call, to print.
    last_syscall: (usize, [usize; 6]),
    fault: Option<Fault>,
}

/// The [`UserspaceKernelBoundary`] for KMiri.
pub struct SysCall<'a> {
    mpu: &'a KmiriMpu,
}

impl<'a> SysCall<'a> {
    pub const fn new(mpu: &'a KmiriMpu) -> Self {
        SysCall { mpu }
    }

    /// Runs the process until the kernel has to do something.
    fn run(&self, ctx: usize, state: &mut KmiriStoredState) -> ContextSwitchReason {
        let mut access_allowed = false;
        loop {
            let event = machine::user_step(ctx, &mut state.position, access_allowed);
            access_allowed = false;
            match event {
                UserEvent::SystemCall { nr, args } => {
                    state.last_syscall = (nr, args);
                    return match syscall(nr, args) {
                        Some(syscall) => ContextSwitchReason::SyscallFired { syscall },
                        None => ContextSwitchReason::Fault,
                    };
                }
                UserEvent::Access { addr, len, write } => {
                    if !self.mpu.allows(addr, len, write) {
                        state.fault = Some(Fault { addr, write });
                        return ContextSwitchReason::Fault;
                    }
                    access_allowed = true;
                }
                UserEvent::Interrupt => {
                    if interrupts::take_from_user() {
                        return ContextSwitchReason::Interrupted;
                    }
                }
            }
        }
    }
}

/// The system call of class `nr` with the arguments `args`.
fn syscall(nr: usize, args: [usize; 6]) -> Option<Syscall> {
    let [r0, r1, r2, r3, ..] = args;
    syscall_from_register_arguments(nr as u8, r0, r1.into(), r2.into(), r3.into())
}

impl UserspaceKernelBoundary for SysCall<'_> {
    type StoredState = KmiriStoredState;

    fn initial_process_app_brk_size(&self) -> usize {
        // Nothing passes between the kernel and a process in memory.
        0
    }

    unsafe fn initialize_process(
        &self,
        accessible_memory_start: *const u8,
        _app_brk: *const u8,
        state: &mut Self::StoredState,
    ) -> Result<(), ()> {
        *state = KmiriStoredState::default();
        state.position.sp = accessible_memory_start.addr();
        Ok(())
    }

    unsafe fn set_syscall_return_value(
        &self,
        _accessible_memory_start: *const u8,
        _app_brk: *const u8,
        state: &mut Self::StoredState,
        return_value: SyscallReturn,
    ) -> Result<(), ()> {
        let [r0, r1, r2, r3] = state.position.values.each_mut().map(usize_as_native_mut);
        encode_syscall_return(&return_value.into(), r0, r1, r2, r3);
        Ok(())
    }

    unsafe fn set_process_function(
        &self,
        _accessible_memory_start: *const u8,
        _app_brk: *const u8,
        state: &mut Self::StoredState,
        upcall: FunctionCall,
    ) -> Result<(), ()> {
        let [r0, r1, r2, r3] = state.position.values.each_mut().map(usize_as_native_mut);
        encode_upcall(&upcall, r0, r1, r2, r3);
        state.position.pc = upcall.pc.addr();
        Ok(())
    }

    unsafe fn switch_to_process(
        &self,
        accessible_memory_start: *const u8,
        _app_brk: *const u8,
        state: &mut Self::StoredState,
    ) -> (ContextSwitchReason, Option<*const u8>) {
        // The start of its memory tells a process apart from the others.
        let ctx = accessible_memory_start.addr();
        let reason = interrupts::with_disabled(|| self.run(ctx, state));
        (reason, Some(core::ptr::without_provenance(state.position.sp)))
    }

    unsafe fn print_context(
        &self,
        _accessible_memory_start: *const u8,
        _app_brk: *const u8,
        state: &Self::StoredState,
        writer: &mut dyn Write,
    ) {
        let position = &state.position;
        let (nr, args) = state.last_syscall;
        let _ = writer.write_fmt(format_args!(
            "\r\n PC : {:#010X}   SP : {:#010X}\
             \r\n Last system call: class {} {:#X?}\
             \r\n Results: {:#X?}\r\n",
            position.pc, position.sp, nr, args, position.values
        ));
        if let Some(Fault { addr, write }) = state.fault {
            let _ = writer.write_fmt(format_args!(
                " Fault: may not {} {:#010X}\r\n",
                if write { "write" } else { "read" },
                addr
            ));
        }
    }

    fn store_context(
        &self,
        _state: &Self::StoredState,
        _out: &mut [u8],
    ) -> Result<usize, ErrorCode> {
        // A process that is stored could not go on in another run of KMiri.
        Err(ErrorCode::NOSUPPORT)
    }
}
