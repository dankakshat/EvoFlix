// SPDX-License-Identifier: GPL-2.0-only
//! Bitmap physical frame allocator seeded from usable `BootInfo` ranges.
//!
//! Design notes:
//! - Frames are indexed from `base`, the lowest usable address rounded
//!   down to a page. Index 0 corresponds to `base` itself.
//! - The caller supplies the bitmap storage. This keeps the allocator
//!   usable before any heap exists and lets host tests drive it with a
//!   stack buffer. The kernel entry provides a static bitmap; frames
//!   beyond bitmap capacity are simply never handed out.
//! - Only page-aligned, fully-inside sub-ranges of the given regions are
//!   usable. Everything else (kernel image, handoff data, firmware,
//!   MMIO, holes) must already be excluded by the caller's region list —
//!   the kernel entry passes only `MEMORY_KIND_USABLE` entries.

/// Physical page size used by the allocator.
pub const PAGE_SIZE: u64 = 4096;

/// Bitmap frame allocator over a contiguous frame-index range.
pub struct FrameAllocator<'a> {
    bitmap: &'a mut [u64],
    base: u64,
    frame_count: usize,
    free_frames: usize,
}

impl<'a> FrameAllocator<'a> {
    /// Creates an allocator. Every frame starts out used; frames fully
    /// inside `regions` (`(phys_addr, byte_length)` pairs) are freed.
    /// `regions` may be unsorted, overlapping, or unaligned.
    pub fn new(bitmap: &'a mut [u64], regions: &[(u64, u64)]) -> Self {
        let mut base: Option<u64> = None;
        let mut end: u64 = 0;
        for &(start, length) in regions {
            if length == 0 {
                continue;
            }
            let region_base = start & !(PAGE_SIZE - 1);
            let region_end = match start
                .checked_add(length)
                .and_then(|e| e.checked_add(PAGE_SIZE - 1))
            {
                Some(e) => e & !(PAGE_SIZE - 1),
                None => continue,
            };
            base = Some(base.map_or(region_base, |b| b.min(region_base)));
            end = end.max(region_end);
        }

        let Some(base) = base else {
            return Self {
                bitmap,
                base: 0,
                frame_count: 0,
                free_frames: 0,
            };
        };
        let wanted = ((end - base) / PAGE_SIZE) as usize;
        let frame_count = wanted.min(bitmap.len() * 64);

        for word in bitmap.iter_mut() {
            *word = u64::MAX;
        }

        let mut allocator = Self {
            bitmap,
            base,
            frame_count,
            free_frames: 0,
        };
        for &(start, length) in regions {
            if length == 0 {
                continue;
            }
            allocator.free_range(start, length);
        }
        allocator
    }

    fn free_range(&mut self, start: u64, length: u64) {
        let Some(first_addr) = start.checked_add(PAGE_SIZE - 1) else {
            return;
        };
        let first_addr = first_addr & !(PAGE_SIZE - 1);
        let Some(last_end) = start.checked_add(length) else {
            return;
        };
        let last_end = last_end & !(PAGE_SIZE - 1);
        let mut addr = first_addr;
        while addr < last_end {
            if let Some(index) = self.frame_index(addr)
                && self.clear_bit(index)
            {
                self.free_frames += 1;
            }
            let Some(next) = addr.checked_add(PAGE_SIZE) else {
                break;
            };
            addr = next;
        }
    }

    fn frame_index(&self, addr: u64) -> Option<usize> {
        if addr < self.base || !addr.is_multiple_of(PAGE_SIZE) {
            return None;
        }
        let index = (addr - self.base) / PAGE_SIZE;
        let index = usize::try_from(index).ok()?;
        (index < self.frame_count).then_some(index)
    }

    fn clear_bit(&mut self, index: usize) -> bool {
        let word = &mut self.bitmap[index / 64];
        let mask = 1u64 << (index % 64);
        if *word & mask == 0 {
            return false;
        }
        *word &= !mask;
        true
    }

    fn set_bit(&mut self, index: usize) {
        self.bitmap[index / 64] |= 1u64 << (index % 64);
    }

    fn bit_is_set(&self, index: usize) -> bool {
        self.bitmap[index / 64] & (1u64 << (index % 64)) != 0
    }

    /// Total frames covered by this allocator (usable or not).
    pub fn frame_count(&self) -> usize {
        self.frame_count
    }

    /// Frames currently available for allocation.
    pub fn free_frame_count(&self) -> usize {
        self.free_frames
    }

    /// Allocates one frame and returns its physical address.
    pub fn allocate(&mut self) -> Option<u64> {
        for (word_index, word) in self.bitmap.iter().enumerate() {
            let free = !word;
            if free != 0 {
                let bit = free.trailing_zeros() as usize;
                let index = word_index * 64 + bit;
                if index >= self.frame_count {
                    return None;
                }
                self.set_bit(index);
                self.free_frames -= 1;
                return Some(self.base + index as u64 * PAGE_SIZE);
            }
        }
        None
    }

    /// Allocates `count` physically contiguous frames and returns the
    /// base address. Used for page tables and stacks, which must not be
    /// scattered. `None` when no run of that length is free.
    pub fn allocate_contiguous(&mut self, count: usize) -> Option<u64> {
        if count == 0 || count > self.frame_count {
            return None;
        }
        let mut run_start: Option<usize> = None;
        for index in 0..self.frame_count {
            if self.bit_is_set(index) {
                run_start = None;
                continue;
            }
            let start = *run_start.get_or_insert(index);
            if index - start + 1 == count {
                for frame in start..start + count {
                    self.set_bit(frame);
                }
                self.free_frames -= count;
                return Some(self.base + start as u64 * PAGE_SIZE);
            }
        }
        None
    }

