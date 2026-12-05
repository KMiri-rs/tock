// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

//! A process stand-in that replays a recording of a process run on the real
//! hardware.
//!
//! The recording holds every trap the process took, in order: `mcause`,
//! `mepc`, registers `x1`..`x31`, the PMP configuration, and the contents of
//! the process's RAM at that moment. Replaying a trap stores the recorded RAM
//! contents (only where the PMP lets the process store, see
//! [`ProcessContext::store`]), loads the recorded registers, and raises the
//! recorded trap. The kernel then sees the process exactly as the hardware
//! showed it. Interrupts the process took are not replayed: under KMiri,
//! interrupts come from the machine model.
//!
//! Before each trap is replayed, the PMP configuration the kernel set up under
//! KMiri must equal the recorded one: the kernel decided the same memory
//! protection as on the hardware, and the stores replayed are checked against
//! it.
//!
//! Layout, little-endian: the magic `KMRPLAY2`, `ram_start: u64`,
//! `ram_len: u64`, then the records, each `mcause: u64`, `mepc: u64`,
//! `x1..x31: [u64; 31]`, the `pmpcfg` CSRs the hart has (`pmpcfg0, pmpcfg2`
//! on RV64, `pmpcfg0..3` on RV32) as `u64` each, `pmpaddr0..15: [u64; 16]`,
//! `ram: [u8; ram_len]`. Registers narrower than 64 bits are zero-extended. The memory region the recording is loaded into is
//! zero after it, so a record with `mcause` and `mepc` both 0 ends the
//! recording. No trap of a process has them: `mcause` 0 is a misaligned
//! instruction address, which harts with the C extension never take, and no
//! process runs at address 0.

use crate::{ProcessContext, ProcessTrap, current_pmp, pmp};
use core::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};

const MAGIC: &[u8; 8] = b"KMRPLAY2";
/// `mcause`, `mepc`, `x1`..`x31`, the `pmpcfg` CSRs, `pmpaddr0`..`pmpaddr15`.
const WORDS: usize = 2 + 31 + PMP_CSRS.len();
#[cfg(target_pointer_width = "64")]
const PMPCFG_CSRS: usize = 2;
#[cfg(target_pointer_width = "32")]
const PMPCFG_CSRS: usize = 4;
const PMP_CSRS: [(&str, usize); PMPCFG_CSRS + 16] = [
    #[cfg(target_pointer_width = "64")]
    ("pmpcfg0", 0x3a0),
    #[cfg(target_pointer_width = "64")]
    ("pmpcfg2", 0x3a2),
    #[cfg(target_pointer_width = "32")]
    ("pmpcfg0", 0x3a0),
    #[cfg(target_pointer_width = "32")]
    ("pmpcfg1", 0x3a1),
    #[cfg(target_pointer_width = "32")]
    ("pmpcfg2", 0x3a2),
    #[cfg(target_pointer_width = "32")]
    ("pmpcfg3", 0x3a3),
    ("pmpaddr0", 0x3b0),
    ("pmpaddr1", 0x3b1),
    ("pmpaddr2", 0x3b2),
    ("pmpaddr3", 0x3b3),
    ("pmpaddr4", 0x3b4),
    ("pmpaddr5", 0x3b5),
    ("pmpaddr6", 0x3b6),
    ("pmpaddr7", 0x3b7),
    ("pmpaddr8", 0x3b8),
    ("pmpaddr9", 0x3b9),
    ("pmpaddr10", 0x3ba),
    ("pmpaddr11", 0x3bb),
    ("pmpaddr12", 0x3bc),
    ("pmpaddr13", 0x3bd),
    ("pmpaddr14", 0x3be),
    ("pmpaddr15", 0x3bf),
];
const HEADER_LEN: usize = 24;
const MCAUSE_INTERRUPT: u64 = 1 << (usize::BITS - 1);
const ENVCALL_FROM_U: u64 = 8;

