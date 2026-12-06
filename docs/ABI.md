# EvoFlix ABI policy

## Stability levels

- **Experimental:** may change between commits; marked `EXPERIMENTAL`.
- **Versioned:** carries an explicit version and preserves backwards compatibility within its major version.
- **Stable:** changes only through an approved RFC and a deprecation/migration path.

## Interfaces

| Interface | Initial status | Owner |
| --- | --- | --- |
| UEFI loader -> kernel `BootInfo` | Versioned | bootloader + kernel |
| Kernel syscall ABI | Experimental until user processes exist | kernel::task |
| Native executable ABI | Experimental | kernel::task + userland |
| Driver traits | Experimental | kernel::drivers |
| Filesystem/VFS interfaces | Experimental | kernel::vfs |

## Rules

1. All cross-crate binary structures use fixed-width integer fields and explicit alignment.
2. Structures crossing a privilege or image boundary are `repr(C)` and include a version and byte-size field.
3. Kernel pointers are never exposed to user mode.
4. Every syscall validates user pointers, lengths, handle rights, and integer conversions before use.
5. ABI changes require compatibility tests in QEMU before merge.
