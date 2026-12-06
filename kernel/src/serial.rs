// SPDX-License-Identifier: GPL-2.0-only
//! COM1 (0x3F8) 16550 serial output for early kernel logging.
//!
//! The port is programmed directly. On non-x86-64 targets the functions
//! are inert stubs so host-side workspace checks still compile; the
//! kernel only ever runs on x86-64.

use core::fmt;

/// Base port of COM1.
pub const COM1_BASE: u16 = 0x3f8;

#[cfg(target_arch = "x86_64")]
#[allow(unsafe_code)]
fn outb(port: u16, value: u8) {
    // SAFETY: callers only pass the fixed COM1 register ports and the
    // values documented at each call site of `init`/`write_byte`.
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
    // SAFETY: callers only pass the fixed COM1 register ports.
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

/// Initializes COM1 for 115200 baud, 8 data bits, no parity, 1 stop bit.
pub fn init() {
    outb(COM1_BASE + 1, 0x00); // disable interrupts
    outb(COM1_BASE + 3, 0x80); // DLAB: divisor access
    outb(COM1_BASE, 0x01); // baud divisor low: 115200
    outb(COM1_BASE + 1, 0x00); // baud divisor high
    outb(COM1_BASE + 3, 0x03); // 8n1
    outb(COM1_BASE + 2, 0xc7); // FIFO enabled, clear, 14-byte threshold
    outb(COM1_BASE + 4, 0x0b); // DTR + RTS + OUT2
    let _ = inb(COM1_BASE); // clear any pending received byte
}

/// Writes one byte, waiting for the transmitter holding register to empty.
pub fn write_byte(byte: u8) {
    loop {
        // LSR bit 5 (THRE): transmitter holding register empty.
        if inb(COM1_BASE + 5) & 0x20 != 0 {
            break;
        }
    }
    outb(COM1_BASE, byte);
}

/// Writes a string to COM1. Callers pass `\r\n` line endings explicitly.
pub fn write_str(text: &str) {
    for byte in text.bytes() {
        write_byte(byte);
    }
}

/// `fmt::Write` adapter over COM1 for `writeln!`-style kernel logging.
pub struct SerialWriter;

impl fmt::Write for SerialWriter {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        write_str(text);
        Ok(())
    }
}

/// Stops the CPU with interrupts disabled until the next interrupt
/// (which never arrives). Used as the kernel's terminal state.
pub fn halt() -> ! {
    #[cfg(target_arch = "x86_64")]
    {
        loop {
            // SAFETY: `cli`/`hlt` in a ring-0 kernel with no interrupts
            // expected is the intended terminal state.
            #[allow(unsafe_code)]
            unsafe {
                core::arch::asm!("cli", "hlt", options(nomem, nostack));
            }
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        loop {
            core::hint::spin_loop();
        }
    }
}
