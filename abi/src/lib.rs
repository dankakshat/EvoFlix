// SPDX-License-Identifier: GPL-2.0-only
#![no_std]
#![doc = "Shared, versioned binary interfaces for EvoFlix components."]

/// The ABI crate version. Concrete cross-boundary types are added in a dedicated ABI task.
pub const ABI_CRATE_VERSION: u32 = 1;
