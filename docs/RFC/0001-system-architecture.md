# RFC 0001: EvoFlix system architecture

**Status:** Accepted  
**Date:** 2026-12-06

## Purpose

EvoFlix is a new general-purpose operating system designed independently from Linux. Linux source code, headers, ABI definitions, and copied subsystem designs are out of scope. Public standards may be implemented from their published specifications.

## Initial platform

- CPU: x86-64 only.
- Firmware: UEFI.
- Emulator: QEMU is the required development and CI platform.
- First hardware: QEMU virtio devices. Physical-PC support follows emulator reliability.
- Implementation: pinned Rust nightly, `no_std`, with minimal assembly for CPU entry, interrupt stubs, and context switches.

## Kernel model

The kernel is monolithic. Memory management, scheduling, filesystems, networking, and device drivers run in kernel mode but are separated into documented Rust modules with narrow interfaces.

The boot chain is:

`UEFI firmware -> EvoFlix bootloader -> kernel ELF -> init process -> shell/native applications`

The bootloader is EvoFlix-owned. It loads the kernel ELF, gathers firmware information, ends UEFI boot services, and passes a versioned `BootInfo` structure to the kernel.

## Application model

EvoFlix defines a new native ABI. It initially uses ELF executables and a documented x86-64 calling convention. It does not promise Linux binary compatibility, POSIX source compatibility, or an existing C library ABI.

Applications run in ring 3, use system calls, own isolated virtual address spaces, and communicate through handles, files, pipes, sockets, and later IPC endpoints.

## Subsystem boundaries

| Subsystem | Owns | Must not own |
| --- | --- | --- |
| `bootloader` | UEFI interaction, kernel loading, `BootInfo` production | Kernel scheduling or drivers |
| `kernel::arch` | CPU setup, paging primitives, traps, context switches | Generic policies |
| `kernel::mm` | Frames, page tables, kernel heap, address spaces | Filesystem policy |
| `kernel::task` | Threads, processes, scheduler, syscall dispatch | Device-specific logic |
| `kernel::vfs` | Paths, file handles, mount dispatch | Disk-driver implementation |
| `kernel::drivers` | PCI and device drivers | User-facing filesystem semantics |
| `kernel::net` | Link, IP, transport, sockets | Shell utilities |
| `userland` | Init, shell, SDK, native utilities | Privileged hardware access |

## Non-goals for the first usable release

- GUI, USB, audio, SMP, Wi-Fi, and broad physical-device support.
- Self-hosting compiler/toolchain.
- Linux, Android, Windows, or POSIX compatibility.

## Change control

Changing this RFC requires a new RFC that states compatibility impact, migration, tests, and the release in which the change becomes active.
