// SPDX-License-Identifier: GPL-2.0-only
#![no_std]
#![no_main]

use core::fmt::Write as _;
use core::ptr::NonNull;

use evoflix_abi::{
    BOOT_INFO_SIZE, BootInfo, FIRMWARE_TABLE_ENTRY_SIZE, FRAMEBUFFER_PIXEL_FORMAT_NONE,
    FirmwareTableEntry, FramebufferInfo, MEMORY_MAP_ENTRY_SIZE, MemoryMapEntry,
};
use evoflix_bootloader::elf::{ParsedElf, parse as parse_elf, segment_pages};
use evoflix_bootloader::memory_map::{kind_from_uefi_type, pixel_format_from_uefi};
use evoflix_bootloader::{BOOTLOADER_READY_LINE, BOOTLOADER_UEFI_LINE, EXPECTED_ABI_VERSION};
use uefi::boot::{AllocateType, MemoryType};
use uefi::mem::memory_map::MemoryMap as _;
use uefi::prelude::*;
use uefi::proto::console::gop::GraphicsOutput;
use uefi::proto::media::file::{File as _, FileAttribute, FileInfo, FileMode};

/// Upper bound accepted for the kernel ELF file.
const MAX_KERNEL_BYTES: usize = 64 * 1024 * 1024;

// `#[entry]` expands to an `efi_main` shim and internal table setup; all
// EvoFlix bootloader logic lives in `bootloader_main` under `unsafe_code = "deny"`.
#[allow(unsafe_code)]
#[entry]
fn main() -> Status {
    bootloader_main()
}

fn bootloader_main() -> Status {
    write_uefi_console();
    write_com1_serial();
    if let Err(message) = load_and_handoff() {
        fail(message);
    }
    // Unreachable in practice: a successful handoff jumps to the kernel.
    halt_safely()
}

fn write_uefi_console() {
    system::with_stdout(|stdout| {
        let _ = writeln!(stdout, "{BOOTLOADER_READY_LINE}");
        let _ = writeln!(
            stdout,
            "{BOOTLOADER_UEFI_LINE} (ABI v{EXPECTED_ABI_VERSION})"
        );
    });
}

fn write_com1_serial() {
    direct_serial_write(BOOTLOADER_READY_LINE);
    direct_serial_write("\r\n");
}

/// Reports a fatal boot error on every console still available, then halts.
fn fail(message: &'static str) -> ! {
    system::with_stdout(|stdout| {
        let _ = writeln!(stdout, "EVOFLIX_BOOTLOADER_PANIC: {message}");
    });
    direct_serial_write("EVOFLIX_BOOTLOADER_PANIC: ");
    direct_serial_write(message);
    direct_serial_write("\r\n");
    halt_safely()
}

/// Loads `evoflix/kernel.elf` from the ESP into a pool buffer.
/// The caller owns the buffer and frees it after copying segments out.
#[allow(unsafe_code)]
fn load_kernel_image() -> Result<(NonNull<u8>, usize), &'static str> {
    // 8-byte aligned backing for `FileInfo` queries.
    #[repr(align(8))]
    struct AlignedBuffer([u8; 512]);

    let mut fs = boot::get_image_file_system(boot::image_handle())
        .map_err(|_| "failed to open the ESP filesystem")?;
    let mut root = fs
        .open_volume()
        .map_err(|_| "failed to open the ESP volume")?;
    let handle = root
        .open(
            cstr16!(r"\evoflix\kernel.elf"),
            FileMode::Read,
            FileAttribute::empty(),
        )
        .map_err(|_| "evoflix/kernel.elf not found on the ESP")?;
    let mut file = handle
        .into_regular_file()
        .ok_or("evoflix/kernel.elf is not a regular file")?;

    let mut info_buffer = AlignedBuffer([0; 512]);
    let file_size = file
        .get_info::<FileInfo>(&mut info_buffer.0)
        .map_err(|_| "failed to stat evoflix/kernel.elf")?
        .file_size();
    let file_size = usize::try_from(file_size).map_err(|_| "evoflix/kernel.elf is too large")?;
    if file_size == 0 || file_size > MAX_KERNEL_BYTES {
        return Err("evoflix/kernel.elf has an unacceptable size");
    }

    let buffer = boot::allocate_pool(MemoryType::LOADER_DATA, file_size)
        .map_err(|_| "failed to allocate a buffer for the kernel image")?;
    // SAFETY: `buffer` is a fresh pool allocation of `file_size` bytes,
    // exclusively owned here; the slice never outlives this function.
    let slice = unsafe { core::slice::from_raw_parts_mut(buffer.as_ptr(), file_size) };

    let mut read_total = 0usize;
    while read_total < file_size {
        let read = file
            .read(&mut slice[read_total..])
            .map_err(|_| "failed to read evoflix/kernel.elf")?;
        if read == 0 {
            break;
        }
        read_total += read;
    }
    if read_total != file_size {
        return Err("evoflix/kernel.elf was truncated while reading");
    }
    Ok((buffer, file_size))
}

