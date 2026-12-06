// SPDX-License-Identifier: GPL-2.0-only
//! x86-64 interrupt descriptor table for CPU exceptions.
//!
//! The IDT entries themselves are plain data (host-testable encoding).
//! The exception stubs are written in assembly at the bottom of this
//! file: each stub only normalizes the entry stack (dummy error word
//! for vectors without one, then the vector number) and falls into a
//! common path that saves general registers, aligns the stack, and
//! calls `exception_handler`. Only breakpoint (#BP) resumes; every
//! other exception reports and halts, which is the correct behavior
//! until a real fault-recovery policy exists.

use core::fmt::Write as _;

use crate::serial::{self, SerialWriter};

/// Gate type/present byte for a 64-bit interrupt gate, ring 0.
pub const INTERRUPT_GATE_OPTIONS: u8 = 0x8e;
/// Number of exception vectors installed by `init_exceptions`.
pub const EXCEPTION_VECTORS: usize = 32;

/// One 16-byte IDT gate descriptor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct IdtEntry {
    /// Handler address bits 15..0.
    pub offset_low: u16,
    /// Code segment selector.
    pub selector: u16,
    /// IST index (0 = legacy stack).
    pub ist: u8,
    /// Gate type and present/dpl bits.
    pub options: u8,
    /// Handler address bits 31..16.
    pub offset_mid: u16,
    /// Handler address bits 63..32.
    pub offset_high: u32,
    /// Reserved, must be zero.
    pub reserved: u32,
}

impl IdtEntry {
    /// An empty (non-present) gate: options byte 0 keeps it not-present.
    pub const EMPTY: Self = Self {
        offset_low: 0,
        selector: 0,
        ist: 0,
        options: 0,
        offset_mid: 0,
        offset_high: 0,
        reserved: 0,
    };

    /// Builds a gate for `handler` with the given selector and options.
    pub const fn new(handler: u64, selector: u16, options: u8) -> Self {
        Self {
            offset_low: handler as u16,
            selector,
            ist: 0,
            options,
            offset_mid: (handler >> 16) as u16,
            offset_high: (handler >> 32) as u32,
            reserved: 0,
        }
    }

    /// Reassembles the handler address this gate points at.
    pub const fn handler(&self) -> u64 {
        (self.offset_low as u64)
            | ((self.offset_mid as u64) << 16)
            | ((self.offset_high as u64) << 32)
    }
}

/// The full 256-entry interrupt descriptor table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C, align(8))]
pub struct Idt {
    /// Gate descriptors by vector.
    pub entries: [IdtEntry; 256],
}

impl Idt {
    /// A table with every gate empty.
    pub const EMPTY: Self = Self {
        entries: [IdtEntry::EMPTY; 256],
    };

    /// Creates an empty table.
    pub const fn new() -> Self {
        Self::EMPTY
    }

    /// Installs one gate.
    pub fn set_handler(&mut self, vector: usize, handler: u64, selector: u16, options: u8) {
        if vector < self.entries.len() {
            self.entries[vector] = IdtEntry::new(handler, selector, options);
        }
    }
}

impl Default for Idt {
    fn default() -> Self {
        Self::new()
    }
}

/// The operand of `lidt`: limit plus base address.
///
/// Packed on purpose: the CPU reads the base address immediately
/// after the 2-byte limit (offset 2), with no alignment padding. A
/// plain `repr(C)` struct would place the `u64` at offset 8 and load
/// a garbage IDT base.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C, packed)]
pub struct IdtDescriptor {
    /// Size of the table in bytes minus one.
    pub limit: u16,
    /// Recuperate address of the table.
    pub base: u64,
}

impl IdtDescriptor {
    /// Builds the descriptor covering all of `idt`.
    pub fn new(idt: &Idt) -> Self {
        Self {
            limit: (core::mem::size_of::<Idt>() - 1) as u16,
            base: core::ptr::from_ref(idt) as u64,
        }
    }
}

/// Human-readable name for an exception vector.
pub const fn exception_name(vector: u64) -> &'static str {
    match vector {
        0 => "#DE divide error",
        1 => "#DB debug",
        2 => "NMI",
        3 => "#BP breakpoint",
        4 => "#OF overflow",
        5 => "#BR bound range exceeded",
        6 => "#UD invalid opcode",
        7 => "#NM device not available",
        8 => "#DF double fault",
        9 => "coprocessor segment overrun",
        10 => "#TS invalid TSS",
        11 => "#NP segment not present",
        12 => "#SS stack-segment fault",
        13 => "#GP general protection fault",
        14 => "#PF page fault",
        16 => "#MF x87 FPU error",
        17 => "#AC alignment check",
        18 => "#MC machine check",
        19 => "#XM SIMD floating-point exception",
        21 => "#CP control protection exception",
        _ => "reserved/unknown exception",
    }
}

