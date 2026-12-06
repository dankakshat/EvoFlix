// SPDX-License-Identifier: GPL-2.0-only
//! Kernel entry path: take the physical `BootInfo` address handed over
//! by the bootloader, copy and validate it, bring up the frame
//! allocator, and report over COM1.
//!
//! This is the one place in the kernel that touches handed-over physical
//! memory through raw addresses. The bootloader leaves the firmware
//! identity map in place, so physical addresses are directly readable
//! here; the paging slice will replace that assumption with the
//! kernel's own page tables.

use core::fmt::Write as _;

use evoflix_abi::{BootInfo, MEMORY_KIND_USABLE, MemoryMapEntry};

use crate::arch;
use crate::frame_allocator::{FrameAllocator, PAGE_SIZE};
use crate::heap::KERNEL_HEAP;
use crate::paging::{self, PageTable};
use crate::serial::{self, SerialWriter};

/// Maximum memory-map entries the kernel copies during early boot.
/// Entries beyond this are a handoff error, not silently dropped data.
pub const MAX_MEMORY_MAP_ENTRIES: u32 = 256;
/// Maximum usable regions forwarded to the frame allocator.
pub const MAX_USABLE_REGIONS: usize = 64;
/// Marker line for boot smoke tests and CI log assertions.
pub const KERNEL_ALIVE_LINE: &str = "EVOFLIX_KERNEL_ALIVE";

/// Bitmap backing store for the frame allocator (1024 words = 65,536
/// frames = 256 MiB of physical address space from the lowest usable
/// frame). Lives in `.bss`; only touched through `init_frame_allocator`.
static mut FRAME_BITMAP: [u64; 1024] = [0; 1024];

/// Copies the handed-over `BootInfo` out of physical memory.
///
/// # Safety (at the call site)
///
/// `phys_addr` must point at the bootloader's `BootInfo` allocation in
/// the identity-mapped memory the bootloader handed over. The caller
/// checks non-zero and 8-byte alignment before calling; the copy itself
/// is unaligned-safe, and the result is validated before any field is
/// trusted.
#[allow(unsafe_code)]
fn copy_boot_info(phys_addr: u64) -> BootInfo {
    // SAFETY: see the function-level contract above. `read_unaligned`
    // copies the fixed-size structure without assuming alignment.
    unsafe { core::ptr::read_unaligned(phys_addr as *const BootInfo) }
}

/// Reads one memory-map entry from the handed-over array at `index`,
/// using the stride the bootloader recorded.
///
/// # Safety (at the call site)
///
/// `base`, `index`, and `stride` must describe the bootloader's
/// memory-map array in identity-mapped memory, as validated by
/// `BootInfo::validate` plus the caller's count bound.
#[allow(unsafe_code)]
fn read_memory_map_entry(base: u64, index: u32, stride: u32) -> MemoryMapEntry {
    let offset = u64::from(index) * u64::from(stride);
    let addr = base + offset;
    // SAFETY: see the function-level contract above.
    unsafe { core::ptr::read_unaligned(addr as *const MemoryMapEntry) }
}

/// Builds the frame allocator over the static bitmap.
///
/// # Safety (at the call site)
///
/// Single-threaded early boot: no other code touches `FRAME_BITMAP`.
#[allow(unsafe_code)]
fn init_frame_allocator(regions: &[(u64, u64)]) -> FrameAllocator<'static> {
    // SAFETY: taking the pointer with `addr_of_mut!` avoids creating a
    // reference to the static mut; the returned slice is only ever
    // accessed through the single allocator returned here.
    let bitmap = unsafe { &mut *core::ptr::addr_of_mut!(FRAME_BITMAP) };
    FrameAllocator::new(bitmap, regions)
}

fn serial_line(text: &str) {
    let mut writer = SerialWriter;
    let _ = writeln!(writer, "{text}");
}

fn serial_write_hex(mut writer: SerialWriter, label: &str, value: u64) {
    let _ = write!(writer, "{label}0x{value:016x}\r\n");
}

