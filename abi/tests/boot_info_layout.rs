// SPDX-License-Identifier: GPL-2.0-only
//! ABI layout checks exercised through the public crate surface, as an
//! external consumer (the bootloader or the kernel) would see them.

use core::mem::{offset_of, size_of};
use evoflix_abi::{
    BOOT_INFO_SIZE, BOOT_INFO_VERSION, BootInfo, FIRMWARE_TABLE_ENTRY_SIZE, FRAMEBUFFER_INFO_SIZE,
    FirmwareTableEntry, FirmwareTableInfo, FramebufferInfo, MEMORY_KIND_USABLE,
    MEMORY_MAP_ENTRY_SIZE, MemoryMapEntry,
};

#[test]
fn public_sizes_match_the_documented_layout() {
    assert_eq!(size_of::<BootInfo>(), BOOT_INFO_SIZE as usize);
    assert_eq!(size_of::<MemoryMapEntry>(), MEMORY_MAP_ENTRY_SIZE as usize);
    assert_eq!(size_of::<FramebufferInfo>(), FRAMEBUFFER_INFO_SIZE as usize);
    assert_eq!(
        size_of::<FirmwareTableEntry>(),
        FIRMWARE_TABLE_ENTRY_SIZE as usize
    );
}

#[test]
fn public_offsets_match_the_documented_layout() {
    assert_eq!(offset_of!(BootInfo, version), 0);
    assert_eq!(offset_of!(BootInfo, size), 4);
    assert_eq!(offset_of!(BootInfo, memory_map_phys_addr), 8);
    assert_eq!(offset_of!(BootInfo, framebuffer), 24);
    assert_eq!(offset_of!(BootInfo, firmware_tables), 64);
    assert_eq!(offset_of!(FirmwareTableInfo, tables_phys_addr), 8);
}

#[test]
fn a_minimal_handoff_header_validates() {
    let mut boot_info = BootInfo::new();
    assert_eq!(boot_info.version, BOOT_INFO_VERSION);
    assert_eq!(boot_info.size, BOOT_INFO_SIZE);
    assert!(boot_info.framebuffer.is_absent());
    assert!(boot_info.validate().is_ok());

    boot_info.memory_map_phys_addr = 0x3000_0000;
    boot_info.memory_map_entry_count = 1;
    boot_info.memory_map_entry_size = MEMORY_MAP_ENTRY_SIZE;
    assert!(boot_info.validate().is_ok());

    let mut entry = MemoryMapEntry::new();
    entry.kind = MEMORY_KIND_USABLE;
    entry.phys_addr = 0x1000;
    entry.phys_size = 0x10_0000;
    assert!(entry.validate().is_ok());
}

#[test]
fn firmware_signature_bytes_round_trip_as_stored() {
    let mut table = FirmwareTableEntry::new();
    table.signature = u64::from_le_bytes(*b"EVOABI\0\0");
    table.phys_addr = 0x2000_0000;
    assert_eq!(table.signature.to_le_bytes(), *b"EVOABI\0\0");
    assert!(table.validate().is_ok());
}
