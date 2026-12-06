// SPDX-License-Identifier: GPL-2.0-only
#![no_std]
#![doc = "EvoFlix kernel placeholder. CPU setup and kernel entry are intentionally absent."]

/// Records the ABI version the future kernel expects from its bootloader.
pub const EXPECTED_ABI_VERSION: u32 = evoflix_abi::ABI_CRATE_VERSION;
