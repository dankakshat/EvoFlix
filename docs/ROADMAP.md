# EvoFlix roadmap

Tasks are ordered by dependency. Do not start a numbered task until its required predecessors are merged.

## Milestone 0: project contract

1. Architecture and governance baseline — complete.
2. Reproducible Rust/WSL2 development environment and CI.
3. Cargo workspace and target configuration.

## Milestone 1: bootable kernel

4. UEFI bootloader serial/console smoke test.
5. QEMU image builder and headless runner.
6. Versioned `BootInfo` shared crate.
7. Kernel ELF loading and controlled handoff.
8. CPU exceptions and serial crash reports.
9. Physical memory frames, paging, and heap.

## Milestone 2: execution

10. Timer interrupts and kernel-thread scheduler.
11. User-mode transition and minimal syscall ABI.
12. Native ELF process loader and isolated address spaces.
13. Initramfs, init process, and interactive serial shell.

## Milestone 3: usable developer system

14. Virtio block driver, VFS, and persistent filesystem.
15. File descriptors, pipes, and process control.
16. PCI and virtio-net driver.
17. Ethernet, ARP, IPv4, ICMP, UDP, TCP, DNS.
18. Native SDK and core command-line applications.

## Milestone 4: growth

19. Automated QEMU integration suite, fault injection, and fuzzing.
20. SMP, ACPI expansion, display/input, GUI, USB, and physical-hardware support.
21. Self-hosting toolchain and package system.
