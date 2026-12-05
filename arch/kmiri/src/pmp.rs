// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

//! Physical memory protection (PMP) as the RISC-V privileged specification
//! and its Smepmp extension define it for user-mode accesses, on a hart with
//! 16 entries, and what writes to the PMP CSRs do. Both follow QEMU
//! (`target/riscv/tcg/pmp.c`).
//!
//! These are decisions on CSR values given to them; the CSRs themselves live
//! in the machine model.

/// `pmpcfg` permission bits.
pub const R: u8 = 1 << 0;
pub const W: u8 = 1 << 1;
pub const X: u8 = 1 << 2;
/// `pmpcfg` lock bit.
pub const L: u8 = 1 << 7;
/// `pmpcfg` memory-type field of the Smpmpmt extension, which the harts of
/// QEMU's `virt` machine do not have: it reads as zero.
const MT: u8 = 0b11 << 5;
/// The `pmpcfg` address-matching mode "top of range".
const TOR: u8 = 1;

/// `mseccfg` (Smepmp): machine-mode lockdown, machine-mode whitelist policy,
/// rule-locking bypass.
pub const MML: u64 = 1 << 0;
pub const MMWP: u64 = 1 << 1;
pub const RLB: u64 = 1 << 2;

/// The PMP entries of QEMU's `virt` harts.
pub const ENTRIES: usize = 16;

/// The PMP CSRs of the hart. `pmpcfg[0]` holds entries 0..8 and `pmpcfg[1]`
/// entries 8..16: on RV64 they are `pmpcfg0` and `pmpcfg2` (the odd ones do
/// not exist), on RV32 `pmpcfg1:pmpcfg0` and `pmpcfg3:pmpcfg2`.
#[derive(Clone, Copy, Default)]
pub struct Pmp {
    pub pmpcfg: [u64; 2],
    pub pmpaddr: [u64; ENTRIES],
    pub mseccfg: u64,
}

impl Pmp {
    /// The `pmpcfg` byte of entry `i`.
    pub fn cfg(&self, i: usize) -> u8 {
        (self.pmpcfg[i / 8] >> (i % 8 * 8)) as u8
    }

    /// The addresses `lo..hi` entry `i` matches; an empty range if it is off.
    fn range(&self, i: usize) -> (u128, u128) {
        let pmpaddr = |n: usize| u128::from(self.pmpaddr[n]);
        match (self.cfg(i) >> 3) & 0b11 {
            // TOR: from the previous entry's address up to this one's.
            1 => {
                let lo = if i == 0 { 0 } else { pmpaddr(i - 1) << 2 };
                (lo, pmpaddr(i) << 2)
            }
            // NA4: four bytes.
            2 => (pmpaddr(i) << 2, (pmpaddr(i) << 2) + 4),
            // NAPOT: `t` trailing ones encode a 2^(t + 3)-byte aligned range.
            3 => {
                let t = self.pmpaddr[i].trailing_ones();
                let base = if t == 64 {
                    0
                } else {
                    u128::from((self.pmpaddr[i] >> t) << t) << 2
                };
                (base, base + (1u128 << (t + 3)))
            }
            _ => (0, 0),
        }
    }

    /// The permissions (some of `R`, `W`, `X`) that user mode gets from a
    /// matching entry whose `pmpcfg` byte is `cfg`. Without `mseccfg.MML` they
    /// are the entry's bits, locked or not. With it they follow the Smepmp
    /// truth table, indexed by the bits L, R, W, X of the entry.
    fn user_perms(&self, cfg: u8) -> u8 {
        if self.mseccfg & MML == 0 {
            return cfg & (R | W | X);
        }
        match smepmp_operation(cfg) {
            0 | 8 | 9 | 12 | 13 | 14 => 0,
            1 | 10 | 11 => X,
            2 | 4 | 15 => R,
            3 | 6 => R | W,
            5 => R | X,
            7 => R | W | X,
            _ => unreachable!(),
        }
    }

