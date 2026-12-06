// SPDX-License-Identifier: GPL-2.0-only
#![no_std]
//! Versioned handoff structures shared by the EvoFlix bootloader and kernel.
//!
//! The bootloader owns every byte described here until the kernel copies a
//! structure or establishes its own validated mapping for it. This crate
//! contains only fixed-width layout definitions and pure checks over inline
//! metadata. It makes no firmware calls and contains no kernel or device logic.
//!
//! # Layout rules
//!
//! Every structure that crosses the bootloader/kernel boundary is `repr(C)`,
//! uses only fixed-width integer fields, and starts with a `version` field
//! followed by a `size` field. `size` is the number of bytes the producer
//! occupied for that structure. A consumer must reject a structure whose
//! `size` is smaller than the size it was compiled for, or whose byte size is
//! not a multiple of the 8-byte alignment used by this ABI.
//!
//! No field stores a pointer, reference, slice, or other fat pointer. Arrays
//! outside [`BootInfo`] are described by a physical address, an entry count,
//! and a stride (`entry_size`). A physical address in this crate is an
//! address in the memory map handed over by the bootloader, not a virtual
//! address and not proof that the range is mapped or valid.
//!
//! # Ownership, validity, and lifetime
//!
//! - `BootInfo` itself is owned by the bootloader. Its allocation must remain
//!   readable at the handoff address until the kernel has copied it into its
//!   own memory. The kernel must copy it out of the handed-over bytes (the
//!   physical address is not guaranteed to be aligned for a reference) and
//!   validate the copy before using any field from it.
//! - The memory-map array is also bootloader-owned handoff data. The kernel
//!   must copy or retain it before the memory containing it is reused, and
//!   must validate every entry before trusting its range. `kind` values this
//!   version does not know are reserved memory, never usable RAM.
//! - The framebuffer range is device memory owned by the display hardware or
//!   firmware, not by the bootloader or the RAM allocator. The kernel builds
//!   its own mapping for it after validating the geometry below. Those bytes
//!   must never be handed to the general-purpose allocator.
//! - The firmware-table descriptor array is bootloader-owned handoff data
//!   with the same copy-before-reuse lifetime as the memory map. Each table
//!   it points at is owned by the firmware and is read-only for the kernel.
//!   A table address must never be dereferenced until the kernel has checked
//!   the descriptor, established a mapping, and validated that specific
//!   table with its own header rules. Unknown signatures are ignored, not
//!   interpreted.
//!
//! [`BootInfo::validate`] and the other `validate` methods check only inline
//! metadata: versions, sizes, reserved fields, alignment of array bases,
//! counts, strides, and address-range arithmetic. They do not read memory at
//! any physical address. Validating the contents of an external array, and
//! every target it points at, remains the consumer's duty before use.

/// The ABI crate version. This is the value the bootloader and kernel
/// placeholder crates record as the ABI generation they expect; it tracks
/// [`BOOT_INFO_VERSION`], the cross-boundary structure version.
pub const ABI_CRATE_VERSION: u32 = BOOT_INFO_VERSION;

/// Version 1 of [`BootInfo`].
pub const BOOT_INFO_VERSION: u32 = 1;
/// Byte size of [`BootInfo`] as defined by version 1.
pub const BOOT_INFO_SIZE: u32 = core::mem::size_of::<BootInfo>() as u32;

/// Version 1 of [`MemoryMapEntry`].
pub const MEMORY_MAP_ENTRY_VERSION: u32 = 1;
/// Byte size of [`MemoryMapEntry`] as defined by version 1.
pub const MEMORY_MAP_ENTRY_SIZE: u32 = core::mem::size_of::<MemoryMapEntry>() as u32;

/// Version 1 of [`FramebufferInfo`].
pub const FRAMEBUFFER_INFO_VERSION: u32 = 1;
/// Byte size of [`FramebufferInfo`] as defined by version 1.
pub const FRAMEBUFFER_INFO_SIZE: u32 = core::mem::size_of::<FramebufferInfo>() as u32;

/// Version 1 of [`FirmwareTableInfo`].
pub const FIRMWARE_TABLE_INFO_VERSION: u32 = 1;
/// Byte size of [`FirmwareTableInfo`] as defined by version 1.
pub const FIRMWARE_TABLE_INFO_SIZE: u32 = core::mem::size_of::<FirmwareTableInfo>() as u32;

/// Version 1 of [`FirmwareTableEntry`].
pub const FIRMWARE_TABLE_ENTRY_VERSION: u32 = 1;
/// Byte size of [`FirmwareTableEntry`] as defined by version 1.
pub const FIRMWARE_TABLE_ENTRY_SIZE: u32 = core::mem::size_of::<FirmwareTableEntry>() as u32;

