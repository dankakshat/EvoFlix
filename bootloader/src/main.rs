// SPDX-License-Identifier: GPL-2.0-only
#![no_std]
#![no_main]

use core::fmt::Write as _;
use core::time::Duration;

use evoflix_bootloader::{BOOTLOADER_READY_LINE, BOOTLOADER_UEFI_LINE, EXPECTED_ABI_VERSION};
use uefi::Identify as _;
use uefi::boot::SearchType;
use uefi::prelude::*;
use uefi::proto::console::serial::Serial;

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
    let Ok(handles) = boot::locate_handle_buffer(SearchType::ByProtocol(&Serial::GUID)) else {
        return;
    };

    for &handle in handles.iter() {
        if let Ok(mut serial) = boot::open_protocol_exclusive::<Serial>(handle) {
            let _ = write!(
                serial,
                "{BOOTLOADER_READY_LINE}\r\n{BOOTLOADER_UEFI_LINE} (ABI v{EXPECTED_ABI_VERSION})\r\n"
            );
            break;
        }
    }
}

fn halt_safely() -> ! {
    loop {
        if boot::are_boot_services_active() {
            boot::stall(Duration::from_secs(1));
        } else {
            core::hint::spin_loop();
        }
    }
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    halt_safely()
}
