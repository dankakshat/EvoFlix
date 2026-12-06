// SPDX-License-Identifier: GPL-2.0-only
#![cfg_attr(not(test), no_std)]
#![doc = "Shared definitions for the EvoFlix UEFI bootloader."]

/// Allocation-free validation of the kernel ELF image.
pub mod elf;
/// Conversion of UEFI memory types to `BootInfo` memory-map kinds.
pub mod memory_map;

/// Records the ABI version expected by the loader implementation.
pub const EXPECTED_ABI_VERSION: u32 = evoflix_abi::ABI_CRATE_VERSION;

/// Exact readiness marker printed to both UEFI console and COM1 serial output.
pub const BOOTLOADER_READY_LINE: &str = "EVOFLIX_BOOTLOADER_READY";

/// Short status line confirming UEFI execution.
pub const BOOTLOADER_UEFI_LINE: &str = "EvoFlix bootloader running under UEFI";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ready_marker_matches_contract() {
        assert_eq!(BOOTLOADER_READY_LINE, "EVOFLIX_BOOTLOADER_READY");
        assert!(BOOTLOADER_UEFI_LINE.contains("UEFI"));
    }
}