/// Whether execution may resume after this exception. Only the
/// breakpoint exception is expected and recoverable at this stage;
/// faults are fatal until the memory manager can act on them.
pub const fn should_resume(vector: u64) -> bool {
    vector == 3
}

/// The CPU-pushed frame at the top of the exception stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct ExceptionFrame {
    /// Instruction pointer at the fault.
    pub rip: u64,
    /// Code segment selector at the fault.
    pub cs: u64,
    /// RFLAGS at the fault.
    pub rflags: u64,
    /// Stack pointer at the fault (user vectors only meaningful).
    pub rsp: u64,
    /// Stack segment selector at the fault.
    pub ss: u64,
}

static mut IDT: Idt = Idt::new();

#[cfg(target_arch = "x86_64")]
#[allow(unsafe_code)]
fn current_cs_selector() -> u16 {
    let selector: u16;
    // SAFETY: reading CS into a register is side-effect free.
    unsafe {
        core::arch::asm!(
            "mov ax, cs",
            out("ax") selector,
            options(nomem, nostack, preserves_flags),
        );
    }
    selector
}

#[cfg(not(target_arch = "x86_64"))]
fn current_cs_selector() -> u16 {
    0
}

#[cfg(target_arch = "x86_64")]
#[allow(unsafe_code)]
unsafe fn load_idt(descriptor: &IdtDescriptor) {
    // SAFETY: the descriptor points at the static IDT, which outlives
    // the machine; `lidt` only reads the 10-byte operand.
    unsafe {
        core::arch::asm!(
            "lidt [{rdi}]",
            rdi = in(reg) core::ptr::from_ref(descriptor),
            options(nostack, preserves_flags),
        );
    }
}

#[cfg(not(target_arch = "x86_64"))]
unsafe fn load_idt(_descriptor: &IdtDescriptor) {}

#[allow(unsafe_code)]
unsafe extern "C" {
    /// Handler address table emitted by the assembly below.
    static exception_stubs: [u64; EXCEPTION_VECTORS];
}

/// Disables maskable interrupts (`cli`). Early boot is fully polled
/// (serial output, memory setup); no IRQ handler is installed yet, and
/// vectors 32+ are empty gates, so any hardware interrupt arriving
/// after `lidt` would #GP. Re-enabled only deliberately, later.
#[allow(unsafe_code)]
pub fn disable_interrupts() {
    #[cfg(target_arch = "x86_64")]
    // SAFETY: clearing IF is always safe in ring 0.
    unsafe {
        core::arch::asm!("cli", options(nomem, nostack));
    }
}

/// Installs exception gates for vectors 0..32 and loads the IDT with
/// the current code selector. Call after serial initialization.
#[allow(unsafe_code)]
pub fn init_exceptions() {
    disable_interrupts();
    let selector = current_cs_selector();
    // SAFETY: single-threaded early boot. `IDT` is only touched here;
    // the CPU reads it after `lidt`, and no other code writes it.
    let idt = unsafe { &mut *core::ptr::addr_of_mut!(IDT) };
    for vector in 0..EXCEPTION_VECTORS {
        // SAFETY: the table is emitted by global_asm in this module and
        // holds EXCEPTION_VECTORS handler addresses.
        let handler = unsafe { core::ptr::read_unaligned(exception_stubs.as_ptr().add(vector)) };
        idt.set_handler(vector, handler, selector, INTERRUPT_GATE_OPTIONS);
    }
    // The packed descriptor has alignment 1; keep its storage aligned
    // anyway so the `lidt` operand load is naturally aligned.
    #[repr(align(8))]
    struct AlignedDescriptor(IdtDescriptor);
    let descriptor = AlignedDescriptor(IdtDescriptor::new(idt));
    // SAFETY: descriptor points at the static IDT initialized above.
    unsafe { load_idt(&descriptor.0) };
}

/// Common exception entry from the assembly stubs. Returns `true` when
/// execution should resume after the faulting instruction (only #BP).
///
/// # Safety
///
/// Call only from the assembly stubs with a valid stack frame pointer.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn exception_handler(
    vector: u64,
    error_code: u64,
    frame: *const ExceptionFrame,
) -> bool {
    serial::init();
    let mut writer = SerialWriter;
    if frame.is_null() {
        let _ = writeln!(
            writer,
            "EVOFLIX_EXCEPTION: {} vector={vector} error=0x{error_code:016x} (no frame)",
            exception_name(vector)
        );
        return should_resume(vector);
    }
    // SAFETY: the stub passes a pointer into the live exception stack
    // frame pushed by the CPU; it is valid for the call duration.
    let frame = unsafe { &*frame };
    let _ = writeln!(
        writer,
        "EVOFLIX_EXCEPTION: {} vector={vector} error=0x{error_code:016x} rip=0x{:016x} cs=0x{:x} rflags=0x{:016x}",
        exception_name(vector),
        frame.rip,
        frame.cs,
        frame.rflags
    );
    should_resume(vector)
}

