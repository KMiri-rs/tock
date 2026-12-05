// Licensed under the Apache License, Version 2.0 or the MIT License.
// SPDX-License-Identifier: Apache-2.0 OR MIT
// Copyright Tock Contributors 2026.

//! Physical memory protection (PMP) as the RISC-V privileged specification
//! defines it for user-mode accesses, on a hart with 16 entries.
//!
//! This is the decision only, on CSR values given to it; the CSRs themselves
//! live in the machine model.

/// `pmpcfg` permission bits.
pub const R: u8 = 1 << 0;
pub const W: u8 = 1 << 1;
pub const X: u8 = 1 << 2;
/// `pmpcfg` lock bit.
pub const L: u8 = 1 << 7;

/// The PMP entries of QEMU's `virt` harts.
pub const ENTRIES: usize = 16;

/// The PMP CSRs of the hart. `pmpcfg[0]` holds entries 0..8 and `pmpcfg[1]`
/// entries 8..16: on RV64 they are `pmpcfg0` and `pmpcfg2` (the odd ones do
/// not exist), on RV32 `pmpcfg1:pmpcfg0` and `pmpcfg3:pmpcfg2`.
#[derive(Clone, Copy, Default)]
pub struct Pmp {
    pub pmpcfg: [u64; 2],
    pub pmpaddr: [u64; ENTRIES],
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
            return lo <= start && end <= hi && self.cfg(i) & perm == perm;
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
            (lo < hi && self.cfg(i) & perm == perm).then_some((lo as usize, hi as usize))
        })
    }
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

    #[test]
    fn entries_8_to_15_are_in_pmpcfg2() {
        let mut entries = [(OFF, 0); 10];
        entries[9] = (NA4 | W, 0x1000 >> 2);
        assert!(pmp(&entries).allows_user(0x1000, 4, W));
        assert_eq!(pmp(&entries).cfg(9), NA4 | W);
    }
}
