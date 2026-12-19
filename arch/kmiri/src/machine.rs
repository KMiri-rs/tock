// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

//! See the crate documentation.

use crate::pmp::{self, Pmp};
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

// CSR numbers (RISC-V privileged specification).
const MSTATUS: usize = 0x300;
const MIE: usize = 0x304;
const MTVEC: usize = 0x305;
const MSCRATCH: usize = 0x340;
const MCAUSE: usize = 0x342;
const MIP: usize = 0x344;

unsafe extern "Rust" {
    fn kern_miri_irq_is_enabled() -> bool;
    fn kern_miri_irq_enable();
    fn kern_miri_irq_disable();
    fn kern_miri_irq_source_set_enabled(vector: u8, enabled: bool);
    fn kern_miri_irq_source_is_pending(vector: u8) -> bool;
    fn kern_miri_register_irq_entry(entry: extern "Rust" fn(u8));
    fn kern_miri_wait_for_interrupt(enable_irq: bool);
    fn kern_miri_current_cpu() -> usize;
}

unsafe extern "C" {
    fn kern_miri_semihosting(op: usize, param: *const usize) -> usize;
}

unsafe extern "C" {
    /// The chip's handler for traps taken in kernel mode, which the trap entry
    /// assembly calls.
    fn start_trap_rust_from_kernel();

    /// The chip's per-hart "in a trap handler" flags. The chips that KMiri
    /// runs have one hart.
    static mut _trap_handler_active: [usize; 1];
}

const MSTATUS_MIE: usize = 1 << 3;
const MSTATUS_MPIE: usize = 1 << 7;
const MSTATUS_MPP_MACHINE: usize = 0b11 << 11;
const MCAUSE_INTERRUPT: usize = 1 << (usize::BITS - 1);
/// The `mcause` codes of the machine software, timer and external interrupts,
/// which are also their bit positions in `mie` and `mip` and their KMiri
/// interrupt vectors.
const INTERRUPTS: [u8; 3] = [3, 7, 11];

static CSRS: [AtomicUsize; 4096] = [const { AtomicUsize::new(0) }; 4096];

const PMPCFG0: usize = 0x3a0;
const PMPCFG2: usize = 0x3a2;
const PMPCFG15: usize = 0x3af;
const PMPADDR0: usize = 0x3b0;
const PMPADDR63: usize = 0x3ef;
const MSECCFG: usize = 0x747;

/// Whether the hart has the Smepmp extension (QEMU's `smepmp` CPU property).
static SMEPMP: AtomicBool = AtomicBool::new(false);

/// Gives the hart the Smepmp extension, as a board's QEMU command line does
/// with `-global driver=riscv-cpu,property=smepmp,value=true`. The board's
/// KMiri entry point calls this after [`reset`].
pub fn enable_smepmp() {
    SMEPMP.store(true, Ordering::Relaxed);
}

/// The PMP as the kernel configured it.
pub fn current_pmp() -> Pmp {
    // On RV32 each `pmpcfg` holds four entries and the odd ones exist.
    let cfg = |csr: usize| CSRS[csr].load(Ordering::Relaxed) as u64;
    #[cfg(target_pointer_width = "64")]
    let pmpcfg = [cfg(PMPCFG0), cfg(PMPCFG2)];
    #[cfg(target_pointer_width = "32")]
    let pmpcfg = [
        cfg(PMPCFG0) | cfg(PMPCFG0 + 1) << 32,
        cfg(PMPCFG2) | cfg(PMPCFG2 + 1) << 32,
    ];
    let mut pmp = Pmp {
        pmpcfg,
        mseccfg: CSRS[MSECCFG].load(Ordering::Relaxed) as u64,
        ..Pmp::default()
    };
    for (i, pmpaddr) in pmp.pmpaddr.iter_mut().enumerate() {
        *pmpaddr = CSRS[PMPADDR0 + i].load(Ordering::Relaxed) as u64;
    }
    pmp
}

static TRAP_ENTRY_REGISTERED: AtomicBool = AtomicBool::new(false);