/// Copies each PT_LOAD segment of the parsed kernel into pages allocated
/// at the segment's load address, zero-filling the memsz tail.
#[allow(unsafe_code)]
fn load_kernel_segments(image: &[u8], elf: &ParsedElf) -> Result<(), &'static str> {
    for segment in elf.load_segments() {
        let (base, pages) = segment_pages(segment).ok_or("kernel segment placement overflows")?;
        let allocation =
            boot::allocate_pages(AllocateType::Address(base), MemoryType::LOADER_CODE, pages)
                .map_err(|_| "failed to allocate pages for a kernel segment")?;
        let offset_in_pages = (segment.vaddr - base) as usize;
        let memsz = usize::try_from(segment.memsz).map_err(|_| "kernel segment is too large")?;
        // SAFETY: the allocation covers [base, base + pages*4096), which
        // contains [vaddr, vaddr+memsz) by `segment_pages` construction;
        // the pages are exclusively ours until the kernel takes over.
        let dest = unsafe {
            core::slice::from_raw_parts_mut(allocation.as_ptr().add(offset_in_pages), memsz)
        };
        dest.fill(0);
        let start =
            usize::try_from(segment.offset).map_err(|_| "kernel segment offset is too large")?;
        let end = start
            .checked_add(
                usize::try_from(segment.filesz).map_err(|_| "kernel segment is too large")?,
            )
            .ok_or("kernel segment range overflows")?;
        let source = image
            .get(start..end)
            .ok_or("kernel segment extends past the kernel file")?;
        dest[..source.len()].copy_from_slice(source);
    }
    Ok(())
}

/// Reads the current GOP mode into a `FramebufferInfo` value. Returns the
/// absent framebuffer when no usable parallel mode is available. The GOP
/// protocol is dropped before this function returns.
fn collect_framebuffer() -> FramebufferInfo {
    let mut framebuffer = FramebufferInfo::new();
    let Ok(handle) = boot::get_handle_for_protocol::<GraphicsOutput>() else {
        return framebuffer;
    };
    let Ok(mut gop) = boot::open_protocol_exclusive::<GraphicsOutput>(handle) else {
        return framebuffer;
    };
    let info = gop.current_mode_info();
    // PixelFormat is repr(u32); the conversion (value-layout to
    // memory-layout names) lives in the bootloader lib and is tested.
    let pixel_format = pixel_format_from_uefi(info.pixel_format() as u32);
    if pixel_format == FRAMEBUFFER_PIXEL_FORMAT_NONE {
        return framebuffer;
    }
    let (width, height) = info.resolution();
    let Ok(width) = u32::try_from(width) else {
        return framebuffer;
    };
    let Ok(height) = u32::try_from(height) else {
        return framebuffer;
    };
    let Ok(stride_bytes) = u32::try_from(info.stride() * 4) else {
        return framebuffer;
    };
    let mut buffer = gop.frame_buffer();
    let base = buffer.as_mut_ptr() as u64;
    if base == 0 {
        return framebuffer;
    }
    framebuffer.phys_addr = base;
    framebuffer.width_px = width;
    framebuffer.height_px = height;
    framebuffer.stride_bytes = stride_bytes;
    framebuffer.pixel_format = pixel_format;
    framebuffer.bytes_per_pixel = 4;
    framebuffer
}

/// Number of UEFI configuration-table entries (firmware tables).
#[allow(unsafe_code)]
fn firmware_table_count() -> usize {
    // SAFETY: `system_table_raw` returns the firmware system table the
    // entry shim installed; reading the count field is plain data access.
    unsafe {
        uefi::table::system_table_raw().map_or(0, |table| {
            (*table.as_ptr()).number_of_configuration_table_entries
        })
    }
}