    /// Whether writes to entry `i` are ignored: it is locked and
    /// `mseccfg.RLB` is clear.
    fn is_readonly(&self, i: usize) -> bool {
        self.cfg(i) & L != 0 && self.mseccfg & RLB == 0
    }

    /// The `pmpcfg` byte of entry `i` after the kernel writes `val` to it.
    /// The write is ignored if the entry is read-only, or if `mseccfg.MML` is
    /// set (and `RLB` clear) and `val` would add a rule that is executable in
    /// machine mode only or a locked shared region.
    pub fn written_cfg(&self, i: usize, val: u8) -> u8 {
        let invalid = self.mseccfg & MML != 0
            && self.mseccfg & RLB == 0
            && matches!(smepmp_operation(val), 9 | 10 | 11 | 13);
        if self.is_readonly(i) || invalid {
            self.cfg(i)
        } else {
            val & !MT
        }
    }

    /// Whether a write to `pmpaddr` of entry `i` takes effect: not if the
    /// entry is read-only, nor if the next entry is a read-only TOR entry,
    /// whose range starts at this address.
    pub fn addr_writable(&self, i: usize) -> bool {
        let next_locks = i + 1 < ENTRIES
            && self.is_readonly(i + 1)
            && (self.cfg(i + 1) >> 3) & 0b11 == TOR;
        !next_locks && !self.is_readonly(i)
    }

    /// `mseccfg` after the kernel writes `val` to it, on a hart with or
    /// without Smepmp. `RLB` cannot be set while it is clear and an entry is
    /// locked; `MML` and `MMWP` cannot be cleared once set. Without Smepmp the
    /// three bits read as zero.
    pub fn written_mseccfg(&self, mut val: u64, smepmp: bool) -> u64 {
        if self.mseccfg & RLB == 0 && (0..ENTRIES).any(|i| self.cfg(i) & L != 0) {
            val &= !RLB;
        }
        if smepmp {
            val | self.mseccfg & (MML | MMWP)
        } else {
            val & !(MML | MMWP | RLB)
        }
    }

    /// Whether user mode may access `addr..addr + len` with `perm` (some of
    /// `R`, `W`, `X`). The lowest-numbered entry that matches any of the
    /// bytes decides, and it must match all of them; if none matches, user
    /// mode has no access.
    pub fn allows_user(&self, addr: usize, len: usize, perm: u8) -> bool {
        let (start, end) = (addr as u128, addr as u128 + len as u128);
        for i in 0..ENTRIES {
            let (lo, hi) = self.range(i);
            if lo >= hi || end <= lo || start >= hi {
                continue;
            }
            return lo <= start && end <= hi && self.user_perms(self.cfg(i)) & perm == perm;
        }
        false
    }

    /// The address ranges of the entries that give user mode `perm`, in entry
    /// order. An earlier entry may override parts of a range; check with
    /// [`Pmp::allows_user`].
    pub fn user_ranges(&self, perm: u8) -> impl Iterator<Item = (usize, usize)> + '_ {
        (0..ENTRIES).filter_map(move |i| {
            let (lo, hi) = self.range(i);
            let hi = hi.min(usize::MAX as u128);
            (lo < hi && self.user_perms(self.cfg(i)) & perm == perm)
                .then_some((lo as usize, hi as usize))
        })
    }
}

/// The index of `cfg` in the Smepmp truth table: its bits L, R, W, X.
fn smepmp_operation(cfg: u8) -> u8 {
    (cfg & L) >> 4 | (cfg & R) << 2 | (cfg & W) | (cfg & X) >> 2
}

#[cfg(test)]
mod tests {
    use super::*;

    const OFF: u8 = 0;
    const TOR: u8 = 1 << 3;
    const NA4: u8 = 2 << 3;
    const NAPOT: u8 = 3 << 3;

    fn pmp(entries: &[(u8, u64)]) -> Pmp {
        let mut pmp = Pmp::default();
        for (i, &(cfg, addr)) in entries.iter().enumerate() {
            pmp.pmpcfg[i / 8] |= u64::from(cfg) << (i % 8 * 8);
            pmp.pmpaddr[i] = addr;
        }
        pmp
    }

