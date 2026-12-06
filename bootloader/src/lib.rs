// SPDX-License-Identifier: GPL-2.0-only
#![no_std]
#![doc = "UEFI bootloader placeholder. UEFI behavior belongs to a later task."]

/// Records the ABI version expected by the future loader implementation.
pub const EXPECTED_ABI_VERSION: u32 = evoflix_abi::ABI_CRATE_VERSION;
