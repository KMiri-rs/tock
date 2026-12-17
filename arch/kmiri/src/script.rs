// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

//! A process stand-in that plays the user script of the KMiri config: the
//! steps of `[user] program` that KMiri hands out one by one through
//! `kern_miri_user_step`, as it does for the ports of other kernels.
//!
//! The script is closed-loop: a step may use what earlier system calls
//! returned in this run (`$name`, `$name.1` .. `$name.3` for `a0` .. `a3`),
//! and the registers the kernel starts the process with (`$start` ..
//! `$start.3`: the start of its flash, the start and size of its memory and
//! its initial break). A system call step gives the class (`nr`, into `a4`)
//! and up to four arguments (`a0` .. `a3`). Where the kernel resumes the
//! process in an upcall, after `yield`, the yield step's names are the
//! upcall's arguments.
//!
//! The process's memory accesses in the script (`write`, `check`, `load`)
//! are user-mode accesses: before KMiri makes one, this stand-in asks the
//! PMP, as the kernel configured it, whether user mode may make it; if not,
//! the process takes the access fault instead.
//!
//! A `run` step is the process computing in user mode for a while: the
//! machine's time moves on, and an interrupt that became pending meanwhile
//! traps out of user mode as on the hardware ([`user_mode_interrupt`]). The
//! script goes on with its next step when the kernel next runs the process.
//!
//! Several processes take the steps of several programs (`[user] program`
//! with a list of files): KMiri tells the processes apart by the start of
//! their memory, and keeps each one's place in its steps in its program
//! counter. The n-th process that the kernel starts takes the n-th program.

use crate::{ProcessContext, ProcessTrap, current_pmp, pmp, user_mode_interrupt};

unsafe extern "Rust" {
    fn kern_miri_user_script() -> bool;
    fn kern_miri_user_step(
        ctx: usize,
        pc: *mut usize,
        prev_ret: usize,
        out: *mut [usize; 7],
    ) -> usize;
}

const LOAD_ACCESS_FAULT: usize = 5;
const STORE_ACCESS_FAULT: usize = 7;

/// Uses the user script of the KMiri config, if it has one, as the process
/// stand-in. Returns whether it does.
pub fn install() -> bool {
    // SAFETY: a KMiri query without arguments.
    if !unsafe { kern_miri_user_script() } {
        return false;
    }
    crate::set_process_stand_in(stand_in);
    true
}

fn stand_in(process: &mut ProcessContext) -> ProcessTrap {
    // The kernel returns to the process in `a0` .. `a3`: the result of its
    // last system call, the arguments of an upcall, or those of its start.
    let mut ret = process.a(0);
    loop {
        let mut out = [process.a(1), process.a(2), process.a(3), 0, 0, 0, 0];
        let ctx = process.accessible_memory_start;
        // SAFETY: `pc` and `out` are valid for reads and writes.
        match unsafe { kern_miri_user_step(ctx, &raw mut *process.pc, ret, &mut out) } {
            0 => {
                let [class, a0, a1, a2, a3, ..] = out;
                for (n, value) in [a0, a1, a2, a3].into_iter().enumerate() {
                    process.set_a(n, value);
                }
                process.set_a(4, class);
                return ProcessTrap::EnvCall;
            }
            2 => {
                if let Some(mcause) = user_mode_interrupt() {
                    return ProcessTrap::Interrupt(mcause);
                }
            }
            3 => {
                let [addr, len, write, ..] = out;
                let (perm, fault) = if write != 0 {
                    (pmp::W, STORE_ACCESS_FAULT)
                } else {
                    (pmp::R, LOAD_ACCESS_FAULT)
                };
                if !current_pmp().allows_user(addr, len, perm) {
                    return ProcessTrap::Exception(fault);
                }
                ret = 1;
            }
            kind => panic!("KMiri user script: step kind {kind} is not modelled on Tock"),
        }
    }
}