    #[test]
    fn no_entry_matches_denies() {
        assert!(!Pmp::default().allows_user(0x8000_0000, 4, R));
    }

    #[test]
    fn tor_bounds() {
        // What Tock's SimplePMP sets for a process RAM region 0x80300000..0x80300af8.
        let p = pmp(&[(OFF, 0x8030_0000 >> 2), (TOR | R | W, 0x8030_0af8 >> 2)]);
        assert!(p.allows_user(0x8030_0000, 1, W));
        assert!(p.allows_user(0x8030_0af0, 8, W));
        assert!(!p.allows_user(0x8030_0af8, 1, W));
        assert!(!p.allows_user(0x802f_ffff, 1, W));
        assert!(!p.allows_user(0x8030_0000, 1, X));
        assert!(p.allows_user(0x8030_0000, 1, R | W));
        assert!(!p.allows_user(0x8030_0000, 1, R | X));
    }

    #[test]
    fn tor_entry_0_starts_at_0() {
        let p = pmp(&[(TOR | R, 0x1000 >> 2)]);
        assert!(p.allows_user(0, 0x1000, R));
        assert!(!p.allows_user(0x1000, 1, R));
    }

    #[test]
    fn tor_with_lower_top_matches_nothing() {
        let p = pmp(&[(OFF, 0x2000 >> 2), (TOR | R, 0x1000 >> 2)]);
        assert!(!p.allows_user(0x1800, 1, R));
    }

    #[test]
    fn na4_is_four_bytes() {
        let p = pmp(&[(NA4 | W, 0x1000 >> 2)]);
        assert!(p.allows_user(0x1000, 4, W));
        assert!(!p.allows_user(0x1004, 1, W));
        assert!(!p.allows_user(0xfff, 1, W));
    }

    #[test]
    fn napot_sizes() {
        // 8 bytes at 0x1000: pmpaddr = 0x1000 >> 2 | 0b0.
        let p = pmp(&[(NAPOT | W, 0x1000 >> 2)]);
        assert!(p.allows_user(0x1000, 8, W));
        assert!(!p.allows_user(0x1008, 1, W));
        // 4 KiB at 0x1000: (0x1000 | 0x7ff) >> 2.
        let p = pmp(&[(NAPOT | W, (0x1000 | 0x7ff) >> 2)]);
        assert!(p.allows_user(0x1000, 0x1000, W));
        assert!(!p.allows_user(0x2000, 1, W));
        assert!(!p.allows_user(0xfff, 1, W));
    }

    #[test]
    fn partial_match_fails() {
        let p = pmp(&[
            (OFF, 0x1000 >> 2),
            (TOR | R | W, 0x2000 >> 2),
            (NAPOT | R | W, u64::MAX >> 10),
        ]);
        // Straddles the top of entry 1: entry 1 decides, and fails.
        assert!(!p.allows_user(0x1ffc, 8, W));
    }

    #[test]
    fn lowest_numbered_entry_decides() {
        // Entry 0 gives read-only 4 bytes inside entry 1's read-write range.
        let p = pmp(&[
            (NA4 | R, 0x1800 >> 2),
            (OFF, 0x1000 >> 2),
            (TOR | R | W, 0x2000 >> 2),
        ]);
        assert!(!p.allows_user(0x1800, 4, W));
        assert!(p.allows_user(0x1804, 4, W));
        assert_eq!(p.user_ranges(W).collect::<Vec<_>>(), [(0x1000, 0x2000)]);
    }

    fn mml(entries: &[(u8, u64)]) -> Pmp {
        Pmp {
            mseccfg: MML,
            ..pmp(entries)
        }
    }