/// Reserved memory. The kernel must not allocate from it. Unknown `kind`
/// values are treated the same way.
pub const MEMORY_KIND_RESERVED: u32 = 0;
/// Ordinary RAM the kernel may allocate from after validating the entry.
pub const MEMORY_KIND_USABLE: u32 = 1;
/// Memory holding the kernel or bootloader image. Not writable RAM for the
/// allocator, and not to be reused while the image is in use.
pub const MEMORY_KIND_IMAGE: u32 = 2;
/// Memory holding this handoff (`BootInfo`, the memory map, or descriptor
/// arrays). Preserved until the kernel has copied what it needs.
pub const MEMORY_KIND_BOOT_INFO: u32 = 3;
/// Device memory backing the linear framebuffer. Never allocator RAM.
pub const MEMORY_KIND_FRAMEBUFFER: u32 = 4;
/// Memory holding firmware tables. Read-only for the kernel.
pub const MEMORY_KIND_FIRMWARE_TABLES: u32 = 5;
/// Memory-mapped device registers. Never allocator RAM.
pub const MEMORY_KIND_MMIO: u32 = 6;

/// No framebuffer is present. Every other framebuffer field must be zero.
pub const FRAMEBUFFER_PIXEL_FORMAT_NONE: u32 = 0;
/// Four bytes per pixel in memory byte order: red, green, blue, unused.
pub const FRAMEBUFFER_PIXEL_FORMAT_RGBX8888: u32 = 1;
/// Four bytes per pixel in memory byte order: blue, green, red, unused.
pub const FRAMEBUFFER_PIXEL_FORMAT_BGRX8888: u32 = 2;

/// Why inline BootInfo metadata was rejected.
///
/// This error is returned by value inside one image while it inspects a
/// copy; it is never stored in a boundary structure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationError {
    /// A structure carries a version other than the one compiled in here.
    UnsupportedVersion,
    /// A byte-size field is too small, unaligned, or inconsistent with the
    /// count/address fields that accompany it.
    InvalidSize,
    /// Bits are set in a flags field that version 1 defines as zero.
    InvalidFlags,
    /// A field defined as zero in version 1 is nonzero.
    InvalidReserved,
    /// A memory-map entry describes zero bytes.
    ZeroLength,
    /// A count is nonzero but its physical address is zero.
    NullAddress,
    /// An array base physical address is not 8-byte aligned.
    MisalignedAddress,
    /// A count, stride, address, and length combination overflows.
    AddressOverflow,
    /// An array stride is smaller than one entry or not a multiple of 8.
    InvalidEntrySize,
    /// The framebuffer pixel format is not one this version defines.
    InvalidPixelFormat,
    /// Framebuffer dimensions, stride, and bytes-per-pixel disagree.
    InvalidFramebufferGeometry,
    /// A firmware-table descriptor has a zero signature.
    InvalidSignature,
}

/// Checks the `(phys_addr, entry_count, entry_size)` description of an array
/// that lives outside the structure being validated. The range itself is not
/// read. `entry_size` is the stride between entries.
fn validate_array(
    phys_addr: u64,
    entry_count: u32,
    entry_size: u32,
    minimum_entry_size: u32,
) -> Result<(), ValidationError> {
    if entry_count == 0 {
        if phys_addr != 0 || entry_size != 0 {
            return Err(ValidationError::InvalidSize);
        }
        return Ok(());
    }
    if entry_size < minimum_entry_size || entry_size % 8 != 0 {
        return Err(ValidationError::InvalidEntrySize);
    }
    if phys_addr == 0 {
        return Err(ValidationError::NullAddress);
    }
    if phys_addr % 8 != 0 {
        return Err(ValidationError::MisalignedAddress);
    }
    let total = u64::from(entry_count)
        .checked_mul(u64::from(entry_size))
        .ok_or(ValidationError::AddressOverflow)?;
    phys_addr
        .checked_add(total)
        .ok_or(ValidationError::AddressOverflow)?;
    Ok(())
}

/// Checks the leading version and byte-size fields shared by every boundary
/// structure. Within one version `size` may exceed the compiled-in layout
/// only as trailing padding, with the defined fields at the same offsets;
/// any layout change carries a new version, which this check rejects.
fn validate_header(
    version: u32,
    size: u32,
    expected_version: u32,
    minimum_size: u32,
) -> Result<(), ValidationError> {
    if version != expected_version {
        return Err(ValidationError::UnsupportedVersion);
    }
    if size < minimum_size || size % 8 != 0 {
        return Err(ValidationError::InvalidSize);
    }
    Ok(())
}

/// One entry of the physical memory map handed from bootloader to kernel.
///
/// Owned by the bootloader as part of the handoff array. The kernel copies
/// entries out before the array memory may be reused, validates each entry,
/// and only then may treat a [`MEMORY_KIND_USABLE`] range as its own RAM.
/// Any other `kind`, including values this version does not know, is not
/// usable RAM.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryMapEntry {
    /// Structure version. Version 1 is [`MEMORY_MAP_ENTRY_VERSION`].
    pub version: u32,
    /// Bytes occupied by this entry as written by the producer. At least
    /// [`MEMORY_MAP_ENTRY_SIZE`]; stepping to the next entry uses the
    /// stride from [`BootInfo::memory_map_entry_size`], which must be at
    /// least this value.
    pub size: u32,
    /// What the range is. One of the `MEMORY_KIND_*` constants in version 1.
    pub kind: u32,
    /// Must be zero in version 1.
    pub flags: u32,
    /// Physical base address of the range.
    pub phys_addr: u64,
    /// Length of the range in bytes. Must be nonzero, and
    /// `phys_addr + phys_size` must not wrap.
    pub phys_size: u64,
}