    /// Returns a frame previously handed out by `allocate`.
    ///
    /// Returns `false` (and changes nothing) for misaligned addresses,
    /// addresses outside the covered range, and double frees.
    pub fn deallocate(&mut self, addr: u64) -> bool {
        let Some(index) = self.frame_index(addr) else {
            return false;
        };
        if !self.bit_is_set(index) {
            return false;
        }
        self.clear_bit(index);
        self.free_frames += 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocates_sequential_frames_from_a_usable_region() {
        let mut bitmap = [0u64; 4];
        let mut alloc = FrameAllocator::new(&mut bitmap, &[(0x10_0000, 0x3000)]);
        assert_eq!(alloc.free_frame_count(), 3);
        assert_eq!(alloc.allocate(), Some(0x10_0000));
        assert_eq!(alloc.allocate(), Some(0x10_1000));
        assert_eq!(alloc.allocate(), Some(0x10_2000));
        assert_eq!(alloc.allocate(), None);
    }

    #[test]
    fn deallocation_makes_a_frame_reusable() {
        let mut bitmap = [0u64; 4];
        let mut alloc = FrameAllocator::new(&mut bitmap, &[(0x10_0000, 0x2000)]);
        let first = alloc.allocate().unwrap();
        let second = alloc.allocate().unwrap();
        assert!(alloc.deallocate(first));
        assert_eq!(alloc.allocate(), Some(first));
        assert_eq!(alloc.allocate(), None);
        assert!(alloc.deallocate(second));
        assert_eq!(alloc.free_frame_count(), 1);
    }

    #[test]
    fn rejects_double_free_and_foreign_addresses() {
        let mut bitmap = [0u64; 4];
        let mut alloc = FrameAllocator::new(&mut bitmap, &[(0x10_0000, 0x1000)]);
        let frame = alloc.allocate().unwrap();
        assert!(alloc.deallocate(frame));
        assert!(!alloc.deallocate(frame), "double free must be rejected");
        assert!(!alloc.deallocate(0x10_0800), "misaligned must be rejected");
        assert!(
            !alloc.deallocate(0x20_0000),
            "out of range must be rejected"
        );
        assert_eq!(alloc.free_frame_count(), 1);
    }

    #[test]
    fn only_page_aligned_parts_of_regions_are_usable() {
        let mut bitmap = [0u64; 4];
        // [0x100123, +0x3000): fully inside are 0x101000 and 0x102000.
        let mut alloc = FrameAllocator::new(&mut bitmap, &[(0x10_0123, 0x3000)]);
        assert_eq!(alloc.free_frame_count(), 2);
        assert_eq!(alloc.allocate(), Some(0x10_1000));
    }

    #[test]
    fn disjoint_regions_allocate_in_address_order() {
        let mut bitmap = [0u64; 16];
        let mut alloc =
            FrameAllocator::new(&mut bitmap, &[(0x40_0000, 0x1000), (0x10_0000, 0x2000)]);
        assert_eq!(alloc.frame_count(), 0x301);
        assert_eq!(alloc.free_frame_count(), 3);
        assert_eq!(alloc.allocate(), Some(0x10_0000));
        assert_eq!(alloc.allocate(), Some(0x10_1000));
        assert_eq!(alloc.allocate(), Some(0x40_0000));
        assert_eq!(alloc.allocate(), None);
    }

    #[test]
    fn bitmap_capacity_limits_the_covered_range() {
        let mut bitmap = [0u64; 1]; // 64 frames = 256 KiB of coverage
        let alloc = FrameAllocator::new(&mut bitmap, &[(0x10_0000, 0x10_0000)]);
        assert_eq!(alloc.frame_count(), 64);
        assert_eq!(alloc.free_frame_count(), 64);
    }

    #[test]
    fn contiguous_allocation_skips_used_frames() {
        let mut bitmap = [0u64; 4];
        let mut alloc = FrameAllocator::new(&mut bitmap, &[(0x10_0000, 0x8000)]);
        assert_eq!(alloc.allocate(), Some(0x10_0000));
        // Frames 0x101000..0x104000 are still free and contiguous.
        assert_eq!(alloc.allocate_contiguous(3), Some(0x10_1000));
        assert_eq!(alloc.allocate_contiguous(4), Some(0x10_4000));
        assert_eq!(alloc.allocate_contiguous(1), None);
        assert_eq!(alloc.allocate_contiguous(0), None);
    }

    #[test]
    fn contiguous_allocation_fails_without_a_long_enough_run() {
        let mut bitmap = [0u64; 4];
        let mut alloc = FrameAllocator::new(&mut bitmap, &[(0x10_0000, 0x3000)]);
        assert_eq!(alloc.allocate_contiguous(4), None);
        assert_eq!(alloc.free_frame_count(), 3);
    }

    #[test]
    fn empty_region_list_allocates_nothing() {
        let mut bitmap = [0u64; 4];
        let mut alloc = FrameAllocator::new(&mut bitmap, &[]);
        assert_eq!(alloc.allocate(), None);
        assert_eq!(alloc.free_frame_count(), 0);
    }
}