/// The value of `csr`; `mie_flag` is the KMiri CPU's interrupt flag.
fn load(csr: usize, mie_flag: bool) -> usize {
    let stored = CSRS[csr].load(Ordering::Relaxed);
    match csr {
        MSTATUS => (stored & !MSTATUS_MIE) | if mie_flag { MSTATUS_MIE } else { 0 },
        MIP => {
            let mut value = stored;
            for bit in INTERRUPTS {
                value &= !(1 << bit);
                if unsafe { kern_miri_irq_source_is_pending(bit) } {
                    value |= 1 << bit;
                }
            }
            value
        }
        _ => stored,
    }
}

/// Writes `value` to `csr` and returns what the interrupt flag becomes.
fn store(csr: usize, value: usize, mie_flag: bool) -> bool {
    match csr {
        MSTATUS => {
            CSRS[csr].store(value & !MSTATUS_MIE, Ordering::Relaxed);
            value & MSTATUS_MIE != 0
        }
        MIE => {
            let old = CSRS[csr].swap(value, Ordering::Relaxed);
            for bit in INTERRUPTS {
                if (old ^ value) & (1 << bit) != 0 {
                    unsafe { kern_miri_irq_source_set_enabled(bit, value & (1 << bit) != 0) };
                }
            }
            mie_flag
        }
        MIP => {
            // The three interrupt bits are read-only in machine mode.
            let mask = INTERRUPTS.iter().fold(0, |mask, bit| mask | (1 << bit));
            CSRS[csr].store(value & !mask, Ordering::Relaxed);
            mie_flag
        }
        MTVEC => {
            CSRS[csr].store(value, Ordering::Relaxed);
            // From now on a trap has somewhere to go.
            if !TRAP_ENTRY_REGISTERED.swap(true, Ordering::Relaxed) {
                unsafe { kern_miri_register_irq_entry(trap_entry) };
            }
            mie_flag
        }
        // Each byte is the `pmpcfg` of one entry, `pmpcfgN` holding entries
        // from 4N on (8 of them on RV64, where the odd `pmpcfg`s do not
        // exist). Bytes of entries the hart does not have read as zero.
        PMPCFG0..=PMPCFG15 => {
            #[cfg(target_pointer_width = "64")]
            if csr % 2 == 1 {
                return mie_flag;
            }
            let pmp = current_pmp();
            let first = (csr - PMPCFG0) * 4;
            let mut cfg = 0;
            for byte in 0..(usize::BITS / 8) as usize {
                let i = first + byte;
                if i < pmp::ENTRIES {
                    let val = (value >> (byte * 8)) as u8;
                    cfg |= usize::from(pmp.written_cfg(i, val)) << (byte * 8);
                }
            }
            CSRS[csr].store(cfg, Ordering::Relaxed);
            mie_flag
        }
        // On RV64, `pmpaddr` holds address bits 55..2; the bits above are
        // hardwired to zero. On RV32 it holds bits 33..2, all of its bits.
        // Entries the hart does not have read as zero.
        PMPADDR0..=PMPADDR63 => {
            #[cfg(target_pointer_width = "64")]
            let value = value & ((1 << 54) - 1);
            let i = csr - PMPADDR0;
            if i < pmp::ENTRIES && current_pmp().addr_writable(i) {
                CSRS[csr].store(value, Ordering::Relaxed);
            }
            mie_flag
        }
        MSECCFG => {
            let smepmp = SMEPMP.load(Ordering::Relaxed);
            let value = current_pmp().written_mseccfg(value as u64, smepmp);
            CSRS[csr].store(value as usize, Ordering::Relaxed);
            mie_flag
        }
        _ => {
            CSRS[csr].store(value, Ordering::Relaxed);
            mie_flag
        }
    }
}

/// One CSR instruction: replaces the value of `csr` by `f` of it and returns
/// the old value. An instruction is atomic with respect to interrupts, so the
/// KMiri CPU's interrupts are off while the steps are done.
fn update(csr: usize, f: impl FnOnce(usize) -> usize) -> usize {
    unsafe {
        let mie_flag = kern_miri_irq_is_enabled();
        kern_miri_irq_disable();
        let old = load(csr, mie_flag);
        if store(csr, f(old), mie_flag) {
            kern_miri_irq_enable();
        }
        old
    }
}