impl MemoryMapEntry {
    /// Creates an entry with version 1 fields filled in and a zero range.
    /// The zero range is not a usable entry until the producer fills it in.
    pub const fn new() -> Self {
        Self {
            version: MEMORY_MAP_ENTRY_VERSION,
            size: core::mem::size_of::<Self>() as u32,
            kind: MEMORY_KIND_RESERVED,
            flags: 0,
            phys_addr: 0,
            phys_size: 0,
        }
    }

    /// Validates this entry's inline fields only. It does not read the range.
    pub fn validate(&self) -> Result<(), ValidationError> {
        validate_header(
            self.version,
            self.size,
            MEMORY_MAP_ENTRY_VERSION,
            MEMORY_MAP_ENTRY_SIZE,
        )?;
        if self.flags != 0 {
            return Err(ValidationError::InvalidFlags);
        }
        if self.phys_size == 0 {
            return Err(ValidationError::ZeroLength);
        }
        self.phys_addr
            .checked_add(self.phys_size)
            .ok_or(ValidationError::AddressOverflow)?;
        Ok(())
    }
}

impl Default for MemoryMapEntry {
    fn default() -> Self {
        Self::new()
    }
}

/// Metadata describing a linear framebuffer, stored inline in [`BootInfo`].
///
/// The described range is device memory. It stays valid only while the
/// display setup is left untouched, and the kernel must map it itself after
/// validation. It is never part of the RAM allocator's pool, whatever the
/// memory map says about the same addresses.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FramebufferInfo {
    /// Structure version. Version 1 is [`FRAMEBUFFER_INFO_VERSION`].
    pub version: u32,
    /// Bytes occupied by this structure as written by the producer.
    pub size: u32,
    /// Physical base address of the framebuffer. Zero only when absent.
    pub phys_addr: u64,
    /// Width in pixels. Zero only when absent.
    pub width_px: u32,
    /// Height in pixels. Zero only when absent.
    pub height_px: u32,
    /// Bytes from the start of one row to the start of the next. Must be at
    /// least `width_px * bytes_per_pixel` when present.
    pub stride_bytes: u32,
    /// In-memory pixel layout. One of the `FRAMEBUFFER_PIXEL_FORMAT_*`
    /// constants; anything else means "no usable framebuffer".
    pub pixel_format: u32,
    /// Bytes per pixel. Four for every format defined in version 1, and
    /// zero when absent.
    pub bytes_per_pixel: u32,
    /// Must be zero in version 1.
    pub reserved: u32,
}

impl FramebufferInfo {
    /// Creates the "no framebuffer" value: version 1 fields filled in and
    /// every present-only field zero.
    pub const fn new() -> Self {
        Self {
            version: FRAMEBUFFER_INFO_VERSION,
            size: core::mem::size_of::<Self>() as u32,
            phys_addr: 0,
            width_px: 0,
            height_px: 0,
            stride_bytes: 0,
            pixel_format: FRAMEBUFFER_PIXEL_FORMAT_NONE,
            bytes_per_pixel: 0,
            reserved: 0,
        }
    }

    /// Returns true when this value describes the absent framebuffer.
    pub const fn is_absent(&self) -> bool {
        self.phys_addr == 0
            && self.width_px == 0
            && self.height_px == 0
            && self.stride_bytes == 0
            && self.pixel_format == FRAMEBUFFER_PIXEL_FORMAT_NONE
            && self.bytes_per_pixel == 0
    }

    /// Validates this metadata. It does not read framebuffer memory, and a
    /// successful result does not prove the display hardware still agrees;
    /// the kernel still has to map and sanity-check the range it uses.
    pub fn validate(&self) -> Result<(), ValidationError> {
        validate_header(
            self.version,
            self.size,
            FRAMEBUFFER_INFO_VERSION,
            FRAMEBUFFER_INFO_SIZE,
        )?;
        if self.reserved != 0 {
            return Err(ValidationError::InvalidReserved);
        }
        if self.pixel_format == FRAMEBUFFER_PIXEL_FORMAT_NONE {
            if self.is_absent() {
                return Ok(());
            }
            return Err(ValidationError::InvalidFramebufferGeometry);
        }
        if self.pixel_format != FRAMEBUFFER_PIXEL_FORMAT_RGBX8888
            && self.pixel_format != FRAMEBUFFER_PIXEL_FORMAT_BGRX8888
        {
            return Err(ValidationError::InvalidPixelFormat);
        }
        if self.bytes_per_pixel != 4
            || self.phys_addr == 0
            || self.width_px == 0
            || self.height_px == 0
            || self.stride_bytes == 0
        {
            return Err(ValidationError::InvalidFramebufferGeometry);
        }
        if self.phys_addr % 8 != 0 {
            return Err(ValidationError::MisalignedAddress);
        }
        let row_bytes = u64::from(self.width_px)
            .checked_mul(u64::from(self.bytes_per_pixel))
            .ok_or(ValidationError::InvalidFramebufferGeometry)?;
        if u64::from(self.stride_bytes) < row_bytes {
            return Err(ValidationError::InvalidFramebufferGeometry);
        }
        // The last row needs only its pixel bytes, but over-approximating
        // with the full stride keeps this check simple and conservative.
        let total = u64::from(self.stride_bytes)
            .checked_mul(u64::from(self.height_px))
            .ok_or(ValidationError::AddressOverflow)?;
        self.phys_addr
            .checked_add(total)
            .ok_or(ValidationError::AddressOverflow)?;
        Ok(())
    }
}

