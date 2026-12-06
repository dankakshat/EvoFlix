// SPDX-License-Identifier: GPL-2.0-only
#![no_std]
#![no_main]

use evoflix_kernel::boot::kernel_main;

/// Kernel entry point, called by the EvoFlix bootloader with the
/// physical address of the versioned `BootInfo` in the first argument
/// register (System V AMD64: RDI). Never returns.
///
/// The bootloader identity-maps all memory at this point (UEFI paging),
/// so the kernel runs at its linked physical addresses until the
/// paging slice installs its own page tables.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn _start(boot_info_phys: u64) -> ! {
    kernel_main(boot_info_phys)
}

// Excluded from test builds: the test harness links std, which provides
// its own panic implementation and would collide with this handler.
#[cfg(not(test))]
#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    use core::fmt::Write as _;

    use evoflix_kernel::serial::{self, SerialWriter};

    serial::init();
    let mut writer = SerialWriter;
    let _ = writeln!(writer, "EVOFLIX_KERNEL_PANIC: {info}");
    serial::halt();
}