/// `csrr`
pub fn csr_read(csr: usize) -> usize {
    update(csr, |old| old)
}

/// `csrw`
pub fn csr_write(csr: usize, value: usize) {
    update(csr, |_| value);
}

/// `csrrw`
pub fn csr_replace(csr: usize, value: usize) -> usize {
    update(csr, |_| value)
}

/// `csrrs`
pub fn csr_set_bits(csr: usize, mask: usize) -> usize {
    update(csr, |old| old | mask)
}

/// `csrrc`
pub fn csr_clear_bits(csr: usize, mask: usize) -> usize {
    update(csr, |old| old & !mask)
}

/// Puts the CSR file in its reset state. The board's KMiri entry point calls
/// this before `main`, where the hardware would have come out of reset and
/// `initialize_ram_jump_to_main` would have run. (KMiri gives the statics
/// their initial values itself.)
///
/// # Safety
///
/// Must be called once, before any other code of the kernel runs.
pub unsafe fn reset() {
    unsafe {
        // `mstatus.MIE` = 0 and `mie` = 0.
        kern_miri_irq_disable();
        for bit in INTERRUPTS {
            kern_miri_irq_source_set_enabled(bit, false);
        }
    }
    // What `initialize_ram_jump_to_main` does besides setting up memory.
    CSRS[MSCRATCH].store(0, Ordering::Relaxed);
}

/// `wfi`: waits until an interrupt is pending and unmasked in `mie`, whether
/// or not `mstatus.MIE` is set. `wfi` leaves `mstatus.MIE` as it is, so the
/// KMiri CPU's interrupt flag stays as it is too.
pub fn wait_for_interrupt() {
    unsafe { kern_miri_wait_for_interrupt(false) }
}

/// The semihosting trap: operation `command` with the parameter `arg0`.
///
/// The only operation the kernel uses is `SYS_EXIT` (0x18) with an exit status
/// as its parameter, to leave the emulator after a panic. KMiri's host takes
/// the 64-bit form of that operation, a pointer to the words "reason" and
/// "status"; the reason given here is `ADP_Stopped_ApplicationExit`.
pub fn semihost_command(command: usize, arg0: usize, _arg1: usize) -> usize {
    const SYS_EXIT: usize = 0x18;
    const ADP_STOPPED_APPLICATION_EXIT: usize = 0x20026;
    if command == SYS_EXIT {
        let block = [ADP_STOPPED_APPLICATION_EXIT, arg0];
        unsafe { kern_miri_semihosting(SYS_EXIT, block.as_ptr()) }
    } else {
        unsafe { kern_miri_semihosting(command, core::ptr::with_exposed_provenance(arg0)) }
    }
}

/// The hart ID and the hart's "in a trap handler" flag, which
/// `RiscvThreadIdProvider` reads with assembly.
pub fn hart_and_trap_handler_active() -> (usize, usize) {
    unsafe {
        let hartid = kern_miri_current_cpu();
        let flags = (&raw const _trap_handler_active).cast::<usize>();
        (hartid, flags.add(hartid).read())
    }
}