impl Default for FramebufferInfo {
    fn default() -> Self {
        Self::new()
    }
}

/// One firmware-owned table described to the kernel.
///
/// The descriptor lives in a bootloader-owned array (see
/// [`FirmwareTableInfo`]); the table at `phys_addr` is owned by the firmware
/// and is read-only. Descriptor validation is not table validation: the
/// kernel maps the table only after checking the descriptor, then validates
/// the table against its own format before interpreting any of it.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FirmwareTableEntry {
    /// Structure version. Version 1 is [`FIRMWARE_TABLE_ENTRY_VERSION`].
    pub version: u32,
    /// Bytes occupied by this entry as written by the producer. Stepping to
    /// the next descriptor uses the stride from
    /// [`FirmwareTableInfo::entry_size`].
    pub size: u32,
    /// Opaque table identifier: eight raw bytes in memory order. Must be
    /// nonzero. The kernel compares it byte for byte and ignores
    /// signatures it does not know.
    pub signature: u64,
    /// Physical address of the firmware table. Must be nonzero for every
    /// entry inside the described count; there are no padding entries.
    pub phys_addr: u64,
    /// Length of the table in bytes when the producer knows it, or zero if
    /// unknown. Even when nonzero, the table's own internal length fields
    /// remain authoritative and must be checked by the consumer.
    pub size_bytes: u64,
}

impl FirmwareTableEntry {
    /// Creates an entry with version 1 fields filled in and no table. The
    /// zero address and signature are zero values until the producer
    /// fills the entry in; such an entry does not validate.
    pub const fn new() -> Self {
        Self {
            version: FIRMWARE_TABLE_ENTRY_VERSION,
            size: core::mem::size_of::<Self>() as u32,
            signature: 0,
            phys_addr: 0,
            size_bytes: 0,
        }
    }

    /// Validates this descriptor's inline fields only. It does not read the
    /// firmware table it points at.
    pub fn validate(&self) -> Result<(), ValidationError> {
        validate_header(
            self.version,
            self.size,
            FIRMWARE_TABLE_ENTRY_VERSION,
            FIRMWARE_TABLE_ENTRY_SIZE,
        )?;
        if self.signature == 0 {
            return Err(ValidationError::InvalidSignature);
        }
        if self.phys_addr == 0 {
            return Err(ValidationError::NullAddress);
        }
        if self.size_bytes != 0 {
            self.phys_addr
                .checked_add(self.size_bytes)
                .ok_or(ValidationError::AddressOverflow)?;
        }
        Ok(())
    }
}

impl Default for FirmwareTableEntry {
    fn default() -> Self {
        Self::new()
    }
}

/// Describes the bootloader-owned array of [`FirmwareTableEntry`] descriptors.
///
/// The array is handoff data with the same lifetime as the memory map: the
/// bootloader keeps it readable until the kernel copies it, and the kernel
/// copies it before reusing that memory. The tables the descriptors point
/// at keep their own firmware lifetime and are never reused by the kernel.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FirmwareTableInfo {
    /// Structure version. Version 1 is [`FIRMWARE_TABLE_INFO_VERSION`].
    pub version: u32,
    /// Bytes occupied by this structure as written by the producer.
    pub size: u32,
    /// Physical base address of the descriptor array. Zero only when
    /// `entry_count` is zero.
    pub tables_phys_addr: u64,
    /// Number of descriptors in the array.
    pub entry_count: u32,
    /// Stride between descriptors in bytes. When `entry_count` is nonzero
    /// this is at least [`FIRMWARE_TABLE_ENTRY_SIZE`] and a multiple of 8;
    /// it is zero only when `entry_count` is zero.
    pub entry_size: u32,
    /// Must be zero in version 1.
    pub reserved: u64,
}

impl FirmwareTableInfo {
    /// Creates the "no firmware tables" value: version 1 fields filled in
    /// and the array description zeroed.
    pub const fn new() -> Self {
        Self {
            version: FIRMWARE_TABLE_INFO_VERSION,
            size: core::mem::size_of::<Self>() as u32,
            tables_phys_addr: 0,
            entry_count: 0,
            entry_size: 0,
            reserved: 0,
        }
    }

