// SPDX-License-Identifier: GPL-2.0-only
#![no_std]
#![doc = "EvoFlix kernel: entry, serial logging, frame allocation, and paging definitions."]

/// Boot handoff: consume and validate the bootloader's `BootInfo`.
pub mod boot;
/// Bitmap physical frame allocator seeded from the `BootInfo` memory map.
pub mod frame_allocator;
/// x86-64 four-level paging structure definitions.
pub mod paging;
/// COM1 serial output for early boot logging.
pub mod serial;

use evoflix_abi::BOOT_INFO_VERSION;

/// The `BootInfo` version this kernel was built to consume.
pub const EXPECTED_BOOT_INFO_VERSION: u32 = BOOT_INFO_VERSION;
