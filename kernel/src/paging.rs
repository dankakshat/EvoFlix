// SPDX-License-Identifier: GPL-2.0-only
//! x86-64 four-level paging structures (pure definitions; CR3 switching
//! and walking of firmware tables belong to the memory-manager slice).
//!
//! An entry is stored as a raw `u64` so the same definitions serve host
//! tests and the kernel without any hardware access.

/// One page-table entry's physical-address mask (bits 51..12).
pub const PHYS_ADDR_MASK: u64 = 0x000f_ffff_ffff_f000;
/// Entry present.
pub const FLAG_PRESENT: u64 = 1 << 0;
/// Entry writable.
pub const FLAG_WRITABLE: u64 = 1 << 1;
/// Accessible from user mode.
pub const FLAG_USER: u64 = 1 << 2;
/// Write-through caching.
pub const FLAG_WRITE_THROUGH: u64 = 1 << 3;
/// Cache disabled.
pub const FLAG_CACHE_DISABLED: u64 = 1 << 4;
/// Page has been accessed.
pub const FLAG_ACCESSED: u64 = 1 << 5;
/// Page has been written to.
pub const FLAG_DIRTY: u64 = 1 << 6;
/// Huge page (2 MiB / 1 GiB, level-dependent).
pub const FLAG_HUGE_PAGE: u64 = 1 << 7;
/// Global mapping.
pub const FLAG_GLOBAL: u64 = 1 << 8;
/// Execute-disable (NX).
pub const FLAG_NO_EXECUTE: u64 = 1 << 63;
/// Flags the kernel will ever set itself (excludes hardware-managed
/// accessed/dirty bits, which the CPU owns).
pub const KERNEL_FLAGS: u64 = FLAG_PRESENT
    | FLAG_WRITABLE
    | FLAG_USER
    | FLAG_WRITE_THROUGH
    | FLAG_CACHE_DISABLED
    | FLAG_HUGE_PAGE
    | FLAG_GLOBAL
    | FLAG_NO_EXECUTE;

/// One x86-64 page-table entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct PageTableEntry(pub u64);

impl PageTableEntry {
    /// An entry with no flags and a zero address (not present).
    pub const EMPTY: Self = Self(0);

    /// Builds an entry for `phys_addr` (masked to frame alignment) with
    /// the given flags. Hardware bits are masked out of `flags` by the
    /// caller-visible constants only; addresses are always masked here.
    pub const fn new(phys_addr: u64, flags: u64) -> Self {
        Self((phys_addr & PHYS_ADDR_MASK) | (flags & !PHYS_ADDR_MASK))
    }

    /// The frame address this entry points at.
    pub const fn addr(&self) -> u64 {
        self.0 & PHYS_ADDR_MASK
    }

    /// The raw flags portion of the entry.
    pub const fn flags(&self) -> u64 {
        self.0 & !PHYS_ADDR_MASK
    }

    /// Whether the entry is present.
    pub const fn is_present(&self) -> bool {
        self.0 & FLAG_PRESENT != 0
    }

    /// Sets the given flags, keeping the address unchanged.
    pub fn set_flags(&mut self, flags: u64) {
        self.0 |= flags & !PHYS_ADDR_MASK;
    }

    /// Clears the given flags, keeping the address unchanged.
    pub fn unset_flags(&mut self, flags: u64) {
        self.0 &= !(flags & !PHYS_ADDR_MASK);
    }
}

/// One 4 KiB page table with 512 entries, naturally 4 KiB aligned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C, align(4096))]
pub struct PageTable {
    /// Entries indexed by the 9 address bits of each level.
    pub entries: [PageTableEntry; 512],
}

impl PageTable {
    /// A table with every entry empty.
    pub const EMPTY: Self = Self {
        entries: [PageTableEntry::EMPTY; 512],
    };

    /// Creates an empty table.
    pub const fn new() -> Self {
        Self::EMPTY
    }
}

impl Default for PageTable {
    fn default() -> Self {
        Self::new()
    }
}

/// Builds the first-stage identity mapping used to activate paging:
/// PML4[0] points at `pdpt`, and PDPT[0] is a present, writable 1 GiB
/// huge page covering physical addresses `0..1 GiB`, so virtual and
/// physical addresses agree across all of guest RAM. The kernel keeps
/// running on its linked (physical) addresses across the CR3 switch.
/// Later slices replace parts of this with finer-grained and
/// higher-half mappings.
pub fn build_identity_huge_tables(pml4: &mut PageTable, pdpt: &mut PageTable) {
    let pdpt_phys = core::ptr::from_ref(pdpt) as u64;
    pml4.entries[0] = PageTableEntry::new(pdpt_phys, FLAG_PRESENT | FLAG_WRITABLE);
    pdpt.entries[0] = PageTableEntry::new(0, FLAG_PRESENT | FLAG_WRITABLE | FLAG_HUGE_PAGE);
}