/// Copies configuration-table entries into `dest` as ABI descriptors and
/// returns how many were written. Entries with a null table pointer or a
/// zero truncated signature are skipped. The signature is the first eight
/// bytes of the table GUID in UEFI memory layout (little-endian fields),
/// matching `FirmwareTableEntry::signature` byte order on the kernel side.
#[allow(unsafe_code)]
fn collect_firmware_tables(dest: &mut [FirmwareTableEntry]) -> usize {
    // SAFETY: as in `firmware_table_count`; the configuration table array
    // is firmware-owned read-only data for the lifetime of boot services.
    unsafe {
        let Some(system_table) = uefi::table::system_table_raw() else {
            return 0;
        };
        let system_table = &*system_table.as_ptr();
        let entries = system_table.configuration_table;
        if entries.is_null() {
            return 0;
        }
        let mut written = 0usize;
        let total = system_table
            .number_of_configuration_table_entries
            .min(dest.len());
        for index in 0..total {
            let entry = &*entries.add(index);
            let guid_bytes = entry.vendor_guid.to_bytes();
            let mut signature = [0u8; 8];
            signature.copy_from_slice(&guid_bytes[..8]);
            let signature = u64::from_le_bytes(signature);
            let phys_addr = entry.vendor_table as u64;
            if signature == 0 || phys_addr == 0 {
                continue;
            }
            let mut descriptor = FirmwareTableEntry::new();
            descriptor.signature = signature;
            descriptor.phys_addr = phys_addr;
            dest[written] = descriptor;
            written += 1;
        }
        written
    }
}

/// Allocates `bytes` from the UEFI pool as `LOADER_DATA` (which becomes
/// preserved `BOOT_INFO` memory in the handoff map).
fn allocate_handoff_buffer(bytes: usize) -> Result<NonNull<u8>, &'static str> {
    boot::allocate_pool(MemoryType::LOADER_DATA, bytes)
        .map_err(|_| "failed to allocate handoff memory")
}

/// The full boot path: load the kernel, build `BootInfo`, exit boot
/// services, and jump to the kernel entry point. Returns only on error;
/// a successful handoff never returns.
#[allow(unsafe_code)]
fn load_and_handoff() -> Result<(), &'static str> {
    let (kernel_buffer, kernel_size) = load_kernel_image()?;
    // SAFETY: `kernel_buffer` is the pool allocation filled by
    // `load_kernel_image`; it stays valid and exclusively ours below.
    let kernel_image = unsafe { core::slice::from_raw_parts(kernel_buffer.as_ptr(), kernel_size) };
    let elf = parse_elf(kernel_image).map_err(|_| "kernel ELF validation failed")?;
    load_kernel_segments(kernel_image, &elf)?;
    // The file bytes are copied out; release the staging buffer.
    // SAFETY: `kernel_buffer` came from `allocate_pool` and the copy
    // above is complete; nothing references it afterwards.
    let _ = unsafe { boot::free_pool(kernel_buffer) };

    // Everything still touching protocols happens before exiting.
    let framebuffer = collect_framebuffer();
    let firmware_capacity = firmware_table_count();

    let firmware_buffer = if firmware_capacity > 0 {
        let bytes = firmware_capacity
            .checked_mul(FIRMWARE_TABLE_ENTRY_SIZE as usize)
            .ok_or("firmware table description overflows")?;
        Some(allocate_handoff_buffer(bytes)?)
    } else {
        None
    };
    let firmware_written = match firmware_buffer {
        Some(ptr) => {
            // SAFETY: fresh pool allocation of exactly `dest` capacity.
            let dest = unsafe {
                core::slice::from_raw_parts_mut(
                    ptr.as_ptr() as *mut FirmwareTableEntry,
                    firmware_capacity,
                )
            };
            collect_firmware_tables(dest)
        }
        None => 0,
    };

    let boot_info_buffer = allocate_handoff_buffer(BOOT_INFO_SIZE as usize)?;
    let memory_map_capacity = {
        let preliminary = boot::memory_map(MemoryType::LOADER_DATA)
            .map_err(|_| "failed to read the preliminary memory map")?;
        preliminary
            .len()
            .checked_add(64)
            .ok_or("memory map capacity overflows")?
    };
    let memory_map_bytes = memory_map_capacity
        .checked_mul(MEMORY_MAP_ENTRY_SIZE as usize)
        .ok_or("memory map description overflows")?;
    let memory_map_buffer = allocate_handoff_buffer(memory_map_bytes)?;

    let mut boot_info = BootInfo::new();
    boot_info.memory_map_phys_addr = memory_map_buffer.as_ptr() as u64;
    boot_info.memory_map_entry_size = MEMORY_MAP_ENTRY_SIZE;
    // `memory_map_entry_count` is filled in after the final map is known.
    boot_info.framebuffer = framebuffer;
    if firmware_written > 0 {
        if let Some(ptr) = firmware_buffer {
            boot_info.firmware_tables.tables_phys_addr = ptr.as_ptr() as u64;
        }
        boot_info.firmware_tables.entry_count =
            u32::try_from(firmware_written).map_err(|_| "too many firmware tables")?;
        boot_info.firmware_tables.entry_size = FIRMWARE_TABLE_ENTRY_SIZE;
    }
    // SAFETY: fresh pool allocation of exactly `size_of::<BootInfo>()`.
    unsafe {
        (boot_info_buffer.as_ptr() as *mut BootInfo).write(boot_info);
    }

    // All boot-services protocol references are dropped by now. This
    // call never returns an error path we can recover from (failure
    // resets the machine inside the uefi crate).
    // SAFETY: no protocol references remain, the pool allocator will not
    // be used again, and the allocations above are plain memory the
    // kernel inherits through the handoff map.
    let final_map = unsafe { boot::exit_boot_services(None) };

    // ---- No UEFI calls beyond this point. ----

    // SAFETY: fresh pool allocation of `memory_map_capacity` entries.
    let dest_map = unsafe {
        core::slice::from_raw_parts_mut(
            memory_map_buffer.as_ptr() as *mut MemoryMapEntry,
            memory_map_capacity,
        )
    };
    let mut written = 0usize;
    for descriptor in final_map.entries() {
        if written >= memory_map_capacity {
            direct_serial_write("EVOFLIX_BOOTLOADER_PANIC: final memory map exceeds capacity\r\n");
            halt_safely();
        }
        let mut entry = MemoryMapEntry::new();
        entry.kind = kind_from_uefi_type(descriptor.ty.0);
        entry.phys_addr = descriptor.phys_start;
        entry.phys_size = descriptor.page_count.checked_mul(4096).unwrap_or(0);
        dest_map[written] = entry;
        written += 1;
    }
    // The owned map's backing buffer is part of the handoff map itself;
    // forgetting it avoids any drop path touching firmware state.
    core::mem::forget(final_map);

    // SAFETY: the pool allocation holds the `BootInfo` we wrote above;
    // single-threaded, and no references to it exist yet.
    let stored = unsafe { &mut *(boot_info_buffer.as_ptr() as *mut BootInfo) };
    stored.memory_map_entry_count = u32::try_from(written).unwrap_or(u32::MAX);
    if stored.validate().is_err() {
        direct_serial_write("EVOFLIX_BOOTLOADER_PANIC: produced BootInfo failed validation\r\n");
        halt_safely();
    }

    direct_serial_write("EvoFlix bootloader: jumping to kernel\r\n");
    jump_to_kernel(elf.entry_point, boot_info_buffer.as_ptr() as u64)
}