/// Kernel entry. `boot_info_phys` is the physical address of the
/// bootloader's versioned `BootInfo`; this function never returns.
pub fn kernel_main(boot_info_phys: u64) -> ! {
    serial::init();
    serial_line("EvoFlix kernel starting");
    serial_line(KERNEL_ALIVE_LINE);

    if boot_info_phys == 0 || boot_info_phys % 8 != 0 {
        serial_line("EVOFLIX_KERNEL_PANIC: misaligned or null BootInfo address");
        serial::halt();
    }

    let boot_info = copy_boot_info(boot_info_phys);
    if let Err(error) = boot_info.validate() {
        let mut writer = SerialWriter;
        let _ = writeln!(writer, "EVOFLIX_KERNEL_PANIC: invalid BootInfo: {error:?}");
        serial::halt();
    }

    if boot_info.memory_map_entry_count > MAX_MEMORY_MAP_ENTRIES {
        serial_line("EVOFLIX_KERNEL_PANIC: memory map larger than early-boot bound");
        serial::halt();
    }

    let mut regions = [(0u64, 0u64); MAX_USABLE_REGIONS];
    let mut region_count = 0usize;
    let mut invalid_entries = 0u32;
    for index in 0..boot_info.memory_map_entry_count {
        let entry = read_memory_map_entry(
            boot_info.memory_map_phys_addr,
            index,
            boot_info.memory_map_entry_size,
        );
        if entry.validate().is_err() {
            invalid_entries += 1;
            continue;
        }
        if entry.kind == MEMORY_KIND_USABLE {
            if region_count == MAX_USABLE_REGIONS {
                serial_line("EVOFLIX_KERNEL_PANIC: too many usable regions");
                serial::halt();
            }
            regions[region_count] = (entry.phys_addr, entry.phys_size);
            region_count += 1;
        }
    }

    let mut writer = SerialWriter;
    let _ = writeln!(
        writer,
        "EvoFlix kernel: {} memory-map entries, {invalid_entries} invalid entries skipped",
        boot_info.memory_map_entry_count
    );

    let mut allocator = init_frame_allocator(&regions[..region_count]);
    let _ = writeln!(
        writer,
        "EvoFlix kernel: frame allocator covers {} frames, {} free",
        allocator.frame_count(),
        allocator.free_frame_count()
    );

    match allocator.allocate() {
        Some(frame) => {
            serial_write_hex(writer, "EvoFlix kernel: first allocated frame ", frame);
            // Prove the frame is really ours to write: stamp it and read
            // the stamp back through the identity mapping.
            #[allow(unsafe_code)]
            let stamp_ok = unsafe {
                let ptr = frame as *mut u64;
                core::ptr::write_volatile(ptr, 0xe70f_11ce);
                core::ptr::read_volatile(ptr) == 0xe70f_11ce
            };
            serial_line(if stamp_ok {
                "EvoFlix kernel: allocated frame is writable"
            } else {
                "EVOFLIX_KERNEL_PANIC: allocated frame failed write-back check"
            });
        }
        None => serial_line("EVOFLIX_KERNEL_PANIC: no usable frames in memory map"),
    }

    // Back the early heap with the next frame from the allocator.
    match allocator.allocate() {
        Some(heap_frame) => {
            #[allow(unsafe_code)]
            let region = unsafe {
                core::slice::from_raw_parts_mut(
                    heap_frame as *mut u8,
                    usize::try_from(PAGE_SIZE).unwrap_or(0),
                )
            };
            KERNEL_HEAP.init(region);
            serial_line("EvoFlix kernel: heap initialized (4 KiB bump allocator)");
        }
        None => serial_line("EVOFLIX_KERNEL_PANIC: no frame available for the heap"),
    }

    // Exception self-test: install the IDT, then deliberately take a
    // breakpoint. The handler must report it and resume execution.
    arch::init_exceptions();
    serial_line("EvoFlix kernel: testing exception handling (int3)");
    arch::trigger_breakpoint();
    serial_line("EvoFlix kernel: breakpoint survived");

    // Activate paging with a 1 GiB identity huge-page mapping, so the
    // kernel keeps executing at its link addresses across the CR3
    // switch. Page-table frames come from the frame allocator and are
    // therefore never handed out again.
    serial_line("EvoFlix kernel: activating paging (1 GiB identity map)");
    let (Some(pml4_frame), Some(pdpt_frame)) = (allocator.allocate(), allocator.allocate()) else {
        serial_line("EVOFLIX_KERNEL_PANIC: no frames available for page tables");
        serial::halt();
    };
    let pml4 = page_table_at(pml4_frame);
    let pdpt = page_table_at(pdpt_frame);
    paging::build_identity_huge_tables(pml4, pdpt);
    // SAFETY: the identity map covers the first 1 GiB, which includes
    // this code, the current stack, the tables, and all of guest RAM
    // in the QEMU configuration.
    #[allow(unsafe_code)]
    unsafe {
        arch::load_cr3(pml4_frame);
    }
    serial_line("EvoFlix kernel: paging activated");

    // Move onto a kernel-owned stack (16 contiguous frames) and
    // continue there; the UEFI stack is BootServicesData and must not
    // be relied on once paging is ours.
    let Some(stack_base) = allocator.allocate_contiguous(16) else {
        serial_line("EVOFLIX_KERNEL_PANIC: no contiguous frames for the kernel stack");
        serial::halt();
    };
    let stack_top = stack_base + 16 * PAGE_SIZE;
    switch_to_kernel_stack(stack_top);
}

/// Zeroes the frame at `frame` and lends it out as a page table.
///
/// # Safety (at the call site)
///
/// `frame` must be a frame owned by this kernel (here: freshly
/// allocated by the frame allocator) in identity-mapped memory.
#[allow(unsafe_code)]
fn page_table_at(frame: u64) -> &'static mut PageTable {
    // SAFETY: see the function-level contract above.
    let table = unsafe { &mut *(frame as *mut PageTable) };
    *table = PageTable::new();
    table
}

/// Switches stacks and calls `after_paging_switch`, never returning.
#[allow(unsafe_code)]
fn switch_to_kernel_stack(stack_top: u64) -> ! {
    // SAFETY: `stack_top` is the 16-page-aligned top of 16 frames the
    // frame allocator just handed out; `after_paging_switch` never
    // returns (it halts).
    unsafe { arch::switch_stack_and_call(stack_top, after_paging_switch) }
}

/// Continuation on the kernel-owned stack after the CR3 switch.
extern "C" fn after_paging_switch() -> ! {
    serial_line("EvoFlix kernel: running on kernel stack");
    serial_line("EvoFlix kernel: halting (higher-half paging and scheduler are next)");
    serial::halt();
}