    /// Validates this metadata. It does not read the descriptor array or
    /// any table; each descriptor must still be validated by the consumer.
    pub fn validate(&self) -> Result<(), ValidationError> {
        validate_header(
            self.version,
            self.size,
            FIRMWARE_TABLE_INFO_VERSION,
            FIRMWARE_TABLE_INFO_SIZE,
        )?;
        if self.reserved != 0 {
            return Err(ValidationError::InvalidReserved);
        }
        validate_array(
            self.tables_phys_addr,
            self.entry_count,
            self.entry_size,
            FIRMWARE_TABLE_ENTRY_SIZE,
        )
    }
}

impl Default for FirmwareTableInfo {
    fn default() -> Self {
        Self::new()
    }
}

/// The complete bootloader-to-kernel handoff header, version 1.
///
/// The bootloader owns the allocation holding this structure and every array
/// it describes until the kernel copies them. Nothing in here may be used
/// through the physical addresses until the kernel has copied and validated
/// this structure, established a mapping for the target range, and
/// validated that range's contents. See the module documentation for the
/// lifetime rules that apply to each field.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BootInfo {
    /// Structure version. Version 1 is [`BOOT_INFO_VERSION`].
    pub version: u32,
    /// Bytes occupied by this structure as written by the producer. This
    /// counts only the `BootInfo` structure itself, never the memory map,
    /// framebuffer, or firmware tables it describes.
    pub size: u32,
    /// Physical base address of the [`MemoryMapEntry`] array. Zero only
    /// when `memory_map_entry_count` is zero.
    pub memory_map_phys_addr: u64,
    /// Number of memory-map entries in the array.
    pub memory_map_entry_count: u32,
    /// Stride between memory-map entries in bytes. When the count is
    /// nonzero this is at least [`MEMORY_MAP_ENTRY_SIZE`] and a multiple
    /// of 8; it is zero only when the count is zero.
    pub memory_map_entry_size: u32,
    /// Linear-framebuffer metadata, stored inline so that no pointer is
    /// needed to describe it. Absent means every field of the nested
    /// structure is zero apart from its version and size.
    pub framebuffer: FramebufferInfo,
    /// Firmware-table array description. The descriptors themselves live
    /// outside this structure at the address it carries.
    pub firmware_tables: FirmwareTableInfo,
    /// Must be zero in version 1.
    pub flags: u32,
    /// Must be zero in version 1.
    pub reserved: u32,
}

impl BootInfo {
    /// Creates a version 1 header describing no memory map, no framebuffer,
    /// and no firmware tables. The bootloader fills in the array fields and
    /// the nested structures before handoff.
    pub const fn new() -> Self {
        Self {
            version: BOOT_INFO_VERSION,
            size: core::mem::size_of::<Self>() as u32,
            memory_map_phys_addr: 0,
            memory_map_entry_count: 0,
            memory_map_entry_size: 0,
            framebuffer: FramebufferInfo::new(),
            firmware_tables: FirmwareTableInfo::new(),
            flags: 0,
            reserved: 0,
        }
    }

    /// Validates all inline metadata of this header and its nested
    /// structures. This does not read the memory map, the framebuffer, or
    /// any firmware table; the consumer must still validate every external
    /// entry it uses, as described in the module documentation.
    pub fn validate(&self) -> Result<(), ValidationError> {
        validate_header(self.version, self.size, BOOT_INFO_VERSION, BOOT_INFO_SIZE)?;
        if self.flags != 0 {
            return Err(ValidationError::InvalidFlags);
        }
        if self.reserved != 0 {
            return Err(ValidationError::InvalidReserved);
        }
        validate_array(
            self.memory_map_phys_addr,
            self.memory_map_entry_count,
            self.memory_map_entry_size,
            MEMORY_MAP_ENTRY_SIZE,
        )?;
        self.framebuffer.validate()?;
        self.firmware_tables.validate()
    }
}

impl Default for BootInfo {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::{align_of, offset_of, size_of};

    fn valid_framebuffer() -> FramebufferInfo {
        FramebufferInfo {
            phys_addr: 0x1000_0000,
            width_px: 640,
            height_px: 480,
            stride_bytes: 640 * 4,
            pixel_format: FRAMEBUFFER_PIXEL_FORMAT_BGRX8888,
            bytes_per_pixel: 4,
            ..FramebufferInfo::new()
        }
    }

    fn valid_firmware_table() -> FirmwareTableEntry {
        FirmwareTableEntry {
            signature: u64::from_le_bytes(*b"EVOABI\0\0"),
            phys_addr: 0x2000_0000,
            size_bytes: 0x1000,
            ..FirmwareTableEntry::new()
        }
    }

    fn valid_boot_info() -> BootInfo {
        let mut boot_info = BootInfo::new();
        boot_info.memory_map_phys_addr = 0x3000_0000;
        boot_info.memory_map_entry_count = 2;
        boot_info.memory_map_entry_size = MEMORY_MAP_ENTRY_SIZE;
        boot_info.framebuffer = valid_framebuffer();
        boot_info.firmware_tables = FirmwareTableInfo {
            tables_phys_addr: 0x4000_0000,
            entry_count: 1,
            entry_size: FIRMWARE_TABLE_ENTRY_SIZE,
            ..FirmwareTableInfo::new()
        };
        boot_info
    }