/// Loads a new PML4 table (CR3 switch also flushes the TLB).
///
/// # Safety
///
/// `pml4_phys` must be a page-aligned physical address whose tables
/// map the currently executing code, stack, and data (the identity
/// huge-page tables built by `paging::build_identity_huge_tables`
/// satisfy this for the first 1 GiB).
#[allow(unsafe_code)]
pub unsafe fn load_cr3(pml4_phys: u64) {
    #[cfg(target_arch = "x86_64")]
    // SAFETY: per the caller contract above.
    unsafe {
        core::arch::asm!(
            "mov cr3, {0}",
            in(reg) pml4_phys,
            options(nostack, preserves_flags),
        );
    }
    #[cfg(not(target_arch = "x86_64"))]
    let _ = pml4_phys;
}

/// Switches to a new stack and calls `target`, never returning.
///
/// # Safety
///
/// `new_rsp` must be 16-byte aligned and point at the top of a valid,
/// writable stack region. `target` must not return (it is called with
/// the new stack and any return would land in `ud2`).
#[allow(unsafe_code)]
#[unsafe(naked)]
pub unsafe extern "C" fn switch_stack_and_call(new_rsp: u64, target: extern "C" fn() -> !) -> ! {
    core::arch::naked_asm!("mov rsp, rdi", "call rsi", "ud2")
}

/// Triggers a breakpoint exception (used by the boot self-test).
#[allow(unsafe_code)]
pub fn trigger_breakpoint() {
    #[cfg(target_arch = "x86_64")]
    // SAFETY: deliberate `int3`; the IDT must be installed first and
    // the handler resumes to the next instruction.
    unsafe {
        core::arch::asm!("int3", options(nomem, nostack));
    }
}