/// An interrupt is taken while the kernel runs. KMiri calls this on the
/// interrupted context with its interrupt flag already cleared; when this
/// returns, the interrupted code goes on.
extern "Rust" fn trap_entry(vector: u8) {
    if IN_USER_MODE.load(Ordering::Relaxed) {
        // The hart runs a process (`user_mode_interrupt`): `start_trap` finds
        // the process's state in `mscratch` and goes to `_start_app_trap`,
        // which has the chip disable the interrupt and returns to the kernel
        // from `switch_to_process`. The kernel goes on with `mstatus.MIE`
        // clear, so KMiri's interrupt flag stays cleared.
        IN_USER_MODE.store(false, Ordering::Relaxed);
        let mcause = MCAUSE_INTERRUPT | usize::from(vector);
        interrupt_from_process(mcause);
        USER_TRAP.store(mcause, Ordering::Relaxed);
        return;
    }

    // What the hardware does: `mstatus.MPIE` takes the old `MIE` (1, or the
    // interrupt would not have been taken), `MIE` is cleared (KMiri did it),
    // `MPP` is machine mode and `mcause` names the interrupt.
    let status = CSRS[MSTATUS].load(Ordering::Relaxed);
    CSRS[MSTATUS].store(
        status | MSTATUS_MPIE | MSTATUS_MPP_MACHINE,
        Ordering::Relaxed,
    );
    CSRS[MCAUSE].store(MCAUSE_INTERRUPT | usize::from(vector), Ordering::Relaxed);

    // What `start_trap` does: `mscratch` is 0 while the kernel runs, and then
    // the trap is the kernel's.
    assert!(
        CSRS[MSCRATCH].load(Ordering::Relaxed) == 0,
        "KMiri: an interrupt taken while mscratch holds a process's state; under KMiri \
         processes run only inside `run_process`, with KMiri's interrupts off"
    );
    unsafe {
        let hartid = kern_miri_current_cpu();
        let flag = (&raw mut _trap_handler_active).cast::<usize>().add(hartid);
        flag.write(1);
        start_trap_rust_from_kernel();
        flag.write(0);
    }

    // What `mret` does: `MIE` takes `MPIE`, `MPIE` is set, and `MPP` becomes
    // user mode, the least privileged mode the hart supports.
    let status = CSRS[MSTATUS].load(Ordering::Relaxed);
    CSRS[MSTATUS].store(
        (status | MSTATUS_MPIE) & !MSTATUS_MPP_MACHINE,
        Ordering::Relaxed,
    );
    if status & MSTATUS_MPIE != 0 {
        unsafe { kern_miri_irq_enable() };
    }
}

unsafe extern "C" {
    /// The chip's handler for an interrupt taken while a process runs.
    fn _disable_interrupt_trap_rust_from_app(mcause: usize);
}

/// A process's registers and memory as its stand-in sees them.
pub struct ProcessContext<'a> {
    /// `regs[n - 1]` is register `xn`.
    pub regs: &'a mut [usize; 31],
    /// The address the process resumes at.
    pub pc: &'a mut usize,
    /// The start of the memory the process may access.
    pub accessible_memory_start: usize,
    /// The process's break.
    pub app_brk: usize,
}

impl ProcessContext<'_> {
    /// Argument register `an` (`a0`..`a7`).
    pub fn a(&self, n: usize) -> usize {
        self.regs[9 + n]
    }

    /// Sets argument register `an` (`a0`..`a7`).
    pub fn set_a(&mut self, n: usize, value: usize) {
        self.regs[9 + n] = value;
    }
}

/// How a process stand-in stops running.
pub enum ProcessTrap {
    /// The process executed `ecall`.
    EnvCall,
    /// The process raised the exception with this code (`mcause`).
    Exception(usize),
    /// An interrupt, with this `mcause`, trapped out of user mode
    /// ([`user_mode_interrupt`]).
    Interrupt(usize),
}

/// Whether the hart is in user mode, in the window of [`user_mode_interrupt`].
static IN_USER_MODE: AtomicBool = AtomicBool::new(false);
/// The `mcause` of the interrupt that trapped out of user mode, or 0.
static USER_TRAP: AtomicUsize = AtomicUsize::new(0);

/// What `_start_app_trap` does for an interrupt that traps out of user mode,
/// with `mcause`: the chip disables the interrupt (in `mie`), and the kernel
/// handles it when it next services interrupts.
fn interrupt_from_process(mcause: usize) {
    CSRS[MCAUSE].store(mcause, Ordering::Relaxed);
    unsafe {
        let hartid = kern_miri_current_cpu();
        let flag = (&raw mut _trap_handler_active).cast::<usize>().add(hartid);
        flag.write(1);
        _disable_interrupt_trap_rust_from_app(mcause);
        flag.write(0);
    }
}