    #[test]
    fn layout_sizes_match_the_versioned_constants() {
        assert_eq!(size_of::<BootInfo>(), 104);
        assert_eq!(size_of::<MemoryMapEntry>(), 32);
        assert_eq!(size_of::<FramebufferInfo>(), 40);
        assert_eq!(size_of::<FirmwareTableEntry>(), 32);
        assert_eq!(size_of::<FirmwareTableInfo>(), 32);
        assert_eq!(BOOT_INFO_SIZE as usize, size_of::<BootInfo>());
        assert_eq!(MEMORY_MAP_ENTRY_SIZE as usize, size_of::<MemoryMapEntry>());
        assert_eq!(FRAMEBUFFER_INFO_SIZE as usize, size_of::<FramebufferInfo>());
        assert_eq!(
            FIRMWARE_TABLE_ENTRY_SIZE as usize,
            size_of::<FirmwareTableEntry>()
        );
        assert_eq!(
            FIRMWARE_TABLE_INFO_SIZE as usize,
            size_of::<FirmwareTableInfo>()
        );
    }

    #[test]
    fn layout_alignment_is_eight_bytes() {
        assert_eq!(align_of::<BootInfo>(), 8);
        assert_eq!(align_of::<MemoryMapEntry>(), 8);
        assert_eq!(align_of::<FramebufferInfo>(), 8);
        assert_eq!(align_of::<FirmwareTableEntry>(), 8);
        assert_eq!(align_of::<FirmwareTableInfo>(), 8);
    }

    #[test]
    fn every_structure_starts_with_version_then_size() {
        assert_eq!(offset_of!(BootInfo, version), 0);
        assert_eq!(offset_of!(BootInfo, size), 4);
        assert_eq!(offset_of!(MemoryMapEntry, version), 0);
        assert_eq!(offset_of!(MemoryMapEntry, size), 4);
        assert_eq!(offset_of!(FramebufferInfo, version), 0);
        assert_eq!(offset_of!(FramebufferInfo, size), 4);
        assert_eq!(offset_of!(FirmwareTableEntry, version), 0);
        assert_eq!(offset_of!(FirmwareTableEntry, size), 4);
        assert_eq!(offset_of!(FirmwareTableInfo, version), 0);
        assert_eq!(offset_of!(FirmwareTableInfo, size), 4);
    }

    #[test]
    fn field_offsets_are_stable() {
        assert_eq!(offset_of!(BootInfo, memory_map_phys_addr), 8);
        assert_eq!(offset_of!(BootInfo, memory_map_entry_count), 16);
        assert_eq!(offset_of!(BootInfo, memory_map_entry_size), 20);
        assert_eq!(offset_of!(BootInfo, framebuffer), 24);
        assert_eq!(offset_of!(BootInfo, firmware_tables), 64);
        assert_eq!(offset_of!(BootInfo, flags), 96);
        assert_eq!(offset_of!(BootInfo, reserved), 100);

        assert_eq!(offset_of!(MemoryMapEntry, kind), 8);
        assert_eq!(offset_of!(MemoryMapEntry, flags), 12);
        assert_eq!(offset_of!(MemoryMapEntry, phys_addr), 16);
        assert_eq!(offset_of!(MemoryMapEntry, phys_size), 24);

        assert_eq!(offset_of!(FramebufferInfo, phys_addr), 8);
        assert_eq!(offset_of!(FramebufferInfo, width_px), 16);
        assert_eq!(offset_of!(FramebufferInfo, height_px), 20);
        assert_eq!(offset_of!(FramebufferInfo, stride_bytes), 24);
        assert_eq!(offset_of!(FramebufferInfo, pixel_format), 28);
        assert_eq!(offset_of!(FramebufferInfo, bytes_per_pixel), 32);
        assert_eq!(offset_of!(FramebufferInfo, reserved), 36);

        assert_eq!(offset_of!(FirmwareTableEntry, signature), 8);
        assert_eq!(offset_of!(FirmwareTableEntry, phys_addr), 16);
        assert_eq!(offset_of!(FirmwareTableEntry, size_bytes), 24);

        assert_eq!(offset_of!(FirmwareTableInfo, tables_phys_addr), 8);
        assert_eq!(offset_of!(FirmwareTableInfo, entry_count), 16);
        assert_eq!(offset_of!(FirmwareTableInfo, entry_size), 20);
        assert_eq!(offset_of!(FirmwareTableInfo, reserved), 24);
    }

