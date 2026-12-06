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

## BootInfo ABI version 1 (`evoflix-abi`)

The UEFI loader -> kernel `BootInfo` interface is implemented by the
`evoflix-abi` crate in `abi/`. It is a shared, `no_std` layout crate: it
contains no UEFI calls and no kernel logic, only the fixed-width structures
below and pure validation of their inline metadata.

### Layout rules

- Every boundary structure is `repr(C)`, uses only fixed-width integer
  fields (`u32`/`u64` in version 1), and is 8-byte aligned.
- Every boundary structure starts with `version: u32` followed by
  `size: u32`. `size` is the number of bytes the producer occupied for that
  structure. A consumer must reject a structure whose `size` is smaller
  than the layout it was compiled for, or is not a multiple of 8.
- No field contains a pointer, reference, or slice. References to data
  outside a structure are `(phys_addr, entry_count, entry_size)` triples:
  a physical address, a count, and a stride in bytes. A physical address is
  an address in the handed-over memory map, not a virtual address, and it
  is never evidence that the range is mapped or valid.
- Fields defined as zero or reserved in version 1 must be written as zero
  by the producer and rejected when nonzero. Layout changes after version 1
  append fields at the end and bump the relevant version constant, and a
  version 1 consumer rejects any other version. Within version 1 a `size`
  larger than the compiled layout means trailing padding only, with every
  defined field at its documented offset.
- The target is x86-64 (little-endian); producer and consumer are both
  built for it, so multi-byte fields are read in that byte order.

### Structures

Version constants are `BOOT_INFO_VERSION`,
`MEMORY_MAP_ENTRY_VERSION`, `FRAMEBUFFER_INFO_VERSION`,
`FIRMWARE_TABLE_INFO_VERSION`, and `FIRMWARE_TABLE_ENTRY_VERSION`; each is
`1` in version 1.

| Structure | Bytes | Fields after `version`/`size` |
| --- | --- | --- |
| `BootInfo` | 104 | `memory_map_phys_addr: u64` (offset 8), `memory_map_entry_count: u32`, `memory_map_entry_size: u32` (stride), `framebuffer: FramebufferInfo` (inline, offset 24), `firmware_tables: FirmwareTableInfo` (inline), `flags: u32` = 0, `reserved: u32` = 0 |
| `MemoryMapEntry` | 32 | `kind: u32`, `flags: u32` = 0, `phys_addr: u64`, `phys_size: u64` |
| `FramebufferInfo` | 40 | `phys_addr: u64`, `width_px: u32`, `height_px: u32`, `stride_bytes: u32`, `pixel_format: u32`, `bytes_per_pixel: u32`, `reserved: u32` = 0 |
| `FirmwareTableInfo` | 32 | `tables_phys_addr: u64`, `entry_count: u32`, `entry_size: u32` (stride), `reserved: u64` = 0 |
| `FirmwareTableEntry` | 32 | `signature: u64` (eight raw bytes in memory order), `phys_addr: u64`, `size_bytes: u64` (0 if unknown) |

Memory-map `kind` values in version 1:

| Value | Meaning |
| --- | --- |
| 0 | Reserved; never allocate from it |
| 1 | Usable RAM; may be allocated from only after the entry validates |
| 2 | Kernel/bootloader image memory |
| 3 | BootInfo handoff data; preserved until copied |
| 4 | Framebuffer device memory; never allocator RAM |
| 5 | Firmware-table memory; read-only |
| 6 | MMIO device memory; never allocator RAM |

Unknown `kind` values are reserved memory. An old kernel must not guess at
a kind it does not know.

Framebuffer `pixel_format` values in version 1: `0` = absent (every other
field zero), `1` = RGBX8888 and `2` = BGRX8888, naming the in-memory byte
order of the four bytes per pixel (the fourth byte is unused). These are
the only formats version 1 defines, and they require `bytes_per_pixel = 4`.

### Ownership, validity, and lifetime

| Data | Owned by | Lifetime and validity rules |
| --- | --- | --- |
| `BootInfo` allocation | Bootloader | Must stay readable at the handoff address until the kernel has copied it. The kernel copies the bytes out (the physical address is not guaranteed aligned for a reference), validates the copy, and only then uses its fields. |
| Memory-map array | Bootloader | Same copy-before-reuse lifetime as `BootInfo`. The kernel copies or retains every entry before that memory is reused, and validates each entry's version, size, kind, and `phys_addr + phys_size` before trusting the range. |
| Framebuffer range | Display hardware/firmware | Device memory, not RAM. The kernel validates the geometry (stride covers a row, the whole range does not wrap), builds its own mapping, and never gives the range to the RAM allocator. It stays valid only while the display setup is untouched. |
| Firmware-table descriptor array | Bootloader | Same copy-before-reuse lifetime as the memory map. The kernel copies the descriptors before reusing their memory and validates each descriptor before following it. |
| Each firmware table | Firmware | Read-only. Its address is only a claim until the kernel has checked the descriptor, mapped the range, and validated the table against its own format. `size_bytes` is a hint when nonzero; the table's internal length fields stay authoritative. Unknown signatures are ignored. |

Array descriptions follow one rule everywhere: a zero count requires a
zero address and a zero stride; a nonzero count requires a nonzero,
8-byte-aligned address and a stride that is at least one entry and a
multiple of 8, and the whole described range must not wrap. The `validate`
methods in `evoflix-abi` check exactly these inline rules for `BootInfo`
and its nested structures. They do not read memory at any physical
address — validating external arrays and every table they point at is the
consumer's duty, before use, every time.

### Producer obligations (bootloader)

1. Fill every `version` and `size` field from the constants for the layout
   actually written; zero every flags and reserved field.
2. Emit a dense memory map and a dense descriptor array: no padding
   entries, and entry written sizes never larger than the stride.
3. Describe the framebuffer inline; describe absent data with zeros, not
   with a dangling address.
4. Keep the `BootInfo` allocation and both arrays in memory that remains
   valid after UEFI boot services end, until the kernel takes ownership.

### Consumer obligations (kernel)

1. Copy `BootInfo` out of the handed-over bytes and run `validate` on the
   copy before reading any other field on its authority. Reject the
   handoff instead of guessing when validation fails.
2. Copy or retain the memory map and descriptor array before any of that
   memory can enter the allocator, and validate each external entry the
   same way before following its address anywhere.
3. Treat unknown memory kinds as reserved, unknown pixel formats as "no
   framebuffer", and unknown firmware-table signatures as "not mine".
4. Never hand a framebuffer or MMIO range to the RAM allocator, and never
   write to firmware-table memory.
