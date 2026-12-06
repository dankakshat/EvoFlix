// SPDX-License-Identifier: GPL-2.0-only
//! Conversion from UEFI memory types to EvoFlix `BootInfo` memory-map kinds.
//!
//! Unknown or unexpected UEFI types always become reserved memory, never
//! usable RAM: the kernel only allocates from entries the bootloader
//! positively classified as conventional memory.

use evoflix_abi::{
    FRAMEBUFFER_PIXEL_FORMAT_BGRX8888, FRAMEBUFFER_PIXEL_FORMAT_NONE,
    FRAMEBUFFER_PIXEL_FORMAT_RGBX8888, MEMORY_KIND_BOOT_INFO, MEMORY_KIND_FIRMWARE_TABLES,
    MEMORY_KIND_IMAGE, MEMORY_KIND_MMIO, MEMORY_KIND_RESERVED, MEMORY_KIND_USABLE,
};

/// Maps a raw UEFI `MemoryType` value (EFI_MEMORY_TYPE in the UEFI spec)
/// to an `evoflix_abi::MEMORY_KIND_*` value for `BootInfo`.
pub fn kind_from_uefi_type(raw: u32) -> u32 {
    match raw {
        // LoaderCode: images we loaded (the kernel ELF segments).
        1 => MEMORY_KIND_IMAGE,
        // LoaderData: pool allocations made by this bootloader, including
        // the BootInfo structures and descriptor arrays themselves.
        2 => MEMORY_KIND_BOOT_INFO,
        // ConventionalMemory: the only memory the kernel may allocate.
        7 => MEMORY_KIND_USABLE,
        // AcpiReclaimMemory / AcpiMemoryNVS: firmware tables live here.
        9 | 10 => MEMORY_KIND_FIRMWARE_TABLES,
        // MemoryMappedIO / MemoryMappedIOPortSpace.
        11 | 12 => MEMORY_KIND_MMIO,
        // Everything else (reserved, boot/runtime services, unusable,
        // PAL, persistent, unaccepted, OEM/OS ranges, and values this
        // version does not know) is preserved, never allocated.
        _ => MEMORY_KIND_RESERVED,
    }
}

/// Maps a raw UEFI GOP `PixelFormat` value to an
/// `evoflix_abi::FRAMEBUFFER_PIXEL_FORMAT_*` value.
///
/// UEFI names formats by the order of components in the 32-bit pixel
/// *value* (most-significant byte first): `PixelRedGreenBlueReserved`
/// is `reserved, red, green, blue` in the value, which little-endian
/// memory stores as blue, green, red, reserved. The EvoFlix ABI names
/// formats by *memory byte order*, so the mapping is swapped relative
/// to the names. Bitmask and BltOnly modes have no linear-framebuffer
/// layout the kernel can use and become "absent" (`NONE`).
pub fn pixel_format_from_uefi(raw: u32) -> u32 {
    match raw {
        // PixelRedGreenBlueReserved_8BitPerColor (0) -> memory B,G,R,X.
        0 => FRAMEBUFFER_PIXEL_FORMAT_BGRX8888,
        // PixelBlueGreenRedReserved_8BitPerColor (1) -> memory R,G,B,X.
        1 => FRAMEBUFFER_PIXEL_FORMAT_RGBX8888,
        _ => FRAMEBUFFER_PIXEL_FORMAT_NONE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conventional_memory_is_usable() {
        assert_eq!(kind_from_uefi_type(7), MEMORY_KIND_USABLE);
    }

    #[test]
    fn loader_regions_become_image_and_boot_info() {
        assert_eq!(kind_from_uefi_type(1), MEMORY_KIND_IMAGE);
        assert_eq!(kind_from_uefi_type(2), MEMORY_KIND_BOOT_INFO);
    }

    #[test]
    fn acpi_and_mmio_regions_are_preserved() {
        assert_eq!(kind_from_uefi_type(9), MEMORY_KIND_FIRMWARE_TABLES);
        assert_eq!(kind_from_uefi_type(10), MEMORY_KIND_FIRMWARE_TABLES);
        assert_eq!(kind_from_uefi_type(11), MEMORY_KIND_MMIO);
        assert_eq!(kind_from_uefi_type(12), MEMORY_KIND_MMIO);
    }

    #[test]
    fn uefi_pixel_formats_map_by_memory_byte_order() {
        // UEFI value-layout names, translated to EvoFlix memory-layout names.
        assert_eq!(pixel_format_from_uefi(0), FRAMEBUFFER_PIXEL_FORMAT_BGRX8888);
        assert_eq!(pixel_format_from_uefi(1), FRAMEBUFFER_PIXEL_FORMAT_RGBX8888);
        // Bitmask, BltOnly, and unknown values are not usable framebuffers.
        assert_eq!(pixel_format_from_uefi(2), FRAMEBUFFER_PIXEL_FORMAT_NONE);
        assert_eq!(pixel_format_from_uefi(3), FRAMEBUFFER_PIXEL_FORMAT_NONE);
        assert_eq!(
            pixel_format_from_uefi(u32::MAX),
            FRAMEBUFFER_PIXEL_FORMAT_NONE
        );
    }

    #[test]
    fn everything_else_is_reserved() {
        for raw in [0, 3, 4, 5, 6, 8, 13, 14, 15, 16, 0x7000_0000, u32::MAX] {
            assert_eq!(kind_from_uefi_type(raw), MEMORY_KIND_RESERVED, "raw={raw}");
        }
    }
}