    #[test]
    fn new_fills_in_version_and_size() {
        let boot_info = BootInfo::new();
        assert_eq!(boot_info.version, BOOT_INFO_VERSION);
        assert_eq!(boot_info.size, BOOT_INFO_SIZE);
        assert_eq!(boot_info.framebuffer.version, FRAMEBUFFER_INFO_VERSION);
        assert_eq!(boot_info.framebuffer.size, FRAMEBUFFER_INFO_SIZE);
        assert_eq!(
            boot_info.firmware_tables.version,
            FIRMWARE_TABLE_INFO_VERSION
        );
        assert_eq!(boot_info.firmware_tables.size, FIRMWARE_TABLE_INFO_SIZE);
        assert_eq!(MemoryMapEntry::new().version, MEMORY_MAP_ENTRY_VERSION);
        assert_eq!(MemoryMapEntry::new().size, MEMORY_MAP_ENTRY_SIZE);
        assert_eq!(FramebufferInfo::new().version, FRAMEBUFFER_INFO_VERSION);
        assert_eq!(
            FirmwareTableEntry::new().version,
            FIRMWARE_TABLE_ENTRY_VERSION
        );
        assert_eq!(FirmwareTableEntry::new().size, FIRMWARE_TABLE_ENTRY_SIZE);
        assert_eq!(
            FirmwareTableInfo::new().version,
            FIRMWARE_TABLE_INFO_VERSION
        );
    }

    #[test]
    fn default_matches_new() {
        assert_eq!(BootInfo::default(), BootInfo::new());
        assert_eq!(MemoryMapEntry::default(), MemoryMapEntry::new());
        assert_eq!(FramebufferInfo::default(), FramebufferInfo::new());
        assert_eq!(FirmwareTableEntry::default(), FirmwareTableEntry::new());
        assert_eq!(FirmwareTableInfo::default(), FirmwareTableInfo::new());
    }

    #[test]
    fn version_constants_are_version_one() {
        assert_eq!(BOOT_INFO_VERSION, 1);
        assert_eq!(MEMORY_MAP_ENTRY_VERSION, 1);
        assert_eq!(FRAMEBUFFER_INFO_VERSION, 1);
        assert_eq!(FIRMWARE_TABLE_INFO_VERSION, 1);
        assert_eq!(FIRMWARE_TABLE_ENTRY_VERSION, 1);
    }

    #[test]
    fn valid_fixtures_pass_validation() {
        assert!(valid_boot_info().validate().is_ok());
        assert!(BootInfo::new().validate().is_ok());

        let mut entry = MemoryMapEntry::new();
        entry.kind = MEMORY_KIND_USABLE;
        entry.phys_addr = 0x1000;
        entry.phys_size = 0x10_0000;
        assert!(entry.validate().is_ok());

        assert!(valid_framebuffer().validate().is_ok());
        assert!(FramebufferInfo::new().validate().is_ok());
        assert!(valid_firmware_table().validate().is_ok());
        assert!(FirmwareTableInfo::new().validate().is_ok());
    }

    #[test]
    fn unknown_memory_kind_is_not_a_validation_error() {
        let mut entry = MemoryMapEntry::new();
        entry.kind = 0x4242_4242;
        entry.phys_addr = 0x1000;
        entry.phys_size = 0x1000;
        assert!(entry.validate().is_ok());
    }

    #[test]
    fn validation_rejects_unsupported_versions() {
        let mut boot_info = valid_boot_info();
        boot_info.version = BOOT_INFO_VERSION + 1;
        assert_eq!(
            boot_info.validate(),
            Err(ValidationError::UnsupportedVersion)
        );

        let mut entry = MemoryMapEntry::new();
        entry.version = 0;
        assert_eq!(entry.validate(), Err(ValidationError::UnsupportedVersion));

        let mut framebuffer = valid_framebuffer();
        framebuffer.version = 99;
        assert_eq!(
            framebuffer.validate(),
            Err(ValidationError::UnsupportedVersion)
        );
    }

    #[test]
    fn validation_rejects_truncated_or_unaligned_sizes() {
        let mut boot_info = valid_boot_info();
        boot_info.size = BOOT_INFO_SIZE - 8;
        assert_eq!(boot_info.validate(), Err(ValidationError::InvalidSize));

        let mut entry = MemoryMapEntry::new();
        entry.size = MEMORY_MAP_ENTRY_SIZE + 4;
        assert_eq!(entry.validate(), Err(ValidationError::InvalidSize));
    }

    #[test]
    fn validation_rejects_nonzero_flags_and_reserved_fields() {
        let mut boot_info = valid_boot_info();
        boot_info.flags = 1;
        assert_eq!(boot_info.validate(), Err(ValidationError::InvalidFlags));

        let mut boot_info = valid_boot_info();
        boot_info.reserved = 1;
        assert_eq!(boot_info.validate(), Err(ValidationError::InvalidReserved));

        let mut framebuffer = valid_framebuffer();
        framebuffer.reserved = 1;
        assert_eq!(
            framebuffer.validate(),
            Err(ValidationError::InvalidReserved)
        );
    }

    #[test]
    fn validation_rejects_zero_length_memory_entries() {
        let mut entry = MemoryMapEntry::new();
        entry.phys_addr = 0x1000;
        entry.phys_size = 0;
        assert_eq!(entry.validate(), Err(ValidationError::ZeroLength));
    }

    #[test]
    fn validation_rejects_overflowing_memory_ranges() {
        let mut entry = MemoryMapEntry::new();
        entry.kind = MEMORY_KIND_USABLE;
        entry.phys_addr = u64::MAX - 0x100;
        entry.phys_size = 0x1000;
        assert_eq!(entry.validate(), Err(ValidationError::AddressOverflow));
    }

