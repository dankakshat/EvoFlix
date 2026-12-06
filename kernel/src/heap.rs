// SPDX-License-Identifier: GPL-2.0-only
//! Early kernel heap: a bump allocator over frame-allocator memory.
//!
//! This is a deliberately small first heap. Allocation is bump-only
//! (deallocation is a no-op), which is the right shape for boot-time
//! structures that live as long as the kernel. A real free-list or slab
//! allocator replaces it when subsystem memory pressure demands it.
//!
//! `KERNEL_HEAP` is the process-wide instance the binary crate wires
//! as the Rust global allocator; `BumpHeap::new` instances can also be
//! driven directly in host tests.

use core::alloc::{GlobalAlloc, Layout};
use core::ptr::NonNull;
use core::sync::atomic::{AtomicUsize, Ordering};

/// Bump allocator core, usable as a `GlobalAlloc`.
pub struct BumpHeap {
    start: AtomicUsize,
    end: AtomicUsize,
    next: AtomicUsize,
}

impl BumpHeap {
    /// An uninitialized heap that allocates nothing.
    pub const fn new() -> Self {
        Self {
            start: AtomicUsize::new(0),
            end: AtomicUsize::new(0),
            next: AtomicUsize::new(0),
        }
    }

    /// Starts allocating from `region`. The region must stay valid and
    /// exclusively owned by this heap for the kernel's lifetime (in
    /// practice: frames from the frame allocator, never handed out
    /// again).
    pub fn init(&self, region: &mut [u8]) {
        let start = region.as_mut_ptr() as usize;
        self.start.store(start, Ordering::SeqCst);
        self.next.store(start, Ordering::SeqCst);
        self.end.store(start + region.len(), Ordering::SeqCst);
    }

    /// Whether `init` has been called with a non-empty region.
    pub fn is_initialized(&self) -> bool {
        self.end.load(Ordering::SeqCst) > self.start.load(Ordering::SeqCst)
    }

    /// Bytes still available, by the bump cursor (frees are no-ops, so
    /// this only ever decreases).
    pub fn remaining_bytes(&self) -> usize {
        let next = self.next.load(Ordering::SeqCst);
        let end = self.end.load(Ordering::SeqCst);
        end.saturating_sub(next)
    }

    /// Allocates `size` bytes with the given alignment, or returns
    /// `None` without moving the cursor when the heap cannot satisfy it.
    pub fn allocate_bytes(&self, size: usize, align: usize) -> Option<NonNull<u8>> {
        if align == 0 || !align.is_power_of_two() {
            return None;
        }
        let mut next = self.next.load(Ordering::SeqCst);
        loop {
            let aligned = next.checked_add(align - 1)? & !(align - 1);
            let end = aligned.checked_add(size)?;
            if end > self.end.load(Ordering::SeqCst) {
                return None;
            }
            match self
                .next
                .compare_exchange_weak(next, end, Ordering::SeqCst, Ordering::SeqCst)
            {
                Ok(_) => return NonNull::new(aligned as *mut u8),
                Err(current) => next = current,
            }
        }
    }
}

impl Default for BumpHeap {
    fn default() -> Self {
        Self::new()
    }
}

/// The kernel heap instance, initialized from `boot` once the frame
/// allocator owns a frame to back it.
pub static KERNEL_HEAP: BumpHeap = BumpHeap::new();

// The kernel is single-core at this stage and the allocator is only
// reached from kernel context; the atomic cursor keeps the type
// `Sync` without a lock. Interrupts never allocate (the exception
// handler reports over serial without touching the heap).
#[allow(unsafe_code)]
unsafe impl GlobalAlloc for BumpHeap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        match self.allocate_bytes(layout.size(), layout.align()) {
            Some(ptr) => ptr.as_ptr(),
            None => core::ptr::null_mut(),
        }
    }

    unsafe fn dealloc(&self, _ptr: *mut u8, _layout: Layout) {
        // Bump allocator: memory is reclaimed only by resetting the
        // whole heap, which early boot never does.
    }
}

#[cfg(test)]
#[allow(unsafe_code)]
mod tests {
    use super::*;

    #[test]
    fn uninitialized_heap_allocates_nothing() {
        let heap = BumpHeap::new();
        assert!(!heap.is_initialized());
        assert!(heap.allocate_bytes(16, 8).is_none());
    }

    #[test]
    fn allocations_are_sequential_and_aligned() {
        let mut buffer = [0u8; 64];
        let heap = BumpHeap::new();
        heap.init(&mut buffer);
        assert!(heap.is_initialized());
        let first = heap.allocate_bytes(3, 1).unwrap().as_ptr() as usize;
        let second = heap.allocate_bytes(4, 8).unwrap().as_ptr() as usize;
        assert_eq!(second % 8, 0);
        assert!(second >= first + 3);
        assert_eq!(heap.remaining_bytes(), 64 - (second - first) - 4);
    }

    #[test]
    fn allocation_fails_past_the_end_without_moving_the_cursor() {
        let mut buffer = [0u8; 16];
        let heap = BumpHeap::new();
        heap.init(&mut buffer);
        assert!(heap.allocate_bytes(16, 1).is_some());
        let remaining = heap.remaining_bytes();
        assert!(heap.allocate_bytes(1, 1).is_none());
        assert_eq!(heap.remaining_bytes(), remaining);
    }

    #[test]
    fn global_alloc_trait_round_trips_a_small_allocation() {
        let mut buffer = [0u8; 64];
        let heap = BumpHeap::new();
        heap.init(&mut buffer);
        let layout = Layout::from_size_align(8, 8).unwrap();
        // SAFETY: layout is valid and the region is exclusively ours.
        let ptr = unsafe { heap.alloc(layout) };
        assert!(!ptr.is_null());
        assert_eq!(ptr as usize % 8, 0);
        // SAFETY: ptr came from alloc with the same layout.
        unsafe { heap.dealloc(ptr, layout) };
        // Bump semantics: dealloc does not reclaim.
        assert_eq!(heap.remaining_bytes(), 64 - 8);
    }
}