/// Splits a virtual address into its four 9-bit level indices
/// (PML4, PDPT, PD, PT).
pub const fn split_virtual_address(addr: u64) -> (usize, usize, usize, usize) {
    (
        ((addr >> 39) & 0x1ff) as usize,
        ((addr >> 30) & 0x1ff) as usize,
        ((addr >> 21) & 0x1ff) as usize,
        ((addr >> 12) & 0x1ff) as usize,
    )
}

/// Whether `addr` is in canonical form for four-level paging
/// (bits 63..48 all equal bit 47).
pub const fn is_canonical(addr: u64) -> bool {
    let sign_extension = ((addr >> 47) & 1) * 0xffff_0000_0000_0000;
    (addr >> 48) == (sign_extension >> 48)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_masks_the_address_to_frame_granularity() {
        let entry = PageTableEntry::new(0x10_0123, FLAG_PRESENT | FLAG_WRITABLE);
        assert_eq!(entry.addr(), 0x10_0000);
        assert!(entry.is_present());
        assert_eq!(entry.flags(), FLAG_PRESENT | FLAG_WRITABLE);
    }

    #[test]
    fn flags_can_be_toggled_without_touching_the_address() {
        let mut entry = PageTableEntry::new(0x20_0000, FLAG_PRESENT);
        entry.set_flags(FLAG_NO_EXECUTE | FLAG_USER);
        assert_eq!(entry.addr(), 0x20_0000);
        assert_eq!(entry.flags(), FLAG_PRESENT | FLAG_NO_EXECUTE | FLAG_USER);
        entry.unset_flags(FLAG_USER);
        assert_eq!(entry.flags(), FLAG_PRESENT | FLAG_NO_EXECUTE);
        assert!(entry.is_present());
    }

    #[test]
    fn empty_table_is_zeroed_and_page_aligned() {
        let table = PageTable::new();
        assert!(table.entries.iter().all(|e| *e == PageTableEntry::EMPTY));
        assert_eq!(core::mem::align_of::<PageTable>(), 4096);
        assert_eq!(core::mem::size_of::<PageTable>(), 4096);
    }

    #[test]
    fn address_splitting_matches_the_four_level_layout() {
        // 0xffff_8000_0000_0000 is the first higher-half address:
        // PML4 index 256, everything else 0.
        assert_eq!(split_virtual_address(0xffff_8000_0000_0000), (256, 0, 0, 0));
        assert_eq!(split_virtual_address(0x10_0000), (0, 0, 0, 0x100));
        // Bits 12..21 (PT index) and 30..39 (PDPT index) both full.
        let addr = (1u64 << 39) - 4096;
        assert_eq!(split_virtual_address(addr), (0, 511, 511, 511));
    }

    #[test]
    fn identity_huge_tables_cover_the_first_gib() {
        let mut pml4 = PageTable::new();
        let mut pdpt = PageTable::new();
        build_identity_huge_tables(&mut pml4, &mut pdpt);
        let pdpt_addr = core::ptr::from_ref(&pdpt) as u64;
        assert_eq!(pml4.entries[0].addr(), pdpt_addr & PHYS_ADDR_MASK);
        assert_eq!(pml4.entries[0].flags(), FLAG_PRESENT | FLAG_WRITABLE);
        assert_eq!(pdpt.entries[0].addr(), 0);
        assert_eq!(
            pdpt.entries[0].flags(),
            FLAG_PRESENT | FLAG_WRITABLE | FLAG_HUGE_PAGE
        );
        assert!(!pdpt.entries[1].is_present());
    }

    #[test]
    fn canonical_addresses_are_classified() {
        assert!(is_canonical(0x0000_7fff_ffff_ffff));
        assert!(!is_canonical(0x0000_8000_0000_0000));
        assert!(is_canonical(0xffff_8000_0000_0000));
        assert!(!is_canonical(0x7fff_ffff_ffff_ffff));
        assert!(is_canonical(0xffff_ffff_ffff_ffff));
        assert!(is_canonical(0));
    }
}