/// Calls the kernel entry point loaded from the ELF header and never
/// returns. The entry follows the System V AMD64 convention for its
/// first argument (RDI), matching `extern "C" fn(u64) -> !`.
#[allow(unsafe_code)]
fn jump_to_kernel(entry_point: u64, boot_info_phys: u64) -> ! {
    type KernelEntry = unsafe extern "C" fn(u64) -> !;
    // SAFETY: `entry_point` was validated by the ELF parser and points at
    // the kernel's `_start`, loaded by `load_kernel_segments`. The call
    // never returns by the entry contract.
    let entry: KernelEntry = unsafe { core::mem::transmute(entry_point as *const ()) };
    // SAFETY: see above; `boot_info_phys` is the pool allocation holding
    // the validated `BootInfo` written by `load_and_handoff`.
    unsafe { entry(boot_info_phys) }
}

#[cfg(target_arch = "x86_64")]
#[allow(unsafe_code)]
fn outb(port: u16, value: u8) {
    // SAFETY: only the fixed COM1 ports below are passed.
    unsafe {
        core::arch::asm!(
            "out dx, al",
            in("dx") port,
            in("al") value,
            options(nomem, nostack, preserves_flags),
        );
    }
}

#[cfg(target_arch = "x86_64")]
#[allow(unsafe_code)]
fn inb(port: u16) -> u8 {
    let value: u8;
    // SAFETY: only the fixed COM1 ports below are passed.
    unsafe {
        core::arch::asm!(
            "in al, dx",
            in("dx") port,
            out("al") value,
            options(nomem, nostack, preserves_flags),
        );
    }
    value
}

#[cfg(not(target_arch = "x86_64"))]
fn outb(_port: u16, _value: u8) {}

#[cfg(not(target_arch = "x86_64"))]
fn inb(_port: u16) -> u8 {
    0
}

/// Writes directly to COM1. Safe to call before and after
/// `ExitBootServices` because it touches no firmware services.
fn direct_serial_write(text: &str) {
    const COM1: u16 = 0x3f8;
    for byte in text.bytes() {
        loop {
            if inb(COM1 + 5) & 0x20 != 0 {
                break;
            }
        }
        outb(COM1, byte);
    }
}

/// Terminal halt that works in every boot-services state: spin here.
fn halt_safely() -> ! {
    loop {
        core::hint::spin_loop();
    }
}

// Excluded from test builds: the test harness links std, which provides
// its own panic implementation and would collide with this handler.
#[cfg(not(test))]
#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    direct_serial_write("EVOFLIX_BOOTLOADER_PANIC\r\n");
    halt_safely()
}