// Assembly stubs. Each stub normalizes the stack to
//   [rsp] vector, [rsp+8] error_code, [rsp+16] rip, ...
// (vectors without a CPU error code get a dummy 0 pushed first), then
// falls into `exception_common`, which preserves rbp as a frame anchor,
// realigns the stack, saves the remaining general registers, and calls
// the Rust handler. A false return halts forever; true pops and iretq's.
#[allow(unsafe_code)]
mod exception_stubs_asm {
    core::arch::global_asm!(
        ".section .rodata",
        ".global exception_stubs",
        ".align 8",
        "exception_stubs:",
        ".quad exception_stub_0, exception_stub_1, exception_stub_2, exception_stub_3",
        ".quad exception_stub_4, exception_stub_5, exception_stub_6, exception_stub_7",
        ".quad exception_stub_8, exception_stub_9, exception_stub_10, exception_stub_11",
        ".quad exception_stub_12, exception_stub_13, exception_stub_14, exception_stub_15",
        ".quad exception_stub_16, exception_stub_17, exception_stub_18, exception_stub_19",
        ".quad exception_stub_20, exception_stub_21, exception_stub_22, exception_stub_23",
        ".quad exception_stub_24, exception_stub_25, exception_stub_26, exception_stub_27",
        ".quad exception_stub_28, exception_stub_29, exception_stub_30, exception_stub_31",
        ".section .text",
        "exception_stub_0: push 0; push 0; jmp exception_common",
        "exception_stub_1: push 0; push 1; jmp exception_common",
        "exception_stub_2: push 0; push 2; jmp exception_common",
        "exception_stub_3: push 0; push 3; jmp exception_common",
        "exception_stub_4: push 0; push 4; jmp exception_common",
        "exception_stub_5: push 0; push 5; jmp exception_common",
        "exception_stub_6: push 0; push 6; jmp exception_common",
        "exception_stub_7: push 0; push 7; jmp exception_common",
        "exception_stub_8: push 8; jmp exception_common",
        "exception_stub_9: push 0; push 9; jmp exception_common",
        "exception_stub_10: push 10; jmp exception_common",
        "exception_stub_11: push 11; jmp exception_common",
        "exception_stub_12: push 12; jmp exception_common",
        "exception_stub_13: push 13; jmp exception_common",
        "exception_stub_14: push 14; jmp exception_common",
        "exception_stub_15: push 0; push 15; jmp exception_common",
        "exception_stub_16: push 0; push 16; jmp exception_common",
        "exception_stub_17: push 17; jmp exception_common",
        "exception_stub_18: push 0; push 18; jmp exception_common",
        "exception_stub_19: push 0; push 19; jmp exception_common",
        "exception_stub_20: push 0; push 20; jmp exception_common",
        "exception_stub_21: push 21; jmp exception_common",
        "exception_stub_22: push 0; push 22; jmp exception_common",
        "exception_stub_23: push 0; push 23; jmp exception_common",
        "exception_stub_24: push 0; push 24; jmp exception_common",
        "exception_stub_25: push 0; push 25; jmp exception_common",
        "exception_stub_26: push 0; push 26; jmp exception_common",
        "exception_stub_27: push 0; push 27; jmp exception_common",
        "exception_stub_28: push 0; push 28; jmp exception_common",
        "exception_stub_29: push 0; push 29; jmp exception_common",
        "exception_stub_30: push 0; push 30; jmp exception_common",
        "exception_stub_31: push 0; push 31; jmp exception_common",
        "exception_common:",
        "push rbp",
        "mov rbp, rsp",
        "and rsp, -16",
        "push rax",
        "push rcx",
        "push rdx",
        "push rbx",
        "push rsi",
        "push rdi",
        "push r8",
        "push r9",
        "push r10",
        "push r11",
        "push r12",
        "push r13",
        "push r14",
        "push r15",
        "mov rdi, [rbp + 8]",
        "mov rsi, [rbp + 16]",
        "lea rdx, [rbp + 24]",
        "call exception_handler",
        "test al, al",
        "jz exception_halt",
        "pop r15",
        "pop r14",
        "pop r13",
        "pop r12",
        "pop r11",
        "pop r10",
        "pop r9",
        "pop r8",
        "pop rdi",
        "pop rsi",
        "pop rbx",
        "pop rdx",
        "pop rcx",
        "pop rax",
        "mov rsp, rbp",
        "pop rbp",
        "add rsp, 16",
        "iretq",
        "exception_halt:",
        "cli",
        "exception_halt_loop:",
        "hlt",
        "jmp exception_halt_loop",
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gate_encoding_splits_the_handler_address() {
        let entry = IdtEntry::new(0xffff_8000_0012_3456, 0x38, INTERRUPT_GATE_OPTIONS);
        assert_eq!(entry.offset_low, 0x3456);
        assert_eq!(entry.offset_mid, 0x0012);
        assert_eq!(entry.offset_high, 0xffff_8000);
        assert_eq!(entry.selector, 0x38);
        assert_eq!(entry.options, 0x8e);
        assert_eq!(entry.reserved, 0);
        assert_eq!(entry.handler(), 0xffff_8000_0012_3456);
        assert_eq!(core::mem::size_of::<IdtEntry>(), 16);
    }

    #[test]
    fn descriptor_covers_the_whole_table() {
        let idt = Idt::new();
        let descriptor = IdtDescriptor::new(&idt);
        // Copy packed fields out first: referencing them directly is
        // an unaligned-reference error because the struct is packed.
        let limit = descriptor.limit;
        let base = descriptor.base;
        assert_eq!(limit, 4095);
        assert_eq!(base, core::ptr::from_ref(&idt) as u64);
        // `lidt` expects the packed 10-byte layout: limit, then base.
        assert_eq!(core::mem::size_of::<IdtDescriptor>(), 10);
        assert_eq!(core::mem::offset_of!(IdtDescriptor, base), 2);
        assert_eq!(core::mem::size_of::<Idt>(), 4096);
    }

    #[test]
    fn names_cover_the_faulting_vectors() {
        assert_eq!(exception_name(14), "#PF page fault");
        assert_eq!(exception_name(13), "#GP general protection fault");
        assert_eq!(exception_name(3), "#BP breakpoint");
        assert_eq!(exception_name(8), "#DF double fault");
        assert_eq!(exception_name(23), "reserved/unknown exception");
    }

    #[test]
    fn only_breakpoint_resumes() {
        assert!(should_resume(3));
        assert!(!should_resume(14));
        assert!(!should_resume(13));
        assert!(!should_resume(0));
    }

    #[test]
    fn set_handler_writes_one_gate() {
        let mut idt = Idt::new();
        idt.set_handler(14, 0x100000, 0x38, INTERRUPT_GATE_OPTIONS);
        assert_eq!(idt.entries[14].handler(), 0x100000);
        assert_eq!(idt.entries[14].selector, 0x38);
        assert_eq!(idt.entries[13].handler(), 0);
    }
}