    #[test]
    fn validation_rejects_bad_external_array_descriptions() {
        let mut boot_info = valid_boot_info();
        boot_info.memory_map_phys_addr = 0;
        assert_eq!(boot_info.validate(), Err(ValidationError::NullAddress));

        let mut boot_info = valid_boot_info();
        boot_info.memory_map_phys_addr = 0x3000_0004;
        assert_eq!(
            boot_info.validate(),
            Err(ValidationError::MisalignedAddress)
        );

        let mut boot_info = valid_boot_info();
        boot_info.memory_map_entry_size = MEMORY_MAP_ENTRY_SIZE - 8;
        assert_eq!(boot_info.validate(), Err(ValidationError::InvalidEntrySize));

        let mut boot_info = valid_boot_info();
        boot_info.memory_map_entry_size = MEMORY_MAP_ENTRY_SIZE + 4;
        assert_eq!(boot_info.validate(), Err(ValidationError::InvalidEntrySize));

        let mut boot_info = valid_boot_info();
        boot_info.memory_map_entry_count = 0;
        assert_eq!(boot_info.validate(), Err(ValidationError::InvalidSize));

        let mut boot_info = valid_boot_info();
        boot_info.memory_map_phys_addr = u64::MAX - 8;
        boot_info.memory_map_entry_count = u32::MAX;
        boot_info.memory_map_entry_size = MEMORY_MAP_ENTRY_SIZE;
        assert_eq!(
            boot_info.validate(),
            Err(ValidationError::MisalignedAddress)
        );
    }

    #[test]
    fn validation_rejects_overflowing_external_array_ranges() {
        // Aligned near the top of the address space: the array range itself
        // wraps even though the base address is nonzero and aligned.
        let mut boot_info = valid_boot_info();
        boot_info.memory_map_phys_addr = 0xFFFF_FFFF_FFFF_F000;
        boot_info.memory_map_entry_count = 512;
        assert_eq!(boot_info.validate(), Err(ValidationError::AddressOverflow));
    }

    #[test]
    fn validation_rejects_inconsistent_absent_framebuffer() {
        let mut framebuffer = FramebufferInfo::new();
        framebuffer.phys_addr = 0x1000_0000;
        assert_eq!(
            framebuffer.validate(),
            Err(ValidationError::InvalidFramebufferGeometry)
        );
    }

    #[test]
    fn validation_rejects_unknown_pixel_format() {
        let mut framebuffer = valid_framebuffer();
        framebuffer.pixel_format = 0x4242_4242;
        assert_eq!(
            framebuffer.validate(),
            Err(ValidationError::InvalidPixelFormat)
        );
    }

    #[test]
    fn validation_rejects_bad_framebuffer_geometry() {
        let mut framebuffer = valid_framebuffer();
        framebuffer.bytes_per_pixel = 3;
        assert_eq!(
            framebuffer.validate(),
            Err(ValidationError::InvalidFramebufferGeometry)
        );

        let mut framebuffer = valid_framebuffer();
        framebuffer.stride_bytes = framebuffer.width_px * 3;
        assert_eq!(
            framebuffer.validate(),
            Err(ValidationError::InvalidFramebufferGeometry)
        );

        let mut framebuffer = valid_framebuffer();
        framebuffer.width_px = 0;
        assert_eq!(
            framebuffer.validate(),
            Err(ValidationError::InvalidFramebufferGeometry)
        );

        let mut framebuffer = valid_framebuffer();
        framebuffer.phys_addr = 0xFFFF_FFFF_FFFF_F000;
        framebuffer.height_px = 0xFFFF_FFFF;
        assert_eq!(
            framebuffer.validate(),
            Err(ValidationError::AddressOverflow)
        );
    }

    #[test]
    fn validation_rejects_bad_firmware_table_entries() {
        let mut table = valid_firmware_table();
        table.signature = 0;
        assert_eq!(table.validate(), Err(ValidationError::InvalidSignature));

        let mut table = valid_firmware_table();
        table.phys_addr = 0;
        assert_eq!(table.validate(), Err(ValidationError::NullAddress));

        let mut table = valid_firmware_table();
        table.phys_addr = u64::MAX - 8;
        table.size_bytes = 0x1000;
        assert_eq!(table.validate(), Err(ValidationError::AddressOverflow));
    }

    #[test]
    fn validation_rejects_bad_firmware_table_arrays() {
        let mut info = FirmwareTableInfo::new();
        info.entry_count = 1;
        info.entry_size = FIRMWARE_TABLE_ENTRY_SIZE;
        assert_eq!(info.validate(), Err(ValidationError::NullAddress));

        let mut info = FirmwareTableInfo::new();
        info.tables_phys_addr = 0x4000_0000;
        info.entry_count = 1;
        info.entry_size = 8;
        assert_eq!(info.validate(), Err(ValidationError::InvalidEntrySize));

        let mut info = FirmwareTableInfo::new();
        info.tables_phys_addr = 0x4000_0000;
        assert_eq!(info.validate(), Err(ValidationError::InvalidSize));
    }
}