static RECORDING: AtomicPtr<u8> = AtomicPtr::new(core::ptr::null_mut());
static LEN: AtomicUsize = AtomicUsize::new(0);
static NEXT: AtomicUsize = AtomicUsize::new(0);

fn u64_at(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap())
}

fn recording() -> &'static [u8] {
    // SAFETY: `install` checked that `RECORDING` points to `LEN` bytes of
    // memory nothing writes to.
    unsafe {
        core::slice::from_raw_parts(
            RECORDING.load(Ordering::Relaxed),
            LEN.load(Ordering::Relaxed),
        )
    }
}

/// Uses the recording in the `len` bytes at `memory` (a machine memory region
/// the board loads it into), if it holds one, as the process stand-in.
/// Returns whether it does.
///
/// # Safety
///
/// `memory` must be valid for reads of `len` bytes, which nothing writes to.
pub unsafe fn install(memory: *const u8, len: usize) -> bool {
    let bytes = unsafe { core::slice::from_raw_parts(memory, len) };
    if len < HEADER_LEN || &bytes[..8] != MAGIC {
        return false;
    }
    let ram_len = u64_at(bytes, 16) as usize;
    let records = (len - HEADER_LEN) / (8 * WORDS + ram_len);
    RECORDING.store(memory.cast_mut(), Ordering::Relaxed);
    LEN.store(
        HEADER_LEN + records * (8 * WORDS + ram_len),
        Ordering::Relaxed,
    );
    crate::set_process_stand_in(stand_in);
    true
}

fn stand_in(process: &mut ProcessContext) -> ProcessTrap {
    let bytes = recording();
    let ram_start = u64_at(bytes, 8) as usize;
    let ram_len = u64_at(bytes, 16) as usize;
    let record_len = 8 * WORDS + ram_len;
    loop {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let offset = HEADER_LEN + n * record_len;
        assert!(
            offset < bytes.len(),
            "KMiri replay: the process runs again after its last recorded trap ({} records)",
            n
        );
        let record = &bytes[offset..offset + record_len];
        let mcause = u64_at(record, 0);
        assert!(
            mcause != 0 || u64_at(record, 8) != 0,
            "KMiri replay: the process runs again after its last recorded trap ({} records)",
            n
        );
        if mcause & MCAUSE_INTERRUPT != 0 {
            continue;
        }
        for (i, (name, csr)) in PMP_CSRS.iter().enumerate() {
            let recorded = u64_at(record, 8 * (33 + i)) as usize;
            let current = crate::csr_read(*csr);
            assert!(
                current == recorded,
                "KMiri replay: before trap {}, {} is {:#x} under KMiri but was {:#x} on the hardware",
                n,
                name,
                current,
                recorded
            );
        }
        // The process's stores since it last ran. The recording shows what
        // the process's RAM holds, not which bytes the process wrote, so
        // every byte the PMP lets it store to is stored again: the process
        // is untrusted and may have written any of them, and a kernel that
        // relies on one of them not changing while the process runs is
        // wrong whatever this run of the process did.
        let ram = &record[8 * WORDS..];
        let pmp = current_pmp();
        for (lo, hi) in pmp.user_ranges(pmp::W) {
            let (start, end) = (lo.max(ram_start), hi.min(ram_start + ram_len));
            if start < end && pmp.allows_user(start, end - start, pmp::W) {
                if let Err(fault) = process.store(start, &ram[start - ram_start..end - ram_start]) {
                    return ProcessTrap::Exception(fault);
                }
            }
        }
        for (i, reg) in process.regs.iter_mut().enumerate() {
            *reg = u64_at(record, 16 + 8 * i) as usize;
        }
        *process.pc = u64_at(record, 8) as usize;
        return if mcause == ENVCALL_FROM_U {
            ProcessTrap::EnvCall
        } else {
            ProcessTrap::Exception(mcause as usize)
        };
    }
}