/// The process ran in user mode for a while (a `run` step of a user script):
/// on the hardware, a machine interrupt that `mie` enables traps out of user
/// mode as soon as it is pending, whatever `mstatus.MIE` says. Here KMiri
/// delivers the interrupts that became pending meanwhile, as it delivers them
/// to the kernel; the first one ends the process's run, and this returns its
/// `mcause`. The window is a program point of its own, which an
/// `[[irq.inject]]` entry can name.
pub fn user_mode_interrupt() -> Option<usize> {
    IN_USER_MODE.store(true, Ordering::Relaxed);
    unsafe { kern_miri_irq_enable() };
    user_mode_window();
    unsafe { kern_miri_irq_disable() };
    IN_USER_MODE.store(false, Ordering::Relaxed);
    match USER_TRAP.swap(0, Ordering::Relaxed) {
        0 => None,
        mcause => Some(mcause),
    }
}

/// Where the process is in user mode with KMiri's interrupts on: interrupts
/// arrive on entry to this function.
#[inline(never)]
fn user_mode_window() {}

/// Plays a process: runs it from its saved context until it traps.
pub type ProcessStandIn = fn(&mut ProcessContext) -> ProcessTrap;

static PROCESS_STAND_IN: core::sync::atomic::AtomicPtr<()> =
    core::sync::atomic::AtomicPtr::new(core::ptr::null_mut());

/// Sets the code that plays the processes, instead of the user script of the
/// KMiri config ([`crate::script`]). KMiri does not execute process machine
/// code; a board's test that drives the processes itself provides what they
/// do at the system call boundary.
pub fn set_process_stand_in(stand_in: ProcessStandIn) {
    PROCESS_STAND_IN.store(stand_in as *mut (), Ordering::Relaxed);
}

/// What happens on the hardware between `mret` into a process and the trap
/// that ends its run; returns the trap's `mcause`.
///
/// In user mode the hart takes a machine interrupt that `mie` enables as soon
/// as it is pending, whatever `mstatus.MIE` says. The trap handler then has
/// the chip disable that interrupt, as `_start_app_trap` does. Otherwise the
/// stand-in runs the process.
pub fn run_process(
    accessible_memory_start: *const u8,
    app_brk: *const u8,
    regs: &mut [usize; 31],
    pc: &mut usize,
) -> usize {
    // Highest priority first: external, software, timer.
    let enabled = CSRS[MIE].load(Ordering::Relaxed);
    for bit in [11u8, 3, 7] {
        if enabled & (1 << bit) != 0 && unsafe { kern_miri_irq_source_is_pending(bit) } {
            let mcause = MCAUSE_INTERRUPT | usize::from(bit);
            interrupt_from_process(mcause);
            return mcause;
        }
    }

    let stand_in = PROCESS_STAND_IN.load(Ordering::Relaxed);
    let stand_in: ProcessStandIn = if stand_in.is_null() {
        crate::script::stand_in
    } else {
        // SAFETY: only `set_process_stand_in` stores here, and it stores a `ProcessStandIn`.
        unsafe { core::mem::transmute(stand_in) }
    };
    let mut context = ProcessContext {
        regs,
        pc,
        accessible_memory_start: accessible_memory_start as usize,
        app_brk: app_brk as usize,
    };
    // The stand-in's steps are the process's instructions up to its trap. An
    // interrupt that becomes pending meanwhile traps out of user mode where
    // the stand-in lets the process run (`user_mode_interrupt`), or else is
    // taken at the next switch.
    let mie_flag = unsafe { kern_miri_irq_is_enabled() };
    unsafe { kern_miri_irq_disable() };
    let trap = stand_in(&mut context);
    if mie_flag {
        unsafe { kern_miri_irq_enable() };
    }
    let mcause = match trap {
        // `ecall` from user mode.
        ProcessTrap::EnvCall => 8,
        ProcessTrap::Exception(code) => code,
        // `interrupt_from_process` set `mcause`.
        ProcessTrap::Interrupt(mcause) => return mcause,
    };
    CSRS[MCAUSE].store(mcause, Ordering::Relaxed);
    mcause
}