    #[test]
    fn mml_user_table() {
        let user = |cfg| mml(&[(NAPOT | cfg, u64::MAX >> 10)]);
        let all = |p: Pmp| [R, W, X].map(|perm| p.allows_user(0x1000, 4, perm));
        // Unlocked: the entry's bits, except that W alone is a shared region
        // user mode may read, and W with X one it may read and write.
        assert_eq!(all(user(R | W)), [true, true, false]);
        assert_eq!(all(user(R | X)), [true, false, true]);
        assert_eq!(all(user(R)), [true, false, false]);
        assert_eq!(all(user(W)), [true, false, false]);
        assert_eq!(all(user(W | X)), [true, true, false]);
        // Locked: machine mode only, except the shared regions.
        assert_eq!(all(user(L | R | X)), [false, false, false]);
        assert_eq!(all(user(L | R | W)), [false, false, false]);
        assert_eq!(all(user(L | R)), [false, false, false]);
        assert_eq!(all(user(L | W)), [false, false, true]);
        assert_eq!(all(user(L | W | X)), [false, false, true]);
        assert_eq!(all(user(L | R | W | X)), [true, false, false]);
        // No entry matches: no access.
        assert_eq!(all(mml(&[])), [false, false, false]);
    }

    #[test]
    fn locked_without_mml_limits_user_by_its_bits() {
        let p = pmp(&[(NAPOT | L | R | W, u64::MAX >> 10)]);
        assert!(p.allows_user(0x1000, 4, W));
        assert!(!p.allows_user(0x1000, 4, X));
    }

    #[test]
    fn locked_entries_ignore_writes() {
        let p = pmp(&[(TOR | L | R | X, 0x2000 >> 2), (OFF, 0), (TOR | R, 0x3000 >> 2)]);
        assert_eq!(p.written_cfg(0, OFF), TOR | L | R | X);
        assert!(!p.addr_writable(0));
        assert_eq!(p.written_cfg(1, NAPOT | R), NAPOT | R);
        assert!(p.addr_writable(1));
        // Rule-locking bypass.
        let p = Pmp { mseccfg: RLB, ..p };
        assert_eq!(p.written_cfg(0, OFF), OFF);
        assert!(p.addr_writable(0));
    }

    #[test]
    fn locked_tor_entry_locks_previous_address() {
        let p = pmp(&[(OFF, 0x1000 >> 2), (TOR | L | R, 0x2000 >> 2)]);
        assert!(!p.addr_writable(0));
        let p = pmp(&[(OFF, 0x1000 >> 2), (NAPOT | L | R, 0x2000 >> 2)]);
        assert!(p.addr_writable(0));
    }

    #[test]
    fn mml_rejects_machine_executable_rules() {
        let p = mml(&[]);
        for cfg in [L | X, L | W, L | W | X, L | R | X] {
            assert_eq!(p.written_cfg(0, NAPOT | cfg), OFF);
        }
        for cfg in [L | R, L | R | W, L | R | W | X, R | W | X] {
            assert_eq!(p.written_cfg(0, NAPOT | cfg), NAPOT | cfg);
        }
        let p = Pmp {
            mseccfg: MML | RLB,
            ..p
        };
        assert_eq!(p.written_cfg(0, NAPOT | L | X), NAPOT | L | X);
    }

    #[test]
    fn mseccfg_writes() {
        let p = Pmp::default();
        assert_eq!(p.written_mseccfg(MML | RLB, true), MML | RLB);
        assert_eq!(p.written_mseccfg(MML | MMWP | RLB, false), 0);
        // Sticky.
        assert_eq!(mml(&[]).written_mseccfg(0, true), MML);
        // No bypass once an entry is locked.
        let p = pmp(&[(NAPOT | L | R, 0)]);
        assert_eq!(p.written_mseccfg(RLB, true), 0);
        let p = Pmp { mseccfg: RLB, ..p };
        assert_eq!(p.written_mseccfg(RLB, true), RLB);
    }

    #[test]
    fn memory_type_reads_zero() {
        assert_eq!(Pmp::default().written_cfg(0, MT | NAPOT | R), NAPOT | R);
    }

    #[test]
    fn entries_8_to_15_are_in_pmpcfg2() {
        let mut entries = [(OFF, 0); 10];
        entries[9] = (NA4 | W, 0x1000 >> 2);
        assert!(pmp(&entries).allows_user(0x1000, 4, W));
        assert_eq!(pmp(&entries).cfg(9), NA4 | W);
    }
}
